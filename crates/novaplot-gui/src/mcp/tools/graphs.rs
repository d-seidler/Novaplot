//! Tools that build graphs: plots, layers, annotations, panels, axes.

use super::*;

/// Runs tool `name` if it belongs to this group (`None` otherwise).
pub(super) fn call(host: &mut dyn Host, name: &str, args: &Json) -> Result<Option<String>, String> {
    let out = match name {
        "create_graph" => {
            let win = host.resolve_window(args.get("window"))?;
            in_window(host, win, |h| {
                let s = h.session();
                let sel = plot_selections(s, args)?;
                let double_y = args
                    .get("double_y")
                    .and_then(Json::as_bool)
                    .unwrap_or(false);
                let origin = frame_origin(args)?;
                let target = if let Some(origin) = origin {
                    PlotTarget::NewFrame { origin, double_y }
                } else if double_y {
                    PlotTarget::NewDoubleY
                } else {
                    PlotTarget::NewGraph
                };
                let new_name = args
                    .get("name")
                    .and_then(Json::as_str)
                    .map(str::trim)
                    .filter(|n| !n.is_empty());
                if let Some(n) = new_name
                    && s.project.graphs.iter().any(|g| g.name == n)
                {
                    return Err(format!(
                        "There is already a graph named '{n}'; graph names are unique."
                    ));
                }
                let auto = is_auto_kind(args);
                let kind = if auto {
                    s.advise_plot(&sel).kind
                } else {
                    plot_kind(args)?
                };
                let request = PlotRequest::new(kind, target);
                let placed = s.group("Create graph", |s| {
                    let placed = match group_by(args)? {
                        Some(group) => s.plot_grouped(&sel, &request, &group)?,
                        None if auto && !double_y => match origin {
                            Some(origin) => s.quick_plot_in_frame(
                                &sel,
                                novaplot_session::prefs::PlotAdviceMode::Apply,
                                origin,
                            )?,
                            None => s.quick_plot_with(
                                &sel,
                                novaplot_session::prefs::PlotAdviceMode::Apply,
                            )?,
                        },
                        None => s.plot_selection(&sel, &request)?,
                    };
                    if let Some(n) = new_name {
                        s.project.graphs[placed.graph].name = n.to_owned();
                    }
                    Ok(placed)
                })?;
                let gi = placed.graph;
                let mut msg = format!(
                    "Created graph {} (index {gi}) with {} plot(s): {}{}",
                    s.project.graphs[gi].name,
                    placed.plots.len(),
                    plot_sources(s, gi, &placed.plots),
                    missing_z_warning(s, gi, &placed.plots)
                );
                if auto {
                    msg = format!("{msg}\n{}", placed.message);
                }
                h.on_tool_call(name, &msg);
                Ok(msg)
            })?
        }
        "add_plot" => {
            let s = host.session();
            let gi = graph_index(s, args)?;
            let layer = opt_index(args, "layer")?.unwrap_or(0);
            let sel = plot_selections(s, args)?;
            let kind = if is_auto_kind(args) {
                s.advise_plot(&sel).kind
            } else {
                plot_kind(args)?
            };
            let request = PlotRequest::new(kind, PlotTarget::Layer { graph: gi, layer });
            let placed = match group_by(args)? {
                Some(group) => s.plot_grouped(&sel, &request, &group)?,
                None => s.plot_selection(&sel, &request)?,
            };
            let paths: Vec<String> = placed
                .plots
                .iter()
                .map(|(l, p)| format!("layer:{l}/plot:{p}"))
                .collect();
            let msg = format!(
                "Added plot at {}: {}{}",
                paths.join(", "),
                plot_sources(s, gi, &placed.plots),
                missing_z_warning(s, gi, &placed.plots)
            );
            host.on_tool_call(name, &msg);
            msg
        }
        "set_plot_data" => {
            let s = host.session();
            let gi = graph_index(s, args)?;
            let (layer, plot) = plot_ref(args)?;
            let role_id = arg_str(args, "role")?;
            let role = PlotRole::from_id(role_id).ok_or_else(|| {
                format!(
                    "Unknown role '{role_id}'. Use one of: {}",
                    PlotRole::ALL.map(PlotRole::id).join(", ")
                )
            })?;
            let bi = book_index(s, args)?;
            let column = args.get("column").and_then(Json::as_str).unwrap_or("");
            let msg = s.set_plot_data(gi, layer, plot, role, bi, column)?;
            host.on_tool_call(name, &msg);
            msg
        }
        "advise_plot" => {
            let s = host.session();
            // Without y (and data): every Y column of the workbook.
            let sel = if args.get("y").is_none() && args.get("data").is_none() {
                let b = book_index(s, args)?;
                let wb = s.workbook(b)?;
                let ys: Vec<usize> = (0..wb.columns.len())
                    .filter(|&c| wb.columns[c].meta.role == novaplot_data::ColumnRole::Y)
                    .collect();
                vec![PlotSelection::designated(b, &ys)]
            } else {
                plot_selections(s, args)?
            };
            let a = s.advise_plot(&sel);
            let layout = match a.layout {
                novaplot_session::infer::AdvisedLayout::OneLayer => "one_layer",
                novaplot_session::infer::AdvisedLayout::StackedPanels => "stacked_panels",
            };
            pretty(&json!({
                "kind": a.type_id(),
                "alternative": a.alternative.map(|k| k.key()),
                "x_scale": a.x_scale.key(),
                "y_scale": a.y_scale.key(),
                "layout": layout,
                "panels": a.panels.iter().map(|(unit, _)| unit).collect::<Vec<_>>(),
                "reasons": a.reasons,
            }))
        }
        "describe_designations" => {
            let s = host.session();
            let wb = s.workbook(book_index(s, args)?)?;
            let name_of = |c: Option<usize>| c.map(|c| wb.columns[c].meta.short_name.clone());
            pretty(&json!({
                "workbook": wb.name,
                "columns": wb.designations().iter().zip(&wb.columns).map(|(d, c)| json!({
                    "name": c.meta.short_name, "long_name": c.meta.long_name,
                    "designation": d.label(), "role": format!("{:?}", d.role).to_lowercase(),
                    "group": d.group, "x": name_of(d.x),
                })).collect::<Vec<_>>(),
            }))
        }
        "add_columns_to_layer" => {
            let s = host.session();
            let gi = graph_index(s, args)?;
            let bi = book_index(s, args)?;
            let layer = opt_index(args, "layer")?.unwrap_or(0);
            let cols = column_list(s.workbook(bi)?, args, "columns")?;
            let msg = s.add_columns_to_layer(gi, layer, bi, &cols)?;
            host.on_tool_call(name, &msg);
            msg
        }
        "set_layer_x" => {
            let s = host.session();
            let gi = graph_index(s, args)?;
            let bi = book_index(s, args)?;
            let layer = opt_index(args, "layer")?.unwrap_or(0);
            let x = column_index(s.workbook(bi)?, arg_str(args, "column")?)?;
            let msg = s.set_layer_x(gi, layer, bi, x)?;
            host.on_tool_call(name, &msg);
            msg
        }
        "move_plot" => {
            let s = host.session();
            let gi = graph_index(s, args)?;
            let path = ObjectPath::parse(arg_str(args, "path")?);
            let index = |seg: Option<&String>, prefix: &str| {
                seg.and_then(|s| s.strip_prefix(prefix)?.parse::<usize>().ok())
            };
            let (layer, plot) = index(path.0.first(), "layer:")
                .zip(index(path.0.get(1), "plot:"))
                .ok_or("'path' must name a plot, e.g. 'layer:0/plot:1'.")?;
            let to_graph = match args.get("to_graph") {
                None | Some(Json::Null) => gi,
                r => resolve_index(
                    r,
                    s.project.graphs.iter().map(|g| g.name.as_str()).collect(),
                    "graph",
                )?,
            };
            let to_layer = opt_index(args, "to_layer")?.unwrap_or(layer);
            let to_index = opt_index(args, "to_index")?;
            let copy = args.get("copy").and_then(Json::as_bool).unwrap_or(false);
            let p = s.move_plot(gi, layer, plot, to_graph, to_layer, to_index, copy)?;
            let msg = format!(
                "{} plot to {} at {p}.",
                if copy { "Copied" } else { "Moved" },
                s.project.graphs[to_graph].name
            );
            host.on_tool_call(name, &msg);
            msg
        }
        "copy_objects" => {
            let s = host.session();
            let gi = graph_index(s, args)?;
            let list = args
                .get("paths")
                .and_then(Json::as_array)
                .filter(|l| !l.is_empty())
                .ok_or("Missing 'paths': the texts, annotations and plots to copy, e.g. ['text:0', 'layer:0/plot:1'].")?;
            let mut objects = Vec::new();
            let mut seen: Vec<Vec<String>> = Vec::new();
            for p in list {
                let path = ObjectPath::parse(p.as_str().ok_or("'paths' must be strings.")?);
                let object = s
                    .object_at(gi, &path)
                    .ok_or_else(|| format!("{path} is not a text, annotation or plot."))?;
                // The whole object once, also when two of its parts are named.
                let n = if matches!(object, novaplot_session::GraphObject::Plot(_)) {
                    2
                } else {
                    1
                };
                let key: Vec<String> = path.0.iter().take(n).cloned().collect();
                if !seen.contains(&key) {
                    seen.push(key);
                    objects.push(object);
                }
            }
            let to_graph = match args.get("to_graph") {
                None | Some(Json::Null) => return Err("Missing 'to_graph'.".into()),
                r => resolve_index(
                    r,
                    s.project.graphs.iter().map(|g| g.name.as_str()).collect(),
                    "graph",
                )?,
            };
            let to_layer = opt_index(args, "to_layer")?.unwrap_or(0);
            let layers = s.graph(to_graph)?.layers.len();
            if to_layer >= layers {
                return Err(format!(
                    "Graph {} has no layer {to_layer} (it has {layers}).",
                    s.project.graphs[to_graph].name
                ));
            }
            // Plots go into the selected layer of the target graph.
            s.select(to_graph, ObjectPath::parse(&format!("layer:{to_layer}")))?;
            let paths = s.paste_objects(to_graph, objects)?;
            let msg = format!(
                "Copied {} object(s) to {} as one undo step: {}.",
                paths.len(),
                s.project.graphs[to_graph].name,
                paths
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join(", ")
            );
            host.on_tool_call(name, &msg);
            msg
        }
        "add_layer" => {
            let s = host.session();
            let gi = graph_index(s, args)?;
            let layer = opt_index(args, "layer")?.unwrap_or(0);
            let kind = match arg_str(args, "kind")? {
                "right_y" => NewLayer::RightY { host: layer },
                "inset" => NewLayer::Inset { host: layer },
                "panel" => NewLayer::PanelBelow,
                k => {
                    return Err(format!(
                        "Unknown layer kind '{k}': use right_y, inset or panel."
                    ));
                }
            };
            let li = s.add_layer(gi, kind)?;
            let msg = format!("Added layer:{li} to {}.", s.project.graphs[gi].name);
            host.on_tool_call(name, &msg);
            msg
        }
        "add_annotation" => {
            let s = host.session();
            let gi = graph_index(s, args)?;
            let kind = arg_str(args, "kind")?;
            let kind = AnnotationKind::ALL
                .iter()
                .copied()
                .find(|k| k.key() == kind)
                .ok_or_else(|| format!("Unknown annotation kind '{kind}'."))?;
            let start = parse_point(args.get("start"), "start")?;
            let end = parse_point(args.get("end"), "end")?;
            let mut a = Annotation::new(kind, start, end);
            apply_annotation_args(&mut a, args)?;
            let i = s.add_annotation(gi, a)?;
            let msg = format!(
                "Added shape:{i} ({}).",
                novaplot_session::describe_annotation(&s.project.graphs[gi].shapes[i])
            );
            host.on_tool_call(name, &msg);
            msg
        }
        "move_annotation" => {
            let s = host.session();
            let gi = graph_index(s, args)?;
            let i = shape_ref(args)?;
            let part = match args.get("part") {
                None | Some(Json::Null) => AnnotationPart::Whole,
                Some(Json::String(p)) if p == "whole" => AnnotationPart::Whole,
                Some(Json::String(p)) if p == "start" => AnnotationPart::Start,
                Some(Json::String(p)) if p == "end" => AnnotationPart::End,
                Some(p) => return Err(format!("Unknown part {p}: use whole, start or end.")),
            };
            let num = |k: &str| {
                args.get(k)
                    .and_then(Json::as_f64)
                    .ok_or(format!("Missing number '{k}'."))
            };
            s.move_annotation(gi, i, part, (num("dx")?, num("dy")?), None, None)?;
            let msg = format!(
                "Moved shape:{i} ({}).",
                novaplot_session::describe_annotation(&s.project.graphs[gi].shapes[i])
            );
            host.on_tool_call(name, &msg);
            msg
        }
        "replace_annotation" => {
            let s = host.session();
            let gi = graph_index(s, args)?;
            let i = shape_ref(args)?;
            let shapes = &s.project.graphs[gi].shapes;
            let mut a = shapes.get(i).cloned().ok_or_else(|| {
                format!(
                    "There is no annotation {i} (the graph has {}).",
                    shapes.len()
                )
            })?;
            if !["kind", "start", "end", "text", "properties"]
                .iter()
                .any(|k| args.get(*k).is_some_and(|v| !v.is_null()))
            {
                return Err("Nothing to change: give kind, start, end, text or properties.".into());
            }
            if let Some(kind) = args.get("kind").filter(|v| !v.is_null()) {
                let kind = kind.as_str().ok_or("'kind' must be a string.")?;
                a.kind = AnnotationKind::ALL
                    .iter()
                    .copied()
                    .find(|k| k.key() == kind)
                    .ok_or_else(|| format!("Unknown annotation kind '{kind}'."))?;
            }
            if args.get("start").is_some_and(|v| !v.is_null()) {
                a.start = parse_point(args.get("start"), "start")?;
            }
            if args.get("end").is_some_and(|v| !v.is_null()) {
                a.end = parse_point(args.get("end"), "end")?;
            }
            apply_annotation_args(&mut a, args)?;
            s.replace_annotation(gi, i, a, None)?;
            let msg = format!(
                "Changed shape:{i} ({}).",
                novaplot_session::describe_annotation(&s.project.graphs[gi].shapes[i])
            );
            host.on_tool_call(name, &msg);
            msg
        }
        "add_reference_line" => {
            let s = host.session();
            let gi = graph_index(s, args)?;
            let layer = opt_index(args, "layer")?.unwrap_or(0);
            let axis = match arg_str(args, "axis")? {
                "x" => ReferenceAxis::X,
                "y" => ReferenceAxis::Y,
                a => return Err(format!("Unknown axis '{a}': use x or y.")),
            };
            let value = args
                .get("value")
                .and_then(Json::as_f64)
                .ok_or("Missing number 'value'.")?;
            let msg = s.add_reference_line(gi, layer, axis, value)?;
            let n = s.project.graphs[gi].layers[layer].references.len();
            let msg = format!("{msg} Path: layer:{layer}/ref:{}.", n - 1);
            host.on_tool_call(name, &msg);
            msg
        }
        "move_layer" | "swap_panels" => {
            let s = host.session();
            let gi = graph_index(s, args)?;
            let index = |k: &str| {
                args.get(k)
                    .and_then(Json::as_u64)
                    .map(|n| n as usize)
                    .ok_or(format!("Missing integer '{k}'."))
            };
            let (from, to) = (index("from")?, index("to")?);
            let msg = if name == "swap_panels" {
                s.swap_layer_areas(gi, from, to)?
            } else {
                s.move_layer(gi, from, to)?
            };
            host.on_tool_call(name, &msg);
            msg
        }
        "annotate_point" => {
            let s = host.session();
            let gi = graph_index(s, args)?;
            let (layer, plot) = match args.get("plot") {
                None | Some(Json::Null) => (opt_index(args, "layer")?.unwrap_or(0), 0),
                Some(_) => plot_ref(args)?,
            };
            let row = args
                .get("row")
                .and_then(Json::as_u64)
                .ok_or("Missing integer 'row'.")? as usize;
            let text = args.get("text").and_then(Json::as_str);
            let i = s.annotate_point(gi, layer, plot, row, text)?;
            let a = &s.project.graphs[gi].shapes[i];
            let msg = format!(
                "Added callout shape:{i} at x = {}, y = {}.",
                a.start.x, a.start.y
            );
            host.on_tool_call(name, &msg);
            msg
        }
        "add_dimension" => {
            let s = host.session();
            let gi = graph_index(s, args)?;
            let layer = opt_index(args, "layer")?.unwrap_or(0);
            let num = |k: &str| {
                args.get(k)
                    .and_then(Json::as_f64)
                    .ok_or(format!("Missing number '{k}'."))
            };
            let (a, b) = ((num("x1")?, num("y1")?), (num("x2")?, num("y2")?));
            let i = s.add_dimension(gi, layer, a, b)?;
            let msg = format!(
                "Added dimension line shape:{i} (Δx = {}, Δy = {}).",
                b.0 - a.0,
                b.1 - a.1
            );
            host.on_tool_call(name, &msg);
            msg
        }
        "stack_panels" => {
            let s = host.session();
            let gi = graph_index(s, args)?;
            let msg = s.stack_panels(gi)?;
            host.on_tool_call(name, &msg);
            msg
        }
        "apply_style" => {
            let s = host.session();
            let all = args.get("all").and_then(Json::as_bool).unwrap_or(false);
            let percent = |k: &str| args.get(k).and_then(Json::as_f64).map(|p| p / 100.0);
            let msg = match args.get("save_as").and_then(Json::as_str) {
                _ if percent("scale_fonts").is_some() || percent("scale_lines").is_some() => {
                    let gi = graph_index(s, args)?;
                    let include_sizes = opt_bool(args, "include_sizes")?.unwrap_or(false);
                    match (percent("scale_fonts"), percent("scale_lines")) {
                        (Some(fonts), Some(lines)) => {
                            s.group("Scale fonts and line widths", |s| {
                                let fonts = s.scale_fonts(gi, fonts)?;
                                let lines =
                                    s.scale_line_widths_with_sizes(gi, lines, include_sizes)?;
                                Ok(format!("{fonts} {lines}"))
                            })?
                        }
                        (Some(f), _) => s.scale_fonts(gi, f)?,
                        (_, Some(f)) => s.scale_line_widths_with_sizes(gi, f, include_sizes)?,
                        _ => unreachable!("checked above"),
                    }
                }
                _ if args.get("delete").is_some_and(|v| !v.is_null()) => {
                    s.delete_project_style(arg_str(args, "delete")?)?
                }
                // Keep the graph's style in the project under this name.
                Some(name) => {
                    let gi = graph_index(s, args)?;
                    s.save_project_style(gi, name)?
                }
                None => {
                    let name = args
                        .get("style")
                        .and_then(Json::as_str)
                        .ok_or("Give 'style' (a name) to apply, or 'save_as' to keep one.")?;
                    let style = s.find_style(name)?;
                    let graphs: Vec<usize> = if all {
                        (0..s.project.graphs.len()).collect()
                    } else {
                        vec![graph_index(s, args)?]
                    };
                    s.apply_style(&style, &graphs)?
                }
            };
            host.on_tool_call(name, &msg);
            msg
        }
        "list_styles" => {
            let styles: Vec<Json> = host
                .session()
                .list_styles()
                .into_iter()
                .map(|(name, src)| json!({ "name": name, "source": src.key() }))
                .collect();
            pretty(&json!({ "styles": styles }))
        }
        "arrange_panels" => {
            let s = host.session();
            let gi = graph_index(s, args)?;
            let count = |k: &str| {
                args.get(k)
                    .and_then(Json::as_u64)
                    .map(|n| n as usize)
                    .ok_or(format!("Missing integer '{k}'."))
            };
            let (rows, cols) = (count("rows")?, count("cols")?);
            let flag =
                |k: &str, default: bool| args.get(k).and_then(Json::as_bool).unwrap_or(default);
            let (lx, ly) = (flag("link_x", rows > 1), flag("link_y", cols > 1));
            let labels = match args.get("labels").and_then(Json::as_str) {
                Some(key) => Some(novaplot_plot::PanelLabels::parse(key).ok_or(format!(
                    "Unknown labels '{key}': use none, a, A, (a) or (A)."
                ))?),
                None => None,
            };
            let msg = s.arrange_panels_labeled(gi, rows, cols, lx, ly, labels)?;
            host.on_tool_call(name, &msg);
            msg
        }
        "add_axis_break" | "add_tick_table_row" => {
            let s = host.session();
            let gi = graph_index(s, args)?;
            let layer = opt_index(args, "layer")?.unwrap_or(0);
            let side = novaplot_session::parse_side(arg_str(args, "axis")?)?;
            let seg = novaplot_plot::Axes::segment(side);
            let msg = if name == "add_axis_break" {
                let num = |k: &str| args.get(k).and_then(Json::as_f64);
                let range = match (num("from"), num("to")) {
                    (Some(a), Some(b)) => Some((a, b)),
                    (None, None) => None,
                    _ => return Err("Give both 'from' and 'to', or neither.".into()),
                };
                let i = s.add_axis_break(gi, layer, side, range)?;
                let b = &s.project.graphs[gi].layers[layer].axes.get(side).breaks[i];
                format!(
                    "Added layer:{layer}/axes/{seg}/break:{i} leaving out {} … {}.",
                    b.from, b.to
                )
            } else {
                let book = match args.get("workbook") {
                    None | Some(Json::Null) => None,
                    Some(_) => Some(s.project.workbooks[book_index(s, args)?].name.clone()),
                };
                let column = args.get("column").and_then(Json::as_str);
                let i = s.add_tick_table_row(gi, layer, side, book.as_deref(), column)?;
                let r = &s.project.graphs[gi].layers[layer]
                    .axes
                    .get(side)
                    .labels
                    .table[i];
                format!(
                    "Added layer:{layer}/axes/{seg}/labels/row:{i} showing {} column {}.",
                    r.book, r.column
                )
            };
            host.on_tool_call(name, &msg);
            msg
        }
        "clone_with_data" => {
            let s = host.session();
            let names: Vec<String> = s.project.workbooks.iter().map(|w| w.name.clone()).collect();
            let sheet = |r: Option<&Json>, key: &str| {
                resolve_index(r, names.iter().map(String::as_str).collect(), key)
            };
            let path = args.get("path").and_then(Json::as_str);
            let cloned = match (args.get("graph"), args.get("workbook")) {
                (Some(g), _) if !g.is_null() => {
                    if path.is_some() {
                        return Err("'path' is for a workbook clone; for a graph give 'to_workbook' or 'mapping'.".into());
                    }
                    let gi = graph_index(s, args)?;
                    let mapping = match args.get("mapping").and_then(Json::as_object) {
                        Some(m) => m
                            .iter()
                            .map(|(from, to)| {
                                Ok((
                                    sheet(Some(&json!(from)), "mapping")?,
                                    sheet(Some(to), "mapping")?,
                                ))
                            })
                            .collect::<Result<Vec<_>, String>>()?,
                        None => {
                            let to = sheet(args.get("to_workbook"), "to_workbook")?;
                            let sources = s.clone_sources(gi)?;
                            if sources.len() > 1 {
                                let list: Vec<&str> =
                                    sources.iter().map(|&b| names[b].as_str()).collect();
                                return Err(format!(
                                    "The graph reads several sheets ({}): give 'mapping' with the new sheet of each.",
                                    list.join(", ")
                                ));
                            }
                            sources.into_iter().map(|b| (b, to)).collect()
                        }
                    };
                    s.clone_graph_with(gi, &mapping)?
                }
                (_, Some(_)) => {
                    let bi = book_index(s, args)?;
                    let target = match path {
                        Some(p) => novaplot_session::CloneTarget::File(p.into()),
                        None => novaplot_session::CloneTarget::Sheet(sheet(
                            args.get("to_workbook"),
                            "to_workbook",
                        )?),
                    };
                    s.clone_workbook_with(bi, target)?
                }
                _ => return Err("Give 'graph' (a graph to clone) or 'workbook' (a sheet to clone with its analyses and graphs).".into()),
            };
            let msg = cloned.message;
            host.on_tool_call(name, &msg);
            msg
        }
        _ => return Ok(None),
    };
    Ok(Some(out))
}

/// A warning (starting with a line break) for the plots at `placed` in graph `gi` whose kind
/// reads a Z column but that have none, so they would draw nothing; empty if all have one.
fn missing_z_warning(s: &Session, gi: usize, placed: &[(usize, usize)]) -> String {
    let g = &s.project.graphs[gi];
    let missing: Vec<String> = placed
        .iter()
        .filter(|&&(l, p)| {
            let p = &g.layers[l].plots[p];
            p.kind.uses_z() && p.z_column.is_empty()
        })
        .map(|&(l, p)| format!("layer:{l}/plot:{p}"))
        .collect();
    if missing.is_empty() {
        return String::new();
    }
    format!(
        "\nWarning: {} has no Z column and draws nothing. Pass the grid's Y column as 'y' (a Z column right of it is found automatically), or the Z-designated column as 'y' (it is plotted over the nearest Y column to its left); or set the plot's z_column with set_properties.",
        missing.join(", ")
    )
}
