//! The analysis guide in the help tab.
//!
//! `docs/guide/GUIDE.md` is split into chapters (`# `) and pages (`## `); a page whose title
//! is an example of [`novaplot_session::examples`] gets an **Open example** button. Pages are
//! drawn with a small renderer for the guide's markdown subset (headings, paragraphs with
//! bold/italic/code, lists, tables, callouts, code, figures). Figures are drawn live from the
//! example's vector scenes, rendered at the width on screen and cached until it changes.

use crate::icons::*;
use std::collections::HashMap;
use std::sync::Arc;

use egui::text::LayoutJob;
use egui::{Align, Color32, FontSelection, Galley, RichText, Sense, TextureHandle, Ui, vec2};
use novaplot_plot::document::parse::{Block, ColumnAlign, parse_inline, parse_markdown};
use novaplot_render::Scene;
use novaplot_session::examples::{self, Example};

/// The guide's markdown, as committed in the repository.
pub const GUIDE_MD: &str = include_str!("../../../docs/guide/GUIDE.md");

/// Widest figure on screen, in points.
const MAX_FIGURE_WIDTH: f32 = 760.0;
/// Widest text column of a page, in points.
const MAX_TEXT_WIDTH: f32 = 820.0;
/// Widest table cell before it wraps, in points.
const MAX_CELL_WIDTH: f32 = 380.0;

/// One page of the guide: a tool, or the introduction of a chapter.
#[derive(Debug, Clone, PartialEq)]
pub struct GuidePage {
    /// Chapter (the `# ` heading above the page).
    pub chapter: String,
    /// Page title (the `## ` heading, or the chapter for a chapter introduction).
    pub title: String,
    /// `true` for the text between a chapter heading and its first page.
    pub chapter_intro: bool,
    /// Id of the example shown on the page, if it is a tool page.
    pub example: Option<&'static str>,
    /// Markdown of the page without its heading.
    pub body: String,
    /// Number of the page's first figure in the whole guide (1-based).
    pub first_figure: usize,
}

impl GuidePage {
    /// The figure paths (`fig/<name>.png`) on the page, in order.
    pub fn figures(&self) -> Vec<String> {
        parse_markdown(&self.body)
            .into_iter()
            .filter_map(|b| match b {
                Block::Image { path, .. } => Some(path),
                _ => None,
            })
            .collect()
    }

    /// `true` if the lowercase query `q` occurs in the title or the text of the page.
    pub fn matches(&self, q: &str) -> bool {
        self.title.to_lowercase().contains(q) || self.body.to_lowercase().contains(q)
    }
}

/// Splits guide markdown into pages: `# ` starts a chapter (its text up to the first `## ` is
/// a chapter introduction page), `## ` starts a page. Headings inside fenced code are text.
/// Pages are matched to examples by title, or else by the name of their first figure.
pub fn split_pages(md: &str) -> Vec<GuidePage> {
    let all = examples::examples();
    let mut pages: Vec<GuidePage> = Vec::new();
    let mut chapter = String::new();
    let mut fenced = false;
    for line in md.lines() {
        if line.trim_start().starts_with("```") {
            fenced = !fenced;
        }
        let heading = if fenced {
            None
        } else if let Some(t) = line.strip_prefix("# ") {
            Some((true, t.trim()))
        } else {
            line.strip_prefix("## ").map(|t| (false, t.trim()))
        };
        match heading {
            Some((is_chapter, title)) => {
                if is_chapter {
                    chapter = title.to_owned();
                }
                pages.push(GuidePage {
                    chapter: chapter.clone(),
                    title: title.to_owned(),
                    chapter_intro: is_chapter,
                    example: None,
                    body: String::new(),
                    first_figure: 0,
                });
            }
            None => {
                if let Some(p) = pages.last_mut() {
                    p.body.push_str(line);
                    p.body.push('\n');
                }
            }
        }
    }
    let mut figure = 1;
    for p in &mut pages {
        p.first_figure = figure;
        let figures = p.figures();
        figure += figures.len();
        if p.chapter_intro {
            continue;
        }
        p.example = all
            .iter()
            .find(|e| e.title == p.title)
            .or_else(|| {
                let name = figures
                    .first()?
                    .strip_prefix("fig/")?
                    .strip_suffix(".png")?;
                all.iter().find(|e| {
                    name == e.id
                        || name
                            .strip_prefix(e.id)
                            .and_then(|r| r.strip_prefix('-'))
                            .is_some_and(|n| n.parse::<u32>().is_ok())
                })
            })
            .map(|e| e.id);
    }
    pages
}

