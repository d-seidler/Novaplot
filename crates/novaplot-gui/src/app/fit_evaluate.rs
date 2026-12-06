//! The Evaluate fit operation pane.

use super::*;
use novaplot_session::FitMode;
use novaplot_session::operations::{
    EvaluationKind, EvaluationOptions, EvaluationPoints, EvaluationTarget,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Source {
    Column,
    List,
    Range,
}

pub(super) struct EvaluationPane {
    target: EvaluationTarget,
    result: Option<novaplot_core::DocId>,
    workbench: Option<u64>,
    options: EvaluationOptions,
    source: Source,
    column: Option<(novaplot_core::DocId, String)>,
    list: String,
    start: f64,
    stop: f64,
    n: usize,
    error: Option<String>,
}

impl EvaluationPane {
    fn points(&self) -> Result<EvaluationPoints, String> {
        Ok(match self.source {
            Source::Column => {
                let (sheet, column) = self.column.clone().ok_or("Choose a worksheet column.")?;
                EvaluationPoints::Column { sheet, column }
            }
            Source::List => {
                let values = self
                    .list
                    .split(|c: char| c == ',' || c.is_whitespace())
                    .filter(|s| !s.is_empty())
                    .map(|s| s.parse().map_err(|_| format!("'{s}' is not a number.")))
                    .collect::<Result<Vec<_>, _>>()?;
                EvaluationPoints::List { values }
            }
            Source::Range => EvaluationPoints::Range {
                start: self.start,
                stop: self.stop,
                n: self.n,
            },
        })
    }

    fn form(
        &mut self,
        ui: &mut egui::Ui,
        session: &novaplot_session::Session,
        datasets: usize,
    ) -> Option<bool> {
        use EvaluationKind as K;
        ui.heading("Evaluate fit");
        if self.workbench.is_some() {
            ui.label("The selected fit will also be kept.");
        }
        if let Some(error) = &self.error {
            crate::notices::banner(ui, error);
        }
        if datasets > 1 {
            ui.horizontal(|ui| {
                ui.label("Dataset");
                egui::ComboBox::from_id_salt("evaluation_dataset")
                    .selected_text((self.options.dataset + 1).to_string())
                    .show_ui(ui, |ui| {
                        for i in 0..datasets {
                            ui.selectable_value(&mut self.options.dataset, i, (i + 1).to_string());
                        }
                    });
            });
        }
        ui.horizontal(|ui| {
            ui.label("Calculation");
            egui::ComboBox::from_id_salt("evaluation_kind")
                .selected_text(self.options.kind.label())
                .show_ui(ui, |ui| {
                    for &kind in K::ALL {
                        ui.selectable_value(&mut self.options.kind, kind, kind.label());
                    }
                });
        });
        if self.options.kind == K::Integral {
            number(ui, "From a", &mut self.options.from);
        }
        if self.options.kind == K::Value {
            ui.checkbox(&mut self.options.band, "Include fit band");
        }
        ui.separator();
        ui.strong(if self.options.kind == K::Inverse {
            "Target Y values"
        } else {
            "X values"
        });
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.source, Source::Column, "Column");
            ui.selectable_value(&mut self.source, Source::List, "List");
            ui.selectable_value(&mut self.source, Source::Range, "Range");
        });
        match self.source {
            Source::List => {
                ui.add(
                    egui::TextEdit::multiline(&mut self.list)
                        .desired_rows(3)
                        .hint_text("Numbers separated by commas or spaces"),
                );
            }
            Source::Range => {
                number(ui, "Start", &mut self.start);
                number(ui, "Stop", &mut self.stop);
                ui.horizontal(|ui| {
                    ui.label("Count");
                    ui.add(egui::DragValue::new(&mut self.n).range(1..=100_000));
                });
            }
            Source::Column => {
                let label = self.column.as_ref().and_then(|(id, c)| {
                    session
                        .project
                        .sheet(*id)
                        .map(|w| format!("{} · {c}", w.name))
                });
                egui::ComboBox::from_id_salt("evaluation_column")
                    .selected_text(label.as_deref().unwrap_or("Choose a column"))
                    .show_ui(ui, |ui| {
                        for sheet in session.project.workbooks.iter() {
                            for c in &sheet.columns {
                                let label = format!("{} · {}", sheet.name, c.meta.display_name());
                                ui.selectable_value(
                                    &mut self.column,
                                    Some((sheet.doc.id, c.meta.short_name.clone())),
                                    label,
                                );
                            }
                        }
                    });
            }
        }
        let mut action = None;
        ui.horizontal(|ui| {
            if ui.button("Run").clicked() {
                action = Some(true);
            }
            if ui.button("Cancel").clicked() {
                action = Some(false);
            }
        });
        action
    }
}

