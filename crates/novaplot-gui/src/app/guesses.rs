//! Column roles guessed on import and paste (SI-12): the window shows what the session
//! guessed as a toast with the button "Undo guesses", whichever way the import came (dialog,
//! drop, paste, background job, AI client).

use super::*;

impl NovaplotApp {
    /// Shows new column-role guesses of the session (see
    /// [`Session::role_guesses`](novaplot_session::Session::role_guesses)) as a toast offering
    /// to take them back. Runs once per frame; each set of guesses is shown once.
    pub(super) fn follow_role_guesses(&mut self) {
        let Some(record) = &self.session.role_guesses else {
            return;
        };
        if record.serial == self.seen_guesses {
            return;
        }
        self.seen_guesses = record.serial;
        if record.is_empty() {
            return;
        }
        let text = format!(
            "Guessed column roles: {}. Set roles in the inspector, or take the guesses back.",
            record.text
        );
        self.notices.push(Notice::info(text));
        let now = self.ctx.input(|i| i.time);
        self.toast = Some(Toast {
            index: self.notices.len() - 1,
            until: now + crate::notices::toast_seconds(Level::Warning),
            action: Some(ToastAction::UndoGuesses),
            next: None,
        });
    }

    /// Runs the button of a toast.
    pub(super) fn run_toast_action(&mut self, action: ToastAction) {
        match action {
            ToastAction::UndoGuesses => match self.session.undo_role_guesses() {
                Ok(msg) => self.info(msg),
                Err(e) => self.fail(e),
            },
        }
    }
}
