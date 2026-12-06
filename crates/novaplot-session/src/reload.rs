//! Reload from file (QOL-12): read the data of an imported sheet again, or swap in another
//! file with the same columns.
//!
//! [`Session::reload`] reads the sheet's source file ([`Session::source_file`]) again with the
//! import options remembered for it, [`Session::replace_source`] reads another file and makes
//! it the sheet's source. Columns of the file are matched to the sheet's columns by long name,
//! else by short name (where a column has no long name); matched columns get the new values and keep their properties (roles,
//! units, formats), new columns are appended, and columns the file no longer has are removed
//! unless a plot or an analysis still uses them. Formula columns and the results of analyses
//! are never replaced: they are made again by the dependency graph ([`crate::formulas`]), which
//! re-runs everything downstream of the changed columns (formulas, operation records, fits).
//! Each reload is one undo step.
//!
//! Watching is an opt-in per sheet ([`WATCH_SOURCE`] in its metadata, saved with the project):
//! the window checks the watched files every few seconds and reloads a sheet whose file
//! changed. Headless MCP never watches.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use novaplot_data::Column;

use crate::formulas::ColKey;
use crate::import_files::{ImportSettings, read_tables};
use crate::project::Workbook;
use crate::{OpResult, Session};

/// Metadata key of a sheet whose source file is watched (value `true`).
pub const WATCH_SOURCE: &str = "watch_source";

/// What a reload changed.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Reloaded {
    /// The sheet (index into [`crate::project::Project::workbooks`]).
    pub book: usize,
    /// The file that was read.
    pub path: PathBuf,
    /// Columns the file has and the sheet had not (short names, as appended).
    pub added: Vec<String>,
    /// Columns the sheet had and the file no longer has, removed from the sheet.
    pub removed: Vec<String>,
    /// Columns the file no longer has that were kept because a plot or analysis uses them.
    pub kept: Vec<String>,
    /// Columns whose values changed.
    pub changed: Vec<String>,
    /// Number of rows read.
    pub rows: usize,
    /// What was done, for the user.
    pub message: String,
}

/// Index of the column of `wb` that matches the new column `col`, among those not `used` and
/// `replaceable`: the same long name, else the same short name where one of the two has no
/// long name (two different long names are two different columns).
fn match_column(col: &Column, wb: &Workbook, replaceable: &[bool], used: &[bool]) -> Option<usize> {
    let free = |i: usize| replaceable[i] && !used[i];
    let long = col.meta.long_name.trim();
    if !long.is_empty()
        && let Some(i) =
            (0..wb.columns.len()).find(|&i| free(i) && wb.columns[i].meta.long_name.trim() == long)
    {
        return Some(i);
    }
    (0..wb.columns.len()).find(|&i| {
        let c = &wb.columns[i].meta;
        free(i)
            && c.short_name == col.meta.short_name
            && (long.is_empty() || c.long_name.trim().is_empty())
    })
}

impl Session {
    /// Reads the source file of sheet `book` again (with the import options remembered for
    /// it) and puts its values into the sheet: columns are matched by long name, else short
    /// name; new columns are appended, columns the file no longer has are removed unless a
    /// plot or analysis uses them. Formulas, analyses, fits and graphs that depend on changed
    /// columns update. One undo step.
    pub fn reload(&mut self, book: usize) -> OpResult<Reloaded> {
        let path = self.source_file(book)?;
        let name = self.workbook(book)?.name.clone();
        self.transact(&format!("Reload {name}"), None, |s| {
            s.reload_from(book, &path, false)
        })
    }

    /// Reads the data file `path` into sheet `book` instead of its source file, and makes it
    /// the sheet's source: as [`reload`](Self::reload), but the new file must have every data
    /// column of the sheet (matched by long name, else short name); otherwise nothing changes
    /// and the missing columns are listed. One undo step.
    pub fn replace_source(&mut self, book: usize, path: &Path) -> OpResult<Reloaded> {
        let name = self.workbook(book)?.name.clone();
        if !path.is_file() {
            return Err(format!("The data file {} does not exist.", path.display()));
        }
        self.transact(&format!("Replace data file of {name}"), None, |s| {
            s.reload_from(book, path, true)
        })
    }

