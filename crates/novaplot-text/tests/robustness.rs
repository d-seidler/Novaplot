//! Hostile input: deep nesting, unusable sizes, line separators, missing glyphs, and random
//! markup and math (no panics, finite geometry, measuring agrees with layout, cache is exact).

use kurbo::{Rect, Shape};
use novaplot_text::markup::{self, MAX_NESTING};
use novaplot_text::{HAlign, MarkupError, TextLayout, TextStyle, layout, measure, try_layout};

fn ink(l: &TextLayout) -> Option<Rect> {
    l.runs
        .iter()
        .map(|r| r.path.bounding_box())
        .reduce(|a, b| a.union(b))
}

fn assert_finite(text: &str, l: &TextLayout) {
    let m = l.metrics;
    for v in [m.width, m.height, m.ascent, m.descent, m.baseline] {
        assert!(v.is_finite(), "{text:?}: metric {v}");
    }
    for run in &l.runs {
        for el in run.path.elements() {
            if let Some(p) = el.end_point() {
                assert!(p.x.is_finite() && p.y.is_finite(), "{text:?}: point {p:?}");
            }
        }
    }
}

#[test]
fn deep_nesting_is_an_error_not_a_stack_overflow() {
    // Without the limit, 1000 levels already overflowed the stack.
    let n = 5_000;
    let deep = [
        format!("{}x{}", "x^{".repeat(n), "}".repeat(n)),
        format!("{}x{}", "{color=#ff0000}".repeat(n), "{/color}".repeat(n)),
        format!("${}x{}$", "{".repeat(n), "}".repeat(n)),
        format!("${}x{}$", "x^{".repeat(n), "}".repeat(n)),
        format!("${}{}$", "^{".repeat(n), "}".repeat(n)),
        format!("${}x$", "\\sqrt ".repeat(n)),
        format!("${}x$", "\\hat ".repeat(n)),
        format!("${}x{}$", "\\left(".repeat(n), "\\right)".repeat(n)),
        format!("${}x{}$", "\\sqrt[".repeat(n), "]x".repeat(n)),
    ];
    for s in &deep {
        let err = try_layout(s, &TextStyle::default()).unwrap_err();
        assert!(matches!(err, MarkupError::TooDeep { .. }), "{err:?}");
        assert!(err.pos() < s.len());
        // Shown literally instead.
        let l = layout(s, &TextStyle::default());
        assert_eq!(l.metrics.line_count, 1);
    }
    // Reasonable nesting still works.
    let depth = 10;
    for s in [
        format!("{}x{}", "x^{".repeat(depth), "}".repeat(depth)),
        format!("${}x{}$", "x^{".repeat(depth), "}".repeat(depth)),
        format!("${}x$", "\\sqrt ".repeat(depth)),
        format!("${}x{}$", "\\frac{1}{".repeat(depth), "}".repeat(depth)),
    ] {
        try_layout(&s, &TextStyle::default()).unwrap();
    }
    assert!(markup::parse(&"**a**".repeat(MAX_NESTING * 4)).is_ok());
}

#[test]
fn unicode_line_separators_break_lines() {
    let style = TextStyle::default();
    let expected = layout("a\nb", &style);
    for s in ["a\u{2028}b", "a\u{2029}b"] {
        let l = layout(s, &style);
        assert_eq!(l.metrics.line_count, 2, "{s:?}");
        assert_eq!(l, expected, "{s:?}");
    }
}

#[test]
fn unusable_sizes_give_finite_layouts_quickly() {
    let base = TextStyle::default();
    for size in [
        0.0,
        -12.0,
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
        1e30,
        1e-30,
    ] {
        for line_spacing in [1.2, f64::NAN, f64::INFINITY, -3.0] {
            let style = TextStyle {
                size,
                line_spacing,
                ..base
            };
            let text = "Ab\n$\\sqrt[3]{x}^2 \\vec{v}$";
            let l = layout(text, &style);
            assert_finite(text, &l);
            assert!(l.metrics.height >= 0.0, "{size} {line_spacing}");
            assert_eq!(measure(text, &style), l.metrics);
        }
    }
    let huge = layout("x", &TextStyle { size: 1e30, ..base });
    assert!(huge.metrics.width > 0.0);
}

#[test]
fn missing_math_glyph_is_measured_as_drawn() {
    // The replacement box of a character missing from the font takes its real height, so a
    // fraction does not overlap it and the ink stays inside the layout box.
    let l = layout("$\\dfrac{漢}{漢}$", &TextStyle::default());
    let ink = ink(&l).unwrap();
    assert!(ink.y0 >= -0.01, "{ink:?} vs {:?}", l.metrics);
    assert!(
        ink.y1 <= l.metrics.height + 0.01,
        "{ink:?} vs {:?}",
        l.metrics
    );
    assert!(
        l.metrics.ascent
            > layout("$\\dfrac{x}{x}$", &TextStyle::default())
                .metrics
                .ascent
    );
}

/// Small deterministic generator (xorshift), so the properties need no extra dependency.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn pick<'a>(&mut self, items: &[&'a str]) -> &'a str {
        items[(self.next() % items.len() as u64) as usize]
    }

    fn string(&mut self, tokens: &[&str], max_len: u64) -> String {
        let len = self.next() % max_len;
        (0..len).map(|_| self.pick(tokens)).collect()
    }
}

const MARKUP_TOKENS: &[&str] = &[
    "a",
    "x",
    "1",
    " ",
    "^",
    "_",
    "{",
    "}",
    "*",
    "**",
    "\\",
    "\\\\",
    "\\{",
    "\\*",
    "\\alpha",
    "\\Omega",
    "\\deg",
    "\\mu ",
    "\\newline",
    "\\foo",
    "{color=#ff0000}",
    "{/color}",
    "{color=#12}",
    "$",
    "\\$",
    "\n",
    "\r",
    "\u{2028}",
    "é",
    "e\u{301}",
    "😀",
    "👩‍👩‍👧",
    "ש",
    "م",
    "漢",
    "\t",
    "\0",
    "\u{202e}",
];

