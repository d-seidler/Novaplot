//! The report tools preserve a local bundle when sending is skipped or disabled.

use super::*;

fn host(name: &str) -> WithReports {
    let dir = std::env::temp_dir().join(format!(
        "novaplot-mcp-report-send-{name}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    WithReports(Session::new(Project::demo()), dir, None)
}

#[test]
fn create_report_with_send_false_only_saves() {
    let mut host = host("skip");
    let (error, text) = tool(
        &mut host,
        "create_report",
        json!({
            "title": "Axis labels overlap", "description": "After zooming in.", "send": false,
        }),
    );
    assert!(!error, "{text}");
    let summary: Json = serde_json::from_str(&text).unwrap();
    assert_eq!(summary["status"], "open");
    assert!(summary.get("error").is_none());
    assert!(summary.get("sent").is_none());
    let report = reports::read_json(&host.1, summary["id"].as_str().unwrap()).unwrap();
    assert!(report.get("sent").is_none());
    assert!(report.get("queued").is_none());
    std::fs::remove_dir_all(&host.1).unwrap();
}

#[test]
fn disabled_sender_returns_an_error_with_the_saved_report() {
    let mut host = host("disabled");
    let (error, text) = tool(
        &mut host,
        "create_report",
        json!({
            "title": "Axis labels overlap", "description": "After zooming in.",
        }),
    );
    assert!(!error, "{text}");
    let summary: Json = serde_json::from_str(&text).unwrap();
    assert_eq!(summary["error"], "Report sending is disabled.");
    assert_eq!(summary["status"], "open");
    let id = summary["id"].as_str().unwrap();
    let (error, text) = tool(&mut host, "send_report", json!({ "id": id }));
    assert!(!error, "{text}");
    let retry: Json = serde_json::from_str(&text).unwrap();
    assert_eq!(retry["error"], summary["error"]);
    assert_eq!(retry["status"], "open");
    let report = reports::read_json(&host.1, id).unwrap();
    assert!(report.get("sent").is_none());
    assert!(report.get("queued").is_none());
    std::fs::remove_dir_all(&host.1).unwrap();
}
