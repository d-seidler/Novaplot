//! Self-registration with AI clients: makes Novaplot's MCP tools available without setup.
//!
//! On every start of the real app (a background thread, see [`allowed`]), Novaplot adds
//! `"novaplot": { "command": "<this exe>", "args": ["--mcp-attach"] }` under `mcpServers` in the
//! configuration of each AI client found on the machine (see [`clients`]).
//!
//! These files belong to other programs, so they are treated with care: only
//! `mcpServers.novaplot` changes and every other key keeps its place; a file that does not parse
//! is left alone; nothing is written when the entry is already there; an entry with other
//! arguments is the user's and stays; writes are atomic (temp file, rename) and start over if
//! the file changed meanwhile; one backup `<file>.novaplot-backup` is kept from before the first
//! change. The setting `auto_register` in `~/.novaplot/settings.json` (on by default) turns it
//! off, which also removes the entries that match ours exactly.
//!
//! Every function takes the home directory as a parameter, so tests use temp directories.

use std::fmt;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value as Json, json};

/// Name of our entry under `mcpServers`.
pub const ENTRY: &str = "novaplot";
const LEGACY_ENTRY: &str = "uniplot";
/// The argument that starts the bridge (see [`crate::mcp_bridge`]).
pub const ATTACH_ARG: &str = "--mcp-attach";
/// How often a write starts over because the file changed while we edited it.
const ATTEMPTS: usize = 3;

/// The user's home directory, if known.
pub fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .filter(|h| !h.is_empty())
        .map(PathBuf::from)
}

/// An AI client whose configuration Novaplot can register itself in.
#[derive(Debug, Clone, PartialEq)]
pub struct Client {
    /// Display name, e.g. "Claude Code".
    pub name: &'static str,
    /// The configuration file.
    pub file: PathBuf,
    /// The client counts as installed if this path exists.
    pub marker: PathBuf,
    /// Whether the configuration file may be created when missing.
    pub create: bool,
}

/// The supported clients, with their configuration files under `home`.
pub fn clients(home: &Path) -> Vec<Client> {
    let claude_code = home.join(".claude.json");
    let desktop_dir = if cfg!(target_os = "macos") {
        home.join("Library/Application Support/Claude")
    } else if cfg!(windows) {
        home.join("AppData").join("Roaming").join("Claude")
    } else {
        home.join(".config/Claude")
    };
    let cursor = home.join(".cursor");
    let windsurf = home.join(".codeium").join("windsurf");
    vec![
        Client {
            name: "Claude Code",
            file: claude_code.clone(),
            marker: claude_code,
            create: false,
        },
        Client {
            name: "Claude Desktop",
            file: desktop_dir.join("claude_desktop_config.json"),
            marker: desktop_dir,
            create: true,
        },
        Client {
            name: "Cursor",
            file: cursor.join("mcp.json"),
            marker: cursor,
            create: true,
        },
        Client {
            name: "Windsurf",
            file: windsurf.join("mcp_config.json"),
            marker: windsurf,
            create: true,
        },
    ]
}

/// What happened to (or is the state of) one client's configuration.
#[derive(Debug, Clone, PartialEq)]
pub enum Status {
    /// The client is not installed.
    NotFound,
    /// The client is installed but has no Novaplot entry.
    NotRegistered,
    /// Our entry is there, unchanged.
    Registered,
    /// Our entry was added now.
    Added,
    /// Our entry pointed to another program path and was updated.
    Updated,
    /// Our entry was removed (registration turned off).
    Removed,
    /// There is a `novaplot` entry with other arguments: the user's, left alone.
    Custom,
    /// The file does not parse or has an unexpected shape; left untouched.
    Invalid(String),
    /// The file kept changing while we edited it; try again at the next start.
    Busy,
    /// Reading or writing failed.
    Error(String),
}

impl Status {
    /// Whether this run wrote the file.
    pub fn changed(&self) -> bool {
        matches!(self, Status::Added | Status::Updated | Status::Removed)
    }
}

