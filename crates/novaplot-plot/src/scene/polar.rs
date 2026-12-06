//! Layers in polar coordinates: angle and radial axes, circular and radial grids, data.
//!
//! The X values of the plots are angles, the Y values radii. Lines between points follow the
//! arc in angle (each segment is cut into steps of at most [`ARC_STEP`] degrees), so a line
//! of constant radius is a circle, not a chord. Only line, scatter, line + symbol, area and
//! polar map plots are drawn; other kinds draw nothing (see [`crate::polar`]). A polar map
//! (pole figure) sets the radial range and projection and gets a colour bar. Y errors are radial bars
//! (or a band), X errors arcs; both axes have tick marks and an optional title.

use novaplot_core::props::ObjectPath;
use novaplot_render::kurbo::{Arc, BezPath, Cap, Point, Rect, Shape, Vec2};
use novaplot_render::{Group, ObjectId, Primitive};
use novaplot_text::Anchor;

use super::axes::{AxisMap, PlotData};
use super::{Builder, LayerGeometry, draw_text, polyline, push_fill, push_line};
use crate::axis::{AxisSide, AxisTitle, NumberFormat, Scale, TickDirection, Ticks};
use crate::graph::ErrorStyle;
use crate::graph::{Graph, Layer, PlotKind};
use crate::polar::{AngleDirection, AngleUnit, RadialScale};
use crate::pole::PoleProjection;
use crate::style::LineStyle;
use crate::ticks::{TickFormatter, TickSet, compute_ticks, nice_step};

/// Largest angle in degrees between two drawn points of a line in polar coordinates.
pub const ARC_STEP: f64 = 2.0;

/// Maps polar data coordinates (angle, radius) to page coordinates (points).
#[derive(Debug, Clone, PartialEq)]
pub struct PolarMap {
    /// Centre of the circle on the page.
    pub center: Point,
    /// Radius of the outer circle in points (where [`PolarMap::r_hi`] lies).
    pub radius: f64,
    /// Radius of the inner hole in points (where [`PolarMap::r_lo`] lies).
    pub inner: f64,
    /// Data value at the inner radius.
    pub r_lo: f64,
    /// Data value at the outer circle.
    pub r_hi: f64,
    /// Radial axis is logarithmic (base 10).
    pub log: bool,
    /// Page direction of angle 0, in degrees counter-clockwise from the right.
    pub start: f64,
    /// Angles increase clockwise.
    pub clockwise: bool,
    /// Degrees per unit of the angle values.
    pub unit: f64,
    /// Shown sector in degrees, start first.
    pub sector: (f64, f64),
    /// Radial projection of a pole figure (radial values are tilts χ in degrees); overrides
    /// `log`. `None` for other layers.
    pub projection: Option<PoleProjection>,
}

impl PolarMap {
    fn t(&self, r: f64) -> f64 {
        if let Some(p) = self.projection {
            p.project(r)
        } else if !self.log {
            r
        } else if r > 0.0 {
            r.log10()
        } else {
            f64::NAN
        }
    }

    /// Distance from the centre in points of radial value `r` (NaN if invalid for the scale).
    pub fn radius_of(&self, r: f64) -> f64 {
        let (t0, t1) = (self.t(self.r_lo), self.t(self.r_hi));
        self.inner + (self.t(r) - t0) / (t1 - t0) * (self.radius - self.inner)
    }

    /// Radial value at distance `d` points from the centre (inverse of [`PolarMap::radius_of`]).
    pub fn value_at(&self, d: f64) -> f64 {
        let (t0, t1) = (self.t(self.r_lo), self.t(self.r_hi));
        let t = t0 + (d - self.inner) / (self.radius - self.inner) * (t1 - t0);
        if let Some(p) = self.projection {
            p.unproject(t)
        } else if self.log {
            10f64.powf(t)
        } else {
            t
        }
    }

    /// Page direction in radians (counter-clockwise from the right) of an angle in degrees.
    pub fn page_angle(&self, degrees: f64) -> f64 {
        let sign = if self.clockwise { -1.0 } else { 1.0 };
        (self.start + sign * degrees).to_radians()
    }

    /// Page position at angle `degrees` and distance `d` points from the centre.
    pub fn at(&self, degrees: f64, d: f64) -> Point {
        let a = self.page_angle(degrees);
        self.center + Vec2::new(d * a.cos(), -d * a.sin())
    }

    /// Page position of data point (`theta` in the angle unit, `r`).
    pub fn to_page(&self, theta: f64, r: f64) -> Point {
        self.at(theta * self.unit, self.radius_of(r))
    }

