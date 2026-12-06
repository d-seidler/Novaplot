//! Colour bars of colour-mapped plots, next to the plot area. A filled contour plot gets a
//! bar of discrete steps, one per band between its levels, labelled at the levels.

use novaplot_core::props::ObjectPath;
use novaplot_render::Primitive;
use novaplot_render::kurbo::{BezPath, Cap, Point, Rect, Shape};
use novaplot_text::{Anchor, measure};

use super::axes::PlotData;
use super::{Builder, draw_text, push_fill, push_line, text_style};
use crate::axis::{Axis, NumberFormat, Scale};
use crate::graph::{ColorBarPosition, Layer, Plot, PlotKind};
use crate::ticks::{TickFormatter, compute_ticks};

/// Distance between the plot area (or the previous colour bar) and a colour bar in points.
const GAP: f64 = 10.0;
/// Length of the tick marks in points.
const TICK: f64 = 3.0;
/// Gap between tick marks and labels, and between labels and title, in points.
const PAD: f64 = 3.0;
/// Number of strips a continuous colour map is drawn with.
const STRIPS: usize = 64;

/// A colour bar laid out next to the plot area.
pub(super) struct PlacedBar<'a> {
    /// Index of the plot in its layer.
    index: usize,
    plot: &'a Plot,
    /// Values at the start and end of the colour map.
    range: (f64, f64),
    title: String,
    /// Tick values and their labels.
    ticks: Vec<(f64, String)>,
    /// Discrete steps of a filled contour plot: value range and colour of each band, in the
    /// colours the plot fills them with. Empty: a continuous bar.
    steps: Vec<(f64, f64, novaplot_core::Color)>,
    /// Offset of the bar from the edge of the (shrunk) plot area, in points.
    offset: f64,
    origin: Point,
}

/// Room the axis on `axis` takes outside the plot area (estimated from its fonts).
fn axis_depth(axis: &Axis) -> f64 {
    if !axis.visible {
        return 0.0;
    }
    let mut d = axis.offset.max(0.0);
    if axis.major_ticks.visible {
        d += axis.major_ticks.length.max(0.0);
    }
    if axis.labels.visible {
        d += axis.labels.offset.max(0.0) + axis.labels.font.size * 1.4;
    }
    if axis.title.visible {
        d += axis.title.offset.max(0.0) + axis.title.font.size * 1.4 + 4.0;
    }
    d
}

