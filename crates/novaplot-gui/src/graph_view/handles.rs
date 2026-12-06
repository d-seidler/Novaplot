//! Handles of the selected part: corners and edges of a layer or the page (resize), corners
//! of a text (font size) and its rotation handle; and the pointer position in axis units for
//! the status bar.

use super::*;
use novaplot_plot::axis::Scale;
use novaplot_plot::dates::DateFormatter;
use novaplot_plot::ticks::{TickFormatter, TickSet};

/// A resize handle of a box: the edge it moves horizontally (`Some(true)`: the right one) and
/// vertically (`Some(true)`: the bottom one); `None` leaves that direction alone.
pub(super) type Grip = (Option<bool>, Option<bool>);

/// Distance of a text's rotation handle from its box, in screen points.
const ROTATE_GAP: f32 = 18.0;

/// Smallest and largest page side in mm (as the inspector allows).
const PAGE_MM: (f64, f64) = (10.0, 2000.0);

/// Millimetres per point.
const MM_PER_PT: f64 = 25.4 / 72.0;

/// The eight handles of a box (page points): corners first, then the middles of the edges.
pub(super) fn grips(r: kurbo::Rect) -> [(Point, Grip); 8] {
    let c = r.center();
    let (f, t) = (Some(false), Some(true));
    [
        (Point::new(r.x0, r.y0), (f, f)),
        (Point::new(r.x1, r.y0), (t, f)),
        (Point::new(r.x0, r.y1), (f, t)),
        (Point::new(r.x1, r.y1), (t, t)),
        (Point::new(c.x, r.y0), (None, f)),
        (Point::new(c.x, r.y1), (None, t)),
        (Point::new(r.x0, c.y), (f, None)),
        (Point::new(r.x1, c.y), (t, None)),
    ]
}

/// Whether grip `g` is a corner (moves both ways).
fn is_corner(g: Grip) -> bool {
    g.0.is_some() && g.1.is_some()
}

/// The pointer shape over grip `g`.
fn grip_cursor(g: Grip) -> egui::CursorIcon {
    match g {
        (Some(_), None) => egui::CursorIcon::ResizeHorizontal,
        (None, _) => egui::CursorIcon::ResizeVertical,
        (Some(r), Some(b)) if r == b => egui::CursorIcon::ResizeNwSe,
        _ => egui::CursorIcon::ResizeNeSw,
    }
}

/// New `[left, top, width, height]` (% of the page) of a layer whose grip `g` is dragged by
/// `total` screen points from `rect`: an edge changes only the width or height, a corner
/// both (`keep_aspect` scales them alike). See [`layer_rect`].
pub(super) fn layer_resized(
    rect: [f64; 4],
    g: Grip,
    total: Vec2,
    page: Rect,
    keep_aspect: bool,
) -> [f64; 4] {
    let corner = (g.0.unwrap_or(true), g.1.unwrap_or(true));
    let total = Vec2::new(
        if g.0.is_some() { total.x } else { 0.0 },
        if g.1.is_some() { total.y } else { 0.0 },
    );
    layer_rect(rect, Some(corner), total, page, keep_aspect && is_corner(g))
}

/// New page `(width, height)` in mm after dragging grip `g` by `d` page points from `size`;
/// a corner with `keep_aspect` scales both sides alike. Whole millimetres, within the limits
/// of the inspector.
pub(super) fn page_resized(
    size: (f64, f64),
    g: Grip,
    d: kurbo::Vec2,
    keep_aspect: bool,
) -> (f64, f64) {
    let side = |s: Option<bool>, v: f64| match s {
        Some(true) => v * MM_PER_PT,
        Some(false) => -v * MM_PER_PT,
        None => 0.0,
    };
    let (mut w, mut h) = (size.0 + side(g.0, d.x), size.1 + side(g.1, d.y));
    if keep_aspect && is_corner(g) && size.0 > 0.0 && size.1 > 0.0 {
        let s = (w / size.0).max(h / size.1);
        (w, h) = (size.0 * s, size.1 * s);
    }
    let fit = |v: f64| v.round().clamp(PAGE_MM.0, PAGE_MM.1);
    (fit(w), fit(h))
}

/// Screen position of the rotation handle of a text with screen bounds `r`, rotated by `deg`
/// (counter-clockwise): just outside the box, in the direction the text's top points to.
pub(super) fn rotate_handle(r: Rect, deg: f64) -> Pos2 {
    let a = deg.to_radians() as f32;
    let u = Vec2::new(-a.sin(), -a.cos());
    let reach = u.x.abs() * r.width() / 2.0 + u.y.abs() * r.height() / 2.0 + ROTATE_GAP;
    r.center() + u * reach
}

