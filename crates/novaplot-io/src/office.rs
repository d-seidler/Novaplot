//! PowerPoint and Word export: minimal Office Open XML packages with one picture per slide
//! or paragraph, and tables as HTML for pasting into Word or PowerPoint.
//!
//! [`write_pptx`] writes one 16:9 slide per image, the image centred and scaled to fit, with
//! an optional title above it. [`write_docx`] writes one centred picture per paragraph with
//! an optional caption below it. Pictures given as EMF stay vector graphics in Office; PNG is
//! used otherwise. The packages contain only the parts PowerPoint, Word, LibreOffice and
//! Keynote/Pages need to open them without a repair prompt.

use std::path::Path;

use novaplot_data::time::format_iso8601;
use novaplot_data::{Column, Value};

use crate::IoError;
use crate::clipboard::{ClipTable, write_html_with_headers};

/// EMU (English Metric Units, the OOXML length unit) per point.
pub const EMU_PER_POINT: f64 = 12700.0;

/// Slide width of a 16:9 presentation in EMU (13.333 in).
pub const SLIDE_WIDTH_EMU: i64 = 12_192_000;

/// Slide height of a 16:9 presentation in EMU (7.5 in).
pub const SLIDE_HEIGHT_EMU: i64 = 6_858_000;

/// Distance between the slide edge and its content in EMU (0.5 in).
const SLIDE_MARGIN_EMU: i64 = 457_200;

/// Height of the title box on a slide in EMU (1 in).
const SLIDE_TITLE_EMU: i64 = 914_400;

/// A4 page width and height in twentieths of a point.
const PAGE_TWIPS: (i64, i64) = (11_906, 16_838);

/// Page margin of the Word document in twentieths of a point (1 in).
const PAGE_MARGIN_TWIPS: i64 = 1440;

/// EMU per twentieth of a point.
const EMU_PER_TWIP: i64 = 635;

/// One picture for [`write_pptx`] or [`write_docx`].
#[derive(Debug, Clone, Default, PartialEq)]
pub struct OfficeImage {
    /// PNG file bytes; used when [`OfficeImage::emf`] is `None`.
    pub png: Vec<u8>,
    /// EMF file bytes; when given, they are embedded instead of the PNG so the picture
    /// stays vector in Office.
    pub emf: Option<Vec<u8>>,
    /// Natural picture width in points.
    pub width_pt: f64,
    /// Natural picture height in points.
    pub height_pt: f64,
    /// Slide title (PowerPoint) or caption below the picture (Word).
    pub title: Option<String>,
}

impl OfficeImage {
    /// The embedded bytes and their file extension (`"emf"` or `"png"`).
    fn media(&self) -> (&[u8], &'static str) {
        match &self.emf {
            Some(emf) => (emf, "emf"),
            None => (&self.png, "png"),
        }
    }

    /// The title, if it has visible text.
    fn title(&self) -> Option<&str> {
        self.title.as_deref().filter(|t| !t.trim().is_empty())
    }

    /// Checks that the size is usable.
    fn check(&self) -> Result<(), IoError> {
        let ok = |v: f64| v.is_finite() && v > 0.0;
        if ok(self.width_pt) && ok(self.height_pt) {
            Ok(())
        } else {
            Err(IoError::Format(format!(
                "invalid picture size {} x {} pt",
                self.width_pt, self.height_pt
            )))
        }
    }
}

/// Writes a PowerPoint presentation with one 16:9 slide per image (see the module docs).
pub fn write_pptx(slides: &[OfficeImage], path: &Path) -> Result<(), IoError> {
    write_file(path, &pptx_bytes(slides)?)
}

/// Writes a Word document with one picture per paragraph and its caption below (see the
/// module docs). Pictures wider than the text area are scaled down to fit it.
pub fn write_docx(items: &[OfficeImage], path: &Path) -> Result<(), IoError> {
    write_file(path, &docx_bytes(items)?)
}

/// A minimal HTML document with the columns as one table, for pasting into Word or
/// PowerPoint. The first row holds the long names (short names where empty), a second row
/// the units if any column has them; missing values and the cells below shorter columns are
/// empty.
pub fn table_to_html(columns: &[Column]) -> String {
    let mut t = ClipTable::default();
    t.rows.push(
        columns
            .iter()
            .map(|c| {
                if c.meta.long_name.is_empty() {
                    c.meta.short_name.clone()
                } else {
                    c.meta.long_name.clone()
                }
            })
            .collect(),
    );
    let mut headers = vec!["long_name"];
    if columns.iter().any(|c| !c.meta.units.is_empty()) {
        t.rows
            .push(columns.iter().map(|c| c.meta.units.clone()).collect());
        headers.push("units");
    }
    let rows = columns.iter().map(Column::len).max().unwrap_or(0);
    for i in 0..rows {
        t.rows.push(
            columns
                .iter()
                .map(|c| c.get(i).map(|v| cell_text(&v)).unwrap_or_default())
                .collect(),
        );
    }
    write_html_with_headers(&t, &headers)
}

/// A cell value as text; missing values are empty.
fn cell_text(v: &Value) -> String {
    match v {
        Value::Missing => String::new(),
        Value::F64(x) if x.is_nan() => String::new(),
        Value::F64(x) => x.to_string(),
        Value::I64(x) => x.to_string(),
        Value::DateTime(t) => format_iso8601(*t),
        Value::Text(s) | Value::Category(s) => s.to_string(),
        Value::Complex(z) => z.to_string(),
    }
}