/// Lays out the colour bars of the plots in `data` and shrinks `rect` (the plot area) to make
/// room for them, if `shrink`. Bars on one side are placed one after the other outwards.
/// `beside` is the room right of the area that is already reserved for something else (a
/// marginal panel); bars on the right start beyond it.
pub(super) fn layout<'a>(
    b: &Builder,
    layer: &Layer,
    data: &[PlotData<'a>],
    rect: &mut Rect,
    shrink: bool,
    beside: f64,
) -> Vec<PlacedBar<'a>> {
    let mut bars = Vec::new();
    // Outward room already taken on the right and bottom (not to be taken from the area).
    let taken = [
        axis_depth(&layer.axes.right) + beside.max(0.0),
        axis_depth(&layer.axes.bottom),
        axis_depth(&layer.axes.left),
        axis_depth(&layer.axes.top),
    ];
    let mut used = taken;
    for d in data {
        let plot = d.plot;
        if !plot.shows_color_bar() {
            continue;
        }
        let m = &plot.modifiers;
        let column = plot.color_column();
        // Vector plots colour by their magnitudes, computed from the U and V columns.
        // 2D histograms and hexbin plots colour by their counts.
        // 2D KDE plots colour by their computed densities.
        let values = match (&d.vector, &d.bins) {
            (Some(v), _) => Some(v.magnitude.as_slice().into()),
            (_, Some(bins)) => Some(bins.counts().into()),
            _ if plot.kind == PlotKind::Kde2D => d
                .field
                .as_ref()
                .and_then(|f| f.grid.as_ref().ok())
                .map(|g| g.z.as_slice().into()),
            _ => b.data.values(&plot.source, column),
        };
        let Some(values) = values else {
            continue;
        };
        let Some(mut range) = m.color_range(&values) else {
            continue;
        };
        let cb = &m.color_bar;
        let steps = contour_steps(d, range);
        // A 2D KDE's bar begins with its first filled band (the plot leaves the lowest blank).
        let kde_start = (plot.kind == PlotKind::Kde2D)
            .then(|| steps.first().map(|s| s.0))
            .flatten();
        if let Some(start) = kde_start {
            if range.0 <= range.1 {
                range.0 = start;
            } else {
                range.1 = start;
            }
        }
        let (lo, hi) = (range.0.min(range.1), range.0.max(range.1));
        let target = usize::try_from(cb.ticks).unwrap_or(5).max(2);
        let scale = if m.log_scale {
            Scale::Log10
        } else {
            Scale::Linear
        };
        let set = compute_ticks(scale, lo, hi, None, 0, target);
        let fmt = TickFormatter::new(&set, cb.number_format, None, scale, "", "");
        let tol = (hi - lo).abs() * 1e-9;
        let ticks: Vec<(f64, String)> = if !cb.show_ticks {
            Vec::new()
        } else if steps.is_empty() {
            set.major
                .iter()
                .filter(|v| **v >= lo - tol && **v <= hi + tol)
                .map(|v| (*v, fmt.format(*v)))
                .collect()
        } else {
            // Labels at the level boundaries, every n-th one if there are many.
            // (Not at the Z minimum, but at a KDE's first level, where its bar starts.)
            let bounds: Vec<f64> = steps
                .iter()
                .skip(usize::from(kde_start.is_none()))
                .map(|s| s.0)
                .filter(|v| *v >= lo - tol && *v <= hi + tol)
                .collect();
            let every = bounds.len().div_ceil(target + 2).max(1);
            let digits = plot.contour.label_digits;
            bounds
                .iter()
                .step_by(every)
                .map(|v| {
                    (
                        *v,
                        if cb.number_format == NumberFormat::Auto {
                            super::axes::format_sig(*v, digits)
                        } else {
                            fmt.format(*v)
                        },
                    )
                })
                .collect()
        };
        let title = if cb.title.is_empty() && d.vector.is_some() {
            "Magnitude".to_owned()
        } else if cb.title.is_empty() && d.bins.is_some() {
            "Count".to_owned()
        } else if cb.title.is_empty() && plot.kind == PlotKind::Kde2D {
            "Density".to_owned()
        } else if cb.title.is_empty() {
            match b.data.label(&plot.source, column) {
                Some((long, unit)) if !long.is_empty() && !unit.is_empty() => {
                    format!("{long} ({unit})")
                }
                Some((long, _)) if !long.is_empty() => long,
                _ => column.to_owned(),
            }
        } else {
            cb.title.clone()
        };
        let style = text_style(&cb.font);
        let label_size = ticks
            .iter()
            .map(|(_, t)| measure(t, &style))
            .fold((0.0f64, 0.0f64), |(w, h), m| {
                (w.max(m.width), h.max(m.height))
            });
        let title_h = if title.is_empty() {
            0.0
        } else {
            PAD + measure(&title, &style).height
        };
        let side = match cb.position {
            ColorBarPosition::Right => Some(0),
            ColorBarPosition::Bottom => Some(1),
            ColorBarPosition::Left => Some(2),
            ColorBarPosition::Top => Some(3),
            _ => None,
        };
        let labels = if cb.vertical() {
            label_size.0
        } else {
            label_size.1
        };
        let depth = GAP + cb.width.max(0.0) + TICK + PAD + labels + title_h;
        let offset = side.map_or(depth, |i| {
            let start = used[i];
            used[i] += depth;
            if i < 2 { start + GAP } else { used[i] }
        });
        bars.push(PlacedBar {
            index: d.index,
            plot,
            range,
            title,
            ticks,
            steps,
            offset,
            origin: rect.origin(),
        });
    }
    if shrink {
        // Shrink by the room the bars take (the axis keeps its room outside the area), but
        // keep at least a fifth of the area.
        let right = used[0] - taken[0];
        let bottom = used[1] - taken[1];
        rect.x0 += (used[2] - taken[2]).min(rect.width() * 0.8);
        rect.y0 += (used[3] - taken[3]).min(rect.height() * 0.8);
        if right > 0.0 {
            rect.x1 = (rect.x1 - right).max(rect.x0 + rect.width() * 0.2);
        }
        if bottom > 0.0 {
            rect.y1 = (rect.y1 - bottom).max(rect.y0 + rect.height() * 0.2);
        }
    }
    bars
}

