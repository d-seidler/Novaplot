//! MCP server (Model Context Protocol): gives AI clients full access to Novaplot.
//!
//! Every action of the command registry, every part of every graph (via its object path) and
//! all workbook data are available as MCP tools. Two ways to run it:
//!
//! - `novaplot --mcp`: headless server over stdio with its own project (agents, batch jobs).
//! - `novaplot --mcp-attach`: stdio bridge to a running Novaplot window ([`crate::mcp_bridge`]).
//!   The user sees every change live, and the AI can take screenshots. Each window listens on
//!   127.0.0.1 only and requires the random token from its file
//!   `~/.novaplot/instances/<pid>.json` (the most recent one is also in `~/.novaplot/mcp.json`).
//!   The bridge works without the app, opens Novaplot on the first tool call and reconnects
//!   after a dropped connection. The app registers the bridge with installed AI clients by
//!   itself ([`crate::mcp_register`]).
//!
//! Protocol: JSON-RPC 2.0, newline-delimited, MCP revision 2025-06-18: tools (including
//! `run_batch` for many steps in one call) and read-only resources (`novaplot://project`,
//! `novaplot://commands`, `novaplot://selection`; no subscriptions).
//!
//! `novaplot --mcp --read-root <dir> --write-root <dir>` confines file access of a headless
//! client to those folders (see [`FileAccess`]).
//!
//! Reports made with "Report a bug / request a feature…" are listed and read with
//! `list_reports` / `read_report`, sent with `send_report` and marked done with
//! `set_report_status`, also headless. The
//! reports folder (`~/.novaplot/reports`, [`reports_folder`]) is Novaplot's own data, not a user
//! folder: these tools work under folder limits too, and so does `open_project` on a project
//! that `read_report` extracted there. Nothing else in it can be written by clients.

mod args;
mod batch;
mod context;
pub(crate) mod fit_calls;
mod schema;
mod server;
#[cfg(test)]
mod tests;
mod tools;

use self::args::*;
use self::batch::*;
use self::context::*;
use self::fit_calls::fit_request_json;
pub use self::schema::tool_list;
use self::schema::*;
pub use self::server::*;
use self::tools::{call_tool, read_report};
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Component, Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};

use novaplot_core::props::{ObjectPath, PropKind, Value, walk};
use novaplot_data::{Column, ColumnRole};
use novaplot_io::{ColumnType, CsvOptions, Encoding};
use novaplot_plot::{
    AnchorPoint, Annotation, AnnotationKind, Coords, NewLayer, PlotKind, PlotRole, ReferenceAxis,
};
use novaplot_session::Cells as ReportCells;
use novaplot_session::analysis::fit::{ParamSpec, UserFunction, UserParam};
use novaplot_session::analysis::library;
use novaplot_session::notice::with_hint;
use novaplot_session::{
    AGGREGATES, Aggregate, JOINS, Join, Keep, ReduceRows, ReshapeOp, ReshapeSpec, aggregate_from_id,
};
use novaplot_session::{
    AnnotationPart, CellInput, DerivativeMethod, FitMode, FitRequest, FitWeighting,
    GlobalFitRequest, GroupBy, GroupIncrement, GroupStyles, IntegrationMethod, InterpolationMethod,
    MODEL_COMMANDS, NewColumn, NormalizeMethod, PlotRequest, PlotSelection, PlotTarget, Project,
    Session, SmoothMethod, StatInput, StatOptions, StatTest, SurfaceFitRequest, SurfaceSource,
    TestSpec, Workbook, XAssign, stats_row,
};
use novaplot_session::{GRID_METHODS, GridMethod, GridXyzSpec, reports};
use novaplot_session::{PeakOp, PeakSpec, SignalOp, SignalSpec};
use novaplot_session::{USER_PREFIX, user_function_id, user_function_id_from_name};
use serde_json::{Value as Json, json};

