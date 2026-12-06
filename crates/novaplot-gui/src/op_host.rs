//! The operation pane (F-8): one host for the analysis dialogs, docked at the side of the
//! document it acts on. It shows the inputs (sheet and columns), an options form generated
//! from the operation's `Inspect` schema, a live preview of input and result computed by a
//! background job on every change, the error banner and the main button. Opened on a column
//! or a curve it runs the operation anew; opened on a result ("Change parameters…") it
//! replaces that result in place.
//!
//! A dialog that needs more than the generated form implements [`OpForm`] for its operation
//! (see [`form_for`]); everything else is the same for all operations.

use std::sync::{Arc, Mutex};

use egui::{Color32, RichText, Ui};
use novaplot_core::DocId;
use novaplot_core::props::{PropKind, TypeSchema};
use novaplot_session::jobs::{Apply, JobKind};
use novaplot_session::operations::{Inputs, Output, operation};
use novaplot_session::{OpResult, Project, Session};
use serde_json::Value as Json;

/// Owner name of the preview jobs of the pane (a new preview replaces the running one).
pub(crate) const PREVIEW_OWNER: &str = "op_pane";

/// Height of the preview plot (and of the spinner in its place).
const PREVIEW_HEIGHT: f32 = 140.0;

/// An operation's own options form, for operations whose options need more than the generated
/// one. Returns whether an option changed.
pub trait OpForm {
    /// Draws the form for `options` (JSON as the operation reads it) of the operation on
    /// `inputs` in `project`.
    fn ui(&self, ui: &mut Ui, project: &Project, inputs: &Inputs, options: &mut Json) -> bool;
}

/// The custom form of operation `op`, if it has one.
pub fn form_for(op: &str) -> Option<&'static dyn OpForm> {
    match op {
        "math.interpolate" => Some(&crate::op_forms::math::InterpolateForm),
        "xrd.reference_lines" => Some(&crate::op_forms::diffraction::ReferenceForm),
        "reshape" => Some(&crate::op_forms::reshape::ReshapeForm),
        _ => None,
    }
}

/// The input sheet as a list of all sheets, grouped as Here, Used here and by folder for the
/// open folder `folder` ([`Project::source_groups`]). Returns the sheet picked, if another.
fn sheet_picker(ui: &mut Ui, project: &Project, folder: &str, current: DocId) -> Option<DocId> {
    let name = project
        .sheet(current)
        .map_or_else(String::new, |w| w.name.clone());
    let mut picked = None;
    egui::ComboBox::from_id_salt("op_sheet")
        .selected_text(name)
        .show_ui(ui, |ui| {
            for (group, books) in project.source_groups(folder) {
                ui.label(RichText::new(group.label()).small().weak())
                    .on_hover_text(group.help());
                for sheet in books.into_iter().flat_map(|b| project.sheets_of(b)) {
                    let wb = &project.workbooks[sheet];
                    let id = wb.doc.id;
                    if ui.selectable_label(id == current, &wb.name).clicked() && id != current {
                        picked = Some(id);
                    }
                }
            }
        })
        .response
        .on_hover_text("The sheet the operation reads: those in the open folder first, then those its graphs use, then the others by folder.");
    picked
}

/// What the user did in the pane.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaneEvent {
    /// The main button: run the operation (or re-run the record).
    Run,
}

type PreviewSlot = Arc<Mutex<Option<OpResult<Output>>>>;

/// What a preview is computed for: options, input columns, X column, sheet, data revision,
/// X range.
type PreviewKey = (
    Json,
    Vec<String>,
    Option<String>,
    DocId,
    u64,
    Option<[f64; 2]>,
);

