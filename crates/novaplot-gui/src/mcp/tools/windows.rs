//! Tools for native windows: `list_windows`, `window` (open, close, focus, move, dock_back,
//! show) and the window's message log (`get_messages`).

use super::*;
use novaplot_session::{DocId, DocRef};

/// Runs tool `name` if it belongs to this group (`None` otherwise).
pub(super) fn call(host: &mut dyn Host, name: &str, args: &Json) -> Result<Option<String>, String> {
    let out = match name {
        "list_windows" => pretty(&Json::Array(host.windows())),
        "get_messages" => {
            let limit = opt_index(args, "limit")?.unwrap_or(50);
            // Least severity shown: info lists all, warning warnings and errors, error errors.
            let min = match args.get("level").and_then(Json::as_str) {
                None | Some("info") => 0,
                Some("warning") => 1,
                Some("error") => 2,
                Some(l) => return Err(format!("Unknown level '{l}': use info, warning or error.")),
            };
            let rank = |m: &Json| match m["level"].as_str() {
                Some("error") => 2,
                Some("warning") => 1,
                _ => 0,
            };
            match host.messages() {
                Some(list) => {
                    let list: Vec<Json> = list
                        .into_iter()
                        .filter(|m| rank(m) >= min)
                        .take(limit)
                        .collect();
                    pretty(&json!(list))
                }
                None => pretty(&json!({
                    "messages": [],
                    "note": "Without the Novaplot window there is no message log: each tool reply carries its own warnings.",
                })),
            }
        }
        "window" if args.get("action").and_then(Json::as_str) == Some("show") => {
            let window = host.resolve_window(args.get("window"))?;
            let has = |k: &str| args.get(k).is_some_and(|v| !v.is_null());
            let doc = if ["doc", "graph", "workbook", "note"].iter().any(|k| has(k)) {
                let s = host.session();
                let (owner, sheet) = resolve_document(s, args)?;
                Some(sheet.unwrap_or(owner))
            } else {
                None
            };
            let folder = match args.get("folder") {
                None | Some(Json::Null) => None,
                Some(Json::String(f)) => Some(novaplot_core::doc::normalize_folder(f)),
                Some(v) => return Err(format!("'folder' must be a string, got {v}.")),
            };
            if folder.is_none() && doc.is_none() {
                return Err(
                    "show needs 'folder' and/or a document ('doc', 'graph', 'workbook' or 'note')."
                        .into(),
                );
            }
            let msg = show(host, window, folder, doc)?;
            host.on_tool_call(name, &msg);
            msg
        }
        "window" => {
            let op = parse_window_op(host, args)?;
            let msg = host.run_window_op(op)?;
            host.on_tool_call(name, &msg);
            msg
        }
        _ => return Ok(None),
    };
    Ok(Some(out))
}

fn parse_window_op(host: &mut dyn Host, args: &Json) -> Result<WindowOp, String> {
    let action = arg_str(args, "action")?;
    match action {
        "open" => {
            let rect = parse_rect(args)?;
            let kind = match args.get("kind") {
                None | Some(Json::Null) => {
                    if ["doc", "graph", "workbook", "note"]
                        .iter()
                        .any(|k| args.get(*k).is_some_and(|v| !v.is_null()))
                    {
                        "document"
                    } else {
                        "canvas"
                    }
                }
                Some(Json::String(k)) => k.as_str(),
                Some(v) => {
                    return Err(format!(
                        "'kind' must be canvas, document or presentation, got {v}."
                    ));
                }
            };
            let target = match kind {
                "canvas" => {
                    let folder = match args.get("folder") {
                        None | Some(Json::Null) => None,
                        Some(Json::String(f)) => Some(novaplot_core::doc::normalize_folder(f)),
                        Some(v) => return Err(format!("'folder' must be a string, got {v}.")),
                    };
                    OpenTarget::Canvas { folder }
                }
                "document" => {
                    let s = host.session();
                    let (owner, sheet) = resolve_document(s, args)?;
                    OpenTarget::Document { owner, sheet }
                }
                "presentation" => {
                    let s = host.session();
                    let graph = resolve_presentation_graph(s, args)?;
                    OpenTarget::Presentation { graph }
                }
                other => {
                    return Err(format!(
                        "Unknown window kind '{other}': use canvas, document or presentation."
                    ));
                }
            };
            Ok(WindowOp::Open { target, rect })
        }
        "close" => {
            let window = host.resolve_window(args.get("window"))?;
            Ok(WindowOp::Close { window })
        }
        "focus" => {
            let window = host.resolve_window(args.get("window"))?;
            Ok(WindowOp::Focus { window })
        }
        "move" => {
            let window = host.resolve_window(args.get("window"))?;
            let rect = parse_rect(args)?;
            if rect.iter().all(Option::is_none) {
                return Err("Give at least one of x, y, w, h to move or resize the window.".into());
            }
            Ok(WindowOp::Move { window, rect })
        }
        "dock_back" => {
            let window = host.resolve_window(args.get("window"))?;
            Ok(WindowOp::DockBack { window })
        }
        other => Err(format!(
            "Unknown action '{other}': use open, close, focus, move, dock_back or show."
        )),
    }
}

