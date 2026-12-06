//! The inspector for a worksheet in front (O-1): the column at the cursor (long name, units,
//! comments, designation and its display), how it was made when an analysis made it, and the
//! sheet itself (frozen panes, filter, the analyses whose results it holds).
//!
//! Properties come from the `Inspect` objects of the session's sheet paths
//! ([`novaplot_session::sheet_view`]), so this view, MCP and scripts show the same labels and
//! help texts; provenance comes from [`novaplot_session::provenance`].

use egui::{RichText, Ui};
use novaplot_core::props::{ObjectPath, Value};
use novaplot_session::Session;
use novaplot_session::operations::Mode;
use novaplot_session::provenance::Provenance;
use novaplot_session::sheet_view::{DISPLAY_SUFFIX, column_path};

use crate::icons::IC_PROVENANCE;
use crate::inspector::{self, InspectorEvent};

/// What the user did in the sheet inspector.
#[derive(Debug, Clone, PartialEq)]
pub enum SheetEvent {
    /// Set a property of the sheet object at `path` (see [`Session::sheet_object`]).
    Set {
        /// Sheet object path (`""`, `column:B`, `column:B/display`).
        path: String,
        /// Property key.
        key: &'static str,
        /// New value.
        value: Value,
    },
    /// Open the operation pane on record `0` to change its options ("Change parameters…").
    ChangeParameters(usize),
    /// Open the evaluation pane for a kept fit.
    Evaluate(usize),
    /// Run record `0` again with its options.
    Rerun(usize),
    /// Set when record `0` runs again.
    SetMode(usize, Mode),
    /// Open the source worksheet and select the columns read by the analysis.
    ShowSource(novaplot_session::DocId, Vec<String>),
    /// Select column `0` of the sheet (a click on a result listed for the sheet).
    SelectColumn(usize),
}

/// Shows sheet `book` with column `column` (the cursor's) in the inspector.
pub fn show(
    ui: &mut Ui,
    s: &Session,
    book: usize,
    column: usize,
    state: &mut inspector::InspectorState,
) -> Vec<SheetEvent> {
    let mut events = Vec::new();
    let Some(wb) = s.project.workbooks.get(book) else {
        ui.label("The sheet no longer exists.");
        return events;
    };
    ui.horizontal_wrapped(|ui| {
        // "Book1 · Sheet1", as on the tab, not the internal address "[Book1]Sheet1".
        let name = if wb.sheet_name().is_empty() {
            wb.book_name().to_owned()
        } else {
            format!("{} · {}", wb.book_name(), wb.sheet_name())
        };
        ui.label(RichText::new(name).strong());
        if let Some(c) = wb.columns.get(column) {
            ui.label("›");
            ui.label(format!("Column {}", c.meta.short_name));
        }
        if let Some(p) = s.column_provenance(book, column) {
            let whole_sheet = p
                .record
                .is_some_and(|r| s.project.operations[r].output_sheets.contains(&wb.doc.id));
            result_line(
                ui,
                &p,
                &s.project,
                &mut events,
                if whole_sheet { "sheet" } else { "column" },
                false,
            );
        }
    });
    ui.separator();
    crate::inspector_menu::set_selected_count(1);
    inspector::search(ui, state);
    let primary = wb
        .columns
        .get(column)
        .map(|c| column_path(&c.meta.short_name))
        .unwrap_or_default();
    if let Ok(obj) = s.sheet_object(book, &primary) {
        let mut out = Vec::new();
        inspector::essentials(ui, obj, &ObjectPath::parse(&primary), &[], state, &mut out);
        collect_edits(obj, out, &primary, &mut events);
    }
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if let Ok(obj) = s.sheet_object(book, &primary) {
                let mut out = Vec::new();
                inspector::settings(ui, obj, &ObjectPath::parse(&primary), &[], state, &mut out);
                collect_edits(obj, out, &primary, &mut events);
            }
            if let Some(c) = wb.columns.get(column) {
                let short = c.meta.short_name.clone();
                section(
                    ui,
                    s,
                    book,
                    "Display",
                    &format!("{}{DISPLAY_SUFFIX}", column_path(&short)),
                    state,
                    &mut events,
                );
                if let Some(f) = &c.meta.formula {
                    ui.label(RichText::new("Formula").strong());
                    ui.label(RichText::new(format!("= {f}")).small())
                        .on_hover_text("The column's values are calculated from this formula. Change it with Set column values.");
                }
                ui.separator();
            }
            if !primary.is_empty() { section(ui, s, book, "Sheet", "", state, &mut events); }
            let filters = &wb.view.filters;
            if !filters.is_empty() {
                let cols: Vec<&str> = filters.iter().map(|f| f.column.as_str()).collect();
                ui.label(format!("Filtered by {}", cols.join(", ")))
                    .on_hover_text("Rows that fail the filter are left out of plots and analysis. Change it with the filter button in the column header.");
            }
            let made = s.sheet_provenance(book);
            if !made.is_empty() {
                ui.add_space(4.0);
                ui.label(RichText::new("Results in this sheet").strong());
                for p in &made {
                    let column_of = p
                        .record
                        .and_then(|r| s.project.operations.get(r))
                        .and_then(|r| r.outputs.first())
                        .and_then(|o| wb.columns.iter().position(|c| &c.meta.short_name == o));
                    let text = format!("{IC_PROVENANCE} {} of {}", p.label, p.input);
                    match column_of {
                        Some(c) => {
                            if ui.link(text).on_hover_text(p.summary()).clicked() {
                                events.push(SheetEvent::SelectColumn(c));
                            }
                        }
                        None => {
                            ui.label(text).on_hover_text(p.summary());
                        }
                    }
                }
            }
        });
    events
}

