//! Property system: every editable part of a document describes its properties with a schema.
//!
//! One mechanism serves the inspector panel, tooltips, scripting, copy/paste format,
//! stylesheets and the generated help page:
//!
//! - [`PropSpec`] describes one property (key, label, help text, [`PropKind`], group).
//! - [`Inspect`] is implemented by every object (axis, tick labels, plot, legend, …). It exposes
//!   the object's properties and its child objects, so a whole document is a tree that can be
//!   walked, displayed and edited generically.
//! - [`ObjectPath`] addresses an object in that tree, e.g. `layer:0/axis:bottom/labels`.
//!
//! Implement [`Inspect`] with the [`inspectable!`](crate::inspectable) macro and enum
//! properties with [`choice_enum!`](crate::choice_enum).

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::Color;

/// A dynamically typed property value.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Value {
    /// Boolean.
    Bool(bool),
    /// Integer.
    Int(i64),
    /// Floating point number (lengths are in the unit of their [`PropKind`]).
    Float(f64),
    /// Text.
    Text(String),
    /// Colour.
    Color(Color),
    /// Key of an enum choice.
    Choice(String),
    /// "Determine automatically" (e.g. auto axis range).
    Auto,
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Value::Bool(b) => write!(f, "{b}"),
            Value::Int(i) => write!(f, "{i}"),
            Value::Float(x) => write!(f, "{x}"),
            Value::Text(s) | Value::Choice(s) => f.write_str(s),
            Value::Color(c) => write!(f, "{c}"),
            Value::Auto => f.write_str("auto"),
        }
    }
}

impl From<f64> for Value {
    fn from(v: f64) -> Self {
        Value::Float(v)
    }
}

impl From<bool> for Value {
    fn from(v: bool) -> Self {
        Value::Bool(v)
    }
}

impl From<&str> for Value {
    fn from(v: &str) -> Self {
        Value::Text(v.to_owned())
    }
}

/// The type of a property and its constraints.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PropKind {
    /// On/off.
    Bool,
    /// Integer in `min..=max`.
    Int {
        /// Smallest allowed value.
        min: i64,
        /// Largest allowed value.
        max: i64,
    },
    /// Number in `min..=max`, shown with `unit`.
    Float {
        /// Smallest allowed value.
        min: f64,
        /// Largest allowed value.
        max: f64,
        /// Suggested increment for sliders and drag widgets.
        step: f64,
        /// Unit suffix (`"pt"`, `"%"`, `"°"`, or empty).
        unit: &'static str,
    },
    /// Like `Float`, but may also be [`Value::Auto`].
    OptFloat {
        /// Smallest allowed value.
        min: f64,
        /// Largest allowed value.
        max: f64,
        /// Suggested increment.
        step: f64,
        /// Unit suffix.
        unit: &'static str,
    },
    /// Text. Labels accept rich text markup.
    Text {
        /// Allow line breaks.
        multiline: bool,
    },
    /// Colour with alpha.
    Color,
    /// One of a fixed set of `(key, label)` choices.
    Choice(&'static [(&'static str, &'static str)]),
}

impl PropKind {
    /// Unbounded number without unit.
    pub const NUMBER: PropKind = PropKind::Float {
        min: f64::NEG_INFINITY,
        max: f64::INFINITY,
        step: 0.1,
        unit: "",
    };

    /// A length in points (1/72 inch) within `min..=max`.
    pub const fn pt(min: f64, max: f64) -> PropKind {
        PropKind::Float {
            min,
            max,
            step: 0.1,
            unit: "pt",
        }
    }

    /// A percentage within `min..=max`.
    pub const fn percent(min: f64, max: f64) -> PropKind {
        PropKind::Float {
            min,
            max,
            step: 0.5,
            unit: "%",
        }
    }

    /// An angle in degrees.
    pub const DEGREES: PropKind = PropKind::Float {
        min: -360.0,
        max: 360.0,
        step: 1.0,
        unit: "°",
    };

