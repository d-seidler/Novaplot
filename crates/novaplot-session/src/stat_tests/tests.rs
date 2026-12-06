//! Numerical references and worksheet layout checks for statistical tests.

use super::*;
use crate::Project;
use novaplot_data::ColumnMeta;

/// R `sleep$extra` by group.
const SLEEP1: [f64; 10] = [0.7, -1.6, -0.2, -1.2, -0.1, 3.4, 3.7, 0.8, 0.0, 2.0];
const SLEEP2: [f64; 10] = [1.9, 0.8, 1.1, 0.1, -0.1, 4.4, 5.5, 1.6, 4.6, 3.4];
/// R `PlantGrowth$weight` by group (ctrl, trt1, trt2).
const PLANTS: [[f64; 10]; 3] = [
    [4.17, 5.58, 5.18, 6.11, 4.50, 4.61, 5.17, 4.53, 5.33, 5.14],
    [4.81, 4.17, 4.41, 3.59, 5.87, 3.83, 6.03, 4.89, 4.32, 4.69],
    [6.31, 5.12, 5.54, 5.50, 5.37, 5.29, 4.92, 6.15, 5.80, 5.26],
];

fn num(short: &str, long: &str, v: &[f64]) -> Column {
    Column::from_f64(v.to_vec()).with_meta(ColumnMeta {
        short_name: short.into(),
        long_name: long.into(),
        ..ColumnMeta::default()
    })
}

fn text(short: &str, long: &str, v: Vec<String>) -> Column {
    Column::from_text(v).with_meta(ColumnMeta {
        short_name: short.into(),
        long_name: long.into(),
        ..ColumnMeta::default()
    })
}

/// A session with one sheet of `samples` as raw columns A, B, … followed by the same
/// data indexed: a value column and a text group column.
fn session(samples: &[(&str, &[f64])]) -> (Session, usize) {
    let mut cols: Vec<Column> = samples
        .iter()
        .enumerate()
        .map(|(k, (n, v))| num(&novaplot_io::csv::short_name(k), n, v))
        .collect();
    let k = cols.len();
    let values: Vec<f64> = samples
        .iter()
        .flat_map(|(_, v)| v.iter().copied())
        .collect();
    let groups: Vec<String> = samples
        .iter()
        .flat_map(|(n, v)| std::iter::repeat_n((*n).to_owned(), v.len()))
        .collect();
    cols.push(num(&novaplot_io::csv::short_name(k), "Value", &values));
    cols.push(text(&novaplot_io::csv::short_name(k + 1), "Group", groups));
    let mut s = Session::new(Project::empty());
    let mut wb = crate::empty_workbook("Data");
    wb.columns = cols;
    let b = s.add_workbook(wb);
    (s, b)
}

fn spec(book: usize, test: StatTest, input: StatInput) -> TestSpec {
    TestSpec {
        book,
        test,
        input,
        options: StatOptions::default(),
    }
}

fn close(got: f64, want: f64, tol: f64) {
    assert!((got - want).abs() <= tol, "got {got}, want {want}");
}

/// Runs `spec` raw and indexed (`raw` columns vs. value column `values` and group column
/// `values + 1`): same report, one sheet, one undo step. Returns the report.
fn raw_and_indexed(s: &mut Session, mut sp: TestSpec, values: usize) -> StatReport {
    let raw = s.compute_test(&sp).unwrap();
    let raw_input = sp.input.clone();
    sp.input = StatInput::Indexed {
        values,
        groups: vec![values + 1],
    };
    let indexed = s.compute_test(&sp).unwrap();
    same(&raw, &indexed);
    sp.input = raw_input;
    let n = s.project.workbooks.len();
    let steps = s.history.undo_steps();
    let sheet = s.run_test(&sp).unwrap();
    assert_eq!(s.project.workbooks.len(), n + 1);
    assert_eq!(s.history.undo_steps(), steps + 1, "one undo step");
    assert_eq!(s.active_book, Some(sheet));
    let wb = &s.project.workbooks[sheet];
    assert_eq!(
        wb.metadata
            .iter()
            .find(|(k, _)| k == "conclusion")
            .unwrap()
            .1,
        raw.conclusion
    );
    s.history.undo(&mut s.project);
    assert_eq!(s.project.workbooks.len(), n);
    raw
}

