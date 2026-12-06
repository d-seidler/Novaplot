//! Staging and installing the archive supplied by the release mirror.

use super::{Asset, CURRENT};
use novaplot_session::jobs::Progress;
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// The object to replace. Restrict destructive operations to the known distribution layouts.
pub(crate) fn install_target(exe: &Path, os: &str) -> Option<PathBuf> {
    if exe
        .ancestors()
        .any(|p| p.ends_with("target") || p.join("Cargo.toml").is_file())
    {
        return None;
    }
    match os {
        "macos" if exe.ends_with("Contents/MacOS/novaplot") => exe
            .ancestors()
            .nth(3)
            .filter(|p| p.extension().is_some_and(|ext| ext == "app"))
            .map(Path::to_owned),
        "linux" if exe.ends_with("novaplot") => Some(exe.into()),
        "windows" if exe.ends_with("novaplot.exe") => Some(exe.into()),
        _ => None,
    }
}

/// The adjacent backup of the current application.
pub(crate) fn previous(target: &Path) -> PathBuf {
    let mut name = target.as_os_str().to_owned();
    name.push(".previous");
    PathBuf::from(name)
}

/// Creates an exclusive working directory so separate windows never share a partial archive.
pub fn staging(root: &Path, version: &str) -> io::Result<PathBuf> {
    let parent = root.join("updates").join(version);
    fs::create_dir_all(&parent)?;
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let path = parent.join(format!("{}-{nonce}", std::process::id()));
    fs::create_dir(&path)?;
    Ok(path)
}

/// Verifies an archive without holding it in memory.
fn verify(path: &Path, asset: &Asset, progress: &Progress) -> Result<(), String> {
    let mut file = fs::File::open(path).map_err(|e| e.to_string())?;
    let mut hash = Sha256::new();
    let mut buf = [0; 65536];
    let mut size = 0;
    loop {
        progress.check()?;
        let n = file.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n]);
        size += n as u64;
    }
    use std::fmt::Write;
    let mut digest = String::with_capacity(64);
    for byte in hash.finalize() {
        write!(&mut digest, "{byte:02x}").expect("writing to a String");
    }
    if size != asset.size || !digest.eq_ignore_ascii_case(&asset.sha256) {
        return Err("Update verification failed: the archive size or SHA-256 checksum does not match the release.".into());
    }
    Ok(())
}

/// Downloads to a private staging directory. A failed or cancelled transfer leaves no archive.
pub fn download(dir: &Path, asset: &Asset, local: bool, progress: &Progress) -> Result<(), String> {
    let archive = dir.join(archive_name());
    let result = (|| {
        progress.check()?;
        let mut child = Command::new("curl")
            .args([
                "--disable",
                "--silent",
                "--show-error",
                "--fail",
                "--location",
                "--proto",
                if local { "=https,file" } else { "=https" },
                "--proto-redir",
                "=https",
                "--connect-timeout",
                "15",
                "--speed-limit",
                "1",
                "--speed-time",
                "60",
                "--output",
            ])
            .arg(&archive)
            .args(["--", &asset.url])
            .stdin(Stdio::null())
            .spawn()
            .map_err(|e| format!("Could not start the update download: {e}"))?;
        loop {
            if progress.is_cancelled() {
                let _ = child.kill();
                let _ = child.wait();
                return progress.check();
            }
            let count = archive.metadata().map_or(0, |m| m.len());
            progress.set(count as f32 / asset.size as f32);
            progress.set_text(format!("{count} / {} bytes", asset.size));
            if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
                if !status.success() {
                    return Err(format!("Update download failed ({status})."));
                }
                break;
            }
            std::thread::sleep(Duration::from_millis(80));
        }
        progress.set_text("Verifying SHA-256");
        verify(&archive, asset, progress)
    })();
    if result.is_err() {
        let _ = fs::remove_file(archive);
    }
    result
}

fn archive_name() -> &'static str {
    if cfg!(target_os = "linux") {
        "update.tar.gz"
    } else {
        "update.zip"
    }
}

fn script(os: &str) -> &'static str {
    match os {
        "windows" => include_str!("install.ps1"),
        "macos" | "linux" => include_str!("install.sh"),
        _ => unreachable!("unsupported release platform"),
    }
}

