//! The display model of sheets (F-10): row filters, frozen panes and the display of each
//! column (number format, width, hidden), set as one undo step each.
//!
//! The types live in `novaplot-data` ([`novaplot_data::display`]) and are inspectable
//! (`novaplot-core`), so the inspector, MCP and scripts reach them through
//! [`Session::sheet_object`] and [`Session::set_sheet_property`] like graph properties:
//! path `""` is the sheet's view, `column:<short name>` that column (long name, units,
//! comments, designation) and `column:<short name>/display` its display.

use novaplot_core::props::{Inspect, Value};
use novaplot_data::RowFilter;
use novaplot_data::ops::Condition;

use crate::{OpResult, Session, Workbook};

/// Path prefix of a column in [`Session::sheet_object`].
pub const COLUMN_PREFIX: &str = "column:";

/// Path suffix of a column's display in [`Session::sheet_object`].
pub const DISPLAY_SUFFIX: &str = "/display";

/// What a sheet object path names.
enum SheetPart<'a> {
    /// The sheet's view.
    View,
    /// Column with this short name.
    Column(&'a str),
    /// Display of the column with this short name.
    Display(&'a str),
}

/// Parses a path of [`Session::sheet_object`].
fn sheet_part(path: &str) -> Result<SheetPart<'_>, String> {
    match path.strip_prefix(COLUMN_PREFIX) {
        None if path.is_empty() => Ok(SheetPart::View),
        None => Err(format!(
            "No sheet object at '{path}': use \"\" for the sheet, \"{COLUMN_PREFIX}<column>\" for a column or \"{COLUMN_PREFIX}<column>{DISPLAY_SUFFIX}\" for its display."
        )),
        Some(rest) => Ok(match rest.strip_suffix(DISPLAY_SUFFIX) {
            Some(name) => SheetPart::Display(name),
            None => SheetPart::Column(rest),
        }),
    }
}

/// Path of column `short` in [`Session::sheet_object`].
pub fn column_path(short: &str) -> String {
    format!("{COLUMN_PREFIX}{short}")
}

/// The kinds of filter a column header offers (QOL-31); [`FilterKind::condition`] turns one
/// with the texts the user typed into a [`Condition`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FilterKind {
    /// Values from a minimum to a maximum (both included; either may be empty).
    #[default]
    Range,
    /// Text that contains the given text (any case).
    Contains,
    /// Text that starts with the given text (any case).
    StartsWith,
    /// The n largest values.
    Top,
    /// The n smallest values.
    Bottom,
    /// Only missing cells.
    Missing,
    /// Only cells that are not missing.
    NotMissing,
}

impl FilterKind {
    /// All kinds in the order the popup lists them.
    pub const ALL: [FilterKind; 7] = [
        FilterKind::Range,
        FilterKind::Contains,
        FilterKind::StartsWith,
        FilterKind::Top,
        FilterKind::Bottom,
        FilterKind::Missing,
        FilterKind::NotMissing,
    ];

