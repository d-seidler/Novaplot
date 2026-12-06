//! Markdown to multi-page PDF: the document builder for the analysis guide.
//!
//! [`markdown_to_pdf`] turns markdown in the guide's subset (see [`parse::parse_markdown`])
//! into an A4 report: a title page, a table of contents with page numbers, chapters (`#`)
//! starting on new pages, a running header with the chapter title and a page number in the
//! footer. Paragraphs are broken greedily into justified (or ragged-right) lines, tables get
//! zebra rows and repeat their header row after a page break, figures are numbered and keep
//! their aspect ratio, and the PDF has a bookmark outline for chapters and sections.
//!
//! Pagination keeps a heading with the block after it, never splits a figure, a callout or a
//! table row, and keeps at least two lines of a paragraph together at either end of a page.
//! A figure that does not fit on the rest of a page is shrunk a little, or floats to the top
//! of the next page while the following paragraphs fill the gap.
//!
//! Figures come from a callback: [`DocImage::Scene`] is drawn as vector graphics,
//! [`DocImage::Png`] is embedded as an image.
//!
//! Text is set in the bundled DejaVu Sans (there is no monospace face, so code blocks use it
//! too, on a grey background).

pub mod parse;
mod text;

use std::collections::HashMap;
use std::fmt;

use novaplot_render::kurbo::{Affine, Cap, Rect, Shape, Stroke};
use novaplot_render::peniko::Color;
use novaplot_render::{
    FillPath, Group, Image, OutlineEntry, PdfDocument, Primitive, RenderError, RgbaImage, Scene,
    StrokePath,
};
use novaplot_text::TextStyle;

use parse::{Block, ColumnAlign, parse_inline, parse_markdown, plain_text};
use text::{Align, Line, draw_line, draw_text, wrap};

/// A figure handed over by the image callback.
#[derive(Clone, Debug, PartialEq)]
pub enum DocImage {
    /// A PNG file, embedded as a raster image.
    Png(Vec<u8>),
    /// A vector scene, drawn as vector graphics (its page size gives the aspect ratio).
    Scene(Scene),
}

/// Page size in points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PageSize {
    /// Width in points.
    pub width: f64,
    /// Height in points.
    pub height: f64,
}

impl PageSize {
    /// ISO A4 portrait, 210 × 297 mm.
    pub const A4: PageSize = PageSize {
        width: 595.276,
        height: 841.89,
    };
    /// US Letter portrait, 8.5 × 11 in.
    pub const LETTER: PageSize = PageSize {
        width: 612.0,
        height: 792.0,
    };
}

impl Default for PageSize {
    fn default() -> Self {
        Self::A4
    }
}

/// Page margins in points; the running header and footer sit inside the top and bottom
/// margins.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Margins {
    /// Top margin.
    pub top: f64,
    /// Right margin.
    pub right: f64,
    /// Bottom margin.
    pub bottom: f64,
    /// Left margin.
    pub left: f64,
}

impl Default for Margins {
    fn default() -> Self {
        Self {
            top: 76.0,
            right: 66.0,
            bottom: 72.0,
            left: 66.0,
        }
    }
}

/// Settings of [`markdown_to_pdf`].
#[derive(Clone, Debug, PartialEq)]
pub struct DocOptions {
    /// Document title: on the title page, in the running header and in the PDF metadata.
    /// Empty: no title page.
    pub title: String,
    /// Subtitle on the title page (may be empty).
    pub subtitle: String,
    /// Date or version line on the title page (may be empty).
    pub date: String,
    /// Page size (A4 portrait by default).
    pub page: PageSize,
    /// Page margins.
    pub margins: Margins,
    /// Body text size in points; headings, tables and captions scale with it.
    pub font_size: f64,
    /// Justify paragraphs (otherwise ragged right).
    pub justify: bool,
    /// Number chapters and sections ("2", "2.3"); headings that already start with a digit
    /// are left as they are.
    pub number_headings: bool,
    /// Add a table of contents after the title page.
    pub toc: bool,
}

impl Default for DocOptions {
    fn default() -> Self {
        Self {
            title: String::new(),
            subtitle: String::new(),
            date: String::new(),
            page: PageSize::A4,
            margins: Margins::default(),
            font_size: 10.5,
            justify: true,
            number_headings: true,
            toc: true,
        }
    }
}

/// Errors of [`markdown_to_pdf`].
#[derive(Debug)]
pub enum DocError {
    /// The image callback returned nothing for this path.
    MissingImage(String),
    /// The PNG for this path could not be decoded.
    InvalidImage(String),
    /// Page size, margins or font size leave no room for text.
    InvalidOptions(String),
    /// Writing the PDF failed.
    Render(RenderError),
}

impl fmt::Display for DocError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DocError::MissingImage(p) => write!(f, "image '{p}' not found"),
            DocError::InvalidImage(p) => write!(f, "image '{p}' is not a valid PNG"),
            DocError::InvalidOptions(m) => write!(f, "invalid document options: {m}"),
            DocError::Render(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for DocError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            DocError::Render(e) => Some(e),
            _ => None,
        }
    }
}

impl From<RenderError> for DocError {
    fn from(e: RenderError) -> Self {
        DocError::Render(e)
    }
}

/// A heading of a laid-out document.
#[derive(Clone, Debug, PartialEq)]
pub struct DocHeading {
    /// 1 = chapter, 2 = section, 3 = subsection.
    pub level: u8,
    /// Automatic number ("2", "2.3"), empty if not numbered.
    pub number: String,
    /// Heading text without markup.
    pub title: String,
    /// Index of the page it landed on (0-based, the title page is page 0).
    pub page: usize,
    /// Top of the heading on that page, in points.
    pub y: f64,
    /// Page number printed for it in the table of contents (chapters and sections only).
    pub toc_page_number: Option<usize>,
}

