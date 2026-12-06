//! Export dialogs: "Export graph…", "Export all graphs…", "Send graphs to PowerPoint/Word…"
//! and "Export sheet…".
//!
//! The dialogs only collect the choice; the app asks for the file or folder and runs the
//! session operation ([`Session::export_graph_sized`], [`Session::export_all`],
//! [`Session::send_to_office`], [`Session::export_sheet`]), so GUI and AI clients share it.
//!
//! [`Session::export_graph_sized`]: novaplot_session::Session::export_graph_sized
//! [`Session::export_all`]: novaplot_session::Session::export_all
//! [`Session::send_to_office`]: novaplot_session::Session::send_to_office
//! [`Session::export_sheet`]: novaplot_session::Session::export_sheet
//!
//! Beside the graph options the dialog shows a preview of the result, rendered by the export
//! itself whenever an option changes, with its pixel size and PNG file size or its page size.
//! The options are remembered in the preferences under [`OPTIONS_ID`].

use std::sync::atomic::{AtomicUsize, Ordering};

use egui::{ColorImage, Id, RichText, TextureHandle, TextureOptions};
use serde_json::{Value as Json, json};

use crate::dialog_keys::{DialogKeys, first_field};

use novaplot_io::JsonLayout;
use novaplot_session::{DataFormat, ExportFormat, ExportSize, OfficeKind, Project, Session};

/// Key of the dialog's options in the preferences' remembered options.
pub const OPTIONS_ID: &str = "file.export";

/// Width of the preview area in points.
const PREVIEW_W: f32 = 260.0;

/// Height of the preview area in points.
const PREVIEW_H: f32 = 200.0;

/// Longest side of the preview image in pixels (twice the area, for sharp HiDPI screens).
const PREVIEW_PX: u32 = 520;

/// Graph formats offered, in menu order: (label, tooltip, extension).
pub const GRAPH_FORMATS: [(&str, &str, &str); 5] = [
    (
        "PDF (vector)",
        "For documents, printing and LaTeX (pdflatex). Fonts and lines stay sharp at any zoom.",
        "pdf",
    ),
    (
        "SVG (vector)",
        "For web pages and for editing in Inkscape or Illustrator.",
        "svg",
    ),
    (
        "EPS (vector)",
        "Encapsulated PostScript, for LaTeX with dvips and journals that ask for EPS.",
        "eps",
    ),
    (
        "EMF (vector)",
        "Enhanced Metafile, for Word and PowerPoint on Windows: stays vector and can be ungrouped there.",
        "emf",
    ),
    (
        "PNG (image)",
        "Raster image at the chosen resolution, for slides, chat and the web.",
        "png",
    ),
];

/// Data formats offered by "Export sheet…": (label, extension, format).
pub const DATA_FORMATS: [(&str, &str, DataFormat); 8] = [
    (
        "CSV (comma-separated)",
        "csv",
        DataFormat::Csv { delimiter: b',' },
    ),
    (
        "Tab-separated text",
        "tsv",
        DataFormat::Csv { delimiter: b'\t' },
    ),
    ("Excel workbook (all sheets)", "xlsx", DataFormat::Xlsx),
    ("Parquet", "parquet", DataFormat::Parquet),
    ("Arrow / Feather", "feather", DataFormat::Arrow),
    (
        "JSON (one object per row)",
        "json",
        DataFormat::Json(JsonLayout::Records),
    ),
    (
        "JSON (one array per column)",
        "json",
        DataFormat::Json(JsonLayout::Columns),
    ),
    (
        "NDJSON (one row per line)",
        "ndjson",
        DataFormat::Json(JsonLayout::Lines),
    ),
];

/// Points per centimetre.
const PT_PER_CM: f64 = 72.0 / 2.54;

/// What the dialog exports.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ExportMode {
    /// One graph to one file.
    #[default]
    Graph,
    /// Several graphs into a folder.
    All,
    /// Graphs into a PowerPoint or Word file.
    Office(OfficeKind),
    /// The active sheet as a data file.
    Data,
}

/// What the user chose; the app asks for the file or folder and runs it.
#[derive(Debug, Clone, PartialEq)]
pub enum ExportRequest {
    /// Export graph `graph` as `format` at `size`.
    Graph {
        /// Graph index.
        graph: usize,
        /// File format.
        format: ExportFormat,
        /// Figure size.
        size: ExportSize,
    },
    /// Export `graphs` into a folder.
    All {
        /// Graph indices.
        graphs: Vec<usize>,
        /// File format.
        format: ExportFormat,
        /// Figure size.
        size: ExportSize,
        /// File name pattern with `{graph}` and `{n}`.
        pattern: String,
    },
    /// Write `graphs` into a PowerPoint or Word file.
    Office {
        /// Graph indices.
        graphs: Vec<usize>,
        /// PowerPoint or Word.
        kind: OfficeKind,
    },
    /// Export sheet `book` as `format`.
    Data {
        /// Sheet index.
        book: usize,
        /// File format.
        format: DataFormat,
        /// Suggested file extension.
        extension: &'static str,
    },
}

