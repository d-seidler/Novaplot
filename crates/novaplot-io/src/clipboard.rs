//! Clipboard table formats used by spreadsheet and plotting programs, including Excel,
//! LibreOffice Calc and Google Sheets.
//!
//! Spreadsheets put a cell range on the clipboard twice: as tab-separated text and as an
//! HTML `<table>`. [`parse_clipboard`] takes both and prefers the HTML, which keeps empty
//! cells and line breaks more reliably. [`write_tsv`] and [`write_html`] produce both
//! flavours for copying. Cells stay text here; [`parse_number`] and
//! [`detect_decimal_comma`] help turning them into numbers.
//!
//! The GUI layer reads and writes the system clipboard; this module only sees strings.
//! Platform wrappers (the Windows `CF_HTML` header with `StartHTML:` offsets) are tolerated
//! on input, because everything outside the first `<table>` is ignored, but not produced.

/// A rectangular block of cells as text, row-major. Rows may be ragged in the input; the parser pads them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ClipTable {
    /// Cell texts, one vector per row. After parsing, all rows have the same length.
    pub rows: Vec<Vec<String>>,
}

impl ClipTable {
    /// Number of columns (length of the longest row).
    pub fn width(&self) -> usize {
        self.rows.iter().map(Vec::len).max().unwrap_or(0)
    }

    /// Pads all rows with empty cells to the length of the longest row.
    pub fn pad(&mut self) {
        let w = self.width();
        for r in &mut self.rows {
            r.resize(w, String::new());
        }
    }
}

/// Prefers HTML (more reliable for empty cells and line breaks) when it contains a table; falls back to plain text.
pub fn parse_clipboard(text: Option<&str>, html: Option<&str>) -> ClipTable {
    if let Some(t) = html.and_then(parse_html_table) {
        return t;
    }
    text.map(parse_tsv).unwrap_or_default()
}

// ---------------------------------------------------------------------------------------
// Tab-separated text
// ---------------------------------------------------------------------------------------

/// Parses tab-separated clipboard text.
///
/// Rows end with CRLF, LF or a lone CR (old Mac Excel); one terminator at the very end does
/// not start a new row. A cell starting with `"` is quoted: it runs to the next `"` that is
/// not doubled and may contain tabs and line breaks. A quote that is never closed is taken
/// literally. A leading byte order mark and trailing NUL characters are removed.
pub fn parse_tsv(text: &str) -> ClipTable {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let text = text.trim_end_matches('\0');
    let mut t = ClipTable::default();
    if text.is_empty() {
        return t;
    }
    let b = text.as_bytes();
    let mut row = Vec::new();
    let mut i = 0;
    loop {
        let (field, next) = if b.get(i) == Some(&b'"') {
            quoted_field(text, i).unwrap_or_else(|| unquoted_field(text, i))
        } else {
            unquoted_field(text, i)
        };
        row.push(field);
        i = next;
        match b.get(i) {
            None => {
                t.rows.push(row);
                break;
            }
            Some(b'\t') => i += 1,
            Some(&c) => {
                i += if c == b'\r' && b.get(i + 1) == Some(&b'\n') {
                    2
                } else {
                    1
                };
                t.rows.push(std::mem::take(&mut row));
                if i >= b.len() {
                    break;
                }
            }
        }
    }
    t.pad();
    t
}

/// Field up to the next tab or line break.
fn unquoted_field(text: &str, start: usize) -> (String, usize) {
    let end = text[start..]
        .find(['\t', '\r', '\n'])
        .map_or(text.len(), |p| start + p);
    (text[start..end].to_string(), end)
}

/// Quoted field starting at the `"` at `start`; `None` if the quote is never closed.
/// Text between the closing quote and the next delimiter is appended literally.
fn quoted_field(text: &str, start: usize) -> Option<(String, usize)> {
    let mut s = String::new();
    let mut j = start + 1;
    loop {
        let q = j + text[j..].find('"')?;
        s.push_str(&text[j..q]);
        if text[q + 1..].starts_with('"') {
            s.push('"');
            j = q + 2;
        } else {
            j = q + 1;
            break;
        }
    }
    let (rest, end) = unquoted_field(text, j);
    s.push_str(&rest);
    Some((s, end))
}

