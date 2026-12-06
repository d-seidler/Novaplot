//! End-to-end workflow on a large data set: import a CSV, add formula columns, sort, mask a
//! range, statistics on all columns, a graph with a fit, peak finding, then undo everything
//! step by step and redo it.
//!
//! The benchmark (2,000,000 rows × 6 columns) prints the time per step:
//! `cargo test --release -p novaplot-session --test e2e -- --ignored --nocapture`.
//! The same scenario on 1,000 rows runs as a normal test and checks every step against
//! reference values computed by hand in this file.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use novaplot_analysis::peaks::{Bounds, FindPeaksOptions, find_peaks};
use novaplot_analysis::stats::Describe;
use novaplot_data::{Column, Value};
use novaplot_plot::PlotKind;
use novaplot_session::{FitRequest, Project, Session};

/// Labels of column D.
const LABELS: [&str; 3] = ["alpha", "beta", "gamma"];

/// The generated data, row by row as written to the CSV.
struct Data {
    /// Permuted position of each row: after sorting by A, row `i` lands at `pos[i]`.
    pos: Vec<usize>,
}

impl Data {
    fn new(n: usize) -> Self {
        // 7919 is prime and does not divide 2,000,000 or 1,000, so this is a permutation.
        let pos = (0..n).map(|i| (i * 7919 + 13) % n).collect();
        Data { pos }
    }

    fn n(&self) -> usize {
        self.pos.len()
    }

    /// A at sorted position `j`: 0 … 100.
    fn a(&self, j: usize) -> f64 {
        j as f64 / self.n() as f64 * 100.0
    }

    /// B at sorted position `j`: two Gaussian peaks (x = 40 and 75) on a baseline of 5 with
    /// a small ripple.
    fn b(&self, j: usize) -> f64 {
        let x = self.a(j);
        5.0 + 10.0 * (-(x - 40.0).powi(2) / (2.0 * 9.0)).exp()
            + 4.0 * (-(x - 75.0).powi(2) / (2.0 * 4.0)).exp()
            + 0.01 * (j as f64 * 0.7).sin()
    }

    /// E at sorted position `j`.
    fn e(&self, j: usize) -> f64 {
        j as f64 * 0.5 - 7.0
    }

    /// F of original row `i` (`None` = empty cell).
    fn f(&self, i: usize) -> Option<f64> {
        (!i.is_multiple_of(10)).then_some((i % 100) as f64 * 0.25)
    }

    fn write_csv(&self, path: &Path) {
        use std::fmt::Write as _;
        let mut s = String::with_capacity(self.n() * 64);
        s.push_str("A,B,C,D,E,F\n");
        for (i, &j) in self.pos.iter().enumerate() {
            let f = self.f(i).map_or_else(String::new, |v| v.to_string());
            writeln!(
                s,
                "{},{},{i},{},{},{f}",
                self.a(j),
                self.b(j),
                LABELS[i % 3],
                self.e(j)
            )
            .unwrap();
        }
        std::fs::write(path, s).unwrap();
    }
}

/// Timings of the steps, printed as a table.
#[derive(Default)]
struct Timer {
    steps: Vec<(String, Duration)>,
}

impl Timer {
    fn run<T>(&mut self, name: &str, f: impl FnOnce() -> T) -> T {
        let t = Instant::now();
        let r = f();
        self.steps.push((name.to_owned(), t.elapsed()));
        r
    }

    /// Prints the fastest time of each step over several runs (robust against other load
    /// on the machine).
    fn print_best(runs: &[Timer], rows: usize) {
        let best = Timer {
            steps: runs[0]
                .steps
                .iter()
                .enumerate()
                .map(|(k, (name, _))| {
                    let d = runs.iter().map(|t| t.steps[k].1).min().unwrap();
                    (name.clone(), d)
                })
                .collect(),
        };
        println!(
            "\nEnd-to-end scenario, {rows} rows, best of {} runs:",
            runs.len()
        );
        best.print();
    }

