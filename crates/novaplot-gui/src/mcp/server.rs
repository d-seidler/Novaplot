//! The servers: headless over stdio, and the endpoint of a running window.

use super::*;

pub(super) struct Headless(pub(super) Session);

impl Host for Headless {
    fn session(&mut self) -> &mut Session {
        &mut self.0
    }
}

/// A headless host with folder limits (`--read-root`, `--write-root`).
pub(super) struct Limited(pub(super) Session, pub(super) FileAccess);

impl Host for Limited {
    fn session(&mut self) -> &mut Session {
        &mut self.0
    }
    fn file_access(&self) -> Option<&FileAccess> {
        Some(&self.1)
    }
}

/// Runs the headless MCP server on stdin/stdout until stdin closes. With `access`, tools read
/// and write files only inside its folders.
pub fn run_stdio(project: Project, access: Option<FileAccess>) -> std::io::Result<()> {
    let session = Session::new(project);
    let mut host: Box<dyn Host> = match access {
        Some(a) => Box::new(Limited(session, a)),
        None => Box::new(Headless(session)),
    };
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout().lock();
    for line in stdin.lock().lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        if let Reply::Send(out) = handle(host.as_mut(), &line) {
            writeln!(stdout, "{out}")?;
            stdout.flush()?;
        }
    }
    Ok(())
}

/// Connection info of the most recent window, kept for bridges of older Novaplot versions
/// (each window also writes its own file, see [`GuiServer::file`]).
pub fn connection_file() -> PathBuf {
    crate::recovery::data_dir().join("mcp.json")
}

pub(super) fn random_token() -> String {
    use std::hash::{BuildHasher, Hasher};
    (0..4)
        .map(|i| {
            let mut h = std::collections::hash_map::RandomState::new().build_hasher();
            h.write_u64(i);
            h.write_u128(
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |d| d.as_nanos()),
            );
            format!("{:016x}", h.finish())
        })
        .collect()
}

/// A request from a connected client, with the channel for the reply line (`None` = no reply).
pub type Request = (String, Sender<Option<String>>);

/// A request paired with its server-assigned connection number.
pub(crate) type ClientRequest = (u64, Request);

/// The MCP endpoint of the running GUI.
pub struct GuiServer<R = Request> {
    /// Incoming requests; drained by the GUI each frame.
    pub requests: Receiver<R>,
    /// Listening port.
    pub port: u16,
    /// This window's connection file, `<data>/instances/<pid>.json` (removed on drop).
    pub file: PathBuf,
    /// Novaplot's data folder.
    data: PathBuf,
    /// The contents of [`file`](Self::file).
    info: Json,
}

impl GuiServer {
    /// Starts listening on 127.0.0.1 and writes the connection files in `~/.novaplot`. `wake`
    /// is called when a request arrives (to repaint the UI).
    pub fn start(wake: impl Fn() + Send + Sync + Clone + 'static) -> std::io::Result<Self> {
        Self::start_in(&crate::recovery::data_dir(), std::process::id(), wake)
    }

    /// [`start`](Self::start) with the data folder and process id given (for tests).
    pub fn start_in(
        data: &Path,
        pid: u32,
        wake: impl Fn() + Send + Sync + Clone + 'static,
    ) -> std::io::Result<Self> {
        Self::listen(data, pid, wake, |_, request| request)
    }
}

impl GuiServer<ClientRequest> {
    /// Starts the window's endpoint with a server-assigned actor on each request.
    pub(crate) fn for_window(
        data: &Path,
        pid: u32,
        wake: impl Fn() + Send + Sync + Clone + 'static,
    ) -> std::io::Result<Self> {
        Self::listen(data, pid, wake, |id, request| (id, request))
    }
}

impl<R: Send + 'static> GuiServer<R> {
    fn listen(
        data: &Path,
        pid: u32,
        wake: impl Fn() + Send + Sync + Clone + 'static,
        pack: fn(u64, Request) -> R,
    ) -> std::io::Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let port = listener.local_addr()?.port();
        let token = random_token();
        let info = json!({ "port": port, "token": token, "pid": pid,
            "started": crate::mcp_bridge::now_ms(), "focused": 0, "project": "" });
        let server_token = token.clone();
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            for (id, stream) in (1u64..).zip(listener.incoming().flatten()) {
                let (tx, token, wake) = (tx.clone(), server_token.clone(), wake.clone());
                std::thread::spawn(move || {
                    serve_connection(stream, &token, &wake, |request| {
                        tx.send(pack(id, request)).is_ok()
                    })
                });
            }
        });
        let server = Self {
            requests: rx,
            port,
            file: crate::mcp_bridge::instances_dir(data).join(format!("{pid}.json")),
            data: data.to_path_buf(),
            info,
        };
        server.write_files()?;
        Ok(server)
    }
}

impl<R> GuiServer<R> {
    /// Writes this window's connection file and `mcp.json` (for older bridges).
    pub(super) fn write_files(&self) -> std::io::Result<()> {
        let text = self.info.to_string();
        crate::mcp_bridge::write_private(&self.file, &text)?;
        crate::mcp_bridge::write_private(&self.data.join("mcp.json"), &text)
    }

    /// The window got the focus: bridges prefer it from now on. `project` is the name of
    /// the open project, shown by `list_instances`.
    pub fn focused(&mut self, project: &str) {
        self.info["focused"] = json!(crate::mcp_bridge::now_ms());
        self.info["project"] = json!(project);
        if let Err(e) = self.write_files() {
            eprintln!("novaplot: cannot update {}: {e}", self.file.display());
        }
    }

    /// Removes this window's connection file (clean exit).
    pub fn remove_file(&self) {
        let _ = std::fs::remove_file(&self.file);
    }
}

impl<R> Drop for GuiServer<R> {
    fn drop(&mut self) {
        self.remove_file();
    }
}

fn serve_connection(
    stream: TcpStream,
    token: &str,
    wake: &dyn Fn(),
    submit: impl Fn(Request) -> bool,
) {
    let Ok(mut out) = stream.try_clone() else {
        return;
    };
    let mut lines = BufReader::new(stream).lines();
    match lines.next() {
        Some(Ok(first)) if first.trim() == format!("AUTH {token}") => {}
        _ => {
            let _ = writeln!(
                out,
                "{}",
                error(Json::Null, -32001, "Authentication failed")
            );
            return;
        }
    }
    for line in lines.map_while(Result::ok) {
        if line.trim().is_empty() {
            continue;
        }
        let (rtx, rrx) = channel();
        if !submit((line, rtx)) {
            return;
        }
        wake();
        match rrx.recv() {
            Ok(Some(reply)) => {
                if writeln!(out, "{reply}").and_then(|()| out.flush()).is_err() {
                    return;
                }
            }
            Ok(None) => {}
            Err(_) => return,
        }
    }
}
