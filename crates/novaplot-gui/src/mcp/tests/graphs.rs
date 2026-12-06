//! Building and editing graphs through MCP.

use super::*;

#[test]
fn page_position_lists_overlapping_layers_without_selecting() {
    let mut project = Project::demo();
    let graph = &mut project.graphs[0];
    graph.layers.truncate(1);
    graph.layers[0].plots.truncate(1);
    graph.layers.push(graph.layers[0].clone());
    let graph = &project.graphs[0];
    let scene = novaplot_plot::build_scene(graph, &project, &Default::default());
    let row = crate::cursor::curves(graph, &project).remove(0);
    let at = scene.layers[0].to_page(row.x[8], row.y[8]);
    let mut h = Headless(Session::new(project));
    let before = h.0.selection.clone();
    let (err, body) = tool(
        &mut h,
        "get_object_tree",
        json!({"graph":0,"page_position":[at.x,at.y]}),
    );
    assert!(!err, "{body}");
    let plots: Vec<Json> = serde_json::from_str(&body).unwrap();
    assert_eq!(plots.len(), 2);
    assert_eq!(plots[0]["path"], "layer:1/plot:0");
    assert_eq!(plots[1]["path"], "layer:0/plot:0");
    assert_eq!(h.0.selection, before);
}

#[test]
fn ai_can_build_and_style_a_graph() {
    let mut h = Headless(Session::new(Project::empty()));
    let (e, msg) = tool(
        &mut h,
        "create_workbook",
        json!({ "name": "Data", "columns": [
            { "name": "A", "long_name": "Time", "units": "s", "values": [0, 1, 2, 3] },
            { "name": "B", "long_name": "Signal", "units": "V", "values": [1, 4, null, 16] },
        ]}),
    );
    assert!(!e, "{msg}");
    let (e, msg) = tool(
        &mut h,
        "create_graph",
        json!({ "workbook": "Data", "x": "A", "y": ["B"], "kind": "scatter" }),
    );
    assert!(!e, "{msg}");
    let (e, tree) = tool(&mut h, "get_object_tree", json!({ "graph": 0 }));
    assert!(!e && tree.contains("layer:0/axes/bottom/labels/font"));
    let nodes: Json = serde_json::from_str(&tree).unwrap();
    let relevant = |path: &str| {
        nodes
            .as_array()
            .unwrap()
            .iter()
            .find(|n| n["path"] == path)
            .unwrap()["relevant"]
            .as_bool()
            .unwrap()
    };
    assert!(relevant("layer:0/plot:0/symbol"));
    assert!(!relevant("layer:0/plot:0/pie") && !relevant("layer:0/polar"));
    let (e, msg) = tool(
        &mut h,
        "set_properties",
        json!({ "graph": 0, "changes": [
            { "path": "layer:0/axes/left", "key": "scale", "value": "Log₁₀" },
            { "path": "layer:0/axes/left", "key": "min", "value": "auto" },
            { "path": "layer:0/plot:0/symbol", "key": "fill", "value": "#ff0000" },
            { "path": "layer:0/plot:0/symbol", "key": "size", "value": 8 },
        ]}),
    );
    assert!(!e, "{msg}");
    let g = &h.0.project.graphs[0];
    assert_eq!(g.layers[0].axes.left.scale, novaplot_plot::Scale::Log10);
    assert_eq!(g.layers[0].plots[0].symbol.size, 8.0);
    let (e, props) = tool(
        &mut h,
        "get_properties",
        json!({ "graph": 0, "path": "layer:0/plot:0/symbol" }),
    );
    assert!(!e && props.contains("#ff0000"));
    let (e, msg) = tool(
        &mut h,
        "set_properties",
        json!({ "graph": 0, "changes": [
            { "path": "layer:0/plot:0/symbol", "key": "size", "value": 999 } ]}),
    );
    assert!(e && msg.contains("outside"), "{msg}");
    let (e, _) = tool(&mut h, "run_command", json!({ "id": "edit.undo" }));
    assert!(!e);
    assert_eq!(
        h.0.project.graphs[0].layers[0].axes.left.scale,
        novaplot_plot::Scale::Linear
    );
    let (e, data) = tool(&mut h, "get_workbook_data", json!({ "workbook": 0 }));
    assert!(!e && data.contains("null"));
    let (e, msg) = tool(&mut h, "run_command", json!({ "id": "view.palette" }));
    assert!(e && msg.contains("window"));
    let (e, msg) = tool(&mut h, "run_command", json!({ "id": "no.such.command" }));
    assert!(e && msg.contains("no.such.command"), "{msg}");
}

