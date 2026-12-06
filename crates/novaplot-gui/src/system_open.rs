//! Handing files and links to the operating system: open a file with its default app, open
//! a web link in the browser, show a file in Finder (or Explorer, or the file manager); the
//! system's file dialog of File › Open.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// The file type filters of File › Open, in the order the dialog lists them: everything
/// Novaplot opens (projects and every importable data file), projects only, data files only,
/// and all files (any delimited text imports, whatever its extension, e.g. `.log`).
pub fn open_filters() -> Vec<(&'static str, Vec<&'static str>)> {
    let projects = novaplot_session::file::OPEN_EXTENSIONS;
    let data = novaplot_io::EXTENSIONS.to_vec();
    let all = projects
        .iter()
        .copied()
        .chain(data.iter().copied())
        .collect();
    vec![
        ("All supported", all),
        ("Novaplot project", projects.to_vec()),
        ("Data files", data),
        ("All files", vec!["*"]),
    ]
}

/// Asks for the files to open with the system's file dialog ([`open_filters`]); empty if
/// the user cancels.
pub fn choose_files_to_open() -> Vec<PathBuf> {
    open_filters()
        .iter()
        .fold(
            rfd::FileDialog::new().set_title("Open"),
            |d, (name, ext)| d.add_filter(*name, ext.as_slice()),
        )
        .pick_files()
        .unwrap_or_default()
}

/// The system's file dialog for one project file (File › Open in new window…).
pub fn choose_project() -> Option<PathBuf> {
    rfd::FileDialog::new()
        .set_title("Open in new window")
        .add_filter("Novaplot project", novaplot_session::file::OPEN_EXTENSIONS)
        .pick_file()
}

/// Starts `cmd` detached, without terminal input or output.
fn spawn(mut cmd: Command, what: &str) -> Result<(), String> {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(drop)
        .map_err(|e| format!("Could not open {what}: {e}"))
}

/// Starts another Novaplot window (its own process) that opens the project `path`. On macOS
/// a new instance of the app bundle (`open -n`), elsewhere this program again.
pub fn open_in_new_window(path: &Path) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| format!("Could not start Novaplot: {e}"))?;
    let bundle = exe
        .ancestors()
        .find(|p| p.extension().is_some_and(|e| e == "app"))
        .filter(|_| cfg!(target_os = "macos"));
    let mut cmd = match bundle {
        Some(app) => {
            let mut c = Command::new("open");
            c.arg("-n").arg(app).arg("--args");
            c
        }
        None => {
            #[cfg_attr(not(unix), allow(unused_mut))] // only changed on Unix
            let mut c = Command::new(&exe);
            #[cfg(unix)]
            {
                use std::os::unix::process::CommandExt;
                // Its own process group: closing this window does not end the new one.
                c.process_group(0);
            }
            c
        }
    };
    cmd.arg(path);
    spawn(cmd, "a new Novaplot window")
}

/// Opens `path` with the system's default app (Finder `open`, `xdg-open`, Windows `start`).
pub fn open_with_default_app(path: &Path) -> Result<(), String> {
    let mut cmd = if cfg!(target_os = "macos") {
        Command::new("open")
    } else if cfg!(windows) {
        let mut c = Command::new("cmd");
        c.args(["/C", "start", ""]);
        c
    } else {
        Command::new("xdg-open")
    };
    cmd.arg(path);
    spawn(cmd, &path.display().to_string())
}

/// Opens the web link `url` in the default browser. On Windows it does not go through
/// `cmd`, which would split the link at `&`.
pub fn open_url(url: &str) -> Result<(), String> {
    let cmd = if cfg!(target_os = "macos") {
        let mut c = Command::new("open");
        c.arg(url);
        c
    } else if cfg!(windows) {
        let mut c = Command::new("rundll32");
        c.args(["url.dll,FileProtocolHandler", url]);
        c
    } else {
        let mut c = Command::new("xdg-open");
        c.arg(url);
        c
    };
    spawn(cmd, "the browser")
}

/// Shows `path` selected in Finder or Explorer; elsewhere opens its folder in the file
/// manager.
pub fn reveal(path: &Path) -> Result<(), String> {
    let cmd = if cfg!(target_os = "macos") {
        let mut c = Command::new("open");
        c.arg("-R").arg(path);
        c
    } else if cfg!(windows) {
        let mut c = Command::new("explorer");
        c.arg(format!("/select,{}", path.display()));
        c
    } else {
        let mut c = Command::new("xdg-open");
        c.arg(path.parent().unwrap_or(path));
        c
    };
    spawn(cmd, &path.display().to_string())
}
