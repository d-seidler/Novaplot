//! Column formulas (DAT-07).
//!
//! A column with [`ColumnMeta::formula`](novaplot_data::ColumnMeta::formula) set is computed
//! from other columns with the expression language of `novaplot-expr`. The columns form a
//! [`DepGraph`]: when a column changes, every formula that uses it (directly or indirectly) is
//! recalculated in order, and formulas that would depend on themselves are rejected.
//!
//! The same graph drives the operation records (O-4): each record of
//! [`Project::operations`] is a node whose inputs are the columns it reads (also columns of
//! other sheets, such as the X column of a fitted plot, see
//! [`Operation::watched`](crate::operations::Operation::watched)) and the row filters of their
//! sheets, and whose dependents are the columns and sheets it made. A change upstream re-runs
//! every formula and every record in [`Mode::Auto`](crate::operations::Mode::Auto) that depends
//! on it, in topological order and once each; manual and frozen records are not re-run.
//!
//! The graph is derived from the project, never stored: [`Formulas::sync`] rebuilds it when the
//! set of columns, formulas or records changed (including after undo/redo), so it cannot get out
//! of step.

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::sync::Arc;

use novaplot_core::DocId;
use novaplot_core::deps::{self, DepGraph, Outcome};
use novaplot_data::{Column, ColumnData};
use novaplot_expr::{ColumnName, ColumnRef, Context, Expr, Value, ValueType};

use crate::project::{Project, Workbook};

/// Identifies a column across the project: workbook name and column short name.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ColKey {
    /// Workbook name.
    pub book: String,
    /// Column short name.
    pub column: String,
}

impl ColKey {
    /// The key of column `column` in workbook `book`.
    pub fn new(book: impl Into<String>, column: impl Into<String>) -> Self {
        Self {
            book: book.into(),
            column: column.into(),
        }
    }
}

impl fmt::Display for ColKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "[{}]{}", self.book, self.column)
    }
}

/// Result of a recalculation.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Recalc {
    /// Columns whose formula was evaluated, in order.
    pub recalculated: Vec<ColKey>,
    /// Columns whose formula failed, with the message (source line and caret included).
    pub failed: Vec<(ColKey, String)>,
    /// Analysis records that failed, including those with no result columns.
    pub failed_records: Vec<(usize, String)>,
}

impl Recalc {
    /// A one-line summary for the message log, or `None` if nothing happened.
    pub fn summary(&self) -> Option<String> {
        if self.recalculated.is_empty() {
            return None;
        }
        let names: Vec<String> = self.recalculated.iter().map(ToString::to_string).collect();
        let mut s = format!("Recalculated {}.", names.join(", "));
        for (k, e) in &self.failed {
            s.push_str(&format!(" Formula of {k} failed: {}", first_line(e)));
        }
        Some(s)
    }
}

fn first_line(s: &str) -> &str {
    s.lines().next().unwrap_or(s)
}

/// A node of the dependency graph.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Node {
    /// A column: a source, a formula or the result of a record.
    Column(ColKey),
    /// The row filter of a sheet (by name): records read only the rows that pass it.
    Rows(String),
    /// Operation record (index into [`Project::operations`]).
    Record(usize),
}

impl fmt::Display for Node {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Node::Column(k) => write!(f, "{k}"),
            Node::Rows(s) => write!(f, "row filter of {s}"),
            Node::Record(i) => write!(f, "operation record {i}"),
        }
    }
}

/// What the graph structure of one record depends on: operation, inputs, results, mode and
/// the columns it reads.
type RecordSignature = (
    String,
    crate::operations::Inputs,
    Vec<String>,
    Vec<DocId>,
    crate::operations::Mode,
    Vec<ColKey>,
);

/// Snapshot of everything the graph structure depends on: every sheet (id and name), column
/// name and formula, and every record.
type Signature = (
    Vec<(DocId, String, Vec<(String, String, Option<String>)>)>,
    Vec<RecordSignature>,
);

