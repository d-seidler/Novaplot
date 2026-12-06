//! Estimate the union of allocations reachable through the retained roots. Non-shared
//! buffers belong to their containing allocation and are charged at capacity. Arc
//! allocations are identified by their data pointer only while all roots are borrowed.

use super::{History, MAX_STEPS, Project, Step, Workbook};
use crate::{HistoryActor, SharedVec};
use novaplot_core::{DocInfo, props::Value};
use novaplot_data::ops::Condition;
use novaplot_plot::{Graph, Layer, Plot};
use std::collections::HashSet;

fn buffer<T>(v: &Vec<T>) -> usize {
    size_of::<T>() * v.capacity()
}

fn strings(v: &Vec<String>) -> usize {
    buffer(v) + v.iter().map(String::capacity).sum::<usize>()
}

fn doc(info: &DocInfo) -> usize {
    info.folder.capacity()
        + buffer(&info.also)
        + info.also.iter().map(|p| p.folder.capacity()).sum::<usize>()
}

fn workbook(w: &Workbook, seen: &mut HashSet<usize>) -> usize {
    let mut bytes = w.name.capacity()
        + w.sheet.capacity()
        + doc(&w.doc)
        + buffer(&w.metadata)
        + buffer(&w.columns)
        + buffer(&w.view.filters)
        + w.view.sorted_by.as_ref().map_or(0, |s| s.column.capacity());
    for (k, v) in &w.metadata {
        bytes += k.capacity() + v.capacity();
    }
    for f in &w.view.filters {
        let mut value = |v: &novaplot_data::Value| match v {
            novaplot_data::Value::Text(s) | novaplot_data::Value::Category(s)
                if seen.insert(s.as_ptr() as usize) =>
            {
                s.len() + 2 * size_of::<usize>()
            }
            _ => 0,
        };
        bytes += f.column.capacity()
            + match &f.condition {
                Condition::TextContains { text, .. } | Condition::TextStartsWith { text, .. } => {
                    text.capacity()
                }
                Condition::Equals(v) | Condition::NotEquals(v) => value(v),
                Condition::InSet(v) => buffer(v) + v.iter().map(value).sum::<usize>(),
                _ => 0,
            };
    }
    for c in &w.columns {
        let m = &c.meta;
        bytes += c.storage_bytes(seen)
            + m.short_name.capacity()
            + m.long_name.capacity()
            + m.comments.capacity()
            + m.units.capacity()
            + m.timezone.as_ref().map_or(0, String::capacity)
            + m.formula.as_ref().map_or(0, String::capacity);
        for (k, v) in &m.user_params {
            bytes += size_of::<(String, String)>() + k.capacity() + v.capacity();
        }
    }
    bytes
}

fn graph(g: &Graph) -> usize {
    let mut bytes = doc(&g.doc)
        + g.name.capacity()
        + buffer(&g.annotations)
        + buffer(&g.shapes)
        + buffer(&g.layers);
    for label in std::iter::once(&g.title).chain(&g.annotations) {
        bytes += label.text.capacity() + label.font.family.capacity();
    }
    for shape in &g.shapes {
        bytes += shape.label.text.capacity() + shape.label.font.family.capacity();
    }
    bytes + g.layers.iter().map(layer).sum::<usize>()
}

