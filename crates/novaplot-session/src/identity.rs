//! Document identity and folders (ARCHITECTURE.md §2.1): every sheet and graph has a
//! [`DocId`] that stays the same across rename, reorder, undo and save/load, and a folder.
//!
//! File and UI indices follow each collection's order. Whatever
//! must keep pointing at a document while others change (tabs, report links, operation
//! records) stores the id and looks it up with [`Project::find`].

use std::collections::HashSet;

use novaplot_core::DocId;
use novaplot_core::doc::normalize_folder;

use crate::{OpResult, Project, Session, Workbook};
use novaplot_plot::Graph;

/// Where a document is: a sheet (index into [`Project::workbooks`]) or a graph (index into
/// [`Project::graphs`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DocRef {
    /// A sheet.
    Sheet(usize),
    /// A graph.
    Graph(usize),
    /// A note (index into [`Project::notes`]).
    Note(usize),
}

impl Project {
    /// Gives every sheet and graph that has no id, or an id an earlier document already has
    /// (a copy), the next free id, and puts the folders in their normal form; all sheets of a
    /// workbook share the folder of its first sheet. Ids are unique across sheets and graphs.
    /// Called after every operation and when a project is opened, so code that adds a
    /// document never has to.
    pub fn assign_ids(&mut self) {
        let reserved: HashSet<_> = self.doc_infos().map(|doc| doc.id).collect();
        let max = reserved.iter().max().map_or(0, |id| id.0);
        // Prefer IDs above the file's maximum. A file can already contain u64::MAX.
        let mut free = (max..u64::MAX)
            .map(|id| DocId(id + 1))
            .chain((1..=max).map(DocId).filter(|id| !reserved.contains(id)));
        let mut seen = HashSet::new();
        // A copy also loses the frame of its original, so it is placed beside it instead of
        // covering it, and its references: it is shown in its own folder only.
        fn assign<T: crate::Document>(
            docs: &mut crate::Documents<T>,
            seen: &mut HashSet<DocId>,
            free: &mut impl Iterator<Item = DocId>,
        ) {
            for i in 0..docs.len() {
                let info = docs[i].info();
                if info.id.is_unset() || !seen.insert(info.id) {
                    let doc = docs[i].info_mut();
                    if !doc.id.is_unset() {
                        doc.frame = None;
                        doc.also.clear();
                    }
                    doc.id = free.next().expect("available document ID");
                    seen.insert(doc.id);
                }
                let folder = normalize_folder(&docs[i].info().folder);
                if docs[i].info().folder != folder {
                    docs[i].info_mut().folder = folder;
                }
                if !docs[i].info().also.is_empty() {
                    let mut normalized = docs[i].info().clone();
                    normalize_placements(&mut normalized);
                    if &normalized != docs[i].info() {
                        *docs[i].info_mut() = normalized;
                    }
                }
            }
            docs.rekey();
        }
        assign(&mut self.workbooks, &mut seen, &mut free);
        assign(&mut self.graphs, &mut seen, &mut free);
        assign(&mut self.notes, &mut seen, &mut free);
        for i in 0..self.workbooks.len() {
            if !self.workbooks[i].is_first_sheet() {
                let first = self.sheets_of(i).first().copied();
                if let Some(f) = first.filter(|&f| f != i) {
                    if self.workbooks[i].doc.folder != self.workbooks[f].doc.folder {
                        self.workbooks[i].doc.folder = self.workbooks[f].doc.folder.clone();
                    }
                    if !self.workbooks[i].doc.also.is_empty() {
                        self.workbooks[i].doc.also.clear();
                    }
                }
            }
        }
        let mut kept: Vec<String> = self
            .kept_folders
            .iter()
            .map(|f| normalize_folder(f))
            .filter(|f| !f.is_empty())
            .collect();
        kept.sort();
        kept.dedup();
        if *self.kept_folders != kept {
            self.kept_folders = kept.into();
        }
    }

