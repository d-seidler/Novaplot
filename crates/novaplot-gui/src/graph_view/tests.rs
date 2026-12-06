//! Tests of the graph canvas.

use super::*;
use egui::{Event, Modifiers, PointerButton};
use novaplot_render::Primitive;

mod emphasis;
mod handles;

thread_local! {
    /// Scenes built and rasters made on this thread.
    pub(super) static COUNTS: std::cell::Cell<(usize, usize)> =
        const { std::cell::Cell::new((0, 0)) };
}

/// Regression: the raster could be up to 4096 pixels wide whatever the graphics card
/// holds, and egui panics on a texture larger than its maximum side (2048 by default).
#[test]
fn raster_fits_the_largest_texture_of_the_graphics_card() {
    let project = Project::demo();
    let ctx = egui::Context::default();
    for zoom in [1.0, 3.0] {
        let mut state = ViewState {
            zoom,
            ..ViewState::default()
        };
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(3000.0, 2000.0))),
            max_texture_side: Some(1024),
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| {
            show(
                ui,
                &project.graphs[0],
                0,
                &project,
                1,
                &mut state,
                None,
                &mut |_, _| {},
            );
        });
        for delta in out.textures_delta.set.values().flatten() {
            let [w, h] = delta.image.size();
            assert!(w <= 1024 && h <= 1024, "{w}×{h} at zoom {zoom}");
        }
        out.textures_delta.clear();
    }
}

/// Margin rasters started and finished in the background (all threads).
pub(super) static PREFETCHES: [std::sync::atomic::AtomicUsize; 2] =
    [const { std::sync::atomic::AtomicUsize::new(0) }; 2];

/// Waits until every background margin raster started so far is done.
fn wait_for_prefetches() {
    use std::sync::atomic::Ordering::SeqCst;
    let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while PREFETCHES[1].load(SeqCst) < PREFETCHES[0].load(SeqCst)
        && std::time::Instant::now() < until
    {
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
}

/// Panning across the margin edge never rasterises while a frame waits: the next margin
/// raster is made in the background when the view nears the edge and takes over when
/// ready.
#[test]
fn panning_past_the_margin_rasterises_in_the_background() {
    use std::sync::atomic::Ordering::SeqCst;
    let project = Project::demo();
    let ctx = egui::Context::default();
    let mut state = ViewState {
        zoom: 3.0,
        ..ViewState::default()
    };
    let counts = || COUNTS.with(std::cell::Cell::get);
    let mut t = 10.0;
    timed_frame(&ctx, &project, &mut state, t, 1);
    let start = counts();
    let started = PREFETCHES[0].load(SeqCst);
    // 600 points of panning, far past the margin, in steps of 6.
    for _ in 0..100 {
        t += 1.0 / 60.0;
        state.pan += Vec2::new(6.0, 0.0);
        timed_frame(&ctx, &project, &mut state, t, 1);
        wait_for_prefetches();
    }
    assert_eq!(
        counts(),
        start,
        "no scene or raster made on the frame thread"
    );
    assert!(PREFETCHES[0].load(SeqCst) > started, "background rasters");
    // A jump far out still draws at once.
    state.pan += Vec2::new(-900.0, 0.0);
    timed_frame(&ctx, &project, &mut state, t + 1.0, 1);
    assert_eq!(counts(), (start.0, start.1 + 1), "jump");
}

/// Runs one headless frame at `time` seconds with no input events.
fn timed_frame(
    ctx: &egui::Context,
    project: &Project,
    state: &mut ViewState,
    time: f64,
    revision: u64,
) {
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(800.0, 600.0))),
        time: Some(time),
        ..Default::default()
    };
    let mut out = ctx.run_ui(input, |ui| {
        show(
            ui,
            &project.graphs[0],
            0,
            project,
            revision,
            state,
            None,
            &mut |_, _| {},
        );
    });
    out.textures_delta.clear();
}

/// Unticking "Auto" of an axis range on a huge graph laid out the whole graph once more;
/// the view's scene is shared for that, but only while it is current.
#[test]
fn the_drawn_layers_are_shared_while_current() {
    let project = Project::demo();
    let ctx = egui::Context::default();
    let mut state = ViewState::default();
    assert!(with_cached_layers(&ctx, 0, 7, |l| l.is_none()));
    timed_frame(&ctx, &project, &mut state, 1.0, 7);
    let want = build_scene(&project.graphs[0], &project, &SceneOptions::default());
    with_cached_layers(&ctx, 0, 7, |l| {
        let l = l.expect("shared");
        assert_eq!(l.len(), want.layers.len());
        assert_eq!(
            (l[0].y.lo, l[0].y.hi),
            (want.layers[0].y.lo, want.layers[0].y.hi)
        );
    });
    assert!(
        with_cached_layers(&ctx, 0, 8, |l| l.is_none()),
        "stale revision"
    );
    assert!(
        with_cached_layers(&ctx, 1, 7, |l| l.is_none()),
        "other graph"
    );
}

#[test]
fn panning_and_zooming_reuse_the_raster_until_the_view_rests() {
    let project = Project::demo();
    let ctx = egui::Context::default();
    let mut state = ViewState {
        zoom: 3.0,
        ..ViewState::default()
    };
    let counts = || COUNTS.with(std::cell::Cell::get);
    let start = counts();
    let since = |c: (usize, usize)| (c.0 - start.0, c.1 - start.1);
    let mut t = 10.0;
    timed_frame(&ctx, &project, &mut state, t, 1);
    assert_eq!(since(counts()), (1, 1));
    // Small pan steps stay inside the raster margin: nothing is redrawn.
    for _ in 0..10 {
        t += 1.0 / 60.0;
        state.pan += Vec2::new(4.0, -2.0);
        timed_frame(&ctx, &project, &mut state, t, 1);
    }
    assert_eq!(since(counts()), (1, 1), "pan");
    // Zoom steps keep the scene and the raster (drawn scaled) while the view moves...
    for _ in 0..5 {
        t += 1.0 / 60.0;
        state.zoom *= 1.05;
        timed_frame(&ctx, &project, &mut state, t, 1);
    }
    assert_eq!(since(counts()), (1, 1), "zoom");
    // ...and the full-quality scene and raster follow when it rests.
    t += 1.0;
    timed_frame(&ctx, &project, &mut state, t, 1);
    assert_eq!(since(counts()), (2, 2), "rest");
    t += 1.0;
    timed_frame(&ctx, &project, &mut state, t, 1);
    assert_eq!(since(counts()), (2, 2), "idle");
    // A data change during a zoom is drawn at once.
    t += 1.0 / 60.0;
    state.zoom *= 1.05;
    timed_frame(&ctx, &project, &mut state, t, 2);
    assert_eq!(since(counts()), (3, 3), "edit while zooming");
    // A large pan leaves the margin and redraws the raster, not the scene.
    t += 1.0;
    timed_frame(&ctx, &project, &mut state, t, 2);
    let rested = since(counts());
    t += 1.0 / 60.0;
    state.pan += Vec2::new(600.0, 0.0);
    timed_frame(&ctx, &project, &mut state, t, 2);
    assert_eq!(since(counts()), (rested.0, rested.1 + 1), "large pan");
}

#[test]
#[ignore = "benchmark"]
fn perf_hover_parts() {
    let project = crate::perf::big_project(1_000_000);
    let graph = &project.graphs[0];
    let built = Built::new(graph, &project, 2.0);
    let curves = cursor::curves(graph, &project);
    let layers = &built.scene.layers;
    let r = layers[0].rect;
    let p = Point::new(r.x0 + r.width() * 0.4, r.y0 + r.height() * 0.5);
    crate::perf::bench("part: pick", 10, |_| {
        built.pick(p, 1.0);
    });
    crate::perf::bench("part: hover_point", 10, |_| {
        cursor::hover_point(&curves, layers, 0, 0, p);
    });
    crate::perf::bench("part: snap", 10, |_| {
        cursor::snap(&curves, layers, p);
    });
    let path = built.pick(p, 1.0).unwrap_or_else(ObjectPath::root);
    println!("picked {path}");
    let id = built.index[&path];
    crate::perf::bench("part: paths_of", 10, |_| {
        paths_of(&built.scene.scene, id);
    });
    let ctx = egui::Context::default();
    crate::perf::bench("part: highlight", 10, |_| {
        let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
            highlight(
                ui.painter(),
                &built,
                &path,
                &|p: Point| Pos2::new(p.x as f32, p.y as f32),
                Color32::RED,
            );
        });
    });
}

/// The highlight of a dense plot is reduced per pixel column: it spans the whole curve
/// (it used to stop after the first 20,000 points) with its full height, in few points.
#[test]
fn highlight_covers_a_dense_plot_with_few_points() {
    let mut path = BezPath::new();
    let n = 200_000;
    for i in 0..n {
        let p = Point::new(
            i as f64 * 100.0 / n as f64,
            if i % 2 == 0 { 0.0 } else { 10.0 },
        );
        if i == 0 {
            path.move_to(p);
        } else {
            path.line_to(p);
        }
    }
    let lines = highlight_lines(&[path], 0.25, 0.5);
    assert_eq!(lines.len(), 1);
    let line = &lines[0];
    assert!(line.len() <= 4 * 200, "{} points", line.len());
    assert_eq!(line[0], Point::new(0.0, 0.0));
    assert!(
        (line.last().unwrap().x - 100.0).abs() < 1e-3,
        "reaches the end"
    );
    assert!(line.iter().any(|p| p.y == 10.0) && line.iter().any(|p| p.y == 0.0));
    // Sparse lines and closed symbols keep every point.
    let few = [
        Point::new(0.0, 0.0),
        Point::new(5.0, 1.0),
        Point::new(9.0, 3.0),
    ];
    assert_eq!(decimate(&few, 0.5), few);
    let mut sym = BezPath::new();
    sym.move_to((1.0, 1.0));
    sym.line_to((2.0, 1.0));
    sym.line_to((2.0, 2.0));
    sym.close_path();
    assert_eq!(highlight_lines(&[sym], 0.25, 0.5)[0].len(), 4);
}

#[test]
fn the_margin_raster_shows_the_same_pixels() {
    let project = Project::demo();
    let built = Built::new(&project.graphs[0], &project, 2.5);
    let canvas = Rect::from_min_size(Pos2::ZERO, egui::vec2(800.0, 600.0));
    let state = ViewState {
        zoom: 3.0,
        pan: Vec2::new(37.3, -21.7),
        ..ViewState::default()
    };
    let (page, k) = page_rect(canvas, &project.graphs[0], &state);
    let (region, s) = visible_region(
        page,
        canvas,
        k,
        built.page(),
        f64::from(k) * 2.0,
        MAX_TEXTURE,
    )
    .unwrap();
    let wide = with_margin(region, s, built.page(), MAX_TEXTURE);
    assert!(covers(wide, region) && wide.area() > region.area() * 1.5);
    let exact = rasterize(&built.scene.scene, region, s).unwrap();
    let big = rasterize(&built.scene.scene, wide, s).unwrap();
    let (dx, dy) = (
        ((region.x0 - wide.x0) * s).round() as u32,
        ((region.y0 - wide.y0) * s).round() as u32,
    );
    let (mut differ, mut most) = (0, 0);
    for y in 0..exact.height() {
        for x in 0..exact.width() {
            let at = |img: &RgbaImage, x: u32, y: u32| {
                let i = ((y * img.width() + x) * 4) as usize;
                img.data()[i..i + 4].to_vec()
            };
            let (a, b) = (at(&exact, x, y), at(&big, x + dx, y + dy));
            let d = a.iter().zip(&b).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
            if d > 0 {
                differ += 1;
                most = most.max(d);
            }
        }
    }
    // Anti-aliasing may round differently at another raster origin: by one level at most.
    let n = exact.width() * exact.height();
    assert!(
        most <= 1 && differ * 1000 < n,
        "{differ} of {n} pixels differ, by {most}"
    );
}

