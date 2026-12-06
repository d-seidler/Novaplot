//! Reproducible snapshot-history workloads. Run ignored tests individually for peak RSS:
//! the operating system keeps the high-water mark for the lifetime of the test process.

use novaplot_data::{Column, ColumnData, ColumnMeta, ops::Condition};
use novaplot_session::{
    CellEdit, FitRequest, History, Project, ReduceRows, ReshapeOp, ReshapeSpec, Session,
    jobs::JobKind,
};
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

// Count requested heap bytes in this benchmark process. Releasing history while the live
// project and external snapshots stay alive isolates allocations owned solely by history.
struct HeapCounter;
static LIVE_BYTES: AtomicUsize = AtomicUsize::new(0);
#[global_allocator]
static ALLOCATOR: HeapCounter = HeapCounter;

// SAFETY: all allocations and deallocations forward the original pointer and layout to
// System. The counter allocates nothing and changes only for successful allocations.
#[allow(unsafe_code)]
unsafe impl GlobalAlloc for HeapCounter {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let ptr = unsafe { System.alloc(layout) };
        if !ptr.is_null() {
            LIVE_BYTES.fetch_add(layout.size(), Ordering::Relaxed);
        }
        ptr
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        let ptr = unsafe { System.alloc_zeroed(layout) };
        if !ptr.is_null() {
            LIVE_BYTES.fetch_add(layout.size(), Ordering::Relaxed);
        }
        ptr
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        let ptr = unsafe { System.realloc(ptr, layout, size) };
        if !ptr.is_null() {
            LIVE_BYTES.fetch_add(size.wrapping_sub(layout.size()), Ordering::Relaxed);
        }
        ptr
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe {
            System.dealloc(ptr, layout);
        }
        LIVE_BYTES.fetch_sub(layout.size(), Ordering::Relaxed);
    }
}

fn release_history(s: &mut Session) {
    let estimate = s.history.memory_estimate(&s.project);
    let before = LIVE_BYTES.load(Ordering::Relaxed);
    s.history = History::default();
    let after = LIVE_BYTES.load(Ordering::Relaxed);
    println!(
        "history-only heap bytes {}, estimated {estimate}",
        before - after
    );
}

/// Resident and peak resident bytes, where the OS exposes them.
#[cfg(target_os = "macos")]
fn rss() -> Option<(u64, u64)> {
    // Darwin's mach_task_basic_info is a four-byte-aligned array of natural_t.
    // The first three 64-bit fields are virtual, resident and maximum resident size.
    #[allow(unsafe_code)]
    unsafe {
        unsafe extern "C" {
            static mach_task_self_: u32;
            fn task_info(task: u32, flavor: i32, info: *mut u32, count: *mut u32) -> i32;
        }
        let mut info = [0u32; 12];
        let mut count = info.len() as u32;
        (task_info(mach_task_self_, 20, info.as_mut_ptr(), &mut count) == 0).then(|| {
            let size = |i: usize| u64::from(info[i]) | (u64::from(info[i + 1]) << 32);
            (size(2), size(4))
        })
    }
}

#[cfg(not(target_os = "macos"))]
fn rss() -> Option<(u64, u64)> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let bytes = |key| {
        let line = status.lines().find(|line| line.starts_with(key))?;
        Some(1024 * line.split_whitespace().nth(1)?.parse::<u64>().ok()?)
    };
    Some((bytes("VmRSS:")?, bytes("VmHWM:")?))
}

fn timed(f: impl FnOnce()) -> u128 {
    let start = Instant::now();
    f();
    start.elapsed().as_micros()
}

fn percentiles(mut samples: Vec<u128>) -> [u128; 2] {
    samples.sort_unstable();
    [50usize, 95].map(|p| samples[(p * samples.len()).div_ceil(100) - 1])
}

/// Block identities and lengths in the numeric workload, without pinning a snapshot.
fn blocks(s: &Session, book: usize) -> Vec<(usize, usize)> {
    s.project.workbooks[book]
        .columns
        .iter()
        .flat_map(|col| {
            let ColumnData::F64(data) = col.data() else {
                unreachable!()
            };
            data.chunks()
                .map(|chunk| (chunk.as_ptr() as usize, std::mem::size_of_val(chunk)))
        })
        .collect()
}

