//! Where a kept fit puts its results ([`FitDestination`]): sheets in the data's book (the
//! default), a new book, or also columns of fitted values and residuals at the end of the
//! data sheet. Checked on a straight line y = 2x + 1 with a known disturbance, so the fitted
//! values and residuals have exact references.

use novaplot_data::{Column, ColumnMeta, ColumnRole};
use novaplot_plot::{Graph, Plot};

use crate::operations::{FitDestination, FitOptions, read_options};
use crate::{FitRequest, Project, Session, empty_workbook};

/// Workbook `Data` (A = X, B = 2x + 1 with row 3 raised by 1) plotted as B against A.
fn session() -> Session {
    let x: Vec<f64> = (0..8).map(f64::from).collect();
    let mut y: Vec<f64> = x.iter().map(|x| 2.0 * x + 1.0).collect();
    y[3] += 1.0;
    let col = |short: &str, role, v| {
        Column::from_f64(v).with_meta(ColumnMeta {
            role,
            long_name: if short == "B" {
                "Signal".into()
            } else {
                String::new()
            },
            units: "mV".into(),
            ..ColumnMeta::named(short)
        })
    };
    let mut s = Session::new(Project::empty());
    let mut wb = empty_workbook("Data");
    wb.columns = vec![col("A", ColumnRole::X, x), col("B", ColumnRole::Y, y)];
    s.add_workbook(wb);
    let mut g = Graph::default();
    g.layers[0].plots.push(Plot::new("Data", "A", "B", 0));
    s.add_graph(g);
    s
}

/// Opens the workbench on the line, tries `Line` and keeps it with `destination`.
fn keep(s: &mut Session, destination: FitDestination) -> crate::FitOutcome {
    s.workbench_open(0, 0, 0, "Line").unwrap();
    s.workbench_set_destination(destination).unwrap();
    let row = s
        .workbench_try(FitRequest {
            function: "Line".into(),
            ..FitRequest::default()
        })
        .unwrap();
    s.workbench_keep(row).unwrap()
}

/// Intercept and slope of the least-squares line through the test data, in closed form
/// (ordinary least squares: slope = Sxy/Sxx).
fn reference_line() -> (f64, f64) {
    let x: Vec<f64> = (0..8).map(f64::from).collect();
    let mut y: Vec<f64> = x.iter().map(|x| 2.0 * x + 1.0).collect();
    y[3] += 1.0;
    let n = x.len() as f64;
    let (mx, my) = (x.iter().sum::<f64>() / n, y.iter().sum::<f64>() / n);
    let sxy: f64 = x.iter().zip(&y).map(|(a, b)| (a - mx) * (b - my)).sum();
    let sxx: f64 = x.iter().map(|a| (a - mx).powi(2)).sum();
    let slope = sxy / sxx;
    (my - slope * mx, slope)
}

#[test]
fn by_default_the_sheets_go_into_the_data_book() {
    let mut s = session();
    let out = keep(&mut s, FitDestination::Book);
    let data = &s.project.workbooks[0];
    assert_eq!(data.columns.len(), 2, "the data sheet is unchanged");
    for i in [out.report_sheet, out.curve_sheet] {
        assert_eq!(s.project.workbooks[i].book_name(), "Data");
    }
    let places = s.fit_record_places(out.record.unwrap()).unwrap();
    assert!(places.ends_with("in Data"), "{places}");
}

#[test]
fn a_new_book_holds_the_report_and_the_curve() {
    let mut s = session();
    let books = s.project.workbooks.len();
    let out = keep(&mut s, FitDestination::NewBook);
    assert_eq!(s.project.workbooks.len(), books + 2);
    let report = &s.project.workbooks[out.report_sheet];
    let curve = &s.project.workbooks[out.curve_sheet];
    assert_eq!(report.book_name(), "Fit1");
    assert!(report.is_first_sheet(), "the report opens the new book");
    assert_eq!(curve.book_name(), "Fit1");
    assert_ne!(report.sheet_name(), curve.sheet_name());
    assert_eq!(s.project.workbooks[0].columns.len(), 2);
    // The fitted curve is drawn from the new book.
    let plots = &s.project.graphs[0].layers[0].plots;
    assert_eq!(plots.last().unwrap().source, curve.name);
    // A second fit makes another book.
    let out = keep(&mut s, FitDestination::NewBook);
    assert_eq!(s.project.workbooks[out.report_sheet].book_name(), "Fit2");
}

#[test]
fn columns_in_the_data_sheet_hold_fit_and_residual_per_row() {
    let mut s = session();
    let out = keep(&mut s, FitDestination::DataSheet);
    let data = &s.project.workbooks[0];
    let names: Vec<&str> = data.columns.iter().map(|c| c.meta.display_name()).collect();
    assert_eq!(
        names,
        ["A", "Signal", "Fit of Signal", "Residual of Signal"]
    );
    assert_eq!(data.columns[2].meta.units, "mV");
    let (b, m) = reference_line();
    let x = data.columns[0].to_f64_vec();
    let y = data.columns[1].to_f64_vec();
    let fit = data.columns[2].to_f64_vec();
    let res = data.columns[3].to_f64_vec();
    for i in 0..x.len() {
        let f = b + m * x[i];
        assert!((fit[i] - f).abs() < 1e-9, "row {i}: {} vs {f}", fit[i]);
        assert!((res[i] - (y[i] - f)).abs() < 1e-9, "row {i}");
    }
    // The report and the curve sheet go into the data's book.
    assert_eq!(s.project.workbooks[out.report_sheet].book_name(), "Data");
    let record = out.record.unwrap();
    let o: FitOptions = read_options(&s.project.operations[record].options).unwrap();
    assert_eq!(o.destination, FitDestination::DataSheet);
    let places = s.fit_record_places(record).unwrap();
    assert!(
        places.contains("columns Fit of Signal, Residual of Signal at the end of Data"),
        "{places}"
    );
}

#[test]
fn the_columns_follow_a_rerun_and_go_with_undo() {
    let mut s = session();
    let out = keep(&mut s, FitDestination::DataSheet);
    let record = out.record.unwrap();
    // Remove the disturbance: the line fits exactly, the residuals vanish.
    let y: Vec<f64> = (0..8).map(|x| 2.0 * f64::from(x) + 1.0).collect();
    s.project.workbooks[0].columns[1] =
        Column::from_f64(y).with_meta(s.project.workbooks[0].columns[1].meta.clone());
    s.rerun(record).unwrap();
    let data = &s.project.workbooks[0];
    assert_eq!(data.columns.len(), 4, "updated in place");
    assert!(data.columns[3].to_f64_vec().iter().all(|r| r.abs() < 1e-9));
    s.history.undo(&mut s.project);
    s.history.undo(&mut s.project);
    assert_eq!(s.project.workbooks[0].columns.len(), 2, "undo removes them");
}

#[test]
fn a_workbench_on_a_kept_fit_keeps_its_destination() {
    let mut s = session();
    let out = keep(&mut s, FitDestination::NewBook);
    s.workbench_open_record(out.record.unwrap()).unwrap();
    let w = s.fit_workbench.as_ref().unwrap();
    assert_eq!(w.destination, FitDestination::NewBook);
    assert!(s.workbench_set_destination(FitDestination::Book).is_err());
    assert!(s.workbench_set_destination(FitDestination::NewBook).is_ok());
}
