//! Geometry tests for `$…$` formulas against the bundled font, plus an SVG sample sheet.

use std::fmt::Write as _;
use std::path::PathBuf;

use kurbo::{BezPath, PathEl, Rect, Shape};
use novaplot_text::{TextLayout, TextStyle, layout, measure, try_layout};

/// Bounding boxes of the closed contours of all runs, in drawing order.
fn contours(l: &TextLayout) -> Vec<Rect> {
    let mut out = Vec::new();
    for run in &l.runs {
        let mut current = BezPath::new();
        for el in run.path.elements() {
            if matches!(el, PathEl::MoveTo(_)) && !current.elements().is_empty() {
                out.push(current.bounding_box());
                current = BezPath::new();
            }
            current.push(*el);
        }
        if !current.elements().is_empty() {
            out.push(current.bounding_box());
        }
    }
    out
}

fn union(rects: impl IntoIterator<Item = Rect>) -> Rect {
    rects
        .into_iter()
        .reduce(|a, b| a.union(b))
        .expect("at least one contour")
}

/// The widest flat contour: a fraction bar or a radical's overline.
fn widest_bar(c: &[Rect]) -> Rect {
    *c.iter()
        .filter(|r| r.width() > 4.0 * r.height())
        .max_by(|a, b| a.width().total_cmp(&b.width()))
        .expect("a bar")
}

fn style() -> TextStyle {
    TextStyle::default()
}

#[test]
fn fraction_numerator_above_denominator_below() {
    let l = layout(r"$\frac{a}{b}$", &style());
    let base = l.metrics.baseline;
    let c = contours(&l);
    let bar = widest_bar(&c);
    let num = union(c.iter().copied().filter(|r| r.y1 <= bar.y0 + 0.01));
    let den = union(c.iter().copied().filter(|r| r.y0 >= bar.y1 - 0.01));
    // The bar sits on the math axis, above the baseline.
    assert!(bar.y1 < base, "{bar:?} baseline {base}");
    assert!(num.y1 < base && num.y1 < bar.y0, "{num:?}");
    assert!(den.y1 > base && den.y0 > bar.y1, "{den:?}");
    // Numerator and denominator are centred on the bar and no wider than it.
    for part in [num, den] {
        assert!(
            (part.center().x - bar.center().x).abs() < 1.0,
            "{part:?} {bar:?}"
        );
        assert!(part.width() <= bar.width() + 0.5);
    }
    // Script size: the numerator letter is smaller than a text-size one.
    let a = union(contours(&layout("$a$", &style())));
    assert!(num.height() < 0.8 * a.height());
}

#[test]
fn scripts_stack_right_of_the_base() {
    let l = layout("$x^2_i$", &style());
    let base = l.metrics.baseline;
    let x = union(contours(&layout("$x$", &style())));
    let c = contours(&l);
    let scripts: Vec<Rect> = c.into_iter().filter(|r| r.x0 > x.x1 - 1.0).collect();
    // The dot of the `i` is above the baseline too, but well below the superscript.
    let sup = union(scripts.iter().copied().filter(|r| r.y1 < base - 4.0));
    let sub = union(scripts.iter().copied().filter(|r| r.y1 > base));
    assert!(
        sup.y1 < sub.y0,
        "superscript {sup:?} above subscript {sub:?}"
    );
    assert!(sup.y1 < base - 0.3 * 12.0, "{sup:?}");
    assert!(sub.y1 > base + 0.1 * 12.0, "{sub:?}");
    // Both start right of the base; `x^2_i` and `x_i^2` are the same.
    assert!(sup.x0 >= x.x1 - 1.0 && sub.x0 >= x.x1 - 1.5);
    assert_eq!(layout("$x_i^2$", &style()), l);
    // Scripts are smaller.
    let two = union(contours(&layout("$2$", &style())));
    assert!((sup.height() - 0.7 * two.height()).abs() < 0.3, "{sup:?}");
}