    /// Data coordinates (angle in the angle unit, radius) of page position `p`; the angle lies
    /// in the turn starting at the sector start.
    pub fn to_data(&self, p: Point) -> (f64, f64) {
        let v = p - self.center;
        let page = (-v.y).atan2(v.x).to_degrees();
        let sign = if self.clockwise { -1.0 } else { 1.0 };
        let deg = (sign * (page - self.start) - self.sector.0).rem_euclid(360.0) + self.sector.0;
        (deg / self.unit, self.value_at(v.hypot()))
    }

    /// Path of the annulus sector between distances `r0` and `r1` points (the plot area).
    fn area_path(&self, r0: f64, r1: f64) -> BezPath {
        let (a0, a1) = self.sector;
        let mut path = BezPath::new();
        path.extend(self.arc(a0, a1, r1).path_elements(0.1));
        if r0 > 0.0 {
            path.line_to(self.at(a1, r0));
            path.extend(self.arc(a1, a0, r0).path_elements(0.1).skip(1));
        } else {
            path.line_to(self.center);
        }
        path.close_path();
        path
    }

    /// Arc at distance `r` points from angle `from` to angle `to` (degrees).
    pub(super) fn arc(&self, from: f64, to: f64, r: f64) -> Arc {
        let (p0, p1) = (self.page_angle(from), self.page_angle(to));
        // kurbo measures angles clockwise on the page (y down).
        Arc::new(self.center, Vec2::new(r, r), -p0, -(p1 - p0), 0.0)
    }
}

