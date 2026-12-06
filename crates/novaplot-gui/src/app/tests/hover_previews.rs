//! SI-18: hovering formatting choices changes only the displayed graph.

use super::*;

#[test]
fn style_waits_for_dwell_and_leaving_restores_the_original() {
    let mut app = test_app();
    app.session.active_graph = Some(0);
    for label in ["Format", "Styles"] {
        let at = text_rect(&mut app, label).center();
        click_at(&mut app, at, 1);
        run_frame(&mut app, vec![]);
    }
    let at = text_rect(&mut app, "Presentation").center();
    let original = app.session.project.graphs[0].clone();
    let revision = app.session.revision();
    let history = app.session.history.undo_labels().len();
    let modified = app.session.is_modified();
    let body = app.doc_rect;
    let original_page = super::canvas_frames::page_in(&mut app, body);
    hover_at(&mut app, at, 6);
    assert!(app.views[&0].preview.is_none());
    hover_at(&mut app, at, 16);
    let page = ObjectPath::parse("page");
    let preview = app.views[&0].preview.as_ref().unwrap();
    assert_eq!(page.get(preview, "width").unwrap(), Value::Float(254.0));
    assert_ne!(original, *preview);
    let drawn = super::canvas_frames::page_in(&mut app, body);
    assert!((drawn.aspect_ratio() - 254.0 / 143.0).abs() < 0.02);
    assert_eq!(original, app.session.project.graphs[0]);
    hover_at(&mut app, egui::pos2(1.0, 799.0), 1);
    assert!(app.views[&0].preview.is_none());
    assert_eq!(original, app.session.project.graphs[0]);
    assert_eq!(super::canvas_frames::page_in(&mut app, body), original_page);
    assert_eq!(app.session.revision(), revision);
    assert_eq!(app.session.history.undo_labels().len(), history);
    assert_eq!(app.session.is_modified(), modified);
}

#[test]
fn plot_type_hover_respects_preference_and_click_commits_preview() {
    let mut app = test_app();
    let ctx = app.ctx.clone();
    let path = ObjectPath::parse("layer:0/plot:0");
    app.apply(Action::Select(0, path), &ctx);
    let original = app.session.project.graphs[0].layers[0].plots[0].kind;
    let cmd = NovaplotApp::PLOT_TYPE_BUTTONS
        .iter()
        .find(|(_, k)| *k == original)
        .unwrap()
        .0;
    let glyph = spec(cmd).icon.glyph();
    let labels = texts(&mut app);
    let (_, icon) = labels
        .iter()
        .filter(|(t, _)| t == glyph)
        .min_by(|a, b| a.1.min.y.total_cmp(&b.1.min.y))
        .unwrap();
    let arrow = labels
        .iter()
        .filter(|(t, r)| t == crate::icons::IC_DROPDOWN && r.left() > icon.right())
        .min_by(|a, b| a.1.min.x.total_cmp(&b.1.min.x))
        .unwrap()
        .1
        .center();
    click_at(&mut app, arrow, 1);
    let s = spec(Cmd::PlotAsColumn);
    let at = text_rect(&mut app, &format!("{}  {}", s.icon.glyph(), s.label)).center();
    app.session.prefs.edit(|p| p.hover_previews = false);
    hover_at(&mut app, at, 20);
    assert!(app.views[&0].preview.is_none());
    app.session.prefs.edit(|p| p.hover_previews = true);
    hover_at(&mut app, at, 20);
    let preview = app.views[&0].preview.clone().unwrap();
    assert_eq!(preview.layers[0].plots[0].kind, PlotKind::Column);
    assert_eq!(
        app.session.project.graphs[0].layers[0].plots[0].kind,
        original
    );
    let history = app.session.history.undo_labels().len();
    click_at(&mut app, at, 1);
    assert!(app.views[&0].preview.is_none());
    assert_eq!(app.session.project.graphs[0], preview);
    assert_eq!(app.session.history.undo_labels().len(), history + 1);
}

#[test]
fn palette_swatch_previews_the_inspected_line_colour() {
    let mut app = test_app();
    let path = ObjectPath::parse("layer:0/plot:0/line");
    app.apply(Action::Select(0, path.clone()), &app.ctx.clone());
    let original = path.get(&app.session.project.graphs[0], "color").unwrap();
    let Value::Color(colour) = original else {
        panic!()
    };
    let at = text_rect(&mut app, &colour.to_string()).center();
    click_at(&mut app, at, 1);
    run_frame(&mut app, vec![]);
    let rect = text_rect(&mut app, "Palette");
    let swatch = egui::pos2(rect.left() + 30.0, rect.bottom() + 12.0);
    hover_at(&mut app, swatch, 20);
    let preview = app.views[&0].preview.as_ref().unwrap();
    assert_eq!(
        path.get(preview, "color").unwrap(),
        Value::Color(novaplot_plot::PALETTE[1])
    );
    assert_eq!(
        path.get(&app.session.project.graphs[0], "color").unwrap(),
        original
    );
    assert!(app.session.prefs.get().recent_colors().is_empty());
    app.toggle_presentation(&app.ctx.clone());
    run_frame(&mut app, vec![]);
    let presentation = app.presentation.as_ref().unwrap();
    assert!(presentation.views[&0].preview.is_none());
    assert!(app.views[&0].preview.is_none());
}