    /// Where the document with id `id` is now.
    pub fn find(&self, id: DocId) -> Option<DocRef> {
        if id.is_unset() {
            return None;
        }
        if let Some(i) = self.workbooks.position(id) {
            return Some(DocRef::Sheet(i));
        }
        if let Some(i) = self.graphs.position(id) {
            return Some(DocRef::Graph(i));
        }
        self.notes.position(id).map(DocRef::Note)
    }

    /// Index of the sheet with id `id`.
    pub fn sheet_pos(&self, id: DocId) -> Option<usize> {
        match self.find(id)? {
            DocRef::Sheet(i) => Some(i),
            _ => None,
        }
    }

    /// Index of the graph with id `id`.
    pub fn graph_pos(&self, id: DocId) -> Option<usize> {
        match self.find(id)? {
            DocRef::Graph(i) => Some(i),
            _ => None,
        }
    }

    /// The sheet with id `id`.
    pub fn sheet(&self, id: DocId) -> Option<&Workbook> {
        self.workbooks.by_id(id)
    }

    /// The graph with id `id`.
    pub fn graph(&self, id: DocId) -> Option<&Graph> {
        self.graphs.by_id(id)
    }

    /// The id of the document at `at` (unset if there is none there).
    pub fn id_of(&self, at: DocRef) -> DocId {
        match at {
            DocRef::Sheet(i) => self.workbooks.get(i).map(|w| w.doc.id),
            DocRef::Graph(i) => self.graphs.get(i).map(|g| g.doc.id),
            DocRef::Note(i) => self.notes.get(i).map(|n| n.doc.id),
        }
        .unwrap_or_default()
    }

    pub(crate) fn info_by_id(&self, id: DocId) -> Option<&novaplot_core::DocInfo> {
        self.sheet(id)
            .map(|w| &w.doc)
            .or_else(|| self.graph(id).map(|g| &g.doc))
            .or_else(|| self.note(id).map(|n| &n.doc))
    }

    /// The identities of all documents: sheets, graphs, notes.
    pub(crate) fn doc_infos(&self) -> impl Iterator<Item = &novaplot_core::DocInfo> {
        self.workbooks
            .iter()
            .map(|w| &w.doc)
            .chain(self.graphs.iter().map(|g| &g.doc))
            .chain(self.notes.iter().map(|n| &n.doc))
    }

    /// All folders that hold a document or a reference or are kept without one, with their
    /// parent folders, sorted.
    pub fn folders(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        let all = self
            .doc_infos()
            .flat_map(|d| {
                std::iter::once(d.folder.as_str()).chain(d.also.iter().map(|p| p.folder.as_str()))
            })
            .chain(self.kept_folders.iter().map(String::as_str));
        for f in all.filter(|f| !f.is_empty()) {
            let mut path = String::new();
            for level in f.split('/') {
                if !path.is_empty() {
                    path.push('/');
                }
                path.push_str(level);
                if !out.contains(&path) {
                    out.push(path.clone());
                }
            }
        }
        out.sort();
        out
    }

    /// Whether any workbook, graph or note is filed in `folder` or a folder below it
    /// (references shown there do not count).
    pub fn folder_has_documents(&self, folder: &str) -> bool {
        self.workbooks
            .iter()
            .map(|w| w.doc.folder.as_str())
            .chain(self.graphs.iter().map(|g| g.doc.folder.as_str()))
            .chain(self.notes.iter().map(|n| n.doc.folder.as_str()))
            .any(|f| in_folder(f, folder))
    }
}

/// Whether folder `f` is `folder` or below it (`""` holds everything).
fn in_folder(f: &str, folder: &str) -> bool {
    folder.is_empty()
        || f == folder
        || f.strip_prefix(folder)
            .is_some_and(|rest| rest.starts_with('/'))
}

/// `folder` with its leading part `from` replaced by `to`, if it is `from` or below it.
fn renamed_folder(folder: &str, from: &str, to: &str) -> Option<String> {
    if folder == from {
        Some(to.to_owned())
    } else {
        folder
            .strip_prefix(from)
            .filter(|rest| rest.starts_with('/'))
            .map(|rest| format!("{to}{rest}"))
    }
}

