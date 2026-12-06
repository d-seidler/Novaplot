//! Dragging an axis (along it pans only that axis, near an end stretches it), typing a limit
//! in place over its first or last tick label, and what a plain drag in the plot area does
//! (the Pan, Zoom and Select tools).

use super::*;
use crate::commands::Cmd;
use novaplot_plot::axis::Scale;
use novaplot_session::prefs::PlainDrag;

/// An axis range moved by panning or zooming: the drawn mapping and the (layer, axis) that
/// stores the range (another layer when the axis is linked).
#[derive(Debug, Clone)]
pub(super) struct AxisTarget {
    pub(super) map: AxisMap,
    pub(super) owner: (usize, AxisSide),
    pub(super) horizontal: bool,
    /// The stored range has From > To (drawn reversed), so new ranges are written high first.
    pub(super) flip: bool,
}

/// The axis ranges shown in layer `li` and in the layers drawn on the same area (double-Y),
/// without duplicates.
pub(super) fn axis_targets(graph: &Graph, layers: &[LayerGeometry], li: usize) -> Vec<AxisTarget> {
    let rect = layers[li].rect;
    // The drawn mapping is reversed by the Reverse flag xor From > To.
    let flip = |map: &AxisMap, (l, side): (usize, AxisSide)| {
        graph
            .layers
            .get(l)
            .is_some_and(|layer| map.reverse != layer.axes.get(side).reverse)
    };
    let mut out: Vec<AxisTarget> = Vec::new();
    for g in layers.iter().filter(|g| g.rect == rect) {
        for t in [
            AxisTarget {
                map: g.x.clone(),
                owner: g.x_axis,
                horizontal: true,
                flip: flip(&g.x, g.x_axis),
            },
            AxisTarget {
                map: g.y.clone(),
                owner: g.y_axis,
                horizontal: false,
                flip: flip(&g.y, g.y_axis),
            },
        ] {
            if !out.iter().any(|o| o.owner == t.owner) {
                out.push(t);
            }
        }
    }
    out
}

/// Zooms the axes at the pointer, or the adjacent axes from outside the plot.
pub(super) fn wheel_zoom(
    graph: &Graph,
    layers: &[LayerGeometry],
    p: Point,
    factor: f64,
    k: f32,
    events: &mut Vec<ViewEvent>,
) {
    let margin = f64::from(40.0 / k);
    if factor != 1.0
        && let Some(li) = layers.iter().rposition(|g| g.rect.contains(p)).or_else(|| {
            layers
                .iter()
                .rposition(|g| g.rect.inflate(margin, margin).contains(p))
        })
        && let g = &layers[li]
    {
        let inside = g.rect.contains(p);
        let zoom_x = inside || p.y > g.rect.y1 || p.y < g.rect.y0;
        let zoom_y = inside || p.x < g.rect.x0 || p.x > g.rect.x1;
        let merge = format!("zoom:{li}");
        // Over the right axis only the right Y axes zoom, over the left one only the left.
        let side_y = (!inside).then_some(p.x > g.rect.x1);
        for t in axis_targets(graph, layers, li) {
            let (l, side) = t.owner;
            let (a, b) = if t.horizontal {
                if !zoom_x {
                    continue;
                }
                t.map.zoomed(factor, p.x)
            } else {
                if !zoom_y || side_y.is_some_and(|right| right != (side == AxisSide::Right)) {
                    continue;
                }
                t.map.zoomed(factor, p.y)
            };
            range_events(l, side, (a, b), t.flip, &merge, "Zoom", events);
        }
    }
}

/// Share of the axis length at each end where a drag stretches the axis instead of panning.
const END_ZONE: f64 = 0.15;

/// Largest factor by which one stretch gesture changes the axis scale (either way).
const MAX_STRETCH: f64 = 20.0;

/// Distance in page points inside the plot area that still counts as on the axis line.
const LINE_SLACK: f64 = 2.0;

fn plain_drag_id() -> Id {
    Id::new("graph_plain_drag")
}

/// What a plain drag in the plot area does in every graph view with the select tool: pan the
/// axes (default), draw a zoom box, or select.
pub fn plain_drag(ctx: &egui::Context) -> PlainDrag {
    ctx.data(|d| d.get_temp::<PlainDrag>(plain_drag_id()))
        .unwrap_or_default()
}

