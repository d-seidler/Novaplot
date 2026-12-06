//! The preferences page: every setting of [`Preferences`] with its label, help text and a
//! search field, in sections (General, Graphs, Files: the property groups), then the
//! shortcut editor ([`shortcuts`]). The settings are drawn from their description
//! (`inspectable!`), so a new setting appears here without further code.

pub mod shortcuts;

use crate::icons::*;
use egui::{RichText, Ui};
use novaplot_core::props::{ObjectPath, Value};
use novaplot_session::prefs::Preferences;

use crate::inspector;
use shortcuts::ShortcutEdit;

/// What the user changed on the preferences page.
#[derive(Debug, Default)]
pub struct PageEdits {
    /// Settings: key and new value.
    pub settings: Vec<(&'static str, Value)>,
    /// Changes of the shortcut editor.
    pub shortcuts: Vec<ShortcutEdit>,
}

/// Shows the preferences page. Returns what the user changed.
pub fn show(ui: &mut Ui, prefs: &Preferences, filter: &mut String) -> PageEdits {
    let mut events = Vec::new();
    let mut shortcut_edits = Vec::new();
    egui::Frame::NONE
        .inner_margin(egui::Margin::same(16))
        .show(ui, |ui| {
            ui.set_max_width(560.0);
            ui.heading("Preferences");
            ui.label(
                RichText::new(
                    "Kept when Novaplot is closed; they apply to every project. Changes take effect at once.",
                )
                .weak(),
            );
            ui.add_space(8.0);
            ui.add(
                egui::TextEdit::singleline(filter)
                    .hint_text(format!("{IC_SEARCH} Search settings…"))
                    .desired_width(f32::INFINITY),
            );
            ui.add_space(8.0);
            let mut state = inspector::InspectorState::default();
            state.filter.clone_from(filter);
            let path = ObjectPath::root();
            inspector::essentials(ui, prefs, &path, &[], &mut state, &mut events);
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    inspector::settings(ui, prefs, &path, &[], &mut state, &mut events);
                    shortcut_edits =
                        shortcuts::show(ui, &prefs.shortcuts, filter.trim().to_lowercase().as_str());
                });
        });
    PageEdits {
        settings: events
            .into_iter()
            .filter_map(|e| e.single_edit(prefs))
            .collect(),
        shortcuts: shortcut_edits,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn labels(prefs: &Preferences, filter: &str) -> Vec<String> {
        let ctx = egui::Context::default();
        let mut filter = filter.to_owned();
        let mut out = ctx.run_ui(Default::default(), |ui| {
            show(ui, prefs, &mut filter);
        });
        out.textures_delta.clear();
        out.shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => Some(t.galley.text().to_owned()),
                _ => None,
            })
            .collect()
    }

    /// Every setting is on the page; the search narrows it down by label or help text.
    #[test]
    fn page_lists_all_settings_and_search_narrows_them() {
        use novaplot_core::props::Inspect;
        let prefs = Preferences::default();
        let all = labels(&prefs, "");
        for spec in prefs.type_schema().props {
            let found = if spec.section == Some(novaplot_core::props::Section::Advanced) {
                labels(&prefs, spec.key)
            } else {
                all.clone()
            };
            assert!(
                found.iter().any(|t| t == spec.label),
                "{} is missing",
                spec.label
            );
        }
        let found = labels(&prefs, "wheel");
        assert!(found.iter().any(|t| t == "Wheel zooms data"));
        assert!(!found.iter().any(|t| t == "Theme"));
    }

    /// QOL-23: the page is in sections, and the search filters the sections and the
    /// shortcuts too.
    #[test]
    fn sections_and_shortcuts_follow_the_search() {
        let prefs = Preferences::default();
        let all = labels(&prefs, "");
        for section in [
            "Essentials",
            "Appearance",
            "Data",
            "Layout",
            "Advanced",
            "Shortcuts",
        ] {
            assert!(all.iter().any(|t| t == section), "{section} is missing");
        }
        let found = labels(&prefs, "autosave");
        assert!(found.iter().any(|t| t == "Essentials"));
        assert!(found.iter().any(|t| t == "Autosave every"));
        assert!(!found.iter().any(|t| t == "Layout" || t == "Appearance"));
        assert!(!found.iter().any(|t| t == "Shortcuts"));
        let found = labels(&prefs, "redo");
        assert!(found.iter().any(|t| t == "Shortcuts"));
        assert!(found.iter().any(|t| t == "Redo"));
        assert!(!found.iter().any(|t| t == "Undo"));
    }
}
