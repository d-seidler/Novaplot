//! PDF backend: a small direct writer for vector pages, sized in points.
//!
//! [`render_pdf`] writes one page; [`render_pdf_pages`] and [`render_pdf_document`] write
//! several pages that share opacity states and images, optionally with a title and an outline.
//! In documents, fill shapes that repeat as translations (glyphs) are stored once as forms.
//!
//! The page content is written with integer coordinates on a 1/100 pt grid (a scaling `cm`
//! maps them to points), graphics state changes are only written when a value changes, and
//! streams are compressed with the fast encoder in [`crate::deflate`].

use std::collections::HashMap;

use kurbo::{Affine, BezPath, Cap, Join, PathEl, Point, Rect};
use peniko::{Color, Fill};

use crate::RenderError;
use crate::deflate::zlib;
use crate::scene::{Group, Image, Primitive, RgbaImage, Scene, StrokePath};
use crate::vector::{
    GridPt, PAGE_DECIMALS, Seg, dashes_valid, decimals_for, for_each_seg, grid_scale, push_fixed,
    push_int, push_num, stretch_of, usable_transform,
};

/// Serialises `scene` as a single-page vector PDF.
///
/// The MediaBox is `scene.width_pt × scene.height_pt`, so 1 scene unit = 1 pt. Groups map to
/// saved graphics states with a `cm` transform and clip, colour alpha to `ExtGState` opacity,
/// and images to RGB XObjects with an alpha soft mask. Like the SVG backend, a stroke uses
/// `style.start_cap` for both ends. Object ids are not written. Coordinates are rounded to
/// 1/100 pt (finer inside scaled groups); non-finite points break a path into pieces, and
/// groups with a non-finite or singular transform are left out.
///
/// The output is deterministic: no creation date is written and the document ids are hashes
/// of the content. The producer is set to "Novaplot".
pub fn render_pdf(scene: &Scene) -> Result<Vec<u8>, RenderError> {
    let (w, h) = (scene.width_pt, scene.height_pt);
    // Beyond f32 range readers cannot represent the page.
    let valid = |v: f64| v.is_finite() && v > 0.0 && v <= f64::from(f32::MAX);
    if !(valid(w) && valid(h)) {
        return Err(RenderError::InvalidPageSize {
            width: w,
            height: h,
        });
    }
    let mut c = Content::default();
    c.page(scene);
    Ok(assemble(scene, &c))
}

/// One bookmark of the document outline of a multi-page PDF.
#[derive(Clone, Debug, PartialEq)]
pub struct OutlineEntry {
    /// Text shown in the reader's bookmark panel.
    pub title: String,
    /// Nesting level, 1 for the top level. An entry becomes a child of the closest preceding
    /// entry with a smaller level.
    pub level: u8,
    /// Index of the target page in the page list (0-based).
    pub page: usize,
    /// Target position on that page, in scene units (points from the top edge).
    pub y: f64,
}

/// Document-level settings of a multi-page PDF written by [`render_pdf_document`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PdfDocument {
    /// Document title for the PDF metadata; empty for none.
    pub title: String,
    /// Bookmarks in document order; entries pointing past the last page are left out.
    pub outline: Vec<OutlineEntry>,
}

/// Serialises `pages` as one multi-page vector PDF, one page per scene.
///
/// Like [`render_pdf`], but opacity states and images are shared: an image used on several
/// pages (the same pixel buffer) is stored once. Text arrives as glyph outlines, so the file
/// contains no fonts. Fails when `pages` is empty or a page size is invalid.
pub fn render_pdf_pages(pages: &[Scene]) -> Result<Vec<u8>, RenderError> {
    render_pdf_document(pages, &PdfDocument::default())
}

/// Like [`render_pdf_pages`], with a title in the metadata and a document outline.
///
/// Filled shapes that repeat as pure translations anywhere in the document (typically glyphs)
/// are stored once as Form XObjects and drawn with a translation, which keeps text-heavy
/// documents small without changing their appearance.
pub fn render_pdf_document(pages: &[Scene], doc: &PdfDocument) -> Result<Vec<u8>, RenderError> {
    document(pages, doc, true)
}

/// [`render_pdf_document`]; `dedupe == false` writes every fill inline.
fn document(pages: &[Scene], doc: &PdfDocument, dedupe: bool) -> Result<Vec<u8>, RenderError> {
    if pages.is_empty() {
        return Err(RenderError::Pdf(
            "a document needs at least one page".into(),
        ));
    }
    let mut c = Content::default();
    if dedupe {
        // First pass: count the shapes of all pages.
        c.shapes = Some(Shapes {
            counting: true,
            ..Shapes::default()
        });
        for scene in pages {
            check_page_size(scene)?;
            c.page(scene);
            c.buf.clear();
        }
        c.saved.clear();
        if let Some(s) = c.shapes.as_mut() {
            s.counting = false;
        }
    }
    let mut streams = Vec::with_capacity(pages.len());
    for scene in pages {
        check_page_size(scene)?;
        c.state = GState::default();
        c.saved.clear();
        c.page(scene);
        streams.push(zlib(&std::mem::take(&mut c.buf)));
    }
    Ok(assemble_pages(pages, &streams, &c, doc))
}

fn check_page_size(scene: &Scene) -> Result<(), RenderError> {
    let (w, h) = (scene.width_pt, scene.height_pt);
    let valid = |v: f64| v.is_finite() && v > 0.0 && v <= f64::from(f32::MAX);
    if valid(w) && valid(h) {
        Ok(())
    } else {
        Err(RenderError::InvalidPageSize {
            width: w,
            height: h,
        })
    }
}

/// Precision of the current group: coordinates are written as integers in units of
/// `10^-decimals` group units; `stretch` is the group's scale on the page.
#[derive(Clone, Copy)]
struct Ctx {
    decimals: u32,
    stretch: f64,
}

/// Graphics state values as written (in the current grid units).
#[derive(Clone, PartialEq)]
struct GState {
    fill: [u8; 3],
    stroke: [u8; 3],
    /// Fill and stroke alpha in 1/1000.
    fill_alpha: u16,
    stroke_alpha: u16,
    width: i64,
    cap: u8,
    join: u8,
    /// Miter limit in 1/1000.
    miter: i64,
    dash: Vec<i64>,
    dash_offset: i64,
}

