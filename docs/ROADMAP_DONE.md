# Novaplot — Roadmap: done

Completed packages moved out of [ROADMAP.md](ROADMAP.md) on 2026-12-04 so the roadmap lists only open work.
Rows keep their original wording; the section they came from is given as a heading.


## A1. See the result while you choose (fit and analysis)

| ID | Package / step | … |
|---|---|---|
| QOL-01 — done | **Fit workbench** in the style of MATLAB's Curve Fitter: a docked tab instead of a floating window. Left: data (X, Y, weights of any plot or sheet) and model (library search, user function, polynomial degree). Centre: data with the fitted curve and a residuals panel below, optional confidence band. Right: parameters ± errors and goodness of fit (R², adjusted R², reduced χ², RMSE, AIC). **Auto fit** refits on every change; a Stop button for slow fits. | The fit window covers the graph it fits, shows no residuals or goodness of fit before the report sheet exists, and needs a Fit click after every change. | FIT-08, FIT-11 | M |
| QOL-02 — done | **Table of fits** at the bottom of the workbench: every model tried on the dataset as a row (function, parameters, R², χ², AIC, BIC), sortable, duplicate a row to vary it, tick rows to overlay them, one click to keep the winner as curve and report. | Comparing two models means fitting twice and reading two report sheets side by side. | FIT-09 | S |
| QOL-03 — done | **Fit by hand on the graph**: drag the preview curve or its handles (peak centre, height, width; decay start and plateau) to set start values; sliders next to each parameter; drag two markers for the X range; click or box-select points to exclude them (shown hollow, undoable). | Start values are typed into number fields; the X range shows 0.00 to 0.00 until filled; points are excluded by masking cells in the worksheet. | FIT-11, INT-05 | M |
| QOL-04 — done | **Suggest a model**: when the dialog opens, rank the library functions by a quick fit of the data and preselect the best; show the three best as chips. | The dialog always opens on Gauss, also for an oscillation or a decay. | UX-10 (part) | S |
| QOL-05 — done | **Fit results where they are needed**: Copy parameters (table with ± errors and units, as text, TSV and LaTeX), Add result box to graph (equation and parameters as a live text), Fit all plots of the layer with the same model (summary table), Refit with other settings from the curve's context menu. | The results live only in the report sheet; a second curve needs the whole dialog again. | REP-01, FIT-14 (part) | S |
| QOL-06a…i — done | **Live preview in every analysis dialog** (smooth, differentiate, integrate, normalize, baseline, find peaks, filter, FFT, interpolate): a small plot of input and result inside the dialog, updated as options change, with the key numbers (peak count, area, cut-off). The preview mechanism is the dialog host of F-8; the package is porting each dialog to it, one dialog per agent. | The dialogs are forms; the result is only visible after Run, then Undo, change, Run again. | INT-06 (part) | 9 × S |
| QOL-07 — done | **Analyse from the graph**: right-click a curve → Fit, Smooth, Differentiate, Integrate, Baseline, Find peaks, FFT, Statistics. The dialog takes the curve's columns and the visible X range (or the cursor A–B range) and draws the result into the same graph. Inputs from a curve are part of the host (F-8); the package is the menu entries and drawing the result into the graph. | Analysis dialogs start from a worksheet column picked in a drop-down; from a graph the user has to find the column first. | INT-03, INT-06 | S |
| QOL-08 → F-4, F-8 — done (rest: QOL-08a) | **Change parameters / repeat**: every analysis result (column, sheet, curve, report) remembers its operation and options. Context menu: Change parameters… (reopens the dialog, replaces the result), Repeat on… (other columns, sheets or all plots). Dialogs open with the options last used. Done in the main session as F-4 and F-8; delegated rest: QOL-08a, porting the operation families (8 × S). | A changed window size or threshold means undo and redo by hand; the same analysis on ten columns is ten dialogs. | PRJ-04 (part), AUT-05 (part) | M |

## A2. From file to figure in one step

| ID | Package / step | … |
|---|---|---|
| QOL-10 — done | **Import that ends in a graph**: a "Plot after import" choice (none, line, scatter, as last time); dropping a file onto a graph adds its curves there; several files at once into one workbook (one sheet per file) or one sheet (one column block per file) with the file name as legend text. Dropping onto a graph is done (QOL-52). | Import always ends in a worksheet; plotting is a second trip through Plot setup. Multi-file import is open. | IO-07 | M |
| QOL-11 — done | **Remembered import settings**: options per file extension and per folder kept across sessions; named import filters; "Import like last time" on drop without a dialog. | Options are remembered for the session only. | IO-08 | S |
| QOL-14 — done | **Plot setup opens ready**: the columns selected in the sheet (or all Y columns by their designation) are already in the plot list, so the type previews show the user's data at once; the types are grouped (basic, statistical, 2D/contour, 3D, specialty) with a search field and the recently used first. | The dialog opens with an empty plot list and 44 equally weighted thumbnails. | PLT-01…03 | S |
| QOL-15 — done | **Start screen**: recent projects with thumbnails, New from template, Import data, the example datasets and the analysis guide. | The app starts in a demo project. | UX-11 | S |

## A3. Figures that look right without hand work

| ID | Package / step | … |
|---|---|---|
| QOL-20 — done | **Graph styles** (style as data: F-11): Save as my default (new graphs use it), named styles, journal presets (width, fonts, line widths for single and double column), Apply style to all graphs of the project, Scale all fonts / all line widths of a graph in one step. | Every new graph starts from the built-in look and is restyled part by part. | PLT-05, PLT-06, PRJ-06 | M |
| QOL-22 — done | **Labelled, complete toolbar**: optional text under the icons, the plot-type switch as a drop-down so it is not cut off in narrower windows, and the main actions that have no button yet (Import, Export, Fit). | Icons carry no text; the plot-type row runs out of the window at 1400 px. | UX-07 | S |
| QOL-25 — done | **Smart labels**: axis titles filled from Long Name and Units of the plotted columns and kept in sync until edited by hand; legend texts likewise; unit conversion on the axis (ms ↔ s, mV ↔ V) without a formula column. | Titles are typed by hand after changing columns; units are plain text. | DAT-04, GFX-05 | S |

## A4. A worksheet you can read and trust

| ID | Package / step | … |
|---|---|---|
| QOL-30 — done | **Number display per column** (model: F-10): decimals, significant digits, scientific or engineering notation, thousands separator; the full value in the status bar. Default about 6 significant digits. | Every number shows up to 10 significant digits (19.64804894), which hides the structure of the data. | DAT-05 | S |
| QOL-31 — done | **Sort and filter where users look for them** (filter in the model: F-10): Sort and Filter in the Worksheet menu and palette, filter buttons in the column headers (ranges, text matches, top n), a visible "filtered" state, plots follow the filter. | Sort is only in the header context menu; there is no row filter in the GUI. | DAT-09 | M |
| QOL-34 — done | **Linked selection** (row selection in the session: F-1): selecting rows highlights their points in every graph and the other way round; box-select points on a graph → mask, unmask, copy rows, new sheet from selection. | Masking outliers means finding their rows by value. | INT-04, INT-05 | M |

## A5. Feedback and finding things

| ID | Package / step | … |
|---|---|---|
| QOL-40 — done (F-6) | **Errors you cannot miss**: problems appear as a notice at the place of the action (in the dialog, or a toast over the document) with what to do next; the status bar keeps the last message; a failed command never closes its dialog. | Errors are one orange line in the status bar, e.g. "needs 2 samples, got 3" after the dialog has gone. | UX-05 | S |
| QOL-42 — done | **Hover read-out**: resting on a data point shows plot, row, X and Y without switching to the data reader; double-click the read-out jumps to the row in the worksheet. | Values need the data reader tool. | INT-08 | S |
| QOL-44 — done | **Results panel**: the report of the last analysis docked beside the graph (collapsible tables, copy as table, significant digits as in QOL-30) instead of a sheet to switch to. | Results are report sheets in the workbook; reading them means leaving the graph. | REP-01 | S |

## A6. Interactions users expect