/// The dependency graph of a project's formulas and operation records.
#[derive(Debug, Default)]
pub struct Formulas {
    graph: DepGraph<Node>,
    signature: Signature,
    /// Formulas and records that would close a cycle (only possible in data edited outside
    /// `set_formula`, e.g. a file), with the message they fail with.
    circular: HashMap<Node, String>,
    /// The records that made each result column.
    producers: HashMap<ColKey, Vec<usize>>,
}

impl Formulas {
    /// Rebuilds the graph if columns, formulas or records changed since the last call. The
    /// project's values are assumed to be up to date, so the rebuilt graph starts clean.
    pub fn sync(&mut self, project: &Project) {
        let sig = signature(project);
        if sig == self.signature {
            return;
        }
        let mut graph = DepGraph::new();
        let mut circular = HashMap::new();
        let mut producers: HashMap<ColKey, Vec<usize>> = HashMap::new();
        for wb in &project.workbooks {
            graph.add(Node::Rows(wb.name.clone()));
            for c in &wb.columns {
                graph.add(Node::Column(ColKey::new(&wb.name, &c.meta.short_name)));
            }
        }
        for (i, r) in project.operations.iter().enumerate() {
            let node = Node::Record(i);
            graph.add(node.clone());
            graph.set_mode(&node, record_mode(r.mode));
            let (columns, sheets) = crate::operations::record_inputs(project, r);
            let ins = columns
                .into_iter()
                .map(Node::Column)
                .chain(sheets.into_iter().map(Node::Rows));
            // A record reading its own result: kept without inputs, fails when it runs.
            if let Err(e) = graph.set_inputs(&node, ins) {
                circular.insert(
                    node,
                    format!("{e}. An operation cannot use its own result."),
                );
            }
            for key in crate::operations::record_output_keys(project, r) {
                producers.entry(key).or_default().push(i);
            }
        }
        for wb in &project.workbooks {
            for c in &wb.columns {
                let key = ColKey::new(&wb.name, &c.meta.short_name);
                let made_by = producers.get(&key).map_or(&[][..], Vec::as_slice);
                let formula = c
                    .meta
                    .formula
                    .as_deref()
                    .and_then(|f| novaplot_expr::parse(f).ok());
                if formula.is_none() && made_by.is_empty() {
                    continue;
                }
                let ins: Vec<Node> = made_by
                    .iter()
                    .map(|&i| Node::Record(i))
                    .chain(
                        formula
                            .iter()
                            .flat_map(|e| inputs(project, wb, e))
                            .map(Node::Column),
                    )
                    .collect();
                let node = Node::Column(key);
                // A cycle can only come from data edited outside `set_formula`; such a
                // formula is kept without inputs and fails when it is evaluated.
                if let Err(e) = graph.set_inputs(&node, ins) {
                    circular.insert(node, format!("{e}. A formula cannot use its own result."));
                }
            }
        }
        // Settle: everything is current, nothing needs to run.
        graph.recompute(|_| Outcome::Unchanged, || false);
        self.graph = graph;
        self.signature = sig;
        self.circular = circular;
        self.producers = producers;
    }

    /// The columns `formula` in workbook `book` would read, or an error if setting it on
    /// `column` would create a circular dependency.
    pub fn check(
        &mut self,
        project: &Project,
        book: usize,
        column: &str,
        formula: &Expr,
    ) -> Result<Vec<ColKey>, String> {
        self.sync(project);
        let wb = &project.workbooks[book];
        let key = ColKey::new(&wb.name, column);
        let inputs = inputs(project, wb, formula);
        let mut trial = self.graph.clone();
        let node = Node::Column(key);
        // The records that made the column stay its inputs.
        let ins: Vec<Node> = trial
            .inputs(&node)
            .into_iter()
            .filter(|n| matches!(n, Node::Record(_)))
            .chain(inputs.iter().cloned().map(Node::Column))
            .collect();
        trial
            .set_inputs(&node, ins)
            .map_err(|e| format!("{e}. A formula cannot use its own result."))?;
        Ok(inputs)
    }

