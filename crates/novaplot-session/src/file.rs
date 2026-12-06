//! Project files (`.novaplot`, `docs/ARCHITECTURE.md` §2.5).
//!
//! A project file is a zip container:
//!
//! ```text
//! manifest.json              format id and version, names, metadata, column headers and
//!                            formulas, masks, all graphs (serde JSON, readable and diffable)
//! data/b<book>c<column>.arrow  one Arrow IPC file per column, LZ4 compressed
//! ```
//!
//! The manifest carries a format version. Files written by older versions are upgraded by
//! [`migrate`] step by step; files from newer versions are refused with a clear message instead
//! of being misread. Saving writes a temporary file next to the target and renames it, so a
//! failed save never destroys the previous file.

use std::io::{BufReader, BufWriter, Cursor, Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use arrow_array::{ArrayRef, RecordBatch};
use arrow_ipc::CompressionType;
use arrow_ipc::reader::FileReader;
use arrow_ipc::writer::{FileWriter, IpcWriteOptions};
use arrow_schema::{Field, Schema};
use novaplot_data::{Column, ColumnMeta};
use novaplot_plot::Graph;
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::PlotGrouping;
use crate::project::{Project, Workbook};
use crate::user_functions::UserFunctionEntry;

/// File name extension of project files (without the dot).
pub const EXTENSION: &str = "novaplot";

const LEGACY_EXTENSION: &str = "uniplot";

/// Extensions recognized when opening a project.
pub const OPEN_EXTENSIONS: &[&str] = &[EXTENSION, LEGACY_EXTENSION];

/// Whether a path names a current or legacy project file.
pub fn is_project_path(path: &Path) -> bool {
    path.extension().is_some_and(|ext| {
        OPEN_EXTENSIONS
            .iter()
            .any(|name| ext.eq_ignore_ascii_case(name))
    })
}

/// The destination for Save, replacing a legacy suffix or adding a missing one.
pub fn save_path(path: &Path) -> PathBuf {
    if is_project_path(path) {
        if path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case(LEGACY_EXTENSION))
        {
            return path.with_extension(EXTENSION);
        }
        return path.to_owned();
    }
    let mut name = path.as_os_str().to_owned();
    name.push(".");
    name.push(EXTENSION);
    name.into()
}

/// Format version written by this build.
pub const FORMAT_VERSION: u32 = 9;

/// Format identifier in the manifest.
const FORMAT_ID: &str = "novaplot-project";

const MANIFEST: &str = "manifest.json";

