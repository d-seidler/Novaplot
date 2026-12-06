//! Shaping with parley, outlines with skrifa.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use kurbo::{BezPath, Point};
use parley::fontique::{Blob, Collection, CollectionOptions, SourceCache};
use parley::{
    Alignment, AlignmentOptions, FontContext, FontData, FontFamily, FontStyle, FontWeight,
    InlineBox, InlineBoxKind, LayoutContext, PositionedLayoutItem, StyleProperty, VerticalAlign,
};
use skrifa::instance::{LocationRef, Size};
use skrifa::outline::{DrawSettings, OutlinePen};
use skrifa::{FontRef, GlyphId, MetadataProvider};

use crate::markup::{self, GroupKind, MarkupError, Node};
use crate::math::{self, MathBox, MathFonts, MathNode};
use crate::{
    GlyphRun, HAlign, LineMetrics, SCRIPT_SCALE, SUBSCRIPT_DROP, SUPERSCRIPT_RAISE, TextLayout,
    TextMetrics, TextStyle,
};

/// Family name of the bundled font.
const FAMILY: &str = "DejaVu Sans";

/// Lays out `markup` with glyph outlines.
///
/// Invalid markup is not an error here: the label is then shown literally, so the user sees
/// what they typed. Use [`try_layout`] or [`markup::parse`] to report the error.
pub fn layout(markup: &str, style: &TextStyle) -> TextLayout {
    let key = CacheKey::new(markup, style);
    if let Some(hit) = CACHE.with_borrow(|c| c.get(&key).cloned()) {
        return hit;
    }
    let out = try_layout(markup, style).unwrap_or_else(|_| literal(markup, style, true));
    CACHE.with_borrow_mut(|c| {
        // Bounded: start over when full (graphs reuse a small set of labels).
        if c.len() >= CACHE_SIZE {
            c.clear();
        }
        c.insert(key, out.clone());
    });
    out
}

/// Most layouts kept by the per-thread cache of [`layout`].
const CACHE_SIZE: usize = 4096;

/// Text and style of a cached layout (floats by their bits).
#[derive(PartialEq, Eq, Hash)]
struct CacheKey {
    text: String,
    size: u64,
    line_spacing: u64,
    color: [u8; 4],
    bold: bool,
    italic: bool,
    markup: bool,
    align: HAlign,
}

impl CacheKey {
    fn new(text: &str, s: &TextStyle) -> Self {
        // Exhaustive, so a new style field cannot be forgotten in the key.
        let TextStyle {
            size,
            color,
            bold,
            italic,
            align,
            line_spacing,
            markup,
        } = *s;
        Self {
            text: text.to_owned(),
            size: size.to_bits(),
            line_spacing: line_spacing.to_bits(),
            color,
            bold,
            italic,
            markup,
            align,
        }
    }
}

thread_local! {
    /// Layouts are deterministic, so a label laid out again (on every redraw of a graph) is
    /// taken from here instead of being shaped again.
    static CACHE: RefCell<HashMap<CacheKey, TextLayout>> = RefCell::new(HashMap::new());
}

/// Lays out `markup` with glyph outlines, failing on invalid markup. With
/// [`TextStyle::markup`] off the text is laid out literally and never fails.
pub fn try_layout(markup: &str, style: &TextStyle) -> Result<TextLayout, MarkupError> {
    if !style.markup {
        return Ok(literal(markup, style, true));
    }
    Ok(layout_nodes(&markup::parse(markup)?, style))
}

/// Measures `markup` without building outlines. Invalid markup is measured literally, as in
/// [`layout`].
pub fn measure(markup: &str, style: &TextStyle) -> TextMetrics {
    // Metrics do not depend on whether outlines are built.
    let key = CacheKey::new(markup, style);
    if let Some(hit) = CACHE.with_borrow(|c| c.get(&key).map(|l| l.metrics)) {
        return hit;
    }
    try_measure(markup, style).unwrap_or_else(|_| literal(markup, style, false).metrics)
}

/// Measures `markup` without building outlines, failing on invalid markup. With
/// [`TextStyle::markup`] off the text is measured literally and never fails.
pub fn try_measure(markup: &str, style: &TextStyle) -> Result<TextMetrics, MarkupError> {
    if !style.markup {
        return Ok(literal(markup, style, false).metrics);
    }
    Ok(run(&markup::parse(markup)?, style, false).metrics)
}

/// Lays out an already parsed markup tree.
pub fn layout_nodes(nodes: &[Node], style: &TextStyle) -> TextLayout {
    run(nodes, style, true)
}