/// What a headless frame shows besides the project: selection, held modifiers and the
/// project revision.
#[derive(Default)]
struct FrameInput {
    selection: Option<ObjectPath>,
    modifiers: Modifiers,
    revision: u64,
}

/// Runs one headless frame; returns the events and the canvas rect.
fn frame(
    ctx: &egui::Context,
    project: &Project,
    state: &mut ViewState,
    events: Vec<Event>,
    extra: &FrameInput,
) -> (Vec<ViewEvent>, Rect) {
    let mut out = Vec::new();
    let mut canvas = Rect::NOTHING;
    let mut all = vec![Event::ModifiersChanged(extra.modifiers)];
    all.extend(events);
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(800.0, 600.0))),
        events: all,
        ..Default::default()
    };
    let mut full = ctx.run_ui(input, |ui| {
        canvas = ui.available_rect_before_wrap();
        out = show(
            ui,
            &project.graphs[0],
            0,
            project,
            extra.revision,
            state,
            extra.selection.as_ref(),
            &mut |_, _| {},
        );
    });
    full.textures_delta.clear();
    (out, canvas)
}

fn button(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    }
}

/// Applies the annotation events of the view to `s` as the app does.
fn apply(s: &mut novaplot_session::Session, events: &[ViewEvent]) {
    for e in events {
        match e {
            ViewEvent::Select(p) => s.select(0, p.clone()).unwrap(),
            ViewEvent::AddAnnotation(a) => {
                s.add_annotation(0, a.clone()).unwrap();
            }
            ViewEvent::SetAnnotation {
                index,
                annotation,
                merge,
            } => s
                .replace_annotation(0, *index, annotation.clone(), Some(merge))
                .unwrap(),
            ViewEvent::AnnotatePoint { layer, plot, row } => {
                s.annotate_point(0, *layer, *plot, *row, None).unwrap();
            }
            ViewEvent::Set {
                path,
                key,
                value,
                merge,
                ..
            } => s
                .set_property(0, path, key, value.clone(), Some(merge))
                .unwrap(),
            _ => {}
        }
    }
}

/// Shift+drags from `from` by `by` (screen points) and applies the events to `s`.
fn shift_drag(
    v: &mut View,
    s: &mut novaplot_session::Session,
    from: Pos2,
    by: Vec2,
) -> Vec<ViewEvent> {
    v.sync(s);
    v.input.modifiers = Modifiers::SHIFT;
    let ev = v.drag(from, by);
    v.input.modifiers = Modifiers::NONE;
    apply(s, &ev);
    v.sync(s);
    ev
}

/// `left`, `top` of layer `li` in `s`.
fn layer_pos(s: &novaplot_session::Session, li: usize) -> (f64, f64) {
    let l = &s.project.graphs[0].layers[li];
    (l.left, l.top)
}

#[test]
fn shift_drag_moves_layers() {
    let mut project = Project::demo();
    let g = &mut project.graphs[0];
    let inset = g
        .add_layer(novaplot_plot::NewLayer::Inset { host: 0 })
        .unwrap();
    let right = g
        .add_layer(novaplot_plot::NewLayer::RightY { host: 0 })
        .unwrap();
    let mut s = novaplot_session::Session::new(project.clone());
    let mut v = View::with(project);
    // Exact movements: no snapping to the other parts (tested in `snap`).
    super::snap::set_snap_parts(&v.ctx, false);
    let by = Vec2::new(40.0, 20.0);
    let (dx, dy) = (
        f64::from(by.x / v.page.width() * 100.0),
        f64::from(by.y / v.page.height() * 100.0),
    );
    let near = |a: (f64, f64), b: (f64, f64)| (a.0 - b.0).abs() < 1e-3 && (a.1 - b.1).abs() < 1e-3;

    // Empty plot area (bottom right, outside the inset): the layer moves, its overlay too.
    let r = v.built.layers[0].rect;
    let empty = v.screen(Point::new(r.x0 + r.width() * 0.6, r.y0 + r.height() * 0.85));
    let (l0, i0) = (layer_pos(&s, 0), layer_pos(&s, inset));
    let ev = shift_drag(&mut v, &mut s, empty, by);
    assert!(
        ev.iter().all(|e| !matches!(
            e,
            ViewEvent::Set {
                key: "min" | "max",
                ..
            }
        )),
        "no pan"
    );
    assert!(
        near(layer_pos(&s, 0), (l0.0 + dx, l0.1 + dy)),
        "{:?}",
        layer_pos(&s, 0)
    );
    assert_eq!(layer_pos(&s, inset), i0, "other layers stay");
    assert_eq!(
        v.built.layers[right].rect, v.built.layers[0].rect,
        "overlay follows"
    );

    // One undo step per drag.
    s.execute("edit.undo").unwrap();
    assert_eq!(layer_pos(&s, 0), l0);
    s.execute("edit.redo").unwrap();

    // On a curve: the layer moves instead of picking the plot up.
    let l1 = layer_pos(&s, 0);
    v.sync(&s);
    let curve = row_point(&v, 0, 1, 40);
    shift_drag(&mut v, &mut s, curve, by);
    assert!(near(layer_pos(&s, 0), (l1.0 + dx, l1.1 + dy)));
    assert!(dnd::payload(&v.ctx).is_none(), "no plot drag");

    // On the inset: only the inset moves.
    let l2 = layer_pos(&s, 0);
    let centre = v.screen(v.built.layers[inset].rect.center());
    shift_drag(&mut v, &mut s, centre, by);
    assert!(near(layer_pos(&s, inset), (i0.0 + dx, i0.1 + dy)));
    assert_eq!(layer_pos(&s, 0), l2);

    // Dragging far stays on the page.
    let centre = v.screen(v.built.layers[inset].rect.center());
    shift_drag(&mut v, &mut s, centre, Vec2::new(5000.0, -5000.0));
    let l = &s.project.graphs[0].layers[inset];
    assert!(
        (l.left + l.width - 100.0).abs() < 1e-9 && l.top == 0.0,
        "{l:?}"
    );
}

#[test]
fn a_drag_in_progress_stops_when_the_graph_structure_changes() {
    let mut project = Project::demo();
    let g = &mut project.graphs[0];
    for _ in 0..2 {
        g.add_layer(novaplot_plot::NewLayer::Inset { host: 0 })
            .unwrap();
    }
    // The insets apart, so the drag grabs inset 1.
    (g.layers[2].left, g.layers[2].top) = (12.0, 60.0);
    let mut v = View::with(project);
    v.input.modifiers = Modifiers::SHIFT;
    let from = v.screen(v.built.layers[1].rect.center());
    let by = Vec2::new(30.0, 10.0);
    let started = v.run(vec![
        vec![Event::PointerMoved(from)],
        vec![button(from, true)],
        vec![Event::PointerMoved(from + by * 0.5)],
    ]);
    let moves = |ev: &[ViewEvent], layer: &str| {
        ev.iter().any(
            |e| matches!(e, ViewEvent::Set { path, key: "left", .. } if path.to_string() == layer),
        )
    };
    assert!(moves(&started, "layer:1"), "the drag moves inset 1");
    // Layer 0 is deleted mid-drag (undo, a script): "layer:1" is now the other inset.
    v.project.graphs[0].layers.remove(0);
    v.input.revision += 1;
    let rest = v.run(vec![
        vec![Event::PointerMoved(from + by)],
        vec![button(from + by, false)],
    ]);
    assert!(!moves(&rest, "layer:1"), "{rest:?}");
}

#[test]
fn half_drawn_annotation_and_zoom_box_drop_when_layers_change() {
    let mut project = Project::demo();
    project.graphs[0]
        .add_layer(novaplot_plot::NewLayer::Inset { host: 0 })
        .unwrap();
    let mut v = View::with(project);
    let start = Placed {
        pt: Point::new(10.0, 10.0),
        anchor: novaplot_plot::AnchorPoint::page(5.0, 5.0),
        snapped: false,
    };
    v.state.zoom_from = Some((1, Point::new(10.0, 10.0)));
    v.state.drawing = Some(start.clone());
    v.run(vec![vec![]]);
    assert!(v.state.zoom_from.is_some() && v.state.drawing.is_some());
    // A property edit keeps them.
    v.project.graphs[0].layers[1].clip = !v.project.graphs[0].layers[1].clip;
    v.run(vec![vec![]]);
    assert!(v.state.zoom_from.is_some() && v.state.drawing.is_some());
    // The inset is deleted (undo, a script): the zoom box would zoom a missing layer.
    v.project.graphs[0].layers.remove(1);
    v.run(vec![vec![]]);
    assert_eq!(v.state.zoom_from, None);
    assert_eq!(v.state.drawing, None);
}

#[test]
fn plain_drag_still_pans_and_corner_handles_resize() {
    let mut s = novaplot_session::Session::new(Project::demo());
    let mut v = View::new();
    let r = v.built.layers[0].rect;
    let empty = v.screen(Point::new(r.x0 + r.width() * 0.6, r.y0 + r.height() * 0.85));
    let ev = v.drag(empty, Vec2::new(40.0, 20.0));
    assert!(ev.iter().any(|e| matches!(
        e,
        ViewEvent::Set {
            key: "min",
            label: "Pan",
            ..
        }
    )));
    assert!(
        ev.iter()
            .all(|e| !matches!(e, ViewEvent::Set { key: "left", .. }))
    );

    // Selected layer: dragging its bottom-right corner resizes it; Shift keeps the ratio.
    s.select(0, ObjectPath::parse("layer:0")).unwrap();
    v.sync(&s);
    let l0 = s.project.graphs[0].layers[0].clone();
    let corner = v.screen(Point::new(r.x1, r.y1));
    apply(&mut s, &v.drag(corner, Vec2::new(-30.0, -10.0)));
    let l = &s.project.graphs[0].layers[0];
    assert_eq!((l.left, l.top), (l0.left, l0.top), "top-left corner stays");
    assert!(l.width < l0.width && l.height < l0.height);
    s.execute("edit.undo").unwrap();
    assert_eq!(s.project.graphs[0].layers[0].width, l0.width);

    v.sync(&s);
    v.input.modifiers = Modifiers::SHIFT;
    apply(&mut s, &v.drag(corner, Vec2::new(-30.0, -10.0)));
    let l = &s.project.graphs[0].layers[0];
    assert!(
        (l.width / l.height - l0.width / l0.height).abs() < 1e-9,
        "aspect kept"
    );
}

#[test]
fn layer_rect_clamps_to_the_page() {
    let page = Rect::from_min_size(Pos2::ZERO, Vec2::new(100.0, 100.0));
    let r = [10.0, 20.0, 50.0, 40.0];
    assert_eq!(
        layer_rect(r, None, Vec2::new(5.0, -5.0), page, false),
        [15.0, 15.0, 50.0, 40.0]
    );
    assert_eq!(
        layer_rect(r, None, Vec2::new(-90.0, 90.0), page, false),
        [0.0, 60.0, 50.0, 40.0]
    );
    // Top-left corner: the bottom-right corner stays, the size is at least the minimum.
    assert_eq!(
        layer_rect(r, Some((false, false)), Vec2::new(80.0, 0.0), page, false),
        [58.0, 20.0, MIN_LAYER_SIZE, 40.0]
    );
    assert_eq!(
        layer_rect(r, Some((true, true)), Vec2::new(100.0, 100.0), page, false),
        [10.0, 20.0, 90.0, 80.0]
    );
}

