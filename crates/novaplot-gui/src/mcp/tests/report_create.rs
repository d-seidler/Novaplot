//! `create_report` writes a bug report or feature request without the dialog (issue #9).

use super::*;

#[test]
fn ai_creates_a_report_and_reads_it_back() {
    let dir =
        std::env::temp_dir().join(format!("novaplot-mcp-create-report-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut h = WithReports(Session::new(Project::demo()), dir.clone(), None);
    let (e, text) = tool(
        &mut h,
        "create_report",
        json!({ "kind": "feature", "title": "χ² in titles", "description": "What happened?\nσ ok" }),
    );
    assert!(!e, "{text}");
    let summary: Json = serde_json::from_str(&text).unwrap();
    assert_eq!(summary["kind"], "feature");
    assert_eq!(summary["title"], "χ² in titles");
    assert_eq!(summary["has_project"], true);
    assert_eq!(summary["has_screenshot"], false);
    let id = summary["id"].as_str().unwrap();
    let (e, text) = tool(&mut h, "read_report", json!({ "id": id }));
    assert!(!e, "{text}");
    let report: Json = serde_json::from_str(&text).unwrap();
    let desc = report["description"].as_str().unwrap();
    assert!(
        desc.starts_with("What happened?\nσ ok") && desc.contains("AI client"),
        "{desc}"
    );
    let (e, text) = tool(&mut h, "list_reports", json!({ "status": "open" }));
    assert!(!e && text.contains(id), "{text}");

    // The project can be left out; a title is required; the kind is checked.
    let (e, text) = tool(
        &mut h,
        "create_report",
        json!({ "title": "No project", "description": "d", "include_project": false }),
    );
    assert!(!e, "{text}");
    let s: Json = serde_json::from_str(&text).unwrap();
    assert_eq!(
        (s["kind"].as_str(), s["has_project"].as_bool()),
        (Some("bug"), Some(false))
    );
    let (e, text) = tool(
        &mut h,
        "create_report",
        json!({ "title": " ", "description": "d" }),
    );
    assert!(e && text.contains("title"), "{text}");
    let (e, text) = tool(
        &mut h,
        "create_report",
        json!({ "kind": "wish", "title": "t", "description": "d" }),
    );
    assert!(e && text.contains("wish"), "{text}");
    let _ = std::fs::remove_dir_all(&dir);
}
