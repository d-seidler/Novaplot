//! Plot advice in the plot setup dialog (SI-13): when the dialog opens for a new graph, the
//! plot type advised for the plot list ([`novaplot_session::infer::advise_plot`]) is
//! preselected and shown as a chip with its reason; a click on the chip uses it again after
//! another type was picked.

use egui::{RichText, Ui};
use novaplot_plot::PlotKind;
use novaplot_session::prefs::PlotAdviceMode;
use novaplot_session::{ExtraRole, LayerType, PlotSelection, PlotTarget, Session, XAssign};

use super::{Mode, PlanRow, PlotSetup};

/// The advised plot type of the plot list and why.
#[derive(Debug, Clone, PartialEq)]
pub struct Advised {
    /// Advised plot type.
    pub kind: PlotKind,
    /// Layer type it needs.
    pub layer: LayerType,
    /// For a heatmap: (sheet, Y column, Z column) of the one plot of the grid.
    pub grid: Option<(usize, usize, usize)>,
    /// The reason shown on the chip ("Heatmap: X and Y form a 50 × 40 grid").
    pub reason: String,
    /// The type chosen before the advice was preselected; it comes back at the next open
    /// unless another type was picked meanwhile.
    pub before: (PlotKind, LayerType),
}

/// One selection per row of the plot list, in order.
fn selections(rows: &[PlanRow]) -> Vec<PlotSelection> {
    rows.iter()
        .map(|r| PlotSelection {
            sheet: r.y.0,
            ys: vec![r.y.1],
            x: r.x
                .map_or(XAssign::Designated, |(sheet, column)| XAssign::Column {
                    sheet,
                    column,
                }),
        })
        .collect()
}

impl PlotSetup {
    /// The advice shown as a chip, if any.
    pub fn advice(&self) -> Option<&Advised> {
        self.advice.as_ref()
    }

    /// Computes the plot advice for the plot list of a dialog just opened for a new graph
    /// (unless the preference `plot_advice` is off) and preselects the advised type. Only a
    /// type with a reason is advised; scale and layout advice is left to Quick plot.
    pub fn advise(&mut self, session: &Session) {
        self.advice = None;
        if self.mode != Mode::NewPlots
            || self.target != PlotTarget::NewGraph
            || self.rows.is_empty()
            || session.prefs.get().plot_advice == PlotAdviceMode::Off
        {
            return;
        }
        let a = session.advise_plot(&selections(&self.rows));
        let Some(reason) = a.kind_reason else {
            return;
        };
        if a.kind == PlotKind::Line && a.layer == LayerType::Cartesian {
            return;
        }
        self.advice = Some(Advised {
            kind: a.kind,
            layer: a.layer,
            grid: a.grid,
            reason,
            before: (self.kind, self.layer),
        });
        self.use_advice();
    }

    /// Forgets the advice of the last opening; the type chosen before it comes back if the
    /// advised one was kept (an advice is for the data it was made for).
    pub(super) fn forget_advice(&mut self) {
        if let Some(a) = self.advice.take()
            && (self.kind, self.layer) == (a.kind, a.layer)
        {
            (self.kind, self.layer) = a.before;
        }
    }

    /// Gives the plot list the advised type: every row, or for a grid the one row of its Y
    /// column with the Z column.
    fn use_advice(&mut self) {
        let Some(a) = self.advice.clone() else {
            return;
        };
        if let Some((sheet, y, z)) = a.grid {
            let template = self
                .rows
                .iter()
                .find(|r| r.y == (sheet, y))
                .or(self.rows.first())
                .cloned();
            if let Some(mut row) = template {
                row.y = (sheet, y);
                row.fields = vec![(ExtraRole::Z, z)];
                self.rows = vec![row];
            }
            self.selected = None;
        }
        (self.kind, self.layer) = (a.kind, a.layer);
        for r in &mut self.rows {
            r.kind = a.kind;
            r.layer = a.layer;
        }
    }

    /// The chip of the advice next to the type search: its reason, highlighted while the
    /// advised type is the one chosen; a click uses it for the plot list.
    pub(super) fn advice_chip(&mut self, ui: &mut Ui, current: (PlotKind, LayerType)) {
        let Some(a) = &self.advice else {
            return;
        };
        let on = current == (a.kind, a.layer);
        let chip = egui::Button::new(RichText::new(&a.reason).small())
            .selected(on)
            .corner_radius(8.0);
        let tip = if on {
            "Plot advice from the data: this type is preselected. Pick another type in the list to use it instead."
        } else {
            "Plot advice from the data. Click to use this type for the plot list again."
        };
        if ui.add(chip).on_hover_text(tip).clicked() && !on {
            self.use_advice();
        }
    }
}
