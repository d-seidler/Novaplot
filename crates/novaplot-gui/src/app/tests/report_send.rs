//! Report dialog and startup outbox, using no network.

use super::*;
use novaplot_session::report_send::SendOutcome;
use std::path::PathBuf;
use std::time::{Duration, Instant, UNIX_EPOCH};

fn reports_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "novaplot-report-window-{name}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

fn click_text(app: &mut NovaplotApp, label: &str) {
    let rect = text_rect(app, label);
    click_at(app, rect.center(), 1);
    run_frame(app, vec![]);
}

#[test]
fn send_with_relay_off_saves_and_offers_manual_options() {
    let dir = reports_dir("disabled");
    let mut app = test_app();
    app.report_outbox.dir = Some(dir.clone());
    click_text(&mut app, "Help");
    click_text(&mut app, "Report a bug / request a feature…");
    type_text(&mut app, "Axis labels overlap");
    click_text(&mut app, "Screenshot of the window");
    click_text(&mut app, "Send report");
    for label in ["Show file", "Copy as text", "Open GitHub issue in browser"] {
        text_rect(&mut app, label);
    }
    let saved = reports::list(&dir);
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].title, "Axis labels overlap");
    assert_eq!(saved[0].status, "open");
    let report = reports::read_json(&dir, &saved[0].id).unwrap();
    assert!(report.get("sent").is_none());
    assert!(report.get("queued").is_none());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn outbox_sends_oldest_first_and_announces_success_once() {
    let dir = reports_dir("outbox");
    let mut app = test_app();
    let mut ids = Vec::new();
    for (n, title) in ["Oldest", "Offline", "Newest"].into_iter().enumerate() {
        let report = reports::create(
            &dir,
            &reports::ReportInput {
                title: title.into(),
                ..Default::default()
            },
            &app.session,
            UNIX_EPOCH + Duration::from_secs(n as u64),
        )
        .unwrap();
        novaplot_session::report_send::mark_queued(&dir, &report.id).unwrap();
        ids.push(report.id);
    }
    const ISSUE: &str = "https://github.com/d-seidler/Novaplot/issues/12";
    const NOTICE: &str = "Sent 1 saved report(s) as GitHub issues.";
    let (tx, rx) = std::sync::mpsc::channel();
    app.spawn_report_outbox(dir.clone(), move |body| {
        let title = body["title"].as_str().unwrap();
        tx.send(title.to_owned()).unwrap();
        if title == "Offline" {
            SendOutcome::Queued("Offline".into())
        } else {
            SendOutcome::Sent {
                url: ISSUE.into(),
                number: 12,
            }
        }
    });
    let start = Instant::now();
    while !app.notices.iter().any(|n| n.text == NOTICE) {
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "outbox did not finish"
        );
        run_frame(&mut app, vec![]);
        std::thread::sleep(Duration::from_millis(5));
    }
    run_frame(&mut app, vec![]);
    assert_eq!(app.notices.iter().filter(|n| n.text == NOTICE).count(), 1);
    assert_eq!(rx.try_iter().collect::<Vec<_>>(), ["Oldest", "Offline"]);
    let sent = reports::read_json(&dir, &ids[0]).unwrap();
    assert_eq!(sent["status"], "sent");
    assert_eq!(sent["sent"]["url"], ISSUE);
    assert_eq!(sent["sent"]["number"], 12);
    assert!(sent["sent"]["at"].as_str().unwrap().ends_with('Z'));
    assert!(sent.get("queued").is_none());
    for id in &ids[1..] {
        let report = reports::read_json(&dir, id).unwrap();
        assert_eq!(report["status"], "queued");
        assert_eq!(report["queued"], true);
    }
    std::fs::remove_dir_all(dir).unwrap();
}