/// Sets [`plain_drag`] for every graph view (the Pan, Zoom and Select tools and the
/// preference).
pub fn set_plain_drag(ctx: &egui::Context, mode: PlainDrag) {
    ctx.data_mut(|d| d.insert_temp(plain_drag_id(), mode));
}

/// Whether tool command `cmd` shows as chosen while `tool` is active: Pan and Select when a
/// plain drag pans or selects, Zoom while the zoom tool is on or a plain drag zooms; the
/// drawing tools while they are on.
pub fn tool_active(ctx: &egui::Context, cmd: Cmd, tool: Tool) -> bool {
    match cmd.plain_drag() {
        Some(PlainDrag::Zoom) => {
            tool == Tool::Zoom || (tool == Tool::Select && plain_drag(ctx) == PlainDrag::Zoom)
        }
        Some(mode) => tool == Tool::Select && plain_drag(ctx) == mode,
        None => cmd.tool() == Some(tool),
    }
}

/// An axis dragged by its line, ticks or tick labels.
#[derive(Debug, Clone)]
pub(super) struct AxisDrag {
    /// The range moved.
    target: AxisTarget,
    /// Page coordinate along the axis of the end that stays while stretching; `None`: pan.
    fixed: Option<f64>,
    /// Page coordinate along the axis where the drag started.
    from: f64,
}

/// Layer, side and whether it is the tick labels, of a path on an axis line, its ticks or
/// its tick labels (`layer:0/axes/bottom`, `…/major_ticks`, `…/labels`).
fn axis_part(path: &ObjectPath) -> Option<(usize, AxisSide, bool)> {
    let s = &path.0;
    let li: usize = s.first()?.strip_prefix("layer:")?.parse().ok()?;
    if s.get(1)? != "axes" {
        return None;
    }
    let side = [
        AxisSide::Bottom,
        AxisSide::Left,
        AxisSide::Top,
        AxisSide::Right,
    ]
    .into_iter()
    .find(|side| s.get(2).is_some_and(|seg| seg == Axes::segment(*side)))?;
    match (s.get(3).map(String::as_str), s.len()) {
        (None, _) => Some((li, side, false)),
        (Some("major_ticks" | "minor_ticks"), 4) => Some((li, side, false)),
        (Some("labels"), 4) => Some((li, side, true)),
        _ => None,
    }
}

/// The range an axis of layer `li` on `side` shows: the layer's X range for the bottom and
/// top axes, its Y range for the left and right ones. `None` for polar, ternary and 3D layers.
fn axis_target(
    graph: &Graph,
    layers: &[LayerGeometry],
    li: usize,
    side: AxisSide,
) -> Option<AxisTarget> {
    let g = layers.get(li)?;
    if g.polar.is_some() || g.ternary.is_some() || g.three_d.is_some() {
        return None;
    }
    let horizontal = side.is_horizontal();
    let (map, owner) = if horizontal {
        (&g.x, g.x_axis)
    } else {
        (&g.y, g.y_axis)
    };
    let flip = graph
        .layers
        .get(owner.0)
        .is_some_and(|l| map.reverse != l.axes.get(owner.1).reverse);
    Some(AxisTarget {
        map: map.clone(),
        owner,
        horizontal,
        flip,
    })
}

fn along(t: &AxisTarget, p: Point) -> f64 {
    if t.horizontal { p.x } else { p.y }
}

/// The end of the axis a press at page coordinate `at` (along the axis) stretches from:
/// the opposite end stays. `None` in the middle part, which pans.
fn fixed_end(t: &AxisTarget, at: f64) -> Option<f64> {
    let (a, b) = (t.map.a, t.map.b);
    let zone = (b - a).abs() * END_ZONE;
    if (at - a).abs() <= zone {
        Some(b)
    } else if (at - b).abs() <= zone {
        Some(a)
    } else {
        None
    }
}

/// The axis a press at page point `p` on part `path` grabs, and whether it is on the tick
/// labels: on the axis line or outside the plot area. Inside it (on ticks pointing inwards)
/// a drag pans the plot area as usual.
fn grabbed(
    graph: &Graph,
    layers: &[LayerGeometry],
    path: &ObjectPath,
    p: Point,
) -> Option<(AxisTarget, bool)> {
    let (li, side, labels) = axis_part(path)?;
    let inner = layers.get(li)?.rect.inflate(-LINE_SLACK, -LINE_SLACK);
    if inner.contains(p) {
        return None;
    }
    Some((axis_target(graph, layers, li, side)?, labels))
}