impl fmt::Display for Status {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Status::NotFound => write!(f, "not found"),
            Status::NotRegistered => write!(f, "found, not registered"),
            Status::Registered => write!(f, "registered"),
            Status::Added => write!(f, "registered (added now)"),
            Status::Updated => write!(f, "registered (path updated now)"),
            Status::Removed => write!(f, "found, entry removed"),
            Status::Custom => write!(f, "custom entry (left as is)"),
            Status::Invalid(e) => write!(f, "error: file not changed ({e})"),
            Status::Busy => write!(f, "error: file kept changing, try again later"),
            Status::Error(e) => write!(f, "error: {e}"),
        }
    }
}

/// The outcome for one client.
#[derive(Debug, Clone, PartialEq)]
pub struct Report {
    /// The client.
    pub client: Client,
    /// What happened.
    pub status: Status,
}

impl Report {
    /// One line for the message log, if something was written.
    pub fn log_line(&self) -> Option<String> {
        let what = match self.status {
            Status::Added => "added to",
            Status::Updated => "updated in",
            Status::Removed => "removed from",
            _ => return None,
        };
        Some(format!(
            "AI access: Novaplot {what} {} ({}). Restart {} if it is running.",
            self.client.name,
            self.client.file.display(),
            self.client.name
        ))
    }
}

/// Why this run must not register, or `None` if it may. `debug` is a debug build, `automation`
/// a run with a `NOVAPLOT_*` automation variable (screenshots and the like).
pub fn blocked_reason(exe: &Path, debug: bool, automation: bool) -> Option<&'static str> {
    let s = exe.to_string_lossy().replace('\\', "/");
    if debug {
        Some("debug build")
    } else if s.contains("/target/") {
        Some("development build (in a target folder)")
    } else if s.starts_with("/Volumes/") {
        Some("running from a disk image or external volume")
    } else if s.contains("AppTranslocation") {
        Some("running from a translocated (quarantined) location; move Novaplot to Applications")
    } else if automation {
        Some("automation run")
    } else {
        None
    }
}

/// Why this process must not register (see [`blocked_reason`]), or `None`.
pub fn allowed() -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let automation = std::env::vars_os().any(|(k, _)| {
        k.to_str()
            .is_some_and(|k| k.starts_with("NOVAPLOT_") && k != "NOVAPLOT_UPDATE_HELP")
    });
    match blocked_reason(&exe, cfg!(debug_assertions), automation) {
        Some(r) => Err(r.to_owned()),
        None => Ok(exe),
    }
}

/// Our entry for `exe`.
pub fn entry(exe: &Path) -> Json {
    json!({ "command": exe.to_string_lossy(), "args": [ATTACH_ARG] })
}

// ------------------------------------------------------------------ settings

fn settings_file(home: &Path) -> PathBuf {
    home.join(".novaplot").join("settings.json")
}

fn read_settings(home: &Path) -> Map<String, Json> {
    std::fs::read_to_string(settings_file(home))
        .ok()
        .and_then(|s| serde_json::from_str::<Json>(&s).ok())
        .and_then(|v| match v {
            Json::Object(m) => Some(m),
            _ => None,
        })
        .unwrap_or_default()
}

/// Whether Novaplot registers itself with AI clients (on by default).
pub fn auto_register(home: &Path) -> bool {
    read_settings(home)
        .get("auto_register")
        .and_then(Json::as_bool)
        .unwrap_or(true)
}

/// Turns self-registration on or off (other settings are kept).
pub fn set_auto_register(home: &Path, on: bool) -> std::io::Result<()> {
    let mut m = read_settings(home);
    m.insert("auto_register".into(), Json::Bool(on));
    let file = settings_file(home);
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let text = serde_json::to_string_pretty(&Json::Object(m)).unwrap_or_default();
    std::fs::write(file, text + "\n")
}

