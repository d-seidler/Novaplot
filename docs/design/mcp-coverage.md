# MCP coverage: what AI clients cannot do yet, and how to close the gaps

Status: design, 2026-11-29. Implements the request "add all functionality to the MCP".
Scope: `crates/novaplot-gui/src/mcp/` (server, tools), the window host
`crates/novaplot-gui/src/app/mcp_host.rs`, and the session operations they call.

## 1. Method

Compared, item by item:

1. **Tools today** — every entry of `tool_list` in `mcp/schema.rs` (95 tools plus `screenshot`)
   against the match arms in `mcp/tools/{project,windows,objects,sheets,files,graphs,analysis}.rs`
   and the resources in `mcp/mod.rs` (`novaplot://project`, `novaplot://commands`,
   `novaplot://selection`).
2. **Commands** — all 269 ids in `crates/novaplot-gui/tests/data/commands.txt` (the registry
   `COMMANDS` in `commands.rs`). For each: is it a model command (`MODEL_COMMANDS` in
   `novaplot-session/src/lib.rs`, runs headless through `Session::execute`) or a view command
   (needs the window, `Host::run_command` → `NovaplotApp::run`, `app/run.rs`)? What does it
   read from window state that a client cannot set: the grid column/cell selection
   (`target_sheet_cols`, `selected_columns`, `GridState::command_event`), the front document
   (`front_tab`, `reference_command`), the shown folder (`current_folder`), the canvas frame
   selection (`CanvasState::selected`), or does it open a dialog/pane/file chooser
   (`open_op_pane`, `open_stats_pane`, `rfd::FileDialog`)? `availability::availability` and
   `Front::headless` give what headless clients see.
3. **Window actions outside the registry** — `Action` and `DocOp` in `app/mod.rs`
   (108–298), `FolderOp` in `app/explorer/mod.rs` (40–57), `FitEvent` in `fit_view.rs`
   (13–45), `Pending` (templates), `RefOp` (`app/references.rs`).
4. **Session operations** — public `&mut self` functions of `novaplot-session` that no MCP tool
   calls: `identity.rs` (`new_folder`, `rename_folder`, `move_folder`, `delete_folder`),
   `note.rs` (`rename_note`, `duplicate_note`, `delete_note`), `frames.rs` (`raise_frame_in`,
   `close_frames`, `show_all_frames`, `set_presentation_order`), `fit_workbench.rs` /
   `fit_results.rs` / `fit_handles.rs` (`workbench_remove`, `workbench_show`,
   `workbench_duplicate`, `workbench_refit`, `workbench_toggle_points`,
   `workbench_include_all`, `workbench_set_start_values`, `workbench_close`),
   `object_clipboard.rs` (`object_at`, `paste_objects`), `styles.rs` (`reset_properties`),
   `prefs.rs` (`import_filters`, `set_import_filter`, `remove_import_filter`,
   `import_options`), `sheet_display.rs` (`hide_columns`, `freeze_panes`; reachable through
   properties).
5. **Preferences and inspectables** — fields of `Preferences` (`prefs.rs` 676–758) that are not
   `inspectable!` and so not in `get/set_preferences` (`shortcuts`, `import`, `last_options`).

## 2. Coverage table

Legend: **ok** = a client can do it in one or few calls; **missing** = no way at all;
**awkward** = possible only with GUI state a client cannot set, only attached (`--mcp-attach`)
although it is a model change, or with many calls; **n/a** = makes no sense for an AI client
(reason given). "attached" = works through `run_command` only with the window running.

### 2.1 Project and files

| Window | AI today | Gap |
|---|---|---|
| New / open / save / save as | `run_command file.new`, `open_project`, `save_project` | ok |
| Open in new window (`file.open_new_window`) | `open_project` + `window open` | n/a: one project per server |
| Start screen (`file.start`) | `list_examples`, `open_example` | ok (screen itself n/a) |
| New from template / Save as template (`file.new_from_template`, `file.save_template`; `start_view::templates`, `save_template`, `Pending::Template`) | — | **missing** (→ D9) |
| Import (`file.import`, dialog) | `import_file`, `preview_import` | ok |
| Import like last time (`file.import_again`; `prefs.import_options(path)`) | `import_file` ignores remembered options | **missing** (→ D8) |
| Save / list / delete named import filters (Import dialog) | `import_file filter` can only use one | **missing** (→ D8) |
| Export graph / all / PowerPoint / Word / data | `export_graph`, `export_all_graphs`, `send_to_office`, `export_sheet` | ok |
| Copy graph / HTML table to clipboard (`edit.copy_graph`, `edit.copy_html`) | attached only | n/a: clipboard; files via export tools |
| Check project | `check_project` | ok |
| Quit | — | n/a: the user's decision |

### 2.2 Folders (explorer)

| Window | AI today | Gap |
|---|---|---|
| List folders | `get_overview.folders` | ok |
| New folder (`file.new_folder`, `FolderOp::New` → `Session::new_folder`) | `run_command file.new_folder` attached starts in-place naming in the tree only | **missing** (→ D1) |
| Rename folder (`FolderOp::Rename` → `rename_folder`) | — | **missing** (→ D1) |
| Move folder by drag (`FolderOp::MoveFolder` → `move_folder`) | — | **missing** (→ D1) |
| Delete empty folder (`FolderOp::Delete` → `delete_folder`) | — | **missing** (→ D1) |
| File document in folder (`FolderOp::Move`) | `document action folder` (workbook, graph only) | ok; notes **missing** (→ D2) |
| Show a folder's canvas (`FolderOp::Show`) | `window open kind canvas` opens a *new* window; main window cannot switch | **awkward** (→ D5 `window show`) |

### 2.3 Documents and linked copies

