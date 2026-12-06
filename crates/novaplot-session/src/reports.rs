//! Bug reports, feature requests and questions as report bundles.
//!
//! "Report a bug / request a feature…" writes a zip to the reports folder
//! (`~/.novaplot/reports/<YYYY-MM-DD-HHMMSS>-<slug>.zip`):
//!
//! ```text
//! report.json      kind, title, description, environment, active window, selection, command
//!                  state, undo history, recent messages, AI tool log and project overview
//! screenshot.png   the window without the report dialog (optional)
//! project.novaplot  the project file (optional; left out above MAX_BUNDLE_BYTES)
//! README.txt       what the bundle contains
//! ```
//!
//! The bundle stays local. A public issue uses a summary of the report; [`issue_url`] and
//! [`issue_text`] prepare a report for manual submission. Delivery results live in the bundle,
//! and users can override the listed status with a sidecar (`<id>.status`).

use std::io::{Cursor, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Value as Json, json};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::Session;

/// The public GitHub repository where users can open issues.
pub const ISSUES_URL: &str = "https://github.com/d-seidler/Novaplot";

/// Largest bundle written; above it the project is left out (with a note in `report.json`).
pub const MAX_BUNDLE_BYTES: usize = 50 * 1024 * 1024;

/// Longest issue body [`issue_body`] builds, in characters (GitHub's URL length limit).
pub const MAX_ISSUE_BODY: usize = 6000;

/// Messages and undo steps that go into the issue body.
const ISSUE_ITEMS: usize = 20;

/// Recent messages written into `report.json`.
pub const MAX_MESSAGES: usize = 200;

const REPORT_JSON: &str = "report.json";
const SCREENSHOT: &str = "screenshot.png";
const PROJECT: &str = "project.novaplot";
const LEGACY_PROJECT: &str = "project.uniplot";
const README: &str = "README.txt";

/// What a report is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ReportKind {
    /// Something does not work.
    #[default]
    Bug,
    /// A wish for something new.
    Feature,
    /// A question.
    Question,
}

impl ReportKind {
    /// All kinds, in dialog order.
    pub const ALL: [ReportKind; 3] = [Self::Bug, Self::Feature, Self::Question];

    /// Stable key in `report.json`.
    pub fn key(self) -> &'static str {
        match self {
            Self::Bug => "bug",
            Self::Feature => "feature",
            Self::Question => "question",
        }
    }

    /// Name shown to the user.
    pub fn label(self) -> &'static str {
        match self {
            Self::Bug => "Bug",
            Self::Feature => "Feature request",
            Self::Question => "Question",
        }
    }

    /// The GitHub issue label.
    pub fn github_label(self) -> &'static str {
        match self {
            Self::Bug => "bug",
            Self::Feature => "enhancement",
            Self::Question => "question",
        }
    }

    /// The kind with key `key`.
    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.key() == key)
    }

    /// The description template offered for this kind (empty if none).
    pub fn template(self) -> &'static str {
        match self {
            Self::Bug => "What did you do?\n\n\nWhat happened?\n\n\nWhat did you expect?\n",
            Self::Feature | Self::Question => "",
        }
    }
}

/// Everything the host knows that goes into a report besides the session itself.
#[derive(Debug, Clone, Default)]
pub struct ReportInput {
    /// Bug, feature request or question.
    pub kind: ReportKind,
    /// Short title (required).
    pub title: String,
    /// The user's description.
    pub description: String,
    /// Include the project file (`project.novaplot`).
    pub include_project: bool,
    /// Include the undo history, the messages and the tool log.
    pub include_history: bool,
    /// PNG of the window, if the user wanted one.
    pub screenshot: Option<Vec<u8>>,
    /// Recent status messages as `(level, text)`, oldest first (the last
    /// [`MAX_MESSAGES`] are kept).
    pub messages: Vec<(String, String)>,
    /// Recent AI tool calls, oldest first.
    pub tool_log: Vec<String>,
    /// Command state (`list_commands` output).
    pub commands: Json,
    /// Project overview (`get_overview` output).
    pub overview: Json,
    /// The active window as `workbook:0`, `graph:1`, …, if known.
    pub active_window: Option<String>,
    /// Pixels per point of the screen, if known.
    pub screen_scale: Option<f32>,
}

/// A report in the reports folder, as listed.
#[derive(Debug, Clone, PartialEq)]
pub struct ReportSummary {
    /// File name without `.zip`.
    pub id: String,
    /// `bug`, `feature` or `question`.
    pub kind: String,
    /// Title.
    pub title: String,
    /// Creation time, UTC (`2026-11-11T09:30:00Z`).
    pub created: String,
    /// `open`, `done`, `sent` or `queued`.
    pub status: String,
    /// URL of the published issue, if sent.
    pub sent_url: Option<String>,
    /// The bundle has `screenshot.png`.
    pub has_screenshot: bool,
    /// The bundle has `project.novaplot`.
    pub has_project: bool,
    /// The zip file.
    pub path: PathBuf,
}

