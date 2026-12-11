//! Importing data files the way the import dialog, a drop and "Import like last time" do:
//! several files into one workbook (one sheet per file, or one sheet with a column block per
//! file) and, if asked, a new graph of their Y columns. Also the import settings as the JSON
//! kept in the preferences (per extension, per folder and as named filters).

use std::path::{Path, PathBuf};

use novaplot_data::ColumnRole;
use novaplot_io::matfile::{MatImportOptions, XChoice};
use novaplot_io::{CsvOptions, Encoding};
use novaplot_plot::PlotKind;
use serde_json::{Value as Json, json};

use crate::assign::{PlotRequest, PlotSelection, PlotTarget};
use crate::infer::GuessCollector;
use crate::project::{self, Workbook};
use crate::{DocRef, OpResult, Session};

/// What an import plots when it is done.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PlotAfterImport {
    /// Nothing: the import ends in the worksheet.
    #[default]
    None,
    /// A new graph with a line per Y column.
    Line,
    /// A new graph with symbols per Y column.
    Scatter,
    /// A new graph with line and symbols per Y column.
    LineSymbol,
}

impl PlotAfterImport {
    /// All choices, in menu order.
    pub const ALL: [PlotAfterImport; 4] = [
        PlotAfterImport::None,
        PlotAfterImport::Line,
        PlotAfterImport::Scatter,
        PlotAfterImport::LineSymbol,
    ];

    /// Name for settings and scripts (`none`, `line`, `scatter`, `line_symbol`).
    pub fn name(self) -> &'static str {
        match self {
            PlotAfterImport::None => "none",
            PlotAfterImport::Line => "line",
            PlotAfterImport::Scatter => "scatter",
            PlotAfterImport::LineSymbol => "line_symbol",
        }
    }

    /// Label for menus.
    pub fn label(self) -> &'static str {
        match self {
            PlotAfterImport::None => "None",
            PlotAfterImport::Line => "Line",
            PlotAfterImport::Scatter => "Scatter",
            PlotAfterImport::LineSymbol => "Line + symbol",
        }
    }

    /// The choice with name `s` (see [`name`](Self::name)).
    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.name() == s.trim())
    }

    /// The plot type of the new plots, `None` for no graph.
    pub fn kind(self) -> Option<PlotKind> {
        match self {
            PlotAfterImport::None => None,
            PlotAfterImport::Line => Some(PlotKind::Line),
            PlotAfterImport::Scatter => Some(PlotKind::Scatter),
            PlotAfterImport::LineSymbol => Some(PlotKind::LineSymbol),
        }
    }
}

/// Where several files imported at once go.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MultiFileLayout {
    /// One workbook with one sheet per file.
    #[default]
    Sheets,
    /// One sheet with one block of columns per file, side by side.
    Columns,
}

impl MultiFileLayout {
    /// Name for settings and scripts (`sheets`, `columns`).
    pub fn name(self) -> &'static str {
        match self {
            MultiFileLayout::Sheets => "sheets",
            MultiFileLayout::Columns => "columns",
        }
    }

    /// The layout with name `s` (see [`name`](Self::name)).
    pub fn parse(s: &str) -> Option<Self> {
        [MultiFileLayout::Sheets, MultiFileLayout::Columns]
            .into_iter()
            .find(|l| l.name() == s.trim())
    }
}

/// Everything an import is done with: the text options, what is plotted afterwards and where
/// several files go. Kept in the preferences as JSON ([`to_json`](Self::to_json)).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ImportSettings {
    /// Options for delimited text (column types are not kept).
    pub csv: CsvOptions,
    /// What is plotted after the import.
    pub plot: PlotAfterImport,
    /// Where several files go.
    pub layout: MultiFileLayout,
    /// Options for MAT-files (which variables, which X column per group).
    pub mat: MatImportOptions,
}

impl ImportSettings {
    /// The settings as JSON: `delimiter` (byte value), `decimal` (`point`/`comma`),
    /// `header_rows`, `skip_lines`, `comment`, `encoding`, `ras_layout` (`sheets`/`matrix`,
    /// for Rigaku files with several scan blocks), `plot`, `layout` and `mat` (see
    /// [`mat_options_json`]; the chosen variables are not kept, they belong to one file).
    /// Automatic options are left out.
    pub fn to_json(&self) -> Json {
        let o = &self.csv;
        let mut m = serde_json::Map::new();
        if let Some(d) = o.delimiter {
            m.insert("delimiter".into(), json!(d));
        }
        if let Some(c) = o.decimal_comma {
            m.insert("decimal".into(), json!(if c { "comma" } else { "point" }));
        }
        if let Some(n) = o.header_rows {
            m.insert("header_rows".into(), json!(n));
        }
        if o.skip_lines > 0 {
            m.insert("skip_lines".into(), json!(o.skip_lines));
        }
        if let Some(c) = &o.comment_prefix {
            m.insert("comment".into(), json!(c));
        }
        if o.encoding != Encoding::Auto {
            m.insert("encoding".into(), json!(o.encoding.name()));
        }
        if o.ras_layout != novaplot_io::ras::RasLayout::default() {
            m.insert("ras_layout".into(), json!(o.ras_layout.name()));
        }
        m.insert("plot".into(), json!(self.plot.name()));
        m.insert("layout".into(), json!(self.layout.name()));
        let mat = MatImportOptions {
            variables: None,
            ..self.mat.clone()
        };
        if mat != MatImportOptions::default() {
            m.insert("mat".into(), mat_options_json(&mat));
        }
        Json::Object(m)
    }