fn workload(rows: usize, held_roots: bool, sheets: usize) {
    let mut project = Project::demo();
    let mut large = project.workbooks[0].clone();
    large.columns = ["A", "B"]
        .into_iter()
        .enumerate()
        .map(|(i, name)| {
            Column::from_f64((0..rows).map(|r| (r + i) as f64).collect::<Vec<_>>())
                .with_meta(ColumnMeta::named(name))
        })
        .collect();
    for i in 0..sheets {
        large.name = format!("Data{i}");
        project.workbooks.push(large.clone());
    }
    drop(large);
    let mut s = Session::new(project);
    let fit = FitRequest {
        function: "Line".into(),
        ..Default::default()
    };
    let start = Instant::now();
    let trial = s.fit_compute(0, 0, 0, &fit).unwrap();
    let compute = start.elapsed().as_micros();
    let start = Instant::now();
    let record = s.fit_commit(0, 0, 0, &trial).unwrap().record.unwrap();
    println!(
        "fit compute/apply us: {compute}/{}",
        start.elapsed().as_micros()
    );
    drop(trial);
    let book = s.project.sheet_index("Data0", None).unwrap();
    s.history = History::default();
    let baseline = rss();
    let (release, wait) = std::sync::mpsc::channel();
    if held_roots {
        s.spawn_job("Hold input", JobKind::Run, &[], move |root, _| {
            let _ = wait.recv();
            std::hint::black_box(root);
            Ok(Box::new(|_| Ok(String::new())))
        });
    }
    let mut autosave = None;
    let mut commits = Vec::new();
    let mut edit = |s: &mut Session, label, f: &mut dyn FnMut(&mut Session)| {
        let prior = s.history.memory_estimate(&s.project);
        let elapsed = timed(|| f(s));
        let bytes = s.history.memory_estimate(&s.project);
        println!(
            "{label}: {elapsed} us, {bytes} retained bytes (delta {}), depth {}",
            bytes as i128 - prior as i128,
            s.history.undo_len()
        );
        commits.push(elapsed);
        bytes
    };
    let original = blocks(&s, book);
    edit(&mut s, "rename", &mut |s| {
        s.edit_graph("Rename graph", |g, _| {
            g.name = "Renamed".into();
            Ok(g.name.clone())
        })
        .unwrap();
    });
    assert_eq!(blocks(&s, book), original);
    let cell = |s: &mut Session, text: &str| {
        s.set_cells(
            book,
            &[CellEdit {
                column: 1,
                row: 1,
                text: text.into(),
            }],
        )
        .unwrap();
    };
    edit(&mut s, "one cell", &mut |s| cell(s, "-1"));
    let replaced: Vec<_> = original
        .iter()
        .zip(blocks(&s, book))
        .filter(|(old, new)| **old != *new)
        .collect();
    assert_eq!(replaced.len(), 1);
    assert_eq!(replaced[0].0.1, rows.min(65536) * 8);
    let at = (rows / 2).min(65536);
    edit(&mut s, "mask", &mut |s| {
        s.mask_cells(book, &[(1, at - 1..at + 1)], true).unwrap();
    });
    for i in 0..8 {
        edit(&mut s, "sort", &mut |s| {
            s.sort_rows(book, 0, i % 2 == 0).unwrap();
        });
        if held_roots && i == 0 {
            autosave = Some(s.project.clone());
        }
    }
    edit(&mut s, "filter", &mut |s| {
        s.set_column_filter(
            book,
            "A",
            Some(Condition::Between {
                min: None,
                max: Some(50.),
                inclusive: true,
            }),
        )
        .unwrap();
    });
    edit(&mut s, "filtered cell", &mut |s| cell(s, "-3"));
    edit(&mut s, "reshape", &mut |s| {
        s.reshape_sheet(&ReshapeSpec {
            book,
            op: ReshapeOp::ReduceRows(ReduceRows::EveryNth(10)),
            replace: false,
        })
        .unwrap();
    });
    edit(&mut s, "replace fit", &mut |s| {
        let mut options = s.project.operations[record].options.clone();
        options["x_max"] = 4.into();
        s.rerun_with(record, options).unwrap();
    });
    let depth = s.history.undo_len();
    let mut undo = Vec::new();
    let mut redo = Vec::new();
    let mut jumps = Vec::new();
    for _ in 0..5 {
        while s.history.undo_len() > 0 {
            undo.push(timed(|| {
                s.execute("edit.undo").unwrap();
            }));
        }
        while s.history.redo_len() > 0 {
            redo.push(timed(|| {
                s.execute("edit.redo").unwrap();
            }));
        }
        jumps.push(timed(|| {
            s.undo_to(0).unwrap();
        }));
        jumps.push(timed(|| {
            s.undo_to(usize::MAX).unwrap();
        }));
    }
    println!(
        "rows {rows}, sheets {sheets}, held {held_roots}: depth {depth}, dropped {}, bytes {}, peak RSS above loaded {:?}, median/p95 us: commit {:?}, undo {:?}, redo {:?}, jump {:?}",
        s.history.trimmed(),
        s.history.memory_estimate(&s.project),
        baseline
            .zip(rss())
            .map(|((loaded, _), (_, peak))| peak.saturating_sub(loaded)),
        percentiles(commits),
        percentiles(undo),
        percentiles(redo),
        percentiles(jumps)
    );
    release_history(&mut s);
    std::hint::black_box(autosave);
    let _ = release.send(());
    while s.jobs.busy() {
        s.poll_jobs();
        std::thread::yield_now();
    }
}

