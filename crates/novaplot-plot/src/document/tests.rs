use novaplot_render::kurbo::{Rect, Shape};
use novaplot_render::{FillPath, Scene, demo_scene};

use super::*;

/// A guide-like document that uses every construct of the markdown subset.
fn sample_markdown() -> String {
    let mut md = String::from(
        "# Getting started\n\n\
         Novaplot reads **CSV**, *Excel* and `JCAMP-DX` files. This guide walks through the \
         analysis tools one by one: each section explains what the tool computes, which \
         options matter and how to read the result. Numbers in the examples come from the \
         datasets in `docs/guide/data`, so every step can be repeated.\n\n\
         > **Menu coming:** the import dialog will move to *File → Import* in the next \
         release; until then use the toolbar button.\n\n\
         ## Importing data\n\n\
         1. Open a workbook with `Ctrl+O`.\n\
         2. Choose the **delimiter** and the header rows.\n\
         3. Press *Import*; the columns appear in a new sheet.\n\n\
         The importer guesses column types:\n\n\
         - numbers, including `1e-3` and `−2,5` with a decimal comma\n\
         - dates in ISO form\n\
         - text, for everything else\n\n\
         ![Demo graph rendered as a vector scene](fig/demo.png)\n\n\
         ### Column roles\n\n\
         Columns are X, Y, error or label columns. The role decides how a plot uses them.\n\n\
         # Curve fitting\n\n\
         ## Nonlinear fit\n\n\
         The fit minimises the sum of squared residuals with Levenberg–Marquardt.\n\n\
         | Parameter | Value | Std. error |\n\
         |---|---:|---:|\n\
         | **A** | 2.034 | 0.011 |\n\
         | `x0` | 5.12 | 0.03 |\n\
         | w | 0.981 | 0.017 |\n\
         | Reduced χ² | 1.07 | |\n\n\
         ```\nfit gauss y=Book1:B x=Book1:A\n    weights=none\n```\n\n\
         ![A raster figure](fig/raster.png)\n\n",
    );
    md.push_str("## A long table\n\n| # | Name | Description |\n|---:|---|---|\n");
    for i in 1..=70 {
        md.push_str(&format!(
            "| {i} | Item {i} | A row with some text that may wrap in the last column |\n"
        ));
    }
    md
}

fn vector_figure() -> Scene {
    let mut s = Scene::new(400.0, 240.0);
    s.background = Some(Color::WHITE);
    s.push(FillPath::new(
        Rect::new(40.0, 40.0, 360.0, 200.0).to_path(0.1),
        Color::from_rgba8(0, 114, 189, 255),
    ));
    s
}

fn png_figure() -> Vec<u8> {
    novaplot_render::render_png(&vector_figure(), 36.0, None).unwrap()
}

fn images(path: &str) -> Option<DocImage> {
    match path {
        "fig/demo.png" => Some(DocImage::Scene(demo_scene())),
        "fig/vector.png" => Some(DocImage::Scene(vector_figure())),
        "fig/raster.png" => Some(DocImage::Png(png_figure())),
        _ => None,
    }
}

fn options() -> DocOptions {
    DocOptions {
        title: "Novaplot Analysis Guide".into(),
        subtitle: "Every tool, explained with a worked example".into(),
        date: "November 2026".into(),
        ..DocOptions::default()
    }
}

fn count(hay: &[u8], needle: &[u8]) -> usize {
    hay.windows(needle.len()).filter(|w| *w == needle).count()
}

fn chunks_of(md: &str) -> (Vec<Chunk>, Geometry) {
    let g = Geometry::new(&DocOptions::default()).unwrap();
    let (chunks, _) = build_chunks(&parse_markdown(md), &g, &images).unwrap();
    (chunks, g)
}