/// The bands of a filled contour plot as (from, to, colour), ascending: one per interval
/// between the Z minimum, the levels and the Z maximum, coloured like the plot colours them
/// (by the middle value). Empty for other plots.
pub(super) fn contour_steps(
    d: &PlotData,
    range: (f64, f64),
) -> Vec<(f64, f64, novaplot_core::Color)> {
    let plot = d.plot;
    let Some(f) = d
        .field
        .as_ref()
        .filter(|_| matches!(plot.kind, PlotKind::Contour | PlotKind::Kde2D) && plot.contour.fill)
    else {
        return Vec::new();
    };
    let Some((zlo, zhi)) = f.grid.as_ref().ok().and_then(|g| g.z_range()) else {
        return Vec::new();
    };
    if f.levels.is_empty() {
        return Vec::new();
    }
    let mut bounds = vec![zlo.min(range.0.min(range.1))];
    bounds.extend(f.levels.iter().copied());
    bounds.push(zhi.max(range.0.max(range.1)));
    // A density leaves its lowest band blank, so its bar starts at the first level.
    let first = usize::from(plot.kind == PlotKind::Kde2D);
    (first..=f.levels.len())
        .filter_map(|k| {
            // The plot's band colour: middle of the band, with the outer bands cut at the data.
            let lo = if k == 0 { zlo } else { f.levels[k - 1] };
            let hi = f.levels.get(k).copied().unwrap_or(zhi);
            let c = plot
                .modifiers
                .color_of((lo + hi) / 2.0, f.color_range.unwrap_or(range))?;
            (bounds[k + 1] > bounds[k]).then_some((bounds[k], bounds[k + 1], c))
        })
        .collect()
}

/// The right edge of everything the colour bars on the right of `rect` take (for a legend
/// outside on the right); `rect.x1` without such bars.
pub(super) fn right_extent(bars: &[PlacedBar], rect: Rect) -> f64 {
    bars.iter()
        .filter(|p| p.plot.modifiers.color_bar.position == ColorBarPosition::Right)
        .map(|p| {
            let cb = &p.plot.modifiers.color_bar;
            let style = text_style(&cb.font);
            let labels = p
                .ticks
                .iter()
                .map(|(_, t)| measure(t, &style).width)
                .fold(0.0, f64::max);
            let title = if p.title.is_empty() {
                0.0
            } else {
                PAD + measure(&p.title, &style).height
            };
            rect.x1 + p.offset + cb.width.max(0.0) + TICK + PAD + labels + title
        })
        .fold(rect.x1, f64::max)
}

