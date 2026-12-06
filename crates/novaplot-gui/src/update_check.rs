//! The update check (Help › Check for updates, and once a day at start): reads a small public
//! manifest `latest.json` that every release publishes next to its downloads,
//!
//! ```json
//! { "version": "0.0.3", "url": "https://…/releases/tag/v0.0.3", "notes": "…" }
//! ```
//!
//! and compares its version with this build's. The manifest is fetched with the system's
//! `curl` (macOS, Windows 10+ and Linux ship it), so Novaplot needs no TLS library. Nothing is
//! sent except the request. Releases may include archives with their sizes and SHA-256 digests.

#[doc(hidden)]
pub mod install;
use std::collections::BTreeMap;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

/// The version of this build.
pub const CURRENT: &str = env!("CARGO_PKG_VERSION");

/// Where the manifest of the newest release is published: the `latest.json` asset of the
/// newest release of the public repository. `NOVAPLOT_UPDATE_URL` replaces it (any URL `curl` reads, also `file://`).
pub const MANIFEST_URL: &str =
    "https://github.com/d-seidler/Novaplot/releases/latest/download/latest.json";

/// The page with all releases, opened when a manifest gives no link of its own.
pub const RELEASES_URL: &str = "https://github.com/d-seidler/Novaplot/releases/latest";

/// The automatic check runs at most once in this many seconds (a day).
pub const CHECK_EVERY_SECS: u64 = 24 * 60 * 60;

/// Key of the remembered state in the preferences (`last_options`).
pub const STATE_KEY: &str = "update_check";

/// One platform's downloadable release archive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asset {
    /// Archive download URL.
    pub url: String,
    /// SHA-256 digest in hexadecimal.
    pub sha256: String,
    /// Published archive size in bytes.
    pub size: u64,
}

/// The newest release, as the manifest describes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    /// Its version (`0.0.3`; a leading `v` is dropped).
    pub version: String,
    /// The page to get it from ([`RELEASES_URL`] if the manifest has none).
    pub url: String,
    /// A short description of what is new (may be empty).
    pub notes: String,
    /// Archives keyed by operating system. Older manifests have an empty map.
    pub assets: BTreeMap<String, Asset>,
}

impl Release {
    /// True if this release is newer than the running build.
    pub fn is_newer(&self) -> bool {
        is_newer(&self.version, CURRENT)
    }

    /// The release as JSON (as it is remembered in the preferences).
    pub fn to_json(&self) -> serde_json::Value {
        let assets: serde_json::Map<_, _> = self
            .assets
            .iter()
            .map(|(os, a)| {
                (
                    os.clone(),
                    serde_json::json!({"url": a.url, "sha256": a.sha256, "size": a.size}),
                )
            })
            .collect();
        serde_json::json!({ "version": self.version, "url": self.url, "notes": self.notes, "assets": assets })
    }
}

/// The manifest URL in use: `NOVAPLOT_UPDATE_URL` or [`MANIFEST_URL`].
pub fn manifest_url() -> String {
    std::env::var("NOVAPLOT_UPDATE_URL").unwrap_or_else(|_| MANIFEST_URL.to_owned())
}

/// Reads a manifest (see the module documentation).
pub fn parse_manifest(text: &str) -> Result<Release, String> {
    let v: serde_json::Value = serde_json::from_str(text)
        .map_err(|e| format!("The update information could not be read: {e}."))?;
    release_from_json(&v).ok_or_else(|| "The update information has no version.".to_owned())
}

/// A release from its JSON form (manifest or remembered state); `None` without a version.
pub fn release_from_json(v: &serde_json::Value) -> Option<Release> {
    let text = |k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or("").trim();
    let version = text("version").trim_start_matches('v').to_owned();
    version_parts(&version)?;
    // The version also names the download directory.
    if !version
        .bytes()
        .all(|c| c.is_ascii_alphanumeric() || b".-+".contains(&c))
    {
        return None;
    }
    let url = match text("url") {
        u if u.starts_with("https://") || u.starts_with("http://") => u.to_owned(),
        _ => RELEASES_URL.to_owned(),
    };
    Some(Release {
        version,
        url,
        notes: text("notes").to_owned(),
        assets: v
            .get("assets")
            .and_then(|a| a.as_object())
            .into_iter()
            .flatten()
            .filter_map(|(os, a)| {
                let url = a.get("url")?.as_str()?;
                let sha256 = a.get("sha256")?.as_str()?;
                let size = a.get("size")?.as_u64()?;
                (size > 0 && sha256.len() == 64 && sha256.bytes().all(|c| c.is_ascii_hexdigit()))
                    .then(|| {
                        (
                            os.clone(),
                            Asset {
                                url: url.into(),
                                sha256: sha256.into(),
                                size,
                            },
                        )
                    })
            })
            .collect(),
    })
}

/// The numbers of a version (`1.2.3` → `[1, 2, 3]`, missing ones are 0) and whether it is a
/// pre-release (`1.2.3-beta`); `None` if it is not a version.
fn version_parts(v: &str) -> Option<([u64; 3], bool)> {
    let v = v.trim().trim_start_matches('v');
    let (main, pre) = match v.split_once('-') {
        Some((m, _)) => (m, true),
        None => (v, false),
    };
    let mut out = [0u64; 3];
    for (n, part) in main.split('.').enumerate() {
        *out.get_mut(n)? = part.parse().ok()?;
    }
    Some((out, pre))
}