impl ReportSummary {
    /// The summary as JSON (for `list_reports`).
    pub fn to_json(&self) -> Json {
        let mut summary = json!({
            "id": self.id, "kind": self.kind, "title": self.title, "created": self.created,
            "status": self.status, "has_screenshot": self.has_screenshot,
            "has_project": self.has_project, "path": self.path.display().to_string(),
        });
        if let Some(url) = &self.sent_url {
            summary["sent"] = json!({ "url": url });
        }
        summary
    }
}

/// The reports folder below Novaplot's data folder `data_dir` (`~/.novaplot`).
pub fn reports_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("reports")
}

/// `YYYY-MM-DD-HHMMSS` and `YYYY-MM-DDTHH:MM:SSZ` for `time` (UTC).
pub(crate) fn timestamps(time: SystemTime) -> (String, String) {
    let secs = time
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0));
    let (y, m, d) = novaplot_data::time::civil_from_days(secs.div_euclid(86_400));
    let s = secs.rem_euclid(86_400);
    let (hh, mm, ss) = (s / 3600, s / 60 % 60, s % 60);
    (
        format!("{y:04}-{m:02}-{d:02}-{hh:02}{mm:02}{ss:02}"),
        format!("{y:04}-{m:02}-{d:02}T{hh:02}:{mm:02}:{ss:02}Z"),
    )
}

/// File-name part from a title: lower-case ASCII letters and digits joined by `-`, at most
/// 40 characters, `report` if nothing is left.
pub fn slug(title: &str) -> String {
    let mut out = String::new();
    for c in title.chars().flat_map(char::to_lowercase) {
        let part = match c {
            'a'..='z' | '0'..='9' => c.to_string(),
            'ä' => "ae".into(),
            'ö' => "oe".into(),
            'ü' => "ue".into(),
            'ß' => "ss".into(),
            _ => "-".into(),
        };
        if part == "-" && (out.is_empty() || out.ends_with('-')) {
            continue;
        }
        if out.len() + part.len() > 40 {
            break;
        }
        out.push_str(&part);
    }
    let out = out.trim_end_matches('-');
    if out.is_empty() {
        "report".into()
    } else {
        out.into()
    }
}

/// `true` if `id` can name a report (no folders, no `..`).
fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 100
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// The `report.json` content for `input` and `session`, without the file list.
fn report_json(id: &str, created: &str, input: &ReportInput, session: &Session) -> Json {
    let doc = |i: Option<usize>, name: Option<&str>| match (i, name) {
        (Some(i), Some(n)) => json!({ "index": i, "name": n }),
        _ => Json::Null,
    };
    let s = session;
    let mut r = json!({
        "id": id,
        "uid": uuid::Uuid::now_v7().simple().to_string(),
        "kind": input.kind.key(),
        "title": input.title.trim(),
        "description": input.description,
        "created": created,
        "status": "open",
        "app_version": env!("CARGO_PKG_VERSION"),
        "git_commit": option_env!("NOVAPLOT_GIT_COMMIT").unwrap_or("unknown"),
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "screen_scale": input.screen_scale,
        "active_window": input.active_window,
        "selection": s.selection.to_string(),
        "active_graph": doc(s.active_graph, s.active_graph.and_then(|g| s.project.graphs.get(g)).map(|g| g.name.as_str())),
        "active_workbook": doc(s.active_book, s.active_book.and_then(|b| s.project.workbooks.get(b)).map(|w| w.name.as_str())),
        "commands": input.commands,
        "project": input.overview,
    });
    if input.include_history {
        let h = &s.history;
        let skip = input.messages.len().saturating_sub(MAX_MESSAGES);
        r["history"] = json!({
            "undo": h.undo_labels(),
            "redo": h.redo_labels(),
            "position": h.undo_len(),
            "dropped": h.trimmed(),
        });
        r["messages"] = input.messages[skip..]
            .iter()
            .map(|(level, text)| json!({ "level": level, "text": text }))
            .collect();
        r["tool_log"] = json!(input.tool_log);
    }
    r
}

const README_TEXT: &str = "This is a Novaplot report bundle. report.json holds the report \
(kind, title, description), the environment (app version, git commit, operating system, screen \
scale), the active window and selection, which commands were enabled, and, if chosen, the undo \
history, the recent status messages and AI tool calls, and an overview of the project \
(workbooks, columns, graphs, layers, plots). screenshot.png, if present, shows the Novaplot window \
when the report was made. project.novaplot, if present, is the project itself (your data and \
graphs) and opens in Novaplot with File > Open. If sent, only the title, description and \
environment summary are published.\n";