/// A laid-out document: one scene per page plus where the headings landed.
#[derive(Clone, Debug, PartialEq)]
pub struct DocLayout {
    /// Pages in order, each of the option's page size.
    pub pages: Vec<Scene>,
    /// All headings in document order.
    pub headings: Vec<DocHeading>,
}

/// Converts guide markdown into a PDF. `images` resolves the path of each `![…](path)`.
pub fn markdown_to_pdf(
    md: &str,
    opts: &DocOptions,
    images: &dyn Fn(&str) -> Option<DocImage>,
) -> Result<Vec<u8>, DocError> {
    let doc = layout_document(md, opts, images)?;
    let outline = doc
        .headings
        .iter()
        .filter(|h| h.level <= 2)
        .map(|h| OutlineEntry {
            title: numbered(&h.number, &h.title),
            level: h.level,
            page: h.page,
            y: h.y,
        })
        .collect();
    let pdf = PdfDocument {
        title: opts.title.clone(),
        outline,
    };
    Ok(novaplot_render::render_pdf_document(&doc.pages, &pdf)?)
}

/// Lays out guide markdown into pages without writing a PDF (for previews and tests).
pub fn layout_document(
    md: &str,
    opts: &DocOptions,
    images: &dyn Fn(&str) -> Option<DocImage>,
) -> Result<DocLayout, DocError> {
    let g = Geometry::new(opts)?;
    let blocks = parse_markdown(md);
    let (mut chunks, heads) = build_chunks(&blocks, &g, images)?;
    let body = paginate(&mut chunks, &g);
    let front = usize::from(!opts.title.is_empty());
    let toc_entries: Vec<usize> = (0..heads.len()).filter(|&i| heads[i].level <= 2).collect();
    let toc = if opts.toc && !toc_entries.is_empty() {
        toc_layout(&heads, &toc_entries, &g)
    } else {
        Vec::new()
    };
    let first_body = front + toc.len();

    let mut headings: Vec<DocHeading> = heads
        .iter()
        .map(|h| DocHeading {
            level: h.level,
            number: h.number.clone(),
            title: h.title.clone(),
            page: 0,
            y: 0.0,
            toc_page_number: None,
        })
        .collect();
    for (p, page) in body.iter().enumerate() {
        for &(i, y) in page {
            if let Some(h) = chunks[i].heading {
                headings[h].page = first_body + p;
                headings[h].y = y;
            }
        }
    }
    if !toc.is_empty() {
        for &i in &toc_entries {
            headings[i].toc_page_number = Some(headings[i].page + 1);
        }
    }

    let mut pages = Vec::new();
    if front == 1 {
        pages.push(title_page(opts, &g));
    }
    for (p, entries) in toc.iter().enumerate() {
        let mut scene = g.blank();
        if p == 0 {
            draw_toc_title(&mut scene.items, &g);
        }
        for e in entries {
            draw_toc_entry(&mut scene.items, e, &headings[e.heading], &g);
        }
        footer(&mut scene.items, front + p + 1, &g);
        pages.push(scene);
    }
    for (p, entries) in body.iter().enumerate() {
        let index = first_body + p;
        let mut scene = g.blank();
        for &(i, y) in entries {
            draw_chunk(&mut scene.items, &chunks[i], y, &g);
        }
        let opener = headings.iter().any(|h| h.level == 1 && h.page == index);
        if !opener {
            let chapter = headings
                .iter()
                .rfind(|h| h.level == 1 && h.page <= index)
                .map(|h| numbered(&h.number, &h.title));
            header(&mut scene.items, &opts.title, chapter.as_deref(), &g);
        }
        footer(&mut scene.items, index + 1, &g);
        pages.push(scene);
    }
    if pages.is_empty() {
        pages.push(g.blank());
    }
    Ok(DocLayout { pages, headings })
}

fn numbered(number: &str, title: &str) -> String {
    if number.is_empty() {
        title.to_owned()
    } else {
        format!("{number}  {title}")
    }
}

// Palette: the app's accent blue and orange (novaplot-gui theme), greys for text and rules.
const ACCENT: [u8; 4] = [0x00, 0x72, 0xBD, 0xFF];
const ACCENT_DARK: [u8; 4] = [0x0A, 0x3C, 0x82, 0xFF];
const ORANGE: [u8; 4] = [0xE0, 0x6E, 0x00, 0xFF];
const INK: [u8; 4] = [0x22, 0x25, 0x2B, 0xFF];
const MUTED: [u8; 4] = [0x5F, 0x66, 0x70, 0xFF];
const RULE: [u8; 4] = [0xD5, 0xDA, 0xE0, 0xFF];
const ZEBRA: [u8; 4] = [0xF4, 0xF6, 0xF9, 0xFF];
const TABLE_HEAD: [u8; 4] = [0xE1, 0xEC, 0xF7, 0xFF];
const CALLOUT_BG: [u8; 4] = [0xEC, 0xF4, 0xFB, 0xFF];
const CODE_BLOCK_BG: [u8; 4] = [0xF5, 0xF6, 0xF8, 0xFF];
const WHITE: [u8; 4] = [0xFF, 0xFF, 0xFF, 0xFF];
const LEADER: [u8; 4] = [0xA0, 0xA6, 0xAE, 0xFF];

fn color(c: [u8; 4]) -> Color {
    Color::from_rgba8(c[0], c[1], c[2], c[3])
}

fn style(size: f64, color: [u8; 4], bold: bool, italic: bool) -> TextStyle {
    TextStyle {
        size,
        color,
        bold,
        italic,
        ..TextStyle::default()
    }
}

