//! Spreadsheet import (xlsx, ods) and CSV/XLSX export. Fixtures are written by the tests:
//! xlsx with `rust_xlsxwriter`, ods as a hand-written `content.xml` in a zip archive.

use std::io::{Read, Write};
use std::path::PathBuf;

use novaplot_data::time::parse_iso8601;
use novaplot_data::{Column, ColumnMeta, DataType, Value};
use novaplot_io::{CsvExportOptions, export_csv, export_xlsx, import_all, import_file};
use rust_xlsxwriter::{DocProperties, ExcelDateTime, Format, Formula, Workbook};

fn tmp(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("novaplot-io-{name}"))
}

fn ts(s: &str) -> i64 {
    parse_iso8601(s).unwrap()
}

fn meta<'a>(m: &'a [(String, String)], key: &str) -> Option<&'a str> {
    m.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
}

/// Two data sheets (one with title, header rows, dates, text, empty and error cells, offset
/// by empty rows and columns), an empty sheet in between, and document properties.
fn write_fixture(path: &PathBuf) {
    let mut wb = Workbook::new();
    wb.set_properties(&DocProperties::new().set_title("Test run").set_author("Ann"));
    let date = Format::new().set_num_format("yyyy-mm-dd hh:mm");
    let ws = wb.add_worksheet().set_name("Data").unwrap();
    // Data starts at B3: rows 1-2 and column A are empty.
    ws.write_string(2, 1, "Run 7").unwrap();
    for (c, (name, unit)) in [("Time", "s"), ("Voltage", "V"), ("Label", ""), ("When", "")]
        .iter()
        .enumerate()
    {
        ws.write_string(3, 1 + c as u16, *name).unwrap();
        if !unit.is_empty() {
            ws.write_string(4, 1 + c as u16, *unit).unwrap();
        }
    }
    for i in 0..6u32 {
        let r = 5 + i;
        ws.write_number(r, 1, f64::from(i) * 0.5).unwrap();
        ws.write_string(r, 3, format!("p{i}")).unwrap();
        let dt = ExcelDateTime::from_ymd(2024, 1, 2 + i as u8)
            .unwrap()
            .and_hms(10, 30, 0)
            .unwrap();
        ws.write_datetime_with_format(r, 4, &dt, &date).unwrap();
    }
    // Voltage: numbers, an empty cell, "#N/A" typed as text and a real #DIV/0! error.
    ws.write_number(5, 2, 1.5).unwrap();
    ws.write_number(6, 2, 2.5).unwrap();
    ws.write_string(8, 2, "#N/A").unwrap();
    ws.write_formula(9, 2, Formula::new("=1/0").set_result("#DIV/0!"))
        .unwrap();
    ws.write_number(10, 2, 4.0).unwrap();

    wb.add_worksheet().set_name("Empty").unwrap();

    let ws = wb.add_worksheet().set_name("Second").unwrap();
    for i in 0..3u32 {
        ws.write_number(i, 0, f64::from(i)).unwrap();
        ws.write_number(i, 1, f64::from(i * i)).unwrap();
    }
    wb.save(path).unwrap();
}

