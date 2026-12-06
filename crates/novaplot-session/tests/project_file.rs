use std::path::PathBuf;

use novaplot_data::{Column, ColumnMeta, ColumnRole, Complex64, Value};
use novaplot_session::file::{self, FORMAT_VERSION, FileError};
use novaplot_session::{Project, Session, Workbook};
use proptest::prelude::*;

fn meta(short: &str) -> ColumnMeta {
    ColumnMeta::named(short)
}

/// A project with every column type, missing values, masks, metadata, formulas and graphs.
fn rich_project() -> Project {
    let mut p = Project::demo();
    let mut f64s =
        Column::from_f64(vec![1.5, f64::NAN, -0.0, 1e300, f64::INFINITY]).with_meta(meta("A"));
    f64s.set_masked(1, true).unwrap();
    f64s.set_masked(3, true).unwrap();
    f64s.set_masked(4, true).unwrap();
    let mut ints = Column::from_i64(vec![1, -2, 3, i64::MAX, 0]).with_meta(meta("B"));
    ints.set(2, Value::Missing).unwrap();
    let text =
        Column::from_text(["a", "", "ü ∑ \"quoted\"", "line\nbreak", "x"]).with_meta(meta("C"));
    let mut times = Column::from_datetime_ns(vec![0, 1_700_000_000_000_000_000, -5, 7, 8])
        .with_meta(ColumnMeta {
            timezone: Some("Europe/Berlin".into()),
            ..meta("D")
        });
    times.set(4, Value::Missing).unwrap();
    let cats = Column::from_categories(["low", "high", "low", "mid", "high"]).with_meta(meta("E"));
    let complex = Column::from_complex(vec![Complex64::new(1.0, -2.0); 5]).with_meta(meta("F"));
    let mut formula =
        Column::from_f64(vec![3.0, f64::NAN, -0.0, 2e300, f64::INFINITY]).with_meta(ColumnMeta {
            long_name: "Twice".into(),
            units: "mV".into(),
            role: ColumnRole::YErr,
            comments: "computed".into(),
            formula: Some("A * 2".into()),
            display: novaplot_data::ColumnDisplay {
                notation: novaplot_data::Notation::Engineering,
                digits: 4,
                thousands: true,
                width: Some(72.5),
                hidden: true,
            },
            ..meta("G")
        });
    formula
        .meta
        .user_params
        .insert("Sample".into(), "S-17".into());
    p.workbooks.push(Workbook {
        view: novaplot_data::SheetView {
            filters: vec![novaplot_data::RowFilter {
                column: "B".into(),
                condition: novaplot_data::ops::Condition::Between {
                    min: Some(-5.0),
                    max: None,
                    inclusive: true,
                },
            }],
            frozen_rows: 1,
            frozen_columns: 2,
            ..Default::default()
        },
        doc: Default::default(),
        name: "Types".into(),
        columns: vec![f64s, ints, text, times, cats, complex, formula],
        metadata: vec![
            ("file".into(), "C:\\data\\x.csv".into()),
            ("note".into(), "ä".into()),
        ],
        sheet: String::new(),
    });
    p.workbooks.push(Workbook {
        view: Default::default(),
        doc: Default::default(),
        name: "Empty".into(),
        columns: vec![Column::from_f64(Vec::<f64>::new()).with_meta(meta("A"))],
        metadata: Vec::new(),
        sheet: String::new(),
    });
    p
}

