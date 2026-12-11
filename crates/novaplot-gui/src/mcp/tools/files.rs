//! Tools for import and export.

use super::*;

/// Default resolution of `export_graph` with `return_image` (a screen-sized picture).
const IMAGE_DPI: f64 = 96.0;

/// `export_graph` with `return_image: true`: the text reply and the graph as PNG bytes. With a
/// `path` the file is written as without `return_image`; without one (or an empty one) nothing
/// is written.
/// `dpi` (default 96) and `transparent` apply to the returned image; the size options too.
pub(in crate::mcp) fn export_graph_image(
    host: &mut dyn Host,
    args: &Json,
) -> Result<(String, Vec<u8>), String> {
    let mut text = Vec::new();
    // An empty path counts as none (clients that cached the older schema must send one).
    if args
        .get("path")
        .and_then(Json::as_str)
        .is_some_and(|p| !p.trim().is_empty())
    {
        let mut plain = args.clone();
        plain["return_image"] = json!(false);
        text.push(call(host, "export_graph", &plain)?.unwrap_or_default());
    }
    let s = host.session();
    let g = graph_index(s, args)?;
    let dpi = match args.get("dpi") {
        None | Some(Json::Null) => IMAGE_DPI,
        Some(v) => v
            .as_f64()
            .ok_or_else(|| format!("'dpi' must be a number, got {v}."))?,
    };
    let transparent = opt_bool(args, "transparent")?.unwrap_or(false);
    let size = export_size(args)?;
    let (png, (w, h)) = s.graph_png(g, dpi, transparent, size)?;
    let name = s.project.graphs[g].name.clone();
    text.push(format!(
        "{name} as a {w} × {h} PNG at {dpi} dpi ({} kB), as the image below.",
        png.len().div_ceil(1024)
    ));
    host.on_tool_call(
        "export_graph",
        &format!("Rendered {name} for the AI client."),
    );
    Ok((text.join("\n"), png))
}

