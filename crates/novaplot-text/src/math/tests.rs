use super::*;
use crate::markup::{Delimiter, MarkupError, Node, parse};

fn math(src: &str) -> Vec<MathNode> {
    match parse(src).unwrap().as_slice() {
        [Node::Math(nodes)] => nodes.clone(),
        other => panic!("{src:?} gave {other:?}"),
    }
}

fn ch(c: char) -> MathNode {
    MathNode::Char {
        ch: c,
        class: char_class(c),
    }
}

fn chars(s: &str) -> Vec<MathNode> {
    s.chars().map(ch).collect()
}

fn scripts(base: MathNode, sub: Option<&str>, sup: Option<&str>) -> MathNode {
    MathNode::Scripts {
        base: Box::new(base),
        sub: sub.map(chars),
        sup: sup.map(chars),
    }
}

#[test]
fn dollar_switches_mode_and_escapes() {
    assert_eq!(
        parse("a $x$ b").unwrap(),
        vec![
            Node::Text("a ".into()),
            Node::Math(vec![ch('x')]),
            Node::Text(" b".into())
        ]
    );
    assert_eq!(parse(r"5 \$").unwrap(), vec![Node::Text("5 $".into())]);
    assert_eq!(math(r"$\$$"), vec![ch('$')]);
    // Spaces are ignored, `-` is a minus sign.
    assert_eq!(math("$a - b$"), vec![ch('a'), ch('−'), ch('b')]);
    assert_eq!(char_class('−'), AtomClass::Bin);
    assert_eq!(char_class('='), AtomClass::Rel);
    // Math inside a text group.
    assert!(matches!(
        &parse("**$x$**").unwrap()[0],
        Node::Group { children, .. } if matches!(children[0], Node::Math(_))
    ));
}

#[test]
fn combining_marks_stay_with_their_character() {
    let accented = MathNode::Group(chars("e\u{301}\u{302}"));
    assert_eq!(
        math("$x^e\u{301}\u{302}y$"),
        vec![
            MathNode::Scripts {
                base: Box::new(ch('x')),
                sub: None,
                sup: Some(vec![accented]),
            },
            ch('y')
        ]
    );
    assert_eq!(math("$ab$"), chars("ab"));
}

#[test]
fn scripts_stack() {
    let both = scripts(ch('x'), Some("i"), Some("2"));
    assert_eq!(math("$x_i^2$"), vec![both.clone()]);
    assert_eq!(math("$x^2_i$"), vec![both]);
    assert_eq!(
        math("$x^{-1}$"),
        vec![MathNode::Scripts {
            base: Box::new(ch('x')),
            sub: None,
            sup: Some(vec![ch('−'), ch('1')]),
        }]
    );
    assert_eq!(
        math("$^2$"),
        vec![scripts(MathNode::Group(vec![]), None, Some("2"))]
    );
    assert_eq!(math("$f'$"), chars("f′"));
    assert_eq!(
        math("$f'^2$"),
        vec![ch('f'), scripts(ch('′'), None, Some("2"))]
    );
    // A command as a script argument takes its own arguments.
    assert_eq!(
        math(r"$e^\frac12$"),
        vec![MathNode::Scripts {
            base: Box::new(ch('e')),
            sub: None,
            sup: Some(vec![MathNode::Frac {
                num: chars("1"),
                den: chars("2"),
                style: FracStyle::Auto
            }]),
        }]
    );
}

#[test]
fn fractions_and_roots() {
    assert_eq!(
        math(r"$\frac{dI}{dt}$"),
        vec![MathNode::Frac {
            num: chars("dI"),
            den: chars("dt"),
            style: FracStyle::Auto
        }]
    );
    assert!(matches!(
        math(r"$\dfrac a b$")[0],
        MathNode::Frac {
            style: FracStyle::Display,
            ..
        }
    ));
    assert_eq!(
        math(r"$\sqrt{x}$"),
        vec![MathNode::Sqrt {
            index: None,
            body: chars("x")
        }]
    );
    assert_eq!(
        math(r"$\sqrt[3]{x}$"),
        vec![MathNode::Sqrt {
            index: Some(chars("3")),
            body: chars("x")
        }]
    );
}

#[test]
fn big_operators_and_names() {
    let sum = MathNode::BigOp {
        symbol: '∑',
        limits: true,
    };
    assert_eq!(
        math(r"$\sum_{i=1}^{n}$"),
        vec![MathNode::Scripts {
            base: Box::new(sum),
            sub: Some(chars("i=1")),
            sup: Some(chars("n")),
        }]
    );
    assert_eq!(
        math(r"$\int$"),
        vec![MathNode::BigOp {
            symbol: '∫',
            limits: false
        }]
    );
    assert_eq!(
        math(r"$\oint\limits$"),
        vec![MathNode::BigOp {
            symbol: '∮',
            limits: true
        }]
    );
    assert_eq!(
        math(r"$\prod_i\nolimits$")[0],
        MathNode::Scripts {
            base: Box::new(MathNode::BigOp {
                symbol: '∏',
                limits: false
            }),
            sub: Some(chars("i")),
            sup: None,
        }
    );
    assert_eq!(
        math(r"$\sin x$"),
        vec![
            MathNode::Operator {
                name: "sin".into(),
                limits: false
            },
            ch('x')
        ]
    );
    for name in [
        "sin", "cos", "tan", "exp", "ln", "log", "lim", "max", "min", "det",
    ] {
        let nodes = math(&format!("$\\{name}$"));
        assert!(
            matches!(&nodes[0], MathNode::Operator { name: n, .. } if n == name),
            "{name}"
        );
    }
    assert!(matches!(
        &math(r"$\operatorname{Tr}$")[0],
        MathNode::Operator { name, .. } if name == "Tr"
    ));
}

