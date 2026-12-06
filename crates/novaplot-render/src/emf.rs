//! EMF backend: a Windows Enhanced Metafile ([MS-EMF]) for one vector page.
//!
//! Logical units are 1/100 pt (`MM_ANISOTROPIC`, 75 logical units per device pixel at 96 dpi),
//! y down, origin at the top left of the page. Group transforms are applied to the coordinates
//! before writing (paths, clips and pen sizes); only images under a rotating or shearing
//! transform use a world transform. Pens and brushes live in two fixed handle slots and are
//! only recreated when they change; clipping is tracked as a stack of clip paths and reapplied
//! lazily, so no `SaveDC`/`RestoreDC` is needed.

use kurbo::{Affine, BezPath, Cap, Join, Point, Rect};
use peniko::Fill;

use crate::RenderError;
use crate::eps::{blend_on_white, elevate, on_white};
use crate::scene::{FillPath, Group, Image, Primitive, Scene, StrokePath};
use crate::vector::{GridPt, Seg, dashes_valid, for_each_seg, usable_transform};

/// Logical units per point.
const UNITS: f64 = 100.0;
/// Logical units per device pixel (96 dpi: 1 px = 0.75 pt).
const PX: i64 = 75;
/// Largest page side in points (keeps every header field within `i32`).
const MAX_PAGE: f64 = 1e7;
/// GDI keeps coordinates within 27 bits; larger grid coordinates are clamped.
const COORD_LIMIT: i64 = (1 << 27) - 1;

const EMR_HEADER: u32 = 1;
const EMR_POLYBEZIERTO: u32 = 5;
const EMR_POLYLINETO: u32 = 6;
const EMR_SETWINDOWEXTEX: u32 = 9;
const EMR_SETVIEWPORTEXTEX: u32 = 11;
const EMR_EOF: u32 = 14;
const EMR_SETMAPMODE: u32 = 17;
const EMR_SETBKMODE: u32 = 18;
const EMR_SETPOLYFILLMODE: u32 = 19;
const EMR_MOVETOEX: u32 = 27;
const EMR_SETWORLDTRANSFORM: u32 = 35;
const EMR_MODIFYWORLDTRANSFORM: u32 = 36;
const EMR_SELECTOBJECT: u32 = 37;
const EMR_CREATEBRUSHINDIRECT: u32 = 39;
const EMR_DELETEOBJECT: u32 = 40;
const EMR_SETMITERLIMIT: u32 = 58;
const EMR_BEGINPATH: u32 = 59;
const EMR_ENDPATH: u32 = 60;
const EMR_CLOSEFIGURE: u32 = 61;
const EMR_FILLPATH: u32 = 62;
const EMR_STROKEANDFILLPATH: u32 = 63;
const EMR_STROKEPATH: u32 = 64;
const EMR_SELECTCLIPPATH: u32 = 67;
const EMR_EXTSELECTCLIPRGN: u32 = 75;
const EMR_STRETCHDIBITS: u32 = 81;
const EMR_EXTCREATEPEN: u32 = 95;

const MM_ANISOTROPIC: u32 = 8;
const TRANSPARENT: u32 = 1;
const ALTERNATE: u32 = 1;
const WINDING: u32 = 2;
const RGN_AND: u32 = 1;
const RGN_COPY: u32 = 5;
const MWT_IDENTITY: u32 = 1;
const NULL_BRUSH: u32 = 0x8000_0005;
const NULL_PEN: u32 = 0x8000_0008;
const BRUSH: u32 = 1;
const PEN: u32 = 2;
const PS_GEOMETRIC: u32 = 0x0001_0000;
const PS_USERSTYLE: u32 = 7;
const PS_ENDCAP_SQUARE: u32 = 0x0100;
const PS_ENDCAP_FLAT: u32 = 0x0200;
const PS_JOIN_BEVEL: u32 = 0x1000;
const PS_JOIN_MITER: u32 = 0x2000;
/// GDI accepts at most 16 entries in a user dash style.
const MAX_DASHES: usize = 16;

