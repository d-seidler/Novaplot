//! Parser tests: precedence, column references, spans, errors and printing.

use novaplot_expr::{
    ColumnName, ColumnRef, Expr, ExprKind, ParseErrorKind, Span, TokenKind, parse, tokenize,
};

/// Fully parenthesized prefix notation, to make the tree shape explicit.
fn sexpr(e: &Expr) -> String {
    match &e.kind {
        ExprKind::Number(v) => format!("{v}"),
        ExprKind::String(s) => format!("{s:?}"),
        ExprKind::Ident(n) => n.clone(),
        ExprKind::RowIndex => "#i".into(),
        ExprKind::Constant(c) => format!("#{}", c.name()),
        ExprKind::ColumnRef(c) => format!("{c}"),
        ExprKind::Call { name, args, .. } => {
            let args: Vec<_> = args.iter().map(sexpr).collect();
            format!("(call {name} {})", args.join(" "))
        }
        ExprKind::Unary { op, operand } => format!("({} {})", op.symbol(), sexpr(operand)),
        ExprKind::Binary { op, lhs, rhs } => {
            format!("({} {} {})", op.symbol(), sexpr(lhs), sexpr(rhs))
        }
    }
}

fn tree(src: &str) -> String {
    sexpr(&parse(src).unwrap_or_else(|e| panic!("{}", e.render(src))))
}

#[test]
fn precedence_and_associativity() {
    let table = [
        ("1 + 2 * 3", "(+ 1 (* 2 3))"),
        ("1 * 2 + 3", "(+ (* 1 2) 3)"),
        ("1 - 2 - 3", "(- (- 1 2) 3)"),
        ("8 / 4 / 2", "(/ (/ 8 4) 2)"),
        ("8 / 4 * 2", "(* (/ 8 4) 2)"),
        ("2 ^ 3 ^ 2", "(^ 2 (^ 3 2))"),
        ("-2^2", "(- (^ 2 2))"),
        ("2^-1", "(^ 2 (- 1))"),
        ("2^-1^2", "(^ 2 (- (^ 1 2)))"),
        ("2^-1 * 3", "(* (^ 2 (- 1)) 3)"),
        ("-a * b", "(* (- a) b)"),
        ("--a", "(- (- a))"),
        ("a - -b", "(- a (- b))"),
        ("(-2)^2", "(^ (- 2) 2)"),
        ("a * b ^ c", "(* a (^ b c))"),
        ("!a && b", "(&& (! a) b)"),
        ("!a == b", "(== (! a) b)"),
        ("!(a == b)", "(! (== a b))"),
        ("a || b && c", "(|| a (&& b c))"),
        ("a && b || c", "(|| (&& a b) c)"),
        ("a || b || c", "(|| (|| a b) c)"),
        ("a && b && c", "(&& (&& a b) c)"),
        ("a < b == c > d", "(== (< a b) (> c d))"),
        ("a <= b != c >= d", "(!= (<= a b) (>= c d))"),
        ("a + b < c * d", "(< (+ a b) (* c d))"),
        ("a < b && b < c", "(&& (< a b) (< b c))"),
        ("a == b || c != d", "(|| (== a b) (!= c d))"),
        ("(a < b) < c", "(< (< a b) c)"),
        ("(1 + 2) * 3", "(* (+ 1 2) 3)"),
        ("((x))", "x"),
        ("f(a, b + 1) ^ 2", "(^ (call f a (+ b 1)) 2)"),
        ("f()", "(call f )"),
        ("2 * pi * i", "(* (* 2 #pi) #i)"),
        ("e^x", "(^ #e x)"),
        ("1e-3 + .5 + 2. + 1.5E+2", "(+ (+ (+ 0.001 0.5) 2) 150)"),
        ("\"a\\\"b\\n\" == s", "(== \"a\\\"b\\n\" s)"),
    ];
    for (src, expected) in table {
        assert_eq!(tree(src), expected, "parsing {src:?}");
    }
}

