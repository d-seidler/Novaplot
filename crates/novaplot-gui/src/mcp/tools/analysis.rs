//! Tools for fitting, statistics, signal processing, peaks, gridding and column math.

use super::*;
use novaplot_session::analysis::fit::nonparametric::NonparametricKind;

/// Runs tool `name` if it belongs to this group (`None` otherwise).
pub(super) fn call(host: &mut dyn Host, name: &str, args: &Json) -> Result<Option<String>, String> {
    let out = match name {
        "list_operations" => {
            let s = host.session();
            let ops: Vec<Json> = novaplot_session::operations::OPERATIONS
                .iter()
                .map(|o| {
                    let schema = o.options_schema();
                    let defaults = o.default_options();
                    json!({
                        "id": o.id(), "label": o.label(), "description": o.description(),
                        "options": schema.props.iter().map(|p| json!({
                            "key": p.key, "label": p.label, "help": p.help,
                            "default": defaults.get(p.key),
                        })).collect::<Vec<_>>(),
                    })
                })
                .collect();
            let records: Vec<Json> = s
                .project
                .operations
                .iter()
                .enumerate()
                .map(|(i, r)| {
                    json!({
                        "record": i, "operation": r.op, "options": r.options, "mode": r.mode.id(),
                        "workbook": s.project.sheet(r.inputs.sheet).map(|w| w.name.clone()),
                        "columns": r.inputs.columns, "x": r.inputs.x, "outputs": r.outputs,
                    })
                })
                .collect();
            pretty(&json!({ "operations": ops, "records": records }))
        }
        "run_operation" | "preview_operation" => {
            let s = host.session();
            let op = arg_str(args, "operation")?.to_owned();
            // With a plot: on that curve, the result drawn into the curve's layer.
            let curve = match args.get("plot").filter(|p| !p.is_null()) {
                Some(_) => Some((graph_index(s, args)?, plot_ref(args)?)),
                None => None,
            };
            let inputs = match curve {
                Some((g, (l, p))) if args.get("columns").is_none() => {
                    s.curve_inputs(g, l, p, range_arg(args)?)?
                }
                _ => operation_inputs(s, args)?,
            };
            let options = args.get("options").cloned().unwrap_or(Json::Null);
            if name == "preview_operation" {
                let out = s.preview_operation(&op, &inputs, &options)?;
                let cols: Vec<Json> = out
                    .columns
                    .iter()
                    .map(|c| {
                        let v = c.analysis_values();
                        json!({ "long_name": c.meta.long_name, "comments": c.meta.comments,
                                "rows": v.len(), "first": v.iter().take(10).map(|x| json!(x)).collect::<Vec<_>>() })
                    })
                    .collect();
                pretty(
                    &json!({ "columns": cols, "warnings": out.warnings, "note": "Nothing was changed." }),
                )
            } else {
                let out = match curve {
                    Some((g, (l, _))) => s.run_operation_into_layer(&op, inputs, options, g, l)?,
                    None => s.run_operation(&op, inputs, options)?,
                };
                let msg = format!(
                    "{} (record {}).",
                    out.message.trim_end_matches('.'),
                    out.record
                );
                host.on_tool_call(name, &msg);
                msg
            }
        }
        "rerun_operation" => {
            let s = host.session();
            let record = opt_index(args, "record")?.ok_or("Missing integer argument 'record'.")?;
            let mut msgs = Vec::new();
            if let Some(m) = args.get("mode").and_then(Json::as_str) {
                let mode = novaplot_session::operations::Mode::from_id(m)
                    .ok_or_else(|| format!("Unknown mode '{m}': use auto, manual or frozen."))?;
                msgs.push(s.set_record_mode(record, mode)?);
            }
            if args.get("workbook").is_some() || args.get("columns").is_some() {
                let inputs = operation_inputs(s, args)?;
                msgs.push(s.repeat_on(record, inputs)?.message);
            } else if args.get("options").is_some() || msgs.is_empty() {
                let out = match args.get("options") {
                    Some(o) => {
                        // Given options change only those; the others stay as recorded.
                        let mut merged = s
                            .project
                            .operations
                            .get(record)
                            .map(|r| r.options.clone())
                            .unwrap_or(Json::Null);
                        if let (Some(m), Some(o)) = (merged.as_object_mut(), o.as_object()) {
                            for (k, v) in o {
                                m.insert(k.clone(), v.clone());
                            }
                        }
                        s.rerun_with(record, merged)?
                    }
                    None => s.rerun(record)?,
                };
                msgs.push(out.message);
            }
            let msg = msgs.join(" ");
            host.on_tool_call(name, &msg);
            msg
        }
        "list_fit_functions" => {
            let q = args
                .get("query")
                .and_then(Json::as_str)
                .unwrap_or("")
                .to_lowercase();
            if args.get("surface").and_then(Json::as_bool) == Some(true) {
                let list: Vec<Json> = library::surface_functions()
                    .iter()
                    .filter(|f| {
                        q.is_empty()
                            || [f.id, f.name, f.description]
                                .iter()
                                .any(|s| s.to_lowercase().contains(&q))
                    })
                    .map(|f| {
                        json!({
                            "id": f.id,
                            "kind": "surface",
                            "name": f.name,
                            "formula": f.formula,
                            "description": f.description,
                            "params": f.params.iter().map(|p| json!({
                                "name": p.name,
                                "description": p.description,
                                "lower": p.lower,
                                "upper": p.upper,
                            })).collect::<Vec<_>>(),
                        })
                    })
                    .collect();
                return Ok(Some(pretty(&Json::Array(list))));
            }
            // The model list of the fit workbench: user functions first, then the library.
            let s = host.session();
            let list: Vec<Json> = novaplot_session::fit_workbench::fit_models(&s.project, &q)
                .iter()
                .filter_map(|m| match user_function_id(&m.id) {
                    Some(uid) => s.user_function(uid).map(user_function_json),
                    None => Some(json!({
                            "id": m.id,
                            "kind": m.kind,
                            "name": m.name,
                            "category": m.category,
                            "formula": (!m.formula.is_empty()).then_some(&m.formula),
                            "description": m.description,
                            "params": library::by_id(&m.id).into_iter().flat_map(|f| f.params).map(|p| json!({
                                "name": p.name,
                                "description": p.description,
                                "lower": p.lower,
                                "upper": p.upper,
                            })).collect::<Vec<_>>(),
                        })),
                })
                .collect();
            pretty(&Json::Array(list))
        }
        "define_fit_function" => {
            let f = user_function_arg(args)?;
            let s = host.session();
            let id = s.define_user_function(f)?;
            let f = s.user_function(&id).ok_or("The function was not stored.")?;
            let out = user_function_json(f);
            host.on_tool_call(name, &format!("Defined the fit function {id}."));
            pretty(&out)
        }
        "fit_plot" => {
            let s = host.session();
            let mode = match args.get("mode") {
                None | Some(Json::Null) => FitMode::Single,
                Some(Json::String(m)) => FitMode::from_id(m).ok_or_else(|| {
                    format!("Unknown fit mode '{m}'. Use one of: single, global, odr, surface.")
                })?,
                Some(v) => return Err(format!("'mode' must be a string, got {v}.")),
            };
            let mut coverage = FitRequest::default();
            fit_coverage_args(args, &mut coverage)?;
            super::fit_compare::request_args(s, args, &mut coverage)?;
            if let Some(v) = args.get("solver").filter(|v| !v.is_null()) {
                coverage.solver = serde_json::from_value(v.clone())
                    .map_err(|e| format!("Invalid solver settings: {e}."))?;
                coverage.solver.validate()?;
            }
            if mode != FitMode::Single
                && (opt_bool(args, "center_scale")?.unwrap_or(false)
                    || args.get("smoothing").is_some_and(|p| !p.is_null()))
            {
                return Err(
                    "Centering and scaling or smoothing are available in single-curve mode.".into(),
                );
            }
            if mode != FitMode::Single
                && (coverage.robust != Default::default()
                    || coverage.band != Default::default()
                    || coverage.solver != Default::default()
                    || coverage.comparison != Default::default())
            {
                return Err(
                    "Robust fitting, bands and solver settings are available in single-curve mode."
                        .into(),
                );
            }
            if matches!(mode, FitMode::Global | FitMode::Surface)
                && let Some(row) = opt_index(args, "keep")?
            {
                return keep_mode_tool(host, name, args, mode, row).map(Some);
            }
            match mode {
                FitMode::Global => return fit_global_tool(host, name, args).map(Some),
                FitMode::Surface => return fit_surface_tool(host, name, args).map(Some),
                FitMode::Single | FitMode::Odr => {}
            }
            let gi = graph_index(s, args)?;
            let (layer, plot) = plot_ref(args)?;
            let x_range = x_range_arg(args)?;
            let weights = match args.get("error_column").and_then(Json::as_str) {
                Some(c) => FitWeighting::Instrumental(c.to_owned()),
                None => FitWeighting::None,
            };
            if args.get("suggest").and_then(Json::as_bool) == Some(true) {
                // QOL-04: rank the library models; nothing changes.
                let request = FitRequest {
                    weights,
                    x_range,
                    ..FitRequest::default()
                };
                let ranks = s.fit_suggest(gi, layer, plot, &request)?;
                let best = ranks.first().map_or(f64::NAN, |m| m.aic);
                let list: Vec<Json> = ranks
                    .iter()
                    .map(|m| {
                        json!({ "id": m.id, "name": m.name, "aic": num_json(m.aic),
                            "delta_aic": num_json(m.aic - best), "r_squared": num_json(m.r_squared),
                            "params": m.params })
                    })
                    .collect();
                let msg = match ranks.first() {
                    Some(m) => format!(
                        "Suggested {} for this plot (best AIC of a quick fit).",
                        m.id
                    ),
                    None => "No library function could be fitted to this plot.".into(),
                };
                host.on_tool_call(name, &msg);
                return Ok(Some(pretty(&json!({
                    "best": ranks.first().map(|m| m.id.clone()),
                    "ranking": list,
                    "note": "Quick fits with a bounded number of iterations; nothing was fitted into the project. Fit a model with 'function', or compare some with 'try': true.",
                }))));
            }
            let keep = args.get("keep").and_then(Json::as_u64);
            let try_only = args.get("try").and_then(Json::as_bool).unwrap_or(false);
            let mut request = FitRequest {
                weights,
                x_range,
                smoothing: match args.get("smoothing") {
                    None | Some(Json::Null) => None,
                    Some(p) => Some(
                        p.as_f64()
                            .filter(|p| (0.0..=1.0).contains(p))
                            .ok_or("'smoothing' must be a number between 0 and 1.")?,
                    ),
                },
                center_scale: opt_bool(args, "center_scale")?.unwrap_or(false),
                excluded: args
                    .get("excluded")
                    .filter(|v| !v.is_null())
                    .map(|v| {
                        serde_json::from_value(v.clone())
                            .map_err(|_| "'excluded' must be an array of point indices.")
                    })
                    .transpose()?
                    .unwrap_or_default(),
                ..coverage
            };
            // 'keep' takes the model from the kept row; 'function' is only needed otherwise.
            let id = match (keep, args.get("function").and_then(Json::as_str)) {
                (Some(_), None) => None,
                _ => Some(arg_str(args, "function")?),
            };
            let given = args.get("params").filter(|p| !p.is_null());
            if let Some(id) = id
                && let Some(uid) = user_function_id(id)
            {
                let f = s.user_function(uid).ok_or_else(|| {
                    format!(
                        "There is no user fit function '{uid}'. See list_fit_functions or define one with define_fit_function."
                    )
                })?;
                request.function = format!("{USER_PREFIX}{}", f.id);
                if let Some(p) = given {
                    let specs =
                        param_specs_with(&request.function, &f.param_names(), f.specs(), p)?;
                    request.params = Some(specs);
                }
            } else if let Some(kind) = id.and_then(NonparametricKind::from_id) {
                if given.is_some() {
                    return Err("Nonparametric models have no coefficients.".into());
                }
                request.function = kind.id().into();
            } else if let Some(id) = id {
                let f = library::by_id(id).ok_or_else(|| {
                    format!("There is no fit function '{id}'. See list_fit_functions.")
                })?;
                request.function = f.id.to_owned();
                if let Some(p) = given {
                    let data = s.fit_data(gi, layer, plot, &request)?;
                    request.params = Some(fit_params(
                        f,
                        p,
                        &f.initial_guess(&request.model_x(&data.x)?, &data.y),
                    )?);
                }
            }
            if (try_only || keep.is_some()) && mode != FitMode::Single {
                return Err("'try' and 'keep' work with mode single.".into());
            }
            if try_only || keep.is_some() {
                // The fit workbench of this curve (a new one if it shows another curve).
                let gid = s.project.graphs[gi].doc.id;
                let same = s.fit_workbench.as_ref().is_some_and(|w| {
                    (w.target.graph, w.target.layer, w.target.plot) == (gid, layer, plot)
                });
                if !same {
                    if keep.is_some() {
                        return Err("There is no table of fits for this plot: try models with 'try': true first.".into());
                    }
                    s.workbench_open(gi, layer, plot, &request.function)?;
                } else if try_only {
                    let current = &s.fit_workbench.as_ref().expect("same").request.comparison;
                    if args.get("exclusion_rules").is_none() {
                        request.comparison.rules.clone_from(&current.rules);
                    }
                    if args.get("validation").is_none() {
                        request.comparison.validation = current.validation;
                    }
                    if args.get("fit_name").is_none()
                        && s.fit_workbench.as_ref().is_some_and(|w| {
                            w.record.is_some() && w.request.function == request.function
                        })
                    {
                        request.comparison.name.clone_from(&current.name);
                    }
                }
            }
            if try_only {
                s.workbench_set_mode(FitMode::Single)?;
                let row = if args.get("excluded").is_some_and(|v| !v.is_null()) {
                    s.workbench_try_requested(request)?
                } else {
                    s.workbench_try(request)?
                };
                let w = s.fit_workbench.as_ref().expect("open");
                let t = &w.rows[row];
                let r = &t.result;
                let rows = super::fit_compare::table(w, s.prefs.get().fit_outlier_threshold);
                let msg = format!(
                    "Tried {} (row {row}); nothing was added to the project.",
                    t.function
                );
                let report = json!({
                    "row": row,
                    "function": t.function,
                    "formula": t.formula,
                    "parameters": parameters_json(&t.parameters),
                    "request": fit_request_json(&t.request),
                    "point_indices": t.point_indices,
                    "robust_weights": r.robust_weights,
                    "at_bound": r.at_bound,
                    "statistics": {
                        "n": r.n_used, "dof": r.dof,
                        "effective_dof": t.nonparametric.as_ref().and_then(|f| f.effective_dof),
                        "smoothing": t.nonparametric.as_ref().and_then(|f| f.smoothing),
                        "rss": num_json(r.rss),
                        "reduced_chi2": num_json(r.reduced_chi2), "r_squared": num_json(r.r_squared),
                        "adj_r_squared": num_json(r.adj_r_squared), "rmse": num_json(t.rmse),
                        "residual_sd": num_json(residual_sd(r.rss, r.dof)),
                        "aic": num_json(r.aic), "bic": num_json(r.bic), "status": r.status.to_string(),
                        "robust_iterations": r.robust_iterations, "robust_converged": r.robust_converged,
                    },
                    "table": rows,
                    "best_by_aic": w.best_by_aic(),
                    "note": "Nothing was added to the project. Keep a row with 'keep': <row>.",
                });
                host.on_tool_call(name, &msg);
                return Ok(Some(pretty(&report)));
            }
            let out = if let Some(row) = keep {
                s.workbench_keep(row as usize)?
            } else if mode == FitMode::Odr {
                let x_error = args.get("x_error_column").and_then(Json::as_str);
                s.odr_fit_plot(gi, layer, plot, &request, x_error)?
            } else {
                s.fit_plot(gi, layer, plot, &request)?
            };
            let r = &out.result;
            let report = json!({
                "mode": mode.id(),
                "function": out.function,
                "formula": out.formula,
                "parameters": parameters_json(&out.parameters),
                "robust_weights": r.robust_weights,
                "at_bound": r.at_bound,
                "statistics": {
                    "n": r.n_used,
                    "dof": r.dof,
                    "effective_dof": out.effective_dof,
                    "smoothing": out.smoothing,
                    "reduced_chi2": num_json(r.reduced_chi2),
                    "rss": num_json(r.rss),
                    "r_squared": num_json(r.r_squared),
                    "adj_r_squared": num_json(r.adj_r_squared),
                    "rmse": num_json(out.rmse),
                    "residual_sd": num_json(residual_sd(r.rss, r.dof)),
                    "aic": num_json(r.aic),
                    "bic": num_json(r.bic),
                    "iterations": r.iterations,
                    "robust_iterations": r.robust_iterations,
                    "robust_converged": r.robust_converged,
                    "status": r.status.to_string(),
                },
                "report_sheet": s.project.workbooks[out.report_sheet].name,
                "curve_sheet": s.project.workbooks[out.curve_sheet].name,
                "curve_plot": out.curve_plot.to_string(),
                "record": out.record,
                "kept_to": out.record.and_then(|r| s.fit_record_places(r)),
            });
            host.on_tool_call(name, &out.message);
            pretty(&report)
        }
        "fit_workbench" => fit_workbench_tool(host, name, args)?,
        "column_statistics" => {
            let s = host.session();
            let bi = book_index(s, args)?;
            let wb = s.workbook(bi)?;
            let cols = match args.get("columns").filter(|c| !c.is_null()) {
                Some(_) => column_list(wb, args, "columns")?,
                None => (0..wb.columns.len()).collect(),
            };
            let rows = s.describe_columns(bi, &cols)?;
            let sheet = s.column_statistics(bi, &cols)?;
            let sheet_name = s.project.workbooks[sheet].name.clone();
            let keys = [
                "n", "missing", "mean", "sd", "se", "min", "q1", "median", "q3", "max", "sum",
                "skewness", "kurtosis", "lcl_95", "ucl_95",
            ];
            let list: Vec<Json> = rows
                .iter()
                .map(|(col, d)| {
                    let mut o = serde_json::Map::new();
                    o.insert("column".into(), json!(col));
                    for (k, v) in keys.iter().zip(stats_row(d)) {
                        o.insert((*k).into(), num_json(v));
                    }
                    Json::Object(o)
                })
                .collect();
            let msg = format!("Statistics of {} column(s) in {sheet_name}.", cols.len());
            host.on_tool_call(name, &msg);
            pretty(&json!({ "sheet": sheet_name, "statistics": list }))
        }
        "run_statistics" => {
            let s = host.session();
            let bi = book_index(s, args)?;
            let id = arg_str(args, "test")?;
            let test = StatTest::from_id(id).ok_or_else(|| {
                let ids: Vec<&str> = StatTest::ALL.iter().map(|t| t.id()).collect();
                format!("Unknown test '{id}'. Tests: {}.", ids.join(", "))
            })?;
            let wb = s.workbook(bi)?;
            let input = match args.get("values").filter(|v| !v.is_null()) {
                Some(_) => StatInput::Indexed {
                    values: column_index(wb, arg_str(args, "values")?)?,
                    groups: column_list(wb, args, "groups")?,
                },
                None => StatInput::Columns(column_list(wb, args, "columns")?),
            };
            let mut options = StatOptions::default();
            if let Some(o) = args.get("options").filter(|v| !v.is_null()) {
                let o = o.as_object().ok_or("'options' must be an object.")?;
                for (k, v) in o {
                    let text = match v {
                        Json::String(t) => t.clone(),
                        Json::Number(n) => n.to_string(),
                        Json::Bool(b) => b.to_string(),
                        _ => {
                            return Err(format!(
                                "Option '{k}' must be a string, number or boolean."
                            ));
                        }
                    };
                    options.set(k, &text)?;
                }
            }
            let spec = TestSpec {
                book: bi,
                test,
                input,
                options,
            };
            let report = s.compute_test(&spec)?;
            let before: Vec<String> = s.project.workbooks.iter().map(|w| w.name.clone()).collect();
            let g0 = s.project.graphs.len();
            let sheet = s.run_test(&spec)?;
            let sheet_name = s.project.workbooks[sheet].name.clone();
            let graphs: Vec<String> = s
                .project
                .graphs
                .iter()
                .skip(g0)
                .map(|g| g.name.clone())
                .collect();
            let sheets: Vec<String> = s
                .project
                .workbooks
                .iter()
                .map(|w| w.name.clone())
                .filter(|n| !before.contains(n))
                .collect();
            let tables: Vec<Json> = report
                .tables
                .iter()
                .map(|t| {
                    let columns: Vec<Json> = t
                        .columns
                        .iter()
                        .map(|c| {
                            let values = match &c.cells {
                                ReportCells::Text(v) => json!(v),
                                ReportCells::Numbers(v) => {
                                    Json::Array(v.iter().map(|x| num_json(*x)).collect())
                                }
                            };
                            json!({ "name": c.name, "values": values })
                        })
                        .collect();
                    json!({ "title": t.title, "columns": columns })
                })
                .collect();
            let msg = format!("{}: {}", sheet_name, report.conclusion);
            host.on_tool_call(name, &msg);
            pretty(&json!({
                "sheet": sheet_name,
                "sheets": sheets,
                "graphs": graphs,
                "test": test.label(),
                "conclusion": report.conclusion,
                "tables": tables,
            }))
        }
        "run_signal" | "run_peaks" => {
            let s = host.session();
            let bi = book_index(s, args)?;
            let wb = s.workbook(bi)?;
            let id = arg_str(args, "operation")?;
            let y = column_index(wb, arg_str(args, "column")?)?;
            let opt_col = |k: &str| match args.get(k) {
                None | Some(Json::Null) => Ok(None),
                Some(_) => column_index(wb, arg_str(args, k)?).map(Some),
            };
            let x = opt_col("x")?;
            let y2 = opt_col("column2")?;
            let mut options: Vec<(String, String)> = Vec::new();
            if let Some(o) = args.get("options").filter(|v| !v.is_null()) {
                let o = o.as_object().ok_or("'options' must be an object.")?;
                for (k, v) in o {
                    let text = match v {
                        Json::String(t) => t.clone(),
                        Json::Number(n) => n.to_string(),
                        Json::Bool(b) => b.to_string(),
                        Json::Null => String::new(),
                        _ => {
                            return Err(format!(
                                "Option '{k}' must be a string, number or boolean."
                            ));
                        }
                    };
                    options.push((k.clone(), text));
                }
            }
            let result = if name == "run_signal" {
                let op = SignalOp::from_id(id).ok_or_else(|| {
                    let ids: Vec<&str> = SignalOp::ALL.iter().map(|o| o.id()).collect();
                    format!("Unknown operation '{id}'. Operations: {}.", ids.join(", "))
                })?;
                let mut spec = SignalSpec::new(bi, op, y);
                spec.x = x;
                spec.y2 = y2;
                for (k, v) in &options {
                    spec.options.set(k, v)?;
                }
                let out = s.run_signal(&spec)?;
                let values: serde_json::Map<String, Json> = out
                    .values
                    .iter()
                    .map(|(k, v)| (k.clone(), num_json(*v)))
                    .collect();
                json!({
                    "sheet": out.sheet.map(|i| s.project.workbooks[i].name.clone()),
                    "column": out.column.map(|c| s.project.workbooks[bi].columns[c].meta.short_name.clone()),
                    "graph": out.graph.map(|g| s.project.graphs[g].name.clone()),
                    "values": values,
                    "message": out.message,
                })
            } else {
                let op = PeakOp::from_id(id).ok_or_else(|| {
                    let ids: Vec<&str> = PeakOp::ALL.iter().map(|o| o.id()).collect();
                    format!("Unknown operation '{id}'. Operations: {}.", ids.join(", "))
                })?;
                if y2.is_some() {
                    return Err("run_peaks takes one 'column'; 'column2' is for run_signal.".into());
                }
                let mut spec = PeakSpec::new(bi, op, y);
                spec.x = x;
                for (k, v) in &options {
                    spec.options.set(k, v)?;
                }
                let out = s.run_peaks(&spec)?;
                json!({
                    "sheet": out.sheet.map(|i| s.project.workbooks[i].name.clone()),
                    "curve_sheet": out.curve_sheet.map(|i| s.project.workbooks[i].name.clone()),
                    "column": out.column.map(|c| s.project.workbooks[bi].columns[c].meta.short_name.clone()),
                    "graph": out.graph.map(|g| s.project.graphs[g].name.clone()),
                    "peaks": out.peaks,
                    "message": out.message,
                })
            };
            let msg = result["message"].as_str().unwrap_or_default().to_owned();
            host.on_tool_call(name, &msg);
            pretty(&result)
        }
        "grid_xyz" => {
            let s = host.session();
            let bi = book_index(s, args)?;
            let wb = s.workbook(bi)?;
            let col = |k: &str| column_index(wb, arg_str(args, k)?);
            let mut spec = GridXyzSpec::new(bi, col("x")?, col("y")?, col("z")?);
            if let Some(m) = args.get("method").filter(|v| !v.is_null()) {
                let id = m.as_str().unwrap_or_default();
                spec.method = GridMethod::from_id(id).ok_or_else(|| {
                    let ids: Vec<&str> = GRID_METHODS.iter().map(|m| m.id()).collect();
                    format!("Unknown method {m}. Methods: {}.", ids.join(", "))
                })?;
            }
            spec.nx = opt_index(args, "nx")?.unwrap_or(spec.nx);
            spec.ny = opt_index(args, "ny")?.unwrap_or(spec.ny);
            if let Some(b) = args.get("bounds").filter(|v| !v.is_null()) {
                let v: Vec<f64> = b
                    .as_array()
                    .map(|a| a.iter().filter_map(Json::as_f64).collect())
                    .unwrap_or_default();
                let [x0, x1, y0, y1] = v[..] else {
                    return Err("'bounds' must be four numbers [xmin, xmax, ymin, ymax].".into());
                };
                spec.bounds = Some([x0, x1, y0, y1]);
            }
            spec.mask_outside_hull = opt_bool(args, "mask_outside_hull")?.unwrap_or(false);
            spec.plot = match args.get("plot").filter(|v| !v.is_null()) {
                None => None,
                Some(p) => Some(match p.as_str() {
                    Some("contour") => PlotKind::Contour,
                    Some("heatmap") => PlotKind::Heatmap,
                    Some("image") => PlotKind::Image,
                    _ => return Err(format!("Unknown plot {p}: use contour, heatmap or image.")),
                }),
            };
            let out = s.grid_xyz(&spec)?;
            let wb = &s.project.workbooks[out.sheet];
            let graph = out.graph.map(|g| s.project.graphs[g].name.clone());
            let json = json!({ "sheet": wb.name, "rows": wb.rows(), "columns": ["x", "y", "z"],
                               "graph": graph, "warnings": out.warnings, "message": out.message });
            host.on_tool_call(name, &out.message);
            pretty(&json)
        }
        "smooth_column" => {
            let s = host.session();
            let bi = book_index(s, args)?;
            let col = column_index(s.workbook(bi)?, arg_str(args, "column")?)?;
            let int =
                |k: &str, d: usize| args.get(k).and_then(Json::as_u64).map_or(d, |v| v as usize);
            let float = |k: &str, d: f64| args.get(k).and_then(Json::as_f64).unwrap_or(d);
            // Given but malformed numbers are errors, not the defaults.
            for k in ["window", "order"] {
                opt_index(args, k)?;
            }
            for k in ["fraction", "sigma"] {
                if args.get(k).is_some_and(|v| !v.is_null() && !v.is_number()) {
                    return Err(format!("'{k}' must be a number."));
                }
            }
            let window = int("window", 5);
            // A window wider than twice the data covers every point from every row; larger
            // ones only exhaust memory.
            let widest = 2 * s.workbook(bi)?.rows() + 1;
            if window > widest || int("order", 2) > widest {
                return Err(format!(
                    "'window' and 'order' must be at most {widest} (twice the number of rows plus one)."
                ));
            }
            let method = match arg_str(args, "method")? {
                "moving_average" => SmoothMethod::MovingAverage { window },
                "savitzky_golay" => SmoothMethod::SavitzkyGolay {
                    window,
                    order: int("order", 2),
                },
                "lowess" => SmoothMethod::Lowess {
                    fraction: float("fraction", 0.25),
                },
                "gaussian" => SmoothMethod::Gaussian {
                    sigma: float("sigma", 1.0),
                },
                "median" => SmoothMethod::Median { window },
                m => return Err(format!("Unknown smoothing method '{m}'.")),
            };
            let at = s.smooth_column(bi, col, method)?;
            let c = &s.project.workbooks[bi].columns[at].meta;
            let msg = format!(
                "Added column {} ({}) to {}: {}.",
                c.short_name,
                c.long_name,
                s.project.workbooks[bi].name,
                method.describe()
            );
            host.on_tool_call(name, &msg);
            msg
        }
        "differentiate_column" => {
            let s = host.session();
            let bi = book_index(s, args)?;
            let col = column_index(s.workbook(bi)?, arg_str(args, "column")?)?;
            let int =
                |k: &str, d: usize| args.get(k).and_then(Json::as_u64).map_or(d, |v| v as usize);
            for k in ["order", "window", "polynomial_order"] {
                opt_index(args, k)?;
            }
            let order = int("order", 1);
            let widest = 2 * s.workbook(bi)?.rows() + 1;
            if int("window", 5) > widest || int("polynomial_order", 2) > widest {
                return Err(format!(
                    "'window' and 'polynomial_order' must be at most {widest} (twice the number of rows plus one)."
                ));
            }
            let method = match args
                .get("method")
                .and_then(Json::as_str)
                .unwrap_or("central")
            {
                "central" => DerivativeMethod::CentralDifference,
                "savitzky_golay" => DerivativeMethod::SavitzkyGolay {
                    window: int("window", 5),
                    order: int("polynomial_order", 2),
                },
                m => return Err(format!("Unknown derivative method '{m}'.")),
            };
            let at = s.differentiate_column(bi, col, method, order)?;
            let c = &s.project.workbooks[bi].columns[at].meta;
            let msg = format!(
                "Added column {} ({}) to {}: {}.",
                c.short_name,
                c.long_name,
                s.project.workbooks[bi].name,
                novaplot_session::describe_derivative(method, order)
            );
            host.on_tool_call(name, &msg);
            msg
        }
        "integrate_column" => {
            let s = host.session();
            let bi = book_index(s, args)?;
            let col = column_index(s.workbook(bi)?, arg_str(args, "column")?)?;
            let method = match args
                .get("method")
                .and_then(Json::as_str)
                .unwrap_or("trapezoid")
            {
                "trapezoid" => IntegrationMethod::Trapezoid,
                "simpson" => IntegrationMethod::Simpson,
                m => return Err(format!("Unknown integration method '{m}'.")),
            };
            let out = s.integrate_column(bi, col, method)?;
            let i = &out.integral;
            let report = json!({
                "column": s.project.workbooks[bi].columns[out.column].meta.short_name,
                "area": num_json(i.area),
                "abs_area": num_json(i.abs_area),
                "peak_x": num_json(i.peak_x),
                "peak_y": num_json(i.peak_y),
                "message": out.message,
            });
            host.on_tool_call(name, &out.message);
            pretty(&report)
        }
        "normalize_column" => {
            let s = host.session();
            let bi = book_index(s, args)?;
            let col = column_index(s.workbook(bi)?, arg_str(args, "column")?)?;
            let method = match arg_str(args, "method")? {
                "max" => NormalizeMethod::Max,
                "range" => NormalizeMethod::Range,
                "area" => NormalizeMethod::Area,
                "zscore" => NormalizeMethod::ZScore,
                "divide" => NormalizeMethod::Divide(
                    args.get("value")
                        .and_then(Json::as_f64)
                        .ok_or("Method 'divide' needs a 'value'.")?,
                ),
                m => return Err(format!("Unknown normalization method '{m}'.")),
            };
            let at = s.normalize_column(bi, col, method)?;
            let c = &s.project.workbooks[bi].columns[at].meta;
            let msg = format!(
                "Added column {} ({}) to {}: {}.",
                c.short_name,
                c.long_name,
                s.project.workbooks[bi].name,
                novaplot_session::describe_normalize(method)
            );
            host.on_tool_call(name, &msg);
            msg
        }
        "interpolate_columns" => {
            let s = host.session();
            let target = book_index(s, args)?;
            let source = match args.get("source").filter(|v| !v.is_null()) {
                Some(src) => resolve_index(
                    Some(src),
                    s.project
                        .workbooks
                        .iter()
                        .map(|w| w.name.as_str())
                        .collect(),
                    "source",
                )?,
                None => target,
            };
            let cols = column_list(s.workbook(source)?, args, "columns")?;
            let method = match args
                .get("method")
                .and_then(Json::as_str)
                .unwrap_or("linear")
            {
                "linear" => InterpolationMethod::Linear,
                "spline" => InterpolationMethod::CubicSpline,
                "nearest" => InterpolationMethod::Nearest,
                m => return Err(format!("Unknown interpolation method '{m}'.")),
            };
            let extrapolate = args
                .get("extrapolate")
                .and_then(Json::as_bool)
                .unwrap_or(false);
            let new = s.interpolate_columns(target, source, &cols, method, extrapolate)?;
            let wb = &s.project.workbooks[target];
            let names: Vec<&str> = new
                .iter()
                .map(|&c| wb.columns[c].meta.short_name.as_str())
                .collect();
            let msg = format!(
                "Added column(s) {} to {} ({} interpolation).",
                names.join(", "),
                wb.name,
                novaplot_session::describe_interpolation(method)
            );
            host.on_tool_call(name, &msg);
            msg
        }
        _ => return Ok(None),
    };
    Ok(Some(out))
}

