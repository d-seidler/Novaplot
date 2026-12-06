//! `novaplot --mcp-attach`: the stdio bridge between an AI client and a running Novaplot window.
//!
//! AI clients start their MCP servers when they start, so the bridge runs without the app: it
//! answers `initialize`, `tools/list` and `ping` itself from the compiled-in tool definitions.
//! Once it is attached to a window, `tools/list` returns that window's own tool list, so the
//! tools match the running Novaplot even when the bridge is older (AI clients keep a bridge
//! running for days while the app is updated). When the list changes (another window, an
//! updated app), the bridge sends `notifications/tools/list_changed` and the client reloads it.
//! On the first tool call it connects to a running Novaplot; if there is none, it opens Novaplot
//! and waits for it (up to [`OPEN_TIMEOUT`]). A dropped connection fails only the call in
//! flight; the next call reconnects, re-reading port and token.
//!
//! Every Novaplot window writes its own connection file `~/.novaplot/instances/<pid>.json`
//! (see [`crate::mcp::GuiServer`]). The bridge connects to the most recently focused (else
//! most recently started) instance, deletes files it cannot connect to, and offers the tools
//! `list_instances` and `select_instance`, which only exist here.
//!
//! Stdout carries only protocol messages; logs go to stderr.

use std::io::{BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use novaplot_session::{Project, Session};
use serde_json::{Value as Json, json};

use crate::mcp::{self, Host, Reply};

/// How long a tool call waits for Novaplot to appear after opening it.
pub const OPEN_TIMEOUT: Duration = Duration::from_secs(30);
/// How long the bridge waits for the answer to one forwarded request.
const CALL_TIMEOUT: Duration = Duration::from_secs(600);
/// How long the connection check after connecting may take.
const PROBE_TIMEOUT: Duration = Duration::from_secs(10);

/// Milliseconds since the Unix epoch.
pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// The folder with one connection file per running window, under Novaplot's data folder.
pub fn instances_dir(data: &Path) -> PathBuf {
    data.join("instances")
}

/// A running Novaplot window, as described by its connection file.
#[derive(Debug, Clone, PartialEq)]
pub struct Instance {
    /// Process id.
    pub pid: u32,
    /// Port on 127.0.0.1.
    pub port: u16,
    /// Token for the `AUTH` line.
    pub token: String,
    /// Start time (ms since the Unix epoch).
    pub started: u64,
    /// Last time the window got the focus (ms since the Unix epoch, 0 = never).
    pub focused: u64,
    /// Name of the open project.
    pub project: String,
    /// The connection file.
    pub file: PathBuf,
}

impl Instance {
    fn from_json(v: &Json, file: PathBuf) -> Option<Self> {
        Some(Self {
            pid: u32::try_from(v.get("pid")?.as_u64()?).ok()?,
            port: u16::try_from(v.get("port")?.as_u64()?).ok()?,
            token: v.get("token")?.as_str()?.to_owned(),
            started: v.get("started").and_then(Json::as_u64).unwrap_or(0),
            focused: v.get("focused").and_then(Json::as_u64).unwrap_or(0),
            project: v
                .get("project")
                .and_then(Json::as_str)
                .unwrap_or_default()
                .to_owned(),
            file,
        })
    }

    fn summary(&self) -> Json {
        json!({ "pid": self.pid, "project": self.project, "started": self.started, "focused": self.focused })
    }
}

/// The instances with a connection file in `data`, best first: most recently focused, then
/// most recently started. Unreadable files are skipped.
pub fn read_instances(data: &Path) -> Vec<Instance> {
    let mut list: Vec<Instance> = std::fs::read_dir(instances_dir(data))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .filter_map(|p| {
            let v: Json = serde_json::from_str(&std::fs::read_to_string(&p).ok()?).ok()?;
            Instance::from_json(&v, p)
        })
        .collect();
    list.sort_by_key(|i| std::cmp::Reverse((i.focused, i.started)));
    list
}

/// Writes `text` to `path` readable by the user only (0600 on Unix), atomically.
pub fn write_private(path: &Path, text: &str) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension(format!("tmp-{}", std::process::id()));
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut f = opts.open(&tmp)?;
    f.write_all(text.as_bytes())?;
    drop(f);
    std::fs::rename(&tmp, path)
}