/// Writes tab-separated text as Excel does: every row ends with CRLF, and cells containing
/// tabs, line breaks or quotes are quoted with `""` escapes.
pub fn write_tsv(t: &ClipTable) -> String {
    let mut out = String::new();
    for row in &t.rows {
        for (j, cell) in row.iter().enumerate() {
            if j > 0 {
                out.push('\t');
            }
            if cell.contains(['\t', '\n', '\r', '"']) {
                out.push('"');
                out.push_str(&cell.replace('"', "\"\""));
                out.push('"');
            } else {
                out.push_str(cell);
            }
        }
        out.push_str("\r\n");
    }
    out
}

// ---------------------------------------------------------------------------------------
// HTML tables
// ---------------------------------------------------------------------------------------

/// Whitespace that HTML collapses (not NBSP).
fn is_html_ws(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\r' | '\x0c')
}

/// Writes a minimal HTML document with one `<table>`, as Excel, Calc and Word accept it.
///
/// Line breaks become `<br>`; tabs, carriage returns and spaces that HTML would collapse are
/// written as numeric character references so that [`parse_html_table`] restores them.
pub fn write_html(t: &ClipTable) -> String {
    write_html_with_headers(t, &[])
}

/// Attribute of the `<table>` that names the header rows written by
/// [`write_html_with_headers`].
const HEADERS_ATTR: &str = "data-novaplot-headers";

/// [`write_html`] for a table whose first `headers.len()` rows are column header rows
/// (e.g. `long_name`, `units`). Their kinds are stored in an attribute of the `<table>`, so that
/// [`html_header_rows`] can tell them apart from values when the table is pasted back into
/// Novaplot; other programs ignore the attribute. The header cells are written as `<th>`.
/// Header names must consist of letters, digits and `_`.
pub fn write_html_with_headers(t: &ClipTable, headers: &[&str]) -> String {
    let mut out = String::from(
        "<html><head><meta http-equiv=\"Content-Type\" content=\"text/html; charset=utf-8\">\
         </head><body><table",
    );
    if !headers.is_empty() {
        out.push_str(&format!(" {HEADERS_ATTR}=\"{}\"", headers.join(" ")));
    }
    out.push('>');
    write_rows(&mut out, t, headers.len());
    out.push_str("</table></body></html>");
    out
}

/// The header row kinds stored by [`write_html_with_headers`] in clipboard HTML, in row
/// order; `None` if the first table carries none (e.g. HTML from another program).
pub fn html_header_rows(html: &str) -> Option<Vec<String>> {
    let lower = html.to_ascii_lowercase();
    let mut from = 0;
    while let Some(p) = lower[from..].find("<table") {
        let start = from + p;
        if let Some((tag, _)) = parse_tag(html, start)
            && tag.name == "table"
        {
            let (_, v) = tag.attrs.iter().find(|(k, _)| k == HEADERS_ATTR)?;
            let rows: Vec<String> = v.split_whitespace().map(str::to_owned).collect();
            return (!rows.is_empty()).then_some(rows);
        }
        from = start + 1;
    }
    None
}

/// Writes the `<tr>` rows of `t`; the first `header_rows` rows use `<th>` cells.
fn write_rows(out: &mut String, t: &ClipTable, header_rows: usize) {
    for (i, row) in t.rows.iter().enumerate() {
        let td = if i < header_rows { "th" } else { "td" };
        out.push_str("<tr>");
        for cell in row {
            out.push_str(&format!("<{td}>"));
            let chars: Vec<char> = cell.chars().collect();
            for (k, &c) in chars.iter().enumerate() {
                match c {
                    '&' => out.push_str("&amp;"),
                    '<' => out.push_str("&lt;"),
                    '>' => out.push_str("&gt;"),
                    '"' => out.push_str("&quot;"),
                    '\n' => out.push_str("<br>"),
                    '\t' => out.push_str("&#9;"),
                    '\r' => out.push_str("&#13;"),
                    '\x0c' => out.push_str("&#12;"),
                    ' ' => {
                        let prev = k > 0 && !is_html_ws(chars[k - 1]);
                        let next = chars.get(k + 1).is_some_and(|&n| !is_html_ws(n));
                        out.push_str(if prev && next { " " } else { "&#32;" });
                    }
                    c => out.push(c),
                }
            }
            if cell.ends_with('\n') {
                // Browsers ignore one trailing `<br>` in a cell; the reader drops it too.
                out.push_str("<br>");
            }
            out.push_str(&format!("</{td}>"));
        }
        out.push_str("</tr>");
    }
}