/// Parameter specs from the `params` argument of `fit_plot`.
/// Parameters not given start from `guess` with the default bounds.
pub(super) fn fit_params(
    f: &library::FitFunction,
    params: &Json,
    guess: &[f64],
) -> Result<Vec<ParamSpec>, String> {
    param_specs(f.id, f.params, params, guess)
}

/// A user-defined fit function as JSON (for `list_fit_functions` and `define_fit_function`).
pub(super) fn user_function_json(f: &UserFunction) -> Json {
    json!({
        "id": format!("{USER_PREFIX}{}", f.id),
        "name": f.name,
        "user": true,
        "kind": "parametric",
        "category": "User-defined",
        "formula": f.expression().0,
        "description": f.description,
        "params": f.params.iter().map(|p| json!({
            "name": p.name,
            "description": p.description,
            "value": num_json(p.initial),
            "fixed": p.fixed,
            "lower": p.lower,
            "upper": p.upper,
        })).collect::<Vec<_>>(),
    })
}

/// The user function described by the arguments of `define_fit_function`.
pub(super) fn user_function_arg(args: &Json) -> Result<UserFunction, String> {
    let name = arg_str(args, "name")?.trim().to_owned();
    let formula = arg_str(args, "formula")?.to_owned();
    let id = match args.get("id").and_then(Json::as_str) {
        Some(id) if !id.trim().is_empty() => id.trim().to_owned(),
        _ => user_function_id_from_name(&name),
    };
    let text = |v: &Json, key: &str| v.get(key).and_then(Json::as_str).unwrap_or("").to_owned();
    let mut f = UserFunction {
        id,
        name,
        formula,
        params: Vec::new(),
        description: text(args, "description"),
    };
    match args.get("params") {
        None | Some(Json::Null) => {
            f.params = f
                .undeclared_names()
                .iter()
                .map(|n| UserParam::new(n, 1.0))
                .collect();
        }
        Some(Json::Array(list)) => {
            let bound = |v: &Json, key: &str| -> Result<Option<f64>, String> {
                match v.get(key) {
                    None | Some(Json::Null) => Ok(None),
                    Some(b) => b
                        .as_f64()
                        .map(Some)
                        .ok_or_else(|| format!("'{key}' of a parameter must be a number.")),
                }
            };
            for p in list {
                f.params.push(match p {
                    Json::String(n) => UserParam::new(n, 1.0),
                    Json::Object(_) => {
                        let name = p
                            .get("name")
                            .and_then(Json::as_str)
                            .ok_or("Every parameter object needs a 'name'.")?;
                        let initial = bound(p, "value")?.or(bound(p, "initial")?).unwrap_or(1.0);
                        UserParam {
                            name: name.to_owned(),
                            initial,
                            lower: bound(p, "lower")?,
                            upper: bound(p, "upper")?,
                            fixed: p.get("fixed").and_then(Json::as_bool).unwrap_or(false),
                            description: text(p, "description"),
                        }
                    }
                    v => return Err(format!("A parameter must be a name or an object, got {v}.")),
                });
            }
        }
        Some(v) => return Err(format!("'params' must be an array, got {v}.")),
    }
    Ok(f)
}