/// Draws the colour bars next to the plot area `rect` of the layer at `lp`.
pub(super) fn draw(
    b: &mut Builder,
    out: &mut Vec<Primitive>,
    bars: &[PlacedBar],
    rect: Rect,
    lp: &ObjectPath,
) {
    for p in bars {
        let m = &p.plot.modifiers;
        let cb = &m.color_bar;
        let id = b.id(&lp
            .child(format!("plot:{}", p.index))
            .child("modifiers")
            .child("color_bar"));
        let vertical = cb.vertical();
        let width = cb.width.max(0.0);
        let length = cb
            .length
            .unwrap_or_else(|| {
                if vertical {
                    rect.height()
                } else {
                    rect.width()
                }
            })
            .max(2.0);
        let (x, y) = match cb.position {
            ColorBarPosition::Right => (rect.x1 + p.offset, rect.y0),
            ColorBarPosition::Bottom => (rect.x0, rect.y1 + p.offset),
            ColorBarPosition::Left => (rect.x0 - p.offset, rect.y0),
            ColorBarPosition::Top => (rect.x0, rect.y0 - p.offset),
            ColorBarPosition::Inside => (rect.x1 - p.offset, rect.y0),
            ColorBarPosition::Free => (p.origin.x + cb.offset_x, p.origin.y + cb.offset_y),
        };
        let (w, h) = if vertical {
            (width, length)
        } else {
            (length, width)
        };
        let bar = Rect::new(x, y, x + w, y + h);
        b.color_bars.insert(id, (bar, p.origin));
        let along = |u: f64| {
            if vertical {
                bar.y1 - u * bar.height()
            } else {
                bar.x0 + u * bar.width()
            }
        };
        let (lo, hi) = p.range;
        let frac = |v: f64| {
            let t = m.color_fraction(v, (lo, hi)).unwrap_or(0.0);
            if m.reverse { 1.0 - t } else { t }
        };
        for (k, &(a, z, c)) in p.steps.iter().enumerate() {
            let (u0, u1) = (frac(a), frac(z));
            if (u1 - u0).abs() < 1e-12 {
                continue;
            }
            // Like the strips below: a slight overlap towards the next band.
            let (a, z) = (along(u0.min(u1)), along(u0.max(u1)));
            let over = if k + 1 < p.steps.len() { 0.3 } else { 0.0 };
            let step = if vertical {
                Rect::new(bar.x0, z - over, bar.x1, a)
            } else {
                Rect::new(a, bar.y0, z + over, bar.y1)
            };
            push_fill(out, step.to_path(0.1), c, id);
        }
        let levels = usize::try_from(m.levels).unwrap_or(0);
        let n = match (p.steps.is_empty(), levels >= 2) {
            (false, _) => 0,
            (true, true) => levels,
            (true, false) => STRIPS,
        };
        for k in 0..n {
            let (u0, u1) = (k as f64 / n as f64, (k + 1) as f64 / n as f64);
            let t = (u0 + u1) / 2.0;
            let c = m.color_at(if m.reverse { 1.0 - t } else { t });
            // Strips overlap their successor slightly, so no seams show between them.
            let (a, z) = (along(u0), along(u1));
            let over = if k + 1 < n { 0.3 } else { 0.0 };
            let strip = if vertical {
                Rect::new(bar.x0, z - over, bar.x1, a)
            } else {
                Rect::new(a, bar.y0, z + over, bar.y1)
            };
            push_fill(out, strip.to_path(0.1), c, id);
        }
        push_line(out, bar.to_path(0.1), &cb.frame, Cap::Square, id);

        // Ticks and labels on the outer side.
        let mut ticks = BezPath::new();
        let mut depth: f64 = 0.0;
        for (v, text) in &p.ticks {
            let pos = along(frac(*v));
            let (start, end, at, anchor) = if vertical {
                (
                    Point::new(bar.x1, pos),
                    Point::new(bar.x1 + TICK, pos),
                    Point::new(bar.x1 + TICK + PAD, pos),
                    Anchor::Left,
                )
            } else {
                (
                    Point::new(pos, bar.y1),
                    Point::new(pos, bar.y1 + TICK),
                    Point::new(pos, bar.y1 + TICK + PAD),
                    Anchor::Top,
                )
            };
            ticks.move_to(start);
            ticks.line_to(end);
            let r = draw_text(out, at, anchor, text, &cb.font, 0.0, id);
            depth = depth.max(if vertical {
                r.x1 - bar.x1
            } else {
                r.y1 - bar.y1
            });
        }
        push_line(out, ticks, &cb.frame, Cap::Butt, id);
        if !p.title.is_empty() {
            let gap = depth.max(TICK) + PAD;
            if vertical {
                let pos = Point::new(bar.x1 + gap, bar.center().y);
                draw_text(out, pos, Anchor::Bottom, &p.title, &cb.font, -90.0, id);
            } else {
                let pos = Point::new(bar.center().x, bar.y1 + gap);
                draw_text(out, pos, Anchor::Top, &p.title, &cb.font, 0.0, id);
            }
        }
    }
}