/// Answers `initialize`, `ping` and `tools/list` from the compiled-in definitions.
struct Local(Session);

impl Host for Local {
    fn session(&mut self) -> &mut Session {
        &mut self.0
    }
    fn can_screenshot(&self) -> bool {
        true // the window answers it
    }
}

struct Conn {
    pid: u32,
    writer: TcpStream,
    reader: BufReader<TcpStream>,
}

/// Why connecting to an instance failed.
enum ConnectError {
    /// Nothing listens there, or it is not that instance: its file is stale.
    Dead(String),
    /// It is there but did not answer in time (e.g. busy): keep its file.
    Busy(String),
}

/// The bridge state: the connection (if any), the chosen instance and how to open Novaplot.
pub struct Bridge {
    data: PathBuf,
    open_app: Box<dyn FnMut() -> Result<(), String>>,
    /// How long to wait for Novaplot after opening it.
    pub timeout: Duration,
    conn: Option<Conn>,
    selected: Option<u32>,
    init: Option<String>,
    local: Local,
    /// The tool list of the attached window (without the bridge's own tools), once read.
    window_tools: Option<Vec<Json>>,
    /// The tool list last sent to the client (serialised), to notice changes.
    sent_tools: Option<String>,
    /// Notifications to send to the client after the current reply.
    notes: Vec<String>,
}

impl Bridge {
    /// A bridge for the instances in `data` (Novaplot's data folder). `open_app` starts Novaplot.
    pub fn new(data: PathBuf, open_app: Box<dyn FnMut() -> Result<(), String>>) -> Self {
        Self {
            data,
            open_app,
            timeout: OPEN_TIMEOUT,
            conn: None,
            selected: None,
            init: None,
            local: Local(Session::new(Project::default())),
            window_tools: None,
            sent_tools: None,
            notes: Vec::new(),
        }
    }

    /// Notifications for the client queued by the last [`Bridge::handle_line`] (send them after
    /// its reply).
    pub fn take_notifications(&mut self) -> Vec<String> {
        std::mem::take(&mut self.notes)
    }

    /// The tools to offer: the attached window's list (else the compiled-in one) plus the
    /// bridge's own tools.
    fn tool_list(&mut self) -> Vec<Json> {
        let mut tools = match &self.window_tools {
            Some(t) => t.clone(),
            None => {
                let line = json!({ "jsonrpc": "2.0", "id": 0, "method": "tools/list" }).to_string();
                self.local(&line)
                    .and_then(|r| serde_json::from_str::<Json>(&r).ok())
                    .and_then(|r| r["result"]["tools"].as_array().cloned())
                    .unwrap_or_default()
            }
        };
        tools.extend(bridge_tools());
        tools
    }

    /// Reads the tool list of the window just connected to; queues `tools/list_changed` when
    /// it differs from the list the client has.
    fn refresh_tools(&mut self) {
        let req =
            json!({ "jsonrpc": "2.0", "id": "novaplot-bridge-tools", "method": "tools/list" })
                .to_string();
        let Some(c) = &mut self.conn else { return };
        let tools = exchange_on(c, &req)
            .ok()
            .and_then(|r| serde_json::from_str::<Json>(&r).ok())
            .and_then(|r| r["result"]["tools"].as_array().cloned());
        let Some(tools) = tools else { return };
        self.window_tools = Some(tools);
        // No list sent yet by this bridge: the client may hold one from an earlier bridge
        // process (clients restart servers without asking again), so announce it too. A
        // `tools/list` handled right after this drops the notification.
        let now = Json::Array(self.tool_list()).to_string();
        if self.sent_tools.as_ref() != Some(&now) {
            eprintln!("novaplot bridge: the window's tools differ, telling the client");
            self.notes.push(
                json!({ "jsonrpc": "2.0", "method": "notifications/tools/list_changed" })
                    .to_string(),
            );
            // Until the client asks again, it has the old list; ask only once.
            self.sent_tools = Some(now);
        }
    }