/// Writes a report bundle for `input` into `dir` (created if needed), dated `now`.
pub fn create(
    dir: &Path,
    input: &ReportInput,
    session: &Session,
    now: SystemTime,
) -> Result<ReportSummary, String> {
    create_limited(dir, input, session, now, MAX_BUNDLE_BYTES)
}

fn create_limited(
    dir: &Path,
    input: &ReportInput,
    session: &Session,
    now: SystemTime,
    limit: usize,
) -> Result<ReportSummary, String> {
    if input.title.trim().is_empty() {
        return Err("Enter a title.".into());
    }
    std::fs::create_dir_all(dir)
        .map_err(|e| format!("Cannot create the folder {}: {e}", dir.display()))?;
    let _lock = lock_reports(dir)?;
    let (stamp, created) = timestamps(now);
    let base = format!("{stamp}-{}", slug(&input.title));
    let mut id = base.clone();
    let mut n = 2;
    while dir.join(format!("{id}.zip")).exists() {
        id = format!("{base}-{n}");
        n += 1;
    }
    let mut report = report_json(&id, &created, input, session);
    let mut project = None;
    if input.include_project {
        match crate::file::to_bytes(&session.project) {
            Ok(bytes) => {
                let shot = input.screenshot.as_ref().map_or(0, Vec::len);
                let rest = serde_json::to_vec(&report).map_or(0, |v| v.len());
                if bytes.len() + shot + rest > limit {
                    report["project_omitted"] = json!(format!(
                        "The project ({:.1} MB) was left out: bundles are limited to {} MB.",
                        bytes.len() as f64 / 1_048_576.0,
                        limit / 1_048_576
                    ));
                } else {
                    project = Some(bytes);
                }
            }
            Err(e) => {
                report["project_omitted"] = json!(format!("The project could not be saved: {e}"));
            }
        }
    }
    report["files"] = json!({
        "screenshot": input.screenshot.is_some(),
        "project": project.is_some(),
    });

    let zip_err = |e: zip::result::ZipError| format!("Cannot write the report: {e}");
    let io_err = |e: std::io::Error| format!("Cannot write the report: {e}");
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let deflated = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    let stored = deflated.compression_method(CompressionMethod::Stored);
    zip.start_file(REPORT_JSON, deflated).map_err(zip_err)?;
    zip.write_all(
        serde_json::to_string_pretty(&report)
            .map_err(|e| e.to_string())?
            .as_bytes(),
    )
    .map_err(io_err)?;
    if let Some(png) = &input.screenshot {
        zip.start_file(SCREENSHOT, stored).map_err(zip_err)?;
        zip.write_all(png).map_err(io_err)?;
    }
    if let Some(bytes) = &project {
        zip.start_file(PROJECT, stored).map_err(zip_err)?;
        zip.write_all(bytes).map_err(io_err)?;
    }
    zip.start_file(README, deflated).map_err(zip_err)?;
    zip.write_all(README_TEXT.as_bytes()).map_err(io_err)?;
    let bytes = zip.finish().map_err(zip_err)?.into_inner();

    let path = dir.join(format!("{id}.zip"));
    let tmp = dir.join(format!("{id}.zip.tmp"));
    std::fs::write(&tmp, bytes)
        .and_then(|()| std::fs::rename(&tmp, &path))
        .map_err(|e| {
            let _ = std::fs::remove_file(&tmp);
            format!("Cannot write {}: {e}", path.display())
        })?;
    Ok(ReportSummary {
        id,
        kind: input.kind.key().into(),
        title: input.title.trim().into(),
        created,
        status: "open".into(),
        sent_url: None,
        has_screenshot: input.screenshot.is_some(),
        has_project: project.is_some(),
        path,
    })
}

/// The zip of report `id` in `dir`, which must exist.
fn bundle_path(dir: &Path, id: &str) -> Result<PathBuf, String> {
    let path = dir.join(format!("{id}.zip"));
    if valid_id(id) && path.is_file() {
        Ok(path)
    } else {
        Err(format!("There is no report '{id}'. See list_reports."))
    }
}

/// Serialize writes, including when several Novaplot processes share a reports folder.
fn lock_reports(dir: &Path) -> Result<std::fs::File, String> {
    let path = dir.join(".reports.lock");
    let lock = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(&path)
        .map_err(|e| format!("Cannot open {}: {e}", path.display()))?;
    lock.lock()
        .map_err(|e| format!("Cannot lock {}: {e}", path.display()))?;
    Ok(lock)
}

