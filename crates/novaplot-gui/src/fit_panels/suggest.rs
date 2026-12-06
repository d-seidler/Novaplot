//! The suggested models of the fit workbench (QOL-04): the best three library functions for
//! the curve by a quick fit (equivalent models once; with the preference also user
//! functions), as chips above the model search. The ranking is the session's
//! (`Session::workbench_suggest_in_background`); this file only draws it.

use egui::{RichText, Ui};
use novaplot_session::fit_suggest::SUGGESTED;
use novaplot_session::fit_workbench::FitWorkbench;
use novaplot_session::format_number;

use crate::icons::IC_BEST;
use crate::theme;

/// Draws the chips of `w`'s suggested models; returns the id of the one clicked.
pub fn chips(ui: &mut Ui, w: &FitWorkbench) -> Option<String> {
    let t = theme::tokens(ui.ctx());
    let mut pick = None;
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(format!("{IC_BEST} Suggested")).color(t.muted))
            .on_hover_text(
                "The models that fit this curve best (smallest AIC of a quick fit). Models \
                 that are the same curve in another form (Gauss and its amplitude form, the \
                 exponential decays) are shown once. User functions are ranked too when the \
                 preference \"Suggest user functions\" is on.",
            );
        if w.suggesting.is_some() && w.suggestions.is_empty() {
            ui.spinner();
            return;
        }
        let best = w.suggestions.first().map_or(f64::NAN, |m| m.aic);
        for m in w.suggestions.iter().take(SUGGESTED) {
            let selected = m.id.eq_ignore_ascii_case(&w.request.function);
            if ui
                .selectable_label(selected, &m.name)
                .on_hover_text(format!(
                    "{}: R² = {}, ΔAIC = {} ({} parameters). Click to use it.",
                    m.id,
                    format_number(m.r_squared),
                    format_number(m.aic - best),
                    m.params
                ))
                .clicked()
            {
                pick = Some(m.id.clone());
            }
        }
        if w.suggestions.is_empty() {
            ui.label(RichText::new("none").color(t.muted));
        }
    });
    pick
}