/// The drag a press at page point `p` on the axis part `path` starts: pan that axis, or near
/// one of its ends stretch it.
pub(super) fn start(
    graph: &Graph,
    layers: &[LayerGeometry],
    path: &ObjectPath,
    p: Point,
) -> Option<Drag> {
    let (target, _) = grabbed(graph, layers, path, p)?;
    let from = along(&target, p);
    Some(Drag::Axis(AxisDrag {
        fixed: fixed_end(&target, from),
        target,
        from,
    }))
}

/// Pointer and status-bar hint over an axis part: what dragging it does.
pub(super) fn hover(
    graph: &Graph,
    layers: &[LayerGeometry],
    path: &ObjectPath,
    p: Point,
) -> Option<(egui::CursorIcon, &'static str)> {
    let (t, labels) = grabbed(graph, layers, path, p)?;
    let icon = if t.horizontal {
        egui::CursorIcon::ResizeHorizontal
    } else {
        egui::CursorIcon::ResizeVertical
    };
    Some(match (fixed_end(&t, along(&t, p)).is_some(), labels) {
        (true, true) => (
            icon,
            "Drag: stretch this axis (the other end stays) · click the selected end label to type the limit",
        ),
        (true, false) => (icon, "Drag: stretch this axis (the other end stays)"),
        (false, _) => (icon, "Drag: pan this axis only"),
    })
}

/// The range changes of axis drag `d` moved by `total` screen points (`k` screen points per
/// page point); `gesture` makes each drag one undo step.
pub(super) fn drag_events(
    d: &AxisDrag,
    total: Vec2,
    k: f32,
    gesture: u64,
    events: &mut Vec<ViewEvent>,
) {
    let t = &d.target;
    let delta = f64::from(if t.horizontal { total.x } else { total.y } / k);
    let ((a, b), label) = match d.fixed {
        None => (t.map.panned(delta), "Pan axis"),
        Some(fixed) => {
            // The grabbed value follows the pointer; it does not cross the fixed end.
            let ratio = (d.from + delta - fixed) / (d.from - fixed);
            if !ratio.is_finite() {
                return;
            }
            let ratio = ratio.clamp(1.0 / MAX_STRETCH, MAX_STRETCH);
            (t.map.zoomed(1.0 / ratio, fixed), "Stretch axis")
        }
    };
    let (l, side) = t.owner;
    let merge = format!("axis:{l}:{}:{gesture}", Axes::segment(side));
    range_events(l, side, (a, b), t.flip, &merge, label, events);
}

/// What a plain drag in the plot area becomes under `mode`: a pan stays a pan; with Zoom it
/// starts a zoom box at page point `origin` instead; with Select the axes stay.
pub(super) fn plain(
    drag: Option<Drag>,
    mode: PlainDrag,
    state: &mut ViewState,
    origin: Point,
) -> Option<Drag> {
    let Some(Drag::Pan { layer, .. }) = &drag else {
        return drag;
    };
    match mode {
        PlainDrag::Pan => drag,
        PlainDrag::Zoom => {
            state.zoom_from = Some((*layer, origin));
            None
        }
        PlainDrag::Select => None,
    }
}

/// A limit typed in place over the first or last tick label of an axis.
#[derive(Debug, Clone, PartialEq)]
pub struct LimitEdit {
    /// Layer and axis that store the range (another layer when the axis is linked).
    pub owner: (usize, AxisSide),
    /// The property written: `"min"` (From) or `"max"` (To).
    pub key: &'static str,
    /// Date/time axis: a date is accepted and shown.
    pub dates: bool,
    /// Logarithmic (or other) scale that needs values above 0.
    pub positive: bool,
    /// The text being typed.
    pub text: String,
    /// Where the label is drawn, in page points.
    pub at: kurbo::Rect,
    /// The field still has to take the keyboard focus.
    pub focus: bool,
    /// Why the text was not taken, shown under the field.
    pub error: Option<String>,
}

