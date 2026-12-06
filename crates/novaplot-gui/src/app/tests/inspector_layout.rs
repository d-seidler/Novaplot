//! Pinned rows, remembered section choices and mixed selections in the real inspector.
use super::*;

fn select(app: &mut NovaplotApp, path: &str) {
    let ctx = app.ctx.clone();
    app.apply(Action::Select(0, ObjectPath::parse(path)), &ctx);
    run_frame(app, vec![]);
}

fn pinned(app: &mut NovaplotApp, labels: &[&str]) {
    let search = find_text(app, |s| s.contains("Search properties")).unwrap();
    let out = frame(app, input(vec![]));
    let mut bottom = search.bottom();
    for label in labels {
        let (_, rect, clip) = frame_texts(&out)
            .find(|(t, r, _)| {
                t == label && (r.left() - search.left()).abs() < 12.0 && r.top() >= bottom
            })
            .unwrap_or_else(|| panic!("missing pinned {label:?} below {bottom}"));
        assert!(
            clip.contains_rect(rect),
            "{label} clipped: {rect:?}, {clip:?}"
        );
        bottom = rect.bottom();
    }
    if let Some((_, objects, _)) = frame_texts(&out).find(|(t, _, _)| *t == "Objects") {
        assert!(objects.bottom() < search.top());
        if let Some((_, section, _)) = frame_texts(&out).find(|(t, r, _)| {
            matches!(*t, "Data" | "Appearance" | "Layout" | "Advanced")
                && r.left() >= search.left()
                && r.top() > search.bottom()
        }) {
            assert!(bottom < section.top());
        }
    }
}

#[test]
fn graph_and_document_essentials_are_visible_in_order() {
    let mut app = test_app();
    app.open(Tab::Graph(0));
    let path = "layer:0/plot:0";
    for (kind, labels) in [
        ("line", &["Colour", "Width", "Dash", "Type", "Name"][..]),
        (
            "heatmap",
            &[
                "Colour map",
                "From value",
                "To value",
                "Colour bar",
                "Levels",
                "Type",
                "Name",
            ][..],
        ),
    ] {
        app.session
            .set_property(
                0,
                &ObjectPath::parse(path),
                "kind",
                Value::Choice(kind.into()),
                None,
            )
            .unwrap();
        select(&mut app, path);
        pinned(&mut app, labels);
    }
    for (path, labels) in [
        (
            "layer:0/axes/bottom",
            &[
                "From",
                "To",
                "Scale",
                "Major step",
                "Minor ticks per step",
                "Title",
                "Display unit",
            ][..],
        ),
        (
            "layer:0",
            &[
                "Left",
                "Top",
                "Width",
                "Height",
                "Top frame",
                "X grid",
                "Coordinates",
            ][..],
        ),
        ("title", &["Text", "Size", "Colour", "Bold", "Italic"][..]),
    ] {
        select(&mut app, path);
        pinned(&mut app, labels);
    }
    app.open(Tab::Workbook(0));
    run_frame(&mut app, vec![]);
    pinned(&mut app, &["Long name", "Units", "Designation", "Comments"]);
    let n = app.session.new_note("", None, "A note").unwrap();
    app.open(Tab::Note(n));
    run_frame(&mut app, vec![]);
    pinned(&mut app, &["Name", "Text"]);
}

#[test]
fn a_section_follows_its_kind_across_selection_restart_and_search() {
    let mut app = test_app();
    select(&mut app, "layer:0/axes/bottom");
    let header = text_rect(&mut app, "Data");
    click_at(&mut app, header.center(), 1);
    select(&mut app, "layer:0/axes/left");
    assert!(find_text(&mut app, |s| s == "Reverse").is_none());
    let saved = app.session.prefs.get().clone();
    assert_eq!(
        saved.window.inspector_sections.get("Axis/Data"),
        Some(&false)
    );
    let mut next = test_app();
    next.session.prefs.edit(|p| *p = saved);
    next.restore_layout();
    select(&mut next, "layer:0/axes/bottom");
    assert!(find_text(&mut next, |s| s == "Reverse").is_none());
    let search = find_text(&mut next, |s| s.contains("Search properties")).unwrap();
    click_at(&mut next, search.center(), 1);
    type_text(&mut next, "reverse");
    run_frame(&mut next, vec![]);
    assert!(find_text(&mut next, |s| s == "Reverse").is_some());
    assert_eq!(
        inspector::saved_sections(&next.ctx).get("Axis/Data"),
        Some(&false)
    );
}

