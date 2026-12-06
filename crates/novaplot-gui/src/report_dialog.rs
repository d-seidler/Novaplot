//! "Report a bug / request a feature…" (`help.report`).
//!
//! The dialog collects kind, title, description and what to include in the local bundle.
//! "Send report" saves the bundle and publishes the summary as a GitHub issue. For the
//! screenshot, the dialog hides itself until the capture arrives.

use egui::{Id, RichText};
use novaplot_session::report_send::SendOutcome;
use novaplot_session::reports::{ReportKind, ReportSummary};
use serde_json::Value as Json;
use std::sync::mpsc::Receiver;

use crate::dialog_keys::{DialogKeys, first_field, multiline};

/// What the user asked for; the app carries it out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReportEvent {
    /// Save the bundle (after the screenshot, if one is wanted) and try sending it.
    Send,
    /// Open the published issue in the browser.
    OpenSentIssue,
    /// Open the new-issue page in the browser and show the bundle in the file manager.
    OpenIssue,
    /// Show the bundle in the file manager.
    Reveal,
    /// Put the report text on the clipboard.
    CopyText,
}

/// Where the screenshot for a report stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Capture {
    /// No screenshot pending.
    #[default]
    Idle,
    /// The dialog is hidden; the app requests the screenshot in this frame.
    Hidden,
    /// The screenshot was requested; the dialog stays hidden until it arrives.
    Requested,
}

/// A report that was written.
#[derive(Debug)]
pub struct Created {
    /// Where it is.
    pub summary: ReportSummary,
    /// Its `report.json`.
    pub report: Json,
    /// The delivery state of the saved report.
    pub delivery: Delivery,
}

/// How far delivery of a saved report has progressed.
#[derive(Debug)]
pub enum Delivery {
    /// Waiting for the background relay request.
    Sending(Receiver<Result<SendOutcome, String>>),
    /// The URL of the published issue.
    Sent(String),
    /// Offer manual options if automatic sending was disabled or failed.
    Manual,
}

/// State of the report dialog.
#[derive(Debug)]
pub struct ReportDialog {
    /// Whether the dialog is shown.
    pub open: bool,
    /// Bug, feature request or question.
    pub kind: ReportKind,
    /// Title (required).
    pub title: String,
    /// Description.
    pub description: String,
    /// Include a screenshot of the window.
    pub screenshot: bool,
    /// Include the project file.
    pub project: bool,
    /// Include the undo history and the messages.
    pub history: bool,
    /// Error of the last attempt, shown in the dialog.
    pub error: Option<String>,
    /// The report written last; then the dialog offers the delivery actions.
    pub created: Option<Created>,
    /// Screenshot state.
    pub capture: Capture,
}

impl Default for ReportDialog {
    fn default() -> Self {
        Self {
            open: false,
            kind: ReportKind::Bug,
            title: String::new(),
            description: ReportKind::Bug.template().to_owned(),
            screenshot: true,
            project: true,
            history: true,
            error: None,
            created: None,
            capture: Capture::Idle,
        }
    }
}

/// The name of the file manager on this system.
fn file_manager() -> &'static str {
    if cfg!(target_os = "macos") {
        "Finder"
    } else if cfg!(windows) {
        "Explorer"
    } else {
        "file manager"
    }
}

impl ReportDialog {
    /// Opens the dialog; after a written report it starts a new one.
    pub fn open(&mut self) {
        if self.sending() {
            self.open = true;
            return;
        }
        if self.created.is_some() {
            *self = Self::default();
        }
        self.error = None;
        self.capture = Capture::Idle;
        self.open = true;
    }

    /// Switches to `kind`; an untouched description gets the template of the new kind.
    pub fn set_kind(&mut self, kind: ReportKind) {
        let d = self.description.trim();
        if d.is_empty() || d == self.kind.template().trim() {
            self.description = kind.template().to_owned();
        }
        self.kind = kind;
    }