fn literal(text: &str, style: &TextStyle, outlines: bool) -> TextLayout {
    run(&[Node::Text(text.to_owned())], style, outlines)
}

/// Resolved style of a stretch of text.
#[derive(Clone, Copy, Debug, PartialEq)]
struct SpanStyle {
    size: f64,
    /// Baseline shift upwards, in points.
    shift: f64,
    bold: bool,
    italic: bool,
    color: [u8; 4],
}

#[derive(Debug)]
struct Span {
    range: Range<usize>,
    style: SpanStyle,
}

/// A formula placed in the text at byte `index`.
struct Formula<'a> {
    index: usize,
    style: SpanStyle,
    nodes: &'a [MathNode],
}

/// A laid-out formula within one line (`index` relative to the line).
struct LineFormula {
    index: usize,
    style: SpanStyle,
    math: MathBox,
}

/// Flattens the tree into one string plus contiguous styled spans covering all of it; formulas
/// are collected with their position in the string.
fn flatten<'a>(
    nodes: &'a [Node],
    style: SpanStyle,
    text: &mut String,
    spans: &mut Vec<Span>,
    formulas: &mut Vec<Formula<'a>>,
) {
    for node in nodes {
        match node {
            Node::Math(nodes) => formulas.push(Formula {
                index: text.len(),
                style,
                nodes,
            }),
            Node::Text(s) => {
                let start = text.len();
                // `\r\n`, a lone `\r` and the Unicode line and paragraph separators are line
                // breaks too (parley would otherwise break inside one of our lines).
                text.push_str(
                    &s.replace("\r\n", "\n")
                        .replace(['\r', '\u{2028}', '\u{2029}'], "\n"),
                );
                match spans.last_mut() {
                    Some(last) if last.style == style => last.range.end = text.len(),
                    _ => spans.push(Span {
                        range: start..text.len(),
                        style,
                    }),
                }
            }
            Node::Group { kind, children } => {
                let mut inner = style;
                match kind {
                    GroupKind::Superscript => {
                        inner.shift += SUPERSCRIPT_RAISE * style.size;
                        inner.size *= SCRIPT_SCALE;
                    }
                    GroupKind::Subscript => {
                        inner.shift -= SUBSCRIPT_DROP * style.size;
                        inner.size *= SCRIPT_SCALE;
                    }
                    GroupKind::Bold => inner.bold = true,
                    GroupKind::Italic => inner.italic = true,
                    GroupKind::Color(c) => inner.color = *c,
                }
                flatten(children, inner, text, spans, formulas);
            }
        }
    }
}

/// Font database and layout scratch space; one per thread.
struct Engine {
    fcx: FontContext,
    /// The brush is the index of the [`Span`] a glyph belongs to.
    lcx: LayoutContext<usize>,
    math: MathFonts,
}

impl Engine {
    fn new() -> Self {
        let mut collection = Collection::new(CollectionOptions {
            shared: false,
            system_fonts: false,
        });
        for data in [dejavu::sans::regular(), dejavu::sans::bold()] {
            collection.register_fonts(Blob::new(Arc::new(data)), None);
        }
        Self {
            fcx: FontContext {
                collection,
                source_cache: SourceCache::default(),
            },
            lcx: LayoutContext::new(),
            math: MathFonts::new(),
        }
    }
}

thread_local! {
    static ENGINE: RefCell<Engine> = RefCell::new(Engine::new());
}

/// Ascent and descent (both positive) of a font at `size`.
fn font_extent(font: &FontRef<'_>, size: f64) -> (f64, f64) {
    let m = font.metrics(Size::new(size as f32), LocationRef::default());
    (f64::from(m.ascent), -f64::from(m.descent))
}

fn font_ref(font: &FontData) -> FontRef<'_> {
    FontRef::from_index(font.data.data(), font.index).expect("bundled font parses")
}

/// Formulas of one line with their byte offset relative to the line.
type LineFormulas<'f, 'a> = Vec<(usize, &'f Formula<'a>)>;

/// Splits flattened text at `\n` into lines, each with its own spans (ranges relative to the
/// line) and formulas.
fn split_lines<'f, 'a>(
    text: &str,
    spans: &[Span],
    formulas: &'f [Formula<'a>],
) -> Vec<(String, Vec<Span>, LineFormulas<'f, 'a>)> {
    let mut lines = Vec::new();
    let mut start = 0;
    for part in text.split('\n') {
        let end = start + part.len();
        // A formula right before a line break belongs to the line it ends.
        let line_formulas = formulas
            .iter()
            .filter(|f| (start..=end).contains(&f.index))
            .map(|f| (f.index - start, f))
            .collect();
        let line_spans = spans
            .iter()
            .filter_map(|span| {
                let (a, b) = (span.range.start.max(start), span.range.end.min(end));
                (a < b).then(|| Span {
                    range: a - start..b - start,
                    style: span.style,
                })
            })
            .collect();
        lines.push((part.to_owned(), line_spans, line_formulas));
        start = end + 1;
    }
    lines
}

