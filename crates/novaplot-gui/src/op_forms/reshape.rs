//! The form of reshaping a sheet (`reshape`): the operation, then its columns picked from the
//! sheet (and the other sheet of a merge) instead of typed as names, then the generated
//! options the operation uses. Also the guesses a Data menu command starts with.

use egui::Ui;
use novaplot_core::props::TypeSchema;
use novaplot_data::ColumnRole;
use novaplot_session::operations::{Inputs, Operation, ReshapeKind, operation};
use novaplot_session::{Project, Workbook};
use serde_json::Value as Json;

use crate::commands::Cmd;
use crate::op_host::{OpForm, options_form};

/// Options of `reshape` that name columns (or the other sheet); the form shows pickers for them.
const COLUMN_KEYS: [&str; 11] = [
    "id_columns",
    "variable",
    "value",
    "header",
    "row_key",
    "col_key",
    "right",
    "left_key",
    "right_key",
    "x",
    "key_columns",
];

/// Form of `reshape`.
pub struct ReshapeForm;

/// The reshape a Data menu command opens.
pub fn kind_of(cmd: Cmd) -> Option<ReshapeKind> {
    Some(match cmd {
        Cmd::StackColumns => ReshapeKind::Stack,
        Cmd::UnstackColumns => ReshapeKind::Unstack,
        Cmd::Transpose => ReshapeKind::Transpose,
        Cmd::PivotTable => ReshapeKind::Pivot,
        Cmd::MergeSheets => ReshapeKind::Merge,
        Cmd::ReduceRows => ReshapeKind::ReduceRows,
        Cmd::RemoveDuplicates => ReshapeKind::RemoveDuplicates,
        _ => return None,
    })
}

/// Whether column `c` of `wb` holds numbers.
fn is_numeric(wb: &Workbook, c: usize) -> bool {
    wb.columns
        .get(c)
        .is_some_and(|c| c.analysis_values().iter().any(|v| v.is_finite()))
}