| Window | AI today | Gap |
|---|---|---|
| Rename / duplicate / delete / reorder workbook or graph | `document` | ok |
| Rename / duplicate / delete note (`DocOp::RenameNote/DuplicateNote/DeleteNote`) | `document` refuses kind `note` (`tools/project.rs` 193–201) | **missing** (→ D2) |
| Show in folder / remove from folder / unlink (`view.show_in_folder`, `view.remove_from_folder`, `view.unlink`) | `document` actions (workbook, graph) | ok; notes **missing** (→ D2) |
| Go to home folder (`view.go_to_home_folder`) | front document only, attached | **awkward** (→ D5) |
| Show dependents (`view.show_dependents`) | `get_properties` of a sheet → `dependents` | ok |
| Show sources here (`view.show_sources_here`, `app/dependents.rs` 31ff.) | attached only, needs front graph + shown folder; model change done in GUI code | **awkward** (→ D6) |
| Address a document by id | `move_frame`, `window open doc` take ids; `document` takes only index/name | **awkward** (→ D2 `doc`) |

### 2.4 Sheets, columns, cells

| Window | AI today | Gap |
|---|---|---|
| Edit cells, formulas, header rows, roles, fill, sort, filter, mask, find/replace, move cells, insert/delete rows, add/duplicate/move/rename/delete sheets, reshape | `set_cells`, `set_column_formula`, `set_column_info`, `set_column_role`, `fill_columns`, `sort_rows`, `filter_rows`, `mask_cells`, `replace_cells`, `move_cells`, `insert_rows`, `delete_rows`, `add_sheet` … `move_sheet`, `reshape_sheet` | ok |
| Number format, hide/show columns, freeze panes (`column.number_format`, `column.hide`, `sheet.freeze_panes`) | `set_properties` on `column:B/display` and sheet path `""` | ok |
| Add empty column (`column.add`, model command on `active_book`) | headless: `active_book` cannot be chosen (no tool sets it) | **awkward** (→ D4 `select workbook`); `set_column_formula` without `column` is a workaround |
| Copy / paste sheet (`sheet.copy`, `sheet.paste`) | model commands on `active_book` | **awkward** (→ D4); `duplicate_sheet` covers the use |
| Commands on selected columns or cells (`column.cut/copy/paste/paste_values`, `cell.clear`, `column.fill_down`, `column.insert_cells`, `column.delete_cells`, `column.mask`, `column.role_*`, `column.fill_*`, `column.delete`, `plot.sheet_*`, `worksheet.sort_*`, `worksheet.clear_filters`) | dedicated tools for each effect; the commands themselves need the grid selection (`target_sheet_cols`) | **awkward** for the commands (→ D4 `context.columns`); effects ok |
| Insert / delete cells in some columns only (`column.insert_cells`, `column.delete_cells`) | `insert_rows`/`delete_rows` act on every column | **awkward** (→ D4 via context; no new tool) |
| Copy cells with headers / header rows (`column.copy_with_headers`, `column.copy_header_*`) | `get_workbook_data` | n/a: clipboard |
| Find (`column.find`), Go to row (`column.go_to_row`) | `get_workbook_data` | n/a: navigation |
| Row selection (linked) | `select_rows`; `rows.*` commands attached | ok (headless `rows.mask/new_sheet` are model ops but not in `MODEL_COMMANDS`; `select_rows mask` covers masking) |
| Recalculate (`column.recalculate`) | model command on `active_book` | **awkward** headless (→ D4) |

### 2.5 Graphs, layers, plots, styles

| Window | AI today | Gap |
|---|---|---|
| New graph, add plot/layer/inset/right Y/panel, panels grid, stack, move layer, plot type, plot data, group plots | `create_graph`, `add_plot`, `add_columns_to_layer`, `set_layer_x`, `add_layer`, `arrange_panels`, `stack_panels`, `move_layer`, `move_plot`, `set_plot_data`, model commands `plot.*` after `select` | ok |
| Every property (inspector, format popup) | `get_object_tree`, `get_properties`, `set_properties`, `get_schema` | ok |
| Select curve here… | `get_object_tree` with `page_position: [x, y]` lists covered plots front to back. Use a returned path with `select`. | ok |
| Reset a property to its built-in value (inspector right-click → `Session::reset_properties`) | — | **missing** (→ D7 `reset` in `set_properties`) |
| Fit layers to page (`graph.fit_layers`, logic in `app/run.rs` 332–353) | attached only; model change done in GUI code | **awkward** (→ D6) |
| Copy/paste format, copy/paste plot | `select` + `run_command edit.copy_format/paste_format/copy_plot/paste_plot` | ok |
| Copy/paste objects across graphs (`edit.copy_object`, `edit.paste_object`) | attached only, via system clipboard | **awkward** (→ D7 `copy_objects`) |
| Styles: apply, save, delete, scale, default | `apply_style`, `list_styles`, `run_command format.*_default_style` | ok |
| Rescale, legend, grid, axis break, tick row | model commands / `add_axis_break`, `add_tick_table_row` | ok |

### 2.6 Annotations

| Window | AI today | Gap |
|---|---|---|
| Text, line, arrow, rectangle, ellipse, bracket, dimension, callout, point label, reference line | `run_command graph.add_text`, `add_annotation`, `annotate_point`, `add_dimension`, `add_reference_line` | ok |
| Move, edit, restyle, delete | `move_annotation`, `replace_annotation`, `set_properties`, `select` + `edit.delete` | ok |
| Order, group, align, distribute (`graph.bring_to_front` … `graph.distribute_vertically`) | `select paths` + model command | ok |
| Drawing tools (`annotate.select/text/…/zoom/pan`) | — | n/a: tool modes for the pointer |

### 2.7 Analysis, fits, operations, statistics

