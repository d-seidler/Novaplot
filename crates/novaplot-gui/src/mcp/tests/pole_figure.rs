//! Polar map (pole figure) plots made through MCP (issue #15).

use super::*;

/// A workbook "Pole" with φ (X), χ (Y) and I (Z): 11 φ scans (0–355°, 5° steps) at
/// χ = 0, 0.5, …, 5° with a Gaussian pole at χ = 1.5°, φ = 120°.
fn pole_session() -> Headless {
    let mut h = Headless(Session::new(Project::empty()));
    let (mut phi, mut chi, mut int) = (Vec::new(), Vec::new(), Vec::new());
    let unit = |c: f64, p: f64| {
        let (c, p) = (c.to_radians(), p.to_radians());
        [c.sin() * p.cos(), c.sin() * p.sin(), c.cos()]
    };
    let pole = unit(1.5, 120.0);
    for j in 0..11 {
        for i in 0..72 {
            let (c, p) = (j as f64 * 0.5, i as f64 * 5.0);
            let v = unit(c, p);
            let d = (v[0] * pole[0] + v[1] * pole[1] + v[2] * pole[2])
                .clamp(-1.0, 1.0)
                .acos()
                .to_degrees();
            phi.push(p);
            chi.push(c);
            int.push(10.0 + 500.0 * (-d * d / 0.5).exp());
        }
    }
    let (e, msg) = tool(
        &mut h,
        "create_workbook",
        json!({ "name": "Pole", "columns": [
            { "name": "phi", "role": "x", "values": phi },
            { "name": "chi", "role": "y", "values": chi },
            { "name": "I", "role": "z", "values": int },
        ] }),
    );
    assert!(!e, "{msg}");
    h
}

#[test]
fn polar_map_graph_from_phi_chi_intensity_columns() {
    let mut h = pole_session();
    let (e, msg) = tool(
        &mut h,
        "create_graph",
        json!({ "workbook": "Pole", "y": ["I"], "kind": "polar_map" }),
    );
    assert!(!e && !msg.contains("Warning"), "{msg}");
    let layer = &h.0.project.graphs[0].layers[0];
    assert_eq!(layer.coordinates, novaplot_plot::Coordinates::Polar);
    let p = &layer.plots[0];
    assert_eq!(p.kind, novaplot_plot::PlotKind::PolarMap);
    assert_eq!(
        (
            p.x_column.as_str(),
            p.y_column.as_str(),
            p.z_column.as_str()
        ),
        ("phi", "chi", "I")
    );
    let built =
        novaplot_plot::build_scene(&h.0.project.graphs[0], &h.0.project, &Default::default());
    assert!(built.warnings.is_empty(), "{:?}", built.warnings);

    // The projection is a plot property.
    let (e, msg) = tool(
        &mut h,
        "set_properties",
        json!({ "graph": 0, "changes": [
            { "path": "layer:0/plot:0/pole", "key": "projection", "value": "equal_area" } ]}),
    );
    assert!(!e, "{msg}");
    let (e, props) = tool(
        &mut h,
        "get_properties",
        json!({ "graph": 0, "path": "layer:0/plot:0/pole" }),
    );
    assert!(
        !e && (props.contains("equal_area") || props.contains("Equal-area")),
        "{props}"
    );

    // Find pole reads out the maximum and the centre (above a threshold for the background).
    let (e, msg) = tool(
        &mut h,
        "set_properties",
        json!({ "graph": 0, "changes": [
            { "path": "layer:0/plot:0/pole", "key": "threshold", "value": 5 } ]}),
    );
    assert!(!e, "{msg}");
    let (e, msg) = tool(&mut h, "run_command", json!({ "id": "plot.find_pole" }));
    assert!(!e, "{msg}");
    assert!(msg.contains("χ = 1.500°, φ = 120.00°"), "{msg}");
    let centre: f64 = msg
        .split("centre χ = ")
        .nth(1)
        .and_then(|s| s.split('°').next())
        .and_then(|s| s.parse().ok())
        .unwrap();
    assert!((centre - 1.5).abs() < 0.1, "{msg}");
    assert_eq!(h.0.project.graphs[0].shapes.len(), 1);
}

#[test]
fn polar_map_is_refused_in_a_cartesian_layer_with_plots() {
    let mut h = pole_session();
    let (e, msg) = tool(
        &mut h,
        "create_graph",
        json!({ "workbook": "Pole", "y": ["chi"] }),
    );
    assert!(!e, "{msg}");
    let (e, msg) = tool(
        &mut h,
        "add_plot",
        json!({ "graph": 0, "workbook": "Pole", "y": ["I"], "kind": "polar_map" }),
    );
    assert!(e && msg.contains("polar layer"), "{msg}");
}
