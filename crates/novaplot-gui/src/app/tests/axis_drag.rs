//! Dragging an axis, typing a limit at its end label (QOL-61) and the choice of what a plain
//! drag does (QOL-63).

use super::*;
use novaplot_session::prefs::PlainDrag;

/// Screen position of point (`fx`, `fy`) (fractions of the page) of graph 0 as last drawn, and
/// screen points per page point.
fn on_page(app: &mut NovaplotApp, fx: f32, fy: f32) -> (egui::Pos2, f32) {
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
    (page.min + egui::vec2(fx, fy) * page.size(), k)
}

/// Screen position of the bottom axis of layer 0 of graph 0 at fraction `f` of its length.
fn on_bottom_axis(app: &mut NovaplotApp, f: f64) -> (egui::Pos2, f32) {
    let l = app.session.project.graphs[0].layers[0].clone();
    on_page(
        app,
        ((l.left + l.width * f) / 100.0) as f32,
        ((l.top + l.height) / 100.0) as f32,
    )
}

fn bottom_axis(app: &NovaplotApp) -> (Value, Value) {
    use novaplot_core::props::Inspect;
    let a = &app.session.project.graphs[0].layers[0].axes.bottom;
    (a.get("min").unwrap(), a.get("max").unwrap())
}

fn left_axis(app: &NovaplotApp) -> (Value, Value) {
    use novaplot_core::props::Inspect;
    let a = &app.session.project.graphs[0].layers[0].axes.left;
    (a.get("min").unwrap(), a.get("max").unwrap())
}

fn floats(v: (Value, Value)) -> (f64, f64) {
    match v {
        (Value::Float(a), Value::Float(b)) => (a, b),
        other => panic!("not fixed: {other:?}"),
    }
}

/// The X range of layer 0 of graph 0 as last drawn.
fn drawn_x(app: &mut NovaplotApp) -> (f64, f64) {
    run_frame(app, vec![]);
    crate::graph_view::layer_x_range(&app.ctx, 0, 0).expect("layer 0 drawn")
}

/// QOL-61: dragging along the middle of the bottom axis pans only X, as one undo step; the
/// axis leaves "auto".
#[test]
fn dragging_along_an_axis_pans_only_that_axis() {
    let mut app = test_app();
    let y0 = left_axis(&app);
    let before = bottom_axis(&app);
    let (lo, hi) = drawn_x(&mut app);
    let (at, _) = on_bottom_axis(&mut app, 0.5);
    assert_undoable(&mut app, "Pan axis · Bottom axis", |app| {
        pointer_drag(app, at, at + egui::vec2(60.0, 0.0));
    });
    let (a, b) = floats(bottom_axis(&app));
    assert!(
        a < lo && b < hi,
        "content follows the pointer: {a}..{b} from {lo}..{hi}"
    );
    assert!(((b - a) - (hi - lo)).abs() < 1e-6 * (hi - lo), "same span");
    assert_eq!(left_axis(&app), y0, "Y stays");
    command(&mut app, Cmd::Undo).unwrap();
    assert_eq!(bottom_axis(&app), before, "one undo step");
}

/// QOL-61: dragging near the right end of the bottom axis stretches it: the left end stays.
#[test]
fn dragging_an_axis_end_stretches_it() {
    let mut app = test_app();
    let (lo, hi) = drawn_x(&mut app);
    let (at, _) = on_bottom_axis(&mut app, 0.95);
    pointer_drag(&mut app, at, at + egui::vec2(-80.0, 0.0));
    let (a, b) = floats(bottom_axis(&app));
    assert!(
        (a - lo).abs() < 1e-6 * (hi - lo),
        "left end stays: {a} vs {lo}"
    );
    assert!(b > hi, "pulling the end inwards shows more: {b} vs {hi}");
    command(&mut app, Cmd::Undo).unwrap();
    assert_eq!(drawn_x(&mut app), (lo, hi), "one undo step");
}

