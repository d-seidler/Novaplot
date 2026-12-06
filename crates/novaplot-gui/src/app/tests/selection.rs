//! Selecting several parts of a graph (F-1).

use super::*;

/// Shift-click adds parts; an inspector edit then changes all of them as one undo step, the
/// inspector says how many are selected, and Delete removes them together.
#[test]
fn inspector_edits_and_delete_act_on_all_selected_parts() {
    let p = ObjectPath::parse;
    let mut app = test_app();
    let ctx = app.ctx.clone();
    app.apply(Action::Select(0, p("layer:0/plot:0")), &ctx);
    app.apply(Action::ToggleSelect(0, p("layer:0/plot:1")), &ctx);
    app.apply(Action::ToggleSelect(0, p("layer:0/plot:2")), &ctx);
    assert_eq!(app.session.selected_count(), 3);
    run_frame(&mut app, vec![]);
    assert!(find_text(&mut app, |t| t.starts_with("3 parts selected")).is_some());
    assert_eq!(
        app.views[&0].also_selected.len(),
        2,
        "the canvas highlights them"
    );

    // What the inspector sends when the line width of the shown (primary) plot is edited.
    app.apply(
        Action::Set {
            graph: 0,
            path: p("layer:0/plot:2/line"),
            key: "width",
            value: Value::Float(2.75),
            merge: "w".into(),
        },
        &ctx,
    );
    let width = |app: &NovaplotApp, i: usize| {
        p(&format!("layer:0/plot:{i}/line"))
            .get(&app.session.project.graphs[0], "width")
            .unwrap()
    };
    for i in 0..3 {
        assert_eq!(width(&app, i), Value::Float(2.75), "plot {i}");
    }
    command(&mut app, Cmd::Undo).unwrap();
    assert_ne!(width(&app, 0), Value::Float(2.75), "one undo for all three");

    app.apply(Action::Select(0, p("layer:0/plot:0")), &ctx);
    app.apply(Action::ToggleSelect(0, p("layer:0/plot:1")), &ctx);
    command(&mut app, Cmd::DeleteSelection).unwrap();
    assert_eq!(app.session.project.graphs[0].layers[0].plots.len(), 1);
}

/// A drag or arrow key on the canvas sets a position: it goes to the part it was made on, not
/// to the other selected parts (they would all jump to the same place).
#[test]
fn canvas_edits_go_to_one_part_only() {
    let p = ObjectPath::parse;
    let mut app = test_app();
    let ctx = app.ctx.clone();
    command(&mut app, Cmd::AddText).unwrap();
    command(&mut app, Cmd::AddText).unwrap();
    let n = app.session.project.graphs[0].annotations.len();
    let (a, b) = (p(&format!("text:{}", n - 2)), p(&format!("text:{}", n - 1)));
    app.session
        .select_all(0, vec![a.clone(), b.clone()])
        .unwrap();
    let x_b = app.session.project.graphs[0].annotations[n - 1].x;
    app.apply(
        Action::SetOne {
            graph: 0,
            path: a,
            key: "x",
            value: Value::Float(12.5),
            merge: "drag".into(),
            label: "Move text".into(),
        },
        &ctx,
    );
    let texts = &app.session.project.graphs[0].annotations;
    assert_eq!(texts[n - 2].x, 12.5);
    assert_eq!(texts[n - 1].x, x_b, "the other selected text stays");
}

/// Copy and paste take all selected objects; Duplicate copies all.
#[test]
fn copy_paste_and_duplicate_act_on_all_selected_objects() {
    let p = ObjectPath::parse;
    let mut app = test_app();
    app.session
        .select_all(0, vec![p("layer:0/plot:0"), p("layer:0/plot:1")])
        .unwrap();
    let msg = command(&mut app, Cmd::CopyObject).unwrap();
    assert!(msg.starts_with("Copied 2 objects"), "{msg}");
    command(&mut app, Cmd::PasteObject).unwrap();
    assert_eq!(app.session.project.graphs[0].layers[0].plots.len(), 5);
    assert_eq!(
        app.session.selected_count(),
        2,
        "the pasted plots are selected"
    );
    command(&mut app, Cmd::Undo).unwrap();
    assert_eq!(
        app.session.project.graphs[0].layers[0].plots.len(),
        3,
        "one undo step"
    );

    app.session
        .select_all(0, vec![p("layer:0/plot:0"), p("layer:0/plot:1")])
        .unwrap();
    command(&mut app, Cmd::Duplicate).unwrap();
    assert_eq!(app.session.project.graphs[0].layers[0].plots.len(), 5);
}