/// The operation pane.
#[derive(Default)]
pub struct OpPane {
    /// Whether it is shown.
    pub open: bool,
    /// The operation.
    pub op: String,
    /// The input sheet.
    pub sheet: DocId,
    /// Input columns (short names).
    pub columns: Vec<String>,
    /// X column (short name), if chosen.
    pub x: Option<String>,
    /// The options, as the operation reads them.
    pub options: Json,
    /// The record whose result this pane changes ("Change parameters…"), if any.
    pub record: Option<usize>,
    /// Why the last run failed (shown in the pane).
    pub error: Option<String>,
    /// "Replace this sheet" of a reshape opened by its command (`None`: not offered). On, the
    /// main button replaces the input sheet's columns instead (not recorded).
    pub replace: Option<bool>,
    /// Only the rows whose X lies in this range take part (opened on a curve: the visible X
    /// range of its layer, or the range between the data cursors); `None`: all rows.
    pub range: Option<[f64; 2]>,
    /// The layer of the curve the pane was opened on (graph id, layer index), if any.
    pub layer: Option<(DocId, usize)>,
    /// "Add result to this graph": the main button draws the new column into `layer`.
    pub add_to_graph: bool,
    preview: PreviewSlot,
    /// What the preview in `preview` (or the running preview job) was computed for.
    previewed: Option<PreviewKey>,
    /// Height of the preview area when a preview was last shown; kept while the next one
    /// is computed.
    preview_height: f32,
    /// The folder open in the window (set by the window before each frame): the sheet list
    /// groups the workbooks by it.
    pub folder: String,
}

impl std::fmt::Debug for OpPane {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OpPane")
            .field("open", &self.open)
            .field("op", &self.op)
            .field("columns", &self.columns)
            .field("record", &self.record)
            .finish_non_exhaustive()
    }
}

impl OpPane {
    /// Opens the pane for operation `op` on columns `columns` (and X `x`) of sheet `sheet`,
    /// with the options last used for it (else its defaults).
    pub fn open(
        &mut self,
        s: &Session,
        op: &str,
        sheet: DocId,
        columns: Vec<String>,
        x: Option<String>,
    ) -> OpResult<()> {
        let operation = operation(op)?;
        let mut options = operation.default_options();
        if let (Some(last), Some(o)) = (s.prefs.last_options(op), options.as_object_mut()) {
            for (k, v) in last.as_object().into_iter().flatten() {
                if o.contains_key(k) {
                    o.insert(k.clone(), v.clone());
                }
            }
        }
        *self = Self {
            open: true,
            op: op.to_owned(),
            sheet,
            columns,
            x,
            options,
            ..Self::default()
        };
        Ok(())
    }

    /// Opens the pane on record `record`: its operation, inputs and options; the main button
    /// then replaces its result in place.
    pub fn open_record(&mut self, s: &Session, record: usize) -> OpResult<()> {
        let r = s
            .project
            .operations
            .get(record)
            .ok_or("This result has no record.")?
            .clone();
        let mut options = operation(&r.op)?.default_options();
        if let (Some(o), Some(given)) = (options.as_object_mut(), r.options.as_object()) {
            for (k, v) in given {
                o.insert(k.clone(), v.clone());
            }
        }
        *self = Self {
            open: true,
            op: r.op.clone(),
            sheet: r.inputs.sheet,
            columns: r.inputs.columns.clone(),
            x: r.inputs.x.clone(),
            range: r.inputs.range,
            options,
            record: Some(record),
            ..Self::default()
        };
        Ok(())
    }

    /// Takes sheet `sheet` as the input: input columns it does not have become its first Y
    /// column (else its first column), an X column it does not have is dropped, and the
    /// curve the pane was opened on (its X range and layer) no longer applies.
    pub fn switch_sheet(&mut self, project: &Project, sheet: DocId) {
        let Some(wb) = project.sheet(sheet) else {
            return;
        };
        let fallback = wb
            .columns
            .iter()
            .find(|c| c.meta.role == novaplot_data::ColumnRole::Y)
            .or(wb.columns.first())
            .map(|c| c.meta.short_name.clone());
        for c in &mut self.columns {
            if wb.column(c).is_none()
                && let Some(f) = &fallback
            {
                c.clone_from(f);
            }
        }
        if self.x.as_deref().is_some_and(|x| wb.column(x).is_none()) {
            self.x = None;
        }
        self.sheet = sheet;
        self.range = None;
        self.layer = None;
        self.add_to_graph = false;
    }

