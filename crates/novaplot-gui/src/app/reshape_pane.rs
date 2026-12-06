//! Reshaping in the operation pane: the Data menu commands (stack, unstack, transpose, pivot
//! table, merge, reduce rows, remove duplicates) open it on the active sheet as a whole, with
//! columns guessed as the old dialog did. "Replace this sheet" keeps its own path (not
//! recorded).

use super::*;
use novaplot_session::ReshapeSpec;
use novaplot_session::operations::ReshapeOptions;

impl NovaplotApp {
    /// Opens the pane for `reshape` as the Data menu command `cmd` chooses it, on the active
    /// sheet with its selected columns.
    pub(super) fn open_reshape_pane(&mut self, cmd: Cmd) -> Result<(), String> {
        let kind = crate::op_forms::reshape::kind_of(cmd).ok_or("Not a reshape command.")?;
        let b = self.require_book()?;
        let selected = self.selected_columns(b);
        let wb = &self.session.project.workbooks[b];
        let columns = wb
            .columns
            .iter()
            .map(|c| c.meta.short_name.clone())
            .collect();
        let first = self.session.prefs.last_options("reshape").is_none();
        self.op_pane
            .open(&self.session, "reshape", wb.doc.id, columns, None)?;
        let options = &mut self.op_pane.options;
        if first {
            // Reduce rows started at every 10th row.
            options["rows"] = serde_json::json!(10);
        }
        crate::op_forms::reshape::preset(&self.session.project, b, kind, &selected, options);
        self.op_pane.replace = Some(false);
        Ok(())
    }

    /// Before the pane runs a new reshape: its inputs become all columns of the sheet (the
    /// record follows edits of any of them). With "Replace this sheet" it replaces the sheet's
    /// columns itself (one undo step, not recorded) and returns true.
    pub(super) fn run_reshape_replace(&mut self) -> bool {
        let Some(book) = self.session.project.sheet_pos(self.op_pane.sheet) else {
            return false;
        };
        let wb = &self.session.project.workbooks[book];
        self.op_pane.columns = wb
            .columns
            .iter()
            .map(|c| c.meta.short_name.clone())
            .collect();
        if self.op_pane.replace != Some(true) {
            return false;
        }
        let options = self.op_pane.options.clone();
        let spec = serde_json::from_value::<ReshapeOptions>(options.clone())
            .map_err(|e| e.to_string())
            .and_then(|o| o.op(&self.session.project, wb))
            .map(|op| ReshapeSpec {
                book,
                op,
                replace: true,
            });
        match spec.and_then(|spec| Ok((self.session.reshape_sheet(&spec)?, spec))) {
            Ok((sheet, spec)) => {
                self.session.prefs.set_last_options("reshape", options);
                self.op_pane.open = false;
                self.retarget_tabs();
                self.open(Tab::Workbook(sheet));
                let wb = &self.session.project.workbooks[sheet];
                let msg = format!(
                    "{}: {} with {} columns × {} rows.",
                    spec.op.label(),
                    wb.name,
                    wb.columns.len(),
                    wb.rows()
                );
                self.info(msg);
            }
            Err(e) => {
                self.op_pane.error = Some(e.clone());
                self.fail_in_dialog(e);
            }
        }
        true
    }
}
