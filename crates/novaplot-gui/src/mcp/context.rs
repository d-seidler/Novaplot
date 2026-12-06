//! The GUI state commands read, set by an AI client: the selected graph parts, the active
//! workbook and the columns selected in its grid, the linked row selection, and the shown
//! folder and front document of a window. Used by `select` and by the `context` argument of
//! `run_command` and `list_commands`. Selection stays in effect afterwards. Showing a
//! closed frame also changes the project and belongs to the calling tool's undo step.

use super::*;
use novaplot_session::{DocId, DocRef};

/// Keys of a context object, in the order they are applied.
pub(super) const CONTEXT_KEYS: &[&str] = &[
    "graph", "path", "paths", "workbook", "columns", "rows", "doc", "folder",
];

/// `Err` naming the first key of context `ctx` that is not one of [`CONTEXT_KEYS`].
pub(super) fn check_context(ctx: &Json) -> Result<(), String> {
    let obj = ctx
        .as_object()
        .ok_or_else(|| format!("'context' must be an object, got {ctx}."))?;
    match obj.keys().find(|k| !CONTEXT_KEYS.contains(&k.as_str())) {
        Some(k) => Err(format!(
            "Unknown context key '{k}': use {}.",
            CONTEXT_KEYS.join(", ")
        )),
        None => Ok(()),
    }
}

/// Applies context `ctx` (keys as in [`CONTEXT_KEYS`]) in window `win` of `host`, in that
/// order: the graph parts (`graph` with `path` or `paths`, as `select`), the active workbook
/// and its selected `columns` (short names), the selected `rows` of that workbook (1-based,
/// as `select_rows`), then the document `doc` (id) to bring to the front and the `folder` to
/// show (as `window show`). Returns one sentence per part that was set.
pub(super) fn apply_context(
    host: &mut dyn Host,
    win: Option<usize>,
    ctx: &Json,
) -> Result<Vec<String>, String> {
    if host.runs_view_commands() {
        return Session::group_on(
            host,
            |h| h.session(),
            "Show frame",
            |h| set_context(h, win, ctx),
        );
    }
    set_context(host, win, ctx)
}

fn set_context(host: &mut dyn Host, win: Option<usize>, ctx: &Json) -> Result<Vec<String>, String> {
    let has = |k: &str| ctx.get(k).is_some_and(|v| !v.is_null());
    let mut done = Vec::new();
    if has("graph") {
        done.push(select_parts(host, ctx)?);
    } else if has("path") || has("paths") {
        return Err("'path' and 'paths' need 'graph'.".into());
    }
    let book = if has("workbook") {
        let s = host.session();
        let b = book_index(s, ctx)?;
        let cols = if has("columns") {
            Some(column_list(s.workbook(b)?, ctx, "columns")?)
        } else {
            None
        };
        s.activate_book(b)?;
        if !has("graph") {
            // The worksheet is in front: commands act on it, not on a graph.
            s.active_graph = None;
            s.selection = ObjectPath::root();
            s.also_selected.clear();
        }
        let name = s.workbook(b)?.name.clone();
        let names = cols.as_ref().map(|c| {
            let wb = &s.project.workbooks[b];
            c.iter()
                .map(|&i| wb.columns[i].meta.short_name.clone())
                .collect::<Vec<_>>()
                .join(", ")
        });
        host.select_columns(b, cols.as_deref())?;
        done.push(match names {
            Some(n) if n.is_empty() => format!("Workbook {name} is active; no column selected."),
            Some(n) if host.runs_view_commands() => {
                format!("Workbook {name} is active with columns {n} selected.")
            }
            Some(n) => format!(
                "Workbook {name} is active (columns {n}: without the window no command reads a column selection)."
            ),
            None => format!("Workbook {name} is active."),
        });
        Some(b)
    } else if has("columns") {
        return Err("'columns' needs 'workbook'.".into());
    } else {
        None
    };
    if has("rows") {
        let b = book.ok_or("'rows' needs 'workbook'.")?;
        let rows = ctx["rows"]
            .as_array()
            .ok_or("'rows' must be a list of 1-based row numbers.")?
            .iter()
            .map(|r| {
                r.as_u64()
                    .filter(|r| *r >= 1)
                    .map(|r| r as usize - 1)
                    .ok_or_else(|| format!("{r} is not a 1-based row number."))
            })
            .collect::<Result<Vec<_>, _>>()?;
        let s = host.session();
        s.select_rows(b, rows)?;
        done.push(match &s.row_selection {
            Some(sel) => format!("Selected {} row(s) of {}.", sel.rows.len(), sel.sheet),
            None => "Cleared the row selection.".to_owned(),
        });
    }
    if has("doc") || has("folder") {
        let doc = match ctx.get("doc").filter(|v| !v.is_null()) {
            None => None,
            Some(v) => Some(doc_id(host.session(), v)?),
        };
        let folder = match ctx.get("folder").filter(|v| !v.is_null()) {
            None => None,
            Some(Json::String(f)) => Some(novaplot_core::doc::normalize_folder(f)),
            Some(v) => return Err(format!("'folder' must be a string, got {v}.")),
        };
        done.push(show(host, win, folder, doc)?);
    }
    Ok(done)
}

