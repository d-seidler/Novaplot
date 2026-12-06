//! The version label at the top right and the update check (Help › Check for updates). The
//! checks here read a manifest file (`file://`), never the network.

use super::*;
use crate::update_check::{self, Release};

fn release(version: &str) -> Release {
    Release {
        version: version.into(),
        url: "https://example.invalid/release".into(),
        notes: String::new(),
        assets: Default::default(),
    }
}

/// Waits (up to 10 s) until the running check has delivered its result.
fn finish_check(app: &mut NovaplotApp) {
    for _ in 0..200 {
        run_frame(app, vec![]);
        if app.updates.pending.is_none() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    panic!("the update check did not finish");
}

fn manifest(version: &str) -> (std::path::PathBuf, String) {
    let dir = std::env::temp_dir().join(format!(
        "novaplot-update-gui-{}-{version}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("latest.json");
    std::fs::write(&file, format!(r#"{{"version":"{version}"}}"#)).unwrap();
    let url = update_check::file_url(&file);
    (dir, url)
}

/// Each window has its own file:// mirror, installed path and dry-run setting so parallel
/// tests need no process-wide environment changes.
fn installed_app(version: &str, digest: &str) -> (NovaplotApp, std::path::PathBuf) {
    let (dir, url) = manifest(version);
    let asset = dir.join("fake.zip");
    std::fs::write(&asset, b"abc").unwrap();
    let release = serde_json::json!({
        "version": version, "notes": "## Release notes\n\n**Local mirror change**",
        "assets": {(std::env::consts::OS):{"url":update_check::file_url(&asset), "size":3, "sha256":digest}}
    });
    std::fs::write(dir.join("latest.json"), release.to_string()).unwrap();
    let mut app = test_app();
    app.updates.url = url;
    app.start_update_checks();
    app.updates.target = Some(dir.join("novaplot"));
    app.updates.root = Some(dir.clone());
    app.updates.dry_run = true;
    (app, dir)
}

fn press(app: &mut NovaplotApp, text: &str) {
    let pos = text_rect(app, text).center();
    click_at(app, pos, 1);
}

fn finish_download(app: &mut NovaplotApp) {
    for _ in 0..200 {
        run_frame(app, vec![]);
        if app.session.jobs.running().is_empty() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    panic!("update download did not finish");
}

const ABC_DIGEST: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

#[test]
fn restarted_build_acknowledges_startup_and_an_unconfirmed_launch_offers_restore() {
    let (mut app, dir) = installed_app("99.7.0", ABC_DIGEST);
    let backup = dir.join("novaplot.previous");
    std::fs::write(&backup, b"old").unwrap();
    app = app.with_updated_from(Some("0.0.0".into()));
    run_frame(&mut app, vec![]);
    assert!(!backup.exists());
    assert!(
        app.notices
            .iter()
            .any(|n| n.text == format!("Updated to {}", update_check::CURRENT))
    );

    std::fs::write(&backup, b"old").unwrap();
    app.start_update_checks();
    app.updates.dry_run = true;
    run_frame(&mut app, vec![]);
    press(&mut app, "Restore and restart");
    assert!(backup.exists(), "dry run keeps the backup");
    let stage = staged_files(&dir, update_check::CURRENT);
    assert!(
        std::fs::read_to_string(stage.join("install.log"))
            .unwrap()
            .contains("restore")
    );
    finish_check(&mut app);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn release_popup_renders_notes_later_and_skip_follow_the_user_choice() {
    let (mut app, dir) = installed_app("99.3.0", ABC_DIGEST);
    finish_check(&mut app);
    text_rect(&mut app, "Novaplot 99.3.0 is available");
    text_rect(&mut app, "Local mirror change");
    press(&mut app, "Later");
    assert!(!app.updates.popup);
    command(&mut app, Cmd::CheckUpdates).unwrap();
    finish_check(&mut app);
    press(&mut app, "Skip this version");
    assert!(!app.updates.popup);
    assert_eq!(
        app.session.prefs.last_options("skipped_update").unwrap(),
        "99.3.0"
    );
    app.check_for_updates(false);
    finish_check(&mut app);
    assert!(!app.updates.popup);
    command(&mut app, Cmd::CheckUpdates).unwrap();
    finish_check(&mut app);
    text_rect(&mut app, "Novaplot 99.3.0 is available");
    std::fs::remove_dir_all(dir).unwrap();
}

fn staged_files(dir: &std::path::Path, version: &str) -> std::path::PathBuf {
    std::fs::read_dir(dir.join("updates").join(version))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path()
}

#[test]
fn dry_run_downloads_and_writes_the_restart_helper() {
    let (mut app, dir) = installed_app("99.4.0", ABC_DIGEST);
    finish_check(&mut app);
    press(&mut app, "Update and restart");
    finish_download(&mut app);
    let stage = staged_files(&dir, "99.4.0");
    assert!(
        stage
            .join(if cfg!(windows) {
                "install.ps1"
            } else {
                "install.sh"
            })
            .is_file()
    );
    assert!(
        std::fs::read_to_string(stage.join("install.log"))
            .unwrap()
            .contains("Dry run")
    );
    assert!(!app.allow_close);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn wrong_checksum_reports_the_error_and_discards_the_archive() {
    let (mut app, dir) = installed_app("99.5.0", &"0".repeat(64));
    finish_check(&mut app);
    press(&mut app, "Update and restart");
    finish_download(&mut app);
    assert!(find_text(&mut app, |t| t.contains("SHA-256 checksum")).is_some());
    assert!(app.updates.popup);
    assert_eq!(
        std::fs::read_dir(dir.join("updates/99.5.0"))
            .unwrap()
            .count(),
        0
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn automatic_download_can_wait_for_a_confirmed_quit() {
    let (mut app, dir) = installed_app("99.6.0", ABC_DIGEST);
    app.session
        .prefs
        .edit(|p| p.updates = novaplot_session::prefs::Updates::Automatic);
    finish_check(&mut app);
    finish_download(&mut app);
    text_rect(&mut app, "Restart now");
    press(&mut app, "Later");
    assert!(app.updates.deferred);
    let stage = staged_files(&dir, "99.6.0");
    assert!(!stage.join("install.log").exists());
    command(&mut app, Cmd::NewWorkbook).unwrap();
    command(&mut app, Cmd::Quit).unwrap();
    press(&mut app, "Cancel");
    assert!(app.updates.deferred);
    assert!(!stage.join("install.log").exists());
    command(&mut app, Cmd::Quit).unwrap();
    press(&mut app, "Don't save");
    assert!(stage.join("install.log").exists());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_newer_version_turns_the_label_into_a_link() {
    let mut app = test_app();
    app.take_update_result(Ok(release("99.0.0")), false);
    run_frame(&mut app, vec![]);
    assert!(find_text(&mut app, |t| t.ends_with("99.0.0 available")).is_some());
    assert!(
        app.notices
            .last()
            .unwrap()
            .text
            .contains("99.0.0 is available"),
        "and says so"
    );
    let state = app
        .session
        .prefs
        .last_options(update_check::STATE_KEY)
        .unwrap();
    assert_eq!(
        state["latest"]["version"], "99.0.0",
        "remembered for the next start"
    );
}

#[test]
fn check_for_updates_reads_the_manifest_and_reports_up_to_date() {
    let mut app = test_app();
    let (dir, url) = manifest(update_check::CURRENT);
    app.updates.url = url;
    let n = app.notices.len();
    command(&mut app, Cmd::CheckUpdates).unwrap();
    finish_check(&mut app);
    assert!(
        app.notices[n..]
            .iter()
            .any(|x| x.text.contains("is up to date"))
    );
    assert!(app.newer_release().is_none());

    let (dir2, url) = manifest("99.1.0");
    app.updates.url = url;
    command(&mut app, Cmd::CheckUpdates).unwrap();
    finish_check(&mut app);
    assert_eq!(
        app.newer_release().map(|r| r.version.as_str()),
        Some("99.1.0")
    );
    let _ = std::fs::remove_dir_all(dir);
    let _ = std::fs::remove_dir_all(dir2);
}

#[test]
fn a_failed_check_is_reported_only_when_asked_for() {
    let mut app = test_app();
    let n = app.notices.len();
    app.take_update_result(Err("Could not check for updates: offline".into()), false);
    assert_eq!(app.notices.len(), n, "the automatic check stays quiet");
    app.updates.url = "file:///nonexistent/novaplot/latest.json".into();
    command(&mut app, Cmd::CheckUpdates).unwrap();
    finish_check(&mut app);
    let last = app.notices.last().unwrap();
    assert_eq!(last.level, Level::Error);
    assert!(last.text.starts_with("Could not check for updates"));
}

#[test]
fn the_start_check_runs_once_a_day_and_follows_the_preference() {
    let mut app = test_app();
    // Checked a moment ago; the remembered release is shown without a new check.
    app.session.prefs.set_last_options(
        update_check::STATE_KEY,
        serde_json::json!({ "checked": update_check::now_secs(), "latest": release("99.2.0").to_json() }),
    );
    app.start_update_checks();
    assert!(app.updates.pending.is_none(), "not due yet");
    assert_eq!(
        app.newer_release().map(|r| r.version.as_str()),
        Some("99.2.0")
    );
    // Due, but turned off.
    app.session
        .prefs
        .set_last_options(update_check::STATE_KEY, serde_json::json!({}));
    app.session.prefs.edit(|p| p.check_updates = false);
    app.start_update_checks();
    assert!(app.updates.pending.is_none(), "the preference is off");
    // Due and on: it starts (here on a file).
    let (dir, url) = manifest("0.0.0");
    app.updates.url = url;
    app.session.prefs.edit(|p| p.check_updates = true);
    app.start_update_checks();
    assert!(app.updates.pending.is_some());
    finish_check(&mut app);
    let _ = std::fs::remove_dir_all(dir);
}