// ------------------------------------------------------------------ registration

/// Registers `exe` with every client found under `home`, or removes our entries if
/// registration is turned off. Writes only what needs to change.
pub fn sync(home: &Path, exe: &Path) -> Vec<Report> {
    let on = auto_register(home);
    let entry = entry(exe);
    clients(home)
        .into_iter()
        .map(|client| {
            let status = if !client.marker.exists() {
                Status::NotFound
            } else if on {
                register_file(&client.file, &entry, client.create, &mut || {})
            } else {
                unregister_file(&client.file, &entry, &mut || {})
            };
            Report { client, status }
        })
        .collect()
}

/// The state of every client for `exe`, without writing anything.
pub fn inspect(home: &Path, exe: &Path) -> Vec<Report> {
    let entry = entry(exe);
    clients(home)
        .into_iter()
        .map(|client| {
            let status = if !client.marker.exists() {
                Status::NotFound
            } else {
                match std::fs::read(&client.file) {
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => Status::NotRegistered,
                    Err(e) => Status::Error(e.to_string()),
                    Ok(bytes) => match parse(&bytes) {
                        Err(s) => s,
                        Ok(root) => match root
                            .get("mcpServers")
                            .and_then(|s| s.get(ENTRY))
                            .map(|e| compare(e, &entry))
                        {
                            None => Status::NotRegistered,
                            Some(Match::Same) => Status::Registered,
                            Some(Match::Moved) => Status::NotRegistered,
                            Some(Match::Custom) => Status::Custom,
                        },
                    },
                }
            };
            Report { client, status }
        })
        .collect()
}

enum Match {
    /// Same command and arguments.
    Same,
    /// Same arguments, another command (the app moved).
    Moved,
    /// Other arguments: the user's own entry.
    Custom,
}

fn compare(existing: &Json, ours: &Json) -> Match {
    if existing.get("args") != ours.get("args") {
        Match::Custom
    } else if existing.get("command") == ours.get("command") {
        Match::Same
    } else {
        Match::Moved
    }
}

/// Parses a configuration file; the root must be an object.
fn parse(bytes: &[u8]) -> Result<Map<String, Json>, Status> {
    match serde_json::from_slice::<Json>(bytes) {
        Ok(Json::Object(m)) => Ok(m),
        Ok(_) => Err(Status::Invalid("the root is not an object".into())),
        Err(e) => Err(Status::Invalid(format!("not valid JSON: {e}"))),
    }
}

/// Adds or updates our entry in `file`. `create`: a missing file is created. `before_rename`
/// runs right before the final check and rename (a test hook).
pub fn register_file(
    file: &Path,
    ours: &Json,
    create: bool,
    before_rename: &mut dyn FnMut(),
) -> Status {
    edit(file, create, before_rename, &mut |root| {
        let servers = root
            .entry("mcpServers")
            .or_insert_with(|| Json::Object(Map::new()));
        let Json::Object(servers) = servers else {
            return Err(Status::Invalid("'mcpServers' is not an object".into()));
        };
        let legacy = servers
            .get(LEGACY_ENTRY)
            .and_then(|e| e["command"].as_str())
            .and_then(|command| command.rsplit(['/', '\\']).next())
            .is_some_and(|name| {
                name.trim_end_matches(".exe")
                    .eq_ignore_ascii_case(LEGACY_ENTRY)
            });
        if legacy {
            let mut old = servers
                .shift_remove(LEGACY_ENTRY)
                .expect("legacy entry exists");
            old["command"] = ours["command"].clone();
            if !servers.contains_key(ENTRY) {
                servers.insert(ENTRY.into(), old);
                return Ok(Status::Updated);
            }
        }
        match servers.get_mut(ENTRY) {
            None => {
                servers.insert(ENTRY.into(), ours.clone());
                Ok(Status::Added)
            }
            Some(existing) => match compare(existing, ours) {
                Match::Same if legacy => Ok(Status::Updated),
                Match::Same => Err(Status::Registered),
                Match::Custom if legacy => Ok(Status::Custom),
                Match::Custom => Err(Status::Custom),
                Match::Moved => {
                    if let Json::Object(e) = existing {
                        e.insert("command".into(), ours["command"].clone());
                        Ok(Status::Updated)
                    } else {
                        Err(Status::Custom)
                    }
                }
            },
        }
    })
}

