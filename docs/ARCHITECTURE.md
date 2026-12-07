# Novaplot — Architecture

## 1. Crate layout (Cargo workspace)

```
novaplot/
├── crates/
│   ├── novaplot-core       # data model, IDs, commands, undo/redo, dependency graph, project I/O
│   ├── novaplot-expr       # expression language: parser, type checker, vectorized evaluator, units
│   ├── novaplot-data       # column store, typed columns, masks, views/filters, matrix storage
│   ├── novaplot-io         # importers/exporters for data formats (feature-gated per format)
│   ├── novaplot-analysis   # fitting, statistics, signal processing, peaks, interpolation
│   ├── novaplot-plot       # plot model → scene: layout, axes, ticks, legends, plot-type renderers
│   ├── novaplot-text       # rich text & math layout (shaping, sub/superscript, LaTeX subset)
│   ├── novaplot-render     # scene backends: GPU (screen), SVG, PDF, raster
│   ├── novaplot-script     # Rhai bindings, macro recorder, batch runner
│   ├── novaplot-session    # model operations on an open project (shared by GUI and MCP), no UI
│   ├── novaplot-gui        # egui application: docking, panels, inspector, worksheet grid, MCP
│   └── novaplot-cli        # headless binary for rendering and scripting
└── apps/novaplot           # final desktop binary (thin wrapper around novaplot-gui)
```

`apps/novaplot/build.rs` writes the Windows icon resource for the desktop binary.

Dependency direction (no cycles, GUI at the top). A crate may only depend on crates in lower
layers:

```
Layer 4   apps/novaplot ─▶ novaplot-gui                 novaplot-cli ─▶ novaplot-script
Layer 3   novaplot-session
Layer 2   novaplot-plot      novaplot-analysis      novaplot-io
Layer 1   novaplot-core      novaplot-text          novaplot-render
Layer 0   novaplot-data      novaplot-expr
```

The exact internal dependencies (from the `Cargo.toml` files):

| Crate | Depends on |
|---|---|
| `novaplot-gui` | session, plot, render, io, core, data, expr |
| `novaplot-cli` | script, plot, render, io, core |
| `novaplot-script` | core |
| `novaplot-session` | plot, analysis, io, render, core, data, expr |
| `novaplot-plot` | text, render, core, data, expr |
| `novaplot-analysis` | core, data, expr |
| `novaplot-io` | data |
| `novaplot-core` | data, expr |
| `novaplot-data`, `novaplot-expr`, `novaplot-text`, `novaplot-render` | – |

`novaplot-render` is a leaf: it only knows its own scene primitives (paths, text runs, images), and
`novaplot-plot` builds that scene. Everything below `novaplot-gui` is UI-free. That keeps it
testable and lets it run headless in the CLI, in batch jobs and in plugins. Operations that change
the model live in `novaplot-session`, so the GUI and AI access (MCP) share them; `novaplot-gui` only
translates user input and tool arguments into session calls.

## 2. Core concepts

### 2.1 Data model

```
Project
 ├─ Folder*
 │   └─ Document*  (enum)
 │       ├─ Workbook ─ Sheet* ─ Column* (typed data + metadata + optional formula)
 │       ├─ MatrixBook ─ MatrixSheet* ─ MatrixObject*
 │       ├─ Graph ─ Page ─ Layer* ─ { Axis*, Plot*, Legend, Annotation* }
 │       ├─ Layout ─ Item* (graph ref, table ref, text, image)
 │       ├─ Report (output of analyses)
 │       └─ Note (Markdown)
 └─ Operations (dependency graph nodes)
```

- Documents (sheets, graphs and notes) have a stable id, `novaplot_core::DocId` (a number
  unique within the project, kept across rename, reorder, undo and save/load), and a folder
  path (`"Sample A/raw"`), both in `DocInfo` (`Workbook::doc`, `Graph::doc`). The project gives
  ids to new documents itself (`Project::assign_ids`, after every operation and when a
  session starts; a copy gets a new id), so code that adds a document never deals with them.
  Each collection shares a radix tree keyed by ID and a separate sequence of IDs in file
  and UI order. Snapshots share both roots. An indexed edit copies the path to one document.
  `Project::find` returns its current position. `sheet`, `graph` and `note` look up the
  document itself by ID. Fit reports link their graph this way
  (`GRAPH_ID_KEY`). Objects inside documents (columns, layers, plots) are addressed by short
  name or object path, not by id. Project format 2 stores ids and folders; format 1 files
  get ids on load (sheets first, in file order).
- Plots reference **data by ID + column role**, never by copying. A plot is a view of the data.

### 2.2 Commands, undo and scripting (one mechanism)

Every mutation is a `Command` (a serializable enum or trait object), for example
`SetColumnFormula`, `AddPlot`, `SetProperty { target, path, value }`.

- `apply(&mut Project) -> InverseCommand` makes undo/redo trivial and exact.
- The command log is what the macro recorder and batch processing replay.
- Scripts (Rhai) call the same commands, so a GUI action and a script line are equivalent.
- Generic `SetProperty` with a typed property path means the inspector, scripts and stylesheets
  all share one property system instead of hundreds of bespoke setters.

