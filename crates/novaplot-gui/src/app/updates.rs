//! Daily and on-demand release checks, update progress, installation and recovery.

use super::*;
use crate::icons::IC_UPDATE;
use crate::update_check::install;
use crate::update_check::{self, Release};
use novaplot_session::jobs::{JobEnd, JobId, JobKind};
use novaplot_session::prefs::Updates;
use std::path::PathBuf;

/// What the window knows about updates.
#[derive(Default)]
pub(super) struct UpdateState {
    /// The manifest URL that is read ([`update_check::manifest_url`]; tests point it at a file).
    pub url: String,
    /// The running check: its result arrives here.
    pub pending: Option<Receiver<Result<Release, String>>>,
    /// The running check was asked for by the user (it reports "up to date" and errors).
    pub manual: bool,
    /// The newest release known, from the last check (also remembered across starts).
    pub latest: Option<Release>,
    /// Whether the release and its download controls are visible.
    pub(super) popup: bool,
    /// Installed executable or macOS app bundle, absent for development builds.
    pub(super) target: Option<PathBuf>,
    /// An isolated data directory for tests. Production uses the normal data directory.
    pub(super) root: Option<PathBuf>,
    /// Write and log the installation command without starting it or quitting.
    pub(super) dry_run: bool,
    job: Option<JobId>,
    /// The archive is verified once this is set and the job has completed successfully.
    stage: Option<PathBuf>,
    automatic: bool,
    /// Install the verified archive on the next confirmed quit.
    pub(super) deferred: bool,
    error: Option<String>,
    restore_offer: bool,
    startup: bool,
    updated_from: Option<String>,
}

impl NovaplotApp {
    /// Marks a launch by the update helper. The first main-window frame acknowledges it.
    pub fn with_updated_from(mut self, previous_version: Option<String>) -> Self {
        self.updates.updated_from = previous_version;
        self
    }

    fn update_error(&mut self, message: String) {
        self.updates.popup = true;
        self.updates.error = Some(message.clone());
        self.fail_in_dialog(message);
    }

    fn can_download(&self) -> bool {
        self.updates.target.is_some()
            && self
                .newer_release()
                .is_some_and(|r| r.assets.contains_key(std::env::consts::OS))
    }

    fn open_download_page(&mut self) {
        let url = self
            .newer_release()
            .map_or(update_check::RELEASES_URL, |r| r.url.as_str());
        if let Err(e) = crate::system_open::open_url(url) {
            self.update_error(e);
        }
    }

    fn writable_install(&mut self) -> bool {
        let Some(target) = self.updates.target.as_ref() else {
            return false;
        };
        if let Err(e) = install::check_writable(target) {
            self.update_error(format!("The installation directory is not writable ({e}). Download the release and install it manually."));
            self.open_download_page();
            return false;
        }
        true
    }

    fn begin_download(&mut self, automatic: bool) {
        if self.updates.stage.is_some() || !self.writable_install() {
            return;
        }
        if self
            .updates
            .target
            .as_ref()
            .is_some_and(|t| install::previous(t).exists())
        {
            self.updates.restore_offer = true;
            self.updates.popup = true;
            return;
        }
        let Some(release) = self.newer_release() else {
            return;
        };
        let Some(asset) = release.assets.get(std::env::consts::OS).cloned() else {
            return;
        };
        let root = self.updates.root.clone().unwrap_or_else(recovery::data_dir);
        let dir = match install::staging(&root, &release.version) {
            Ok(dir) => dir,
            Err(e) => {
                self.update_error(format!("Could not stage the update: {e}"));
                return;
            }
        };
        self.updates.stage = Some(dir.clone());
        self.updates.error = None;
        self.updates.automatic = automatic;
        self.updates.popup = !automatic;
        let local = self.updates.url.starts_with("file://");
        self.updates.job = Some(self.session.spawn_job(
            "Download Novaplot update",
            JobKind::Run,
            &[],
            move |_, p| {
                install::download(&dir, &asset, local, p)?;
                Ok(Box::new(|_| Ok("Verified Novaplot update.".into())))
            },
        ));
    }

    /// Routes the completed transfer to its dialog (including cancellation from the status bar).
    pub(super) fn handle_update_job(&mut self, end: &JobEnd) -> bool {
        let (JobEnd::Done { id, .. }
        | JobEnd::Failed { id, .. }
        | JobEnd::Stale { id, .. }
        | JobEnd::Cancelled { id, .. }) = end;
        if Some(*id) != self.updates.job {
            return false;
        }
        self.updates.job = None;
        if matches!(end, JobEnd::Done { .. }) {
            self.updates.popup = true;
            if !self.updates.automatic && self.confirm.is_none() && !self.quit_busy {
                self.request(Pending::InstallUpdate);
            }
        } else {
            if let Some(dir) = self.updates.stage.take() {
                let _ = std::fs::remove_dir_all(dir);
            }
            match end {
                JobEnd::Failed { error, .. } => self.update_error(error.clone()),
                JobEnd::Stale { .. } => {
                    self.update_error("The download stopped. Please retry.".into())
                }
                _ => {
                    self.updates.popup = false;
                    self.info("Update download cancelled.");
                }
            }
        }
        true
    }

