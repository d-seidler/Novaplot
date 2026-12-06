//! References: a document shown in folders other than its home (`docs/design/data-flow.md`,
//! option b). The document stays one document (editing it anywhere changes it everywhere);
//! each folder it is shown in has its own frame ([`DocInfo::also`]).
//!
//! Showing and removing a reference, unlinking one (it becomes an independent copy) and the
//! two ways of deleting a referenced document are one undo step each.

use novaplot_core::doc::{Frame, Placement, normalize_folder};
use novaplot_core::{DocId, DocInfo};

use crate::frames::folder_place;
use crate::identity::DocRef;
use crate::{OpResult, Project, Session};

impl Project {
    /// The kind and name of document `id` as it appears in a message (`workbook Book1`,
    /// `graph Graph1`, `note Note1`); for a sheet its workbook.
    pub fn doc_title(&self, id: DocId) -> Option<String> {
        Some(match self.find(id)? {
            DocRef::Sheet(i) => format!("workbook {}", self.workbooks[i].book_name()),
            DocRef::Graph(i) => format!("graph {}", self.graphs[i].name),
            DocRef::Note(i) => format!("note {}", self.notes[i].name),
        })
    }
}

/// The message for a document id that does not exist.
fn no_doc(id: DocId) -> String {
    format!("There is no document with id {id}.")
}

impl Session {
    /// The document that holds the frames of `id` (for a sheet: its workbook's first sheet),
    /// its title and its identity.
    fn reference_target(&self, id: DocId) -> OpResult<(DocId, String, DocInfo)> {
        let owner = self.project.frame_owner(id).ok_or_else(|| no_doc(id))?;
        let title = self.project.doc_title(owner).ok_or_else(|| no_doc(id))?;
        let info = self.project.frame_info(owner).ok_or_else(|| no_doc(id))?;
        Ok((owner, title, info.clone()))
    }

    /// Shows document `id` (for a sheet: its workbook) in `folder` too, as a reference: the
    /// same document, with its own frame there (placed when the folder is shown). Its home
    /// folder stays. One undo step.
    pub fn show_in_folder(&mut self, id: DocId, folder: &str) -> OpResult {
        let folder = normalize_folder(folder);
        let (owner, title, info) = self.reference_target(id)?;
        let place = folder_place(&folder);
        if info.folder == folder {
            return Ok(format!("The home folder of {title} is {place} already."));
        }
        if info.placement(&folder).is_some() {
            return Ok(format!("{place} shows {title} already."));
        }
        self.transact("Show in folder", None, |s| {
            if let Some(d) = s.project.frame_info_mut(owner) {
                d.also.push(Placement {
                    folder: folder.clone(),
                    frame: None,
                });
            }
            Ok(format!(
                "Showing {title} in {place} too; its home stays {}.",
                folder_place(&info.folder)
            ))
        })
    }

    /// Removes the reference of document `id` from `folder`; the document stays in its home
    /// and its other folders. Refused for the home folder. One undo step.
    pub fn remove_from_folder(&mut self, id: DocId, folder: &str) -> OpResult {
        let folder = normalize_folder(folder);
        let (owner, title, info) = self.reference_target(id)?;
        let place = folder_place(&folder);
        if info.folder == folder {
            return Err(format!(
                "This is the home folder of {title} ({place}): move it or delete it."
            ));
        }
        if info.placement(&folder).is_none() {
            return Err(format!("There is no reference of {title} in {place}."));
        }
        self.transact("Remove from folder", None, |s| {
            if let Some(d) = s.project.frame_info_mut(owner) {
                d.also.retain(|p| p.folder != folder);
            }
            Ok(format!(
                "Removed {title} from {place}; it stays in {}.",
                folder_place(&info.folder)
            ))
        })
    }