/// Reading or writing a project file failed.
#[derive(Debug, thiserror::Error)]
pub enum FileError {
    /// The file could not be read or written.
    #[error("{0}")]
    Io(#[from] std::io::Error),
    /// The zip container is damaged.
    #[error("the file is damaged or not a Novaplot project ({0})")]
    Zip(#[from] zip::result::ZipError),
    /// The manifest is not valid.
    #[error("the project description is damaged ({0})")]
    Manifest(#[from] serde_json::Error),
    /// Column data could not be encoded or decoded.
    #[error("column data is damaged ({0})")]
    Data(String),
    /// Not a project file, or a version this build cannot read.
    #[error("{0}")]
    Format(String),
}

#[derive(Debug, Serialize, Deserialize)]
struct Manifest {
    format: String,
    version: u32,
    /// Novaplot version that wrote the file (informational).
    app_version: String,
    name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    project_id: Option<String>,
    workbooks: Vec<BookEntry>,
    graphs: Vec<Graph>,
    /// Groupings of grouped plots (no format change: older files have none, older builds
    /// ignore them).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    groupings: Vec<PlotGrouping>,
    /// User-defined fit functions (no format change, like `groupings`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    user_functions: Vec<UserFunctionEntry>,
    /// Records of analysis results (format 2; older files have none).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    operations: Vec<crate::operations::OperationRecord>,
    /// Named graph styles (F-11).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    styles: Vec<novaplot_core::style::Style>,
    /// Folders kept without documents (no format change, like `groupings`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    folders: Vec<String>,
    /// Notes (format 5).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    notes: Vec<crate::Note>,
}

#[derive(Debug, Serialize, Deserialize)]
struct BookEntry {
    name: String,
    /// Sheet name of a workbook's first sheet (further sheets carry it in `name`).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    sheet: String,
    #[serde(default)]
    metadata: Vec<(String, String)>,
    /// Id and folder of the sheet (format 2).
    #[serde(default, skip_serializing_if = "novaplot_core::DocInfo::is_empty")]
    doc: novaplot_core::DocInfo,
    /// Row filters and frozen panes (format 3).
    #[serde(default, skip_serializing_if = "novaplot_data::SheetView::is_default")]
    view: novaplot_data::SheetView,
    columns: Vec<ColumnEntry>,
}

#[derive(Debug, Serialize, Deserialize)]
struct ColumnEntry {
    meta: ColumnMeta,
    /// Path of the Arrow IPC file inside the container.
    data: String,
    /// Masked rows as half-open ranges `[start, end)`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    masked: Vec<(usize, usize)>,
}

/// Saves `project` to `path`. The previous file is replaced only after the new one was
/// written completely.
///
/// The file is written as it is encoded (never held in memory as a whole), and columns are
/// encoded on several threads.
pub fn save(project: &Project, path: &Path) -> Result<(), FileError> {
    save_identified(project, path, None)
}

pub(crate) fn save_identified(
    project: &Project,
    path: &Path,
    project_id: Option<&str>,
) -> Result<(), FileError> {
    let dir = path.parent().filter(|d| !d.as_os_str().is_empty());
    let tmp = path.with_extension(format!("{EXTENSION}.tmp"));
    if let Some(d) = dir {
        std::fs::create_dir_all(d)?;
    }
    // On disk before the rename: a crash or power loss right after it must not leave an
    // empty or partial file in place of the previous one.
    let written = std::fs::File::create(&tmp)
        .map_err(FileError::from)
        .and_then(|f| {
            let mut w = BufWriter::with_capacity(1 << 20, f);
            write_to(project, project_id, &mut w)?;
            let f = w.into_inner().map_err(|e| e.into_error())?;
            Ok(f.sync_all()?)
        });
    if let Err(e) = written {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    std::fs::rename(&tmp, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })?;
    Ok(())
}

/// Loads a project from `path`. The file is read entry by entry, not as a whole.
///
/// Strict: any damaged part is an error (see [`load_salvaged`] to open what can be read).
pub fn load(path: &Path) -> Result<Project, FileError> {
    strict(load_salvaged(path)?)
}

/// A project read by [`load_salvaged`] or [`from_bytes_salvaged`], with what was lost.
#[derive(Debug)]
pub struct Loaded {
    /// Everything that could be read.
    pub project: Project,
    /// One sentence per part of a damaged file that could not be read and is missing from
    /// [`project`](Self::project) (a column's data is left empty, other parts are left
    /// out). Empty for a sound file.
    pub warnings: Vec<String>,
    /// Sentences about a file that was read completely but needs attention: settings this
    /// build does not know (they are lost when the project is saved again), or a writer newer
    /// than this build. Each ends with [`UPDATE`]. Unlike `warnings`, they do not make the
    /// strict [`load`] fail.
    pub notices: Vec<String>,
}

/// The sentence that ends every [`Loaded::notices`] entry, so messages built from them can
/// be recognised as warnings.
pub const UPDATE: &str = "Update Novaplot.";

/// Keys of the manifest that this build reads but does not write back on purpose (paths
/// like those [`unknown_fields`] reports, `[*]` for any list index). None at
/// present: add one here, with a comment, when a format change drops a setting on purpose.
const DROPPED_ON_PURPOSE: &[&str] = &[];

/// How many unknown settings the notice names.
const SHOWN_UNKNOWN: usize = 10;

/// Loads a project from `path` and keeps what can be read of a damaged file: workbooks,
/// columns, graphs and the other parts that cannot be read are reported in
/// [`Loaded::warnings`] instead of failing the whole load. Errors only when nothing can be
/// read (no zip container, no readable manifest, unknown format or version).
pub fn load_salvaged(path: &Path) -> Result<Loaded, FileError> {
    load_identified(path).map(|(loaded, _)| loaded)
}

pub(crate) fn load_identified(path: &Path) -> Result<(Loaded, Option<String>), FileError> {
    let file = std::fs::File::open(path)?;
    read_from(BufReader::with_capacity(1 << 16, file))
}

/// The start of the sentence [`load_salvaged`] callers add before the list of lost parts, so
/// messages built from it can be recognised as warnings.
pub const LOST_PARTS: &str = "Parts of the file are damaged and were not loaded:";

/// The project of a sound file; the lost parts of a damaged one as an error.
fn strict(loaded: Loaded) -> Result<Project, FileError> {
    if loaded.warnings.is_empty() {
        Ok(loaded.project)
    } else {
        Err(FileError::Data(loaded.warnings.join(" ")))
    }
}

/// Encodes `project` as the bytes of a project file.
pub fn to_bytes(project: &Project) -> Result<Vec<u8>, FileError> {
    let mut out = Cursor::new(Vec::new());
    write_to(project, None, &mut out)?;
    Ok(out.into_inner())
}

/// The JSON manifest written to a project file. Column values are stored separately as Arrow.
pub fn manifest_json(project: &Project) -> serde_json::Result<Json> {
    serde_json::to_value(manifest_of(project, None))
}

/// The manifest that describes `project` (written by [`write_to`], and compared with the
/// file's own manifest on load to find settings this build does not know).
fn manifest_of(project: &Project, project_id: Option<&str>) -> Manifest {
    let mut workbooks = Vec::with_capacity(project.workbooks.len());
    for (b, wb) in project.workbooks.iter().enumerate() {
        let columns: Vec<ColumnEntry> = wb
            .columns
            .iter()
            .enumerate()
            .map(|(c, col)| ColumnEntry {
                meta: col.meta.clone(),
                data: format!("data/b{b}c{c}.arrow"),
                masked: masked_ranges(col),
            })
            .collect();
        workbooks.push(BookEntry {
            name: wb.name.clone(),
            sheet: wb.sheet.clone(),
            metadata: wb.metadata.clone(),
            doc: wb.doc.clone(),
            view: wb.view.clone(),
            columns,
        });
    }
    Manifest {
        format: FORMAT_ID.into(),
        version: FORMAT_VERSION,
        app_version: env!("CARGO_PKG_VERSION").into(),
        name: project.name.clone(),
        project_id: project_id.map(str::to_owned),
        workbooks,
        graphs: project.graphs.iter().cloned().collect(),
        groupings: project.groupings.to_vec(),
        user_functions: project.user_functions.iter().map(Into::into).collect(),
        operations: project.operations.to_vec(),
        styles: project.styles.to_vec(),
        folders: project.kept_folders.to_vec(),
        notes: project.notes.iter().cloned().collect(),
    }
}

/// Writes `project` as a project file to `out`.
fn write_to<W: Write + Seek>(
    project: &Project,
    project_id: Option<&str>,
    out: W,
) -> Result<(), FileError> {
    let mut zip = ZipWriter::new(out);
    let deflated = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .last_modified_time(zip::DateTime::default());
    // Arrow data is already LZ4 compressed.
    let stored = deflated.compression_method(CompressionMethod::Stored);
    let manifest = manifest_of(project, project_id);
    // JSON has no NaN or infinity (they are written as `null`): a graph setting with such a
    // value would make the file unreadable, so refuse to write it instead. Only the graphs
    // are checked (the column part can be long and has no such values).
    for g in &project.graphs {
        if let Err(e) = serde_json::to_value(g).and_then(Graph::deserialize) {
            return Err(FileError::Format(format!(
                "graph {} has a setting that is not a finite number and cannot be saved ({e})",
                g.name
            )));
        }
    }
    let json = serde_json::to_vec_pretty(&manifest)?;
    let mut data: Vec<(&str, &Column)> = Vec::new();
    for (wb, entry) in project.workbooks.iter().zip(&manifest.workbooks) {
        data.extend(
            entry
                .columns
                .iter()
                .map(|e| e.data.as_str())
                .zip(&wb.columns),
        );
    }
    // Encoded in parallel, a few columns at a time (bounds the memory held in buffers), and
    // written in order.
    for batch in data.chunks(threads()) {
        let encoded = parallel_map(batch, |(_, col)| column_to_ipc(col));
        for ((name, _), bytes) in batch.iter().zip(encoded) {
            zip.start_file(*name, stored)?;
            zip.write_all(&bytes?)?;
        }
    }
    zip.start_file(MANIFEST, deflated)?;
    zip.write_all(&json)?;
    zip.finish()?.flush()?;
    Ok(())
}

/// Number of threads used to encode or decode columns.
fn threads() -> usize {
    std::thread::available_parallelism().map_or(1, |n| n.get().min(8))
}

/// `f` applied to every item, on one thread per item (the items of a batch).
fn parallel_map<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    if items.len() < 2 {
        return items.iter().map(f).collect();
    }
    std::thread::scope(|s| {
        let f = &f;
        let handles: Vec<_> = items.iter().map(|x| s.spawn(move || f(x))).collect();
        handles
            .into_iter()
            .map(|h| h.join().unwrap_or_else(|e| std::panic::resume_unwind(e)))
            .collect()
    })
}

/// Decodes a project file. Strict like [`load`].
pub fn from_bytes(bytes: &[u8]) -> Result<Project, FileError> {
    strict(from_bytes_salvaged(bytes)?)
}

/// Decodes a project file and keeps what can be read of a damaged one, like
/// [`load_salvaged`].
pub fn from_bytes_salvaged(bytes: &[u8]) -> Result<Loaded, FileError> {
    read_from(Cursor::new(bytes)).map(|(loaded, _)| loaded)
}

/// Most bytes read for the manifest; a larger one is refused (a damaged size or a
/// decompression bomb).
const MAX_MANIFEST: u64 = 1 << 30;

/// Reads a project file from `input`, leaving out the parts that cannot be read.
fn read_from<R: Read + Seek>(input: R) -> Result<(Loaded, Option<String>), FileError> {
    let mut zip = ZipArchive::new(input)?;
    // Parsing from a slice is much faster than from a reader (long mask lists).
    let raw: Json = match zip.by_name(MANIFEST) {
        Ok(f) => {
            let mut json = Vec::new();
            f.take(MAX_MANIFEST + 1).read_to_end(&mut json)?;
            if json.len() as u64 > MAX_MANIFEST {
                return Err(FileError::Format(format!(
                    "the project description is larger than {} MB; the file is damaged",
                    MAX_MANIFEST >> 20
                )));
            }
            serde_json::from_slice(&json)?
        }
        Err(zip::result::ZipError::FileNotFound) => {
            return Err(FileError::Format(
                "this is not a Novaplot project (no manifest.json)".into(),
            ));
        }
        Err(e) => return Err(e.into()),
    };
    let mut raw = migrate(raw)?;
    // Kept to find the settings this build does not know (see `unknown_fields`).
    let original = raw.clone();
    let mut warnings = Vec::new();
    let manifest = salvage_manifest(&mut raw, &mut warnings);

    let mut workbooks = Vec::with_capacity(manifest.workbooks.len());
    for entry in manifest.workbooks {
        let mut columns = Vec::with_capacity(entry.columns.len());
        // Read in order, decoded in parallel a few columns at a time.
        let mut entries = entry.columns.into_iter().peekable();
        while entries.peek().is_some() {
            let batch: Vec<_> = entries
                .by_ref()
                .take(threads())
                .map(|c| (read_entry(&mut zip, &c.data), c))
                .collect();
            for (decoded, (_, c)) in parallel_map(&batch, |(bytes, c)| {
                let bytes = bytes.as_ref().map_err(ToString::to_string)?;
                // The Arrow reader may panic on damaged data instead of returning an error.
                let decoded = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    column_from_ipc(bytes, c.meta.clone())
                }))
                .unwrap_or_else(|_| Err("the Arrow data is damaged".into()));
                let mut col = decoded.map_err(|e| format!("column data is damaged ({e})"))?;
                for &(start, end) in &c.masked {
                    col.set_masked_range(start..end, true);
                }
                Ok::<_, String>(col)
            })
            .into_iter()
            .zip(&batch)
            {
                columns.push(decoded.unwrap_or_else(|e| {
                    warnings.push(format!(
                        "The values of column '{}' of workbook '{}' are missing ({}: {e}).",
                        c.meta.display_name(),
                        entry.name,
                        c.data
                    ));
                    Column::from_f64(Vec::new()).with_meta(c.meta.clone())
                }));
            }
        }
        workbooks.push(Workbook {
            view: entry.view,
            doc: entry.doc,
            name: entry.name,
            columns,
            metadata: entry.metadata,
            sheet: entry.sheet,
        });
    }
    let mut graphs = manifest.graphs;
    for g in &mut graphs {
        // Every graph has at least one layer (the views and edits rely on it).
        if g.layers.is_empty() {
            g.layers = Graph::default().layers;
        }
    }
    let mut project = Project {
        name: manifest.name,
        workbooks: workbooks.into(),
        graphs: graphs.into(),
        groupings: manifest.groupings.into(),
        user_functions: manifest
            .user_functions
            .into_iter()
            .map(Into::into)
            .collect(),
        operations: manifest.operations.into(),
        styles: manifest.styles.into(),
        kept_folders: manifest.folders.into(),
        notes: manifest.notes.into(),
    };
    let saved_by = original
        .get("app_version")
        .and_then(Json::as_str)
        .filter(|v| !v.is_empty())
        .unwrap_or("an unknown version")
        .to_owned();
    let mut notices = Vec::new();
    let project_id = manifest.project_id;
    // Of a damaged file, the lost parts are reported already (and list positions shift).
    if warnings.is_empty() {
        let known = manifest_of(&project, project_id.as_deref());
        let unknown = unknown_fields(&original, &serde_json::to_value(known)?);
        if !unknown.is_empty() {
            notices.push(unknown_notice(&unknown, &saved_by));
        }
    }
    if is_newer(&saved_by, env!("CARGO_PKG_VERSION")) {
        notices.push(format!(
            "This project was saved by a newer Novaplot ({saved_by}) than this one ({}). {UPDATE}",
            env!("CARGO_PKG_VERSION")
        ));
    }
    normalize_line_ends(&mut project);
    // Ids come from the file (format 1 files get them in `v1_to_v2`); a session gives ids
    // to documents that have none when it opens the project.
    crate::fitting::migrate_fit_sheets(&mut project);
    Ok((
        Loaded {
            project,
            warnings,
            notices,
        },
        project_id,
    ))
}