### 2.3 Reactive dependency graph

Column formulas, analysis operations and plots form a DAG:

```
CSV file ──► Sheet1.A,B ──► formula C = B / max(B) ──► NLFit(Gaussian) ──► fit curve plot
                                    │                        └──► Report: params table
                                    └──► Graph1 / Layer1 / Plot "C vs A"
```

- Dirty propagation plus a topological recompute, incremental and cancellable.
- Expensive nodes run on a worker pool (`rayon`). The GUI never blocks and shows progress inline.
- Each node has a recalculation mode (auto, manual or frozen).
- Cycles are rejected at edit time with a clear message.

### 2.4 Data storage

- Columnar, typed storage: `Column { data: ColumnData, mask: Bitmap, meta: ColumnMeta }`,
  where `ColumnData` is one of `F64(Vec<f64>)`, `I64`, `Text`, `DateTime`, `Categorical`, `Complex`.
- Copy-on-write (`Arc`) chunks, so undo snapshots and background analysis are cheap.
- Zero-copy conversion to and from Apache Arrow arrays for I/O and interop.
- Polars is optional, only for heavy transforms (pivot, join, group-by). It is not required in the core.

#### 2.4.1 Sheet display model (F-10)

How a sheet is shown is data, in the project file and under undo; it never changes values.

- **Per column** `ColumnMeta::display: ColumnDisplay` (`novaplot-data/src/display.rs`): notation
  (automatic, decimals, scientific, engineering), digits, thousands grouping, width in points,
  hidden. It is part of the column, so it travels with copy, move and rename.
  `ColumnDisplay::format_value` is the one function that turns a value into the text a user reads
  (grid, status bar, copy as text, results panel); `display::format_value` is the default
  display (6 significant digits since QOL-30; the status bar shows the full value of the cell).
- **Per sheet** `Workbook::view: SheetView`: row filters (`RowFilter { column, condition }`, the
  `ops::Condition` of WP-105, serialized in snake case) and frozen rows and columns. Filters name
  columns by short name; renaming and deleting columns update them (`integrity.rs`).
- **The rows that count**: `Workbook::kept_rows` / `kept_row_indices` (rows that pass every
  filter) and `Workbook::counted_values(c)` (masked cells and filtered-out rows NaN). Plots and
  fits read through `Project::source_rows`, which drops filtered-out rows (like a group view);
  column statistics, smoothing, calculus and the time–frequency helpers read `counted_values`.
  Export writes the counted rows (`export_sheet_rows(…, all_rows)` writes all). Formulas see
  all rows, as they see masked cells.
- **Inspect**: `ColumnMeta` (long name, units, comments, designation; the short name changes
  only through rename, which updates formulas and plots), `ColumnDisplay` and `SheetView`
  implement `Inspect` in `novaplot-core` (`sheet_view.rs`), so they are properties:
  `Session::sheet_object(book, path)` and `set_sheet_properties` with path `""` (the sheet),
  `column:<short name>` (the column) or `column:<short name>/display` (its display). MCP:
  `get_properties` / `set_properties` with `workbook` instead of `graph`, and `filter_rows`.
  The help page lists the three types with the graph parts.
- **Inspector and provenance (O-1)**: with a worksheet in front, the window's inspector shows
  the column at the cursor (column, display), the sheet (view, filter) and the results it holds
  (`sheet_inspector.rs`). `novaplot_session::provenance` says how a column, a sheet or the data
  of a curve were made (`column_provenance`, `sheet_provenance`, `plot_provenance`: operation
  label, input, the relevant options as text, record and mode; fitted curves from their report
  until fits are operations, O-3). The inspector shows it as a "Made by" box with Change
  parameters…, Run again and the recalculation mode, for a column and for a selected curve; MCP
  returns it as `made_by` of `get_properties` with `workbook`.
- Not yet followed: the analysis families still reading `Column::analysis_values` directly
  (signal, peaks, time series, statistical tests) and operation records (a filter change does
  not re-run auto records). The grid draws the number format and the stored width; hiding
  columns, filtered rows, frozen panes and storing a dragged width are the GUI packages
  QOL-30, QOL-31, QOL-32 and QOL-77.

### 2.5 Project file format

`.novaplot` is a zip container:

```
manifest.json          # version, app version, document tree, all non-data state (serde)
data/<column-id>.arrow # Arrow IPC per sheet (compressed with zstd/lz4)
assets/…               # images, fonts embedded on request
thumbnails/…           # previews for the start screen / OS file browser
```

- Schema-versioned with explicit migrations (`v1 → v2 → …`), tested against stored fixtures.
  Format 2 added document ids and folders (F-9), format 3 sheet views and column display (F-10).
- An optional "folder project" mode writes the same layout unpacked, which works well with git.

### 2.6 Operations (analyses)

`novaplot_session::operations`: one interface for every analysis.

- `trait Operation`: stable `id` (`"smooth"`, `"signal.filter"`), `label`, `description`,
  `default_options` (JSON), `options_schema` (the `Inspect` description of its options type:
  labels and help for forms, tooltips, help and MCP), and `compute(&Project, &Inputs, &Json)
  -> Output`, which is pure: it can run as a preview or on another thread. `OPERATIONS` lists
  them; `operation(id)` finds one.