impl Default for GState {
    /// The PDF initial graphics state.
    fn default() -> Self {
        Self {
            fill: [0; 3],
            stroke: [0; 3],
            fill_alpha: 1000,
            stroke_alpha: 1000,
            width: 1,
            cap: 0,
            join: 0,
            miter: 10_000,
            dash: Vec::new(),
            dash_offset: 0,
        }
    }
}

#[derive(Default)]
struct Content<'a> {
    buf: Vec<u8>,
    state: GState,
    saved: Vec<GState>,
    /// Opacity graphics states: (is stroke, alpha in 1/1000), named `/A{index}`.
    alphas: Vec<(bool, u16)>,
    alpha_ids: HashMap<(bool, u16), usize>,
    /// Images, named `/I{index}`; identical pixel buffers are shared.
    images: Vec<&'a RgbaImage>,
    image_ids: HashMap<(usize, usize), usize>,
    /// Repeated shapes as forms; `None` writes every fill inline.
    shapes: Option<Shapes>,
}

impl<'a> Content<'a> {
    /// Writes the content of one page (coordinate setup, background, items).
    fn page(&mut self, scene: &'a Scene) {
        let (w, h) = (scene.width_pt, scene.height_pt);
        // Page space is y-up in points; content space is y-down in grid units.
        self.buf.extend_from_slice(b"0.01 0 0 -0.01 0 ");
        push_num(&mut self.buf, h, 6);
        self.buf.extend_from_slice(b" cm\n");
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
            self.fill(&page, Fill::NonZero, bg, root);
        }
        self.items(&scene.items, root);
    }

    fn items(&mut self, items: &'a [Primitive], ctx: Ctx) {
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
        let Some((rgb, alpha)) = paint(color) else {
            return;
        };
        if self.shapes.is_some()
            && (self.fill_shapes(path, rule, rgb, alpha, ctx) || self.counting())
        {
            return;
        }
        let (mark, before) = (self.buf.len(), self.state.clone());
        self.set_fill(rgb, alpha);
        // Like krilla before: shapes without area are not filled (viewers may show a hairline).
        let has_area = |b: [i64; 4]| b[0] < b[2] && b[1] < b[3];
        match self.path(path, ctx) {
            Some(b) if has_area(b) => self.buf.extend_from_slice(match rule {
                Fill::NonZero => b"f\n",
                Fill::EvenOdd => b"f*\n",
            }),
            _ => {
                self.buf.truncate(mark);
                self.state = before;
            }
        }
    }

    /// Forms of repeated shapes written so far.
    fn forms(&self) -> &[([i64; 4], Vec<u8>)] {
        self.shapes.as_ref().map_or(&[], |s| &s.forms)
    }

    /// True in the shape counting pass, where only fills matter.
    fn counting(&self) -> bool {
        self.shapes.as_ref().is_some_and(|s| s.counting)
    }

    fn stroke(&mut self, p: &StrokePath, ctx: Ctx) {
        let Some((rgb, alpha)) = paint(p.color) else {
            return;
        };
        if self.counting() {
            return;
        }
        let s = &p.style;
        // As in SVG and the raster backend, a zero width draws nothing (PDF: thinnest line).
        if !(s.width.is_finite() && s.width != 0.0) {
            return;
        }
        let scale = grid_scale(ctx.decimals);
        let units = |v: f64| {
            let n = (v * scale).round();
            if n.is_finite() { n as i64 } else { 0 }
        };
        let (mark, before) = (self.buf.len(), self.state.clone());
        self.set_stroke(rgb, alpha);
        let width = units(s.width.abs());
        if width != self.state.width {
            push_int(&mut self.buf, width);
            self.buf.extend_from_slice(b" w\n");
            self.state.width = width;
        }
        let cap = match s.start_cap {
            Cap::Butt => 0,
            Cap::Round => 1,
            Cap::Square => 2,
        };
        if cap != self.state.cap {
            self.buf.extend_from_slice(&[b'0' + cap, b' ', b'J', b'\n']);
            self.state.cap = cap;
        }
        let join = match s.join {
            Join::Miter => 0,
            Join::Round => 1,
            Join::Bevel => 2,
        };
        if join != self.state.join {
            self.buf
                .extend_from_slice(&[b'0' + join, b' ', b'j', b'\n']);
            self.state.join = join;
        }
        if join == 0 {
            let miter = if s.miter_limit.is_finite() {
                (s.miter_limit.clamp(1.0, 1e6) * 1000.0).round() as i64
            } else {
                10_000
            };
            if miter != self.state.miter {
                push_fixed(&mut self.buf, miter, 3, true);
                self.buf.extend_from_slice(b" M\n");
                self.state.miter = miter;
            }
        }
        // Invalid patterns are drawn solid; PDF readers may reject or hang on them.
        let (dash, offset) = if dashes_valid(&s.dash_pattern) {
            let dash: Vec<i64> = s.dash_pattern.iter().map(|&d| units(d)).collect();
            if dash.iter().sum::<i64>() > 0 {
                (dash, units(s.dash_offset))
            } else {
                (Vec::new(), 0)
            }
        } else {
            (Vec::new(), 0)
        };
        if dash != self.state.dash || offset != self.state.dash_offset {
            self.buf.push(b'[');
            for (i, &d) in dash.iter().enumerate() {
                if i > 0 {
                    self.buf.push(b' ');
                }
                push_int(&mut self.buf, d);
            }
            self.buf.extend_from_slice(b"] ");
            push_int(&mut self.buf, offset);
            self.buf.extend_from_slice(b" d\n");
            self.state.dash = dash;
            self.state.dash_offset = offset;
        }
        if self.path(&p.path, ctx).is_some() {
            self.buf.extend_from_slice(b"S\n");
        } else {
            self.buf.truncate(mark);
            self.state = before;
        }
    }

    fn group(&mut self, g: &'a Group, ctx: Ctx) {
        if !usable_transform(g.transform) {
            return;
        }
        let stretch = ctx.stretch * stretch_of(g.transform);
        let inner = Ctx {
            decimals: decimals_for(stretch),
            stretch,
        };
        let mark = self.buf.len();
        self.buf.extend_from_slice(b"q\n");
        self.saved.push(self.state.clone());
        if g.transform != Affine::IDENTITY || inner.decimals != ctx.decimals {
            // Maps inner grid units to outer grid units.
            let k = grid_scale(ctx.decimals) / grid_scale(inner.decimals);
            let c = g.transform.as_coeffs();
            for (i, v) in c.iter().enumerate() {
                let v = if i < 4 {
                    v * k
                } else {
                    v * grid_scale(ctx.decimals)
                };
                push_num(&mut self.buf, v, 8);
                self.buf.push(b' ');
            }
            self.buf.extend_from_slice(b"cm\n");
        }
        if let Some(clip) = &g.clip {
            if self.path(clip, inner).is_none() {
                // An empty clip outline clips everything away.
                self.buf.truncate(mark);
                self.state = self.saved.pop().unwrap_or_default();
                return;
            }
            self.buf.extend_from_slice(b"W n\n");
        }
        self.items(&g.children, inner);
        self.buf.extend_from_slice(b"Q\n");
        self.state = self.saved.pop().unwrap_or_default();
    }

    fn image(&mut self, img: &'a Image, ctx: Ctx) {
        let r = img.dest.abs();
        let finite = [r.x0, r.y0, r.x1, r.y1].iter().all(|v| v.is_finite());
        if !(finite && r.width() > 0.0 && r.height() > 0.0) || self.counting() {
            return;
        }
        let data = img.image.data();
        let key = (data.as_ptr() as usize, data.len());
        let next = self.images.len();
        let id = *self.image_ids.entry(key).or_insert(next);
        if id == next {
            self.images.push(&img.image);
        }
        // The fill alpha applies to images too.
        self.set_alpha(false, 1000);
        let s = grid_scale(ctx.decimals);
        self.buf.extend_from_slice(b"q ");
        // The image's unit square, top row at y = 1, onto `r` in y-down grid units.
        for v in [r.width() * s, 0.0, 0.0, -r.height() * s, r.x0 * s, r.y1 * s] {
            push_num(&mut self.buf, v, 4);
            self.buf.push(b' ');
        }
        self.buf.extend_from_slice(b"cm /I");
        push_int(&mut self.buf, id as i64);
        self.buf.extend_from_slice(b" Do Q\n");
    }

    fn set_fill(&mut self, rgb: [u8; 3], alpha: u16) {
        self.set_alpha(false, alpha);
        if rgb != self.state.fill {
            push_color(&mut self.buf, rgb, b"g\n", b"rg\n");
            self.state.fill = rgb;
        }
    }

    fn set_stroke(&mut self, rgb: [u8; 3], alpha: u16) {
        self.set_alpha(true, alpha);
        if rgb != self.state.stroke {
            push_color(&mut self.buf, rgb, b"G\n", b"RG\n");
            self.state.stroke = rgb;
        }
    }

    fn set_alpha(&mut self, stroke: bool, alpha: u16) {
        let cur = if stroke {
            &mut self.state.stroke_alpha
        } else {
            &mut self.state.fill_alpha
        };
        if *cur == alpha {
            return;
        }
        *cur = alpha;
        let next = self.alphas.len();
        let id = *self.alpha_ids.entry((stroke, alpha)).or_insert(next);
        if id == next {
            self.alphas.push((stroke, alpha));
        }
        self.buf.extend_from_slice(b"/A");
        push_int(&mut self.buf, id as i64);
        self.buf.extend_from_slice(b" gs\n");
    }

    /// Writes the path operators of `path`; returns the grid bounding box (x0, y0, x1, y1),
    /// or `None` (and writes nothing) if it has no segment.
    fn path(&mut self, path: &BezPath, ctx: Ctx) -> Option<[i64; 4]> {
        write_path(&mut self.buf, path, grid_scale(ctx.decimals))
    }
}