    /// Checks `value` against this kind and normalises it (e.g. `Int` → `Float`).
    pub fn validate(&self, key: &str, value: Value) -> Result<Value, PropError> {
        let out_of_range = |v: String, min: String, max: String| PropError::OutOfRange {
            key: key.to_owned(),
            value: v,
            min,
            max,
        };
        let mismatch = |v: &Value| PropError::TypeMismatch {
            key: key.to_owned(),
            expected: self.type_name(),
            got: v.to_string(),
        };
        match (*self, value) {
            (PropKind::Bool, v @ Value::Bool(_)) => Ok(v),
            (PropKind::Int { min, max }, Value::Int(i)) => {
                if (min..=max).contains(&i) {
                    Ok(Value::Int(i))
                } else {
                    Err(out_of_range(
                        i.to_string(),
                        min.to_string(),
                        max.to_string(),
                    ))
                }
            }
            (PropKind::Float { .. } | PropKind::OptFloat { .. }, Value::Int(i)) => {
                self.validate(key, Value::Float(i as f64))
            }
            (PropKind::OptFloat { .. }, Value::Auto) => Ok(Value::Auto),
            (
                PropKind::Float { min, max, .. } | PropKind::OptFloat { min, max, .. },
                Value::Float(x),
            ) => {
                // Infinity is not a usable setting, and project files (JSON) cannot store it.
                if !x.is_finite() {
                    Err(mismatch(&Value::Float(x)))
                } else if (min..=max).contains(&x) {
                    Ok(Value::Float(x))
                } else {
                    Err(out_of_range(
                        x.to_string(),
                        min.to_string(),
                        max.to_string(),
                    ))
                }
            }
            (PropKind::Text { .. }, v @ Value::Text(_)) => Ok(v),
            (PropKind::Color, v @ Value::Color(_)) => Ok(v),
            (PropKind::Color, Value::Text(s)) => s
                .parse()
                .map(Value::Color)
                .map_err(|_| mismatch(&Value::Text(s))),
            (PropKind::Choice(choices), Value::Choice(k) | Value::Text(k)) => {
                if choices.iter().any(|(c, _)| *c == k) {
                    Ok(Value::Choice(k))
                } else {
                    Err(PropError::UnknownChoice {
                        key: key.to_owned(),
                        got: k,
                        allowed: choices.iter().map(|(c, _)| *c).collect(),
                    })
                }
            }
            (_, v) => Err(mismatch(&v)),
        }
    }

    /// Human-readable type description, used in errors and the help page.
    pub fn type_name(&self) -> String {
        match self {
            PropKind::Bool => "on/off".into(),
            PropKind::Int { min, max } => format!("integer {min}…{max}"),
            PropKind::Float { min, max, unit, .. } => range_text("number", *min, *max, unit),
            PropKind::OptFloat { min, max, unit, .. } => {
                format!("{} or auto", range_text("number", *min, *max, unit))
            }
            PropKind::Text { .. } => "text".into(),
            PropKind::Color => "colour".into(),
            PropKind::Choice(c) => {
                let keys: Vec<_> = c.iter().map(|(_, label)| *label).collect();
                format!("one of: {}", keys.join(", "))
            }
        }
    }
}

fn range_text(what: &str, min: f64, max: f64, unit: &str) -> String {
    let unit = if unit.is_empty() {
        String::new()
    } else {
        format!(" {unit}")
    };
    match (min.is_finite(), max.is_finite()) {
        (true, true) => format!("{what} {min}…{max}{unit}"),
        (true, false) => format!("{what} ≥ {min}{unit}"),
        (false, true) => format!("{what} ≤ {max}{unit}"),
        (false, false) => format!("{what}{unit}"),
    }
}

/// Standard inspector sections, in display order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Section {
    /// Visual styling.
    Appearance,
    /// Values, sources and ranges.
    Data,
    /// Placement and dimensions.
    Layout,
    /// Specialist settings, initially folded.
    Advanced,
}

impl Section {
    /// Heading used in the inspector, help and schema tools.
    pub fn label(self) -> &'static str {
        match self {
            Self::Appearance => "Appearance",
            Self::Data => "Data",
            Self::Layout => "Layout",
            Self::Advanced => "Advanced",
        }
    }
}

/// A frequently changed property, addressed relative to the selected object.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Essential {
    /// Property key, optionally preceded by child segments or `../` for the parent.
    pub path: &'static str,
    /// Short contextual label when the child's own label would be ambiguous.
    pub label: Option<&'static str>,
}

impl Essential {
    /// Relative object path and property key for existing property accessors.
    pub fn parts(self) -> (&'static str, &'static str) {
        self.path.rsplit_once('/').unwrap_or(("", self.path))
    }

    /// Object owning this property when the essential is shown for `selection`.
    pub fn owner_path(self, selection: &ObjectPath) -> Option<ObjectPath> {
        let (part, _) = self.parts();
        if part == ".." {
            return selection.parent();
        }
        let mut owner = selection.clone();
        owner.0.extend(ObjectPath::parse(part).0);
        Some(owner)
    }
}

/// A different order for particular values of a choice property.
#[derive(Debug, Clone, Copy)]
pub struct EssentialVariant {
    /// Choice property on the owner.
    pub key: &'static str,
    /// Choice values using this list.
    pub choices: &'static [&'static str],
    /// Settings in display order.
    pub essentials: &'static [Essential],
}

/// Description of one property.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PropSpec {
    /// Stable identifier used in scripts and files (snake_case).
    pub key: &'static str,
    /// Short label for the inspector.
    pub label: &'static str,
    /// Short explanation (one sentence) shown as tooltip and on the help page.
    pub help: &'static str,
    /// Further explanation, shown only on the help page (may be empty).
    pub details: &'static str,
    /// Type and constraints.
    pub kind: PropKind,
    /// Inspector section the property is shown in.
    pub group: &'static str,
    /// Ordered inspector section. Undeclared properties retain their original group.
    pub section: Option<Section>,
    /// Unit suffix for an integer field, including its leading space. Empty for counts without a unit.
    pub int_suffix: &'static str,
}

