//! Property test: printing any AST and re-parsing it gives the same AST.

use novaplot_expr::{
    BinaryOp, ColumnName, ColumnRef, Constant, Expr, ExprKind, Span, UnaryOp, parse,
};
use proptest::prelude::*;

const RESERVED: [&str; 4] = ["i", "pi", "e", "col"];

fn node(kind: ExprKind) -> Expr {
    Expr::new(kind, Span::default())
}

fn identifier() -> impl Strategy<Value = String> {
    "[a-zA-Z_][a-zA-Z0-9_]{0,5}|[äöüÄÖÜß][a-zäöü0-9]{0,3}"
        .prop_filter("reserved name", |s| !RESERVED.contains(&s.as_str()))
}

fn number() -> impl Strategy<Value = f64> {
    use proptest::num::f64::{NORMAL, POSITIVE, SUBNORMAL, ZERO};
    prop_oneof![
        3 => (0u32..1000).prop_map(f64::from),
        1 => (0u32..1000).prop_map(|n| f64::from(n) / 8.0),
        1 => POSITIVE | NORMAL | SUBNORMAL | ZERO,
    ]
}

fn column_ref() -> impl Strategy<Value = ColumnRef> {
    let column = prop_oneof![
        // Short names may be reserved words: `col(pi)` is column "pi".
        "[a-zA-Z_][a-zA-Z0-9_]{0,3}".prop_map(ColumnName::Short),
        any::<String>().prop_map(ColumnName::Long),
    ];
    let book = proptest::option::of("[A-Za-z0-9 _.()-]{1,8}");
    let sheet = proptest::option::of(prop_oneof![
        "[A-Za-z_][A-Za-z0-9_]{0,5}",
        "[A-Za-z0-9 !\\\\\"]{0,8}",
    ]);
    (book, sheet, column).prop_map(|(book, sheet, column)| ColumnRef {
        book,
        sheet,
        column,
    })
}

fn leaf() -> impl Strategy<Value = Expr> {
    prop_oneof![
        number().prop_map(|v| node(ExprKind::Number(v))),
        any::<String>().prop_map(|s| node(ExprKind::String(s))),
        identifier().prop_map(|s| node(ExprKind::Ident(s))),
        Just(node(ExprKind::RowIndex)),
        Just(node(ExprKind::Constant(Constant::Pi))),
        Just(node(ExprKind::Constant(Constant::E))),
        column_ref().prop_map(|c| node(ExprKind::ColumnRef(c))),
    ]
}

fn binary_op() -> impl Strategy<Value = BinaryOp> {
    use BinaryOp::*;
    proptest::sample::select(vec![
        Add, Sub, Mul, Div, Pow, Lt, Le, Gt, Ge, Eq, Ne, And, Or,
    ])
}

fn expr() -> impl Strategy<Value = Expr> {
    leaf().prop_recursive(6, 64, 4, |inner| {
        prop_oneof![
            (
                prop_oneof![Just(UnaryOp::Neg), Just(UnaryOp::Not)],
                inner.clone()
            )
                .prop_map(|(op, operand)| node(ExprKind::Unary {
                    op,
                    operand: Box::new(operand),
                })),
            (binary_op(), inner.clone(), inner.clone()).prop_map(|(op, lhs, rhs)| node(
                ExprKind::Binary {
                    op,
                    lhs: Box::new(lhs),
                    rhs: Box::new(rhs),
                }
            )),
            (identifier(), proptest::collection::vec(inner, 0..4)).prop_map(|(name, args)| {
                node(ExprKind::Call {
                    name,
                    name_span: Span::default(),
                    args,
                })
            }),
        ]
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2000))]

    #[test]
    fn display_round_trips(e in expr()) {
        let printed = e.to_string();
        let reparsed = parse(&printed).map_err(|err| {
            TestCaseError::fail(format!("{printed:?} failed to parse:\n{}", err.render(&printed)))
        })?;
        prop_assert_eq!(reparsed.span, Span::new(0, printed.len()));
        prop_assert_eq!(reparsed.strip_spans(), e, "printed: {}", printed);
    }
}