/// State of the export dialog.
#[derive(Debug)]
pub struct ExportDialog {
    /// Whether the dialog is shown.
    pub open: bool,
    /// What is exported.
    pub mode: ExportMode,
    /// Graph of [`ExportMode::Graph`] (the active graph for Office).
    pub graph: usize,
    /// Graphs ticked for [`ExportMode::All`] and Office.
    pub chosen: Vec<bool>,
    /// Office: all graphs (`true`) or only [`Self::graph`].
    pub all_graphs: bool,
    /// Sheet of [`ExportMode::Data`].
    pub book: usize,
    /// Index into [`GRAPH_FORMATS`].
    pub format: usize,
    /// Index into [`DATA_FORMATS`].
    pub data_format: usize,
    /// `false` = page size, `true` = [`Self::width`].
    pub set_width: bool,
    /// Figure width in [`Self::inch`] units.
    pub width: f64,
    /// Width in inches instead of centimetres.
    pub inch: bool,
    /// Scale text and lines with the figure.
    pub scale_elements: bool,
    /// PNG resolution.
    pub dpi: f64,
    /// PNG without page background.
    pub transparent: bool,
    /// File name pattern for [`ExportMode::All`].
    pub pattern: String,
    /// Error of the last attempt, shown in the dialog.
    pub error: Option<String>,
    /// The rendered preview.
    preview: Preview,
    /// A preview failure the window has not reported yet.
    preview_failure: Option<String>,
    /// Whether the remembered options were read from the preferences.
    restored: bool,
}

/// What the preview shows: graph, format and size.
#[derive(Debug, Clone, Copy, PartialEq)]
struct PreviewKey {
    graph: usize,
    format: ExportFormat,
    size: ExportSize,
}

/// The preview of the export dialog, rendered again only when its [`PreviewKey`] changes.
#[derive(Default)]
struct Preview {
    /// What was rendered last (also after a failure, so it is not tried on every frame).
    key: Option<PreviewKey>,
    /// The picture, scaled to fit.
    texture: Option<TextureHandle>,
    /// Pixel size of the rendered image.
    px: [u32; 2],
    /// Size of the encoded PNG file in bytes; `None` for vector formats.
    bytes: Option<usize>,
    /// Whether the last render failed and [`ExportDialog::error`] holds its message.
    failed: bool,
    /// Number of renders so far (tests check that idle frames do not render).
    renders: usize,
}

impl std::fmt::Debug for Preview {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Preview")
            .field("key", &self.key)
            .field("px", &self.px)
            .field("bytes", &self.bytes)
            .field("failed", &self.failed)
            .field("renders", &self.renders)
            .finish_non_exhaustive()
    }
}

impl Default for ExportDialog {
    fn default() -> Self {
        Self {
            open: false,
            mode: ExportMode::Graph,
            graph: 0,
            chosen: Vec::new(),
            all_graphs: false,
            book: 0,
            format: 0,
            data_format: 0,
            set_width: false,
            width: 8.5,
            inch: false,
            scale_elements: false,
            dpi: 300.0,
            transparent: false,
            pattern: "{graph}".into(),
            error: None,
            preview: Preview::default(),
            preview_failure: None,
            restored: false,
        }
    }
}

impl ExportDialog {
    /// Opens the dialog in `mode` for graph `graph` (or sheet `book` in data mode), keeping
    /// the last format and size.
    pub fn open(&mut self, project: &Project, mode: ExportMode, graph: usize, book: usize) {
        self.mode = mode;
        self.graph = graph;
        self.book = book;
        self.chosen = vec![true; project.graphs.len()];
        self.all_graphs = project.graphs.len() > 1;
        self.error = None;
        // The graph may have changed since the dialog was last open.
        self.preview.key = None;
        self.preview.failed = false;
        self.preview_failure = None;
        self.open = true;
    }

    /// The options to remember: format, size, resolution and file names.
    pub fn options(&self) -> Json {
        json!({
            "format": GRAPH_FORMATS[self.format.min(GRAPH_FORMATS.len() - 1)].2,
            "set_width": self.set_width,
            "width": self.width,
            "inch": self.inch,
            "scale_elements": self.scale_elements,
            "dpi": self.dpi,
            "transparent": self.transparent,
            "pattern": self.pattern,
            "data_format": DATA_FORMATS[self.data_format.min(DATA_FORMATS.len() - 1)].0,
        })
    }

