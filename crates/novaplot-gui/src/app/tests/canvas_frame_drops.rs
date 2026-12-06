//! Worksheet and plot drags on the workspace canvas at full and reduced zoom.

use super::*;
use crate::app::canvas_overview::THUMBNAIL_ZOOM;
use novaplot_session::FrameState;

fn setup(zoom: f32, second_layer: bool) -> NovaplotApp {
    let mut app = test_app();
    app.reset_frames(canvas::StartLayout::Demo);
    if second_layer {
        app.session.project.graphs[0]
            .add_layer(novaplot_plot::NewLayer::PanelBelow)
            .unwrap();
    }
    // At 50% the tall workbook still shows its cells and sheet tabs.
    let height = if zoom < 1.0 { 1550 } else { 335 };
    for (tab, rect) in [
        (Tab::Workbook(0), [10, 10, 320, height]),
        (Tab::Graph(0), [355, 10, 360, 335]),
    ] {
        let id = app.frame_owner(tab).unwrap();
        app.session.move_frame(id, rect).unwrap();
    }
    app.session.prefs.edit(|p| p.show_minimap = false);
    app.canvas.views.insert(
        String::new(),
        canvas::CanvasView {
            zoom,
            offset: egui::vec2(4.0, 3.0),
        },
    );
    idle(&mut app, 3);
    app
}

fn screen(app: &NovaplotApp) -> egui::emath::TSTransform {
    app.canvas.views[""].screen_transform(app.canvas.area)
}

fn header(app: &mut NovaplotApp) -> egui::Pos2 {
    axis_drops::header(app, "B")
}

fn sheet_tab(app: &mut NovaplotApp) -> egui::Pos2 {
    let name = app.session.project.workbooks[0].sheet_name().to_owned();
    let drawn = texts(app);
    let rect = screen(app) * canvas::to_rect(frame_of(app, Tab::Workbook(0)).rect);
    drawn
        .into_iter()
        .filter(|(text, r)| *text == name && rect.contains(r.center()))
        // The workbook also shows the sheet name in its information strip below the tabs.
        .min_by(|(_, a), (_, b)| a.top().total_cmp(&b.top()))
        .expect("visible sheet tab")
        .1
        .center()
}

fn page_point(app: &NovaplotApp, graph: usize, (x, y): (f32, f32)) -> egui::Pos2 {
    let rect = canvas::to_rect(frame_of(app, Tab::Graph(graph)).rect);
    let zoom = app.canvas.views[""].zoom;
    let body = egui::Rect::from_min_max(
        rect.min + egui::vec2(0.0, canvas::TITLE_HEIGHT / zoom.max(1.0)),
        rect.max,
    );
    let page = &app.session.project.graphs[graph].page;
    let size = egui::vec2(page.width_pt() as f32, page.height_pt() as f32);
    let margin = if zoom < THUMBNAIL_ZOOM { 16.0 } else { 32.0 };
    let scale = ((body.size() - egui::Vec2::splat(margin)) / size).min_elem();
    screen(app) * (body.center() + egui::vec2(x - 0.5, y - 0.5) * size * scale)
}

fn second_panel(app: &NovaplotApp) -> egui::Pos2 {
    let l = &app.session.project.graphs[0].layers[1];
    page_point(
        app,
        0,
        (
            ((l.left + l.width * 0.3) / 100.0) as f32,
            ((l.top + l.height * 0.7) / 100.0) as f32,
        ),
    )
}

#[test]
fn column_and_sheet_drops_target_the_second_panel_at_both_zooms() {
    for zoom in [1.0, 0.5] {
        for (source, count) in [(header as fn(&mut NovaplotApp) -> _, 1), (sheet_tab, 3)] {
            let mut app = setup(zoom, true);
            let from = source(&mut app);
            assert_undoable(&mut app, "Add plots", |app| {
                let to = second_panel(app);
                pointer_drag(app, from, to);
                let plots = &app.session.project.graphs[0].layers[1].plots;
                assert_eq!(plots.len(), count, "zoom {zoom}, from {from:?} to {to:?}");
                assert_eq!(plots[0].y_column, "B");
                assert_eq!(frame_of(app, Tab::Graph(0)).state, FrameState::Normal);
            });
        }
    }
}

