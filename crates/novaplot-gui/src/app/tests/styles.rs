//! Built-in values and styles (F-11): Save style as my default. (Reset to built-in value on a
//! property label is tested in `inspector_menu`.)

use super::*;

/// Format › Styles › Save style as my default: the next new graph has the look.
#[test]
fn saved_default_style_reaches_new_graphs() {
    let mut app = test_app();
    let page = ObjectPath::parse("page");
    session_mut(&mut app)
        .set_property(0, &page, "height", Value::Float(66.0), None)
        .unwrap();
    app.session.active_graph = Some(0);
    let msg = command(&mut app, Cmd::SaveDefaultStyle).unwrap();
    assert!(msg.contains("New graphs now look like"), "{msg}");
    let g = session_mut(&mut app).new_empty_graph();
    assert_eq!(
        page.get(&app.session.project.graphs[g], "height").unwrap(),
        Value::Float(66.0)
    );
    command(&mut app, Cmd::ClearDefaultStyle).unwrap();
    assert!(app.session.prefs.get().default_style.is_none());
}
