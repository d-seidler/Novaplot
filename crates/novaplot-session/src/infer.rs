//! Column roles guessed on import and paste (SI-12, `docs/design/smart-interaction.md` §12).
//!
//! Readers give imported columns plain roles: the first column X, the rest Y.
//! [`guess_roles`] looks at names and contents and proposes more: a numeric column right after
//! a Y (or X) whose name says it holds errors becomes `YErr` (`XErr`), a text column becomes
//! `Label`, and a header like `Voltage (mV)` or `U [V]` gives the long name `Voltage` and the
//! units `mV`. Only adjacent columns are considered, never `Group`, and nothing is guessed
//! from the data alone except the hint that a later, strictly monotonic column could be X.
//!
//! The functions here are pure; [`Session`](crate::Session) applies the guesses inside the
//! import's undo step and keeps a [`GuessRecord`] so they can be taken back as one step.

use novaplot_data::{Column, ColumnRole, DataType};

mod advice;
pub use advice::{AdvisedLayout, PlotAdvice, advise_plot, angle_unit, regular_grid};

/// Names (whole words, lower case) that mark a column of errors.
const ERROR_WORDS: &[&str] = &[
    "err",
    "error",
    "errors",
    "stderr",
    "sd",
    "std",
    "stdev",
    "stddev",
    "sigma",
    "unc",
    "uncertainty",
    "±",
    "+-",
];

/// Longest unit taken from a header (longer bracketed text is a remark, not a unit).
const MAX_UNIT_CHARS: usize = 16;

/// What [`guess_roles`] proposes for a sheet.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Guesses {
    /// New roles as (column, role), in column order.
    pub roles: Vec<(usize, ColumnRole)>,
    /// Long names and units split from headers as (column, long name, units).
    pub units: Vec<(usize, String, String)>,
    /// A later, strictly monotonic numeric column that could serve as X while the first
    /// column is not monotonic. Only a hint: nothing is changed for it.
    pub x_hint: Option<usize>,
}

impl Guesses {
    /// Whether nothing is changed (a hint alone changes nothing).
    pub fn is_empty(&self) -> bool {
        self.roles.is_empty() && self.units.is_empty()
    }

    /// The guesses in words, with the short names of `columns`: "C as error of B, D as
    /// labels, units from headers". Empty when nothing was guessed.
    pub fn describe(&self, columns: &[Column]) -> String {
        let name = |i: usize| {
            columns
                .get(i)
                .map_or_else(|| i.to_string(), |c| c.meta.short_name.clone())
        };
        let mut parts: Vec<String> = self
            .roles
            .iter()
            .map(|&(i, role)| match role {
                ColumnRole::YErr | ColumnRole::XErr => {
                    format!("{} as error of {}", name(i), name(i.saturating_sub(1)))
                }
                ColumnRole::Label => format!("{} as labels", name(i)),
                other => format!("{} as {other:?}", name(i)),
            })
            .collect();
        if !self.units.is_empty() {
            parts.push("units from headers".to_owned());
        }
        parts.join(", ")
    }

    /// Applies the guesses to `columns` (roles, long names, units).
    pub fn apply(&self, columns: &mut [Column]) {
        for &(i, role) in &self.roles {
            if let Some(c) = columns.get_mut(i) {
                c.meta.role = role;
            }
        }
        for (i, long, units) in &self.units {
            if let Some(c) = columns.get_mut(*i) {
                c.meta.long_name.clone_from(long);
                c.meta.units.clone_from(units);
            }
        }
    }
}

/// Splits a header like `Voltage (mV)` or `U [V]` into long name and units. `None` if the
/// text does not end with a bracketed unit or either part would be empty.
pub fn split_units(header: &str) -> Option<(String, String)> {
    let h = header.trim();
    let open = match h.chars().last()? {
        ')' => '(',
        ']' => '[',
        _ => return None,
    };
    let at = h.rfind(open)?;
    let name = h[..at].trim();
    let unit = h[at + 1..h.len() - 1].trim();
    let ok = !name.is_empty()
        && !unit.is_empty()
        && unit.chars().count() <= MAX_UNIT_CHARS
        && !unit.contains(['(', ')', '[', ']']);
    ok.then(|| (name.to_owned(), unit.to_owned()))
}

