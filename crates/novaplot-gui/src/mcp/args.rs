//! Reading and checking tool arguments, and JSON forms of results.

use super::*;

/// Optional top-left corner of a new graph frame, in canvas units.
pub(super) fn frame_origin(args: &Json) -> Result<Option<[i32; 2]>, String> {
    args.get("frame_origin")
        .map(|v| {
            serde_json::from_value(v.clone())
                .map_err(|_| "frame_origin needs two integers [x, y] in canvas units.".to_owned())
        })
        .transpose()
}

/// An annotation point from its JSON (see [`point_schema`]).
pub(super) fn parse_point(v: Option<&Json>, what: &str) -> Result<AnchorPoint, String> {
    let v = v.ok_or_else(|| format!("Missing point '{what}'."))?;
    let num = |k: &str| {
        v.get(k)
            .and_then(Json::as_f64)
            .ok_or_else(|| format!("Point '{what}' needs a number '{k}'."))
    };
    let (x, y) = (num("x")?, num("y")?);
    let coords = match v.get("coords").and_then(Json::as_str) {
        None => Coords::Data,
        Some(k) => Coords::ALL
            .iter()
            .copied()
            .find(|c| c.key() == k)
            .ok_or_else(|| format!("Unknown coords '{k}': use page, layer, data or offset."))?,
    };
    let layer = opt_index(v, "layer")
        .map_err(|e| format!("Point '{what}': {e}"))?
        .unwrap_or(0);
    Ok(AnchorPoint {
        coords,
        ..AnchorPoint::data(layer, x, y)
    })
}

pub(super) fn arg_str<'a>(args: &'a Json, key: &str) -> Result<&'a str, String> {
    args.get(key)
        .and_then(Json::as_str)
        .ok_or_else(|| format!("Missing string argument '{key}'."))
}

/// The absolute file path in argument `path`. Relative paths are refused: they would resolve
/// against the working directory of the server, which the client does not know (in attach
/// mode that of the Novaplot window).
pub(super) fn path_arg(args: &Json) -> Result<PathBuf, String> {
    let path = PathBuf::from(arg_str(args, "path")?);
    if path.is_absolute() {
        Ok(path)
    } else {
        Err(format!(
            "'{}' is not an absolute path; give the full path, e.g. /home/me/data/file.csv.",
            path.display()
        ))
    }
}

/// Refuses to replace an existing file unless argument `overwrite` is true. `own` is the
/// project's own file, which saving may always replace.
pub(super) fn check_overwrite(
    path: &std::path::Path,
    args: &Json,
    own: Option<&std::path::Path>,
) -> Result<(), String> {
    let overwrite = args
        .get("overwrite")
        .and_then(Json::as_bool)
        .unwrap_or(false);
    if path.exists() && !overwrite && own != Some(path) {
        return Err(format!(
            "{} already exists. Pass overwrite: true to replace it (ask the user first), or choose another path.",
            path.display()
        ));
    }
    Ok(())
}

/// The optional index argument `key`: `None` if absent or null, an error if it is given but
/// is not a non-negative integer (instead of silently using the default).
pub(super) fn opt_index(args: &Json, key: &str) -> Result<Option<usize>, String> {
    match args.get(key) {
        None | Some(Json::Null) => Ok(None),
        Some(v) => v
            .as_u64()
            .map(|n| Some(n as usize))
            .ok_or_else(|| format!("'{key}' must be a non-negative integer, got {v}.")),
    }
}

/// The optional boolean argument `key`: `None` if absent or null, an error if it is not a boolean.
pub(super) fn opt_bool(args: &Json, key: &str) -> Result<Option<bool>, String> {
    match args.get(key) {
        None | Some(Json::Null) => Ok(None),
        Some(v) => v
            .as_bool()
            .map(Some)
            .ok_or_else(|| format!("'{key}' must be true or false, got {v}.")),
    }
}

pub(super) fn resolve_index(
    r: Option<&Json>,
    names: Vec<&str>,
    what: &str,
) -> Result<usize, String> {
    match r {
        Some(Json::Number(n)) => n
            .as_u64()
            .map(|n| n as usize)
            .filter(|n| *n < names.len())
            .ok_or_else(|| format!("No {what} {n} (there are {}).", names.len())),
        Some(Json::String(s)) => names
            .iter()
            .position(|n| n == s)
            .or_else(|| s.parse().ok().filter(|i: &usize| *i < names.len()))
            .ok_or_else(|| format!("No {what} named '{s}'. Available: {}", names.join(", "))),
        _ => Err(format!("Missing argument '{}'.", what.to_lowercase())),
    }
}

