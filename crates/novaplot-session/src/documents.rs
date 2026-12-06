//! Operations on whole documents and columns: plotting selected columns, column roles,
//! deleting columns, creating workbooks from given columns, and renaming, duplicating and
//! deleting workbooks and graphs.

use novaplot_core::props::ObjectPath;
use novaplot_data::{Column, ColumnMeta, ColumnRole};
use novaplot_expr::{Expr, ExprKind};
use novaplot_plot::PlotKind;

use crate::project::{sheet_address, split_sheet};
use crate::{OpResult, PlotRequest, PlotSelection, PlotTarget, Session, Workbook, integrity};

/// Whether `name` can be a column's short name: an identifier that formulas can refer to and
/// that is not one of the formula constants `i`, `pi` and `e`.
pub(crate) fn is_short_name(name: &str) -> bool {
    novaplot_expr::is_identifier(name) && !matches!(name, "i" | "pi" | "e")
}

/// One cell of a [`NewColumn`].
#[derive(Debug, Clone, PartialEq)]
pub enum CellInput {
    /// A number.
    Number(f64),
    /// Text.
    Text(String),
    /// An empty (missing) cell.
    Missing,
}

/// A column handed to [`Session::create_workbook`] by an outside caller (AI access, scripts).
#[derive(Debug, Clone, Default)]
pub struct NewColumn {
    /// Short name formulas and plots use; must be an identifier, unique in the workbook.
    pub short_name: String,
    /// Descriptive name shown in the header.
    pub long_name: String,
    /// Units shown in the header and axis titles.
    pub units: String,
    /// Plot designation; `None` makes the first column X and the others Y.
    pub role: Option<ColumnRole>,
    /// Column formula, computed after the workbook is added.
    pub formula: Option<String>,
    /// Cell values. One text cell makes it a text column; otherwise missing cells become NaN.
    pub values: Vec<CellInput>,
}

impl NewColumn {
    fn into_column(self, first: bool) -> Column {
        let text = self.values.iter().any(|v| matches!(v, CellInput::Text(_)));
        let col = if text {
            Column::from_text(self.values.into_iter().map(|v| match v {
                CellInput::Text(s) => s,
                CellInput::Number(x) => x.to_string(),
                CellInput::Missing => String::new(),
            }))
        } else {
            Column::from_f64(
                self.values
                    .iter()
                    .map(|v| match v {
                        CellInput::Number(x) => *x,
                        _ => f64::NAN,
                    })
                    .collect::<Vec<_>>(),
            )
        };
        let role = self
            .role
            .unwrap_or(if first { ColumnRole::X } else { ColumnRole::Y });
        col.with_meta(ColumnMeta {
            short_name: self.short_name,
            long_name: self.long_name,
            units: self.units,
            role,
            formula: self.formula,
            ..ColumnMeta::default()
        })
    }
}

impl Session {
    /// Creates a workbook named `name` (a free name is chosen if it is empty or taken) from
    /// `columns`, computes their formulas and makes it active. `source` is stored in the
    /// workbook's metadata. Refuses invalid or repeated short names without changing anything.
    /// Returns the new workbook's index.
    pub fn create_workbook(
        &mut self,
        name: &str,
        columns: Vec<NewColumn>,
        source: &str,
    ) -> Result<usize, String> {
        for (i, c) in columns.iter().enumerate() {
            let short = c.short_name.as_str();
            if !is_short_name(short) {
                return Err(format!(
                    "\"{short}\" cannot be a short name: use letters, digits and _, starting with a letter (and not i, pi or e). Put a descriptive name in long_name."
                ));
            }
            if columns[..i].iter().any(|c| c.short_name == short) {
                return Err(format!(
                    "Column '{short}' is given twice; short names must be unique."
                ));
            }
        }
        let columns = columns
            .into_iter()
            .enumerate()
            .map(|(i, c)| c.into_column(i == 0))
            .collect();
        Ok(self.add_workbook(Workbook {
            view: Default::default(),
            doc: Default::default(),
            name: name.to_owned(),
            columns,
            metadata: vec![("source".into(), source.into())],
            sheet: String::new(),
        }))
    }

