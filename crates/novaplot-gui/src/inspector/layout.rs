//! Ordered property rows shared by graph and document inspectors.

use super::*;
use novaplot_core::props::{Essential, Section};

pub(crate) fn search(ui: &mut Ui, state: &mut InspectorState) {
    ui.add(
        egui::TextEdit::singleline(&mut state.filter)
            .hint_text(format!("{IC_SEARCH} Search properties…"))
            .desired_width(f32::INFINITY),
    )
    .on_hover_text("Filter by label, property key or help");
}

struct Row<'a> {
    object: &'a dyn Inspect,
    path: ObjectPath,
    spec: PropSpec,
    mixed: bool,
}

impl Row<'_> {
    fn show(
        &self,
        ui: &mut Ui,
        focus: &mut Option<&'static str>,
        events: &mut Vec<InspectorEvent>,
    ) {
        if self.mixed {
            let tip = tooltip(&self.spec);
            crate::inspector_menu::label(ui, self.object, &self.spec, &self.path, &tip, events);
            ui.menu_button("—", |ui| {
                ui.label("Multiple values");
                if let Some(value) = self.object.get(self.spec.key) {
                    let change = prop_widget(ui, &self.path, &self.spec, &value, false, &tip)
                        .or_else(|| {
                            ui.button("Use this value for all")
                                .clicked()
                                .then_some(value)
                        });
                    if let Some(value) = change {
                        events.push(InspectorEvent::Set {
                            path: self.path.clone(),
                            key: self.spec.key,
                            value,
                        });
                        ui.close();
                    }
                }
            })
            .response
            .on_hover_text("Different values. Edit all selected parts.");
            ui.end_row();
        } else {
            prop_row(ui, self.object, &self.spec, &self.path, focus, events);
        }
    }
}

fn resolve_part<'a>(mut obj: &'a dyn Inspect, part: &str) -> Option<&'a dyn Inspect> {
    for seg in part.split('/').filter(|s| !s.is_empty()) {
        if !showing_all() && !obj.is_relevant(seg) {
            return None;
        }
        obj = obj.children().into_iter().find(|(s, _)| s == seg)?.1;
    }
    Some(obj)
}

fn row<'a>(
    owner: &'a dyn Inspect,
    path: &ObjectPath,
    others: &[&dyn Inspect],
    part: &str,
    mut spec: PropSpec,
    label: Option<&'static str>,
) -> Option<Row<'a>> {
    let key = spec.key;
    if !showing_all() && !owner.prop_relevant(key) {
        return None;
    }
    let mut mixed = false;
    for other in others {
        let peer = resolve_part(*other, part)?;
        if !peer.props().iter().any(|p| spec.shares_editor(p))
            || (!showing_all() && !peer.prop_relevant(key))
        {
            return None;
        }
        mixed |= owner.get(key) != peer.get(key);
    }
    spec.label = label.unwrap_or(spec.label);
    let mut path = path.clone();
    path.0.extend(ObjectPath::parse(part).0);
    Some(Row {
        object: owner,
        path,
        spec,
        mixed,
    })
}

fn grid<'r, 'a: 'r>(
    ui: &mut Ui,
    id: impl egui::AsIdSalt,
    rows: impl IntoIterator<Item = &'r Row<'a>>,
    state: &mut InspectorState,
    events: &mut Vec<InspectorEvent>,
) {
    let gap = crate::theme::tokens(ui.ctx()).grid;
    let width = ui.available_width();
    ui.scope(|ui| {
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
        egui::Grid::new(id)
            .num_columns(2)
            .min_col_width((width - gap) * 0.5)
            .max_col_width((width - gap) * 0.5)
            .spacing([gap, gap * 0.25])
            .show(ui, |ui| {
                for r in rows {
                    r.show(ui, &mut state.focus_key, events);
                }
            });
    });
}

fn common_essential(e: &Essential, others: &[&dyn Inspect]) -> bool {
    others
        .iter()
        .all(|other| other.essentials().iter().any(|p| p.path == e.path))
}

pub(crate) fn essentials(
    ui: &mut Ui,
    obj: &dyn Inspect,
    path: &ObjectPath,
    others: &[&dyn Inspect],
    state: &mut InspectorState,
    events: &mut Vec<InspectorEvent>,
) {
    let query = state.filter.trim().to_lowercase();
    let rows: Vec<_> = obj
        .essentials()
        .iter()
        .filter(|e| common_essential(e, others))
        .filter_map(|e| {
            let (part, key) = e.parts();
            let owner = resolve_part(obj, part)?;
            let spec = owner.props().iter().find(|p| p.key == key)?;
            row(owner, path, others, part, *spec, e.label)
        })
        .filter(|r| r.spec.matches_filter(&query))
        .collect();
    if !rows.is_empty() {
        ui.label(RichText::new("Essentials").strong())
            .on_hover_text(obj.type_schema().description);
        grid(ui, ("essentials", path), &rows, state, events);
    }
}

type Sections = std::collections::BTreeMap<String, bool>;

fn sections_id() -> egui::Id {
    egui::Id::new("inspector_sections")
}

pub(crate) fn saved_sections(ctx: &egui::Context) -> Sections {
    ctx.data(|d| d.get_temp(sections_id())).unwrap_or_default()
}

pub(crate) fn restore_sections(ctx: &egui::Context, sections: Sections) {
    ctx.data_mut(|d| d.insert_temp(sections_id(), sections));
}