/// The rich project plus a graph with every plot kind, reference lines and bands, axis
/// breaks, log and custom scales, annotations and unicode names round-trips through a project
/// file, and saving is deterministic.
#[test]
fn rich_graphs_round_trip() {
    use novaplot_plot::{
        Annotation, AxisBreak, Plot, PlotKind, ReferenceAxis, ReferenceLine, Scale,
    };
    let mut p = rich_project();
    let mut g = p.graphs[0].clone();
    g.name = "Grāph [1]! \"q\"".into();
    let kinds = [
        PlotKind::Line,
        PlotKind::Scatter,
        PlotKind::LineSymbol,
        PlotKind::Column,
        PlotKind::Area,
        PlotKind::Histogram,
        PlotKind::Box,
        PlotKind::Violin,
        PlotKind::Strip,
        PlotKind::Qq,
        PlotKind::Ecdf,
    ];
    for (i, k) in kinds.into_iter().enumerate() {
        g.layers[0]
            .plots
            .push(Plot::new("Book1", "A", "B", i).with_kind(k));
    }
    let l = &mut g.layers[0];
    l.references
        .push(ReferenceLine::band(ReferenceAxis::X, 1.0, 2.5));
    l.axes.left.scale = Scale::Log10;
    l.axes.left.min = Some(1e-3);
    l.axes.bottom.breaks.push(AxisBreak::new(3.0, 4.0, 50.0));
    l.axes.top.scale = Scale::Custom;
    l.axes.top.custom_forward = "x^2".into();
    l.axes.top.custom_inverse = "sqrt(x)".into();
    g.shapes
        .push(Annotation::callout(0, 1.0, 2.0, "peak ∑", 10.0, -5.0));
    g.shapes
        .push(Annotation::dimension(0, (0.5, 1.0), (2.0, 1.0)));
    p.graphs.push(g);
    let bytes = file::to_bytes(&p).unwrap();
    let back = file::from_bytes(&bytes).unwrap();
    assert_eq!(back, p);
    // Deterministic: same project, same bytes (diffable, reproducible).
    assert_eq!(file::to_bytes(&back).unwrap(), bytes);
}

/// Regression: a property accepted the value infinity (e.g. a reference line at `inf`), which
/// the manifest stores as `null`, so the saved project could not be opened again.
#[test]
fn infinite_property_values_are_refused_so_projects_reload() {
    use novaplot_core::props::{ObjectPath, Value as PropValue};
    use novaplot_plot::{ReferenceAxis, ReferenceLine};
    let mut s = Session::new(Project::demo());
    s.project.graphs[0].layers[0]
        .references
        .push(ReferenceLine::band(ReferenceAxis::Y, 1.0, 2.0));
    let path = ObjectPath::parse("layer:0/ref:0");
    for v in [f64::INFINITY, f64::NEG_INFINITY, f64::NAN] {
        assert!(
            s.set_property(0, &path, "value", PropValue::Float(v), None)
                .is_err(),
            "{v} accepted"
        );
    }
    s.set_property(0, &path, "value", PropValue::Float(-3.5), None)
        .unwrap();
    let back = file::from_bytes(&file::to_bytes(&s.project).unwrap()).unwrap();
    assert_eq!(back, s.project);
    // Set by other means, such a value makes saving fail with a message instead of writing a
    // file that cannot be opened.
    s.project.graphs[0].layers[0].references[0].value = f64::INFINITY;
    let e = file::to_bytes(&s.project).unwrap_err().to_string();
    assert!(e.contains("Graph1") && e.contains("finite"), "{e}");
}

/// Columns after edits (unused and missing categories, missing text and complex values,
/// columns of different lengths, empty columns of every type) round-trip.
#[test]
fn edited_columns_round_trip() {
    use novaplot_data::DataType;
    let mut cats = Column::from_categories(["a", "b", "c", "a"]).with_meta(meta("A"));
    cats.remove(1).unwrap();
    cats.set(0, Value::Missing).unwrap();
    cats.push(Value::Category("new".into())).unwrap();
    let mut text = Column::from_text(["x", "", "z"]).with_meta(meta("B"));
    text.set(2, Value::Missing).unwrap();
    let mut complex =
        Column::from_complex(vec![Complex64::new(f64::NAN, 1.0); 2]).with_meta(meta("C"));
    complex.set(1, Value::Missing).unwrap();
    let mut ints = Column::from_i64(vec![1; 7]).with_meta(meta("D"));
    ints.set_masked(6, true).unwrap();
    let mut columns = vec![cats, text, complex, ints];
    for (i, t) in [
        DataType::F64,
        DataType::I64,
        DataType::Text,
        DataType::Categorical,
        DataType::DateTime,
        DataType::Complex,
    ]
    .into_iter()
    .enumerate()
    {
        columns.push(Column::new(t).with_meta(meta(&format!("E{i}"))));
    }
    let p = Project {
        name: "Edited ü".into(),
        workbooks: vec![Workbook {
            view: Default::default(),
            doc: Default::default(),
            name: "B".into(),
            columns,
            metadata: Vec::new(),
            sheet: "Raw data".into(),
        }]
        .into(),
        ..Project::default()
    };
    let back = file::from_bytes(&file::to_bytes(&p).unwrap()).unwrap();
    for (a, b) in back.workbooks[0]
        .columns
        .iter()
        .zip(&p.workbooks[0].columns)
    {
        assert_eq!(a, b, "{}", b.meta.short_name);
        assert_eq!(a.values(), b.values(), "{}", b.meta.short_name);
        assert_eq!(a.categories(), b.categories(), "{}", b.meta.short_name);
    }
    assert_eq!(back, p);
}