fn fill_rect(out: &mut Vec<Primitive>, r: Rect, c: [u8; 4]) {
    out.push(FillPath::new(r.to_path(0.1), color(c)).into());
}

fn hline(out: &mut Vec<Primitive>, x0: f64, x1: f64, y: f64, width: f64, c: [u8; 4]) {
    let mut p = novaplot_render::kurbo::BezPath::new();
    p.move_to((x0, y));
    p.line_to((x1, y));
    out.push(StrokePath::new(p, Stroke::new(width), color(c)).into());
}

/// Baseline of line `k` of a block whose first line box starts at `top`.
fn baseline(top: f64, k: usize, lead: f64, size: f64) -> f64 {
    top + k as f64 * lead + 0.5 * lead + 0.35 * size
}

/// Page geometry and derived sizes.
struct Geometry {
    w: f64,
    h: f64,
    x0: f64,
    tw: f64,
    top: f64,
    bottom: f64,
    fs: f64,
    justify: bool,
    number: bool,
}

impl Geometry {
    fn new(o: &DocOptions) -> Result<Self, DocError> {
        let m = o.margins;
        let tw = o.page.width - m.left - m.right;
        let th = o.page.height - m.top - m.bottom;
        let finite = [
            o.page.width,
            o.page.height,
            m.top,
            m.right,
            m.bottom,
            m.left,
        ]
        .iter()
        .all(|v| v.is_finite() && *v >= 0.0);
        if !finite || tw < 100.0 || th < 150.0 {
            return Err(DocError::InvalidOptions(format!(
                "text area {tw:.0} × {th:.0} pt is too small"
            )));
        }
        if !(o.font_size.is_finite() && (4.0..=40.0).contains(&o.font_size)) {
            return Err(DocError::InvalidOptions(format!(
                "font size {} pt is outside 4 … 40",
                o.font_size
            )));
        }
        Ok(Self {
            w: o.page.width,
            h: o.page.height,
            x0: m.left,
            tw,
            top: m.top,
            bottom: o.page.height - m.bottom,
            fs: o.font_size,
            justify: o.justify,
            number: o.number_headings,
        })
    }

    fn blank(&self) -> Scene {
        let mut s = Scene::new(self.w, self.h);
        s.background = Some(Color::WHITE);
        s
    }

    fn body(&self) -> TextStyle {
        style(self.fs, INK, false, false)
    }

    fn para_gap(&self) -> f64 {
        0.7 * self.fs
    }

    fn body_align(&self) -> Align {
        if self.justify {
            Align::Justify
        } else {
            Align::Left
        }
    }
}

/// A figure ready to draw.
#[derive(Clone, Debug, PartialEq)]
enum Figure {
    Scene(Scene),
    Raster(RgbaImage),
}

/// What a chunk draws.
#[derive(Clone, Debug, PartialEq)]
enum Kind {
    /// One line of a paragraph or list item; `marker` is a bullet or number, right-aligned at
    /// the given x.
    Line {
        line: Line,
        style: TextStyle,
        x: f64,
        width: f64,
        align: Align,
        lead: f64,
        marker: Option<(String, f64)>,
    },
    Heading {
        level: u8,
        number: String,
        lines: Vec<Line>,
        style: TextStyle,
        lead: f64,
    },
    Figure {
        figure: Figure,
        width: f64,
        height: f64,
        caption: Vec<Line>,
        style: TextStyle,
        lead: f64,
    },
    Callout {
        lines: Vec<Line>,
        style: TextStyle,
        lead: f64,
    },
    Code {
        lines: Vec<String>,
        style: TextStyle,
        lead: f64,
    },
    /// A table row; `cols` holds x, width and alignment per column.
    Row {
        cells: Vec<Vec<Line>>,
        cols: Vec<(f64, f64, Align)>,
        header: bool,
        zebra: bool,
        last: bool,
        style: TextStyle,
        lead: f64,
    },
}

/// An unbreakable piece of the body with its vertical space.
#[derive(Clone, Debug, PartialEq)]
struct Chunk {
    kind: Kind,
    height: f64,
    /// Space above, dropped at the top of a page.
    space_before: f64,
    /// Must end up on the same page as the next chunk.
    keep_with_next: bool,
    /// Starts a new page (chapters).
    new_page: bool,
    /// For table body rows: index of the header row chunk, repeated after a page break.
    table_header: Option<usize>,
    /// Index into the heading list for heading chunks.
    heading: Option<usize>,
}

impl Chunk {
    fn new(kind: Kind, height: f64, space_before: f64) -> Self {
        Self {
            kind,
            height,
            space_before,
            keep_with_next: false,
            new_page: false,
            table_header: None,
            heading: None,
        }
    }
}

/// A heading as numbered while building.
struct Head {
    level: u8,
    number: String,
    title: String,
}

/// Lines of one text block as chunks, keeping two lines together at both ends.
/// `column` is the x, width and alignment of the text.
fn line_chunks(
    out: &mut Vec<Chunk>,
    lines: Vec<Line>,
    style: TextStyle,
    (x, width, align): (f64, f64, Align),
    space_before: f64,
    mut marker: Option<(String, f64)>,
) {
    let lead = 1.45 * style.size;
    let n = lines.len();
    for (k, line) in lines.into_iter().enumerate() {
        let kind = Kind::Line {
            line,
            style,
            x,
            width,
            align,
            lead,
            marker: marker.take(),
        };
        let mut c = Chunk::new(kind, lead, if k == 0 { space_before } else { 0.0 });
        c.keep_with_next = n >= 2 && (k == 0 || k + 2 == n);
        out.push(c);
    }
}

