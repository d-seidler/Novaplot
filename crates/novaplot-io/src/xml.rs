//! Minimal streaming XML tag reader and base64 decoder for the regular instrument formats
//! (mzML, XRDML).
//!
//! The reader yields start tags, end tags and text in document order without building a
//! tree. Element and attribute names lose their namespace prefix. Comments, processing
//! instructions and declarations are skipped; CDATA sections are returned as text. It does
//! not check that tags are balanced: the format readers only act on the elements they know.

use std::borrow::Cow;

/// One piece of an XML document.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Event<'a> {
    /// `<name attrs>` or `<name attrs/>` (`empty`).
    Start {
        name: &'a str,
        attrs: &'a str,
        empty: bool,
    },
    /// `</name>`.
    End { name: &'a str },
    /// Character data between tags, still escaped (see [`unescape`]).
    Text(&'a str),
}

/// Streaming reader over a document.
pub(crate) struct Reader<'a> {
    s: &'a str,
    pos: usize,
}

/// The name without its namespace prefix.
fn local(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

impl<'a> Reader<'a> {
    /// A reader at the start of `s`.
    pub(crate) fn new(s: &'a str) -> Self {
        Self { s, pos: 0 }
    }

    /// The next event, `None` at the end of the document.
    pub(crate) fn next_event(&mut self) -> Result<Option<Event<'a>>, String> {
        loop {
            let Some(rest) = self.s.get(self.pos..).filter(|r| !r.is_empty()) else {
                return Ok(None);
            };
            if !rest.starts_with('<') {
                let end = rest.find('<').unwrap_or(rest.len());
                self.pos += end;
                return Ok(Some(Event::Text(&rest[..end])));
            }
            let skip = |pos: &mut usize, close: &str| -> Result<usize, String> {
                let i = rest
                    .find(close)
                    .ok_or_else(|| format!("unterminated markup at byte {pos}"))?;
                *pos += i + close.len();
                Ok(i)
            };
            if rest.starts_with("<!--") {
                skip(&mut self.pos, "-->")?;
            } else if let Some(cdata) = rest.strip_prefix("<![CDATA[") {
                let i = skip(&mut self.pos, "]]>")?;
                return Ok(Some(Event::Text(&cdata[..i - 9])));
            } else if rest.starts_with("<?") {
                skip(&mut self.pos, "?>")?;
            } else if rest.starts_with("<!") {
                skip(&mut self.pos, ">")?;
            } else {
                let end = tag_end(rest).ok_or_else(|| {
                    format!("unterminated tag at byte {} of the document", self.pos)
                })?;
                let inner = &rest[1..end];
                self.pos += end + 1;
                if let Some(n) = inner.strip_prefix('/') {
                    return Ok(Some(Event::End {
                        name: local(n.trim()),
                    }));
                }
                let (inner, empty) = match inner.strip_suffix('/') {
                    Some(i) => (i, true),
                    None => (inner, false),
                };
                let name_end = inner
                    .find(|c: char| c.is_ascii_whitespace())
                    .unwrap_or(inner.len());
                return Ok(Some(Event::Start {
                    name: local(&inner[..name_end]),
                    attrs: &inner[name_end..],
                    empty,
                }));
            }
        }
    }
}

/// Index of the `>` closing the tag that starts `s`, skipping quoted attribute values.
fn tag_end(s: &str) -> Option<usize> {
    let mut quote = None;
    for (i, b) in s.bytes().enumerate() {
        match (quote, b) {
            (None, b'"' | b'\'') => quote = Some(b),
            (Some(q), _) if q == b => quote = None,
            (None, b'>') => return Some(i),
            _ => {}
        }
    }
    None
}

/// The unescaped value of attribute `key` (without namespace prefix) in `attrs`.
pub(crate) fn attr<'a>(attrs: &'a str, key: &str) -> Option<Cow<'a, str>> {
    let mut rest = attrs;
    loop {
        rest = rest.trim_start();
        let eq = rest.find('=')?;
        let name = rest[..eq].trim();
        let after = rest[eq + 1..].trim_start();
        let q = after.chars().next().filter(|&c| c == '"' || c == '\'')?;
        let close = after[1..].find(q)?;
        if local(name) == key {
            return Some(unescape(&after[1..1 + close]));
        }
        rest = &after[close + 2..];
    }
}

/// Replaces the predefined entities and character references in `s`.
pub(crate) fn unescape(s: &str) -> Cow<'_, str> {
    if !s.contains('&') {
        return Cow::Borrowed(s);
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let decoded = rest.find(';').and_then(|j| {
            let c = match &rest[1..j] {
                "lt" => '<',
                "gt" => '>',
                "amp" => '&',
                "quot" => '"',
                "apos" => '\'',
                e => {
                    let code = if let Some(h) = e.strip_prefix("#x").or(e.strip_prefix("#X")) {
                        u32::from_str_radix(h, 16).ok()
                    } else {
                        e.strip_prefix('#').and_then(|d| d.parse().ok())
                    };
                    char::from_u32(code?)?
                }
            };
            Some((c, j))
        });
        match decoded {
            Some((c, j)) => {
                out.push(c);
                rest = &rest[j + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    Cow::Owned(out)
}

/// Decodes base64 (standard or URL-safe alphabet; whitespace ignored, stops at `=`).
pub(crate) fn base64(s: &str) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(s.len() / 4 * 3);
    let (mut acc, mut bits) = (0u32, 0u32);
    for b in s.bytes() {
        let v = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' => break,
            b' ' | b'\t' | b'\r' | b'\n' => continue,
            _ => {
                return Err(format!(
                    "invalid base64 character {:?}",
                    char::from(b).escape_default().to_string()
                ));
            }
        };
        acc = (acc << 6) | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_reference_vectors() {
        // RFC 4648 §10 test vectors.
        for (enc, dec) in [
            ("", ""),
            ("Zg==", "f"),
            ("Zm8=", "fo"),
            ("Zm9v", "foo"),
            ("Zm9vYg==", "foob"),
            ("Zm9vYmE=", "fooba"),
            ("Zm9v\nYmFy", "foobar"),
        ] {
            assert_eq!(base64(enc).unwrap(), dec.as_bytes());
        }
        assert!(base64("Zm9v*").is_err());
    }

    #[test]
    fn events_attributes_and_entities() {
        let doc = r#"<?xml version="1.0"?><!-- c --><a:root x="1 &amp; 2" b='>'><item/>t&lt;&#65;&#x42;<![CDATA[<raw>]]></a:root>"#;
        let mut r = Reader::new(doc);
        let Some(Event::Start { name, attrs, empty }) = r.next_event().unwrap() else {
            panic!()
        };
        assert_eq!((name, empty), ("root", false));
        assert_eq!(attr(attrs, "x").unwrap(), "1 & 2");
        assert_eq!(attr(attrs, "b").unwrap(), ">");
        assert_eq!(attr(attrs, "c"), None);
        assert!(matches!(
            r.next_event().unwrap(),
            Some(Event::Start {
                name: "item",
                empty: true,
                ..
            })
        ));
        let Some(Event::Text(t)) = r.next_event().unwrap() else {
            panic!()
        };
        assert_eq!(unescape(t), "t<AB");
        assert_eq!(r.next_event().unwrap(), Some(Event::Text("<raw>")));
        assert_eq!(r.next_event().unwrap(), Some(Event::End { name: "root" }));
        assert_eq!(r.next_event().unwrap(), None);
        assert!(Reader::new("<a b=\"x>").next_event().is_err());
    }
}