/// Raw and indexed input give the same report (NaN equal to NaN).
fn same(raw: &StatReport, indexed: &StatReport) {
    assert_eq!(raw.tables.len(), indexed.tables.len());
    for (a, b) in raw.tables.iter().zip(&indexed.tables) {
        for (x, y) in a.columns.iter().zip(&b.columns) {
            let ok = match (&x.cells, &y.cells) {
                (Cells::Numbers(u), Cells::Numbers(v)) => {
                    u.len() == v.len()
                        && u.iter()
                            .zip(v)
                            .all(|(p, q)| p == q || (p.is_nan() && q.is_nan()))
                }
                (u, v) => u == v,
            };
            assert!(
                ok && x.name == y.name,
                "{} / {}: {x:?} vs {y:?}",
                a.title,
                x.name
            );
        }
    }
    assert_eq!(raw.conclusion, indexed.conclusion);
}

/// The numbers of the sheet column with long name `name` whose comment is `table`.
fn sheet_numbers(s: &Session, sheet: usize, table: &str, name: &str) -> Vec<f64> {
    s.project.workbooks[sheet]
        .columns
        .iter()
        .find(|c| c.meta.comments == table && c.meta.long_name == name)
        .unwrap_or_else(|| panic!("no column {table} / {name}"))
        .to_f64_vec()
}

fn assert_fails_without_sheet(s: &mut Session, sp: &TestSpec, needle: &str) {
    let n = s.project.workbooks.len();
    let e = s.run_test(sp).unwrap_err();
    assert!(e.contains(needle), "{e}");
    assert_eq!(s.project.workbooks.len(), n, "no sheet on error");
}

/// R 4.3: `t.test(extra ~ group, sleep)`: t = −1.8608, df = 17.776, p = 0.07939;
/// `t.test(extra ~ group, sleep, paired = TRUE)`: t = −4.0621, df = 9, p = 0.002833.
#[test]
fn hypothesis_tests_report_and_layouts() {
    let (mut s, b) = session(&[("Drug 1", &SLEEP1), ("Drug 2", &SLEEP2)]);
    let sp = spec(b, StatTest::TTestTwo, StatInput::Columns(vec![0, 1]));
    let r = raw_and_indexed(&mut s, sp.clone(), 2);
    let t = r.table("Test").unwrap();
    close(t.numbers("Statistic").unwrap()[0], -1.8608, 1e-4);
    close(t.numbers("df").unwrap()[0], 17.776, 1e-3);
    close(t.numbers("p-value").unwrap()[0], 0.07939, 1e-5);
    assert!(
        r.conclusion.starts_with("Not significant"),
        "{}",
        r.conclusion
    );
    let lib = t_test_two(&SLEEP1, &SLEEP2, 0.0, false, &TestOptions::default()).unwrap();
    let sheet = s.run_test(&sp).unwrap();
    assert_eq!(s.project.workbooks[sheet].name, "[Data]TTest1");
    assert_eq!(sheet_numbers(&s, sheet, "Test", "p-value")[0], lib.p_value);
    assert_eq!(
        sheet_numbers(&s, sheet, "Samples", "Mean")[1],
        lib.samples[1].mean
    );

    let paired = spec(b, StatTest::TTestPaired, StatInput::Columns(vec![0, 1]));
    let r = raw_and_indexed(&mut s, paired, 2);
    let t = r.table("Test").unwrap();
    close(t.numbers("Statistic").unwrap()[0], -4.0621, 1e-4);
    close(t.numbers("p-value").unwrap()[0], 0.002833, 1e-6);
    assert!(r.conclusion.starts_with("Significant"), "{}", r.conclusion);

    // Variance tests on the same data agree with the library.
    let mut lev = spec(b, StatTest::Levene, StatInput::Columns(vec![0, 1]));
    lev.options.set("levene_center", "mean").unwrap();
    let r = raw_and_indexed(&mut s, lev, 2);
    let lib = levene_test(&[&SLEEP1, &SLEEP2], LeveneCenter::Mean).unwrap();
    assert_eq!(r.tables[0].numbers("p-value").unwrap()[0], lib.p_value);

    // Invalid input: one group, a text column.
    let one = spec(b, StatTest::TTestTwo, StatInput::Columns(vec![0]));
    assert_fails_without_sheet(&mut s, &one, "2 samples");
    let text = spec(b, StatTest::TTestOne, StatInput::Columns(vec![3]));
    assert_fails_without_sheet(&mut s, &text, "no numbers");
    let mut z = spec(b, StatTest::ZTestOne, StatInput::Columns(vec![0]));
    assert_fails_without_sheet(&mut s, &z, "σ");
    z.options.set("sigma", "2").unwrap();
    let r = s.compute_test(&z).unwrap();
    let lib = z_test_one(&SLEEP1, 2.0, 0.0, &TestOptions::default()).unwrap();
    assert_eq!(r.tables[0].numbers("p-value").unwrap()[0], lib.p_value);
}

