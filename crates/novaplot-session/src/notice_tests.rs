//! The hint rules of [`HINTS`] against the error texts that operations really produce, family
//! by family: each text is made by calling the operation the way the window or MCP does.

use std::path::{Path, PathBuf};

use novaplot_analysis::fit::ParamSpec;
use novaplot_core::props::ObjectPath;
use novaplot_data::{Column, ColumnMeta, ColumnRole};

use super::{HINTS, hint_for};
use crate::{
    DataFormat, DerivativeMethod, ExportFormat, ExportSize, FitRequest, InterpolationMethod,
    PasteHeaders, PeakOp, PeakSpec, Project, Session, SmoothMethod, StatInput, StatOptions,
    StatTest, TestSpec, Workbook,
};

fn column(short: &str, role: ColumnRole, values: &[f64]) -> Column {
    Column::from_f64(values.to_vec()).with_meta(ColumnMeta {
        short_name: short.into(),
        role,
        ..ColumnMeta::default()
    })
}

/// A session with sheet `Book1` (A: X, B: Y, C: one value, D: X with a repeated value, E: Y,
/// F: Y with a gap, G: groups 1 and 2 alternating), sheet `NoX` (one Y column, no X) and a graph of `Book1`.
fn session() -> Session {
    use ColumnRole::{X, Y};
    let book = Workbook {
        doc: Default::default(),
        name: "Book1".into(),
        columns: vec![
            column("A", X, &[1.0, 2.0, 3.0, 4.0, 5.0, 6.0]),
            column("B", Y, &[1.0, 4.0, 9.0, 16.0, 25.0, 36.0]),
            column("C", Y, &[1.0]),
            column("D", X, &[1.0, 1.0, 2.0, 4.0, 8.0, 9.0]),
            column("E", Y, &[1.0, 2.0, 3.0, 4.0, 5.0, 6.0]),
            column("F", Y, &[1.0, 2.0, f64::NAN, 4.0, 5.0]),
            column("G", Y, &[1.0, 2.0, 1.0, 2.0, 1.0]),
        ],
        ..crate::empty_workbook("Book1")
    };
    let nox = Workbook {
        doc: Default::default(),
        name: "NoX".into(),
        columns: vec![column("A", Y, &[1.0, 2.0, 3.0])],
        ..crate::empty_workbook("NoX")
    };
    let project = Project {
        workbooks: vec![book, nox].into(),
        ..Project::default()
    };
    let graph = project.graph_from_workbook(0).expect("a graph of Book1");
    let mut s = Session::new(project);
    s.add_graph(graph);
    s
}