/// The guide as a PDF document with vector figures (see
/// [`novaplot_session::examples::guide_pdf`]).
pub fn guide_pdf() -> Result<Vec<u8>, String> {
    examples::guide_pdf()
}

/// Suggested file name of the PDF guide.
pub fn guide_pdf_name() -> &'static str {
    examples::GUIDE_PDF
}

/// What the user asked for in the guide.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GuideEvent {
    /// Load the example with this id into the project.
    OpenExample(String),
    /// Save the whole guide as a PDF file.
    SavePdf,
}

/// State of the guide view: the selected page and the cached figures.
#[derive(Default)]
pub struct GuideState {
    /// Index of the selected page in [`split_pages`].
    pub selected: usize,
    /// Pages, split once.
    pages: Vec<GuidePage>,
    /// Figure scenes per example id (computed when a page is first shown).
    scenes: HashMap<&'static str, Vec<(String, Scene)>>,
    /// Figure textures by path, with the pixel width they were rendered at.
    textures: HashMap<String, (u32, TextureHandle)>,
    /// Scroll the page back to the top next frame.
    scroll_top: bool,
}

impl std::fmt::Debug for GuideState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GuideState")
            .field("selected", &self.selected)
            .field("pages", &self.pages.len())
            .field("figures", &self.textures.len())
            .finish()
    }
}

impl GuideState {
    /// The pages of the guide.
    pub fn pages(&mut self) -> &[GuidePage] {
        if self.pages.is_empty() {
            self.pages = split_pages(GUIDE_MD);
        }
        &self.pages
    }

    /// Selects page `index` and scrolls to its top.
    pub fn select(&mut self, index: usize) {
        if index != self.selected {
            self.scroll_top = true;
        }
        self.selected = index;
    }

    /// Selects the page of example `id`, or else the page whose title is `id` (also written
    /// in lowercase with `-` for spaces, e.g. `the-example-datasets`); `false` if there is none.
    pub fn select_example(&mut self, id: &str) -> bool {
        let slug = |t: &str| t.to_lowercase().replace(' ', "-");
        let pages = self.pages();
        let found = pages
            .iter()
            .position(|p| p.example == Some(id))
            .or_else(|| pages.iter().position(|p| slug(&p.title) == slug(id)));
        match found {
            Some(i) => {
                self.select(i);
                true
            }
            None => false,
        }
    }
}

/// Shows the guide: the chapter and page list on the left, the selected page on the right.
pub fn show(ui: &mut Ui, state: &mut GuideState) -> Option<GuideEvent> {
    let mut event = None;
    state.pages();
    egui::Panel::left("guide_pages")
        .resizable(true)
        .default_size(250.0)
        .size_range(160.0..=420.0)
        .show(ui, |ui| {
            if ui
                .button(format!("{IC_DOCUMENT} Save guide as PDF…"))
                .on_hover_text(
                    crate::commands::spec(crate::commands::Cmd::SaveGuidePdf).description,
                )
                .clicked()
            {
                event = Some(GuideEvent::SavePdf);
            }
            ui.separator();
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| page_list(ui, state));
        });
    egui::CentralPanel::default().show(ui, |ui| {
        let mut scroll = egui::ScrollArea::vertical()
            .id_salt("guide_page")
            .auto_shrink([false, false]);
        if std::mem::take(&mut state.scroll_top) {
            scroll = scroll.vertical_scroll_offset(0.0);
        }
        scroll.show(ui, |ui| {
            ui.set_max_width(MAX_TEXT_WIDTH.min(ui.available_width()));
            if let Some(e) = page(ui, state) {
                event = Some(e);
            }
        });
    });
    event
}

fn page_list(ui: &mut Ui, state: &mut GuideState) {
    let mut clicked = None;
    for (i, p) in state.pages.iter().enumerate() {
        let selected = i == state.selected;
        let r = if p.chapter_intro {
            ui.add_space(4.0);
            ui.selectable_label(selected, RichText::new(&p.title).strong())
        } else {
            ui.horizontal(|ui| {
                ui.add_space(12.0);
                ui.selectable_label(selected, &p.title)
            })
            .inner
        };
        if r.clicked() {
            clicked = Some(i);
        }
    }
    if let Some(i) = clicked {
        state.select(i);
    }
}

