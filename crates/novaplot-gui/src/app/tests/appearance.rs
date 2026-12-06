//! The theme "Lab" in the window and the Appearance settings (QOL-104, QOL-105).

use super::*;
use crate::theme::{self, Accent, Area, Density, Surround};

/// Opens the preferences page and types `query` into its search field.
fn search_preferences(app: &mut NovaplotApp, query: &str) {
    app.prefs_filter.clear();
    command(app, Cmd::Preferences).unwrap();
    run_frame(app, vec![]);
    let field = text_rect(
        app,
        &format!("{} Search settings…", crate::icons::IC_SEARCH),
    );
    click_at(app, field.center(), 1);
    type_text(app, query);
}

/// Opens the drop-down showing `current` and picks `choice` in it.
fn choose(app: &mut NovaplotApp, current: &str, choice: &str) {
    let combo = text_rect(app, current);
    click_at(app, combo.center(), 1);
    let entry = text_rect(app, choice);
    click_at(app, entry.center(), 1);
    run_frame(app, vec![]);
}

/// Clicks the checkbox in the row of setting `label` on the preferences page: the first
/// square box drawn right of the label on its row.
fn tick(app: &mut NovaplotApp, label: &str) {
    let row = text_rect(app, label);
    let mut boxes: Vec<egui::Rect> = shapes(app)
        .iter()
        .filter_map(|s| match s {
            egui::Shape::Rect(r) => Some(r.rect),
            _ => None,
        })
        .filter(|r| {
            r.left() > row.right()
                && (r.center().y - row.center().y).abs() < 6.0
                && (r.width() - r.height()).abs() < 1.0
                && r.width() > 6.0
                && r.width() < 30.0
        })
        .collect();
    boxes.sort_by(|a, b| a.left().total_cmp(&b.left()));
    let b = boxes.first().expect("a checkbox in the row");
    click_at(app, b.center(), 1);
    run_frame(app, vec![]);
}

/// Every shape drawn in one frame.
fn shapes(app: &mut NovaplotApp) -> Vec<egui::Shape> {
    frame(app, input(vec![]))
        .shapes
        .into_iter()
        .map(|s| s.shape)
        .collect()
}

/// Colours of the texts drawn as `text` in one frame.
fn text_colors(app: &mut NovaplotApp, text: &str) -> Vec<egui::Color32> {
    shapes(app)
        .iter()
        .filter_map(|s| match s {
            egui::Shape::Text(t) if t.galley.text() == text => {
                Some(t.galley.job.sections[0].format.color)
            }
            _ => None,
        })
        .collect()
}

/// Whether a stripe (a filled rectangle `theme::TAB_STRIPE` high) in `color` is drawn.
fn has_stripe(shapes: &[egui::Shape], color: egui::Color32) -> bool {
    shapes.iter().any(|s| match s {
        egui::Shape::Rect(r) => {
            r.fill == color && (r.rect.height() - theme::TAB_STRIPE).abs() < 0.01
        }
        _ => false,
    })
}

/// QOL-105: accent and density chosen on the preferences page take effect at once; the main
/// views still show their parts with compact controls.
#[test]
fn accent_and_density_take_effect_at_once() {
    let mut app = test_app();
    run_frame(&mut app, vec![]);
    let ctx = app.ctx.clone();
    let button = |ctx: &egui::Context| theme::tokens(ctx).control;
    let gap = |ctx: &egui::Context| ctx.global_style().spacing.item_spacing.x;
    assert_eq!(button(&ctx), 28.0);
    assert_eq!(gap(&ctx), 8.0);

    search_preferences(&mut app, "accent");
    choose(&mut app, "Blue", "Violet");
    assert_eq!(
        app.session.prefs.get().accent,
        novaplot_session::prefs::AccentChoice::Violet
    );
    assert_eq!(theme::look(&ctx).accent, Accent::Violet);
    assert_eq!(
        ctx.global_style().visuals.selection.bg_fill,
        theme::tokens(&ctx).selection
    );

    search_preferences(&mut app, "density");
    choose(&mut app, "Comfortable", "Compact");
    assert_eq!(theme::look(&ctx).density, Density::Compact);
    assert_eq!(button(&ctx), 24.0);
    assert_eq!(gap(&ctx), 6.0);

    // The views still find their parts (the workbook's frame is behind the maximised graph:
    // it comes to the front from the project panel).
    app.apply(Action::Open(Tab::Workbook(0)), &app.ctx.clone());
    run_frame(&mut app, vec![]);
    assert_eq!(front(&app), Some(Tab::Workbook(0)));
    assert!(find_text(&mut app, |t| t == "Time").is_some(), "worksheet");
    click_tab(&mut app, Tab::Graph(0), egui::PointerButton::Primary, 1);
    assert_eq!(front(&app), Some(Tab::Graph(0)));
    assert!(
        find_text(&mut app, |t| t.ends_with("Graph1")).is_some(),
        "graph tab"
    );
}