/// Parses the first `<table>` in clipboard HTML; `None` if there is none or it has no rows.
///
/// Tolerant scanner, not a full HTML parser: it skips comments, declarations, `<style>`,
/// `<script>`, `<title>` and `<xml>` contents and Excel's hidden
/// `<![if supportMisalignedColumns]>` row; treats `<th>` like `<td>`; expands `colspan` and
/// `rowspan` with empty cells; turns `<br>` and paragraph starts inside a cell into `\n`
/// except one final `<br>` (which browsers do not render either);
/// collapses literal whitespace like a browser; decodes character references. Missing end
/// tags (`</td>`, `</tr>`) are implied. Nested tables contribute only their text.
///
/// A table whose padded grid (rows × widest row) would exceed [`MAX_HTML_CELLS`] gives
/// `None`; [`try_parse_html_table`] reports that case as an error instead.
pub fn parse_html_table(html: &str) -> Option<ClipTable> {
    try_parse_html_table(html).ok().flatten()
}

/// Largest padded grid (rows × columns) [`parse_html_table`] builds; spans in malicious or
/// broken HTML could otherwise ask for terabytes.
pub const MAX_HTML_CELLS: usize = 100_000_000;

/// Like [`parse_html_table`], but a table larger than [`MAX_HTML_CELLS`] is an
/// [`IoError::Format`](crate::IoError::Format) instead of `None`.
pub fn try_parse_html_table(html: &str) -> Result<Option<ClipTable>, crate::IoError> {
    let lower = html.to_ascii_lowercase();
    let len = html.len();
    let mut b = Builder::default();
    let mut depth = 0usize;
    let mut i = 0;
    while i < len {
        if html.as_bytes()[i] == b'<' {
            if lower[i..].starts_with("<!--") {
                i = lower[i + 4..].find("-->").map_or(len, |p| i + 4 + p + 3);
                continue;
            }
            if lower[i..].starts_with("<!") || lower[i..].starts_with("<?") {
                let end = lower[i..].find('>').map_or(len, |p| i + p + 1);
                let decl = &lower[i..end];
                i = end;
                // `<![if supportMisalignedColumns]>` (not `<![if !support…]>`) wraps
                // Excel's hidden spacer row; skip it.
                if decl.starts_with("<![if")
                    && decl.contains("supportmisalignedcolumns")
                    && decl.matches('!').count() == 1
                {
                    i = lower[i..].find("<![endif]>").map_or(len, |p| i + p + 10);
                }
                continue;
            }
            if let Some((tag, end)) = parse_tag(html, i) {
                i = end;
                if !tag.close
                    && !tag.self_closing
                    && matches!(tag.name.as_str(), "style" | "script" | "title" | "xml")
                {
                    let close = format!("</{}", tag.name);
                    i = lower[i..].find(&close).map_or(len, |p| i + p);
                    continue;
                }
                if tag.name == "table" {
                    if tag.close {
                        if depth == 1 {
                            b.end_cell();
                            break;
                        }
                        depth = depth.saturating_sub(1);
                    } else {
                        depth += 1;
                    }
                    continue;
                }
                if depth != 1 {
                    if depth > 1 && tag.name == "br" {
                        b.hard_break();
                    }
                    continue;
                }
                if b.too_large {
                    return Err(crate::IoError::Format(format!(
                        "clipboard table is larger than {MAX_HTML_CELLS} cells"
                    )));
                }
                match (tag.name.as_str(), tag.close) {
                    ("tr", false) => b.start_row(),
                    ("tr", true) => b.end_row(),
                    ("td" | "th", false) => {
                        b.start_cell(tag.span("colspan"), tag.span("rowspan"));
                        if tag.self_closing {
                            b.end_cell();
                        }
                    }
                    ("td" | "th", true) => b.end_cell(),
                    ("br", _) => b.hard_break(),
                    ("p" | "div" | "li", false) => b.soft_break(),
                    _ => {}
                }
                continue;
            }
        }
        // Text up to the next `<` (a `<` that is no tag counts as text).
        let step = html[i..].chars().next().map_or(1, char::len_utf8);
        let next = html[i + step..].find('<').map_or(len, |p| i + step + p);
        if depth >= 1 {
            b.text(&html[i..next]);
        }
        i = next;
    }
    b.finish()
}

mod note;
pub use note::note_markdown;