/// The selected page.
fn page(ui: &mut Ui, state: &mut GuideState) -> Option<GuideEvent> {
    let p = state.pages.get(state.selected).cloned()?;
    let mut event = None;
    let ex = p.example.and_then(examples::example);
    if !p.chapter_intro {
        ui.label(RichText::new(&p.chapter).weak());
    }
    ui.label(RichText::new(&p.title).heading().strong());
    if let Some(ex) = &ex {
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            let fill = ui.visuals().selection.bg_fill;
            let text = RichText::new("▶  Open example")
                .size(15.0)
                .strong()
                .color(ui.visuals().selection.stroke.color);
            if ui
                .add(egui::Button::new(text).fill(fill).min_size(vec2(0.0, 28.0)))
                .on_hover_text(open_tooltip(ex))
                .clicked()
            {
                event = Some(GuideEvent::OpenExample(ex.id.to_owned()));
            }
            ui.label(RichText::new(menu_text(ex)).weak());
        });
    } else if p.chapter == examples::WORKSPACE_CHAPTER {
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            let fill = ui.visuals().selection.bg_fill;
            let text = RichText::new("▶  Open example")
                .size(15.0)
                .strong()
                .color(ui.visuals().selection.stroke.color);
            if ui
                .add(egui::Button::new(text).fill(fill).min_size(vec2(0.0, 28.0)))
                .on_hover_text(
                    "Loads the workspace example project (folders Data and Report, workbook Calibration with a linked copy, two graphs and two notes). One undo step.",
                )
                .clicked()
            {
                event = Some(GuideEvent::OpenExample(
                    examples::WORKSPACE_EXAMPLE_ID.to_owned(),
                ));
            }
            ui.label(
                RichText::new(
                    "Worked example: folders Data and Report, Calibration, graphs and notes.",
                )
                .weak(),
            );
        });
    }
    ui.add_space(6.0);
    let scenes: &[(String, Scene)] = match p.example {
        Some(id) => state
            .scenes
            .entry(id)
            .or_insert_with(|| examples::example_scenes(id)),
        None => &[],
    };
    let mut figure = p.first_figure;
    let textures = &mut state.textures;
    for b in parse_markdown(&p.body) {
        block(ui, &b, scenes, textures, &mut figure);
    }
    ui.add_space(24.0);
    event
}

fn open_tooltip(ex: &Example) -> String {
    let run = if ex.in_menu.is_some() {
        " and runs the tool on it"
    } else {
        ""
    };
    format!(
        "Loads the dataset as the workbook \"{}\", draws the example graphs{run}. One undo step.",
        ex.book
    )
}

/// Where the tool is in the menu, or that it is not there yet.
fn menu_text(ex: &Example) -> String {
    match ex
        .in_menu
        .and_then(|id| crate::commands::COMMANDS.iter().find(|c| c.id == id))
    {
        Some(c) => format!("In the menu: {}", c.menu_path()),
        None => "No menu entry yet: the example shows the results.".to_owned(),
    }
}

/// Renders the Markdown blocks published with a release.
pub(crate) fn release_notes(ui: &mut Ui, notes: &str) {
    let mut textures = HashMap::new();
    let mut figure = 1;
    for b in parse_markdown(notes) {
        block(ui, &b, &[], &mut textures, &mut figure);
    }
}

