//! Cancellable runs and parameter changes from the analysis pane.

use super::{FitOptions, Inputs, Json, OpOutcome, operation, read_options, timeseries};
use crate::jobs::{JobId, JobKind};
use crate::{OpResult, Session, StatTest};

impl Session {
    /// Validates and captures every fit source and its graph as well as the primary sheet.
    pub(super) fn operation_job_inputs(
        &self,
        op: &str,
        inputs: &Inputs,
        options: &Json,
    ) -> OpResult<Vec<crate::DocId>> {
        inputs.resolve(&self.project)?;
        let mut docs = vec![inputs.sheet];
        if op == "fit" {
            let (g, plots) = read_options::<FitOptions>(options)?.target(&self.project, inputs)?;
            docs.extend(self.fit_documents(g, &plots)?);
        }
        docs.sort_unstable();
        docs.dedup();
        Ok(docs)
    }

    /// Runs a long pane analysis on a snapshot. A new ARIMA result includes its graphs.
    /// A parameter change replaces the recorded result in place. `finished` receives the
    /// applied outcome on the owner's thread, for navigation and the results panel.
    pub fn spawn_analysis(
        &mut self,
        op: &str,
        inputs: Inputs,
        options: Json,
        record: Option<usize>,
        finished: impl FnOnce(&Session, &OpOutcome) + Send + 'static,
    ) -> OpResult<JobId> {
        let operation = operation(op)?;
        let original = record.map(|i| self.record(i).cloned()).transpose()?;
        let inputs = original.as_ref().map_or(inputs, |r| r.inputs.clone());
        let mut docs = self.operation_job_inputs(op, &inputs, &options)?;
        if let Some(r) = &original {
            if r.op != op {
                return Err("The operation record changed. Open its parameters again.".into());
            }
            docs.extend(&r.output_sheets);
        }
        let label = operation.undo_label(&options);
        let id = operation.id();
        Ok(
            self.spawn_job(label, JobKind::Run, &docs, move |project, progress| {
                let (output, graphs) = if id == "timeseries.arima" && record.is_none() {
                    let restricted = inputs.restricted(project)?;
                    let arima = read_options::<timeseries::ArimaOptions>(&options)?;
                    let opts = timeseries::stat_options(
                        &serde_json::to_value(arima).map_err(|e| e.to_string())?,
                    )?;
                    let (out, graphs) = timeseries::compute(
                        restricted.as_ref().unwrap_or(project),
                        &inputs,
                        StatTest::Arima,
                        id,
                        &opts,
                        progress,
                    )?;
                    (out, Some(graphs))
                } else {
                    (
                        operation.compute_in_range(project, &inputs, &options, progress)?,
                        None,
                    )
                };
                Ok(Box::new(move |s| {
                    let outcome = match (record, graphs) {
                        (Some(i), _) => {
                            if s.project.operations.get(i) != original.as_ref() {
                                return Err(
                                    "The operation record changed. Open its parameters again."
                                        .into(),
                                );
                            }
                            s.apply_rerun(i, options, output)?
                        }
                        (_, Some(graphs)) => s.group(operation.label(), |s| {
                            let out = s.apply_output(id, inputs, options, output)?;
                            s.finish_time_series(&out, graphs, operation.label())?;
                            Ok(out)
                        })?,
                        _ => s.apply_output(id, inputs, options, output)?,
                    };
                    finished(s, &outcome);
                    Ok(outcome.message)
                }))
            }),
        )
    }
}