    /// Takes over remembered `options` (see [`Self::options`]); unknown or missing entries
    /// keep their value.
    pub fn set_options(&mut self, options: &Json) {
        let str_of = |k: &str| options.get(k).and_then(Json::as_str);
        let bool_of = |k: &str| options.get(k).and_then(Json::as_bool);
        let num_of = |k: &str| {
            options
                .get(k)
                .and_then(Json::as_f64)
                .filter(|v| v.is_finite() && *v > 0.0)
        };
        if let Some(i) = str_of("format").and_then(|f| GRAPH_FORMATS.iter().position(|g| g.2 == f))
        {
            self.format = i;
        }
        if let Some(i) =
            str_of("data_format").and_then(|f| DATA_FORMATS.iter().position(|d| d.0 == f))
        {
            self.data_format = i;
        }
        if let Some(v) = bool_of("set_width") {
            self.set_width = v;
        }
        if let Some(v) = bool_of("inch") {
            self.inch = v;
        }
        if let Some(v) = bool_of("scale_elements") {
            self.scale_elements = v;
        }
        if let Some(v) = bool_of("transparent") {
            self.transparent = v;
        }
        if let Some(v) = num_of("width") {
            self.width = v.clamp(0.1, 500.0);
        }
        if let Some(v) = num_of("dpi") {
            self.dpi = v.clamp(36.0, 2400.0);
        }
        if let Some(p) = str_of("pattern").filter(|p| !p.is_empty()) {
            self.pattern = p.to_owned();
        }
    }

    /// The message of a preview that could not be rendered, once; the window reports it
    /// (the dialog shows it in its banner).
    pub fn take_preview_failure(&mut self) -> Option<String> {
        self.preview_failure.take()
    }

    /// How often the preview was rendered, and its pixel size and PNG file size.
    #[cfg(test)]
    pub(crate) fn preview_state(&self) -> (usize, [u32; 2], Option<usize>) {
        (self.preview.renders, self.preview.px, self.preview.bytes)
    }

    /// The chosen graph format.
    pub fn graph_format(&self) -> ExportFormat {
        let ext = GRAPH_FORMATS[self.format.min(GRAPH_FORMATS.len() - 1)].2;
        let mut f = ExportFormat::from_name(ext, self.dpi).expect("known format");
        if let ExportFormat::Png { transparent, .. } = &mut f {
            *transparent = self.transparent;
        }
        f
    }

    /// The chosen size.
    pub fn size(&self) -> ExportSize {
        if self.set_width {
            ExportSize::Width {
                width_pt: self.width * if self.inch { 72.0 } else { PT_PER_CM },
                scale_elements: self.scale_elements,
            }
        } else {
            ExportSize::Page
        }
    }

    /// The figure size in points that graph `graph` of `project` gets.
    fn result_size(&self, project: &Project, graph: usize) -> Option<(f64, f64)> {
        figure_size(project, graph, self.size())
    }

    /// The graph the preview shows: the dialog's graph, or the first ticked one of a batch.
    fn preview_graph(&self, project: &Project) -> Option<usize> {
        match self.mode {
            ExportMode::Graph => (self.graph < project.graphs.len()).then_some(self.graph),
            ExportMode::All => {
                (0..project.graphs.len()).find(|&i| self.chosen.get(i).copied().unwrap_or(true))
            }
            _ => None,
        }
    }

    /// Renders the preview again if graph, format or size changed since the last render, but
    /// not while a button is held (dragging a value), so it follows the options, not frames.
    fn update_preview(&mut self, ctx: &egui::Context, session: &Session) {
        let Some(graph) = self.preview_graph(&session.project) else {
            return;
        };
        let key = PreviewKey {
            graph,
            format: self.graph_format(),
            size: self.size(),
        };
        if self.preview.key == Some(key) || ctx.input(|i| i.pointer.any_down()) {
            return;
        }
        self.preview.key = Some(key);
        self.preview.renders += 1;
        match render_preview(session, key) {
            Ok(r) => {
                match &mut self.preview.texture {
                    Some(t) => t.set(r.image, TextureOptions::LINEAR),
                    None => {
                        self.preview.texture = Some(ctx.load_texture(
                            "export_preview",
                            r.image,
                            TextureOptions::LINEAR,
                        ))
                    }
                }
                self.preview.px = r.px;
                self.preview.bytes = r.bytes;
                if std::mem::take(&mut self.preview.failed) {
                    self.error = None;
                }
            }
            Err(e) => {
                self.preview.texture = None;
                self.preview.failed = true;
                self.error = Some(e.clone());
                self.preview_failure = Some(e);
            }
        }
    }

