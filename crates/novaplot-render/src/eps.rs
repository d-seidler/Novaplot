//! EPS backend: Encapsulated PostScript (EPSF-3.0, LanguageLevel 3) for one vector page.
//!
//! Mirrors the PDF writer: path coordinates are integers on a 1/100 pt grid (finer in scaled
//! groups, a `concat` maps them to points) and graphics state is only written when it changes.
//! Short operator names live in a private `NovaplotDict` that is pushed for the page and popped
//! afterwards, so the including document's dictionaries are left alone.

use kurbo::{Affine, BezPath, Cap, Join};
use peniko::{Color, Fill};

use crate::RenderError;
use crate::deflate::zlib;
use crate::scene::{Group, Image, Primitive, Scene, StrokePath};
use crate::vector::{
    GridPt, PAGE_DECIMALS, Seg, dashes_valid, decimals_for, for_each_seg, grid_scale, push_fixed,
    push_num, stretch_of, usable_transform,
};

/// Operator abbreviations and the image procedure.
///
/// `IMG` takes `width height source` and reads the image from `source` (an ASCII85 filter on
/// `currentfile`), then flushes that filter up to its `~>` marker so that the interpreter
/// continues exactly after the image data.
const PROLOG: &[u8] = b"%%BeginProlog
/NovaplotDict 20 dict def
NovaplotDict begin
/m {moveto} bind def
/l {lineto} bind def
/c {curveto} bind def
/h {closepath} bind def
/f {fill} bind def
/F {eofill} bind def
/S {stroke} bind def
/W {clip newpath} bind def
/g {setgray} bind def
/rg {setrgbcolor} bind def
/IMG {
/a85 exch def /ih exch def /iw exch def
/DeviceRGB setcolorspace
<< /ImageType 1 /Width iw /Height ih /BitsPerComponent 8 /Decode [0 1 0 1 0 1]
/ImageMatrix [iw 0 0 ih neg 0 ih] /DataSource a85 /FlateDecode filter >> image
a85 flushfile
} bind def
end
%%EndProlog
";

/// Serialises `scene` as an Encapsulated PostScript file (EPSF-3.0, LanguageLevel 3).
///
/// The `%%BoundingBox` is `0 0 ⌈width⌉ ⌈height⌉` and the `%%HiResBoundingBox` the exact page
/// size, both in points, so 1 scene unit = 1 pt. Groups map to `gsave`/`grestore` with a
/// `concat` transform and clip, images to `/DeviceRGB` image dictionaries with Flate-compressed,
/// ASCII85-encoded data (LanguageLevel 3). Like the PDF backend, a stroke uses
/// `style.start_cap` for both ends, coordinates are rounded to 1/100 pt (finer inside scaled
/// groups), non-finite points break a path into pieces, and groups with a non-finite or
/// singular transform are left out.
///
/// PostScript has no transparency. Partially transparent fills, strokes and image pixels are
/// blended against white (as if drawn on a white page, regardless of what lies beneath), and
/// fully transparent paint is left out.
///
/// The file ends with one `showpage`, as EPSF-3.0 permits; including applications redefine it.
/// The output is deterministic (no creation date).
pub fn render_eps(scene: &Scene) -> Result<Vec<u8>, RenderError> {
    let (w, h) = (scene.width_pt, scene.height_pt);
    let valid = |v: f64| v.is_finite() && v > 0.0 && v <= f64::from(f32::MAX);
    if !(valid(w) && valid(h)) {
        return Err(RenderError::InvalidPageSize {
            width: w,
            height: h,
        });
    }
    let mut c = Content::default();
    // Page space is y-up in points; content space is y-down in grid units.
    c.buf.extend_from_slice(b"[0.01 0 0 -0.01 0 ");
    push_num(&mut c.buf, h, 6);
    c.buf.extend_from_slice(b"] concat\n");
    let root = Ctx {
        decimals: PAGE_DECIMALS,
        stretch: 1.0,
    };
    if let Some(bg) = scene.background {
        let mut page = BezPath::new();
        page.move_to((0.0, 0.0));
        page.line_to((w, 0.0));
        page.line_to((w, h));
        page.line_to((0.0, h));
        page.close_path();
        c.fill(&page, Fill::NonZero, bg, root);
    }
    c.items(&scene.items, root);

    let mut out = Vec::with_capacity(c.buf.len() + 1024);
    out.extend_from_slice(b"%!PS-Adobe-3.0 EPSF-3.0\n%%BoundingBox: 0 0 ");
    push_int(&mut out, w.ceil() as i64);
    out.push(b' ');
    push_int(&mut out, h.ceil() as i64);
    out.extend_from_slice(b"\n%%HiResBoundingBox: 0 0 ");
    push_num(&mut out, w, 6);
    out.push(b' ');
    push_num(&mut out, h, 6);
    out.extend_from_slice(
        b"\n%%Creator: Novaplot\n%%LanguageLevel: 3\n%%DocumentData: Clean7Bit\n\
          %%Pages: 1\n%%EndComments\n",
    );
    out.extend_from_slice(PROLOG);
    out.extend_from_slice(b"%%Page: 1 1\nNovaplotDict begin\ngsave\n");
    out.extend_from_slice(&c.buf);
    out.extend_from_slice(b"grestore\nend\nshowpage\n%%Trailer\n%%EOF\n");
    Ok(out)
}

