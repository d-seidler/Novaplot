//! Data format importers and exporters.
//!
//! - [`clipboard`]: cell ranges on the clipboard (tab-separated text and HTML tables) from
//!   Excel, LibreOffice Calc, Google Sheets and other spreadsheet and plotting programs.
//! - [`csv`]: delimited text with automatic detection of delimiter, decimal comma, header,
//!   metadata comments and column types.
//! - [`profiles`]: recognises known instrument exports and adds names and units.
//! - [`spreadsheet`]: Excel and OpenDocument workbooks (one table per sheet), XLSX export.
//! - [`office`]: PowerPoint and Word export of pictures, tables as HTML for Office paste.
//! - [`arrow_files`]: Parquet and Arrow IPC / Feather v2 files.
//! - [`json`]: JSON (records, nested records, column-oriented) and NDJSON.
//! - [`matfile`]: MATLAB MAT-files (Level 5, v5 to v7 with compression).
//! - [`netcdf`]: NetCDF classic and 64-bit offset files.
//! - [`hdf5`]: HDF5 files (h5py and others), NetCDF-4 and MAT v7.3 files (read-only).
//! - [`jcamp`]: JCAMP-DX spectra (AFFN and ASDF compressed data, peak tables, link files).
//! - [`spc`]: Thermo Galactic SPC spectra (single and multifile, old and new format).
//! - [`opus`]: Bruker OPUS spectra (`AB`, `ScSm`, `IgSm`, … data blocks).
//! - [`mzml`]: mzML mass spectra and chromatograms.
//! - [`fcs`]: flow cytometry standard (FCS 2.0, 3.0, 3.1) list-mode data.
//! - [`abf`]: Axon ABF2 electrophysiology recordings (gap-free and episodic).
//! - [`xrdml`]: PANalytical XRDML X-ray diffraction scans.
//! - [`ras`]: Rigaku SmartLab RAS_RAW X-ray diffraction scans.
//!
//! CSV and spreadsheet import share the detection of header rows (long names, units,
//! comments) and column types. Use [`import_all`] (or [`import_file`] for the first table)
//! to import any supported file, and [`export_csv`] / [`export_xlsx`] / [`export_parquet`] /
//! [`export_arrow`] / [`export_json`] to write columns.

pub mod abf;
pub mod arrow_files;
pub mod clipboard;
pub mod csv;
pub mod fcs;
mod grid;
pub mod hdf5;
pub mod jcamp;
pub mod json;
pub mod matfile;
pub mod mzml;
pub mod netcdf;
pub mod office;
pub mod opus;
pub mod profiles;
pub mod ras;
pub mod smartlab_asc;
pub mod sniff;
pub mod spc;
pub mod spreadsheet;
mod xml;
pub mod xrdml;

use std::path::{Path, PathBuf};

pub use arrow_files::{ParquetCodec, export_arrow, export_parquet, export_parquet_with};
pub use csv::{
    ColumnType, CsvExportOptions, CsvOptions, Detected, Encoding, Preview, export_csv, preview_csv,
};
pub use json::{JsonLayout, export_json};
use novaplot_data::Column;
pub use office::{OfficeImage, table_to_html, write_docx, write_pptx};
pub use spreadsheet::export_xlsx;

/// Result of an import: data plus everything learned about it.
#[derive(Debug, Clone)]
pub struct Imported {
    /// Suggested workbook name.
    pub name: String,
    /// Columns (first = X).
    pub columns: Vec<Column>,
    /// `key: value` metadata from the file header.
    pub metadata: Vec<(String, String)>,
    /// Things the user should know (dropped values, ragged rows, …).
    pub warnings: Vec<String>,
    /// File the data came from.
    pub source: Option<PathBuf>,
}

/// Import errors.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum IoError {
    /// File could not be read.
    #[error("cannot read {0}: {1}")]
    Io(String, String),
    /// File could not be written (path, reason).
    #[error("cannot write {0}: {1}")]
    Write(String, String),
    /// File content is not understood.
    #[error("{0}")]
    Format(String),
    /// File type is not supported yet (the lower-case extension, empty if there is none):
    /// neither the extension nor the content names a format.
    #[error(
        "unsupported file type {}: the content was not recognised as delimited text either; supported:.csv, .tsv, .txt, .dat, .asc, .xlsx, .xlsm, .xls, .ods, .parquet, .arrow, .feather, .json, .jsonl, .mat, .nc, .h5, .hdf5, .he5, .jdx, .dx, .jcamp, .spc, .mzml, .fcs, .abf, .xrdml, .ras, Bruker OPUS (.0, .1, …)",
        describe_extension(.0)
    )]
    Unsupported(String),
    /// The progress callback ([`Report`]) asked the reader to stop.
    #[error("Cancelled.")]
    Cancelled,
}

