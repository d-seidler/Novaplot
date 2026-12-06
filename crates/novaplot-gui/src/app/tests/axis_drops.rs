//! SI-08: a column dragged from the worksheet header onto a graph does what the place says:
//! the right axis band plots it on a right Y axis, the left band on the left Y, the top band
//! is no target without a top axis, a curve takes it as its Y error, the legend puts the new
//! entry at the insertion line, and Shift over the plot area replaces the selected plot's Y.

use super::*;
use novaplot_session::FrameState;

/// The demo workbook and graph side by side as two tiles, so a header can be dragged onto
/// the graph.
pub(super) fn book_beside_graph() -> NovaplotApp {
    let mut app = test_app();
    // Narrow columns, so all four headers fit into the workbook's half of the view.
    for c in &mut app.session.project.workbooks[0].columns {
        c.meta.display.width = Some(60.0);
    }
    app.reset_frames(canvas::StartLayout::Demo);
    run_frame(&mut app, vec![]);
    let (book, graph) = (
        app.frame_owner(Tab::Workbook(0)).unwrap(),
        app.frame_owner(Tab::Graph(0)).unwrap(),
    );
    for (k, d) in [book, graph].into_iter().enumerate() {
        let folder = app.frame_folder(d);
        app.session
            .set_frame_state_in(d, &folder, FrameState::Normal)
            .unwrap();
        app.session
            .move_frame(d, [10 + 520 * k as i32, 10, 500, 500])
            .unwrap();
    }
    app.canvas.selected = vec![book, graph];
    app.maximise_frames(graph).unwrap();
    run_frame(&mut app, vec![]);
    app
}

/// Screen position of point (`fx`, `fy`) (fractions of the page) of graph 0 as last drawn.
pub(super) fn on_page(app: &mut NovaplotApp, fx: f32, fy: f32) -> egui::Pos2 {
    run_frame(app, vec![]);
    let (canvas, _): (egui::Rect, u64) = app
        .ctx
        .data(|d| d.get_temp(crate::app::helpers::graph_canvas_id(0)))
        .expect("graph 0 is shown");
    let graph = &app.session.project.graphs[0];
    let view = app.views.get(&0).cloned().unwrap_or_default();
    // As `graph_view::page_rect`.
    let (pw, ph) = (graph.page.width_pt() as f32, graph.page.height_pt() as f32);
    let k = ((canvas.width() - 32.0) / pw)
        .min((canvas.height() - 32.0) / ph)
        .max(0.01)
        * view.zoom;
    let page = egui::Rect::from_center_size(canvas.center() + view.pan, egui::vec2(pw, ph) * k);
    page.min + egui::vec2(fx, fy) * page.size()
}

/// The plot area of layer 0 as drawn, as fractions of the page (left, top, right, bottom).
pub(super) fn layer_box(app: &NovaplotApp) -> (f32, f32, f32, f32) {
    let p = &app.session.project;
    crate::graph_view::box_fraction(&p.graphs[0], p, None).expect("a layer")
}

/// The header of column `name` of the shown worksheet.
pub(super) fn header(app: &mut NovaplotApp, name: &str) -> egui::Pos2 {
    let prefix = format!("{name} (");
    find_text(app, |t| t.starts_with(&prefix))
        .unwrap_or_else(|| panic!("no header {name}"))
        .center()
}

/// Drags the header of column `name` to `to` (with `modifiers` held throughout).
fn drag_column(app: &mut NovaplotApp, name: &str, to: egui::Pos2, modifiers: egui::Modifiers) {
    let from = header(app, name);
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers,
    };
    run_frame(
        app,
        vec![
            egui::Event::ModifiersChanged(modifiers),
            egui::Event::PointerMoved(from),
        ],
    );
    run_frame(app, vec![button(from, true)]);
    run_frame(
        app,
        vec![egui::Event::PointerMoved(from + egui::vec2(8.0, 0.0))],
    );
    run_frame(app, vec![egui::Event::PointerMoved(from.lerp(to, 0.5))]);
    run_frame(app, vec![egui::Event::PointerMoved(to)]);
    run_frame(app, vec![button(to, false)]);
    run_frame(
        app,
        vec![egui::Event::ModifiersChanged(egui::Modifiers::NONE)],
    );
}

fn plots(app: &NovaplotApp, layer: usize) -> Vec<String> {
    app.session.project.graphs[0].layers[layer]
        .plots
        .iter()
        .map(|p| p.y_column.clone())
        .collect()
}

