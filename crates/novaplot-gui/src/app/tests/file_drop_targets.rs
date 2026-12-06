//! Files dragged from the system show where they will go and are imported there (SI-09):
//! a workbook frame takes them as new sheets (Alt: appended rows), a folder row of the
//! explorer files them in that folder, a graph frame plots them.

use super::*;
use crate::icons::*;

/// A canvas with the demo workbook and graph side by side.
fn canvas_app() -> NovaplotApp {
    let mut app = test_app();
    app.reset_frames(canvas::StartLayout::Demo);
    for (tab, rect) in [
        (Tab::Workbook(0), [10, 10, 260, 340]),
        (Tab::Graph(0), [290, 10, 350, 340]),
    ] {
        let id = app.frame_owner(tab).unwrap();
        app.session.move_frame(id, rect).unwrap();
    }
    run_frame(&mut app, vec![]);
    app
}

/// A new empty folder for the files of test `name`.
fn folder(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("novaplot-gui-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A point inside the body of the frame of `tab` (below its title bar).
fn in_frame(app: &mut NovaplotApp, tab: Tab) -> egui::Pos2 {
    title_bar(app, tab).center() + egui::vec2(0.0, 80.0)
}

/// Lets `files` hover over the window at `p` with `modifiers` held for one frame and returns
/// the texts drawn.
fn hover_files(
    app: &mut NovaplotApp,
    p: egui::Pos2,
    files: &[&std::path::Path],
    modifiers: egui::Modifiers,
) -> Vec<String> {
    let mut input = input(vec![
        egui::Event::ModifiersChanged(modifiers),
        egui::Event::PointerMoved(p),
    ]);
    input.hovered_files = files
        .iter()
        .map(|f| egui::HoveredFile {
            path: Some(f.to_path_buf()),
            ..Default::default()
        })
        .collect();
    frame(app, input)
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            egui::Shape::Text(t) => Some(t.galley.text().to_owned()),
            _ => None,
        })
        .collect()
}

/// Drops `files` at `p` with `modifiers` held.
fn drop_with(
    app: &mut NovaplotApp,
    p: egui::Pos2,
    files: &[&std::path::Path],
    modifiers: egui::Modifiers,
) {
    run_frame(app, vec![egui::Event::ModifiersChanged(modifiers)]);
    drop_files(app, p, files);
    run_frame(
        app,
        vec![egui::Event::ModifiersChanged(egui::Modifiers::NONE)],
    );
}

