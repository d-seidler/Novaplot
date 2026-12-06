//! The labelled, complete toolbar (QOL-22): buttons for Import, Export and Fit, labels under
//! the icons with the preference, and no button cut off in a narrow window.

use super::*;
use crate::commands::ToolbarSlot;

/// Width of a narrow window in points.
const NARROW: f32 = 1000.0;

/// The texts drawn in a window `width` points wide, with their screen rectangles (the second
/// frame, after the layout has settled).
fn texts_at(app: &mut NovaplotApp, width: f32) -> Vec<(String, egui::Rect)> {
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 800.0));
    let mut out = Vec::new();
    for _ in 0..2 {
        let mut input = input(vec![]);
        input.screen_rect = Some(screen);
        out = frame(app, input)
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => Some((
                    t.galley.text().to_owned(),
                    t.galley.rect.translate(t.pos.to_vec2()),
                )),
                _ => None,
            })
            .collect();
    }
    out
}

/// A click at `pos` in a window [`NARROW`] points wide.
fn click_narrow(app: &mut NovaplotApp, pos: egui::Pos2) {
    let button = |pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    let mut click = input(vec![
        egui::Event::PointerMoved(pos),
        button(true),
        button(false),
    ]);
    click.screen_rect = Some(egui::Rect::from_min_size(
        egui::Pos2::ZERO,
        egui::vec2(NARROW, 800.0),
    ));
    frame(app, click);
}