/// The tick labels drawn as `paths` (page points), one box per label, in order along the
/// axis: glyphs closer than half a glyph height belong to the same label.
fn label_boxes(paths: &[BezPath], horizontal: bool) -> Vec<kurbo::Rect> {
    let mut rects: Vec<kurbo::Rect> = paths
        .iter()
        .map(kurbo::Shape::bounding_box)
        .filter(|r| r.width().is_finite() && r.height().is_finite())
        .collect();
    let lo = |r: &kurbo::Rect| if horizontal { r.x0 } else { r.y0 };
    let hi = |r: &kurbo::Rect| if horizontal { r.x1 } else { r.y1 };
    rects.sort_by(|a, b| lo(a).total_cmp(&lo(b)));
    let gap = rects.iter().map(kurbo::Rect::height).fold(0.0, f64::max) * 0.5;
    let mut out: Vec<kurbo::Rect> = Vec::new();
    for r in rects {
        match out.last_mut() {
            Some(last) if lo(&r) <= hi(last) + gap => *last = last.union(r),
            _ => out.push(r),
        }
    }
    out
}

/// The limit field a click at page point `p` on the selected tick labels `path` opens: on the
/// first or last label, for the axis end next to it, with the current value.
pub(super) fn limit_at(
    graph: &Graph,
    built: &Built,
    path: &ObjectPath,
    p: Point,
) -> Option<LimitEdit> {
    let (li, side, true) = axis_part(path)? else {
        return None;
    };
    let t = axis_target(graph, &built.scene.layers, li, side)?;
    let id = built.index.get(path)?;
    let labels = label_boxes(&paths_of(&built.scene.scene, *id), t.horizontal);
    let (first, last) = (*labels.first()?, *labels.last()?);
    if labels.len() < 2 {
        return None;
    }
    let near = |r: kurbo::Rect| r.inflate(2.0, 2.0).contains(p);
    let (at, low) = if near(first) {
        (first, true)
    } else if near(last) {
        (last, false)
    } else {
        return None;
    };
    let (a, b) = (t.map.a.min(t.map.b), t.map.a.max(t.map.b));
    let (end, other) = if low { (a, b) } else { (b, a) };
    let (v, w) = (t.map.from_pt(end), t.map.from_pt(other));
    let dates = t.map.scale == Scale::DateTime;
    Some(LimitEdit {
        owner: t.owner,
        // The lower value is From unless the axis runs from high to low.
        key: if (v < w) != t.flip { "min" } else { "max" },
        dates,
        positive: !t.map.is_valid(0.0),
        text: format_limit(v, dates),
        at,
        focus: true,
        error: None,
    })
}

/// A limit as text: a date (`2024-03-01 12:00:00`) on a date axis, else a number with about
/// seven significant digits.
pub(super) fn format_limit(v: f64, dates: bool) -> String {
    if dates {
        let s = novaplot_data::time::format_iso8601((v * 1e9).round() as i64);
        return s.strip_suffix(" 00:00:00").map_or(s.clone(), str::to_owned);
    }
    if v == 0.0 || !v.is_finite() {
        return format!("{v}");
    }
    let mag = v.abs().log10().floor();
    if !(-5.0..15.0).contains(&mag) {
        return format!("{v:e}");
    }
    let decimals = (6.0 - mag).clamp(0.0, 15.0) as usize;
    let s = format!("{v:.decimals$}");
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_owned()
    } else {
        s
    }
}

/// The limit typed as `text`: a number (decimal point or comma), on a date axis also a date
/// (`2024-03-01`, `2024-03-01 12:30`). A log axis needs a value above 0.
pub(super) fn parse_limit(text: &str, dates: bool, positive: bool) -> Result<f64, String> {
    let t = text.trim();
    let num = if t.contains('.') {
        t.to_owned()
    } else {
        t.replace(',', ".")
    };
    let v = num
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
        .or_else(|| {
            dates
                .then(|| novaplot_data::time::parse_iso8601(t))
                .flatten()
                .map(|ns| ns as f64 / 1e9)
        });
    match v {
        None if dates => Err(format!(
            "'{t}' is not a limit; type a number or a date like 2024-03-01 12:00"
        )),
        None => Err(format!("'{t}' is not a limit; type a number")),
        Some(v) if positive && v <= 0.0 => Err("This axis needs a limit above 0".to_owned()),
        Some(v) => Ok(v),
    }
}