/// Checks the pagination rules on every page.
fn check_pages(chunks: &[Chunk], pages: &[Vec<(usize, f64)>], g: &Geometry) {
    for (p, page) in pages.iter().enumerate() {
        assert!(!page.is_empty(), "page {p} is empty");
        let &(last, _) = page.last().unwrap();
        let last_on_doc = p + 1 == pages.len();
        assert!(
            last_on_doc || !matches!(chunks[last].kind, Kind::Heading { .. }),
            "heading at the bottom of page {p}"
        );
        for &(i, y) in page {
            assert!(y >= g.top - 1e-9, "chunk {i} above the text area");
            assert!(
                y + chunks[i].height <= g.bottom + 1e-6,
                "chunk {i} on page {p} crosses the bottom"
            );
        }
    }
}

#[test]
fn hundred_paragraphs_fill_several_pages() {
    let mut md = String::new();
    for i in 0..100 {
        if i % 9 == 0 {
            md.push_str(&format!("## Section {i}\n\n"));
        }
        md.push_str(&format!(
            "Paragraph {i}: the quick brown fox jumps over the lazy dog, again and again, \
             until the line is full and the paragraph needs a second and a third line to \
             hold all of its words.\n\n"
        ));
        if i == 50 {
            md.push_str("![Figure in the middle](fig/vector.png)\n\n");
        }
    }
    let (mut chunks, g) = chunks_of(&md);
    let pages = paginate(&mut chunks, &g);
    assert!(pages.len() >= 5, "{} pages", pages.len());
    check_pages(&chunks, &pages, &g);
    // Every chunk is placed exactly once.
    let mut placed: Vec<usize> = pages.iter().flatten().map(|&(i, _)| i).collect();
    placed.sort_unstable();
    assert_eq!(placed, (0..chunks.len()).collect::<Vec<_>>());
    // No paragraph leaves a single line at the top of a page.
    let line = |i: usize| match &chunks[i].kind {
        Kind::Line { line, .. } => Some(line),
        _ => None,
    };
    for page in &pages[1..] {
        let &(first, _) = page.first().unwrap();
        if line(first).is_some_and(|l| l.last) {
            assert!(
                line(first - 1).is_none_or(|l| l.last),
                "widow at the top of a page"
            );
        }
    }
}

#[test]
fn tall_figures_stay_whole_and_keep_their_aspect() {
    let mut md = String::from("# Figures\n\n");
    for _ in 0..6 {
        md.push_str("Some text before the figure.\n\n![Caption](fig/demo.png)\n\n");
    }
    let (mut chunks, g) = chunks_of(&md);
    let pages = paginate(&mut chunks, &g);
    check_pages(&chunks, &pages, &g);
    let demo = demo_scene();
    for c in &chunks {
        if let Kind::Figure { width, height, .. } = c.kind {
            assert!(width <= g.tw + 1e-9);
            assert!((height / width - demo.height_pt / demo.width_pt).abs() < 1e-9);
        }
    }
}

/// Pages in reading order: chunk indices, without repeated table headers.
fn reading_order(pages: &[Vec<(usize, f64)>]) -> Vec<usize> {
    let mut seen = std::collections::HashSet::new();
    pages
        .iter()
        .flatten()
        .map(|&(i, _)| i)
        .filter(|i| seen.insert(*i))
        .collect()
}

/// Text before figure `i`, its number of short paragraphs depending on `i`.
fn figure_document(figures: usize) -> String {
    let mut md = String::new();
    for i in 0..figures {
        if i % 7 == 0 {
            md.push_str(&format!("# Chapter {}\n\n", i / 7 + 1));
        }
        if i % 3 == 1 {
            md.push_str(&format!("## Section {i}\n\n"));
        }
        for p in 0..(1 + (i * 5) % 4) {
            md.push_str(&format!(
                "Paragraph {p} before figure {i}: the fit converged after a few iterations, \
                 and the residuals scatter evenly around zero, so the model describes the \
                 data well. {}\n\n",
                "More words make this paragraph longer. ".repeat((i + p) % 5)
            ));
        }
        let path = if i % 2 == 0 {
            "fig/demo.png"
        } else {
            "fig/vector.png"
        };
        md.push_str(&format!("![Figure caption number {i}]({path})\n\n"));
    }
    md.push_str("Closing paragraph of the last chapter.\n\n");
    md
}