pub(super) fn graph_index(s: &Session, args: &Json) -> Result<usize, String> {
    resolve_index(
        args.get("graph"),
        s.project.graphs.iter().map(|g| g.name.as_str()).collect(),
        "graph",
    )
}

/// The optional `graphs` argument (names or indices); empty = all graphs.
pub(super) fn graph_list(s: &Session, args: &Json) -> Result<Vec<usize>, String> {
    match args.get("graphs") {
        None | Some(Json::Null) => Ok(Vec::new()),
        Some(Json::Array(items)) => items
            .iter()
            .map(|g| graph_index(s, &json!({ "graph": g })))
            .collect(),
        Some(v) => Err(format!(
            "'graphs' must be an array of graph names or indices, got {v}."
        )),
    }
}

/// The graph format named `name` (an extension) with the `dpi` and `transparent` arguments.
pub(super) fn export_format(
    args: &Json,
    name: &str,
) -> Result<novaplot_session::ExportFormat, String> {
    let dpi = match args.get("dpi") {
        None | Some(Json::Null) => 300.0,
        Some(v) => v
            .as_f64()
            .ok_or_else(|| format!("'dpi' must be a number, got {v}."))?,
    };
    let mut format = novaplot_session::ExportFormat::from_name(name, dpi)
        .ok_or_else(|| format!("Unknown format '{name}': use pdf, svg, eps, emf or png."))?;
    if let novaplot_session::ExportFormat::Png { transparent, .. } = &mut format {
        *transparent = opt_bool(args, "transparent")?.unwrap_or(false);
    }
    Ok(format)
}

/// The export size from `width_cm` / `width_in` and `scale_elements`; the page size without.
pub(super) fn export_size(args: &Json) -> Result<novaplot_session::ExportSize, String> {
    let num = |key: &str| -> Result<Option<f64>, String> {
        match args.get(key) {
            None | Some(Json::Null) => Ok(None),
            Some(v) => v
                .as_f64()
                .map(Some)
                .ok_or_else(|| format!("'{key}' must be a number, got {v}.")),
        }
    };
    let width_pt = match (num("width_cm")?, num("width_in")?) {
        (Some(_), Some(_)) => return Err("Give width_cm or width_in, not both.".into()),
        (Some(cm), None) => cm / 2.54 * 72.0,
        (None, Some(inch)) => inch * 72.0,
        (None, None) => return Ok(novaplot_session::ExportSize::Page),
    };
    Ok(novaplot_session::ExportSize::Width {
        width_pt,
        scale_elements: opt_bool(args, "scale_elements")?.unwrap_or(false),
    })
}

pub(super) fn book_index(s: &Session, args: &Json) -> Result<usize, String> {
    resolve_index(
        args.get("workbook"),
        s.project
            .workbooks
            .iter()
            .map(|w| w.name.as_str())
            .collect(),
        "workbook",
    )
}

/// The note named by argument `note` (index or name).
pub(super) fn note_index(s: &Session, args: &Json) -> Result<usize, String> {
    match args.get("note") {
        Some(Json::String(n)) => s
            .project
            .notes
            .iter()
            .position(|x| x.name == *n)
            .ok_or_else(|| format!("There is no note named {n}. See get_overview.")),
        Some(v) => v
            .as_u64()
            .map(|i| i as usize)
            .filter(|&i| i < s.project.notes.len())
            .ok_or_else(|| {
                format!(
                    "'note' must be a note index below {} or a note name, got {v}.",
                    s.project.notes.len()
                )
            }),
        None => Err("Missing 'note' (index or name).".into()),
    }
}

