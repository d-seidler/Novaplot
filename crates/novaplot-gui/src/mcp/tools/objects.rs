//! Tools for the parts of a graph (object tree, properties, selection, schema) and for the
//! display properties of sheets (`get_properties` / `set_properties` with `workbook`).

use super::*;

/// Plots `refs` as JSON: graph name, layer and plot index.
fn plot_list(s: &Session, refs: &[novaplot_session::PlotRef]) -> Json {
    json!(
        refs.iter()
            .map(|r| json!({
                "graph": s.project.graph(r.graph).map(|g| g.name.clone()),
                "layer": r.layer,
                "plot": r.plot,
            }))
            .collect::<Vec<_>>()
    )
}

/// Owning plot of an inspectable plot or one of its subparts.
fn plot_ref(
    graph: novaplot_session::DocId,
    path: &ObjectPath,
) -> Option<novaplot_session::PlotRef> {
    let index = |prefix: &str| {
        path.0
            .iter()
            .find_map(|x| x.strip_prefix(prefix)?.parse::<usize>().ok())
    };
    Some(novaplot_session::PlotRef {
        graph,
        layer: index("layer:")?,
        plot: index("plot:")?,
    })
}

/// Plots using the Y column of this plot.
fn plot_used_by(s: &Session, me: novaplot_session::PlotRef) -> Json {
    let p = &s.project;
    let y = p
        .columns_of_plot(me)
        .into_iter()
        .find(|c| c.2 == novaplot_plot::PlotRole::Y);
    let others: Vec<_> = y
        .map(|(sheet, col, _)| p.plots_using(sheet, &[col.as_str()]))
        .unwrap_or_default()
        .into_iter()
        .filter(|r| *r != me)
        .collect();
    plot_list(s, &others)
}

/// For the column path `column:<name>` of sheet `book`: the plots of all graphs that read
/// the column (SI-02); `null` for other paths.
fn column_used_by(s: &Session, book: usize, path: &str) -> Json {
    let Some(name) = path.strip_prefix("column:").filter(|n| !n.contains('/')) else {
        return Json::Null;
    };
    let Some(wb) = s.project.workbooks.get(book) else {
        return Json::Null;
    };
    plot_list(s, &s.project.plots_using(wb.doc.id, &[name]))
}

