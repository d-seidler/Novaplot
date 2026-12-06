//! Clipboard fixtures based on formats used by Excel, LibreOffice Calc, Google Sheets and
//! other spreadsheet and plotting programs.

use novaplot_io::clipboard::*;
use proptest::prelude::*;

fn table(rows: &[&[&str]]) -> ClipTable {
    ClipTable {
        rows: rows
            .iter()
            .map(|r| r.iter().map(|c| c.to_string()).collect())
            .collect(),
    }
}

// --- Excel for Windows: CF_HTML with header, German locale ---------------------------------

const EXCEL_WIN_HTML: &str = "Version:0.9\r\n\
StartHTML:0000000105\r\n\
EndHTML:0000002012\r\n\
StartFragment:0000001544\r\n\
EndFragment:0000001972\r\n\
\r\n\
<html xmlns:v=\"urn:schemas-microsoft-com:vml\"\r\n\
xmlns:o=\"urn:schemas-microsoft-com:office:office\"\r\n\
xmlns:x=\"urn:schemas-microsoft-com:office:excel\"\r\n\
xmlns=\"http://www.w3.org/TR/REC-html40\">\r\n\
\r\n\
<head>\r\n\
<meta http-equiv=Content-Type content=\"text/html; charset=utf-8\">\r\n\
<meta name=ProgId content=Excel.Sheet>\r\n\
<meta name=Generator content=\"Microsoft Excel 15\">\r\n\
<link id=Main-File rel=Main-File\r\n\
href=\"file:///C:/Users/x/AppData/Local/Temp/msohtmlclip1/01/clip.htm\">\r\n\
<style>\r\n\
<!--table\r\n\
\t{mso-displayed-decimal-separator:\"\\,\";\r\n\
\tmso-displayed-thousand-separator:\"\\.\";}\r\n\
td\t{padding-top:1px;\r\n\
\tmso-number-format:General;\r\n\
\twhite-space:nowrap;}\r\n\
.xl65\r\n\
\t{mso-number-format:\"0\\.00%\";}\r\n\
.xl66\r\n\
\t{white-space:normal;}\r\n\
-->\r\n\
</style>\r\n\
</head>\r\n\
\r\n\
<body link=\"#0563C1\" vlink=\"#954F72\">\r\n\
\r\n\
<table border=0 cellpadding=0 cellspacing=0 width=192 style='border-collapse:\r\n\
 collapse;width:144pt'>\r\n\
<!--StartFragment-->\r\n\
 <col width=64 span=3 style='width:48pt'>\r\n\
 <tr height=20 style='height:15.0pt'>\r\n\
  <td height=20 width=64 style='height:15.0pt;width:48pt'>Zeit</td>\r\n\
  <td width=64 style='width:48pt'>Spannung</td>\r\n\
  <td width=64 style='width:48pt'>Notiz</td>\r\n\
 </tr>\r\n\
 <tr height=20 style='height:15.0pt'>\r\n\
  <td height=20 align=right style='height:15.0pt' x:num>1</td>\r\n\
  <td align=right x:num=\"1234.5\">1.234,50</td>\r\n\
  <td></td>\r\n\
 </tr>\r\n\
 <tr height=40 style='height:30.0pt'>\r\n\
  <td height=40 align=right style='height:30.0pt' x:num>2</td>\r\n\
  <td class=xl65 align=right x:num=\"0.125\">12,50%</td>\r\n\
  <td class=xl66 width=64 style='width:48pt'>Zeile 1<br>\r\n\
    Zeile 2 &amp; &lt;3&gt;</td>\r\n\
 </tr>\r\n\
<!--EndFragment-->\r\n\
</table>\r\n\
\r\n\
</body>\r\n\
\r\n\
</html>\r\n";

const EXCEL_WIN_TSV: &str =
    "Zeit\tSpannung\tNotiz\r\n1\t1.234,50\t\r\n2\t12,50%\t\"Zeile 1\nZeile 2 & <3>\"\r\n";

fn excel_win_expected() -> ClipTable {
    table(&[
        &["Zeit", "Spannung", "Notiz"],
        &["1", "1.234,50", ""],
        &["2", "12,50%", "Zeile 1\nZeile 2 & <3>"],
    ])
}