/// Puts the references of `doc` in order: folders in normal form, none in its home folder,
/// at most one per folder (the first is kept).
fn normalize_placements(doc: &mut novaplot_core::DocInfo) {
    let mut seen = HashSet::new();
    for p in &mut doc.also {
        p.folder = normalize_folder(&p.folder);
    }
    let home = doc.folder.clone();
    doc.also
        .retain(|p| p.folder != home && seen.insert(p.folder.clone()));
}

/// A folder name of one level: trimmed, not empty, without `/`.
fn folder_name(name: &str) -> OpResult {
    let name = name.trim();
    if name.is_empty() {
        return Err("A folder needs a name.".to_owned());
    }
    if name.contains('/') {
        return Err(format!(
            "A folder name cannot contain '/': {name}. Make the folder inside another one instead."
        ));
    }
    Ok(name.to_owned())
}

/// The path of folder `name` in folder `parent` (`""` for the top level).
pub fn child_folder(parent: &str, name: &str) -> String {
    normalize_folder(&format!("{parent}/{name}"))
}

impl Session {
    /// Makes folder `name` inside folder `parent` (`""` for the top level); it is kept while
    /// it holds no document. One undo step.
    pub fn new_folder(&mut self, parent: &str, name: &str) -> OpResult {
        let parent = normalize_folder(parent);
        if !parent.is_empty() && !self.project.folders().contains(&parent) {
            return Err(format!("There is no folder {parent}."));
        }
        let path = child_folder(&parent, &folder_name(name)?);
        if self.project.folders().contains(&path) {
            return Err(format!("There is already a folder {path}."));
        }
        self.transact("New folder", None, |s| {
            s.project.kept_folders.push(path.clone());
            Ok(format!("Made folder {path}."))
        })
    }

    /// Renames folder `folder` (its last level) to `name`; the documents, references and
    /// folders in it move with it. One undo step.
    pub fn rename_folder(&mut self, folder: &str, name: &str) -> OpResult {
        let folder = normalize_folder(folder);
        if folder.is_empty() || !self.project.folders().contains(&folder) {
            return Err(format!("There is no folder {folder}."));
        }
        let parent = folder.rsplit_once('/').map_or("", |(p, _)| p);
        let to = child_folder(parent, &folder_name(name)?);
        if to == folder {
            return Ok(format!("Folder {folder} keeps its name."));
        }
        if self.project.folders().contains(&to) {
            return Err(format!("There is already a folder {to}."));
        }
        self.relocate_folder(&folder, &to, "Rename folder")
            .map(|()| format!("Renamed folder {folder} to {to}."))
    }

    /// Moves folder `folder` with everything in it into folder `into` (`""`: the top level);
    /// it keeps its name. Refused into itself or a folder inside it, and if `into` already
    /// has a folder of that name. One undo step.
    pub fn move_folder(&mut self, folder: &str, into: &str) -> OpResult {
        let folder = normalize_folder(folder);
        let into = normalize_folder(into);
        let folders = self.project.folders();
        if folder.is_empty() || !folders.contains(&folder) {
            return Err(format!("There is no folder {folder}."));
        }
        if !into.is_empty() && !folders.contains(&into) {
            return Err(format!("There is no folder {into}."));
        }
        if !into.is_empty() && in_folder(&into, &folder) {
            return Err(format!(
                "Folder {folder} cannot be moved into itself or a folder inside it."
            ));
        }
        let name = folder.rsplit_once('/').map_or(folder.as_str(), |(_, n)| n);
        let to = child_folder(&into, name);
        if to == folder {
            return Ok(format!("Folder {folder} is already there."));
        }
        if folders.contains(&to) {
            return Err(format!("There is already a folder {to}."));
        }
        let place = if into.is_empty() {
            "the top level".to_owned()
        } else {
            into.clone()
        };
        self.relocate_folder(&folder, &to, "Move folder")
            .map(|()| format!("Moved folder {folder} to {place}."))
    }

