# Design note: several windows on one project (MW)

Status: proposal, 2026-11-22. Prepares the MW packages for docs/ROADMAP.md (§A8 neighbourhood).

> Multi-window is "a really important feature". (user, 2026-11-22)

## 0. Where we are

- One process shows one project in one native window (`NovaplotApp`, `app/mod.rs`). The window
  holds the `Session` (project, undo history, active graph and book, selection, row selection,
  preferences, fit workbench) and all view state: the dock (`dock`), the canvas
  (`canvas: CanvasState`, pan and zoom per folder, selected frames, drags), the shown folder
  (`current_folder`, `all_data`), graph and grid views (`views`, `grids`, keyed by document
  index), panels (`show_project`, `show_inspector`, …, `inspector`, `panel_*`), the dialogs
  (`formula`, `fit`, `export`, `plot_setup`, `op_pane`, …), toasts and presentation view.
- File › Open in new window (`file.open_new_window`) starts a **second process**
  (`system_open::open_in_new_window`) for another project file. It shares nothing with this one.
- Inside the window, the canvas already has movable "windows": frames (WS-1, WS-4). Their
  commands are labelled *window* (View › Windows: "Close window" `⌘W`, "Cascade windows", …).
- The window layout (QOL-74) lives in `Preferences::window` (`WindowLayout` in
  `novaplot-session/src/prefs.rs`): size, position, maximised, panels, dialog positions, and the
  tool tabs of the last saved project. The store merges keys per write, so two processes do not
  overwrite each other.
- Presentation view (`app/presentation.rs`) switches the one window to full screen and hides
  the chrome; while presenting, nothing can be edited.
- The MCP endpoint (`mcp/server.rs`, `GuiServer`) is one per process; bridges pick the window
  that had the focus last (`GuiServer::focused`).

Rendering facts that matter here: graphs are rasterised on the CPU (`graph_view/raster.rs`)
and drawn as egui textures (`TextureHandle`), cached in egui temp memory under
`resp.id.with("scene")`; the backend is eframe 0.36 with **glow** (`novaplot-gui/Cargo.toml`
features `glow`, `wayland`, `x11`).

## 1. User view

### 1.1 Scenarios

1. **Second monitor with a graph.** The main window on the laptop holds explorer, inspector and
   the worksheet; the graph being tuned is alone in a window on the external monitor at 100 %.
   Every inspector edit in the main window redraws it there at once.
2. **Second monitor with a folder canvas.** `Report/Ch2` is open as a canvas in a second window
   on the big screen; the main window shows `raw`. Dragging a frame between the two windows
   moves (or, with `⌥`/`Alt`, places a reference of) the document, as dragging onto a folder in
   the explorer does today (WS-8b).
3. **Worksheet beside its graphs.** A workbook torn out into its own narrow window, the canvas
   with three graphs in the main window. Selecting rows rings the points in all graphs
   (row selection is already project-wide).
4. **Presentation on the projector while editing.** View › Present in new window opens a
   borderless full-screen window on the projector; the laptop keeps the full main window.
   Fixing an axis label on the laptop updates the projector immediately. Page Up/Down and the
   arrow keys step through slides when the presentation window has the focus.
5. **Comparing two folders.** Two canvas windows side by side (`Sample A`, `Sample B`), each with
   its own pan and zoom. (A split inside the main window is the cheaper cousin; see §3, option b.)
6. **Tear a frame out and dock it back.** Drag a frame's title bar beyond the edge of the window:
   on release, the document opens in its own window at the pointer. In that window, "Dock back"
   (title-area button and command) closes it and shows the frame on its canvas again, where it
   was. The frame command "Move to new window" does the same without dragging.

### 1.2 What a window shows

| Kind | Content | Chrome |
|---|---|---|
| **Main** (exactly one) | today's window: explorer, canvas of the shown folder, inspector, tool tabs, status bar | full |
| **Canvas** | the canvas of one folder (its own pan, zoom, frame selection); title "Project – Folder" | menu bar, compact toolbar (context part only), status line; explorer and inspector off by default, can be shown per window |
| **Document** | one workbook, graph or note filling the window, no canvas | menu bar, compact toolbar, "Dock back" |
| **Presentation** | one graph, full screen, presentation keys | none (toolbar fades in on movement, as today) |

All windows show the same project; another project still opens in another process (today's
File › Open in new window, unchanged). A document has one frame on its canvas; while it is
shown in a document window, its frame is drawn as a placeholder ("Shown in window 2", click
brings that window to the front). A graph can additionally be presented or shown in a canvas
window at the same time; each window has its own zoom of it.