    /// `Ok` if the report can be created.
    pub fn validate(&self) -> Result<(), String> {
        if self.title.trim().is_empty() {
            Err("Enter a title.".into())
        } else {
            Ok(())
        }
    }

    /// `true` while the dialog stays out of the screenshot.
    pub fn hidden(&self) -> bool {
        self.capture != Capture::Idle
    }

    fn sending(&self) -> bool {
        self.created
            .as_ref()
            .is_some_and(|c| matches!(c.delivery, Delivery::Sending(_)))
    }

    /// Shows the dialog if it is open and not hidden. Returns what the user clicked.
    pub fn show(&mut self, ctx: &egui::Context) -> Option<ReportEvent> {
        if !self.open || self.hidden() {
            return None;
        }
        let mut event = None;
        let mut open = true;
        egui::Modal::new(Id::new("report_dialog")).show(ctx, |ui| {
            let keys = DialogKeys::modal(ui);
            ui.set_width(480.0);
            match &self.created {
                None => {
                    ui.heading("Report a bug / request a feature");
                    event = self.form(ui, &keys, &mut open);
                }
                Some(c) => {
                    ui.heading(match c.delivery {
                        Delivery::Sending(_) => "Sending report…",
                        Delivery::Sent(_) => "Report sent",
                        Delivery::Manual => "Report saved",
                    });
                    event = Self::delivery(ui, c, &mut open);
                }
            }
            if let Some(e) = &self.error {
                crate::notices::banner(ui, e);
            }
            if keys.escape && !self.sending() {
                open = false;
            }
        });
        self.open = open;
        event
    }

    /// Kind, title, description and what to include, with "Send report".
    fn form(
        &mut self,
        ui: &mut egui::Ui,
        keys: &DialogKeys,
        open: &mut bool,
    ) -> Option<ReportEvent> {
        let mut event = None;
        ui.horizontal(|ui| {
            ui.label("Kind");
            for k in ReportKind::ALL {
                if ui.selectable_label(self.kind == k, k.label()).clicked() {
                    self.set_kind(k);
                }
            }
        });
        ui.add_space(4.0);
        ui.label("Title");
        let r = ui.add(
            egui::TextEdit::singleline(&mut self.title)
                .hint_text("In a few words, e.g. \"Legend overlaps the axis title\"")
                .desired_width(f32::INFINITY),
        );
        first_field(ui, &r);
        ui.add_space(4.0);
        ui.label("Description");
        egui::ScrollArea::vertical()
            .max_height(220.0)
            .show(ui, |ui| {
                let r = ui.add(
                    egui::TextEdit::multiline(&mut self.description)
                        .desired_rows(9)
                        .desired_width(f32::INFINITY),
                );
                multiline(ui, &r);
            });
        ui.add_space(4.0);
        ui.label(RichText::new("Include").strong());
        ui.checkbox(&mut self.screenshot, "Screenshot of the window")
            .on_hover_text("A picture of the Novaplot window as it is now (without this dialog).");
        ui.checkbox(&mut self.project, "Project data")
            .on_hover_text(
                "The project file, so the problem can be reproduced. Left out above 50 MB.",
            );
        ui.label(
            RichText::new("    Contains your data and graphs; switch off for confidential data.")
                .weak(),
        );
        ui.checkbox(&mut self.history, "History and messages")
            .on_hover_text("The undo steps, the recent status messages and AI tool calls.");
        ui.label(
            RichText::new(
                "Always included: description, Novaplot version, operating system, active window, \
                 selection, command states and an overview of the project (names of workbooks, \
                 columns and graphs). The report is saved as a zip in ~/.novaplot/reports.",
            )
            .weak()
            .small(),
        );
        ui.separator();
        let footer = keys.footer(
            ui,
            "Send report",
            "Save the report bundle and send the summary as a public issue (Enter; Ctrl/⌘+Enter in the description).",
            true,
            |_| {},
        );
        let tokens = crate::theme::tokens(ui.ctx());
        ui.label(RichText::new(
            "Title, description and the environment summary are published at github.com/d-seidler/Novaplot. Screenshot and project stay on this computer.",
        ).small().color(tokens.muted));
        if footer.main {
            match self.validate() {
                Ok(()) => {
                    self.error = None;
                    event = Some(ReportEvent::Send);
                }
                Err(e) => self.error = Some(e),
            }
        }
        if footer.cancel {
            *open = false;
        }
        event
    }