/// Precision of the current group: coordinates are written as integers in units of
/// `10^-decimals` group units; `stretch` is the group's scale on the page.
#[derive(Clone, Copy)]
struct Ctx {
    decimals: u32,
    stretch: f64,
}

/// Graphics state values as written (in the current grid units); `None` means not yet set,
/// since the including document's state is not known.
#[derive(Clone, Default, PartialEq)]
struct GState {
    color: Option<[u8; 3]>,
    width: Option<i64>,
    cap: Option<u8>,
    join: Option<u8>,
    /// Miter limit in 1/1000.
    miter: Option<i64>,
    /// Dash lengths and offset.
    dash: Option<(Vec<i64>, i64)>,
}

#[derive(Default)]
struct Content {
    buf: Vec<u8>,
    state: GState,
    saved: Vec<GState>,
}

impl Content {
    fn items(&mut self, items: &[Primitive], ctx: Ctx) {
        for item in items {
            match item {
                Primitive::FillPath(p) => self.fill(&p.path, p.fill_rule, p.color, ctx),
                Primitive::StrokePath(p) => self.stroke(p, ctx),
                Primitive::Group(g) => self.group(g, ctx),
                Primitive::Image(img) => self.image(img, ctx),
            }
        }
    }

    fn fill(&mut self, path: &BezPath, rule: Fill, color: Color, ctx: Ctx) {
        let Some(rgb) = on_white(color) else {
            return;
        };
        let (mark, before) = (self.buf.len(), self.state.clone());
        self.set_color(rgb);
        // As in the PDF backend, shapes without area are not filled.
        let has_area = |b: [i64; 4]| b[0] < b[2] && b[1] < b[3];
        match self.path(path, ctx) {
            Some(b) if has_area(b) => self.buf.extend_from_slice(match rule {
                Fill::NonZero => b"f\n",
                Fill::EvenOdd => b"F\n",
            }),
            _ => {
                self.buf.truncate(mark);
                self.state = before;
            }
        }
    }

