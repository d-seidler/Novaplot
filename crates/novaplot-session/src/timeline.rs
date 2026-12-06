//! Identity and attribution for the in-memory project history.

use std::collections::HashMap;
use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};

use novaplot_core::DocId;
use serde::Serialize;

use crate::{Project, Session};

impl Session {
    pub(crate) fn active_graph_id(&self) -> Option<DocId> {
        self.active_graph
            .and_then(|i| self.project.graphs.get(i))
            .map(|g| g.doc.id)
    }

    pub(crate) fn replay_step(&mut self, undo: bool, final_step: bool) -> Result<String, String> {
        let graph = self.active_graph_id();
        let book = self
            .active_book
            .and_then(|i| self.project.workbooks.get(i))
            .map(|w| w.doc.id);
        let view = Some((graph, self.selection.clone(), self.also_selected.clone()));
        let (label, old, affected, fit) = self
            .history
            .move_cursor(
                &mut self.project,
                view,
                self.fit_workbench.as_mut(),
                undo,
                final_step,
            )
            .ok_or(if undo {
                "Nothing to undo."
            } else {
                "Nothing to redo."
            })?;
        let action = if undo { "Undone" } else { "Redone" };
        if fit {
            self.workbench_stop();
            self.workbench_recount();
            return Ok(format!("{action}: {label}"));
        }
        self.revision += 1;
        self.jobs.invalidate_changed(&self.project);
        self.formulas = Default::default();
        if let Some(id) = graph {
            if let Some(i) = self.project.graphs.iter().position(|g| g.doc.id == id) {
                self.active_graph = Some(i);
                if affected
                    && let Some((Some(saved), selection, also)) = old
                    && saved == id
                {
                    self.selection = selection;
                    self.also_selected = also;
                }
            } else {
                self.selection = Default::default();
                self.also_selected.clear();
            }
        }
        if let Some(i) =
            book.and_then(|id| self.project.workbooks.iter().position(|w| w.doc.id == id))
        {
            self.active_book = Some(i);
        }
        self.fix_up();
        Ok(format!("{action}: {label}"))
    }

    /// Moves to a retained position using the same view and selection repair as single steps.
    /// A position beyond the end selects the latest state.
    pub fn undo_to(&mut self, position: usize) -> Result<String, String> {
        let current = self.history.undo_len();
        let target = position.min(current + self.history.redo_len());
        let count = current.abs_diff(target);
        let plural = if count == 1 { "" } else { "s" };
        let message = match target.cmp(&current) {
            std::cmp::Ordering::Less => {
                let label = self.history.undo_labels()[target];
                format!("Undone {count} step{plural}: back to before {label}.")
            }
            std::cmp::Ordering::Greater => {
                let label = self.history.redo_labels()[count - 1];
                format!("Redone {count} step{plural}: up to {label}.")
            }
            std::cmp::Ordering::Equal => {
                return Ok("Already at that state; nothing changed.".into());
            }
        };
        for i in 1..=count {
            self.replay_step(target < current, i == count)?;
        }
        Ok(message)
    }

    /// Validates both parts of an observation on the session owner before replaying any step.
    pub fn undo_to_state(
        &mut self,
        state_id: u64,
        expected_generation: u64,
    ) -> Result<String, String> {
        let position = self.history.position_of(state_id, expected_generation)?;
        self.undo_to(position)
    }
}

/// Origin of an edit, assigned by the session owner at dispatch.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum HistoryActor {
    /// Direct model operation without a window or client.
    #[default]
    Session,
    /// A window, numbered for its lifetime.
    Window {
        /// Stable window number.
        id: u64,
    },
    /// An authenticated MCP connection, or the headless stdio client.
    Mcp {
        /// Server-assigned connection number.
        id: u64,
    },
    /// A completed job, attributed to the actor that launched it.
    Job {
        /// Session job number.
        id: u64,
        /// Origin at submission.
        initiator: Box<HistoryActor>,
    },
}

impl fmt::Display for HistoryActor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Session => write!(f, "Session"),
            Self::Window { id } => write!(f, "Window {id}"),
            Self::Mcp { id } => write!(f, "MCP {id}"),
            Self::Job { id, initiator } => write!(f, "Job {id} ({initiator})"),
        }
    }
}

/// A document touched by a step, including its name at commit or just before deletion.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HistoryDocument {
    /// Stable project document ID.
    pub id: DocId,
    /// Sheet address, graph name or note name.
    pub name: String,
}

/// A committed transition, independent of where the history cursor is now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HistoryEntry {
    /// Identity of the state restored by Undo.
    pub before: u64,
    /// Identity of the state restored by Redo.
    pub after: u64,
    /// Action label.
    pub label: String,
    /// Originating actor.
    pub actor: HistoryActor,
    /// Destination canvas at job submission, including the empty path for the root folder.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub job_folder: Option<String>,
    /// Documents changed by this transition.
    pub documents: Vec<HistoryDocument>,
}

pub(crate) fn new_state_id() -> u64 {
    // A replacement session must also reject the previous session's observations.
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

pub(crate) fn changed_documents(before: &Project, after: &Project) -> Vec<HistoryDocument> {
    fn collect<T: crate::Document + PartialEq>(
        old: &crate::Documents<T>,
        new: &crate::Documents<T>,
        id: impl Fn(&T) -> DocId,
        name: impl Fn(&T) -> &str,
        out: &mut Vec<HistoryDocument>,
    ) {
        let mut previous = HashMap::new();
        old.visit_unshared(new, |d| {
            previous.insert(id(d), d);
        });
        new.visit_unshared(old, |doc| {
            if !previous
                .remove(&id(doc))
                .is_some_and(|old| std::ptr::eq(old, doc) || old == doc)
            {
                out.push(HistoryDocument {
                    id: id(doc),
                    name: name(doc).to_owned(),
                });
            }
        });
        for (id, doc) in previous {
            out.push(HistoryDocument {
                id,
                name: name(doc).to_owned(),
            });
        }
    }
    let mut docs = Vec::new();
    collect(
        &before.workbooks,
        &after.workbooks,
        |w| w.doc.id,
        |w| &w.name,
        &mut docs,
    );
    collect(
        &before.graphs,
        &after.graphs,
        |g| g.doc.id,
        |g| &g.name,
        &mut docs,
    );
    collect(
        &before.notes,
        &after.notes,
        |n| n.doc.id,
        |n| &n.name,
        &mut docs,
    );
    docs.sort_by_key(|d| d.id);
    docs
}