/// Repeated fill shapes of a document, drawn through Form XObjects named `/G{index}`.
///
/// A fill is split into parts whose control-point boxes do not touch (for text: glyphs), so
/// filling the parts one by one looks exactly like filling the whole path. A part is keyed by
/// its path relative to its first point on the output grid; parts that occur more than once
/// in the document become forms.
#[derive(Default)]
struct Shapes {
    /// Counting pass: only record shapes, write nothing that is kept.
    counting: bool,
    /// Shape key (grid decimals, relative path with fill operator) to shape index.
    ids: HashMap<(u32, Vec<u8>), usize>,
    /// Occurrences of each shape in the document.
    uses: Vec<u32>,
    /// Form index of each shape, once written.
    form: Vec<Option<usize>>,
    /// Forms in first-use order: grid bounding box and content (path and fill operator).
    forms: Vec<([i64; 4], Vec<u8>)>,
}

impl Content<'_> {
    /// Fills `path` in parts, drawing repeated parts through forms. Returns `false` (having
    /// written nothing) when the path cannot be split, so the caller writes it inline.
    fn fill_shapes(
        &mut self,
        path: &BezPath,
        rule: Fill,
        rgb: [u8; 3],
        alpha: u16,
        ctx: Ctx,
    ) -> bool {
        let Some(parts) = parts(path) else {
            return false;
        };
        let Some(shapes) = self.shapes.as_mut() else {
            return false;
        };
        let scale = grid_scale(ctx.decimals);
        let op: &[u8] = match rule {
            Fill::NonZero => b"f\n",
            Fill::EvenOdd => b"f*\n",
        };
        let has_area = |b: [i64; 4]| b[0] < b[2] && b[1] < b[3];
        let mut inline = BezPath::new();
        let mut uses: Vec<(usize, i64, i64)> = Vec::new();
        for part in parts {
            let Some(p0) = part.elements().first().and_then(PathEl::end_point) else {
                continue;
            };
            let rel = Affine::translate(-p0.to_vec2()) * &part;
            let mut key = Vec::new();
            match write_path(&mut key, &rel, scale) {
                Some(b) if has_area(b) => key.extend_from_slice(op),
                _ => continue,
            }
            let next = shapes.uses.len();
            let key = (ctx.decimals, key);
            if shapes.counting {
                let id = *shapes.ids.entry(key).or_insert(next);
                if id == next {
                    shapes.uses.push(0);
                    shapes.form.push(None);
                }
                shapes.uses[id] += 1;
                continue;
            }
            match shapes.ids.get(&key) {
                Some(&id) if shapes.uses[id] > 1 => {
                    let form = match shapes.form[id] {
                        Some(f) => f,
                        None => {
                            let bbox = write_path(&mut Vec::new(), &rel, scale).unwrap_or_default();
                            shapes.forms.push((bbox, key.1));
                            shapes.form[id] = Some(shapes.forms.len() - 1);
                            shapes.forms.len() - 1
                        }
                    };
                    let at = |v: f64| (v * scale).round().clamp(-1e15, 1e15) as i64;
                    uses.push((form, at(p0.x), at(p0.y)));
                }
                _ => inline.extend(part),
            }
        }
        if shapes.counting || (uses.is_empty() && inline.elements().is_empty()) {
            return true;
        }
        self.set_fill(rgb, alpha);
        if !inline.elements().is_empty() {
            // Parts were checked to have area, so this writes a path.
            self.path(&inline, ctx);
            self.buf.extend_from_slice(op);
        }
        for (form, x, y) in uses {
            self.buf.extend_from_slice(b"q 1 0 0 1 ");
            push_int(&mut self.buf, x);
            self.buf.push(b' ');
            push_int(&mut self.buf, y);
            self.buf.extend_from_slice(b" cm /G");
            push_int(&mut self.buf, form as i64);
            self.buf.extend_from_slice(b" Do Q\n");
        }
        true
    }
}

