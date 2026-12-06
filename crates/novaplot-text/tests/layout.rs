//! Layout tests against the bundled font.

use kurbo::{Point, Rect, Shape};
use novaplot_text::{
    Anchor, HAlign, Node, TextLayout, TextStyle, layout, layout_nodes, measure, try_layout,
};

fn bbox(layout: &TextLayout) -> Rect {
    layout
        .runs
        .iter()
        .map(|r| r.path.bounding_box())
        .reduce(|a, b| a.union(b))
        .expect("layout has glyphs")
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-3
}

#[test]
fn cached_layouts_match_fresh_ones() {
    let base = TextStyle::default();
    let styles = [
        base,
        TextStyle {
            color: [255, 0, 0, 255],
            ..base
        },
        TextStyle { size: 20.0, ..base },
        TextStyle { bold: true, ..base },
        TextStyle {
            markup: false,
            ..base
        },
        TextStyle {
            align: HAlign::Right,
            ..base
        },
        TextStyle {
            line_spacing: 2.0,
            ..base
        },
    ];
    for text in ["x^{2}", "a\nbb", "x_{1}", "{bad"] {
        for style in &styles {
            let fresh = try_layout(text, style).unwrap_or_else(|_| {
                let literal = TextStyle {
                    markup: false,
                    ..*style
                };
                try_layout(text, &literal).unwrap()
            });
            // First call fills the cache, the second is served from it.
            assert_eq!(layout(text, style), fresh, "{text:?} {style:?}");
            assert_eq!(layout(text, style), fresh, "{text:?} {style:?}");
            assert_eq!(measure(text, style), fresh.metrics, "{text:?} {style:?}");
        }
    }
}

#[test]
fn hello_metrics_snapshot() {
    let m = measure("Hello", &TextStyle::default());
    // DejaVu Sans: advances H+e+l+l+o = 5191/2048 em, hhea ascent 1901, descent 483.
    assert!(close(m.width, 30.416015625), "width {}", m.width);
    assert!(close(m.ascent, 11.138671875), "ascent {}", m.ascent);
    assert!(close(m.descent, 2.830078125), "descent {}", m.descent);
    assert!(close(m.height, m.ascent + m.descent));
    assert!(close(m.baseline, m.ascent));
    // measure() and layout() agree, and layout is deterministic.
    let l = layout("Hello", &TextStyle::default());
    assert_eq!(l.metrics, m);
    assert_eq!(layout("Hello", &TextStyle::default()), l);
}

#[test]
fn glyphs_sit_on_the_baseline() {
    let l = layout("H", &TextStyle::default());
    let b = bbox(&l);
    // "H" is flat-bottomed: bottom exactly on the baseline, cap height ~0.73 em.
    assert!(close(b.y1, l.metrics.baseline), "{b:?}");
    assert!(b.y0 > 0.0 && b.y0 < l.metrics.baseline - 8.0, "{b:?}");
    assert!(b.x0 >= 0.0 && b.x1 <= l.metrics.width + 0.5, "{b:?}");
}

#[test]
fn superscript_raises_and_shrinks() {
    let style = TextStyle::default();
    let plain = layout("2", &style);
    let sup = layout("^{2}", &style);
    let sub = layout("_{2}", &style);
    let (p, s, d) = (bbox(&plain), bbox(&sup), bbox(&sub));
    // Bottom of the digit relative to the baseline.
    let rel = |b: Rect, l: &TextLayout| b.y1 - l.metrics.baseline;
    assert!(close(rel(p, &plain), 0.0));
    assert!(close(rel(s, &sup), -0.4 * 12.0), "{}", rel(s, &sup));
    assert!(close(rel(d, &sub), 0.2 * 12.0), "{}", rel(d, &sub));
    assert!(close(s.height(), 0.7 * p.height()));
    // The box grows to contain the raised glyph.
    assert!(sup.metrics.ascent > plain.metrics.ascent);
    assert!(s.y0 >= 0.0);
    // Nested scripts keep going up.
    let nested = layout("^{2^{2}}", &style);
    assert!(nested.metrics.ascent > sup.metrics.ascent);
}

