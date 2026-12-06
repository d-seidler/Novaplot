//! Recognises delimited text by its content, for files whose extension does not name a
//! format (`.log`, `.out`, `.prn`, no extension, …).
//!
//! A head of a file is delimited text if it is text (no NUL bytes; UTF-8, UTF-16 with a byte
//! order mark, or Latin-1 with few control characters) and, after at most [`MAX_SKIPPED`]
//! leading lines of comments or metadata, has [`RUN`] consecutive lines that one delimiter
//! (the candidates of [`crate::csv`] detection, or runs of whitespace) splits into the same
//! number (≥ 2) of fields, with at least one number, date or time on each line.

use crate::csv::{CANDIDATES, Fields};
use crate::grid::{parse_date_time, parse_number};

/// Bytes of the head that [`sniff_text`] looks at (more are ignored).
pub const HEAD_BYTES: usize = 64 * 1024;

/// Leading lines (comments, metadata, header rows) skipped at most before the data.
const MAX_SKIPPED: usize = 50;

/// Consecutive delimited lines that make a file delimited text.
const RUN: usize = 3;

/// Whether `head`, the first bytes of a file (only the first [`HEAD_BYTES`] are looked at),
/// looks like delimited text that the CSV reader can import.
pub fn sniff_text(head: &[u8]) -> bool {
    let head = &head[..head.len().min(HEAD_BYTES)];
    let Some(text) = decode(head) else {
        return false;
    };
    let lines: Vec<&str> = text
        .trim_start_matches('\u{feff}')
        .lines()
        .filter(|l| !l.trim().is_empty())
        .take(MAX_SKIPPED + RUN)
        .collect();
    (0..=lines.len().saturating_sub(RUN))
        .take(MAX_SKIPPED + 1)
        .any(|start| lines.get(start..start + RUN).is_some_and(delimited))
}

/// The text of `head`, or `None` if it is not text.
fn decode(head: &[u8]) -> Option<String> {
    let utf16 = match head.get(..2) {
        Some([0xFF, 0xFE]) => Some(false),
        Some([0xFE, 0xFF]) => Some(true),
        _ => None,
    };
    if let Some(big_endian) = utf16 {
        let units = head[2..].as_chunks::<2>().0.iter().map(|&p| {
            if big_endian {
                u16::from_be_bytes(p)
            } else {
                u16::from_le_bytes(p)
            }
        });
        let text: String = char::decode_utf16(units)
            .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
            .collect();
        return (!text.contains('\0')).then_some(text);
    }
    if head.contains(&0) {
        return None;
    }
    let controls = head
        .iter()
        .filter(|&&b| (b < 0x20 && !b"\t\r\n".contains(&b)) || b == 0x7F)
        .count();
    if controls * 100 >= head.len().max(1) {
        return None;
    }
    match std::str::from_utf8(head) {
        Ok(s) => Some(s.to_owned()),
        // A UTF-8 sequence cut in half at the end of the head.
        Err(e) if e.error_len().is_none() => {
            Some(String::from_utf8_lossy(&head[..e.valid_up_to()]).into_owned())
        }
        // Latin-1 (or Windows-1252): every byte is a character.
        Err(_) => Some(head.iter().map(|&b| char::from(b)).collect()),
    }
}

/// Whether one delimiter splits all `lines` into the same number (≥ 2) of fields with data
/// (numbers, dates, times) on each line. Split at whitespace, half of the fields of each
/// line must be data, so that prose with a number per line does not count.
fn delimited(lines: &[&str]) -> bool {
    CANDIDATES.iter().chain(std::iter::once(&b' ')).any(|&d| {
        let mut n_fields = None;
        lines.iter().all(|l| {
            let (mut n, mut data) = (0usize, 0usize);
            for f in Fields::new(l, d) {
                n += 1;
                data += usize::from(is_data(&f));
            }
            let same = *n_fields.get_or_insert(n) == n;
            let enough = if d == b' ' { data * 2 >= n } else { data >= 1 };
            same && n >= 2 && enough
        })
    })
}

/// Whether a field is a number (decimal point or comma, exponent), a date or a time.
fn is_data(f: &str) -> bool {
    let f = f.trim();
    // `inf` and `nan` parse as numbers but are words.
    if !f.bytes().any(|b| b.is_ascii_digit()) {
        return false;
    }
    parse_number(f, false).is_some()
        || parse_number(f, true).is_some()
        || parse_date_time(f).is_some()
        || is_time(f)
}

/// A time of day or a duration such as `12:30`, `08:15:02.25` or `1:02:03,5`.
fn is_time(f: &str) -> bool {
    f.contains(':')
        && f.starts_with(|c: char| c.is_ascii_digit())
        && f.bytes().all(|b| b.is_ascii_digit() || b":.,".contains(&b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn instrument_log_with_metadata_is_delimited() {
        let mut text = String::from("Instrument log\n# operator: A. Smith\nRun 12 started\n");
        text.push_str("Time;Temperature;Pressure\n");
        for i in 0..5 {
            text.push_str(&format!("2026-11-04 12:00:0{i};21,{i};1,013e3\n"));
        }
        assert!(sniff_text(text.as_bytes()));
    }

    #[test]
    fn delimiters_and_encodings() {
        assert!(sniff_text(b"1\t2\n3\t4\n5\t6\n"));
        assert!(sniff_text(b"  1.5   2.5\n  3.5   4\n  5   6e-3\n"));
        assert!(sniff_text(b"a|b\nx|1\ny|2\nz|3\n"));
        assert!(sniff_text(b"t,v\n12:00:01,1\n12:00:02,2\n12:00:03,3\n"));
        // Latin-1 header, then data.
        assert!(sniff_text(b"Temp \xb0C;Wert\n1;2\n3;4\n5;6\n"));
        // UTF-16 LE with byte order mark.
        let utf16: Vec<u8> = [0xFF, 0xFE]
            .into_iter()
            .chain(
                "x,y\n1,2\n3,4\n5,6\n"
                    .encode_utf16()
                    .flat_map(u16::to_le_bytes),
            )
            .collect();
        assert!(sniff_text(&utf16));
    }

    #[test]
    fn rejects_binary_and_prose() {
        assert!(!sniff_text(b"1,2\n3,4\n5,\x006\n"));
        assert!(!sniff_text(
            &[0x01, 0x02, 0x03, b'1', b',', b'2', b'\n'].repeat(10)
        ));
        assert!(!sniff_text(
            b"Dear reader,\nthis is a letter of three lines.\nIt has 2 numbers, 3 at most.\nBye.\n"
        ));
        assert!(!sniff_text(b""));
        // Too few rows of data.
        assert!(!sniff_text(b"x,y\n1,2\n3,4\n"));
        // The data starts after more than 50 lines.
        let mut late = "free text line\n".repeat(60);
        late.push_str("1,2\n3,4\n5,6\n");
        assert!(!sniff_text(late.as_bytes()));
    }
}