    /// Handles one line from the client; returns the line to send back, if any.
    pub fn handle_line(&mut self, line: &str) -> Option<String> {
        let Ok(msg) = serde_json::from_str::<Json>(line) else {
            return self.local(line);
        };
        let method = msg.get("method").and_then(Json::as_str).unwrap_or("");
        let Some(id) = msg.get("id").cloned() else {
            // Notification: pass it on if connected, else there is no one to tell.
            if let Some(c) = &mut self.conn
                && writeln!(c.writer, "{line}")
                    .and_then(|()| c.writer.flush())
                    .is_err()
            {
                self.conn = None;
            }
            return None;
        };
        match method {
            "initialize" => {
                self.init = Some(line.to_owned());
                let mut reply: Json = serde_json::from_str(&self.local(line)?).ok()?;
                // The list follows the attached window and may change (see the module doc).
                reply["result"]["capabilities"]["tools"]["listChanged"] = json!(true);
                Some(reply.to_string())
            }
            "ping" => self.local(line),
            "tools/list" => {
                // Attach to a running window (never opening one) so the list is its list.
                if self.conn.is_none() {
                    let _ = self.connect(false);
                }
                self.notes.clear(); // the client gets the current list now
                let tools = self.tool_list();
                self.sent_tools = Some(Json::Array(tools.clone()).to_string());
                Some(
                    json!({ "jsonrpc": "2.0", "id": id, "result": { "tools": tools } }).to_string(),
                )
            }
            "tools/call" => {
                let params = msg.get("params").cloned().unwrap_or(json!({}));
                let name = params.get("name").and_then(Json::as_str).unwrap_or("");
                let args = params.get("arguments").cloned().unwrap_or(json!({}));
                let result = match name {
                    "list_instances" => Ok(self.list_instances()),
                    "select_instance" => self.select_instance(&args),
                    _ => return Some(self.forward_tool(id, line)),
                };
                Some(tool_reply(id, result))
            }
            _ => Some(self.forward_other(id, method, line)),
        }
    }

    fn local(&mut self, line: &str) -> Option<String> {
        match mcp::handle(&mut self.local, line) {
            Reply::Send(s) => Some(s),
            _ => None,
        }
    }

    fn forward_tool(&mut self, id: Json, line: &str) -> String {
        if self.conn.is_none()
            && let Err(e) = self.connect(true)
        {
            return tool_reply(id, Err(e));
        }
        match self.exchange(line) {
            Ok(reply) => reply,
            Err(e) => tool_reply(
                id,
                Err(format!(
                    "The connection to Novaplot was lost ({e}). The call may not have run. \
                     The next call reconnects (and opens Novaplot if needed)."
                )),
            ),
        }
    }