/// The document named by the optional argument `doc` (an id from `get_overview`); `None`
/// if it is absent or null.
pub(super) fn doc_arg(
    s: &Session,
    args: &Json,
) -> Result<Option<novaplot_session::DocRef>, String> {
    match args.get("doc") {
        None | Some(Json::Null) => Ok(None),
        Some(v) => {
            let raw = v.as_u64().ok_or_else(|| {
                format!("'doc' must be a document id (integer, from get_overview), got {v}.")
            })?;
            s.project
                .find(novaplot_session::DocId(raw))
                .map(Some)
                .ok_or_else(|| format!("There is no document with id {raw}."))
        }
    }
}

/// The document ids in the optional array argument `key`; empty if it is absent.
pub(super) fn doc_ids(
    s: &Session,
    args: &Json,
    key: &str,
) -> Result<Vec<novaplot_session::DocId>, String> {
    match args.get(key) {
        None | Some(Json::Null) => Ok(Vec::new()),
        Some(Json::Array(items)) => items
            .iter()
            .map(|v| {
                let raw = v.as_u64().ok_or_else(|| {
                    format!("'{key}' holds document ids (integers from get_overview), got {v}.")
                })?;
                let id = novaplot_session::DocId(raw);
                s.project
                    .find(id)
                    .map(|_| id)
                    .ok_or_else(|| format!("There is no document with id {raw}."))
            })
            .collect(),
        Some(v) => Err(format!(
            "'{key}' must be an array of document ids, got {v}."
        )),
    }
}

/// The column selections of `create_graph` / `add_plot`: the entries of `data`
/// (`[{workbook, x?, x_workbook?, y: [..] | ".."}, …]`), or the arguments themselves as one
/// entry. Without `x`, each Y column uses its designated X; `x_workbook` takes X from another
/// sheet (rows paired by index).
pub(super) fn plot_selections(s: &Session, args: &Json) -> Result<Vec<PlotSelection>, String> {
    let entry = |e: &Json| -> Result<PlotSelection, String> {
        let sheet = book_index(s, e)?;
        let wb = s.workbook(sheet)?;
        let ys = match e.get("y") {
            Some(Json::String(y)) => vec![column_index(wb, y)?],
            Some(Json::Array(_)) => column_list(wb, e, "y")?,
            _ => return Err("Missing 'y': a short column name or an array of them.".into()),
        };
        let x = match e.get("x").and_then(Json::as_str).filter(|x| !x.is_empty()) {
            None => XAssign::Designated,
            Some(x) => {
                let xs = match e.get("x_workbook") {
                    Some(v) => resolve_index(
                        Some(v),
                        s.project
                            .workbooks
                            .iter()
                            .map(|w| w.name.as_str())
                            .collect(),
                        "workbook",
                    )?,
                    None => sheet,
                };
                XAssign::Column {
                    sheet: xs,
                    column: column_index(s.workbook(xs)?, x)?,
                }
            }
        };
        Ok(PlotSelection { sheet, ys, x })
    };
    match args.get("data").and_then(Json::as_array) {
        Some(list) => list.iter().map(entry).collect(),
        None => Ok(vec![entry(args)?]),
    }
}

/// "Book2!B vs Book1!A, …" for the plots at `placed` in graph `gi`.
pub(super) fn plot_sources(s: &Session, gi: usize, placed: &[(usize, usize)]) -> String {
    let g = &s.project.graphs[gi];
    placed
        .iter()
        .map(|&(l, p)| g.layers[l].plots[p].data_summary())
        .collect::<Vec<_>>()
        .join(", ")
}

pub(super) fn column_index(wb: &Workbook, short: &str) -> Result<usize, String> {
    wb.columns
        .iter()
        .position(|c| c.meta.short_name == short)
        .ok_or_else(|| format!("Workbook {} has no column '{short}'.", wb.name))
}

pub(super) fn column_list(wb: &Workbook, args: &Json, key: &str) -> Result<Vec<usize>, String> {
    args.get(key)
        .and_then(Json::as_array)
        .ok_or_else(|| format!("Missing '{key}' array of short names."))?
        .iter()
        .map(|c| column_index(wb, c.as_str().unwrap_or_default()))
        .collect()
}