    /// Whether the source file of sheet `book` is watched (see [`WATCH_SOURCE`]).
    pub fn watches_source(&self, book: usize) -> bool {
        self.project.workbooks.get(book).is_some_and(|wb| {
            wb.metadata
                .iter()
                .any(|(k, v)| k == WATCH_SOURCE && v == "true")
        })
    }

    /// Turns watching the source file of sheet `book` on or off, one undo step. Fails if the
    /// sheet was not imported from a file.
    pub fn set_watch_source(&mut self, book: usize, on: bool) -> OpResult {
        let path = self.source_file(book)?;
        let name = self.workbook(book)?.name.clone();
        let label = if on {
            "Watch data file"
        } else {
            "Stop watching data file"
        };
        self.transact(label, None, |s| {
            let meta = &mut s.project.workbooks[book].metadata;
            meta.retain(|(k, _)| k != WATCH_SOURCE);
            if on {
                meta.push((WATCH_SOURCE.to_owned(), "true".to_owned()));
            }
            Ok(())
        })?;
        Ok(if on {
            format!(
                "Watching {} for {name}: it is reloaded when the file changes.",
                path.display()
            )
        } else {
            format!("No longer watching the data file of {name}.")
        })
    }

    /// Runs the model commands of this module (`book.reload`, `book.watch_source`, which
    /// toggles watching) on the active sheet; `None` for other ids.
    pub(crate) fn run_reload(&mut self, id: &str) -> Option<OpResult> {
        if !matches!(id, "book.reload" | "book.watch_source") {
            return None;
        }
        let Some(b) = self.active_book else {
            return Some(Err("Open a workbook first.".into()));
        };
        Some(if id == "book.reload" {
            self.reload(b).map(|r| r.message)
        } else {
            self.set_watch_source(b, !self.watches_source(b))
        })
    }

    /// The watched sheets with their source files, for the window's file check. Sheets whose
    /// file cannot be found are left out.
    pub fn watched_sources(&self) -> Vec<(usize, PathBuf)> {
        (0..self.project.workbooks.len())
            .filter(|&b| self.watches_source(b))
            .filter_map(|b| self.source_file(b).ok().map(|p| (b, p)))
            .collect()
    }

