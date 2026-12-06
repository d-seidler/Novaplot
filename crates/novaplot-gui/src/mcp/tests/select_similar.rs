//! Select similar through the headless command registry (SI-19).

use super::*;

#[test]
fn select_similar_commands_run_headless() {
    let mut host = Headless(Session::new(Project::demo()));
    let path = "layer:0/plot:0";
    let context = json!({ "graph": 0, "paths": [path] });
    for (id, expected) in [
        ("edit.select_same_kind", vec![path, "layer:0/plot:2"]),
        ("edit.select_same_style", vec![path]),
        (
            "edit.select_same_data",
            vec![path, "layer:0/plot:1", "layer:0/plot:2"],
        ),
    ] {
        let (error, message) = tool(
            &mut host,
            "run_command",
            json!({ "id": id, "context": context }),
        );
        assert!(!error, "{id}: {message}");
        assert_eq!(
            host.0.selected(),
            expected
                .into_iter()
                .map(ObjectPath::parse)
                .collect::<Vec<_>>(),
            "{id}"
        );
    }
    let (error, message) = tool(
        &mut host,
        "run_command",
        json!({ "id": "edit.select_same_style", "context": { "graph": 0, "path": "title" } }),
    );
    assert!(
        error && message.contains("no plot is selected"),
        "{message}"
    );
}
