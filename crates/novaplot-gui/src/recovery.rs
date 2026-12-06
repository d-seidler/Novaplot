//! Autosave with crash recovery, and the list of recently used project files.
//!
//! While a project has unsaved changes, a copy is written at most once a minute to
//! `~/.novaplot/autosave/autosave-<pid>.novaplot` (plus a small JSON file naming the original
//! project file). The copy is removed when the project is saved, replaced or Novaplot quits
//! normally, so a copy that is still there at the next start belongs to a session that ended
//! unexpectedly, and is offered for recovery.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use novaplot_session::Session;
use serde_json::{Value as Json, json};

/// How often unsaved changes are written to the autosave file: the preference
/// `autosave_minutes`; `None` when autosave is off (0).
fn interval(session: &Session) -> Option<Duration> {
    let minutes = session.prefs.get().autosave_minutes;
    (minutes > 0).then(|| Duration::from_secs(minutes.unsigned_abs() * 60))
}

/// Novaplot's per-user data directory (`~/.novaplot`).
pub fn data_dir() -> PathBuf {
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map_or_else(std::env::temp_dir, PathBuf::from);
    home.join(".novaplot")
}

/// Copies the previous data folder at startup, before settings or recovery files are opened.
pub fn migrate_data_dir() -> std::io::Result<()> {
    if std::env::var_os("NOVAPLOT_SCREENSHOT").is_none() {
        migrate_to(&data_dir())?;
    }
    Ok(())
}

fn migrate_to(destination: &Path) -> std::io::Result<()> {
    let source = destination.with_file_name(".uniplot");
    if destination.try_exists()? || !source.try_exists()? {
        return Ok(());
    }
    // Publish only a complete copy. Failed copies are discarded and retried at next start.
    let staging = tempfile::Builder::new()
        .prefix(".novaplot-migration-")
        .tempdir_in(destination.parent().expect("data directory has a parent"))?;
    copy_contents(&source, staging.path())?;
    match std::fs::rename(staging.path(), destination) {
        Err(_) if destination.is_dir() => Ok(()), // another process published its copy first
        result => result,
    }
}