fn write_file(path: &Path, bytes: &[u8]) -> Result<(), IoError> {
    std::fs::write(path, bytes)
        .map_err(|e| IoError::Write(path.display().to_string(), e.to_string()))
}

// ---------------------------------------------------------------------------------------
// Package helpers
// ---------------------------------------------------------------------------------------

const XML_DECL: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";
const NS_A: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
const NS_R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const NS_P: &str = "http://schemas.openxmlformats.org/presentationml/2006/main";
const NS_W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const NS_WP: &str = "http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing";
const NS_PIC: &str = "http://schemas.openxmlformats.org/drawingml/2006/picture";
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/";
const CT: &str = "application/vnd.openxmlformats-officedocument.";

/// Escapes text for XML content and attribute values and drops characters XML 1.0 forbids.
fn esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            '\t' | '\n' | '\r' => out.push(c),
            c if (c as u32) < 0x20 || c == '\u{fffe}' || c == '\u{ffff}' => {}
            c => out.push(c),
        }
    }
    out
}

/// A `.rels` part from `(id, type suffix after REL or full URI, target)`.
fn rels(items: &[(String, &str, String)]) -> String {
    let mut s = format!(
        "{XML_DECL}<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">"
    );
    for (id, ty, target) in items {
        let ty = if ty.starts_with("http") {
            ty.to_string()
        } else {
            format!("{REL}{ty}")
        };
        s.push_str(&format!(
            "<Relationship Id=\"{id}\" Type=\"{ty}\" Target=\"{target}\"/>"
        ));
    }
    s.push_str("</Relationships>");
    s
}

/// The package-level relationships to the main part and the document properties.
fn root_rels(main: &str) -> String {
    rels(&[
        ("rId1".into(), "officeDocument", main.into()),
        (
            "rId2".into(),
            "http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties",
            "docProps/core.xml".into(),
        ),
        (
            "rId3".into(),
            "extended-properties",
            "docProps/app.xml".into(),
        ),
    ])
}

/// `[Content_Types].xml` with defaults for rels, xml, png and emf and the given overrides
/// (part name without leading slash, content type).
fn content_types(overrides: &[(String, String)]) -> String {
    let mut s = format!(
        "{XML_DECL}<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\
         <Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
         <Default Extension=\"xml\" ContentType=\"application/xml\"/>\
         <Default Extension=\"png\" ContentType=\"image/png\"/>\
         <Default Extension=\"emf\" ContentType=\"image/x-emf\"/>\
         <Override PartName=\"/docProps/core.xml\" ContentType=\"application/vnd.openxmlformats-package.core-properties+xml\"/>\
         <Override PartName=\"/docProps/app.xml\" ContentType=\"{CT}extended-properties+xml\"/>"
    );
    for (part, ty) in overrides {
        s.push_str(&format!(
            "<Override PartName=\"/{part}\" ContentType=\"{ty}\"/>"
        ));
    }
    s.push_str("</Types>");
    s
}

fn core_xml() -> String {
    format!(
        "{XML_DECL}<cp:coreProperties \
         xmlns:cp=\"http://schemas.openxmlformats.org/package/2006/metadata/core-properties\" \
         xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:dcterms=\"http://purl.org/dc/terms/\" \
         xmlns:dcmitype=\"http://purl.org/dc/dcmitype/\" \
         xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">\
         <dc:creator>Novaplot</dc:creator></cp:coreProperties>"
    )
}

fn app_xml() -> String {
    format!(
        "{XML_DECL}<Properties \
         xmlns=\"http://schemas.openxmlformats.org/officeDocument/2006/extended-properties\" \
         xmlns:vt=\"http://schemas.openxmlformats.org/officeDocument/2006/docPropsVTypes\">\
         <Application>Novaplot</Application></Properties>"
    )
}

/// Collects the parts of a package and zips them in the order added (`[Content_Types].xml`
/// first).
#[derive(Default)]
struct Package {
    parts: Vec<(String, Vec<u8>)>,
}

impl Package {
    fn add(&mut self, name: impl Into<String>, data: impl Into<Vec<u8>>) {
        self.parts.push((name.into(), data.into()));
    }

    /// A ZIP archive with the parts deflated. PNG pictures are compressed already and are
    /// stored; EMF and the XML parts shrink a lot.
    fn finish(self) -> Result<Vec<u8>, IoError> {
        use std::io::Write;
        use zip::write::SimpleFileOptions;
        use zip::{CompressionMethod, ZipWriter};
        let zerr = |e: zip::result::ZipError| IoError::Format(format!("Office package: {e}"));
        let ioerr = |e: std::io::Error| IoError::Format(format!("Office package: {e}"));
        // Fixed time stamp (1980-01-01) so the same input gives the same file.
        let base = SimpleFileOptions::default().last_modified_time(zip::DateTime::default());
        let deflated = base.compression_method(CompressionMethod::Deflated);
        let stored = base.compression_method(CompressionMethod::Stored);
        let mut zip = ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for (name, data) in &self.parts {
            let opts = if name.ends_with(".png") {
                stored
            } else {
                deflated
            };
            zip.start_file(name.as_str(), opts).map_err(zerr)?;
            zip.write_all(data).map_err(ioerr)?;
        }
        Ok(zip.finish().map_err(zerr)?.into_inner())
    }
}

/// `(width, height)` in EMU of a picture scaled to fit `(w, h)` EMU, keeping its aspect ratio.
fn fit(img: &OfficeImage, w: i64, h: i64) -> (i64, i64) {
    let (iw, ih) = (img.width_pt * EMU_PER_POINT, img.height_pt * EMU_PER_POINT);
    let s = (w as f64 / iw).min(h as f64 / ih);
    ((iw * s).round() as i64, (ih * s).round() as i64)
}