    /// The reload itself, inside a transaction: reads `path` and updates sheet `book`; with
    /// `replace`, missing columns are an error and `path` becomes the source.
    fn reload_from(&mut self, book: usize, path: &Path, replace: bool) -> OpResult<Reloaded> {
        let settings = self
            .remembered_import_options(path)
            .map(ImportSettings::from_json)
            .unwrap_or_default();
        let mut tables = read_tables(path, &settings.csv, &settings.mat)
            .map_err(|e| format!("Could not read {}: {e}", path.display()))?;
        if tables.is_empty() {
            return Err(format!("{} contains no data.", path.display()));
        }
        let p = &self.project;
        let wb = &p.workbooks[book];
        let sheet_of = |meta: &[(String, String)]| {
            meta.iter()
                .find(|(k, _)| k == "sheet")
                .map(|(_, v)| v.clone())
        };
        let index = match sheet_of(&wb.metadata) {
            _ if tables.len() == 1 => Some(0),
            Some(sh) => tables
                .iter()
                .position(|t| sheet_of(&t.metadata).as_ref() == Some(&sh)),
            None => p
                .sheets_of(book)
                .iter()
                .position(|&b| b == book)
                .filter(|&i| i < tables.len()),
        }
        .ok_or_else(|| {
            format!(
                "{} has no sheet that matches {}.",
                path.display(),
                wb.sheet_name()
            )
        })?;
        let imp = tables.swap_remove(index);
        let id = wb.doc.id;
        let name = wb.name.clone();
        // Columns made by formulas or analyses are made again, not read.
        let made: HashSet<&str> = p
            .operations
            .iter()
            .filter(|r| r.inputs.sheet == id)
            .flat_map(|r| r.outputs.iter().map(String::as_str))
            .collect();
        let replaceable: Vec<bool> = wb
            .columns
            .iter()
            .map(|c| c.meta.formula.is_none() && !made.contains(c.meta.short_name.as_str()))
            .collect();
        let mut used = vec![false; wb.columns.len()];
        let mut targets = Vec::new();
        for col in &imp.columns {
            let t = match_column(col, wb, &replaceable, &used);
            if let Some(i) = t {
                used[i] = true;
            }
            targets.push(t);
        }
        let gone: Vec<usize> = (0..wb.columns.len())
            .filter(|&i| replaceable[i] && !used[i])
            .collect();
        if replace && !gone.is_empty() {
            let list: Vec<String> = gone.iter().map(|&i| column_label(&wb.columns[i])).collect();
            return Err(format!(
                "Nothing was replaced: {} has no column matching {}. Columns are matched by long name, then by short name.",
                path.display(),
                list.join(", ")
            ));
        }
        let still_used = |i: usize| {
            let c = wb.columns[i].meta.short_name.as_str();
            !p.plots_using(id, &[c]).is_empty()
                || p.operations.iter().any(|r| {
                    r.inputs.sheet == id
                        && (r.inputs.columns.iter().any(|x| x == c)
                            || r.inputs.x.as_deref() == Some(c))
                })
        };
        let (kept, removed): (Vec<usize>, Vec<usize>) =
            gone.into_iter().partition(|&i| still_used(i));
        let mut out = Reloaded {
            book,
            path: path.to_path_buf(),
            rows: imp.columns.iter().map(Column::len).max().unwrap_or(0),
            ..Reloaded::default()
        };
        out.kept = kept
            .iter()
            .map(|&i| wb.columns[i].meta.short_name.clone())
            .collect();
        out.removed = removed
            .iter()
            .map(|&i| wb.columns[i].meta.short_name.clone())
            .collect();
        let mut changed = Vec::new();
        let wb = &mut self.project.workbooks[book];
        let mut appended = Vec::new();
        for (col, t) in imp.columns.into_iter().zip(targets) {
            match t {
                Some(i) => {
                    let old = &wb.columns[i];
                    let mut meta = old.meta.clone();
                    if !col.meta.long_name.trim().is_empty() {
                        meta.long_name.clone_from(&col.meta.long_name);
                    }
                    let mut new = col.with_meta(meta);
                    new.share_storage_with(old);
                    if &new != old {
                        out.changed.push(old.meta.short_name.clone());
                        changed.push(ColKey::new(&name, &old.meta.short_name));
                        wb.columns[i] = new;
                    }
                }
                None => appended.push(col),
            }
        }
        for i in removed.into_iter().rev() {
            let c = wb.columns.remove(i);
            changed.push(ColKey::new(&name, &c.meta.short_name));
        }
        for mut col in appended {
            if wb.column(&col.meta.short_name).is_some() {
                col.meta.short_name = (0..)
                    .map(novaplot_io::csv::short_name)
                    .find(|n| wb.column(n).is_none())
                    .expect("infinite names");
            }
            out.added.push(col.meta.short_name.clone());
            changed.push(ColKey::new(&name, &col.meta.short_name));
            wb.columns.push(col);
        }
        // The file's information, with the source (the new one if replaced) and the watch flag.
        let watch = wb.metadata.iter().find(|(k, _)| k == WATCH_SOURCE).cloned();
        let file = if replace {
            path.display().to_string()
        } else {
            wb.metadata
                .iter()
                .find(|(k, _)| k == "file")
                .map_or_else(|| path.display().to_string(), |(_, v)| v.clone())
        };
        let mut metadata = vec![("file".to_owned(), file)];
        metadata.extend(
            imp.metadata
                .into_iter()
                .filter(|(k, _)| k != "file" && k != WATCH_SOURCE),
        );
        metadata.extend(watch);
        wb.metadata = metadata;
        let recalc = self.recalc_changed(&changed);
        out.message = reload_message(&name, &out, recalc.summary(), replace);
        Ok(out)
    }
}

