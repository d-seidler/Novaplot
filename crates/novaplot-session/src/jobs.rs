//! Background jobs (ARCHITECTURE.md §2.7, ROADMAP F-3): work that takes long runs on its own
//! thread on a snapshot of the project, reports progress, can be cancelled, and its result is
//! applied on the owner's thread as one undo step.
//!
//! A job is a function `work(&Project, &Progress) -> OpResult<Apply>`: it computes from the
//! snapshot (projects are cheap to clone, columns are shared) and returns how to apply the
//! result. [`Session::poll_jobs`], called by the window every frame, applies finished jobs.
//! A job remembers the documents it read; if one of them changed before the result arrives,
//! the result is stale and is not applied ([`JobEnd::Stale`]). A cancelled job leaves no trace.
//! [`Session::run_blocking`] runs the same work without a thread, for MCP, the CLI and tests.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::sync::{Arc, Mutex};

use novaplot_core::DocId;

use crate::{DocRef, Note, OpResult, Project, Session, Workbook};
use novaplot_plot::Graph;

/// Applies the result of a job to the session (one undo step) and says what was done.
pub type Apply = Box<dyn FnOnce(&mut Session) -> OpResult<String> + Send>;

/// Text of the error of a cancelled computation ([`Progress::check`]).
pub const CANCELLED: &str = "Cancelled.";

#[derive(Debug, Default)]
struct ProgressState {
    /// Fraction done (f32 bits), `NaN` while unknown.
    fraction: AtomicU32,
    text: Mutex<String>,
    cancelled: AtomicBool,
}

/// The link between a job and its owner: the job reports how far it is, the owner can ask it
/// to stop. Long computations call [`Progress::set`] now and then and return when
/// [`Progress::check`] fails.
#[derive(Debug, Clone)]
pub struct Progress(Arc<ProgressState>);

impl Default for Progress {
    fn default() -> Self {
        Self::new()
    }
}

impl Progress {
    /// A new handle: nothing done, how much is unknown, not cancelled.
    pub fn new() -> Self {
        let p = Self(Arc::default());
        p.0.fraction.store(f32::NAN.to_bits(), Ordering::Relaxed);
        p
    }