/// Draws a layer in polar coordinates (counterpart of `axes::draw_layer`).
pub(super) fn draw_polar_layer(
    b: &mut Builder,
    out: &mut Vec<Primitive>,
    graph: &Graph,
    done: &[LayerGeometry],
    li: usize,
) -> LayerGeometry {
    let layer = &graph.layers[li];
    let lp = ObjectPath::root().child(format!("layer:{li}"));
    let pp = lp.child("polar");
    let (aa, ra) = (&layer.polar.angle, &layer.polar.radial);
    let mut rect = super::axes::layer_rect(b, layer, done, li);
    let data: Vec<PlotData> = layer
        .plots
        .iter()
        .enumerate()
        .filter(|(_, p)| p.visible && (polar_kind(p.kind) || p.kind == PlotKind::PolarMap))
        .map(|(i, p)| super::axes::plot_data(b, i, p))
        .collect();

    // A pole figure sets the radial (χ) range and projection and gets its colour bar beside.
    let pole = super::polar_map::pole_plot(&data);
    let bars = match pole {
        Some(_) => super::colorbar::layout(b, layer, &data, &mut rect, true, 0.0),
        None => Vec::new(),
    };
    let log = ra.scale == RadialScale::Log10 && pole.is_none();
    let (r_lo, r_hi) = match pole {
        Some(d) => super::polar_map::chi_range(layer, d),
        None => radial_range(layer, &data),
    };
    let scale = if log { Scale::Log10 } else { Scale::Linear };
    let minor = ra.minor_count.max(0) as usize;
    let rt = compute_ticks(scale, r_lo, r_hi, ra.major_increment, minor, 4);
    let sector = aa.sector();
    let full = aa.full_circle();
    let at = angle_ticks(layer, sector, full);
    let unit = aa.unit.degrees();

    // Centre and radius: the sector (with room for the ticks, angle labels and title) fills
    // the area.
    let tick_out = [&aa.major_ticks, &aa.minor_ticks]
        .iter()
        .map(|t| tick_span(t).1)
        .fold(0.0, f64::max);
    let margin = tick_out
        + if aa.labels_visible {
            aa.label_offset.max(0.0) + aa.font.size.max(1.0) * 2.2
        } else {
            2.0
        };
    let angle_title = axis_title(b, layer, &aa.title, AxisSide::Bottom);
    let title_room = if angle_title.is_empty() {
        0.0
    } else {
        aa.title.offset.max(0.0) + 1.4 * aa.title.font.size.max(1.0)
    };
    let mut map = PolarMap {
        center: Point::ZERO,
        radius: 1.0,
        inner: (ra.inner_radius / 100.0).clamp(0.0, 0.9),
        r_lo,
        r_hi,
        log,
        start: if aa.start.is_finite() { aa.start } else { 0.0 },
        clockwise: aa.direction == AngleDirection::Clockwise,
        unit,
        sector,
        projection: pole.map(|d| d.plot.pole.projection),
    };
    let unit_box = sector_bounds(&map);
    let mut avail = rect.inset(-margin);
    avail.y1 = (avail.y1 - title_room).max(avail.y0 + 1.0);
    let s = (avail.width() / unit_box.width())
        .min(avail.height() / unit_box.height())
        .max(1.0);
    map.radius = s;
    map.inner *= s;
    map.center = avail.center() - unit_box.center().to_vec2() * s;

    let area = map.area_path(map.inner, map.radius);
    if layer.background.visible {
        let id = b.id(&lp);
        push_fill(out, area.clone(), layer.background.color, id);
    }

    // Grids: spokes at the angle ticks, circles at the radial ticks.
    let ag = pp.child("angle").child("grid");
    for (style, vals, seg) in [
        (&aa.grid.minor, &at.minor, "minor"),
        (&aa.grid.major, &at.major, "major"),
    ] {
        let mut path = BezPath::new();
        for &deg in vals {
            path.move_to(map.at(deg, map.inner));
            path.line_to(map.at(deg, map.radius));
        }
        let id = b.id(&ag.child(seg));
        push_line(out, path, style, Cap::Butt, id);
    }
    let rg = pp.child("radial").child("grid");
    for (style, vals, seg) in [
        (&ra.grid.minor, &rt.minor, "minor"),
        (&ra.grid.major, &rt.major, "major"),
    ] {
        let mut path = BezPath::new();
        for &v in vals {
            let d = map.radius_of(v);
            if d.is_finite() && d > 0.5 && d < map.radius - 0.01 && d > map.inner + 0.01 {
                path.extend(map.arc(sector.0, sector.1, d).path_elements(0.1));
            }
        }
        let id = b.id(&rg.child(seg));
        push_line(out, path, style, Cap::Butt, id);
    }

    let mut geometry = LayerGeometry {
        rect,
        x: AxisMap::new(
            sector.0 / unit,
            sector.1 / unit,
            Scale::Linear,
            rect.x0,
            rect.x1,
        ),
        y: AxisMap::new(r_lo, r_hi, scale, rect.y1, rect.y0),
        x_axis: (li, AxisSide::Bottom),
        y_axis: (li, AxisSide::Left),
        x_step: at.step / unit,
        y_step: rt.step,
        polar: None,
        ternary: None,
        three_d: None,
    };
    geometry.polar = Some(map.clone());
    let below = |a: &crate::annotation::Annotation| {
        a.z_order == crate::annotation::ZOrder::Below && a.home_layer() == Some(li)
    };
    if graph.shapes.iter().any(below) {
        let mut all = done.to_vec();
        all.push(geometry.clone());
        super::annotations::draw_annotations(b, out, graph, &all, below);
    }

    // Data, clipped to the annulus sector.
    let mut items = Vec::new();
    for d in &data {
        let plot_path = lp.child(format!("plot:{}", d.index));
        if d.plot.kind == PlotKind::PolarMap {
            let id = b.id(&plot_path);
            super::polar_map::draw(&mut items, d, &map, id);
            continue;
        }
        let ids = (b.id(&plot_path), b.id(&plot_path.child("errors")));
        if let Some((rows, front)) = b.front_rows(li, d.index, &plot_path) {
            draw_polar_plot(&mut items, d, &map, ids, Some((rows, false)));
            draw_polar_plot(&mut items, d, &map, (front, front), Some((rows, true)));
        } else {
            draw_polar_plot(&mut items, d, &map, ids, None);
        }
    }
    if !items.is_empty() {
        if layer.clip {
            let mut g =
                Group::new().with_clip(map.area_path((map.inner - 0.5).max(0.0), map.radius + 0.5));
            g.children = items;
            out.push(g.into());
        } else {
            out.append(&mut items);
        }
    }

    // Axis lines: outer circle (and sector edges, inner circle), radial axis along a spoke.
    let mut frame = BezPath::new();
    if full {
        frame.extend(map.arc(sector.0, sector.1, map.radius).path_elements(0.1));
        if map.inner > 0.0 {
            frame.extend(map.arc(sector.0, sector.1, map.inner).path_elements(0.1));
        }
    } else {
        frame = map.area_path(map.inner, map.radius);
    }
    let id = b.id(&pp.child("angle").child("line"));
    push_line(out, frame, &aa.line, Cap::Butt, id);
    let spoke = ra.label_angle.filter(|v| v.is_finite()).unwrap_or(sector.0);
    let id = b.id(&pp.child("radial").child("line"));
    push_line(
        out,
        polyline(&[map.at(spoke, map.inner), map.at(spoke, map.radius)]),
        &ra.line,
        Cap::Butt,
        id,
    );

    // Tick marks across the outer circle at the spokes.
    for (ticks, vals, seg) in [
        (&aa.minor_ticks, &at.minor, "minor_ticks"),
        (&aa.major_ticks, &at.major, "major_ticks"),
    ] {
        let (a, o) = tick_span(ticks);
        if a == o {
            continue;
        }
        let mut path = BezPath::new();
        for &deg in vals {
            path.move_to(map.at(deg, map.radius + a));
            path.line_to(map.at(deg, map.radius + o));
        }
        let id = b.id(&pp.child("angle").child(seg));
        push_line(out, path, &tick_line(ticks), Cap::Butt, id);
    }
    // Perpendicular to the radial spoke, on the clockwise side on the page (the label side).
    let pa = map.page_angle(spoke);
    let side = Vec2::new(-pa.sin(), -pa.cos());
    let on_spoke = |v: f64| {
        let r = map.radius_of(v);
        (r.is_finite() && r >= map.inner - 0.01 && r <= map.radius + 0.01).then_some(r)
    };
    let mut radial_out: f64 = 0.0;
    for (ticks, vals, seg) in [
        (&ra.minor_ticks, &rt.minor, "minor_ticks"),
        (&ra.major_ticks, &rt.major, "major_ticks"),
    ] {
        let (a, o) = tick_span(ticks);
        if a == o {
            continue;
        }
        radial_out = radial_out.max(o);
        let mut path = BezPath::new();
        for r in vals.iter().filter_map(|&v| on_spoke(v)) {
            let p = map.at(spoke, r);
            path.move_to(p + side * a);
            path.line_to(p + side * o);
        }
        let id = b.id(&pp.child("radial").child(seg));
        push_line(out, path, &tick_line(ticks), Cap::Butt, id);
    }

    // Angle labels outside the circle.
    let mut label_box: Option<Rect> = None;
    let mut grow = |r: Rect| label_box = Some(label_box.map_or(r, |b| b.union(r)));
    if aa.labels_visible {
        // The label settings live on the axis itself, so selecting a label selects the axis.
        let id = b.id(&pp.child("angle"));
        let d = map.radius + tick_out + aa.label_offset.max(0.0);
        for &deg in &at.major {
            let a = map.page_angle(deg);
            let anchor = anchor_towards(Vec2::new(a.cos(), -a.sin()));
            let text = angle_label(deg, aa.unit);
            grow(draw_text(
                out,
                map.at(deg, d),
                anchor,
                &text,
                &aa.font,
                0.0,
                id,
            ));
        }
    }
    // Radial labels along one spoke, beside it.
    let mut radial_depth = radial_out;
    if ra.labels_visible {
        let id = b.id(&pp.child("radial"));
        // A pole figure's radius is the tilt χ in degrees, and its labels lie on the filled map:
        // they get a unit and a translucent halo in the page colour.
        let pole = map.projection.is_some();
        let fmt = TickFormatter::new(
            &rt,
            NumberFormat::Auto,
            None,
            scale,
            "",
            if pole { "°" } else { "" },
        );
        let anchor = anchor_towards(side);
        let mut halo = graph.page.background.color;
        halo.a = 190;
        for &v in &rt.major {
            let Some(r) = on_spoke(v).filter(|r| *r >= 1.0) else {
                continue;
            };
            let foot = map.at(spoke, r);
            let pos = foot + side * (3.0 + radial_out);
            let at = out.len();
            let bounds = draw_text(out, pos, anchor, &fmt.format(v), &ra.font, 0.0, id);
            if pole && out.len() > at {
                let mut under = Vec::new();
                let pad = bounds.inflate(1.5, 0.5).to_rounded_rect(1.5).to_path(0.1);
                super::push_fill(&mut under, pad, halo, id);
                out.splice(at..at, under);
            }
            // How far the label reaches from the spoke, measured along `side`.
            for c in [
                Point::new(bounds.x0, bounds.y0),
                Point::new(bounds.x1, bounds.y0),
                Point::new(bounds.x0, bounds.y1),
                Point::new(bounds.x1, bounds.y1),
            ] {
                radial_depth = radial_depth.max((c - foot).dot(side));
            }
        }
    }

    // Titles: the angle title below everything, the radial title along the label spoke.
    if !angle_title.is_empty() {
        let circle = map.area_path(map.inner, map.radius).bounding_box();
        let below = label_box.map_or(circle.y1 + tick_out, |r| r.y1.max(circle.y1));
        let pos = Point::new(circle.center().x, below + aa.title.offset.max(0.0));
        let id = b.id(&pp.child("angle").child("title"));
        draw_text(out, pos, Anchor::Top, &angle_title, &aa.title.font, 0.0, id);
    }
    let radial_title = axis_title(b, layer, &ra.title, AxisSide::Left);
    if !radial_title.is_empty() {
        let mid = map.at(spoke, (map.inner + map.radius) / 2.0);
        let gap = radial_depth + ra.title.offset.max(0.0) + 0.7 * ra.title.font.size.max(1.0);
        // Along the spoke, turned so the text never reads upside down.
        let mut rot = pa.to_degrees().rem_euclid(360.0);
        if rot > 90.0 && rot <= 270.0 {
            rot -= 180.0;
        } else if rot > 270.0 {
            rot -= 360.0;
        }
        let id = b.id(&pp.child("radial").child("title"));
        let font = &ra.title.font;
        draw_text(
            out,
            mid + side * gap,
            Anchor::Center,
            &radial_title,
            font,
            rot,
            id,
        );
    }

    // Polar maps whose data cannot be drawn say why, in the middle of the circle.
    let warn_font = crate::style::Font {
        color: novaplot_core::Color::rgb(0xb0, 0x20, 0x20),
        ..crate::style::Font::sized(9.0)
    };
    let mut k = 0.0;
    for d in data.iter().filter(|d| d.plot.kind == PlotKind::PolarMap) {
        if let Some(text) = d.field.as_ref().and_then(|f| f.warning(d.plot.kind)) {
            let pp = lp.child(format!("plot:{}", d.index));
            let id = b.id(&pp);
            let pos = map.center + Vec2::new(0.0, k * warn_font.size * 1.5);
            draw_text(out, pos, Anchor::Center, &text, &warn_font, 0.0, id);
            b.warnings.push((pp, text));
            k += 1.0;
        }
    }
    super::colorbar::draw(b, out, &bars, rect, &lp);

    if layer.legend.visible {
        super::legend::draw_legend(b, out, graph, li, rect, &lp);
    }
    geometry
}