#[test]
fn every_property_settable_via_json() {
    let mut h = Headless(Session::new(Project::demo()));
    let g = h.0.project.graphs[0].clone();
    let mut changes = Vec::new();
    walk(&g, &mut |path, obj, _| {
        for p in obj.props() {
            let v = value_to_json(&obj.get(p.key).unwrap());
            changes.push(json!({ "path": path.to_string(), "key": p.key, "value": v }));
        }
    });
    let (e, msg) = tool(
        &mut h,
        "set_properties",
        json!({ "graph": 0, "changes": changes }),
    );
    assert!(!e, "{msg}");
    // Every value read back as JSON sets the property to what it was.
    assert_eq!(h.0.project.graphs[0], g, "a property did not round-trip");
}

#[test]
fn ai_can_annotate_graphs() {
    let mut h = Headless(Session::new(Project::demo()));
    let (e, msg) = tool(
        &mut h,
        "annotate_point",
        json!({ "graph": 0, "plot": 0, "row": 60 }),
    );
    assert!(!e && msg.contains("shape:0"), "{msg}");
    let (e, msg) = tool(
        &mut h,
        "add_dimension",
        json!({ "graph": 0, "x1": 1, "y1": 10, "x2": 4, "y2": -20 }),
    );
    assert!(!e && msg.contains("shape:1"), "{msg}");
    let (e, msg) = tool(
        &mut h,
        "add_annotation",
        json!({ "graph": 0, "kind": "arrow",
                    "start": { "x": 10, "y": 90, "coords": "page" },
                    "end": { "x": 3, "y": 40 },
                    "text": "onset",
                    "properties": [
                        { "path": "line", "key": "color", "value": "#d55e00" },
                        { "key": "heads", "value": "both" },
                        { "path": "text/font", "key": "size", "value": 12 } ] }),
    );
    assert!(!e && msg.contains("shape:2"), "{msg}");
    let a = &h.0.project.graphs[0].shapes[2];
    assert_eq!(a.start.coords, Coords::Page);
    assert_eq!(a.end.coords, Coords::Data);
    assert_eq!(a.heads, novaplot_plot::ArrowHeads::Both);
    assert_eq!(a.label.font.size, 12.0);
    assert_eq!(a.line.color, novaplot_core::Color::rgb(0xd5, 0x5e, 0x00));
    let (e, msg) = tool(&mut h, "get_overview", json!({}));
    assert!(
        !e && msg.contains("\"shape:2\"") && msg.contains("dimension"),
        "{msg}"
    );
    // Errors: unknown kind, bad property, missing layer; nothing is added.
    for args in [
        json!({ "graph": 0, "kind": "star", "start": { "x": 0, "y": 0 }, "end": { "x": 1, "y": 1 } }),
        json!({ "graph": 0, "kind": "line", "start": { "x": 0, "y": 0 }, "end": { "x": 1, "y": 1 },
                    "properties": [{ "key": "nope", "value": 1 }] }),
        json!({ "graph": 0, "kind": "line", "start": { "x": 0, "y": 0, "layer": 7 }, "end": { "x": 1, "y": 1 } }),
    ] {
        let (e, _) = tool(&mut h, "add_annotation", args);
        assert!(e);
    }
    assert_eq!(h.0.project.graphs[0].shapes.len(), 3);
    // Generic delete via selection.
    let (e, _) = tool(&mut h, "select", json!({ "graph": 0, "path": "shape:0" }));
    assert!(!e);
    let (e, msg) = tool(&mut h, "run_command", json!({ "id": "edit.delete" }));
    assert!(!e, "{msg}");
    assert_eq!(h.0.project.graphs[0].shapes.len(), 2);
}