#[test]
fn excel_windows_both_flavours() {
    assert_eq!(parse_html_table(EXCEL_WIN_HTML), Some(excel_win_expected()));
    assert_eq!(parse_tsv(EXCEL_WIN_TSV), excel_win_expected());
    let t = parse_clipboard(Some(EXCEL_WIN_TSV), Some(EXCEL_WIN_HTML));
    assert_eq!(t, excel_win_expected());
    assert!(detect_decimal_comma(&t));
    assert_eq!(parse_number(&t.rows[1][1], true), Some(1234.5));
    assert_eq!(parse_number(&t.rows[2][1], true), Some(0.125));
}

#[test]
fn excel_tsv_quoting() {
    // Tab and doubled quotes inside a quoted cell; empty trailing cells omitted on row 2.
    let t = parse_tsv("\"a\tb\"\t\"say \"\"hi\"\"\"\tc\r\nx\r\n");
    assert_eq!(t, table(&[&["a\tb", "say \"hi\"", "c"], &["x", "", ""]]));
}

// --- Excel for Mac: plain HTML, merged cells, entities, spacer row ---------------------------

const EXCEL_MAC_HTML: &str = "<html xmlns:o=\"urn:schemas-microsoft-com:office:office\"\n\
xmlns:x=\"urn:schemas-microsoft-com:office:excel\"\n\
xmlns=\"http://www.w3.org/TR/REC-html40\">\n\
<head>\n\
<meta name=ProgId content=Excel.Sheet>\n\
<meta name=Generator content=\"Microsoft Excel 16\">\n\
<style>\n\
<!--table {mso-displayed-decimal-separator:\"\\.\"; mso-displayed-thousand-separator:\"\\,\";}\n\
.xl63 {mso-number-format:\"\\@\";}\n\
-->\n\
</style>\n\
<!--[if gte mso 9]><xml>\n\
 <x:ExcelWorkbook><x:ExcelWorksheets><x:ExcelWorksheet><x:Name>Sheet1</x:Name>\n\
 </x:ExcelWorksheet></x:ExcelWorksheets></x:ExcelWorkbook>\n\
</xml><![endif]-->\n\
</head>\n\
<body link=\"#0563C1\" vlink=\"#954F72\">\n\
<table border=0 cellpadding=0 cellspacing=0 width=256 style='border-collapse:collapse;width:192pt'>\n\
 <col width=64 span=4 style='width:48pt'>\n\
 <tr height=21 style='height:16.0pt'>\n\
  <td colspan=2 height=21 class=xl64 width=128 style='height:16.0pt;width:96pt'>Merged&nbsp;title</td>\n\
  <td width=64 style='width:48pt'>T&#252;r &#x3bc;m</td>\n\
  <td width=64 style='width:48pt'></td>\n\
 </tr>\n\
 <tr height=21 style='height:16.0pt'>\n\
  <td height=21 align=right style='height:16.0pt'>1,234.5</td>\n\
  <td align=right>&#8722;0.5</td>\n\
  <td class=xl63>2024-10-24</td>\n\
  <td align=right>1.5E-03</td>\n\
 </tr>\n\
 <![if supportMisalignedColumns]>\n\
 <tr height=0 style='display:none'>\n\
  <td width=64 style='width:48pt'></td>\n\
  <td width=64 style='width:48pt'></td>\n\
 </tr>\n\
 <![endif]>\n\
</table>\n\
</body>\n\
</html>\n";

#[test]
fn excel_mac_html() {
    let t = parse_html_table(EXCEL_MAC_HTML).unwrap();
    assert_eq!(
        t,
        table(&[
            &["Merged\u{a0}title", "", "Tür μm", ""],
            &["1,234.5", "\u{2212}0.5", "2024-10-24", "1.5E-03"],
        ])
    );
    assert!(!detect_decimal_comma(&t));
    assert_eq!(parse_number(&t.rows[1][0], false), Some(1234.5));
    assert_eq!(parse_number(&t.rows[1][1], false), Some(-0.5));
    assert_eq!(parse_number(&t.rows[1][2], false), None, "dates stay text");
    assert_eq!(parse_number(&t.rows[1][3], false), Some(1.5e-3));
}