/// Inner and outer end of a tick mark relative to the line it sits on, in points ("out" is
/// positive); both zero for hidden ticks.
fn tick_span(t: &Ticks) -> (f64, f64) {
    let len = t.length.max(0.0);
    if !t.visible || len == 0.0 || t.width <= 0.0 {
        return (0.0, 0.0);
    }
    match t.direction {
        TickDirection::Out => (0.0, len),
        TickDirection::In => (-len, 0.0),
        TickDirection::Both => (-len, len),
    }
}

/// Line style of tick marks.
fn tick_line(t: &Ticks) -> LineStyle {
    LineStyle::solid(t.color, t.width)
}

/// Text of a polar axis title: its own text, or the name (and unit) of the plotted column
/// (`side` bottom: X, left: Y). Empty when hidden.
fn axis_title(b: &Builder, layer: &Layer, title: &AxisTitle, side: AxisSide) -> String {
    if !title.visible {
        return String::new();
    }
    if !title.follows_data() {
        return title.text.clone();
    }
    let (name, unit) = super::axes::auto_axis_title(b.data, layer, side);
    if unit.is_empty() {
        name
    } else {
        format!("{name} ({unit})")
    }
}

/// `true` for plot kinds drawn in polar coordinates.
fn polar_kind(kind: PlotKind) -> bool {
    matches!(
        kind,
        PlotKind::Line | PlotKind::Scatter | PlotKind::LineSymbol | PlotKind::Area
    )
}