/// The name of column `c` without a bracketed unit, lower case: what error patterns match.
fn plain_name(c: &Column) -> String {
    let name = if c.meta.long_name.trim().is_empty() {
        &c.meta.short_name
    } else {
        &c.meta.long_name
    };
    split_units(name)
        .map_or_else(|| name.trim().to_owned(), |(n, _)| n)
        .to_lowercase()
}

/// Whether a column named `name` holds the errors of the column named `prev` (both as
/// [`plain_name`] gives them): an error word in it (`err`, `sd`, `sigma`, `±`, …), or
/// `d<prev>`, `Δ<prev>`, `delta <prev>`, `<prev>_err`.
pub fn is_error_name(name: &str, prev: &str) -> bool {
    let name = name.trim();
    if name.is_empty() {
        return false;
    }
    if name.starts_with('±') || name.starts_with("+-") {
        return true;
    }
    let words = name
        .split(|ch: char| !(ch.is_alphanumeric() || ch == '±' || ch == '+' || ch == '-'))
        .filter(|w| !w.is_empty());
    if words
        .flat_map(|w| w.split('-'))
        .any(|w| ERROR_WORDS.contains(&w))
    {
        return true;
    }
    let prev = prev.trim();
    if prev.is_empty() {
        return false;
    }
    let squeezed: String = name.chars().filter(|c| !c.is_whitespace()).collect();
    [
        format!("d{prev}"),
        format!("Δ{prev}"),
        format!("delta{prev}"),
        format!("δ{prev}"),
    ]
    .iter()
    .any(|p| squeezed == p.chars().filter(|c| !c.is_whitespace()).collect::<String>())
}

/// Whether `c` holds numbers (floats or integers).
fn numeric(c: &Column) -> bool {
    matches!(c.data_type(), DataType::F64 | DataType::I64)
}

/// Whether `c` holds text (plain or categorical) that is not all numbers: a column read as
/// text on purpose because of leading zeros (`0002`) is not a label column.
fn textual(c: &Column) -> bool {
    matches!(c.data_type(), DataType::Text | DataType::Categorical)
        && c.values().iter().any(|v| {
            let t = v.to_string();
            let t = t.trim();
            !t.is_empty() && t.parse::<f64>().is_err()
        })
}

/// The finite values of `c`, in order.
fn finite(c: &Column) -> Vec<f64> {
    c.to_f64_vec()
        .into_iter()
        .filter(|v| v.is_finite())
        .collect()
}

/// Whether `v` (at least three values) only rises or only falls, strictly with `strict`.
fn monotonic(v: &[f64], strict: bool) -> bool {
    if v.len() < 3 {
        return false;
    }
    let rising = v
        .windows(2)
        .all(|w| if strict { w[1] > w[0] } else { w[1] >= w[0] });
    let falling = v
        .windows(2)
        .all(|w| if strict { w[1] < w[0] } else { w[1] <= w[0] });
    rising || falling
}