/// Document id `v` (an integer from `get_overview`), checked to exist.
pub(super) fn doc_id(s: &Session, v: &Json) -> Result<DocId, String> {
    let raw = v
        .as_u64()
        .ok_or("'doc' must be an integer document id from get_overview.")?;
    s.project
        .find(DocId(raw))
        .map(|_| DocId(raw))
        .ok_or_else(|| format!("There is no document with id {raw}."))
}

/// Shows `folder` and/or brings `doc` to the front in window `win` (`window show`). Without
/// a window a document becomes the active graph or workbook; a folder needs the window.
pub(super) fn show(
    host: &mut dyn Host,
    win: Option<usize>,
    folder: Option<String>,
    doc: Option<DocId>,
) -> Result<String, String> {
    if host.runs_view_commands() {
        return host.run_window_op(WindowOp::Show {
            window: win,
            folder,
            doc,
        });
    }
    if folder.is_some() {
        return Err(
            "Showing a folder needs the Novaplot window. Use `novaplot --mcp-attach` with Novaplot running."
                .into(),
        );
    }
    let s = host.session();
    let Some(id) = doc else {
        return Err("Give 'doc' or 'folder'.".into());
    };
    match s.project.find(id) {
        Some(DocRef::Graph(g)) => {
            s.activate_graph(g);
            Ok(format!("Graph {} is active.", s.project.graphs[g].name))
        }
        Some(DocRef::Sheet(b)) => {
            s.activate_book(b)?;
            s.active_graph = None;
            s.selection = ObjectPath::root();
            s.also_selected.clear();
            Ok(format!("Workbook {} is active.", s.project.workbooks[b].name))
        }
        Some(DocRef::Note(_)) => Err(
            "Bringing a note to the front needs the Novaplot window; notes have no commands without it."
                .into(),
        ),
        None => Err(format!("There is no document with id {}.", id.0)),
    }
}

/// Selects the graph parts named by `args` (`graph` with `path`, or several with `paths`;
/// the first is the primary one) and makes the graph active.
pub(super) fn select_parts(host: &mut dyn Host, args: &Json) -> Result<String, String> {
    let s = host.session();
    let gi = graph_index(s, args)?;
    Ok(match args.get("paths") {
        // Several parts: the first is the primary one; set_properties on it, edit.delete
        // and edit.paste_format then act on all.
        Some(Json::Array(list)) if !list.is_empty() => {
            let paths: Vec<ObjectPath> = list
                .iter()
                .map(|p| {
                    p.as_str()
                        .map(ObjectPath::parse)
                        .ok_or("'paths' must be strings.")
                })
                .collect::<Result<_, _>>()?;
            s.select_all(gi, paths)?;
            format!(
                "Selected {} parts; primary: {}.",
                s.selected_count(),
                ObjectNames::new(s.graph(gi)?, &s.project).breadcrumb(&s.selection)
            )
        }
        Some(Json::Null) | None => {
            let path = ObjectPath::parse(args.get("path").and_then(Json::as_str).unwrap_or(""));
            s.select(gi, path.clone())?;
            format!(
                "Selected {}.",
                ObjectNames::new(s.graph(gi)?, &s.project).breadcrumb(&path)
            )
        }
        Some(v) => return Err(format!("'paths' must be a list of object paths, got {v}.")),
    })
}
