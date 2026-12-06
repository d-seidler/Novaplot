//! LaTeX-style math between `$…$`: syntax tree, parser and a simplified TeX box layout.
//!
//! | Math markup                                  | Meaning                                       |
//! |----------------------------------------------|-----------------------------------------------|
//! | `x^2`, `x_{i}`, `x_i^2`, `x'`                | scripts (stacked when both are present)       |
//! | `\frac{a}{b}`, `\dfrac`, `\tfrac`            | fraction (`\dfrac` in display size)            |
//! | `\sqrt{x}`, `\sqrt[n]{x}`                    | square and n-th root                          |
//! | `\sum \prod \int \oint …` + `_{…}^{…}`       | big operators; sums take limits above/below   |
//! | `\limits`, `\nolimits`                       | force limits above/below or beside            |
//! | `\left( … \right)`                           | stretchy `( ) [ ] \{ \} \langle \rangle`, bars, `.` for none |
//! | `\hat \bar \vec \dot \ddot \tilde \overline` | accents                                       |
//! | `\mathrm \mathbf \mathit \text{…}`           | upright, bold, italic, upright text with spaces |
//! | `\sin \cos \log \lim \max …`, `\operatorname{…}` | upright operator names                    |
//! | `\alpha … \omega`, `\varepsilon \vartheta \varphi …` | Greek (lower case italic, upper case upright) |
//! | `\infty \pm \times \leq \to \partial …`      | symbols, see [`symbol_char`]                   |
//! | `\, \: \; \! \quad \qquad`, `~`              | spacing                                       |
//!
//! Latin letters are italic, digits and operators upright; binary operators (`+ − × …`) and
//! relations (`= < ≤ → …`) get TeX's spacing. Spaces in the input are ignored except inside
//! `\text{…}`. As in LaTeX, `\epsilon` and `\phi` are the lunate/loopless forms ϵ and ϕ; the
//! text markup (outside `$`) keeps ε and φ. `\deg` is the degree sign ° as in text markup.

mod layout;
mod parse;

pub(crate) use layout::{MathBox, MathFonts, layout_math};
pub(crate) use parse::parse_math;

/// TeX atom class of a math item; decides the spacing between neighbours.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AtomClass {
    /// Ordinary symbol (letters, digits, `∞`).
    Ord,
    /// Large operator (`∑`, `sin`).
    Op,
    /// Binary operator (`+`, `×`).
    Bin,
    /// Relation (`=`, `≤`, `→`).
    Rel,
    /// Opening delimiter.
    Open,
    /// Closing delimiter.
    Close,
    /// Punctuation (`,`, `;`).
    Punct,
    /// Inner formula (fractions, `\left…\right`, `\ldots`).
    Inner,
}

/// Font switch inside math (`\mathrm`, `\mathbf`, `\mathit`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MathFont {
    /// Upright (`\mathrm`, `\mathsf`).
    Roman,
    /// Upright bold (`\mathbf`).
    Bold,
    /// Italic, also digits (`\mathit`).
    Italic,
}

/// Accent placed over a formula.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Accent {
    /// `\hat`: circumflex.
    Hat,
    /// `\bar`: short bar.
    Bar,
    /// `\vec`: arrow.
    Vec,
    /// `\dot`: one dot.
    Dot,
    /// `\ddot`: two dots.
    Ddot,
    /// `\tilde`: tilde.
    Tilde,
    /// `\overline`: bar over the whole formula.
    Overline,
}

/// Size of a fraction's numerator and denominator.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FracStyle {
    /// `\frac`: one step smaller than the surrounding style.
    Auto,
    /// `\dfrac`: as in a displayed formula.
    Display,
    /// `\tfrac`: as in inline text.
    Text,
}