impl PropSpec {
    /// Matches a lowercase inspector search in the key, label or help text.
    pub fn matches_filter(&self, query: &str) -> bool {
        query.is_empty()
            || [self.key, self.label, self.help, self.details]
                .iter()
                .any(|text| text.to_lowercase().contains(query))
    }

    /// Whether both properties accept the same values through the same labelled field.
    pub fn shares_editor(&self, other: &Self) -> bool {
        self.key == other.key
            && self.label == other.label
            && self.kind == other.kind
            && self.int_suffix == other.int_suffix
    }
}

/// Errors from reading or writing properties.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum PropError {
    /// The object has no property with this key.
    #[error("unknown property '{key}' on {object}")]
    UnknownProperty {
        /// The requested key.
        key: String,
        /// Type name of the object.
        object: &'static str,
    },
    /// No object exists at this path.
    #[error("no object at '{0}'")]
    UnknownObject(String),
    /// The value has the wrong type.
    #[error("property '{key}' expects {expected}, got '{got}'")]
    TypeMismatch {
        /// Property key.
        key: String,
        /// Expected type description.
        expected: String,
        /// The offending value.
        got: String,
    },
    /// A number is outside the allowed range.
    #[error("property '{key}': {value} is outside {min}…{max}")]
    OutOfRange {
        /// Property key.
        key: String,
        /// The offending value.
        value: String,
        /// Minimum.
        min: String,
        /// Maximum.
        max: String,
    },
    /// An enum key is not one of the allowed choices.
    #[error("property '{key}': '{got}' is not one of {allowed:?}")]
    UnknownChoice {
        /// Property key.
        key: String,
        /// The offending key.
        got: String,
        /// Allowed keys.
        allowed: Vec<&'static str>,
    },
}

/// A Rust type that can be stored in a property.
pub trait PropValue: Sized {
    /// Default kind for fields of this type (can be overridden per property).
    const KIND: PropKind;
    /// Converts to a dynamic value.
    fn to_value(&self) -> Value;
    /// Converts from an already validated dynamic value.
    fn from_value(value: &Value) -> Option<Self>;
}

impl PropValue for bool {
    const KIND: PropKind = PropKind::Bool;
    fn to_value(&self) -> Value {
        Value::Bool(*self)
    }
    fn from_value(value: &Value) -> Option<Self> {
        match value {
            Value::Bool(b) => Some(*b),
            _ => None,
        }
    }
}

impl PropValue for f64 {
    const KIND: PropKind = PropKind::NUMBER;
    fn to_value(&self) -> Value {
        Value::Float(*self)
    }
    fn from_value(value: &Value) -> Option<Self> {
        match value {
            Value::Float(x) => Some(*x),
            Value::Int(i) => Some(*i as f64),
            _ => None,
        }
    }
}

impl PropValue for Option<f64> {
    const KIND: PropKind = PropKind::OptFloat {
        min: f64::NEG_INFINITY,
        max: f64::INFINITY,
        step: 0.1,
        unit: "",
    };
    fn to_value(&self) -> Value {
        self.map_or(Value::Auto, Value::Float)
    }
    fn from_value(value: &Value) -> Option<Self> {
        match value {
            Value::Auto => Some(None),
            v => f64::from_value(v).map(Some),
        }
    }
}

/// An optional whole number from 1 up, edited like an optional number (empty or "auto": none);
/// a fraction is rounded.
impl PropValue for Option<u32> {
    const KIND: PropKind = PropKind::OptFloat {
        min: 1.0,
        max: u32::MAX as f64,
        step: 1.0,
        unit: "",
    };
    fn to_value(&self) -> Value {
        self.map_or(Value::Auto, |n| Value::Float(f64::from(n)))
    }
    fn from_value(value: &Value) -> Option<Self> {
        match value {
            Value::Auto => Some(None),
            Value::Int(i) => u32::try_from(*i).ok().map(Some),
            Value::Float(x) if x.is_finite() && *x >= 0.0 && *x <= u32::MAX as f64 => {
                Some(Some(x.round() as u32))
            }
            _ => None,
        }
    }
}

impl PropValue for i64 {
    const KIND: PropKind = PropKind::Int {
        min: i64::MIN,
        max: i64::MAX,
    };
    fn to_value(&self) -> Value {
        Value::Int(*self)
    }
    fn from_value(value: &Value) -> Option<Self> {
        match value {
            Value::Int(i) => Some(*i),
            _ => None,
        }
    }
}

impl PropValue for String {
    const KIND: PropKind = PropKind::Text { multiline: false };
    fn to_value(&self) -> Value {
        Value::Text(self.clone())
    }
    fn from_value(value: &Value) -> Option<Self> {
        match value {
            // A text field with `kind = PropKind::Choice(…)` stores the key of the choice.
            Value::Text(s) | Value::Choice(s) => Some(s.clone()),
            _ => None,
        }
    }
}