| Window | AI today | Gap |
|---|---|---|
| Operation panes (smooth, calculus, normalize, interpolate, grid, curve statistics, signal, peaks, reshape) | `list_operations`, `preview_operation`, `run_operation`, `rerun_operation` and the dedicated tools | ok |
| Change parameters of a result (`analysis.change_parameters` on an operation result) | `rerun_operation options` | ok |
| Statistics menu dialogs | `column_statistics`, `run_statistics` | ok |
| Fit dialog: single, ODR, global, surface, user functions | `fit_plot`, `list_fit_functions`, `define_fit_function` | ok |
| Fit workbench: try, keep, suggest | `fit_plot try/keep/suggest` | ok |
| Fit workbench: read the table again, remove a row, show/hide rows, duplicate a row's request, exclude/include points, set start values, stop, close (`FitEvent::Remove/Show/Duplicate/TogglePoints/IncludeAll/SetStart/Stop`) | — (the table is only returned by `try`) | **missing** (→ D3) |
| Change parameters of a kept fit (`analysis.change_parameters`/`analysis.fit_refit` → `workbench_refit`) | `select` fitted curve + `run_command analysis.fit_refit` refits with the same settings; new settings: none | **missing** (→ D3 `refit`) |
| Fit result outputs (copy text/TSV/LaTeX, result box, fit layer) | `select` + model commands `analysis.fit_*` | ok (copy commands put text on the clipboard; D3 `copy` returns it) |
| Results panel (`view.results_panel`) | results come back in each tool reply | n/a |

### 2.8 Canvas and frames

| Window | AI today | Gap |
|---|---|---|
| Move / resize a frame, minimise / maximise / close (hide) | `move_frame` | ok |
| Raise a frame (click; `raise_frame_in`) | — | **missing** (→ D2b `raise`) |
| Close several frames as one undo step (`close_frames`) | `move_frame state hidden` per document | **awkward** (→ D2b) |
| Show all closed frames (`view.show_all_in_folder` → `show_all_frames`) | attached, current folder of a window only | **awkward** (→ D2b) |
| Cascade, tile, arrange by type, align, distribute (`view.cascade` … `view.distribute_frames_vertically`; geometry in `app/canvas.rs` 1220ff.) | attached only; align/distribute act on the canvas frame selection, which a client cannot set | **awkward** / **missing** for align (→ D2b) |
| Presentation order (canvas inspector; `set_presentation_order`) | `set_properties` on each graph, key `presentation_order`; "Automatic order" = set each to empty | ok, **awkward** for reordering all (→ D1 `presentation_order`) |
| Canvas zoom/pan (`view.zoom_to_fit_all`, `view.zoom_100`, `view.zoom_to_selection`, wheel) | `run_command … window` attached | ok (view state; exact zoom n/a) |
| Minimap, split view (`view.minimap`, `view.split`) | `set_preferences show_minimap`, `run_command view.split` attached | ok |

### 2.9 Windows, views, panels

| Window | AI today | Gap |
|---|---|---|
| List / open / close / focus / move windows, document windows, dock back, presentation window | `list_windows`, `window` | ok |
| Bring a document to the front in a window (click its frame; `NovaplotApp::open(tab)`) | — | **missing** (→ D5 `window show`) |
| Show a folder in an existing window (explorer click) | — | **missing** (→ D5) |
| Tabs (`view.close_tab`, `view.next_tab` …) | attached | n/a: tool pages |
| Panels (`view.project_panel`, `view.inspector`, `view.history_panel`, `view.results_panel`, `view.console`) | attached | n/a: layout for the user |
| Messages log (`view.console`; `NovaplotApp::notices`) | — (warnings of a tool call are in its reply; others, e.g. of recalculation or update check, are not) | **missing** (→ D5 `get_messages`) |
| Data reader, cursors, select points (`view.data_reader`, `view.cursors`, `view.select_points`) | `get_workbook_data`, `select_rows`, `run_operation range` | n/a: pointer tools |
| Graph page zoom (`view.zoom_in/out/fit`) | attached | n/a: view state |
| Presentation (`view.presentation`, `view.present_new_window`) | `window open kind presentation`, `screenshot` | ok |
| Command palette, theme toggle | `list_commands`; `set_preferences theme` | ok |

### 2.10 Notes

| Window | AI today | Gap |
|---|---|---|
| New note, set text, read text and links | `create_note`, `set_note_text`, `get_overview.notes` | ok |
| Rename, duplicate, delete, file in folder, linked copies | — | **missing** (→ D2) |
| Open a `[[link]]` (`Action::OpenLink`) | `window open` by name | ok |

### 2.11 Preferences

| Window | AI today | Gap |
|---|---|---|
| Every `inspectable!` setting | `get_preferences`, `set_preferences` | ok |
| Keyboard shortcuts (shortcut editor; `Preferences::shortcuts`, `Action::EditShortcut`) | — | **missing** (→ D10) |
| Remembered dialog options, import options | — | partly via D8; `last_options` n/a (dialog memory) |

### 2.12 Help, reports, updates

| Window | AI today | Gap |
|---|---|---|
| Help, shortcuts, guide examples | `get_help`, `list_examples`, `open_example` | ok |
| Bug reports: list, read, mark | `list_reports`, `read_report`, `set_report_status` | ok |
| Make a report (`help.report`) | — | n/a: the user's own report (screenshot, description) |
| Save guide as PDF (`help.save_guide_pdf`) | — | out of scope (§5) |
| Check for updates (`help.check_updates`), About | attached; result only as a toast | out of scope (§5) |
| AI access page (`help.ai_access`) | — | n/a |

### 2.13 History and undo

| Window | AI today | Gap |
|---|---|---|
| Undo, redo, history panel, jump | `run_command edit.undo/redo`, `get_history`, `undo_to` | ok |
| Several changes as one step | `run_batch atomic` | ok |