use crate::commands::{COMMANDS, CommandSpec, Status, shortcuts_text};
use crate::graph_view::{ObjectNames, part_name};

/// Protocol revision implemented.
pub const PROTOCOL_VERSION: &str = "2025-06-18";
const SUPPORTED_VERSIONS: &[&str] = &["2025-06-18", "2025-03-26", "2024-11-05"];

const INSTRUCTIONS: &str = "Novaplot is a scientific plotting application. Workflow: call \
get_overview to see workbooks and graphs. Put data in with create_workbook, plot it with \
create_graph or add_plot. Every part of a graph has a path (e.g. 'layer:0/axes/bottom/labels/font'); \
list them with get_object_tree, read them with get_properties and change them with \
set_properties (several changes = one undo step). get_schema lists every property with type and \
range. run_command runs any menu command by id (see list_commands), including edit.undo. Lengths \
are in points (1/72 inch), positions in percent of the page, colours as #rrggbb[aa], automatic \
values as \"auto\".";

/// Most rows `get_workbook_data` returns in one page.
const MAX_PAGE_ROWS: usize = 10_000;
/// Most values `get_workbook_data` returns in one page (rows × columns).
const MAX_PAGE_CELLS: usize = 100_000;

/// What a host (headless session or GUI) provides to the MCP dispatcher.
pub trait Host {
    /// The application state.
    fn session(&mut self) -> &mut Session;
    /// Runs a command of the registry by id. Hosts with a UI also run view commands.
    fn run_command(&mut self, id: &str) -> Result<String, String> {
        if MODEL_COMMANDS.contains(&id) {
            self.session().execute(id)
        } else {
            Err(format!(
                "'{id}' needs the Novaplot window. Use `novaplot --mcp-attach` with Novaplot running."
            ))
        }
    }
    /// Runs a command with validated, default-filled inputs and no interactive prompt.
    fn run_command_args(&mut self, spec: &CommandSpec, args: &Json) -> Result<String, String> {
        if let Some(style) = novaplot_session::command_args::StyleCommand::from_id(spec.id) {
            return style.execute(self.session(), args);
        }
        self.run_command(spec.id)
    }
    /// Undoes or redoes until `target` steps can be undone, as one action (`undo_to`). Hosts
    /// with a UI also refresh their views.
    fn undo_to(&mut self, target: usize) -> Result<String, String> {
        crate::history_panel::undo_to(self.session(), target)
    }
    /// Jumps to a retained ID if the observer's generation is still current.
    fn undo_to_state(&mut self, id: u64, generation: u64) -> Result<String, String> {
        let position = self.session().history.position_of(id, generation)?;
        self.undo_to(position)
    }
    /// `true` if the host can take screenshots (then `screenshot` is answered asynchronously).
    fn can_screenshot(&self) -> bool {
        false
    }
    /// Called after every successful tool call that may have changed something (for logging).
    fn on_tool_call(&mut self, _tool: &str, _summary: &str) {}
    /// Folder limits for files tools read and write; `None` = no limits.
    fn file_access(&self) -> Option<&FileAccess> {
        None
    }
    /// `true` if the host runs view commands too (it has a window). By default the hosts that
    /// can take screenshots.
    fn runs_view_commands(&self) -> bool {
        self.can_screenshot()
    }
    /// `Ok` if command `spec` can run now, otherwise why not. The default knows the
    /// implementation status, view commands without a window and the model state (undo
    /// history, active graph and workbook, selection, clipboards).
    fn command_state(&mut self, spec: &CommandSpec) -> Result<(), String> {
        if let Status::Planned(p) = spec.status {
            return Err(format!("planned: {p}"));
        }
        if !MODEL_COMMANDS.contains(&spec.id) {
            return if self.runs_view_commands() {
                Ok(())
            } else {
                Err(
                    "needs the Novaplot window (use `novaplot --mcp-attach` with Novaplot running)"
                        .into(),
                )
            };
        }
        let s = self.session();
        crate::availability::availability(spec, s, &crate::availability::Front::headless(s))
    }
    /// The active window or panel as the user sees it, if the host knows it.
    fn active_window(&mut self) -> Option<String> {
        None
    }
    /// Where bug reports and feature requests are kept ([`reports_folder`]).
    fn reports_dir(&self) -> PathBuf {
        reports_folder()
    }
    /// Open native windows (`list_windows` and `get_overview`). Empty without a GUI window.
    fn windows(&mut self) -> Vec<Json> {
        Vec::new()
    }
    /// Resolves an optional `window` argument (1-based id or title/folder) to a 0-based index
    /// in the host's window list. Returns `Ok(None)` when headless and no `window` was given.
    fn resolve_window(&self, arg: Option<&Json>) -> Result<Option<usize>, String> {
        match arg {
            None | Some(Json::Null) => Ok(None),
            Some(_) => Err(
                "Windows need the Novaplot window. Use `novaplot --mcp-attach` with Novaplot running."
                    .into(),
            ),
        }
    }
    /// Shown folder of window `win` (or the focused window when `win` is `None`).
    fn shown_folder(&self, _win: Option<usize>) -> String {
        String::new()
    }
    /// Switches the host to `win` for one tool call; returns opaque state for [`leave_window`].
    fn enter_window(&mut self, _win: Option<usize>) -> Option<(usize, usize, usize)> {
        None
    }
    /// Restores the host window after [`enter_window`], syncing any newly created documents.
    fn leave_window(&mut self, _saved: Option<(usize, usize, usize)>) {}
    /// Shows sheet `book` in front in the current window and, with `cols`, selects those whole
    /// columns (indices) in its grid, so that column commands act on them (`select` and
    /// `run_command` with `columns`). Headless there is no grid and no command reads it.
    fn select_columns(&mut self, _book: usize, _cols: Option<&[usize]>) -> Result<(), String> {
        Ok(())
    }
    /// The window's messages (level, text, hint, target, source), newest first; `None`
    /// without a window (`get_messages`).
    fn messages(&mut self) -> Option<Vec<Json>> {
        None
    }
    /// Runs a window management operation (`window` tool).
    fn run_window_op(&mut self, _op: WindowOp) -> Result<String, String> {
        Err(
            "Windows need the Novaplot window. Use `novaplot --mcp-attach` with Novaplot running."
                .into(),
        )
    }
    /// The part of the canvas of `folder` that window `win` shows (x, y, w, h in canvas
    /// units), the area `arrange_frames` fills by default. `None` headless or before the
    /// window has drawn its canvas.
    fn canvas_area(&self, _win: Option<usize>, _folder: &str) -> Option<[i32; 4]> {
        None
    }
    /// Called after folder `from` was renamed or moved to `to` (`None`: deleted), so windows
    /// showing it (or a folder inside it) follow.
    fn follow_folder(&mut self, _from: &str, _to: Option<&str>) {}
    /// The data folder whose `templates` folder holds the project templates (`templates`
    /// tool; [`crate::start_view::templates_dir`]); `None` when this run has none.
    fn templates_dir(&self) -> Option<PathBuf> {
        Some(crate::recovery::data_dir())
    }
    /// Called after the project was replaced by another one (`open_project`, `templates`
    /// new), so the window shows the new project's documents.
    fn project_replaced(&mut self) {}
}