/// Splits `path` into parts whose subpaths' control-point boxes do not touch those of other
/// parts, in order of first subpath. `None` if a point is not finite or the path does not
/// start with a move.
fn parts(path: &BezPath) -> Option<Vec<BezPath>> {
    let els = path.elements();
    if !matches!(els.first(), Some(PathEl::MoveTo(_))) {
        return None;
    }
    // Subpath element ranges and boxes.
    let mut subs: Vec<(usize, usize, Rect)> = Vec::new();
    for (i, el) in els.iter().enumerate() {
        let pts: &[Point] = match el {
            PathEl::MoveTo(p) | PathEl::LineTo(p) => std::slice::from_ref(p),
            PathEl::QuadTo(a, p) => &[*a, *p],
            PathEl::CurveTo(a, b, p) => &[*a, *b, *p],
            PathEl::ClosePath => &[],
        };
        if pts.iter().any(|p| !(p.x.is_finite() && p.y.is_finite())) {
            return None;
        }
        if let PathEl::MoveTo(p) = el {
            subs.push((i, i + 1, Rect::from_points(*p, *p)));
        }
        let last = subs.last_mut()?;
        last.1 = i + 1;
        for p in pts {
            last.2 = last.2.union_pt(*p);
        }
    }
    // Union-find over touching boxes, with a sweep along x.
    let n = subs.len();
    let mut parent: Vec<usize> = (0..n).collect();
    fn root(parent: &mut [usize], mut i: usize) -> usize {
        while parent[i] != i {
            parent[i] = parent[parent[i]];
            i = parent[i];
        }
        i
    }
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|&a, &b| subs[a].2.x0.total_cmp(&subs[b].2.x0));
    let mut active: Vec<usize> = Vec::new();
    for &i in &order {
        let r = subs[i].2;
        active.retain(|&j| subs[j].2.x1 >= r.x0);
        for &j in &active {
            let s = subs[j].2;
            if s.y0 <= r.y1 && r.y0 <= s.y1 {
                let (a, b) = (root(&mut parent, i), root(&mut parent, j));
                parent[a.max(b)] = a.min(b);
            }
        }
        active.push(i);
    }
    let mut slot = vec![usize::MAX; n];
    let mut out: Vec<BezPath> = Vec::new();
    for (i, &(from, to, _)) in subs.iter().enumerate() {
        let r = root(&mut parent, i);
        if slot[r] == usize::MAX {
            slot[r] = out.len();
            out.push(BezPath::new());
        }
        out[slot[r]].extend(els[from..to].iter().copied());
    }
    Some(out)
}

