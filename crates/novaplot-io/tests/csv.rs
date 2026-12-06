//! Delimited text import and export: edge cases and round trips.

use novaplot_data::{Column, Complex64, DataType, Value};
use novaplot_io::csv::{
    CsvExportOptions, CsvOptions, read_csv_file, read_csv_str, write_csv_string,
};
use proptest::prelude::*;

fn read(s: &str) -> novaplot_io::Imported {
    read_csv_str(s, "t", &CsvOptions::default()).unwrap()
}

fn tmp(name: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!("novaplot-io-csv-{}-{name}", std::process::id()))
}

/// Large text columns (several chunks, parsed in parallel, repeated values shared) keep
/// every value exactly: empty fields, non-ASCII text, repeated and distinct values.
#[test]
fn large_text_columns_keep_values() {
    const ROWS: usize = 150_000;
    let labels = [
        "",
        "α-Probe",
        "日本語",
        "plain",
        "emoji 🎉",
        "Grüße, \"quoted\"",
    ];
    let label = |i: usize| labels[(i * 7) % labels.len()];
    let distinct = |i: usize| format!("ü{i}");
    let mut text = String::from("x,label,id\n");
    for i in 0..ROWS {
        let l = label(i);
        let field = if l.contains('"') {
            format!("\"{}\"", l.replace('"', "\"\""))
        } else {
            l.to_owned()
        };
        text.push_str(&format!("{i},{field},{}\n", distinct(i)));
    }
    let imp = read(&text);
    assert_eq!(imp.columns.len(), 3);
    assert!(imp.warnings.is_empty(), "{:?}", imp.warnings);
    let (labels_col, ids) = (&imp.columns[1], &imp.columns[2]);
    assert_eq!(labels_col.data_type(), DataType::Text);
    assert_eq!(ids.data_type(), DataType::Text);
    assert_eq!(labels_col.len(), ROWS);
    for i in 0..ROWS {
        assert_eq!(labels_col.get(i).unwrap(), Value::text(label(i)), "row {i}");
        assert_eq!(ids.get(i).unwrap(), Value::text(distinct(i)), "row {i}");
    }
    // The same import from a small file (sequential, no sharing) agrees cell by cell.
    let head: String = text.lines().take(1001).map(|l| format!("{l}\n")).collect();
    let small = read(&head);
    for i in 0..1000 {
        assert_eq!(small.columns[1].get(i), labels_col.get(i));
        assert_eq!(small.columns[2].get(i), ids.get(i));
    }
}

/// Quoted fields keep line breaks (LF and CRLF) and surrounding spaces.
#[test]
fn quoted_fields_keep_their_text() {
    for (src, label) in [
        ("x,label\n1,\"two\nlines\"\n2,c\n", "two\nlines"),
        ("x,label\r\n1,\"a\r\nb\"\r\n2,c\r\n", "a\r\nb"),
        ("x,label\n1,\" a \"\n2,c\n", " a "),
    ] {
        let imp = read(src);
        assert_eq!(imp.columns.len(), 2, "{src:?}");
        assert_eq!(imp.columns[0].to_f64_vec(), vec![1.0, 2.0], "{src:?}");
        assert_eq!(
            imp.columns[1].get(0).unwrap(),
            Value::text(label),
            "{src:?}"
        );
        assert_eq!(imp.columns[1].get(1).unwrap(), Value::text("c"), "{src:?}");
        assert!(imp.warnings.is_empty(), "{src:?}: {:?}", imp.warnings);
    }
}

#[test]
fn stray_quote_does_not_swallow_the_file() {
    // An unbalanced quote inside a field must not join the following lines.
    let imp = read("size,n\n5\" disk,1\n3,2\n4,3\n");
    assert_eq!(imp.columns[1].to_f64_vec(), vec![1.0, 2.0, 3.0]);
}

#[test]
fn classic_mac_cr_line_ends() {
    let imp = read("x,y\r1,2\r3,4\r");
    assert_eq!(imp.columns.len(), 2);
    assert_eq!(imp.columns[0].meta.long_name, "x");
    assert_eq!(imp.columns[0].to_f64_vec(), vec![1.0, 3.0]);
    assert_eq!(imp.columns[1].to_f64_vec(), vec![2.0, 4.0]);
}

