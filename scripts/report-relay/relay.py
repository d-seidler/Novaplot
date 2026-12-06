#!/usr/bin/env python3
"""Novaplot report relay: turns a bug report sent by Novaplot (Help › Report a bug) into an issue
in the public repository, so testers need no GitHub account and the app holds no token.

Runs as a small container on the maintainer's NAS behind Tailscale Funnel (HTTPS). Only the
standard library is used.

Protocol (version 1):

    POST /v1/reports
    Header  X-Novaplot-Key: <APP_KEY>          (shipped in the app; keeps out random scanners)
    Body    {"id": "<uuid from the app>", "kind": "bug|feature|question", "title": "...",
             "body": "...", "version": "0.0.7", "os": "macos aarch64"}
    200     {"url": "https://github.com/…/issues/12", "number": 12, "duplicate": false}
    4xx     {"error": "<text for the user>"}   (400 bad input, 401 key, 413 too large, 429 limit)
    503     {"error": "..."}                   (no token configured or GitHub unreachable: retry later)

    GET /v1/health  → {"ok": true, "configured": <token present>}

The same `id` sent twice returns the first issue again (`duplicate: true`), so the app can retry
a queued report safely. Mentions (`@name`) and the repository's own issue references in the text
are defused so a report cannot notify people.

Environment: GITHUB_TOKEN (fine-grained, Issues read/write on REPO only), REPO
(default d-seidler/Novaplot), APP_KEY, PORT (8090), DATA_DIR (/data),
PER_CLIENT_PER_HOUR (5), PER_DAY (100).
"""
import json
import os
import re
import sqlite3
import sys
import threading
import time
import urllib.error
import urllib.request
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

REPO = os.environ.get("REPO", "d-seidler/Novaplot")
TOKEN = os.environ.get("GITHUB_TOKEN", "").strip()
APP_KEY = os.environ.get("APP_KEY", "").strip()
PORT = int(os.environ.get("PORT", "8090"))
DATA_DIR = os.environ.get("DATA_DIR", "/data")
PER_CLIENT_PER_HOUR = int(os.environ.get("PER_CLIENT_PER_HOUR", "5"))
PER_DAY = int(os.environ.get("PER_DAY", "100"))
MAX_REQUEST = 96 * 1024
MAX_TITLE = 200
MAX_BODY = 60000
LABELS = {"bug": "bug", "feature": "enhancement", "question": "question"}
ID_RE = re.compile(r"^[A-Za-z0-9_-]{8,64}$")

_lock = threading.Lock()
_hits = {}  # client -> [timestamps]
_day = []  # timestamps of created issues


def log(msg):
    print(time.strftime("%Y-%m-%dT%H:%M:%S"), msg, flush=True)


def db():
    con = sqlite3.connect(os.path.join(DATA_DIR, "relay.db"))
    con.execute("create table if not exists reports (id text primary key, url text, "
                "number integer, created real)")
    return con


def defuse(text):
    """No notifications from report text: `@name` → `@​name`."""
    return re.sub(r"@(?=[A-Za-z0-9])", "@​", text)


def limited(client):
    """Error text if `client` or the whole relay is over its limit, else None (and counts)."""
    now = time.time()
    with _lock:
        hits = [t for t in _hits.get(client, []) if now - t < 3600]
        _hits[client] = hits
        _day[:] = [t for t in _day if now - t < 86400]
        if len(hits) >= PER_CLIENT_PER_HOUR:
            return "Too many reports from this address; try again in an hour."
        if len(_day) >= PER_DAY:
            return "The report service has reached its daily limit; try again tomorrow."
        hits.append(now)
        _day.append(now)
    return None


