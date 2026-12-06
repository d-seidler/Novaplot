use super::*;
use std::collections::HashSet;

fn shortcuts(c: &CommandSpec) -> impl Iterator<Item = KeyboardShortcut> {
    [c.shortcut, c.alt_shortcut].into_iter().flatten()
}

/// QOL-23: every shortcut reads back from its text, overrides replace the built-in
/// shortcuts, and a shortcut taken where the command runs is a conflict.
#[test]
fn shortcut_overrides_and_conflicts() {
    for c in COMMANDS {
        for s in shortcuts(c) {
            assert_eq!(parse_shortcut(&shortcut_text(&s)), Some(s), "{}", c.id);
        }
    }
    assert_eq!(parse_shortcut("Ctrl/⌘+Nonsense"), None);
    assert_eq!(parse_shortcut("Hyper+A"), None);
    let save = spec(Cmd::SaveProject);
    let mut o = ShortcutOverrides::new();
    assert_eq!(
        shortcuts_with(save, &o),
        shortcuts(save).collect::<Vec<_>>()
    );
    o.insert(save.id.into(), "Ctrl/⌘+Alt/Option+F9".into());
    let f9 = KeyboardShortcut::new(CMD_ALT, Key::F9);
    assert_eq!(shortcuts_with(save, &o), [f9]);
    o.insert(save.id.into(), String::new());
    assert!(shortcuts_with(save, &o).is_empty(), "removed");
    // Ctrl/⌘+Z belongs to Undo everywhere.
    let z = KeyboardShortcut::new(CMD, Key::Z);
    assert_eq!(
        shortcut_conflict(save, &z, &o).map(|c| c.cmd),
        Some(Cmd::Undo)
    );
    assert!(shortcut_conflict(save, &f9, &o).is_none());
    o.insert(spec(Cmd::Undo).id.into(), "Ctrl/⌘+Alt/Option+F9".into());
    assert!(shortcut_conflict(save, &z, &o).is_none(), "Undo moved away");
    assert!(runs_on_shortcut_with(
        spec(Cmd::Undo),
        &f9,
        FrontKind::Graph,
        &o
    ));
}

#[test]
fn registry_is_consistent() {
    let mut ids = HashSet::new();
    for c in COMMANDS {
        assert!(ids.insert(c.id), "duplicate id {}", c.id);
        assert!(!c.description.is_empty(), "{} has no description", c.id);
        assert!(!c.places.is_empty(), "{} is in no menu", c.id);
        assert_eq!(spec(c.cmd).id, c.id);
    }
}

/// A shortcut belongs to one command, or to commands for different places (Ctrl/⌘+D
/// fills down in a worksheet and duplicates elsewhere): their scopes never overlap, so
/// exactly one of them runs.
#[test]
fn shortcuts_are_unique_within_a_scope() {
    for (i, a) in COMMANDS.iter().enumerate() {
        for b in &COMMANDS[i + 1..] {
            for s in shortcuts(a) {
                if shortcuts(b).any(|t| t == s) {
                    assert!(
                        !a.scope.overlaps(b.scope),
                        "shortcut {} is used by {} and {} in the same place",
                        shortcut_text(&s),
                        a.id,
                        b.id
                    );
                }
            }
        }
    }
}

/// A scope never switches a shortcut off: wherever it is pressed, one command runs. A
/// command with a narrower scope still runs elsewhere unless another command has the
/// shortcut there.
#[test]
fn every_shortcut_runs_one_command_everywhere() {
    for c in COMMANDS {
        for s in shortcuts(c) {
            for front in [FrontKind::Worksheet, FrontKind::Graph, FrontKind::Other] {
                let running: Vec<&str> = COMMANDS
                    .iter()
                    .filter(|o| shortcuts(o).any(|t| t == s) && runs_on_shortcut(o, &s, front))
                    .map(|o| o.id)
                    .collect();
                assert_eq!(
                    running.len(),
                    1,
                    "{} in {front:?}: {running:?}",
                    shortcut_text(&s)
                );
            }
        }
    }
    let d = KeyboardShortcut::new(CMD, Key::D);
    assert!(runs_on_shortcut(
        spec(Cmd::FillDown),
        &d,
        FrontKind::Worksheet
    ));
    assert!(!runs_on_shortcut(
        spec(Cmd::Duplicate),
        &d,
        FrontKind::Worksheet
    ));
    assert!(runs_on_shortcut(spec(Cmd::Duplicate), &d, FrontKind::Graph));
}

/// Ids and shortcuts are what scripts, AI clients and users' habits rely on: they change
/// only on purpose. The list is stored in `tests/data/commands.txt`; after a deliberate
/// change, update it with `NOVAPLOT_UPDATE_COMMANDS=1 cargo test -p novaplot-gui commands`.
#[test]
fn ids_and_shortcuts_are_stable() {
    let now: String = COMMANDS
        .iter()
        .map(|c| format!("{}\t{}\n", c.id, shortcuts_text(c)))
        .collect();
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/commands.txt");
    if std::env::var_os("NOVAPLOT_UPDATE_COMMANDS").is_some() {
        std::fs::write(path, &now).unwrap();
    }
    let stored = std::fs::read_to_string(path).unwrap_or_default();
    for (a, b) in stored.lines().zip(now.lines()) {
        assert_eq!(
            a, b,
            "command id or shortcut changed (see the test's comment)"
        );
    }
    assert_eq!(
        stored.lines().count(),
        now.lines().count(),
        "commands added or removed"
    );
}

mod menus;
mod toolbar;

#[test]
fn frequent_commands_have_shortcuts() {
    let frequent: Vec<&CommandSpec> = COMMANDS.iter().filter(|c| c.frequent).collect();
    assert!(frequent.len() >= 10);
    for c in frequent {
        assert!(
            c.shortcut.is_some(),
            "{} is used often and has no shortcut",
            c.id
        );
    }
}