/// Shows the open limit field over its label: Enter sets the limit (one undo step; the axis
/// end leaves "auto"), Esc or a click elsewhere cancels; a text that is no limit keeps the
/// field open with the reason under it.
pub(super) fn show_limit(
    ui: &mut egui::Ui,
    id: Id,
    state: &mut ViewState,
    to_screen: &dyn Fn(Point) -> Pos2,
    events: &mut Vec<ViewEvent>,
) {
    let Some(e) = state.limit.as_mut() else {
        return;
    };
    let at = Rect::from_min_max(
        to_screen(e.at.origin()),
        to_screen(Point::new(e.at.x1, e.at.y1)),
    );
    let width = at.width().max(if e.dates { 150.0 } else { 80.0 });
    let rect = Rect::from_center_size(at.center(), Vec2::new(width, at.height().max(20.0)));
    let edit = ui.put(
        rect,
        egui::TextEdit::singleline(&mut e.text)
            .id(id)
            .desired_width(width),
    );
    if e.focus {
        edit.request_focus();
        e.focus = false;
    }
    if let Some(err) = &e.error {
        let below = Rect::from_min_size(
            rect.left_bottom() + Vec2::new(0.0, 2.0),
            Vec2::new(260.0, 18.0),
        );
        ui.put(
            below,
            egui::Label::new(
                egui::RichText::new(err)
                    .small()
                    .color(ui.visuals().error_fg_color),
            ),
        );
    }
    let (esc, enter) = ui.input(|i| {
        (
            i.key_pressed(egui::Key::Escape),
            i.key_pressed(egui::Key::Enter),
        )
    });
    if esc {
        state.limit = None;
    } else if enter && (edit.lost_focus() || edit.has_focus()) {
        match parse_limit(&e.text, e.dates, e.positive) {
            Ok(v) => {
                let (l, side) = e.owner;
                let key = e.key;
                state.limit = None;
                state.shape_drags += 1;
                let path = ObjectPath::parse(&format!("layer:{l}/axes/{}", Axes::segment(side)));
                events.push(ViewEvent::Set {
                    merge: format!("limit:{path}:{key}:{}", state.shape_drags),
                    path,
                    key,
                    value: Value::Float(v),
                    label: "Set axis limit",
                });
            }
            Err(msg) => {
                e.error = Some(msg);
                e.focus = true;
            }
        }
    } else if edit.lost_focus() {
        state.limit = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limits_parse_as_the_inspector_takes_them() {
        assert_eq!(parse_limit(" 2.5 ", false, false), Ok(2.5));
        assert_eq!(parse_limit("2,5", false, false), Ok(2.5));
        assert_eq!(parse_limit("-1e3", false, false), Ok(-1000.0));
        assert!(parse_limit("abc", false, false).is_err());
        // Log axes need positive limits.
        assert!(parse_limit("0", false, true).is_err());
        assert_eq!(parse_limit("0.01", false, true), Ok(0.01));
        // Date axes: seconds since 1970, typed as a date or a number.
        assert_eq!(parse_limit("1970-01-02", true, false), Ok(86_400.0));
        assert_eq!(parse_limit("1970-01-01 01:00", true, false), Ok(3600.0));
        assert_eq!(parse_limit("60", true, false), Ok(60.0));
        assert!(parse_limit("tomorrow", true, false).is_err());
    }

    #[test]
    fn limits_show_as_short_text_that_reads_back() {
        assert_eq!(format_limit(0.0, false), "0");
        assert_eq!(format_limit(10.0, false), "10");
        assert_eq!(format_limit(-2.5, false), "-2.5");
        assert_eq!(format_limit(1.0 / 3.0, false), "0.3333333");
        assert_eq!(format_limit(86_400.0, true), "1970-01-02");
        assert_eq!(format_limit(3600.0, true), "1970-01-01 01:00:00");
        for v in [123_456.789, 1e-7, 3e20, 0.002] {
            let back = parse_limit(&format_limit(v, false), false, false).unwrap();
            assert!((back - v).abs() <= v.abs() * 1e-6, "{v} → {back}");
        }
    }

    #[test]
    fn tick_labels_are_told_apart_by_their_gaps() {
        let glyph =
            |x0: f64, x1: f64| kurbo::Shape::to_path(&kurbo::Rect::new(x0, 0.0, x1, 7.0), 0.1);
        // "0", "10" (two glyphs close together), "20".
        let paths = [
            glyph(0.0, 4.0),
            glyph(40.0, 44.0),
            glyph(45.0, 49.0),
            glyph(90.0, 94.0),
            glyph(95.0, 99.0),
        ];
        let boxes = label_boxes(&paths, true);
        assert_eq!(boxes.len(), 3);
        assert_eq!((boxes[1].x0, boxes[1].x1), (40.0, 49.0));
    }
}
