//! A headless duplicate uses the same spacing as a canvas duplicate.

use super::*;

#[test]
fn duplicate_after_position_edit_uses_both_components() {
    let mut project = Project::demo();
    project.graphs[0].annotations = vec![novaplot_plot::TextLabel::default()];
    let mut host = Headless(Session::new(project));
    for (name, args) in [
        (
            "run_command",
            json!({"id":"edit.duplicate", "context":{"graph":0,"path":"text:0"}}),
        ),
        (
            "set_properties",
            json!({"graph":0,"changes":[
                {"path":"text:1","key":"x","value":42.0},
                {"path":"text:1","key":"y","value":62.0}
            ]}),
        ),
        (
            "run_command",
            json!({"id":"edit.duplicate", "context":{"graph":0,"path":"text:1"}}),
        ),
    ] {
        let (error, message) = tool(&mut host, name, args);
        assert!(!error, "{message}");
    }
    let t = &host.0.project.graphs[0].annotations[2];
    assert_eq!((t.x, t.y), (34.0, 74.0));
}
