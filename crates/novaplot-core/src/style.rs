//! Styles as data (F-11): the property values of an object tree that differ from the built-in
//! ones, by path relative to the root, so they can be saved, shared and applied to other
//! objects of the same kind (a graph, a selection, every graph of a project).
//!
//! A style holds style only: properties that carry content (names, texts, data columns; see
//! [`Style::capture`]) are left out, and so are values equal to the built-in value of their
//! property ([`Inspect::default_value`]), so a style of a lightly restyled graph stays small and
//! applying it touches only what was changed.

use serde::{Deserialize, Serialize};

use crate::props::{Inspect, ObjectPath, Value, walk};

/// One value of a [`Style`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StyleEntry {
    /// Path of the object relative to the styled root (`layer:0/axes/bottom/title`); written
    /// as text in files.
    #[serde(with = "path_text")]
    pub path: ObjectPath,
    /// Type name of the object ([`crate::props::TypeSchema::name`]); an entry applies only to an
    /// object of this type.
    #[serde(rename = "type")]
    pub type_name: String,
    /// Property key.
    pub key: String,
    /// The value.
    pub value: Value,
}

/// [`ObjectPath`] as `a/b/c` text in files.
mod path_text {
    use serde::{Deserialize, Deserializer, Serializer};

    use crate::props::ObjectPath;

    pub fn serialize<S: Serializer>(p: &ObjectPath, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(p)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<ObjectPath, D::Error> {
        Ok(ObjectPath::parse(&String::deserialize(d)?))
    }
}

/// A named list of property values (see the module documentation).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Style {
    /// Name shown to users ("My default", "Journal: single column").
    pub name: String,
    /// The values.
    pub entries: Vec<StyleEntry>,
}

impl Style {
    /// The style of `root` and all its parts: every property value that differs from its
    /// built-in value (or has none), except the properties in `content` (keys that hold
    /// content rather than style, e.g. `name`, `text`, `source`).
    pub fn capture(name: &str, root: &dyn Inspect, content: &[&str]) -> Style {
        Self::capture_against(name, root, None, content)
    }

    /// Like [`Style::capture`], but a value is compared with the value at the same place in
    /// `reference` (a new object of the root's kind, e.g. a new graph, whose parts may differ
    /// from the `Default` of their types) where that exists and is the same kind of object.
    pub fn capture_against(
        name: &str,
        root: &dyn Inspect,
        reference: Option<&dyn Inspect>,
        content: &[&str],
    ) -> Style {
        let mut entries = Vec::new();
        walk(root, &mut |path, obj, _| {
            let type_name = obj.type_schema().name;
            let fresh = reference
                .and_then(|r| path.resolve(r))
                .filter(|f| f.type_schema().name == type_name);
            for (key, value) in obj.values() {
                let builtin = fresh
                    .and_then(|f| f.get(key))
                    .or_else(|| obj.default_value(key));
                if content.contains(&key) || builtin.as_ref() == Some(&value) {
                    continue;
                }
                entries.push(StyleEntry {
                    path: path.clone(),
                    type_name: type_name.to_owned(),
                    key: key.to_owned(),
                    value,
                });
            }
        });
        Style {
            name: name.to_owned(),
            entries,
        }
    }

    /// Sets the values of this style on `root`: each entry whose path exists in `root` and
    /// leads to an object of the entry's type. Entries that do not fit (another kind of
    /// object, a part `root` does not have, a value out of range) are skipped. Returns the
    /// number of values set.
    pub fn apply(&self, root: &mut dyn Inspect) -> usize {
        self.entries
            .iter()
            .filter(|e| {
                e.path.resolve_mut(root).is_some_and(|obj| {
                    obj.type_schema().name == e.type_name
                        && obj.set(&e.key, e.value.clone()).is_ok()
                })
            })
            .count()
    }

    /// Whether the style changes nothing.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::props::PropKind;

    #[derive(Default)]
    struct Line {
        width: f64,
        visible: bool,
    }

    crate::inspectable!(Line, "Line", "A line.", {
        props {
            width: "Width", "Line width.", kind = PropKind::pt(0.0, 20.0);
            visible: "Show", "Draw it.";
        }
        children {}
        lists {}
    });

    #[derive(Default)]
    struct Chart {
        name: String,
        frame: Line,
        lines: Vec<Line>,
    }

    crate::inspectable!(Chart, "Chart", "A chart.", {
        props { name: "Name", "The name."; }
        children { frame => "frame" }
        lists { lines => "line" }
    });

    /// No `Default`: properties have no built-in value.
    struct Bare {
        width: f64,
    }

    crate::inspectable!(Bare, "Bare", "No default.", {
        props { width: "Width", "Width."; }
        children {}
        lists {}
    });

    #[test]
    fn defaults_come_from_the_type() {
        let mut l = Line::default();
        assert_eq!(l.default_value("width"), Some(Value::Float(0.0)));
        assert!(!l.is_changed("width"));
        l.width = 2.0;
        assert!(l.is_changed("width"));
        assert_eq!(l.default_value("nope"), None);
        let b = Bare { width: 1.0 };
        assert_eq!(b.default_value("width"), None);
        assert!(!b.is_changed("width"));
    }

    #[test]
    fn capture_keeps_changed_style_and_skips_content() {
        let mut c = Chart {
            name: "Mine".into(),
            ..Chart::default()
        };
        c.frame.width = 1.5;
        c.lines.push(Line {
            width: 3.0,
            visible: false,
        });
        let style = Style::capture("s", &c, &["name"]);
        let keys: Vec<String> = style
            .entries
            .iter()
            .map(|e| format!("{}:{}", e.path, e.key))
            .collect();
        assert_eq!(keys, ["frame:width", "line:0:width"]);
        // Applied to a fresh chart: the frame changes; the line exists only if the target
        // has one.
        let mut other = Chart::default();
        assert_eq!(style.apply(&mut other), 1);
        assert_eq!(other.frame.width, 1.5);
        other.lines.push(Line::default());
        assert_eq!(style.apply(&mut other), 2);
        assert_eq!(other.lines[0].width, 3.0);
        assert_eq!(other.name, "");
        // JSON round trip.
        let json = serde_json::to_string(&style).unwrap();
        assert_eq!(serde_json::from_str::<Style>(&json).unwrap(), style);
    }

    #[test]
    fn entries_of_another_type_or_out_of_range_are_skipped() {
        let style = Style {
            name: String::new(),
            entries: vec![
                StyleEntry {
                    path: ObjectPath::parse("frame"),
                    type_name: "Chart".into(),
                    key: "width".into(),
                    value: Value::Float(2.0),
                },
                StyleEntry {
                    path: ObjectPath::parse("frame"),
                    type_name: "Line".into(),
                    key: "width".into(),
                    value: Value::Float(99.0),
                },
            ],
        };
        let mut c = Chart::default();
        assert_eq!(style.apply(&mut c), 0);
        assert_eq!(c.frame.width, 0.0);
    }
}