/// `<a:xfrm>` with offset and extent.
fn xfrm(x: i64, y: i64, cx: i64, cy: i64) -> String {
    format!("<a:xfrm><a:off x=\"{x}\" y=\"{y}\"/><a:ext cx=\"{cx}\" cy=\"{cy}\"/></a:xfrm>")
}

/// `<a:blipFill>`-style content shared by slides and documents (prefix `p` or `pic`).
fn blip_fill(prefix: &str, rid: &str) -> String {
    format!(
        "<{prefix}:blipFill><a:blip r:embed=\"{rid}\"/><a:stretch><a:fillRect/></a:stretch></{prefix}:blipFill>"
    )
}

/// The group shape properties every shape tree starts with.
const SP_TREE_START: &str = "<p:spTree><p:nvGrpSpPr><p:cNvPr id=\"1\" name=\"\"/><p:cNvGrpSpPr/>\
     <p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"0\" cy=\"0\"/>\
     <a:chOff x=\"0\" y=\"0\"/><a:chExt cx=\"0\" cy=\"0\"/></a:xfrm></p:grpSpPr>";

// ---------------------------------------------------------------------------------------
// PowerPoint
// ---------------------------------------------------------------------------------------

/// The `.pptx` file for [`write_pptx`] as bytes.
pub fn pptx_bytes(slides: &[OfficeImage]) -> Result<Vec<u8>, IoError> {
    for s in slides {
        s.check()?;
    }
    let pml = |t: &str| format!("{CT}presentationml.{t}+xml");
    let mut overrides = vec![
        ("ppt/presentation.xml".to_string(), pml("presentation.main")),
        (
            "ppt/slideMasters/slideMaster1.xml".into(),
            pml("slideMaster"),
        ),
        (
            "ppt/slideLayouts/slideLayout1.xml".into(),
            pml("slideLayout"),
        ),
        ("ppt/theme/theme1.xml".into(), format!("{CT}theme+xml")),
        ("ppt/presProps.xml".into(), pml("presProps")),
        ("ppt/viewProps.xml".into(), pml("viewProps")),
        ("ppt/tableStyles.xml".into(), pml("tableStyles")),
    ];
    for i in 1..=slides.len() {
        overrides.push((format!("ppt/slides/slide{i}.xml"), pml("slide")));
    }

    let mut pkg = Package::default();
    pkg.add("[Content_Types].xml", content_types(&overrides));
    pkg.add("_rels/.rels", root_rels("ppt/presentation.xml"));
    pkg.add("docProps/core.xml", core_xml());
    pkg.add("docProps/app.xml", app_xml());

    let mut pres_rels = vec![
        (
            "rId1".to_string(),
            "slideMaster",
            "slideMasters/slideMaster1.xml".to_string(),
        ),
        ("rId2".into(), "theme", "theme/theme1.xml".into()),
        ("rId3".into(), "presProps", "presProps.xml".into()),
        ("rId4".into(), "viewProps", "viewProps.xml".into()),
        ("rId5".into(), "tableStyles", "tableStyles.xml".into()),
    ];
    let mut slide_ids = String::new();
    for i in 1..=slides.len() {
        let rid = format!("rId{}", i + 5);
        slide_ids.push_str(&format!("<p:sldId id=\"{}\" r:id=\"{rid}\"/>", 255 + i));
        pres_rels.push((rid, "slide", format!("slides/slide{i}.xml")));
    }
    let slide_ids = if slide_ids.is_empty() {
        String::new()
    } else {
        format!("<p:sldIdLst>{slide_ids}</p:sldIdLst>")
    };
    pkg.add(
        "ppt/presentation.xml",
        format!(
            "{XML_DECL}<p:presentation xmlns:a=\"{NS_A}\" xmlns:r=\"{NS_R}\" xmlns:p=\"{NS_P}\" \
             saveSubsetFonts=\"1\"><p:sldMasterIdLst><p:sldMasterId id=\"2147483648\" r:id=\"rId1\"/>\
             </p:sldMasterIdLst>{slide_ids}<p:sldSz cx=\"{SLIDE_WIDTH_EMU}\" cy=\"{SLIDE_HEIGHT_EMU}\"/>\
             <p:notesSz cx=\"6858000\" cy=\"9144000\"/></p:presentation>"
        ),
    );
    pkg.add("ppt/_rels/presentation.xml.rels", rels(&pres_rels));
    pkg.add(
        "ppt/presProps.xml",
        format!(
            "{XML_DECL}<p:presentationPr xmlns:a=\"{NS_A}\" xmlns:r=\"{NS_R}\" xmlns:p=\"{NS_P}\"/>"
        ),
    );
    pkg.add(
        "ppt/viewProps.xml",
        format!("{XML_DECL}<p:viewPr xmlns:a=\"{NS_A}\" xmlns:r=\"{NS_R}\" xmlns:p=\"{NS_P}\"/>"),
    );
    pkg.add(
        "ppt/tableStyles.xml",
        format!(
            "{XML_DECL}<a:tblStyleLst xmlns:a=\"{NS_A}\" \
             def=\"{{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}}\"/>"
        ),
    );
    pkg.add("ppt/slideMasters/slideMaster1.xml", slide_master_xml());
    pkg.add(
        "ppt/slideMasters/_rels/slideMaster1.xml.rels",
        rels(&[
            (
                "rId1".into(),
                "slideLayout",
                "../slideLayouts/slideLayout1.xml".into(),
            ),
            ("rId2".into(), "theme", "../theme/theme1.xml".into()),
        ]),
    );
    pkg.add(
        "ppt/slideLayouts/slideLayout1.xml",
        format!(
            "{XML_DECL}<p:sldLayout xmlns:a=\"{NS_A}\" xmlns:r=\"{NS_R}\" xmlns:p=\"{NS_P}\" \
             type=\"blank\" preserve=\"1\"><p:cSld name=\"Blank\">{SP_TREE_START}</p:spTree></p:cSld>\
             <p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sldLayout>"
        ),
    );
    pkg.add(
        "ppt/slideLayouts/_rels/slideLayout1.xml.rels",
        rels(&[(
            "rId1".into(),
            "slideMaster",
            "../slideMasters/slideMaster1.xml".into(),
        )]),
    );
    pkg.add("ppt/theme/theme1.xml", theme_xml());

    for (i, img) in slides.iter().enumerate() {
        let n = i + 1;
        let (bytes, ext) = img.media();
        let media = format!("image{n}.{ext}");
        pkg.add(format!("ppt/slides/slide{n}.xml"), slide_xml(img, n));
        pkg.add(
            format!("ppt/slides/_rels/slide{n}.xml.rels"),
            rels(&[
                (
                    "rId1".into(),
                    "slideLayout",
                    "../slideLayouts/slideLayout1.xml".into(),
                ),
                ("rId2".into(), "image", format!("../media/{media}")),
            ]),
        );
        pkg.add(format!("ppt/media/{media}"), bytes);
    }
    pkg.finish()
}

