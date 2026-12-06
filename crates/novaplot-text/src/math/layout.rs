//! Simplified TeX box layout for formulas (TeXbook appendix G, rules 11–18, without the math
//! extension font): glyph metrics come from the bundled DejaVu Sans, fraction bars, radicals,
//! accents bars and tall brackets are drawn as filled paths.

use kurbo::{Affine, BezPath, Point};
use skrifa::instance::{LocationRef, Size};
use skrifa::metrics::GlyphMetrics;
use skrifa::outline::{DrawSettings, OutlinePen};
use skrifa::{FontRef, GlyphId, MetadataProvider};

use super::{Accent, AtomClass, FracStyle, MathFont, MathNode};

/// Slant of synthetic italic (same angle as parley's synthetic oblique).
const SLANT: f64 = 0.249_328; // tan(14°)

/// Script size factors for display, text, script and scriptscript style.
const STYLE_SCALE: [f64; 4] = [1.0, 1.0, 0.7, 0.5];

/// Glyph data of the bundled fonts plus font-wide math parameters (in em).
pub(crate) struct MathFonts {
    regular: FontRef<'static>,
    bold: FontRef<'static>,
    regular_metrics: GlyphMetrics<'static>,
    bold_metrics: GlyphMetrics<'static>,
    /// x-height.
    x_height: f64,
    /// Height of the math axis (centre of `−`), where fractions and operators are centred.
    axis: f64,
    /// Default rule thickness (fraction bars, radicals).
    rule: f64,
}

impl MathFonts {
    /// Loads the bundled fonts.
    pub(crate) fn new() -> Self {
        let regular = FontRef::new(dejavu::sans::regular()).expect("bundled font");
        let bold = FontRef::new(dejavu::sans::bold()).expect("bundled font");
        let loc = LocationRef::default();
        let regular_metrics = regular.glyph_metrics(Size::new(1.0), loc);
        let bold_metrics = bold.glyph_metrics(Size::new(1.0), loc);
        let m = regular.metrics(Size::new(1.0), loc);
        let mut fonts = Self {
            regular,
            bold,
            regular_metrics,
            bold_metrics,
            x_height: m.x_height.map_or(0.55, f64::from),
            axis: 0.3,
            rule: m.underline.map_or(0.045, |u| f64::from(u.thickness)),
        };
        if let Some((_, _, Some(b))) = fonts.glyph('−', false) {
            fonts.axis = (b.1 + b.3) / 2.0;
        }
        fonts
    }

    /// Glyph id, advance and ink bounds `(x0, y0, x1, y1)` (y up) in em of `ch`.
    #[allow(clippy::type_complexity)]
    fn glyph(&self, ch: char, bold: bool) -> Option<(GlyphId, f64, Option<(f64, f64, f64, f64)>)> {
        let font = if bold { &self.bold } else { &self.regular };
        let gid = font.charmap().map(ch)?;
        Some(self.glyph_metrics(gid, bold))
    }

    /// Advance and ink bounds of glyph `gid`, as in [`MathFonts::glyph`].
    #[allow(clippy::type_complexity)]
    fn glyph_metrics(
        &self,
        gid: GlyphId,
        bold: bool,
    ) -> (GlyphId, f64, Option<(f64, f64, f64, f64)>) {
        let metrics = if bold {
            &self.bold_metrics
        } else {
            &self.regular_metrics
        };
        let advance = f64::from(metrics.advance_width(gid).unwrap_or(0.0));
        let bounds = metrics.bounds(gid).map(|b| {
            (
                f64::from(b.x_min),
                f64::from(b.y_min),
                f64::from(b.x_max),
                f64::from(b.y_max),
            )
        });
        (gid, advance, bounds)
    }

    /// Whether the bundled font has a glyph for `ch`.
    #[cfg(test)]
    pub(crate) fn has_glyph(&self, ch: char) -> bool {
        self.glyph(ch, false).is_some()
    }
}

/// A drawable piece of a formula, in box coordinates (origin at the left end of the baseline,
/// y up).
#[derive(Clone, Debug)]
enum Item {
    /// A glyph with its origin at `(x, y)`, scaled by `sx`/`sy` and slanted by `skew`.
    Glyph {
        gid: GlyphId,
        bold: bool,
        size: f64,
        x: f64,
        y: f64,
        sx: f64,
        sy: f64,
        skew: f64,
    },
    /// A filled axis-aligned rectangle.
    Rect { x0: f64, y0: f64, x1: f64, y1: f64 },
    /// A filled quadrilateral.
    Quad([Point; 4]),
}

