//! Notes: the third kind of document besides workbooks and graphs (ROADMAP WS-3).
//!
//! A note stores Markdown as a string, including equations and links to other documents
//! of the project. Its syntax is parsed by [`novaplot_text::note`]. It has an id from the same
//! [`DocId`] space as sheets and graphs, a folder and a frame on the workspace canvas, and is
//! saved in the project manifest (format 5).

use novaplot_core::DocId;
use novaplot_core::doc::normalize_folder;
use serde::{Deserialize, Serialize};

use crate::identity::DocRef;
use crate::{OpResult, Project, Session};

/// A note: a named text document.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Note {
    /// Id, folder and frame of the note.
    #[serde(skip_serializing_if = "novaplot_core::DocInfo::is_empty")]
    pub doc: novaplot_core::DocInfo,
    /// Unique name among the notes (`Note1`, …).
    pub name: String,
    /// Markdown source of the note.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub text: String,
}

novaplot_core::inspectable!(Note, "Note", "A Markdown document in the project.", {
    essentials ["name", "text"]
    props {
        name: "Name", "Name used in document links.", section = Data;
        text: "Text", "Markdown content of the note.", kind = novaplot_core::props::PropKind::Text { multiline: true }, section = Data;
    }
    children {}
    lists {}
});

/// The names in the `[[Document name]]` links of `text`, in order (trimmed, without empty
/// ones).
pub fn note_links(text: &str) -> Vec<String> {
    novaplot_text::note::links(text)
        .into_iter()
        .map(str::to_owned)
        .collect()
}

impl Project {
    /// The next free name `NoteN`.
    pub fn unique_note_name(&self) -> String {
        crate::project::unique_name("Note", self.notes.iter().map(|n| n.name.as_str()))
    }

    /// The index of the note with id `id`.
    pub fn note_pos(&self, id: DocId) -> Option<usize> {
        match self.find(id)? {
            DocRef::Note(i) => Some(i),
            _ => None,
        }
    }

    /// The note with id `id`.
    pub fn note(&self, id: DocId) -> Option<&Note> {
        self.notes.by_id(id)
    }

    /// The document named `name`, as a `[[link]]` in a note names it: a workbook (its first
    /// sheet, by workbook name), a sheet by its full name (`[Book1]Raw`), a graph or a note.
    /// Names are compared exactly first, then in Unicode NFC, then ignoring ASCII case.
    pub fn find_by_name(&self, name: &str) -> Option<DocRef> {
        let name = name.trim();
        let pick = |eq: &dyn Fn(&str) -> bool| {
            self.workbooks
                .iter()
                .position(|w| eq(&w.name))
                .or_else(|| {
                    name.contains('/')
                        .then(|| {
                            self.workbooks
                                .iter()
                                .position(|w| eq(&format!("{}/{}", w.book_name(), w.sheet_name())))
                        })
                        .flatten()
                })
                .map(DocRef::Sheet)
                .or_else(|| {
                    self.graphs
                        .iter()
                        .position(|g| eq(&g.name))
                        .map(DocRef::Graph)
                })
                .or_else(|| {
                    self.notes
                        .iter()
                        .position(|n| eq(&n.name))
                        .map(DocRef::Note)
                })
        };
        use unicode_normalization::UnicodeNormalization;
        pick(&|n| n == name)
            .or_else(|| pick(&|n| crate::project::same_name(n, name)))
            .or_else(|| {
                let normalized: String = name.nfc().collect();
                pick(&|n| {
                    n.eq_ignore_ascii_case(name)
                        || n.nfc()
                            .collect::<String>()
                            .eq_ignore_ascii_case(&normalized)
                })
            })
    }

    /// Rewrite only target names that resolve to the document being renamed, before it
    /// changes name. Reverse order preserves the offsets of earlier targets.
    pub(crate) fn rename_note_links(
        &mut self,
        rename: impl Fn(&Self, DocRef, &str) -> Option<String>,
    ) {
        for i in 0..self.notes.len() {
            let text = &self.notes[i].text;
            let edits: Vec<_> = novaplot_text::note::links(text)
                .into_iter()
                .filter_map(|target| {
                    let new = rename(self, self.find_by_name(target)?, target)?;
                    Some((novaplot_text::note::source_range(text, target), new))
                })
                .collect();
            if !edits.is_empty() {
                let text = &mut self.notes[i].text;
                for (range, new) in edits.into_iter().rev() {
                    text.replace_range(range, &new);
                }
            }
        }
    }
}

impl Session {
    /// The note at index `note`, or an error naming it.
    fn note_at(&self, note: usize) -> OpResult<&Note> {
        self.project
            .notes
            .get(note)
            .ok_or_else(|| format!("There is no note {note}."))
    }

    /// Makes a note named `name` (the next free `NoteN` if `None` or empty) with `text` in
    /// `folder`. One undo step. Returns the new note's index.
    pub fn new_note(&mut self, folder: &str, name: Option<&str>, text: &str) -> OpResult<usize> {
        let name = match name.map(str::trim).filter(|n| !n.is_empty()) {
            Some(n) => {
                if self.project.notes.iter().any(|x| x.name == n) {
                    return Err(format!("There is already a note named {n}."));
                }
                n.to_owned()
            }
            None => self.project.unique_note_name(),
        };
        let folder = normalize_folder(folder);
        self.transact("New note", None, |s| {
            s.project.notes.push(Note {
                doc: novaplot_core::DocInfo {
                    folder,
                    ..Default::default()
                },
                name,
                text: text.to_owned(),
            });
            Ok(s.project.notes.len() - 1)
        })
    }

