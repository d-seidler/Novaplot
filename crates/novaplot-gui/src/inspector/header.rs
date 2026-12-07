//! Selection identity and plot navigation above the property search.

use super::*;

/// Name and kind of the selection. Hovering also identifies a plot's source columns.
pub(super) fn show(
    ui: &mut Ui,
    obj: &dyn Inspect,
    name: &str,
    path: &ObjectPath,
    state: &mut InspectorState,
    data_note: Option<&str>,
) {
    let schema = obj.type_schema();
    ui.horizontal(|ui| {
        ui.label(plot_kind(obj).map_or_else(|| object_icon(schema.name), plot_icon));
        if name != schema.name {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(RichText::new(schema.name).small().weak());
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.add(egui::Label::new(RichText::new(name).strong()).truncate());
                });
            });
        } else {
            ui.add(egui::Label::new(RichText::new(name).strong()).truncate());
        }
    })
    .response
    .on_hover_ui(|ui| {
        ui.label(schema.description);
        if let Some(note) = data_note {
            ui.label(note);
        }
    });
    if let Some(mut view) = state.plot_view(path) {
        ui.horizontal(|ui| {
            ui.selectable_value(&mut view, PlotView::Style, "Style");
            ui.selectable_value(&mut view, PlotView::Plot, "Data & legend");
        });
        state.plot_view = (view == PlotView::Plot).then(|| path.clone());
    }
}