    /// Starts a staged update (or restoration) only after the normal close confirmation.
    pub(super) fn launch_update(&mut self, restore: bool) -> bool {
        // A failed attempt must allow the next ordinary quit to proceed.
        self.updates.deferred = false;
        if !self.writable_install() {
            if let Some(dir) = self.updates.stage.take() {
                let _ = std::fs::remove_dir_all(dir);
            }
            return false;
        }
        let target = self.updates.target.as_ref().unwrap();
        let dir = if restore {
            let root = self.updates.root.clone().unwrap_or_else(recovery::data_dir);
            install::staging(&root, update_check::CURRENT)
        } else if let Some(dir) = &self.updates.stage {
            Ok(dir.clone())
        } else {
            return false;
        };
        let dry = self.updates.dry_run;
        match dir.and_then(|dir| install::launch(&dir, target, restore, dry)) {
            Ok(()) => {
                self.updates.deferred = false;
                self.updates.stage = None;
                self.updates.popup = false;
                self.updates.restore_offer = false;
                if dry {
                    self.info("Dry run: wrote the update helper and install.log.");
                }
                !dry
            }
            Err(e) => {
                self.update_error(format!("Could not start the update helper: {e}"));
                false
            }
        }
    }

    fn remove_previous(&mut self) {
        let path = install::previous(self.updates.target.as_ref().unwrap());
        let result = if path.is_dir() {
            std::fs::remove_dir_all(path)
        } else {
            std::fs::remove_file(path)
        };
        match result {
            Ok(()) => self.updates.restore_offer = false,
            Err(e) => self.update_error(format!("Could not remove the previous installation: {e}")),
        }
    }

    /// Startup acknowledgement, rollback prompt and release notes for the main window.
    pub(super) fn update_ui(&mut self, ctx: &egui::Context) {
        if std::mem::take(&mut self.updates.startup)
            && let Some(target) = &self.updates.target
        {
            self.updates.restore_offer = install::previous(target).exists();
            if let Some(old) = self.updates.updated_from.take()
                && update_check::is_newer(update_check::CURRENT, &old)
            {
                if self.updates.restore_offer {
                    self.remove_previous();
                }
                self.info(format!("Updated to {}", update_check::CURRENT));
            }
        }
        if self.confirm.is_some() || self.quit_busy {
            return;
        }
        if self.updates.restore_offer {
            egui::Modal::new(Id::new("restore_update")).show(ctx, |ui| {
                ui.heading("Restore the previous Novaplot?");
                ui.label("The previous installation is still available. Restore it and restart, or keep this version and delete the backup.");
                if let Some(error) = &self.updates.error { crate::notices::banner(ui, error); }
                ui.horizontal(|ui| {
                    if ui.button("Restore and restart").clicked() {self.request(Pending::RestoreUpdate);}
                    if ui.button("Keep this version").clicked() {self.remove_previous();}
                    if ui.button("Later").clicked() {self.updates.restore_offer = false;}
                });
            });
            return;
        }
        if !self.updates.popup {
            return;
        }
        let Some(release) = self.newer_release().cloned() else {
            return;
        };
        let job = self
            .session
            .jobs
            .running()
            .into_iter()
            .find(|j| Some(j.id) == self.updates.job);
        let ready = self.updates.stage.is_some() && job.is_none();
        let modal = egui::Modal::new(Id::new("release_notes")).show(ctx, |ui| {
            ui.set_width(480.0_f32.min(ctx.content_rect().width() * 0.9));
            ui.heading(format!("Novaplot {} is available", release.version));
            if ready {
                ui.label("The update has been downloaded and verified. Restart now, or install it the next time you quit.");
            } else {
                egui::ScrollArea::vertical().max_height(ctx.content_rect().height() * 0.5).show(ui, |ui| {
                    crate::guide_view::release_notes(ui, &release.notes);
                });
            }
            if let Some(error) = &self.updates.error { crate::notices::banner(ui, error); }
            if let Some(job) = &job {
                ui.add(egui::ProgressBar::new(job.progress.fraction().unwrap_or_default()).text(job.progress.text()));
                if ui.button("Cancel").clicked() {job.progress.cancel();}
                return;
            }
            ui.horizontal_wrapped(|ui| {
                if ready {
                    if ui.add(crate::theme::primary(ui, "Restart now")).clicked() {
                        self.request(Pending::InstallUpdate);
                    }
                } else if self.can_download() {
                    if ui.add(crate::theme::primary(ui, "Update and restart")).clicked() {
                        self.begin_download(false);
                    }
                } else if ui.button("Open download page").clicked() {
                    self.open_download_page();
                }
                if ui.button("Later").clicked() {
                    ui.close();
                }
                if !ready && ui.button("Skip this version").clicked() {
                    self.session.prefs.set_last_options("skipped_update", release.version.clone().into());
                    ui.close();
                }
            });
        });
        if modal.should_close() && self.updates.job.is_none() {
            self.updates.deferred = ready;
            self.updates.popup = false;
        }
    }

