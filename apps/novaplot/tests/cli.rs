//! The desktop binary's headless commands, with no display server available.

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};

use novaplot_session::operations::Mode;
use novaplot_session::{CellEdit, Project, Session, SmoothMethod};

struct Workspace(PathBuf);

impl Workspace {
    fn new(test: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("novaplot-cli-{test}-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }

    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_novaplot"))
            .args(args)
            .current_dir(&self.0)
            .env("HOME", &self.0)
            .env("USERPROFILE", &self.0)
            .env_remove("DISPLAY")
            .env_remove("WAYLAND_DISPLAY")
            .output()
            .unwrap()
    }

    fn succeed(&self, args: &[&str]) -> String {
        let output = self.run(args);
        assert!(
            output.status.success(),
            "{args:?}: {}\n{}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).unwrap()
    }

    fn example(&self) {
        let mut session = Session::new(Project::demo());
        let mut graph = session.project.graphs[0].clone();
        graph.doc = Default::default();
        graph.name = "Second graph".into();
        session.add_graph(graph);
        session
            .save(Some(&self.0.join("example.novaplot")))
            .unwrap();
    }

    fn read(&self, file: &str) -> Vec<u8> {
        fs::read(self.0.join(file)).unwrap()
    }
}

impl Drop for Workspace {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn render_one_graph_to_pdf_and_svg() {
    let dir = Workspace::new("one-graph");
    dir.example();
    dir.succeed(&[
        "render",
        "example.novaplot",
        "--graph",
        "Graph1",
        "-o",
        "figure.pdf",
    ]);
    let pdf = dir.read("figure.pdf");
    assert!(pdf.starts_with(b"%PDF-") && pdf.len() > 5);

    dir.succeed(&[
        "render",
        "example.novaplot",
        "--graph",
        "1",
        "-o",
        "figure.svg",
        "--width",
        "144",
        "--height",
        "72",
    ]);
    let svg = String::from_utf8(dir.read("figure.svg")).unwrap();
    let tree = usvg::Tree::from_str(&svg, &usvg::Options::default()).expect("SVG parses as XML");
    assert_eq!((tree.size().width(), tree.size().height()), (192.0, 96.0));

    dir.succeed(&[
        "render",
        "example.novaplot",
        "--graph",
        "0",
        "-o",
        "figure.png",
        "--dpi",
        "144",
        "--height",
        "36",
    ]);
    let png = dir.read("figure.png");
    assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
    assert_eq!(u32::from_be_bytes(png[16..20].try_into().unwrap()), 96);
    assert_eq!(u32::from_be_bytes(png[20..24].try_into().unwrap()), 72);
}

#[test]
fn render_all_graphs_to_a_directory() {
    let dir = Workspace::new("all-graphs");
    dir.example();
    dir.succeed(&[
        "render",
        "example.novaplot",
        "-o",
        "plots",
        "--format",
        "svg",
    ]);
    for name in ["Graph1", "Second graph"] {
        let svg = dir.read(&format!("plots/{name}.svg"));
        assert!(svg.starts_with(b"<?xml") && svg.len() > 5);
    }
    assert_eq!(fs::read_dir(dir.0.join("plots")).unwrap().count(), 2);
}

#[test]
fn export_named_sheet_to_csv_and_excel() {
    let dir = Workspace::new("sheet");
    fs::write(dir.0.join("input.csv"), "X,Y\n1,2\n3,4\n").unwrap();
    let mut session = Session::new(Project::empty());
    let (book, _, _) = session
        .import_file(&dir.0.join("input.csv"), false)
        .unwrap();
    let name = "Run/1";
    session.rename_workbook(book, name).unwrap();
    let raw = session.duplicate_sheet(book).unwrap();
    session.rename_sheet(raw, "Raw").unwrap();
    session
        .set_cells(
            raw,
            &[CellEdit {
                column: 0,
                row: 0,
                text: "7".into(),
            }],
        )
        .unwrap();
    session.save(Some(&dir.0.join("sheets.novaplot"))).unwrap();

    let address = format!("{name}/Raw");
    dir.succeed(&[
        "export-sheet",
        "sheets.novaplot",
        "--sheet",
        &address,
        "-o",
        "raw.csv",
    ]);
    assert_eq!(dir.read("raw.csv"), b"X,Y\n7,2\n3,4\n");
    dir.succeed(&[
        "export-sheet",
        "sheets.novaplot",
        "--sheet",
        &address,
        "-o",
        "raw.xlsx",
    ]);
    let mut imported = Session::new(Project::empty());
    let (sheet, _, _) = imported
        .import_file(&dir.0.join("raw.xlsx"), false)
        .unwrap();
    assert_eq!(imported.project.workbooks.len(), 1);
    assert_eq!(
        imported.project.workbooks[sheet].columns[0].to_f64_vec(),
        [7.0, 3.0]
    );
}

#[test]
fn convert_csv_to_parquet_and_back() {
    let dir = Workspace::new("convert");
    let data = b"Time,Reading\n0,2.5\n1,-4.25\n2,0\n";
    fs::write(dir.0.join("input.csv"), data).unwrap();
    dir.succeed(&["convert", "input.csv", "-o", "data.parquet"]);
    assert!(dir.read("data.parquet").starts_with(b"PAR1"));
    dir.succeed(&["convert", "data.parquet", "-o", "output.csv"]);
    assert_eq!(dir.read("output.csv"), data);
}

#[test]
fn info_json_lists_project_contents() {
    let dir = Workspace::new("info");
    dir.example();
    let json: serde_json::Value =
        serde_json::from_str(&dir.succeed(&["info", "example.novaplot", "--json"])).unwrap();
    let graphs = json["graphs"].as_array().unwrap();
    assert_eq!(graphs.len(), 2);
    assert_eq!(graphs[0]["name"], "Graph1");
    assert_eq!(graphs[1]["name"], "Second graph");
    assert_eq!(graphs[0]["layers"][0]["plots"].as_array().unwrap().len(), 3);
    assert_eq!(json["workbooks"][0]["name"], "Book1");
    assert_eq!(json["workbooks"][0]["sheets"][0]["columns"][0]["name"], "A");
}

#[test]
fn recalc_updates_stale_formula_and_analysis_in_dependency_order() {
    let dir = Workspace::new("recalc");
    let mut session = Session::new(Project::demo());
    session.set_formula(0, "B", Some("col(A) * 2")).unwrap();
    let result = session
        .smooth_column(0, 1, SmoothMethod::MovingAverage { window: 3 })
        .unwrap();
    session.set_record_mode(0, Mode::Manual).unwrap();
    let row = 20;
    for column in [1, result] {
        session.project.workbooks[0].columns[column]
            .set(row, -100.0)
            .unwrap();
    }
    session.save(Some(&dir.0.join("stale.novaplot"))).unwrap();
    dir.succeed(&["recalc", "stale.novaplot", "-o", "fresh.novaplot"]);

    let values = |file: &str| {
        let project = novaplot_session::file::load(&dir.0.join(file)).unwrap();
        assert_eq!(project.operations[0].mode, Mode::Manual);
        [1, result].map(|column| project.workbooks[0].columns[column].to_f64_vec()[row])
    };
    assert_eq!(values("stale.novaplot"), [-100.0, -100.0]);
    assert!(
        values("fresh.novaplot")
            .iter()
            .all(|v| (v - 2.0).abs() < 1e-12)
    );
}

#[test]
fn help_version_and_exit_status() {
    let dir = Workspace::new("usage");
    assert!(
        dir.succeed(&["--version"])
            .contains(env!("CARGO_PKG_VERSION"))
    );
    assert!(dir.succeed(&["--help"]).contains("--mcp-attach"));
    assert!(dir.succeed(&["help", "render"]).contains("--graph"));
    for args in [
        &["render"][..],
        &["render", "test.novaplot", "--dpi", "bad"],
        &["convert", "input.csv"],
        &["export-sheet", "test.novaplot", "-o", "test.csv"],
        &["info", "test.novaplot", "--unknown"],
        &["help", "unknown"],
    ] {
        let output = dir.run(args);
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        assert!(!output.stderr.is_empty());
    }
    let missing = dir.run(&["info", "missing.novaplot"]);
    assert_eq!(missing.status.code(), Some(1));
    let error = String::from_utf8_lossy(&missing.stderr);
    assert!(error.contains("Could not open missing.novaplot"));
    assert!(error.contains("The file or folder does not exist (any more)"));
}