/// Progress callback of the readers: called now and then with the fraction of the file read
/// so far (0 to 1); returns `false` to stop the import with [`IoError::Cancelled`].
pub type Report<'a> = &'a mut dyn FnMut(f32) -> bool;

/// Bytes between two progress reports while a file is read ([`read_bytes`]).
const REPORT_BYTES: u64 = 64 * 1024;

/// Most bytes a reader inflates from compressed data (zip parts of a workbook, compressed
/// MAT-file elements): more is refused as a decompression bomb.
pub const MAX_INFLATED: u64 = 1 << 30;

/// Runs a reader built on a third-party library and turns a panic in it (some panic on
/// damaged files instead of returning an error) into [`IoError::Format`].
pub(crate) fn catch_panic<T>(
    what: &str,
    read: impl FnOnce() -> Result<T, IoError>,
) -> Result<T, IoError> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(read)).unwrap_or_else(|_| {
        Err(IoError::Format(format!(
            "The {what} file is damaged and cannot be read."
        )))
    })
}

/// Reports `fraction`; [`IoError::Cancelled`] if the callback says stop.
pub(crate) fn step(report: Report<'_>, fraction: f32) -> Result<(), IoError> {
    if report(fraction) {
        Ok(())
    } else {
        Err(IoError::Cancelled)
    }
}

/// A callback that passes the fractions of the part `from..to` of the whole on to `report`.
pub(crate) fn part<'a>(report: Report<'a>, from: f32, to: f32) -> impl FnMut(f32) -> bool + 'a {
    move |f| report(from + (to - from) * f.clamp(0.0, 1.0))
}

/// The bytes of a file, read in blocks of [`REPORT_BYTES`] with a report after each.
pub(crate) fn read_bytes(path: &Path, report: Report<'_>) -> Result<Vec<u8>, IoError> {
    use std::io::Read;
    let io_err = |e: std::io::Error| IoError::Io(path.display().to_string(), e.to_string());
    let mut file = std::fs::File::open(path).map_err(io_err)?;
    let size = file.metadata().map_or(0, |m| m.len());
    let mut bytes = Vec::with_capacity(usize::try_from(size).unwrap_or(0).saturating_add(1));
    loop {
        let got = (&mut file)
            .take(REPORT_BYTES)
            .read_to_end(&mut bytes)
            .map_err(io_err)?;
        if got == 0 {
            return Ok(bytes);
        }
        step(report, bytes.len() as f32 / size.max(1) as f32)?;
    }
}

/// `'.ext'` for an extension, or words for a file without one (for [`IoError::Unsupported`]).
fn describe_extension(ext: &str) -> String {
    if ext.is_empty() {
        "(the file name has no extension)".to_owned()
    } else {
        format!("'.{ext}'")
    }
}

/// File extensions (lower case) [`import_all`] and [`import_file`] accept. Bruker OPUS files
/// with the numeric extensions `.0` … `.999` are accepted too (see [`is_opus_extension`]);
/// [`accepts_path`] checks both.
pub const EXTENSIONS: &[&str] = &[
    "csv", "tsv", "txt", "dat", "asc", "xlsx", "xlsm", "xls", "ods", "parquet", "arrow", "feather",
    "ipc", "json", "jsonl", "ndjson", "mat", "nc", "cdf", "h5", "hdf5", "he5", "jdx", "dx",
    "jcamp", "spc", "mzml", "fcs", "abf", "xrdml", "ras",
];

/// Whether [`import_all`] would try to read `path` by its extension: one of [`EXTENSIONS`]
/// (any case) or a numeric Bruker OPUS extension (`.0`, `.1`, …). For file dialogs, whose
/// static extension filters cannot express the OPUS names.
pub fn accepts_path(path: &Path) -> bool {
    let ext = extension(path);
    EXTENSIONS.contains(&ext.as_str()) || is_opus_extension(&ext)
}