/// The short names of columns `cols` of `wb`, separated by commas.
fn list(wb: &Workbook, cols: impl IntoIterator<Item = usize>) -> String {
    cols.into_iter()
        .filter_map(|c| wb.columns.get(c).map(|c| c.meta.short_name.as_str()))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Sets `kind` in `options` and guesses its columns from sheet `book` with the selected
/// columns `selected`: text columns as keys, numbers as values, the selection as the stacked
/// columns (stack), the key (merge) or the key columns (remove duplicates).
pub fn preset(
    project: &Project,
    book: usize,
    kind: ReshapeKind,
    selected: &[usize],
    options: &mut Json,
) {
    let (Some(wb), Some(map)) = (project.workbooks.get(book), options.as_object_mut()) else {
        return;
    };
    let n = wb.columns.len();
    let last = n.saturating_sub(1);
    let text: Vec<usize> = (0..n).filter(|&c| !is_numeric(wb, c)).collect();
    let numeric: Vec<usize> = (0..n).filter(|&c| is_numeric(wb, c)).collect();
    let named = |name: &str| wb.columns.iter().position(|c| c.meta.short_name == name);
    let one = |c: usize| list(wb, [c]);
    let mut set = |k: &str, v: String| {
        map.insert(k.into(), Json::String(v));
    };
    set("kind", kind.key().into());
    match kind {
        ReshapeKind::Stack => {
            // Selected columns are stacked; the others are ids. Without a selection, the
            // first column is the id.
            let ids: Vec<usize> = if selected.is_empty() {
                (n > 1).then_some(0).into_iter().collect()
            } else {
                (0..n).filter(|c| !selected.contains(c)).collect()
            };
            set("id_columns", list(wb, ids));
        }
        ReshapeKind::Unstack => {
            let variable = named("variable").or(text.last().copied()).unwrap_or(0);
            let value = named("value").or(numeric.last().copied()).unwrap_or(last);
            let ids = (0..n).filter(|&c| c != variable && c != value);
            set("id_columns", list(wb, ids));
            set("variable", one(variable));
            set("value", one(value));
        }
        ReshapeKind::Transpose => {
            set("header", text.first().map_or(String::new(), |&c| one(c)));
        }
        ReshapeKind::Pivot => {
            let key = text.first().copied().unwrap_or(0);
            let col_key = text.get(1).copied().unwrap_or((key + 1).min(last));
            let value = numeric
                .iter()
                .copied()
                .find(|&c| c != key && c != col_key)
                .unwrap_or(last);
            set("row_key", one(key));
            set("col_key", one(col_key));
            set("value", one(value));
        }
        ReshapeKind::Merge => {
            let key = selected.first().copied().unwrap_or(0).min(last);
            let right = (0..project.workbooks.len()).find(|&b| b != book);
            set("left_key", one(key));
            set(
                "right",
                right.map_or(String::new(), |r| project.workbooks[r].name.clone()),
            );
            set(
                "right_key",
                right.map_or(String::new(), |r| {
                    same_key(&project.workbooks[r], &one(key))
                }),
            );
        }
        ReshapeKind::ReduceRows => {
            let x = wb.columns.iter().position(|c| c.meta.role == ColumnRole::X);
            set("x", one(x.unwrap_or(0)));
        }
        ReshapeKind::RemoveDuplicates => {
            set("key_columns", list(wb, selected.iter().copied()));
        }
    }
}

/// The key column of `right` for the key `key` of the other sheet: the column of the same
/// name, else its first column.
fn same_key(right: &Workbook, key: &str) -> String {
    right
        .columns
        .iter()
        .find(|c| c.meta.short_name == key)
        .or(right.columns.first())
        .map_or(String::new(), |c| c.meta.short_name.clone())
}

/// Text of option `key`.
fn text(options: &Json, key: &str) -> String {
    options
        .get(key)
        .and_then(Json::as_str)
        .unwrap_or_default()
        .to_owned()
}

/// Names of the column `short` of `wb` as the pane shows them.
fn column_name(wb: &Workbook, short: &str) -> String {
    wb.column(short).map_or(short.to_owned(), |c| {
        format!("{} ({})", c.meta.display_name(), c.meta.short_name)
    })
}

/// A choice of a column of `wb` (with `none` first, if given). Returns whether it changed.
fn column_combo(ui: &mut Ui, key: &str, wb: &Workbook, v: &mut String, none: Option<&str>) -> bool {
    let mut changed = false;
    let shown = match none {
        Some(none) if v.is_empty() => none.to_owned(),
        _ => column_name(wb, v),
    };
    egui::ComboBox::from_id_salt(("op_reshape", key))
        .selected_text(shown)
        .show_ui(ui, |ui| {
            if let Some(none) = none {
                changed |= ui.selectable_value(v, String::new(), none).changed();
            }
            for c in &wb.columns {
                let short = &c.meta.short_name;
                changed |= ui
                    .selectable_value(v, short.clone(), column_name(wb, short))
                    .changed();
            }
        });
    changed
}

/// Ticks for the columns of `wb` in the comma-separated list `v` (in the order ticked),
/// leaving out `skip`. Returns whether it changed.
fn column_ticks(ui: &mut Ui, wb: &Workbook, v: &mut String, skip: &[String]) -> bool {
    let mut chosen: Vec<String> = v
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect();
    let mut changed = false;
    ui.vertical(|ui| {
        egui::ScrollArea::vertical()
            .id_salt("op_reshape_ticks")
            .max_height(150.0)
            .show(ui, |ui| {
                for c in &wb.columns {
                    let short = &c.meta.short_name;
                    if skip.contains(short) {
                        continue;
                    }
                    let mut on = chosen.contains(short);
                    if ui.checkbox(&mut on, column_name(wb, short)).changed() {
                        changed = true;
                        chosen.retain(|k| k != short);
                        if on {
                            chosen.push(short.clone());
                        }
                    }
                }
            });
    });
    if changed {
        *v = chosen.join(", ");
    }
    changed
}

/// The pickers of the column options `reshape` uses with `options`.
fn column_pickers(
    ui: &mut Ui,
    project: &Project,
    book: usize,
    op: &dyn Operation,
    schema: &TypeSchema,
    options: &mut Json,
) -> bool {
    let wb = &project.workbooks[book];
    let before = options.clone();
    let mut changed = false;
    egui::Grid::new("op_reshape_columns")
        .num_columns(2)
        .spacing([12.0, 6.0])
        .show(ui, |ui| {
            for p in schema.props {
                if !COLUMN_KEYS.contains(&p.key) || !op.option_relevant(&before, p.key) {
                    continue;
                }
                let mut v = text(&before, p.key);
                ui.label(p.label).on_hover_text(p.help);
                let c = match p.key {
                    "id_columns" | "key_columns" => {
                        let skip = [text(&before, "variable"), text(&before, "value")];
                        let skip = if p.key == "id_columns" && text(&before, "kind") == "unstack" {
                            &skip[..]
                        } else {
                            &[]
                        };
                        column_ticks(ui, wb, &mut v, skip)
                    }
                    "header" => column_combo(ui, p.key, wb, &mut v, Some("Row numbers")),
                    "right" => {
                        let mut c = false;
                        egui::ComboBox::from_id_salt(("op_reshape", p.key))
                            .selected_text(v.clone())
                            .show_ui(ui, |ui| {
                                for (b, w) in project.workbooks.iter().enumerate() {
                                    if b != book {
                                        c |= ui
                                            .selectable_value(&mut v, w.name.clone(), &w.name)
                                            .changed();
                                    }
                                }
                            });
                        if c && let Some(w) = project.workbooks.iter().find(|w| w.name == v) {
                            let key = same_key(w, &text(&before, "left_key"));
                            options["right_key"] = Json::String(key);
                        }
                        c
                    }
                    "right_key" => match project
                        .workbooks
                        .iter()
                        .find(|w| w.name == text(&before, "right"))
                    {
                        Some(w) => column_combo(ui, p.key, w, &mut v, None),
                        None => {
                            ui.label("Choose the other sheet first.");
                            false
                        }
                    },
                    _ => column_combo(ui, p.key, wb, &mut v, None),
                };
                if c {
                    options[p.key] = Json::String(v);
                    changed = true;
                }
                ui.end_row();
            }
        });
    changed
}

impl OpForm for ReshapeForm {
    fn ui(&self, ui: &mut Ui, project: &Project, inputs: &Inputs, options: &mut Json) -> bool {
        let (Ok(op), Some(book)) = (operation("reshape"), project.sheet_pos(inputs.sheet)) else {
            return false;
        };
        let schema = op.options_schema();
        let kind = text(options, "kind");
        let mut changed = ui
            .push_id("op_reshape_kind", |ui| {
                options_form(ui, &schema, options, |k| k == "kind")
            })
            .inner;
        // Another operation: start from guessed columns for it.
        let now = text(options, "kind");
        if now != kind
            && let Some(&k) = ReshapeKind::ALL.iter().find(|k| k.key() == now)
        {
            preset(project, book, k, &[], options);
        }
        changed |= column_pickers(ui, project, book, op, &schema, options);
        let before = options.clone();
        changed |= ui
            .push_id("op_reshape_options", |ui| {
                options_form(ui, &schema, options, |k| {
                    k != "kind" && !COLUMN_KEYS.contains(&k) && op.option_relevant(&before, k)
                })
            })
            .inner;
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use novaplot_session::Session;
    use novaplot_session::operations::Inputs;

    #[test]
    fn every_worksheet_command_has_a_reshape() {
        for cmd in crate::commands::RESHAPE_COMMANDS {
            assert!(kind_of(cmd).is_some(), "{cmd:?}");
            let spec = crate::commands::spec(cmd);
            assert!(spec.id.starts_with("worksheet."));
            assert_eq!(spec.menu(), crate::commands::Menu::Data);
        }
    }

    /// The guessed options run for every kind but merge (the demo has one sheet), and give
    /// the result of the old dialog for reduce rows: every 10th row into a new sheet.
    #[test]
    fn presets_run() {
        let mut s = Session::new(Project::demo());
        s.project.assign_ids();
        let op = operation("reshape").unwrap();
        let wb = &s.project.workbooks[0];
        let inputs = Inputs {
            sheet: wb.doc.id,
            columns: wb
                .columns
                .iter()
                .map(|c| c.meta.short_name.clone())
                .collect(),
            x: None,
            range: None,
        };
        for cmd in crate::commands::RESHAPE_COMMANDS {
            let kind = kind_of(cmd).unwrap();
            let mut o = op.default_options();
            preset(&s.project, 0, kind, &[], &mut o);
            let out = op.compute(&s.project, &inputs, &o);
            assert_eq!(out.is_err(), kind == ReshapeKind::Merge, "{kind:?}");
        }
        let mut o = op.default_options();
        o["rows"] = Json::from(10);
        preset(&s.project, 0, ReshapeKind::ReduceRows, &[], &mut o);
        let rows = s.project.workbooks[0].rows();
        let out = s.run_operation("reshape", inputs, o).unwrap();
        assert_eq!(s.active_book, Some(out.sheets[0]), "after_apply");
        assert_eq!(s.project.workbooks[out.sheets[0]].rows(), rows.div_ceil(10));
    }
}