fn number(ui: &mut egui::Ui, label: &str, value: &mut f64) {
    ui.horizontal(|ui| {
        ui.label(label);
        ui.add(egui::DragValue::new(value).speed(0.1));
    });
}

impl NovaplotApp {
    pub(super) fn open_fit_evaluation(&mut self, target: EvaluationTarget, dataset: usize) {
        let workbench = if matches!(target, EvaluationTarget::Kept(_)) {
            None
        } else {
            self.session.fit_workbench.as_ref().map(|w| w.edit_id())
        };
        self.op_pane.open = false;
        self.fit_evaluation = Some(EvaluationPane {
            target,
            result: None,
            workbench,
            options: EvaluationOptions {
                dataset,
                ..Default::default()
            },
            source: Source::List,
            column: None,
            list: "0".into(),
            start: 0.0,
            stop: 1.0,
            n: 101,
            error: None,
        });
    }

    pub(super) fn edit_fit_evaluation(&mut self, record: usize) -> Result<(), String> {
        let r = &self.session.project.operations[record];
        let result = r
            .output_sheets
            .first()
            .copied()
            .ok_or("The evaluation result sheet was deleted.")?;
        let options: EvaluationOptions =
            serde_json::from_value(r.options.clone()).map_err(|e| e.to_string())?;
        self.open_fit_evaluation(EvaluationTarget::Kept(options.fit), options.dataset);
        let pane = self.fit_evaluation.as_mut().expect("opened");
        pane.result = Some(result);
        match &options.points {
            EvaluationPoints::List { values } => {
                pane.list = values
                    .iter()
                    .map(f64::to_string)
                    .collect::<Vec<_>>()
                    .join(", ")
            }
            EvaluationPoints::Column { sheet, column } => {
                pane.source = Source::Column;
                pane.column = Some((*sheet, column.clone()));
            }
            EvaluationPoints::Range { start, stop, n } => {
                pane.source = Source::Range;
                (pane.start, pane.stop, pane.n) = (*start, *stop, *n);
            }
        }
        pane.options = options;
        Ok(())
    }

    pub(super) fn close_fit_evaluation_row(&mut self, row: Option<usize>) {
        if self
            .fit_evaluation
            .as_ref()
            .is_some_and(|p| match p.target {
                EvaluationTarget::Row(i) | EvaluationTarget::GlobalRow(i) => {
                    row.is_none_or(|r| r <= i)
                }
                EvaluationTarget::Kept(_) => false,
            })
        {
            self.fit_evaluation = None;
        }
    }

    pub(super) fn open_fit_evaluation_record(&mut self, record: usize) -> Result<(), String> {
        let target = self
            .session
            .fit_evaluation_target(record)
            .ok_or("This fit cannot be evaluated.")?;
        let dataset = self
            .session
            .selected_fit_evaluation()
            .filter(|(t, _)| *t == target)
            .map_or(0, |(_, i)| i);
        self.open_fit_evaluation(target, dataset);
        Ok(())
    }

    pub(super) fn evaluate_fit_command(&mut self) -> Result<String, String> {
        let row = self
            .session
            .fit_workbench
            .as_ref()
            .and_then(|w| match w.mode {
                FitMode::Single => w.current.map(EvaluationTarget::Row),
                FitMode::Global => w
                    .mode_row
                    .filter(|&i| {
                        w.mode_rows.get(i).is_some_and(|t| {
                            t.options.mode == novaplot_session::operations::FitKind::Global
                        })
                    })
                    .map(EvaluationTarget::GlobalRow),
                _ => None,
            });
        let selected = self.session.selected_fit_evaluation();
        let (target, dataset) = if matches!(self.front_tab(), Some((_, Tab::Fit))) {
            row.map(|r| (r, 0)).or(selected)
        } else {
            selected.or(row.map(|r| (r, 0)))
        }
        .ok_or("Select a fitted curve or a row of the fit workbench.")?;
        self.open_fit_evaluation(target, dataset);
        Ok("Opened the fit evaluation pane.".into())
    }