/// Draws one block of a page.
fn block(
    ui: &mut Ui,
    b: &Block,
    scenes: &[(String, Scene)],
    textures: &mut HashMap<String, (u32, TextureHandle)>,
    figure: &mut usize,
) {
    match b {
        Block::Heading { level, text } => {
            ui.add_space(if *level <= 2 { 12.0 } else { 8.0 });
            let size = match level {
                1 => 22.0,
                2 => 19.0,
                _ => 16.0,
            };
            ui.label(inline(ui, text, |t| t.size(size).strong()));
            ui.add_space(2.0);
        }
        Block::Paragraph(text) => {
            ui.label(inline(ui, text, |t| t));
            ui.add_space(6.0);
        }
        Block::List {
            ordered,
            start,
            items,
        } => {
            for (i, item) in items.iter().enumerate() {
                ui.horizontal_top(|ui| {
                    let mark = if *ordered {
                        format!("{}.", *start as usize + i)
                    } else {
                        "•".to_owned()
                    };
                    ui.add_sized([22.0, 0.0], egui::Label::new(mark));
                    ui.label(inline(ui, item, |t| t));
                });
            }
            ui.add_space(6.0);
        }
        Block::Table {
            header,
            align,
            rows,
        } => {
            table(ui, header, align, rows);
            ui.add_space(8.0);
        }
        Block::Image { caption, path } => {
            let scene = scenes.iter().find(|(p, _)| p == path).map(|(_, s)| s);
            image(ui, path, scene, textures);
            let caption = format!("*Figure {figure}:* {caption}");
            ui.label(inline(ui, &caption, |t| t.small().italics()));
            *figure += 1;
            ui.add_space(8.0);
        }
        Block::Callout(text) => {
            callout(ui, text);
            ui.add_space(8.0);
        }
        Block::Code(lines) => {
            egui::Frame::new()
                .fill(ui.visuals().code_bg_color)
                .inner_margin(8.0)
                .corner_radius(4.0)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new(lines.join("\n")).monospace());
                });
            ui.add_space(8.0);
        }
    }
}

/// `text` with the characters the UI fonts lack replaced by ones they have: `→` by `›`, a run
/// of superscripts with `⁻` or `ᵏ` by `^` and plain characters (`cm⁻¹` → `cm^-1`), `ₖ` by `_k`.
pub fn screen_text(text: &str) -> String {
    const SUPER: &str = "⁰¹²³⁴⁵⁶⁷⁸⁹⁻ᵏ";
    const PLAIN: &str = "0123456789-k";
    let plain = |c: char| {
        SUPER
            .chars()
            .position(|s| s == c)
            .and_then(|i| PLAIN.chars().nth(i))
    };
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let run = chars[i..]
            .iter()
            .take_while(|c| plain(**c).is_some())
            .count();
        if run > 0 && chars[i..i + run].iter().any(|c| matches!(c, '⁻' | 'ᵏ')) {
            out.push('^');
            out.extend(chars[i..i + run].iter().filter_map(|c| plain(*c)));
            i += run;
            continue;
        }
        match c {
            '→' => out.push('›'),
            'ₖ' => out.push_str("_k"),
            // Combining macron (X̄, R̄): the UI fonts have no glyph for it.
            '\u{304}' => out.push_str("bar"),
            c => out.push(c),
        }
        i += 1;
    }
    out
}

/// Inline markdown as a layout job; `style` adds the block's style to every run.
fn inline(ui: &Ui, md: &str, style: impl Fn(RichText) -> RichText) -> LayoutJob {
    let mut job = LayoutJob::default();
    for run in parse_inline(md) {
        let mut t = RichText::new(screen_text(&run.text));
        if run.code {
            t = t.code();
        } else {
            if run.bold {
                t = t.strong();
            }
            if run.italic {
                t = t.italics();
            }
        }
        style(t).append_to(&mut job, ui.style(), FontSelection::Default, Align::Center);
    }
    job
}

/// The largest cap `c` with `Σ min(w, c) <= total` (the widest columns wrap at `c`), at
/// most [`MAX_CELL_WIDTH`].
fn column_cap(natural: &[f32], total: f32) -> f32 {
    let mut sorted = natural.to_vec();
    sorted.sort_by(f32::total_cmp);
    let mut rest = total;
    for (i, w) in sorted.iter().enumerate() {
        let left = (sorted.len() - i) as f32;
        if w * left > rest {
            return (rest / left).clamp(40.0, MAX_CELL_WIDTH);
        }
        rest -= w;
    }
    MAX_CELL_WIDTH
}