/// Update the delivery metadata while preserving the other entries of the bundle.
pub(crate) fn update_delivery(
    dir: &Path,
    id: &str,
    edit: impl FnOnce(&mut Json) -> bool,
) -> Result<Json, String> {
    let path = bundle_path(dir, id)?;
    let _lock = lock_reports(dir)?;
    let mut report = read_json(dir, id)?;
    if !edit(&mut report) {
        return Ok(report);
    }
    let tmp = path.with_extension("zip.tmp");
    let rewrite = || -> Result<(), Box<dyn std::error::Error>> {
        let mut original = ZipArchive::new(std::fs::File::open(&path)?)?;
        let mut zip = ZipWriter::new(std::fs::File::create(&tmp)?);
        for i in 0..original.len() {
            let entry = original.by_index(i)?;
            if entry.name_raw() == REPORT_JSON.as_bytes() {
                let options =
                    SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
                zip.start_file(REPORT_JSON, options)?;
                serde_json::to_writer_pretty(&mut zip, &report)?;
            } else {
                zip.raw_copy_file(entry)?;
            }
        }
        zip.finish()?;
        drop(original);
        std::fs::rename(&tmp, &path)?;
        match std::fs::remove_file(dir.join(format!("{id}.status"))) {
            Ok(()) => (),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
            Err(e) => return Err(e.into()),
        }
        Ok(())
    };
    if let Err(e) = rewrite() {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("Cannot update {}: {e}", path.display()));
    }
    Ok(report)
}

/// Reads entry `name` of the zip at `path`, `None` if it has none.
fn read_entry(path: &Path, name: &str) -> Result<Option<Vec<u8>>, String> {
    let file = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut zip = ZipArchive::new(file).map_err(|e| format!("{}: {e}", path.display()))?;
    let Ok(mut entry) = zip.by_name(name) else {
        return Ok(None);
    };
    let mut out = Vec::new();
    entry
        .read_to_end(&mut out)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(Some(out))
}

/// Entry names of the zip at `path`.
fn entry_names(path: &Path) -> Result<Vec<String>, String> {
    let file = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let zip = ZipArchive::new(file).map_err(|e| format!("{}: {e}", path.display()))?;
    zip.file_names()
        .map(|n| {
            n.map(|n| n.into_owned())
                .map_err(|e| format!("{}: {e}", path.display()))
        })
        .collect()
}

const STATUSES: [&str; 4] = ["open", "done", "sent", "queued"];

/// The status of report `id`: the sidecar if there is one, else `report.json`'s.
fn status_of(dir: &Path, id: &str, report: &Json) -> String {
    std::fs::read_to_string(dir.join(format!("{id}.status")))
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| STATUSES.contains(&s.as_str()))
        .unwrap_or_else(|| report["status"].as_str().unwrap_or("open").to_owned())
}

/// Reports in `dir`, newest first. Damaged bundles are left out; a missing folder is empty.
pub fn list(dir: &Path) -> Vec<ReportSummary> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<ReportSummary> = entries
        .flatten()
        .filter_map(|e| {
            let path = e.path();
            if path.extension()? != "zip" {
                return None;
            }
            let id = path.file_stem()?.to_str()?.to_owned();
            if !valid_id(&id) {
                return None;
            }
            let json = read_entry(&path, REPORT_JSON).ok()??;
            let report: Json = serde_json::from_slice(&json).ok()?;
            let names = entry_names(&path).ok()?;
            Some(ReportSummary {
                kind: report["kind"].as_str().unwrap_or("bug").into(),
                title: report["title"].as_str().unwrap_or("").into(),
                created: report["created"].as_str().unwrap_or("").into(),
                status: status_of(dir, &id, &report),
                sent_url: report["sent"]["url"].as_str().map(str::to_owned),
                has_screenshot: names.iter().any(|n| n == SCREENSHOT),
                has_project: names.iter().any(|n| n == PROJECT || n == LEGACY_PROJECT),
                id,
                path,
            })
        })
        .collect();
    out.sort_by(|a, b| b.created.cmp(&a.created).then_with(|| b.id.cmp(&a.id)));
    out
}

/// A report as `read_report` returns it.
#[derive(Debug, Clone)]
pub struct ReportContent {
    /// `report.json`, with the current status.
    pub report: Json,
    /// `screenshot.png`, if the bundle has one.
    pub screenshot: Option<Vec<u8>>,
    /// The project, extracted next to the bundle (`<id>.novaplot`), if the bundle has one.
    pub project: Option<PathBuf>,
}

/// The `report.json` of report `id` in `dir`, with the current status.
pub fn read_json(dir: &Path, id: &str) -> Result<Json, String> {
    let path = bundle_path(dir, id)?;
    let json = read_entry(&path, REPORT_JSON)?
        .ok_or_else(|| format!("{} has no {REPORT_JSON}.", path.display()))?;
    let mut report: Json = serde_json::from_slice(&json)
        .map_err(|e| format!("{REPORT_JSON} of '{id}' is damaged: {e}"))?;
    if !report.is_object() {
        return Err(format!("{REPORT_JSON} of '{id}' is not an object."));
    }
    report["status"] = json!(status_of(dir, id, &report));
    Ok(report)
}