| ID | Package / step | … |
|---|---|---|
| QOL-50 — done | Clicks **+ graph** or New graph with nothing selected | An empty graph with one layer, ready to receive columns by drag and drop, paste or Add plot | Plot setup opens; there is no way to get an empty graph |
| QOL-51 — done | Pastes a table from Excel while no worksheet has the focus (project panel, graph, empty project) | A new workbook with the data; on a graph: the curves are added to it | Nothing; paste only works inside a worksheet |
| QOL-52 — done | Drops a data file onto a graph | The file is imported and plotted into that layer | Every drop opens the import dialog and ends in a worksheet, wherever it lands |
| QOL-53 — done | Double-clicks the empty space of the project panel or the tab bar | A new workbook | Nothing |
| QOL-54 — done | Double-clicks a title, axis title or text | Types into the text where it stands (caret in place, Enter or click outside to finish) | A popup opens with a text field; the text on the page is not edited in place |
| QOL-55 — done | Presses `Ctrl/⌘+C` with a graph in front | The figure is on the clipboard as a picture; with a text, annotation or plot selected, that object (and `Ctrl/⌘+V` pastes it, also into another graph) | Nothing on the graph; copy and paste of plots only work in the project panel (same as QOL-24) |
| QOL-56 — done | Presses the arrow keys with a text, legend, annotation or layer selected | It moves by a small step, Shift a large one | Arrows only move the cursors of the cursor tool |
| QOL-57 — done | Shift- or Ctrl/⌘-clicks several curves, texts or axes, or drags a box around them | All are selected; a change in the inspector, Delete, copy format and moving apply to all | One selection at a time; the same change is repeated per curve. Clicks and inspector: F-1; the package is the box and moving all |
| QOL-58 — done | Scrolls with two fingers on a trackpad over the graph | The view scrolls; zooming the data needs a deliberate gesture | Every scroll over a layer changes the axis ranges, so a figure is rescaled by accident. Make wheel zoom of data need a modifier or the zoom tool, or offer the choice in the preferences |
| QOL-59 — done | Pans the page with middle-drag or Space+drag | The view moves | Only right-drag pans, which collides with the context menu and is awkward on a trackpad |
| QOL-60 — done | Double-clicks the empty part of the plot area | Zoom resets to the full data (as in MATLAB, matplotlib, Plotly) | The layer's format popup opens; reset is `Ctrl/⌘+R` only |
| QOL-61 — done | Drags an axis, or clicks the first or last tick label | Dragging along the axis pans only that axis, dragging its end stretches it; clicking an end label lets you type the new limit there | Wheel over an axis zooms it; limits are typed in the inspector or popup |
| QOL-62 — done | Clicks an entry in the legend | Double-click renames the curve in place; a click on its sample hides or shows the curve | Legend entries can only be dragged to reorder |
| QOL-63 — done | Drags a plain box in the plot area | A choice in the toolbar which of pan, zoom box and select is the plain drag, remembered; the tool stays after use | Plain drag always pans; the zoom box needs the zoom tool |
| QOL-64 — done | Right-clicks a document tab | Close, Close others, Rename, Duplicate, Export, Split right/down; `Ctrl/⌘+W` closes the tab, `Ctrl+Tab` goes to the next, double-click renames, middle-click closes | Tabs have a close button and a tooltip only |
| QOL-65 — done | Drags the small square at the corner of the selection, or presses `Ctrl/⌘+D` | The value or series is continued down or right (1, 2, 3 …; dates; a constant) | No fill handle and no fill down; series come from the column menu |
| QOL-66 — done | Types `=A*2` into a cell or into the first cell of an empty column | The column gets that formula | The text is rejected as not a number; formulas are set in the F(x)= row or the formula dialog |
| QOL-67 — done | Double-clicks the border between two column headers | The column takes the width of its content | Widths are dragged by hand |
| QOL-68 — done | Selects columns and presses the plot-type buttons in the toolbar | A graph of those columns in that type | The buttons change the type of a selected plot only and are greyed out in a worksheet |
| QOL-69 — done | Presses `Shift+Space` / `Ctrl+Space`, `Ctrl/⌘++` / `Ctrl/⌘+−` | Select row / column, insert / delete rows or columns | Only through header clicks and context menus |
| QOL-71 — done | Presses Enter in a dialog | The main button (Fit, Run, Plot, Export, Import) | Only the formula dialog reacts to Enter |
| QOL-72 — done | Presses Esc in a dialog | It closes | Works in the smooth, math, statistics, signal, import and export dialogs; not in the fit, plot setup, peaks, reshape and gridding dialogs |
| QOL-73 — done | Tabs through a dialog | Focus starts in the first field, Tab order follows the layout, the main button is marked | Not set up consistently |
| QOL-74 — done | Moves or resizes a dialog or a panel, closes the program, comes back | Window size, panel widths, dialog positions and the open tabs are as they were left | Not kept between sessions (after F-2) |
| QOL-75 — done | Undoes while typing in a text field | The typing is undone, not the last change to the project | To be checked field by field; the project undo takes `Ctrl/⌘+Z` |
| QOL-76 — done | Presses the mouse on a cell and drags across others | The range is selected, as in every spreadsheet | Cells react to clicks only; a range needs Shift+click. Dragging is reserved for the border of a selection (move cells) |
| QOL-77 — done | Right-clicks a column header → Hide; drags over hidden columns to show them | Columns can be hidden without deleting them | No hidden columns (model: F-10) |
| QOL-78 — done | Presses `Ctrl/⌘` + wheel or `Ctrl/⌘++` in a worksheet | The sheet text gets larger or smaller | Zoom commands act on graph pages only |
| QOL-79 — done | Chooses File → Open and picks a CSV or Excel file | The file is imported | Open offers `.novaplot` projects only; data files need File → Import (dropping them works) |
| QOL-82 — done | Drags an edge of the selected layer, or an edge of the page | The layer changes width or height only; the page gets a new size | Layers resize at the four corners only; the page size is typed in the inspector |
| QOL-83 — done | Drags a corner of a selected text, or its rotation handle | Font size follows; the text rotates (Shift: 15° steps) | Texts can only be moved; size and angle are set in the inspector |
| QOL-84 — done | Presses `Ctrl/⌘+B`, `Ctrl/⌘+I`, `Ctrl/⌘+=` (subscript), `Ctrl/⌘+Shift+=` (superscript) while editing a text, or looks for Greek letters | The marked part is formatted; a small symbol picker (α β µ Ω ° ± ×) inserts characters | Formatting is typed as markup; there is no symbol picker |
| QOL-85 — done | Right-clicks an annotation → Bring to front / Send to back; selects several → Group, Align | The drawing order changes; the group moves as one | No order or group commands |
| QOL-86 — done | Clicks an eye icon next to a plot, layer or text in the object tree or project panel | The part is hidden or shown without selecting it first | Visibility is a property in the inspector |
| QOL-87 — done | Moves the pointer over the plot area | X and Y under the pointer in the status bar, in axis units | No coordinate read-out outside the data reader (none found in the code) |
| QOL-89 — done | Types `8 cm`, `3.5in` or `12 mm` into a length field | The value is converted to points; the field shows the unit chosen in the preferences | Length fields take numbers in points only |
| QOL-90 — done | Opens a colour field | Hex field to type or paste `#1f77b4`, the colours already used in the graph, recently used colours, the palette of the current style, a pipette | The plain picker with sliders |
| QOL-91 — done | Looks at the export dialog | A preview of the result at the chosen size, with the file size for PNG | Options only; the result is seen after opening the file |
| QOL-92 — done | Presses F2 on a project panel entry, types in a search field above the lists | Rename in place; the lists narrow to matching workbooks, sheets, columns and graphs | Rename by double-click or menu; no search in the panel (see QOL-43) |
| QOL-93 — done | Clicks a pinned data-reader point or a peak marker | The worksheet opens at that row | The read-out shows the row number; there is no jump |
| QOL-94 — done (F-6) | Selects text in the Messages panel, or right-clicks a message | Copy; a message about an object selects it when clicked | Messages are labels (no copy found in the code) |

## A7. Layout, icons and design style

| ID | Package / step | … |
|---|---|---|
| Inspector — done | The name of the selection appears four times (breadcrumb, tree, heading, status bar). The object tree gets about six rows; "Show all" is tiny; Copy/Paste format sit above the properties; the "Parts" buttons repeat the tree | Breadcrumb + properties only; the tree becomes its own collapsible, resizable section (QOL-45); Copy/Paste format move to the context menu and the Edit menu; drop the Parts buttons |
| Project panel — done | Plots are listed under each graph in small, cut-off text ("Model · Book1!B (Y1) vs Book1!A (…"); "+ workbook / + graph" sit below the lists | Plots collapsed by default with name only (data in the tooltip); a "+" at each heading; search field on top (QOL-92) |
| Status bar — done | Starts with the AI checkbox; the welcome text stays until the next message; no coordinates, no selection statistics visible on a graph | Left: last message with level icon. Middle: pointer X/Y or selection statistics. Right: zoom, Present, AI indicator |
| Canvas — done (QOL-104) | White page on an almost black surround: the strongest contrast of the window is around the figure, not in it | Neutral mid-grey surround in both themes with a soft page shadow; choice in the preferences |
| Dialogs — done (QOL-104; docking: QOL-06) | All buttons look alike; the main action is not marked; some dialogs are floating windows over the data they act on | Filled accent button for the main action at the bottom right, Cancel to its left; analysis dialogs dock at the side (QOL-01, QOL-06) |
| QOL-100 — done (main session, ARCHITECTURE.md §5.6) | Icon set: bundle one set, replace all glyph icons, table icon for workbooks, icons for the commands that have none but are in the context toolbar | M |
| QOL-101 — done | Toolbar: fixed part + context part as described; Draw drop-down; plot-type drop-down; search field in the menu bar | M |
| QOL-102 — done (F-5) | Menus: nine menus, File → New submenu, commands moved to where they belong, grouped Statistics menu (the command registry gets a submenu field; shortcuts and ids stay) | S |
| QOL-103 — done | Inspector, project panel and status bar clean-up as in the table | M |
| QOL-104 — done | Theme "Lab" (token names in the main session, see foundations): tokens (surfaces, accent, area colours, states, radius, spacing) in `theme.rs` for light and dark, canvas surround, main button style, tab stripes; contrast tests | M |
| QOL-105 — done | Preferences → Appearance (first page of QOL-23): theme (system, light, dark), accent preset, coloured or monochrome icons, density (comfortable, compact), interface scale, labels under toolbar icons, canvas surround; saved across sessions, live preview | S |