impl PropValue for Color {
    const KIND: PropKind = PropKind::Color;
    fn to_value(&self) -> Value {
        Value::Color(*self)
    }
    fn from_value(value: &Value) -> Option<Self> {
        match value {
            Value::Color(c) => Some(*c),
            _ => None,
        }
    }
}

/// Infers the [`PropValue`] kind of a field from an accessor (used by [`inspectable!`](crate::inspectable)).
#[doc(hidden)]
pub fn kind_of<S, T: PropValue>(_accessor: fn(&S) -> &T) -> PropKind {
    T::KIND
}

/// Static description of an inspectable object type (for help pages and stylesheets).
#[derive(Debug, Clone, Copy)]
pub struct TypeSchema {
    /// Type name shown to users, e.g. `"Axis"`.
    pub name: &'static str,
    /// What the object is, in one short sentence (tooltips, inspector header).
    pub description: &'static str,
    /// Further explanation, shown only on the help page (may be empty).
    pub details: &'static str,
    /// Its properties.
    pub props: &'static [PropSpec],
    /// Frequently changed settings in display order.
    pub essentials: &'static [Essential],
    /// Alternative essentials for particular object variants.
    pub variants: &'static [EssentialVariant],
}

impl TypeSchema {
    /// Position of a direct property in the default essentials list, starting at zero.
    pub fn essential_order(&self, key: &str) -> Option<usize> {
        self.essentials.iter().position(|e| e.path == key)
    }

    /// Direct fields in inspector order. Unannotated fields keep their declaration order.
    pub fn ordered_props(&self) -> Vec<&'static PropSpec> {
        let mut props: Vec<_> = self.props.iter().collect();
        props.sort_by_key(|p| (self.essential_order(p.key).unwrap_or(usize::MAX), p.section));
        props
    }
}

/// Splits a help text into its first sentence and the rest (for [`PropSpec::help`] and
/// [`PropSpec::details`]). A sentence ends at `". "`, `"; "` is not an end, and common
/// abbreviations (`e.g.`, `i.e.`, `etc.`, `approx.`, `vs.`) do not end one.
pub fn split_help(text: &'static str) -> (&'static str, &'static str) {
    let b = text.as_bytes();
    let mut i = 0;
    while let Some(off) = text[i..].find(". ") {
        let end = i + off + 1;
        let word_start = text[..end - 1]
            .rfind(|c: char| c.is_whitespace() || c == '(')
            .map_or(0, |w| w + 1);
        let word = &text[word_start..end];
        let abbrev = matches!(word, "e.g." | "i.e." | "etc." | "approx." | "vs." | "cf.")
            || word.len() <= 2 && word.starts_with(|c: char| c.is_ascii_uppercase());
        let next_upper = b
            .get(end + 1)
            .is_some_and(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || *c == b'(');
        if !abbrev && next_upper {
            return (&text[..end], text[end + 1..].trim_start());
        }
        i = end;
    }
    (text, "")
}

/// Implemented by types that have a static schema.
pub trait Schema {
    /// The schema of this type.
    fn schema() -> TypeSchema;
}

/// An object whose properties and child objects can be listed, read and changed generically.
pub trait Inspect {
    /// The static schema (type name, description, properties).
    fn type_schema(&self) -> TypeSchema;

    /// Name shown in the object tree, e.g. `"Bottom axis"` or `"Plot: Signal"`.
    fn display_name(&self) -> String {
        self.type_schema().name.to_owned()
    }

    /// Reads a property.
    fn get(&self, key: &str) -> Option<Value>;

    /// Writes a property after validating it against its [`PropKind`].
    fn set(&mut self, key: &str, value: Value) -> Result<(), PropError>;

    /// The built-in value of property `key`: its value in a new object of this type (the
    /// type's `Default`). `None` if the type has no default or no such property.
    fn default_value(&self, key: &str) -> Option<Value> {
        let _ = key;
        None
    }

    /// Whether property `key` differs from its built-in value ([`Inspect::default_value`]);
    /// `false` when there is no default to compare with.
    fn is_changed(&self, key: &str) -> bool {
        match (self.get(key), self.default_value(key)) {
            (Some(v), Some(d)) => v != d,
            _ => false,
        }
    }

    /// Child objects with their path segments, in display order.
    fn children(&self) -> Vec<(String, &dyn Inspect)>;

    /// Mutable access to a child object by path segment.
    fn child_mut(&mut self, segment: &str) -> Option<&mut dyn Inspect>;

    /// `false` if the child at `segment` does not apply to this object in its current state
    /// (e.g. the pie settings of a line plot). The GUI hides such parts unless the user asks
    /// for all of them; they stay addressable for scripts, files and AI clients.
    fn is_relevant(&self, segment: &str) -> bool {
        let _ = segment;
        true
    }

    /// `false` if the property `key` does not apply to this object in its current state
    /// (e.g. the column width of a line plot). Hidden like irrelevant parts.
    fn prop_relevant(&self, key: &str) -> bool {
        let _ = key;
        true
    }