#[test]
fn xlsx_multi_sheet_header_dates_empty_and_error_cells() {
    let path = tmp("fixture.xlsx");
    write_fixture(&path);
    let items = import_all(&path).unwrap();
    assert_eq!(items.len(), 2, "empty sheet is skipped");
    assert_eq!(items[0].name, "novaplot-io-fixture - Data");
    assert_eq!(items[1].name, "novaplot-io-fixture - Second");

    let d = &items[0];
    assert_eq!(d.columns.len(), 4, "leading empty column is skipped");
    let names: Vec<&str> = d
        .columns
        .iter()
        .map(|c| c.meta.long_name.as_str())
        .collect();
    assert_eq!(names, ["Time", "Voltage", "Label", "When"]);
    assert_eq!(d.columns[0].meta.units, "s");
    assert_eq!(d.columns[1].meta.units, "V");
    assert_eq!(d.columns[0].meta.short_name, "A");

    let t = &d.columns[0];
    assert_eq!(t.data_type(), DataType::F64);
    assert_eq!(t.len(), 6);
    assert_eq!(t.get(5).unwrap(), Value::F64(2.5));

    let v = &d.columns[1];
    assert_eq!(v.data_type(), DataType::F64);
    assert_eq!(v.get(0).unwrap(), Value::F64(1.5));
    assert!(v.is_missing(2), "empty cell");
    assert!(v.is_missing(3), "#N/A as text");
    assert!(v.is_missing(4), "#DIV/0! error cell");
    assert_eq!(v.get(5).unwrap(), Value::F64(4.0));
    assert!(
        d.warnings.iter().any(|w| w.contains("#DIV/0!")),
        "{:?}",
        d.warnings
    );
    assert!(
        d.warnings.iter().any(|w| w.contains("not numbers")),
        "{:?}",
        d.warnings
    );

    assert_eq!(d.columns[2].data_type(), DataType::Text);
    assert_eq!(d.columns[2].get(1).unwrap(), Value::text("p1"));

    let w = &d.columns[3];
    assert_eq!(w.data_type(), DataType::DateTime);
    assert_eq!(
        w.get(0).unwrap(),
        Value::DateTime(ts("2024-01-02T10:30:00"))
    );
    assert_eq!(
        w.get(5).unwrap(),
        Value::DateTime(ts("2024-01-07T10:30:00"))
    );

    assert_eq!(meta(&d.metadata, "title"), Some("Test run"));
    assert_eq!(meta(&d.metadata, "author"), Some("Ann"));
    assert_eq!(meta(&d.metadata, "sheet"), Some("Data"));
    assert_eq!(meta(&d.metadata, "note"), Some("Run 7"));
    assert!(meta(&d.metadata, "file").is_some_and(|f| f.ends_with("fixture.xlsx")));
    assert_eq!(d.source.as_deref(), Some(path.as_path()));

    let s = &items[1];
    assert_eq!(s.columns.len(), 2);
    assert!(s.columns[0].meta.long_name.is_empty(), "no header row");
    assert_eq!(s.columns[1].to_f64_vec(), vec![0.0, 1.0, 4.0]);

    let first = import_file(&path).unwrap();
    assert_eq!(first.name, items[0].name);
}

#[test]
fn xlsx_single_sheet_is_named_after_the_file() {
    let path = tmp("single.xlsx");
    let mut wb = Workbook::new();
    let ws = wb.add_worksheet();
    ws.write_string(0, 0, "x").unwrap();
    ws.write_number(1, 0, 1.0).unwrap();
    wb.save(&path).unwrap();
    let items = import_all(&path).unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].name, "novaplot-io-single");
}

#[test]
fn xlsx_merged_header_and_formulas() {
    let path = tmp("merged.xlsx");
    let mut wb = Workbook::new();
    let ws = wb.add_worksheet();
    ws.write_string(0, 0, "t").unwrap();
    ws.merge_range(0, 1, 0, 2, "Voltage", &Format::new())
        .unwrap();
    ws.write_string(1, 0, "s").unwrap();
    ws.write_string(1, 1, "V").unwrap();
    ws.write_string(1, 2, "mV").unwrap();
    for r in 2..5u32 {
        ws.write_number(r, 0, f64::from(r)).unwrap();
        ws.write_number(r, 1, 1.0).unwrap();
    }
    ws.write_formula(2, 2, Formula::new("=B3*1000").set_result("1000"))
        .unwrap();
    ws.write_formula(3, 2, Formula::new("=B4*1000").set_result("1000"))
        .unwrap();
    // No cached result, as written by programs that do not calculate.
    ws.set_formula_result_default("");
    ws.write_formula(4, 2, Formula::new("=B5*1000")).unwrap();
    wb.save(&path).unwrap();

    let imp = import_file(&path).unwrap();
    let names: Vec<&str> = imp
        .columns
        .iter()
        .map(|c| c.meta.long_name.as_str())
        .collect();
    assert_eq!(names, ["t", "Voltage", "Voltage"]);
    assert_eq!(imp.columns[2].meta.units, "mV");
    let c = &imp.columns[2];
    assert_eq!(
        c.get(0).unwrap(),
        Value::F64(1000.0),
        "cached formula value"
    );
    assert!(c.is_missing(2), "formula without cached value");
    assert!(
        imp.warnings.iter().any(|w| w.contains("formula")),
        "{:?}",
        imp.warnings
    );
}