/// Runs `f` with `win` as the active window of `host` (when `win` is `Some`).
pub(crate) fn in_window<F>(host: &mut dyn Host, win: Option<usize>, f: F) -> Result<String, String>
where
    F: FnOnce(&mut dyn Host) -> Result<String, String>,
{
    let saved = host.enter_window(win);
    let res = f(host);
    host.leave_window(saved);
    res
}

/// Target of `window` tool `open`.
#[derive(Debug, Clone)]
pub enum OpenTarget {
    /// Canvas window of a project folder (`None` = focused window's folder).
    Canvas { folder: Option<String> },
    /// Document window showing one workbook, graph or note (`sheet` = specific sheet of a workbook).
    Document {
        owner: novaplot_session::DocId,
        sheet: Option<novaplot_session::DocId>,
    },
    /// Presentation window showing a graph (index in `Project::graphs`).
    Presentation { graph: usize },
}

/// Operation of the `window` MCP tool.
#[derive(Debug, Clone)]
pub enum WindowOp {
    /// Open a canvas, document or presentation window (with optional initial outer position / inner size).
    Open {
        target: OpenTarget,
        rect: [Option<f32>; 4],
    },
    /// Close a secondary window.
    Close { window: Option<usize> },
    /// Focus a window.
    Focus { window: Option<usize> },
    /// Move and/or resize a window (`[x, y, w, h]`).
    Move {
        window: Option<usize>,
        rect: [Option<f32>; 4],
    },
    /// Close a document window and bring its frame back to the canvas.
    DockBack { window: Option<usize> },
    /// Show `folder` on the window's canvas and/or bring document `doc` (a sheet, graph or
    /// note id) to the front there; with only a document, in its home folder.
    Show {
        window: Option<usize>,
        folder: Option<String>,
        doc: Option<novaplot_session::DocId>,
    },
}