/// Serialises `scene` as a Windows Enhanced Metafile ([MS-EMF]).
///
/// The reference device has the page size in pixels at 96 dpi (rounded up), the frame is the
/// page size in 0.01 mm, and drawing uses logical units of 1/100 pt. Paths become
/// `EMR_BEGINPATH` … `EMR_ENDPATH` brackets (`EMR_POLYLINETO`, `EMR_POLYBEZIERTO`, quadratic
/// segments elevated to cubics) filled and/or stroked with solid brushes and geometric pens,
/// group clips become `EMR_SELECTCLIPPATH`, and images 24-bit `EMR_STRETCHDIBITS` bitmaps. A
/// fill directly followed by a stroke of the same path is written as one
/// `EMR_STROKEANDFILLPATH`. As in the other backends, strokes use `style.start_cap` for both
/// ends, non-finite points break a path into pieces, and groups with a non-finite or singular
/// transform are left out. A page side that is not a finite number in (0, 10^7] pt fails.
///
/// Approximations, since EMF paths have no alpha and pens no transform:
/// - partially transparent fills, strokes and image pixels are blended against white (as if
///   drawn on a white page); fully transparent paint is left out;
/// - under a non-uniform or shearing group transform, stroke widths and dashes are scaled by
///   the square root of the transform's area scale;
/// - the dash offset is applied by rotating the dash pattern (an offset inside a gap starts
///   the pattern with a zero-length dash), zero-length entries become 1/100 pt, and patterns
///   that would need more than 16 entries are drawn without offset or, beyond that, solid;
/// - the miter limit is rounded to an integer, and coordinates are clamped to ±2^27 logical
///   units (about ±1.3·10^6 pt).
///
/// The output is deterministic.
pub fn render_emf(scene: &Scene) -> Result<Vec<u8>, RenderError> {
    let (w, h) = (scene.width_pt, scene.height_pt);
    let valid = |v: f64| v.is_finite() && v > 0.0 && v <= MAX_PAGE;
    if !(valid(w) && valid(h)) {
        return Err(RenderError::InvalidPageSize {
            width: w,
            height: h,
        });
    }
    let px = |v: f64| ((v * 96.0 / 72.0).ceil() as i32).max(1);
    let (wpx, hpx) = (px(w), px(h));
    let mut e = Emf::default();
    // Header, patched in `finish`.
    let at = e.begin(EMR_HEADER);
    e.rect([0, 0, wpx - 1, hpx - 1]);
    let frame = |v: f64| (v * 2540.0 / 72.0).round() as i32;
    e.rect([0, 0, frame(w), frame(h)]);
    e.u32(0x464D_4520); // " EMF"
    e.u32(0x0001_0000);
    e.u32(0); // nBytes
    e.u32(0); // nRecords
    e.out.extend_from_slice(&3u16.to_le_bytes()); // nHandles: index 0 plus brush and pen
    e.out.extend_from_slice(&0u16.to_le_bytes());
    e.u32s(&[0, 0, 0]); // no description, no palette
    let mm = |p: i32| ((f64::from(p) * 25.4 / 96.0).round() as i32).max(1);
    let um = |p: i32| (f64::from(p) * 25400.0 / 96.0).round() as u32;
    e.u32s(&[wpx as u32, hpx as u32, mm(wpx) as u32, mm(hpx) as u32]);
    e.u32s(&[0, 0, 0]); // no pixel format, no OpenGL
    e.u32s(&[um(wpx), um(hpx)]);
    e.end(at);

    e.simple(EMR_SETMAPMODE, &[MM_ANISOTROPIC]);
    let ext = |p: i32| (i64::from(p) * PX) as u32;
    e.simple(EMR_SETWINDOWEXTEX, &[ext(wpx), ext(hpx)]);
    e.simple(EMR_SETVIEWPORTEXTEX, &[wpx as u32, hpx as u32]);
    e.simple(EMR_SETBKMODE, &[TRANSPARENT]);
    if let Some(bg) = scene.background {
        let page = Rect::new(0.0, 0.0, w, h);
        let mut path = BezPath::new();
        path.move_to(page.origin());
        path.line_to((w, 0.0));
        path.line_to((w, h));
        path.line_to((0.0, h));
        path.close_path();
        e.fill(&FillPath::new(path, bg), Affine::IDENTITY);
    }
    e.items(&scene.items, Affine::IDENTITY);
    Ok(e.finish())
}

/// A geometric pen as written.
#[derive(Clone, PartialEq)]
struct Pen {
    style: u32,
    width: u32,
    color: [u8; 3],
    dashes: Vec<u32>,
}

#[derive(Default)]
struct Emf {
    out: Vec<u8>,
    records: u32,
    brush: Option<[u8; 3]>,
    pen: Option<Pen>,
    miter: Option<u32>,
    fill_mode: Option<u32>,
    /// Clip paths of the enclosing groups in logical page coordinates, with unique ids.
    clips: Vec<(u64, BezPath)>,
    /// Ids of the clip paths currently intersected into the clip region, in order.
    applied: Vec<u64>,
    next_clip: u64,
}

impl Emf {
    fn items(&mut self, items: &[Primitive], t: Affine) {
        let mut i = 0;
        while i < items.len() {
            match &items[i] {
                Primitive::FillPath(p) => {
                    if let Some(Primitive::StrokePath(s)) = items.get(i + 1)
                        && s.path == p.path
                        && self.fill_and_stroke(p, s, t)
                    {
                        i += 1;
                    } else {
                        self.fill(p, t);
                    }
                }
                Primitive::StrokePath(p) => self.stroke(p, t),
                Primitive::Group(g) => self.group(g, t),
                Primitive::Image(img) => self.image(img, t),
            }
            i += 1;
        }
    }

    fn fill(&mut self, p: &FillPath, t: Affine) {
        let Some(rgb) = on_white(p.color) else {
            return;
        };
        self.sync_clip();
        let mark = self.mark();
        match self.path(&(t * p.path.clone())) {
            // As in the PDF backend, shapes without area are not filled.
            Some(b) if has_area(b) => {
                self.select_brush(rgb);
                self.set_fill_mode(p.fill_rule);
                self.bounds_record(EMR_FILLPATH, b);
            }
            _ => self.reset(mark),
        }
    }

    fn stroke(&mut self, p: &StrokePath, t: Affine) {
        let Some(pen) = pen(p, t) else {
            return;
        };
        self.sync_clip();
        if let Some(b) = self.path(&(t * p.path.clone())) {
            self.select_pen(pen, p.style.miter_limit);
            self.bounds_record(EMR_STROKEPATH, b);
        }
    }

