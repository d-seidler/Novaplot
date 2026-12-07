use super::*;
use crate::app::testkit::{app_on, frame_in, input_in, run_frame_in, session};

#[test]
fn create_graph_after_closing_an_undone_folder_window() {
    let mut project = Project::demo();
    project.graphs.clear();
    let mut column = project.workbooks[0].columns[1].clone();
    column.meta.short_name = "E".into();
    project.workbooks[0].columns.push(column);
    let mut app = app_on(project);
    let mut call = |name, args| {
        let (error, message) = tool(&mut app, name, args);
        assert!(!error, "{name}: {message}");
        let mut input = input_in(&app, 0, vec![]);
        input
            .viewports
            .entry(egui::ViewportId::ROOT)
            .or_default()
            .fullscreen = Some(true);
        frame_in(&mut app, 0, input);
        if Host::windows(&mut app).len() == 2 {
            run_frame_in(&mut app, 1, vec![]);
        }
        message
    };
    let folder = "XRD θ-2θ";
    call("folders", json!({"action":"new", "name":folder}));
    call(
        "window",
        json!({"action":"open", "kind":"canvas", "folder":folder}),
    );
    let graph = |window, name| {
        json!({"window":window, "workbook":"Book1", "x":"A",
        "y":["B","C","D","E"], "kind":"line", "frame_origin":[20,20], "name":name})
    };
    call("create_graph", graph(2, "First"));
    assert!(call("undo_to", json!({"position":0})).contains("Undone 2 steps"));
    let windows: Json = serde_json::from_str(&call("list_windows", json!({}))).unwrap();
    call("window", json!({"action":"close", "window":2}));
    call("create_graph", graph(1, "Second"));
    assert_eq!(windows[1]["folder"], "");
    assert!(
        session(&app)
            .project
            .graphs
            .iter()
            .any(|g| g.name == "Second")
    );
}