/// Radial range from the axis settings and the data: linear axes start at 0 (or a round value
/// below negative data) and end at a round value above the data; log axes span whole decades.
fn radial_range(layer: &Layer, data: &[PlotData]) -> (f64, f64) {
    let ra = &layer.polar.radial;
    let log = ra.scale == RadialScale::Log10;
    let valid = |v: f64| v.is_finite() && (!log || v > 0.0);
    let mut ext: Option<(f64, f64)> = None;
    for d in data {
        for &v in &d.y[..d.len] {
            if valid(v) {
                ext = Some(ext.map_or((v, v), |(a, b)| (a.min(v), b.max(v))));
            }
        }
    }
    let (lo, hi) = if log {
        let (a, b) = ext.unwrap_or((1.0, 10.0));
        let (lo, mut hi) = (10f64.powf(a.log10().floor()), 10f64.powf(b.log10().ceil()));
        if hi <= lo {
            hi = lo * 10.0;
        }
        (lo, hi)
    } else {
        let (a, b) = ext.unwrap_or((0.0, 1.0));
        let a = a.min(0.0);
        let b = if b > a { b } else { a + 1.0 };
        let step = nice_step(b - a, 4);
        ((a / step).floor() * step, (b / step).ceil() * step)
    };
    let lo = ra.min.filter(|v| valid(*v)).unwrap_or(lo);
    let hi = ra.max.filter(|v| valid(*v)).unwrap_or(hi);
    if hi > lo {
        (lo, hi)
    } else if log {
        (lo, lo * 10.0)
    } else {
        (lo, lo + 1.0)
    }
}