#[test]
fn excel_mac_legacy_cr_line_ends() {
    // Excel 2011 for Mac ended rows with a lone CR.
    let t = parse_tsv("a\tb\r1\t2\r\"x\ry\"\t3\r");
    assert_eq!(t, table(&[&["a", "b"], &["1", "2"], &["x\ry", "3"]]));
}

// --- LibreOffice Calc: empty cells as <br>, rowspan, sdval -----------------------------------

const LIBREOFFICE_HTML: &str = "<!DOCTYPE HTML PUBLIC \"-//W3C//DTD HTML 4.0 Transitional//EN\">\n\
\n\
<html>\n\
<head>\n\
\t<meta http-equiv=\"content-type\" content=\"text/html; charset=utf-8\"/>\n\
\t<title></title>\n\
\t<meta name=\"generator\" content=\"LibreOffice 7.6.4.1 (Linux)\"/>\n\
\t<style type=\"text/css\">\n\
\t\tbody,div,table,thead,tbody,tfoot,tr,th,td,p { font-family:\"Liberation Sans\"; font-size:x-small }\n\
\t\ta.comment-indicator:hover + comment { background:#ffd; position:absolute; display:block; border:1px solid black; padding:0.5em;  }\n\
\t\tcomment { display:none;  }\n\
\t</style>\n\
</head>\n\
\n\
<body>\n\
<table cellspacing=\"0\" border=\"0\">\n\
\t<colgroup width=\"85\"></colgroup>\n\
\t<colgroup span=\"2\" width=\"100\"></colgroup>\n\
\t<tr>\n\
\t\t<td height=\"17\" align=\"left\">Probe</td>\n\
\t\t<td align=\"left\">Wert</td>\n\
\t\t<td align=\"left\">Datum</td>\n\
\t</tr>\n\
\t<tr>\n\
\t\t<td height=\"17\" align=\"left\">A</td>\n\
\t\t<td align=\"right\" sdval=\"1234.5\" sdnum=\"1031;0;#.##0,00\">1.234,50</td>\n\
\t\t<td align=\"right\" sdval=\"45589\" sdnum=\"1031;1031;TT.MM.JJJJ\">24.10.2024</td>\n\
\t</tr>\n\
\t<tr>\n\
\t\t<td height=\"17\" align=\"left\">B</td>\n\
\t\t<td align=\"right\" sdval=\"-0.5\" sdnum=\"1031;0;0,0\">-0,5</td>\n\
\t\t<td align=\"left\"><br></td>\n\
\t</tr>\n\
\t<tr>\n\
\t\t<td rowspan=2 height=\"34\" align=\"left\" valign=middle>C<br>(merged)</td>\n\
\t\t<td align=\"right\" sdval=\"3\" sdnum=\"1031;\">3</td>\n\
\t\t<td align=\"left\"><br></td>\n\
\t</tr>\n\
\t<tr>\n\
\t\t<td align=\"right\" sdval=\"4\" sdnum=\"1031;\">4</td>\n\
\t\t<td align=\"left\">x</td>\n\
\t</tr>\n\
</table>\n\
<!-- ************************************************************************** -->\n\
</body>\n\
\n\
</html>\n";

#[test]
fn libreoffice_html() {
    let t = parse_html_table(LIBREOFFICE_HTML).unwrap();
    assert_eq!(
        t,
        table(&[
            &["Probe", "Wert", "Datum"],
            &["A", "1.234,50", "24.10.2024"],
            &["B", "-0,5", ""],
            &["C\n(merged)", "3", ""],
            &["", "4", "x"],
        ])
    );
    assert!(detect_decimal_comma(&t));
    assert_eq!(parse_number(&t.rows[2][1], true), Some(-0.5));
    assert_eq!(parse_number(&t.rows[1][2], true), None, "dates stay text");
}

#[test]
fn libreoffice_tsv() {
    let t = parse_tsv("Probe\tWert\r\nA\t1.234,50\r\n\"C\n(merged)\"\t3\r\n");
    assert_eq!(
        t,
        table(&[
            &["Probe", "Wert"],
            &["A", "1.234,50"],
            &["C\n(merged)", "3"]
        ])
    );
}