/// Runs tool `name` if it belongs to this group (`None` otherwise).
pub(super) fn call(host: &mut dyn Host, name: &str, args: &Json) -> Result<Option<String>, String> {
    let out = match name {
        "export_graph" => {
            let path = path_arg(args)?;
            check_access(host, &path, Access::Write)?;
            let s = host.session();
            let g = graph_index(s, args)?;
            let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
            let format = export_format(args, ext)
                .map_err(|_| "The path must end in .pdf, .svg, .eps, .emf or .png.")?;
            let size = export_size(args)?;
            check_overwrite(&path, args, None)?;
            let msg = s.export_graph_sized(g, &path, format, size)?;
            host.on_tool_call(name, &msg);
            msg
        }
        "export_all_graphs" => {
            let dir = path_arg(args)?;
            check_access(host, &dir, Access::Write)?;
            let format = export_format(args, arg_str(args, "format")?)?;
            let size = export_size(args)?;
            let s = host.session();
            let graphs = graph_list(s, args)?;
            let pattern = args.get("pattern").and_then(Json::as_str).unwrap_or("");
            let paths = s.batch_paths(&graphs, &dir, format, pattern)?;
            for (_, p) in &paths {
                check_overwrite(p, args, None)?;
            }
            let msg = s.export_all(&graphs, &dir, format, size, pattern)?;
            host.on_tool_call(name, &msg);
            msg
        }
        "send_to_office" => {
            let path = path_arg(args)?;
            check_access(host, &path, Access::Write)?;
            let kind = match path
                .extension()
                .and_then(|e| e.to_str())
                .map(str::to_ascii_lowercase)
                .as_deref()
            {
                Some("pptx") => novaplot_session::OfficeKind::PowerPoint,
                Some("docx") => novaplot_session::OfficeKind::Word,
                _ => return Err("The path must end in .pptx or .docx.".into()),
            };
            check_overwrite(&path, args, None)?;
            let s = host.session();
            let graphs = graph_list(s, args)?;
            let msg = s.send_to_office(&graphs, kind, &path)?;
            host.on_tool_call(name, &msg);
            msg
        }
        "export_sheet" => {
            let path = path_arg(args)?;
            check_access(host, &path, Access::Write)?;
            let s = host.session();
            let b = book_index(s, args)?;
            let mut format = novaplot_session::DataFormat::from_extension(&path).ok_or(
                "The path must end in .csv, .tsv, .txt, .xlsx, .parquet, .arrow, .feather, .ipc, .json, .jsonl or .ndjson.",
            )?;
            if let Some(layout) = args.get("layout").filter(|l| !l.is_null()) {
                let novaplot_session::DataFormat::Json(l) = &mut format else {
                    return Err("'layout' is only for JSON files.".into());
                };
                *l = match layout.as_str() {
                    Some("records") => novaplot_io::JsonLayout::Records,
                    Some("columns") => novaplot_io::JsonLayout::Columns,
                    Some("lines") => novaplot_io::JsonLayout::Lines,
                    _ => {
                        return Err(format!(
                            "'layout' must be records, columns or lines, got {layout}."
                        ));
                    }
                };
            }
            check_overwrite(&path, args, None)?;
            let msg = s.export_sheet(b, &path, format)?;
            host.on_tool_call(name, &msg);
            msg
        }
        "import_file"
            if args.get("paths").is_none()
                && args.get("filter").is_none()
                && !matches!(args.get("plot"), Some(Json::String(_)))
                && !flag(args, "like_last_time")
                && !flag(args, "remember")
                && args.get("workbook").is_none()
                && args.get("folder").is_none() =>
        {
            let path = path_arg(args)?;
            check_access(host, &path, Access::Read)?;
            let plot = args.get("plot").and_then(Json::as_bool).unwrap_or(false);
            let options = import_options(args)?;
            let mat = novaplot_session::mat_options(args)?;
            let win = host.resolve_window(args.get("window"))?;
            in_window(host, win, |h| {
                let workbook_name = args
                    .get("name")
                    .map(|_| arg_str(args, "name"))
                    .transpose()?;
                let (_, _, msg) = h.session().import_single_file_with(
                    &path,
                    &options,
                    &mat,
                    plot,
                    workbook_name,
                )?;
                h.on_tool_call(name, &msg);
                Ok(msg)
            })?
        }
        "import_file" => {
            // Several files, a named filter, a plot type (QOL-10, QOL-11) or remembered options.
            let paths = match args.get("paths") {
                Some(Json::Array(a)) => a
                    .iter()
                    .map(|p| path_arg(&json!({ "path": p })))
                    .collect::<Result<Vec<_>, _>>()?,
                Some(v) => return Err(format!("'paths' must be an array of paths, got {v}.")),
                None => vec![path_arg(args)?],
            };
            if paths.is_empty() {
                return Err("No files to import.".into());
            }
            let workbook_name = args
                .get("name")
                .map(|_| arg_str(args, "name"))
                .transpose()?;
            for p in &paths {
                check_access(host, p, Access::Read)?;
            }
            let win = host.resolve_window(args.get("window"))?;
            in_window(host, win, |h| {
                let s = h.session();
                let mut settings = match args.get("filter").and_then(Json::as_str) {
                    // Like `file.import_again`: the options remembered for the first file.
                    None if flag(args, "like_last_time") => s
                        .remembered_import_options(&paths[0])
                        .map(novaplot_session::ImportSettings::from_json)
                        .unwrap_or_default(),
                    None => novaplot_session::ImportSettings::default(),
                    Some(f) => {
                        let filters = s.prefs.import_filters();
                        let names: Vec<&str> = filters.iter().map(|(n, _)| *n).collect();
                        filters
                            .iter()
                            .find(|(n, _)| *n == f)
                            .map(|(_, j)| novaplot_session::ImportSettings::from_json(j))
                            .ok_or_else(|| {
                                format!(
                                    "There is no import filter '{f}'; saved filters: {}.",
                                    names.join(", ")
                                )
                            })?
                    }
                };
                let explicit = import_options(args)?;
                if explicit != novaplot_io::CsvOptions::default() {
                    settings.csv = explicit;
                }
                plot_and_layout(&mut settings, args)?;
                let mat = novaplot_session::mat_options(args)?;
                if mat != Default::default() {
                    settings.mat = mat;
                }
                let csv = settings.csv.clone();
                // As a drop onto a workbook frame or folder row (SI-09).
                let target = match (args.get("workbook"), args.get("folder")) {
                    (Some(_), Some(_)) => {
                        return Err("Give either 'workbook' or 'folder', not both.".into());
                    }
                    (Some(_), None) if flag(args, "append") => Some(
                        novaplot_session::ImportTarget::AppendRows(book_index(s, args)?),
                    ),
                    (Some(_), None) => Some(novaplot_session::ImportTarget::NewSheets(book_index(
                        s, args,
                    )?)),
                    (None, Some(f)) => Some(novaplot_session::ImportTarget::Folder(
                        f.as_str()
                            .ok_or_else(|| format!("'folder' must be a folder path, got {f}."))?
                            .to_owned(),
                    )),
                    (None, None) => None,
                };
                let out = match target {
                    Some(t) => {
                        s.import_into_named(&paths, &|_| csv.clone(), &settings, &t, workbook_name)?
                    }
                    None => s.import_files_named(
                        &paths,
                        &|_| csv.clone(),
                        &settings.mat,
                        settings.plot,
                        settings.layout,
                        workbook_name,
                    )?,
                };
                if flag(args, "remember") {
                    // As the Import dialog does after an import: for files of this extension.
                    s.remember_import_options(&paths[0], false, settings.to_json());
                }
                h.on_tool_call(name, &out.message);
                Ok(out.message)
            })?
        }
        "import_filters" => {
            let s = host.session();
            let action = arg_str(args, "action")?;
            let msg = match action {
                "list" => {
                    let list: Vec<Json> = s
                        .prefs
                        .import_filters()
                        .into_iter()
                        .map(|(n, j)| {
                            json!({ "name": n,
                                "options": novaplot_session::ImportSettings::from_json(j).to_json() })
                        })
                        .collect();
                    return Ok(Some(pretty(&Json::Array(list))));
                }
                "save" => {
                    let name = arg_str(args, "name")?.trim().to_owned();
                    if name.is_empty() {
                        return Err("'name' must not be empty.".into());
                    }
                    let options = args.get("options").cloned().unwrap_or_else(|| json!({}));
                    if !options.is_object() {
                        return Err(format!(
                            "'options' must be an object of import options, got {options}."
                        ));
                    }
                    let mut settings = novaplot_session::ImportSettings {
                        csv: import_options(&options)?,
                        ..Default::default()
                    };
                    plot_and_layout(&mut settings, &options)?;
                    let replaced = s.prefs.import_filters().iter().any(|(n, _)| *n == name);
                    s.prefs.set_import_filter(&name, settings.to_json());
                    format!(
                        "{} the import filter '{name}'; use it with import_file filter.",
                        if replaced { "Replaced" } else { "Saved" }
                    )
                }
                "delete" => {
                    let name = arg_str(args, "name")?;
                    if !s.prefs.remove_import_filter(name) {
                        let filters = s.prefs.import_filters();
                        let names: Vec<&str> = filters.iter().map(|(n, _)| *n).collect();
                        return Err(format!(
                            "There is no import filter '{name}'; saved filters: {}.",
                            names.join(", ")
                        ));
                    }
                    format!("Deleted the import filter '{name}'.")
                }
                a => return Err(format!("Unknown action '{a}': use list, save or delete.")),
            };
            host.on_tool_call(name, &msg);
            msg
        }
        "preview_import" => {
            let path = path_arg(args)?;
            check_access(host, &path, Access::Read)?;
            if novaplot_session::is_mat(&path) {
                let mat = novaplot_session::mat_options(args)?;
                return Ok(Some(pretty(&mat_preview_json(&path, &mat)?)));
            }
            let max_rows = match opt_index(args, "max_rows")? {
                None => crate::import_dialog::PREVIEW_ROWS,
                Some(n @ 1..=1000) => n,
                Some(n) => return Err(format!("'max_rows' must be 1 to 1000, got {n}.")),
            };
            let is_ras = path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("ras"))
                || novaplot_io::ras::is_ras_file(&path);
            let is_asc = novaplot_io::smartlab_asc::is_asc_file(&path);
            if is_ras || is_asc {
                let layout = import_options(args)?.ras_layout;
                let file_size = std::fs::metadata(&path).map_or(0, |m| m.len());
                let tables = if is_ras {
                    novaplot_io::ras::read_ras_with(&path, layout)
                } else {
                    novaplot_io::smartlab_asc::read_asc(&path, layout)
                }
                .map_err(|e| e.to_string())?;
                return Ok(Some(pretty(&ras_preview_json(
                    &tables, max_rows, file_size,
                ))));
            }
            if !novaplot_io::is_delimited_text(&path) {
                return Err(format!(
                    "preview_import reads text files (.csv, .tsv, .txt, .dat, .asc), Rigaku .ras files and MAT-files (.mat), not '{}'.",
                    path.display()
                ));
            }
            let options = import_options(args)?;
            let p =
                novaplot_io::preview_csv(&path, &options, max_rows).map_err(|e| e.to_string())?;
            pretty(&preview_json(&p))
        }
        "create_graph" if args.get("y").is_none() && args.get("data").is_none() => {
            let win = host.resolve_window(args.get("window"))?;
            in_window(host, win, |h| {
                let s = h.session();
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
                let gi = s.new_empty_graph_at(frame_origin(args)?);
                if let Some(n) = new_name {
                    s.project.graphs[gi].name = n.to_owned();
                }
                let msg = format!(
                    "Created the empty graph {} (index {gi}): one layer, no plots. Add curves with add_plot.",
                    s.project.graphs[gi].name
                );
                h.on_tool_call(name, &msg);
                Ok(msg)
            })?
        }
        "reload_workbook" => {
            let s = host.session();
            let b = match args.get("workbook") {
                Some(w) if !w.is_null() => book_index(s, args)?,
                _ => s
                    .active_book
                    .ok_or("Give 'workbook': there is no active sheet.")?,
            };
            let msg = match (args.get("watch").and_then(Json::as_bool), args.get("path")) {
                (Some(on), _) => s.set_watch_source(b, on)?,
                (None, Some(Json::String(p))) => {
                    s.replace_source(b, std::path::Path::new(p))?.message
                }
                (None, Some(p)) if !p.is_null() => {
                    return Err(format!("'path' must be a string, got {p}."));
                }
                _ => s.reload(b)?.message,
            };
            host.on_tool_call(name, &msg);
            msg
        }
        _ => return Ok(None),
    };
    Ok(Some(out))
}

