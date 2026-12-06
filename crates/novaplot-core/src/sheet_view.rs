//! Properties of the sheet display model of `novaplot-data` ([`novaplot_data::display`]): the
//! display of a column and the view of a sheet are inspectable, so the inspector, MCP and
//! scripts read and set them like graph properties (F-10). The header of a column (long name,
//! units, comments, designation) is inspectable too, with its display as a part (O-1).

use novaplot_data::{ColumnDisplay, ColumnMeta, ColumnRole, Notation, SheetView};

use crate::props::{PropKind, PropValue, Value};

impl PropValue for Notation {
    const KIND: PropKind = PropKind::Choice(Notation::CHOICES);
    fn to_value(&self) -> Value {
        Value::Choice(self.key().to_owned())
    }
    fn from_value(value: &Value) -> Option<Self> {
        match value {
            Value::Choice(k) | Value::Text(k) => Notation::from_key(k),
            _ => None,
        }
    }
}

/// Keys and labels of the column designations, in the order of the worksheet's role menu.
const ROLES: &[(&str, &str)] = &[
    ("x", "X"),
    ("y", "Y"),
    ("z", "Z"),
    ("xerr", "X error"),
    ("yerr", "Y error"),
    ("label", "Label"),
    ("group", "Group"),
    ("ignore", "Disregard"),
];

/// The designation with key `key` of [`ROLES`].
fn role_of(key: &str) -> Option<ColumnRole> {
    Some(match key {
        "x" => ColumnRole::X,
        "y" => ColumnRole::Y,
        "z" => ColumnRole::Z,
        "xerr" | "x_err" => ColumnRole::XErr,
        "yerr" | "y_err" => ColumnRole::YErr,
        "label" => ColumnRole::Label,
        "group" => ColumnRole::Group,
        "ignore" => ColumnRole::Ignore,
        _ => return None,
    })
}

impl PropValue for ColumnRole {
    const KIND: PropKind = PropKind::Choice(ROLES);
    fn to_value(&self) -> Value {
        let key = ROLES
            .iter()
            .map(|(k, _)| *k)
            .find(|k| role_of(k) == Some(*self))
            .unwrap_or("y");
        Value::Choice(key.to_owned())
    }
    fn from_value(value: &Value) -> Option<Self> {
        match value {
            Value::Choice(k) | Value::Text(k) => role_of(k),
            _ => None,
        }
    }
}

crate::inspectable!(ColumnMeta, "Column", "A column of a worksheet: what its values are (name, units, comments), how plots and analyses use it (designation) and how it is shown. The short name is changed with Rename.", {
    essentials ["long_name", "units", "role", "comments"]
    props {
        long_name: "Long name", "Name used in axis titles and legends; empty = the short name.", section = Data;
        units: "Units", "Unit of the values (mV, m/s^2); shown in axis titles.", section = Data;
        comments: "Comments", "Free text, e.g. where the values come from.", kind = PropKind::Text { multiline: true }, section = Data;
        role: "Designation", "How plots and analyses use the column: X, Y, Z, errors of X or Y, point labels, groups, or not at all.", section = Data;
    }
    children { display => "display" }
    lists {}
});

crate::inspectable!(ColumnDisplay, "Column display", "How the values of a column are shown in the sheet. Display never changes the values.", {
    essentials ["notation", "digits", "width", "hidden"]
    props {
        notation: "Number format", "Automatic writes up to the given significant digits and switches to exponents for very large and small numbers; Decimals writes a fixed number of decimals; Scientific and Engineering write mantissa and exponent (Engineering: exponent a multiple of 3); Duration reads the value as seconds and writes h:mm:ss.", section = Appearance;
        digits: "Digits", "Significant digits (Automatic, Scientific, Engineering; 0 = default), decimals (Decimals) or fraction digits of the seconds (Duration; 0 = none).", kind = PropKind::Int { min: 0, max: 17 }, section = Appearance;
        thousands: "Group thousands", "Separate groups of three digits with a space (12 345.6).", section = Appearance;
        width: "Width", "Column width in the sheet at 100 % zoom; Auto = the default width.", kind = PropKind::OptFloat { min: 10.0, max: 2000.0, step: 1.0, unit: "pt" }, section = Layout;
        hidden: "Hidden", "Hide the column in the sheet. Its values still count for plots and analysis.", section = Appearance;
    }
    children {}
    lists {}
});

crate::inspectable!(SheetView, "Sheet view", "How a sheet is shown: frozen rows and columns. Row filters are set with the filter commands.", {
    prop_relevant = |v, key| !v.freeze_headers_only || !matches!(key, "frozen_rows" | "frozen_columns");
    essentials ["frozen_rows", "frozen_columns", "freeze_headers_only"]
    props {
        freeze_headers_only: "Freeze header rows only", "Keep the label and sparkline rows in view. All data rows and columns scroll, overriding the frozen pane counts and the first-column preference.", section = Layout;
        frozen_rows: "Frozen rows", "Data rows kept in view at the top while scrolling.", kind = PropKind::Int { min: 0, max: 1000 }, section = Layout;
        frozen_columns: "Frozen columns", "Columns kept in view at the left while scrolling.", kind = PropKind::Int { min: 0, max: 100 }, section = Layout;
    }
    children {}
    lists {}
});

#[cfg(test)]
mod tests {
    use super::*;
    use crate::props::Inspect;

    #[test]
    fn column_display_is_set_through_properties() {
        let mut d = ColumnDisplay::default();
        d.set("notation", Value::Choice("scientific".into()))
            .unwrap();
        d.set("digits", Value::Int(3)).unwrap();
        d.set("width", Value::Float(80.0)).unwrap();
        assert_eq!(d.format_f64(12_346.0), "1.23e4");
        assert_eq!(d.width, Some(80.0));
        assert!(d.set("digits", Value::Int(40)).is_err());
        assert!(d.set("notation", Value::Choice("roman".into())).is_err());
        let mut m = ColumnMeta::named("B");
        m.set("role", Value::Choice("yerr".into())).unwrap();
        m.set("units", Value::Text("mV".into())).unwrap();
        assert_eq!(m.role, ColumnRole::YErr);
        assert_eq!(m.get("role"), Some(Value::Choice("yerr".into())));
        assert!(m.set("role", Value::Choice("w".into())).is_err());
        assert!(m.set("short_name", Value::Text("C".into())).is_err());
        let path = crate::props::ObjectPath::parse("display");
        assert!(path.resolve(&m).is_some());
        let mut v = SheetView::default();
        v.set("frozen_rows", Value::Int(2)).unwrap();
        assert_eq!(v.frozen_rows, 2);
    }
}
