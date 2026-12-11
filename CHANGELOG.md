# Changelog

All notable changes are listed here. The in-app help ("What's new") and `docs/HELP.md` are
generated from this file, so add an entry with every user-visible change.

## 0.1.2 (2026-12-08)

Fixes from the first tester reports: canvas windows, notes and multi-window screenshots.

### Fixed
- Importing several files names the workbook after the words their file names share, or their common folder. The AI tool `import_file` also accepts a workbook `name` for one or more files.
- The first import or workbook creation replaces an untouched, unused starter Book1. Undo restores it.
- Note text scales with its frame when zooming the workspace in or out, including above 100%.
- When undo or redo removes a folder, its canvas windows now show the nearest remaining parent folder, or the top level.
- AI clients can take a screenshot of a second window that is shown (for example fullscreen in its own space) while the main window is covered or minimized.
- Clicking a sheet tab of a workbook on the zoomed-out canvas switches to that sheet.
- Graph windows on the canvas can be moved by dragging anywhere on the graph, not only the title bar, and snap to the windows around them.

## 0.1.1 (2026-12-07)

A clearer fit workbench, a reworked inspector, and a choice of where kept fits go.

### Changed
- Choose where a kept fit goes with **Keep to** beside the table of fits: new sheets in the data's book (as before), a new book, or the columns "Fit of …" and "Residual of …" at the end of the data sheet. The Keep button's tooltip and the message after keeping name the sheets and columns it added.
- The fit workbench is laid out more clearly: a bar on top with the model picker (search, suggestions, polynomial degree), Auto fit and the Fit button; the curve and its residuals fill the middle; the model's formula, parameters and results are in a side bar, with weights, X range, exclusion rules and robust fitting under **Fit options**; the table of fits is below.
- Graph properties now scroll together below the object tree, with search and the most-used settings first. Small groups show their rows directly.
- The object tree uses short part names such as Line, Font and Tick labels.
- Set the step or explicit tick positions from the tick marks or labels. Axis settings also let you anchor evenly spaced ticks at a first value.
- Switch between Style and Data & legend in the plot inspector header.
- The README describes the full AI access (MCP) of the app.

### Fixed
- On Windows, novaplot.exe, its shortcuts and every Novaplot window in the task switcher show the Novaplot icon.

## 0.1.0 (2026-12-06)

The first version for testers. Novaplot (formerly UniPlot) is a program for scientific plotting
and data analysis: import data, plot it, fit it, analyse it and export publication figures, on
Windows, macOS and Linux. Please report anything that looks wrong or that you miss with
**Help › Report a bug / request a feature**: it sends the report directly to the project's
issues, no GitHub account needed (title, description and a summary of your system are public; screenshots and projects
stay on your computer). New versions are offered at start and install themselves.

