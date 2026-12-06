//! A client can move the same handles and toggle the same point exclusions as the graph.

use super::*;
use novaplot_session::fit_handles::HandleKind;

#[test]
fn drag_handle_and_toggle_points_edit_the_workbench() {
    let mut host = Headless(Session::new(Project::demo()));
    let project = host.0.project.clone();
    let drag = json!({
        "action": "drag_handle", "graph": 0, "plot": 1, "function": "Gauss",
        "handle": "top", "x": 4.0, "y": 2.0
    });
    let (error, message) = tool(&mut host, "fit_workbench", drag);
    assert!(!error, "{message}");
    let top = host
        .0
        .workbench_hand()
        .unwrap()
        .handles()
        .into_iter()
        .find(|h| h.kind == HandleKind::Top)
        .unwrap();
    assert_eq!(top.x, 4.0);
    assert!((top.y - 2.0).abs() < 1e-10);

    for (action, points) in [("toggle_points", vec![3, 5]), ("exclude", vec![5])] {
        let (error, message) = tool(
            &mut host,
            "fit_workbench",
            json!({
                "action": action, "points": points
            }),
        );
        assert!(!error, "{message}");
    }
    let w = host.0.fit_workbench.as_ref().unwrap();
    assert_eq!(w.excluded, [3]);
    assert!(w.rows.is_empty());
    assert_eq!(host.0.history.undo_len(), 3);
    assert_eq!(host.0.project, project);
}
