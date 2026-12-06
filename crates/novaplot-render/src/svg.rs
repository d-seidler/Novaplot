//! SVG backend: a small byte writer, no XML library.

use std::io::Write;

use base64::Engine;
use kurbo::{Affine, BezPath, Cap, Join};
use peniko::{Color, Fill};

use crate::RenderError;
use crate::raster::encode_png;
use crate::scene::{Group, Image, ObjectId, Primitive, Scene, StrokePath};
use crate::vector::{
    PAGE_DECIMALS, Seg, dashes_valid, decimals_for, for_each_seg, grid_scale, push_fixed, push_num,
    stretch_of, usable_transform,
};

/// Serialises `scene` as a standalone SVG document.
///
/// The `viewBox` is in points and `width`/`height` carry a `pt` unit, so 1 user unit = 1 pt.
/// Groups become `<g transform>` with an optional `clip-path`, images are embedded as base64
/// PNG and object ids are written as `data-novaplot-id` attributes. Path data uses relative
/// commands with coordinates rounded to 1/100 pt (finer inside scaled groups); non-finite
/// points break a path into pieces, and groups with a non-finite or singular transform are
/// left out. A page size that is not a finite positive number fails.
pub fn render_svg(scene: &Scene) -> Result<String, RenderError> {
    let (w, h) = (scene.width_pt, scene.height_pt);
    if !(w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0) {
        return Err(RenderError::InvalidPageSize {
            width: w,
            height: h,
        });
    }
    let mut w = SvgWriter::default();
    let (width, height) = (num(scene.width_pt), num(scene.height_pt));
    let _ = write!(
        w.out,
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\" \
         version=\"1.1\" width=\"{width}pt\" height=\"{height}pt\" viewBox=\"0 0 {width} {height}\">\n"
    );
    if let Some(bg) = scene.background {
        let _ = write!(
            w.out,
            "<rect x=\"0\" y=\"0\" width=\"{width}\" height=\"{height}\""
        );
        w.paint("fill", bg);
        w.out.extend_from_slice(b"/>\n");
    }
    let root = Ctx {
        decimals: PAGE_DECIMALS,
        stretch: 1.0,
    };
    w.items(&scene.items, root)?;
    w.out.extend_from_slice(b"</svg>\n");
    // Everything written is ASCII apart from the UTF-8 header text.
    Ok(String::from_utf8(w.out).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into()))
}

/// Precision of the current group (see `crate::vector`).
#[derive(Clone, Copy)]
struct Ctx {
    decimals: u32,
    stretch: f64,
}

#[derive(Default)]
struct SvgWriter {
    out: Vec<u8>,
    next_clip: usize,
}

impl SvgWriter {
    fn items(&mut self, items: &[Primitive], ctx: Ctx) -> Result<(), RenderError> {
        for item in items {
            match item {
                Primitive::FillPath(p) => {
                    if !self.path_start(&p.path, p.id, ctx) {
                        continue;
                    }
                    self.paint("fill", p.color);
                    if p.fill_rule == Fill::EvenOdd {
                        self.out.extend_from_slice(b" fill-rule=\"evenodd\"");
                    }
                    self.out.extend_from_slice(b"/>\n");
                }
                Primitive::StrokePath(p) => self.stroke(p, ctx),
                Primitive::Group(g) => self.group(g, ctx)?,
                Primitive::Image(img) => self.image(img)?,
            }
        }
        Ok(())
    }

    /// Writes `<path` with id and data; returns `false` (writing nothing) for an empty path.
    fn path_start(&mut self, path: &BezPath, id: Option<ObjectId>, ctx: Ctx) -> bool {
        let mark = self.out.len();
        self.out.extend_from_slice(b"<path");
        self.id(id);
        self.out.extend_from_slice(b" d=\"");
        let data = self.out.len();
        path_data(&mut self.out, path, ctx.decimals);
        if self.out.len() == data {
            self.out.truncate(mark);
            return false;
        }
        self.out.push(b'"');
        true
    }