/// Parameter rows of a fit report as JSON.
pub(super) fn parameters_json(params: &[novaplot_session::FitParameter]) -> Json {
    params
        .iter()
        .map(|p| {
            json!({
                "name": p.name,
                "value": num_json(p.value),
                "std_error": num_json(p.std_error),
                "t_value": num_json(p.t_value),
                "prob": num_json(p.prob),
                "lcl_95": num_json(p.lcl),
                "ucl_95": num_json(p.ucl),
                "fixed": p.fixed,
            })
        })
        .collect()
}

/// Opens the preview on its source plot. A direct fit never changes the open workbench.
fn try_mode_tool(
    host: &mut dyn Host,
    name: &str,
    g: usize,
    l: usize,
    p: usize,
    options: novaplot_session::operations::FitOptions,
) -> Result<String, String> {
    let s = host.session();
    let gid = s.graph(g)?.doc.id;
    if !s
        .fit_workbench
        .as_ref()
        .is_some_and(|w| (w.target.graph, w.target.layer, w.target.plot) == (gid, l, p))
    {
        s.workbench_open(
            g,
            l,
            p,
            if options.mode == novaplot_session::operations::FitKind::Surface {
                "Gauss"
            } else {
                &options.function
            },
        )?;
    }
    let row = s.workbench_try_mode(options)?;
    let w = s.fit_workbench.as_ref().expect("open");
    let t = &w.mode_rows[row];
    let report = json!({"row":row,"mode":w.mode.id(),"function":t.options.function,"summary":t.output.message,"options":t.options,"table":mode_table(w)});
    let message = format!("Tried {} in row {row}.", t.options.function);
    host.on_tool_call(name, &message);
    Ok(pretty(&report))
}