/// Extensions read by [`spreadsheet::read_spreadsheet`].
const SPREADSHEET_EXTENSIONS: &[&str] = &["xlsx", "xlsm", "xls", "ods"];

/// Extensions of binary and JSON formats, which are neither spreadsheets nor delimited text.
const OTHER_EXTENSIONS: &[&str] = &[
    "parquet", "arrow", "feather", "ipc", "json", "jsonl", "ndjson", "mat", "nc", "cdf", "h5",
    "hdf5", "he5", "jdx", "dx", "jcamp", "spc", "mzml", "fcs", "abf", "xrdml", "ras",
];

/// Whether `ext` is a Bruker OPUS extension: a number from 0 to 999 (`spectrum.0`).
pub fn is_opus_extension(ext: &str) -> bool {
    (1..=3).contains(&ext.len()) && ext.bytes().all(|b| b.is_ascii_digit())
}

/// Sets short names (`A`, `B`, …) and roles (first X, the rest Y) of imported columns.
pub(crate) fn label_columns(columns: &mut [Column]) {
    for (k, c) in columns.iter_mut().enumerate() {
        c.meta.short_name = csv::short_name(k);
        c.meta.role = if k == 0 {
            novaplot_data::ColumnRole::X
        } else {
            novaplot_data::ColumnRole::Y
        };
    }
}

/// Imports a file, choosing the reader by extension.
///
/// Delimited text gives one item (with instrument profiles applied); spreadsheets give one
/// item per non-empty sheet, named `"<file stem>"` for a single sheet and
/// `"<file stem> - <sheet>"` otherwise. Parquet, Arrow IPC / Feather and JSON give one
/// item; MAT-files one item per group of variables of equal length ([`matfile::read_mat`]);
/// NetCDF files one item per dimension set and per 2-D variable (see
/// [`netcdf`]); HDF5, NetCDF-4 and MAT v7.3 files one item per group and per 2-D dataset
/// plus a contents item ([`hdf5`]); JCAMP-DX, SPC and OPUS files one item per spectrum or peak table (see
/// [`jcamp`], [`spc`], [`opus`]); mzML an index plus spectra and chromatograms ([`mzml`]),
/// FCS one item ([`fcs`]), ABF one per sweep ([`abf`]), XRDML one per scan ([`xrdml`]),
/// Rigaku SmartLab RAS and ASCII `.asc` one per scan block ([`ras`], [`smartlab_asc`]; or one
/// matrix table, see [`csv::CsvOptions::ras_layout`]).
///
/// Files with any other extension or none (`.log`, `.out`, OPUS `.0`, …) are read by their
/// content: OPUS, HDF5, Parquet, Arrow, workbooks and RAS by their signature, delimited text
/// when [`sniff::sniff_text`] recognises it; anything else is [`IoError::Unsupported`].
pub fn import_all(path: &Path) -> Result<Vec<Imported>, IoError> {
    import_all_with(path, &csv::CsvOptions::default())
}

/// [`import_all`] with `options` for delimited text; other formats ignore them.
pub fn import_all_with(path: &Path, options: &csv::CsvOptions) -> Result<Vec<Imported>, IoError> {
    import_all_progress(path, options, &mut |_| true)
}

/// [`import_all_with`] that reports how much of the file is read to `report` (0 first, 1
/// when done) and stops with [`IoError::Cancelled`] as soon as `report` returns `false`.
///
/// Delimited text reports every 64 KiB read and every 10 000 rows parsed, spreadsheets per
/// sheet and per 10 000 rows, HDF5 and NetCDF files per dataset or variable, Parquet and
/// Arrow files per record batch; the other formats only at the start and the end.
pub fn import_all_progress(
    path: &Path,
    options: &csv::CsvOptions,
    report: Report<'_>,
) -> Result<Vec<Imported>, IoError> {
    step(report, 0.0)?;
    let tables = read_any(path, options, report)?;
    step(report, 1.0)?;
    Ok(tables)
}

