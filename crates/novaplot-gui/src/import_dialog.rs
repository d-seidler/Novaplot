//! "Import…" dialog for delimited text (CSV, TSV, TXT, DAT): delimiter, decimal separator,
//! header rows, skipped lines, comment prefix, encoding and column types, with a live preview
//! of the first rows as they will become columns.
//!
//! For MAT-files the options and the preview give way to the MAT-file page
//! ([`crate::import_mat::MatPage`]): the variables to import and the X column of each sheet.
//!
//! Below the options: what to plot after the import, where several files go (one sheet per
//! file or one column block per file), whether the options are remembered for the folder,
//! and named import filters.
//!
//! The dialog only collects the choice; the app runs [`Session::import_files`] so the import
//! is one undo step and holds exactly the previewed columns, and keeps the options in the
//! preferences (per file extension and, if asked, per folder).
//!
//! [`Session::import_files`]: novaplot_session::Session::import_files

use std::path::PathBuf;

use egui::{Id, RichText};

use crate::dialog_keys::{DialogKeys, first_field};
use novaplot_data::{Column, Value};
use novaplot_io::csv::SINGLE_SPACE;
use novaplot_io::{ColumnType, CsvOptions, Encoding, Preview};
use novaplot_session::{ImportSettings, MultiFileLayout, PlotAfterImport};

/// Data rows the preview shows.
pub const PREVIEW_ROWS: usize = 50;

/// Named delimiters: (value, name for scripts, label for menus).
const DELIMITERS: [(u8, &str, &str); 6] = [
    (b',', "comma", "Comma ,"),
    (b';', "semicolon", "Semicolon ;"),
    (b'\t', "tab", "Tab"),
    (SINGLE_SPACE, "space", "Space (single)"),
    (b' ', "whitespace", "Whitespace run"),
    (b'|', "pipe", "Pipe |"),
];

/// Name of a delimiter for scripts and labels: `comma`, `semicolon`, `tab`, `space`,
/// `whitespace`, `pipe`, or the character itself.
pub fn delimiter_name(d: u8) -> String {
    DELIMITERS
        .iter()
        .find(|e| e.0 == d)
        .map_or_else(|| char::from(d).to_string(), |e| e.1.to_owned())
}

/// Parses a delimiter: `auto` (or empty) gives `None`, a name of [`delimiter_name`] or a
/// single printable ASCII character gives that delimiter.
pub fn parse_delimiter(s: &str) -> Result<Option<u8>, String> {
    match s.as_bytes() {
        [b'\t'] => return Ok(Some(b'\t')),
        [b' '] => return Ok(Some(SINGLE_SPACE)),
        _ => {}
    }
    let t = s.trim();
    if t.is_empty() || t.eq_ignore_ascii_case("auto") {
        return Ok(None);
    }
    if let Some(e) = DELIMITERS.iter().find(|e| e.1.eq_ignore_ascii_case(t)) {
        return Ok(Some(e.0));
    }
    match t.as_bytes() {
        [c] if c.is_ascii_graphic() && *c != b'"' => Ok(Some(*c)),
        _ => Err(format!(
            "Unknown delimiter '{s}'; use auto, comma, semicolon, tab, space, whitespace, pipe or one ASCII character other than '\"'."
        )),
    }
}

/// Parses a decimal separator: `auto` (or empty), `point` (`.`) or `comma` (`,`).
pub fn parse_decimal(s: &str) -> Result<Option<bool>, String> {
    match s.trim().to_ascii_lowercase().as_str() {
        "" | "auto" => Ok(None),
        "point" | "." | "dot" => Ok(Some(false)),
        "comma" | "," => Ok(Some(true)),
        _ => Err(format!(
            "Unknown decimal separator '{s}'; use auto, point or comma."
        )),
    }
}