/// Successes per row with trials per row: the binomial test of the summed counts.
#[test]
fn count_tests_sum_the_rows() {
    let (mut s, b) = session(&[
        ("Lot A", &[38.0, 41.0, 37.0]),
        ("Lot B", &[44.0, 43.0, 45.0]),
    ]);
    let mut sp = spec(b, StatTest::Binomial, StatInput::Columns(vec![0]));
    sp.options.set("exposure", "50").unwrap();
    sp.options.set("null_value", "0.8").unwrap();
    let r = s.compute_test(&sp).unwrap();
    let lib = binom_test(116, 150, 0.8, &TestOptions::default()).unwrap();
    assert_eq!(r.tables[0].numbers("p-value").unwrap()[0], lib.p_value);
    sp.test = StatTest::ProportionTwo;
    sp.input = StatInput::Columns(vec![0, 1]);
    raw_and_indexed(&mut s, sp, 2);
    let mut bad = spec(b, StatTest::Binomial, StatInput::Columns(vec![2]));
    bad.input = StatInput::Columns(vec![0]);
    bad.options.set("exposure", "0.5").unwrap();
    assert!(s.compute_test(&bad).unwrap_err().contains("whole number"));
}

/// R 4.3: `summary(aov(weight ~ group, PlantGrowth))`: F = 4.846, p = 0.01591 (df 2, 27).
#[test]
fn anova_report_and_layouts() {
    let (mut s, b) = session(&[
        ("ctrl", &PLANTS[0]),
        ("trt1", &PLANTS[1]),
        ("trt2", &PLANTS[2]),
    ]);
    let sp = spec(b, StatTest::AnovaOneWay, StatInput::Columns(vec![0, 1, 2]));
    let r = raw_and_indexed(&mut s, sp.clone(), 3);
    let t = r.table("ANOVA").unwrap();
    close(t.numbers("F").unwrap()[0], 4.846, 1e-3);
    close(t.numbers("p-value").unwrap()[0], 0.01591, 1e-5);
    assert_eq!(t.numbers("df").unwrap(), &[2.0, 27.0]);
    // Tukey HSD: only trt2 − trt1 is significant (p adj = 0.012).
    let ph = r.table("Post-hoc test (Tukey)").unwrap();
    close(ph.numbers("p (adjusted)").unwrap()[2], 0.0120064, 1e-6);
    assert!(r.conclusion.contains("trt2 − trt1"), "{}", r.conclusion);
    assert!(!r.conclusion.contains("trt1 − ctrl"), "{}", r.conclusion);
    let sheet = s.run_test(&sp).unwrap();
    assert_eq!(s.project.workbooks[sheet].name, "[Data]ANOVA1");
    let groups: Vec<&str> = PLANTS
        .iter()
        .zip(["ctrl", "trt1", "trt2"])
        .flat_map(|(v, n)| std::iter::repeat_n(n, v.len()))
        .collect();
    let values: Vec<f64> = PLANTS.iter().flatten().copied().collect();
    let lib = anova_one_way(&values, &groups).unwrap();
    assert_eq!(
        sheet_numbers(&s, sheet, "ANOVA", "p-value")[0],
        lib.table.terms[0].p_value
    );

    let one = spec(b, StatTest::AnovaOneWay, StatInput::Columns(vec![0]));
    assert_fails_without_sheet(&mut s, &one, "2 groups");
    let text = spec(
        b,
        StatTest::AnovaOneWay,
        StatInput::Indexed {
            values: 4,
            groups: vec![3],
        },
    );
    assert_fails_without_sheet(&mut s, &text, "no numbers");
    // The two-way ANOVA needs two factor columns.
    let two = spec(b, StatTest::AnovaTwoWay, StatInput::Columns(vec![0, 1]));
    assert_fails_without_sheet(&mut s, &two, "indexed");
}