#[test]
fn sqrt_overline_spans_radicand() {
    let l = layout(r"$\sqrt{x^2+y^2}$", &style());
    let c = contours(&l);
    let bar = widest_bar(&c);
    let radicand = union(c.iter().copied().filter(|r| r.x0 > bar.x0 && r.y0 > bar.y1));
    assert!(
        bar.x0 <= radicand.x0 && bar.x1 >= radicand.x1,
        "{bar:?} {radicand:?}"
    );
    assert!(bar.y1 < radicand.y0, "overline above the radicand");
    // The radical sign reaches from the overline down below the baseline.
    let sign = union(c.iter().copied().filter(|r| r.x1 <= bar.x0 + 1.0));
    assert!(
        sign.y0 <= bar.y1 && sign.y1 > l.metrics.baseline,
        "{sign:?}"
    );
    // A taller radicand gives a taller sign.
    let short = contours(&layout(r"$\sqrt{x}$", &style()));
    let short_bar = widest_bar(&short);
    let short_sign = union(short.iter().copied().filter(|r| r.x1 <= short_bar.x0 + 1.0));
    assert!(sign.height() > short_sign.height() + 3.0);
    // An index sits left, above the hook.
    let root3 = contours(&layout(r"$\sqrt[3]{x}$", &style()));
    let three = root3
        .iter()
        .min_by(|a, b| a.x0.total_cmp(&b.x0))
        .expect("index");
    assert!(three.y1 < l.metrics.baseline - 2.0);
}

#[test]
fn left_right_delimiters_grow_with_contents() {
    let l = layout(r"$\left(\frac{a}{b}\right)$", &style());
    let c = contours(&l);
    let left = *c.iter().min_by(|a, b| a.x0.total_cmp(&b.x0)).expect("left");
    let right = *c
        .iter()
        .max_by(|a, b| a.x1.total_cmp(&b.x1))
        .expect("right");
    let inner = union(
        c.iter()
            .copied()
            .filter(|r| r.x0 > left.x1 - 0.01 && r.x1 < right.x0 + 0.01),
    );
    assert!(left.height() >= 0.95 * inner.height(), "{left:?} {inner:?}");
    assert!(right.height() >= 0.95 * inner.height());
    assert!(left.y0 <= inner.y0 + 1.0 && left.y1 >= inner.y1 - 1.0);
    // Plain contents keep the normal glyph size.
    let small = contours(&layout(r"$\left(x\right)$", &style()));
    let plain = contours(&layout("$(x)$", &style()));
    assert!((small[0].height() - plain[0].height()).abs() < 1e-6);
    assert!(left.height() > plain[0].height() + 3.0);
    // Built-up brackets and bars are as tall as well.
    for src in [
        r"$\left[\frac{a}{b}\right]$",
        r"$\left|\frac{a}{b}\right|$",
        r"$\left\{\frac{a}{b}\right\}$",
    ] {
        let c = contours(&layout(src, &style()));
        let first = c.iter().min_by(|a, b| a.x0.total_cmp(&b.x0)).unwrap();
        assert!(first.height() >= 0.95 * inner.height(), "{src}: {first:?}");
    }
}

#[test]
fn sum_limits_above_and_below_integral_beside() {
    let l = layout(r"$\sum_{i=1}^{n}$", &style());
    let c = contours(&l);
    let sum = *c
        .iter()
        .max_by(|a, b| a.area().total_cmp(&b.area()))
        .expect("sum");
    let above = union(c.iter().copied().filter(|r| r.y1 < sum.y0));
    let below = union(c.iter().copied().filter(|r| r.y0 > sum.y1));
    assert!(
        (above.center().x - sum.center().x).abs() < 1.0,
        "{above:?} {sum:?}"
    );
    assert!(
        (below.center().x - sum.center().x).abs() < 1.0,
        "{below:?} {sum:?}"
    );
    // The symbol is bigger than text and centred on the axis, near the baseline.
    assert!(sum.height() > 12.0);
    assert!(sum.y0 < l.metrics.baseline && sum.y1 > l.metrics.baseline);

    let l = layout(r"$\int_0^1$", &style());
    let c = contours(&l);
    let int = *c
        .iter()
        .max_by(|a, b| a.height().total_cmp(&b.height()))
        .expect("integral");
    let limits: Vec<Rect> = c.iter().copied().filter(|r| *r != int).collect();
    assert!(limits.iter().all(|r| r.x0 > int.center().x), "{limits:?}");
    // Upper limit near the top, lower one near the bottom.
    let top = limits.iter().min_by(|a, b| a.y0.total_cmp(&b.y0)).unwrap();
    let bottom = limits.iter().max_by(|a, b| a.y1.total_cmp(&b.y1)).unwrap();
    assert!(top.y0 < int.y0 + 4.0 && bottom.y1 > int.y1 - 4.0);
}

