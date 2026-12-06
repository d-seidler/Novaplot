//! Projects move between operating systems without silent loss (issue #20): a feature-rich
//! project with non-ASCII names survives save → load → save unchanged, a file with settings
//! this build does not know says so, Windows line ends and paths from another system do not
//! break anything, and numbers and formulas are stored independently of the OS locale.
//!
//! CI runs this file on Linux, macOS and Windows; it uses no fixed temporary paths.

use std::io::{Read, Write};
use std::path::PathBuf;

use novaplot_data::{Column, ColumnMeta, ColumnRole};
use novaplot_plot::{Coordinates, Graph, Plot, PlotKind, Scale};
use novaplot_session::analysis::fit::{UserFunction, UserParam};
use novaplot_session::{Project, Session, Workbook, file};
use serde_json::Value as Json;

const BOOK: &str = "Messung µ—Å";

#[test]
fn transferred_names_resolve_in_links_formulas_and_plot_sources() {
    let mut s = Session::new(Project::empty());
    let first = s.add_workbook(novaplot_session::empty_workbook("Cafe\u{301}"));
    let raw = s.add_sheet(first, Some("Données")).unwrap();
    s.project.workbooks[raw].columns = vec![
        column("É", "Intensite\u{301}", "", ColumnRole::Y, vec![2.0, 3.0]),
        column("B", "", "", ColumnRole::Y, vec![0.0, 0.0]),
    ];
    let other = s.add_workbook(novaplot_session::empty_workbook("Results"));
    let formula = "[Café]Donne\u{301}es!col(\"Intensité\") + [Café]Donne\u{301}es!col(E\u{301})";
    s.set_formula(other, "B", Some(formula)).unwrap();
    s.set_formula(raw, "B", Some("E\u{301} * 3")).unwrap();
    assert_eq!(
        s.project.workbooks[other].columns[1].to_f64_vec(),
        [4.0, 6.0]
    );

    let graph = Graph {
        name: "Résumé".into(),
        ..Graph::default()
    };
    s.project.graphs.push(graph);
    s.project.graphs[0].layers[0]
        .plots
        .push(Plot::new("[Café]Donne\u{301}es", "", "É", 0));
    let project = file::from_bytes(&file::to_bytes(&s.project).unwrap()).unwrap();
    let mut s = Session::new(project);
    assert_eq!(s.project.workbooks[first].name, "Cafe\u{301}");
    assert_eq!(
        s.project.find_by_name("[Café]Donne\u{301}es"),
        Some(novaplot_session::DocRef::Sheet(raw))
    );
    assert_eq!(
        s.project.find_by_name("RE\u{301}SUME\u{301}"),
        None,
        "the case-insensitive fallback only folds ASCII"
    );
    assert_eq!(
        s.project.find_by_name("Re\u{301}sume\u{301}"),
        Some(novaplot_session::DocRef::Graph(0))
    );
    let plot = &s.project.graphs[0].layers[0].plots[0];
    assert_eq!(
        s.project
            .source_values(&plot.source, &plot.y_column)
            .unwrap(),
        [2.0, 3.0]
    );
    s.set_cells(
        raw,
        &[novaplot_session::CellEdit {
            column: 0,
            row: 0,
            text: "5".into(),
        }],
    )
    .unwrap();
    assert_eq!(
        s.project.workbooks[raw].columns[1].to_f64_vec(),
        [15.0, 9.0]
    );
    assert_eq!(
        s.project.workbooks[other].columns[1].to_f64_vec(),
        [10.0, 6.0]
    );
    assert_eq!(
        s.project.workbooks[other].columns[1]
            .meta
            .formula
            .as_deref(),
        Some(formula)
    );
}