/// Novaplot's reports folder, `~/.novaplot/reports`.
pub fn reports_folder() -> PathBuf {
    reports::reports_dir(&crate::recovery::data_dir())
}

/// Folders a client may read files from and write files to (`--read-root`, `--write-root`).
/// With limits, a kind of access without any root is refused altogether.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FileAccess {
    /// Folders (with links resolved) files may be read from.
    pub read: Vec<PathBuf>,
    /// Folders (with links resolved) files may be written to.
    pub write: Vec<PathBuf>,
}

/// The kind of file access a tool needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    /// The tool reads the file.
    Read,
    /// The tool creates or replaces the file.
    Write,
}

impl FileAccess {
    /// Limits from the given folders, which must exist; links in them are resolved.
    pub fn new(read: Vec<PathBuf>, write: Vec<PathBuf>) -> Result<Self, String> {
        let canon = |flag: &str, dirs: Vec<PathBuf>| {
            dirs.into_iter()
                .map(|d| {
                    let c = std::fs::canonicalize(&d)
                        .map_err(|e| format!("{flag} {}: {e}", d.display()))?;
                    if c.is_dir() {
                        Ok(c)
                    } else {
                        Err(format!("{flag} {}: not a folder", d.display()))
                    }
                })
                .collect::<Result<Vec<_>, String>>()
        };
        Ok(Self {
            read: canon("--read-root", read)?,
            write: canon("--write-root", write)?,
        })
    }

    /// `Ok` if `path` (absolute) lies inside a root for `access`, after following links.
    /// For a file that does not exist yet, links are followed on its nearest existing folder
    /// and the rest must be plain names (no `..`).
    pub fn check(&self, path: &Path, access: Access) -> Result<(), String> {
        let (roots, flag, verb) = match access {
            Access::Read => (&self.read, "--read-root", "read"),
            Access::Write => (&self.write, "--write-root", "write"),
        };
        let shown = path.display();
        if roots.is_empty() {
            return Err(format!(
                "Refused {shown}: this server runs with folder limits and has no {flag}, so it may not {verb} files. Nothing was changed."
            ));
        }
        let list = roots
            .iter()
            .map(|r| r.display().to_string())
            .collect::<Vec<_>>()
            .join(", ");
        let resolved = resolve_path(path)
            .map_err(|why| format!("Refused {shown}: {why}. Files may only be {verb} inside the {flag} folders ({list}). Nothing was changed."))?;
        if roots.iter().any(|r| resolved.starts_with(r)) {
            Ok(())
        } else {
            Err(format!(
                "Refused {shown}: it is outside the {flag} folders ({list}){}. Nothing was changed.",
                if resolved.as_path() == path {
                    String::new()
                } else {
                    format!("; it resolves to {}", resolved.display())
                }
            ))
        }
    }
}

