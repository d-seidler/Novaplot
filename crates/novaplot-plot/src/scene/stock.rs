//! OHLC bars and candlesticks (see [`crate::stock`]).

use std::sync::Arc;

use novaplot_render::kurbo::{BezPath, Cap, Rect, Shape};
use novaplot_render::{ObjectId, Primitive};

use super::axes::{AxisMap, PlotData};
use super::{push_fill, push_line};
use crate::graph::PlotKind;
use crate::style::LineStyle;

/// Open, high and low values of a stock plot (missing columns are empty).
pub(crate) struct StockData {
    pub open: Arc<[f64]>,
    pub high: Arc<[f64]>,
    pub low: Arc<[f64]>,
}

/// Rising and falling marks collected separately, so each colour is one primitive.
#[derive(Default)]
struct Marks {
    lines: BezPath,
    bodies: BezPath,
}

/// Draws an OHLC or candlestick plot: one mark per row with finite X, open and close. A
/// missing high or low is the larger or smaller of open and close.
pub(super) fn draw(
    out: &mut Vec<Primitive>,
    d: &PlotData,
    s: &StockData,
    x: &AxisMap,
    y: &AxisMap,
    id: ObjectId,
    rows: Option<(&[usize], bool)>,
) {
    let style = &d.plot.stock;
    let candle = d.plot.kind == PlotKind::Candlestick;
    let w = super::plots::point_spacing([d], x) * style.width.clamp(1.0, 100.0) / 100.0;
    let half = w / 2.0;
    let at = |v: &[f64], i: usize| v.get(i).copied().unwrap_or(f64::NAN);
    let (xm, ym) = (x.mapper(), y.mapper());
    let (mut rising, mut falling) = (Marks::default(), Marks::default());
    for i in (0..d.len)
        .filter(|i| rows.is_none_or(|(rows, front)| rows.binary_search(i).is_ok() == front))
    {
        let (open, close) = (at(&s.open, i), d.y[i]);
        if !(open.is_finite() && close.is_finite()) {
            continue;
        }
        let high = Some(at(&s.high, i))
            .filter(|v| v.is_finite())
            .unwrap_or(open.max(close));
        let low = Some(at(&s.low, i))
            .filter(|v| v.is_finite())
            .unwrap_or(open.min(close));
        let px = xm.to_pt(d.x[i]);
        let (po, pc, ph, pl) = (
            ym.to_pt(open),
            ym.to_pt(close),
            ym.to_pt(high),
            ym.to_pt(low),
        );
        if ![px, po, pc, ph, pl].iter().all(|v| v.is_finite()) {
            continue;
        }
        let m = if close >= open {
            &mut rising
        } else {
            &mut falling
        };
        if candle {
            // Wicks above and below the body (not through it, so hollow bodies stay empty).
            let (top, bottom) = (po.min(pc), po.max(pc));
            let (hi, lo) = (ph.min(pl), ph.max(pl));
            if hi < top {
                m.lines.move_to((px, hi));
                m.lines.line_to((px, top));
            }
            if lo > bottom {
                m.lines.move_to((px, bottom));
                m.lines.line_to((px, lo));
            }
            m.bodies
                .extend(Rect::new(px - half, top, px + half, bottom).path_elements(0.1));
        } else {
            m.lines.move_to((px, ph));
            m.lines.line_to((px, pl));
            m.lines.move_to((px - half, po));
            m.lines.line_to((px, po));
            m.lines.move_to((px, pc));
            m.lines.line_to((px + half, pc));
        }
    }
    for (m, color, up) in [
        (rising, style.rising, true),
        (falling, style.falling, false),
    ] {
        let line = LineStyle::solid(color, style.line_width.max(0.0));
        if candle {
            if !(up && style.hollow_rising) {
                push_fill(out, m.bodies.clone(), color, id);
            }
            push_line(out, m.bodies, &line, Cap::Butt, id);
        }
        push_line(out, m.lines, &line, Cap::Butt, id);
    }
}