    fn print(&self) {
        println!("{:<44} {:>12}", "step", "time");
        for (name, d) in &self.steps {
            let flag = if *d > Duration::from_millis(100) {
                "  > 100 ms"
            } else {
                ""
            };
            println!("{name:<44} {:>12.3?}{flag}", d);
        }
        let total: Duration = self.steps.iter().map(|(_, d)| *d).sum();
        println!("{:<44} {total:>12.3?}", "total");
    }
}

/// Results of the scenario, for the checks.
struct Outcome {
    session: Session,
    book: usize,
    imported: Vec<Column>,
    stats: Vec<(String, Describe)>,
    fit: Vec<f64>,
    peaks: Vec<f64>,
    final_columns: Vec<Column>,
}

fn csv_path(rows: usize) -> PathBuf {
    Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("e2e_{rows}.csv"))
}

fn scenario(data: &Data, timer: &mut Timer) -> Outcome {
    let n = data.n();
    let path = csv_path(n);
    data.write_csv(&path);

    let mut s = Session::new(Project::demo());
    let before = s.history.undo_steps();
    let (book, _, _) = timer.run("import CSV", || s.import_file(&path, false).unwrap());
    let imported = s.project.workbooks[book].columns.clone();
    assert_eq!(imported.len(), 6);
    assert_eq!(imported[0].len(), n);

    timer.run("add formula column G = A*2+B", || {
        s.add_column(book, "", "", Some("A*2+B")).unwrap()
    });
    timer.run("add formula column H = sqrt(abs(E))", || {
        s.add_column(book, "", "", Some("sqrt(abs(E))")).unwrap()
    });
    timer.run("sort by A", || s.sort_rows(book, 0, false).unwrap());
    timer.run("mask rows n/10 … n/5", || {
        s.mask_rows(book, n / 10..n / 5, true).unwrap()
    });
    let cols: Vec<usize> = (0..8).collect();
    let stats = timer.run("describe all columns", || {
        s.describe_columns(book, &cols).unwrap()
    });
    timer.run("statistics sheet on all columns", || {
        s.column_statistics(book, &cols).unwrap()
    });
    let graph = timer.run("graph of B against A", || {
        s.plot_columns(book, Some(0), &[1], PlotKind::Line).unwrap()
    });
    let request = FitRequest {
        function: "GaussAmp".into(),
        x_range: Some((25.0, 55.0)),
        ..FitRequest::default()
    };
    let fit = timer.run("fit GaussAmp on x in 25 … 55", || {
        s.fit_plot(graph, 0, 0, &request).unwrap()
    });
    let fit: Vec<f64> = fit.parameters.iter().map(|p| p.value).collect();
    let wb = &s.project.workbooks[book];
    let peaks = timer.run("find peaks (prominence ≥ 1)", || {
        let x = wb.column("A").unwrap().analysis_values();
        let y = wb.column("B").unwrap().analysis_values();
        let (x, y): (Vec<f64>, Vec<f64>) = x
            .iter()
            .zip(&y)
            .filter(|(x, y)| x.is_finite() && y.is_finite())
            .unzip();
        let opts = FindPeaksOptions {
            prominence: Bounds {
                min: Some(1.0),
                max: None,
            },
            ..FindPeaksOptions::default()
        };
        find_peaks(&x, &y, &opts).unwrap()
    });
    let peaks = peaks.iter().map(|p| p.x).collect();
    let final_columns = s.project.workbooks[book].columns.clone();

    let steps = s.history.undo_steps() - before;
    for k in 0..steps {
        timer.run(&format!("undo {}", k + 1), || {
            s.execute("edit.undo").unwrap()
        });
    }
    assert_eq!(s.history.undo_steps(), before);
    for k in 0..steps {
        timer.run(&format!("redo {}", k + 1), || {
            s.execute("edit.redo").unwrap()
        });
    }
    Outcome {
        session: s,
        book,
        imported,
        stats,
        fit,
        peaks,
        final_columns,
    }
}

/// `|a − b| ≤ tol · max(1, |b|)`.
fn close(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol * b.abs().max(1.0)
}