def create_issue(title, body, label):
    req = urllib.request.Request(
        f"https://api.github.com/repos/{REPO}/issues",
        data=json.dumps({"title": title, "body": body, "labels": [label]}).encode(),
        method="POST",
        headers={"Authorization": f"Bearer {TOKEN}", "Accept": "application/vnd.github+json",
                 "X-GitHub-Api-Version": "2022-11-28", "User-Agent": "novaplot-report-relay"})
    with urllib.request.urlopen(req, timeout=20) as r:
        out = json.load(r)
    return out["html_url"], out["number"]


class Handler(BaseHTTPRequestHandler):
    server_version = "novaplot-relay/1"

    def log_message(self, *args):  # no request lines with addresses in the log
        pass

    def reply(self, code, obj, extra=None):
        data = json.dumps(obj).encode()
        self.send_response(code)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        for k, v in (extra or {}).items():
            self.send_header(k, v)
        self.end_headers()
        self.wfile.write(data)

    def client(self):
        fwd = self.headers.get("X-Forwarded-For", "")
        return fwd.split(",")[0].strip() or self.client_address[0]

    def do_GET(self):
        if self.path == "/v1/health":
            return self.reply(200, {"ok": True, "configured": bool(TOKEN and APP_KEY)})
        self.reply(404, {"error": "Not found."})

    def do_POST(self):
        if self.path != "/v1/reports":
            return self.reply(404, {"error": "Not found."})
        if not APP_KEY or APP_KEY not in (self.headers.get("X-Novaplot-Key"), self.headers.get("X-UniPlot-Key")):
            return self.reply(401, {"error": "This client may not send reports."})
        try:
            size = int(self.headers.get("Content-Length", "0"))
        except ValueError:
            size = -1
        if size <= 0 or size > MAX_REQUEST:
            return self.reply(413, {"error": "The report is too large."})
        try:
            rep = json.loads(self.rfile.read(size))
            rid, kind = str(rep["id"]), str(rep.get("kind", "bug"))
            title, body = str(rep["title"]).strip(), str(rep.get("body", ""))
            version, osname = str(rep.get("version", "?"))[:40], str(rep.get("os", "?"))[:80]
        except (ValueError, KeyError, TypeError):
            return self.reply(400, {"error": "The report could not be read."})
        if not ID_RE.match(rid) or kind not in LABELS or not title:
            return self.reply(400, {"error": "The report is incomplete."})
        if len(title) > MAX_TITLE or len(body) > MAX_BODY:
            return self.reply(413, {"error": "The report is too large."})
        con = db()
        try:
            row = con.execute("select url, number from reports where id = ?", (rid,)).fetchone()
            if row:
                return self.reply(200, {"url": row[0], "number": row[1], "duplicate": True})
            if not TOKEN:
                return self.reply(503, {"error": "The report service is not set up yet."})
            err = limited(self.client())
            if err:
                return self.reply(429, {"error": err}, {"Retry-After": "3600"})
            text = (defuse(body) + f"\n\n---\nSent from Novaplot {version} on {osname} "
                    f"(report {rid}).")
            try:
                url, number = create_issue(defuse(title), text, LABELS[kind])
            except (urllib.error.URLError, OSError, ValueError, KeyError) as e:
                code = getattr(e, "code", None)
                log(f"github error {code or type(e).__name__} for report {rid}")
                return self.reply(503, {"error": "GitHub could not be reached; the report "
                                                 "stays queued and is sent later."})
            con.execute("insert into reports values (?, ?, ?, ?)", (rid, url, number, time.time()))
            con.commit()
            log(f"report {rid} → #{number}")
            return self.reply(200, {"url": url, "number": number, "duplicate": False})
        finally:
            con.close()


def main():
    os.makedirs(DATA_DIR, exist_ok=True)
    db().close()
    log(f"listening on :{PORT} for {REPO} (token {'set' if TOKEN else 'missing'}, "
        f"app key {'set' if APP_KEY else 'missing'})")
    ThreadingHTTPServer(("0.0.0.0", PORT), Handler).serve_forever()


if __name__ == "__main__":
    try:
        main()
    except KeyboardInterrupt:
        sys.exit(0)