    /// Creates a graph plotting exactly columns `ys` of workbook `book` against `x` (or, if
    /// `None`, each against its designated X: the nearest X column to its left), and makes it
    /// active. Returns the graph index. A wrapper of [`Session::plot_selection`].
    pub fn plot_columns(
        &mut self,
        book: usize,
        x: Option<usize>,
        ys: &[usize],
        kind: PlotKind,
    ) -> OpResult<usize> {
        self.plot_selection(
            &[PlotSelection::with_x(book, x, ys)],
            &PlotRequest::new(kind, PlotTarget::NewGraph),
        )
        .map(|p| p.graph)
    }

    /// Sets the plot role (X, Y, error, label, …) of columns `cols` in workbook `book`.
    pub fn set_column_role(&mut self, book: usize, cols: &[usize], role: ColumnRole) -> OpResult {
        let wb = self.workbook(book)?;
        if let Some(&bad) = cols.iter().find(|&&c| c >= wb.columns.len()) {
            return Err(format!("Workbook {} has no column {}.", wb.name, bad + 1));
        }
        self.transact("Set column role", None, |s| {
            for &c in cols {
                s.project.workbooks[book].columns[c].meta.role = role;
            }
            Ok(format!("Set {} column(s) as {role:?}.", cols.len()))
        })
    }

    /// Fills columns `cols` of workbook `book` with generated values (row numbers, sequences,
    /// random numbers, …), one value per visible row of the workbook (at least one row when
    /// unfiltered; hidden filtered rows are skipped). Formula columns are skipped. Different
    /// random columns get different seeds.
    pub fn fill_columns(
        &mut self,
        book: usize,
        cols: &[usize],
        fill: &novaplot_data::fill::Fill,
    ) -> OpResult {
        use novaplot_data::fill::{Fill, generate};
        let wb = self.workbook(book)?;
        let raw_rows = wb.rows();
        let n = raw_rows.max(1);
        let kept: Option<Vec<usize>> = wb.kept_rows().map(|k| {
            (0..raw_rows)
                .filter(|&r| k.get(r).copied().unwrap_or(true))
                .collect()
        });
        let gen_len = kept.as_ref().map_or(n, Vec::len);
        let name = wb.name.clone();
        if let Some(&bad) = cols.iter().find(|&&c| c >= wb.columns.len()) {
            return Err(format!("Workbook {name} has no column {}.", bad + 1));
        }
        self.transact("Fill columns", None, |s| {
            let mut changed = Vec::new();
            let mut skipped = 0;
            let mut edits = Vec::new();
            for (k, &c) in cols.iter().enumerate() {
                let col = &s.project.workbooks[book].columns[c];
                if col.meta.formula.is_some() {
                    skipped += 1;
                    continue;
                }
                let fill = match fill {
                    Fill::Uniform { low, high, seed } => Fill::Uniform {
                        low: *low,
                        high: *high,
                        seed: seed.wrapping_add(k as u64),
                    },
                    Fill::Normal { mean, sd, seed } => Fill::Normal {
                        mean: *mean,
                        sd: *sd,
                        seed: seed.wrapping_add(k as u64),
                    },
                    f => f.clone(),
                };
                let new = generate(&fill, gen_len).map_err(|e| e.to_string())?;
                let meta = col.meta.clone();
                changed.push(crate::formulas::ColKey::new(&name, &meta.short_name));
                if let Some(indices) = &kept {
                    for (vi, &row) in indices.iter().enumerate() {
                        if let Ok(v) = new.get(vi) {
                            edits.push(crate::CellEdit {
                                column: c,
                                row,
                                text: crate::value_text(&v),
                            });
                        }
                    }
                } else {
                    s.project.workbooks[book].columns[c] = new.with_meta(meta);
                }
            }
            let summary = if edits.is_empty() {
                s.recalc_changed(&changed).summary()
            } else {
                s.set_cells_in_transaction(book, &edits)?;
                None
            };
            let filled_rows = kept.as_ref().map_or(n, Vec::len);
            let mut msg = format!(
                "Filled {} column(s) with {filled_rows} rows.",
                changed.len()
            );
            if skipped > 0 {
                msg.push_str(&format!(" Skipped {skipped} formula column(s)."));
            }
            if let Some(sum) = summary {
                msg.push(' ');
                msg.push_str(&sum);
            }
            Ok(msg)
        })
    }