/// Mean, min, max and count of the finite values (the hand-made reference statistics).
fn reference_stats(v: &[f64]) -> (usize, f64, f64, f64) {
    let ok: Vec<f64> = v.iter().copied().filter(|x| x.is_finite()).collect();
    let n = ok.len();
    let mean = ok.iter().sum::<f64>() / n as f64;
    let min = ok.iter().copied().fold(f64::INFINITY, f64::min);
    let max = ok.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    (n, mean, min, max)
}

#[test]
fn scenario_matches_reference_values() {
    check_scenario(1000);
}

/// Large enough for the fast paths: CSV blocks parsed on several threads, columns described
/// in parallel, radix sorts for the rows and for the quantiles.
#[test]
fn scenario_matches_reference_values_on_fast_paths() {
    check_scenario(120_000);
}

/// Runs the scenario on `n` rows and checks every step against values computed here.
fn check_scenario(n: usize) {
    let data = Data::new(n);
    let out = scenario(&data, &mut Timer::default());
    let s = &out.session;
    let wb = &s.project.workbooks[out.book];

    // The import reads the CSV exactly.
    // Each column converted once, not once per cell (N-1: that took seconds).
    let num: Vec<Vec<f64>> = out.imported.iter().map(Column::to_f64_vec).collect();
    for (i, &j) in data.pos.iter().enumerate() {
        assert_eq!(num[0][i], data.a(j));
        assert_eq!(num[1][i], data.b(j));
        assert_eq!(num[2][i], i as f64);
        assert_eq!(
            out.imported[3].get(i).unwrap(),
            Value::Text(LABELS[i % 3].into())
        );
        assert_eq!(num[4][i], data.e(j));
        match data.f(i) {
            Some(f) => assert_eq!(num[5][i], f),
            None => assert!(out.imported[5].is_missing(i)),
        }
    }

    // After redo everything is back: sorted by A, formulas evaluated, rows masked.
    assert_eq!(wb.columns, out.final_columns);
    assert_eq!(wb.columns.len(), 8);
    let mut row_of = vec![0; n];
    for (i, &j) in data.pos.iter().enumerate() {
        row_of[j] = i;
    }
    let col = |name: &str| wb.column(name).unwrap().to_f64_vec();
    let (a, b, c, e, f, g, h) = (
        col("A"),
        col("B"),
        col("C"),
        col("E"),
        col("F"),
        col("G"),
        col("H"),
    );
    let d = wb.column("D").unwrap();
    for j in 0..n {
        let i = row_of[j];
        assert_eq!(a[j], data.a(j), "A row {j}");
        assert_eq!(b[j], data.b(j), "B row {j}");
        assert_eq!(c[j], i as f64, "C row {j}");
        assert_eq!(d.get(j).unwrap(), Value::Text(LABELS[i % 3].into()));
        assert_eq!(e[j], data.e(j), "E row {j}");
        assert_eq!(f[j].is_nan(), data.f(i).is_none(), "F row {j}");
        if let Some(fv) = data.f(i) {
            assert_eq!(f[j], fv, "F row {j}");
        }
        assert_eq!(g[j], data.a(j) * 2.0 + data.b(j), "G row {j}");
        assert_eq!(h[j], data.e(j).abs().sqrt(), "H row {j}");
        let masked = (n / 10..n / 5).contains(&j);
        for col in &wb.columns {
            assert_eq!(col.is_masked(j), masked, "mask row {j}");
        }
    }

    // Statistics leave out the masked rows and the empty cells.
    let unmasked = |v: &[f64]| -> Vec<f64> {
        v.iter()
            .enumerate()
            .map(|(j, &x)| {
                if (n / 10..n / 5).contains(&j) {
                    f64::NAN
                } else {
                    x
                }
            })
            .collect()
    };
    for (k, v) in [&a, &b, &c, &e, &f, &g, &h].into_iter().enumerate() {
        let k = if k >= 3 { k + 1 } else { k };
        let (cnt, mean, min, max) = reference_stats(&unmasked(v));
        let (name, got) = &out.stats[k];
        assert_eq!(got.n, cnt, "N of {name}");
        assert!(close(got.mean, mean, 1e-12), "mean of {name}");
        assert_eq!(got.min, min, "min of {name}");
        assert_eq!(got.max, max, "max of {name}");
        // Quantiles (R type 7) of the sorted values.
        let mut sorted: Vec<f64> = unmasked(v).into_iter().filter(|x| x.is_finite()).collect();
        sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let quantile = |p: f64| {
            let h = (sorted.len() - 1) as f64 * p;
            let lo = h.floor() as usize;
            let hi = (lo + 1).min(sorted.len() - 1);
            sorted[lo] + (h - lo as f64) * (sorted[hi] - sorted[lo])
        };
        assert!(close(got.q1, quantile(0.25), 1e-12), "Q1 of {name}");
        assert!(close(got.median, quantile(0.5), 1e-12), "median of {name}");
        assert!(close(got.q3, quantile(0.75), 1e-12), "Q3 of {name}");
    }
    assert_eq!(out.stats[3].1.n, 0, "text column D has no numbers");
    let report = wb.name.clone() + "";
    assert!(
        s.project
            .workbooks
            .iter()
            .any(|w| w.name.ends_with("DescStats1") && w.name.contains(&report)),
        "statistics sheet"
    );

    // The fit finds the first peak: y0 = 5, xc = 40, σ = 3, amplitude 10.
    let [y0, xc, w, amp] = out.fit[..] else {
        panic!("4 parameters expected, got {:?}", out.fit);
    };
    assert!(close(y0, 5.0, 1e-2), "y0 = {y0}");
    assert!(close(xc, 40.0, 1e-3), "xc = {xc}");
    assert!(close(w, 3.0, 1e-2), "w = {w}");
    assert!(close(amp, 10.0, 1e-2), "A = {amp}");

    // Both peaks, within one row (0.1) of their centres.
    assert_eq!(out.peaks.len(), 2, "peaks at {:?}", out.peaks);
    assert!((out.peaks[0] - 40.0).abs() <= 0.1, "{:?}", out.peaks);
    assert!((out.peaks[1] - 75.0).abs() <= 0.1, "{:?}", out.peaks);
}