    /// Fills and strokes the same path with one record; `false` (writing nothing) if the
    /// fill or the stroke is invisible.
    fn fill_and_stroke(&mut self, f: &FillPath, s: &StrokePath, t: Affine) -> bool {
        let (Some(rgb), Some(pen)) = (on_white(f.color), pen(s, t)) else {
            return false;
        };
        self.sync_clip();
        let Some(b) = self.path(&(t * f.path.clone())) else {
            return true;
        };
        self.select_pen(pen, s.style.miter_limit);
        if has_area(b) {
            self.select_brush(rgb);
            self.set_fill_mode(f.fill_rule);
            self.bounds_record(EMR_STROKEANDFILLPATH, b);
        } else {
            self.bounds_record(EMR_STROKEPATH, b);
        }
        true
    }

    fn group(&mut self, g: &Group, t: Affine) {
        if !usable_transform(g.transform) {
            return;
        }
        let inner = t * g.transform;
        let clipped = if let Some(clip) = &g.clip {
            let clip = inner * clip.clone();
            let mut empty = true;
            for_each_seg(&clip, UNITS, |_| empty = false);
            if empty {
                // An empty clip outline clips everything away.
                return;
            }
            self.next_clip += 1;
            self.clips.push((self.next_clip, clip));
            true
        } else {
            false
        };
        self.items(&g.children, inner);
        if clipped {
            self.clips.pop();
        }
    }