/// Runs tool `name` if it belongs to this group (`None` otherwise).
pub(super) fn call(host: &mut dyn Host, name: &str, args: &Json) -> Result<Option<String>, String> {
    let out = match name {
        "get_object_tree" if args.get("page_position").is_some() => {
            let s = host.session();
            let graph = s.graph(graph_index(s, args)?)?;
            let [x, y]: [f64; 2] = serde_json::from_value(args["page_position"].clone())
                .map_err(|_| "page_position needs two page coordinates in points.")?;
            let plots = crate::graph_view::plots_at_page(graph, &s.project, x, y);
            let names = ObjectNames::new(graph, &s.project);
            let nodes: Vec<_> = plots.into_iter().map(|(l, p)| {
                let plot = &graph.layers[l].plots[p];
                json!({"path": format!("layer:{l}/plot:{p}"), "name": plot.display_name(&s.project),
                    "label": names.label(&ObjectPath::parse(&format!("layer:{l}/plot:{p}"))),
                    "layer": l, "sheet": plot.source, "y_column": plot.y_column})
            }).collect();
            pretty(&json!(nodes))
        }
        "get_object_tree" => {
            let s = host.session();
            let g = s.graph(graph_index(s, args)?)?;
            let names = ObjectNames::new(g, &s.project);
            let mut nodes = Vec::new();
            walk(g, &mut |path, obj, depth| {
                let name = path
                    .0
                    .last()
                    .map_or_else(|| obj.display_name(), |seg| part_name(seg, obj));
                let relevant = crate::inspector::path_relevant(g, path);
                nodes.push(json!({ "path": path.to_string(), "name": name, "label": names.label(path), "type": obj.type_schema().name, "depth": depth, "relevant": relevant }));
            });
            pretty(&json!(nodes))
        }
        "get_properties" if args.get("note").is_some() => {
            let s = host.session();
            let note = &s.project.notes[note_index(s, args)?];
            pretty(
                &json!({"note": note.name, "id": note.doc.id, "text": note.text,
                "links": novaplot_session::note_links(&note.text)}),
            )
        }
        "get_properties" if args.get("graph").is_none() && args.get("workbook").is_some() => {
            let s = host.session();
            let b = book_index(s, args)?;
            let path = args.get("path").and_then(Json::as_str).unwrap_or("");
            let obj = s.sheet_object(b, path)?;
            pretty(&json!({
                "workbook": s.workbook(b)?.name,
                "path": path,
                "type": obj.type_schema().name,
                "description": obj.type_schema().description,
                "properties": obj.props().iter().map(|p| json!({
                    "key": p.key, "label": p.label, "value": obj.get(p.key).as_ref().map(value_to_json),
                    "kind": kind_json(p.kind), "group": p.group, "help": p.help, "details": p.details,
                })).collect::<Vec<_>>(),
                "parts": sheet_parts(s, b, path)?,
                "made_by": made_by(s, b, path)?,
                "dependents": doc_list(s, &s.project.dependents_of(s.workbook(b)?.doc.id)),
                "used_by": column_used_by(s, b, path),
            }))
        }
        "set_properties" if args.get("graph").is_none() && args.get("workbook").is_some() => {
            let s = host.session();
            let b = book_index(s, args)?;
            let changes = args
                .get("changes")
                .and_then(Json::as_array)
                .ok_or("Missing 'changes' array.")?;
            // Changes are grouped by path; each path is one undo step.
            let mut by_path: Vec<(String, Vec<(String, novaplot_core::props::Value)>)> = Vec::new();
            for ch in changes {
                let path = ch
                    .get("path")
                    .and_then(Json::as_str)
                    .unwrap_or("")
                    .to_owned();
                let key = ch
                    .get("key")
                    .and_then(Json::as_str)
                    .ok_or("Each change needs a 'key'.")?;
                if ch.get("reset").is_some_and(|r| !r.is_null()) {
                    return Err(
                        "\"reset\" is for graph parts; give a 'value' for sheet properties.".into(),
                    );
                }
                let obj = s.sheet_object(b, &path)?;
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
                let raw = ch.get("value").unwrap_or(&Json::Null);
                let value = length_in_points(spec.kind, raw)
                    .and_then(|v| json_to_value(spec.kind, v.as_ref().unwrap_or(raw)))
                    .map_err(|e| format!("{path} {key}: {e}"))?;
                match by_path.iter_mut().find(|(p, _)| *p == path) {
                    Some((_, list)) => list.push((key.to_owned(), value)),
                    None => by_path.push((path, vec![(key.to_owned(), value)])),
                }
            }
            let msg = s.group("Change sheet display", |s| {
                let mut msgs = Vec::new();
                for (path, list) in &by_path {
                    msgs.push(s.set_sheet_properties(b, path, list)?);
                }
                Ok(msgs.join(" "))
            })?;
            host.on_tool_call(name, &msg);
            msg
        }
        "get_properties" => {
            let s = host.session();
            let g = s.graph(graph_index(s, args)?)?;
            let path = ObjectPath::parse(args.get("path").and_then(Json::as_str).unwrap_or(""));
            let obj = path
                .resolve(g)
                .ok_or_else(|| format!("No object at '{path}'. See get_object_tree."))?;
            let plot = plot_ref(g.doc.id, &path);
            let columns = plot.map(|r| {
                s.project.columns_of_plot(r).into_iter().map(|(sheet, name, role)| {
                json!({"sheet_id": sheet.0, "column": name, "role": role.id()})
            }).collect::<Vec<_>>()
            });
            pretty(&json!({
                "path": path.to_string(),
                "name": ObjectNames::new(g, &s.project).breadcrumb(&path),
                "type": obj.type_schema().name,
                "description": obj.type_schema().description,
                "properties": obj.props().iter().map(|p| json!({
                    "key": p.key, "label": p.label, "value": obj.get(p.key).as_ref().map(value_to_json),
                    "kind": kind_json(p.kind), "group": p.group, "help": p.help, "details": p.details,
                })).collect::<Vec<_>>(),
                "parts": obj.children().iter().map(|(seg, c)| json!({ "path": path.child(seg.clone()).to_string(), "name": part_name(seg, *c), "label": ObjectNames::new(g, &s.project).label(&path.child(seg.clone())) })).collect::<Vec<_>>(),
                "sources": doc_list(s, &s.project.sources_of_graph(g.doc.id)),
                "used_by": plot.map(|r| plot_used_by(s, r)),
                "source_columns": columns,
            }))
        }
        "set_properties" => {
            let s = host.session();
            let gi = graph_index(s, args)?;
            let changes = args
                .get("changes")
                .and_then(Json::as_array)
                .ok_or("Missing 'changes' array.")?;
            let g = s.graph(gi)?;
            let mut parsed = Vec::new();
            // Entries with "reset": true go back to the built-in value instead.
            let mut resets = Vec::new();
            for ch in changes {
                let path = ObjectPath::parse(ch.get("path").and_then(Json::as_str).unwrap_or(""));
                let key = ch
                    .get("key")
                    .and_then(Json::as_str)
                    .ok_or("Each change needs a 'key'.")?;
                let obj = path
                    .resolve(g)
                    .ok_or_else(|| format!("No object at '{path}'."))?;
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
                if ch.get("reset").and_then(Json::as_bool) == Some(true) {
                    if ch.get("value").is_some() {
                        return Err(format!(
                            "{path} {key}: give either 'value' or \"reset\": true, not both."
                        ));
                    }
                    resets.push((path, key.to_owned()));
                    continue;
                }
                let raw = ch.get("value").unwrap_or(&Json::Null);
                let value = length_in_points(spec.kind, raw)
                    .and_then(|v| json_to_value(spec.kind, v.as_ref().unwrap_or(raw)))
                    .map_err(|e| format!("{path} {key}: {e}"))?;
                parsed.push((path, key.to_owned(), value));
            }
            let n = parsed.len() + resets.len();
            match (parsed.is_empty(), resets.is_empty()) {
                (_, true) => {
                    s.set_properties(gi, parsed)?;
                }
                (true, false) => {
                    s.reset_properties(gi, &resets)?;
                }
                (false, false) => {
                    s.group("Set properties", |s| {
                        s.set_properties(gi, parsed)?;
                        s.reset_properties(gi, &resets)
                    })?;
                }
            }
            host.on_tool_call(name, &format!("{n} change(s)"));
            format!("Applied {n} change(s) as one undo step.")
        }
        "select" => {
            let has = |k: &str| args.get(k).is_some_and(|v| !v.is_null());
            if !has("graph") && !has("workbook") {
                return Err(
                    "Give 'graph' (with 'path' or 'paths') or 'workbook' (with 'columns').".into(),
                );
            }
            if !has("workbook") && !has("columns") {
                return select_parts(host, args).map(Some);
            }
            let ctx: serde_json::Map<String, Json> =
                ["graph", "path", "paths", "workbook", "columns"]
                    .into_iter()
                    .filter_map(|k| Some((k.to_owned(), args.get(k)?.clone())))
                    .collect();
            let win = host.resolve_window(None)?;
            let ctx = Json::Object(ctx);
            in_window(host, win, |h| Ok(apply_context(h, win, &ctx)?.join(" ")))?
        }
        "get_schema" => {
            let filter = args.get("type").and_then(Json::as_str);
            let essentials = |list: &[novaplot_core::props::Essential]| {
                list.iter()
                    .map(|e| json!({"path": e.path, "label": e.label}))
                    .collect::<Vec<_>>()
            };
            let schemas: Vec<Json> = novaplot_session::schema::all()
                .into_iter()
                .filter(|s| filter.is_none_or(|f| s.name.eq_ignore_ascii_case(f)))
                .map(|s| json!({
                    "type": s.name, "description": s.description,
                    "essentials": essentials(s.essentials),
                    "variants": s.variants.iter().map(|v| json!({"key": v.key, "choices": v.choices,
                        "essentials": essentials(v.essentials)})).collect::<Vec<_>>(),
                    "properties": s.props.iter().map(|p| json!({
                        "section": p.section.map_or(p.group, |s| s.label()),
                        "section_order": p.section.map(|s| s as usize),
                        "essential_order": s.essential_order(p.key),
                        "integer_unit": p.int_suffix.trim(),
                        "key": p.key, "label": p.label, "kind": kind_json(p.kind), "group": p.group, "help": p.help, "details": p.details,
                    })).collect::<Vec<_>>(),
                }))
                .collect();
            if schemas.is_empty() {
                return Err(format!("Unknown type '{}'.", filter.unwrap_or_default()));
            }
            pretty(&json!(schemas))
        }
        _ => return Ok(None),
    };
    Ok(Some(out))
}