/// What the user chose in the dialog.
#[derive(Debug, Clone, PartialEq)]
pub enum ImportEvent {
    /// Import `paths` with `settings`.
    Import {
        /// Files to import.
        paths: Vec<PathBuf>,
        /// Options for all of them, what to plot and where several files go.
        settings: ImportSettings,
        /// Keep the settings for files with this extension (not for "Import with defaults").
        remember: bool,
        /// Also keep them for this folder.
        per_folder: bool,
    },
    /// Save `settings` as the named import filter `name`.
    SaveFilter {
        /// Name of the filter.
        name: String,
        /// Its settings.
        settings: ImportSettings,
    },
    /// Remove the named import filter.
    DeleteFilter(String),
}

/// State of the import dialog.
#[derive(Debug, Default)]
pub struct ImportDialog {
    /// Whether the dialog is shown.
    pub open: bool,
    /// Files to import; the preview shows the first.
    pub paths: Vec<PathBuf>,
    /// The options being edited.
    pub options: CsvOptions,
    /// Preview with [`Self::options`], or why it failed.
    pub preview: Option<Result<Preview, String>>,
    /// Options [`Self::preview`] was made with.
    previewed: Option<CsvOptions>,
    /// Text of the custom delimiter and comment prefix fields.
    custom_delimiter: String,
    custom_comment: String,
    /// What to plot after the import; `None` = as last time ([`Self::last_plot`]).
    pub plot: Option<PlotAfterImport>,
    /// What the last import of such files plotted.
    pub last_plot: PlotAfterImport,
    /// Where several files go.
    pub layout: MultiFileLayout,
    /// Remember the options for the folder of the files too (not only their extension).
    pub per_folder: bool,
    /// The named import filters.
    pub filters: Vec<(String, ImportSettings)>,
    /// Name typed for "Save as filter".
    pub filter_name: String,
    /// The MAT-file page, when the first file is a MAT-file.
    pub mat: Option<crate::import_mat::MatPage>,
    /// The Rigaku page, when the first file is a `.ras` or SmartLab `.asc` file; its layout
    /// choice is [`CsvOptions::ras_layout`] of [`Self::options`].
    pub ras: Option<crate::import_ras::RasPage>,
}

/// Display text of row `i` of a column (empty for missing values).
fn cell_text(c: &Column, i: usize) -> String {
    match c.get(i) {
        Ok(Value::Missing) | Err(_) => String::new(),
        Ok(Value::F64(x)) if x.is_nan() => String::new(),
        Ok(v) => v.to_string(),
    }
}

impl ImportDialog {
    /// Opens the dialog for `paths` (delimited text files) with automatic options.
    pub fn open_files(&mut self, paths: Vec<PathBuf>) {
        self.open_with(paths, ImportSettings::default(), Vec::new());
    }

    /// Opens the dialog for `paths` (delimited text files, or MAT-files) with the settings
    /// `remembered` for them (column types start on auto) and the named import `filters`.
    pub fn open_with(
        &mut self,
        paths: Vec<PathBuf>,
        remembered: ImportSettings,
        filters: Vec<(String, ImportSettings)>,
    ) {
        self.mat = paths
            .first()
            .filter(|p| novaplot_session::is_mat(p))
            .map(|p| crate::import_mat::MatPage::open(p, &remembered.mat));
        self.ras = paths
            .first()
            .filter(|p| self.mat.is_none() && crate::import_ras::is_rigaku(p))
            .map(|p| crate::import_ras::RasPage::open(p, remembered.csv.ras_layout));
        self.apply(remembered);
        self.plot = None;
        self.per_folder = false;
        self.filters = filters;
        self.filter_name.clear();
        self.paths = paths;
        self.previewed = None;
        self.preview = None;
        self.open = !self.paths.is_empty();
        self.refresh();
    }

    /// Takes over `settings` (a remembered import or a named filter).
    fn apply(&mut self, settings: ImportSettings) {
        self.options = settings.csv;
        self.options.column_types.clear();
        self.custom_delimiter = self
            .options
            .delimiter
            .filter(|d| !DELIMITERS.iter().any(|e| e.0 == *d))
            .map(|d| char::from(d).to_string())
            .unwrap_or_default();
        self.custom_comment = self.options.comment_prefix.clone().unwrap_or_default();
        self.last_plot = settings.plot;
        self.layout = settings.layout;
        if let Some(page) = &mut self.mat {
            page.group_x = settings.mat.group_x;
            page.scalars_as_columns = settings.mat.scalars_as_columns;
        }
    }

