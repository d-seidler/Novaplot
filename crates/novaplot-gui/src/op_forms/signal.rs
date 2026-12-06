//! The second signal of the signal analyses that read one (correlation, convolution): a row of
//! the pane's inputs under the signal. The options of all signal analyses come from the
//! generated form (window, detrend and the other fixed lists are drop-downs with labels).

use egui::Ui;
use novaplot_session::{SignalOp, Workbook};

/// The signal analysis of operation `op` if it reads a second signal.
pub fn second_signal(op: &str) -> Option<SignalOp> {
    SignalOp::of_operation(op).filter(|o| o.takes_second())
}

/// Draws the "Second signal" row of the inputs grid for `op` on sheet `wb`: the second input
/// column of `columns` (short names; the first is the signal), or none. Returns whether it
/// changed.
pub fn second_signal_ui(
    ui: &mut Ui,
    op: SignalOp,
    wb: &Workbook,
    columns: &mut Vec<String>,
) -> bool {
    let none = if op.needs_second() {
        "choose a column"
    } else {
        "none (auto-correlation)"
    };
    let name = |c: &str| {
        wb.column(c).map_or(c.to_owned(), |col| {
            format!("{} ({})", col.meta.display_name(), col.meta.short_name)
        })
    };
    let mut cur = columns.get(1).cloned();
    ui.label("Second signal");
    egui::ComboBox::from_id_salt("op_second_signal")
        .selected_text(cur.as_deref().map_or(none.to_owned(), name))
        .show_ui(ui, |ui| {
            ui.selectable_value(&mut cur, None, none);
            for col in &wb.columns {
                let short = &col.meta.short_name;
                ui.selectable_value(&mut cur, Some(short.clone()), name(short));
            }
        })
        .response
        .on_hover_text("Correlation: a peak at a positive lag D means the signal is the second signal delayed by D; none gives the auto-correlation. Convolution: the response applied to the signal. Same X as the signal.");
    ui.end_row();
    let changed = cur.as_ref() != columns.get(1);
    if changed {
        columns.truncate(1);
        columns.extend(cur);
    }
    changed
}