fn layer(l: &Layer) -> usize {
    let mut bytes = l.name.capacity()
        + l.legend.font.family.capacity()
        + buffer(&l.references)
        + buffer(&l.plots)
        + l.plots.iter().map(plot).sum::<usize>();
    for r in &l.references {
        bytes += r.label.capacity() + r.font.family.capacity();
    }
    for a in [&l.axes.left, &l.axes.right, &l.axes.bottom, &l.axes.top] {
        bytes += a.labels.prefix.capacity()
            + a.labels.suffix.capacity()
            + a.labels.font.family.capacity()
            + a.title.text.capacity()
            + a.title.font.family.capacity()
            + a.custom_forward.capacity()
            + a.custom_inverse.capacity()
            + a.display_unit.capacity()
            + buffer(&a.breaks)
            + buffer(&a.labels.table);
        for t in &a.labels.table {
            bytes += t.book.capacity()
                + t.column.capacity()
                + t.title.capacity()
                + t.font.family.capacity();
        }
    }
    for a in [&l.three_d.x, &l.three_d.y, &l.three_d.z] {
        bytes += a.title.capacity() + a.font.family.capacity() + a.title_font.family.capacity();
    }
    for a in [&l.ternary.x, &l.ternary.y, &l.ternary.z] {
        bytes += a.title.capacity() + a.font.family.capacity() + a.title_font.family.capacity();
    }
    let p = &l.polar;
    bytes
        + p.angle.title.text.capacity()
        + p.angle.title.font.family.capacity()
        + p.angle.font.family.capacity()
        + p.radial.title.text.capacity()
        + p.radial.title.font.family.capacity()
        + p.radial.font.family.capacity()
        + l.radar.font.family.capacity()
        + l.radar.value_font.family.capacity()
        + l.smith.values.capacity()
        + l.smith.font.family.capacity()
}

fn plot(p: &Plot) -> usize {
    [
        &p.name,
        &p.source,
        &p.x_source,
        &p.x_column,
        &p.y_column,
        &p.z_column,
        &p.open_column,
        &p.high_column,
        &p.low_column,
        &p.u_column,
        &p.v_column,
        &p.errors.source,
        &p.errors.y_column,
        &p.errors.y_minus_column,
        &p.errors.x_column,
        &p.labels.source,
        &p.labels.column,
        &p.labels.font.family,
        &p.modifiers.color_column,
        &p.modifiers.size_column,
        &p.modifiers.color_bar.title,
        &p.modifiers.color_bar.font.family,
        &p.contour.level_list,
        &p.contour.label_font.family,
        &p.image.file,
        &p.windrose.speed_bins,
        &p.windrose.font.family,
        &p.pie.explode,
        &p.pie.other_label,
        &p.pie.font.family,
        &p.chart.label_font.family,
    ]
    .into_iter()
    .map(String::capacity)
    .sum()
}

fn json(v: &serde_json::Value) -> usize {
    use serde_json::Value::*;
    match v {
        String(s) => s.capacity(),
        Array(a) => buffer(a) + a.iter().map(json).sum::<usize>(),
        Object(o) => o
            .iter()
            .map(|(k, v)| size_of_val(k) + size_of_val(v) + k.capacity() + json(v))
            .sum(),
        _ => 0,
    }
}

fn shared<T>(seen: &mut HashSet<usize>, v: &SharedVec<T>, heap: impl Fn(&T) -> usize) -> usize {
    let vec: &Vec<T> = v;
    if seen.insert(std::ptr::from_ref(vec) as usize) {
        2 * size_of::<usize>()
            + size_of_val(vec)
            + buffer(vec)
            + vec.iter().map(heap).sum::<usize>()
    } else {
        0
    }
}

fn project(p: &Project, seen: &mut HashSet<usize>, include_books: bool) -> usize {
    let books = if include_books {
        p.workbooks.storage_bytes(seen, workbook)
    } else {
        0
    };
    books
        + p.name.capacity()
        + p.graphs.storage_bytes(seen, |g, _| graph(g))
        + p.notes.storage_bytes(seen, |n, _| {
            doc(&n.doc) + n.name.capacity() + n.text.capacity()
        })
        + shared(seen, &p.kept_folders, String::capacity)
        + shared(seen, &p.groupings, |g| {
            g.sheet.capacity() + g.column.capacity() + strings(&g.ys)
        })
        + shared(seen, &p.user_functions, |f| {
            f.id.capacity()
                + f.name.capacity()
                + f.formula.capacity()
                + f.description.capacity()
                + buffer(&f.params)
                + f.params
                    .iter()
                    .map(|p| p.name.capacity() + p.description.capacity())
                    .sum::<usize>()
        })
        + shared(seen, &p.operations, |r| {
            r.op.capacity()
                + json(&r.options)
                + strings(&r.inputs.columns)
                + r.inputs.x.as_ref().map_or(0, String::capacity)
                + strings(&r.outputs)
                + buffer(&r.output_sheets)
        })
        + shared(seen, &p.styles, |s| {
            s.name.capacity()
                + buffer(&s.entries)
                + s.entries
                    .iter()
                    .map(|e| {
                        strings(&e.path.0)
                            + e.type_name.capacity()
                            + e.key.capacity()
                            + match &e.value {
                                Value::Text(s) | Value::Choice(s) => s.capacity(),
                                _ => 0,
                            }
                    })
                    .sum::<usize>()
        })
}