/// Proposes roles, long names and units for freshly imported or pasted `columns` beyond
/// "first X, rest Y" (see the module documentation). Only columns that have the plain role
/// (Y, or X for the first one) change; units only where the column has none yet.
pub fn guess_roles(columns: &[Column]) -> Guesses {
    let mut out = Guesses::default();
    let mut roles: Vec<ColumnRole> = columns.iter().map(|c| c.meta.role).collect();
    for (i, c) in columns.iter().enumerate() {
        if c.meta.role != ColumnRole::Y {
            continue;
        }
        if textual(c) {
            roles[i] = ColumnRole::Label;
            out.roles.push((i, ColumnRole::Label));
            continue;
        }
        if i == 0 || !numeric(c) {
            continue;
        }
        let before = &columns[i - 1];
        let role = match roles[i - 1] {
            ColumnRole::Y => ColumnRole::YErr,
            ColumnRole::X => ColumnRole::XErr,
            _ => continue,
        };
        if numeric(before) && is_error_name(&plain_name(c), &plain_name(before)) {
            roles[i] = role;
            out.roles.push((i, role));
        }
    }
    for (i, c) in columns.iter().enumerate() {
        if !c.meta.units.is_empty() {
            continue;
        }
        if let Some((name, unit)) = split_units(&c.meta.long_name) {
            out.units.push((i, name, unit));
        }
    }
    if let Some(first) = columns.first().filter(|c| numeric(c))
        && !monotonic(&finite(first), false)
    {
        out.x_hint = columns
            .iter()
            .enumerate()
            .skip(1)
            .find(|(i, c)| numeric(c) && roles[*i] == ColumnRole::Y && monotonic(&finite(c), true))
            .map(|(i, _)| i);
    }
    out
}

/// The roles, long name and units of one column before and after the guesses.
#[derive(Debug, Clone, PartialEq)]
struct ColumnGuess {
    /// Column index.
    column: usize,
    /// (role, long name, units) as read.
    plain: (ColumnRole, String, String),
    /// (role, long name, units) as guessed.
    guessed: (ColumnRole, String, String),
}

/// The guesses applied to the sheets of the last import or paste, so that
/// [`Session::undo_role_guesses`](crate::Session::undo_role_guesses) can take them back.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct GuessRecord {
    /// What was guessed, in words ("C as error of B, units from headers"), with the sheet
    /// name in front when several sheets had guesses.
    pub text: String,
    /// Hints that change nothing ("Use D as X?").
    pub hints: Vec<String>,
    /// Per sheet: (sheet index, changed columns).
    sheets: Vec<(usize, Vec<ColumnGuess>)>,
    /// Increases with every new record, so a window notices a new one.
    pub serial: u64,
}

impl GuessRecord {
    /// Whether nothing was changed.
    pub fn is_empty(&self) -> bool {
        self.sheets.is_empty()
    }

    /// One sentence for the import message: "Guessed C as error of B, units from headers."
    /// plus the hints; empty when nothing was guessed or hinted.
    pub fn sentence(&self) -> String {
        let mut out = String::new();
        if !self.text.is_empty() {
            out = format!("Guessed {}.", self.text);
        }
        for h in &self.hints {
            if !out.is_empty() {
                out.push(' ');
            }
            out.push_str(h);
        }
        out
    }
}

/// The (role, long name, units) of `c`.
fn triple(c: &Column) -> (ColumnRole, String, String) {
    (c.meta.role, c.meta.long_name.clone(), c.meta.units.clone())
}

/// The changed columns of one sheet: (sheet index, columns).
type SheetGuess = (usize, Vec<ColumnGuess>);

/// Guesses roles for `columns` of the sheet that will be `sheet` and applies them. Returns
/// the description and the per-column record (empty when nothing changed) and a hint.
fn guess_and_apply(
    sheet: usize,
    columns: &mut [Column],
) -> (String, Option<SheetGuess>, Option<String>) {
    let g = guess_roles(columns);
    let hint = g.x_hint.and_then(|d| {
        let name = columns.get(d)?.meta.short_name.clone();
        Some(format!("Use {name} as X?"))
    });
    if g.is_empty() {
        return (String::new(), None, hint);
    }
    let text = g.describe(columns);
    let before: Vec<_> = columns.iter().map(triple).collect();
    g.apply(columns);
    let changed: Vec<ColumnGuess> = columns
        .iter()
        .enumerate()
        .filter(|(i, c)| triple(c) != before[*i])
        .map(|(i, c)| ColumnGuess {
            column: i,
            plain: before[i].clone(),
            guessed: triple(c),
        })
        .collect();
    (text, Some((sheet, changed)), hint)
}