/// Spoke angles in degrees: major and minor ticks over the sector (the end of a full circle
/// is left out, it is the start).
fn angle_ticks(layer: &Layer, (a0, a1): (f64, f64), full: bool) -> TickSet {
    let aa = &layer.polar.angle;
    let span = a1 - a0;
    let step = aa
        .major_increment
        .filter(|s| s.is_finite() && *s > 0.0)
        .unwrap_or(if span >= 180.0 {
            30.0
        } else if span >= 60.0 {
            15.0
        } else {
            nice_step(span, 6)
        })
        .max(span / 360.0);
    let eps = step * 1e-9;
    let n0 = (a0 / step - 1e-9).ceil() as i64;
    let mut major = Vec::new();
    let mut k = n0;
    loop {
        let v = k as f64 * step;
        if v > a1 + eps || (full && v > a1 - eps) {
            break;
        }
        major.push(v);
        k += 1;
    }
    let mut minor = Vec::new();
    let m = aa.minor_count.max(0) as usize;
    if m > 0 {
        let ms = step / (m + 1) as f64;
        let mut v = (a0 / ms - 1e-9).ceil() * ms;
        while v < a1 - eps {
            let on_major = ((v / step).round() * step - v).abs() < eps * 10.0;
            if !on_major {
                minor.push(v);
            }
            v += ms;
        }
    }
    TickSet { major, minor, step }
}

/// Bounding box of the sector with outer radius 1 around the origin (page directions).
fn sector_bounds(map: &PolarMap) -> Rect {
    let unit = PolarMap {
        center: Point::ZERO,
        radius: 1.0,
        ..map.clone()
    };
    let (a0, a1) = map.sector;
    let mut pts = vec![unit.at(a0, 1.0), unit.at(a1, 1.0)];
    pts.push(unit.at(a0, unit.inner));
    pts.push(unit.at(a1, unit.inner));
    // Page directions right, up, left and down that lie inside the sector.
    for q in 0..8 {
        let page = q as f64 * 90.0 - 360.0;
        let sign = if map.clockwise { -1.0 } else { 1.0 };
        let deg = sign * (page - map.start);
        let deg = (deg - a0).rem_euclid(360.0) + a0;
        if deg <= a1 {
            pts.push(unit.at(deg, 1.0));
        }
    }
    let r = pts
        .iter()
        .fold(Rect::from_points(pts[0], pts[0]), |r, p| r.union_pt(*p));
    // A thin sector still gets some height and width.
    Rect::new(r.x0, r.y0, r.x1.max(r.x0 + 0.05), r.y1.max(r.y0 + 0.05))
}

/// Anchor of a text placed in page direction `dir` from a point, so it does not cover it.
pub(super) fn anchor_towards(dir: Vec2) -> Anchor {
    let h = if dir.x > 0.3 {
        1
    } else if dir.x < -0.3 {
        -1
    } else {
        0
    };
    let v = if dir.y > 0.3 {
        1
    } else if dir.y < -0.3 {
        -1
    } else {
        0
    };
    match (h, v) {
        (1, 1) => Anchor::TopLeft,
        (1, -1) => Anchor::BottomLeft,
        (1, _) => Anchor::Left,
        (-1, 1) => Anchor::TopRight,
        (-1, -1) => Anchor::BottomRight,
        (-1, _) => Anchor::Right,
        (_, 1) => Anchor::Top,
        (_, -1) => Anchor::Bottom,
        _ => Anchor::Center,
    }
}

/// Label of a spoke at `deg` degrees: degrees with a degree sign, or radians as a multiple
/// of π (π/6, 2π/3, …).
pub(super) fn angle_label(deg: f64, unit: AngleUnit) -> String {
    let trim = |v: f64| {
        let s = format!("{:.2}", v);
        let s = s.trim_end_matches('0').trim_end_matches('.').to_owned();
        if s == "-0" {
            "0".to_owned()
        } else {
            s.replace('-', "−")
        }
    };
    match unit {
        AngleUnit::Degrees => format!("{}°", trim(deg)),
        AngleUnit::Radians => {
            let f = deg / 180.0;
            for den in [1i64, 2, 3, 4, 6, 12] {
                let num = f * den as f64;
                if (num - num.round()).abs() < 1e-9 {
                    let num = num.round() as i64;
                    let sign = if num < 0 { "−" } else { "" };
                    let n = num.abs();
                    return match (n, den) {
                        (0, _) => "0".to_owned(),
                        (1, 1) => format!("{sign}π"),
                        (_, 1) => format!("{sign}{n}π"),
                        (1, _) => format!("{sign}π/{den}"),
                        _ => format!("{sign}{n}π/{den}"),
                    };
                }
            }
            trim(deg.to_radians())
        }
    }
}