    /// Renames note `note`. One undo step.
    pub fn rename_note(&mut self, note: usize, new: &str) -> OpResult {
        let new = new.trim();
        let old = self.note_at(note)?.name.clone();
        if new == old {
            return Ok(String::new());
        }
        if new.is_empty() {
            return Err("A note name cannot be empty.".into());
        }
        if self.project.notes.iter().any(|n| n.name == new) {
            return Err(format!("There is already a note named {new}."));
        }
        self.transact("Rename note", None, |s| {
            s.project
                .rename_note_links(|_, doc, _| (doc == DocRef::Note(note)).then(|| new.to_owned()));
            s.project.notes[note].name = new.to_owned();
            Ok(format!("Renamed note {old} to {new}."))
        })
    }

    /// Replaces the text of note `note`. One undo step (none if the text is the same).
    pub fn set_note_text(&mut self, note: usize, text: &str) -> OpResult {
        let name = self.note_at(note)?.name.clone();
        self.transact("Edit note", None, |s| {
            s.project.notes[note].text = text.to_owned();
            Ok(format!("Changed the text of note {name}."))
        })
    }

    /// Duplicates note `note` (in the same folder, placed anew). One undo step. Returns the
    /// new note's index.
    pub fn duplicate_note(&mut self, note: usize) -> OpResult<usize> {
        let mut copy = self.note_at(note)?.clone();
        copy.name = self.project.unique_note_name();
        copy.doc.id = DocId::default();
        copy.doc.frame = None;
        self.transact("Duplicate note", None, |s| {
            s.project.notes.push(copy);
            Ok(s.project.notes.len() - 1)
        })
    }

    /// Deletes note `note` (undo restores it).
    pub fn delete_note(&mut self, note: usize) -> OpResult {
        self.delete_note_after(note, "Delete note", |_| Ok(String::new()))
    }

    /// [`delete_note`](Self::delete_note) as the undo step `label`, which first runs `first`
    /// (it may append documents, not remove any); its message is added to the result.
    pub(crate) fn delete_note_after(
        &mut self,
        note: usize,
        label: &str,
        first: impl FnOnce(&mut Self) -> OpResult<String>,
    ) -> OpResult {
        let name = self.note_at(note)?.name.clone();
        self.transact(label, None, |s| {
            let extra = first(s)?;
            s.project.notes.remove(note);
            Ok(format!("Deleted note {name}. Undo restores it.{extra}"))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_are_found_in_the_text() {
        assert_eq!(
            note_links("See [[Graph1]] and [[ Book1 ]], not [[]] or [[open"),
            ["Graph1", "Book1"]
        );
        assert!(note_links("no links").is_empty());
    }

    /// Notes are made, renamed, edited, duplicated, moved and deleted, each as one undo step,
    /// with ids from the shared id space and a frame in their folder.
    #[test]
    fn notes_are_documents() {
        let mut s = Session::new(Project::demo());
        let n = s.new_note("Lab", None, "# Run 1").unwrap();
        assert_eq!(s.history.undo_label(), Some("New note"));
        let note = &s.project.notes[n];
        assert_eq!(
            (note.name.as_str(), note.doc.folder.as_str()),
            ("Note1", "Lab")
        );
        let id = note.doc.id;
        assert!(!id.is_unset());
        assert_ne!(id, s.project.graphs[0].doc.id);
        assert_ne!(id, s.project.workbooks[0].doc.id);
        assert_eq!(s.project.find(id), Some(DocRef::Note(n)));
        assert_eq!(s.project.frame_docs("Lab"), [id]);
        assert_eq!(s.place_frames("Lab"), 1);

        assert!(s.new_note("", Some("Note1"), "").is_err());
        s.rename_note(n, "Log").unwrap();
        assert!(s.rename_note(n, " ").is_err());
        s.set_note_text(n, "See [[Graph1]]").unwrap();
        assert_eq!(s.history.undo_label(), Some("Edit note"));
        assert_eq!(s.project.find_by_name("graph1"), Some(DocRef::Graph(0)));
        assert_eq!(s.project.find_by_name("Book1"), Some(DocRef::Sheet(0)));
        assert_eq!(s.project.find_by_name("Log"), Some(DocRef::Note(n)));
        assert_eq!(s.project.find_by_name("Nothing"), None);

        let copy = s.duplicate_note(n).unwrap();
        assert_ne!(s.project.notes[copy].doc.id, id);
        assert_eq!(s.project.notes[copy].name, "Note1");
        assert_eq!(s.project.notes[copy].text, "See [[Graph1]]");
        s.set_folder(id, "Other").unwrap();
        assert_eq!(s.project.notes[n].doc.folder, "Other");
        assert!(s.project.folders().contains(&"Other".to_owned()));
        s.delete_note(n).unwrap();
        assert_eq!(s.project.note_pos(id), None);
        s.execute("edit.undo").unwrap();
        assert_eq!(s.project.note(id).unwrap().name, "Log");
        for _ in 0..4 {
            s.execute("edit.undo").unwrap();
        }
        assert_eq!(s.project.notes[n].text, "# Run 1");
        assert_eq!(s.project.notes[n].name, "Note1");

        // Saved with the project.
        let bytes = crate::file::to_bytes(&s.project).unwrap();
        let back = crate::file::from_bytes(&bytes).unwrap();
        assert_eq!(back.notes, s.project.notes);
    }
}