    /// Recalculates the formulas and auto records affected by changes to `changed` (data or
    /// formula), and the formula columns in `changed` themselves.
    pub fn recalculate(&mut self, project: &mut Project, changed: &[ColKey]) -> Recalc {
        self.recalculate_with_masks(project, changed, &HashMap::new())
    }

    /// Recalculates after the rows of `sheet` were permuted. Keep the reordered masks on
    /// formula and analysis output cells before downstream analyses read them.
    pub(crate) fn recalculate_moved_rows(
        &mut self,
        project: &mut Project,
        changed: &[ColKey],
        sheet: &str,
    ) -> Recalc {
        let masks = project
            .workbooks
            .iter()
            .filter(|wb| wb.name == sheet)
            .flat_map(|wb| &wb.columns)
            .filter(|c| c.masked_count() != 0)
            .map(|c| (ColKey::new(sheet, &c.meta.short_name), c.clone()))
            .collect();
        self.recalculate_with_masks(project, changed, &masks)
    }

    fn recalculate_with_masks(
        &mut self,
        project: &mut Project,
        changed: &[ColKey],
        masks: &HashMap<ColKey, Column>,
    ) -> Recalc {
        self.sync(project);
        for key in changed {
            let node = Node::Column(key.clone());
            if is_formula(project, key) {
                self.graph.invalidate_node(&node);
            } else {
                self.graph.mark_changed(&node);
            }
        }
        self.run(project, masks)
    }

    /// Recalculates the auto records that read sheet `sheet` (by name) after its row filter
    /// changed, and what depends on their results. Formulas read every row and are not
    /// affected.
    pub fn rows_changed(&mut self, project: &mut Project, sheet: &str) -> Recalc {
        self.sync(project);
        self.graph.mark_changed(&Node::Rows(sheet.to_owned()));
        self.run(project, &HashMap::new())
    }

    /// Recalculates every formula in the project (or in workbook `book`), and the auto records
    /// whose input columns change by that.
    pub fn recalculate_all(&mut self, project: &mut Project, book: Option<&str>) -> Recalc {
        self.recalculate_scope(project, book, false)
    }

    /// Explicitly reruns every formula and analysis record in dependency order.
    pub(crate) fn recalculate_project(&mut self, project: &mut Project) -> Recalc {
        self.recalculate_scope(project, None, true)
    }

    fn recalculate_scope(
        &mut self,
        project: &mut Project,
        book: Option<&str>,
        include_records: bool,
    ) -> Recalc {
        self.sync(project);
        for node in self.graph.topological() {
            let requested = match &node {
                Node::Column(key) => book.is_none_or(|b| b == key.book) && is_formula(project, key),
                Node::Record(_) => include_records,
                Node::Rows(_) => false,
            };
            if requested {
                self.graph.request(&node);
            }
        }
        self.run(project, &HashMap::new())
    }