/// Draws one plot in polar coordinates: area fill down to the inner radius, error band, line
/// along the arcs, error bars, symbols (with colour and size from the modifier columns).
/// `ids` are the plot's and its error bars' object ids.
fn draw_polar_plot(
    out: &mut Vec<Primitive>,
    d: &PlotData,
    map: &PolarMap,
    (id, errors_id): (ObjectId, ObjectId),
    rows: Option<(&[usize], bool)>,
) {
    let plot = d.plot;
    // (angle in degrees, distance in points) of each valid point.
    let start = out.len();
    let mut pts: Vec<Option<(f64, f64)>> = (0..d.len)
        .map(|i| {
            let (deg, r) = (d.x[i] * map.unit, map.radius_of(d.y[i]));
            (deg.is_finite() && r.is_finite()).then_some((deg, r))
        })
        .collect();
    let mut runs: Vec<Vec<(f64, f64)>> = Vec::new();
    let mut run = Vec::new();
    for p in &pts {
        match p {
            Some(p) => run.push(*p),
            None if !run.is_empty() => runs.push(std::mem::take(&mut run)),
            None => {}
        }
    }
    if !run.is_empty() {
        runs.push(run);
    }
    let arcs: Vec<Vec<Point>> = runs
        .iter()
        .filter(|r| r.len() >= 2)
        .map(|r| densify(r).into_iter().map(|(a, d)| map.at(a, d)).collect())
        .collect();

    if plot.kind == PlotKind::Area && plot.fill.visible {
        let mut path = BezPath::new();
        for (run, pts) in runs.iter().filter(|r| r.len() >= 2).zip(&arcs) {
            path.extend(polyline(pts).elements().iter().copied());
            let (first, last) = (run[0].0, run[run.len() - 1].0);
            if map.inner > 0.0 {
                let back = densify(&[(last, map.inner), (first, map.inner)]);
                for (a, r) in back {
                    path.line_to(map.at(a, r));
                }
            } else {
                path.line_to(map.center);
            }
            path.close_path();
        }
        push_fill(out, path, plot.fill.color, id);
    }
    let band = plot.errors.style == ErrorStyle::Band;
    if band {
        draw_error_band(out, d, &pts, map, errors_id);
    }
    if plot.kind.uses_line() {
        let mut path = BezPath::new();
        for pts in &arcs {
            path.extend(polyline(pts).elements().iter().copied());
        }
        push_line(out, path, &plot.line, Cap::Round, id);
    }
    if let Some((rows, front)) = rows {
        let marks = rows
            .iter()
            .filter_map(|&i| pts.get(i).copied().flatten().map(|(a, r)| map.at(a, r)));
        let area = Rect::from_center_size(map.center, (map.radius * 2.0, map.radius * 2.0));
        super::row_fragments::clip_run(out, start, marks, front, area, plot.line.width);
        for (i, p) in pts.iter_mut().enumerate() {
            if rows.binary_search(&i).is_ok() != front {
                *p = None;
            }
        }
    }
    if !band {
        draw_error_bars(out, d, &pts, map, errors_id);
    }
    draw_angle_errors(out, d, &pts, map, errors_id);
    if plot.kind.uses_symbols() {
        if d.colors.is_some() || d.sizes.is_some() {
            let marks = pts
                .iter()
                .enumerate()
                .filter_map(|(i, p)| p.map(|(a, r)| (i, map.at(a, r))));
            super::plots::draw_modified_symbols(out, marks, d, id, &[]);
        } else {
            let marks = pts.iter().flatten().map(|&(a, r)| map.at(a, r));
            super::plots::draw_symbols(out, marks, &plot.symbol, id);
        }
    }
}

/// Inner and outer distance in points of the Y error interval of point `i` (NaN-free).
fn radial_error(d: &PlotData, map: &PolarMap, i: usize) -> Option<(f64, f64)> {
    let (plus, minus) = d.ey.as_ref()?;
    let (p, m) = (plus.get(i).copied()?, minus.get(i).copied()?);
    let y = d.y[i];
    let hi = map.radius_of(y + p.abs());
    // Below the scale (≤ 0 on a log axis): the bar runs to the centre.
    let lo = map.radius_of(y - m.abs());
    let lo = if lo.is_finite() { lo } else { map.inner };
    hi.is_finite().then_some((lo, hi))
}

/// Y errors as radial bars along each point's spoke, with caps across the spoke.
fn draw_error_bars(
    out: &mut Vec<Primitive>,
    d: &PlotData,
    pts: &[Option<(f64, f64)>],
    map: &PolarMap,
    id: ObjectId,
) {
    if d.ey.is_none() {
        return;
    }
    let e = &d.plot.errors;
    let c = e.cap / 2.0;
    let mut path = BezPath::new();
    for (i, p) in pts.iter().enumerate() {
        let (Some((deg, _)), Some((lo, hi))) = (p, radial_error(d, map, i)) else {
            continue;
        };
        path.move_to(map.at(*deg, lo));
        path.line_to(map.at(*deg, hi));
        if c > 0.0 {
            let a = map.page_angle(*deg);
            let across = Vec2::new(-a.sin(), -a.cos()) * c;
            for r in [lo, hi] {
                let q = map.at(*deg, r);
                path.move_to(q - across);
                path.line_to(q + across);
            }
        }
    }
    push_line(out, path, &e.line, Cap::Butt, id);
}

