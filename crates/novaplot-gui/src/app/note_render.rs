//! Note layout and hit testing share the parser's source slices.
use super::*;
use egui::Color32;
use novaplot_text::note::{self, Align, Block, Inline, Kind};

#[derive(Clone, Debug)]
pub(super) enum Hit {
    Open(String),
    Toggle(usize),
    Edit(usize),
}

/// Closest source position to the pointer in the layout actually drawn this pass.
#[derive(Default)]
pub(super) struct NotePointer {
    pos: Option<egui::Pos2>,
    distance: f32,
    pub at: usize,
    pub base: usize,
    read_only: bool,
}

impl NotePointer {
    pub(super) fn read_only() -> Self {
        Self {
            read_only: true,
            ..Default::default()
        }
    }

    pub(super) fn new(ui: &Ui) -> Self {
        let transform = ui
            .ctx()
            .layer_transform_from_global(ui.layer_id())
            .unwrap_or_default();
        Self {
            pos: ui
                .input(|i| i.pointer.interact_pos())
                .map(|p| transform * p),
            distance: f32::INFINITY,
            ..Default::default()
        }
    }

    pub(super) fn observe(&mut self, rect: egui::Rect, offset: impl FnOnce(egui::Pos2) -> usize) {
        if let Some(p) = self.pos {
            let d = rect.distance_sq_to_pos(p);
            if d <= self.distance {
                self.distance = d;
                self.at = self.base + offset(p);
            }
        }
    }

    pub(super) fn drag(&self, ui: &Ui, id: Id, inside: bool) -> Option<(usize, usize)> {
        let key = id.with("drag anchor");
        if egui::DragAndDrop::has_any_payload(ui.ctx()) {
            ui.ctx().data_mut(|d| d.remove::<usize>(key));
            return None;
        }
        let pointer = ui.input(|i| i.pointer.clone());
        if pointer.primary_pressed() {
            ui.ctx().data_mut(|d| {
                d.remove::<usize>(key);
                if inside {
                    d.insert_temp(key, self.at);
                }
            });
        }
        let anchor = ui.ctx().data(|d| d.get_temp::<usize>(key));
        if pointer.primary_released() {
            ui.ctx().data_mut(|d| d.remove::<usize>(key));
        }
        anchor
            .filter(|a| *a != self.at && pointer.is_decidedly_dragging())
            .map(|a| (a, self.at))
    }
}