/// Writes the path operators of `path` on a grid of `1/scale` units; returns the grid bounding
/// box (x0, y0, x1, y1), or `None` (and writes nothing) if it has no segment.
fn write_path(out: &mut Vec<u8>, path: &BezPath, scale: f64) -> Option<[i64; 4]> {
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
    for_each_seg(path, scale, |seg| match seg {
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
            // Degree elevation: c1 = p0 + 2/3 (a - p0), c2 = p + 2/3 (a - p).
            let third = |from: i64, to: i64| from + ((to - from) as f64 * 2.0 / 3.0).round() as i64;
            let c1 = (third(cur.0, a.0), third(cur.1, a.1));
            let c2 = (third(p.0, a.0), third(p.1, a.1));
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

/// sRGB bytes and alpha in 1/1000; `None` for invisible (fully transparent) paint.
fn paint(color: Color) -> Option<([u8; 3], u16)> {
    let c = color.to_rgba8();
    let a = color.components[3];
    let alpha = if a.is_nan() {
        1000
    } else {
        (a.clamp(0.0, 1.0) * 1000.0).round() as u16
    };
    (alpha > 0).then_some(([c.r, c.g, c.b], alpha))
}

fn push_color(out: &mut Vec<u8>, rgb: [u8; 3], gray_op: &[u8], rgb_op: &[u8]) {
    // 1/1000 resolves all 256 levels.
    let level = |v: u8| (i64::from(v) * 1000 + 127) / 255;
    if rgb[0] == rgb[1] && rgb[1] == rgb[2] {
        push_fixed(out, level(rgb[0]), 3, false);
        out.push(b' ');
        out.extend_from_slice(gray_op);
    } else {
        for v in rgb {
            push_fixed(out, level(v), 3, false);
            out.push(b' ');
        }
        out.extend_from_slice(rgb_op);
    }
}

/// Writes the file: catalog 1, pages 2, page 3, content 4, info 5, then the opacity states,
/// then each image followed by its soft mask.
fn assemble(scene: &Scene, c: &Content<'_>) -> Vec<u8> {
    let content = zlib(&c.buf);
    let mut pdf = Writer {
        out: Vec::with_capacity(content.len() + 4096),
        offsets: Vec::new(),
    };
    pdf.out.extend_from_slice(b"%PDF-1.7\n%\xb5\xed\xae\xfb\n");
    let first_alpha = 6;
    let first_image = first_alpha + c.alphas.len();
    let (image_objs, _) = image_objects(&c.images, first_image);

    pdf.object(1, b"<< /Type /Catalog /Pages 2 0 R >>");
    pdf.object(2, b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>");
    let mut page = page_dict(scene, c, first_alpha, &image_objs);
    page.extend_from_slice(b" /Contents 4 0 R >>");
    pdf.object(3, &page);
    pdf.stream(4, b"", &content);
    pdf.object(5, b"<< /Producer (Novaplot) >>");
    write_resources(&mut pdf, c, first_alpha, &image_objs);
    pdf.finish(5)
}

/// Writes a multi-page file: catalog 1, pages 2, info 3, then a page and its content for
/// each page, then the opacity states, the images (each followed by its soft mask), the
/// forms, the shared resource dictionary and the outline.
fn assemble_pages(
    pages: &[Scene],
    streams: &[Vec<u8>],
    c: &Content<'_>,
    doc: &PdfDocument,
) -> Vec<u8> {
    let mut pdf = Writer {
        out: Vec::with_capacity(streams.iter().map(Vec::len).sum::<usize>() + 4096),
        offsets: Vec::new(),
    };
    pdf.out.extend_from_slice(b"%PDF-1.7\n%\xb5\xed\xae\xfb\n");
    let page_obj = |i: usize| 4 + 2 * i;
    let first_alpha = page_obj(pages.len());
    let first_image = first_alpha + c.alphas.len();
    let (image_objs, first_form) = image_objects(&c.images, first_image);
    // One resource dictionary shared by all pages.
    let resources = first_form + c.forms().len();
    let first_outline = resources + 1;
    let outline: Vec<&OutlineEntry> = doc
        .outline
        .iter()
        .filter(|e| e.page < pages.len())
        .collect();

    let mut catalog = b"<< /Type /Catalog /Pages 2 0 R".to_vec();
    if !outline.is_empty() {
        catalog.extend_from_slice(b" /Outlines ");
        push_ref(&mut catalog, first_outline);
        catalog.extend_from_slice(b" /PageMode /UseOutlines");
    }
    catalog.extend_from_slice(b" >>");
    pdf.object(1, &catalog);
    let mut kids = b"<< /Type /Pages /Kids [".to_vec();
    for i in 0..pages.len() {
        if i > 0 {
            kids.push(b' ');
        }
        push_ref(&mut kids, page_obj(i));
    }
    kids.extend_from_slice(b"] /Count ");
    push_int(&mut kids, pages.len() as i64);
    kids.extend_from_slice(b" >>");
    pdf.object(2, &kids);
    let mut info = b"<< /Producer (Novaplot)".to_vec();
    if !doc.title.is_empty() {
        info.extend_from_slice(b" /Title ");
        push_text_string(&mut info, &doc.title);
    }
    info.extend_from_slice(b" >>");
    pdf.object(3, &info);
    for (i, (scene, stream)) in pages.iter().zip(streams).enumerate() {
        let mut page = page_head(scene);
        push_ref(&mut page, resources);
        page.extend_from_slice(b" /Contents ");
        push_ref(&mut page, page_obj(i) + 1);
        page.extend_from_slice(b" >>");
        pdf.object(page_obj(i), &page);
        pdf.stream(page_obj(i) + 1, b"", stream);
    }
    write_resources(&mut pdf, c, first_alpha, &image_objs);
    write_forms(&mut pdf, c, first_form);
    pdf.object(
        resources,
        &resources_dict(c, first_alpha, &image_objs, first_form),
    );
    write_outline(&mut pdf, &outline, first_outline, pages, page_obj);
    pdf.finish(3)
}

/// Writes the outline root at `root` and the entries after it, as a tree by level.
fn write_outline(
    pdf: &mut Writer,
    entries: &[&OutlineEntry],
    root: usize,
    pages: &[Scene],
    page_obj: impl Fn(usize) -> usize,
) {
    if entries.is_empty() {
        return;
    }
    let n = entries.len();
    let obj = |i: usize| root + 1 + i;
    // Parent of each entry (None = root), found with a stack of open ancestors.
    let mut parent = vec![None; n];
    let mut stack: Vec<usize> = Vec::new();
    for (i, e) in entries.iter().enumerate() {
        while stack.last().is_some_and(|&j| entries[j].level >= e.level) {
            stack.pop();
        }
        parent[i] = stack.last().copied();
        stack.push(i);
    }
    let children =
        |p: Option<usize>| -> Vec<usize> { (0..n).filter(|&i| parent[i] == p).collect() };
    // Number of descendants (all entries are shown open).
    let mut count = vec![0usize; n];
    for i in (0..n).rev() {
        if let Some(p) = parent[i] {
            count[p] += count[i] + 1;
        }
    }
    let top = children(None);
    let mut d = b"<< /Type /Outlines /First ".to_vec();
    push_ref(&mut d, obj(top[0]));
    d.extend_from_slice(b" /Last ");
    push_ref(&mut d, obj(top[top.len() - 1]));
    d.extend_from_slice(b" /Count ");
    push_int(&mut d, n as i64);
    d.extend_from_slice(b" >>");
    pdf.object(root, &d);
    for (i, e) in entries.iter().enumerate() {
        let siblings = children(parent[i]);
        let at = siblings.iter().position(|&s| s == i).unwrap_or(0);
        let mut d = b"<< /Title ".to_vec();
        push_text_string(&mut d, &e.title);
        d.extend_from_slice(b" /Parent ");
        push_ref(&mut d, parent[i].map_or(root, obj));
        if at > 0 {
            d.extend_from_slice(b" /Prev ");
            push_ref(&mut d, obj(siblings[at - 1]));
        }
        if let Some(&next) = siblings.get(at + 1) {
            d.extend_from_slice(b" /Next ");
            push_ref(&mut d, obj(next));
        }
        let kids = children(Some(i));
        if let (Some(&first), Some(&last)) = (kids.first(), kids.last()) {
            d.extend_from_slice(b" /First ");
            push_ref(&mut d, obj(first));
            d.extend_from_slice(b" /Last ");
            push_ref(&mut d, obj(last));
            d.extend_from_slice(b" /Count ");
            push_int(&mut d, count[i] as i64);
        }
        d.extend_from_slice(b" /Dest [");
        push_ref(&mut d, page_obj(e.page));
        d.extend_from_slice(b" /XYZ 0 ");
        let h = pages[e.page].height_pt;
        let y = if e.y.is_finite() {
            e.y.clamp(0.0, h)
        } else {
            0.0
        };
        push_num(&mut d, h - y, 2);
        d.extend_from_slice(b" null] >>");
        pdf.object(obj(i), &d);
    }
}

/// Object ids of the images from `first` on (with soft masks for images that are not fully
/// opaque), and the next free id.
fn image_objects(images: &[&RgbaImage], first: usize) -> (Vec<(usize, Option<usize>)>, usize) {
    let mut image_objs = Vec::new();
    let mut next = first;
    for img in images {
        let opaque = img.data().as_chunks::<4>().0.iter().all(|p| p[3] == 255);
        image_objs.push((next, (!opaque).then_some(next + 1)));
        next += if opaque { 1 } else { 2 };
    }
    (image_objs, next)
}

/// The page dictionary up to (not including) `/Contents`, with all shared resources.
fn page_dict(
    scene: &Scene,
    c: &Content<'_>,
    first_alpha: usize,
    image_objs: &[(usize, Option<usize>)],
) -> Vec<u8> {
    let mut page = page_head(scene);
    page.extend_from_slice(&resources_dict(c, first_alpha, image_objs, 0));
    page
}

/// The page dictionary up to `/Resources`.
fn page_head(scene: &Scene) -> Vec<u8> {
    let mut page = b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 ".to_vec();
    push_num(&mut page, scene.width_pt, 6);
    page.push(b' ');
    push_num(&mut page, scene.height_pt, 6);
    page.extend_from_slice(b"] /Resources ");
    page
}

/// The resource dictionary: opacity states, images and the forms from object `first_form` on.
fn resources_dict(
    c: &Content<'_>,
    first_alpha: usize,
    image_objs: &[(usize, Option<usize>)],
    first_form: usize,
) -> Vec<u8> {
    let mut page = b"<<".to_vec();
    if !c.alphas.is_empty() {
        page.extend_from_slice(b" /ExtGState <<");
        for i in 0..c.alphas.len() {
            push_name_ref(&mut page, b"A", i, first_alpha + i);
        }
        page.extend_from_slice(b" >>");
    }
    let forms = c.forms();
    if !c.images.is_empty() || !forms.is_empty() {
        page.extend_from_slice(b" /XObject <<");
        for (i, &(obj, _)) in image_objs.iter().enumerate() {
            push_name_ref(&mut page, b"I", i, obj);
        }
        for i in 0..forms.len() {
            push_name_ref(&mut page, b"G", i, first_form + i);
        }
        page.extend_from_slice(b" >>");
    }
    page.extend_from_slice(b" >>");
    page
}

/// Writes the forms of repeated shapes from object `first` on.
fn write_forms(pdf: &mut Writer, c: &Content<'_>, first: usize) {
    for (i, (b, content)) in c.forms().iter().enumerate() {
        let mut d = b"/Type /XObject /Subtype /Form /BBox [".to_vec();
        for (k, v) in b.iter().enumerate() {
            if k > 0 {
                d.push(b' ');
            }
            push_int(&mut d, *v);
        }
        d.push(b']');
        pdf.stream(first + i, &d, &zlib(content));
    }
}

/// Writes the opacity states and the images with their soft masks.
fn write_resources(
    pdf: &mut Writer,
    c: &Content<'_>,
    first_alpha: usize,
    image_objs: &[(usize, Option<usize>)],
) {
    for (i, &(stroke, alpha)) in c.alphas.iter().enumerate() {
        let mut d = b"<< /Type /ExtGState ".to_vec();
        d.extend_from_slice(if stroke { b"/CA " } else { b"/ca " });
        push_fixed(&mut d, i64::from(alpha), 3, true);
        d.extend_from_slice(b" >>");
        pdf.object(first_alpha + i, &d);
    }
    for (img, &(obj, mask)) in c.images.iter().zip(image_objs) {
        let mut rgb = Vec::with_capacity(img.data().len() / 4 * 3);
        let mut alpha = Vec::new();
        for p in img.data().as_chunks::<4>().0 {
            rgb.extend_from_slice(&p[..3]);
            if mask.is_some() {
                alpha.push(p[3]);
            }
        }
        let dict = |gray: bool, mask: Option<usize>| {
            let mut d = b"/Type /XObject /Subtype /Image /Width ".to_vec();
            push_int(&mut d, i64::from(img.width()));
            d.extend_from_slice(b" /Height ");
            push_int(&mut d, i64::from(img.height()));
            d.extend_from_slice(if gray {
                b" /ColorSpace /DeviceGray"
            } else {
                b" /ColorSpace /DeviceRGB"
            });
            d.extend_from_slice(b" /BitsPerComponent 8");
            if let Some(m) = mask {
                d.extend_from_slice(b" /SMask ");
                push_int(&mut d, m as i64);
                d.extend_from_slice(b" 0 R");
            }
            d
        };
        pdf.stream(obj, &dict(false, mask), &zlib(&rgb));
        if let Some(m) = mask {
            pdf.stream(m, &dict(true, None), &zlib(&alpha));
        }
    }
}

fn push_ref(out: &mut Vec<u8>, obj: usize) {
    push_int(out, obj as i64);
    out.extend_from_slice(b" 0 R");
}

/// A PDF text string: UTF-16BE with byte order mark, hex encoded.
fn push_text_string(out: &mut Vec<u8>, s: &str) {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    out.extend_from_slice(b"<FEFF");
    for unit in s.encode_utf16() {
        for shift in [12, 8, 4, 0] {
            out.push(HEX[usize::from((unit >> shift) & 0xf)]);
        }
    }
    out.push(b'>');
}

fn push_name_ref(out: &mut Vec<u8>, prefix: &[u8], index: usize, obj: usize) {
    out.extend_from_slice(b" /");
    out.extend_from_slice(prefix);
    push_int(out, index as i64);
    out.push(b' ');
    push_int(out, obj as i64);
    out.extend_from_slice(b" 0 R");
}

struct Writer {
    out: Vec<u8>,
    /// Byte offset of object `i + 1`.
    offsets: Vec<usize>,
}

impl Writer {
    fn start(&mut self, id: usize) {
        if self.offsets.len() < id {
            self.offsets.resize(id, 0);
        }
        self.offsets[id - 1] = self.out.len();
        push_int(&mut self.out, id as i64);
        self.out.extend_from_slice(b" 0 obj\n");
    }

    fn object(&mut self, id: usize, body: &[u8]) {
        self.start(id);
        self.out.extend_from_slice(body);
        self.out.extend_from_slice(b"\nendobj\n");
    }

    /// A Flate-compressed stream; `dict` holds extra dictionary entries.
    fn stream(&mut self, id: usize, dict: &[u8], data: &[u8]) {
        self.start(id);
        self.out.extend_from_slice(b"<< ");
        self.out.extend_from_slice(dict);
        self.out
            .extend_from_slice(b" /Filter /FlateDecode /Length ");
        push_int(&mut self.out, data.len() as i64);
        self.out.extend_from_slice(b" >>\nstream\n");
        self.out.extend_from_slice(data);
        self.out.extend_from_slice(b"\nendstream\nendobj\n");
    }

    /// Writes the cross-reference table and the trailer; `info` is the info dictionary's id.
    fn finish(mut self, info: usize) -> Vec<u8> {
        let id = content_id(&self.out);
        let xref = self.out.len();
        let n = self.offsets.len() + 1;
        self.out.extend_from_slice(b"xref\n0 ");
        push_int(&mut self.out, n as i64);
        self.out.extend_from_slice(b"\n0000000000 65535 f \n");
        for &off in &self.offsets {
            let digits = format!("{off:010}");
            self.out.extend_from_slice(digits.as_bytes());
            self.out.extend_from_slice(b" 00000 n \n");
        }
        self.out.extend_from_slice(b"trailer\n<< /Size ");
        push_int(&mut self.out, n as i64);
        self.out.extend_from_slice(b" /Root 1 0 R /Info ");
        push_ref(&mut self.out, info);
        self.out.extend_from_slice(b" /ID [<");
        self.out.extend_from_slice(id.as_bytes());
        self.out.extend_from_slice(b"> <");
        self.out.extend_from_slice(id.as_bytes());
        self.out.extend_from_slice(b">] >>\nstartxref\n");
        push_int(&mut self.out, xref as i64);
        self.out.extend_from_slice(b"\n%%EOF\n");
        self.out
    }
}

/// 128-bit hex digest of the file body (two FNV-1a variants), for the trailer `/ID`.
fn content_id(data: &[u8]) -> String {
    // Word-wise for speed; this is an identifier, not a checksum.
    let fnv = |mut h: u64| {
        let (words, tail) = data.as_chunks::<8>();
        for w in words {
            h = (h ^ u64::from_le_bytes(*w)).wrapping_mul(0x0100_0000_01b3);
        }
        for &b in tail {
            h = (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
        }
        h
    };
    format!(
        "{:016x}{:016x}",
        fnv(0xcbf2_9ce4_8422_2325),
        fnv(0x6c62_272e_07bb_0142)
    )
}

#[cfg(test)]
mod tests {
    use kurbo::{Rect, Shape};

    use super::*;
    use crate::demo_scene;
    use crate::scene::FillPath;

    fn count(hay: &[u8], needle: &[u8]) -> usize {
        hay.windows(needle.len()).filter(|w| *w == needle).count()
    }

    fn page_with(image: &RgbaImage, alpha: f32) -> Scene {
        let mut s = Scene::new(200.0, 100.0);
        s.push(Image::new(image.clone(), Rect::new(10.0, 10.0, 50.0, 50.0)));
        let c = Color::from_rgba8(200, 0, 0, 255).with_alpha(alpha);
        s.push(FillPath::new(
            Rect::new(60.0, 10.0, 90.0, 40.0).to_path(0.1),
            c,
        ));
        s
    }

    /// Pages share images and opacity states; the page tree, title and outline parse.
    #[test]
    fn pages_share_resources() {
        let image = RgbaImage::new(2, 1, vec![255, 0, 0, 255, 0, 0, 255, 128]).unwrap();
        let pages = vec![page_with(&image, 0.5), demo_scene(), page_with(&image, 0.5)];
        let doc = PdfDocument {
            title: "Guide – Ä".into(),
            outline: vec![
                OutlineEntry {
                    title: "One".into(),
                    level: 1,
                    page: 0,
                    y: 20.0,
                },
                OutlineEntry {
                    title: "One.a".into(),
                    level: 2,
                    page: 1,
                    y: 0.0,
                },
                OutlineEntry {
                    title: "Two".into(),
                    level: 1,
                    page: 2,
                    y: 50.0,
                },
                OutlineEntry {
                    title: "Missing page".into(),
                    level: 1,
                    page: 9,
                    y: 0.0,
                },
            ],
        };
        let pdf = render_pdf_document(&pages, &doc).unwrap();
        assert!(pdf.starts_with(b"%PDF-"));
        assert_eq!(count(&pdf, b"/Count 3 >>"), 2, "page tree and outline root");
        // The third page reuses the first page's image and opacity state.
        let two = render_pdf_pages(&pages[..2]).unwrap();
        assert_eq!(
            count(&pdf, b"/Subtype /Image"),
            count(&two, b"/Subtype /Image")
        );
        assert_eq!(
            count(&pdf, b"/Type /ExtGState"),
            count(&two, b"/Type /ExtGState")
        );
        assert_eq!(count(&pdf, b"/Font"), 0, "text is outlines");
        let parsed = lopdf::Document::load_mem(&pdf).expect("PDF parses");
        assert_eq!(parsed.get_pages().len(), 3);
        let info = parsed.trailer.get(b"Info").unwrap().as_reference().unwrap();
        let info = parsed.get_dictionary(info).unwrap();
        let title = info.get(b"Title").unwrap().as_str().unwrap();
        let expected: Vec<u8> = [0xFE, 0xFF]
            .into_iter()
            .chain("Guide – Ä".encode_utf16().flat_map(u16::to_be_bytes))
            .collect();
        assert_eq!(title, expected.as_slice());
        let root = parsed.trailer.get(b"Root").unwrap().as_reference().unwrap();
        let catalog = parsed.get_dictionary(root).unwrap();
        let outlines = catalog.get(b"Outlines").unwrap().as_reference().unwrap();
        let outlines = parsed.get_dictionary(outlines).unwrap();
        let first = outlines.get(b"First").unwrap().as_reference().unwrap();
        let first = parsed.get_dictionary(first).unwrap();
        assert_eq!(first.get(b"Count").unwrap().as_i64().unwrap(), 1);
        assert!(first.get(b"Next").is_ok() && first.get(b"Prev").is_err());
    }

    /// Glyph-like outlines with their first point at the glyph origin: an "o" (ring with a
    /// reversed hole, one part) and an "i" (stem and a separate dot, two parts).
    fn glyph(o: bool, x: f64, y: f64) -> BezPath {
        use kurbo::Circle;
        if o {
            let mut p = Circle::new((x - 3.0, y), 3.0).to_path(0.01);
            p.extend(
                Circle::new((x - 3.0, y), 1.8)
                    .to_path(0.01)
                    .reverse_subpaths(),
            );
            p
        } else {
            let mut p = Rect::new(x, y, x + 1.5, y + 5.0).to_path(0.1);
            p.extend(Circle::new((x + 0.75, y - 2.0), 0.9).to_path(0.01));
            p
        }
    }

    /// Repeated glyph parts become one form each; every occurrence is drawn at the right
    /// translation and colour, and the file is far smaller than with inline paths.
    #[test]
    fn repeated_shapes_become_forms() {
        let colors = [[200u8, 30, 30], [0, 0, 0]];
        let mut pages = Vec::new();
        // Expected occurrences per page: (kind, origin in 1/100 pt, colour).
        let mut expected = Vec::new();
        for page in 0..2 {
            let mut s = Scene::new(600.0, 800.0);
            let mut exp = Vec::new();
            for line in 0..30 {
                let rgb = colors[line % 2];
                let y = 20.0 + 25.0 * line as f64 + 0.37 * page as f64;
                let mut run = BezPath::new();
                for k in 0..60 {
                    let x = 12.0 + 9.13 * k as f64;
                    let o = (k * 7 + line) % 3 != 0;
                    let g = glyph(o, x, y);
                    // Origins of the parts: the first point of each part.
                    let starts: Vec<Point> = g
                        .elements()
                        .iter()
                        .filter_map(|e| match e {
                            PathEl::MoveTo(p) => Some(*p),
                            _ => None,
                        })
                        .collect();
                    let at =
                        |p: Point| ((p.x * 100.0).round() as i64, (p.y * 100.0).round() as i64);
                    if o {
                        exp.push((0, at(starts[0]), rgb));
                    } else {
                        exp.push((1, at(starts[0]), rgb));
                        exp.push((2, at(starts[1]), rgb));
                    }
                    run.extend(g);
                }
                let [r, g, b] = rgb;
                s.push(FillPath::new(run, Color::from_rgb8(r, g, b)));
            }
            pages.push(s);
            expected.push(exp);
        }
        let doc = PdfDocument::default();
        let small = document(&pages, &doc, true).unwrap();
        let large = document(&pages, &doc, false).unwrap();
        assert!(
            small.len() * 5 <= large.len(),
            "{} vs {} bytes",
            small.len(),
            large.len()
        );
        assert_eq!(
            small,
            document(&pages, &doc, true).unwrap(),
            "deterministic"
        );

        let parsed = lopdf::Document::load_mem(&small).expect("PDF parses");
        let forms = parsed
            .objects
            .values()
            .filter(|o| {
                o.as_stream().is_ok_and(|s| {
                    s.dict.get(b"Subtype").and_then(|t| t.as_name()).ok() == Some(b"Form")
                })
            })
            .count();
        assert_eq!(forms, 3, "one form per distinct shape");
        // Form name of each kind, fixed on first sight.
        let mut names: [Option<Vec<u8>>; 3] = [None, None, None];
        for (page, (_, id)) in parsed.get_pages().into_iter().enumerate() {
            let content = parsed.get_page_content(id);
            let ops = lopdf::content::Content::decode(&content)
                .unwrap()
                .operations;
            let (mut fill, mut tr) = ([0u8; 3], (0i64, 0i64));
            let mut seen = Vec::new();
            for op in &ops {
                let v: Vec<f64> = op
                    .operands
                    .iter()
                    .filter_map(|o| o.as_float().ok())
                    .map(f64::from)
                    .collect();
                match op.operator.as_str() {
                    "rg" => fill = [0, 1, 2].map(|i| (v[i] * 255.0).round() as u8),
                    "g" => fill = [(v[0] * 255.0).round() as u8; 3],
                    "cm" if v[..4] == [1.0, 0.0, 0.0, 1.0] => tr = (v[4] as i64, v[5] as i64),
                    "Do" => seen.push((op.operands[0].as_name().unwrap().to_vec(), tr, fill)),
                    "f" | "f*" => panic!("a repeated shape was written inline"),
                    _ => {}
                }
            }
            assert_eq!(seen.len(), expected[page].len());
            for ((name, tr, rgb), &(kind, at, want)) in seen.iter().zip(&expected[page]) {
                let known = names[kind].get_or_insert_with(|| name.clone());
                assert_eq!(known, name, "kind {kind} always uses the same form");
                assert_eq!(*tr, at);
                assert_eq!(*rgb, want);
            }
        }
        assert!(names[0] != names[1] && names[1] != names[2] && names[0] != names[2]);
    }

    /// Parts whose boxes touch stay together, and paths used once stay inline.
    #[test]
    fn overlapping_parts_stay_together() {
        let mut s = Scene::new(100.0, 100.0);
        // Two overlapping squares (one part) and a single far square.
        let mut p = Rect::new(10.0, 10.0, 20.0, 20.0).to_path(0.1);
        p.extend(Rect::new(15.0, 15.0, 25.0, 25.0).to_path(0.1));
        p.extend(Rect::new(60.0, 60.0, 61.0, 70.0).to_path(0.1));
        let parts = parts(&p).unwrap();
        assert_eq!(parts.len(), 2);
        assert_eq!(parts[0].elements().len(), 10);
        s.push(FillPath::new(p, Color::BLACK));
        let pdf = render_pdf_pages(&[s]).unwrap();
        assert_eq!(count(&pdf, b"/Subtype /Form"), 0);
        lopdf::Document::load_mem(&pdf).expect("PDF parses");
    }

    #[test]
    fn single_page_document_matches_page_count() {
        let pdf = render_pdf_pages(&[demo_scene()]).unwrap();
        assert_eq!(count(&pdf, b"/Count 1 >>"), 1);
        assert!(render_pdf_pages(&[]).is_err());
        assert!(render_pdf_pages(&[Scene::new(0.0, 10.0)]).is_err());
        // Same scene, same output.
        assert_eq!(pdf, render_pdf_pages(&[demo_scene()]).unwrap());
    }
}