/// The reader for `path` chosen by its extension (see [`import_all`]).
fn read_any(
    path: &Path,
    options: &csv::CsvOptions,
    report: Report<'_>,
) -> Result<Vec<Imported>, IoError> {
    let ext = extension(path);
    if !EXTENSIONS.contains(&ext.as_str()) {
        return read_by_content(path, ext, options, report);
    }
    if SPREADSHEET_EXTENSIONS.contains(&ext.as_str()) {
        return spreadsheet::read_spreadsheet_progress(path, report);
    }
    match ext.as_str() {
        "parquet" => return Ok(vec![arrow_files::read_parquet_progress(path, report)?]),
        "arrow" | "feather" | "ipc" => {
            return Ok(vec![arrow_files::read_arrow_progress(path, report)?]);
        }
        "json" | "jsonl" | "ndjson" => return Ok(vec![json::read_json(path)?]),
        "mat" if file_is_hdf5(path) => return hdf5::read_hdf5_progress(path, report),
        "mat" => return matfile::read_mat(path),
        "nc" | "cdf" => return netcdf::read_netcdf_progress(path, report),
        "h5" | "hdf5" | "he5" => return hdf5::read_hdf5_progress(path, report),
        "jdx" | "dx" | "jcamp" => return jcamp::read_jcamp(path),
        "spc" => return spc::read_spc(path),
        "mzml" => return mzml::read_mzml(path),
        "fcs" => return fcs::read_fcs(path),
        "abf" => return abf::read_abf(path),
        "xrdml" => return xrdml::read_xrdml(path),
        "ras" => return ras::read_ras_with(path, options.ras_layout),
        _ => {}
    }
    if ras::is_ras_file(path) {
        return ras::read_ras_with(path, options.ras_layout);
    }
    if smartlab_asc::is_asc_file(path) {
        return smartlab_asc::read_asc(path, options.ras_layout);
    }
    read_delimited(path, options, report)
}

/// Reads delimited text (with instrument profiles applied); the profile name is the
/// `format` metadata entry.
fn read_delimited(
    path: &Path,
    options: &csv::CsvOptions,
    report: Report<'_>,
) -> Result<Vec<Imported>, IoError> {
    let mut imp = csv::read_csv_file_progress(path, options, report)?;
    if let Some(p) = profiles::apply(&mut imp) {
        imp.metadata.insert(0, ("format".into(), p.into()));
    }
    Ok(vec![imp])
}

/// What the head of a file whose extension names no format (see [`Content::of`]) holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Content {
    Opus,
    Hdf5,
    Parquet,
    Arrow,
    /// A zip archive: maybe an XLSX or ODS workbook.
    Zip,
    /// An OLE2 compound file: maybe an XLS workbook.
    Ole,
    /// Rigaku SmartLab RAS_RAW (`*RAS_DATA_START`).
    Ras,
    /// Rigaku SmartLab ASCII (`*KEY = value` header).
    SmartLabAsc,
    /// Delimited text ([`sniff::sniff_text`]).
    Text,
    Unknown,
}

impl Content {
    /// The content of the file whose first bytes are `head`: binary signatures first, then
    /// delimited text.
    fn of(head: &[u8]) -> Content {
        if opus::is_opus(head) {
            Content::Opus
        } else if is_hdf5(head) {
            Content::Hdf5
        } else if head.starts_with(b"PAR1") {
            Content::Parquet
        } else if head.starts_with(b"ARROW1") {
            Content::Arrow
        } else if head.starts_with(b"PK\x03\x04") {
            Content::Zip
        } else if head.starts_with(&[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1]) {
            Content::Ole
        } else if ras::is_ras(head) {
            Content::Ras
        } else if smartlab_asc::is_asc(head) {
            Content::SmartLabAsc
        } else if sniff::sniff_text(head) {
            Content::Text
        } else {
            Content::Unknown
        }
    }

    /// The content of the file at `path` ([`Content::Unknown`] if it cannot be read).
    fn of_file(path: &Path) -> Content {
        let mut head = Vec::new();
        let read = std::fs::File::open(path).and_then(|f| {
            std::io::Read::read_to_end(
                &mut std::io::Read::take(f, sniff::HEAD_BYTES as u64),
                &mut head,
            )
        });
        if read.is_ok() {
            Content::of(&head)
        } else {
            Content::Unknown
        }
    }
}

