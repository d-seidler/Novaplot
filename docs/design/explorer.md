# Design note: a clearer project explorer

Status: proposal, 2026-11-29. Follows WS-2 (explorer), WS-2b (optional columns), WS-8b/c
(linked copies, "All data") and the canvas-mode work in `CHANGELOG.md` *Unreleased*.

User report: *"The folder structure on the left is not yet really intuitive. I have
difficulties to read it properly and figure out what a plot and a graph is and which folder is
where."*

## 1. Findings

Seen in the demo project and in `crates/novaplot-session/tests/data/project/v6.novaplot`
(folders `Figures`, `Notes`; `Book1` linked into `Figures`), and in
`crates/novaplot-gui/src/app/explorer.rs` (below: `explorer.rs:<line>`).

| # | Problem | Cause in the code |
|---|---|---|
| F1 | **Two disconnected areas.** The tree at the top holds only folders; the list below holds the documents of *one* folder. Nothing says which folder the list shows; the contents of other folders are invisible; "which folder is where" has to be clicked out. | `explorer()` `explorer.rs:445-532`: tree in its own `ScrollArea` capped at 30 % height (`tree_height`, :468), then `document_rows(project, &self.current_folder, …)` (:525) |
| F2 | **The project looks like a folder.** The top level is drawn with the folder icon and the project's name: in the demo the only entry is a "folder" `Demo`, which is really the project. | `folder_row` `explorer.rs:1327-1333` (`IC_FOLDER`, `project.name` for `""`) |
| F3 | **The canvas folder is not named.** The folder whose canvas is shown is marked only by the same selection highlight a selected document has; a click on a folder silently switches the canvas. | `folder_row` `selectable_label(folder == current, …)` :1333; `FolderOp::Show` → `NovaplotApp::show_folder` (`tabs.rs:101`) |
| F4 | **"All data" looks like a folder** at the same level as the project, with a database icon, and lists only workbooks; while it is on, no folder is marked and the filters disappear. | `all_data::tree_entry` (`all_data.rs:13-25`), `NO_FOLDER` hack (`all_data.rs:9`, `explorer.rs:482-486`), early return :495-500 |
| F5 | **Cryptic tool row.** Filter chips and icon-only buttons `+▦ +📈 +📁 ⋯` share one wrapped row that breaks into two lines at the default width. The filter has no "Notes", and "All" says "workbooks and graphs" but also shows notes. | `list_tools` `explorer.rs:535-585`; `TypeFilter` :104-125, tooltip :549 |
| F6 | **Graph vs plot is never said.** Plots under a graph are bare small names without icon (`Model`, `Measured`); layer rows appear only with ≥2 layers, sheet rows only with ≥2 sheets, so the hierarchy changes shape from graph to graph. The words "plot", "layer", "sheet" appear only in tooltips. | plot rows `explorer.rs:979-1048` (`RichText::new(&name).small()`), `graph_tree` `app/mod.rs:263-273`, single-sheet shortcut :745-754 |
| F7 | **One icon, two meanings.** `IC_LINK` marks a linked copy after a name *and* is the button "uses data from another folder" at the right of a graph row; in v6 both appear on adjacent rows. The badge also shows when that workbook is already linked into the folder. | `link_mark` :1429, `source_badge` `references.rs:110-134` (`menu_button(IC_LINK, …)`), `foreign_sources` `references.rs:87` compares the home folder only, not `DocInfo::also` |
| F8 | **Dimmed rows behave differently.** A document not on the canvas is only `weak()`; a single click on it opens it, while a single click on a normal row selects. | `canvas_mode::dimmed` `canvas_mode.rs:38`; `off && r.clicked()` :694, :879, :628 |
| F9 | **Ragged indentation.** Folder rows, documents with and without fold triangle, sheets, layers and plots (`add_space(12.0)` :990) each indent differently; there are no guide lines. | `fold_space` :441, `CollapsingState` headers :757, :925, :1280 |
| F10 | **No keyboard navigation.** Only copy, paste and F2 work in the panel. | `panel_keys` `panels.rs:122-161`, `panel_rename_key` :165 |
| F11 | **Search shows a flat list** with a "Folder" column that disappears when the panel is narrow; the tree does not follow the search. | `shown_columns` :371-399 (`Folder` only `if searching` and if it fits) |
| F12 | **Folders are not commands.** "New folder" exists only as explorer button and context entry, so it is not in a menu, the palette or help. | `FolderOp::New` :182, :571-577, :1076; no entry in `commands.rs` |

## 2. Design

