//! Canvas items are called frames, native windows windows (MW-0, decision §6.2 of
//! `docs/design/multi-window.md`): the Window menu has a Frames submenu, and its commands say
//! "frame" in their labels and tooltips while ids and shortcuts stay.

use super::*;

/// Whether `text` uses the word "window" or "windows" (not as part of a longer word).
fn says_window(text: &str) -> bool {
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .any(|w| w == "window" || w == "windows")
}

/// Every command of Window › Frames speaks of frames, not windows, in its label and tooltip.
/// (Ids and shortcuts are checked by the golden file `tests/data/commands.txt`.)
#[test]
fn frame_commands_say_frame_not_window() {
    let frames: Vec<_> = COMMANDS
        .iter()
        .filter(|c| c.submenu() == Some("Frames"))
        .collect();
    assert!(frames.len() > 10, "{}", frames.len());
    for c in &frames {
        assert!(!says_window(c.label), "{}: {}", c.id, c.label);
        assert!(!says_window(c.description), "{}: {}", c.id, c.description);
    }
    // The frame commands moved into the Window menu (MW-2).
    assert_eq!(
        spec(Cmd::CloseTab).menu_path(),
        "Window › Frames › Close frame"
    );
}