    /// Sets the fraction done (0 to 1).
    pub fn set(&self, fraction: f32) {
        self.0
            .fraction
            .store(fraction.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
    }

    /// Says what the job is doing now ("Reading", "Iteration 12").
    pub fn set_text(&self, text: impl Into<String>) {
        if let Ok(mut t) = self.0.text.lock() {
            *t = text.into();
        }
    }

    /// The fraction done, `None` while unknown.
    pub fn fraction(&self) -> Option<f32> {
        let f = f32::from_bits(self.0.fraction.load(Ordering::Relaxed));
        (!f.is_nan()).then_some(f)
    }

    /// What the job is doing now.
    pub fn text(&self) -> String {
        self.0.text.lock().map(|t| t.clone()).unwrap_or_default()
    }

    /// Runs an analysis in the given part of the job's progress interval.
    pub(crate) fn analysis<T>(
        &self,
        start: f64,
        end: f64,
        work: impl FnOnce(&novaplot_analysis::Progress<'_>) -> OpResult<T>,
    ) -> OpResult<T> {
        self.check()?;
        let result = work(&novaplot_analysis::Progress {
            report: &|f| self.set((start + (end - start) * f) as f32),
            cancelled: &|| self.is_cancelled(),
        });
        self.check()?;
        result
    }

    /// Asks the job to stop; its result will not be applied.
    pub fn cancel(&self) {
        self.0.cancelled.store(true, Ordering::Relaxed);
    }

    /// Whether the job was asked to stop.
    pub fn is_cancelled(&self) -> bool {
        self.0.cancelled.load(Ordering::Relaxed)
    }

    /// `Err(CANCELLED)` once the job was asked to stop: `progress.check()?` in a loop.
    pub fn check(&self) -> OpResult<()> {
        if self.is_cancelled() {
            Err(CANCELLED.into())
        } else {
            Ok(())
        }
    }
}

/// Identifies a job.
pub type JobId = u64;

/// What a job is for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JobKind {
    /// A result the user asked for (import, run an analysis).
    Run,
    /// A preview for `owner` (a dialog): a new preview of the same owner cancels the old one.
    Preview(String),
}

/// A running job as the window shows it.
#[derive(Debug, Clone)]
pub struct JobInfo {
    /// Its id.
    pub id: JobId,
    /// What it does ("Import data.csv").
    pub label: String,
    /// Its kind.
    pub kind: JobKind,
    /// Its progress handle (fraction, text, cancel).
    pub progress: Progress,
}

/// How a job ended ([`Session::poll_jobs`]).
#[derive(Debug, Clone, PartialEq)]
pub enum JobEnd {
    /// The result was applied; the message says what was done.
    Done {
        /// The job.
        id: JobId,
        /// Its label.
        label: String,
        /// What was done.
        message: String,
    },
    /// It failed; nothing was changed.
    Failed {
        /// The job.
        id: JobId,
        /// Its label.
        label: String,
        /// Why.
        error: String,
    },
    /// It was cancelled; nothing was changed.
    Cancelled {
        /// The job.
        id: JobId,
        /// Its label.
        label: String,
    },
    /// An input changed or its destination folder disappeared before application.
    Stale {
        /// The job.
        id: JobId,
        /// Its label.
        label: String,
    },
}

struct Job {
    info: JobInfo,
    initiator: crate::HistoryActor,
    /// The documents it read, as they were when it started.
    inputs: Vec<(DocId, Option<Input>)>,
    folder: Option<String>,
    stale: bool,
    result: Receiver<OpResult<Apply>>,
}

enum Input {
    Sheet(Box<Workbook>),
    Graph(Box<Graph>),
    Note(Box<Note>),
}

impl Input {
    fn capture(project: &Project, id: DocId) -> Option<Self> {
        Some(match project.find(id)? {
            DocRef::Sheet(i) => Self::Sheet(Box::new(project.workbooks[i].clone())),
            DocRef::Graph(i) => Self::Graph(Box::new(project.graphs[i].clone())),
            DocRef::Note(i) => Self::Note(Box::new(project.notes[i].clone())),
        })
    }

    fn matches(&self, project: &Project, id: DocId) -> bool {
        match self {
            Self::Sheet(w) => project.sheet(id) == Some(w),
            Self::Graph(g) => project.graph(id) == Some(g),
            Self::Note(n) => project.note(id) == Some(n),
        }
    }
}

impl Job {
    fn folder_exists(folder: Option<&str>, project: &Project) -> bool {
        folder.is_none_or(|f| f.is_empty() || project.folders().iter().any(|path| path == f))
    }

    fn targets_match(&self, project: &Project) -> bool {
        Self::folder_exists(self.folder.as_deref(), project)
            && self
                .inputs
                .iter()
                .all(|(id, input)| input.as_ref().is_some_and(|doc| doc.matches(project, *id)))
    }
}

/// The running jobs of a session.
#[derive(Default)]
pub struct Jobs {
    next: JobId,
    list: Vec<Job>,
}

impl std::fmt::Debug for Jobs {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_list()
            .entries(self.list.iter().map(|j| &j.info.label))
            .finish()
    }
}

impl Drop for Jobs {
    fn drop(&mut self) {
        self.cancel_all();
    }
}

impl Jobs {
    /// Once a committed edit invalidates an input or removes a folder, a later edit
    /// recreating the same name or values cannot retarget the running computation.
    pub(crate) fn invalidate_changed(&mut self, project: &Project) {
        for job in &mut self.list {
            job.stale = job.stale || !job.targets_match(project);
        }
    }

    /// The running jobs, oldest first.
    pub fn running(&self) -> Vec<JobInfo> {
        self.list.iter().map(|j| j.info.clone()).collect()
    }

    /// Whether a job of kind [`JobKind::Run`] is running (the window asks before quitting).
    pub fn busy(&self) -> bool {
        self.list.iter().any(|j| j.info.kind == JobKind::Run)
    }

    /// Asks job `id` to stop.
    pub fn cancel(&self, id: JobId) {
        if let Some(j) = self.list.iter().find(|j| j.info.id == id) {
            j.info.progress.cancel();
        }
    }