/// True if version `latest` is newer than `current` (numerically; a pre-release comes before
/// its release). Versions that cannot be read are never newer.
pub fn is_newer(latest: &str, current: &str) -> bool {
    match (version_parts(latest), version_parts(current)) {
        (Some((l, lp)), Some((c, cp))) => l > c || (l == c && cp && !lp),
        _ => false,
    }
}

/// Seconds since 1970 (0 if the clock is before that).
pub fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// True if the automatic check is due: never checked, a day has passed, or the clock went back.
pub fn due(last_check: Option<u64>, now: u64) -> bool {
    match last_check {
        None => true,
        Some(t) => now < t || now - t >= CHECK_EVERY_SECS,
    }
}

/// Fetches and reads the manifest at `url` (blocking: call it on a background thread).
pub fn fetch(url: &str) -> Result<Release, String> {
    let out = Command::new("curl")
        .args([
            "--disable",
            "--silent",
            "--show-error",
            "--fail",
            "--location",
            "--proto-redir",
            "=https,http",
        ])
        .args(["--max-time", "15", "--", url])
        .output()
        .map_err(|e| format!("Could not check for updates: curl could not be started ({e})."))?;
    if !out.status.success() {
        let why = String::from_utf8_lossy(&out.stderr);
        let why = why.trim().trim_start_matches("curl: ");
        return Err(format!("Could not check for updates: {why}"));
    }
    parse_manifest(&String::from_utf8_lossy(&out.stdout))
}

/// A `file://` URL of a local file (for tests: a manifest on disk, also on Windows).
#[cfg(test)]
pub(crate) fn file_url(path: &std::path::Path) -> String {
    let p = path.display().to_string().replace('\\', "/");
    if p.starts_with('/') {
        format!("file://{p}")
    } else {
        format!("file:///{p}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_by_their_numbers() {
        assert!(is_newer("0.0.3", "0.0.2"));
        assert!(is_newer("0.1.0", "0.0.9"));
        assert!(is_newer("0.0.10", "0.0.9"), "numbers, not text");
        assert!(is_newer("v1.0", "0.9.9"), "a leading v and missing parts");
        assert!(!is_newer("0.0.2", "0.0.2"));
        assert!(!is_newer("0.0.1", "0.0.2"));
        assert!(
            is_newer("0.1.0", "0.1.0-beta"),
            "a release after its pre-release"
        );
        assert!(!is_newer("0.1.0-beta", "0.1.0"));
        assert!(!is_newer("soon", "0.0.2"), "no version is never newer");
        assert!(!is_newer("1.2.3.4", "0.0.2"));
    }

    #[test]
    fn a_manifest_gives_version_link_and_notes() {
        let r =
            parse_manifest(r#"{"version":"v0.0.3","url":"https://x/r","notes":"Canvas"}"#).unwrap();
        assert_eq!(
            r,
            Release {
                version: "0.0.3".into(),
                url: "https://x/r".into(),
                notes: "Canvas".into(),
                assets: BTreeMap::new(),
            }
        );
        let plain = parse_manifest(r#"{"version":"0.0.3"}"#).unwrap();
        assert_eq!(plain.url, RELEASES_URL, "without a link: the releases page");
        assert!(
            parse_manifest(r#"{"name":"x"}"#)
                .unwrap_err()
                .contains("no version")
        );
        assert!(
            parse_manifest("<html>")
                .unwrap_err()
                .contains("could not be read")
        );
        assert_eq!(release_from_json(&plain.to_json()), Some(plain));
    }

    #[test]
    fn the_automatic_check_runs_once_a_day() {
        assert!(due(None, 1000));
        assert!(!due(Some(1000), 1000 + CHECK_EVERY_SECS - 1));
        assert!(due(Some(1000), 1000 + CHECK_EVERY_SECS));
        assert!(due(Some(5000), 1000), "the clock went back");
    }

    #[test]
    fn archives_are_selected_by_platform_and_survive_the_preferences_cache() {
        let digest = "f".repeat(64);
        let asset = |name| serde_json::json!({"url":name, "sha256":digest, "size":123});
        let value = serde_json::json!({"version":"9.1", "assets":{
            "macos":asset("mac.zip"), "windows":asset("win.zip"), "linux":asset("linux.tar.gz")
        }});
        let r = parse_manifest(&value.to_string()).unwrap();
        for (os, name) in [
            ("macos", "mac.zip"),
            ("windows", "win.zip"),
            ("linux", "linux.tar.gz"),
        ] {
            assert_eq!(r.assets[os].url, name);
        }
        assert_eq!(release_from_json(&r.to_json()), Some(r));
        assert!(parse_manifest(r#"{"version":"9.0-beta/../../elsewhere"}"#).is_err());
    }

    #[test]
    fn fetch_reads_a_manifest_and_reports_a_missing_one() {
        let dir = std::env::temp_dir().join(format!("novaplot-update-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("latest.json");
        std::fs::write(&file, r#"{"version":"9.0.0"}"#).unwrap();
        let url = file_url(&file);
        assert_eq!(fetch(&url).unwrap().version, "9.0.0");
        let missing = file_url(&dir.join("none.json"));
        assert!(
            fetch(&missing)
                .unwrap_err()
                .starts_with("Could not check for updates")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
