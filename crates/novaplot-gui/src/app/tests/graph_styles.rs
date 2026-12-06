//! Format › Styles (F-11, QOL-20): styles as menu entries, Save style as…, Apply style to all
//! graphs…, Scale all fonts….

use super::*;

fn page(app: &NovaplotApp, g: usize, key: &str) -> Value {
    ObjectPath::parse("page")
        .get(&app.session.project.graphs[g], key)
        .unwrap()
}

/// Opens Format › Styles and clicks `entry` in it.
fn styles_menu(app: &mut NovaplotApp, entry: &str) {
    let format = text_rect(app, "Format").center();
    click_at(app, format, 1);
    run_frame(app, vec![]);
    let styles = text_rect(app, "Styles").center();
    click_at(app, styles, 1);
    run_frame(app, vec![]);
    let item = text_rect(app, entry).center();
    click_at(app, item, 1);
    run_frame(app, vec![]);
}

/// A preset is an entry of Format › Styles: one click gives the graph its look, one undo step.
#[test]
fn preset_from_the_styles_menu() {
    let mut app = test_app();
    app.session.active_graph = Some(0);
    run_frame(&mut app, vec![]);
    let steps = app.session.history.undo_labels().len();
    styles_menu(&mut app, "Presentation");
    assert_eq!(page(&app, 0, "width"), Value::Float(254.0));
    assert_eq!(app.session.history.undo_labels().len(), steps + 1);
}

/// Save style as… asks a name; the saved style is then in Apply style to all graphs…, which
/// gives every graph its look in one step.
#[test]
fn saved_style_applies_to_all_graphs() {
    let mut app = test_app();
    app.session.active_graph = Some(0);
    let other = session_mut(&mut app).new_empty_graph();
    let s = session_mut(&mut app);
    let mut scatter = s.project.graphs[0].layers[0].plots[0].clone();
    scatter.kind = novaplot_plot::PlotKind::Scatter;
    let mut bars = scatter.clone();
    bars.kind = novaplot_plot::PlotKind::Column;
    s.project.graphs[other].layers[0].plots = vec![bars, scatter.clone()];
    scatter.symbol.size = 13.0;
    s.project.graphs[0].layers[0].plots = vec![scatter];
    app.session.active_graph = Some(0);
    session_mut(&mut app)
        .set_property(
            0,
            &ObjectPath::parse("page"),
            "height",
            Value::Float(61.0),
            None,
        )
        .unwrap();
    run_frame(&mut app, vec![]);
    styles_menu(&mut app, "Save style as…");
    assert!(app.argument_dialog.is_some());
    keys(&mut app, egui::Key::A, egui::Modifiers::COMMAND);
    type_text(&mut app, "Paper");
    keys(&mut app, egui::Key::Enter, egui::Modifiers::NONE);
    run_frame(&mut app, vec![]);
    assert!(app.argument_dialog.is_none());
    assert_eq!(app.session.project.styles[0].name, "Paper");

    styles_menu(&mut app, "Apply style to all graphs…");
    assert!(app.argument_dialog.is_some());
    let paper = text_rect(&mut app, "Paper").center();
    click_at(&mut app, paper, 1);
    run_frame(&mut app, vec![]);
    let steps = app.session.history.undo_labels().len();
    let apply = text_rect(&mut app, "Apply to all").center();
    click_at(&mut app, apply, 1);
    run_frame(&mut app, vec![]);
    assert!(app.argument_dialog.is_none());
    for g in 0..app.session.project.graphs.len() {
        assert_eq!(page(&app, g, "height"), Value::Float(61.0), "graph {g}");
    }
    let plots = &app.session.project.graphs[other].layers[0].plots;
    assert_eq!(plots[0].kind, novaplot_plot::PlotKind::Column);
    assert_eq!(plots[1].symbol.size, 13.0);
    assert_eq!(app.session.history.undo_labels().len(), steps + 1);
}

/// Scale all fonts…: a factor, then every font of the graph is that much larger; a factor that
/// is not a number keeps the dialog open with the error.
#[test]
fn scale_all_fonts_by_a_factor() {
    let mut app = test_app();
    app.session.active_graph = Some(0);
    let font = ObjectPath::parse("layer:0/axes/bottom/title/font");
    session_mut(&mut app)
        .set_property(0, &font, "size", Value::Float(10.0), None)
        .unwrap();
    run_frame(&mut app, vec![]);
    command(&mut app, Cmd::ScaleFonts).unwrap();
    run_frame(&mut app, vec![]);
    keys(&mut app, egui::Key::A, egui::Modifiers::COMMAND);
    type_text(&mut app, "lots");
    keys(&mut app, egui::Key::Enter, egui::Modifiers::NONE);
    run_frame(&mut app, vec![]);
    assert!(app.argument_dialog.as_ref().unwrap().error.is_some());
    let p150 = text_rect(&mut app, "150 %").center();
    click_at(&mut app, p150, 1);
    run_frame(&mut app, vec![]);
    let scale = text_rect(&mut app, "Scale").center();
    click_at(&mut app, scale, 1);
    run_frame(&mut app, vec![]);
    assert!(app.argument_dialog.is_none());
    assert_eq!(
        font.get(&app.session.project.graphs[0], "size").unwrap(),
        Value::Float(15.0)
    );
}

#[test]
fn scale_line_widths_can_include_bar_outlines_and_symbols() {
    use novaplot_plot::PlotKind;

    let mut app = test_app();
    let plots = &mut session_mut(&mut app).project.graphs[0].layers[0].plots;
    plots[0].kind = PlotKind::Column;
    plots[0].line.width = 2.0;
    plots[1].kind = PlotKind::Scatter;
    plots[1].symbol.size = 6.0;
    run_frame(&mut app, vec![]);
    styles_menu(&mut app, "Scale all line widths…");
    let include = text_rect(&mut app, "Include bar outlines and symbol sizes").center();
    click_at(&mut app, include, 1);
    run_frame(&mut app, vec![]);
    let factor = text_rect(&mut app, "150 %").center();
    click_at(&mut app, factor, 1);
    run_frame(&mut app, vec![]);
    let scale = text_rect(&mut app, "Scale").center();
    click_at(&mut app, scale, 1);
    run_frame(&mut app, vec![]);
    let plots = &app.session.project.graphs[0].layers[0].plots;
    // At 150 %, each selected measurement increases by half (point units).
    assert_eq!(plots[0].line.width, 3.0);
    assert_eq!(plots[1].symbol.size, 9.0);
}