    /// The name the popup shows.
    pub fn label(self) -> &'static str {
        match self {
            FilterKind::Range => "Range",
            FilterKind::Contains => "Contains",
            FilterKind::StartsWith => "Starts with",
            FilterKind::Top => "Top n",
            FilterKind::Bottom => "Bottom n",
            FilterKind::Missing => "Missing",
            FilterKind::NotMissing => "Not missing",
        }
    }

    /// How many texts the kind needs: 2 (min, max), 1 (text or n) or 0.
    pub fn fields(self) -> usize {
        match self {
            FilterKind::Range => 2,
            FilterKind::Contains
            | FilterKind::StartsWith
            | FilterKind::Top
            | FilterKind::Bottom => 1,
            FilterKind::Missing | FilterKind::NotMissing => 0,
        }
    }

    /// The condition for the texts `a` and `b` the user typed (min and max for a range; text
    /// or n for the others), or why they do not make one.
    pub fn condition(self, a: &str, b: &str) -> Result<Condition, String> {
        let (a, b) = (a.trim(), b.trim());
        let number = |t: &str, what: &str| -> Result<Option<f64>, String> {
            if t.is_empty() {
                return Ok(None);
            }
            t.parse::<f64>()
                .ok()
                .filter(|v| !v.is_nan())
                .map(Some)
                .ok_or_else(|| format!("The {what} '{t}' is not a number."))
        };
        Ok(match self {
            FilterKind::Range => {
                let (min, max) = (number(a, "minimum")?, number(b, "maximum")?);
                if min.is_none() && max.is_none() {
                    return Err("Enter a minimum, a maximum or both.".into());
                }
                if let (Some(lo), Some(hi)) = (min, max)
                    && lo > hi
                {
                    return Err(format!("The minimum {lo} is larger than the maximum {hi}."));
                }
                Condition::Between {
                    min,
                    max,
                    inclusive: true,
                }
            }
            FilterKind::Contains | FilterKind::StartsWith => {
                if a.is_empty() {
                    return Err("Enter the text to look for.".into());
                }
                let text = a.to_owned();
                if self == FilterKind::Contains {
                    Condition::TextContains {
                        text,
                        case_sensitive: false,
                    }
                } else {
                    Condition::TextStartsWith {
                        text,
                        case_sensitive: false,
                    }
                }
            }
            FilterKind::Top | FilterKind::Bottom => {
                let n = a
                    .parse::<usize>()
                    .ok()
                    .filter(|&n| n > 0)
                    .ok_or_else(|| format!("n must be a whole number above 0, not '{a}'."))?;
                if self == FilterKind::Top {
                    Condition::TopN(n)
                } else {
                    Condition::BottomN(n)
                }
            }
            FilterKind::Missing => Condition::Missing,
            FilterKind::NotMissing => Condition::NotMissing,
        })
    }

    /// The kind and texts that show `condition` in the popup (the inverse of
    /// [`FilterKind::condition`]); `None` for conditions the popup does not offer.
    pub fn of(condition: &Condition) -> Option<(FilterKind, String, String)> {
        let num = |v: &Option<f64>| v.map_or_else(String::new, |v| v.to_string());
        Some(match condition {
            Condition::Between { min, max, .. } => (FilterKind::Range, num(min), num(max)),
            Condition::TextContains { text, .. } => {
                (FilterKind::Contains, text.clone(), String::new())
            }
            Condition::TextStartsWith { text, .. } => {
                (FilterKind::StartsWith, text.clone(), String::new())
            }
            Condition::TopN(n) => (FilterKind::Top, n.to_string(), String::new()),
            Condition::BottomN(n) => (FilterKind::Bottom, n.to_string(), String::new()),
            Condition::Missing => (FilterKind::Missing, String::new(), String::new()),
            Condition::NotMissing => (FilterKind::NotMissing, String::new(), String::new()),
            _ => return None,
        })
    }
}

/// Short text of a condition for tooltips, e.g. "from 2 to 5" or "top 10".
pub fn describe_condition(condition: &Condition) -> String {
    match condition {
        Condition::Between { min, max, .. } => match (min, max) {
            (Some(a), Some(b)) => format!("from {a} to {b}"),
            (Some(a), None) => format!("at least {a}"),
            (None, Some(b)) => format!("at most {b}"),
            (None, None) => "any number".into(),
        },
        Condition::Equals(v) => format!("equal to {v:?}"),
        Condition::NotEquals(v) => format!("not equal to {v:?}"),
        Condition::TopN(n) => format!("top {n}"),
        Condition::BottomN(n) => format!("bottom {n}"),
        Condition::TextContains { text, .. } => format!("contains \"{text}\""),
        Condition::TextStartsWith { text, .. } => format!("starts with \"{text}\""),
        Condition::InSet(v) => format!("one of {} values", v.len()),
        Condition::NotMissing => "not missing".into(),
        Condition::Missing => "missing".into(),
    }
}

