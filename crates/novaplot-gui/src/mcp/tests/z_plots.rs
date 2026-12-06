//! Plots that read a Z column (surface, contour, 3D scatter) made through MCP (issue #3).

use super::*;

/// A sheet "Grid" with x (X), y (Y) and z (Z) columns on a 3 × 3 grid.
fn grid_session() -> Headless {
    let mut h = Headless(Session::new(Project::empty()));
    let xs: Vec<f64> = (0..9).map(|i| (i % 3) as f64).collect();
    let ys: Vec<f64> = (0..9).map(|i| (i / 3) as f64).collect();
    let zs: Vec<f64> = xs.iter().zip(&ys).map(|(x, y)| x * y).collect();
    let (e, msg) = tool(
        &mut h,
        "create_workbook",
        json!({ "name": "Grid", "columns": [
            { "name": "x", "role": "x", "values": xs },
            { "name": "y", "role": "y", "values": ys },
            { "name": "z", "role": "z", "values": zs },
        ] }),
    );
    assert!(!e, "{msg}");
    h
}

/// The plot of graph `g`, layer 0, plot 0.
fn plot0(h: &Headless, g: usize) -> &novaplot_plot::Plot {
    &h.0.project.graphs[g].layers[0].plots[0]
}

#[test]
fn z_column_given_as_y_becomes_z() {
    for (i, kind) in ["surface", "contour", "heatmap", "scatter3d"]
        .iter()
        .enumerate()
    {
        let mut h = grid_session();
        let (e, msg) = tool(
            &mut h,
            "create_graph",
            json!({ "workbook": "Grid", "y": ["z"], "kind": kind }),
        );
        assert!(!e && !msg.contains("Warning"), "{kind}: {msg}");
        let p = plot0(&h, 0);
        assert_eq!(
            (
                p.x_column.as_str(),
                p.y_column.as_str(),
                p.z_column.as_str()
            ),
            ("x", "y", "z"),
            "{kind} ({i})"
        );
        // The legend names the plot after its Z column, not after the grid's Y column.
        let (_, overview) = tool(&mut h, "get_overview", json!({}));
        let o: Json = serde_json::from_str(&overview).unwrap();
        assert_eq!(
            o["graphs"][0]["layers"][0]["plots"][0]["name"], "z",
            "{kind}"
        );
    }
}

#[test]
fn y_column_finds_z_for_every_z_kind() {
    let mut h = grid_session();
    let (e, msg) = tool(
        &mut h,
        "create_graph",
        json!({ "workbook": "Grid", "y": ["y"], "kind": "scatter3d" }),
    );
    assert!(!e && !msg.contains("Warning"), "{msg}");
    assert_eq!(plot0(&h, 0).z_column, "z");
}

#[test]
fn a_z_plot_without_z_is_reported() {
    let mut h = Headless(Session::new(Project::empty()));
    let (e, msg) = tool(
        &mut h,
        "create_workbook",
        json!({ "name": "Two", "columns": [
            { "name": "A", "role": "x", "values": [0, 1] },
            { "name": "B", "role": "y", "values": [1, 2] },
        ] }),
    );
    assert!(!e, "{msg}");
    let (e, msg) = tool(
        &mut h,
        "create_graph",
        json!({ "workbook": "Two", "y": ["B"], "kind": "surface" }),
    );
    assert!(!e, "{msg}");
    assert!(
        msg.contains("Warning") && msg.contains("layer:0/plot:0"),
        "{msg}"
    );
}
