#![cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]

use novaplot_gui::update_check::{CURRENT, fetch, install};
use novaplot_session::jobs::Progress;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::env::consts::OS;
use std::fmt::Write;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

const RELEASE: &str = "99.0.0";
const PLIST: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0">
<dict>
    <key>CFBundleExecutable</key><string>novaplot</string>
    <key>CFBundleIdentifier</key><string>test.novaplot.updater</string>
    <key>CFBundlePackageType</key><string>APPL</string>
</dict>
</plist>
"#;

struct TestDir(PathBuf);

impl TestDir {
    fn new() -> Self {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path =
            std::env::temp_dir().join(format!("novaplot updater {}-{nonce}", std::process::id()));
        fs::create_dir(&path)
            .unwrap_or_else(|e| panic!("Could not create {}: {e}", path.display()));
        Self(path)
    }
}

impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn binary(target: &Path) -> PathBuf {
    if cfg!(target_os = "macos") {
        target.join("Contents/MacOS/novaplot")
    } else {
        target.to_owned()
    }
}

fn stand_in(target: &Path, version: &str) -> Vec<u8> {
    let exe = binary(target);
    fs::create_dir_all(exe.parent().unwrap()).unwrap();
    #[cfg(unix)]
    let bytes = format!("#!/bin/sh\n# Version {version}\nexit 0\n").into_bytes();
    #[cfg(windows)]
    let bytes = {
        let system = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32");
        let mut bytes = fs::read(system.join("where.exe")).unwrap();
        // A PE overlay distinguishes the versions while keeping the stand-in executable.
        bytes.extend_from_slice(version.as_bytes());
        bytes
    };
    fs::write(&exe, &bytes).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&exe, fs::Permissions::from_mode(0o755)).unwrap();
    }
    if cfg!(target_os = "macos") {
        let contents = target.join("Contents");
        fs::write(contents.join("Info.plist"), PLIST).unwrap();
        fs::create_dir(contents.join("Resources")).unwrap();
        fs::write(contents.join("Resources/version.txt"), version).unwrap();
    }
    bytes
}

fn assert_install(target: &Path, version: &str, bytes: &[u8]) {
    let exe = binary(target);
    assert_eq!(fs::read(&exe).unwrap(), bytes);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(exe.metadata().unwrap().permissions().mode() & 0o777, 0o755);
    }
    if cfg!(target_os = "macos") {
        let contents = target.join("Contents");
        assert_eq!(
            fs::read_to_string(contents.join("Info.plist")).unwrap(),
            PLIST
        );
        assert_eq!(
            fs::read_to_string(contents.join("Resources/version.txt")).unwrap(),
            version
        );
    }
}

fn package(source: &Path, dir: &Path) -> PathBuf {
    let archive = dir.join(if cfg!(target_os = "linux") {
        "novaplot.tar.gz"
    } else {
        "novaplot.zip"
    });
    let output = match OS {
        "macos" => Command::new("ditto")
            .args(["-c", "-k", "--keepParent"])
            .arg(source)
            .arg(&archive)
            .output(),
        "windows" => Command::new("powershell.exe")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "$ErrorActionPreference = 'Stop'; Compress-Archive -LiteralPath $env:NOVAPLOT_E2E_SOURCE -DestinationPath $env:NOVAPLOT_E2E_ARCHIVE",
            ])
            .env("NOVAPLOT_E2E_SOURCE", source)
            .env("NOVAPLOT_E2E_ARCHIVE", &archive)
            .output(),
        "linux" => Command::new("tar")
            .arg("-czf")
            .arg(&archive)
            .arg("-C")
            .arg(source.parent().unwrap())
            .arg(source.file_name().unwrap())
            .output(),
        _ => unreachable!(),
    }
    .unwrap();
    assert!(
        output.status.success(),
        "Could not package the release: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    archive
}

fn file_url(path: &Path) -> String {
    let mut url = String::from(if cfg!(windows) { "file:///" } else { "file://" });
    for byte in path.to_str().unwrap().replace('\\', "/").bytes() {
        if byte.is_ascii_alphanumeric() || b"/:._-".contains(&byte) {
            url.push(char::from(byte));
        } else {
            write!(url, "%{byte:02X}").unwrap();
        }
    }
    url
}

#[test]
fn updater_helper_installs_a_verified_release_and_reports_the_restart() {
    let TestDir(root) = &TestDir::new();
    let name = match OS {
        "macos" => "Novaplot.app",
        "windows" => "novaplot.exe",
        "linux" => "novaplot",
        _ => unreachable!(),
    };
    let target = root.join("installed").join(name);
    let backup = root.join("installed").join(format!("{name}.previous"));
    let source = root.join("release").join(name);
    let old = stand_in(&target, CURRENT);
    let new = stand_in(&source, RELEASE);
    let archive = package(&source, root);
    let mut digest = String::new();
    for byte in Sha256::digest(fs::read(&archive).unwrap()) {
        write!(&mut digest, "{byte:02x}").unwrap();
    }

    let manifest = root.join("latest.json");
    let url = file_url(&manifest);
    let size = archive.metadata().unwrap().len();
    let stage_release = |sha256: &str| {
        fs::write(
            &manifest,
            json!({
                "version": RELEASE,
                "url": "https://example.invalid/release",
                "notes": "Local updater test",
                "assets": {(OS): {"url": file_url(&archive), "sha256": sha256, "size": size}},
            })
            .to_string(),
        )
        .unwrap();
        let release = fetch(&url).unwrap();
        assert!(release.is_newer());
        let stage = install::staging(root, &release.version).unwrap();
        let transfer = install::download(
            &stage,
            &release.assets[OS],
            url.starts_with("file://"),
            &Progress::new(),
        );
        (stage, transfer)
    };

    let (stage, transfer) = stage_release(&"0".repeat(64));
    assert!(transfer.unwrap_err().contains("SHA-256 checksum"));
    assert_eq!(fs::read_dir(stage).unwrap().count(), 0);
    assert_install(&target, CURRENT, &old);
    assert!(!backup.exists());

    let (stage, transfer) = stage_release(&digest);
    transfer.unwrap();
    let output = install::install_without_restart(&stage, &target).unwrap();
    assert!(
        output.status.success(),
        "Installer failed ({}): {}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    assert_install(&target, RELEASE, &new);
    assert_install(&backup, CURRENT, &old);
    let target = target.to_str().unwrap();
    let mut expected = match OS {
        "macos" => vec!["open", "-n", target, "--args"],
        "windows" => vec!["Start-Process", target],
        _ => vec![target],
    };
    expected.extend(["--updated-from", CURRENT]);
    let restart = String::from_utf8(output.stdout).unwrap();
    assert!(restart.lines().eq(expected), "Restart command: {restart:?}");
}