fn copy_contents(source: &Path, destination: &Path) -> std::io::Result<()> {
    for entry in source.read_dir()? {
        let entry = entry?;
        let target = destination.join(entry.file_name());
        let kind = entry.file_type()?;
        if kind.is_symlink() {
            let link = std::fs::read_link(entry.path())?;
            #[cfg(unix)]
            std::os::unix::fs::symlink(link, target)?;
            #[cfg(windows)]
            {
                use std::os::windows::fs::{FileTypeExt, symlink_dir, symlink_file};
                if kind.is_symlink_dir() {
                    symlink_dir(link, target)?;
                } else {
                    symlink_file(link, target)?;
                }
            }
        } else if kind.is_dir() {
            std::fs::create_dir(&target)?;
            copy_contents(&entry.path(), &target)?;
        } else if kind.is_file() {
            std::fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

fn autosave_dir() -> PathBuf {
    data_dir().join("autosave")
}

/// A copy left behind by a session that did not end normally.
#[derive(Debug, Clone)]
pub struct Recoverable {
    /// The autosave copy.
    pub path: PathBuf,
    /// The project file the work belonged to, if it had been saved before.
    pub original: Option<PathBuf>,
    /// When the copy was written.
    pub when: SystemTime,
}

/// Writes autosave copies for this process.
#[derive(Debug)]
pub struct Autosave {
    file: PathBuf,
    last: Option<Instant>,
    saved_version: Option<CopyVersion>,
    /// Locked `<copy>.lock` while this process has a copy: a copy whose lock is held belongs
    /// to a Novaplot that is still running and is not offered for recovery. The operating
    /// system releases the lock when the process ends, also after a crash.
    lock: Option<std::fs::File>,
    /// The copy being written in the background, with the revision it holds. At most one
    /// write runs at a time.
    writing: Option<(CopyVersion, std::thread::JoinHandle<Result<(), String>>)>,
    /// Disabled in screenshot mode and tests.
    pub enabled: bool,
}

/// State IDs distinguish replacement projects. The revision also tracks live frame defaults.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct CopyVersion {
    state: u64,
    revision: u64,
}

impl Default for Autosave {
    fn default() -> Self {
        Self {
            file: autosave_dir().join(format!("autosave-{}.novaplot", std::process::id())),
            last: None,
            saved_version: None,
            lock: None,
            writing: None,
            enabled: true,
        }
    }
}

/// Whether the autosave copy `path` belongs to a running Novaplot (its lock file is locked).
fn in_use(path: &Path) -> bool {
    std::fs::File::open(path.with_extension("lock"))
        .is_ok_and(|f| matches!(f.try_lock(), Err(std::fs::TryLockError::WouldBlock)))
}

impl Autosave {
    /// An autosave writing to `file` instead of the per-user directory (for tests).
    pub fn at(file: PathBuf) -> Self {
        Self {
            file,
            ..Self::default()
        }
    }

    /// Call once per frame: starts writing a copy if there are unsaved changes and the interval
    /// has passed, removes the copy when there is nothing unsaved. Returns an error message to
    /// log. The UI thread only clones the project (cheap: data chunks are shared); serialising
    /// and writing run in a background thread.
    pub fn tick(&mut self, session: &Session) -> Option<String> {
        if !self.enabled {
            return None;
        }
        // Switched off in the preferences: no copy, and none left behind from before.
        let Some(interval) = interval(session).filter(|_| session.is_modified()) else {
            if self.saved_version.is_some() || self.writing.is_some() {
                self.remove();
            }
            return None;
        };
        if self.writing.as_ref().is_some_and(|(_, h)| h.is_finished())
            && let Some(e) = self.wait()
        {
            return Some(e);
        }
        let due = self.last.is_none_or(|t| t.elapsed() >= interval);
        let version = CopyVersion {
            state: session.history.state_id(),
            revision: session.revision(),
        };
        if !due || self.writing.is_some() || self.saved_version == Some(version) {
            return None;
        }
        self.last = Some(Instant::now());
        let dir = self
            .file
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(autosave_dir);
        if let Err(e) = std::fs::create_dir_all(dir)
            .map_err(|e| e.to_string())
            .and_then(|()| {
                if self.lock.is_none() {
                    let f = std::fs::File::create(self.file.with_extension("lock"))
                        .map_err(|e| e.to_string())?;
                    // Without locking support the copy is still written.
                    let _ = f.try_lock();
                    self.lock = Some(f);
                }
                Ok(())
            })
        {
            return Some(format!("Autosave failed: {e}"));
        }
        let project = session.project.clone();
        let file = self.file.clone();
        let meta = json!({ "original": session.file.as_ref().map(|p| p.display().to_string()) });
        let handle = std::thread::spawn(move || {
            novaplot_session::file::save(&project, &file).map_err(|e| e.to_string())?;
            let _ = std::fs::write(file.with_extension("json"), meta.to_string());
            Ok(())
        });
        self.writing = Some((version, handle));
        None
    }

    /// Waits for the copy being written in the background, if any. Returns an error message
    /// to log if writing it failed.
    pub fn wait(&mut self) -> Option<String> {
        let (version, handle) = self.writing.take()?;
        match handle.join() {
            Ok(Ok(())) => {
                self.saved_version = Some(version);
                None
            }
            Ok(Err(e)) => Some(format!("Autosave failed: {e}")),
            Err(_) => Some("Autosave failed: the writer thread panicked".into()),
        }
    }

    /// Removes this process's copy (normal exit, or nothing unsaved). A copy still being
    /// written is finished first, so it cannot reappear afterwards and be offered for
    /// recovery.
    pub fn remove(&mut self) {
        let _ = self.wait();
        let _ = std::fs::remove_file(&self.file);
        let _ = std::fs::remove_file(self.file.with_extension("json"));
        if self.lock.take().is_some() {
            let _ = std::fs::remove_file(self.file.with_extension("lock"));
        }
        self.saved_version = None;
    }
}

/// Copies left by earlier sessions, newest first.
pub fn find_recoverable() -> Vec<Recoverable> {
    let own = format!("autosave-{}.novaplot", std::process::id());
    find_recoverable_in(&autosave_dir(), &own)
}

/// Copies in `dir` other than `own` whose Novaplot is no longer running, newest first.
fn find_recoverable_in(dir: &Path, own: &str) -> Vec<Recoverable> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<Recoverable> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            novaplot_session::file::is_project_path(p)
                && p.file_name().is_some_and(|n| n != own)
                && !in_use(p)
        })
        .map(|path| {
            let original = std::fs::read_to_string(path.with_extension("json"))
                .ok()
                .and_then(|s| serde_json::from_str::<Json>(&s).ok())
                .and_then(|j| j.get("original").and_then(Json::as_str).map(PathBuf::from));
            let when = std::fs::metadata(&path)
                .and_then(|m| m.modified())
                .unwrap_or(SystemTime::UNIX_EPOCH);
            Recoverable {
                path,
                original,
                when,
            }
        })
        .collect();
    out.sort_by_key(|r| std::cmp::Reverse(r.when));
    out
}