/// A start or end tag.
struct Tag {
    name: String,
    close: bool,
    self_closing: bool,
    attrs: Vec<(String, String)>,
}

impl Tag {
    /// `colspan`/`rowspan` value, at least 1 and capped against absurd input.
    fn span(&self, attr: &str) -> usize {
        self.attrs
            .iter()
            .find(|(k, _)| k == attr)
            .and_then(|(_, v)| v.trim().parse::<usize>().ok())
            .unwrap_or(1)
            .clamp(1, 1000)
    }
}

/// Parses a tag starting at the `<` at `start`; returns it and the index after `>`.
/// `None` if this `<` does not start a tag.
fn parse_tag(html: &str, start: usize) -> Option<(Tag, usize)> {
    let b = html.as_bytes();
    let mut i = start + 1;
    let close = b.get(i) == Some(&b'/');
    if close {
        i += 1;
    }
    if !b.get(i)?.is_ascii_alphabetic() {
        return None;
    }
    let name_start = i;
    while i < b.len() && (b[i].is_ascii_alphanumeric() || matches!(b[i], b'-' | b':' | b'_')) {
        i += 1;
    }
    let name = html[name_start..i].to_ascii_lowercase();
    let mut tag = Tag {
        name,
        close,
        self_closing: false,
        attrs: Vec::new(),
    };
    loop {
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        match b.get(i) {
            None => return Some((tag, b.len())),
            Some(b'>') => return Some((tag, i + 1)),
            Some(b'/') => {
                tag.self_closing = b.get(i + 1) == Some(&b'>');
                i += 1;
                continue;
            }
            _ => {}
        }
        let k0 = i;
        while i < b.len() && !b[i].is_ascii_whitespace() && !matches!(b[i], b'=' | b'>' | b'/') {
            i += 1;
        }
        let key = html[k0..i].to_ascii_lowercase();
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        let mut value = String::new();
        if b.get(i) == Some(&b'=') {
            i += 1;
            while i < b.len() && b[i].is_ascii_whitespace() {
                i += 1;
            }
            match b.get(i) {
                Some(&q @ (b'"' | b'\'')) => {
                    let end = html[i + 1..].find(q as char).map_or(b.len(), |p| i + 1 + p);
                    value = html[i + 1..end].to_string();
                    i = (end + 1).min(b.len());
                }
                _ => {
                    let v0 = i;
                    while i < b.len() && !b[i].is_ascii_whitespace() && b[i] != b'>' {
                        i += 1;
                    }
                    value = html[v0..i].to_string();
                }
            }
        }
        if key.is_empty() {
            // Stray character such as `=`; skip it (whole, so `i` stays on a char boundary).
            i += html[i..].chars().next().map_or(1, char::len_utf8);
        } else {
            tag.attrs.push((key, value));
        }
    }
}

/// The cell currently being filled.
struct Cell {
    text: String,
    pending_ws: bool,
    /// The cell so far ends with a `<br>`.
    trailing_br: bool,
    row: usize,
    col: usize,
}

/// Collects cells into a grid, honouring row and column spans.
#[derive(Default)]
struct Builder {
    /// `None` = position not yet covered by any cell.
    grid: Vec<Vec<Option<String>>>,
    row: Option<usize>,
    rows_started: usize,
    col: usize,
    cell: Option<Cell>,
    /// Length of the longest grid row.
    width: usize,
    /// The padded grid would exceed [`MAX_HTML_CELLS`]; nothing more is added.
    too_large: bool,
}

impl Builder {
    /// Whether a grid of `rows` × `cols` (after padding) stays within [`MAX_HTML_CELLS`];
    /// sets `too_large` otherwise.
    fn fits(&mut self, rows: usize, cols: usize) -> bool {
        let rows = rows.max(self.grid.len());
        let cols = cols.max(self.width);
        if rows.saturating_mul(cols.max(1)) > MAX_HTML_CELLS {
            self.too_large = true;
        }
        !self.too_large
    }

    fn start_row(&mut self) {
        self.end_cell();
        let r = self.rows_started;
        if !self.fits(r + 1, 0) {
            return;
        }
        self.rows_started += 1;
        if self.grid.len() <= r {
            self.grid.resize(r + 1, Vec::new());
        }
        self.row = Some(r);
        self.col = 0;
    }

    fn end_row(&mut self) {
        self.end_cell();
        self.row = None;
    }