## A8. Workspace: documents on a free canvas (requested 2026-11-20)

| ID | Package / step | … |
|---|---|---|
| WS-1 — done | **Canvas workspace**: frames on a pan/zoom canvas per folder replace the document tabs; frame model in `novaplot-core` (`DocInfo::frame`), session operations (move, resize, raise, set state, as undo steps that do not mark data changed), format 4 with migration and fixture, window commands in `commands.rs` (close/next window, cascade, tile, zoom to fit), MCP `move_frame` / layout in `get_overview`, test kit gestures (`click_frame`, drag title bar), existing tab tests ported | L |
| WS-2 — done | **Project explorer**: folder tree on top, list of the open folder's documents below (workbooks, graphs, notes alike) with columns name, type, size, modified, comment; sort by any column, filter by type, search; double-click opens or raises the frame, drag to another folder moves it; context menu from `commands.rs`. Replaces today's sections Workbooks / Graphs | M |
| WS-3 — done | **Notes**: a third document kind (text with simple Markdown: headings, lists, bold, links to documents), a frame like the others, in the project file, the explorer and MCP (`create_note`, `set_note_text`); quick note from the canvas context menu | M |
| WS-4 — done | **Window states and arrangement**: minimised row, maximise/restore, hide/show, Window menu (cascade, tile horizontal/vertical, arrange by type, list of windows), "Show all in folder"; preferences: new documents open maximised or as frame, default frame size | S |
| WS-5 — done | **Canvas overview**: minimap in a corner, zoom to selection, frame thumbnails when zoomed out (raster cache of graphs below 50 %; workbook name and rows × columns / note name when text would be below 7 px) | S |
| WS-6 — done | **Several frames selected**: rubber band on empty canvas, move/align/distribute frames together, one undo step | S |
| WS-1b — done | **Panning that does not stop at frames** (feedback 2026-11-21): a two-finger scroll that started on the empty canvas keeps panning while the pointer crosses frames (gesture latched until ~250 ms without scroll); over a frame that is not the active one, scrolling pans; over the active frame its contents scroll; middle-drag and Space+drag pan everywhere, also over frames | S |
| WS-2b — done | **Explorer columns optional**: by default only the name; right-click the list header (or a ⋯ button) to show Type, Size, Comment, Order; the choice is a preference | S |
| WS-8 (design) — done (docs/design/data-flow.md, option b recommended) | **Data flow across folders** (feedback 2026-11-21): data can be used from anywhere; folders mainly sort graphs. Design note only: how the explorer and canvas show data that lives in another folder (references/aliases, a project-wide data shelf, a "used by" view), what a folder means for workbooks, how this meets WS-7 | M |
| WS-10 — done | **Clearer project explorer** (docs/design/explorer.md): one tree of project, folders, documents and their parts; canvas line and canvas-folder marker; fixed vocabulary with an icon per kind; header with New ▾ and ⋯ (types, details, sort, All workbooks); search keeps the folders; keyboard navigation; `Cmd::NewFolder`; provenance badge (`app/explorer/`, tests `app/tests/explorer_*.rs`) | L |
| WS-9 — done | **Presentation order** of the graphs in a folder: property `Presentation order` on a graph (inspector, MCP); unset graphs follow the reading order of their frames (top to bottom, then left to right); presentation view and Export all use it | S |
| WS-8a — done (plus `unlink`, `delete_everywhere`, `delete_unlinking_others`, `placements_of` for WS-8b; MCP `unlink`, `delete` with `unlink_others`) | **References: model and session** (design `docs/design/data-flow.md`): `DocInfo::also: Vec<Placement { folder, frame }>` in `novaplot-core/src/doc.rs`; `frame_docs`/`frames_in`/`place_frames` include references, `frame_in(id, folder)`, `move_frame`/`raise_frame`/`set_frame_state` per folder (`novaplot-session/src/frames.rs`); `show_in_folder`, `remove_from_folder` (one undo step each), and `set_folder`, `rename_folder`, `delete_folder`, `assign_ids`, `keep_frames_from` aware of placements (`identity.rs`); format 6 (5 is taken by notes) with identity migration and fixture (`file.rs`); MCP `show_in_folder` / `remove_from_folder`, `folder` on `move_frame`, references in `get_overview` (`mcp/tools/project.rs`, `mcp/schema.rs`) | M |
| WS-8b — done (open: "Home" column (with WS-2b) and drag onto the canvas of another folder) | **References in the window** (decisions: data-flow.md §5): link badge on graphs that use data from another folder with menu Place linked copy here / Go to workbook; Unlink command (reference → independent copy); delete dialog Unlink the others / Delete everywhere; canvas draws reference frames with link badge and home path (`app/canvas.rs`); explorer rows with badge and "Home" column, `⌥`/`Alt`-drag and drag onto the canvas place a reference (`app/explorer.rs`); commands "Show in folder…", "Remove from this folder", "Go to home folder" in `commands.rs`; deleting a document names the folders it is shown in; tests `app/tests/references.rs`, `app/tests/explorer_width.rs` | M |
| WS-8c — done (plus `Session::show_sources_in(graph, folder)`; commands in View › Data flow) | **All data and dependents** (no "Used here" group: the WS-8b badge replaces it, data-flow.md §5): virtual "All data" entry in the folder tree, commands "Show dependents" (sheet, across folders) and "Show sources here" (graph); session queries `sources_of_graph(id)`, `dependents_of(id)` in `novaplot-session` for the badge, GUI and MCP (`get_properties` returns them); tests `app/tests/dependents.rs` | M |
| WS-4b — done | **Removing a document from the canvas is undoable** (user report): closing a frame (close button, `Ctrl/⌘+W`, "Close other windows"), closing several selected frames and "Show all in folder" are one undo step each ("Close window", "Close N windows", "Show closed windows"), as "Remove from this folder" already was; Undo brings a closed frame back with its rect and state (`frames.rs` `close_frames`, `keep_frames_from`); moves, resizes and raising stay outside the history | S |
| WS-4c — done | **Maximised split view**: several maximised frames of a folder share the view as tiles, side by side or stacked as the frames lie on the canvas (guillotine split, `app/canvas_tiles.rs`); double-click anywhere on a frame maximises it (several selected: all of them); Restore/Minimise on a tile re-tiles the others; Esc restores all; opening a document from the explorer replaces the focused tile, Ctrl/⌘ or "Open beside" adds one; a maximised workbook takes input at every canvas zoom | M |
| MW (design) — done (docs/design/multi-window.md, option b recommended; packages MW-1…MW-8 listed there, to be added here once the open questions are answered) | **Several windows on one project** (user, 2026-11-22: "a really important feature"): design note only: scenarios (second monitor, worksheet beside its graphs, presentation on the projector, two folders, tear out and dock back), egui immediate viewports on glow, split of `NovaplotApp` into shared and per-window state, focus and command routing, test kit, MCP, platforms, options and open questions | M |
| MW-0 — done | **Naming** (decision §6.2 of `docs/design/multi-window.md`): canvas items are *frames* in every user-visible label, tooltip, message, undo label, preference, MCP description and the guide ("Close frame", "Cascade frames", "Next frame", View › Frames); native windows keep the word *window*; command ids and shortcuts stay | S |
| MW-1 — done (salting applies to every viewport but the root, so the main window keeps today's Ids; `Deref` from `NovaplotApp` to the running window's state keeps field access unchanged) | **Window state split** (design `docs/design/multi-window.md`): `WindowState` in `app/window_state.rs` with the per-window fields of §2.2, `NovaplotApp::windows` and `win`, accessors `w()`/`w_mut()`; Ids of panels, graph scene cache and grid state salted with the window id; dialogs get `host`; no visible change, all existing tests pass unchanged | M |
| MW-2 — done (`NOVAPLOT_WINDOW=<n>` opens canvas windows up to window n, `NOVAPLOT_WINDOW=doc` shows the active graph in a document window; tests drive secondary windows with `frame_in`, the normal test frame does not embed them) | **Canvas and document windows**: `app/viewports.rs` shows secondary windows with `show_viewport_immediate`; kinds Canvas(folder) and Document(doc); menu bar per window, compact toolbar, toast and status line per window; focus tracking activates the window's front document; `Front` per window and need `N_CANVAS` (`availability.rs`); new `Menu::Window` with New window, Move to new window, Close window, Next window, Minimize, list of windows, frame arrangement moved there (`commands.rs`, `icons.rs`, `tests/data/commands.txt`); testkit `frame_in`, `open_window`, `_in` gestures; `NOVAPLOT_WINDOW` for screenshots; tests `app/tests/multi_window.rs` | M |
| MW-3 — done | **Tear out and dock back**: drag a frame's title bar out of the window opens it as a document window at the pointer; frame placeholder "Shown in window N"; Dock back; drag a frame from one canvas window onto another (move, `⌥`/`Alt` reference); Wayland fallback by command (`app/canvas.rs`, `app/viewports.rs`); tests `app/tests/tear_out.rs` | S |
| MW-4 — done | **Presentation in its own window**: View › Present in new window (full screen, presentation keys when focused, Esc closes); the main window stays editable; position remembered for the projector (`app/presentation.rs`); tests `app/tests/present_window.rs` | S |
| MW-5 — done | **Windows remembered per project**: `WindowLayout::projects` (project path → list of window kind, folder or document id, rect, full screen; bounded to the last 20 projects) in `novaplot-session/src/prefs.rs` with test of unknown-key round trip; restore on open with the off-screen fallback; Reset layout closes and forgets them (`app/windows.rs`) | S |
| MW-6 — done | **MCP for windows**: `list_windows`, `window` tool (open, close, focus, move, dock_back), `window` argument on `screenshot` and on tools that use the shown folder, windows in `get_overview` (`mcp/tools/windows.rs`, `mcp/schema.rs`, `app/mcp_host.rs`); tests `mcp/tests/windows.rs` | S |
| MW-7 — done | **Panels in canvas windows**: explorer and inspector toggles per canvas window (their widths per window), the main inspector follows the focused window; split view in the main window (two workspace tabs, `Tab::Workspace` with a folder) | S |
| MW-8 — done | **Measure and limit**: frame-time test with four windows (§2.7); if over budget, presentation windows as deferred viewports drawing a shared `Arc` of the built scene; warning above eight windows | S |

