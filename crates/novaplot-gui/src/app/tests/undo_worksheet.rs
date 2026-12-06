//! Every worksheet plot and column role command changes the selected columns in one step.

use super::*;

#[test]
fn worksheet_plots_and_roles_round_trip() {
    for spec in COMMANDS
        .iter()
        .filter(|s| s.id.starts_with("plot.sheet_") || s.id.starts_with("column.role_"))
    {
        let mut app = test_app();
        app.open(Tab::Workbook(0));
        run_frame(&mut app, vec![]);
        let columns: &[usize] = match spec.id {
            "column.role_y" => &[0], // The demo's first column starts as X.
            "plot.sheet_double_y" => &[1, 2],
            _ => &[1],
        };
        let rows = app.session.project.workbooks[0].rows();
        app.grids
            .entry(0)
            .or_default()
            .select_column_set(columns, rows);
        let before = app.session.project.clone();
        command(&mut app, spec.cmd).unwrap(); // Also checks one step and exact replay.
        assert_ne!(
            app.session.project, before,
            "{} did not edit the worksheet or graph",
            spec.id
        );
    }
}