/// A striped table; the widest columns wrap so that the table fits the text column,
/// right-aligned columns stay right-aligned.
fn table(ui: &mut Ui, header: &[String], align: &[ColumnAlign], rows: &[Vec<String>]) {
    let ncol = header.len();
    let layout = |ui: &Ui, text: &str, head: bool, wrap: f32| -> Arc<Galley> {
        let mut job = inline(ui, text, |t| if head { t.strong() } else { t });
        job.wrap.max_width = wrap;
        ui.painter().layout_job(job)
    };
    let grid = |wrap: &[f32]| {
        let head: Vec<Arc<Galley>> = header
            .iter()
            .zip(wrap)
            .map(|(h, w)| layout(ui, h, true, *w))
            .collect();
        let body: Vec<Vec<Arc<Galley>>> = rows
            .iter()
            .map(|r| {
                r.iter()
                    .zip(wrap)
                    .map(|(c, w)| layout(ui, c, false, *w))
                    .collect()
            })
            .collect();
        (head, body)
    };
    let (head, body) = grid(&vec![f32::INFINITY; ncol]);
    let mut natural = vec![0.0f32; ncol];
    for row in std::iter::once(&head).chain(&body) {
        for (w, g) in natural.iter_mut().zip(row) {
            *w = w.max(g.size().x);
        }
    }
    // Frame margins, grid spacing and a little slack.
    let total = ui.available_width() - 16.0 - 16.0 * ncol.saturating_sub(1) as f32 - 4.0;
    let cap = column_cap(&natural, total);
    let (head, body) = if natural.iter().any(|w| *w > cap) {
        grid(&vec![cap; ncol])
    } else {
        (head, body)
    };
    let mut widths = vec![0.0f32; ncol];
    for row in std::iter::once(&head).chain(&body) {
        for (w, g) in widths.iter_mut().zip(row) {
            *w = w.max(g.size().x);
        }
    }
    let text_color = ui.visuals().text_color();
    let cell = |ui: &mut Ui, g: &Arc<Galley>, col: usize| {
        let (rect, _) = ui.allocate_exact_size(vec2(widths[col], g.size().y), Sense::hover());
        let x = match align.get(col) {
            Some(ColumnAlign::Right) => rect.right() - g.size().x,
            Some(ColumnAlign::Center) => rect.center().x - g.size().x / 2.0,
            _ => rect.left(),
        };
        ui.painter()
            .galley(egui::pos2(x, rect.top()), g.clone(), text_color);
    };
    egui::Frame::new()
        .stroke(ui.visuals().widgets.noninteractive.bg_stroke)
        .inner_margin(4.0)
        .corner_radius(3.0)
        .show(ui, |ui| {
            egui::ScrollArea::horizontal()
                .id_salt(ui.next_auto_id())
                .auto_shrink([true, true])
                .show(ui, |ui| {
                    egui::Grid::new(ui.next_auto_id())
                        .striped(true)
                        .spacing([16.0, 4.0])
                        .show(ui, |ui| {
                            for row in std::iter::once(&head).chain(&body) {
                                for (c, g) in row.iter().enumerate() {
                                    cell(ui, g, c);
                                }
                                ui.end_row();
                            }
                        });
                });
        });
}

/// A tinted box with an accent bar on the left.
fn callout(ui: &mut Ui, text: &str) {
    let accent = ui.visuals().selection.bg_fill;
    let r = egui::Frame::new()
        .fill(accent.gamma_multiply(0.18))
        .inner_margin(egui::Margin {
            left: 14,
            right: 10,
            top: 8,
            bottom: 8,
        })
        .corner_radius(4.0)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(inline(ui, text, |t| t));
        });
    let rect = r.response.rect;
    ui.painter().rect_filled(
        egui::Rect::from_min_size(rect.min, vec2(4.0, rect.height())),
        egui::CornerRadius {
            nw: 4,
            sw: 4,
            ne: 0,
            se: 0,
        },
        accent,
    );
}