/// Repeated measures: raw columns (conditions) and indexed subject/condition columns.
#[test]
fn repeated_measures_layouts_agree() {
    let (mut s, b) = session(&[
        ("ctrl", &PLANTS[0]),
        ("trt1", &PLANTS[1]),
        ("trt2", &PLANTS[2]),
    ]);
    let subjects: Vec<String> = (0..3)
        .flat_map(|_| (1..=10).map(|i| format!("S{i}")))
        .collect();
    s.project.workbooks[b]
        .columns
        .push(text("F", "Subject", subjects));
    for test in [StatTest::AnovaRepeated, StatTest::Friedman] {
        let raw = s
            .compute_test(&spec(b, test, StatInput::Columns(vec![0, 1, 2])))
            .unwrap();
        let indexed = s
            .compute_test(&spec(
                b,
                test,
                StatInput::Indexed {
                    values: 3,
                    groups: vec![5, 4],
                },
            ))
            .unwrap();
        same(&raw, &indexed);
    }
    let blocks: Vec<Vec<f64>> = (0..10)
        .map(|i| PLANTS.iter().map(|g| g[i]).collect())
        .collect();
    let refs: Vec<&[f64]> = blocks.iter().map(Vec::as_slice).collect();
    let lib = friedman(&refs).unwrap();
    let r = s
        .compute_test(&spec(
            b,
            StatTest::Friedman,
            StatInput::Columns(vec![0, 1, 2]),
        ))
        .unwrap();
    assert_eq!(r.tables[0].numbers("p-value").unwrap()[0], lib.p_value);
}

