//! Import that ends in a graph (QOL-10) and remembered import settings (QOL-11).

use super::*;
use novaplot_plot::PlotKind;
use novaplot_session::prefs::import_key;
use novaplot_session::{ImportSettings, MultiFileLayout, PlotAfterImport};

/// A fresh folder for the files of one test.
fn folder(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("novaplot-gui-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Somewhere outside a graph: the project panel.
const PANEL: egui::Pos2 = egui::pos2(40.0, 300.0);

/// Clicks the text `text` drawn last (an entry of the open popup, a radio button, …).
fn click_text(app: &mut NovaplotApp, text: &str) {
    let at = text_rect(app, text).center();
    click_at(app, at, 1);
    run_frame(app, vec![]);
}

/// A file dropped in a test.
#[derive(Debug)]
struct Dropped(std::path::PathBuf);

impl egui::DroppedFile for Dropped {
    fn path(&self) -> &std::path::Path {
        &self.0
    }

    fn bytes(&self) -> Result<Vec<u8>, String> {
        std::fs::read(&self.0).map_err(|e| e.to_string())
    }
}

/// Drops `files` at `p` with Shift held, then releases Shift.
fn shift_drop(app: &mut NovaplotApp, p: egui::Pos2, files: &[&std::path::Path]) {
    let mut raw = input(vec![
        egui::Event::ModifiersChanged(egui::Modifiers::SHIFT),
        egui::Event::PointerMoved(p),
    ]);
    raw.dropped_files = files
        .iter()
        .map(|f| {
            let h: egui::DroppedFileHandle = std::sync::Arc::new(Dropped(f.to_path_buf()));
            h
        })
        .collect();
    frame(app, raw);
    run_frame(
        app,
        vec![egui::Event::ModifiersChanged(egui::Modifiers::NONE)],
    );
}

/// QOL-10: two files dropped at once open one import dialog; "Plot after import: Line" and
/// "One sheet, a column block per file" make one workbook with a block per file (the file
/// name as Long Name of its Y columns) and a graph of all Y columns, shown in front.
#[test]
fn several_files_import_into_one_sheet_and_end_in_a_graph() {
    let dir = folder("import-graph");
    let a = dir.join("run1.csv");
    let b = dir.join("run2.csv");
    std::fs::write(&a, "t,U\n0,1\n1,2\n2,3\n").unwrap();
    std::fs::write(&b, "t,U,I\n0,5,7\n1,6,8\n").unwrap();
    let mut app = test_app();
    run_frame(&mut app, vec![]);
    let (books, graphs) = (
        app.session.project.workbooks.len(),
        app.session.project.graphs.len(),
    );
    drop_files(&mut app, PANEL, &[&a, &b]);
    run_frame(&mut app, vec![]);
    assert!(app.import.open, "one dialog for both files");
    assert_eq!(app.import.paths, [a.clone(), b.clone()]);

    click_text(&mut app, "As last time (None)");
    click_text(&mut app, "Line");
    click_text(&mut app, "One sheet, a column block per file");
    assert_eq!(app.import.plot, Some(PlotAfterImport::Line));
    assert_eq!(app.import.layout, MultiFileLayout::Columns);
    keys(&mut app, egui::Key::Enter, egui::Modifiers::NONE);

    assert!(!app.import.open);
    let p = &app.session.project;
    assert_eq!(p.workbooks.len(), books + 1, "one sheet");
    let wb = &p.workbooks[books];
    assert_eq!(wb.columns.len(), 5);
    assert_eq!(wb.columns[1].meta.long_name, "run1");
    assert_eq!(wb.columns[3].meta.long_name, "run2: U");
    assert_eq!(p.graphs.len(), graphs + 1, "a new graph");
    let plots = &p.graphs[graphs].layers[0].plots;
    assert_eq!(plots.len(), 3);
    assert!(plots.iter().all(|pl| pl.kind == PlotKind::Line));
    assert_eq!(plots[2].x_column, "C", "each block against its own X");
    assert_eq!(front(&app), Some(Tab::Graph(graphs)));

    // The choice is remembered: the next dialog for such files starts with it.
    let remembered = ImportSettings::from_json(app.session.prefs.import_options(&a).unwrap());
    assert_eq!(remembered.plot, PlotAfterImport::Line);
    assert_eq!(remembered.layout, MultiFileLayout::Columns);
    drop_files(&mut app, PANEL, &[&a]);
    run_frame(&mut app, vec![]);
    assert!(app.import.open);
    text_rect(&mut app, "As last time (Line)");
    let _ = std::fs::remove_dir_all(&dir);
}

/// QOL-11: options are kept per folder (checkbox) and as a named filter saved in the dialog
/// and picked again from its list; a drop with Shift held imports with the remembered
/// options and plot choice without the dialog.
#[test]
fn import_settings_are_remembered_per_folder_as_filters_and_for_shift_drops() {
    let dir = folder("import-remember");
    let a = dir.join("a.csv");
    let b = dir.join("b.csv");
    std::fs::write(&a, "x;y\n0;1,5\n1;2,5\n").unwrap();
    std::fs::write(&b, "x;y\n0;3,5\n1;4,5\n").unwrap();
    let mut app = test_app();
    run_frame(&mut app, vec![]);

    // Save the options with "Scatter" as the filter "Lab".
    drop_files(&mut app, PANEL, &[&a]);
    run_frame(&mut app, vec![]);
    click_text(&mut app, "As last time (None)");
    click_text(&mut app, "Scatter");
    click_text(&mut app, "Filter name");
    type_text(&mut app, "Lab");
    click_text(&mut app, "Save as filter");
    assert!(app.import.open, "saving a filter keeps the dialog open");
    let filters = app.session.prefs.import_filters();
    assert_eq!(filters.len(), 1);
    assert_eq!(filters[0].0, "Lab");
    assert_eq!(
        ImportSettings::from_json(filters[0].1).plot,
        PlotAfterImport::Scatter
    );

    // Import without a graph, remembered for this folder too.
    click_text(&mut app, "Scatter");
    click_text(&mut app, "None");
    click_text(&mut app, "Also for this folder");
    assert!(app.import.per_folder);
    let graphs = app.session.project.graphs.len();
    click_text(&mut app, "Import");
    assert!(!app.import.open);
    assert_eq!(app.session.project.graphs.len(), graphs, "no graph");
    let import = &app.session.prefs.get().import;
    assert!(import.contains_key(&import_key(&a, true)), "{import:?}");
    assert!(import.contains_key("csv"));

    // The next dialog lists the filter; picking it takes over its settings.
    drop_files(&mut app, PANEL, &[&b]);
    run_frame(&mut app, vec![]);
    assert!(app.import.open);
    assert_eq!(app.import.settings().plot, PlotAfterImport::None);
    click_text(&mut app, "Choose…");
    click_text(&mut app, "Lab");
    assert_eq!(app.import.settings().plot, PlotAfterImport::Scatter);
    assert_eq!(app.import.filter_name, "Lab");
    click_text(&mut app, "Cancel");
    assert!(!app.import.open);

    // Shift-drop: no dialog, the folder's options (semicolon, decimal comma) and plot choice.
    let remembered = ImportSettings {
        csv: novaplot_io::CsvOptions {
            delimiter: Some(b';'),
            decimal_comma: Some(true),
            ..Default::default()
        },
        plot: PlotAfterImport::LineSymbol,
        layout: MultiFileLayout::Sheets,
        mat: Default::default(),
    };
    app.session
        .prefs
        .set_import_options(&import_key(&b, true), remembered.to_json());
    let books = app.session.project.workbooks.len();
    shift_drop(&mut app, PANEL, &[&b]);
    run_frame(&mut app, vec![]);
    assert!(!app.import.open, "no dialog");
    let p = &app.session.project;
    assert_eq!(p.workbooks.len(), books + 1);
    assert_eq!(
        p.workbooks[books].columns[1].get(0).ok(),
        Some(novaplot_data::Value::F64(3.5))
    );
    let g = p.graphs.len() - 1;
    assert_eq!(p.graphs.len(), graphs + 1, "plotted as remembered");
    assert_eq!(p.graphs[g].layers[0].plots[0].kind, PlotKind::LineSymbol);
    let _ = std::fs::remove_dir_all(&dir);
}
