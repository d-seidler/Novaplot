use novaplot_data::{Column, ColumnMeta, ColumnRole};
use novaplot_session::analysis::smooth::{Edge, gaussian, moving_average};
use novaplot_session::analysis::stats::{DescribeOptions, describe};
use novaplot_session::{Project, STATS_COLUMNS, Session, SmoothMethod, Workbook, stats_row};

fn session() -> Session {
    let mut s = Session::new(Project::empty());
    let col = |name: &str, role, v: Vec<f64>| {
        Column::from_f64(v).with_meta(ColumnMeta {
            short_name: name.into(),
            long_name: format!("Long {name}"),
            units: "mV".into(),
            role,
            ..ColumnMeta::default()
        })
    };
    s.add_workbook(Workbook {
        view: Default::default(),
        doc: Default::default(),
        name: "Book1".into(),
        columns: vec![
            col("A", ColumnRole::X, vec![0.0, 1.0, 2.0, 4.0, 5.0, 7.0]),
            col("B", ColumnRole::Y, vec![1.0, 4.0, 2.0, 8.0, 5.0, 7.0]),
            col("C", ColumnRole::Y, vec![3.0, f64::NAN, 1.0, 2.0, 9.0, 4.0]),
        ],
        metadata: Vec::new(),
        sheet: String::new(),
    });
    s
}

fn values(s: &Session, book: usize, col: usize) -> Vec<f64> {
    s.project.workbooks[book].columns[col].to_f64_vec()
}

fn same(a: f64, b: f64) -> bool {
    (a.is_nan() && b.is_nan()) || (a - b).abs() <= 1e-12 * a.abs().max(1.0)
}

#[test]
fn column_statistics_match_describe_and_skip_masked_cells() {
    let mut s = session();
    s.mask_cells(0, &[(1, 3..4)], true).unwrap();
    let sheet = s.column_statistics(0, &[1, 2]).unwrap();
    assert_eq!(sheet, 1);
    assert_eq!(s.active_book, Some(1));
    let wb = &s.project.workbooks[sheet];
    assert_eq!(wb.name, "[Book1]DescStats1");
    let names: Vec<&str> = wb
        .columns
        .iter()
        .map(|c| c.meta.long_name.as_str())
        .collect();
    assert_eq!(names, STATS_COLUMNS);
    assert_eq!(wb.columns[0].len(), 2);
    assert_eq!(wb.columns[3].meta.units, "mV");

    let opts = DescribeOptions::default();
    let b = describe(&[1.0, 4.0, 2.0, f64::NAN, 5.0, 7.0], &opts);
    let c = describe(&[3.0, f64::NAN, 1.0, 2.0, 9.0, 4.0], &opts);
    assert_eq!(b.n, 5);
    assert_eq!(b.missing, 1);
    for (row, d) in [b, c].iter().enumerate() {
        for (i, want) in stats_row(d).iter().enumerate() {
            let got = values(&s, sheet, i + 1)[row];
            assert!(
                same(got, *want),
                "row {row} {}: {got} ≠ {want}",
                STATS_COLUMNS[i + 1]
            );
        }
    }

    // A second run gets the next name; undo removes it again.
    assert_eq!(s.column_statistics(0, &[1]).unwrap(), 2);
    assert_eq!(s.project.workbooks[2].name, "[Book1]DescStats2");
    s.execute("edit.undo").unwrap();
    assert_eq!(s.project.workbooks.len(), 2);
    assert!(s.column_statistics(0, &[]).is_err());
    assert!(s.column_statistics(0, &[9]).is_err());
}

#[test]
fn smoothing_inserts_a_column_after_the_source() {
    let mut s = session();
    let at = s
        .smooth_column(0, 1, SmoothMethod::MovingAverage { window: 3 })
        .unwrap();
    assert_eq!(at, 2);
    let wb = &s.project.workbooks[0];
    let new = &wb.columns[2];
    assert_eq!(new.meta.long_name, "Long B smoothed");
    assert_eq!(new.meta.short_name, "D");
    assert!(new.meta.formula.is_none());
    assert!(
        new.meta.comments.contains("moving average"),
        "{}",
        new.meta.comments
    );
    let want = moving_average(&values(&s, 0, 1), 3, Edge::Shrink).unwrap();
    assert_eq!(values(&s, 0, 2), want);
    assert_eq!(wb.columns[3].meta.short_name, "C");

    s.execute("edit.undo").unwrap();
    assert_eq!(s.project.workbooks[0].columns.len(), 3);
}