### 1.3 Menus, toolbars, inspector

- egui draws menus inside the window (there is no native macOS menu bar today), so **every
  window has its menu bar**, built from the same `commands.rs` registry. Availability is computed
  for that window's front document; commands that need a canvas are unavailable in document and
  presentation windows with the reason "this window shows one document".
- New top-level menu **Window** (macOS convention): New window (canvas of the
  shown folder), Move to new window (front frame), Dock back, Present in new window, Minimize
  (`⌘M`), Next window (`` ⌘` ``, `Ctrl+F6` elsewhere), Close window (`⌘⇧W`), then the list of
  windows (check mark at the focused one). The frame arrangement commands (cascade, tile, arrange
  by type, list of frames) move from View › Windows into this menu as a section "Frames".
- **One inspector** in principle: the main window's inspector shows the selection, wherever it
  was made. Canvas windows can show their own inspector panel (it shows the same, the selection
  is one), useful when the main window is on another screen.
- Dialogs (formula, export, plot setup, styles, …) and the operation pane open in the window
  where they were invoked, and run on that window's front document.

### 1.4 Focus, selection, undo

- **Which window commands act on:** a menu click, toolbar click or context menu acts on the
  window it was made in; a shortcut acts on the focused window (egui gives key events only to
  the focused viewport). MCP acts on the last focused Novaplot window unless a `window` is named.
- **Selection is one, project-wide**, as today: `Session::selection` lives in the *active*
  graph. Focusing a window or clicking into it makes its front document active (as clicking a
  frame does today), so the selection moves with the user's attention. A graph shown in two
  windows draws the selection in both.
- **Undo is one history** (`Session` already owns it). `⌘Z` in any window undoes the last step
  of the project, whichever window made it; the notice names the document. Windows do not jump.
- **Closing:** closing a canvas, document or presentation window only closes the view (no
  question, nothing changes in the project). Closing the main window closes the project: it asks
  to save as today, then closes every window of the project (default; open question 1).

### 1.5 Remembered across sessions, per project

Secondary windows (kind, folder or document id, size, position, full screen) are remembered per
project file, per machine, in the preferences (beside today's `WindowLayout` tabs), and reopened
when that project opens. A position on a screen that is gone falls back to the main window's
screen (the existing off-screen check in `keep_layout`). View › Reset layout closes secondary
windows and forgets them for this project.

## 2. Engineering

### 2.1 egui/eframe viewports

- eframe 0.36 native supports several viewports with **both glow and wgpu**; we keep glow. The
  glow integration uses **one painter and one GL context for all viewports**
  (`glow_integration.rs`: "one painter shared by all viewports"), so egui textures, including the
  raster cache of graphs, are uploaded once and drawn in any window.
- **Immediate viewports** (`Context::show_viewport_immediate(id, builder, FnMut(&mut Ui,
  ViewportClass))`) run inside the root's pass on the main thread, can borrow `&mut self`, and
  close when not shown in a pass. Cost: any window's repaint runs the UI of all windows.
- **Deferred viewports** (`show_viewport_deferred`, callback `Fn + Send + Sync + 'static`) repaint
  independently, but need their state behind `Arc<Mutex<…>>`. `NovaplotApp` and `Session` are not
  built for that (single owner, `&mut` everywhere, channels and job handles inside), and the root UI
  would lock the same session on every pass.
- **Decision: immediate viewports.** Novaplot repaints on demand (no constant animation), and a
  graph in a window that did not change is a texture draw, so N windows cost roughly N light UI
  passes. Deferred is reconsidered only for presentation windows if MW-8 measures a problem.
- **Repaint:** `request_repaint` from jobs and MCP wakes the root; with immediate viewports that
  repaints all windows, which is what we want after a model change.
- **Memory per viewport:** egui keeps areas (dialog positions), keyboard focus and popups per
  viewport, but `ctx.data` (Id-keyed temp and persisted state) is shared. Ids that are equal in
  two windows collide: panel states (`Id::new("project")`, `"inspector"`), the graph scene cache
  (`resp.id.with("scene")`), grid scroll state. MW-1 salts these Ids with the window id.
- **DPI per monitor:** each viewport has its own `pixels_per_point`; the raster `SceneKey`
  already contains `px_per_pt`, so a graph on a Retina screen and on a 1× projector rasterises
  twice, correctly (with the salted cache Id). egui keeps font atlases per scale factor; two
  monitors with different scales cost one more atlas texture.
- **Monitors:** egui reports only the current monitor's size (`ViewportInfo::monitor_size`), not
  a list. "Present on the other screen" therefore opens the presentation window where it was
  last (remembered) or beside the main window and lets the user move it before going full
  screen; a monitor list needs winit access that eframe does not expose (upstream issue).
- **Hidden root:** eframe keeps running the root UI while a child window is visible
  (`is_viewport_or_descendant_visible`), so a minimised main window does not freeze the others.

### 2.2 Splitting `NovaplotApp`

`NovaplotApp` keeps the shared part and gets `windows: Vec<WindowState>` (index 0 = main) plus
`win: usize`, the window whose pass is running. Per-window fields move into `WindowState`
(new file `app/window_state.rs`), reached through `self.w()` / `self.w_mut()`, so most code
changes from `self.canvas` to `self.w_mut().canvas` mechanically.

| Shared (`NovaplotApp`) | Per window (`WindowState`) |
|---|---|
| `session` (project, undo, active doc, selection, row selection, prefs, fit workbench) | `id: egui::ViewportId`, `kind` (Main, Canvas(folder), Document(DocId), Presentation(DocId)) |
| `autosave`, `recover`, `recent`, `last_file`, `doc_ids`, `confirm` | `dock` (main only), `current_folder`, `all_data`, `canvas: CanvasState` |
| `notices` (one list), jobs, `mcp`, `ai_reg`, `pending_shots` | `views`, `grids` (zoom and scroll of each document *in this window*) |
| `applied_prefs`, `dark`, `help`, `start`, `launch_window` | panels shown, `inspector`, `popup`, `palette`, `panel_search`, `panel_item*`, `panel_focus`, `renaming`, `dependents` |
| dialogs (`formula`, `fit`, `export`, …, `op_pane`) with a `host: usize` | `toast`, `doc_rect`, `sel_stats`, `row_sync`, `graph_tabs`, `presentation`, `was_focused`, `title` |

- **Frame:** `frame(ui)` keeps the shared part (prefs, MCP, jobs), runs the main window's pass
  and then, for each other window, `ctx.show_viewport_immediate(w.id, builder, |ui, _| {
  self.win = i; self.window_pass(ui) })`. `window_pass` is today's body from
  `presentation_keys` to `frame_rest`, using `self.w()`.
- **Actions:** `Action` stays as it is; `frame_rest` runs inside the window's pass, so
  `self.win` names the window an action came from. Commands that open things (dialogs, new
  documents' frames, "Go to workbook") act in that window. `Action::Run(Cmd)` from MCP uses the
  focused window.
- **Availability:** `availability::Front` is built per window; a new need `N_CANVAS` (the
  window shows a canvas) for frame commands. MCP's `list_commands` reports availability for the
  focused window. `runs_on_shortcut` is unchanged (scopes come from that window's front).
- **Focus:** each pass reads `i.viewport().focused`; the window that reports `true` becomes
  `focused` (macOS: eframe works around winit #4371 itself). Getting the focus activates its front
  document (`session.activate_graph` / book), then `GuiServer::focused`.
- **Closing:** a secondary window with `close_requested()` is removed from `windows` at the end of
  the pass; the root's close request keeps today's save confirmation and then ends the process.
- **Undo:** unchanged. Undo steps store the selection; restoring it activates the graph, and
  windows that show the graph draw it.
- **Same document twice:** state keyed by document (`views`, `grids`, scene cache) is per window,
  so zoom and scroll differ; the model state (selection, cursors in `Session`) is shared.

### 2.3 Tear-out and dock back

During a title-bar drag, egui keeps receiving pointer positions outside the window on macOS and
Windows (implicit capture) and on X11 (grab); on release outside `ctx.screen_rect()` the canvas
emits `Action::TearOut(doc, screen_pos)`, which adds a Document window at that outer position
(`ViewportBuilder::with_position`) and marks the frame as shown elsewhere (window state only, the
`Frame` in the project is untouched, so the layout is not changed and nothing is undone). Dock
back removes the window. Wayland reports no global positions: there the drag out is replaced by
the command, and the new window is placed by the compositor. Dragging a frame *into* another
window (scenario 2) is a drop on another viewport: the drag source records the document; the
window under the pointer on release (from `RawInput::viewports` outer rects) takes the drop.

### 2.4 Test kit

`testkit::frame` runs `ctx.run_ui` without an immediate viewport renderer, so egui would embed
child viewports as `egui::Window`s, which is not what users see. Instead tests drive windows
directly: `frame_in(app, win, input)` sets `RawInput::viewport_id` to that window's id and runs
`window_pass` for it; `open_window(app, kind)`, `focus(app, win)`; the gestures (`click_at`,
`pointer_drag`, `keys`, …) get `_in` variants. Tests in `app/tests/multi_window.rs`,
`tear_out.rs`, `present_window.rs`. The screenshot runner gets `NOVAPLOT_WINDOW=<n>` to capture
one window (`ViewportCommand::Screenshot` sent with `send_viewport_cmd_to`).

### 2.5 MCP

- `list_windows`: id, kind, folder or document, focused, outer rect, full screen.
- `window` tool (`mcp/tools/windows.rs`): actions `open` (canvas of a folder, a document,
  presentation of a graph), `close`, `focus`, `move` (rect), `dock_back`.
- Optional `window` argument on `screenshot` and on tools that depend on the shown folder;
  default the focused window. `get_overview` lists windows.
- One endpoint per process stays (one project per process), so bridges need no change.

### 2.6 Platforms

- **macOS:** no native menu bar, so `` ⌘` `` (next window) and `⌘M` are commands of our own
  (the system provides them only through an NSMenu Window menu). Full screen is per window (own
  Space), used by the presentation window. `open -n` stays for other projects. Dock icon menu
  and window tabbing (`NSWindow` tabs) are out of scope.
- **Windows:** per-monitor DPI v2 through winit; `Ctrl+F6`/`Ctrl+Shift+F6` cycle windows;
  each window has its own taskbar entry (Windows default).
- **Linux:** X11 works like Windows. Wayland: no window positions (remembering restores sizes
  only, tear-out by command), and full screen goes to the compositor's choice of output.

### 2.7 Performance limits

- Every repaint runs all windows' passes. A pass over a canvas with frames is dominated by the
  frames' contents: graph textures (cheap), worksheet grids (rows virtualised), notes. Budget:
  four windows each showing a canvas with 10 frames stay under 16 ms per frame on the
  reference Mac; MW-8 measures it with a test in the style of `raster_time`.
- Hover in one window repaints all; egui only repaints on input, so an idle pointer costs nothing.
- Memory: one raster per graph and window; a full-screen 4K presentation raster is ~33 MB.
  No limit on the number of windows; a warning toast above eight.

## 3. Options

### (a) Several equal main windows

Every window is a full main window (explorer, inspector, canvas, tool tabs), like browser or
VS Code windows; any of them can be closed. **Cost:** L at once: the whole state split plus every
panel, dialog host and the layout memory per window; "which window is main" disappears, so
closing the project needs its own command. **Risk:** clutter (four inspectors showing the same
selection), panel memory collisions everywhere at once, no light "just this graph" window.

### (b) One main window plus light windows (canvas, document, presentation)

As described in §1–2. **Cost:** M (state split, MW-1) + M (secondary windows, MW-2) + S each for
tear-out, presentation, memory, MCP. **Risk:** moderate: the state split touches many files
mechanically; immediate-viewport cost grows with windows (measured, with deferred as fallback for
presentation). It grows into (a) by letting canvas windows show explorer and inspector (MW-7).
A **split view inside the main window** (two `Tab::Workspace(folder)` dock tabs side by side)
covers scenario 5 on one screen for S and can come any time after MW-1.

### (c) Several processes, kept in sync

Extend today's Open in new window to the same project, synchronised through the MCP bridge or
file watching. **Cost:** looks small, is not: two undo histories, two selections, write
conflicts on save and autosave, every edit serialised twice. **Risk:** high, data loss on save.
Kept only for *another* project.

## 4. Recommendation

**Option (b)**, with immediate viewports on the existing glow backend, one selection, one undo
history and one main window that owns the project. It covers all six scenarios, keeps every
existing test meaningful (the main window is today's window), and its first package (MW-1) is
a behaviour-free refactor that also fixes the Id collisions any second viewport would hit.

### Follow-up packages (for ROADMAP.md)

| ID | Package | Size |
|---|---|---|
| MW-1 | **Window state split** (design `docs/design/multi-window.md`): `WindowState` in `app/window_state.rs` with the per-window fields of §2.2, `NovaplotApp::windows` and `win`, accessors `w()`/`w_mut()`; Ids of panels, graph scene cache and grid state salted with the window id; dialogs get `host`; no visible change, all existing tests pass unchanged | M |
| MW-2 | **Canvas and document windows**: `app/viewports.rs` shows secondary windows with `show_viewport_immediate`; kinds Canvas(folder) and Document(doc); menu bar per window, compact toolbar, toast and status line per window; focus tracking activates the window's front document; `Front` per window and need `N_CANVAS` (`availability.rs`); new `Menu::Window` with New window, Move to new window, Close window, Next window, Minimize, list of windows, frame arrangement moved there (`commands.rs`, `icons.rs`, `tests/data/commands.txt`); testkit `frame_in`, `open_window`, `_in` gestures; `NOVAPLOT_WINDOW` for screenshots; tests `app/tests/multi_window.rs` | M |
| MW-3 | **Tear out and dock back**: drag a frame's title bar out of the window opens it as a document window at the pointer; frame placeholder "Shown in window N"; Dock back; drag a frame from one canvas window onto another (move, `⌥`/`Alt` reference); Wayland fallback by command (`app/canvas.rs`, `app/viewports.rs`); tests `app/tests/tear_out.rs` | S |
| MW-4 | **Presentation in its own window**: View › Present in new window (full screen, presentation keys when focused, Esc closes); the main window stays editable; position remembered for the projector (`app/presentation.rs`); tests `app/tests/present_window.rs` | S |
| MW-5 | **Windows remembered per project**: `WindowLayout::projects` (project path → list of window kind, folder or document id, rect, full screen; bounded to the last 20 projects) in `novaplot-session/src/prefs.rs` with test of unknown-key round trip; restore on open with the off-screen fallback; Reset layout closes and forgets them (`app/windows.rs`) | S |
| MW-6 | **MCP for windows**: `list_windows`, `window` tool (open, close, focus, move, dock_back), `window` argument on `screenshot` and on tools that use the shown folder, windows in `get_overview` (`mcp/tools/windows.rs`, `mcp/schema.rs`, `app/mcp_host.rs`); tests `mcp/tests/windows.rs` | S |
| MW-7 | **Panels in canvas windows**: explorer and inspector toggles per canvas window (their widths per window), the main inspector follows the focused window; split view in the main window (two workspace tabs, `Tab::Workspace` with a folder) | S |
| MW-8 | **Measure and limit**: frame-time test with four windows (§2.7); if over budget, presentation windows as deferred viewports drawing a shared `Arc` of the built scene; warning above eight windows | S |

Order: MW-1, then MW-2; then MW-3, MW-4, MW-5 and MW-6 in parallel (different files; MW-5 and
MW-6 only need MW-2's `WindowState::kind`); MW-7 and MW-8 last. Each package adds its
CHANGELOG line and regenerates HELP. MW-1 unblocks everything; MW-2 is the first a user sees.

## 5. Open questions for the user

1. **Closing the main window while others are open.** Default proposed: it closes the project
   with all its windows (after the save question). Alternative: another window becomes the main
   window and the project stays open until the last window closes.
2. **The word "window".** Frames on the canvas are called windows in the menus today ("Close
   window" `⌘W`, "Cascade windows"). Default proposed: native windows are *windows* (Window menu,
   `⌘⇧W` closes one), canvas items are *frames* in labels ("Close frame" keeps `⌘W`, "Cascade
   frames"). These commands are available in the Window menu.
3. **Explorer and inspector in second windows.** Default proposed: off in canvas windows, with
   a toggle each (MW-7); one inspector in the main window that follows the focused window.
4. **Where windows are remembered.** Default proposed: per machine in the preferences, keyed by
   project file (monitors differ between machines), not in the project file.
5. **The same graph in two windows at once** (presented on the projector and edited in the main
   window). Default proposed: allowed; zoom and scroll per window, selection and data cursors
   shared.

## 6. Decisions (user, 2026-11-22)

All proposed defaults of §5 are accepted:
1. Closing the main window closes the project with all its windows (after the save question).
2. Native windows are *windows* (Window menu, `⌘⇧W` closes one); canvas items are *frames* in
   all labels ("Close frame" keeps `⌘W`, "Cascade frames"); command ids stay.
3. Explorer and inspector are off in canvas windows, with a toggle each (MW-7); one inspector in
   the main window follows the focused window.
4. Window layouts are remembered per machine in the preferences, keyed by project file.
5. The same graph may be open in two windows; zoom and scroll per window, selection and data
   cursors shared.
