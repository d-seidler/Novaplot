//! Text column benchmarks for the project-file path (Arrow conversion). Run with
//! `cargo test --release -p novaplot-data --features arrow --test perf -- --ignored --nocapture`.
//! The data is generated in the test; nothing large is committed.
#![cfg(feature = "arrow")]

use std::collections::HashSet;
use std::sync::Arc;
use std::time::Instant;

use arrow_array::StringArray;
use novaplot_data::{Column, ColumnData, ColumnMeta};

fn time<T>(label: &str, f: impl FnOnce() -> T) -> T {
    let t0 = Instant::now();
    let out = f();
    println!("{label:<40} {:>9.1} ms", t0.elapsed().as_secs_f64() * 1e3);
    out
}

/// Approximate heap bytes of a text column: 16 bytes per cell for the `Arc<str>` pointer
/// plus, per distinct allocation, the reference counts (16 bytes) and the text.
fn text_heap_bytes(col: &Column) -> (usize, usize) {
    let ColumnData::Text(c) = col.data() else {
        panic!("not a text column");
    };
    let mut seen = HashSet::new();
    let mut bytes = 16 * c.len();
    for s in c.iter() {
        if seen.insert(Arc::as_ptr(s) as *const u8 as usize) {
            bytes += 16 + s.len();
        }
    }
    (bytes, seen.len())
}

#[test]
#[ignore = "benchmark"]
fn perf_text_arrow_2m() {
    const ROWS: usize = 2_000_000;
    for (label, distinct) in [("20 distinct", Some(20)), ("all distinct", None)] {
        let array: StringArray = (0..ROWS)
            .map(|i| {
                let k = distinct.map_or(i, |d| (i * 7919) % d);
                Some(format!("sample-{k}-ü"))
            })
            .collect();
        let col = time(&format!("from_arrow 2M text, {label}"), || {
            Column::from_arrow(&array, ColumnMeta::default()).unwrap()
        });
        let (bytes, allocs) = text_heap_bytes(&col);
        println!(
            "  text column: ~{:.1} MB, {allocs} string allocations",
            bytes as f64 / 1e6
        );
        let back = time(&format!("to_arrow 2M text, {label}"), || col.to_arrow());
        assert_eq!(back.len(), ROWS);
        time(&format!("drop column 2M text, {label}"), || drop(col));
    }
}