    fn run(&mut self, project: &mut Project, masks: &HashMap<ColKey, Column>) -> Recalc {
        let circular = &self.circular;
        let producers = &self.producers;
        let mut out = Recalc::default();
        let mut failed_records: HashSet<usize> = HashSet::new();
        self.graph.recompute(
            |node| match node {
                Node::Rows(_) => Outcome::Unchanged,
                Node::Record(i) => {
                    let result = match circular.get(node) {
                        Some(e) => Err(e.clone()),
                        None => crate::operations::run_record(project, *i),
                    };
                    match result {
                        Ok(keys) => {
                            for key in &keys {
                                restore_row_masks(project, key, masks);
                            }
                            out.recalculated.extend(keys);
                            Outcome::Changed
                        }
                        Err(e) => {
                            failed_records.insert(*i);
                            if let Some(r) = project.operations.get(*i) {
                                for key in crate::operations::record_column_keys(project, r) {
                                    out.failed.push((key, e.clone()));
                                }
                            }
                            out.failed_records.push((*i, e.clone()));
                            Outcome::Failed(e)
                        }
                    }
                }
                Node::Column(key) => {
                    if !circular.contains_key(node) && !is_formula(project, key) {
                        // A result column: it changed if a record that makes it ran (a
                        // record that failed kept its old values).
                        let made_by = producers.get(key).map_or(&[][..], Vec::as_slice);
                        return if made_by.iter().all(|i| failed_records.contains(i)) {
                            Outcome::Unchanged
                        } else {
                            Outcome::Changed
                        };
                    }
                    out.recalculated.push(key.clone());
                    let outcome = match circular.get(node) {
                        Some(e) => Outcome::Failed(e.clone()),
                        None => {
                            let outcome = evaluate(project, key);
                            if matches!(outcome, Outcome::Changed) {
                                restore_row_masks(project, key, masks);
                            }
                            outcome
                        }
                    };
                    if let Outcome::Failed(e) = &outcome {
                        out.failed.push((key.clone(), e.clone()));
                    }
                    outcome
                }
            },
            || false,
        );
        // Values changed but names and formulas did not, so the signature is still valid. (A
        // record whose result sheet changed its columns changes the project's signature, so
        // the next call rebuilds the graph.)
        out
    }
}

fn record_mode(mode: crate::operations::Mode) -> deps::Mode {
    match mode {
        crate::operations::Mode::Auto => deps::Mode::Auto,
        crate::operations::Mode::Manual => deps::Mode::Manual,
        crate::operations::Mode::Frozen => deps::Mode::Frozen,
    }
}

fn signature(project: &Project) -> Signature {
    let sheets = project
        .workbooks
        .iter()
        .map(|wb| {
            let cols = wb
                .columns
                .iter()
                .map(|c| {
                    (
                        c.meta.short_name.clone(),
                        c.meta.long_name.clone(),
                        c.meta.formula.clone(),
                    )
                })
                .collect();
            (wb.doc.id, wb.name.clone(), cols)
        })
        .collect();
    let records = project
        .operations
        .iter()
        .map(|r| {
            (
                r.op.clone(),
                r.inputs.clone(),
                r.outputs.clone(),
                r.output_sheets.clone(),
                r.mode,
                crate::operations::record_inputs(project, r).0,
            )
        })
        .collect();
    (sheets, records)
}

fn is_formula(project: &Project, key: &ColKey) -> bool {
    find(project, key).is_some_and(|(b, c)| project.workbooks[b].columns[c].meta.formula.is_some())
}

fn find(project: &Project, key: &ColKey) -> Option<(usize, usize)> {
    let b = project.workbooks.iter().position(|w| w.name == key.book)?;
    let c = project.workbooks[b]
        .columns
        .iter()
        .position(|c| c.meta.short_name == key.column)?;
    Some((b, c))
}

fn restore_row_masks(project: &mut Project, key: &ColKey, masks: &HashMap<ColKey, Column>) {
    if let Some(old) = masks.get(key)
        && let Some((b, c)) = find(project, key)
    {
        let col = &mut project.workbooks[b].columns[c];
        for r in (0..old.len().min(col.len())).filter(|&r| old.is_masked(r)) {
            col.set_masked_range(r..r + 1, true);
        }
    }
}

/// The columns an expression in workbook `wb` reads: `col(…)` references and bare names that
/// are short names of columns in `wb`.
fn inputs(project: &Project, wb: &Workbook, expr: &Expr) -> Vec<ColKey> {
    let mut out: Vec<ColKey> = Vec::new();
    for r in expr.column_refs() {
        if let Some(key) = resolve(project, wb, r).ok().map(|(b, c)| {
            let w = &project.workbooks[b];
            ColKey::new(&w.name, &w.columns[c].meta.short_name)
        }) && !out.contains(&key)
        {
            out.push(key);
        }
    }
    for name in expr.free_identifiers() {
        if let Some(column) = wb.column(name) {
            let key = ColKey::new(&wb.name, &column.meta.short_name);
            if !out.contains(&key) {
                out.push(key);
            }
        }
    }
    out
}