    fn start_cell(&mut self, colspan: usize, rowspan: usize) {
        self.end_cell();
        let r = match self.row {
            Some(r) => r,
            None => {
                self.start_row();
                if self.too_large {
                    return;
                }
                self.rows_started - 1
            }
        };
        while self.grid[r].get(self.col).is_some_and(Option::is_some) {
            self.col += 1;
        }
        let c = self.col;
        if !self.fits(r + rowspan, c + colspan) {
            return;
        }
        self.width = self.width.max(c + colspan);
        if self.grid.len() < r + rowspan {
            self.grid.resize(r + rowspan, Vec::new());
        }
        for row in &mut self.grid[r..r + rowspan] {
            if row.len() < c + colspan {
                row.resize(c + colspan, None);
            }
            for slot in &mut row[c..c + colspan] {
                *slot = Some(String::new());
            }
        }
        self.col += colspan;
        self.cell = Some(Cell {
            text: String::new(),
            pending_ws: false,
            trailing_br: false,
            row: r,
            col: c,
        });
    }

    fn end_cell(&mut self) {
        if let Some(mut cell) = self.cell.take() {
            // A final `<br>` does not render as an extra line (LibreOffice writes empty cells
            // as `<td><br></td>`).
            if cell.trailing_br {
                cell.text.pop();
            }
            self.grid[cell.row][cell.col] = Some(cell.text);
        }
    }

    /// Appends one character of content, emitting a collapsed space before it if needed.
    fn push(&mut self, ch: char) {
        if let Some(cell) = &mut self.cell {
            if cell.pending_ws && !cell.text.is_empty() && !cell.text.ends_with('\n') {
                cell.text.push(' ');
            }
            cell.pending_ws = false;
            cell.trailing_br = false;
            cell.text.push(ch);
        }
    }

    fn hard_break(&mut self) {
        if let Some(cell) = &mut self.cell {
            cell.pending_ws = false;
            cell.trailing_br = true;
            cell.text.push('\n');
        }
    }

    /// Line break unless at the start of the cell or of a line (`<p>`, `<div>`).
    fn soft_break(&mut self) {
        if self
            .cell
            .as_ref()
            .is_some_and(|c| !c.text.is_empty() && !c.text.ends_with('\n'))
        {
            self.hard_break();
        }
    }

    /// Raw text between tags: collapses whitespace and decodes character references.
    fn text(&mut self, raw: &str) {
        if self.cell.is_none() {
            return;
        }
        let mut i = 0;
        while i < raw.len() {
            let ch = raw[i..].chars().next().unwrap_or(' ');
            if is_html_ws(ch) {
                if let Some(cell) = &mut self.cell {
                    cell.pending_ws = true;
                }
                i += 1;
                continue;
            }
            if ch == '&'
                && let Some((dec, used)) = decode_entity(&raw[i..])
            {
                self.push(dec);
                i += used;
                continue;
            }
            self.push(ch);
            i += ch.len_utf8();
        }
    }

    fn finish(mut self) -> Result<Option<ClipTable>, crate::IoError> {
        self.end_cell();
        if self.too_large {
            return Err(crate::IoError::Format(format!(
                "clipboard table is larger than {MAX_HTML_CELLS} cells"
            )));
        }
        if self.grid.is_empty() {
            return Ok(None);
        }
        let mut t = ClipTable {
            rows: self
                .grid
                .into_iter()
                .map(|r| r.into_iter().map(Option::unwrap_or_default).collect())
                .collect(),
        };
        t.pad();
        Ok(Some(t))
    }
}

/// Decodes a character reference at the start of `s` (which starts with `&`).
/// Returns the character and the number of bytes consumed.
fn decode_entity(s: &str) -> Option<(char, usize)> {
    let semi = s[1..].char_indices().take(32).find(|&(_, c)| c == ';')?.0 + 1;
    let body = &s[1..semi];
    let ch = if let Some(num) = body.strip_prefix('#') {
        let code = match num.strip_prefix(['x', 'X']) {
            Some(hex) => u32::from_str_radix(hex, 16).ok()?,
            None => num.parse::<u32>().ok()?,
        };
        match code {
            0 => '\u{fffd}',
            c => char::from_u32(c).unwrap_or('\u{fffd}'),
        }
    } else {
        named_entity(body)?
    };
    Some((ch, semi + 1))
}

