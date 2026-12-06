//! Automatic axis ranges: only points that are drawn count.

use std::collections::HashMap;
use std::sync::Arc;

use novaplot_plot::{DataSource, Graph, Plot, PlotKind, Scale, SceneOptions, build_scene};

/// In-memory columns of book "B".
#[derive(Default)]
struct Data(HashMap<String, Arc<[f64]>>);

impl Data {
    fn with(mut self, column: &str, values: &[f64]) -> Self {
        self.0.insert(column.into(), values.into());
        self
    }
}

impl DataSource for Data {
    fn values(&self, _book: &str, column: &str) -> Option<Arc<[f64]>> {
        self.0.get(column).cloned()
    }
}

/// X and Y range of a line + symbol plot of columns X and Y on the given scales.
fn ranges(data: &Data, x_scale: Scale, y_scale: Scale) -> ((f64, f64), (f64, f64)) {
    let mut g = Graph::default();
    g.layers[0].axes.bottom.scale = x_scale;
    g.layers[0].axes.left.scale = y_scale;
    g.layers[0]
        .plots
        .push(Plot::new("B", "X", "Y", 0).with_kind(PlotKind::LineSymbol));
    let b = build_scene(&g, data, &SceneOptions::default());
    let l = &b.layers[0];
    ((l.x.lo, l.x.hi), (l.y.lo, l.y.hi))
}

/// Issue #16: a row with Y but no X is not drawn and does not widen the Y range.
#[test]
fn rows_without_x_do_not_widen_the_y_range() {
    let nan = f64::NAN;
    let data = Data::default()
        .with("X", &[2.0, 4.0, 8.0, 16.0, nan, nan])
        .with("Y", &[1.84, 1.80, 1.32, 1.61, 4.21, nan]);
    let (x, y) = ranges(&data, Scale::Linear, Scale::Linear);
    assert!(y.0 > 1.0 && y.0 <= 1.32, "{y:?}");
    assert!((1.84..2.0).contains(&y.1), "{y:?}");
    assert!(x.0 <= 2.0 && x.1 >= 16.0 && x.1 < 20.0, "{x:?}");
}

/// On log axes a coordinate that is not positive counts as missing for both axes.
#[test]
fn rows_invalid_on_a_log_axis_are_skipped_on_the_other_axis() {
    // X not positive on a log X axis: Y values 50 and 40 are not drawn.
    let data = Data::default()
        .with("X", &[-1.0, 0.0, 1.0, 10.0, 100.0])
        .with("Y", &[50.0, 40.0, 1.0, 2.0, 3.0]);
    let (x, y) = ranges(&data, Scale::Log10, Scale::Linear);
    assert!(y.1 < 5.0, "{y:?}");
    assert!(x.0 > 0.0 && x.0 <= 1.0 && x.1 >= 100.0, "{x:?}");

    // Y missing or not positive on a log Y axis: X values 1000 and 500 are not drawn.
    let data = Data::default()
        .with("X", &[1000.0, 500.0, 1.0, 2.0, 3.0])
        .with("Y", &[f64::NAN, -5.0, 1.0, 10.0, 100.0]);
    let (x, y) = ranges(&data, Scale::Linear, Scale::Log10);
    assert!(x.1 < 10.0, "{x:?}");
    assert!(y.0 > 0.0 && y.1 >= 100.0, "{y:?}");
}