/// Removes our entry from `file` if it matches `ours` exactly (command and arguments).
pub fn unregister_file(file: &Path, ours: &Json, before_rename: &mut dyn FnMut()) -> Status {
    if !file.exists() {
        return Status::NotRegistered;
    }
    edit(file, false, before_rename, &mut |root| {
        let Some(servers) = root.get_mut("mcpServers") else {
            return Err(Status::NotRegistered);
        };
        let Json::Object(servers) = servers else {
            return Err(Status::Invalid("'mcpServers' is not an object".into()));
        };
        match servers.get(ENTRY).map(|e| compare(e, ours)) {
            None => Err(Status::NotRegistered),
            Some(Match::Same) => {
                servers.shift_remove(ENTRY);
                Ok(Status::Removed)
            }
            Some(_) => Err(Status::Custom),
        }
    })
}

/// An edit of a parsed configuration file: `Ok` = write with this status, `Err` = leave it.
type Change<'a> = dyn FnMut(&mut Map<String, Json>) -> Result<Status, Status> + 'a;

/// Reads `file`, lets `change` edit the parsed root (`Ok` = write, `Err` = leave the file and
/// report that status) and writes it back atomically. Starts over if the file changed in the
/// meantime, at most [`ATTEMPTS`] times.
fn edit(
    file: &Path,
    create: bool,
    before_rename: &mut dyn FnMut(),
    change: &mut Change<'_>,
) -> Status {
    // Write through a symlink to its target rather than replacing the link.
    let target = std::fs::canonicalize(file).unwrap_or_else(|_| file.to_path_buf());
    for _ in 0..ATTEMPTS {
        let original = match std::fs::read(&target) {
            Ok(b) => Some(b),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound && create => None,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Status::NotFound,
            Err(e) => return Status::Error(e.to_string()),
        };
        let mut root = match &original {
            Some(b) => match parse(b) {
                Ok(r) => r,
                Err(s) => return s,
            },
            None => Map::new(),
        };
        let status = match change(&mut root) {
            Ok(s) => s,
            Err(s) => return s,
        };
        let mut text = serde_json::to_string_pretty(&Json::Object(root)).unwrap_or_default();
        text.push('\n');
        match write_replacing(&target, original.as_deref(), text.as_bytes(), before_rename) {
            Ok(true) => return status,
            Ok(false) => continue,
            Err(e) => return Status::Error(e.to_string()),
        }
    }
    Status::Busy
}

/// Writes `bytes` to the new file `path` with the permissions of `like`, set before the
/// content is written: these files can be private.
fn write_private(path: &Path, bytes: &[u8], like: &Path) -> std::io::Result<()> {
    let mut file = std::fs::File::create(path)?;
    if let Ok(m) = std::fs::metadata(like) {
        file.set_permissions(m.permissions())?;
    }
    file.write_all(bytes)
}