/// Deletes a recoverable copy (after restoring or discarding it).
pub fn discard(r: &Recoverable) {
    let _ = std::fs::remove_file(&r.path);
    let _ = std::fs::remove_file(r.path.with_extension("json"));
    let _ = std::fs::remove_file(r.path.with_extension("lock"));
}

/// "5 min ago"-style age of a time stamp.
pub fn age(when: SystemTime) -> String {
    let s = SystemTime::now()
        .duration_since(when)
        .unwrap_or_default()
        .as_secs();
    match s {
        0..60 => "just now".into(),
        60..3600 => format!("{} min ago", s / 60),
        3600..86_400 => format!("{} h ago", s / 3600),
        _ => format!("{} days ago", s / 86_400),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use novaplot_session::Project;

    #[test]
    fn migration_copies_the_data_folder_only_once() {
        let home = tempfile::tempdir().unwrap();
        let old = home.path().join(".uniplot");
        let new = home.path().join(".novaplot");
        migrate_to(&new).unwrap();
        assert!(!new.exists());
        let files = [
            "settings.json",
            "reports/outbox.zip",
            "autosave/work.uniplot",
            "autosave/work.json",
            "templates/nested/template.uniplot",
            "templates/example.uniplot",
        ];
        for name in files {
            let path = old.join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, name).unwrap();
        }
        migrate_to(&new).unwrap();
        for name in files {
            assert_eq!(std::fs::read(old.join(name)).unwrap(), name.as_bytes());
            assert_eq!(std::fs::read(new.join(name)).unwrap(), name.as_bytes());
        }
        assert_eq!(crate::start_view::templates(&new), [new.join(files[5])]);
        assert_eq!(find_recoverable_in(&new.join("autosave"), "").len(), 1);
        std::fs::write(new.join("settings.json"), "updated").unwrap();
        std::fs::remove_file(new.join(files[1])).unwrap();
        migrate_to(&new).unwrap();
        assert_eq!(
            std::fs::read(new.join("settings.json")).unwrap(),
            b"updated"
        );
        assert!(!new.join(files[1]).exists());
    }

    #[test]
    fn autosave_follows_unsaved_changes() {
        let dir =
            std::env::temp_dir().join(format!("novaplot-autosave-test-{}", std::process::id()));
        let file = dir.join("a.novaplot");
        let mut a = Autosave::at(file.clone());
        let mut s = Session::new(Project::demo());
        assert!(a.tick(&s).is_none());
        assert!(!file.exists(), "nothing unsaved, nothing written");
        s.add_column(0, "", "", Some("B * 2")).unwrap();
        let submitted = s.project.clone();
        assert!(a.tick(&s).is_none());
        s.execute("graph.add_text").unwrap();
        assert!(a.wait().is_none());
        assert!(file.exists() && file.with_extension("json").exists());
        let copy = novaplot_session::file::load(&file).unwrap();
        assert_eq!(copy, submitted);
        assert_ne!(copy, s.project);
        // A crash before the next rename leaves a partial temporary file beside the
        // completed recovery copy. Discovery and loading still use the completed copy.
        std::fs::write(file.with_extension("novaplot.tmp"), b"incomplete").unwrap();
        let mut recovered = Session::new(Project::empty());
        recovered.open(&file).unwrap();
        assert_eq!(recovered.project, submitted);
        assert_eq!(
            (recovered.history.undo_len(), recovered.history.redo_len()),
            (0, 0)
        );
        a.last = None;
        assert!(a.tick(&s).is_none());
        assert!(a.wait().is_none());
        assert_eq!(novaplot_session::file::load(&file).unwrap(), s.project);
        // Saving (or anything that leaves nothing unsaved) removes the copy.
        s.save(Some(&dir.join("saved"))).unwrap();
        a.tick(&s);
        assert!(!file.exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// QOL-23: the autosave interval is a preference; 0 switches autosave off and removes the
    /// copy written before.
    #[test]
    fn autosave_interval_is_a_preference() {
        let dir =
            std::env::temp_dir().join(format!("novaplot-autosave-pref-{}", std::process::id()));
        let file = dir.join("a.novaplot");
        let mut a = Autosave::at(file.clone());
        let mut s = Session::new(Project::demo());
        assert_eq!(
            interval(&s),
            Some(Duration::from_secs(60)),
            "default: 1 min"
        );
        s.add_column(0, "", "", Some("B * 2")).unwrap();
        a.tick(&s);
        assert!(a.wait().is_none());
        assert!(file.exists());
        s.prefs.edit(|p| p.autosave_minutes = 0);
        assert_eq!(interval(&s), None);
        a.tick(&s);
        assert!(!file.exists(), "off: the copy is removed");
        s.add_column(0, "", "", Some("B * 3")).unwrap();
        a.tick(&s);
        assert!(a.wait().is_none());
        assert!(!file.exists(), "off: nothing is written");
        s.prefs.edit(|p| p.autosave_minutes = 5);
        assert_eq!(interval(&s), Some(Duration::from_secs(300)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Regression: the copy of a second Novaplot that is still running was offered for
    /// recovery (and deleted by "Discard"); only copies of ended sessions are offered.
    #[test]
    fn copies_of_running_sessions_are_not_offered() {
        let dir =
            std::env::temp_dir().join(format!("novaplot-recover-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let file = dir.join("autosave-1.novaplot");
        let mut a = Autosave::at(file.clone());
        let mut s = Session::new(Project::demo());
        s.add_column(0, "", "", Some("B * 2")).unwrap();
        assert!(a.tick(&s).is_none());
        assert!(a.wait().is_none());
        assert!(file.exists());
        assert!(find_recoverable_in(&dir, "autosave-2.novaplot").is_empty());
        // The process ends without removing its copy (a crash): now it is offered.
        drop(a);
        let found = find_recoverable_in(&dir, "autosave-2.novaplot");
        assert_eq!(found.len(), 1);
        discard(&found[0]);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
        // A normal end removes the copy and its lock file.
        let mut a = Autosave::at(file.clone());
        a.tick(&s);
        a.remove();
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A save while the copy is still being written in the background leaves no copy behind
    /// (it would be offered for recovery after the next crash).
    #[test]
    fn save_during_background_write_leaves_no_copy() {
        let dir = std::env::temp_dir().join(format!("novaplot-bgsave-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let file = dir.join("autosave-1.novaplot");
        let mut a = Autosave::at(file.clone());
        let mut s = Session::new(crate::perf::big_project(200_000));
        s.add_column(0, "", "", Some("B * 2")).unwrap();
        assert!(a.tick(&s).is_none());
        // A second tick while writing starts no second write.
        s.add_column(0, "", "", Some("B * 3")).unwrap();
        assert!(a.tick(&s).is_none());
        s.save(Some(&dir.join("saved"))).unwrap();
        a.tick(&s);
        assert!(!file.exists());
        assert!(!file.with_extension("json").exists());
        assert!(!file.with_extension("lock").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// UI-thread cost of one autosave tick on a 5 × 1M project (run with `--ignored
    /// --nocapture`). Before: the whole save ran on the UI thread.
    #[test]
    #[ignore]
    fn autosave_ui_thread_cost() {
        let dir = std::env::temp_dir().join(format!("novaplot-bgcost-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let file = dir.join("autosave-1.novaplot");
        let mut s = Session::new(crate::perf::big_project(1_000_000));
        while s.project.workbooks[0].columns.len() < 5 {
            s.add_column(0, "", "", Some("B * 2")).unwrap();
        }
        std::fs::create_dir_all(&dir).unwrap();
        let t = Instant::now();
        novaplot_session::file::save(&s.project, &dir.join("sync.novaplot")).unwrap();
        let sync = t.elapsed();
        let mut a = Autosave::at(file.clone());
        let t = Instant::now();
        assert!(a.tick(&s).is_none());
        let ui = t.elapsed();
        assert!(a.wait().is_none());
        let total = t.elapsed();
        eprintln!("synchronous save {sync:?}; UI thread now {ui:?} (background write {total:?})");
        assert!(file.exists());
        a.remove();
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn ages_read_naturally() {
        let now = SystemTime::now();
        assert_eq!(age(now), "just now");
        assert_eq!(age(now - Duration::from_secs(300)), "5 min ago");
        assert_eq!(age(now - Duration::from_secs(7200)), "2 h ago");
    }
}