/// The topmost drawn text that starts with the icon of one of `cmds`: the toolbar is at the top.
fn button_text(
    texts: &[(String, egui::Rect)],
    cmds: &[&'static CommandSpec],
) -> Option<(String, egui::Rect)> {
    texts
        .iter()
        .filter(|(t, _)| {
            cmds.iter().any(|s| {
                let glyph = s.icon.glyph();
                t == glyph || t.starts_with(&format!("{glyph}\n"))
            })
        })
        .min_by(|(_, a), (_, b)| a.min.y.total_cmp(&b.min.y))
        .cloned()
}

/// The toolbar slots with `tab` in front.
fn slots(app: &mut NovaplotApp, tab: Tab) -> Vec<ToolbarSlot> {
    app.open(tab);
    run_frame(app, vec![]);
    crate::commands::toolbar(app.front().kind)
        .into_iter()
        .flatten()
        .collect()
}

/// Asserts that every toolbar button with `tab` in front is drawn inside a window `width`
/// points wide; returns the drawn texts.
fn assert_all_inside(app: &mut NovaplotApp, tab: Tab, width: f32) -> Vec<(String, egui::Rect)> {
    let slots = slots(app, tab);
    let texts = texts_at(app, width);
    for slot in &slots {
        let ids: Vec<&str> = slot.commands().iter().map(|s| s.id).collect();
        let (_, r) = button_text(&texts, slot.commands())
            .unwrap_or_else(|| panic!("{ids:?} is not on the toolbar of {tab:?}"));
        assert!(
            r.min.x >= 0.0 && r.max.x <= width,
            "{ids:?} is cut off at {width} px: {r:?}"
        );
    }
    // The arrows of the drop-down buttons (Plot type among them) too.
    let menus = slots
        .iter()
        .filter(|s| matches!(s, ToolbarSlot::Menu(..)))
        .count();
    let mut arrows: Vec<egui::Rect> = texts
        .iter()
        .filter(|(t, _)| t == crate::icons::IC_DROPDOWN)
        .map(|(_, r)| *r)
        .collect();
    arrows.sort_by(|a, b| a.min.y.total_cmp(&b.min.y));
    let top: Vec<_> = texts.iter().filter(|(_, r)| r.min.y < 150.0).collect();
    assert!(
        arrows.len() >= menus,
        "{tab:?}: {} arrows for {menus} drop-downs: {top:?}",
        arrows.len()
    );
    for a in &arrows[..menus] {
        assert!(a.max.x <= width, "a drop-down arrow is cut off: {a:?}");
    }
    texts
}

/// Import is always on the toolbar; Export graph (with Copy graph in its drop-down), Fit, Add
/// plot and Fit page with a graph in front, Export sheet with a worksheet in front; the plot
/// type is one drop-down.
#[test]
fn toolbar_has_import_export_and_fit() {
    let mut app = test_app();
    let on = |slots: &[ToolbarSlot], cmd: Cmd| {
        slots
            .iter()
            .any(|s| s.commands().iter().any(|c| c.cmd == cmd))
    };
    let graph = slots(&mut app, Tab::Graph(0));
    for cmd in [
        Cmd::ImportData,
        Cmd::ExportGraph,
        Cmd::CopyGraph,
        Cmd::Fit,
        Cmd::AddPlot,
        Cmd::ZoomToFit,
    ] {
        assert!(on(&graph, cmd), "{cmd:?} on the graph toolbar");
    }
    let plot_type = graph
        .iter()
        .find(|s| s.commands().iter().any(|c| c.cmd == Cmd::PlotAsLine))
        .expect("plot type on the toolbar");
    assert!(matches!(plot_type, ToolbarSlot::Menu("Plot type", cmds) if cmds.len() >= 5));
    let sheet = slots(&mut app, Tab::Workbook(0));
    for cmd in [Cmd::ImportData, Cmd::ExportData] {
        assert!(on(&sheet, cmd), "{cmd:?} on the worksheet toolbar");
    }
    assert!(!on(&sheet, Cmd::ExportGraph));
    assert!(!on(&graph, Cmd::ExportData));
}

/// With "Labels under toolbar icons" every button, drop-downs included, shows its name under
/// its icon; without it only the icon.
#[test]
fn labels_follow_the_preference_on_every_button() {
    let mut app = test_app();
    for tab in [Tab::Graph(0), Tab::Workbook(0)] {
        let slots = slots(&mut app, tab);
        let texts = texts_at(&mut app, 1200.0);
        for slot in &slots {
            let (t, _) = button_text(&texts, slot.commands()).expect("button drawn");
            assert!(!t.contains('\n'), "no label without the preference: {t:?}");
        }
    }
    app.session.prefs.edit(|p| p.toolbar_labels = true);
    for tab in [Tab::Graph(0), Tab::Workbook(0)] {
        let slots = slots(&mut app, tab);
        let texts = texts_at(&mut app, 1200.0);
        for slot in &slots {
            let (t, _) = button_text(&texts, slot.commands()).expect("button drawn");
            let labelled = slot
                .commands()
                .iter()
                .any(|s| *t == format!("{}\n{}", s.icon.glyph(), s.label.trim_end_matches('…')));
            assert!(labelled, "{tab:?}: {t:?} has its label");
        }
    }
}

/// In a 1000 px window nothing of the toolbar is cut off, with and without labels: the
/// toolbar wraps into a second row instead.
#[test]
fn nothing_is_cut_off_at_1000_px() {
    let mut app = test_app();
    for tab in [Tab::Graph(0), Tab::Workbook(0)] {
        assert_all_inside(&mut app, tab, NARROW);
    }
    app.session.prefs.edit(|p| p.toolbar_labels = true);
    for tab in [Tab::Graph(0), Tab::Workbook(0)] {
        assert_all_inside(&mut app, tab, NARROW);
    }
}

/// The plot-type drop-down still works in a narrow window with labels: its arrow lists the
/// types and a pick changes the selected plot.
#[test]
fn plot_type_drop_down_works_narrow_with_labels() {
    let mut app = test_app();
    app.session.prefs.edit(|p| p.toolbar_labels = true);
    app.open(Tab::Graph(0));
    let ctx = app.ctx.clone();
    app.apply(Action::Select(0, ObjectPath::parse("layer:0/plot:0")), &ctx);
    let texts = texts_at(&mut app, NARROW);
    let plot_types: Vec<&'static CommandSpec> = NovaplotApp::PLOT_TYPE_BUTTONS
        .iter()
        .map(|(c, _)| spec(*c))
        .collect();
    let (_, button) = button_text(&texts, &plot_types).expect("plot-type button");
    let arrow = texts
        .iter()
        .filter(|(t, r)| t == crate::icons::IC_DROPDOWN && r.min.x > button.max.x)
        .min_by(|(_, a), (_, b)| a.min.x.total_cmp(&b.min.x))
        .map(|(_, r)| *r)
        .expect("its arrow");
    assert!(arrow.max.x <= NARROW);
    click_narrow(&mut app, arrow.center());
    let s = spec(Cmd::PlotAsColumn);
    let entry = format!("{}  {}", s.icon.glyph(), s.label);
    let texts = texts_at(&mut app, NARROW);
    let r = texts
        .iter()
        .rev()
        .find(|(t, _)| *t == entry)
        .map(|(_, r)| *r)
        .expect("the list is open");
    click_narrow(&mut app, r.center());
    texts_at(&mut app, NARROW);
    assert_eq!(
        app.session.project.graphs[0].layers[0].plots[0].kind,
        PlotKind::Column
    );
}