/// Position and size `(x, y, cx, cy)` in EMU of the picture on its slide: below the title if
/// there is one, scaled to fit inside the margins and centred.
fn slide_picture_frame(img: &OfficeImage) -> (i64, i64, i64, i64) {
    let title = if img.title().is_some() {
        SLIDE_TITLE_EMU
    } else {
        0
    };
    let top = SLIDE_MARGIN_EMU + title;
    let w = SLIDE_WIDTH_EMU - 2 * SLIDE_MARGIN_EMU;
    let h = SLIDE_HEIGHT_EMU - SLIDE_MARGIN_EMU - top;
    let (cx, cy) = fit(img, w, h);
    ((SLIDE_WIDTH_EMU - cx) / 2, top + (h - cy) / 2, cx, cy)
}

fn slide_xml(img: &OfficeImage, n: usize) -> String {
    let mut tree = String::from(SP_TREE_START);
    if let Some(title) = img.title() {
        let paras: String = title
            .lines()
            .map(|l| {
                format!(
                    "<a:p><a:pPr algn=\"ctr\"/><a:r><a:rPr lang=\"en-US\" sz=\"2800\" dirty=\"0\"/>\
                     <a:t>{}</a:t></a:r></a:p>",
                    esc(l)
                )
            })
            .collect();
        tree.push_str(&format!(
            "<p:sp><p:nvSpPr><p:cNvPr id=\"2\" name=\"Title\"/><p:cNvSpPr txBox=\"1\"/><p:nvPr/>\
             </p:nvSpPr><p:spPr>{}<a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom><a:noFill/>\
             </p:spPr><p:txBody><a:bodyPr wrap=\"square\" anchor=\"ctr\"/><a:lstStyle/>{paras}\
             </p:txBody></p:sp>",
            xfrm(
                SLIDE_MARGIN_EMU,
                SLIDE_MARGIN_EMU,
                SLIDE_WIDTH_EMU - 2 * SLIDE_MARGIN_EMU,
                SLIDE_TITLE_EMU
            )
        ));
    }
    let (x, y, cx, cy) = slide_picture_frame(img);
    let descr = esc(img.title().unwrap_or(""));
    tree.push_str(&format!(
        "<p:pic><p:nvPicPr><p:cNvPr id=\"3\" name=\"Picture {n}\" descr=\"{descr}\"/>\
         <p:cNvPicPr><a:picLocks noChangeAspect=\"1\"/></p:cNvPicPr><p:nvPr/></p:nvPicPr>{}\
         <p:spPr>{}<a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></p:spPr></p:pic>",
        blip_fill("p", "rId2"),
        xfrm(x, y, cx, cy)
    ));
    format!(
        "{XML_DECL}<p:sld xmlns:a=\"{NS_A}\" xmlns:r=\"{NS_R}\" xmlns:p=\"{NS_P}\"><p:cSld>{tree}\
         </p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sld>"
    )
}

fn slide_master_xml() -> String {
    format!(
        "{XML_DECL}<p:sldMaster xmlns:a=\"{NS_A}\" xmlns:r=\"{NS_R}\" xmlns:p=\"{NS_P}\"><p:cSld>\
         <p:bg><p:bgRef idx=\"1001\"><a:schemeClr val=\"bg1\"/></p:bgRef></p:bg>\
         {SP_TREE_START}</p:spTree></p:cSld>\
         <p:clrMap bg1=\"lt1\" tx1=\"dk1\" bg2=\"lt2\" tx2=\"dk2\" accent1=\"accent1\" \
         accent2=\"accent2\" accent3=\"accent3\" accent4=\"accent4\" accent5=\"accent5\" \
         accent6=\"accent6\" hlink=\"hlink\" folHlink=\"folHlink\"/>\
         <p:sldLayoutIdLst><p:sldLayoutId id=\"2147483649\" r:id=\"rId1\"/></p:sldLayoutIdLst>\
         <p:txStyles><p:titleStyle><a:lvl1pPr><a:defRPr sz=\"4400\"><a:solidFill>\
         <a:schemeClr val=\"tx1\"/></a:solidFill><a:latin typeface=\"+mj-lt\"/></a:defRPr>\
         </a:lvl1pPr></p:titleStyle><p:bodyStyle><a:lvl1pPr><a:defRPr sz=\"2800\"><a:solidFill>\
         <a:schemeClr val=\"tx1\"/></a:solidFill><a:latin typeface=\"+mn-lt\"/></a:defRPr>\
         </a:lvl1pPr></p:bodyStyle><p:otherStyle><a:lvl1pPr><a:defRPr sz=\"1800\"><a:solidFill>\
         <a:schemeClr val=\"tx1\"/></a:solidFill><a:latin typeface=\"+mn-lt\"/></a:defRPr>\
         </a:lvl1pPr></p:otherStyle></p:txStyles></p:sldMaster>"
    )
}