fn mode_table(w: &novaplot_session::fit_workbench::FitWorkbench) -> Vec<Json> {
    w.mode_rows.iter().enumerate().map(|(row,t)|json!({"row":row,"mode":t.options.mode,"function":t.options.function,"summary":t.output.message})).collect()
}

fn keep_mode_tool(
    host: &mut dyn Host,
    name: &str,
    args: &Json,
    mode: FitMode,
    row: usize,
) -> Result<String, String> {
    let s = host.session();
    let w = s
        .fit_workbench
        .as_ref()
        .ok_or("The fit workbench is not open.")?;
    let t = w
        .mode_rows
        .get(row)
        .ok_or_else(|| format!("The table of fits has no row {row}."))?;
    if (t.options.mode == novaplot_session::operations::FitKind::Global)
        != (mode == FitMode::Global)
    {
        return Err("The row belongs to another fit mode.".into());
    }
    if args.get("graph").is_some() && s.graph(graph_index(s, args)?)?.doc.id != w.target.graph
        || args.get("plot").is_some() && plot_ref(args)? != (w.target.layer, w.target.plot)
    {
        return Err("The fit row belongs to another plot.".into());
    }
    let out = s.workbench_keep_mode(row)?;
    let result = json!({"record":out.record,"kept_to":s.fit_record_places(out.record),"mode":mode.id(),"report_sheet":s.project.workbooks[out.sheets[0]].name,"sheets":out.sheets.iter().map(|&i|&s.project.workbooks[i].name).collect::<Vec<_>>(),"message":out.message});
    host.on_tool_call(name, &out.message);
    Ok(pretty(&result))
}

