//! Projection of a 3D layer: data → box → view → page.

use novaplot_render::kurbo::{Point, Rect, Vec2};

use crate::three_d::ThreeDAxes;

/// Weight of the height in [`ThreeDMap::sort_key`]: breaks ties between items at the same
/// horizontal depth (higher items are nearer when looking from above).
const HEIGHT_TIE: f64 = 1e-4;

/// Maps data (x, y, z) of a 3D layer to the page, for drawing and for interaction.
///
/// Data is first mapped onto the box (X onto −`half[0]` … `half[0]`, and so on), then rotated
/// into view coordinates (see [`crate::three_d`] for the formulas) and finally scaled to points
/// around [`ThreeDMap::center`]. Scale and centre are chosen so the projected box fills the
/// plot area for the current angles.
///
/// For rotating by mouse drag, a GUI changes the layer's angles with
/// [`ThreeDAxes::rotate_by`] and builds the scene again. For a quick preview while dragging
/// it can call [`ThreeDMap::with_angles`] (which keeps scale and centre, so the box does not
/// change size under the cursor) and project a few points such as
/// [`ThreeDMap::box_corners`] itself. [`ThreeDMap::to_floor`] picks the data point on the
/// floor of the box under the cursor.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ThreeDMap {
    /// Data ranges (start, end) of X, Y and Z, mapped onto the box.
    pub ranges: [(f64, f64); 3],
    /// Half extents of the box in box units (1, depth ratio, height ratio).
    pub half: [f64; 3],
    /// Azimuth in degrees.
    pub azimuth: f64,
    /// Elevation in degrees.
    pub elevation: f64,
    /// Camera distance in box units for perspective projection; `None` = parallel projection.
    pub distance: Option<f64>,
    /// Page position of the centre of the box in points.
    pub center: Point,
    /// Points per box unit.
    pub scale: f64,
}

/// Projected position of a box point: page position and depth (box units, larger = farther).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Projected {
    /// Page position in points.
    pub page: Point,
    /// Depth along the viewing direction in box units.
    pub depth: f64,
}

impl ThreeDMap {
    /// The map of a layer with settings `axes` and data `ranges`, with the projected box
    /// centred in `rect` and, at 100 % zoom, just filling it.
    pub fn new(axes: &ThreeDAxes, ranges: [(f64, f64); 3], rect: Rect) -> Self {
        let half = axes.half_extents();
        let radius = half.iter().map(|h| h * h).sum::<f64>().sqrt();
        // The camera stays outside the box.
        let distance = axes.perspective.then(|| {
            let d = if axes.distance.is_finite() {
                axes.distance
            } else {
                5.0
            };
            d.max(radius * 1.2)
        });
        let zoom = if axes.zoom.is_finite() && axes.zoom > 0.0 {
            axes.zoom / 100.0
        } else {
            1.0
        };
        let finite = |v: f64, d: f64| if v.is_finite() { v } else { d };
        let mut map = Self {
            ranges,
            half,
            azimuth: finite(axes.azimuth, 0.0),
            elevation: finite(axes.elevation, 0.0).clamp(-90.0, 90.0),
            distance,
            center: Point::ZERO,
            scale: 1.0,
        };
        // Bounds of the projected corners at scale 1; the page position scales linearly.
        let mut bounds: Option<Rect> = None;
        for c in map.box_corners() {
            let p = map.project_box(c).page;
            bounds = Some(bounds.map_or(Rect::from_points(p, p), |r| r.union_pt(p)));
        }
        let bounds = bounds.unwrap_or_default();
        let fit = (rect.width().max(1.0) / bounds.width().max(1e-9))
            .min(rect.height().max(1.0) / bounds.height().max(1e-9));
        map.scale = zoom * fit;
        map.center = rect.center() - bounds.center().to_vec2() * map.scale;
        map
    }

    /// The same map seen from other angles (degrees).
    pub fn with_angles(&self, azimuth: f64, elevation: f64) -> Self {
        Self {
            azimuth,
            elevation: elevation.clamp(-90.0, 90.0),
            ..*self
        }
    }

    /// (cos φ, sin φ, cos θ, sin θ) of azimuth φ and elevation θ.
    fn trig(&self) -> (f64, f64, f64, f64) {
        let (s, c) = self.azimuth.to_radians().sin_cos();
        let (se, ce) = self.elevation.to_radians().sin_cos();
        (c, s, ce, se)
    }

    /// Box coordinates of data point (`x`, `y`, `z`).
    pub fn to_box(&self, x: f64, y: f64, z: f64) -> [f64; 3] {
        let f = |v: f64, k: usize| {
            let (lo, hi) = self.ranges[k];
            let t = if hi != lo { (v - lo) / (hi - lo) } else { 0.5 };
            (2.0 * t - 1.0) * self.half[k]
        };
        [f(x, 0), f(y, 1), f(z, 2)]
    }

    /// Data coordinates of box point `b` (inverse of [`ThreeDMap::to_box`]).
    pub fn from_box(&self, b: [f64; 3]) -> [f64; 3] {
        std::array::from_fn(|k| {
            let (lo, hi) = self.ranges[k];
            lo + (b[k] / self.half[k] + 1.0) / 2.0 * (hi - lo)
        })
    }