#[test]
fn pages_with_many_figures_stay_filled() {
    let (mut chunks, g) = chunks_of(&figure_document(40));
    let original = chunks.clone();
    let pages = paginate(&mut chunks, &g);
    check_pages(&chunks, &pages, &g);
    let order = reading_order(&pages);
    let mut sorted = order.clone();
    sorted.sort_unstable();
    assert_eq!(sorted, (0..chunks.len()).collect::<Vec<_>>());
    let is_figure = |i: &usize| matches!(chunks[*i].kind, Kind::Figure { .. });
    // Figures keep their order, and so does all other content.
    let figures: Vec<usize> = order.iter().copied().filter(is_figure).collect();
    assert!(figures.windows(2).all(|w| w[0] < w[1]));
    let text: Vec<usize> = order.iter().copied().filter(|i| !is_figure(i)).collect();
    assert!(text.windows(2).all(|w| w[0] < w[1]));
    // Every page that does not end a chapter is at least 60 % full.
    let area = g.bottom - g.top;
    for (p, page) in pages.iter().enumerate() {
        let chapter_end = pages
            .get(p + 1)
            .is_none_or(|next| chunks[next[0].0].new_page);
        let used = page
            .iter()
            .map(|&(i, y)| y + chunks[i].height)
            .fold(g.top, f64::max)
            - g.top;
        assert!(
            chapter_end || used >= 0.6 * area,
            "page {p} is only {:.0} % full",
            100.0 * used / area
        );
    }
    // Shrunk figures keep their aspect ratio, their caption and at least 70 % of the width.
    let mut shrunk = 0;
    for (c, o) in chunks.iter().zip(&original) {
        if let (
            Kind::Figure {
                width,
                height,
                caption,
                ..
            },
            Kind::Figure {
                width: w0,
                height: h0,
                caption: c0,
                ..
            },
        ) = (&c.kind, &o.kind)
        {
            assert!((height / width - h0 / w0).abs() < 1e-9);
            assert_eq!(caption, c0);
            assert!((o.height - c.height - (h0 - height)).abs() < 1e-9);
            if width < w0 {
                shrunk += 1;
                assert!(*width >= FIGURE_MIN_WIDTH * g.tw - 1e-6);
            }
        }
    }
    assert!(shrunk >= 1, "no figure was shrunk");
}

#[test]
fn figures_float_behind_following_text() {
    // One short paragraph per step pushes the figure further down; somewhere it must float.
    let mut floated = 0;
    for n in 1..40 {
        let mut md = "Short paragraph.\n\n".repeat(n);
        md.push_str("![Floating figure](fig/demo.png)\n\n");
        md.push_str(&"Text after the figure, which may move in front of it.\n\n".repeat(30));
        let (mut chunks, g) = chunks_of(&md);
        let pages = paginate(&mut chunks, &g);
        check_pages(&chunks, &pages, &g);
        let fig = chunks
            .iter()
            .position(|c| matches!(c.kind, Kind::Figure { .. }))
            .unwrap();
        let page_of = |i: usize| pages.iter().position(|p| p.iter().any(|e| e.0 == i));
        let p = page_of(fig).unwrap();
        if page_of(fig + 1) < Some(p) {
            floated += 1;
            // The figure opens its page; the text after it continues there.
            assert_eq!(pages[p][0], (fig, g.top));
            let order = reading_order(&pages);
            let at = order.iter().position(|&i| i == fig).unwrap();
            assert!(order[at + 1] > fig + 1);
        }
    }
    assert!(floated >= 1, "no figure floated");
}

