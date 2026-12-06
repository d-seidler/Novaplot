//! The shortcut editor, the Shortcuts section of the preferences page: every command with its
//! shortcut. A click on a shortcut waits for the new keys; keys that another command uses
//! where this one runs are refused with that command's name. Changes are stored in
//! `Preferences::shortcuts` and can be reset one by one or all together.

use egui::{Key, KeyboardShortcut, Modifiers, RichText, Ui};

use crate::commands::{
    COMMANDS, CommandSpec, ShortcutOverrides, shortcut_conflict, shortcut_text, shortcuts_with,
};

/// A change the user made in the shortcut editor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShortcutEdit {
    /// Give command `id` the shortcut `text` (as [`shortcut_text`] writes it).
    Set(&'static str, String),
    /// Give command `id` its built-in shortcuts again.
    Reset(&'static str),
    /// Give every command its built-in shortcuts again.
    ResetAll,
}

/// What the editor is doing: the command waiting for keys, and the last refusal.
#[derive(Debug, Clone, Default)]
struct EditorState {
    recording: Option<&'static str>,
    error: Option<String>,
}

fn state_id() -> egui::Id {
    egui::Id::new("novaplot_shortcut_editor")
}

fn state(ctx: &egui::Context) -> EditorState {
    ctx.data(|d| d.get_temp(state_id())).unwrap_or_default()
}

/// `true` while the editor waits for the keys of a new shortcut: the window then runs no
/// command on a shortcut.
pub fn is_recording(ctx: &egui::Context) -> bool {
    state(ctx).recording.is_some()
}

/// The modifiers of a pressed key as a shortcut stores them: Ctrl on Windows and Linux and ⌘
/// on macOS are both "Ctrl/⌘"; Ctrl on macOS stays Ctrl.
fn neutral(m: Modifiers) -> Modifiers {
    Modifiers {
        alt: m.alt,
        shift: m.shift,
        command: m.command || m.mac_cmd,
        ctrl: m.ctrl && !(m.command || m.mac_cmd),
        mac_cmd: false,
    }
}

/// `true` if command `c` matches the search `filter` (lower case): label, menu path, id or
/// shortcut.
fn matches(c: &CommandSpec, keys: &str, filter: &str) -> bool {
    filter.is_empty()
        || c.label.to_lowercase().contains(filter)
        || c.menu_path().to_lowercase().contains(filter)
        || c.id.contains(filter)
        || keys.to_lowercase().contains(filter)
}

/// The keys of command `c` as text, `—` for none.
fn keys_text(c: &CommandSpec, overrides: &ShortcutOverrides) -> String {
    let keys: Vec<String> = shortcuts_with(c, overrides)
        .iter()
        .map(shortcut_text)
        .collect();
    if keys.is_empty() {
        "—".into()
    } else {
        keys.join(" or ")
    }
}

/// Takes the key pressed for command `id`: the new shortcut, or the reason it is refused.
fn take_keys(
    ui: &Ui,
    id: &'static str,
    overrides: &ShortcutOverrides,
) -> Option<Result<String, String>> {
    let (key, mods) = ui.input(|i| {
        i.events.iter().find_map(|e| match e {
            egui::Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } => Some((*key, *modifiers)),
            _ => None,
        })
    })?;
    // The key belongs to the editor: no command or widget reacts to it.
    ui.input_mut(|i| i.consume_key(mods, key));
    if key == Key::Escape && mods.is_none() {
        return Some(Err(String::new()));
    }
    let shortcut = KeyboardShortcut::new(neutral(mods), key);
    let text = shortcut_text(&shortcut);
    let spec = COMMANDS.iter().find(|c| c.id == id)?;
    Some(match shortcut_conflict(spec, &shortcut, overrides) {
        Some(other) => Err(format!(
            "{text} is already the shortcut of {} ({}). Choose other keys, or give that command other keys first.",
            other.label.trim_end_matches('…'),
            other.menu_path()
        )),
        None => Ok(text),
    })
}

/// Shows the Shortcuts section: the commands matching `filter` (lower case) with their
/// shortcuts under `overrides`. Returns the changes the user made.
pub fn show(ui: &mut Ui, overrides: &ShortcutOverrides, filter: &str) -> Vec<ShortcutEdit> {
    let ctx = ui.ctx().clone();
    let mut st = state(&ctx);
    let mut edits = Vec::new();
    if let Some(id) = st.recording
        && let Some(result) = take_keys(ui, id, overrides)
    {
        st.recording = None;
        match result {
            Ok(text) => {
                st.error = None;
                edits.push(ShortcutEdit::Set(id, text));
            }
            Err(e) => st.error = (!e.is_empty()).then_some(e),
        }
    }
    let rows: Vec<(&CommandSpec, String)> = COMMANDS
        .iter()
        .map(|c| (c, keys_text(c, overrides)))
        .filter(|(c, keys)| matches(c, keys, filter))
        .collect();
    let section_matches = "shortcuts keyboard keys".contains(filter);
    if rows.is_empty() && !section_matches {
        ctx.data_mut(|d| d.insert_temp(state_id(), st));
        return edits;
    }
    egui::CollapsingHeader::new(RichText::new("Shortcuts").strong())
        .id_salt(("group", "Shortcuts"))
        .default_open(true)
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(
                        "Click a shortcut, then press the new keys (Esc: cancel). Keys another command uses in the same place are refused.",
                    )
                    .weak(),
                );
                if !overrides.is_empty()
                    && ui
                        .button("Reset all")
                        .on_hover_text("Give every command its built-in shortcut again.")
                        .clicked()
                {
                    st = EditorState::default();
                    edits.push(ShortcutEdit::ResetAll);
                }
            });
            if let Some(e) = &st.error {
                crate::notices::banner(ui, e);
            }
            egui::Grid::new("shortcut_rows")
                .num_columns(3)
                .striped(true)
                .spacing([8.0, 4.0])
                .show(ui, |ui| {
                    for (c, keys) in &rows {
                        ui.label(c.label).on_hover_text(c.menu_path());
                        let waiting = st.recording == Some(c.id);
                        let text = if waiting {
                            RichText::new("Press keys…").italics()
                        } else {
                            RichText::new(keys.as_str()).monospace()
                        };
                        let r = ui
                            .add(egui::Button::new(text).selected(waiting))
                            .on_hover_text("Click, then press the new keys.");
                        if r.clicked() {
                            st.recording = (!waiting).then_some(c.id);
                            st.error = None;
                        }
                        if overrides.contains_key(c.id) {
                            if ui
                                .small_button("Reset")
                                .on_hover_text(format!(
                                    "Back to the built-in shortcut ({}).",
                                    keys_text(c, &ShortcutOverrides::new())
                                ))
                                .clicked()
                            {
                                edits.push(ShortcutEdit::Reset(c.id));
                            }
                        } else {
                            ui.label("");
                        }
                        ui.end_row();
                    }
                });
        });
    ctx.data_mut(|d| d.insert_temp(state_id(), st));
    edits
}