/// (layer, plot) from `plot` (index or path) and `layer`.
pub(super) fn plot_ref(args: &Json) -> Result<(usize, usize), String> {
    // Huge indices are refused like numeric ones (see `call_tool`).
    let index = |s: &str, prefix: &str| {
        s.strip_prefix(prefix)
            .and_then(|i| i.parse().ok())
            .filter(|i: &usize| *i <= 1 << 53)
    };
    match args.get("plot") {
        Some(Json::Number(n)) => Ok((
            opt_index(args, "layer")?.unwrap_or(0),
            n.as_u64().ok_or("'plot' must be a non-negative index.")? as usize,
        )),
        Some(Json::String(s)) => match ObjectPath::parse(s).0.as_slice() {
            [l, p] => index(l, "layer:")
                .zip(index(p, "plot:"))
                .ok_or_else(|| format!("'{s}' is not a plot path like 'layer:0/plot:2'.")),
            _ => Err(format!("'{s}' is not a plot path like 'layer:0/plot:2'.")),
        },
        _ => Err("Missing argument 'plot'.".into()),
    }
}

/// Annotation index from `shape` (index or path `shape:N`).
pub(super) fn shape_ref(args: &Json) -> Result<usize, String> {
    match args.get("shape") {
        Some(Json::Number(n)) => n
            .as_u64()
            .map(|n| n as usize)
            .ok_or_else(|| "'shape' must be a non-negative index.".into()),
        Some(Json::String(s)) => s
            .strip_prefix("shape:")
            .and_then(|i| i.parse().ok())
            .ok_or_else(|| format!("'{s}' is not an annotation path like 'shape:0'.")),
        _ => Err("Missing argument 'shape'.".into()),
    }
}