/// `fit_plot` with mode `global`: one function on several plots of a graph.
pub(super) fn fit_global_tool(
    host: &mut dyn Host,
    name: &str,
    args: &Json,
) -> Result<String, String> {
    let s = host.session();
    let gi = graph_index(s, args)?;
    let id = arg_str(args, "function")?;
    // A user function (`user:<id>`), else a library function.
    let user = match user_function_id(id) {
        Some(uid) => Some(s.user_function(uid).cloned().ok_or_else(|| {
            format!(
                "There is no user fit function '{uid}'. See list_fit_functions or define one with define_fit_function."
            )
        })?),
        None => None,
    };
    let lib =
        match user {
            Some(_) => None,
            None => Some(library::by_id(id).ok_or_else(|| {
                format!("There is no fit function '{id}'. See list_fit_functions.")
            })?),
        };
    let (function, names): (String, Vec<&str>) = match (&user, lib) {
        (Some(f), _) => (format!("{USER_PREFIX}{}", f.id), f.param_names()),
        (None, f) => f.map_or_else(Default::default, |f| (f.id.to_owned(), f.param_names())),
    };
    let layer = opt_index(args, "layer")?.unwrap_or(0);
    let plots = match args.get("plots") {
        None | Some(Json::Null) => {
            let l = s.project.graphs[gi]
                .layers
                .get(layer)
                .ok_or_else(|| format!("The graph has no layer {layer}."))?;
            (0..l.plots.len()).map(|p| (layer, p)).collect()
        }
        Some(Json::Array(a)) => a
            .iter()
            .map(|p| plot_ref(&json!({ "plot": p, "layer": layer })))
            .collect::<Result<Vec<_>, _>>()?,
        Some(v) => return Err(format!("'plots' must be an array of plots, got {v}.")),
    };
    let mut shared = vec![false; names.len()];
    if let Some(list) = args.get("shared").filter(|v| !v.is_null()) {
        let list = list
            .as_array()
            .ok_or("'shared' must be an array of parameter names.")?;
        for v in list {
            let n = v.as_str().map_or_else(|| v.to_string(), str::to_owned);
            let j = names.iter().position(|p| *p == n).ok_or_else(|| {
                format!("{function} has no parameter '{n}' ({}).", names.join(", "))
            })?;
            shared[j] = true;
        }
    }
    let x_range = x_range_arg(args)?;
    let mut request = GlobalFitRequest {
        function: function.clone(),
        plots,
        shared,
        params: None,
        x_range,
    };
    if let (Some(p), Some(&(l, pi))) = (
        args.get("params").filter(|p| !p.is_null()),
        request.plots.first(),
    ) {
        if let Some(f) = &user {
            request.params = Some(param_specs_with(&function, &names, f.specs(), p)?);
        } else if let Some(f) = lib {
            let only_range = FitRequest {
                x_range,
                ..FitRequest::default()
            };
            let data = s.fit_data(gi, l, pi, &only_range)?;
            request.params = Some(fit_params(f, p, &f.initial_guess(&data.x, &data.y))?);
        }
    }
    if args.get("try").and_then(Json::as_bool) == Some(true) {
        let &(l, p) = request
            .plots
            .first()
            .ok_or("A global fit needs at least two plots.")?;
        let (l, p) = if args.get("plot").is_some() {
            plot_ref(args)?
        } else {
            (l, p)
        };
        s.project.assign_ids();
        let options =
            novaplot_session::operations::FitOptions::global(s.project.graphs[gi].doc.id, &request);
        return try_mode_tool(host, name, gi, l, p, options);
    }
    let out = s.global_fit_plots(gi, &request)?;
    let r = &out.result;
    let report = json!({
        "mode": "global",
        "function": out.function,
        "parameters": out.names,
        "shared": out.shared,
        "datasets": out.datasets.iter().map(|d| json!({
            "plot": format!("layer:{}/plot:{}", d.plot.0, d.plot.1),
            "name": d.name,
            "values": d.values.iter().map(|&v| num_json(v)).collect::<Vec<_>>(),
            "std_errors": d.std_errors.iter().map(|&v| num_json(v)).collect::<Vec<_>>(),
            "n": d.n_used,
            "chi2": num_json(d.chi2),
            "r_squared": num_json(d.r_squared),
        })).collect::<Vec<_>>(),
        "statistics": {
            "n": r.n_used,
            "dof": r.dof,
            "reduced_chi2": num_json(r.reduced_chi2),
            "r_squared": num_json(r.r_squared),
            "aic": num_json(r.aic),
            "bic": num_json(r.bic),
            "status": r.status.to_string(),
        },
        "shared_vs_local": out.comparison.map(|t| json!({
            "f": num_json(t.f),
            "df_num": t.df_num,
            "df_den": t.df_den,
            "p_value": num_json(t.p_value),
        })),
        "report_sheet": s.project.workbooks[out.report_sheet].name,
        "curve_sheet": s.project.workbooks[out.curve_sheet].name,
        "curve_plots": out.curve_plots.iter().map(ToString::to_string).collect::<Vec<_>>(),
        "record": out.record,
    });
    host.on_tool_call(name, &out.message);
    Ok(pretty(&report))
}