/// Draws with `tool` from `from` by `by` (screen points), applies the result to `s`.
fn draw(
    v: &mut View,
    s: &mut novaplot_session::Session,
    tool: Tool,
    from: Pos2,
    by: Vec2,
) -> Vec<ViewEvent> {
    v.state.set_tool(tool);
    let ev = v.drag(from, by);
    apply(s, &ev);
    v.sync(s);
    ev
}

#[test]
fn drawing_an_arrow_snaps_to_data_and_selects_it() {
    let mut s = novaplot_session::Session::new(Project::demo());
    let mut v = View::new();
    let r = v.built.layers[0].rect;
    let empty = v.screen(Point::new(r.x0 + r.width() * 0.7, r.y0 + r.height() * 0.8));
    // Released 2 px off a data point: that end snaps onto it.
    let target = row_point(&v, 0, 1, 40);
    let ev = draw(
        &mut v,
        &mut s,
        Tool::Arrow,
        empty,
        target + Vec2::new(2.0, 1.0) - empty,
    );
    assert!(
        ev.iter().any(|e| matches!(e, ViewEvent::AddAnnotation(_))),
        "{ev:?}"
    );
    let a = &s.project.graphs[0].shapes[0];
    assert_eq!(a.kind, AnnotationKind::Arrow);
    assert_eq!(a.start.coords, Coords::Page, "free start");
    assert_eq!(a.end.coords, Coords::Data, "snapped end");
    assert_eq!((a.end.x, a.end.y), s.point_value(0, 0, 1, 40).unwrap());
    assert_eq!(s.selection, ObjectPath::parse("shape:0"));
    assert_eq!(v.state.tool, Tool::Select, "back to selection");

    // Alt: free on the page.
    v.input.modifiers = Modifiers::ALT;
    draw(&mut v, &mut s, Tool::Line, empty, target - empty);
    v.input.modifiers = Modifiers::NONE;
    let a = &s.project.graphs[0].shapes[1];
    assert_eq!((a.start.coords, a.end.coords), (Coords::Page, Coords::Page));

    // Undo removes the drawn shapes one by one.
    s.execute("edit.undo").unwrap();
    s.execute("edit.undo").unwrap();
    assert!(s.project.graphs[0].shapes.is_empty());
}

/// `(min, max)` of axis `side` of layer `li` in `s`.
fn range(s: &novaplot_session::Session, li: usize, side: AxisSide) -> (f64, f64) {
    let a = s.project.graphs[0].layers[li].axes.get(side);
    (a.min.unwrap(), a.max.unwrap())
}

#[test]
fn zoom_tool_zooms_to_the_box_and_by_clicks() {
    let mut project = Project::demo();
    let right = project.graphs[0]
        .add_layer(novaplot_plot::NewLayer::RightY { host: 0 })
        .unwrap();
    let mut s = novaplot_session::Session::new(project.clone());
    let mut v = View::with(project);
    let near = |a: f64, b: f64| (a - b).abs() <= 1e-6 * (1.0 + b.abs());
    let g = v.built.layers[0].clone();
    let gr = v.built.layers[right].clone();
    let (p0, p1) = (
        Point::new(
            g.rect.x0 + g.rect.width() * 0.2,
            g.rect.y0 + g.rect.height() * 0.3,
        ),
        Point::new(
            g.rect.x0 + g.rect.width() * 0.6,
            g.rect.y0 + g.rect.height() * 0.7,
        ),
    );
    let (a, b) = (v.screen(p0), v.screen(p1));
    // The box in data units, read off the drawn (screen-rounded) points.
    let to_pt = |q: Pos2| {
        Point::new(
            f64::from((q.x - v.page.min.x) / v.k),
            f64::from((q.y - v.page.min.y) / v.k),
        )
    };
    let (q0, q1) = (to_pt(a), to_pt(b));
    let undo_before = s.history.undo_label().map(|l| l.to_string());

    // Box: X and both Y axes (double-Y) zoom to it, one undo step.
    let ev = draw(&mut v, &mut s, Tool::Zoom, a, b - a);
    assert!(!ev.is_empty());
    assert_eq!(v.state.tool, Tool::Zoom, "the tool stays");
    let (x0, x1) = range(&s, 0, AxisSide::Bottom);
    assert!(
        near(x0, g.x.from_pt(q0.x)) && near(x1, g.x.from_pt(q1.x)),
        "{x0} {x1}"
    );
    let (y0, y1) = range(&s, 0, AxisSide::Left);
    let (ylo, yhi) = (g.y.from_pt(q1.y), g.y.from_pt(q0.y));
    assert!(
        near(y0, ylo.min(yhi)) && near(y1, ylo.max(yhi)),
        "{y0} {y1}"
    );
    assert_ne!(gr.y_axis, g.y_axis);
    let (r0, r1) = range(&s, gr.y_axis.0, gr.y_axis.1);
    let (rlo, rhi) = (gr.y.from_pt(q1.y), gr.y.from_pt(q0.y));
    assert!(
        near(r0, rlo.min(rhi)) && near(r1, rlo.max(rhi)),
        "{r0} {r1}"
    );
    s.execute("edit.undo").unwrap();
    assert_eq!(
        s.history.undo_label().map(|l| l.to_string()),
        undo_before,
        "one undo step"
    );
    v.sync(&s);

    // A flat box zooms only X.
    let y_before = s.project.graphs[0].layers[0]
        .axes
        .get(AxisSide::Left)
        .clone();
    draw(&mut v, &mut s, Tool::Zoom, a, Vec2::new(b.x - a.x, 2.0));
    assert_eq!(
        s.project.graphs[0].layers[0].axes.get(AxisSide::Left),
        &y_before
    );
    assert!(
        s.project.graphs[0].layers[0]
            .axes
            .get(AxisSide::Bottom)
            .max
            .is_some()
    );
    s.execute("edit.undo").unwrap();
    v.sync(&s);

    // Click: 2× in around the point; Alt+click: 2× out.
    let span = |s: &novaplot_session::Session| {
        let (a, b) = range(s, 0, AxisSide::Bottom);
        b - a
    };
    let full = g.x.hi - g.x.lo;
    let centre = v.screen(g.rect.center());
    apply(&mut s, &v.click(centre));
    assert!(near(span(&s), full * 0.5), "{}", span(&s));
    v.sync(&s);
    v.input.modifiers = Modifiers::ALT;
    apply(&mut s, &v.click(centre));
    v.input.modifiers = Modifiers::NONE;
    assert!(near(span(&s), full), "{}", span(&s));
    s.execute("edit.undo").unwrap();
    assert!(near(span(&s), full * 0.5), "each click is one undo step");

    // Esc leaves the tool.
    v.run(vec![vec![key(egui::Key::Escape, Modifiers::NONE)]]);
    assert_eq!(v.state.tool, Tool::Select);
}

#[test]
fn shift_constrains_and_escape_leaves_the_tool() {
    let mut s = novaplot_session::Session::new(Project::demo());
    let mut v = View::new();
    let r = v.built.layers[0].rect;
    let from = v.screen(Point::new(r.x0 + r.width() * 0.6, r.y0 + r.height() * 0.85));
    v.input.modifiers = Modifiers::SHIFT;
    draw(
        &mut v,
        &mut s,
        Tool::Rectangle,
        from,
        Vec2::new(60.0, -25.0),
    );
    v.input.modifiers = Modifiers::NONE;
    let g = &v.built;
    let page = kurbo::Rect::new(0.0, 0.0, g.scene.width_pt, g.scene.height_pt);
    let a = &s.project.graphs[0].shapes[0];
    let p0 = resolve_point(&a.start, page, &g.layers, None).unwrap();
    let p1 = resolve_point(&a.end, page, &g.layers, Some(p0)).unwrap();
    assert!(
        ((p1.x - p0.x).abs() - (p1.y - p0.y).abs()).abs() < 1e-6,
        "square"
    );

    v.state.set_tool(Tool::Ellipse);
    v.run(vec![vec![key(egui::Key::Escape, Modifiers::NONE)]]);
    assert_eq!(v.state.tool, Tool::Select);
    // A tool turns the data reader off.
    v.state.cursor.toggle(CursorMode::Reader);
    v.state.set_tool(Tool::Arrow);
    assert_eq!(v.state.cursor.mode, CursorMode::Off);
}

#[test]
fn dragging_moves_and_reshapes_the_selected_annotation() {
    let mut s = novaplot_session::Session::new(Project::demo());
    let (a, b) = (
        s.point_value(0, 0, 1, 20).unwrap(),
        s.point_value(0, 0, 1, 60).unwrap(),
    );
    s.add_dimension(0, 0, a, b).unwrap();
    let mut v = View::new();
    v.sync(&s);
    let handle = |v: &View, end: bool| {
        let g = &v.built.layers[0];
        let (x, y) = if end { b } else { a };
        v.screen(g.to_page(x, y))
    };
    // Drag the whole line by its middle: both ends stay data points, shifted.
    let mid = handle(&v, false) + (handle(&v, true) - handle(&v, false)) * 0.5;
    let ev = v.drag(mid, Vec2::new(20.0, 0.0));
    apply(&mut s, &ev);
    let d = &s.project.graphs[0].shapes[0];
    assert_eq!((d.start.coords, d.end.coords), (Coords::Data, Coords::Data));
    assert!(d.start.x > a.0 && (d.start.y - a.1).abs() < 1e-6, "{d:?}");
    v.sync(&s);

    // Drag the end handle near another data point: it snaps onto it.
    let from = v.screen(v.built.layers[0].to_page(
        s.project.graphs[0].shapes[0].end.x,
        s.project.graphs[0].shapes[0].end.y,
    ));
    let target = row_point(&v, 0, 1, 80);
    let ev = v.drag(from, target + Vec2::new(1.5, -1.0) - from);
    apply(&mut s, &ev);
    let d = &s.project.graphs[0].shapes[0];
    assert_eq!((d.end.x, d.end.y), s.point_value(0, 0, 1, 80).unwrap());
    assert!(d.start.x > a.0, "start unchanged by reshaping");

    // Each drag is one undo step.
    s.execute("edit.undo").unwrap();
    assert!(s.project.graphs[0].shapes[0].end.x != s.point_value(0, 0, 1, 80).unwrap().0);
    s.execute("edit.undo").unwrap();
    assert_eq!(s.project.graphs[0].shapes[0].start.x, a.0);
}

#[test]
fn text_tool_click_labels_a_point_and_reader_menu_annotates() {
    let mut s = novaplot_session::Session::new(Project::demo());
    let mut v = View::new();
    v.state.set_tool(Tool::Text);
    let p = row_point(&v, 0, 1, 40) + Vec2::new(1.0, 1.0);
    let ev = v.click(p);
    apply(&mut s, &ev);
    let a = &s.project.graphs[0].shapes[0];
    assert_eq!(a.kind, AnnotationKind::Callout);
    assert_eq!((a.start.x, a.start.y), s.point_value(0, 0, 1, 40).unwrap());
    assert_eq!(a.end.coords, Coords::Offset);

    // Right-click in the data reader remembers the point for "Annotate this point".
    v.sync(&s);
    v.state.cursor.toggle(CursorMode::Reader);
    let p = row_point(&v, 0, 1, 60);
    v.run(vec![
        vec![Event::PointerMoved(p)],
        vec![Event::PointerButton {
            pos: p,
            button: PointerButton::Secondary,
            pressed: true,
            modifiers: Modifiers::NONE,
        }],
        vec![Event::PointerButton {
            pos: p,
            button: PointerButton::Secondary,
            pressed: false,
            modifiers: Modifiers::NONE,
        }],
    ]);
    assert_eq!(v.state.menu_point, Some((0, 1, 60)));
}