    /// The inputs as the operation reads them.
    pub fn inputs(&self) -> Inputs {
        Inputs {
            sheet: self.sheet,
            columns: self.columns.clone(),
            x: self.x.clone(),
            range: self.range,
        }
    }

    /// The last preview, if it is for the current inputs and options.
    pub fn preview(&self) -> Option<OpResult<Output>> {
        self.preview.lock().ok().and_then(|p| p.clone())
    }

    /// Starts a preview job if the inputs, options or data changed since the last one.
    fn request_preview(&mut self, s: &mut Session) {
        let key = (
            self.options.clone(),
            self.columns.clone(),
            self.x.clone(),
            self.sheet,
            s.revision(),
            self.range,
        );
        if self.previewed.as_ref() == Some(&key) {
            return;
        }
        self.previewed = Some(key);
        let Ok(op) = operation(&self.op) else {
            return;
        };
        if let Ok(mut p) = self.preview.lock() {
            *p = None;
        }
        let (inputs, options, slot) = (self.inputs(), self.options.clone(), self.preview.clone());
        s.spawn_job(
            format!("Preview {}", op.label()),
            JobKind::Preview(PREVIEW_OWNER.into()),
            &[],
            move |p, progress| {
                let out = op.compute_in_range(p, &inputs, &options, progress);
                if out
                    .as_ref()
                    .is_err_and(|e| e == novaplot_session::jobs::CANCELLED)
                {
                    return Err(novaplot_session::jobs::CANCELLED.into());
                }
                Ok(Box::new(move |_: &mut Session| {
                    if let Ok(mut s) = slot.lock() {
                        *s = Some(out);
                    }
                    Ok(String::new())
                }) as Apply)
            },
        );
    }