/// move_annotation and replace_annotation change existing shapes as undoable steps and
/// refuse bad arguments without changing anything.
#[test]
fn ai_can_move_and_edit_annotations() {
    let mut h = Headless(Session::new(Project::demo()));
    let (e, msg) = tool(
        &mut h,
        "add_annotation",
        json!({ "graph": 0, "kind": "line",
                    "start": { "x": 10, "y": 20, "coords": "page" },
                    "end": { "x": 30, "y": 40, "coords": "page" } }),
    );
    assert!(!e, "{msg}");
    let before = h.0.project.graphs[0].shapes[0].clone();

    let (e, msg) = tool(
        &mut h,
        "move_annotation",
        json!({ "graph": 0, "shape": "shape:0", "part": "end", "dx": 10, "dy": 0 }),
    );
    assert!(!e, "{msg}");
    let a = &h.0.project.graphs[0].shapes[0];
    assert_eq!(a.start, before.start);
    assert!(a.end.x > before.end.x && a.end.y == before.end.y);
    let (e, msg) = tool(
        &mut h,
        "move_annotation",
        json!({ "graph": 0, "shape": 0, "dx": -5, "dy": 5 }),
    );
    assert!(!e, "{msg}");
    assert!(h.0.project.graphs[0].shapes[0].start.x < before.start.x);
    h.0.execute("edit.undo").unwrap();
    h.0.execute("edit.undo").unwrap();
    assert_eq!(h.0.project.graphs[0].shapes[0], before);

    let (e, msg) = tool(
        &mut h,
        "replace_annotation",
        json!({ "graph": 0, "shape": 0, "kind": "arrow", "text": "peak",
                    "end": { "x": 2, "y": 3 },
                    "properties": [{ "key": "heads", "value": "both" }] }),
    );
    assert!(!e, "{msg}");
    let a = &h.0.project.graphs[0].shapes[0];
    assert_eq!(a.kind, AnnotationKind::Arrow);
    assert_eq!(a.label.text, "peak");
    assert_eq!((a.end.coords, a.end.x, a.end.y), (Coords::Data, 2.0, 3.0));
    assert_eq!(a.start, before.start);
    assert_eq!(a.heads, novaplot_plot::ArrowHeads::Both);
    h.0.execute("edit.undo").unwrap();
    assert_eq!(h.0.project.graphs[0].shapes[0], before);

    // Rejected: missing or unknown shape, unknown part, missing shift, nothing to change,
    // unknown kind, bad property.
    for (name, args) in [
        ("move_annotation", json!({ "graph": 0, "dx": 1, "dy": 1 })),
        (
            "move_annotation",
            json!({ "graph": 0, "shape": 5, "dx": 1, "dy": 1 }),
        ),
        (
            "move_annotation",
            json!({ "graph": 0, "shape": "line:0", "dx": 1, "dy": 1 }),
        ),
        (
            "move_annotation",
            json!({ "graph": 0, "shape": 0, "part": "middle", "dx": 1, "dy": 1 }),
        ),
        (
            "move_annotation",
            json!({ "graph": 0, "shape": 0, "dx": 1 }),
        ),
        ("replace_annotation", json!({ "graph": 0, "shape": 0 })),
        (
            "replace_annotation",
            json!({ "graph": 0, "shape": 3, "text": "x" }),
        ),
        (
            "replace_annotation",
            json!({ "graph": 0, "shape": 0, "kind": "star" }),
        ),
        (
            "replace_annotation",
            json!({ "graph": 0, "shape": 0, "properties": [{ "key": "nope", "value": 1 }] }),
        ),
    ] {
        let (e, msg) = tool(&mut h, name, args.clone());
        assert!(e, "{name} {args}: {msg}");
    }
    assert_eq!(h.0.project.graphs[0].shapes, vec![before]);
}

#[test]
fn ai_can_swap_grid_cells_without_reordering_layers() {
    let mut h = Headless(Session::new(Project::demo()));
    h.0.arrange_panels(0, 1, 2, false, false).unwrap();
    let before = h.0.project.graphs[0].clone();
    let (error, msg) = tool(
        &mut h,
        "swap_panels",
        json!({"graph": 0, "from": 0, "to": 1}),
    );
    assert!(!error, "{msg}");
    assert_eq!(h.0.project.graphs[0].layers[0].left, before.layers[1].left);
    assert_eq!(
        h.0.project.graphs[0].layers[0].plots,
        before.layers[0].plots
    );
    assert!(
        tool(
            &mut h,
            "swap_panels",
            json!({"graph": 0, "from": 2, "to": 1})
        )
        .0
    );
    h.0.execute("edit.undo").unwrap();
    assert_eq!(h.0.project.graphs[0], before);
}