    /// Requests other than tool calls never open Novaplot.
    fn forward_other(&mut self, id: Json, method: &str, line: &str) -> String {
        if self.conn.is_none() && self.connect(false).is_err() {
            let empty = match method {
                "resources/list" => json!({ "resources": [] }),
                "resources/templates/list" => json!({ "resourceTemplates": [] }),
                "prompts/list" => json!({ "prompts": [] }),
                _ => {
                    return json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32002,
                        "message": "Novaplot is not running. A tool call opens it." } })
                    .to_string();
                }
            };
            return json!({ "jsonrpc": "2.0", "id": id, "result": empty }).to_string();
        }
        self.exchange(line).unwrap_or_else(|e| {
            json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32003,
                "message": format!("The connection to Novaplot was lost ({e}).") } })
            .to_string()
        })
    }

    /// Sends one request and reads its answer; drops the connection on failure.
    fn exchange(&mut self, line: &str) -> Result<String, String> {
        let Some(c) = &mut self.conn else {
            return Err("not connected".into());
        };
        let result = exchange_on(c, line);
        if result.is_err() {
            eprintln!("novaplot bridge: connection to pid {} lost", c.pid);
            self.conn = None;
        }
        result
    }

    /// Connects to the selected or best instance. `open`: start Novaplot if none runs.
    fn connect(&mut self, open: bool) -> Result<(), String> {
        if self.try_instances()? {
            return Ok(());
        }
        if !open {
            return Err("Novaplot is not running.".into());
        }
        eprintln!("novaplot bridge: no running Novaplot, opening it");
        (self.open_app)()
            .map_err(|e| format!("Novaplot is not running and could not be opened: {e}"))?;
        let deadline = Instant::now() + self.timeout;
        let step = (self.timeout / 10).min(Duration::from_millis(200));
        while Instant::now() < deadline {
            std::thread::sleep(step);
            if let Ok(true) = self.try_instances() {
                return Ok(());
            }
        }
        Err(format!(
            "Novaplot is not running. It was opened, but did not become ready within {} s. \
             Try again once its window is open.",
            self.timeout.as_secs_f64().round()
        ))
    }

    /// Tries the selected instance, then the others, best first; deletes stale files.
    /// `Err` if an instance exists but is busy.
    fn try_instances(&mut self) -> Result<bool, String> {
        let mut list = read_instances(&self.data);
        if let Some(pid) = self.selected {
            match list.iter().position(|i| i.pid == pid) {
                Some(k) => {
                    let inst = list.remove(k);
                    list.insert(0, inst);
                }
                None => {
                    eprintln!("novaplot bridge: selected pid {pid} is gone");
                    self.selected = None;
                }
            }
        }
        let mut busy = None;
        for inst in &list {
            match open_conn(inst.pid, inst.port, &inst.token, self.init.as_deref()) {
                Ok(c) => {
                    eprintln!("novaplot bridge: connected to pid {}", inst.pid);
                    self.conn = Some(c);
                    self.refresh_tools();
                    return Ok(true);
                }
                Err(ConnectError::Dead(e)) => {
                    eprintln!(
                        "novaplot bridge: removing stale {} ({e})",
                        inst.file.display()
                    );
                    let _ = std::fs::remove_file(&inst.file);
                    if self.selected == Some(inst.pid) {
                        self.selected = None;
                    }
                }
                Err(ConnectError::Busy(e)) => busy = Some(e),
            }
        }
        // An older Novaplot writes only `mcp.json`.
        if list.is_empty() {
            let legacy = std::fs::read_to_string(self.data.join("mcp.json"))
                .ok()
                .and_then(|s| serde_json::from_str::<Json>(&s).ok());
            if let Some(v) = legacy {
                let port = v["port"].as_u64().and_then(|p| u16::try_from(p).ok());
                let pid = v["pid"].as_u64().unwrap_or(0) as u32;
                if let (Some(port), Some(token)) = (port, v["token"].as_str()) {
                    match open_conn(pid, port, token, self.init.as_deref()) {
                        Ok(c) => {
                            self.conn = Some(c);
                            self.refresh_tools();
                            return Ok(true);
                        }
                        Err(ConnectError::Busy(e)) => busy = Some(e),
                        Err(ConnectError::Dead(_)) => {}
                    }
                }
            }
        }
        match busy {
            Some(e) => Err(format!("Novaplot is running but does not answer ({e}).")),
            None => Ok(false),
        }
    }

    fn list_instances(&mut self) -> String {
        let connected = self.conn.as_ref().map(|c| c.pid);
        let list: Vec<Json> = read_instances(&self.data)
            .iter()
            .map(|i| {
                let mut s = i.summary();
                s["connected"] = json!(connected == Some(i.pid));
                s["selected"] = json!(self.selected == Some(i.pid));
                s
            })
            .collect();
        if list.is_empty() {
            return "No Novaplot window is running. A tool call opens one.".into();
        }
        format!(
            "Running Novaplot windows, the one used by default first (times in ms since 1970):\n{}",
            serde_json::to_string_pretty(&list).unwrap_or_default()
        )
    }

    fn select_instance(&mut self, args: &Json) -> Result<String, String> {
        let pid = args
            .get("pid")
            .and_then(Json::as_u64)
            .and_then(|p| u32::try_from(p).ok())
            .ok_or("'pid' must be a process id from list_instances.")?;
        let list = read_instances(&self.data);
        let inst = list
            .iter()
            .find(|i| i.pid == pid)
            .ok_or_else(|| format!("No Novaplot window with pid {pid}. See list_instances."))?;
        match open_conn(inst.pid, inst.port, &inst.token, self.init.as_deref()) {
            Ok(c) => {
                self.conn = Some(c);
                self.selected = Some(pid);
                Ok(format!(
                    "Now using Novaplot pid {pid} ({}).",
                    if inst.project.is_empty() {
                        "untitled"
                    } else {
                        &inst.project
                    }
                ))
            }
            Err(ConnectError::Dead(e)) => {
                let _ = std::fs::remove_file(&inst.file);
                Err(format!("Novaplot pid {pid} is gone ({e})."))
            }
            Err(ConnectError::Busy(e)) => Err(format!("Novaplot pid {pid} does not answer ({e}).")),
        }
    }
}