/// A figure at the width of the text column (at most [`MAX_FIGURE_WIDTH`]), aspect kept,
/// rendered from its scene at the screen's pixel density; a placeholder if there is no scene.
fn image(
    ui: &mut Ui,
    path: &str,
    scene: Option<&Scene>,
    textures: &mut HashMap<String, (u32, TextureHandle)>,
) {
    let width = ui.available_width().clamp(50.0, MAX_FIGURE_WIDTH);
    let texture = scene.and_then(|scene| {
        if scene.width_pt <= 0.0 || scene.height_pt <= 0.0 {
            return None;
        }
        let px = (width * ui.ctx().pixels_per_point()).round().max(1.0) as u32;
        if let Some((w, t)) = textures.get(path)
            && *w == px
        {
            return Some(t.clone());
        }
        let dpi = px as f64 / scene.width_pt * 72.0;
        let img =
            novaplot_render::render_rgba(scene, dpi, Some(novaplot_render::peniko::Color::WHITE))
                .ok()?;
        let color = egui::ColorImage::from_rgba_unmultiplied(
            [img.width() as usize, img.height() as usize],
            img.data(),
        );
        let t = ui
            .ctx()
            .load_texture(format!("guide:{path}"), color, Default::default());
        textures.insert(path.to_owned(), (px, t.clone()));
        Some(t)
    });
    match (texture, scene) {
        (Some(t), Some(scene)) => {
            let h = width * (scene.height_pt / scene.width_pt) as f32;
            ui.add(egui::Image::new(&t).fit_to_exact_size(vec2(width, h)));
        }
        _ => {
            egui::Frame::new()
                .stroke(ui.visuals().widgets.noninteractive.bg_stroke)
                .fill(ui.visuals().faint_bg_color)
                .inner_margin(16.0)
                .show(ui, |ui| {
                    ui.set_width(width - 32.0);
                    ui.label(
                        RichText::new(format!("Figure not available: {path}"))
                            .weak()
                            .color(Color32::GRAY),
                    );
                });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every example has exactly one page, in the order of `examples()`, under its chapter;
    /// pages without an example (introductions) are allowed.
    #[test]
    fn guide_pages_match_examples() {
        let pages = split_pages(GUIDE_MD);
        assert!(pages.iter().any(|p| p.example.is_none()), "introduction");
        let ids: Vec<&str> = pages.iter().filter_map(|p| p.example).collect();
        let all = examples::examples();
        let expected: Vec<&str> = all
            .iter()
            .map(|e| e.id)
            .filter(|id| ids.contains(id))
            .collect();
        assert_eq!(ids, expected, "page order");
        for p in pages.iter().filter(|p| p.example.is_some()) {
            let ex = examples::example(p.example.unwrap()).unwrap();
            assert_eq!(p.chapter, ex.category, "{}", p.title);
            assert!(examples::CHAPTERS.contains(&p.chapter.as_str()));
        }
        // Every example with a figure in the guide has a page.
        for e in &all {
            if GUIDE_MD.contains(&format!("(fig/{}.png)", e.id)) {
                assert!(ids.contains(&e.id), "{} has no page", e.id);
            }
        }
        // Figures are numbered through the whole guide.
        let total: usize = pages.iter().map(|p| p.figures().len()).sum();
        let last = pages.last().unwrap();
        assert_eq!(last.first_figure + last.figures().len(), total + 1);
    }

    #[test]
    fn widest_columns_are_capped_to_fit() {
        // Fits as is: no cap below the maximum.
        assert_eq!(column_cap(&[50.0, 60.0], 500.0), MAX_CELL_WIDTH);
        // 100 + 2·c = 500 → c = 200.
        assert_eq!(column_cap(&[100.0, 600.0, 900.0], 500.0), 200.0);
        // Never narrower than 40.
        assert_eq!(column_cap(&[500.0, 500.0], 20.0), 40.0);
    }

    #[test]
    fn split_handles_any_chapters_and_code() {
        let md = "# A\nintro\n## P1\ntext\n```\n# not a chapter\n## nor a page\n```\n# B\n## P2\n";
        let pages = split_pages(md);
        let titles: Vec<(&str, &str, bool)> = pages
            .iter()
            .map(|p| (p.chapter.as_str(), p.title.as_str(), p.chapter_intro))
            .collect();
        assert_eq!(
            titles,
            [
                ("A", "A", true),
                ("A", "P1", false),
                ("B", "B", true),
                ("B", "P2", false)
            ]
        );
        assert!(pages[1].body.contains("# not a chapter"));
        assert!(split_pages("").is_empty());
    }

    /// Every figure link on every page resolves to a scene of the page's example.
    #[test]
    fn every_figure_has_a_scene() {
        for p in split_pages(GUIDE_MD) {
            let figures = p.figures();
            if figures.is_empty() {
                continue;
            }
            let id = p
                .example
                .unwrap_or_else(|| panic!("page {} has figures but no example", p.title));
            let scenes = examples::example_scenes(id);
            for f in figures {
                assert!(
                    scenes.iter().any(|(path, _)| *path == f),
                    "{}: no scene for {f}",
                    p.title
                );
            }
        }
    }

    /// Runs the guide view headless on a page with every construct (and on every page of
    /// the guide without figures, for speed), so nothing panics.
    #[test]
    fn guide_view_draws_every_construct() {
        let md = "# Chapter\nIntro **bold** *it* `code`.\n## Page\n### Sub\nPara *a* **b** `c`\n\n\
                  - one\n- two **x**\n\n1. first\n2. second\n\n\
                  | A | B | C |\n|---|---:|:-:|\n| **a** | `1` | x |\n| b |\n\n\
                  ![Missing figure](fig/none.png)\n\n> **Menu coming:** soon\n> later.\n\n\
                  ```\ncode line\n```\n| lonely |\n";
        let ctx = egui::Context::default();
        let mut state = GuideState {
            pages: split_pages(md),
            ..GuideState::default()
        };
        let mut guide = GuideState::default();
        let n = guide.pages().len();
        for i in 0..state.pages.len() {
            state.select(i);
            frame(&ctx, &mut state);
        }
        // The real guide's pages (figures are skipped: the scenes are tested above).
        for i in 0..n {
            guide.pages[i].example = None;
            guide.select(i);
            frame(&ctx, &mut guide);
        }
    }

    fn frame(ctx: &egui::Context, state: &mut GuideState) {
        let mut out = ctx.run_ui(Default::default(), |ui| {
            show(ui, state);
        });
        out.textures_delta.clear();
    }

    fn assert_ui_glyphs(text: &str) {
        let ctx = egui::Context::default();
        crate::icons::install(&ctx);
        let mut out = ctx.run_ui(Default::default(), |_| {});
        out.textures_delta.clear();
        let mut chars: Vec<char> = text.chars().collect();
        chars.sort_unstable();
        chars.dedup();
        let missing: String = chars
            .into_iter()
            .filter(|c| !c.is_control())
            .filter(|c| {
                let s = c.to_string();
                !ctx.fonts_mut(|f| f.has_glyphs(&egui::FontId::proportional(16.0), &s))
            })
            .collect();
        assert!(missing.is_empty(), "no glyph for {missing:?}");
    }

    #[test]
    fn platform_checks_scientific_ui_glyphs() {
        assert_ui_glyphs("µ°θφχÅ");
    }

    /// Every character of the guide (after [`screen_text`]) is in the UI fonts.
    #[test]
    fn guide_characters_have_glyphs() {
        assert_ui_glyphs(&screen_text(GUIDE_MD));
        assert_eq!(
            screen_text("cm⁻¹, 8·10⁻⁵, x², cₖ·xᵏ, A → B"),
            "cm^-1, 8·10^-5, x², c_k·x^k, A › B"
        );
    }

    /// A page with an example draws its figure live from the scene into a cached texture.
    #[test]
    fn figures_are_rendered_and_cached() {
        let ctx = egui::Context::default();
        let mut state = GuideState::default();
        assert!(state.select_example("normalize"));
        assert!(!state.select_example("nope"));
        for _ in 0..2 {
            frame(&ctx, &mut state);
        }
        assert_eq!(state.textures.len(), 1, "{state:?}");
    }

    #[test]
    fn workspace_chapter_pages_exist_and_offer_open_example() {
        let mut state = GuideState::default();
        let titles: Vec<String> = state
            .pages()
            .iter()
            .filter(|p| p.chapter == examples::WORKSPACE_CHAPTER)
            .map(|p| p.title.clone())
            .collect();
        assert_eq!(
            titles,
            [
                "Workspace",
                "Canvas workspace",
                "Project explorer",
                "Notes",
                "Linked copies across folders",
            ]
        );
        assert!(state.select_example("canvas-workspace"));
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(Default::default(), |ui| {
            show(ui, &mut state);
        });
        out.textures_delta.clear();
        let mut pos = None;
        for shape in &out.shapes {
            if let egui::epaint::Shape::Text(t) = &shape.shape
                && t.galley.text().contains("Open example")
            {
                pos = Some(shape.shape.visual_bounding_rect().center());
            }
        }
        let pos = pos.expect("Open example button on workspace page");
        let input = egui::RawInput {
            events: vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            ..Default::default()
        };
        let mut emitted = None;
        let mut out = ctx.run_ui(input, |ui| {
            emitted = show(ui, &mut state);
        });
        out.textures_delta.clear();
        assert_eq!(
            emitted,
            Some(GuideEvent::OpenExample(
                examples::WORKSPACE_EXAMPLE_ID.to_owned()
            ))
        );
    }
}