/// A view of the demo project: context, state, scene and page-point → screen mapping.
struct View {
    ctx: egui::Context,
    project: Project,
    state: ViewState,
    built: BuiltScene,
    page: Rect,
    k: f32,
    input: FrameInput,
}

impl View {
    fn new() -> Self {
        Self::with(Project::demo())
    }

    fn with(project: Project) -> Self {
        let ctx = egui::Context::default();
        let mut state = ViewState::default();
        let input = FrameInput {
            revision: 1,
            ..FrameInput::default()
        };
        let (_, canvas) = frame(&ctx, &project, &mut state, vec![], &input);
        let (page, k) = page_rect(canvas, &project.graphs[0], &state);
        let built = build_scene(&project.graphs[0], &project, &SceneOptions::default());
        Self {
            ctx,
            project,
            state,
            built,
            page,
            k,
            input,
        }
    }

    /// Shows the project and selection of `s` (after applying events to it).
    fn sync(&mut self, s: &novaplot_session::Session) {
        self.project = s.project.clone();
        self.input.selection = Some(s.selection.clone());
        self.input.revision += 1;
        self.built = build_scene(
            &self.project.graphs[0],
            &self.project,
            &SceneOptions::default(),
        );
    }

    fn screen(&self, p: Point) -> Pos2 {
        Pos2::new(
            self.page.min.x + p.x as f32 * self.k,
            self.page.min.y + p.y as f32 * self.k,
        )
    }

    fn run(&mut self, steps: Vec<Vec<Event>>) -> Vec<ViewEvent> {
        let mut out = Vec::new();
        for events in steps {
            out.extend(
                frame(
                    &self.ctx,
                    &self.project,
                    &mut self.state,
                    events,
                    &self.input,
                )
                .0,
            );
        }
        out
    }

    fn click(&mut self, pos: Pos2) -> Vec<ViewEvent> {
        self.run(vec![
            vec![Event::PointerMoved(pos)],
            vec![button(pos, true)],
            vec![button(pos, false)],
        ])
    }

    fn drag(&mut self, from: Pos2, by: Vec2) -> Vec<ViewEvent> {
        self.run(vec![
            vec![Event::PointerMoved(from)],
            vec![button(from, true)],
            vec![Event::PointerMoved(from + by * 0.5)],
            vec![Event::PointerMoved(from + by)],
            vec![button(from + by, false)],
        ])
    }

    /// Screen position of data point `i` of plot `plot` in layer 0.
    fn data_point(&self, plot: usize, i: usize) -> Pos2 {
        let p = &self.project.graphs[0].layers[0].plots[plot];
        let col = |c: &str| self.project.column(&p.source, c).unwrap().analysis_values()[i];
        let g = &self.built.layers[0];
        self.screen(Point::new(
            g.x.to_pt(col(&p.x_column)),
            g.y.to_pt(col(&p.y_column)),
        ))
    }

    fn id(&self, path: &str) -> ObjectId {
        let i = self
            .built
            .ids
            .iter()
            .position(|p| *p == ObjectPath::parse(path));
        ObjectId(i.unwrap_or_else(|| panic!("{path} not drawn")) as u64)
    }

    fn centre_of(&self, path: &str) -> Pos2 {
        let r = bounds_of(&self.built.scene, self.id(path)).unwrap();
        self.screen(r.center())
    }

    /// A point of the plot area of layer 0 with no data and outside the legend (which the
    /// default position "Best" puts into the emptiest corner): near the bottom right, else
    /// higher up on the right.
    fn empty_spot(&self) -> Pos2 {
        let r = self.built.layers[0].rect;
        let legend = bounds_of(&self.built.scene, self.id("layer:0/legend"));
        [(0.9, 0.9), (0.9, 0.6), (0.6, 0.9)]
            .iter()
            .map(|&(fx, fy)| Point::new(r.x0 + r.width() * fx, r.y0 + r.height() * fy))
            .find(|p| legend.is_none_or(|l| !l.inflate(4.0, 4.0).contains(*p)))
            .map(|p| self.screen(p))
            .expect("an empty spot")
    }
}

fn select(path: &str) -> ViewEvent {
    ViewEvent::Select(ObjectPath::parse(path))
}

#[test]
fn click_selects_plots_by_their_data() {
    let mut v = View::new();
    // Line plot between two samples of the scatter plot.
    let p = v.data_point(0, 26);
    assert_eq!(v.click(p), vec![select("layer:0/plot:0")]);
    // A sample of the scatter plot (drawn on top of the line).
    let p = v.data_point(1, 40);
    assert_eq!(v.click(p), vec![select("layer:0/plot:1")]);
}

#[test]
fn click_selects_title_labels_layer_and_page() {
    let mut v = View::new();
    let title = v.centre_of("title");
    assert_eq!(v.click(title), vec![select("title")]);

    // The first glyph run of the bottom tick labels.
    let id = v.id("layer:0/axes/bottom/labels");
    let run = v
        .built
        .scene
        .items
        .iter()
        .find_map(|p| match p {
            Primitive::FillPath(f) if f.id == Some(id) => Some(f.path.clone()),
            _ => None,
        })
        .unwrap();
    let pos = v.screen(kurbo::Shape::bounding_box(&run).center());
    assert_eq!(v.click(pos), vec![select("layer:0/axes/bottom/labels")]);

    // Empty plot area (the signal has decayed on the right), away from the legend.
    let empty = v.empty_spot();
    assert_eq!(v.click(empty), vec![select("layer:0")]);

    let corner = v.screen(Point::new(3.0, 3.0));
    assert_eq!(v.click(corner), vec![select("page")]);
}

#[test]
fn double_click_opens_the_format_popup() {
    use crate::format_popup::FormatPopup;
    let mut v = View::new();
    let double = |v: &mut View, pos: Pos2| {
        let mut steps = vec![vec![Event::PointerMoved(pos)]];
        for _ in 0..2 {
            steps.push(vec![button(pos, true)]);
            steps.push(vec![button(pos, false)]);
        }
        v.run(steps)
    };
    let id = v.id("layer:0/axes/bottom/labels");
    let run = v
        .built
        .scene
        .items
        .iter()
        .find_map(|p| match p {
            Primitive::FillPath(f) if f.id == Some(id) => Some(f.path.clone()),
            _ => None,
        })
        .unwrap();
    let pos = v.screen(kurbo::Shape::bounding_box(&run).center());
    let ev = double(&mut v, pos);
    let labels = ObjectPath::parse("layer:0/axes/bottom/labels");
    assert_eq!(ev.last(), Some(&ViewEvent::Format(labels.clone(), pos)));

    let graph = &v.project.graphs[0];
    let mut popup = FormatPopup::default();
    popup.open(graph, labels.clone(), pos);
    let l = crate::format_popup::layout(&labels);
    assert_eq!(l.owner, ObjectPath::parse("layer:0/axes/bottom"));
    assert_eq!(l.sections[popup.section].label, "Labels");

    // A fresh view, so the clicks do not count as a triple click.
    let mut v = View::new();
    let title = v.centre_of("title");
    // The title is edited in place (QOL-54) instead; the popup still focuses its text.
    let ev = double(&mut v, title);
    assert_eq!(ev.last(), Some(&select("title")));
    assert!(v.state.editing.is_some());
    popup.open(&v.project.graphs[0], ObjectPath::parse("title"), title);
    assert_eq!(popup.focus_key, Some("text"));
}

#[test]
fn dragging_pans_the_layer_and_moves_the_legend() {
    let mut v = View::new();
    let empty = v.empty_spot();
    let ev = v.drag(empty, Vec2::new(40.0, 20.0));
    let keys: Vec<(String, &str)> = ev
        .iter()
        .filter_map(|e| match e {
            ViewEvent::Set { path, key, .. } => Some((path.to_string(), *key)),
            _ => None,
        })
        .collect();
    assert!(
        keys.contains(&("layer:0/axes/bottom".into(), "min")),
        "{ev:?}"
    );
    assert!(
        keys.contains(&("layer:0/axes/left".into(), "max")),
        "{ev:?}"
    );
    // Dragging right moves the visible range left.
    let x_min = ev.iter().rev().find_map(|e| match e {
        ViewEvent::Set {
            path,
            key: "min",
            value: Value::Float(v),
            ..
        } if path.to_string() == "layer:0/axes/bottom" => Some(*v),
        _ => None,
    });
    assert!(x_min.unwrap() < v.built.layers[0].x.lo);

    let legend = v.centre_of("layer:0/legend");
    let ev = v.drag(legend, Vec2::new(-30.0, 10.0));
    assert!(
        ev.iter().any(|e| matches!(
            e,
            ViewEvent::Set { path, key: "offset_x", value: Value::Float(x), .. }
                if path.to_string() == "layer:0/legend" && *x < 0.0
        )),
        "{ev:?}"
    );
}

/// On a double-Y area, panning moves the shared X once and both Y axes.
#[test]
fn panning_a_double_y_area_moves_both_y_axes() {
    let mut project = Project::demo();
    let g = &mut project.graphs[0];
    let r = g
        .add_layer(novaplot_plot::NewLayer::RightY { host: 0 })
        .unwrap();
    let p = g.layers[0].plots.pop().unwrap();
    g.layers[r].plots.push(p);
    let mut v = View::with(project);
    let rect = v.built.layers[0].rect;
    let empty = v.screen(Point::new(rect.x0 + rect.width() * 0.5, rect.y0 + 4.0));
    let ev = v.drag(empty, Vec2::new(40.0, 20.0));
    let set: Vec<String> = ev
        .iter()
        .filter_map(|e| match e {
            ViewEvent::Set {
                path, key: "min", ..
            } => Some(path.to_string()),
            _ => None,
        })
        .collect();
    let count = |p: &str| set.iter().filter(|s| *s == p).count();
    assert!(count("layer:0/axes/bottom") >= 1, "{set:?}");
    assert_eq!(count("layer:1/axes/bottom"), 0, "X is linked: {set:?}");
    assert!(
        count("layer:0/axes/left") >= 1 && count("layer:1/axes/right") >= 1,
        "{set:?}"
    );
}