    /// The settings as chosen ("as last time" resolved), with trailing auto column types
    /// left out (they change nothing).
    pub fn settings(&self) -> ImportSettings {
        let mut csv = self.options.clone();
        while csv.column_types.last() == Some(&ColumnType::Auto) {
            csv.column_types.pop();
        }
        ImportSettings {
            csv,
            plot: self.plot.unwrap_or(self.last_plot),
            layout: self.layout,
            mat: self
                .mat
                .as_ref()
                .map(crate::import_mat::MatPage::options)
                .unwrap_or_default(),
        }
    }

    /// Remakes the preview if the options changed since the last one (not for MAT-files,
    /// whose page lists the variables instead).
    pub fn refresh(&mut self) {
        if self.mat.is_some()
            || self.ras.is_some()
            || self.previewed.as_ref() == Some(&self.options)
        {
            return;
        }
        let Some(path) = self.paths.first() else {
            return;
        };
        self.preview = Some(
            novaplot_io::preview_csv(path, &self.options, PREVIEW_ROWS).map_err(|e| e.to_string()),
        );
        self.previewed = Some(self.options.clone());
    }

    /// The event for "Import": import and remember the settings.
    fn import(&self) -> ImportEvent {
        ImportEvent::Import {
            paths: self.paths.clone(),
            settings: self.settings(),
            remember: true,
            per_folder: self.per_folder,
        }
    }

    /// Shows the dialog if it is open. Returns the user's choice when they click "Import"
    /// or "Import with defaults".
    pub fn show(&mut self, ctx: &egui::Context) -> Option<ImportEvent> {
        if !self.open {
            return None;
        }
        self.refresh();
        let mut event = None;
        let mut open = true;
        egui::Modal::new(Id::new("import_dialog")).show(ctx, |ui| {
            let keys = DialogKeys::modal(ui);
            ui.set_width(820.0);
            let title = match self.paths.as_slice() {
                [one] => one
                    .file_name()
                    .map_or_else(String::new, |f| f.to_string_lossy().into_owned()),
                many => format!("{} files", many.len()),
            };
            ui.heading(format!("Import · {title}"));
            if self.paths.len() > 1 {
                ui.label(
                    RichText::new(
                        "The options apply to all files; the preview shows the first one.",
                    )
                    .weak(),
                );
            }
            if let Some(page) = &mut self.mat {
                page.show(ui);
            } else if let Some(page) = &mut self.ras {
                page.show(ui, &mut self.options.ras_layout);
            } else {
                self.options_grid(ui);
                ui.separator();
                self.preview_table(ui);
            }
            ui.separator();
            event = self.after_import(ui);
            ui.separator();
            let ok = match (&self.mat, &self.ras) {
                (Some(page), _) => page.ready(),
                (None, Some(page)) => page.ready(),
                (None, None) => matches!(self.preview, Some(Ok(_))),
            };
            let mut defaults = false;
            let footer = keys.footer(
                ui,
                "Import",
                "Create a workbook with the columns as previewed and plot them as chosen (one undo step, Enter). The options are remembered for files with this extension.",
                ok,
                |ui| {
                    defaults = ui
                        .button("Import with defaults")
                        .on_hover_text(
                            "Import with automatic detection only, ignoring the options above (they are not remembered).",
                        )
                        .clicked();
                },
            );
            if footer.main {
                event = Some(self.import());
            } else if defaults {
                event = Some(ImportEvent::Import {
                    paths: self.paths.clone(),
                    settings: ImportSettings {
                        csv: CsvOptions::default(),
                        mat: Default::default(),
                        ..self.settings()
                    },
                    remember: false,
                    per_folder: false,
                });
            }
            open = !footer.cancel;
        });
        self.open = open && !matches!(event, Some(ImportEvent::Import { .. }));
        event
    }

