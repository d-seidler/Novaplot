//! Layers in ternary coordinates: the triangle, its three axes and grids, and the data.
//!
//! See [`crate::ternary`] for the corners and sides. Lines between points are straight on the
//! page (a straight line in shares is straight in the triangle).

use novaplot_core::props::ObjectPath;
use novaplot_render::kurbo::{Affine, BezPath, Cap, Point, Rect, Vec2};
use novaplot_render::{Group, Primitive};
use novaplot_text::{Anchor, measure};

use super::axes::{AxisMap, PlotData};
use super::polar::anchor_towards;
use super::{Builder, LayerGeometry, draw_text, polyline, push_fill, push_line, text_style};
use crate::axis::{AxisSide, Scale};
use crate::graph::{Graph, Layer, PlotKind, PlotRole};
use crate::ternary::{TernaryAxis, normalize};

/// Maps shares (x, y, z) to page coordinates (points): x = 1 at the top corner, y = 1 at the
/// bottom-left corner, z = 1 at the bottom-right corner.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TernaryMap {
    /// Top corner (x = 1).
    pub top: Point,
    /// Bottom-left corner (y = 1).
    pub left: Point,
    /// Bottom-right corner (z = 1).
    pub right: Point,
}

impl TernaryMap {
    /// Page position of shares that already sum to 1 (outside the triangle for negative
    /// shares).
    pub fn at(&self, x: f64, y: f64, z: f64) -> Point {
        Point::new(
            x * self.top.x + y * self.left.x + z * self.right.x,
            x * self.top.y + y * self.left.y + z * self.right.y,
        )
    }

    /// Page position of a row with components `(x, y, z)`, normalised to sum 1; `None` if a
    /// component is missing or negative, or all are zero.
    pub fn to_page(&self, x: f64, y: f64, z: f64) -> Option<Point> {
        normalize(x, y, z).map(|(x, y, z)| self.at(x, y, z))
    }

    /// Shares (x, y, z) of page position `p` (barycentric coordinates; they sum to 1).
    pub fn to_data(&self, p: Point) -> (f64, f64, f64) {
        let (a, b, c) = (self.top, self.left, self.right);
        let det = (b.y - c.y) * (a.x - c.x) + (c.x - b.x) * (a.y - c.y);
        let x = ((b.y - c.y) * (p.x - c.x) + (c.x - b.x) * (p.y - c.y)) / det;
        let y = ((c.y - a.y) * (p.x - c.x) + (a.x - c.x) * (p.y - c.y)) / det;
        (x, y, 1.0 - x - y)
    }

    /// Closed path along the three sides.
    fn triangle(&self) -> BezPath {
        let mut path = polyline(&[self.top, self.left, self.right]);
        path.close_path();
        path
    }
}

/// The three components: axis settings, path segment, and the shares of a point at value `v`
/// on the axis's own side (`side`) and at the other end of its grid line (`far`).
struct Component<'a> {
    axis: &'a TernaryAxis,
    seg: &'static str,
    side: fn(f64) -> (f64, f64, f64),
    far: fn(f64) -> (f64, f64, f64),
}