/// Regression: wheel zoom, pan, click and box zoom wrote ranges low end first, so an axis
/// reversed by From > To silently turned back. The direction is kept, the value under the
/// pointer stays under it on zoom and follows it on pan; also with the Reverse flag, on a
/// normal axis and on a log axis.
#[test]
fn pan_and_zoom_keep_the_axis_direction() {
    // (From > To on X, Reverse flag on Y, log X)
    for (flip_x, reverse_y, log_x) in [
        (true, false, false),
        (false, true, false),
        (true, true, false),
        (false, false, false),
        (true, false, true),
    ] {
        let mut project = Project::demo();
        let auto = build_scene(&project.graphs[0], &project, &SceneOptions::default());
        let (lo, hi) = (auto.layers[0].x.lo, auto.layers[0].x.hi);
        let axes = &mut project.graphs[0].layers[0].axes;
        if log_x {
            axes.bottom.scale = novaplot_plot::Scale::Log10;
            (axes.bottom.min, axes.bottom.max) = (Some(100.0), Some(1.0));
        } else if flip_x {
            (axes.bottom.min, axes.bottom.max) = (Some(hi), Some(lo));
        }
        axes.left.reverse = reverse_y;
        let case = format!("flip_x {flip_x}, reverse_y {reverse_y}, log_x {log_x}");
        let x_down = flip_x || log_x;
        let mut s = novaplot_session::Session::new(project.clone());
        let mut v = View::with(project);
        let r = v.built.layers[0].rect;
        let at = Point::new(r.x0 + r.width() * 0.3, r.y0 + r.height() * 0.6);
        let pos = v.screen(at);
        let data = |v: &View, p: Point| v.built.layers[0].to_data(p);
        let near = |a: (f64, f64), b: (f64, f64)| {
            let n = |a: f64, b: f64| (a - b).abs() <= 1e-3 * (1.0 + b.abs());
            n(a.0, b.0) && n(a.1, b.1)
        };
        let check = |s: &novaplot_session::Session, what: &str| {
            let a = &s.project.graphs[0].layers[0].axes;
            let (x0, x1) = (a.bottom.min.unwrap(), a.bottom.max.unwrap());
            let (y0, y1) = (a.left.min.unwrap(), a.left.max.unwrap());
            assert_eq!(x0 > x1, x_down, "{what}, {case}: X {x0}..{x1}");
            assert!(y0 < y1, "{what}, {case}: Y {y0}..{y1}");
            assert_eq!(a.left.reverse, reverse_y);
        };

        // Ctrl/⌘ + wheel zoom: the value under the pointer stays there.
        let before = data(&v, at);
        let wheel = Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: Vec2::new(0.0, 40.0),
            modifiers: Modifiers::COMMAND,
            phase: egui::TouchPhase::Move,
        };
        v.input.modifiers = Modifiers::COMMAND;
        let mut ev = v.run(vec![vec![Event::PointerMoved(pos)], vec![wheel]]);
        assert!(!ev.is_empty(), "{case}");
        // Smooth scrolling spreads the wheel over later frames.
        for _ in 0..200 {
            let more = v.run(vec![vec![]]);
            if more.is_empty() {
                break;
            }
            ev.extend(more);
        }
        v.input.modifiers = Modifiers::NONE;
        apply(&mut s, &ev);
        v.sync(&s);
        check(&s, "wheel");
        assert!(near(data(&v, at), before), "wheel, {case}");
        let span = |v: &View| (v.built.layers[0].x.hi - v.built.layers[0].x.lo).abs();
        let zoomed = span(&v);

        // Pan: the value under the pointer follows it.
        let by = Vec2::new(40.0, -20.0);
        let before = data(&v, at);
        let ev = v.drag(pos, by);
        assert!(!ev.is_empty(), "{case}");
        apply(&mut s, &ev);
        v.sync(&s);
        check(&s, "pan");
        let moved = Point::new(at.x + f64::from(by.x / v.k), at.y + f64::from(by.y / v.k));
        assert!(
            near(data(&v, moved), before),
            "pan, {case}: {:?} {before:?}",
            data(&v, moved)
        );
        assert!(
            (span(&v) - zoomed).abs() <= 1e-6 * zoomed || log_x,
            "{case}"
        );

        // Click and box zoom with the zoom tool.
        let before = data(&v, at);
        v.state.set_tool(Tool::Zoom);
        let ev = v.click(pos);
        apply(&mut s, &ev);
        v.sync(&s);
        check(&s, "click zoom");
        assert!(near(data(&v, at), before), "click zoom, {case}");
        let ev = v.drag(pos, Vec2::new(-60.0, 40.0));
        assert!(!ev.is_empty(), "{case}");
        apply(&mut s, &ev);
        v.sync(&s);
        check(&s, "box zoom");
    }
}

fn column_c() -> Payload {
    Payload::Columns {
        book: 0,
        cols: vec![2],
    }
}

#[test]
fn drop_targets_for_columns() {
    let project = Project::demo();
    let graph = &project.graphs[0];
    let built = Built::new(graph, &project, 1.0);
    let r = built.scene.layers[0].rect;
    let none = DropInput::default();
    let target = |p| drop_target(&built, (graph, 0, &project), p, &column_c(), none).map(|t| t.0);
    let add = DropAction::AddColumns {
        graph: 0,
        layer: 0,
        book: 0,
        cols: vec![2],
    };
    assert_eq!(target(r.center()), Some(add.clone()));
    assert_eq!(
        target(Point::new(r.center().x, r.y1 + 10.0)),
        Some(DropAction::SetX {
            graph: 0,
            layer: 0,
            book: 0,
            col: 2
        })
    );
    // Empty page outside the layer: layer 0.
    assert_eq!(target(Point::new(3.0, 3.0)), Some(add));
    assert_eq!(target(Point::new(-10.0, -10.0)), None);
    let book = drop_target(
        &built,
        (graph, 0, &project),
        r.center(),
        &Payload::Workbook(0),
        none,
    );
    assert!(matches!(
        book,
        Some((
            DropAction::PlotBook {
                layer: 0,
                book: 0,
                ..
            },
            ..
        ))
    ));
}

/// SI-08: where a column lands on the axes, a curve and the legend says what it becomes.
#[test]
fn column_drop_targets_on_axes_curve_and_legend() {
    let project = Project::demo();
    let graph = &project.graphs[0];
    let built = Built::new(graph, &project, 1.0);
    let r = built.scene.layers[0].rect;
    let at = |p, input| drop_target(&built, (graph, 0, &project), p, &column_c(), input);
    let none = DropInput::default();
    let cols = vec![2];
    // Left axis band: plot on the left Y (layer 0), stated in the hint.
    let (a, _, hint) = at(Point::new(r.x0 - 10.0, r.center().y), none).unwrap();
    assert_eq!(
        a,
        DropAction::AddColumns {
            graph: 0,
            layer: 0,
            book: 0,
            cols: cols.clone()
        }
    );
    assert!(hint.contains("left Y axis"), "{hint}");
    // Right axis band without a right-Y partner: a new right Y axis on layer 0.
    let (a, _, hint) = at(Point::new(r.x1 + 10.0, r.center().y), none).unwrap();
    assert_eq!(
        a,
        DropAction::AddRightY {
            graph: 0,
            host: 0,
            book: 0,
            cols: cols.clone()
        }
    );
    assert!(hint.contains("new right Y axis"), "{hint}");
    // Top band without a top-axis partner: no target rather than a guess.
    assert_eq!(at(Point::new(r.center().x, r.y0 - 10.0), none), None);
    // Shift over the plot area: replace the Y of the selected plot; without one, nothing.
    let shift = DropInput {
        shift: true,
        ..none
    };
    let inside = Point::new(r.x0 + 2.0, r.y0 + 2.0);
    assert_eq!(at(inside, shift), None);
    let (a, _, hint) = at(
        inside,
        DropInput {
            selected: Some((0, 1)),
            ..shift
        },
    )
    .unwrap();
    assert_eq!(
        a,
        DropAction::ReplaceY {
            graph: 0,
            layer: 0,
            plot: 1,
            book: 0,
            col: 2
        }
    );
    assert!(hint.contains("instead"), "{hint}");
    // Onto a curve (a point of plot 0 within the tolerance): its Y error; Shift: X error.
    let lg = &built.scene.layers[0];
    let wb = &project.workbooks[0];
    let p0 = &graph.layers[0].plots[0];
    let value = |name: &str, row: usize| wb.column(name).unwrap().to_f64_vec()[row];
    let row = wb.rows() / 2;
    let on_curve = lg.to_page(value(&p0.x_column, row), value(&p0.y_column, row));
    let tol = DropInput { tol: 4.0, ..none };
    let (a, _, hint) = at(on_curve, tol).unwrap();
    assert!(
        matches!(
            a,
            DropAction::SetError {
                layer: 0,
                col: 2,
                axis: dnd::ErrorAxis::Y,
                ..
            }
        ),
        "{a:?}"
    );
    assert!(hint.contains("Y error"), "{hint}");
    let (a, ..) = at(on_curve, DropInput { shift: true, ..tol }).unwrap();
    assert!(
        matches!(
            a,
            DropAction::SetError {
                axis: dnd::ErrorAxis::X,
                ..
            }
        ),
        "{a:?}"
    );
    // The legend: the new plot's entry at the insertion line.
    let rows = built.legend_rows(graph, 0).unwrap();
    let (a, hint, _) = at(Point::new(rows.rect.center().x, rows.rect.y0 + 1.0), none).unwrap();
    assert!(matches!(hint, DropHint::Line(..)));
    assert_eq!(
        a,
        DropAction::InsertColumns {
            graph: 0,
            layer: 0,
            book: 0,
            cols,
            at: 0
        }
    );
}

#[test]
fn drop_targets_for_plots() {
    let project = Project::demo();
    let graph = &project.graphs[0];
    let built = Built::new(graph, &project, 1.0);
    let rows = built.legend_rows(graph, 0).unwrap();
    assert_eq!(rows.entries, [(0, 0), (0, 1), (0, 2)]);
    let first = Payload::Plot {
        graph: 0,
        layer: 0,
        plot: 0,
    };
    let x = rows.rect.center().x;
    let keys = |copy| DropInput {
        copy,
        ..DropInput::default()
    };
    let target = |y, copy| {
        drop_target(
            &built,
            (graph, 0, &project),
            Point::new(x, y),
            &first,
            keys(copy),
        )
    };
    // Below the last entry: plot 0 becomes the last one.
    let (a, hint, _) = target(rows.rect.y1 - 1.0, false).unwrap();
    assert!(matches!(hint, DropHint::Line(..)));
    assert_eq!(
        a,
        DropAction::MovePlot {
            graph: 0,
            layer: 0,
            plot: 0,
            to_graph: 0,
            to_layer: 0,
            to_index: Some(2),
            copy: false
        }
    );
    // Where it already is: nothing to do; a copy goes there.
    assert!(target(rows.rect.y0 + 1.0, false).is_none());
    assert!(matches!(
        target(rows.rect.y0 + 1.0, true),
        Some((
            DropAction::MovePlot {
                to_index: Some(0),
                copy: true,
                ..
            },
            ..
        ))
    ));
    // Onto its own layer (outside the legend): no move; from another graph: move there.
    let r = built.scene.layers[0].rect;
    let low = Point::new(r.x0 + r.width() * 0.3, r.y1 - 5.0);
    assert!(drop_target(&built, (graph, 0, &project), low, &first, keys(false)).is_none());
    assert!(matches!(
        drop_target(&built, (graph, 1, &project), low, &first, keys(false)),
        Some((
            DropAction::MovePlot {
                to_graph: 1,
                to_index: None,
                ..
            },
            ..
        ))
    ));

    // Pick-up: the selected plot by its legend row, not another row.
    let sel = ObjectPath::parse("layer:0/plot:1");
    let legend = ObjectPath::parse("layer:0/legend");
    let row = |i: f64| Point::new(x, rows.rect.y0 + rows.pad + rows.row_h * (i + 0.5));
    let source = |p| plot_drag_source(&built, graph, Some(&sel), Some(&legend), p);
    assert_eq!(source(row(1.0)), Some((0, 1)));
    assert_eq!(source(row(0.0)), None);
    assert_eq!(
        plot_drag_source(&built, graph, Some(&sel), Some(&sel), row(0.0)),
        Some((0, 1))
    );
    assert_eq!(
        plot_drag_source(&built, graph, None, Some(&legend), row(1.0)),
        None
    );
}

