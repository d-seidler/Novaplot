//! Graph styles through MCP (F-11): presets, project styles, the default for new graphs.

use super::*;

#[test]
fn applying_a_saved_style_finds_a_moved_plot() {
    let mut h = Headless(Session::new(Project::demo()));
    let mut line = h.0.project.graphs[0].layers[0].plots[0].clone();
    line.kind = novaplot_plot::PlotKind::Line;
    let mut scatter = line.clone();
    scatter.kind = novaplot_plot::PlotKind::Scatter;
    scatter.symbol.size = 14.0;
    h.0.project.graphs[0].layers[0].plots = vec![scatter.clone(), line.clone()];
    let (e, msg) = tool(
        &mut h,
        "apply_style",
        json!({"graph":"Graph1", "save_as":"Mixed"}),
    );
    assert!(!e, "{msg}");
    scatter.symbol.size = 2.0;
    h.0.project.graphs[0].layers[0].plots = vec![line, scatter];
    let (e, msg) = tool(
        &mut h,
        "apply_style",
        json!({"graph":"Graph1", "style":"Mixed"}),
    );
    assert!(!e, "{msg}");
    let plots = &h.0.project.graphs[0].layers[0].plots;
    assert_eq!(plots[0].kind, novaplot_plot::PlotKind::Line);
    assert_eq!(plots[1].symbol.size, 14.0);
}

#[test]
fn ai_can_apply_and_keep_styles() {
    let mut h = Headless(Session::new(Project::demo()));
    let (e, msg) = tool(
        &mut h,
        "apply_style",
        json!({ "graph": "Graph1", "style": "Journal: single column" }),
    );
    assert!(!e && msg.contains("1 graph"), "{msg}");
    let width = |h: &Headless, g: usize| {
        novaplot_core::props::ObjectPath::parse("page")
            .get(&h.0.project.graphs[g], "width")
            .unwrap()
    };
    assert_eq!(width(&h, 0), novaplot_core::props::Value::Float(89.0));
    let (e, msg) = tool(
        &mut h,
        "apply_style",
        json!({ "graph": "Graph1", "save_as": "Paper" }),
    );
    assert!(!e, "{msg}");
    assert_eq!(h.0.project.styles[0].name, "Paper");
    let (e, msg) = tool(
        &mut h,
        "apply_style",
        json!({ "style": "Nope", "all": true }),
    );
    assert!(
        e && msg.contains("Paper") && msg.contains("Presentation"),
        "{msg}"
    );
    // The default for new graphs, through the command.
    let (e, msg) = tool(&mut h, "select", json!({ "graph": "Graph1", "path": "" }));
    assert!(!e, "{msg}");
    let (e, msg) = tool(
        &mut h,
        "run_command",
        json!({ "id": "format.save_default_style" }),
    );
    assert!(!e && msg.contains("New graphs now look like"), "{msg}");
    let g = h.0.new_empty_graph();
    assert_eq!(width(&h, g), novaplot_core::props::Value::Float(89.0));
}