    /// Settings from JSON as [`to_json`](Self::to_json) writes it; what is missing or not
    /// understood stays automatic (a delimiter may also be given as a one-character string).
    pub fn from_json(j: &Json) -> Self {
        let text = |k: &str| j.get(k).and_then(Json::as_str);
        let count = |k: &str| {
            j.get(k)
                .and_then(Json::as_u64)
                .and_then(|n| usize::try_from(n).ok())
        };
        let delimiter = match j.get("delimiter") {
            Some(Json::Number(n)) => n.as_u64().and_then(|n| u8::try_from(n).ok()),
            Some(Json::String(s)) if s.len() == 1 => s.bytes().next(),
            _ => None,
        };
        Self {
            csv: CsvOptions {
                delimiter,
                decimal_comma: match text("decimal") {
                    Some("comma") => Some(true),
                    Some("point") => Some(false),
                    _ => None,
                },
                header_rows: count("header_rows").filter(|n| *n <= 100),
                skip_lines: count("skip_lines").unwrap_or(0),
                comment_prefix: text("comment").map(str::to_owned),
                encoding: text("encoding")
                    .and_then(Encoding::parse)
                    .unwrap_or_default(),
                ras_layout: text("ras_layout")
                    .and_then(novaplot_io::ras::RasLayout::parse)
                    .unwrap_or_default(),
                ..CsvOptions::default()
            },
            plot: text("plot")
                .and_then(PlotAfterImport::parse)
                .unwrap_or_default(),
            layout: text("layout")
                .and_then(MultiFileLayout::parse)
                .unwrap_or_default(),
            mat: j
                .get("mat")
                .and_then(|m| mat_options(m).ok())
                .map(|m| MatImportOptions {
                    variables: None,
                    ..m
                })
                .unwrap_or_default(),
        }
    }
}

/// MAT-file options as JSON: `variables` (names, absent = all), `x` (`auto`, `none`, a
/// variable, `fs:<scalar>` or `dt:<scalar>`; or an object from group key to such a choice,
/// where the key `*` sets the choice of all other groups) and `scalars_as_columns`. Default
/// options are left out.
pub fn mat_options_json(o: &MatImportOptions) -> Json {
    let mut m = serde_json::Map::new();
    if let Some(v) = &o.variables {
        m.insert("variables".into(), json!(v));
    }
    if o.group_x.is_empty() {
        if o.x != XChoice::Auto {
            m.insert("x".into(), json!(o.x.to_text()));
        }
    } else {
        let mut x = serde_json::Map::new();
        if o.x != XChoice::Auto {
            x.insert("*".into(), json!(o.x.to_text()));
        }
        for (k, c) in &o.group_x {
            x.insert(k.clone(), json!(c.to_text()));
        }
        m.insert("x".into(), Json::Object(x));
    }
    if o.scalars_as_columns {
        m.insert("scalars_as_columns".into(), json!(true));
    }
    Json::Object(m)
}

/// MAT-file options from JSON as [`mat_options_json`] writes it (other keys are ignored);
/// an error names a value of the wrong type.
pub fn mat_options(j: &Json) -> Result<MatImportOptions, String> {
    let mut o = MatImportOptions::default();
    match j.get("variables") {
        None | Some(Json::Null) => {}
        Some(v @ Json::Array(a)) => {
            let names = a
                .iter()
                .map(|n| n.as_str().map(str::to_owned))
                .collect::<Option<Vec<_>>>()
                .ok_or_else(|| format!("'variables' must be an array of names, got {v}."))?;
            o.variables = Some(names);
        }
        Some(v) => return Err(format!("'variables' must be an array of names, got {v}.")),
    }
    match j.get("x") {
        None | Some(Json::Null) => {}
        Some(Json::String(s)) => o.x = XChoice::parse(s),
        Some(Json::Object(m)) => {
            for (k, v) in m {
                let c = v
                    .as_str()
                    .map(XChoice::parse)
                    .ok_or_else(|| format!("'x' of group '{k}' must be a string, got {v}."))?;
                if k == "*" {
                    o.x = c;
                } else {
                    o.group_x.push((k.clone(), c));
                }
            }
        }
        Some(v) => {
            return Err(format!(
                "'x' must be a string (auto, none, a variable, fs:<scalar>, dt:<scalar>) or an object from group to such a string, got {v}."
            ));
        }
    }
    match j.get("scalars_as_columns") {
        None | Some(Json::Null) => {}
        Some(Json::Bool(b)) => o.scalars_as_columns = *b,
        Some(v) => {
            return Err(format!(
                "'scalars_as_columns' must be true or false, got {v}."
            ));
        }
    }
    Ok(o)
}