    /// Sorts all rows of workbook `book` by column `key` (stable; missing values last).
    /// Formula columns are recalculated afterwards instead of being reordered.
    pub fn sort_rows(&mut self, book: usize, key: usize, descending: bool) -> OpResult {
        use novaplot_data::ops::{MissingPlacement, Order, SortKey, sort_permutation};
        let wb = self.workbook(book)?;
        let name = wb.name.clone();
        let short = wb
            .columns
            .get(key)
            .ok_or_else(|| format!("Workbook {name} has no column {}.", key + 1))?
            .meta
            .short_name
            .clone();
        let n = wb.rows();
        let mut k = wb.columns[key].clone();
        k.resize(n);
        let order = if descending {
            Order::Descending
        } else {
            Order::Ascending
        };
        let perm = sort_permutation(
            &[&k],
            &[SortKey { column: 0, order }],
            MissingPlacement::Last,
        );
        self.transact("Sort rows", None, |s| {
            s.project.workbooks[book].view.sorted_by = Some(novaplot_data::SheetSort {
                column: short.clone(),
                descending,
            });
            // Columns are reordered in parallel: each one is a full random gather.
            std::thread::scope(|scope| {
                for c in &mut s.project.workbooks[book].columns {
                    if c.meta.formula.is_none() {
                        let perm = &perm;
                        scope.spawn(move || {
                            c.resize(n);
                            let mut sorted = c.take(perm);
                            sorted.share_storage_with(c);
                            *c = sorted;
                        });
                    }
                }
            });
            s.formulas.recalculate_all(&mut s.project, Some(&name));
            Ok(format!(
                "Sorted {n} rows of {name} by {short} ({}).",
                if descending {
                    "descending"
                } else {
                    "ascending"
                }
            ))
        })
    }

    /// Deletes columns `cols` of workbook `book`. Plots of these columns are removed; formulas
    /// that used them report an error when they are recalculated.
    pub fn delete_columns(&mut self, book: usize, cols: &[usize]) -> OpResult {
        let wb = self.workbook(book)?;
        let name = wb.name.clone();
        let mut cols: Vec<usize> = cols.to_vec();
        cols.sort_unstable();
        cols.dedup();
        if cols.iter().any(|&c| c >= wb.columns.len()) {
            return Err(format!("Workbook {name} has fewer columns."));
        }
        let shorts: Vec<String> = cols
            .iter()
            .map(|&c| wb.columns[c].meta.short_name.clone())
            .collect();
        self.transact("Delete columns", None, |s| {
            for &c in cols.iter().rev() {
                s.project.workbooks[book].columns.remove(c);
            }
            // Plots of deleted columns go; their error and label columns and tick-label rows
            // are dropped.
            let plots = integrity::remove_column_refs(&mut s.project, &name, |c| {
                shorts.iter().any(|s| s == c)
            });
            let r = s.formulas.recalculate_all(&mut s.project, None);
            let mut msg = format!("Deleted column(s) {}.", shorts.join(", "));
            if plots > 0 {
                msg.push_str(&format!(" Removed {plots} plot(s) of them."));
            }
            for (k, e) in &r.failed {
                msg.push_str(&format!(
                    " Formula of {k} failed: {}",
                    e.lines().next().unwrap_or(e)
                ));
            }
            Ok(msg)
        })
    }

