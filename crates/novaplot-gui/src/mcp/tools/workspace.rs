//! Tools for the workspace: folders, the arrangement of document frames on a folder's
//! canvas, and project templates.

use super::*;
use novaplot_core::doc::normalize_folder;
use novaplot_session::FrameArrange;

/// Runs tool `name` if it belongs to this group (`None` otherwise).
pub(super) fn call(host: &mut dyn Host, name: &str, args: &Json) -> Result<Option<String>, String> {
    let out = match name {
        "folders" => {
            let action = arg_str(args, "action")?;
            let folder = match args.get("folder") {
                None | Some(Json::Null) => String::new(),
                Some(Json::String(f)) => normalize_folder(f),
                Some(v) => return Err(format!("'folder' must be a string, got {v}.")),
            };
            let needs_folder = || {
                if folder.is_empty() {
                    Err(format!(
                        "{action} needs 'folder': the path of an existing folder, e.g. \"Sample A/raw\"."
                    ))
                } else {
                    Ok(())
                }
            };
            let s = host.session();
            let (msg, moved) = match action {
                "new" => (s.new_folder(&folder, arg_str(args, "name")?)?, None),
                "rename" => {
                    needs_folder()?;
                    let name = arg_str(args, "name")?;
                    let msg = s.rename_folder(&folder, name)?;
                    let parent = folder.rsplit_once('/').map_or("", |(p, _)| p);
                    let to = novaplot_session::child_folder(parent, name);
                    (msg, Some(Some(to)))
                }
                "move" => {
                    needs_folder()?;
                    let into = match args.get("into") {
                        Some(Json::String(f)) => normalize_folder(f),
                        _ => {
                            return Err("Missing string 'into' (\"\" for the top level).".into());
                        }
                    };
                    let msg = s.move_folder(&folder, &into)?;
                    let leaf = folder.rsplit_once('/').map_or(folder.as_str(), |(_, n)| n);
                    (msg, Some(Some(novaplot_session::child_folder(&into, leaf))))
                }
                "delete" => {
                    needs_folder()?;
                    (s.delete_folder(&folder)?, Some(None))
                }
                "presentation_order" => {
                    let graphs = match args.get("graphs") {
                        Some(Json::Array(items)) => items
                            .iter()
                            .map(|g| graph_index(s, &json!({ "graph": g })))
                            .collect::<Result<Vec<_>, _>>()?,
                        _ => {
                            return Err(
                                "Missing 'graphs': the graphs of the folder in order (names or indices; [] = automatic reading order)."
                                    .into(),
                            );
                        }
                    };
                    (s.set_presentation_order(&folder, &graphs)?, None)
                }
                _ => {
                    return Err(format!(
                        "Unknown action '{action}': use new, rename, move, delete or presentation_order."
                    ));
                }
            };
            if let Some(to) = moved {
                host.follow_folder(&folder, to.as_deref());
            }
            host.on_tool_call(name, &msg);
            pretty(&json!({ "message": msg, "folders": host.session().project.folders() }))
        }
        "arrange_frames" => {
            let action = arg_str(args, "action")?;
            let win = match args.get("window").filter(|v| !v.is_null()) {
                Some(v) => host.resolve_window(Some(v))?,
                None => None,
            };
            let folder = match args.get("folder") {
                None | Some(Json::Null) => host.shown_folder(win),
                Some(Json::String(f)) => normalize_folder(f),
                Some(v) => return Err(format!("'folder' must be a string, got {v}.")),
            };
            let docs = doc_ids(host.session(), args, "docs")?;
            let how = match action {
                "cascade" => Some(FrameArrange::Cascade),
                "tile_horizontal" => Some(FrameArrange::Tile { horizontal: true }),
                "tile_vertical" => Some(FrameArrange::Tile { horizontal: false }),
                "by_type" => Some(FrameArrange::ByType),
                "align_left" => Some(FrameArrange::AlignLeft),
                "align_top" => Some(FrameArrange::AlignTop),
                "distribute_horizontally" => Some(FrameArrange::Distribute { horizontal: true }),
                "distribute_vertically" => Some(FrameArrange::Distribute { horizontal: false }),
                "show_all" | "close" => None,
                _ => {
                    return Err(format!(
                        "Unknown action '{action}': use cascade, tile_horizontal, tile_vertical, by_type, align_left, align_top, distribute_horizontally, distribute_vertically, show_all or close."
                    ));
                }
            };
            let msg = match how {
                Some(how) => {
                    if how.aligns() && docs.len() < 2 {
                        return Err(
                            "align and distribute need 'docs' (two or more frame ids).".into()
                        );
                    }
                    let area = area_arg(args)?.or_else(|| host.canvas_area(win, &folder));
                    host.session()
                        .arrange_frames_with_area(&folder, how, &docs, area)?
                }
                None if action == "show_all" => match host.session().show_all_frames(&folder) {
                    0 => "No frame of this folder was closed.".to_owned(),
                    1 => "Showed 1 closed frame again.".to_owned(),
                    n => format!("Showed {n} closed frames again."),
                },
                None => {
                    if docs.is_empty() {
                        return Err("close needs 'docs': the ids of the frames to close.".into());
                    }
                    match host.session().close_frames(&docs, &folder)? {
                        0 => "These frames were closed already.".to_owned(),
                        1 => "Closed 1 frame; the document stays in the project.".to_owned(),
                        n => format!("Closed {n} frames; the documents stay in the project."),
                    }
                }
            };
            host.on_tool_call(name, &msg);
            msg
        }
        "templates" => {
            let action = arg_str(args, "action")?;
            let data = host
                .templates_dir()
                .ok_or("Templates are not available in this run (no data folder).")?;
            match action {
                "list" => {
                    let list: Vec<Json> = crate::start_view::templates(&data)
                        .iter()
                        .map(|p| {
                            let modified = std::fs::metadata(p)
                                .and_then(|m| m.modified())
                                .ok()
                                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                                .map(|d| d.as_secs());
                            json!({
                                "name": p.file_stem().map(|s| s.to_string_lossy().into_owned()),
                                "path": p.display().to_string(),
                                "modified": modified,
                            })
                        })
                        .collect();
                    pretty(&json!(list))
                }
                "save" => {
                    let template_name = args.get("name").and_then(Json::as_str);
                    let path = crate::start_view::save_template(
                        &host.session().project,
                        template_name,
                        &data,
                    )?;
                    let shown = path
                        .file_stem()
                        .map_or_else(String::new, |s| s.to_string_lossy().into_owned());
                    let msg = format!(
                        "Saved the template {shown} ({}). templates new and New from template offer it.",
                        path.display()
                    );
                    host.on_tool_call(name, &msg);
                    msg
                }
                "new" => {
                    let wanted = arg_str(args, "name")?;
                    let list = crate::start_view::templates(&data);
                    let path = list
                        .iter()
                        .find(|p| p.file_stem().is_some_and(|s| s.to_string_lossy() == wanted))
                        .ok_or_else(|| {
                            format!(
                                "There is no template '{wanted}'. Templates: {}. Save one with templates save.",
                                if list.is_empty() {
                                    "none".to_owned()
                                } else {
                                    list.iter()
                                        .filter_map(|p| p.file_stem())
                                        .map(|s| s.to_string_lossy().into_owned())
                                        .collect::<Vec<_>>()
                                        .join(", ")
                                }
                            )
                        })?
                        .clone();
                    let discard = opt_bool(args, "discard_changes")?.unwrap_or(false);
                    let s = host.session();
                    if s.is_modified() && !discard {
                        return Err(format!(
                            "The current project \"{}\" has unsaved changes. Save it first (save_project), or ask the user and pass discard_changes: true.",
                            s.project.name
                        ));
                    }
                    let msg = s.new_from_template(&path)?;
                    host.project_replaced();
                    host.on_tool_call(name, &msg);
                    msg
                }
                _ => return Err(format!("Unknown action '{action}': use list, save or new.")),
            }
        }
        _ => return Ok(None),
    };
    Ok(Some(out))
}

/// The optional `area` argument ({x, y, w, h} in canvas units).
fn area_arg(args: &Json) -> Result<Option<[i32; 4]>, String> {
    let Some(a) = args.get("area").filter(|v| !v.is_null()) else {
        return Ok(None);
    };
    let mut out = [0; 4];
    for (k, key) in ["x", "y", "w", "h"].into_iter().enumerate() {
        out[k] = a
            .get(key)
            .and_then(Json::as_i64)
            .and_then(|n| i32::try_from(n).ok())
            .ok_or_else(|| format!("'area' needs an integer '{key}'."))?;
    }
    if out[2] <= 0 || out[3] <= 0 {
        return Err("'area' needs a positive width and height.".into());
    }
    Ok(Some(out))
}