/// One shaped line before it is positioned.
struct Line {
    layout: parley::Layout<usize>,
    spans: Vec<Span>,
    formulas: Vec<LineFormula>,
    width: f64,
    ascent: f64,
    descent: f64,
}

/// Largest font size laid out, in points; larger sizes are clamped (an infinite size would
/// never finish shaping).
const MAX_SIZE: f64 = 10_000.0;

/// `style` with a usable size and line spacing: non-finite or negative values become 0, huge
/// sizes are clamped to [`MAX_SIZE`].
fn sanitize(style: &TextStyle) -> TextStyle {
    let finite = |v: f64| if v.is_finite() { v.max(0.0) } else { 0.0 };
    TextStyle {
        size: finite(style.size).min(MAX_SIZE),
        line_spacing: finite(style.line_spacing),
        ..*style
    }
}

fn run(nodes: &[Node], style: &TextStyle, outlines: bool) -> TextLayout {
    let style = &sanitize(style);
    let base = SpanStyle {
        size: style.size,
        shift: 0.0,
        bold: style.bold,
        italic: style.italic,
        color: style.color,
    };
    let mut text = String::new();
    let mut spans = Vec::new();
    let mut formulas = Vec::new();
    flatten(nodes, base, &mut text, &mut spans, &mut formulas);

    ENGINE.with_borrow_mut(|engine| {
        let lines: Vec<Line> = split_lines(&text, &spans, &formulas)
            .into_iter()
            .map(|(text, spans, formulas)| shape_line(engine, &text, spans, formulas, style))
            .collect();

        let first = &lines[0];
        let last = &lines[lines.len() - 1];
        let width = lines.iter().map(|l| l.width).fold(0.0, f64::max);
        let ascent = first.ascent;
        let pitch = style.line_spacing * style.size;
        // Distance from the first baseline to the bottom of the box.
        let descent = (lines.len() - 1) as f64 * pitch + last.descent;
        let align = match style.align {
            HAlign::Left => 0.0,
            HAlign::Center => 0.5,
            HAlign::Right => 1.0,
        };
        let line_metrics: Vec<LineMetrics> = lines
            .iter()
            .enumerate()
            .map(|(i, l)| LineMetrics {
                x: (width - l.width) * align,
                width: l.width,
                baseline: ascent + i as f64 * pitch,
            })
            .collect();
        let metrics = TextMetrics {
            width,
            height: ascent + descent,
            ascent,
            descent,
            baseline: ascent,
            line_count: lines.len(),
        };
        let mut runs: Vec<GlyphRun> = Vec::new();
        if outlines {
            for (line, m) in lines.iter().zip(&line_metrics) {
                draw_line(line, Point::new(m.x, m.baseline), &engine.math, &mut runs);
            }
        }
        TextLayout {
            runs,
            metrics,
            lines: line_metrics,
        }
    })
}