    /// The preview picture with the pixel size and PNG file size, or the page size.
    fn preview_ui(&mut self, ui: &mut egui::Ui, session: &Session) {
        self.update_preview(ui.ctx(), session);
        let project = &session.project;
        ui.vertical(|ui| {
            ui.set_width(PREVIEW_W);
            let name = self
                .preview_graph(project)
                .and_then(|g| project.graphs.get(g))
                .map_or("", |g| g.name.as_str());
            ui.label(RichText::new(format!("Preview · {name}")).strong());
            let (rect, response) =
                ui.allocate_exact_size(egui::vec2(PREVIEW_W, PREVIEW_H), egui::Sense::hover());
            ui.painter()
                .rect_filled(rect, 4.0, ui.visuals().extreme_bg_color);
            if let Some(t) = &self.preview.texture {
                let size = t.size_vec2();
                let s = (rect.width() / size.x).min(rect.height() / size.y);
                let fit = egui::Rect::from_center_size(rect.center(), size * s);
                ui.painter().image(
                    t.id(),
                    fit,
                    egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                    egui::Color32::WHITE,
                );
                response.on_hover_text("The figure as it is exported, scaled to fit.");
            } else {
                ui.painter().text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    "No preview",
                    egui::TextStyle::Body.resolve(ui.style()),
                    ui.visuals().weak_text_color(),
                );
            }
            if self.preview.texture.is_none() {
                return;
            }
            let Some(g) = self.preview_graph(project) else {
                return;
            };
            if let Some(bytes) = self.preview.bytes {
                let [w, h] = self.preview.px;
                ui.label(format!("{w} × {h} px"))
                    .on_hover_text("Pixel size of the exported image.");
                ui.label(format!("File size {}", file_size(bytes)))
                    .on_hover_text("Size of the PNG file as it is written.");
            }
            if let Some((w, h)) = self.result_size(project, g) {
                ui.label(
                    RichText::new(format!(
                        "Page {:.2} × {:.2} cm ({:.2} × {:.2} in)",
                        w / PT_PER_CM,
                        h / PT_PER_CM,
                        w / 72.0,
                        h / 72.0
                    ))
                    .weak(),
                );
            }
        });
    }

    /// The request for the current choice.
    pub fn request(&self, project: &Project) -> Result<ExportRequest, String> {
        let ticked = || -> Vec<usize> {
            (0..project.graphs.len())
                .filter(|&i| self.chosen.get(i).copied().unwrap_or(true))
                .collect()
        };
        if self.set_width && !(self.width.is_finite() && self.width > 0.0) {
            return Err("Enter a width larger than 0.".into());
        }
        Ok(match self.mode {
            ExportMode::Graph => ExportRequest::Graph {
                graph: self.graph,
                format: self.graph_format(),
                size: self.size(),
            },
            ExportMode::All => {
                let graphs = ticked();
                if graphs.is_empty() {
                    return Err("Tick at least one graph.".into());
                }
                ExportRequest::All {
                    graphs,
                    format: self.graph_format(),
                    size: self.size(),
                    pattern: self.pattern.clone(),
                }
            }
            ExportMode::Office(kind) => ExportRequest::Office {
                graphs: if self.all_graphs {
                    (0..project.graphs.len()).collect()
                } else {
                    vec![self.graph]
                },
                kind,
            },
            ExportMode::Data => {
                let (_, extension, format) =
                    DATA_FORMATS[self.data_format.min(DATA_FORMATS.len() - 1)];
                ExportRequest::Data {
                    book: self.book,
                    format,
                    extension,
                }
            }
        })
    }

    /// Shows the dialog if it is open. Returns the request when the user clicks the action
    /// button. The first time it takes over the options remembered in `session`'s
    /// preferences, and it remembers them there when it closes.
    pub fn show(&mut self, ctx: &egui::Context, session: &mut Session) -> Option<ExportRequest> {
        if !self.open {
            return None;
        }
        if !std::mem::replace(&mut self.restored, true)
            && let Some(o) = session.prefs.last_options(OPTIONS_ID).cloned()
        {
            self.set_options(&o);
        }
        let request = self.show_modal(ctx, session);
        if !self.open || request.is_some() {
            let o = self.options();
            if session.prefs.last_options(OPTIONS_ID) != Some(&o) {
                session.prefs.set_last_options(OPTIONS_ID, o);
            }
        }
        request
    }

    /// The modal window of [`Self::show`].
    fn show_modal(&mut self, ctx: &egui::Context, session: &Session) -> Option<ExportRequest> {
        let project = &session.project;
        self.chosen.resize(project.graphs.len(), true);
        let mut request = None;
        let mut open = true;
        egui::Modal::new(Id::new("export_dialog")).show(ctx, |ui| {
            let keys = DialogKeys::modal(ui);
            let preview = matches!(self.mode, ExportMode::Graph | ExportMode::All);
            ui.set_width(if preview {
                420.0 + PREVIEW_W + 24.0
            } else {
                420.0
            });
            let title = match self.mode {
                ExportMode::Graph => format!(
                    "Export graph · {}",
                    project
                        .graphs
                        .get(self.graph)
                        .map_or("", |g| g.name.as_str())
                ),
                ExportMode::All => "Export graphs".to_owned(),
                ExportMode::Office(OfficeKind::PowerPoint) => "Send to PowerPoint".to_owned(),
                ExportMode::Office(OfficeKind::Word) => "Send to Word".to_owned(),
                ExportMode::Data => format!(
                    "Export sheet · {}",
                    project
                        .workbooks
                        .get(self.book)
                        .map_or("", |w| w.name.as_str())
                ),
            };
            ui.heading(title);
            match self.mode {
                ExportMode::Graph | ExportMode::All => {
                    ui.horizontal_top(|ui| {
                        ui.vertical(|ui| {
                            ui.set_width(420.0);
                            self.graph_options(ui, project);
                        });
                        // Not a separator: it would take the height of the last frame and
                        // let the dialog grow on every frame.
                        ui.add_space(16.0);
                        self.preview_ui(ui, session);
                    });
                }
                ExportMode::Office(_) => self.office_options(ui, project),
                ExportMode::Data => self.data_options(ui),
            }
            if let Some(e) = &self.error {
                crate::notices::banner(ui, e);
            }
            ui.separator();
            {
                let (label, tip) = match self.mode {
                    ExportMode::Graph | ExportMode::Data => {
                        ("Export…", "Choose the file name and write the file.")
                    }
                    ExportMode::All => (
                        "Export to folder…",
                        "Choose the folder; one file per ticked graph is written there.",
                    ),
                    ExportMode::Office(_) => (
                        "Save and open…",
                        "Choose the file name, write it and open it with the default app.",
                    ),
                };
                let footer = keys.footer(ui, label, tip, true, |_| {});
                if footer.main {
                    match self.request(project) {
                        Ok(r) => request = Some(r),
                        Err(e) => self.error = Some(e),
                    }
                }
                open = !footer.cancel;
            }
        });
        self.open = open;
        request
    }

    /// Format, size and PNG options, and for batch export the graphs and the file names.
    fn graph_options(&mut self, ui: &mut egui::Ui, project: &Project) {
        egui::Grid::new("export_grid")
            .num_columns(2)
            .spacing([12.0, 6.0])
            .show(ui, |ui| {
                ui.label("Format");
                let r = egui::ComboBox::from_id_salt("export_format")
                    .selected_text(GRAPH_FORMATS[self.format.min(GRAPH_FORMATS.len() - 1)].0)
                    .show_ui(ui, |ui| {
                        for (i, (label, tip, _)) in GRAPH_FORMATS.iter().enumerate() {
                            ui.selectable_value(&mut self.format, i, *label)
                                .on_hover_text(*tip);
                        }
                    });
                first_field(ui, &r.response);
                ui.end_row();

                ui.label("Size");
                ui.vertical(|ui| {
                    ui.radio_value(&mut self.set_width, false, "Page size")
                        .on_hover_text("Export the page as it is.");
                    ui.horizontal(|ui| {
                        ui.radio_value(&mut self.set_width, true, "Width")
                            .on_hover_text("Set the figure width, e.g. the column width of a journal; the height follows the aspect ratio of the page.");
                        ui.add_enabled(
                            self.set_width,
                            egui::DragValue::new(&mut self.width)
                                .range(0.1..=500.0)
                                .speed(0.1)
                                .max_decimals(2),
                        );
                        let before = self.inch;
                        ui.add_enabled_ui(self.set_width, |ui| {
                            egui::ComboBox::from_id_salt("export_unit")
                                .width(50.0)
                                .selected_text(if self.inch { "in" } else { "cm" })
                                .show_ui(ui, |ui| {
                                    ui.selectable_value(&mut self.inch, false, "cm");
                                    ui.selectable_value(&mut self.inch, true, "in");
                                });
                        });
                        if before != self.inch {
                            self.width = if self.inch {
                                self.width / 2.54
                            } else {
                                self.width * 2.54
                            };
                        }
                    });
                    ui.add_enabled(
                        self.set_width,
                        egui::Checkbox::new(&mut self.scale_elements, "Scale text and lines"),
                    )
                    .on_hover_text("On: the whole figure is scaled like a picture, so text and lines shrink or grow with it. Off: the graph is laid out again at the new size and text and lines keep their size in points (best for journals that ask for 8 pt text).");
                });
                ui.end_row();

                if matches!(self.graph_format(), ExportFormat::Png { .. }) {
                    ui.label("Resolution");
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::DragValue::new(&mut self.dpi)
                                .range(36.0..=2400.0)
                                .speed(5.0)
                                .suffix(" dpi"),
                        )
                        .on_hover_text("Pixels per inch: 150 for screens and slides, 300 or 600 for print.");
                        for d in [150.0, 300.0, 600.0] {
                            if ui.small_button(format!("{d}")).clicked() {
                                self.dpi = d;
                            }
                        }
                    });
                    ui.end_row();
                    ui.label("");
                    ui.checkbox(&mut self.transparent, "Transparent background")
                        .on_hover_text("Leave out the page background.");
                    ui.end_row();
                }

                if self.mode == ExportMode::All {
                    ui.label("File names");
                    ui.add(egui::TextEdit::singleline(&mut self.pattern).desired_width(200.0))
                        .on_hover_text("{graph} is replaced by the graph name, {n} by its number (1, 2, …). The extension is added.");
                    ui.end_row();
                    let example = self
                        .pattern
                        .replace("{graph}", project.graphs.first().map_or("Graph1", |g| g.name.as_str()))
                        .replace("{n}", "1");
                    ui.label("");
                    ui.label(
                        RichText::new(format!("e.g. {example}.{}", self.graph_format().extension()))
                            .weak(),
                    );
                    ui.end_row();
                }
            });
        if self.mode == ExportMode::All {
            self.graph_list(ui, project);
        }
    }

    /// Tick boxes for the graphs of a batch export.
    fn graph_list(&mut self, ui: &mut egui::Ui, project: &Project) {
        ui.separator();
        ui.horizontal(|ui| {
            ui.label(RichText::new("Graphs").strong());
            if ui.small_button("All").clicked() {
                self.chosen.iter_mut().for_each(|c| *c = true);
            }
            if ui.small_button("None").clicked() {
                self.chosen.iter_mut().for_each(|c| *c = false);
            }
        });
        egui::ScrollArea::vertical()
            .max_height(160.0)
            .show(ui, |ui| {
                for (i, g) in project.graphs.iter().enumerate() {
                    ui.checkbox(&mut self.chosen[i], &g.name);
                }
            });
    }

    /// Active graph or all graphs.
    fn office_options(&mut self, ui: &mut egui::Ui, project: &Project) {
        let active = project
            .graphs
            .get(self.graph)
            .map_or("", |g| g.name.as_str());
        let per = match self.mode {
            ExportMode::Office(OfficeKind::PowerPoint) => {
                "one slide per graph, titled with its name"
            }
            _ => "one picture per graph, with its name as caption",
        };
        let r = ui.radio_value(
            &mut self.all_graphs,
            false,
            format!("Active graph ({active})"),
        );
        first_field(ui, &r);
        ui.radio_value(
            &mut self.all_graphs,
            true,
            format!("All {} graphs", project.graphs.len()),
        );
        ui.label(
            RichText::new(format!(
                "Written as EMF pictures, {per}; they stay vector graphics in Office."
            ))
            .weak(),
        );
    }

    /// The data format.
    fn data_options(&mut self, ui: &mut egui::Ui) {
        egui::Grid::new("export_data_grid")
            .num_columns(2)
            .spacing([12.0, 6.0])
            .show(ui, |ui| {
                ui.label("Format");
                let r = egui::ComboBox::from_id_salt("export_data_format")
                    .selected_text(DATA_FORMATS[self.data_format.min(DATA_FORMATS.len() - 1)].0)
                    .show_ui(ui, |ui| {
                        for (i, (label, _, _)) in DATA_FORMATS.iter().enumerate() {
                            ui.selectable_value(&mut self.data_format, i, *label);
                        }
                    });
                first_field(ui, &r.response);
                ui.end_row();
            });
    }
}