/// What `preview_import` returns for a MAT-file: its variables (name, class, size, kind,
/// first values, where each goes with `mat`) and the sheets an import with `mat` makes
/// (key, rows, variables, X column, the X columns that can be chosen).
fn mat_preview_json(
    path: &std::path::Path,
    mat: &novaplot_io::matfile::MatImportOptions,
) -> Result<Json, String> {
    use novaplot_io::matfile::{XChoice, catalog_mat, propose_layout};
    let vars = catalog_mat(path).map_err(|e| e.to_string())?;
    if let Some(names) = &mat.variables
        && let Some(missing) = names.iter().find(|n| {
            let one = novaplot_io::matfile::MatImportOptions {
                variables: Some(vec![(*n).clone()]),
                ..Default::default()
            };
            !vars.iter().any(|v| one.wants(&v.name))
        })
    {
        let known: Vec<&str> = vars.iter().map(|v| v.name.as_str()).collect();
        return Err(format!(
            "The MAT-file has no variable '{missing}'; it has: {}.",
            known.join(", ")
        ));
    }
    let chosen: Vec<_> = vars
        .iter()
        .filter(|v| mat.wants(&v.name))
        .cloned()
        .collect();
    let layout = propose_layout(&chosen);
    let variables: Vec<Json> = vars
        .iter()
        .map(|v| {
            let goes_to = if !mat.wants(&v.name) {
                "not chosen".to_owned()
            } else if let Some(g) = layout.group_of(&v.name) {
                format!("sheet {}", g.key)
            } else if layout.scalars.contains(&v.name) {
                if mat.scalars_as_columns {
                    "column of the first sheet".to_owned()
                } else {
                    "metadata".to_owned()
                }
            } else {
                "not imported".to_owned()
            };
            json!({ "name": v.name, "class": v.class, "size": v.size(),
                "kind": format!("{:?}", v.kind).to_lowercase(),
                "preview": v.preview, "goes_to": goes_to })
        })
        .collect();
    let sheets: Vec<Json> = layout
        .groups
        .iter()
        .map(|g| {
            let x = match mat.x_for(&g.key) {
                XChoice::Variable(v) if !g.variables.contains(v) => &g.x,
                XChoice::Auto => &g.x,
                c => c,
            };
            json!({ "key": g.key, "rows": g.rows, "variables": g.variables,
                "x": x.to_text(), "proposed_x": g.x.to_text(),
                "x_choices": g.choices.iter().map(XChoice::to_text).collect::<Vec<_>>() })
        })
        .collect();
    Ok(json!({
        "format": "MAT-file",
        "variables": variables,
        "sheets": sheets,
        "scalars": layout.scalars,
        "skipped": layout.skipped,
        "hint": "import_file takes 'variables' (names, a struct name selects its fields) and 'x' (auto, none, a variable, fs:<scalar>, dt:<scalar>; or an object from sheet key to such a choice, '*' for the others)."
    }))
}

/// Whether the boolean argument `key` is `true`.
fn flag(args: &Json, key: &str) -> bool {
    args.get(key).and_then(Json::as_bool) == Some(true)
}

/// Sets what is plotted after the import (`plot`: a boolean or a plot type) and where several
/// files go (`layout`) from `args`; absent arguments leave `settings` as they are.
fn plot_and_layout(
    settings: &mut novaplot_session::ImportSettings,
    args: &Json,
) -> Result<(), String> {
    match args.get("plot") {
        Some(Json::Bool(b)) => {
            settings.plot = if *b {
                novaplot_session::PlotAfterImport::Line
            } else {
                novaplot_session::PlotAfterImport::None
            };
        }
        Some(Json::String(p)) => {
            settings.plot = novaplot_session::PlotAfterImport::parse(p).ok_or_else(|| {
                format!("Unknown plot '{p}'; use none, line, scatter or line_symbol.")
            })?;
        }
        _ => {}
    }
    if let Some(l) = args.get("layout").and_then(Json::as_str) {
        settings.layout = novaplot_session::MultiFileLayout::parse(l)
            .ok_or_else(|| format!("Unknown layout '{l}'; use sheets or columns."))?;
    }
    Ok(())
}