fn theme_xml() -> String {
    let srgb = |name: &str, hex: &str| format!("<a:{name}><a:srgbClr val=\"{hex}\"/></a:{name}>");
    let colors: String = [
        ("dk2", "44546A"),
        ("lt2", "E7E6E6"),
        ("accent1", "4472C4"),
        ("accent2", "ED7D31"),
        ("accent3", "A5A5A5"),
        ("accent4", "FFC000"),
        ("accent5", "5B9BD5"),
        ("accent6", "70AD47"),
        ("hlink", "0563C1"),
        ("folHlink", "954F72"),
    ]
    .iter()
    .map(|(n, h)| srgb(n, h))
    .collect();
    let fill = "<a:solidFill><a:schemeClr val=\"phClr\"/></a:solidFill>";
    let line = format!("<a:ln w=\"6350\">{fill}</a:ln>");
    let effect = "<a:effectStyle><a:effectLst/></a:effectStyle>";
    let font = |face: &str| {
        format!("<a:latin typeface=\"{face}\"/><a:ea typeface=\"\"/><a:cs typeface=\"\"/>")
    };
    format!(
        "{XML_DECL}<a:theme xmlns:a=\"{NS_A}\" name=\"Office Theme\"><a:themeElements>\
         <a:clrScheme name=\"Office\"><a:dk1><a:sysClr val=\"windowText\" lastClr=\"000000\"/></a:dk1>\
         <a:lt1><a:sysClr val=\"window\" lastClr=\"FFFFFF\"/></a:lt1>{colors}</a:clrScheme>\
         <a:fontScheme name=\"Office\"><a:majorFont>{}</a:majorFont><a:minorFont>{}</a:minorFont>\
         </a:fontScheme><a:fmtScheme name=\"Office\"><a:fillStyleLst>{fill}{fill}{fill}</a:fillStyleLst>\
         <a:lnStyleLst>{line}{line}{line}</a:lnStyleLst>\
         <a:effectStyleLst>{effect}{effect}{effect}</a:effectStyleLst>\
         <a:bgFillStyleLst>{fill}{fill}{fill}</a:bgFillStyleLst></a:fmtScheme></a:themeElements>\
         <a:objectDefaults/><a:extraClrSchemeLst/></a:theme>",
        font("Calibri Light"),
        font("Calibri")
    )
}

// ---------------------------------------------------------------------------------------
// Word
// ---------------------------------------------------------------------------------------

/// The `.docx` file for [`write_docx`] as bytes.
pub fn docx_bytes(items: &[OfficeImage]) -> Result<Vec<u8>, IoError> {
    for it in items {
        it.check()?;
    }
    let wml = |t: &str| format!("{CT}wordprocessingml.{t}+xml");
    let overrides = [
        ("word/document.xml".to_string(), wml("document.main")),
        ("word/styles.xml".into(), wml("styles")),
    ];
    let mut pkg = Package::default();
    pkg.add("[Content_Types].xml", content_types(&overrides));
    pkg.add("_rels/.rels", root_rels("word/document.xml"));
    pkg.add("docProps/core.xml", core_xml());
    pkg.add("docProps/app.xml", app_xml());

    let mut doc_rels = vec![("rId1".to_string(), "styles", "styles.xml".to_string())];
    let mut body = String::new();
    for (i, it) in items.iter().enumerate() {
        let n = i + 1;
        let (bytes, ext) = it.media();
        let media = format!("image{n}.{ext}");
        let rid = format!("rId{}", n + 1);
        body.push_str(&docx_picture(it, n, &rid, &media));
        if let Some(caption) = it.title() {
            let runs: Vec<String> = caption
                .lines()
                .map(|l| format!("<w:t xml:space=\"preserve\">{}</w:t>", esc(l)))
                .collect();
            body.push_str(&format!(
                "<w:p><w:pPr><w:pStyle w:val=\"Caption\"/><w:jc w:val=\"center\"/></w:pPr>\
                 <w:r>{}</w:r></w:p>",
                runs.join("<w:br/>")
            ));
        }
        doc_rels.push((rid, "image", format!("media/{media}")));
        pkg.add(format!("word/media/{media}"), bytes);
    }
    if items.is_empty() {
        body.push_str("<w:p/>");
    }
    let (pw, ph) = PAGE_TWIPS;
    let m = PAGE_MARGIN_TWIPS;
    pkg.add(
        "word/document.xml",
        format!(
            "{XML_DECL}<w:document xmlns:w=\"{NS_W}\" xmlns:r=\"{NS_R}\" xmlns:wp=\"{NS_WP}\" \
             xmlns:a=\"{NS_A}\" xmlns:pic=\"{NS_PIC}\"><w:body>{body}<w:sectPr>\
             <w:pgSz w:w=\"{pw}\" w:h=\"{ph}\"/><w:pgMar w:top=\"{m}\" w:right=\"{m}\" \
             w:bottom=\"{m}\" w:left=\"{m}\" w:header=\"708\" w:footer=\"708\" w:gutter=\"0\"/>\
             </w:sectPr></w:body></w:document>"
        ),
    );
    pkg.add("word/_rels/document.xml.rels", rels(&doc_rels));
    pkg.add("word/styles.xml", styles_xml());
    pkg.finish()
}