### 2.14 Defects found on the way

- `select_rows` description (`schema.rs` 302) says the selection "is shown in get_state as
  selected_rows"; there is no tool `get_state`. It is in `get_overview` and
  `novaplot://selection`. Fix the text (T3).
- `move_frame` says "Not an undo step", but state `hidden` goes through
  `set_frame_state_in`; ARCHITECTURE §5.8 says closing frames is one undo step. Check which is
  true and make the description match (T1).

## 3. Design of the additions

Conventions kept from `schema.rs`: snake_case tool names; an `action` enum where one tool
covers several verbs (`window`, `document`); documents by `doc_ref` (index or name) and
optionally `doc` (id from `get_overview`); folders as strings with `/`, `""` = top level;
`window` = `window_prop()`; replies are a sentence (changes) or pretty JSON (reads); errors are
sentences with the next step (`with_hint` adds the hint). Each changing call is one undo step
unless stated; several go into `run_batch` (atomic where all steps are undoable).

### D1 `folders` (new tool, group `workspace`)

```json
{ "action": "new|rename|move|delete|presentation_order",
  "folder": "Sample A/raw",          // the folder acted on; new: the parent ("" top level)
  "name": "raw",                     // new, rename
  "into": "Sample B",                // move ("" top level)
  "graphs": ["Graph2", 0] }          // presentation_order: graphs of the folder in order; [] = automatic
```

- Calls `Session::new_folder(parent, name)`, `rename_folder(folder, name)`,
  `move_folder(folder, into)`, `delete_folder(folder)` (`identity.rs` 260–380, all exist,
  one undo step each, refusals worded already: "There is no folder …", "… is not empty …").
- `presentation_order`: graph refs → indices, then `Session::set_presentation_order(folder,
  &order)` (`frames.rs` 529, exists; `[]` clears the numbers). One undo step.
- Result: the message plus `"folders": project.folders()`.
- Window host: after the call, if the shown folder of a window was renamed/moved, it follows
  (the window already does this for `FolderOp::Rename`; reuse that code path in
  `app/explorer/` by a `pub(super)` helper, or call `NovaplotApp::show_folder(new)` from
  `mcp_host.rs` when `current_folder` no longer exists).
- `presentation_order` is here and not in `arrange_frames` because it is about a folder's
  graphs, not frame geometry.

### D2 `document` extended: notes and ids

- `kind` gains `"note"`; new optional `"doc": integer` (id) replaces `kind`+name for the
  actions that work on ids (`delete`, `folder`, `show_in_folder`, `remove_from_folder`,
  `unlink`) and is accepted for all.
- Note arms: `rename` → `Session::rename_note`, `duplicate` → `duplicate_note`, `delete` →
  `delete_note` (or `delete_everywhere(id)` when the note is shown elsewhere, as for the other
  kinds), `folder`/`show_in_folder`/`remove_from_folder`/`unlink` → the generic `DocId` ops
  (they handle `DocRef::Note`, see `set_folder` 386ff.). `move` (position) for notes: refuse
  ("Notes are listed by name; move is for workbooks and graphs.").
- Note ref helper: move the `note` lookup of `set_note_text` (`tools/project.rs` 113–131) into
  `args.rs` as `note_index(s, args)`; reuse it in both.

### D2b `arrange_frames` (new tool, group `workspace`) and `move_frame raise`

`move_frame` gains `"raise": true` → `Session::raise_frame_in(id, folder)` (not an undo step).

```json
{ "action": "cascade|tile_horizontal|tile_vertical|by_type|align_left|align_top|distribute_horizontally|distribute_vertically|show_all|close",
  "folder": "Sample A",        // default: shown folder of 'window', headless ""
  "window": 1,
  "docs": [12, 15],            // align/distribute/close: the frames; others: default all visible
  "area": { "x": 0, "y": 0, "w": 1600, "h": 1000 } }   // optional target area in canvas points
```

- Move the pure geometry out of `app/canvas.rs` (`arrange` 1220ff., `tiles`, `by_type`, the
  align/distribute block, `CASCADE_STEP`, `MARGIN`) into a new
  `novaplot-session/src/frame_layout.rs` working on `[i32; 4]`:
  `pub enum FrameArrange { Cascade, Tile { horizontal: bool }, ByType, AlignLeft, AlignTop,
  Distribute { horizontal: bool } }` and
  `impl Session { pub fn arrange_frames(&mut self, folder: &str, how: FrameArrange,
  docs: &[DocId], area: [i32; 4]) -> OpResult }`. It sets state `Normal` and calls
  `move_frame_in` as the window does now (moves are not undo steps, as today). The window's
  `arrange` keeps the zoom commands and calls this for the rest with its visible area and
  `CanvasState::selected`, so GUI and MCP share one implementation.
- `area` default: window host = the visible canvas area of that window's folder
  (`CanvasView::visible`), via a new `Host::canvas_area(win) -> Option<[i32; 4]>` (default
  `None`); headless = the bounding box of the visible frames, at least
  `2 × new_frame_size()`.
- `show_all` → `show_all_frames(folder)`; `close` → `close_frames(&docs, folder)` (one undo
  step). Errors: "There is no frame to arrange in this folder.", "align and distribute need
  'docs' (two or more frame ids)", unknown ids → "There is no document with id N."

### D3 `fit_workbench` (new tool, group `analysis`)

```json
{ "action": "get|remove|show|duplicate|exclude|include_all|set_start|refit|copy|close",
  "graph": "Graph1", "plot": "layer:0/plot:1", "layer": 0,   // opens the workbench on that curve if needed
  "row": 2, "show": true,                 // remove, show, duplicate, copy
  "points": [3, 4, 17],                   // exclude: data point indices (toggles, like the canvas)
  "values": [1.0, 0.3, 5],                // set_start: one per parameter
  "format": "text|tsv|latex" }            // copy
```