/// Y errors as a band between the arcs through the upper and lower ends.
fn draw_error_band(
    out: &mut Vec<Primitive>,
    d: &PlotData,
    pts: &[Option<(f64, f64)>],
    map: &PolarMap,
    id: ObjectId,
) {
    let e = &d.plot.errors;
    if d.ey.is_none() || !e.fill.visible {
        return;
    }
    let mut path = BezPath::new();
    let mut run: Vec<(f64, f64, f64)> = Vec::new();
    let mut flush = |run: &mut Vec<(f64, f64, f64)>| {
        if run.len() >= 2 {
            let upper: Vec<(f64, f64)> = run.iter().map(|&(a, _, hi)| (a, hi)).collect();
            let lower: Vec<(f64, f64)> = run.iter().rev().map(|&(a, lo, _)| (a, lo)).collect();
            let mut first = true;
            for (a, r) in densify(&upper).into_iter().chain(densify(&lower)) {
                if first {
                    path.move_to(map.at(a, r));
                    first = false;
                } else {
                    path.line_to(map.at(a, r));
                }
            }
            path.close_path();
        }
        run.clear();
    };
    for (i, p) in pts.iter().enumerate() {
        match (p, radial_error(d, map, i)) {
            (Some((deg, _)), Some((lo, hi))) => run.push((*deg, lo, hi)),
            _ => flush(&mut run),
        }
    }
    flush(&mut run);
    push_fill(out, path, e.fill.color, id);
}

/// X errors as arcs at each point's radius, with radial caps.
fn draw_angle_errors(
    out: &mut Vec<Primitive>,
    d: &PlotData,
    pts: &[Option<(f64, f64)>],
    map: &PolarMap,
    id: ObjectId,
) {
    let Some(ex) = &d.ex else { return };
    let e = &d.plot.errors;
    let c = e.cap / 2.0;
    let mut path = BezPath::new();
    for (i, p) in pts.iter().enumerate() {
        let (Some((deg, r)), Some(err)) = (p, ex.get(i)) else {
            continue;
        };
        let half = err.abs() * map.unit;
        if !half.is_finite() || half <= 0.0 {
            continue;
        }
        let arc = densify(&[(deg - half, *r), (deg + half, *r)]);
        path.extend(polyline(
            &arc.iter().map(|&(a, r)| map.at(a, r)).collect::<Vec<_>>(),
        ));
        if c > 0.0 {
            for a in [deg - half, deg + half] {
                path.move_to(map.at(a, r - c));
                path.line_to(map.at(a, r + c));
            }
        }
    }
    push_line(out, path, &e.line, Cap::Butt, id);
}

/// Points along a polyline in (angle, distance) with segments cut into steps of at most
/// [`ARC_STEP`] degrees, linear in angle and distance.
fn densify(run: &[(f64, f64)]) -> Vec<(f64, f64)> {
    let mut out = Vec::with_capacity(run.len());
    if let Some(&first) = run.first() {
        out.push(first);
    }
    for w in run.windows(2) {
        let ((a0, r0), (a1, r1)) = (w[0], w[1]);
        let n = ((a1 - a0).abs() / ARC_STEP).ceil().clamp(1.0, 3600.0) as usize;
        for k in 1..=n {
            let t = k as f64 / n as f64;
            out.push((a0 + (a1 - a0) * t, r0 + (r1 - r0) * t));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn radian_labels_are_multiples_of_pi() {
        assert_eq!(angle_label(0.0, AngleUnit::Radians), "0");
        assert_eq!(angle_label(180.0, AngleUnit::Radians), "π");
        assert_eq!(angle_label(30.0, AngleUnit::Radians), "π/6");
        assert_eq!(angle_label(120.0, AngleUnit::Radians), "2π/3");
        assert_eq!(angle_label(-90.0, AngleUnit::Radians), "−π/2");
        assert_eq!(angle_label(45.0, AngleUnit::Degrees), "45°");
    }

    #[test]
    fn densify_cuts_long_arcs() {
        let d = densify(&[(0.0, 1.0), (180.0, 1.0)]);
        assert_eq!(d.len(), 91);
        assert_eq!(d[45], (90.0, 1.0));
        assert!(d.iter().all(|p| p.1 == 1.0));
    }
}