fn build_chunks(
    blocks: &[Block],
    g: &Geometry,
    images: &dyn Fn(&str) -> Option<DocImage>,
) -> Result<(Vec<Chunk>, Vec<Head>), DocError> {
    let fs = g.fs;
    let mut out: Vec<Chunk> = Vec::new();
    let mut heads: Vec<Head> = Vec::new();
    let (mut chapter, mut section, mut figure_no) = (0usize, 0usize, 0usize);
    let mut loaded: HashMap<String, Figure> = HashMap::new();
    for block in blocks {
        match block {
            Block::Heading { level, text } => {
                let level = (*level).clamp(1, 3);
                let starts_numbered = text.trim_start().starts_with(|c: char| c.is_ascii_digit());
                let number = match level {
                    1 => {
                        chapter += 1;
                        section = 0;
                        chapter.to_string()
                    }
                    2 => {
                        section += 1;
                        if chapter > 0 {
                            format!("{chapter}.{section}")
                        } else {
                            section.to_string()
                        }
                    }
                    _ => String::new(),
                };
                let number = if g.number && !starts_numbered {
                    number
                } else {
                    String::new()
                };
                let (size, color) = match level {
                    1 => (2.0 * fs, ACCENT_DARK),
                    2 => (1.38 * fs, ACCENT),
                    _ => (1.12 * fs, INK),
                };
                let st = style(size, color, true, false);
                let lead = 1.25 * size;
                let indent = if level == 2 && !number.is_empty() {
                    number_width(&number, &st)
                } else {
                    0.0
                };
                let lines = wrap(&parse_inline(text), &st, g.tw - indent);
                let n = lines.len().max(1) as f64;
                let (height, before) = match level {
                    1 => (
                        if number.is_empty() { 0.0 } else { 3.0 * fs } + n * lead + 22.0,
                        0.0,
                    ),
                    2 => (n * lead + 8.0, 1.9 * fs),
                    _ => (n * lead + 2.0, 1.3 * fs),
                };
                let kind = Kind::Heading {
                    level,
                    number: number.clone(),
                    lines,
                    style: st,
                    lead,
                };
                let mut c = Chunk::new(kind, height, before);
                c.keep_with_next = true;
                c.new_page = level == 1;
                c.heading = Some(heads.len());
                heads.push(Head {
                    level,
                    number,
                    title: plain_text(text),
                });
                out.push(c);
            }
            Block::Paragraph(t) => {
                let lines = wrap(&parse_inline(t), &g.body(), g.tw);
                line_chunks(
                    &mut out,
                    lines,
                    g.body(),
                    (g.x0, g.tw, g.body_align()),
                    g.para_gap(),
                    None,
                );
            }
            Block::List {
                ordered,
                start,
                items,
            } => {
                let indent = 1.6 * fs;
                for (k, item) in items.iter().enumerate() {
                    let marker = if *ordered {
                        format!("{}.", *start as usize + k)
                    } else {
                        "{color=#0072bd}•{/color}".to_owned()
                    };
                    let lines = wrap(&parse_inline(item), &g.body(), g.tw - indent);
                    let before = if k == 0 { g.para_gap() } else { 0.25 * fs };
                    line_chunks(
                        &mut out,
                        lines,
                        g.body(),
                        (g.x0 + indent, g.tw - indent, g.body_align()),
                        before,
                        Some((marker, g.x0 + indent - 0.55 * fs)),
                    );
                }
            }
            Block::Table {
                header,
                align,
                rows,
            } => table_chunks(&mut out, header, align, rows, g),
            Block::Image { caption, path } => {
                if !loaded.contains_key(path) {
                    let figure = match images(path) {
                        None => return Err(DocError::MissingImage(path.clone())),
                        Some(DocImage::Scene(s)) => Figure::Scene(s),
                        Some(DocImage::Png(bytes)) => Figure::Raster(
                            novaplot_render::decode_png(&bytes)
                                .ok_or_else(|| DocError::InvalidImage(path.clone()))?,
                        ),
                    };
                    loaded.insert(path.clone(), figure);
                }
                // Cloning shares a raster's pixels, so the PDF stores it once.
                let figure = loaded[path].clone();
                let aspect = match &figure {
                    Figure::Scene(s) => s.height_pt / s.width_pt,
                    Figure::Raster(img) => f64::from(img.height()) / f64::from(img.width()),
                };
                if !(aspect.is_finite() && aspect > 0.0) {
                    return Err(DocError::InvalidImage(path.clone()));
                }
                figure_no += 1;
                let max_h = 0.62 * (g.bottom - g.top);
                let (mut width, mut height) = (g.tw, g.tw * aspect);
                if height > max_h {
                    (width, height) = (max_h / aspect, max_h);
                }
                let st = style(0.9 * fs, MUTED, false, true);
                let lead = 1.4 * st.size;
                let text = format!("**Figure {figure_no}:** {caption}");
                let caption = wrap(&parse_inline(&text), &st, g.tw);
                let h = height + 7.0 + caption.len() as f64 * lead + 2.0;
                let kind = Kind::Figure {
                    figure,
                    width,
                    height,
                    caption,
                    style: st,
                    lead,
                };
                out.push(Chunk::new(kind, h, 1.2 * fs));
            }
            Block::Callout(t) => {
                let st = style(0.97 * fs, INK, false, false);
                let lead = 1.42 * st.size;
                let lines = wrap(&parse_inline(t), &st, g.tw - 3.0 - 2.0 * fs);
                let h = lines.len() as f64 * lead + 1.4 * fs;
                let kind = Kind::Callout {
                    lines,
                    style: st,
                    lead,
                };
                out.push(Chunk::new(kind, h, g.para_gap() + 3.0));
            }
            Block::Code(lines) => {
                let st = TextStyle {
                    markup: false,
                    ..style(0.86 * fs, INK, false, false)
                };
                let lead = 1.35 * st.size;
                let pad = 0.8 * fs;
                // Taller than a page: split into several boxes.
                let per_page = (((g.bottom - g.top - 2.0 * pad) / lead).floor() as usize).max(1);
                for (k, part) in lines.chunks(per_page).enumerate() {
                    let h = part.len() as f64 * lead + 2.0 * pad;
                    let kind = Kind::Code {
                        lines: part.to_vec(),
                        style: st,
                        lead,
                    };
                    let before = if k == 0 { g.para_gap() + 2.0 } else { 0.0 };
                    out.push(Chunk::new(kind, h, before));
                }
            }
        }
    }
    Ok((out, heads))
}