/// Reads report `id` from `dir`. The project is extracted to `<dir>/<id>.novaplot` (once), so
/// it can be opened as a file.
pub fn read(dir: &Path, id: &str) -> Result<ReportContent, String> {
    let report = read_json(dir, id)?;
    let path = bundle_path(dir, id)?;
    let screenshot = read_entry(&path, SCREENSHOT)?;
    let attachment = match read_entry(&path, PROJECT)? {
        Some(bytes) => Some(bytes),
        None => read_entry(&path, LEGACY_PROJECT)?,
    };
    let project = match attachment {
        Some(bytes) => {
            let out = dir.join(format!("{id}.{}", crate::file::EXTENSION));
            if !out.is_file() {
                std::fs::write(&out, bytes)
                    .map_err(|e| format!("Cannot extract the project to {}: {e}", out.display()))?;
            }
            Some(out)
        }
        None => None,
    };
    Ok(ReportContent {
        report,
        screenshot,
        project,
    })
}

/// Sets a report's listed status in its `<id>.status` sidecar.
pub fn set_status(dir: &Path, id: &str, status: &str) -> Result<(), String> {
    if !STATUSES.contains(&status) {
        return Err(format!(
            "'status' must be 'open', 'done', 'sent' or 'queued', got '{status}'."
        ));
    }
    bundle_path(dir, id)?;
    let _lock = lock_reports(dir)?;
    let path = dir.join(format!("{id}.status"));
    std::fs::write(&path, format!("{status}\n"))
        .map_err(|e| format!("Cannot write {}: {e}", path.display()))
}

/// `text` cut to at most `max` characters, with `…` if it was cut.
fn cut(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        text.to_owned()
    } else {
        let mut s: String = text.chars().take(max.saturating_sub(1)).collect();
        s.push('…');
        s
    }
}

/// The issue body (and "Copy as text") for a `report.json` value and the bundle's file name:
/// description, environment, active window, selection, the last 20 messages and undo steps
/// and a line naming the bundle. At most [`MAX_ISSUE_BODY`] characters: older messages are
/// dropped and then the description is shortened as needed.
pub fn issue_body(report: &Json, file_name: &str) -> String {
    let s = |v: &Json| v.as_str().unwrap_or("").to_owned();
    let doc = |v: &Json| match v["name"].as_str() {
        Some(n) => format!("{n} (#{})", v["index"]),
        None => "none".into(),
    };
    let env = format!(
        "{}- Active window: {}\n- Selection: {}\n- Active graph: {}\n- Active workbook: {}\n",
        environment(report),
        report["active_window"].as_str().unwrap_or("unknown"),
        match report["selection"].as_str() {
            Some("") | None => "nothing".to_owned(),
            Some(x) => cut(x, 200),
        },
        doc(&report["active_graph"]),
        doc(&report["active_workbook"]),
    );
    let messages: Vec<String> = report["messages"]
        .as_array()
        .map(|m| {
            let skip = m.len().saturating_sub(ISSUE_ITEMS);
            m[skip..]
                .iter()
                .map(|x| format!("- [{}] {}", s(&x["level"]), cut(&s(&x["text"]), 300)))
                .collect()
        })
        .unwrap_or_default();
    let undo: Vec<String> = report["history"]["undo"]
        .as_array()
        .map(|u| {
            let skip = u.len().saturating_sub(ISSUE_ITEMS);
            u[skip..]
                .iter()
                .map(|x| format!("- {}", cut(&s(x), 120)))
                .collect()
        })
        .unwrap_or_default();
    let tail = format!(
        "Report bundle: {file_name} — drag it into this issue to attach screenshot and project."
    );
    let lists = |messages: &[String]| {
        let mut out = String::new();
        if !messages.is_empty() {
            out.push_str("\n## Recent messages\n\n");
            out.push_str(&messages.join("\n"));
            out.push('\n');
        }
        if !undo.is_empty() {
            out.push_str("\n## Last undo steps (oldest first)\n\n");
            out.push_str(&undo.join("\n"));
            out.push('\n');
        }
        out
    };
    let mut first = 0;
    let mut rest = format!("\n{env}{}\n{tail}", lists(&messages));
    // Room for the description: drop older messages until at least 500 characters are left.
    while rest.chars().count() + 520 > MAX_ISSUE_BODY && first < messages.len() {
        first += 1;
        rest = format!("\n{env}{}\n{tail}", lists(&messages[first..]));
    }
    issue_description(report, &rest, MAX_ISSUE_BODY)
}

