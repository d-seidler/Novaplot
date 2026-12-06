//! Registry of built-in functions (names, signatures, documentation, arity).

use std::sync::OnceLock;

/// Documentation and arity of a built-in function.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Builtin {
    /// Canonical (lower-case) name. Calls are matched case-insensitively.
    pub name: &'static str,
    /// Signature for help and autocompletion, e.g. `"round(x[, digits])"`.
    pub signature: &'static str,
    /// One-line description.
    pub doc: &'static str,
    /// Minimum number of arguments.
    pub min_args: usize,
    /// Maximum number of arguments.
    pub max_args: usize,
}

impl Builtin {
    /// Accepted argument count for error messages, e.g. `"1"` or `"1 or 2"`.
    pub(crate) fn arity_text(&self) -> &'static str {
        match (self.min_args, self.max_args) {
            (1, 1) => "1",
            (2, 2) => "2",
            (3, 3) => "3",
            (1, 2) => "1 or 2",
            _ => "a different number of",
        }
    }
}

const fn f(
    name: &'static str,
    signature: &'static str,
    doc: &'static str,
    min_args: usize,
    max_args: usize,
) -> Builtin {
    Builtin {
        name,
        signature,
        doc,
        min_args,
        max_args,
    }
}

/// All built-in functions in help order.
static BUILTINS: &[Builtin] = &[
    // elementwise math
    f("abs", "abs(x)", "Absolute value.", 1, 1),
    f("sqrt", "sqrt(x)", "Square root; NaN for negative x.", 1, 1),
    f("exp", "exp(x)", "Exponential function e^x.", 1, 1),
    f("ln", "ln(x)", "Natural logarithm.", 1, 1),
    f("log10", "log10(x)", "Base-10 logarithm.", 1, 1),
    f("log2", "log2(x)", "Base-2 logarithm.", 1, 1),
    f("sin", "sin(x)", "Sine of x in radians.", 1, 1),
    f("cos", "cos(x)", "Cosine of x in radians.", 1, 1),
    f("tan", "tan(x)", "Tangent of x in radians.", 1, 1),
    f("asin", "asin(x)", "Arc sine in radians.", 1, 1),
    f("acos", "acos(x)", "Arc cosine in radians.", 1, 1),
    f("atan", "atan(x)", "Arc tangent in radians.", 1, 1),
    f(
        "atan2",
        "atan2(y, x)",
        "Angle of the point (x, y) in radians, in (-pi, pi].",
        2,
        2,
    ),
    f("sinh", "sinh(x)", "Hyperbolic sine.", 1, 1),
    f("cosh", "cosh(x)", "Hyperbolic cosine.", 1, 1),
    f("tanh", "tanh(x)", "Hyperbolic tangent.", 1, 1),
    f(
        "floor",
        "floor(x)",
        "Largest integer not greater than x.",
        1,
        1,
    ),
    f("ceil", "ceil(x)", "Smallest integer not less than x.", 1, 1),
    f(
        "round",
        "round(x[, digits])",
        "Rounds half away from zero to `digits` decimal places (default 0; negative rounds to tens, hundreds, …).",
        1,
        2,
    ),
    f(
        "sign",
        "sign(x)",
        "-1, 0 or 1 by the sign of x; NaN stays NaN.",
        1,
        1,
    ),
    f(
        "min",
        "min(a, b)",
        "Elementwise minimum of two values; NaN if either is NaN. Of two dates, a date.",
        2,
        2,
    ),
    f(
        "max",
        "max(a, b)",
        "Elementwise maximum of two values; NaN if either is NaN. Of two dates, a date.",
        2,
        2,
    ),
    f(
        "if",
        "if(cond, a, b)",
        "Elementwise choice: a where cond is true, otherwise b. Dates in both (or NaN in one) give dates.",
        3,
        3,
    ),
    f("isnan", "isnan(x)", "True where x is missing (NaN).", 1, 1),
    // statistics (reduce to a scalar, ignoring NaN)
    f("sum", "sum(x)", "Sum of all values, ignoring NaN.", 1, 1),
    f(
        "mean",
        "mean(x)",
        "Arithmetic mean, ignoring NaN. The mean of dates is a date.",
        1,
        1,
    ),
    f(
        "std",
        "std(x)",
        "Sample standard deviation (n - 1), ignoring NaN. Of dates: in seconds.",
        1,
        1,
    ),
    f(
        "var",
        "var(x)",
        "Sample variance (n - 1), ignoring NaN.",
        1,
        1,
    ),
    f(
        "min_of",
        "min_of(x)",
        "Smallest value, ignoring NaN (the earliest of dates).",
        1,
        1,
    ),
    f(
        "max_of",
        "max_of(x)",
        "Largest value, ignoring NaN (the latest of dates).",
        1,
        1,
    ),
    f(
        "count",
        "count(x)",
        "Number of values that are not NaN.",
        1,
        1,
    ),
    // row operations
    f(
        "diff",
        "diff(x)",
        "Difference to the previous row; the first row is NaN. Of dates: in seconds.",
        1,
        1,
    ),
    f(
        "cumsum",
        "cumsum(x)",
        "Running sum; NaN rows stay NaN and are skipped in the sum.",
        1,
        1,
    ),
    f(
        "shift",
        "shift(x, n)",
        "Shifts values down by n rows (up for negative n), filling with NaN. Dates stay dates.",
        2,
        2,
    ),
];