/// A length property (unit pt) given as text with a unit (`"8 cm"`, `"3.5in"`) as a number of
/// points; `None` for anything else. Numbers and text without unit are points here, whatever
/// unit the user chose for the inspector.
fn length_in_points(kind: PropKind, v: &Json) -> Result<Option<Json>, String> {
    let is_length = matches!(
        kind,
        PropKind::Float { unit: "pt", .. } | PropKind::OptFloat { unit: "pt", .. }
    );
    match v {
        Json::String(s) if is_length && !s.trim().eq_ignore_ascii_case("auto") => {
            novaplot_session::prefs::parse_length(s, novaplot_session::prefs::LengthUnit::Pt)
                .map(|pt| Some(json!(pt)))
        }
        _ => Ok(None),
    }
}

/// The parts below sheet object `path` of sheet `b`: the columns of the sheet, the display of
/// a column.
fn sheet_parts(s: &novaplot_session::Session, b: usize, path: &str) -> Result<Vec<Json>, String> {
    use novaplot_session::sheet_view::{COLUMN_PREFIX, DISPLAY_SUFFIX, column_path};
    let wb = s.workbook(b)?;
    Ok(if path.is_empty() {
        wb.columns
            .iter()
            .map(|c| json!({ "path": column_path(&c.meta.short_name), "name": c.meta.display_name() }))
            .collect()
    } else if path.starts_with(COLUMN_PREFIX) && !path.ends_with(DISPLAY_SUFFIX) {
        vec![json!({ "path": format!("{path}{DISPLAY_SUFFIX}"), "name": "Display" })]
    } else {
        Vec::new()
    })
}