/// `fit_plot` with mode `surface`: z = f(x, y) from a Z column or a contour/heatmap plot.
pub(super) fn fit_surface_tool(
    host: &mut dyn Host,
    name: &str,
    args: &Json,
) -> Result<String, String> {
    let s = host.session();
    let id = arg_str(args, "function")?;
    let f = library::surface_by_id(id).ok_or_else(|| {
        format!("There is no surface function '{id}'. See list_fit_functions with surface: true.")
    })?;
    let source = if args.get("workbook").is_some_and(|w| !w.is_null()) {
        let book = book_index(s, args)?;
        let z = column_index(s.workbook(book)?, arg_str(args, "z_column")?)?;
        SurfaceSource::Columns { book, z }
    } else if args.get("graph").is_some_and(|g| !g.is_null()) {
        let graph = graph_index(s, args)?;
        let (layer, plot) = plot_ref(args)?;
        if let Some(z) = args.get("z_column").and_then(Json::as_str) {
            let p = s
                .graph(graph)?
                .layers
                .get(layer)
                .and_then(|l| l.plots.get(plot))
                .ok_or("The plot does not exist.")?;
            let book = s
                .project
                .source_index(&p.source)
                .ok_or("The plot worksheet does not exist.")?;
            SurfaceSource::Columns {
                book,
                z: column_index(s.workbook(book)?, z)?,
            }
        } else {
            SurfaceSource::Plot { graph, layer, plot }
        }
    } else {
        return Err(
            "A surface fit needs 'workbook' and 'z_column', or 'graph' and 'plot' (a contour or heatmap plot)."
                .into(),
        );
    };
    let grid = match args.get("grid") {
        None | Some(Json::Null) => 0,
        Some(v) => v
            .as_u64()
            .filter(|n| (2..=1000).contains(n))
            .ok_or("'grid' must be a whole number from 2 to 1000.")? as usize,
    };
    let mut request = SurfaceFitRequest {
        function: f.id.to_owned(),
        params: None,
        grid,
        contour: args.get("contour").and_then(Json::as_bool).unwrap_or(false),
    };
    if let Some(p) = args.get("params").filter(|p| !p.is_null()) {
        let d = s.surface_fit_data(&source)?;
        let guess = f.initial_guess(&d.x, &d.y, &d.z);
        request.params = Some(param_specs(f.id, f.params, p, &guess)?);
    }
    if args.get("try").and_then(Json::as_bool) == Some(true) {
        let (g, l, p, z_column) = match source {
            SurfaceSource::Plot { graph, layer, plot } => (graph, layer, plot, String::new()),
            SurfaceSource::Columns { book, z } => {
                let (g, l, p) = if args.get("graph").is_some() {
                    let g = graph_index(s, args)?;
                    let (l, p) = plot_ref(args)?;
                    let plot = s
                        .graph(g)?
                        .layers
                        .get(l)
                        .and_then(|l| l.plots.get(p))
                        .ok_or("The plot does not exist.")?;
                    if s.project.source_index(&plot.source) != Some(book) {
                        return Err("The plot belongs to another worksheet.".into());
                    }
                    (g, l, p)
                } else {
                    s.project
                        .graphs
                        .iter()
                        .enumerate()
                        .find_map(|(g, graph)| {
                            graph.layers.iter().enumerate().find_map(|(l, layer)| {
                                layer
                                    .plots
                                    .iter()
                                    .position(|q| s.project.source_index(&q.source) == Some(book))
                                    .map(|p| (g, l, p))
                            })
                        })
                        .ok_or("Plot the worksheet to preview it in the fit workbench.")?
                };
                (
                    g,
                    l,
                    p,
                    s.workbook(book)?.columns[z].meta.short_name.clone(),
                )
            }
        };
        s.project.assign_ids();
        let options = novaplot_session::operations::FitOptions {
            mode: novaplot_session::operations::FitKind::Surface,
            graph: Some(s.graph(g)?.doc.id),
            plots: vec![[l, p]],
            z_column,
            function: request.function,
            params: request.params.iter().flatten().map(|&p| p.into()).collect(),
            grid: if grid == 0 {
                novaplot_session::SURFACE_GRID as i64
            } else {
                grid as i64
            },
            contour: request.contour,
            ..Default::default()
        };
        return try_mode_tool(host, name, g, l, p, options);
    }
    let out = s.fit_surface(&source, &request)?;
    let r = &out.result;
    let report = json!({
        "mode": "surface",
        "function": out.function,
        "formula": out.formula,
        "parameters": parameters_json(&out.parameters),
        "statistics": {
            "n": r.n_used,
            "dof": r.dof,
            "reduced_chi2": num_json(r.reduced_chi2),
            "r_squared": num_json(r.r_squared),
            "rmse": num_json(out.rmse),
            "aic": num_json(r.aic),
            "bic": num_json(r.bic),
            "status": r.status.to_string(),
        },
        "report_sheet": s.project.workbooks[out.report_sheet].name,
        "surface_sheet": s.project.workbooks[out.surface_sheet].name,
        "record":out.record,
        "residual_sheet": s.project.workbooks[out.residual_sheet].name,
        "graphs": out.graphs.iter().map(|&g| s.project.graphs[g].name.clone()).collect::<Vec<_>>(),
    });
    host.on_tool_call(name, &out.message);
    Ok(pretty(&report))
}

/// The optional `x_range` argument `[from, to]`.
pub(super) fn x_range_arg(args: &Json) -> Result<Option<(f64, f64)>, String> {
    match args.get("x_range").and_then(Json::as_array) {
        Some(r) => match r.as_slice() {
            [a, b] => Ok(Some(
                a.as_f64()
                    .zip(b.as_f64())
                    .ok_or("'x_range' must be two numbers.")?,
            )),
            _ => Err("'x_range' must be [from, to].".into()),
        },
        None => Ok(None),
    }
}

/// Parameter specs of the function `id` with parameters `info` from a `params` argument.
pub(super) fn param_specs(
    id: &str,
    info: &[library::ParamInfo],
    params: &Json,
    guess: &[f64],
) -> Result<Vec<ParamSpec>, String> {
    let names: Vec<&str> = info.iter().map(|p| p.name).collect();
    let defaults = info
        .iter()
        .zip(guess)
        .map(|(p, &g)| ParamSpec::bounded(g, p.lower, p.upper))
        .collect();
    param_specs_with(id, &names, defaults, params)
}

/// [`param_specs`] for parameters `names` with the start values and bounds `defaults`.
pub(super) fn param_specs_with(
    id: &str,
    names: &[&str],
    mut specs: Vec<ParamSpec>,
    params: &Json,
) -> Result<Vec<ParamSpec>, String> {
    let entries: Vec<(usize, &Json)> = match params {
        Json::Array(a) if a.len() == names.len() => a.iter().enumerate().collect(),
        Json::Array(a) => {
            return Err(format!(
                "{} has {} parameters ({}), but {} were given.",
                id,
                names.len(),
                names.join(", "),
                a.len()
            ));
        }
        Json::Object(o) => {
            let mut v = Vec::new();
            for (k, val) in o {
                let j = names.iter().position(|n| n == k).ok_or_else(|| {
                    format!("{id} has no parameter '{k}' ({}).", names.join(", "))
                })?;
                v.push((j, val));
            }
            v
        }
        _ => return Err("'params' must be an array or an object.".into()),
    };
    let num = |v: &Json, what: &str| -> Result<Option<f64>, String> {
        match v {
            Json::Null => Ok(None),
            v => v
                .as_f64()
                .map(Some)
                .ok_or_else(|| format!("'{what}' must be a number.")),
        }
    };
    for (j, v) in entries {
        let s = &mut specs[j];
        match v {
            Json::Object(o) => {
                if let Some(x) = o.get("value") {
                    s.initial = num(x, "value")?.unwrap_or(s.initial);
                }
                if let Some(x) = o.get("fixed") {
                    s.fixed = x.as_bool().ok_or("'fixed' must be true or false.")?;
                }
                if let Some(x) = o.get("lower") {
                    s.lower = num(x, "lower")?;
                }
                if let Some(x) = o.get("upper") {
                    s.upper = num(x, "upper")?;
                }
            }
            v => s.initial = num(v, names[j])?.ok_or("Parameter values must be numbers.")?,
        }
        novaplot_session::validate_fit_parameter(names[j], *s, true)?;
    }
    Ok(specs)
}