- `Inputs { sheet: DocId, columns, x, range }` (short names; `range`: only rows whose X lies
  in it take part, applied for every operation by `Operation::compute_in_range`, which masks
  the other rows in a copy of the sheet; callers use it instead of `compute`);
  `Output { columns, message, warnings }`
  (new columns for the input sheet). Options are serde JSON at the interface; each operation
  reads them into its own type with `read_options` (missing keys take the default, unknown
  keys are refused with the list of known ones).
- `Session::run_operation(op, inputs, options) -> OpOutcome` applies the output as one undo
  step (columns after the first input column) and stores an `OperationRecord { op, options,
  inputs, outputs, mode }` in `Project::operations` (saved in the project file).
  `preview_operation` computes without applying. `rerun`, `rerun_with(record, options)`
  (replaces the values of the result columns in place: names, plots and formulas of the
  result keep working), `repeat_on(record, inputs)`, `set_record_mode`,
  `records_of_sheet`, `record_of_column`.
- Mode `auto` (default): `Session::recalc_changed` (called where cell edits used to call the
  formula recalculation) runs column formulas, then the auto records that read a changed
  column, then the formulas and records that read their results, each record at most once.
  `manual` runs only on request, `frozen` never. Records whose result columns are all
  deleted are dropped after each operation (`Project::prune_operations`).
- The old entry points (`smooth_column`, the filter part of `run_signal`, `run_test` for the
  tests, models and time series) call `run_operation`, so the GUI and MCP behave as before; MCP also has `list_operations`,
  `preview_operation`, `run_operation`, `rerun_operation`.
- Porting another family: an options type with serde and `inspectable!`, a pure compute
  function (move the computing half of the old entry point), an `Operation` impl in
  `operations/<family>.rs`, an entry in `OPERATIONS`, and the old entry point calling
  `run_operation`.

### 2.7 Background jobs

`novaplot_session::jobs`: long work runs on its own thread on a snapshot of the project.

- `Session::spawn_job(label, kind, inputs, work) -> JobId`; `work(&Project, &Progress) ->
  OpResult<Apply>` computes from the snapshot and returns how to apply the result
  (`Apply = Box<dyn FnOnce(&mut Session) -> OpResult<String> + Send>`, one undo step).
- `Session::poll_jobs() -> Vec<JobEnd>` (the window calls it every frame) applies finished
  jobs: `Done`, `Failed`, `Cancelled` (nothing changes, no undo step) or `Stale` (one of the
  documents in `inputs` changed while it ran: not applied).
- `Progress`: `set(fraction)`, `set_text`, `cancel`, `is_cancelled`, `check()?` (returns
  `Err(CANCELLED)`); long loops call it. `Operation::compute_with` receives it (default: checks
  once, then `compute`).
- `JobKind::Preview(owner)`: a new preview of the same owner cancels the old one; previews do
  not hold up quitting (`Jobs::busy` counts `Run` jobs only).
- `run_blocking(work)` runs the same work without a thread (MCP, CLI, tests).
  `spawn_import`, `spawn_operation` are the first users.
- Window (`app/jobs.rs`): running jobs in the status bar with progress and a Cancel button,
  repaint while jobs run, quitting asks while a `Run` job runs. Imports without the dialog
  run as jobs when `background_jobs` is on (the real window; off in tests and screenshot runs).

## 3. Rendering pipeline

The central design goal is WYSIWYG: screen and export share one layout pass.

```
 Plot model (novaplot-plot)
     │  layout pass: physical units (pt), text measured by novaplot-text
     ▼
 Scene  =  Vec<Primitive>   // Path, Fill, Stroke, Text(glyph run), Image, Clip, Group
     │
     ├──► GPU backend  (vello on wgpu; embedded in egui via a paint callback)  → screen
     ├──► SVG backend  (own writer, text as glyph paths or <text> with embedded font)
     ├──► PDF backend  (own writer: vector, text as outlines, fast deflate)
     ├──► Raster       (vello_cpu or tiny-skia) → PNG/TIFF/JPEG at any DPI
     └──► EPS / EMF    (own writers, phase 4)
```

- **Large data**: the plot renderer receives the visible X range and pixel width and applies
  min/max (M4) decimation per pixel column, so tens of millions of points stay at 60 fps.
  Exports render full resolution, or decimate at the export DPI.
- **Hit testing**: the scene keeps a spatial index (R-tree, `rstar`) of selectable objects, so a click
  maps straight back to the model object (axis, plot, point, legend entry).