### 2.1 Idea

**One tree for the project.** The
project is the root; under it folders and the documents filed or linked there, in one
indented tree; under a document its parts (sheets; layers and plots). The folder whose canvas
is shown is named in a header line and marked in the tree. "Where is what" is read off the
indentation, as in a file manager.

The tree replaces both the folder tree and the document list. Columns, sorting and the type
filter move into the `⋯` menu of the header. "All data" becomes a list mode of the same panel.

### 2.2 Vocabulary (labels, tooltips, help, status texts)

| Word | Means | Icon | Never call it |
|---|---|---|---|
| **Project** | the `.novaplot` file, the root of the tree | `IC_PROJECT` (new, `ph::BRIEFCASE`) | folder |
| **Folder** | a folder of the project; each has its own canvas | `IC_FOLDER`; the canvas folder `IC_FOLDER_OPEN` (new, `ph::FOLDER_OPEN`) | page, workspace |
| **Workbook** | a data document with one or more sheets | `IC_WORKBOOK` | book, table |
| **Sheet** | one table of a workbook | `IC_SHEET` (new, `ph::GRID_FOUR`) | worksheet (only in help prose), tab |
| **Graph** | a figure document: one page with one or more layers | `IC_GRAPH` | plot, chart, figure |
| **Layer** | a coordinate frame (axes) on a graph's page | `IC_LAYER` (new, `ph::STACK`) | panel (except where the command is "Add panel") |
| **Plot** | one data series drawn in a layer (line, scatter, …) | the plot kind's `Icon` (`Icon::PlotLine`, `PlotScatter`, …; fallback `Icon::PlotLine`) | curve, graph, trace |
| **Note** | a text document | `IC_NOTE` | |
| **Linked copy** | the same document shown in another folder | `IC_LINK` after the name | alias, reference (in UI text) |
| **Uses data from another folder** | a graph whose plot data lives elsewhere | `IC_PROVENANCE` (existing, `ph::FLOW_ARROW`) | link |

Each tooltip starts with the type word: `Graph: Graph1`, `Plot: Measured`. The help page gets
this table (Workspace chapter).

### 2.3 Panel layout

```
┌ Project ─────────────── [+ New ▾] [⋯] ┐   header row (2.5)
│ (⌕ Search all folders              )  │   search field (panels.rs)
│ Canvas: Demo › Figures                │   canvas line (2.4), muted
├───────────────────────────────────────┤
│ ▾ ▣ Demo                     project  │   root
│ │  ▸ ▦ Book1                  2 sheets │
│ │    ✎ Readme                         │
│ ├ ▾ ▭ Figures                      2  │   canvas folder: open icon, accent bar, bold
│ │ │  ▸ ▦ Book1 🔗          from Demo  │   linked copy
│ │ │  ▾ 📈 Graph1              3 plots │
│ │ │      ∿ Model                      │   plots directly under a 1-layer graph
│ │ │      • Measured                   │
│ │ │      ∿ Envelope                   │
│ └ ▸ 🗀 Notes                        1  │
└───────────────────────────────────────┘
```

Legend for all mockups: `▣` `IC_PROJECT`, `🗀` `IC_FOLDER`, `▭` `IC_FOLDER_OPEN`, `▦`
`IC_WORKBOOK`, `▤` `IC_SHEET`, `📈` `IC_GRAPH`, `≡` `IC_LAYER`, `∿`/`•` plot kind icons,
`✎` `IC_NOTE`, `🔗` `IC_LINK`, `⇢` `IC_PROVENANCE`, `│ ├ └` indent guides (painted lines in
`tokens.border`), right-aligned weak text = details. `( … )` is a text field, `[ … ]` a button.

Rules of the tree:

- **Order inside a node:** folders first (by name), then documents grouped by type —
  workbooks, graphs, notes — each by name (default sort `ListColumn::Type`, ties by name).
  The `⋯` menu can sort by Name, Size or Order instead (folders stay first).
- **Indentation:** one step = `ui.spacing().indent` (≈ 14 pt); every row reserves the fold
  triangle's space, so names of one level line up whether they fold or not (fixes F9). Indent
  guides are vertical lines in `tokens.border` at each open level.
- **Details at the right** (weak, small, cut first when narrow): folder → number of documents
  shown there; root → the word `project`; workbook → `N sheets` (≥2) or `rows × cols`; graph →
  `N plots`; linked copy → `from <home>` (instead of its size). These replace the default
  of the optional columns (2.6).