/// All built-in functions with signature and documentation, in help order.
pub fn builtins() -> &'static [Builtin] {
    BUILTINS
}

/// Names of all built-in functions, in help order (for autocompletion).
pub fn builtin_names() -> &'static [&'static str] {
    static NAMES: OnceLock<Vec<&'static str>> = OnceLock::new();
    NAMES.get_or_init(|| BUILTINS.iter().map(|b| b.name).collect())
}

/// Looks up a built-in function by name, case-insensitively.
pub fn builtin(name: &str) -> Option<&'static Builtin> {
    BUILTINS.iter().find(|b| b.name.eq_ignore_ascii_case(name))
}

/// Levenshtein distance between two strings, case-insensitive, counted in characters.
fn edit_distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().flat_map(char::to_lowercase).collect();
    let b: Vec<char> = b.chars().flat_map(char::to_lowercase).collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    let mut cur = vec![0; b.len() + 1];
    for (i, ca) in a.iter().enumerate() {
        cur[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let cost = usize::from(ca != cb);
            cur[j + 1] = (prev[j] + cost).min(prev[j + 1] + 1).min(cur[j] + 1);
        }
        std::mem::swap(&mut prev, &mut cur);
    }
    prev[b.len()]
}

/// The candidate closest to `name` by edit distance, if it is close enough to be a plausible
/// typo (at most one edit per three characters, at least one).
pub(crate) fn suggest<'a>(
    name: &str,
    candidates: impl IntoIterator<Item = &'a str>,
) -> Option<String> {
    let limit = (name.chars().count() / 3).max(1);
    candidates
        .into_iter()
        .filter(|c| *c != name)
        .map(|c| (edit_distance(name, c), c))
        .filter(|&(d, _)| d <= limit)
        .min_by_key(|&(d, _)| d)
        .map(|(_, c)| c.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edit_distance_reference_values() {
        assert_eq!(edit_distance("kitten", "sitting"), 3);
        assert_eq!(edit_distance("", "abc"), 3);
        assert_eq!(edit_distance("SIN", "sin"), 0);
        assert_eq!(edit_distance("sqr", "sqrt"), 1);
    }

    #[test]
    fn suggestions() {
        assert_eq!(
            suggest("sinn", builtin_names().iter().copied()).as_deref(),
            Some("sin")
        );
        assert_eq!(
            suggest("meen", builtin_names().iter().copied()).as_deref(),
            Some("mean")
        );
        assert_eq!(suggest("frobnicate", builtin_names().iter().copied()), None);
    }

    #[test]
    fn registry_is_consistent() {
        let names = builtin_names();
        assert_eq!(names.len(), BUILTINS.len());
        for (i, b) in BUILTINS.iter().enumerate() {
            assert_eq!(b.name, b.name.to_lowercase());
            assert!(b.signature.starts_with(&format!("{}(", b.name)));
            assert!(!b.doc.is_empty());
            assert!(b.min_args <= b.max_args);
            assert_ne!(b.arity_text(), "a different number of", "{}", b.name);
            assert!(!names[..i].contains(&b.name), "duplicate {}", b.name);
        }
        assert_eq!(builtin("SIN").map(|b| b.name), Some("sin"));
    }
}