/// The notice about the settings `unknown` (paths from [`unknown_fields`]) of a file saved by
/// `saved_by`.
fn unknown_notice(unknown: &[String], saved_by: &str) -> String {
    let mut shown = unknown[..unknown.len().min(SHOWN_UNKNOWN)].join(", ");
    if unknown.len() > SHOWN_UNKNOWN {
        shown.push_str(&format!(", … ({} in all)", unknown.len()));
    }
    format!(
        "This project contains settings this Novaplot version does not know (saved by {saved_by}): {shown}. They will be lost if you save. {UPDATE}"
    )
}

/// The paths of the values in `file` (a manifest as read) that are missing from `known` (the
/// manifest this build writes for what it loaded), e.g. `graphs[0].layers[1].glow`: settings
/// of a newer build that this one does not know and would drop. Values that carry nothing
/// (`null`, `false`, `0`, `""`, `[]`, `{}`) are left out (older builds wrote some defaults
/// that newer ones omit), and so are [`DROPPED_ON_PURPOSE`] keys.
fn unknown_fields(file: &Json, known: &Json) -> Vec<String> {
    let mut out = Vec::new();
    unknown_in(file, known, &mut String::new(), &mut out);
    out
}

fn unknown_in(file: &Json, known: &Json, path: &mut String, out: &mut Vec<String>) {
    match (file, known) {
        (Json::Object(f), Json::Object(k)) => {
            for (key, value) in f {
                let len = path.len();
                if !path.is_empty() {
                    path.push('.');
                }
                path.push_str(key);
                match k.get(key) {
                    Some(kv) => unknown_in(value, kv, path, out),
                    None if !is_empty_value(value) && !dropped_on_purpose(path) => {
                        out.push(path.clone());
                    }
                    None => {}
                }
                path.truncate(len);
            }
        }
        (Json::Array(f), Json::Array(k)) => {
            for (i, (fv, kv)) in f.iter().zip(k).enumerate() {
                let len = path.len();
                path.push_str(&format!("[{i}]"));
                unknown_in(fv, kv, path, out);
                path.truncate(len);
            }
        }
        _ => {}
    }
}