/// Whether `path` is read as a MAT-file (by its extension).
pub fn is_mat(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("mat"))
}

/// The tables of `path`: a MAT-file read with `mat`, any other file with `csv`.
pub fn read_tables(
    path: &Path,
    csv: &CsvOptions,
    mat: &MatImportOptions,
) -> Result<Vec<novaplot_io::Imported>, novaplot_io::IoError> {
    if is_mat(path) {
        novaplot_io::matfile::read_mat_with(path, mat)
    } else {
        novaplot_io::import_all_with(path, csv)
    }
}

/// What [`Session::import_files`] did.
#[derive(Debug, Clone, PartialEq)]
pub struct ImportedFiles {
    /// The new sheets, first sheet first.
    pub sheets: Vec<usize>,
    /// The new graph, if one was asked for.
    pub graph: Option<usize>,
    /// What happened, for the status bar (files that could not be read included).
    pub message: String,
}

/// Where [`Session::import_into`] puts imported files (a file dropped onto a workbook frame or
/// a folder row).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImportTarget {
    /// New sheets of the workbook that this sheet belongs to: one per table of each file,
    /// named after the file.
    NewSheets(usize),
    /// Rows appended to this sheet; every table must have as many columns as the sheet.
    AppendRows(usize),
    /// New workbooks (and a graph, if the settings ask for one) filed in this folder.
    Folder(String),
}

/// File name without extension, usable as a sheet name.
fn stem(path: &Path) -> String {
    path.file_stem()
        .map_or_else(String::new, |f| f.to_string_lossy().into_owned())
}

/// Shared whole words of the successfully read stems, or their nearest common directory.
fn shared_file_name(paths: &[&Path]) -> String {
    let stems: Vec<_> = paths.iter().map(|p| stem(p)).collect();
    let mut prefix = stems[0].as_str();
    for other in &stems[1..] {
        let len = prefix
            .chars()
            .zip(other.chars())
            .take_while(|(a, b)| a == b)
            .map(|(c, _)| c.len_utf8())
            .sum();
        prefix = &prefix[..len];
    }
    let separators = [' ', '-', '_', '.'];
    // A spaced dash explicitly separates a title from a suffix, even in "X - 1".
    let titled = prefix.contains(" - ");
    if !stems
        .iter()
        .all(|s| s.len() == prefix.len() || s[prefix.len()..].starts_with(separators))
    {
        prefix = &prefix[..prefix.rfind(separators).unwrap_or(0)];
    }
    let clean = prefix.replace(['[', ']', '!'], "");
    let name = clean.trim_end_matches(separators);
    if name.chars().count() >= 2 || (titled && !name.is_empty()) {
        return name.to_owned();
    }
    paths[0]
        .ancestors()
        .skip(1)
        .find(|dir| {
            paths
                .iter()
                .all(|p| p.parent().is_some_and(|parent| parent.starts_with(dir)))
        })
        .and_then(Path::file_name)
        .map_or_else(String::new, |dir| dir.to_string_lossy().into_owned())
}

/// Sets the long name of the Y columns of `columns` to `name` (the file name): one Y column
/// gets it alone, several get `name: long name`, so a legend tells them apart.
fn name_y_columns(columns: &mut [novaplot_data::Column], name: &str) {
    let ys = columns
        .iter()
        .filter(|c| c.meta.role == ColumnRole::Y)
        .count();
    for c in columns.iter_mut().filter(|c| c.meta.role == ColumnRole::Y) {
        c.meta.long_name = if ys == 1 {
            name.to_owned()
        } else {
            let own = if c.meta.long_name.is_empty() {
                &c.meta.short_name
            } else {
                &c.meta.long_name
            };
            format!("{name}: {own}")
        };
    }
}

impl Session {
    /// Imports `paths` (with the text options `options` gives for each path) as one undo step
    /// and, if `plot` asks for it, plots the numeric Y columns of all new sheets into a new
    /// graph against their designated X columns (as Plot setup does).
    ///
    /// One file becomes a workbook as with [`import_file_with`](Self::import_file_with).
    /// Several files go into one new workbook: with [`MultiFileLayout::Sheets`] one sheet per
    /// file (named after it), with [`MultiFileLayout::Columns`] one sheet holding a block of
    /// columns per file. Then the file name becomes the long name of each file's Y columns,
    /// so legends show it. A file that cannot be read is reported in the message and skipped;
    /// it is an error only if none could be read.
    pub fn import_files(
        &mut self,
        paths: &[PathBuf],
        options: &dyn Fn(&Path) -> CsvOptions,
        plot: PlotAfterImport,
        layout: MultiFileLayout,
    ) -> OpResult<ImportedFiles> {
        self.import_files_with(paths, options, &MatImportOptions::default(), plot, layout)
    }

    /// Imports one file with its format options and an optional workbook name.
    pub fn import_single_file_with(
        &mut self,
        path: &Path,
        csv: &CsvOptions,
        mat: &MatImportOptions,
        plot: bool,
        name: Option<&str>,
    ) -> OpResult<(usize, Option<usize>, String)> {
        let tables = read_tables(path, csv, mat).map_err(|e| e.to_string())?;
        self.insert_imported_named(path, tables, plot, name)
    }

