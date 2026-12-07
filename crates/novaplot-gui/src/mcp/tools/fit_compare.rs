//! MCP access to fit comparison settings, diagnostics and error contours.

use super::analysis::workbench_row;
use super::*;
use novaplot_session::FitTrial;
use novaplot_session::fit_compare::ValidationSource;
use novaplot_session::fit_results::FitColumn;
use novaplot_session::fit_workbench::{FitTarget, FitWorkbench};

fn validation(s: &Session, arg: &Json) -> Result<ValidationSource, String> {
    match arg.get("kind").and_then(Json::as_str) {
        Some("none") => Ok(ValidationSource::None),
        Some("excluded") => Ok(ValidationSource::Excluded),
        Some("plot") => {
            let (layer, plot) = plot_ref(arg)?;
            let g = if let Some(id) = arg.get("graph_id").and_then(Json::as_u64) {
                s.project
                    .graph_pos(novaplot_core::DocId(id))
                    .ok_or("The validation graph no longer exists.")?
            } else {
                graph_index(s, arg)?
            };
            let graph = &s.project.graphs[g];
            graph
                .layers
                .get(layer)
                .and_then(|l| l.plots.get(plot))
                .ok_or("The validation plot no longer exists.")?;
            Ok(ValidationSource::Plot {
                target: FitTarget {
                    graph: graph.doc.id,
                    layer,
                    plot,
                },
            })
        }
        _ if arg.is_null() => Ok(ValidationSource::None),
        _ => Err("'validation' needs kind none, excluded or plot.".into()),
    }
}

pub(super) fn request_args(
    s: &Session,
    args: &Json,
    request: &mut FitRequest,
) -> Result<(), String> {
    if let Some(value) = args.get("exclusion_rules") {
        request.comparison.rules = serde_json::from_value(value.clone())
            .map_err(|e| format!("Invalid exclusion rules: {e}."))?;
    }
    if let Some(value) = args.get("validation") {
        request.comparison.validation = validation(s, value)?;
    }
    if let Some(value) = args.get("fit_name") {
        request.comparison.name = value
            .as_str()
            .ok_or("'fit_name' must be a string.")?
            .trim()
            .to_owned();
    }
    Ok(())
}

pub(super) fn table(w: &FitWorkbench, k: f64) -> Vec<Json> {
    let akaike = w.akaike();
    w.rows.iter().enumerate().map(|(i, t)| {
        let value = |c| num_json(w.comparison_value(i, c, akaike[i]));
        json!({
            "row": i, "function": t.function, "name": t.request.comparison.name,
            "nonparametric": t.nonparametric.is_some(),
            "r_squared": value(FitColumn::RSquared), "adj_r_squared": value(FitColumn::AdjustedRSquared),
            "rss": value(FitColumn::Sse), "sse": value(FitColumn::Sse),
            "rmse": value(FitColumn::Rmse), "dfe": value(FitColumn::Dfe),
            "reduced_chi2": value(FitColumn::ReducedChi2),
            "aic": value(FitColumn::Aic), "bic": value(FitColumn::Bic),
            "delta_aic": value(FitColumn::DeltaAic), "akaike_weight": value(FitColumn::AkaikeWeight),
            "dimmed": akaike[i].0 > 10.0,
            "suggested_outliers": t.suggested_outliers(k).collect::<Vec<_>>(),
            "excluded_points": t.excluded_points,
            "effective_dof": t.nonparametric.as_ref().and_then(|f| f.effective_dof),
            "smoothing": t.nonparametric.as_ref().and_then(|f| f.smoothing),
            "validation_sse": value(FitColumn::ValidationSse), "validation_rmse": value(FitColumn::ValidationRmse),
            "validation": t.validation,
            "request": fit_request_json(&t.request),
            "robust_iterations": t.result.robust_iterations, "robust_converged": t.result.robust_converged,
        })
    }).collect()
}