- **3D**: a separate wgpu pipeline for interactive 3D. For vector export, a 3D view is rendered to
  depth-sorted 2D primitives (painter's algorithm), so 3D surfaces export as vectors too.

## 4. Technology choices

| Concern | Choice | Alternatives considered | Rationale |
|---|---|---|---|
| GUI | **egui / eframe** + `egui_dock` | iced, Slint, gpui, Xilem | Most mature pure-Rust option for tool-heavy apps. Fast iteration, wgpu backend, good docking. Custom widgets are easy. |
| GPU | **wgpu** | — | Cross-platform (Metal, Vulkan, DX12), shared with egui |
| 2D vector rendering | **vello** (GPU), **vello_cpu / tiny-skia** (CPU) | lyon tessellation | High-quality antialiasing, the same path model on GPU and CPU |
| Text | **parley** + **skrifa/swash**, **fontdb** | cosmic-text | Rich text layout with shaping and identical metrics on all backends |
| Math labels | Own LaTeX-subset layout in `novaplot-text`; later optionally `typst` as a library | MathJax (not Rust) | Pure Rust. Typst is pure Rust but heavy, so it would be an opt-in feature. |
| PDF | own writer (`pdf.rs`, `deflate.rs`) | krilla (used until wave26) | krilla spent 93 % of export time in zlib level 6; text is outlined anyway |
| Spreadsheet grid | Custom virtualized widget on egui | egui_extras::TableBuilder | Needs 10⁷ rows, in-cell editing and column header widgets |
| Linear algebra | **faer** (+ nalgebra where convenient) | ndarray-linalg (needs LAPACK) | Pure Rust, very fast dense LA |
| Optimization / fitting | Own Levenberg–Marquardt / trust-region on faer; `argmin` for general optimizers | levenberg-marquardt crate | Full control over bounds, weights, covariance output |
| Statistics | **statrs** + own implementations | — | Distributions; tests implemented and validated against R/NIST |
| FFT | **rustfft** / **realfft** | — | Pure Rust, SIMD |
| Expression language | Own parser (`chumsky` or hand-written Pratt), vectorized evaluator | evalexpr, meval | Need column refs, units, vector semantics, good error messages |
| Units | own small unit system, optionally `uom` for compile-time checks | — | Runtime units from column metadata |
| Scripting | **Rhai** | mlua (C dependency), WASM | Pure Rust, sandboxable, simple syntax |
| Plugins (later) | **wasmtime** (WASM components) | dynamic libs | Safe, cross-platform, language-agnostic |
| Parallelism | **rayon**, background job queue | — | |
| Serialization | **serde** + JSON (manifest), Arrow IPC (data) | bincode | Readable, diffable manifest. Fast data. |
| Excel | **calamine** (read), **rust_xlsxwriter** (write) | — | Pure Rust |
| Parquet / Arrow | **arrow-rs**, **parquet** | — | |
| HDF5 / NetCDF | pure-Rust reader (evaluate `hdf5-pure`-style crates); fall back to `hdf5` C bindings behind a feature flag | — | **Risk**: pure-Rust HDF5 support is immature |
| MATLAB | `matfile` (v5); v7.3 is HDF5 | — | |

## 5. Layout of the GUI crate

`novaplot-gui` is split so that one work package touches one file (roadmap F-0). No source file
is above 2500 lines; a new concern gets a new file.

```
app/            the main window (`NovaplotApp`); `mod.rs` holds the state and one frame
  startup.rs      environment options for screenshots and demo states
  menus.rs        menu bar, toolbar, status bar, which commands are available
  panels.rs       project panel, inspector panel, format popup, command palette
  windows.rs      save confirmation, recovery, About, AI access
  tabs.rs         opening and following document tabs; viewer.rs draws them
  canvas.rs       the workspace canvas with document frames (§5.8)
  documents.rs    document area, file drops, paste outside worksheets, find, issue reports
  dialogs.rs      shows the dialogs and runs what they ask for
  run.rs          runs a command of the registry (`Cmd`)
  actions.rs      applies the actions collected during the UI pass, including drops
  presentation.rs presentation view;  mcp_host.rs serves AI clients from the window
  helpers.rs      free helper functions
  testkit.rs      test kit: the window on a project, frames with input, gestures
  tests/<topic>.rs  tests of the main window, one file per topic
mcp/            MCP server; `mod.rs` holds the protocol, `Host`, file access, resources
  schema.rs       the tool list with every input schema
  args.rs         reading and checking arguments, JSON forms of results
  tools/<group>.rs  the tools: project, windows (window, get_messages), objects, sheets,
                  files, graphs (… copy_objects), analysis, workspace (folders,
                  arrange_frames, templates); project has get/set_preferences
                  (incl. keyboard shortcuts)
  context.rs      GUI state a command reads (graph parts, active workbook and its column
                  selection, rows, front document, shown folder): `select`, and `context`
                  of `run_command` / `list_commands`
  batch.rs        `run_batch`;  server.rs  headless server and the window's endpoint
  tests/<group>.rs  tests per tool group; tests/coverage.rs checks that every command runs
                  headless or names the tool with its effect, "attached" or why it is n/a
graph_view/     the graph canvas: `mod.rs` (state, events, `show`), raster.rs (cached
                layers), edit.rs (drags, arrow keys, drawing and zoom tools), tests.rs
workbook_view/  the worksheet grid and its tests
```

Inside `app/`, `mcp/` and `graph_view/` the files are child modules that share the private
state of their parent (`use super::*`); items another file needs are `pub(super)`. The window
state stays private to `app`.

**GUI tests** send the gesture a user makes and check the project afterwards. The test kit
(`app::testkit`) builds the window without autosave and MCP (`test_app`, `empty_app`,
`app_on`), runs frames with input (`run_frame`, `frame`), finds what is drawn (`texts`,
`text_rect`, `find_text`) and makes gestures (`click_at`, `right_click_at`, `pointer_drag`,
`keys`, `type_text`, `drop_files`, `click_tab`, `click_panel_entry`). Tests outside `app` reach
the project through `session` and `session_mut` and run commands with `command`.

### 5.0 Operation pane (analysis dialogs)

`op_host.rs` (`OpPane`) is the one host of the analysis dialogs (F-8); `app/op_pane.rs` opens
it and runs what it asks for. It is docked at the side of the document (a right panel inside
the inspector), not floating over it. It shows the input sheet and columns, an options form
generated from the operation's `Inspect` schema (`options_form`; `Operation::option_relevant`
hides options the current choice does not use; an operation with special needs implements
`OpForm` and is returned by `form_for`), a live preview of input and result computed by a
preview job (F-3) whenever inputs, options or the data change, warnings and the error banner,
and the main button. Opened on a curve (its context menu) it takes the curve's sheet, Y and X
columns and the visible X range of its layer or the data-cursor range
(`Session::curve_inputs`), and "Add result to this graph" runs
`Session::run_operation_into_layer` (the new column drawn into the curve's layer, one undo
step); the window keeps the outcome for the results panel (`results_panel.rs`, View ›
Results: message, warnings, result sheets as tables, Copy as table); on a worksheet the selected column; on a result ("Change parameters…",
`record_of_column`) the record, whose result the main button replaces in place. Options of a
successful run are remembered (`prefs.set_last_options(op, …)`) and used the next time.
Porting a dialog (QOL-06a…i): delete its dialog file and its block in `app/dialogs.rs`; the
command opens `open_op_pane("<op id>")`; add `option_relevant` where options depend on a
choice, and an `OpForm` only where the generated form cannot do.

