//! Attached clients use the same per-window history as the View menu.

use super::*;
use crate::app::testkit::test_app;

#[test]
fn run_command_revisits_the_window_shown_by_the_client() {
    let mut app = test_app();
    let (err, msg) = tool(&mut app, "window", json!({"action":"show", "workbook":0}));
    assert!(!err, "{msg}");
    for (id, expected) in [("view.back", "graph:0"), ("view.forward", "workbook:0")] {
        let (err, msg) = tool(&mut app, "run_command", json!({"id":id}));
        assert!(!err, "{msg}");
        assert_eq!(Host::active_window(&mut app).as_deref(), Some(expected));
    }
}
