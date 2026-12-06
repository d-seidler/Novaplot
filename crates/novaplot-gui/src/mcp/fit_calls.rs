//! Shared JSON arguments for fitter requests and workbench row clipboard copies.

use super::{Json, json, num_json};
use novaplot_session::fit_compare::ValidationSource;
use novaplot_session::{FitRequest, FitWeighting, Session, operations::FitKind};

pub(super) fn fit_request_json(r: &FitRequest) -> Json {
    let params = r.params.as_ref().map(|ps| {
        ps.iter()
            .map(|p| {
                json!({ "value": num_json(p.initial), "fixed": p.fixed,
                    "lower": p.lower.map(num_json), "upper": p.upper.map(num_json) })
            })
            .collect::<Vec<_>>()
    });
    let validation = match r.comparison.validation {
        ValidationSource::Plot { target } => json!({
            "kind": "plot", "graph_id": target.graph, "layer": target.layer, "plot": target.plot,
        }),
        source => json!(source),
    };
    json!({
        "function": r.function,
        "smoothing": r.smoothing,
        "center_scale": r.center_scale,
        "solver": r.solver,
        "robust": r.robust.key(),
        "band": r.band.key(),
        "band_level": r.band_level,
        "band_simultaneous": r.band_simultaneous,
        "excluded": r.excluded,
        "fit_name": r.comparison.name,
        "exclusion_rules": r.comparison.rules,
        "validation": validation,
        "params": params,
        "error_column": match &r.weights {
            FitWeighting::Instrumental(c) => Some(c.clone()),
            FitWeighting::None => None,
        },
        "x_range": r.x_range.map(|(a, b)| [num_json(a), num_json(b)]),
    })
}

pub(crate) fn row_arguments(session: &Session, row: usize, mode: bool) -> Result<Json, String> {
    let w = session
        .fit_workbench
        .as_ref()
        .ok_or("The fit workbench is not open.")?;
    let graph = session
        .project
        .graph(w.target.graph)
        .ok_or("The fit graph no longer exists.")?;
    let plot = format!("layer:{}/plot:{}", w.target.layer, w.target.plot);
    if !mode {
        let t = w
            .rows
            .get(row)
            .ok_or_else(|| format!("The table of fits has no row {row}."))?;
        let mut args = fit_request_json(&t.request);
        args["graph"] = json!(graph.name);
        args["plot"] = json!(plot);
        args["mode"] = json!("single");
        remove_null_args(&mut args);
        return Ok(args);
    }
    let t = &w
        .mode_rows
        .get(row)
        .ok_or_else(|| format!("The table of fits has no row {row}."))?
        .options;
    let params = (!t.params.is_empty()).then(|| {
        t.params
            .iter()
            .map(|p| {
                json!({
                    "value": p.initial, "fixed": p.fixed, "lower": p.lower, "upper": p.upper,
                })
            })
            .collect::<Vec<_>>()
    });
    let mut args = if t.mode == FitKind::Global {
        let names = if let Some(user) = session.user_function(&t.function) {
            user.param_names()
        } else {
            super::library::by_id(&t.function)
                .ok_or("The fit function no longer exists.")?
                .param_names()
        };
        let shared = names
            .into_iter()
            .zip(&t.shared)
            .filter_map(|(name, &shared)| shared.then_some(name))
            .collect::<Vec<_>>();
        let plots = t
            .plots
            .iter()
            .map(|[l, p]| format!("layer:{l}/plot:{p}"))
            .collect::<Vec<_>>();
        let range = t.x_min.zip(t.x_max).map(|(a, b)| [a, b]);
        json!({ "mode": "global", "graph": graph.name, "function": t.function,
            "plots": plots, "params": params, "shared": shared, "x_range": range })
    } else {
        json!({ "mode": "surface", "graph": graph.name, "plot": plot, "function": t.function,
            "params": params, "grid": (t.grid > 0).then_some(t.grid), "contour": t.contour,
            "z_column": (!t.z_column.is_empty()).then_some(&t.z_column) })
    };
    remove_null_args(&mut args);
    Ok(args)
}

fn remove_null_args(args: &mut Json) {
    args.as_object_mut()
        .expect("fit arguments are an object")
        .retain(|_, value| !value.is_null());
}