#[test]
fn released_column_payload_plots_or_sets_x() {
    let mut v = View::new();
    let r = v.built.layers[0].rect;
    let inside = v.screen(Point::new(r.x0 + r.width() * 0.5, r.y0 + r.height() * 0.8));
    dnd::start(&v.ctx, column_c());
    let ev = v.run(vec![
        vec![Event::PointerMoved(inside)],
        vec![button(inside, false)],
    ]);
    assert!(
        ev.contains(&ViewEvent::Drop(DropAction::AddColumns {
            graph: 0,
            layer: 0,
            book: 0,
            cols: vec![2]
        })),
        "{ev:?}"
    );
    assert!(dnd::payload(&v.ctx).is_none(), "the drop took the payload");

    let axis = v.screen(Point::new(r.center().x, r.y1 + 12.0));
    dnd::start(&v.ctx, column_c());
    let ev = v.run(vec![
        vec![Event::PointerMoved(axis)],
        vec![button(axis, false)],
    ]);
    assert!(
        ev.contains(&ViewEvent::Drop(DropAction::SetX {
            graph: 0,
            layer: 0,
            book: 0,
            col: 2
        })),
        "{ev:?}"
    );
}

#[test]
fn zoomed_view_rasterises_only_the_visible_part() {
    let project = Project::demo();
    let graph = &project.graphs[0];
    let built = Built::new(graph, &project, 2.0);
    let canvas = Rect::from_min_size(Pos2::ZERO, egui::vec2(800.0, 600.0));
    let state = ViewState {
        zoom: 20.0,
        ..ViewState::default()
    };
    let (page, k) = page_rect(canvas, graph, &state);
    let (region, s) = visible_region(
        page,
        canvas,
        k,
        built.page(),
        f64::from(k) * 2.0,
        MAX_TEXTURE,
    )
    .unwrap();
    assert!(region.width() < built.page().width() / 10.0);
    assert!(region.width() * s <= MAX_TEXTURE + 1.0 && region.height() * s <= MAX_TEXTURE + 1.0);
    let img = rasterize(&built.scene.scene, region, s).unwrap();
    assert!((f64::from(img.width()) - region.width() * s).abs() <= 1.0);
}

/// Build + raster time of the demo graph at about 1600 px width (printed; see
/// `cargo test --release -p novaplot-gui raster_time -- --nocapture`).
#[test]
fn raster_time() {
    let project = Project::demo();
    let graph = &project.graphs[0];
    let s = 1600.0 / graph.page.width_pt();
    let t = std::time::Instant::now();
    let built = Built::new(graph, &project, s);
    let t_build = t.elapsed();
    let img = rasterize(&built.scene.scene, built.page(), s).unwrap();
    let t_total = t.elapsed();
    eprintln!(
        "demo graph {}×{} px: build {:.1} ms, build+raster {:.1} ms",
        img.width(),
        img.height(),
        t_build.as_secs_f64() * 1e3,
        t_total.as_secs_f64() * 1e3
    );
    assert_eq!(img.width(), 1600);
}

fn key(key: egui::Key, modifiers: Modifiers) -> Event {
    Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    }
}

/// Screen position of row `row` of plot `plot` in layer `layer`.
fn row_point(v: &View, layer: usize, plot: usize, row: usize) -> Pos2 {
    let p = &v.project.graphs[0].layers[layer].plots[plot];
    let col = |c: &str| v.project.column(&p.source, c).unwrap().analysis_values()[row];
    let g = &v.built.layers[layer];
    v.screen(Point::new(
        g.x.to_pt(col(&p.x_column)),
        g.y.to_pt(col(&p.y_column)),
    ))
}

/// The worksheet row and (layer, plot) of cursor `k`.
fn cursor_row(v: &View, k: usize) -> Option<(usize, usize, usize)> {
    let curves = cursor::curves(&v.project.graphs[0], &v.project);
    let c = v.state.cursor.cursors[k]?;
    let r = cursor::readout(&curves, &[Some(c), None]).a?;
    Some((c.layer, c.plot, r.row))
}

/// A click in reader mode pins cursor A on the nearest data point instead of selecting.
fn reader_click(v: &mut View, pos: Pos2) -> Vec<ViewEvent> {
    v.state.cursor = CursorState::default();
    v.state.cursor.toggle(CursorMode::Reader);
    v.click(pos)
}

#[test]
fn reader_snaps_to_the_nearest_point_and_pins_a_cursor() {
    let mut v = View::new();
    let p = row_point(&v, 0, 1, 40) + Vec2::new(1.5, -1.0);
    let ev = reader_click(&mut v, p);
    assert!(ev.is_empty(), "no selection in reader mode: {ev:?}");
    assert_eq!(cursor_row(&v, 0), Some((0, 1, 40)));
    // The next click pins B.
    assert_eq!(v.state.cursor.active, 1);
    let p = row_point(&v, 0, 1, 60);
    v.click(p);
    assert_eq!(cursor_row(&v, 1), Some((0, 1, 60)));
}

#[test]
fn reader_snaps_on_a_double_y_layer_and_a_log_axis() {
    let mut project = Project::demo();
    let g = &mut project.graphs[0];
    let r = g
        .add_layer(novaplot_plot::NewLayer::RightY { host: 0 })
        .unwrap();
    let p = g.layers[0].plots.pop().unwrap();
    g.layers[r].plots.push(p);
    let mut v = View::with(project);
    // The moved plot is drawn with the right Y axis; its points are found on the shared area.
    let p = row_point(&v, r, 0, 30) + Vec2::new(0.5, 0.5);
    reader_click(&mut v, p);
    assert_eq!(cursor_row(&v, 0), Some((r, 0, 30)));

    let mut project = Project::demo();
    project.graphs[0].layers[0].axes.left.scale = novaplot_plot::Scale::Log10;
    let mut v = View::with(project);
    let rows = v.project.graphs[0].layers[0].plots[1].clone();
    let y = v
        .project
        .column(&rows.source, &rows.y_column)
        .unwrap()
        .analysis_values();
    let row = (10..y.len()).find(|&i| y[i] > 0.0).unwrap();
    let p = row_point(&v, 0, 1, row) + Vec2::new(-0.5, 0.5);
    reader_click(&mut v, p);
    assert_eq!(cursor_row(&v, 0), Some((0, 1, row)));
}

#[test]
fn arrow_keys_move_the_active_cursor_by_one_point() {
    let mut v = View::new();
    v.state.cursor.toggle(CursorMode::Cursors);
    v.run(vec![vec![]]);
    let a = v.state.cursor.cursors[0].expect("cursor A placed");
    let b = v.state.cursor.cursors[1].expect("cursor B placed");
    assert!(a.index < b.index);
    v.run(vec![vec![key(egui::Key::ArrowRight, Modifiers::NONE)]]);
    assert_eq!(v.state.cursor.cursors[0].unwrap().index, a.index + 1);
    v.run(vec![vec![key(egui::Key::ArrowRight, Modifiers::SHIFT)]]);
    assert_eq!(v.state.cursor.cursors[0].unwrap().index, a.index + 11);
    // Tab switches to B.
    v.run(vec![
        vec![key(egui::Key::Tab, Modifiers::NONE)],
        vec![key(egui::Key::ArrowLeft, Modifiers::NONE)],
    ]);
    assert_eq!(v.state.cursor.active, 1);
    assert_eq!(v.state.cursor.cursors[1].unwrap().index, b.index - 1);
    assert_eq!(v.state.cursor.cursors[0].unwrap().index, a.index + 11);
}

#[test]
fn dragging_a_cursor_keeps_it_on_its_curve() {
    let mut v = View::new();
    v.state.cursor.toggle(CursorMode::Cursors);
    v.run(vec![vec![]]);
    let (layer, plot, row) = cursor_row(&v, 0).unwrap();
    let from = row_point(&v, layer, plot, row);
    let to = row_point(&v, layer, plot, row + 5);
    let ev = v.drag(from, to - from);
    assert!(ev.is_empty(), "no pan while dragging a cursor: {ev:?}");
    assert_eq!(cursor_row(&v, 0), Some((layer, plot, row + 5)));
}

/// The demo project with every column of the first workbook replaced by `values(column)`.
fn with_values(values: impl Fn(usize) -> Vec<f64>) -> Project {
    let mut p = Project::demo();
    for (ci, c) in p.workbooks[0].columns.iter_mut().enumerate() {
        *c = novaplot_data::Column::from_f64(values(ci)).with_meta(c.meta.clone());
    }
    p
}

/// Hovers, clicks, drags and scrolls over the plot area in every mode and tool.
fn poke(project: Project) {
    let mut v = View::with(project);
    let centre = v.page.center();
    let wheel = Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: Vec2::new(0.0, 40.0),
        modifiers: Modifiers::NONE,
        phase: egui::TouchPhase::Move,
    };
    for mode in [CursorMode::Off, CursorMode::Reader, CursorMode::Cursors] {
        for tool in [Tool::Select, Tool::Zoom, Tool::Dimension, Tool::Text] {
            v.state = ViewState::default();
            v.state.cursor.toggle(mode);
            v.state.set_tool(tool);
            v.run(vec![vec![Event::PointerMoved(centre)], vec![wheel.clone()]]);
            v.click(centre);
            v.drag(centre, Vec2::new(30.0, 20.0));
            v.run(vec![vec![
                key(egui::Key::ArrowRight, Modifiers::NONE),
                key(egui::Key::ArrowLeft, Modifiers::SHIFT),
            ]]);
        }
    }
}

#[test]
fn edge_case_data_does_not_panic() {
    poke(with_values(|_| vec![f64::NAN; 20]));
    poke(with_values(|_| Vec::new()));
    poke(with_values(|ci| vec![ci as f64 + 1.0]));
    poke(with_values(|_| vec![3.0; 10]));
    poke(with_values(|ci| {
        vec![f64::INFINITY, ci as f64, f64::NEG_INFINITY]
    }));
    let mut p = with_values(|ci| (0..10).map(|i| -(i as f64) * ci as f64).collect());
    p.graphs[0].layers[0].axes.left.scale = novaplot_plot::Scale::Log10;
    p.graphs[0].layers[0].axes.bottom.scale = novaplot_plot::Scale::Log10;
    poke(p);
    let mut p = Project::demo();
    p.graphs[0].layers[0].axes.left.min = Some(5.0);
    p.graphs[0].layers[0].axes.left.max = Some(5.0);
    poke(p);
    let mut p = Project::demo();
    p.graphs[0].layers[0].axes.bottom.min = Some(1e300);
    p.graphs[0].layers[0].axes.bottom.max = Some(f64::MAX);
    poke(p);
    let mut p = Project::demo();
    p.graphs[0].layers.clear();
    poke(p);
}

#[test]
fn dragging_an_axis_title_does_not_move_the_graph_title() {
    let mut v = View::new();
    let from = v.centre_of("layer:0/axes/bottom/title");
    let ev = v.drag(from, Vec2::new(40.0, -30.0));
    let mut s = novaplot_session::Session::new(v.project.clone());
    for e in &ev {
        if let ViewEvent::Set { path, key, .. } = e {
            assert!(
                !path.to_string().ends_with("title"),
                "axis title drag sets {key} on {path}"
            );
        }
    }
    apply(&mut s, &ev);
}

#[test]
fn two_quick_pans_and_title_moves_are_two_undo_steps() {
    let mut s = novaplot_session::Session::new(Project::demo());
    let mut v = View::with(s.project.clone());
    let range = |s: &novaplot_session::Session| {
        let a = &s.project.graphs[0].layers[0].axes.bottom;
        (a.min, a.max)
    };
    let centre = v.screen(v.built.layers[0].rect.center());
    let ev = v.drag(centre, Vec2::new(40.0, 0.0));
    apply(&mut s, &ev);
    v.sync(&s);
    let after_first = range(&s);
    let ev = v.drag(centre, Vec2::new(40.0, 0.0));
    apply(&mut s, &ev);
    v.sync(&s);
    assert_ne!(range(&s), after_first);
    s.execute("edit.undo").unwrap();
    assert_eq!(
        range(&s),
        after_first,
        "one undo takes back the second pan only"
    );

    let title = |s: &novaplot_session::Session| s.project.graphs[0].title.x;
    v.sync(&s);
    let from = v.centre_of("title");
    let ev = v.drag(from, Vec2::new(30.0, 0.0));
    apply(&mut s, &ev);
    v.sync(&s);
    let after_first = title(&s);
    let ev = v.drag(v.centre_of("title"), Vec2::new(30.0, 0.0));
    apply(&mut s, &ev);
    s.execute("edit.undo").unwrap();
    assert_eq!(
        title(&s),
        after_first,
        "one undo takes back the second move only"
    );
}