pub(super) fn action(
    s: &mut Session,
    action: &str,
    args: &Json,
    poll_contour: bool,
) -> Result<Option<Json>, String> {
    let w = s.fit_workbench.as_ref().expect("open");
    let row = || workbench_row(args, action);
    let current = || -> Result<usize, String> {
        opt_index(args, "row")?
            .or(w.current)
            .ok_or_else(|| "Choose a fit row.".into())
    };
    let result = match action {
        "select" => {
            let row = row()?;
            w.comparison_row(row)?;
            s.fit_workbench.as_mut().expect("open").current = Some(row);
            json!({"row": row})
        }
        "rename" => {
            let row = row()?;
            s.workbench_rename(row, arg_str(args, "fit_name")?.to_owned())?;
            json!({"row": row, "name": s.fit_workbench.as_ref().expect("open").rows[row].request.comparison.name})
        }
        "set_destination" => {
            let id = arg_str(args, "destination")?;
            let message = s.workbench_set_destination(destination(id)?)?;
            json!({"destination": id, "message": message})
        }
        "set_columns" => {
            let columns: Vec<FitColumn> = serde_json::from_value(
                args.get("columns")
                    .cloned()
                    .ok_or("'set_columns' needs 'columns'.")?,
            )
            .map_err(|e| format!("Invalid fit table columns: {e}."))?;
            s.workbench_set_columns(&columns);
            json!({"columns": s.workbench_columns()})
        }
        "set_rules" | "set_validation" => {
            let key = if action == "set_rules" {
                "exclusion_rules"
            } else {
                "validation"
            };
            if args.get(key).is_none() {
                return Err(format!("'{action}' needs '{key}'."));
            }
            let mut r = w.request.clone();
            request_args(s, args, &mut r)?;
            s.workbench_set_request(r.clone())?;
            json!({"request": fit_request_json(&r)})
        }
        "exclude_suggested" | "try_robust" => {
            let source = current()?;
            let row = s.workbench_outlier_variant(source, action == "try_robust")?;
            let table = table(
                s.fit_workbench.as_ref().expect("open"),
                s.prefs.get().fit_outlier_threshold,
            );
            json!({"row": row, "source_row": source, "table": table})
        }
        "correlation" => {
            let row = current()?;
            let t = w.comparison_row(row)?;
            let names: Vec<_> = t.parameters.iter().map(|p| &p.name).collect();
            let mut matrix = Vec::new();
            for i in 0..names.len() {
                matrix.push(
                    (0..names.len())
                        .map(|j| {
                            if [i, j]
                                .into_iter()
                                .all(|k| t.result.correlation[k * names.len() + k] > 0.0)
                            {
                                num_json(t.result.correlation[i * names.len() + j])
                            } else {
                                Json::Null
                            }
                        })
                        .collect::<Vec<_>>(),
                );
            }
            let warnings: Vec<_> = t
                .correlation_warnings()
                .into_iter()
                .map(|pair| json!({"pair": pair, "message": pair.message()}))
                .collect();
            json!({"row": row, "parameters": names, "matrix": matrix, "warnings": warnings})
        }
        "diagnostics" => {
            let row = current()?;
            let t = w.comparison_row(row)?;
            diagnostics(row, t, s.prefs.get().fit_outlier_threshold, args)?
        }
        "start_contour" => {
            let row = current()?;
            let axes: [usize; 2] = serde_json::from_value(
                args.get("parameter_indices")
                    .cloned()
                    .ok_or("'start_contour' needs 'parameter_indices'.")?,
            )
            .map_err(|_| "'parameter_indices' must be two zero-based coefficient indices.")?;
            json!({"job": s.workbench_start_contour(row, axes)?})
        }
        "get_contour" if poll_contour => {
            let pending = w.contour_job;
            for end in s.poll_jobs() {
                match end {
                    novaplot_session::jobs::JobEnd::Failed { id, error, .. }
                        if Some(id) == pending =>
                    {
                        return Err(error);
                    }
                    novaplot_session::jobs::JobEnd::Stale { id, .. } if Some(id) == pending => {
                        return Err("The fit data changed while computing the contour.".into());
                    }
                    _ => {}
                }
            }
            let w = s.fit_workbench.as_ref().expect("open");
            json!({"job": w.contour_job, "contour": w.contour})
        }
        "get_contour" => json!({"job": w.contour_job, "contour": w.contour}),
        "cancel_contour" => {
            s.workbench_cancel_contour();
            json!({"cancelled": true})
        }
        _ => return Ok(None),
    };
    Ok(Some(result))
}

fn diagnostics(row: usize, t: &FitTrial, threshold: f64, args: &Json) -> Result<Json, String> {
    use novaplot_plot::stats::{bin_counts, bin_edges, qq_line, qq_points, sorted_finite};
    let d = t.diagnostics;
    let verdict = |random: Option<bool>| match random {
        Some(true) => "residuals look random",
        Some(false) => "systematic misfit: try another model",
        None => "verdict unavailable",
    };
    let view = match args.get("residual_view").and_then(Json::as_str) {
        None => Json::Null,
        Some("histogram") => {
            let sorted = sorted_finite(&t.result.residuals);
            let edges = bin_edges(
                &sorted,
                novaplot_plot::stat_style::BinRule::Count,
                sorted.len().isqrt().clamp(4, 30),
                0.0,
                None,
            );
            json!({"kind": "histogram", "edges": edges, "counts": bin_counts(&sorted, &edges)})
        }
        Some("qq") => {
            let sorted = sorted_finite(&t.result.residuals);
            json!({"kind": "qq", "points": qq_points(&sorted), "line": qq_line(&sorted)})
        }
        Some(_) => return Err("'residual_view' must be histogram or qq.".into()),
    };
    Ok(json!({
        "row": row,
        "point_indices": t.point_indices,
        "residuals": t.result.residuals,
        "studentised_residuals": t.result.studentised,
        "leverage": t.result.leverage,
        "suggested_outliers": t.suggested_outliers(threshold).collect::<Vec<_>>(),
        "durbin_watson": {"statistic": d.durbin_watson, "verdict": verdict(d.durbin_watson_random)},
        "runs": {"count": d.runs.map(|r| r.runs), "p": d.runs.map(|r| r.p_value), "verdict": verdict(d.runs.map(|r| r.p_value >= 0.05))},
        "shapiro_wilk": {"p": d.shapiro_wilk_p, "verdict": match d.shapiro_wilk_p {
            Some(p) if p < 0.05 => "residuals depart from normality",
            Some(_) => "residuals look normal",
            None => "verdict unavailable",
        }},
        "residual_view": view,
    }))
}

/// The destination of kept fits named `id` (`book`, `new_book`, `data_sheet`).
pub(super) fn destination(
    id: &str,
) -> Result<novaplot_session::operations::FitDestination, String> {
    use novaplot_session::operations::FitDestination;
    FitDestination::ALL
        .iter()
        .copied()
        .find(|d| d.key() == id)
        .ok_or_else(|| {
            let ids: Vec<&str> = FitDestination::ALL.iter().map(|d| d.key()).collect();
            format!(
                "Unknown destination '{id}'. Destinations: {}.",
                ids.join(", ")
            )
        })
}
