# Smart interaction: plan (2026-12-04)

Design note, no code. How Novaplot can show what belongs together, let users focus on one part,
move things by dragging, guess sensible defaults and offer the right command at the right
moment. Every proposal below is grounded in the current code (paths and symbols as of commit
`c3d35a5`) and checked against ROADMAP Priority A (A1–A8, Open work) so that it neither repeats
what exists nor duplicates a planned package. Roadmap entries: ROADMAP.md §A9.

Sizes are delegation classes (S ≤ ~300 lines, M ≤ ~800, L above). Priority: **P1** high value
and low effort or a base for others, **P2** clear value but more effort or less often needed,
**P3** nice to have.

## Overview

| § | ID | Proposal | Area | Prio | Size | Depends on |
|---|---|---|---|---|---|---|
| 1 | SI-01 | Linked hover across graph, legend, worksheet and explorer | Linking | P1 | M | SI-02 |
| 2 | SI-02 | A selected plot shows its relatives (columns, other plots of the same data, results) | Linking | P1 | S | – |
| 3 | SI-03 | Emphasis: dim everything but the selection or the brushed rows | Linking | P2 | S | – (shares the veil with SI-04) |
| 4 | SI-04 | Focus one panel or layer of a graph, and back | Focus | P1 | S | – |
| 5 | SI-05 | Step through frames while one is maximised | Focus | P1 | S | – |
| 6 | SI-06 | Back / Forward through places (folder, frame, panel, row) | Focus | P2 | M | SI-04, SI-05 |
| 7 | SI-07 | Drops onto graph frames on the canvas and onto the empty canvas | Drag & drop | P1 | M | – (uses SI-13 when there) |
| 8 | SI-08 | Column drops that know the axis, the curve and the legend | Drag & drop | P1 | S | – |
| 9 | SI-09 | File drops that show and honour their target | Drag & drop | P2 | S | – |
| 10 | SI-10 | Reorder layers and swap panels by dragging | Drag & drop | P2 | M | – |
| 11 | SI-11 | Live preview of the result while dragging | Drag & drop | P3 | M | SI-07, SI-08 |
| 12 | SI-12 | Column roles guessed on import and paste (X, errors, labels, units) | Defaults | P1 | S | – |
| 13 | SI-13 | Plot advice: kind, axis scales and panel layout from the data | Defaults | P1 | M | SI-12 |
| 14 | SI-14 | Next-step hints after import, plot, fit and analysis | Defaults | P2 | M | SI-13 (for plot hints) |
| 15 | SI-15 | Command palette ranked by context, suggestions on an empty query | Discoverability | P1 | S | – |
| 16 | SI-16 | Disabled commands say why and what makes them available | Discoverability | P1 | S | – |
| 17 | SI-17 | Canvas and frame context menus from the registry | Discoverability | P2 | S | – |
| 18 | SI-18 | Hover previews of styles, plot types and colours | Discoverability | P2 | M | – |
| 19 | SI-19 | Select similar (same kind, same style, same data) | Selection | P2 | S | – |
| 20 | SI-20 | Repeat the last offset when duplicating; Alt shows distances | Canvas feel | P3 | S | QOL-26 |

Already there or planned elsewhere, therefore **not** proposed again (checked in the code or the
roadmap): brushing rows ↔ points in every graph (QOL-34, `Session::row_selection`, ring marks in
`app/viewer.rs` `row_marks`); columns of the active graph marked in the worksheet header
(`workbook_view::PlotMarker`, `plot_columns` in `app/viewer.rs`); drag columns onto a layer, onto
the bottom axis as X, plots to another layer or graph, legend reorder (`dnd::DropAction`,
`graph_view::drop_target`); data files dropped on a graph layer (`documents.rs`
`graph_drop_target`); date/time axes chosen automatically (`novaplot-plot/src/scene/axes.rs`
`effective_scale`); smart axis titles and units (QOL-25); maximised split view, Esc back to the
canvas (WS-4c); mini toolbar at the selection (QOL-21); snap guides, Align/Distribute, panel grid
builder (QOL-26); graph thumbnails on hover in the explorer and "Show graphs using this column"
(QOL-43); drag row numbers (QOL-70 rest); block-diagram connectors (WS-7); scrubbing numbers by
dragging (`DragValue` in the inspector already).

## Common ground

These rules hold for every proposal and are not repeated in the sections.