    /// Gives folder `folder` and everything in it the path `to` (documents, linked copies,
    /// kept empty folders). One undo step named `label`.
    fn relocate_folder(&mut self, folder: &str, to: &str, label: &str) -> Result<(), String> {
        self.transact(label, None, |s| {
            let p = &mut s.project;
            let affected = |doc: &novaplot_core::DocInfo| {
                in_folder(&doc.folder, folder)
                    || doc.also.iter().any(|p| in_folder(&p.folder, folder))
            };
            let docs = p
                .workbooks
                .matching_mut(|w| affected(&w.doc))
                .map(|w| &mut w.doc)
                .chain(
                    p.graphs
                        .matching_mut(|g| affected(&g.doc))
                        .map(|g| &mut g.doc),
                )
                .chain(
                    p.notes
                        .matching_mut(|n| affected(&n.doc))
                        .map(|n| &mut n.doc),
                )
                .flat_map(|d| {
                    std::iter::once(&mut d.folder).chain(d.also.iter_mut().map(|p| &mut p.folder))
                })
                .chain(p.kept_folders.iter_mut());
            for f in docs {
                if let Some(new) = renamed_folder(f, folder, to) {
                    *f = new;
                }
            }
            Ok(String::new())
        })
        .map(|_| ())
    }

    /// Deletes folder `folder` and the empty folders in it; refused while a document is filed
    /// in it. References shown in it (or below it) are removed with it. One undo step.
    pub fn delete_folder(&mut self, folder: &str) -> OpResult {
        let folder = normalize_folder(folder);
        if folder.is_empty() || !self.project.folders().contains(&folder) {
            return Err(format!("There is no folder {folder}."));
        }
        if self.project.folder_has_documents(&folder) {
            return Err(format!(
                "Folder {folder} is not empty: move or delete its documents first."
            ));
        }
        self.transact("Delete folder", None, |s| {
            let p = &mut s.project;
            p.kept_folders.retain(|f| !in_folder(f, &folder));
            let affected = |doc: &novaplot_core::DocInfo| {
                doc.also.iter().any(|p| in_folder(&p.folder, &folder))
            };
            let docs = p
                .workbooks
                .matching_mut(|w| affected(&w.doc))
                .map(|w| &mut w.doc)
                .chain(
                    p.graphs
                        .matching_mut(|g| affected(&g.doc))
                        .map(|g| &mut g.doc),
                )
                .chain(
                    p.notes
                        .matching_mut(|n| affected(&n.doc))
                        .map(|n| &mut n.doc),
                );
            for d in docs {
                d.also.retain(|p| !in_folder(&p.folder, &folder));
            }
            Ok(format!("Deleted folder {folder}."))
        })
    }

