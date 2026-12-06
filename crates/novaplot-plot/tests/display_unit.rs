//! Smart labels (QOL-25): generated axis titles and display units of an axis.

use std::sync::Arc;

use novaplot_plot::{
    AxisSide, DataSource, Graph, Plot, SceneOptions, build_scene, generated_axis_title,
};

/// Book `B`: `T` = time in s (0 … 600), `U` = voltage in V (0 … 0.05).
struct Data;

impl DataSource for Data {
    fn values(&self, _: &str, column: &str) -> Option<Arc<[f64]>> {
        let t = (0..=60).map(|i| f64::from(i) * 10.0);
        match column {
            "T" => Some(t.collect()),
            "U" => Some(t.map(|t| t / 12_000.0).collect()),
            _ => None,
        }
    }

    fn label(&self, _: &str, column: &str) -> Option<(String, String)> {
        match column {
            "T" => Some(("Time".into(), "s".into())),
            "U" => Some(("Voltage".into(), "V".into())),
            _ => None,
        }
    }
}

fn graph() -> Graph {
    let mut g = Graph::default();
    g.layers[0].plots.push(Plot::new("B", "T", "U", 0));
    g
}

#[test]
fn titles_are_generated_from_long_name_and_units() {
    let g = graph();
    let l = &g.layers[0];
    assert_eq!(generated_axis_title(&Data, l, AxisSide::Bottom), "Time (s)");
    assert_eq!(
        generated_axis_title(&Data, l, AxisSide::Left),
        "Voltage (V)"
    );
    // A title equal to the generated one follows the columns, another one stays.
    let mut t = l.axes.bottom.title.clone();
    t.text = "Time (s)".into();
    assert!(t.follows_columns("Time (s)"));
    t.text = "Duration".into();
    assert!(!t.follows_columns("Time (s)"));
    t.by_hand = Some(false);
    assert!(t.follows_columns("Time (s)"));
}

/// Reference: 0 … 600 s shown in min puts the major ticks on whole minutes (data step a
/// multiple of 60 s); in ms or h the ticks are round in that unit. The data stay in s.
#[test]
fn display_unit_puts_ticks_on_round_values_of_that_unit() {
    let mut g = graph();
    let step = |g: &Graph| build_scene(g, &Data, &SceneOptions::default()).layers[0].x_step;
    let plain = step(&g);
    assert!(
        plain.rem_euclid(60.0) != 0.0,
        "in s the step is not whole minutes: {plain}"
    );

    g.layers[0].axes.bottom.display_unit = "min".into();
    let minutes = step(&g);
    assert!(
        minutes > 0.0 && minutes.rem_euclid(60.0) == 0.0,
        "{minutes}"
    );

    g.layers[0].axes.bottom.display_unit = "ms".into();
    assert_eq!(step(&g), plain, "a metric prefix keeps the tick positions");

    // A unit of another quantity is ignored.
    g.layers[0].axes.bottom.display_unit = "mV".into();
    assert_eq!(step(&g), plain);

    // Every part still resolves in the graph.
    g.layers[0].axes.left.display_unit = "mV".into();
    g.layers[0].axes.bottom.display_unit = "h".into();
    let built = build_scene(&g, &Data, &SceneOptions::default());
    for path in &built.ids {
        assert!(path.resolve(&g).is_some(), "{path:?} does not resolve");
    }
}