    pub(super) fn fit_evaluation_ui(&mut self, ui: &mut egui::Ui) {
        let id = self.part_id("fit_evaluation");
        let Some(pane) = self.fit_evaluation.as_mut() else {
            return;
        };
        let datasets = match pane.target {
            EvaluationTarget::Row(_) => 1,
            EvaluationTarget::Kept(id) => self
                .session
                .project
                .operations
                .iter()
                .find(|r| r.op == "fit" && r.output_sheets.get(1) == Some(&id))
                .and_then(|r| r.options["plots"].as_array())
                .map_or(1, Vec::len),
            EvaluationTarget::GlobalRow(row) => self
                .session
                .fit_workbench
                .as_ref()
                .and_then(|w| w.mode_rows.get(row))
                .map_or(1, |r| r.options.plots.len()),
        };
        let action = egui::Panel::right(id)
            .resizable(true)
            .default_size(330.0)
            .size_range(260.0..=560.0)
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .show(ui, |ui| pane.form(ui, &self.session, datasets))
                    .inner
            })
            .inner;
        match action {
            Some(false) => self.fit_evaluation = None,
            Some(true) => self.run_fit_evaluation(),
            None => {}
        }
    }

    fn run_fit_evaluation(&mut self) {
        let Some(pane) = self.fit_evaluation.as_ref() else {
            return;
        };
        let (g0, b0) = (
            self.session.project.graphs.len(),
            self.session.project.workbooks.len(),
        );
        let result = pane.points().and_then(|points| {
            let options = EvaluationOptions {
                points,
                ..pane.options.clone()
            };
            if let Some(result) = pane.result {
                let i = self
                    .session
                    .project
                    .operations
                    .iter()
                    .position(|r| {
                        r.op == "fit.evaluate" && r.output_sheets.first() == Some(&result)
                    })
                    .ok_or("The evaluation result was deleted.")?;
                let options = serde_json::to_value(options).map_err(|e| e.to_string())?;
                return self.session.rerun_with(i, options);
            }
            if pane.workbench.is_some_and(|id| {
                self.session
                    .fit_workbench
                    .as_ref()
                    .is_none_or(|w| w.edit_id() != id)
            }) {
                return Err("The fit workbench changed. Reopen Evaluate on the row to use.".into());
            }
            self.session.evaluate_fit(pane.target, options)
        });
        match result {
            Ok(out) => {
                self.fit_evaluation = None;
                self.sync_tabs(g0, b0);
                self.open(Tab::Workbook(out.sheets[0]));
                if let Some(warning) = out.warnings.first() {
                    self.warn(format!("{} {warning}", out.message));
                } else {
                    self.info(out.message);
                }
            }
            Err(error) => {
                if let Some(pane) = &mut self.fit_evaluation {
                    pane.error = Some(error.clone());
                }
                self.fail_in_dialog(error);
            }
        }
    }

    pub(super) fn copy_fit_call(&mut self, row: usize, mode: bool) -> Result<String, String> {
        let args = crate::mcp::fit_calls::row_arguments(&self.session, row, mode)?;
        self.ctx
            .copy_text(serde_json::to_string_pretty(&args).map_err(|e| e.to_string())?);
        let message = "Copied fit_plot arguments as JSON.".to_owned();
        self.info(message.clone());
        Ok(message)
    }

    pub(super) fn copy_current_fit_call(&mut self) -> Result<String, String> {
        let w = self
            .session
            .fit_workbench
            .as_ref()
            .ok_or("The fit workbench is not open.")?;
        let mode = w.mode != FitMode::Single;
        let row = (if mode { w.mode_row } else { w.current })
            .ok_or("Select a row of the fit workbench.")?;
        self.copy_fit_call(row, mode)
    }
}