/// Writes `bytes` to `target` via a temp file and rename, keeping the permissions. Returns
/// `Ok(false)` (and writes nothing) if `target` no longer holds `original`. Keeps a backup of
/// `original` unless one exists.
fn write_replacing(
    target: &Path,
    original: Option<&[u8]>,
    bytes: &[u8],
    before_rename: &mut dyn FnMut(),
) -> std::io::Result<bool> {
    let name = target
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let dir = target.parent().unwrap_or(Path::new("."));
    if let Some(orig) = original {
        let backup = dir.join(format!("{name}.novaplot-backup"));
        if !backup.exists() {
            write_private(&backup, orig, target)?;
        }
    }
    let tmp = dir.join(format!(".{name}.novaplot-tmp-{}", std::process::id()));
    write_private(&tmp, bytes, target)?;
    let result = (|| {
        before_rename();
        let now = match std::fs::read(target) {
            Ok(b) => Some(b),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => return Err(e),
        };
        if now.as_deref() != original {
            return Ok(false);
        }
        std::fs::rename(&tmp, target)?;
        Ok(true)
    })();
    if !matches!(result, Ok(true)) {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_home(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("novaplot-register-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn exe() -> PathBuf {
        PathBuf::from("/Applications/Novaplot.app/Contents/MacOS/novaplot")
    }

    fn read(p: &Path) -> String {
        std::fs::read_to_string(p).unwrap()
    }

    #[test]
    fn adds_entry_and_keeps_other_keys_in_order() {
        let home = temp_home("order");
        let f = home.join(".claude.json");
        std::fs::write(
            &f,
            r#"{"zeta":1,"mcpServers":{"other":{"command":"x"}},"alpha":{"b":2,"a":1}}"#,
        )
        .unwrap();
        let r = sync(&home, &exe());
        assert_eq!(r[0].status, Status::Added);
        let text = read(&f);
        let pos = |k: &str| text.find(k).unwrap();
        assert!(pos("zeta") < pos("mcpServers") && pos("mcpServers") < pos("alpha"));
        assert!(pos("\"b\"") < pos("\"a\""));
        assert!(pos("other") < pos("novaplot"));
        let v: Json = serde_json::from_str(&text).unwrap();
        assert_eq!(v["mcpServers"]["novaplot"], entry(&exe()));
        assert_eq!(v["mcpServers"]["other"]["command"], "x");
        assert!(r[0].log_line().unwrap().contains("Claude Code"));
    }

    #[test]
    fn registration_replaces_the_old_application_entry() {
        let home = temp_home("rename");
        let f = home.join(".claude.json");
        let old = json!({"command": "/Applications/UniPlot.app/Contents/MacOS/uniplot", "args": [ATTACH_ARG], "env": {"A": "B"}});
        for current in [false, true] {
            let mut servers = json!({"other": {"command": "custom"}, LEGACY_ENTRY: old});
            if current {
                servers[ENTRY] = entry(&exe());
            }
            std::fs::write(&f, json!({"mcpServers": servers}).to_string()).unwrap();
            assert_eq!(sync(&home, &exe())[0].status, Status::Updated);
            let root: Json = serde_json::from_str(&read(&f)).unwrap();
            let servers = &root["mcpServers"];
            assert!(servers.get(LEGACY_ENTRY).is_none());
            assert_eq!(servers[ENTRY]["command"], entry(&exe())["command"]);
            assert_eq!(servers["other"]["command"], "custom");
            if !current {
                assert_eq!(servers[ENTRY]["env"], old["env"]);
            }
            assert_eq!(sync(&home, &exe())[0].status, Status::Registered);
        }
    }

    #[test]
    fn second_run_writes_nothing() {
        let home = temp_home("second");
        std::fs::create_dir_all(home.join(".cursor")).unwrap();
        std::fs::write(home.join(".claude.json"), "{}").unwrap();
        let first = sync(&home, &exe());
        assert_eq!(first[0].status, Status::Added);
        assert_eq!(first[2].status, Status::Added);
        let files = [home.join(".claude.json"), home.join(".cursor/mcp.json")];
        let before: Vec<_> = files
            .iter()
            .map(|f| (read(f), std::fs::metadata(f).unwrap().modified().unwrap()))
            .collect();
        std::thread::sleep(std::time::Duration::from_millis(20));
        let second = sync(&home, &exe());
        assert!(second.iter().all(|r| !r.status.changed()), "{second:?}");
        assert_eq!(second[0].status, Status::Registered);
        let after: Vec<_> = files
            .iter()
            .map(|f| (read(f), std::fs::metadata(f).unwrap().modified().unwrap()))
            .collect();
        assert_eq!(before, after);
    }

    #[test]
    fn clients_only_when_installed() {
        let home = temp_home("found");
        let r = sync(&home, &exe());
        assert!(r.iter().all(|r| r.status == Status::NotFound), "{r:?}");
        assert!(std::fs::read_dir(&home).unwrap().next().is_none());
        // Claude Desktop: the folder exists, the file is created.
        let c = &clients(&home)[1];
        std::fs::create_dir_all(&c.marker).unwrap();
        // Windsurf: only `.codeium` exists, not the windsurf folder.
        std::fs::create_dir_all(home.join(".codeium")).unwrap();
        let r = sync(&home, &exe());
        assert_eq!(r[1].status, Status::Added);
        assert!(c.file.exists());
        assert_eq!(r[3].status, Status::NotFound);
        // Claude Code needs the file itself.
        assert_eq!(r[0].status, Status::NotFound);
        assert!(!home.join(".claude.json").exists());
    }

    #[test]
    fn invalid_files_are_left_untouched() {
        let home = temp_home("invalid");
        let f = home.join(".claude.json");
        for text in ["{ not json", "[1,2]", r#"{"mcpServers":[]}"#, ""] {
            std::fs::write(&f, text).unwrap();
            let r = sync(&home, &exe());
            assert!(matches!(r[0].status, Status::Invalid(_)), "{text}: {r:?}");
            assert_eq!(read(&f), text);
            assert!(!home.join(".claude.json.novaplot-backup").exists());
        }
    }

    #[test]
    fn custom_entry_is_kept_and_moved_app_is_updated() {
        let home = temp_home("custom");
        let f = home.join(".claude.json");
        let custom = r#"{"mcpServers":{"novaplot":{"command":"/x/novaplot","args":["--mcp"]}}}"#;
        std::fs::write(&f, custom).unwrap();
        assert_eq!(sync(&home, &exe())[0].status, Status::Custom);
        assert_eq!(read(&f), custom);
        // Same arguments, old location: updated, other fields of the entry kept.
        std::fs::write(
            &f,
            r#"{"mcpServers":{"novaplot":{"type":"stdio","command":"/old/novaplot","args":["--mcp-attach"]}}}"#,
        )
        .unwrap();
        assert_eq!(sync(&home, &exe())[0].status, Status::Updated);
        let v: Json = serde_json::from_str(&read(&f)).unwrap();
        assert_eq!(
            v["mcpServers"]["novaplot"]["command"],
            entry(&exe())["command"]
        );
        assert_eq!(v["mcpServers"]["novaplot"]["type"], "stdio");
        // An extra field alone does not count as a difference.
        assert_eq!(sync(&home, &exe())[0].status, Status::Registered);
    }

    #[test]
    fn backup_is_kept_from_before_the_first_change() {
        let home = temp_home("backup");
        let f = home.join(".claude.json");
        std::fs::write(&f, r#"{"a":1}"#).unwrap();
        sync(&home, &exe());
        let backup = home.join(".claude.json.novaplot-backup");
        assert_eq!(read(&backup), r#"{"a":1}"#);
        std::fs::write(&f, r#"{"a":2}"#).unwrap();
        assert_eq!(sync(&home, &exe())[0].status, Status::Added);
        assert_eq!(read(&backup), r#"{"a":1}"#);
        // No temp files left behind.
        let names: Vec<_> = std::fs::read_dir(&home)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert!(names.iter().all(|n| !n.contains("tmp")), "{names:?}");
    }

    #[test]
    fn file_changed_meanwhile_starts_over() {
        let home = temp_home("race");
        let f = home.join("c.json");
        std::fs::write(&f, r#"{"n":0}"#).unwrap();
        // Changed once while we edit: the second attempt keeps that change.
        let mut n = 0;
        let mut hook = || {
            n += 1;
            if n == 1 {
                std::fs::write(home.join("c.json"), r#"{"n":1}"#).unwrap();
            }
        };
        let s = register_file(&f, &entry(&exe()), false, &mut hook);
        assert_eq!(s, Status::Added);
        let v: Json = serde_json::from_str(&read(&f)).unwrap();
        assert_eq!(v["n"], 1);
        assert!(v["mcpServers"]["novaplot"].is_object());
        // Changed every time: give up after three attempts, the other program's text stays.
        std::fs::write(&f, r#"{"n":0}"#).unwrap();
        let mut k = 0;
        let mut always = || {
            k += 1;
            std::fs::write(home.join("c.json"), format!(r#"{{"n":{}}}"#, k + 10)).unwrap();
        };
        let s = register_file(&f, &entry(&exe()), false, &mut always);
        assert_eq!(s, Status::Busy);
        assert_eq!(k, 3);
        assert_eq!(read(&f), r#"{"n":13}"#);
    }

    #[cfg(unix)]
    #[test]
    fn keeps_permissions_and_writes_through_symlinks() {
        use std::os::unix::fs::PermissionsExt;
        let home = temp_home("link");
        let real = home.join("dotfiles");
        std::fs::create_dir_all(&real).unwrap();
        let target = real.join("claude.json");
        std::fs::write(&target, "{}").unwrap();
        std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o600)).unwrap();
        let link = home.join(".claude.json");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        assert_eq!(sync(&home, &exe())[0].status, Status::Added);
        assert!(
            std::fs::symlink_metadata(&link)
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert!(read(&target).contains("novaplot"));
        let mode = std::fs::metadata(&target).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    #[test]
    fn turning_off_removes_only_exact_entries() {
        let home = temp_home("off");
        assert!(auto_register(&home));
        std::fs::write(home.join(".claude.json"), r#"{"x":1}"#).unwrap();
        std::fs::create_dir_all(home.join(".cursor")).unwrap();
        std::fs::write(
            home.join(".cursor/mcp.json"),
            r#"{"mcpServers":{"novaplot":{"command":"u","args":["--mcp"]}}}"#,
        )
        .unwrap();
        sync(&home, &exe());
        set_auto_register(&home, false).unwrap();
        assert!(!auto_register(&home));
        let r = sync(&home, &exe());
        assert_eq!(r[0].status, Status::Removed);
        assert_eq!(r[2].status, Status::Custom);
        let v: Json = serde_json::from_str(&read(&home.join(".claude.json"))).unwrap();
        assert!(v["mcpServers"].get("novaplot").is_none());
        assert_eq!(v["x"], 1);
        assert!(read(&home.join(".cursor/mcp.json")).contains("--mcp"));
        // Off stays off: nothing is added again.
        assert_eq!(sync(&home, &exe())[0].status, Status::NotRegistered);
        assert_eq!(inspect(&home, &exe())[0].status, Status::NotRegistered);
        set_auto_register(&home, true).unwrap();
        assert_eq!(sync(&home, &exe())[0].status, Status::Added);
        assert_eq!(inspect(&home, &exe())[0].status, Status::Registered);
    }

    #[test]
    fn blocked_runs() {
        let ok = Path::new("/Applications/Novaplot.app/Contents/MacOS/novaplot");
        assert_eq!(blocked_reason(ok, false, false), None);
        assert!(blocked_reason(ok, true, false).is_some());
        assert!(blocked_reason(ok, false, true).is_some());
        for p in [
            "/Users/a/Novaplot/target/release/novaplot",
            "/Volumes/Novaplot/Novaplot.app/Contents/MacOS/novaplot",
            "/private/var/folders/x/AppTranslocation/1/d/Novaplot.app/Contents/MacOS/novaplot",
            "C:\\src\\target\\release\\novaplot.exe",
        ] {
            assert!(blocked_reason(Path::new(p), false, false).is_some(), "{p}");
        }
    }
}