/// True for a JSON value that carries no setting.
fn is_empty_value(v: &Json) -> bool {
    match v {
        Json::Null => true,
        Json::Bool(b) => !b,
        Json::Number(n) => n.as_f64() == Some(0.0),
        Json::String(s) => s.is_empty(),
        Json::Array(a) => a.is_empty(),
        Json::Object(o) => o.is_empty(),
    }
}

/// True if `path` matches a [`DROPPED_ON_PURPOSE`] pattern.
fn dropped_on_purpose(path: &str) -> bool {
    let generic: String = {
        // List indices become `[*]`.
        let mut g = String::with_capacity(path.len());
        let mut in_index = false;
        for c in path.chars() {
            match c {
                '[' => {
                    in_index = true;
                    g.push_str("[*");
                }
                ']' => {
                    in_index = false;
                    g.push(']');
                }
                _ if in_index => {}
                c => g.push(c),
            }
        }
        g
    };
    DROPPED_ON_PURPOSE.contains(&generic.as_str())
}

/// True if version `a` (`x.y.z`, a pre-release suffix ignored) is newer than `b`. Versions
/// that cannot be read are never newer.
fn is_newer(a: &str, b: &str) -> bool {
    fn parse(v: &str) -> Option<[u64; 3]> {
        let core = v.trim().trim_start_matches('v');
        let core = core.split(['-', '+']).next()?;
        let mut parts = core.split('.').map(|p| p.parse::<u64>().ok());
        let out = [
            parts.next()??,
            parts.next().flatten()?,
            parts.next().flatten()?,
        ];
        parts.next().is_none().then_some(out)
    }
    matches!((parse(a), parse(b)), (Some(a), Some(b)) if a > b)
}