#[test]
fn blank_lines_in_a_single_column_are_missing_values() {
    let col = Column::from_f64(vec![1.0, f64::NAN, 3.0, f64::NAN, 5.0]).named("A");
    let text = write_csv_string(std::slice::from_ref(&col), &CsvExportOptions::default());
    let imp = read(&text);
    assert_eq!(imp.columns[0].len(), 5, "{text:?}");
    assert!(imp.columns[0].is_missing(1));
    assert_eq!(imp.columns[0].get(4).unwrap(), Value::F64(5.0));
    assert!(imp.warnings.is_empty(), "{:?}", imp.warnings);
    // Leading and trailing blank lines are not rows; inner ones in a table with several
    // columns are skipped.
    let imp = read("\n\nx\n1\n\n2\n\n\n");
    assert_eq!(imp.columns[0].to_f64_vec().len(), 3);
    let imp = read("x y\n1 2\n\n3 4\n\n");
    assert_eq!(imp.columns[0].to_f64_vec(), vec![1.0, 3.0]);
    assert!(imp.warnings.is_empty(), "{:?}", imp.warnings);
}

#[test]
fn header_only_file_gives_named_empty_columns() {
    let imp = read("time,voltage\n");
    assert_eq!(imp.columns.len(), 2);
    assert_eq!(imp.columns[0].meta.long_name, "time");
    assert_eq!(imp.columns[1].meta.long_name, "voltage");
    assert_eq!(imp.columns[0].len(), 0);
}

#[test]
fn utf16_file_with_bom() {
    let text = "x\ty\r\n1\t2,5\r\n3\tµ\r\n";
    for (bom, big_endian) in [([0xFF, 0xFE], false), ([0xFE, 0xFF], true)] {
        let mut bytes = bom.to_vec();
        for u in text.encode_utf16() {
            bytes.extend(if big_endian {
                u.to_be_bytes()
            } else {
                u.to_le_bytes()
            });
        }
        let path = tmp(if big_endian { "be.txt" } else { "le.txt" });
        std::fs::write(&path, bytes).unwrap();
        let imp = read_csv_file(&path, &CsvOptions::default()).unwrap();
        let _ = std::fs::remove_file(&path);
        assert_eq!(imp.columns.len(), 2);
        assert_eq!(imp.columns[0].meta.long_name, "x");
        assert_eq!(imp.columns[0].to_f64_vec(), vec![1.0, 3.0]);
        assert_eq!(imp.columns[1].get(1).unwrap(), Value::text("µ"));
    }
}

#[test]
fn windows_1252_file() {
    // "€" is 0x80 and "°" is 0xB0 in Windows-1252.
    let path = tmp("cp1252.csv");
    std::fs::write(&path, b"price \x80;temp \xB0C\n1;2\n").unwrap();
    let imp = read_csv_file(&path, &CsvOptions::default()).unwrap();
    let _ = std::fs::remove_file(&path);
    assert_eq!(imp.columns[0].meta.long_name, "price €");
    assert_eq!(imp.columns[1].meta.long_name, "temp °C");
}

#[test]
fn decimal_comma_export_with_comma_delimiter_round_trips() {
    let cols = vec![
        Column::from_f64(vec![1.5, 2.0, -0.25]).named("A"),
        Column::from_f64(vec![10.0, 11.125, f64::NAN]).named("B"),
    ];
    let opts = CsvExportOptions {
        delimiter: b',',
        decimal_comma: true,
        ..CsvExportOptions::default()
    };
    let text = write_csv_string(&cols, &opts);
    let imp = read(&text);
    assert_eq!(imp.columns[0].to_f64_vec(), vec![1.5, 2.0, -0.25]);
    assert_eq!(imp.columns[1].get(1).unwrap(), Value::F64(11.125));
    assert!(imp.columns[1].is_missing(2));
}

#[test]
fn three_decimal_comma_values_use_evidence_from_the_file() {
    // Nothing but values that read both ways: thousands separator, as before.
    let imp = read("x,y\n\"11,125\",1\n\"12,250\",2\n");
    assert_eq!(imp.columns[0].to_f64_vec(), vec![11125.0, 12250.0]);
    // Another column with an unambiguous decimal comma decides.
    let imp = read("x,y\n\"11,125\",\"1,5\"\n\"12,250\",2\n");
    assert_eq!(imp.columns[0].to_f64_vec(), vec![11.125, 12.25]);
    // A leading zero is never followed by a thousands separator.
    let imp = read("x\n\"0,125\"\n\"11,125\"\n");
    assert_eq!(imp.columns[0].to_f64_vec(), vec![0.125, 11.125]);
    let imp = read("x\n\"-0,125\"\n\"11,125\"\n");
    assert_eq!(imp.columns[0].to_f64_vec(), vec![-0.125, 11.125]);
    // An unseparated integer ≥ 1000 in the same column: that exporter does not group.
    let imp = read("x\n\"11,125\"\n12500\n");
    assert_eq!(imp.columns[0].to_f64_vec(), vec![11.125, 12500.0]);
    // … but not in another column (an index or a year).
    let imp = read("n,x\n2024,\"11,125\"\n2025,\"12,250\"\n");
    assert_eq!(imp.columns[1].to_f64_vec(), vec![11125.0, 12250.0]);
    // A decimal point elsewhere still means thousands separators.
    let imp = read("x,y\n\"11,125\",1.5\n12500,2\n\"0,125\",3.5\n");
    assert_eq!(imp.columns[0].to_f64_vec(), vec![11125.0, 12500.0, 125.0]);
}