/// The reader for a file whose extension is not one of [`EXTENSIONS`] (no extension, `.log`,
/// `.out`, a numeric OPUS extension, …), chosen by its content. Delimited text gets the
/// metadata entry `format: delimited text (detected from content)` unless an instrument
/// profile names the format.
fn read_by_content(
    path: &Path,
    ext: String,
    options: &csv::CsvOptions,
    report: Report<'_>,
) -> Result<Vec<Imported>, IoError> {
    match Content::of_file(path) {
        Content::Opus => opus::read_opus(path),
        Content::Hdf5 => hdf5::read_hdf5_progress(path, report),
        Content::Parquet => Ok(vec![arrow_files::read_parquet_progress(path, report)?]),
        Content::Arrow => Ok(vec![arrow_files::read_arrow_progress(path, report)?]),
        Content::Zip | Content::Ole => match spreadsheet::read_spreadsheet_progress(path, report) {
            Err(IoError::Format(_)) => Err(IoError::Unsupported(ext)),
            r => r,
        },
        Content::Ras => ras::read_ras_with(path, options.ras_layout),
        Content::SmartLabAsc => smartlab_asc::read_asc(path, options.ras_layout),
        Content::Text => {
            let mut tables = read_delimited(path, options, report)?;
            for t in &mut tables {
                if !t.metadata.iter().any(|(k, _)| k == "format") {
                    t.metadata.insert(
                        0,
                        (
                            "format".into(),
                            "delimited text (detected from content)".into(),
                        ),
                    );
                }
            }
            Ok(tables)
        }
        Content::Unknown => Err(IoError::Unsupported(ext)),
    }
}

/// Whether `bytes` is an HDF5 file (MAT v7.3, NetCDF-4): the HDF5 signature at offset 0,
/// 512, 1024, 2048, … (a user block may precede it).
fn is_hdf5(bytes: &[u8]) -> bool {
    const SIGNATURE: &[u8] = b"\x89HDF\r\n\x1a\n";
    std::iter::successors(Some(0usize), |&o| Some(if o == 0 { 512 } else { o * 2 }))
        .take_while(|&o| o + SIGNATURE.len() <= bytes.len())
        .any(|o| &bytes[o..o + SIGNATURE.len()] == SIGNATURE)
}

/// Whether the file at `path` is an HDF5 file (checks the first 64 KiB, enough for the
/// user blocks of MAT v7.3 files).
fn file_is_hdf5(path: &Path) -> bool {
    let mut head = Vec::new();
    std::fs::File::open(path)
        .and_then(|f| std::io::Read::read_to_end(&mut std::io::Read::take(f, 65_536), &mut head))
        .is_ok()
        && is_hdf5(&head)
}

