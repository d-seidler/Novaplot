//! The table of fits of the workbench (QOL-02): one row per model tried, with the number of
//! parameters, R², reduced χ², AIC, BIC and ΔAIC to the best; a click on a header sorts by
//! it (a second click reverses). Per row: a tick box "show in the curve panel"
//! (`FitWorkbench::shown`), Keep, Duplicate (its settings become the current ones) and
//! Remove; right-click a row to copy its parameters (QOL-05). The order is the session's
//! ([`FitWorkbench::sorted_rows`]); only the chosen column is kept here, in egui memory.

use egui::{RichText, Ui};
use novaplot_session::Project;
use novaplot_session::fit_results::{FitColumn, ParamFormat};
use novaplot_session::fit_workbench::FitWorkbench;
use novaplot_session::operations::FitDestination;

use crate::fit_view::FitEvent;
use crate::icons::{
    IC_BEST, IC_CHECKED, IC_DUPLICATE, IC_ERROR, IC_SORT_DOWN, IC_SORT_UP, IC_UNCHECKED,
};

fn fmt(v: f64) -> String {
    novaplot_session::format_number(v)
}

/// The book and sheet of the data of `w`'s curve, and the name of its Y column.
fn data_names(w: &FitWorkbench, project: &Project) -> (String, String, String) {
    let plot = project
        .graph(w.target.graph)
        .and_then(|g| g.layers.get(w.target.layer))
        .and_then(|l| l.plots.get(w.target.plot));
    let sheet = plot.and_then(|p| project.source_sheet(&p.source));
    match (plot, sheet) {
        (Some(p), Some(wb)) => (
            wb.book_name().to_owned(),
            wb.sheet_name().to_owned(),
            wb.column(&p.y_column)
                .map_or_else(|| p.y_column.clone(), |c| c.meta.display_name().to_owned()),
        ),
        _ => (
            "the data's book".into(),
            "the data sheet".into(),
            "Y".into(),
        ),
    }
}

/// Where `d` puts a kept fit of `w`'s curve, in a few words with the real names.
fn destination_label(d: FitDestination, w: &FitWorkbench, project: &Project) -> String {
    let (book, sheet, _) = data_names(w, project);
    match d {
        FitDestination::Book => format!("New sheets in {book}"),
        FitDestination::NewBook => "A new book".into(),
        FitDestination::DataSheet => format!("Columns of {book} › {sheet}"),
    }
}

/// What keeping a fit of `w`'s curve adds with destination `d`, in full.
pub(crate) fn destination_help(d: FitDestination, w: &FitWorkbench, project: &Project) -> String {
    let (book, sheet, y) = data_names(w, project);
    let sheets = "a report sheet (parameters and statistics) and a curve sheet (the fitted \
                  curve the graph draws)";
    match d {
        FitDestination::Book => format!("Keep adds {sheets} to {book}."),
        FitDestination::NewBook => {
            format!("Keep creates a new book (Fit1, Fit2, …) with {sheets}.")
        }
        FitDestination::DataSheet => format!(
            "Keep adds the columns \"Fit of {y}\" and \"Residual of {y}\" (one value per row) \
             at the end of {book} › {sheet}, and {sheets} to {book}."
        ),
    }
}

/// "Keep to" and the destination of kept fits of `w`; for a workbench opened on a kept fit,
/// a note that keeping replaces it in place.
pub(crate) fn destination(ui: &mut Ui, w: &FitWorkbench, project: &Project) -> Option<FitEvent> {
    let t = crate::theme::tokens(ui.ctx());
    if w.record.is_some() {
        ui.label(RichText::new("Keep replaces the kept fit in place").color(t.muted))
            .on_hover_text(destination_help(w.destination, w, project));
        return None;
    }
    let single = w.mode == novaplot_session::FitMode::Single;
    let mut event = None;
    ui.label("Keep to")
        .on_hover_text("Where the results of a kept fit go.");
    egui::ComboBox::from_id_salt("fit_destination")
        .selected_text(destination_label(w.destination, w, project))
        .show_ui(ui, |ui| {
            for &d in FitDestination::ALL {
                if d == FitDestination::DataSheet && !single {
                    continue;
                }
                if ui
                    .selectable_label(w.destination == d, destination_label(d, w, project))
                    .on_hover_text(destination_help(d, w, project))
                    .clicked()
                    && w.destination != d
                {
                    event = Some(FitEvent::Destination(d));
                }
            }
        })
        .response
        .on_hover_text(destination_help(w.destination, w, project));
    event
}

