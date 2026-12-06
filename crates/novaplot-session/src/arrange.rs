//! Rearranging by drag and drop: adding columns to a layer, changing a layer's X column,
//! moving or copying plots, reordering columns, layers, workbooks and graphs, and moving
//! cell blocks. Each operation is one undo step.
//!
//! Positions (`to`, `to_index`) are always the index the moved item has *afterwards*.

use std::ops::Range;

use novaplot_core::props::ObjectPath;
use novaplot_data::Value;
use novaplot_plot::{NewLayer, PlotKind, PlotRole};

use crate::formulas::ColKey;
use crate::{OpResult, PlotRequest, PlotSelection, PlotTarget, Session};

/// New index of item `i` after the item at `from` was moved to `to` in the same list.
pub fn moved_index(i: usize, from: usize, to: usize) -> usize {
    if i == from {
        to
    } else if from < to && (from + 1..=to).contains(&i) {
        i - 1
    } else if to < from && (to..from).contains(&i) {
        i + 1
    } else {
        i
    }
}

fn check_move(len: usize, from: usize, to: usize, what: &str) -> OpResult<()> {
    if from >= len || to >= len {
        return Err(format!(
            "Cannot move {what} {from} to position {to}: there are {len}."
        ));
    }
    Ok(())
}

impl Session {
    /// Plots columns `ys` of workbook `book` in layer `layer` of graph `graph`, each against
    /// its designated X column (the nearest X column to its left, as in
    /// [`plot_columns`](Self::plot_columns)). The X column itself is skipped. The last new plot
    /// is selected.
    pub fn add_columns_to_layer(
        &mut self,
        graph: usize,
        layer: usize,
        book: usize,
        ys: &[usize],
    ) -> OpResult {
        self.add_plots(graph, layer, book, None, ys, PlotKind::default())
    }

    /// Plots columns `ys` of workbook `book` as `kind` in layer `layer` of graph `graph`,
    /// against column `x` (or, if `None`, each against its designated X as in
    /// [`add_columns_to_layer`](Self::add_columns_to_layer)). The X column itself is skipped.
    /// The last new plot is selected. One undo step; a wrapper of
    /// [`plot_selection`](Self::plot_selection).
    pub fn add_plots(
        &mut self,
        graph: usize,
        layer: usize,
        book: usize,
        x: Option<usize>,
        ys: &[usize],
        kind: PlotKind,
    ) -> OpResult {
        self.workbook(book)?;
        self.plot_selection(
            &[PlotSelection::with_x(book, x, ys)],
            &PlotRequest::new(kind, PlotTarget::Layer { graph, layer }),
        )
        .map(|p| p.message)
    }

    /// Sets the X column of every plot in layer `layer` of graph `graph` that shows data of
    /// workbook `book` to column `x` (dropping a column onto the bottom axis).
    pub fn set_layer_x(&mut self, graph: usize, layer: usize, book: usize, x: usize) -> OpResult {
        let wb = self.workbook(book)?;
        let col = wb.columns.get(x).ok_or_else(|| {
            format!(
                "Workbook {} has no column {}.",
                wb.name,
                x.saturating_add(1)
            )
        })?;
        let (book_name, x_name) = (wb.name.clone(), col.meta.short_name.clone());
        let g = self.graph(graph)?;
        let l = g
            .layers
            .get(layer)
            .ok_or_else(|| format!("Graph {} has no layer {layer}.", g.name))?;
        let n = l.plots.iter().filter(|p| p.source == book_name).count();
        if n == 0 {
            return Err(format!(
                "Layer {} of {} shows no data of {book_name}.",
                layer + 1,
                g.name
            ));
        }
        self.transact("Set X column", None, |s| {
            for p in &mut s.project.graphs[graph].layers[layer].plots {
                if p.source == book_name {
                    p.set_data(PlotRole::X, &book_name, &x_name);
                }
            }
            Ok(format!("{n} plot(s) now use {x_name} as X."))
        })
    }