#[test]
fn identifiers() {
    assert_eq!(tree("Länge_2 + _x"), "(+ Länge_2 _x)");
    // Names with special meaning only when used bare.
    assert_eq!(
        tree("pi(1) + e(2) + i(3)"),
        "(+ (+ (call pi 1) (call e 2)) (call i 3))"
    );
    assert_eq!(tree("pie + ex + ix"), "(+ (+ pie ex) ix)");
}

fn column(src: &str) -> ColumnRef {
    match parse(src).unwrap().into_kind() {
        ExprKind::ColumnRef(c) => c,
        other => panic!("{src}: expected column ref, got {other:?}"),
    }
}

fn colref(book: Option<&str>, sheet: Option<&str>, column: ColumnName) -> ColumnRef {
    ColumnRef {
        book: book.map(Into::into),
        sheet: sheet.map(Into::into),
        column,
    }
}

#[test]
fn column_ref_variants() {
    let short = |s: &str| ColumnName::Short(s.into());
    let long = |s: &str| ColumnName::Long(s.into());
    let cases = [
        ("col(A)", colref(None, None, short("A"))),
        ("col( B )", colref(None, None, short("B"))),
        ("col(pi)", colref(None, None, short("pi"))),
        ("col(\"Long name\")", colref(None, None, long("Long name"))),
        ("Sheet1!col(B)", colref(None, Some("Sheet1"), short("B"))),
        (
            "\"My sheet\"!col(B)",
            colref(None, Some("My sheet"), short("B")),
        ),
        (
            "[Book1]Sheet1!col(B)",
            colref(Some("Book1"), Some("Sheet1"), short("B")),
        ),
        (
            "[My Book]\"Sheet 2\"!col(\"T (s)\")",
            colref(Some("My Book"), Some("Sheet 2"), long("T (s)")),
        ),
        ("[Book1]col(B)", colref(Some("Book1"), None, short("B"))),
        (
            "[Book1]col!col(B)",
            colref(Some("Book1"), Some("col"), short("B")),
        ),
    ];
    for (src, expected) in cases {
        assert_eq!(column(src), expected, "parsing {src:?}");
    }
    // `!=` after a name is still the operator.
    assert_eq!(tree("Sheet1 != col(B)"), "(!= Sheet1 col(B))");
}

#[test]
fn spans() {
    let src = "(a + b) * f(x, 2) - [B]S!col(C)";
    let e = parse(src).unwrap();
    assert_eq!(e.span, Span::new(0, src.len()));
    let ExprKind::Binary {
        lhs: mul, rhs: col, ..
    } = &e.kind
    else {
        panic!()
    };
    assert_eq!(col.span.slice(src), Some("[B]S!col(C)"));
    assert_eq!(mul.span.slice(src), Some("(a + b) * f(x, 2)"));
    let ExprKind::Binary {
        lhs: group,
        rhs: call,
        ..
    } = &mul.kind
    else {
        panic!()
    };
    assert_eq!(group.span.slice(src), Some("(a + b)"));
    assert_eq!(call.span.slice(src), Some("f(x, 2)"));
    let ExprKind::Call {
        name_span, args, ..
    } = &call.kind
    else {
        panic!()
    };
    assert_eq!(name_span.slice(src), Some("f"));
    assert_eq!(args[1].span.slice(src), Some("2"));
    let ExprKind::Binary { lhs: a, rhs: b, .. } = &group.kind else {
        panic!()
    };
    assert_eq!((a.span, b.span), (Span::new(1, 2), Span::new(5, 6)));

    let src = "-x^2";
    let e = parse(src).unwrap();
    let ExprKind::Unary { operand, .. } = &e.kind else {
        panic!()
    };
    assert_eq!(e.span, Span::new(0, 4));
    assert_eq!(operand.span, Span::new(1, 4));

    // Byte offsets, not characters.
    let src = "\"äö\" + Länge";
    let e = parse(src).unwrap();
    let ExprKind::Binary { rhs, .. } = &e.kind else {
        panic!()
    };
    assert_eq!(rhs.span.slice(src), Some("Länge"));
}