/// `bytes` (a project file) with its manifest changed by `edit`.
fn edit_manifest(bytes: &[u8], edit: impl FnOnce(&mut serde_json::Value)) -> Vec<u8> {
    let mut src = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut manifest: serde_json::Value =
        serde_json::from_reader(src.by_name("manifest.json").unwrap()).unwrap();
    edit(&mut manifest);
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for i in 0..src.len() {
        let f = src.by_index(i).unwrap();
        if f.name().unwrap() != "manifest.json" {
            zip.raw_copy_file(f).unwrap();
        }
    }
    zip.start_file("manifest.json", zip::write::SimpleFileOptions::default())
        .unwrap();
    std::io::Write::write_all(&mut zip, manifest.to_string().as_bytes()).unwrap();
    zip.finish().unwrap().into_inner()
}

/// Regression: a (hand-edited) manifest with a graph without layers loaded fine, and then
/// everything that draws or edits the graph panicked. Such a graph gets one empty layer.
#[test]
fn graph_without_layers_gets_one_on_load() {
    let bytes = file::to_bytes(&Project::demo()).unwrap();
    let bytes = edit_manifest(&bytes, |m| m["graphs"][0]["layers"] = serde_json::json!([]));
    let p = file::from_bytes(&bytes).unwrap();
    assert_eq!(p.graphs[0].layers.len(), 1);
}

/// Masks of a long column (several storage chunks, runs across chunk edges, fully masked
/// chunks) round-trip.
#[test]
fn masks_of_long_columns_round_trip() {
    let n = 3 * novaplot_data::DEFAULT_CHUNK_LEN + 17;
    let mut c = Column::from_f64(vec![1.0; n]).with_meta(meta("A"));
    let k = novaplot_data::DEFAULT_CHUNK_LEN;
    c.set_masked_range(3..5, true);
    c.set_masked_range(k - 2..2 * k + 3, true);
    c.set_masked(n - 1, true).unwrap();
    let p = Project {
        name: "P".into(),
        workbooks: vec![Workbook {
            view: Default::default(),
            doc: Default::default(),
            name: "B".into(),
            columns: vec![c],
            metadata: Vec::new(),
            sheet: String::new(),
        }]
        .into(),
        ..Project::default()
    };
    let bytes = file::to_bytes(&p).unwrap();
    assert_eq!(file::from_bytes(&bytes).unwrap(), p);
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let manifest: serde_json::Value =
        serde_json::from_reader(zip.by_name("manifest.json").unwrap()).unwrap();
    assert_eq!(
        manifest["workbooks"][0]["columns"][0]["masked"],
        serde_json::json!([[3, 5], [k - 2, 2 * k + 3], [n - 1, n]])
    );
}

/// Masked ranges in the manifest past the end of the column (or reversed) are clamped.
#[test]
fn masked_ranges_are_clamped_on_load() {
    let mut p = rich_project();
    let col = &mut p.workbooks[1].columns[0];
    col.set_masked_range(1..3, true);
    let bytes = file::to_bytes(&p).unwrap();
    let edited = edit_manifest(&bytes, |m| {
        m["workbooks"][1]["columns"][0]["masked"] =
            serde_json::json!([[1, 3], [4, usize::MAX], [3, 2]]);
    });
    let back = file::from_bytes(&edited).unwrap();
    let c = &back.workbooks[1].columns[0];
    assert_eq!(
        (0..c.len()).map(|i| c.is_masked(i)).collect::<Vec<_>>(),
        [false, true, true, false, true]
    );
}

