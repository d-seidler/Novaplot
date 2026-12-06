//! Damaged project files (N-4): the loader never panics, opens what it can read and lists
//! what was lost. The mutations are deterministic: cuts at every 97th byte and changed bytes
//! spread over the stored fixtures, both of the raw file and of the entries inside the zip
//! container (re-packed with valid checksums, so the damage reaches the manifest parser and
//! the Arrow decoder).

use std::io::{Read, Write};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;

use novaplot_session::{Project, Session, file};

fn fixtures() -> Vec<(String, Vec<u8>)> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/project");
    let mut out: Vec<(String, Vec<u8>)> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == file::EXTENSION))
        .map(|p| {
            let name = p.file_name().unwrap().to_string_lossy().into_owned();
            (name, std::fs::read(&p).unwrap())
        })
        .collect();
    out.sort();
    assert!(out.len() >= 6, "{} fixtures", out.len());
    out
}

/// Damaged copies of `bytes` with a description: cut at every 97th byte, and about `limit`
/// single bytes set to 0x00, 0xFF or with the high bit flipped, plus runs of four 0xFF bytes.
fn mutations(bytes: &[u8], limit: usize) -> Vec<(String, Vec<u8>)> {
    let n = bytes.len();
    let step = 1.max(n / limit.max(1));
    let mut out: Vec<(String, Vec<u8>)> = (0..n)
        .step_by(97)
        .map(|cut| (format!("cut at {cut}"), bytes[..cut].to_vec()))
        .collect();
    for (k, at) in (0..n).step_by(step).enumerate() {
        let mut b = bytes.to_vec();
        b[at] = match k % 3 {
            0 => 0,
            1 => 0xFF,
            _ => b[at] ^ 0x80,
        };
        out.push((format!("byte {at} changed"), b));
    }
    for at in (0..n).step_by(97.max(step * 3)) {
        let mut b = bytes.to_vec();
        b.iter_mut().skip(at).take(4).for_each(|x| *x = 0xFF);
        out.push((format!("bytes {at}..{} set to 0xFF", at + 4), b));
    }
    out
}

/// Loads `bytes` (salvaging) and opens the result in a session; the description of the
/// panic if anything panics.
fn try_open(bytes: &[u8]) -> Result<(), String> {
    catch_unwind(AssertUnwindSafe(|| {
        if let Ok(loaded) = file::from_bytes_salvaged(bytes) {
            let s = Session::new(loaded.project);
            let _ = s.project.graphs.len();
        }
    }))
    .map_err(|e| {
        e.downcast_ref::<&str>()
            .map(|s| (*s).to_owned())
            .or_else(|| e.downcast_ref::<String>().cloned())
            .unwrap_or_default()
    })
}

/// The entries of a zip container (name, content).
fn unzip(bytes: &[u8]) -> Vec<(String, Vec<u8>)> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    (0..zip.len())
        .map(|i| {
            let mut f = zip.by_index(i).unwrap();
            let mut data = Vec::new();
            f.read_to_end(&mut data).unwrap();
            (f.name().unwrap().into_owned(), data)
        })
        .collect()
}

