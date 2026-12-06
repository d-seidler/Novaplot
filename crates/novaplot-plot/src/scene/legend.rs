//! Layer legend.

use novaplot_core::props::ObjectPath;
use novaplot_render::Primitive;
use novaplot_render::kurbo::{Affine, BezPath, Cap, Point, Rect, Shape, Vec2};
use novaplot_text::{Anchor, measure};

use super::plots::draw_symbols;
use super::{Builder, draw_text, push_fill, push_line, text_style};
use crate::graph::{Graph, Legend, LegendPosition, Plot, PlotKind};

/// Gap between the sample and the entry text in points.
const GAP: f64 = 4.0;
/// Distance of an inside legend from the plot area edges in points.
const INSET: f64 = 6.0;

/// Draws the legend of `layer` next to or inside the plot area `rect`.
/// Plots of overlay layers on the same area are listed too ([`Graph::legend_entries`]).
pub(super) fn draw_legend(
    b: &mut Builder,
    out: &mut Vec<Primitive>,
    graph: &Graph,
    li: usize,
    rect: Rect,
    lp: &ObjectPath,
) {
    let lg = &graph.layers[li].legend;
    // In the colours the plots are drawn in (waterfall colour maps recolour them).
    // Parallel coordinates draw all lines in the style of the first parallel plot: one entry.
    let first_parallel = |l: usize| {
        graph.layers[l]
            .plots
            .iter()
            .position(|p| p.visible && p.kind == PlotKind::Parallel)
    };
    let entries: Vec<(Plot, String)> = graph
        .legend_entries_with(li, b.opts.legend_lists_hidden)
        .into_iter()
        .filter(|&(l, i)| {
            graph.layers[l].plots[i].kind != PlotKind::Parallel || first_parallel(l) == Some(i)
        })
        .map(|(l, i)| graph.layers[l].drawn_plot(i))
        .map(|p| {
            let name = p.display_name(b.data);
            (p, name)
        })
        .collect();
    // Hidden plots (listed only in the interactive view) are greyed by a veil in the
    // background colour.
    let veil = {
        let base = if lg.background.visible {
            lg.background.color
        } else {
            graph.page.background.color
        };
        novaplot_core::Color { a: 190, ..base }
    };
    if entries.is_empty() {
        return;
    }
    let style = text_style(&lg.font);
    let metrics: Vec<_> = entries.iter().map(|(_, n)| measure(n, &style)).collect();
    // At least one line of the font, so rows of empty or blank names do not collapse.
    let line_h = measure("X", &style).height;
    let row_h = metrics.iter().map(|m| m.height).fold(line_h, f64::max) * 1.15;
    let text_w = metrics.iter().map(|m| m.width).fold(0.0, f64::max);
    let (pad, sample) = (lg.padding, lg.sample_length);
    let size = Vec2::new(
        pad * 2.0 + sample + GAP + text_w,
        pad * 2.0 + row_h * entries.len() as f64,
    );
    let id = b.id(&lp.child("legend"));
    let r = legend_box(out, lg, rect, size, id, &b.ids);
    for (row, (p, name)) in entries.iter().enumerate() {
        let cy = r.y0 + pad + row_h * (row as f64 + 0.5);
        let x0 = r.x0 + pad;
        draw_sample(out, p, x0, cy, sample, row_h, id);
        draw_text(
            out,
            Point::new(x0 + sample + GAP, cy),
            Anchor::Left,
            name,
            &lg.font,
            0.0,
            id,
        );
        if !p.visible {
            let row = Rect::new(
                r.x0 + pad / 2.0,
                cy - row_h / 2.0,
                r.x1 - pad / 2.0,
                cy + row_h / 2.0,
            );
            push_fill(out, row.to_path(0.1), veil, id);
        }
    }
}

/// The same style sample used by a legend row, on a transparent page.
pub fn legend_sample(p: &Plot, width: f64, height: f64) -> novaplot_render::Scene {
    let mut scene = novaplot_render::Scene::new(width, height);
    draw_sample(
        &mut scene.items,
        p,
        2.0,
        height / 2.0,
        width - 4.0,
        height,
        novaplot_render::ObjectId(0),
    );
    scene
}