#[test]
fn complex_values_round_trip() {
    let z = |re, im| Complex64::new(re, im);
    let mut c = Column::from_complex(vec![
        z(1.0, 2.0),
        z(-0.5, -1.25),
        z(f64::NAN, 0.0),
        z(3.0, 0.0),
    ]);
    c.meta.long_name = "Z".into();
    for (delimiter, decimal_comma) in [(b',', false), (b';', true)] {
        let opts = CsvExportOptions {
            delimiter,
            decimal_comma,
            ..CsvExportOptions::default()
        };
        let text = write_csv_string(std::slice::from_ref(&c), &opts);
        let imp = read(&text);
        let got = &imp.columns[0];
        assert_eq!(got.data_type(), DataType::Complex, "{text:?}");
        assert_eq!(got.get(0).unwrap(), Value::Complex(z(1.0, 2.0)));
        assert_eq!(got.get(1).unwrap(), Value::Complex(z(-0.5, -1.25)));
        assert!(got.is_missing(2), "{text:?} {:?}", got.get(2));
        assert_eq!(got.get(3).unwrap(), Value::Complex(z(3.0, 0.0)));
    }
}

#[test]
fn text_with_line_breaks_round_trips() {
    let cols = vec![
        Column::from_f64(vec![1.0, 2.0, 3.0]).named("A"),
        Column::from_text(["a\nb", "c\r\nd", " e "]).named("B"),
    ];
    let text = write_csv_string(&cols, &CsvExportOptions::default());
    let imp = read(&text);
    assert_eq!(imp.columns[0].to_f64_vec(), vec![1.0, 2.0, 3.0]);
    for i in 0..3 {
        assert_eq!(imp.columns[1].get(i).unwrap(), cols[1].get(i).unwrap());
    }
}

#[test]
fn thousands_separators() {
    let imp = read("x,y\n\"1,234.5\",1\n\"12,345,678\",2\n7,3\n");
    assert_eq!(imp.columns[0].to_f64_vec(), vec![1234.5, 12_345_678.0, 7.0]);
    let imp = read("x;y\n1.234,5;1\n12.345.678;2\n7;3\n");
    assert_eq!(imp.columns[0].to_f64_vec(), vec![1234.5, 12_345_678.0, 7.0]);
}

#[test]
fn german_dates() {
    let imp = read("Datum;Wert\n31.12.2024 23:59:58;1\n01.01.2025;2\n");
    assert_eq!(imp.columns[0].data_type(), DataType::DateTime);
    assert_eq!(
        imp.columns[0].get(1).unwrap(),
        Value::DateTime(1_735_689_600_000_000_000)
    );
}

proptest! {
    #[test]
    fn csv_reader_never_panics(s in "\\PC{0,80}") {
        let _ = read_csv_str(&s, "t", &CsvOptions::default());
    }

    #[test]
    fn csv_reader_never_panics_on_csv_soup(s in "[a-z0-9,;\t \"\r\n.#%/:-]{0,80}") {
        for header in [None, Some(true), Some(false)] {
            let opts = CsvOptions { header, ..CsvOptions::default() };
            let _ = read_csv_str(&s, "t", &opts);
        }
        let opts = CsvOptions { delimiter: Some(b';'), decimal_comma: Some(true), skip_lines: 2, header: None, ..CsvOptions::default() };
        let _ = read_csv_str(&s, "t", &opts);
    }

    #[test]
    fn text_columns_round_trip(cells in proptest::collection::vec("[a-h ,;\"\n\r\t]{0,6}[a-h]", 1..8)) {
        let cols = vec![
            Column::from_f64((0..cells.len()).map(|i| i as f64).collect::<Vec<_>>()).named("A"),
            Column::from_text(cells.iter().map(String::as_str)).named("B"),
        ];
        for delimiter in *b",;\t" {
            let opts = CsvExportOptions { delimiter, ..CsvExportOptions::default() };
            let text = write_csv_string(&cols, &opts);
            let imp = read(&text);
            prop_assert_eq!(imp.columns.len(), 2, "{:?}", text);
            prop_assert_eq!(imp.columns[1].len(), cells.len(), "{:?}", text);
            for (i, c) in cells.iter().enumerate() {
                prop_assert_eq!(imp.columns[1].get(i).unwrap(), Value::text(c.as_str()), "{:?}", text);
            }
        }
    }
}