    /// Plots columns `ys` of workbook `book` on a new right Y axis of layer `host` of graph
    /// `graph` (a new layer on its area, as a double-Y graph has), each against its
    /// designated X. One undo step, "Plot C on a right Y axis"; selects the last new plot.
    pub fn plot_on_right_y(
        &mut self,
        graph: usize,
        host: usize,
        book: usize,
        ys: &[usize],
    ) -> OpResult {
        let names = self.column_names(book, ys)?;
        let label = format!("Plot {names} on a right Y axis");
        self.group(&label, |s| {
            s.plot_selection(
                &[PlotSelection::designated(book, ys)],
                &PlotRequest::new(PlotKind::default(), PlotTarget::NewRightY { graph, host }),
            )
            .map(|p| p.message)
        })
    }

    /// Plots columns `ys` of workbook `book` in layer `layer` of graph `graph` (as
    /// [`add_columns_to_layer`](Self::add_columns_to_layer)) and puts the new plots, in
    /// order, at index `at` of the layer, so their legend entries appear there. One undo
    /// step; selects the last new plot.
    pub fn insert_columns_in_layer(
        &mut self,
        graph: usize,
        layer: usize,
        book: usize,
        ys: &[usize],
        at: usize,
    ) -> OpResult {
        let names = self.column_names(book, ys)?;
        let label = format!("Plot {names}");
        self.group(&label, |s| {
            let placed = s.plot_selection(
                &[PlotSelection::designated(book, ys)],
                &PlotRequest::new(PlotKind::default(), PlotTarget::Layer { graph, layer }),
            )?;
            let len = s.project.graphs[graph].layers[layer].plots.len();
            let first = placed.plots.first().map_or(len, |p| p.1);
            let at = at.min(first);
            let n = len - first;
            if at < first {
                s.transact("Move plots", None, |s| {
                    let plots = &mut s.project.graphs[graph].layers[layer].plots;
                    plots[at..].rotate_right(n);
                    Ok(())
                })?;
            }
            s.select(
                graph,
                ObjectPath::parse(&format!("layer:{layer}/plot:{}", at + n.max(1) - 1)),
            )?;
            Ok(placed.message)
        })
    }

    /// Uses column `col` of workbook `book` as the error `role` ([`PlotRole::YError`] or
    /// [`PlotRole::XError`]) of plot `plot` in layer `layer` of graph `graph` (dropping a
    /// column onto a curve). The column's role in the sheet is not changed. One undo step.
    pub fn set_plot_error(
        &mut self,
        (graph, layer, plot): (usize, usize, usize),
        book: usize,
        col: usize,
        role: PlotRole,
    ) -> OpResult {
        let what = match role {
            PlotRole::YError => "Y error",
            PlotRole::XError => "X error",
            _ => return Err("Only a Y or X error column can be set this way.".into()),
        };
        self.set_plot_column((graph, layer, plot), book, col, role, what)
    }

    /// Uses column `col` of workbook `book` as the Y of plot `plot` in layer `layer` of
    /// graph `graph` instead of its current Y column; X, style and errors stay. One undo
    /// step.
    pub fn replace_plot_y(
        &mut self,
        (graph, layer, plot): (usize, usize, usize),
        book: usize,
        col: usize,
    ) -> OpResult {
        self.set_plot_column((graph, layer, plot), book, col, PlotRole::Y, "Y")
    }

    /// [`set_plot_error`](Self::set_plot_error) and [`replace_plot_y`](Self::replace_plot_y):
    /// one undo step "Use C as <what> of <plot>".
    fn set_plot_column(
        &mut self,
        (graph, layer, plot): (usize, usize, usize),
        book: usize,
        col: usize,
        role: PlotRole,
        what: &str,
    ) -> OpResult {
        let wb = self.workbook(book)?;
        let column = wb
            .columns
            .get(col)
            .ok_or_else(|| {
                format!(
                    "Workbook {} has no column {}.",
                    wb.name,
                    col.saturating_add(1)
                )
            })?
            .meta
            .short_name
            .clone();
        let book_name = wb.name.clone();
        let name = self
            .plot_ref(graph, layer, plot)?
            .display_name(&self.project);
        let label = format!("Use {column} as {what} of {name}");
        let msg = format!("Plot {name} now uses {book_name}!{column} as {what}.");
        self.transact(&label, None, |s| {
            s.project.graphs[graph].layers[layer].plots[plot].set_data(role, &book_name, &column);
            Ok(msg)
        })
    }

