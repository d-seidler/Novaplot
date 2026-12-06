# Novaplot — Roadmap

Function IDs refer to [FUNCTIONS.md](FUNCTIONS.md). The phases are broken down into work packages in
[WORKPACKAGES.md](WORKPACKAGES.md). Effort is given in **person-months (PM)**
for one experienced Rust developer. Treat these as rough sizing, not commitments.

**Priority rule (2026-11-11):** quality of life comes before new features. Novaplot already has
more analysis tools, plot types and file formats than most users will touch; what decides whether
a scientist or engineer stays with it is how few steps the everyday loop takes: get data in, look
at it, fit or analyse it, make the figure, export it, repeat with the next file. Work is taken
from [Priority A](#priority-a-quality-of-life) top to bottom. Open feature items of the phases
below are only started when they unblock a Priority A package or when a user asks for them.

A package counts as quality of life when it makes something that already works faster, more
visible or more forgiving. It counts as a feature when it adds a new kind of analysis, plot or
file format.

---

## Priority A: Quality of life

Findings from walking through the app as a user on 2026-11-11 (main window, worksheet, plot
setup, fit dialog, analysis and import dialogs). IDs `QOL-nn` are work packages; "Covers" names
the FUNCTIONS.md IDs they complete. Sizes as in WORKPACKAGES.md (S ≤ ~300 lines, M ≤ ~800).

### Next up (prioritised 2026-12-04)

- Use the [undo interaction audit](design/undo-audit-2026-12.md) for the next history design.

The order the next waves are taken from. Done work is in [ROADMAP_DONE.md](ROADMAP_DONE.md);
details of each item are in its row below or in the linked design note. Size = delegation class.

**P1: reliability and the everyday loop**
1. ~~**N-1** flaky window tests and test time; **N-3** `cargo deny` in CI (licences, advisories) (M)~~ — done 2026-12-04
2. ~~**O-3** fit as an operation with a record (refit on data change, one record for workbench,
   dialog and peak fit) (L)~~ (done) → ~~**O-4** records in the dependency graph (L)~~ (done) → then ~~**QOL-12**
   reload from file (L)~~ (done). ~~Global and surface fits in the workbench (L)~~ — done 2026-12-05.
3. ~~**SI-16 + SI-15** disabled commands say why; palette ranked by context (M)~~ — done
4. ~~**SI-12** column roles guessed on import and paste (M)~~ (done)
5. ~~**SI-02 + SI-04** a selected plot shows its relatives; focus one panel or layer (M)~~ done
6. ~~**SI-05 + SI-08** step through maximised frames; column drops that know their target (M)~~ done
7. ~~**QOL-13** clone a graph (or workbook with its graphs) with new data (M)~~ — done
8. ~~**QOL-33** formula help (autocomplete, live result, error position) (M)~~ (done)

- [x] **QOL-06 quality** control charts and process capability in the operation pane (M), completed 2026-11-21
- ~~**QOL-41a analysis part** progress and cancellation in long analyses and batch graph export (M)~~ — done

**P2: figures and polish**
- **Styles follow-ups**: saved styles match plots by role, generated labels have an explicit
  data link, and scaling can include bar outlines and symbol sizes.
9. ~~**N-6** visual regression gallery (50 reference figures) (M)~~ — done
10. ~~**QOL-21** mini toolbar at the selection (M)~~ (done); ~~**QOL-26 rest** snap guides and panel labels (M)~~ — done
11. **Issue follow-ups from 0.0.5:** ~~h/k/l columns that survive a peak-table re-run (#14),
    Find-pole callout text placed off the radial labels (#15), SmartLab `.asc` and a
    φ×χ matrix sheet from multi-block RAS files (#12)~~ (done; binary SmartLab `.raw` stays
    out), reference tests with real MATLAB/SciPy MAT files once the user supplies them (#13),
    ~~Unicode-normalised name lookups and portable project settings (#20)~~ (done)
12. ~~**SI-01** linked hover~~ done; ~~**SI-07** drops onto canvas frames (M)~~ done; ~~**SI-13** plot advice~~ done
13. **QOL-70 rest** drag rows; **QOL-43** project panel; ~~**WS-8d** sources grouped (S–M)~~ (done)
10. **QOL-21** mini toolbar at the selection (M); **QOL-26 rest** snap guides and panel labels (M)
11. **Issue follow-ups from 0.0.5:** h/k/l columns that survive a peak-table re-run (#14),
    Find-pole callout text placed off the radial labels (#15), SmartLab `.asc`/`.raw` and a
    φ×χ matrix sheet from multi-block RAS files (#12), reference tests with real MATLAB/SciPy
    MAT files once the user supplies them (#13),
    ~~Unicode-normalised name lookups and portable project settings (#20)~~ (done)
12. ~~**SI-01** linked hover~~ (done); ~~**SI-07** drops onto canvas frames~~ (done); **SI-13** plot advice (M)
13. ~~**QOL-70 rest** drag rows~~ (done); **QOL-43** project panel; ~~**WS-8d** sources grouped (S–M)~~ (done)
12. ~~**SI-01** linked hover~~ (done); **SI-13** plot advice (M)
13. **QOL-70 rest** drag rows; **QOL-43** project panel; ~~**WS-8d** sources grouped (S–M)~~ (done)
13. **QOL-70 rest** drag rows; ~~**QOL-43** project panel~~ (done); ~~**WS-8d** sources grouped (S–M)~~ (done)

**P3: later**
14. ~~**SI-03, SI-09, SI-10, SI-11, SI-14, SI-17, SI-18, SI-20**~~ (A9, done), **QOL-81** print, **QOL-24** drag a
    graph out of the window, **O-5** typed command arguments, ~~**O-6** sheet view format bump~~ (done),
    **N-2** undo memory, ~~**N-5** Windows/Linux screenshot runs~~ (done), ~~**N-7** numerical reference checks~~ (done),
    **WS-7** block diagram

### A1. See the result while you choose (fit and analysis)

| WP | Package | Covers | Size |
|---|---|---|---|
| QOL-06 quality — done | Control charts and process capability open in the operation pane with a live report preview. Change parameters updates the result and graph in place. | STA-14 (part) | M |

### A2. From file to figure in one step

| WP | Package | Problem today | Covers | Size |
|---|---|---|---|---|
| QOL-12 — done | **Reload from file**: workbooks remember their source; Reload (and optional watch for changes) re-reads it and everything downstream (formulas, fits, graphs) updates. Replace data file… swaps in another file with the same layout. | A re-measured file is imported again and every plot is rebuilt by hand. | PRJ-05 | M |
| QOL-13 — done | **Clone with new data**: duplicate a graph (or a whole workbook with its graphs and analyses) onto another sheet or file with the same columns. | The same figure for the next sample is rebuilt from scratch. | PLT-07, AUT-05 (part) | S |

### A3. Figures that look right without hand work

| WP | Package | Problem today | Covers | Size |
|---|---|---|---|---|
| QOL-21 — done | **Mini toolbar at the selection**: common curve, axis, text and layer properties in a clear region of the graph view. Drag the grip to remember a position for each kind of part, or dock it above the graph. | Common changes need the inspector or the format popup. | UX-07, UX-15 | M |
| QOL-23 | **Preferences** with search (store and page shell: F-2): theme, default style, fonts, decimal separator, autosave interval, default export format and DPI, default import behaviour; saved across sessions. Shortcut editor on the same page. | There is no settings page; choices are made again in every session. | UX-14, UX-08 | M |
| QOL-24 | **Copy graph as picture** (`Ctrl/⌘+C` on a graph: PNG and vector on the clipboard) and drag a graph tab out of the window into Word, PowerPoint or a file manager. Export remembers the last folder, format and size per project. Copy as picture is done (QOL-55); open: drag out and the export memory (after F-2). | Getting a figure into a document goes through the export dialog or Send to Office. | EXP-05 | S |
| QOL-26 — done | **Alignment aids**: snap guides when moving texts, legends, insets and panels (edges, centres, equal gaps); Align and Distribute commands; a panel grid builder with automatic (a), (b), (c) labels. | Layout is by eye or by typing percentages. | LAY-02, GFX-10 | M |

### A4. A worksheet you can read and trust

| WP | Package | Problem today | Covers | Size |
|---|---|---|---|---|
| QOL-32 — part done | **Column at a glance**: a sparkline row under the header rows and a column summary (n, min, max, mean, missing) on hover; frozen header rows and first column while scrolling; auto column width on double-click. | A wide or long sheet has to be plotted to be understood. | DAT-14 (part) | S |
| QOL-33 — done (drag-fill for series out of scope) | **Formula help**: autocomplete for functions and column names, the result of the first rows shown while typing, error position marked in the formula; fill down/right and drag-fill for series. | The formula dialog reports errors but does not complete or mark them. | DAT-07, DAT-08 | S |

### A5. Feedback and finding things

| WP | Package | Problem today | Covers | Size |
|---|---|---|---|---|
| QOL-41 → F-3 — part done | **Progress and cancel** for anything above 0.3 s (import, fits, CWT, kriging, ARIMA, export of all graphs): progress in the status bar, Cancel, the window stays usable. F-3 and the QOL-41a analysis and export work are done. The I/O part is tracked separately. | Long operations block the window. | — | M |
| QOL-43 | **Project panel for real projects** (folders in the model: F-9): folders (done: WS-2 explorer), search, multi-select, graph thumbnails on hover, "Go to data" from a plot and "Show graphs using this column" from a column. | Flat lists of workbooks and graphs. | PRJ-03, PRJ-09 | M |
| QOL-41 → F-3 — part done | **Progress and cancel** for anything above 0.3 s (import, fits, CWT, kriging, export of all graphs): progress in the status bar, Cancel, the window stays usable. Done in the main session as F-3; delegated rest: QOL-41a, cancel and progress points inside the long algorithms (analysis, io). | Long operations block the window. | — | M |
| QOL-43 | ~~**Project panel for real projects**~~ (done): folder tree and search, multi-select and batch actions, graph previews on hover, navigation between plots and columns. | WS-2 explorer and SI-02 data flow. | PRJ-03, PRJ-09 | M |

### A6. Interactions users expect

Gestures that people try without thinking, because every spreadsheet, drawing or plotting
program has taught them, and that do nothing or something else today. Checked against the
event handling in `graph_view`, `workbook_view`, `app` and the dialogs on 2026-11-11.
Most are small; together they decide whether the program feels finished.

**In the worksheet**

| WP | What the user does | What they expect | Today |
|---|---|---|---|
| QOL-70 — done | Drags a selected row number, or sorts by clicking a header arrow | Rows move; a second click reverses the sort | Selected rows move to the insertion line. Header arrows sort (see QOL-31). |

**Second pass (same method, 2026-11-11)**

| WP | What the user does | What they expect | Today |
|---|---|---|---|
| QOL-81 | Presses `Ctrl/⌘+P` | The graph (or sheet) is printed, or a print preview opens | No print command |

### A7. Layout, icons and design style

Done (QOL-100 … QOL-105); the review and the design style "Lab" are kept in [ROADMAP_DONE.md](ROADMAP_DONE.md#a7-layout-icons-and-design-style).

### A8. Workspace: documents on a free canvas (requested 2026-11-20)

Each project folder has its own unbounded canvas with pan and zoom. Workbooks, graphs and notes
appear as frames that can be placed, sized, overlapped, minimised and maximised freely. The
Project Explorer shows the folder tree and a sortable list of the current folder's documents
(name, type, size, modified, comment).

**Decisions (main session, ARCHITECTURE.md §5.8):**
- **One canvas per folder.** Opening a folder in the project panel shows its canvas; a document
  is a *frame* on the canvas of its folder. Moving a document to another folder moves its frame.
- **Frames:** title bar (type icon, name, minimise, maximise, close), resize from edges and
  corners, z-order (click raises), states normal / minimised (title bar only, kept in a row at the
  bottom of the view) / maximised (fills the view, like one document today) / hidden (closed: the
  document stays in the project). Double-click on the title bar maximises.
- **Canvas:** unbounded, pan with middle or space+drag and two-finger scroll, zoom with
  `Ctrl/⌘`+wheel and pinch (30 %–100 %), "Zoom to fit all" and "Back to 100 %". Contents of
  frames are fully interactive at 100 %; below, they are drawn but a click only raises the frame.
- **Layout is part of the project** (`DocInfo::frame`: rect in canvas units, state, z), saved in
  project format 4 with a migration that places old projects' documents in a grid.
- **No document tabs.** The dock stays for tools only: the canvas is one dock tab ("Workspace"),
  and Fit workbench, Help, Preferences and Start open as dock tabs beside it; the tab bar is hidden
  while the workspace is the only tab. Tab commands become window commands (close, next/previous
  window, cascade, tile, arrange by type).
- **Later, keep in mind (WS-7):** the canvas is also a block diagram: data flows between frames
  (workbook → graph through plot sources, sheet → result through operation records) are drawn
  as connectors and can be edited by dragging. Frames therefore have stable ids (`DocId`), ports
  are derived from the session's dependency information, and the canvas draws in its own layer
  above the frames.

| ID | Package | Size |
|---|---|---|
| WS-8d — done | **Sources grouped, results filed with their data**: plot setup and operation pane list workbooks as Here / Used here / by folder (`plot_setup.rs`, operation pane); new result sheets of an operation or fit go to the home folder of their input sheet and get a reference in the shown folder (`app/tabs.rs` `file_new_documents`, session side where the sheet is made); new graphs stay in the shown folder | S |
| WS-7 (later) | **Block diagram**: connectors for plot sources and operation records between frames; drag from a column port onto a graph to add a plot, onto an operation block to run it; reroute a connector to change a plot's source | L |

### A9. Smart interaction (planned 2026-12-04)

Plan and reasons in [docs/design/smart-interaction.md](design/smart-interaction.md): linking and
highlighting, focusing, drag and drop, inferred defaults, context and discoverability. Hover,
emphasis, focus and history are view state (no undo step); every change to the project is one
undo step; switches that may surprise are in a new preference group "Interaction". Ordered by
priority, then dependency.

- [x] **P1** SI-16 Disabled commands say why: the availability reason in the disabled tooltip of menus, context menus, toolbar and palette (S) — see docs/design/smart-interaction.md §16
- [x] **P1** SI-15 Command palette ranked by availability, selected part, scope, recency and `frequent`; "For this selection" and "Recent" on an empty query (S) — see docs/design/smart-interaction.md §15
- [x] **P1** SI-02 A selected plot shows its relatives: its columns in every workbook frame, other plots of the same data outlined, "also in" status line; `plot.go_to_data`, `column.show_plots`; session `plots_using` (S) — see docs/design/smart-interaction.md §2
- [x] **P1** SI-04 Focus one panel or layer: view zooms to the layer with its labels, others veiled, PageUp/PageDown step panels, Esc back (S) — see docs/design/smart-interaction.md §4
- [x] **P1** SI-05 Step through frames while one is maximised, in presentation order, with "3 / 8" in the title bar (S) — see docs/design/smart-interaction.md §5
- [x] **P1** SI-08 Column drops that know the target: right axis → right-Y layer, curve → error column, legend → position, Shift → replace Y (S) — see docs/design/smart-interaction.md §8
- [x] **P1** SI-12 Column roles guessed on import and paste (error columns, labels, units from headers), visible and undoable, preference `guess_column_roles` (S) — see docs/design/smart-interaction.md §12
- [x] **P1** SI-01 Linked hover across graph, legend, worksheet and explorer in the related colour, across frames and windows, preference `link_hover`; test kit `hover_at` (M) — see docs/design/smart-interaction.md §1
- [x] **P1** SI-13 Plot advice from the data (grid → heatmap, angles → polar, decades → log, many units → panels) with reasons: chip in plot setup, `plot.smart` Quick plot, MCP `advise_plot`, preference `plot_advice` (M) — see docs/design/smart-interaction.md §13
- [x] **P1** SI-07 Drops onto view-only graph frames on the canvas and onto the empty canvas (new graph frame at the drop point) (M) — see docs/design/smart-interaction.md §7
- [ ] **P1** SI-13 Plot advice from the data (grid → heatmap, angles → polar, decades → log, many units → panels) with reasons: chip in plot setup, `plot.smart` Quick plot, MCP `advise_plot`, preference `plot_advice` (M) — see docs/design/smart-interaction.md §13
- [x] **P2** SI-03 Emphasis: veil everything but the selected plots or brushed rows, `view.emphasis`, preference `emphasis_dims` (S) — see docs/design/smart-interaction.md §3
- [x] **P2** SI-09 File drops that show their target while hovering; workbook frame → new sheet (Alt: append rows), folder row → import there (S) — see docs/design/smart-interaction.md §9
- [x] **P2** SI-17 Canvas and frame context menus from the registry (`P_CANVAS`, `P_FRAME`) (S) — see docs/design/smart-interaction.md §17
- [x] **P2** SI-19 Select similar: same kind, same style, same data (S) — see docs/design/smart-interaction.md §19
- [x] **P2** Styles follow-ups: named project styles match plots by kind and occurrence in each layer.
- [x] **P2** SI-06 Back / Forward through places (folder, maximised frame, focused panel, row jumped to) (M) — see docs/design/smart-interaction.md §6
- [x] **P2** SI-10 Swap panels of a grid and reorder layers by dragging, one undo step (M) — see docs/design/smart-interaction.md §10
- [x] **P2** SI-14 Next-step hints: notice actions from a `NEXT` rule table, dismissable per rule, preference `next_step_hints`, also in MCP results (M) — see docs/design/smart-interaction.md §14
- [x] **P2** SI-18 Hover previews of styles, plot types and colours on the user's graph, never an undo step, preference `hover_previews` (M) — see docs/design/smart-interaction.md §18
- [x] **P2** Project panel clicks: click selects, double-click shows the frame on the canvas (folder, restore, centre, flash; `view.show_on_canvas`), triple-click maximises it (`view.maximise_in_folder`) (M)
- [x] **P3** SI-20 Repeat the last offset when duplicating; Alt shows distances to the hovered object (after QOL-26) (S) — see docs/design/smart-interaction.md §20
- [x] **P3** SI-11 Live ghost preview of the drop result while dragging (M) — see docs/design/smart-interaction.md §11
- [x] **P2** WS-8d Sources grouped as Here / Used here / by folder in plot setup and the operation pane (with a sheet picker); new result sheets filed with their input's workbook and shown in the open folder as a reference; session `source_groups`, `file_new_results` (S) — see docs/design/data-flow.md §3

### Open work (consolidated 2026-11-15)

Everything still open in Priority A, from the tables above, the "Left open" notes of the
foundations and the reports of waves 1–3. The tables and F-sections stay as the record; this list
is what the next waves are taken from.

**Who does what.** A package is **agentic** when it fits a ten-line brief against an interface
that already exists, touches its own files (one dialog, panel, operation family or test file),
needs no new dependency and no change of the project format, and can be checked with session,
gesture and MCP tests. Everything else is **orchestrator** work in the main session: interfaces
that several packages build on, format bumps with migration, dependency and licence decisions,
review and merge of the waves, and checks in the running app (screenshots, walk-throughs,
measurements), which agents cannot do because they may not run the app.

#### Undo/redo (design 2026-12-05)

- [x] [Establish the undo correctness and performance baseline (S)](design/undo-redo.md#51-establish-the-baseline-s)
- [x] [Identify history steps and their authors (M)](design/undo-redo.md#52-identify-steps-and-their-authors-m)
- [x] [Commit related edits, job results and dependent outputs together (M)](design/undo-redo.md#53-commit-related-changes-together-m)
- [x] [Separate replay from navigation and saving (M)](design/undo-redo.md#54-separate-replay-from-navigation-and-saving-m)
- [x] [Share project structure across snapshots (L)](design/undo-redo.md#55-share-project-structure-l)
- [x] [Enforce and measure the retention budget for N-2 (M)](design/undo-redo.md#56-enforce-and-measure-the-retention-budget-m)

#### Orchestrator (main session)

| ID | Task | Why here | Unblocks |
|---|---|---|---|
| O-2 — done | **Output walk-through** (QOL-110, second half): after QOL-110a/b, run every analysis and fit tool in the app on the example data, select each part it added (`NOVAPLOT_SCREENSHOT`, `NOVAPLOT_SELECT`) and judge names, place in the object tree, which properties are shown and their help texts; each defect becomes an agentic follow-up. | Findings resolved. | QOL-110 closed |
| O-3 | **Fit as an operation with a record** (F-7 left open; **done**: operation `fit`, `Session::fit_compute` / `fit_commit`, global fit too; ODR and "fit all plots of the layer" stay unrecorded): `fit_compute` / `fit_commit`, re-run when the data change, refit keeps the start values, one record for workbench, dialog and peak fit. | Interface for all fit paths. | global and surface fit in the workbench, refit with old start values |
| O-4 — **done** (2026-12-05) | **Records in the dependency graph** (F-4, F-10 left open; **done**: records are nodes of the formula `DepGraph` with the row filters of their sheets; `Operation::watched` lets a fit watch every column of its plots): auto records as nodes of `DepGraph`; a filter change re-runs auto records; records follow renamed columns; inputs from a second sheet are watched. | Core of recalculation. | QOL-12, PRJ-04 view |
| O-5 — **done** (2026-12-05) | **Command arguments and conditions** (wave 2 report): commands that need a value (scale factor, digits, percent) take typed arguments, so menus, palette and `run_command` pass them the same way; availability conditions such as "project has styles". | Changes the command registry used by every package. | Scale all fonts through MCP, Delete style greyed out |
| O-6 — **done** (2026-12-05) | **Sheet view, format 7**: header-only freeze and the sort column and direction are stored with each sheet, with migration and fixtures. | Project format bump. | QOL-32 rest, QOL-31 follow-up |
| O-7 | **Dependencies**: (Finder open-document event done in 0.0.5, #21) print (QOL-81), dragging a graph out of the window (QOL-24). | Dependency and licence decisions. | QOL-80, QOL-81, QOL-24 |
| O-8 | **Each wave**: review, merge, full test run (not while the background release build of `dist/Novaplot.app` runs: together they took over 30 minutes), CHANGELOG and help, recording; then measure the exit criteria below. | — | — |

#### Agentic packages

Ready means the interface exists; otherwise the blocking task is named.

| Area | Package | Ready |
|---|---|---|
| Analysis | ~~**QOL-41a analysis part**: progress and cancel points in Levenberg–Marquardt, CWT, kriging, ARIMA (`novaplot-analysis`) and in Export all graphs.~~ | done |
| Analysis | ~~**Analyse-from-graph follow-ups**: the pane's preview honours the X range; a gesture test for the cursor range.~~ | done |
| Analysis | **QOL-110a rest**: [statistics output audit](design/output-audit-2026-12.md), including report units and multi-peak fits beyond eight colours. | done 2026-12-05 |
| Analysis | **QOL-110a/b, QOL-110c**: analysis and fit outputs, inspector origin gestures for all five families and Refit with the original start values. | done 2026-12-05 |
| Analysis | **O-2 findings** (walk-through 2026-11-15, screenshots with `NOVAPLOT_OP` / `NOVAPLOT_KEEP`): a result whose unit differs from the layer's Y unit (derivative mV/s, integral mV·s) is drawn on the same Y axis as the data and dwarfs it; it should go onto a second Y axis (or a new layer with linked X) — fixed (2026-11-15). The signal options Window and Detrend now use labelled choices in the form and in "Made by", with the original keys preserved in saved records — fixed. Decomposition makes two sheets named "Decompose1" and "Decomposition1"; one name should say report, the other data — fixed (2026-11-15). In the graph inspector the "Made by" box stands above the breadcrumb; it belongs below it — fixed (2026-11-15). The "Made by" box of a fit lists parameters without units — fixed (2026-11-15). | yes |
| Fit | **Global and surface fit in the workbench** with shared parameters, XYZ grid previews and recorded results. The docked tab replaces the floating fit dialog. | done 2026-12-05 |
| Worksheet | ~~**QOL-70 rest**: drag row numbers to move rows~~ (done). ~~**QOL-33** formula help~~ (done). | yes |
| Figures | **QOL-21** mini toolbar, **QOL-22** labelled toolbar (done), **QOL-26** alignment aids, **QOL-23 rest** shortcut editor (done). | yes |
| Figures | **Styles follow-ups**: named styles and new-graph defaults match plots by role; generated texts have a Follow the data flag; line-width scaling can include bar outlines and symbol sizes in the GUI and MCP. | done 2026-12-05 |
| Project | **QOL-13** clone with new data, **QOL-43** project panel folders and "Show graphs using this column". | yes |
| Project | ~~**QOL-12** reload from file: re-run all records of the sheet on the new data.~~ (done) | after O-4 |

#### Not yet planned (found 2026-11-15)

Steps that no package or phase covers yet; each needs a decision before it becomes a package.

| ID | Step | Who |
|---|---|---|
| N-1 | **Test stability and time**: two window tests fail now and then in full runs (`reshape_pane::replace_this_sheet_keeps_the_old_path`, `math_pane::normalize_then_change_parameters_in_place`); a full run takes up to 30 minutes when another build runs. Both press the main button of the operation pane right after its options changed, while a preview job may still run (about one failure in three full GUI runs on 2026-11-15): check whether Apply can use a stale preview. Find the timing dependence, mark or split the slow suites, and keep a time budget per suite. — flaky tests fixed (2026-11-15): the pane's main button moved down 20 px when a late preview replaced the spinner, so the click missed it. — done (2026-12-04): no failure in 2 × 120 looped runs of each test during a full GUI run, nor with previews delayed by 0–80 ms; the test kit now lets the pane's previews arrive before it measures or clicks (`await_previews`), so no preview can change the pane under a gesture. Slowest tests sped up without weaker checks (MCP bad-argument sweep on all cores, the operations audit with a prominence for the multi-peak fit, guide PDF built twice at once, e2e reference checks without a column copy per cell): GUI lib 31 s → 14 s, session lib 14 s → 3 s, guide 16 s → 4 s, e2e 9 s → 1 s (debug, full `cargo test --workspace`, macOS) | agentic (find), orchestrator (budget) |
| N-2 | **Undo memory on large data**: every undo step keeps a clone of the project; columns are copy-on-write, but a step that rewrites a 1 M-row column (sort, filter-based edits, reshape) keeps a full copy. Measure with 10⁶ and 10⁷ rows, then cap the history by memory or store large steps differently. | orchestrator |
| N-3 | **`cargo deny`** (licences and advisories) in CI: still open since Phase 0, more urgent with every dependency. — done (2026-12-04): `deny.toml` (licences, advisories, bans with duplicates as warnings, sources) and the CI job `deny` (`EmbarkStudios/cargo-deny-action@v2`); not yet run, so the first CI run may name licences or advisories to decide on | orchestrator |
| N-5 | **Windows and Linux in practice**: CI captures six GUI views on both systems. Headless checks cover dialog filters and defaults, clipboard text, UI glyphs and portable file paths. | done |
| N-6 | **Visual regression gallery** (Phase 2 exit criterion): 50 PNG exports checked against macOS references with per-pixel tolerance; failures write the actual and diff images to `target/gallery/`. | done |
| N-7 | **Numerical reference checks after the ports**. The [operation inventory](design/numerical-references.md) links each family to its tests and identifies the NIST certificates, analytic results and published examples they use. | done |
| N-9 | **User documentation of the new tools** — done. The guide has worked examples for the workspace (canvas, explorer, notes and linked copies), the fit workbench, the analysis pane, the results panel, row filters and graph styles. | done |

#### Next waves

See **Next up (prioritised 2026-12-04)** at the top of Priority A.

## Priority B: Features

The phases below are the original plan and stay as the record of what is done. Their open items
are worked on after Priority A, except where a QOL package covers them (noted in the list).

```
Phase 0  Foundations          done except cargo deny, Command trait
Phase 1  MVP (v0.1)           done except WP-122 and exit checks
Phase 2  Plotting breadth     open: styles (QOL-20), layout pages (QOL-26), toolbar/start screen (QOL-15, 21, 22)
Phase 3  Analysis core        open: interactive fit (QOL-01, 03), ROI and linked selection (QOL-07, 34), recalc UI (QOL-08)
Phase 4  Advanced data & 3D   open: matrix books, interactive 3D, multi-file and linked files (QOL-10…12), unit-aware labels (QOL-25)
Phase 5  Automation           open: scripting, macro recorder, batch (QOL-08, 13 are the first steps), CLI, report export
Phase 6  v1.0 polish          open: preferences (QOL-23), performance, localization, installers, format freeze
Phase 7  Post-1.0             partly done ahead of plan: multivariate, ROC/survival, time series, wavelets, quality charts
```

---

## Phase 0: Foundations (~2 PM)

Goal: an architecture that will not need rewriting later.

- [x] Cargo workspace with all crates stubbed, CI (3 OSes), clippy, rustfmt, `cargo deny` — `cargo deny` added 2026-12-04 (N-3)
- [ ] `novaplot-core`: ID system, document tree, `Command` trait, undo/redo stack, property paths — property paths and dependency graph done; undo/redo lives in `novaplot-session`; `Command` trait is WP-501
- [x] `novaplot-data`: typed columns, masks, copy-on-write chunks, Arrow conversion
- [x] Project file v1 (zip + JSON manifest + Arrow IPC), save/load round-trip tests
- [x] Dependency graph skeleton: nodes, dirty propagation, topological recompute, cycle detection
- [x] `novaplot-render` spike: draw a scene with vello in an egui window **and** export the same scene
      to SVG/PDF/PNG. This proves the WYSIWYG pipeline early, because it is the highest-risk part.
- [x] `novaplot-text` spike: shaped text with sub/superscript, identical metrics on screen and in PDF

**Exit criteria:** a hard-coded line plot looks identical in the window, PNG, SVG and PDF, and
project save/load plus undo/redo pass property tests.

---

## Phase 1: MVP, v0.1 (~5 PM)

Goal: "I can import a CSV, make a publication-quality line/scatter figure, and export it."

**Shell:** UX-01, UX-02, UX-03 (inspector), UX-04 (command palette), UX-05, UX-06, UX-09, UX-13
**Data:** DAT-01 (virtualized grid), DAT-02, DAT-03, DAT-04, DAT-06, DAT-07 (formulas), DAT-08, DAT-09, DAT-12, DAT-13
**Expression language:** AUT-01 (arithmetic, functions, column references, statistics functions)
**I/O:** IO-01 (import wizard), IO-02 (CSV), IO-03 (Excel read), IO-11
**Plotting:** PLT-01, PLT-02, PLT-03; types line, scatter, line+symbol, column/bar, error bars, area
**Graph:** GFX-01, GFX-02 (linear/log), GFX-03, GFX-05 (legend), GFX-06 (rich text, no LaTeX yet), GFX-07, GFX-09
**Interaction:** INT-01, INT-02, INT-07
**Export:** EXP-01, EXP-02, EXP-05
**Analysis seed:** FIT-01, FIT-02, STA-01, SIG-01, MTH-01/02/03/07, REP-01 (basic)
**Automation seed:** AUT-02 (command log visible)

**Status (2026-11-10):** done except WP-122 (oscilloscope binaries, needs sample files) and the exit-criteria checks.

**Exit criteria:**
- Import a 1 M-row CSV in under 2 s, then scroll the grid and pan/zoom the plot at 60 fps.
- Recreate 5 reference figures from real papers without touching a modal dialog.
- Linear regression matches NIST StRD (Norris, Longley) to 1e-9 relative error.
- Usability test: 5 users of scientific plotting software complete a "CSV → figure → PDF" task with no help.

---

## Phase 2: Plotting breadth (~4 PM)

Goal: cover the plot types and layouts scientists use most often.

- [x] Multi-layer graphs: double-Y, multi-Y, stacked panels, insets, panel grids (GFX-10, GFX-12) — panel grids (columns) still open
- [x] Axis breaks, reference lines/bands, grids, all axis scales and date/time axes (GFX-02, GFX-04)
- [x] Statistical plots: histogram, box, violin, strip, QQ, ECDF (part of 4.2)
- [x] Grouping with automatic style increments (PLT-04) — fill patterns not yet (no pattern in the fill model)
- [ ] Stylesheets, graph templates, journal presets (PLT-05, PLT-06, PRJ-06)
- [x] Copy/paste format (GFX-11), color maps and color bars (GFX-08)
- [x] Polar, ternary, waterfall, bubble, color-mapped scatter (plus radar)
- [x] LaTeX-subset math in labels (GFX-06)
- [ ] Layout pages and multi-panel figure builder with auto panel labels (LAY-01, LAY-02)
- [x] Batch export, EPS/EMF (EXP-03, EXP-04) — plus Send to PowerPoint/Word and data export
- [ ] Contextual toolbar, start screen with templates (UX-07, UX-11)

**Exit criteria:** a gallery of 50 reference figures (one per plot type and option set) renders
correctly in visual regression tests.

---

## Phase 3: Analysis core (~5 PM)

Goal: support everyday data analysis with results that recalculate when source data change.

- [x] Nonlinear fitting engine: LM + trust region, bounds, weights, fixed parameters, covariance (FIT-03)
- [x] Function library with auto initial guesses, about 30 core functions first (FIT-04)
- [x] Fit outputs: confidence/prediction bands, residual plots, full report (FIT-08, REP-01)
- [x] User-defined fit functions with automatic differentiation (FIT-05)
- [x] Global fit with shared parameters (FIT-06), fit comparison (FIT-09) and global fit workbench integration
- [ ] Interactive fitting: drag curve, live parameter preview (FIT-11)
  - [x] FIT-11a: fit on the graph with handles, range markers, exclusions and result preview.
  - [x] More single-curve fit models and optional polynomial centering and scaling (FIT-11b)
  - [x] Robust fits, editable parameter bounds and configurable confidence and prediction bands (FIT-11c)
  - [x] Named fit comparison rows, outlier suggestions, exclusion rules, validation and fit diagnostics (FIT-11d)
  - [x] Evaluate fits into a worksheet that follows refits and copy workbench rows as MCP calls (FIT-11e)
- [x] Peaks: baseline, find, integrate, multi-peak fit (PK-01…04) — numerical core; Peak Analyzer UI is WP-309
- [x] X-ray diffraction (PK-07, #14): numerics in `novaplot_analysis::xrd`; operations `xrd.*`
      (peak table, Kα2 stripping, size–strain, lattice, rocking curve, reference lines, sample
      series) in Analysis › Diffraction and MCP; d / q tick labels on a 2θ axis — open: 2D peak analysis
- [x] Reference sticks from CIF structures (#14): positions and relative intensities at the scan wavelength
- [x] Pole figure corrections (#15): recorded background subtraction, reference or cosine
      defocusing correction and n-fold azimuthal averaging, with an optional corrected polar map.
- [x] Signal: FFT, filters, convolution/correlation (SIG-02…04) — numerical core; menus in WP-318
- [x] Interpolation family (MTH-04, MTH-06) — library; average curves, Y from X, areas included
- [x] Statistics: distributions, t-tests, ANOVA + post-hoc, nonparametric, normality, correlation (STA-02…07) — with Statistics menu and report sheets (WP-318 part 1)
- [ ] ROI tools, gadgets, linked selection, masking on graph (INT-03…06)
- [ ] Dependency graph view and auto/manual recalc UI (PRJ-04)

**Exit criteria:** the full NIST StRD nonlinear suite (including "higher difficulty") passes
with certified values. Statistical tests match R for a 200-case fixture suite. Editing source data
updates fits, reports and plots automatically in under 100 ms for typical datasets.

---

## Phase 4: Advanced data & 3D (~4 PM)

- [ ] Matrix books, matrix operations, XYZ gridding (MAT-01…04, MTH-05) — matrix operations (WP-402) and gridding (WP-403) done in the libraries; matrix books (WP-401) open
- [x] Contour, heatmap, image plot, vector field (4.2 contour & image)
- [ ] 3D: interactive wgpu surface and 3D scatter, vector export of 3D views
- [ ] Surface fitting (FIT-10) — library done (WP-406); fit dialog mode in wave 41
- [ ] Data formats: Parquet/Arrow/JSON, HDF5/NetCDF/MAT, multi-file import, saved filters,
      linked files with reload (IO-04, IO-05, IO-07, IO-08, PRJ-05) — Parquet/Arrow/JSON, MAT v5,
      NetCDF-3 done; HDF5-based files, multi-file import, saved filters, linked files open
- [x] Worksheet power tools: stack/unstack, pivot, merge, reduce, normalize (DAT-10, DAT-11)
- [ ] Unit-aware formulas and axis labels (DAT-04 unit checking) — unit parsing, conversion and formula checking done in novaplot-expr (WP-411); formula dialog and axis titles open

**Exit criteria:** a 2000×2000 matrix renders as a heatmap/surface interactively, and HDF5 files from
3 real instruments import correctly.

---

## Phase 5: Automation (~3 PM)

- [ ] Rhai scripting API covering the whole command set, script editor with autocomplete (AUT-04)
- [ ] Macro recorder: command history → script (AUT-03)
- [ ] Analysis templates and batch processing with summary tables (AUT-05)
- [x] Headless CLI for rendering, exporting and converting data, inspecting projects, and recalculating (AUT-06)
- [ ] Run scripts and batches from the CLI (AUT-06)
- [ ] Report export to HTML/PDF/Markdown (REP-02)

**Exit criteria:** a recorded workflow (import → fit → plot → export) can be replayed on 100 files
from the CLI without the GUI.

---

## Phase 6: v1.0 polish (~3 PM)

- [ ] Full function library (FIT-04 all), remaining specialty plots planned for v1.0
- [x] Inspector rework (UX-03): object tree shows only parts relevant to each object (a line plot
      lists line/symbol/errors, not pie/contour/3D; a Cartesian layer hides polar/ternary/radar/Smith/
      waterfall/3D), plot type as its own "Style" object with type picker and the relevant style
      settings in one place, short one-line help texts and tooltips (long explanations to the help page)
- [ ] Performance pass (startup < 1 s, memory profiling, 10⁷-point benchmarks)
- [ ] Localization EN/DE, accessibility pass (UX-12), preferences (UX-14), shortcut editor (UX-08)
- [ ] Documentation: user guide, function reference, migration guide,
      tutorials built into the start screen — analysis guide with example datasets done (help tab
      and PDF); the rest open
- [ ] Installers: MSI (Windows), signed/notarized DMG (macOS), AppImage/Flatpak (Linux), auto-update
- [ ] Project format freeze: v1 schema with migration guarantees from then on

**Exit criteria:** beta program with 20+ scientists, no open data-loss bugs, and at least 90 %
of planned v1.0 features complete across plotting, analysis, statistics, signal processing and peak analysis.

---

## Phase 7: Post-1.0

- WASM plugin system and plugin registry (AUT-07)
- Legacy project import as a migration aid (PRJ-07)
- Graph digitizer (IO-10), video export (EXP-06)
- Multivariate statistics, survival, ROC (STA-08, STA-09), wavelets, spectrograms (SIG-05)
- Optional Python bridge, external control API / Jupyter (AUT-08, AUT-09)
- Database import (IO-09), instrument format plugins (IO-06)
- Collaboration: diffable folder projects, project merge (PRJ-08)

---

## Key risks & mitigations

| Risk | Impact | Mitigation |
|---|---|---|
| WYSIWYG text/math rendering across backends | Figures look different in PDF than on screen | Phase 0 spike, a single text layout engine for all backends, visual regression tests from day 1 |
| egui limitations for complex documents (grid, rich text editing) | UX quality | Build custom widgets for grid and canvas; keep GUI layer thin so the framework can be swapped |
| Numerical correctness of fitting/statistics | Loss of trust | NIST StRD + R/SciPy fixtures in CI; never ship an algorithm without reference tests |
| Pure-Rust HDF5/NetCDF immaturity | Missing formats | Feature-flag C-binding fallback; contribute upstream |
| Expanding feature scope | Never reaching 1.0 | Use priorities (M/1/2) and measure coverage of common user workflows |
| vello maturity | Rendering bugs/perf | Abstract backend behind the `Scene` API; tiny-skia CPU fallback for screen too |