#[test]
fn a_file_dropped_on_a_workbook_frame_becomes_a_new_sheet() {
    let dir = folder("drop-sheet");
    let f = dir.join("run7.csv");
    std::fs::write(&f, "t,U\n0,1\n1,2\n").unwrap();
    let mut app = canvas_app();
    let book = app.session.project.workbooks[0].book_name().to_owned();
    let at = in_frame(&mut app, Tab::Workbook(0));

    let shown = hover_files(&mut app, at, &[&f], egui::Modifiers::NONE);
    let label = format!("Add as new sheet of {book}");
    assert!(shown.contains(&label), "{shown:?}");
    assert!(!shown.iter().any(|t| t == "Drop files to import them"));

    let (books, steps) = (
        app.session.project.workbooks.len(),
        app.session.history.undo_len(),
    );
    drop_files(&mut app, at, &[&f]);
    let p = &app.session.project;
    assert_eq!(p.workbooks.len(), books + 1);
    assert_eq!(p.sheets_of(0).len(), 2, "a sheet of the same workbook");
    assert_eq!(p.workbooks[1].sheet_name(), "run7");
    assert_eq!(app.session.history.undo_len(), steps + 1, "one undo step");
    assert!(!app.import.open, "no dialog");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn alt_appends_rows_only_when_the_columns_match() {
    let dir = folder("drop-append");
    let mut app = canvas_app();
    let n = app.session.project.workbooks[0].columns.len();
    let rows = app.session.project.workbooks[0].columns[0].len();
    let header: Vec<String> = (0..n).map(|j| format!("c{j}")).collect();
    let line: Vec<String> = (0..n).map(|j| j.to_string()).collect();
    let fits = dir.join("fits.csv");
    std::fs::write(
        &fits,
        format!(
            "{}\n{}\n{}\n",
            header.join(","),
            line.join(","),
            line.join(",")
        ),
    )
    .unwrap();
    let wide = dir.join("wide.csv");
    std::fs::write(
        &wide,
        format!("{},x\n{},9\n", header.join(","), line.join(",")),
    )
    .unwrap();
    let name = app.session.project.workbooks[0].name.clone();
    let book = app.session.project.workbooks[0].book_name().to_owned();
    let at = in_frame(&mut app, Tab::Workbook(0));

    let shown = hover_files(&mut app, at, &[&fits], egui::Modifiers::ALT);
    assert!(
        shown.contains(&format!("Append rows to {name}")),
        "{shown:?}"
    );
    let shown = hover_files(&mut app, at, &[&wide], egui::Modifiers::ALT);
    assert!(
        shown.contains(&format!("Add as new sheet of {book}")),
        "a wider file cannot be appended: {shown:?}"
    );

    let books = app.session.project.workbooks.len();
    drop_with(&mut app, at, &[&fits], egui::Modifiers::ALT);
    let wb = &app.session.project.workbooks[0];
    assert_eq!(app.session.project.workbooks.len(), books, "no new sheet");
    assert_eq!(wb.columns[0].len(), rows + 2);
    assert_eq!(wb.columns[1].to_f64_vec()[rows], 1.0);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_file_dropped_on_a_folder_row_is_filed_there() {
    let dir = folder("drop-folder");
    let f = dir.join("probe.csv");
    std::fs::write(&f, "t,U\n0,1\n1,2\n").unwrap();
    let mut app = test_app();
    app.session.new_folder("", "Samples").unwrap();
    run_frame(&mut app, vec![]);
    let row = text_rect(&mut app, &format!("{IC_FOLDER} Samples")).center();

    let shown = hover_files(&mut app, row, &[&f], egui::Modifiers::NONE);
    assert!(
        shown.iter().any(|t| t == "Import into folder Samples"),
        "{shown:?}"
    );

    let (books, steps) = (
        app.session.project.workbooks.len(),
        app.session.history.undo_len(),
    );
    drop_files(&mut app, row, &[&f]);
    let p = &app.session.project;
    assert_eq!(p.workbooks.len(), books + 1);
    let filed: Vec<(&str, &str)> = p
        .workbooks
        .iter()
        .map(|w| (w.name.as_str(), w.doc.folder.as_str()))
        .collect();
    assert!(
        filed
            .iter()
            .any(|(n, f)| n.starts_with("probe") && *f == "Samples"),
        "{filed:?}"
    );
    assert_eq!(app.session.history.undo_len(), steps + 1, "one undo step");
    assert!(!app.import.open, "no dialog");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_graph_frame_says_which_layer_and_elsewhere_the_window_says_import() {
    let dir = folder("drop-graph-label");
    let f = dir.join("probe.csv");
    std::fs::write(&f, "t,U\n0,1\n1,2\n").unwrap();
    let mut app = canvas_app();
    let graph = app.session.project.graphs[0].name.clone();
    let (body, _): (egui::Rect, u64) = app.ctx.data(|d| d.get_temp(graph_canvas_id(0))).unwrap();
    let shown = hover_files(&mut app, body.center(), &[&f], egui::Modifiers::NONE);
    assert!(
        shown.contains(&format!("Import and plot in layer 1 of {graph}")),
        "{shown:?}"
    );

    // Between the frames there is no target: the veil as before, Shift says how it imports.
    let between = egui::pos2(body.min.x - 15.0, body.center().y);
    let shown = hover_files(&mut app, between, &[&f], egui::Modifiers::SHIFT);
    assert!(
        shown
            .iter()
            .any(|t| t == "Drop files to import them like last time"),
        "{shown:?}"
    );
    let _ = std::fs::remove_dir_all(dir);
}