/// The inputs of an operation from the arguments `workbook`, `columns` and `x`.
fn operation_inputs(
    s: &Session,
    args: &Json,
) -> Result<novaplot_session::operations::Inputs, String> {
    let bi = book_index(s, args)?;
    let wb = &s.project.workbooks[bi];
    let names: Vec<String> = match args.get("columns") {
        Some(Json::Array(a)) => a
            .iter()
            .map(|v| {
                v.as_str()
                    .map(str::to_owned)
                    .ok_or("'columns' must be short names.")
            })
            .collect::<Result<_, _>>()?,
        Some(Json::String(c)) => vec![c.clone()],
        _ => return Err("Missing 'columns' (short names of the columns to work on).".into()),
    };
    for n in &names {
        column_index(wb, n)?;
    }
    let x = match args.get("x") {
        Some(Json::String(x)) => {
            column_index(wb, x)?;
            Some(x.clone())
        }
        _ => None,
    };
    let range = range_arg(args)?;
    Ok(novaplot_session::operations::Inputs {
        sheet: wb.doc.id,
        columns: names,
        x,
        range,
    })
}

/// The X range `[from, to]` of the argument `range` (`None` without one).
fn range_arg(args: &Json) -> Result<Option<[f64; 2]>, String> {
    match args.get("range") {
        None | Some(Json::Null) => Ok(None),
        Some(Json::Array(a)) if a.len() == 2 => {
            let end = |v: &Json| v.as_f64().ok_or("'range' must be two numbers [from, to].");
            Ok(Some([end(&a[0])?, end(&a[1])?]))
        }
        Some(_) => Err("'range' must be two numbers [from, to] (X values).".into()),
    }
}

fn fit_coverage_args(args: &Json, r: &mut FitRequest) -> Result<(), String> {
    use novaplot_core::props::{PropValue, Value};
    use novaplot_session::{FitBand, analysis::fit::RobustMode};
    if let Some(v) = args.get("robust").filter(|v| !v.is_null()) {
        r.robust = v
            .as_str()
            .and_then(|s| RobustMode::from_value(&Value::Choice(s.to_ascii_lowercase())))
            .ok_or("'robust' must be off, lar or bisquare.")?;
    }
    if let Some(v) = args.get("band").filter(|v| !v.is_null()) {
        r.band = v
            .as_str()
            .and_then(|s| FitBand::from_value(&Value::Choice(s.to_ascii_lowercase())))
            .ok_or("'band' must be none, confidence or prediction.")?;
    }
    if let Some(v) = args.get("band_level").filter(|v| !v.is_null()) {
        let level = v.as_f64().ok_or("'band_level' must be a number.")?;
        r.band_level = if level > 1.0 { level / 100.0 } else { level };
        if !(r.band_level > 0.0 && r.band_level < 1.0) {
            return Err("'band_level' must be between 0 and 100 percent.".into());
        }
    }
    if let Some(simultaneous) = opt_bool(args, "band_simultaneous")? {
        r.band_simultaneous = simultaneous;
    }
    Ok(())
}

/// The `row` argument of `fit_workbench` (required).
pub(super) fn workbench_row(args: &Json, action: &str) -> Result<usize, String> {
    opt_index(args, "row")?.ok_or_else(|| {
        format!("'{action}' needs 'row' (a row of the table of fits, see action get).")
    })
}