/// Whether the rows of `wb` are in the order that sorting by column `c` (`descending` or
/// ascending, missing last) gives, so that sorting again would change nothing.
pub fn is_sorted_by(wb: &Workbook, c: usize, descending: bool) -> bool {
    use novaplot_data::ops::{MissingPlacement, Order, SortKey, sort_permutation};
    let Some(col) = wb.columns.get(c) else {
        return false;
    };
    let mut k = col.clone();
    k.resize(wb.rows());
    let order = if descending {
        Order::Descending
    } else {
        Order::Ascending
    };
    // The sort is stable: rows already in order keep their places.
    let perm = sort_permutation(
        &[&k],
        &[SortKey { column: 0, order }],
        MissingPlacement::Last,
    );
    perm.iter().enumerate().all(|(i, &p)| i == p)
}

impl Session {
    /// Replaces the row filters of sheet `book` with `filters` as one undo step. Rows that
    /// fail a filter stay in the sheet but are left out of plots, statistics and analysis
    /// (as masked cells are). An empty list removes the filter.
    pub fn set_row_filters(&mut self, book: usize, filters: Vec<RowFilter>) -> OpResult {
        let wb = self.workbook(book)?;
        if let Some(f) = filters.iter().find(|f| wb.column(&f.column).is_none()) {
            return Err(format!("Sheet {} has no column {}.", wb.name, f.column));
        }
        if wb.view.filters == filters {
            return Ok("The filter is unchanged.".into());
        }
        let label = if filters.is_empty() {
            "Remove filter"
        } else {
            "Filter rows"
        };
        self.transact(label, None, |s| {
            let wb = &mut s.project.workbooks[book];
            wb.view.filters = filters;
            let total = wb.rows();
            let mut msg = match wb.kept_rows() {
                None => format!("Removed the filter of {}; all {total} rows count.", wb.name),
                Some(keep) => {
                    let n = keep.iter().filter(|&&k| k).count();
                    format!(
                        "{n} of {total} rows of {} pass the filter; the others are left out of plots and analysis.",
                        wb.name
                    )
                }
            };
            // Analyses of the sheet in auto mode follow the filter.
            let name = wb.name.clone();
            if let Some(summary) = s.formulas.rows_changed(&mut s.project, &name).summary() {
                msg.push(' ');
                msg.push_str(&summary);
            }
            Ok(msg)
        })
    }

    /// Sets the filter of column `column` (short name) of sheet `book` to `condition`, or
    /// removes it with `None`; the filters of other columns stay. One undo step (QOL-31).
    pub fn set_column_filter(
        &mut self,
        book: usize,
        column: &str,
        condition: Option<Condition>,
    ) -> OpResult {
        let wb = self.workbook(book)?;
        let mut filters = wb.view.filters.clone();
        let at = filters.iter().position(|f| f.column == column);
        filters.retain(|f| f.column != column);
        if let Some(condition) = condition {
            let f = RowFilter {
                column: column.to_owned(),
                condition,
            };
            filters.insert(at.unwrap_or(filters.len()).min(filters.len()), f);
        }
        self.set_row_filters(book, filters)
    }

    /// Removes every row filter of sheet `book` (one undo step).
    pub fn clear_row_filters(&mut self, book: usize) -> OpResult {
        if self.workbook(book)?.view.filters.is_empty() {
            return Err(format!(
                "Sheet {} has no filter.",
                self.workbook(book)?.name
            ));
        }
        self.set_row_filters(book, Vec::new())
    }

    /// `(rows that pass the filter, all rows)` of sheet `book`, or `None` without a filter.
    pub fn filter_counts(&self, book: usize) -> OpResult<Option<(usize, usize)>> {
        let wb = self.workbook(book)?;
        Ok(wb
            .kept_rows()
            .map(|keep| (keep.iter().filter(|&&k| k).count(), keep.len())))
    }