    /// "B, C": the short names of columns `cols` of workbook `book`, for undo labels.
    fn column_names(&self, book: usize, cols: &[usize]) -> OpResult<String> {
        let wb = self.workbook(book)?;
        Ok(cols
            .iter()
            .filter_map(|&c| wb.columns.get(c))
            .map(|c| c.meta.short_name.as_str())
            .collect::<Vec<_>>()
            .join(", "))
    }

    /// Moves (or, with `copy`, copies) plot `plot` of layer `layer` in graph `graph` to layer
    /// `to_layer` of graph `to_graph`, at position `to_index` (`None` = at the end). The plot
    /// keeps its style. Within one layer this reorders the legend. Returns the plot's new
    /// path in `to_graph` and selects it there.
    #[allow(clippy::too_many_arguments)]
    pub fn move_plot(
        &mut self,
        graph: usize,
        layer: usize,
        plot: usize,
        to_graph: usize,
        to_layer: usize,
        to_index: Option<usize>,
        copy: bool,
    ) -> OpResult<ObjectPath> {
        let g = self.graph(graph)?;
        let p = g
            .layers
            .get(layer)
            .and_then(|l| l.plots.get(plot))
            .ok_or_else(|| format!("Graph {} has no plot {plot} in layer {layer}.", g.name))?
            .clone();
        let tg = self.graph(to_graph)?;
        let target_len = tg
            .layers
            .get(to_layer)
            .ok_or_else(|| format!("Graph {} has no layer {to_layer}.", tg.name))?
            .plots
            .len();
        let same = graph == to_graph && layer == to_layer;
        let max = if same && !copy {
            target_len - 1
        } else {
            target_len
        };
        let index = to_index.unwrap_or(max);
        if index > max {
            return Err(format!("Position {index} is outside the layer (0–{max})."));
        }
        let label = if copy { "Copy plot" } else { "Move plot" };
        let path = ObjectPath::parse(&format!("layer:{to_layer}/plot:{index}"));
        self.transact(label, None, |s| {
            if !copy {
                s.project.graphs[graph].layers[layer].plots.remove(plot);
            }
            s.project.graphs[to_graph].layers[to_layer]
                .plots
                .insert(index, p);
            Ok(())
        })?;
        self.select(to_graph, path.clone())?;
        Ok(path)
    }

    /// Copies plot `plot` of layer `layer` in graph `graph` (data and style) to the plot
    /// clipboard of the session, for [`paste_plot`](Self::paste_plot). The same data may be
    /// plotted any number of times.
    pub fn copy_plot(&mut self, graph: usize, layer: usize, plot: usize) -> OpResult {
        let p = self.plot_ref(graph, layer, plot)?.clone();
        let msg = format!(
            "Copied plot {}. Select a layer or plot and paste it (Ctrl/⌘+V in the project panel).",
            p.display_name(&self.project)
        );
        self.plot_clipboard = Some(p);
        Ok(msg)
    }

    /// Inserts a copy of the plot on the plot clipboard into layer `layer` of graph `graph`
    /// at position `index` (`None` = at the end), keeping its style. One undo step; selects
    /// the new plot and returns its path.
    pub fn paste_plot(
        &mut self,
        graph: usize,
        layer: usize,
        index: Option<usize>,
    ) -> OpResult<ObjectPath> {
        let p = self
            .plot_clipboard
            .clone()
            .ok_or("Copy a plot first (Copy plot).")?;
        // The data may have been deleted, or renamed and the rename undone, since the copy.
        let missing = crate::integrity::missing_data(&self.project, &p);
        if !missing.is_empty() {
            return Err(format!(
                "The copied plot's data no longer exists ({}). Copy the plot again.",
                missing.join(", ")
            ));
        }
        let g = self.graph(graph)?;
        let len = g
            .layers
            .get(layer)
            .ok_or_else(|| format!("Graph {} has no layer {layer}.", g.name))?
            .plots
            .len();
        let index = index.unwrap_or(len);
        if index > len {
            return Err(format!("Position {index} is outside the layer (0–{len})."));
        }
        let path = ObjectPath::parse(&format!("layer:{layer}/plot:{index}"));
        self.transact("Paste plot", None, |s| {
            s.project.graphs[graph].layers[layer].plots.insert(index, p);
            Ok(())
        })?;
        self.select(graph, path.clone())?;
        Ok(path)
    }

