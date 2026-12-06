//! The diffraction command opens the correction pane on the pole sheet's XYZ assignments.

use super::*;

#[test]
fn correct_pole_sheet_from_the_operation_pane() {
    let mut app = test_app();
    let sheet = app.session.add_example_data("pole-figure").unwrap();
    app.retarget_tabs();
    app.open(Tab::Workbook(sheet));
    command(&mut app, Cmd::XrdPoleCorrect).unwrap();
    assert_eq!(app.op_pane.columns, ["C", "B", "A"]);
    app.op_pane.options["plot"] = true.into();
    app.op_pane.options["symmetry_fold"] = 6.into();
    run_frame(&mut app, vec![]);
    await_previews(&mut app);
    let graphs = app.session.project.graphs.len();
    let steps = app.session.history.undo_steps();
    keys(&mut app, egui::Key::Enter, egui::Modifiers::NONE);
    assert!(!app.op_pane.open);
    assert_eq!(app.session.history.undo_steps(), steps + 1);
    assert_eq!(app.session.project.graphs.len(), graphs + 1);
    let plot = &app.session.project.graphs[graphs].layers[0].plots[0];
    assert_eq!(plot.kind, novaplot_plot::PlotKind::PolarMap);
    assert_eq!(plot.z_column, "D");
}