/// QOL-105: toolbar icons are tinted with the colour of their menu's area, or plain; labels
/// under the icons can be switched on.
#[test]
fn toolbar_icons_coloured_or_plain_with_labels() {
    let mut app = test_app();
    run_frame(&mut app, vec![]);
    let ctx = app.ctx.clone();
    let t = theme::tokens(&ctx);
    let tinted: Vec<_> = crate::commands::toolbar(app.front().kind)
        .concat()
        .into_iter()
        .filter_map(|slot| match slot {
            crate::commands::ToolbarSlot::Button(c) => Some(c),
            crate::commands::ToolbarSlot::Menu(..) => None,
        })
        .filter(|s| s.menu().area() != Area::Neutral)
        .collect();
    let s = *tinted.first().expect("a toolbar button with an area");
    let glyph = s.icon.glyph().to_owned();
    let area = t.area(s.menu().area());
    assert!(text_colors(&mut app, &glyph).contains(&area), "{}", s.id);

    search_preferences(&mut app, "icons");
    tick(&mut app, "Coloured icons");
    assert!(
        !app.session.prefs.get().colored_icons,
        "the click unticks it"
    );
    assert!(!theme::look(&ctx).colored_icons);
    // Back to the graph, whose toolbar was checked.
    click_tab(&mut app, Tab::Graph(0), egui::PointerButton::Primary, 1);
    let plain = text_colors(&mut app, &glyph);
    assert!(!plain.is_empty() && !plain.contains(&area), "plain");

    // Labels under the icons.
    let labelled = format!("{glyph}\n{}", s.label.trim_end_matches('…'));
    assert!(find_text(&mut app, |x| x == labelled).is_none());
    search_preferences(&mut app, "icons");
    tick(&mut app, "Labels under toolbar icons");
    assert!(app.session.prefs.get().toolbar_labels);
    click_tab(&mut app, Tab::Graph(0), egui::PointerButton::Primary, 1);
    let with_glyph: Vec<String> = texts(&mut app)
        .into_iter()
        .map(|(x, _)| x)
        .filter(|x| x.contains(&glyph))
        .collect();
    assert!(
        with_glyph.contains(&labelled),
        "label shown: {with_glyph:?}"
    );
}

/// QOL-104: title bars of document frames carry a stripe in the colour of their area;
/// QOL-105: the canvas surround and the interface scale follow the preferences.
#[test]
fn tab_stripes_surround_and_scale() {
    let mut app = test_app();
    // The workbook in front of the maximised graph: both title bars are drawn.
    app.open(Tab::Workbook(0));
    run_frame(&mut app, vec![]);
    let ctx = app.ctx.clone();
    let t = theme::tokens(&ctx);
    let drawn = shapes(&mut app);
    assert!(has_stripe(&drawn, t.area(Area::Graph)), "graph tab");
    assert!(has_stripe(&drawn, t.area(Area::Data)), "workbook tab");

    search_preferences(&mut app, "surround");
    choose(&mut app, "As the theme", "White");
    assert_eq!(theme::look(&ctx).surround, Surround::White);
    assert_eq!(theme::tokens(&ctx).surround, egui::Color32::WHITE);

    app.apply(Action::SetPreference("ui_scale", Value::Int(150)), &ctx);
    // The new zoom applies from the next frame on.
    run_frame(&mut app, vec![]);
    run_frame(&mut app, vec![]);
    assert!((ctx.zoom_factor() - 1.5).abs() < 1e-4);
    app.apply(Action::SetPreference("ui_scale", Value::Int(100)), &ctx);
    run_frame(&mut app, vec![]);
    run_frame(&mut app, vec![]);
    assert!((ctx.zoom_factor() - 1.0).abs() < 1e-4);
}

/// QOL-104: a sheet with "analysis" metadata counts as a report sheet (its tab is then marked
/// as analysis); a plain data sheet does not.
#[test]
fn a_sheet_with_analysis_metadata_is_a_report_sheet() {
    let mut wb = Project::demo().workbooks[0].clone();
    assert!(!super::super::viewer::is_report_sheet(&wb));
    wb.metadata.push(("analysis".into(), "t-test".into()));
    assert!(super::super::viewer::is_report_sheet(&wb));
}