#[test]
fn colour_runs_split() {
    let style = TextStyle::default();
    let l = layout("a{color=#ff0000}b{/color}c", &style);
    let colors: Vec<_> = l.runs.iter().map(|r| r.color).collect();
    assert_eq!(
        colors,
        vec![[0, 0, 0, 255], [255, 0, 0, 255], [0, 0, 0, 255]]
    );
    // Runs follow text order.
    assert!(l.runs[0].path.bounding_box().x1 <= l.runs[1].path.bounding_box().x0 + 0.1);
    // Same colour with other styles stays one run; spaces produce no empty runs.
    let l = layout("x^{2} **y** *z*  ", &style);
    assert_eq!(l.runs.len(), 1);
    let l = layout("{color=#00ff0080}  {/color}a", &style);
    assert_eq!(l.runs.len(), 1);
    assert_eq!(l.runs[0].color, [0, 0, 0, 255]);
    // Base colour from the style.
    let blue = TextStyle {
        color: [0, 0, 255, 255],
        ..style
    };
    assert_eq!(layout("a", &blue).runs[0].color, [0, 0, 255, 255]);
}

#[test]
fn bold_and_italic_differ() {
    let style = TextStyle::default();
    let regular = layout("H", &style);
    let bold = layout("**H**", &style);
    let italic = layout("*H*", &style);
    assert!(bold.metrics.width > regular.metrics.width);
    assert_ne!(regular.runs[0].path, bold.runs[0].path);
    // Synthetic oblique leans the top of the glyph to the right.
    assert!(bbox(&italic).x1 > bbox(&regular).x1 + 1.0);
    let style_bold = TextStyle {
        bold: true,
        ..style
    };
    assert_eq!(layout("H", &style_bold), bold);
}

#[test]
fn invalid_markup_renders_literally() {
    let style = TextStyle::default();
    assert!(try_layout("x^{2", &style).is_err());
    let l = layout("x^{2", &style);
    assert_eq!(l, try_layout(r"x\^\{2", &style).unwrap());
    assert_eq!(measure("x^{2", &style), l.metrics);
}

#[test]
fn empty_text_has_line_metrics() {
    let style = TextStyle::default();
    let l = layout("", &style);
    assert!(l.runs.is_empty());
    assert_eq!(l.metrics.width, 0.0);
    assert_eq!(l.metrics.ascent, measure("Hello", &style).ascent);
}

#[test]
fn single_line_metrics() {
    let l = layout("Hello", &TextStyle::default());
    assert_eq!(l.metrics.line_count, 1);
    assert_eq!(l.lines.len(), 1);
    assert_eq!(l.lines[0].x, 0.0);
    assert!(close(l.lines[0].width, l.metrics.width));
    assert!(close(l.lines[0].baseline, l.metrics.baseline));
}

#[test]
fn two_lines_are_taller_by_line_spacing() {
    for spacing in [1.0, 1.2, 1.5] {
        let style = TextStyle {
            size: 10.0,
            line_spacing: spacing,
            ..TextStyle::default()
        };
        let one = measure("Hello", &style);
        let two = measure("Hello\nHello", &style);
        assert_eq!(two.line_count, 2);
        assert!(close(two.height - one.height, spacing * 10.0), "{two:?}");
        assert!(close(two.ascent, one.ascent));
        assert!(close(two.width, one.width));
    }
    // `\newline`, `\r\n` and a real newline are the same break.
    let style = TextStyle::default();
    let a = layout("ab\ncd", &style);
    assert_eq!(layout(r"ab\newline cd", &style), a);
    assert_eq!(layout("ab\r\ncd", &style), a);
    // Scripts work per line and a trailing break adds an empty line.
    let s = layout("x^{2}\ny_{i}", &style);
    assert_eq!(s.metrics.line_count, 2);
    assert!(s.metrics.ascent > a.metrics.ascent);
    assert!(s.metrics.descent > a.metrics.descent);
    assert_eq!(measure("a\n", &style).line_count, 2);
    // The second line's glyphs sit on the second baseline.
    let h = layout("\nH", &style);
    assert!(close(bbox(&h).y1, h.lines[1].baseline));
    assert!(close(h.lines[1].baseline - h.lines[0].baseline, 1.2 * 12.0));
}

#[test]
fn alignment_offsets_match_line_widths() {
    let text = "Hello world\nHi";
    let left = layout(text, &TextStyle::default());
    let (wide, narrow) = (left.lines[0].width, left.lines[1].width);
    assert!(close(left.metrics.width, wide));
    assert!(narrow < wide);
    for (align, factor) in [
        (HAlign::Left, 0.0),
        (HAlign::Center, 0.5),
        (HAlign::Right, 1.0),
    ] {
        let style = TextStyle {
            align,
            ..TextStyle::default()
        };
        let l = layout(text, &style);
        assert_eq!(l.lines[0].x, 0.0);
        assert!(close(l.lines[1].x, factor * (wide - narrow)), "{align:?}");
        // The wider first line still starts at the left edge.
        assert!(close(bbox(&l).x0, bbox(&left).x0));
        assert_eq!(l.metrics, left.metrics);
    }
    // The outlines of the short line (own colour, so its own run) move by the offset.
    let text = "{color=#ff0000}Hi{/color}\nHello world";
    let right = layout(
        text,
        &TextStyle {
            align: HAlign::Right,
            ..TextStyle::default()
        },
    );
    let left = layout(text, &TextStyle::default());
    let x0 = |l: &TextLayout| l.runs[0].path.bounding_box().x0;
    assert!(close(x0(&right) - x0(&left), wide - narrow));
}