    fn image(&mut self, img: &Image, t: Affine) {
        let r = img.dest.abs();
        let finite = [r.x0, r.y0, r.x1, r.y1].iter().all(|v| v.is_finite());
        if !(finite && r.width() > 0.0 && r.height() > 0.0) {
            return;
        }
        let [a, b, c, d, e, f] = t.as_coeffs();
        // Axis-aligned placements are mapped directly (a negative extent mirrors the image);
        // others draw the untransformed rectangle under a world transform.
        let axis = b == 0.0 && c == 0.0;
        let (p0, p1) = if axis {
            (t * Point::new(r.x0, r.y0), t * Point::new(r.x1, r.y1))
        } else {
            (Point::new(r.x0, r.y0), Point::new(r.x1, r.y1))
        };
        let [x0, y0, x1, y1] = [p0.x, p0.y, p1.x, p1.y].map(logical);
        if x0 == x1 || y0 == y1 {
            return;
        }
        let page = t.transform_rect_bbox(r);
        let bounds = [page.x0, page.y0, page.x1, page.y1].map(logical);
        self.sync_clip();
        if !axis {
            let at = self.begin(EMR_SETWORLDTRANSFORM);
            self.xform([a, b, c, d, e * UNITS, f * UNITS]);
            self.end(at);
        }
        let (iw, ih) = (img.image.width(), img.image.height());
        let row = (iw as usize * 3).next_multiple_of(4);
        let mut bits = vec![0u8; row * ih as usize];
        // Bottom-up rows of BGR pixels.
        for (y, src) in img.image.data().chunks_exact(iw as usize * 4).enumerate() {
            let dst = &mut bits[(ih as usize - 1 - y) * row..][..iw as usize * 3];
            for (p, q) in src
                .as_chunks::<4>()
                .0
                .iter()
                .zip(dst.as_chunks_mut::<3>().0)
            {
                let [r, g, b] = blend_on_white([p[0], p[1], p[2]], p[3]);
                *q = [b, g, r];
            }
        }
        let at = self.begin(EMR_STRETCHDIBITS);
        self.rect(device(bounds));
        self.i32s(&[x0, y0, 0, 0, iw as i32, ih as i32]);
        // Bitmap info right after the 80-byte fixed part, then the bits.
        self.u32s(&[80, 40, 120, bits.len() as u32]);
        self.u32s(&[0, 0x00CC_0020]); // DIB_RGB_COLORS, SRCCOPY
        self.i32s(&[x1 - x0, y1 - y0]);
        // BITMAPINFOHEADER: 24 bpp, BI_RGB.
        self.u32s(&[40, iw, ih]);
        self.out.extend_from_slice(&1u16.to_le_bytes());
        self.out.extend_from_slice(&24u16.to_le_bytes());
        self.u32s(&[0, bits.len() as u32, 0, 0, 0, 0]);
        self.out.extend_from_slice(&bits);
        self.end(at);
        if !axis {
            let at = self.begin(EMR_MODIFYWORLDTRANSFORM);
            self.xform([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
            self.u32(MWT_IDENTITY);
            self.end(at);
        }
    }

    /// Brings the clip region in line with the enclosing groups' clip paths.
    fn sync_clip(&mut self) {
        let keep = self
            .applied
            .iter()
            .zip(&self.clips)
            .take_while(|(a, (b, _))| *a == b)
            .count();
        if keep < self.applied.len() {
            // RGN_COPY without region data restores the default (no) clip region.
            self.simple(EMR_EXTSELECTCLIPRGN, &[0, RGN_COPY]);
            self.applied.clear();
        }
        while self.applied.len() < self.clips.len() {
            let (id, clip) = self.clips[self.applied.len()].clone();
            // Clip paths use the non-zero rule.
            self.set_fill_mode(Fill::NonZero);
            if self.path(&clip).is_some() {
                let mode = if self.applied.is_empty() {
                    RGN_COPY
                } else {
                    RGN_AND
                };
                self.simple(EMR_SELECTCLIPPATH, &[mode]);
            }
            self.applied.push(id);
        }
    }

    fn select_brush(&mut self, rgb: [u8; 3]) {
        if self.brush == Some(rgb) {
            return;
        }
        if self.brush.is_some() {
            self.simple(EMR_SELECTOBJECT, &[NULL_BRUSH]);
            self.simple(EMR_DELETEOBJECT, &[BRUSH]);
        }
        // LogBrush: BS_SOLID, colour, no hatch.
        self.simple(EMR_CREATEBRUSHINDIRECT, &[BRUSH, 0, colorref(rgb), 0]);
        self.simple(EMR_SELECTOBJECT, &[BRUSH]);
        self.brush = Some(rgb);
    }

    fn select_pen(&mut self, pen: Pen, miter_limit: f64) {
        if pen.style & PS_JOIN_MITER != 0 {
            let miter = if miter_limit.is_finite() {
                miter_limit.clamp(1.0, 1e6).round() as u32
            } else {
                10
            };
            if self.miter != Some(miter) {
                self.simple(EMR_SETMITERLIMIT, &[miter]);
                self.miter = Some(miter);
            }
        }
        if self.pen.as_ref() == Some(&pen) {
            return;
        }
        if self.pen.is_some() {
            self.simple(EMR_SELECTOBJECT, &[NULL_PEN]);
            self.simple(EMR_DELETEOBJECT, &[PEN]);
        }
        let at = self.begin(EMR_EXTCREATEPEN);
        // No brush bitmap; LogPenEx with a solid brush.
        self.u32s(&[PEN, 0, 0, 0, 0]);
        self.u32s(&[pen.style, pen.width, 0, colorref(pen.color), 0]);
        self.u32(pen.dashes.len() as u32);
        self.u32s(&pen.dashes);
        self.end(at);
        self.simple(EMR_SELECTOBJECT, &[PEN]);
        self.pen = Some(pen);
    }

    fn set_fill_mode(&mut self, rule: Fill) {
        let mode = match rule {
            Fill::NonZero => WINDING,
            Fill::EvenOdd => ALTERNATE,
        };
        if self.fill_mode != Some(mode) {
            self.simple(EMR_SETPOLYFILLMODE, &[mode]);
            self.fill_mode = Some(mode);
        }
    }

    /// Writes `path` (logical page coordinates in points) as a path bracket; returns its
    /// logical bounding box, or `None` (writing nothing) if it has no segment.
    fn path(&mut self, path: &BezPath) -> Option<[i32; 4]> {
        let mut segs = Vec::new();
        for_each_seg(path, UNITS, |s| segs.push(s));
        if segs.is_empty() {
            return None;
        }
        self.simple(EMR_BEGINPATH, &[]);
        let mut bbox = [i32::MAX, i32::MAX, i32::MIN, i32::MIN];
        let mut run = Vec::new();
        let mut kind = EMR_POLYLINETO;
        let mut cur: GridPt = (0, 0);
        for seg in segs {
            let (next, pts) = match seg {
                Seg::Move(p) => {
                    self.flush(kind, &mut run);
                    let q = clamp(p);
                    grow(&mut bbox, q);
                    let at = self.begin(EMR_MOVETOEX);
                    self.i32s(&[q.0, q.1]);
                    self.end(at);
                    cur = p;
                    continue;
                }
                Seg::Close => {
                    self.flush(kind, &mut run);
                    self.simple(EMR_CLOSEFIGURE, &[]);
                    continue;
                }
                Seg::Line(p) => (EMR_POLYLINETO, vec![p]),
                Seg::Quad(a, p) => {
                    let [c1, c2] = elevate(cur, a, p);
                    (EMR_POLYBEZIERTO, vec![c1, c2, p])
                }
                Seg::Cubic(a, b, p) => (EMR_POLYBEZIERTO, vec![a, b, p]),
            };
            if next != kind {
                self.flush(kind, &mut run);
                kind = next;
            }
            cur = pts[pts.len() - 1];
            for p in pts {
                let q = clamp(p);
                grow(&mut bbox, q);
                run.push(q);
            }
        }
        self.flush(kind, &mut run);
        self.simple(EMR_ENDPATH, &[]);
        Some(bbox)
    }

    /// Writes the collected points as one `EMR_POLYLINETO` or `EMR_POLYBEZIERTO`.
    fn flush(&mut self, kind: u32, run: &mut Vec<(i32, i32)>) {
        if run.is_empty() {
            return;
        }
        let mut b = [i32::MAX, i32::MAX, i32::MIN, i32::MIN];
        for &p in run.iter() {
            grow(&mut b, p);
        }
        let at = self.begin(kind);
        self.rect(device(b));
        self.u32(run.len() as u32);
        for &(x, y) in run.iter() {
            self.i32s(&[x, y]);
        }
        self.end(at);
        run.clear();
    }

    /// A record holding only device bounds of the logical box `b` (fill/stroke records).
    fn bounds_record(&mut self, kind: u32, b: [i32; 4]) {
        let at = self.begin(kind);
        self.rect(device(b));
        self.end(at);
    }

    fn mark(&self) -> (usize, u32) {
        (self.out.len(), self.records)
    }

    fn reset(&mut self, mark: (usize, u32)) {
        self.out.truncate(mark.0);
        self.records = mark.1;
    }

    /// Starts a record; returns its offset for [`Emf::end`].
    fn begin(&mut self, kind: u32) -> usize {
        let at = self.out.len();
        self.u32s(&[kind, 0]);
        at
    }

    /// Pads the record to a multiple of 4 bytes and fills in its size.
    fn end(&mut self, at: usize) {
        while !self.out.len().is_multiple_of(4) {
            self.out.push(0);
        }
        let size = (self.out.len() - at) as u32;
        self.out[at + 4..at + 8].copy_from_slice(&size.to_le_bytes());
        self.records += 1;
    }

    fn simple(&mut self, kind: u32, fields: &[u32]) {
        let at = self.begin(kind);
        self.u32s(fields);
        self.end(at);
    }

    fn u32(&mut self, v: u32) {
        self.out.extend_from_slice(&v.to_le_bytes());
    }

    fn u32s(&mut self, v: &[u32]) {
        for &v in v {
            self.u32(v);
        }
    }

    fn i32s(&mut self, v: &[i32]) {
        for &v in v {
            self.out.extend_from_slice(&v.to_le_bytes());
        }
    }

    fn rect(&mut self, r: [i32; 4]) {
        self.i32s(&r);
    }

    fn xform(&mut self, m: [f64; 6]) {
        for v in m {
            self.out.extend_from_slice(&(v as f32).to_le_bytes());
        }
    }

    /// Releases the objects, appends `EMR_EOF` and fills in the header totals.
    fn finish(mut self) -> Vec<u8> {
        if self.brush.is_some() {
            self.simple(EMR_SELECTOBJECT, &[NULL_BRUSH]);
            self.simple(EMR_DELETEOBJECT, &[BRUSH]);
        }
        if self.pen.is_some() {
            self.simple(EMR_SELECTOBJECT, &[NULL_PEN]);
            self.simple(EMR_DELETEOBJECT, &[PEN]);
        }
        // No palette entries; offPalEntries points at nSizeLast; nSizeLast = record size.
        self.simple(EMR_EOF, &[0, 16, 20]);
        let len = self.out.len() as u32;
        self.out[48..52].copy_from_slice(&len.to_le_bytes());
        self.out[52..56].copy_from_slice(&self.records.to_le_bytes());
        self.out
    }
}

/// The pen for `p` under the accumulated transform `t`; `None` if the stroke is invisible.
fn pen(p: &StrokePath, t: Affine) -> Option<Pen> {
    let color = on_white(p.color)?;
    let s = &p.style;
    // A zero width draws nothing, as in the other backends.
    if !(s.width.is_finite() && s.width != 0.0) {
        return None;
    }
    let k = t.determinant().abs().sqrt() * UNITS;
    let units = |v: f64| {
        let n = (v * k).round();
        if n.is_finite() {
            n.clamp(0.0, COORD_LIMIT as f64) as u64
        } else {
            0
        }
    };
    let width = units(s.width.abs()).max(1) as u32;
    let cap = match s.start_cap {
        Cap::Butt => PS_ENDCAP_FLAT,
        Cap::Round => 0,
        Cap::Square => PS_ENDCAP_SQUARE,
    };
    let join = match s.join {
        Join::Miter => PS_JOIN_MITER,
        Join::Round => 0,
        Join::Bevel => PS_JOIN_BEVEL,
    };
    let mut dashes = Vec::new();
    if dashes_valid(&s.dash_pattern) {
        let d: Vec<u64> = s.dash_pattern.iter().map(|&d| units(d)).collect();
        if d.iter().sum::<u64>() > 0 {
            let offset = (s.dash_offset * k).round();
            let offset = if offset.is_finite() {
                offset.clamp(-1e15, 1e15) as i64
            } else {
                0
            };
            dashes = rotate_dashes(d, offset);
        }
    }
    let style = PS_GEOMETRIC | cap | join | if dashes.is_empty() { 0 } else { PS_USERSTYLE };
    Some(Pen {
        style,
        width,
        color,
        dashes: dashes.into_iter().map(|d| d.max(1) as u32).collect(),
    })
}

/// Turns a dash pattern (positive sum) and offset into an EMF user style: an even number of
/// entries starting with a dash, at most [`MAX_DASHES`]; empty means solid.
///
/// An odd pattern is repeated once (as SVG and PostScript do). The offset rotates the pattern;
/// the entry it falls into is split, with a zero-length gap (or, inside a gap, a zero-length
/// dash) keeping dashes and gaps alternating.
fn rotate_dashes(mut d: Vec<u64>, offset: i64) -> Vec<u64> {
    if d.len() % 2 == 1 {
        d = d.repeat(2);
    }
    let period: u64 = d.iter().sum();
    let mut o = offset.rem_euclid(period as i64) as u64;
    let n = d.len();
    let rotated = if o == 0 {
        d.clone()
    } else {
        let mut i = 0;
        while o >= d[i] {
            o -= d[i];
            i += 1;
        }
        let mut out = Vec::with_capacity(n + 2);
        if i % 2 == 1 {
            out.push(0);
        }
        out.push(d[i] - o);
        out.extend((1..n).map(|k| d[(i + k) % n]));
        out.push(o);
        if i % 2 == 0 {
            out.push(0);
        }
        out
    };
    if rotated.len() <= MAX_DASHES {
        rotated
    } else if n <= MAX_DASHES {
        d
    } else {
        Vec::new()
    }
}

fn has_area(b: [i32; 4]) -> bool {
    b[0] < b[2] && b[1] < b[3]
}

fn grow(b: &mut [i32; 4], p: (i32, i32)) {
    *b = [b[0].min(p.0), b[1].min(p.1), b[2].max(p.0), b[3].max(p.1)];
}

fn clamp(p: GridPt) -> (i32, i32) {
    let c = |v: i64| v.clamp(-COORD_LIMIT, COORD_LIMIT) as i32;
    (c(p.0), c(p.1))
}

/// Points to logical units, rounded and clamped.
fn logical(v: f64) -> i32 {
    let n = (v * UNITS).round();
    if n.is_finite() {
        n.clamp(-COORD_LIMIT as f64, COORD_LIMIT as f64) as i32
    } else {
        0
    }
}

/// Device-pixel bounds (inclusive) of a logical box.
fn device(b: [i32; 4]) -> [i32; 4] {
    let px = PX as i32;
    [
        b[0].div_euclid(px),
        b[1].div_euclid(px),
        (b[2] + px - 1).div_euclid(px),
        (b[3] + px - 1).div_euclid(px),
    ]
}

/// `COLORREF`: 0x00BBGGRR.
fn colorref(rgb: [u8; 3]) -> u32 {
    u32::from_le_bytes([rgb[0], rgb[1], rgb[2], 0])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::demo_scene;
    use crate::scene::RgbaImage;
    use kurbo::{Shape, Stroke};
    use peniko::Color;

    /// One parsed record: type and payload (after type and size).
    struct Record<'a> {
        kind: u32,
        data: &'a [u8],
    }

    impl Record<'_> {
        fn u32(&self, i: usize) -> u32 {
            u32::from_le_bytes(self.data[i * 4..i * 4 + 4].try_into().unwrap())
        }

        fn i32(&self, i: usize) -> i32 {
            self.u32(i) as i32
        }
    }