    /// Turns the reference of document `id` in `folder` into an independent copy filed there
    /// (a new document with its own id and name, at the reference's frame); the original
    /// loses that reference. A workbook is copied with all its sheets. One undo step. Returns
    /// the copy's id and a message.
    pub fn unlink(&mut self, id: DocId, folder: &str) -> OpResult<(DocId, String)> {
        let folder = normalize_folder(folder);
        let (owner, title, info) = self.reference_target(id)?;
        let place = folder_place(&folder);
        if info.folder == folder {
            return Err(format!(
                "This is the home folder of {title} ({place}): only a reference in another folder can be unlinked."
            ));
        }
        let frame = info
            .placement(&folder)
            .ok_or_else(|| format!("There is no reference of {title} in {place}."))?
            .frame;
        self.transact("Unlink", None, |s| {
            if let Some(d) = s.project.frame_info_mut(owner) {
                d.also.retain(|p| p.folder != folder);
            }
            let (new, name) = s.push_copy(owner, &folder, frame)?;
            Ok((
                new,
                format!("Unlinked {title} in {place}: it is the independent copy {name} there."),
            ))
        })
    }

    /// Deletes document `id` (for a sheet: its workbook) with all its references, as
    /// [`delete_workbook`](Self::delete_workbook), [`delete_graph`](Self::delete_graph) or
    /// [`delete_note`](Self::delete_note) do. One undo step.
    pub fn delete_everywhere(&mut self, id: DocId) -> OpResult {
        let n = self.project.placements_of(id).len();
        let extra = if n == 0 {
            String::new()
        } else {
            format!(" It was also shown in {n} other folder(s).")
        };
        self.delete_doc_after(id, None, move |_| Ok(extra))
    }

    /// Deletes document `id` (for a sheet: its workbook), after each folder it is shown in
    /// as a reference got an independent copy of it there ([`unlink`](Self::unlink)). One
    /// undo step.
    pub fn delete_unlinking_others(&mut self, id: DocId) -> OpResult {
        let (owner, _, info) = self.reference_target(id)?;
        let others = info.also;
        self.delete_doc_after(owner, Some("Unlink and delete"), move |s| {
            let mut copies = Vec::new();
            for p in &others {
                let (_, name) = s.push_copy(owner, &p.folder, p.frame)?;
                copies.push(format!("{name} in {}", folder_place(&p.folder)));
            }
            Ok(if copies.is_empty() {
                String::new()
            } else {
                format!(" Independent copies: {}.", copies.join(", "))
            })
        })
    }

    /// Deletes document `id` as the undo step `label` (default: that of its kind), running
    /// `first` before in the same step.
    fn delete_doc_after(
        &mut self,
        id: DocId,
        label: Option<&str>,
        first: impl FnOnce(&mut Self) -> OpResult<String>,
    ) -> OpResult {
        match self.project.find(id).ok_or_else(|| no_doc(id))? {
            DocRef::Sheet(i) => {
                self.delete_workbook_after(i, label.unwrap_or("Delete workbook"), first)
            }
            DocRef::Graph(i) => self.delete_graph_after(i, label.unwrap_or("Delete graph"), first),
            DocRef::Note(i) => self.delete_note_after(i, label.unwrap_or("Delete note"), first),
        }
    }