/// `B (Signal)`: a column's short name with its long name, if any.
fn column_label(c: &Column) -> String {
    let long = c.meta.long_name.trim();
    if long.is_empty() {
        c.meta.short_name.clone()
    } else {
        format!("{} ({long})", c.meta.short_name)
    }
}

/// The message of a reload of sheet `name`.
fn reload_message(name: &str, r: &Reloaded, recalc: Option<String>, replace: bool) -> String {
    let file = r.path.file_name().map_or_else(
        || r.path.display().to_string(),
        |f| f.to_string_lossy().into_owned(),
    );
    let mut msg = if replace {
        format!("Replaced the data of {name} with {file} ({} rows).", r.rows)
    } else {
        format!("Reloaded {name} from {file} ({} rows).", r.rows)
    };
    let list = |v: &[String]| v.join(", ");
    if r.changed.is_empty() && r.added.is_empty() && r.removed.is_empty() {
        msg.push_str(" Nothing changed.");
    }
    if !r.changed.is_empty() {
        msg.push_str(&format!(" Changed: {}.", list(&r.changed)));
    }
    if !r.added.is_empty() {
        msg.push_str(&format!(" Added: {}.", list(&r.added)));
    }
    if !r.removed.is_empty() {
        msg.push_str(&format!(" Removed: {}.", list(&r.removed)));
    }
    if !r.kept.is_empty() {
        msg.push_str(&format!(
            " Kept {} (no longer in the file, but still used).",
            list(&r.kept)
        ));
    }
    if let Some(s) = recalc {
        msg.push(' ');
        msg.push_str(&s);
    }
    msg
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::operations::Inputs;
    use crate::project::Project;

    /// A fresh folder for the files of test `name`.
    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("novaplot-reload-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// A session with `text` imported from `data.csv` in the folder of test `name`.
    fn imported(name: &str, text: &str) -> (Session, PathBuf) {
        let path = dir(name).join("data.csv");
        std::fs::write(&path, text).unwrap();
        let mut s = Session::new(Project::empty());
        s.import_file(&path, false).unwrap();
        (s, path)
    }

    #[test]
    fn reload_reads_new_values_and_updates_formulas_and_operations() {
        let (mut s, path) = imported("values", "Time,Signal\n0,1\n1,2\n2,3\n");
        s.add_column(0, "Double", "", Some("col(B)*2")).unwrap();
        let id = s.project.workbooks[0].doc.id;
        s.run_operation("smooth", Inputs::column(id, "B"), json!({}))
            .unwrap();
        let smoothed = s.project.operations[0].outputs[0].clone();
        let before = s.project.workbooks[0]
            .column(&smoothed)
            .unwrap()
            .to_f64_vec();
        s.project.workbooks[0].columns[1].meta.units = "V".into();
        std::fs::write(&path, "Time,Signal\n0,10\n1,20\n2,30\n").unwrap();
        let undo = s.history.undo_len();
        let r = s.reload(0).unwrap();
        assert_eq!(r.changed, ["B"], "{}", r.message);
        assert!(r.added.is_empty() && r.removed.is_empty());
        assert!(r.message.contains("Changed: B."), "{}", r.message);
        let wb = &s.project.workbooks[0];
        assert_eq!(wb.column("B").unwrap().to_f64_vec(), [10.0, 20.0, 30.0]);
        assert_eq!(wb.column("B").unwrap().meta.units, "V", "properties stay");
        assert_eq!(wb.column("C").unwrap().to_f64_vec(), [20.0, 40.0, 60.0]);
        assert_ne!(wb.column(&smoothed).unwrap().to_f64_vec(), before);
        // One undo step brings the old values back.
        assert_eq!(s.history.undo_len(), undo + 1);
        s.execute("edit.undo").unwrap();
        let wb = &s.project.workbooks[0];
        assert_eq!(wb.column("B").unwrap().to_f64_vec(), [1.0, 2.0, 3.0]);
        // Reloading an unchanged file changes nothing.
        s.execute("edit.redo").unwrap();
        let r = s.reload(0).unwrap();
        assert!(r.message.contains("Nothing changed"), "{}", r.message);
    }

    #[test]
    fn reload_matches_by_long_name_and_reports_added_and_removed_columns() {
        let (mut s, path) = imported("columns", "Time,Signal,Noise\n0,1,5\n1,2,6\n");
        s.add_column(0, "Sum", "", Some("col(B)+1")).unwrap();
        // Signal moved, Noise is gone, Extra is new.
        std::fs::write(&path, "Signal,Time,Extra\n7,0,9\n8,1,9\n").unwrap();
        let r = s.reload(0).unwrap();
        let wb = &s.project.workbooks[0];
        assert_eq!(wb.column("B").unwrap().to_f64_vec(), [7.0, 8.0]);
        assert_eq!(wb.column("A").unwrap().to_f64_vec(), [0.0, 1.0]);
        assert_eq!(r.removed, ["C"]);
        // Extra is a new column (not Noise again): it takes the short name C that is free now,
        // and the formula column D keeps its name and is recalculated.
        assert_eq!(r.added, ["C"]);
        assert_eq!(wb.columns.last().unwrap().meta.long_name, "Extra");
        assert_eq!(wb.column("C").unwrap().to_f64_vec(), [9.0, 9.0]);
        assert_eq!(wb.column("D").unwrap().to_f64_vec(), [8.0, 9.0]);
        assert!(r.message.contains("Removed: C.") && r.message.contains("Added: C."));
    }

    #[test]
    fn plotted_columns_missing_in_the_file_are_kept() {
        let (mut s, path) = imported("kept", "Time,Signal,Noise\n0,1,5\n1,2,6\n");
        s.add_graph(novaplot_plot::Graph::default());
        s.add_plot(0, 0, 0, "A", "C", novaplot_plot::PlotKind::default())
            .unwrap();
        std::fs::write(&path, "Time,Signal\n0,1\n1,2\n").unwrap();
        let r = s.reload(0).unwrap();
        assert_eq!(r.kept, ["C"]);
        assert!(r.removed.is_empty());
        assert!(s.project.workbooks[0].column("C").is_some());
    }

    #[test]
    fn replace_source_needs_the_same_columns_and_becomes_the_source() {
        let (mut s, _) = imported("replace", "Time,Signal\n0,1\n1,2\n");
        let d = dir("replace");
        let bad = d.join("bad.csv");
        std::fs::write(&bad, "Other\n1\n").unwrap();
        let before = s.project.clone();
        let e = s.replace_source(0, &bad).unwrap_err();
        assert!(
            e.contains("Nothing was replaced") && e.contains("(Time)"),
            "{e}"
        );
        assert_eq!(s.project, before);
        let next = d.join("next.csv");
        std::fs::write(&next, "Time,Signal\n0,4\n1,5\n2,6\n").unwrap();
        let r = s.replace_source(0, &next).unwrap();
        assert_eq!(r.rows, 3, "{}", r.message);
        assert_eq!(s.source_file(0).unwrap(), next);
        assert_eq!(
            s.project.workbooks[0].column("B").unwrap().to_f64_vec(),
            [4.0, 5.0, 6.0]
        );
        assert!(s.replace_source(0, &d.join("missing.csv")).is_err());
    }

    #[test]
    fn watch_flag_is_kept_by_a_reload_and_lists_the_watched_files() {
        let (mut s, path) = imported("watch", "Time,Signal\n0,1\n");
        assert!(!s.watches_source(0));
        s.set_watch_source(0, true).unwrap();
        assert!(s.watches_source(0));
        assert_eq!(s.watched_sources(), [(0, path.clone())]);
        std::fs::write(&path, "Time,Signal\n0,2\n").unwrap();
        s.reload(0).unwrap();
        assert!(s.watches_source(0));
        s.set_watch_source(0, false).unwrap();
        assert!(s.watched_sources().is_empty());
    }

    #[test]
    fn sheets_without_a_file_cannot_be_reloaded() {
        let mut s = Session::new(Project::demo());
        let e = s.reload(0).unwrap_err();
        assert!(e.contains("not imported from a file"), "{e}");
        assert!(s.set_watch_source(0, true).is_err());
    }
}