/// Documents `ids` as `{id, kind, name, folder}` (the folder is the home folder): the sources
/// of a graph or the dependents of a sheet.
fn doc_list(s: &novaplot_session::Session, ids: &[novaplot_session::DocId]) -> Vec<Json> {
    use novaplot_session::DocRef;
    let p = &s.project;
    ids.iter()
        .filter_map(|&id| {
            let (kind, name) = match p.find(id)? {
                DocRef::Sheet(i) => ("sheet", p.workbooks[i].name.as_str()),
                DocRef::Graph(i) => ("graph", p.graphs[i].name.as_str()),
                DocRef::Note(i) => ("note", p.notes[i].name.as_str()),
            };
            Some(json!({ "id": id.0, "kind": kind, "name": name, "folder": p.folder_of(id) }))
        })
        .collect()
}

/// How the column at `path` (or, for `""`, the results in the sheet) were made: operation,
/// input, settings and the record id for `rerun_operation`.
fn made_by(s: &novaplot_session::Session, b: usize, path: &str) -> Result<Json, String> {
    use novaplot_session::sheet_view::{COLUMN_PREFIX, DISPLAY_SUFFIX};
    let one = |p: &novaplot_session::provenance::Provenance| {
        json!({
            "operation": p.label, "input": p.input, "summary": p.summary(),
            "settings": p.settings.iter().map(|(k, v)| json!({ "label": k, "value": v })).collect::<Vec<_>>(),
            "record": p.record, "mode": p.mode.map(|m| m.id()),
        })
    };
    let wb = s.workbook(b)?;
    Ok(match path.strip_prefix(COLUMN_PREFIX) {
        None => json!(s.sheet_provenance(b).iter().map(one).collect::<Vec<_>>()),
        Some(rest) => {
            let name = rest.strip_suffix(DISPLAY_SUFFIX).unwrap_or(rest);
            let col = wb.columns.iter().position(|c| c.meta.short_name == name);
            col.and_then(|c| s.column_provenance(b, c))
                .as_ref()
                .map_or(Json::Null, one)
        }
    })
}