    /// Draws the pane. Returns what the user did; `open` turns false when it is closed.
    pub fn show(&mut self, ui: &mut Ui, s: &mut Session) -> Option<PaneEvent> {
        let Ok(op) = operation(&self.op) else {
            self.open = false;
            return None;
        };
        let Some(sheet) = s.project.sheet_pos(self.sheet) else {
            // The sheet is gone (deleted, or undone).
            self.open = false;
            return None;
        };
        let mut event = None;
        let wb = &s.project.workbooks[sheet];
        ui.horizontal(|ui| {
            ui.heading(op.label());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .small_button(crate::icons::IC_ERROR)
                    .on_hover_text("Close the pane (Esc).")
                    .clicked()
                {
                    self.open = false;
                }
            });
        });
        ui.label(RichText::new(op.description()).weak());
        if self.record.is_some() {
            ui.label("Changes the result in place: its columns keep their names, plots of them keep working.");
        }
        ui.separator();
        let mut changed = false;
        let mut picked = None;
        egui::Grid::new("op_inputs")
            .num_columns(2)
            .spacing([12.0, 6.0])
            .show(ui, |ui| {
                // A reshape takes the whole sheet; its form picks the columns. Statistics
                // pick theirs below. Both, and a result's record, keep their sheet.
                let whole = self.op == "reshape" || crate::op_forms::stats::is_analysis(&self.op);
                ui.label("Sheet");
                if whole || self.record.is_some() {
                    ui.label(&wb.name);
                } else {
                    picked = sheet_picker(ui, &s.project, &self.folder, self.sheet);
                }
                ui.end_row();
                if whole {
                    return;
                }
                let name = |c: &str| {
                    wb.column(c).map_or(c.to_owned(), |col| {
                        format!("{} ({})", col.meta.display_name(), col.meta.short_name)
                    })
                };
                // Correlation and convolution: the signal, then the second signal below.
                let second = crate::op_forms::signal::second_signal(&self.op);
                let shown = if second.is_some() { 1 } else { usize::MAX };
                for (k, c) in self.columns.iter_mut().enumerate().take(shown) {
                    ui.label(match (self.op.as_str(), k) {
                        ("grid.xyz", k) => ["X", "Y", "Z"][k.min(2)],
                        ("xrd.pole_correct", k) => ["Intensity", "Tilt χ", "Azimuth φ"][k.min(2)],
                        (op, 0) if op.starts_with("signal.") => "Signal",
                        (_, 0) => "Column",
                        _ => "",
                    });
                    egui::ComboBox::from_id_salt(("op_column", k))
                        .selected_text(name(c))
                        .show_ui(ui, |ui| {
                            for col in &wb.columns {
                                let short = &col.meta.short_name;
                                changed |=
                                    ui.selectable_value(c, short.clone(), name(short)).changed();
                            }
                        });
                    ui.end_row();
                }
                if let Some(op) = second {
                    changed |=
                        crate::op_forms::signal::second_signal_ui(ui, op, wb, &mut self.columns);
                }
                if let Some([lo, hi]) = self.range {
                    ui.label("X range");
                    ui.horizontal(|ui| {
                        let fmt = novaplot_session::format_number;
                        ui.label(format!("{} … {}", fmt(lo), fmt(hi)));
                        if self.record.is_none() && ui
                            .small_button("All rows")
                            .on_hover_text("Use all rows of the column instead of the visible X range (or the range between the data cursors).")
                            .clicked()
                        {
                            self.range = None;
                            changed = true;
                        }
                    });
                    ui.end_row();
                }
            });
        let stats = crate::op_forms::stats::is_analysis(&self.op);
        if stats {
            changed |= crate::op_forms::stats::inputs_ui(
                ui,
                wb,
                &mut self.op,
                &mut self.columns,
                &mut self.options,
                self.record.is_some(),
            );
        }
        if let Some(id) = picked {
            self.switch_sheet(&s.project, id);
            changed = true;
        }
        // The analysis may have changed.
        let Ok(op) = operation(&self.op) else {
            return None;
        };
        ui.separator();
        changed |= match form_for(&self.op) {
            Some(f) => f.ui(ui, &s.project, &self.inputs(), &mut self.options),
            None => {
                // Relevance from the options as they were when the frame began; the data
                // layout of statistics is chosen with their inputs.
                let before = self.options.clone();
                options_form(ui, &op.options_schema(), &mut self.options, |k| {
                    op.option_relevant(&before, k) && !(stats && k == "indexed")
                })
            }
        };
        if let Some(replace) = &mut self.replace {
            changed |= ui
                .checkbox(replace, "Replace this sheet")
                .on_hover_text("Off: write the result to a new sheet of this workbook (recorded: Change parameters… works on it). On: replace the columns of this sheet (plots keep their column names; not recorded). Undo restores either way.")
                .changed();
        }
        if self.layer.is_some() && self.record.is_none() {
            ui.checkbox(&mut self.add_to_graph, "Add result to this graph")
                .on_hover_text("Draw the new column as a curve into the layer of the curve the pane was opened on, in the same undo step as the result. Results that are only tables are shown in the results panel.");
        }
        if changed {
            self.error = None;
        }
        ui.separator();
        // The preview: input and result over X (a new sheet: its values over row number).
        self.request_preview(s);
        let wb = &s.project.workbooks[s.project.sheet_pos(self.sheet).unwrap_or(sheet)];
        let input = self.columns.first().and_then(|c| wb.column(c));
        // The preview area keeps its height while a new preview is computed, so the main
        // button below does not move under the pointer when the result arrives.
        let preview = self.preview();
        let min_height = match preview {
            None => self.preview_height.max(PREVIEW_HEIGHT),
            Some(_) => PREVIEW_HEIGHT,
        };
        let waiting = preview.is_none();
        let area = ui.scope(|ui| {
            ui.set_min_height(min_height);
            self.preview_ui(ui, &s.project, input, preview);
        });
        if !waiting {
            self.preview_height = area.response.rect.height();
        }
        if let Some(e) = &self.error {
            crate::notices::banner(ui, e);
        }
        ui.separator();
        ui.horizontal(|ui| {
            let main = if self.record.is_some() {
                "Apply"
            } else {
                op.label()
            };
            if ui
                .add(crate::theme::primary(ui, main))
                .on_hover_text(if self.record.is_some() {
                    "Replace the result with these options (Enter)."
                } else {
                    "Run and keep the result (Enter)."
                })
                .clicked()
                || ui.input(|i| i.key_pressed(egui::Key::Enter))
                    && !ui.ctx().egui_wants_keyboard_input()
            {
                event = Some(PaneEvent::Run);
            }
            if ui.button("Close").clicked()
                || ui.input(|i| i.key_pressed(egui::Key::Escape))
                    && !ui.ctx().egui_wants_keyboard_input()
            {
                self.open = false;
            }
        });
        event
    }

    /// Draws the preview: input and result over X (a new sheet: its values over row
    /// number), its error, or a spinner of the plot's height while it is computed.
    fn preview_ui(
        &self,
        ui: &mut Ui,
        project: &Project,
        input: Option<&novaplot_data::Column>,
        preview: Option<OpResult<Output>>,
    ) {
        let stats = crate::op_forms::stats::is_analysis(&self.op);
        match (input, preview) {
            // Statistics: the key numbers of the report, not a plot.
            (_, Some(Ok(out))) if stats => crate::op_forms::stats::preview_ui(ui, &out),
            // A result in a new sheet: its Z column (gridding; else its first, as for a
            // reshape) over row number.
            (_, Some(Ok(out))) if out.columns.is_empty() && !out.sheets.is_empty() => {
                use novaplot_data::ColumnRole;
                let cols = &out.sheets[0].columns;
                if self.op == "xrd.reference_lines"
                    && let Some((_, phase)) =
                        out.sheets[0].metadata.iter().find(|(k, _)| k == "Phase")
                {
                    ui.label(format!("Phase: {phase}"));
                }
                let role = |r: ColumnRole| cols.iter().find(|c| c.meta.role == r);
                // A spectrum or other X–Y table: its first Y over its X; gridding: the Z
                // column; else (reshape) the first column, each over row number.
                let xy = (self.op != "reshape")
                    .then(|| Some((role(ColumnRole::X)?, role(ColumnRole::Y)?)))
                    .flatten()
                    .filter(|_| role(ColumnRole::Z).is_none());
                match xy {
                    Some((x, y)) => {
                        mini_plot(ui, &x.analysis_values(), &[], Some(&y.analysis_values()));
                    }
                    None => {
                        let shown = cols
                            .iter()
                            .find(|c| self.op != "reshape" && c.meta.role == ColumnRole::Z)
                            .or(cols.first())
                            .map(novaplot_data::Column::analysis_values)
                            .unwrap_or_default();
                        let rows: Vec<f64> = (1..=shown.len()).map(|i| i as f64).collect();
                        mini_plot(ui, &rows, &[], Some(&shown));
                    }
                }
                for w in &out.warnings {
                    ui.label(RichText::new(w).color(ui.visuals().warn_fg_color));
                }
            }
            (Some(input), Some(Ok(out))) => {
                let xs = match self.inputs().x_values(project) {
                    Ok(xs) => xs,
                    Err(e) => return crate::notices::banner(ui, &e),
                };
                let ys = input.analysis_values();
                let result = preview_result(&self.op, &out, &xs, &ys);
                mini_plot(ui, &xs, &ys, result.as_deref());
                for w in &out.warnings {
                    ui.label(RichText::new(w).color(ui.visuals().warn_fg_color));
                }
            }
            (_, Some(Err(e))) => crate::notices::banner(ui, &e),
            _ => {
                ui.add_sized([ui.available_width(), PREVIEW_HEIGHT], egui::Spinner::new());
            }
        }
    }

    /// Drops the preview as if a new one were still being computed (tests: the pane's
    /// layout while waiting).
    #[cfg(test)]
    pub(crate) fn forget_preview(&mut self) {
        if let Ok(mut p) = self.preview.lock() {
            *p = None;
        }
    }
}