### 5.0a Fit workbench

The state of fitting one curve is `Session::fit_workbench` (`novaplot_session::fit_workbench`,
outside the project): the curve (`FitTarget` by graph id, layer,
plot), the current `FitRequest`, the table of tried fits (`FitTrial` rows) and the row shown.
`Session::fit_try` fits without changing anything; `fit_keep` writes a tried fit (report,
curve sheet, curve plot; one undo step, no refit); `fit_plot` is both. The workbench API:
`workbench_open`, `workbench_try` (or `workbench_try_in_background`, a preview job),
`workbench_keep`, `workbench_remove`, `workbench_close`, `FitWorkbench::best_by_aic`. MCP
`fit_plot` with `try` / `keep` uses the same table; MCP `fit_workbench` reads it and calls the
other workbench operations (remove, show, duplicate, exclude points, start values, refit,
copy, close). The window shows it in `Tab::Fit`
(`fit_view.rs`): a bar on top (mode, data, model picker, auto fit, Fit), the curve with
residuals in the middle, a side bar (formula, fit options, parameters, results) and the table
of fits below, as egui panels inside the tab, filled by QOL-01…05; `app/fit_workbench.rs` handles its events. The floating fit dialog
keeps working until the panels replace it. Fit by hand (QOL-03) is `fit_handles.rs`: a table of
parameter names gives a model its handles (`hand_model`, `HandModel::drag`, slider ranges);
Where a kept fit goes is `FitWorkbench::destination`, stored in the record as
`FitOptions::destination` (`FitDestination`: the data's book, a new book via
`Operation::new_book`, or also per-row fit and residual columns appended to the data sheet via
`Operation::append_columns`); a rerun writes them in place, and `Session::fit_record_places`
says where they are. `FitWorkbench::excluded` lists points left out, masked in a copy of the project for the fit.
The graph view paints the start curve, range, exclusions and current result over the source
plot. Handle and range drags commit on release. The gesture edits share the Undo timeline
while the workbench is open and leave the project's saved state unchanged.

### 5.1 Command registry

`commands.rs` is the one table of user actions (`COMMANDS`). Per command it holds:

| Field | Meaning | Built from it |
|---|---|---|
| `id`, `label`, `description`, shortcuts, `status` | identity and texts | palette, tooltips, help page, MCP `list_commands` |
| `places` | menu, group and optional submenu; several places allowed, the first is the main one | menu bar (`Menu::items`), help sections |
| `icon` | an id; the picture is in `Icon::glyph` | toolbar; a new icon set changes one function |
| `toolbar` | fixed or context part, with a group | `commands::toolbar(front)` |
| `scope` | worksheet, graph, elsewhere | context part of the toolbar; which of two commands with one shortcut runs (`runs_on_shortcut`) |
| `needs` | active graph or workbook, selected plot or axis, … | `availability::availability`, the single check for menus, toolbar, palette and MCP, which also gives the reason |
| `context` | kinds of graph parts, group, optional submenu | right-click menus (`commands::context_groups`) |
| `frequent` | used often | must have a shortcut; candidates for the mini toolbar |

Within a menu group, commands stand in table order. A scope never switches a shortcut off: a
command with a narrower scope still runs elsewhere unless another command has that shortcut
there. Tests in `commands.rs` keep ids and shortcuts stable against `tests/data/commands.txt`,
and check that every command is reachable from a menu.