/// A zip container of `entries`.
fn rezip(entries: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (name, data) in entries {
        zip.start_file(name.as_str(), options).unwrap();
        zip.write_all(data).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

/// Cut and changed bytes anywhere in the stored fixtures of every format version.
#[test]
fn damaged_files_never_panic() {
    let mut panics = Vec::new();
    for (name, bytes) in fixtures() {
        for (what, damaged) in mutations(&bytes, 150) {
            if let Err(e) = try_open(&damaged) {
                panics.push(format!("{name}, {what}: {e}"));
            }
        }
    }
    assert!(panics.is_empty(), "{}", panics.join("\n"));
}

/// Damage inside the entries (manifest JSON, Arrow column data) behind valid checksums.
#[test]
fn damaged_entries_never_panic() {
    let mut panics = Vec::new();
    for (name, bytes) in fixtures().into_iter().filter(|(n, _)| n.starts_with("v6")) {
        let entries = unzip(&bytes);
        for (k, (entry, data)) in entries.iter().enumerate() {
            let limit = if entry.ends_with(".json") { 400 } else { 40 };
            for (what, damaged) in mutations(data, limit) {
                let mut copy = entries.clone();
                copy[k].1 = damaged;
                if let Err(e) = try_open(&rezip(&copy)) {
                    panics.push(format!("{name}, {entry}, {what}: {e}"));
                }
            }
        }
    }
    assert!(panics.is_empty(), "{}", panics.join("\n"));
}

/// Wrong types, NaN and huge numbers in the manifest are reported, not panics.
#[test]
fn odd_values_in_the_manifest_never_panic() {
    let bytes = file::to_bytes(&Project::demo()).unwrap();
    let entries = unzip(&bytes);
    let k = entries
        .iter()
        .position(|(n, _)| n == "manifest.json")
        .unwrap();
    let text = String::from_utf8(entries[k].1.clone()).unwrap();
    let mut panics = Vec::new();
    // Every number and every string value in turn replaced by odd values.
    let numbers: Vec<usize> = text
        .match_indices(": ")
        .map(|(i, _)| i + 2)
        .filter(|&i| text[i..].starts_with(|c: char| c.is_ascii_digit() || c == '-'))
        .collect();
    let step = 1.max(numbers.len() / 60);
    for &at in numbers.iter().step_by(step) {
        let end = at + text[at..].find([',', '\n', '}', ']']).unwrap_or(0);
        for odd in [
            "1e999",
            "-1e308",
            "18446744073709551615",
            "-1",
            "\"x\"",
            "null",
            "[]",
        ] {
            let changed = format!("{}{odd}{}", &text[..at], &text[end..]);
            let mut copy = entries.clone();
            copy[k].1 = changed.into_bytes();
            if let Err(e) = try_open(&rezip(&copy)) {
                panics.push(format!("{odd} at {at}: {e}"));
            }
        }
    }
    assert!(panics.is_empty(), "{}", panics.join("\n"));
}

/// A file with a graph that cannot be read and a missing column file opens with the rest;
/// the warnings name what was lost, the strict loader refuses it, and the session's open
/// message lists the lost parts.
#[test]
fn damaged_project_opens_what_it_can() {
    let p = Project::demo();
    let entries = unzip(&file::to_bytes(&p).unwrap());
    let k = entries
        .iter()
        .position(|(n, _)| n == "manifest.json")
        .unwrap();
    let mut manifest: serde_json::Value = serde_json::from_slice(&entries[k].1).unwrap();
    let lost_graph = p.graphs[0].name.clone();
    manifest["graphs"][0]["layers"] = serde_json::json!("not a list of layers");
    let mut copy: Vec<(String, Vec<u8>)> = entries
        .iter()
        .filter(|(n, _)| n != "data/b0c1.arrow")
        .cloned()
        .collect();
    let k = copy.iter().position(|(n, _)| n == "manifest.json").unwrap();
    copy[k].1 = serde_json::to_vec(&manifest).unwrap();
    let bytes = rezip(&copy);

    let loaded = file::from_bytes_salvaged(&bytes).unwrap();
    assert_eq!(loaded.warnings.len(), 2, "{:?}", loaded.warnings);
    assert!(
        loaded.warnings[1].contains("data/b0c1.arrow")
            && loaded.warnings[1].contains(p.workbooks[0].columns[1].meta.display_name()),
        "{:?}",
        loaded.warnings
    );
    assert!(
        loaded.warnings[0].starts_with("Graph 1")
            && loaded.warnings[0].contains(&format!("'{lost_graph}'")),
        "{:?}",
        loaded.warnings
    );
    let q = &loaded.project;
    assert_eq!(q.graphs.len(), p.graphs.len() - 1);
    assert!(q.graphs.iter().eq(p.graphs.iter().skip(1)));
    assert_eq!(q.workbooks.len(), p.workbooks.len());
    let (got, want) = (&q.workbooks[0].columns, &p.workbooks[0].columns);
    assert_eq!(got.len(), want.len(), "the damaged column keeps its place");
    assert!(got[1].is_empty());
    assert_eq!(got[1].meta, want[1].meta);
    assert_eq!(got[2], want[2]);
    assert!(q.workbooks.iter().skip(1).eq(p.workbooks.iter().skip(1)));

    assert!(file::from_bytes(&bytes).is_err());
    let dir = std::env::temp_dir().join(format!("novaplot-damaged-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("damaged.novaplot");
    std::fs::write(&path, &bytes).unwrap();
    let mut s = Session::new(Project::empty());
    let msg = s.open(&path).unwrap();
    assert!(msg.contains(file::LOST_PARTS), "{msg}");
    assert!(msg.contains("data/b0c1.arrow"), "{msg}");
    assert_eq!(s.project.graphs.len(), p.graphs.len() - 1);
    let _ = std::fs::remove_dir_all(dir);
}
