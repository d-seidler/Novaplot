//! Publish saved reports via the relay, using curl for TLS.

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::SystemTime;

use novaplot_session::report_send::{self, RELAY_KEY, SendOutcome};
use novaplot_session::reports;
use serde_json::Value as Json;

pub(crate) const OFF: &str = "off";

pub(crate) fn url() -> String {
    #[cfg(test)]
    return OFF.into();
    #[cfg(not(test))]
    std::env::var("NOVAPLOT_REPORT_URL").unwrap_or_else(|_| report_send::RELAY_URL.into())
}

pub(crate) fn post(url: &str, payload: &Json) -> SendOutcome {
    let child = Command::new("curl")
        .args([
            "-q",
            "-sS",
            "--max-time",
            "20",
            "--proto",
            "=http,https",
            "-H",
            "Content-Type: application/json",
            "-H",
            &format!("X-Novaplot-Key: {RELAY_KEY}"),
            "--data-binary",
            "@-",
            "-w",
            "\n%{http_code}",
            "--",
            url,
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn();
    let mut child = match child {
        Ok(child) => child,
        Err(e) => {
            return SendOutcome::Failed(format!(
                "Could not send the report: curl could not be started ({e})."
            ));
        }
    };
    // Curl may close stdin if it fails early. Its exit code or HTTP answer gives the reason.
    let _ = child
        .stdin
        .take()
        .expect("piped stdin")
        .write_all(payload.to_string().as_bytes());
    let out = match child.wait_with_output() {
        Ok(out) => out,
        Err(e) => {
            return SendOutcome::Failed(format!("Could not read the report relay's answer: {e}"));
        }
    };
    let mut parts = out.stdout.rsplitn(2, |&b| b == b'\n');
    let status = parts.next().unwrap_or_default();
    let body = parts.next().unwrap_or_default();
    let http = std::str::from_utf8(status)
        .ok()
        .and_then(|s| s.trim().parse::<u16>().ok())
        .filter(|&n| n != 0);
    report_send::classify(
        out.status.code(),
        http,
        std::str::from_utf8(body).unwrap_or_default(),
    )
}

/// Send a saved bundle, reusing an issue URL already recorded for it.
pub(crate) fn send_saved(dir: &Path, id: &str, url: &str) -> Result<SendOutcome, String> {
    if url == OFF {
        let report = reports::read_json(dir, id)?;
        return Ok(report_send::sent_issue(&report["sent"])
            .unwrap_or_else(|| SendOutcome::Failed("Report sending is disabled.".into())));
    }
    send_with(dir, id, |payload| post(url, payload))
}

pub(crate) fn send_with(
    dir: &Path,
    id: &str,
    post: impl FnOnce(&Json) -> SendOutcome,
) -> Result<SendOutcome, String> {
    let report = reports::read_json(dir, id)?;
    if let Some(sent) = report_send::sent_issue(&report["sent"]) {
        return Ok(sent);
    }
    let payload = report_send::payload(&report, &format!("{id}.zip"));
    let outcome = post(&payload);
    let updated = match &outcome {
        SendOutcome::Sent { url, number } => {
            report_send::mark_sent(dir, id, url, *number, SystemTime::now())?
        }
        SendOutcome::Queued(_) => report_send::mark_queued(dir, id)?,
        SendOutcome::Failed(_) if report["queued"] == true || report["status"] == "queued" => {
            report_send::clear_queued(dir, id)?
        }
        SendOutcome::Failed(_) => return Ok(outcome),
    };
    Ok(report_send::sent_issue(&updated["sent"]).unwrap_or(outcome))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read};
    use std::net::TcpListener;
    use std::time::{Duration, Instant};

    #[test]
    fn curl_posts_json_and_reads_the_issue() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let url = format!("http://{}/v1/reports", listener.local_addr().unwrap());
        let issue = "https://github.com/d-seidler/Novaplot/issues/12";
        let payload = serde_json::json!({ "title": "Axis labels overlap", "kind": "bug" });
        std::thread::scope(|scope| {
            let server = scope.spawn(|| {
                let start = Instant::now();
                let mut socket = loop {
                    match listener.accept() {
                        Ok((socket, _)) => break socket,
                        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                            assert!(start.elapsed() < Duration::from_secs(5), "curl did not connect");
                            std::thread::sleep(Duration::from_millis(5));
                        }
                        Err(e) => panic!("{e}"),
                    }
                };
                socket.set_nonblocking(false).unwrap();
                socket.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
                let mut reader = BufReader::new(&mut socket);
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                assert!(line.starts_with("POST /v1/reports HTTP/"));
                let mut length = 0;
                let mut headers = Vec::new();
                loop {
                    line.clear();
                    assert_ne!(reader.read_line(&mut line).unwrap(), 0);
                    let line = line.trim_end();
                    if line.is_empty() {
                        break;
                    }
                    let (key, value) = line.split_once(':').unwrap();
                    if key.eq_ignore_ascii_case("content-length") {
                        length = value.trim().parse().unwrap();
                    }
                    headers.push((key.to_ascii_lowercase(), value.trim().to_owned()));
                }
                assert!(headers.contains(&("content-type".into(), "application/json".into())));
                assert!(headers.contains(&("x-novaplot-key".into(), RELAY_KEY.into())));
                let mut bytes = vec![0; length];
                reader.read_exact(&mut bytes).unwrap();
                assert_eq!(serde_json::from_slice::<Json>(&bytes).unwrap(), payload);
                let reply = serde_json::json!({ "url": issue, "number": 12, "duplicate": false });
                let reply = reply.to_string();
                write!(socket, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}", reply.len()).unwrap();
            });
            assert_eq!(
                post(&url, &payload),
                SendOutcome::Sent {
                    url: issue.into(),
                    number: 12
                }
            );
            server.join().unwrap();
        });
    }
}