/// A node of a parsed `$…$` formula.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MathNode {
    /// A single symbol with its spacing class.
    Char {
        /// The character drawn.
        ch: char,
        /// Spacing class.
        class: AtomClass,
    },
    /// Upright text with spaces kept (`\text{…}`).
    Text(String),
    /// A braced subformula `{…}`, spaced as one ordinary symbol.
    Group(Vec<MathNode>),
    /// A font switch for its contents.
    Font {
        /// The font.
        font: MathFont,
        /// Contents.
        body: Vec<MathNode>,
    },
    /// A base with sub- and/or superscript.
    Scripts {
        /// The base (an empty group for a leading script).
        base: Box<MathNode>,
        /// Subscript.
        sub: Option<Vec<MathNode>>,
        /// Superscript.
        sup: Option<Vec<MathNode>>,
    },
    /// A fraction.
    Frac {
        /// Numerator.
        num: Vec<MathNode>,
        /// Denominator.
        den: Vec<MathNode>,
        /// Size of numerator and denominator.
        style: FracStyle,
    },
    /// A root.
    Sqrt {
        /// Degree of the root (`\sqrt[3]{…}`).
        index: Option<Vec<MathNode>>,
        /// Radicand.
        body: Vec<MathNode>,
    },
    /// A big operator symbol such as `∑` or `∫`.
    BigOp {
        /// The operator character.
        symbol: char,
        /// Limits above/below (in text style) instead of beside.
        limits: bool,
    },
    /// An upright operator name such as `sin` or `lim`.
    Operator {
        /// The name as drawn.
        name: String,
        /// Limits below (in text style) instead of beside, as for `\lim`.
        limits: bool,
    },
    /// `\left … \right` with delimiters as tall as the contents (`None` is `.`, no delimiter).
    Delimited {
        /// Left delimiter.
        left: Option<char>,
        /// Right delimiter.
        right: Option<char>,
        /// Contents.
        body: Vec<MathNode>,
    },
    /// An accent over its contents.
    Accent {
        /// The accent.
        accent: Accent,
        /// Contents.
        body: Vec<MathNode>,
    },
    /// Horizontal space in mu (1/18 em of the current size); negative values move back.
    Space(i32),
}

/// Big operators: name, symbol, limits above/below by default.
const BIG_OPS: [(&str, char, bool); 10] = [
    ("sum", '∑', true),
    ("prod", '∏', true),
    ("coprod", '∐', true),
    ("int", '∫', false),
    ("iint", '∬', false),
    ("iiint", '∭', false),
    ("oint", '∮', false),
    ("bigcup", '⋃', true),
    ("bigcap", '⋂', true),
    ("bigoplus", '⨁', true),
];

/// Operator names; the flag marks those with limits below (`\lim`).
const OPERATORS: [(&str, bool); 32] = [
    ("sin", false),
    ("cos", false),
    ("tan", false),
    ("cot", false),
    ("sec", false),
    ("csc", false),
    ("arcsin", false),
    ("arccos", false),
    ("arctan", false),
    ("sinh", false),
    ("cosh", false),
    ("tanh", false),
    ("coth", false),
    ("exp", false),
    ("ln", false),
    ("log", false),
    ("lg", false),
    ("arg", false),
    ("dim", false),
    ("ker", false),
    ("hom", false),
    ("erf", false),
    ("sgn", false),
    ("lim", true),
    ("liminf", true),
    ("limsup", true),
    ("max", true),
    ("min", true),
    ("sup", true),
    ("inf", true),
    ("det", true),
    ("gcd", true),
];