#[test]
fn anchors_map_to_pos() {
    let l = layout("Hello\nworld", &TextStyle::default());
    let (w, h, b) = (l.metrics.width, l.metrics.height, l.metrics.baseline);
    let pos = Point::new(100.0, 50.0);
    let cases = [
        (Anchor::TopLeft, Point::new(0.0, 0.0)),
        (Anchor::Top, Point::new(w / 2.0, 0.0)),
        (Anchor::TopRight, Point::new(w, 0.0)),
        (Anchor::Left, Point::new(0.0, h / 2.0)),
        (Anchor::Center, Point::new(w / 2.0, h / 2.0)),
        (Anchor::Right, Point::new(w, h / 2.0)),
        (Anchor::BottomLeft, Point::new(0.0, h)),
        (Anchor::Bottom, Point::new(w / 2.0, h)),
        (Anchor::BottomRight, Point::new(w, h)),
        (Anchor::Baseline, Point::new(0.0, b)),
    ];
    for (anchor, local) in cases {
        for degrees in [0.0, 30.0, 90.0] {
            let p = l.placement(pos, anchor, degrees) * local;
            assert!(p.distance(pos) < 1e-9, "{anchor:?} {degrees}: {p:?}");
        }
        // Unrotated: the box is just translated.
        let c = l.placed_bounds(pos, anchor, 0.0);
        assert!(close(c[0].x, pos.x - local.x) && close(c[0].y, pos.y - local.y));
        assert!(close(c[2].x - c[0].x, w) && close(c[2].y - c[0].y, h));
    }
}

#[test]
fn rotation_is_counter_clockwise_and_swaps_bounds() {
    let l = layout("Hello\nworld", &TextStyle::default());
    let (w, h) = (l.metrics.width, l.metrics.height);
    let pos = Point::new(10.0, 20.0);
    let pts = l.placed_bounds(pos, Anchor::Center, 90.0);
    let r = pts
        .iter()
        .fold(Rect::from_points(pts[0], pts[0]), |r, p| r.union_pt(*p));
    assert!(close(r.width(), h) && close(r.height(), w), "{r:?}");
    assert!(close(r.center().x, pos.x) && close(r.center().y, pos.y));
    // Counter-clockwise on a y-down page: the text's +x direction points up (-y).
    let a = l.placement(pos, Anchor::TopLeft, 90.0);
    let dir = a * Point::new(1.0, 0.0) - a * Point::ZERO;
    assert!(close(dir.x, 0.0) && close(dir.y, -1.0), "{dir:?}");
    // Glyph bounds after placement lie inside the placed box.
    let ink = a.transform_rect_bbox(bbox(&l));
    let pts = l.placed_bounds(pos, Anchor::TopLeft, 90.0);
    let boxr = pts
        .iter()
        .fold(Rect::from_points(pts[0], pts[0]), |r, p| r.union_pt(*p));
    assert!(
        boxr.inflate(0.5, 0.5).contains_rect(ink),
        "{boxr:?} {ink:?}"
    );
}

#[test]
fn plain_mode_shows_text_literally() {
    let markup = TextStyle::default();
    let plain = TextStyle {
        markup: false,
        ..TextStyle::default()
    };
    for src in ["$x^2$", "x^{2}_i \\alpha **b**", "a\\", "{x"] {
        let p = layout(src, &plain);
        // Exactly the typed characters, as one literal text node.
        let literal = layout_nodes(&[Node::Text(src.to_owned())], &markup);
        assert_eq!(p, literal, "{src}");
        assert_eq!(measure(src, &plain), p.metrics);
        assert_eq!(try_layout(src, &plain).unwrap(), p);
    }
    // Markup mode is unchanged and differs from the literal rendering.
    let m = layout("$x^2$", &markup);
    let p = layout("$x^2$", &plain);
    assert_eq!(m, try_layout("$x^2$", &markup).unwrap());
    assert!(!close(m.metrics.width, p.metrics.width));
    assert!(p.metrics.width > m.metrics.width);
    // Line breaks still apply.
    assert_eq!(layout("a^b\nc", &plain).lines.len(), 2);
}
