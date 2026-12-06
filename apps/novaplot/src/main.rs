//! Novaplot desktop binary: thin wrapper around `novaplot-gui`.
//!
//! - `novaplot`: start the application.
//! - `novaplot --mcp [--read-root DIR]… [--write-root DIR]…`: headless MCP server on
//!   stdin/stdout (AI access without a window), optionally confined to those folders.
//! - `novaplot --mcp-attach`: MCP bridge to a Novaplot window (opens Novaplot when needed).
//! - `novaplot --help`: project, graph, and worksheet commands that run without a window.
//!
//! On Windows the binary is a GUI-subsystem program, so starting it opens no console window;
//! with a command-line flag it writes to the terminal it was started from (see
//! [`attach_parent_console`]).

// Without this, Windows opens a console window next to the Novaplot window.
#![cfg_attr(windows, windows_subsystem = "windows")]

mod cli;

#[cfg(target_os = "macos")]
mod macos_open;

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::ExitCode;

/// Usage error: message on stderr, exit code 2.
fn usage_error(msg: &str) -> ExitCode {
    eprintln!("novaplot: {msg}\nSee novaplot --help.");
    ExitCode::from(2)
}

/// The folder limits of `--mcp` from the arguments after it; `None` without any flag.
fn mcp_access(args: &[OsString]) -> Result<Option<novaplot_gui::mcp::FileAccess>, String> {
    let (mut read, mut write) = (Vec::new(), Vec::new());
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let list = match a.to_str() {
            Some("--read-root") => &mut read,
            Some("--write-root") => &mut write,
            _ => {
                return Err(format!(
                    "Unknown argument '{}' for --mcp.",
                    a.to_string_lossy()
                ));
            }
        };
        let dir = it
            .next()
            .ok_or_else(|| format!("{} needs a folder.", a.to_string_lossy()))?;
        list.push(PathBuf::from(dir));
    }
    if read.is_empty() && write.is_empty() {
        return Ok(None);
    }
    novaplot_gui::mcp::FileAccess::new(read, write).map(Some)
}

/// Windows: lets output of the command-line modes (`--help`, errors) reach the terminal
/// Novaplot was started from. A GUI-subsystem program has no console of its own; when it was
/// started without redirected output (typed in cmd or PowerShell), it attaches to the console
/// of its parent. Handles already passed in (pipes of an MCP client, redirection to a file)
/// are kept, so `--mcp` talks over them unchanged. Elsewhere this does nothing.
#[cfg(windows)]
#[allow(unsafe_code)] // Win32 calls without pointers; failures are ignored (no console then).
fn attach_parent_console() {
    use windows_sys::Win32::System::Console::{
        ATTACH_PARENT_PROCESS, AttachConsole, GetStdHandle, STD_OUTPUT_HANDLE,
    };
    // SAFETY: both functions take plain values and only change this process's console.
    unsafe {
        if GetStdHandle(STD_OUTPUT_HANDLE).is_null() {
            AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }
}

/// Does nothing outside Windows: there a program started from a terminal always writes to it.
#[cfg(not(windows))]
fn attach_parent_console() {}

fn main() -> ExitCode {
    if let Err(e) = novaplot_gui::recovery::migrate_data_dir() {
        attach_parent_console();
        eprintln!("Could not copy the existing Novaplot data folder: {e}");
        return ExitCode::FAILURE;
    }
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    let arg = args.first().map(|a| a.to_str().unwrap_or(""));
    if let Some(first) = arg.filter(|a| cli::recognizes(a)) {
        attach_parent_console();
        return cli::dispatch(first, &args[1..]);
    }
    if arg.is_some_and(|a| a.starts_with('-')) {
        attach_parent_console();
    }
    let result = match arg {
        Some("--mcp") => match mcp_access(&args[1..]) {
            Ok(access) => novaplot_gui::mcp::run_stdio(novaplot_gui::Project::demo(), access)
                .map_err(|e| e.to_string()),
            Err(e) => return usage_error(&e),
        },
        Some("--mcp-attach") => {
            if let Some(flag) = args[1..]
                .iter()
                .find(|a| *a == "--read-root" || *a == "--write-root")
            {
                return usage_error(&format!(
                    "{} works only with --mcp (a headless server). With --mcp-attach the Novaplot window opens and saves files itself.",
                    flag.to_string_lossy()
                ));
            }
            novaplot_gui::mcp_bridge::run_attach().map_err(|e| e.to_string())
        }
        Some("--updated-from") if args.get(1).and_then(|v| v.to_str()).is_none() => {
            return usage_error("--updated-from requires the previous version");
        }
        Some(other) if other.starts_with("--") && other != "--updated-from" => {
            return usage_error(&format!("Unknown argument '{other}'."));
        }
        _ => {
            let updated_from =
                (arg == Some("--updated-from")).then(|| args[1].to_string_lossy().into_owned());
            let files = args
                .into_iter()
                .skip(if updated_from.is_some() { 2 } else { 0 })
                .map(Into::into)
                .collect();
            if let Some(path) = std::env::var_os("NOVAPLOT_SCREENSHOT")
                && std::env::var("NOVAPLOT_SCREENSHOT_WINDOW").as_deref() != Ok("1")
            {
                novaplot_gui::NovaplotApp::save_headless_screenshot(
                    path.into(),
                    files,
                    updated_from,
                )
            } else {
                run_window(files, updated_from)
            }
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("novaplot: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run_window(files: Vec<PathBuf>, updated_from: Option<String>) -> Result<(), String> {
    // Files Finder sends (double-click, Open With, Dock) arrive as an Apple Event.
    #[cfg(target_os = "macos")]
    macos_open::install();
    eframe::run_native(
        "Novaplot",
        novaplot_gui::NovaplotApp::native_options(),
        Box::new(|cc| {
            Ok(Box::new(
                novaplot_gui::NovaplotApp::new(cc, files).with_updated_from(updated_from),
            ))
        }),
    )
    .map_err(|e| e.to_string())
}