/// QOL-61: clicking the first tick label opens a field there; Enter sets that limit (one
/// undo step), Esc cancels, and text that is no number keeps the field open.
#[test]
fn clicking_the_first_tick_label_types_the_limit() {
    let mut app = test_app();
    let ctx = app.ctx.clone();
    {
        let s = &mut app.session;
        let path = ObjectPath::parse("layer:0/axes/bottom");
        s.set_property(0, &path, "min", Value::Float(0.0), None)
            .unwrap();
        s.set_property(0, &path, "max", Value::Float(10.0), None)
            .unwrap();
    }
    run_frame(&mut app, vec![]);
    // The first label is centred under the left end of the axis.
    let (axis, k) = on_bottom_axis(&mut app, 0.0);
    let label = axis + egui::vec2(0.0, 12.0 * k);
    // The first click selects the labels; a click on the selected label opens the field.
    click_at(&mut app, label, 1);
    assert_eq!(
        app.session.selection,
        ObjectPath::parse("layer:0/axes/bottom/labels")
    );
    assert!(app.views[&0].limit.is_none(), "not on the first click");
    // Later than a double-click.
    for _ in 0..40 {
        run_frame(&mut app, vec![]);
    }
    click_at(&mut app, label, 1);
    run_frame(&mut app, vec![]);
    let limit = app.views[&0]
        .limit
        .clone()
        .expect("the limit field is open");
    assert_eq!((limit.key, limit.text.as_str()), ("min", "0"));

    // Not a number: the field stays with the reason.
    run_frame(
        &mut app,
        vec![egui::Event::Key {
            key: egui::Key::A,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::COMMAND,
        }],
    );
    type_text(&mut app, "abc");
    keys(&mut app, egui::Key::Enter, egui::Modifiers::NONE);
    let open = app.views[&0].limit.clone().expect("still open");
    assert!(open.error.is_some(), "{open:?}");

    run_frame(
        &mut app,
        vec![egui::Event::Key {
            key: egui::Key::A,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::COMMAND,
        }],
    );
    type_text(&mut app, "-5");
    keys(&mut app, egui::Key::Enter, egui::Modifiers::NONE);
    assert!(app.views[&0].limit.is_none(), "closed");
    assert_eq!(floats(bottom_axis(&app)), (-5.0, 10.0));
    app.run(Cmd::Undo, &ctx).unwrap();
    assert_eq!(floats(bottom_axis(&app)), (0.0, 10.0), "one undo step");

    // Esc cancels (undo moved the selection: select the labels again first).
    app.apply(
        Action::Select(0, ObjectPath::parse("layer:0/axes/bottom/labels")),
        &ctx,
    );
    for _ in 0..40 {
        run_frame(&mut app, vec![]);
    }
    click_at(&mut app, label, 1);
    run_frame(&mut app, vec![]);
    assert!(app.views[&0].limit.is_some());
    type_text(&mut app, "3");
    keys(&mut app, egui::Key::Escape, egui::Modifiers::NONE);
    assert!(app.views[&0].limit.is_none());
    assert_eq!(floats(bottom_axis(&app)), (0.0, 10.0));
}

/// QOL-63: the Select tool makes a plain drag in the plot area leave the axes; the Zoom tool
/// makes it a zoom box, also after Esc leaves the tool; the Pan tool pans again. The choice is
/// the preference and shows on the toolbar.
#[test]
fn the_tools_choose_what_a_plain_drag_does() {
    let mut app = test_app();
    let ctx = app.ctx.clone();
    let l = app.session.project.graphs[0].layers[0].clone();
    let fx = |f: f64| ((l.left + l.width * f) / 100.0) as f32;
    let fy = |f: f64| ((l.top + l.height * f) / 100.0) as f32;
    let before = (bottom_axis(&app), left_axis(&app));

    command(&mut app, Cmd::ToolSelect).unwrap();
    assert_eq!(app.session.prefs.get().plain_drag, PlainDrag::Select);
    let (a, _) = on_page(&mut app, fx(0.3), fy(0.3));
    let (b, _) = on_page(&mut app, fx(0.6), fy(0.6));
    pointer_drag(&mut app, a, b);
    assert_eq!(
        (bottom_axis(&app), left_axis(&app)),
        before,
        "select: no pan"
    );

    command(&mut app, Cmd::ToolZoom).unwrap();
    keys(&mut app, egui::Key::Escape, egui::Modifiers::NONE);
    assert_eq!(
        app.tool(),
        crate::annotate::Tool::Select,
        "Esc leaves the zoom tool"
    );
    assert!(crate::graph_view::tool_active(
        &ctx,
        Cmd::ToolZoom,
        app.tool()
    ));
    assert!(!crate::graph_view::tool_active(
        &ctx,
        Cmd::ToolPan,
        app.tool()
    ));
    let (lo, hi) = drawn_x(&mut app);
    pointer_drag(&mut app, a, b);
    let (x0, x1) = floats(bottom_axis(&app));
    assert!(
        x0 > lo && x1 < hi && x1 > x0,
        "zoom box: {x0}..{x1} in {lo}..{hi}"
    );
    floats(left_axis(&app));
    // The choice stays after use.
    assert_eq!(app.session.prefs.get().plain_drag, PlainDrag::Zoom);
    command(&mut app, Cmd::Undo).unwrap();
    assert_eq!(
        (bottom_axis(&app), left_axis(&app)),
        before,
        "one undo step"
    );

    command(&mut app, Cmd::ToolPan).unwrap();
    assert!(crate::graph_view::tool_active(
        &ctx,
        Cmd::ToolPan,
        app.tool()
    ));
    pointer_drag(&mut app, a, b);
    let (p0, p1) = floats(bottom_axis(&app));
    assert!(
        p0 < lo && ((p1 - p0) - (hi - lo)).abs() < 1e-6 * (hi - lo),
        "pan"
    );
    assert_eq!(app.session.prefs.get().plain_drag, PlainDrag::Pan);

    // The preference is applied to the view (e.g. at start).
    app.apply(
        Action::SetPreference("plain_drag", Value::Choice("zoom".into())),
        &ctx,
    );
    run_frame(&mut app, vec![]);
    assert_eq!(crate::graph_view::plain_drag(&ctx), PlainDrag::Zoom);
}
