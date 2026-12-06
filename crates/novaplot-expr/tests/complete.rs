//! Autocompletion of formulas being typed (QOL-33).

use novaplot_expr::{
    CompletionColumn, CompletionContext, CompletionKind, CompletionSheet, completions, parse,
    rendered_error_offset,
};

fn column(short: &str, long: &str) -> CompletionColumn {
    CompletionColumn {
        short_name: short.into(),
        long_name: long.into(),
    }
}

fn context() -> CompletionContext {
    CompletionContext {
        columns: vec![column("A", "Time (s)"), column("B", ""), column("Sig", "")],
        sheets: vec![CompletionSheet {
            book: "Book2".into(),
            sheet: "Sheet1".into(),
            columns: vec![column("X", "Voltage"), column("Y", "")],
        }],
    }
}

fn labels(prefix: &str) -> Vec<String> {
    completions(prefix, &context())
        .into_iter()
        .map(|c| c.label)
        .collect()
}

fn applied(prefix: &str, label: &str) -> String {
    completions(prefix, &context())
        .into_iter()
        .find(|c| c.label == label)
        .unwrap_or_else(|| panic!("{label} not proposed for {prefix:?}: {:?}", labels(prefix)))
        .apply(prefix)
}

#[test]
fn functions_are_completed_with_signature_and_help() {
    let all = completions("2 * si", &context());
    let sin = all.iter().find(|c| c.label == "sin(x)").expect("sin");
    assert_eq!(sin.kind, CompletionKind::Function);
    assert!(!sin.detail.is_empty());
    assert_eq!(sin.apply("2 * si"), "2 * sin(");
    // Case-insensitive, and the column Sig comes before the functions.
    assert_eq!(labels("2 * SI")[0], "Sig");
}

#[test]
fn columns_by_short_and_long_name() {
    // No fragment: nothing proposed.
    assert!(labels("B - ").is_empty());
    assert_eq!(
        applied("B - ti", "col(\"Time (s)\")"),
        "B - col(\"Time (s)\")"
    );
    // A complete short name proposes nothing, so Enter is free to commit.
    assert!(labels("2 * B").is_empty());
}

#[test]
fn constants_are_proposed() {
    assert!(labels("p").contains(&"pi".to_owned()));
}

#[test]
fn nothing_inside_numbers() {
    assert!(labels("1e").is_empty());
    assert!(labels("2.5e").is_empty());
}

#[test]
fn inside_col_the_columns_are_proposed() {
    assert_eq!(labels("col("), ["A", "B", "Sig", "col(\"Time (s)\")"]);
    assert_eq!(applied("col(S", "Sig"), "col(Sig)");
    assert_eq!(
        applied("col(\"ti", "col(\"Time (s)\")"),
        "col(\"Time (s)\")"
    );
    // A string that is not a column name gets nothing.
    assert!(labels("f(\"ti").is_empty());
}

#[test]
fn other_sheets_and_their_columns() {
    let after = applied("A + [bo", "[Book2]Sheet1!col(");
    assert_eq!(after, "A + [Book2]Sheet1!col(");
    assert_eq!(labels(&after), ["X", "Y", "col(\"Voltage\")"]);
    assert_eq!(applied(&after, "X"), "A + [Book2]Sheet1!col(X)");
    assert!(parse(&applied(&after, "col(\"Voltage\")")).is_ok());
}

#[test]
fn sheet_names_that_are_not_identifiers_are_quoted() {
    let sheet = CompletionSheet {
        book: "My book".into(),
        sheet: "My sheet".into(),
        columns: vec![],
    };
    let q = format!("{}col(A)", sheet.qualifier());
    assert_eq!(q, "[My book]\"My sheet\"!col(A)");
    assert!(parse(&q).is_ok(), "{q}");
}

#[test]
fn error_position_from_rendered_messages() {
    let src = "1 +\n  sin(2";
    let err = parse(src).unwrap_err();
    let offset = rendered_error_offset(&err.render(src), src).expect("position");
    assert_eq!(offset, err.span.start);
    let src = "äö + )";
    let err = parse(src).unwrap_err();
    assert_eq!(
        rendered_error_offset(&err.render(src), src),
        Some(err.span.start)
    );
    assert_eq!(rendered_error_offset("no position", src), None);
}