/// A laid-out formula or part of one: TeX box dimensions plus drawing items.
#[derive(Clone, Debug, Default)]
pub(crate) struct MathBox {
    /// Advance width.
    pub(crate) width: f64,
    /// Extent above the baseline.
    pub(crate) height: f64,
    /// Extent below the baseline.
    pub(crate) depth: f64,
    /// Italic correction (overhang of a slanted glyph past its advance).
    italic: f64,
    /// Horizontal offset of the top centre from the box centre (slanted glyphs), for accents.
    skew: f64,
    items: Vec<Item>,
}

impl MathBox {
    fn kern(width: f64) -> Self {
        Self {
            width,
            ..Self::default()
        }
    }

    /// Adds `other` with its baseline origin at `(x, y)` (y up), growing height and depth.
    fn add(&mut self, other: MathBox, x: f64, y: f64) {
        self.height = self.height.max(other.height + y);
        self.depth = self.depth.max(other.depth - y);
        self.items
            .extend(other.items.into_iter().map(|item| match item {
                Item::Glyph {
                    gid,
                    bold,
                    size,
                    x: gx,
                    y: gy,
                    sx,
                    sy,
                    skew,
                } => Item::Glyph {
                    gid,
                    bold,
                    size,
                    x: gx + x,
                    y: gy + y,
                    sx,
                    sy,
                    skew,
                },
                Item::Rect { x0, y0, x1, y1 } => Item::Rect {
                    x0: x0 + x,
                    y0: y0 + y,
                    x1: x1 + x,
                    y1: y1 + y,
                },
                Item::Quad(q) => Item::Quad(q.map(|p| Point::new(p.x + x, p.y + y))),
            }));
    }

    fn rect(&mut self, x0: f64, y0: f64, x1: f64, y1: f64) {
        self.height = self.height.max(y1);
        self.depth = self.depth.max(-y0);
        self.items.push(Item::Rect { x0, y0, x1, y1 });
    }

    /// A straight stroke of width `w` from `a` to `b`, with square-cut ends.
    fn stroke(&mut self, a: Point, b: Point, w: f64) {
        let d = b - a;
        // Zero length (font size 0): nothing to draw, and no direction to offset by.
        if d.hypot() == 0.0 {
            return;
        }
        let n = kurbo::Vec2::new(-d.y, d.x) * (w / 2.0 / d.hypot());
        let q = [a + n, b + n, b - n, a - n];
        for p in q {
            self.height = self.height.max(p.y);
            self.depth = self.depth.max(-p.y);
        }
        self.items.push(Item::Quad(q));
    }

    /// Appends the outlines to `path` with the box's baseline origin at `origin` (y down).
    pub(crate) fn render(&self, fonts: &MathFonts, origin: Point, path: &mut BezPath) {
        let flip = |x: f64, y: f64| Point::new(origin.x + x, origin.y - y);
        for item in &self.items {
            match *item {
                Item::Glyph {
                    gid,
                    bold,
                    size,
                    x,
                    y,
                    sx,
                    sy,
                    skew,
                } => {
                    let font = if bold { &fonts.bold } else { &fonts.regular };
                    let Some(outline) = font.outline_glyphs().get(gid) else {
                        continue;
                    };
                    let o = flip(x, y);
                    let mut pen = AffinePen {
                        path,
                        affine: Affine::new([sx, 0.0, sx * skew, -sy, o.x, o.y]),
                    };
                    let settings =
                        DrawSettings::unhinted(Size::new(size as f32), LocationRef::default());
                    // A glyph that fails to draw is left out rather than failing the label.
                    let _ = outline.draw(settings, &mut pen);
                }
                // Clockwise in y-up coordinates, like TrueType outer contours, so overlapping
                // shapes add up under the non-zero rule.
                Item::Rect { x0, y0, x1, y1 } => {
                    path.move_to(flip(x0, y0));
                    path.line_to(flip(x0, y1));
                    path.line_to(flip(x1, y1));
                    path.line_to(flip(x1, y0));
                    path.close_path();
                }
                Item::Quad(mut q) => {
                    let area: f64 = (0..4)
                        .map(|i| q[i].to_vec2().cross(q[(i + 1) % 4].to_vec2()))
                        .sum();
                    if area > 0.0 {
                        q.reverse();
                    }
                    path.move_to(flip(q[0].x, q[0].y));
                    for p in &q[1..] {
                        path.line_to(flip(p.x, p.y));
                    }
                    path.close_path();
                }
            }
        }
    }
}