/// Named symbols (besides Greek letters).
const SYMBOLS: &[(&str, char)] = &[
    ("infty", '∞'),
    ("pm", '±'),
    ("mp", '∓'),
    ("times", '×'),
    ("cdot", '⋅'),
    ("div", '÷'),
    ("ast", '∗'),
    ("star", '⋆'),
    ("bullet", '∙'),
    ("circ", '∘'),
    ("oplus", '⊕'),
    ("otimes", '⊗'),
    ("cup", '∪'),
    ("cap", '∩'),
    ("wedge", '∧'),
    ("land", '∧'),
    ("vee", '∨'),
    ("lor", '∨'),
    ("setminus", '∖'),
    ("leq", '≤'),
    ("le", '≤'),
    ("geq", '≥'),
    ("ge", '≥'),
    ("neq", '≠'),
    ("ne", '≠'),
    ("approx", '≈'),
    ("equiv", '≡'),
    ("propto", '∝'),
    ("sim", '∼'),
    ("simeq", '≃'),
    ("cong", '≅'),
    ("ll", '≪'),
    ("gg", '≫'),
    ("to", '→'),
    ("rightarrow", '→'),
    ("leftarrow", '←'),
    ("gets", '←'),
    ("leftrightarrow", '↔'),
    ("Rightarrow", '⇒'),
    ("Leftarrow", '⇐'),
    ("Leftrightarrow", '⇔'),
    ("mapsto", '↦'),
    ("in", '∈'),
    ("notin", '∉'),
    ("ni", '∋'),
    ("subset", '⊂'),
    ("supset", '⊃'),
    ("subseteq", '⊆'),
    ("supseteq", '⊇'),
    ("perp", '⊥'),
    ("parallel", '∥'),
    ("mid", '∣'),
    ("partial", '∂'),
    ("nabla", '∇'),
    ("degree", '°'),
    ("deg", '°'),
    ("prime", '′'),
    ("ldots", '…'),
    ("dots", '…'),
    ("cdots", '⋯'),
    ("hbar", 'ℏ'),
    ("ell", 'ℓ'),
    ("Re", 'ℜ'),
    ("Im", 'ℑ'),
    ("forall", '∀'),
    ("exists", '∃'),
    ("emptyset", '∅'),
    ("varnothing", '∅'),
    ("angle", '∠'),
    ("neg", '¬'),
    ("lnot", '¬'),
    ("langle", '⟨'),
    ("rangle", '⟩'),
    ("lfloor", '⌊'),
    ("rfloor", '⌋'),
    ("lceil", '⌈'),
    ("rceil", '⌉'),
    ("lbrace", '{'),
    ("rbrace", '}'),
    ("vert", '|'),
    ("Vert", '‖'),
    ("backslash", '\\'),
    ("colon", ':'),
    ("aleph", 'ℵ'),
    ("dagger", '†'),
    ("AA", 'Å'),
];

/// Greek variants and the LaTeX forms that differ from the text markup.
const GREEK_MATH: [(&str, char); 8] = [
    ("epsilon", 'ϵ'),
    ("varepsilon", 'ε'),
    ("phi", 'ϕ'),
    ("varphi", 'φ'),
    ("vartheta", 'ϑ'),
    ("varpi", 'ϖ'),
    ("varrho", 'ϱ'),
    ("varsigma", 'ς'),
];

/// Resolves a named math symbol or Greek letter (without backslash) to its character.
pub fn symbol_char(name: &str) -> Option<char> {
    GREEK_MATH
        .iter()
        .chain(SYMBOLS)
        .find(|(n, _)| *n == name)
        .map(|(_, c)| *c)
        .or_else(|| crate::markup::command_char(name).filter(|c| *c != '\n'))
}

/// All characters the math tables can produce, for glyph coverage checks.
pub fn all_symbols() -> impl Iterator<Item = char> {
    GREEK_MATH
        .iter()
        .chain(SYMBOLS)
        .map(|(_, c)| *c)
        .chain(BIG_OPS.iter().map(|(_, c, _)| *c))
}

/// Spacing class of a character typed or named in math mode.
pub fn char_class(ch: char) -> AtomClass {
    match ch {
        '+' | '−' | '-' | '±' | '∓' | '×' | '÷' | '⋅' | '·' | '∘' | '∗' | '⋆' | '∙' | '∪' | '∩'
        | '∧' | '∨' | '⊕' | '⊗' | '∖' => AtomClass::Bin,
        '=' | '<' | '>' | ':' | '≤' | '≥' | '≠' | '≈' | '≡' | '∝' | '∼' | '≃' | '≅' | '≪' | '≫'
        | '→' | '←' | '↔' | '⇒' | '⇐' | '⇔' | '↦' | '∈' | '∉' | '∋' | '⊂' | '⊃' | '⊆' | '⊇'
        | '⊥' | '∥' | '∣' => AtomClass::Rel,
        '(' | '[' | '{' | '⟨' | '⌊' | '⌈' => AtomClass::Open,
        ')' | ']' | '}' | '⟩' | '⌋' | '⌉' | '!' | '?' => AtomClass::Close,
        ',' | ';' => AtomClass::Punct,
        '…' | '⋯' => AtomClass::Inner,
        _ => AtomClass::Ord,
    }
}

#[cfg(test)]
mod tests;
