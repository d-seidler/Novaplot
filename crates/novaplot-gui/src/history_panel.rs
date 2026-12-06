//! The History panel: the project's undo history as a list. Clicking a step undoes or redoes
//! to exactly that state, as one action.

use egui::{RichText, Ui};
use novaplot_session::{DocId, History, HistoryEntry, Session};

/// The retained state a row represented when the user clicked it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ObservedState {
    /// State to restore.
    pub id: u64,
    /// Timeline generation when the row was drawn.
    pub generation: u64,
}

/// Where a row of the history list lies relative to the current state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RowKind {
    /// A state that Undo reaches.
    Done,
    /// The current state.
    Current,
    /// A state that Redo reaches (greyed).
    Undone,
}

/// One row of the history list: the state after step `label`, reached when `position` steps
/// can be undone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Row<'a> {
    /// Step label as the Undo menu shows it; the first row is the oldest kept state.
    pub label: &'a str,
    /// Stable identity of this row's state.
    pub state_id: u64,
    /// Transition into this state, absent for the oldest retained state.
    pub entry: Option<&'a HistoryEntry>,
    /// [`History::undo_len`] at this state.
    pub position: usize,
    /// Done, current or undone.
    pub kind: RowKind,
}

/// The rows of the history list, oldest first: the oldest kept state, then one row per
/// undoable step and one per redoable step.
pub(crate) fn rows(h: &History) -> Vec<Row<'_>> {
    let current = h.undo_len();
    let start = if h.trimmed() > 0 {
        "Oldest kept state"
    } else {
        "Initial state"
    };
    std::iter::once(None)
        .chain(h.entries().map(Some))
        .enumerate()
        .map(|(position, entry)| Row {
            label: entry.map_or(start, |e| e.label.as_str()),
            state_id: entry.map_or_else(|| h.oldest_state_id(), |e| e.after),
            entry,
            position,
            kind: match position.cmp(&current) {
                std::cmp::Ordering::Less => RowKind::Done,
                std::cmp::Ordering::Equal => RowKind::Current,
                std::cmp::Ordering::Greater => RowKind::Undone,
            },
        })
        .collect()
}

/// Draws the panel. Returns the position the user clicked, if it is not the current one.
pub(crate) fn show(ui: &mut Ui, h: &History) -> Option<ObservedState> {
    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
    ui.heading("History");
    let documents: std::collections::BTreeMap<_, _> = h
        .entries()
        .flat_map(|e| e.documents.iter().map(|d| (d.id, d.name.as_str())))
        .collect();
    let key = ui.id().with("history_document");
    let mut filter = ui
        .data(|d| d.get_temp::<DocId>(key))
        .filter(|id| documents.contains_key(id));
    if !documents.is_empty() {
        egui::ComboBox::from_id_salt(key)
            .selected_text(filter.map_or("All documents", |id| documents[&id]))
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut filter, None, "All documents");
                for (id, name) in documents {
                    ui.selectable_value(&mut filter, Some(id), format!("{name} (#{id})"));
                }
            });
        ui.data_mut(|d| match filter {
            Some(id) => {
                d.insert_temp(key, id);
            }
            None => d.remove::<DocId>(key),
        });
    }
    ui.label(format!(
        "Retained states #{} to #{}",
        h.oldest_state_id(),
        h.newest_state_id()
    ));
    if let Some(step) = h.over_budget_step() {
        ui.label(format!("“{}” exceeds the history budget", step.label))
            .on_hover_text(format!("{} estimated bytes retained under a {} byte budget. The immediate step stays available.",
                h.retained_bytes(), h.memory_limit()));
    }
    if h.trimmed() > 0 {
        let n = h.trimmed();
        ui.label(
            RichText::new(format!("{n} step{} dropped", if n == 1 { "" } else { "s" })).weak(),
        )
        .on_hover_text("The farthest undo steps are dropped first, then the farthest redo steps.");
    }
    ui.separator();
    let mut clicked = None;
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .stick_to_bottom(true)
        .show(ui, |ui| {
            for row in rows(h) {
                if let Some(id) = filter
                    && row
                        .entry
                        .is_none_or(|e| !e.documents.iter().any(|d| d.id == id))
                {
                    continue;
                }
                let title = match row.entry {
                    Some(e) => {
                        let docs: Vec<_> = e.documents.iter().map(|d| d.name.as_str()).collect();
                        [row.label.to_owned(), docs.join(", "), e.actor.to_string()]
                            .into_iter()
                            .filter(|s| !s.is_empty())
                            .collect::<Vec<_>>()
                            .join(" · ")
                    }
                    None => row.label.to_owned(),
                };
                let (text, tip) = match row.kind {
                    RowKind::Done => (
                        RichText::new(format!("   {title}")),
                        "Click to undo back to this state.",
                    ),
                    RowKind::Current => (
                        RichText::new(format!("▶ {title}")).strong(),
                        "The current state.",
                    ),
                    RowKind::Undone => (
                        RichText::new(format!("   {title}")).weak(),
                        "Undone. Click to redo up to this state.",
                    ),
                };
                let r = ui
                    .selectable_label(row.kind == RowKind::Current, text)
                    .on_hover_text(format!(
                        "{title}\nState {} · Position {} · Generation {}\n{tip}",
                        row.state_id,
                        row.position,
                        h.generation()
                    ));
                if r.clicked() && row.kind != RowKind::Current {
                    clicked = Some(ObservedState {
                        id: row.state_id,
                        generation: h.generation(),
                    });
                }
            }
        });
    clicked
}

/// Undoes or redoes in `session` until `target` steps can be undone (clamped to the history),
/// step by step through the session, so that selection, revision and dirty flag
/// follow exactly as after the same number of Undo or Redo presses. Returns a message.
pub fn undo_to(session: &mut Session, target: usize) -> Result<String, String> {
    session.undo_to(target)
}

#[cfg(test)]
mod tests {
    use super::*;
    use novaplot_session::Project;

    fn session() -> Session {
        let mut s = Session::new(Project::demo());
        for i in 0..4 {
            s.history.checkpoint(&s.project, &format!("Step {i}"), None);
            s.project.name = format!("P{}", i + 1);
        }
        s
    }

    #[test]
    fn rows_mark_the_current_state() {
        let mut s = session();
        s.execute("edit.undo").unwrap();
        let rows = rows(&s.history);
        let labels: Vec<_> = rows.iter().map(|r| r.label).collect();
        assert_eq!(
            labels,
            ["Initial state", "Step 0", "Step 1", "Step 2", "Step 3"]
        );
        let kinds: Vec<_> = rows.iter().map(|r| r.kind).collect();
        use RowKind::*;
        assert_eq!(kinds, [Done, Done, Done, Current, Undone]);
        assert!(rows.iter().enumerate().all(|(i, r)| r.position == i));
    }

    #[test]
    fn undo_to_matches_repeated_undo_and_redo() {
        let (mut a, mut b) = (session(), session());
        let msg = undo_to(&mut a, 1).unwrap();
        assert_eq!(msg, "Undone 3 steps: back to before Step 1.");
        for _ in 0..3 {
            b.execute("edit.undo").unwrap();
        }
        assert_eq!(a.project, b.project);
        assert_eq!(a.revision(), b.revision());
        assert_eq!(a.is_modified(), b.is_modified());
        assert_eq!(undo_to(&mut a, 3).unwrap(), "Redone 2 steps: up to Step 2.");
        assert_eq!(a.project.name, "P3");
        assert!(undo_to(&mut a, 3).unwrap().contains("nothing changed"));
        undo_to(&mut a, 99).unwrap();
        assert_eq!(a.project.name, "P4");
    }
}