/// Reads and changes fit previews. Handle and exclusion edits are undoable while the
/// workbench is open. Keeping a fit records its outputs in the project history.
fn fit_workbench_tool(host: &mut dyn Host, name: &str, args: &Json) -> Result<String, String> {
    use novaplot_session::fit_results::ParamFormat;
    let action = arg_str(args, "action")?;
    let poll_contour = action == "get_contour" && !host.runs_view_commands();
    let s = host.session();
    if action == "keep"
        && let Some(id) = args.get("destination").and_then(Json::as_str)
        && s.fit_workbench.is_some()
    {
        s.workbench_set_destination(super::fit_compare::destination(id)?)?;
    }
    if matches!(action, "try" | "keep") {
        let mut a = args.clone();
        let current = s.fit_workbench.as_ref();
        let mode = match a.get("mode").and_then(Json::as_str) {
            Some(id) => FitMode::from_id(id).ok_or_else(|| format!("Unknown fit mode '{id}'."))?,
            None => current.map_or(FitMode::Single, |w| w.mode),
        };
        if mode == FitMode::Single {
            if let Some(w) = current {
                let g = s
                    .project
                    .graph_pos(w.target.graph)
                    .ok_or("The fit graph no longer exists.")?;
                if a.get("graph").is_none() {
                    a["graph"] = json!(g);
                }
                if a.get("plot").is_none() {
                    a["plot"] = json!(format!("layer:{}/plot:{}", w.target.layer, w.target.plot));
                }
                if action == "try"
                    && graph_index(s, &a)? == g
                    && plot_ref(&a)? == (w.target.layer, w.target.plot)
                {
                    let request = fit_request_json(&w.request);
                    let same = a
                        .get("function")
                        .and_then(Json::as_str)
                        .is_none_or(|id| id.eq_ignore_ascii_case(&w.request.function));
                    for key in [
                        "function",
                        "x_range",
                        "error_column",
                        "params",
                        "smoothing",
                        "center_scale",
                        "solver",
                        "robust",
                        "band",
                        "band_level",
                        "band_simultaneous",
                        "fit_name",
                        "exclusion_rules",
                        "validation",
                    ] {
                        if a.get(key).is_none()
                            && (key != "fit_name" || w.record.is_some())
                            && (same
                                || matches!(
                                    key,
                                    "x_range" | "error_column" | "exclusion_rules" | "validation"
                                ))
                        {
                            a[key] = request[key].clone();
                        }
                    }
                }
            }
            a["mode"] = json!("single");
            if action == "try" {
                a["try"] = json!(true);
            } else {
                a["keep"] = json!(workbench_row(&a, action)?);
            }
            return call(host, "fit_plot", &a)?
                .ok_or_else(|| "Single-curve fit tool unavailable.".into());
        }
        if mode == FitMode::Odr {
            return Err("Use fit_plot for orthogonal distance regression.".into());
        }
        if opt_bool(args, "center_scale")?.unwrap_or(false)
            || args.get("smoothing").is_some_and(|p| !p.is_null())
        {
            return Err(
                "Centering and scaling or smoothing are available in single-curve mode.".into(),
            );
        }
        if action == "keep" {
            return keep_mode_tool(host, name, &a, mode, workbench_row(&a, action)?);
        }
        if let Some(w) = current {
            let g = s
                .project
                .graph_pos(w.target.graph)
                .ok_or("The fit graph no longer exists.")?;
            if a.get("graph").is_none() && a.get("workbook").is_none() {
                a["graph"] = json!(g);
                if a.get("plot").is_none() {
                    a["plot"] = json!(format!("layer:{}/plot:{}", w.target.layer, w.target.plot));
                }
            }
            if mode == w.mode
                && a.get("function").is_none()
                && ![
                    "plots", "shared", "z_column", "grid", "contour", "params", "x_range",
                    "workbook",
                ]
                .iter()
                .any(|k| a.get(*k).is_some())
                && a.get("plot").is_some()
                && graph_index(s, &a)? == g
                && plot_ref(&a)? == (w.target.layer, w.target.plot)
            {
                let options = w.options.clone();
                let target = w.target;
                return try_mode_tool(host, name, g, target.layer, target.plot, options);
            }
            if a.get("function").is_none() {
                a["function"] = json!(if mode == w.mode {
                    w.options.function.as_str()
                } else if mode == FitMode::Surface {
                    "Gauss2D"
                } else {
                    w.request.function.as_str()
                });
            }
        }
        a["try"] = json!(true);
        return if mode == FitMode::Surface {
            fit_surface_tool(host, name, &a)
        } else {
            fit_global_tool(host, name, &a)
        };
    }
    if action == "refit" {
        let gi = graph_index(s, args)?;
        let (layer, plot) = plot_ref(args)?;
        let msg = s.workbench_refit(gi, layer, plot)?;
        let w = s
            .fit_workbench
            .as_ref()
            .ok_or("The fit workbench did not open.")?;
        let out = json!({
            "message": msg,
            "request": fit_request_json(&w.request),
            "curve": format!("layer:{}/plot:{}", w.target.layer, w.target.plot),
            "note": "Fit again with fit_plot 'try': true on this curve (other options), then 'keep': <row>.",
        });
        host.on_tool_call(name, &msg);
        return Ok(pretty(&out));
    }
    // With a curve: the workbench of that curve (a new one if it shows another curve).
    if args.get("plot").is_some_and(|p| !p.is_null()) {
        let gi = graph_index(s, args)?;
        let (layer, plot) = plot_ref(args)?;
        s.project.assign_ids();
        let gid = s.project.graphs[gi].doc.id;
        let same = s
            .fit_workbench
            .as_ref()
            .is_some_and(|w| (w.target.graph, w.target.layer, w.target.plot) == (gid, layer, plot));
        if !same {
            let function = match args.get("function").and_then(Json::as_str) {
                Some(f) => f.to_owned(),
                None => s
                    .fit_workbench
                    .as_ref()
                    .map_or_else(|| "Gauss".to_owned(), |w| w.request.function.clone()),
            };
            s.workbench_open(gi, layer, plot, &function)?;
        }
    }
    let Some(w) = s.fit_workbench.as_ref() else {
        if action == "close" {
            return Ok("The fit workbench is not open.".into());
        }
        return Err(
            "No fit workbench is open: call fit_plot with try first, or give graph and plot."
                .into(),
        );
    };
    let multiple = matches!(w.mode, FitMode::Surface | FitMode::Global);
    if multiple && !matches!(action, "get" | "remove" | "duplicate" | "close") {
        return Err(format!(
            "Action '{action}' is unavailable for {}.",
            w.mode.label()
        ));
    }
    if let Some(result) = super::fit_compare::action(s, action, args, poll_contour)? {
        if !matches!(action, "diagnostics" | "correlation" | "get_contour") {
            host.on_tool_call(name, action);
        }
        return Ok(pretty(&result));
    }
    let w = s.fit_workbench.as_ref().expect("open");
    let msg = match action {
        "get" if multiple => {
            return Ok(pretty(
                &json!({"mode":w.mode.id(),"graph":s.project.graph_pos(w.target.graph),"curve":format!("layer:{}/plot:{}",w.target.layer,w.target.plot),"request":w.options,"table":mode_table(w),"current":w.mode_row}),
            ));
        }
        "get" => {
            let graph = s
                .project
                .graph_pos(w.target.graph)
                .map(|g| s.project.graphs[g].name.clone());
            let points = match &w.points {
                Ok(n) => json!(n),
                Err(e) => json!(e),
            };
            return Ok(pretty(&json!({
                "mode":w.mode.id(),"graph": graph,"destination": w.destination.key(),
                "curve": format!("layer:{}/plot:{}", w.target.layer, w.target.plot),
                "table": super::fit_compare::table(w, s.prefs.get().fit_outlier_threshold),
                "best_by_aic": w.best_by_aic(),
                "current": w.current,
                "shown": w.shown,
                "excluded": w.excluded,
                "columns": s.workbench_columns(),
                "outlier_threshold": s.prefs.get().fit_outlier_threshold,
                "contour_job": w.contour_job,
                "contour_ready": w.contour.is_some(),
                "points": points,
                "request": fit_request_json(&w.request),
            })));
        }
        "remove" => {
            let row = workbench_row(args, action)?;
            let function = if multiple {
                w.mode_rows.get(row).map(|t| t.options.function.clone())
            } else {
                w.rows.get(row).map(|t| t.function.clone())
            };
            s.workbench_remove(row)?;
            let left = s.fit_workbench.as_ref().map_or(0, |w| {
                if multiple {
                    w.mode_rows.len()
                } else {
                    w.rows.len()
                }
            });
            format!(
                "Removed row {row} ({}) from the table of fits; {left} row(s) left.",
                function.unwrap_or_default()
            )
        }
        "show" => {
            let row = workbench_row(args, action)?;
            let show = args.get("show").and_then(Json::as_bool).unwrap_or(true);
            s.workbench_show(row, show)?;
            format!(
                "Row {row} is {} in the workbench's curve panel.",
                if show { "shown" } else { "hidden" }
            )
        }
        "duplicate" => {
            let row = workbench_row(args, action)?;
            let function = s.workbench_duplicate(row)?;
            format!(
                "The request of row {row} ({function}) is the current request; vary it with fit_plot 'try': true."
            )
        }
        "drag_handle" => {
            use novaplot_session::fit_handles::HandleKind;
            let id = arg_str(args, "handle")?;
            let kind = HandleKind::ALL
                .into_iter()
                .find(|kind| kind.id() == id)
                .ok_or_else(|| format!("Unknown fit handle '{id}'."))?;
            let coordinate = |key| {
                args.get(key)
                    .and_then(Json::as_f64)
                    .ok_or_else(|| format!("'drag_handle' needs a numeric '{key}' coordinate."))
            };
            s.workbench_drag_handle(kind, coordinate("x")?, coordinate("y")?)?;
            format!("Moved the {id} handle and updated the fit start values.")
        }
        "exclude" | "toggle_points" => {
            let points = match args.get("points") {
                Some(Json::Array(a)) => a
                    .iter()
                    .map(|v| {
                        v.as_u64()
                            .and_then(|n| usize::try_from(n).ok())
                            .ok_or("'points' must be point indices (integers from 0).")
                    })
                    .collect::<Result<Vec<_>, _>>()?,
                _ => {
                    return Err(format!(
                        "'{action}' needs 'points' (point indices of the curve)."
                    ));
                }
            };
            let n = s.workbench_toggle_points(&points)?;
            format!(
                "{n} point(s) of the curve are excluded from the fits now{}.",
                fitted_points(s)
            )
        }
        "include_all" => {
            s.workbench_include_all()?;
            format!(
                "All points of the curve are included again{}.",
                fitted_points(s)
            )
        }
        "set_start" => {
            let values = match args.get("values") {
                Some(Json::Array(a)) => a
                    .iter()
                    .map(|v| v.as_f64().ok_or("'values' must be numbers."))
                    .collect::<Result<Vec<_>, _>>()?,
                _ => return Err("'set_start' needs 'values' (one number per parameter).".into()),
            };
            s.workbench_set_start_values(&values)?;
            let function = s
                .fit_workbench
                .as_ref()
                .map_or(String::new(), |w| w.request.function.clone());
            format!(
                "Set the start values of {function}; the next fit_plot 'try' without 'params' starts from them."
            )
        }
        "set_params" => {
            let p = args.get("params").ok_or("'set_params' needs 'params'.")?;
            let mut r = w.request.clone();
            r.params = if p.is_null() {
                None
            } else {
                let rows = w.mode_specs(&s.project)?;
                let names: Vec<_> = rows.iter().map(|(name, _)| name.as_str()).collect();
                let specs = rows.iter().map(|(_, p)| (*p).into()).collect();
                Some(param_specs_with(&r.function, &names, specs, p)?)
            };
            s.workbench_set_request(r)?;
            "Set the fit parameter starts, bounds and fixed flags.".into()
        }
        "set_band" => {
            let mut r = w
                .current
                .and_then(|i| w.rows.get(i))
                .map_or(&w.request, |t| &t.request)
                .clone();
            fit_coverage_args(args, &mut r)?;
            s.workbench_set_band(r.band, r.band_level, r.band_simultaneous)?;
            "Set the fit band.".into()
        }
        "copy" => {
            let row = workbench_row(args, action)?;
            let format = match args.get("format").and_then(Json::as_str) {
                None | Some("text") => ParamFormat::Text,
                Some("tsv") => ParamFormat::Tsv,
                Some("latex") => ParamFormat::Latex,
                Some(f) => return Err(format!("Unknown format '{f}': use text, tsv or latex.")),
            };
            return Ok(s.workbench_summary(row)?.to_text(format));
        }
        "close" => {
            s.workbench_close();
            "Closed the fit workbench; kept fits stay in the project.".to_owned()
        }
        a => {
            return Err(format!(
                "Unknown fit_workbench action '{a}'. See the tool schema for available actions."
            ));
        }
    };
    host.on_tool_call(name, &msg);
    Ok(msg)
}

/// "; the next try fits N points" for the workbench's request, or why it cannot be fitted.
fn fitted_points(s: &Session) -> String {
    match s.fit_workbench.as_ref().map(|w| &w.points) {
        Some(Ok(n)) => format!("; the next try fits {n} point(s)"),
        Some(Err(e)) => format!("; the next try cannot fit: {e}"),
        None => String::new(),
    }
}

/// Standard deviation of the residuals in the units of Y, √(`rss` / `dof`) with the
/// unweighted RSS. Equals `rmse` (Root-MSE, √(reduced χ²)) for an unweighted fit; for a
/// weighted fit `rmse` has no units and this is the spread in data units.
fn residual_sd(rss: f64, dof: usize) -> f64 {
    if dof == 0 {
        f64::NAN
    } else {
        (rss / dof as f64).sqrt()
    }
}
