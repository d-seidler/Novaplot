//! Project explorer operations on a selection of document identities.

use crate::{DocId, DocRef, OpResult, Session};

/// A project edit applied to all selected documents in one undo step.
#[derive(Clone, Copy)]
pub enum DocumentEdit<'a> {
    /// Duplicate each document in its folder.
    Duplicate,
    /// Move each document to this folder.
    Folder(&'a str),
    /// Delete each document, optionally leaving independent copies at linked placements.
    Delete {
        /// Preserve documents in the other folders where they were shown.
        unlink_others: bool,
    },
}

impl Session {
    /// Edits distinct frame owners, including all sheets of each selected workbook. Validate
    /// identities before editing, then resolve indices anew as deletions shift the arrays.
    pub fn edit_documents(&mut self, ids: &[DocId], edit: DocumentEdit<'_>) -> OpResult {
        let mut owners = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for &id in ids {
            let owner = self
                .project
                .frame_owner(id)
                .ok_or_else(|| format!("There is no document with id {id}."))?;
            if seen.insert(owner) {
                owners.push(owner);
            }
        }
        if owners.is_empty() {
            return Err("Select one or more documents in the project panel.".into());
        }
        let label = match edit {
            DocumentEdit::Duplicate => "Duplicate documents",
            DocumentEdit::Folder(_) => "Move documents to folder",
            DocumentEdit::Delete { .. } => "Delete documents",
        };
        let active = (self.active_book, self.active_graph);
        let result = self.transact(label, None, |s| {
            s.editing_documents = true;
            let result = owners.iter().try_for_each(|&id| -> OpResult<()> {
                match edit {
                    DocumentEdit::Duplicate => match s.project.find(id).unwrap() {
                        DocRef::Sheet(i) => {
                            s.duplicate_workbook(i)?;
                        }
                        DocRef::Graph(i) => {
                            s.duplicate_graph(i)?;
                        }
                        DocRef::Note(i) => {
                            s.duplicate_note(i)?;
                        }
                    },
                    DocumentEdit::Folder(folder) => {
                        s.set_folder(id, folder)?;
                    }
                    DocumentEdit::Delete { unlink_others } => {
                        if unlink_others && !s.project.placements_of(id).is_empty() {
                            s.delete_unlinking_others(id)?;
                        } else {
                            s.delete_everywhere(id)?;
                        }
                    }
                }
                Ok(())
            });
            s.editing_documents = false;
            result?;
            Ok(format!("{label}: {}.", owners.len()))
        });
        if result.is_err() {
            (self.active_book, self.active_graph) = active;
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Project;

    #[test]
    fn document_ids_are_validated_and_workbook_sheets_are_one_target() {
        let mut s = Session::new(Project::demo());
        let sheet = s.add_sheet(0, Some("Raw")).unwrap();
        let book = s.project.workbooks[0].doc.id;
        let raw = s.project.workbooks[sheet].doc.id;
        let graph = s.project.graphs[0].doc.id;
        let before = s.project.clone();
        let steps = s.history.undo_len();
        assert!(
            s.edit_documents(&[book, DocId(u64::MAX)], DocumentEdit::Folder("Raw"))
                .is_err()
        );
        assert_eq!(s.history.undo_len(), steps);
        assert_eq!(s.project, before);
        s.edit_documents(
            &[raw, graph, book],
            DocumentEdit::Delete {
                unlink_others: false,
            },
        )
        .unwrap();
        assert!(s.project.workbooks.is_empty() && s.project.graphs.is_empty());
        assert_eq!(s.history.undo_len(), steps + 1);
        s.execute("edit.undo").unwrap();
        assert_eq!(s.project, before);
    }
}