#[test]
#[ignore = "large snapshot benchmark"]
fn million_rows() {
    workload(1_000_000, false, 1);
}

#[test]
#[ignore = "large snapshot benchmark"]
fn ten_million_rows() {
    workload(10_000_000, false, 1);
}

#[test]
#[ignore = "compares retention with a job and recovery snapshot"]
fn million_rows_held() {
    workload(1_000_000, true, 1);
}

#[test]
#[ignore = "compares retention with a job and recovery snapshot"]
fn ten_million_rows_held() {
    workload(10_000_000, true, 1);
}

#[test]
#[ignore = "document-heavy snapshot benchmark"]
fn many_documents() {
    workload(32, false, 500);
}

#[test]
#[ignore = "compares heap ownership with the estimate for a single oversize step"]
fn oversize_sort() {
    let mut p = Project::demo();
    p.workbooks[0].columns = vec![
        Column::from_f64((0..1_000_000).map(|r| r as f64).collect::<Vec<_>>())
            .with_meta(ColumnMeta::named("A")),
    ];
    let mut s = Session::new(p);
    s.history.set_memory_limit(1 << 20);
    s.sort_rows(0, 0, true).unwrap();
    assert_eq!(s.history.undo_len(), 1);
    assert!(s.history.memory_estimate(&s.project) > 8_000_000);
    assert!(s.history.over_budget_step().is_some());
    release_history(&mut s);
}

#[test]
#[ignore = "compares retained redo bytes with the heap for a mixed-type worksheet"]
fn oversize_redo() {
    let rows = 1_000_000;
    let mut s = Session::new(Project::empty());
    s.history.set_memory_limit(1 << 20);
    let mut sheet = novaplot_session::empty_workbook("Mixed");
    let label: std::sync::Arc<str> = "shared sample label".into();
    let mut integers = Column::from_i64(vec![1; rows]);
    integers
        .set(rows - 1, novaplot_data::Value::Missing)
        .unwrap();
    integers.set_masked_range(65535..65537, true);
    sheet.columns = vec![
        integers.named("A"),
        Column::from_text(std::iter::repeat_n(label, rows)).named("B"),
        Column::from_categories((0..rows).map(|i| ["left", "right"][i % 2])).named("C"),
    ];
    s.add_workbook(sheet);
    s.execute("edit.undo").unwrap();
    assert_eq!(s.history.redo_len(), 1);
    assert!(s.history.over_budget_step().is_some());
    release_history(&mut s);
}