/// R 4.3: `kruskal.test(weight ~ group, PlantGrowth)`: χ² = 7.9882, df = 2, p = 0.01842.
#[test]
fn nonparametric_report_and_layouts() {
    let (mut s, b) = session(&[
        ("ctrl", &PLANTS[0]),
        ("trt1", &PLANTS[1]),
        ("trt2", &PLANTS[2]),
    ]);
    let sp = spec(
        b,
        StatTest::KruskalWallis,
        StatInput::Columns(vec![0, 1, 2]),
    );
    let r = raw_and_indexed(&mut s, sp, 3);
    let t = r.table("Test").unwrap();
    close(t.numbers("Statistic").unwrap()[0], 7.9882, 1e-4);
    close(t.numbers("p-value").unwrap()[0], 0.01842, 1e-5);
    let dunn = dunn_test(&[&PLANTS[0], &PLANTS[1], &PLANTS[2]], PAdjust::Holm).unwrap();
    let got = r
        .table("Dunn's test")
        .unwrap()
        .numbers("p (adjusted)")
        .unwrap();
    assert_eq!(got[2], dunn.comparisons[2].p_value);

    let mw = spec(b, StatTest::MannWhitney, StatInput::Columns(vec![1, 2]));
    let r = s.compute_test(&mw).unwrap();
    let lib = mann_whitney(&PLANTS[1], &PLANTS[2], &RankTestOptions::default()).unwrap();
    assert_eq!(r.tables[0].numbers("p-value").unwrap()[0], lib.p_value);
    for test in [StatTest::KsTwo, StatTest::MedianTest, StatTest::SignTest] {
        let cols = if test == StatTest::MedianTest {
            vec![0, 1, 2]
        } else {
            vec![0, 1]
        };
        s.compute_test(&spec(b, test, StatInput::Columns(cols)))
            .unwrap_or_else(|e| panic!("{test:?}: {e}"));
    }
    let w = spec(b, StatTest::WilcoxonSignedRank, StatInput::Columns(vec![0]));
    let r = s.compute_test(&w).unwrap();
    assert!(r.conclusion.contains("median of ctrl"), "{}", r.conclusion);

    let one = spec(b, StatTest::KruskalWallis, StatInput::Columns(vec![0]));
    assert_fails_without_sheet(&mut s, &one, "two or more groups");
    let text = spec(b, StatTest::MannWhitney, StatInput::Columns(vec![0, 4]));
    assert_fails_without_sheet(&mut s, &text, "no numbers");
}

#[test]
fn correlation_pairs_and_matrix() {
    let x: Vec<f64> = (0..12).map(f64::from).collect();
    let y: Vec<f64> = x.iter().map(|v| 2.0 * v + (v * 1.7).sin()).collect();
    let z: Vec<f64> = x.iter().map(|v| (v * 0.9).cos()).collect();
    let (mut s, b) = session(&[("X", &x), ("Y", &y), ("Z", &z)]);
    let mut sp = spec(b, StatTest::Correlation, StatInput::Columns(vec![0, 1]));
    sp.options.set("method", "spearman").unwrap();
    let r = s.compute_test(&sp).unwrap();
    let lib = cor_test(&x, &y, CorMethod::Spearman, &CorOptions::default()).unwrap();
    assert_eq!(r.tables[0].numbers("p-value").unwrap()[0], lib.p_value);
    assert!(
        r.conclusion.contains("X and Y are correlated"),
        "{}",
        r.conclusion
    );
    sp.input = StatInput::Columns(vec![0, 1, 2]);
    let n = s.project.workbooks.len();
    let sheet = s.run_test(&sp).unwrap();
    assert_eq!(s.project.workbooks.len(), n + 1);
    let m = sheet_numbers(&s, sheet, "Correlation matrix (ρ)", "Y");
    assert_eq!(m[0], lib.estimate);
    let partial = spec(
        b,
        StatTest::PartialCorrelation,
        StatInput::Columns(vec![0, 1, 2]),
    );
    let r = s.compute_test(&partial).unwrap();
    let lib = partial_cor_test(&x, &y, &[&z], CorMethod::Pearson, &CorOptions::default()).unwrap();
    assert_eq!(r.tables[0].numbers("p-value").unwrap()[0], lib.p_value);
    let indexed = spec(
        b,
        StatTest::Correlation,
        StatInput::Indexed {
            values: 3,
            groups: vec![4],
        },
    );
    assert_fails_without_sheet(&mut s, &indexed, "not indexed");
    let one = spec(b, StatTest::Correlation, StatInput::Columns(vec![0]));
    assert_fails_without_sheet(&mut s, &one, "at least 2");
}