/// Windows line ends (CRLF) become LF in the texts a user writes: note texts, column formulas
/// and the formulas of user fit functions. Nothing else is changed (no Unicode
/// normalisation).
fn normalize_line_ends(project: &mut Project) {
    fn lf(text: &mut String) {
        if text.contains('\r') {
            *text = text.replace("\r\n", "\n");
        }
    }
    for note in &mut project.notes {
        lf(&mut note.text);
    }
    for col in project.workbooks.iter_mut().flat_map(|w| &mut w.columns) {
        if let Some(f) = &mut col.meta.formula {
            lf(f);
        }
    }
    for f in &mut project.user_functions {
        lf(&mut f.formula);
    }
}

/// The manifest read part by part from a migrated manifest: a workbook, column, graph or
/// other list item that cannot be read is left out with a sentence in `warnings`.
fn salvage_manifest(raw: &mut Json, warnings: &mut Vec<String>) -> Manifest {
    let mut take = |key: &str| raw.get_mut(key).map(Json::take);
    let text = |v: Option<Json>| v.and_then(|v| v.as_str().map(str::to_owned));
    let (name, app_version) = (text(take("name")), text(take("app_version")));
    let project_id = text(take("project_id"))
        .filter(|id| id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit()));
    let workbooks = take("workbooks");
    let graphs = take("graphs");
    let groupings = take("groupings");
    let user_functions = take("user_functions");
    let operations = take("operations");
    let styles = take("styles");
    let folders = take("folders");
    let notes = take("notes");
    let books: Vec<Json> = items(workbooks, "workbooks", warnings);
    Manifest {
        format: FORMAT_ID.into(),
        version: FORMAT_VERSION,
        app_version: app_version.unwrap_or_default(),
        name: name.unwrap_or_default(),
        project_id,
        workbooks: books
            .into_iter()
            .enumerate()
            .filter_map(|(i, b)| salvage_book(i, b, warnings))
            .collect(),
        graphs: items(graphs, "graph", warnings),
        groupings: items(groupings, "plot grouping", warnings),
        user_functions: items(user_functions, "user function", warnings),
        operations: items(operations, "operation record", warnings),
        styles: items(styles, "style", warnings),
        folders: items(folders, "folder", warnings),
        notes: items(notes, "note", warnings),
    }
}

/// A workbook entry with the columns that can be read; `None` (and a warning) if the entry
/// itself cannot be read.
fn salvage_book(index: usize, mut raw: Json, warnings: &mut Vec<String>) -> Option<BookEntry> {
    let what = format!("Workbook {} ({})", index + 1, item_name(&raw));
    let Some(object) = raw.as_object_mut() else {
        warnings.push(format!("{what} could not be read and is missing."));
        return None;
    };
    let columns = object.insert("columns".into(), Json::Array(Vec::new()));
    let mut book: BookEntry = match serde_json::from_value(raw) {
        Ok(b) => b,
        Err(e) => {
            warnings.push(format!("{what} could not be read and is missing ({e})."));
            return None;
        }
    };
    let label = format!("column of workbook '{}'", book.name);
    book.columns = items(columns, &label, warnings);
    Some(book)
}

