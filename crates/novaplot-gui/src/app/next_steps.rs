//! Next-step hints (SI-14): after an import, a new graph of one curve, a kept fit or found
//! peaks the session offers the usual next commands ([`novaplot_session::notice::NEXT`]); the
//! window shows them as buttons on a toast, whichever way the step came (dialog, drop,
//! command, background job, AI client).

use super::*;
use novaplot_session::notice::NextRule;

impl NovaplotApp {
    /// Shows a new next-step offer of the session
    /// ([`Session::next_step`](novaplot_session::Session::next_step)) as a toast. Runs once per
    /// frame; each offer is shown once, never while a dialog is open (it waits until the
    /// dialog closes), and never over a toast that reports a problem or offers its own
    /// button, so one user action gives at most one toast.
    pub(super) fn follow_next_steps(&mut self) {
        let Some(step) = self.session.next_step else {
            return;
        };
        if step.serial == self.seen_next_step {
            return;
        }
        if self.ctx.memory(|m| m.top_modal_layer().is_some()) {
            return;
        }
        self.seen_next_step = step.serial;
        let now = self.ctx.input(|i| i.time);
        if let Some(t) = self.toast
            && now < t.until
            && t.next.is_none()
            && (t.action.is_some()
                || self
                    .notices
                    .get(t.index)
                    .is_some_and(|n| matches!(n.level, Level::Warning | Level::Error)))
        {
            return;
        }
        // The offer is not a message of its own: the Messages panel keeps what the step said.
        self.toast = Some(Toast {
            index: self.notices.len(),
            until: now + crate::notices::NEXT_STEP_SECONDS,
            action: None,
            next: Some(step),
        });
    }

    /// The action that runs next-step button `i` of `rule`: the registry command it names.
    pub(super) fn next_step_action(&mut self, rule: &NextRule, i: usize) -> Option<Action> {
        let action = rule.actions.get(i)?;
        match COMMANDS.iter().find(|c| c.id == action.command) {
            Some(spec) => Some(Action::Run(spec.cmd)),
            None => {
                self.fail(format!("Unknown command '{}'.", action.command));
                None
            }
        }
    }

    /// "Don't suggest this again": turns next-step rule `rule` off.
    pub(super) fn dismiss_next_step(&mut self, rule: &NextRule) {
        match self.session.dismiss_hint(rule.id) {
            Ok(msg) => self.info(msg),
            Err(e) => self.fail(e),
        }
    }
}