/// Rows selected in the worksheet reach the session and are marked on the graphs of that
/// sheet; selecting every row marks nothing.
#[test]
fn rows_selected_in_the_worksheet_are_marked_on_the_graph() {
    let mut app = test_app();
    app.open(Tab::Workbook(0));
    let name = app.session.project.workbooks[0].name.clone();
    let rows = app.session.project.workbooks[0].rows();
    app.grids.entry(0).or_default().select_block(1..2, 3..6);
    run_frame(&mut app, vec![]);
    run_frame(&mut app, vec![]);
    assert_eq!(app.session.selected_rows(&name), [3, 4, 5]);

    app.open(Tab::Graph(0));
    run_frame(&mut app, vec![]);
    run_frame(&mut app, vec![]);
    let marks = &app.views[&0].row_marks;
    assert_eq!(marks.len(), 3, "the three plots of the sheet");
    assert!(marks.iter().all(|(_, _, r)| r == &[3, 4, 5]));

    app.open(Tab::Workbook(0));
    app.grids.entry(0).or_default().select_block(1..2, 0..rows);
    run_frame(&mut app, vec![]);
    run_frame(&mut app, vec![]);
    assert!(
        app.session.row_selection.is_none(),
        "a whole column is not a row selection"
    );
}

/// What a selection box picks: the parts drawn completely inside it, and the data points
/// inside it with their worksheet rows.
#[test]
fn a_rectangle_finds_the_parts_and_points_inside_it() {
    use novaplot_render::kurbo::Rect;
    let project = Project::demo();
    let graph = &project.graphs[0];
    let built = novaplot_plot::build_scene(
        graph,
        &project,
        &novaplot_plot::SceneOptions::for_pixels_per_pt(1.0),
    );
    let page = Rect::new(
        -1.0,
        -1.0,
        graph.page.width_pt() + 1.0,
        graph.page.height_pt() + 1.0,
    );
    let all = built.paths_in_rect(page);
    let has = |paths: &[ObjectPath], s: &str| paths.iter().any(|p| p.to_string() == s);
    assert!(has(&all, "title") && has(&all, "layer:0/plot:0") && has(&all, "layer:0/legend"));
    // A box around the title only.
    let id = built
        .ids
        .iter()
        .position(|p| p.to_string() == "title")
        .unwrap();
    let title = novaplot_render::bounds_of(&built.scene, novaplot_render::ObjectId(id as u64))
        .unwrap()
        .inflate(2.0, 2.0);
    let picked = built.paths_in_rect(title);
    assert!(
        has(&picked, "title") && !has(&picked, "layer:0/plot:0"),
        "{picked:?}"
    );

    // Data points: the left half of the plot area holds the first rows of every curve.
    let curves = crate::cursor::curves(graph, &project);
    let g = &built.layers[0];
    let (x0, x1) = (g.x.to_pt(0.0), g.x.to_pt(6.0));
    let half = Rect::new(x0.min(x1) - 1.0, -1e6, x0.max(x1), 1e6);
    let found = crate::cursor::points_in_rect(&curves, &built.layers, half);
    assert!(!found.is_empty());
    for (ci, rows) in &found {
        assert_eq!(rows[0], curves[*ci].rows[0], "starts at the first row");
        assert!(rows.len() < curves[*ci].rows.len(), "not the right half");
        assert!(rows.windows(2).all(|w| w[0] < w[1]));
    }
    assert!(
        crate::cursor::points_in_rect(&curves, &built.layers, Rect::new(0.0, 0.0, 1.0, 1.0))
            .is_empty()
    );
}