/// The items of a list in the manifest that can be read; each other one gives a warning
/// with `what` and its position (and name, if it has one). A missing list is empty.
fn items<T: serde::de::DeserializeOwned>(
    list: Option<Json>,
    what: &str,
    warnings: &mut Vec<String>,
) -> Vec<T> {
    let list = match list {
        None | Some(Json::Null) => return Vec::new(),
        Some(Json::Array(list)) => list,
        Some(_) => {
            warnings.push(format!(
                "The list of {what}s could not be read and is missing."
            ));
            return Vec::new();
        }
    };
    list.into_iter()
        .enumerate()
        .filter_map(|(i, item)| {
            let name = item_name(&item);
            serde_json::from_value(item)
                .map_err(|e| {
                    let mut what = what.to_owned();
                    if let Some(first) = what.get(..1) {
                        what.replace_range(..1, &first.to_uppercase());
                    }
                    warnings.push(format!(
                        "{what} {} ({name}) could not be read and is missing ({e}).",
                        i + 1
                    ));
                })
                .ok()
        })
        .collect()
}

/// The name of a manifest item for a warning: its `name` or `meta.long_name`, else
/// "no name".
fn item_name(item: &Json) -> String {
    let name = item
        .get("name")
        .or_else(|| item.pointer("/meta/long_name"))
        .and_then(Json::as_str)
        .filter(|n| !n.is_empty());
    name.map_or_else(|| "no name".to_owned(), |n| format!("'{n}'"))
}

/// A file path stored in a project (e.g. the `file` an imported sheet came from) as a path of
/// this computer. The project may come from another OS: on Windows both `/` and `\` separate
/// already; elsewhere a path written on Windows (`C:\data\a.csv`, `\\server\share\a.csv`, or
/// one with `\` and no `/`) is split on `\` as well.
pub fn stored_path(stored: &str) -> std::path::PathBuf {
    let windows_style = stored.as_bytes().get(1) == Some(&b':')
        || stored.starts_with("\\\\")
        || (stored.contains('\\') && !stored.contains('/'));
    if cfg!(windows) || !windows_style {
        return stored.into();
    }
    stored
        .split(['\\', '/'])
        .filter(|part| !part.is_empty())
        .collect()
}

/// The source file `stored` (a path saved in a project, see [`stored_path`]) on this
/// computer: the path itself if it exists, else a file of the same name next to the project
/// file `project` (projects are often moved together with their data). An error says that the
/// source is not available; nothing that re-reads a source may assume that it is.
pub fn locate_source(stored: &str, project: Option<&Path>) -> Result<std::path::PathBuf, String> {
    let path = stored_path(stored);
    if path.is_file() {
        return Ok(path);
    }
    let beside = project
        .and_then(Path::parent)
        .zip(path.file_name())
        .map(|(dir, name)| dir.join(name));
    if let Some(p) = beside.as_deref().filter(|p| p.is_file()) {
        return Ok(p.to_owned());
    }
    if let Some(p) = equivalent_path(&path)
        .filter(|p| p.is_file())
        .or_else(|| equivalent_path(beside.as_deref()?).filter(|p| p.is_file()))
    {
        return Ok(p);
    }
    Err(format!(
        "The source file {stored} is not available on this computer (not found there or next to the project file)."
    ))
}

/// Resolves an NFC-equivalent spelling, provided each changed component is unambiguous.
pub(crate) fn equivalent_path(path: &Path) -> Option<std::path::PathBuf> {
    let mut missing = Vec::new();
    let mut anchor = path;
    while !anchor.as_os_str().is_empty() && !anchor.exists() {
        missing.push(anchor.file_name()?);
        anchor = anchor.parent()?;
    }
    let mut resolved = anchor.to_owned();
    for name in missing.into_iter().rev() {
        let exact = resolved.join(name);
        if exact.exists() {
            resolved = exact;
            continue;
        }
        let name = name.to_str()?;
        let dir = if resolved.as_os_str().is_empty() {
            Path::new(".")
        } else {
            &resolved
        };
        let mut matching = std::fs::read_dir(dir)
            .ok()?
            .filter_map(Result::ok)
            .map(|entry| entry.file_name())
            .filter(|s| {
                s.to_str()
                    .is_some_and(|s| crate::project::same_name(s, name))
            });
        let first = matching.next()?;
        if matching.next().is_some() {
            return None;
        }
        resolved.push(first);
    }
    Some(resolved)
}

/// Migration steps: `MIGRATIONS[n - 1]` turns a format `n` manifest into format `n + 1`.
const MIGRATIONS: &[Migration] = &[
    v1_to_v2, v2_to_v3, v3_to_v4, v4_to_v5, v5_to_v6, v6_to_v7, v7_to_v8, v8_to_v9,
];

/// Format 8 → 9: absent colour-bar geometry retains automatic length, the stored preset,
/// visible ticks and linear colour mapping through the serde defaults.
fn v8_to_v9(manifest: Json) -> Result<Json, FileError> {
    Ok(manifest)
}