/// Rewrites `xl/workbook.xml` of an xlsx file to use the 1904 date system.
fn set_1904(path: &PathBuf) {
    let bytes = std::fs::read(path).unwrap();
    let mut zin = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut out = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
    for i in 0..zin.len() {
        let mut f = zin.by_index(i).unwrap();
        let name = f.name().unwrap().into_owned();
        let mut data = Vec::new();
        f.read_to_end(&mut data).unwrap();
        if name == "xl/workbook.xml" {
            let xml = String::from_utf8(data).unwrap();
            assert!(xml.contains("<workbookPr"));
            data = xml
                .replacen("<workbookPr", "<workbookPr date1904=\"1\"", 1)
                .into_bytes();
        }
        out.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        out.write_all(&data).unwrap();
    }
    out.finish().unwrap();
}

#[test]
fn xlsx_1904_date_system() {
    let path = tmp("d1904.xlsx");
    let mut wb = Workbook::new();
    let ws = wb.add_worksheet();
    let date = Format::new().set_num_format("yyyy-mm-dd");
    ws.write_string(0, 0, "day").unwrap();
    // 2024-01-02 is serial 45293 in the 1900 system and 45293 - 1462 in the 1904 system.
    ws.write_number_with_format(1, 0, 45_293.0 - 1462.0, &date)
        .unwrap();
    ws.write_number_with_format(2, 0, 45_294.5 - 1462.0, &date)
        .unwrap();
    wb.save(&path).unwrap();
    set_1904(&path);

    let imp = import_file(&path).unwrap();
    let c = &imp.columns[0];
    assert_eq!(c.data_type(), DataType::DateTime);
    assert_eq!(c.get(0).unwrap(), Value::DateTime(ts("2024-01-02")));
    assert_eq!(
        c.get(1).unwrap(),
        Value::DateTime(ts("2024-01-03T12:00:00"))
    );
}

const ODS_CONTENT: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<office:document-content
  xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0"
  xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0"
  xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0"
  office:version="1.2">
 <office:body>
  <office:spreadsheet>
   <table:table table:name="Messung">
    <table:table-row table:number-rows-repeated="2"><table:table-cell table:number-columns-repeated="3"/></table:table-row>
    <table:table-row><table:table-cell/><table:table-cell office:value-type="string"><text:p>Datum</text:p></table:table-cell><table:table-cell office:value-type="string"><text:p>Temperatur</text:p></table:table-cell></table:table-row>
    <table:table-row><table:table-cell/><table:table-cell/><table:table-cell office:value-type="string"><text:p>°C</text:p></table:table-cell></table:table-row>
    <table:table-row><table:table-cell/><table:table-cell office:value-type="date" office:date-value="2024-03-01T08:00:00"><text:p>01.03.24</text:p></table:table-cell><table:table-cell office:value-type="float" office:value="21.5"><text:p>21,5</text:p></table:table-cell></table:table-row>
    <table:table-row><table:table-cell/><table:table-cell office:value-type="date" office:date-value="2024-03-02"><text:p>02.03.24</text:p></table:table-cell><table:table-cell/></table:table-row>
    <table:table-row><table:table-cell/><table:table-cell office:value-type="date" office:date-value="2024-03-03T08:00:00"><text:p>03.03.24</text:p></table:table-cell><table:table-cell office:value-type="float" office:value="-3"><text:p>-3</text:p></table:table-cell></table:table-row>
   </table:table>
  </office:spreadsheet>
 </office:body>
</office:document-content>
"#;

const ODS_MANIFEST: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<manifest:manifest xmlns:manifest="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0" manifest:version="1.2">
 <manifest:file-entry manifest:full-path="/" manifest:media-type="application/vnd.oasis.opendocument.spreadsheet"/>
 <manifest:file-entry manifest:full-path="content.xml" manifest:media-type="text/xml"/>
</manifest:manifest>
"#;