/// add_reference_line, move_layer and fill_columns reach the session operations; bad
/// arguments are refused.
#[test]
fn ai_can_add_reference_lines_move_layers_and_fill_columns() {
    let mut h = Headless(Session::new(Project::demo()));
    let (e, msg) = tool(
        &mut h,
        "add_reference_line",
        json!({ "graph": 0, "axis": "x", "value": 2.5 }),
    );
    assert!(!e && msg.contains("layer:0/ref:0"), "{msg}");
    let r = &h.0.project.graphs[0].layers[0].references[0];
    assert_eq!((r.axis, r.value), (ReferenceAxis::X, 2.5));
    for args in [
        json!({ "graph": 0, "axis": "z", "value": 1 }),
        json!({ "graph": 0, "axis": "y" }),
        json!({ "graph": 0, "axis": "y", "value": 1, "layer": 9 }),
    ] {
        let (e, msg) = tool(&mut h, "add_reference_line", args);
        assert!(e, "{msg}");
    }
    assert_eq!(h.0.project.graphs[0].layers[0].references.len(), 1);

    let (e, msg) = tool(&mut h, "add_layer", json!({ "graph": 0, "kind": "inset" }));
    assert!(!e, "{msg}");
    let layers = h.0.project.graphs[0].layers.clone();
    let (e, msg) = tool(
        &mut h,
        "move_layer",
        json!({ "graph": 0, "from": layers.len() - 1, "to": 0 }),
    );
    assert!(!e, "{msg}");
    assert_eq!(
        h.0.project.graphs[0].layers[0].plots,
        layers.last().unwrap().plots
    );
    for args in [
        json!({ "graph": 0, "from": 0 }),
        json!({ "graph": 0, "from": 0, "to": 99 }),
        json!({ "graph": 0, "from": -1, "to": 0 }),
    ] {
        let (e, msg) = tool(&mut h, "move_layer", args);
        assert!(e, "{msg}");
    }
    h.0.execute("edit.undo").unwrap();
    assert_eq!(h.0.project.graphs[0].layers, layers);

    let rows = h.0.project.workbooks[0].rows();
    let (e, msg) = tool(
        &mut h,
        "fill_columns",
        json!({ "workbook": 0, "columns": ["B"], "method": "linear", "start": 1, "step": 2 }),
    );
    assert!(!e, "{msg}");
    let b = h.0.project.workbooks[0].columns[1].to_f64_vec();
    assert_eq!(b.len(), rows);
    assert_eq!(&b[..3], &[1.0, 3.0, 5.0]);
    let (e, msg) = tool(
        &mut h,
        "fill_columns",
        json!({ "workbook": 0, "columns": ["B"], "method": "repeat", "values": [1, 2], "each": 2 }),
    );
    assert!(!e, "{msg}");
    let b = h.0.project.workbooks[0].columns[1].to_f64_vec();
    assert_eq!(&b[..5], &[1.0, 1.0, 2.0, 2.0, 1.0]);
    h.0.execute("edit.undo").unwrap();
    assert_eq!(h.0.project.workbooks[0].columns[1].to_f64_vec()[1], 3.0);
    let filled = h.0.project.workbooks[0].clone();
    for args in [
        json!({ "workbook": 0, "columns": ["B"], "method": "spiral" }),
        json!({ "workbook": 0, "columns": ["B"], "method": "linear", "start": 1 }),
        json!({ "workbook": 0, "columns": ["B"], "method": "linspace", "from": 0, "to": 1, "step": 2 }),
        json!({ "workbook": 0, "columns": ["Q"], "method": "row_numbers", "start": 1 }),
        json!({ "workbook": 0, "columns": [], "method": "row_numbers", "start": 1 }),
        json!({ "workbook": 0, "columns": ["B"], "method": "row_numbers", "start": 1.5 }),
        json!({ "workbook": 0, "columns": ["B"], "method": "uniform", "low": 0, "high": 1, "seed": -1 }),
        json!({ "workbook": 0, "columns": ["B"], "method": "repeat", "values": [] }),
        json!({ "workbook": 0, "columns": ["B"], "method": "logspace", "from": 0, "to": 1 }),
    ] {
        let (e, msg) = tool(&mut h, "fill_columns", args.clone());
        assert!(e, "{args}: {msg}");
    }
    assert_eq!(h.0.project.workbooks[0], filled);

    let tools = tool_list(false);
    for name in [
        "add_reference_line",
        "move_layer",
        "fill_columns",
        "move_annotation",
        "replace_annotation",
    ] {
        assert!(tools.iter().any(|t| t["name"] == name), "{name} not listed");
    }
}

/// create_graph without y columns: an empty graph with one layer, as New graph in the GUI.
#[test]
fn ai_can_create_an_empty_graph() {
    let mut h = Headless(Session::new(Project::demo()));
    let n = h.0.project.graphs.len();
    let (e, msg) = tool(&mut h, "create_graph", json!({ "name": "Empty" }));
    assert!(!e && msg.contains("Empty"), "{msg}");
    let g = &h.0.project.graphs[n];
    assert_eq!((g.name.as_str(), g.layers.len()), ("Empty", 1));
    assert!(g.layers[0].plots.is_empty());
    let (e, msg) = tool(&mut h, "create_graph", json!({ "name": "Empty" }));
    assert!(e && msg.contains("unique"), "{msg}");
    let (e, msg) = tool(
        &mut h,
        "add_plot",
        json!({ "graph": n, "workbook": 0, "y": "B" }),
    );
    assert!(!e, "{msg}");
    assert_eq!(h.0.project.graphs[n].layers[0].plots.len(), 1);
}