- **Children of a graph:** with one layer, its plots directly; with several, one `≡ Layer`
  row per layer (labels from `crate::plot_setup::layer_label`) with its plots below (today's
  `graph_tree`). A graph with no plots shows one weak row `no plots yet — drag columns here`.
- **Children of a workbook:** its sheets as `▤ Sheet1` rows, also when there is only one (the
  fold stays closed by default, so it costs nothing); this makes the workbook ▸ sheet level as
  visible as graph ▸ plot (F6). Column hits of a search stay as today (`column_hits`).
- **Fold state:** folders fold with `CollapsingState` keyed by folder path (as today); the
  canvas folder and its ancestors are opened whenever the canvas folder changes; documents are
  folded by default (as today).
- **Plot rows** keep the eye button (`inspector::eye_button`) at their left and the struck-out
  weak name for a plot whose workbook is missing.

### 2.4 Which folder the canvas shows

- The line under the search field, muted small text: `Canvas: Demo › Figures` (project name,
  then the folder path; `Canvas: Demo` for the top level). A click on a path part shows that
  folder. In split view it names the active canvas (as the inspector does).
- In the tree the canvas folder (the root, if it is the top level) has `IC_FOLDER_OPEN`, bold
  text and a 3 pt bar in `tokens.accent` at the left edge of its row; it is never drawn as
  "selected" (the selection highlight is for the selected document only).
- A click on a folder row shows its canvas (`FolderOp::Show`, unchanged) and opens it in the
  tree. The tooltip says so: `Folder: Figures — click to show its canvas.`

### 2.5 Header: New and view menu (F5, F12)

- `[+ New ▾]` is a `menu_button` with, via `context_menu::command_item`: New workbook
  (`Cmd::NewWorkbook`), New graph (`Cmd::NewGraph`), New note (`Cmd::NewNote`), New folder
  (**new** `Cmd::NewFolder`, id `file.new_folder`, in `s(File, 0, "New")`, new icon variant
  `Icon::NewFolder` → `ph::FOLDER_PLUS`), separator, Import data… (`Cmd::ImportData`). All create in the canvas
  folder, as today. The tooltip: `New document or folder in Figures (the folder on the canvas).`