/// Width taken by a section number in front of the title.
fn number_width(number: &str, st: &TextStyle) -> f64 {
    novaplot_text::measure(number, st).width + 0.75 * st.size
}

fn table_chunks(
    out: &mut Vec<Chunk>,
    header: &[String],
    align: &[ColumnAlign],
    rows: &[Vec<String>],
    g: &Geometry,
) {
    let n = header.len();
    if n == 0 {
        return;
    }
    let size = 0.92 * g.fs;
    let body = style(size, INK, false, false);
    let head = style(size, INK, true, false);
    let lead = 1.35 * size;
    let pad = 0.6 * g.fs;
    // Natural (one-line) and minimum (longest word) widths per column.
    let mut natural = vec![0.0f64; n];
    let mut minimum = vec![0.0f64; n];
    let all = std::iter::once((header, &head)).chain(rows.iter().map(|r| (r.as_slice(), &body)));
    for (cells, st) in all.clone() {
        for (c, cell) in cells.iter().enumerate().take(n) {
            let runs = parse_inline(cell);
            for line in wrap(&runs, st, f64::INFINITY) {
                natural[c] = natural[c].max(line.width + 2.0 * pad);
            }
            for line in wrap(&runs, st, 0.0) {
                minimum[c] = minimum[c].max(line.width + 2.0 * pad);
            }
        }
    }
    let total: f64 = natural.iter().sum::<f64>().max(1e-9);
    let mut widths: Vec<f64> = natural.clone();
    if total <= g.tw {
        // Full width: the extra space goes to the left-aligned (text) columns, so numbers
        // stay next to their labels.
        let text: Vec<bool> = (0..n)
            .map(|c| align.get(c).copied().unwrap_or_default() == ColumnAlign::Left)
            .collect();
        let text_total: f64 = (0..n).filter(|&c| text[c]).map(|c| natural[c]).sum();
        let extra = g.tw - total;
        for c in 0..n {
            widths[c] += if text_total > 0.0 {
                if text[c] {
                    extra * natural[c] / text_total
                } else {
                    0.0
                }
            } else {
                extra / n as f64
            };
        }
    } else {
        // Narrow columns keep their minimum; the others share the rest by natural width.
        let fixed: Vec<bool> = (0..n).map(|c| widths[c] < minimum[c]).collect();
        let taken: f64 = (0..n).filter(|&c| fixed[c]).map(|c| minimum[c]).sum();
        let flex: f64 = (0..n).filter(|&c| !fixed[c]).map(|c| natural[c]).sum();
        for c in 0..n {
            widths[c] = if fixed[c] || flex <= 0.0 {
                minimum[c]
            } else {
                natural[c] * (g.tw - taken).max(0.0) / flex
            };
        }
    }
    let mut cols = Vec::with_capacity(n);
    let mut x = g.x0;
    for (c, &w) in widths.iter().enumerate() {
        let a = match align.get(c).copied().unwrap_or_default() {
            ColumnAlign::Left => Align::Left,
            ColumnAlign::Center => Align::Center,
            ColumnAlign::Right => Align::Right,
        };
        cols.push((x, w, a));
        x += w;
    }
    let header_index = out.len();
    let total_rows = rows.len() + 1;
    for (r, cells) in std::iter::once(header)
        .chain(rows.iter().map(Vec::as_slice))
        .enumerate()
    {
        let st = if r == 0 { head } else { body };
        let cells: Vec<Vec<Line>> = (0..n)
            .map(|c| {
                let text = cells.get(c).map_or("", String::as_str);
                wrap(&parse_inline(text), &st, cols[c].1 - 2.0 * pad)
            })
            .collect();
        let lines = cells.iter().map(Vec::len).max().unwrap_or(1).max(1);
        let kind = Kind::Row {
            cells,
            cols: cols.clone(),
            header: r == 0,
            zebra: r > 0 && r % 2 == 0,
            last: r + 1 == total_rows,
            style: st,
            lead,
        };
        let before = if r == 0 { g.para_gap() + 4.0 } else { 0.0 };
        let mut chunk = Chunk::new(kind, lines as f64 * lead + 2.0 * pad * 0.6, before);
        chunk.keep_with_next = r == 0 && total_rows > 1;
        chunk.table_header = (r > 0).then_some(header_index);
        out.push(chunk);
    }
}

/// Smallest scale for a figure shrunk to fit the rest of a page, as a share of its height.
const FIGURE_MIN_SCALE: f64 = 0.55;
/// Smallest width of a shrunk figure, as a share of the text width.
const FIGURE_MIN_WIDTH: f64 = 0.7;

/// Image height of a figure chunk (without the caption).
fn figure_height(c: &Chunk) -> Option<f64> {
    match c.kind {
        Kind::Figure { height, .. } => Some(height),
        _ => None,
    }
}