#[test]
fn ai_can_build_double_y_panels_and_insets() {
    let mut h = Headless(Session::new(Project::demo()));
    let (e, msg) = tool(
        &mut h,
        "create_graph",
        json!({ "workbook": 0, "x": "A", "y": ["B", "C"], "double_y": true }),
    );
    assert!(!e, "{msg}");
    let gi = h.0.project.graphs.len() - 1;
    let g = &h.0.project.graphs[gi];
    assert_eq!(g.layers.len(), 2);
    assert_eq!(g.layers[1].y_side, novaplot_plot::YSide::Right);
    for (kind, n) in [("inset", 3), ("panel", 4), ("right_y", 5)] {
        let (e, msg) = tool(&mut h, "add_layer", json!({ "graph": gi, "kind": kind }));
        assert!(!e, "{msg}");
        assert_eq!(h.0.project.graphs[gi].layers.len(), n);
    }
    let (e, msg) = tool(&mut h, "stack_panels", json!({ "graph": gi }));
    assert!(!e && msg.contains("2 panel"), "{msg}");
    let (e, _) = tool(&mut h, "add_layer", json!({ "graph": gi, "kind": "nope" }));
    assert!(e);
}

/// create_graph and add_plot with group_by: one plot per y and group value, with style
/// increments; bad grouping arguments change nothing.
#[test]
fn ai_can_plot_grouped_by_a_column() {
    use novaplot_data::ColumnMeta;
    let mut s = Session::new(Project::empty());
    let num = |n: &str, role, v: Vec<f64>| {
        Column::from_f64(v).with_meta(ColumnMeta {
            role,
            ..ColumnMeta::named(n)
        })
    };
    s.add_workbook(Workbook {
        view: Default::default(),
        doc: Default::default(),
        name: "Book1".into(),
        columns: vec![
            num("A", ColumnRole::X, vec![1.0, 2.0, 3.0, 4.0]),
            num("B", ColumnRole::Y, vec![5.0, 6.0, 7.0, 8.0]),
            num("C", ColumnRole::Y, vec![9.0, 8.0, 7.0, 6.0]),
            Column::from_text(["a", "b", "a", "b"]).with_meta(ColumnMeta::named("G")),
        ],
        metadata: Vec::new(),
        sheet: String::new(),
    });
    let mut h = Headless(s);
    for bad in [
        json!({ "workbook": 0, "y": ["B"], "group_by": "Z" }),
        json!({ "workbook": 0, "y": ["B"], "group_by": 5 }),
        json!({ "workbook": 0, "y": ["B"], "group_by": "" }),
        json!({ "workbook": 0, "y": ["B"], "group_by": "G", "group_color": "rainbow" }),
        json!({ "workbook": 0, "y": ["B"], "group_by": "G", "group_dash": 1 }),
    ] {
        let (e, msg) = tool(&mut h, "create_graph", bad.clone());
        assert!(e, "{bad}: {msg}");
    }
    assert!(h.0.project.graphs.is_empty());
    let (e, msg) = tool(
        &mut h,
        "create_graph",
        json!({ "workbook": 0, "y": ["B"], "kind": "scatter", "group_by": "G",
                    "group_symbol": "by_group", "group_color": "same" }),
    );
    assert!(!e && msg.contains("2 plot"), "{msg}");
    let plots = &h.0.project.graphs[0].layers[0].plots;
    assert_eq!(plots[0].name, "B (a)");
    assert_eq!(plots[1].name, "B (b)");
    assert_eq!(plots[0].line.color, plots[1].line.color);
    assert_ne!(plots[0].symbol.shape, plots[1].symbol.shape);
    let (e, msg) = tool(
        &mut h,
        "add_plot",
        json!({ "graph": 0, "workbook": 0, "y": "C", "group_by": "G" }),
    );
    assert!(!e && msg.contains("layer:0/plot:3"), "{msg}");
    let p = &h.0.project.graphs[0].layers[0].plots[3];
    assert_eq!(p.name, "C (b)");
    assert_eq!(
        novaplot_plot::DataSource::values(&h.0.project, &p.source, "C")
            .unwrap()
            .as_ref(),
        [8.0, 6.0]
    );
    h.0.execute("edit.undo").unwrap();
    assert_eq!(h.0.project.graphs[0].layers[0].plots.len(), 2);
}