#[test]
fn ods_import() {
    let path = tmp("messung.ods");
    let mut z = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
    let stored =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (name, data) in [
        ("mimetype", "application/vnd.oasis.opendocument.spreadsheet"),
        ("META-INF/manifest.xml", ODS_MANIFEST),
        ("content.xml", ODS_CONTENT),
    ] {
        z.start_file(name, stored).unwrap();
        z.write_all(data.as_bytes()).unwrap();
    }
    z.finish().unwrap();

    let items = import_all(&path).unwrap();
    assert_eq!(items.len(), 1);
    let imp = &items[0];
    assert_eq!(imp.name, "novaplot-io-messung");
    assert_eq!(meta(&imp.metadata, "sheet"), Some("Messung"));
    assert_eq!(imp.columns.len(), 2);
    let (d, t) = (&imp.columns[0], &imp.columns[1]);
    assert_eq!(d.meta.long_name, "Datum");
    assert_eq!(t.meta.long_name, "Temperatur");
    assert_eq!(t.meta.units, "°C");
    assert_eq!(d.data_type(), DataType::DateTime);
    assert_eq!(
        d.get(0).unwrap(),
        Value::DateTime(ts("2024-03-01T08:00:00"))
    );
    assert_eq!(d.get(1).unwrap(), Value::DateTime(ts("2024-03-02")));
    assert_eq!(t.get(0).unwrap(), Value::F64(21.5));
    assert!(t.is_missing(1));
    assert_eq!(t.get(2).unwrap(), Value::F64(-3.0));
}

/// Columns with names, units, missing values, text and dates.
fn sample_columns() -> Vec<Column> {
    let meta = |short: &str, long: &str, units: &str| ColumnMeta {
        short_name: short.into(),
        long_name: long.into(),
        units: units.into(),
        ..ColumnMeta::default()
    };
    let mut when = Column::new(DataType::DateTime);
    for v in [
        Value::DateTime(ts("2024-01-02T10:30:00")),
        Value::Missing,
        Value::DateTime(ts("1999-12-31T23:59:59.25")),
    ] {
        when.push(v).unwrap();
    }
    let mut label = Column::new(DataType::Text);
    for v in [Value::text("a, \"b\""), Value::text("c"), Value::Missing] {
        label.push(v).unwrap();
    }
    vec![
        Column::from_f64(vec![0.0, 0.5, 1.0]).with_meta(meta("A", "Time", "s")),
        Column::from_f64(vec![1.5, f64::NAN, -2.25e-7]).with_meta(meta("B", "Voltage", "V")),
        label.with_meta(meta("C", "Label", "")),
        when.with_meta(meta("D", "When", "")),
    ]
}

fn assert_same(got: &[Column], want: &[Column]) {
    assert_eq!(got.len(), want.len());
    for (g, w) in got.iter().zip(want) {
        assert_eq!(g.meta.long_name, w.meta.long_name);
        assert_eq!(g.meta.units, w.meta.units, "{}", w.meta.long_name);
        assert_eq!(g.data_type(), w.data_type(), "{}", w.meta.long_name);
        assert_eq!(g.len(), w.len(), "{}", w.meta.long_name);
        for i in 0..w.len() {
            let (gv, wv) = (g.get(i).unwrap(), w.get(i).unwrap());
            match (&gv, &wv) {
                // Text cells that were missing come back as empty text.
                (Value::Text(s), Value::Missing) => assert!(s.is_empty()),
                _ if w.is_missing(i) => assert!(g.is_missing(i), "{} row {i}", w.meta.long_name),
                _ => assert_eq!(gv, wv, "{} row {i}", w.meta.long_name),
            }
        }
    }
}

#[test]
fn xlsx_round_trip() {
    let path = tmp("round.xlsx");
    let cols = sample_columns();
    let other = vec![Column::from_f64(vec![3.0, 4.0])];
    export_xlsx(&[("Data", &cols), ("Data", &other)], &path).unwrap();
    let items = import_all(&path).unwrap();
    assert_eq!(items.len(), 2);
    assert_eq!(meta(&items[1].metadata, "sheet"), Some("Data (2)"));
    assert_same(&items[0].columns, &cols);
    assert!(items[0].warnings.is_empty(), "{:?}", items[0].warnings);
    assert_eq!(items[1].columns[0].to_f64_vec(), vec![3.0, 4.0]);
    assert!(items[1].columns[0].meta.long_name.is_empty());
}