#[test]
fn escape_leaves_the_reader() {
    let mut v = View::new();
    v.state.cursor.toggle(CursorMode::Reader);
    v.run(vec![vec![key(egui::Key::Escape, Modifiers::NONE)]]);
    assert_eq!(v.state.cursor.mode, CursorMode::Off);
    // Back to normal: a click selects again.
    let p = v.data_point(1, 40);
    assert_eq!(v.click(p), vec![select("layer:0/plot:1")]);
}

/// A wheel turn at `pos` with `modifiers` held, run until smooth scrolling has spread it.
fn wheel(v: &mut View, pos: Pos2, modifiers: Modifiers) -> Vec<ViewEvent> {
    v.input.modifiers = modifiers;
    let wheel = Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: Vec2::new(0.0, 40.0),
        modifiers,
        phase: egui::TouchPhase::Move,
    };
    let mut ev = v.run(vec![vec![Event::PointerMoved(pos)], vec![wheel]]);
    for _ in 0..120 {
        ev.extend(v.run(vec![vec![]]));
    }
    v.input.modifiers = Modifiers::NONE;
    ev
}

fn zooms_axes(ev: &[ViewEvent]) -> bool {
    ev.iter().any(|e| {
            matches!(e, ViewEvent::Set { path, key: "min", .. } if path.to_string().contains("/axes/"))
        })
}

/// QOL-58: the wheel scrolls the page view, Ctrl/⌘ + wheel zooms the axes, pinching zooms
/// the page view; the option brings back the wheel zooming the axes.
#[test]
fn wheel_scrolls_the_page_and_ctrl_wheel_zooms_the_axes() {
    let mut v = View::new();
    let pos = v.screen(v.built.layers[0].rect.center());
    let ev = wheel(&mut v, pos, Modifiers::NONE);
    assert!(ev.is_empty(), "{ev:?}");
    assert!(v.state.pan.y > 20.0, "{:?}", v.state.pan);
    assert_eq!(v.state.zoom, 1.0);

    let pan = v.state.pan;
    let ev = wheel(&mut v, pos, Modifiers::COMMAND);
    assert!(zooms_axes(&ev), "{ev:?}");
    assert_eq!((v.state.pan, v.state.zoom), (pan, 1.0));

    v.run(vec![vec![Event::PointerMoved(pos), Event::Zoom(1.5)]]);
    assert!(v.state.zoom > 1.4, "{}", v.state.zoom);

    v.state = ViewState {
        wheel_zooms_data: true,
        ..ViewState::default()
    };
    let ev = wheel(&mut v, pos, Modifiers::NONE);
    assert!(zooms_axes(&ev), "{ev:?}");
    assert_eq!(v.state.pan, Vec2::ZERO);
    let ev = wheel(&mut v, pos, Modifiers::COMMAND);
    assert!(ev.is_empty(), "{ev:?}");
    assert!(v.state.zoom != 1.0);

    // The command's preference reaches every view.
    set_wheel_zooms_data(&v.ctx, false);
    v.run(vec![vec![]]);
    assert!(!v.state.wheel_zooms_data);
}

