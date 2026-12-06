//! Graph styles through MCP (QOL-20): list the styles, delete one, scale fonts and lines.

use super::*;

#[test]
fn ai_lists_deletes_and_scales_styles() {
    let mut h = Headless(Session::new(Project::demo()));
    tool(
        &mut h,
        "apply_style",
        json!({ "graph": "Graph1", "save_as": "Paper" }),
    );
    let (e, msg) = tool(&mut h, "list_styles", json!({}));
    assert!(!e, "{msg}");
    let v: Json = serde_json::from_str(&msg).unwrap();
    assert_eq!(
        v["styles"][0],
        json!({ "name": "Paper", "source": "project" })
    );
    assert!(
        v["styles"]
            .as_array()
            .unwrap()
            .contains(&json!({ "name": "Presentation", "source": "preset" }))
    );
    let (e, msg) = tool(&mut h, "apply_style", json!({ "delete": "Paper" }));
    assert!(!e && h.0.project.styles.is_empty(), "{msg}");

    let font = novaplot_core::props::ObjectPath::parse("layer:0/axes/bottom/title/font");
    h.0.set_property(
        0,
        &font,
        "size",
        novaplot_core::props::Value::Float(10.0),
        None,
    )
    .unwrap();
    let (e, msg) = tool(
        &mut h,
        "apply_style",
        json!({ "graph": "Graph1", "scale_fonts": 120, "scale_lines": 150 }),
    );
    assert!(
        !e && msg.contains("fonts") && msg.contains("line widths"),
        "{msg}"
    );
    assert_eq!(
        font.get(&h.0.project.graphs[0], "size").unwrap(),
        novaplot_core::props::Value::Float(12.0)
    );
    let (e, msg) = tool(
        &mut h,
        "apply_style",
        json!({ "graph": "Graph1", "scale_fonts": 0 }),
    );
    assert!(e, "{msg}");
}

#[test]
fn ai_can_include_bar_outlines_and_symbols_when_scaling_lines() {
    use novaplot_plot::PlotKind;

    let mut h = Headless(Session::new(Project::demo()));
    let plots = &mut h.0.project.graphs[0].layers[0].plots;
    plots[0].kind = PlotKind::Column;
    plots[0].line.width = 1.5;
    plots[1].kind = PlotKind::Scatter;
    plots[1].symbol.size = 6.0;
    let before = plots.clone();
    let (e, msg) = tool(
        &mut h,
        "apply_style",
        json!({ "graph": "Graph1", "scale_lines": 200, "include_sizes": true }),
    );
    assert!(!e, "{msg}");
    let plots = &h.0.project.graphs[0].layers[0].plots;
    assert_eq!(plots[0].line.width, 3.0);
    assert_eq!(plots[1].symbol.size, 12.0);
    h.0.execute("edit.undo").unwrap();
    assert_eq!(h.0.project.graphs[0].layers[0].plots, before);
}
