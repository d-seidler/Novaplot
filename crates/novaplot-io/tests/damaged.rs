//! Robustness of the text, columnar and spreadsheet readers (N-4): truncated and corrupted
//! copies of valid files, invalid UTF-8, huge numbers and decompression bombs give `Ok` or
//! `Err`, never a panic. The binary instrument formats run the same mutations over their
//! fixtures in their own test files.

mod common;

use std::io::Write;
use std::path::Path;

use common::{assert_no_panic, assert_no_panic_file, temp_dir};
use novaplot_data::{Column, ColumnMeta};
use novaplot_io::csv::{CsvOptions, read_csv_str};
use novaplot_io::json::{read_json_str, read_ndjson_str};
use novaplot_io::{Encoding, JsonLayout, import_all, import_all_with};

/// Delimited text with metadata, names, units, quoting, text, dates, missing values and
/// extreme numbers.
const CSV: &str = "# instrument: test rig\n# operator: Jörg\n\
time,\"value, raw\",label,date\n\
s,mV,,\n\
0,1.5,a,2024-03-01\n\
1,-2.25e3,\"b \"\"quoted\"\"\",2024-03-02 10:00\n\
2,NaN,c,\n\
3,1e308,\"line\nbreak\",2024-03-04\n\
4,1e999,d,2024-13-45\n\
5,-inf,e,not a date\n\
6,,f,2024-03-07\n";

/// Columns with names, units, text and missing values for the exporters.
fn sample_columns() -> Vec<Column> {
    let meta = |long: &str, units: &str| ColumnMeta {
        long_name: long.into(),
        units: units.into(),
        ..ColumnMeta::default()
    };
    let mut x = Column::from_f64(vec![0.0, 1.0, 2.0, 3.0, 4.0, 5.0]);
    x.meta = meta("Time", "s");
    let mut y = Column::from_f64(vec![1.5, f64::NAN, 1e308, -1e-308, 0.0, 7.0]);
    y.meta = meta("Voltage", "mV");
    let mut t = Column::from_text(["a", "", "ä ö", "x,y", "\"q\"", "z"]);
    t.meta = meta("Label", "");
    vec![x, y, t]
}

/// The bytes of a file an exporter writes.
fn exported(tag: &str, file: &str, write: impl FnOnce(&Path)) -> Vec<u8> {
    let dir = temp_dir(tag);
    let path = dir.join(file);
    write(&path);
    let bytes = std::fs::read(&path).unwrap();
    let _ = std::fs::remove_dir_all(dir);
    bytes
}

/// Reads damaged text both from memory (after a lossy decode) and as a file in each
/// encoding the reader can be told to use.
#[test]
fn damaged_csv_does_not_panic() {
    assert_no_panic("csv-str", CSV.as_bytes(), |b| {
        let _ = read_csv_str(&String::from_utf8_lossy(b), "t", &CsvOptions::default());
    });
    assert_no_panic_file("csv-file", "d.csv", CSV.as_bytes(), |p| {
        let _ = import_all(p);
    });
    let mut utf16 = vec![0xFF, 0xFE];
    utf16.extend(CSV.encode_utf16().flat_map(u16::to_le_bytes));
    for encoding in [
        Encoding::Auto,
        Encoding::Utf16,
        Encoding::Utf8,
        Encoding::Latin1,
    ] {
        let options = CsvOptions {
            encoding,
            ..CsvOptions::default()
        };
        assert_no_panic_file("csv-utf16", "d.txt", &utf16, |p| {
            let _ = import_all_with(p, &options);
        });
    }
}