/// Scales a figure chunk's image by `k`; the caption keeps its size.
fn scale_figure(c: &mut Chunk, k: f64) {
    if let Kind::Figure { width, height, .. } = &mut c.kind {
        c.height -= *height * (1.0 - k);
        *width *= k;
        *height *= k;
    }
}

/// Whether a chunk may move in front of a figure that floats to the next page: lines of
/// paragraphs and lists and callouts, but no headings, tables, code or other figures.
fn can_fill(c: &Chunk) -> bool {
    matches!(c.kind, Kind::Line { .. } | Kind::Callout { .. }) && !c.new_page
}

/// Distributes chunks over the text area of `g`: (chunk index, top y) per page.
/// A table row at the top of a page is preceded by a copy of its header row.
///
/// A figure that does not fit on the rest of a page is shrunk to fit when that keeps at
/// least [`FIGURE_MIN_SCALE`] of its height and [`FIGURE_MIN_WIDTH`] of the text width
/// (the chunk is changed in place). Otherwise it floats: the paragraphs after it fill the
/// page and the figure, with its caption, opens the next page.
fn paginate(chunks: &mut [Chunk], g: &Geometry) -> Vec<Vec<(usize, f64)>> {
    let (top, bottom) = (g.top, g.bottom);
    let mut pages: Vec<Vec<(usize, f64)>> = vec![Vec::new()];
    let mut y = top;
    let mut i = 0;
    while i < chunks.len() {
        let c = &chunks[i];
        let at_top = pages.last().is_none_or(Vec::is_empty);
        if c.new_page && !at_top {
            pages.push(Vec::new());
            y = top;
            continue;
        }
        let repeat = c.table_header.filter(|_| at_top);
        let mut need = if at_top { 0.0 } else { c.space_before } + c.height;
        if let Some(h) = repeat {
            need += chunks[h].height;
        }
        let mut j = i;
        while chunks[j].keep_with_next && j + 1 < chunks.len() && !chunks[j + 1].new_page {
            j += 1;
            need += chunks[j].space_before + chunks[j].height;
        }
        if y + need > bottom + 1e-6
            && !at_top
            && let Some(full) = figure_height(&chunks[j])
        {
            // The group ends in a figure: shrink it to the space left …
            let room = full - (y + need - bottom);
            let k = room / full;
            let width = match chunks[j].kind {
                Kind::Figure { width, .. } => width,
                _ => 0.0,
            };
            if k >= FIGURE_MIN_SCALE && k * width >= FIGURE_MIN_WIDTH * g.tw - 1e-9 {
                scale_figure(&mut chunks[j], k * (1.0 - 1e-9));
                continue;
            }
            // … or float it: following text fills this page, the figure opens the next.
            if i == j {
                let mut k = i + 1;
                while k < chunks.len() && can_fill(&chunks[k]) {
                    let mut end = k;
                    let mut more = chunks[k].space_before + chunks[k].height;
                    while chunks[end].keep_with_next && end + 1 < chunks.len() {
                        end += 1;
                        more += chunks[end].space_before + chunks[end].height;
                    }
                    if (k..=end).any(|n| !can_fill(&chunks[n])) || y + more > bottom + 1e-6 {
                        break;
                    }
                    let page = pages.last_mut().expect("at least one page");
                    for (n, c) in chunks.iter().enumerate().take(end + 1).skip(k) {
                        y += c.space_before;
                        page.push((n, y));
                        y += c.height;
                    }
                    k = end + 1;
                }
                pages.push(vec![(i, top)]);
                y = top + chunks[i].height;
                i = k;
                continue;
            }
        }
        if y + need > bottom + 1e-6 && !at_top {
            pages.push(Vec::new());
            y = top;
            continue;
        }
        let page = pages.last_mut().expect("at least one page");
        if let Some(h) = repeat {
            page.push((h, y));
            y += chunks[h].height;
        }
        if !at_top {
            y += c.space_before;
        }
        page.push((i, y));
        y += c.height;
        i += 1;
    }
    if pages.last().is_some_and(Vec::is_empty) && pages.len() > 1 {
        pages.pop();
    }
    pages
}