/// Rotation in degrees (counter-clockwise, −180…180) that turns the top of a text centred at
/// `c` towards `p`: whole degrees, with `snap` in 15° steps.
pub(super) fn rotation_to(c: Point, p: Point, snap: bool) -> f64 {
    let v = p - c;
    let deg = (-v.x).atan2(-v.y).to_degrees();
    let step = if snap { 15.0 } else { 1.0 };
    let deg = (deg / step).round() * step;
    if deg <= -180.0 { deg + 360.0 } else { deg }
}

/// Font size after a corner of a text centred at `c` is dragged from `from` to `to`: scaled
/// by the change of distance from the centre, in half points from 1 to 200 pt.
pub(super) fn scaled_size(size: f64, c: Point, from: Point, to: Point) -> f64 {
    let s = c.distance(to) / c.distance(from).max(1e-6);
    ((size * s) * 2.0).round().clamp(2.0, 400.0) / 2.0
}

/// The texts that get handles: page texts and the title (font size and rotation), axis
/// titles, legends and annotation texts (font size).
fn is_text(path: &ObjectPath) -> bool {
    match path.0.as_slice() {
        [s] => s == "title" || s.starts_with("text:"),
        [l, s] => {
            (l.starts_with("layer:") && s == "legend") || (l.starts_with("shape:") && s == "text")
        }
        [l, a, _, t] => l.starts_with("layer:") && a == "axes" && t == "title",
        _ => false,
    }
}

/// The handles shown on the selected part.
pub(super) enum Handles {
    ColorBar(color_bar::BarDrag),
    /// A layer (its area host) with its plot area.
    Layer(usize, kurbo::Rect),
    /// The page.
    Page(kurbo::Rect),
    /// A text with its bounds, font size and rotation (`None`: it cannot rotate).
    Text {
        path: ObjectPath,
        rect: kurbo::Rect,
        size: f64,
        rotation: Option<f64>,
    },
}

/// A handle under the pointer.
#[derive(Clone, Copy)]
enum Hit {
    Grip(Grip),
    Rotate,
}

impl Handles {
    /// The handles of the selected part `sel`, if it has any.
    pub(super) fn of(graph: &Graph, built: &Built, sel: &ObjectPath) -> Option<Self> {
        let layers = &built.scene.layers;
        match sel.0.as_slice() {
            [p] if p == "page" => return Some(Self::Page(built.page())),
            [l] if l.starts_with("layer:") => {
                let li: usize = l["layer:".len()..].parse().ok()?;
                (li < layers.len() && li < graph.layers.len()).then_some(())?;
                let li = area_host(graph, li);
                return Some(Self::Layer(li, layers.get(li)?.rect));
            }
            _ => {}
        }
        if let Some(bar) = color_bar::BarDrag::new(graph, built, sel) {
            return Some(Self::ColorBar(bar));
        }
        if is_plot(sel)
            && let Some((li, pi)) = plot_at(sel)
        {
            let kind = graph.layers[li].plots[pi].kind;
            if kind.is_color_field() {
                let path = sel.child("modifiers").child("color_bar");
                return color_bar::BarDrag::new(graph, built, &path).map(Self::ColorBar);
            }
        }
        if !is_text(sel) {
            return None;
        }
        let float = |v: Result<Value, _>| match v {
            Ok(Value::Float(f)) => Some(f),
            _ => None,
        };
        let size = float(sel.child("font").get(graph, "size"))?;
        let rotation = if sel.0.len() == 1 {
            Some(float(sel.get(graph, "rotation"))?)
        } else {
            None
        };
        Some(Self::Text {
            path: sel.clone(),
            rect: built.rect_of(sel)?,
            size,
            rotation,
        })
    }

    /// Screen bounds of a text box as highlighted.
    fn text_box(rect: kurbo::Rect, to_screen: &dyn Fn(Point) -> Pos2) -> Rect {
        Rect::from_min_max(
            to_screen(rect.origin()),
            to_screen(Point::new(rect.x1, rect.y1)),
        )
        .expand(3.0)
    }

    /// The handles with their screen positions.
    fn spots(&self, to_screen: &dyn Fn(Point) -> Pos2) -> Vec<(Pos2, Hit)> {
        let all = |r: kurbo::Rect| {
            grips(r)
                .into_iter()
                .map(|(p, g)| (to_screen(p), Hit::Grip(g)))
                .collect::<Vec<_>>()
        };
        match self {
            Self::ColorBar(bar) => all(bar.strip),
            Self::Layer(_, r) | Self::Page(r) => all(*r),
            Self::Text { rect, rotation, .. } => {
                let b = Self::text_box(*rect, to_screen);
                let mut out: Vec<(Pos2, Hit)> = rotation
                    .map(|deg| (rotate_handle(b, deg), Hit::Rotate))
                    .into_iter()
                    .collect();
                for (p, g) in [
                    (b.left_top(), (Some(false), Some(false))),
                    (b.right_top(), (Some(true), Some(false))),
                    (b.left_bottom(), (Some(false), Some(true))),
                    (b.right_bottom(), (Some(true), Some(true))),
                ] {
                    out.push((p, Hit::Grip(g)));
                }
                out
            }
        }
    }