fn draw_sample(
    out: &mut Vec<Primitive>,
    p: &Plot,
    x0: f64,
    cy: f64,
    sample: f64,
    row_h: f64,
    id: novaplot_render::ObjectId,
) {
    if p.kind.is_vector() {
        // An arrow, in the middle colour of the colour map if coloured by magnitude.
        let c = if p.colored_by_magnitude() {
            p.modifiers.color_at(0.5)
        } else {
            p.vector.color
        };
        let (tail, tip) = (Point::new(x0, cy), Point::new(x0 + sample, cy));
        let head = p.vector.head_size.clamp(2.0, sample * 0.4);
        let mut heads = BezPath::new();
        let end = super::vector::push_head(&mut heads, tip, Vec2::new(1.0, 0.0), head);
        let mut shaft = BezPath::new();
        shaft.move_to(tail);
        shaft.line_to(end);
        let line = crate::style::LineStyle::solid(c, p.vector.line_width.clamp(0.1, 3.0));
        push_line(out, shaft, &line, Cap::Butt, id);
        push_fill(out, heads, c, id);
    }
    if (p.kind.is_field() && !p.color_column().is_empty())
        || p.kind.is_binned()
        || p.kind == PlotKind::Kde2D
    {
        // A short strip of the colour map.
        let (w, h) = (sample * 0.7, row_h * 0.6);
        let left = x0 + (sample - w) / 2.0;
        let m = &p.modifiers;
        for k in 0..4 {
            let t = (k as f64 + 0.5) / 4.0;
            let strip = Rect::new(
                left + w * k as f64 / 4.0,
                cy - h / 2.0,
                left + w * (k + 1) as f64 / 4.0,
                cy + h / 2.0,
            );
            let c = m.color_at(if m.reverse { 1.0 - t } else { t });
            push_fill(out, strip.to_path(0.1), c, id);
        }
    }
    if p.kind.is_stock() {
        // A rising and a falling candle.
        let h = row_h * 0.7;
        for (k, c) in [p.stock.rising, p.stock.falling].into_iter().enumerate() {
            let cx = x0 + sample * (0.3 + 0.4 * k as f64);
            let body = Rect::from_center_size((cx, cy), (sample * 0.22, h * 0.6));
            push_fill(out, body.to_path(0.1), c, id);
            let mut wick = BezPath::new();
            wick.move_to((cx, cy - h / 2.0));
            wick.line_to((cx, cy + h / 2.0));
            let line = crate::style::LineStyle::solid(c, p.stock.line_width.clamp(0.1, 2.0));
            push_line(out, wick, &line, Cap::Butt, id);
        }
    }
    if p.kind.uses_fill() && p.fill.visible {
        let sw = Rect::from_center_size((x0 + sample / 2.0, cy), (sample * 0.7, row_h * 0.6));
        push_fill(out, sw.to_path(0.1), p.fill.color, id);
        if p.kind.is_outlined_fill() {
            push_line(out, sw.to_path(0.1), &p.line, Cap::Square, id);
        }
    }
    if p.kind.uses_line() {
        let mut line = BezPath::new();
        line.move_to((x0, cy));
        line.line_to((x0 + sample, cy));
        push_line(out, line, &p.line, Cap::Butt, id);
    }
    if p.kind.uses_symbols() {
        draw_symbols(
            out,
            std::iter::once(Point::new(x0 + sample / 2.0, cy)),
            &p.symbol,
            id,
        );
    }
}

/// Places a legend box of `size` at its anchor in `rect` and draws its background and frame.
fn legend_box(
    out: &mut Vec<Primitive>,
    lg: &Legend,
    rect: Rect,
    size: Vec2,
    id: novaplot_render::ObjectId,
    ids: &[ObjectPath],
) -> Rect {
    let position = match lg.position {
        LegendPosition::Best => best_corner(out, rect, size, &|i| is_plot_part(ids, i)),
        p => p,
    };
    let min = corner_origin(position, rect, size) + Vec2::new(lg.offset_x, lg.offset_y);
    let r = Rect::from_origin_size(min, (size.x, size.y));
    if lg.background.visible {
        push_fill(out, r.to_path(0.1), lg.background.color, id);
    }
    push_line(out, r.to_path(0.1), &lg.frame, Cap::Square, id);
    r
}