fn environment(report: &Json) -> String {
    let s = |key| report[key].as_str().unwrap_or("");
    format!(
        "## Environment\n\n- Novaplot {} (commit {})\n- {} {}{}\n",
        s("app_version"),
        s("git_commit"),
        s("os"),
        s("arch"),
        report["screen_scale"]
            .as_f64()
            .map_or(String::new(), |x| format!(", screen scale {x}")),
    )
}

/// The public issue body for relay delivery, with the description and environment summary.
pub fn public_issue_body(report: &Json, file_name: &str) -> String {
    let rest = format!(
        "\n{}\nScreenshot and project stay with the reporter (bundle {file_name}).",
        environment(report)
    );
    issue_description(report, &rest, 60_000)
}

fn issue_description(report: &Json, rest: &str, max: usize) -> String {
    let description = report["description"].as_str().unwrap_or("").trim();
    let room = max.saturating_sub(rest.chars().count() + 20);
    let description = if description.chars().count() > room {
        format!(
            "{}\n\n(shortened; the full text is in the report bundle)",
            cut(description, room.saturating_sub(55))
        )
    } else if description.is_empty() {
        "(no description)".to_owned()
    } else {
        description.to_owned()
    };
    let body = format!("## Description\n\n{description}\n{rest}");
    cut(&body, max)
}

/// Percent-encodes `text` for a URL query value (UTF-8, everything but `A–Z a–z 0–9 - _ . ~`).
pub fn url_encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 3);
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// The "new issue" URL on GitHub with title, body and label of a `report.json` value.
pub fn issue_url(report: &Json, file_name: &str) -> String {
    let kind = report["kind"]
        .as_str()
        .and_then(ReportKind::from_key)
        .unwrap_or_default();
    format!(
        "{ISSUES_URL}/issues/new?title={}&body={}&labels={}",
        url_encode(report["title"].as_str().unwrap_or("")),
        url_encode(&issue_body(report, file_name)),
        kind.github_label()
    )
}