/// Shapes a single line (no `\n` in `text`) and measures its extent. Formulas are laid out
/// separately and take part in shaping as inline boxes.
fn shape_line(
    engine: &mut Engine,
    text: &str,
    spans: Vec<Span>,
    formulas: Vec<(usize, &Formula<'_>)>,
    style: &TextStyle,
) -> Line {
    let Engine { fcx, lcx, math } = engine;
    let formulas: Vec<LineFormula> = formulas
        .into_iter()
        .map(|(index, f)| LineFormula {
            index,
            style: f.style,
            math: math::layout_math(math, f.nodes, f.style.size, f.style.bold),
        })
        .collect();
    let mut builder = lcx.ranged_builder(fcx, text, 1.0, false);
    builder.push_default(StyleProperty::FontFamily(FontFamily::named(FAMILY)));
    builder.push_default(StyleProperty::FontSize(style.size as f32));
    for (i, span) in spans.iter().enumerate() {
        let range = span.range.clone();
        builder.push(
            StyleProperty::FontSize(span.style.size as f32),
            range.clone(),
        );
        if span.style.bold {
            builder.push(StyleProperty::FontWeight(FontWeight::BOLD), range.clone());
        }
        if span.style.italic {
            builder.push(StyleProperty::FontStyle(FontStyle::Italic), range.clone());
        }
        builder.push(StyleProperty::Brush(i), range);
    }
    for (i, f) in formulas.iter().enumerate() {
        builder.push_inline_box(InlineBox {
            id: i as u64,
            kind: InlineBoxKind::InFlow,
            index: f.index,
            width: f.math.width as f32,
            height: (f.math.height + f.math.depth) as f32,
            baseline: Some(f.math.height as f32),
            vertical_align: VerticalAlign::BASELINE,
        });
    }
    let mut layout = builder.build(text);
    layout.break_all_lines(None);
    layout.align(Alignment::Start, AlignmentOptions::default());

    // The box always covers the base font, so labels with and without descenders align.
    let (mut ascent, mut descent) = font_extent(
        &FontRef::new(dejavu::sans::regular()).expect("bundled font"),
        style.size,
    );
    for glyph_run in glyph_runs(&layout) {
        let span = &spans[glyph_run.style().brush].style;
        let (a, d) = font_extent(&font_ref(glyph_run.run().font()), span.size);
        ascent = ascent.max(a + span.shift);
        descent = descent.max(d - span.shift);
    }
    for f in &formulas {
        ascent = ascent.max(f.math.height + f.style.shift);
        descent = descent.max(f.math.depth - f.style.shift);
    }
    // parley reports the width of an empty line's placeholder for empty text.
    let width = if text.is_empty() && formulas.is_empty() {
        0.0
    } else {
        f64::from(layout.full_width())
    };
    Line {
        layout,
        spans,
        formulas,
        width,
        ascent,
        descent,
    }
}

fn glyph_runs(layout: &parley::Layout<usize>) -> impl Iterator<Item = parley::GlyphRun<'_, usize>> {
    layout.lines().flat_map(|line| {
        line.items()
            .filter_map(|item| match item {
                PositionedLayoutItem::GlyphRun(run) => Some(run),
                PositionedLayoutItem::InlineBox(_) => None,
            })
            .collect::<Vec<_>>()
    })
}

/// Appends the outlines of `line` with its baseline starting at `origin`, merging same-colour runs.
fn draw_line(line: &Line, origin: Point, fonts: &MathFonts, runs: &mut Vec<GlyphRun>) {
    let items = line
        .layout
        .lines()
        .flat_map(|l| l.items().collect::<Vec<_>>());
    for item in items {
        let glyph_run = match item {
            PositionedLayoutItem::GlyphRun(run) => run,
            PositionedLayoutItem::InlineBox(b) => {
                let f = &line.formulas[b.id as usize];
                let mut path = BezPath::new();
                let at = Point::new(origin.x + f64::from(b.x), origin.y - f.style.shift);
                f.math.render(fonts, at, &mut path);
                push_run(runs, path, f.style.color);
                continue;
            }
        };
        let span = &line.spans[glyph_run.style().brush].style;
        let run = glyph_run.run();
        let font = font_ref(run.font());
        let outline_glyphs = font.outline_glyphs();
        let size = Size::new(run.font_size());
        let skew = run
            .synthesis()
            .skew()
            .map_or(0.0, |deg| f64::from(deg).to_radians().tan());
        let baseline = origin.y - span.shift;
        let mut path = BezPath::new();
        for glyph in glyph_run.positioned_glyphs() {
            let Some(outline) = outline_glyphs.get(GlyphId::new(glyph.id)) else {
                continue;
            };
            let mut pen = Pen {
                path: &mut path,
                origin: Point::new(
                    origin.x + f64::from(glyph.x),
                    baseline + f64::from(glyph.y - glyph_run.baseline()),
                ),
                skew,
            };
            // A glyph that fails to draw is left out rather than failing the whole label.
            let settings = DrawSettings::unhinted(size, LocationRef::default());
            let _ = outline.draw(settings, &mut pen);
        }
        push_run(runs, path, span.color);
    }
}

/// Appends `path` to the last run if it has the same colour, else starts a new run.
fn push_run(runs: &mut Vec<GlyphRun>, path: BezPath, color: [u8; 4]) {
    if path.elements().is_empty() {
        return;
    }
    match runs.last_mut() {
        Some(last) if last.color == color => last.path.extend(path),
        _ => runs.push(GlyphRun { path, color }),
    }
}

/// Converts y-up font outlines at a glyph origin into y-down layout coordinates.
struct Pen<'a> {
    path: &'a mut BezPath,
    origin: Point,
    /// Synthetic oblique: horizontal offset per unit of height.
    skew: f64,
}

impl Pen<'_> {
    fn pt(&self, x: f32, y: f32) -> Point {
        let (x, y) = (f64::from(x), f64::from(y));
        Point::new(self.origin.x + x + self.skew * y, self.origin.y - y)
    }
}

impl OutlinePen for Pen<'_> {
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