fn opt_num(args: &Json, key: &str) -> Result<Option<f32>, String> {
    match args.get(key) {
        None | Some(Json::Null) => Ok(None),
        Some(v) => v
            .as_f64()
            .filter(|x| x.is_finite())
            .map(|x| Some(x as f32))
            .ok_or_else(|| format!("'{key}' must be a finite number, got {v}.")),
    }
}

fn parse_rect(args: &Json) -> Result<[Option<f32>; 4], String> {
    let x = opt_num(args, "x")?;
    let y = opt_num(args, "y")?;
    let w = opt_num(args, "w")?;
    let h = opt_num(args, "h")?;
    if w.is_some_and(|w| w < 100.0) {
        return Err("'w' must be at least 100.".into());
    }
    if h.is_some_and(|h| h < 100.0) {
        return Err("'h' must be at least 100.".into());
    }
    Ok([x, y, w, h])
}

fn resolve_document(s: &Session, args: &Json) -> Result<(DocId, Option<DocId>), String> {
    let has = |k: &str| args.get(k).is_some_and(|v| !v.is_null());
    let count = ["doc", "graph", "workbook", "note"]
        .into_iter()
        .filter(|k| has(k))
        .count();
    if count == 0 {
        return Err("Give 'doc', 'graph', 'workbook' or 'note' to open a document window.".into());
    }
    if count > 1 {
        return Err("Give only one of 'doc', 'graph', 'workbook' or 'note'.".into());
    }
    if has("doc") {
        let raw = args
            .get("doc")
            .and_then(Json::as_u64)
            .ok_or("'doc' must be an integer document id from get_overview.")?;
        let id = DocId(raw);
        let owner = s
            .project
            .frame_owner(id)
            .ok_or_else(|| format!("There is no document with id {raw}."))?;
        let sheet = matches!(s.project.find(id), Some(DocRef::Sheet(_))).then_some(id);
        return Ok((owner, sheet));
    }
    if has("graph") {
        let gi = graph_index(s, args)?;
        return Ok((s.project.graphs[gi].doc.id, None));
    }
    if has("workbook") {
        let bi = book_index(s, args)?;
        let id = s.project.workbooks[bi].doc.id;
        let owner = s
            .project
            .frame_owner(id)
            .ok_or("Workbook has no frame owner.")?;
        return Ok((owner, Some(id)));
    }
    let ni = match args.get("note") {
        Some(Json::String(n)) => s
            .project
            .notes
            .iter()
            .position(|x| x.name == *n)
            .ok_or_else(|| format!("There is no note named {n}. See get_overview."))?,
        Some(v) => v
            .as_u64()
            .map(|i| i as usize)
            .filter(|&i| i < s.project.notes.len())
            .ok_or_else(|| {
                format!(
                    "'note' must be a note index below {} or a note name, got {v}.",
                    s.project.notes.len()
                )
            })?,
        None => unreachable!(),
    };
    Ok((s.project.notes[ni].doc.id, None))
}

fn resolve_presentation_graph(s: &Session, args: &Json) -> Result<usize, String> {
    if args.get("workbook").is_some_and(|v| !v.is_null())
        || args.get("note").is_some_and(|v| !v.is_null())
    {
        return Err("Presentation windows only show graphs.".into());
    }
    if args.get("graph").is_some_and(|v| !v.is_null()) {
        return graph_index(s, args);
    }
    if let Some(v) = args.get("doc").filter(|v| !v.is_null()) {
        let raw = v
            .as_u64()
            .ok_or("'doc' must be an integer document id from get_overview.")?;
        return s
            .project
            .graph_pos(DocId(raw))
            .ok_or_else(|| format!("Document {raw} is not a graph."));
    }
    s.active_graph
        .filter(|&g| g < s.project.graphs.len())
        .or_else(|| (!s.project.graphs.is_empty()).then_some(0))
        .ok_or_else(|| "The project has no graph to present.".into())
}
