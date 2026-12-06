use novaplot_data::{Column, ColumnMeta, ColumnRole};
use novaplot_session::{
    DerivativeMethod, IntegrationMethod, InterpolationMethod, NormalizeMethod, Project, Session,
    Workbook,
};

fn col(name: &str, role: ColumnRole, units: &str, v: Vec<f64>) -> Column {
    Column::from_f64(v).with_meta(ColumnMeta {
        short_name: name.into(),
        long_name: format!("Long {name}"),
        units: units.into(),
        role,
        ..ColumnMeta::default()
    })
}

/// Book1: A = x (s), B = x² (mV), C = 2x + 1.
fn session() -> Session {
    let mut s = Session::new(Project::empty());
    let x = vec![0.0, 1.0, 2.0, 3.0, 4.0];
    s.add_workbook(Workbook {
        view: Default::default(),
        doc: Default::default(),
        name: "Book1".into(),
        columns: vec![
            col("A", ColumnRole::X, "s", x.clone()),
            col("B", ColumnRole::Y, "mV", x.iter().map(|v| v * v).collect()),
            col(
                "C",
                ColumnRole::Y,
                "",
                x.iter().map(|v| 2.0 * v + 1.0).collect(),
            ),
        ],
        metadata: Vec::new(),
        sheet: String::new(),
    });
    s
}

fn values(s: &Session, book: usize, col: usize) -> Vec<f64> {
    s.project.workbooks[book].columns[col].to_f64_vec()
}

fn close(got: &[f64], want: &[f64]) {
    assert_eq!(got.len(), want.len(), "{got:?} vs {want:?}");
    for (g, w) in got.iter().zip(want) {
        assert!(
            (g.is_nan() && w.is_nan()) || (g - w).abs() < 1e-12,
            "{got:?} vs {want:?}"
        );
    }
}

#[test]
fn derivative_is_inserted_after_the_source() {
    let mut s = session();
    let at = s
        .differentiate_column(0, 1, DerivativeMethod::CentralDifference, 1)
        .unwrap();
    assert_eq!(at, 2);
    let c = &s.project.workbooks[0].columns[2];
    assert_eq!(c.meta.long_name, "Long B derivative");
    assert_eq!(c.meta.units, "mV/s");
    assert_eq!(c.meta.short_name, "D");
    assert!(c.meta.comments.contains("central"), "{}", c.meta.comments);
    // numpy.gradient(x², x) on 0…4 → [1, 2, 4, 6, 7]
    close(&values(&s, 0, 2), &[1.0, 2.0, 4.0, 6.0, 7.0]);

    let at = s
        .differentiate_column(0, 1, DerivativeMethod::CentralDifference, 2)
        .unwrap();
    assert_eq!(s.project.workbooks[0].columns[at].meta.units, "mV/s²");
    close(&values(&s, 0, at), &[2.0; 5]);

    s.execute("edit.undo").unwrap();
    s.execute("edit.undo").unwrap();
    assert_eq!(s.project.workbooks[0].columns.len(), 3);
}

#[test]
fn derivative_skips_masked_cells_and_reports_errors() {
    let mut s = session();
    s.mask_cells(0, &[(1, 2..3)], true).unwrap();
    s.differentiate_column(0, 1, DerivativeMethod::CentralDifference, 1)
        .unwrap();
    // Points (0,0), (1,1), (3,9), (4,16): numpy.gradient → [1, 2, 6, 7] at those rows.
    close(&values(&s, 0, 2), &[1.0, 2.0, f64::NAN, 6.0, 7.0]);
    let err = s
        .differentiate_column(
            0,
            3,
            DerivativeMethod::SavitzkyGolay {
                window: 7,
                order: 2,
            },
            1,
        )
        .unwrap_err();
    assert!(err.contains("7 data points"), "{err}");
    assert_eq!(s.project.workbooks[0].columns.len(), 4);
}