/// Draws a layer in ternary coordinates (counterpart of `axes::draw_layer`).
pub(super) fn draw_ternary_layer(
    b: &mut Builder,
    out: &mut Vec<Primitive>,
    graph: &Graph,
    done: &[LayerGeometry],
    li: usize,
) -> LayerGeometry {
    let layer = &graph.layers[li];
    let lp = ObjectPath::root().child(format!("layer:{li}"));
    let tp = lp.child("ternary");
    let ta = &layer.ternary;
    let rect = super::axes::layer_rect(b, layer, done, li);
    let data: Vec<PlotData> = layer
        .plots
        .iter()
        .enumerate()
        .filter(|(_, p)| p.visible && ternary_kind(p.kind))
        .map(|(i, p)| super::axes::plot_data(b, i, p))
        .collect();
    let comps = [
        Component {
            axis: &ta.x,
            seg: "x",
            side: |v| (v, 1.0 - v, 0.0),
            far: |v| (v, 0.0, 1.0 - v),
        },
        Component {
            axis: &ta.y,
            seg: "y",
            side: |v| (0.0, v, 1.0 - v),
            far: |v| (1.0 - v, v, 0.0),
        },
        Component {
            axis: &ta.z,
            seg: "z",
            side: |v| (1.0 - v, 0.0, v),
            far: |v| (0.0, 1.0 - v, v),
        },
    ];
    let titles = axis_titles(b, layer, &data);

    // Room for tick labels and corner titles around the triangle.
    let tick = ta.tick_length.max(0.0);
    let gap = tick + ta.label_offset.max(0.0);
    let lab = comps.iter().map(|c| c.axis.font.size).fold(1.0, f64::max);
    let corner = gap + lab * 1.8;
    let title_w = |k: usize| {
        let t = &comps[k].axis.title_font;
        measure(&titles[k], &text_style(t)).width
    };
    let title_h = comps
        .iter()
        .map(|c| c.axis.title_font.size)
        .fold(1.0, f64::max)
        * 1.3;
    let s3 = 3f64.sqrt();
    let side_room = gap + lab * 2.2;
    let left = side_room.max(corner * s3 / 2.0 + title_w(1));
    let right = side_room.max(corner * s3 / 2.0 + title_w(2));
    let top = corner + title_h;
    let bottom = (corner / 2.0 + title_h).max(gap * s3 / 2.0 + lab * 1.3);
    let avail = Rect::new(
        rect.x0 + left,
        rect.y0 + top,
        (rect.x1 - right).max(rect.x0 + left + 10.0),
        (rect.y1 - bottom).max(rect.y0 + top + 10.0),
    );
    let side = avail.width().min(avail.height() * 2.0 / s3);
    let h = side * s3 / 2.0;
    let c = avail.center();
    let map = TernaryMap {
        top: Point::new(c.x, c.y - h / 2.0),
        left: Point::new(c.x - side / 2.0, c.y + h / 2.0),
        right: Point::new(c.x + side / 2.0, c.y + h / 2.0),
    };
    let at = |(x, y, z): (f64, f64, f64)| map.at(x, y, z);

    if layer.background.visible {
        let id = b.id(&lp);
        push_fill(out, map.triangle(), layer.background.color, id);
    }

    // Tick values: majors every 1/divisions, minors between them.
    let div = ta.divisions.clamp(1, 100) as usize;
    let sub = ta.minor_count.clamp(0, 20) as usize + 1;
    let n = div * sub;
    let ticks: Vec<(f64, bool)> = (0..=n)
        .map(|j| (j as f64 / n as f64, j % sub == 0))
        .collect();

    // Grids: lines of constant value across the triangle (not along its sides).
    for comp in &comps {
        let gp = tp.child(comp.seg).child("grid");
        for (style, major, seg) in [
            (&comp.axis.grid.minor, false, "minor"),
            (&comp.axis.grid.major, true, "major"),
        ] {
            let mut path = BezPath::new();
            for &(v, m) in &ticks {
                if m == major && v > 1e-9 && v < 1.0 - 1e-9 {
                    path.move_to(at((comp.side)(v)));
                    path.line_to(at((comp.far)(v)));
                }
            }
            let id = b.id(&gp.child(seg));
            push_line(out, path, style, Cap::Butt, id);
        }
    }

    let mut geometry = LayerGeometry {
        rect,
        x: AxisMap::new(0.0, 1.0, Scale::Linear, rect.x0, rect.x1),
        y: AxisMap::new(0.0, 1.0, Scale::Linear, rect.y1, rect.y0),
        x_axis: (li, AxisSide::Bottom),
        y_axis: (li, AxisSide::Left),
        x_step: 1.0 / div as f64,
        y_step: 1.0 / div as f64,
        polar: None,
        ternary: Some(map),
        three_d: None,
    };
    let below = |a: &crate::annotation::Annotation| {
        a.z_order == crate::annotation::ZOrder::Below && a.home_layer() == Some(li)
    };
    if graph.shapes.iter().any(below) {
        let mut all = done.to_vec();
        all.push(geometry.clone());
        super::annotations::draw_annotations(b, out, graph, &all, below);
    }

    // Data, clipped to the triangle.
    let mut items = Vec::new();
    for d in &data {
        let path = lp.child(format!("plot:{}", d.index));
        let id = b.id(&path);
        let z = (!d.plot.z_column.is_empty())
            .then(|| b.data.values(&d.plot.source, &d.plot.z_column))
            .flatten()
            .unwrap_or_else(|| std::sync::Arc::from([]));
        let len = d.len.min(z.len());
        let pts: Vec<Option<Point>> = (0..len)
            .map(|i| map.to_page(d.x[i], d.y[i], z[i]))
            .collect();
        let split = b.front_rows(li, d.index, &path);
        super::row_fragments::projected_trace(&mut items, d.plot, &pts, id, split, b.page);
    }
    if !items.is_empty() {
        if layer.clip {
            // Slightly larger than the triangle, so lines along the sides stay whole.
            let k = 1.0 + 1.0 / side.max(1.0);
            let centroid = map.at(1.0 / 3.0, 1.0 / 3.0, 1.0 / 3.0).to_vec2();
            let grow =
                Affine::translate(centroid) * Affine::scale(k) * Affine::translate(-centroid);
            let mut g = Group::new().with_clip(grow * map.triangle());
            g.children = items;
            out.push(g.into());
        } else {
            out.append(&mut items);
        }
    }

    // Sides, ticks, labels and titles.
    let dirs = [
        Vec2::new(-1.0, 0.0),
        unit(map.right - map.top),
        unit(map.top - map.left),
    ];
    let sides = [
        (map.left, map.top),
        (map.right, map.left),
        (map.top, map.right),
    ];
    let corners = [map.top, map.left, map.right];
    let centroid = map.at(1.0 / 3.0, 1.0 / 3.0, 1.0 / 3.0);
    for (k, comp) in comps.iter().enumerate() {
        let ap = tp.child(comp.seg);
        let mut path = polyline(&[sides[k].0, sides[k].1]);
        if tick > 0.0 {
            for &(v, major) in &ticks {
                let p = at((comp.side)(v));
                let len = if major { tick } else { tick / 2.0 };
                path.move_to(p);
                path.line_to(p + dirs[k] * len);
            }
        }
        let id = b.id(&ap.child("line"));
        push_line(out, path, &comp.axis.line, Cap::Butt, id);

        // The label settings live on the axis itself, so selecting a label selects the axis.
        let id = b.id(&ap);
        if comp.axis.labels_visible {
            let anchor = anchor_towards(dirs[k]);
            for &(v, _) in ticks.iter().filter(|t| t.1) {
                let pos = at((comp.side)(v)) + dirs[k] * gap;
                let text = tick_label(v * ta.total.whole());
                draw_text(out, pos, anchor, &text, &comp.axis.font, 0.0, id);
            }
        }
        let out_dir = unit(corners[k] - centroid);
        let anchor = match k {
            0 => Anchor::Bottom,
            1 => Anchor::TopRight,
            _ => Anchor::TopLeft,
        };
        let pos = corners[k] + out_dir * corner;
        draw_text(out, pos, anchor, &titles[k], &comp.axis.title_font, 0.0, id);
    }

    if layer.legend.visible {
        super::legend::draw_legend(b, out, graph, li, rect, &lp);
    }
    geometry.rect = rect;
    geometry
}

