//! Timings of session operations on a project with a large workbook (5 columns × 1,000,000
//! rows). Run with
//! `cargo test --release -p novaplot-session --test perf -- --ignored --nocapture`.

use std::time::{Duration, Instant};

use novaplot_core::props::{ObjectPath, Value};
use novaplot_data::{Column, ColumnMeta};
use novaplot_session::{CellEdit, Project, Session, Workbook, file};

const ROWS: usize = 1_000_000;

fn big_session() -> Session {
    let mut s = Session::new(Project::demo());
    let columns = ["A", "B", "C", "D", "E"]
        .iter()
        .enumerate()
        .map(|(k, name)| {
            let v: Vec<f64> = (0..ROWS).map(|i| (i * (k + 1)) as f64 * 1e-3).collect();
            Column::from_f64(v).with_meta(ColumnMeta::named(*name))
        })
        .collect();
    s.add_workbook(Workbook {
        view: Default::default(),
        doc: Default::default(),
        name: "Big".into(),
        columns,
        metadata: Vec::new(),
        sheet: String::new(),
    });
    s.active_graph = Some(0);
    s
}

/// Runs `f` `n` times and returns the median duration.
fn median(n: usize, mut f: impl FnMut(usize)) -> Duration {
    let mut times: Vec<Duration> = (0..n)
        .map(|k| {
            let t = Instant::now();
            f(k);
            t.elapsed()
        })
        .collect();
    times.sort();
    times[n / 2]
}

#[test]
#[ignore = "benchmark"]
fn session_timings() {
    let mut s = big_session();
    let book = s.project.workbooks.len() - 1;
    let layer = ObjectPath::parse("layer:0");

    let t = median(21, |k| {
        s.set_property(0, &layer, "left", Value::Float(10.0 + k as f64), None)
            .unwrap();
    });
    println!("transact: graph property change      {t:>12.3?}");

    let t = median(21, |k| {
        let edit = CellEdit {
            column: 1,
            row: ROWS / 2,
            text: format!("{}", k as f64 + 0.5),
        };
        s.set_cells(book, &[edit]).unwrap();
    });
    println!("cell edit (1M-row column)            {t:>12.3?}");

    let t = median(21, |_| {
        s.execute("edit.undo").unwrap();
    });
    println!("undo                                 {t:>12.3?}");

    let t = median(21, |_| {
        s.execute("edit.redo").unwrap();
    });
    println!("redo                                 {t:>12.3?}");

    let t = Instant::now();
    s.add_column(book, "", "", Some("A*2+sin(B)")).unwrap();
    println!(
        "add formula column A*2+sin(B)        {:>12.3?}",
        t.elapsed()
    );
    let f = s.project.workbooks[book].columns.len() - 1;
    assert_eq!(s.project.workbooks[book].columns[f].len(), ROWS);

    // A cell edit in A recalculates the formula column.
    let t = median(7, |k| {
        let edit = CellEdit {
            column: 0,
            row: 3,
            text: format!("{}", k as f64 + 0.25),
        };
        s.set_cells(book, &[edit]).unwrap();
    });
    println!("cell edit + formula recompute        {t:>12.3?}");

    s.active_book = Some(book);
    let t = median(7, |_| {
        s.execute("column.recalculate").unwrap();
    });
    println!("recalculate, result unchanged        {t:>12.3?}");

    let t = median(5, |k| {
        s.mask_rows(book, 0..ROWS, k % 2 == 0).unwrap();
    });
    println!("mask/unmask all 1M rows (5 columns)  {t:>12.3?}");

    let t = median(21, |k| {
        s.set_property(0, &layer, "left", Value::Float(20.0 + k as f64), None)
            .unwrap();
    });
    println!("graph property change after edits    {t:>12.3?}");

    let col = &s.project.workbooks[book].columns[1];
    let t = median(7, |_| {
        std::hint::black_box(col.missing_count());
    });
    println!("missing_count (1M)                   {t:>12.3?}");
    let other = col.clone();
    let t = median(7, |_| {
        std::hint::black_box(*col == other);
    });
    println!("column == clone (1M)                 {t:>12.3?}");
    let copy = Column::from_f64(col.to_f64_vec()).with_meta(col.meta.clone());
    let t = median(7, |_| {
        std::hint::black_box(*col == copy);
    });
    println!("column == deep copy (1M)             {t:>12.3?}");
}