    /// Files the document `id` in `folder` (`/` between levels; empty for the top level).
    /// A sheet moves with all sheets of its workbook; the folder it leaves is kept even if
    /// it is empty now. If the document is shown in `folder` as a reference, that becomes its
    /// home with the reference's frame. One undo step.
    pub fn set_folder(&mut self, id: DocId, folder: &str) -> OpResult {
        let folder = normalize_folder(folder);
        let at = self
            .project
            .find(id)
            .ok_or_else(|| format!("There is no document with id {id}."))?;
        let place = if folder.is_empty() {
            "the top level".to_owned()
        } else {
            format!("folder {folder}")
        };
        let old = match at {
            DocRef::Sheet(i) => self.project.workbooks[i].doc.folder.clone(),
            DocRef::Graph(i) => self.project.graphs[i].doc.folder.clone(),
            DocRef::Note(i) => self.project.notes[i].doc.folder.clone(),
        };
        if old == folder {
            return Ok(format!("It is in {place} already."));
        }
        self.transact("Move to folder", None, |s| {
            if !old.is_empty() {
                s.project.kept_folders.push(old.clone());
            }
            if let Some(info) = s.project.frame_info_mut(id)
                && let Some(k) = info.also.iter().position(|p| p.folder == folder)
            {
                info.frame = info.also.remove(k).frame;
            }
            match at {
                DocRef::Sheet(i) => {
                    for j in s.project.sheets_of(i) {
                        s.project.workbooks[j].doc.folder = folder.clone();
                    }
                    let book = s.project.workbooks[i].book_name().to_owned();
                    Ok(format!("Moved workbook {book} to {place}."))
                }
                DocRef::Graph(i) => {
                    s.project.graphs[i].doc.folder = folder.clone();
                    Ok(format!(
                        "Moved graph {} to {place}.",
                        s.project.graphs[i].name
                    ))
                }
                DocRef::Note(i) => {
                    s.project.notes[i].doc.folder = folder.clone();
                    Ok(format!(
                        "Moved note {} to {place}.",
                        s.project.notes[i].name
                    ))
                }
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ids are given once, survive rename, reorder, delete and undo, and copies get their own.
    #[test]
    fn ids_stay_with_their_document() {
        let mut s = Session::new(Project::demo());
        let book = s.project.workbooks[0].doc.id;
        let graph = s.project.graphs[0].doc.id;
        assert!(!book.is_unset() && !graph.is_unset() && book != graph);
        assert_eq!(s.project.find(graph), Some(DocRef::Graph(0)));

        // A second graph, then the first one deleted and brought back by undo.
        s.execute("graph.new").unwrap();
        let second = s.project.graphs.last().unwrap().doc.id;
        assert!(second != graph && second != book);
        s.project.graphs[0].name = "Renamed".into();
        s.project.graphs.swap(0, 1);
        assert_eq!(s.project.graph_pos(graph), Some(1));
        assert_eq!(s.project.graph(graph).unwrap().name, "Renamed");

        // A copy (as a duplicate makes it) gets a new id, the original keeps its own.
        let copy = s.project.graphs[1].clone();
        s.project.graphs.push(copy);
        s.project.assign_ids();
        assert_eq!(s.project.graph_pos(graph), Some(1));
        assert_ne!(s.project.graphs[2].doc.id, graph);
        assert_eq!(
            s.project.id_of(DocRef::Graph(2)),
            s.project.graphs[2].doc.id
        );
        assert_eq!(s.project.id_of(DocRef::Graph(9)), DocId::default());
        assert_eq!(s.project.find(DocId::default()), None);
    }

    /// Folders: normal form, shared by the sheets of a workbook, listed with their parents,
    /// one undo step.
    #[test]
    fn documents_are_filed_in_folders() {
        let mut s = Session::new(Project::demo());
        s.add_sheet(0, Some("Raw")).unwrap();
        let book = s.project.workbooks[0].doc.id;
        let graph = s.project.graphs[0].doc.id;
        let msg = s.set_folder(book, " Sample A // raw/ ").unwrap();
        assert!(msg.contains("Sample A/raw"), "{msg}");
        for i in s.project.sheets_of(0) {
            assert_eq!(s.project.workbooks[i].doc.folder, "Sample A/raw");
        }
        s.set_folder(graph, "Figures").unwrap();
        assert_eq!(s.project.folders(), ["Figures", "Sample A", "Sample A/raw"]);
        s.execute("edit.undo").unwrap();
        assert_eq!(s.project.graphs[0].doc.folder, "");
        assert!(s.set_folder(DocId(999), "x").unwrap_err().contains("999"));
    }

    /// A folder moves into another with its documents, linked copies and subfolders, keeps
    /// its name, and is one undo step; never into itself, below itself or onto a name taken.
    #[test]
    fn folders_move_into_other_folders() {
        let mut s = Session::new(Project::demo());
        let book = s.project.workbooks[0].doc.id;
        let graph = s.project.graphs[0].doc.id;
        for (parent, name) in [("", "Runs"), ("Runs", "Old"), ("", "Archive"), ("", "Old")] {
            s.new_folder(parent, name).unwrap();
        }
        s.set_folder(book, "Runs/Old").unwrap();
        s.show_in_folder(graph, "Runs").unwrap();

        s.move_folder("Runs", "Archive").unwrap();
        assert_eq!(s.history.undo_label(), Some("Move folder"));
        assert_eq!(s.project.workbooks[0].doc.folder, "Archive/Runs/Old");
        assert!(
            s.project.graphs[0].doc.is_shown_in("Archive/Runs"),
            "linked copy moves too"
        );
        assert!(s.project.folders().contains(&"Archive/Runs/Old".to_owned()));
        assert!(!s.project.folders().contains(&"Runs".to_owned()));

        // Back to the top level; a subfolder alone, too.
        s.move_folder("Archive/Runs/Old", "Archive").unwrap();
        assert_eq!(s.project.workbooks[0].doc.folder, "Archive/Old");
        assert!(
            s.move_folder("Archive/Old", "")
                .unwrap_err()
                .contains("already")
        );
        assert!(
            s.move_folder("Archive", "Archive/Runs")
                .unwrap_err()
                .contains("itself")
        );
        assert!(
            s.move_folder("Archive", "Archive")
                .unwrap_err()
                .contains("itself")
        );
        assert!(
            s.move_folder("Archive/Runs", "Archive")
                .unwrap()
                .contains("already there")
        );
        assert!(s.move_folder("", "Archive").is_err());
        assert!(s.move_folder("Archive", "Nowhere").is_err());

        for _ in 0..2 {
            s.execute("edit.undo").unwrap();
        }
        assert_eq!(s.project.workbooks[0].doc.folder, "Runs/Old");
        assert!(s.project.graphs[0].doc.is_shown_in("Runs"));
    }

    /// Folders are made, renamed (with their documents and subfolders) and deleted when
    /// empty, each as one undo step; a folder a move leaves empty is kept.
    #[test]
    fn folders_are_made_renamed_and_deleted() {
        let mut s = Session::new(Project::demo());
        let book = s.project.workbooks[0].doc.id;
        s.new_folder("", "Runs").unwrap();
        assert_eq!(s.project.folders(), ["Runs"]);
        assert_eq!(s.history.undo_label(), Some("New folder"));
        assert!(s.new_folder("", " Runs ").unwrap_err().contains("already"));
        assert!(s.new_folder("", "a/b").unwrap_err().contains("'/'"));
        assert!(s.new_folder("", "  ").is_err());
        assert!(
            s.new_folder("Nowhere", "x")
                .unwrap_err()
                .contains("Nowhere")
        );
        s.new_folder("Runs", "Old").unwrap();
        s.set_folder(book, "Runs/Old").unwrap();

        // Renaming moves the documents and subfolders along.
        assert!(s.rename_folder("Runs", "Runs").is_ok());
        s.rename_folder("Runs", "Series").unwrap();
        assert_eq!(s.project.folders(), ["Series", "Series/Old"]);
        assert_eq!(s.project.workbooks[0].doc.folder, "Series/Old");
        assert!(s.rename_folder("Series/Old", "").is_err());
        assert!(s.rename_folder("", "x").is_err());

        // A folder with a document is not deleted; once the document left, it is.
        assert!(s.delete_folder("Series").unwrap_err().contains("not empty"));
        s.set_folder(book, "").unwrap();
        assert_eq!(s.project.folders(), ["Series", "Series/Old"], "kept");
        s.delete_folder("Series").unwrap();
        assert!(s.project.folders().is_empty());
        assert_eq!(s.history.undo_label(), Some("Delete folder"));
        s.execute("edit.undo").unwrap();
        assert_eq!(s.project.folders(), ["Series", "Series/Old"]);
        for _ in 0..2 {
            s.execute("edit.undo").unwrap();
        }
        assert_eq!(s.project.folders(), ["Runs", "Runs/Old"]);
        assert_eq!(s.project.workbooks[0].doc.folder, "Runs/Old");

        // Kept folders are saved with the project.
        let bytes = crate::file::to_bytes(&s.project).unwrap();
        let back = crate::file::from_bytes(&bytes).unwrap();
        assert_eq!(back.folders(), ["Runs", "Runs/Old"]);
    }
}