/// Format 7 → 8: fit starts must lie within their stored bounds. Keep the feasible
/// starting point the old solver used and the value of explicitly fixed parameters.
/// Absent robust and band options use the same fitting and display as before.
fn v7_to_v8(mut manifest: Json) -> Result<Json, FileError> {
    if let Some(records) = manifest.get_mut("operations").and_then(Json::as_array_mut) {
        for record in records.iter_mut().filter(|r| r["op"] == "fit") {
            let Some(params) = record["options"]
                .get_mut("params")
                .and_then(Json::as_array_mut)
            else {
                continue;
            };
            for spec in params {
                let Some(initial) = spec["initial"].as_f64() else {
                    continue;
                };
                let fixed = spec["fixed"].as_bool().unwrap_or(false);
                for (key, outside) in [
                    ("lower", spec["lower"].as_f64().is_some_and(|l| initial < l)),
                    ("upper", spec["upper"].as_f64().is_some_and(|u| initial > u)),
                ] {
                    if outside && fixed {
                        spec[key] = Json::from(initial);
                    } else if outside {
                        spec["initial"] = spec[key].clone();
                    }
                }
            }
        }
    }
    Ok(manifest)
}

/// Format 6 → 7: absent sheet view fields select the existing pane behaviour and no sort
/// key. A version 6 file contains no record of which column the user sorted.
fn v6_to_v7(manifest: Json) -> Result<Json, FileError> {
    Ok(manifest)
}

/// Format 5 → 6: documents may be shown in other folders than their home as references
/// (`doc.also`: folder and frame per reference). Older files have none, so a format 5
/// manifest is valid as it is; the version step keeps older builds from dropping the
/// references when they save the file again.
fn v5_to_v6(manifest: Json) -> Result<Json, FileError> {
    Ok(manifest)
}

/// Format 4 → 5: the manifest may hold notes (`notes`: name, text, doc). Older files have
/// none, so a format 4 manifest is valid as it is; the version step keeps older builds from
/// dropping the notes when they save the file again.
fn v4_to_v5(manifest: Json) -> Result<Json, FileError> {
    Ok(manifest)
}

/// Format 3 → 4: documents may carry a frame on the workspace canvas of their folder
/// (`doc.frame`: rect, state, z). Older files have none; their documents are placed in a
/// grid when their folder is shown. The version step keeps older builds from dropping the
/// layout when they save the file again.
fn v3_to_v4(manifest: Json) -> Result<Json, FileError> {
    Ok(manifest)
}

/// Format 2 → 3: sheets may carry a view (row filters, frozen panes) and columns a display
/// (number format, width, hidden). Both are optional, so a format 2 manifest is valid as it
/// is; the version step keeps older builds from opening a file whose filters they would
/// ignore (their plots and statistics would silently use all rows).
fn v2_to_v3(manifest: Json) -> Result<Json, FileError> {
    Ok(manifest)
}

/// Format 1 → 2: sheets and graphs get ids (sheets first, in file order, then graphs) and
/// the empty folder.
fn v1_to_v2(mut manifest: Json) -> Result<Json, FileError> {
    let mut next = 0u64;
    for list in ["workbooks", "graphs"] {
        if let Some(docs) = manifest.get_mut(list).and_then(Json::as_array_mut) {
            for d in docs.iter_mut().filter_map(Json::as_object_mut) {
                next += 1;
                d.insert("doc".into(), serde_json::json!({ "id": next }));
            }
        }
    }
    Ok(manifest)
}

/// One migration step.
type Migration = fn(Json) -> Result<Json, FileError>;

/// Upgrades a manifest to [`FORMAT_VERSION`], one version step at a time.
///
/// Each future format change adds a step to `MIGRATIONS`, together with a stored fixture file
/// of version `n` in `tests/data/project/` that must keep loading.
pub fn migrate(mut manifest: Json) -> Result<Json, FileError> {
    if !matches!(
        manifest.get("format").and_then(Json::as_str),
        Some(FORMAT_ID | "uniplot-project")
    ) {
        return Err(FileError::Format(
            "this is not a Novaplot project (unknown format)".into(),
        ));
    }
    let version = manifest
        .get("version")
        .and_then(Json::as_u64)
        .ok_or_else(|| FileError::Format("the project file has no format version".into()))?;
    if version > u64::from(FORMAT_VERSION) {
        let by = manifest
            .get("app_version")
            .and_then(Json::as_str)
            .unwrap_or("?");
        return Err(FileError::Format(format!(
            "this project was saved by a newer Novaplot ({by}, format {version}); this version reads format {FORMAT_VERSION} and older. Please update Novaplot."
        )));
    }
    if version == 0 {
        return Err(FileError::Format(
            "the project file has an invalid format version".into(),
        ));
    }
    for from in version..u64::from(FORMAT_VERSION) {
        manifest = MIGRATIONS[from as usize - 1](manifest)?;
    }
    manifest["version"] = Json::from(FORMAT_VERSION);
    Ok(manifest)
}

fn read_entry<R: Read + Seek>(zip: &mut ZipArchive<R>, name: &str) -> Result<Vec<u8>, FileError> {
    let f = zip.by_name(name).map_err(|e| match e {
        zip::result::ZipError::FileNotFound => {
            FileError::Data(format!("{name} is missing from the project file"))
        }
        e => e.into(),
    })?;
    // The size comes from the file itself; do not trust a damaged one for the allocation.
    let size = f.size();
    let mut buf = Vec::with_capacity(usize::try_from(size).unwrap_or(0).min(1 << 26));
    // Never more than the stated size: a damaged entry cannot inflate without bound.
    f.take(size.saturating_add(1)).read_to_end(&mut buf)?;
    if buf.len() as u64 > size {
        return Err(FileError::Data(format!(
            "{name} is larger than stated in the project file"
        )));
    }
    Ok(buf)
}