#[test]
fn ai_can_label_the_panels_of_a_grid() {
    let mut h = Headless(Session::new(Project::demo()));
    let (e, msg) = tool(
        &mut h,
        "create_graph",
        json!({ "workbook": 0, "x": "A", "y": ["B"] }),
    );
    assert!(!e, "{msg}");
    let gi = h.0.project.graphs.len() - 1;
    let labels = |h: &Headless| -> Vec<String> {
        h.0.project.graphs[gi]
            .shapes
            .iter()
            .filter(|a| novaplot_plot::panel_label_style(a).is_some())
            .map(|a| a.label.text.clone())
            .collect()
    };
    let (e, msg) = tool(
        &mut h,
        "arrange_panels",
        json!({ "graph": gi, "rows": 1, "cols": 3, "labels": "(a)" }),
    );
    assert!(!e && msg.contains("labelled"), "{msg}");
    assert_eq!(labels(&h), ["(a)", "(b)", "(c)"]);
    // Without the option the labels follow the new grid.
    let (e, msg) = tool(
        &mut h,
        "arrange_panels",
        json!({ "graph": gi, "rows": 2, "cols": 2 }),
    );
    assert!(!e, "{msg}");
    assert_eq!(labels(&h), ["(a)", "(b)", "(c)", "(d)"]);
    let (e, msg) = tool(
        &mut h,
        "arrange_panels",
        json!({ "graph": gi, "rows": 2, "cols": 2, "labels": "1" }),
    );
    assert!(e && msg.contains("(A)"), "{msg}");
    let (e, _) = tool(
        &mut h,
        "arrange_panels",
        json!({ "graph": gi, "rows": 2, "cols": 2, "labels": "none" }),
    );
    assert!(!e);
    assert!(labels(&h).is_empty());
}

#[test]
fn ai_can_arrange_panels_and_add_breaks_and_tick_rows() {
    let mut h = Headless(Session::new(Project::demo()));
    let (e, msg) = tool(
        &mut h,
        "create_graph",
        json!({ "workbook": 0, "x": "A", "y": ["B"] }),
    );
    assert!(!e, "{msg}");
    let gi = h.0.project.graphs.len() - 1;
    let (e, msg) = tool(
        &mut h,
        "arrange_panels",
        json!({ "graph": gi, "rows": 2, "cols": 2 }),
    );
    assert!(
        !e && msg.contains("4 panels") && msg.contains("X and Y"),
        "{msg}"
    );
    let l = &h.0.project.graphs[gi].layers;
    assert_eq!(l.len(), 4);
    assert_eq!((l[3].link_x, l[3].link_y), (1, 1));
    let (e, _) = tool(
        &mut h,
        "arrange_panels",
        json!({ "graph": gi, "rows": 0, "cols": 2 }),
    );
    assert!(e);

    let (e, msg) = tool(
        &mut h,
        "add_axis_break",
        json!({ "graph": gi, "axis": "left", "from": 2, "to": 3 }),
    );
    assert!(!e && msg.contains("layer:0/axes/left/break:0"), "{msg}");
    let (e, msg) = tool(
        &mut h,
        "add_axis_break",
        json!({ "graph": gi, "axis": "bottom" }),
    );
    assert!(!e, "{msg}");
    let (e, _) = tool(
        &mut h,
        "add_axis_break",
        json!({ "graph": gi, "axis": "bottom", "from": 1 }),
    );
    assert!(e);
    let (e, _) = tool(
        &mut h,
        "add_axis_break",
        json!({ "graph": gi, "axis": "middle" }),
    );
    assert!(e);

    let (e, msg) = tool(
        &mut h,
        "add_tick_table_row",
        json!({ "graph": gi, "axis": "bottom", "workbook": 0, "column": "C" }),
    );
    assert!(
        !e && msg.contains("row:0") && msg.contains("column C"),
        "{msg}"
    );
    let axes = &h.0.project.graphs[gi].layers[0].axes;
    assert_eq!((axes.left.breaks.len(), axes.bottom.breaks.len()), (1, 1));
    assert_eq!(axes.bottom.labels.table[0].column, "C");
    let (e, _) = tool(
        &mut h,
        "add_tick_table_row",
        json!({ "graph": gi, "axis": "bottom", "column": "ZZ" }),
    );
    assert!(e);
}