    /// Adds an inset to the plot area of layer `layer` in graph `graph` showing a copy of
    /// plot `plot` of that layer (e.g. to zoom into a detail of the same curve). One undo
    /// step; selects the new layer and returns its index.
    pub fn add_inset_with_plot(
        &mut self,
        graph: usize,
        layer: usize,
        plot: usize,
    ) -> OpResult<usize> {
        let p = self.plot_ref(graph, layer, plot)?.clone();
        let host = crate::layers::area_host(&self.project.graphs[graph], layer);
        self.activate_graph(graph);
        self.transact("Add inset with plot", None, |s| {
            let g = &mut s.project.graphs[graph];
            let i = g
                .add_layer(NewLayer::Inset { host })
                .ok_or("Invalid layer.")?;
            g.layers[i].plots.push(p);
            s.selection = ObjectPath::parse(&format!("layer:{i}"));
            Ok(i)
        })
    }

    /// Moves columns `cols` of workbook `book` so that the first of them is at position `to`
    /// afterwards; they keep their relative order. Formulas and plots refer to columns by
    /// short name, so they are unaffected.
    pub fn move_columns(&mut self, book: usize, cols: &[usize], to: usize) -> OpResult {
        let wb = self.workbook(book)?;
        let n = wb.columns.len();
        let mut cols = cols.to_vec();
        cols.sort_unstable();
        cols.dedup();
        if cols.is_empty() {
            return Err("Select the columns to move.".into());
        }
        if cols.iter().any(|&c| c >= n) || to.saturating_add(cols.len()) > n {
            return Err(format!(
                "Cannot move {} column(s) of {} to position {}.",
                cols.len(),
                wb.name,
                to.saturating_add(1)
            ));
        }
        let names: Vec<String> = cols
            .iter()
            .map(|&c| wb.columns[c].meta.short_name.clone())
            .collect();
        self.transact("Move columns", None, |s| {
            let columns = &mut s.project.workbooks[book].columns;
            let mut moved = Vec::with_capacity(cols.len());
            for &c in cols.iter().rev() {
                moved.push(columns.remove(c));
            }
            moved.reverse();
            columns.splice(to..to, moved);
            Ok(format!(
                "Moved column(s) {} to position {}.",
                names.join(", "),
                to + 1
            ))
        })
    }

    /// Exchanges the cells of two grid panels, moving their insets and keeping generated
    /// panel labels in reading order. Layer indices and axis links stay with the data.
    pub fn swap_layer_areas(&mut self, graph: usize, from: usize, to: usize) -> OpResult {
        self.graph(graph)?;
        self.transact("Swap panels", None, |s| {
            if !s.project.graphs[graph].swap_panel_cells(from, to) {
                return Err("Choose two different panels in a grid.".into());
            }
            Ok(format!("Swapped panels {} and {}.", from + 1, to + 1))
        })
    }

    /// The two grid panels selected for the Swap panels command.
    pub fn selected_panel_pair(&self) -> Option<(usize, usize, usize)> {
        let graph = self.active_graph?;
        let selected = self.selected();
        let [a, b] = selected.as_slice() else {
            return None;
        };
        let index = |p: &ObjectPath| match p.0.as_slice() {
            [seg] => seg.strip_prefix("layer:")?.parse::<usize>().ok(),
            _ => None,
        };
        let (a, b) = (index(a)?, index(b)?);
        let grid = self.project.graphs.get(graph)?.panel_grid()?;
        (a != b && grid.contains(&a) && grid.contains(&b)).then_some((graph, a, b))
    }

    /// Moves layer `from` of graph `graph` to position `to` (drawing order). The selection
    /// follows the layers.
    pub fn move_layer(&mut self, graph: usize, from: usize, to: usize) -> OpResult {
        let g = self.graph(graph)?;
        check_move(g.layers.len(), from, to, "layer")?;
        let msg = format!("Moved layer {} to position {}.", from + 1, to + 1);
        let selection = (self.active_graph == Some(graph)).then(|| self.selected());
        self.transact("Move layer", None, |s| {
            let g = &mut s.project.graphs[graph];
            let l = g.layers.remove(from);
            g.layers.insert(to, l);
            g.remap_layer_links(|i| Some(moved_index(i, from, to)));
            Ok(())
        })?;
        if let Some(mut paths) = selection {
            for path in &mut paths {
                if let Some(first) = path.0.first_mut()
                    && let Some(i) = first.strip_prefix("layer:").and_then(|i| i.parse().ok())
                {
                    *first = format!("layer:{}", moved_index(i, from, to));
                }
            }
            self.select_all(graph, paths)?;
        }
        Ok(msg)
    }