    fn stroke(&mut self, p: &StrokePath, ctx: Ctx) {
        let Some(rgb) = on_white(p.color) else {
            return;
        };
        let s = &p.style;
        // A zero width draws nothing, as in the other backends (PostScript: thinnest line).
        if !(s.width.is_finite() && s.width != 0.0) {
            return;
        }
        let scale = grid_scale(ctx.decimals);
        let units = |v: f64| {
            let n = (v * scale).round();
            if n.is_finite() { n as i64 } else { 0 }
        };
        let (mark, before) = (self.buf.len(), self.state.clone());
        self.set_color(rgb);
        let width = units(s.width.abs());
        if self.state.width != Some(width) {
            push_int(&mut self.buf, width);
            self.buf.extend_from_slice(b" setlinewidth\n");
            self.state.width = Some(width);
        }
        let cap = match s.start_cap {
            Cap::Butt => 0,
            Cap::Round => 1,
            Cap::Square => 2,
        };
        if self.state.cap != Some(cap) {
            self.buf.push(b'0' + cap);
            self.buf.extend_from_slice(b" setlinecap\n");
            self.state.cap = Some(cap);
        }
        let join = match s.join {
            Join::Miter => 0,
            Join::Round => 1,
            Join::Bevel => 2,
        };
        if self.state.join != Some(join) {
            self.buf.push(b'0' + join);
            self.buf.extend_from_slice(b" setlinejoin\n");
            self.state.join = Some(join);
        }
        if join == 0 {
            let miter = if s.miter_limit.is_finite() {
                (s.miter_limit.clamp(1.0, 1e6) * 1000.0).round() as i64
            } else {
                10_000
            };
            if self.state.miter != Some(miter) {
                push_fixed(&mut self.buf, miter, 3, true);
                self.buf.extend_from_slice(b" setmiterlimit\n");
                self.state.miter = Some(miter);
            }
        }
        // Invalid patterns are drawn solid; an all-zero array is a `rangecheck` error.
        let dash = if dashes_valid(&s.dash_pattern) {
            let dash: Vec<i64> = s.dash_pattern.iter().map(|&d| units(d)).collect();
            if dash.iter().sum::<i64>() > 0 {
                (dash, units(s.dash_offset))
            } else {
                (Vec::new(), 0)
            }
        } else {
            (Vec::new(), 0)
        };
        if self.state.dash.as_ref() != Some(&dash) {
            self.buf.push(b'[');
            for (i, &d) in dash.0.iter().enumerate() {
                if i > 0 {
                    self.buf.push(b' ');
                }
                push_int(&mut self.buf, d);
            }
            self.buf.extend_from_slice(b"] ");
            push_int(&mut self.buf, dash.1);
            self.buf.extend_from_slice(b" setdash\n");
            self.state.dash = Some(dash);
        }
        if self.path(&p.path, ctx).is_some() {
            self.buf.extend_from_slice(b"S\n");
        } else {
            self.buf.truncate(mark);
            self.state = before;
        }
    }

    fn group(&mut self, g: &Group, ctx: Ctx) {
        if !usable_transform(g.transform) {
            return;
        }
        let stretch = ctx.stretch * stretch_of(g.transform);
        let inner = Ctx {
            decimals: decimals_for(stretch),
            stretch,
        };
        let mark = self.buf.len();
        self.buf.extend_from_slice(b"gsave\n");
        self.saved.push(self.state.clone());
        if g.transform != Affine::IDENTITY || inner.decimals != ctx.decimals {
            // Maps inner grid units to outer grid units.
            let k = grid_scale(ctx.decimals) / grid_scale(inner.decimals);
            self.buf.push(b'[');
            for (i, v) in g.transform.as_coeffs().iter().enumerate() {
                let v = if i < 4 {
                    v * k
                } else {
                    v * grid_scale(ctx.decimals)
                };
                if i > 0 {
                    self.buf.push(b' ');
                }
                push_num(&mut self.buf, v, 8);
            }
            self.buf.extend_from_slice(b"] concat\n");
        }
        if let Some(clip) = &g.clip {
            if self.path(clip, inner).is_none() {
                // An empty clip outline clips everything away.
                self.buf.truncate(mark);
                self.state = self.saved.pop().unwrap_or_default();
                return;
            }
            self.buf.extend_from_slice(b"W\n");
        }
        self.items(&g.children, inner);
        self.buf.extend_from_slice(b"grestore\n");
        self.state = self.saved.pop().unwrap_or_default();
    }