#[test]
fn tokens() {
    let kinds: Vec<_> = tokenize("a<=1")
        .unwrap()
        .into_iter()
        .map(|t| t.kind)
        .collect();
    assert_eq!(
        kinds,
        [
            TokenKind::Ident("a".into()),
            TokenKind::Le,
            TokenKind::Number(1.0),
            TokenKind::Eof
        ]
    );
}

/// Parses `src`, expecting an error with this message and span.
fn error(src: &str, message: &str, span: std::ops::Range<usize>) -> ParseErrorKind {
    let err = parse(src).expect_err(src);
    assert_eq!(err.to_string(), message, "message for {src:?}");
    assert_eq!(err.span, Span::from(span), "span for {src:?}");
    err.kind
}

#[test]
fn error_kinds() {
    use ParseErrorKind as K;
    let k = error(
        "a = b",
        "unexpected character '='; did you mean '=='?",
        2..3,
    );
    assert_eq!(
        k,
        K::UnexpectedChar {
            ch: '=',
            hint: Some("==")
        }
    );
    error(
        "a & b",
        "unexpected character '&'; did you mean '&&'?",
        2..3,
    );
    error(
        "a | b",
        "unexpected character '|'; did you mean '||'?",
        2..3,
    );
    let k = error("a $ b", "unexpected character '$'", 2..3);
    assert_eq!(
        k,
        K::UnexpectedChar {
            ch: '$',
            hint: None
        }
    );

    let k = error(
        "x + \"abc",
        "unterminated string literal: missing closing '\"'",
        4..5,
    );
    assert_eq!(k, K::UnterminatedString);
    error(
        "\"ab\\",
        "unterminated string literal: missing closing '\"'",
        0..1,
    );

    let k = error(
        "\"a\\qb\"",
        "invalid escape sequence '\\q' in string literal; valid escapes are \\\" \\\\ \\n \\t \\r",
        2..4,
    );
    assert_eq!(k, K::InvalidEscape('q'));

    let k = error(
        "1e+ 2",
        "invalid number literal: the exponent needs digits, e.g. '1e-3'",
        0..3,
    );
    assert_eq!(k, K::InvalidNumber);
    error(
        "2e",
        "invalid number literal: the exponent needs digits, e.g. '1e-3'",
        0..2,
    );

    let k = error("1e999", "number literal is too large", 0..5);
    assert_eq!(k, K::NumberOutOfRange);

    let k = error(
        "[Book1 Sheet1!col(A)",
        "unterminated workbook name: missing closing ']'",
        0..1,
    );
    assert_eq!(k, K::UnterminatedBookName);

    let k = error("[]col(A)", "workbook name in '[]' is empty", 0..2);
    assert_eq!(k, K::EmptyBookName);

    let k = error("", "expected an expression, found end of input", 0..0);
    assert_eq!(
        k,
        K::ExpectedExpression {
            found: "end of input".into()
        }
    );
    error("1 +", "expected an expression, found end of input", 3..3);
    error("1 + * 2", "expected an expression, found '*'", 4..5);
    error("f(a,)", "expected an expression, found ')'", 4..5);
    error("()", "expected an expression, found ')'", 1..2);

    let k = error(
        "a b",
        "expected an operator or end of input, found identifier 'b'",
        2..3,
    );
    assert_eq!(
        k,
        K::UnexpectedToken {
            expected: "an operator or end of input",
            found: "identifier 'b'".into()
        }
    );
    error(
        "1 2.5",
        "expected an operator or end of input, found number '2.5'",
        2..5,
    );
    error("col + 1", "expected '(' after 'col', found '+'", 4..5);
    error(
        "col(1)",
        "expected a column short name or \"long name\" in col(...), found number '1'",
        4..5,
    );
    error(
        "col()",
        "expected a column short name or \"long name\" in col(...), found ')'",
        4..5,
    );
    error(
        "Sheet1!A",
        "expected 'col(...)' after sheet qualifier, found identifier 'A'",
        7..8,
    );
    error(
        "[Book1]+1",
        "expected 'col(...)' or a sheet name after workbook qualifier, found '+'",
        7..8,
    );

    let k = error("(a + b", "expected ')' to close '(' opened here", 6..6);
    assert_eq!(
        k,
        K::UnclosedDelimiter {
            open: Span::new(0, 1)
        }
    );
    error("f(a, b c)", "expected ')' to close '(' opened here", 7..8);
    error("col(A", "expected ')' to close '(' opened here", 5..5);

    let k = error("a + b)", "unmatched ')' without an opening '('", 5..6);
    assert_eq!(k, K::UnmatchedClose);

    let chained =
        "comparison operators cannot be chained; combine them with '&&', e.g. 'a < b && b < c'";
    let k = error("a < b < c", chained, 6..7);
    assert_eq!(k, K::ChainedComparison);
    error("a == b != c", chained, 7..9);
    error("a < b + 1 >= c", chained, 10..12);
}

