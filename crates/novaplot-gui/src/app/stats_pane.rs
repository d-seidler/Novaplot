//! The Statistics menu on the operation pane (F-8, QOL-06): opening the pane on the analysis
//! of a menu entry (tests, models, time series, control charts, process capability) with the
//! selected columns (or those of the curve in front), and running it as
//! [`Session::run_test`] does, with its graphs and the report in View › Results.
//!
//! [`Session::run_test`]: novaplot_session::Session::run_test

use super::*;
use crate::op_forms::stats::{fit_layout, pane_analysis, pane_tests};
use crate::results_panel::LastResult;
use novaplot_session::operations::{analysis_of_op, analysis_op_id};
use novaplot_session::{StatFamily, StatTest};

impl NovaplotApp {
    /// Opens the pane for Statistics command `cmd` (see [`pane_analysis`]): the analysis it
    /// preselects, else the one last shown of its family, else the family's first.
    pub(super) fn open_stats_pane(&mut self, cmd: Cmd) -> Result<(), String> {
        let (family, preset) = pane_analysis(cmd).ok_or("Not a statistics command.")?;
        let tests = pane_tests(family);
        // The hypothesis tests start with the two-sample t-test, as the dialog did.
        let first = match family {
            StatFamily::Hypothesis => Some(StatTest::TTestTwo),
            _ => tests.first().copied(),
        };
        let test = preset
            .or_else(|| analysis_of_op(&self.op_pane.op).filter(|t| tests.contains(t)))
            .or(first)
            .ok_or("This menu entry has no analysis.")?;
        let op = analysis_op_id(test).ok_or("This analysis is not an operation.")?;
        // On a curve: its Y column; else the selected columns, without a selection the
        // numeric data columns (not X, not disregarded), as many as the test takes.
        let (sheet, columns) = match self
            .curve_in_front()
            .and_then(|(g, l, p)| self.session.curve_inputs(g, l, p, None).ok())
        {
            Some(inputs) => (inputs.sheet, inputs.columns),
            None => {
                let b = self.require_book()?;
                let wb = &self.session.project.workbooks[b];
                let selected = self.selected_columns(b);
                let picked: Vec<usize> = if selected.is_empty() {
                    use novaplot_data::ColumnRole;
                    use novaplot_session::InputKind;
                    let data: Vec<usize> = (0..wb.columns.len())
                        .filter(|&c| {
                            let col = &wb.columns[c];
                            !matches!(col.meta.role, ColumnRole::X | ColumnRole::Ignore)
                                && col.analysis_values().iter().any(|v| v.is_finite())
                        })
                        .collect();
                    let take = match test.input() {
                        // Quality charts: one column cut into subgroups, the values in time
                        // order, or the counts and the sample sizes.
                        InputKind::One
                        | InputKind::OneOrPaired
                        | InputKind::Subgroups
                        | InputKind::Individuals => 1,
                        InputKind::Two
                        | InputKind::Paired
                        | InputKind::Categories
                        | InputKind::Counts => 2,
                        _ => data.len(),
                    };
                    data.into_iter().take(take).collect()
                } else {
                    selected
                };
                let names = picked
                    .iter()
                    .filter_map(|&c| wb.columns.get(c))
                    .map(|c| c.meta.short_name.clone())
                    .collect();
                (wb.doc.id, names)
            }
        };
        self.op_pane.open(&self.session, op, sheet, columns, None)?;
        // Indexed data when a text (group) column is among the inputs.
        let wb = self
            .session
            .project
            .sheet(sheet)
            .ok_or("The input sheet no longer exists.")?;
        let pane = &mut self.op_pane;
        let groups = pane.columns.iter().any(|c| {
            wb.column(c)
                .is_some_and(|c| !c.analysis_values().iter().any(|v| v.is_finite()))
        });
        if let Some(v) = pane.options.get_mut("indexed") {
            *v = serde_json::Value::Bool(groups);
        }
        fit_layout(wb, test, &mut pane.columns, &mut pane.options);
        Ok(())
    }

    /// Runs the statistics analysis the pane shows as a new result: the report (and data)
    /// sheets as its operation records them, and the graphs of the analysis, as one undo step.
    /// The report opens and shows in View › Results; on failure the error stays in the pane.
    pub(super) fn run_stats_pane(&mut self) {
        let pane = &self.op_pane;
        let (op, options) = (pane.op.clone(), pane.options.clone());
        let (g0, b0) = (
            self.session.project.graphs.len(),
            self.session.project.workbooks.len(),
        );
        let ran = self
            .session
            .test_spec_of(&op, &pane.inputs(), &options)
            .and_then(|spec| Ok((spec.test, self.session.run_test(&spec)?)));
        match ran {
            Ok((test, sheet)) => {
                self.session.prefs.set_last_options(&op, options);
                self.op_pane.open = false;
                // Opens the report sheet (the session made it active).
                self.sync_tabs(g0, b0);
                let wb = &self.session.project.workbooks[sheet];
                let conclusion = wb
                    .metadata
                    .iter()
                    .find(|(k, _)| k == "conclusion")
                    .map_or(String::new(), |(_, v)| v.clone());
                let message = format!("{}: {conclusion}", wb.name);
                if let Some(r) = self.session.record_of_column(sheet, 0) {
                    self.results.set(LastResult {
                        title: test.label().to_owned(),
                        message: message.clone(),
                        warnings: Vec::new(),
                        sheets: self.session.project.operations[r].output_sheets.clone(),
                    });
                }
                self.info(message);
            }
            Err(e) => {
                self.op_pane.error = Some(e.clone());
                self.fail_in_dialog(e);
            }
        }
    }
}
