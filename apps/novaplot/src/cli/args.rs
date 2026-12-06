use std::ffi::OsString;
use std::path::Path;

use super::{Error, Result};

#[derive(Clone, Copy)]
pub(super) enum Command {
    Render,
    ExportSheet,
    Convert,
    Info,
    Recalc,
}

impl Command {
    pub(super) fn named(name: &str) -> Option<Self> {
        Some(match name {
            "render" => Self::Render,
            "export-sheet" => Self::ExportSheet,
            "convert" => Self::Convert,
            "info" => Self::Info,
            "recalc" => Self::Recalc,
            _ => return None,
        })
    }

    pub(super) fn help(self) -> &'static str {
        match self {
            Self::Render => {
                "+Usage: novaplot render PROJECT [--graph NAME|INDEX]… [-o FILE|DIR]
                      [--format pdf|svg|eps|emf|png] [--dpi N]
                      [--width PT] [--height PT]

Graph indices start at zero. Omit --graph to select all graphs.
One selected graph can be written to a file with a format extension or --format.
Use an existing directory or end a new directory path with a slash.
Without -o, write <graph name>.<ext> files in the current directory.
The format defaults to the output file extension or PDF. PNG defaults to 300 dpi.
If only one dimension is given, preserve the page aspect ratio."
            }
            Self::ExportSheet => {
                "+Usage: novaplot export-sheet PROJECT --sheet WORKBOOK[/SHEET] -o FILE

Export one sheet to .csv, .xlsx, .parquet or .json. The workbook name alone
selects its first sheet."
            }
            Self::Convert => {
                "+Usage: novaplot convert DATA -o FILE

Import with remembered or automatic settings and export the first sheet to
.csv, .xlsx, .parquet or .json."
            }
            Self::Info => {
                "+Usage: novaplot info PROJECT [--json]

List workbooks, sheets, columns, graphs, layers and plots."
            }
            Self::Recalc => {
                "+Usage: novaplot recalc PROJECT [-o OUTPUT.novaplot]

Recalculate formulas and recorded analyses, including manual and frozen
records, and save. Without -o, save over the input project."
            }
        }
    }
}

pub(super) struct Options<'a> {
    pub(super) input: &'a Path,
    pub(super) output: Option<&'a Path>,
    pub(super) graphs: Vec<&'a str>,
    pub(super) format: Option<&'a str>,
    pub(super) dpi: Option<f64>,
    pub(super) width: Option<f64>,
    pub(super) height: Option<f64>,
    pub(super) sheet: Option<&'a str>,
    pub(super) json: bool,
}

impl<'a> Options<'a> {
    pub(super) fn parse(command: Command, args: &'a [OsString]) -> Result<Self> {
        let mut options = Self {
            input: Path::new(""),
            output: None,
            graphs: Vec::new(),
            format: None,
            dpi: None,
            width: None,
            height: None,
            sheet: None,
            json: false,
        };
        let mut input = None;
        let mut args = args.iter();
        let mut positional = false;
        while let Some(arg) = args.next() {
            if positional || !is_flag(arg) {
                if input.replace(Path::new(arg)).is_some() {
                    return Err(Error::Usage("Expected one input file.".into()));
                }
                continue;
            }
            let flag = arg.to_str().unwrap_or_default();
            let mut value = || {
                args.next()
                    .filter(|value| !value.is_empty() && !is_flag(value))
                    .ok_or_else(|| Error::Usage(format!("{flag} needs a value.")))
            };
            let mut name = || {
                value()?
                    .to_str()
                    .ok_or_else(|| Error::Usage(format!("{flag} needs a Unicode value.")))
            };
            let mut positive_number = || {
                name()?
                    .parse::<f64>()
                    .ok()
                    .filter(|n| n.is_finite() && *n > 0.0)
                    .ok_or_else(|| Error::Usage(format!("{flag} needs a positive number.")))
            };
            match (command, flag) {
                (_, "--") => positional = true,
                (
                    Command::Render | Command::ExportSheet | Command::Convert | Command::Recalc,
                    "-o",
                ) => {
                    set_once(&mut options.output, Path::new(value()?), flag)?;
                }
                (Command::Render, "--graph") => options.graphs.push(name()?),
                (Command::Render, "--format") => set_once(&mut options.format, name()?, flag)?,
                (Command::Render, "--dpi") => {
                    set_once(&mut options.dpi, positive_number()?, flag)?;
                }
                (Command::Render, "--width") => {
                    set_once(&mut options.width, positive_number()?, flag)?;
                }
                (Command::Render, "--height") => {
                    set_once(&mut options.height, positive_number()?, flag)?;
                }
                (Command::ExportSheet, "--sheet") => set_once(&mut options.sheet, name()?, flag)?,
                (Command::Info, "--json") if !options.json => options.json = true,
                _ => {
                    return Err(Error::Usage(format!(
                        "Unexpected argument '{}'.",
                        arg.to_string_lossy()
                    )));
                }
            }
        }
        options.input = input
            .filter(|path| !path.as_os_str().is_empty())
            .ok_or_else(|| Error::Usage("An input file is required.".into()))?;
        if matches!(command, Command::ExportSheet | Command::Convert) && options.output.is_none() {
            return Err(Error::Usage("-o is required.".into()));
        }
        if matches!(command, Command::ExportSheet) && options.sheet.is_none() {
            return Err(Error::Usage("--sheet is required.".into()));
        }
        Ok(options)
    }
}

fn is_flag(arg: &OsString) -> bool {
    arg.as_encoded_bytes().starts_with(b"-") && arg != "-"
}

fn set_once<T>(slot: &mut Option<T>, value: T, flag: &str) -> Result<()> {
    if slot.replace(value).is_some() {
        return Err(Error::Usage(format!("{flag} can only be given once.")));
    }
    Ok(())
}
