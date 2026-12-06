//! Keyboard shortcuts through `get_preferences` and `set_preferences`.

use super::*;

fn shortcuts(h: &mut Headless) -> Json {
    let (e, text) = tool(h, "get_preferences", json!({}));
    assert!(!e, "{text}");
    serde_json::from_str::<Json>(&text).unwrap()["shortcuts"].clone()
}

fn set(h: &mut Headless, changes: Json) -> (bool, String) {
    tool(
        h,
        "set_preferences",
        json!({ "changes": { "shortcuts": changes } }),
    )
}

/// A shortcut is set in the editor's text form and read back; keys another command has where
/// this one runs are refused (nothing changes); null gives the built-in shortcut back and ""
/// removes it.
#[test]
fn set_conflict_and_reset_shortcuts() {
    let mut h = Headless(Session::new(Project::demo()));
    let save = shortcuts(&mut h)["file.save"].clone();
    assert!(save.as_str().is_some_and(|s| s.contains('S')), "{save}");
    assert_eq!(shortcuts(&mut h)["edit.undo"], "Ctrl/⌘+Z");

    let (e, msg) = set(&mut h, json!({ "file.save": "Ctrl/⌘+Alt+F9" }));
    assert!(!e && msg.contains("Changed 1"), "{msg}");
    assert_eq!(shortcuts(&mut h)["file.save"], "Ctrl/⌘+Alt/Option+F9");
    assert_eq!(
        h.0.prefs
            .get()
            .shortcuts
            .get("file.save")
            .map(String::as_str),
        Some("Ctrl/⌘+Alt/Option+F9")
    );

    // Ctrl/⌘+Z belongs to Undo everywhere.
    let (e, msg) = set(&mut h, json!({ "file.save": "Ctrl/⌘+Z", "view.split": "" }));
    assert!(
        e && msg.contains("already the shortcut of edit.undo"),
        "{msg}"
    );
    assert_eq!(shortcuts(&mut h)["file.save"], "Ctrl/⌘+Alt/Option+F9");
    assert!(
        !h.0.prefs.get().shortcuts.contains_key("view.split"),
        "all or nothing"
    );
    // Moving Undo away in the same call frees the keys.
    let (e, msg) = set(
        &mut h,
        json!({ "file.save": "Ctrl/⌘+Z", "edit.undo": "Ctrl/⌘+Alt+F8" }),
    );
    assert!(!e && msg.contains("Changed 2"), "{msg}");
    assert_eq!(shortcuts(&mut h)["file.save"], "Ctrl/⌘+Z");

    let (e, msg) = set(&mut h, json!({ "file.save": null, "edit.undo": null }));
    assert!(!e, "{msg}");
    assert_eq!(shortcuts(&mut h)["file.save"], save);
    assert_eq!(shortcuts(&mut h)["edit.undo"], "Ctrl/⌘+Z");
    assert!(h.0.prefs.get().shortcuts.is_empty());

    let (e, msg) = set(&mut h, json!({ "edit.undo": "" }));
    assert!(!e, "{msg}");
    assert_eq!(shortcuts(&mut h)["edit.undo"], "", "no shortcut");
}

/// Unknown commands, unreadable keys and wrong types are refused with the next step.
#[test]
fn bad_shortcuts_are_refused() {
    let mut h = Headless(Session::new(Project::demo()));
    let (e, msg) = set(&mut h, json!({ "no.such": "F9" }));
    assert!(e && msg.contains("no command 'no.such'"), "{msg}");
    let (e, msg) = set(&mut h, json!({ "file.save": "Hyper+A" }));
    assert!(e && msg.contains("cannot read 'Hyper+A'"), "{msg}");
    let (e, msg) = set(&mut h, json!({ "file.save": 5 }));
    assert!(e && msg.contains("needs a shortcut text"), "{msg}");
    let (e, msg) = set(&mut h, json!("F9"));
    assert!(e && msg.contains("an object of command id"), "{msg}");
    assert!(h.0.prefs.get().shortcuts.is_empty());
}