#[test]
#[ignore = "benchmark"]
fn large_scenario_timings() {
    let data = Data::new(2_000_000);
    let runs: Vec<Timer> = (0..3)
        .map(|_| {
            let mut timer = Timer::default();
            let out = scenario(&data, &mut timer);
            assert_eq!(
                out.session.project.workbooks[out.book].columns,
                out.final_columns
            );
            assert_eq!(out.peaks.len(), 2, "peaks at {:?}", out.peaks);
            assert!((out.fit[1] - 40.0).abs() < 1e-3);
            timer
        })
        .collect();
    Timer::print_best(&runs, data.n());
    chunks_after_row_edits(data.n());
}

/// Storage chunks of a float column.
fn chunk_count(c: &Column) -> usize {
    match c.data() {
        novaplot_data::ColumnData::F64(v) => v.chunks().count(),
        _ => 0,
    }
}

/// Single-row inserts and deletes in a long column must not fragment its storage: undo
/// snapshots clone every chunk handle, and every further edit walks all chunks.
fn chunks_after_row_edits(n: usize) {
    let mut c = Column::from_f64((0..n).map(|i| i as f64).collect::<Vec<_>>());
    let fresh = chunk_count(&c);
    let mut state = 12_345_u64;
    let t = Instant::now();
    for k in 0..5000 {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        let at = (state >> 20) as usize % c.len();
        if k % 2 == 0 {
            c.insert_missing(at, 1).unwrap();
        } else {
            c.remove_range(at..at + 1).unwrap();
        }
    }
    let edits = t.elapsed();
    let t = Instant::now();
    let snapshots: Vec<Column> = (0..1000).map(|_| c.clone()).collect();
    let clones = t.elapsed();
    println!(
        "\n5000 single-row inserts/deletes: {edits:.3?}; chunks {fresh} → {}; \
         1000 snapshots {clones:.3?}",
        chunk_count(&c)
    );
    assert_eq!(snapshots.len(), 1000);
    assert!(chunk_count(&c) <= 2 * fresh + 2);
}
