use super::*;

#[test]
fn markdown_source_and_resolved_names_survive_a_rename_and_undo() {
    let mut h = Headless(Session::new(Project::demo()));
    let source = "Å $x^2$ [[ graph1 |plot]] and `[[Graph1]]`";
    let (err, msg) = tool(&mut h, "create_note", json!({"name":"Log","text":source}));
    assert!(!err, "{msg}");
    let read = |h: &mut Headless| {
        let (err, msg) = tool(h, "get_properties", json!({"note":"Log"}));
        assert!(!err, "{msg}");
        serde_json::from_str::<Json>(&msg).unwrap()
    };
    assert_eq!(read(&mut h)["text"], source);
    let (err, msg) = tool(
        &mut h,
        "document",
        json!({"kind":"graph", "graph":0, "action":"rename", "name":"Result"}),
    );
    assert!(!err, "{msg}");
    let note = read(&mut h);
    assert_eq!(note["text"], source.replace("graph1", "Result"));
    assert_eq!(note["links"], json!(["Result"]));
    let (err, msg) = tool(&mut h, "run_command", json!({"id":"edit.undo"}));
    assert!(!err, "{msg}");
    assert_eq!(read(&mut h)["text"], source);
}