    /// Asks every job to stop.
    pub fn cancel_all(&self) {
        for j in &self.list {
            j.info.progress.cancel();
        }
    }
}

impl Session {
    /// Starts `work` on its own thread with a snapshot of the project. `inputs` are the
    /// documents it reads: if one of them changes before the result arrives, the result is not
    /// applied. Returns the job's id; [`Session::poll_jobs`] applies the result.
    pub fn spawn_job(
        &mut self,
        label: impl Into<String>,
        kind: JobKind,
        inputs: &[DocId],
        work: impl FnOnce(&Project, &Progress) -> OpResult<Apply> + Send + 'static,
    ) -> JobId {
        let folder = match kind {
            JobKind::Run => self.history.creation_folder.clone(),
            JobKind::Preview(_) => None,
        };
        self.spawn_job_in(label, kind, inputs, folder, work)
    }

    pub(crate) fn spawn_job_in(
        &mut self,
        label: impl Into<String>,
        kind: JobKind,
        inputs: &[DocId],
        folder: Option<String>,
        work: impl FnOnce(&Project, &Progress) -> OpResult<Apply> + Send + 'static,
    ) -> JobId {
        if let JobKind::Preview(owner) = &kind {
            for j in &self.jobs.list {
                if matches!(&j.info.kind, JobKind::Preview(o) if o == owner) {
                    j.info.progress.cancel();
                }
            }
        }
        self.jobs.next += 1;
        let id = self.jobs.next;
        let progress = Progress::new();
        let (tx, rx) = channel();
        let snapshot = self.project.clone();
        let p = progress.clone();
        std::thread::Builder::new()
            .name(format!("novaplot-job-{id}"))
            .spawn(move || {
                let out =
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(&snapshot, &p)))
                        .unwrap_or_else(|_| Err("The computation failed unexpectedly.".into()));
                let _ = tx.send(out);
            })
            .expect("a thread can be started");
        let inputs = inputs
            .iter()
            .map(|&d| (d, Input::capture(&self.project, d)))
            .collect();
        self.jobs.list.push(Job {
            initiator: self.history.actor().clone(),
            stale: !Job::folder_exists(folder.as_deref(), &self.project),
            folder,
            info: JobInfo {
                id,
                label: label.into(),
                kind,
                progress,
            },
            inputs,
            result: rx,
        });
        id
    }

    /// Applies the results of finished jobs (each as its own undo step) and returns how each
    /// finished job ended. Call it often (every frame); it does not wait.
    pub fn poll_jobs(&mut self) -> Vec<JobEnd> {
        let mut ends = Vec::new();
        let mut i = 0;
        while i < self.jobs.list.len() {
            let got = self.jobs.list[i].result.try_recv();
            let result = match got {
                Err(TryRecvError::Empty) => {
                    i += 1;
                    continue;
                }
                Err(TryRecvError::Disconnected) => {
                    Err("The computation stopped unexpectedly.".into())
                }
                Ok(r) => r,
            };
            let job = self.jobs.list.remove(i);
            let (id, label) = (job.info.id, job.info.label.clone());
            let stale = job.stale || !job.targets_match(&self.project);
            ends.push(if job.info.progress.is_cancelled() {
                JobEnd::Cancelled { id, label }
            } else {
                match result {
                    Err(e) if e == CANCELLED => JobEnd::Cancelled { id, label },
                    Err(error) => JobEnd::Failed { id, label, error },
                    Ok(_) if stale => JobEnd::Stale { id, label },
                    Ok(apply) => {
                        let previous = self.history.set_actor(crate::HistoryActor::Job {
                            id,
                            initiator: Box::new(job.initiator),
                        });
                        let folder =
                            std::mem::replace(&mut self.history.creation_folder, job.folder);
                        let action = (job.info.kind == JobKind::Run).then_some(label.as_str());
                        let result = self.transact_with_label(action, None, apply);
                        self.history.creation_folder = folder;
                        self.history.set_actor(previous);
                        match result {
                            Ok(message) => JobEnd::Done { id, label, message },
                            Err(error) => JobEnd::Failed { id, label, error },
                        }
                    }
                }
            });
        }
        self.workbench_jobs_polled();
        ends
    }

    /// Runs `work` here and now (no thread) and applies its result: the same outcome as
    /// [`spawn_job`](Self::spawn_job) followed by [`poll_jobs`](Self::poll_jobs).
    pub fn run_blocking(
        &mut self,
        work: impl FnOnce(&Project, &Progress) -> OpResult<Apply>,
    ) -> OpResult<String> {
        let apply = work(&self.project, &Progress::new())?;
        self.transact_with_label(None, None, apply)
    }

    /// Imports a data file as a job: the file is read on a thread, the workbook is added
    /// when it is done (one undo step). Same result as [`Session::import_file_with`].
    pub fn spawn_import(
        &mut self,
        path: std::path::PathBuf,
        options: novaplot_io::CsvOptions,
        plot: bool,
    ) -> JobId {
        let file = path
            .file_name()
            .map_or_else(String::new, |f| f.to_string_lossy().into_owned());
        self.spawn_job(format!("Import {file}"), JobKind::Run, &[], move |_, p| {
            import_work(path, &options, plot, p)
        })
    }
}