/// Maps glyph outline coordinates through an affine transform.
struct AffinePen<'a> {
    path: &'a mut BezPath,
    affine: Affine,
}

impl AffinePen<'_> {
    fn pt(&self, x: f32, y: f32) -> Point {
        self.affine * Point::new(f64::from(x), f64::from(y))
    }
}

impl OutlinePen for AffinePen<'_> {
    fn move_to(&mut self, x: f32, y: f32) {
        let p = self.pt(x, y);
        self.path.move_to(p);
    }

    fn line_to(&mut self, x: f32, y: f32) {
        let p = self.pt(x, y);
        self.path.line_to(p);
    }

    fn quad_to(&mut self, cx0: f32, cy0: f32, x: f32, y: f32) {
        let (c, p) = (self.pt(cx0, cy0), self.pt(x, y));
        self.path.quad_to(c, p);
    }

    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        let (c0, c1, p) = (self.pt(cx0, cy0), self.pt(cx1, cy1), self.pt(x, y));
        self.path.curve_to(c0, c1, p);
    }

    fn close(&mut self) {
        self.path.close_path();
    }
}

/// TeX math style: 0 display, 1 text, 2 script, 3 scriptscript; cramped styles lower
/// superscripts.
#[derive(Clone, Copy, Debug)]
struct Style {
    level: usize,
    cramped: bool,
}

impl Style {
    fn sup(self) -> Self {
        Self {
            level: if self.level < 2 { 2 } else { 3 },
            ..self
        }
    }

    fn sub(self) -> Self {
        Self {
            cramped: true,
            ..self.sup()
        }
    }

    fn num(self) -> Self {
        Self {
            level: (self.level + 1).min(3),
            ..self
        }
    }

    fn den(self) -> Self {
        Self {
            cramped: true,
            ..self.num()
        }
    }

    fn cramp(self) -> Self {
        Self {
            cramped: true,
            ..self
        }
    }

    fn is_script(self) -> bool {
        self.level >= 2
    }
}

/// Inter-atom spacing in mu, rows: left class, columns: right class (Ord Op Bin Rel Open Close
/// Punct Inner). Negative entries apply only in display and text style.
const SPACING: [[i8; 8]; 8] = [
    [0, 3, -4, -5, 0, 0, 0, -3],
    [3, 3, 0, -5, 0, 0, 0, -3],
    [-4, -4, 0, 0, -4, 0, 0, -4],
    [-5, -5, 0, 0, -5, 0, 0, -5],
    [0, 0, 0, 0, 0, 0, 0, 0],
    [0, 3, -4, -5, 0, 0, 0, -3],
    [-3, -3, 0, -3, -3, -3, -3, -3],
    [-3, 3, -4, -5, -3, 0, -3, -3],
];

fn class_index(c: AtomClass) -> usize {
    match c {
        AtomClass::Ord => 0,
        AtomClass::Op => 1,
        AtomClass::Bin => 2,
        AtomClass::Rel => 3,
        AtomClass::Open => 4,
        AtomClass::Close => 5,
        AtomClass::Punct => 6,
        AtomClass::Inner => 7,
    }
}

/// Lays out a formula at font size `size` (points) in text style.
pub(crate) fn layout_math(fonts: &MathFonts, nodes: &[MathNode], size: f64, bold: bool) -> MathBox {
    let ctx = Ctx { fonts, size, bold };
    ctx.list(
        nodes,
        Style {
            level: 1,
            cramped: false,
        },
        None,
    )
}

struct Ctx<'f> {
    fonts: &'f MathFonts,
    /// Font size of the text style in points.
    size: f64,
    bold: bool,
}

