//! Deterministic damage for the robustness tests of the readers (N-4): every reader must
//! return `Ok` or `Err` for a truncated or corrupted file, never panic.
#![allow(dead_code)]

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};

/// Damaged copies of `bytes`, each with a description: cut at every 97th byte (and one byte
/// short), single bytes set to 0x00, 0xFF and with the high bit flipped, and runs of four
/// 0xFF bytes (huge lengths, counts and offsets in binary headers). At most about `limit`
/// copies per kind, spread over the whole file.
pub fn mutations(bytes: &[u8], limit: usize) -> Vec<(String, Vec<u8>)> {
    let n = bytes.len();
    let mut out = Vec::new();
    let cut_step = 97.max(n / limit.max(1));
    let mut cuts: Vec<usize> = (0..n).step_by(cut_step).collect();
    cuts.push(n.saturating_sub(1));
    for cut in cuts {
        out.push((format!("truncated at {cut}"), bytes[..cut].to_vec()));
    }
    let flip_step = 1.max(n / limit.max(1));
    for (k, at) in (0..n).step_by(flip_step).enumerate() {
        let mut b = bytes.to_vec();
        let (what, value) = match k % 3 {
            0 => ("0x00", 0),
            1 => ("0xFF", 0xFF),
            _ => ("high bit", b[at] ^ 0x80),
        };
        b[at] = value;
        out.push((format!("byte {at} set to {what}"), b));
    }
    let run_step = 97.max(n / limit.max(1));
    for at in (0..n).step_by(run_step).map(|a| a + 3) {
        let mut b = bytes.to_vec();
        for x in b.iter_mut().skip(at).take(4) {
            *x = 0xFF;
        }
        out.push((format!("bytes {at}..{} set to 0xFF", at + 4), b));
    }
    out
}

/// Runs `read` on every damaged copy of `bytes` and fails with the list of the copies that
/// made it panic.
pub fn assert_no_panic(label: &str, bytes: &[u8], read: impl Fn(&[u8])) {
    let panics: Vec<String> = mutations(bytes, 300)
        .into_iter()
        .filter_map(|(what, damaged)| {
            catch_unwind(AssertUnwindSafe(|| read(&damaged)))
                .err()
                .map(|e| format!("{what}: {}", panic_text(&*e)))
        })
        .collect();
    assert!(
        panics.is_empty(),
        "{label}: {} damaged copies panic:\n{}",
        panics.len(),
        panics.join("\n")
    );
}

/// [`assert_no_panic`] for readers that take a path: each damaged copy is written to a file
/// named `file_name` in a temporary directory of its own.
pub fn assert_no_panic_file(label: &str, file_name: &str, bytes: &[u8], read: impl Fn(&Path)) {
    let dir = temp_dir(label);
    let path = dir.join(file_name);
    assert_no_panic(label, bytes, |damaged| {
        std::fs::write(&path, damaged).unwrap();
        read(&path);
    });
    let _ = std::fs::remove_dir_all(dir);
}

/// A temporary directory of its own for `tag`.
pub fn temp_dir(tag: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("novaplot-io-damaged-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// The message of a caught panic.
fn panic_text(e: &(dyn std::any::Any + Send)) -> String {
    e.downcast_ref::<&str>()
        .map(|s| (*s).to_owned())
        .or_else(|| e.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "(no message)".to_owned())
}