    /// The inspectable object at `path` of sheet `book`: `""` = the sheet's view (frozen
    /// panes), `column:<short name>` = that column's header, `column:<short name>/display` =
    /// its display.
    pub fn sheet_object(&self, book: usize, path: &str) -> OpResult<&dyn Inspect> {
        let wb = self.workbook(book)?;
        let column = |name: &str| {
            wb.column(name)
                .ok_or_else(|| format!("Sheet {} has no column {name}.", wb.name))
        };
        Ok(match sheet_part(path)? {
            SheetPart::View => &wb.view,
            SheetPart::Column(name) => &column(name)?.meta,
            SheetPart::Display(name) => &column(name)?.meta.display,
        })
    }

    /// Sets properties of the object at `path` of sheet `book` (see
    /// [`Session::sheet_object`]) as one undo step; nothing changes if one of them fails.
    pub fn set_sheet_properties(
        &mut self,
        book: usize,
        path: &str,
        changes: &[(String, Value)],
    ) -> OpResult {
        self.sheet_object(book, path)?;
        let name = self.workbook(book)?.name.clone();
        self.transact("Change sheet display", None, |s| {
            let wb = &mut s.project.workbooks[book];
            let part = sheet_part(path)?;
            let obj: &mut dyn Inspect = match part {
                SheetPart::View => &mut wb.view,
                SheetPart::Column(c) | SheetPart::Display(c) => {
                    let meta = wb
                        .columns
                        .iter_mut()
                        .find(|col| col.meta.short_name == c)
                        .map(|col| &mut col.meta)
                        .ok_or_else(|| format!("Sheet {name} has no column {c}."))?;
                    if matches!(part, SheetPart::Display(_)) {
                        &mut meta.display
                    } else {
                        meta
                    }
                }
            };
            for (key, value) in changes {
                obj.set(key, value.clone()).map_err(|e| e.to_string())?;
            }
            Ok(match sheet_part(path)? {
                SheetPart::View => format!("Changed the display of sheet {name}."),
                SheetPart::Column(c) => format!("Changed column {c} of {name}."),
                SheetPart::Display(c) => format!("Changed the display of column {c} of {name}."),
            })
        })
    }

    /// Sets one property of the object at `path` of sheet `book` (one undo step).
    pub fn set_sheet_property(
        &mut self,
        book: usize,
        path: &str,
        key: &str,
        value: Value,
    ) -> OpResult {
        self.set_sheet_properties(book, path, &[(key.to_owned(), value)])
    }
}

#[cfg(test)]
mod tests {
    use novaplot_data::ops::Condition;

    use super::*;
    use crate::Workbook;
    use novaplot_data::Column;

    fn session() -> Session {
        let mut x = Column::from_f64((1..=10).map(f64::from).collect::<Vec<_>>());
        x.meta.short_name = "A".into();
        x.meta.role = novaplot_data::ColumnRole::X;
        let mut y = Column::from_f64((1..=10).map(|i| f64::from(i * 10)).collect::<Vec<_>>());
        y.meta.short_name = "B".into();
        Session::new(crate::Project {
            workbooks: vec![Workbook {
                name: "Data".into(),
                columns: vec![x, y],
                metadata: Vec::new(),
                sheet: String::new(),
                doc: Default::default(),
                view: Default::default(),
            }]
            .into(),
            ..crate::Project::default()
        })
    }

    fn above(min: f64) -> Vec<RowFilter> {
        vec![RowFilter {
            column: "A".into(),
            condition: Condition::Between {
                min: Some(min),
                max: None,
                inclusive: false,
            },
        }]
    }