#[test]
fn ai_plots_data_from_several_workbooks() {
    let mut h = Headless(Session::new(Project::demo()));
    let mut other = h.0.project.workbooks[0].clone();
    other.name = "Book2".into();
    h.0.add_workbook(other);
    let (e, msg) = tool(
        &mut h,
        "create_graph",
        json!({ "data": [
                { "workbook": "Book1", "x": "A", "y": ["B"] },
                { "workbook": "Book2", "y": "C", "x": "A", "x_workbook": "Book1" },
                { "workbook": "Book2", "y": ["D"] } ] }),
    );
    assert!(!e, "{msg}");
    assert!(
        msg.contains("Book2!C vs Book1!A") && msg.contains("Book2!D vs Book2!A"),
        "{msg}"
    );
    let gi = h.0.project.graphs.len() - 1;
    assert_eq!(h.0.project.graphs[gi].layers[0].plots.len(), 3);
    // The old single-workbook form still works and plots only what was named.
    let (e, msg) = tool(
        &mut h,
        "create_graph",
        json!({ "workbook": "Book1", "x": "A", "y": ["C"] }),
    );
    assert!(!e, "{msg}");
    assert_eq!(h.0.project.graphs.last().unwrap().layers[0].plots.len(), 1);
    let (e, msg) = tool(
        &mut h,
        "add_plot",
        json!({ "graph": gi, "workbook": "Book2", "y": "B", "x": "A", "x_workbook": 0 }),
    );
    assert!(!e && msg.contains("layer:0/plot:3"), "{msg}");
    let (e, msg) = tool(
        &mut h,
        "set_plot_data",
        json!({ "graph": gi, "plot": "layer:0/plot:0", "role": "y", "workbook": "Book2", "column": "D" }),
    );
    assert!(!e, "{msg}");
    let (_, overview) = tool(&mut h, "get_overview", json!({}));
    assert!(overview.contains("Book2!D vs Book1!A"), "{overview}");
    let (e, msg) = tool(
        &mut h,
        "set_plot_data",
        json!({ "graph": gi, "plot": 0, "role": "nope", "workbook": 0, "column": "A" }),
    );
    assert!(e && msg.contains("yerr"), "{msg}");
    let (e, d) = tool(
        &mut h,
        "describe_designations",
        json!({ "workbook": "Book1" }),
    );
    assert!(!e, "{d}");
    let d: Json = serde_json::from_str(&d).unwrap();
    let labels: Vec<&str> = d["columns"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["designation"].as_str().unwrap())
        .collect();
    assert_eq!(labels, ["X1", "Y1", "Y1", "Y1"]);
    assert_eq!(d["columns"][2]["x"], "A");
}

#[test]
fn ai_can_rearrange_plots_columns_and_cells() {
    let mut h = Headless(Session::new(Project::demo()));
    let ys = |h: &Headless| -> Vec<String> {
        h.0.project.graphs[0].layers[0]
            .plots
            .iter()
            .map(|p| p.y_column.clone())
            .collect()
    };
    let (e, msg) = tool(
        &mut h,
        "move_plot",
        json!({ "graph": 0, "path": "layer:0/plot:0", "to_index": 2 }),
    );
    assert!(!e, "{msg}");
    assert_eq!(ys(&h), ["C", "D", "B"]);
    let (e, msg) = tool(
        &mut h,
        "add_columns_to_layer",
        json!({ "graph": "Graph1", "workbook": "Book1", "columns": ["A", "B"] }),
    );
    assert!(!e && msg.contains("against A"), "{msg}");
    assert_eq!(ys(&h), ["C", "D", "B", "B"]);
    let (e, msg) = tool(
        &mut h,
        "set_layer_x",
        json!({ "graph": 0, "workbook": 0, "column": "D" }),
    );
    assert!(!e, "{msg}");
    let (e, msg) = tool(
        &mut h,
        "move_columns",
        json!({ "workbook": 0, "columns": ["D"], "to": 0 }),
    );
    assert!(!e, "{msg}");
    assert_eq!(h.0.project.workbooks[0].columns[0].meta.short_name, "D");
    let (e, msg) = tool(&mut h, "add_sheet", json!({ "workbook": 0, "name": "Raw" }));
    assert!(!e, "{msg}");
    let raw =
        h.0.project
            .workbooks
            .iter()
            .position(|w| w.sheet_name() == "Raw")
            .unwrap();
    let book = h.0.project.workbooks[raw].book_name().to_owned();
    let (e, msg) = tool(
        &mut h,
        "rename_sheet",
        json!({ "workbook": format!("[{book}]Raw"), "name": "Input" }),
    );
    assert!(!e, "{msg}");
    assert_eq!(h.0.project.workbooks[raw].name, format!("[{book}]Input"));
    let (e, msg) = tool(
        &mut h,
        "duplicate_sheet",
        json!({ "workbook": format!("[{book}]Input") }),
    );
    assert!(!e && msg.contains("Input (2)"), "{msg}");
    let (e, msg) = tool(
        &mut h,
        "move_sheet",
        json!({ "workbook": format!("[{book}]Input (2)"), "position": 0 }),
    );
    assert!(!e && msg.contains(&format!("address \"{book}\"")), "{msg}");
    h.0.execute("edit.undo").unwrap();
    h.0.execute("edit.undo").unwrap();
    assert!(h.0.project.check().is_empty());
    let (e, msg) = tool(
        &mut h,
        "delete_sheet",
        json!({ "workbook": format!("[{book}]Input") }),
    );
    assert!(!e, "{msg}");
    let (e, msg) = tool(
        &mut h,
        "move_cells",
        json!({ "workbook": 0, "first_column": "A", "first_row": 1, "to_column": "B", "to_row": 1, "copy": true }),
    );
    assert!(!e && msg.contains("Copied 1"), "{msg}");
    let (e, msg) = tool(
        &mut h,
        "move_plot",
        json!({ "graph": 0, "path": "layer:0", "to_index": 0 }),
    );
    assert!(e && msg.contains("plot"), "{msg}");
    let (e, msg) = tool(
        &mut h,
        "move_columns",
        json!({ "workbook": 0, "columns": ["Z"], "to": 0 }),
    );
    assert!(e && msg.contains("'Z'"), "{msg}");
}

