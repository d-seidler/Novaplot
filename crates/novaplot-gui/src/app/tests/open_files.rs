//! File › Open takes projects and data files (QOL-79); the macOS bundle declares the file
//! types it opens (QOL-80).

use super::*;

/// A fresh folder for the files of one test.
fn folder(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("novaplot-gui-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// QOL-79: the dialog of File › Open lists everything Novaplot opens: projects and every
/// importable data file, each group also on its own.
#[test]
fn open_dialog_offers_projects_and_data_files() {
    let filters = crate::system_open::open_filters();
    let names: Vec<&str> = filters.iter().map(|(n, _)| *n).collect();
    assert_eq!(
        names,
        [
            "All supported",
            "Novaplot project",
            "Data files",
            "All files"
        ]
    );
    let all = &filters[0].1;
    assert!(all.contains(&novaplot_session::file::EXTENSION));
    for ext in novaplot_io::EXTENSIONS {
        assert!(all.contains(ext), "{ext} missing in All supported");
    }
    assert!(all.contains(&"uniplot"));
    assert_eq!(filters[1].1, ["novaplot", "uniplot"]);
    assert_eq!(filters[2].1, novaplot_io::EXTENSIONS);
    assert_eq!(filters[3].1, ["*"]);
}

/// QOL-79: a CSV file chosen in File › Open is imported exactly as when it is dropped onto
/// the window: the import dialog asks for the options, then a new workbook holds the data.
#[test]
fn opening_a_data_file_imports_it_as_a_drop_does() {
    let dir = folder("open-csv");
    let csv = dir.join("data.csv");
    std::fs::write(&csv, "x,y\n0,1.5\n1,2.5\n").unwrap();

    let mut dropped = test_app();
    run_frame(&mut dropped, vec![]);
    drop_files(&mut dropped, egui::pos2(40.0, 300.0), &[&csv]);

    let mut opened = test_app();
    run_frame(&mut opened, vec![]);
    let books = opened.session.project.workbooks.len();
    let msg = opened.open_files(vec![csv.clone()]);
    assert_eq!(msg, "Choose the import options.");
    assert!(
        opened.import.open && dropped.import.open,
        "the import dialog asks"
    );
    assert_eq!(opened.import.paths, dropped.import.paths);
    assert_eq!(opened.import.paths, std::slice::from_ref(&csv));

    // Import with the options shown: one new workbook with the numbers of the file.
    let options = opened.import.options.clone();
    let files = std::mem::take(&mut opened.import.paths);
    opened.import.open = false;
    opened.import_with(files, &options);
    assert_eq!(opened.session.project.workbooks.len(), books + 1);
    let y = &opened.session.project.workbooks[books].columns[1];
    assert_eq!(y.get(0).ok(), Some(novaplot_data::Value::F64(1.5)));
    std::fs::remove_dir_all(&dir).ok();
}

/// QOL-79: a project chosen in File › Open opens as before; chosen together with a data
/// file, the project opens and the data file is imported into it.
#[test]
fn opening_a_project_replaces_the_project() {
    let dir = folder("open-project");
    let file = dir.join(format!("saved.{}", novaplot_session::file::EXTENSION));
    let mut saved = Session::new(Project::demo());
    saved.save(Some(&file)).unwrap();
    let graphs = saved.project.graphs.len();

    let mut app = empty_app();
    run_frame(&mut app, vec![]);
    let msg = app.open_files(vec![file.clone()]);
    assert_eq!(msg, "Opened 1 file(s).");
    assert_eq!(app.session.project.graphs.len(), graphs);
    assert_eq!(app.session.file.as_deref(), Some(file.as_path()));
    assert!(open_tabs(&app).contains(&Tab::Graph(0)));

    let csv = dir.join("more.csv");
    std::fs::write(&csv, "a,b\n1,2\n").unwrap();
    let mut app = empty_app();
    app.open_files(vec![csv.clone(), file.clone()]);
    assert_eq!(app.session.file.as_deref(), Some(file.as_path()));
    assert!(app.import.open);
    assert_eq!(app.import.paths, [csv]);

    // Cancelled: nothing happens.
    assert_eq!(app.open_files(Vec::new()), "");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn legacy_projects_open_by_dialog_and_drop_and_save_to_a_sibling() {
    let dir = tempfile::tempdir().unwrap();
    let original = dir.path().join("experiment.uniplot");
    let new = original.with_extension("novaplot");
    novaplot_session::file::save(&Project::demo(), &original).unwrap();
    let before = std::fs::read(&original).unwrap();
    let mut dropped = empty_app();
    run_frame(&mut dropped, vec![]);
    drop_files(&mut dropped, egui::pos2(40.0, 300.0), &[&original]);
    assert_eq!(dropped.session.file.as_ref(), Some(&original));
    let mut app = empty_app();
    app.open_files(vec![original.clone()]);
    assert_eq!(app.session.file.as_ref(), Some(&original));
    assert_eq!(
        app.session.prefs.get().recent_files.first(),
        Some(&original)
    );
    app.session.add_column(0, "", "", Some("B * 2")).unwrap();
    let msg = command(&mut app, Cmd::SaveProject).unwrap();
    assert_eq!(app.session.file.as_ref(), Some(&new));
    assert_eq!(std::fs::read(&original).unwrap(), before);
    assert!(msg.contains("experiment.uniplot") && msg.contains("experiment.novaplot"));
    let notice = app.notices.last().unwrap();
    assert_eq!(notice.level, Level::Info);
    assert_eq!(notice.text, msg);
    assert_eq!(
        novaplot_session::file::load(&new).unwrap(),
        app.session.project
    );
}

/// QOL-80: the bundle owns `.novaplot` (with an exported type) and offers itself in "Open
/// with" for every data file it imports.
#[test]
fn macos_bundle_declares_the_file_types() {
    let plist = include_str!("../../../../../scripts/macos/Info.plist");
    assert!(plist.contains("<key>UTExportedTypeDeclarations</key>"));
    assert!(plist.contains("<string>org.novaplot.project</string>"));
    assert!(plist.contains("<key>CFBundleDocumentTypes</key>"));
    let ext = |e: &str| format!("<string>{e}</string>");
    assert!(plist.contains(&ext(novaplot_session::file::EXTENSION)));
    assert!(plist.contains(&ext("uniplot")));
    for e in novaplot_io::EXTENSIONS {
        assert!(plist.contains(&ext(e)), "{e} is not declared in Info.plist");
    }
    assert!(plist.contains("<string>Owner</string>"));
    assert!(plist.contains("<string>Viewer</string>"));
    assert!(plist.contains("<string>Alternate</string>"));
}