#[test]
fn right_axis_band_plots_on_a_new_right_y_axis() {
    let mut app = book_beside_graph();
    let (_, top, right, bottom) = layer_box(&app);
    let to = on_page(&mut app, right, (top + bottom) / 2.0) + egui::vec2(12.0, 0.0);
    drag_column(&mut app, "D", to, egui::Modifiers::NONE);
    let g = &app.session.project.graphs[0];
    assert_eq!(g.layers.len(), 2, "a right-Y layer");
    assert_eq!(plots(&app, 1), ["D"]);
    assert_eq!(
        app.session.history.undo_label(),
        Some("Plot D on a right Y axis")
    );
    // Again onto the right axis: the partner layer takes it, no third layer.
    let (_, top, right, bottom) = layer_box(&app);
    let to = on_page(&mut app, right, (top + bottom) / 2.0) + egui::vec2(12.0, 0.0);
    drag_column(&mut app, "C", to, egui::Modifiers::NONE);
    assert_eq!(app.session.project.graphs[0].layers.len(), 2);
    assert_eq!(
        plots(&app, 1),
        ["D", "C"],
        "{:?} {:?}",
        plots(&app, 0),
        app.session.history.undo_label()
    );
    command(&mut app, Cmd::Undo).unwrap();
    command(&mut app, Cmd::Undo).unwrap();
    assert_eq!(
        app.session.project.graphs[0].layers.len(),
        1,
        "one undo step each"
    );
}

#[test]
fn left_axis_band_plots_on_the_left_y_and_top_band_is_no_target() {
    let mut app = book_beside_graph();
    let before = plots(&app, 0);
    let (left, top, right, bottom) = layer_box(&app);
    // The top band without a top-axis partner: nothing happens.
    let steps = app.session.history.undo_len();
    let over = on_page(&mut app, (left + right) / 2.0, top) - egui::vec2(0.0, 12.0);
    drag_column(&mut app, "D", over, egui::Modifiers::NONE);
    assert_eq!(plots(&app, 0), before);
    assert_eq!(app.session.history.undo_len(), steps);
    let beside = on_page(&mut app, left, (top + bottom) / 2.0) - egui::vec2(12.0, 0.0);
    drag_column(&mut app, "D", beside, egui::Modifiers::NONE);
    let mut expected = before;
    expected.push("D".into());
    assert_eq!(plots(&app, 0), expected);
    assert_eq!(app.session.project.graphs[0].layers.len(), 1);
}

#[test]
fn a_curve_takes_the_column_as_its_y_error() {
    let mut app = book_beside_graph();
    let (x, y) = {
        let p = &app.session.project;
        let wb = &p.workbooks[0];
        let plot = &p.graphs[0].layers[0].plots[0];
        let v = |n: &str| wb.column(n).unwrap().to_f64_vec()[120];
        (v(&plot.x_column), v(&plot.y_column))
    };
    let (fx, fy) = crate::graph_view::page_fraction(
        &app.session.project.graphs[0],
        &app.session.project,
        0,
        (x, y),
    );
    let to = on_page(&mut app, fx, fy);
    let n = app.session.project.graphs[0].layers[0].plots.len();
    drag_column(&mut app, "D", to, egui::Modifiers::NONE);
    let l = &app.session.project.graphs[0].layers[0];
    assert_eq!(l.plots.len(), n, "no new plot");
    assert_eq!(l.plots[0].errors.y_column, "D");
    // The sheet keeps the column's role.
    let wb = &app.session.project.workbooks[0];
    assert_eq!(
        wb.column("D").unwrap().meta.role,
        novaplot_data::ColumnRole::Y
    );
}

#[test]
fn the_legend_puts_the_new_entry_at_the_insertion_line() {
    let mut app = book_beside_graph();
    let (l, t, r, _) = crate::graph_view::box_fraction(
        &app.session.project.graphs[0],
        &app.session.project,
        Some(0),
    )
    .expect("a legend");
    let first = plots(&app, 0)[0].clone();
    // Just inside the top edge of the legend: before the first entry.
    let to = on_page(&mut app, (l + r) / 2.0, t) + egui::vec2(0.0, 2.0);
    drag_column(&mut app, "D", to, egui::Modifiers::NONE);
    let now = plots(&app, 0);
    assert_eq!(now[0], "D");
    assert_eq!(now[1], first);
}

#[test]
fn shift_over_the_plot_area_replaces_the_selected_plots_y() {
    let mut app = book_beside_graph();
    let ctx = app.ctx.clone();
    app.apply(Action::Select(0, ObjectPath::parse("layer:0/plot:1")), &ctx);
    let n = plots(&app, 0).len();
    let (left, top, _, _) = layer_box(&app);
    let to = on_page(&mut app, left, top) + egui::vec2(4.0, 4.0);
    drag_column(&mut app, "D", to, egui::Modifiers::SHIFT);
    let now = plots(&app, 0);
    assert_eq!(now.len(), n);
    assert_eq!(now[1], "D");
}