- **View state, not project state.** Hover, emphasis, focus and navigation history live in
  `WindowState` (`app/window_state.rs`) or `graph_view::ViewState`; they are never saved, never
  an undo step and never mark the project modified. Everything that changes the project goes
  through a `Session` method in one `transact` (one undo step), and MCP reaches the same method.
- **One preference group "Interaction"** in `novaplot_session::prefs::Preferences` (next to
  Appearance, General, Graphs, Worksheets, Files, Workspace) holds the switches below, each with
  label and help text in `inspectable!`: `link_hover` (SI-01), `emphasis_dims` (SI-03),
  `guess_column_roles` (SI-12), `plot_advice` (SI-13: off / suggest / apply), `next_step_hints`
  and `dismissed_hints` (SI-14, the latter free-form JSON like `last_options`),
  `hover_previews` (SI-18). Defaults are chosen so nothing changes data on its own.
- **Colour:** "belongs to the selection" uses the existing second colour
  `theme::Tokens::related` / `related_fill` / `related_row_fill` (already used by
  `app/related.rs` for workbooks of selected graphs); "is the selection" stays the accent. No new
  colours in views.
- **Hover delay:** linked highlights appear after the pointer rests ~120 ms on a target and go
  at once when it leaves, so sweeping the pointer across a graph does not flicker other panels.
- **Test kit:** proposals that react to hovering need one new gesture,
  `testkit::hover_at(app, pos, frames)` (pointer moved, no button, `frames` frames run), next to
  `click_at` and `pointer_drag`. Drags use `pointer_drag`; drops of OS files `drop_files`.
- **Commands:** every new action is one entry in `commands.rs` (id, place, icon, label,
  description, shortcut where frequent, `needs`, `ctx`), recorded in `tests/data/commands.txt`
  (`NOVAPLOT_UPDATE_COMMANDS=1`), with a CHANGELOG line and regenerated help. Gestures alone are
  never the only way to an action.

---

## 1. SI-01 Linked hover across views

**User value.** Resting the pointer on a curve shows at a glance where its data come from and
where else they are used, without clicking or opening anything.

**Behaviour.**
- Hover sources: a plot in a graph (curve, symbol, legend entry), a worksheet column header, a
  plot or column row in the explorer parts (`app/explorer/parts.rs`), a row of the results panel.
- Each source sets `WindowState::hover_link: Option<LinkKey>` with `LinkKey::Plot { graph:
  DocId, layer, plot }` or `LinkKey::Columns { sheet: DocId, cols: Vec<String> }` (column names,
  as `PlotMarker` matches them, so renaming does not break a frame in flight).
- Consumers, all tinted with `Tokens::related`, in every visible frame and window of the
  project:
  - worksheet frames: header tint on the X, Y, error and label columns of the hovered plot;
  - graph frames: a thin related-colour outline (the existing `highlight_lines` of
    `graph_view`) on every *other* plot that reads one of the same columns, also in other graphs;
    their legend rows get the related row fill;
  - explorer: the rows of the source sheet, the result sheets made from it
    (`Session::dependents_of`, `plot_provenance`) and the graphs using it;
  - hovering a column header does the same in reverse: every plot reading that column is
    outlined.
- Nothing scrolls, opens, raises or selects. Frames that are not visible are not changed; the
  explorer shows a count ("used in 3 graphs") in the hover tooltip instead.
- Off: preference `link_hover`. Large projects: the lookup is cached per project revision.