    /// The children that apply to this object in its current state ([`Inspect::is_relevant`]).
    fn relevant_children(&self) -> Vec<(String, &dyn Inspect)> {
        self.children()
            .into_iter()
            .filter(|(seg, _)| self.is_relevant(seg))
            .collect()
    }

    /// The property specs of this object.
    fn props(&self) -> &'static [PropSpec] {
        self.type_schema().props
    }

    /// Ordered essentials for the current variant of this object.
    fn essentials(&self) -> &'static [Essential] {
        let schema = self.type_schema();
        for variant in schema.variants {
            if let Some(Value::Choice(key)) = self.get(variant.key)
                && variant.choices.contains(&key.as_str())
            {
                return variant.essentials;
            }
        }
        schema.essentials
    }

    /// All property values, in schema order.
    fn values(&self) -> Vec<(&'static str, Value)> {
        self.props()
            .iter()
            .filter_map(|p| self.get(p.key).map(|v| (p.key, v)))
            .collect()
    }

    /// Applies values of another object of the same type ("paste format").
    /// Returns the number of properties that were applied.
    fn apply_values(&mut self, values: &[(&'static str, Value)]) -> usize {
        values
            .iter()
            .filter(|(k, v)| self.set(k, v.clone()).is_ok())
            .count()
    }
}

/// Path of an object within an [`Inspect`] tree, e.g. `layer:0/axis:bottom/labels`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ObjectPath(pub Vec<String>);

impl ObjectPath {
    /// The root object.
    pub fn root() -> Self {
        Self(Vec::new())
    }

    /// Parses `a/b/c` (empty string = root).
    pub fn parse(s: &str) -> Self {
        Self(
            s.split('/')
                .filter(|p| !p.is_empty())
                .map(str::to_owned)
                .collect(),
        )
    }

    /// This path extended by one segment.
    pub fn child(&self, segment: impl Into<String>) -> Self {
        let mut p = self.clone();
        p.0.push(segment.into());
        p
    }

    /// The parent path (`None` for the root).
    pub fn parent(&self) -> Option<Self> {
        (!self.0.is_empty()).then(|| Self(self.0[..self.0.len() - 1].to_vec()))
    }

    /// `true` if `self` equals `other` or lies below it.
    pub fn starts_with(&self, other: &ObjectPath) -> bool {
        self.0.starts_with(&other.0)
    }

    /// Finds the object at this path.
    pub fn resolve<'a>(&self, root: &'a dyn Inspect) -> Option<&'a dyn Inspect> {
        let mut cur = root;
        for seg in &self.0 {
            cur = cur
                .children()
                .into_iter()
                .find(|(s, _)| s == seg)
                .map(|(_, c)| c)?;
        }
        Some(cur)
    }

    /// Finds the object at this path for writing.
    pub fn resolve_mut<'a>(&self, root: &'a mut dyn Inspect) -> Option<&'a mut dyn Inspect> {
        let mut cur = root;
        for seg in &self.0 {
            cur = cur.child_mut(seg)?;
        }
        Some(cur)
    }

    /// Reads a property of the object at this path.
    pub fn get(&self, root: &dyn Inspect, key: &str) -> Result<Value, PropError> {
        let obj = self
            .resolve(root)
            .ok_or_else(|| PropError::UnknownObject(self.to_string()))?;
        obj.get(key).ok_or_else(|| PropError::UnknownProperty {
            key: key.to_owned(),
            object: obj.type_schema().name,
        })
    }

    /// Writes a property of the object at this path.
    pub fn set(&self, root: &mut dyn Inspect, key: &str, value: Value) -> Result<(), PropError> {
        self.resolve_mut(root)
            .ok_or_else(|| PropError::UnknownObject(self.to_string()))?
            .set(key, value)
    }
}

impl fmt::Display for ObjectPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0.join("/"))
    }
}

/// Calls `visit(path, object, depth)` for every object in the tree, depth-first.
pub fn walk(root: &dyn Inspect, visit: &mut dyn FnMut(&ObjectPath, &dyn Inspect, usize)) {
    fn rec(
        path: &ObjectPath,
        obj: &dyn Inspect,
        depth: usize,
        visit: &mut dyn FnMut(&ObjectPath, &dyn Inspect, usize),
    ) {
        visit(path, obj, depth);
        for (seg, child) in obj.children() {
            rec(&path.child(seg), child, depth + 1, visit);
        }
    }
    rec(&ObjectPath::root(), root, 0, visit);
}