/// The result curve of the preview, one value per input row: the first result column; for a
/// multi-peak fit the fitted total (column B of its curve sheet, one value per row with a
/// finite X and Y, spread back onto the input rows).
pub(crate) fn preview_result(op: &str, out: &Output, xs: &[f64], ys: &[f64]) -> Option<Vec<f64>> {
    if op == "peaks.fit" {
        let total = out.sheets.get(1)?.columns.get(1)?.analysis_values();
        let mut total = total.into_iter();
        return Some(
            ys.iter()
                .enumerate()
                .map(|(i, y)| {
                    let x = xs.get(i).copied().unwrap_or(f64::NAN);
                    if x.is_finite() && y.is_finite() {
                        total.next().unwrap_or(f64::NAN)
                    } else {
                        f64::NAN
                    }
                })
                .collect(),
        );
    }
    out.columns
        .first()
        .map(novaplot_data::Column::analysis_values)
}

/// A form for `options` from the operation's options schema: one widget per option, by its
/// kind, with the label and the help as tooltip. Options for which `relevant` is false are
/// left out. Returns whether an option changed.
pub fn options_form(
    ui: &mut Ui,
    schema: &TypeSchema,
    options: &mut Json,
    relevant: impl Fn(&str) -> bool,
) -> bool {
    let mut changed = false;
    let Some(map) = options.as_object_mut() else {
        return false;
    };
    egui::Grid::new("op_options")
        .num_columns(2)
        .spacing([12.0, 6.0])
        .show(ui, |ui| {
            for p in schema.ordered_props() {
                if !relevant(p.key) {
                    continue;
                }
                let Some(v) = map.get_mut(p.key) else {
                    continue;
                };
                ui.label(p.label).on_hover_text(p.help);
                let r = match p.kind {
                    PropKind::Bool => {
                        let mut b = v.as_bool().unwrap_or(false);
                        let r = ui.checkbox(&mut b, "");
                        *v = Json::Bool(b);
                        r
                    }
                    PropKind::Int { min, max } => {
                        let mut n = v.as_i64().unwrap_or(min);
                        let r = ui.add(egui::DragValue::new(&mut n).range(min..=max).suffix(p.int_suffix));
                        *v = Json::from(n);
                        r
                    }
                    PropKind::Float {
                        min,
                        max,
                        step,
                        unit,
                    } => {
                        let mut x = v.as_f64().unwrap_or(0.0);
                        let r = ui.add(float_drag(&mut x, min, max, step, unit));
                        *v = Json::from(x);
                        r
                    }
                    // Empty (null): automatic, or no limit. A checkbox, and the number when set.
                    PropKind::OptFloat {
                        min,
                        max,
                        step,
                        unit,
                    } => {
                        ui.horizontal(|ui| {
                            let mut auto = v.is_null();
                            let mut r = ui
                                .checkbox(&mut auto, "Auto")
                                .on_hover_text("On: determined automatically (or no limit). Off: the number given.");
                            if r.changed() {
                                *v = if auto {
                                    Json::Null
                                } else {
                                    Json::from(0.0f64.clamp(min, max))
                                };
                            }
                            if let Some(mut x) = v.as_f64() {
                                let d = ui.add(float_drag(&mut x, min, max, step, unit));
                                *v = Json::from(x);
                                r = r.union(d);
                            }
                            r
                        })
                        .inner
                    }
                    PropKind::Choice(choices) => {
                        let mut key = v.as_str().unwrap_or_default().to_owned();
                        let label = choices
                            .iter()
                            .find(|(k, _)| *k == key.trim())
                            .map_or(key.clone(), |(_, l)| (*l).to_owned());
                        let r = egui::ComboBox::from_id_salt(("op_option", p.key))
                            .selected_text(label)
                            .show_ui(ui, |ui| {
                                for (k, l) in choices {
                                    ui.selectable_value(&mut key, (*k).to_owned(), *l);
                                }
                            });
                        let changed_choice = Some(key.as_str()) != v.as_str();
                        *v = Json::String(key);
                        let mut resp = r.response;
                        if changed_choice {
                            resp.mark_changed();
                        }
                        resp
                    }
                    _ => {
                        let mut t = v.as_str().map_or_else(|| v.to_string(), str::to_owned);
                        let r = ui.text_edit_singleline(&mut t);
                        if r.changed() {
                            *v = Json::String(t);
                        }
                        r
                    }
                };
                changed |= r.on_hover_text(p.help).changed();
                ui.end_row();
            }
        });
    changed
}