/// `true` for plot kinds drawn in ternary coordinates.
fn ternary_kind(kind: PlotKind) -> bool {
    matches!(
        kind,
        PlotKind::Line | PlotKind::Scatter | PlotKind::LineSymbol
    )
}

fn unit(v: Vec2) -> Vec2 {
    let l = v.hypot();
    if l > 0.0 { v / l } else { v }
}

/// Tick label of value `v` (a fraction or percentage), without trailing zeros.
fn tick_label(v: f64) -> String {
    let s = format!("{v:.4}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.into() }
}

/// Titles of the X, Y and Z axes: the axis's own title, else the long name (or short name) of
/// the column of the first drawn plot, else X, Y and Z.
fn axis_titles(b: &Builder, layer: &Layer, data: &[PlotData]) -> [String; 3] {
    let t = &layer.ternary;
    let own = [&t.x.title, &t.y.title, &t.z.title];
    let first = data.first().map(|d| d.plot);
    let column = |k: usize| -> Option<String> {
        let p = first?;
        let (sheet, col) = match k {
            0 => (p.sheet_of(PlotRole::X), p.column_of(PlotRole::X)),
            1 => (p.sheet_of(PlotRole::Y), p.column_of(PlotRole::Y)),
            _ => (p.source.as_str(), p.z_column.as_str()),
        };
        if col.is_empty() {
            return None;
        }
        let long = b.data.label(sheet, col).map(|l| l.0).unwrap_or_default();
        Some(if long.is_empty() {
            col.to_owned()
        } else {
            long
        })
    };
    std::array::from_fn(|k| {
        if !own[k].is_empty() {
            own[k].clone()
        } else {
            column(k).unwrap_or_else(|| ["X", "Y", "Z"][k].to_owned())
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn barycentric_round_trip() {
        let m = TernaryMap {
            top: Point::new(50.0, 0.0),
            left: Point::new(0.0, 86.0),
            right: Point::new(100.0, 86.0),
        };
        let p = m.to_page(0.2, 0.3, 0.5).unwrap();
        let (x, y, z) = m.to_data(p);
        assert!((x - 0.2).abs() < 1e-12 && (y - 0.3).abs() < 1e-12 && (z - 0.5).abs() < 1e-12);
        assert_eq!(tick_label(0.2), "0.2");
        assert_eq!(tick_label(100.0), "100");
        assert_eq!(tick_label(0.0), "0");
    }
}
