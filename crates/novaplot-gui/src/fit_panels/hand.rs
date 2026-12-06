//! Fit by hand (QOL-03): what the curve and parameters panels need of the start values
//! ([`novaplot_session::fit_handles::hand_model`]), kept in egui memory while the request and
//! the excluded points stay the same (the automatic guesses are not computed every frame).

use std::sync::Arc;

use egui::Ui;
use novaplot_session::Project;
use novaplot_session::fit_handles::{FitHandle, hand_model};
use novaplot_session::fit_workbench::FitWorkbench;

/// Points of the preview curve.
pub const PREVIEW_POINTS: usize = 200;

/// The start values of the workbench's request with handles, slider ranges and the preview.
#[derive(Debug, Clone, PartialEq)]
pub struct HandView {
    /// Parameter names.
    pub names: Vec<String>,
    /// Start values.
    pub values: Vec<f64>,
    /// Which parameters are fixed.
    pub fixed: Vec<bool>,
    /// Handles on the curve.
    pub handles: Vec<FitHandle>,
    /// Slider range of each parameter.
    pub ranges: Vec<(f64, f64)>,
    /// The model at the start values: x and y.
    pub preview: (Vec<f64>, Vec<f64>),
}

/// The hand view of `w` (cached), or `None` if the request has no model to evaluate.
pub fn view(ui: &Ui, project: &Project, w: &FitWorkbench) -> Option<Arc<HandView>> {
    let key = format!("{:?}|{:?}|{:?}", w.target, w.request, w.excluded);
    let id = egui::Id::new("fit_hand_view");
    type Cached = (String, Option<Arc<HandView>>);
    if let Some((k, v)) = ui.data(|d| d.get_temp::<Cached>(id))
        && k == key
    {
        return v;
    }
    let v = hand_model(project, w).ok().map(|h| {
        Arc::new(HandView {
            names: h.eval.names().to_vec(),
            ranges: (0..h.values.len()).map(|i| h.slider_range(i)).collect(),
            handles: h.handles(),
            preview: h.curve(&h.values, PREVIEW_POINTS),
            values: h.values,
            fixed: h.fixed,
        })
    });
    ui.data_mut(|d| d.insert_temp::<Cached>(id, (key, v.clone())));
    v
}