/// Collects the guesses of several sheets into one [`GuessRecord`].
#[derive(Debug, Default)]
pub(crate) struct GuessCollector {
    /// The record being built.
    record: GuessRecord,
    /// The descriptions with their sheet names.
    texts: Vec<(String, String)>,
}

impl GuessCollector {
    /// Guesses and applies roles for `columns` of the sheet that will be `sheet` (named
    /// `name`), where they will start at column `offset`, and records them.
    pub(crate) fn sheet(
        &mut self,
        sheet: usize,
        offset: usize,
        name: &str,
        columns: &mut [Column],
    ) {
        let (text, changed, hint) = guess_and_apply(sheet, columns);
        if let Some((sheet, mut changed)) = changed.filter(|(_, c)| !c.is_empty()) {
            for c in &mut changed {
                c.column += offset;
            }
            self.record.sheets.push((sheet, changed));
            self.texts.push((name.to_owned(), text));
        }
        self.record.hints.extend(hint);
    }

    /// The finished record.
    pub(crate) fn finish(mut self, serial: u64) -> GuessRecord {
        self.record.text = match self.texts.as_slice() {
            [(_, one)] => one.clone(),
            many => many
                .iter()
                .map(|(sheet, t)| format!("{sheet}: {t}"))
                .collect::<Vec<_>>()
                .join("; "),
        };
        self.record.serial = serial;
        self.record
    }
}

impl crate::Session {
    /// Guesses column roles for sheets `first..` that were just added (when the preference
    /// `guess_column_roles` is on), records them in [`Session::role_guesses`] and returns the
    /// sentence for the message. Must run inside the undo step that added them.
    ///
    /// [`Session::role_guesses`]: crate::Session::role_guesses
    pub(crate) fn guess_new_sheets(&mut self, sheets: &[usize]) -> String {
        if !self.prefs.get().guess_column_roles {
            self.role_guesses = None;
            return String::new();
        }
        let mut collect = GuessCollector::default();
        for &j in sheets {
            if let Some(wb) = self.project.workbooks.get_mut(j) {
                let name = if wb.sheet_name().is_empty() {
                    wb.name.clone()
                } else {
                    wb.sheet_name().to_owned()
                };
                collect.sheet(j, 0, &name, &mut wb.columns);
            }
        }
        self.keep_guesses(collect)
    }

    /// Stores the guesses of `collect` as the new [`Session::role_guesses`] and returns the
    /// sentence for the message.
    ///
    /// [`Session::role_guesses`]: crate::Session::role_guesses
    pub(crate) fn keep_guesses(&mut self, collect: GuessCollector) -> String {
        let serial = self.role_guesses.as_ref().map_or(0, |r| r.serial) + 1;
        let record = collect.finish(serial);
        let sentence = record.sentence();
        self.role_guesses = Some(record);
        sentence
    }