const MATH_TOKENS: &[&str] = &[
    "x",
    "2",
    " ",
    "+",
    "-",
    "=",
    "(",
    ")",
    "[",
    "]",
    "|",
    "^",
    "_",
    "'",
    "{",
    "}",
    "~",
    "\\frac",
    "\\dfrac",
    "\\sqrt",
    "\\sqrt[3]",
    "[",
    "\\left",
    "\\right",
    "\\left(",
    "\\right)",
    "\\left.",
    "\\right|",
    "\\left\\{",
    "\\right\\}",
    "\\sum",
    "\\int",
    "\\lim",
    "\\limits",
    "\\nolimits",
    "\\alpha",
    "\\Gamma",
    "\\infty",
    "\\hat",
    "\\vec",
    "\\overline",
    "\\bar",
    "\\mathbf",
    "\\mathrm",
    "\\text{a b}",
    "\\text{",
    "\\operatorname{f}",
    "\\,",
    "\\!",
    "\\quad",
    "\\unknown",
    "\\",
    "\\$",
    "😀",
    "漢",
    "e\u{301}",
    "\\{",
    "\\}",
    "\\sin",
];

fn check_input(text: &str, style: &TextStyle) {
    // Parsing never panics; layout falls back to literal text on errors.
    let _ = markup::parse(text);
    let l = layout(text, style);
    assert_finite(text, &l);
    assert!(l.metrics.line_count >= 1);
    assert_eq!(l.lines.len(), l.metrics.line_count, "{text:?}");
    // Measuring (with and without the cache) agrees with the layout.
    assert_eq!(measure(text, style), l.metrics, "{text:?}");
    if let Ok(fresh) = try_layout(text, style) {
        assert_eq!(fresh, l, "{text:?}");
        assert_eq!(novaplot_text::try_measure(text, style).unwrap(), l.metrics);
    }
    // Served from the cache: identical.
    assert_eq!(layout(text, style), l, "{text:?}");
    // The ink stays in the measured box, up to overhangs such as italic slants and accents.
    if let Some(r) = ink(&l) {
        let tol = 0.25 * style.size;
        let m = l.metrics;
        assert!(
            r.x0 >= -tol && r.y0 >= -tol && r.x1 <= m.width + tol && r.y1 <= m.height + tol,
            "{text:?}: ink {r:?} outside box {}x{}",
            m.width,
            m.height
        );
    }
}

#[test]
fn random_markup_never_panics() {
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    let styles = [
        TextStyle::default(),
        TextStyle {
            bold: true,
            italic: true,
            align: HAlign::Right,
            size: 7.0,
            ..TextStyle::default()
        },
        TextStyle {
            markup: false,
            ..TextStyle::default()
        },
    ];
    for i in 0..400 {
        let text = rng.string(MARKUP_TOKENS, 24);
        check_input(&text, &styles[i % styles.len()]);
    }
}

/// A valid formula of nesting depth at most `depth`.
fn formula(rng: &mut Rng, depth: u32) -> String {
    let atoms = [
        "x",
        "2",
        "+",
        "-",
        "=",
        "\\alpha",
        "\\Gamma",
        "\\infty",
        "漢",
        "\\sum",
        "\\int",
        "\\lim",
        "\\sin",
        "\\,",
        "\\!",
        "\\quad",
        "\\text{a b}",
        "'",
        "\\ldots",
        "(",
        ")",
    ];
    let len = 1 + rng.next() % 4;
    let mut out = String::new();
    for _ in 0..len {
        let inner = |rng: &mut Rng| {
            if depth == 0 {
                rng.pick(&atoms).to_owned()
            } else {
                formula(rng, depth - 1)
            }
        };
        let piece = match rng.next() % 11 {
            0 => format!("\\frac{{{}}}{{{}}}", inner(rng), inner(rng)),
            1 => format!("\\sqrt{{{}}}", inner(rng)),
            2 => format!("\\sqrt[{}]{{{}}}", inner(rng), inner(rng)),
            3 => format!("x^{{{}}}", inner(rng)),
            4 => format!("x_{{{}}}^{{{}}}", inner(rng), inner(rng)),
            5 => format!("\\left( {} \\right.", inner(rng)),
            6 => format!("\\hat{{{}}}\\vec{{{}}}", inner(rng), inner(rng)),
            7 => format!("\\sum\\limits_{{{}}}^{{{}}}", inner(rng), inner(rng)),
            8 => format!("\\mathbf{{{}}}", inner(rng)),
            _ => rng.pick(&atoms).to_owned(),
        };
        // Keep atoms apart so `\sin` and a following letter stay separate commands.
        out.push_str(&piece);
        out.push(' ');
    }
    out
}

#[test]
fn random_valid_formulas_lay_out() {
    let mut rng = Rng(0x2545_F491_4F6C_DD1D);
    for i in 0..300 {
        let text = format!("${}$", formula(&mut rng, (i % 4) as u32));
        assert!(try_layout(&text, &TextStyle::default()).is_ok(), "{text:?}");
        check_input(&text, &TextStyle::default());
    }
}

#[test]
fn random_math_never_panics() {
    let mut rng = Rng(0xD1B5_4A32_D192_ED03);
    for i in 0..600 {
        let body = rng.string(MATH_TOKENS, 20);
        let text = if i % 3 == 0 {
            format!("a ${body}$ b")
        } else {
            format!("${body}$")
        };
        check_input(&text, &TextStyle::default());
    }
}