#[test]
fn normality_outliers_and_cross_tab() {
    let mut lead = vec![
        12.1, 11.8, 12.3, 11.9, 12.0, 12.4, 11.7, 12.2, 12.0, 11.9, 12.1, 12.3, 11.8,
    ];
    lead.push(14.6);
    let (mut s, b) = session(&[("Lead", &lead), ("Other", &PLANTS[0])]);
    let sp = spec(b, StatTest::Normality, StatInput::Columns(vec![0, 1]));
    let r = s.compute_test(&sp).unwrap();
    let sw = shapiro_wilk(&lead, 0.05).unwrap();
    assert_eq!(r.tables[0].numbers("p-value").unwrap()[0], sw.p_value);
    assert!(
        r.conclusion.contains("Lead is not normally distributed"),
        "{}",
        r.conclusion
    );
    let r = raw_and_indexed(
        &mut s,
        spec(b, StatTest::Outliers, StatInput::Columns(vec![0, 1])),
        2,
    );
    let gr = grubbs(&lead, GrubbsSide::TwoSided, 0.05).unwrap();
    assert_eq!(
        r.tables[0].numbers("Statistic").unwrap()[0],
        gr.test.statistic
    );
    assert!(r.conclusion.contains("row 14 (14.6)"), "{}", r.conclusion);
    // Indexed rows refer to the sheet rows of the values.
    assert_eq!(r.tables[0].texts("Outliers").unwrap()[0], "row 14 (14.6)");

    let a: Vec<f64> = (0..40).map(|i| f64::from(i % 2)).collect();
    let c: Vec<f64> = (0..40).map(|i| f64::from(u8::from(i % 5 < 2))).collect();
    let (mut s, b) = session(&[("Smoker", &a), ("Disease", &c)]);
    let ct = spec(b, StatTest::CrossTab, StatInput::Columns(vec![0, 1]));
    let r = s.compute_test(&ct).unwrap();
    let counts = r.tables[0].numbers("Total").unwrap();
    assert_eq!(counts, &[20.0, 20.0, 40.0]);
    let obs = vec![vec![12.0, 8.0], vec![12.0, 8.0]];
    let lib = chi2_contingency(&obs, true, 0.05).unwrap();
    assert_eq!(r.tables[1].numbers("p-value").unwrap()[0], lib.test.p_value);
    assert_eq!(
        r.tables[1].texts("Test").unwrap().len(),
        2,
        "with Fisher's test"
    );
    s.run_test(&ct).unwrap();
    let bad = spec(b, StatTest::CrossTab, StatInput::Columns(vec![0]));
    assert_fails_without_sheet(&mut s, &bad, "two columns");
}

#[test]
fn ids_and_options_round_trip() {
    for t in StatTest::ALL {
        assert_eq!(StatTest::from_id(t.id()), Some(t));
        assert!(t.family().tests().contains(&t));
        let mut o = StatOptions::default();
        for k in t.options() {
            let v = match *k {
                "alternative" => "less",
                "post_hoc" => "holm",
                "p_adjust" => "bh",
                "levene_center" => "mean",
                "method" => "kendall",
                "ss_type" => "2",
                "max_outliers" => "2",
                "var_equal" | "correct" | "interactions" | "ci_band" => "false",
                "matrix" => "covariance",
                "k" | "restarts" | "seed" => "4",
                "linkage" => "single",
                "distance" => "manhattan",
                "positive" => "yes",
                "subgroup_size" | "phase_one" => "4",
                "rules" => "nelson",
                "max_lag" | "p" | "d" | "q" | "seasonal_p" | "seasonal_d" | "seasonal_q" => "1",
                "period" | "horizon" => "12",
                "estimation" => "ml",
                "model" => "damped",
                "decomposition" => "multiplicative",
                "kpss_null" => "trend",
                _ => "0.5",
            };
            o.set(k, v).unwrap_or_else(|e| panic!("{t:?} {k}: {e}"));
        }
    }
    let mut o = StatOptions::default();
    assert!(o.set("alpha", "2").unwrap_err().contains("between 0 and 1"));
    assert!(o.set("method", "x").unwrap_err().contains("pearson"));
    assert!(o.set("nope", "1").unwrap_err().contains("Unknown"));
}