/// Why the formula of a column in workbook `wb` cannot be evaluated as written: a syntax
/// error, or every column reference that does not resolve (one message each).
pub(crate) fn broken_refs(project: &Project, wb: &Workbook, formula: &str) -> Vec<String> {
    match novaplot_expr::parse(formula) {
        Err(e) => vec![format!("syntax error: {}", first_line(&e.render(formula)))],
        Ok(expr) => expr
            .column_refs()
            .into_iter()
            .filter_map(|r| resolve(project, wb, r).err())
            .collect(),
    }
}

/// Finds the column a reference points to, relative to workbook `wb`.
fn resolve(project: &Project, wb: &Workbook, r: &ColumnRef) -> Result<(usize, usize), String> {
    let b = match (&r.book, &r.sheet) {
        // Same sheet.
        (None, None) => project.workbooks.iter().position(|w| w.name == wb.name),
        // Another sheet of the same workbook, or a sheet of another workbook.
        (book, sheet) => {
            let book = book.as_deref().unwrap_or(wb.book_name());
            project.sheet_index(book, sheet.as_deref())
        }
    }
    .ok_or_else(|| match (&r.book, &r.sheet) {
        (Some(book), None) => format!("there is no workbook named '{book}'"),
        (book, Some(sheet)) => format!(
            "workbook '{}' has no sheet '{sheet}'",
            book.as_deref().unwrap_or(wb.book_name())
        ),
        (None, None) => "the formula's own sheet no longer exists".to_owned(),
    })?;
    let w = &project.workbooks[b];
    let c = match &r.column {
        ColumnName::Short(s) => w.column_index(s),
        ColumnName::Long(l) => {
            crate::project::name_index(w.columns.iter().map(|c| c.meta.long_name.as_str()), l)
        }
    };
    let what = match &r.column {
        ColumnName::Short(s) => format!("no column '{s}'"),
        ColumnName::Long(l) => format!("no column with long name \"{l}\""),
    };
    c.map(|c| (b, c))
        .ok_or_else(|| format!("workbook '{}' has {what}", w.name))
}

/// Evaluation context for a formula in workbook `book`.
struct BookContext<'a> {
    project: &'a Project,
    book: usize,
    rows: usize,
    /// Whether shorter columns are padded to `rows` (false while the formula's own length
    /// sets the rows).
    pad: bool,
}

impl Context for BookContext<'_> {
    fn row_count(&self) -> usize {
        self.rows
    }

    fn column(&self, r: &ColumnRef) -> Result<Value, String> {
        let (b, c) = resolve(self.project, &self.project.workbooks[self.book], r)?;
        let rows = if self.pad { self.rows } else { 0 };
        Ok(column_value(&self.project.workbooks[b].columns[c], rows))
    }

    fn identifier_names(&self) -> Vec<String> {
        self.project.workbooks[self.book]
            .columns
            .iter()
            .map(|c| c.meta.short_name.clone())
            .collect()
    }
}

/// The values of `c` as a formula input, padded to at least `rows` with missing values (NaN,
/// empty text) like the empty cells below a shorter column. Categories are their labels.
fn column_value(c: &Column, rows: usize) -> Value {
    let n = c.len().max(rows);
    let empty: Arc<str> = Arc::from("");
    let pad = |len: usize| std::iter::repeat_n(f64::NAN, n - len);
    match c.data() {
        ColumnData::Text(t) => Value::Texts(
            t.iter()
                .cloned()
                .chain(std::iter::repeat_n(empty, n - t.len()))
                .collect(),
        ),
        ColumnData::Categorical { .. } => Value::Texts(
            (0..n)
                .map(|i| match c.get(i) {
                    Ok(novaplot_data::Value::Category(s)) => s,
                    _ => empty.clone(),
                })
                .collect(),
        ),
        ColumnData::F64(v) => {
            // Copied once, straight into the shared buffer (`to_f64_vec` would copy twice).
            let mut out: Arc<[f64]> = pad(0).collect();
            let buf = Arc::get_mut(&mut out).expect("not shared yet");
            let mut k = 0;
            for chunk in v.chunks() {
                buf[k..k + chunk.len()].copy_from_slice(chunk);
                k += chunk.len();
            }
            Value::Numbers(out)
        }
        _ => {
            let v = c.to_f64_vec();
            let len = v.len();
            Value::Numbers(v.into_iter().chain(pad(len)).collect())
        }
    }
}

