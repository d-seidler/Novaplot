//! Report relay protocol and local outbox state. The host supplies the transport.

use std::path::Path;
use std::time::SystemTime;

use serde_json::{Value as Json, json};

use crate::reports::{self, ReportKind, ReportSummary};

/// Default endpoint for publishing a report.
pub const RELAY_URL: &str = "https://homevault.tail001efd.ts.net:10000/v1/reports";

/// Key identifying Novaplot clients to the report relay.
pub const RELAY_KEY: &str = "Rp2qr0thBFB_f5TAzJuy6fo-XA_rnznD";

/// The relay result, including whether the report should be retried.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SendOutcome {
    /// The GitHub issue was created, or had already been created for this UID.
    Sent {
        /// Link to the public issue.
        url: String,
        /// Issue number in the releases repository.
        number: u64,
    },
    /// Temporary failure and its reason.
    Queued(String),
    /// Failure that needs the user's attention.
    Failed(String),
}

/// Build the POST body from the public fields of a saved report.
pub fn payload(report: &Json, file_name: &str) -> Json {
    let s = |key| report[key].as_str().unwrap_or("");
    let legacy_uid = || {
        s("id")
            .chars()
            .take(64)
            .map(|c| {
                if c.is_ascii_alphanumeric() || matches!(c, '_' | '-') {
                    c
                } else {
                    '-'
                }
            })
            .collect::<String>()
    };
    let id = report["uid"]
        .as_str()
        .map_or_else(legacy_uid, str::to_owned);
    let kind = ReportKind::from_key(s("kind")).unwrap_or_default();
    json!({
        "id": id,
        "kind": kind.key(),
        "title": s("title"),
        "body": reports::public_issue_body(report, file_name),
        "version": s("app_version"),
        "os": format!("{} {}", s("os"), s("arch")).trim(),
    })
}

/// Decode an issue link and number from a relay response or a saved `sent` record.
pub fn sent_issue(record: &Json) -> Option<SendOutcome> {
    let url = record["url"].as_str()?;
    let number = record["number"].as_u64()?;
    if number == 0 || !(url.starts_with("https://") || url.starts_with("http://")) {
        return None;
    }
    Some(SendOutcome::Sent {
        url: url.into(),
        number,
    })
}

/// Interpret curl's exit code, the HTTP status and the relay response body.
pub fn classify(curl_exit: Option<i32>, http: Option<u16>, body: &str) -> SendOutcome {
    let reply: Json = serde_json::from_str(body).unwrap_or(Json::Null);
    let error = reply["error"].as_str().filter(|s| !s.trim().is_empty());
    if matches!(curl_exit, Some(6 | 7 | 28 | 35 | 52 | 56)) || matches!(http, Some(429 | 500..=599))
    {
        return SendOutcome::Queued(
            error
                .unwrap_or("The report relay is temporarily unavailable.")
                .into(),
        );
    }
    if curl_exit == Some(0)
        && http == Some(200)
        && let Some(sent) = sent_issue(&reply)
    {
        return sent;
    }
    SendOutcome::Failed(error.map_or_else(
        || match (curl_exit, http) {
            (Some(0), Some(200) | None) => "The report relay returned an unreadable answer.".into(),
            (Some(0), Some(status)) => format!("The report relay returned HTTP {status}."),
            (Some(code), _) => format!("Could not send the report (curl exit {code})."),
            (None, _) => "Could not send the report (curl stopped).".into(),
        },
        str::to_owned,
    ))
}

/// Record the published issue in `report.json` and remove the outbox flag.
pub fn mark_sent(
    dir: &Path,
    id: &str,
    url: &str,
    number: u64,
    now: SystemTime,
) -> Result<Json, String> {
    reports::update_delivery(dir, id, |report| {
        if sent_issue(&report["sent"]).is_some() {
            return false;
        }
        report["sent"] = json!({ "url": url, "number": number, "at": reports::timestamps(now).1 });
        report["status"] = json!("sent");
        report
            .as_object_mut()
            .expect("report object")
            .remove("queued");
        true
    })
}