    /// F-10 "done when": a filter hides the rows in a plot and in the mean of the column
    /// statistics, survives save and load, and one undo removes it.
    #[test]
    fn filter_hides_rows_in_plots_and_statistics() {
        let mut s = session();
        let msg = s.set_row_filters(0, above(6.0)).unwrap();
        assert!(msg.starts_with("4 of 10 rows"), "{msg}");
        let ys = s.project.source_values("Data", "B").unwrap();
        assert_eq!(ys, vec![70.0, 80.0, 90.0, 100.0]);
        let stats = s.describe_columns(0, &[1]).unwrap();
        assert!(
            (stats[0].1.mean - 85.0).abs() < 1e-12,
            "{:?}",
            stats[0].1.mean
        );

        let bytes = crate::file::to_bytes(&s.project).unwrap();
        let loaded = crate::file::from_bytes(&bytes).unwrap();
        assert_eq!(loaded.workbooks[0].view, s.project.workbooks[0].view);

        s.history.undo(&mut s.project);
        assert!(s.project.workbooks[0].view.filters.is_empty());
        assert_eq!(s.project.source_values("Data", "B").unwrap().len(), 10);
        let stats = s.describe_columns(0, &[1]).unwrap();
        assert!((stats[0].1.mean - 55.0).abs() < 1e-12);
    }