    /// Bounds of the visible handles, including the stem of a rotation handle.
    pub(super) fn screen_bounds(&self, to_screen: &dyn Fn(Point) -> Pos2) -> Vec<Rect> {
        self.spots(to_screen)
            .into_iter()
            .map(|(p, hit)| {
                let mut r = Rect::from_center_size(p, Vec2::splat(2.0 * annotate::HANDLE_RADIUS));
                if let (Hit::Rotate, Self::Text { rect, .. }) = (hit, self) {
                    let center = Self::text_box(*rect, to_screen).center();
                    r.extend_with(p + (center - p).normalized() * ROTATE_GAP);
                }
                r
            })
            .collect()
    }

    /// Paints the handles (and the stem of a rotation handle).
    pub(super) fn paint(
        &self,
        painter: &egui::Painter,
        to_screen: &dyn Fn(Point) -> Pos2,
        accent: Color32,
    ) {
        for (p, hit) in self.spots(to_screen) {
            if let (Hit::Rotate, Self::Text { rect, .. }) = (hit, self) {
                let c = Self::text_box(*rect, to_screen).center();
                let stem = p + (c - p).normalized() * ROTATE_GAP;
                painter.line_segment([stem, p], Stroke::new(1.0, accent));
                painter.circle_stroke(p, annotate::HANDLE_RADIUS * 0.8, Stroke::new(1.5, accent));
            } else {
                annotate::paint_handle(painter, p, accent);
            }
        }
    }

    fn hit(&self, pos: Pos2, to_screen: &dyn Fn(Point) -> Pos2) -> Option<Hit> {
        self.spots(to_screen)
            .into_iter()
            .find(|(p, _)| p.distance(pos) <= annotate::HANDLE_RADIUS)
            .map(|(_, h)| h)
    }

    /// Pointer shape and status bar hint over the handle at `pos`, if any.
    pub(super) fn hover(
        &self,
        pos: Pos2,
        to_screen: &dyn Fn(Point) -> Pos2,
    ) -> Option<(egui::CursorIcon, &'static str)> {
        let hit = self.hit(pos, to_screen)?;
        let hint = match (self, hit) {
            (_, Hit::Rotate) => "Drag: rotate the text · Shift turns in 15° steps",
            (Self::ColorBar(_), _) => "Drag to resize the colour bar",
            (Self::Text { .. }, _) => "Drag: font size",
            (Self::Layer(..), Hit::Grip(g)) if is_corner(g) => {
                "Drag: resize layer · Shift keeps the aspect ratio"
            }
            (Self::Layer(..), Hit::Grip((Some(_), None))) => "Drag: layer width",
            (Self::Layer(..), _) => "Drag: layer height",
            (Self::Page(_), Hit::Grip(g)) if is_corner(g) => {
                "Drag: page size · Shift keeps the aspect ratio"
            }
            (Self::Page(_), Hit::Grip((Some(_), None))) => "Drag: page width",
            (Self::Page(_), _) => "Drag: page height",
        };
        let cursor = match hit {
            Hit::Rotate => egui::CursorIcon::Alias,
            Hit::Grip(g) => grip_cursor(g),
        };
        Some((cursor, hint))
    }

    /// The drag a press on a handle at screen position `pos` starts (`k`: screen points per
    /// page point).
    pub(super) fn drag_at(
        &self,
        graph: &Graph,
        pos: Pos2,
        (to_pt, to_screen, k): Mapping,
    ) -> Option<Drag> {
        let hit = self.hit(pos, to_screen)?;
        match (self, hit) {
            (Self::ColorBar(bar), Hit::Grip(g)) => {
                let mut bar = bar.clone();
                bar.grip = Some(g);
                Some(Drag::ColorBar(bar))
            }
            (Self::Layer(li, _), Hit::Grip(g)) => layer_drag(graph, *li, Some(g)),
            (Self::Page(_), Hit::Grip(grip)) => Some(Drag::Page {
                size: (graph.page.width, graph.page.height),
                grip,
                k,
            }),
            (Self::Text { path, rect, .. }, Hit::Rotate) => Some(Drag::TextRotate {
                path: path.clone(),
                center: rect.center(),
                from: to_pt(pos),
            }),
            (
                Self::Text {
                    path, rect, size, ..
                },
                Hit::Grip(_),
            ) => Some(Drag::TextSize {
                font: path.child("font"),
                size: *size,
                center: rect.center(),
                from: to_pt(pos),
            }),
            _ => None,
        }
    }
}

