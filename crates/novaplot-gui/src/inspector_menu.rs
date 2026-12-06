//! The label of a property in the inspector (QOL-88) and its right-click menu (Reset to built-in value, Copy value, Paste value, Apply to all plots of
//! the layer, Apply to all selected).
//!
//! The model side (the copied value, whether it fits, the plots of the layer, the built-in
//! value) is `novaplot_session::property_ops`; here it is only drawn and turned into
//! [`InspectorEvent`]s, so every item is one undo step like any other inspector edit.

use std::cell::Cell;

use egui::{Id, Ui};
use novaplot_core::props::{Inspect, ObjectPath, PropKind, PropSpec, Value};
use novaplot_session::property_ops::{self, CopiedValue};

use crate::inspector::InspectorEvent;

thread_local! {
    /// How many graph parts are selected (set by [`set_selected_count`] each frame).
    static SELECTED: Cell<usize> = const { Cell::new(1) };
}

/// Tells the property menus how many graph parts are selected ("Apply to all selected" is
/// offered from two on).
pub fn set_selected_count(n: usize) {
    SELECTED.with(|s| s.set(n));
}

fn copied_id() -> Id {
    Id::new("inspector_copied_value")
}

/// The value taken with Copy value in this window, if any.
pub fn copied(ctx: &egui::Context) -> Option<CopiedValue> {
    ctx.data(|d| d.get_temp(copied_id()))
}

/// A value as the inspector shows it, with the unit of its property.
fn shown(value: &Value, kind: PropKind) -> String {
    match (value, kind) {
        (Value::Float(_), PropKind::Float { unit, .. } | PropKind::OptFloat { unit, .. })
            if !unit.is_empty() =>
        {
            format!("{value} {unit}")
        }
        _ => value.to_string(),
    }
}

/// The label of property `spec` of `obj` at `path` with its right-click menu; `tip` is the
/// label's tooltip. Menu choices are pushed to `events`.
pub fn label(
    ui: &mut Ui,
    obj: &dyn Inspect,
    spec: &PropSpec,
    path: &ObjectPath,
    tip: &str,
    events: &mut Vec<InspectorEvent>,
) {
    ui.label(spec.label)
        .on_hover_text(tip)
        .context_menu(|ui| menu(ui, obj, spec, path, events));
}

/// The right-click menu of a property label.
fn menu(
    ui: &mut Ui,
    obj: &dyn Inspect,
    spec: &PropSpec,
    path: &ObjectPath,
    events: &mut Vec<InspectorEvent>,
) {
    let key = spec.key;
    if ui
        .button("Reset to built-in value")
        .on_hover_text("Set this property back to the value a new graph has.")
        .clicked()
    {
        events.push(InspectorEvent::Reset {
            path: path.clone(),
            key,
        });
        ui.close();
    }
    ui.separator();
    let value = obj.get(key);
    if ui
        .add_enabled(value.is_some(), egui::Button::new("Copy value"))
        .on_hover_text("Copy this value, to paste it on another property of the same kind.")
        .clicked()
        && let Some(value) = value.clone()
    {
        let c = CopiedValue {
            key: key.to_owned(),
            value,
        };
        ui.ctx().copy_text(c.to_text());
        ui.ctx().data_mut(|d| d.insert_temp(copied_id(), c));
        ui.close();
    }
    let paste = match copied(ui.ctx()) {
        None => Err("Nothing copied yet: right-click a property, then Copy value.".to_owned()),
        Some(c) => c.fits(spec).map(|v| (c, v)),
    };
    let (enabled, tip) = match &paste {
        Ok((c, _)) => (true, format!("Set {}.", shown(&c.value, spec.kind))),
        Err(reason) => (false, reason.clone()),
    };
    let item = ui
        .add_enabled(enabled, egui::Button::new("Paste value"))
        .on_hover_text(&tip)
        .on_disabled_hover_text(&tip);
    if item.clicked()
        && let Ok((_, v)) = paste
    {
        events.push(InspectorEvent::SetMany(vec![(path.clone(), key, v)]));
        ui.close();
    }
    if property_ops::in_plot(path) || SELECTED.with(Cell::get) > 1 {
        ui.separator();
    }
    if property_ops::in_plot(path)
        && ui
            .button("Apply to all plots of the layer")
            .on_hover_text(
                "Give this setting the same value in every plot of the layer that has it.",
            )
            .clicked()
    {
        events.push(InspectorEvent::ApplyToLayerPlots {
            path: path.clone(),
            key,
        });
        ui.close();
    }
    if SELECTED.with(Cell::get) > 1
        && let Some(v) = value
        && ui
            .button("Apply to all selected")
            .on_hover_text("Give this setting the same value in every selected part.")
            .clicked()
    {
        events.push(InspectorEvent::SetMany(vec![(path.clone(), key, v)]));
        ui.close();
    }
}