#[test]
fn oscilloscope_import_round_trips_and_is_compact() {
    let mut s = Session::new(Project::empty());
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../novaplot-io/tests/data/rs_rte");
    s.import_file(&dir.join("20261022-134554_CHAN1.csv"), true)
        .unwrap();
    let csv_len = std::fs::metadata(dir.join("20261022-134554_CHAN1.csv"))
        .unwrap()
        .len();
    let bytes = file::to_bytes(&s.project).unwrap();
    assert_eq!(file::from_bytes(&bytes).unwrap(), s.project);
    assert!(
        (bytes.len() as u64) < csv_len,
        "{} bytes vs CSV {csv_len}",
        bytes.len()
    );
}

#[test]
fn save_and_load_files() {
    let dir = std::env::temp_dir().join(format!("novaplot-file-test-{}", std::process::id()));
    let path = dir.join("sub/demo.novaplot");
    let p = rich_project();
    file::save(&p, &path).unwrap();
    assert_eq!(file::load(&path).unwrap(), p);
    assert!(!path.with_extension("novaplot.tmp").exists());
    // Overwriting works and leaves no temp file.
    file::save(&Project::demo(), &path).unwrap();
    assert_eq!(file::load(&path).unwrap(), Project::demo());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn readable_manifest() {
    let bytes = file::to_bytes(&Project::demo()).unwrap();
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let manifest: serde_json::Value =
        serde_json::from_reader(zip.by_name("manifest.json").unwrap()).unwrap();
    assert_eq!(manifest["format"], "novaplot-project");
    assert_eq!(manifest["version"], FORMAT_VERSION);
    assert_eq!(
        manifest["workbooks"][0]["columns"][1]["meta"]["long_name"],
        "Model"
    );
    assert!(zip.by_name("data/b0c0.arrow").is_ok());
}

#[test]
fn newer_versions_and_garbage_are_refused() {
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    zip.start_file("manifest.json", zip::write::SimpleFileOptions::default())
        .unwrap();
    std::io::Write::write_all(
        &mut zip,
        br#"{"format":"novaplot-project","version":99,"app_version":"9.0.0"}"#,
    )
    .unwrap();
    let newer = zip.finish().unwrap().into_inner();
    let e = file::from_bytes(&newer).unwrap_err();
    assert!(
        matches!(e, FileError::Format(_)) && e.to_string().contains("newer Novaplot (9.0.0"),
        "{e}"
    );

    let e = file::from_bytes(b"not a zip").unwrap_err();
    assert!(e.to_string().contains("not a Novaplot project"), "{e}");

    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    zip.start_file("other.txt", zip::write::SimpleFileOptions::default())
        .unwrap();
    let other = zip.finish().unwrap().into_inner();
    assert!(
        file::from_bytes(&other)
            .unwrap_err()
            .to_string()
            .contains("no manifest")
    );

    // A missing data file is reported by name.
    let bytes = file::to_bytes(&Project::demo()).unwrap();
    let mut src = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for i in 0..src.len() {
        let f = src.by_index(i).unwrap();
        if f.name().unwrap() != "data/b0c2.arrow" {
            zip.raw_copy_file(f).unwrap();
        }
    }
    let broken = zip.finish().unwrap().into_inner();
    let e = file::from_bytes(&broken).unwrap_err();
    assert!(e.to_string().contains("data/b0c2.arrow"), "{e}");
}

#[path = "project_file/colour_bar.rs"]
mod colour_bar;

/// The project stored in the current fixture: the rich project with a note (format 5), a
/// graph in folder `Figures`, and its first workbook shown there too as a reference with a
/// frame (format 6), header-only freeze and a stored sort key (format 7).
fn fixture_project() -> novaplot_session::Project {
    let mut p = rich_project();
    // This fixture was written before plot names stored their link to the data.
    for graph in &mut p.graphs {
        for layer in &mut graph.layers {
            for plot in &mut layer.plots {
                plot.follow_data = None;
            }
        }
    }
    p.notes.push(fixture_note());
    colour_bar::set_fixture_bar(&mut p);
    p.workbooks[0].view.freeze_headers_only = true;
    p.workbooks[0].view.sorted_by = Some(novaplot_data::SheetSort {
        column: "A".into(),
        descending: false,
    });
    p.assign_ids();
    p.graphs[0].doc.folder = "Figures".into();
    p.workbooks[0].doc.also.push(novaplot_session::Placement {
        folder: "Figures".into(),
        frame: Some(novaplot_session::Frame {
            rect: [700, 24, 640, 440],
            state: novaplot_session::FrameState::Normal,
            z: 1,
        }),
    });
    p
}

/// The note stored in the current fixture (format 5).
fn fixture_note() -> novaplot_session::Note {
    novaplot_session::Note {
        doc: novaplot_core::DocInfo {
            folder: "Notes".into(),
            ..Default::default()
        },
        name: "Lab log".into(),
        text: "# Run 1\n- see [[Graph1]]\n- **calibrated**".into(),
    }
}

/// Format 6 stores pane counts but has no header-only override or sort key.
#[test]
fn v6_preserves_frozen_panes_without_inventing_a_sort_key() {
    let bytes = include_bytes!("data/project/v6.novaplot");
    let project = file::from_bytes(bytes).unwrap();
    let types = project
        .workbooks
        .iter()
        .find(|w| w.name == "Types")
        .unwrap();
    assert_eq!((types.view.frozen_rows, types.view.frozen_columns), (1, 2));
    for wb in &project.workbooks {
        assert!(!wb.view.freeze_headers_only);
        assert_eq!(wb.view.sorted_by, None);
    }
    let manifest = file::manifest_json(&project).unwrap();
    assert_eq!(manifest["version"], FORMAT_VERSION);
    assert_eq!(
        file::from_bytes(&file::to_bytes(&project).unwrap()).unwrap(),
        project
    );
}

/// A pre-band fit record keeps its original constraints and chooses the original display.
#[test]
fn v7_fit_record_loads_with_ordinary_pointwise_defaults() {
    let bytes = edit_manifest(include_bytes!("data/project/v7.novaplot"), |m| {
        let options: serde_json::Value =
            serde_json::from_str(include_str!("data/project/v7-fit-options.json")).unwrap();
        m["operations"] = serde_json::json!([{
            "op": "fit",
            "inputs": { "sheet": m["workbooks"][0]["doc"]["id"], "columns": ["B"], "x": "A" },
            "outputs": [],
            "options": options
        }]);
    });
    let project = file::from_bytes(&bytes).unwrap();
    let options: novaplot_session::operations::FitOptions =
        serde_json::from_value(project.operations[0].options.clone()).unwrap();
    assert_eq!(
        options.robust,
        novaplot_session::analysis::fit::RobustMode::Off
    );
    assert_eq!(options.band, novaplot_session::FitBand::None);
    assert_eq!(options.band_level, 0.95);
    assert!(!options.band_simultaneous);
    assert_eq!(options.params[1].upper, Some(3.0));
    assert_eq!(options.params[1].initial, 3.0);
    assert_eq!(options.fitted, [1.0, 2.12]);
}

/// Files of every released format version must keep loading. When the format changes, keep
/// the old fixture and add a new one (`NOVAPLOT_WRITE_FIXTURE=1` writes the current version).
#[test]
fn stored_fixtures_load() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/project");
    let current = dir.join(format!("v{FORMAT_VERSION}.novaplot"));
    if std::env::var_os("NOVAPLOT_WRITE_FIXTURE").is_some() {
        file::save(&fixture_project(), &current).unwrap();
    }
    let mut n = 0;
    for entry in std::fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        if file::is_project_path(&path) {
            let p = file::load(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            assert!(
                p.workbooks.iter().any(|w| w.name == "Types"),
                "{}",
                path.display()
            );
            // Files from before per-axis sources: X, Y, errors and labels share one sheet.
            for plot in p
                .graphs
                .iter()
                .flat_map(|g| &g.layers)
                .flat_map(|l| &l.plots)
            {
                assert!(plot.x_source.is_empty(), "{}", path.display());
                assert_eq!(plot.x_sheet(), plot.source);
                assert!(plot.errors.source.is_empty() && plot.labels.source.is_empty());
            }
            n += 1;
        }
    }
    assert!(n >= 1, "no fixtures in {}", dir.display());
    // The demo data uses sin/exp, whose last bits differ between platforms (the fixture was
    // written on macOS; CI runs on Linux). Numbers must agree to 1e-12 relative; then the
    // loaded values are taken over so everything else is compared exactly.
    let loaded = if FORMAT_VERSION == 9 && !current.exists() {
        file::from_bytes(&colour_bar::fixture_bytes()).unwrap()
    } else {
        file::load(&current).unwrap()
    };
    let mut expected = fixture_project();
    assert_eq!(loaded.workbooks.len(), expected.workbooks.len());
    for (lw, ew) in loaded.workbooks.iter().zip(expected.workbooks.iter_mut()) {
        assert_eq!(lw.columns.len(), ew.columns.len(), "{}", ew.name);
        for (lc, ec) in lw.columns.iter().zip(ew.columns.iter_mut()) {
            let (a, b) = (lc.to_f64_vec(), ec.to_f64_vec());
            assert_eq!(a.len(), b.len(), "{}: {}", ew.name, ec.meta.short_name);
            let close = a.iter().zip(&b).all(|(x, y)| {
                (x.is_nan() && y.is_nan())
                    || x == y
                    || (x - y).abs() <= 1e-12 * x.abs().max(y.abs())
            });
            assert!(
                close,
                "{}: {} differs beyond 1e-12",
                ew.name, ec.meta.short_name
            );
            if a != b
                && !a
                    .iter()
                    .zip(&b)
                    .all(|(x, y)| x.is_nan() && y.is_nan() || x == y)
            {
                *ec = lc.clone();
            }
        }
    }
    assert_eq!(loaded, expected, "current fixture is up to date");
}