/// Named character references that spreadsheets and office programs actually emit.
fn named_entity(name: &str) -> Option<char> {
    Some(match name {
        "amp" | "AMP" => '&',
        "lt" | "LT" => '<',
        "gt" | "GT" => '>',
        "quot" | "QUOT" => '"',
        "apos" => '\'',
        "nbsp" => '\u{a0}',
        "shy" => '\u{ad}',
        "ensp" => '\u{2002}',
        "emsp" => '\u{2003}',
        "thinsp" => '\u{2009}',
        "ndash" => '–',
        "mdash" => '—',
        "minus" => '−',
        "hellip" => '…',
        "lsquo" => '‘',
        "rsquo" => '’',
        "ldquo" => '“',
        "rdquo" => '”',
        "bdquo" => '„',
        "laquo" => '«',
        "raquo" => '»',
        "middot" => '·',
        "bull" => '•',
        "deg" => '°',
        "plusmn" => '±',
        "times" => '×',
        "divide" => '÷',
        "micro" => 'µ',
        "sup1" => '¹',
        "sup2" => '²',
        "sup3" => '³',
        "frac12" => '½',
        "frac14" => '¼',
        "frac34" => '¾',
        "permil" => '‰',
        "euro" => '€',
        "pound" => '£',
        "yen" => '¥',
        "cent" => '¢',
        "sect" => '§',
        "para" => '¶',
        "copy" => '©',
        "reg" => '®',
        "trade" => '™',
        "auml" => 'ä',
        "ouml" => 'ö',
        "uuml" => 'ü',
        "Auml" => 'Ä',
        "Ouml" => 'Ö',
        "Uuml" => 'Ü',
        "szlig" => 'ß',
        "eacute" => 'é',
        "egrave" => 'è',
        "aacute" => 'á',
        "agrave" => 'à',
        "ccedil" => 'ç',
        "alpha" => 'α',
        "beta" => 'β',
        "gamma" => 'γ',
        "delta" => 'δ',
        "Delta" => 'Δ',
        "lambda" => 'λ',
        "mu" => 'μ',
        "pi" => 'π',
        "sigma" => 'σ',
        "Omega" => 'Ω',
        "omega" => 'ω',
        _ => return None,
    })
}

// ---------------------------------------------------------------------------------------
// Numbers
// ---------------------------------------------------------------------------------------

/// Thousands separators accepted in both modes besides `,`/`.`: spaces of all kinds and
/// apostrophes (Swiss style).
fn is_space_group_sep(c: char) -> bool {
    matches!(
        c,
        ' ' | '\u{a0}' | '\u{202f}' | '\u{2009}' | '\'' | '\u{2019}'
    )
}

/// Number in a cell as users type or spreadsheets copy it: decimal comma or point, thousands
/// separators, leading +, Unicode minus, percent (→ fraction), scientific notation, surrounding spaces, NBSP.
///
/// Thousands separators are accepted only in the integer part and only in valid groups
/// (`1,234,567` but not `1,23`), so that `1,5` is not read as 15 when `decimal_comma` is
/// false. Accounting negatives `(1,234)` are accepted. Words such as `inf` or `NaN`, dates
/// and times are not numbers.
pub fn parse_number(cell: &str, decimal_comma: bool) -> Option<f64> {
    let mut s = cell.trim();
    // Fast path for plain numbers (`-12.5e-3`): for text made only of digits, signs, `e` and
    // the decimal point, the rules below accept exactly what the standard parser accepts.
    // With a decimal comma a point is a thousands separator, so such text takes the long way.
    if !s.is_empty()
        && s.bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'-' | b'+' | b'e' | b'E' | b'.'))
        && !(decimal_comma && s.contains('.'))
    {
        return s.parse().ok();
    }
    let mut percent = false;
    if let Some(r) = s.strip_suffix('%') {
        s = r.trim_end();
        percent = true;
    }
    let mut neg = false;
    if s.len() >= 2 && s.starts_with('(') && s.ends_with(')') {
        s = s[1..s.len() - 1].trim();
        neg = true;
    }
    if let Some(r) = s.strip_prefix(['-', '\u{2212}']) {
        s = r;
        neg = !neg;
    } else if let Some(r) = s.strip_prefix('+') {
        s = r;
    }
    let (mantissa, exp) = match s.find(['e', 'E']) {
        Some(p) => (&s[..p], Some(&s[p + 1..])),
        None => (s, None),
    };
    let (exp_neg, exp_digits) = match exp {
        None => (false, "0"),
        Some(e) => {
            let (neg, digits) = match e.chars().next()? {
                '+' => (false, &e[1..]),
                '-' => (true, &e[1..]),
                '\u{2212}' => (true, &e['\u{2212}'.len_utf8()..]),
                _ => (false, e),
            };
            if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            (neg, digits)
        }
    };
    let (dec, group) = if decimal_comma {
        (',', '.')
    } else {
        ('.', ',')
    };
    let mut parts = mantissa.split(dec);
    let int = parts.next().unwrap_or("");
    let frac = parts.next().unwrap_or("");
    if parts.next().is_some() || !frac.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    // "<int>.<frac>e<exp>" for the standard parser, assembled without heap allocations.
    let mut text = NumText::default();
    for (k, g) in int
        .split(|c: char| c == group || is_space_group_sep(c))
        .enumerate()
    {
        let ok_len = if k == 0 {
            // A lone group is any length; with separators the first has 1-3 digits.
            g.len() <= 3 || g.len() == int.len()
        } else {
            g.len() == 3
        };
        if !ok_len || (g.is_empty() && !int.is_empty()) || !g.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        text.push(g);
    }
    if text.is_empty() {
        if frac.is_empty() {
            return None;
        }
        text.push("0");
    }
    text.push(".");
    text.push(if frac.is_empty() { "0" } else { frac });
    text.push(if exp_neg { "e-" } else { "e" });
    text.push(exp_digits);
    let mut v = text.parse()?;
    if neg {
        v = -v;
    }
    if percent {
        v /= 100.0;
    }
    Some(v)
}