/// QOL-59: middle-drag and Space+drag pan the page view (not the layer data).
#[test]
fn middle_and_space_drag_pan_the_page_view() {
    let mut v = View::new();
    let from = v.screen(v.built.layers[0].rect.center());
    let by = Vec2::new(30.0, 20.0);
    let middle = |pressed, pos| Event::PointerButton {
        pos,
        button: PointerButton::Middle,
        pressed,
        modifiers: Modifiers::NONE,
    };
    let ev = v.run(vec![
        vec![Event::PointerMoved(from)],
        vec![middle(true, from)],
        vec![Event::PointerMoved(from + by * 0.5)],
        vec![Event::PointerMoved(from + by)],
        vec![middle(false, from + by)],
    ]);
    assert!(ev.is_empty(), "{ev:?}");
    assert!(v.state.pan.x > 10.0, "{:?}", v.state.pan);

    v.state.pan = Vec2::ZERO;
    let space = |pressed| Event::Key {
        key: egui::Key::Space,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: Modifiers::NONE,
    };
    v.run(vec![vec![space(true)]]);
    let ev = v.drag(from, by);
    v.run(vec![vec![space(false)]]);
    assert!(
        !ev.iter().any(|e| matches!(e, ViewEvent::Set { .. })),
        "{ev:?}"
    );
    assert!(v.state.pan.x > 10.0, "{:?}", v.state.pan);
    // Right-drag still pans.
    v.state.pan = Vec2::ZERO;
    let right = |pressed, pos| Event::PointerButton {
        pos,
        button: PointerButton::Secondary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    v.run(vec![
        vec![Event::PointerMoved(from)],
        vec![right(true, from)],
        vec![Event::PointerMoved(from + by * 0.5)],
        vec![Event::PointerMoved(from + by)],
        vec![right(false, from + by)],
    ]);
    assert!(v.state.pan.x > 10.0, "{:?}", v.state.pan);
}

fn double_click(v: &mut View, pos: Pos2) -> Vec<ViewEvent> {
    let mut steps = vec![vec![Event::PointerMoved(pos)]];
    for _ in 0..2 {
        steps.push(vec![button(pos, true)]);
        steps.push(vec![button(pos, false)]);
    }
    v.run(steps)
}

/// QOL-60: a double-click on the empty plot area sets the layer's axes back to the full
/// data in one undo step, instead of opening the format popup.
#[test]
fn double_click_on_the_empty_plot_area_shows_the_full_data() {
    let mut project = Project::demo();
    let axes = &mut project.graphs[0].layers[0].axes;
    (axes.bottom.min, axes.bottom.max) = (Some(1000.0), Some(2000.0));
    (axes.left.min, axes.left.max) = (Some(1000.0), Some(2000.0));
    let mut s = novaplot_session::Session::new(project.clone());
    let mut v = View::with(project);
    let r = v.built.layers[0].rect;
    let empty = v.screen(Point::new(r.x0 + r.width() * 0.4, r.y0 + r.height() * 0.6));
    let ev = double_click(&mut v, empty);
    assert!(ev.contains(&select("layer:0")), "{ev:?}");
    assert!(
        !ev.iter().any(|e| matches!(e, ViewEvent::Format(..))),
        "{ev:?}"
    );
    apply(&mut s, &ev);
    let range = |s: &novaplot_session::Session| {
        let a = &s.project.graphs[0].layers[0].axes;
        (a.bottom.min, a.bottom.max, a.left.min, a.left.max)
    };
    assert_eq!(range(&s), (None, None, None, None));
    s.execute("edit.undo").unwrap();
    assert_eq!(
        range(&s),
        (Some(1000.0), Some(2000.0), Some(1000.0), Some(2000.0))
    );
}

/// QOL-56: arrow keys move the selected title, legend and layer by 1 pt (Shift: 10 pt);
/// the presses on one part are one undo step.
#[test]
fn arrow_keys_move_the_selected_part() {
    let mut s = novaplot_session::Session::new(Project::demo());
    let mut v = View::with(s.project.clone());
    let (w, h) = {
        let p = &s.project.graphs[0].page;
        (p.width_pt(), p.height_pt())
    };
    let press = |v: &mut View, s: &mut novaplot_session::Session, k: egui::Key, m: Modifiers| {
        let ev = v.run(vec![vec![key(k, m)]]);
        apply(s, &ev);
        v.sync(s);
    };
    let near = |a: f64, b: f64| (a - b).abs() < 1e-9;

    let ev = v.click(v.centre_of("title"));
    apply(&mut s, &ev);
    v.sync(&s);
    let x0 = s.project.graphs[0].title.x;
    press(&mut v, &mut s, egui::Key::ArrowRight, Modifiers::NONE);
    press(&mut v, &mut s, egui::Key::ArrowRight, Modifiers::SHIFT);
    let x = s.project.graphs[0].title.x;
    assert!(near(x, x0 + 11.0 / w * 100.0), "{x0} → {x}");
    s.execute("edit.undo").unwrap();
    assert!(near(s.project.graphs[0].title.x, x0), "one undo step");
    v.sync(&s);

    // The legend, clicked on its text (a click on a sample hides the plot).
    let id = v.id("layer:0/legend");
    let lr = bounds_of(&v.built.scene, id).unwrap();
    let ev = v.click(v.screen(Point::new(lr.x1 - 3.0, lr.center().y)));
    assert_eq!(ev, vec![select("layer:0/legend")]);
    apply(&mut s, &ev);
    v.sync(&s);
    let y0 = s.project.graphs[0].layers[0].legend.offset_y;
    press(&mut v, &mut s, egui::Key::ArrowUp, Modifiers::SHIFT);
    assert!(near(
        s.project.graphs[0].layers[0].legend.offset_y,
        y0 - 10.0
    ));

    let empty = v.empty_spot();
    let ev = v.click(empty);
    apply(&mut s, &ev);
    v.sync(&s);
    let top = s.project.graphs[0].layers[0].top;
    press(&mut v, &mut s, egui::Key::ArrowDown, Modifiers::NONE);
    let now = s.project.graphs[0].layers[0].top;
    assert!(near(now, top + 1.0 / h * 100.0), "{top} → {now}");

    // With the cursors on, the arrows move the cursor instead.
    v.state.cursor.toggle(CursorMode::Cursors);
    let ev = v.run(vec![vec![key(egui::Key::ArrowDown, Modifiers::NONE)]]);
    assert!(ev.is_empty(), "{ev:?}");
}

/// QOL-62: a click on a legend sample hides the plot (its entry stays, greyed) and shows
/// it again; a double-click on the name renames the plot in place, Esc cancels.
#[test]
fn legend_sample_click_hides_and_double_click_renames() {
    let mut s = novaplot_session::Session::new(Project::demo());
    let mut v = View::with(s.project.clone());
    let graph = &s.project.graphs[0];
    let lg = graph.layers[0].legend.clone();
    let (l, p) = graph.legend_entries(0)[0];
    let n = graph.legend_entries(0).len() as f64;
    let rect = bounds_of(&v.built.scene, v.id("layer:0/legend")).unwrap();
    let row_h = (rect.height() - 2.0 * lg.padding) / n;
    let y = rect.y0 + lg.padding + row_h * 0.5;
    let sample = v.screen(Point::new(rect.x0 + lg.padding + lg.sample_length / 2.0, y));
    let name = v.screen(Point::new(rect.x1 - lg.padding - 2.0, y));
    let visible = |s: &novaplot_session::Session| s.project.graphs[0].layers[l].plots[p].visible;

    let ev = v.click(sample);
    apply(&mut s, &ev);
    v.sync(&s);
    assert!(!visible(&s), "{ev:?}");
    let ev = v.click(sample);
    apply(&mut s, &ev);
    v.sync(&s);
    assert!(visible(&s), "the hidden entry stays clickable: {ev:?}");

    let plot_name = |s: &novaplot_session::Session| {
        s.project.graphs[0].layers[l].plots[p].display_name(&s.project)
    };
    let before = plot_name(&s);
    // A fresh view, so the clicks do not count as a triple click.
    let mut v = View::with(s.project.clone());
    let ev = double_click(&mut v, name);
    apply(&mut s, &ev);
    assert!(v.state.renaming.is_some(), "{ev:?}");
    let ev = v.run(vec![
        vec![Event::Text("2".into())],
        vec![key(egui::Key::Enter, Modifiers::NONE)],
        vec![],
    ]);
    apply(&mut s, &ev);
    v.sync(&s);
    assert!(v.state.renaming.is_none());
    let after = plot_name(&s);
    assert!(after != before && after.contains('2'), "{before} → {after}");

    let mut v = View::with(s.project.clone());
    let ev = double_click(&mut v, name);
    apply(&mut s, &ev);
    assert!(v.state.renaming.is_some());
    let ev = v.run(vec![
        vec![Event::Text("3".into())],
        vec![key(egui::Key::Escape, Modifiers::NONE)],
        vec![],
    ]);
    assert!(ev.is_empty(), "{ev:?}");
    assert!(v.state.renaming.is_none());
}

/// QOL-54: a double-click on the title opens a text field over it with the markup source;
/// typing and Enter change the title in one undo step, Esc leaves it unchanged.
#[test]
fn double_click_edits_the_title_in_place() {
    let mut project = Project::demo();
    project.graphs[0].title.text = "Signal x^{2}".into();
    let mut s = novaplot_session::Session::new(project.clone());
    let mut v = View::with(project);
    let title = v.centre_of("title");
    let ev = double_click(&mut v, title);
    assert!(
        !ev.iter().any(|e| matches!(e, ViewEvent::Format(..))),
        "{ev:?}"
    );
    apply(&mut s, &ev);
    let e = v.state.editing.clone().expect("editing");
    assert_eq!(e.path, ObjectPath::parse("title"));
    assert_eq!(e.text, "Signal x^{2}", "the markup source is shown");
    assert_eq!(e.quarter, 0);
    assert!(e.multiline);
    let at = Rect::from_min_max(
        v.screen(e.at.origin()),
        v.screen(Point::new(e.at.x1, e.at.y1)),
    );
    assert!(at.expand(1.0).contains(title), "{at:?} {title:?}");
    // The field has the keyboard: arrows go to the text, not to the title's position.
    let x0 = s.project.graphs[0].title.x;
    let ev = v.run(vec![
        vec![],
        vec![key(egui::Key::End, Modifiers::NONE)],
        vec![key(egui::Key::ArrowLeft, Modifiers::NONE)],
        vec![Event::Text("!".into())],
        vec![key(egui::Key::Enter, Modifiers::NONE)],
        vec![],
    ]);
    assert!(v.state.editing.is_none());
    apply(&mut s, &ev);
    assert_eq!(s.project.graphs[0].title.text, "Signal x^{2!}");
    assert_eq!(s.project.graphs[0].title.x, x0);
    s.execute("edit.undo").unwrap();
    assert_eq!(
        s.project.graphs[0].title.text, "Signal x^{2}",
        "one undo step"
    );

    // Shift+Enter starts a new line; Esc drops the edit.
    let mut v = View::with(s.project.clone());
    double_click(&mut v, title);
    let ev = v.run(vec![
        vec![],
        vec![key(egui::Key::End, Modifiers::NONE)],
        vec![key(egui::Key::Enter, Modifiers::SHIFT)],
    ]);
    assert!(ev.is_empty(), "{ev:?}");
    assert_eq!(
        v.state.editing.as_ref().map(|e| e.text.as_str()),
        Some("Signal x^{2}\n")
    );
    let ev = v.run(vec![vec![key(egui::Key::Escape, Modifiers::NONE)], vec![]]);
    assert!(ev.is_empty(), "{ev:?}");
    assert!(v.state.editing.is_none());
}

/// QOL-54: the text of a callout is edited in place; a click elsewhere keeps it.
#[test]
fn annotation_text_is_edited_in_place_and_a_click_outside_commits() {
    let mut s = novaplot_session::Session::new(Project::demo());
    s.annotate_point(0, 0, 0, 10, None).unwrap();
    let mut v = View::with(s.project.clone());
    let pos = v.centre_of("shape:0/text");
    let ev = double_click(&mut v, pos);
    apply(&mut s, &ev);
    let e = v.state.editing.clone().expect("editing");
    assert_eq!(e.path, ObjectPath::parse("shape:0/text"));
    assert_eq!(e.text, "x = {x}, y = {y}");
    let corner = v.screen(Point::new(3.0, 3.0));
    let ev = v.run(vec![
        vec![],
        vec![key(egui::Key::A, Modifiers::COMMAND)],
        vec![Event::Text("peak".into())],
    ]);
    assert!(ev.is_empty(), "{ev:?}");
    let ev = v.click(corner);
    apply(&mut s, &ev);
    assert!(v.state.editing.is_none());
    assert_eq!(s.project.graphs[0].shapes[0].label.text, "peak");
}

/// QOL-54: the left axis title is edited in a field turned by 90°, like the title is drawn.
#[test]
fn double_click_edits_a_rotated_axis_title() {
    let mut s = novaplot_session::Session::new(Project::demo());
    let mut v = View::with(s.project.clone());
    let pos = v.centre_of("layer:0/axes/left/title");
    let ev = double_click(&mut v, pos);
    apply(&mut s, &ev);
    let e = v.state.editing.clone().expect("editing");
    assert_eq!(e.path, ObjectPath::parse("layer:0/axes/left/title"));
    assert_eq!(e.quarter, 1);
    assert!(!e.multiline);
    assert!(e.at.height() > e.at.width(), "drawn upright: {:?}", e.at);
    let ev = v.run(vec![
        vec![],
        vec![key(egui::Key::A, Modifiers::COMMAND)],
        vec![Event::Text("Volts".into())],
        vec![key(egui::Key::Enter, Modifiers::NONE)],
        vec![],
    ]);
    apply(&mut s, &ev);
    assert_eq!(s.project.graphs[0].layers[0].axes.left.title.text, "Volts");

    // Other parts keep opening the format popup.
    let mut v = View::with(s.project.clone());
    let pos = v.centre_of("layer:0/axes/bottom/labels");
    let ev = double_click(&mut v, pos);
    assert!(v.state.editing.is_none(), "{ev:?}");
    assert!(
        ev.iter().any(|e| matches!(e, ViewEvent::Format(..))),
        "{ev:?}"
    );
}

/// F-1: with several parts selected, the arrow keys move all of them, as one undo step.
#[test]
fn arrow_keys_move_all_selected_parts() {
    let mut s = novaplot_session::Session::new(Project::demo());
    s.execute("graph.add_text").unwrap();
    let text = s.selection.clone();
    let mut v = View::with(s.project.clone());
    let w = s.project.graphs[0].page.width_pt();
    let i: usize = text.0[0].strip_prefix("text:").unwrap().parse().unwrap();
    let xs = |s: &novaplot_session::Session| {
        let g = &s.project.graphs[0];
        (g.title.x, g.annotations[i].x)
    };

    // Click the title (the canvas gets the keys), then add the text to the selection.
    let ev = v.click(v.centre_of("title"));
    apply(&mut s, &ev);
    s.toggle_select(0, text.clone()).unwrap();
    assert_eq!(s.selected_count(), 2);
    v.sync(&s);
    v.state.also_selected = s.also_selected.clone();
    let before = xs(&s);

    let ev = v.run(vec![vec![key(egui::Key::ArrowRight, Modifiers::SHIFT)]]);
    apply(&mut s, &ev);
    let after = xs(&s);
    let step = 10.0 / w * 100.0;
    assert!(
        (after.0 - before.0 - step).abs() < 1e-9,
        "title {before:?} → {after:?}"
    );
    assert!(
        (after.1 - before.1 - step).abs() < 1e-9,
        "text {before:?} → {after:?}"
    );
    s.execute("edit.undo").unwrap();
    assert_eq!(xs(&s), before, "one undo step for both");
}

/// QOL-93: a double-click on a pinned data-reader point asks to open the worksheet at its
/// row; without the reader, right-clicking a point of a plot (a peak marker, say) offers
/// "Go to row" for it.
#[test]
fn pinned_and_right_clicked_points_go_to_their_row() {
    let mut v = View::new();
    v.state.cursor.toggle(CursorMode::Reader);
    let p = row_point(&v, 0, 1, 60);
    let ev = double_click(&mut v, p);
    let go = ViewEvent::GoToRow {
        layer: 0,
        plot: 1,
        row: 60,
    };
    assert!(ev.contains(&go), "{ev:?}");

    v.state.cursor.leave();
    let p = row_point(&v, 0, 1, 40);
    let secondary = |pressed| Event::PointerButton {
        pos: p,
        button: PointerButton::Secondary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    v.run(vec![
        vec![Event::PointerMoved(p)],
        vec![secondary(true)],
        vec![secondary(false)],
    ]);
    assert_eq!(v.state.menu_point, Some((0, 1, 40)));
}

/// While the workspace canvas holds the gestures (its pan or zoom over a graph frame), a
/// pinch or wheel over the graph does not change its page view, not even for one pass
/// (it used to zoom for a moment and then jump back).
#[test]
fn gestures_held_by_the_canvas_leave_the_page_view_alone() {
    let mut v = View::new();
    let centre = v.page.center();
    let wheel = Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: Vec2::new(0.0, 40.0),
        modifiers: Modifiers::NONE,
        phase: egui::TouchPhase::Move,
    };
    crate::gestures::set_held_by_canvas(&v.ctx, true);
    v.run(vec![
        vec![Event::PointerMoved(centre)],
        vec![Event::Zoom(1.5), wheel.clone()],
    ]);
    assert_eq!(
        v.state.zoom,
        ViewState::default().zoom,
        "no zoom while held"
    );
    assert_eq!(v.state.pan, ViewState::default().pan, "no pan while held");
    crate::gestures::set_held_by_canvas(&v.ctx, false);
    v.run(vec![vec![Event::Zoom(1.5)]]);
    assert!(
        v.state.zoom > ViewState::default().zoom,
        "zooms again once released"
    );
}

/// While the area a graph is drawn in grows in every pass (the workspace canvas zooming above
/// 100 % makes its frame larger), the scene and raster are kept, drawn scaled, and the
/// full-quality ones follow when it rests: rebuilding them in every pass made the zoom lag.
#[test]
fn a_growing_area_reuses_the_raster_until_it_rests() {
    let project = Project::demo();
    let ctx = egui::Context::default();
    let mut state = ViewState::default();
    let frame_at = |state: &mut ViewState, size: Vec2, time: f64| {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
            time: Some(time),
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| {
            show(
                ui,
                &project.graphs[0],
                0,
                &project,
                1,
                state,
                None,
                &mut |_, _| {},
            );
        });
        out.textures_delta.clear();
    };
    let counts = || COUNTS.with(std::cell::Cell::get);
    let start = counts();
    let since = |c: (usize, usize)| (c.0 - start.0, c.1 - start.1);
    let mut t = 10.0;
    let mut size = Vec2::new(400.0, 300.0);
    frame_at(&mut state, size, t);
    assert_eq!(since(counts()), (1, 1));
    for _ in 0..5 {
        t += 1.0 / 60.0;
        size *= 1.05;
        frame_at(&mut state, size, t);
    }
    assert_eq!(since(counts()), (1, 1), "growing");
    t += 1.0;
    frame_at(&mut state, size, t);
    assert_eq!(since(counts()), (2, 2), "rest");
}