    /// Renames the workbook that sheet `book` belongs to (all its sheets); plots and `[Book]`
    /// references in formulas follow.
    pub fn rename_workbook(&mut self, book: usize, new: &str) -> OpResult {
        let new = new.trim();
        let old = self.workbook(book)?.book_name().to_owned();
        if new == old {
            return Ok(String::new());
        }
        if new.is_empty() || new.contains(['[', ']']) {
            return Err("A workbook name cannot be empty or contain [ or ].".into());
        }
        if self.project.workbooks.iter().any(|w| w.book_name() == new) {
            return Err(format!("There is already a workbook named {new}."));
        }
        let rename = |name: &str| -> Option<String> {
            match split_sheet(name) {
                (b, None) if b == old => Some(new.to_owned()),
                (b, Some(sheet)) if b == old => Some(sheet_address(new, sheet)),
                _ => None,
            }
        };
        self.transact("Rename workbook", None, |s| {
            s.project.rename_note_links(|p, doc, target| {
                let crate::DocRef::Sheet(i) = doc else {
                    return None;
                };
                let w = &p.workbooks[i];
                (w.book_name() == old).then(|| {
                    if target.contains('/') {
                        format!("{new}/{}", w.sheet_name())
                    } else if w.is_first_sheet() {
                        new.to_owned()
                    } else {
                        sheet_address(new, w.sheet_name())
                    }
                })
            });
            for i in 0..s.project.workbooks.len() {
                if let Some(n) = rename(&s.project.workbooks[i].name) {
                    s.project.workbooks[i].name = n;
                }
            }
            integrity::rename_sheet_refs(s, rename);
            s.project
                .rewrite_formulas(|_, f| rename_book_in_formula(f, &old, new));
            Ok(format!("Renamed workbook {old} to {new}."))
        })
    }

    /// Duplicates the workbook that sheet `book` belongs to (all sheets: data, formulas,
    /// metadata) under a new name. Returns the index of its first sheet. Formula references
    /// to the duplicated workbook (`[Book]col(A)`, `[Book]Sheet2!col(A)`) point to the copy;
    /// references to other workbooks are kept.
    pub fn duplicate_workbook(&mut self, book: usize) -> OpResult<usize> {
        let (name, copies) = self.workbook_copy(book)?;
        let first = self.project.workbooks.len();
        self.transact("Duplicate workbook", None, |s| {
            s.project.workbooks.extend(copies);
            s.formulas.recalculate_all(&mut s.project, Some(&name));
            Ok(format!("Duplicated as {name}."))
        })?;
        self.active_book = Some(first);
        Ok(first)
    }

    /// Copies of all sheets of the workbook that sheet `book` belongs to, under the next free
    /// workbook name (returned first). Formula references to the workbook point to the copy.
    /// The copies keep the identities of their originals; [`Project::assign_ids`] gives them
    /// their own when they are added.
    pub(crate) fn workbook_copy(&self, book: usize) -> OpResult<(String, Vec<Workbook>)> {
        let old = self.workbook(book)?.book_name().to_owned();
        let name = self.project.unique_book_name();
        let copies: Vec<Workbook> = self
            .project
            .sheets_of(book)
            .into_iter()
            .map(|i| {
                let mut wb = self.project.workbooks[i].clone();
                wb.name = match split_sheet(&wb.name) {
                    (_, Some(sheet)) => sheet_address(&name, sheet),
                    (_, None) => name.clone(),
                };
                for c in &mut wb.columns {
                    if let Some(f) = &c.meta.formula
                        && let Some(g) = rename_book_in_formula(f, &old, &name)
                    {
                        c.meta.formula = Some(g);
                    }
                }
                wb
            })
            .collect();
        Ok((name, copies))
    }

    /// Deletes the workbook that sheet `book` belongs to, with all its sheets. As with
    /// [`delete_sheet`](Self::delete_sheet), plots of its data are removed (and its error and
    /// label columns and tick-label rows dropped), so that a later workbook with the same name
    /// does not take their place; formulas that used it report an error. Undo restores
    /// everything.
    pub fn delete_workbook(&mut self, book: usize) -> OpResult {
        self.delete_workbook_after(book, "Delete workbook", |_| Ok(String::new()))
    }