/// Size `(cx, cy)` in EMU of a picture in the Word document: its natural size, scaled down
/// to the text width if wider.
fn docx_picture_size(img: &OfficeImage) -> (i64, i64) {
    let text_width = (PAGE_TWIPS.0 - 2 * PAGE_MARGIN_TWIPS) * EMU_PER_TWIP;
    let (w, h) = (img.width_pt * EMU_PER_POINT, img.height_pt * EMU_PER_POINT);
    if w > text_width as f64 {
        fit(img, text_width, i64::MAX)
    } else {
        (w.round() as i64, h.round() as i64)
    }
}

fn docx_picture(img: &OfficeImage, n: usize, rid: &str, media: &str) -> String {
    let (cx, cy) = docx_picture_size(img);
    let descr = esc(img.title().unwrap_or(""));
    format!(
        "<w:p><w:pPr><w:keepNext/><w:jc w:val=\"center\"/></w:pPr><w:r><w:drawing>\
         <wp:inline distT=\"0\" distB=\"0\" distL=\"0\" distR=\"0\"><wp:extent cx=\"{cx}\" cy=\"{cy}\"/>\
         <wp:effectExtent l=\"0\" t=\"0\" r=\"0\" b=\"0\"/>\
         <wp:docPr id=\"{n}\" name=\"Picture {n}\" descr=\"{descr}\"/>\
         <wp:cNvGraphicFramePr><a:graphicFrameLocks noChangeAspect=\"1\"/></wp:cNvGraphicFramePr>\
         <a:graphic><a:graphicData uri=\"{NS_PIC}\"><pic:pic><pic:nvPicPr>\
         <pic:cNvPr id=\"0\" name=\"{media}\"/><pic:cNvPicPr/></pic:nvPicPr>{}\
         <pic:spPr>{}<a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></pic:spPr></pic:pic>\
         </a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>",
        blip_fill("pic", rid),
        xfrm(0, 0, cx, cy)
    )
}