/// Draws a bounded sample of the fitted grid, with increasing Y upwards.
fn grid_preview(ui: &mut Ui, sheet: &novaplot_session::Workbook) {
    let z = &sheet.columns[2];
    let n = z.len().isqrt();
    if n < 2 {
        return;
    }
    let side = n.min(40);
    let mut sample = Vec::with_capacity(side * side);
    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
    for j in 0..side {
        for i in 0..side {
            let index = (j * (n - 1) / (side - 1)) * n + i * (n - 1) / (side - 1);
            let value = match z.get(index) {
                Ok(novaplot_data::Value::F64(v)) => v,
                _ => f64::NAN,
            };
            sample.push(value);
            lo = lo.min(value);
            hi = hi.max(value);
        }
    }
    ui.label(format!("Fitted grid · {n} × {n}"));
    let (rect, _) = ui.allocate_exact_size(
        egui::Vec2::splat(ui.available_width().min(180.)),
        egui::Sense::hover(),
    );
    let t = crate::theme::tokens(ui.ctx());
    let step = rect.width() / side as f32;
    for (i, &v) in sample.iter().enumerate().filter(|(_, v)| v.is_finite()) {
        let col = t
            .raised
            .lerp_to_gamma(t.accent, ((v - lo) / (hi - lo).max(f64::EPSILON)) as f32);
        let min =
            rect.left_top() + egui::vec2((i % side) as f32, (side - 1 - i / side) as f32) * step;
        ui.painter().rect_filled(
            egui::Rect::from_min_size(min, egui::Vec2::splat(step)),
            0.,
            col,
        );
    }
    ui.label(format!("Z: {} to {}", fmt(lo), fmt(hi)));
}

/// Chooses and keeps previews of a global or surface fit and displays the selected output.
pub(super) fn mode_rows(ui: &mut Ui, w: &FitWorkbench) -> Option<FitEvent> {
    let mut event = None;
    for (row, trial) in w
        .mode_rows
        .iter()
        .enumerate()
        .filter(|(_, t)| t.options.mode == w.options.mode)
    {
        ui.horizontal(|ui| {
            let response = ui.selectable_label(
                w.mode_row == Some(row),
                format!("{} · {}", row + 1, trial.options.function),
            );
            if response.clicked() {
                event = Some(FitEvent::ModeRow(row));
            }
            response.context_menu(|ui| {
                row_actions(
                    ui,
                    row,
                    true,
                    (trial.options.mode == novaplot_session::operations::FitKind::Global)
                        .then_some(novaplot_session::operations::EvaluationTarget::GlobalRow(
                            row,
                        )),
                    &mut event,
                )
            });
            if ui.button("Keep").clicked() {
                event = Some(FitEvent::KeepMode(row));
            }
            if ui.button("Duplicate").clicked() {
                event = Some(FitEvent::Duplicate(row));
            }
            if ui.button("Remove").clicked() {
                event = Some(FitEvent::Remove(row));
            }
        });
    }
    if let Some(t) = w.mode_row.and_then(|r| w.mode_rows.get(r)) {
        ui.label(&t.output.message);
        if t.options.mode == novaplot_session::operations::FitKind::Surface {
            grid_preview(ui, &t.output.sheets[1]);
        } else {
            let report = &t.output.sheets[0];
            egui::ScrollArea::horizontal()
                .id_salt("global_fit_parameters")
                .show(ui, |ui| {
                    egui::Grid::new("global_fit_values")
                        .striped(true)
                        .show(ui, |ui| {
                            let columns = std::iter::once(&report.columns[0])
                                .chain(
                                    report.columns[1..]
                                        .iter()
                                        .step_by(2)
                                        .take(t.options.shared.len()),
                                )
                                .collect::<Vec<_>>();
                            for c in &columns {
                                ui.strong(c.meta.display_name());
                            }
                            ui.end_row();
                            for i in 0..t.options.plots.len() {
                                for c in &columns {
                                    if let Ok(v) = c.get(i) {
                                        ui.label(match v {
                                            novaplot_data::Value::F64(v) => fmt(v),
                                            _ => v.to_string(),
                                        });
                                    }
                                }
                                ui.end_row();
                            }
                        });
                });
        }
    }
    event
}

/// The column the table is sorted by and whether descending (`None`: in the order fitted).
fn sort_id() -> egui::Id {
    egui::Id::new("fit_table_sort")
}