#[test]
fn smoothing_uses_x_and_skips_masked_cells() {
    let mut s = session();
    s.mask_cells(0, &[(2, 0..1)], true).unwrap();
    s.smooth_column(0, 2, SmoothMethod::Gaussian { sigma: 1.5 })
        .unwrap();
    let x = values(&s, 0, 0);
    let y = vec![f64::NAN, f64::NAN, 1.0, 2.0, 9.0, 4.0];
    let want = gaussian(&x, &y, 1.5).unwrap();
    let got = values(&s, 0, 3);
    for (g, w) in got.iter().zip(&want) {
        assert!(same(*g, *w), "{got:?} ≠ {want:?}");
    }
    let err = s
        .smooth_column(0, 1, SmoothMethod::MovingAverage { window: 4 })
        .unwrap_err();
    assert!(err.contains("window"), "{err}");
    assert_eq!(s.project.workbooks[0].columns.len(), 4);
}

#[test]
fn smoothing_and_statistics_on_degenerate_columns() {
    let cols: Vec<(&str, Vec<f64>)> = vec![
        ("empty", vec![]),
        ("one", vec![2.0]),
        ("all missing", vec![f64::NAN; 5]),
        ("constant", vec![3.0; 7]),
        ("huge", vec![1e308, -1e308, 1e308, 1e308, -1e308]),
        (
            "infinite",
            vec![1.0, f64::INFINITY, 2.0, f64::NEG_INFINITY, 3.0],
        ),
    ];
    let methods = [
        SmoothMethod::MovingAverage { window: 0 },
        SmoothMethod::MovingAverage { window: 1 },
        SmoothMethod::MovingAverage { window: 99 },
        SmoothMethod::SavitzkyGolay {
            window: 5,
            order: 2,
        },
        SmoothMethod::SavitzkyGolay {
            window: 3,
            order: 7,
        },
        SmoothMethod::SavitzkyGolay {
            window: 0,
            order: 0,
        },
        SmoothMethod::Lowess { fraction: 0.5 },
        SmoothMethod::Lowess { fraction: 0.0 },
        SmoothMethod::Lowess { fraction: f64::NAN },
        SmoothMethod::Lowess { fraction: 7.0 },
        SmoothMethod::Gaussian { sigma: 1.0 },
        SmoothMethod::Gaussian { sigma: 0.0 },
        SmoothMethod::Gaussian { sigma: -1.0 },
        SmoothMethod::Gaussian {
            sigma: f64::INFINITY,
        },
        SmoothMethod::Median { window: 3 },
        SmoothMethod::Median { window: 0 },
        SmoothMethod::Median { window: 1000 },
    ];
    for (what, v) in cols {
        for x in [None, Some(vec![1.0; v.len()])] {
            let mut s = Session::new(Project::empty());
            let mut columns = vec![Column::from_f64(v.clone()).with_meta(ColumnMeta::named("B"))];
            if let Some(x) = x.clone() {
                let meta = ColumnMeta {
                    role: ColumnRole::X,
                    ..ColumnMeta::named("A")
                };
                columns.insert(0, Column::from_f64(x).with_meta(meta));
            }
            let y = columns.len() - 1;
            s.add_workbook(Workbook {
                view: Default::default(),
                doc: Default::default(),
                name: "Book1".into(),
                columns,
                metadata: Vec::new(),
                sheet: String::new(),
            });
            let before = s.project.clone();
            for m in methods {
                match s.smooth_column(0, y, m) {
                    Ok(c) => {
                        assert_eq!(values(&s, 0, c).len(), v.len(), "{what} {m:?}");
                        s.execute("edit.undo").unwrap();
                    }
                    Err(e) => assert!(e.starts_with("Smoothing failed"), "{what} {m:?}: {e}"),
                }
                assert_eq!(s.project, before, "{what} {m:?}");
            }
            let sheet = s.column_statistics(0, &[y]).unwrap();
            let row = values(&s, sheet, 1);
            assert_eq!(
                row[0],
                v.iter().filter(|v| v.is_finite()).count() as f64,
                "{what}"
            );
        }
    }
}