#[test]
fn csv_round_trip() {
    let path = tmp("round.csv");
    let cols = sample_columns();
    export_csv(&cols, &path, &CsvExportOptions::default()).unwrap();
    let imp = import_file(&path).unwrap();
    assert_same(&imp.columns, &cols);
}

#[test]
fn csv_export_with_decimal_comma() {
    let path = tmp("comma.csv");
    let cols = sample_columns();
    let opts = CsvExportOptions {
        delimiter: b';',
        decimal_comma: true,
        ..CsvExportOptions::default()
    };
    export_csv(&cols, &path, &opts).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines[0], "Time;Voltage;Label;When");
    assert_eq!(lines[1], "s;V;;");
    assert_eq!(lines[2], "0;1,5;\"a, \"\"b\"\"\";2024-01-02 10:30:00");
    assert_eq!(lines[3], "0,5;;c;");
    let imp = import_file(&path).unwrap();
    assert_same(&imp.columns, &cols);

    // Without names and units rows.
    let bare = CsvExportOptions {
        long_names: false,
        units: false,
        ..CsvExportOptions::default()
    };
    let path = tmp("bare.csv");
    export_csv(&cols[..2], &path, &bare).unwrap();
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        "0,1.5\n0.5,\n1,-0.000000225\n"
    );
}

#[test]
fn errors() {
    assert!(matches!(
        import_all(&tmp("missing.xlsx")),
        Err(novaplot_io::IoError::Io(..))
    ));
    let bad = tmp("bad.xlsx");
    std::fs::write(&bad, "not a zip").unwrap();
    assert!(matches!(
        import_all(&bad),
        Err(novaplot_io::IoError::Format(_))
    ));
    assert!(matches!(
        import_all(&tmp("x.pdf")),
        Err(novaplot_io::IoError::Unsupported(_))
    ));
}

#[test]
fn date_cells_outside_the_timestamp_range_keep_their_number() {
    // Serial 1,000,000 is in the year 4637 and 2,958,465 is 9999-12-31: both are beyond the
    // nanosecond timestamps (year 2262); -5 is before the epoch of the date system.
    let path = tmp("far-dates.xlsx");
    let mut wb = Workbook::new();
    let ws = wb.add_worksheet();
    let date = Format::new().set_num_format("yyyy-mm-dd");
    ws.write_string(0, 0, "d").unwrap();
    for (r, v) in [(1, 1_000_000.0), (2, 2_958_465.5), (3, -5.0)] {
        ws.write_number_with_format(r, 0, v, &date).unwrap();
    }
    wb.save(&path).unwrap();
    let imp = import_file(&path).unwrap();
    let c = &imp.columns[0];
    assert_eq!(c.data_type(), DataType::F64);
    assert_eq!(c.to_f64_vec(), vec![1_000_000.0, 2_958_465.5, -5.0]);
}

/// Replaces the first worksheet of an xlsx file by `sheet_xml`.
fn replace_sheet_xml(path: &PathBuf, sheet_xml: &str) {
    let bytes = std::fs::read(path).unwrap();
    let mut zin = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut out = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
    for i in 0..zin.len() {
        let mut f = zin.by_index(i).unwrap();
        let name = f.name().unwrap().into_owned();
        let mut data = Vec::new();
        f.read_to_end(&mut data).unwrap();
        if name == "xl/worksheets/sheet1.xml" {
            data = sheet_xml.as_bytes().to_vec();
        }
        out.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        out.write_all(&data).unwrap();
    }
    out.finish().unwrap();
}

