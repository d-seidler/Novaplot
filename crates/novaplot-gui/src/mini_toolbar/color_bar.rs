//! The same property fields appear in both quick menus of a colour scale.
use super::*;

pub(crate) fn color_bar_fields(
    ui: &mut Ui,
    graph: &Graph,
    bar: &ObjectPath,
) -> Vec<InspectorEvent> {
    let mut edits = Vec::new();
    let Some(modifiers) = bar.parent() else {
        return edits;
    };
    egui::Grid::new(ui.id().with("colour_scale"))
        .num_columns(2)
        .show(ui, |ui| {
            for (path, keys) in [
                (&modifiers, &["colormap", "color_min", "color_max"][..]),
                (bar, &["position", "title", "number_format"][..]),
            ] {
                let Some(obj) = path.resolve(graph) else {
                    continue;
                };
                for &key in keys {
                    let Some(spec) = obj.props().iter().find(|s| s.key == key) else {
                        continue;
                    };
                    let Some(value) = obj.get(key) else { continue };
                    ui.label(spec.label);
                    ui.allocate_ui(Vec2::new(TEXT_WIDTH, ui.spacing().interact_size.y), |ui| {
                        // Submenus keep their parent menu open while choosing an enum value.
                        let edit = if let (PropKind::Choice(choices), Value::Choice(current)) =
                            (spec.kind, &value)
                        {
                            let mut cur = current.clone();
                            let label = choices
                                .iter()
                                .find(|(k, _)| *k == current)
                                .map_or(current.as_str(), |(_, l)| *l);
                            ui.menu_button(label, |ui| {
                                for &(k, l) in choices {
                                    if key == "colormap" {
                                        colormap_choice(ui, &mut cur, k, l);
                                    } else if ui
                                        .selectable_value(&mut cur, k.to_owned(), l)
                                        .clicked()
                                    {
                                        ui.close();
                                    }
                                }
                            });
                            (cur != *current).then_some(Value::Choice(cur))
                        } else {
                            crate::inspector::prop_widget(ui, path, spec, &value, false, spec.help)
                        };
                        if let Some(value) = edit {
                            if matches!(spec.kind, PropKind::Choice(_)) {
                                edits.push(InspectorEvent::SetMany(vec![(
                                    path.clone(),
                                    key,
                                    value,
                                )]));
                            } else {
                                edits.push(InspectorEvent::Set {
                                    path: path.clone(),
                                    key,
                                    value,
                                });
                            }
                        }
                    });
                    ui.end_row();
                }
            }
        });
    edits
}

/// A named map with a preview sampled from the same palette as the exported figure.
pub(crate) fn colormap_choice(ui: &mut Ui, current: &mut String, key: &str, label: &str) {
    ui.horizontal(|ui| {
        if let Some(map) = novaplot_plot::ColorMap::ALL.iter().find(|m| m.key() == key) {
            let (r, response) =
                ui.allocate_exact_size(egui::vec2(48.0, 12.0), egui::Sense::click());
            for i in 0..24 {
                let c = map.sample(f64::from(i) / 23.0);
                let strip = Rect::from_min_size(
                    r.min + egui::vec2(i as f32 * 2.0, 0.0),
                    egui::vec2(2.0, r.height()),
                );
                ui.painter()
                    .rect_filled(strip, 0.0, egui::Color32::from_rgb(c.r, c.g, c.b));
            }
            if response.clicked() {
                *current = key.to_owned();
                ui.close();
            }
        }
        ui.selectable_value(current, key.to_owned(), label);
    });
}