#[test]
fn column_and_sheet_drops_place_a_normal_frame_at_both_zooms() {
    for zoom in [1.0, 0.5] {
        for (source, columns) in [
            (header as fn(&mut NovaplotApp) -> _, "B"),
            (sheet_tab, "B, C, D"),
        ] {
            let mut app = setup(zoom, false);
            app.session.prefs.edit(|p| p.new_windows_maximized = true);
            click_frame(&mut app, Tab::Workbook(0));
            idle(&mut app, 3);
            let from = source(&mut app);
            assert_undoable(&mut app, &format!("Plot {columns} in new graph"), |app| {
                let to = screen(app) * egui::pos2(390.0, 390.0);
                pointer_drag(app, from, to);
                assert_eq!(app.session.project.graphs.len(), 2, "zoom {zoom}");
                let f = frame_of(app, Tab::Graph(1));
                assert_eq!(&f.rect[..2], &[390, 390]);
                assert_eq!(f.state, FrameState::Normal);
            });
        }
    }
}

#[test]
fn plot_moves_and_alt_copies_between_frames_are_undoable_at_both_zooms() {
    for zoom in [1.0, 0.5] {
        let mut app = setup(zoom, false);
        let target = app.session.new_empty_graph();
        let id = app.session.project.graphs[target].doc.id;
        app.session.move_frame(id, [355, 370, 360, 275]).unwrap();
        idle(&mut app, 3);
        let source = &app.session.project.graphs[0].layers[0].plots;
        let n = source.len();
        let p = &app.session.project;
        let value = |name| p.workbooks[0].column(name).unwrap().to_f64_vec()[120];
        let xy = (value(&source[0].x_column), value(&source[0].y_column));
        let point = graph_view::page_fraction(&p.graphs[0], p, 0, xy);
        let to = page_point(&app, target, (0.4, 0.6));
        assert_undoable(&mut app, "Copy plot", |app| {
            let from = page_point(app, 0, point);
            drag_with_modifiers(app, from, to, egui::Modifiers::ALT);
            assert_eq!(
                app.session.project.graphs[0].layers[0].plots.len(),
                n,
                "zoom {zoom}"
            );
            assert_eq!(
                app.session.project.graphs[target].layers[0].plots.len(),
                1,
                "zoom {zoom}"
            );
        });
        assert_undoable(&mut app, "Move plot", |app| {
            let from = page_point(app, 0, point);
            pointer_drag(app, from, to);
            assert_eq!(
                app.session.project.graphs[0].layers[0].plots.len(),
                n - 1,
                "zoom {zoom}"
            );
            assert_eq!(
                app.session.project.graphs[target].layers[0].plots.len(),
                2,
                "zoom {zoom}"
            );
        });
    }
}

#[test]
fn canvas_drop_uses_heatmap_advice() {
    let mut app = setup(1.0, false);
    let (mut x, mut y, mut z) = (Vec::new(), Vec::new(), Vec::new());
    for j in 0..4 {
        for i in 0..5 {
            x.push(f64::from(i));
            y.push(f64::from(j));
            z.push(f64::from(i + j));
        }
    }
    let columns = &mut app.session.project.workbooks[0].columns;
    for (column, data) in columns.iter_mut().zip([x, y, z]) {
        *column = novaplot_data::Column::from_f64(data).with_meta(column.meta.clone());
    }
    columns.truncate(3);
    click_frame(&mut app, Tab::Workbook(0));
    idle(&mut app, 3);
    let from = header(&mut app);
    assert_undoable(&mut app, "Plot B in new graph", |app| {
        let to = screen(app) * egui::pos2(390.0, 390.0);
        pointer_drag(app, from, to);
        let plot = &app.session.project.graphs[1].layers[0].plots[0];
        assert_eq!(plot.kind, novaplot_plot::PlotKind::Heatmap);
        assert_eq!(plot.z_column, "C");
    });
}

#[test]
fn scaled_frame_shows_the_target_layer_and_live_preview_before_release() {
    let mut app = setup(0.5, true);
    let from = header(&mut app);
    let to = second_panel(&app);
    let press = egui::Event::PointerButton {
        pos: from,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    };
    run_frame(&mut app, vec![egui::Event::PointerMoved(from), press]);
    let revision = app.session.revision();
    run_frame(&mut app, vec![egui::Event::PointerMoved(to)]);
    let started = std::time::Instant::now();
    loop {
        let out = frame(&mut app, input(vec![]));
        assert!(frame_texts(&out).any(|(s, ..)| s == "→ Plot B in layer 2 of Graph1"));
        let preview = app
            .ctx
            .tex_manager()
            .read()
            .allocated()
            .find_map(|(id, meta)| (meta.name == graph_view::drop_preview::JOB).then_some(*id));
        if preview.is_some_and(|id| out.shapes.iter().any(|s| s.shape.texture_id() == id)) {
            break;
        }
        assert!(
            started.elapsed().as_secs() < 15,
            "missing frame drop preview"
        );
        std::thread::yield_now();
    }
    assert_eq!(app.session.revision(), revision);
    assert!(app.session.project.graphs[0].layers[1].plots.is_empty());
}