/// The lower-case extension of `path` (empty if it has none).
fn extension(path: &Path) -> String {
    path.extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

/// Whether [`import_all`] reads `path` as delimited text (the files [`csv::CsvOptions`] and
/// [`csv::preview_csv`] apply to): by the extension, and for extensions that name no format
/// by the head of the file (see [`sniff::sniff_text`]).
pub fn is_delimited_text(path: &Path) -> bool {
    let ext = extension(path);
    if !EXTENSIONS.contains(&ext.as_str()) {
        return Content::of_file(path) == Content::Text;
    }
    !SPREADSHEET_EXTENSIONS.contains(&ext.as_str())
        && !OTHER_EXTENSIONS.contains(&ext.as_str())
        && !ras::is_ras_file(path)
        && !smartlab_asc::is_asc_file(path)
}

/// Imports a file like [`import_all`] and returns its first table (the first non-empty
/// sheet of a spreadsheet).
pub fn import_file(path: &Path) -> Result<Imported, IoError> {
    import_all(path)?
        .into_iter()
        .next()
        .ok_or_else(|| IoError::Format("The file contains no data.".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A temporary directory of its own for test `tag`.
    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("novaplot-io-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// The fractions `import_all_progress` reports for `path`.
    fn fractions(path: &Path) -> (Vec<Imported>, Vec<f32>) {
        let mut seen = Vec::new();
        let tables = import_all_progress(path, &csv::CsvOptions::default(), &mut |f| {
            seen.push(f);
            true
        })
        .unwrap();
        (tables, seen)
    }

    fn assert_rising_to_one(seen: &[f32], min_reports: usize) {
        assert!(seen.len() >= min_reports, "{} reports", seen.len());
        assert_eq!(seen.first(), Some(&0.0));
        assert_eq!(seen.last(), Some(&1.0));
        assert!(
            seen.windows(2).all(|w| w[0] <= w[1]),
            "fractions go back: {seen:?}"
        );
        assert!(seen.iter().all(|f| (0.0..=1.0).contains(f)));
    }

    fn same(a: &[Imported], b: &[Imported]) {
        assert_eq!(a.len(), b.len());
        for (a, b) in a.iter().zip(b) {
            assert_eq!(a.name, b.name);
            assert_eq!(a.columns, b.columns);
            assert_eq!(a.metadata, b.metadata);
            assert_eq!(a.warnings, b.warnings);
            assert_eq!(a.source, b.source);
        }
    }

    /// A large CSV file: the fractions rise to 1, a callback that says stop gives
    /// `Cancelled`, and the result is that of the reader without progress.
    #[test]
    fn csv_reports_progress_and_stops() {
        use std::fmt::Write;
        let dir = temp_dir("progress-csv");
        let path = dir.join("big.csv");
        let mut text = String::from("# instrument: test\nt,v,label\n");
        for i in 0..200_000 {
            let _ = writeln!(text, "{i},{},x{}", (i as f64).sqrt(), i % 7);
        }
        std::fs::write(&path, &text).unwrap();

        let (tables, seen) = fractions(&path);
        // 64 KiB blocks of the file and 10 000-row blocks of both parse passes.
        assert_rising_to_one(&seen, 40);
        assert_eq!(tables[0].columns[0].len(), 200_000);

        let mut calls_after_stop = 0;
        let mut stopped = false;
        let r = import_all_progress(&path, &csv::CsvOptions::default(), &mut |f| {
            if stopped {
                calls_after_stop += 1;
            }
            stopped |= f >= 0.3;
            !stopped
        });
        assert_eq!(r.unwrap_err(), IoError::Cancelled);
        assert_eq!(IoError::Cancelled.to_string(), "Cancelled.");
        assert!(
            calls_after_stop < 64,
            "{calls_after_stop} reports after stop"
        );

        let with = import_all_with(&path, &csv::CsvOptions::default()).unwrap();
        same(&with, &tables);
        let mut reference = csv::read_csv_str(&text, "big", &csv::CsvOptions::default()).unwrap();
        reference.source = Some(path.clone());
        same(&with, &[reference]);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Parquet reports per record batch and stops between batches.
    #[test]
    fn parquet_reports_per_batch() {
        let dir = temp_dir("progress-parquet");
        let path = dir.join("big.parquet");
        let x: Vec<f64> = (0..300_000).map(f64::from).collect();
        let columns = [Column::from_f64(x.clone()), Column::from_f64(x)];
        export_parquet(&columns, &path).unwrap();
        let (tables, seen) = fractions(&path);
        assert_rising_to_one(&seen, 5);
        same(&tables, &import_all(&path).unwrap());
        let r = import_all_progress(&path, &csv::CsvOptions::default(), &mut |f| f < 0.3);
        assert_eq!(r.unwrap_err(), IoError::Cancelled);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Spreadsheets report per sheet; other readers at the start and the end.
    #[test]
    fn spreadsheets_report_per_sheet() {
        let dir = temp_dir("progress-xlsx");
        let path = dir.join("two.xlsx");
        let a = [
            Column::from_f64(vec![1.0, 2.0]),
            Column::from_f64(vec![3.0, 4.0]),
        ];
        export_xlsx(&[("A", &a[..]), ("B", &a[..])], &path).unwrap();
        let (tables, seen) = fractions(&path);
        assert_eq!(tables.len(), 2);
        assert_rising_to_one(&seen, 4);
        assert!(seen.contains(&0.5), "{seen:?}");
        let r = import_all_progress(&path, &csv::CsvOptions::default(), &mut |f| f < 0.5);
        assert_eq!(r.unwrap_err(), IoError::Cancelled);

        let json = dir.join("d.json");
        std::fs::write(&json, r#"[{"x": 1, "y": 2}, {"x": 2, "y": 3}]"#).unwrap();
        assert_eq!(fractions(&json).1, [0.0, 1.0]);
        let _ = std::fs::remove_dir_all(dir);
    }

    fn value(t: &Imported, col: usize, row: usize) -> f64 {
        t.columns[col].to_f64_vec()[row]
    }

    fn format_of(t: &Imported) -> Option<&str> {
        t.metadata
            .iter()
            .find(|(k, _)| k == "format")
            .map(|(_, v)| v.as_str())
    }

    /// Delimited text with an extension that names no format is read by its content
    /// (issue #1: an instrument `.log`).
    #[test]
    fn text_with_any_extension_is_read_by_content() {
        let dir = temp_dir("sniff");
        let log = dir.join("20261104Nr012Main.log");
        let mut text = String::from(
            "# Instrument log\n# operator: A. Smith\n# Run 12 started at 12:00\n\
             Time;Temperature;Pressure;Valve\n",
        );
        for i in 0..8 {
            text.push_str(&format!("2026-11-04 12:00:0{i};21,{i};1013,25;open\n"));
        }
        std::fs::write(&log, &text).unwrap();
        assert!(is_delimited_text(&log));
        let t = import_file(&log).unwrap();
        assert_eq!(t.columns.len(), 4);
        assert_eq!(t.columns[1].len(), 8);
        assert_eq!(value(&t, 1, 3), 21.3);
        assert_eq!(value(&t, 2, 0), 1013.25);
        assert_eq!(
            format_of(&t),
            Some("delimited text (detected from content)")
        );
        let preview = preview_csv(&log, &CsvOptions::default(), 5).unwrap();
        assert_eq!(preview.imported.columns.len(), 4);
        assert_eq!(preview.imported.columns[1].len(), 5);

        let out = dir.join("result.out");
        std::fs::write(&out, "x\ty\n1\t10\n2\t20\n3\t30\n4\t40\n").unwrap();
        let t = import_file(&out).unwrap();
        assert_eq!((t.columns.len(), t.columns[0].len()), (2, 4));
        assert_eq!(value(&t, 1, 2), 30.0);

        let bare = dir.join("noextension");
        std::fs::write(&bare, "1.5 2.5 3.5\n2.5 3.5 4.5\n3.5 4.5 5.5\n").unwrap();
        assert!(is_delimited_text(&bare));
        let t = import_file(&bare).unwrap();
        assert_eq!((t.columns.len(), t.columns[0].len()), (3, 3));
        assert_eq!(value(&t, 2, 2), 5.5);

        // A numeric extension of a file that is not an OPUS spectrum.
        let numbered = dir.join("scan.001");
        std::fs::write(&numbered, "a,b\n1,2\n3,4\n5,6\n7,8\n").unwrap();
        let t = import_file(&numbered).unwrap();
        assert_eq!((t.columns.len(), t.columns[0].len()), (2, 4));
        assert_eq!(value(&t, 1, 3), 8.0);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Binary files and prose with an unknown extension stay unsupported; binary formats
    /// with a known signature are read whatever their extension.
    #[test]
    fn binary_and_prose_stay_unsupported() {
        let dir = temp_dir("sniff-unsupported");
        let binary = dir.join("image.bin");
        let bytes: Vec<u8> = (0..4096u32).map(|i| (i * 7 % 256) as u8).collect();
        std::fs::write(&binary, &bytes).unwrap();
        assert!(!is_delimited_text(&binary));
        let e = import_file(&binary).unwrap_err();
        assert_eq!(e, IoError::Unsupported("bin".into()));
        assert!(
            e.to_string().starts_with(
                "unsupported file type '.bin': the content was not recognised as delimited text"
            ),
            "{e}"
        );

        let prose = dir.join("readme.log");
        std::fs::write(
            &prose,
            "This file holds notes.\nThe run took 3 hours, \
             and 2 samples broke.\nNothing else happened.\nSee you.\n",
        )
        .unwrap();
        assert!(!is_delimited_text(&prose));
        assert_eq!(
            import_file(&prose).unwrap_err(),
            IoError::Unsupported("log".into())
        );

        let parquet = dir.join("data.export");
        let columns = [Column::from_f64(vec![1.0, 2.0])];
        export_parquet(&columns, &parquet).unwrap();
        assert!(!is_delimited_text(&parquet));
        assert_eq!(import_file(&parquet).unwrap().columns[0].len(), 2);
        let _ = std::fs::remove_dir_all(dir);
    }
}
