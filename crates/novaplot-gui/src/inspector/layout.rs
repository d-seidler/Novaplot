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
    parent_peers: Vec<(ObjectPath, &'a dyn Inspect)>,
}

impl Row<'_> {
    fn show(
        &self,
        ui: &mut Ui,
        focus: &mut Option<&'static str>,
        events: &mut Vec<InspectorEvent>,
    ) {
        let start = events.len();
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
        if self.parent_peers.is_empty() {
            return;
        }
        for event in &mut events[start..] {
            let key = self.spec.key;
            let value = match event {
                InspectorEvent::Set { value, .. } => Some(value.clone()),
                InspectorEvent::SetMany(sets) if sets.len() == 1 => Some(sets[0].2.clone()),
                InspectorEvent::Reset { .. } => None,
                _ => continue,
            };
            let owners = std::iter::once((&self.path, self.object))
                .chain(self.parent_peers.iter().map(|(p, obj)| (p, *obj)));
            *event = InspectorEvent::SetMany(
                owners
                    .filter_map(|(p, obj)| {
                        Some((
                            p.clone(),
                            key,
                            value.clone().or_else(|| obj.default_value(key))?,
                        ))
                    })
                    .collect(),
            );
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
        parent_peers: Vec::new(),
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
    essential_grid(ui, (obj, path), others, |_| None, state, events);
}

/// Shows essentials in schema order, resolving parent fields against each selection.
pub(super) fn graph_essentials(
    ui: &mut Ui,
    graph: &Graph,
    selection: (&dyn Inspect, &ObjectPath),
    peers: (&[&dyn Inspect], &[ObjectPath]),
    state: &mut InspectorState,
    events: &mut Vec<InspectorEvent>,
) {
    let parent_row = |e: &Essential| {
        let path = e.owner_path(selection.1)?;
        let obj = path.resolve(graph)?;
        let spec = obj.props().iter().find(|p| p.key == e.parts().1)?;
        let mut owners = Vec::new();
        for peer in peers.1 {
            let p = e.owner_path(peer)?;
            if p != path && !owners.iter().any(|(other, _)| other == &p) {
                let owner = p.resolve(graph)?;
                owners.push((p, owner));
            }
        }
        let others: Vec<_> = owners.iter().map(|(_, owner)| *owner).collect();
        let mut r = row(obj, &path, &others, "", *spec, e.label)?;
        r.parent_peers = owners;
        Some(r)
    };
    essential_grid(ui, selection, peers.0, parent_row, state, events);
}

fn essential_grid<'a>(
    ui: &mut Ui,
    (obj, path): (&'a dyn Inspect, &ObjectPath),
    others: &[&dyn Inspect],
    parent_row: impl Fn(&Essential) -> Option<Row<'a>>,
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
            if part == ".." {
                return parent_row(e);
            }
            let owner = resolve_part(obj, part)?;
            let spec = owner.props().iter().find(|p| p.key == key)?;
            row(owner, path, others, part, *spec, e.label)
        })
        .filter(|r| r.spec.matches_filter(&query))
        .collect();
    if !rows.is_empty() {
        // Preferences is a standalone page with a named Essentials section.
        if obj.type_schema().name == "Preferences" {
            ui.label(RichText::new("Essentials").strong())
                .on_hover_text(obj.type_schema().description);
        }
        grid(ui, ("essentials", path), &rows, state, events);
        ui.separator();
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
    section_heading(ui, state, format!("{kind}/{name}"), name, default)
}

fn section_heading(
    ui: &mut Ui,
    state: &InspectorState,
    key: String,
    name: &str,
    default: bool,
) -> bool {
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
    part: String,
    fold_name: String,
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
    fn collect(&mut self, obj: &'a dyn Inspect, part: &str, fold_name: String, children: bool) {
        let rows = obj
            .props()
            .iter()
            .filter(|spec| !self.pinned.contains(&(part, spec.key)))
            .filter_map(|spec| row(obj, self.path, self.others, part, *spec, None))
            .filter(|row| {
                row.spec.matches_filter(&self.query)
                    || fold_name.to_lowercase().contains(&self.query)
            })
            .collect();
        self.parts.push(PartRows {
            name: part
                .rsplit('/')
                .next()
                .filter(|s| !s.is_empty())
                .map(|seg| short_part_name(seg, obj))
                .unwrap_or_default(),
            part: part.into(),
            fold_name: fold_name.clone(),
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
                let role = crate::graph_view::part_name(&seg, child);
                // Saved section keys use the full part title, even though the row shows only its role.
                let child_name = if part.is_empty() {
                    role
                } else {
                    format!("{fold_name} › {role}")
                };
                let sub = if part.is_empty() {
                    seg
                } else {
                    format!("{part}/{seg}")
                };
                self.collect(child, &sub, child_name, true);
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
            if rows.len() > 2
                && !part.name.is_empty()
                && !ui
                    .push_id((name, &part.part), |ui| {
                        section_heading(
                            ui,
                            state,
                            format!("{kind}/{name}/{}", part.fold_name),
                            &part.name,
                            false,
                        )
                    })
                    .inner
            {
                continue;
            }
            let id = (path, name, &part.part);
            grid(ui, id, rows, state, events);
        }
    }
}