// --- Google Sheets: wrapper element, colspan, data attributes --------------------------------

const GOOGLE_HTML: &str = "<meta charset='utf-8'><google-sheets-html-origin><style type=\"text/css\"><!--td {border: 1px solid #cccccc;}br {mso-data-placement:same-cell;}--></style><table xmlns=\"http://www.w3.org/1999/xhtml\" cellspacing=\"0\" cellpadding=\"0\" dir=\"ltr\" border=\"1\" style=\"table-layout:fixed;font-size:10pt;font-family:Arial;width:0px;border-collapse:collapse;border:none\" data-sheets-root=\"1\"><colgroup><col width=\"100\"/><col width=\"100\"/><col width=\"100\"/></colgroup><tbody><tr style=\"height:21px;\"><td style=\"overflow:hidden;padding:2px 3px 2px 3px;vertical-align:bottom;\" data-sheets-value=\"{&quot;1&quot;:2,&quot;2&quot;:&quot;x&quot;}\">x</td><td style=\"overflow:hidden;padding:2px 3px 2px 3px;vertical-align:bottom;text-align:right;\" data-sheets-value=\"{&quot;1&quot;:3,&quot;3&quot;:1.5}\">1.5</td><td style=\"overflow:hidden;padding:2px 3px 2px 3px;vertical-align:bottom;\"></td></tr><tr style=\"height:21px;\"><td style=\"overflow:hidden;padding:2px 3px 2px 3px;vertical-align:bottom;\" rowspan=\"1\" colspan=\"2\" data-sheets-value=\"{&quot;1&quot;:2,&quot;2&quot;:&quot;a\\nb&quot;}\">a<br>b</td><td style=\"overflow:hidden;padding:2px 3px 2px 3px;vertical-align:bottom;text-align:right;\" data-sheets-value=\"{&quot;1&quot;:3,&quot;3&quot;:0.25}\" data-sheets-numberformat=\"{&quot;1&quot;:3,&quot;2&quot;:&quot;0%&quot;,&quot;3&quot;:1}\">25%</td></tr></tbody></table></google-sheets-html-origin>";

const GOOGLE_TSV: &str = "x\t1.5\t\r\n\"a\nb\"\t\t25%";

#[test]
fn google_sheets_html_and_tsv() {
    let expected = table(&[&["x", "1.5", ""], &["a\nb", "", "25%"]]);
    assert_eq!(parse_html_table(GOOGLE_HTML), Some(expected.clone()));
    assert_eq!(parse_tsv(GOOGLE_TSV), expected);
    let t = parse_clipboard(Some(GOOGLE_TSV), Some(GOOGLE_HTML));
    assert!(!detect_decimal_comma(&t));
    assert_eq!(parse_number(&t.rows[1][2], false), Some(0.25));
}

// --- Plain TSV with header rows ------------------------------------------------------------

#[test]
fn plain_tsv_with_header_rows() {
    // Long name, units, comments, then data; "--" marks missing values.
    let t = parse_tsv("Time\tVoltage\r\ns\tV\r\nmeasurement 1\r\n0\t1.5E-3\r\n1\t--\r\n2\t\r\n");
    assert_eq!(
        t,
        table(&[
            &["Time", "Voltage"],
            &["s", "V"],
            &["measurement 1", ""],
            &["0", "1.5E-3"],
            &["1", "--"],
            &["2", ""],
        ])
    );
    assert_eq!(parse_number(&t.rows[3][1], false), Some(1.5e-3));
    assert_eq!(parse_number(&t.rows[4][1], false), None);
}

// --- General -------------------------------------------------------------------------------

#[test]
fn clipboard_fallbacks() {
    assert_eq!(parse_clipboard(None, None), ClipTable::default());
    // HTML without a table (e.g. copied from a text editor) falls back to text.
    assert_eq!(
        parse_clipboard(Some("1\t2"), Some("<html><body><b>1 2</b></body></html>")),
        table(&[&["1", "2"]])
    );
    assert_eq!(parse_tsv(""), ClipTable::default());
    assert_eq!(parse_tsv("\u{feff}a\0"), table(&[&["a"]]));
}

