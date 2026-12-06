//! Worksheet gestures and dialogs that act on worksheets.

use super::*;

/// Dropped text files open the import dialog, whose options apply to every file; without
/// asking (command line) they are imported right away.
#[test]
fn dropped_text_files_open_the_import_dialog() {
    let dir = std::env::temp_dir().join(format!("novaplot-app-import-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (a, b) = (dir.join("a.csv"), dir.join("b.csv"));
    std::fs::write(&a, "x;y\n1;2\n").unwrap();
    std::fs::write(&b, "x;y\n3;4\n").unwrap();
    let mut app = test_app();
    let books = app.session.project.workbooks.len();
    app.import_paths(vec![a.clone(), b.clone()], true);
    assert!(app.import.open);
    assert_eq!(app.import.paths, [a.clone(), b.clone()]);
    assert_eq!(app.session.project.workbooks.len(), books, "nothing yet");
    let options = novaplot_io::CsvOptions {
        header_rows: Some(0),
        ..Default::default()
    };
    app.import_with(app.import.paths.clone(), &options);
    assert_eq!(app.session.project.workbooks.len(), books + 2);
    let wb = app.session.project.workbooks.last().unwrap();
    assert_eq!(wb.columns[0].len(), 2, "the options apply to every file");
    // Without asking (command line), files are imported right away.
    app.import.open = false;
    app.import_paths(vec![a], false);
    assert!(!app.import.open);
    assert_eq!(app.session.project.workbooks.len(), books + 3);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Regression: deleting a workbook before the one the smoothing or math dialog was opened
/// on made it act on another workbook.
#[test]
fn op_pane_follows_its_workbook() {
    let mut app = test_app();
    let b = app
        .session
        .add_workbook(Project::demo().workbooks[0].clone());
    app.retarget_tabs();
    let id = app.session.project.workbooks[b].doc.id;
    app.op_pane
        .open(&app.session, "smooth", id, vec!["B".into()], None)
        .unwrap();
    let ctx = app.ctx.clone();
    app.apply(Action::Doc(DocOp::DeleteBook(0)), &ctx);
    assert_eq!(
        app.session.project.sheet_pos(app.op_pane.sheet),
        Some(b - 1),
        "by id"
    );
    assert!(app.op_pane.open);
    app.apply(Action::Doc(DocOp::DeleteBook(b - 1)), &ctx);
    run_frame(&mut app, vec![]);
    assert!(!app.op_pane.open);
}

/// Regression: dropping cells where they were recorded an undo step.
#[test]
fn cell_drop_onto_its_own_position_does_nothing() {
    let mut app = test_app();
    let revision = app.session.revision();
    for copy in [false, true] {
        app.apply_drop(DropAction::MoveCells {
            book: 0,
            cols: 0..2,
            rows: 1..3,
            to_col: 0,
            to_row: 1,
            copy,
        })
        .unwrap();
    }
    assert_eq!(app.session.revision(), revision);
    assert!(app.session.history.undo_label().is_none());
    // A real move still is one.
    app.apply_drop(DropAction::MoveCells {
        book: 0,
        cols: 0..2,
        rows: 1..3,
        to_col: 0,
        to_row: 2,
        copy: false,
    })
    .unwrap();
    assert!(app.session.history.undo_label().is_some());
}

#[test]
fn undo_with_an_open_cell_editor_undoes_that_edit() {
    let mut app = test_app();
    let ctx = app.ctx.clone();
    let short = app.session.add_column(0, "New", "", None).unwrap();
    let col = app.session.project.workbooks[0].columns.len() - 1;
    let value = |app: &NovaplotApp| {
        app.session.project.workbooks[0]
            .column(&short)
            .map(|c| c.to_f64_vec()[0])
    };
    assert!(value(&app).unwrap().is_nan());
    let wb = app.session.project.workbooks[0].clone();
    app.grids.entry(0).or_default().edit_cell(&wb, col, 0, "42");
    // Toolbar/menu Undo: the edit is committed first, then exactly that edit is undone;
    // the added column stays (before: it was removed and the edit applied elsewhere).
    app.apply(Action::Run(Cmd::Undo), &ctx);
    assert!(!app.grids[&0].is_editing());
    assert!(value(&app).unwrap().is_nan(), "column kept, edit undone");
    app.apply(Action::Run(Cmd::Redo), &ctx);
    assert_eq!(value(&app), Some(42.0));
    // An edit left open while the columns change (here by AI) is dropped rather than
    // applied to the column that now has its index.
    let wb = app.session.project.workbooks[0].clone();
    app.grids.entry(0).or_default().edit_cell(&wb, 1, 1, "7");
    app.session.delete_columns(0, &[0]).unwrap();
    let wb = app.session.project.workbooks[0].clone();
    let events = app.grids.get_mut(&0).unwrap().finish_edit(&wb);
    assert!(events.is_empty(), "{events:?}");
}

/// QOL-65, QOL-69: in a worksheet Ctrl/⌘+D fills down, Ctrl/⌘++ / Ctrl/⌘+− insert and
/// delete, Shift+Space / Ctrl+Space select rows and columns; on a graph Ctrl/⌘++ still
/// zooms.
#[test]
fn worksheet_keys_fill_insert_delete_and_select() {
    let mut app = test_app();
    app.open(Tab::Workbook(0));
    run_frame(&mut app, vec![]);
    assert_eq!(front(&app), Some(Tab::Workbook(0)));
    let cmd = egui::Modifiers::COMMAND;
    let wb = |app: &NovaplotApp| app.session.project.workbooks[0].clone();
    app.grids.entry(0).or_default().select_block(1..2, 0..4);
    let v0 = wb(&app).columns[1].get(0).unwrap();
    let undo = app.session.history.undo_len();
    run_frame(&mut app, vec![key_with(egui::Key::D, cmd)]);
    for i in 1..4 {
        assert_eq!(wb(&app).columns[1].get(i).unwrap(), v0);
    }
    assert_eq!(app.session.history.undo_len(), undo + 1);

    // Shift+Space selects rows 1–4 (the grid has the focus), Ctrl/⌘+− deletes them.
    let rows = wb(&app).rows();
    app.grids.entry(0).or_default().want_focus = true;
    run_frame(&mut app, vec![]);
    run_frame(
        &mut app,
        vec![key_with(egui::Key::Space, egui::Modifiers::SHIFT)],
    );
    run_frame(&mut app, vec![key_with(egui::Key::Minus, cmd)]);
    assert_eq!(wb(&app).rows(), rows - 4);

    // Ctrl+Space selects column B, Ctrl/⌘++ inserts an empty column before it.
    let ncols = wb(&app).columns.len();
    app.grids.entry(0).or_default().go_to(1, 2);
    run_frame(
        &mut app,
        vec![key_with(egui::Key::Space, egui::Modifiers::CTRL)],
    );
    run_frame(&mut app, vec![key_with(egui::Key::Plus, cmd)]);
    let after = wb(&app);
    assert_eq!(after.columns.len(), ncols + 1);
    assert_eq!(after.columns[1].missing_count(), after.columns[1].len());

    // On a graph the same key zooms the page view.
    app.open(Tab::Graph(0));
    run_frame(&mut app, vec![]);
    let zoom = app.views.get(&0).map_or(1.0, |v| v.zoom);
    run_frame(&mut app, vec![key_with(egui::Key::Plus, cmd)]);
    assert!(app.views[&0].zoom > zoom);
    assert_eq!(wb(&app).columns.len(), ncols + 1);
}

/// QOL-66: a formula typed into a cell that is refused shows its error above the grid and
/// changes nothing; a valid one becomes the column formula.
#[test]
fn formula_typed_into_a_cell_sets_the_column_or_shows_the_error() {
    let mut app = test_app();
    let ctx = app.ctx.clone();
    let before = app.session.project.clone();
    let set = |formula: &str| GridEvent::SetFormula {
        column: 2,
        formula: formula.into(),
    };
    app.apply(Action::Grid(0, set("nosuchcolumn * 2")), &ctx);
    assert_eq!(app.session.project, before);
    assert!(app.grids[&0].shows_formula_error());
    app.apply(Action::Grid(0, set("A * 2")), &ctx);
    let c = &app.session.project.workbooks[0].columns[2];
    assert_eq!(c.meta.formula.as_deref(), Some("A * 2"));
}
