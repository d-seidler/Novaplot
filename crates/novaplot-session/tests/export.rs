//! Graph export (EPS, EMF, sizes, batch), Office files and data export.

use std::collections::BTreeMap;
use std::io::{Cursor, Read};
use std::path::PathBuf;

use novaplot_data::{Column, ColumnMeta, Value};
use novaplot_io::JsonLayout;
use novaplot_session::{
    DataFormat, ExportFormat, ExportSize, OfficeKind, Project, Session, Workbook,
};

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("novaplot-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

/// The demo project with three graphs (copies of the demo graph, renamed).
fn three_graphs() -> Project {
    let mut p = Project::demo();
    for name in ["Second", "Third"] {
        let mut g = p.graphs[0].clone();
        g.name = name.into();
        p.graphs.push(g);
    }
    p
}

fn unzip(bytes: &[u8]) -> BTreeMap<String, Vec<u8>> {
    let mut z = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut out = BTreeMap::new();
    for i in 0..z.len() {
        let mut f = z.by_index(i).unwrap();
        let mut data = Vec::new();
        f.read_to_end(&mut data).unwrap();
        out.insert(f.name().unwrap().to_string(), data);
    }
    out
}

/// `rclFrame` right and bottom of an EMF header, in 0.01 mm.
fn emf_frame(emf: &[u8]) -> (i32, i32) {
    let i32_at = |o: usize| i32::from_le_bytes(emf[o..o + 4].try_into().unwrap());
    (i32_at(32), i32_at(36))
}

#[test]
fn eps_and_emf_have_signatures_and_the_requested_size() {
    let dir = temp_dir("export-eps-emf");
    let s = Session::new(Project::demo());
    let page = s.project.graphs[0].page.clone();
    let (w, h) = (page.width_pt(), page.height_pt());

    // Page size.
    s.export_graph(0, &dir.join("g.eps"), ExportFormat::Eps)
        .unwrap();
    let eps = String::from_utf8(std::fs::read(dir.join("g.eps")).unwrap()).unwrap();
    assert!(
        eps.starts_with("%!PS-Adobe-3.0 EPSF-3.0\n"),
        "{}",
        &eps[..40]
    );
    assert!(eps.contains(&format!("%%BoundingBox: 0 0 {} {}\n", w.ceil(), h.ceil())));
    let msg = s
        .export_graph(0, &dir.join("g.emf"), ExportFormat::Emf)
        .unwrap();
    assert!(msg.contains("as EMF"), "{msg}");
    let emf = std::fs::read(dir.join("g.emf")).unwrap();
    assert_eq!(&emf[..4], &1u32.to_le_bytes(), "EMR_HEADER first");
    assert_eq!(&emf[40..44], b" EMF");
    let frame = |pt: f64| (pt * 2540.0 / 72.0).round() as i32;
    assert_eq!(emf_frame(&emf), (frame(w), frame(h)));

    // Publishing resize to 8 cm wide, both ways: the aspect ratio is kept.
    let width_pt = 8.0 / 2.54 * 72.0;
    let height_pt = width_pt * h / w;
    for scale_elements in [true, false] {
        let size = ExportSize::Width {
            width_pt,
            scale_elements,
        };
        let msg = s
            .export_graph_sized(0, &dir.join("w.emf"), ExportFormat::Emf, size)
            .unwrap();
        assert!(msg.contains("8.0 ×"), "{msg}");
        let emf = std::fs::read(dir.join("w.emf")).unwrap();
        let (fw, fh) = emf_frame(&emf);
        assert_eq!(fw, 8000);
        assert!((fh - frame(height_pt)).abs() <= 1, "{fh}");
        s.export_graph_sized(0, &dir.join("w.eps"), ExportFormat::Eps, size)
            .unwrap();
        let eps = String::from_utf8(std::fs::read(dir.join("w.eps")).unwrap()).unwrap();
        assert!(eps.contains(&format!(
            "%%BoundingBox: 0 0 {} {}\n",
            width_pt.ceil(),
            height_pt.ceil()
        )));
    }

    // PNG pixels follow the width and dpi: 8 cm at 254 dpi = 800 px.
    s.export_graph_sized(
        0,
        &dir.join("w.png"),
        ExportFormat::Png {
            dpi: 254.0,
            transparent: false,
        },
        ExportSize::Width {
            width_pt,
            scale_elements: true,
        },
    )
    .unwrap();
    let png = std::fs::read(dir.join("w.png")).unwrap();
    assert_eq!(u32::from_be_bytes(png[16..20].try_into().unwrap()), 800);

    for bad in [0.0, -1.0, f64::NAN, 1e9] {
        let size = ExportSize::Width {
            width_pt: bad,
            scale_elements: false,
        };
        assert!(
            s.export_graph_sized(0, &dir.join("bad.pdf"), ExportFormat::Pdf, size)
                .is_err()
        );
    }
    assert!(!dir.join("bad.pdf").exists());
    assert_eq!(
        ExportFormat::from_extension(std::path::Path::new("x.EPS"), 300.0),
        Some(ExportFormat::Eps)
    );
    assert_eq!(
        ExportFormat::from_name("emf", 300.0),
        Some(ExportFormat::Emf)
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn batch_export_writes_one_file_per_graph() {
    let dir = temp_dir("export-batch");
    let mut p = three_graphs();
    let n = p.graphs.len();
    // Two graphs with the same, unsafe name.
    p.graphs[0].name = "a/b".into();
    p.graphs[1].name = "a/b".into();
    let s = Session::new(p);
    let msg = s
        .export_all(
            &[],
            &dir,
            ExportFormat::Svg,
            ExportSize::Page,
            "{n} {graph}",
        )
        .unwrap();
    assert!(
        msg.starts_with(&format!("Exported {n} graph(s) as SVG")),
        "{msg}"
    );
    let mut files: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    files.sort();
    assert_eq!(files.len(), n);
    assert!(files.contains(&"1 a_b.svg".to_string()), "{files:?}");
    assert!(files.contains(&"2 a_b.svg".to_string()), "{files:?}");
    for f in &files {
        assert!(msg.contains(f.as_str()), "{msg} lists {f}");
    }

    // Selected graphs, a pattern without {n}: equal names get a suffix.
    let sub = dir.join("sub");
    s.export_all(
        &[0, 1],
        &sub,
        ExportFormat::Pdf,
        ExportSize::Page,
        "{graph}",
    )
    .unwrap();
    assert!(sub.join("a_b.pdf").exists() && sub.join("a_b-2.pdf").exists());
    assert_eq!(std::fs::read_dir(&sub).unwrap().count(), 2);
    assert!(
        s.export_all(&[99], &sub, ExportFormat::Pdf, ExportSize::Page, "")
            .is_err()
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn office_files_have_one_emf_picture_per_graph() {
    let dir = temp_dir("export-office");
    let s = Session::new(three_graphs());
    let n = s.project.graphs.len();

    let pptx = dir.join("g.pptx");
    let msg = s
        .send_to_office(&[], OfficeKind::PowerPoint, &pptx)
        .unwrap();
    assert!(msg.contains(&format!("{n} graph(s)")), "{msg}");
    let parts = unzip(&std::fs::read(&pptx).unwrap());
    let slides = parts
        .keys()
        .filter(|k| k.starts_with("ppt/slides/slide") && k.ends_with(".xml"))
        .count();
    assert_eq!(slides, n);
    let emfs: Vec<_> = parts
        .iter()
        .filter(|(k, _)| k.starts_with("ppt/media/") && k.ends_with(".emf"))
        .collect();
    assert_eq!(emfs.len(), n);
    assert!(emfs.iter().all(|(_, d)| &d[40..44] == b" EMF"));
    let title = &s.project.graphs[0].name;
    let slide1 = String::from_utf8(parts["ppt/slides/slide1.xml"].clone()).unwrap();
    assert!(slide1.contains(&format!("<a:t>{title}</a:t>")), "title");

    let docx = dir.join("g.docx");
    s.send_to_office(&[1], OfficeKind::Word, &docx).unwrap();
    let parts = unzip(&std::fs::read(&docx).unwrap());
    let doc = String::from_utf8(parts["word/document.xml"].clone()).unwrap();
    assert_eq!(doc.matches("<wp:inline").count(), 1);
    assert!(doc.contains(&s.project.graphs[1].name));
    assert!(parts.contains_key("word/media/image1.emf"));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn every_data_format_round_trips_through_import() {
    let dir = temp_dir("export-data");
    let mut p = Project::empty();
    let mut x = Column::from_f64(vec![0.5, 1.25, -3.0, 1e-7]).with_meta(ColumnMeta::named("A"));
    x.meta.long_name = "Time".into();
    x.meta.units = "s".into();
    let y = Column::from_f64(vec![10.0, 20.5, 30.25, 40.0]).with_meta(ColumnMeta::named("B"));
    let t = Column::from_text(["red", "green", "blue", "x y"]).with_meta(ColumnMeta::named("C"));
    p.workbooks.push(Workbook {
        view: Default::default(),
        doc: Default::default(),
        name: "Data".into(),
        columns: vec![x, y, t],
        metadata: Vec::new(),
        sheet: String::new(),
    });
    let s = Session::new(p);
    let formats = [
        ("d.csv", DataFormat::Csv { delimiter: b',' }),
        ("d.tsv", DataFormat::Csv { delimiter: b'\t' }),
        ("d.xlsx", DataFormat::Xlsx),
        ("d.parquet", DataFormat::Parquet),
        ("d.feather", DataFormat::Arrow),
        ("d.json", DataFormat::Json(JsonLayout::Records)),
        ("c.json", DataFormat::Json(JsonLayout::Columns)),
        ("d.ndjson", DataFormat::Json(JsonLayout::Lines)),
    ];
    for (name, format) in formats {
        let path = dir.join(name);
        let msg = s.export_sheet(0, &path, format).unwrap();
        assert!(msg.contains(format.describe()), "{msg}");
        let imported = novaplot_io::import_all(&path).unwrap_or_else(|e| panic!("{name}: {e}"));
        let cols = &imported[0].columns;
        assert_eq!(cols.len(), 3, "{name}");
        let nums = |c: &Column| -> Vec<f64> {
            c.values()
                .into_iter()
                .map(|v| match v {
                    Value::F64(x) => x,
                    Value::I64(x) => x as f64,
                    v => panic!("{name}: {v:?}"),
                })
                .collect()
        };
        assert_eq!(nums(&cols[0]), [0.5, 1.25, -3.0, 1e-7], "{name}");
        assert_eq!(nums(&cols[1]), [10.0, 20.5, 30.25, 40.0], "{name}");
        let texts: Vec<String> = cols[2]
            .values()
            .into_iter()
            .map(|v| match v {
                Value::Text(s) | Value::Category(s) => s.to_string(),
                v => panic!("{name}: {v:?}"),
            })
            .collect();
        assert_eq!(texts, ["red", "green", "blue", "x y"], "{name}");
        assert_eq!(
            DataFormat::from_extension(&path),
            if name == "c.json" {
                Some(DataFormat::Json(JsonLayout::Records))
            } else {
                Some(format)
            }
        );
    }
    let html = s.sheet_html(0).unwrap();
    assert!(html.contains("<th>Time</th>") && html.contains("<td>red</td>"));
    assert!(
        s.export_sheet(5, &dir.join("x.csv"), DataFormat::Parquet)
            .is_err()
    );
    std::fs::remove_dir_all(&dir).unwrap();
}
