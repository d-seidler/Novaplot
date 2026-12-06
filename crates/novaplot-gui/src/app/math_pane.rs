//! Interpolation in the operation pane: it acts on the active sheet as a whole (its X column
//! is the new X, the results are appended), not on a selected column or curve.

use super::*;

impl NovaplotApp {
    /// Opens the pane for `math.interpolate` onto the X of the active sheet: the input column
    /// is its last column, so the results are appended. A remembered source sheet that no
    /// longer exists falls back to the active sheet; remembered columns that are not in the
    /// source are dropped.
    pub(super) fn open_interpolate_pane(&mut self) -> Result<(), String> {
        let b = self.require_book()?;
        let project = &self.session.project;
        let wb = &project.workbooks[b];
        let last = wb
            .columns
            .last()
            .map(|c| c.meta.short_name.clone())
            .ok_or("The sheet has no column.")?;
        self.op_pane.open(
            &self.session,
            "math.interpolate",
            wb.doc.id,
            vec![last],
            None,
        )?;
        let options = &mut self.op_pane.options;
        let id = novaplot_core::DocId(options["source"].as_u64().unwrap_or(0));
        let source = project.sheet(id).unwrap_or(wb);
        options["source"] = serde_json::json!(source.doc.id.0);
        let kept: Vec<serde_json::Value> = options["columns"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|c| c.as_str().is_some_and(|c| source.column(c).is_some()))
            .cloned()
            .collect();
        options["columns"] = serde_json::Value::Array(kept);
        Ok(())
    }
}
