//! Unusual text (emoji, scripts the bundled font lacks, control characters, very long labels)
//! lays out without panicking and gives finite outlines and metrics, so exports stay valid.

use novaplot_text::{TextStyle, layout};

fn check(text: &str, style: &TextStyle) {
    let l = layout(text, style);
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
fn unusual_text_has_finite_geometry() {
    let samples = [
        "😀🎉 emoji",
        "👩‍👩‍👧 zwj family",
        "🇩🇪 flag",
        "e\u{301}\u{302}\u{303} combining",
        "שלום עולם mixed RTL",
        "مرحبا",
        "漢字かなカナ",
        "tab\tcr\rnul\0 bell\u{7}",
        "\u{200b}\u{feff}\u{202e}override",
        "\u{fffd}\u{10ffff}",
        "",
        "\n\n\n",
        "$\\alpha^{😀}_{漢}$",
        "x^{y^{z^{w^{v}}}}",
    ];
    for style in [
        TextStyle::default(),
        TextStyle {
            markup: false,
            ..TextStyle::default()
        },
    ] {
        for s in samples {
            check(s, &style);
        }
    }
}

#[test]
fn very_long_text_lays_out() {
    let long = "Long label with ünïcödé ".repeat(4000);
    check(&long, &TextStyle::default());
    let lines = "line\n".repeat(5000);
    check(&lines, &TextStyle::default());
}