/// Writes the helper and passes paths as arguments, never as script source.
fn helper_command(dir: &Path, target: &Path, restore: bool, pid: u32) -> io::Result<Command> {
    let os = std::env::consts::OS;
    let helper = dir.join(if cfg!(windows) {
        "install.ps1"
    } else {
        "install.sh"
    });
    fs::write(&helper, script(os))?;
    let mut command = if cfg!(windows) {
        let mut cmd = Command::new("powershell.exe");
        cmd.args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
        ]);
        cmd
    } else {
        Command::new("sh")
    };
    command
        .arg(helper)
        .arg(pid.to_string())
        .arg(target)
        .arg(dir.join(archive_name()))
        .arg(CURRENT)
        .arg(os)
        .arg(if restore { "restore" } else { "install" });
    Ok(command)
}

/// Installs a verified archive into a test target and prints the restart command to stdout.
/// A zero parent ID tells the helper to run synchronously without waiting or restarting.
pub fn install_without_restart(dir: &Path, target: &Path) -> io::Result<Output> {
    helper_command(dir, target, false, 0)?.output()
}

/// Writes and detaches the post-exit helper.
pub(crate) fn launch(dir: &Path, target: &Path, restore: bool, dry_run: bool) -> io::Result<()> {
    let mut command = helper_command(dir, target, restore, std::process::id())?;
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x00000008 | 0x00000200); // DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    let log_path = dir.join("install.log");
    if dry_run {
        return fs::write(log_path, format!("Dry run: {command:?}\n"));
    }
    let log = fs::File::create(log_path)?;
    command
        .stdin(Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log)
        .spawn()?;
    Ok(())
}

/// Checks the actual ability to create an entry next to the installed application.
pub(crate) fn check_writable(target: &Path) -> io::Result<()> {
    let parent = target.parent().ok_or(io::ErrorKind::NotFound)?;
    let probe = parent.join(format!(".novaplot-write-check-{}", std::process::id()));
    fs::create_dir(&probe)?;
    fs::remove_dir(probe)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn installed_paths_exclude_cargo_outputs_and_source_trees() {
        let bundle = Path::new("/Applications/Novaplot.app");
        assert_eq!(
            install_target(&bundle.join("Contents/MacOS/novaplot"), "macos").as_deref(),
            Some(bundle)
        );
        let installed = Path::new("/opt/Novaplot/novaplot");
        assert_eq!(
            install_target(installed, "linux").as_deref(),
            Some(installed)
        );
        assert!(install_target(Path::new("/opt/target/release/novaplot"), "linux").is_none());
        let checkout =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("dist/Novaplot.app/Contents/MacOS/novaplot");
        assert!(install_target(&checkout, "macos").is_none());
    }

    #[test]
    fn archive_sha256_matches_the_published_digest() {
        let dir = staging(&std::env::temp_dir(), "hash-test").unwrap();
        let archive = dir.join("test");
        fs::write(&archive, b"abc").unwrap();
        let mut asset = Asset {
            url: String::new(),
            size: 3,
            sha256: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad".into(),
        };
        verify(&archive, &asset, &Progress::new()).unwrap();
        asset.sha256 = "0".repeat(64);
        assert!(
            verify(&archive, &asset, &Progress::new())
                .unwrap_err()
                .contains("SHA-256")
        );
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn platform_helpers_wait_unpack_back_up_and_restart() {
        for (os, wait, unpack, backup, start) in [
            (
                "macos",
                "kill -0",
                "ditto -x -k",
                "mv \"$target\" \"$backup\"",
                "set -- open -n",
            ),
            (
                "linux",
                "kill -0",
                "tar -xzf",
                "mv \"$target\" \"$backup\"",
                "set -- \"$target\" \"$@\"",
            ),
            (
                "windows",
                "Wait-Process",
                "[IO.Compression.ZipFile]::ExtractToDirectory(",
                "Move($Target, $backup)",
                "Start-Process",
            ),
        ] {
            for step in [wait, unpack, backup, start, "--updated-from", ".previous"] {
                assert!(script(os).contains(step), "{os}: {step}");
            }
        }
    }
}