/// A number field for a float option between `min` and `max` with `unit`.
fn float_drag<'a>(
    x: &'a mut f64,
    min: f64,
    max: f64,
    step: f64,
    unit: &str,
) -> egui::DragValue<'a> {
    egui::DragValue::new(x)
        .range(min..=max)
        .speed(step)
        .suffix(if unit.is_empty() {
            String::new()
        } else {
            format!(" {unit}")
        })
}

/// A small plot of `ys` (input, in the text colour) and `result` (in the accent colour) over
/// `xs`, scaled to fit.
pub fn mini_plot(ui: &mut Ui, xs: &[f64], ys: &[f64], result: Option<&[f64]>) {
    let (rect, _) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), PREVIEW_HEIGHT),
        egui::Sense::hover(),
    );
    let t = crate::theme::tokens(ui.ctx());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 4.0, t.window);
    let pts = |v: &[f64]| -> Vec<(f64, f64)> {
        xs.iter()
            .zip(v)
            .filter(|(x, y)| x.is_finite() && y.is_finite())
            .map(|(&x, &y)| (x, y))
            .collect()
    };
    let input = pts(ys);
    let output = result.map(pts).unwrap_or_default();
    let all = input.iter().chain(&output);
    let (mut x0, mut x1, mut y0, mut y1) = (
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
    );
    for &(x, y) in all {
        x0 = x0.min(x);
        x1 = x1.max(x);
        y0 = y0.min(y);
        y1 = y1.max(y);
    }
    if x1.partial_cmp(&x0) != Some(std::cmp::Ordering::Greater)
        || y1.partial_cmp(&y0).is_none_or(std::cmp::Ordering::is_lt)
    {
        return;
    }
    let pad = if y1 > y0 { (y1 - y0) * 0.05 } else { 1.0 };
    let (y0, y1) = (y0 - pad, y1 + pad);
    let inner = rect.shrink(6.0);
    let map = |(x, y): (f64, f64)| {
        egui::pos2(
            inner.left() + ((x - x0) / (x1 - x0)) as f32 * inner.width(),
            inner.bottom() - ((y - y0) / (y1 - y0)) as f32 * inner.height(),
        )
    };
    let line = |points: &[(f64, f64)], color: Color32, width: f32| {
        // At most about one point per pixel.
        let step = (points.len() / (inner.width() as usize).max(1)).max(1);
        let p: Vec<egui::Pos2> = points.iter().step_by(step).map(|&p| map(p)).collect();
        painter.add(egui::Shape::line(p, egui::Stroke::new(width, color)));
    };
    line(&input, t.muted, 1.0);
    line(&output, t.accent, 1.8);
}