fn exchange_on(c: &mut Conn, line: &str) -> Result<String, String> {
    writeln!(c.writer, "{line}")
        .and_then(|()| c.writer.flush())
        .map_err(|e| e.to_string())?;
    let mut reply = String::new();
    match c.reader.read_line(&mut reply) {
        Ok(0) => Err("Novaplot closed the connection".into()),
        Ok(_) => Ok(reply.trim_end().to_owned()),
        Err(e) => Err(e.to_string()),
    }
}

/// Connects, authenticates and checks the connection with the client's `initialize` (replayed,
/// answer discarded) or a ping.
fn open_conn(pid: u32, port: u16, token: &str, init: Option<&str>) -> Result<Conn, ConnectError> {
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let stream = TcpStream::connect_timeout(&addr, Duration::from_secs(1))
        .map_err(|e| ConnectError::Dead(e.to_string()))?;
    let dead = |e: std::io::Error| ConnectError::Dead(e.to_string());
    stream.set_read_timeout(Some(PROBE_TIMEOUT)).map_err(dead)?;
    let writer = stream.try_clone().map_err(dead)?;
    let mut c = Conn {
        pid,
        writer,
        reader: BufReader::new(stream),
    };
    writeln!(c.writer, "AUTH {token}").map_err(dead)?;
    let probe = init.map_or_else(
        || json!({ "jsonrpc": "2.0", "id": "novaplot-bridge-probe", "method": "ping" }).to_string(),
        str::to_owned,
    );
    match exchange_on(&mut c, &probe) {
        Ok(reply) => {
            let v: Json = serde_json::from_str(&reply).unwrap_or(Json::Null);
            if v.get("result").is_none() {
                return Err(ConnectError::Dead(format!("unexpected answer: {reply}")));
            }
        }
        Err(e) => {
            let timed_out = e.contains("timed out") || e.contains("temporarily unavailable");
            return Err(if timed_out {
                ConnectError::Busy(e)
            } else {
                ConnectError::Dead(e)
            });
        }
    }
    c.reader
        .get_ref()
        .set_read_timeout(Some(CALL_TIMEOUT))
        .map_err(dead)?;
    Ok(c)
}

fn tool_reply(id: Json, result: Result<String, String>) -> String {
    let (text, is_error) = match result {
        Ok(t) => (t, false),
        Err(e) => (e, true),
    };
    json!({ "jsonrpc": "2.0", "id": id, "result": {
        "content": [{ "type": "text", "text": text }], "isError": is_error } })
    .to_string()
}

/// The tools only the bridge has.
fn bridge_tools() -> Vec<Json> {
    vec![
        json!({
            "name": "list_instances",
            "title": "List Novaplot windows",
            "description": "List the running Novaplot windows (pid, project, start and focus time). Tools act on the most recently focused one unless select_instance chose another.",
            "inputSchema": { "type": "object", "properties": {}, "required": [] },
            "annotations": { "readOnlyHint": true },
        }),
        json!({
            "name": "select_instance",
            "title": "Select Novaplot window",
            "description": "Make all further tool calls act on the Novaplot window with this process id (see list_instances).",
            "inputSchema": { "type": "object", "properties": {
                "pid": { "type": "integer", "description": "Process id from list_instances" } }, "required": ["pid"] },
            "annotations": { "readOnlyHint": false },
        }),
    ]
}

