//! The dialogs: showing them and running what they ask for.

use super::*;

impl NovaplotApp {
    /// The rest of a frame: dialogs and popups, autosave, then the collected actions.
    pub(super) fn frame_rest(&mut self, ctx: &egui::Context, mut actions: Vec<Action>) {
        let ctx = ctx.clone();
        dnd::preview(&ctx, &self.session.project);
        self.popup_ui(&ctx, &mut actions);
        self.palette_ui(&ctx, &mut actions);
        self.toast_ui(&ctx, &mut actions);
        // A dialog is shared by the windows; it shows in the one it belongs to (`hosts`).
        let hosts = self.hosts;
        if self.shows_dialog(hosts.find) {
            self.find_ui(&ctx);
        }
        self.dependents_ui(&ctx, &mut actions);
        self.move_documents_ui(&ctx);
        self.clone_dialog_ui(&ctx);
        if self.shows_dialog(hosts.arguments) {
            self.argument_ui(&ctx);
        }
        if self.shows_dialog(hosts.plot_setup) {
            self.plot_setup_ui(&ctx);
        }
        // About, AI access, the save question and recovery belong to the main window.
        if self.is_main() {
            self.about_ui(&ctx);
            self.mcp_ui(&ctx);
            self.update_ui(&ctx);
            self.confirm_ui(&ctx);
            self.recover_ui(&ctx);
            if let Some(e) = self.autosave.tick(&self.session) {
                self.fail(e);
            }
        }
        if self.shows_dialog(hosts.refs) {
            self.references_ui(&ctx);
        }
        self.update_title(&ctx);
        if self.shows_dialog(hosts.formula)
            && let Some(FormulaEvent::Apply {
                book,
                column,
                formula,
            }) = self
                .formula
                .show(&ctx, &self.session.project, self.session.revision())
        {
            match self.session.set_formula(book, &column, formula.as_deref()) {
                Ok(msg) => self.info(msg),
                Err(e) => self.fail(e),
            }
        }
        if self.shows_dialog(hosts.import)
            && let Some(e) = self.import.show(&ctx)
        {
            self.import_event(e);
        }
        if self.shows_dialog(hosts.report) {
            self.report_ui(&ctx);
        }
        if self.shows_dialog(hosts.export) {
            self.export_ui(&ctx);
        }
        self.finish_pass(&ctx, actions);
    }

    /// The export dialog, and the export it asks for.
    fn export_ui(&mut self, ctx: &egui::Context) {
        let export = self.export.show(ctx, &mut self.session);
        if let Some(e) = self.export.take_preview_failure() {
            self.fail_in_dialog(e);
        }
        if let Some(r) = export {
            match self.run_export(r) {
                Ok(msg) if msg.is_empty() => {}
                Ok(msg) => {
                    self.export.open = false;
                    self.info(msg);
                }
                Err(e) => {
                    self.export.error = Some(e.clone());
                    self.fail_in_dialog(e);
                }
            }
        }
    }

    /// The rest of [`frame_rest`](Self::frame_rest): commits cell edits left open, runs the
    /// collected actions and answers screenshot requests.
    fn finish_pass(&mut self, ctx: &egui::Context, actions: Vec<Action>) {
        // A cell edit left open in a sheet that is no longer shown (other tab or sheet) is
        // committed first, so the typed text is neither lost nor applied later to a sheet that
        // changed meanwhile.
        let frame = ctx.cumulative_frame_nr();
        let mut pending = Vec::new();
        for (&b, grid) in &mut self.windows[self.win].grids {
            if grid.edit_left_open(frame)
                && let Some(wb) = self.session.project.workbooks.get(b)
            {
                pending.extend(grid.finish_edit(wb).into_iter().map(|e| Action::Grid(b, e)));
            }
        }
        // A dialog opened by these actions belongs to this window.
        let before = self.dialogs_open();
        for a in pending.into_iter().chain(actions) {
            self.apply(a, ctx);
        }
        self.claim_dialogs(before);
        self.handle_screenshots(ctx);
    }
}