/// A section heading toggles the remembered choice only on deliberate activation.
/// Search temporarily opens a matching section without writing to preferences.
pub(crate) fn heading(
    ui: &mut Ui,
    state: &mut InspectorState,
    kind: &str,
    name: &str,
    default: bool,
) -> bool {
    let key = format!("{kind}/{name}");
    let search = !state.filter.trim().is_empty();
    let before = search
        || ui.data_mut(|d| {
            d.get_temp_mut_or_default::<Sections>(sections_id())
                .get(&key)
                .copied()
                .unwrap_or(default)
        });
    let mut collapse =
        CollapsingState::load_with_default_open(ui.ctx(), ui.id().with(&key), before);
    collapse.set_open(before);
    ui.horizontal(|ui| {
        collapse.show_toggle_button(ui, egui::collapsing_header::paint_default_icon);
        if ui
            .add(egui::Button::selectable(
                false,
                RichText::new(name).strong(),
            ))
            .clicked()
        {
            collapse.toggle(ui);
        }
    });
    let open = collapse.is_open();
    collapse.store(ui.ctx());
    if !search && before != open {
        ui.data_mut(|d| {
            d.get_temp_mut_or_default::<Sections>(sections_id())
                .insert(key, open)
        });
    }
    search || open
}

struct PartRows<'a> {
    name: String,
    rows: Vec<Row<'a>>,
}

struct Settings<'a, 'b> {
    path: &'b ObjectPath,
    others: &'b [&'b dyn Inspect],
    query: String,
    pinned: Vec<(&'static str, &'static str)>,
    parts: Vec<PartRows<'a>>,
}

impl<'a> Settings<'a, '_> {
    fn collect(&mut self, obj: &'a dyn Inspect, part: &str, name: String, children: bool) {
        let rows = obj
            .props()
            .iter()
            .filter(|spec| !self.pinned.contains(&(part, spec.key)))
            .filter_map(|spec| row(obj, self.path, self.others, part, *spec, None))
            .filter(|row| {
                row.spec.matches_filter(&self.query) || name.to_lowercase().contains(&self.query)
            })
            .collect();
        self.parts.push(PartRows {
            name: name.clone(),
            rows,
        });
        if children {
            for (seg, child) in shown_children(obj) {
                if novaplot_plot::Plot::OPTIONAL_PARTS
                    .iter()
                    .any(|(s, _, _)| *s == seg)
                    && !obj.is_relevant(&seg)
                {
                    continue;
                }
                let child_name = part_name(&seg, child);
                let (sub, title) = if part.is_empty() {
                    (seg, child_name)
                } else {
                    (format!("{part}/{seg}"), format!("{name} › {child_name}"))
                };
                self.collect(child, &sub, title, true);
            }
        }
    }
}

pub(crate) fn settings(
    ui: &mut Ui,
    obj: &dyn Inspect,
    path: &ObjectPath,
    others: &[&dyn Inspect],
    state: &mut InspectorState,
    events: &mut Vec<InspectorEvent>,
) {
    let query = state.filter.trim().to_lowercase();
    let mut settings = Settings {
        path,
        others,
        query,
        pinned: obj
            .essentials()
            .iter()
            .filter(|e| common_essential(e, others))
            .map(|e| e.parts())
            .collect(),
        parts: Vec::new(),
    };
    let style = state.plot_view(path) == Some(PlotView::Style);
    settings.collect(
        obj,
        "",
        String::new(),
        style || is_plot(path) && !settings.query.is_empty(),
    );
    let mut sections = Vec::new();
    for part in &settings.parts {
        for row in &part.rows {
            let section = (
                row.spec.section,
                row.spec.section.map_or(row.spec.group, Section::label),
            );
            if !sections.contains(&section) {
                sections.push(section);
            }
        }
    }
    let mut additions = Vec::new();
    if others.is_empty() && settings.query.is_empty() && plot_kind(obj).is_some_and(PlotKind::is_xy)
    {
        for &(seg, label, section) in novaplot_plot::Plot::OPTIONAL_PARTS {
            if obj.is_relevant(seg) {
                continue;
            }
            additions.push((seg, label, section));
            let heading = (Some(section), section.label());
            if !sections.contains(&heading) {
                sections.push(heading);
            }
        }
    }
    sections.sort_by_key(|s| s.0);
    let kind = obj.type_schema().name;
    for (section, name) in sections {
        if !heading(ui, state, kind, name, section != Some(Section::Advanced)) {
            continue;
        }
        let buttons: Vec<_> = additions
            .iter()
            .filter(|(_, _, s)| Some(*s) == section)
            .map(|&(seg, label, _)| (seg, label))
            .collect();
        if !buttons.is_empty() {
            add_buttons(ui, &buttons, path, events);
        }
        for part in &settings.parts {
            let rows: Vec<_> = part
                .rows
                .iter()
                .filter(|r| {
                    r.spec.section == section && (section.is_some() || r.spec.group == name)
                })
                .collect();
            if rows.is_empty() {
                continue;
            }
            if !part.name.is_empty()
                && !ui
                    .push_id((name, &part.name), |ui| {
                        heading(ui, state, &format!("{kind}/{name}"), &part.name, false)
                    })
                    .inner
            {
                continue;
            }
            let id = (path, name, &part.name);
            grid(ui, id, rows, state, events);
        }
    }
    if is_plot(path) && !style && ui.button(format!("{}…", style_label(obj))).clicked() {
        state.pending = Some(PlotView::Style);
        events.push(InspectorEvent::Select(path.clone()));
    }
}