/// `path` with all links followed. For a path that does not exist, the nearest existing
/// ancestor is resolved and the remaining components must be plain names.
fn resolve_path(path: &Path) -> Result<PathBuf, String> {
    let comps: Vec<Component> = path.components().collect();
    for k in (1..=comps.len()).rev() {
        let prefix: PathBuf = comps[..k].iter().collect();
        match std::fs::canonicalize(&prefix) {
            Ok(mut out) => {
                for c in &comps[k..] {
                    match c {
                        Component::Normal(n) => out.push(n),
                        _ => {
                            return Err(format!(
                                "'..' after {}, which does not exist",
                                prefix.display()
                            ));
                        }
                    }
                }
                return Ok(out);
            }
            // It exists but cannot be resolved: a broken link or no permission.
            Err(e) if std::fs::symlink_metadata(&prefix).is_ok() => {
                return Err(format!("{} cannot be resolved ({e})", prefix.display()));
            }
            Err(_) => {}
        }
    }
    Err("no part of the path exists".into())
}

/// Checks `path` against the host's folder limits, if any. Reading inside the reports folder
/// is always allowed: it is Novaplot's own data (see the module documentation).
fn check_access(host: &dyn Host, path: &Path, access: Access) -> Result<(), String> {
    let Some(fa) = host.file_access() else {
        return Ok(());
    };
    if access == Access::Read
        && let (Ok(dir), Ok(p)) = (
            std::fs::canonicalize(host.reports_dir()),
            resolve_path(path),
        )
        && p.starts_with(&dir)
    {
        return Ok(());
    }
    fa.check(path, access)
}

/// Outcome of handling one incoming message.
#[derive(Debug, PartialEq)]
pub enum Reply {
    /// Send this JSON line.
    Send(String),
    /// Nothing to send (notification).
    None,
    /// A screenshot was requested (for optional 0-based window index); answer with
    /// [`screenshot_reply`] when the image is ready.
    Screenshot(Json, Option<usize>),
}

/// Handles one JSON-RPC message.
pub fn handle(host: &mut dyn Host, line: &str) -> Reply {
    handle_client(host, line, 1)
}

/// Dispatches one complete request, including nested tools, under its connection's identity.
pub(crate) fn handle_client(host: &mut dyn Host, line: &str, id: u64) -> Reply {
    let previous = host
        .session()
        .history
        .set_actor(novaplot_session::HistoryActor::Mcp { id });
    let reply = dispatch(host, line);
    host.session().history.set_actor(previous);
    reply
}

