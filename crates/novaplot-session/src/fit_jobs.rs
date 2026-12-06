//! Background fits use stable document ids when applying their results.

use crate::fit_modes::global_trial;
use crate::fitting::fit_trial;
use crate::jobs::{JobId, JobKind};
use crate::{
    DocId, FitOutcome, FitRequest, GlobalFitOutcome, GlobalFitRequest, OpResult, Session,
    SurfaceFitOutcome, SurfaceFitRequest, SurfaceSource,
};

impl Session {
    /// Documents used by a fit, including a plot's separately assigned X or error columns.
    pub(crate) fn fit_documents(
        &self,
        graph: usize,
        plots: &[(usize, usize)],
    ) -> OpResult<Vec<DocId>> {
        let g = self.graph(graph)?;
        let mut docs = vec![g.doc.id];
        for &(layer, plot) in plots {
            let p = g
                .layers
                .get(layer)
                .and_then(|l| l.plots.get(plot))
                .ok_or_else(|| format!("Graph {graph} has no plot layer:{layer}/plot:{plot}."))?;
            for (_, book, _) in p.data_refs() {
                if let Some(w) = self.project.source_sheet(book)
                    && !docs.contains(&w.doc.id)
                {
                    docs.push(w.doc.id);
                }
            }
        }
        Ok(docs)
    }

    /// Runs [`Self::fit_plot`] as a job and delivers the kept fit on the owner's thread.
    pub fn spawn_fit_plot(
        &mut self,
        graph: usize,
        layer: usize,
        plot: usize,
        request: FitRequest,
        finished: impl FnOnce(FitOutcome) + Send + 'static,
    ) -> OpResult<JobId> {
        let mut docs = self.fit_documents(graph, &[(layer, plot)])?;
        docs.extend(request.comparison.validation.documents(self)?);
        docs.sort_unstable();
        docs.dedup();
        let id = self.graph(graph)?.doc.id;
        Ok(self.spawn_job(
            format!("Fit {}", request.function),
            JobKind::Run,
            &docs,
            move |project, progress| {
                let trial = progress.analysis(0.0, 1.0, |p| {
                    fit_trial(project, graph, layer, plot, &request, &[], Some(p))
                })?;
                Ok(Box::new(move |s| {
                    let graph = s
                        .project
                        .graph_pos(id)
                        .ok_or("The graph of the fit is gone.")?;
                    let out = s.fit_commit(graph, layer, plot, &trial)?;
                    let msg = out.message.clone();
                    finished(out);
                    Ok(msg)
                }))
            },
        ))
    }

    /// Runs [`Self::odr_fit_plot`] as a job and delivers the kept fit on the owner's thread.
    pub fn spawn_odr_fit(
        &mut self,
        graph: usize,
        layer: usize,
        plot: usize,
        request: FitRequest,
        x_error: Option<String>,
        finished: impl FnOnce(FitOutcome) + Send + 'static,
    ) -> OpResult<JobId> {
        let docs = self.fit_documents(graph, &[(layer, plot)])?;
        Ok(self.spawn_job(
            format!("Fit {}", request.function),
            JobKind::Run,
            &docs,
            move |project, progress| {
                let snapshot = Self::new(project.clone());
                let apply = progress.analysis(0.0, 1.0, |p| {
                    snapshot.prepare_odr_fit(
                        graph,
                        layer,
                        plot,
                        &request,
                        x_error.as_deref(),
                        Some(p),
                    )
                })?;
                Ok(Box::new(move |s| {
                    let out = apply(s)?;
                    let msg = out.message.clone();
                    finished(out);
                    Ok(msg)
                }))
            },
        ))
    }

    /// Runs [`Self::global_fit_plots`] as a job, including both fits of a dataset comparison.
    pub fn spawn_global_fit(
        &mut self,
        graph: usize,
        request: GlobalFitRequest,
        finished: impl FnOnce(GlobalFitOutcome) + Send + 'static,
    ) -> OpResult<JobId> {
        let docs = self.fit_documents(graph, &request.plots)?;
        let id = self.graph(graph)?.doc.id;
        Ok(self.spawn_job(
            format!("Global fit {}", request.function),
            JobKind::Run,
            &docs,
            move |project, progress| {
                let trial = progress.analysis(0.0, 1.0, |p| {
                    global_trial(project, graph, &request, &[], Some(p))
                })?;
                Ok(Box::new(move |s| {
                    let graph = s
                        .project
                        .graph_pos(id)
                        .ok_or("The graph of the fit is gone.")?;
                    let out = s.commit_global_fit(graph, &request, trial)?;
                    let msg = out.message.clone();
                    finished(out);
                    Ok(msg)
                }))
            },
        ))
    }

    /// Runs [`Self::fit_surface`] as a job, solving and evaluating the grid on the worker.
    pub fn spawn_surface_fit(
        &mut self,
        source: SurfaceSource,
        request: SurfaceFitRequest,
        finished: impl FnOnce(SurfaceFitOutcome) + Send + 'static,
    ) -> OpResult<JobId> {
        self.project.assign_ids();
        let (inputs, options) =
            crate::fit_modes::surface_options(&self.project, &source, &request)?;
        let docs = match source {
            SurfaceSource::Columns { book, .. } => vec![self.workbook(book)?.doc.id],
            SurfaceSource::Plot { graph, layer, plot } => {
                self.fit_documents(graph, &[(layer, plot)])?
            }
        };
        Ok(self.spawn_job(
            format!("Surface fit {}", request.function),
            JobKind::Run,
            &docs,
            move |project, progress| {
                let trial = progress.analysis(0.0, 1.0, |p| {
                    crate::fit_modes::surface_trial(project, &source, &request, &[], Some(p))
                })?;
                Ok(Box::new(move |s| {
                    let out = s.commit_surface_fit(inputs, options, trial)?;
                    let msg = out.message.clone();
                    finished(out);
                    Ok(msg)
                }))
            },
        ))
    }
}