    /// Adds an independent copy of document `id` (a workbook with all its sheets) filed in
    /// `folder` with `frame` and without references, under a new name; returns its id and
    /// name. Part of the caller's undo step.
    fn push_copy(
        &mut self,
        id: DocId,
        folder: &str,
        frame: Option<Frame>,
    ) -> OpResult<(DocId, String)> {
        let doc = DocInfo {
            folder: folder.to_owned(),
            ..DocInfo::default()
        };
        let (at, name) = match self.project.find(id).ok_or_else(|| no_doc(id))? {
            DocRef::Sheet(i) => {
                let (name, mut copies) = self.workbook_copy(i)?;
                for c in &mut copies {
                    c.doc = doc.clone();
                }
                if let Some(c) = copies.first_mut() {
                    c.doc.frame = frame;
                }
                let first = self.project.workbooks.len();
                self.project.workbooks.extend(copies);
                self.formulas
                    .recalculate_all(&mut self.project, Some(&name));
                (DocRef::Sheet(first), name)
            }
            DocRef::Graph(i) => {
                let mut g = self.project.graphs[i].clone();
                g.name = self.project.unique_graph_name();
                g.doc = DocInfo { frame, ..doc };
                let name = g.name.clone();
                self.project.graphs.push(g);
                (DocRef::Graph(self.project.graphs.len() - 1), name)
            }
            DocRef::Note(i) => {
                let mut n = self.project.notes[i].clone();
                n.name = self.project.unique_note_name();
                n.doc = DocInfo { frame, ..doc };
                let name = n.name.clone();
                self.project.notes.push(n);
                (DocRef::Note(self.project.notes.len() - 1), name)
            }
        };
        self.project.assign_ids();
        Ok((self.project.id_of(at), name))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use novaplot_core::doc::FrameState;

    /// A session whose first workbook has two sheets, with the frames of the top level placed.
    fn session() -> (Session, DocId, DocId) {
        let mut s = Session::new(Project::demo());
        s.add_sheet(0, Some("Raw")).unwrap();
        s.place_frames("");
        s.mark_saved();
        let (book, graph) = (s.project.workbooks[0].doc.id, s.project.graphs[0].doc.id);
        (s, book, graph)
    }

    /// A reference shows the same document in another folder with its own frame, is one undo
    /// step each way, and cannot remove the home.
    #[test]
    fn show_and_remove_a_reference() {
        let (mut s, book, _) = session();
        let second = s.project.workbooks[1].doc.id;
        let home = s.project.frame(book).unwrap();
        let msg = s.show_in_folder(second, " Ch1/ ").unwrap();
        assert!(msg.contains("Book1") && msg.contains("folder Ch1"), "{msg}");
        assert_eq!(s.history.undo_label(), Some("Show in folder"));
        assert!(s.is_modified());
        assert_eq!(s.project.placements_of(second), ["Ch1"]);
        assert!(s.project.is_reference_in(book, "Ch1"));
        assert!(!s.project.is_reference_in(book, ""));
        assert_eq!(s.project.frame_docs("Ch1"), [book]);
        assert_eq!(s.project.folders(), ["Ch1"]);
        assert!(
            s.project.workbooks[1].doc.also.is_empty(),
            "on the first sheet"
        );

        // Shown twice or in its home: nothing changes.
        let steps = s.history.undo_len();
        assert!(s.show_in_folder(book, "Ch1").unwrap().contains("already"));
        assert!(s.show_in_folder(book, "").unwrap().contains("home"));
        assert_eq!(s.history.undo_len(), steps);

        // Its own frame there; the home frame stays.
        assert_eq!(s.place_frames("Ch1"), 1);
        s.move_frame_in(book, "Ch1", [500, 400, 300, 200]).unwrap();
        s.set_frame_state_in(book, "Ch1", FrameState::Minimized)
            .unwrap();
        s.raise_frame_in(book, "Ch1").unwrap();
        let there = s.project.frame_in(book, "Ch1").unwrap();
        assert_eq!(there.rect, [500, 400, 300, 200]);
        assert_eq!(there.state, FrameState::Minimized);
        assert_eq!(s.frames_in("Ch1"), [(book, there)]);
        assert_eq!(s.project.frame(book), Some(home));
        assert_eq!(s.project.frame_in(book, ""), Some(home));
        assert_eq!(s.history.undo_len(), steps + 1, "moving the reference");
        assert!(s.move_frame_in(book, "Ch2", [0, 0, 1, 1]).is_err());
        assert!(
            s.set_frame_state_in(book, "Ch2", FrameState::Hidden)
                .unwrap_err()
                .contains("not shown in folder Ch2")
        );

        let e = s.remove_from_folder(book, "").unwrap_err();
        assert!(e.contains("home folder"), "{e}");
        assert!(s.remove_from_folder(book, "Ch2").is_err());
        assert!(s.remove_from_folder(DocId(999), "Ch1").is_err());
        s.remove_from_folder(book, "Ch1").unwrap();
        assert_eq!(s.history.undo_label(), Some("Remove from folder"));
        assert!(s.project.frame_docs("Ch1").is_empty());

        // Undo brings the reference back, then undoes the move and the original link.
        s.execute("edit.undo").unwrap();
        assert_eq!(s.project.frame_in(book, "Ch1").unwrap().rect, there.rect);
        s.execute("edit.undo").unwrap();
        s.execute("edit.undo").unwrap();
        assert!(s.project.placements_of(book).is_empty());
    }

    /// Moving a reference restores its original rectangle on undo.
    #[test]
    fn undo_restores_reference_frames() {
        let (mut s, _, graph) = session();
        s.show_in_folder(graph, "Summary").unwrap();
        s.place_frames("Summary");
        s.transact("Rename", None, |s| {
            s.project.graphs[0].name = "After".into();
            Ok(String::new())
        })
        .unwrap();
        let before = s.project.frame_in(graph, "Summary").unwrap().rect;
        s.move_frame_in(graph, "Summary", [9, 9, 300, 300]).unwrap();
        s.execute("edit.undo").unwrap();
        assert_eq!(s.project.frame_in(graph, "Summary").unwrap().rect, before);
    }

    /// Folder operations know references: rename rewrites them, a folder with only references
    /// is empty and deleting it drops them, and moving into a folder with a reference makes it
    /// the home with the reference's frame.
    #[test]
    fn folder_operations_follow_references() {
        let (mut s, book, graph) = session();
        s.show_in_folder(book, "Report/Ch1").unwrap();
        s.show_in_folder(graph, "Report/Ch1").unwrap();
        assert_eq!(s.project.folders(), ["Report", "Report/Ch1"]);
        s.rename_folder("Report", "Paper").unwrap();
        assert_eq!(s.project.placements_of(book), ["Paper/Ch1"]);
        assert_eq!(s.project.folders(), ["Paper", "Paper/Ch1"]);

        s.place_frames("Paper/Ch1");
        s.move_frame_in(graph, "Paper/Ch1", [700, 0, 400, 300])
            .unwrap();
        s.set_folder(graph, "Paper/Ch1").unwrap();
        let g = &s.project.graphs[0].doc;
        assert_eq!(g.folder, "Paper/Ch1");
        assert!(g.also.is_empty());
        assert_eq!(g.frame.unwrap().rect, [700, 0, 400, 300]);
        s.execute("edit.undo").unwrap();

        // Only references left in the folder: it can be deleted, and they go with it.
        s.delete_folder("Paper").unwrap();
        assert!(s.project.placements_of(book).is_empty());
        assert!(s.project.placements_of(graph).is_empty());
        assert!(s.project.folders().is_empty());
        s.execute("edit.undo").unwrap();
        assert_eq!(s.project.placements_of(graph), ["Paper/Ch1"]);
    }

    /// Copies lose the references of their original; references in the home folder or twice
    /// in one folder are dropped.
    #[test]
    fn ids_keep_references_in_order() {
        let (mut s, _, graph) = session();
        s.show_in_folder(graph, "A").unwrap();
        let copy = s.project.graphs[0].clone();
        s.project.graphs.push(copy);
        let at = |folder: &str| Placement {
            folder: folder.into(),
            frame: None,
        };
        s.project.graphs[0].doc.also = vec![at("A"), at(""), at(" A/"), at("B")];
        s.project.assign_ids();
        assert_eq!(s.project.placements_of(graph), ["A", "B"]);
        assert!(s.project.graphs.last().unwrap().doc.also.is_empty());
    }

    /// Unlinking turns a reference into an independent copy there (a workbook with all its
    /// sheets) at the reference's frame; one undo step.
    #[test]
    fn unlink_makes_an_independent_copy() {
        let (mut s, book, graph) = session();
        s.show_in_folder(book, "Ch1").unwrap();
        s.place_frames("Ch1");
        let frame = s.project.frame_in(book, "Ch1");
        let (sheets, graphs) = (s.project.workbooks.len(), s.project.graphs.len());
        assert!(s.unlink(book, "").unwrap_err().contains("home folder"));
        assert!(s.unlink(book, "Ch2").unwrap_err().contains("no reference"));
        let (copy, msg) = s.unlink(book, "Ch1").unwrap();
        assert!(msg.contains("Book2"), "{msg}");
        assert_eq!(s.history.undo_label(), Some("Unlink"));
        assert_eq!(s.project.workbooks.len(), sheets + 2);
        assert!(s.project.placements_of(book).is_empty());
        let i = s.project.sheet_pos(copy).unwrap();
        assert_eq!(s.project.workbooks[i].name, "Book2");
        assert_eq!(s.project.workbooks[i + 1].name, "[Book2]Raw");
        assert_eq!(s.project.workbooks[i + 1].doc.folder, "Ch1");
        assert_eq!(s.project.frame(copy), frame);
        assert_eq!(s.project.frame_docs("Ch1"), [copy]);
        // Independent: a change of the copy does not reach the original.
        assert_ne!(copy, book);

        s.show_in_folder(graph, "Ch1").unwrap();
        let (gcopy, _) = s.unlink(graph, "Ch1").unwrap();
        assert_eq!(s.project.graphs.len(), graphs + 1);
        assert_eq!(s.project.graph(gcopy).unwrap().doc.folder, "Ch1");

        for _ in 0..3 {
            s.execute("edit.undo").unwrap();
        }
        assert_eq!(s.project.workbooks.len(), sheets);
        assert_eq!(s.project.placements_of(book), ["Ch1"]);
    }

    /// A referenced document is deleted everywhere, or after its other places got copies;
    /// one undo step each.
    #[test]
    fn delete_everywhere_or_unlinking_the_others() {
        let (mut s, book, graph) = session();
        s.show_in_folder(graph, "Ch1").unwrap();
        s.show_in_folder(graph, "Ch2").unwrap();
        let graphs = s.project.graphs.len();
        let msg = s.delete_everywhere(graph).unwrap();
        assert!(msg.contains("2 other folder"), "{msg}");
        assert_eq!(s.project.graphs.len(), graphs - 1);
        assert!(s.project.frame_docs("Ch1").is_empty());
        assert_eq!(s.history.undo_label(), Some("Delete graph"));
        s.execute("edit.undo").unwrap();
        assert_eq!(s.project.placements_of(graph), ["Ch1", "Ch2"]);

        let msg = s.delete_unlinking_others(graph).unwrap();
        assert!(msg.contains("Independent copies"), "{msg}");
        assert_eq!(s.history.undo_label(), Some("Unlink and delete"));
        assert!(s.project.graph(graph).is_none());
        assert_eq!(s.project.graphs.len(), graphs + 1);
        assert_eq!(s.project.frame_docs("Ch1").len(), 1);
        assert_eq!(s.project.frame_docs("Ch2").len(), 1);
        s.execute("edit.undo").unwrap();
        assert_eq!(s.project.graphs.len(), graphs);
        assert!(s.project.graph(graph).is_some());

        // A workbook: copied with its sheets, then deleted.
        s.show_in_folder(book, "Data").unwrap();
        let sheets = s.project.workbooks.len();
        s.delete_unlinking_others(book).unwrap();
        assert!(s.project.sheet(book).is_none());
        assert_eq!(s.project.workbooks.len(), sheets);
        assert!(s.project.workbooks.iter().all(|w| w.doc.folder == "Data"));
        assert!(s.delete_everywhere(DocId(999)).is_err());
    }

    /// References and their frames are saved with the project.
    #[test]
    fn references_are_saved() {
        let (mut s, book, _) = session();
        s.show_in_folder(book, "Ch1").unwrap();
        s.place_frames("Ch1");
        let bytes = crate::file::to_bytes(&s.project).unwrap();
        let back = crate::file::from_bytes(&bytes).unwrap();
        assert_eq!(back.placements_of(book), ["Ch1"]);
        assert_eq!(back.frame_in(book, "Ch1"), s.project.frame_in(book, "Ch1"));
        assert_eq!(back.frames_in("Ch1"), s.project.frames_in("Ch1"));
    }
}