#[test]
fn render() {
    let src = "f(a, b";
    assert_eq!(
        parse(src).unwrap_err().render(src),
        "error: expected ')' to close '(' opened here\n --> line 1, column 7\n  |\n1 | f(a, b\n  |  -    ^\n"
    );

    let src = "sqrt(x) + \n  (a * \"b\" b\n";
    let rendered = parse(src).unwrap_err().render(src);
    assert_eq!(
        rendered,
        "error: expected ')' to close '(' opened here\n --> line 2, column 12\n  |\n\
         2 |   (a * \"b\" b\n  |   -        ^\n"
    );

    let src = "1 <= 2 <= 3";
    assert_eq!(
        parse(src).unwrap_err().render(src),
        "error: comparison operators cannot be chained; combine them with '&&', e.g. 'a < b && b < c'\n\
         \x20--> line 1, column 8\n  |\n1 | 1 <= 2 <= 3\n  |        ^^\n"
    );

    // Opening paren on an earlier line than the error.
    let src = "(a +\n b\n * c";
    let rendered = parse(src).unwrap_err().render(src);
    assert_eq!(
        rendered,
        "error: expected ')' to close '(' opened here\n --> line 3, column 5\n  |\n\
         1 | (a +\n  | -\n3 |  * c\n  |     ^\n"
    );
}

#[test]
fn display_is_canonical() {
    let cases = [
        ("(a+b)*c", "(a + b) * c"),
        ("a^(b^c)", "a^b^c"),
        ("(a^b)^c", "(a^b)^c"),
        ("(-2)^2", "(-2)^2"),
        ("-(2^2)", "-2^2"),
        ("2^(-x)", "2^-x"),
        ("a-(b-c)", "a - (b - c)"),
        ("(a-b)-c", "a - b - c"),
        ("(a<b)<c", "(a < b) < c"),
        ("a<(b<c)", "a < (b < c)"),
        ("!(a&&b)", "!(a && b)"),
        ("-(-x)", "--x"),
        ("f( a ,b )", "f(a, b)"),
        ("1.50e2", "150"),
        ("1e-7", "0.0000001"),
        ("\"tab\\t\\\"q\\\"\"", "\"tab\\t\\\"q\\\"\""),
        (
            "[ B ] \"S 1\" ! col( \"x y\" )",
            "[ B ]\"S 1\"!col(\"x y\")",
        ),
        ("\"S1\"!col(A)", "S1!col(A)"),
    ];
    for (src, expected) in cases {
        // Through `FromStr`, which is the same parser.
        let e: Expr = src.parse().unwrap();
        assert_eq!(e.to_string(), expected, "printing {src:?}");
        assert_eq!(parse(expected).unwrap().strip_spans(), e.strip_spans());
    }
}

#[test]
fn dependencies() {
    let e = parse("col(A) + B * sin(x) + col(A) + B + [W]S!col(\"t\") - pi * i + f(e)").unwrap();
    assert_eq!(e.free_identifiers(), ["B", "x"]);
    let refs: Vec<String> = e.column_refs().iter().map(|c| c.to_string()).collect();
    assert_eq!(refs, ["col(A)", "[W]S!col(\"t\")"]);
}