/// A project with 20 numeric and 5 text columns of 1M rows, some missing values, masked rows,
/// a formula column and several graphs.
fn file_project() -> Project {
    let mut columns: Vec<Column> = (0..20)
        .map(|k| {
            let v: Vec<f64> = (0..ROWS)
                .map(|i| {
                    if k % 4 == 1 && i % 97 == 0 {
                        f64::NAN
                    } else {
                        ((i as f64) * 1e-3 * (k + 1) as f64).sin() * 100.0 + i as f64
                    }
                })
                .collect();
            Column::from_f64(v).with_meta(ColumnMeta::named(format!("N{k}")))
        })
        .collect();
    for k in 0..5 {
        let mut c = Column::from_text((0..ROWS).map(|i| format!("sample {} / {k}", i % 5000)))
            .with_meta(ColumnMeta::named(format!("T{k}")));
        if k == 0 {
            c.set_masked_range(100..200_000, true);
            for i in (300_000..ROWS).step_by(1013) {
                c.set_masked_range(i..i + 1, true);
            }
        }
        columns.push(c);
    }
    columns[0].set_masked_range(10..20, true);
    columns[0].set_masked_range(500_000..500_100, true);
    let mut p = Project::demo();
    p.workbooks.push(Workbook {
        view: Default::default(),
        doc: Default::default(),
        name: "Big".into(),
        columns,
        metadata: Vec::new(),
        sheet: String::new(),
    });
    let g = p.graphs[0].clone();
    for i in 0..4 {
        let mut g = g.clone();
        g.name = format!("Graph{}", i + 2);
        p.graphs.push(g);
    }
    p
}

/// Save, load and file size of a 25 × 1M project. Run with
/// `cargo test --release -p novaplot-session --test perf file_timings -- --ignored --nocapture`.
#[test]
#[ignore = "benchmark"]
fn file_timings() {
    let mut s = Session::new(file_project());
    let book = s.project.workbooks.len() - 1;
    s.add_column(book, "", "", Some("N0*2+sin(N1)")).unwrap();
    let dir = std::env::temp_dir().join(format!("novaplot-file-perf-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("big.novaplot");
    let raw: usize = s.project.workbooks[book]
        .columns
        .iter()
        .map(|c| c.len() * 8)
        .sum();

    let t = Instant::now();
    let bytes = novaplot_session::file::to_bytes(&s.project).unwrap();
    println!(
        "to_bytes                             {:>12.3?}",
        t.elapsed()
    );
    let size = bytes.len();
    drop(bytes);
    let t = median(3, |_| {
        novaplot_session::file::save(&s.project, &path).unwrap()
    });
    println!("save (incl. fsync)                   {t:>12.3?}");
    println!(
        "file size                            {:>9.1} MB ({:.0}% of 8 B/cell)",
        size as f64 / 1e6,
        100.0 * size as f64 / raw as f64
    );
    let mut loaded = None;
    let t = median(3, |_| {
        loaded = Some(novaplot_session::file::load(&path).unwrap());
    });
    println!("load                                 {t:>12.3?}");
    assert!(loaded.unwrap() == s.project);

    // Worst case for the mask ranges: every other row of a 1M column masked.
    let mut p = Project::empty();
    let mut c = Column::from_f64(vec![1.0; ROWS]).with_meta(ColumnMeta::named("M"));
    for i in (0..ROWS).step_by(2) {
        c.set_masked_range(i..i + 1, true);
    }
    p.workbooks.push(Workbook {
        view: Default::default(),
        doc: Default::default(),
        name: "Masked".into(),
        columns: vec![c],
        metadata: Vec::new(),
        sheet: String::new(),
    });
    let t = Instant::now();
    file::save(&p, &path).unwrap();
    println!(
        "save, every other row masked         {:>12.3?}",
        t.elapsed()
    );
    let t = Instant::now();
    assert!(file::load(&path).unwrap() == p);
    println!(
        "load, every other row masked         {:>12.3?}",
        t.elapsed()
    );
    println!(
        "file size, every other row masked    {:>9.1} MB",
        std::fs::metadata(&path).unwrap().len() as f64 / 1e6
    );
    std::fs::remove_dir_all(&dir).unwrap();
}