    fn image(&mut self, img: &Image, ctx: Ctx) {
        let r = img.dest.abs();
        let finite = [r.x0, r.y0, r.x1, r.y1].iter().all(|v| v.is_finite());
        if !(finite && r.width() > 0.0 && r.height() > 0.0) {
            return;
        }
        let s = grid_scale(ctx.decimals);
        // `IMG` changes the colour space; gsave/grestore keeps the tracked state valid.
        self.buf.extend_from_slice(b"gsave [");
        // The image's unit square, top row at y = 1, onto `r` in y-down grid units.
        let m = [r.width() * s, 0.0, 0.0, -r.height() * s, r.x0 * s, r.y1 * s];
        for (i, v) in m.into_iter().enumerate() {
            if i > 0 {
                self.buf.push(b' ');
            }
            push_num(&mut self.buf, v, 4);
        }
        self.buf.extend_from_slice(b"] concat\n");
        push_int(&mut self.buf, i64::from(img.image.width()));
        self.buf.push(b' ');
        push_int(&mut self.buf, i64::from(img.image.height()));
        self.buf
            .extend_from_slice(b" currentfile /ASCII85Decode filter IMG\n");
        let rgb: Vec<u8> = img
            .image
            .data()
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|p| blend_on_white([p[0], p[1], p[2]], p[3]))
            .collect();
        push_ascii85(&mut self.buf, &zlib(&rgb));
        self.buf.extend_from_slice(b"grestore\n");
    }

    fn set_color(&mut self, rgb: [u8; 3]) {
        if self.state.color == Some(rgb) {
            return;
        }
        // 1/1000 resolves all 256 levels.
        let level = |v: u8| (i64::from(v) * 1000 + 127) / 255;
        if rgb[0] == rgb[1] && rgb[1] == rgb[2] {
            push_fixed(&mut self.buf, level(rgb[0]), 3, false);
            self.buf.extend_from_slice(b" g\n");
        } else {
            for v in rgb {
                push_fixed(&mut self.buf, level(v), 3, false);
                self.buf.push(b' ');
            }
            self.buf.extend_from_slice(b"rg\n");
        }
        self.state.color = Some(rgb);
    }

    /// Writes the path operators of `path`; returns the grid bounding box (x0, y0, x1, y1),
    /// or `None` (and writes nothing) if it has no segment.
    fn path(&mut self, path: &BezPath, ctx: Ctx) -> Option<[i64; 4]> {
        let out = &mut self.buf;
        let mut bbox: Option<[i64; 4]> = None;
        let mut cur: GridPt = (0, 0);
        let mut add = |p: GridPt| {
            let b = bbox.get_or_insert([p.0, p.1, p.0, p.1]);
            *b = [b[0].min(p.0), b[1].min(p.1), b[2].max(p.0), b[3].max(p.1)];
        };
        let pt = |out: &mut Vec<u8>, p: GridPt| {
            push_int(out, p.0);
            out.push(b' ');
            push_int(out, p.1);
            out.push(b' ');
        };
        for_each_seg(path, grid_scale(ctx.decimals), |seg| match seg {
            Seg::Move(p) => {
                pt(out, p);
                out.extend_from_slice(b"m\n");
                add(p);
                cur = p;
            }
            Seg::Line(p) => {
                pt(out, p);
                out.extend_from_slice(b"l\n");
                add(p);
                cur = p;
            }
            Seg::Quad(a, p) => {
                let [c1, c2] = elevate(cur, a, p);
                for q in [c1, c2, p] {
                    pt(out, q);
                    add(q);
                }
                out.extend_from_slice(b"c\n");
                cur = p;
            }
            Seg::Cubic(a, b, p) => {
                for q in [a, b, p] {
                    pt(out, q);
                    add(q);
                }
                out.extend_from_slice(b"c\n");
                cur = p;
            }
            Seg::Close => out.extend_from_slice(b"h\n"),
        });
        bbox
    }
}

/// Cubic control points of the quadratic Bézier `p0, a, p` (degree elevation:
/// c1 = p0 + 2/3 (a - p0), c2 = p + 2/3 (a - p)), rounded to the grid.
pub(crate) fn elevate(p0: GridPt, a: GridPt, p: GridPt) -> [GridPt; 2] {
    let third = |from: i64, to: i64| from + ((to - from) as f64 * 2.0 / 3.0).round() as i64;
    [
        (third(p0.0, a.0), third(p0.1, a.1)),
        (third(p.0, a.0), third(p.1, a.1)),
    ]
}