    /// [`import_files`](Self::import_files) that reads MAT-files with `mat` (the chosen
    /// variables and X columns, see [`novaplot_io::matfile::read_mat_with`]).
    pub fn import_files_with(
        &mut self,
        paths: &[PathBuf],
        options: &dyn Fn(&Path) -> CsvOptions,
        mat: &MatImportOptions,
        plot: PlotAfterImport,
        layout: MultiFileLayout,
    ) -> OpResult<ImportedFiles> {
        self.import_files_named(paths, options, mat, plot, layout, None)
    }

    /// Like [`import_files_with`](Self::import_files_with) with an optional workbook name.
    pub fn import_files_named(
        &mut self,
        paths: &[PathBuf],
        options: &dyn Fn(&Path) -> CsvOptions,
        mat: &MatImportOptions,
        plot: PlotAfterImport,
        layout: MultiFileLayout,
        name: Option<&str>,
    ) -> OpResult<ImportedFiles> {
        if paths.is_empty() {
            return Err("No files to import.".into());
        }
        let label = match paths {
            [one] => format!(
                "Import {}",
                one.file_name().unwrap_or_default().to_string_lossy()
            ),
            many => format!("Import {} files", many.len()),
        };
        self.group(&label, |s| {
            let (sheets, mut message) = if let [path] = paths {
                let (sheet, _, msg) =
                    s.import_single_file_with(path, &options(path), mat, false, name)?;
                (s.project.sheets_of(sheet), msg)
            } else {
                s.transact(&label, None, |s| {
                    s.insert_files(paths, options, mat, layout, name)
                })?
            };
            let graph = match plot.kind() {
                None => None,
                Some(kind) => {
                    let sels: Vec<PlotSelection> = sheets
                        .iter()
                        .map(|&j| PlotSelection::designated(j, &s.numeric_y_columns(j)))
                        .filter(|sel| !sel.ys.is_empty())
                        .collect();
                    if sels.is_empty() {
                        message.push_str(" No numeric Y column to plot.");
                        None
                    } else {
                        let placed =
                            s.plot_selection(&sels, &PlotRequest::new(kind, PlotTarget::NewGraph))?;
                        let name = s.project.graphs[placed.graph].name.clone();
                        message = message.replace(" Select columns and use Plot to draw them.", "");
                        message.push_str(&format!(
                            " Plotted {} curve(s) in {name}.",
                            placed.plots.len()
                        ));
                        Some(placed.graph)
                    }
                }
            };
            if let Some(&first) = sheets.first() {
                s.active_book = Some(first);
            }
            Ok(ImportedFiles {
                sheets,
                graph,
                message,
            })
        })
    }

    /// The sheets of several files in one new workbook (see [`import_files`](Self::import_files)),
    /// without an undo step of its own. Returns the new sheets and the message.
    fn insert_files(
        &mut self,
        paths: &[PathBuf],
        options: &dyn Fn(&Path) -> CsvOptions,
        mat: &MatImportOptions,
        layout: MultiFileLayout,
        name: Option<&str>,
    ) -> OpResult<(Vec<usize>, String)> {
        let (mut read, failed) = read_all(paths, options, mat);
        if read.is_empty() {
            return Err(failed.join(" "));
        }
        let mut replacement_id = self.project.replace_placeholder(self.history.starter, None);
        let base = name.map(str::to_owned).unwrap_or_else(|| {
            shared_file_name(&read.iter().map(|(p, _)| p.as_path()).collect::<Vec<_>>())
        });
        let book = self.project.import_book_name(&base);
        let first = self.project.workbooks.len();
        let mut warnings = Vec::new();
        // (sheet name, columns, metadata) of every new sheet.
        type NewSheet = (String, Vec<novaplot_data::Column>, Vec<(String, String)>);
        let mut sheets: Vec<NewSheet> = Vec::new();
        let guess = self.prefs.get().guess_column_roles;
        let mut guesses = GuessCollector::default();
        for (path, tables) in read.iter_mut() {
            let name = stem(path);
            let several = tables.len() > 1;
            for imp in tables.drain(..) {
                let mut title = name.clone();
                if several && !imp.name.is_empty() {
                    title = format!("{name} {}", imp.name);
                }
                let mut columns = imp.columns;
                if guess {
                    // Before the file name goes into the Y names, so headers still read.
                    let (sheet, offset) = match (layout, sheets.last()) {
                        (MultiFileLayout::Columns, Some((_, cols, _))) => {
                            (first + sheets.len() - 1, cols.len())
                        }
                        _ => (first + sheets.len(), 0),
                    };
                    guesses.sheet(sheet, offset, &title, &mut columns);
                }
                name_y_columns(&mut columns, &title);
                warnings.extend(imp.warnings);
                let mut metadata = vec![("file".to_owned(), path.display().to_string())];
                metadata.extend(imp.metadata.into_iter().filter(|(k, _)| k != "file"));
                match (layout, sheets.last_mut()) {
                    (MultiFileLayout::Columns, Some((_, cols, meta))) => {
                        cols.extend(columns);
                        meta.extend(metadata);
                    }
                    _ => sheets.push((title.replace(['[', ']', '!'], "_"), columns, metadata)),
                }
            }
        }
        let n = sheets.len();
        for (i, (sheet, mut columns, metadata)) in sheets.into_iter().enumerate() {
            for (j, c) in columns.iter_mut().enumerate() {
                c.meta.short_name = novaplot_io::csv::short_name(j);
            }
            let (name, sheet) = if i == 0 {
                (book.clone(), sheet)
            } else {
                (project::sheet_address(&book, &sheet), String::new())
            };
            self.insert_workbook(Workbook {
                view: Default::default(),
                doc: novaplot_core::DocInfo {
                    id: replacement_id.take().unwrap_or_default(),
                    ..Default::default()
                },
                name,
                columns,
                metadata,
                sheet,
            });
        }
        let new: Vec<usize> = (first..first + n).collect();
        let how = match layout {
            MultiFileLayout::Sheets => "one sheet per file",
            MultiFileLayout::Columns => "one column block per file",
        };
        let mut msg = format!("Imported {} files into {book} ({how}).", read.len());
        if guess {
            let guessed = self.keep_guesses(guesses);
            if !guessed.is_empty() {
                warnings.push(guessed);
            }
        } else {
            self.role_guesses = None;
        }
        for w in warnings.into_iter().chain(failed) {
            msg.push(' ');
            msg.push_str(&w);
        }
        Ok((new, msg))
    }