/// Implements [`PropValue`] for a fieldless enum, mapping variants to stable keys and labels.
///
/// ```
/// # use novaplot_core::choice_enum;
/// #[derive(Debug, Clone, Copy, PartialEq, Default)]
/// pub enum Dash { #[default] Solid, Dashed }
/// choice_enum!(Dash { Solid => ("solid", "Solid"), Dashed => ("dash", "Dashed") });
/// ```
#[macro_export]
macro_rules! choice_enum {
    ($ty:ident { $($variant:ident => ($key:literal, $label:literal)),+ $(,)? }) => {
        #[allow(dead_code)]
        impl $ty {
            /// All variants as `(key, label)` pairs.
            pub const CHOICES: &'static [(&'static str, &'static str)] = &[$(($key, $label)),+];
            /// All variants.
            pub const ALL: &'static [$ty] = &[$($ty::$variant),+];

            /// Stable key used in files and scripts.
            pub fn key(self) -> &'static str {
                match self { $($ty::$variant => $key),+ }
            }

            /// Label shown to users.
            pub fn label(self) -> &'static str {
                match self { $($ty::$variant => $label),+ }
            }
        }

        impl $crate::props::PropValue for $ty {
            const KIND: $crate::props::PropKind = $crate::props::PropKind::Choice($ty::CHOICES);
            fn to_value(&self) -> $crate::props::Value {
                $crate::props::Value::Choice(self.key().to_owned())
            }
            fn from_value(value: &$crate::props::Value) -> Option<Self> {
                match value {
                    $crate::props::Value::Choice(k) | $crate::props::Value::Text(k) => match k.as_str() {
                        $($key => Some($ty::$variant),)+
                        _ => None,
                    },
                    _ => None,
                }
            }
        }
    };
}

/// Gives [`inspectable!`](crate::inspectable) the `Default` of a type when it has one
/// (method resolution picks [`ViaDefault`] for `T: Default`, else [`NoDefault`]).
#[doc(hidden)]
pub struct DefaultProbe<T>(pub std::marker::PhantomData<T>);

/// See [`DefaultProbe`].
#[doc(hidden)]
pub trait ViaDefault<T> {
    /// A new `T`.
    fn make(&self) -> Option<T>;
}

impl<T: Default> ViaDefault<T> for DefaultProbe<T> {
    fn make(&self) -> Option<T> {
        Some(T::default())
    }
}

/// See [`DefaultProbe`].
#[doc(hidden)]
pub trait NoDefault<T> {
    /// No `T`: the type has no `Default`.
    fn make(&self) -> Option<T>;
}

impl<T> NoDefault<T> for &DefaultProbe<T> {
    fn make(&self) -> Option<T> {
        None
    }
}

