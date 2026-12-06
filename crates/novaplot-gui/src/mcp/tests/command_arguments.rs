//! Typed command arguments through the protocol, both headless and attached.
use super::*;

#[test]
fn discover_validate_and_run_style_arguments() {
    let mut h = Headless(Session::new(Project::demo()));
    let (error, result) = tool(
        &mut h,
        "list_commands",
        json!({"filter":"format.scale_fonts"}),
    );
    assert!(!error, "{result}");
    let commands: Json = serde_json::from_str(&result).unwrap();
    assert_eq!(commands[0]["args"]["properties"]["percent"]["unit"], "%");
    assert_eq!(commands[0]["needs_window"], false);
    let undo = h.0.history.undo_len();
    for args in [
        json!({"percent":"120"}),
        json!({"percent":0}),
        json!({"unknown":120}),
        json!(120),
        Json::Null,
    ] {
        let (error, msg) = tool(
            &mut h,
            "run_command",
            json!({"id":"format.scale_fonts","args":args,"context":{"graph":"Graph1"}}),
        );
        assert!(error, "{msg}");
        assert_eq!(h.0.history.undo_len(), undo);
    }
    let (error, msg) = tool(
        &mut h,
        "run_command",
        json!({"id":"format.scale_fonts","args":{"percent":120}}),
    );
    assert!(!error, "{msg}");
    assert_eq!(h.0.history.undo_len(), undo + 1);
    let (error, msg) = tool(
        &mut h,
        "run_command",
        json!({"id":"edit.undo","args":{"percent":120}}),
    );
    assert!(error && msg.contains("percent"), "{msg}");
    let (error, msg) = tool(&mut h, "run_command", json!({"id":"edit.undo"}));
    assert!(!error, "{msg}");
    assert_eq!(h.0.history.undo_len(), undo);
}

#[test]
fn style_choices_follow_the_project_and_delete_requires_a_choice() {
    let mut h = Headless(Session::new(Project::demo()));
    let (error, msg) = tool(
        &mut h,
        "run_command",
        json!({"id":"format.save_style","args":{"name":"Paper"},"context":{"graph":0}}),
    );
    assert!(!error, "{msg}");
    let (_, result) = tool(
        &mut h,
        "list_commands",
        json!({"filter":"format.delete_style"}),
    );
    let list: Json = serde_json::from_str(&result).unwrap();
    assert_eq!(
        list[0]["args"]["properties"]["style"]["enum"],
        json!(["Paper"])
    );
    for args in [json!({}), json!({"style":"Presentation"})] {
        let (error, msg) = tool(
            &mut h,
            "run_command",
            json!({"id":"format.delete_style","args":args}),
        );
        assert!(error, "{msg}");
    }
    let (error, msg) = tool(
        &mut h,
        "run_command",
        json!({"id":"format.delete_style","args":{"style":"Paper"}}),
    );
    assert!(!error, "{msg}");
    let (_, result) = tool(
        &mut h,
        "list_commands",
        json!({"filter":"format.delete_style"}),
    );
    let list: Json = serde_json::from_str(&result).unwrap();
    assert_eq!(list[0]["enabled"], false);
}

#[test]
fn attached_fill_takes_two_arguments_without_opening_a_dialog() {
    let mut app = crate::app::testkit::test_app();
    let (error, msg) = tool(
        &mut app,
        "run_command",
        json!({"id":"column.fill_linear","context":{"workbook":0,"columns":["B"]},"args":{"start":4.5,"step":2}}),
    );
    assert!(!error, "{msg}");
    let column = &app.session().project.workbooks[0].columns[1];
    assert_eq!(&column.to_f64_vec()[..3], &[4.5, 6.5, 8.5]);
}
