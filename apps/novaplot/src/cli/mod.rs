//! Headless commands for projects, graphs, and worksheets.

mod args;
mod info;
mod render;

use std::ffi::OsString;
use std::path::Path;
use std::process::ExitCode;

use novaplot_session::prefs::PrefsStore;
use novaplot_session::{DataFormat, ImportSettings, PlotAfterImport, Project, Session};

use self::args::{Command, Options};

const HELP: &str = "+Usage:
  novaplot [FILE…]            Start the application and open the files
  novaplot render             Export graphs as PDF, SVG, EPS, EMF or PNG
  novaplot export-sheet       Export a worksheet as CSV, XLSX, Parquet or JSON
  novaplot convert            Import data and export a worksheet
  novaplot info               List project contents
  novaplot recalc             Recalculate formulas and recorded analyses and save
  novaplot help COMMAND       Show command usage
  novaplot --version          Print the version
  novaplot --mcp              Run an MCP server over stdio with its own project
      --read-root DIR        Limit reads to DIR (repeatable)
      --write-root DIR       Limit writes to DIR (repeatable)
                             With either flag, access without a root is refused
  novaplot --mcp-attach       Bridge to a Novaplot window, opened on the first tool call

On start, Novaplot registers `novaplot --mcp-attach` with the AI clients it finds (Claude Code,
Claude Desktop, Cursor, Windsurf). Turn this off under Help → AI access.";

enum Error {
    Usage(String),
    Operation(String),
}

impl From<String> for Error {
    fn from(message: String) -> Self {
        Self::Operation(message)
    }
}

type Result<T> = std::result::Result<T, Error>;

/// Whether the first argument selects a headless command.
pub(super) fn recognizes(arg: &str) -> bool {
    matches!(arg, "help" | "--help" | "-h" | "--version") || Command::named(arg).is_some()
}

/// Runs a recognized command and reports errors using the shared notice hints.
pub(super) fn dispatch(first: &str, rest: &[OsString]) -> ExitCode {
    match run(first, rest) {
        Ok(()) => ExitCode::SUCCESS,
        Err(Error::Usage(message)) => {
            eprintln!("novaplot: {message}\nSee novaplot --help.");
            ExitCode::from(2)
        }
        Err(Error::Operation(message)) => {
            eprintln!("novaplot: {message}");
            if let Some(hint) = novaplot_session::notice::hint_for(&message) {
                eprintln!("{hint}");
            }
            ExitCode::FAILURE
        }
    }
}

fn run(first: &str, rest: &[OsString]) -> Result<()> {
    let version = env!("CARGO_PKG_VERSION");
    let command = match first {
        "help" | "--help" | "-h" if rest.is_empty() => {
            println!("Novaplot {version}\n\n{HELP}");
            return Ok(());
        }
        "help" | "--help" | "-h" => {
            let [name] = rest else {
                return Err(Error::Usage("Expected one command after help.".into()));
            };
            let name = name.to_string_lossy();
            let command = Command::named(&name)
                .ok_or_else(|| Error::Usage(format!("Unknown command '{name}'.")))?;
            println!("{}", command.help());
            return Ok(());
        }
        "--version" if rest.is_empty() => {
            println!("Novaplot {version}");
            return Ok(());
        }
        "--version" => return Err(Error::Usage("--version takes no arguments.".into())),
        name => Command::named(name).expect("dispatch recognizes the command"),
    };
    if matches!(rest, [flag] if flag == "--help" || flag == "-h") {
        println!("{}", command.help());
        return Ok(());
    }
    let options = Options::parse(command, rest)?;
    let message = match command {
        Command::Render => render::run(&options)?,
        Command::ExportSheet => export_sheet(&options)?,
        Command::Convert => convert(&options)?,
        Command::Info => info::run(&options)?,
        Command::Recalc => {
            let mut session = open(options.input)?;
            session.recalculate_project()?;
            session.save(options.output)?
        }
    };
    println!("{message}");
    Ok(())
}

fn open(path: &Path) -> Result<Session> {
    let mut session = Session::new(Project::empty());
    session.open_strict(path)?;
    for notice in &session.file_notices {
        eprintln!("novaplot: {notice}");
    }
    Ok(session)
}

fn data_output<'a>(options: &Options<'a>) -> Result<(&'a Path, DataFormat)> {
    let path = options.output.expect("required output checked by parser");
    let format = DataFormat::from_extension(path)
        .ok_or_else(|| Error::Usage("Use a .csv, .xlsx, .parquet or .json output file.".into()))?;
    Ok((path, format))
}

fn export_sheet(options: &Options<'_>) -> Result<String> {
    let (path, format) = data_output(options)?;
    let address = options.sheet.expect("required sheet checked by parser");
    let session = open(options.input)?;
    let project = &session.project;
    let index = project
        .sheet_index(address, None)
        .or_else(|| {
            address
                .match_indices('/')
                .rev()
                .find_map(|(i, _)| project.sheet_index(&address[..i], Some(&address[i + 1..])))
        })
        .ok_or_else(|| format!("No sheet '{address}' in the project."))?;
    Ok(session.export_single_sheet(index, path, format)?)
}

fn convert(options: &Options<'_>) -> Result<String> {
    let (path, format) = data_output(options)?;
    let mut session = Session::new(Project::empty());
    session.prefs = PrefsStore::read_only(&novaplot_gui::recovery::data_dir());
    let settings = session
        .remembered_import_options(options.input)
        .map(ImportSettings::from_json)
        .unwrap_or_default();
    let imported = session.import_files_with(
        &[options.input.to_owned()],
        &|_| settings.csv.clone(),
        &settings.mat,
        PlotAfterImport::None,
        settings.layout,
    )?;
    let sheet = *imported
        .sheets
        .first()
        .ok_or_else(|| "No sheets were imported.".to_owned())?;
    Ok(session.export_single_sheet(sheet, path, format)?)
}