/// Top-left corner of a legend box of `size` at `position` in `rect` (`Best` as top right).
fn corner_origin(position: LegendPosition, rect: Rect, size: Vec2) -> Point {
    match position {
        LegendPosition::TopRight | LegendPosition::Best => {
            Point::new(rect.x1 - INSET - size.x, rect.y0 + INSET)
        }
        LegendPosition::TopLeft => Point::new(rect.x0 + INSET, rect.y0 + INSET),
        LegendPosition::BottomRight => {
            Point::new(rect.x1 - INSET - size.x, rect.y1 - INSET - size.y)
        }
        LegendPosition::BottomLeft => Point::new(rect.x0 + INSET, rect.y1 - INSET - size.y),
        LegendPosition::OutsideRight => Point::new(rect.x1 + 10.0, rect.y0),
    }
}

/// `true` if the primitive id `id` belongs to a plot (its object path has a `plot:N` step).
fn is_plot_part(ids: &[ObjectPath], id: novaplot_render::ObjectId) -> bool {
    usize::try_from(id.0)
        .ok()
        .and_then(|i| ids.get(i))
        .is_some_and(|p| p.to_string().split('/').any(|s| s.starts_with("plot:")))
}

/// The inside corner of `rect` where a legend box of `size` covers the fewest path vertices
/// of the plots drawn so far (`out`; `is_data` tells plot primitives by their id): symbols,
/// curves, violins, bars. Axes, ticks, grid, frame, reference lines and annotations count
/// nowhere. Ties keep the earlier corner of top right, top left, bottom right, bottom left.
fn best_corner(
    out: &[Primitive],
    rect: Rect,
    size: Vec2,
    is_data: &dyn Fn(novaplot_render::ObjectId) -> bool,
) -> LegendPosition {
    const CORNERS: [LegendPosition; 4] = [
        LegendPosition::TopRight,
        LegendPosition::TopLeft,
        LegendPosition::BottomRight,
        LegendPosition::BottomLeft,
    ];
    let boxes: Vec<Rect> = CORNERS
        .iter()
        .map(|&c| {
            Rect::from_origin_size(corner_origin(c, rect, size), (size.x, size.y)).inflate(2.0, 2.0)
        })
        .collect();
    let mut counts = [0usize; 4];
    let mut visit = |path: &BezPath, t: Affine| {
        for el in path.elements() {
            if let Some(p) = el.end_point() {
                let p = t * p;
                for (k, b) in boxes.iter().enumerate() {
                    if b.contains(p) {
                        counts[k] += 1;
                    }
                }
            }
        }
    };
    /// Visits the paths of `prims` that are data (or inside a data group, `data`).
    fn walk(
        prims: &[Primitive],
        t: Affine,
        data: bool,
        is_data: &dyn Fn(novaplot_render::ObjectId) -> bool,
        visit: &mut dyn FnMut(&BezPath, Affine),
    ) {
        for p in prims {
            let mine = data || p.id().is_some_and(is_data);
            match p {
                Primitive::FillPath(f) if mine => visit(&f.path, t),
                Primitive::StrokePath(s) if mine => visit(&s.path, t),
                Primitive::Group(g) => walk(&g.children, t * g.transform, mine, is_data, visit),
                _ => {}
            }
        }
    }
    walk(out, Affine::IDENTITY, false, is_data, &mut visit);
    let best = (0..4).min_by_key(|&k| (counts[k], k)).unwrap_or(0);
    CORNERS[best]
}

/// Row height, swatch size and box size of a swatch legend with `entries`.
fn swatch_layout(lg: &Legend, entries: &[(novaplot_core::Color, String)]) -> (f64, f64, Vec2) {
    let style = text_style(&lg.font);
    let line_h = measure("X", &style).height;
    let metrics: Vec<_> = entries.iter().map(|(_, n)| measure(n, &style)).collect();
    let row_h = metrics.iter().map(|m| m.height).fold(line_h, f64::max) * 1.15;
    let text_w = metrics.iter().map(|m| m.width).fold(0.0, f64::max);
    let (pad, swatch) = (lg.padding, line_h * 0.9);
    let size = Vec2::new(
        pad * 2.0 + swatch + GAP + text_w,
        pad * 2.0 + row_h * entries.len() as f64,
    );
    (row_h, swatch, size)
}