- Opens with `workbench_open(g, l, p, function)` when `graph`+`plot` name another curve than
  the open one (same as `fit_plot try` does); without them it acts on the open workbench and
  fails with "No fit workbench is open: call fit_plot with try first, or give graph and plot."
- `get` → the table JSON `fit_plot try` already returns (reuse its builder in
  `tools/analysis.rs`), plus `excluded`, `request`, `current`, `shown`.
- `remove` → `workbench_remove(row)`; `show` → `workbench_show(row, show)`; `duplicate` →
  `workbench_duplicate(row)`; `exclude` → `workbench_toggle_points(&points)`; `include_all` →
  `workbench_include_all()`; `set_start` → `workbench_set_start_values(&values)`;
  `close` → `workbench_close()`; `copy` → the text of `fit_results` `ParamFormat` for that row
  (the function behind `FitEvent::Copy`; returned as text, not put on the clipboard).
- `refit`: `plot` names a *fitted curve* → `workbench_refit(g, l, p)`: opens the workbench on
  its data curve with the kept request; the client then calls `fit_plot try` (new options) and
  `keep`. Returns the request it loaded.
- Not undo steps (the workbench is not project state, ARCHITECTURE §5.0a); `keep` stays in
  `fit_plot`. In the window, `mcp_host.rs` opens `Tab::Fit` when the workbench changes, as
  `fit_plot try` does today (check and reuse).

### D4 GUI state for commands: `select workbook` and `run_command context`

1. `select` gains `"workbook": doc_ref` and `"columns": [short names]`:
   - `workbook` sets `Session::active_book` (and, without `graph`, clears `active_graph`, so
     `Front::headless` puts the worksheet in front). Needs a tiny session setter
     `Session::activate_book(&mut self, b: usize) -> OpResult<()>` in `lib.rs` next to
     `activate_graph` (398).
   - `columns` sets the grid column selection of that sheet through a new
     `Host::select_columns(&mut self, book: usize, cols: &[usize]) -> Result<(), String>`
     (default: `Ok(())`, headless has no grid and no command reads it). Window host:
     `self.windows[self.win].grids.entry(b).or_default()` + a `GridState` setter (add
     `GridState::select_columns(cols)` in `workbook_view/` if there is none), and opens the
     workbook in front (`NovaplotApp::open(Tab::Workbook(b))`) so `front()` reports
     `columns_selected`.
   - `graph` becomes optional when `workbook` is given; one of both is required.