/// ASCII text of a number, on the stack unless it is unusually long.
#[derive(Default)]
struct NumText {
    stack: [u8; 32],
    len: usize,
    /// All bytes, once they no longer fit on the stack.
    heap: Vec<u8>,
}

impl NumText {
    fn push(&mut self, s: &str) {
        if self.heap.is_empty() {
            if let Some(dst) = self.stack.get_mut(self.len..self.len + s.len()) {
                dst.copy_from_slice(s.as_bytes());
                self.len += s.len();
                return;
            }
            self.heap.extend_from_slice(&self.stack[..self.len]);
        }
        self.heap.extend_from_slice(s.as_bytes());
    }

    fn is_empty(&self) -> bool {
        self.len == 0 && self.heap.is_empty()
    }

    fn parse(&self) -> Option<f64> {
        let bytes = if self.heap.is_empty() {
            &self.stack[..self.len]
        } else {
            &self.heap
        };
        std::str::from_utf8(bytes).ok()?.parse().ok()
    }
}

/// The original [`parse_number`], kept as the reference in tests.
#[cfg(test)]
fn parse_number_reference(cell: &str, decimal_comma: bool) -> Option<f64> {
    let mut s = cell.trim();
    let mut percent = false;
    if let Some(r) = s.strip_suffix('%') {
        s = r.trim_end();
        percent = true;
    }
    let mut neg = false;
    if s.len() >= 2 && s.starts_with('(') && s.ends_with(')') {
        s = s[1..s.len() - 1].trim();
        neg = true;
    }
    if let Some(r) = s.strip_prefix(['-', '\u{2212}']) {
        s = r;
        neg = !neg;
    } else if let Some(r) = s.strip_prefix('+') {
        s = r;
    }
    let (mantissa, exp) = match s.find(['e', 'E']) {
        Some(p) => (&s[..p], Some(&s[p + 1..])),
        None => (s, None),
    };
    let exp = match exp {
        None => String::from("0"),
        Some(e) => {
            let (sign, digits) = match e.chars().next()? {
                '+' => ("", &e[1..]),
                '-' => ("-", &e[1..]),
                '\u{2212}' => ("-", &e['\u{2212}'.len_utf8()..]),
                _ => ("", e),
            };
            if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            format!("{sign}{digits}")
        }
    };
    let (dec, group) = if decimal_comma {
        (',', '.')
    } else {
        ('.', ',')
    };
    let mut parts = mantissa.split(dec);
    let int = parts.next().unwrap_or("");
    let frac = parts.next().unwrap_or("");
    if parts.next().is_some() || !frac.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let mut int_digits = String::new();
    for (k, g) in int
        .split(|c: char| c == group || is_space_group_sep(c))
        .enumerate()
    {
        let ok_len = if k == 0 {
            // A lone group is any length; with separators the first has 1-3 digits.
            g.len() <= 3 || g.len() == int.len()
        } else {
            g.len() == 3
        };
        if !ok_len || (g.is_empty() && !int.is_empty()) || !g.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        int_digits.push_str(g);
    }
    if int_digits.is_empty() && frac.is_empty() {
        return None;
    }
    let text = format!(
        "{}.{}e{exp}",
        if int_digits.is_empty() {
            "0"
        } else {
            &int_digits
        },
        if frac.is_empty() { "0" } else { frac },
    );
    let mut v: f64 = text.parse().ok()?;
    if neg {
        v = -v;
    }
    if percent {
        v /= 100.0;
    }
    Some(v)
}