/// A fresh folder (one per test, `tag`) with the files the import and file tests read.
fn files(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("novaplot-hints-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("folder.csv")).unwrap();
    std::fs::write(d.join("empty.csv"), "# only a comment\n").unwrap();
    std::fs::write(d.join("bad.xlsx"), "not a spreadsheet").unwrap();
    std::fs::write(d.join("bad.json"), "{").unwrap();
    d
}

fn fit(s: &mut Session, request: FitRequest) -> String {
    s.fit_plot(0, 0, 0, &request).unwrap_err()
}

fn import(s: &mut Session, path: &Path) -> String {
    s.import_file(path, false).unwrap_err()
}

/// (A fragment of the expected hint, the error text) for every error the tests produce.
fn real_errors() -> Vec<(&'static str, String)> {
    let d = files("rules");
    let mut s = session();
    let mut empty = Session::new(Project::default());
    let paired = |input| TestSpec {
        book: 0,
        test: StatTest::TTestPaired,
        input,
        options: StatOptions::default(),
    };
    let csv = DataFormat::Csv { delimiter: b',' };
    let mut out = vec![
        // Statistics.
        (
            "Tick that many columns",
            s.run_test(&paired(StatInput::Columns(vec![1])))
                .unwrap_err(),
        ),
        (
            "row by row",
            s.run_test(&paired(StatInput::Indexed {
                values: 4,
                groups: vec![6],
            }))
            .unwrap_err(),
        ),
        (
            "no spread",
            s.run_test(&paired(StatInput::Columns(vec![5, 4])))
                .unwrap_err(),
        ),
        (
            "Fill in more rows",
            s.run_test(&paired(StatInput::Columns(vec![5, 2])))
                .unwrap_err(),
        ),
        // What the command acts on.
        ("New graph", empty.execute("graph.rescale").unwrap_err()),
        ("New workbook", empty.execute("column.add").unwrap_err()),
        ("Click a curve", s.execute("edit.copy_plot").unwrap_err()),
        (
            "Make a graph first",
            empty
                .export_all(&[], &d, ExportFormat::Svg, ExportSize::Page, "{name}")
                .unwrap_err(),
        ),
        ("column header", s.describe_columns(0, &[]).unwrap_err()),
        // Formulas.
        (
            "new column",
            s.set_formula(0, "B", Some("B + 1")).unwrap_err(),
        ),
        (
            "spelling of the function",
            s.set_formula(0, "B", Some("sinn(A)")).unwrap_err(),
        ),
        (
            "col(\"long name\")",
            s.set_formula(0, "B", Some("Z + 1")).unwrap_err(),
        ),
        (
            "as many as the function takes",
            s.set_formula(0, "B", Some("sin(A, 2)")).unwrap_err(),
        ),
        (
            "marked place",
            s.set_formula(0, "B", Some("A +* 2")).unwrap_err(),
        ),
        // Fit.
        (
            "Widen or clear the X range",
            fit(
                &mut s,
                FitRequest {
                    function: "Gauss".into(),
                    x_range: Some((1.0, 2.0)),
                    ..FitRequest::default()
                },
            ),
        ),
        (
            "list in the fit dialog",
            fit(
                &mut s,
                FitRequest {
                    function: "NoSuchFunction".into(),
                    ..FitRequest::default()
                },
            ),
        ),
        (
            "start values",
            fit(
                &mut s,
                FitRequest {
                    function: "Gauss".into(),
                    params: Some(vec![ParamSpec::free(f64::NAN); 4]),
                    ..FitRequest::default()
                },
            ),
        ),
        // Smoothing, calculus, peaks.
        (
            "odd window",
            s.smooth_column(0, 1, SmoothMethod::MovingAverage { window: 4 })
                .unwrap_err(),
        ),
        (
            "central difference",
            s.differentiate_column(
                0,
                4,
                DerivativeMethod::SavitzkyGolay {
                    window: 5,
                    order: 2,
                },
                1,
            )
            .unwrap_err(),
        ),
        (
            "repeated X",
            s.differentiate_column(0, 4, DerivativeMethod::CentralDifference, 1)
                .unwrap_err(),
        ),
        (
            "smaller window",
            s.differentiate_column(0, 2, DerivativeMethod::CentralDifference, 1)
                .unwrap_err(),
        ),
        (
            "rows without an X value",
            s.run_peaks(&PeakSpec::new(0, PeakOp::Find, 2)).unwrap_err(),
        ),
        (
            "role of one column",
            s.interpolate_columns(1, 0, &[1], InterpolationMethod::Linear, false)
                .unwrap_err(),
        ),
        // Cells and columns.
        (
            "rename the other column",
            s.rename_column(0, 1, "A").unwrap_err(),
        ),
        ("not taken", s.rename_workbook(1, "Book1").unwrap_err()),
        (
            "short name",
            s.smooth_column(0, 99, SmoothMethod::MovingAverage { window: 5 })
                .unwrap_err(),
        ),
        (
            "Copy cells",
            s.paste_as_workbook(&[], &PasteHeaders::Detect, None)
                .unwrap_err(),
        ),
        // Import and export, project files.
        ("CSV or Excel", import(&mut s, &d.join("data.foo"))),
        ("Skip lines", import(&mut s, &d.join("empty.csv"))),
        ("save it again", import(&mut s, &d.join("bad.xlsx"))),
        ("text editor", import(&mut s, &d.join("bad.json"))),
        (
            "Import data instead",
            s.open(&d.join("bad.json")).unwrap_err(),
        ),
        (
            "not open in another program",
            s.save(Some(&d.join("bad.json").join("project.novaplot")))
                .unwrap_err(),
        ),
        (
            "not open in another program",
            s.export_sheet(0, &d.join("folder.csv"), csv).unwrap_err(),
        ),
        (
            "may write there",
            s.export_sheet(0, &d.join("bad.json").join("out.csv"), csv)
                .unwrap_err(),
        ),
        (
            "does not exist",
            s.open(&d.join("missing.novaplot")).unwrap_err(),
        ),
        ("does not exist", import(&mut s, &d.join("missing.csv"))),
        ("not a folder", import(&mut s, &d.join("folder.csv"))),
    ];
    // A source file written on another computer.
    s.project.workbooks[0]
        .metadata
        .push(("file".into(), r"D:\elsewhere\gone.csv".into()));
    out.push(("next to the project file", s.source_file(0).unwrap_err()));
    // A selection that no longer resolves.
    s.selection = ObjectPath::parse("layer:7");
    out.push(("part of the graph", s.copy_format().unwrap_err()));
    let _ = std::fs::remove_dir_all(&d);
    out
}

/// Index of the rule that gives the hint for `error`.
fn rule_for(error: &str) -> Option<usize> {
    let lower = error.to_lowercase();
    HINTS
        .iter()
        .position(|(words, _)| words.iter().all(|w| lower.contains(w)))
}

/// Every tested error gets the hint meant for it, and every rule is the first match for at
/// least one real error, so no rule is shadowed by an earlier, more general one.
#[test]
fn every_rule_hints_a_real_error() {
    let errors = real_errors();
    for (fragment, e) in &errors {
        let hint = hint_for(e).unwrap_or_else(|| panic!("no hint for {e:?}"));
        assert!(hint.contains(fragment), "{e:?} got {hint:?}");
    }
    for (i, (words, _)) in HINTS.iter().enumerate() {
        assert!(
            errors.iter().any(|(_, e)| rule_for(e) == Some(i)),
            "rule {words:?} is never the first match of a tested error"
        );
    }
}

/// Error sentences name what is concerned: the column as counted in the sheet (from 1), the
/// file of a failed import, and a file without an extension.
#[test]
fn error_sentences_name_what_is_wrong() {
    let mut s = session();
    let e = s
        .smooth_column(0, 7, SmoothMethod::MovingAverage { window: 5 })
        .unwrap_err();
    assert_eq!(e, "Worksheet Book1 has no column 8.");
    let d = files("sentences");
    let e = import(&mut s, &d.join("empty.csv"));
    assert!(
        e.contains("empty.csv: The text contains no data rows"),
        "{e}"
    );
    let e = import(&mut s, &d.join("noextension"));
    assert!(e.contains("(the file name has no extension)"), "{e}");
    let e = s.export_sheet(
        0,
        &d.join("folder.csv"),
        DataFormat::Csv { delimiter: b',' },
    );
    assert!(e.unwrap_err().contains("cannot write"));
    let _ = std::fs::remove_dir_all(&d);
}