/// The text "Copy as text" puts on the clipboard: kind and title, then the issue body.
pub fn issue_text(report: &Json, file_name: &str) -> String {
    let kind = report["kind"]
        .as_str()
        .and_then(ReportKind::from_key)
        .unwrap_or_default();
    format!(
        "{}: {}\n\n{}",
        kind.label(),
        report["title"].as_str().unwrap_or(""),
        issue_body(report, file_name)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Project;
    use std::time::Duration;

    fn temp_dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "novaplot-reports-{name}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    fn at(secs: u64) -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(secs)
    }

    fn input() -> ReportInput {
        ReportInput {
            kind: ReportKind::Bug,
            title: "Axis labels overlap".into(),
            description: "What did you do?\nZoomed in.".into(),
            include_project: true,
            include_history: true,
            screenshot: Some(vec![0x89, b'P', b'N', b'G', 1, 2, 3]),
            messages: vec![
                ("info".into(), "Opened demo".into()),
                ("warning".into(), "Odd".into()),
            ],
            tool_log: vec!["AI (set_properties): 1 change(s)".into()],
            commands: json!([{ "id": "edit.undo", "enabled": false, "disabled_reason": "nothing to undo" }]),
            overview: json!({ "project": "Demo" }),
            active_window: Some("graph:0".into()),
            screen_scale: Some(2.0),
        }
    }

    fn session() -> Session {
        let mut s = Session::new(Project::demo());
        s.active_graph = Some(0);
        s
    }

    /// 2026-11-11 09:30:05 UTC.
    const NOW: u64 = 1_794_389_405;

    #[test]
    fn timestamps_are_utc_and_slugs_are_ascii() {
        assert_eq!(
            timestamps(at(NOW)),
            (
                "2026-11-11-093005".to_owned(),
                "2026-11-11T09:30:05Z".to_owned()
            )
        );
        assert_eq!(slug("Axis labels overlap!"), "axis-labels-overlap");
        assert_eq!(slug("Größe ändern"), "groesse-aendern");
        assert_eq!(slug("???"), "report");
        assert!(slug(&"x".repeat(100)).len() <= 40);
    }

    #[test]
    fn bundle_has_files_and_fields() {
        let dir = temp_dir("bundle");
        let s = session();
        let r = create(&dir, &input(), &s, at(NOW)).unwrap();
        assert_eq!(r.id, "2026-11-11-093005-axis-labels-overlap");
        assert!(r.has_screenshot && r.has_project);
        let names = entry_names(&r.path).unwrap();
        for f in [REPORT_JSON, SCREENSHOT, PROJECT, README] {
            assert!(names.iter().any(|n| n == f), "{f} missing: {names:?}");
        }
        let json: Json =
            serde_json::from_slice(&read_entry(&r.path, REPORT_JSON).unwrap().unwrap()).unwrap();
        assert_eq!(json["id"], r.id);
        let uid = json["uid"].as_str().unwrap();
        assert_eq!(uid.len(), 32);
        assert_eq!(uuid::Uuid::parse_str(uid).unwrap().get_version_num(), 7);
        assert_eq!(json["kind"], "bug");
        assert_eq!(json["title"], "Axis labels overlap");
        assert_eq!(json["created"], "2026-11-11T09:30:05Z");
        assert_eq!(json["status"], "open");
        assert_eq!(json["app_version"], env!("CARGO_PKG_VERSION"));
        assert!(json["git_commit"].is_string());
        assert_eq!(json["os"], std::env::consts::OS);
        assert_eq!(json["screen_scale"], 2.0);
        assert_eq!(json["active_window"], "graph:0");
        assert_eq!(json["active_graph"]["index"], 0);
        assert!(json["selection"].is_string());
        assert_eq!(json["commands"][0]["disabled_reason"], "nothing to undo");
        assert_eq!(json["project"]["project"], "Demo");
        assert_eq!(json["history"]["position"], 0);
        assert!(json["history"]["undo"].is_array());
        assert_eq!(json["messages"][1]["level"], "warning");
        assert_eq!(json["tool_log"][0], "AI (set_properties): 1 change(s)");
        // The project in the bundle opens.
        let c = read(&dir, &r.id).unwrap();
        let p = crate::file::load(&c.project.unwrap()).unwrap();
        assert_eq!(p.graphs.len(), s.project.graphs.len());
        assert_eq!(c.screenshot.unwrap(), input().screenshot.unwrap());
        // Same second, same title: a second bundle gets its own name.
        let r2 = create(&dir, &input(), &s, at(NOW)).unwrap();
        assert_eq!(r2.id, format!("{}-2", r.id));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn unchecked_parts_are_left_out() {
        let dir = temp_dir("unchecked");
        let mut i = input();
        i.include_project = false;
        i.include_history = false;
        i.screenshot = None;
        let r = create(&dir, &i, &session(), at(NOW)).unwrap();
        assert!(!r.has_screenshot && !r.has_project);
        let names = entry_names(&r.path).unwrap();
        assert_eq!(names.len(), 2, "{names:?}");
        let c = read(&dir, &r.id).unwrap();
        assert!(c.screenshot.is_none() && c.project.is_none());
        assert!(c.report.get("history").is_none());
        assert!(c.report.get("messages").is_none());
        assert_eq!(c.report["files"]["project"], false);
        assert!(create(&dir, &ReportInput::default(), &session(), at(NOW)).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn delivery_updates_preserve_the_bundle_attachments() {
        use crate::report_send::{mark_queued, mark_sent};

        let dir = temp_dir("delivery");
        let r = create(&dir, &input(), &session(), at(NOW)).unwrap();
        let project = read_entry(&r.path, PROJECT).unwrap().unwrap();
        set_status(&dir, &r.id, "done").unwrap();
        mark_queued(&dir, &r.id).unwrap();
        let report = read_json(&dir, &r.id).unwrap();
        assert_eq!(report["status"], "queued");
        assert_eq!(report["queued"], true);
        let url = "https://github.com/d-seidler/Novaplot/issues/12";
        mark_sent(&dir, &r.id, url, 12, at(NOW)).unwrap();
        mark_queued(&dir, &r.id).unwrap();
        let json = read_entry(&r.path, REPORT_JSON).unwrap().unwrap();
        let sent: Json = serde_json::from_slice(&json).unwrap();
        assert_eq!(sent["status"], "sent");
        assert_eq!(
            sent["sent"],
            json!({ "url": url, "number": 12, "at": "2026-11-11T09:30:05Z" })
        );
        assert!(sent.get("queued").is_none());
        assert_eq!(list(&dir)[0].to_json()["sent"]["url"], url);
        assert_eq!(read_entry(&r.path, PROJECT).unwrap().unwrap(), project);
        assert_eq!(read_entry(&r.path, SCREENSHOT).unwrap(), input().screenshot);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn project_left_out_above_the_size_limit() {
        let dir = temp_dir("limit");
        let r = create_limited(&dir, &input(), &session(), at(NOW), 1000).unwrap();
        assert!(!r.has_project && r.has_screenshot);
        let c = read(&dir, &r.id).unwrap();
        assert!(c.project.is_none());
        let note = c.report["project_omitted"].as_str().unwrap();
        assert!(note.contains("left out"), "{note}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn listing_is_newest_first_and_status_round_trips() {
        let dir = temp_dir("list");
        assert!(list(&dir).is_empty());
        let s = session();
        let mut i = input();
        i.title = "older".into();
        let old = create(&dir, &i, &s, at(NOW - 86_400)).unwrap();
        i.title = "newest".into();
        i.kind = ReportKind::Feature;
        i.include_project = false;
        let new = create(&dir, &i, &s, at(NOW + 60)).unwrap();
        i.title = "middle".into();
        let mid = create(&dir, &i, &s, at(NOW)).unwrap();
        // Unrelated files are ignored.
        std::fs::write(dir.join("notes.txt"), "x").unwrap();
        std::fs::write(dir.join("broken.zip"), "not a zip").unwrap();
        let l = list(&dir);
        let ids: Vec<&str> = l.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(ids, [&new.id, &mid.id, &old.id]);
        assert_eq!(l[0].kind, "feature");
        assert!(!l[0].has_project && l[2].has_project);
        assert!(l.iter().all(|r| r.status == "open"));

        set_status(&dir, &mid.id, "done").unwrap();
        assert_eq!(list(&dir)[1].status, "done");
        assert_eq!(read(&dir, &mid.id).unwrap().report["status"], "done");
        set_status(&dir, &mid.id, "open").unwrap();
        assert_eq!(list(&dir)[1].status, "open");
        assert!(set_status(&dir, &mid.id, "closed").is_err());
        assert!(set_status(&dir, "nope", "done").is_err());
        assert!(set_status(&dir, "../x", "done").is_err());
        assert!(read(&dir, "../../etc/passwd").is_err());

        // The project is extracted next to the bundle and loads.
        let c = read(&dir, &old.id).unwrap();
        let p = c.project.unwrap();
        assert_eq!(p, dir.join(format!("{}.novaplot", old.id)));
        assert!(crate::file::load(&p).is_ok());
        assert_eq!(list(&dir).len(), 3);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn issue_body_stays_short() {
        let dir = temp_dir("issue");
        let mut s = session();
        for k in 0..40 {
            s.transact(&format!("Step {k} {}", "y".repeat(300)), None, |s| {
                s.project.name = format!("P{k}");
                Ok(())
            })
            .unwrap();
        }
        let mut i = input();
        i.description = "Long ".repeat(3000);
        i.messages = (0..300)
            .map(|k| {
                (
                    "info".to_owned(),
                    format!("Message {k} {}", "x".repeat(1000)),
                )
            })
            .collect();
        let r = create(&dir, &i, &s, at(NOW)).unwrap();
        let report = read(&dir, &r.id).unwrap().report;
        assert_eq!(report["messages"].as_array().unwrap().len(), MAX_MESSAGES);
        let body = issue_body(&report, "a.zip");
        assert!(body.chars().count() <= MAX_ISSUE_BODY, "{}", body.len());
        assert!(body.starts_with("## Description\n\nLong Long"));
        assert!(body.contains("shortened"));
        assert!(body.contains("Message 299"));
        assert!(!body.contains("Message 279 "));
        assert!(body.contains("## Environment"));
        assert!(body.ends_with(
            "Report bundle: a.zip — drag it into this issue to attach screenshot and project."
        ));

        // A short report is not cut.
        let r = create(&dir, &input(), &session(), at(NOW)).unwrap();
        let report = read(&dir, &r.id).unwrap().report;
        let body = issue_body(&report, "b.zip");
        assert!(body.contains("What did you do?\nZoomed in."));
        assert!(body.contains("- [warning] Odd"));
        assert!(body.contains("- Active window: graph:0"));
        assert!(!body.contains("shortened"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn urls_are_escaped() {
        assert_eq!(url_encode("a&b#c\nd"), "a%26b%23c%0Ad");
        assert_eq!(url_encode("Größe ü"), "Gr%C3%B6%C3%9Fe%20%C3%BC");
        assert_eq!(url_encode("a+b=c?/"), "a%2Bb%3Dc%3F%2F");
        let report = json!({
            "kind": "feature", "title": "Fit & plot #2", "description": "Zeile 1\nÄnderung",
        });
        let url = issue_url(&report, "r.zip");
        assert!(url.starts_with(concat!(
            "https://github.com/d-seidler/Novaplot/issues/new?",
            "title=Fit%20%26%20plot%20%232&body="
        )));
        assert!(url.ends_with("&labels=enhancement"));
        assert!(url.contains("Zeile%201%0A%C3%84nderung"));
        // Only the three parameters are separated by '&'; nothing else is unescaped.
        assert_eq!(url.matches('&').count(), 2);
        assert!(!url.contains('#') && !url.contains('\n') && !url.contains(' '));
        let bug = json!({ "kind": "bug", "title": "x" });
        assert!(issue_url(&bug, "r.zip").ends_with("labels=bug"));
        assert!(issue_text(&bug, "r.zip").starts_with("Bug: x\n\n## Description"));
    }
}
