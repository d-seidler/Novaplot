//! Reshaping in the operation pane (QOL-06): the Data menu commands open it on the active
//! sheet with the guessed columns, the preview arrives, the main button gives the result of
//! the old dialog (a new sheet, made active), "Replace this sheet" keeps the old unrecorded
//! path, and Change parameters… on the result sheet replaces it in place.

use super::*;
use novaplot_data::{Column, ColumnMeta};
use novaplot_session::{Aggregate, ReduceRows, ReshapeOp, ReshapeSpec, empty_workbook};

/// A project with sheet `Table`: id (text), key (text), A (numbers).
fn data() -> Project {
    let mut wb = empty_workbook("Table");
    wb.columns = vec![
        Column::from_text(["s1", "s2", "s1", "s2", "s3"]).with_meta(ColumnMeta::named("id")),
        Column::from_text(["a", "a", "b", "b", "a"]).with_meta(ColumnMeta::named("key")),
        Column::from_f64(vec![1.0, 2.0, 3.0, 4.0, 5.0]).with_meta(ColumnMeta::named("A")),
    ];
    let mut p = Project::empty();
    p.workbooks.push(wb);
    p
}

fn frames_until(app: &mut NovaplotApp, done: impl Fn(&NovaplotApp) -> bool) {
    let start = std::time::Instant::now();
    while !done(app) {
        assert!(start.elapsed().as_secs() < 20, "timed out");
        run_frame(app, vec![]);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

/// The lowest text `text` on screen (the main button below the pane's heading).
fn lowest(app: &mut NovaplotApp, text: &str) -> egui::Rect {
    texts(app)
        .into_iter()
        .filter(|(t, _)| t == text)
        .max_by(|a, b| a.1.min.y.total_cmp(&b.1.min.y))
        .unwrap_or_else(|| panic!("{text} on screen"))
        .1
}

/// The values of every column of `wb`, comparable with NaN (text cells).
fn values(wb: &novaplot_session::Workbook) -> Vec<(String, String)> {
    wb.columns
        .iter()
        .map(|c| {
            let v: Vec<String> = (0..c.len())
                .map(|r| format!("{:?}", c.get(r).ok()))
                .collect();
            (c.meta.short_name.clone(), v.join(";"))
        })
        .collect()
}

/// Data › Pivot table…: the pane opens on the sheet with the guessed keys, the preview
/// arrives, and the main button writes the same sheet as the old dialog, made active, as one
/// recorded undo step.
#[test]
fn pivot_from_the_data_menu() {
    let mut app = app_on(data());
    app.open(Tab::Workbook(0));
    run_frame(&mut app, vec![]);
    let menu = text_rect(&mut app, "Data").center();
    click_at(&mut app, menu, 1);
    run_frame(&mut app, vec![]);
    let item = text_rect(&mut app, "Pivot table…").center();
    click_at(&mut app, item, 1);
    run_frame(&mut app, vec![]);
    assert!(app.op_pane.open);
    assert_eq!(app.op_pane.op, "reshape");
    assert_eq!(app.op_pane.replace, Some(false));
    let o = &app.op_pane.options;
    assert_eq!(
        (&o["kind"], &o["row_key"], &o["col_key"], &o["value"]),
        (
            &serde_json::json!("pivot"),
            &serde_json::json!("id"),
            &serde_json::json!("key"),
            &serde_json::json!("A")
        )
    );
    // Only the options of a pivot table are shown, the columns as pickers.
    run_frame(&mut app, vec![]);
    assert!(find_text(&mut app, |t| t == "Row key").is_some());
    assert!(find_text(&mut app, |t| t == "Other sheet").is_none());
    assert!(find_text(&mut app, |t| t == "Replace this sheet").is_some());
    frames_until(&mut app, |a| a.op_pane.preview().is_some_and(|r| r.is_ok()));

    // What the old dialog wrote.
    let spec = ReshapeSpec {
        book: 0,
        op: ReshapeOp::Pivot {
            row_key: 0,
            col_key: 1,
            value: 2,
            agg: Aggregate::Mean,
        },
        replace: false,
    };
    let mut before = novaplot_session::Session::new(data());
    let at = before.reshape_sheet(&spec).unwrap();

    let button = lowest(&mut app, "Reshape");
    click_at(&mut app, button.center(), 1);
    run_frame(&mut app, vec![]);
    assert!(!app.op_pane.open, "closes on success");
    let s = &app.session;
    assert_eq!(s.project.workbooks.len(), 2);
    assert_eq!(s.active_book, Some(1), "the new sheet is active");
    assert_eq!(
        s.project.workbooks[1].name,
        before.project.workbooks[at].name
    );
    assert_eq!(
        values(&s.project.workbooks[1]),
        values(&before.project.workbooks[at])
    );
    assert_eq!(s.project.operations.len(), 1, "recorded");
    assert_eq!(s.history.undo_label(), Some("Pivot table"));
}

/// "Replace this sheet" replaces the columns of the sheet itself, not recorded, as before.
#[test]
fn replace_this_sheet_keeps_the_old_path() {
    let mut app = app_on(data());
    app.open(Tab::Workbook(0));
    command(&mut app, Cmd::RemoveDuplicates).unwrap();
    run_frame(&mut app, vec![]);
    let tick = text_rect(&mut app, "Replace this sheet").center();
    click_at(&mut app, tick, 1);
    run_frame(&mut app, vec![]);
    assert_eq!(app.op_pane.replace, Some(true));
    // Key columns: id only.
    app.op_pane.options["key_columns"] = serde_json::json!("id");
    run_frame(&mut app, vec![]);
    let button = lowest(&mut app, "Reshape");
    click_at(&mut app, button.center(), 1);
    run_frame(&mut app, vec![]);
    assert!(!app.op_pane.open, "{:?}", app.op_pane.error);
    let s = &app.session;
    assert_eq!(s.project.workbooks.len(), 1, "no new sheet");
    assert_eq!(s.project.workbooks[0].rows(), 3, "s1, s2, s3");
    assert!(s.project.operations.is_empty(), "not recorded");
}

/// Change parameters… on a column of the result sheet reopens the pane on its record (no
/// "Replace this sheet"); Apply replaces the sheet's values in place.
#[test]
fn change_parameters_replaces_the_reshape_in_place() {
    let mut app = test_app();
    let rows = app.session.project.workbooks[0].rows();
    let spec = ReshapeSpec {
        book: 0,
        op: ReshapeOp::ReduceRows(ReduceRows::EveryNth(10)),
        replace: false,
    };
    let at = app.session.reshape_sheet(&spec).unwrap();
    let books = app.session.project.workbooks.len();
    app.retarget_tabs();
    app.open(Tab::Workbook(at));
    app.grids.entry(at).or_default().select_block(0..1, 0..1);
    command(&mut app, Cmd::ChangeParameters).unwrap();
    assert!(app.op_pane.open && app.op_pane.record == Some(0));
    assert_eq!(app.op_pane.replace, None);
    assert_eq!(app.op_pane.options["rows"], 10);
    app.op_pane.options["rows"] = serde_json::json!(5);
    run_frame(&mut app, vec![]);
    assert!(find_text(&mut app, |t| t == "Replace this sheet").is_none());
    let apply = text_rect(&mut app, "Apply");
    click_at(&mut app, apply.center(), 1);
    run_frame(&mut app, vec![]);
    assert!(!app.op_pane.open, "{:?}", app.op_pane.error);
    let s = &app.session;
    assert_eq!(s.project.workbooks.len(), books, "in place");
    assert_eq!(s.project.workbooks[at].rows(), rows.div_ceil(5));
    assert_eq!(s.project.operations[0].options["rows"], 5);
}