#[test]
fn different_line_widths_have_a_mixed_editor() {
    let mut app = test_app();
    let paths = ["layer:0/plot:0/line", "layer:0/plot:1/line"].map(ObjectPath::parse);
    app.session
        .set_property(0, &paths[1], "width", Value::Float(5.5), None)
        .unwrap();
    select(&mut app, "layer:0/plot:0/line");
    app.session.select_all(0, paths.to_vec()).unwrap();
    run_frame(&mut app, vec![]);
    let width = text_rect(&mut app, "Width");
    assert!(
        texts(&mut app)
            .iter()
            .any(|(t, r)| t == "—" && (r.center().y - width.center().y).abs() < 3.0)
    );
}

#[test]
fn different_object_types_share_font_controls_as_one_edit() {
    let mut app = test_app();
    select(&mut app, "title");
    let paths = ["title", "layer:0/legend"].map(ObjectPath::parse);
    for path in &paths {
        app.session
            .set_property(0, &path.child("font"), "bold", Value::Bool(false), None)
            .unwrap();
    }
    app.session.select_all(0, paths.to_vec()).unwrap();
    pinned(&mut app, &["Size", "Colour", "Bold", "Italic"]);
    let order = app.session.history.undo_len();
    let label = texts(&mut app)
        .into_iter()
        .find(|(t, r)| t == "Bold" && r.left() > SCREEN.x - 350.0)
        .unwrap()
        .1;
    let out = frame(&mut app, input(vec![]));
    let check = out
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            egui::Shape::Rect(r)
                if r.rect.left() > label.right()
                    && (r.rect.center().y - label.center().y).abs() < 2.0
                    && (r.rect.width() - r.rect.height()).abs() < 1.0 =>
            {
                Some(r.rect)
            }
            _ => None,
        })
        .next()
        .unwrap();
    click_at(&mut app, check.center(), 1);
    let g = &app.session.project.graphs[0];
    assert!(g.title.font.bold && g.layers[0].legend.font.bold);
    assert_eq!(app.session.history.undo_len(), order + 1);
}

#[test]
fn essentials_stay_visible_at_minimum_width_in_both_themes() {
    use novaplot_session::prefs::{PanelLayout, ThemeChoice};
    for theme in [ThemeChoice::Light, ThemeChoice::Dark] {
        let mut app = test_app();
        app.session.prefs.edit(|p| {
            p.theme = theme;
            p.window.panels.insert(
                "inspector".into(),
                PanelLayout {
                    visible: true,
                    size: *INSPECTOR_WIDTH.start(),
                },
            );
        });
        app.restore_layout();
        select(&mut app, "layer:0/axes/bottom");
        let labels = [
            "From",
            "To",
            "Scale",
            "Major step",
            "Minor ticks per step",
            "Title",
            "Display unit",
        ];
        pinned(&mut app, &labels);
        let before = text_rect(&mut app, "Objects");
        wheel_at(
            &mut app,
            egui::pos2(SCREEN.x - 60.0, SCREEN.y - 85.0),
            egui::vec2(0.0, -180.0),
            egui::Modifiers::NONE,
        );
        assert_eq!(text_rect(&mut app, "Objects"), before);
        wheel_at(
            &mut app,
            egui::pos2(SCREEN.x - 60.0, SCREEN.y - 85.0),
            egui::vec2(0.0, 360.0),
            egui::Modifiers::NONE,
        );
        idle(&mut app, 20);
        pinned(&mut app, &labels);
    }
}