    /// View coordinates (h, v, depth) of box point `b` before perspective, in box units:
    /// h to the right, v up, depth away from the viewer.
    pub fn view(&self, b: [f64; 3]) -> [f64; 3] {
        let (c, s, ce, se) = self.trig();
        let h = b[0] * c + b[1] * s;
        let d = -b[0] * s + b[1] * c;
        [h, b[2] * ce + d * se, d * ce - b[2] * se]
    }

    /// Page position and depth of box point `b`.
    pub fn project_box(&self, b: [f64; 3]) -> Projected {
        let [h, v, depth] = self.view(b);
        let f = self.distance.map_or(1.0, |d| d / (d + depth).max(1e-9));
        Projected {
            page: Point::new(
                self.center.x + h * f * self.scale,
                self.center.y - v * f * self.scale,
            ),
            depth,
        }
    }

    /// Page position and depth of data point (`x`, `y`, `z`).
    pub fn project(&self, x: f64, y: f64, z: f64) -> Projected {
        self.project_box(self.to_box(x, y, z))
    }

    /// Page position of data point (`x`, `y`, `z`) in points.
    pub fn to_page(&self, x: f64, y: f64, z: f64) -> Point {
        self.project(x, y, z).page
    }

    /// Box Z of the floor the walls and axes stand on: the bottom of the box when looking
    /// from above (or horizontally), the top when looking from below.
    pub fn floor_box_z(&self) -> f64 {
        if self.elevation >= 0.0 {
            -self.half[2]
        } else {
            self.half[2]
        }
    }

    /// Data Z of the floor (see [`ThreeDMap::floor_box_z`]).
    pub fn floor_z(&self) -> f64 {
        self.from_box([0.0, 0.0, self.floor_box_z()])[2]
    }

    /// Data (x, y) of the point on the floor plane under page position `p` (NaN when looking
    /// exactly horizontally, when the floor is seen edge-on).
    pub fn to_floor(&self, p: Point) -> (f64, f64) {
        let (c, s, ce, se) = self.trig();
        let bz = self.floor_box_z();
        let hh = (p.x - self.center.x) / self.scale;
        let vv = (self.center.y - p.y) / self.scale;
        let k = self.distance.map_or(0.0, |d| 1.0 / d);
        // h − H·k·depth = H and v − V·k·depth = V, both linear in the box x and y.
        let (a11, a12) = (c + hh * k * ce * s, s - hh * k * ce * c);
        let r1 = hh - hh * k * bz * se;
        let (a21, a22) = (-s * se + vv * k * ce * s, c * se - vv * k * ce * c);
        let r2 = vv - bz * ce - vv * k * bz * se;
        let det = a11 * a22 - a12 * a21;
        if det.abs() < 1e-9 {
            return (f64::NAN, f64::NAN);
        }
        let bx = (r1 * a22 - a12 * r2) / det;
        let by = (a11 * r2 - r1 * a21) / det;
        let d = self.from_box([bx, by, bz]);
        (d[0], d[1])
    }

    /// The eight corners of the box in box coordinates, index bits (x, y, z): bit 0 set =
    /// +X side, bit 1 = +Y, bit 2 = +Z.
    pub fn box_corners(&self) -> [[f64; 3]; 8] {
        std::array::from_fn(|i| {
            let sign = |bit: usize| if i & (1 << bit) != 0 { 1.0 } else { -1.0 };
            [
                sign(0) * self.half[0],
                sign(1) * self.half[1],
                sign(2) * self.half[2],
            ]
        })
    }

    /// Horizontal depth of box point `b` (larger = farther), used to sort the drawn items:
    /// surface cells, bars and points are drawn from back to front by their distance along
    /// the floor, which is exact for small cells of a height field and for grid-aligned bars
    /// in any elevation. Ties go to the height (higher is nearer when looking from above).
    pub fn sort_key(&self, b: [f64; 3]) -> f64 {
        let (c, s, _, se) = self.trig();
        let d = -b[0] * s + b[1] * c;
        d - HEIGHT_TIE * b[2] * se.signum()
    }

    /// Unit vector pointing from the box towards the viewer, in box coordinates.
    pub fn toward_viewer(&self) -> [f64; 3] {
        let (c, s, ce, se) = self.trig();
        [s * ce, -c * ce, se]
    }

    /// Unit vector to the light, in box coordinates: from the upper left in front of the
    /// viewer, so it turns with the camera.
    pub fn light(&self) -> [f64; 3] {
        let (c, s, ce, se) = self.trig();
        let right = [c, s, 0.0];
        let up = [-s * se, c * se, ce];
        let toward = self.toward_viewer();
        let l: [f64; 3] =
            std::array::from_fn(|k| -0.35 * right[k] + 0.55 * up[k] + 0.75 * toward[k]);
        normalize(l)
    }

    /// Page direction (unit vector) of box direction `dir` at box point `at`.
    pub fn page_direction(&self, at: [f64; 3], dir: [f64; 3]) -> Vec2 {
        let a = self.project_box(at).page;
        let tip: [f64; 3] = std::array::from_fn(|k| at[k] + dir[k] * 1e-3);
        let v = self.project_box(tip).page - a;
        let l = v.hypot();
        if l > 1e-12 { v / l } else { Vec2::ZERO }
    }
}

/// `v` scaled to length 1 (unchanged if zero).
pub(super) fn normalize(v: [f64; 3]) -> [f64; 3] {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if l > 0.0 { v.map(|c| c / l) } else { v }
}

/// Cross product.
pub(super) fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// Dot product.
pub(super) fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