### 5.2 Notices

`novaplot_session::notice::Notice` is what an operation tells the user: level (info, success,
warning, error), text, hint, the object it is about and the command it came from. Operations
keep returning `OpResult` (a sentence or an error sentence); `Notice::error` looks up the hint
from the wording of the error (`HINTS`), so hints are added in one place and the window and
MCP (`with_hint`) show the same one.

The window decides where a notice appears: an error of a dialog is drawn in the dialog
(`notices::banner`) and the dialog stays open; a warning or error from anywhere else is a
toast at the bottom of the document area; every notice is kept in the list behind the status
bar (last one, with level icon) and View › Messages (all, selectable, a click selects the
target).

### 5.3 Selection

**Objects.** `Session::selection` is the primary selected object of the active graph (what the
inspector shows and single-object commands act on); `Session::also_selected` holds the other
selected objects of that graph. `selected()` lists all, `select_all` and `toggle_select` change
the set, `select` leaves one. Acting on all, each as one undo step:

| What | How |
|---|---|
| Inspector and popup edits | `set_property_selected`: the same relative part and key with a compatible editor across the selected objects; mergeable |
| Delete, Duplicate | `edit.delete`, `edit.duplicate` (the copies are selected) |
| Copy, paste | `copy_objects`, `paste_objects`; the system clipboard holds a JSON list (`GraphObject::list_to_text`) |
| Paste format | every selected object of the copied type |
| Arrow keys | the canvas sends one move per part with a shared merge key |

Changes made on the canvas (drags, arrow keys) set positions and go to one object only
(`Action::SetOne`). Undo steps store the whole selection and restore it; an edit that moves
the selection leaves one object selected unless it sets the others itself; objects that no
longer exist are dropped.

**Rows.** `Session::row_selection` holds the selected rows of one sheet (`RowSelection`: sheet
name, rows ascending, and the plot they were picked on, if any). The worksheet writes it
(`select_rows`), picking points on a graph will (`select_points`); graphs ring the points of
those rows on every plot of the sheet. It is pruned when rows or the sheet go away.

**Rectangles** (for box selection): `novaplot_render::objects_in_rect` and
`BuiltScene::paths_in_rect` give the objects drawn completely inside a rectangle;
`cursor::points_in_rect` gives the data points inside it with their worksheet rows.

The workspace highlight rules cover hover, selection, data lineage, dimming and frame navigation. [Highlighting in the workspace](design/highlighting.md)

The inspector pins ordered property paths from the selected type's schema, including child fields and plot-family overrides. Its section choices are shared by object kind in the window preferences. The schema inventory lists the essentials for each object. [Inspector settings](design/inspector.md)

### 5.4 Preferences

`novaplot_session::prefs` holds the user's settings (`Preferences`) and their file
(`PrefsStore`, `~/.novaplot/settings.json`). The settings a user chooses are properties
(`inspectable!`), so the preferences page (`prefs_view`), its search, tooltips and the MCP
tools `get_preferences` / `set_preferences` are generated from the one description. Other
areas of the file are filled by code: `recent_files`, `last_options` (per operation or
command id), `import` (per extension or folder) and `window` (layout), all free-form JSON
owned by their user.

Rules of the store: unknown keys are kept; a save writes only the keys changed here since the
file was read (two windows and the `--mcp-attach` bridge do not overwrite each other); writes
go through a temporary file; an unreadable file is moved aside; older formats are migrated
once (`version` in the file, fixtures in the tests). `Session::prefs` is in memory unless the
window opens the file, so tests, screenshot runs and headless sessions never write it. The
window applies changed preferences at the start of each frame (`follow_prefs`) and writes the
file a moment after the last change and at exit.

### 5.5 Look: design tokens

`novaplot_gui::theme` holds the style "Lab" as data: `Tokens` (surfaces `window`, `panel`,
`raised`, `border`; `text`, `muted`; canvas `surround`; `accent` with `on_accent`, `selection`,
`link`; states `error`, `warning`, `success`, `info`; `radius`, `border_width`, `grid`,
`control`) and `Tokens::area(Area)` for the colours of data, graphs, analysis, statistics and
drawing. `Tokens::of(dark, Look { accent, density })` builds them; `set_look(ctx, look)` stores
the look and sets egui's visuals of both themes from the tokens; `tokens(ctx)` returns the ones
in effect. Rules:

- GUI code writes no colour of its own (colours of the figure excepted): it reads `tokens(ui.ctx())`
  or the visuals, which are set from the tokens. With only `&Visuals` at hand,
  `Tokens::for_visuals` gives surfaces and states.
- Text colours are made readable when the tokens are built (`readable`: moved towards the text
  colour until the contrast is 4.5 : 1 on every surface), so every accent preset passes the
  contrast tests; a new token for text goes into `tokens_are_readable_for_every_look`.
- The main action of a dialog is `DialogKeys::main_button` (drawn with `theme::primary`).
- `grid` and `control` are stated but not yet applied to egui's spacing; that restyling, the
  tab stripes and the icon tints are QOL-104 (delegated), the settings for accent and density
  QOL-105.