/// Draws the table of fits of `w`; returns what the user did.
pub fn show(
    ui: &mut Ui,
    w: &FitWorkbench,
    project: &Project,
    visible: &[FitColumn],
    threshold: f64,
) -> Option<FitEvent> {
    let keep_help = destination_help(w.destination, w, project);
    if w.rows.is_empty() {
        ui.label(
            RichText::new("No fits yet. Each model you fit appears here, to compare them.").weak(),
        );
        return None;
    }
    let tokens = crate::theme::tokens(ui.ctx());
    let mut sort: Option<(FitColumn, bool)> = ui.data(|d| d.get_temp(sort_id())).flatten();
    let mut event = None;
    let akaike = w.akaike();
    let best = akaike.iter().position(|&(d, _)| d == 0.0);
    let rename_id = egui::Id::new(("fit_table_rename", w.edit_id()));
    let mut rename = ui.data(|d| d.get_temp::<(usize, String)>(rename_id));
    let order = match sort {
        Some((col, descending)) => w.sorted_rows(col, descending),
        None => (0..w.rows.len()).collect(),
    };
    let floating = ui.spacing().scroll.floating;
    // Reserve room for the scrollbar so it cannot intercept clicks on the last row.
    ui.spacing_mut().scroll.floating = false;
    egui::ScrollArea::horizontal().show(ui, |ui| {
        egui::Grid::new("fit_table")
            .striped(true)
            .num_columns(visible.len() + 5)
            .show(ui, |ui| {
                ui.label("")
                    .on_hover_text("Ticked fits are drawn in the curve panel.");
                ui.label("");
                for _ in 0..3 {
                    ui.label("");
                }
                for &col in visible {
                    ui.horizontal(|ui| {
                        let r = ui
                            .add(
                                egui::Label::new(RichText::new(col.label()).strong())
                                    .sense(egui::Sense::click()),
                            )
                            .on_hover_text(format!(
                                "{} Click to sort. Right-click to choose columns.",
                                col.help()
                            ));
                        if r.clicked() {
                            sort = match sort {
                                Some((c, d)) if c == col => Some((col, !d)),
                                _ => Some((col, false)),
                            };
                        }
                        r.context_menu(|ui| {
                            for column in
                                FitColumn::ALL.into_iter().filter(|c| *c != FitColumn::Name)
                            {
                                let mut shown = visible.contains(&column);
                                if ui.checkbox(&mut shown, column.label()).changed() {
                                    let mut columns = visible.to_vec();
                                    if shown {
                                        columns.push(column);
                                    } else {
                                        columns.retain(|c| *c != column);
                                    }
                                    event = Some(FitEvent::Columns(columns));
                                }
                            }
                        });
                        if let Some((c, d)) = sort
                            && c == col
                        {
                            ui.label(if d { IC_SORT_DOWN } else { IC_SORT_UP });
                        }
                    });
                }
                ui.end_row();
                for &i in &order {
                    let t = &w.rows[i];
                    let dimmed = akaike[i].0 > 10.0;
                    let muted = |label: String| {
                        if dimmed {
                            RichText::new(label).color(tokens.muted)
                        } else {
                            RichText::new(label)
                        }
                    };
                    let shown = w.shown.contains(&i);
                    if ui
                        .small_button(if shown { IC_CHECKED } else { IC_UNCHECKED })
                        .on_hover_text("Show this fit in the curve panel.")
                        .clicked()
                    {
                        event = Some(FitEvent::Show(i, !shown));
                    }
                    if Some(i) == best {
                        ui.label(RichText::new(IC_BEST).color(tokens.accent))
                            .on_hover_text(
                                "Smallest AIC: the best balance of fit and number of parameters.",
                            );
                    } else {
                        ui.label("");
                    }
                    row_buttons(ui, i, &keep_help, &mut event);
                    for &col in visible {
                        let name = &t.request.comparison.name;
                        if matches!(col, FitColumn::Name | FitColumn::Function) {
                            let label = match col {
                                FitColumn::Name
                                    if t.nonparametric.is_some()
                                        && !visible.contains(&FitColumn::Function) =>
                                {
                                    format!("{name} · Nonparametric")
                                }
                                FitColumn::Name => name.clone(),
                                _ if t.nonparametric.is_some() => {
                                    format!("{} · Nonparametric", t.function)
                                }
                                _ => t.function.clone(),
                            };
                            let r = ui.selectable_label(w.current == Some(i), muted(label));
                            if col == FitColumn::Name && r.double_clicked() {
                                rename = Some((i, name.clone()));
                            } else if r.clicked() {
                                event = Some(FitEvent::Select(i));
                            }
                            r.context_menu(|ui| {
                                if ui.button("Rename fit").clicked() {
                                    rename = Some((i, name.clone()));
                                    ui.close();
                                }
                                outlier_actions(ui, w, i, threshold, &mut event);
                                row_actions(
                                    ui,
                                    i,
                                    false,
                                    Some(novaplot_session::operations::EvaluationTarget::Row(i)),
                                    &mut event,
                                );
                                for (format, label) in [
                                    (ParamFormat::Text, "Copy parameters as text"),
                                    (ParamFormat::Tsv, "Copy parameters as TSV"),
                                    (ParamFormat::Latex, "Copy parameters as LaTeX"),
                                ] {
                                    if ui.button(label).clicked() {
                                        event = Some(FitEvent::Copy(i, format));
                                        ui.close();
                                    }
                                }
                            });
                        } else if col == FitColumn::Robust {
                            ui.label(muted(t.request.robust.label().to_owned()))
                                .on_hover_text(format!(
                                    "{} reweighted iterations",
                                    t.result.robust_iterations
                                ));
                        } else {
                            let value = w.comparison_value(i, col, akaike[i]);
                            let label = if value.is_nan() {
                                "—".into()
                            } else if col == FitColumn::AkaikeWeight {
                                format!("{:.1} %", 100.0 * value)
                            } else if value.is_infinite() {
                                if value.is_sign_negative() {
                                    "−∞".into()
                                } else {
                                    "∞".into()
                                }
                            } else {
                                fmt(value)
                            };
                            ui.label(muted(label));
                        }
                    }
                    ui.end_row();
                }
            })
    });
    ui.spacing_mut().scroll.floating = floating;
    if let Some(i) = w.current {
        ui.horizontal_wrapped(|ui| {
            if ui.button("Rename fit").clicked() {
                rename = Some((i, w.rows[i].request.comparison.name.clone()));
            }
            outlier_actions(ui, w, i, threshold, &mut event);
        });
    }
    if let Some((row, name)) = &mut rename {
        let modal = egui::Modal::new(rename_id.with("editor")).show(ui.ctx(), |ui| {
            ui.heading("Rename fit");
            let field = ui.add(egui::TextEdit::singleline(name).hint_text("Fit name"));
            let enter = field.lost_focus() && ui.input(|s| s.key_pressed(egui::Key::Enter));
            let can_save = !name.trim().is_empty();
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(can_save, egui::Button::new("Save name"))
                    .clicked()
                    || (enter && can_save)
                {
                    event = Some(FitEvent::Rename(*row, name.clone()));
                    return true;
                }
                ui.button("Cancel").clicked()
            })
            .inner
        });
        if modal.inner || modal.should_close() {
            rename = None;
        }
    }
    ui.data_mut(|d| {
        d.insert_temp(sort_id(), sort);
        if let Some(rename) = rename {
            d.insert_temp(rename_id, rename);
        } else {
            d.remove::<(usize, String)>(rename_id);
        }
    });
    event
}

