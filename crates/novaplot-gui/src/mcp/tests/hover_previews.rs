//! SI-18: AI clients can read and change the hover preview preference.

use super::*;

#[test]
fn hover_previews_are_on_by_default_and_can_be_disabled() {
    let mut h = Headless(Session::new(Project::default()));
    let (err, text) = tool(&mut h, "get_preferences", json!({}));
    assert!(!err, "{text}");
    let prefs: Json = serde_json::from_str(&text).unwrap();
    let setting = prefs["settings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["key"] == "hover_previews")
        .unwrap();
    assert_eq!(setting["value"], true);
    let (err, msg) = tool(
        &mut h,
        "set_preferences",
        json!({"changes": {"hover_previews": false}}),
    );
    assert!(!err, "{msg}");
    assert!(!h.0.prefs.get().hover_previews);
}
