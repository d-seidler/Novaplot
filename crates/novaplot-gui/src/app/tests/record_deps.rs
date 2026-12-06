//! Operation records in the dependency graph (O-4): a row filter set from the column header
//! re-runs the analyses of the sheet in auto mode, and one undo takes filter and new result
//! back.

use super::*;
use crate::icons::IC_FILTER;
use novaplot_session::operations::Inputs;

/// The columns of the result sheet of record 0.
fn result(app: &NovaplotApp) -> Vec<novaplot_data::Column> {
    let s = session(app);
    let id = s.project.operations[0].output_sheets[0];
    s.project.sheet(id).expect("result sheet").columns.clone()
}

/// Statistics of column B (auto), then a range filter on A from the header button: the
/// statistics sheet follows the filter at once; undo brings the old statistics back.
#[test]
fn a_header_filter_reruns_the_statistics_of_the_sheet() {
    let mut app = test_app();
    let id = session(&app).project.workbooks[0].doc.id;
    session_mut(&mut app)
        .run_operation(
            "stats.describe",
            Inputs::column(id, "B"),
            serde_json::json!({}),
        )
        .unwrap();
    let before = result(&app);
    app.open(Tab::Workbook(0));
    run_frame(&mut app, vec![]);

    let funnel = texts(&mut app)
        .into_iter()
        .filter(|(t, _)| t == IC_FILTER)
        .map(|(_, r)| r)
        .min_by(|a, b| a.center().x.total_cmp(&b.center().x))
        .expect("filter button of column A")
        .center();
    click_at(&mut app, funnel, 1);
    type_text(&mut app, "1.98");
    let max = text_rect(&mut app, "Max");
    click_at(&mut app, max.right_center() + egui::vec2(30.0, 0.0), 1);
    type_text(&mut app, "3.02");
    let apply = text_rect(&mut app, "Apply").center();
    click_at(&mut app, apply, 1);
    run_frame(&mut app, vec![]);

    assert_eq!(session(&app).project.workbooks[0].view.filters.len(), 1);
    assert_ne!(result(&app), before, "the statistics follow the filter");
    command(&mut app, Cmd::Undo).unwrap();
    assert!(session(&app).project.workbooks[0].view.filters.is_empty());
    assert_eq!(result(&app), before);
}