#[test]
fn xlsx_shared_formulas_without_results_are_reported() {
    // Excel writes a formula filled down a column as one shared formula: an anchor cell with
    // the text and derived cells with only the shared index.
    let path = tmp("shared.xlsx");
    let mut wb = Workbook::new();
    wb.add_worksheet().write_string(0, 0, "x").unwrap();
    wb.save(&path).unwrap();
    let rows = [
        r#"<row r="1"><c r="A1" t="inlineStr"><is><t>x</t></is></c><c r="B1" t="inlineStr"><is><t>y</t></is></c></row>"#,
        r#"<row r="2"><c r="A2"><v>1</v></c><c r="B2"><f t="shared" ref="B2:B5" si="0">A2*2</f><v>2</v></c></row>"#,
        r#"<row r="3"><c r="A3"><v>2</v></c><c r="B3"><f t="shared" si="0"/><v>4</v></c></row>"#,
        r#"<row r="4"><c r="A4"><v>3</v></c><c r="B4"><f t="shared" si="0"/></c></row>"#,
        r#"<row r="5"><c r="A5"><v>4</v></c><c r="B5"><f t="shared" si="0"/><v></v></c></row>"#,
    ];
    let xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>{}</sheetData></worksheet>"#,
        rows.concat()
    );
    replace_sheet_xml(&path, &xml);
    let imp = import_file(&path).unwrap();
    let y = &imp.columns[1];
    assert_eq!(y.meta.long_name, "y");
    assert_eq!(y.get(0).unwrap(), Value::F64(2.0));
    assert_eq!(y.get(1).unwrap(), Value::F64(4.0));
    assert!(y.is_missing(2) && y.is_missing(3));
    assert!(
        imp.warnings
            .iter()
            .any(|w| w.starts_with("2 formula cell(s) have no stored result")),
        "{:?}",
        imp.warnings
    );
}

/// A cell of a generated test sheet.
#[derive(Debug, Clone)]
enum TestCell {
    Empty,
    Number(f64),
    Date(f64),
    Text(String),
    Error,
}

fn test_cell() -> impl proptest::strategy::Strategy<Value = TestCell> {
    use proptest::prelude::*;
    prop_oneof![
        Just(TestCell::Empty),
        (-1e300..1e300f64).prop_map(TestCell::Number),
        (-1e3..1e7f64).prop_map(TestCell::Date),
        "[a-z0-9 ,.:/#-]{0,8}".prop_map(TestCell::Text),
        Just(TestCell::Error),
    ]
}

/// A file name part that differs between the cases of a property test.
fn case_id<T: std::fmt::Debug>(v: &T) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    format!("{v:?}").hash(&mut h);
    h.finish()
}

proptest::proptest! {
    #![proptest_config(proptest::prelude::ProptestConfig::with_cases(40))]

    #[test]
    fn spreadsheet_reader_never_panics(
        rows in proptest::collection::vec(proptest::collection::vec(test_cell(), 0..5), 0..8),
        merges in proptest::collection::vec((0u32..8, 0u16..5, 0u32..3, 0u16..3), 0..3),
    ) {
        let path = tmp(&format!("prop-{:x}.xlsx", case_id(&(&rows, &merges))));
        let mut wb = Workbook::new();
        let ws = wb.add_worksheet();
        let date = Format::new().set_num_format("yyyy-mm-dd hh:mm");
        for (r, row) in rows.iter().enumerate() {
            for (c, cell) in row.iter().enumerate() {
                let (r, c) = (r as u32, c as u16);
                match cell {
                    TestCell::Empty => {}
                    TestCell::Number(v) => {
                        ws.write_number(r, c, *v).unwrap();
                    }
                    TestCell::Date(v) => {
                        ws.write_number_with_format(r, c, *v, &date).unwrap();
                    }
                    TestCell::Text(s) => {
                        ws.write_string(r, c, s).unwrap();
                    }
                    TestCell::Error => {
                        ws.write_formula(r, c, Formula::new("=1/0").set_result("#DIV/0!"))
                            .unwrap();
                    }
                }
            }
        }
        let mut used: Vec<(u32, u16, u32, u16)> = Vec::new();
        for (r, c, h, w) in merges {
            let (r1, c1) = (r + h, c + w);
            let overlaps = used
                .iter()
                .any(|&(a, b, a1, b1)| r <= a1 && a <= r1 && c <= b1 && b <= c1);
            if (h, w) != (0, 0) && !overlaps {
                ws.merge_range(r, c, r1, c1, "m", &Format::new()).unwrap();
                used.push((r, c, r1, c1));
            }
        }
        wb.save(&path).unwrap();
        let _ = import_all(&path);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn spreadsheet_reader_never_panics_on_garbage(
        bytes in proptest::collection::vec(proptest::prelude::any::<u8>(), 0..64),
    ) {
        let path = tmp(&format!("garbage-{:x}.xlsx", case_id(&bytes)));
        std::fs::write(&path, &bytes).unwrap();
        proptest::prop_assert!(import_all(&path).is_err());
        let _ = std::fs::remove_file(&path);
    }
}