fn draw_chunk(out: &mut Vec<Primitive>, c: &Chunk, y: f64, g: &Geometry) {
    match &c.kind {
        Kind::Line {
            line,
            style,
            x,
            width,
            align,
            lead,
            marker,
        } => {
            let base = baseline(y, 0, *lead, style.size);
            if let Some((m, right)) = marker {
                let w = novaplot_text::measure(m, style).width;
                draw_text(out, m, style, right - w, base);
            }
            draw_line(out, line, style, *x, *width, base, *align);
        }
        Kind::Heading {
            level,
            number,
            lines,
            style: st,
            lead,
        } => {
            let mut top = y;
            let mut x = g.x0;
            match level {
                1 => {
                    if !number.is_empty() {
                        let ns = style(2.4 * g.fs, ORANGE, true, false);
                        draw_text(out, number, &ns, g.x0, y + 2.2 * g.fs);
                        top += 3.0 * g.fs;
                    }
                }
                2 if !number.is_empty() => {
                    draw_text(out, number, st, g.x0, baseline(top, 0, *lead, st.size));
                    x += number_width(number, st);
                }
                _ => {}
            }
            for (k, line) in lines.iter().enumerate() {
                let base = baseline(top, k, *lead, st.size);
                draw_line(out, line, st, x, g.tw, base, Align::Left);
            }
            let end = top + lines.len() as f64 * lead;
            match level {
                1 => fill_rect(
                    out,
                    Rect::new(g.x0, end + 9.0, g.x0 + 46.0, end + 12.0),
                    ACCENT,
                ),
                2 => hline(out, g.x0, g.x0 + g.tw, end + 3.0, 0.6, RULE),
                _ => {}
            }
        }
        Kind::Figure {
            figure,
            width,
            height,
            caption,
            style: st,
            lead,
        } => {
            let x = g.x0 + (g.tw - width) / 2.0;
            let r = Rect::new(x, y, x + width, y + height);
            match figure {
                Figure::Scene(s) => {
                    let k = width / s.width_pt;
                    let mut group = Group::new()
                        .with_transform(Affine::translate((x, y)) * Affine::scale(k))
                        .with_clip(Rect::new(0.0, 0.0, s.width_pt, s.height_pt).to_path(0.1));
                    if let Some(bg) = s.background {
                        group.push(FillPath::new(
                            Rect::new(0.0, 0.0, s.width_pt, s.height_pt).to_path(0.1),
                            bg,
                        ));
                    }
                    group.children.extend(s.items.iter().cloned());
                    out.push(group.into());
                }
                Figure::Raster(img) => out.push(Image::new(img.clone(), r).into()),
            }
            let mut frame = Stroke::new(0.5);
            frame.start_cap = Cap::Butt;
            out.push(StrokePath::new(r.to_path(0.1), frame, color(RULE)).into());
            let align = if caption.len() == 1 {
                Align::Center
            } else {
                Align::Left
            };
            for (k, line) in caption.iter().enumerate() {
                let base = baseline(y + height + 7.0, k, *lead, st.size);
                draw_line(out, line, st, g.x0, g.tw, base, align);
            }
        }
        Kind::Callout {
            lines,
            style: st,
            lead,
        } => {
            let r = Rect::new(g.x0, y, g.x0 + g.tw, y + c.height);
            fill_rect(out, r, CALLOUT_BG);
            fill_rect(out, Rect::new(g.x0, y, g.x0 + 3.0, y + c.height), ACCENT);
            let pad = 0.7 * g.fs;
            for (k, line) in lines.iter().enumerate() {
                let base = baseline(y + pad, k, *lead, st.size);
                let x = g.x0 + 3.0 + g.fs;
                draw_line(out, line, st, x, g.tw - 3.0 - 2.0 * g.fs, base, Align::Left);
            }
        }
        Kind::Code {
            lines,
            style: st,
            lead,
        } => {
            let r = Rect::new(g.x0, y, g.x0 + g.tw, y + c.height);
            fill_rect(out, r, CODE_BLOCK_BG);
            let pad = 0.8 * g.fs;
            let mut group = Group::new().with_clip(r.to_path(0.1));
            for (k, line) in lines.iter().enumerate() {
                let base = baseline(y + pad, k, *lead, st.size);
                draw_text(&mut group.children, line, st, g.x0 + pad, base);
            }
            out.push(group.into());
            let mut s = Stroke::new(0.6);
            s.start_cap = Cap::Butt;
            out.push(StrokePath::new(r.to_path(0.1), s, color(RULE)).into());
        }
        Kind::Row {
            cells,
            cols,
            header,
            zebra,
            last,
            style: st,
            lead,
        } => {
            let (x0, x1) = (g.x0, cols.last().map_or(g.x0, |&(x, w, _)| x + w));
            let r = Rect::new(x0, y, x1, y + c.height);
            if *header {
                fill_rect(out, r, TABLE_HEAD);
                hline(out, x0, x1, y + c.height, 1.0, ACCENT);
            } else if *zebra {
                fill_rect(out, r, ZEBRA);
            }
            let pad = 0.6 * g.fs;
            for (cell, &(x, w, a)) in cells.iter().zip(cols) {
                for (k, line) in cell.iter().enumerate() {
                    let base = baseline(y + pad * 0.6, k, *lead, st.size);
                    draw_line(out, line, st, x + pad, w - 2.0 * pad, base, a);
                }
            }
            if *last {
                hline(out, x0, x1, y + c.height, 0.8, RULE);
            }
        }
    }
}

/// Running header: document title on the left, chapter on the right, a rule below.
fn header(out: &mut Vec<Primitive>, title: &str, chapter: Option<&str>, g: &Geometry) {
    let st = style(0.8 * g.fs, MUTED, false, false);
    let base = g.top - 0.6 * g.fs - 12.0;
    if !title.is_empty() {
        draw_text(out, &text::escape(title), &st, g.x0, base);
    }
    if let Some(ch) = chapter {
        let m = text::escape(ch);
        let w = novaplot_text::measure(&m, &st).width;
        draw_text(out, &m, &st, g.x0 + g.tw - w, base);
    }
    hline(out, g.x0, g.x0 + g.tw, base + 0.5 * g.fs, 0.5, RULE);
}

/// Footer: the page number, centred.
fn footer(out: &mut Vec<Primitive>, number: usize, g: &Geometry) {
    let st = style(0.85 * g.fs, MUTED, false, false);
    let m = number.to_string();
    let w = novaplot_text::measure(&m, &st).width;
    draw_text(out, &m, &st, g.x0 + (g.tw - w) / 2.0, g.bottom + 34.0);
}