### Orchestrator (main session)

| ID | Package / step | … |
|---|---|---|
| O-1 (F-12) — done (2026-11-15, ARCHITECTURE.md §2.4.1) | **Inspector for worksheets and results**: `Inspect` for workbook, sheet and column metadata (long name, units, comment, role, with the column's display as a part); the window's inspector shows the selected sheet or column (today only MCP reaches `sheet_object`); a result made by an operation shows "Made by <operation>" with its options, mode (auto, manual, frozen), Change parameters… and Re-run. | New interface between session, core and inspector; found while preparing QOL-110. | QOL-110c, QOL-12, QOL-13 |

### Not yet planned (found 2026-11-15)

| ID | Package / step | … |
|---|---|---|
| N-4 — done | **Robust file reading**: fuzz the readers of `novaplot-io` and the project file loader (truncated, wrong encoding, huge headers); a damaged project opens what it can and says what was lost. | agentic |

## A6. Interactions users expect

| ID | Package / step | … |
|---|---|---|
| QOL-80 — done (0.0.5, issue #21: open-documents Apple Event) | Double-clicks a `.novaplot` file in Finder or Explorer, or uses Open with on a data file | Novaplot starts with that file | The macOS bundle declares `.novaplot` (owner) and the data types (Open with); but winit 0.30 does not hand the app the system's open-document event (`application:openURLs:`), so a file opened from Finder only starts Novaplot. Command line and drops work |

### Not yet planned (found 2026-11-15)

| ID | Package / step | … |
|---|---|---|
| N-8 — done (2026-12-04) | **Delegation infrastructure**: worktrees seed `target/` with a copy-on-write clone of the main build (cli-auslagerung v3.26 `worktree.sh`) and run without incremental caches: ~4.6 GB and ~33 s per worktree instead of ~12 GB and minutes. | orchestrator |


## Foundations done in the main session (not delegated)

These change interfaces that many later packages build on; an agent working on one package would
shape them for its own case. Each is done first, with a short design note in
`docs/ARCHITECTURE.md`, so the packages that depend on it can then be delegated against a fixed
interface. "Today" was checked against the code on 2026-11-12.

A foundation is finished when (1) its interface is used by at least one real consumer in the
same change (named under "Done when"), (2) the design note is in ARCHITECTURE.md, (3) the brief
for each package it unblocks fits in ten lines.

| ID | Foundation | Takes over | Unblocks | Size |
|---|---|---|---|---|
| F-0 — done | **A GUI crate that can be delegated**: `app.rs` and `mcp.rs` split, shared GUI test kit | — | every GUI package (parallel agents) | M |
| F-1 — done | **Selection model**: several objects with a primary one, and selected data rows | click part of QOL-57 | QOL-57 (box), QOL-34, QOL-03, QOL-85, QOL-86 | M |
| F-2 — done | **Preferences store** and the preferences page shell | page shell of QOL-23 | QOL-23 (shortcut editor), QOL-105, QOL-11, QOL-74, QOL-24, QOL-89 | M |
| F-3 | **Background jobs** with progress and cancel | QOL-41 | QOL-41a (cancel points), auto fit, live previews | M |
| F-4 | **Operations**: one interface for every analysis, stored with its result, re-runnable | QOL-08 (session part) | QOL-08a (port the families), QOL-12, QOL-13, QOL-44 | M + M |
| F-5 — done | **Command registry**: menu path, scope, toolbar slot, icon id | QOL-102 (done) | QOL-100, QOL-101, QOL-21, QOL-22 | M |
| F-6 — done | **Notices**: errors, warnings and results reported at the place of the action | QOL-40, QOL-94 (done) | hint rules, every dialog | S |
| F-7 | **Fit workbench skeleton**: fit state and fit without side effects in the session, the docked tab | core of QOL-01 | QOL-01 (panels), QOL-02…05 | M |
| F-8 | **Operation dialog host and tool panes**: one host for all analysis dialogs with preview, docked beside the document | mechanism of QOL-06, GUI part of QOL-08 | QOL-06a…i (port the dialogs), QOL-07, QOL-44, QOL-15 | M |
| F-9 | **Document identity and folders**: stable ids for workbooks, sheets and graphs; folder path per document | — | F-4 records, QOL-43, QOL-12, QOL-13, QOL-74 | M |
| F-10 — done | **Sheet display model**: number format, column width, hidden columns and row filter in the model and the project file | model part of QOL-30, QOL-31, QOL-77 | QOL-30, QOL-31, QOL-32, QOL-70, QOL-77 | M |
| F-11 — done | **Property defaults and styles**: default per property, "set by hand" flag, a style as data | — | QOL-20, QOL-25, QOL-88, QOL-21 | M |

Twelve packages of size M: about as much work as two of the delegated waves. Without them the
waves cannot be split by file and each agent invents its own version of the shared part.

#### F-0. A GUI crate that can be delegated — done (2026-11-12)

- **Before:** `app.rs` had 8206 lines (`run()` one 630-line match over `Cmd`, `apply()` 350
  lines, nine dialogs hosted in `frame_rest()`, and a 1900-line test module that owned the only
  gesture helpers); `mcp.rs` had 8207 lines with all tools in one 2000-line match. Every Wave Q0
  branch edited `app.rs`; that is why the waves could not run in parallel.
- **Now** (layout in ARCHITECTURE.md §5): `app/` with one file per concern, `mcp/` with one file
  per tool group (`mcp/tools/`), `graph_view/` split into canvas, raster cache and editing, the
  tests of all four in their own files by topic. The largest source file has 2396 lines
  (`workbook_view/mod.rs`). Moves only; the public API of the crate is unchanged.
- **Test kit** `app/testkit.rs`: the window on a project, frames with input, what is drawn, and
  gestures (click, right-click, drag, keys, typing, file drop). Used by all window tests and by
  two tests outside `app` (`smooth_dialog`, `context_menu`). The first of these found a bug the
  dialog tests could not see (Esc did not close a dialog whose first field is a drop-down; fixed).
- **Rule for packages from now on** (in CLAUDE.md): a package adds its code to the file of its
  concern or a new file, and its gesture test as `app/tests/<topic>.rs`.
- **Left open:** `run()` (still one match, now alone in `app/run.rs`) and the dialog hosting in
  `app/dialogs.rs` keep their shape until F-5 and F-8 replace them. `commands.rs` stays one
  table, so adding commands in two branches still conflicts there.

#### F-1. Selection model — done (2026-11-12)

- **Before:** one `ObjectPath` per graph; selected cells known only to the grid.
- **Now** (ARCHITECTURE.md §5.3): a primary selection plus `also_selected`, with `selected()`,
  `select_all`, `toggle_select`; code written for one selection keeps working on the primary
  object. Shift- and Ctrl/⌘-click on the canvas and in the inspector's object list. Inspector
  edits, Delete, Duplicate, Copy / Paste, Paste format and the arrow keys act on all selected
  parts, each as one undo step; undo restores the whole selection. `RowSelection` in the
  session, written by the worksheet and shown on graphs as ringed points. Rectangle queries
  for parts (`paths_in_rect`) and data points (`points_in_rect`). MCP: `select` takes `paths`,
  `get_overview` reports all selected parts and the selected rows.
- **Left open:** the object list of the inspector marks only the primary part; dragging with
  the mouse moves one part (moving all is QOL-57); there is no MCP tool yet to select rows
  (it comes with the first operation that takes them, QOL-34).
- **Then delegated:** QOL-57 (draw the box, select with `paths_in_rect`, move all), QOL-34
  (pick points with `points_in_rect` → `select_points`; mask, copy, new sheet), QOL-03
  (exclude picked points from a fit), QOL-85, QOL-86.

#### F-2. Preferences store — done (2026-11-12)

- **Before:** `settings.json` with the one key `auto_register` (raw JSON), `recent.json`, the
  theme as a flag of the window, "wheel zooms data" in egui's temporary memory and "show all"
  in a static (both lost at exit).
- **Now** (ARCHITECTURE.md §5.4): `novaplot_session::prefs` with typed `Preferences` (version,
  unknown keys kept) and `PrefsStore` (merged and atomic saves, broken files moved aside,
  migration of the old `settings.json` and `recent.json` with tests). The four settings are
  properties, so the page **Edit › Preferences…** with search, the tooltips and the MCP tools
  `get_preferences` / `set_preferences` are generated. Theme, wheel zoom, show all, recent
  files and `auto_register` survive a restart. Areas for later users exist with their API:
  `last_options`, `import`, `window`.
- **Left open:** the per-project scope (last export folder, format and size in the project
  file) waits for the project format bump of F-9, so that there is one bump; `last_options`,
  `import` and `window` have no user yet (F-8, QOL-11, QOL-74); the autosave interval and the
  other settings of QOL-23 are not added.
- **Then delegated:** QOL-23 (further settings and pages, shortcut editor), QOL-105
  (appearance settings), QOL-11 (import options through `set_import_options`), QOL-74 (window
  layout in `window`), QOL-24 (export memory, after F-9), QOL-89 (length unit).

#### F-9. Document identity and folders — done (2026-11-13)

- **Done:** `DocId` and `DocInfo` (id and folder) on every sheet and graph, given by
  `Project::assign_ids` after every operation and at session start; `Project::find`,
  `sheet_pos`, `graph_pos`, `sheet`, `graph`, `id_of`, `folders`; `Session::set_folder` (a
  workbook moves with its sheets). Project format 2 with the migration `v1_to_v2` and the
  fixture `v2.novaplot` (v1 kept). Fit reports link their graph by id (`GRAPH_ID_KEY`); the
  name-matching rename detection in `follow_graph_changes` is gone, the readable name is
  refreshed from the id. MCP: ids and folders in `get_overview`, `document` action `folder`.
  ARCHITECTURE.md §2.1.
- **Tabs:** `Tab::Graph(usize)` keeps the index as the fast path; `retarget_tabs` finds the
  documents again by id (`DocIds`, `index_map`), so rename, reorder, undo and moving sheets
  need no name matching; the saved window layout remembers tabs as `graph#<id>` (old
  `graph:<name>` keys are still read).
- **Left open:** the per-project preferences scope from F-2 (export folder, format, size);
  the folder tree in the project panel is QOL-43.


- **Today:** `Project { workbooks: Vec<Workbook>, graphs: Vec<Graph> }` is flat. The sheets of a
  workbook are consecutive entries named `[Book]Sheet`. Everything addresses documents by index
  (`Tab::Graph(usize)`, session operations, MCP) or by name (plot `source`, fit reports through
  the `graph` metadata key), and three places repair this after the fact: `DocNames` and
  `retarget_tabs` in the GUI, `fitting::follow_graph_changes` and `integrity::rename_column_refs`
  in the session. ARCHITECTURE §2.1 promises ids and folders; neither exists (the `uuid` crate is
  declared in the workspace and used nowhere).
- **Deliverables:** a `DocId` on every sheet and graph, kept across rename, reorder, undo and
  save/load; `Project::sheet(id)`, `graph(id)`, `index_of(id)`; indices stay valid as the fast
  path. A `folder` path per document (`"Sample A/raw"`), shown as a tree later by QOL-43. Project
  format 2 with migration and a stored fixture of format 1. Tabs and the report links use ids;
  the three repair mechanisms are removed where the id makes them unnecessary.
- **Not in scope:** new document kinds (report, note, layout, matrix book); column ids (columns
  stay addressed by short name within a sheet, which `rename_column_refs` already maintains).
- **Done when:** renaming, reordering and undoing a deleted graph keeps its tab, its fit report
  link and an F-4 record pointing at it, with no name comparison in the code path.
- **When:** before F-4, so operation records never store an index or a name.

#### F-4. Operations — done (2026-11-13), part a and the core of part b

- **Done** (ARCHITECTURE.md §2.6): `trait Operation` with pure `compute`, options as JSON with
  an `Inspect` schema, `Inputs` by sheet id and short names, one `OpOutcome`; registry
  `OPERATIONS`; `run_operation` / `preview_operation`; `OperationRecord` in the project file;
  `rerun`, `rerun_with` (in place), `repeat_on`, modes auto / manual / frozen; auto records
  recalculate after cell edits through `recalc_changed` (formulas → records → formulas, each
  record once). Smoothing and the signal filters (FFT, IIR, FIR) run through it; their old
  entry points call it, undo labels unchanged. MCP `list_operations`, `preview_operation`,
  `run_operation`, `rerun_operation`.
- **Left open:** auto records are not nodes of the formula `DepGraph` itself (a loop around
  it, enough for chains of formulas and records; a cycle through records ends after one pass);
  X range and row selection as inputs (no ported operation uses them yet); a record does not
  follow a renamed input or result column (it fails with a message on the next run); operations
  that make graphs (`Output` has columns and sheets; graphs stay in the old entry points and
  are not rebuilt on re-run); inputs from a second sheet are not watched (interpolation
  source, merge partner); the GUI shows no record yet (Change parameters… is F-8 / QOL-08).
- **Ported (QOL-08a, wave E, 2026-11-13):** smoothing and filters (main session); calculus
  (`math.differentiate`, `math.integrate`, `math.normalize`, `math.interpolate`); peaks
  (`peaks.baseline`, `peaks.find`, `peaks.integrate`, `peaks.fit`); time series
  (autocorrelation, ARIMA, exponential smoothing, decomposition, unit-root tests); gridding
  (`grid.xyz`); reshape (all kinds into a new sheet; replacing the sheet stays unrecorded).
  **Still to port:** `tf_ops`, fits (`fit_plot`, `fit_modes`).
- QOL-08a stats done (2026-11-15): the statistical tests and models (`stat_tests`,
  `stat_models`) run as `stats.<test>` operations (`operations/stats.rs`, one options type per
  family) on the rows that count, recorded with report, data sheet and cluster column, so
  Change parameters…, auto recalculation and View › Results work; graphs stay unrecorded.
- QOL-08a quality done (2026-11-15): the control charts and the capability analysis run as
  `quality.<chart>` operations (`operations/quality.rs`) on the rows that count, recorded with
  report and data sheet; the chart is added afterwards and its plots follow a re-run.


- **Today:** every family has its own shape: `smooth_column(book, y, method)`,
  `differentiate_column(…)`, `run_signal(&SignalSpec) -> SignalOutcome`, `run_peaks`, `run_test`,
  `grid_xyz`, `reshape_sheet`, `fit_plot(&FitRequest)`. Each computes and writes the result in one
  call, so nothing can be previewed or tried without changing the project. What produced a result
  is free text (column `comments` such as "Smoothed B (…)", workbook `metadata` pairs such as
  `function`, `source`). A fit is not refitted when its data change. MCP has one hand-written
  tool per family.
- **Deliverables, part a (interface):** `trait Operation` in `novaplot-session` with a stable id
  and label; `Options` (serde, and `Inspect` so forms, tooltips, help and MCP schemas are
  generated); `Inputs` (sheet id, column names, optional X range and row selection from F-1);
  `compute(&Project, &Inputs, &Options) -> Output`, which is pure and `Send` (the project clone is
  cheap, columns are copy-on-write); `apply(&mut Session, Output) -> OpOutcome` as one undo step.
  One `OpOutcome { sheets, columns, graph, message, warnings }` instead of five outcome structs. A
  registry of operations. MCP tools `list_operations`, `run_operation`, `preview_operation`.
- **Part b (records):** `OperationRecord { op id, options, inputs, outputs, mode }` stored in the
  project file (the format bump of F-9); `Session::rerun(record)`, `rerun_with(record,
  options)` (replaces the old outputs in place, so plots of the result keep working) and
  `repeat_on(record, other inputs)`. Mode auto, manual or frozen: auto records are nodes of the
  existing formula dependency graph (`formulas.rs` on `novaplot_core::deps`), so editing a cell
  refits (PRJ-04). This is the first half of WP-501 (command log): a record is a replayable
  command for the analysis part.
- **Takes over:** QOL-08 on the session side (change parameters, repeat on other columns).
- **Done when:** smooth and one signal operation run through the interface; changing a source
  cell updates the smoothed column; the record survives save and load; the old entry points call
  the new ones, so GUI and MCP behave as before.
- **Then delegated:** QOL-08a, the remaining families onto the interface, one family per agent and
  file (`math_ops`, `peak_ops`, `stat_tests` + `stat_models`, `timeseries_ops`, `tf_ops`,
  `gridding_ops`, `reshape_ops`, `quality`); mechanical, with the two ported families as the
  pattern. QOL-12 and QOL-13 are then "re-run all records of this sheet on new data".

#### F-3. Background jobs — done (2026-11-13), mechanism and first users

- **Done** (ARCHITECTURE.md §2.7): `Jobs` with `spawn_job`, `Progress` (fraction, text,
  cancel), `poll_jobs` applying results as one undo step, stale results not applied (the job
  remembers its input documents), previews replacing each other, `run_blocking`.
  `spawn_import` and `spawn_operation`; `Operation::compute_with` gets the progress handle.
  Window: progress and Cancel in the status bar, the window stays usable, Quit asks while a job
  runs; imports without the dialog run as jobs.
- **Left open:** fits do not run as jobs yet, and imports report no fraction (unknown until the
  readers and Levenberg–Marquardt report progress: QOL-41a); imports through the import
  dialog and the other analysis dialogs still run on the UI thread (they move with F-8,
  which also uses preview jobs); a stale preview is not restarted by the job itself (the
  dialog host of F-8 asks again).
- QOL-41a io part done (2026-11-13): readers report progress and stop on cancel


- **Today:** every operation runs on the UI thread inside `frame_rest`. Threads exist only for
  the autosave write, the tile rasteriser (`graph_view/raster.rs`), AI registration and the MCP server.
  The worker pool of ARCHITECTURE §2.3 does not exist (`rayon` is not a dependency). No analysis
  function takes a cancel or progress hook.
- **Deliverables:** `Jobs` in `novaplot-session` (no UI): `spawn(label, project snapshot, work) ->
  JobId`, progress (fraction and text), cancel flag, result picked up by `poll()` on the owner
  thread and applied as one undo step. Rule for results that arrive late: a job remembers the
  ids and revisions of its inputs; if they changed, a preview job is restarted and a Run job is
  discarded with a notice (F-6). At most one preview job per dialog; a new one cancels the old.
  `run_blocking` for MCP, CLI and tests, which gives the same result without a thread. A
  `Progress` handle (`set(fraction)`, `is_cancelled()`) that `compute` of F-4 receives. GUI:
  progress and Cancel in the status bar, the window stays usable, Quit asks while a job runs.
- **Takes over:** QOL-41 (it is this package seen from the user's side).
- **Done when:** a fit of a slow user function and an import of a 1 M-row CSV show progress, can
  be cancelled without a trace in the undo history, and the window scrolls meanwhile.
- **Then delegated:** QOL-41a, cancel and progress points inside the long algorithms of
  `novaplot-analysis` and `novaplot-io` (Levenberg–Marquardt iterations, CWT, kriging, ARIMA, CSV
  and HDF5 readers, export of all graphs): one crate per agent, parallel.

#### F-8. Operation dialog host and tool panes — done (2026-11-13) for the host and smoothing

- **Done** (ARCHITECTURE.md §5.0): `OpPane` docked beside the document, generated options form
  (`option_relevant`, `OpForm` for special forms), live preview by a preview job, error banner,
  main button, remembered options; opened from a curve's context menu (its columns), from the
  worksheet selection, or on a recorded result ("Change parameters…", replaces it in place).
  Smoothing runs in it; the old smoothing dialog and its run code in `app/dialogs.rs` are gone.
- **Left open:** the visible X range or cursor range of the curve as an input (operations do
  not take a range yet); drawing the result into the same graph (QOL-07); key numbers of the
  preview beyond warnings; a `Tab::Tool` kind (the start screen and preferences are tabs of
  their own already; the fit workbench decides with F-7).
- Moved into the pane: gridding, Grid XYZ data (2026-11-13)
- Moved into the pane: reshape, Data menu stack/unstack/transpose/pivot/merge/reduce/duplicates (2026-11-14)
- QOL-07, QOL-44 done (2026-11-14): a curve's context menu runs the analyses in the pane on its columns and visible X range or cursor range (`Inputs::range`, also in MCP), draws the result into its layer in one undo step, and View › Results shows the last outcome's tables with Copy as table.
- QOL-110a done (2026-11-15): an audit test runs every operation into a sheet and into the curve's layer and checks what it adds (graph parts resolve, are described, read and write back, are named after what they show; columns and sheets carry names, units, comments and roles from the input), with fixes for units of time-series and peak-fit sheets, names of stacked, interpolated and drawn result curves, and `run_operation` on a curve with `graph`/`plot` in MCP.
- QOL-06 statistics done (2026-11-15): the Statistics menu's tests, models and time series analyses open the operation pane on their operation (`stats.<test>`, `timeseries.<kind>`) with the selected columns or indexed data, preview the report's key numbers and conclusion, and Run writes the report and graphs as before (`Session::test_spec_of`); the control charts and capability analysis followed (2026-11-21), the statistics dialog is gone.


- **Today:** nine dialogs (`smooth`, `math`, `signal`, `peaks`, `stats`, `grid`, `reshape`,
  `export`, `fit`) are floating egui windows, each with its own `open`, `error: Option<String>`,
  `show() -> Option<Spec>`, and each with its own copy of "run, close, sync tabs, open the result,
  report" in `frame_rest`. The only tab kinds are graph, workbook and help.
- **Deliverables:** `trait OpDialog` (title, the options form, optional extra preview numbers)
  and one host that provides everything around it: input pickers filled from the selection or
  from the curve and visible X range it was opened on (QOL-07), a preview plot of input and
  result computed by an F-3 job on every change, the main button, the error banner (F-6), the
  last options (F-2), "Change parameters…" reopening a record (F-4). Where the form is not
  special, it is generated from the operation's `Inspect` options. A tool pane docked at the
  side of the document it acts on (not over it), and a `Tab::Tool` kind for full-size tools:
  fit workbench, preferences, start screen, results panel.
- **Takes over:** the preview mechanism of QOL-06 and the context menu entries of QOL-08.
- **Done when:** the smooth dialog runs in the host with a live preview, docked beside the
  graph, opened from a curve's context menu, and its copy of the run code in `frame_rest` is gone.
- **Then delegated:** QOL-06a…i, one dialog per package (math, signal, peaks, statistics,
  gridding, reshape, interpolate, baseline, FFT). They touch one file each and can run in
  parallel. QOL-07 shrinks to the menu entries; QOL-44 becomes a tool pane that shows `OpOutcome`.

#### F-7. Fit workbench skeleton — done (2026-11-13)

- **Done** (ARCHITECTURE.md §5.0a): `fit_try` / `fit_keep` (fit without side effects, keep
  without refitting); `FitWorkbench` in the session with its table of fits, background tries,
  keep, remove, best by AIC; MCP `fit_plot` with `try` and `keep`; `Tab::Fit` with slots for
  the panels and a working table (Fit, select, Keep, remove), opened by Analysis › Fit
  workbench… and a curve's context menu. Done-when met: two models fitted through the session
  API and MCP without a report sheet, compared by AIC, one kept as one undo step (tests).
- **Left open:** the fit is not an F-4 operation with a record yet (keeping writes sheets as
  before; re-run on data change comes with that port); weights, X range, excluded rows and
  start values are not editable in the tab (the request carries them; the panels of QOL-01
  add the controls); global, ODR and surface fits stay in the floating dialog; no curve or
  residual plot in the middle slot yet.
- QOL-02 and QOL-05 done (2026-11-14): sortable table of fits with parameter count, ΔAIC, rows ticked for the curve panel and Duplicate, plus copy as text/TSV/LaTeX with units, result box, fit all plots of a layer and refit from a fitted curve's context menu (session `fit_results.rs`, model commands reachable by MCP).
- QOL-04 done (2026-11-14): opening the workbench ranks the library models by AIC of a quick fit in a cancellable background job (session `fit_suggest.rs`), shows the best three as chips and preselects the best; MCP `fit_plot` with `suggest: true`, and `list_fit_functions` uses `fit_models`.
- QOL-03 done (2026-11-15): fit by hand in the workbench: the start values are drawn dashed with handles found from the parameter names (peak top and half width, decay start and plateau; session `fit_handles.rs`), sliders next to each start value, two X range markers, and points excluded by click or Shift-box (kept in `FitWorkbench::excluded`, masked in a copy of the project for the fit) with Include all.


- **Today:** `FitDialog` (1862 lines) is a floating window with three modes (single, global,
  surface), the function editor and a preview overlay on the graph. `Session::fit_plot` fits and
  writes the report and curve sheets in one call, so a second model cannot be tried without
  creating sheets; `app.fit_event` handles ten event kinds.
- **Deliverables:** fit as an F-4 operation: `fit_compute` (pure: parameters, errors, goodness of
  fit, residuals, band) and `fit_commit` (curve, report, record). `FitWorkbench` state in the
  session, not in the GUI: data (plot or columns, weights, X range, excluded rows from F-1),
  model, start values and bounds, options, and the table of fits (each row is a `FitOutcome`
  with its request). Events: any change → preview job (F-3) → row updated; Keep → commit. The
  docked `Tab::Tool` with empty panel slots (data, model, plot + residuals, parameters, table).
  MCP: `fit_plot` gains `try` (no sheets) and `keep`. The existing dialog keeps working until
  the panels are in.
- **Done when:** two models are fitted to one curve through the session API and MCP without a
  report sheet, compared by AIC, and one is kept as a single undo step.
- **Then delegated:** QOL-01 (the panels, one per file), QOL-02, QOL-04, QOL-05, then QOL-03.

#### F-5. Command registry — done (2026-11-12)

- **Before:** a command had one `category` (13 values, both menu and help section) and a glyph
  (non-empty meant "on the toolbar"). Submenus and second menus were side tables, availability
  was a 150-line match in the window plus a second one for MCP, context menus were fixed
  lists, three shortcuts were remapped by hand in worksheets.
- **Now** (ARCHITECTURE.md §5.1): per command `places` (menu, group, submenu), `icon` id,
  `toolbar` slot, `scope`, `needs`, `context` and `frequent`. Menu bar, toolbar, right-click
  menus of graph parts, shortcut scoping, the help sections and `availability()` (one check
  with one reason text for window and MCP) are built from them. The side tables, the lists in
  `context_menu.rs` and both availability matches are gone.
- **QOL-102 is part of it:** the nine menus of A7 with File › New, View › Tools, View › Tabs,
  Format › Draw, Analysis › Signal / Time–frequency / Peaks and the grouped Statistics menu.
  The 151 ids are unchanged; the shortcuts too, except that Fill down and Insert / Delete rows
  or columns now own their worksheet shortcuts in the table instead of a hand-written remap.
- **Toolbar:** fixed part (New, Open, Save, Import, Export · Undo, Redo · New graph, New
  workbook) and a context part (graph: explore tools, drawing tools, grid; worksheet: set
  column values and the plot buttons). Palette, theme, Add text, Help and AI left the toolbar.
- **Left open:** the plot-type buttons are still hand-written in `app/menus.rs` (they become
  the drop-down of QOL-101); worksheet context menus are still built in `workbook_view`; the
  toolbar shows up to 21 buttons on a graph until QOL-101 folds the drawing tools into one;
  Fit, Plot setup, Copy graph and Fit page get buttons with the icon set (QOL-100).
- **Then delegated:** QOL-100 (change `Icon::glyph` and add icons), QOL-101, QOL-21, QOL-22.

#### F-6. Notices — done (2026-11-12)

- **Before:** `messages: Vec<(Level, String)>` with `info()` and `warn()` and no error level;
  errors were one orange line in the status bar. Ten dialogs drew their own error label; plot
  setup closed before it knew whether plotting worked.
- **Now** (ARCHITECTURE.md §5.2): `Notice { level, text, hint, target, source }` in
  `novaplot-session`, with hints looked up from the error wording (`notice::HINTS`, twelve rules
  to start with). The window shows errors of a dialog in the dialog (one shared banner with the
  hint; the dialog stays open, plot setup comes back), everything else that failed as a toast
  over the document, the last notice with its level icon in the status bar, and all of them in
  View › Messages (selectable, Copy, a click on a failed fit selects its curve). MCP tool
  errors carry the same hint.
- **QOL-40 is part of it; QOL-94 too** (copy and click-to-select in the Messages panel).
- **Left open:** operations still return plain sentences, so a target is only set where the
  window knows it (failed fits); F-4 gives every operation its inputs and with them the
  target. The "never closes its dialog" rule is tested for the statistics dialog and plot
  setup, not for every dialog; the dialog host of F-8 makes it structural. Toasts use the
  current colours; the state colours of the "Lab" theme come with QOL-104.
- **Then delegated:** more hint rules, one family of operations per agent (each rule with a
  test that produces the error text). — done: 37 rules over all families, tested in
  `notice_tests.rs` with the operations that write the texts (each rule wins for one of them).

#### F-10. Sheet display model — done (2026-11-13)

- **Done** (ARCHITECTURE.md §2.4.1): `ColumnDisplay` per column (number format, digits,
  thousands, width, hidden) in `ColumnMeta`; `SheetView` per sheet (row filters, frozen rows and
  columns); project format 3. Plots, fits, column statistics, smoothing, calculus and export
  follow the filter (`Workbook::counted_values`, `Project::source_rows`); one undo step per
  change; properties through `Inspect` (`Session::set_sheet_properties`); MCP `filter_rows` and
  `get_properties` / `set_properties` with `workbook`. The grid draws each column's number
  format and stored width.
- **Left open:** signal, peaks, time series and statistical tests still read all rows (they
  move onto operations in Wave Q2 and can switch to `counted_values` there); a filter change
  does not re-run auto records; the default display stays at 10 significant digits until
  QOL-30.
- QOL-31 and QOL-70 done (2026-11-14): sort arrow and filter button in each column header with a filter popup (range, text, top/bottom n, missing), hidden rows with their original numbers, "Filtered: k of n rows" with one-click clearing in the sheet and status bar, and the Sort/Filter/Clear commands in the Data menu (session `set_column_filter`, `clear_row_filters`, `FilterKind`, `is_sorted_by`).

- **Today:** `ColumnMeta` has names, units, comments, role, time zone, parameters and formula,
  nothing about display. Column widths live in `GridState` and are lost when the project is
  closed. `novaplot-data` can compute a filter mask (`ops::filter_mask`, WP-105), but a sheet has
  no filter state, and plots, analysis (`analysis_values`) and export read all rows.
- **Deliverables:** per column `NumberFormat` (automatic with 6 significant digits, decimals,
  significant digits, scientific, engineering, thousands separator), `width` and `hidden`; per
  sheet a `filter` (conditions per column) and frozen rows and columns; all in the project file
  (with a format bump and migration). One accessor for "the rows that count" (not masked, not filtered
  out) used by plots, analysis inputs and export, with a per-export choice to write all rows.
  Formatting in one function in `novaplot-data`, also used for the status bar, copy as text and
  the results panel. Properties through `Inspect`, so MCP and scripts can set them.
- **Done when:** a filter set through the session hides the rows in a plot and in the mean shown
  by column statistics, survives save and load, and one undo removes it.
- **Then delegated:** QOL-30 (format UI), QOL-31 (header filter buttons, Sort and Filter
  commands), QOL-77, QOL-32, QOL-70.

#### F-11. Property defaults and styles — done (2026-11-14)

- **Done** (ARCHITECTURE.md §5.7): built-in value of every property (a new graph's value at the
  same place, else the type's `Default` through `inspectable!`); Reset to built-in value on a
  right-click on a property label (one undo step); `Style` as data (changed values by relative
  path, content left out), taken from a graph and applied to graphs (`Session::apply_style`);
  the user's default style for new graphs in the preferences (Format › Styles › Save style as
  my default, survives a restart), named styles in the project, three presets as data files
  (journal single and double column, presentation); MCP `apply_style`. Done-when met by tests
  (`styles.rs` in the session, `app/tests/styles.rs`, `mcp/tests/styles.rs`).
- **Left open:** no "changed" mark next to properties yet (the inspector would need the graph
  to compare with a new graph's value); the "follows the data" state reuses the empty text of
  smart labels instead of a flag; styles of plots apply by index; the style manager, Apply
  to all graphs and Scale all fonts are QOL-20.
- QOL-88 done (2026-11-15): right-click a property label for Reset, Copy value, Paste value (only when it fits the kind and range), Apply to all plots of the layer and Apply to all selected, each one undo step (session `property_ops.rs`), with a dot marking values (and section headers) that differ from the built-in value; the object tree's height is remembered in the preferences (QOL-45's tree part).
- QOL-20 done (2026-11-14): Format › Styles lists presets and project styles as entries, with Apply style to all graphs, Save style as, Delete style and Scale all fonts / line widths (session operations, MCP `list_styles` and `apply_style` arguments).

- **Today:** `PropSpec` describes type, range and help of a property, but not its default.
  `Value::Auto` exists for single properties (axis range). Copy format already collects the
  style values of an object and its parts by relative path (`FormatClipboard`, without the
  `CONTENT_KEYS`), only in memory and only for one object.
- **Deliverables:** the default of every property in the schema (from the object's `Default`,
  through `inspectable!`), `reset(path, key)`; a "follows the data" state for texts that are
  generated (axis title from long name and unit, legend text), cleared by the first edit by hand
  and restorable; `Style`: a serialisable list of (object type, relative path, key, value) taken
  from a graph, applicable to a graph, a selection or all graphs, with the content keys left
  out. Styles are stored per user (F-2) and in the project; one of them is the default for new
  graphs. Journal presets are styles shipped as data files.
- **Done when:** "Save as my default" on a restyled graph makes the next new graph look the
  same after a restart, and Reset on one property returns the built-in value.
- **Then delegated:** QOL-20 (style manager, presets, scale all fonts), QOL-25, QOL-88, QOL-21.

#### Also kept in the main session

- The review and merge of every wave, and any package whose brief would be longer than the change.
- Every bump of the project format (F-9 with F-4b: format 2; F-10: format 3, or 2 if it lands
  together), each with a migration and a stored fixture of the old format.
- New dependencies and their licences (the icon set of QOL-100, a print or clipboard crate for
  QOL-81 and QOL-24).
- **Done (2026-11-13, ARCHITECTURE.md §5.5):** the token names of the theme (first step of QOL-104): surfaces, accent, area colours, states,
  radius and spacing as one struct that every later GUI package reads. Restyling the widgets
  with them is delegated.
- Measuring the exit criteria (clicks and time of the three tasks) after each wave.

#### Sequence

1. **F-0**, **F-5** and **F-6** (all done): they unblock Wave QD and the rest of Wave Q0.
2. **F-1** (done; QOL-57, QOL-85, QOL-86 follow) and **F-2** (done; QOL-105, QOL-74 follow).
3. **F-9 → F-4 → F-3 → F-8**: the analysis loop. Wave Q2 follows.
4. **F-7**: Wave Q1 (fit) follows. Fit comes after the analysis loop because the workbench
   is an operation with a preview job in a tool pane; built first, it would define all three for
   its own case.
5. **F-10** before Wave Q3 (QOL-30) and **F-11** before Wave Q4 (QOL-20).

With F-0 and the hosts in place, packages of one wave touch one file each (a dialog, a panel, an
operation family) and can run as parallel agents; only the merge of `commands.rs` entries stays
sequential.

**Exit criteria:**
- CSV → fitted, styled figure → PDF in under 2 minutes and under 25 clicks for a first-time user.
- Comparing three fit models on one dataset needs no report sheet and no undo.
- The same figure for a second data file takes one action (QOL-12 or QOL-13).
- Every row of A6 behaves as in its "expects" column, each with a GUI test that sends the gesture.
- No analysis dialog without a preview; no error shown only in the status bar.
- Usability test with 5 users of scientific plotting or analysis software on the three tasks above, without help.

---

## A7. Layout, icons and design style

Review of the whole window on 2026-11-11 (menu bar, toolbar, project panel, tabs, canvas,
inspector, status bar, dialogs) in the dark theme at 1400 × 860 points.

**Findings: toolbar** (22 icon buttons in 7 groups, then the plot-type switch)

| Button | Finding | Action |
|---|---|---|
| Import / Export (tray with arrow down / up) | Almost the same picture; easy to mix up | Distinct icons: table with arrow in, picture with arrow out |
| Command palette (magnifier) | A magnifier means zoom or find in every plotting program; the real zoom tool is a boxed plus eleven buttons further right | Remove from the toolbar; a search field "Search commands (⌘K)" at the right end of the menu bar instead |
| Theme (moon) | Used once per user, takes a prime place | Move to the preferences (QOL-23) |
| Data reader (target), Cursors (↔), Zoom tool (⊞), Rescale (⛶) | Four tools for exploring a graph, spread over three groups. ↔ is nearly the same glyph as the Dimension tool; ⊞ reads as "add"; ⛶ reads as full screen | One group "Explore": pointer, pan, zoom box (magnifier with plus), data reader (crosshair), cursors (two vertical lines), rescale (arrows to the four corners inside axes) |
| Set column values (=) | Worksheet action shown on graphs; "=" says little | `f(x)` icon, shown only while a worksheet is in front |
| New workbook (tag) | The pictogram is a price tag, also used for workbooks in the project panel and on tabs | Table grid icon everywhere a workbook or sheet is meant |
| Add text (T) and Text tool (A) | Two buttons for the same wish | Keep the tool, drop Add text from the toolbar |
| Grid (#) | Reads as "number" | Grid of lines icon; move into the mini toolbar of the layer (QOL-21), not needed permanently |
| Annotate tools | Seven permanent buttons for occasional use; Bracket has no icon | One "Draw" button with a drop-down that shows the last used shape (as in Office) |
| Help (?) and AI | AI access is also the first item of the status bar | Both leave the toolbar: Help stays in the menu and on F1, AI status becomes one small indicator at the right of the status bar |
| Plot type switch (text) | Cut off at the window edge, greyed out until a curve is selected, offers 5 of 37 types | A drop-down with type icons, part of the context toolbar for a selected plot |
| Missing | Fit, Plot setup / Add plot, Copy graph, Fit page have no button although they are the most used actions | Add to the context toolbar |

Result: a fixed part of 8 buttons (New, Open, Save, Import, Export · Undo, Redo · Delete is
dropped, it is a key) and a **context part** that changes with what is in front: worksheet
(f(x), sort, filter, plot types, statistics), graph (explore tools, Add plot, Fit, Draw,
Export/Copy) or a selected part (the mini toolbar of QOL-21). At most 16 buttons are visible.

**Findings: menus** (13 top-level menus)

| Finding | Action |
|---|---|
| Too many menus for the width, and several split one topic: Column and Worksheet; Graph, Plot and Annotate; Analysis, Signal and Peaks | Nine menus: **File, Edit, View, Data, Plot, Format, Analysis, Statistics, Help**. Data = Column + Worksheet. Plot = new graph, plot setup, add plot, plot types, layer contents. Format = layers, panels, axes, legend, grid, draw tools, styles. Signal and Peaks become submenus of Analysis |
| New workbook is in the Graph menu; Add sheet, Find, Replace, Copy with headers, Paste values only are in Column | File → New → Project / Workbook / Graph / Sheet; clipboard and find commands go to Edit |
| Data reader and Cursors are in View, the Zoom tool in Annotate | One submenu Tools in View, same order as the Explore group |
| Statistics lists 14 dialogs in one column | Groups with separators and submenus: Describe, Compare groups, Relationships, Multivariate, Quality, Time series |
| The Annotate menu repeats the toolbar | Becomes Format → Draw |

**Findings: panels, status bar, canvas**

| Area | Finding | Action |
|---|---|---|
| Icons in general | Unicode glyphs from the text font: different weights and sizes (filled arrow next to hairline slash), and no control over what they depict | One icon set with a uniform stroke, bundled as SVG or icon font (e.g. Phosphor, MIT; Lucide, ISC; check the licence file before adding), 20 px on a 28 px button |

**Design style "Lab"**: professional, calm surfaces, colour used to tell things apart.

- **Surfaces:** slate neutrals with a slight blue tint instead of pure grey. Dark: window
  `#1b1f27`, panel `#232833`, raised `#2c3340`, border `#3a4252`, text `#e6e9ef`, muted
  `#9aa4b5`. Light: window `#f3f5f8`, panel `#ffffff`, raised `#eef1f5`, border `#d5dbe4`,
  text `#1c2330`, muted `#5b6678`. Canvas surround `#3b4250` (dark) / `#d9dee6` (light).
- **Accent:** one colour for selection, focus, the main button and the active tool; default
  blue `#2f7fd6`. Presets: blue, teal `#12968a`, violet `#7a5cd6`, amber `#d9860b`, graphite.
- **Area colours**, taken from the default curve palette (Okabe–Ito) so the interface and the
  figures belong together: data and worksheets green `#009e73`, graphs and plotting blue
  `#0072b2`, analysis and fitting orange `#d55e00`, statistics purple `#8b62c9`, drawing
  rose `#cc79a7`, files and editing neutral. Used only in small doses: the icon tint of that
  group, a 2 px stripe on document tabs (green workbook, blue graph, orange report), the icons
  in the project panel, the title line of a dialog.
- **States:** error `#d64545`, warning `#d9860b`, success `#2e9e5b`, info = accent; always with
  an icon, never colour alone. All text keeps a contrast of at least 4.5 : 1 (extend the tests
  in `theme.rs`).
- **Shape:** 6 px corner radius, 1 px borders, 8 px grid, 28 px controls (24 px compact); one
  font size for controls, a size larger for panel headings, tabular digits in tables.

| WP | Package | Size |
|---|---|---|


## Open work: agentic packages (done)

| Area | Package | Ready |
|---|---|---|
| Analysis | **QOL-06 rest** — done, one dialog per agent into the operation pane: signal (FFT, filters, convolution, correlation; a user-defined window becomes a storable option; the second column is checked for every kind, not only correlation and convolution), statistics (after the stats port), time series, time–frequency, quality. | yes |
| Analysis | **QOL-08a rest** — done: `tf_ops` and `quality` onto operations (stats: wave 3). | yes |
| Analysis | **Quality charts into the pane**: Control charts and Process capability are operations now (wave 4) but still open the old `stats_dialog.rs`; move them into the operation pane and delete the dialog. Their centre line and limits are fixed reference lines that do not follow a re-run; draw them from data columns. — done (2026-11-21): both open the pane on `quality.<chart>` (`analysis_op_id` covers them, `Session::test_spec_of` reads their options); centre line, limits and the specification lines are step/vertical lines from columns of the data sheet, without fixed axis ranges; `stats_dialog.rs` is no longer used. | yes |
| Fit | **QOL-03** fit by hand (wave 3) — done. | yes |
| Fit | **Workbench follow-ups**: fit after the suggestion preselects a model when Auto fit is on; equivalent library models (Gauss/GaussAmp, ExpDec1/Exponential/Asymptotic1) shown once in the suggestion; parameter units from the model definition instead of guessed from names; optional ranking of user functions — done (2026-11-21): `fit_suggest::EQUIVALENT`, `ParamUnit` in `novaplot-analysis::library::units`, preference `suggest_user_functions`; the workbench keeps Auto fit when reopened. | yes |
| Worksheet | **QOL-32 rest** — done (header-only freeze after O-6): sparkline row; a range drag that starts in a frozen cell; gesture test for frozen columns. | yes (header-only freeze after O-6) |
| Worksheet | **QOL-31 follow-ups** — done: copy, delete and fill skip rows hidden by the filter; the worksheet context menus come from `commands.rs` (F-5 left open), including "Sort worksheet by this column". | yes |

## Found done on 2026-12-04 (rows were not ticked)

| ID | Package | … |
|---|---|---|
| QOL-45 — done (inspector_menu.rs; resizable tree in inspector.rs) | **Larger object tree and breadcrumbs**: the tree in the inspector is resizable and remembers its height; the breadcrumb path is clickable everywhere. | The tree shows about six rows above the properties. | UX-03 | S |
| QOL-88 — done (inspector_menu.rs; resizable tree in inspector.rs) | Right-clicks a property in the inspector | Reset to default, Copy value, Paste value, Apply to all plots of the layer | Properties have no context menu |
| Figures | **QOL-88** property menu and changed marks, with **QOL-45** resizable tree (wave 3). | yes |
