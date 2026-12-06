//! Pixel envelopes of many axis-parallel strokes (error bars, caps, drop lines) for drawing
//! at screen resolution.
//!
//! Strokes are given in a frame where they run along `y`: `(x, y0, y1)` is a segment from
//! `(x, y0)` to `(x, y1)`. Strokes whose `x` falls into the same bin of `1/SUBPIXELS` pixel
//! are merged where they overlap along `y` (or leave a gap of less than one bin), and each
//! merged run is drawn once, halfway between the smallest and the largest `x` of its strokes.
//! The result differs from drawing every stroke by less than one bin, far below what
//! anti-aliasing can show, with a number of strokes bounded by the pixel size of the view
//! instead of the number of points.

use novaplot_render::kurbo::Rect;

/// Bins per pixel.
const SUBPIXELS: f64 = 16.0;

/// Most bins (more fall back to drawing every stroke).
const MAX_BINS: usize = 1 << 24;

/// Calls `emit(x, y0, y1)` (with `y0 <= y1`) for the merged strokes of `segs` (see the
/// module docs), for a pixel size of `px` and strokes of half-width `half`. Strokes or parts
/// of strokes outside `view` (widened by the stroke) are left out, since the drawing is
/// clipped to it. Ends may come in either order.
pub(super) fn envelope(
    mut segs: Vec<(f64, f64, f64)>,
    px: f64,
    half: f64,
    view: Rect,
    mut emit: impl FnMut(f64, f64, f64),
) {
    let bin = px / SUBPIXELS;
    let margin = half.abs() + px;
    let (x_lo, x_hi) = (view.x0 - margin, view.x1 + margin);
    let (y_lo, y_hi) = (view.y0 - margin, view.y1 + margin);
    let first = (x_lo / bin).floor();
    let bins = (x_hi / bin).floor() - first + 1.0;
    let valid = bin > 0.0
        && [x_lo, x_hi, y_lo, y_hi, first]
            .iter()
            .all(|v| v.is_finite())
        && bins >= 1.0
        && bins <= MAX_BINS as f64;
    segs.retain_mut(|(x, a, b)| {
        let (y0, y1) = (a.min(*b).max(y_lo), a.max(*b).min(y_hi));
        (*a, *b) = (y0, y1);
        *x >= x_lo && *x <= x_hi && y1 > y0
    });
    if !valid {
        segs.into_iter().for_each(|(x, y0, y1)| emit(x, y0, y1));
        return;
    }
    let bins = bins as usize;
    let last = (bins - 1) as f64;
    let keys: Vec<u32> = segs
        .iter()
        .map(|s| ((s.0 / bin).floor() - first).clamp(0.0, last) as u32)
        .collect();
    // Merges `next` into the run `cur` (smallest and largest x, start, end) if they overlap
    // (strokes ordered by start); otherwise returns the finished run.
    let merge = |cur: &mut (f64, f64, f64, f64), (x, y0, y1): (f64, f64, f64)| {
        if y0 <= cur.3 + bin {
            *cur = (cur.0.min(x), cur.1.max(x), cur.2, cur.3.max(y1));
            None
        } else {
            Some(std::mem::replace(cur, (x, x, y0, y1)))
        }
    };
    let mut flush = |(x_min, x_max, y0, y1): (f64, f64, f64, f64)| {
        emit(f64::midpoint(x_min, x_max), y0, y1);
    };
    if segs.is_sorted_by(|a, b| a.1 <= b.1) {
        // Already ordered by start (e.g. caps of points in X order): one open run per bin.
        let mut open: Vec<Option<(f64, f64, f64, f64)>> = vec![None; bins];
        for (s, k) in segs.into_iter().zip(keys) {
            match &mut open[k as usize] {
                Some(cur) => {
                    if let Some(done) = merge(cur, s) {
                        flush(done);
                    }
                }
                run => *run = Some((s.0, s.0, s.1, s.2)),
            }
        }
        open.into_iter().flatten().for_each(flush);
        return;
    }
    // Group by bin (counting sort, unless the strokes come in bin order already, e.g. bars
    // of points in X order), then sort each group by start.
    let mut starts = vec![0u32; bins + 1];
    for &k in &keys {
        starts[k as usize + 1] += 1;
    }
    for k in 1..starts.len() {
        starts[k] += starts[k - 1];
    }
    let mut sorted = if keys.is_sorted() {
        segs
    } else {
        let mut sorted = vec![(0.0, 0.0, 0.0); segs.len()];
        let mut next = starts.clone();
        for (s, k) in segs.into_iter().zip(keys) {
            let k = k as usize;
            sorted[next[k] as usize] = s;
            next[k] += 1;
        }
        sorted
    };
    for k in 0..bins {
        let group = &mut sorted[starts[k] as usize..starts[k + 1] as usize];
        if group.is_empty() {
            continue;
        }
        group.sort_unstable_by(|a, b| a.1.total_cmp(&b.1));
        let (x, y0, y1) = group[0];
        let mut cur = (x, x, y0, y1);
        for &s in &group[1..] {
            if let Some(done) = merge(&mut cur, s) {
                flush(done);
            }
        }
        flush(cur);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(segs: &[(f64, f64, f64)], px: f64, half: f64) -> Vec<(f64, f64, f64)> {
        let mut out = Vec::new();
        let view = Rect::new(0.0, 0.0, 100.0, 100.0);
        envelope(segs.to_vec(), px, half, view, |x, a, b| out.push((x, a, b)));
        out
    }

    #[test]
    fn merges_overlapping_strokes_in_one_bin() {
        // Bin 1/16: 10.50 and 10.55 share one; [1.2, 3.5] and [3.4, 6.1] overlap, [8.5, 9]
        // does not.
        let out = run(
            &[(10.5, 1.2, 3.5), (10.55, 6.1, 3.4), (10.52, 8.5, 9.0)],
            1.0,
            0.1,
        );
        assert_eq!(out, vec![(10.525, 1.2, 6.1), (10.52, 8.5, 9.0)]);
        // A gap of less than one bin is closed.
        assert_eq!(
            run(&[(10.5, 1.0, 2.0), (10.5, 2.05, 3.0)], 1.0, 0.1),
            vec![(10.5, 1.0, 3.0)]
        );
    }

    #[test]
    fn keeps_strokes_in_other_bins_apart() {
        let out = run(&[(10.5, 1.0, 2.0), (10.6, 1.0, 2.0)], 1.0, 0.1);
        assert_eq!(out, vec![(10.5, 1.0, 2.0), (10.6, 1.0, 2.0)]);
    }

    #[test]
    fn leaves_out_strokes_outside_the_view() {
        let out = run(
            &[
                (-50.0, 1.0, 2.0),
                (50.0, -300.0, -200.0),
                (50.0, -300.0, 500.0),
            ],
            1.0,
            0.5,
        );
        assert_eq!(out, vec![(50.0, -1.5, 101.5)]);
    }

    #[test]
    fn draws_every_stroke_for_unusable_grids() {
        let out = run(&[(10.5, 1.0, 2.0), (10.5, 1.5, 3.0)], 0.0, 0.1);
        assert_eq!(out, vec![(10.5, 1.0, 2.0), (10.5, 1.5, 3.0)]);
    }
}