/// The figure size in points that graph `graph` of `project` gets at `size`.
fn figure_size(project: &Project, graph: usize, size: ExportSize) -> Option<(f64, f64)> {
    let page = &project.graphs.get(graph)?.page;
    Some(size.points(page.width_pt(), page.height_pt()))
}

/// A rendered preview.
struct Rendered {
    /// The picture, at most [`PREVIEW_PX`] on its longer side.
    image: ColorImage,
    /// Pixel size of the rendered image.
    px: [u32; 2],
    /// Size of the PNG file; `None` for vector formats.
    bytes: Option<usize>,
}

/// Renders the preview of `key` with the export itself ([`Session::export_graph_sized`]): a
/// PNG export gives the image and file size as written; a vector format is drawn from the
/// same scene as a PNG that fits the preview.
fn render_preview(session: &Session, key: PreviewKey) -> Result<Rendered, String> {
    let png = match key.format {
        ExportFormat::Png { .. } => key.format,
        _ => {
            let (w, h) = figure_size(&session.project, key.graph, key.size)
                .ok_or("The graph of the preview is gone.")?;
            ExportFormat::Png {
                dpi: f64::from(PREVIEW_PX) / w.max(h).max(1.0) * 72.0,
                transparent: false,
            }
        }
    };
    let data = export_bytes(session, key.graph, png, key.size)?;
    let (image, px) = decode_fit(&data, PREVIEW_PX)?;
    Ok(Rendered {
        image,
        px,
        bytes: matches!(key.format, ExportFormat::Png { .. }).then_some(data.len()),
    })
}