#[test]
fn long_tables_repeat_their_header() {
    let (mut chunks, g) = chunks_of(&sample_markdown());
    let pages = paginate(&mut chunks, &g);
    check_pages(&chunks, &pages, &g);
    let is_header = |i: usize| matches!(chunks[i].kind, Kind::Row { header: true, .. });
    let mut continued = 0;
    for page in &pages[1..] {
        let &(first, _) = page.first().unwrap();
        if let Some(&(second, _)) = page.get(1)
            && chunks[second].table_header == Some(first)
        {
            continued += 1;
            assert!(is_header(first));
        }
        // A body row never starts a page without its header.
        assert!(chunks[first].table_header.is_none(), "row without header");
    }
    assert!(continued >= 1, "the long table continues on another page");
}

#[test]
fn toc_page_numbers_match_the_headings() {
    let doc = layout_document(&sample_markdown(), &options(), &images).unwrap();
    assert!(doc.pages.len() >= 5, "{} pages", doc.pages.len());
    let chapters: Vec<&DocHeading> = doc.headings.iter().filter(|h| h.level == 1).collect();
    assert_eq!(chapters.len(), 2);
    assert_eq!(
        (chapters[0].number.as_str(), chapters[0].title.as_str()),
        ("1", "Getting started")
    );
    // Title page, contents, then the first chapter.
    assert_eq!(chapters[0].page, 2);
    assert!(chapters[1].page > chapters[0].page);
    for h in &doc.headings {
        match h.level {
            1 | 2 => assert_eq!(h.toc_page_number, Some(h.page + 1), "{}", h.title),
            _ => assert_eq!(h.toc_page_number, None),
        }
        assert!(h.y >= DocOptions::default().margins.top - 1e-9);
    }
    let sections: Vec<&str> = doc
        .headings
        .iter()
        .filter(|h| h.level == 2)
        .map(|h| h.number.as_str())
        .collect();
    assert_eq!(sections, ["1.1", "2.1", "2.2"]);
    // A chapter heading is the first thing on its page.
    for h in &chapters {
        assert!((h.y - DocOptions::default().margins.top).abs() < 1e-9);
    }
}

#[test]
fn pdf_has_all_pages_and_vector_figures() {
    let md = "# One\n\nText.\n\n![Vector](fig/vector.png)\n\n# Two\n\nMore text.";
    let pdf = markdown_to_pdf(md, &options(), &images).unwrap();
    assert!(pdf.starts_with(b"%PDF"));
    // Title, contents, two chapters.
    assert_eq!(count(&pdf, b"/Type /Pages /Kids"), 1);
    assert_eq!(count(&pdf, b"/Count 4 >>"), 1, "page tree");
    assert_eq!(count(&pdf, b"/Font"), 0, "text is drawn as outlines");
    assert_eq!(
        count(&pdf, b"/Subtype /Image"),
        0,
        "vector figure stays vector"
    );
    assert_eq!(count(&pdf, b"/Type /Outlines"), 1);
    // A PNG figure becomes one image, even when used twice.
    let md = "![A](fig/raster.png)\n\n![B](fig/raster.png)";
    let pdf = markdown_to_pdf(md, &DocOptions::default(), &images).unwrap();
    assert_eq!(count(&pdf, b"/Count 1 >>"), 1);
    assert_eq!(
        count(&pdf, b"/Subtype /Image"),
        1,
        "shared, opaque without a mask"
    );
}

#[test]
fn errors() {
    let missing = markdown_to_pdf("![x](fig/none.png)", &options(), &images);
    assert!(matches!(missing, Err(DocError::MissingImage(p)) if p == "fig/none.png"));
    let bad = |_: &str| Some(DocImage::Png(b"nope".to_vec()));
    assert!(matches!(
        markdown_to_pdf("![x](a.png)", &options(), &bad),
        Err(DocError::InvalidImage(_))
    ));
    let tiny = DocOptions {
        page: PageSize {
            width: 100.0,
            height: 100.0,
        },
        ..DocOptions::default()
    };
    assert!(matches!(
        markdown_to_pdf("x", &tiny, &images),
        Err(DocError::InvalidOptions(_))
    ));
    // An empty document is one blank page.
    let empty = layout_document("", &DocOptions::default(), &images).unwrap();
    assert_eq!(empty.pages.len(), 1);
}