/// sRGB bytes of `color` composited onto white; `None` for fully transparent paint.
pub(crate) fn on_white(color: Color) -> Option<[u8; 3]> {
    let c = color.to_rgba8();
    let a = color.components[3];
    let alpha = if a.is_nan() {
        255
    } else {
        (a.clamp(0.0, 1.0) * 255.0).round() as u8
    };
    (alpha > 0).then(|| blend_on_white([c.r, c.g, c.b], alpha))
}

/// Composites a straight-alpha sRGB pixel onto white: `c·α + 255·(1 − α)`, rounded.
pub(crate) fn blend_on_white(rgb: [u8; 3], alpha: u8) -> [u8; 3] {
    let a = u32::from(alpha);
    rgb.map(|v| ((u32::from(v) * a + 255 * (255 - a) + 127) / 255) as u8)
}

fn push_int(out: &mut Vec<u8>, v: i64) {
    push_fixed(out, v, 0, true);
}

/// Appends `data` ASCII85-encoded with the `~>` end marker, in lines of at most 76 characters.
///
/// A line never starts with `%`, so document structuring parsers do not mistake data for
/// comments.
fn push_ascii85(out: &mut Vec<u8>, data: &[u8]) {
    let mut col = 0;
    let mut emit = |out: &mut Vec<u8>, chars: &[u8]| {
        for &ch in chars {
            if col == 0 && ch == b'%' {
                out.push(b' ');
                col = 1;
            }
            out.push(ch);
            col += 1;
            if col >= 75 {
                out.push(b'\n');
                col = 0;
            }
        }
    };
    let digits = |mut v: u32| {
        let mut d = [0u8; 5];
        for c in d.iter_mut().rev() {
            *c = b'!' + (v % 85) as u8;
            v /= 85;
        }
        d
    };
    let (words, tail) = data.as_chunks::<4>();
    for w in words {
        match u32::from_be_bytes(*w) {
            0 => emit(out, b"z"),
            v => emit(out, &digits(v)),
        }
    }
    if !tail.is_empty() {
        let mut w = [0u8; 4];
        w[..tail.len()].copy_from_slice(tail);
        emit(out, &digits(u32::from_be_bytes(w))[..=tail.len()]);
    }
    out.extend_from_slice(b"~>\n");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::demo_scene;
    use crate::scene::{FillPath, RgbaImage};
    use kurbo::{Rect, Shape, Stroke};

    fn text(scene: &Scene) -> String {
        String::from_utf8(render_eps(scene).unwrap()).unwrap()
    }

    /// Content tokens between `%%Page` and `%%Trailer`, with image data left out.
    fn tokens(eps: &str) -> Vec<String> {
        let body = eps.split("%%Page: 1 1\n").nth(1).unwrap();
        let body = body.split("%%Trailer").next().unwrap();
        let mut out = Vec::new();
        let mut in_data = false;
        for line in body.lines() {
            if in_data {
                in_data = !line.ends_with("~>");
                continue;
            }
            out.extend(line.split_whitespace().map(String::from));
            in_data = line.ends_with(" IMG");
        }
        out
    }

    fn count(tokens: &[String], op: &str) -> usize {
        tokens.iter().filter(|t| *t == op).count()
    }

    /// Path segment counts (m, l, c, h) the scene should produce, walking it like the writer.
    fn expected_ops(items: &[Primitive], stretch: f64, n: &mut [usize; 4]) {
        fn add(path: &BezPath, stretch: f64, n: &mut [usize; 4]) {
            for_each_seg(path, grid_scale(decimals_for(stretch)), |s| {
                n[match s {
                    Seg::Move(_) => 0,
                    Seg::Line(_) => 1,
                    Seg::Quad(..) | Seg::Cubic(..) => 2,
                    Seg::Close => 3,
                }] += 1;
            });
        }
        for item in items {
            match item {
                Primitive::FillPath(p) => add(&p.path, stretch, n),
                Primitive::StrokePath(p) => add(&p.path, stretch, n),
                Primitive::Group(g) => {
                    let inner = stretch * stretch_of(g.transform);
                    if let Some(clip) = &g.clip {
                        add(clip, inner, n);
                    }
                    expected_ops(&g.children, inner, n);
                }
                Primitive::Image(_) => {}
            }
        }
    }

    fn decode_ascii85(s: &str) -> Vec<u8> {
        let s = s.split("~>").next().unwrap();
        let mut out = Vec::new();
        let mut group = Vec::new();
        for ch in s.bytes().filter(|c| !c.is_ascii_whitespace()) {
            if ch == b'z' {
                out.extend_from_slice(&[0; 4]);
                continue;
            }
            group.push(ch - b'!');
            if group.len() == 5 {
                let v = group.iter().fold(0u32, |v, &d| v * 85 + u32::from(d));
                out.extend_from_slice(&v.to_be_bytes());
                group.clear();
            }
        }
        if !group.is_empty() {
            let n = group.len();
            group.resize(5, 84);
            let v = group.iter().fold(0u32, |v, &d| v * 85 + u32::from(d));
            out.extend_from_slice(&v.to_be_bytes()[..n - 1]);
        }
        out
    }

    #[test]
    fn header_and_bounding_box() {
        let eps = text(&Scene::new(100.5, 50.0));
        assert!(eps.starts_with("%!PS-Adobe-3.0 EPSF-3.0\n%%BoundingBox: 0 0 101 50\n"));
        assert!(eps.contains("\n%%HiResBoundingBox: 0 0 100.5 50\n"));
        assert!(eps.contains("\n%%LanguageLevel: 3\n"));
        assert!(eps.ends_with("showpage\n%%Trailer\n%%EOF\n"));
        assert_eq!(eps.matches("showpage").count(), 1);
        assert!(eps.is_ascii());
        assert!(eps.lines().all(|l| l.len() <= 255));
        let demo = text(&demo_scene());
        assert!(demo.contains("%%BoundingBox: 0 0 432 288\n"));
        assert!(demo.contains("%%HiResBoundingBox: 0 0 432 288\n"));
        assert!(render_eps(&Scene::new(f64::NAN, 1.0)).is_err());
        assert!(render_eps(&Scene::new(1.0, 0.0)).is_err());
    }

    #[test]
    fn demo_scene_structure() {
        let scene = demo_scene();
        let eps = text(&scene);
        let t = tokens(&eps);
        // Balanced graphics state and dictionary stack, never below the page level.
        let mut depth = 0i32;
        for tok in &t {
            match tok.as_str() {
                "gsave" => depth += 1,
                "grestore" => {
                    depth -= 1;
                    assert!(depth >= 0);
                }
                _ => {}
            }
        }
        assert_eq!(depth, 0);
        assert_eq!(count(&t, "begin"), 1);
        assert_eq!(count(&t, "end"), 1);
        // Every path segment of the scene (plus the background rectangle) is written once.
        let mut n = [1, 3, 0, 1];
        expected_ops(&scene.items, 1.0, &mut n);
        let ops = ["m", "l", "c", "h"].map(|op| count(&t, op));
        assert_eq!(ops, n);
        // One fill per filled shape (background, area, 11 markers, 13 text stand-ins), one
        // stroke per stroke (2 curves, 11 markers, frame, ticks, colour bar), one clip, one image.
        assert_eq!(count(&t, "f"), 1 + 1 + 11 + 13);
        assert_eq!(count(&t, "S"), 2 + 11 + 3);
        assert_eq!(count(&t, "W"), 1);
        assert_eq!(count(&t, "IMG"), 1);
        assert_eq!(count(&t, "setdash"), 3);
        // The 25 % blue fill (alpha 64/255) is blended on white to (199, 221, 236).
        assert!(eps.contains("\n.78 .867 .925 rg\n"), "{eps}");
    }

    #[test]
    fn hand_built_scene_operators() {
        let mut scene = Scene::new(100.0, 100.0);
        let mut p = BezPath::new();
        p.move_to((10.0, 10.0));
        p.line_to((90.0, 10.0));
        p.quad_to((90.0, 90.0), (10.0, 90.0));
        p.close_path();
        scene.push(
            FillPath::new(p.clone(), Color::from_rgb8(255, 0, 0)).with_fill_rule(Fill::EvenOdd),
        );
        scene.push(StrokePath::new(
            p,
            Stroke::new(2.0)
                .with_caps(Cap::Square)
                .with_join(Join::Bevel)
                .with_dashes(1.0, [4.0, 2.0]),
            Color::from_rgb8(0, 0, 255).with_alpha(0.5),
        ));
        // Transparent paint is left out.
        scene.push(FillPath::new(
            Rect::new(0.0, 0.0, 5.0, 5.0).to_path(0.1),
            Color::TRANSPARENT,
        ));
        let mut g = Group::new()
            .with_transform(Affine::scale(10.0))
            .with_clip(Rect::new(0.0, 0.0, 5.0, 5.0).to_path(0.1));
        g.push(FillPath::new(
            Rect::new(1.0, 1.0, 2.0, 2.0).to_path(0.1),
            Color::from_rgb8(10, 10, 10),
        ));
        scene.push(g);
        let eps = text(&scene);
        let t = tokens(&eps);
        assert_eq!(
            ["m", "l", "c", "h", "f", "F", "S", "W"].map(|op| count(&t, op)),
            [4, 1 + 1 + 3 + 3, 2, 4, 1, 1, 1, 1]
        );
        assert!(eps.contains(
            "\n1 0 0 rg\n1000 1000 m\n9000 1000 l\n9000 6333 6333 9000 1000 9000 c\nh\nF\n"
        ));
        // 50 % blue on white: 255·.498 ≈ 127.
        assert!(eps.contains("\n.498 .498 1 rg\n200 setlinewidth\n2 setlinecap\n2 setlinejoin\n[400 200] 100 setdash\n"));
        // The scaled group gets one more decimal: inner grid units are 1/1000.
        assert!(eps.contains("gsave\n[1 0 0 1 0 0] concat\n0 0 m\n"));
        assert!(eps.contains("\n.039 g\n"));
    }

    #[test]
    fn images_are_ascii85_flate_rgb() {
        let mut scene = Scene::new(20.0, 20.0);
        let pixels = vec![255, 0, 0, 255, 0, 0, 255, 0, 0, 255, 0, 128, 7, 7, 7, 255];
        let img = RgbaImage::new(2, 2, pixels).unwrap();
        scene.push(Image::new(img, Rect::new(2.0, 4.0, 12.0, 14.0)));
        let eps = text(&scene);
        let start = eps.find(" IMG\n").unwrap() + 5;
        let data = decode_ascii85(&eps[start..]);
        assert_eq!(data[..2], [0x78, 0x01]);
        assert_eq!(
            data,
            zlib(&[255, 0, 0, 255, 255, 255, 127, 255, 127, 7, 7, 7])
        );
        assert!(eps.contains("gsave [1000 0 0 -1000 200 1400] concat\n2 2 currentfile"));
        assert!(eps.contains("~>\ngrestore\n"));
    }

    #[test]
    fn ascii85_round_trip() {
        for len in 0..40 {
            let data: Vec<u8> = (0..len).map(|i| (i * 37 % 256) as u8).collect();
            let mut out = Vec::new();
            push_ascii85(&mut out, &data);
            assert_eq!(decode_ascii85(std::str::from_utf8(&out).unwrap()), data);
        }
        let mut out = Vec::new();
        push_ascii85(&mut out, &[0, 0, 0, 0, 1]);
        assert_eq!(out, b"z!<~>\n");
        // Reference: "Man " is "9jqo^" (Adobe PLRM example).
        let mut out = Vec::new();
        push_ascii85(&mut out, b"Man ");
        assert_eq!(out, b"9jqo^~>\n");
        let mut out = Vec::new();
        push_ascii85(&mut out, &vec![0xC8; 400]);
        let s = String::from_utf8(out).unwrap();
        assert!(s.lines().all(|l| l.len() <= 76 && !l.starts_with('%')));
    }

    #[test]
    fn deterministic() {
        let scene = demo_scene();
        assert_eq!(render_eps(&scene).unwrap(), render_eps(&scene).unwrap());
    }
}