    /// Imports `paths` (with the text options `options` gives for each path and the MAT,
    /// plot and layout choices of `settings`) into `target`, as one undo step. New sheets and
    /// appended rows never plot; a folder target imports as
    /// [`import_files_with`](Self::import_files_with) and files what it made in the folder.
    pub fn import_into(
        &mut self,
        paths: &[PathBuf],
        options: &dyn Fn(&Path) -> CsvOptions,
        settings: &ImportSettings,
        target: &ImportTarget,
    ) -> OpResult<ImportedFiles> {
        self.import_into_named(paths, options, settings, target, None)
    }

    /// Imports into a target with an optional workbook name when creating a workbook.
    pub fn import_into_named(
        &mut self,
        paths: &[PathBuf],
        options: &dyn Fn(&Path) -> CsvOptions,
        settings: &ImportSettings,
        target: &ImportTarget,
        name: Option<&str>,
    ) -> OpResult<ImportedFiles> {
        if paths.is_empty() {
            return Err("No files to import.".into());
        }
        match target {
            ImportTarget::NewSheets(book) => {
                self.import_as_sheets(paths, options, &settings.mat, *book)
            }
            ImportTarget::AppendRows(sheet) => {
                self.import_appending_rows(paths, options, &settings.mat, *sheet)
            }
            ImportTarget::Folder(folder) => {
                let folder = novaplot_core::doc::normalize_folder(folder);
                self.group("Import into folder", |s| {
                    let mut out = s.import_files_named(
                        paths,
                        options,
                        &settings.mat,
                        settings.plot,
                        settings.layout,
                        name,
                    )?;
                    s.project.assign_ids();
                    let docs: Vec<_> = out
                        .sheets
                        .iter()
                        .map(|&j| DocRef::Sheet(j))
                        .chain(out.graph.map(DocRef::Graph))
                        .map(|at| s.project.id_of(at))
                        .collect();
                    s.file_new_documents(&docs, &folder);
                    if !folder.is_empty() {
                        out.message.push_str(&format!(" Filed in folder {folder}."));
                    }
                    Ok(out)
                })
            }
        }
    }

    /// The tables of `paths` as new sheets after the last sheet of the workbook of sheet
    /// `book` (see [`ImportTarget::NewSheets`]).
    fn import_as_sheets(
        &mut self,
        paths: &[PathBuf],
        options: &dyn Fn(&Path) -> CsvOptions,
        mat: &MatImportOptions,
        book: usize,
    ) -> OpResult<ImportedFiles> {
        let wb = self.workbook(book)?;
        let book_name = wb.book_name().to_owned();
        let folder = wb.doc.folder.clone();
        let (read, failed) = read_all(paths, options, mat);
        if read.is_empty() {
            return Err(failed.join(" "));
        }
        let sheets = self.project.sheets_of(book);
        let mut taken: Vec<String> = sheets
            .iter()
            .map(|&i| self.project.workbooks[i].sheet_name().to_owned())
            .collect();
        let mut at = sheets
            .iter()
            .max()
            .map_or(self.project.workbooks.len(), |m| m + 1);
        let mut new = Vec::new();
        let mut warnings = Vec::new();
        self.transact(&format!("Add sheets to {book_name}"), None, |s| {
            for (path, tables) in read {
                let several = tables.len() > 1;
                for imp in tables {
                    let mut title = stem(path);
                    if several && !imp.name.is_empty() {
                        title = format!("{title} {}", imp.name);
                    }
                    let title = free_name(&title.replace(['[', ']', '!'], "_"), &taken);
                    taken.push(title.clone());
                    let mut columns = imp.columns;
                    for (j, c) in columns.iter_mut().enumerate() {
                        c.meta.short_name = novaplot_io::csv::short_name(j);
                    }
                    let mut metadata = vec![("file".to_owned(), path.display().to_string())];
                    metadata.extend(imp.metadata.into_iter().filter(|(k, _)| k != "file"));
                    warnings.extend(imp.warnings);
                    let mut sheet = Workbook {
                        view: Default::default(),
                        doc: Default::default(),
                        name: project::sheet_address(&book_name, &title),
                        columns,
                        metadata,
                        sheet: String::new(),
                    };
                    sheet.doc.folder = folder.clone();
                    s.project.workbooks.insert(at, sheet);
                    new.push(at);
                    at += 1;
                }
            }
            Ok(())
        })?;
        self.fix_up();
        self.active_book = new.first().copied();
        let mut message = format!("Added {} sheet(s) to {book_name}.", new.len());
        for w in warnings.into_iter().chain(failed) {
            message.push(' ');
            message.push_str(&w);
        }
        Ok(ImportedFiles {
            sheets: new,
            graph: None,
            message,
        })
    }