/// The work of an import: read the file (the readers report how far they are and stop when
/// the job is cancelled) and return how to add it.
pub(crate) fn import_work(
    path: std::path::PathBuf,
    options: &novaplot_io::CsvOptions,
    plot: bool,
    progress: &Progress,
) -> OpResult<Apply> {
    progress.set_text("Reading");
    let tables = novaplot_io::import_all_progress(&path, options, &mut |f| {
        progress.set(f);
        !progress.is_cancelled()
    })
    .map_err(|e| match e {
        novaplot_io::IoError::Cancelled => CANCELLED.to_owned(),
        e => e.to_string(),
    })?;
    progress.check()?;
    progress.set(1.0);
    Ok(Box::new(move |s: &mut Session| {
        s.insert_imported(&path, tables, plot)
            .map(|(_, _, msg)| msg)
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn wait(s: &mut Session) -> Vec<JobEnd> {
        let start = Instant::now();
        loop {
            let ends = s.poll_jobs();
            if !ends.is_empty() || start.elapsed() > Duration::from_secs(20) {
                return ends;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn add_column(label: &'static str) -> impl FnOnce(&Project, &Progress) -> OpResult<Apply> {
        move |p: &Project, progress: &Progress| {
            let n = p.workbooks[0].columns.len();
            progress.set(0.5);
            Ok(Box::new(move |s: &mut Session| {
                s.transact(label, None, |s| {
                    s.project.workbooks[0]
                        .columns
                        .push(novaplot_data::Column::from_f64(vec![n as f64]));
                    Ok(format!("Added column {}.", n + 1))
                })
            }) as Apply)
        }
    }

    /// A job's result is applied as one undo step; the same work blocking gives the same.
    #[test]
    fn results_are_applied_as_one_step() {
        let mut s = Session::new(Project::demo());
        let submitter = crate::HistoryActor::Mcp { id: 8 };
        s.history.set_actor(submitter.clone());
        let id = s.spawn_job("Add", JobKind::Run, &[], add_column("Add"));
        let window = crate::HistoryActor::Window { id: 3 };
        s.history.set_actor(window.clone());
        assert!(s.jobs.busy());
        let ends = wait(&mut s);
        assert_eq!(
            ends,
            [JobEnd::Done {
                id,
                label: "Add".into(),
                message: "Added column 5.".into()
            }]
        );
        assert!(!s.jobs.busy());
        assert_eq!(s.history.undo_label(), Some("Add"));
        assert_eq!(
            s.history.entries().last().unwrap().actor,
            crate::HistoryActor::Job {
                id,
                initiator: Box::new(submitter)
            }
        );
        assert_eq!(s.history.actor(), &window);
        let mut b = Session::new(Project::demo());
        assert_eq!(
            b.run_blocking(add_column("Add")).unwrap(),
            "Added column 5."
        );
        assert_eq!(b.project, s.project);
    }

    /// A cancelled job leaves no trace; a job whose input changed is not applied.
    #[test]
    fn cancelled_and_stale_jobs_change_nothing() {
        let mut s = Session::new(Project::demo());
        let before = s.project.clone();
        let (go_tx, go_rx) = std::sync::mpsc::channel::<()>();
        let id = s.spawn_job("Slow", JobKind::Run, &[], move |p, progress| {
            let _ = go_rx.recv();
            progress.check()?;
            add_column("Slow")(p, progress)
        });
        s.jobs.cancel(id);
        go_tx.send(()).unwrap();
        assert!(matches!(wait(&mut s)[..], [JobEnd::Cancelled { .. }]));
        assert_eq!(s.project, before);
        assert_eq!(s.history.undo_len(), 0);

        let sheet = s.project.workbooks[0].doc.id;
        let (go_tx, go_rx) = std::sync::mpsc::channel::<()>();
        s.spawn_job(
            "Uses the sheet",
            JobKind::Run,
            &[sheet],
            move |p, progress| {
                let _ = go_rx.recv();
                add_column("Late")(p, progress)
            },
        );
        s.rename_workbook(0, "Other").unwrap();
        go_tx.send(()).unwrap();
        assert!(matches!(wait(&mut s)[..], [JobEnd::Stale { .. }]));
        assert_eq!(
            s.project.workbooks[0].columns.len(),
            before.workbooks[0].columns.len()
        );
    }

    /// Folder paths can be reused after deletion while a worker still holds its result.
    #[test]
    fn a_recreated_destination_does_not_receive_a_pending_result() {
        let mut s = Session::new(Project::demo());
        s.new_folder("", "Runs").unwrap();
        s.set_creation_folder("Runs");
        let (go, wait_for_release) = channel();
        s.spawn_job("Import", JobKind::Run, &[], move |_, _| {
            wait_for_release.recv().unwrap();
            Ok(Box::new(|_| panic!("applied to a different folder")))
        });
        s.delete_folder("Runs").unwrap();
        s.execute("edit.undo").unwrap();
        let generation = s.history.generation();
        go.send(()).unwrap();
        assert!(matches!(wait(&mut s)[..], [JobEnd::Stale { .. }]));
        assert_eq!(s.history.generation(), generation);
        assert_eq!(s.history.redo_len(), 1);
    }

    /// A new preview of the same owner cancels the old one; progress is reported.
    #[test]
    fn previews_replace_each_other_and_progress_is_seen() {
        let mut s = Session::new(Project::demo());
        let (go_tx, go_rx) = std::sync::mpsc::channel::<()>();
        let first = s.spawn_job(
            "Preview",
            JobKind::Preview("smooth".into()),
            &[],
            move |p, progress| {
                let _ = go_rx.recv();
                progress.check()?;
                add_column("P")(p, progress)
            },
        );
        let info = s.jobs.running();
        assert_eq!(info[0].progress.fraction(), None);
        s.spawn_job(
            "Preview",
            JobKind::Preview("smooth".into()),
            &[],
            add_column("P2"),
        );
        assert!(info[0].progress.is_cancelled());
        assert!(!s.jobs.busy(), "previews do not hold up quitting");
        go_tx.send(()).unwrap();
        let mut ends = Vec::new();
        while ends.len() < 2 {
            ends.extend(wait(&mut s));
        }
        assert!(ends.contains(&JobEnd::Cancelled {
            id: first,
            label: "Preview".into()
        }));
        assert_eq!(s.history.undo_label(), Some("P2"));
    }

    /// A background ARIMA run keeps the same sheets, linked graphs and record as the
    /// blocking statistics command. Cancelling a parameter change keeps that result intact.
    #[test]
    fn arima_job_matches_blocking_and_cancelled_rerun_keeps_result() {
        use crate::operations::{Inputs, operation};
        let mut s = Session::new(Project::empty());
        let b = s.add_example_data("arima-forecast").unwrap();
        let mut blocking = Session::new(s.project.clone());
        let inputs = Inputs {
            sheet: s.project.workbooks[b].doc.id,
            columns: vec!["B".into()],
            ..Default::default()
        };
        let op = "timeseries.arima";
        let options = operation(op).unwrap().default_options();
        let spec = blocking.test_spec_of(op, &inputs, &options).unwrap();
        blocking.run_test(&spec).unwrap();
        let steps = s.history.undo_len();
        s.spawn_analysis(op, inputs.clone(), options.clone(), None, |_, _| {})
            .unwrap();
        let ends = wait(&mut s);
        assert!(matches!(ends.as_slice(), [JobEnd::Done { .. }]), "{ends:?}");
        assert_eq!(s.project, blocking.project);
        assert_eq!(s.history.undo_len(), steps + 1);

        let mut revised = options;
        revised["horizon"] = 4.into();
        let id = s
            .spawn_analysis(op, inputs, revised, Some(0), |_, _| {
                panic!("cancelled run applied")
            })
            .unwrap();
        s.jobs.cancel(id);
        assert!(matches!(wait(&mut s)[..], [JobEnd::Cancelled { .. }]));
        assert_eq!(s.project, blocking.project);
        assert_eq!(s.history.undo_len(), steps + 1);
    }

    /// Cancellation after rendering and before poll preserves existing files and removes staging.
    #[test]
    fn cancelled_batch_does_not_publish_rendered_graphs() {
        use crate::{ExportFormat, ExportSize};
        let dir =
            std::env::temp_dir().join(format!("novaplot-cancel-export-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let first = dir.join("1.svg");
        std::fs::write(&first, "original").unwrap();
        let mut s = Session::new(Project::demo());
        let id = s.spawn_export_all(
            vec![0, 0],
            dir.clone(),
            ExportFormat::Svg,
            ExportSize::Page,
            "{n}".into(),
        );
        let progress = s.jobs.running()[0].progress.clone();
        let start = Instant::now();
        while progress.fraction() != Some(1.0) {
            assert!(start.elapsed() < Duration::from_secs(20));
            std::thread::sleep(Duration::from_millis(1));
        }
        s.jobs.cancel(id);
        assert!(matches!(wait(&mut s)[..], [JobEnd::Cancelled { .. }]));
        assert_eq!(std::fs::read_to_string(first).unwrap(), "original");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        assert_eq!(s.history.undo_len(), 0);
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// An import as a job gives the same workbook as the blocking import.
    #[test]
    fn import_runs_as_a_job() {
        let dir = std::env::temp_dir().join(format!("novaplot-job-import-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("data.csv");
        std::fs::write(&path, "t,v\n1,2\n3,4\n").unwrap();
        let mut s = Session::new(Project::empty());
        s.spawn_import(path.clone(), novaplot_io::CsvOptions::default(), false);
        let ends = wait(&mut s);
        assert!(
            matches!(&ends[..], [JobEnd::Done { message, .. }] if message.starts_with("Imported data.csv")),
            "{ends:?}"
        );
        let mut b = Session::new(Project::empty());
        b.import_file(&path, false).unwrap();
        assert_eq!(s.project, b.project);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A long import shows how far it is, and Cancel stops it before the end without a trace.
    #[test]
    fn import_job_reports_progress_and_cancels() {
        use std::fmt::Write;
        let dir = std::env::temp_dir().join(format!("novaplot-job-cancel-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("big.csv");
        let mut text = String::from("t,a,b\n");
        for i in 0..1_000_000 {
            let _ = writeln!(text, "{i},{},{}", i as f64 * 0.25, i % 97);
        }
        std::fs::write(&path, text).unwrap();
        let mut s = Session::new(Project::demo());
        let before = s.project.clone();
        let id = s.spawn_import(path, novaplot_io::CsvOptions::default(), false);
        let progress = s.jobs.running()[0].progress.clone();
        let start = Instant::now();
        loop {
            match progress.fraction() {
                Some(f) if f > 0.0 && f < 1.0 => break,
                Some(f) if f >= 1.0 => panic!("the import ended before a fraction below 1"),
                _ => {}
            }
            assert!(
                start.elapsed() < Duration::from_secs(60),
                "no progress seen"
            );
            std::thread::sleep(Duration::from_millis(1));
        }
        s.jobs.cancel(id);
        let ends = wait(&mut s);
        assert_eq!(
            ends,
            [JobEnd::Cancelled {
                id,
                label: "Import big.csv".into()
            }]
        );
        assert!(
            progress.fraction().unwrap() < 1.0,
            "the reader stopped before the end"
        );
        assert_eq!(s.project, before);
        assert_eq!(s.history.undo_len(), 0);
        let _ = std::fs::remove_dir_all(dir);
    }
}