    /// Takes back the role guesses of the last import or paste (see
    /// [`Session::role_guesses`](crate::Session::role_guesses)) as one undo step: the
    /// columns get the plain roles, long names and units they were read with. Fails without
    /// changing anything if there are none or a guessed column has been changed since.
    pub fn undo_role_guesses(&mut self) -> crate::OpResult<String> {
        let record = self
            .role_guesses
            .clone()
            .filter(|r| !r.is_empty())
            .ok_or("There are no guessed column roles to take back.")?;
        for (sheet, cols) in &record.sheets {
            let wb = self
                .project
                .workbooks
                .get(*sheet)
                .ok_or("The workbook with the guessed column roles is gone.")?;
            for g in cols {
                // The long name may have been changed on purpose after the guess (the file
                // name of a multi-file import); role and units must still be as guessed.
                let now = wb
                    .columns
                    .get(g.column)
                    .map(|c| (c.meta.role, &c.meta.units));
                if now != Some((g.guessed.0, &g.guessed.2)) {
                    return Err(
                        "The guessed columns have been changed since; set their roles in the inspector."
                            .into(),
                    );
                }
            }
        }
        self.transact("Undo guessed column roles", None, |s| {
            for (sheet, cols) in &record.sheets {
                let wb = &mut s.project.workbooks[*sheet];
                for g in cols {
                    let c = &mut wb.columns[g.column];
                    c.meta.role = g.plain.0;
                    c.meta.units.clone_from(&g.plain.2);
                    if c.meta.long_name == g.guessed.1 {
                        c.meta.long_name.clone_from(&g.plain.1);
                    }
                }
            }
            Ok(())
        })?;
        self.role_guesses = None;
        Ok(format!("Took back the guesses: {}.", record.text))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A numeric column named `name` with role `role` and `values`.
    fn num(short: &str, name: &str, role: ColumnRole, values: &[f64]) -> Column {
        let mut c = Column::from_f64(values).named(short);
        c.meta.long_name = name.to_owned();
        c.meta.role = role;
        c
    }

    /// A text column named `name` with role Y.
    fn text(short: &str, name: &str, values: &[&str]) -> Column {
        let mut c = Column::from_text(values.iter().copied()).named(short);
        c.meta.long_name = name.to_owned();
        c
    }

    /// Fixture "spectrum with errors": x, y, y error, label.
    fn spectrum() -> Vec<Column> {
        vec![
            num("A", "Time (s)", ColumnRole::X, &[0.0, 1.0, 2.0, 3.0]),
            num("B", "Voltage (mV)", ColumnRole::Y, &[1.0, 2.0, 1.5, 3.0]),
            num("C", "sd", ColumnRole::Y, &[0.1, 0.1, 0.2, 0.1]),
            text("D", "Sample", &["a", "b", "c", "d"]),
        ]
    }

    #[test]
    fn units_are_split_from_headers() {
        assert_eq!(
            split_units("Voltage (mV)"),
            Some(("Voltage".into(), "mV".into()))
        );
        assert_eq!(split_units("U [V]"), Some(("U".into(), "V".into())));
        assert_eq!(split_units("Voltage"), None);
        assert_eq!(split_units("(mV)"), None);
        assert_eq!(split_units("f(x)()"), None);
        assert_eq!(split_units("a (this is a long remark here)"), None);
    }

    #[test]
    fn error_names_are_recognised() {
        for (name, prev) in [
            ("sd", "y"),
            ("y_err", "y"),
            ("error of y", "y"),
            ("sigma_y", "y"),
            ("±", "y"),
            ("± y", "y"),
            ("dy", "y"),
            ("delta y", "y"),
            ("Δy", "y"),
            ("unc.", "y"),
            ("std-dev", "y"),
        ] {
            assert!(is_error_name(name, prev), "{name} after {prev}");
        }
        for (name, prev) in [
            ("y2", "y"),
            ("density", "y"),
            ("sdram", "y"),
            ("dx", "y"),
            ("", "y"),
        ] {
            assert!(!is_error_name(name, prev), "{name} after {prev}");
        }
    }

    #[test]
    fn spectrum_fixture_gets_error_label_and_units() {
        let mut cols = spectrum();
        let g = guess_roles(&cols);
        assert_eq!(g.roles, vec![(2, ColumnRole::YErr), (3, ColumnRole::Label)]);
        assert_eq!(
            g.units,
            vec![
                (0, "Time".into(), "s".into()),
                (1, "Voltage".into(), "mV".into())
            ]
        );
        assert_eq!(g.x_hint, None);
        assert_eq!(
            g.describe(&cols),
            "C as error of B, D as labels, units from headers"
        );
        g.apply(&mut cols);
        assert_eq!(cols[1].meta.long_name, "Voltage");
        assert_eq!(cols[1].meta.units, "mV");
        assert_eq!(cols[2].meta.role, ColumnRole::YErr);
    }

    #[test]
    fn error_after_x_is_an_x_error_and_errors_do_not_chain() {
        let cols = vec![
            num("A", "x", ColumnRole::X, &[0.0, 1.0, 2.0]),
            num("B", "dx", ColumnRole::Y, &[0.1, 0.1, 0.1]),
            num("C", "y", ColumnRole::Y, &[1.0, 2.0, 3.0]),
            num("D", "y_err", ColumnRole::Y, &[0.1, 0.1, 0.1]),
            num("E", "sd", ColumnRole::Y, &[0.1, 0.1, 0.1]),
        ];
        let g = guess_roles(&cols);
        assert_eq!(g.roles, vec![(1, ColumnRole::XErr), (3, ColumnRole::YErr)]);
    }

    #[test]
    fn units_already_set_and_other_roles_are_kept() {
        let mut cols = spectrum();
        cols[1].meta.units = "V".into();
        cols[2].meta.role = ColumnRole::Z;
        let g = guess_roles(&cols);
        assert_eq!(g.roles, vec![(3, ColumnRole::Label)]);
        assert_eq!(g.units, vec![(0, "Time".into(), "s".into())]);
    }

    #[test]
    fn a_monotonic_later_column_is_only_a_hint() {
        let cols = vec![
            num("A", "Signal", ColumnRole::X, &[3.0, 1.0, 2.0, 0.5]),
            num("B", "Other", ColumnRole::Y, &[1.0, 1.0, 0.0, 2.0]),
            num("C", "Time", ColumnRole::Y, &[0.0, 0.5, 1.0, 1.5]),
        ];
        let g = guess_roles(&cols);
        assert!(g.is_empty());
        assert_eq!(g.x_hint, Some(2));
        let mut cols = cols;
        let (text, changed, hint) = guess_and_apply(0, &mut cols);
        assert_eq!((text.as_str(), changed), ("", None));
        assert_eq!(hint.as_deref(), Some("Use C as X?"));
    }

    use crate::{PasteHeaders, Project, Session};

    /// Writes fixture `content` to a file `name` in a fresh temporary folder.
    fn fixture(tag: &str, name: &str, content: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("novaplot-infer-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(name);
        std::fs::write(&path, content).unwrap();
        path
    }

    /// Fixture "iv.csv": time, voltage with units in the header, its error and a sample name.
    const IV: &str = "t (s),U [mV],dU,Sample\n0,1,0.1,a\n1,2,0.2,b\n2,3,0.1,c\n";

    /// (role, long name, units) of every column of sheet `b`.
    fn metas(s: &Session, b: usize) -> Vec<(ColumnRole, String, String)> {
        s.project.workbooks[b].columns.iter().map(triple).collect()
    }

    #[test]
    fn import_guesses_roles_in_its_undo_step_and_the_guesses_can_be_taken_back() {
        let path = fixture("import", "iv.csv", IV);
        let mut s = Session::new(Project::default());
        let (b, g, msg) = s
            .import_file_with(&path, &novaplot_io::CsvOptions::default(), true)
            .unwrap();
        assert!(
            msg.contains("Guessed C as error of B, D as labels, units from headers."),
            "{msg}"
        );
        assert_eq!(
            metas(&s, b),
            vec![
                (ColumnRole::X, "t".into(), "s".into()),
                (ColumnRole::Y, "U".into(), "mV".into()),
                (ColumnRole::YErr, "dU".into(), String::new()),
                (ColumnRole::Label, "Sample".into(), String::new()),
            ]
        );
        // The first plot already has error bars and labels.
        let plot = &s.project.graphs[g.unwrap()].layers[0].plots[0];
        assert_eq!(plot.errors.y_column, "C");
        assert_eq!(plot.labels.column, "D");
        assert_eq!(s.history.undo_label(), Some("Import iv.csv"));

        let undone = s.undo_role_guesses().unwrap();
        assert!(undone.contains("C as error of B"), "{undone}");
        assert_eq!(
            metas(&s, b),
            vec![
                (ColumnRole::X, "t (s)".into(), String::new()),
                (ColumnRole::Y, "U [mV]".into(), String::new()),
                (ColumnRole::Y, "dU".into(), String::new()),
                (ColumnRole::Y, "Sample".into(), String::new()),
            ]
        );
        assert_eq!(s.history.undo_label(), Some("Undo guessed column roles"));
        assert!(s.undo_role_guesses().is_err(), "only once");
        s.execute("edit.undo").unwrap();
        assert_eq!(
            metas(&s, b)[2].0,
            ColumnRole::YErr,
            "undo restores the guesses"
        );
    }

    #[test]
    fn guesses_changed_by_the_user_are_not_taken_back() {
        let path = fixture("changed", "iv.csv", IV);
        let mut s = Session::new(Project::default());
        let (b, _, _) = s
            .import_file_with(&path, &novaplot_io::CsvOptions::default(), false)
            .unwrap();
        s.project.workbooks[b].columns[2].meta.role = ColumnRole::Y;
        let e = s.undo_role_guesses().unwrap_err();
        assert!(e.contains("changed since"), "{e}");
    }

    #[test]
    fn the_preference_off_keeps_first_x_rest_y() {
        let path = fixture("off", "iv.csv", IV);
        let mut s = Session::new(Project::default());
        s.prefs.edit(|p| p.guess_column_roles = false);
        let (b, _, msg) = s
            .import_file_with(&path, &novaplot_io::CsvOptions::default(), false)
            .unwrap();
        assert!(!msg.contains("Guessed"), "{msg}");
        let roles: Vec<ColumnRole> = metas(&s, b).into_iter().map(|m| m.0).collect();
        assert_eq!(
            roles,
            [ColumnRole::X, ColumnRole::Y, ColumnRole::Y, ColumnRole::Y]
        );
        assert_eq!(s.project.workbooks[b].columns[1].meta.long_name, "U [mV]");
        assert!(s.role_guesses.is_none());
    }

    #[test]
    fn paste_as_workbook_guesses_roles_in_one_undo_step() {
        let block: Vec<Vec<String>> = [
            ["x", "y", "y_err"],
            ["0", "1", "0.5"],
            ["1", "4", "0.5"],
            ["2", "9", "0.5"],
        ]
        .iter()
        .map(|r| r.iter().map(|c| (*c).to_owned()).collect())
        .collect();
        let mut s = Session::new(Project::default());
        let (b, _) = s
            .paste_as_workbook(&block, &PasteHeaders::Detect, None)
            .unwrap();
        assert_eq!(
            s.project.workbooks[b].columns[2].meta.role,
            ColumnRole::YErr
        );
        let record = s.role_guesses.clone().unwrap();
        assert_eq!(record.text, "C as error of B");
        s.execute("edit.undo").unwrap();
        assert!(s.project.workbooks.is_empty(), "one undo step");
    }

    #[test]
    fn multi_file_import_guesses_per_file_before_naming_the_y_columns() {
        let a = fixture("multi", "run1.csv", "t,U,sd\n0,1,0.1\n1,2,0.1\n2,3,0.1\n");
        let b = a.with_file_name("run2.csv");
        std::fs::write(&b, "t,U (V)\n0,5\n1,6\n2,7\n").unwrap();
        let mut s = Session::new(Project::default());
        let out = s
            .import_files(
                &[a, b],
                &|_| novaplot_io::CsvOptions::default(),
                crate::PlotAfterImport::None,
                crate::MultiFileLayout::Columns,
            )
            .unwrap();
        assert!(
            out.message
                .contains("Guessed run1: C as error of B; run2: units from headers."),
            "{}",
            out.message
        );
        let cols = &s.project.workbooks[out.sheets[0]].columns;
        assert_eq!(cols[2].meta.role, ColumnRole::YErr);
        assert_eq!(cols[4].meta.units, "V");
        s.undo_role_guesses().unwrap();
        let cols = &s.project.workbooks[out.sheets[0]].columns;
        assert_eq!(cols[2].meta.role, ColumnRole::Y);
        assert_eq!(cols[4].meta.units, "");
    }
}