#[test]
fn integral_reports_totals() {
    let mut s = session();
    let out = s
        .integrate_column(0, 1, IntegrationMethod::Simpson)
        .unwrap();
    assert_eq!(out.column, 2);
    // ∫₀⁴ x² dx = 64/3, exact with Simpson.
    assert!((out.integral.area - 64.0 / 3.0).abs() < 1e-12);
    assert_eq!(out.integral.peak_x, 4.0);
    assert!(out.message.contains("21.33"), "{}", out.message);
    let c = &s.project.workbooks[0].columns[2];
    assert_eq!(c.meta.long_name, "Long B integral");
    assert_eq!(c.meta.units, "mV·s");
    let want: Vec<f64> = (0..5).map(|i| (i as f64).powi(3) / 3.0).collect();
    close(&values(&s, 0, 2), &want);
    s.execute("edit.undo").unwrap();
    assert_eq!(s.project.workbooks[0].columns.len(), 3);
}

#[test]
fn normalization() {
    let mut s = session();
    let at = s.normalize_column(0, 1, NormalizeMethod::Range).unwrap();
    close(
        &values(&s, 0, at),
        &[0.0, 1.0 / 16.0, 0.25, 9.0 / 16.0, 1.0],
    );
    let c = &s.project.workbooks[0].columns[at];
    assert_eq!(c.meta.long_name, "Long B normalized");
    assert!(c.meta.comments.contains("[0, 1]"));
    // Area over A (trapezoid) of 2x + 1 on 0…4 is 20.
    let at = s.normalize_column(0, 3, NormalizeMethod::Area).unwrap();
    close(&values(&s, 0, at), &[0.05, 0.15, 0.25, 0.35, 0.45]);
    assert!(
        s.normalize_column(0, 1, NormalizeMethod::Divide(0.0))
            .is_err()
    );
}

#[test]
fn interpolation_onto_another_sheet() {
    let mut s = session();
    let target = s.add_workbook(Workbook {
        view: Default::default(),
        doc: Default::default(),
        name: "Book2".into(),
        columns: vec![
            col("A", ColumnRole::X, "s", vec![0.5, 2.5, 5.0]),
            col("B", ColumnRole::Y, "", vec![1.0, 2.0, 3.0]),
        ],
        metadata: Vec::new(),
        sheet: String::new(),
    });
    let cols = s
        .interpolate_columns(target, 0, &[1, 2], InterpolationMethod::Linear, false)
        .unwrap();
    assert_eq!(cols, vec![2, 3]);
    let wb = &s.project.workbooks[target];
    assert_eq!(wb.columns[2].meta.short_name, "C");
    assert_eq!(wb.columns[3].meta.short_name, "D");
    assert_eq!(wb.columns[2].meta.long_name, "Long B");
    assert_eq!(wb.columns[2].meta.units, "mV");
    assert!(
        wb.columns[2].meta.comments.contains("Book1!col(B)"),
        "{}",
        wb.columns[2].meta.comments
    );
    close(&values(&s, target, 2), &[0.5, 6.5, f64::NAN]);
    close(&values(&s, target, 3), &[2.0, 6.0, f64::NAN]);

    s.execute("edit.undo").unwrap();
    assert_eq!(s.project.workbooks[target].columns.len(), 2);
    let cols = s
        .interpolate_columns(target, 0, &[2], InterpolationMethod::CubicSpline, true)
        .unwrap();
    // A straight line stays one under the natural spline, also extrapolated.
    close(&values(&s, target, cols[0]), &[2.0, 6.0, 11.0]);
    assert!(
        s.interpolate_columns(target, 0, &[], InterpolationMethod::Linear, false)
            .is_err()
    );
}

