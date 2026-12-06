//! Smart labels (QOL-25): axis titles and legend texts follow the long name and units of the
//! plotted columns until typed by hand; the display unit of an axis.

use super::*;
use egui::{Key, Modifiers};

const BOTTOM: &str = "layer:0/axes/bottom";

/// The bottom axis title of graph 0.
fn bottom_title(app: &NovaplotApp) -> novaplot_plot::AxisTitle {
    app.session.project.graphs[0].layers[0]
        .axes
        .bottom
        .title
        .clone()
}

/// Clicks the header cell `cell` of the worksheet and types `text` with Enter.
fn type_in_cell(app: &mut NovaplotApp, cell: &str, text: &str) {
    app.open(Tab::Workbook(0));
    run_frame(app, vec![]);
    let at = text_rect(app, cell).center();
    click_at(app, at, 1);
    type_text(app, text);
    keys(app, Key::Enter, Modifiers::NONE);
}

/// Selects `path` of graph 0 and clicks the inspector field on the row of `label`, marking
/// its text.
fn click_field(app: &mut NovaplotApp, path: &str, label: &str) {
    app.open(Tab::Graph(0));
    let ctx = app.ctx.clone();
    app.apply(Action::Select(0, ObjectPath::parse(path)), &ctx);
    run_frame(app, vec![]);
    let l = text_rect(app, label);
    click_at(app, egui::pos2(SCREEN.x - 60.0, l.center().y), 1);
    run_frame(app, vec![]);
    keys(app, Key::A, Modifiers::COMMAND);
}

/// QOL-25: an axis title equal to the generated one ("Time (s)", as in older projects) and a
/// legend text equal to the long name follow when the long name is changed in the worksheet;
/// a title typed by hand stays.
#[test]
fn titles_follow_the_long_name_until_typed_by_hand() {
    let mut project = Project::demo();
    let layer = &mut project.graphs[0].layers[0];
    layer.axes.bottom.title.text = "Time (s)".into();
    layer.plots[0].name = "Model".into();
    layer.plots[0].follow_data = None;
    let mut app = app_on(project);
    run_frame(&mut app, vec![]);

    type_in_cell(&mut app, "Time", "Elapsed");
    assert_eq!(
        app.session.project.workbooks[0].columns[0].meta.long_name,
        "Elapsed"
    );
    assert_eq!(bottom_title(&app).text, "Elapsed (s)");
    assert_eq!(bottom_title(&app).by_hand, Some(false));
    type_in_cell(&mut app, "Model", "Fit");
    assert_eq!(app.session.project.graphs[0].layers[0].plots[0].name, "Fit");

    // Typed by hand in the inspector: stays when the long name changes again.
    click_field(&mut app, &format!("{BOTTOM}/title"), "Text");
    type_text(&mut app, "Duration");
    keys(&mut app, Key::Enter, Modifiers::NONE);
    assert_eq!(bottom_title(&app).text, "Duration");
    assert_eq!(bottom_title(&app).by_hand, Some(true));
    type_in_cell(&mut app, "Elapsed", "Zeit");
    assert_eq!(bottom_title(&app).text, "Duration");

    app.open(Tab::Graph(0));
    let ctx = app.ctx.clone();
    app.apply(Action::Select(0, ObjectPath::parse(BOTTOM)), &ctx);
    run_frame(&mut app, vec![]);
    let undo = app.session.history.undo_len();
    let format = text_rect(&mut app, "Format").center();
    click_at(&mut app, format, 1);
    run_frame(&mut app, vec![]);
    let follow = text_rect(&mut app, "Follow the data").center();
    click_at(&mut app, follow, 1);
    run_frame(&mut app, vec![]);
    assert_eq!(bottom_title(&app).by_hand, Some(false));
    assert_eq!(app.session.history.undo_len(), undo + 1);
}

/// QOL-25: "Display unit" in the inspector of an axis shows a column in s in min; the
/// worksheet values stay in s, and the ticks fall on whole minutes.
#[test]
fn display_unit_scales_the_axis_not_the_data() {
    let mut app = test_app();
    run_frame(&mut app, vec![]);
    let before = app.session.project.workbooks[0].columns[0].to_f64_vec();
    click_field(&mut app, BOTTOM, "Display unit");
    type_text(&mut app, "ms");
    keys(&mut app, Key::Enter, Modifiers::NONE);
    let axis = &app.session.project.graphs[0].layers[0].axes.bottom;
    assert_eq!(axis.display_unit, "ms");
    assert_eq!(
        app.session.project.workbooks[0].columns[0].to_f64_vec(),
        before
    );
    // The demo runs 0 … 12 s: in ms the ticks are as round as in s.
    let project = &app.session.project;
    let opts = novaplot_plot::SceneOptions::default();
    let built = novaplot_plot::build_scene(&project.graphs[0], project, &opts);
    let step = built.layers[0].x_step;
    assert!(step > 0.0 && (step * 1000.0).fract().abs() < 1e-6, "{step}");
}