impl Ctx<'_> {
    /// Em (font size) of `style` in points.
    fn em(&self, style: Style) -> f64 {
        self.size * STYLE_SCALE[style.level]
    }

    /// Lays out a list of nodes with TeX's inter-atom spacing.
    fn list(&self, nodes: &[MathNode], style: Style, font: Option<MathFont>) -> MathBox {
        let mut flat = Vec::new();
        flatten(nodes, font, &mut flat);
        if let [(node, font)] = flat[..] {
            return self.node(node, style, font).1;
        }
        let mut atoms: Vec<(Option<AtomClass>, MathBox)> = flat
            .iter()
            .map(|&(node, font)| self.node(node, style, font))
            .collect();
        // A binary operator without a left operand, or before a relation or closing item, is
        // an ordinary symbol (unary minus).
        let mut prev: Option<usize> = None;
        for i in 0..atoms.len() {
            let Some(class) = atoms[i].0 else { continue };
            let prev_class = prev.and_then(|p| atoms[p].0);
            if class == AtomClass::Bin
                && matches!(
                    prev_class,
                    None | Some(
                        AtomClass::Bin
                            | AtomClass::Op
                            | AtomClass::Rel
                            | AtomClass::Open
                            | AtomClass::Punct
                    )
                )
            {
                atoms[i].0 = Some(AtomClass::Ord);
            }
            if matches!(class, AtomClass::Rel | AtomClass::Close | AtomClass::Punct)
                && prev_class == Some(AtomClass::Bin)
            {
                atoms[prev.expect("has class")].0 = Some(AtomClass::Ord);
            }
            prev = Some(i);
        }
        if let Some(p) = prev
            && atoms[p].0 == Some(AtomClass::Bin)
        {
            atoms[p].0 = Some(AtomClass::Ord);
        }
        let mu = self.em(style) / 18.0;
        let mut out = MathBox::default();
        let mut x = 0.0;
        let mut prev_class = None;
        for (class, b) in atoms {
            if let (Some(left), Some(right)) = (prev_class, class) {
                let s = SPACING[class_index(left)][class_index(right)];
                if s > 0 || (s < 0 && !style.is_script()) {
                    x += f64::from(s.abs()) * mu;
                }
            }
            if class.is_some() {
                prev_class = class;
            }
            let w = b.width;
            out.add(b, x, 0.0);
            x += w;
        }
        out.width = x;
        out
    }

    /// Lays out one node; returns its spacing class (`None` for spaces).
    fn node(
        &self,
        node: &MathNode,
        style: Style,
        font: Option<MathFont>,
    ) -> (Option<AtomClass>, MathBox) {
        let em = self.em(style);
        match node {
            MathNode::Char { ch, class } => {
                let mut b = self.char_box(*ch, style, font);
                b.width += b.italic;
                b.italic = 0.0;
                (Some(*class), b)
            }
            MathNode::Text(text) => (Some(AtomClass::Ord), self.text_box(text, style, font)),
            MathNode::Group(body) => (Some(AtomClass::Ord), self.list(body, style, font)),
            MathNode::Font { font, body } => {
                (Some(AtomClass::Ord), self.list(body, style, Some(*font)))
            }
            MathNode::Scripts { base, sub, sup } => {
                self.scripts(base, sub.as_deref(), sup.as_deref(), style, font)
            }
            MathNode::Frac { num, den, style: f } => {
                (Some(AtomClass::Inner), self.frac(num, den, *f, style, font))
            }
            MathNode::Sqrt { index, body } => (
                Some(AtomClass::Ord),
                self.sqrt(index.as_deref(), body, style, font),
            ),
            MathNode::BigOp { symbol, .. } => {
                let mut b = self.big_op(*symbol, style);
                b.width += b.italic;
                b.italic = 0.0;
                (Some(AtomClass::Op), b)
            }
            MathNode::Operator { name, .. } => (
                Some(AtomClass::Op),
                self.text_box(name, style, font.filter(|f| *f == MathFont::Bold)),
            ),
            MathNode::Delimited { left, right, body } => (
                Some(AtomClass::Inner),
                self.delimited(*left, *right, body, style, font),
            ),
            MathNode::Accent { accent, body } => (
                Some(AtomClass::Ord),
                self.accent(*accent, body, style, font),
            ),
            MathNode::Space(mu) => (None, MathBox::kern(f64::from(*mu) * em / 18.0)),
        }
    }

    /// One glyph; italic for variables unless a font says otherwise.
    fn char_box(&self, ch: char, style: Style, font: Option<MathFont>) -> MathBox {
        let italic = match font {
            None => is_variable(ch),
            Some(MathFont::Italic) => true,
            Some(MathFont::Roman | MathFont::Bold) => false,
        };
        let bold = self.bold || font == Some(MathFont::Bold);
        self.glyph_box(ch, bold, if italic { SLANT } else { 0.0 }, self.em(style))
    }

    fn glyph_box(&self, ch: char, bold: bool, skew: f64, size: f64) -> MathBox {
        // A character missing from the font shows the replacement box, measured as drawn.
        let (gid, advance, bounds) = self
            .fonts
            .glyph(ch, bold)
            .unwrap_or_else(|| self.fonts.glyph_metrics(GlyphId::NOTDEF, bold));
        let (_, y0, x1, y1) = bounds.unwrap_or_default();
        MathBox {
            width: advance * size,
            height: y1.max(0.0) * size,
            depth: (-y0).max(0.0) * size,
            italic: ((x1 + skew * y1.max(0.0)) - advance).max(0.0) * size,
            skew: skew * y1.max(0.0) * size / 2.0,
            items: vec![Item::Glyph {
                gid,
                bold,
                size,
                x: 0.0,
                y: 0.0,
                sx: 1.0,
                sy: 1.0,
                skew,
            }],
        }
    }

    /// Upright (or `\mathit`/`\mathbf`) text, glyph by glyph.
    fn text_box(&self, text: &str, style: Style, font: Option<MathFont>) -> MathBox {
        let mut out = MathBox::default();
        let bold = self.bold || font == Some(MathFont::Bold);
        let skew = if font == Some(MathFont::Italic) {
            SLANT
        } else {
            0.0
        };
        for ch in text.chars() {
            let b = self.glyph_box(ch, bold, skew, self.em(style));
            let (w, ic) = (b.width, b.italic);
            out.add(b, out.width, 0.0);
            out.width += w;
            out.italic = ic;
        }
        out
    }

    /// Rule 18: attaches scripts to a base; rule 13a: limits above and below an operator.
    fn scripts(
        &self,
        base: &MathNode,
        sub: Option<&[MathNode]>,
        sup: Option<&[MathNode]>,
        style: Style,
        font: Option<MathFont>,
    ) -> (Option<AtomClass>, MathBox) {
        let limits = match base {
            MathNode::BigOp { limits, .. } | MathNode::Operator { limits, .. } => {
                *limits && !style.is_script()
            }
            _ => false,
        };
        let (class, nucleus, is_char) = match base {
            MathNode::Char { ch, class } => (Some(*class), self.char_box(*ch, style, font), true),
            MathNode::BigOp { symbol, .. } => {
                (Some(AtomClass::Op), self.big_op(*symbol, style), false)
            }
            _ => {
                let (class, b) = self.node(base, style, font);
                (class, b, false)
            }
        };
        let sup = sup.map(|s| self.list(s, style.sup(), font));
        let sub = sub.map(|s| self.list(s, style.sub(), font));
        if limits {
            return (class, self.limits(nucleus, sub, sup, style));
        }
        let fonts = self.fonts;
        let em = self.em(style);
        let xh = fonts.x_height * em;
        let theta = fonts.rule * em;
        let (sup_em, sub_em) = (self.em(style.sup()), self.em(style.sub()));
        let mut u = if is_char {
            0.0
        } else {
            nucleus.height - 0.386 * sup_em
        };
        let mut v = if is_char {
            0.0
        } else {
            nucleus.depth + 0.05 * sub_em
        };
        let (w, ic) = (nucleus.width, nucleus.italic);
        let mut out = MathBox::default();
        out.add(nucleus, 0.0, 0.0);
        out.width = w;
        let script_space = 0.05 * self.size;
        match (sub, sup) {
            (None, None) => out.width += ic,
            (Some(sub), None) => {
                v = v.max(0.3 * xh).max(sub.height - 0.8 * xh);
                out.width = w + sub.width + script_space;
                out.add(sub, w, -v);
            }
            (sub, Some(sup)) => {
                let sup1 = if style.cramped { 0.6 } else { 0.75 };
                u = u.max(sup1 * xh).max(sup.depth + xh / 4.0);
                let mut right = w + ic + sup.width;
                if let Some(sub) = sub {
                    v = v.max(0.45 * xh);
                    let gap = (u - sup.depth) - (sub.height - v);
                    if gap < 4.0 * theta {
                        v += 4.0 * theta - gap;
                        let psi = 0.8 * xh - (u - sup.depth);
                        if psi > 0.0 {
                            u += psi;
                            v -= psi;
                        }
                    }
                    right = right.max(w + sub.width);
                    out.add(sub, w, -v);
                }
                out.add(sup, w + ic, u);
                out.width = right + script_space;
            }
        }
        (class, out)
    }

    /// Limits centred above and below an operator.
    fn limits(
        &self,
        op: MathBox,
        sub: Option<MathBox>,
        sup: Option<MathBox>,
        style: Style,
    ) -> MathBox {
        let em = self.em(style);
        let width = [Some(&op), sub.as_ref(), sup.as_ref()]
            .into_iter()
            .flatten()
            .map(|b| b.width)
            .fold(0.0, f64::max);
        let mut out = MathBox::default();
        let (op_h, op_d, op_w) = (op.height, op.depth, op.width);
        out.add(op, (width - op_w) / 2.0, 0.0);
        if let Some(sup) = sup {
            let y = op_h + (0.111 * em).max(0.2 * em - sup.depth) + sup.depth;
            let x = (width - sup.width) / 2.0;
            let top = y + sup.height + 0.1 * em;
            out.add(sup, x, y);
            out.height = out.height.max(top);
        }
        if let Some(sub) = sub {
            let y = -(op_d + (0.167 * em).max(0.6 * em - sub.height) + sub.height);
            let x = (width - sub.width) / 2.0;
            let bottom = -y + sub.depth + 0.1 * em;
            out.add(sub, x, y);
            out.depth = out.depth.max(bottom);
        }
        out.width = width;
        out
    }

    /// A big operator glyph, enlarged and centred on the axis.
    fn big_op(&self, symbol: char, style: Style) -> MathBox {
        let em = self.em(style);
        let integral = matches!(symbol, '∫' | '∬' | '∭' | '∮');
        let target = match (integral, style.is_script()) {
            (false, false) => 1.25,
            (false, true) => 0.95,
            (true, false) => 1.45,
            (true, true) => 1.1,
        };
        let bold = self.bold;
        let Some((_, advance, Some((_, y0, _, y1)))) = self.fonts.glyph(symbol, bold) else {
            return self.glyph_box(symbol, bold, 0.0, em);
        };
        let scale = target / (y1 - y0);
        let b = self.glyph_box(symbol, bold, 0.0, em * scale);
        let shift = self.fonts.axis * em - (y0 + y1) / 2.0 * scale * em;
        let mut out = MathBox::default();
        out.add(b, 0.0, shift);
        let width = advance * scale * em;
        if integral {
            // The slanted integral: the lower limit tucks under the tail, the upper one
            // clears the top (TeX's italic correction).
            out.width = 0.8 * width;
            out.italic = 0.35 * width;
        } else {
            out.width = width;
        }
        out
    }

    /// Rule 15: a fraction with its bar on the axis.
    fn frac(
        &self,
        num: &[MathNode],
        den: &[MathNode],
        kind: FracStyle,
        style: Style,
        font: Option<MathFont>,
    ) -> MathBox {
        let style = match kind {
            FracStyle::Auto => style,
            FracStyle::Display => Style { level: 0, ..style },
            FracStyle::Text => Style { level: 1, ..style },
        };
        let n = self.list(num, style.num(), font);
        let d = self.list(den, style.den(), font);
        let em = self.em(style);
        let theta = self.fonts.rule * em;
        let axis = self.fonts.axis * em;
        let (mut u, mut v, phi) = if style.level == 0 {
            (0.677 * em, 0.686 * em, 3.0 * theta)
        } else {
            (0.394 * em, 0.345 * em, 1.5 * theta)
        };
        let clear_num = (u - n.depth) - (axis + theta / 2.0);
        if clear_num < phi {
            u += phi - clear_num;
        }
        let clear_den = (axis - theta / 2.0) - (d.height - v);
        if clear_den < phi {
            v += phi - clear_den;
        }
        let pad = 0.12 * em;
        let w = n.width.max(d.width);
        let mut out = MathBox::default();
        let (nw, dw) = (n.width, d.width);
        out.add(n, pad + (w - nw) / 2.0, u);
        out.add(d, pad + (w - dw) / 2.0, -v);
        out.rect(pad, axis - theta / 2.0, pad + w, axis + theta / 2.0);
        out.width = w + 2.0 * pad;
        out
    }

    /// Rule 11: a radical sign drawn as strokes, with the bar over the radicand.
    fn sqrt(
        &self,
        index: Option<&[MathNode]>,
        body: &[MathNode],
        style: Style,
        font: Option<MathFont>,
    ) -> MathBox {
        let b = self.list(body, style.cramp(), font);
        let em = self.em(style);
        let theta = self.fonts.rule * em;
        let xh = self.fonts.x_height * em;
        let clearance = theta + if style.level == 0 { xh / 4.0 } else { 0.1 * em };
        let top = b.height.max(xh) + clearance + theta;
        let bottom = -(b.depth + 0.08 * em);
        let h = top - bottom;
        // The hook keeps its size; the long stroke grows with the radicand.
        let hook = (0.45 * h).min(0.5 * em);
        let a = Point::new(0.0, bottom + hook - 0.07 * em);
        let bp = Point::new(0.1 * em, bottom + hook);
        let c = Point::new(bp.x + 0.42 * hook, bottom);
        let sign_w = c.x + (0.3 * h).max(0.25 * em);
        let d = Point::new(sign_w, top - theta / 2.0);

        let mut out = MathBox::default();
        let mut x = 0.0;
        if let Some(index) = index {
            let i = self.list(
                index,
                Style {
                    level: 3,
                    cramped: true,
                },
                font,
            );
            let ix = 5.0 / 18.0 * em;
            let iy = bottom + 0.6 * h + i.depth;
            x = (ix + i.width - 10.0 / 18.0 * em).max(0.0);
            out.add(i, ix, iy);
        }
        let shift = |p: Point| Point::new(p.x + x, p.y);
        out.stroke(shift(a), shift(bp), theta);
        out.stroke(shift(bp), shift(c), 2.2 * theta);
        out.stroke(shift(c), shift(d), theta);
        let body_x = x + sign_w + 0.04 * em;
        let end = body_x + b.width + 0.04 * em;
        out.rect(x + sign_w - theta * 0.3, top - theta, end, top);
        out.add(b, body_x, 0.0);
        out.height = out.height.max(top + theta);
        out.width = end + 0.04 * em;
        out
    }

    /// `\left … \right`: delimiters at least as tall as the contents, centred on the axis.
    fn delimited(
        &self,
        left: Option<char>,
        right: Option<char>,
        body: &[MathNode],
        style: Style,
        font: Option<MathFont>,
    ) -> MathBox {
        let b = self.list(body, style, font);
        let em = self.em(style);
        let axis = self.fonts.axis * em;
        let delta = (b.height - axis).max(b.depth + axis);
        let target = (2.0 * delta * 0.901).max(2.0 * delta - 0.5 * em);
        let mut out = MathBox::default();
        let l = self.delimiter(left, target, style);
        let lw = l.width;
        out.add(l, 0.0, 0.0);
        let bw = b.width;
        out.add(b, lw, 0.0);
        let r = self.delimiter(right, target, style);
        let rw = r.width;
        out.add(r, lw + bw, 0.0);
        out.width = lw + bw + rw;
        out
    }

    /// One delimiter with total height of at least `target`.
    fn delimiter(&self, ch: Option<char>, target: f64, style: Style) -> MathBox {
        let em = self.em(style);
        let Some(ch) = ch else {
            return MathBox::kern(0.12 * em);
        };
        let normal = self.glyph_box(ch, self.bold, 0.0, em);
        let natural = normal.height + normal.depth;
        if target <= natural {
            return normal;
        }
        let axis = self.fonts.axis * em;
        let (y0, y1) = (axis - target / 2.0, axis + target / 2.0);
        let stem = self
            .fonts
            .glyph('|', self.bold)
            .and_then(|g| g.2)
            .map_or(0.08, |(x0, _, x1, _)| x1 - x0)
            * em;
        let mut out = MathBox::kern(normal.width);
        let mid = normal.width / 2.0;
        match ch {
            '|' => out.rect(mid - stem / 2.0, y0, mid + stem / 2.0, y1),
            '‖' => {
                let gap = 0.12 * em;
                out.rect(mid - gap - stem / 2.0, y0, mid - gap + stem / 2.0, y1);
                out.rect(mid + gap - stem / 2.0, y0, mid + gap + stem / 2.0, y1);
            }
            '[' | ']' | '⌊' | '⌋' | '⌈' | '⌉' => {
                let (_, _, ink) = self.fonts.glyph(ch, self.bold).unwrap_or_default();
                let (gx0, _, gx1, _) = ink.unwrap_or((0.1, 0.0, 0.4, 0.0));
                let (gx0, gx1) = (gx0 * em, gx1 * em);
                let opening = matches!(ch, '[' | '⌊' | '⌈');
                let (sx0, sx1) = if opening {
                    (gx0, gx0 + stem)
                } else {
                    (gx1 - stem, gx1)
                };
                out.rect(sx0, y0, sx1, y1);
                let arm = 0.85 * stem;
                if ch != '⌊' && ch != '⌋' {
                    out.rect(gx0, y1 - arm, gx1, y1);
                }
                if ch != '⌈' && ch != '⌉' {
                    out.rect(gx0, y0, gx1, y0 + arm);
                }
            }
            _ => {
                // Parentheses, braces, angle brackets: the glyph stretched vertically.
                let sy = target / natural;
                let sx = (1.0 + (sy - 1.0) * 0.15).min(1.5);
                let mut g = normal.clone();
                for item in &mut g.items {
                    if let Item::Glyph {
                        sx: gsx, sy: gsy, ..
                    } = item
                    {
                        *gsx = sx;
                        *gsy = sy;
                    }
                }
                let centre = (normal.height - normal.depth) / 2.0 * sy;
                g.height *= sy;
                g.depth *= sy;
                out.add(g, 0.0, axis - centre);
                out.width = normal.width * sx;
            }
        }
        out
    }

    /// An accent centred over its contents.
    fn accent(
        &self,
        accent: Accent,
        body: &[MathNode],
        style: Style,
        font: Option<MathFont>,
    ) -> MathBox {
        let b = self.list(body, style.cramp(), font);
        let em = self.em(style);
        let theta = self.fonts.rule * em;
        let xh = self.fonts.x_height * em;
        let centre = b.width / 2.0 + b.skew;
        let base = b.height.max(xh) + 0.08 * em;
        let mut out = MathBox {
            italic: b.italic,
            ..MathBox::default()
        };
        let (bw, bh) = (b.width, b.height);
        out.add(b, 0.0, 0.0);
        out.width = bw;
        match accent {
            Accent::Overline => {
                let y = bh + 3.0 * theta;
                out.rect(0.0, y, bw, y + theta);
                out.height = out.height.max(y + 2.0 * theta);
            }
            Accent::Bar => {
                let half = (bw - 0.12 * em).max(0.3 * em) / 2.0;
                out.rect(centre - half, base, centre + half, base + theta);
            }
            Accent::Vec => {
                let half = 0.25 * em;
                let y = base + 0.09 * em;
                let tip = Point::new(centre + half, y);
                out.rect(
                    centre - half,
                    y - theta / 2.0,
                    tip.x - theta,
                    y + theta / 2.0,
                );
                let back = Point::new(tip.x - 0.13 * em, 0.0);
                out.stroke(Point::new(back.x, y + 0.09 * em), tip, theta);
                out.stroke(Point::new(back.x, y - 0.09 * em), tip, theta);
            }
            Accent::Hat | Accent::Tilde | Accent::Dot | Accent::Ddot => {
                let ch = match accent {
                    Accent::Hat => 'ˆ',
                    Accent::Tilde => '˜',
                    Accent::Dot => '˙',
                    _ => '¨',
                };
                if let Some((_, _, Some((x0, y0, x1, _)))) = self.fonts.glyph(ch, self.bold) {
                    let g = self.glyph_box(ch, self.bold, 0.0, em);
                    let x = centre - (x0 + x1) / 2.0 * em;
                    out.add(g, x, base - y0 * em);
                }
            }
        }
        out
    }
}

/// Expands font switches so their contents take part in the surrounding spacing.
fn flatten<'a>(
    nodes: &'a [MathNode],
    font: Option<MathFont>,
    out: &mut Vec<(&'a MathNode, Option<MathFont>)>,
) {
    for node in nodes {
        match node {
            MathNode::Font { font, body } => flatten(body, Some(*font), out),
            _ => out.push((node, font)),
        }
    }
}

/// Letters set in italic by default: Latin and lower-case Greek.
fn is_variable(ch: char) -> bool {
    ch.is_ascii_alphabetic()
        || ('α'..='ω').contains(&ch)
        || matches!(ch, 'ϵ' | 'ϑ' | 'ϕ' | 'ϖ' | 'ϱ' | 'ς')
        || (ch.is_alphabetic() && !ch.is_ascii() && ch.is_lowercase() && (ch as u32) < 0x370)
}