### 5.6 Icons

One icon set: Phosphor, regular weight (MIT), bundled as a font by the crate `egui-phosphor`
(MIT OR Apache-2.0) and installed by `icons::install` behind the text font, so an icon is a
character that can stand in any label. The icon of a command is its `Icon` id in the registry
(`Icon::glyph` maps it to the font); every other icon is a named constant `IC_…` in
`novaplot_gui::icons` (graph, workbook, search, eye, notice levels, …). Views write no glyphs of
their own; a test checks that every icon is in the font and that no two toolbar buttons share
a picture. A new command icon is one variant of `Icon` plus its line in `glyph`.

### 5.7 Built-in values and styles (F-11)

- **Built-in value** of a property: the value at the same path in a new graph
  (`Graph::default()`) if that part exists there and has the same type, else the `Default` of
  the object's type (`Inspect::default_value`, generated by `inspectable!` for every type with
  a `Default`; `None` otherwise). `novaplot_session::styles::builtin_value`;
  `Session::reset_properties` sets it (one undo step); the inspector offers it on a right-click
  on a property label. Generated texts need no extra state: an empty axis title or plot name
  is generated from the data (smart labels, QOL-25), so its reset makes it follow the data again.
- **Style** (`novaplot_core::style::Style`): a named list of (relative path, type, key, value),
  the values of an object tree that differ from the built-in ones, without the content keys
  (`CONTENT_KEYS`: names, texts, data columns). `Style::capture_against(name, graph,
  Some(&Graph::default()), …)` takes it; `Style::apply` sets each entry whose path exists with
  the same type and skips the rest (plots by index: a style taken from a graph with two plots
  styles the first two plots of another). Paths are written as text in files.
- **Where styles live**: the user's default for new graphs in the preferences
  (`Preferences::default_style`, applied by `style_new_graph` after the font preference and
  after the plots of a new graph are in), named styles of the project in `Project::styles`
  (manifest `styles`, optional, no format change), presets as JSON files in
  `crates/novaplot-session/data/styles/`, generated by a test from code
  (`NOVAPLOT_UPDATE_STYLES=1 cargo test -p novaplot-session preset`).
- **Commands and MCP**: Format › Styles › Save style as my default / Use the built-in style for
  new graphs (`format.save_default_style`, `format.clear_default_style`); MCP `apply_style`
  (apply a project style or preset to a graph or all graphs, or keep a graph's style in the
  project). The style manager, Apply to all graphs and Scale all fonts in the window are QOL-20.

### 5.8 Workspace: frames on a canvas (WS-1…WS-7)

Documents are not tabs: each project folder is a workspace, an unbounded canvas on which its
workbooks, graphs and (WS-3) notes are *frames* (roadmap A8). The dock (`egui_dock`) remains for
tool pages only: one `Tab::Workspace` showing the canvas of `NovaplotApp::current_folder`, plus
Fit, Help, Preferences and Start; its tab bar is hidden while the workspace is the only tab.

- **Model** (`novaplot-core::doc`): `DocInfo::frame: Option<Frame>`, `Frame { rect: [i32; 4]
  (x, y, w, h in canvas units = points at 100 %), state: FrameState, z: u32 }`,
  `FrameState { Normal, Minimized, Maximized, Hidden }` (default `Normal`). `None` means not placed
  yet: the session places it at the next free spot of its folder when it is shown. A workbook's
  frame is on the `DocInfo` of its first sheet (like its folder); the sheets are switched inside
  the frame.
- **Saving:** project format 4; the migration 3 → 4 leaves `frame` unset (placed on load in a
  grid). Moving, resizing, arranging, closing and reopening frames each record one project
  snapshot for the whole interaction. Raising, minimising and maximising open frames are
  navigation. Saving writes the live stacking order and display state. Undo, redo and history
  jumps keep both for frames that stay open in the same folder. A frame that reappears uses
  its recorded defaults.
- **View state** (pan, zoom per folder) is window state, not project data.
- **Session API** (`novaplot-session/src/frames.rs`): `place_frames(folder)`, `move_frame(doc,
  rect)`, `raise_frame(doc)`, `set_frame_state(doc, state)`, `close_frames`, `show_all_frames`,
  `frames_in(folder)`, and in `frame_layout.rs` `arrange_frames(folder, FrameArrange, docs,
  area)` (cascade, tile, by type, align, distribute in a given area, one undo step); MCP
  and GUI use only these. The window passes its visible canvas area and its frame selection;
  the MCP tool `arrange_frames` passes `area` and `docs`.
- **Window code:** `app/canvas.rs` (pan, zoom, frames, title bars, resize) draws each frame's
  contents with the same code the tab viewer used (`viewer.rs`). `NovaplotApp::open(tab)` shows
  the document's folder, un-hides and raises its frame; `is_open(tab)` is "frame shown".
- **Snapping** (`app/canvas_snap.rs`, a pure function of rectangles): a moved or resized frame
  snaps per axis to the edges, centres, the arranging gap and (resizing) the width or height of
  the other normal frames of the folder; the drag keeps the unsnapped rectangle, the snapped one
  is drawn with guides and stored at the end (Alt or the preference `snap_frames` turn it off).