#[test]
fn delimiters_accents_fonts_text() {
    assert_eq!(
        math(r"$\left( x \right)$"),
        vec![MathNode::Delimited {
            left: Some('('),
            right: Some(')'),
            body: chars("x")
        }]
    );
    for (src, l, r) in [
        (r"$\left[x\right]$", '[', ']'),
        (r"$\left\{x\right\}$", '{', '}'),
        (r"$\left|x\right|$", '|', '|'),
        (r"$\left\|x\right\|$", '‖', '‖'),
        (r"$\left\langle x\right\rangle$", '⟨', '⟩'),
    ] {
        assert!(
            matches!(&math(src)[0], MathNode::Delimited { left: Some(a), right: Some(b), .. } if *a == l && *b == r),
            "{src}"
        );
    }
    assert!(matches!(
        &math(r"$\left. x \right|$")[0],
        MathNode::Delimited { left: None, .. }
    ));
    for (name, accent) in [
        ("hat", Accent::Hat),
        ("bar", Accent::Bar),
        ("vec", Accent::Vec),
        ("dot", Accent::Dot),
        ("ddot", Accent::Ddot),
        ("tilde", Accent::Tilde),
        ("overline", Accent::Overline),
    ] {
        assert_eq!(
            math(&format!("$\\{name}{{v}}$")),
            vec![MathNode::Accent {
                accent,
                body: chars("v")
            }]
        );
    }
    for (name, font) in [
        ("mathrm", MathFont::Roman),
        ("mathbf", MathFont::Bold),
        ("mathit", MathFont::Italic),
    ] {
        assert_eq!(
            math(&format!("$\\{name}{{d}}$")),
            vec![MathNode::Font {
                font,
                body: chars("d")
            }]
        );
    }
    assert_eq!(
        math(r"$\text{ in {m} \mu s}$"),
        vec![MathNode::Text(" in m μs".into())]
    );
}

#[test]
fn symbols_greek_spacing() {
    let expect = [
        ("infty", '∞'),
        ("pm", '±'),
        ("mp", '∓'),
        ("times", '×'),
        ("cdot", '⋅'),
        ("div", '÷'),
        ("leq", '≤'),
        ("geq", '≥'),
        ("neq", '≠'),
        ("approx", '≈'),
        ("equiv", '≡'),
        ("propto", '∝'),
        ("sim", '∼'),
        ("to", '→'),
        ("rightarrow", '→'),
        ("leftarrow", '←'),
        ("Rightarrow", '⇒'),
        ("partial", '∂'),
        ("nabla", '∇'),
        ("degree", '°'),
        ("circ", '∘'),
        ("prime", '′'),
        ("ldots", '…'),
        ("cdots", '⋯'),
        ("alpha", 'α'),
        ("omega", 'ω'),
        ("Gamma", 'Γ'),
        ("epsilon", 'ϵ'),
        ("varepsilon", 'ε'),
        ("vartheta", 'ϑ'),
        ("varphi", 'φ'),
        ("phi", 'ϕ'),
        ("mu", 'μ'),
    ];
    for (name, c) in expect {
        assert_eq!(math(&format!("$\\{name}$")), vec![ch(c)], "{name}");
    }
    assert_eq!(char_class('≤'), AtomClass::Rel);
    assert_eq!(char_class('×'), AtomClass::Bin);
    assert_eq!(
        math(r"$\,\:\;\!\quad\qquad~$"),
        [3, 4, 5, -3, 18, 36, 6].map(MathNode::Space).to_vec()
    );
}

#[test]
fn errors_have_positions() {
    use Delimiter as D;
    use MarkupError as E;
    let cases: Vec<(&str, MarkupError)> = vec![
        (
            "a $x",
            E::Unclosed {
                pos: 2,
                delimiter: D::Dollar,
            },
        ),
        (
            "$x}$",
            E::UnexpectedClose {
                pos: 2,
                delimiter: D::Brace,
            },
        ),
        (
            "$\\frac{a$",
            E::Unclosed {
                pos: 6,
                delimiter: D::Brace,
            },
        ),
        (
            r"$\foo$",
            E::UnknownCommand {
                pos: 1,
                name: "foo".into(),
            },
        ),
        ("$x^2^3$", E::DoubleScript { pos: 4 }),
        ("$x^$", E::MissingScriptArgument { pos: 2 }),
        (
            r"$\frac{a}$",
            E::MissingArgument {
                pos: 1,
                command: "frac".into(),
            },
        ),
        (
            r"$\left( x$",
            E::Unclosed {
                pos: 1,
                delimiter: D::Left,
            },
        ),
        (
            r"$x \right)$",
            E::UnexpectedClose {
                pos: 3,
                delimiter: D::Left,
            },
        ),
        (r"$\left x \right)$", E::InvalidDelimiter { pos: 7 }),
        (
            r"$\sqrt[3{x}$",
            E::Unclosed {
                pos: 6,
                delimiter: D::Bracket,
            },
        ),
        (
            r"$\text{ab$",
            E::Unclosed {
                pos: 6,
                delimiter: D::Brace,
            },
        ),
    ];
    for (src, expected) in cases {
        let err = parse(src).unwrap_err();
        assert_eq!(err, expected, "input {src:?}");
        assert!(!err.to_string().is_empty());
    }
}

#[test]
fn bundled_font_covers_math_symbols() {
    let fonts = MathFonts::new();
    let missing: String = all_symbols()
        .chain("−∗′ˆ˜˙¨()[]{}|‖⟨⟩".chars())
        .filter(|c| !fonts.has_glyph(*c))
        .collect();
    assert_eq!(missing, "", "glyphs missing from DejaVu Sans");
}