/// Opens Novaplot: on macOS the `.app` bundle the executable is in, else the executable itself,
/// detached from the bridge's stdin and stdout.
pub fn open_novaplot() -> Result<(), String> {
    use std::process::{Command, Stdio};
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    #[cfg(target_os = "macos")]
    if let Some(app) = exe
        .ancestors()
        .find(|p| p.extension().is_some_and(|e| e == "app"))
    {
        let status = Command::new("open")
            .arg(app)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map_err(|e| e.to_string())?;
        return if status.success() {
            Ok(())
        } else {
            Err(format!("'open {}' failed ({status})", app.display()))
        };
    }
    let mut cmd = Command::new(&exe);
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    let mut child = cmd.spawn().map_err(|e| format!("{}: {e}", exe.display()))?;
    // Reap it when it exits, so no zombie stays behind while the bridge runs.
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

/// Runs the bridge on stdin/stdout until stdin closes. Never exits because Novaplot is closed.
pub fn run_attach() -> std::io::Result<()> {
    let mut bridge = Bridge::new(crate::recovery::data_dir(), Box::new(open_novaplot));
    let mut stdout = std::io::stdout().lock();
    for line in std::io::stdin().lock().lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        if let Some(out) = bridge.handle_line(&line) {
            writeln!(stdout, "{out}")?;
        }
        for note in bridge.take_notifications() {
            writeln!(stdout, "{note}")?;
        }
        stdout.flush()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mcp::GuiServer;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn temp_data(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("novaplot-bridge-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A GUI server for `pid` in `data` whose window answers tool calls with "<tag>:<tool>".
    /// After `drop_after` tool calls it drops the reply instead (closing the connection).
    fn fake_window(data: &Path, pid: u32, tag: &'static str, drop_after: Option<usize>) -> PathBuf {
        fake_window_with(data, pid, tag, drop_after, None)
    }

    /// A fake window; with `tools`, it answers `tools/list` with tools of those names.
    fn fake_window_with(
        data: &Path,
        pid: u32,
        tag: &'static str,
        drop_after: Option<usize>,
        tools: Option<Vec<&'static str>>,
    ) -> PathBuf {
        let server = GuiServer::start_in(data, pid, || {}).unwrap();
        let file = server.file.clone();
        std::thread::spawn(move || {
            let server = server;
            let mut calls = 0;
            for (line, reply) in server.requests.iter() {
                let msg: Json = serde_json::from_str(&line).unwrap();
                let Some(id) = msg.get("id").cloned() else {
                    let _ = reply.send(None);
                    continue;
                };
                let result = match msg["method"].as_str() {
                    Some("tools/call") => {
                        calls += 1;
                        if drop_after.is_some_and(|n| calls > n) {
                            calls = 0;
                            drop(reply);
                            continue;
                        }
                        let text = format!("{tag}:{}", msg["params"]["name"].as_str().unwrap());
                        json!({ "content": [{ "type": "text", "text": text }], "isError": false })
                    }
                    Some("tools/list") if tools.is_some() => {
                        let list: Vec<Json> = tools
                            .iter()
                            .flatten()
                            .map(|n| json!({ "name": n, "inputSchema": { "type": "object" } }))
                            .collect();
                        json!({ "tools": list })
                    }
                    _ => json!({}),
                };
                let _ = reply.send(Some(
                    json!({ "jsonrpc": "2.0", "id": id, "result": result }).to_string(),
                ));
            }
        });
        file
    }

    fn no_open() -> Box<dyn FnMut() -> Result<(), String>> {
        Box::new(|| panic!("must not open the app"))
    }

    fn call(b: &mut Bridge, tool: &str, args: Json) -> (bool, String) {
        let msg = json!({ "jsonrpc": "2.0", "id": 7, "method": "tools/call",
            "params": { "name": tool, "arguments": args } });
        let r: Json = serde_json::from_str(&b.handle_line(&msg.to_string()).unwrap()).unwrap();
        assert_eq!(r["id"], 7);
        (
            r["result"]["isError"].as_bool().unwrap(),
            r["result"]["content"][0]["text"]
                .as_str()
                .unwrap()
                .to_owned(),
        )
    }

    #[test]
    fn answers_tool_list_without_the_app() {
        let mut b = Bridge::new(temp_data("list"), no_open());
        let init = json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize",
            "params": { "protocolVersion": "2025-06-18" } });
        let r: Json = serde_json::from_str(&b.handle_line(&init.to_string()).unwrap()).unwrap();
        assert_eq!(r["result"]["serverInfo"]["name"], "novaplot");
        assert!(
            b.handle_line(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#)
                .is_none()
        );
        let r: Json = serde_json::from_str(
            &b.handle_line(r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#)
                .unwrap(),
        )
        .unwrap();
        let names: Vec<&str> = r["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap())
            .collect();
        for n in [
            "get_overview",
            "screenshot",
            "list_instances",
            "select_instance",
        ] {
            assert!(names.contains(&n), "{n}");
        }
        let r = b
            .handle_line(r#"{"jsonrpc":"2.0","id":3,"method":"ping"}"#)
            .unwrap();
        assert!(r.contains("\"result\""));
        let r = b
            .handle_line(r#"{"jsonrpc":"2.0","id":4,"method":"resources/list"}"#)
            .unwrap();
        assert!(r.contains("\"resources\":[]"), "{r}");
        let (err, text) = call(&mut b, "list_instances", json!({}));
        assert!(!err && text.contains("No Novaplot"), "{text}");
    }

    fn tool_names(b: &mut Bridge, id: u32) -> Vec<String> {
        let line = json!({ "jsonrpc": "2.0", "id": id, "method": "tools/list" }).to_string();
        let r: Json = serde_json::from_str(&b.handle_line(&line).unwrap()).unwrap();
        r["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap().to_owned())
            .collect()
    }

    /// The tools follow the attached window (an older bridge still offers a newer app's
    /// tools), and the client is told when they change.
    #[test]
    fn tool_list_follows_the_window_and_announces_changes() {
        let data = temp_data("follow");
        let mut b = Bridge::new(data.clone(), no_open());
        let init = json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize",
            "params": { "protocolVersion": "2025-06-18" } });
        let r: Json = serde_json::from_str(&b.handle_line(&init.to_string()).unwrap()).unwrap();
        assert_eq!(r["result"]["capabilities"]["tools"]["listChanged"], true);
        // No window yet: the compiled-in list.
        assert!(tool_names(&mut b, 2).contains(&"get_overview".to_owned()));
        // A window appears: the next call attaches to it and the list changes.
        let first = fake_window_with(&data, 9101, "A", None, Some(vec!["new_tool"]));
        let (err, _) = call(&mut b, "get_overview", json!({}));
        assert!(!err);
        let notes = b.take_notifications();
        assert_eq!(notes.len(), 1, "{notes:?}");
        assert!(notes[0].contains("notifications/tools/list_changed"));
        let names = tool_names(&mut b, 3);
        assert!(names.contains(&"new_tool".to_owned()), "{names:?}");
        assert!(names.contains(&"list_instances".to_owned()));
        assert!(!names.contains(&"get_overview".to_owned()));
        // Selecting a window with the same tools: nothing to announce.
        let _second = fake_window_with(&data, 9102, "B", None, Some(vec!["new_tool"]));
        let (err, _) = call(&mut b, "select_instance", json!({ "pid": 9102 }));
        assert!(!err);
        let _ = call(&mut b, "get_overview", json!({}));
        assert!(b.take_notifications().is_empty());
        let _ = std::fs::remove_file(first);
    }

    /// A bridge restarted under a client that already has a tool list (it never asks this
    /// process for one) announces the window's tools on its first call.
    #[test]
    fn restarted_bridge_announces_the_tools() {
        let data = temp_data("restart");
        let _w = fake_window_with(&data, 9104, "A", None, Some(vec!["new_tool"]));
        let mut b = Bridge::new(data, no_open());
        let init = json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize",
            "params": { "protocolVersion": "2025-06-18" } });
        b.handle_line(&init.to_string()).unwrap();
        let (err, _) = call(&mut b, "get_overview", json!({}));
        assert!(!err);
        let notes = b.take_notifications();
        assert!(
            notes.iter().any(|n| n.contains("tools/list_changed")),
            "{notes:?}"
        );
        let _ = call(&mut b, "get_overview", json!({}));
        assert!(b.take_notifications().is_empty(), "announced once");
    }

    /// A window opened before the client's first `tools/list` supplies that list directly.
    #[test]
    fn first_tool_list_comes_from_a_running_window() {
        let data = temp_data("first");
        let _w = fake_window_with(&data, 9103, "A", None, Some(vec!["only_tool"]));
        let mut b = Bridge::new(data, no_open());
        let names = tool_names(&mut b, 1);
        assert!(names.contains(&"only_tool".to_owned()), "{names:?}");
        assert!(b.take_notifications().is_empty());
    }

    #[test]
    fn opens_the_app_and_times_out_with_an_error() {
        let opened = Arc::new(AtomicUsize::new(0));
        let o = opened.clone();
        let mut b = Bridge::new(
            temp_data("timeout"),
            Box::new(move || {
                o.fetch_add(1, Ordering::SeqCst);
                Ok(())
            }),
        );
        b.timeout = Duration::from_millis(300);
        let (err, text) = call(&mut b, "get_overview", json!({}));
        assert!(err && text.contains("did not become ready"), "{text}");
        assert_eq!(opened.load(Ordering::SeqCst), 1);
        // The next call tries again.
        let (err, _) = call(&mut b, "get_overview", json!({}));
        assert!(err);
        assert_eq!(opened.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn opening_the_app_connects_when_it_appears() {
        let data = temp_data("open");
        let d = data.clone();
        let mut b = Bridge::new(
            data,
            Box::new(move || {
                fake_window(&d, 4242, "new", None);
                Ok(())
            }),
        );
        b.timeout = Duration::from_secs(5);
        assert_eq!(
            call(&mut b, "get_overview", json!({})),
            (false, "new:get_overview".into())
        );
    }

    #[test]
    fn reconnects_after_a_dropped_connection() {
        let data = temp_data("drop");
        fake_window(&data, 5001, "w", Some(1));
        let mut b = Bridge::new(data, no_open());
        assert_eq!(call(&mut b, "a", json!({})), (false, "w:a".into()));
        let (err, text) = call(&mut b, "b", json!({}));
        assert!(
            err && text.contains("connection to Novaplot was lost"),
            "{text}"
        );
        assert_eq!(call(&mut b, "c", json!({})), (false, "w:c".into()));
    }

    #[test]
    fn stale_instance_files_are_removed() {
        let data = temp_data("stale");
        let port = {
            let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            l.local_addr().unwrap().port()
        };
        let stale = instances_dir(&data).join("6001.json");
        let info = json!({ "pid": 6001, "port": port, "token": "x", "started": now_ms() + 10_000, "focused": now_ms() + 10_000 });
        write_private(&stale, &info.to_string()).unwrap();
        let live = fake_window(&data, 6002, "live", None);
        let mut b = Bridge::new(data, no_open());
        assert_eq!(call(&mut b, "t", json!({})), (false, "live:t".into()));
        assert!(!stale.exists());
        assert!(live.exists());
    }

    #[test]
    fn picks_focused_or_newest_and_selects_by_pid() {
        let data = temp_data("select");
        let a = fake_window(&data, 7001, "A", None);
        std::thread::sleep(Duration::from_millis(5));
        fake_window(&data, 7002, "B", None);
        // Newest started wins when none was focused.
        let mut b = Bridge::new(data.clone(), no_open());
        assert_eq!(call(&mut b, "t", json!({})).1, "B:t");
        // Most recently focused wins.
        let mut v: Json = serde_json::from_str(&std::fs::read_to_string(&a).unwrap()).unwrap();
        v["focused"] = json!(now_ms());
        write_private(&a, &v.to_string()).unwrap();
        let mut b = Bridge::new(data.clone(), no_open());
        assert_eq!(call(&mut b, "t", json!({})).1, "A:t");
        let (_, list) = call(&mut b, "list_instances", json!({}));
        assert!(list.contains("7001") && list.contains("7002"), "{list}");
        assert!(list.find("7001").unwrap() < list.find("7002").unwrap());
        // Selecting by pid.
        let (err, text) = call(&mut b, "select_instance", json!({ "pid": 7002 }));
        assert!(!err, "{text}");
        assert_eq!(call(&mut b, "t", json!({})).1, "B:t");
        let (err, _) = call(&mut b, "select_instance", json!({ "pid": 9 }));
        assert!(err);
        assert_eq!(call(&mut b, "t", json!({})).1, "B:t");
    }

    #[test]
    fn gui_server_writes_and_removes_its_files() {
        let data = temp_data("server");
        let mut server = GuiServer::start_in(&data, 8001, || {}).unwrap();
        let file = instances_dir(&data).join("8001.json");
        assert_eq!(server.file, file);
        let list = read_instances(&data);
        assert_eq!(list.len(), 1);
        assert_eq!((list[0].pid, list[0].port), (8001, server.port));
        assert!(data.join("mcp.json").exists());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&file).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        server.focused("My project");
        let list = read_instances(&data);
        assert!(list[0].focused > 0);
        assert_eq!(list[0].project, "My project");
        drop(server);
        assert!(!file.exists());
    }
}