**Where.** Session: the query of SI-02 (`plots_using`). Window: `hover_link` in `WindowState`,
set during the UI pass by `graph_view` (its existing hover pick at `graph_view/mod.rs` "Hover
highlight and tooltip"), `workbook_view` (header hover) and `explorer/parts.rs`; read the next
frame by `app/viewer.rs` when it fills `PlotMarker` (new field `related: bool`) and the graph
`ViewState` (new `related_plots: Vec<(layer, plot)>`). Tests: `app/tests/linked_hover.rs` with
`hover_at`.

**Risk.** One-frame lag between source and consumers (acceptable; egui repaints on hover).
Repaint cost with many frames: only frames whose related set changed repaint their overlay; the
raster cache of graphs is untouched (overlay drawn on top).

## 2. SI-02 A selected plot shows its relatives

**User value.** After clicking a curve the user sees which columns, results and other graphs
belong to it, and can jump there in one click.

**Behaviour.**
- Selecting a plot (or several, `Session::selected()`) marks its columns as "selected" in every
  workbook frame on the canvas, not only while that graph is the active one (today
  `plot_columns(project, active_graph, selection, wb)` in `app/viewer.rs` covers the active graph
  only).
- Other plots in any graph that read the same Y column (same sheet and column) get the related
  outline (as SI-01, but sticky while selected).
- The status line (middle part, QOL-103) reads "Data: Book1 B vs A · also in Graph3, Graph5 ·
  fit report FitNL1"; each name is a link (select frame / open), Ctrl/⌘-click opens beside
  (WS-4c). The inspector's "Made by" box (O-1) is unchanged.
- A worksheet column selected shows the reverse line: "Plotted in Graph1 (2), Graph3".
- Commands: `plot.go_to_data` ("Go to data", selects the columns in their frame and scrolls
  there) and `column.show_plots` ("Show plots of this column", selects their frames); ctx
  `P_PLOT` and `P_SHEET_HEADER`. QOL-43 names the second for the explorer; this package delivers
  the command and the explorer reuses it.

**Where.** Session: `Project::plots_using(sheet: DocId, cols: &[&str]) -> Vec<PlotRef>` and
`Project::columns_of_plot(PlotRef) -> Vec<(DocId, String, ColumnRole)>` in
`novaplot-session/src/dependents.rs` (next to `sources_of_graph`, `dependents_of`); MCP
`get_properties` of a plot or column returns `used_by` (one line in `mcp/tools/objects.rs`).
Window: `app/related.rs` grows `related_plots(project, selected)` beside `related_docs`;
`app/viewer.rs`, status bar in `app/menus.rs`. Tests: `app/tests/related_plots.rs`, a session
test per query.

**Risk.** Low. Grouped plots (`grouping.rs`) read a group view of a sheet; `plots_using` must
resolve `Project::source_sheet` the same way the renderer does.

## 3. SI-03 Emphasis: dim the rest

**User value.** In a graph with twenty curves, or after brushing ten rows, the interesting part
stands out instead of being ringed in a crowd.

**Behaviour.**
- Command `view.emphasis` ("Emphasise selection", toggle, ctx `P_PLOT | P_LAYER`, shortcut to
  be chosen free in the graph scope): while on, every layer that contains a selected plot is
  veiled with the surround colour at 70 % opacity, and the selected plots are redrawn on top in
  their own colours (from the built scene's paths, as `highlight_lines` already does for the
  selection). With a row selection (QOL-34), the points of the selected rows are redrawn on top
  instead of ringed, so brushing reads as "these points, the rest greyed".
- The preference `emphasis_dims` makes it the default whenever something is selected.
- Escape or clicking empty space ends emphasis together with the selection. Export, copy as
  picture and presentation never show the veil.

**Where.** `graph_view/emphasis.rs` (new file): veil and redraw, called after the raster in
`graph_view::show`; flag in `ViewState`. The veil is shared with SI-04. Tests in
`graph_view/tests.rs` (pixels of a non-selected curve are lighter) and a gesture test.

**Risk.** Redrawing very dense plots on top: reuse the decimated `highlight_lines` (tested with
200 000 points). Symbols with fills must be redrawn as filled shapes, not outlines.

## 4. SI-04 Focus one panel or layer

**User value.** In a 2×2 panel figure the user can look at and edit one panel at full size and
come back to the whole figure in one key press.

**Behaviour.**
- Command `view.focus_layer` ("Focus this panel", ctx `P_LAYER | P_PLOT | P_AXIS`, needs a graph
  with more than one layer); also a small "expand" button in the top-right corner of a layer
  while the pointer is over it in multi-layer graphs (icon from the set, `IC_…`).
- The page view zooms and pans so that the layer's rectangle *including* its axis labels and
  titles fills the view (the same `ViewState` zoom the Zoom commands use); the other layers stay
  where they are but are veiled (SI-03 veil). It is a view, not a new layout: what is shown is
  exactly what will be exported, and every edit works as usual on the real layer.
- While focused: PageDown / PageUp (or the "next/previous panel" buttons beside the expand
  button) step to the next layer in reading order (top to bottom, left to right; insets after
  their host); Esc, the button again, or "Show whole page" return to the previous view (zoom and
  pan as before focusing).
- Double-click on the plot area keeps resetting the data zoom (QOL-60); focusing is never bound
  to a double-click (see "Not recommended").

**Where.** `graph_view/focus.rs` (new): rect of a layer with its decorations from the built
scene (`LayerGeometry` plus axis boxes), saved previous view, stepping order; command in
`commands.rs`, run in `app/run.rs`. MCP: none needed (view state); `screenshot` with
`NOVAPLOT_SELECT=layer:1` + a new `NOVAPLOT_FOCUS=1` for visual checks. Tests:
`app/tests/focus_layer.rs` (focus, step, Esc restores the zoom).

**Risk.** Low. Layers with `area` links (insets) must focus the inset, not the host.

## 5. SI-05 Step through frames while maximised

**User value.** Looking through ten graphs one by one at full size, like slides, without going
back to the canvas between them.

**Behaviour.**
- While exactly one frame of the folder is maximised (single tile), Next / Previous frame
  (`view.next_tab` Ctrl+Tab, `view.previous_tab`) replace it by the next frame, *maximised*,
  instead of raising a normal frame behind the canvas. Order: graphs in presentation order
  (WS-9, `Project::presentation_order`), then workbooks and notes in reading order.
- The title bar of the maximised frame shows "3 / 8" and two small arrows; Esc restores the
  canvas with the last frame selected and scrolled into view.
- With several tiles (split view), stepping replaces the focused tile only.

**Where.** `app/tabs.rs` (`Cmd::NextTab | Cmd::PreviousTab`, today it calls `self.open`, which
raises and un-hides), `app/canvas_tiles.rs` (replace focused tile), title bar in
`app/canvas.rs`. Tests: `app/tests/step_frames.rs`. Check first what `open` does with an
existing maximised tile today; the package may only need the order and the indicator.

**Risk.** Low.

## 6. SI-06 Back / Forward through places

**User value.** After "Go to data", "Show dependents" or focusing a panel, the user returns to
where they were with one key, as in a browser or an IDE.

**Behaviour.**
- A per-window history of places: shown folder, maximised frames, focused layer (SI-04),
  worksheet row jumped to (QOL-93, read-out double-click), canvas pan and zoom. A place is
  recorded when the user *jumps* (go to data, open from explorer, show dependents, go to home
  folder, focus panel, step frames), not on every pan.
- Commands `view.back` / `view.forward` (Alt/Option+← / →, scope elsewhere so worksheet and text
  editing keep the arrows; mouse buttons 4 and 5). At most 50 places; places whose documents are
  gone are skipped.

**Where.** `app/navigation.rs` (new) with `WindowState::nav`; hooks in `NovaplotApp::open`,
`canvas_mode` maximise/restore, `focus.rs`. Tests: `app/tests/navigation.rs`.

**Risk.** Medium: deciding which transitions are "jumps" needs care so the history is not
cluttered. Keep the list of recording sites explicit in one function.

## 7. SI-07 Drops onto graph frames and the empty canvas

**User value.** On the canvas — the normal view since WS-1 — a column dragged from a worksheet
frame onto a graph frame lands in that graph; today nothing happens unless the graph is
maximised.

**Behaviour.**
- Graph frames in canvas mode are view-only (`ViewState::read_only`, `app/canvas_mode.rs`), and
  `graph_view::show` ignores drops when `read_only` (`graph_view/mod.rs`, "Drops from other
  widgets"). New: view-only graphs still accept drops; every other edit stays off.
- Below 100 % canvas zoom the whole frame is the target: drop into the layer under the pointer
  if the scaled scene geometry is known, else layer 0; the hint says which ("plot in layer 2 of
  Graph3").
- Columns, a sheet or a workbook dropped onto the *empty* canvas create a new graph frame whose
  top-left corner is at the drop point (`DropAction::NewGraph` / `NewGraphFromBook` plus the
  frame rect), one undo step "Plot B, C in new graph". With SI-13 the new graph uses the plot
  advice.
- A plot dragged out of one graph frame onto another moves it (Alt: copy), as between maximised
  graphs today (`DropAction::MovePlot`).

**Where.** `graph_view/mod.rs` (drop branch gate: `!state.read_only || state.accepts_drops`),
`app/canvas.rs` (empty-canvas target, frame-level highlight below 100 %), session
`plot_selection` with an optional frame rect (or `place_frame` inside the same `transact`).
Tests: `app/tests/canvas_drops.rs` with `pointer_drag` from a worksheet header to a graph frame.

**Risk.** Medium: the canvas below 100 % draws graphs as pictures; mapping the pointer to a
layer needs the frame's transform. Start with "layer under pointer at ≥ 100 %, layer 0 below".

## 8. SI-08 Column drops that know the axis, the curve and the legend

**User value.** Where a column is dropped says what it becomes: on the right axis a second Y
scale, on a curve its error bars, on the legend a new entry at that place.

**Behaviour** (extends `graph_view::drop_target`; today: layer area → add Y, bottom band → X):
- **Left axis band:** add as Y on the left (same as the layer area, but stated).
- **Right axis band:** add as Y on a right axis: if the layer has a right-Y partner layer, plot
  there; else create one (`Session::add_layer(graph, NewLayer::RightY { host })` as
  `plot_double_y` does), one undo step "Plot C on a right Y axis".
- **Top band:** use as X of a top-axis partner layer only if one exists; otherwise no target.
- **Onto a curve** (pick within hit tolerance): "Use C as Y error of <plot>" (new
  `DropAction::SetError { …, axis: Y }`), Shift: X error. Column role is not changed in the
  sheet; only the plot's error source is set.
- **Onto the legend:** add the plot(s) and put their entries at the insertion line (as
  `MovePlot` with `to_index`).
- **Shift held over the layer area:** replace the Y of the selected plot instead of adding
  (`DropAction::ReplaceY`).
- The preview label (`dnd::set_hint`) always states the outcome; ambiguous places show no target
  rather than guessing.

**Where.** `dnd.rs` (`DropAction` variants), `graph_view/mod.rs` `drop_target` (bands of the
other axes, curve pick), `app/actions.rs` (apply), session `arrange.rs` (`set_plot_error`,
`replace_plot_y`). Tests: `app/tests/axis_drops.rs` (one test per target).

**Risk.** Low. Pick tolerance on a curve vs. the layer area: the curve wins only within the
existing `HIT_TOLERANCE`.

## 9. SI-09 File drops that show and honour their target

**User value.** Dragging a file over the window shows where it will go before letting go, and a
workbook frame accepts it as a new sheet.

**Behaviour.**
- While OS files hover, instead of the full-window veil "Drop files to import them"
  (`app/documents.rs`), the target under the pointer is outlined with what will happen: graph
  layer ("Import and plot in layer 1 of Graph2", exists on release today), workbook frame ("Add
  as new sheet of Book3"; Alt: "Append rows to Book3", only if the column count matches),
  explorer folder row ("Import into folder Samples"), elsewhere ("Import" as today; Shift:
  "Import like last time").
- Each is one undo step; the remembered import settings (QOL-11) are used without a dialog for
  graph, workbook and folder targets; elsewhere the dialog opens as today.

**Where.** `app/documents.rs` (hover target, `import_into_book`), session `import_files.rs`
(target book / folder). Tests: `app/tests/file_drop_targets.rs` with `drop_files`.

**Risk.** Platform: winit reports the pointer position during an OS drag on macOS and Windows,
but not reliably on Wayland/X11; there the window falls back to today's veil and dialog.

## 10. SI-10 Reorder layers and swap panels by dragging

**User value.** Rearranging a panel figure (swap (a) and (d)) or changing which layer is drawn
on top is a drag, not a series of inspector edits.

**Behaviour.**
- In a graph whose layers form a panel grid (`Session::arrange_panels`), Shift+drag of a layer
  (today: moves it freely) onto another panel's cell swaps the two panels' areas; the target cell
  is outlined, the source shows a ghost frame. Plain Shift+drag elsewhere keeps moving freely.
  Panel labels (a), (b) … follow the reading order if they are generated (QOL-26).
- In the object tree and the explorer parts, layer rows can be dragged to change drawing order
  (`Session::move_layer`, exists in `arrange.rs`), with an insertion line.
- One undo step each ("Swap panels", "Move layer").

**Where.** `graph_view/edit.rs` (layer drag), `dnd.rs` (`Payload::Layer`,
`DropAction::SwapLayers`), session `arrange.rs` (`swap_layer_areas`), explorer
`parts.rs`/`tree.rs`, inspector tree. Tests: `app/tests/panel_swap.rs`.

**Risk.** Medium: linked axes and `area` links (insets) must move with their host; reuse the
link fixing that `move_layer` already has (`layers.rs` test
`deleting_and_moving_layers_keeps_links_valid`).

## 11. SI-11 Live preview while dragging

**User value.** The user sees the curve appear in the target layer (with the axis range it
would get) before releasing, so a wrong target is obvious.

**Behaviour.** While a drop target of SI-07/SI-08 is under the pointer for ~200 ms, the graph
draws the result of the drop as a dashed ghost: a copy of the graph with the action applied,
built once per (target, payload) and cached; axes rescale in the ghost only if the layer's
range is automatic. Leaving the target removes it.

**Where.** `graph_view/drop_preview.rs` (new): apply the `DropAction` to a cloned project via
the same session function in a scratch `Session` (no undo, no prefs), build the scene off the
UI thread with the preview-job mechanism of F-3.

**Risk.** Performance on large data and complexity; P3 until SI-07/08 are in use.

## 12. SI-12 Column roles guessed on import and paste

**User value.** Error columns, labels and units in headers are recognised, so the first plot
already has error bars and axis units.

**Behaviour.**
- After every import and paste-as-workbook, `infer::guess_roles` proposes roles beyond today's
  "first X, rest Y" (`novaplot-io/src/lib.rs` `label_columns`):
  - a numeric column right after a Y whose name matches error patterns (`err`, `error`, `sd`,
    `std`, `sigma`, `unc`, `±`, `d<name>`, `<name>_err`, `delta <name>`) → `YErr`; same after an
    X → `XErr`;
  - a text column → `Label` (never `Group` automatically);
  - a header like `Voltage (mV)` or `U [V]` → long name `Voltage`, units `mV` (only if the
    reader did not set units already);
  - a first column that is not monotonic while a later numeric column is strictly monotonic →
    no change, but a hint (SI-14) "Use D as X?".
- The guesses are applied inside the import's undo step; a notice says what was guessed
  ("C as error of B, units from headers") with the action "Undo guesses" (one undo step back to
  plain roles). Preference `guess_column_roles` (default on).

**Where.** `novaplot-session/src/infer.rs` (new, pure functions with tests on named fixtures),
called from `import_files.rs` and `create.rs` `paste_as_workbook`. MCP: the import tools report
the guessed roles in their result text. Not in `novaplot-io` (readers stay format-only).

**Risk.** False positives ("std" as a sample name). Only adjacent columns are considered, and
the notice makes every guess visible and undoable.

## 13. SI-13 Plot advice: kind, scales and layout from the data

**User value.** A first graph that fits the data — heatmap for a grid, polar for angles, log axis
for six decades, panels for many quantities — instead of always a line plot.

**Behaviour.**
- `infer::advise_plot(project, &[PlotSelection]) -> PlotAdvice { kind, x_scale, y_scale,
  layout, reasons: Vec<String> }`, deterministic rules in a table:
  - X and Y columns form a regular grid (every (x, y) pair once, n_x × n_y = rows) or a Z
    column is designated → Heatmap (contour as second choice);
  - X named or unit-tagged as an angle (`theta`, `phi`, `angle`, `azimuth`; `°`, `deg`, `rad`)
    with values inside [0, 360] or [0, 2π] → polar coordinates;
  - all values of an axis positive and max/min ≥ 10³ → Log₁₀ on that axis;
  - categorical X → column plot; only one numeric column → line against row number;
  - more than six Y columns with at least two different units → stacked panels, one per unit
    (`stack_panels`); same unit → one layer;
  - date/time X is already handled by the renderer (`effective_scale`) and needs no rule.
- Where it is used:
  - **Plot setup** (QOL-14): the suggested kind is preselected and shown as a chip with its
    reason ("Heatmap: X and Y form a 50 × 40 grid"); other kinds stay one click away.
  - **New command** `plot.smart` ("Quick plot", frequent, shortcut) in the toolbar's worksheet
    context and on drops onto the empty canvas (SI-07): plots the selection with the advice.
  - The explicit kind buttons (`plot.sheet_line` …) keep their kind; only scale and layout
    advice are offered there, as a hint (SI-14), never applied.
- Preference `plot_advice`: off / suggest (default: chip and hint only) / apply (Quick plot and
  canvas drops use it).
- MCP: tool `advise_plot` (selection in, advice with reasons out) in `mcp/tools/graphs.rs`,
  schema in `mcp/schema.rs`; `plot` tools accept `kind: "auto"`.

**Where.** `novaplot-session/src/infer.rs` (shared with SI-12), `plot_setup.rs`, `commands.rs`,
`app/run.rs`; `Project::graph_from_workbook` (`project.rs`, always `PlotKind::Line` today) takes
the advice when the preference says apply. Tests: session rules on synthetic data (grid, angles,
decades, units); `app/tests/quick_plot.rs`; `mcp/tests/graphs.rs` entry.

**Risk.** A wrong guess is worse than no guess, so "suggest" is the default and every advice
carries its reason. The grid test must be O(n) with a hash of pairs.

## 14. SI-14 Next-step hints

**User value.** After a step the program offers the usual next one in a corner, so new users
discover fitting after plotting, and experts can ignore it.

**Behaviour.**
- A notice may carry up to three actions: `Notice::actions: Vec<NoticeAction { label,
  command: &'static str }>` (command ids of the registry, no arguments until O-5). The toast
  shows them as small buttons; it is non-modal and fades after 8 s (hover keeps it).
- Rules in one table `novaplot_session::notice::NEXT` (like `HINTS`): after import → "Plot",
  "Quick plot" (SI-13); after a new graph from one curve → "Fit…", "Find peaks"; after a kept fit
  → "Add result box", "Fit all plots of the layer"; after find peaks → "Fit peaks"; after SI-12
  → "Undo guesses"; after SI-13 advice not applied → "Use log Y".
- Each toast has "Don't suggest this again" (adds the rule id to `dismissed_hints`); the
  preference `next_step_hints` turns all off. MCP results list the same actions as `next`, so AI
  clients see them too.

**Where.** `novaplot-session/src/notice.rs` (field, table, test per rule), toast drawing in
`notices.rs`, click → `Cmd` in `app/run.rs`. Tests: `app/tests/next_hints.rs` (import → toast
button → plot exists), session tests of the table.

**Risk.** Nagging. Limit to one toast per user action, never during a running dialog, and
measure: every rule must name the command it offers so it can be tested and turned off.

## 15. SI-15 Command palette ranked by context

**User value.** Typing "fit" with a curve selected shows the fit commands for that curve first;
opening the palette without typing shows what fits the selection and what was used last.

**Behaviour.**
- Score (today `fuzzy_score` only, `app/panels.rs` `palette_ui`) becomes: fuzzy score + bonus
  when available now (`availability::availability` is `Ok`) + bonus when the command's `ctx`
  contains the selected part (`GraphPart::flag`, `SheetPart::flag`) or its `scope` matches the
  front document + recency (last 20 commands run in this window, kept in prefs as free-form
  JSON `recent_commands`) + `frequent()`. Unavailable commands sink to the end, greyed, with the
  reason (SI-16).
- Empty query: two short sections, "For this selection" (the first entries of
  `context_groups(part)`) and "Recent".
- Stable: ties keep table order, so the list does not jump while typing.

**Where.** `app/panels.rs` (palette), a pure `rank(items, query, ctx) -> Vec<…>` in a new
`app/palette_rank.rs` with unit tests; recency written in `app/run.rs` when a command runs.
Tests: `app/tests/palette_rank.rs`.

**Risk.** Low.

## 16. SI-16 Disabled commands say why

**User value.** A greyed menu entry tells what is missing ("Select a plot first") instead of
repeating the description.

**Behaviour.** The disabled tooltip of menu items, context menu items, toolbar buttons and
palette rows shows `availability::sentence(reason)` above the description; where the reason is
a missing selection kind, it adds the gesture ("Click a curve in the graph"). The same text is
what MCP `list_commands` already returns.

**Where.** `context_menu.rs` `command_item_checked` (today `on_disabled_hover_text(s.description)`),
`app/menus.rs` (menu and toolbar), palette (SI-15). The callers pass the reason instead of a
bool (`Result<(), String>` from `availability`). Tests: one gesture test hovering a disabled
item.

**Risk.** Low.

## 17. SI-17 Canvas and frame context menus from the registry

**User value.** Right-clicking the canvas, a frame or several selected frames offers the same,
complete set of commands as the menus, with shortcuts, and new commands appear there by
themselves.

**Behaviour.** New context flags `P_CANVAS` (empty canvas), `P_FRAME` (title bar or body of a
frame; with several frames selected the commands act on all), used by `ctx(…)` in
`commands.rs`. The hand-written lists in `app/canvas.rs` (background menu near
`bg.context_menu`, title bar menu near `title_resp.context_menu`) are replaced by
`context_menu_items(P_CANVAS)` / `(P_FRAME)`. Frame menus get Maximise, Present from here,
Show sources here, Show dependents, Align/Distribute (when several), Close.

**Where.** `commands.rs` (flags, entries), `context_menu.rs`, `app/canvas.rs`. Tests: the
existing canvas menu tests keep passing; one test per new flag.

**Risk.** Low; the `u16` flag set has room (bits 10–15).

## 18. SI-18 Hover previews

**User value.** Before committing, the user sees what a style, plot type or colour would look
like on their own graph.

**Behaviour.**
- Hovering an entry of the style menu (`style_menu.rs`), a plot-type entry of the toolbar
  drop-down with a plot selected, or a swatch of the colour field (QOL-90) for ~250 ms shows the
  graph with that change; leaving restores it; clicking applies it as today (one undo step).
- The preview is a view: the graph view draws a cloned graph with the change applied, never the
  project's graph; no undo step, no revision change.
- Preference `hover_previews` (default on); never during presentation.

**Where.** `graph_view::ViewState::preview: Option<Graph>` drawn instead of the project graph;
helpers in the session that apply a style or property to a `Graph` value without a transaction
(`Style::apply` already works on a graph; property set via `Inspect`). Tests: gesture test that
the project is unchanged after hovering and leaving.

**Risk.** Medium: the raster cache key must include the preview, and big graphs may take longer
than the hover; skip the preview when the last build of this graph took over ~150 ms.

## 19. SI-19 Select similar

**User value.** "All curves like this one" or "all axis titles" in one command, then one
inspector change for all of them (QOL-57 multi-edit already exists).

**Behaviour.** Commands in Edit › Select and ctx `P_PLOT | P_TEXT | P_AXIS | P_SHAPE`:
`edit.select_same_kind` (every part of the same kind in the graph), `edit.select_same_style`
(plots with the same kind, colour and line/symbol style), `edit.select_same_data` (plots that
read the same sheet). Result goes into `Session::selection` / `also_selected` via `select_all`.

**Where.** `novaplot-session/src/selection.rs` (matching functions, tested), `commands.rs`,
`app/run.rs`; MCP `select` gains `similar_to` (or the commands are reachable through
`run_command`, which is enough).

**Risk.** Low. Selection is per active graph (ARCHITECTURE §5.3); across graphs is out of scope.

## 20. SI-20 Repeat offset on duplicate; distances with Alt

**User value.** Figma-like layout speed: duplicate a text, move it, duplicate again — the third
lands at the same spacing; holding Alt over another object shows the gaps to it.

**Behaviour.**
- `edit.duplicate` remembers the offset between the last duplicate and its original if the
  user moved the copy right after; the next duplicate of that copy uses the same offset. Any
  other edit forgets it.
- With one object selected and Alt held, hovering another object of the page draws the
  horizontal and vertical distances (in the length unit of the preferences, QOL-89) between
  their boxes; over the layer, the distances to its edges.

**Where.** `graph_view/edit.rs` (offset memory in `ViewState`), overlay next to the snap guides
of QOL-26 (reuse its geometry functions). Tests in `graph_view/tests.rs`.

**Risk.** Low; after QOL-26 so the guide drawing exists once.

---

## Not recommended

| Idea | Why not |
|---|---|
| Apply inferred plot kinds and log axes silently | Unpredictable: the same columns would plot differently after one value changes. SI-13 suggests with a reason; "apply" is an explicit preference. |
| Focus a panel by re-laying it out to fill the page (a temporary graph with only that layer) | Breaks "what you see is what you export", needs path remapping for every edit, inspector path and MCP selection. SI-04 zooms the view instead. |
| Double-click on the plot area to focus a panel | Double-click already resets the data zoom (QOL-60), and on the canvas a double-click maximises the frame (WS-4c). A third meaning would make both unreliable. |
| Brushing across different sheets by row number | Rows of two sheets have no shared identity; row 17 of a result sheet is not row 17 of the source after a filter, sort or reshape. Linking across sheets needs a key column model first; until then brushing stays within one sheet (QOL-34). |
| Hover that scrolls worksheets, raises frames or switches folders | Steals the user's place while they only move the mouse. SI-01 tints what is visible; jumping is a click ("Go to data", SI-02). |
| LLM-based guessing of plot types or column roles inside the app | Non-deterministic, needs network, not testable; AI clients already reach every command through MCP (`advise_plot` gives them the rule-based advice). |
| Editing data points by dragging them on the graph (Igor "draw wave") | Accidental data changes on a canvas that is mostly used for viewing; masking and box selection (QOL-34) cover the real need. |
| Gesture-only navigation (trackpad swipe as the only Back) | Every action must be a command (CLAUDE.md); swipes may map to `view.back` in addition, not instead. |
| A second mini toolbar, snap guides or a panel grid builder in this plan | Planned as QOL-21 and QOL-26; SI-10 and SI-20 build on them instead of duplicating them. |
| Auto-arranging frames on the canvas whenever a document is added | Moves what the user placed; the canvas places new frames at the next free spot (WS-1) and offers Tile/Cascade on demand. |