fn dispatch(host: &mut dyn Host, line: &str) -> Reply {
    let msg: Json = match serde_json::from_str(line) {
        Ok(m) => m,
        Err(e) => return Reply::Send(error(Json::Null, -32700, &format!("Parse error: {e}"))),
    };
    let id = msg.get("id").cloned();
    let method = msg.get("method").and_then(Json::as_str).unwrap_or("");
    let params = msg.get("params").cloned().unwrap_or(json!({}));
    let Some(id) = id else {
        return Reply::None; // notification (e.g. notifications/initialized)
    };
    let result = match method {
        "initialize" => {
            let requested = params
                .get("protocolVersion")
                .and_then(Json::as_str)
                .unwrap_or(PROTOCOL_VERSION);
            let version = if SUPPORTED_VERSIONS.contains(&requested) {
                requested
            } else {
                PROTOCOL_VERSION
            };
            json!({
                "protocolVersion": version,
                "capabilities": {
                    "tools": { "listChanged": false },
                    "resources": { "subscribe": false, "listChanged": false },
                },
                "serverInfo": { "name": "novaplot", "title": "Novaplot", "version": env!("CARGO_PKG_VERSION") },
                "instructions": INSTRUCTIONS,
            })
        }
        "ping" => json!({}),
        "tools/list" => json!({ "tools": tool_list(host.can_screenshot()) }),
        "tools/call" => {
            let name = params.get("name").and_then(Json::as_str).unwrap_or("");
            let args = params.get("arguments").cloned().unwrap_or(json!({}));
            if name == "screenshot" && host.can_screenshot() {
                return match host.resolve_window(args.get("window")) {
                    Ok(win) => Reply::Screenshot(id, win),
                    Err(e) => Reply::Send(
                        json!({ "jsonrpc": "2.0", "id": id, "result": tool_result(&with_hint(&e), true) })
                            .to_string(),
                    ),
                };
            }
            if name == "export_graph"
                && args.get("return_image").and_then(Json::as_bool) == Some(true)
            {
                // The graph as image content, rendered without a file or a visible window.
                return Reply::Send(
                    json!({ "jsonrpc": "2.0", "id": id, "result": match tools::export_graph_image(host, &args) {
                        Ok((text, png)) => json!({ "content": [
                            { "type": "text", "text": text },
                            { "type": "image", "data": base64(&png), "mimeType": "image/png" },
                        ], "isError": false }),
                        Err(e) => tool_result(&with_hint(&e), true),
                    } })
                    .to_string(),
                );
            }
            if name == "read_report" {
                // Text plus, if asked for, the screenshot as image content.
                return Reply::Send(
                    json!({ "jsonrpc": "2.0", "id": id, "result": match read_report(host, &args) {
                        Ok((text, shot)) => {
                            let mut content = vec![json!({ "type": "text", "text": text })];
                            if let Some(png) = shot {
                                content.push(json!({ "type": "image", "data": base64(&png), "mimeType": "image/png" }));
                            }
                            json!({ "content": content, "isError": false })
                        }
                        Err(e) => tool_result(&with_hint(&e), true),
                    } })
                    .to_string(),
                );
            }
            match call_tool(host, name, &args) {
                Ok(text) => tool_result(&text, false),
                // The same hint the window shows with this error.
                Err(e) => tool_result(&with_hint(&e), true),
            }
        }
        "resources/list" => {
            json!({ "resources": RESOURCES.iter().map(|(uri, name, description)| json!({
            "uri": uri, "name": name, "description": description, "mimeType": "application/json",
        })).collect::<Vec<_>>() })
        }
        "resources/templates/list" => json!({ "resourceTemplates": [] }),
        "resources/read" => {
            let uri = params.get("uri").and_then(Json::as_str).unwrap_or("");
            match read_resource(host, uri) {
                Some(content) => json!({ "contents": [{
                    "uri": uri, "mimeType": "application/json", "text": pretty(&content),
                }] }),
                None => {
                    return Reply::Send(error(
                        id,
                        -32002,
                        &format!("Resource not found: '{uri}'. See resources/list."),
                    ));
                }
            }
        }
        _ => return Reply::Send(error(id, -32601, &format!("Method not found: {method}"))),
    };
    Reply::Send(json!({ "jsonrpc": "2.0", "id": id, "result": result }).to_string())
}

/// The reply to a deferred screenshot request.
pub fn screenshot_reply(id: Json, png: Result<Vec<u8>, String>) -> String {
    let result = match png {
        Ok(bytes) => json!({
            "content": [{ "type": "image", "data": base64(&bytes), "mimeType": "image/png" }],
            "isError": false,
        }),
        Err(e) => tool_result(&e, true),
    };
    json!({ "jsonrpc": "2.0", "id": id, "result": result }).to_string()
}

fn tool_result(text: &str, is_error: bool) -> Json {
    json!({ "content": [{ "type": "text", "text": text }], "isError": is_error })
}

fn error(id: Json, code: i32, message: &str) -> String {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } }).to_string()
}

