//! The mini toolbar preference (QOL-21) through `get_preferences` and `set_preferences`.

use super::*;

#[test]
fn ai_can_switch_the_mini_toolbar_off() {
    let mut h = Headless(Session::new(Project::demo()));
    let (e, text) = tool(&mut h, "get_preferences", json!({}));
    assert!(!e, "{text}");
    let j: Json = serde_json::from_str(&text).unwrap();
    let setting = j["settings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["key"] == "mini_toolbar")
        .expect("listed")
        .clone();
    assert_eq!(setting["value"], json!(true), "on by default: {setting}");
    let (e, msg) = tool(
        &mut h,
        "set_preferences",
        json!({ "changes": { "mini_toolbar": false } }),
    );
    assert!(!e, "{msg}");
    assert!(!h.0.prefs.get().mini_toolbar);
}