/// The part of `rect` left for a round chart (pie, wind rose) beside its swatch legend with
/// `entries`: the legend's side is cut off unless the legend is hidden or outside.
pub(super) fn beside_swatch_legend(
    lg: &Legend,
    rect: Rect,
    entries: &[(novaplot_core::Color, String)],
) -> Rect {
    if !lg.visible || entries.is_empty() || lg.position == LegendPosition::OutsideRight {
        return rect;
    }
    let w = swatch_layout(lg, entries).2.x + INSET * 2.0;
    let w = w.min(rect.width() * 0.5);
    match lg.position {
        LegendPosition::TopLeft | LegendPosition::BottomLeft => {
            Rect::new(rect.x0 + w, rect.y0, rect.x1, rect.y1)
        }
        _ => Rect::new(rect.x0, rect.y0, rect.x1 - w, rect.y1),
    }
}

/// Draws the legend of layer `li` as a list of colour swatches with names (the slices of a
/// pie chart, the speed classes of a wind rose).
pub(super) fn draw_swatch_legend(
    b: &mut Builder,
    out: &mut Vec<Primitive>,
    graph: &Graph,
    li: usize,
    rect: Rect,
    lp: &ObjectPath,
    entries: &[(novaplot_core::Color, String)],
) {
    let lg = &graph.layers[li].legend;
    if entries.is_empty() {
        return;
    }
    let (row_h, swatch, size) = swatch_layout(lg, entries);
    let pad = lg.padding;
    let id = b.id(&lp.child("legend"));
    let r = legend_box(out, lg, rect, size, id, &b.ids);
    for (row, (c, name)) in entries.iter().enumerate() {
        let cy = r.y0 + pad + row_h * (row as f64 + 0.5);
        let x0 = r.x0 + pad;
        let sw = Rect::from_center_size((x0 + swatch / 2.0, cy), (swatch, swatch));
        push_fill(out, sw.to_path(0.1), *c, id);
        draw_text(
            out,
            Point::new(x0 + swatch + GAP, cy),
            Anchor::Left,
            name,
            &lg.font,
            0.0,
            id,
        );
    }
}

#[cfg(test)]
mod best_tests {
    use super::*;
    use novaplot_render::FillPath;
    use novaplot_render::kurbo::Circle;
    use novaplot_render::peniko::Color;

    fn dots(at: &[(f64, f64)]) -> Vec<Primitive> {
        at.iter()
            .map(|&(x, y)| {
                let mut f = FillPath::new(Circle::new((x, y), 2.0).to_path(0.1), Color::BLACK);
                f.id = Some(novaplot_render::ObjectId(1));
                Primitive::FillPath(f)
            })
            .collect()
    }

    #[test]
    fn best_corner_avoids_the_data_and_ignores_the_frame() {
        let rect = Rect::new(0.0, 0.0, 400.0, 300.0);
        let size = Vec2::new(80.0, 40.0);
        let all = |_| true;
        // Nothing drawn: top right.
        assert_eq!(best_corner(&[], rect, size, &all), LegendPosition::TopRight);
        // Data in the top right and bottom left: top left wins over bottom right (order).
        let mut out = dots(&[(380.0, 20.0), (360.0, 30.0), (20.0, 280.0)]);
        assert_eq!(best_corner(&out, rect, size, &all), LegendPosition::TopLeft);
        out.extend(dots(&[(30.0, 20.0), (40.0, 30.0)]));
        assert_eq!(
            best_corner(&out, rect, size, &all),
            LegendPosition::BottomRight
        );
        // Only plot parts count: the frame, grid and ticks (other ids) count in no corner.
        let mut framed = vec![Primitive::FillPath(FillPath::new(
            rect.to_path(0.1),
            Color::WHITE,
        ))];
        let mut grid = BezPath::new();
        grid.move_to((0.0, 20.0));
        grid.line_to((400.0, 20.0));
        framed.push(Primitive::FillPath(FillPath::new(grid, Color::BLACK)));
        let mut tick = BezPath::new();
        tick.move_to((396.0, 10.0));
        tick.line_to((400.0, 10.0));
        framed.push(Primitive::FillPath(FillPath::new(tick, Color::BLACK)));
        assert_eq!(
            best_corner(&framed, rect, size, &|_| false),
            LegendPosition::TopRight
        );
    }
}