/// Guesses whether a block uses decimal commas (e.g. German Excel), from all its cells.
///
/// Every cell that is a number in exactly one convention votes for it (`1,5` and `1.234,5`
/// for comma, `1.5` and `1,234.5` for point); ambiguous cells (`12`, `1,234`) and text do
/// not vote, except that a zero before the separator (`0,125`, `-0.5`) is never a thousands
/// group and votes for that separator as decimal. Returns `true` if comma votes win; ties
/// give `false`.
pub fn detect_decimal_comma(t: &ClipTable) -> bool {
    let (mut comma, mut point) = (0usize, 0usize);
    for cell in t.rows.iter().flatten() {
        match (parse_number(cell, true), parse_number(cell, false)) {
            (Some(_), None) => comma += 1,
            (None, Some(_)) => point += 1,
            (Some(_), Some(_)) => {
                let digits = cell
                    .trim()
                    .trim_start_matches(['(', '-', '+', '\u{2212}'])
                    .trim_start();
                if digits.starts_with("0,") {
                    comma += 1;
                } else if digits.starts_with("0.") {
                    point += 1;
                }
            }
            _ => {}
        }
    }
    comma > point
}

#[cfg(test)]
mod tests {
    use super::*;

    fn same(s: &str) {
        for dc in [false, true] {
            assert_eq!(
                parse_number(s, dc).map(f64::to_bits),
                parse_number_reference(s, dc).map(f64::to_bits),
                "{s:?} {dc}"
            );
        }
    }

    #[test]
    fn number_parser_matches_reference() {
        let long = "1".repeat(100) + "." + &"2".repeat(100);
        for s in [
            "",
            "0",
            "1,5",
            "1.5",
            "-1.234,5",
            "(1,234)",
            "12 %",
            "1e3",
            "1E-3",
            "2e\u{2212}2",
            "1e",
            "e5",
            ".5",
            ",5",
            "1,23",
            "1'234.5",
            "\u{2212}7",
            "+3",
            "inf",
            "NaN",
            "1.2.3",
            "1 234 567,89",
            &long,
        ] {
            same(s);
        }
    }

    proptest::proptest! {
        #[test]
        fn number_parser_matches_reference_random(s in "[ 0-9.,eE+()%'\u{2212}-]{0,24}") {
            same(&s);
        }

        /// Text of the fast path's characters only (the standard parser decides there).
        #[test]
        fn plain_number_fast_path_matches_reference(s in "[ 0-9.eE+-]{1,14}") {
            same(&s);
        }
    }

    /// Old and new number parser on the same cells. Run with
    /// `cargo test --release -p novaplot-io --lib -- --ignored --nocapture perf`.
    #[test]
    #[ignore = "benchmark"]
    fn perf_parse_number_reference_vs_fast() {
        let cells: Vec<String> = (0..1_000_000u64)
            .map(|i| {
                format!("{:.6}", (i * 7919 % 1_000_003) as f64 / 997.0 - 500.0).replace('.', ",")
            })
            .collect();
        let t0 = std::time::Instant::now();
        let old = cells
            .iter()
            .filter(|c| parse_number_reference(c, true).is_some())
            .count();
        let t_old = t0.elapsed();
        let t0 = std::time::Instant::now();
        let new = cells
            .iter()
            .filter(|c| parse_number(c, true).is_some())
            .count();
        let t_new = t0.elapsed();
        println!(
            "parse_number 1M cells: reference {:.0} ms, fast {:.0} ms ({:.1}x)",
            t_old.as_secs_f64() * 1e3,
            t_new.as_secs_f64() * 1e3,
            t_old.as_secs_f64() / t_new.as_secs_f64()
        );
        assert_eq!(old, new);
    }
}