#[test]
fn ragged_rows_are_padded() {
    assert_eq!(
        parse_tsv("a\nb\tc\td\ne\tf"),
        table(&[&["a", "", ""], &["b", "c", "d"], &["e", "f", ""]])
    );
    let html = "<table><tr><td>1<td>2<tr><td>3</table>";
    assert_eq!(
        parse_html_table(html),
        Some(table(&[&["1", "2"], &["3", ""]]))
    );
}

#[test]
fn unclosed_quote_is_literal() {
    assert_eq!(parse_tsv("\"abc\tdef\n"), table(&[&["\"abc", "def"]]));
}

#[test]
fn html_details() {
    let html = "<table><thead><tr><th>Name</th><th>Unit</th></tr></thead>\
        <tr><td><p>one</p><p>two</p></td><td>  spaced\n  out  </td></tr>\
        <tr><td>&unknown; &amp</td><td>a < b</td></tr></table><table><tr><td>second</td></tr></table>";
    assert_eq!(
        parse_html_table(html),
        Some(table(&[
            &["Name", "Unit"],
            &["one\ntwo", "spaced out"],
            &["&unknown; &amp", "a < b"],
        ]))
    );
    assert_eq!(parse_html_table("<p>no table</p>"), None);
}

#[test]
fn numbers() {
    let cases: &[(&str, bool, Option<f64>)] = &[
        ("1.5", false, Some(1.5)),
        ("1,5", true, Some(1.5)),
        ("1,5", false, None),
        ("1.5", true, None),
        ("1.234.567,89", true, Some(1_234_567.89)),
        ("1,234,567.89", false, Some(1_234_567.89)),
        ("1,23", false, None),
        ("12345", false, Some(12345.0)),
        ("1 234,5", true, Some(1234.5)),
        ("1\u{a0}234,5", true, Some(1234.5)),
        ("1\u{202f}234.5", false, Some(1234.5)),
        ("1'234.5", false, Some(1234.5)),
        ("\u{a0} +3 ", false, Some(3.0)),
        ("\u{2212}2,5", true, Some(-2.5)),
        ("-.5", false, Some(-0.5)),
        ("5.", false, Some(5.0)),
        ("12,5 %", true, Some(0.125)),
        ("50%", false, Some(0.5)),
        ("1,50E-03", true, Some(1.5e-3)),
        ("2e+3", false, Some(2000.0)),
        ("1E\u{2212}2", false, Some(0.01)),
        ("(1,234)", false, Some(-1234.0)),
        ("", false, None),
        ("-", false, None),
        ("e5", false, None),
        ("1e", false, None),
        ("inf", false, None),
        ("NaN", false, None),
        ("24.10.2024", true, None),
        ("24.10.2024", false, None),
        ("2024-10-24", false, None),
        ("10/24/2024", false, None),
        ("12:30", false, None),
        ("#DIV/0!", false, None),
        ("1 2", false, None),
    ];
    for &(s, comma, want) in cases {
        assert_eq!(parse_number(s, comma), want, "{s:?} comma={comma}");
    }
}

#[test]
fn decimal_comma_detection() {
    assert!(detect_decimal_comma(&table(&[
        &["x", "1,5"],
        &["2", "1.234,5"]
    ])));
    assert!(!detect_decimal_comma(&table(&[&["x", "1.5"], &["2", "3"]])));
    // Only ambiguous cells: thousands separators or integers. Default is point.
    assert!(!detect_decimal_comma(&table(&[&["1,234", "1.234", "7"]])));
    assert!(!detect_decimal_comma(&ClipTable::default()));
    // A zero is never followed by a thousands separator.
    assert!(detect_decimal_comma(&table(&[&["0,125"], &["11,125"]])));
    assert!(detect_decimal_comma(&table(&[&["-0,125"], &["11,125"]])));
    assert!(!detect_decimal_comma(&table(&[
        &["0.125"],
        &["0,125"],
        &["1.5"]
    ])));
    assert!(!detect_decimal_comma(&table(&[&["0.125"], &["11.125"]])));
}

#[test]
fn writers() {
    let t = table(&[&["a b", "x\ny"], &["q\"", ""]]);
    assert_eq!(write_tsv(&t), "a b\t\"x\ny\"\r\n\"q\"\"\"\t\r\n");
    let h = write_html(&t);
    assert!(h.contains("<tr><td>a b</td><td>x<br>y</td></tr><tr><td>q&quot;</td><td></td></tr>"));
}