- `[⋯]` (`IC_MORE`) is the view menu (today's `ListMenu::ui`, extended):
  - **Show:** checkboxes Workbooks / Graphs / Notes (all on by default) — replaces the chips.
  - **Details:** checkboxes Size, Type, Comment, Order (today's optional columns).
  - **Sort by:** Type (default), Name, Size, Order; Descending.
  - **Show plots and sheets** (default on): off hides the children of documents.
  - separator, **All workbooks** (radio-like toggle, 2.8), **Collapse all folders**.
- The four chips, the three `+` buttons and the column header row are removed.

### 2.6 Details instead of columns

With one tree there are no column headers. The chosen details (`explorer_columns`) are drawn
as right-aligned weak text cells after the name, as `other_cells` does now (same widths,
`shown_columns` still drops what does not fit, the name keeps `NAME_MIN`). The default of
`Preferences::explorer_columns` becomes `"size"` (today `""`), so graphs show `3 plots` out of
the box: the count teaches that plots are parts of a graph.

### 2.7 Search results (F11)

```
┌ Project ─────────────── [+ New ▾] [⋯] ┐
│ (⌕ meas                           ✕)  │
│ 3 results in 2 folders                │
├───────────────────────────────────────┤
│ ▾ ▣ Demo                     project  │
│ │  ▾ ▦ Book1                          │
│ │      ▤ Sheet1                       │
│ │        ⫼ Measured        column C   │
│ └ ▾ ▭ Figures                         │
│     ▾ 📈 Graph1             3 plots   │
│         • Measured                    │
└───────────────────────────────────────┘
```

- The tree keeps its shape and shows only the matches and their ancestors, all unfolded
  (folds are not stored while searching). The folder of a hit is its position in the tree, so
  the Folder column is no longer needed.
- Matches: as today (`name_matches`, `book_matches`, `matching_columns`, note text), plus
  **plot names and folder names** (a matching folder shows with all its documents).
- The text part that matches is drawn `strong()`.
- Count line `N results in M folders`; no result: `No match for "xyz" in any folder.` and a
  `[Clear search]` button. Esc clears (unchanged).

### 2.8 "All data" becomes "All workbooks" (F4)

```
┌ Project ─────────────── [+ New ▾] [⋯] ┐
│ (⌕ Search all folders              )  │
│ All workbooks (3)        [✕ Folders]  │
├───────────────────────────────────────┤
│   ▦ Book1                      /      │
│   ▦ Calibration          /Figures     │
│   ▦ Raw2                  /Notes      │
└───────────────────────────────────────┘
```

- It is a list mode, not a tree entry: switched on from the `⋯` menu (and the existing
  WS-8c gestures that set `all_data`), off with `[✕ Folders]` or a click on the canvas line.
  The header line says `All workbooks (N)` instead of `Canvas: …`.
- Content and click behaviour unchanged (`all_data_list`); the folder is shown as a path.
- Removes `tree_entry` and the `NO_FOLDER` marker.

### 2.9 Linked copies and data from other folders (F7)

```
│ ├ ▾ ▭ Figures                      3  │
│ │ │  ▸ ▦ Book1 🔗          from Demo  │   linked copy, home: top level
│ │ │  ▸ 📈 Graph1              3 plots  │   data from Book1: linked here, no badge
│ │ │  ▸ 📈 Graph2           ⇢ 1 plot   │   data from Calibration in Notes: badge
```

- A linked copy is listed under every folder it is shown in. In its home it looks normal; in
  the other folders it has `🔗` after the name and the detail `from <home>` (the home folder's
  name; the project's name for the top level, as the tree shows it). Tooltip: `Workbook: Book1 — a linked copy. Its home is the top level of the
  project; it is also shown in Figures. Editing it here changes it everywhere.`
- The "uses data from another folder" button keeps its menu (`source_badge`) but uses
  `IC_PROVENANCE`, both in the explorer and on the frame title bar. It is not shown for a
  workbook that is linked into this folder already (`foreign_sources` checks
  `DocInfo::is_shown_in`).
- Context menu of any document: `link_menu` entries as today (Show in folder…, and for a copy
  Remove from this folder, Unlink, Go to home folder).

### 2.10 Documents not on the canvas (F8)

```
│ ├ ▾ ▭ Figures                      2  │
│ │ │  ▸ 📈 Graph1             3 plots  │
│ │ │    📈 Draft         not on canvas │   weak, italic
```

- Rule unchanged: `canvas_mode::on_canvas(project, id, folder)`, but evaluated for the folder
  **of the tree node the row is under** (every folder's rows, not only the canvas folder's).
- Shown as weak + italic name and the weak detail `not on canvas` (in place of the size).
- Gestures are the same as for other rows: click selects, double-click / Enter opens
  (`Action::Open`, which shows the frame and the folder). The tooltip's last line:
  `Not on the canvas of Figures. Double-click to show it there.` (`OFF_CANVAS_NOTE` text
  changed accordingly).

### 2.11 Nested folders and empty states

```
┌ Project ─────────────── [+ New ▾] [⋯] ┐
│ (⌕ Search all folders              )  │
│ Canvas: Demo › Sample A › raw         │
├───────────────────────────────────────┤
│ ▾ ▣ Demo                     project  │
│ ├ ▾ 🗀 Sample A                     2  │
│ │ ├ ▾ ▭ raw                        1  │
│ │ │ │    ▦ Run1                       │
│ │ └ ▸ 🗀 fits                       1  │
│ │    📈 Overview              2 plots │
│ └ ▸ 🗀 Sample B                     0  │
│      empty — drop documents here      │   (when Sample B is opened)
└───────────────────────────────────────┘
```

- Empty folder, opened: one weak row `empty — drop documents here`.
- Empty project: under the root, weak text `No documents yet.` and buttons
  `[New workbook] [Import data…] [New graph]` (`command_item` of the three commands).
- Double-click on the empty space below the tree: New workbook (unchanged); right-click
  there: the New menu items (unchanged list) and New folder.

### 2.12 Gestures, context menus, drag and drop, keys

| Gesture on | Does | Uses (unchanged unless marked) |
|---|---|---|
| click folder / root | show its canvas, open its node | `FolderOp::Show` → `show_folder` |
| click document | select it | `panel_item = PanelItem::…`; graph: `Action::Select(i, root)` |
| double-click / Enter document | open (frame shown and raised, folder shown) | `Action::Open(Tab::…)` |
| click sheet / layer / plot | as today | `Action::SwitchSheet`, `Action::Select` + `Action::Open` |
| double-click plot | open its workbook | `Action::Open(Tab::Workbook)` |
| F2 | rename selected document, sheet, or folder (**new** for folder) | `panel_rename_key`, `FolderOp::StartRename` |
| right-click | context menu (below) | |
| drag document → folder row | move there; Alt/Option: linked copy | `folder_drop` (`FolderOp::Move`/`Link`) |
| drag plot/sheet → graph/layer/workbook row | as today | `panel_drop` |
| drag document → folder row while it is folded | hover 0.8 s opens it | new (`CollapsingState::set_open`) |
| ↑ / ↓ | previous / next visible row (selects it) | **new** `explorer::nav` |
| → / ← | open node or go to first child / close node or go to parent | **new** |
| Home / End | first / last row | **new** |
| Delete / Backspace | delete selected document (folder: if empty) | `DocOp::DeleteBook/DeleteGraph`, note delete as in `notes::note_row_events`, `FolderOp::Delete` |
| Ctrl/⌘+C, Ctrl/⌘+V | as today | `panel_keys` |

Context menus (existing entries kept, regrouped, every command via `command_item` where one
exists):

- **Root / folder:** New ▸ (workbook, graph, note, folder — each first shows that folder:
  `FolderOp::Show` then `Action::Run(cmd)`; the explorer applies ops before actions), Show all
  in folder (`Cmd::ShowAllInFolder`, after Show), separator, Rename folder…, Delete folder
  (disabled unless empty, as today). Root: New ▸ only.
- **Workbook / graph / note / sheet / layer / plot:** unchanged lists from `document_list`
  (`explorer.rs:697-743`, `:799-828`, `:882-914`, `:950-974`, `:1019-1046`,
  `notes::note_row_events`); first entry `Open`, last `Delete`.

Focus: the keys act while `panel_focus` is set (as copy/paste do now) and no text field has
the focus.

### 2.13 Tooltips

Pattern: line 1 `<Type>: <name>`; line 2 what it is and where (one sentence, uses the
vocabulary); line 3 gestures, short. Examples:

- `Graph: Graph1` / `A figure page with 1 layer and 3 plots, in Figures.` / `Click: select ·
  Double-click: open · Drag onto a folder: move (Alt/Option: linked copy)`
- `Plot: Measured` / `One data series in Graph1 (layer 1), drawn from Book1, column C.` /
  `Click: select in the graph · Double-click: open Book1 · Drag onto a layer: move (Alt/Option: copy)`
- `Workbook: Book1` / `Data, 2 sheets; Sheet1 has 4 columns and 241 rows. Plotted in Graph1.`
- `Project: Demo` / `The project file. Documents here are at its top level; click to show their canvas.`
- `Folder: Figures` / `2 documents. Click to show its canvas.`

## 3. Decisions

1. One tree instead of tree + list — the user's question "which folder is where" is answered
   by position; VS Code, Finder, Igor's Data Browser and MATLAB's file browser all do this.
2. Project root with its own icon and the word `project` — it was taken for a folder (F2).
3. Canvas folder named in a header line and marked with open icon + accent bar, not with the
   selection highlight — the selection belongs to documents.
4. Clicking a folder still switches the canvas — keeps WS-2 behaviour and tests; it is now
   stated in the header and tooltip.
5. Fixed vocabulary Project/Folder/Workbook/Sheet/Graph/Layer/Plot/Note with an icon each —
   F6; every row of the tree has an icon, so no row is "just a name".
6. Sheets shown also for single-sheet workbooks — one shape for all workbooks, like graphs.
7. Layers shown only for graphs with ≥2 layers — a single "Layer 1" row would add depth to
   almost every graph for no information.
8. Plots get their kind icon — tells a plot from a graph at a glance and reuses `Icon::Plot…`.
9. Group by type, then sort by name by default. Name sort stays in ⋯.
10. Filter chips, `+` buttons and column headers move into `[+ New ▾]` and `[⋯]` — one header
    row, no wrapping, words instead of icon-only buttons.
11. Details cells keep the WS-2b preference; default `size` — `3 plots` explains graph vs plot.
12. "All data" renamed "All workbooks" and made a list mode — it lists workbooks only and is
    not a place.
13. Distinct icon for "uses data from another folder" (`IC_PROVENANCE`) — `IC_LINK` keeps one
    meaning (F7).
14. Off-canvas rows: weak italic + `not on canvas`, same gestures as other rows — F8.
15. New command `Cmd::NewFolder` — CLAUDE.md: every user action is in the registry (F12).
16. Keyboard navigation in the tree — standard in every reference app; was missing (F10).
17. Search filters the tree instead of flattening it — position stays the answer to "where".
18. No model change — folders, `DocInfo::also`, frames already hold everything shown.

### Open questions (answered by the user on 2026-11-29: all (a), the recommended options)

1. **Click on a folder:** (a) shows its canvas, as now — *recommended*, the panel stays the
   way to move between canvases; (b) only selects/opens it, double-click shows the canvas
   (Finder-like, but one more click for the most common move).
2. **Sheets of a one-sheet workbook:** (a) shown as a child row — *recommended* (2.3);
   (b) hidden as today (shorter tree).
3. **Where "All workbooks" lives:** (a) list mode from the ⋯ menu with a header line —
   *recommended*; (b) a pinned row below the tree; (c) dropped (the search with filter
   Workbooks gives nearly the same).
4. **Documents of other folders:** (a) listed in the tree under their folders, folded by
   default except the canvas folder — *recommended*; (b) only the canvas folder's documents
   listed, other folders show only counts (shorter, but "which folder is where" stays hidden).
5. **Default sort:** (a) by type, then name — *recommended*; (b) by name, types mixed (today).

## 4. Implementation plan (one L task, Opus)

Paste from here into the brief.

### 4.0 Scope and files

Crate `novaplot-gui` only, plus one default in `novaplot-session::prefs`. No model or file-format
change, no MCP change (the explorer is window-only; `Cmd::NewFolder` reaches MCP through the
registry automatically).

Move `crates/novaplot-gui/src/app/explorer.rs` (1463 lines) and `app/all_data.rs` into a folder
`crates/novaplot-gui/src/app/explorer/` (keep the module path `crate::app::panels::explorer`:
change `panels.rs:8` to `#[path = "explorer/mod.rs"]`). Each file < 800 lines:

| New file | Contents (from) |
|---|---|
| `explorer/mod.rs` | module doc (rewrite: one tree, vocabulary), `explorer()` (from :445-532), header row (2.5), canvas line (2.4), `apply_folder_ops` (:1087-1170), `FolderOp`, `FolderEdit`, `parent_of`, `leaf_name` |
| `explorer/view.rs` | `ListColumn`, `chosen_columns`, `columns_pref`, `TypeFilter` (+ `Notes`, now a set: see T2), `ListView`, `ListMenu` (extended ⋯ menu), `shown_columns`, `cell`, `other_cells`, `cell_text`, `compare`, `document_rows` (:17-438, :1173-1221) |
| `explorer/tree.rs` | `folder_node`, `folder_row`, `folder_drop` (:1260-1426) rewritten to draw folders *and* their documents; indent guides; canvas-folder marker; empty-folder row |
| `explorer/doc_rows.rs` | workbook, graph and note rows with their context menus (from `document_list` :590-915, without the scroll area), `link_mark`, `linked_note`, `link_menu` (:1428-1463) |
| `explorer/parts.rs` | sheet, layer and plot rows with their context menus (:755-830, :916-1050) |
| `explorer/nav.rs` | keyboard navigation (T4) |
| `explorer/all_data.rs` | moved `all_data.rs`, `tree_entry` removed |
| `explorer/search.rs` | search filter of the tree (T3) |

Other files touched:

- `app/panels.rs:207-251` `project_panel`: search hint `Search all folders`, its tooltip; call
  `explorer::nav` keys next to `panel_keys`; `panel_rename_key` (:165) also for a folder.
- `app/references.rs:72-93` `foreign_sources`: skip workbooks with
  `w.doc.is_shown_in(folder)`; `:130` `source_badge` uses `IC_PROVENANCE`; check the title-bar
  caller in `app/canvas.rs` uses the same function (grep `source_badge`).
- `app/canvas_mode.rs:27` `OFF_CANVAS_NOTE` text (2.10); `dimmed` (:38) adds `.italics()`.
- `app/mod.rs:237-273`: `PanelItem` unchanged; `graph_tree` unchanged.
- `app/window_state.rs:52-55`: `all_data` stays (list mode flag).
- `icons.rs` (after :160): `IC_PROJECT` (`ph::BRIEFCASE`), `IC_FOLDER_OPEN`
  (`ph::FOLDER_OPEN`), `IC_SHEET` (`ph::GRID_FOUR`), `IC_LAYER` (`ph::STACK`), each with a doc
  comment; the existing font test covers them. A helper `plot_icon(kind) -> &'static str`
  mapping the plot kind to `Icon::PlotLine/PlotScatter/PlotLineSymbol/PlotColumn/PlotArea`
  glyphs (find the plot kind enum in `novaplot-plot` and how the Plot menu maps kinds to icons
  in `commands.rs`; reuse that mapping if one exists).
- `commands.rs`: `Cmd::NewFolder`, `"file.new_folder"`, `&[s(File, 0, "New")]`, icon
  `Icon::NewFolder` (one variant plus its line in `Icon::glyph`, `icons.rs:~99`), label
  `New folder`, description `Make a folder inside the folder shown on the canvas and name it
  in the project explorer.`; run arm in `app/run.rs` calling a new
  `pub(in crate::app) fn new_folder_here(&mut self)` in `explorer/mod.rs` (pushes
  `FolderOp::New(self.current_folder.clone())` through `apply_folder_ops`; also opens the
  project panel if hidden). Then `NOVAPLOT_UPDATE_COMMANDS=1 cargo test -p novaplot-gui commands`.
- `novaplot-session/src/prefs.rs`: default of `explorer_columns` → `"size"` (update its help
  line; fix any prefs test that asserts the old default).

### 4.1 Tasks (in this order)

**T1 Split without behaviour change.** Move the code into `app/explorer/` as in 4.0; all
existing tests pass unchanged.

**T2 One tree.** In `explorer()`: remove the separate folder `ScrollArea` and the document
`ScrollArea`; one `ScrollArea` (`id_salt("explorer_tree")`) draws `tree::node(ui, "", depth 0)`
recursively: the row of the folder (root: `IC_PROJECT`, project name, detail `project`), then
— if open — its child folders, then `document_rows(project, folder, "", view)` drawn by
`doc_rows`, each followed (if open and "Show plots and sheets" is on) by its parts. Rows get
`depth` and draw guides; reserve the fold space on every row. Canvas-folder marker and
auto-open of the canvas folder's ancestors (remember the last `current_folder` in egui temp
memory; on change call `CollapsingState::set_open(true)` for it and its parents). Header row
with `[+ New ▾]` and `[⋯]` (`ListMenu` extended: Show set, Details, Sort by, Show plots and
sheets, All workbooks, Collapse all folders). `TypeFilter` becomes three booleans in
`ListView` (`show_books`, `show_graphs`, `show_notes`); keep `document_rows`' signature, filter
by them. Default `ListView::sort = ListColumn::Type`. Remove `list_tools`, `list_header`,
`all_data::tree_entry`, `NO_FOLDER`. Off-canvas rule per node folder, `not on canvas` detail,
no open on single click. Sheets for every workbook (open question 2a); plot kind icons;
graph with no plots: hint row. Linked copy: `from <home>` detail. Tooltips per 2.13.
Empty states per 2.11.

**T3 Search.** `explorer/search.rs`: `fn tree_hits(project, query) -> SearchHits` (sets of
folders, documents, sheets, plots that match or contain a match) with unit tests; the tree
draws only what is in `SearchHits`, all open; plot names and folder names also match; count
line and `[Clear search]`; matched text `strong()` (split the label into `RichText` parts in a
`LayoutJob`).

**T4 Keyboard.** `explorer/nav.rs`: while drawing, the tree pushes each visible row as
`NavRow { key: NavKey, item: Option<PanelItem>, folder: Option<String>, open: Option<Tab>,
parent: Option<usize>, foldable: Option<egui::Id> }` into a `Vec` stored in egui temp memory;
`fn nav_keys(&mut self, ui, actions)` (called from `project_panel` when `panel_focus` and no
text edit is focused) reads last frame's rows and handles ↑ ↓ → ← Home End Enter Delete. The
cursor is `panel_item` for document parts and a `nav_folder: Option<String>` in window state
(`window_state.rs`) for folder rows; a folder row with the cursor is drawn selected (not as
canvas folder). Scroll the cursor row into view (`Response::scroll_to_me`). F2 on a folder:
`FolderOp::StartRename`.

**T5 Links, badge, command, prefs.** `foreign_sources` fix, `IC_PROVENANCE` badge,
`Cmd::NewFolder` + run arm, `explorer_columns` default, new icons (do the icons first if T2
needs them).

**T6 Docs.** `ARCHITECTURE.md` §5.8 *Explorer* bullet: one tree, canvas folder marker, list
mode "All workbooks", off-canvas rule per folder; §5 file list if it names `explorer.rs`.
`CHANGELOG.md` *Unreleased*: one entry "Clearer project explorer" (one tree, canvas line,
vocabulary and icons, New/⋯ menus, search keeps folders, keyboard, New folder command, badge
icon). `docs/guide/GUIDE.md` Workspace chapter: the vocabulary table (2.2) and the tree; then
`NOVAPLOT_UPDATE_HELP=1 cargo test -p novaplot-gui help`. `docs/ROADMAP.md`: add and tick a row
`WS-10 Clearer project explorer (docs/design/explorer.md)` in the WS table.

### 4.2 Tests

Adapt existing tests that relied on the old shape (`app/tests/explorer.rs` header sort and
chips → ⋯ menu; `explorer_columns.rs`; `explorer_on_canvas.rs` click-to-open → double-click;
`explorer_width.rs`; `references.rs` badge glyph; `project_panel*.rs` if they find rows by
the old text). New files (one `mod` line each in `app/tests/mod.rs`), all with the test kit
(`test_app`, `app_on`, `text_rect`, `click_at`, `right_click_at`, `pointer_drag`, `keys`,
`type_text`):

- `app/tests/explorer_tree.rs`
  - `root_is_the_project_not_a_folder` — root row text has `IC_PROJECT` and the detail
    `project`; no row with `IC_FOLDER` and the project name.
  - `documents_of_every_folder_are_in_one_tree` — v6-like project (build with session ops:
    `new_folder`, `set_folder`): `Book1` row is above `Figures` row, `Graph1` row is right of
    (indented more than) and below `Figures`.
  - `canvas_line_names_the_shown_folder` — `Canvas: <project> › Figures` after clicking
    `Figures`; clicking the project part shows the top level.
  - `graph_children_are_plots_with_kind_icons` — open graph fold: rows `Model`, `Measured`
    carry the plot icons; tooltip starts `Plot: `.
  - `single_sheet_workbook_shows_its_sheet`.
  - `new_menu_creates_in_the_canvas_folder` — `[+ New ▾]` → New graph → graph's
    `doc.folder == "Figures"`.
  - `folder_context_new_creates_in_that_folder`.
  - `drag_onto_folded_folder_moves_document` (and Alt → linked copy).
  - `off_canvas_row_says_not_on_canvas_and_double_click_shows_it` — close a frame, row text
    contains `not on canvas`, single click does not open, double-click opens.
  - `empty_folder_and_empty_project_texts`.
- `app/tests/explorer_search.rs`
  - `search_keeps_the_folders_of_hits`, `search_finds_plots_and_folders`,
    `no_match_offers_clear` + unit tests of `tree_hits` in `explorer/search.rs`.
- `app/tests/explorer_keys.rs`
  - `arrows_move_through_visible_rows`, `right_opens_left_goes_to_parent`,
    `enter_opens_document_and_shows_folder`, `f2_renames_folder`,
    `delete_removes_selected_document_as_one_undo_step`.
- `app/tests/explorer_links.rs`
  - `linked_copy_shows_link_mark_and_home`, `source_badge_uses_provenance_icon`,
    `no_badge_when_source_is_linked_here` (unit test of `foreign_sources` too).
- Command registry: `new_folder_command_makes_folder_in_canvas_folder` in
  `app/tests/explorer_tree.rs` via `command(&mut app, Cmd::NewFolder)`.

Visual check: `NOVAPLOT_SCREENSHOT=target/shot.png cargo run -p novaplot` and with
`-- crates/novaplot-session/tests/data/project/v6.novaplot`; compare with mockups 2.3 and 2.9.

### 4.3 Acceptance criteria

- The panel matches the mockups of section 2: one tree with project root, folders and their
  documents; canvas line; canvas-folder marker; header with `New` and `⋯` only.
- Every row has an icon from `icons.rs`/`Icon`; no glyph or colour literal in the new files.
- Every former gesture is still reachable (table 2.12); `Cmd::NewFolder` is in File ▸ New,
  the palette and the help.
- Each file in `app/explorer/` < 800 lines; no file of the crate > 2500 lines.
- `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings`,
  `cargo test --workspace` pass; `tests/data/commands.txt` and `docs/HELP.md` updated by their
  update commands.
- `CHANGELOG.md`, `ARCHITECTURE.md` §5.8, `GUIDE.md`, `ROADMAP.md` updated.

## 5. Out of scope

- ~~Moving folders by drag~~ — done afterwards: `Session::move_folder`, folder rows drag onto folders and the project.
- Several selected rows in the explorer (multi-select, QOL-43).
- Graph thumbnails on hover (QOL-43), type-ahead search, filtering by date.
- Changing the canvas inspector's counts (it counts home documents only: v6 shows
  `0 workbooks` on `Figures` although `Book1` is linked there) — worth a separate fix.
- Block-diagram connectors (WS-7), the data shelf of WS-8 option (c).
- MCP tools (no new kind of data); file format; `novaplot-session` beyond the prefs default.
- Renaming "Plot" menu entries or other menus to the new vocabulary (only explorer texts,
  their tooltips and the help table change here).