    #[test]
    fn export_writes_the_counted_rows_unless_all_are_asked_for() {
        let mut s = session();
        s.set_row_filters(0, above(8.0)).unwrap();
        let dir = std::env::temp_dir().join(format!("novaplot-f10-{}", std::process::id()));
        let csv = crate::DataFormat::Csv { delimiter: b',' };
        let (some, all) = (dir.join("some.csv"), dir.join("all.csv"));
        s.export_sheet(0, &some, csv).unwrap();
        s.export_sheet_rows(0, &all, csv, true).unwrap();
        let lines = |p: &std::path::Path| std::fs::read_to_string(p).unwrap().lines().count();
        assert_eq!(lines(&all) - lines(&some), 8);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn filters_follow_renamed_and_deleted_columns() {
        let mut s = session();
        s.set_row_filters(0, above(6.0)).unwrap();
        s.sort_rows(0, 0, false).unwrap();
        s.rename_column(0, 0, "T").unwrap();
        assert_eq!(
            s.project.workbooks[0]
                .view
                .sorted_by
                .as_ref()
                .unwrap()
                .column,
            "T"
        );
        assert_eq!(s.project.workbooks[0].view.filters[0].column, "T");
        assert_eq!(s.project.source_values("Data", "B").unwrap().len(), 4);
        s.delete_columns(0, &[0]).unwrap();
        assert_eq!(s.project.workbooks[0].view.sorted_by, None);
        assert!(s.project.workbooks[0].view.filters.is_empty());
        assert!(
            s.set_row_filters(0, above(1.0)).is_err(),
            "no column A any more"
        );
    }

    /// QOL-31: one column's filter is set, replaced and removed without touching the others;
    /// each change is one undo step.
    #[test]
    fn column_filters_are_set_one_at_a_time() {
        let mut s = session();
        let range = FilterKind::Range.condition("3", "8").unwrap();
        s.set_column_filter(0, "A", Some(range)).unwrap();
        assert_eq!(s.filter_counts(0).unwrap(), Some((6, 10)));
        // Each filter looks at all rows; a row counts if it passes both (rows 7 and 8).
        let top = FilterKind::Top.condition("4", "").unwrap();
        s.set_column_filter(0, "B", Some(top)).unwrap();
        assert_eq!(s.filter_counts(0).unwrap(), Some((2, 10)));
        // Replacing A's filter keeps its place and B's filter.
        let wider = FilterKind::Range.condition("", "9").unwrap();
        s.set_column_filter(0, "A", Some(wider)).unwrap();
        let cols: Vec<_> = s.project.workbooks[0]
            .view
            .filters
            .iter()
            .map(|f| f.column.as_str())
            .collect();
        assert_eq!(cols, ["A", "B"]);
        assert_eq!(s.filter_counts(0).unwrap(), Some((3, 10)), "rows 7 to 9");
        s.set_column_filter(0, "B", None).unwrap();
        assert_eq!(s.filter_counts(0).unwrap(), Some((9, 10)));
        s.clear_row_filters(0).unwrap();
        assert_eq!(s.filter_counts(0).unwrap(), None);
        assert!(s.clear_row_filters(0).is_err(), "nothing to clear");
        s.history.undo(&mut s.project);
        assert_eq!(s.filter_counts(0).unwrap(), Some((9, 10)));
    }

    #[test]
    fn filter_kinds_build_and_show_conditions() {
        for kind in FilterKind::ALL {
            let (a, b) = match kind.fields() {
                2 => ("1.5", "4"),
                1 if matches!(kind, FilterKind::Top | FilterKind::Bottom) => ("3", ""),
                1 => ("ab", ""),
                _ => ("", ""),
            };
            let c = kind.condition(a, b).unwrap();
            let (k, a2, b2) = FilterKind::of(&c).unwrap();
            assert_eq!((k, a2.as_str(), b2.as_str()), (kind, a, b), "{kind:?}");
            assert!(!describe_condition(&c).is_empty());
        }
        assert!(FilterKind::Range.condition("", "").is_err());
        assert!(FilterKind::Range.condition("5", "2").is_err());
        assert!(
            FilterKind::Range
                .condition("x", "")
                .unwrap_err()
                .contains("'x'")
        );
        assert!(FilterKind::Top.condition("0", "").is_err());
        assert!(FilterKind::Contains.condition(" ", "").is_err());
    }

    #[test]
    fn sorted_order_is_recognised() {
        let mut s = session();
        assert!(is_sorted_by(&s.project.workbooks[0], 0, false));
        assert!(!is_sorted_by(&s.project.workbooks[0], 0, true));
        s.sort_rows(0, 1, true).unwrap();
        let wb = &s.project.workbooks[0];
        assert!(is_sorted_by(wb, 1, true) && is_sorted_by(wb, 0, true));
        assert!(!is_sorted_by(wb, 1, false));
        assert!(!is_sorted_by(wb, 5, false), "no such column");
    }

    #[test]
    fn display_is_set_through_properties_with_undo() {
        let mut s = session();
        s.set_sheet_properties(
            0,
            "column:B/display",
            &[
                ("notation".into(), Value::Choice("decimal".into())),
                ("digits".into(), Value::Int(1)),
            ],
        )
        .unwrap();
        let col = &s.project.workbooks[0].columns[1];
        assert_eq!(col.meta.display.format_f64(12.34), "12.3");
        // A failing change leaves everything as it was.
        let before = s.project.clone();
        let e = s
            .set_sheet_properties(
                0,
                "column:B/display",
                &[
                    ("hidden".into(), Value::Bool(true)),
                    ("digits".into(), Value::Int(99)),
                ],
            )
            .unwrap_err();
        assert!(e.contains("digits"), "{e}");
        assert_eq!(s.project, before);
        s.set_sheet_property(0, "", "frozen_rows", Value::Int(2))
            .unwrap();
        assert_eq!(s.project.workbooks[0].view.frozen_rows, 2);
        assert!(s.sheet_object(0, "column:Z").is_err());
        s.set_sheet_property(0, "column:B", "units", Value::Text("mV".into()))
            .unwrap();
        assert_eq!(s.project.workbooks[0].columns[1].meta.units, "mV");
        assert_eq!(
            s.sheet_object(0, "column:B").unwrap().type_schema().name,
            "Column"
        );
        s.history.undo(&mut s.project);
        assert!(s.sheet_object(0, "axes").is_err());
        s.history.undo(&mut s.project);
        s.history.undo(&mut s.project);
        assert!(s.project.workbooks[0].columns[1].meta.display.is_default());
    }
}