fn cell() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9 \t\n\r\"<>&;#,.%äµ\u{a0}\u{2212}]{0,8}"
}

fn rect_table() -> impl Strategy<Value = ClipTable> {
    (1usize..5, 1usize..5).prop_flat_map(|(r, c)| {
        prop::collection::vec(prop::collection::vec(cell(), c), r)
            .prop_map(|rows| ClipTable { rows })
    })
}

proptest! {
    #[test]
    fn tsv_round_trip(t in rect_table()) {
        prop_assert_eq!(parse_tsv(&write_tsv(&t)), t);
    }

    #[test]
    fn html_round_trip(t in rect_table()) {
        prop_assert_eq!(parse_html_table(&write_html(&t)), Some(t));
    }

    #[test]
    fn parsers_never_panic(s in "\\PC{0,64}") {
        let _ = parse_tsv(&s);
        let _ = parse_html_table(&s);
        let _ = parse_number(&s, true);
        let _ = parse_number(&s, false);
    }

    #[test]
    fn html_scanner_never_panics_on_tag_soup(s in "[<>/=\"'a-z&;#!\\- tdr]{0,64}") {
        let _ = parse_html_table(&s);
        let _ = html_header_rows(&s);
    }
}

// --- Header rows written by Novaplot's "Copy with headers" ---------------------------------

#[test]
fn header_rows_survive_the_html_round_trip() {
    let t = table(&[
        &["Time", "Voltage"],
        &["s", "mV"],
        &["0", "1.5"],
        &["1", "2"],
    ]);
    let html = write_html_with_headers(&t, &["long_name", "units"]);
    assert!(html.contains("<th>Time</th>"), "{html}");
    assert_eq!(parse_html_table(&html), Some(t.clone()));
    assert_eq!(
        html_header_rows(&html),
        Some(vec!["long_name".to_string(), "units".to_string()])
    );
    // Plain tables (Novaplot "Copy", other programs) carry no header information.
    assert_eq!(html_header_rows(&write_html(&t)), None);
    assert_eq!(html_header_rows(EXCEL_WIN_HTML), None);
    assert_eq!(html_header_rows("no table"), None);
    // A CF_HTML-style prefix and a tag that only starts like `<table` are skipped.
    let wrapped = format!("Version:0.9\r\n<tablex></tablex>{html}");
    assert_eq!(html_header_rows(&wrapped).map(|h| h.len()), Some(2));
}

#[test]
fn stray_equals_before_a_multibyte_character_does_not_panic() {
    // A stray `=` with a value, followed directly by a non-ASCII character, in a tag.
    let _ = parse_html_table("<table><tr><td a=b =x\u{172a}y>1</td></tr></table>");
    let _ = parse_html_table("<td ==\u{172a}>");
}

#[test]
fn huge_html_grid_is_an_error_not_an_allocation() {
    // 200 cells of colspan 1000 make one row 200 000 wide; 1000 more rows would pad to
    // 2·10^8 cells (several GB) although the HTML is a few kB.
    let mut html = String::from("<table><tr>");
    html.push_str(&"<td colspan=1000>x</td>".repeat(200));
    html.push_str(&"<tr><td>1".repeat(1000));
    html.push_str("</table>");
    assert!(try_parse_html_table(&html).is_err());
    assert_eq!(parse_html_table(&html), None);
    // Falls back to the plain text.
    assert_eq!(
        parse_clipboard(Some("1\t2"), Some(&html)),
        table(&[&["1", "2"]])
    );
    // Spans alone: 101 cells of 1000 × 1000.
    let spans = format!(
        "<table><tr>{}</table>",
        "<td colspan=1000 rowspan=1000>".repeat(101)
    );
    assert!(try_parse_html_table(&spans).is_err());
    // A large table within the limit still parses.
    let ok = "<table><tr><td colspan=1000 rowspan=1000>a</table>";
    let t = parse_html_table(ok).unwrap();
    assert_eq!((t.rows.len(), t.width()), (1000, 1000));
}