Highlights: the app is now called Novaplot; the inspector keeps the most-used settings of
every object at the top; graph parts are named by what they show (for example "Intensity map
(χ, φ)" or "Radial axis χ"); a result shows its origin in one compact line; hovering no longer
highlights anything, so graphs stay calm; colour bars can be selected, moved, resized and edited
from a quick menu.

### Changed
- UniPlot is now called Novaplot. Projects saved as .uniplot still open and are saved as .novaplot; settings move to ~/.novaplot.
- Select **Result of …** beside a sheet or curve name to inspect its analysis, visit its source or change its parameters.
- Graph object labels identify the plot, quantity and coordinate system throughout the inspector and picking tools. MCP `get_object_tree` includes the same label alongside each path.
- Graph hover keeps the cursor and read-out. Selection marks legend entries with a thin bar and leaves field cells in their original colours. Settings format 2 resets linked hover to off once because older files stored the default and explicit choices identically. Enable it in Highlighting to tint related worksheet headers and project panel entries.
- Click a colour bar or its labels to inspect it. Drag the gradient to move it or its handles to resize it. The quick menus edit its plot’s colour scale, range, labels and placement. Project format 9 preserves free positions in saved and exported figures.
- The inspector pins the selected object's most-used settings, including plot-family controls, axis ranges and text styling. Search opens matching sections, and section choices are remembered across sessions. Notes expose their name and Markdown content, and canvas frames expose their position and size. Help and MCP expose the same priorities.

### Fixed
- CIF crystal structures with Windows (CRLF), old Mac (CR) or mixed line ends now read like any other.
- The automatic update on Windows unpacks the new version with .NET directly; Expand-Archive failed on some Windows installations.

### Development
- `NOVAPLOT_SCREENSHOT` renders the UI to PNG without a display or GPU. Set `NOVAPLOT_SCREENSHOT_WINDOW=1` to capture a native window.
- Releases, the update manifest (`latest.json`, a release asset) and issues live in the public main repository `d-seidler/Novaplot`; the separate releases repository and the tester-issue sync are gone.

## 0.0.9 (2026-12-06)

Highlights: one consistent set of highlighting rules with its own preferences — a selected
curve or point now comes to the front in its own colours without a halo, its source columns
light up in the worksheet, and maximising a frame starts clean; overlapping curves can be told
apart with a picker (press and hold, or right-click › Select curve here…); the mini toolbar keeps
clear of the data and can be moved or docked; the inspector drops its "changed" dots.

### Added
- Highlighting preferences control linked hover and its delay, the scope of selection relatives, plot and worksheet tints, optional row reveal, dim strength, highlight colours, attention flashes and reduced motion.
- MCP `get_properties` lists the sheet, column and role of each input to a plot or plot part under `source_columns`.
- Hold the primary button on overlapping curves, or choose **Select curve here…** from the context menu. Hover a row to preview its curve, click to select it, or Shift-click to add it. MCP clients can list curves at a page position with `get_object_tree`.

### Changed
- The inspector no longer marks settings that differ from their built-in value with a dot; plot settings have no meaningful default. Reset to built-in value stays in the right-click menu of a setting.
- The mini toolbar avoids the selection and plotted data. Drag its grip to remember a position for each kind of graph part, double-click to reset, or right-click to dock it above the graph.
- Maximising a frame starts with a clean selection and a plain frame line, without a highlight border. Restoring it selects the frame again. Clicking a legend entry selects its plot, and picking graph points highlights source rows without moving the worksheet editing cursor.
- Selected curves and picked data points come forward in their original colours, line styles and symbol sizes. Their legend rows and source columns identify the selection.

## 0.0.8 (2026-12-06)

Highlights: interactive fitting grows up — fit directly on the graph by dragging handles and
excluding points, new model types (smoothing splines, interpolants, Fourier, sums of sines,
rational, power, Weibull), robust fits, bounds and prediction bands, a comparison table with
Akaike weights, outlier suggestions and residual diagnostics, and Evaluate for values,
derivatives, integrals and roots; notes become a small editor with their own toolbar, Markdown,
typeset equations, colours, sizes and easy links to graphs, sheets and notes; columns dropped
onto graph frames or the empty canvas plot there; worksheet scrolling is smooth and keeps only
the row numbers and labels in view; a command line renders and converts without a window.

### Added
- The fit workbench compares named fits with Akaike weights, error and validation columns, and remembers visible columns. It marks suggested outliers, offers exclusion rules and comparison fits, and shows residual tests, histograms, Q–Q plots, parameter correlations and confidence contours.
- Evaluate a fit from a workbench row or a kept curve. Values, band limits, derivatives, integrals and inverse roots go to a worksheet that follows refits. Workbench rows can also copy their fit arguments as MCP JSON.
- Headless command-line commands render graphs, export and convert worksheets, list project contents, and recalculate formulas and recorded analyses.
- Canvas drops highlight the target frame and preview the result. Zoomed-out graph frames target the layer under the pointer, visible worksheet tabs and column headers can start drags, and drops on empty canvas use plot advice.
- Fit workbench rows can use LAR or Bisquare weighting, editable parameter bounds, and pointwise or simultaneous confidence and prediction bands that follow kept fits.
- Notes have a formatting toolbar, editable Markdown blocks, typeset equations, task lists, tables, colours and relative text sizes.
- Notes can link to individual sheets and use custom link labels. Document links follow renames in the same undo step.
- Paste formatted text into notes, select across blocks, and drop a document from the project panel or a frame title to insert a link. Presentation view shows read-only notes with working links.
- Fit workbench models now include smoothing splines, four interpolants, Fourier series, sums of sines, rational functions, power laws, Weibull growth curves and polynomials with optional centering and scaling.
- Fit on the graph with live start-curve handles, adjustable X-range markers, point exclusions, and the current fit and confidence band.

### Fixed
- Scrolling a worksheet keeps row numbers, frozen cells and their click targets in place, even when scrolling diagonally.
- **Workbooks scroll sideways in narrow canvas frames:** when the line above the grid was wider
  than the frame, the right-hand columns lay hidden behind the frame's edge and could not be
  scrolled into view.
- **Scrolling a worksheet sideways keeps only the row numbers and the row labels** (Long Name,
  Units, Comments, F(x)=, Sparkline) at the left, as scrolling down keeps only the header rows
  at the top. The first data column scrolls away like the others (Freeze panes still keeps the
  columns you choose); the preference "Keep first column in view" is gone. Cells covered by the
  kept column no longer show their tooltips, which made the view flicker.

### Development
- Indexed the numerical reference tests and added independent checks for transforms, regression diagnostics, Gaussian GLMs, PCA scores, variograms and time-series statistics.
- CI tests the updater end to end with local release archives on macOS, Windows, and Linux.

## 0.0.7 (2026-12-05)

Highlights: Novaplot updates itself (a popup at start downloads the new version, checks it and
restarts into it); Report a bug sends the report directly as a public issue, also without a
GitHub account, and reports written offline are sent at the next start; diffraction reference
lines from CIF crystal structures and pole figure corrections; generated axis titles and legend
names follow the data; frozen header rows and a remembered sort in worksheets; typed command
arguments in the palette, menus and MCP; worked guide examples.

### Added
- Report a bug sends the report directly as a public GitHub issue; offline reports are sent at the next start.
- Installed copies of Novaplot can download a verified update and restart from the release
  notes at startup or Help › Check for updates. Preferences › Updates can download updates
  automatically or turn off the daily check.
- Windows and Linux CI runs capture the demo graph, worksheet, workspace canvas, Help,
  Plot Setup and Preferences as downloadable PNGs.
- **Pole figure corrections** under Analysis → Diffraction. Subtract a constant or off-peak
  column, divide by a random reference curve or cosine model, and average symmetry-equivalent
  azimuths. Find pole reads the corrected intensity from the optional result map.
- **Follow the data** restores generated axis titles and legend names. The inspector shows
  their link to the data, and editing the text clears it. Scale all line widths can also
  include bar outlines and symbol sizes, in the dialog or through MCP.
- **Diffraction reference lines:** Open or paste a CIF crystal structure to calculate powder
  sticks at the scan wavelength. The options pane shows the phase and the result table lists
  Miller indices, d-spacings and relative intensities.
- **Worksheet views:** Choose Data → Freeze header rows only to keep the labels and sparklines
  visible while all data cells scroll. Projects now remember each sheet's sort column and
  direction. Undo and redo restore the pane setting and the previous sort arrow.
- Scale fonts and line widths, choose or save styles, go to a worksheet row, set display digits, convert units, and fill columns using typed command arguments. The command palette edits them inline, menus and shortcuts remember the last successful values, and MCP exposes the same inputs through `list_commands` and `run_command`.
- **Worked guide examples** for the fit workbench (single, global and surface fits), the
  analysis pane, the results panel, worksheet row filters and graph styles.

### Fixed
- Bug reports, feature requests and README download links now open the public GitHub repository.
- Styles saved as the new-graph default now match plots by kind and occurrence in each layer.
- **Projects between computers (#20):** note links, formula references and plot sources
  resolve equivalent Unicode spellings. Reopening a saved project after a move updates its
  recent-file entry and restores its window layout and import options for folders moved with it.
- Statistics reports carry measurement units on estimates, intervals, sums of squares,
  cluster centres and survival times. Conclusions use the worksheet's number format.
- Multi-peak fits distinguish repeated colours with line patterns. Refit in a fitted
  curve's inspector restores its original parameter starts and bounds.
- **Signal analysis choices:** Window and Detrend use labelled drop-downs, and “Made by”
  shows labels such as Hann and Constant (mean). Existing projects keep their settings.
- **Analysis previews from a graph:** the preview uses the visible X range or the range
  between cursors A and B, matching the analysis when applied.

### Development
- Issues reported by testers in the public repository `Novaplot-releases` are copied every hour
  into the development repository (label `tester`), with their comments
  (`.github/workflows/sync-tester-issues.yml`).
- Report relay (`scripts/report-relay/relay.py`): a small service on the maintainer's NAS turns
  reports sent from Novaplot into issues in `Novaplot-releases`; the app holds no token.

## 0.0.6 (2026-12-05)

Highlights: fits are recorded like every other analysis and refit when their data change, with
global and surface fits in the docked fit workbench and progress and Cancel for long
computations; one dependency graph recalculates formulas, analyses and fits; reload a sheet from
its file or clone a figure with new data; formula autocomplete; a mini toolbar, snap guides and
automatic panel labels for figures; smarter interaction (plot advice and Quick plot, a selected
plot shows its relatives, focus one panel, step through frames, Back and Forward, drops onto the
canvas, select similar, guessed column roles, greyed-out commands that say why, a palette ranked
by context); a project panel for big projects; row dragging in worksheets; SmartLab `.asc` and
RAS matrix import; a visual regression gallery that guards the look of figures; undo and redo
for every change with named steps; linked hover, emphasis, hover and drop previews, next-step
hints, panel swapping and project panel clicks (select, show on canvas, maximise); notes that
use the width of their frame; and security updates of the ZIP, spreadsheet and Parquet readers.

### New
- **Global and surface fits in the fit workbench.** Fit several datasets with shared or local
  parameters, or select a Z column and preview the fitted grid. The status bar shows fit
  progress and lets you cancel. Keep a trial to record its report and fitted data in one
  undo step. Fit… opens the same docked tab.
- **Reload from file** (QOL-12): Data › Reload from file (Ctrl/⌘+Shift+R) reads the active
  sheet's data file again and updates everything downstream: formulas, analyses, fits and
  graphs, as one undo step. Columns are matched by long name (else short name), keep their
  roles, units and formats; new columns are added, columns the file no longer has are removed
  unless a plot or analysis uses them, and the message lists what changed. Replace data file…
  reads another file with the same columns into the sheet (the next sample, same workbook);
  Watch data file reloads the sheet whenever its file changes. AI clients: `reload_workbook`.
- **Mini toolbar at the selection** (QOL-21): a small bar floats above the right of the
  selected graph part with its most used properties: colour, width, dash, symbol and type of
  a curve; scale, range and title of an axis; size, colour, bold, italic, subscript and
  superscript of a text; grid and frame of a layer; plus the frequent commands of the part
  (Delete, Rescale, Fit…). Edits act on all selected parts as one undo step. It hides while
  you drag or edit a text; switch it off with Preferences › Graphs › Mini toolbar.
- **Snap guides in the graph** (QOL-26): a text, the title, a legend, an inset or a panel that
  is moved in a graph snaps to the edges and centres of the other parts and of the page, and
  to equal gaps (as far from a neighbour as two other parts are apart, or in the middle
  between two); thin lines and gap marks show what it snapped to. Hold Alt/Option while
  dragging to place it freely; the preference Snap graph parts switches it off.
- **Automatic panel labels** (QOL-26): arranging panels in a grid can label them a, A, (a) or
  (A) in grid order (AI clients: `arrange_panels` with `labels`). The labels are ordinary text
  annotations at the top-left corner of each panel and are renumbered whenever the panels are
  arranged or stacked again.
- **Plot advice from the data** (SI-13): **Plot › Quick plot** (Ctrl/⌘+Alt+Q, also in the
  worksheet toolbar and the Plot submenu of the column menu) plots the selected columns in the
  type that fits them: a heatmap when X and Y form a grid or a Z column is designated, polar
  coordinates for angles (theta, phi, azimuth, °, rad), columns for categories. The message
  says why. Plot setup preselects the advised type and shows its reason as a chip; a click on
  the chip brings it back after another type was picked. The explicit plot types keep their
  type and only name the advice (log axis for values over three or more decades, stacked
  panels for more than six quantities in different units). Preference **Plot advice**
  (Interaction): off, suggest (default) or apply (Quick plot and a new graph of a whole
  workbook also use log axes and panels). AI clients: tool `advise_plot`, and `kind: "auto"`
  for `create_graph` and `add_plot`.
- **Quality chart inputs:** the operation pane now shows which columns the selected attribute
  chart needs. Pick defect counts alone for a c chart, counts and sample sizes for p and u,
  or counts with a constant sample size for np.
- **Progress and Cancel for long analyses** (QOL-41a). Fits, wavelet transforms (CWT),
  kriging and ARIMA report progress as they run. Export all graphs shows the current graph
  and waits until the batch finishes before replacing any destination files.
- **Drag worksheet rows** (QOL-70): select rows by their numbers, then drag a selected row
  number to the insertion line. The selected rows move together with their masks, and formulas
  and auto analyses recalculate in the same undo step. Esc or dropping outside the sheet
  cancels. Clear any filter that hides rows first.
- **Drops on the workspace canvas** (SI-07): drag columns, a sheet or a workbook onto a
  graph frame to plot there, or onto empty canvas to create a graph at the pointer. Below
  100% zoom the whole graph frame targets its first layer. Drag a curve or legend entry
  between interactive graph frames to move it, or hold Alt/Option to copy it. Each drop is
  one undo step. AI clients can give `create_graph` a `frame_origin` in canvas units.
- **Project panel for real projects** (QOL-43): Shift-click or Ctrl/⌘-click documents across folders to select them
  together. Duplicate, move to folder and delete each take one undo step. Batch export
  starts with the selected graphs checked. Hover over a graph for a preview, or right-click
  a plot or a column search result to navigate between the graph and its data.
- **Back and Forward** (SI-06): revisit up to 50 places in each window, including folders, maximised
  frames, focused panels and worksheet rows. Use the View menu, Alt/Option+Left or Right
  outside a worksheet or text editor, or mouse buttons 4 and 5.
- **Select similar** (SI-19): Edit → Select and graph-part context menus select all parts
  of the same kind, plots of the same style, or plots that read the same sheet in the
  active graph. Edit the matched parts together in the inspector.
- **One recalculation for formulas and analyses** (O-4): analyses and fits in auto mode are
  part of the same dependency graph as column formulas, so one change re-runs everything
  downstream (formula → analysis → formula → fit) in order, each step once, and one undo takes
  it all back. Changing a row filter re-runs the analyses and fits of that sheet; renaming an
  input or result column keeps the analysis working; a fit follows an X column from another
  sheet and every dataset of a global fit. A formula that would read the result of an analysis
  of its own column is refused as a circular dependency.
- **Step through frames while one is maximised** (SI-05): with one frame maximised, Next /
  Previous frame (Ctrl+Tab, or the arrows in its title bar beside "2 / 8") show the next
  frame maximised in its place, like slides: graphs in presentation order, then workbooks and
  notes. In split view only the focused tile changes. Esc returns to the canvas with the last
  frame selected and scrolled into view.
- **Column drops that know the target** (SI-08): a column dragged onto a graph's right axis is
  plotted on a right Y axis (a new right-Y layer if there is none), onto the left axis on the
  left Y, onto the top axis it becomes the X of a top-axis layer (if there is one), onto a
  curve its Y error (Shift: X error; the column's role in the sheet stays), onto the legend a
  new entry at the insertion line, and with Shift over the plot area it replaces the Y of the
  selected plot. The label at the pointer says what will happen; each drop is one undo step.
- **Clone with new data** (QOL-13): the same figure for the next sample in one command. Plot ›
  Clone with new data… (also in the graph's right-click menu) copies the active graph onto
  another sheet with the same columns; Data › Clone workbook with new data… (also in the
  project panel's workbook menu) copies a sheet's analyses and every graph that uses it onto
  another sheet or a data file, imported first. Columns are matched by short name, else by
  long name; columns that cannot be matched are listed and nothing changes. Formula columns
  are carried over, analyses run again on the new data (fits refit, starting from the
  original's values), styles and annotations are kept; one undo step. AI clients use the
  tool `clone_with_data`.
- **Formula help** (QOL-33): while you type a column formula in **Set column values**, the
  F(x)= row or as `=…` in a cell, a list proposes functions (with signature and help),
  column short names, `col("Long name")` and, in the dialog, other sheets as
  `[Book]Sheet!col(…)`; ↑/↓ choose, Tab or Enter inserts, Esc closes the list. The dialog
  shows the first 5 rows of the result live and underlines the position of an error in the
  formula, with the message and a caret below.
- **Column roles guessed on import and paste** (SI-12): importing a file or pasting cells as a
  new workbook recognises error columns (a numeric column right after a Y or X named `sd`,
  `err`, `sigma`, `±`, `dB` after `B`, `B_err`, …) and label columns (text), and takes long
  name and units from headers like `Voltage (mV)` or `U [V]`, so the first plot already has
  error bars and axis units. A toast says what was guessed with the button **Undo guesses**
  (one undo step back to first X, rest Y); AI clients find the guesses in the import result.
  Preference **Interaction › Guess column roles** (on by default).
- **A selected plot shows its relatives** (SI-02): its columns are marked in every workbook
  frame (for several selected plots, all of their columns), plots in other graphs that show
  the same Y column get a thin outline in the related colour, and the status bar reads
  "Data: Book1 B vs A · also in Graph3 · results Smooth1" with each name a link (Ctrl/⌘-click
  opens it beside). Whole columns selected in a worksheet show "Plotted in Graph1 (2),
  Graph3". New commands **Go to data** (`plot.go_to_data`, right-click a plot) and **Show
  plots of this column** (`column.show_plots`, right-click a column header); AI clients get
  `used_by` in `get_properties` of a plot or column.
- **Focus one panel** (SI-04): **View › Focus this panel** (`view.focus_layer`, right-click a
  layer, plot or axis, or the button in the top-right corner of a layer under the pointer)
  zooms the page view onto one layer with its axis labels and titles and veils the rest of
  the page; the figure and its export do not change. Page Down/Page Up (**Next panel**,
  **Previous panel**) step through the panels in reading order, Esc or **Show whole page**
  returns to the view before.
- **Rigaku SmartLab `.asc` import** (#12): SmartLab ASCII files (`*KEY = value` header, then
  the intensities, several per line) open like `.ras` files, recognised by their header also
  under other extensions; the positions follow `*START` and `*STEP`, and the target and
  wavelengths go into the sheet's metadata under the same keys as for RAS, so the XRD analyses
  find the wavelength.
- **Multi-block RAS files as one matrix sheet** (#12): a `.ras` or `.asc` file with several
  scan blocks opens the import dialog, which offers one sheet per block or one sheet with the
  common X column and one intensity column per block, named by the changing axis (`χ = 3.5°`),
  ready for a heatmap or a polar map. AI clients choose it with `ras_layout: "matrix"` in
  `import_file` and `preview_import`.
- **File drops show their target.** While files dragged from the system hover over the window,
  the place under the pointer is outlined with what a drop does there: a graph layer ("Import
  and plot in layer 1 of Graph2"), a workbook frame ("Add as new sheet of Book3"; with
  Alt/Option "Append rows to Book3" when the column counts match) or a folder row of the
  explorer ("Import into folder Samples"). These use the remembered import settings without a
  dialog and are one undo step; elsewhere the window imports as before (Shift: like last time).
  AI clients reach the same with `import_file` and `workbook`, `append` or `folder`.
- **Swap panels** (SI-10): Shift-drag a grid panel onto another cell to swap the panels and their insets. Generated
  panel labels stay in reading order. Drag layer rows in the Objects tree or project explorer
  to change drawing order. Each drag is one undo step.
- **Hover previews.** Rest the pointer on a style in Format › Styles, a plot type in the
  toolbar list with a plot selected, or a colour swatch to try it on the active graph.
  Moving away restores the graph. Clicking applies the choice in one undo step.
  Turn previews off under Preferences › Interaction › Hover previews.
- **Styles match plots by kind:** named project styles now match plots by kind within each layer. For example, a scatter
  plot keeps its marker style when a column plot is inserted before it. Repeated plots of
  one kind match in order. Previously saved styles keep their numeric plot positions.
- **Custom axis titles kept:** axis titles from older projects keep their custom text when a column is renamed to that
  text and subsequently renamed again.
- **Preview a graph drop.** Pause over a drop target to see the resulting graph with dashed
  curves and its resulting axis ranges. Move away to dismiss the preview or release to apply it.
- **Repeat spacing and measure gaps.** Duplicate a text, layer or drawn annotation, move the
  copy, then duplicate it again to repeat the spacing. With one graph part selected, hold
  Alt/Option over another to measure the gaps, or over a layer to measure to its four edges.
  Labels use the length unit chosen in Preferences.
- **Linked hover.** Resting the pointer on a curve or legend entry, a worksheet column header,
  or a plot or column row in the project explorer shows, after a short moment, where its data
  come from and where else they are used, in every visible frame: the columns it reads get a
  tinted header, other plots that read one of the same columns get an outline and a tinted
  legend row (also in other graphs, and in graph frames on the canvas that are only looked at),
  and the explorer tints the source sheet, the result sheets made from it and the graphs using
  it; its tooltip says in how many graphs the data are used. Nothing scrolls, opens or is
  selected. Off under Preferences › Interaction › Linked hover.
- **Emphasise selection.** View › Emphasise selection (E, also in the context menu of plots and
  layers) dims the layers of the selected plots and draws those plots on top in their own
  colours; with worksheet rows selected, their points are drawn on top instead of ringed. Esc
  or a click on empty space ends it with the selection; the preference Interaction › Emphasise
  the selection makes it the default. A view only: export, copy as picture and presentation
  view never show it (SI-03).
- **Next-step hints.** After an import, a new graph of one curve, a kept fit or Find peaks, a
  message at the bottom offers the usual next step as buttons (Quick plot, Plot setup, Fit,
  Find peaks, Add result box, Fit all plots of the layer, Multi-peak fit). It fades after 8 s
  unless the pointer rests on it, and "Don't suggest this again" turns one hint off;
  Preferences › Interaction › Next-step hints turns all of them off. AI clients get the same
  commands as `next` in the tool answer (SI-14).

### Changed
- **Fits are recorded like other analyses** (O-3): a fit from the fit dialog, the fit
  workbench or AI clients, and a global fit, now keeps a record (operation `fit`), so it can be
  re-run and changed. When a data cell of the fitted curve changes, the fit runs again by
  itself (recalculation mode auto) and updates its report and curve sheet in place, starting
  from the last fitted values. **Change parameters…** on a fit report reopens the fit workbench
  with the fit's model and fitted values; **Keep** there replaces the fit in place. AI clients
  get the record number in `fit_plot` results and can use `rerun_operation` on fits. Projects
  with fits made before keep working (those fits are not re-run).
- **Undo and redo for everything that changes the project:** every command, gesture, dialog
  and AI tool that changes the project is one undo step with a readable name, checked by an
  audit of 300 commands, 110 tools and 120 gestures. Arranging, tiling and moving frames on the
  canvas, scaling fonts and lines together and restoring deleted hidden documents now undo
  correctly. The history panel names each step and where it came from (window, AI client or
  background job), and undo stays fast with many sheets because unchanged parts of the project
  are shared between steps.
- **Project panel clicks.** A double-click on a workbook, graph or note moves the canvas to its
  frame: its folder is shown, the frame restored, brought to the front, selected and centred
  (zoomed out only if it does not fit), and its border flashes. A triple-click maximises it.
  Both are also commands (Show on canvas, Maximise in its folder) in Window › Frames.
- **Workspace right-click menus from the command registry** (SI-17): the empty canvas and the
  title bar of a frame list the same commands as the menus, with their shortcuts and the reason
  a greyed-out one cannot run. The frame menu adds Maximize frame (new command, also in
  Window › Frames), Presentation view, Show sources here (graphs), Show dependents… (workbooks)
  and, with several frames selected, Align and Distribute; its commands act on all selected
  frames where they can.
- **Sources grouped** (WS-8d). Plot setup and the operation pane list workbooks by where they are: **Here** (in the open
  folder, or shown there), **Used here** (plotted by its graphs), then by folder. The operation
  pane can now switch its input sheet from that list.
- **Results filed with their data:** a result sheet made while a graph folder is open is filed with its data (the input's
  workbook stays in its home folder) and the workbook is shown in the open folder as a
  reference; new graphs stay in the open folder.

### Improved
- **Greyed-out commands say why** (SI-16): the tooltip of a disabled entry in the menus,
  right-click menus, the toolbar and the command palette starts with what is missing ("No plot
  is selected (click a curve).", "Nothing to undo.") above the description.
- **Command palette ranked by context** (SI-15): commands that can run now come first, then
  those of the selected part's right-click menu, of the document in front, the ones run last
  and the frequent ones; commands that cannot run are listed last, greyed out, with the reason.
  Opened without typing, it shows "For this selection" and "Recent" (the last 20 commands are
  remembered in the settings).
- **Hand-filled h, k, l survive a peak-table re-run** (#14): when **XRD peak table** runs
  again (other options, or new data in auto mode), the h, k and l columns typed into the table
  stay with their peaks, matched by the nearest 2θ within the FWHM; new peaks get empty
  indices.
- **Find pole places its label clear of the radial labels** (#15): the callout text points
  away from the disc centre and the label spoke, stays inside the page and never covers the
  χ labels.
- **Undo memory budget:** History applies its memory budget after edits, undo and redo. The History panel and
  MCP show the reachable states and identify a single edit kept above the budget.
- **Shared undo history:** Undo history shares unchanged worksheets, graphs and notes across edits, reducing memory use in projects with many documents.
- **Undo keeps the canvas layout:** Undo and history jumps keep open frames in their current stacking and display state.
  Saving remembers that layout. Returning to the saved edit clears the unsaved indicator.
- **Background results in their folder:** Background results open in the folder where the job started. Undo restores the whole
  result, including its frame placement. Removing the destination discards the pending result.
- **History shows who made each step:** History shows which window, MCP connection or background job made each edit. Filter by
  document to find a step. MCP clients can jump to a state by ID and generation, so a newer
  edit cannot silently change the target.
- **One step for canvas edits:** Undo and redo a canvas move, resize, group drag, cascade, tile, alignment or distribution in
  one step. Graph drags keep their action labels and stay together across pauses. MCP also
  groups compound frame edits, worksheet properties and combined font and line scaling.

### Fixed
- **Notes use the width of their frame:** a note on the canvas now wraps its text at the
  frame's width and is scaled so that all of it still fits, instead of a narrow column in the
  middle of a wide frame. Short notes grow up to three times the normal text size.
- **Security updates of file readers:** the ZIP library (used for Excel, ODS, PowerPoint/Word
  export and project files) is updated to 9.9, the spreadsheet reader calamine to 0.39 and
  Parquet/Arrow to 60.2, which fixes published advisories about crafted or damaged files
  (crashes, memory exhaustion, unchecked encrypted entries). A sheet larger than the reader's
  cell limit is now refused with a clear message instead of exhausting memory.

### Development
- A visual regression gallery checks 50 exported figures for changes to plot styling and layout
  (`NOVAPLOT_UPDATE_GALLERY=1 cargo test -p novaplot-plot --test gallery` renews the references).
- The window tests no longer depend on when a preview of the operation pane arrives, and the
  full test suite runs faster (the slowest tests spread their work or skip needless work).
- Every push checks the licences, security advisories and sources of all dependencies
  (`cargo deny`, policy in `deny.toml`).

## 0.0.5 (2026-12-04)

Highlights: X-ray diffraction end to end (native Rigaku SmartLab `.ras` import, Analysis › Diffraction with peak tables, Kα2 stripping, Scherrer/Williamson–Hall, lattice and strain, rocking curves, reference lines, a series table and a d/q top axis, and pole figures as polar maps), direct `.mat` import with a variable picker, projects that move between machines without silent loss, files opened from Finder, notes and graphs that fit their canvas frames, and fixes for auto ranges, log₂ ticks and panel gaps.

### New
- **Analysis › Diffraction** (#14): X-ray diffraction as recorded operations, also for AI
  clients (`run_operation`): **XRD peak table** (Kα2 stripped, each peak fitted with a
  pseudo-Voigt or read from the data, automatically or in 2θ windows; 2θ, FWHM, integral
  breadth, area, height, η, d and the nearest reference line per scan and peak), **Strip Kα2**,
  **Crystallite size and strain** (Scherrer with Caglioti or standard instrument correction,
  Williamson–Hall and size–strain plot), **Lattice parameters** (c and a with strain against
  AlN, GaN or custom values), **Rocking curve** (FWHM in arcsec, tilt, screw or edge
  dislocation density), **Reference lines** (sticks of a line list on the graph of the scan)
  and **Sample series table** (c, strain, size, FWHM, rocking width, tilt and area per sample,
  the sample from the sheet name such as "2 µm" or a metadata key). The wavelength comes from
  the file (RAS, XRDML), an anode or a number; changing it in a peak table updates the results
  that read it.
- **d-spacing / q axis** (#14): a bottom or top axis of a 2θ scan can label its ticks with d
  (Å) or q (Å⁻¹) (axis option Show as, with the wavelength); the ticks fall on round values
  and follow zoom and pan. **Add d-spacing top axis** (Analysis › Diffraction) sets it up
  with the wavelength of the scan.
- **Rigaku SmartLab `.ras` import:** `.ras` (RAS_RAW) X-ray diffraction files (and files
  whose first non-empty line is `*RAS_DATA_START`) import natively with one table per scan
  block, scan axis, intensity and attenuator (when not all 1), units, wavelengths and scan
  metadata, including through MCP `preview_import` and `import_file` (#12).
- **Polar map / pole figure:** a new plot type draws an intensity map I(χ, φ) (X = φ, Y = χ,
  Z = intensity on a regular grid) in a polar layer as coloured annular sectors with a colour
  bar and optional contour lines, with linear, stereographic (Wulff) or equal-area (Schmidt)
  radial projection (settings under Pole figure; `kind: "polar_map"` in MCP). **Find pole**
  (Plot menu, plot context menu) reports χ, φ and intensity of the maximum and the
  intensity-weighted centre and marks the maximum with a callout (#15).
- **Frames fit their contents** (#18): a note frame on the canvas shows the whole note,
  scaled to the frame (a larger frame shows larger text; links stay clickable; when the text
  is very small, the tooltip says to double-click or maximise to read). Clicking into it
  edits at the normal size; maximised or in a tab it reads at the normal size and scrolls. A
  graph frame always shows the whole page fitted and centred, also after resizing; zoom and
  pan belong to the maximised view and the tab, each of which keeps its last zoom and pan
  when it is opened again.
- **MAT-file import with a choice of variables:** opening or dropping a `.mat` file shows
  its variables (class, size, first values) in the Import dialog without reading their
  data; tick the ones to import. Vectors and matrices of equal length go into one sheet
  each (largest first), with an X column found by name (`t`, `time`, `freq`, `x`,
  `wavelength`, `2theta`, …) or made from a sample rate (`fs`) or interval (`dt`) scalar,
  which can be changed per sheet; scalars and strings become sheet metadata (or one-row
  columns), structs are flattened (`a.b.c`, struct arrays one sheet per element) and small
  sparse matrices are read. MCP `preview_import` lists the variables and sheets of a
  MAT-file, `import_file` takes `variables`, `x` and `scalars_as_columns`. Before, all
  variables went into one sheet with the first column as X.
- **arPLS baseline** for the peak steps (Analysis › Peaks, `run_peaks` option `baseline:
  arpls`): asymmetrically reweighted penalized least squares follows the middle of the noise
  and stays flat under broad peaks, where ALS sits below the noise and rises under wide peaks,
  which made heights and widths come out several per cent too small (#7). Its λ is given per
  1000 points.
- **Legend placed away from the data:** the new legend position *Best* (the default for new
  graphs) puts the legend in the inside corner that covers the fewest data points, so it no
  longer hides violins, points or peaks (#8).
- **MCP `export_graph` with `return_image`:** AI clients get a graph back as a PNG image in
  the reply, without writing a file and without a visible window (unlike `screenshot`).
- **MCP `create_report`:** AI clients can write a bug report, feature request or question
  (the same bundle as Help › Report a bug) without the dialog; the report notes that an AI
  client wrote it (#9).
- **Tile history:** maximising another frame while frames are maximised shows it alone;
  Restore or Close on it brings back the frames maximised before (as they were, the same
  one focused) instead of going straight to the canvas. Esc or Minimise on a tile goes back
  to the canvas.
- **Keep first column in view when scrolling right:** scrolling a worksheet to the right keeps
  the row-number column and the first shown column fixed at the left (controlled by the new
  preference **Keep first column in view**, on by default; a sheet's own *Frozen columns*
  setting still adds more).
- **AI access to more worksheet gestures:** new MCP tools `insert_columns` (Insert rows or
  columns with whole columns selected) and `continue_cells` (drag the fill handle to continue a
  series; Fill down); `select_rows` with `new_sheet` copies the selected rows into a new sheet;
  `run_command rows.mask` / `rows.unmask` run without the window. Every MCP tool parameter now
  has a description, and every changing tool says whether it is one undo step.

### Fixed
- **Automatic axis ranges count only drawn points:** a row with a Y value but no X value (or
  one not valid on a log axis) is not drawn and no longer widens the Y range, and likewise for
  X (#16).
- **Log₂ axes tick every power of two:** data from 2 to 16 gets ticks at 2, 4, 8 and 16 also
  in small panels; only long ranges are thinned out (#17).
- **Panel grids without shared axes:** Arrange panels leaves gaps wide enough for the tick
  labels and titles of each panel's own axes, so the right column's Y axis no longer runs into
  the left panels (#17).
- **Projects between computers:** opening a project that holds settings this Novaplot version
  does not know (saved by a newer one) now warns which ones, since saving would drop them, and
  **Check project** lists them; a file from a newer Novaplot says so. Windows line ends in note
  texts, column formulas and fit-function formulas become plain line ends on load. The source
  path of an imported sheet written on another system (`C:\…`) is kept as information; a
  missing source file is reported as not available (a copy next to the project is found).
- **Opening files from Finder (macOS):** a double-click on a `.novaplot` file, Open With, a
  drop on the Dock icon and files from AirDrop or Mail now open, both at launch and while
  Novaplot runs, instead of the alert that Novaplot cannot open files in this format. Projects
  open where *Open projects in* says; data files go to the import dialog (#21).
- **Kaplan–Meier:** the confidence interval of the median survival time had its limits
  swapped (the "lower" limit was above the median); now lower ≤ median ≤ upper, as in R.
- **ARIMA:** a fit on the edge of the stationary/invertible region (a coefficient near ±1, or
  AR and MA terms cancelling) is reported as such instead of "No coefficient is
  significant", since its standard errors and tests are not available.
- **Time series over dates:** decomposition, smoothing and ARIMA results keep date/time
  columns, so their graphs show dates instead of seconds since 1970; forecast tables list
  readable times. The data panel of a decomposition is titled "Data", so long series names no
  longer run into the next panel.
- **PCA biplot:** the loadings are scaled per axis and the axis ranges include them, so no
  arrow leaves the plot; each variable's name sits at its arrow tip and names no longer
  overlap.
- `filter_rows`: `case_sensitive` (default false) and `inclusive` (default true) may be left
  out, as the documentation showed.
- A Y axis shared by quantities in different units lists their names ("Temperatur, Druck")
  instead of claiming the first one's unit; date axes over about a month get two-week ticks
  instead of only two monthly ones.
- Surface, contour and 3D plots are named after their Z column in the legend; frequencies
  over a date/time axis are in Hz instead of "1/sample"; MCP shows date/time cells as dates
  in import previews and sheet data; a second import of a file with the same name is named
  `name2` instead of a generic `Book1`.
- Surface, contour, heatmap and 3D plots made from a Z-designated column given as Y now plot
  it as Z over the Y column to its left instead of drawing nothing; 3D scatter plots find
  their Z column like the grid kinds; `create_graph` and `add_plot` warn about a Z plot
  without a Z column (#3).
- The residual contour graph of a surface fit of scattered data interpolates the residuals
  onto a grid first, so it can be drawn (#4).
- `fit_plot` with `keep` no longer needs `function`; the kept row's model is used (#5).
- `fit_plot` also returns `residual_sd`, √(RSS/dof) in the units of Y, next to `rmse`
  (Root-MSE, √(reduced χ²), which has no units for a weighted fit) (#6).
- Maximising a frame (Maximise button, double-click, context menu) always maximises that
  frame: frames left selected by earlier maximised frames no longer get maximised with it.
- **MCP `set_column_info`:** changing several header rows at once is one undo step (it was one
  per row).
- **Pole figures (polar map):**
  - The Find pole callout points at the pole; annotations in data coordinates on polar
    layers now follow the polar mapping (they were placed as on an X/Y layer).
  - The χ = 0 scan is drawn as one centre value (its mean over φ), so contour lines no longer
    all run into the centre when the pole scan varies with φ.
  - Radial labels show χ with °, on a light halo so they stay readable over the map.
  - A new polar map is left out of the legend; its colour bar explains the colours.
- **AI access after an update:** the MCP bridge (`novaplot --mcp-attach`) now offers the tools of
  the Novaplot window it is attached to, not the ones compiled into the bridge, and tells the AI
  client when they change (`tools/list_changed`). AI clients keep a bridge running for days;
  before, new tools and options of an updated Novaplot (such as the polar map plot type) were
  refused until the client was restarted.

### Changed
- **Help texts and guide:** clearer tooltips and help for many settings and commands (what they act on, units, when they apply, one undo step), and new guide pages for X-ray diffraction, pole figures with Find pole, Rigaku `.ras` and MATLAB `.mat` import, and the project check.

## 0.0.4 (2026-11-30)

Highlights: a maximised split view on the canvas (several documents side by side, oriented as
their frames lie), units and unit conversion including currencies, durations such as
`00:00:10` read as seconds so time columns can be fitted, import of delimited text with any
file extension (#1), and one selection shared by the canvas, the project panel and the order
panel, with the data workbooks of a selected graph marked in a second colour.

### New
- **Canvas selection everywhere:** frames selected on the canvas are selected in the project
  panel and in the canvas inspector's lists too, and a click on a workbook or note frame now
  selects it. For a selected graph, the workbooks whose data it plots are highlighted in a
  second colour (not the accent) in the project panel, the inspector's list, the minimap and
  as an outline of their frames; their tooltip names the graph.
- **Multi-selection in the panels:** Shift-click on a workbook, graph or note in the project
  panel or in the canvas inspector's lists adds its frame to the selection or takes it out,
  as on the canvas; a plain click selects one alone. It is the same selection as on the
  canvas, so maximising, aligning and distributing act on frames selected in the panels, and
  a double-click on one of several rows selected in the canvas inspector maximises all of them.
- **Maximised split view:** several frames of a folder can be maximised at once; they share
  the view side by side or stacked, as they lie on the canvas. Select frames and double-click
  one of them (or click its Maximise button) to maximise all. Restore or minimise one tile and
  the others fill the space; **Esc** restores all of them (not while a cell is being edited).
  Opening a document from the project panel while frames are maximised shows it in place of
  the focused tile; with Ctrl/⌘ held, or with *Open beside* in its right-click menu, it is
  added as another tile. Notes have Ctrl/⌘ + double-click and *Open beside* too. A document
  created or opened otherwise while frames are maximised (New workbook, New graph, a plot into
  a new graph, an import) joins them as a tile.
- **File › Open** has an *All files* filter, so data files with any extension (such as
  `.log`) can be picked.
- A **double-click anywhere on a frame** maximises it, on its contents as on its title bar,
  for workbooks and notes as for graphs. Inside a maximised frame a double-click edits as
  before.
- **Unit conversion:** *Data › Number format…* (and the new *Data › Convert units…*) has a
  **Unit** section: it shows the columns' unit and what it measures, and converts the values
  to another unit typed into *Convert to* or picked from the common ones (s, min, h, d; °C, K,
  °F; mV, kPa, eV, …; EUR, USD, €, $, …), with a preview, as one undo step; the unit changes
  with them. Currencies use the new preference **Currency rates** (approximate built-in rates
  of the date shown; *Edit rates…* opens the preferences to enter current ones). A date/time
  column offers **Elapsed time (s)**: the seconds since its first time, ready for fitting. AI
  clients do the same with the MCP tool `convert_units`.
- Typing a duration such as `00:01:30`, `1:30.5` or `2h 30min` into a number cell enters its
  seconds (90). Columns of durations written as text in spreadsheets or pasted tables become
  seconds with unit s shown as h:mm:ss, as in CSV files.

### Fixed
- **Worksheet column widths change only from the header:** dragging or double-clicking a column
  border to resize or fit a column now happens only in the column header; clicking near a
  column line in the body always selects a cell.
- **Workspace overview highlights selected and focused frames:** the minimap draws the selected
  frames and the focused frame above the others with a highlighted fill and an accent outline.
- **Clicking between worksheet rows selects the nearer cell:** clicks, right-clicks
  and range drags on the spacing between cells (including frozen panes) select or extend to the
  adjacent cell instead of hitting nothing.
- A workbook maximised while the canvas was zoomed out took no clicks or scrolling until the
  canvas was zoomed once.
- While frames are maximised, a normal frame is no longer drawn over them (a document
  opened by other means than the project panel was, and the maximised workbooks below it took
  no clicks while the canvas was zoomed out).

### Improved
- **Import: text files with any extension** (`.log`, `.out`, `.prn`, no extension, a
  numbered file that is not an OPUS spectrum) are imported when their content is delimited
  text, with the import dialog and its preview as for `.csv`; the workbook's metadata says
  `format: delimited text (detected from content)`. Parquet, Arrow, HDF5 and workbook files
  are recognised by their content too. Only files that are neither are refused (#1).
- **Import: durations become numbers.** Columns of durations (`00:00:10`, `1:02:03.5`,
  `PT1H2M`, `1.5 h`) and of times of day without a date (`12:30:00`, before: text) are
  imported as seconds with units `s`, so they can be plotted and fitted; the new import type
  `duration` forces this. Converting a text column to numbers reads durations as seconds too.
- **Duration number format**: the column format "Duration (h:mm:ss)" shows seconds as
  `h:mm:ss` (`26:03:04.5`, digits = fraction digits); imported durations use it.

## 0.0.3 (2026-11-29)

Highlights: several windows on one project (split view, torn-out documents, presentation on
a second screen), a clearer project explorer, a workspace canvas that arranges (snapping,
zoom up to 400 %, a canvas inspector) while a maximised frame edits, a version label with
update check, and AI clients that reach everything the window offers.

### New
- **Several windows on one project:** the new **Window** menu opens a second window on the
  same project. *New window* shows the canvas of the shown folder with its own pan and zoom
  (put it on another screen); *Move to new window* shows the workbook, graph or note in front
  alone, filling the window. Every window has its menu bar, a compact toolbar and a status
  line; an edit in one window is seen in all, and the selection and the undo history are one.
  A window that gets the focus makes its front document the active one. *Next window*
  (`` Ctrl/⌘+` ``, `Ctrl+F6`), *Minimize* (`Ctrl/⌘+M`) and *Close window* (`Ctrl/⌘+Shift+W`; it
  closes only the view, the main window closes the project) complete the menu, followed by
  the list of windows. The frame commands (Close frame, Cascade frames, …) are in
  Window › Frames; in a window that shows one document they are greyed out.
- **Tear out and dock back:** drag a frame's title bar beyond the edge of the window and the
  document opens in a window of its own at the pointer; its frame on the canvas shows
  "Shown in window N" (click to bring that window to the front). *Window › Dock back* (or the
  button in the frame) closes that window and shows the document on its canvas again, where
  it was. Dropping a frame on another canvas window moves the document to that window's
  folder (Alt/Option: shows it there too, as a linked copy). Where the system reports no
  window positions (Wayland), use *Move to new window* in the frame's right-click menu.
- **Split view and panels per window:** **View › Split view** shows two workspace canvases
  side by side in one window, each with its own folder, pan and zoom; the one clicked last is
  active (the explorer shows its folder). Choose it again, or close the second canvas, to go
  back to one. *View › Project panel* and *View › Inspector* act on the window they are used
  in, so a second canvas window can show its own explorer and inspector (each with its own
  width). Every inspector shows the front document of the window that has the focus.
- **Presentation in its own window:** **View › Present in new window** opens a borderless
  full-screen presentation window (for a projector or second monitor) while the main window
  stays open and editable, so edits appear live on the projector. Page Up/Down and the arrow
  keys step through graphs when the presentation window has the focus, `Esc` (or `F5`) closes
  it, and its position on the screen is remembered across sessions.
- **Windows remembered per project:** canvas and document windows (their folder or document,
  position, size and full-screen state) are remembered per project file for the last 20
  projects and reopened when that project opens again; windows whose monitor is no longer
  connected move back onto the main window's screen. View › Reset layout closes all secondary
  windows and forgets them for that project.
- **Clearer project explorer:** folders and documents are one tree, like a file manager:
  the project is the root (briefcase icon, the word "project"), under it its folders and
  under each folder the documents filed or linked there, with indent guides. A line under
  the search field names the folder on the canvas ("Canvas: Demo › Figures", a click on a
  part shows that folder); that folder has an open icon, a bold name and an accent bar.
  Every row has the icon of its kind: workbook, sheet (also for a workbook with one sheet),
  graph, layer, plot (the icon of its plot type), note; tooltips start with the kind
  ("Plot: Measured"). The header has a New menu (workbook, graph, note, folder, import) and a
  ⋯ menu with the types shown, the details (size by default: "3 plots"; a narrow row
  shortens the name with "…" before it drops a detail), the sort order (by type, then name),
  "Show plots and sheets", the list "All workbooks" (formerly "All data") and "Collapse all
  folders". The search keeps the tree's folders, also finds plots and folders, marks the
  matching text and counts the results. Arrow keys, Home, End and Enter move through the
  tree; F2 renames and Delete deletes an empty folder. Documents not on the canvas of the
  shown folder are dimmed and say "not on canvas"; a click shows them there. New command
  File › New › New folder. A graph that uses data from another folder shows the provenance
  badge instead of the link icon, and none when that workbook is linked into its folder.
- **Move folders by drag and drop:** drag a folder in the project explorer onto another folder
  to move it there with everything in it, or onto the project to move it to the top level
  (one undo step). A folder cannot be dropped into itself or onto a name that is taken there.
- **Snapping frames on the workspace:** a frame that is moved or resized snaps to the edges and
  centres of the other frames, to the arranging gap next to them, and when resized to their
  width or height; thin lines show what it snapped to. Hold Alt/Option to place it freely, or
  switch it off with the preference "Snap frames".
- **Canvas zoom above 100 %:** pinch or Ctrl/⌘+wheel zooms the workspace in up to 400 % for a
  quick look at details; a zoom step across 100 % stops there. Graphs and worksheets are drawn
  larger and sharp (not a scaled picture) and stay interactive, and zooming does not lag; the
  graph's own page zoom and the sheet's own text size do not change. Zoom to fit and Zoom to
  selection still fit at most 100 %.
- **Zoomed-out frames show their name:** when the canvas is zoomed out so far that its text
  would be unreadable, a workbook frame shows its name (with `"rows × columns"` below when it
  fits) and a note its name; graphs keep their picture. The switch depends on the frame's
  size on screen too: a large frame keeps its cells or text down to about 40 % zoom, a
  default one switches at about 58 %.
- **Canvas inspector:** on the canvas the inspector is narrower and shows the canvas as one
  object: what is on it and the **presentation order** of its graphs. Type a number for a
  graph, move it with the up and down buttons, or click *Automatic order* to go back to the
  reading order of the frames (each one undo step). Click a row to bring its frame up,
  double-click to edit it. A maximised frame or a document window shows the full inspector.
- **Version and updates:** the version is shown at the top right of the window. Novaplot looks
  once a day at start whether a newer version is available (Preferences › Check for updates;
  it reads a small public file with the newest version number and sends nothing else); a
  newer version turns the label into a highlighted link to its download page. Help › Check
  for updates, a click on the version or the About dialog look at once.
- **AI access to everything the window offers:** a test now fails for any command an AI
  client cannot reach. New and extended MCP tools:
  - windows: `list_windows` (also in `get_overview`); `window` opens canvas, document and
    presentation windows, focuses, moves, resizes, closes and docks them back, and `show`
    shows a folder or brings a document to the front; many tools take a `window` argument;
  - `folders` makes, renames, moves and deletes folders and sets the presentation order;
  - `document` handles notes like workbooks and graphs (rename, duplicate, delete, file, link,
    unlink), takes a document id (`doc`) and shows a graph's sources in a folder
    (`show_sources`);
  - `arrange_frames` cascades, tiles, arranges by type, aligns, distributes, shows all and
    closes several frames; `move_frame` can bring a frame to the front (`raise`);
  - `fit_workbench` reads and edits the table of fits (remove, show, duplicate rows, exclude
    points, start values, copy parameters as text, TSV or LaTeX, refit a kept fit, close);
  - `import_file` with `like_last_time` and `remember`; `import_filters` lists, saves and
    deletes the named import filters;
  - `select` takes a `workbook` and its `columns`, and `run_command` / `list_commands` take a
    `context` (graph parts, workbook, columns, rows, document, folder) set before the command
    runs, so every command that acts on a selection can be driven;
  - `get_messages` reads the Messages log; `copy_objects` copies texts, annotations and plots
    between graphs without the clipboard; `set_properties` with `"reset": true` restores a
    built-in value; `graph.fit_layers` runs without the window;
  - `templates` lists, saves and starts from project templates; `set_preferences` changes
    keyboard shortcuts (with the conflict check) and `get_preferences` lists them.

### Improved
- **The canvas arranges, a maximised frame edits:** graphs on the canvas can no longer be
  edited by accident: a click selects and brings up the frame, a double-click maximises it
  for editing (axes, curves, labels, tools), and restoring it clears the selected parts.
  Workbooks and notes stay editable in their frames. A maximised frame has no close button;
  it is restored or minimised from its title bar.
- **No accidental zoom on the canvas:** the wheel, two-finger scroll, pinch and `Ctrl/⌘`+wheel
  over a graph frame pan or zoom the canvas; the graph's page view no longer zooms or pans
  from them, not even for a moment (the zoom commands and tools still do, and so do these
  gestures in a maximised graph). Over a workbook or note frame the wheel scrolls its contents
  only after you clicked into it (or selected its frame).
- **A click on the empty canvas deselects everything:** the selected frames, the frame last
  clicked into, the selected graph parts and the selected worksheet rows.
- **Closing a frame can be undone:** closing a workbook, graph or note on the canvas (close
  button, `Ctrl/⌘+W`, "Close other frames") is one undo step, and `Ctrl/⌘+Z` brings the
  frame back where it was, maximised or minimised as before. With several frames selected,
  the close button closes all of them as one step. "Show all in folder" is one step too.
  Moving, resizing and raising frames still do not fill the undo history.
- **Frames, not windows:** documents on the workspace canvas are called *frames* in every
  menu, tooltip, message and undo step ("Close frame", "Cascade frames", "Next frame");
  *window* now means only a window of the system. Commands and shortcuts are unchanged.
- **Many windows stay fast:** four canvas windows with ten frames each redraw from cached
  graph rasters within the 16 ms frame budget; opening more than eight windows on one project
  shows a warning (with no hard limit).

### Fixed
- **Maximise acts on the clicked frame only:** clicking the maximise (or another title-bar)
  button of a frame while another frame was in front or selected could maximise that other
  frame instead.
- **Workbook inner margin:** workbook frames now have the same inner margin as other panes on
  all sides (including the sheet tabs and the row-number column).
- **Link badge in the project explorer:** a graph that uses data from another folder keeps
  its link badge inside the project panel's width and truncates long names with "…", so the
  panel no longer widens by itself or grows back after being dragged narrower.

## 0.0.2 (2026-11-21)

### New
- **Workspace guide and worked example:** the in-app guide (`Help → Analysis guide`,
  `Shift+F1`) and PDF guide now include a **Workspace** chapter covering the canvas
  workspace (frames, panning, zooming, selection, arrangement, minimap), the project
  explorer (folders, optional columns, presentation order), notes (Markdown and
  `[[Document name]]` links) and linked copies across folders (badge design, unlink,
  delete), with an **Open example** project (`Data` and `Report` folders, workbook
  `Calibration` linked into `Report`, two graphs and two notes).
- **Damaged projects open in part:** a project file with damaged parts opens with everything
  that can still be read; a warning lists what was lost (a workbook, graph, note or other
  part, or the values of a column, which stays in place empty).
- **Robust import of damaged files:** truncated or corrupted data files, wrong encodings and
  impossible sizes give an error message instead of a crash; workbooks that would inflate to
  more than 1 GB (decompression bombs) are refused.
- **Worksheet polish:**
  - **Sparkline row:** a compact line plot of each numeric column sits right below `F(x)=`
    (with masked and filtered rows skipped, column statistics on hover, and staying fixed
    when panes are frozen).
  - **Filter-aware editing:** copying (values or with headers), cutting, clearing, deleting
    rows, Fill down, dragging the fill handle, Paste into a selection and Fill columns all
    skip rows hidden by active filters, leaving them untouched.
  - **Frozen panes and context menus:** range drags can now start or end in frozen cells;
    all three worksheet right-click menus (column header, row header and cell) come from
    the command registry, with **Sort worksheet by this column** in the header menu.
- **Linked copies across folders:** a workbook, graph or note keeps one home folder and can
  be shown in other folders too, as the same document with its own window there (editing it
  anywhere changes it everywhere). View › Linked copies › Show in folder… (also in the
  right-click menus of windows and project panel rows, and by Alt/Option-dragging a row onto a
  folder) places a linked copy; Remove from this folder, Unlink (makes it an independent
  copy) and Go to home folder act on one. Linked copies carry a link mark in their title bar
  and project panel row, with their home folder in the tooltip. A graph that uses data from
  a workbook in another folder shows a link badge; its menu places a linked copy of the
  workbook here or goes to the workbook. Deleting a document that is shown in other folders
  names them and offers Unlink the others or Delete everywhere. AI clients use the `document`
  actions `show_in_folder`, `remove_from_folder` and `unlink`, `delete` with `unlink_others`,
  and `move_frame` with `folder`; `get_overview` lists the references per document and per
  folder. Renaming or deleting a folder takes its references along; a folder with only
  references counts as empty. Project files are format 6 (older files open unchanged).
- **All data and dependents:** the entry "All data" at the top of the explorer's folder tree
  lists every workbook of the project with the folder it is filed in; a click opens it in its
  folder. View › Data flow › Show dependents lists the graphs and result sheets that use the
  active workbook, in every folder (a click opens one); Show sources here shows the workbooks
  the active graph plots in the folder shown, as linked copies beside it (one undo step). AI
  clients get `sources` of a graph and `dependents` of a sheet from `get_properties`.
- **Workspace overview:** a minimap in the bottom right corner of the workspace (while no
  window is maximised) shows every window of the folder as a rectangle in the colour of its type and the visible part as a
  frame; click or drag on it to move the view (View › Windows › Minimap, or the preference
  Minimap, switches it). View › Windows › Zoom to selection fits the selected windows, or the
  one in front. Below 50 % windows show a thumbnail instead of their live contents: the graph
  page as a picture, the first rows of a workbook, the first lines of a note.
- **Complete, labelled toolbar:** a worksheet in front shows an Export sheet button next to
  Import (a graph shows Export graph and Fit). With the preference Labels under toolbar
  icons every button, drop-downs included, shows its name centred under the icon. In a
  narrow window (1000 px) the toolbar wraps into a second row instead of cutting off
  buttons; a drop-down button and its arrow (the plot type among them) always stay together.
- **Fit workbench suggestions:** with Auto fit on, the suggested model is fitted as soon as
  the ranking arrives, and Auto fit stays on when the workbench is opened again. Models that
  are the same curve in another form (Gauss and Gauss (amplitude); Exponential decay 1,
  Exponential and Asymptotic1) are suggested only once. The new preference Suggest user
  functions ranks the project's user fit functions too.
- **Parameter units from the model:** the units of fit parameters in reports, result boxes
  and copied tables come from each library function's definition instead of being guessed
  from the parameter names: the area of a Gauss peak is in Y·X but the amplitude of its
  amplitude form in Y, a rate in 1/X, the slope of a line in Y/X, the coefficients of a
  polynomial in Y/Xⁿ.
- **Explorer columns to choose:** the project explorer lists only the document names; the
  ⋯ button above the list, or a right-click on its header row, shows Type, Size, Comment and
  Order columns and sorts the list (Sort by). The choice is kept as the preference
  Explorer columns.
- **Presentation order:** a graph's new property Presentation order sets its place in the
  presentation of its folder. Graphs without one follow the reading order of their windows
  (top to bottom, then left to right). Presentation view steps through the graphs of the
  folder shown in this order, and Export all graphs numbers its files in it.
- **Panning the workspace no longer stops at windows:** a two-finger scroll that started on
  the empty workspace keeps panning while the pointer crosses windows, until you pause for a
  moment. Over a window that is not in front, scrolling, pinching and Ctrl/⌘+wheel pan and
  zoom the workspace; only the window in front scrolls its own contents. Middle-drag and
  Space+drag pan everywhere, also over windows, without moving or touching them.
- **Window arrangement:** View › Windows has Tile horizontally, Tile vertically, Arrange by
  type (workbooks in a column, graphs in a grid beside them), Show all in folder (brings back
  closed windows) and a list of the folder's windows; a click brings one to the front. New
  preferences (Workspace): open new windows maximised, and the width and height of new frames.
- **Several windows selected:** drag a box on the empty workspace to select windows (Shift
  adds, Shift+click on a title bar adds or removes one); dragging the title bar of one moves
  them all. Align windows left or top and distribute them horizontally or vertically (View ›
  Windows, or the workspace's context menu); Esc or a click on the empty workspace ends the
  selection.
- **Notes:** a third kind of document besides workbooks and graphs. File › New › New note,
  or right-click the empty workspace, makes a note in the folder shown. A note is a window
  like the others; its text uses simple Markdown (`# heading`, `- list`, `**bold**`) and
  `[[Document name]]` links that open the workbook, graph or note of that name. Click the
  note to write, Esc or a click outside to finish (one undo step). Notes are listed in the
  project explorer (type "Note"), saved with the project (older files open unchanged) and
  reachable by AI clients (`create_note`, `set_note_text`, notes in `get_overview`).
- **Workspace instead of document tabs:** workbooks and graphs are windows (frames) on a
  workspace, one per project folder. Drag a title bar to move a window or drag its edges
  and corners to resize it. Click a window to bring it to the front. Double-click its title
  bar to maximise or restore it. The buttons on the title bar
  minimise (a title bar in a row along the bottom), maximise and close it (the document stays
  in the project; open it again from the project panel). The workspace pans with the middle
  mouse button, Space+drag or two-finger scroll over its empty part and zooms with
  Ctrl/⌘+wheel or a pinch (30 %–100 %); at 100 % the windows work as before, below a click
  brings a window to the front and a drag moves it. Double-click the empty workspace for a
  new workbook. The layout is saved with the project (older projects open with their windows
  placed side by side); undo and redo of edits keep the windows where they are.
- **Windows menu** (View › Windows): Close window (Ctrl/⌘+W), Close other windows, Next and
  Previous window (Ctrl+Tab, Ctrl+Shift+Tab), Rename window…, Duplicate window, Zoom to fit
  all windows, Workspace at 100 %, Cascade windows and Tile windows. Split right and Split
  down are gone with the tabs. Help, Preferences, Start and the fit workbench still open as
  tabs beside the workspace.
- **AI access:** `get_overview` lists the window frame of every document; the new tool
  `move_frame` moves, resizes, minimises, maximises or closes a document's window.
- **Project explorer:** the project panel shows the project's folders as a tree and below it
  the workbooks, graphs and notes of the folder clicked, in one list (with optional Type,
  Size, Comment and Order columns). A click on a column header sorts by it (again: reversed),
  All / Workbooks / Graphs filter by type; the search looks through all folders and adds a
  folder column. A click selects a document, a double-click opens it, F2 renames it; drag it
  onto a folder to move it there. Right-click a folder to make a folder in it, rename it or
  delete it (only when empty); all as undo steps. Folders are saved with the project, even
  empty ones.
- **New documents in the shown folder:** a workbook or graph made while a subfolder is shown
  (New workbook, New graph, importing files, pasting cells as a new workbook, duplicating a
  document) is filed in that folder and opens its window on that folder's workspace.
- **Quality charts in the operation pane:** Statistics › Quality › Control chart… and Process
  capability… open the operation pane like the other analyses (chart or analysis, columns or
  indexed data, options, a preview of the limits or indices) instead of their own dialog.
  The centre line, the control limits and the LSL, target and USL lines of their graphs are
  drawn from the data sheet, so Change parameters… on the report (another subgroup size,
  other specification limits) moves them in the same graph; the axes follow too.

## 0.0.1 (2026-11-19)

### New
- **Projects in a new window:** opening a project while another one is open asks where:
  New window (the open project stays, for looking at both side by side), or here instead
  of it, saving or discarding its unsaved changes in the same dialog. "Don't ask again"
  keeps the choice in the new preference Open project (Files: Ask, In this window, In a new
  window). File › Open in new window… (Ctrl/⌘+Shift+O) does it directly. A project that is
  untouched (the start or demo project) is replaced without asking.
- **Operation pane:** the preview of an analysis that makes a new sheet (FFT, PSD, …) shows
  its result over its X (the spectrum over frequency) instead of its first column; a statistics
  test opened without a selection takes as many data columns as it compares (not the X column).
- **Signal analyses in the side pane:** every entry of Analysis › Signal and Time–frequency (FFT spectrum, power spectral density, filters, correlation, the new Convolution…, SNR and THD, spectrogram, wavelets, envelope, Lomb–Scargle) opens beside the sheet with a live preview, remembers its options and keeps errors in the pane; Change parameters… on a spectrum or filtered column replaces it in place. Window, Detrend, Normalisation, Band, IIR family and the other fixed lists are drop-downs with readable names ("Hann", "Blackman–Harris", "Linear"), also in the "Made by" box. Correlation and convolution pick the second signal under the signal; a missing second signal, or the X column as second signal, is reported in the pane. A window that is not in the list (a user-defined window) is refused with the list of windows.
- **Statistics in the side pane:** the hypothesis tests, ANOVA, nonparametric, correlation, distribution, multivariate, ROC and survival analyses and the time series analyses of the Statistics menu open in the pane beside the sheet instead of a dialog, on the selected columns (a value column with a text group column is taken as indexed data) or the curve in front. Pick the test, the data layout (columns or indexed) and the options there; the preview shows the statistic, p and the conclusion as you change them, and the main button writes the report (and its graphs) as before and shows it in View › Results. The control charts and capability analysis keep their dialog for now.
- **Inspector for worksheets:** with a worksheet in front, the inspector shows the column at
  the cursor (long name, units, comments, designation and its number format, width, hidden) and
  the sheet (frozen rows and columns, filter), all editable there. A column made by an analysis,
  and a curve drawn from one, shows "Made by …" with the input and the settings, Change
  parameters…, Run again and when it is recalculated (automatic, manual, frozen); a fitted
  curve shows its model and parameters with Refit with other settings…. AI clients address a
  column as `column:B` and its display as `column:B/display`, and read the origin as `made_by`.
- **Statistical tests are recorded:** the hypothesis tests, ANOVA, nonparametric, correlation, normality, outlier and cross-tabulation tests and the multivariate, ROC and survival analyses of the Statistics menu now use only the rows that count (a row filter changes the result, as masking does), recalculate their report (and data sheet and cluster column) when the data change, show the report in View › Results, and Analysis › Change parameters… on the report sheet runs them again in place with other options. AI clients find them as `stats.<test>` in `list_operations`.
- **Time–frequency analyses use the rows that count:** the spectrogram, wavelet transform, wavelet denoising, envelope (Hilbert) and Lomb–Scargle periodogram leave out rows hidden by the row filter or masked (the remaining rows must still be evenly spaced; new columns stay empty on the left-out rows), and a long transform run as a job shows its progress and can be cancelled. Change parameters… shows only the options of the analysis, with lists to choose the window, wavelet, scaling and threshold from.
- **Control charts and capability are recorded:** the X̄–R, X̄–S, I-MR, p, np, c and u charts and the process capability analysis (Statistics › Quality) now use only the rows that count (a row filter changes the result, as masking does), recalculate their report and data sheet when the data change (the chart follows), show the report in View › Results, and Analysis › Change parameters… on the report sheet runs them again in place with other options. AI clients find them as `quality.<chart>` in `list_operations`.
- **Cleaner analysis results:** a curve added to the graph by an analysis (and the spectrum graphs of FFT, PSD and other signal analyses) is named after its result in the object tree, e.g. "Plot: Voltage smoothed" instead of "Plot: D"; ARIMA, exponential smoothing and decomposition sheets keep the units of time and values (the time column is "Time" in s, not "Time (s)" without a unit), peak fit reports give centre, height, area and FWHM with units, stacked sheets name their Variable and Value columns, and columns interpolated within their own sheet are called "… interpolated". AI clients run an analysis on a curve and draw the result into its graph with `run_operation` and `graph`/`plot`.
- **Fit by hand:** the curve panel of the fit workbench draws the model at its start values dashed, with square handles: for peaks (Gauss, Lorentz, Voigt, …) drag the top to set centre and height and the side handle to set the width; for decays and growths drag the start and the plateau. The Parameters panel lists the start values with a slider each (over a range from the data; fixed parameters have none). Two vertical markers set the X range. Click a point (or Shift-drag a box) to exclude it from the fit: it is drawn hollow, a second click includes it again, Include all brings all back. With Auto fit on, each change is fitted.
- **Property menu and changed marks in the inspector:** right-click a property label for Reset to built-in value, Copy value, Paste value (greyed, with the reason, when the copied value does not fit), Apply to all plots of the layer (e.g. the line width of every plot) and Apply to all selected; each is one undo step. A small dot before a label marks a value that differs from its built-in value (its tooltip names that value), and a section header shows the dot when one of its settings is changed. The height of the object tree, dragged at its lower edge, is remembered after a restart.
- **Style menu:** Format › Styles lists the presets and the project's styles (one click applies
  one to the graph), with Apply style to all graphs…, Save style as…, Delete style… and Scale
  all fonts… / Scale all line widths… (e.g. 120 %, one undo step). AI clients get `list_styles`.
- **Analyse from the graph, results beside it:** right-click a curve for Fit workbench, Smooth, Differentiate, Integrate, Baseline and Find peaks (Peaks), FFT spectrum and Statistics of curve. The pane takes the curve's columns and only the visible X range of its layer (or the range between the data cursors when they are shown; "All rows" drops it), and with "Add result to this graph" (on by default) Run draws the new column into the curve's layer, one undo step. View › Results shows the last analysis beside the graph: its message, warnings and result tables (collapsible, 6 significant digits), each with Copy as table (tab-separated) and a link to its sheet. AI clients pass the X range as `range` in the inputs of `run_operation`.
- **Worksheet display:** numbers show 6 significant digits by default and the status bar shows the full value of the current cell; right-click a column header → Number format… (automatic, decimals, scientific, engineering, thousands grouped) for all selected columns, or Hide columns (a thin marker shows where they are: click it to show them again; Data › Show all columns). Data › Freeze panes keeps the header rows and the rows above and columns left of the current cell in view while scrolling. A dragged or fitted column width is saved with the sheet, and the header tooltip summarises the column (n, missing, min, max, mean).
- **Sort and filter in the worksheet:** each column header has a sort arrow (click to sort the whole sheet by that column, click again to reverse; the sorted column keeps the arrow) and a funnel button that opens a filter: range, contains, starts with, top or bottom n, missing or not missing. Filtered-out rows disappear from the sheet (row numbers keep their values, so the gaps show), from plots and from analysis; the sheet and the status bar say "Filtered: k of n rows", and one click there clears all filters. Data › Sort ascending, Sort descending, Filter… (Ctrl/⌘+Alt+L) and Clear all filters act on the column of the cursor.
- **Styles:** Format › Styles › Save style as my default gives every new graph the look of the
  current one (page size, fonts, lines, axes; not its texts or data), also after a restart; Use
  the built-in style for new graphs goes back. Right-click a property label in the inspector →
  Reset to built-in value. AI clients apply the presets "Journal: single column", "Journal:
  double column" and "Presentation", or styles kept in the project, with `apply_style`.
- **Suggested fit models:** when the fit workbench opens on a curve, it fits every library function quickly in the background and shows the three with the best AIC as chips above the model search (click one to use it; with Auto fit on, it is fitted); the best is preselected unless you picked a model yourself. The formula under the model is now a normal wrapped text. AI clients get the ranking with `fit_plot` and `suggest: true`; `list_fit_functions` lists the same models as the workbench.
- **Table of fits and fit results where they are needed:** the fit workbench's table shows the number of parameters and ΔAIC, sorts by any column (click the header, again to reverse), and has per row a tick box "show in the curve panel", Duplicate (its settings become the current ones) and Copy parameters (right-click). Right-click a fitted curve: Copy fit parameters as text, TSV or LaTeX (value ± error with units), Add fit result box (equation and parameters next to the curve), Fit all plots of the layer (one summary sheet FitAll1, one row per plot) and Refit with other settings… (opens the workbench with the fit's settings).
- **Row filters and column display in the project:** a sheet can carry row filters; rows that
  fail them stay in the sheet but are left out of plots, fits, column statistics, smoothing,
  calculus and data export. Columns keep their number format (decimals, significant digits,
  scientific, engineering, thousands grouping) and width in the project file. AI clients set
  them with `filter_rows` and with `get_properties` / `set_properties` on a workbook; filter
  buttons and a format menu in the sheet come in a later update.
- Imports show how far they are and stop at once on Cancel.
- **Signal results remember how they were made:** FFT, PSD, correlation, convolution, SNR/THD, spectrogram, wavelet transform, wavelet denoise, Hilbert transform and Lomb–Scargle results are recalculated when their source data change, and Change parameters… (or AI clients with `rerun`) redoes them in place, keeping the sheet's name.
- **Fit workbench (first version):** Analysis › Fit workbench… (or right-click a curve) opens a
  tab where you fit several models to the curve without adding anything to the project, compare
  them in a table (R², reduced χ², AIC, BIC; the best AIC is starred) and keep the one you
  want as report, curve sheet and fitted curve in one undo step. AI clients do the same with
  `fit_plot` and `try` / `keep`.
- **Reshaping in the pane:** Data › Stack columns…, Unstack columns…, Transpose…, Pivot table…, Merge sheets…, Reduce rows… and Remove duplicate rows… open the pane beside the sheet instead of a window over it, with the guessed columns as pickers, the operation switchable, and a live preview of the new sheet's first column; "Replace this sheet" still replaces the sheet itself, and Change parameters… on a column of the new sheet redoes it in place.
- **Fit workbench: data and model panels.** Choose the weighting and the X range (Auto, typed, or
  "From view" for the range the graph shows) and see how many points are fitted; search the
  function library and your own fit functions by name or category, or pick a polynomial by
  degree, with the formula shown. With **Auto fit** on, every change fits again in the
  background and adds a row; Stop cancels a running fit.
- **Fit workbench curve and parameters:** the workbench draws the data with the fitted curve,
  an optional 95 % confidence band and the residuals in a strip below; the parameters panel
  lists each value ± standard error with its relative error, R², adjusted R², reduced χ²,
  RMSE, AIC, BIC and the number of points, and Copy puts them on the clipboard as a table.
- **Gridding in the pane:** Analysis › Grid XYZ data… opens the pane beside the document, with an X, Y and Z picker (from the selected columns, or the selected contour plot), a live preview of the gridded values, "Auto" boxes for the grid bounds and the plot choice (contour, heatmap or image) as options; Change parameters… on a gridded sheet regrids it in place.
- **Smoothing in a pane with live preview:** Analysis › Smooth… (also in the right-click menu
  of a curve) opens a pane beside the document instead of a window over it. It shows the
  source and the smoothed result as you change the method or window, and remembers the
  options. **Analysis › Change parameters…** on a smoothed (or otherwise recorded) column
  reopens it with its options and replaces the result in place.
- **Calculus in the pane:** Analysis › Differentiate…, Integrate…, Normalize… (also in the right-click menu of a curve) and Interpolate onto this X… open the pane beside the document with a live preview instead of the Column math window; interpolation picks its source sheet and columns there, and Change parameters… redoes a result in place.
- **Peaks in the pane:** Analysis › Peaks (Baseline…, Find peaks…, Integrate peaks…,
  Multi-peak fit…, also under Peaks in the right-click menu of a curve) opens the pane beside
  the document instead of a dialog over it, with a live preview of the baseline or the fitted
  total and the number of peaks found; options that the chosen step or baseline does not use
  are hidden. Change parameters… on a peak result replaces it in place.
- **Work in the background:** importing a data file (by dropping it or opening it without the
  import dialog) reads it on its own thread; the window stays usable, the status bar shows the
  progress with a Cancel button, and a cancelled import leaves no trace. Quitting asks while
  something is still running.
- **Time series results follow their data:** the report and data sheets of Statistics › Time series (autocorrelation, ARIMA, exponential smoothing, decomposition, unit-root tests) are recalculated when the source column changes, and can be run again with other options in place (their graphs follow). For AI clients: operations `timeseries.autocorrelation`, `timeseries.arima`, `timeseries.smoothing`, `timeseries.decomposition`, `timeseries.unit_root`.
- **Gridded sheets remember how they were made:** a sheet made by Grid XYZ data keeps its
  method and grid in the project; it is recalculated in place (same name, plots keep working)
  when a cell of its X, Y or Z column changes, and can be run again with other options.
- **Results remember how they were made:** a smoothed or filtered column keeps its operation
  and options in the project. When a cell of its source column changes, it is recalculated
  (like a column formula), and it can be run again with other options in place or repeated on
  other columns; a result can also be set to recalculate only on request or never. For AI
  clients: `list_operations`, `preview_operation`, `run_operation`, `rerun_operation`.
- **Derivatives, integrals, normalized and interpolated columns remember how they were made**
  too (operations `math.differentiate`, `math.integrate`, `math.normalize`,
  `math.interpolate`): they are recalculated when their source column changes (interpolated
  columns when the target X column changes) and can be run again with other options.
- **Peak results remember how they were made:** the baseline columns and the peak, area and multi-peak fit sheets of Analysis › Peaks follow their source column when it changes and can be run again with other options in place (operations `peaks.baseline`, `peaks.find`, `peaks.integrate`, `peaks.fit`); markers and curves on the graph are drawn once, as before.
- **Reshaped sheets follow their data:** a sheet made by stack, unstack, transpose, pivot table, merge, reduce rows or remove duplicate rows (into a new sheet) remembers how it was made and is recalculated in place, keeping its name, when a cell of the source sheet changes; AI clients run it as the operation `reshape`.
- **Linked selection of rows and points:** View › Tools › Select points (or the data reader) drags a box around data points; their rows are selected in the worksheet and marked on every graph that plots them, as rows selected in the worksheet are. Right-click the selected points to mask, unmask or copy the rows or make a new sheet of them (Data and Edit menus too; each change one undo step). AI clients select rows with `select_rows`.
- **Hover read-out:** resting the pointer on a data point for a moment shows its plot, row, X and Y without the data reader; double-click the read-out to open the worksheet at that row.
- **Folders and stable document ids:** every workbook and graph keeps an id through renaming,
  reordering, undo and saving, and can be filed in a folder (for AI clients: `get_overview`
  lists ids and folders, `document` with action `folder` files a document). Fit reports stay
  linked to their graph by its id, also after it was renamed and another graph took its old
  name. Projects are saved in format 2; older files open as before.
- **Start screen:** Novaplot starts without a file on a start tab instead of the demo project: recent projects with a thumbnail of their first graph (cached in `~/.novaplot/thumbnails`, never in the project), New project, Open, Import data, New from template (templates are projects saved with File › Save as template… into `~/.novaplot/templates`), the example datasets of the analysis guide, the guide itself and the demo project. File › Start screen shows it at any time; Preferences › General › Show start screen (or "Show at start" on the screen) turns it off at launch.
- **Smart labels:** an axis title equal to the long name and unit of its column ("Time (s)")
  and a legend text equal to the column's long name now follow when the columns or their
  long name and units change; a title typed by hand stays. The new axis property "Display
  unit" shows a column in s in ms, min or h (in V in µV, mV or kV, generally any metric
  prefix) by scaling the tick labels and the title's unit; the worksheet values stay.
- **Plot setup opens ready:** the columns selected in the sheet, or else all Y columns, are
  already in the plot list, so the type previews show your data at once (Add plot to a layer
  still starts empty). The plot types are grouped (basic, statistical, 2D / contour, 3D,
  specialty) with a search field over names and descriptions, and the types you plotted last
  come first (Preferences › Graphs › Recent plot types).
- **Import that ends in a graph:** the Import dialog has "Plot after import" (none, line, scatter, line + symbol, or as last time); the graph plots the Y columns against their designated X. Several files chosen or dropped at once go into one workbook, one sheet per file or one sheet with a column block per file, and the file name becomes the Long Name of their Y columns, so legends show it. AI clients do the same with `import_file` (`paths`, `plot`, `layout`).
- **Remembered import settings:** the import options are kept across sessions per file extension and, with "Also for this folder", per folder; named import filters are saved and picked in the Import dialog (and usable by AI clients). File › Import like last time, or dropping files with Shift held, imports with the remembered options without the dialog.
- **Theme "Lab" applied:** toolbar buttons and the buttons of dialogs are 28 pt high (24 pt
  when compact) and distances follow an 8 pt grid (6 pt when compact); document tabs carry a thin stripe in the colour of what they hold (worksheets
  green, graphs blue, report sheets orange); the figure page casts a soft shadow; dialogs have
  a title line in the colour of their menu; toasts and the Messages panel use the theme's
  colours for success, warning and error.
- **Preferences › Appearance:** accent colour, density (comfortable or compact), interface
  scale (80–200 %), coloured or plain toolbar icons, labels under toolbar icons and the
  background around the figure page (as the theme, light grey, dark grey, white). They take
  effect at once, are kept across sessions and can be set by AI clients.
- **Toolbar with drop-downs and a command search field:** the seven drawing tools are one
  Draw button that shows the tool used last (click: that tool, arrow: all tools); New
  project/graph/workbook, Data reader/Cursors and Export/Copy graph are drop-downs the same
  way. The plot type is a drop-down with type icons: it changes the selected plot on a graph
  and plots the selected columns in a worksheet, with "More…" for Plot setup. Graphs get
  buttons for Add plot, Fit and Fit page, worksheets for Statistics on columns; at most 16
  buttons show. "Search commands (⌘K)" at the right of the menu bar opens the command palette
  with what you type.
- **Box selection and moving several parts:** drag a box on empty page space to select every
  part it touches (Shift adds to the selection); dragging one of several selected texts,
  annotations or legends moves all of them as one undo step, as the arrow keys do.
- **Order, group and align:** Format › Order (Bring to front, Send to back, Bring forward,
  Send backward), Group and Ungroup, and Format › Align (left, centre, right, top, middle,
  bottom, distribute horizontally or vertically), also in the right-click menu of texts and
  annotations. A group is selected by one click, moves and deletes as one and is saved with
  the project.
- **Drag an axis, type a limit at its end (QOL-61):** dragging along an axis (its line, ticks
  or labels) pans only that axis; dragging near one of its ends stretches it while the other
  end stays (inside the plot area a drag still pans the whole layer). Clicking the first or
  last tick label once the labels are selected opens a field there to type that limit (Enter
  sets it, Esc cancels; date axes take dates, log axes need values above 0; a double-click
  still formats the labels). Each is
  one undo step, and the axis leaves "auto" as when the limit is typed in the inspector.
- **Choose what a plain drag does (QOL-63):** the Pan (new, Alt+H), Zoom and Select tools of
  the toolbar choose whether a plain drag in the plot area pans, draws a zoom box or selects.
  The choice stays after use and is remembered (preference "Plain drag"). To make room, Show/
  hide grid left the toolbar; it stays in the Format menu, the right-click menus and
  Ctrl/⌘+Shift+G.
- **One icon set:** all icons of the toolbar, tabs, project panel, menus and messages come from
  one set with a uniform stroke (Phosphor). Workbooks and sheets show a table instead of a
  tag, Import and Export no longer look alike, the zoom tool is a magnifier with a plus, the
  data reader a crosshair, the cursors two bars, Set column values an f(x). The Bracket tool
  has an icon and a toolbar button; hidden parts show a crossed-out eye; the AI indicator in
  the status bar is a plug that is connected or not.
- **Hints for common errors of every kind of operation:** import, export, project files,
  formulas, fits, smoothing, derivatives, interpolation, peaks, statistics and column names
  now say what to do next; failed exports say "cannot write" instead of "cannot read", and
  column numbers in error messages count from 1 like the worksheet.
- **Export preview:** File › Export graph shows the result beside the options, rendered by the
  export at the chosen format, size and resolution, with the pixel size and file size of a
  PNG and the page size; an export that would fail shows its error in the dialog. The dialog
  remembers its options for the next time, also after a restart.
- **Format keys and symbols while editing a text on the graph:** Ctrl/⌘+B (bold), Ctrl/⌘+I
  (italic), Ctrl/⌘+= (subscript) and Ctrl/⌘+Shift+= (superscript) put the marked part in
  markup or take it off again; with nothing marked the caret lands between the markers. The Ω
  button next to the field opens a symbol picker (Greek letters, ° ± × · µ Å ≤ ≥ → …),
  searchable by name; a click or Enter inserts the symbol at the caret.
- **The window layout survives a restart:** Novaplot opens with the window size and position,
  panel widths and shown panels, and dialog positions it had when it was closed; opening the
  last project again brings back its tabs and panes (matched by document name). A size below
  the minimum or a position on no screen falls back to the default. View › Reset layout
  restores the default layout. Opening a project no longer drops changed preferences.
- **More preferences and a shortcut editor:** the preferences page is in sections (General,
  Graphs, Files, Shortcuts) that the search filters. New settings: autosave interval in
  minutes (0: off), the format and resolution the export dialog starts with, and the font
  family and size of new graphs. Under Shortcuts every command is listed with its keys: click
  one, press the new keys; keys another command uses in the same place are refused with its
  name. Reset one shortcut or all; menus, tooltips and the palette show the changed keys.
- **New look "Lab":** calm slate surfaces with a slight blue tint in the dark and the light
  theme, one accent colour for selection, links and the main button of a dialog, rounded
  controls, and a mid-grey surround around the figure page instead of near black, so the
  strongest contrast of the window is in the figure. Error, warning and success colours are
  readable on every surface.
- **Select a worksheet range by dragging:** press the mouse on a cell and drag across others;
  holding the pointer above or below the grid scrolls on. Dragging the border of a selection
  still moves the cells, the fill handle still fills, Shift-click still extends.
- **Worksheet text size:** Ctrl/⌘ + wheel over a worksheet, or View › Zoom in / Zoom out /
  Fit page (Ctrl/⌘+0) with a worksheet in front, make its text larger, smaller or normal
  again; rows and columns follow. Each worksheet keeps its size while Novaplot runs.
  Ctrl/⌘++ and Ctrl/⌘+− still insert and delete rows or columns there.
- **File › Open… (Ctrl/⌘+O) opens data files too:** the dialog lists projects and every file
  Novaplot imports (filters All supported, Novaplot project, Data files). A data file is
  imported as when it is dropped onto the window; a project opens as before.
- **macOS: Novaplot knows its file types:** `.novaplot` projects show as Novaplot documents, and
  "Open with" lists Novaplot for CSV, TSV, text, Excel and the other data files it imports.
  For now the file itself is not opened when Novaplot is started this way; use File › Open,
  drop it onto the window or pass it on the command line.
- **Resize layers and the page by their edges:** a selected layer has handles on its four
  edges besides the corners; dragging one changes only the width or the height. Select the
  page (click next to the layers) and drag its corners or edges to change the page size.
  Each drag is one undo step.
- **Scale and rotate texts on the graph:** a selected title, text, axis title, legend or
  annotation text has corner handles that change its font size; the title and page texts also
  have a round handle above them that rotates them (hold Shift for 15° steps).
- **Pointer position in the status bar:** over the plot area of a layer the status bar shows
  X and Y under the pointer in the units of that layer's axes, written like its tick labels
  (log and date axes too).
- **Colour fields:** a click on a colour in the inspector opens a popup with a hex field (type
  or paste `#1f77b4`, with or without #, 3, 6 or 8 digits; Enter applies it), the colours
  already used in the graph, the colours you picked recently (kept in the preferences) and the
  palette, above the picker.
- **Lengths with units:** line widths, sizes and other lengths take `8 cm`, `3.5in`, `12 mm`,
  `10 pt` or `2 pc`. The new preference "Length unit" (pt, mm, cm, in) sets the unit the
  inspector shows and in which a bare number is read. AI clients can send the same texts with
  `set_properties`; numbers stay points there.
- **Project panel: rename in place and search:** F2 renames the selected workbook, sheet or
  graph in place (Enter keeps the name, Esc cancels; a name that is taken is explained under
  the field, which stays open). A search field above the lists shows only the workbooks,
  sheets, columns and graphs whose name contains the text; Esc clears it.
- **Eye icons:** an eye next to each plot, layer and text in the inspector's object list and
  next to each plot (and layer) in the project panel hides or shows it without selecting it,
  one undo step per click. The eye of a layer hides or shows all of its plots.
- **Go to row:** double-click a pinned data-reader point, use "Go to row" in the read-out, or
  right-click a point of a plot (a peak marker, say) › "Go to row N": the worksheet opens with
  that row selected.
- **Preferences (Edit › Preferences…, Ctrl/⌘+,):** a page with a search field for the settings
  that are kept when Novaplot is closed: theme (as the system, light, dark), whether the wheel
  zooms the data, whether the inspector shows all parts, and registration with AI clients.
  Changes take effect at once. The theme toggle, View › Wheel zooms data and the inspector's
  "Show all" now keep their state for the next start; the recent files list moved into the
  same settings file (the old `recent.json` is taken over once). AI clients read and change
  the settings with `get_preferences` and `set_preferences`.
- **Select several parts of a graph:** Shift- or Ctrl/⌘-click curves, texts, axes or other
  parts on the graph or in the inspector's object list (click again to take one out). All are
  highlighted; the part clicked last is shown in the inspector, which says how many are
  selected, as does the status bar. A change in the inspector goes to the same property of
  every selected part of the same kind. **Delete**, **Duplicate**, **Copy** / **Paste**
  (Ctrl/⌘+C, Ctrl/⌘+V, also into another graph), **Paste format** and the **arrow keys** act
  on all of them, each as one undo step, and undo selects them again. AI clients select
  several parts with `select` and `paths`.
- **Rows selected in a worksheet are marked on its graphs:** select cells or rows, and the
  points of those rows get a ring on every graph that plots the sheet (not when a whole
  column is selected).
- **Errors you cannot miss:** when something fails outside a dialog, a notice appears over the
  document with what went wrong and, where Novaplot knows it, what to do next (for example
  "Create one with Plot › New graph, or click a graph tab"). It closes by itself, with ×, or
  when the next one comes; the status bar keeps the last message with an icon for its level.
  In a dialog the error stays in the dialog, above its buttons, with the same hint, and the
  dialog stays open so the input can be corrected. Plot setup comes back with the error if
  plotting failed.
- **Messages panel (View › Messages):** every message with its level icon and hint; the text
  can be selected, "Copy all" and right-click › Copy put it on the clipboard, and a message
  about a curve (a failed fit) selects that curve when clicked.
- AI clients get the same hints with tool errors.

### Changed
- **Inspector:** breadcrumb and properties only, with the selection's name shown once. The
  object list is its own section: click "Objects" to fold it away, drag its lower edge to
  resize it; "Show all" is a checkbox at its heading. Copy/Paste format are in the Edit menu
  and the right-click menu; the "Parts" buttons are gone (the object list has the parts).
- **Project panel:** the plots of a graph are folded (open them with the triangle) and list
  their names only, the data is in the tooltip; "+" at the Workbooks and Graphs headings
  creates a workbook or graph.
- **Status bar:** left the latest message with its icon (the welcome goes after the first
  click or key), in the middle the pointer X/Y or the statistics of the selected cells, right
  zoom, Present and the AI access indicator as one small icon (click for setup).
- **Nine menus instead of thirteen:** File, Edit, View, Data, Plot, Format, Analysis,
  Statistics, Help. Data holds what was in Column and Worksheet; Plot holds new graphs, plot
  setup and plot types; Format holds layers, panels, axes, legend, grid and the drawing tools
  (Format › Draw); Signal, Time–frequency and Peaks are submenus of Analysis. New project,
  workbook, graph and sheet are in File › New; clipboard, find and select commands are in
  Edit; the data reader, cursors, select and zoom tools are in View › Tools; the tab commands
  in View › Tabs. The Statistics menu is grouped (describe, compare groups, relationships,
  multivariate, Quality, Time series). Shortcuts and command ids are unchanged.
- **The toolbar follows what is in front:** New, Open, Save, Import, Export, Undo, Redo, New
  graph and New workbook are always there; on a graph the explore and drawing tools follow, in
  a worksheet Set column values and the plot buttons. Command palette, theme, Add text, Help
  and AI access left the toolbar (they are in the menus, on Ctrl/⌘+K and F1, and in the
  status bar).
- **Greyed-out commands say what is missing** ("No plot is selected (click a curve)", "No
  workbook is open") instead of "Open a graph first" for everything; AI clients get the same
  reasons.
- Right-click menus of graph parts are built from the same command list as the menus; Rescale
  moved up next to legend and grid.

### Fixed
- **No console window on Windows:** Novaplot starts without the extra black console window
  next to it; `novaplot --help` and error messages still appear in the terminal it was
  started from, and AI clients (MCP) talk to it as before.
- **AI clients with the window in the background:** while the window is minimized or fully
  covered by other windows (macOS), AI clients (MCP) still get their answers instead of
  waiting until the window comes to the front; a screenshot then reports that the window is
  hidden.
- **Operation pane button stays put:** while the preview is being computed, the main button
  (Smooth, Normalize, Apply, …) no longer jumps down when the preview arrives, so a click
  right after changing an option no longer misses it.
- **Results in the graph:** "Add result to this graph" draws a result in another unit (a
  derivative in mV/s, an integral in mV·s) on a right Y axis of its own, titled with its name
  and unit, instead of on the data's axis; the seasonal decomposition names its sheets
  "Decomposition1" (report) and "DecompositionData1" (components); the "Made by" box in the
  graph inspector stands below the breadcrumb, and a fit's parameters there carry their units.
- **App icon:** the Dock and the app switcher (Cmd+Tab) show the Novaplot icon; before, the
  running app replaced it with the icon of the GUI library.
- **Ctrl/⌘+Z while typing undoes the typing** in every text field (text on the graph, cell
  editor, inspector, dialogs), never the last project change, and no longer brings back text
  of an earlier edit of another graph text.
- **Esc closes a dialog also when no text field in it has the focus.** In dialogs whose first
  field is a drop-down (Smooth, for example), Esc switched to the select tool instead and the
  dialog stayed open.
- **Fit results say what they are:** a fitted curve is named "Gauss fit of B" (global fit: "Gauss global fit of B", peak fit: "Peak 1 of B" and "Multi-peak fit of B") in the legend, the object tree and for AI clients, and gets a colour no other curve of its layer uses (before, it could take the data's colour). The result box starts with the same title and is listed by it. The report sheet has a Unit column for the parameters, the curve sheets carry the units of X and Y and say which columns are the fit and the residuals, and Fit all plots of the layer gives each parameter column its unit.

### New
- **Fill handle in the worksheet:** drag the small square at the bottom-right corner of the
  selection down or right to continue it: numbers as a series (1, 2 → 3, 4; least-squares
  trend for more values), dates likewise, a single value or text repeated. **Ctrl/⌘+D** in a
  worksheet copies the first selected row into the rows below (Data › Fill down). One undo
  step each.
- **Typing `=A*2` into a cell sets the column formula:** at once in an empty column, a formula
  column or the first cell; in a column with data a bar above the grid asks first. A refused
  formula shows its error there and changes nothing.
- **Double-click the border between two column headers** to fit the left column to its content
  (header rows included, at most 400 points wide).
- **Toolbar plot buttons in the worksheet:** with columns selected, Line, Scatter, Line +
  symbol, Column and Area plot them in a new graph of that type (X from the designations).
- **Worksheet keys:** **Shift+Space** selects the rows of the selection, **Ctrl+Space** its
  columns; **Ctrl/⌘++** inserts and **Ctrl/⌘+−** deletes rows, or columns when whole columns
  are selected (on graphs these keys still zoom).
- **Scrolling over a graph scrolls the page:** the wheel or two-finger scroll moves the page
  view instead of rescaling the axes by accident; **Ctrl/⌘ + wheel** zooms the axes under the
  pointer, pinching zooms the page view. **View › Wheel zooms data** brings back the old
  behaviour.
- **Middle-drag and Space+drag pan the page view**, like right-drag.
- **Edit texts where they stand:** a double-click on the graph title, an axis title, a free
  text or an annotation's text opens a text field right over it (same size, turned with
  vertical axis titles) showing the markup source; Enter or a click elsewhere keeps it as one
  undo step, Shift+Enter starts a new line, Esc cancels. Texts at other angles still open the
  format popup.
- **Double-click on the empty plot area** shows the full data again (as Rescale, Ctrl/⌘+R, for
  that layer); the layer's format popup stays under right-click › Format….
- **Arrow keys move the selected text, legend, annotation or layer** by 1 pt (Shift: 10 pt);
  repeated presses on the same part are one undo step. With the cursors on they still move
  the cursor.
- **Legend clicks:** a click on an entry's sample hides or shows its plot (hidden entries stay
  in the legend on screen, greyed); a double-click on the name renames the plot in place
  (Enter or a click elsewhere keeps it, Esc cancels).
- **Enter in dialogs:** Enter runs the main button of every dialog (Fit, Run, Plot, Export,
  Import, Apply, …); in a multi-line field it starts a new line (Ctrl/⌘+Enter still runs it),
  and with a drop-down open or the button disabled it does nothing.
- **Esc in dialogs:** Esc closes every dialog, including fit, plot setup, peaks, reshape and
  gridding; only the topmost one, and an open drop-down closes first.
- **Dialog focus and buttons:** the focus starts in the first field of a dialog, and the main
  button is a filled accent button at the bottom right with Cancel to its left.
- **Empty graph:** **+ graph** in the project panel and New graph (Ctrl/⌘+G) without selected
  columns create an empty graph with one layer, ready for columns by drag and drop, paste or
  Add plot, instead of opening Plot setup. AI clients get one from `create_graph` without `y`.
- **Paste a table anywhere:** Ctrl/⌘+V of cells from Excel or a text table in the project panel
  or an empty project creates a new workbook (text rows above the numbers become Long Name and
  Units); on a graph the new workbook's Y columns are also added as curves to the selected layer.
- **Drop data onto a graph:** data files dropped onto a graph are imported without the import
  dialog (with the options last used for their file type) and plotted into the layer under the
  pointer, one sheet per file. Dropped elsewhere they still open the import dialog.
- **Double-click for a new workbook:** a double-click on the empty space of the project panel or
  on the empty part of the document tab bar creates a new workbook.
- **Document tabs:** right-click a tab for Close, Close other tabs, Rename…, Duplicate,
  Export graph… and Split right / Split down. `Ctrl/⌘+W` closes the tab in front,
  `Ctrl+Tab` / `Ctrl+Shift+Tab` go to the next / previous tab, double-clicking a tab renames
  its graph or workbook in place (Enter keeps, Esc cancels) and a middle-click closes it.
- **Copy and paste on graphs:** `Ctrl/⌘+C` with a graph in front copies the figure as a
  picture (PNG at the export resolution; SVG text where the system has no image clipboard).
  With a text, annotation or plot selected it copies that object as a whole, and `Ctrl/⌘+V`
  pastes it into the graph in front, also into another graph (a plot keeps its data, at the
  end of the selected layer). Also in the Edit menu as Copy graph, Copy object and Paste object.
- **Tidier inspector:** the object tree and the format popup list only the parts a plot or layer
  actually uses. A line plot shows its Style plus any error bars, labels or drop lines it has,
  not the pie, contour or 3D settings, and a Cartesian layer hides the polar, ternary, radar,
  Smith, waterfall and 3D parts. **Show all** above the tree lists everything again.
- **Plot style as its own object:** every plot has a **Style** node (e.g. "Style: Line") with
  the plot type, grouped and described in one line each, and the line, symbol and fill
  settings that type uses. Clicking a curve on the graph opens its style; the plot node keeps
  name, visibility, legend and data columns, with **Add** buttons for error bars, data labels
  and drop lines.
- **Short tooltips:** property tooltips and object descriptions are now one short sentence;
  the full explanations are on the help page.
- Import of **HDF5** files (`.h5`, `.hdf5`, `.he5`, e.g. from h5py), **NetCDF-4** files
  (`.nc`) and **MATLAB v7.3** MAT-files (`.mat`), recognised by their HDF5 signature: one
  table per group with its 1-D datasets as columns (a NetCDF coordinate first, as X), one
  table per 2-D dataset, and a contents table with every dataset's path, shape and type.
  Integer, float, string, enum and compound data; chunked and deflate/shuffle-compressed
  datasets; `units` and `long_name` attributes become column units and long names, other
  attributes metadata. MATLAB matrices keep their row and column order.
- **Statistics → Time series** submenu: **Autocorrelation** (ACF and PACF with the ±1.96/√n
  band and the Ljung–Box test per lag, two-panel stem graph), **ARIMA** (p, d, q with an
  optional seasonal part, CSS/ML estimation: coefficients with SE, z and p, σ², AIC, AICc,
  BIC, residual sheet and a forecast graph with the prediction band), **Exponential
  smoothing** (simple, Holt, damped, Holt–Winters additive or multiplicative, with forecast),
  **Decomposition** (STL or classical, four-panel graph, trend and seasonal strength) and
  **Unit-root tests** (ADF and KPSS). Also through AI access (`run_statistics`).
- **Signal → Time–frequency** submenu: **Spectrogram (STFT)** as a heatmap with colour bar
  (dB option), **Wavelet transform (CWT)** with Morlet, Paul or Mexican hat wavelets on a
  logarithmic reversed period axis with the cone of influence and the 95 % significance
  contour, **Wavelet denoise (DWT)**, **Envelope and instantaneous frequency** (Hilbert) and
  the **Lomb–Scargle periodogram** for unevenly sampled data with the false-alarm
  probability. Also through AI access (`run_signal`).
- Analysis guide: new chapters "Time–frequency" (spectrogram of a chirp, wavelet transform of
  a signal with changing period, wavelet denoising) and "Time series" (ACF, ARIMA forecast,
  Holt–Winters, STL).
- New statistical plot types: **Pareto chart** (bars sorted largest first with a cumulative
  percent line on a 0–100 % scale), **Bland–Altman** (mean against difference of two methods
  with the mean difference and ±1.96 SD limits of agreement, optionally in percent),
  **forest plot** (one row per study with interval, weight-sized square, line of no effect,
  optional summary diamond and ratio scale), **raincloud** (half violin, box and jittered
  points, standing or lying) and **2D kernel density** (filled density contours with a colour
  bar, Scott's bandwidth or a factor of your own). Scatter plots can show **marginal
  histograms or density curves** along the top and right. Settings under *Charts*.
- Import of more lab formats: **mzML** mass spectra (`.mzML`; 32/64-bit, zlib-compressed or
  plain; an index table with MS level, scan start time and precursor m/z, one table per
  spectrum or one long table for large runs, plus chromatograms), **FCS** flow cytometry data
  (`.fcs`, versions 2.0–3.1; one column per parameter, keywords as metadata), **Axon ABF2**
  recordings (`.abf`; gap-free or one table per sweep, scaled to physical units) and
  **PANalytical XRDML** diffraction scans (`.xrdml`; one table per scan with 2θ, intensity and
  count rate).
- **Statistics → Quality → Control chart…**: Xbar–R, Xbar–S, I-MR, p, np, c and u charts.
  Data as one column cut into subgroups, one column per subgroup, or a value and a subgroup
  id column; counts with sample sizes for the attribute charts. Limits from all points, the
  first (phase-I) points or a given mean and sigma; Western Electric or Nelson run rules. One
  undo step adds a report sheet (centre, limits, sigma, violations with point and rule), a
  data sheet and the chart: the statistic with centre line and limits (step lines when the
  sample sizes vary), signals in red, and the R, S or MR chart in a panel below.
- **Statistics → Quality → Process capability…**: Cp, Cpk (with confidence intervals), Cpl,
  Cpu, Pp, Ppk, Cpm, within and overall sigma and observed/expected ppm outside the
  specification (LSL, USL, target may each be empty), with a histogram, the within and
  overall normal curves and the specification lines. AI clients run both through
  `run_statistics` (`xbar_r`, `xbar_s`, `i_mr`, `p_chart`, `np_chart`, `c_chart`, `u_chart`,
  `capability`). The analysis guide has a new chapter *Quality control* with four examples.
- User-defined fit functions now also work in the **global fit** (shared and local
  parameters across plots) and in the fit with **errors in X and Y (ODR)**, in the fit dialog
  and for AI clients (`fit_plot` with mode `global` or `odr` and function `user:<id>`).
- Much smaller multi-page PDF exports (the analysis guide shrinks from about 15 MB to under
  2 MB): repeated glyph shapes are stored once and reused; the pages look the same.
- **User-defined fit functions**: in the fit dialog, *User-defined → New function…* opens an
  editor for your own model as a formula in x (e.g. `y = A*exp(-x/t1) + y0`) with a parameter
  table (start values, fixed, bounds), problems listed as you type and a preview curve. The
  functions are saved with the project, can be edited and deleted (undoable), and are fitted
  like library functions with exact derivatives (automatic differentiation); the report states
  the formula. AI clients use `define_fit_function` and `fit_plot` with `user:<id>`.
- Import of spectroscopy files: **JCAMP-DX** (`.jdx`, `.dx`, `.jcamp`; plain and compressed
  XYDATA, XYPOINTS, peak tables, link files with several spectra; units, factors and header
  records as metadata), **Thermo Galactic SPC** (`.spc`; single and multifile, evenly or
  unevenly spaced X, integer or float Y, old and new format, log block as metadata) and
  **Bruker OPUS** (`.0`, `.1`, …; AB, single channel and interferogram blocks with their X
  range and the sample, optics and acquisition parameters as metadata).
- New plot types: **Ridgeline** (kernel densities of several columns or of the categories of a
  text X column as overlapping ridges, named on the Y axis; overlap under Statistics),
  **Parallel coordinates** (each parallel plot is one axis scaled to its own range, each row a
  line, coloured by a colour column with colour bar), **Dot plot** and **Lollipop** (a symbol
  per category on a guide line or on a stem from a baseline; settings under Stems), **2D
  histogram** and **Hexbin** (counts of X/Y pairs in rectangles or hexagons, coloured by the
  colour map with a colour bar; settings under 2D bins).
- **Statistics → Multivariate analysis…**: principal component analysis (covariance or
  correlation; report PCA1 with eigenvalues, explained variance and loadings, scores sheet
  PCAScores1, scree plot and biplot), k-means clustering (k, seed, restarts; a `Cluster`
  column, centroids and a scatter coloured by cluster), hierarchical clustering (Ward,
  average, complete or single linkage; merge table, dendrogram and a cluster column for k
  clusters) and linear discriminant analysis (classification tables and functions).
- **Statistics → ROC curves and survival…**: ROC curves of one or more scores with AUC ±
  DeLong SE, confidence interval and Youden threshold, DeLong's test comparing two scores,
  and Kaplan–Meier curves (time, event, optional group) with censor marks, optional
  confidence band, median survival and the log-rank and Peto–Peto tests. Each analysis
  writes its report, data sheet and graphs as one undo step; AI clients run them with
  `run_statistics`. New guide chapters with PCA, k-means, ROC and Kaplan–Meier examples.
- **Signal** menu: **FFT spectrum…** (`Ctrl/⌘+Alt+S`; window and detrending; sheet FFT1 with
  frequency, amplitude, phase, power and dB, plotted on a log axis), **Power spectral
  density…** (Welch; sheet PSD1), **Filter…** (FFT, IIR Butterworth/Chebyshev/elliptic/Bessel
  or FIR window design; low/high/band pass, band stop; zero phase or causal; the filtered
  column is inserted after the source), **Correlation and convolution…** (auto/cross
  correlation with the lag of the maximum, convolution; sheets Corr1, Conv1) and **SNR and
  THD…** (report sheet SNR1). X must be evenly spaced; each run is one undo step.
- **Peaks** menu: **Baseline…** (ALS, iterative polynomial, rubber band, anchor points;
  inserts the baseline and the corrected data), **Find peaks…** (`Ctrl/⌘+Alt+E`; prominence,
  height, width and distance thresholds; peak table Peaks1 and triangles on the graph),
  **Integrate peaks…** (area table PeakArea1) and **Multi-peak fit…** (Gauss, Lorentz, Voigt,
  pseudo-Voigt from the found peaks; report PeakFit1, curves PeakFitCurve1, total and
  components on the graph). Each step can subtract a baseline first; one undo step.
- AI access: `run_signal` and `run_peaks` (operation name, column(s), options), also headless.
- Analysis guide: the signal and peak examples now have "How to" steps, and Open example runs
  the menu operation.
- Help → **Report a bug / request a feature…**: kind, title and description (bugs get a
  "What did you do? What happened? What did you expect?" template), with a screenshot of the
  window, the project and the history and messages if ticked. Writes a report bundle (zip in
  `~/.novaplot/reports`), then opens it as a GitHub issue (and shows the zip to drag in), shows
  it in Finder or copies it as text. Nothing is sent automatically. AI access: `list_reports`,
  `read_report` (with screenshot and the project to open) and `set_report_status`, also headless.
- Fit dialog modes: **Global fit** fits one function to several plots of a layer (checklist,
  all by default) with each parameter shared or local; the report GlobalFit1 has a row per
  dataset, the shared values and an F-test of shared vs. all local, and every plot gets a fit
  curve. **Errors in X and Y (ODR)** fits by orthogonal distance regression with the plot's
  X error column (Plot Setup) or a chosen column, with the usual report and curve. **Surface
  z = f(x, y)** fits Gaussian 2D, plane, … to a contour/heatmap plot or a Z column; adds a
  report, the fitted surface on a grid, the residuals and optionally contour graphs. Each is
  one undo step.
- AI access: `fit_plot` takes `mode` (single, global, odr, surface) with `plots`, `shared`,
  `x_error_column`, `workbook`/`z_column`, `grid` and `contour`; `list_fit_functions` lists
  the surface functions with `surface: true`.
- 3D plots: surface (shaded faces coloured by Z, mesh lines), wireframe, 3D scatter (with
  drop lines to the floor) and 3D bars. A layer with such a plot becomes a 3D layer with a box,
  back walls with grid lines, X/Y/Z axes and a colour bar; azimuth, elevation, perspective,
  zoom and box proportions are under the layer's 3D axes, colouring, mesh and shading under
  the plot's 3D settings. Drawn as ordinary vector graphics, so PNG, SVG, PDF, EPS and EMF
  export work unchanged.
- Plot setup gallery offers every plot type: heatmap, contour, image, vector field,
  streamlines, pie, donut, wind rose, OHLC, candlestick and radar, plus polar, ternary, Smith
  chart and waterfall layers, each with a description as tooltip. Kinds that read more columns
  pick Z, open/high/low or U/V automatically (by name, Z designation or the next columns) and
  can be set by hand in the plot list's column menu. A contour, heatmap or image of scattered
  XYZ data is gridded first (thin-plate spline, 50 × 50; "grid first" in the plot list) instead
  of showing the irregular-data warning.
- Analysis → Grid XYZ data…: interpolate scattered X, Y, Z columns onto a regular grid
  (thin-plate spline, linear, natural neighbour, nearest, inverse distance or kriging) with
  grid size, bounds and a mask outside the convex hull. Writes a new sheet Gridded1 with x, y,
  z columns and can plot it as contour or heatmap, in one undo step; for AI clients as the MCP
  tool `grid_xyz`.
- Worksheet menu: Stack columns, Unstack columns, Transpose, Pivot table (Ctrl/⌘+Alt+K; sum,
  mean, count, min, max or first), Merge sheets on key (inner, left, right, outer), Reduce rows
  (every n-th, blocks or X intervals) and Remove duplicate rows (keep first or last, by key
  columns). Each writes a new sheet (Stacked1, Pivot1, …) or replaces the active sheet, keeps
  names and units, and is one undo step; also in the column header and sheet context menus, and
  for AI clients as the MCP tool `reshape_sheet`.
- Image, vector field and streamline plots. Image draws Z over an X/Y grid as one raster image
  (flat or bilinear, fast even for 2000 × 2000 grids, embedded as an image in vector exports),
  an RGB image from the Z, U and V columns, or a PNG file placed between X and Y limits (a
  missing file shows a warning). Vector field draws an arrow per row from angle and magnitude
  or dX and dY (U and V columns), scaled so the longest is one grid spacing, coloured by
  magnitude with a colour bar; streamlines draw evenly spaced flow lines with arrow marks.
- Export dialog (File → Export graph…, Ctrl/⌘+E): PDF, SVG, EPS, EMF and PNG, the page size or
  a width in cm or inches with the aspect ratio kept (text and lines scaled along or kept at
  their size), PNG resolution and transparent background, with the resulting size shown.
- File → Export all graphs… (Ctrl/⌘+Shift+E): the ticked graphs into one folder in one format,
  file names from a pattern with {graph} and {n}; the message lists the files written.
- File → Send graphs to PowerPoint… / Word…: the active graph or all graphs as one slide (titled
  with the graph name) or one captioned picture each, as EMF so they stay vector in Office; the
  file is opened with the default app.
- File → Export sheet…: the active sheet as CSV, tab-separated text, Excel (all sheets),
  Parquet, Arrow/Feather or JSON (records, columns or NDJSON). Edit → Copy sheet as HTML table
  for pasting into Word, PowerPoint or e-mail.
- AI access: `export_graph` writes EPS and EMF and takes a width; new tools
  `export_all_graphs`, `send_to_office` and `export_sheet`.
- PowerPoint and Word files are now compressed (deflate), so EMF pictures and the XML parts
  take much less space.
- New plot types: pie and donut charts (slices from the Y column named by X, exploded slices,
  start angle and direction, percent/value labels inside or outside with leader lines, small
  slices grouped into "Other"), wind roses (directions and speeds binned into stacked sector
  bars per speed class), OHLC bars and candlesticks (open, high and low columns besides the
  close, rising and falling colours), and Smith charts as a new layer coordinate system
  (resistance circles and reactance arcs; impedance or reflection coefficient data).
- Polar layers: tick marks on the angle axis (outer circle) and the radial axis (across the
  label spoke), optional axis titles (below the plot and along the label spoke), Y errors as
  radial error bars or band, X errors as arcs, and symbol colour and size from the Modifiers
  columns, as in Cartesian layers.
- Filled contour plots get a colour bar of discrete steps, one per band between the contour
  levels, labelled at the levels. Plot types have a one-line description for the plot gallery,
  which also lists the polar variants.
- PDF guide: a figure that does not fit on the rest of a page is shrunk slightly (down to 70 %
  of the text width) or moves to the top of the next page while the following text fills the
  gap, so pages no longer end half empty.
- Statistics menu with dialogs for hypothesis tests (t, z, F, χ², Levene, Bartlett, binomial,
  proportion, Poisson; Ctrl/⌘+Alt+T), ANOVA (one-way with Welch and post-hoc tests, two-way with
  interaction, repeated measures), nonparametric tests (Wilcoxon, Mann–Whitney, Kruskal–Wallis
  with Dunn, Friedman, Kolmogorov–Smirnov, sign, Mood's median), correlation (pairs, matrix,
  partial) and normality, outlier and cross-tabulation tests. Data come as columns or indexed (a
  value column with group columns); each run writes a report sheet (TTest1, ANOVA1, …) with the
  result tables and a one-line conclusion, as one undo step. AI clients use the MCP tool
  `run_statistics`. The analysis guide shows the menu steps for these tools, and Open example
  runs them.
- Analysis guide in the help tab (Help → Analysis guide, Shift+F1): chapters and tools on the
  left, the page with live figures, tables and notes on the right, an **Open example** button
  that loads the dataset and graphs into the project and runs the tool (one undo step), and
  Help → Save guide as PDF…. Searching the help also finds guide pages. AI clients get the
  MCP tools `list_examples` and `open_example`.
- Ternary, waterfall and radar plots: set a layer's Coordinates to Ternary to draw X, Y and Z
  (each row normalised to sum 1 or 100 %) in a triangle with ticks, grids and corner titles;
  switch on a layer's Waterfall to shift each plot by a fixed X/Y offset (data units or % of the
  data range), with optional fills that hide the curves behind and colour-mapped curves; set a
  plot's Type to Radar for a spider chart (one polygon per Y column, one labelled spoke per row).
- Import Parquet (`.parquet`), Arrow / Feather (`.arrow`, `.feather`) and JSON files (`.json`
  records, nested records as `a.b` columns, column-oriented; `.jsonl` / `.ndjson`) by drag and
  drop, File → Import or AI access; names, units and comments saved by Novaplot come back.
- Import MATLAB MAT-files (`.mat`, v5–v7 including compressed: numeric, logical, complex as
  re/im columns, char, cell arrays of strings, struct fields as `struct.field`) and NetCDF
  classic / 64-bit offset files (`.nc`, `.cdf`: one sheet per dimension set, 2-D variables also
  as a matrix sheet; units, long names, fill values, scale/offset applied). MAT v7.3 and
  NetCDF-4 (HDF5) files give a clear "not supported yet" message.
- Analysis guide (`docs/guide/GUIDE.md`): a page for each fitting, smoothing and calculus, peak
  and signal tool and, new, for the statistics tools (descriptive statistics, frequencies,
  distribution fit, normality and outlier tests, cross tabulation, t-, z-, variance, proportion
  and Poisson tests, one-way, two-way and repeated-measures ANOVA with post-hoc tests, rank
  tests, correlation, partial correlation and correlation matrix), each with a realistic example
  dataset (`docs/guide/data/*.csv`, with long names and units), figures of input and result
  (box, violin, QQ and ECDF plots with significance brackets), and the computed results with
  statistic, df, p-value, confidence interval, effect size and a plain-language reading. Each
  example can be opened into the project as one undo step (workbook, graphs and the tool's
  result). The whole guide is also a PDF, `docs/guide/Novaplot-Analysis-Guide.pdf`, with a
  table of contents and vector figures.
- Grouped plots: in Plot setup, "Group by" a column (text, categories, or numbers treated as
  categories) splits every Y column into one plot per group value, named `<Y> (<value>)`, with
  colour, symbol shape and line dash set to Same, Increment, By group or By column.
  Rows with an empty group are not plotted. Editing the group column adds
  and removes group plots with the edit (one undo step). AI clients pass `group_by`,
  `group_color`, `group_symbol` and `group_dash` to `create_graph` and `add_plot`.
- Heatmap and contour plots: set a plot's Type to Heatmap or Contour and its Z column to draw Z
  over X/Y data on a regular grid (rows in any order, missing cells blank) as coloured cells
  (optionally smoothed) or as contour lines and filled bands at automatic, counted or listed
  levels, with optional level labels on the lines; colours and colour bar come from Modifiers.
  Scattered XYZ data shows a warning instead.
- Import wizard (File → Import…, or drop text files): a live preview of the first 50 rows with
  delimiter, decimal separator, header rows (Long Name / Units / Comments), lines to skip,
  comment prefix, encoding (UTF-8, Latin-1, UTF-16) and per-column type; "Import with defaults"
  keeps automatic detection. AI clients pass the same options to `import_file` and check them with
  `preview_import`.
- Polar plots: set a layer's Coordinates to Polar to draw line, scatter, line + symbol and area
  plots with X as angle (degrees or radians, zero direction, clockwise or not, full circle or a
  sector) and Y as radius (linear or log, optional hole), with circular and radial grids.
- History panel (View → History): the undo history as a list; click a step to undo or redo to
  exactly that state in one action. AI clients read it with `get_history` and jump with `undo_to`.
- Colour-mapped scatter and bubble charts: scatter and line + symbol plots can take symbol colour
  and size from data columns (Plot → Modifiers), with colour maps (viridis, plasma, inferno,
  magma, cividis, grey, cool–warm, turbo; continuous or in steps) and a colour bar.
- AI access without setup: on start, Novaplot registers itself with Claude Code, Claude Desktop,
  Cursor and Windsurf if installed (only its own entry changes; switch it off in Help → AI access).
- AI access: the AI client's Novaplot connection works while Novaplot is closed and opens Novaplot
  on the first tool call; it reconnects by itself when Novaplot is restarted.
- AI access with several Novaplot windows: the AI uses the most recently focused one; tools
  `list_instances` and `select_instance` choose another.
- AI access: `novaplot --mcp --read-root <dir> --write-root <dir>` lets a headless AI client
  read and write files only inside those folders (links and `..` that lead out are refused).
- AI access: resources `novaplot://project`, `novaplot://commands` and `novaplot://selection`.
- AI access: `list_commands` says whether each command can run now and why not, with a text
  filter and `enabled_only`; `run_command` refuses disabled commands with the same reason.
- AI access: tool `run_batch` runs up to 1000 tool calls in one request, optionally as one undo
  step that is rolled back completely if a step fails.
- AI access: tools `add_reference_line`, `move_layer`, `fill_columns`, `move_annotation` and
  `replace_annotation`.
- Large text columns load faster from CSV files and projects, and repeated values (labels,
  sample names) take much less memory, because equal cells share their text.
- Faster with large data: panning and zooming a graph, the data reader and scrolling a worksheet
  stay smooth with a million points (zooming shows the previous image scaled until it rests).
- Large projects save and open about twice as fast and without holding the whole file in
  memory; projects with many masked rows open much faster. Undo keeps at most 1 GB of
  replaced data (oldest steps are dropped first).
- Project panel: a workbook with several sheets lists them as a tree; click a sheet to show it,
  double-click or "Rename sheet…" to rename it, drag it to reorder the sheets or onto another
  workbook to move it there (plots and formulas follow), "Delete sheet" in its menu.
- Duplicate sheet, Copy sheet and Paste sheet (sheet menu in the project panel, Ctrl/⌘+C/V on a
  sheet or workbook entry, command palette): the copy gets a free name ("Sheet1 (2)"), formulas
  that refer to the sheet itself refer to the copy, references to other sheets stay; plots are
  not copied. One undo step each. AI access: tools `duplicate_sheet` and `move_sheet`.
- Worksheet: Copy with headers (Ctrl/⌘+Alt+C, cell menu) puts Long Name and Units above the
  copied values (choose Short Name, Long Name, Units, Comments under Header rows to copy);
  pasting into Novaplot restores names and units in one undo step. Paste recognises up to three
  text rows over numbers as Long Name/Units/Comments in any data row; Paste values only
  (Ctrl/⌘+Alt+V) keeps them as cells. Copy (Ctrl/⌘+C) still copies values only.
- Worksheet highlighting: one clear selection colour for cells, column headers and row numbers
  (strong for whole columns/rows, light where some cells are selected), hover on headers, and
  columns plotted in the active graph marked by a thin bar in the plot colours under the header
  (taller for the selected plot) instead of a tinted column.
- Plot setup is compact: one row of small, rendered plot-type thumbnails; error and label
  columns can come from any sheet.
- Hovering a curve shows its name, data columns and the nearest point's values.
- "Fit layers to page" brings layers back that were moved off the page or made too small.
- The inspector tree marks hidden parts "(hidden)" so they can be found and shown again.
- Faster with large workbooks: changing a graph property, editing a cell and masking rows no
  longer slow down with the size of the data (e.g. 40 ms → 3 µs with 5 × 1,000,000 values), and
  recalculated formula columns share unchanged rows with the undo history.
- Faster with millions of rows (2,000,000 × 6 values): CSV import 0.93 s → 0.27 s, sorting rows
  235 ms → 78 ms, statistics on columns 185 ms → 51 ms; results are unchanged. Many row inserts
  and deletes no longer fragment column storage (which slowed undo and later edits).
- Faster import of large CSV/TSV files (about 4× for numeric data), clipboard pastes, Excel files
  and CSV export; results are unchanged.
  recalculated formula columns share unchanged rows with the undo history. Formula input
  columns are copied once instead of twice.
- Faster graphs with large data: building a graph with a million points takes about a quarter
  of the time, and labels are laid out once and then reused.
- Faster analysis on large data: fitting a built-in function to a million points takes a
  fraction of a second (automatic start values for Sine, exponentials and power laws no longer
  stall on long data); peak finding, median/percentile filters, Savitzky–Golay and wide CWT
  wavelets are several times faster. Results are the same up to rounding; on more than 1000
  points those start values are estimated from averaged data.
- Autosave no longer stalls the window with large projects: the copy is written in the
  background (e.g. 48 ms → 0.1 ms on the UI thread with 5 × 1,000,000 values).
- The "Set column values" preview no longer recalculates the formula on every frame; it is
  evaluated only when the formula, the column or the data change (smooth on large sheets).
- Faster and better automatic start values for Sine and SineDamp (about 125 ms → 3 ms on 1000
  points, 23 ms on a million): the frequency comes from a periodogram of all points, so fast
  oscillations (thousands of cycles) and unevenly spaced x are found too.
- Faster, smaller PDF and SVG export: a line with a million points exports to PDF in 78 ms
  instead of 0.58 s (3 MB instead of 7 MB) and to SVG in 14 ms instead of 123 ms (5 MB instead
  of 17 MB); with error bars PDF takes 0.47 s instead of 3.6 s. Coordinates are rounded to
  1/100 pt, far below what any printer resolves.
- Smoother graphs with a million points: the hover and selection highlight of a plot is made
  once per view and reduced to the screen's pixel columns (4.5 ms → 0.07 ms per frame), and
  panning a zoomed page prepares the next raster in the background before the view reaches
  its edge (the 30 ms frame when leaving the margin is gone).
- Faster graphs with many objects: clicking into a graph with 100 plots takes 0.4 ms instead of
  2.4 ms; column plots with a million points build in a third of the time and click in 4 µs
  instead of 10 ms; error bands are reduced to the screen's pixel columns like lines.

### Fixed
- Plot polish for the new chart kinds: a Pareto chart's percent scale is the only scale on the
  right axis (no count ticks next to it); logarithmic axes spanning about one decade (a ratio
  forest plot over 0.3–3) get 1-2-5 labels (0.5, 1, 2) instead of a lone "1"; the colour bar of
  a 2D KDE starts at its first filled level; a colour-mapped scatter with marginal panels puts
  its colour bar beyond the right panel; parallel coordinates show a legend entry, and
  clicking an axis selects the plot whose column it shows.
- Project panel: only the entry clicked last looks selected (a workbook and a graph, or a sheet
  and its workbook, no longer at the same time), and Delete (key, Edit menu) deletes only that
  workbook, sheet or graph, also while its sheet has the keyboard focus. Sheets are deleted
  with Delete like workbooks (one undo step); the only sheet of a workbook is not deleted, with
  a message to delete the workbook instead.
- Fit stays available after a fit: it uses the selected curve, else the plot of the selected
  worksheet column (plotting the column first if it has none), else the graph's only data plot.
  Before, Fit was greyed out once the report sheet opened and nothing was selected.
- Panning and zooming (wheel, drag, zoom tool) keep an axis reversed by From > To reversed.
- Axis From larger than To draws the axis reversed instead of ignoring the range.
- Data spanning ±1.8 × 10³⁰⁸ no longer collapses onto one spot of the axis; histograms of such
  values get finite bins.
- Data labels show when zoomed into a long plot (they stopped after the first 2000 rows).
- Grouped and stacked columns have one bar width even when a plot has only few points.
- AI access: new tools insert_rows and delete_rows; get_overview names each sheet's workbook.

### Fixed
- AI access: get_workbook_data reads huge sheets in bounded pages (with next_offset and a
  column choice) instead of answering with millions of rows; create_workbook refuses short
  names that formulas cannot use or that occur twice; export_graph and save_project need an
  absolute path and do not replace an existing file without overwrite: true; malformed layer,
  window or index arguments, reversed mask ranges, unknown document kinds and taken graph
  names are errors instead of silently doing something else; a failed column rename in
  set_column_info no longer leaves the other header changes applied; annotate_point accepts
  plot paths.
- Tick labels of a fixed major step such as 2.5 or 0.25 show all needed decimals (no more
  "2, 5, 8" for 2.5, 5, 7.5); narrow log axes no longer repeat labels ("2, 2, 3").
- Axes spanning ±1.8 × 10³⁰⁸ (sentinel values in data) no longer crash or put ticks outside.
- Date/time axes over huge spans (e.g. nanosecond timestamps) no longer freeze the program.
- Date/time axes with a fixed step of 1.5 s, 90 s or 30 days label the exact time or day
  instead of rounding to whole seconds, minutes or months.
- Histograms, columns and areas on a reversed log Y axis start at its low end; stacked
  columns on a log Y axis draw the bottom plot.
- Renaming a Y column keeps the automatic legend name of its plots instead of freezing the
  old short name.
- Labels: very deeply nested markup or LaTeX (`x^{x^{…}}`, `\sqrt\sqrt…`) no longer crashes the
  app; beyond 64 levels it is reported as an error and shown literally.
- Labels: an infinite or huge font size no longer hangs, and NaN, negative or zero sizes and
  line spacings give an empty label instead of invalid geometry.
- Labels: the Unicode line and paragraph separators (U+2028, U+2029) start a new line instead
  of drawing both lines on top of each other.
- Labels: characters missing from the font inside `$…$` are measured like the box drawn for
  them, so fractions, roots and the label box no longer cut through them.
- Labels: a one-character script keeps its combining accents (`x^é` puts the accent on
  the superscript `e`), in text and in `$…$`.
- The highlight of a hovered or selected plot with more than 20,000 points covers the whole
  curve instead of stopping partway.
- Escape no longer closes the find dialog while the worksheet or another panel has the focus
  (it only does what that panel does with it).
- "Go to row" on an empty sheet says that the sheet has no rows instead of offering
  "Row (1–0)".
- Plot setup keeps its plot list on the right columns when one column is deleted and another
  added in one step (e.g. an AI batch).
- The help's "Operators" entry explains date arithmetic (date ± seconds, date − date, date
  comparisons).
- A zoomed graph in a large window no longer crashes on graphics cards with a texture limit
  below 4096 pixels: the raster stays within the card's limit.
- "Toggle theme" switches from the theme shown, also after the system theme changed (the
  first toggle used to show the same theme again).
- Documents with very long names get a shortened tab title ("…", full name on hover).
- Long or multi-line messages no longer make the status bar taller or push its zoom
  controls away: it shows the first line, shortened, and the full text on hover.
- The command palette ranks matches in names with non-ASCII letters (ä, µ, …) correctly.
- XLSX import reads each sheet only once when merged cells cannot matter (no text cell
  followed by an empty one).

### Fixed
- Pasting an HTML table whose spans would make a grid of more than 10⁸ cells no longer
  allocates gigabytes; the plain-text clipboard is used instead.
- Rohde & Schwarz import: a column named `C`, `CHAN` or `CHANCE` is no longer renamed
  "Channel …"; math definitions written as `"math": "1"` are found.
- CSV with comma delimiter: `"11,125"`-style values (three decimals) are read with a decimal
  comma when the file shows it (`"0,125"`, or an unseparated `12500` in the same column).
- Clipboard: `0,125` / `0.125` count as decimal comma / point when guessing the separator.
- Normality, outlier and distribution fit statistics no longer overflow for values near 1e200.
- Peak finding: `distance` and `wlen` treat points exactly that far apart (e.g. x = 0.1·i)
  the same as for x = i despite rounding.
- F distribution tail and regression ANOVA p-value accurate for a large denominator df
  (≥ 10⁵) with more than one numerator df (was about 10⁻⁸ relative error).
- Linear interpolation of values near ±1.8e308 gives finite results instead of NaN/∞.
- Undo and redo put the selection back on the object it was on: after undoing a layer or plot
  move, Delete no longer acts on the object that now has the old position.
- Formula columns of one sheet no longer hold each other's row count: when their source sheet
  shrinks, they and the sheet shrink with it.
- Removing a plot from a graph that is not active no longer leaves a selection that does not
  exist (Duplicate then crashed); Duplicate on a stale selection reports an error.
- Annotations (MCP, scripts) with a data or layer-area point on layer 0 or below are rejected
  instead of being added and never drawn.
- Moving or copying cells no longer reads every row of a block that reaches far below the data,
  and rejects targets beyond the last possible row; huge column, layer or row numbers from AI
  clients give an error instead of a crash.
- A failed group of operations (e.g. the plot setup dialog) no longer leaves a graph or workbook
  active that the rollback removed.
- Formulas with long sums such as `A+B+C+…` (more than 256 terms) are no longer rejected as
  "nested too deeply"; only real nesting (parentheses, calls, `^`) is limited.
- Date arithmetic in formulas keeps dates: `Date + 3600` and `max(Date, …)` give a date/time
  column, `Date - Date` and `diff(Date)` give seconds.
- A formula column that takes its rows from a longer column of another sheet keeps them when
  its own sheet has fewer rows (typing one value no longer makes it fail).
- Inserting or deleting rows recalculates formulas in other sheets that read the changed sheet.
- `round(1.005, 2)` is 1.01 and `round(0.285, 2)` is 0.29 (halves as written in decimal).
- `atan2(-0, -1)` is pi, as documented, instead of -pi.
- Student t and F distributions with many degrees of freedom: quantiles are accurate (t₀.₉₇₅
  was 1.83 instead of 1.96 at 10⁷), the F quantile no longer hangs for a large denominator df,
  and regression and Grubbs p-values stay accurate for millions of points.
- Histograms: a bin width far smaller than the data range fails with a message instead of
  exhausting memory, and the width rule no longer leaves the maximum outside the last bin.
- Descriptive statistics of huge values (around 10²⁰⁰) give a finite SD, skewness and
  confidence interval instead of ∞/NaN.
- Peak integration between bases no longer cuts dips on positive ground (or peaks below zero)
  off at their apex; anchor baselines with a repeated last x give values instead of NaN; CWT
  peak finding matches SciPy for fractional wavelet lengths.
- SNR and THD of a tone close to DC: the leaked DC offset no longer counts as signal, and the
  fundamental's leakage no longer counts as distortion.
- Coherence stays within 0…1 with the median option (it now always averages with the mean).
- FFT filter: an excessive constant padding length fails with a message instead of crashing.
- PDF and SVG export: points with missing (NaN) or infinite coordinates no longer drop or break
  the whole curve; it is drawn up to the gap and continues after it.
- PDF export: a dash pattern of only zero lengths (or with negative entries) is drawn as a solid
  line, as in SVG and on screen, instead of producing a file viewers may reject; SVG treats
  invalid patterns the same way.
- SVG export of a page with zero, negative or missing size fails with a message instead of
  writing an invalid file; groups with an invalid transform and images with a negative or
  invalid size no longer produce invalid SVG.
- PNG export at a huge resolution (e.g. 10 000 dpi) fails with a message instead of exhausting
  memory; the limit is 268 million pixels.
- Unticking "Auto" of an axis minimum or maximum keeps the range the axis shows instead of
  setting it to 0 (invalid on log axes).
- Delete with a part of an annotation selected (a callout's text) deletes the annotation
  instead of hiding the text.
- Drawing tools are refused in presentation view, and the selection tool there switches the
  zoom tool off.
- Dropping worksheet cells back onto their own position no longer records an undo step.
- Crash recovery with several kept copies: restoring one no longer offers the next, whose
  Restore replaced the work just restored; the others are offered at the next start.
- "Set column values", Smooth and the math dialogs (differentiate, integrate, …) stay on their
  workbook when a workbook before it is deleted or moved
  meanwhile (e.g. by AI access) instead of setting the formula in another one.
- AI access: a huge smoothing or derivative window no longer crashes Novaplot (out of memory),
  and huge layer numbers or row offsets give an error instead of a crash.
- Pasting HTML from the clipboard no longer crashes on a stray `=` followed by a non-ASCII
  character inside a tag.
- CSV import: quoted fields with line breaks stay one row (they split rows before, also in
  Novaplot's own CSV export); files with old Mac line ends (CR only) are read as several rows.
- CSV import: a stray quote inside a field (`5" disk`) no longer joins it with the following
  fields; spaces inside quotes are kept, and the export quotes text with leading or trailing
  spaces.
- CSV import: in a single column, an empty line is a missing value instead of being dropped
  (later values moved up a row).
- CSV import: UTF-16 files (Excel "Unicode text") and Windows-1252 characters such as `€`
  are read correctly.
- CSV import: decimal commas in a comma-separated file (quoted, as the CSV export writes them),
  thousands separators (`1,234.5`, `1.234,5`), dates as `31.12.2024 10:00` or `2024/12/31`
  and complex numbers (`1+2i`, as exported) are recognised; a file with only a header row
  gives named, empty columns.
- Excel import: date cells after the year 2262 or before 1900 keep their number instead of
  crashing or becoming a wrong date.
- Graph: dragging an axis title no longer tries to move it like the graph title (with the
  graph title's position); it pans the layer like other parts of the axis.
- Graph: every pan, text move and legend move is its own undo step, also when two follow
  each other quickly.
- Fit dialog: switching to a plot of another graph takes the preview curve off the first
  graph; the dialog stays on its plot when plots before it are deleted or moved (and closes
  when its plot is gone) instead of fitting another plot.
- Cursors: renaming a plot keeps its cursors; between two points the read-out names the
  rows of both points, also when rows with missing values lie between them.
- Add axis break: the default break of a narrow range far from zero (e.g. 1000 … 1000.1)
  no longer fails with "The axis has no range to break".
- Fit layers to page also fixes a layer whose area link points to itself or a later layer.
- Worksheet: Replace with an empty text clears matching cells in numeric and date columns
  instead of failing.
- Worksheet: complex values (`3-4i`, `2i`) can be typed and pasted, also as copied from Novaplot.
- Worksheet: pasting right of the last column no longer crashes; the columns in between are added.
- Worksheet: too large numbers typed into an integer column are refused instead of stored as
  9223372036854775807; row numbers beyond 100 million are refused instead of crashing.
- Worksheet: characters typed faster than the sheet redraws are no longer lost.
- Worksheet: Delete or Cut on a block with header cells is one undo step.
- Worksheet: pasting one value into a selection with a formula column fills the other columns
  instead of failing.
- Worksheet: very large and small numbers are edited and copied as `1e300`, not 301 digits.
- Worksheet: filling columns with a repeated pattern and changing a column type are fast on
  large sheets (they took minutes for 100 000 rows).
- Faster saving and opening of projects with masked rows in long columns.
- Fit reports refer to their graph by name: after deleting, moving, renaming or duplicating
  graphs the report names the right graph ("(deleted)" once it is gone); reports in older
  projects are upgraded on opening.
- Fitting: start values close to a bound of 0 (e.g. a width or half period below 0.001) are
  kept instead of being raised to 0.001, which made such fits end in a wrong minimum.
- Fitting: data with fewer different x values than free parameters (e.g. all x equal) is
  refused instead of giving meaningless parameters with small errors.
- Fitting: a fit whose χ² overflows (values near 1e308) fails with a message instead of being
  reported as converged with infinite errors.
- Fitting: σ ≤ 0 in the weight column names the worksheet row (it named a point index), and
  invalid bounds name the parameter.
- Confidence limits of fits and column statistics with more than 1000 degrees of freedom use
  the right t quantile (with 10 million points it was 1.83 instead of 1.96: limits too narrow).
- Statistics on columns: a constant column (e.g. 0.1 in every row) has SD 0 and no skewness or
  kurtosis; its mean could round above the maximum.
- Normalize to area: descending x (e.g. wavenumbers) no longer turns the curve upside down.
- Smooth and the math dialogs stay on their column when columns before it are deleted or
  moved (and close when it is gone); the interpolation source sheet and columns follow too.
- Unticking "Auto" of an axis range on a large graph is fast: it uses the range the view
  already drew instead of laying out the graph again.
- Export graph and the zoom commands are greyed out without a graph.
- Right-click on the font of a text or the graph title shows the text's menu, not the layer's.
- Help: the formula operators row (`&& || !`) no longer breaks the table in `docs/HELP.md`.
- Plot setup: a row whose Y is its own X no longer moves the chosen error and label columns of
  the following rows onto other plots.
- Find and replace: "Selected columns only" follows the columns when columns are deleted or
  moved, and does not search other columns of another workbook.
- Opening a document that no longer exists adds no empty tab.
- Two quick "Apply to both axes" clicks are two undo steps.

### Fixed
- Number settings no longer accept infinity (e.g. a reference line at `inf`): such a project
  could be saved but not opened again. A graph that still has such a value is not saved over the
  previous file; the message names the graph.
- Opening a project whose graph has no layers (hand-edited file) gives it one empty layer
  instead of crashing later.
- Saving makes sure the file is on disk before it replaces the previous one, and a failed save
  no longer renames the project.
- Crash recovery no longer offers (or deletes on "Discard") the autosave copy of another
  Novaplot window that is still running.
- Renaming a column no longer crashes when a fit report sheet has a second `source` entry.
- Renaming a workbook changes only analysis report sources, not imported `source` metadata that
  starts with the workbook name, and also finds reports of sheets whose name contains `: `.
- Deleting a workbook or graph before the active one keeps the active one (another document
  became active).
- Workbooks added by import or AI access with brackets in the name, or a sheet name already in
  use, get a valid unique name instead of a broken sheet of a missing workbook.
- Formulas nested very deeply (e.g. thousands of parentheses) give an error ("nested too
  deeply") instead of crashing the app.
- Formulas: `sum` and `mean` of data containing infinity give ±infinity instead of NaN.
- Formulas: a shorter column reads as missing values below its last row, so `B * 2` or `A + B`
  work when B has fewer rows than the sheet (before: "gives 3 values, but the workbook has 5
  rows" or "columns have different lengths").
- Formulas: categorical columns are their labels (text), so `if(G == "ctrl", A, 0)` works.
- Formulas: `NaN` can be written for a missing value, as the help and the formula dialog's
  example show (before: "unknown name 'NaN'").
- Circular formulas from a project file (A uses B, B uses A) fail with "circular dependency"
  when recalculated instead of computing from each other's old values.
- Faster zooming into large data: on screen, curve parts outside the plot area are left out,
  dense error bars and solid drop lines are drawn once per pixel (a million error bars: about
  1 s → 70 ms to draw), and only what lies in the visible part of the page is drawn. Exports
  keep every point.

### Fixed
- Zoomed-in scatter plots with many points showed only a few symbols: thinning counted the
  symbols outside the plot area as well.
- Duplicating a workbook: formulas of the copy that name the workbook itself
  (`[Book1]col(A)`, `[Book1]Sheet2!col(A)`) now refer to the copy, not the original.
- Fit and statistics reports: the "source" text follows when the fitted data's workbook,
  sheet or column is renamed.
- A formula column in an empty sheet takes its rows from the formula (e.g.
  `[Book2]col(A) * 2`) instead of failing with "gives N values, but the workbook has 0
  rows"; a formula without a length of its own (`i`, a constant) says how to add rows.
- Undo, Redo and other commands from the toolbar, menu or palette while a cell editor is
  open first commit the edit: Undo undoes exactly that edit, and an edit is never applied to
  a column that was removed or moved meanwhile.
- Cursors, the format popup, drags in progress, zoom boxes, the layer-contents dialog and the
  project panel's copy/paste target no longer act on another plot, layer or graph after a
  delete, undo or move; they follow the change or are dropped.
- Closing a graph tab no longer leaves its popup open and shortcuts acting on the hidden graph.
- Editing shortcuts (delete, undo/redo, paste, duplicate) are blocked in presentation view.
- Dimension lines are listed as "Dimension line (Δx, Δy)"; the zoom tool is also in the View
  menu.
- Analysis tools in presentation view: a floating toolbar (bottom centre, hides after 2 s
  without mouse movement) with data reader, cursors, zoom tool, Rescale and Exit; their
  shortcuts work too. With a tool on, the arrows move the cursor and Page Up/Page Down switch
  graphs; Esc leaves the tool first. Without a tool, clicks do not select or edit the graph.
- "LaTeX / markup" checkbox in the font settings of every text (titles, axis titles, tick
  labels, legend, data labels, annotations, reference-line labels, tick-table rows): switch it
  off to show the text exactly as typed, so `$`, `^`, `_`, `\` and `*` appear literally. On by
  default; existing projects keep markup.
- Presentation view (F5, View menu, or Present in the status bar): the active graph full
  screen on a neutral background without menus, toolbar and panels. Left/right arrow or
  Page Up/Page Down step through the graphs; Esc or F5 leaves and restores the layout.
- Zoom tool (Alt/Option+Z, toolbar ⊞): drag a box in a layer to zoom its axes to it (both Y
  axes of a double-Y graph; a flat or narrow box zooms only X or only Y), click to zoom in 2×,
  Alt/Option+click to zoom out. Each zoom is one undo step; Esc leaves the tool.
- Status bar controls for the page view of the active graph: zoom tool, zoom −, zoom %,
  zoom +, Fit and Present. Fit page now keeps the active tool.
- Shift+drag moves a layer (panel or inset) on the page, also when you grab one of its plots
  or its grid; layers on the same area (double-Y) move along. While Shift is held the pointer
  becomes a move cursor, the layer is outlined and the status bar says so. Texts, legends and
  annotations keep moving as before; in a drawing tool Shift still keeps 15° steps. A selected
  layer shows corner handles to resize it (Shift keeps the aspect ratio). One undo step per drag.
- Copy and paste plots in the project panel: select a plot entry and press Ctrl/⌘+C, then
  select a graph, layer or plot entry and press Ctrl/⌘+V to paste a copy (style kept) at the
  end of the graph's first layer, of the layer, or right after the plot. Also in the
  right-click menus of the panel and the graph (Copy plot, Paste plot) and as Edit commands.
  Each paste is one undo step. Worksheet copy/paste and Copy/Paste format are unchanged.
- Duplicate to: the right-click menu of a plot (graph and project panel) copies it into any
  layer of the graph, its own one included, or into a new inset.
- Add inset with this plot: an inset on the plot's area showing the same curve, e.g. to zoom
  into a detail, in one step (right-click a plot, or Graph menu).
- Plots can take their data from different workbooks and sheets: one layer may hold plots
  of several workbooks, and one plot may take X from one sheet and Y from another (rows are
  paired by index; the shorter column sets the number of points). Set it in the inspector
  (Plot › Data: Workbook, X workbook; error and label workbooks) or by AI clients
  (`create_graph`/`add_plot` with `data` entries or `x_workbook`, new tool `set_plot_data`).
  Renaming workbooks, sheets and columns keeps such plots working. The project explorer and
  the AI overview show each plot's data as "Book2!B vs Book1!A".
- Column designations are numbered by X group (X1 Y1 yEr1 X2 Y2 Z2 L2 …): every Y, Z, error
  and label column belongs to the nearest X column to its left. Plotting columns without an
  explicit X uses each column's own designated X, so Y columns of different X groups are
  plotted against their own X. AI clients read them with `describe_designations`.
- Worksheet column headers show the designation (A (X1), B (Y1), C (yEr1), D (X2) …); the
  tooltip names the X column a Y column belongs to.
- Plot setup is reworked: a sheet tree on the left, the columns of the chosen sheet in the
  middle and a plot list on the right with one row per plot (Y and X as Book!column with
  designation, error and label columns, left or right Y axis, plot type). Collect plots from
  several sheets and workbooks with Add, Replace and Remove, pick any column as X, and plot
  them at once (one undo step) into a new graph, an existing layer, a new right-Y layer or a
  new panel. The gallery previews show the whole plot list, including right Y axes.
- Layer contents (Plot › Layer contents…, also in the project panel's right-click menus):
  the plots of every layer of a graph with their data; replace a plot's X, Y, error or label
  column by a column of any sheet, move a plot to another layer or axis, add or remove plots.
- The project panel shows graphs with several layers as a tree: graph, then one entry per
  layer ("Panel 1", "Right Y (on panel 1)", "Inset 1", with the layer name), then its plots.
  Drag plots onto another layer entry or between plots to move them (Alt/Option copies); a
  plot dropped on a graph goes to its first layer. Click a layer entry to select it; its
  right-click menu deletes or duplicates it and adds a right Y axis, panel or inset.
- Plot data is shown with sheet and designation everywhere: "Book2!B (Y1) vs Book1!A (X1)"
  in the project panel, and every column of a selected plot (also errors and labels) at the
  top of the inspector and on the Plot tab of the format popup.
- Annotations: lines, arrows, rectangles, ellipses, brackets, dimension lines and text
  callouts on graphs. Each point is placed on the page, in a layer's plot area, in data
  coordinates (it stays on the data when the axes are zoomed or panned) or as an offset from
  the first point, so a callout's text follows its point. Arrow heads (filled, stealth, open,
  bar, dot) at either or both ends, line and fill style, text with font, background and frame,
  drawing above or below the data and clipping to the layer. Texts may show the points' values
  with {x}, {y}, {x2}, {y2}, {dx} and {dy}, formatted like the tick labels; a dimension line
  shows Δx and Δy. Annotations are saved, exported and undoable, edited in the inspector and the
  format popup (Annotation, Text, Line & fill tabs), and can be duplicated and deleted.
- Drawing tools (Annotate menu, toolbar, right-click › Draw): text, arrow, line, rectangle,
  ellipse, bracket and dimension line (Alt+T, A, L, R, E, K, M). Drag on the graph to draw;
  ends near a data point snap to it and stay on the data when the axes change (hold Alt to
  place them freely on the page), Shift keeps 15° steps or draws squares and circles, Esc
  leaves the tool. The new annotation is selected: drag it to move it, drag its square end
  handles to reshape it (they snap to data points too), drag a callout's text to move only the
  text, double-click to format it. Every drag is one undo step.
- Cursor read-out: Label A, Label B (a callout with the cursor's values) and Dimension A–B
  (a dimension line with Δx and Δy between the cursors). In the data reader, right-click a
  point › Annotate this point.
- AI access: `add_annotation`, `annotate_point` (label a data point) and `add_dimension`
  (dimension line between two data points); the overview lists each graph's annotations.
- Legend entries follow the Y label: a plot without a name of its own shows the long name of
  its Y column (or its short name), and follows it when the column is renamed. Type a name
  in the plot's Name field to override it.
- The double-click format popup and the cursor read-out can be dragged to another place.
- Statistical plot types: histogram, box, violin, strip (jitter), normal QQ and ECDF, in the
  worksheet's Plot menu (Statistics), in Plot setup and as plot Type. They are drawn from the
  raw Y values; several columns as box, violin or strip stand side by side, and a text X column
  splits each plot into groups per category. Settings in the format popup's Statistics tab:
  histogram bins (automatic, Freedman–Diaconis, Sturges, Scott, number, width, first edge),
  height (count, probability, density, cumulative) and a normal or kernel-density curve; box
  whiskers (1.5 IQR, min–max, 5–95 %, 10–90 %), notches, mean marker and outliers; violin
  bandwidth (Scott, Silverman, factor), inner box, quartiles or points, and cut at the data;
  reproducible strip jitter (seed); QQ reference line through the quartiles; ECDF steps.
  Axis titles follow the type (Count/Density, Theoretical quantiles, Cumulative probability).
- Data reader (View ▸ Data reader, Ctrl/⌘+Shift+D): hovering a plot area marks the nearest data
  point of the nearest curve (double-Y layers included) with its plot, row, X and Y (dates and
  categories as text). A click pins cursor A, the next one B. Esc leaves the reader.
- Cursors (View ▸ Cursors, Ctrl/⌘+Shift+K): two cursors A and B on the curves with a read-out of
  their X and Y, Δx, Δy, slope Δy/Δx, 1/Δx and the mean, minimum and maximum of the curve between
  them. Drag a cursor along its curve (optionally interpolating between points), move the active
  one point by point with ←/→ (Shift: 10 points), switch with Tab. Copy values copies the
  read-out as tab-separated text; Reference line adds a vertical or horizontal reference line at
  a cursor (undoable). Cursors are part of the view only: not saved, no undo steps.
- Panel grids (Graph ▸ Panels 2 × 1, 1 × 2, 2 × 2, 3 × 1, also in the page and layer context
  menu ▸ Arrange panels): arranges the panels in a grid, adding empty panels as needed. Shared X
  shows X labels only on the bottom row, shared Y shows Y labels only on the left column. AI
  clients get the `arrange_panels` tool with any number of rows and columns.
- Axis context menu ▸ Add axis break (leaves out the middle 10 % of the current range) and
  Add tick-label row (an unplotted column of the plot's workbook); AI tools `add_axis_break`
  and `add_tick_table_row`.
- Axis colour from plot (Axis → Colour from plot): line, ticks, labels and title take the colour
  of the first plot using the axis. Switched on automatically for the Y axes of double-Y and
  multi-Y graphs, so each axis is easy to match with its curve.
- Axis breaks (Axis → Breaks): leave out a range of values, e.g. to show a few large outliers
  without squeezing the rest. Each break sets the left-out range, where the gap sits along the
  axis (in %), the gap width and the marks on the axis line (slanted lines or a zigzag). Works on
  X and Y, on linear and log axes; ticks and grid lines skip the range and data lines are
  interrupted at the gap. Picking and panning keep working across breaks.
- Tick-label tables (Axis → Labels → table rows): extra rows of worksheet values under the tick
  labels (or beside them on Y axes), with optional row titles. On category axes
  each column shows the value of its category, on numeric axes the value of the point nearest
  to the tick.
- Isometric layers (Layer → Isometric): one data unit is equally long on X and Y, so circles
  stay round; the automatic range of one axis is widened around its centre.
- Custom formula scale (Axis → Scale → Custom formula): a forward formula of x (e.g. `x^2`)
  and its inverse (`sqrt(x)`); the formulas are checked against each other, ticks are placed
  through the inverse at round values. Invalid formulas draw a linear axis.
- Formula-scale ticks are chosen like matplotlib's locators: round values (1, 2, 2.5 or 5 × 10ⁿ
  apart) of which those too close on the axis are dropped, so the labels look evenly spaced
  (`x^2` on 0…10 gives 0, 4, 6, 8, 10); minor ticks in between where there is room.
- Axis breaks: grid and reference lines no longer cross the gap of the other axis, points
  inside a left-out range draw no symbols, labels or error bars, and the marks "None (gap only)"
  leave just the gap.
- Column math (Analysis menu and the column header menu ▸ Column math): differentiate (central
  differences or Savitzky–Golay, first or second derivative), integrate (trapezoid or Simpson;
  cumulative integral column plus area, absolute area and peak position), normalize (max,
  range [0, 1], area, z-score, divide by a value) and interpolate Y columns of another sheet
  onto the X column of the active sheet (linear, natural cubic spline, nearest; optional
  extrapolation). Results are new columns, one undo step each; AI clients get the tools
  `differentiate_column`, `integrate_column`, `normalize_column` and `interpolate_columns`.
- Double-Y and multi-Y graphs: "Add right Y axis" (Ctrl/⌘+Alt+Y, or right-click a layer) puts a
  second layer on the same plot area with its own right Y axis and the shared X axis; each
  further one gets an axis further right. "Plot ▸ Double Y" and the plot setup ("New double-Y
  graph") plot the first selected column on the left axis and the others on right axes. One
  legend lists all plots; panning moves all Y axes, the wheel over a Y axis zooms only that axis,
  and columns dropped on the right quarter of the area go to the right axis.
- Stacked panels and insets: "Add panel below" stacks panels with a shared X range (only the
  bottom one shows X labels), "Stack panels" re-arranges them, "Add inset" places a small layer
  with its own axes inside the selected one.
- Layer links (Layer → Links): a layer can use the plot area, the X range or the Y range of an
  earlier layer, and choose whether its data uses the left or the right Y axis. Axes have an
  "Offset" to move them outwards. Grids of the top and right axes are now drawn too.
- Error bars and error bands: columns set as "Y error" (or "X error") right of a Y column are
  drawn as error bars automatically; two Y error columns give asymmetric errors. Switch to a
  shaded band, change caps, line and fill under Plot → Error bars (double-click a bar).
- Several column plots in one layer stand side by side, stacked or overlapping
  (Layer → Columns), with an adjustable gap.
- Drop lines from the points to the axes, and data labels (the Y value or a label column,
  above, below, left, right or centred) for every plot.
- Statistics on columns and smoothing (Analysis menu, or right-click column headers):
  "Statistics on columns" writes N, missing, mean, SD, SE, min, quartiles, median, max, sum,
  skewness, kurtosis and the 95 % confidence interval of the mean of the selected columns to
  a new sheet DescStats1; "Smooth…" inserts a smoothed copy of a column (moving average,
  Savitzky–Golay, LOWESS, Gaussian kernel or median filter) right after it. Masked cells are
  left out; both are one undo step and available to AI clients (MCP).
- Plot setup (Plot → Plot setup…, Ctrl/⌘+Alt+P, or right-click columns → Plot): choose any
  sheet, assign the X column and one or more Y columns, compare plot types in previews drawn
  from your data, and plot into a new graph or into an existing graph.
- Nonlinear curve fitting (Analysis → Fit…, Ctrl/⌘+Shift+Y, or right-click a plot): pick a
  function from the library (Gauss, Lorentz, ExpDec1, Boltzmann, …, searchable by category),
  see the curve with automatic start values as a dashed preview on the graph, fix parameters
  or set bounds, and press Fit. Novaplot adds the fitted curve to the layer, a report sheet
  `FitNL1` (parameters ± standard errors, t-value, Prob>|t|, 95 % limits, N, DOF, reduced χ²,
  R², adj. R², RMSE, AIC, BIC) and a sheet `FitNLCurve1` with the curve and the residuals,
  all as one undo step. Masked points are left out; an error column can weight the points
  (instrumental). AI clients use the MCP tools `list_fit_functions` and `fit_plot`.
- Math in labels: write LaTeX between `$…$` in titles, axis titles, legends and texts, e.g.
  `$\frac{dI}{dt}$`, `$\sqrt{x^2+y^2}$`, `$\int_0^\infty e^{-x^2}\,dx$`, `$\Delta T$ (K)`.
  Fractions, roots, sums and integrals with limits, growing brackets, accents and Greek
  letters are supported. A single `$` that is not part of a formula is written `\$`.
- New axis scales: probability, logit, symmetric log (with adjustable linear range) and
  square root. Date/time columns get a calendar time axis automatically; text columns on X
  give a category axis with the names as labels.
- Reference lines and bands in a layer (inspector: Layer → References), drawn below the data.
- Workbooks can have several worksheets: sheet tabs above the grid (click to switch,
  double-click to rename, right-click to add or delete, "+" or Ctrl/⌘+Shift+T to add).
  Formulas reach other sheets with `Sheet2!col(A)` and other workbooks with
  `[Book2]Sheet1!col(A)`; renaming a sheet or workbook updates formulas and plots.
  Excel/ODS files open as one workbook with one sheet per spreadsheet sheet.
- Format popup: double-click any part of a graph (title, axis, tick labels, axis title, grid
  line, plot, legend, layer, page, text) to edit it in a compact popup next to the pointer,
  with tabs per topic (e.g. an axis: Scale, Line & ticks, Labels, Title, Grid; the grid tab
  also has "Apply to both axes"). Changes apply live and undo step by step. Also via
  Format… (Ctrl/⌘+1) and at the top of the right-click menu. Double-clicking a text opens
  it with the text field ready for typing.
- Stronger contrast in the user interface: brighter text, visible separators and widget
  borders, clearer difference between panels, documents and input fields (dark and light).
- The project panel lists the plots of every graph with their data source
  (`Name · Book: Y vs X`); click one to select it in the graph, double-click to open its
  workbook. Hovering a workbook tells which graphs plot it.
- Importing data files no longer creates a graph automatically; the data opens in a workbook.
  Plot it from the worksheet (select columns → Plot) or by dragging columns onto a graph.
- Worksheet: date cells showed and copied raw nanoseconds; they now show, edit and copy as
  `2024-05-01 12:00:00`, and copied dates paste back into date columns.
- Worksheet: Ctrl/⌘+Z while typing in a cell undid the previous change of the project
  instead of the typing; text typed into a cell is committed when you switch to another tab or
  sheet instead of staying open in the hidden sheet.
- Worksheet: large pastes are much faster (200 000 cells in about a second instead of
  40 s), and pasting a block into the header rows past the last column no longer makes the
  new columns text columns.
- Renaming a workbook or sheet now also updates the tick-label table rows that show its
  columns; deleting columns, sheets or workbooks removes the rows that showed them.
- Deleting a workbook removes the plots of its data (as deleting a sheet already did), so a
  new workbook that gets the same name no longer shows up in old graphs. Deleting the first
  sheet of a workbook no longer redirects `[Book]col(A)` formulas of other workbooks to the
  next sheet: they now name the deleted sheet and report the error.
- Setting one error column of a plot from another sheet clears the plot's other error
  columns instead of silently reading columns of the same name from that sheet.
- Deleting a layer deletes the annotations drawn in its data or plot area; before, they stayed
  invisible in the project.
- Paste plot follows renamed workbooks and sheets, and refuses (with a message) when the
  copied plot's data no longer exists, e.g. after undoing a rename.
- Numbers in saved projects are read back exactly (some values changed in the last digit).
- Operations that combine several steps (e.g. Plot setup) are undone as one step also when
  the undo history is full.
- AI access: new tools `set_column_role`, `delete_columns`, `sort_rows`, `document` (rename,
  duplicate, delete, move workbooks and graphs) and `check_project`, which lists references to
  missing sheets, columns or layers.
- Add plot… (right-click a layer, Graph menu, Ctrl/⌘+Shift+A) no longer adds the next
  unplotted column by itself: it opens Plot setup aimed at that layer with an empty plot list,
  so you choose exactly the columns.
- The same data can be plotted more than once: twice in one layer, in another layer or in an
  inset of the same graph. Duplicating a plot with an automatic name keeps that name.
- The project panel (left) and the inspector (right) can be resized by dragging their edge
  (project panel 120 to 600 points). Long entries such as plot names with their data are cut
  with "…" and shown in full in the tooltip, instead of fixing the panel's width.
- New graph (toolbar, menu, Ctrl/⌘+G, command palette) plots only the columns selected in
  the worksheet, each against its designated X, instead of every column of the workbook.
  Without a selection it opens Plot setup and says what to select.
- Plot from the worksheet's right-click menu plots only the selected columns: a selected row
  (or a cell in it) no longer counts as a selection of every column, so it plots just the
  clicked column. "Add plot" adds only Y columns, not error or label columns.
- Selecting several whole columns of large worksheets no longer makes the program sluggish.
- Closing or deleting a tab no longer closes other tabs; after deleting, reordering or undoing,
  every tab keeps showing its document. The "close all tabs" button of a tab group is gone.
- Escape closes the Find and Go to row dialogs.

- The status bar shows count, sum, mean, SD, min and max of the selected worksheet cells
  (several ranges allowed; text and masked cells are counted separately, not included).
- Mask cells or rows (Column → Mask cells, or right-click the cells or row numbers): masked
  values are shown red and struck through and are left out of plots, fits and statistics.
  Unmask cells restores them; masks are saved in the project and can be undone.
- Find (Ctrl/⌘+F) and Replace (Ctrl/⌘+Alt/Option+F) in the active workbook: match case, whole
  cell, numeric tolerance, selected columns only. Find next moves the cursor to the match;
  Replace all is one undo step, skips formula columns and recalculates dependent formulas.
- Go to row (Ctrl/⌘+Alt/Option+G) moves the worksheet cursor to a row number.
- When a plot is selected in a graph, its X and Y columns are tinted in the worksheet.
- AI clients can mask cells and find/replace with the MCP tools `mask_cells` and
  `replace_cells`; `get_workbook_data` reports masked rows.
- Drag column headers onto a graph to plot them in that layer, onto the bottom axis to use the
  column as X, or onto "Graphs" in the project panel for a new graph. Workbooks can be dragged
  from the project panel onto graphs too. Drop targets are highlighted, a label at the pointer
  says what will happen, and each drop is one undo step.
- Select a plot and drag its legend entry to reorder the legend, or drag the plot (curve or
  legend entry) to another layer or graph; Alt/Option copies it.
- Reorder worksheet columns by dragging their headers, and workbooks and graphs by dragging
  them in the project panel.
- Drag the border of a selected cell block to move it within the worksheet (Alt/Option copies).
- AI clients can do the same with the MCP tools `add_columns_to_layer`, `set_layer_x`,
  `move_plot`, `move_columns` and `move_cells`.
- The graph view now uses the same renderer as export: the graph looks identical on screen and
  in PDF/SVG/PNG files, including superscripts, subscripts and Greek letters.
- Right-click a column header → Sort worksheet by this column (ascending or descending): rows
  stay together, missing values go last, formulas recalculate, undo restores the order.
- Import Excel (.xlsx, .xlsm, .xls) and OpenDocument (.ods) files: every non-empty sheet becomes a
  workbook, header rows become long names and units, dates stay dates, error cells become
  missing values. Same detection as for CSV.
- Right-click a column header → Fill with: row numbers, a sequence, or uniform or normal random
  numbers (reproducible, a different seed per column).
- Autosave and crash recovery: while a project has unsaved changes, Novaplot keeps a copy (at
  most once a minute). If Novaplot does not close normally, the next start offers to restore it.
  File → Open recent lists the last ten project files.
- File → Export graph (Ctrl/⌘+E) and right-click → Export: PDF and SVG as vector graphics, PNG
  at 300 dpi. Export uses the new layout engine with real superscripts, subscripts and Greek
  letters in labels. AI clients use the MCP tool `export_graph`.
- Copy, cut and paste in worksheets (Ctrl/⌘+C/X/V and right-click), in both directions with
  Excel, LibreOffice Calc, Google Sheets and other spreadsheet and plotting programs. A table
  with a header copied from Excel and pasted into the first data row gets its header as Long Name
  and Units; German number formats (1.234,5) are recognised; pasting a wider block adds columns
  (text columns where the data is
  text); one value pasted into a larger selection fills it. Right-click a row number to insert
  or delete rows.
- Right-click menus everywhere. On a graph, right-click selects the part under the pointer and
  offers what fits it: properties (Alt/Option+Enter), copy/paste format, plot type, add plot,
  text or layer, legend, grid, rescale, duplicate, delete. In worksheets, right-click a column
  header to set column values, rename, set the column as X/Y/error/label, plot the selected
  columns (line, scatter, line + symbol, column, area), add or delete columns; right-click cells
  to edit, clear, set column values or plot. In the project panel, right-click a workbook or
  graph to open, rename, duplicate, plot, export or delete it; double-click renames.
- Worksheets are editable: click, Shift-click and Ctrl/⌘-click to select cells, ranges and
  several ranges; click a column header or row number to select the whole column or row;
  Ctrl/⌘+A selects all. Move with the arrow keys, Tab, Enter, Page Up/Down, Home/End and
  Ctrl/⌘+arrows. Start typing (or press F2, or double-click) to edit a cell; Enter or Tab
  confirms and moves on, Esc cancels, Delete clears the selection. Numbers may use a decimal
  comma. Typing in the empty row below the data adds rows. Formulas that use an edited column
  update immediately, and every edit can be undone.
- The header rows Long Name, Units, Comments and F(x)= (column formula) are edited the same
  way, directly in the sheet. Double-click a column header to rename the column; formulas and
  plots that use it are updated. AI clients use the new MCP tools `set_cells` and
  `set_column_info`.
- Project files: File → Save project (Ctrl/⌘+S), Save project as (Ctrl/⌘+Shift+S) and
  Open project (Ctrl/⌘+O) store everything in one `.novaplot` file: workbooks with all column
  types, missing and masked values, metadata and formulas, and all graphs. Data is stored
  compressed (Apache Arrow), so files are usually smaller than the original CSV. Opening a
  project file from a newer Novaplot version gives a clear message instead of wrong data.
  The window title shows the file name and • for unsaved changes; Novaplot asks before
  discarding them (quit, new, open). Drop a `.novaplot` file onto the window or pass it on the
  command line to open it. AI clients use the MCP tools `save_project` and `open_project`.
- Column formulas: Column → Set column values (Ctrl/⌘+Shift+F) or double-click a column header
  computes a column from a formula such as `sin(2*pi*A) * 1e3` or `B - mean(B)`, with a live
  preview and about 40 functions (math, statistics, `diff`, `cumsum`, `shift`, `if`). Columns
  update automatically when the columns they use change, also across workbooks. Errors show
  where the problem is and suggest names ("did you mean sqrt?"); circular formulas are rejected.
  Also: Column → Add column (Ctrl/⌘+Alt/Option+N) and Recalculate (F9). AI clients use the new
  MCP tool `set_column_formula`.
- Import CSV/TSV/TXT/DAT files: File → Import (Ctrl/⌘+I), drag & drop onto the window, or
  `novaplot file.csv`. Delimiter, decimal comma, header (also in comment lines), metadata
  comments and column types are detected. Rohde & Schwarz oscilloscope exports get names and
  units (time/voltage, FFT frequency). Each file becomes a workbook with a graph.
- Automatic axis titles use metric prefixes for readable tick labels (0.008 V → 8 mV).
- Smooth display of curves with hundreds of thousands of points (min/max reduction per pixel).
- AI access via the Model Context Protocol (MCP): AI assistants such as Claude can create
  workbooks, plot data, read and change every property of every graph part, run every command
  and take screenshots. `novaplot --mcp-attach` controls the open window (changes appear live and
  are logged and undoable), `novaplot --mcp` runs headless. Setup: Help → AI access (MCP).
- Main window with project panel, document tabs, inspector and message log. All panels can be
  shown and hidden, and document tabs can be rearranged and split.
- Plot format: every part of a graph (page, title, layers, axes, ticks, tick labels, axis titles,
  grids, plots, lines, symbols, fills, legend, fonts, texts) can be selected and every property
  changed in the inspector.
- Click any part of a graph to select it. Drag texts and legends, pan and zoom axes with the mouse.
- Plot types: line, scatter, line + symbol, column, area.
- Axis scales: linear, log₁₀, ln, log₂, reciprocal. Automatic or fixed ranges, tick steps and
  label formats (decimal, scientific, engineering, SI prefix).
- Copy format / paste format between parts of the same type.
- Undo and redo for every change.
- Keyboard shortcuts for frequent commands, a command palette (Ctrl/⌘+K) and tooltips everywhere.
- This help page, generated from the application itself.
- Data store: numeric, integer, text, date/time, categorical and complex columns with missing
  values and masks.