#[test]
fn operators_are_spaced() {
    let s = style();
    let w = |src: &str| measure(src, &s).width;
    let plus = w("$+$");
    assert!(w("$a+b$") > w("$ab$") + plus + 0.3 * 12.0);
    assert!(w("$a=b$") > w("$ab$") + w("$=$") + 0.4 * 12.0);
    // A leading minus is unary: no space after it.
    assert!(w("$-b$") < w("$a-b$") - w("$a$") - 0.2 * 12.0);
    // Scripts get no medium space.
    let sup = |src: &str| measure(&format!("$x^{{{src}}}$"), &s).width;
    assert!(sup("a+b") < sup("ab") + 0.7 * plus + 0.1);
    // Operator names are upright and spaced from their argument.
    assert!(w(r"$\sin x$") > w(r"$\mathrm{sin}x$") + 1.5);
}

#[test]
fn baseline_matches_surrounding_text() {
    let s = style();
    // Glyphs inside and outside math sit on the same baseline.
    let l = layout("H$H$H", &s);
    let c = contours(&l);
    assert_eq!(c.len(), 3);
    for r in &c {
        assert!((r.y1 - l.metrics.baseline).abs() < 1e-3, "{r:?}");
    }
    // A small formula hardly changes the label box (math boxes use the glyph ink).
    let plain = measure("Intensity (W cm)", &s);
    assert_eq!(measure(r"Intensity ($\mu$W cm)", &s), {
        let mut m = plain;
        m.width = measure(r"Intensity ($\mu$W cm)", &s).width;
        m
    });
    let mixed = measure(r"Intensity ($\mu$W cm$^{-2}$)", &s);
    assert!((mixed.ascent - plain.ascent).abs() < 0.5);
    assert!((mixed.descent - plain.descent).abs() < 1e-6);
    assert!(mixed.ascent <= measure("Intensity (W cm^{-2})", &s).ascent);
    // A tall one grows it.
    let tall = measure(r"Rate $\frac{dI}{dt}$", &s);
    assert!(tall.ascent > plain.ascent && tall.descent >= plain.descent);
    // measure() and layout() agree.
    let src = r"$\int_0^\infty e^{-x^2}\,dx = \frac{\sqrt{\pi}}{2}$";
    assert_eq!(layout(src, &s).metrics, measure(src, &s));
    // Math after a line break goes to the second line.
    let two = layout("a\n$x$", &s);
    let c = contours(&two);
    assert!((c.last().unwrap().y1 - two.lines[1].baseline).abs() < 0.5);
}

#[test]
fn variables_are_italic_digits_upright() {
    let s = style();
    // Synthetic italic leans the letter to the right of the text-mode letter.
    let text = union(contours(&layout("H", &s)));
    let math = union(contours(&layout("$H$", &s)));
    assert!(math.x1 > text.x1 + 1.0);
    let rm = union(contours(&layout(r"$\mathrm{H}$", &s)));
    assert!((rm.x1 - text.x1).abs() < 1e-6);
    let digit = union(contours(&layout("$1$", &s)));
    assert!((digit.x1 - union(contours(&layout("1", &s))).x1).abs() < 1e-6);
    // Bold math is heavier.
    assert!(measure(r"$\mathbf{H}$", &s).width > measure(r"$\mathrm{H}$", &s).width);
    // Colour applies to formulas.
    let red = layout("{color=#ff0000}$x$ {/color}y", &s);
    assert_eq!(red.runs[0].color, [255, 0, 0, 255]);
}