/// Evaluates the formula of `key` in `book` without changing the project. The result has
/// one value per row of the workbook (the longest column other than `column`); shorter input
/// columns read as missing values below their last row. A formula that reads a longer column
/// of another sheet (e.g. `[Book2]col(A) * 2`) keeps that length, also when the own sheet has
/// fewer rows or none: the sheet grows. In a sheet without data in other columns, a formula
/// without a length of its own (`i`, a constant) fails with a message that says how to add
/// rows. A result that is a date by [`novaplot_expr::infer_type`] (e.g. `Date + 3600`) is a
/// date/time column.
pub fn evaluate_formula(
    project: &Project,
    book: usize,
    column: &str,
    formula: &str,
) -> Result<Column, String> {
    let expr = novaplot_expr::parse(formula).map_err(|e| e.render(formula))?;
    let wb = &project.workbooks[book];
    // Another formula column counts with the length of its inputs from outside this sheet's
    // formulas, not its current length: two formula columns would otherwise hold each
    // other's length, and the sheet would never shrink when their source shrinks.
    let is_own_formula = |k: &ColKey| {
        k.book == wb.name
            && wb
                .column(&k.column)
                .is_some_and(|c| c.meta.formula.is_some())
    };
    let others = wb
        .columns
        .iter()
        .filter(|c| c.meta.short_name != column)
        .map(
            |c| match c.meta.formula.as_deref().map(novaplot_expr::parse) {
                Some(Ok(e)) => inputs(project, wb, &e)
                    .iter()
                    .filter(|k| !is_own_formula(k))
                    .filter_map(|k| find(project, k))
                    .map(|(b, c)| project.workbooks[b].columns[c].len())
                    .max()
                    .unwrap_or(0),
                _ => c.len(),
            },
        )
        .max()
        .unwrap_or(0);
    // A longer input column of another sheet makes the sheet longer.
    let longest_input = inputs(project, wb, &expr)
        .iter()
        .filter_map(|k| find(project, k))
        .map(|(b, c)| project.workbooks[b].columns[c].len())
        .max()
        .unwrap_or(0);
    let mut rows = others.max(longest_input);
    // No data anywhere: the formula's own length decides.
    let free = rows == 0;
    if free {
        rows = wb.column(column).map_or(0, Column::len);
    }
    let ctx = BookContext {
        project,
        book,
        rows,
        pad: !free,
    };
    let value = novaplot_expr::eval(&expr, &ctx).map_err(|e| e.render(formula))?;
    match value.len() {
        // The formula's own length wins over a shorter sheet: a column of a longer sheet
        // keeps all its rows, and the sheet grows (the other columns end earlier).
        Some(n) if n > rows || free => rows = n,
        Some(n) if n != rows => {
            return Err(format!(
                "The formula gives {n} values, but the workbook has {rows} rows."
            ));
        }
        _ => {}
    }
    // `i` or a constant in an empty sheet would silently give an empty column.
    let uses_columns = !expr.column_refs().is_empty()
        || expr
            .free_identifiers()
            .into_iter()
            .any(|n| wb.column(n).is_some());
    if rows == 0 && !uses_columns {
        return Err(format!(
            "The sheet {} has no rows yet, and the formula does not say how many values it \
             gives. Add rows first (type values into a column, or Insert rows), or use a \
             column of another sheet, e.g. [Book2]col(A) * 2: the column then gets its rows.",
            wb.name
        ));
    }
    // Dates are seconds in the evaluator; `Date + 3600` is stored as a date column again.
    let is_date = || {
        let column_type = |r: &ColumnRef| {
            let (b, c) = resolve(project, wb, r).ok()?;
            Some(match project.workbooks[b].columns[c].data() {
                ColumnData::DateTime(_) => ValueType::Date,
                ColumnData::Text(_) | ColumnData::Categorical { .. } => ValueType::Text,
                _ => ValueType::Number,
            })
        };
        novaplot_expr::infer_type(&expr, &column_type) == ValueType::Date
    };
    Ok(match value.broadcast(rows) {
        Some(Value::Texts(t)) => Column::from_text(t.iter().cloned()),
        Some(v) if is_date() => date_column(&v.to_numbers(rows).unwrap_or_default()),
        Some(v) => Column::from_f64_slice(&v.to_numbers(rows).unwrap_or_default()),
        None => unreachable!("length checked above"),
    })
}