/// The changes of a handle drag of the page or a text moved by `total` screen points (`k`
/// screen points per page point; `shift` keeps the page's aspect ratio or turns in 15°
/// steps); `None` for other drags. `gesture` makes each drag one undo step.
pub(super) fn grip_events(
    drag: &Drag,
    total: Vec2,
    k: f32,
    shift: bool,
    gesture: u64,
) -> Option<Vec<ViewEvent>> {
    let set = |path: &ObjectPath, key, value, label| ViewEvent::Set {
        path: path.clone(),
        key,
        value: Value::Float(value),
        merge: format!("grip:{path}:{gesture}"),
        label,
    };
    let d = |k: f32| kurbo::Vec2::new(f64::from(total.x / k), f64::from(total.y / k));
    match drag {
        Drag::Page { size, grip, k } => {
            let (w, h) = page_resized(*size, *grip, d(*k), shift);
            let page = ObjectPath::parse("page");
            Some(vec![
                set(&page, "width", w, "Resize page"),
                set(&page, "height", h, "Resize page"),
            ])
        }
        Drag::TextSize {
            font,
            size,
            center,
            from,
        } => {
            let s = scaled_size(*size, *center, *from, *from + d(k));
            Some(vec![set(font, "size", s, "Font size")])
        }
        Drag::TextRotate { path, center, from } => {
            let r = rotation_to(*center, *from + d(k), shift);
            Some(vec![set(path, "rotation", r, "Rotate text")])
        }
        _ => None,
    }
}

/// `v` on the horizontal (`horizontal`) or vertical axis of layer geometry `g` written like
/// its tick labels (number format, date format, prefix and suffix), with one decimal more
/// than the ticks need.
pub(super) fn axis_text(graph: &Graph, g: &LayerGeometry, horizontal: bool, v: f64) -> String {
    let (map, (li, side), step) = if horizontal {
        (&g.x, g.x_axis, g.x_step)
    } else {
        (&g.y, g.y_axis, g.y_step)
    };
    let Some(axis) = graph.layers.get(li).map(|l| l.axes.get(side)) else {
        return crate::workbook_view::format_number(v);
    };
    let labels = &axis.labels;
    let ticks = |step| TickSet {
        major: vec![v],
        minor: Vec::new(),
        step,
    };
    if map.scale == Scale::DateTime {
        return DateFormatter::new(&ticks(step), &labels.prefix, &labels.suffix).format(v);
    }
    let step = if step.is_finite() && step > 0.0 && map.scale == Scale::Linear {
        step / 10.0
    } else {
        // Log and other non-linear axes: about four significant digits.
        10f64.powf(v.abs().max(1e-300).log10().floor() - 3.0)
    };
    let decimals = labels.decimals.map(|d| d.round().max(0.0) as usize);
    TickFormatter::new(
        &ticks(step),
        labels.format,
        decimals,
        Scale::Linear,
        &labels.prefix,
        &labels.suffix,
    )
    .format(v)
}

fn coords_id() -> Id {
    Id::new("graph_pointer_coords")
}

/// What [`show`] publishes for the status bar: the view, the pass it was written in and the
/// text.
type Coords = Option<(Id, u64, String)>;

/// X and Y under the pointer in the axis units of the layer under it ("X 1.25   Y 3.5"), for
/// the status bar; `None` when the pointer is not over the plot area of a layer.
pub fn pointer_coords(ctx: &egui::Context) -> Option<String> {
    let pass = ctx.cumulative_pass_nr();
    ctx.data(|d| d.get_temp::<Coords>(coords_id()))
        .flatten()
        .filter(|(_, at, _)| at + 1 >= pass)
        .map(|(_, _, text)| text)
}

/// Publishes the pointer position `p` (page points, `None`: not over the view `view`) in the
/// axis units of the layer under it.
pub(super) fn publish_coords(
    ctx: &egui::Context,
    view: Id,
    graph: &Graph,
    layers: &[LayerGeometry],
    p: Option<Point>,
) {
    let text = p.and_then(|p| {
        let g = &layers[layer_at(graph, layers, p)?];
        let (x, y) = (g.x.from_pt(p.x), g.y.from_pt(p.y));
        (x.is_finite() && y.is_finite()).then(|| {
            format!(
                "X {}   Y {}",
                axis_text(graph, g, true, x),
                axis_text(graph, g, false, y)
            )
        })
    });
    let pass = ctx.cumulative_pass_nr();
    ctx.data_mut(|d| {
        let mine = d
            .get_temp::<Coords>(coords_id())
            .flatten()
            .is_none_or(|(id, _, _)| id == view);
        match text {
            Some(t) => {
                d.insert_temp::<Coords>(coords_id(), Some((view, pass, t)));
            }
            None if mine => {
                d.insert_temp::<Coords>(coords_id(), None);
            }
            None => {}
        }
    });
}