/// The properties of the sheet object at `path`, under a heading.
fn section(
    ui: &mut Ui,
    s: &Session,
    book: usize,
    title: &str,
    path: &str,
    state: &mut inspector::InspectorState,
    events: &mut Vec<SheetEvent>,
) {
    let Ok(obj) = s.sheet_object(book, path) else {
        return;
    };
    let query = state.filter.trim().to_lowercase();
    if !obj.props().iter().any(|p| p.matches_filter(&query))
        || !inspector::heading(ui, state, obj.type_schema().name, title, true)
    {
        return;
    }
    let mut out = Vec::new();
    let mut focus = None;
    inspector::property_grid(
        ui,
        obj,
        &ObjectPath::parse(path),
        &state.filter,
        &mut focus,
        false,
        &mut out,
    );
    collect_edits(obj, out, path, events);
}

fn collect_edits(
    obj: &dyn novaplot_core::props::Inspect,
    out: Vec<InspectorEvent>,
    path: &str,
    events: &mut Vec<SheetEvent>,
) {
    for e in out {
        if let Some((key, value)) = e.single_edit(obj) {
            events.push(SheetEvent::Set {
                path: path.to_owned(),
                key,
                value,
            });
        }
    }
}

/// Opens the result's provenance from its inspector header. Returns a fitted curve's Refit gesture.
pub(crate) fn result_line(
    ui: &mut Ui,
    p: &Provenance,
    project: &novaplot_session::Project,
    events: &mut Vec<SheetEvent>,
    subject: &str,
    fitted_curve: bool,
) -> bool {
    let mut refit = false;
    let tokens = crate::theme::tokens(ui.ctx());
    let updates = match p.mode {
        Some(Mode::Auto) => " It updates when the source changes.",
        Some(Mode::Manual) => " Choose Run again to update it.",
        Some(Mode::Frozen) => " Recalculation is frozen.",
        None => "",
    };
    let source = p
        .source_sheet
        .and_then(|id| project.sheet(id))
        .map(|wb| format!("{}/{}", wb.book_name(), wb.sheet_name()))
        .unwrap_or_else(|| p.input.clone());
    let response = ui
        .add(
            egui::Button::new(
                RichText::new(format!("{IC_PROVENANCE} Result of {}", p.label)).color(tokens.link),
            )
            .small()
            .frame(false)
            .wrap_mode(egui::TextWrapMode::Extend),
        )
        .on_hover_text(format!(
            "This {subject} was created by the {} analysis from {}.{updates}",
            p.label, source
        ));
    egui::Popup::menu(&response)
        .id(ui.make_persistent_id(("result_origin", subject, p.record, &p.input)))
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .width(245.0)
        .show(|ui| {
            ui.label(RichText::new(format!("Input: {}", p.input)).small());
            if !p.settings.is_empty() {
                egui::ScrollArea::vertical().max_height(ui.ctx().content_rect().height() * 0.4).show(ui, |ui| {
                egui::Grid::new(("provenance", &p.label, &p.input))
                    .num_columns(2)
                    .spacing([8.0, 2.0])
                    .show(ui, |ui| {
                        for (k, v) in &p.settings {
                            ui.label(RichText::new(k).small().weak());
                            ui.label(RichText::new(v).small());
                            ui.end_row();
                        }
                    });
                });
            }
            if fitted_curve {
                let cmd = crate::commands::spec(crate::commands::Cmd::FitRefit);
                refit = ui.button(cmd.label).on_hover_text(cmd.description).clicked();
                if refit { ui.close(); }
            }
            for (id, columns) in p.sources(project) {
                if let Some(wb) = project.sheet(id) {
                    let label = format!("Show source · {}/{}", wb.book_name(), wb.sheet_name());
                    if ui.link(label).clicked() {
                        events.push(SheetEvent::ShowSource(id, columns));
                        ui.close();
                    }
                }
            }
            let Some(record) = p.record else {
                return;
            };
            ui.horizontal_wrapped(|ui| {
                if p.evaluate {
                    let cmd = crate::commands::spec(crate::commands::Cmd::FitEvaluate);
                    if ui.button(cmd.label).on_hover_text(cmd.description).clicked() {
                        events.push(SheetEvent::Evaluate(record));
                        ui.close();
                    }
                }
                if ui
                    .button("Change parameters…")
                    .on_hover_text("Open the analysis with these settings; Run replaces this result in place.")
                    .clicked()
                {
                    events.push(SheetEvent::ChangeParameters(record));
                    ui.close();
                }
                if ui
                    .button("Run again")
                    .on_hover_text("Run the analysis again on the current data with the same settings.")
                    .clicked()
                {
                    events.push(SheetEvent::Rerun(record));
                }
            });
            let mut mode = p.mode.unwrap_or_default();
            let before = mode;
            ui.horizontal(|ui| {
                ui.label(RichText::new("Recalculate").small())
                    .on_hover_text("When the result is calculated again: when its input data change (Automatic), only on Run again (Manual), or never (Frozen).");
                egui::ComboBox::from_id_salt(("mode", record))
                    .selected_text(mode_label(mode))
                    .show_ui(ui, |ui| {
                        for m in [Mode::Auto, Mode::Manual, Mode::Frozen] {
                            ui.selectable_value(&mut mode, m, mode_label(m));
                        }
                    });
            });
            if mode != before {
                events.push(SheetEvent::SetMode(record, mode));
            }
        });
    refit
}

/// Label of a recalculation mode.
fn mode_label(m: Mode) -> &'static str {
    match m {
        Mode::Auto => "Automatic",
        Mode::Manual => "Manual",
        Mode::Frozen => "Frozen",
    }
}
