//! Streaming and parallel project file I/O, and the memory bound of the undo history.

use std::path::PathBuf;

use novaplot_data::{Column, ColumnData, ColumnMeta};
use novaplot_session::{History, Project, Session, Workbook, file};

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("novaplot-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A file written by the earlier, non-streaming writer still loads, and saving it again with
/// the streaming writer gives the same bytes as encoding it in memory.
#[test]
fn file_from_before_streaming_loads_and_saves_the_same() {
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/project/v1.novaplot");
    let old = file::load(&fixture).unwrap();
    assert_eq!(
        file::from_bytes(&std::fs::read(&fixture).unwrap()).unwrap(),
        old
    );
    let dir = temp_dir("old-format");
    let path = dir.join("resaved.novaplot");
    file::save(&old, &path).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), file::to_bytes(&old).unwrap());
    assert_eq!(file::load(&path).unwrap(), old);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// More columns than encoding threads, in several sheets: every column ends up in its place
/// with its mask.
#[test]
fn many_columns_keep_their_order_and_masks() {
    let mut p = Project::demo();
    for b in 0..3 {
        let columns = (0..37)
            .map(|c| {
                let mut col = if c % 3 == 0 {
                    Column::from_text((0..50).map(|i| format!("{b}/{c}/{i}")))
                } else {
                    Column::from_f64(
                        (0..50 + c)
                            .map(|i| (b * 1000 + c * 10 + i) as f64)
                            .collect::<Vec<_>>(),
                    )
                };
                col.set_masked_range(c..c + 2, true);
                col.with_meta(ColumnMeta::named(format!("C{c}")))
            })
            .collect();
        p.workbooks.push(Workbook {
            view: Default::default(),
            doc: Default::default(),
            name: format!("Many{b}"),
            columns,
            metadata: Vec::new(),
            sheet: String::new(),
        });
    }
    let dir = temp_dir("many-columns");
    let path = dir.join("many.novaplot");
    p.assign_ids();
    file::save(&p, &path).unwrap();
    assert_eq!(file::load(&path).unwrap(), p);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A project whose single column holds `rows` values all different from any other step's.
fn fresh(k: usize, rows: usize) -> Project {
    let mut p = Project::empty();
    p.workbooks.push(Workbook {
        view: Default::default(),
        doc: Default::default(),
        name: "B".into(),
        columns: vec![Column::from_f64(
            (0..rows).map(|i| (k * rows + i) as f64).collect::<Vec<_>>(),
        )],
        metadata: Vec::new(),
        sheet: String::new(),
    });
    p
}

/// Steps that each hold a whole new copy of the data are dropped (oldest first) above the
/// memory limit; the most recent ones still undo correctly.
#[test]
fn undo_memory_is_bounded() {
    const ROWS: usize = 100_000; // 800 kB per step
    let mut h = History::default();
    h.set_memory_limit(5_000_000);
    let mut current = fresh(0, ROWS);
    for k in 1..=40 {
        h.checkpoint(&current, "replace", None);
        current = fresh(k, ROWS);
        assert!(h.memory_estimate(&current) <= 5_000_000 + 2 * ROWS * 8);
    }
    assert!(
        (5..=8).contains(&h.undo_steps()),
        "{} steps kept",
        h.undo_steps()
    );
    assert_eq!(h.undo(&mut current).as_deref(), Some("replace"));
    assert_eq!(current, fresh(39, ROWS));
    assert_eq!(h.redo(&mut current).as_deref(), Some("replace"));
    assert_eq!(current, fresh(40, ROWS));
}

/// Steps that share their data with the project cost (almost) nothing and are all kept.
#[test]
fn shared_snapshots_are_not_counted() {
    let mut h = History::default();
    h.set_memory_limit(100_000);
    let mut p = fresh(0, 100_000);
    for k in 0..100 {
        h.checkpoint(&p, "rename", None);
        p.name = format!("P{k}");
    }
    assert_eq!(h.undo_steps(), 100);
    let bytes = h.memory_estimate(&p);
    assert!((1..100_000).contains(&bytes), "{bytes} bytes of metadata");
    let ColumnData::F64(current) = p.workbooks[0].columns[0].data().clone() else {
        unreachable!()
    };
    while h.undo(&mut p).is_some() {}
    let ColumnData::F64(old) = p.workbooks[0].columns[0].data() else {
        unreachable!()
    };
    assert_eq!(current.shared_chunks_with(old), old.chunks().count());
    assert_eq!(p.name, "Untitled");
}

/// Sorting a large sheet copies all its columns into each undo step: the default history
/// keeps such steps within its limit, and a limit set on the session's history applies.
#[test]
fn repeated_sorts_stay_within_the_limit() {
    let rows = 50_000;
    let columns = (0..4)
        .map(|c| {
            Column::from_f64(
                (0..rows)
                    .map(|i| ((i * 7919 + c) % rows) as f64)
                    .collect::<Vec<_>>(),
            )
            .with_meta(ColumnMeta::named(format!("C{c}")))
        })
        .collect();
    let mut s = Session::new(Project::empty());
    s.add_workbook(Workbook {
        view: Default::default(),
        doc: Default::default(),
        name: "B".into(),
        columns,
        metadata: Vec::new(),
        sheet: String::new(),
    });
    s.history.set_memory_limit(4 * rows * 8 * 3);
    for k in 0..20 {
        s.sort_rows(0, k % 4, k % 2 == 0).unwrap();
        assert!(s.history.memory_estimate(&s.project) <= s.history.memory_limit());
    }
    assert!(s.history.undo_steps() < 10, "{}", s.history.undo_steps());
    s.execute("edit.undo").unwrap();
}