    /// What happens after the import (plot, several files, remembering) and the named
    /// filters. Returns a filter event.
    fn after_import(&mut self, ui: &mut egui::Ui) -> Option<ImportEvent> {
        let mut event = None;
        egui::Grid::new("import_after")
            .num_columns(2)
            .spacing([12.0, 6.0])
            .show(ui, |ui| {
                ui.label("Plot after import").on_hover_text(
                    "Make a graph of the imported Y columns against their designated X columns, as Plot setup does.",
                );
                let last = format!("As last time ({})", self.last_plot.label());
                egui::ComboBox::from_id_salt("import_plot")
                    .selected_text(self.plot.map_or(last.clone(), |p| p.label().to_owned()))
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.plot, None, last);
                        for p in PlotAfterImport::ALL {
                            ui.selectable_value(&mut self.plot, Some(p), p.label());
                        }
                    });
                ui.end_row();
                if self.paths.len() > 1 {
                    ui.label("Several files").on_hover_text(
                        "All files go into one new workbook; the file name becomes the Long Name of their Y columns, so legends show it.",
                    );
                    ui.horizontal(|ui| {
                        ui.radio_value(&mut self.layout, MultiFileLayout::Sheets, "One sheet per file");
                        ui.radio_value(
                            &mut self.layout,
                            MultiFileLayout::Columns,
                            "One sheet, a column block per file",
                        );
                    });
                    ui.end_row();
                }
                ui.label("Remember");
                ui.checkbox(&mut self.per_folder, "Also for this folder").on_hover_text(
                    "The options are kept for files with this extension; checked, also for this folder, whose files then get them before those of the extension.",
                );
                ui.end_row();
                ui.label("Import filter").on_hover_text(
                    "Saved options under a name: pick one to use it, or save the current options as one.",
                );
                ui.horizontal(|ui| {
                    let mut picked = None;
                    egui::ComboBox::from_id_salt("import_filter")
                        .selected_text("Choose…")
                        .show_ui(ui, |ui| {
                            if self.filters.is_empty() {
                                ui.label(RichText::new("No saved filters").weak());
                            }
                            for (name, settings) in &self.filters {
                                if ui.selectable_label(false, name).clicked() {
                                    picked = Some((name.clone(), settings.clone()));
                                }
                            }
                        });
                    if let Some((name, settings)) = picked {
                        self.plot = Some(settings.plot);
                        self.apply(settings);
                        self.filter_name = name;
                    }
                    ui.add(
                        egui::TextEdit::singleline(&mut self.filter_name)
                            .hint_text("Filter name")
                            .desired_width(140.0),
                    );
                    let name = self.filter_name.trim().to_owned();
                    if ui
                        .add_enabled(!name.is_empty(), egui::Button::new("Save as filter"))
                        .on_hover_text("Keep the current options under this name.")
                        .clicked()
                    {
                        let settings = self.settings();
                        match self.filters.iter_mut().find(|(n, _)| *n == name) {
                            Some(f) => f.1 = settings.clone(),
                            None => self.filters.push((name.clone(), settings.clone())),
                        }
                        event = Some(ImportEvent::SaveFilter { name, settings });
                    } else if self.filters.iter().any(|(n, _)| *n == name)
                        && ui
                            .button("Delete filter")
                            .on_hover_text("Remove the filter with this name.")
                            .clicked()
                    {
                        self.filters.retain(|(n, _)| *n != name);
                        event = Some(ImportEvent::DeleteFilter(name));
                    }
                });
                ui.end_row();
            });
        event
    }

    /// The option controls.
    fn options_grid(&mut self, ui: &mut egui::Ui) {
        let detected = match &self.preview {
            Some(Ok(p)) => Some(p.detected.clone()),
            _ => None,
        };
        let auto = |what: Option<String>| match what {
            Some(w) => format!("Auto ({w})"),
            None => "Auto".to_owned(),
        };
        let o = &mut self.options;
        egui::Grid::new("import_options")
            .num_columns(4)
            .spacing([12.0, 6.0])
            .show(ui, |ui| {
                // Delimiter.
                ui.label("Delimiter")
                    .on_hover_text("Character between fields. Auto picks the one that splits every line into the same number of fields.");
                let custom = o.delimiter.is_some_and(|d| !DELIMITERS.iter().any(|e| e.0 == d));
                let current = match o.delimiter {
                    None => auto(detected.as_ref().map(|d| delimiter_name(d.delimiter))),
                    Some(_) if custom => "Custom".to_owned(),
                    Some(d) => DELIMITERS
                        .iter()
                        .find(|e| e.0 == d)
                        .map_or_else(String::new, |e| e.2.to_owned()),
                };
                ui.horizontal(|ui| {
                    let first = egui::ComboBox::from_id_salt("import_delimiter")
                        .selected_text(current)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut o.delimiter, None, "Auto");
                            for (d, _, label) in DELIMITERS {
                                ui.selectable_value(&mut o.delimiter, Some(d), label);
                            }
                            if ui.selectable_label(custom, "Custom").clicked() && !custom {
                                o.delimiter = parse_delimiter(&self.custom_delimiter)
                                    .ok()
                                    .flatten()
                                    .filter(|d| !DELIMITERS.iter().any(|e| e.0 == *d))
                                    .or(Some(b':'));
                                self.custom_delimiter = o
                                    .delimiter
                                    .map(|d| char::from(d).to_string())
                                    .unwrap_or_default();
                            }
                        });
                    first_field(ui, &first.response);
                    if o.delimiter.is_some_and(|d| !DELIMITERS.iter().any(|e| e.0 == d)) {
                        let r = ui.add(
                            egui::TextEdit::singleline(&mut self.custom_delimiter)
                                .char_limit(1)
                                .desired_width(24.0),
                        );
                        if r.changed()
                            && let Ok(Some(d)) = parse_delimiter(&self.custom_delimiter)
                        {
                            o.delimiter = Some(d);
                        }
                    }
                });
                // Decimal separator.
                ui.label("Decimal separator")
                    .on_hover_text("Auto decides from the numbers in the first rows.");
                let dec_name = |c: bool| if c { "comma" } else { "point" };
                egui::ComboBox::from_id_salt("import_decimal")
                    .selected_text(match o.decimal_comma {
                        None => auto(detected.as_ref().map(|d| dec_name(d.decimal_comma).to_owned())),
                        Some(c) => dec_name(c).to_owned(),
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut o.decimal_comma, None, "Auto");
                        ui.selectable_value(&mut o.decimal_comma, Some(false), "Point  1.5");
                        ui.selectable_value(&mut o.decimal_comma, Some(true), "Comma  1,5");
                    });
                ui.end_row();

                // Header rows.
                ui.label("Header rows").on_hover_text(
                    "Rows above the data: the 1st becomes the Long Name, the 2nd the Units, the 3rd the Comments.",
                );
                let rows_name = |n: usize| match n {
                    0 => "none".to_owned(),
                    1 => "1 (Long Name)".to_owned(),
                    2 => "2 (Long Name, Units)".to_owned(),
                    3 => "3 (Long Name, Units, Comments)".to_owned(),
                    n => format!("{n}"),
                };
                egui::ComboBox::from_id_salt("import_header")
                    .selected_text(match o.header_rows {
                        None => auto(detected.as_ref().map(|d| rows_name(d.header_rows))),
                        Some(n) => rows_name(n),
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut o.header_rows, None, "Auto");
                        for n in 0..=3 {
                            ui.selectable_value(&mut o.header_rows, Some(n), rows_name(n));
                        }
                    });
                // Skipped lines.
                ui.label("Skip lines")
                    .on_hover_text("Lines at the top of the file that are ignored completely.");
                ui.add(egui::DragValue::new(&mut o.skip_lines).range(0..=100_000));
                ui.end_row();

                // Comment prefix.
                ui.label("Comment prefix").on_hover_text(
                    "Lines starting with it are comments; 'key: value' comments above the data become metadata.",
                );
                let custom_comment = o.comment_prefix.as_deref().is_some_and(|p| !p.is_empty());
                ui.horizontal(|ui| {
                    egui::ComboBox::from_id_salt("import_comment")
                        .selected_text(match o.comment_prefix.as_deref() {
                            None => "Auto (# % //)",
                            Some("") => "None",
                            Some(_) => "Custom",
                        })
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut o.comment_prefix, None, "Auto (# % //)");
                            ui.selectable_value(&mut o.comment_prefix, Some(String::new()), "None");
                            if ui.selectable_label(custom_comment, "Custom").clicked()
                                && !custom_comment
                            {
                                if self.custom_comment.trim().is_empty() {
                                    self.custom_comment = "#".to_owned();
                                }
                                o.comment_prefix = Some(self.custom_comment.trim().to_owned());
                            }
                        });
                    if o.comment_prefix.as_deref().is_some_and(|p| !p.is_empty())
                        && ui
                            .add(
                                egui::TextEdit::singleline(&mut self.custom_comment)
                                    .desired_width(40.0),
                            )
                            .changed()
                        && !self.custom_comment.trim().is_empty()
                    {
                        o.comment_prefix = Some(self.custom_comment.trim().to_owned());
                    }
                });
                // Encoding.
                ui.label("Encoding")
                    .on_hover_text("Auto: UTF-16 with byte order mark, UTF-8, otherwise Latin-1 (Windows-1252).");
                egui::ComboBox::from_id_salt("import_encoding")
                    .selected_text(match o.encoding {
                        Encoding::Auto => auto(detected.as_ref().map(|d| d.encoding.name().to_owned())),
                        e => e.name().to_owned(),
                    })
                    .show_ui(ui, |ui| {
                        for e in Encoding::ALL {
                            ui.selectable_value(&mut o.encoding, e, e.name());
                        }
                    });
                ui.end_row();
            });
    }

    /// The preview: one column per imported column with its type, header rows and the
    /// first data rows.
    fn preview_table(&mut self, ui: &mut egui::Ui) {
        let preview = match &self.preview {
            Some(Ok(p)) => p,
            Some(Err(e)) => {
                crate::notices::banner(ui, e);
                return;
            }
            None => return,
        };
        let cols = &preview.imported.columns;
        let rows = cols.iter().map(Column::len).max().unwrap_or(0);
        let more = if preview.complete { "" } else { "+" };
        ui.label(
            RichText::new(format!(
                "Preview: {} column(s), first {rows}{more} row(s); read {} of {} KB.",
                cols.len(),
                preview.bytes_read.div_ceil(1024),
                preview.file_size.div_ceil(1024),
            ))
            .weak(),
        );
        let mut types = self.options.column_types.clone();
        let detected = preview.detected.column_types.clone();
        egui::ScrollArea::both()
            .max_height(320.0)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                egui::Grid::new("import_preview")
                    .striped(true)
                    .spacing([14.0, 2.0])
                    .show(ui, |ui| {
                        ui.label("");
                        for (i, c) in cols.iter().enumerate() {
                            let ty = types.get(i).copied().unwrap_or_default();
                            let det = detected.get(i).copied().unwrap_or_default();
                            let mut choice = ty;
                            egui::ComboBox::from_id_salt(("import_type", i))
                                .width(90.0)
                                .selected_text(match ty {
                                    ColumnType::Auto => {
                                        format!("{} · auto ({})", c.meta.short_name, det.name())
                                    }
                                    t => format!("{} · {}", c.meta.short_name, t.name()),
                                })
                                .show_ui(ui, |ui| {
                                    for t in ColumnType::ALL {
                                        ui.selectable_value(&mut choice, t, t.name());
                                    }
                                });
                            if choice != ty {
                                if types.len() <= i {
                                    types.resize(i + 1, ColumnType::Auto);
                                }
                                types[i] = choice;
                            }
                        }
                        ui.end_row();
                        let header =
                            |ui: &mut egui::Ui, label: &str, f: &dyn Fn(&Column) -> String| {
                                ui.label(RichText::new(label).weak());
                                for c in cols {
                                    ui.label(RichText::new(f(c)).strong());
                                }
                                ui.end_row();
                            };
                        header(ui, "Long Name", &|c| c.meta.long_name.clone());
                        header(ui, "Units", &|c| c.meta.units.clone());
                        if cols.iter().any(|c| !c.meta.comments.is_empty()) {
                            header(ui, "Comments", &|c| c.meta.comments.replace('\n', " · "));
                        }
                        for r in 0..rows {
                            ui.label(RichText::new(format!("{}", r + 1)).weak());
                            for c in cols {
                                ui.label(cell_text(c, r));
                            }
                            ui.end_row();
                        }
                    });
            });
        for w in &preview.imported.warnings {
            ui.label(RichText::new(w).color(ui.visuals().warn_fg_color));
        }
        egui::CollapsingHeader::new("File text")
            .id_salt("import_raw")
            .show(ui, |ui| {
                egui::ScrollArea::both()
                    .id_salt("import_raw_scroll")
                    .max_height(140.0)
                    .show(ui, |ui| {
                        for l in &preview.lines {
                            ui.monospace(l.replace('\t', " ⇥ "));
                        }
                    });
            });
        self.options.column_types = types;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delimiter_names_round_trip() {
        for (d, name, _) in DELIMITERS {
            assert_eq!(parse_delimiter(name), Ok(Some(d)));
            assert_eq!(delimiter_name(d), name);
        }
        assert_eq!(parse_delimiter("auto"), Ok(None));
        assert_eq!(parse_delimiter(":"), Ok(Some(b':')));
        assert_eq!(parse_delimiter(" "), Ok(Some(SINGLE_SPACE)));
        assert!(parse_delimiter("ab").is_err());
        assert!(parse_delimiter("ä").is_err());
        assert!(parse_delimiter("\"").is_err());
        assert_eq!(parse_decimal("comma"), Ok(Some(true)));
        assert!(parse_decimal("x").is_err());
    }

    /// The dialog previews the first file, follows option changes and opens with remembered
    /// options (without column types); "as last time" plots what the remembered import did.
    #[test]
    fn preview_follows_options_and_options_are_remembered() {
        let dir = std::env::temp_dir().join(format!("novaplot-import-dlg-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a.csv");
        std::fs::write(&path, "x;y\n1,5;2\n2,5;3\n").unwrap();
        let mut d = ImportDialog::default();
        d.open_files(vec![path.clone()]);
        assert!(d.open);
        let p = d.preview.as_ref().unwrap().as_ref().unwrap();
        assert_eq!(p.detected.delimiter, b';');
        assert_eq!(p.imported.columns[0].meta.long_name, "x");
        d.options.header_rows = Some(0);
        d.options.column_types = vec![ColumnType::Text, ColumnType::Auto];
        d.refresh();
        let p = d.preview.as_ref().unwrap().as_ref().unwrap();
        assert_eq!(p.imported.columns[0].len(), 3);
        let ImportEvent::Import {
            paths,
            settings,
            remember,
            ..
        } = d.import()
        else {
            panic!()
        };
        assert!(remember);
        assert_eq!(paths, std::slice::from_ref(&path));
        assert_eq!(settings.csv.column_types, [ColumnType::Text]);
        let remembered = ImportSettings {
            plot: PlotAfterImport::Scatter,
            ..settings
        };
        d.open_with(vec![dir.join("b.csv")], remembered, Vec::new());
        assert_eq!(d.options.header_rows, Some(0));
        assert!(d.options.column_types.is_empty());
        assert_eq!(d.plot, None, "as last time");
        assert_eq!(d.settings().plot, PlotAfterImport::Scatter);
        assert!(matches!(d.preview, Some(Err(_))), "b.csv does not exist");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