/// `select` with `paths` selects several parts; delete then removes all of them.
#[test]
fn ai_can_select_several_parts() {
    let mut h = Headless(Session::new(Project::demo()));
    let (e, msg) = tool(
        &mut h,
        "select",
        json!({ "graph": 0, "paths": ["layer:0/plot:0", "layer:0/plot:2"] }),
    );
    assert!(!e && msg.starts_with("Selected 2 parts"), "{msg}");
    let (e, msg) = tool(&mut h, "run_command", json!({ "id": "edit.delete" }));
    assert!(!e, "{msg}");
    assert_eq!(h.0.project.graphs[0].layers[0].plots.len(), 1);
    let (e, _) = tool(&mut h, "select", json!({ "graph": 0, "paths": "layer:0" }));
    assert!(e);
}

/// `advise_plot` gives the advised type, scales and reasons without changing anything;
/// `kind: "auto"` plots with them (SI-13).
#[test]
fn ai_gets_plot_advice_and_plots_with_kind_auto() {
    use novaplot_data::{Column, ColumnRole};
    let mut h = Headless(Session::new(Project::default()));
    let v: Vec<f64> = (0..7).map(|i| 10f64.powi(i)).collect();
    let mut x = Column::from_f64(v.clone()).named("A");
    x.meta.role = ColumnRole::X;
    h.0.add_workbook(novaplot_session::Workbook {
        view: Default::default(),
        doc: Default::default(),
        name: "Sweep".into(),
        columns: vec![x, Column::from_f64(v).named("B")],
        metadata: Vec::new(),
        sheet: String::new(),
    });
    let steps = h.0.history.undo_label().map(str::to_owned);
    let (e, msg) = tool(
        &mut h,
        "advise_plot",
        json!({ "workbook": "Sweep", "y": ["B"] }),
    );
    assert!(!e, "{msg}");
    let a: Json = serde_json::from_str(&msg).unwrap();
    assert_eq!(a["kind"], "line");
    assert_eq!(
        (a["x_scale"].as_str(), a["y_scale"].as_str()),
        (Some("log10"), Some("log10"))
    );
    assert_eq!(a["reasons"][1], "Log₁₀ Y: Y values span 6 decades");
    assert!(h.0.project.graphs.is_empty());
    assert_eq!(
        h.0.history.undo_label().map(str::to_owned),
        steps,
        "no change"
    );

    let (e, msg) = tool(
        &mut h,
        "create_graph",
        json!({ "workbook": "Sweep", "y": ["B"], "kind": "auto", "name": "Bode" }),
    );
    assert!(!e && msg.contains("Log₁₀ X"), "{msg}");
    let l = &h.0.project.graphs[0].layers[0];
    assert_eq!(h.0.project.graphs[0].name, "Bode");
    assert_eq!(l.axes.left.scale, novaplot_plot::Scale::Log10);
    let (e, msg) = tool(
        &mut h,
        "add_plot",
        json!({ "graph": 0, "workbook": "Sweep", "y": "B", "kind": "auto" }),
    );
    assert!(!e, "{msg}");
    assert_eq!(h.0.project.graphs[0].layers[0].plots.len(), 2);
}