    /// At start: takes the release remembered from the last check and, if the preference is
    /// on and a day has passed, checks again in the background.
    pub(super) fn start_update_checks(&mut self) {
        self.updates.startup = true;
        self.updates.dry_run = std::env::var("NOVAPLOT_UPDATE_DRY_RUN").as_deref() == Ok("1");
        if !cfg!(debug_assertions) && (cfg!(target_os = "macos") || cfg!(target_arch = "x86_64")) {
            self.updates.target = std::env::current_exe()
                .ok()
                .and_then(|exe| install::install_target(&exe, std::env::consts::OS));
        }
        let state = self.session.prefs.last_options(update_check::STATE_KEY);
        self.updates.latest = state
            .and_then(|s| s.get("latest"))
            .and_then(update_check::release_from_json);
        let last = state
            .and_then(|s| s.get("checked"))
            .and_then(|t| t.as_u64());
        if self.session.prefs.get().check_updates
            && update_check::due(last, update_check::now_secs())
        {
            self.check_for_updates(false);
        }
    }

    /// Checks for a newer version on a background thread; `manual`: the user asked, so the
    /// result is reported also when there is nothing new or the check failed.
    pub(super) fn check_for_updates(&mut self, manual: bool) {
        if self.updates.stage.is_some() {
            self.updates.popup |= manual;
            return;
        }
        self.updates.manual |= manual;
        if self.updates.pending.is_some() {
            return;
        }
        if self.updates.url.is_empty() {
            self.updates.url = update_check::manifest_url();
        }
        let url = self.updates.url.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        self.updates.pending = Some(rx);
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(update_check::fetch(&url));
            ctx.request_repaint();
        });
    }

    /// Takes the result of a running check: remembers it and tells the user what is new.
    pub(super) fn poll_updates(&mut self) {
        let Some(rx) = &self.updates.pending else {
            return;
        };
        let result = match rx.try_recv() {
            Ok(r) => r,
            Err(std::sync::mpsc::TryRecvError::Empty) => return,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                Err("Could not check for updates: the check stopped.".to_owned())
            }
        };
        self.updates.pending = None;
        let manual = std::mem::take(&mut self.updates.manual);
        self.take_update_result(result, manual);
    }

    /// Applies the result of a check (see [`Self::poll_updates`]).
    pub(super) fn take_update_result(&mut self, result: Result<Release, String>, manual: bool) {
        match result {
            Ok(release) => {
                let state = serde_json::json!({
                    "checked": update_check::now_secs(),
                    "latest": release.to_json(),
                });
                self.session
                    .prefs
                    .set_last_options(update_check::STATE_KEY, state);
                let skipped = self
                    .session
                    .prefs
                    .last_options("skipped_update")
                    .and_then(|v| v.as_str())
                    == Some(release.version.as_str());
                let newer = release.is_newer();
                self.updates.latest = Some(release);
                self.updates.error = None;
                let mode = self.session.prefs.get().updates;
                if newer && (manual || (!skipped && mode != Updates::Off)) {
                    if !manual && mode == Updates::Automatic && self.can_download() {
                        self.begin_download(true);
                    } else {
                        self.updates.popup = true;
                        self.info(format!(
                            "Novaplot {} is available.",
                            self.updates.latest.as_ref().unwrap().version
                        ));
                    }
                } else if manual && !newer {
                    self.info(format!("Novaplot {} is up to date.", update_check::CURRENT));
                }
            }
            // An automatic check that fails (offline) stays quiet; it is tried again next start.
            Err(e) if manual => self.fail(e),
            Err(_) => {}
        }
    }

    /// A newer version than this build, if the last check found one.
    pub(super) fn newer_release(&self) -> Option<&Release> {
        self.updates.latest.as_ref().filter(|r| r.is_newer())
    }

    /// The version label at the right end of the menu bar: the running version (a click
    /// checks for updates), or a highlighted link to a newer one.
    pub(super) fn version_indicator(&mut self, ui: &mut Ui) {
        let tokens = crate::theme::tokens(ui.ctx());
        if let Some(r) = self.newer_release().cloned() {
            let text = RichText::new(format!("{IC_UPDATE} {} available", r.version))
                .color(tokens.accent)
                .strong();
            let mut tip = format!(
                "Novaplot {} is available; you have {}. Click for release notes and update options.",
                r.version,
                update_check::CURRENT
            );
            if !r.notes.is_empty() {
                tip.push_str("\n\n");
                tip.push_str(&r.notes);
            }
            if ui
                .add(egui::Button::new(text).frame(false))
                .on_hover_text(tip)
                .clicked()
            {
                self.updates.popup = true;
            }
            return;
        }
        let checking = self.updates.pending.is_some();
        let label = if checking {
            format!("v{} · checking…", update_check::CURRENT)
        } else {
            format!("v{}", update_check::CURRENT)
        };
        let resp = ui
            .add(
                egui::Label::new(RichText::new(label).color(tokens.muted))
                    .sense(egui::Sense::click()),
            )
            .on_hover_text(format!(
                "Novaplot {}. Click to check for updates.",
                update_check::CURRENT
            ));
        if resp.clicked() && !checking {
            self.check_for_updates(true);
        }
    }
}