#[test]
fn invalid_math_renders_literally() {
    let s = style();
    for (bad, escaped) in [
        ("$x", r"\$x"),
        (r"$\frac{a}$", r"\$\\frac\{a\}\$"),
        (r"$\nope$", r"\$\\nope\$"),
    ] {
        assert!(try_layout(bad, &s).is_err(), "{bad}");
        let l = layout(bad, &s);
        assert_eq!(l, try_layout(escaped, &s).unwrap(), "{bad}");
        assert_eq!(measure(bad, &s), l.metrics);
    }
}

fn target_dir() -> PathBuf {
    std::env::var_os("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target"))
}

/// Sample labels with their layout box (grey) and baseline (red), for visual review.
const SAMPLES: [&str; 18] = [
    r"$\frac{dI}{dt}$",
    r"$\sqrt{x^2+y^2}$",
    r"$E = mc^2$",
    r"$\int_0^\infty e^{-x^2}\,dx = \frac{\sqrt{\pi}}{2}$",
    r"$\left(\frac{a}{b}\right)^2$",
    r"Intensity ($\mu$W cm$^{-2}$)",
    r"$\Delta T$ (K)",
    r"$\sum_{i=1}^{n} x_i^2 \leq \prod_{k} a_k$",
    r"$\lim_{x\to 0} \frac{\sin x}{x} = 1$",
    r"$\hat{x}, \bar{y}, \vec{v}, \dot{x}, \ddot{x}, \tilde{n}, \overline{AB}$",
    r"$\sqrt[3]{8} = 2, \quad \alpha \pm \beta \times \gamma \neq \varepsilon$",
    r"$\left[\int_a^b f(x)\,dx\right] \approx \left\{ \frac{1}{2} \right\} \propto \left| \frac{\partial \phi}{\partial t} \right|$",
    r"$\mathrm{d}E/\mathrm{d}t \; \mathbf{F} = m\mathbf{a}$, $\text{if } x > 0$",
    r"$\nabla \cdot \vec{E} = \frac{\rho}{\varepsilon_0}$",
    r"$\oint_C \vec{B} \cdot d\vec{l} = \mu_0 I$",
    r"$T = 25\,^\circ\mathrm{C}$, $\lambda = 532$ nm, $\ldots$ $\cdots$",
    r"$f'(x) = \exp(-x) \cos \theta \rightarrow \infty$",
    r"$\left( \sqrt{\frac{\sum_i x_i^2}{N - 1}} \right)$",
];

#[test]
fn write_svg_samples() {
    let mut body = String::new();
    let mut y = 10.0;
    let mut width: f64 = 0.0;
    for (i, text) in SAMPLES.iter().enumerate() {
        let style = TextStyle {
            size: if i % 3 == 0 { 18.0 } else { 14.0 },
            ..TextStyle::default()
        };
        let l = try_layout(text, &style).unwrap_or_else(|e| panic!("{text}: {e}"));
        let m = l.metrics;
        width = width.max(m.width + 20.0);
        writeln!(body, r#"<g transform="translate(10 {y})">"#).unwrap();
        writeln!(
            body,
            r##"<rect width="{w}" height="{h}" fill="none" stroke="#ccc" stroke-width="0.25"/><line x2="{w}" y1="{b}" y2="{b}" stroke="#f99" stroke-width="0.25"/>"##,
            w = m.width,
            h = m.height,
            b = m.baseline
        )
        .unwrap();
        for run in &l.runs {
            let [r, g, b, _] = run.color;
            writeln!(
                body,
                r#"<path d="{}" fill="rgb({r},{g},{b})"/>"#,
                run.path.to_svg()
            )
            .unwrap();
        }
        body.push_str("</g>\n");
        y += m.height + 12.0;
    }
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{width}pt" height="{y}pt" viewBox="0 0 {width} {y}">
<rect width="100%" height="100%" fill="white"/>
{body}</svg>
"#
    );
    let dir = target_dir().join("latex");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("samples.svg"), svg).unwrap();
}
