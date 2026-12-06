//! Import/export benchmarks. Run with
//! `cargo test --release -p novaplot-io --test perf -- --ignored --nocapture`.
//! The data is generated in the test; nothing large is committed.

use std::fmt::Write as _;
use std::time::Instant;

use novaplot_data::{Column, DataType};
use novaplot_io::clipboard::{detect_decimal_comma, parse_number, parse_tsv};
use novaplot_io::csv::{CsvExportOptions, CsvOptions, read_csv_str, write_csv_string};

/// Deterministic pseudo-random numbers (xorshift), so runs are comparable.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
}

fn time<T>(label: &str, f: impl FnOnce() -> T) -> T {
    let t0 = Instant::now();
    let out = f();
    println!("{label:<40} {:>9.1} ms", t0.elapsed().as_secs_f64() * 1e3);
    out
}

/// `rows` × `cols` numbers with a header row, `delim` between fields.
fn numeric_text(rows: usize, cols: usize, delim: char, decimal_comma: bool) -> String {
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    let mut s = String::with_capacity(rows * cols * 14);
    for j in 0..cols {
        if j > 0 {
            s.push(delim);
        }
        let _ = write!(s, "col{j}");
    }
    s.push('\n');
    for i in 0..rows {
        let _ = write!(s, "{i}");
        for _ in 1..cols {
            s.push(delim);
            let v = (rng.next() - 0.5) * 2000.0;
            let start = s.len();
            let _ = write!(s, "{v:.6}");
            if decimal_comma {
                // Safe: the number is ASCII.
                let t = s[start..].replace('.', ",");
                s.truncate(start);
                s.push_str(&t);
            }
        }
        s.push('\n');
    }
    s
}

#[test]
#[ignore = "benchmark"]
fn perf_csv_2m_by_6() {
    let text = time("generate 2M x 6 CSV", || {
        numeric_text(2_000_000, 6, ',', false)
    });
    println!("  size: {:.1} MB", text.len() as f64 / 1e6);
    let imp = time("read_csv_str 2M x 6", || {
        read_csv_str(&text, "t", &CsvOptions::default()).unwrap()
    });
    assert_eq!(imp.columns.len(), 6);
    assert_eq!(imp.columns[0].len(), 2_000_000);
    assert_eq!(imp.columns[3].data_type(), DataType::F64);
    let opts = CsvExportOptions::default();
    let out = time("write_csv_string 2M x 6", || {
        write_csv_string(&imp.columns, &opts)
    });
    assert!(out.len() > 1_000_000);
}

#[test]
#[ignore = "benchmark"]
fn perf_tsv_decimal_comma_1m_by_4() {
    let text = time("generate 1M x 4 TSV (decimal comma)", || {
        numeric_text(1_000_000, 4, '\t', true)
    });
    println!("  size: {:.1} MB", text.len() as f64 / 1e6);
    let imp = time("read_csv_str 1M x 4 decimal comma", || {
        read_csv_str(&text, "t", &CsvOptions::default()).unwrap()
    });
    assert_eq!(imp.columns.len(), 4);
    assert_eq!(imp.columns[0].len(), 1_000_000);
    assert_eq!(imp.columns[2].data_type(), DataType::F64);
}

/// `rows` rows of an index and a text column; the text cycles through `distinct` values
/// (with non-ASCII characters), or is unique per row when `distinct` is `None`.
fn text_csv(rows: usize, distinct: Option<usize>) -> String {
    let mut s = String::with_capacity(rows * 24);
    s.push_str("i,label\n");
    for i in 0..rows {
        let k = distinct.map_or(i, |d| (i * 7919) % d);
        let _ = writeln!(s, "{i},sample-{k}-ü");
    }
    s
}

/// Approximate heap bytes of a text column: 16 bytes per cell for the `Arc<str>` pointer
/// plus, per distinct allocation, the reference counts (16 bytes) and the text.
fn text_heap_bytes(col: &Column) -> (usize, usize) {
    let novaplot_data::ColumnData::Text(c) = col.data() else {
        panic!("not a text column");
    };
    let mut seen = std::collections::HashSet::new();
    let mut bytes = 16 * c.len();
    for s in c.iter() {
        if seen.insert(std::sync::Arc::as_ptr(s) as *const u8 as usize) {
            bytes += 16 + s.len();
        }
    }
    (bytes, seen.len())
}

#[test]
#[ignore = "benchmark"]
fn perf_csv_text_2m() {
    for (label, distinct) in [("20 distinct", Some(20)), ("all distinct", None)] {
        let text = text_csv(2_000_000, distinct);
        let imp = time(&format!("read_csv_str 2M text, {label}"), || {
            read_csv_str(&text, "t", &CsvOptions::default()).unwrap()
        });
        assert_eq!(imp.columns[1].data_type(), DataType::Text);
        assert_eq!(imp.columns[1].len(), 2_000_000);
        let (bytes, allocs) = text_heap_bytes(&imp.columns[1]);
        println!(
            "  text column: ~{:.1} MB, {allocs} string allocations",
            bytes as f64 / 1e6
        );
        let opts = CsvExportOptions::default();
        let out = time(&format!("write_csv_string 2M text, {label}"), || {
            write_csv_string(&imp.columns, &opts)
        });
        assert!(out.len() > text.len() / 2);
        time(&format!("drop imported 2M text, {label}"), || drop(imp));
    }
}

#[test]
#[ignore = "benchmark"]
fn perf_clipboard_200k() {
    let text = numeric_text(200_000, 5, '\t', true).replace('\n', "\r\n");
    let table = time("parse_tsv 200k x 5", || parse_tsv(&text));
    assert_eq!(table.rows.len(), 200_001);
    let dc = time("detect_decimal_comma 200k x 5", || {
        detect_decimal_comma(&table)
    });
    assert!(dc);
    let n = time("parse_number all cells 200k x 5", || {
        table
            .rows
            .iter()
            .flatten()
            .filter(|c| parse_number(c, dc).is_some())
            .count()
    });
    assert_eq!(n, 1_000_000);
}

#[test]
#[ignore = "benchmark"]
fn perf_xlsx_200k_by_6() {
    let mut rng = Rng(42);
    let cols: Vec<Column> = (0..6)
        .map(|_| Column::from_f64((0..200_000).map(|_| rng.next()).collect::<Vec<_>>()))
        .collect();
    let dir = std::env::temp_dir().join(format!("novaplot-perf-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("big.xlsx");
    time("export_xlsx 200k x 6", || {
        novaplot_io::export_xlsx(&[("Data", &cols)], &path).unwrap()
    });
    let imp = time("read_spreadsheet 200k x 6", || {
        novaplot_io::spreadsheet::read_spreadsheet(&path).unwrap()
    });
    assert_eq!(imp[0].columns[0].len(), 200_000);
    assert_eq!(imp[0].columns[5].get(7).unwrap(), cols[5].get(7).unwrap());
    let _ = std::fs::remove_file(&path);
    let _ = std::fs::remove_dir(&dir);
}