#[test]
fn project_preferences_follow_a_move_with_its_data_folder() {
    use novaplot_session::prefs::{PrefsStore, import_key};

    let dir = scratch("moved");
    let old = dir.join("old/Cafe\u{301}.novaplot");
    let moved = dir.join("new/Café.novaplot");
    let source = dir.join("old/Donne\u{301}es/a.csv");
    let new_source = dir.join("new/Données/a.csv");
    let mut s = Session::new(Project::empty());
    s.prefs = PrefsStore::open(&dir);
    let mut book = novaplot_session::empty_workbook("Measurements");
    book.metadata
        .push(("file".into(), source.display().to_string()));
    s.add_workbook(book);
    let options = serde_json::json!({ "delimiter": 9 });
    s.remember_import_options(&source, true, options.clone());
    s.save(Some(&old)).unwrap();
    let id = s.project_id().unwrap().to_owned();
    s.prefs.set_import_options(
        &import_key(&source, false),
        serde_json::json!({ "delimiter": 44 }),
    );
    s.prefs.flush().unwrap();
    std::fs::create_dir_all(moved.parent().unwrap()).unwrap();
    std::fs::rename(&old, &moved).unwrap();
    s.prefs = PrefsStore::open(&dir);
    s.open(&moved).unwrap();
    assert_eq!(s.project_id(), Some(id.as_str()));
    assert_eq!(s.prefs.get().recent_files, [moved]);
    assert_eq!(s.remembered_import_options(&new_source), Some(&options));
    assert_eq!(
        s.prefs.import_options(&new_source),
        Some(&serde_json::json!({ "delimiter": 44 }))
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn legacy_preference_paths_match_normalised_spellings() {
    use novaplot_session::prefs::{PrefsStore, SavedWindow, SavedWindowKind};
    use std::path::Path;

    let old = Path::new(r"C:\Data\Café\results.novaplot");
    let project = Path::new("c:/Data/Café/results.novaplot");
    let other_drive = Path::new(r"D:\Data\Café\results.novaplot");
    let source = Path::new("c:/Data/Café/results.csv");
    let mut prefs = PrefsStore::in_memory();
    prefs.edit(|p| {
        p.add_recent(other_drive);
        p.add_recent(old);
        p.add_recent(project);
        p.window.project = Some(old.to_owned());
        p.window.set_project_windows(
            old,
            vec![SavedWindow {
                kind: SavedWindowKind::Canvas,
                folder: None,
                doc: None,
                rect: None,
                size: None,
                fullscreen: false,
                other: Default::default(),
            }],
        );
    });
    let options = serde_json::json!({ "delimiter": 9 });
    prefs.set_import_options(r"C:\Data\Café\*.csv", options.clone());
    assert_eq!(prefs.get().recent_files, [project, other_drive]);
    assert!(prefs.get().window.matches_project(project, None));
    assert_eq!(prefs.get().window.project_windows(project).len(), 1);
    assert_eq!(prefs.import_options(source), Some(&options));
}

fn column(short: &str, long: &str, units: &str, role: ColumnRole, values: Vec<f64>) -> Column {
    Column::from_f64(values).with_meta(ColumnMeta {
        short_name: short.into(),
        long_name: long.into(),
        units: units.into(),
        role,
        ..ColumnMeta::default()
    })
}

fn plot_graph(name: &str, kind: PlotKind) -> Graph {
    let mut g = Graph {
        name: name.into(),
        ..Graph::default()
    };
    g.layers[0]
        .plots
        .push(Plot::new(BOOK, "A", "B", 0).with_kind(kind));
    g
}

/// A project like the one in the report: a fit with its report sheets, a formula column,
/// graphs with a log₂ axis, 2×2 and 4×1 panels and a polar layer with colour-mapped symbols,
/// notes with links and a Markdown table (written with Windows line ends), a user fit
/// function, and non-ASCII names everywhere.
fn rich_session() -> Session {
    let mut s = Session::new(Project::demo());
    s.open_example("nonlinear-fit").unwrap();
    let n = 37;
    let theta: Vec<f64> = (0..n).map(|i| f64::from(i) * 10.0).collect();
    let intensity: Vec<f64> = theta.iter().map(|t| 1.0 + t.to_radians().cos()).collect();
    let chi: Vec<f64> = theta.iter().map(|t| 0.1 * t / 7.0).collect();
    let book = s.add_workbook(Workbook {
        view: Default::default(),
        doc: Default::default(),
        name: BOOK.into(),
        columns: vec![
            column("A", "θ", "°", ColumnRole::X, theta.clone()),
            column("B", "Intensität φ", "µA", ColumnRole::Y, intensity),
            column("C", "χ²", "", ColumnRole::Y, chi),
            column("D", "Summe — Å", "", ColumnRole::Y, vec![0.0; n as usize]),
        ],
        metadata: vec![
            (
                "file".into(),
                r"C:\Users\Kollegin\Messdaten\probe µ.csv".into(),
            ),
            ("Temperatur".into(), "23,5 °C".into()),
        ],
        sheet: "Blatt°".into(),
    });
    s.set_formula(book, "D", Some("B * 1.5 + col(C) / 0.25"))
        .unwrap();

    let mut log2 = plot_graph("Graph φ log₂", PlotKind::LineSymbol);
    log2.layers[0].axes.left.scale = Scale::Log2;
    let mut quad = plot_graph("Panels 2×2 θ", PlotKind::Line);
    quad.arrange_panels(2, 2, true, true);
    let mut column4 = plot_graph("Panels 4×1 χ", PlotKind::Line);
    column4.arrange_panels(4, 1, true, false);
    let mut polar = plot_graph("Polar θ", PlotKind::Scatter);
    polar.layers[0].coordinates = Coordinates::Polar;
    polar.layers[0].plots[0].modifiers.color_column = "C".into();
    s.project.graphs.extend([log2, quad, column4, polar]);

    s.new_note(
        "",
        Some("Notiz µ°"),
        "# Auswertung θ\r\n\r\nSiehe [[Graph φ log₂]] und [[Messung µ—Å]].\r\n\r\n| Größe | Wert |\r\n|---|---|\r\n| χ² | 1,02 |\r\n",
    )
    .unwrap();
    s.project.user_functions.push(UserFunction {
        id: "Zerfall_µ".into(),
        name: "Zerfall µ".into(),
        formula: "A * exp(-x / τ)\r\n+ y0".into(),
        description: "Exponentieller Zerfall — Å".into(),
        params: ["A", "τ", "y0"]
            .iter()
            .map(|p| UserParam {
                name: (*p).into(),
                initial: 1.0,
                lower: None,
                upper: None,
                fixed: false,
                description: String::new(),
            })
            .collect(),
    });
    s
}

/// The manifest of the project file `bytes` as a JSON value.
fn manifest(bytes: &[u8]) -> Json {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut text = String::new();
    zip.by_name("manifest.json")
        .unwrap()
        .read_to_string(&mut text)
        .unwrap();
    serde_json::from_str(&text).unwrap()
}

/// `bytes` (a project file) with its manifest replaced by `edit(manifest)`.
fn with_manifest(bytes: &[u8], edit: impl FnOnce(&mut Json)) -> Vec<u8> {
    let mut m = manifest(bytes);
    edit(&mut m);
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut out = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for i in 0..zip.len() {
        let mut f = zip.by_index(i).unwrap();
        let name = f.name().unwrap().into_owned();
        let mut data = Vec::new();
        f.read_to_end(&mut data).unwrap();
        if name == "manifest.json" {
            data = serde_json::to_vec_pretty(&m).unwrap();
        }
        out.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        out.write_all(&data).unwrap();
    }
    out.finish().unwrap().into_inner()
}

/// Every string in `v` with CRLF turned into LF.
fn lf_everywhere(v: &mut Json) {
    match v {
        Json::String(s) => *s = s.replace("\r\n", "\n"),
        Json::Array(a) => a.iter_mut().for_each(lf_everywhere),
        Json::Object(o) => o.values_mut().for_each(lf_everywhere),
        _ => {}
    }
}

#[test]
fn rich_project_round_trips_unchanged() {
    let s = rich_session();
    assert!(
        s.project.workbooks.iter().any(|w| w
            .metadata
            .iter()
            .any(|(k, v)| k == "source" && v.contains(" (graph "))),
        "the example made fit report sheets"
    );
    let first = file::to_bytes(&s.project).unwrap();
    let loaded = file::from_bytes_salvaged(&first).unwrap();
    assert!(loaded.warnings.is_empty(), "{:?}", loaded.warnings);
    assert!(loaded.notices.is_empty(), "{:?}", loaded.notices);
    let second = file::to_bytes(&loaded.project).unwrap();
    let again = file::from_bytes_salvaged(&second).unwrap();
    assert!(again.notices.is_empty(), "{:?}", again.notices);
    let third = file::to_bytes(&again.project).unwrap();

    // Loading changed only the Windows line ends of the texts.
    let mut expected = manifest(&first);
    lf_everywhere(&mut expected);
    assert_eq!(manifest(&second), expected);
    assert_eq!(manifest(&third), manifest(&second));

    // Names and texts are stored as written (no Unicode normalisation).
    let p = &again.project;
    assert!(
        p.workbooks
            .iter()
            .any(|w| w.name == BOOK && w.sheet == "Blatt°")
    );
    for name in ["Graph φ log₂", "Panels 2×2 θ", "Panels 4×1 χ", "Polar θ"] {
        assert!(p.graphs.iter().any(|g| g.name == name), "{name}");
    }
    let note = p.notes.iter().find(|n| n.name == "Notiz µ°").unwrap();
    assert!(note.text.contains("| χ² | 1,02 |\n"), "{:?}", note.text);
    assert_eq!(
        novaplot_session::note_links(&note.text),
        ["Graph φ log₂", BOOK]
    );
}

#[test]
fn windows_line_ends_become_lf_on_load_and_nothing_else_changes() {
    let s = rich_session();
    let p = file::from_bytes(&file::to_bytes(&s.project).unwrap()).unwrap();
    let note = p.notes.iter().find(|n| n.name == "Notiz µ°").unwrap();
    assert!(!note.text.contains('\r'));
    assert!(
        note.text
            .starts_with("# Auswertung θ\n\nSiehe [[Graph φ log₂]]")
    );
    let f = p
        .user_functions
        .iter()
        .find(|f| f.id == "Zerfall_µ")
        .unwrap();
    assert_eq!(f.formula, "A * exp(-x / τ)\n+ y0");
    assert_eq!(f.description, "Exponentieller Zerfall — Å");
    // A formula written on Windows with a line break.
    let mut q = p.clone();
    let book = q.workbooks.iter().position(|w| w.name == BOOK).unwrap();
    q.workbooks[book].columns[3].meta.formula = Some("B * 1.5\r\n+ col(C) / 0.25".into());
    let r = file::from_bytes(&file::to_bytes(&q).unwrap()).unwrap();
    assert_eq!(
        r.workbooks[book].columns[3].meta.formula.as_deref(),
        Some("B * 1.5\n+ col(C) / 0.25")
    );
    // Metadata (not a text the user types into Novaplot) stays as it is.
    assert_eq!(r.workbooks[book].metadata, q.workbooks[book].metadata);
}

#[test]
fn unknown_settings_are_reported_not_dropped_silently() {
    let s = rich_session();
    let bytes = file::to_bytes(&s.project).unwrap();
    let newer = with_manifest(&bytes, |m| {
        m["app_version"] = "0.0.4".into();
        m["graphs"][0]["layers"][0]["glow"] = serde_json::json!({ "radius": 3 });
        m["future_part"] = serde_json::json!([1, 2]);
        // Empty values carry nothing and are not worth a warning.
        m["notes"][0]["pinned"] = false.into();
    });
    let loaded = file::from_bytes_salvaged(&newer).unwrap();
    assert!(loaded.warnings.is_empty(), "{:?}", loaded.warnings);
    assert_eq!(loaded.notices.len(), 1, "{:?}", loaded.notices);
    let n = &loaded.notices[0];
    assert!(
        n.starts_with(
            "This project contains settings this Novaplot version does not know (saved by 0.0.4): "
        ),
        "{n}"
    );
    assert!(
        n.contains("graphs[0].layers[0].glow") && n.contains("future_part"),
        "{n}"
    );
    assert!(!n.contains("pinned"), "{n}");
    assert!(
        n.contains("They will be lost if you save.") && n.ends_with(file::UPDATE),
        "{n}"
    );
    // The strict loader still opens the file.
    assert!(file::from_bytes(&newer).is_ok());

    // Opening reports it as a warning, and the project check lists it until it is saved.
    let dir = scratch("unknown");
    let path = dir.join("newer.novaplot");
    std::fs::write(&path, &newer).unwrap();
    let mut s = Session::new(Project::empty());
    let msg = s.open(&path).unwrap();
    assert!(
        msg.contains("does not know") && msg.contains(file::UPDATE),
        "{msg}"
    );
    let check = s.check_project();
    assert!(
        check
            .iter()
            .any(|d| d.location == "Project file" && d.problem.contains("glow")),
        "{check:?}"
    );
    s.save(Some(&path)).unwrap();
    assert!(
        s.check_project()
            .iter()
            .all(|d| d.location != "Project file")
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_file_from_a_newer_build_says_so_once() {
    let bytes = file::to_bytes(&Project::demo()).unwrap();
    let newer = with_manifest(&bytes, |m| m["app_version"] = "999.0.0".into());
    let loaded = file::from_bytes_salvaged(&newer).unwrap();
    assert_eq!(loaded.notices.len(), 1, "{:?}", loaded.notices);
    assert!(
        loaded.notices[0].contains("saved by a newer Novaplot (999.0.0)"),
        "{:?}",
        loaded.notices
    );
    for older in ["0.0.1", "", "nightly", env!("CARGO_PKG_VERSION")] {
        let b = with_manifest(&bytes, |m| m["app_version"] = older.into());
        let l = file::from_bytes_salvaged(&b).unwrap();
        assert!(l.notices.is_empty(), "{older}: {:?}", l.notices);
    }
}

/// The stored projects of older versions have nothing this build does not know.
#[test]
fn stored_fixtures_have_no_unknown_settings() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/project");
    let mut n = 0;
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|e| e != file::EXTENSION) {
            continue;
        }
        let loaded = file::load_salvaged(&path).unwrap();
        assert!(loaded.notices.is_empty(), "{path:?}: {:?}", loaded.notices);
        n += 1;
    }
    assert!(n > 0);
}

#[test]
fn windows_source_paths_are_information_and_missing_sources_are_reported() {
    let s = rich_session();
    let bytes = file::to_bytes(&s.project).unwrap();
    let dir = scratch("paths");
    let path = dir.join("from-windows.novaplot");
    std::fs::write(&path, &bytes).unwrap();
    let mut s = Session::new(Project::empty());
    s.open(&path).unwrap();
    let book = s
        .project
        .workbooks
        .iter()
        .position(|w| w.name == BOOK)
        .unwrap();
    // The path stays as written.
    assert!(s.project.workbooks[book].metadata.contains(&(
        "file".into(),
        r"C:\Users\Kollegin\Messdaten\probe µ.csv".into()
    )));
    let e = s.source_file(book).unwrap_err();
    assert!(
        e.contains(r"C:\Users\Kollegin\Messdaten\probe µ.csv") && e.contains("not available"),
        "{e}"
    );
    assert!(
        s.source_file(0)
            .unwrap_err()
            .contains("not imported from a file")
    );
    // A data file moved together with the project is found next to it.
    std::fs::write(dir.join("probe µ.csv"), "x,y\n1,2\n").unwrap();
    assert_eq!(s.source_file(book).unwrap(), dir.join("probe µ.csv"));
    let _ = std::fs::remove_dir_all(&dir);

    // Both separators of a Windows path are understood on every system.
    let p = file::stored_path(r"C:\data\run 7\a.csv");
    assert_eq!(p.file_name().unwrap(), "a.csv");
    assert_eq!(p.parent().unwrap().file_name().unwrap(), "run 7");
    let unc = file::stored_path(r"\\server\share\b.csv");
    assert_eq!(unc.file_name().unwrap(), "b.csv");
    assert_eq!(
        file::stored_path("/home/k/c.csv").file_name().unwrap(),
        "c.csv"
    );
}

/// Formulas and numbers are stored in one canonical form (`.` as decimal separator), not in
/// the form of the OS locale, and evaluate the same after loading.
#[test]
fn formulas_and_numbers_do_not_depend_on_the_locale() {
    let s = rich_session();
    let book = s
        .project
        .workbooks
        .iter()
        .position(|w| w.name == BOOK)
        .unwrap();
    let bytes = file::to_bytes(&s.project).unwrap();
    let m = manifest(&bytes);
    let books = m["workbooks"].as_array().unwrap();
    let entry = books.iter().find(|b| b["name"] == BOOK).unwrap();
    assert_eq!(
        entry["columns"][3]["meta"]["formula"],
        "B * 1.5 + col(C) / 0.25"
    );
    let text = serde_json::to_string(&m).unwrap();
    assert!(!text.contains("1,5"), "no locale decimal comma");
    let loaded = file::from_bytes(&bytes).unwrap();
    let mut t = Session::new(loaded);
    t.recalculate(book).unwrap();
    let col = t.project.workbooks[book].columns[3].to_f64_vec();
    let orig = s.project.workbooks[book].columns[3].to_f64_vec();
    assert_eq!(col, orig);
    assert!((col[1] - s_value(1)).abs() < 1e-12, "{}", col[1]);
}

/// The expected value of the formula column in row `i`.
fn s_value(i: usize) -> f64 {
    let t = i as f64 * 10.0;
    (1.0 + t.to_radians().cos()) * 1.5 + 0.1 * t / 7.0 / 0.25
}

/// A new empty folder under the system's temporary directory.
fn scratch(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("novaplot-xplat-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}