/// Leave a saved report in the outbox for the next start.
pub fn mark_queued(dir: &Path, id: &str) -> Result<Json, String> {
    reports::update_delivery(dir, id, |report| {
        if sent_issue(&report["sent"]).is_some()
            || (report["queued"] == true && report["status"] == "queued")
        {
            return false;
        }
        report["queued"] = json!(true);
        report["status"] = json!("queued");
        true
    })
}

/// Remove a queued report from the outbox after a permanent relay failure.
pub fn clear_queued(dir: &Path, id: &str) -> Result<Json, String> {
    reports::update_delivery(dir, id, |report| {
        if report["queued"] != true && report["status"] != "queued" {
            return false;
        }
        report
            .as_object_mut()
            .expect("report object")
            .remove("queued");
        if report["status"] == "queued" {
            report["status"] = json!("open");
        }
        true
    })
}

/// Queued bundles, oldest first.
pub fn queued(dir: &Path) -> Vec<ReportSummary> {
    reports::list(dir)
        .into_iter()
        .rev()
        .filter(|report| report.status == "queued" && report.sent_url.is_none())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relay_success_including_duplicates() {
        let url = "https://github.com/d-seidler/Novaplot/issues/12";
        for duplicate in [false, true] {
            let body = json!({ "url": url, "number": 12, "duplicate": duplicate });
            assert_eq!(
                classify(Some(0), Some(200), &body.to_string()),
                SendOutcome::Sent {
                    url: url.into(),
                    number: 12
                }
            );
        }
    }

    #[test]
    fn temporary_curl_and_http_errors_are_queued() {
        for code in [6, 7, 28, 35, 52, 56] {
            assert!(matches!(
                classify(Some(code), None, ""),
                SendOutcome::Queued(_)
            ));
        }
        for status in [429, 500, 503, 599] {
            assert_eq!(
                classify(Some(0), Some(status), r#"{"error":"Try again later."}"#),
                SendOutcome::Queued("Try again later.".into())
            );
        }
    }

    #[test]
    fn permanent_errors_and_unreadable_successes_fail() {
        for status in [400, 401, 413] {
            assert_eq!(
                classify(Some(0), Some(status), r#"{"error":"Rejected."}"#),
                SendOutcome::Failed("Rejected.".into())
            );
        }
        for (exit, status, body) in [
            (Some(0), Some(200), "not JSON"),
            (Some(0), Some(200), r#"{"number":12}"#),
            (Some(0), Some(200), r#"{"url":"file:///tmp/x","number":12}"#),
            (Some(0), Some(404), ""),
            (Some(1), None, ""),
            (None, None, ""),
        ] {
            assert!(matches!(
                classify(exit, status, body),
                SendOutcome::Failed(_)
            ));
        }
    }

    #[test]
    fn payload_uses_the_uid_or_sanitizes_and_limits_the_old_id() {
        let id = format!("A_9-ä /{}", "x".repeat(80));
        let mut report = json!({ "id": id, "description": "The graph is blank.",
            "os": "macos", "arch": "aarch64", "app_version": "1.2.3", "kind": "bug",
            "active_graph": { "name": "Private graph" }, "history": { "undo": ["Private action"] },
            "messages": [{ "text": "Private message" }] });
        let relay = payload(&report, "report.zip");
        assert_eq!(relay["id"], format!("A_9----{}", "x".repeat(57)));
        assert_eq!(relay["os"], "macos aarch64");
        assert_eq!(relay["version"], "1.2.3");
        let body = relay["body"].as_str().unwrap();
        assert!(body.contains("The graph is blank."));
        assert!(
            body.ends_with("Screenshot and project stay with the reporter (bundle report.zip).")
        );
        assert!(!body.contains("Private"));
        assert!(reports::issue_text(&report, "report.zip").contains("Private graph"));
        report["uid"] = json!("0193ff0000017001b92e363436b7db85");
        assert_eq!(payload(&report, "report.zip")["id"], report["uid"]);
    }
}