    /// Moves workbook `from` to position `to` in the project. Plots refer to workbooks by
    /// name, so they are unaffected; the active workbook follows.
    pub fn move_workbook(&mut self, from: usize, to: usize) -> OpResult {
        check_move(self.project.workbooks.len(), from, to, "workbook")?;
        let name = self.project.workbooks[from].name.clone();
        self.transact("Move workbook", None, |s| {
            let w = s.project.workbooks.remove(from);
            s.project.workbooks.insert(to, w);
            s.active_book = s.active_book.map(|b| moved_index(b, from, to));
            Ok(format!("Moved workbook {name} to position {}.", to + 1))
        })
    }

    /// Moves graph `from` to position `to` in the project; the active graph follows.
    pub fn move_graph(&mut self, from: usize, to: usize) -> OpResult {
        check_move(self.project.graphs.len(), from, to, "graph")?;
        let name = self.project.graphs[from].name.clone();
        self.transact("Move graph", None, |s| {
            let g = s.project.graphs.remove(from);
            s.project.graphs.insert(to, g);
            s.active_graph = s.active_graph.map(|g| moved_index(g, from, to));
            Ok(format!("Moved graph {name} to position {}.", to + 1))
        })
    }

    /// Moves (or, with `copy`, copies) the data cells in columns `cols` and rows `rows` of
    /// workbook `book` so that the block's top-left cell lands at column `to_col`, row
    /// `to_row`. Cells left behind become empty when moving. Formula columns cannot be
    /// targets (their values are computed), nor sources of a move. Writing below the last row
    /// extends the columns; the target columns must exist.
    #[allow(clippy::too_many_arguments)]
    pub fn move_cells(
        &mut self,
        book: usize,
        cols: Range<usize>,
        rows: Range<usize>,
        to_col: usize,
        to_row: usize,
        copy: bool,
    ) -> OpResult {
        let wb = self.workbook(book)?;
        let name = wb.name.clone();
        if cols.is_empty() || rows.is_empty() {
            return Err("Select the cells to move.".into());
        }
        let width = cols.len();
        if cols.end > wb.columns.len() || to_col.saturating_add(width) > wb.columns.len() {
            return Err(format!(
                "The block does not fit: {name} has {} columns.",
                wb.columns.len()
            ));
        }
        if to_row.saturating_add(rows.len()) > crate::MAX_ROWS {
            return Err(format!(
                "The block does not fit: the last possible row is {}.",
                crate::MAX_ROWS
            ));
        }
        let formula = |c: usize| wb.columns[c].meta.formula.is_some();
        if let Some(c) = (to_col..to_col + width).find(|&c| formula(c)) {
            return Err(format!(
                "Column {} is computed by a formula; cells cannot be dropped there.",
                wb.columns[c].meta.short_name
            ));
        }
        if !copy && let Some(c) = cols.clone().find(|&c| formula(c)) {
            return Err(format!(
                "Column {} is computed by a formula; copy its cells instead (Alt/Option).",
                wb.columns[c].meta.short_name
            ));
        }
        // Only the rows that exist; the cells below them are empty.
        let block: Vec<Vec<Value>> = cols
            .clone()
            .map(|c| {
                let col = &wb.columns[c];
                (rows.start..rows.end.min(col.len()))
                    .map(|r| col.get(r).unwrap_or(Value::Missing))
                    .collect()
            })
            .collect();
        let height = rows.len();
        let n = width.saturating_mul(height);
        let label = if copy { "Copy cells" } else { "Move cells" };
        self.transact(label, None, |s| {
            let mut changed: Vec<ColKey> = Vec::new();
            let mut touch = |s: &Session, c: usize| {
                let key = ColKey::new(&name, &s.project.workbooks[book].columns[c].meta.short_name);
                if !changed.contains(&key) {
                    changed.push(key);
                }
            };
            if !copy {
                for c in cols.clone() {
                    let col = &mut s.project.workbooks[book].columns[c];
                    for r in rows.start..rows.end.min(col.len()) {
                        col.set(r, Value::Missing).map_err(|e| e.to_string())?;
                    }
                    touch(s, c);
                }
            }
            for (j, values) in block.into_iter().enumerate() {
                let c = to_col + j;
                let col = &mut s.project.workbooks[book].columns[c];
                // Up to the last non-empty value; empty cells only clear existing rows.
                let filled = values
                    .iter()
                    .rposition(|v| !v.is_missing())
                    .map_or(0, |i| i + 1);
                if to_row + filled > col.len() {
                    col.resize(to_row + filled);
                }
                let mut values = values.into_iter();
                for r in to_row..(to_row + height).min(col.len()) {
                    let v = values.next().unwrap_or(Value::Missing);
                    col.set(r, v.clone()).map_err(|e| {
                        format!(
                            "Cannot put {v} into column {} row {}: {e}.",
                            col.meta.short_name,
                            r + 1
                        )
                    })?;
                }
                touch(s, c);
            }
            let r = s.recalc_changed(&changed);
            let mut msg = format!(
                "{} {n} cell(s) in {name}.",
                if copy { "Copied" } else { "Moved" }
            );
            if let Some(sum) = r.summary() {
                msg.push(' ');
                msg.push_str(&sum);
            }
            Ok(msg)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::moved_index;

    #[test]
    fn indices_follow_a_move() {
        // [a b c d], move b (1) to 3 → [a c d b]
        let new: Vec<usize> = (0..4).map(|i| moved_index(i, 1, 3)).collect();
        assert_eq!(new, [0, 3, 1, 2]);
        // move d (3) to 0 → [d a b c]
        let new: Vec<usize> = (0..4).map(|i| moved_index(i, 3, 0)).collect();
        assert_eq!(new, [1, 2, 3, 0]);
        assert_eq!(moved_index(2, 2, 2), 2);
    }

    use crate::{Project, Session};
    use novaplot_plot::PlotRole;

    fn ys(s: &Session, layer: usize) -> Vec<String> {
        s.project.graphs[0].layers[layer]
            .plots
            .iter()
            .map(|p| p.y_column.clone())
            .collect()
    }

    /// SI-08: a right Y axis, a legend place, an error column and a replaced Y, each one
    /// undo step with a label that says what happened.
    #[test]
    fn column_drop_operations_are_one_named_step_each() {
        let mut s = Session::new(Project::demo());
        let before = s.project.clone();
        let n = ys(&s, 0).len();
        s.plot_on_right_y(0, 0, 0, &[3]).unwrap();
        assert_eq!(s.project.graphs[0].layers.len(), 2);
        assert_eq!(ys(&s, 1), ["D"]);
        assert_eq!(s.history.undo_label(), Some("Plot D on a right Y axis"));
        s.execute("edit.undo").unwrap();
        assert_eq!(s.project, before);

        s.insert_columns_in_layer(0, 0, 0, &[3, 2], 1).unwrap();
        let now = ys(&s, 0);
        assert_eq!(now.len(), n + 2);
        assert_eq!(now[1..3], ["D", "C"]);
        assert_eq!(s.selection.to_string(), "layer:0/plot:2");
        assert_eq!(s.history.undo_label(), Some("Plot D, C"));
        s.execute("edit.undo").unwrap();
        assert_eq!(s.project, before);

        s.set_plot_error((0, 0, 0), 0, 3, PlotRole::YError).unwrap();
        assert_eq!(s.project.graphs[0].layers[0].plots[0].errors.y_column, "D");
        assert!(
            s.history
                .undo_label()
                .unwrap()
                .starts_with("Use D as Y error")
        );
        assert!(s.set_plot_error((0, 0, 0), 0, 3, PlotRole::Label).is_err());
        s.replace_plot_y((0, 0, 1), 0, 3).unwrap();
        assert_eq!(ys(&s, 0)[1], "D");
        assert!(s.replace_plot_y((0, 0, 9), 0, 3).is_err());
        assert!(s.replace_plot_y((0, 0, 1), 0, 99).is_err());
    }
}