fn column_to_ipc(col: &Column) -> Result<Vec<u8>, FileError> {
    let array: ArrayRef = col.to_arrow();
    let schema = Arc::new(Schema::new(vec![Field::new(
        "values",
        array.data_type().clone(),
        true,
    )]));
    let batch = RecordBatch::try_new(schema.clone(), vec![array])
        .map_err(|e| FileError::Data(e.to_string()))?;
    let options = IpcWriteOptions::default()
        .try_with_compression(Some(CompressionType::LZ4_FRAME))
        .map_err(|e| FileError::Data(e.to_string()))?;
    let mut out = Vec::new();
    let mut w = FileWriter::try_new_with_options(&mut out, &schema, options)
        .map_err(|e| FileError::Data(e.to_string()))?;
    w.write(&batch)
        .and_then(|()| w.finish())
        .map_err(|e| FileError::Data(e.to_string()))?;
    drop(w);
    Ok(out)
}

fn column_from_ipc(bytes: &[u8], meta: ColumnMeta) -> Result<Column, String> {
    // Damaged sizes would make the reader allocate without bound.
    novaplot_io::arrow_files::check_ipc(bytes)?;
    let reader = FileReader::try_new(Cursor::new(bytes), None).map_err(|e| e.to_string())?;
    let mut arrays: Vec<ArrayRef> = Vec::new();
    for batch in reader {
        let batch = batch.map_err(|e| e.to_string())?;
        if batch.num_columns() != 1 {
            return Err(format!("expected 1 array, found {}", batch.num_columns()));
        }
        arrays.push(batch.column(0).clone());
    }
    // This format version writes exactly one batch per column.
    if arrays.len() != 1 {
        return Err(format!("expected 1 record batch, found {}", arrays.len()));
    }
    let array = arrays.pop().expect("one array");
    Column::from_arrow(array.as_ref(), meta).map_err(|e| e.to_string())
}

fn masked_ranges(col: &Column) -> Vec<(usize, usize)> {
    // Blocks without (or with only) masked cells are handled as a whole; blocks of the
    // storage chunk length make the slices share storage instead of copying.
    const BLOCK: usize = novaplot_data::DEFAULT_CHUNK_LEN;
    let mut out: Vec<(usize, usize)> = Vec::new();
    let mut push = |range: std::ops::Range<usize>| match out.last_mut() {
        Some(last) if last.1 == range.start => last.1 = range.end,
        _ => out.push((range.start, range.end)),
    };
    // Stop after the last masked cell (masks are usually few).
    let mut left = col.masked_count();
    let mut block = 0;
    while left > 0 && block < col.len() {
        let end = (block + BLOCK).min(col.len());
        let n = col.slice(block..end).map_or(0, |s| s.masked_count());
        if n == end - block {
            push(block..end);
        } else if n > 0 {
            for i in (block..end).filter(|&i| col.is_masked(i)) {
                push(i..i + 1);
            }
        }
        left = left.saturating_sub(n);
        block = end;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Session;
    use novaplot_core::doc::FrameState;

    /// Frames (rect, state, z) are saved and loaded with the project; a format 3 file has
    /// none, and its documents are placed when their folder is shown.
    #[test]
    fn frames_round_trip_and_old_files_get_placed() {
        let mut s = Session::new(Project::demo());
        s.place_frames("");
        let graph = s.project.graphs[0].doc.id;
        s.move_frame(graph, [-300, 50, 500, 300]).unwrap();
        s.set_frame_state(graph, FrameState::Minimized).unwrap();
        let loaded = from_bytes(&to_bytes(&s.project).unwrap()).unwrap();
        assert_eq!(loaded.frames_in(""), s.project.frames_in(""));
        assert_eq!(
            loaded.frame(graph).unwrap().state,
            FrameState::Minimized,
            "state is saved"
        );

        let old = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/data/project/v3.novaplot");
        let mut s = Session::new(load(&old).unwrap());
        let folders: Vec<String> = std::iter::once(String::new())
            .chain(s.project.folders())
            .collect();
        assert!(folders.iter().all(|f| s.frames_in(f).is_empty()));
        let placed: usize = folders.iter().map(|f| s.place_frames(f)).sum();
        let docs: usize = folders.iter().map(|f| s.project.frame_docs(f).len()).sum();
        assert!(placed > 0);
        assert_eq!(placed, docs);
        assert!(!s.is_modified());
    }

    /// Format 3 manifests migrate to the current format unchanged.
    #[test]
    fn format_3_migrates_without_changes() {
        let m =
            serde_json::json!({"format": FORMAT_ID, "version": 3, "graphs": [{"doc": {"id": 1}}]});
        let out = migrate(m.clone()).unwrap();
        assert_eq!(out["graphs"], m["graphs"]);
        assert_eq!(out["version"], FORMAT_VERSION);
    }
}