    fn stroke(&mut self, p: &StrokePath, ctx: Ctx) {
        let s = &p.style;
        if !self.path_start(&p.path, p.id, ctx) {
            return;
        }
        self.out.extend_from_slice(b" fill=\"none\"");
        self.paint("stroke", p.color);
        let _ = write!(self.out, " stroke-width=\"{}\"", num(s.width));
        let cap = match s.start_cap {
            Cap::Butt => "butt",
            Cap::Round => "round",
            Cap::Square => "square",
        };
        let join = match s.join {
            Join::Bevel => "bevel",
            Join::Miter => "miter",
            Join::Round => "round",
        };
        let _ = write!(
            self.out,
            " stroke-linecap=\"{cap}\" stroke-linejoin=\"{join}\" stroke-miterlimit=\"{}\"",
            num(s.miter_limit.max(1.0))
        );
        if dashes_valid(&s.dash_pattern) {
            let dashes: Vec<_> = s.dash_pattern.iter().map(|&d| num(d)).collect();
            let _ = write!(self.out, " stroke-dasharray=\"{}\"", dashes.join(" "));
            if s.dash_offset != 0.0 {
                let _ = write!(self.out, " stroke-dashoffset=\"{}\"", num(s.dash_offset));
            }
        }
        self.out.extend_from_slice(b"/>\n");
    }

    fn group(&mut self, g: &Group, ctx: Ctx) -> Result<(), RenderError> {
        if !usable_transform(g.transform) {
            return Ok(());
        }
        let stretch = ctx.stretch * stretch_of(g.transform);
        let inner = Ctx {
            decimals: decimals_for(stretch),
            stretch,
        };
        // The clip path is resolved in the user space of the referencing <g>, i.e. after its
        // transform, which matches the scene semantics. Defined as a sibling so that no
        // ancestor transform leaks into it.
        let clip_id = match &g.clip {
            Some(clip) => {
                let mut data = Vec::new();
                path_data(&mut data, clip, inner.decimals);
                if data.is_empty() {
                    // An empty clip outline clips everything away.
                    return Ok(());
                }
                let id = self.next_clip;
                self.next_clip += 1;
                let _ = write!(
                    self.out,
                    "<defs><clipPath id=\"clip{id}\" clipPathUnits=\"userSpaceOnUse\"><path d=\""
                );
                self.out.extend_from_slice(&data);
                self.out.extend_from_slice(b"\"/></clipPath></defs>\n");
                Some(id)
            }
            None => None,
        };
        self.out.extend_from_slice(b"<g");
        self.id(g.id);
        if g.transform != Affine::IDENTITY {
            self.out.extend_from_slice(b" transform=\"matrix(");
            for (i, &c) in g.transform.as_coeffs().iter().enumerate() {
                if i > 0 {
                    self.out.push(b' ');
                }
                push_num(&mut self.out, c, if i < 4 { 6 } else { 4 });
            }
            self.out.extend_from_slice(b")\"");
        }
        if let Some(id) = clip_id {
            let _ = write!(self.out, " clip-path=\"url(#clip{id})\"");
        }
        self.out.extend_from_slice(b">\n");
        self.items(&g.children, inner)?;
        self.out.extend_from_slice(b"</g>\n");
        Ok(())
    }

    fn image(&mut self, img: &Image) -> Result<(), RenderError> {
        // SVG forbids negative sizes; draw like the PDF backend.
        let r = img.dest.abs();
        let finite = [r.x0, r.y0, r.x1, r.y1].iter().all(|v| v.is_finite());
        if !(finite && r.width() > 0.0 && r.height() > 0.0) {
            return Ok(());
        }
        let png = encode_png(&img.image, None)?;
        self.out.extend_from_slice(b"<image");
        self.id(img.id);
        let _ = write!(
            self.out,
            " x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" preserveAspectRatio=\"none\" \
             xlink:href=\"data:image/png;base64,",
            num(r.x0),
            num(r.y0),
            num(r.width()),
            num(r.height())
        );
        let mut b64 = String::new();
        base64::engine::general_purpose::STANDARD.encode_string(&png, &mut b64);
        self.out.extend_from_slice(b64.as_bytes());
        self.out.extend_from_slice(b"\"/>\n");
        Ok(())
    }

    fn id(&mut self, id: Option<ObjectId>) {
        if let Some(ObjectId(id)) = id {
            let _ = write!(self.out, " data-novaplot-id=\"{id}\"");
        }
    }