/// Sets the `text` and the style `properties` (paths relative to the annotation) given in
/// `args` on `a`, as in `add_annotation`.
pub(super) fn apply_annotation_args(a: &mut Annotation, args: &Json) -> Result<(), String> {
    if let Some(t) = args.get("text").and_then(Json::as_str) {
        a.label.text = t.to_owned();
    }
    for ch in args
        .get("properties")
        .and_then(Json::as_array)
        .into_iter()
        .flatten()
    {
        let path = ObjectPath::parse(ch.get("path").and_then(Json::as_str).unwrap_or(""));
        let key = ch
            .get("key")
            .and_then(Json::as_str)
            .ok_or("Each property needs a 'key'.")?;
        let obj = path
            .resolve(a)
            .ok_or_else(|| format!("The annotation has no part '{path}'."))?;
        let spec = obj.props().iter().find(|p| p.key == key).ok_or_else(|| {
            format!(
                "{} has no property '{key}'. Properties: {}",
                obj.type_schema().name,
                obj.props()
                    .iter()
                    .map(|p| p.key)
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        })?;
        let value = json_to_value(spec.kind, ch.get("value").unwrap_or(&Json::Null))
            .map_err(|e| format!("{path} {key}: {e}"))?;
        path.set(a, key, value)
            .map_err(|e| format!("{path} {key}: {e}"))?;
    }
    Ok(())
}

/// The methods of `fill_columns` with the arguments each one takes.
pub(super) const FILL_METHODS: &[(&str, &[&str])] = &[
    ("row_numbers", &["start"]),
    ("linear", &["start", "step"]),
    ("linspace", &["from", "to"]),
    ("logspace", &["from", "to"]),
    ("uniform", &["low", "high", "seed"]),
    ("normal", &["mean", "sd", "seed"]),
    ("repeat", &["values", "each"]),
];

/// The fill of `fill_columns` from `method` and its arguments. Arguments of other methods
/// are refused, so a mistyped call does not silently fill with defaults.
pub(super) fn parse_fill(args: &Json) -> Result<novaplot_data::fill::Fill, String> {
    use novaplot_data::fill::Fill;
    let method = arg_str(args, "method")?;
    let (_, allowed) = FILL_METHODS.iter().find(|m| m.0 == method).ok_or_else(|| {
        let names: Vec<&str> = FILL_METHODS.iter().map(|m| m.0).collect();
        format!(
            "Unknown fill method '{method}'. Use one of: {}",
            names.join(", ")
        )
    })?;
    if let Some(k) = args
        .as_object()
        .into_iter()
        .flatten()
        .map(|e| e.0)
        .find(|k| {
            !["workbook", "columns", "method"].contains(&k.as_str())
                && !allowed.contains(&k.as_str())
        })
    {
        return Err(format!(
            "'{k}' does not apply to method {method} (it takes {}).",
            allowed.join(", ")
        ));
    }
    let num = |k: &str| {
        args.get(k)
            .and_then(Json::as_f64)
            .ok_or_else(|| format!("Method {method} needs a number '{k}'."))
    };
    let seed = match args.get("seed") {
        None => 0,
        Some(v) => v
            .as_u64()
            .ok_or_else(|| format!("'seed' must be a non-negative integer, got {v}."))?,
    };
    Ok(match method {
        "row_numbers" => Fill::RowNumbers {
            start: args
                .get("start")
                .and_then(Json::as_i64)
                .ok_or("Method row_numbers needs an integer 'start'.")?,
        },
        "linear" => Fill::Linear {
            start: num("start")?,
            step: num("step")?,
        },
        "linspace" => Fill::Linspace {
            from: num("from")?,
            to: num("to")?,
        },
        "logspace" => Fill::Logspace {
            from: num("from")?,
            to: num("to")?,
        },
        "uniform" => Fill::Uniform {
            low: num("low")?,
            high: num("high")?,
            seed,
        },
        "normal" => Fill::Normal {
            mean: num("mean")?,
            sd: num("sd")?,
            seed,
        },
        _ => {
            let values = args
                .get("values")
                .and_then(Json::as_array)
                .filter(|v| !v.is_empty())
                .ok_or("Method repeat needs a non-empty array 'values'.")?
                .iter()
                .map(|v| match v {
                    Json::Null => Ok(novaplot_data::Value::Missing),
                    Json::Number(n) => Ok(n.as_i64().map_or_else(
                        || novaplot_data::Value::F64(n.as_f64().unwrap_or(f64::NAN)),
                        novaplot_data::Value::I64,
                    )),
                    Json::String(s) => Ok(novaplot_data::Value::Text(s.as_str().into())),
                    v => Err(format!("{v} is not a number, text or null.")),
                })
                .collect::<Result<Vec<_>, String>>()?;
            let each = match args.get("each") {
                None => 1,
                Some(v) => v
                    .as_u64()
                    .filter(|n| *n >= 1)
                    .ok_or_else(|| format!("'each' must be a positive integer, got {v}."))?
                    as usize,
            };
            Fill::Repeat { values, each }
        }
    })
}

/// A number for JSON output (non-finite values become null).
pub(super) fn num_json(v: f64) -> Json {
    if v.is_finite() { json!(v) } else { Json::Null }
}

/// Whether `kind` is `"auto"`: the plot type advised from the data (SI-13).
pub(super) fn is_auto_kind(args: &Json) -> bool {
    args.get("kind").and_then(Json::as_str) == Some("auto")
}

pub(super) fn plot_kind(args: &Json) -> Result<PlotKind, String> {
    match args.get("kind").and_then(Json::as_str) {
        None => Ok(PlotKind::Line),
        Some(k) => PlotKind::ALL
            .iter()
            .copied()
            .find(|p| p.key() == k || p.label().eq_ignore_ascii_case(k))
            .ok_or_else(|| {
                format!(
                    "Unknown plot kind '{k}'. Use one of: {}",
                    PlotKind::CHOICES
                        .iter()
                        .map(|c| c.0)
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            }),
    }
}

pub(super) fn pretty(v: &Json) -> String {
    serde_json::to_string_pretty(v).unwrap_or_default()
}

/// Converts a property value to JSON.
pub fn value_to_json(v: &Value) -> Json {
    match v {
        Value::Bool(b) => json!(b),
        Value::Int(i) => json!(i),
        Value::Float(x) => json!(x),
        Value::Text(s) | Value::Choice(s) => json!(s),
        Value::Color(c) => json!(c.to_string()),
        Value::Auto => json!("auto"),
    }
}

/// Converts JSON to a property value of the given kind.
pub fn json_to_value(kind: PropKind, v: &Json) -> Result<Value, String> {
    let bad = || format!("expected {}, got {v}", kind.type_name());
    Ok(match kind {
        PropKind::Bool => Value::Bool(v.as_bool().ok_or_else(bad)?),
        PropKind::Int { .. } => Value::Int(
            v.as_i64()
                .or_else(|| v.as_f64().filter(|f| f.fract() == 0.0).map(|f| f as i64))
                .ok_or_else(bad)?,
        ),
        PropKind::Float { .. } => Value::Float(v.as_f64().ok_or_else(bad)?),
        PropKind::OptFloat { .. } => match v {
            Json::Null => Value::Auto,
            Json::String(s) if s.eq_ignore_ascii_case("auto") => Value::Auto,
            _ => Value::Float(v.as_f64().ok_or_else(bad)?),
        },
        PropKind::Text { .. } => Value::Text(v.as_str().ok_or_else(bad)?.to_owned()),
        PropKind::Color => Value::Color(
            v.as_str()
                .ok_or_else(bad)?
                .parse()
                .map_err(|e| format!("{e}"))?,
        ),
        PropKind::Choice(choices) => {
            let s = v.as_str().ok_or_else(bad)?;
            let key = choices
                .iter()
                .find(|(k, l)| *k == s || l.eq_ignore_ascii_case(s))
                .map(|(k, _)| *k)
                .ok_or_else(|| {
                    format!(
                        "'{s}' is not one of {:?}",
                        choices.iter().map(|c| c.0).collect::<Vec<_>>()
                    )
                })?;
            Value::Choice(key.to_owned())
        }
    })
}

pub(super) fn kind_json(kind: PropKind) -> Json {
    match kind {
        PropKind::Choice(c) => {
            json!({ "type": "choice", "choices": c.iter().map(|(k, l)| json!({"key": k, "label": l})).collect::<Vec<_>>() })
        }
        PropKind::Float { min, max, unit, .. } | PropKind::OptFloat { min, max, unit, .. } => {
            json!({
                "type": if matches!(kind, PropKind::OptFloat { .. }) { "number or auto" } else { "number" },
                "min": min.is_finite().then_some(min), "max": max.is_finite().then_some(max), "unit": unit,
            })
        }
        PropKind::Int { min, max } => json!({ "type": "integer", "min": min, "max": max }),
        PropKind::Bool => json!({ "type": "boolean" }),
        PropKind::Text { .. } => json!({ "type": "text" }),
        PropKind::Color => json!({ "type": "colour" }),
    }
}

/// `props` with the import options of `import_file` and `preview_import` added.
pub(super) fn import_option_props(mut props: Json) -> Json {
    let options = json!({
        "delimiter": { "type": "string", "description": "auto (default), comma, semicolon, tab, space (every single space), whitespace (runs of spaces/tabs), pipe, or one ASCII character" },
        "decimal": { "type": "string", "enum": ["auto", "point", "comma"], "description": "Decimal separator (default auto)" },
        "header_rows": { "type": "integer", "description": "Rows above the data: 1st = Long Name, 2nd = Units, 3rd and further = Comments; 0 = no header. Default: detected" },
        "skip_lines": { "type": "integer", "description": "Lines to ignore at the top of the file (default 0)" },
        "comment": { "type": "string", "description": "Prefix of comment lines; empty = no comment lines. Default: #, % and //" },
        "encoding": { "type": "string", "enum": Encoding::ALL.iter().map(|e| e.name()).collect::<Vec<_>>(), "description": "Text encoding (default auto: UTF-16 with BOM, UTF-8, else Latin-1)" },
        "column_types": { "type": "array", "items": { "type": "string", "enum": ColumnType::ALL.iter().map(|t| t.name()).collect::<Vec<_>>() },
                          "description": "Type of each column by position (auto, number, text, datetime); missing entries are auto" },
        "ras_layout": { "type": "string", "enum": ["sheets", "matrix"], "description": "Rigaku .ras/.asc files with several scan blocks: sheets (default, one sheet per block) or matrix (one sheet with X and one intensity column per block, named by the changing axis, e.g. χ = 3.5°; needs the same X grid)" },
    });
    if let (Some(p), Json::Object(o)) = (props.as_object_mut(), options) {
        p.extend(o);
    }
    props
}

/// `props` with the MAT-file options of `import_file` and `preview_import` added (read with
/// [`novaplot_session::mat_options`]).
pub(super) fn mat_option_props(mut props: Json) -> Json {
    let options = json!({
        "variables": { "type": "array", "items": { "type": "string" },
                       "description": "MAT-files: the variables to read, by the names preview_import lists (a struct's name selects all its fields); default all" },
        "x": { "description": "MAT-files: the X column of each sheet: auto (default), none (all columns Y), a vector variable, fs:<scalar> (time from a sample rate) or dt:<scalar> (time from an interval); or an object from sheet key (e.g. \"n=1000\") to such a string, \"*\" for the other sheets" },
        "scalars_as_columns": { "type": "boolean", "description": "MAT-files: scalars and strings become one-row columns of the first sheet instead of metadata (default false)" },
    });
    if let (Some(p), Json::Object(o)) = (props.as_object_mut(), options) {
        p.extend(o);
    }
    props
}

/// The import options in `args` (see [`import_option_props`]); absent options are auto.
pub(super) fn import_options(args: &Json) -> Result<CsvOptions, String> {
    let text = |key: &str| -> Result<Option<&str>, String> {
        match args.get(key) {
            None | Some(Json::Null) => Ok(None),
            Some(Json::String(s)) => Ok(Some(s)),
            Some(v) => Err(format!("'{key}' must be a string, got {v}.")),
        }
    };
    let mut o = CsvOptions {
        delimiter: match text("delimiter")? {
            Some(s) => crate::import_dialog::parse_delimiter(s)?,
            None => None,
        },
        decimal_comma: match text("decimal")? {
            Some(s) => crate::import_dialog::parse_decimal(s)?,
            None => None,
        },
        header_rows: opt_index(args, "header_rows")?,
        skip_lines: opt_index(args, "skip_lines")?.unwrap_or(0),
        comment_prefix: match text("comment")? {
            Some(s) if s.trim().eq_ignore_ascii_case("auto") => None,
            Some(s) => Some(s.trim().to_owned()),
            None => None,
        },
        ..CsvOptions::default()
    };
    if o.header_rows.is_some_and(|n| n > 100) {
        return Err("'header_rows' must be at most 100.".into());
    }
    if let Some(s) = text("encoding")? {
        o.encoding = Encoding::parse(s).ok_or_else(|| {
            format!("Unknown encoding '{s}'; use auto, utf-8, latin-1 or utf-16.")
        })?;
    }
    if let Some(s) = text("ras_layout")? {
        o.ras_layout = novaplot_io::ras::RasLayout::parse(s)
            .ok_or_else(|| format!("Unknown ras_layout '{s}'; use sheets or matrix."))?;
    }
    match args.get("column_types") {
        None | Some(Json::Null) => {}
        Some(Json::Array(a)) => {
            o.column_types = a
                .iter()
                .map(|t| {
                    t.as_str().and_then(ColumnType::parse).ok_or_else(|| {
                        format!("'column_types' holds auto, number, text or datetime, got {t}.")
                    })
                })
                .collect::<Result<_, _>>()?;
        }
        Some(v) => return Err(format!("'column_types' must be an array, got {v}.")),
    }
    Ok(o)
}

fn preview_rows_json(cols: &[Column], limit: Option<usize>) -> Vec<Json> {
    let n = cols.iter().map(Column::len).max().unwrap_or(0);
    let n = limit.map_or(n, |m| n.min(m));
    (0..n)
        .map(|i| {
            json!(
                cols.iter()
                    .map(|c| match c.get(i) {
                        Ok(novaplot_data::Value::F64(x)) => json!(x),
                        Ok(novaplot_data::Value::I64(x)) => json!(x),
                        Ok(novaplot_data::Value::Missing) | Err(_) => Json::Null,
                        Ok(novaplot_data::Value::DateTime(ns)) => {
                            json!(novaplot_data::time::format_iso8601(ns))
                        }
                        Ok(v) => json!(v.to_string()),
                    })
                    .collect::<Vec<_>>()
            )
        })
        .collect()
}

fn preview_columns_json(cols: &[Column]) -> Vec<Json> {
    cols.iter()
        .map(|c| {
            json!({
                "name": c.meta.short_name, "long_name": c.meta.long_name, "units": c.meta.units,
                "comments": c.meta.comments, "type": c.data_type().to_string(),
            })
        })
        .collect()
}

fn preview_metadata_json(metadata: &[(String, String)]) -> Vec<Json> {
    metadata
        .iter()
        .map(|(k, v)| json!({ "key": k, "value": v }))
        .collect()
}

/// A preview as JSON: detected options, columns and rows (as in get_workbook_data).
pub(super) fn preview_json(p: &novaplot_io::Preview) -> Json {
    let cols = &p.imported.columns;
    let rows = preview_rows_json(cols, None);
    let d = &p.detected;
    json!({
        "detected": {
            "delimiter": crate::import_dialog::delimiter_name(d.delimiter),
            "decimal": if d.decimal_comma { "comma" } else { "point" },
            "header_rows": d.header_rows,
            "encoding": d.encoding.name(),
            "column_types": d.column_types.iter().map(|t| t.name()).collect::<Vec<_>>(),
        },
        "columns": preview_columns_json(cols),
        "rows": rows,
        "metadata": preview_metadata_json(&p.imported.metadata),
        "warnings": p.imported.warnings,
        "complete": p.complete,
        "bytes_read": p.bytes_read,
        "file_size": p.file_size,
    })
}

/// A preview of a Rigaku SmartLab `.ras` or `.asc` file as JSON (first scan block at top
/// level plus all scan blocks in `tables`, each truncated to `max_rows`; `format` from the
/// metadata).
pub(super) fn ras_preview_json(
    tables: &[novaplot_io::Imported],
    max_rows: usize,
    file_size: u64,
) -> Json {
    let total_rows =
        |t: &novaplot_io::Imported| t.columns.iter().map(Column::len).max().unwrap_or(0);
    let complete = tables.iter().all(|t| total_rows(t) <= max_rows);
    let table_json = |t: &novaplot_io::Imported| {
        json!({
            "name": t.name,
            "total_rows": total_rows(t),
            "columns": preview_columns_json(&t.columns),
            "rows": preview_rows_json(&t.columns, Some(max_rows)),
            "metadata": preview_metadata_json(&t.metadata),
            "warnings": t.warnings,
        })
    };
    let first = &tables[0];
    let format = first
        .metadata
        .iter()
        .find(|(k, _)| k == "format")
        .map_or("RAS", |(_, v)| v.as_str());
    json!({
        "format": format,
        "name": first.name,
        "columns": preview_columns_json(&first.columns),
        "rows": preview_rows_json(&first.columns, Some(max_rows)),
        "metadata": preview_metadata_json(&first.metadata),
        "warnings": first.warnings,
        "tables": tables.iter().map(table_json).collect::<Vec<_>>(),
        "complete": complete,
        "bytes_read": file_size,
        "file_size": file_size,
    })
}

pub(super) fn column_json(c: &Column) -> Json {
    json!({
        "name": c.meta.short_name, "long_name": c.meta.long_name, "units": c.meta.units,
        "role": format!("{:?}", c.meta.role).to_lowercase(), "type": c.data_type().to_string(),
        "rows": c.len(), "missing": c.missing_count(), "formula": c.meta.formula,
        "masked": c.masked_count(),
        // 1-based; the first 1000 only.
        "masked_rows": (0..c.len()).filter(|&i| c.is_masked(i)).take(1000).map(|i| i + 1).collect::<Vec<_>>(),
    })
}

/// Column indices named by the optional 'columns' argument (short names); all if absent.
pub(super) fn column_indices(wb: &Workbook, args: &Json) -> Result<Vec<usize>, String> {
    let Some(names) = args.get("columns").and_then(Json::as_array) else {
        return Ok((0..wb.columns.len()).collect());
    };
    names
        .iter()
        .map(|n| {
            let n = n.as_str().ok_or("'columns' holds short names (strings).")?;
            wb.columns
                .iter()
                .position(|c| c.meta.short_name == n)
                .ok_or_else(|| format!("Workbook {} has no column '{n}'.", wb.name))
        })
        .collect()
}

pub(super) fn parse_role(s: &str) -> Result<ColumnRole, String> {
    Ok(match s.to_lowercase().as_str() {
        "x" => ColumnRole::X,
        "y" => ColumnRole::Y,
        "z" => ColumnRole::Z,
        "xerr" | "x_err" => ColumnRole::XErr,
        "yerr" | "y_err" => ColumnRole::YErr,
        "label" => ColumnRole::Label,
        "ignore" => ColumnRole::Ignore,
        "group" => ColumnRole::Group,
        _ => return Err(format!("Unknown column role '{s}'.")),
    })
}
