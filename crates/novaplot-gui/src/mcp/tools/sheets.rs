//! Tools for worksheet data and structure.

use super::*;

/// Runs tool `name` if it belongs to this group (`None` otherwise).
pub(super) fn call(host: &mut dyn Host, name: &str, args: &Json) -> Result<Option<String>, String> {
    let out = match name {
        "get_workbook_data" => {
            let s = host.session();
            let wb = s.workbook(book_index(s, args)?)?;
            let cols: Vec<&Column> = column_indices(wb, args)?
                .into_iter()
                .map(|c| &wb.columns[c])
                .collect();
            let offset = opt_index(args, "offset")?.unwrap_or(0);
            let limit = match args.get("limit") {
                None | Some(Json::Null) => 200,
                Some(v) => v
                    .as_u64()
                    .filter(|n| *n >= 1)
                    .ok_or("'limit' must be a positive number of rows.")?
                    as usize,
            };
            // A page holds at most MAX_PAGE_CELLS values (and MAX_PAGE_ROWS rows), so huge
            // sheets are read in pages instead of one reply of many megabytes.
            let limit = limit
                .min(MAX_PAGE_ROWS)
                .min((MAX_PAGE_CELLS / cols.len().max(1)).max(1));
            let end = (offset + limit).min(wb.rows());
            let rows: Vec<Json> = (offset..end)
                .map(|i| {
                    json!(
                        cols.iter()
                            .map(|c| match c.get(i) {
                                Ok(novaplot_data::Value::F64(x)) => json!(x),
                                Ok(novaplot_data::Value::I64(x)) => json!(x),
                                Ok(novaplot_data::Value::Missing) | Err(_) => Json::Null,
                                Ok(novaplot_data::Value::DateTime(ns)) => {
                                    json!(novaplot_data::time::format_iso8601(ns))
                                }
                                Ok(v) => json!(v.to_string()),
                            })
                            .collect::<Vec<_>>()
                    )
                })
                .collect();
            pretty(&json!({
                "name": wb.name, "rows_total": wb.rows(), "offset": offset,
                "next_offset": (end < wb.rows()).then_some(end),
                "metadata": wb.metadata.iter().map(|(k, v)| json!({ "key": k, "value": v })).collect::<Vec<_>>(),
                "columns": cols.iter().map(|c| column_json(c)).collect::<Vec<_>>(),
                "rows": rows,
                "filters": serde_json::to_value(&wb.view.filters).unwrap_or_default(),
                "sorted_by": wb.view.sorted_by,
                "rows_counted": wb.kept_rows().map_or(wb.rows(), |k| k.iter().filter(|&&k| k).count()),
            }))
        }
        "create_workbook" => {
            let cols = args
                .get("columns")
                .and_then(Json::as_array)
                .ok_or("Missing 'columns' array.")?;
            // Only the JSON is read here; names, roles and column types are the session's job.
            let mut columns = Vec::new();
            for c in cols {
                let short = arg_str(c, "name")?;
                let formula = c.get("formula").and_then(Json::as_str).map(str::to_owned);
                let empty = Vec::new();
                let values = match c.get("values").and_then(Json::as_array) {
                    Some(v) => v,
                    None if formula.is_some() => &empty,
                    None => return Err("Each column needs 'values' or a 'formula'.".into()),
                };
                if let Some(v) = values
                    .iter()
                    .find(|v| !(v.is_number() || v.is_string() || v.is_null()))
                {
                    return Err(format!(
                        "Column '{short}': {v} is not a value; use numbers, null (missing) or strings."
                    ));
                }
                let text = |key: &str| c.get(key).and_then(Json::as_str).unwrap_or("").to_owned();
                columns.push(NewColumn {
                    short_name: short.to_owned(),
                    long_name: text("long_name"),
                    units: text("units"),
                    role: c
                        .get("role")
                        .and_then(Json::as_str)
                        .map(parse_role)
                        .transpose()?,
                    formula,
                    values: values
                        .iter()
                        .map(|v| match v {
                            Json::String(s) => CellInput::Text(s.clone()),
                            Json::Null => CellInput::Missing,
                            v => v.as_f64().map_or(CellInput::Missing, CellInput::Number),
                        })
                        .collect(),
                });
            }
            let wb_name = args.get("name").and_then(Json::as_str).unwrap_or("");
            let win = host.resolve_window(args.get("window"))?;
            in_window(host, win, |h| {
                let s = h.session();
                let i = s.create_workbook(wb_name, columns, "created by AI via MCP")?;
                let msg = format!(
                    "Created workbook {} (index {i}).",
                    s.project.workbooks[i].name
                );
                h.on_tool_call(name, &msg);
                Ok(msg)
            })?
        }
        "set_column_formula" => {
            let formula = args.get("formula").and_then(Json::as_str);
            let s = host.session();
            let b = book_index(s, args)?;
            let msg = match args.get("column").and_then(Json::as_str) {
                Some(c) => s.set_formula(b, c, formula)?,
                None => {
                    let long = args.get("long_name").and_then(Json::as_str).unwrap_or("");
                    let units = args.get("units").and_then(Json::as_str).unwrap_or("");
                    let c = s.add_column(b, long, units, formula)?;
                    format!(
                        "Added column {c} to {}{}.",
                        s.project.workbooks[b].name,
                        formula.map_or_else(String::new, |f| format!(" with {c} = {f}"))
                    )
                }
            };
            host.on_tool_call(name, &msg);
            msg
        }
        "set_cells" => {
            let cells = args
                .get("cells")
                .and_then(Json::as_array)
                .ok_or("Missing 'cells' array.")?;
            let s = host.session();
            let b = book_index(s, args)?;
            let wb = s.workbook(b)?;
            let mut edits = Vec::with_capacity(cells.len());
            for c in cells {
                let short = arg_str(c, "column")?;
                let column = wb
                    .columns
                    .iter()
                    .position(|col| col.meta.short_name == short)
                    .ok_or_else(|| format!("Workbook {} has no column '{short}'.", wb.name))?;
                let row = c
                    .get("row")
                    .and_then(Json::as_u64)
                    .filter(|r| *r >= 1)
                    .ok_or("Each cell needs a 1-based 'row'.")? as usize
                    - 1;
                let text = match c.get("value") {
                    None | Some(Json::Null) => String::new(),
                    Some(Json::String(t)) => t.clone(),
                    Some(v) => v.to_string(),
                };
                edits.push(novaplot_session::CellEdit { column, row, text });
            }
            let msg = s.set_cells(b, &edits)?;
            host.on_tool_call(name, &msg);
            msg
        }
        "mask_cells" => {
            let s = host.session();
            let b = book_index(s, args)?;
            let cols = column_indices(s.workbook(b)?, args)?;
            let row = |k: &str| args.get(k).and_then(Json::as_u64).filter(|r| *r >= 1);
            let first =
                row("first_row").ok_or("'first_row' must be a 1-based row number.")? as usize;
            let last = row("last_row").map_or(first, |r| r as usize);
            if last < first {
                return Err(format!(
                    "'last_row' ({last}) must not come before 'first_row' ({first})."
                ));
            }
            let masked = args.get("masked").and_then(Json::as_bool).unwrap_or(true);
            let cells: Vec<_> = cols.into_iter().map(|c| (c, first - 1..last)).collect();
            let msg = s.mask_cells(b, &cells, masked)?;
            host.on_tool_call(name, &msg);
            msg
        }
        "filter_rows" => {
            let s = host.session();
            let b = book_index(s, args)?;
            let list = args
                .get("filters")
                .and_then(Json::as_array)
                .ok_or("Missing 'filters' array (empty removes the filter).")?;
            let filters = list
                .iter()
                .map(|f| {
                    serde_json::from_value::<novaplot_data::RowFilter>(f.clone()).map_err(|e| {
                        format!("Filter {f}: {e}. Example: {{\"column\": \"A\", \"condition\": {{\"between\": {{\"min\": 0, \"max\": 5, \"inclusive\": true}}}}}}")
                    })
                })
                .collect::<Result<Vec<_>, String>>()?;
            let msg = s.set_row_filters(b, filters)?;
            host.on_tool_call(name, &msg);
            msg
        }
        "select_rows" | "move_rows" => {
            let s = host.session();
            let b = book_index(s, args)?;
            let rows = args
                .get("rows")
                .and_then(Json::as_array)
                .ok_or("Missing 'rows' array (1-based row numbers).")?;
            let rows = rows
                .iter()
                .map(|r| {
                    r.as_u64()
                        .and_then(|r| usize::try_from(r).ok())
                        .and_then(|r| r.checked_sub(1))
                        .ok_or_else(|| format!("{r} is not a 1-based row number."))
                })
                .collect::<Result<Vec<_>, _>>()?;
            if name == "move_rows" {
                let to = args
                    .get("before_row")
                    .and_then(Json::as_u64)
                    .and_then(|r| usize::try_from(r).ok())
                    .and_then(|r| r.checked_sub(1))
                    .ok_or("'before_row' must be a 1-based row number.")?;
                let msg = s.move_rows(b, &rows, to)?;
                host.on_tool_call(name, &msg);
                return Ok(Some(msg));
            }
            s.select_rows(b, rows)?;
            let mut msg = match &s.row_selection {
                Some(sel) => format!(
                    "Selected {} row(s) of {}; graphs that plot it mark their points.",
                    sel.rows.len(),
                    sel.sheet
                ),
                None => "Cleared the row selection.".to_owned(),
            };
            let new_sheet = args
                .get("new_sheet")
                .and_then(Json::as_bool)
                .unwrap_or(false);
            match args.get("mask").and_then(Json::as_bool) {
                Some(_) if new_sheet => {
                    return Err("Give either 'mask' or 'new_sheet', not both.".into());
                }
                Some(masked) => msg = s.mask_selected_rows(masked)?,
                None if new_sheet => {
                    let j = s.new_sheet_from_rows()?;
                    msg = format!(
                        "Added sheet {} (index {j}) with the selected rows.",
                        s.project.workbooks[j].name
                    );
                }
                None => {}
            }
            host.on_tool_call(name, &msg);
            msg
        }
        "insert_columns" => {
            let s = host.session();
            let b = book_index(s, args)?;
            let wb = s.workbook(b)?;
            let at = match args.get("before_column") {
                None | Some(Json::Null) => wb.columns.len(),
                Some(Json::String(c)) => column_index(wb, c)?,
                Some(other) => {
                    return Err(format!(
                        "'before_column' must be a column's short name, not {other}."
                    ));
                }
            };
            let count = match args.get("count") {
                None | Some(Json::Null) => 1,
                Some(c) => c
                    .as_u64()
                    .filter(|c| (1..=1000).contains(c))
                    .ok_or("'count' must be a number of columns from 1 to 1000.")?
                    as usize,
            };
            let msg = s.insert_columns(b, at, count)?;
            host.on_tool_call(name, &msg);
            msg
        }
        "continue_cells" => {
            use novaplot_session::FillTo;
            let s = host.session();
            let b = book_index(s, args)?;
            let wb = s.workbook(b)?;
            let first = column_index(wb, arg_str(args, "first_column")?)?;
            let last = match args.get("last_column").and_then(Json::as_str) {
                Some(c) => column_index(wb, c)?,
                None => first,
            };
            let row = |key: &str| {
                args.get(key)
                    .and_then(Json::as_u64)
                    .filter(|r| *r >= 1)
                    .map(|r| r as usize)
            };
            let r0 = row("first_row").ok_or("Missing 1-based 'first_row'.")?;
            let r1 = match args.get("last_row") {
                None | Some(Json::Null) => r0,
                Some(_) => row("last_row").ok_or("'last_row' must be a 1-based row number.")?,
            };
            if last < first || r1 < r0 {
                return Err("The last column/row must not come before the first.".into());
            }
            let to = match (args.get("to_row"), args.get("to_column")) {
                (Some(_), Some(_)) => {
                    return Err("Give either 'to_row' or 'to_column', not both.".into());
                }
                (Some(_), None) => {
                    let to = row("to_row").ok_or("'to_row' must be a 1-based row number.")?;
                    if to <= r1 {
                        return Err(format!(
                            "'to_row' ({to}) must come after 'last_row' ({r1})."
                        ));
                    }
                    FillTo::Down(to)
                }
                (None, Some(c)) => {
                    let c = c
                        .as_str()
                        .ok_or("'to_column' must be a column's short name.")?;
                    let to = column_index(wb, c)?;
                    if to <= last {
                        return Err(format!("'to_column' ({c}) must be right of the block."));
                    }
                    FillTo::Right(to + 1)
                }
                (None, None) => {
                    return Err(
                        "Missing 'to_row' (continue down) or 'to_column' (continue right).".into(),
                    );
                }
            };
            let msg = s.fill_series(b, first..last + 1, r0 - 1..r1, to)?;
            host.on_tool_call(name, &msg);
            msg
        }
        "insert_rows" | "delete_rows" => {
            let s = host.session();
            let b = book_index(s, args)?;
            let rows = s.workbook(b)?.rows();
            let row = |k: &str| {
                args.get(k)
                    .and_then(Json::as_u64)
                    .filter(|r| *r >= 1)
                    .map(|r| r as usize)
            };
            let msg = if name == "insert_rows" {
                let at = row("before_row").filter(|r| *r <= rows + 1).ok_or_else(|| {
                    format!("'before_row' must be a row number from 1 to {} (the number of rows + 1).", rows + 1)
                })?;
                let count = match args.get("count") {
                    None | Some(Json::Null) => 1,
                    Some(_) => row("count").filter(|c| rows + c <= novaplot_session::MAX_ROWS).ok_or_else(|| {
                        format!("'count' must be at least 1, and the sheet can hold at most {} rows.", novaplot_session::MAX_ROWS)
                    })?,
                };
                s.insert_rows(b, at - 1, count)?
            } else {
                let first = row("first_row").ok_or("'first_row' must be a 1-based row number.")?;
                let last = match args.get("last_row") {
                    None | Some(Json::Null) => first,
                    Some(_) => row("last_row").ok_or("'last_row' must be a 1-based row number.")?,
                };
                if last < first {
                    return Err(format!(
                        "'last_row' ({last}) must not come before 'first_row' ({first})."
                    ));
                }
                if first > rows {
                    return Err(format!(
                        "{} has only {rows} rows.",
                        s.project.workbooks[b].name
                    ));
                }
                s.delete_rows(b, first - 1..last.min(rows))?
            };
            host.on_tool_call(name, &msg);
            msg
        }
        "replace_cells" => {
            let s = host.session();
            let b = book_index(s, args)?;
            let cols = column_indices(s.workbook(b)?, args)?;
            let opts = novaplot_data::ops::FindOptions {
                match_case: args
                    .get("match_case")
                    .and_then(Json::as_bool)
                    .unwrap_or(false),
                whole_cell: args
                    .get("whole_cell")
                    .and_then(Json::as_bool)
                    .unwrap_or(false),
                numeric_tolerance: args.get("tolerance").and_then(Json::as_f64).unwrap_or(0.0),
            };
            let text = |k: &str| match args.get(k) {
                Some(Json::String(t)) => Ok(t.clone()),
                Some(Json::Number(n)) => Ok(n.to_string()),
                _ => Err(format!("Missing '{k}'.")),
            };
            let msg = s.replace_cells(b, &text("find")?, &text("replace")?, &opts, Some(&cols))?;
            host.on_tool_call(name, &msg);
            msg
        }
        "set_column_info" => {
            use novaplot_session::LabelRow;
            let s = host.session();
            let b = book_index(s, args)?;
            let short = arg_str(args, "column")?;
            let column = s
                .workbook(b)?
                .columns
                .iter()
                .position(|c| c.meta.short_name == short)
                .ok_or_else(|| format!("No column '{short}'."))?;
            // One undo step for all header rows; the rename first, and if it fails nothing
            // changes.
            let msgs = s.group("Edit column header", |s| {
                let mut msgs = Vec::new();
                for (key, row) in [
                    ("short_name", LabelRow::ShortName),
                    ("long_name", LabelRow::LongName),
                    ("units", LabelRow::Units),
                    ("comments", LabelRow::Comments),
                ] {
                    if let Some(t) = args.get(key).and_then(Json::as_str) {
                        msgs.push(s.set_label(b, column, row, t)?);
                    }
                }
                Ok(msgs)
            })?;
            let msg = msgs
                .into_iter()
                .filter(|m| !m.is_empty())
                .collect::<Vec<_>>()
                .join(" ");
            host.on_tool_call(name, &msg);
            msg
        }
        "convert_units" => {
            let s = host.session();
            let b = book_index(s, args)?;
            let cols = column_list(s.workbook(b)?, args, "columns")?;
            let elapsed = args.get("elapsed").and_then(Json::as_bool).unwrap_or(false);
            let msg = match args.get("to").and_then(Json::as_str) {
                Some(_) if elapsed => {
                    return Err("Give either 'to' (a unit) or 'elapsed': true, not both.".into());
                }
                Some(to) => s.convert_units(b, &cols, to)?,
                None if elapsed => s.elapsed_time(b, &cols)?,
                None => {
                    return Err(
                        "Missing 'to' (the unit to convert to, e.g. \"s\" or \"USD\") or 'elapsed': true for date/time columns.".into(),
                    );
                }
            };
            host.on_tool_call(name, &msg);
            msg
        }
        "fill_columns" => {
            let s = host.session();
            let book = book_index(s, args)?;
            let cols = column_list(s.workbook(book)?, args, "columns")?;
            if cols.is_empty() {
                return Err(
                    "'columns' is empty: give the short names of the columns to fill.".into(),
                );
            }
            let fill = parse_fill(args)?;
            let msg = s.fill_columns(book, &cols, &fill)?;
            host.on_tool_call(name, &msg);
            msg
        }
        "move_columns" => {
            let s = host.session();
            let bi = book_index(s, args)?;
            let cols = column_list(s.workbook(bi)?, args, "columns")?;
            let to = args
                .get("to")
                .and_then(Json::as_u64)
                .ok_or("Missing integer 'to'.")? as usize;
            let msg = s.move_columns(bi, &cols, to)?;
            host.on_tool_call(name, &msg);
            msg
        }
        "set_column_role" => {
            let s = host.session();
            let bi = book_index(s, args)?;
            let cols = column_list(s.workbook(bi)?, args, "columns")?;
            let role = parse_role(arg_str(args, "role")?)?;
            let msg = s.set_column_role(bi, &cols, role)?;
            host.on_tool_call(name, &msg);
            msg
        }
        "delete_columns" => {
            let s = host.session();
            let bi = book_index(s, args)?;
            let cols = column_list(s.workbook(bi)?, args, "columns")?;
            let msg = s.delete_columns(bi, &cols)?;
            host.on_tool_call(name, &msg);
            msg
        }
        "sort_rows" => {
            let s = host.session();
            let bi = book_index(s, args)?;
            let key = column_index(s.workbook(bi)?, arg_str(args, "column")?)?;
            let descending = args
                .get("descending")
                .and_then(Json::as_bool)
                .unwrap_or(false);
            let msg = s.sort_rows(bi, key, descending)?;
            host.on_tool_call(name, &msg);
            msg
        }
        "add_sheet" => {
            let s = host.session();
            let bi = book_index(s, args)?;
            let i = s.add_sheet(bi, args.get("name").and_then(Json::as_str))?;
            let msg = format!(
                "Added sheet {} (address \"{}\").",
                s.project.workbooks[i].sheet_name(),
                s.project.workbooks[i].name
            );
            host.on_tool_call(name, &msg);
            msg
        }
        "rename_sheet" => {
            let s = host.session();
            let bi = book_index(s, args)?;
            let msg = s.rename_sheet(bi, arg_str(args, "name")?)?;
            host.on_tool_call(name, &msg);
            msg
        }
        "delete_sheet" => {
            let s = host.session();
            let bi = book_index(s, args)?;
            let msg = s.delete_sheet(bi)?;
            host.on_tool_call(name, &msg);
            msg
        }
        "duplicate_sheet" | "move_sheet" => {
            let s = host.session();
            let bi = book_index(s, args)?;
            let to = match args.get("to_workbook") {
                None | Some(Json::Null) => bi,
                r => resolve_index(
                    r,
                    s.project
                        .workbooks
                        .iter()
                        .map(|w| w.name.as_str())
                        .collect(),
                    "to_workbook",
                )?,
            };
            let i = if name == "move_sheet" {
                let position = args
                    .get("position")
                    .and_then(Json::as_u64)
                    .map_or(usize::MAX, |p| p as usize);
                s.move_sheet(bi, to, position)?
            } else if s.project.sheets_of(to).contains(&bi) {
                s.duplicate_sheet(bi)?
            } else {
                // Through the sheet clipboard, keeping what the user copied.
                let kept = s.sheet_clipboard.take();
                let after = *s.project.sheets_of(to).last().ok_or("No such workbook.")?;
                let pasted = s.copy_sheet(bi).and_then(|_| s.paste_sheet(after));
                s.sheet_clipboard = kept;
                pasted?
            };
            let wb = &s.project.workbooks[i];
            let verb = if name == "move_sheet" {
                "Moved"
            } else {
                "Copied"
            };
            let msg = format!(
                "{verb} to sheet {} of {} (address \"{}\").",
                wb.sheet_name(),
                wb.book_name(),
                wb.name
            );
            host.on_tool_call(name, &msg);
            msg
        }
        "move_cells" => {
            let s = host.session();
            let bi = book_index(s, args)?;
            let wb = s.workbook(bi)?;
            let first = column_index(wb, arg_str(args, "first_column")?)?;
            let last = match args.get("last_column").and_then(Json::as_str) {
                Some(c) => column_index(wb, c)?,
                None => first,
            };
            let to_col = column_index(wb, arg_str(args, "to_column")?)?;
            let row = |key: &str| {
                args.get(key)
                    .and_then(Json::as_u64)
                    .filter(|r| *r >= 1)
                    .map(|r| r as usize - 1)
            };
            let r0 = row("first_row").ok_or("Missing 1-based 'first_row'.")?;
            let r1 = row("last_row").unwrap_or(r0);
            let to_row = row("to_row").ok_or("Missing 1-based 'to_row'.")?;
            if last < first || r1 < r0 {
                return Err("The last column/row must not come before the first.".into());
            }
            let copy = args.get("copy").and_then(Json::as_bool).unwrap_or(false);
            let msg = s.move_cells(bi, first..last + 1, r0..r1 + 1, to_col, to_row, copy)?;
            host.on_tool_call(name, &msg);
            msg
        }
        "reshape_sheet" => {
            let s = host.session();
            let bi = book_index(s, args)?;
            let wb = s.workbook(bi)?;
            let col = |k: &str| column_index(wb, arg_str(args, k)?);
            let cols = |k: &str| match args.get(k) {
                None | Some(Json::Null) => Ok(Vec::new()),
                Some(_) => column_list(wb, args, k),
            };
            let aggregate = || match args.get("aggregate") {
                None | Some(Json::Null) => Ok(Aggregate::Mean),
                Some(v) => {
                    let id = v.as_str().unwrap_or_default();
                    aggregate_from_id(id).ok_or_else(|| {
                        let ids: Vec<&str> = AGGREGATES.iter().map(|(n, _)| *n).collect();
                        format!("Unknown aggregate {v}. Aggregates: {}.", ids.join(", "))
                    })
                }
            };
            let op = match arg_str(args, "operation")? {
                "stack" => ReshapeOp::Stack {
                    id_cols: cols("columns")?,
                },
                "unstack" => ReshapeOp::Unstack {
                    id_cols: cols("columns")?,
                    variable: col("variable")?,
                    value: col("value")?,
                },
                "transpose" => ReshapeOp::Transpose {
                    header: match args.get("header") {
                        None | Some(Json::Null) => None,
                        Some(_) => Some(col("header")?),
                    },
                },
                "pivot" => ReshapeOp::Pivot {
                    row_key: col("row_key")?,
                    col_key: col("column_key")?,
                    value: col("value")?,
                    agg: aggregate()?,
                },
                "merge" => {
                    let right = resolve_index(
                        args.get("right_workbook"),
                        s.project
                            .workbooks
                            .iter()
                            .map(|w| w.name.as_str())
                            .collect(),
                        "right_workbook",
                    )?;
                    let left_key = col("left_key")?;
                    let rwb = s.workbook(right)?;
                    let right_key = match args.get("right_key") {
                        None | Some(Json::Null) => column_index(rwb, arg_str(args, "left_key")?)?,
                        Some(_) => column_index(rwb, arg_str(args, "right_key")?)?,
                    };
                    let join = match args.get("join") {
                        None | Some(Json::Null) => Join::Inner,
                        Some(v) => {
                            let id = v.as_str().unwrap_or_default();
                            JOINS
                                .iter()
                                .find(|(n, _)| *n == id)
                                .map(|(_, j)| *j)
                                .ok_or_else(|| {
                                    format!("Unknown join {v}: use inner, left, right or outer.")
                                })?
                        }
                    };
                    ReshapeOp::Merge {
                        right,
                        left_key,
                        right_key,
                        join,
                    }
                }
                "reduce_rows" => {
                    let n = opt_index(args, "n")?;
                    let need_n = || n.ok_or("Missing integer argument 'n'.");
                    ReshapeOp::ReduceRows(match arg_str(args, "method")? {
                        "every_nth" => ReduceRows::EveryNth(need_n()?),
                        "blocks" => ReduceRows::Blocks {
                            n: need_n()?,
                            agg: aggregate()?,
                        },
                        "x_interval" => ReduceRows::XInterval {
                            x_col: col("x")?,
                            width: args
                                .get("width")
                                .and_then(Json::as_f64)
                                .ok_or("Missing number argument 'width'.")?,
                            agg: aggregate()?,
                        },
                        m => {
                            return Err(format!(
                                "Unknown method '{m}': use every_nth, blocks or x_interval."
                            ));
                        }
                    })
                }
                "remove_duplicates" => ReshapeOp::RemoveDuplicates {
                    key_cols: cols("columns")?,
                    keep: match args.get("keep").and_then(Json::as_str) {
                        None | Some("first") => Keep::First,
                        Some("last") => Keep::Last,
                        Some(k) => return Err(format!("Unknown keep '{k}': use first or last.")),
                    },
                },
                o => {
                    return Err(format!(
                        "Unknown operation '{o}'. Operations: stack, unstack, transpose, pivot, merge, reduce_rows, remove_duplicates."
                    ));
                }
            };
            let spec = ReshapeSpec {
                book: bi,
                op,
                replace: opt_bool(args, "replace")?.unwrap_or(false),
            };
            let at = s.reshape_sheet(&spec)?;
            let wb = &s.project.workbooks[at];
            let columns: Vec<Json> = wb
                .columns
                .iter()
                .map(|c| json!({ "name": c.meta.short_name, "long_name": c.meta.long_name, "units": c.meta.units }))
                .collect();
            let msg = format!(
                "{}: {} with {} columns × {} rows.",
                spec.op.label(),
                wb.name,
                wb.columns.len(),
                wb.rows()
            );
            let out =
                json!({ "sheet": wb.name, "rows": wb.rows(), "columns": columns, "message": msg });
            host.on_tool_call(name, &msg);
            pretty(&out)
        }
        _ => return Ok(None),
    };
    Ok(Some(out))
}