impl Viewer<'_> {
    pub(super) fn note_contents(
        &self,
        ui: &mut Ui,
        text: &str,
        scale: f32,
        editing: bool,
        pointer: &mut NotePointer,
    ) -> Option<Hit> {
        let tokens = crate::theme::tokens(ui.ctx());
        let mut hit = None;
        let base = self.prefs.note_font_size.clamp(6.0, 48.0) as f32 * scale;
        let margin = (8.0 * scale).round() as i8;
        egui::Frame::new()
            .inner_margin(egui::Margin::same(margin))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing *= scale;
                ui.spacing_mut().interact_size *= scale;
                if text.trim().is_empty() && !editing {
                    ui.add(
                        egui::Label::new(
                            RichText::new(if pointer.read_only {
                                "Empty note."
                            } else {
                                "Empty note. Click to write."
                            })
                            .size(base)
                            .color(tokens.muted),
                        )
                        .selectable(false),
                    );
                }
                for block in note::blocks(text) {
                    if let Some(h) = self.note_block(ui, text, block, base, editing, pointer) {
                        hit = Some(h);
                    }
                }
            });
        hit
    }

    fn note_block(
        &self,
        ui: &mut Ui,
        text: &str,
        block: Block<'_>,
        base: f32,
        editing: bool,
        pointer: &mut NotePointer,
    ) -> Option<Hit> {
        let tokens = crate::theme::tokens(ui.ctx());
        let mut hit = None;
        let mut size = base;
        let mut strong = false;
        match block.kind {
            Kind::Blank => {
                pointer.observe(
                    egui::Rect::from_min_size(
                        ui.next_widget_position(),
                        egui::vec2(ui.available_width(), base * 0.4),
                    ),
                    |_| block.range.start,
                );
                ui.add_space(base * 0.4);
                return None;
            }
            Kind::Rule => {
                let r = ui.separator();
                pointer.observe(r.rect, |_| block.range.start);
                return None;
            }
            Kind::Code => {
                let (origin, galley, r) = egui::Label::new(
                    RichText::new(block.body)
                        .size(base)
                        .monospace()
                        .background_color(tokens.raised),
                )
                .selectable(false)
                .sense(egui::Sense::click())
                .layout_in_ui(ui);
                let offset = note::source_range(text, block.body).start;
                pointer.observe(r.rect, |p| {
                    offset
                        + note_editor::byte_at(
                            block.body,
                            galley.cursor_from_pos(p - origin).index.0,
                        )
                });
                ui.painter().galley(origin, galley, tokens.text);
                return r
                    .clicked()
                    .then(|| Hit::Edit(note::source_range(text, block.body).start));
            }
            Kind::Equation => {
                let r = ui
                    .vertical_centered(|ui| {
                        super::note_math::equation(
                            ui,
                            block.body,
                            &text[block.range.clone()],
                            base,
                            tokens.text,
                        )
                    })
                    .inner;
                pointer.observe(r.rect, |p| {
                    if p.x < r.rect.center().x {
                        block.range.start
                    } else {
                        block.range.end
                    }
                });
                return r.clicked().then_some(Hit::Edit(block.range.start));
            }
            Kind::Heading(n) => {
                size *= [1.6, 1.35, 1.18, 1.1, 1.05, 1.0][n - 1];
                strong = true;
            }
            Kind::Table => {
                egui::Grid::new(ui.next_auto_id())
                    .striped(true)
                    .show(ui, |ui| {
                        for (n, row) in block.body.lines().enumerate().filter(|(i, _)| *i != 1) {
                            for cell in note::cells(row) {
                                ui.horizontal_wrapped(|ui| {
                                    if let Some(h) = self.note_inline(
                                        ui,
                                        text,
                                        cell,
                                        (base, n == 0),
                                        editing,
                                        pointer,
                                    ) {
                                        hit = Some(h);
                                    }
                                });
                            }
                            ui.end_row();
                        }
                    });
                return hit;
            }
            _ => {}
        }
        let row = ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            match block.kind {
                Kind::Task(marker, indent, checked) => {
                    ui.add_space(indent as f32 * base * 0.5);
                    let mut value = checked;
                    let checkbox = ui
                        .add_enabled(!pointer.read_only, egui::Checkbox::without_text(&mut value));
                    #[cfg(test)]
                    if ui.is_visible() {
                        let screen = ui
                            .ctx()
                            .layer_transform_to_global(ui.layer_id())
                            .unwrap_or_default()
                            * checkbox.rect;
                        ui.ctx().data_mut(|d| {
                            d.insert_temp(Id::new(("note task rect", block.range.start)), screen)
                        });
                    }
                    if checkbox.changed() {
                        hit = Some(Hit::Toggle(note::source_range(text, marker).start + 1));
                    }
                }
                Kind::Item(marker, indent) => {
                    ui.add_space(indent as f32 * base * 0.5);
                    let mark = if matches!(marker, "-" | "+" | "*") {
                        "•"
                    } else {
                        marker
                    };
                    ui.label(RichText::new(format!("{mark}  ")).size(size));
                }
                Kind::Quote => ui.add_space(base * 0.8),
                _ => {}
            }
            let h = if block.align == Align::Left {
                self.note_inline(ui, text, block.body, (size, strong), editing, pointer)
            } else {
                ui.vertical(|ui| {
                    self.aligned_lines(ui, text, &block, (size, strong), editing, pointer)
                })
                .inner
            };
            if h.is_some() {
                hit = h;
            }
        });
        if block.kind == Kind::Quote {
            ui.painter().line_segment(
                [
                    row.response.rect.left_top(),
                    row.response.rect.left_bottom(),
                ],
                egui::Stroke::new(base * 0.15, tokens.border),
            );
        }
        hit
    }

    fn note_inline(
        &self,
        ui: &mut Ui,
        text: &str,
        line: &str,
        (base, strong): (f32, bool),
        editing: bool,
        pointer: &mut NotePointer,
    ) -> Option<Hit> {
        self.note_runs(ui, text, note::runs(line), (base, strong), editing, pointer)
    }

    fn aligned_lines<'a>(
        &self,
        ui: &mut Ui,
        text: &str,
        block: &Block<'a>,
        font: (f32, bool),
        editing: bool,
        pointer: &mut NotePointer,
    ) -> Option<Hit> {
        let width = ui.available_width();
        let mut row = Vec::new();
        let mut used = 0.0;
        let mut hit = None;
        let mut paint = |ui: &mut Ui, row: &mut Vec<note::Run<'_>>, used: f32| {
            ui.horizontal_wrapped(|ui| {
                let spare = (width - used).max(0.0);
                ui.add_space(if block.align == Align::Center {
                    spare / 2.0
                } else {
                    spare
                });
                if let Some(h) = self.note_runs(ui, text, row.drain(..), font, editing, pointer) {
                    hit = Some(h);
                }
            });
        };
        ui.spacing_mut().item_spacing.y = 0.0;
        for line in block.body.lines() {
            for run in note::runs(line) {
                let mut add = |piece: note::Run<'a>| {
                    let mut measure = ui.new_child(
                        egui::UiBuilder::new()
                            .invisible()
                            .layout(egui::Layout::left_to_right(egui::Align::Center)),
                    );
                    self.note_runs(
                        &mut measure,
                        text,
                        std::iter::once(piece.clone()),
                        font,
                        editing,
                        &mut Default::default(),
                    );
                    let w = measure.min_size().x;
                    if !row.is_empty() && used + w > width {
                        paint(ui, &mut row, used);
                        used = 0.0;
                    }
                    used += w;
                    row.push(piece);
                };
                if matches!(run.kind, Inline::Text | Inline::Code) {
                    for word in run.text.split_inclusive(char::is_whitespace) {
                        add(note::Run {
                            text: word,
                            ..run.clone()
                        });
                    }
                } else {
                    add(run);
                }
            }
            if !row.is_empty() {
                paint(ui, &mut row, used);
                used = 0.0;
            }
        }
        hit
    }

    fn note_runs<'a>(
        &self,
        ui: &mut Ui,
        text: &str,
        runs: impl IntoIterator<Item = note::Run<'a>>,
        (base, strong): (f32, bool),
        editing: bool,
        pointer: &mut NotePointer,
    ) -> Option<Hit> {
        let tokens = crate::theme::tokens(ui.ctx());
        let mut hit = None;
        for run in runs {
            let size = base * run.style.size.unwrap_or(1.0).clamp(0.25, 8.0);
            let ink = run
                .style
                .color
                .and_then(|v| Color32::from_hex(v).ok())
                .unwrap_or(tokens.text);
            let mut rich = RichText::new(run.text).size(size).color(ink);
            if strong || run.style.bold {
                rich = rich.strong();
            }
            if run.style.italic {
                rich = rich.italics();
            }
            if run.style.strike {
                rich = rich.strikethrough();
            }
            if let Some(bg) = run.style.bg.and_then(|v| Color32::from_hex(v).ok()) {
                rich = rich.background_color(bg);
            }
            let follow = !editing || ui.input(|i| i.modifiers.command || i.modifiers.ctrl);
            let r = match run.kind {
                Inline::Document(name) => {
                    use novaplot_session::DocRef;
                    let doc = self.project.find_by_name(name);
                    let icon = match doc {
                        Some(DocRef::Graph(_)) => crate::icons::IC_GRAPH,
                        Some(DocRef::Sheet(_)) => crate::icons::IC_WORKBOOK,
                        Some(DocRef::Note(_)) => crate::icons::IC_NOTE,
                        None => crate::icons::IC_LINK,
                    };
                    ui.add(
                        egui::Label::new(RichText::new(icon).size(size).color(tokens.link))
                            .selectable(false),
                    );
                    if doc.is_none() {
                        rich = rich.strikethrough();
                    }
                    let r = ui.link(rich.color(tokens.link)).on_hover_ui(|ui| {
                        ui.label(name);
                        match doc {
                            Some(DocRef::Note(n)) => {
                                ui.label(self.project.notes[n].text.lines().next().unwrap_or(""));
                            }
                            Some(DocRef::Sheet(i)) => {
                                let w = &self.project.workbooks[i];
                                ui.label(format!(
                                    "{} rows × {} columns",
                                    w.rows(),
                                    w.columns.len()
                                ));
                            }
                            Some(DocRef::Graph(i)) => {
                                if let Some((texture, size)) =
                                    super::canvas_overview::graph_thumbnail(
                                        ui.ctx(),
                                        self.project,
                                        &self.project.graphs[i],
                                        i,
                                        self.revision,
                                    )
                                {
                                    ui.image((
                                        texture.id(),
                                        size * (200.0 / size.x.max(size.y).max(1.0)),
                                    ));
                                }
                            }
                            None => {
                                ui.label(format!("There is no document named {name}."));
                            }
                        }
                    });
                    if r.clicked() && follow {
                        hit = Some(Hit::Open(name.to_owned()));
                        continue;
                    }
                    r
                }
                Inline::Url(url) if follow => ui.hyperlink_to(rich.color(tokens.link), url),
                Inline::Equation => super::note_math::equation(ui, run.text, run.source, size, ink),
                _ => {
                    if run.kind == Inline::Code {
                        rich = rich.monospace().background_color(tokens.raised);
                    }
                    let (origin, galley, r) = egui::Label::new(rich)
                        .selectable(false)
                        .sense(egui::Sense::click())
                        .layout_in_ui(ui);
                    ui.painter().galley(origin, galley.clone(), ink);
                    pointer.observe(r.rect, |p| {
                        note::source_range(text, run.text).start
                            + note_editor::byte_at(
                                run.text,
                                galley.cursor_from_pos(p - origin).index.0,
                            )
                    });
                    if r.clicked()
                        && let Some(p) = r.interact_pointer_pos()
                    {
                        let at = galley.cursor_from_pos(p - origin).index.0;
                        let offset = run
                            .text
                            .char_indices()
                            .nth(at)
                            .map_or(run.text.len(), |(i, _)| i);
                        hit = Some(Hit::Edit(note::source_range(text, run.text).start + offset));
                    }
                    continue;
                }
            };
            pointer.observe(r.rect, |p| {
                let range = note::source_range(text, run.source);
                if p.x < r.rect.center().x {
                    range.start
                } else {
                    range.end
                }
            });
            if r.clicked() {
                hit = Some(Hit::Edit(note::source_range(text, run.text).start));
            }
        }
        hit
    }
}