/// Implements [`Schema`] and [`Inspect`] for a struct.
///
/// ```
/// # use novaplot_core::{inspectable, props::{Inspect, PropKind, Value}};
/// #[derive(Default)]
/// pub struct Line { pub visible: bool, pub width: f64 }
/// inspectable!(Line, "Line", "A stroked line.", {
///     props {
///         visible: "Show", "Draw the line.";
///         width: "Width", "Line width.", kind = PropKind::pt(0.0, 20.0), group = "Style";
///     }
///     children {}
///     lists {}
/// });
/// let mut l = Line::default();
/// l.set("width", Value::Float(1.5)).unwrap();
/// assert!(l.set("width", Value::Float(99.0)).is_err());
/// ```
///
/// - `props`: fields whose type implements [`PropValue`]. Optional `kind = …` overrides the
///   type's default kind (for ranges and units); optional `group = "…"` sets the inspector
///   section (default `"General"`).
///   A property may supply `get = …` and `set = …` functions for custom storage.
/// - `essentials ["color", "child/width" => "Line width"]` before `props` gives the pinned
///   property paths in order. Use `"../key"` for a property on the parent. A choice can
///   override them with `variants "kind" { "scatter"
///   => ["symbol/size"]; }`. An omitted list is empty.
/// - Integer fields may specify a displayed unit, e.g. `int_suffix = " min"`.
/// - A property's optional final `section = Appearance` (or Data, Layout, Advanced)
///   orders its inspector section independently of its original group.
/// - `children`: fields that implement [`Inspect`], with their path segment.
/// - `lists`: `Vec` fields of [`Inspect`] items; items get segments `prefix:index`.
/// - Optional `display = |s| …;` before `props` computes [`Inspect::display_name`].
#[macro_export]
macro_rules! inspectable {
    (
        $ty:ty, $name:literal, $desc:literal, {
            $(display = $display:expr;)?
            $(relevant = $relevant:expr;)?
            $(prop_relevant = $prop_relevant:expr;)?
            $(essentials [$( $path:literal $(=> $alias:literal)? ),* $(,)?])?
            $(variants $selector:literal { $( $( $choice:literal )|+ => [$( $vpath:literal $(=> $valias:literal)? ),* $(,)?]; )* })?
            props {
                $( $field:ident : $label:literal, $help:literal
                    $(, kind = $kind:expr)? $(, group = $group:literal)?
                    $(, get = $get:expr)? $(, set = $set:expr)? $(, int_suffix = $int_suffix:literal)? $(, section = $section:ident)? ; )*
            }
            children { $( $cfield:ident => $cseg:literal ),* $(,)? }
            lists { $( $lfield:ident => $lprefix:literal ),* $(,)? }
        }
    ) => {
        impl $crate::props::Schema for $ty {
            fn schema() -> $crate::props::TypeSchema {
                static PROPS: ::std::sync::LazyLock<Vec<$crate::props::PropSpec>> =
                    ::std::sync::LazyLock::new(|| vec![
                        $($crate::props::PropSpec {
                            key: stringify!($field),
                            label: $label,
                            help: $crate::props::split_help($help).0,
                            details: $crate::props::split_help($help).1,
                            kind: $crate::inspectable!(@kind $ty, $field $(, $kind)?),
                            group: $crate::inspectable!(@group $($group)?),
                            int_suffix: $crate::inspectable!(@opt $($int_suffix)?).unwrap_or(""),
                            section: $crate::inspectable!(@opt $($crate::props::Section::$section)?),
                        }),*
                    ]);
                let (description, details) = $crate::props::split_help($desc);
                $crate::props::TypeSchema {
                    name: $name, description, details, props: &PROPS,
                    essentials: &[$($( $crate::props::Essential { path: $path, label: $crate::inspectable!(@opt $($alias)?) }, )*)?],
                    variants: &[$($( $crate::props::EssentialVariant {
                        key: $selector, choices: &[$($choice),+],
                        essentials: &[$( $crate::props::Essential { path: $vpath, label: $crate::inspectable!(@opt $($valias)?) }, )*],
                    }, )*)?],
                }
            }
        }

        impl $crate::props::Inspect for $ty {
            fn type_schema(&self) -> $crate::props::TypeSchema {
                <$ty as $crate::props::Schema>::schema()
            }

            $(fn display_name(&self) -> String {
                let f: fn(&$ty) -> String = $display;
                f(self)
            })?

            $(fn is_relevant(&self, segment: &str) -> bool {
                let f: fn(&$ty, &str) -> bool = $relevant;
                f(self, segment)
            })?

            $(fn prop_relevant(&self, key: &str) -> bool {
                let f: fn(&$ty, &str) -> bool = $prop_relevant;
                f(self, key)
            })?

            #[allow(unused_variables)]
            fn get(&self, key: &str) -> Option<$crate::props::Value> {
                match key {
                    $(stringify!($field) => Some($crate::inspectable!(@get self, $field $(, $get)?)),)*
                    _ => None,
                }
            }

            #[allow(unused_variables, unreachable_code)]
            fn set(&mut self, key: &str, value: $crate::props::Value) -> Result<(), $crate::props::PropError> {
                let spec = self.props().iter().find(|p| p.key == key).ok_or_else(|| {
                    $crate::props::PropError::UnknownProperty {
                        key: key.to_owned(),
                        object: $name,
                    }
                })?;
                let value = spec.kind.validate(key, value)?;
                match key {
                    $(stringify!($field) => {
                        let typed = $crate::props::PropValue::from_value(&value).ok_or_else(|| {
                            $crate::props::PropError::TypeMismatch {
                                key: key.to_owned(),
                                expected: spec.kind.type_name(),
                                got: value.to_string(),
                            }
                        })?;
                        $crate::inspectable!(@set self, $field, typed $(, $set)?);
                        Ok(())
                    })*
                    _ => unreachable!(),
                }
            }

            fn default_value(&self, key: &str) -> Option<$crate::props::Value> {
                #[allow(unused_imports)]
                use $crate::props::{NoDefault as _, ViaDefault as _};
                let probe = $crate::props::DefaultProbe::<$ty>(::std::marker::PhantomData);
                let fresh: Option<$ty> = (&probe).make();
                fresh.and_then(|d| $crate::props::Inspect::get(&d, key))
            }

            fn children(&self) -> Vec<(String, &dyn $crate::props::Inspect)> {
                #[allow(unused_mut)]
                let mut out: Vec<(String, &dyn $crate::props::Inspect)> = Vec::new();
                $(out.push(($cseg.to_owned(), &self.$cfield as &dyn $crate::props::Inspect));)*
                $(for (i, item) in self.$lfield.iter().enumerate() {
                    out.push((format!("{}:{}", $lprefix, i), item as &dyn $crate::props::Inspect));
                })*
                out
            }

            #[allow(unused_variables)]
            fn child_mut(&mut self, segment: &str) -> Option<&mut dyn $crate::props::Inspect> {
                $(if segment == $cseg {
                    return Some(&mut self.$cfield);
                })*
                $(if let Some(i) = segment
                    .strip_prefix(concat!($lprefix, ":"))
                    .and_then(|i| i.parse::<usize>().ok())
                {
                    if let Some(item) = self.$lfield.get_mut(i) {
                        return Some(item);
                    }
                })*
                None
            }
        }
    };
    (@kind $ty:ty, $field:ident) => { $crate::props::kind_of(|s: &$ty| &s.$field) };
    (@kind $ty:ty, $field:ident, $kind:expr) => { $kind };
    (@opt) => { None };
    (@opt $value:expr) => { Some($value) };
    (@group) => { "General" };
    (@group $group:literal) => { $group };
    (@get $s:ident, $field:ident) => { $crate::props::PropValue::to_value(&$s.$field) };
    (@get $s:ident, $field:ident, $get:expr) => { $crate::props::PropValue::to_value(&($get)($s)) };
    (@set $s:ident, $field:ident, $value:ident) => { $s.$field = $value };
    (@set $s:ident, $field:ident, $value:ident, $set:expr) => { ($set)($s, $value) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, Clone, Copy, PartialEq, Default)]
    enum Shape {
        #[default]
        Circle,
        Square,
    }
    choice_enum!(Shape { Circle => ("circle", "Circle"), Square => ("square", "Square") });

    #[derive(Default)]
    struct Leaf {
        size: f64,
        shape: Shape,
        color: Color,
        range: Option<f64>,
    }

    inspectable!(Leaf, "Leaf", "A test leaf.", {
        essentials ["shape", "size"]
        props {
            size: "Size", "How big.", kind = PropKind::pt(0.0, 10.0), group = "Style", section = Appearance;
            shape: "Shape", "Which shape.";
            color: "Colour", "Fill colour.";
            range: "Range", "Upper limit.";
        }
        children {}
        lists {}
    });

    #[derive(Default)]
    struct Root {
        name: String,
        leaf: Leaf,
        items: Vec<Leaf>,
    }

    inspectable!(Root, "Root", "A test root.", {
        display = |r| format!("Root {}", r.name);
        props { name: "Name", "The name."; }
        children { leaf => "leaf" }
        lists { items => "item" }
    });

    #[test]
    fn schema_and_access() {
        let mut r = Root {
            items: vec![Leaf::default(), Leaf::default()],
            ..Default::default()
        };
        let s = Leaf::schema();
        assert_eq!(s.props.len(), 4);
        assert_eq!(
            s.essentials.iter().map(|p| p.path).collect::<Vec<_>>(),
            ["shape", "size"]
        );
        assert_eq!(s.essential_order("shape"), Some(0));
        assert_eq!(s.essential_order("size"), Some(1));
        assert_eq!(s.essential_order("color"), None);
        assert_eq!(s.props[0].section, Some(Section::Appearance));
        assert_eq!(s.props[1].section, None);
        assert!(Root::schema().essentials.is_empty());
        assert_eq!(s.props[0].group, "Style");
        assert_eq!(s.props[1].group, "General");
        assert!(matches!(s.props[1].kind, PropKind::Choice(c) if c.len() == 2));

        let p = ObjectPath::parse("item:1");
        p.set(&mut r, "size", Value::Int(3)).unwrap();
        assert_eq!(r.items[1].size, 3.0);
        p.set(&mut r, "shape", Value::Choice("square".into()))
            .unwrap();
        assert_eq!(r.items[1].shape, Shape::Square);
        p.set(&mut r, "color", Value::Text("#ff0000".into()))
            .unwrap();
        assert_eq!(r.items[1].color, Color::rgb(255, 0, 0));
        p.set(&mut r, "range", Value::Auto).unwrap();
        assert_eq!(p.get(&r, "range").unwrap(), Value::Auto);

        assert!(matches!(
            p.set(&mut r, "size", Value::Float(11.0)),
            Err(PropError::OutOfRange { .. })
        ));
        assert!(matches!(
            p.set(&mut r, "shape", Value::Choice("hex".into())),
            Err(PropError::UnknownChoice { .. })
        ));
        assert!(matches!(
            p.set(&mut r, "nope", Value::Bool(true)),
            Err(PropError::UnknownProperty { .. })
        ));
        assert!(matches!(
            ObjectPath::parse("item:9").set(&mut r, "size", Value::Int(1)),
            Err(PropError::UnknownObject(_))
        ));
        assert_eq!(r.display_name(), "Root ");
    }

    #[test]
    fn walk_visits_everything() {
        let r = Root {
            items: vec![Leaf::default()],
            ..Default::default()
        };
        let mut paths = Vec::new();
        walk(&r, &mut |p, _, d| paths.push((p.to_string(), d)));
        assert_eq!(
            paths,
            vec![("".into(), 0), ("leaf".into(), 1), ("item:0".into(), 1)]
        );
    }

    #[test]
    fn copy_paste_format() {
        let a = Leaf {
            size: 5.0,
            shape: Shape::Square,
            ..Default::default()
        };
        let mut b = Leaf::default();
        assert_eq!(b.apply_values(&a.values()), 4);
        assert_eq!(b.size, 5.0);
        assert_eq!(b.shape, Shape::Square);
    }

    /// Regression: unbounded numbers accepted infinity, which project files cannot store.
    #[test]
    fn numbers_must_be_finite() {
        let open = PropKind::Float {
            min: f64::NEG_INFINITY,
            max: f64::INFINITY,
            step: 0.1,
            unit: "",
        };
        let opt = <Option<f64> as PropValue>::KIND;
        for kind in [open, opt] {
            for x in [f64::INFINITY, f64::NEG_INFINITY, f64::NAN] {
                assert!(kind.validate("v", Value::Float(x)).is_err(), "{x}");
            }
            assert_eq!(
                kind.validate("v", Value::Float(-1e300)),
                Ok(Value::Float(-1e300))
            );
        }
    }
}