fn row_buttons(ui: &mut Ui, row: usize, keep_help: &str, event: &mut Option<FitEvent>) {
    if ui
        .button("Keep")
        .on_hover_text(format!(
            "{keep_help} The fitted curve is drawn in the graph (one undo step)."
        ))
        .clicked()
    {
        *event = Some(FitEvent::Keep(row));
    }
    if ui
        .small_button(IC_DUPLICATE)
        .on_hover_text(
            "Duplicate: make this fit's settings the current ones, to vary them and fit again.",
        )
        .clicked()
    {
        *event = Some(FitEvent::Duplicate(row));
    }
    if ui
        .small_button(IC_ERROR)
        .on_hover_text("Remove from the table.")
        .clicked()
    {
        *event = Some(FitEvent::Remove(row));
    }
}

fn outlier_actions(
    ui: &mut Ui,
    w: &FitWorkbench,
    row: usize,
    k: f64,
    event: &mut Option<FitEvent>,
) {
    let t = &w.rows[row];
    let n = t.suggested_outliers(k).count();
    if n > 0
        && ui
            .button(format!("Exclude {n} suggested outliers"))
            .clicked()
    {
        *event = Some(FitEvent::OutlierVariant(row, false));
    }
    if t.nonparametric.is_none() && ui.button("Try a robust fit").clicked() {
        *event = Some(FitEvent::OutlierVariant(row, true));
    }
}

fn row_actions(
    ui: &mut Ui,
    row: usize,
    mode_row: bool,
    target: Option<novaplot_session::operations::EvaluationTarget>,
    event: &mut Option<FitEvent>,
) {
    use crate::commands::{Cmd, spec};
    if let Some(target) = target {
        let command = spec(Cmd::FitEvaluate);
        if ui
            .button(command.label)
            .on_hover_text(command.description)
            .clicked()
        {
            *event = Some(FitEvent::Evaluate(target));
            ui.close();
        }
    }
    let command = spec(Cmd::FitCopyMcp);
    if ui
        .button(command.label)
        .on_hover_text(command.description)
        .clicked()
    {
        *event = Some(FitEvent::CopyMcp(row, mode_row));
        ui.close();
    }
}