    /// [`delete_workbook`](Self::delete_workbook) as the undo step `label`, which first runs
    /// `first` (it may append documents, not remove any); its message is added to the result.
    pub(crate) fn delete_workbook_after(
        &mut self,
        book: usize,
        label: &str,
        first: impl FnOnce(&mut Self) -> OpResult<String>,
    ) -> OpResult {
        let name = self.workbook(book)?.book_name().to_owned();
        let mut sheets = self.project.sheets_of(book);
        sheets.sort_unstable();
        let names: Vec<String> = sheets
            .iter()
            .map(|&i| self.project.workbooks[i].name.clone())
            .collect();
        let (plots, extra) = self.transact(label, None, |s| {
            let extra = first(s)?;
            for &i in sheets.iter().rev() {
                s.project.workbooks.remove(i);
            }
            let plots: usize = names
                .iter()
                .map(|n| integrity::remove_column_refs(&mut s.project, n, |_| true))
                .sum();
            s.formulas.recalculate_all(&mut s.project, None);
            Ok((plots, extra))
        })?;
        // The active workbook stays active when earlier sheets go.
        if let Some(a) = self.active_book.filter(|a| !sheets.contains(a)) {
            self.active_book = Some(a - sheets.iter().filter(|&&i| i < a).count());
        }
        self.fix_up();
        let mut msg = format!("Deleted workbook {name}. Undo restores it.");
        if plots > 0 {
            msg.push_str(&format!(" Removed {plots} plot(s) of it."));
        }
        msg.push_str(&extra);
        Ok(msg)
    }

    /// Renames graph `graph`.
    pub fn rename_graph(&mut self, graph: usize, new: &str) -> OpResult {
        let new = new.trim();
        let old = self.graph(graph)?.name.clone();
        if new == old {
            return Ok(String::new());
        }
        if new.is_empty() {
            return Err("A graph name cannot be empty.".into());
        }
        if self.project.graphs.iter().any(|g| g.name == new) {
            return Err(format!("There is already a graph named {new}."));
        }
        self.transact("Rename graph", None, |s| {
            s.project.rename_note_links(|_, doc, _| {
                (doc == crate::DocRef::Graph(graph)).then(|| new.to_owned())
            });
            s.project.graphs[graph].name = new.to_owned();
            Ok(format!("Renamed graph {old} to {new}."))
        })
    }

    /// Duplicates graph `graph`. Returns the new graph's index.
    pub fn duplicate_graph(&mut self, graph: usize) -> OpResult<usize> {
        let mut copy = self.graph(graph)?.clone();
        copy.name = String::new();
        Ok(self.add_graph(copy))
    }

    /// Deletes graph `graph` (undo restores it).
    pub fn delete_graph(&mut self, graph: usize) -> OpResult {
        self.delete_graph_after(graph, "Delete graph", |_| Ok(String::new()))
    }

    /// [`delete_graph`](Self::delete_graph) as the undo step `label`, which first runs
    /// `first` (it may append documents, not remove any); its message is added to the result.
    pub(crate) fn delete_graph_after(
        &mut self,
        graph: usize,
        label: &str,
        first: impl FnOnce(&mut Self) -> OpResult<String>,
    ) -> OpResult {
        let name = self.graph(graph)?.name.clone();
        let extra = self.transact(label, None, |s| {
            let extra = first(s)?;
            s.project.graphs.remove(graph);
            Ok(extra)
        })?;
        // The active graph stays active (with its selection) when an earlier one goes.
        match self.active_graph {
            Some(a) if a > graph => self.active_graph = Some(a - 1),
            // The selection belonged to the deleted graph.
            Some(a) if a == graph => self.selection = ObjectPath::root(),
            _ => {}
        }
        self.fix_up();
        Ok(format!("Deleted graph {name}. Undo restores it.{extra}"))
    }
}

/// Rewrites `[old]…` workbook qualifiers in a formula, keeping the rest of the text.
fn rename_book_in_formula(formula: &str, old: &str, new: &str) -> Option<String> {
    let expr = novaplot_expr::parse(formula).ok()?;
    let mut edits: Vec<(std::ops::Range<usize>, String)> = Vec::new();
    expr.walk(&mut |e: &Expr| {
        if let ExprKind::ColumnRef(r) = &e.kind
            && r.book.as_deref() == Some(old)
        {
            let mut r = r.clone();
            r.book = Some(new.to_owned());
            edits.push((
                e.span.start..e.span.end,
                Expr::new(ExprKind::ColumnRef(r), e.span).to_string(),
            ));
        }
    });
    if edits.is_empty() {
        return None;
    }
    edits.sort_by_key(|(r, _)| std::cmp::Reverse(r.start));
    let mut out = formula.to_owned();
    for (range, text) in edits {
        out.replace_range(range, &text);
    }
    Some(out)
}