fn title_page(o: &DocOptions, g: &Geometry) -> Scene {
    let mut s = g.blank();
    let out = &mut s.items;
    let band = 0.36 * g.h;
    fill_rect(out, Rect::new(0.0, 0.0, g.w, band), ACCENT_DARK);
    fill_rect(out, Rect::new(0.0, band, g.w, band + 5.0), ORANGE);
    let tst = style(2.7 * g.fs, WHITE, true, false);
    let lines = wrap(&parse_inline(&o.title), &tst, g.tw);
    let lead = 1.2 * tst.size;
    let top = band - 1.6 * g.fs - lines.len() as f64 * lead;
    for (k, line) in lines.iter().enumerate() {
        draw_line(
            out,
            line,
            &tst,
            g.x0,
            g.tw,
            baseline(top, k, lead, tst.size),
            Align::Left,
        );
    }
    let mut y = band + 5.0 + 2.6 * g.fs;
    if !o.subtitle.is_empty() {
        let sst = style(1.45 * g.fs, INK, false, false);
        let lead = 1.35 * sst.size;
        for line in wrap(&parse_inline(&o.subtitle), &sst, g.tw) {
            draw_line(
                out,
                &line,
                &sst,
                g.x0,
                g.tw,
                baseline(y, 0, lead, sst.size),
                Align::Left,
            );
            y += lead;
        }
    }
    let small = style(g.fs, MUTED, false, false);
    let base = g.bottom - 1.6 * g.fs;
    hline(out, g.x0, g.x0 + g.tw, base - 1.6 * g.fs, 0.6, RULE);
    if !o.date.is_empty() {
        draw_text(out, &text::escape(&o.date), &small, g.x0, base);
    }
    let brand = "Novaplot";
    let bst = style(g.fs, ACCENT, true, false);
    let w = novaplot_text::measure(brand, &bst).width;
    draw_text(out, brand, &bst, g.x0 + g.tw - w, base);
    s
}

/// One line of the table of contents, positioned on its page.
#[derive(Clone, Debug)]
struct TocEntry {
    heading: usize,
    y: f64,
    lines: Vec<Line>,
    style: TextStyle,
    lead: f64,
    indent: f64,
}

fn toc_title_height(g: &Geometry) -> f64 {
    2.0 * g.fs * 1.25 + 22.0 + 1.5 * g.fs
}

fn draw_toc_title(out: &mut Vec<Primitive>, g: &Geometry) {
    let st = style(2.0 * g.fs, ACCENT_DARK, true, false);
    let lead = 1.25 * st.size;
    draw_text(
        out,
        "Contents",
        &st,
        g.x0,
        baseline(g.top, 0, lead, st.size),
    );
    let end = g.top + lead;
    fill_rect(
        out,
        Rect::new(g.x0, end + 9.0, g.x0 + 46.0, end + 12.0),
        ACCENT,
    );
}

/// Positions the table of contents entries on as many pages as they need.
fn toc_layout(heads: &[Head], entries: &[usize], g: &Geometry) -> Vec<Vec<TocEntry>> {
    let mut pages: Vec<Vec<TocEntry>> = vec![Vec::new()];
    let mut y = g.top + toc_title_height(g);
    let num_col = 2.6 * g.fs;
    for (k, &h) in entries.iter().enumerate() {
        let head = &heads[h];
        let chapter = head.level == 1;
        let st = style(
            if chapter { g.fs } else { 0.95 * g.fs },
            INK,
            chapter,
            false,
        );
        let lead = 1.5 * st.size;
        let indent = if chapter { num_col } else { 2.0 * num_col };
        let title = parse::Inline {
            text: head.title.clone(),
            ..parse::Inline::default()
        };
        let lines = wrap(&[title], &st, g.tw - indent - 3.0 * g.fs);
        let before = if chapter && k > 0 { 0.8 * g.fs } else { 0.0 };
        let height = lines.len().max(1) as f64 * lead;
        if y + before + height > g.bottom && !pages.last().is_none_or(Vec::is_empty) {
            pages.push(Vec::new());
            y = g.top;
        } else {
            y += before;
        }
        pages.last_mut().expect("a page").push(TocEntry {
            heading: h,
            y,
            lines,
            style: st,
            lead,
            indent,
        });
        y += height;
    }
    pages
}

fn draw_toc_entry(out: &mut Vec<Primitive>, e: &TocEntry, h: &DocHeading, g: &Geometry) {
    let st = &e.style;
    let x = g.x0 + e.indent;
    let num_x = if h.level == 1 {
        g.x0
    } else {
        g.x0 + e.indent / 2.0
    };
    let first = baseline(e.y, 0, e.lead, st.size);
    if !h.number.is_empty() {
        let ns = TextStyle {
            color: if h.level == 1 { ACCENT } else { MUTED },
            ..*st
        };
        draw_text(out, &h.number, &ns, num_x, first);
    }
    for (k, line) in e.lines.iter().enumerate() {
        draw_line(
            out,
            line,
            st,
            x,
            g.tw,
            baseline(e.y, k, e.lead, st.size),
            Align::Left,
        );
    }
    let Some(page) = h.toc_page_number else {
        return;
    };
    let last = e.lines.len().saturating_sub(1);
    let base = baseline(e.y, last, e.lead, st.size);
    let m = page.to_string();
    let w = novaplot_text::measure(&m, st).width;
    let right = g.x0 + g.tw;
    draw_text(out, &m, st, right - w, base);
    // Dotted leader from the end of the title to the page number.
    // Dots on a fixed grid, so they line up from entry to entry.
    let step = 0.36 * g.fs;
    let from = ((x + e.lines.last().map_or(0.0, |l| l.width) + 0.6 * g.fs) / step).ceil();
    let to = ((right - g.fs * 2.4) / step).floor();
    let mut dots = novaplot_render::kurbo::BezPath::new();
    let mut k = from;
    while k <= to {
        let c = novaplot_render::kurbo::Circle::new((k * step, base - 0.12 * st.size), 0.45);
        dots.extend(c.path_elements(0.01));
        k += 1.0;
    }
    if from <= to {
        out.push(FillPath::new(dots, color(LEADER)).into());
    }
}

#[cfg(test)]
mod tests;