2. `run_command` gains `"context": object` with the same keys as `select`
   (`graph`, `path`, `paths`, `workbook`, `columns`) plus `rows` (as `select_rows`), `doc`
   and `folder` (as D5 `window show`). They are applied in that order before the availability
   check, in the target window, and stay set afterwards (documented: "the context is the
   selection afterwards"). Implementation: one helper `apply_context(host, win, ctx)` in a new
   file `mcp/context.rs`, called from the `run_command` arm (`tools/project.rs` 148–167) and
   from the `select` arm. Not an undo step by itself.
3. `list_commands` gains the same `context` so a client can ask "would this run on these
   columns?" without running.

With this, every command that reads a selection, the front document or the shown folder can
be driven: e.g. `run_command { id: "view.unlink", context: { doc: 12, folder: "B" } }`,
`run_command { id: "column.insert_cells", context: { workbook: "Book1", columns: ["B","C"] } }`.
Cell ranges inside columns (paste into a block) stay with `set_cells`/`move_cells`.

### D5 `window` actions `show`, and `get_messages`

- `window { action: "show", window, folder?, doc?|graph?|workbook?|note?, sheet? }`:
  shows `folder` on that window's canvas (`NovaplotApp::show_folder`) and brings the document's
  frame to the front (`NovaplotApp::open(tab)`: un-hide, raise); with only a document, its
  home folder (= Go to home folder). New `WindowOp::Show { window, folder: Option<String>,
  doc: Option<DocId> }` in `mcp/mod.rs`; handled in `app/mcp_host.rs` `run_window_op`.
  Headless: no shown folder; `doc` sets `active_graph`/`active_book`, `folder` is an error
  ("needs the Novaplot window").
- `get_messages { limit?: 50, level?: "info|warning|error" }` (read-only, group `windows`):
  the window's notice list (`NovaplotApp::notices`: level, text, hint, target, source), newest
  first, through a new `Host::messages(&mut self, limit: usize) -> Vec<Json>` (default empty;
  headless replies `[]` with a note that tool replies carry their own warnings).

### D6 Model operations still in GUI code → session (then they run headless)

- `graph.fit_layers`: move the body of `Cmd::FitLayersToPage` (`app/run.rs` 332–353) to
  `Session::fit_layers_to_page(&mut self, graph: usize) -> OpResult` in
  `novaplot-session/src/layers.rs`, add `"graph.fit_layers"` to `MODEL_COMMANDS` and its arm in
  `Session::execute`; `run.rs` drops its arm (the generic `MODEL_COMMANDS` path runs it).
- `view.show_sources_here`: move the model part of `data_flow_command` (`app/dependents.rs`
  31ff.) to `Session::show_sources_in(&mut self, graph: usize, folder: &str) -> OpResult` in
  `novaplot-session/src/references.rs` (one undo step, as now). MCP: new `document` action
  `show_sources` (`graph`, `folder`), so no shown folder is needed.

### D7 Graph objects: copy across graphs, reset to built-in

- `copy_objects { graph, paths: [...], to_graph, to_layer? }` (group `graphs`): `object_at(g,
  path)` for each path (error: "layer:0/plot:5 is not a text, annotation or plot"), then
  `paste_objects(to_graph, objects)` (one undo step; exists in `object_clipboard.rs` 156).
  Returns the new paths. Does not touch the system clipboard or `object_clipboard`.
- `set_properties` change entries accept `"reset": true` instead of `value`: those go through
  `Session::reset_properties(graph, &[(path, key)])` (`styles.rs` 63). Mixed lists: split into
  values and resets inside one `Session::group` so the call stays one undo step. Error from
  `builtin_value` = None: "page width has no built-in value".

### D8 Import: like last time, filters

- `import_file` gains `"like_last_time": true`: options from `prefs.import_options(path)`
  (folder+extension, folder, extension), as `file.import_again` does; explicit options still
  override. `"remember": true` stores the effective options under
  `prefs::import_key(path, false)` as the dialog does on success.
- `import_filters { action: "list|save|delete", name, options: {…import option props…} }`
  (group `files`): `list` → `prefs.import_filters()` with each filter's options as
  `ImportSettings::from_json`; `save` → `prefs.set_import_filter(name, json)` (options parsed
  with the existing `import_options(args)` so the schema is `import_option_props`); `delete` →
  `remove_import_filter`. Preferences, not undo: add to `NOT_IN_GROUP` in `batch.rs`.

### D9 `templates` (new tool, group `workspace`)

```json
{ "action": "list|save|new", "name": "Spectra", "discard_changes": false }
```

- `list` → `start_view::templates(&data_dir)` (name, path, modified); `save` →
  `start_view::save_template(&project, &data_dir)` (name from `name`, else the project name;
  check `save_template` takes a name, else add a `name: Option<&str>` parameter); `new` → like
  `Pending::Template` (`app/windows.rs` 111): refuse unsaved changes unless
  `discard_changes` (same wording as `open_project`), then a new
  `Session::new_from_template(&mut self, path: &Path) -> OpResult` in `novaplot-session/src/lib.rs`
  (load, untitled: `file = None`, modified) that the window host follows with
  `replace_project`-style syncing (add `Host::project_replaced(&mut self)`, default no-op, or
  reuse what `open_project` does in the window — check how `mcp_host.rs` follows
  `Session::open`).
- `data_dir`: `crate::recovery::data_dir()`; tests set a temp dir through a `Host` method
  `templates_dir()` (default: data dir), like `reports_dir`.
- `save` and `new` go into `NOT_IN_GROUP`.

### D10 Shortcuts in `set_preferences`

`set_preferences { changes: { "shortcuts": { "graph.rescale": "Ctrl+Shift+R", "view.split": null } } }`:
validate with the parser and conflict check of the shortcut editor
(`prefs_view::shortcuts`, `ShortcutEdit`), `null` resets one. `get_preferences` lists the
effective shortcut per command id (`shortcuts_text`). Not undo (preferences).

## 4. Implementation plan

Three parallel tasks (T1–T3), then T4. Each task: `cargo fmt --all`,
`cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`; a
`CHANGELOG.md` line per user-visible addition; `NOVAPLOT_UPDATE_HELP=1 cargo test -p novaplot-gui
help` if `docs/HELP.md` goes stale; tick ROADMAP if an item matches.

**Shared files and how conflicts are avoided**

| File | Owner / rule |
|---|---|
| `mcp/schema.rs` | every task inserts its entries at a different anchor: T1 right after `set_note_text` (line ~105), T2 right after `fit_plot` (~876) and `preview_import` (~446), T3 changes `select` (~183) / `run_command` (~129) / `window` (~44) / `select_rows` text (~302) and adds `copy_objects` after `move_plot` (~688), `get_messages` after `list_windows` (~43). Distinct hunks merge cleanly. |
| `mcp/tools/mod.rs` | only T1 adds a module (`workspace`) and its entry in the group list. T2, T3 use existing group files. |
| `mcp/tools/project.rs` | T1: `document` (191–259) and `move_frame` (10–81); T3: `run_command` arm (148–167) gets one call into `mcp/context.rs`. |
| `mcp/mod.rs` | T3 only (new `Host` methods `select_columns`, `messages`, `WindowOp::Show`); T1 needs `Host::canvas_area` → T1 adds it at the end of the trait, T3 before it (distinct hunks), or T1 asks T3. |
| `app/mcp_host.rs` | T3 (window show, columns, messages); T1 adds `canvas_area` impl at the end of the impl block. |
| `mcp/batch.rs` `NOT_IN_GROUP` | T2 adds `"import_filters"`, `"fit_workbench"` after `"set_preferences"`; T4 adds `"templates"` after `"open_project"`. T1 and T3 add nothing (their new tools are undoable or read-only). |
| `mcp/tests/mod.rs` | each task adds its `mod` lines; trivial conflicts, resolved by the orchestrator. |
| `docs/ARCHITECTURE.md` (MCP tree, lines 302–307; §5.8 Session API) | T1 (workspace group, `frame_layout.rs`); others note their additions in their commit message for the orchestrator. |

### T1 (L) Workspace: folders, notes as documents, frames

- New `crates/novaplot-gui/src/mcp/tools/workspace.rs`: arms `folders` (D1), `arrange_frames`
  (D2b). Register in `tools/mod.rs`.
- `tools/project.rs`: `document` with kind `note`, `doc`, D2; `move_frame` `raise`; fix the
  undo wording (§2.14).
- `mcp/args.rs`: `note_index`, `doc_arg` (id → `DocRef`).
- New `crates/novaplot-session/src/frame_layout.rs` (`FrameArrange`, `arrange_frames`, the
  geometry moved from `app/canvas.rs` 1220–~1340); `app/canvas.rs` `arrange` calls it.
- `Host::canvas_area` (mod.rs) + impl in `app/mcp_host.rs`.
- Window follows a renamed/moved shown folder (D1) — in `app/mcp_host.rs` after the call.
- Tests: new `mcp/tests/folders.rs` (new/rename/move/delete incl. refusals and undo;
  presentation_order and its undo), `mcp/tests/notes.rs` (rename, duplicate, delete, folder,
  show_in_folder, unlink of a note; `doc` ids for graphs), `mcp/tests/frames.rs` (raise sets
  the highest z; tile over 4 frames gives non-overlapping rects inside `area`; close is one
  undo step; align needs docs). Session unit tests for `frame_layout.rs` (pure geometry), and
  one GUI test `app/tests/arrange_frames.rs` that `view.tile_horizontal` still tiles (keys or
  command via testkit).
- Docs: ARCHITECTURE §5.8 Session API (+ `arrange_frames`), MCP tree; CHANGELOG.

### T2 (M) Analysis and import: fit workbench, import filters

- `tools/analysis.rs`: arm `fit_workbench` (D3); factor the table JSON of `fit_plot try` into a
  function used by both.
- `tools/files.rs`: `import_file` `like_last_time`, `remember` (both arms 86–167; the simple arm
  must not match when these are given); new arm `import_filters` (D8).
- `schema.rs`: `fit_workbench` after `fit_plot`; `import_filters` after `preview_import`; the two
  new `import_file` properties.
- `batch.rs`: `NOT_IN_GROUP` += `fit_workbench`, `import_filters`.
- Tests: new `mcp/tests/fit_workbench.rs` (try two models → get lists 2 rows → remove → 1;
  exclude points changes the next try's N; set_start; refit on a kept curve loads its request;
  copy latex returns `\pm`); new `mcp/tests/import_filters.rs` (save, list, use by
  `import_file filter`, delete; `like_last_time` uses options stored with `remember`; in-memory
  prefs only).
- CHANGELOG.

### T3 (L) GUI state and model ops in GUI code

- New `mcp/context.rs`: `apply_context(host, win, ctx)` (D4); used by `select`
  (`tools/objects.rs` 149–179: `workbook`, `columns`, optional `graph`) and `run_command`,
  `list_commands` (`tools/project.rs` 136–167).
- `mcp/mod.rs`: `Host::select_columns`, `Host::messages`, `WindowOp::Show`; `app/mcp_host.rs`
  implements them (`GridState::select_columns` in `workbook_view/` if missing).
- `tools/windows.rs`: `window` action `show`; new arm `get_messages`.
- `tools/graphs.rs`: arm `copy_objects`; `tools/objects.rs`: `reset` entries in
  `set_properties` (D7).
- `novaplot-session/src/lib.rs`: `activate_book`; `MODEL_COMMANDS` += `graph.fit_layers`;
  `layers.rs`: `fit_layers_to_page`; `references.rs`: `show_sources_in`; `app/run.rs` and
  `app/dependents.rs` call them. `document` action `show_sources` — **coordinate with T1**
  (it edits `document`): T3 adds the session op and a separate arm guarded by
  `action == "show_sources"` placed *before* the `document` arm in `tools/project.rs`, so the
  hunks do not overlap.
- `schema.rs`: §2.14 `select_rows` text fix.
- Tests: new `mcp/tests/context.rs` (headless: `select workbook` then `column.add` adds to that
  sheet; `run_command` with `context.paths` runs `graph.bring_to_front`; `graph.fit_layers`
  headless; `copy_objects` between graphs, one undo step; `set_properties reset` restores
  `Graph::default()` value). Window-side tests in `mcp/tests/windows.rs`'s host style but in a
  new file `mcp/tests/window_context.rs`: `run_command column.role_x` with
  `context.columns` sets the role of those columns; `window show` puts a document in front
  (`front_tab`); `get_messages` lists the info notice of the previous tool call.
- CHANGELOG.

### T4 (M, after T1–T3 are merged) Templates and shortcuts

- `tools/workspace.rs`: arm `templates` (D9); `Session::new_from_template`; `Host::templates_dir`;
  `batch.rs` `NOT_IN_GROUP` += `templates`.
- `tools/project.rs` `set_preferences`/`get_preferences`: `shortcuts` (D10).
- Tests: `mcp/tests/templates.rs` (save into a temp templates dir, list, new refuses unsaved
  changes, new with discard gives an untitled project with the template's documents),
  `mcp/tests/project.rs` is another topic → new `mcp/tests/shortcuts.rs` (set, conflict error,
  reset with null).
- After T4: one end-to-end check with `novaplot --mcp` (headless) and `--mcp-attach` that
  `tools/list` has the new tools, and a coverage test: a new test in `mcp/tests/protocol.rs`'s
  style (new file `mcp/tests/coverage.rs`) that every command id of `COMMANDS` is either
  runnable headless, listed as needing the window, or named in an allow-list of n/a commands
  — so a future command without MCP access fails a test.

## 5. Out of scope (with reasons)

- **Dialog driving** (filling an open dialog or pane field by field): every dialog has a tool
  with the same effect; a generic "dialog automation" would duplicate them and break with
  each UI change.
- **Pointer tools** (drawing modes `annotate.*`, data reader, cursors, select points, pan/zoom
  tools, drags): an AI client states coordinates directly (`add_annotation`, `select_rows`,
  `set_properties` axis ranges, `run_operation range`).
- **Clipboard commands** (`edit.copy_graph`, `edit.copy_html`, `column.copy*`, `rows.copy`,
  `edit.copy_object`): the client gets the data from reads and exports; writing the user's
  clipboard from an AI is surprising. Copy across graphs is `copy_objects` (D7).
- **Panels, tabs and layout** (`view.project_panel`, `view.inspector`, `view.history_panel`,
  `view.results_panel`, `view.console`, `view.reset_layout`, tab commands): the user's screen
  layout; still reachable attached through `run_command`.
- **Exact canvas pan/zoom and graph page zoom**: view state, not project data; the zoom
  commands work attached.
- **Update check and About** (`help.check_updates`, `help.about`): a network request should
  stay the user's (or the `check_updates` preference's) decision; the version is in
  `read_report` and the server's `initialize` reply.
- **Save guide as PDF** (`help.save_guide_pdf`): documentation output for people; `get_help`
  serves the text.
- **Making bug reports** (`help.report`): reports are the user's own words and screenshot.
- **Quit, open in new window**: one project per MCP server; quitting is the user's decision.
- **Remembered dialog options** (`prefs.last_options`): dialog memory; tools take explicit
  options.

## Audit 2026-12-04

After D1–D10 were merged, the coverage was checked again in four passes: commands marked
"attached" or "n/a" in `mcp/tests/coverage.rs` whose effect is model state; user actions that
are not commands (drag and drop, canvas and grid gestures); kinds of data, options and
inspectable objects; and the descriptions of every tool and parameter.

### Gaps found

| Action | Before | After |
|---|---|---|
| Mask / unmask selected rows (`rows.mask`, `rows.unmask`) | window commands; `select_rows mask` only | model commands (`MODEL_COMMANDS`, `Session::execute`): `run_command` headless and in atomic batches |
| New sheet from selected rows (`rows.new_sheet`, `Session::new_sheet_from_rows`) | attached only | `select_rows new_sheet: true` |
| Insert empty columns before a column (`column.insert_cells` with whole columns; `Session::insert_columns`) | attached only; workaround `set_column_formula` + `move_columns` | new tool `insert_columns` |
| Delete rows or columns (`column.delete_cells`) | attached | `delete_rows` / `delete_columns` (were there; coverage entry corrected) |
| Fill handle drag: continue a series down or right (`Session::fill_series`); Fill down (`column.fill_down`) | none (`fill_columns` has no "continue the pattern") | new tool `continue_cells` |
| Cut cells (`column.cut`) | attached | clearing is `set_cells` (clipboard part n/a, as for copy) |
| `set_column_info` with several header rows | one undo step per row | one undo step (`Session::group`) |
| Import formats in the `import_file` description | eight named, "…" | generated from `novaplot_io::EXTENSIONS` (and Bruker OPUS) |
| Parameters without a description | 134 (e.g. `kind`, `name`, `x`, `y` of `create_graph`/`add_plot`, every `action` enum, annotation points and style lists, `fill_columns` arguments, `rerun_operation`) | none; test `every_parameter_is_described` |
| Changing tools that do not say whether they are an undo step | 27 (`create_workbook`, `create_graph`, `add_plot`, `move_plot`, the export tools, …) | none; test `every_changing_tool_states_its_undo_behaviour` |
| Enums whose values are not obvious | `set_plot_data role`, `set_column_role role`, `rerun_operation mode`, `add_reference_line axis`, plot `kind` (Z kinds, `polar_map`) | values explained in the parameter description |

### Checked and already covered

- Drag and drop (`dnd::DropAction`): columns onto a layer → `add_columns_to_layer`, onto the X
  axis band → `set_layer_x`, a workbook or sheet onto a graph → `add_columns_to_layer` with
  its columns or `add_plot`, onto empty canvas → `create_graph`; a plot to another position,
  layer or graph → `move_plot` (`copy` = Alt); reorder columns → `move_columns`, workbooks and
  graphs → `document move`, sheets → `move_sheet`, cell blocks → `move_cells`; a document onto
  another window → `document folder` / `show_in_folder`; files → `import_file`.
- Canvas and graph gestures: frames (move, resize, maximise, tile, align) → `move_frame`,
  `arrange_frames`; layer and legend drags → `set_properties` (`left`, `top`, `width`,
  `height`; legend `position`, `offset_x`, `offset_y`); annotation handles →
  `move_annotation`; axis drag-zoom → axis `min`/`max`; layer order → `move_layer`.
- Worksheet: row selection → `select_rows`; column selection → `select columns`; freeze panes,
  hide columns, widths → `set_properties` on the sheet and `column:X/display`.
- Plot kinds (`PlotKind::CHOICES`, incl. `polar_map`), operations (`list_operations`, incl.
  `xrd.*`), statistics, signal and peak operations come into the schemas from their enums, so
  new ones are reachable without schema edits. `.ras`/`.mat` options, `return_image` on
  `export_graph` are in the schema. Inspectable objects are reachable by `get_properties`
  paths (`every_property_settable_via_json`, `output_audit`).

### Added

- Tools `insert_columns`, `continue_cells` (`mcp/tools/sheets.rs`); `select_rows new_sheet`.
- `rows.mask`, `rows.unmask` in `MODEL_COMMANDS`.
- Tests: `mcp/tests/worksheet_gestures.rs` (the new tools, also over JSON-RPC: `tools/list`
  then `tools/call` of `insert_columns` and `continue_cells`), `mcp/tests/descriptions.rs`
  (every parameter described; every changing tool states its undo behaviour), a session test
  `rows::tests::row_mask_commands_run_headless`.

### Left as they are, and why

- `rows.new_sheet` stays a window command: the window's arm also re-targets tabs and switches
  to the new sheet (`app/run.rs`), which the generic model-command path does not; MCP reaches
  the model operation through `select_rows new_sheet`.
- `view.split`, `view.zoom_*`, `view.open_beside`: view state; attached through `run_command`.
- Graph view zoom/pan, data reader, cursors, pointer tool modes: view state or pointer tools
  (§5).
- Tool descriptions do not list every value of long option enums (`run_statistics` tests,
  `run_signal` options): the tool description already explains them, and repeating them per
  parameter would grow the tool list sent on every session.