/// Resources: URI, name and description.
const RESOURCES: &[(&str, &str, &str)] = &[
    (
        "novaplot://project",
        "Project overview",
        "Workbooks, sheets and columns, graphs with layers, plots and annotations, active document, selection and undo state (as get_overview).",
    ),
    (
        "novaplot://commands",
        "Commands",
        "Every command with id, label, shortcut and whether it is enabled now, with the reason if not (as list_commands).",
    ),
    (
        "novaplot://selection",
        "Selection",
        "The selected graph part, the active graph and workbook, and the active window if the host knows it.",
    ),
];

/// The content of resource `uri`, `None` if there is no such resource.
fn read_resource(host: &mut dyn Host, uri: &str) -> Option<Json> {
    Some(match uri {
        "novaplot://project" => overview_with_windows(host),
        "novaplot://commands" => command_list(host, None, false),
        "novaplot://selection" => {
            let window = host.active_window();
            let s = host.session();
            let doc = |i: Option<usize>, name: Option<&str>| match (i, name) {
                (Some(i), Some(n)) => json!({ "index": i, "name": n }),
                _ => Json::Null,
            };
            json!({
                        "selection": s.selection.to_string(),
                "also_selected": s.also_selected.iter().map(ToString::to_string).collect::<Vec<_>>(),
            "selected_rows": s.row_selection.as_ref().map(|r| json!({ "sheet": r.sheet, "count": r.rows.len(), "first": r.rows.iter().take(20).collect::<Vec<_>>() })),
                        "active_graph": doc(s.active_graph, s.active_graph.and_then(|g| s.project.graphs.get(g)).map(|g| g.name.as_str())),
                        "active_workbook": doc(s.active_book, s.active_book.and_then(|b| s.project.workbooks.get(b)).map(|w| w.name.as_str())),
                        "active_window": window,
                    })
        }
        _ => return None,
    })
}

/// The project overview of `get_overview` and `novaplot://project`, including open windows.
pub(crate) fn overview_with_windows(host: &mut dyn Host) -> Json {
    let windows = host.windows();
    let mut out = overview(host.session());
    if let Some(o) = out.as_object_mut() {
        o.insert("windows".into(), Json::Array(windows));
    }
    out
}