fn actor_bytes(a: &HistoryActor) -> usize {
    match a {
        HistoryActor::Job { initiator, .. } => size_of::<HistoryActor>() + actor_bytes(initiator),
        _ => 0,
    }
}

fn step_bytes(s: &Step) -> usize {
    let e = &s.entry;
    size_of::<Step>()
        + s.fit.as_ref().map_or(0, |edit| edit.heap_bytes())
        + e.label.capacity()
        + actor_bytes(&e.actor)
        + e.job_folder.as_ref().map_or(0, String::capacity)
        + buffer(&e.documents)
        + e.documents.iter().map(|d| d.name.capacity()).sum::<usize>()
        + buffer(&s.opposite_defaults)
        + s.opposite_defaults
            .iter()
            .map(|d| d.folder.capacity())
            .sum::<usize>()
        + s.view.as_ref().map_or(0, |(_, path, also)| {
            strings(&path.0) + buffer(also) + also.iter().map(|p| strings(&p.0)).sum::<usize>()
        })
}

impl History {
    /// Walks each shared allocation once. The protected transition goes first, then redo
    /// nearest first, then undo nearest first, so the first rejected step and everything
    /// after it can be dropped. No addresses outlive this observation.
    fn retained(&self, live: &Project, protect_undo: bool, limit: usize) -> (usize, usize, usize) {
        let mut seen = HashSet::new();
        // A graph-only timeline need not visit a single cell, even for text sheets.
        let books = self
            .undo
            .iter()
            .chain(&self.redo)
            .filter_map(|s| s.project.as_ref())
            .any(|p| !p.workbooks.shares_storage(&live.workbooks));
        project(live, &mut seen, books);
        let mut past = self.undo.iter().rev();
        let mut future = self.redo.iter().rev();
        let first = if protect_undo {
            past.next()
        } else {
            future.next()
        };
        let ordered = first
            .map(|s| (protect_undo, s))
            .into_iter()
            .chain(future.map(|s| (false, s)))
            .chain(past.map(|s| (true, s)));
        let (mut undo, mut redo, mut bytes) = (0, 0, 0);
        for (is_undo, step) in ordered {
            let total = bytes
                + step_bytes(step)
                + step
                    .project
                    .as_ref()
                    .map_or(0, |p| project(p, &mut seen, books));
            if undo + redo > 0 && (total > limit || undo + redo >= MAX_STEPS) {
                break;
            }
            if is_undo {
                undo += 1;
            } else {
                redo += 1;
            }
            bytes = total;
        }
        (undo, redo, bytes)
    }

    pub(super) fn reconcile(&mut self, live: &Project, protect_undo: bool) {
        let (undo, redo, bytes) = self.retained(live, protect_undo, self.memory_limit);
        self.trimmed += self.undo.len() - undo + self.redo.len() - redo;
        self.undo.drain(..self.undo.len() - undo);
        self.redo.drain(..self.redo.len() - redo);
        // Release spare stack slots before charging their capacity to the budget. This
        // also releases the old stack buffer after a divergent edit clears redo.
        if bytes + self.spare_stack_bytes() > self.memory_limit {
            self.undo.shrink_to_fit();
            self.redo.shrink_to_fit();
        }
        self.retained_bytes = bytes + self.spare_stack_bytes();
    }

    fn spare_stack_bytes(&self) -> usize {
        size_of::<Step>()
            * (self.undo.capacity() - self.undo.len() + self.redo.capacity() - self.redo.len())
    }

    /// Estimated bytes held by both stacks beyond the supplied live root.
    pub fn memory_estimate(&self, current: &Project) -> usize {
        self.retained(current, true, usize::MAX).2 + self.spare_stack_bytes()
    }
}