    /// The rows of the tables of `paths` appended to sheet `sheet` (see
    /// [`ImportTarget::AppendRows`]). Fails without a change if a table's column count
    /// differs from the sheet's.
    fn import_appending_rows(
        &mut self,
        paths: &[PathBuf],
        options: &dyn Fn(&Path) -> CsvOptions,
        mat: &MatImportOptions,
        sheet: usize,
    ) -> OpResult<ImportedFiles> {
        let wb = self.workbook(sheet)?;
        let name = wb.name.clone();
        let n = wb.columns.len();
        let (read, failed) = read_all(paths, options, mat);
        if read.is_empty() {
            return Err(failed.join(" "));
        }
        for (path, tables) in &read {
            if let Some(t) = tables.iter().find(|t| t.columns.len() != n) {
                return Err(format!(
                    "{} has {} columns and {name} has {n}: rows are appended only when the column counts match.",
                    path.display(),
                    t.columns.len()
                ));
            }
        }
        let mut added = 0;
        self.transact(&format!("Append rows to {name}"), None, |s| {
            let columns = &mut s.project.workbooks[sheet].columns;
            let mut rows = columns.iter().map(|c| c.len()).max().unwrap_or(0);
            for imp in read.iter().flat_map(|(_, t)| t) {
                let more = imp.columns.iter().map(|c| c.len()).max().unwrap_or(0);
                for (to, from) in columns.iter_mut().zip(&imp.columns) {
                    to.resize(rows);
                    for i in 0..from.len() {
                        to.push(from.get(i).map_err(|e| e.to_string())?)
                            .map_err(|e| format!("{}: {e}", to.meta.short_name))?;
                    }
                }
                rows += more;
                added += more;
            }
            for c in columns.iter_mut() {
                c.resize(rows);
            }
            s.formulas.recalculate_all(&mut s.project, None);
            Ok(())
        })?;
        self.active_book = Some(sheet);
        let mut message = format!("Appended {added} row(s) to {name}.");
        for w in failed {
            message.push(' ');
            message.push_str(&w);
        }
        Ok(ImportedFiles {
            sheets: vec![sheet],
            graph: None,
            message,
        })
    }
}