    /// Writes ` {attr}="#rrggbb"` plus `{attr}-opacity` when not opaque.
    fn paint(&mut self, attr: &str, color: Color) {
        let c = color.to_rgba8();
        let _ = write!(self.out, " {attr}=\"#{:02x}{:02x}{:02x}\"", c.r, c.g, c.b);
        let alpha = color.components[3];
        if alpha < 1.0 {
            let _ = write!(
                self.out,
                " {attr}-opacity=\"{}\"",
                num(f64::from(alpha.max(0.0)))
            );
        }
    }
}

/// Appends SVG path data for `path` with relative commands on a grid of `10^-decimals`.
///
/// Deltas are taken between grid points, so rounding does not accumulate. Repeated commands
/// are implicit, `h`/`v` are used for axis-parallel lines and a space separates numbers only
/// where no sign does.
fn path_data(out: &mut Vec<u8>, path: &BezPath, decimals: u32) {
    let mut w = PathData {
        out,
        decimals,
        last: 0,
        after_num: false,
        cur: (0, 0),
    };
    let mut start = (0, 0);
    for_each_seg(path, grid_scale(decimals), |seg| match seg {
        Seg::Move(p) => {
            // The first `m` is absolute; pairs after an `m` are implicit `l`.
            w.cmd(b'm');
            w.pair(p);
            w.last = b'l';
            (w.cur, start) = (p, p);
        }
        Seg::Line(p) => {
            let (dx, dy) = (p.0 - w.cur.0, p.1 - w.cur.1);
            if dy == 0 && dx != 0 {
                w.cmd(b'h');
                w.num(dx);
            } else if dx == 0 && dy != 0 {
                w.cmd(b'v');
                w.num(dy);
            } else {
                w.cmd(b'l');
                w.pair(p);
            }
            w.cur = p;
        }
        Seg::Quad(a, p) => {
            w.cmd(b'q');
            w.pair(a);
            w.pair(p);
            w.cur = p;
        }
        Seg::Cubic(a, b, p) => {
            w.cmd(b'c');
            w.pair(a);
            w.pair(b);
            w.pair(p);
            w.cur = p;
        }
        Seg::Close => {
            w.cmd(b'z');
            w.cur = start;
        }
    });
}

/// Writer state of [`path_data`].
struct PathData<'a> {
    out: &'a mut Vec<u8>,
    decimals: u32,
    /// The command that applies to the next numbers.
    last: u8,
    /// Whether the last thing written was a number.
    after_num: bool,
    cur: (i64, i64),
}

impl PathData<'_> {
    fn cmd(&mut self, c: u8) {
        if self.last != c {
            self.out.push(c);
            self.last = c;
            self.after_num = false;
        }
    }

    fn num(&mut self, v: i64) {
        if v >= 0 && self.after_num {
            self.out.push(b' ');
        }
        push_fixed(self.out, v, self.decimals, false);
        self.after_num = true;
    }

    /// Writes `p` relative to the current point.
    fn pair(&mut self, p: (i64, i64)) {
        self.num(p.0 - self.cur.0);
        self.num(p.1 - self.cur.1);
    }
}

/// Formats an attribute value with at most four decimals (1e-4 pt ≈ 4e-4 px at 300 DPI);
/// non-finite values become `0`.
fn num(v: f64) -> String {
    let mut out = Vec::new();
    push_num(&mut out, v, 4);
    String::from_utf8(out).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn number_formatting() {
        assert_eq!(num(0.1 + 0.2), "0.3");
        assert_eq!(num(-0.00001), "0");
        assert_eq!(num(12.0), "12");
        assert_eq!(num(-1.23456), "-1.2346");
        assert_eq!(num(f64::NAN), "0");
    }

    #[test]
    fn path_data_relative_commands() {
        let mut p = BezPath::new();
        p.move_to((0.0, 0.0));
        p.line_to((1.5, 2.0));
        p.quad_to((3.0, 4.0), (5.0, 6.0));
        p.curve_to((1.0, 1.0), (2.0, 2.0), (3.0, 3.0));
        p.close_path();
        p.move_to((10.0, 10.0));
        p.line_to((10.0, 12.25));
        p.line_to((9.0, 12.25));
        p.line_to((8.0, 13.0));
        p.line_to((7.0, 14.0));
        let mut s = Vec::new();
        path_data(&mut s, &p, 2);
        assert_eq!(
            String::from_utf8(s).unwrap(),
            "m0 0 1.5 2q1.5 2 3.5 4c-4-5-3-4-2-3zm10 10v2.25h-1l-1 .75-1 1"
        );
    }
}