fn styles_xml() -> String {
    format!(
        "{XML_DECL}<w:styles xmlns:w=\"{NS_W}\"><w:docDefaults><w:rPrDefault><w:rPr>\
         <w:sz w:val=\"22\"/><w:szCs w:val=\"22\"/></w:rPr></w:rPrDefault><w:pPrDefault><w:pPr>\
         <w:spacing w:after=\"160\" w:line=\"259\" w:lineRule=\"auto\"/></w:pPr></w:pPrDefault>\
         </w:docDefaults><w:style w:type=\"paragraph\" w:default=\"1\" w:styleId=\"Normal\">\
         <w:name w:val=\"Normal\"/><w:qFormat/></w:style>\
         <w:style w:type=\"paragraph\" w:styleId=\"Caption\"><w:name w:val=\"caption\"/>\
         <w:basedOn w:val=\"Normal\"/><w:next w:val=\"Normal\"/><w:uiPriority w:val=\"35\"/>\
         <w:unhideWhenUsed/><w:qFormat/><w:pPr><w:spacing w:after=\"200\" w:line=\"240\" \
         w:lineRule=\"auto\"/></w:pPr><w:rPr><w:i/><w:iCs/><w:sz w:val=\"18\"/>\
         <w:szCs w:val=\"18\"/></w:rPr></w:style></w:styles>"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use std::io::{Cursor, Read};

    #[test]
    fn parts_are_deflated_except_png() {
        let mut emf = image(10.0, 10.0, None);
        emf.emf = Some(vec![0u8; 4096]);
        let bytes = pptx_bytes(&[image(10.0, 10.0, None), emf]).unwrap();
        let mut z = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
        let method =
            |z: &mut zip::ZipArchive<Cursor<Vec<u8>>>, n: &str| z.by_name(n).unwrap().compression();
        assert_eq!(
            method(&mut z, "ppt/media/image1.png"),
            zip::CompressionMethod::Stored
        );
        assert_eq!(
            method(&mut z, "ppt/media/image2.emf"),
            zip::CompressionMethod::Deflated
        );
        assert_eq!(
            method(&mut z, "ppt/presentation.xml"),
            zip::CompressionMethod::Deflated
        );
        assert!(z.by_name("ppt/media/image2.emf").unwrap().compressed_size() < 200);
        // `[Content_Types].xml` comes first, as some readers expect.
        assert_eq!(
            z.by_index(0).unwrap().name().unwrap(),
            "[Content_Types].xml"
        );
    }

    /// Unzips a package into part name → bytes.
    fn unzip(bytes: &[u8]) -> BTreeMap<String, Vec<u8>> {
        let mut z = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
        let mut out = BTreeMap::new();
        for i in 0..z.len() {
            let mut f = z.by_index(i).unwrap();
            let mut data = Vec::new();
            f.read_to_end(&mut data).unwrap();
            out.insert(f.name().unwrap().to_string(), data);
        }
        out
    }

    fn text(parts: &BTreeMap<String, Vec<u8>>, name: &str) -> String {
        String::from_utf8(parts[name].clone()).unwrap()
    }

    /// Values of every `attr="…"` in `xml`.
    fn attrs<'a>(xml: &'a str, attr: &str) -> Vec<&'a str> {
        let key = format!(" {attr}=\"");
        xml.match_indices(&key)
            .map(|(p, _)| {
                let s = &xml[p + key.len()..];
                &s[..s.find('"').unwrap()]
            })
            .collect()
    }

    /// Checks that tags are balanced, attribute values are quoted and contain no `<`, and
    /// there is exactly one root element.
    fn assert_well_formed(name: &str, xml: &str) {
        let mut stack: Vec<&str> = Vec::new();
        let mut roots = 0;
        let mut rest = xml;
        while let Some(p) = rest.find('<') {
            assert!(!rest[..p].contains('>'), "{name}: stray '>'");
            let after = &rest[p + 1..];
            if after.starts_with('?') || after.starts_with('!') {
                let e = after.find('>').expect("unterminated declaration");
                rest = &after[e + 1..];
                continue;
            }
            // Find the end of the tag outside quoted attribute values.
            let mut in_quote = false;
            let mut end = None;
            for (i, c) in after.char_indices() {
                match c {
                    '"' => in_quote = !in_quote,
                    '<' => panic!("{name}: '<' inside a tag"),
                    '>' if !in_quote => {
                        end = Some(i);
                        break;
                    }
                    _ => {}
                }
            }
            let end = end.unwrap_or_else(|| panic!("{name}: unterminated tag"));
            let tag = &after[..end];
            if let Some(close) = tag.strip_prefix('/') {
                assert_eq!(
                    stack.pop(),
                    Some(close.trim()),
                    "{name}: mismatched </{close}>"
                );
            } else {
                let tname = tag.split([' ', '/', '\n']).next().unwrap();
                assert!(!tname.is_empty(), "{name}: empty tag name");
                if stack.is_empty() {
                    roots += 1;
                }
                if !tag.ends_with('/') {
                    stack.push(tname);
                }
            }
            rest = &after[end + 1..];
        }
        assert!(stack.is_empty(), "{name}: unclosed {stack:?}");
        assert_eq!(roots, 1, "{name}: expected one root element");
    }

    /// Checks content types, relationship targets and well-formedness of every XML part.
    fn assert_valid_package(parts: &BTreeMap<String, Vec<u8>>) {
        let ct = text(parts, "[Content_Types].xml");
        let overrides = attrs(&ct, "PartName");
        for p in &overrides {
            assert!(
                parts.contains_key(p.trim_start_matches('/')),
                "content type for missing part {p}"
            );
        }
        let defaults = attrs(&ct, "Extension");
        for name in parts.keys() {
            if name == "[Content_Types].xml" {
                continue;
            }
            let ext = name.rsplit('.').next().unwrap();
            assert!(
                defaults.contains(&ext) || overrides.contains(&format!("/{name}").as_str()),
                "no content type for {name}"
            );
        }
        for (name, data) in parts {
            if name.ends_with(".xml") || name.ends_with(".rels") {
                let xml = std::str::from_utf8(data).unwrap();
                assert_well_formed(name, xml);
            }
            if !name.ends_with(".rels") {
                continue;
            }
            // `dir/_rels/part.rels` describes `dir/part`; targets are relative to `dir`.
            let dir = name
                .strip_suffix(".rels")
                .and_then(|s| s.rsplit_once("_rels/"))
                .map(|(d, _)| d.to_string())
                .unwrap();
            let xml = text(parts, name);
            let source = format!("{dir}{}", name.rsplit('/').next().unwrap())
                .trim_end_matches(".rels")
                .to_string();
            assert!(
                dir.is_empty() || parts.contains_key(&source),
                "rels for missing part {source}"
            );
            let ids = attrs(&xml, "Id");
            let unique: std::collections::BTreeSet<_> = ids.iter().collect();
            assert_eq!(unique.len(), ids.len(), "{name}: duplicate Id");
            for target in attrs(&xml, "Target") {
                let mut segs: Vec<&str> = dir.split('/').filter(|s| !s.is_empty()).collect();
                for s in target.split('/') {
                    match s {
                        ".." => {
                            segs.pop();
                        }
                        "." | "" => {}
                        s => segs.push(s),
                    }
                }
                let resolved = segs.join("/");
                assert!(
                    parts.contains_key(&resolved),
                    "{name}: target {target} ({resolved}) missing"
                );
            }
        }
    }

    fn image(w: f64, h: f64, title: Option<&str>) -> OfficeImage {
        OfficeImage {
            png: b"\x89PNG\r\n\x1a\nfake".to_vec(),
            emf: None,
            width_pt: w,
            height_pt: h,
            title: title.map(Into::into),
        }
    }

    #[test]
    fn pptx_has_one_valid_slide_per_image() {
        let mut emf = image(300.0, 300.0, None);
        emf.emf = Some(b"EMF data".to_vec());
        let slides = [
            image(400.0, 225.0, None),
            image(200.0, 300.0, Some("Fit <A & B>")),
            emf,
        ];
        let parts = unzip(&pptx_bytes(&slides).unwrap());
        assert_valid_package(&parts);
        let slide_parts: Vec<_> = parts
            .keys()
            .filter(|k| k.starts_with("ppt/slides/slide"))
            .collect();
        assert_eq!(slide_parts.len(), 3);
        let pres = text(&parts, "ppt/presentation.xml");
        assert_eq!(attrs(&pres, "id").len(), 1 + 3); // master + 3 slides
        assert!(parts.contains_key("ppt/media/image1.png"));
        assert!(parts.contains_key("ppt/media/image3.emf"));
        assert!(!parts.contains_key("ppt/media/image3.png"));
        assert_eq!(parts["ppt/media/image3.emf"], b"EMF data");

        // 16:9 picture without title: 400 x 225 pt = 5080000 x 2857500 EMU, scaled by
        // 5943600 / 2857500 = 2.08 to the height between the 0.5 in margins.
        let s1 = text(&parts, "ppt/slides/slide1.xml");
        assert!(
            s1.contains(
                "<a:off x=\"812800\" y=\"457200\"/><a:ext cx=\"10566400\" cy=\"5943600\"/>"
            )
        );
        assert!(!s1.contains("<p:sp>"));

        // With title the picture area is 1 in lower: height 6858000 - 2*457200 - 914400 =
        // 5029200, width 200/300 of it = 3352800.
        let s2 = text(&parts, "ppt/slides/slide2.xml");
        assert!(s2.contains("<a:t>Fit &lt;A &amp; B&gt;</a:t>"));
        assert!(s2.contains(
            "<a:off x=\"4419600\" y=\"1371600\"/><a:ext cx=\"3352800\" cy=\"5029200\"/>"
        ));
    }

    #[test]
    fn packages_without_items_are_valid() {
        let parts = unzip(&pptx_bytes(&[]).unwrap());
        assert_valid_package(&parts);
        assert!(!text(&parts, "ppt/presentation.xml").contains("sldIdLst"));
        assert_valid_package(&unzip(&docx_bytes(&[]).unwrap()));
    }

    #[test]
    fn docx_has_pictures_with_captions() {
        let mut emf = image(100.0, 50.0, None);
        emf.emf = Some(b"EMF".to_vec());
        let items = [
            image(300.0, 200.0, Some("Figure 1: x < y & z")),
            image(900.0, 300.0, None),
            emf,
        ];
        let parts = unzip(&docx_bytes(&items).unwrap());
        assert_valid_package(&parts);
        let doc = text(&parts, "word/document.xml");
        // Natural size: 300 x 200 pt = 3810000 x 2540000 EMU.
        // Too wide: scaled to the A4 text width (11906 - 2*1440 twips) * 635 = 5731510 EMU,
        // height a third of it.
        // EMF: 100 x 50 pt = 1270000 x 635000 EMU.
        assert_eq!(
            attrs(&doc, "cx"),
            [
                "3810000", "3810000", "5731510", "5731510", "1270000", "1270000"
            ]
        );
        assert_eq!(
            attrs(&doc, "cy"),
            [
                "2540000", "2540000", "1910503", "1910503", "635000", "635000"
            ]
        );
        assert_eq!(doc.matches("<wp:inline").count(), 3);
        assert_eq!(doc.matches("w:val=\"Caption\"").count(), 1);
        assert!(doc.contains(">Figure 1: x &lt; y &amp; z</w:t>"));
        assert_eq!(attrs(&doc, "id"), ["1", "0", "2", "0", "3", "0"]);
        assert!(parts.contains_key("word/media/image3.emf"));
    }

    #[test]
    fn invalid_size_is_an_error() {
        assert!(pptx_bytes(&[image(0.0, 10.0, None)]).is_err());
        assert!(docx_bytes(&[image(10.0, f64::NAN, None)]).is_err());
    }

    #[test]
    fn escaping_drops_control_characters() {
        assert_eq!(esc("a\u{1}b<'\"\n"), "ab&lt;&apos;&quot;\n");
    }

    #[test]
    fn writes_files() {
        let dir = std::env::temp_dir().join(format!("novaplot-office-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("t.pptx");
        write_pptx(&[image(10.0, 10.0, None)], &p).unwrap();
        assert_valid_package(&unzip(&std::fs::read(&p).unwrap()));
        let d = dir.join("t.docx");
        write_docx(&[image(10.0, 10.0, None)], &d).unwrap();
        assert_valid_package(&unzip(&std::fs::read(&d).unwrap()));
    }

    #[test]
    fn html_table_escapes_and_keeps_empty_cells() {
        let mut a = Column::from_text(["x < y", "", "a & b"]);
        a.meta.long_name = "Name".into();
        let mut b = Column::from_f64([1.5, f64::NAN]).named("B");
        b.meta.units = "s".into();
        let html = table_to_html(&[a, b]);
        assert!(html.contains("<table data-novaplot-headers=\"long_name units\">"));
        assert!(html.contains("<tr><th>Name</th><th>B</th></tr>"));
        assert!(html.contains("<tr><th></th><th>s</th></tr>"));
        assert!(html.contains("<tr><td>x &lt; y</td><td>1.5</td></tr>"));
        assert!(html.contains("<tr><td></td><td></td></tr>"));
        assert!(html.contains("<tr><td>a &amp; b</td><td></td></tr>"));
        // Round trip through the clipboard reader.
        let t = crate::clipboard::parse_html_table(&html).unwrap();
        assert_eq!(t.rows.len(), 5);
        assert_eq!(t.rows[4], ["a & b", ""]);
    }

    #[test]
    fn html_table_without_units_has_one_header_row() {
        let html = table_to_html(&[Column::from_i64([7]).named("n")]);
        assert!(html.contains("data-novaplot-headers=\"long_name\""));
        assert!(html.contains("<tr><th>n</th></tr><tr><td>7</td></tr>"));
    }
}