/// Reads the tables of each of `paths`: the files read (with at least one table) and the
/// messages of those that could not be read.
#[allow(clippy::type_complexity)]
fn read_all<'a>(
    paths: &'a [PathBuf],
    options: &dyn Fn(&Path) -> CsvOptions,
    mat: &MatImportOptions,
) -> (Vec<(&'a PathBuf, Vec<novaplot_io::Imported>)>, Vec<String>) {
    let mut read = Vec::new();
    let mut failed = Vec::new();
    for path in paths {
        match read_tables(path, &options(path), mat) {
            Ok(tables) if tables.is_empty() => {
                failed.push(format!("{} contains no data.", path.display()));
            }
            Ok(tables) => read.push((path, tables)),
            Err(e) => failed.push(format!("{}: {e}", path.display())),
        }
    }
    (read, failed)
}

/// `name`, or `name 2`, `name 3`, … if it is in `taken`.
fn free_name(name: &str, taken: &[String]) -> String {
    std::iter::once(name.to_owned())
        .chain((2..).map(|k| format!("{name} {k}")))
        .find(|n| !taken.contains(n))
        .expect("a free name")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Project;

    fn files(tag: &str) -> (PathBuf, Vec<PathBuf>) {
        let dir = std::env::temp_dir().join(format!(
            "novaplot-import-files-{tag}-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let a = dir.join("run1.csv");
        let b = dir.join("run2.csv");
        std::fs::write(&a, "t,U\n0,1\n1,2\n2,3\n").unwrap();
        std::fs::write(&b, "t,U,I\n0,5,7\n1,6,8\n").unwrap();
        (dir, vec![a, b])
    }

    #[test]
    fn settings_round_trip_through_json() {
        let s = ImportSettings {
            csv: CsvOptions {
                delimiter: Some(b';'),
                decimal_comma: Some(true),
                header_rows: Some(2),
                skip_lines: 3,
                comment_prefix: Some(String::new()),
                encoding: Encoding::Latin1,
                ras_layout: novaplot_io::ras::RasLayout::Matrix,
                ..CsvOptions::default()
            },
            plot: PlotAfterImport::Scatter,
            layout: MultiFileLayout::Columns,
            mat: MatImportOptions {
                variables: None,
                x: XChoice::SampleRate("fs".into()),
                group_x: vec![("n=2".into(), XChoice::Variable("t".into()))],
                scalars_as_columns: true,
            },
        };
        assert_eq!(ImportSettings::from_json(&s.to_json()), s);
        // The chosen variables belong to one file and are not kept.
        let with_vars = ImportSettings {
            mat: MatImportOptions {
                variables: Some(vec!["a".into()]),
                ..MatImportOptions::default()
            },
            ..ImportSettings::default()
        };
        assert_eq!(
            ImportSettings::from_json(&with_vars.to_json()),
            ImportSettings::default()
        );
        let o = mat_options(&json!({ "variables": ["y"], "x": { "*": "none", "n=3": "dt:dt" } }))
            .unwrap();
        assert_eq!(o.variables, Some(vec!["y".to_owned()]));
        assert_eq!(o.x, XChoice::None);
        assert_eq!(o.x_for("n=3"), &XChoice::Interval("dt".into()));
        assert_eq!(mat_options(&mat_options_json(&o)).unwrap(), o);
        assert!(mat_options(&json!({ "variables": "y" })).is_err());
        assert_eq!(
            ImportSettings::from_json(&json!({ "delimiter": ";", "plot": "nonsense" }))
                .csv
                .delimiter,
            Some(b';')
        );
        assert_eq!(
            ImportSettings::from_json(&json!(7)),
            ImportSettings::default()
        );
    }

    #[test]
    fn several_files_become_one_workbook_with_a_sheet_each_and_a_graph() {
        let (dir, paths) = files("sheets");
        let mut s = Session::new(Project::default());
        let out = s
            .import_files(
                &paths,
                &|_| CsvOptions::default(),
                PlotAfterImport::Line,
                MultiFileLayout::Sheets,
            )
            .unwrap();
        assert_eq!(out.sheets, [0, 1]);
        let p = &s.project;
        assert_eq!(p.sheets_of(0), [0, 1], "one workbook");
        assert_eq!(p.workbooks[0].sheet_name(), "run1");
        assert_eq!(p.workbooks[1].sheet_name(), "run2");
        assert_eq!(p.workbooks[0].columns[1].meta.long_name, "run1");
        assert_eq!(p.workbooks[1].columns[2].meta.long_name, "run2: I");
        let g = out.graph.expect("a graph");
        let plots = &p.graphs[g].layers[0].plots;
        assert_eq!(plots.len(), 3);
        assert!(plots.iter().all(|pl| pl.kind == PlotKind::Line));
        s.execute("edit.undo").unwrap();
        assert!(
            s.project.workbooks.is_empty() && s.project.graphs.is_empty(),
            "one undo step"
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn files_become_new_sheets_of_a_workbook_in_one_undo_step() {
        let (dir, paths) = files("new-sheets");
        let mut s = Session::new(Project::default());
        s.import_files(
            &paths[..1],
            &|_| CsvOptions::default(),
            PlotAfterImport::None,
            MultiFileLayout::Sheets,
        )
        .unwrap();
        s.import_files(
            &paths[1..],
            &|_| CsvOptions::default(),
            PlotAfterImport::None,
            MultiFileLayout::Sheets,
        )
        .unwrap();
        let book = s.project.workbooks[0].book_name().to_owned();
        let out = s
            .import_into(
                &paths,
                &|_| CsvOptions::default(),
                &ImportSettings::default(),
                &ImportTarget::NewSheets(0),
            )
            .unwrap();
        assert_eq!(
            out.sheets,
            [1, 2],
            "after the book's sheet, before the next book"
        );
        let p = &s.project;
        assert_eq!(p.sheets_of(0), [0, 1, 2]);
        assert_eq!(p.workbooks[1].sheet_name(), "run1");
        assert_eq!(p.workbooks[2].sheet_name(), "run2");
        assert_eq!(p.workbooks[2].columns.len(), 3);
        assert_eq!(out.message, format!("Added 2 sheet(s) to {book}."));
        s.execute("edit.undo").unwrap();
        assert_eq!(s.project.workbooks.len(), 2, "one undo step");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn rows_are_appended_only_when_the_column_counts_match() {
        let (dir, paths) = files("append");
        let mut s = Session::new(Project::default());
        s.import_files(
            &paths[..1],
            &|_| CsvOptions::default(),
            PlotAfterImport::None,
            MultiFileLayout::Sheets,
        )
        .unwrap();
        let more = dir.join("run3.csv");
        std::fs::write(&more, "t,U\n3,4\n4,5\n").unwrap();
        let settings = ImportSettings::default();
        let out = s
            .import_into(
                std::slice::from_ref(&more),
                &|_| CsvOptions::default(),
                &settings,
                &ImportTarget::AppendRows(0),
            )
            .unwrap();
        assert!(
            out.message.starts_with("Appended 2 row(s)"),
            "{}",
            out.message
        );
        let wb = &s.project.workbooks[0];
        assert_eq!(wb.columns[0].to_f64_vec(), [0.0, 1.0, 2.0, 3.0, 4.0]);
        assert_eq!(wb.columns[1].to_f64_vec(), [1.0, 2.0, 3.0, 4.0, 5.0]);
        let err = s
            .import_into(
                &paths[1..],
                &|_| CsvOptions::default(),
                &settings,
                &ImportTarget::AppendRows(0),
            )
            .unwrap_err();
        assert!(err.contains("has 3 columns"), "{err}");
        assert_eq!(s.project.workbooks[0].columns.len(), 2, "unchanged");
        s.execute("edit.undo").unwrap();
        assert_eq!(s.project.workbooks[0].columns[0].len(), 3, "one undo step");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn files_imported_into_a_folder_are_filed_there_with_their_graph() {
        let (dir, paths) = files("folder");
        let mut s = Session::new(Project::default());
        let settings = ImportSettings {
            plot: PlotAfterImport::Line,
            ..ImportSettings::default()
        };
        let out = s
            .import_into(
                &paths,
                &|_| CsvOptions::default(),
                &settings,
                &ImportTarget::Folder("Samples".into()),
            )
            .unwrap();
        assert!(
            out.message.ends_with("Filed in folder Samples."),
            "{}",
            out.message
        );
        let p = &s.project;
        assert!(p.workbooks.iter().all(|w| w.doc.folder == "Samples"));
        assert_eq!(p.graphs[out.graph.unwrap()].doc.folder, "Samples");
        s.execute("edit.undo").unwrap();
        assert!(s.project.workbooks.is_empty(), "one undo step");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn mat_file_becomes_a_sheet_per_group_with_the_chosen_x() {
        let dir = std::env::temp_dir().join(format!("novaplot-import-mat-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("scope.mat");
        std::fs::write(
            &path,
            novaplot_io::matfile::write_mat(&[
                ("u", &[4, 1], &[1.0, 2.0, 3.0, 4.0]),
                ("i", &[4, 1], &[5.0, 6.0, 7.0, 8.0]),
                ("fs", &[1, 1], &[2.0]),
                ("cal", &[2, 1], &[0.1, 0.2]),
            ]),
        )
        .unwrap();
        let mut s = Session::new(Project::default());
        let mat = MatImportOptions {
            variables: Some(vec!["u".into(), "fs".into(), "cal".into()]),
            ..MatImportOptions::default()
        };
        let out = s
            .import_files_with(
                std::slice::from_ref(&path),
                &|_| CsvOptions::default(),
                &mat,
                PlotAfterImport::Line,
                MultiFileLayout::Sheets,
            )
            .unwrap();
        assert_eq!(out.sheets, [0, 1], "{}", out.message);
        let p = &s.project;
        let a = &p.workbooks[0];
        let names: Vec<&str> = a
            .columns
            .iter()
            .map(|c| c.meta.long_name.as_str())
            .collect();
        assert_eq!(names, ["t", "u"], "time from fs, i left out");
        assert_eq!(a.columns[0].to_f64_vec(), [0.0, 0.5, 1.0, 1.5]);
        assert!(a.metadata.iter().any(|(k, v)| k == "fs" && v == "2"));
        assert_eq!(p.workbooks[1].sheet_name(), "n=2");
        let g = out.graph.expect("a graph");
        assert_eq!(p.graphs[g].layers[0].plots.len(), 2, "u against t, cal");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn several_files_into_one_sheet_get_a_column_block_each() {
        let (dir, mut paths) = files("columns");
        paths.push(dir.join("missing.csv"));
        let mut s = Session::new(Project::default());
        let out = s
            .import_files(
                &paths,
                &|_| CsvOptions::default(),
                PlotAfterImport::Scatter,
                MultiFileLayout::Columns,
            )
            .unwrap();
        assert_eq!(out.sheets, [0]);
        assert!(out.message.contains("missing.csv"), "{}", out.message);
        let wb = &s.project.workbooks[0];
        let names: Vec<&str> = wb
            .columns
            .iter()
            .map(|c| c.meta.short_name.as_str())
            .collect();
        assert_eq!(names, ["A", "B", "C", "D", "E"]);
        assert_eq!(
            wb.columns[2].meta.role,
            ColumnRole::X,
            "each block keeps its X"
        );
        assert_eq!(wb.columns[1].meta.long_name, "run1");
        let plots = &s.project.graphs[out.graph.unwrap()].layers[0].plots;
        assert_eq!(plots.len(), 3);
        assert_eq!(
            plots[1].x_column, "C",
            "the second block plots against its own X"
        );
        assert!(plots.iter().all(|p| p.kind == PlotKind::Scatter));
        let _ = std::fs::remove_dir_all(dir);
    }
}