    /// The written report and what to do with it.
    fn delivery(ui: &mut egui::Ui, c: &Created, open: &mut bool) -> Option<ReportEvent> {
        let mut event = None;
        let file = c
            .summary
            .path
            .file_name()
            .map_or_else(String::new, |f| f.to_string_lossy().into_owned());
        ui.label(format!("Saved as {file}"));
        let mut parts = vec!["report.json"];
        if c.summary.has_screenshot {
            parts.push("screenshot");
        }
        if c.summary.has_project {
            parts.push("project");
        }
        ui.label(RichText::new(format!("Contains: {}.", parts.join(", "))).weak());
        if let Some(note) = c.report["project_omitted"].as_str() {
            ui.label(RichText::new(note).color(ui.visuals().warn_fg_color));
        }
        ui.add_space(6.0);
        match &c.delivery {
            Delivery::Sending(_) => {
                ui.spinner();
                return None;
            }
            Delivery::Sent(url) => {
                ui.label(url);
                ui.horizontal(|ui| {
                    if ui.button("Open issue").clicked() {
                        event = Some(ReportEvent::OpenSentIssue);
                    }
                    if ui.button("Close").clicked() {
                        *open = false;
                    }
                });
                return event;
            }
            Delivery::Manual => (),
        }
        ui.horizontal_wrapped(|ui| {
            if ui
                .button("Open GitHub issue in browser")
                .on_hover_text(format!(
                    "Opens a new issue in the browser with the report text filled in, and shows the zip in the {} so you can drag it into the issue (screenshot and project).",
                    file_manager()
                ))
                .clicked()
            {
                event = Some(ReportEvent::OpenIssue);
            }
            if ui
                .button("Show file")
                .on_hover_text(format!("Show the report zip in {}.", file_manager()))
                .clicked()
            {
                event = Some(ReportEvent::Reveal);
            }
            if ui
                .button("Copy as text")
                .on_hover_text("Copy the report text (as in the issue) to the clipboard.")
                .clicked()
            {
                event = Some(ReportEvent::CopyText);
            }
        });
        ui.label(
            RichText::new(
                "The report stays in ~/.novaplot/reports. AI assistants connected via MCP can read \
                 it (list_reports, read_report) and mark it done.",
            )
            .weak()
            .small(),
        );
        ui.separator();
        if ui.button("Close").clicked() {
            *open = false;
        }
        event
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kind_switch_keeps_edited_text() {
        let mut d = ReportDialog::default();
        assert!(d.description.contains("What did you expect?"));
        d.set_kind(ReportKind::Feature);
        assert_eq!(d.description, "");
        d.set_kind(ReportKind::Bug);
        assert!(d.description.starts_with("What did you do?"));
        d.description.push_str("I clicked.");
        d.set_kind(ReportKind::Question);
        assert!(d.description.ends_with("I clicked."));
        assert_eq!(d.kind, ReportKind::Question);
        assert!(d.validate().is_err());
        d.title = "  ".into();
        assert!(d.validate().is_err());
        d.title = "Crash".into();
        assert!(d.validate().is_ok());
        assert!(d.screenshot && d.project && d.history);
    }

    #[test]
    fn hidden_while_capturing() {
        let mut d = ReportDialog::default();
        d.open();
        assert!(!d.hidden());
        d.capture = Capture::Hidden;
        assert!(d.hidden());
        let ctx = egui::Context::default();
        assert_eq!(d.show(&ctx), None);
        assert!(d.open);
        // Opening again after a capture that never finished shows the dialog.
        d.open();
        assert!(!d.hidden());
    }
}