/// The project overview of `get_overview` and `novaplot://project` (session data only).
pub(crate) fn overview(s: &Session) -> Json {
    // The frame on the workspace of the document's folder (for a sheet: its workbook's);
    // null while it was not placed yet.
    let frame_json = |f: Option<novaplot_session::Frame>| {
        f.map(|f| {
            json!({
                "x": f.rect[0], "y": f.rect[1], "w": f.rect[2], "h": f.rect[3],
                "state": f.state.name(), "z": f.z,
            })
        })
    };
    let frame = |id: novaplot_session::DocId| frame_json(s.project.frame(id));
    // The other folders the document (for a sheet: its workbook) is shown in as a reference.
    let also = |id: novaplot_session::DocId| {
        s.project
            .frame_info(id)
            .map(|d| {
                d.also
                    .iter()
                    .map(|p| json!({ "folder": p.folder, "frame": frame_json(p.frame) }))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default()
    };
    // Per folder, the documents shown there as references, with their home.
    let mut references = serde_json::Map::new();
    for folder in s.project.folders().into_iter().chain([String::new()]) {
        let refs: Vec<Json> = s
            .project
            .frame_docs(&folder)
            .into_iter()
            .filter(|&id| s.project.is_reference_in(id, &folder))
            .map(|id| {
                json!({
                    "id": id.0, "name": s.project.doc_title(id), "ref": true,
                    "home": s.project.folder_of(id), "frame": frame_json(s.project.frame_in(id, &folder)),
                })
            })
            .collect();
        if !refs.is_empty() {
            references.insert(folder, Json::Array(refs));
        }
    }
    json!({
        "project": s.project.name,
        "workbooks": s.project.workbooks.iter().enumerate().map(|(i, w)| json!({
            "index": i, "id": w.doc.id.0, "folder": w.doc.folder, "frame": frame(w.doc.id), "also": also(w.doc.id), "name": w.name, "book": w.book_name(), "sheet": w.sheet_name(), "rows": w.rows(),
            "columns": w.columns.iter().map(column_json).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
        "graphs": s.project.graphs.iter().enumerate().map(|(i, g)| json!({
            "index": i, "id": g.doc.id.0, "folder": g.doc.folder, "frame": frame(g.doc.id), "also": also(g.doc.id), "name": g.name,
            "layers": g.layers.iter().enumerate().map(|(li, l)| json!({
                "path": format!("layer:{li}"),
                "y_axis": l.y_side.key(),
                "same_area_as": novaplot_plot::Layer::linked(l.link_area, li),
                "x_linked_to": novaplot_plot::Layer::linked(l.link_x, li),
                "y_linked_to": novaplot_plot::Layer::linked(l.link_y, li),
                "plots": l.plots.iter().enumerate().map(|(pi, p)| json!({
                    "path": format!("layer:{li}/plot:{pi}"), "name": p.display_name(&s.project), "kind": p.kind.key(),
                    "workbook": p.source, "x": p.x_column, "y": p.y_column,
                    "x_workbook": p.x_sheet(), "data": p.data_summary(),
                })).collect::<Vec<_>>(),
            })).collect::<Vec<_>>(),
            "annotations": g.shapes.iter().enumerate().map(|(ai, a)| json!({
                "path": format!("shape:{ai}"), "kind": a.kind.key(), "text": a.label.text,
                "where": novaplot_session::describe_annotation(a),
            })).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
        "notes": s.project.notes.iter().enumerate().map(|(i, n)| json!({
            "index": i, "id": n.doc.id.0, "folder": n.doc.folder, "frame": frame(n.doc.id), "also": also(n.doc.id), "name": n.name,
            "text": n.text, "links": novaplot_session::note_links(&n.text),
        })).collect::<Vec<_>>(),
        "folders": s.project.folders(),
        "references": references,
        "active_graph": s.active_graph,
        "active_workbook": s.active_book,
        "selection": s.selection.to_string(),
        "also_selected": s.also_selected.iter().map(ToString::to_string).collect::<Vec<_>>(),
        "selected_rows": s.row_selection.as_ref().map(|r| json!({ "sheet": r.sheet, "count": r.rows.len(), "first": r.rows.iter().take(20).collect::<Vec<_>>() })),
        "undo": s.history.undo_label(),
        "redo": s.history.redo_label(),
    })
}

/// The command list of `list_commands` and `novaplot://commands`: commands whose id or label
/// contains `filter` (ignoring case), only the enabled ones if `enabled_only`.
pub(crate) fn command_list(host: &mut dyn Host, filter: Option<&str>, enabled_only: bool) -> Json {
    let filter = filter.map(str::to_lowercase);
    let mut out = Vec::new();
    for c in COMMANDS {
        if filter.as_ref().is_some_and(|f| {
            !c.id.to_lowercase().contains(f) && !c.label.to_lowercase().contains(f)
        }) {
            continue;
        }
        let state = host.command_state(c);
        if enabled_only && state.is_err() {
            continue;
        }
        let mut entry = json!({
            "id": c.id, "label": c.label, "description": c.description,
            "shortcut": shortcuts_text(c),
            "available": match c.status { Status::Ready => json!(true), Status::Planned(p) => json!(format!("planned: {p}")) },
            "needs_window": !MODEL_COMMANDS.contains(&c.id),
            "enabled": state.is_ok(),
        });
        if !c.arguments.is_empty() {
            entry["args"] = novaplot_session::command_args::schema(c.arguments, host.session());
        }
        if let Err(reason) = state {
            entry["disabled_reason"] = json!(reason);
        }
        out.push(entry);
    }
    json!(out)
}

/// Standard base64 encoding.
pub fn base64(bytes: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(T[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}