/// The bytes the export writes for graph `graph` in `format` at `size`, through a temporary
/// file (the session writes exports to files only).
fn export_bytes(
    session: &Session,
    graph: usize,
    format: ExportFormat,
    size: ExportSize,
) -> Result<Vec<u8>, String> {
    static N: AtomicUsize = AtomicUsize::new(0);
    let path = std::env::temp_dir().join(format!(
        "novaplot-export-preview-{}-{}.{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed),
        format.extension()
    ));
    let written = session.export_graph_sized(graph, &path, format, size);
    let data = written
        .and_then(|_| std::fs::read(&path).map_err(|e| format!("Could not read the preview: {e}")));
    // Best effort: the file is in the temporary folder anyway.
    let _ = std::fs::remove_file(&path);
    data
}

/// Decodes an RGBA PNG and shrinks it by averaging pixel blocks until its longer side is at
/// most `max` pixels. Returns the picture and the pixel size of the PNG.
fn decode_fit(data: &[u8], max: u32) -> Result<(ColorImage, [u32; 2]), String> {
    let bad = |e: png::DecodingError| format!("Could not read the preview: {e}");
    let decoder = png::Decoder::new_with_limits(
        std::io::Cursor::new(data),
        png::Limits { bytes: usize::MAX },
    );
    let mut reader = decoder.read_info().map_err(bad)?;
    let mut buf = vec![
        0;
        reader
            .output_buffer_size()
            .ok_or("The preview is too large.")?
    ];
    let info = reader.next_frame(&mut buf).map_err(bad)?;
    if info.color_type != png::ColorType::Rgba || info.bit_depth != png::BitDepth::Eight {
        return Err("The preview is not an RGBA image.".into());
    }
    let (w, h) = (info.width as usize, info.height as usize);
    let step = w.max(h).div_ceil(max.max(1) as usize).max(1);
    let (ow, oh) = (w.div_ceil(step), h.div_ceil(step));
    let mut out = vec![0u8; ow * oh * 4];
    for oy in 0..oh {
        for ox in 0..ow {
            let mut sum = [0u32; 4];
            let mut n = 0;
            for y in oy * step..((oy + 1) * step).min(h) {
                let row = &buf[y * info.line_size..];
                for x in ox * step..((ox + 1) * step).min(w) {
                    for (s, v) in sum.iter_mut().zip(&row[x * 4..x * 4 + 4]) {
                        *s += u32::from(*v);
                    }
                    n += 1;
                }
            }
            let o = (oy * ow + ox) * 4;
            for (d, s) in out[o..o + 4].iter_mut().zip(sum) {
                *d = (s / n) as u8;
            }
        }
    }
    Ok((
        ColorImage::from_rgba_unmultiplied([ow, oh], &out),
        [info.width, info.height],
    ))
}

