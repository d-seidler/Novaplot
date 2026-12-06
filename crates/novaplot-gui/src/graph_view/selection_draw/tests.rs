use super::*;
use novaplot_plot::PlotKind;

fn graph(kind: PlotKind) -> (Graph, Project) {
    let mut project = Project::demo();
    if kind == PlotKind::Scatter {
        let column = &mut project.workbooks[0].columns[1];
        let mut values = vec![f64::NAN; 241];
        values[0] = 0.0;
        values[8] = 50.0;
        values[240] = 100.0;
        *column = novaplot_data::Column::from_f64(values).with_meta(column.meta.clone());
    }
    let mut graph = project.graphs[0].clone();
    let layer = &mut graph.layers[0];
    layer.legend.visible = false;
    let mut lower = layer.plots[0].clone();
    lower.kind = kind;
    lower.symbol.size = 9.0;
    lower.symbol.edge_width = 1.0;
    lower.symbol.fill = Color::rgb(190, 33, 54);
    lower.line.color = lower.symbol.fill;
    lower.line.width = 2.5;
    let mut upper = lower.clone();
    upper.symbol.fill = Color::rgb(18, 105, 80);
    upper.line.color = upper.symbol.fill;
    layer.plots = vec![lower, upper];
    (graph, project)
}

fn pixels(scene: &Scene) -> RgbaImage {
    novaplot_render::render_rgba(scene, 144.0, None).unwrap()
}

fn foreground_scene(
    built: &BuiltScene,
    plots: Vec<(usize, usize)>,
    rows: Vec<(usize, usize, Vec<usize>)>,
) -> Scene {
    emphasis::foreground_scene(
        built,
        &emphasis::Foreground {
            plots,
            rows,
            preview: None,
            veil: None,
            related: Vec::new(),
            related_stroke: Stroke::NONE,
        },
    )
}

#[test]
fn selected_line_matches_the_last_plot_pixel_for_pixel() {
    let (mut graph, project) = graph(PlotKind::Line);
    let opts = SceneOptions::for_pixels_per_pt(2.0);
    let built = build_scene(&graph, &project, &opts);
    let original = pixels(&built.scene);
    let selected = pixels(&foreground_scene(&built, vec![(0, 0)], Vec::new()));
    graph.layers[0].plots.swap(0, 1);
    let expected = pixels(&build_scene(&graph, &project, &opts).scene);
    assert!(original.data() != selected.data());
    assert!(
        selected.data() == expected.data(),
        "own width, style and stacking order"
    );
    assert!(
        pixels(&foreground_scene(&built, vec![(0, 1), (0, 0)], Vec::new())).data()
            == original.data(),
        "multi-selection preserves drawing order"
    );
}

#[test]
fn foreground_stops_at_the_layer_but_picker_preview_exposes_the_lower_plot() {
    let (mut graph, project) = graph(PlotKind::Line);
    let mut upper = graph.layers[0].clone();
    upper.plots = vec![upper.plots.pop().unwrap()];
    graph.layers[0].plots.truncate(1);
    graph.layers.push(upper);
    let built = build_scene(&graph, &project, &SceneOptions::for_pixels_per_pt(2.0));
    let foreground = emphasis::Foreground {
        plots: vec![(0, 0)],
        rows: Vec::new(),
        preview: None,
        veil: None,
        related: Vec::new(),
        related_stroke: Stroke::NONE,
    };
    let selected = pixels(&emphasis::foreground_scene(&built, &foreground));
    assert!(selected.data() == pixels(&built.scene).data());
    let preview = emphasis::Foreground {
        preview: Some((0, 0)),
        ..foreground
    };
    assert!(pixels(&emphasis::foreground_scene(&built, &preview)).data() != selected.data());
}

#[test]
fn selected_symbol_keeps_its_original_border_and_only_its_row_moves() {
    let (mut graph, project) = graph(PlotKind::Scatter);
    let rows = vec![(0, 0, vec![8])];
    let opts = SceneOptions {
        front_rows: rows.clone(),
        ..SceneOptions::for_pixels_per_pt(2.0)
    };
    let built = build_scene(&graph, &project, &opts);
    let selected = pixels(&foreground_scene(&built, Vec::new(), rows));
    let opts = SceneOptions::for_pixels_per_pt(2.0);
    let original = pixels(&build_scene(&graph, &project, &opts).scene);
    let curve = cursor::curves(&graph, &project).remove(0);
    let center = cursor::row_points(&curve, &built.layers[0], &[8], 1)[0];
    graph.layers[0].plots.swap(0, 1);
    let raised = pixels(&build_scene(&graph, &project, &opts).scene);
    let mut changes = 0;
    for (i, p) in selected.data().as_chunks::<4>().0.iter().enumerate() {
        let x = (i % selected.width() as usize) as f64 / 2.0;
        let y = (i / selected.width() as usize) as f64 / 2.0;
        let orig = &original.data()[4 * i..4 * i + 4];
        if p != orig {
            changes += 1;
            assert!(
                center.distance(Point::new(x, y)) < 9.0,
                "another row changed"
            );
            assert_eq!(p, &raised.data()[4 * i..4 * i + 4], "original symbol ink");
        }
    }
    assert!(changes > 5);
}

#[test]
fn graph_selection_overlays_add_no_stroke_to_a_selected_curve_or_point() {
    let (graph, project) = graph(PlotKind::LineSymbol);
    let built = Built::new(&graph, &project, 1.0);
    let state = ViewState {
        row_marks: vec![(0, 0, vec![8])],
        picked_plot: Some((0, 0)),
        ..Default::default()
    };
    let ctx = egui::Context::default();
    let mut out = ctx.run_ui(Default::default(), |ui| {
        let to_screen = |p: Point| Pos2::new(p.x as f32, p.y as f32);
        overlays(
            ui.painter(),
            &built,
            &graph,
            &state,
            Some(&ObjectPath::parse("layer:0/plot:0")),
            &[(0, 0)],
            &to_screen,
            &|_| Rect::NOTHING,
        );
        linked_rows(
            ui.painter(),
            &built,
            &state,
            &cursor::curves(&graph, &project),
            &to_screen,
            Color32::RED,
        );
    });
    out.textures_delta.clear();
    assert!(out.shapes.iter().all(|s| !matches!(
        s.shape,
        Shape::Circle(_) | Shape::Path(_) | Shape::LineSegment { .. }
    )));
}