proptest! {
    #[test]
    fn random_numeric_columns_round_trip(cols in prop::collection::vec(
        prop::collection::vec(prop_oneof![Just(f64::NAN), any::<f64>(), -1e6..1e6f64], 0..300), 1..5),
        masked in prop::collection::vec(any::<bool>(), 0..300)) {
        let columns = cols.into_iter().enumerate().map(|(i, v)| {
            let n = v.len();
            let mut c = Column::from_f64(v).with_meta(meta(&format!("C{i}")));
            for (r, m) in masked.iter().enumerate().take(n) {
                if *m { c.set_masked(r, true).unwrap(); }
            }
            c
        }).collect();
        let p = Project { name: "P".into(), workbooks: vec![Workbook { view: Default::default(), name: "B".into(), columns, metadata: Vec::new(), sheet: String::new(), doc: Default::default() }].into(), ..Project::default() };
        prop_assert_eq!(file::from_bytes(&file::to_bytes(&p).unwrap()).unwrap(), p);
    }
}

/// Regression: a failed save renamed the project after the file it could not write.
#[test]
fn failed_save_changes_nothing() {
    let dir = std::env::temp_dir().join(format!("novaplot-failed-save-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // A file where the directory should be.
    let blocker = dir.join("file");
    std::fs::write(&blocker, b"x").unwrap();
    let mut s = Session::new(Project::demo());
    s.add_column(0, "", "", Some("B * 2")).unwrap();
    assert!(s.save(Some(&blocker.join("p.novaplot"))).is_err());
    assert_eq!(s.project.name, "Demo");
    assert!(s.is_modified() && s.file.is_none());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn session_tracks_unsaved_changes() {
    let dir = std::env::temp_dir().join(format!("novaplot-session-test-{}", std::process::id()));
    let mut s = Session::new(Project::demo());
    assert!(!s.is_modified());
    assert!(s.save(None).unwrap_err().contains("Choose a file name"));
    s.add_column(0, "", "", Some("B * 2")).unwrap();
    assert!(s.is_modified());

    let msg = s.save(Some(&dir.join("My data"))).unwrap();
    let path = dir.join("My data.novaplot");
    assert!(msg.contains("My data.novaplot"), "{msg}");
    assert_eq!(s.file.as_deref(), Some(path.as_path()));
    assert_eq!(s.project.name, "My data");
    assert!(!s.is_modified());

    s.execute("edit.undo").unwrap();
    assert!(s.is_modified());
    s.save(None).unwrap();
    assert!(!s.is_modified());

    let saved = s.project.clone();
    let mut t = Session::new(Project::empty());
    t.open(&path).unwrap();
    assert_eq!(t.project, saved);
    assert!(!t.is_modified());
    assert!(
        t.history.undo_label().is_none(),
        "opening starts a fresh history"
    );
    // Formulas keep working after loading.
    t.add_column(0, "", "", Some("A + 1")).unwrap();
    assert!(t.is_modified());

    assert!(
        t.open(&dir.join("missing.novaplot"))
            .unwrap_err()
            .contains("Could not open")
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Unusable resolutions give an error message, not a panic or a gigantic image.
#[test]
fn export_with_bad_resolution_is_refused() {
    use novaplot_session::ExportFormat;
    let dir = std::env::temp_dir().join(format!("novaplot-export-dpi-{}", std::process::id()));
    let s = Session::new(Project::demo());
    for dpi in [0.0, -72.0, f64::NAN, f64::INFINITY, 1e7] {
        let path = dir.join("x.png");
        let r = s.export_graph(
            0,
            &path,
            ExportFormat::Png {
                dpi,
                transparent: false,
            },
        );
        assert!(r.is_err(), "{dpi}: {r:?}");
        assert!(!path.exists());
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn export_graph_in_all_formats() {
    use novaplot_session::ExportFormat;
    let dir = std::env::temp_dir().join(format!("novaplot-export-test-{}", std::process::id()));
    let s = Session::new(Project::demo());
    for (name, f) in [
        (
            "g.png",
            ExportFormat::Png {
                dpi: 150.0,
                transparent: false,
            },
        ),
        (
            "t.png",
            ExportFormat::Png {
                dpi: 72.0,
                transparent: true,
            },
        ),
        ("g.svg", ExportFormat::Svg),
        ("g.pdf", ExportFormat::Pdf),
    ] {
        let path = dir.join(name);
        let msg = s.export_graph(0, &path, f).unwrap();
        assert!(msg.contains("Exported Graph1"), "{msg}");
        let bytes = std::fs::read(&path).unwrap();
        assert!(bytes.len() > 1000, "{name} is {} bytes", bytes.len());
    }
    assert!(
        std::fs::read(dir.join("g.png"))
            .unwrap()
            .starts_with(b"\x89PNG")
    );
    assert!(
        std::fs::read(dir.join("g.pdf"))
            .unwrap()
            .starts_with(b"%PDF")
    );
    assert!(
        String::from_utf8(std::fs::read(dir.join("g.svg")).unwrap())
            .unwrap()
            .contains("<svg")
    );
    assert!(
        s.export_graph(5, &dir.join("x.pdf"), ExportFormat::Pdf)
            .is_err()
    );
    assert_eq!(
        ExportFormat::from_extension(std::path::Path::new("a.PDF"), 300.0),
        Some(ExportFormat::Pdf)
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Format 2: every sheet and graph of a file has an id after loading (a format 1 file gets
/// them in file order, sheets first), ids and folders survive saving, and the folder of a
/// workbook is shared by its sheets.
#[test]
fn ids_and_folders_round_trip() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/project");
    let old = file::load(&dir.join("v1.novaplot")).unwrap();
    let ids: Vec<u64> = old
        .workbooks
        .iter()
        .map(|w| w.doc.id.0)
        .chain(old.graphs.iter().map(|g| g.doc.id.0))
        .collect();
    assert_eq!(ids, (1..=ids.len() as u64).collect::<Vec<_>>());

    let mut p = old;
    p.workbooks[0].doc.folder = "Sample A/raw".into();
    p.graphs[0].doc.folder = "Figures".into();
    let again = file::from_bytes(&file::to_bytes(&p).unwrap()).unwrap();
    assert_eq!(again, p);
    assert_eq!(again.folders(), ["Figures", "Sample A", "Sample A/raw"]);
    assert_eq!(
        again.graph(p.graphs[0].doc.id).unwrap().name,
        p.graphs[0].name
    );
}