#[test]
fn column_math_on_degenerate_columns() {
    let n = f64::NAN;
    let sets: Vec<(&str, Vec<f64>, Vec<f64>)> = vec![
        ("empty", vec![], vec![]),
        ("one", vec![1.0], vec![2.0]),
        ("two", vec![1.0, 2.0], vec![2.0, 5.0]),
        (
            "all-equal x",
            vec![3.0; 6],
            vec![1.0, 2.0, 3.0, 4.0, 5.0, 6.0],
        ),
        (
            "duplicate x",
            vec![0.0, 1.0, 1.0, 2.0, 3.0],
            vec![0.0, 1.0, 2.0, 3.0, 4.0],
        ),
        (
            "descending",
            vec![5.0, 4.0, 3.0, 2.0, 1.0],
            vec![1.0, 4.0, 9.0, 16.0, 25.0],
        ),
        (
            "unsorted",
            vec![2.0, 0.0, 4.0, 1.0, 3.0],
            vec![4.0, 0.0, 16.0, 1.0, 9.0],
        ),
        ("all missing", vec![n; 4], vec![n; 4]),
        (
            "missing x",
            vec![0.0, n, 2.0, n, 4.0],
            vec![0.0, 1.0, 4.0, 9.0, 16.0],
        ),
        ("constant", vec![0.0, 1.0, 2.0, 3.0], vec![7.0; 4]),
        ("zero", vec![0.0, 1.0, 2.0, 3.0], vec![0.0; 4]),
        (
            "infinite",
            vec![0.0, 1.0, f64::INFINITY, 3.0],
            vec![1.0, f64::INFINITY, 2.0, 3.0],
        ),
    ];
    let derivatives = [
        (DerivativeMethod::CentralDifference, 1),
        (DerivativeMethod::CentralDifference, 2),
        (
            DerivativeMethod::SavitzkyGolay {
                window: 5,
                order: 2,
            },
            1,
        ),
        (
            DerivativeMethod::SavitzkyGolay {
                window: 3,
                order: 2,
            },
            2,
        ),
        (
            DerivativeMethod::SavitzkyGolay {
                window: 0,
                order: 9,
            },
            2,
        ),
    ];
    let norms = [
        NormalizeMethod::Max,
        NormalizeMethod::Range,
        NormalizeMethod::Area,
        NormalizeMethod::ZScore,
        NormalizeMethod::Divide(0.0),
        NormalizeMethod::Divide(f64::NAN),
    ];
    let interps = [
        InterpolationMethod::Linear,
        InterpolationMethod::CubicSpline,
        InterpolationMethod::Nearest,
    ];
    for (what, x, y) in sets {
        let mut s = Session::new(Project::empty());
        let len = y.len();
        s.add_workbook(Workbook {
            view: Default::default(),
            doc: Default::default(),
            name: "Book1".into(),
            columns: vec![
                col("A", ColumnRole::X, "s", x.clone()),
                col("B", ColumnRole::Y, "mV", y),
            ],
            metadata: Vec::new(),
            sheet: String::new(),
        });
        s.add_workbook(Workbook {
            view: Default::default(),
            doc: Default::default(),
            name: "Grid".into(),
            columns: vec![col(
                "A",
                ColumnRole::X,
                "s",
                vec![-1.0, 0.5, 1.5, 2.5, n, 9.0],
            )],
            metadata: Vec::new(),
            sheet: String::new(),
        });
        let before = s.project.clone();
        let check = |s: &mut Session, r: Result<usize, String>, op: String| {
            match r {
                Ok(c) => {
                    assert_eq!(values(s, 0, c).len(), len, "{what} {op}");
                    s.execute("edit.undo").unwrap();
                }
                Err(e) => assert!(e.contains("failed"), "{what} {op}: {e}"),
            }
            assert_eq!(s.project, before, "{what} {op}");
        };
        for (m, order) in derivatives {
            let r = s.differentiate_column(0, 1, m, order);
            check(&mut s, r, format!("{m:?} {order}"));
        }
        for m in [IntegrationMethod::Trapezoid, IntegrationMethod::Simpson] {
            let r = s.integrate_column(0, 1, m).map(|o| o.column);
            check(&mut s, r, format!("{m:?}"));
        }
        for m in norms {
            let r = s.normalize_column(0, 1, m);
            check(&mut s, r, format!("{m:?}"));
        }
        for m in interps {
            for extrapolate in [false, true] {
                match s.interpolate_columns(1, 0, &[1], m, extrapolate) {
                    Ok(c) => {
                        assert_eq!(values(&s, 1, c[0]).len(), 6, "{what} {m:?}");
                        s.execute("edit.undo").unwrap();
                    }
                    Err(e) => assert!(e.contains("failed"), "{what} {m:?}: {e}"),
                }
                assert_eq!(s.project, before, "{what} {m:?}");
            }
        }
    }
}