/// Invalid UTF-8, lone surrogates in UTF-16, NUL bytes and a header line of 1 MB.
#[test]
fn wrong_encodings_and_huge_headers_do_not_panic() {
    let dir = temp_dir("encodings");
    let path = dir.join("bad.csv");
    let mut long_header = "x".repeat(1 << 20);
    long_header.push_str(",y\n1,2\n");
    let cases: Vec<Vec<u8>> = vec![
        b"a,b\n1,\xff\xfe\n\xc3\x28,2\n\xe2\x82\n".to_vec(),
        vec![0xFF, 0xFE, 0x00, 0xD8, b',', 0, b'1', 0],
        vec![0xFE, 0xFF, 0xDC, 0x00, 0, b'\n'],
        vec![0xEF, 0xBB, 0xBF],
        b"a,b\n\0\0\0,\0\n".to_vec(),
        long_header.into_bytes(),
        format!("a,b\n{}\n", ",".repeat(100_000)).into_bytes(),
    ];
    for bytes in cases {
        std::fs::write(&path, &bytes).unwrap();
        let _ = import_all(&path);
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn damaged_json_does_not_panic() {
    for layout in [JsonLayout::Records, JsonLayout::Columns] {
        let bytes = exported("json", "d.json", |p| {
            novaplot_io::export_json(&sample_columns(), p, layout).unwrap();
        });
        assert_no_panic("json", &bytes, |b| {
            let text = String::from_utf8_lossy(b);
            let _ = read_json_str(&text, "t");
            let _ = read_ndjson_str(&text, "t");
        });
    }
    for text in [
        "[{\"x\": 1e999}, {\"x\": -1e999}]",
        "{\"x\": [1, 2, 3], \"y\": [1e308]}",
        &format!("{}1{}", "[".repeat(10_000), "]".repeat(10_000)),
        &format!("{}{}", "{\"a\":".repeat(10_000), "}".repeat(10_000)),
    ] {
        let _ = read_json_str(text, "t");
    }
}

#[test]
fn damaged_parquet_and_arrow_do_not_panic() {
    let parquet = exported("parquet", "d.parquet", |p| {
        novaplot_io::export_parquet(&sample_columns(), p).unwrap();
    });
    assert_no_panic_file("parquet", "d.parquet", &parquet, |p| {
        let _ = import_all(p);
    });
    let arrow = exported("arrow", "d.arrow", |p| {
        novaplot_io::export_arrow(&sample_columns(), p).unwrap();
    });
    assert_no_panic_file("arrow", "d.arrow", &arrow, |p| {
        let _ = import_all(p);
    });
}

/// An ODS document stored without compression, so the mutations reach its XML.
fn stored_ods() -> Vec<u8> {
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let stored =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    let content = r#"<?xml version="1.0" encoding="UTF-8"?>
<office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" office:version="1.2"><office:body><office:spreadsheet><table:table table:name="S">
<table:table-row><table:table-cell office:value-type="string"><text:p>x</text:p></table:table-cell><table:table-cell office:value-type="string"><text:p>y</text:p></table:table-cell></table:table-row>
<table:table-row><table:table-cell office:value-type="float" office:value="1"/><table:table-cell office:value-type="float" office:value="1e308"/></table:table-row>
<table:table-row table:number-rows-repeated="3"><table:table-cell office:value-type="float" office:value="2"/><table:table-cell table:number-columns-repeated="2" office:value-type="float" office:value="-3"/></table:table-row>
</table:table></office:spreadsheet></office:body></office:document-content>"#;
    for (name, data) in [
        ("mimetype", "application/vnd.oasis.opendocument.spreadsheet"),
        ("content.xml", content),
    ] {
        z.start_file(name, stored).unwrap();
        z.write_all(data.as_bytes()).unwrap();
    }
    z.finish().unwrap().into_inner()
}

#[test]
fn damaged_spreadsheets_do_not_panic() {
    let xlsx = exported("xlsx", "d.xlsx", |p| {
        let columns = sample_columns();
        novaplot_io::export_xlsx(&[("A", &columns[..]), ("B", &columns[..1])], p).unwrap();
    });
    assert_no_panic_file("xlsx", "d.xlsx", &xlsx, |p| {
        let _ = import_all(p);
    });
    assert_no_panic_file("ods", "d.ods", &stored_ods(), |p| {
        let _ = import_all(p);
    });
}

/// A spreadsheet whose parts would inflate beyond the size cap is refused before it is read:
/// the uncompressed sizes in the zip directory are patched to 4 GB each.
#[test]
fn spreadsheet_decompression_bomb_is_refused() {
    let mut bytes = stored_ods();
    let central = bytes
        .windows(4)
        .enumerate()
        .filter(|(_, w)| *w == b"PK\x01\x02")
        .map(|(i, _)| i)
        .collect::<Vec<_>>();
    assert_eq!(central.len(), 2);
    for at in central {
        bytes[at + 24..at + 28].copy_from_slice(&0xFFFF_FFF0u32.to_le_bytes());
    }
    assert!(u64::from(0xFFFF_FFF0u32) > novaplot_io::MAX_INFLATED);
    let dir = temp_dir("bomb");
    let path = dir.join("bomb.ods");
    std::fs::write(&path, &bytes).unwrap();
    let e = import_all(&path).unwrap_err().to_string();
    assert!(e.contains("too large"), "{e}");
    let _ = std::fs::remove_dir_all(dir);
}

/// The oscilloscope exports in `tests/data` (instrument format, synthetic values) (their first 16 KiB: header and the
/// first rows).
#[test]
fn damaged_instrument_exports_do_not_panic() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/rs_rte");
    for name in ["20261022-134554_CHAN1.csv", "20261022-134554_MATH1.csv"] {
        let mut bytes = std::fs::read(dir.join(name)).unwrap();
        bytes.truncate(16 << 10);
        assert_no_panic_file("rs", name, &bytes, |p| {
            let _ = import_all(p);
        });
    }
}