    /// Walks all records, checking sizes and that the last one is `EMR_EOF`.
    fn records(emf: &[u8]) -> Vec<Record<'_>> {
        let mut out = Vec::new();
        let mut at = 0;
        while at < emf.len() {
            let kind = u32::from_le_bytes(emf[at..at + 4].try_into().unwrap());
            let size = u32::from_le_bytes(emf[at + 4..at + 8].try_into().unwrap()) as usize;
            assert!(
                size >= 8 && size.is_multiple_of(4),
                "record {kind} size {size}"
            );
            assert!(at + size <= emf.len());
            out.push(Record {
                kind,
                data: &emf[at + 8..at + size],
            });
            at += size;
        }
        assert_eq!(at, emf.len());
        let last = out.last().unwrap();
        assert_eq!((last.kind, last.data.len()), (EMR_EOF, 12));
        assert_eq!(last.u32(2), 20);
        out
    }

    fn count(r: &[Record<'_>], kind: u32) -> usize {
        r.iter().filter(|r| r.kind == kind).count()
    }

    #[test]
    fn header_fields() {
        let scene = demo_scene();
        let emf = render_emf(&scene).unwrap();
        let r = records(&emf);
        let h = &r[0];
        assert_eq!(h.kind, EMR_HEADER);
        assert_eq!(h.data.len(), 100);
        // 432 × 288 pt at 96 dpi = 576 × 384 px; frame in 0.01 mm: 152.4 × 101.6 mm.
        assert_eq!([h.i32(0), h.i32(1), h.i32(2), h.i32(3)], [0, 0, 575, 383]);
        assert_eq!(
            [h.i32(4), h.i32(5), h.i32(6), h.i32(7)],
            [0, 0, 15240, 10160]
        );
        assert_eq!(h.u32(8), 0x464D_4520);
        assert_eq!(h.u32(9), 0x0001_0000);
        assert_eq!(h.u32(10) as usize, emf.len());
        assert_eq!(h.u32(11) as usize, r.len());
        assert_eq!(h.u32(12) & 0xffff, 3);
        assert_eq!([h.u32(16), h.u32(17)], [576, 384]);
        assert_eq!([h.u32(18), h.u32(19)], [152, 102]);
        assert_eq!([h.u32(23), h.u32(24)], [152_400, 101_600]);
        assert_eq!(r[1].kind, EMR_SETMAPMODE);
        assert_eq!(r[1].u32(0), MM_ANISOTROPIC);
        assert_eq!(
            (r[2].kind, r[2].u32(0), r[2].u32(1)),
            (EMR_SETWINDOWEXTEX, 43200, 28800)
        );
        assert_eq!(
            (r[3].kind, r[3].u32(0), r[3].u32(1)),
            (EMR_SETVIEWPORTEXTEX, 576, 384)
        );
        assert!(render_emf(&Scene::new(f64::INFINITY, 1.0)).is_err());
        assert!(render_emf(&Scene::new(1.0, -1.0)).is_err());
        assert!(render_emf(&Scene::new(1e8, 1.0)).is_err());
    }

    #[test]
    fn demo_scene_records() {
        let emf = render_emf(&demo_scene()).unwrap();
        let r = records(&emf);
        // Every path bracket is closed and used exactly once.
        let (begin, end) = (count(&r, EMR_BEGINPATH), count(&r, EMR_ENDPATH));
        let used = [
            EMR_FILLPATH,
            EMR_STROKEPATH,
            EMR_STROKEANDFILLPATH,
            EMR_SELECTCLIPPATH,
        ]
        .map(|k| count(&r, k));
        assert_eq!(begin, end);
        assert_eq!(begin, used.iter().sum::<usize>());
        // Background, area and 13 text stand-ins filled; 11 markers filled and stroked; two
        // curves, frame, ticks and colour bar outline stroked; one clip.
        assert_eq!(used, [15, 5, 11, 1]);
        assert_eq!(count(&r, EMR_STRETCHDIBITS), 1);
        // Brush and pen objects are created only on changes and always released.
        let creates = count(&r, EMR_CREATEBRUSHINDIRECT) + count(&r, EMR_EXTCREATEPEN);
        assert_eq!(creates, count(&r, EMR_DELETEOBJECT));
        // The clip is set once and reset when the plot group ends.
        assert_eq!(count(&r, EMR_EXTSELECTCLIPRGN), 1);
        // The rotated text stand-in is transformed on the CPU: no world transform.
        assert_eq!(count(&r, EMR_SETWORLDTRANSFORM), 0);
        // The 25 % blue fill is blended on white to (199, 221, 236).
        let brushes: Vec<u32> = r
            .iter()
            .filter(|r| r.kind == EMR_CREATEBRUSHINDIRECT)
            .map(|r| r.u32(2))
            .collect();
        assert!(brushes.contains(&colorref([199, 221, 236])));
        // Dashed pen: 6/3 pt, user style.
        let pens: Vec<&Record> = r.iter().filter(|r| r.kind == EMR_EXTCREATEPEN).collect();
        assert!(pens.iter().any(|p| p.u32(5) & 0xf == PS_USERSTYLE
            && p.u32(10) == 2
            && [p.u32(11), p.u32(12)] == [600, 300]));
    }

    #[test]
    fn hand_built_scene() {
        let mut scene = Scene::new(100.0, 100.0);
        let mut p = BezPath::new();
        p.move_to((10.0, 10.0));
        p.line_to((90.0, 10.0));
        p.line_to((90.0, 20.0));
        p.quad_to((90.0, 90.0), (10.0, 90.0));
        p.close_path();
        scene.push(
            FillPath::new(p.clone(), Color::from_rgb8(255, 0, 0)).with_fill_rule(Fill::EvenOdd),
        );
        scene.push(StrokePath::new(
            p,
            Stroke::new(2.0)
                .with_caps(Cap::Square)
                .with_join(Join::Bevel),
            Color::from_rgb8(0, 0, 255).with_alpha(0.5),
        ));
        let mut g = Group::new()
            .with_transform(Affine::translate((50.0, 0.0)) * Affine::scale(2.0))
            .with_clip(Rect::new(0.0, 0.0, 10.0, 10.0).to_path(0.1));
        g.push(StrokePath::new(
            Rect::new(1.0, 1.0, 2.0, 2.0).to_path(0.1),
            Stroke::new(0.5).with_caps(Cap::Butt).with_join(Join::Miter),
            Color::BLACK,
        ));
        scene.push(g);
        let emf = render_emf(&scene).unwrap();
        let r = records(&emf);
        let kinds: Vec<u32> = r.iter().map(|r| r.kind).collect();
        let first = kinds.iter().position(|&k| k == EMR_BEGINPATH).unwrap();
        // The path bracket: move, two lines merged, one Bézier, close.
        assert_eq!(
            kinds[first..first + 7],
            [
                EMR_BEGINPATH,
                EMR_MOVETOEX,
                EMR_POLYLINETO,
                EMR_POLYBEZIERTO,
                EMR_CLOSEFIGURE,
                EMR_ENDPATH,
                EMR_EXTCREATEPEN,
            ]
        );
        let m = &r[first + 1];
        assert_eq!([m.i32(0), m.i32(1)], [1000, 1000]);
        let l = &r[first + 2];
        assert_eq!(l.u32(4), 2);
        assert_eq!(
            [l.i32(5), l.i32(6), l.i32(7), l.i32(8)],
            [9000, 1000, 9000, 2000]
        );
        // Bounds in device pixels (75 logical units each).
        assert_eq!([l.i32(0), l.i32(1), l.i32(2), l.i32(3)], [120, 13, 120, 27]);
        let c = &r[first + 3];
        assert_eq!(c.u32(4), 3);
        // Degree elevation of (90,20)-(90,90)-(10,90) on the 1/100 pt grid.
        assert_eq!(
            (5..11).map(|i| c.i32(i)).collect::<Vec<_>>(),
            [9000, 6667, 6333, 9000, 1000, 9000]
        );
        let pen = &r[first + 6];
        // Square caps, bevel joins, 2 pt; 50 % blue on white is (127, 127, 255).
        assert_eq!(pen.u32(5), PS_GEOMETRIC | PS_ENDCAP_SQUARE | PS_JOIN_BEVEL);
        assert_eq!(pen.u32(6), 200);
        assert_eq!(pen.u32(8), colorref([127, 127, 255]));
        assert_eq!(count(&r, EMR_STROKEANDFILLPATH), 1);
        assert_eq!(count(&r, EMR_SETPOLYFILLMODE), 2);
        // The clip rectangle is transformed: (50, 0)-(70, 20) pt, then the scaled stroke
        // (1 pt wide, miter joins with the default limit) is drawn inside it.
        let clip = r.iter().position(|r| r.kind == EMR_SELECTCLIPPATH).unwrap();
        assert_eq!(r[clip].u32(0), RGN_COPY);
        let moves: Vec<_> = r[..clip]
            .iter()
            .filter(|r| r.kind == EMR_MOVETOEX)
            .map(|r| (r.i32(0), r.i32(1)))
            .collect();
        assert_eq!(moves.last(), Some(&(5000, 0)));
        let pens: Vec<&Record> = r.iter().filter(|r| r.kind == EMR_EXTCREATEPEN).collect();
        assert_eq!(pens[1].u32(6), 100);
        assert_eq!(
            pens[1].u32(5),
            PS_GEOMETRIC | PS_ENDCAP_FLAT | PS_JOIN_MITER
        );
        assert_eq!(count(&r, EMR_SETMITERLIMIT), 1);
        assert_eq!(
            r[r.iter().position(|r| r.kind == EMR_SETMITERLIMIT).unwrap()].u32(0),
            4
        );
    }

    #[test]
    fn images() {
        let mut scene = Scene::new(20.0, 20.0);
        let pixels = vec![255, 0, 0, 255, 0, 0, 255, 0, 0, 255, 0, 128, 7, 7, 7, 255];
        let img = RgbaImage::new(2, 2, pixels).unwrap();
        scene.push(Image::new(img.clone(), Rect::new(2.0, 4.0, 12.0, 14.0)));
        let mut g = Group::new().with_transform(Affine::rotate(0.5));
        g.push(Image::new(img, Rect::new(0.0, 0.0, 1.0, 1.0)));
        scene.push(g);
        let emf = render_emf(&scene).unwrap();
        let r = records(&emf);
        let imgs: Vec<&Record> = r.iter().filter(|r| r.kind == EMR_STRETCHDIBITS).collect();
        assert_eq!(imgs.len(), 2);
        let d = imgs[0];
        // Destination, source, offsets, usage, ROP, destination extent.
        assert_eq!(
            (4..10).map(|i| d.i32(i)).collect::<Vec<_>>(),
            [200, 400, 0, 0, 2, 2]
        );
        assert_eq!(
            (10..14).map(|i| d.u32(i)).collect::<Vec<_>>(),
            [80, 40, 120, 16]
        );
        assert_eq!([d.u32(14), d.u32(15)], [0, 0x00CC_0020]);
        assert_eq!([d.i32(16), d.i32(17)], [1000, 1000]);
        // BITMAPINFOHEADER at payload offset 72 (record offset 80).
        assert_eq!(
            [d.u32(18), d.u32(19), d.u32(20), d.u32(21)],
            [40, 2, 2, 24 << 16 | 1]
        );
        // Bottom-up BGR rows padded to 8 bytes: (127,255,127) blended, (7,7,7); red, white.
        assert_eq!(
            &d.data[112..],
            [127, 255, 127, 7, 7, 7, 0, 0, 0, 0, 255, 255, 255, 255, 0, 0]
        );
        // The rotated image is drawn under a world transform that is reset afterwards.
        let world = r
            .iter()
            .position(|r| r.kind == EMR_SETWORLDTRANSFORM)
            .unwrap();
        assert_eq!(r[world + 1].kind, EMR_STRETCHDIBITS);
        assert_eq!(r[world + 2].kind, EMR_MODIFYWORLDTRANSFORM);
        assert_eq!(r[world + 2].u32(6), MWT_IDENTITY);
        let cos = f32::from_le_bytes(r[world].data[..4].try_into().unwrap());
        assert!((f64::from(cos) - 0.5f64.cos()).abs() < 1e-6);
    }

    #[test]
    fn dash_rotation() {
        assert_eq!(rotate_dashes(vec![4, 2], 0), [4, 2]);
        assert_eq!(rotate_dashes(vec![4, 2], 1), [3, 2, 1, 0]);
        assert_eq!(rotate_dashes(vec![4, 2], 5), [0, 1, 4, 1]);
        assert_eq!(rotate_dashes(vec![4, 2], -1), [0, 1, 4, 1]);
        assert_eq!(rotate_dashes(vec![4, 2], 6), [4, 2]);
        assert_eq!(rotate_dashes(vec![3], 0), [3, 3]);
        assert_eq!(rotate_dashes(vec![1; 16], 1), vec![1; 16]);
        assert!(rotate_dashes(vec![1; 17], 0).is_empty());
    }

    #[test]
    fn deterministic() {
        let scene = demo_scene();
        assert_eq!(render_emf(&scene).unwrap(), render_emf(&scene).unwrap());
    }
}