/// A date/time column from seconds since the Unix epoch; non-finite values are missing.
fn date_column(seconds: &[f64]) -> Column {
    let values: Vec<novaplot_data::Value> = seconds
        .iter()
        .map(|&s| {
            if s.is_finite() {
                // Saturates beyond the representable range (years before 1677 or after 2262).
                novaplot_data::Value::DateTime((s * 1e9).round() as i64)
            } else {
                novaplot_data::Value::Missing
            }
        })
        .collect();
    Column::from_values(novaplot_data::DataType::DateTime, &values)
        .expect("date/time values and missing values fit a date/time column")
}

/// Recalculates one formula column in place.
fn evaluate(project: &mut Project, key: &ColKey) -> Outcome {
    let Some((b, c)) = find(project, key) else {
        return Outcome::Unchanged;
    };
    let Some(formula) = project.workbooks[b].columns[c].meta.formula.clone() else {
        return Outcome::Unchanged;
    };
    match evaluate_formula(project, b, &key.column, &formula) {
        Ok(mut new) => {
            let col = &mut project.workbooks[b].columns[c];
            // Rows that did not change keep sharing storage with the undo snapshot; if all of
            // them did, the values are the same without comparing them again.
            new.share_storage_with(col);
            if fully_shared(col, &new) || same_values(col, &new) {
                Outcome::Unchanged
            } else {
                *col = new.with_meta(col.meta.clone());
                Outcome::Changed
            }
        }
        Err(e) => Outcome::Failed(e),
    }
}

/// Whether `b` has the same length as `a` and shares all of its value storage.
fn fully_shared(a: &Column, b: &Column) -> bool {
    match (a.data(), b.data()) {
        (ColumnData::F64(x), ColumnData::F64(y)) => {
            x.len() == y.len() && y.shared_chunks_with(x) == y.chunks().count()
        }
        (ColumnData::Text(x), ColumnData::Text(y)) => {
            x.len() == y.len() && y.shared_chunks_with(x) == y.chunks().count()
        }
        _ => false,
    }
}

/// Values equal, treating NaN as equal to NaN (so a recalculation that reproduces missing
/// values does not count as a change).
fn same_values(a: &Column, b: &Column) -> bool {
    match (a.data(), b.data()) {
        (ColumnData::F64(x), ColumnData::F64(y)) => {
            x.len() == y.len()
                && x.iter()
                    .zip(y.iter())
                    .all(|(p, q)| p.to_bits() == q.to_bits())
        }
        (ColumnData::Text(x), ColumnData::Text(y)) => {
            x.len() == y.len() && x.iter().zip(y.iter()).all(|(p, q)| p == q)
        }
        (ColumnData::DateTime(_), ColumnData::DateTime(_)) => {
            a.len() == b.len() && (0..a.len()).all(|k| a.get(k).ok() == b.get(k).ok())
        }
        _ => false,
    }
}