- **Zoom ranges** (30 %–400 %, a zoom step across 100 % stops there): below 100 % the frames are a
  picture on a layer with the canvas transform (a click raises, a drag moves); at 100 % they are
  drawn in screen space and fully interactive; above 100 % (`app/canvas_zoom.rs`) they are drawn
  in screen space as at 100 %, at their zoomed size, and stay interactive. Not a scaled picture:
  a graph's page fits the larger body and is rasterised at that size (its `ViewState` does not
  change); a sheet's text size is multiplied by the canvas zoom for that pass only and put back
  afterwards (not saved, no undo step). Title bars and resize grips keep their screen size;
  drags on them are divided by the zoom. Maximised and minimised frames are not scaled. Zoom to
  fit and Zoom to selection fit at most 100 %.
- **Gestures:** the wheel, two-finger scroll, pinch and Ctrl/⌘+wheel pan or zoom the canvas,
  over the empty canvas and over frames. Only a workbook or note that is selected
  (`CanvasState::selected`) or focused (`CanvasState::focused`, the frame last clicked into) gets
  them at 100 % or more; graphs never do (their page view zooms by command only). A gesture the canvas
  took stays with it until no scroll came for `GESTURE_LATCH` seconds. A click on the empty
  canvas clears the frame selection, the focused frame, the selected graph parts and the
  selected worksheet rows. Title-bar buttons have ids of their own frame, not automatic ids: a
  press raises the frame and so changes the drawing order before the release.
- **Canvas mode vs detail mode** (`app/canvas_mode.rs`): a window is in canvas mode while its
  front page is the workspace (or split view) and no frame of the shown folder is maximised;
  detail mode is a maximised frame, a document window or a plain document page. The canvas
  arranges: graphs in normal frames are view-only for the pass (`ViewState::read_only` and the
  Select tool set before the frame's contents are drawn and put back afterwards, never stored);
  a click on the body selects and raises the frame, a double-click maximises it, a drag does
  nothing; the hint "Double-click to edit (maximise)" shows once per frame. Workbooks and notes
  stay editable in their frames. Entering canvas mode clears the selected graph parts
  (`Action::SelectNone`), so keys, menus and commands act on nothing hidden; their
  availability follows from that selection, without checks of their own.
- **Canvas inspector** (`canvas_inspector.rs`): in canvas mode the inspector shows the canvas as
  one object instead of the graph or sheet inspector: its contents ("N graphs, M workbooks, K
  notes") and the presentation order of its graphs (`Project::presentation_order`). A number per
  graph sets its own `Graph::presentation_order` through `Session::set_property` (undoable, the
  same property MCP sets); Up/Down number all graphs of the folder and "Automatic order" clears
  the numbers, each one undo step (`Session::set_presentation_order`). Rows select and raise
  frames, a double-click maximises. The panel is narrower in canvas mode (its own panel id, so
  its width is remembered apart from the detail-mode width).
- **Explorer** (`app/explorer/`, WS-10 `docs/design/explorer.md`): one tree — project root,
  folders, the documents filed or linked in each folder (`view::document_rows`), their parts
  (`parts.rs`: sheets, layers of multi-layer graphs, plots). `tree.rs` draws rows with indent
  guides and reserved fold space; the canvas folder (`current_folder`) is named in the canvas
  line and marked with open icon, bold name and accent bar, never with the selection
  highlight; it and its ancestors open whenever it changes. A click on a folder shows its
  canvas (`FolderOp::Show`). "All workbooks" (`all_data.rs`, flag `WindowState::all_data`) is
  a list mode from the ⋯ menu, not a tree entry. Rows of documents without a visible frame on
  the canvas of the folder **the row is under** (no frame, or `Hidden`; minimised counts as
  visible) are weak and italic with the detail "not on canvas"; gestures are those of other
  rows (double-click opens, `NovaplotApp::open`). The search (`search.rs`, `tree_hits`) filters
  the tree without flattening it; `nav.rs` handles the keys from the rows drawn in the last
  frame (cursor: `panel_item`, or `WindowState::nav_folder` for a folder row).
- **Block diagram later (WS-7):** connectors between frames are drawn in their own layer from
  the session's dependency information (plot sources, operation records); frames keep stable
  `DocId`s, so the canvas needs no change of the model for it.

## 6. Quality strategy

- **Numerical validation**: fitting and statistics are tested against NIST StRD reference datasets
  (linear and nonlinear regression, ANOVA, univariate) and cross-checked against R/SciPy outputs
  stored as fixtures.
- **Visual regression tests**: render reference graphs headlessly to PNG and SVG, then compare with
  stored snapshots (perceptual diff tolerance).
- **Property tests** (`proptest`): command apply/undo round-trips, project save/load round-trips,
  and expression evaluator invariants.
- **Benchmarks** (`criterion`): import throughput, render frame time at 10⁶/10⁷ points, fit time.
- **CI**: Windows, macOS and Linux builds, `clippy -D warnings`, `cargo deny` (licenses, advisories).
- **Licensing**: keep all dependencies MIT/Apache-2.0 compatible.