/// A file size for people: `850 B`, `12 kB`, `1.4 MB`.
fn file_size(bytes: usize) -> String {
    match bytes {
        b if b < 1000 => format!("{b} B"),
        b if b < 1_000_000 => format!("{} kB", b.div_ceil(1000)),
        b => format!("{:.1} MB", b as f64 / 1e6),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_sizes_read_well() {
        assert_eq!(file_size(850), "850 B");
        assert_eq!(file_size(12_345), "13 kB");
        assert_eq!(file_size(1_400_000), "1.4 MB");
    }

    #[test]
    fn preview_is_the_exported_png_scaled_down() {
        let s = Session::new(Project::demo());
        let key = PreviewKey {
            graph: 0,
            format: ExportFormat::Png {
                dpi: 72.0,
                transparent: false,
            },
            size: ExportSize::Width {
                width_pt: 720.0,
                scale_elements: false,
            },
        };
        let r = render_preview(&s, key).unwrap();
        // 10 in at 72 dpi: 720 px wide, shown at most PREVIEW_PX wide.
        assert_eq!(r.px[0], 720);
        assert!(r.image.size[0] <= PREVIEW_PX as usize && r.image.size[0] >= 300);
        let dir = std::env::temp_dir().join(format!("novaplot-preview-ref-{}", std::process::id()));
        let file = dir.join("ref.png");
        s.export_graph_sized(0, &file, key.format, key.size)
            .unwrap();
        assert_eq!(
            r.bytes,
            Some(std::fs::metadata(&file).unwrap().len() as usize)
        );
        let _ = std::fs::remove_dir_all(&dir);

        let pdf = render_preview(
            &s,
            PreviewKey {
                format: ExportFormat::Pdf,
                ..key
            },
        )
        .unwrap();
        assert_eq!(pdf.bytes, None);
        assert!(pdf.px[0].max(pdf.px[1]).abs_diff(PREVIEW_PX) <= 1);
    }

    #[test]
    fn options_round_trip() {
        let d = ExportDialog {
            format: 4,
            set_width: true,
            width: 3.5,
            inch: true,
            dpi: 600.0,
            transparent: true,
            pattern: "fig-{n}".into(),
            data_format: 2,
            ..Default::default()
        };
        let mut e = ExportDialog::default();
        e.set_options(&d.options());
        assert_eq!(e.options(), d.options());
        // Rubbish keeps the defaults.
        let mut f = ExportDialog::default();
        f.set_options(&json!({"format": "gif", "dpi": -3, "width": "x"}));
        assert_eq!(f.options(), ExportDialog::default().options());
    }

    #[test]
    fn choices_map_to_requests() {
        let mut project = Project::demo();
        let mut g = project.graphs[0].clone();
        g.name = "Second".into();
        project.graphs.push(g);
        let mut d = ExportDialog::default();
        d.open(&project, ExportMode::Graph, 0, 0);
        assert_eq!(
            d.request(&project).unwrap(),
            ExportRequest::Graph {
                graph: 0,
                format: ExportFormat::Pdf,
                size: ExportSize::Page
            }
        );
        // 3 in wide, PNG at 600 dpi, transparent.
        d.format = 4;
        d.dpi = 600.0;
        d.transparent = true;
        d.set_width = true;
        d.inch = true;
        d.width = 3.0;
        d.scale_elements = true;
        let ExportRequest::Graph { format, size, .. } = d.request(&project).unwrap() else {
            panic!()
        };
        assert_eq!(
            format,
            ExportFormat::Png {
                dpi: 600.0,
                transparent: true
            }
        );
        assert_eq!(
            size,
            ExportSize::Width {
                width_pt: 216.0,
                scale_elements: true
            }
        );
        d.width = 0.0;
        assert!(d.request(&project).is_err());

        d.open(&project, ExportMode::All, 0, 0);
        d.set_width = false;
        d.format = 3;
        d.chosen[0] = false;
        assert_eq!(
            d.request(&project).unwrap(),
            ExportRequest::All {
                graphs: vec![1],
                format: ExportFormat::Emf,
                size: ExportSize::Page,
                pattern: "{graph}".into()
            }
        );
        d.chosen[1] = false;
        assert!(d.request(&project).is_err());

        d.open(&project, ExportMode::Office(OfficeKind::Word), 1, 0);
        assert_eq!(
            d.request(&project).unwrap(),
            ExportRequest::Office {
                graphs: vec![0, 1],
                kind: OfficeKind::Word
            }
        );
        d.all_graphs = false;
        let ExportRequest::Office { graphs, .. } = d.request(&project).unwrap() else {
            panic!()
        };
        assert_eq!(graphs, [1]);

        d.open(&project, ExportMode::Data, 0, 0);
        d.data_format = 6;
        assert_eq!(
            d.request(&project).unwrap(),
            ExportRequest::Data {
                book: 0,
                format: DataFormat::Json(JsonLayout::Columns),
                extension: "json"
            }
        );
    }

    /// 2.54 cm = 1 in = 72 pt.
    #[test]
    fn width_in_cm_converts_to_points() {
        let d = ExportDialog {
            set_width: true,
            width: 2.54,
            ..Default::default()
        };
        assert_eq!(
            d.size(),
            ExportSize::Width {
                width_pt: 72.0,
                scale_elements: false
            }
        );
    }
}
