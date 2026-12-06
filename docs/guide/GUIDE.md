# Introduction

This guide covers Novaplot's analysis tools and workflows with small, realistic examples. Each example describes when to use the tool, how to run it in the app, and what to look for in the result. Novaplot generates the figures and tables from the example data.

## How to use this guide

Each page follows the same order: a short explanation, the example data with the formula it was generated from, the steps in the app (**How to**), one or two figures, and a table of results. Tools that do not have a menu entry yet are marked with a **Menu coming** note that says what you can already do, in the app or through AI access (MCP).

## The example datasets

Every example has its own dataset in the folder `docs/guide/data`, named after the page (e.g. `data/nonlinear-fit.csv`). The files are plain CSV: the first line holds the column names, the second the units, then the values. Import them with **File → Import** and two header rows. The data is generated from the stated formulas with a fixed random seed, so it is the same on every computer.

> **Open example:** use the **Open example** button on the example's page in the help tab. It loads the dataset as a workbook, draws the example graph and runs the tool, all as one step that **Undo** removes again.

| Page | What it shows | Rows | In the menu |
|---|---|---:|---|
| Nonlinear curve fit | Fit a model function to data and get the parameters with their errors. | 101 | yes |
| Fit function library and automatic start values | Standard models with automatic start values. | 101 | yes |
| Linear regression with ANOVA | Straight-line fit with ANOVA table, confidence and prediction bands. | 21 | coming |
| Polynomial regression | Quadratic and higher-order polynomial fits with ANOVA. | 29 | coming |
| Smoothing: moving average, Savitzky–Golay, LOWESS | Remove noise while keeping the shape of the curve. | 401 | yes |
| Differentiate | Slope of a measured curve, with or without smoothing. | 201 | yes |
| Integrate | Area under a curve and the cumulative integral. | 121 | yes |
| Normalize | Rescale curves to compare their shapes. | 151 | yes |
| Interpolate | Values of a curve at new x positions. | 36 | yes |
| Baseline correction | Remove a curved background under peaks. | 1601 | yes |
| Peak finding | Locate peaks and measure height, prominence and width. | 1001 | yes |
| Peak integration | Area, centroid and area fraction of every peak. | 1001 | yes |
| Multi-peak fit | Fit overlapping peaks together. | 751 | yes |
| FFT spectrum and windows | Frequencies and amplitudes of the tones in a signal. | 1000 | yes |
| Power spectral density (Welch) | Noise level and power per frequency. | 2000 | yes |
| Filters: FFT, IIR and FIR | Remove hum and noise with low-pass filters. | 1000 | yes |
| Correlation and time delay | Delay and similarity of two signals. | 1000 | yes |
| Signal-to-noise ratio and distortion | SNR and THD of a test tone. | 1000 | yes |
| Spectrogram (STFT) | How the spectrum of a signal changes in time. | 2000 | yes |
| Continuous wavelet transform | Wavelet power over time and period, with significance. | 600 | yes |
| Wavelet denoising | Remove noise and keep edges with wavelets. | 1024 | yes |
| Descriptive statistics | Mean, SD, quartiles and more for each column. | 20 | yes |
| Frequency counts and histogram | Bin counts, relative and cumulative frequencies. | 200 | coming |
| Distribution fit | Maximum-likelihood fit with AIC, BIC and goodness of fit. | 150 | coming |
| Normality tests | Shapiro–Wilk, Anderson–Darling and others with QQ plots. | 50 | yes |
| Outlier tests | Grubbs, Dixon, ESD, Tukey fences and modified z-score. | 20 | yes |
| Cross tabulation and χ² test | Contingency table, χ² test of independence and Cramér's V. | 240 | yes |
| t-tests | One-sample, two-sample (Welch, Student) and paired t-tests. | 24 | yes |
| z-tests | Mean against a target or two means, with known σ. | 30 | yes |
| Variance tests | F, χ², Levene and Bartlett tests of spread. | 15 | yes |
| Proportion and binomial tests | Exact binomial test, one and two proportions. | 10 | yes |
| Poisson rate tests | Event rate against a target and rate ratio of two sources. | 30 | yes |
| One-way ANOVA with Tukey post-hoc test | Several group means, Welch's ANOVA and Tukey's HSD. | 12 | yes |
| Two-way ANOVA with interaction | Two factors and their interaction. | 8 | yes |
| Repeated-measures ANOVA | Conditions measured on the same subjects, with sphericity checks. | 12 | yes |
| Wilcoxon and Mann–Whitney tests | Rank tests for two groups and for paired data. | 16 | yes |
| Kruskal–Wallis and Dunn's test | Several groups by ranks, with pairwise comparisons. | 10 | yes |
| Friedman test | Ranks within subjects for repeated ratings. | 10 | yes |
| Kolmogorov–Smirnov two-sample test | Compare whole distributions by their ECDFs. | 80 | yes |
| Pearson, Spearman and Kendall correlation | Correlation coefficients with tests and intervals. | 40 | yes |
| Partial correlation | Correlation with the effect of a third variable removed. | 40 | yes |
| Correlation matrix | All pairwise correlations as a heatmap. | 60 | yes |
| Principal component analysis | Eigenvalues, loadings, scree plot and biplot. | 50 | yes |
| k-means cluster analysis | Clusters, centroids and a scatter plot coloured by cluster. | 75 | yes |
| ROC curve and AUC | AUC with DeLong standard error, and the comparison of two scores. | 60 | yes |
| Kaplan–Meier survival analysis | Survival curves with censoring, median survival and the log-rank test. | 23 | yes |
| X̄–R control chart | Subgroup means and ranges with control limits and run rules. | 125 | yes |
| I-MR control chart (individuals) | Individual values and moving ranges with control limits. | 40 | yes |
| p control chart (proportion defective) | Proportion defective with per-sample limits. | 30 | yes |
| Process capability (Cp, Cpk, Pp, Ppk) | Capability indices with confidence intervals and expected ppm. | 100 | yes |
| Autocorrelation (ACF and PACF) | How strongly a series depends on its own past. | 200 | yes |
| ARIMA model and forecast | Fit an ARIMA model and forecast with a prediction band. | 144 | yes |
| Exponential smoothing (Holt–Winters) | Forecast a series with trend and seasonality. | 96 | yes |
| Seasonal decomposition (STL) | Split a series into trend, seasonal pattern and remainder. | 120 | yes |
| X-ray diffraction: peaks, lattice, size and rocking curve | Peak table, lattice parameter, crystallite size and rocking-curve width of a film. | 501 | yes |
| Pole figure and Find pole | Intensity over tilt χ and rotation φ as a polar map, with the pole found. | 612 | yes |
| Import of Rigaku .ras and MATLAB .mat files | XRD scans with their wavelength, MAT-file variables with a picker and X detection. | 401 | yes |
| Project check | Find references that point nowhere and settings of a newer Novaplot. | 21 | coming |
| Fit workbench | Compare fits, share a peak centre and fit an XYZ surface. | 49 | yes |
| Analysis pane | Preview smoothing and replace its result in place. | 17 | yes |
| Results panel | Read, copy and open a curve's statistics table. | 9 | yes |
| Row filters | Limit the rows shown and used by a linked plot. | 9 | yes |
| Graph styles | Use a journal preset and share a style across figures. | 7 | yes |

# Workspace

Each project folder in Novaplot has its own unbounded workspace canvas where workbooks, graphs and notes sit side by side as frames instead of document tabs. You can pan and zoom the canvas, arrange and group-move frames, organise documents in folders with custom explorer columns and presentation order, write Markdown notes with clickable links, and show linked copies of a workbook across folders.

> **Worked example:** Click **Open example** on any page of this chapter to load a sample calibration project (`data/workspace.csv`, 21 rows) with two folders (`Data` and `Report`), workbook `Calibration`, graphs `Calibration fit` and `Residuals`, notes `LabLog` and `ReportNote`, and a linked copy of `Calibration` shown in `Report`. One **Undo** removes the entire example.

## Canvas workspace

Every folder displays its documents as **frames** on an unbounded 2D canvas. Tool pages (Help, Preferences, Start and the Fit workbench) still open as dock tabs beside the workspace.

### Frames

- **Title bar:** shows the document's icon, name and area colour stripe (green for data, orange for analysis reports, blue for graphs), with **Minimise**, **Maximise / Restore** and **Close** buttons on the right.
- **Move and resize:** click any frame to bring it to the front and make it active; drag its title bar to move it, or drag any edge or corner to resize it (down to 200 × 120 canvas units).
- **Frame states:** **Minimise** places the title bar in a row along the bottom of the view; **Maximise** (or double-clicking the title bar) fills the workspace; **Close** (`Ctrl/⌘+W`) hides the frame while keeping the document in the project. Use **View → Frames → Show all in folder** or double-click in the explorer to reopen closed frames.
- **Layout persistence:** frame positions, sizes and states are saved in the project file, while data **Undo / Redo** leaves your frame layout as you arranged it. Set default frame dimensions and whether new frames open maximised in **Edit → Preferences…** (Workspace).

### Panning and zooming

- **Pan:** middle-drag or `Space` + drag pans anywhere, including over frames, without moving them. Mouse wheel or two-finger scroll pans over empty space or over inactive frames; a two-finger scroll that started on empty canvas stays latched across frames until you pause briefly. Over the active frame at 100 %, scrolling goes to that sheet or graph.
- **Zoom:** `Ctrl/⌘` + mouse wheel or pinch zooms the workspace between 30 % and 100 %. At 100 % frame contents are interactive; below 100 % clicking brings a frame to the front and dragging moves it; below 50 % frames draw lightweight thumbnails (a page picture for graphs, first rows for workbooks, first lines for notes).
- **Canvas background:** double-click empty canvas to create a new workbook, or right-click it for new documents, zoom and arrangement commands.

### Selection and arrangement

Drag a rubber-band box on the empty canvas (`Shift` adds) or `Shift` + click frame title bars to select several frames; dragging one selected title bar moves all selected normal frames together. `Esc` or clicking empty canvas clears the selection. Under **View → Frames** (and the canvas context menu):

| Command | Shortcut | What it does |
|---|---|---|
| **Close frame / other frames** | `Ctrl/⌘+W` | Hides the front frame (or every other frame) in this folder. |
| **Next / Previous frame** | `Ctrl+Tab` / `Ctrl+Shift+Tab` | Cycles through shown frames of the current folder. |
| **Zoom to fit all frames** |  | Fits all shown frames of the folder into view (30 %–100 %). |
| **Zoom to selection** |  | Fits the selected frames (or the front frame) into view. |
| **Workspace at 100 %** |  | Restores interactive 100 % zoom centred on the current view. |
| **Cascade frames** |  | Stacks shown frames diagonally from the top-left of the view. |
| **Tile horizontally / vertically** |  | Fills the visible area with shown frames side by side or stacked. |
| **Arrange by type** |  | Places workbooks in a left column and graphs in a grid beside them, keeping sizes. |
| **Align frames left / top** |  | Aligns 2 or more selected frames to the leftmost or topmost edge. |
| **Distribute frames horizontally / vertically** |  | Spaces 3 or more selected frames evenly between the outer two. |

### Minimap

When no frame is maximised, the **minimap** in the bottom-right corner shows every shown frame in its type colour and the current viewport as an accent outline. Click or drag inside the minimap to pan the workspace without raising or moving frames underneath. Toggle it with **View → Frames → Minimap** (or **Minimap** in Preferences).

### Worked example: arrange and overview

1. Open the workspace example (`Data` and `Report` folders) and switch to folder `Report` in the project explorer.
2. Zoom out with **View → Frames → Zoom to fit all frames** (or `Ctrl/⌘` + wheel) to see `Calibration`, `Calibration fit`, `Residuals` and `ReportNote` together, then drag on the minimap to pan.
3. Return to **Workspace at 100 %**, drag a rubber-band box around `Calibration fit` and `Residuals` on the empty canvas, and test **Align frames left** or **Arrange by type**.

## Project explorer

The **Project panel** (`Ctrl/⌘+B`) shows the project as one tree, like the sidebar of a file manager: the project is the root, under it its folders, under each folder the documents filed or linked there, and under a document its parts. Where a document is, is read off its indentation.

| Word | Means | In the tree |
|---|---|---|
| **Project** | the `.novaplot` file | the root, with a briefcase icon and the word `project` |
| **Folder** | a folder of the project; each has its own canvas | folder icon; the folder on the canvas has an open folder icon, a bold name and an accent bar |
| **Workbook** | a data document with one or more sheets | table icon, detail `rows × columns` or `N sheets` |
| **Sheet** | one table of a workbook | grid icon, under its workbook (also when it is the only one) |
| **Graph** | a figure document: one page with one or more layers | chart icon, detail `N plots` |
| **Layer** | a coordinate frame (axes) on a graph's page | stack icon, only for graphs with several layers |
| **Plot** | one data series drawn in a layer | the icon of its plot type (line, scatter, column …) |
| **Note** | a text document | note icon |
| **Linked copy** | the same document shown in another folder | link icon after the name, detail `from` and the name of its home folder |

### Folders and navigation

- **Canvas line:** the line under the search field names the folder on the canvas, for example `Canvas: Demo › Figures`; click a part to show that folder.
- **Folders:** click the project root or any folder to show its canvas; the folder opens in the tree. The triangles fold folders and documents.
- **New:** the **New** menu in the header makes a workbook, graph, note or folder in the folder on the canvas, or imports data; **File → New → New folder** does the same. Right-click a folder for **New** (in that folder), **Show all in folder**, **Rename folder…** (renames in place and moves its documents and subfolders along) or **Delete folder** (enabled only when the folder holds no documents). Empty folders are saved with the project.
- **Move documents:** drag any workbook or graph onto a folder row to move it there (one undo step); `Alt/Option` shows it there too as a linked copy. A folded folder opens when you hold a document over it.
- **Not on the canvas:** a document without a visible frame on the canvas of its folder is drawn weak and italic with the detail `not on canvas`; double-click it to show it there.
- **Search:** typing in **Search all folders** keeps the tree's shape and shows only the matches with their folders (workbook, sheet, column, graph, plot, note and folder names and note text); the matching text is bold and a line counts the results.
- **Keys:** the Up and Down arrow keys move through the rows, Right opens a row or goes to its first child, Left closes it or goes to its parent, `Home`/`End` jump to the first/last row, `Enter` opens the document (or shows the folder), `F2` renames, `Delete` deletes the selected document or an empty folder. Eye icons next to layers and plots hide and show them.

### Details and sorting

The `…` menu in the header chooses which types are listed (**Workbooks**, **Graphs**, **Notes**), the **Details** shown right of the names (stored in the **Explorer columns** preference; **Size** by default), the sort order (**Sort by** Type, then name, by default; folders always come first), **Show plots and sheets**, the list **All workbooks** (every workbook of the project with its folder) and **Collapse all folders**:

| Detail | Shown content |
|---|---|
| **Type** | `Workbook`, `Graph` or `Note`. |
| **Size** | Rows × columns of a workbook's first sheet (or its number of sheets), plot count of a graph, or line count of a note; `from` and the home folder's name for a linked copy and `not on canvas` for a document off the canvas. |
| **Comment** | Workbook metadata (`comment`, `comments`, `description`, `title` or `long name`). |
| **Order** | The graph's **Presentation order** number, if set. |

Details are left out first when the panel is narrow.

### Presentation order

Every graph has a **Presentation order** property in the inspector (and MCP `set_properties`). When stepping through **Presentation view** (`F5`, using `Page Down`/`Page Up` or Left/Right arrows) or running **Export all graphs…** (`Ctrl/⌘+Shift+E` with `{n}` numbering), graphs in the current folder are ordered as follows:

1. Graphs with a **Presentation order** come first, sorted ascending (ties keep canvas reading order).
2. Graphs without one follow in **canvas reading order**: top to bottom, then left to right (frames whose top edges differ by less than 40 % of the row height belong to the same row).
3. Graphs without a placed frame come last in project order.

### Worked example: folders, columns and order

1. In the worked example, click `Data` and `Report` in the tree to see each folder's documents and canvas.
2. Click `…` in the explorer's header and turn on **Type**, **Comment** and **Order** under **Details** (widen the panel if they do not fit). `Calibration` shows `21 × 3` and `"Pt100 sensor run 1"`; `Calibration fit` and `Residuals` show presentation order `1` and `2`.
3. Press `F5` in folder `Report` to step from `Calibration fit` to `Residuals` in presentation order, then press `Esc` to exit.

## Notes

Notes are a third document kind alongside workbooks and graphs, designed for lab logs, analysis checklists and cross-document navigation.

### Creating and editing

- Choose **File → New → New note** or right-click the empty workspace canvas and choose **New note**. A new note (`Note1`, …) opens in the current folder ready for typing.
- Click inside a note's body to edit its Markdown text; press `Esc` or click outside the note to render it again and record the edit as one undo step.

### Supported Markdown and document links

| Syntax | Rendered result |
|---|---|
| `# Heading`, `## Subheading` | Section headings (levels 1–6). |
| `- item` or `* item` | Bulleted list item. |
| `**bold**`, `*italic*`, `~~deleted~~` | Strong, emphasized or struck-through text. |
| `1. sample`, `- [ ] calibrate` | Numbered list or clickable task. Indent nested items with spaces. |
| `> observation`, `---` | Quotation or horizontal rule. |
| `$x^2$`, `$$\frac{a}{b}$$` | Inline or centred display equation. Write `\$` for a literal dollar sign. |
| `[[Document name]]`, `[[Book/Sheet]]` | Open a workbook, sheet, graph or note. Links follow document renames. |
| `[paper](https://example.org)` | Open a web link in the browser. |
| `[value]{color=#c0392b bg=#fff3a0 size=1.4}` | Foreground colour, highlight and size relative to the **Note font size** preference. |

Use backticks for inline code and three backticks on separate lines around a code block. Simple pipe tables have a header, a separator row such as `| --- | --- |`, and data rows. Add `{align=center}`, `{align=right}` or `{align=left}` on its own line after a paragraph to set its alignment.

The note toolbar formats the selection or the word at the cursor. Type `[[` to search for a document. Choose it with the arrow keys and Enter. **Insert document link** also lets you use the selection as the link label, for example `[[Book/Sheet|measurements]]`. AI clients read the source and its link targets with **get_properties** and edit the Markdown directly with **set_note_text**.

Clicking a `[[Document name]]` link switches to that document's folder if needed, opens or restores its frame and brings it to the front. If no matching document exists, a notice reports the missing name.

### Explorer and AI access

Notes appear in the project explorer with type `Note` and size in lines, are included in explorer search (both name and body text), and can be opened, renamed (`F2`), duplicated or deleted from their context menu. They are saved in the project file (format 5+) and are accessible to AI clients via `create_note`, `set_note_text` and `get_overview`.

### Worked example: following links

1. Open `LabLog` in folder `Data` and click `[[Calibration fit]]` or `[[ReportNote]]` to jump straight to the `Report` folder and raise that document.
2. Click the body of `ReportNote` to add a bullet, then click outside or press `Esc` to render it as one undo step.

## Linked copies across folders

Workbooks can supply plots and formulas across any folder in the project. **Linked copies** (references) let you keep a workbook in its home folder while showing the exact same live workbook as a frame on another folder's canvas.

### Home folder and linked copies

- **One document, multiple frames:** every document has one **home folder** and can also be shown as a linked copy in other folders. Editing cells, formulas or metadata anywhere updates the single shared workbook everywhere, while each folder keeps its own frame position, size and state.
- **Folder rules:** moving a document into a folder where it already has a linked copy promotes that placement to its home folder. A folder containing only linked copies counts as empty and can be deleted (dropping those placements without deleting the home document).

### Link badge and cross-folder sources

Plots reference workbooks by name across the entire project, so graphs in `Report` can plot `Calibration` in `Data` directly. In the session model and MCP (`get_overview`, `document` action `show_in_folder` / `remove_from_folder`, and `move_frame` with `folder`), linked copies are already supported (saved in project format 6+).

> **Coming to the window (`WS-8b`–`WS-8d`):** Graphs that plot data from another folder will display a **link badge** on their title bar and explorer row with a menu to **Place linked copy here** or **Go to workbook**, an optional **Home** column in the explorer, `Alt/Option`-drag to place a linked copy, and **Show dependents** / **Show sources here** commands.

### Unlink and delete

| Action | What happens | Undo |
|---|---|---|
| **Remove from folder** | Hides the linked copy in that folder; the home document and other placements stay untouched (refused on the home folder). | One undo step |
| **Unlink** | Replaces the linked copy in that folder with an independent copy (new ID, new name, all sheets copied, same frame rectangle) so later edits diverge. | One undo step |
| **Delete everywhere** | Deletes the home document and removes all linked copies across other folders. | One undo step |
| **Unlink the others (on delete)** | Turns every linked copy in other folders into an independent copy first, then deletes the original in its home folder. | One undo step |

### Worked example: inspecting linked copies

1. In the worked example, `Calibration` has its home folder `Data` (next to `LabLog`) and a linked copy in `Report` (next to `Calibration fit`, `Residuals` and `ReportNote`).
2. Edit a cell or mask a point in `Calibration` from either folder and verify that both `Calibration fit` and `Residuals` update immediately.
3. Through AI access (`get_overview` and `document` actions `remove_from_folder`, `unlink` or `delete` with `unlink_others`), or the upcoming window menu (`WS-8b`), you can split the copy in `Report` into an independent `Calibration1` workbook or remove the link cleanly.

# Fitting

Fitting finds the parameters of a model that describe the data best. Nonlinear fits work with any model from the function library; linear and polynomial regression are the special cases that can be solved directly and come with an analysis of variance.

## Nonlinear curve fit

A nonlinear fit adjusts the parameters of a model function until the curve passes as closely as possible through the data (least squares, Levenberg–Marquardt). It reports each parameter with its standard error and confidence interval, and statistics of the fit quality such as R² and the reduced χ². The residuals (data minus curve) show whether the model describes the data.

**When to use it:** When you know (or want to test) the functional form of your data: a decay, a peak, a growth curve, a dose response. Use it to extract physical constants such as a time constant or a peak position with their uncertainties.

### Example data

The voltage of a capacitor discharging through a resistor, sampled every 0.1 s for 10 s: `U(t) = 0.5 + 4.5·exp(−t / 2.2 s) V` plus normally distributed noise with σ = 0.06 V. The dataset has 101 rows and is in `data/nonlinear-fit.csv`.

### How to

1. Select the plot of the measured voltage in the graph (click a data point).
2. Choose **Analysis → Fit…** (`Cmd+Shift+Y`).
3. Pick `ExpDec1` from the function list; the start values are guessed automatically and shown as a dashed preview.
4. Press **Fit**. The fitted curve is added to the graph, the parameters and statistics go to the report sheet `FitNL1`, the curve and the residuals to `FitNLCurve1`.

![Capacitor discharge: measured voltage (points) and the fitted ExpDec1 curve; the callout marks one time constant.](fig/nonlinear-fit.png)

![Residuals of the fit (data − curve): they scatter evenly around zero, as they should for a good model.](fig/nonlinear-fit-2.png)

### Results

**Fitted parameters of `y = y0 + A1·exp(−x/t1)`**

| Parameter | Value ± standard error | 95 % confidence interval | True value |
|---|---:|---:|---:|
| `y0` | 0.490 ± 0.013 | 0.4654 … 0.5156 | 0.5000 |
| `A1` | 4.474 ± 0.024 | 4.4262 … 4.5212 | 4.500 |
| `t1` | 2.238 ± 0.028 | 2.1819 … 2.2937 | 2.200 |

**Fit statistics**

| Statistic | Value |
|---|---:|
| Points | 101 |
| R² | 0.99748 |
| Adjusted R² | 0.99743 |
| Reduced χ² | 0.00342 |
| RMSE (residual SD) | 0.0585 |
| Iterations | 5 |

## Fit function library and automatic start values

The fit function library holds the common models (peaks, exponentials, growth and sigmoid curves, polynomials, periodic and pharmacological functions). For every function Novaplot guesses start values from the data, so most fits converge without any manual input.

**When to use it:** Whenever you fit a standard model: choose it from the library instead of typing a formula. Look at the start values when a fit does not converge; they show what the guess made of your data.

### Example data

A DNA melting curve: normalised fluorescence against temperature from 40 °C to 90 °C in steps of 0.5 °C, a Boltzmann sigmoid `F(T) = 0.08 + (0.95 − 0.08) / (1 + exp((T − 65.3 °C) / 2.4 °C))` plus noise with σ = 0.015. The dataset has 101 rows and is in `data/fit-library.csv`.

### How to

1. Select the plot of the fluorescence.
2. Choose **Analysis → Fit…** and type `Boltzmann` in the search field of the function list.
3. Check the dashed preview of the automatic start values (here it already lies close to the data).
4. Press **Fit**; the report sheet lists A1, A2, x0 (the melting temperature) and dx with their errors.

![Melting curve with the automatic start values of the Boltzmann function (dashed) and the fitted curve; the line marks the melting temperature x0.](fig/fit-library.png)

### Results

**Boltzmann: `y = A2 + (A1 - A2)/(1 + exp((x - x0)/dx))`**

| Parameter | Meaning | Start value | Fitted ± error | True value |
|---|---|---:|---:|---:|
| `A1` | Initial value (left plateau) | 0.9545 | 0.9501 ± 0.0025 | 0.9500 |
| `A2` | Final value (right plateau) | 0.09235 | 0.0834 ± 0.0026 | 0.08000 |
| `x0` | Centre (half-way point) | 64.89 | 65.270 ± 0.053 | 65.30 |
| `dx` | Time constant (width) of the step | 2.176 | 2.388 ± 0.046 | 2.400 |

**Fit statistics**

| Statistic | Value |
|---|---:|
| Points | 101 |
| R² | 0.99866 |
| Adjusted R² | 0.99862 |
| Reduced χ² | 2.13e-4 |
| RMSE (residual SD) | 0.0146 |
| Iterations | 6 |

## Linear regression with ANOVA

Linear regression fits a straight line `y = a + b·x` by least squares. Besides the coefficients with standard errors, t values and p values it reports the analysis of variance (ANOVA): how much of the scatter of y the line explains, and an F test of whether the slope differs from zero. Confidence bands show where the true line lies; prediction bands where new measurements will fall.

**When to use it:** For calibration curves, proportionality checks and any trend that is linear in its parameters. Use the prediction band to state the uncertainty of a value read off the calibration.

### Example data

The calibration of a Pt100 temperature sensor: resistance at 0, 5, …, 100 °C, `R(T) = 100 Ω + 0.385 Ω/°C · T` plus noise with σ = 0.15 Ω. The dataset has 21 rows and is in `data/linear-regression.csv`.

> **Menu coming:** a regression dialog with the ANOVA table and the bands. Today you can fit the `Line` function with **Analysis → Fit…** (same coefficients and standard errors), and AI clients can do the same with the MCP tool `fit_plot`.

![Pt100 calibration points with the regression line. On this scale the bands are hidden behind the line; the next figure shows them.](fig/linear-regression.png)

![Residuals of the calibration with the 95 % confidence band of the line (dashed) and the 95 % prediction band for single measurements (dotted), drawn around zero.](fig/linear-regression-2.png)

### Results

**Coefficients**

| Term | Value ± SE | t value | p value | 95 % interval | True |
|---|---:|---:|---:|---:|---:|
| Intercept a (Ω) | 99.960 ± 0.049 | 2023 | 3.91e-52 | 99.857 … 100.06 | 100.0 |
| Slope b (Ω/°C) | 0.38502 ± 0.00085 | 455.4 | 7.85e-40 | 0.38325 … 0.38679 | 0.3850 |

**Analysis of variance**

| Source | DF | Sum of squares | Mean square | F value | Prob > F |
|---|---:|---:|---:|---:|---:|
| Model | 1 | 2853.66 | 2853.66 | 207418 | 7.85e-40 |
| Error | 19 | 0.2614 | 0.01376 |  |  |
| Total | 20 | 2853.92 |  |  |  |

**Goodness of fit**

| Statistic | Value |
|---|---:|
| Points | 21 |
| R² | 0.999908 |
| Adjusted R² | 0.999904 |
| Residual standard deviation | 0.117 |

## Polynomial regression

Polynomial regression fits `y = c₀ + c₁·x + … + cₖ·xᵏ`. It is still a linear least-squares problem, so it needs no start values and always finds the best coefficients. The ANOVA table and R² work as for the straight line.

**When to use it:** When a straight line is not enough but the curvature is smooth, or when theory predicts a polynomial (as the parabola of a thrown object). Keep the order low: high orders follow the noise and swing between the points.

### Example data

The height of a ball thrown upwards, filmed at 20 frames per second: `h(t) = 1.8 m + 6.5 m/s · t − ½ · 9.81 m/s² · t²` plus noise with σ = 0.03 m. The coefficient of t² gives the gravitational acceleration. The dataset has 29 rows and is in `data/polynomial-regression.csv`.

> **Menu coming:** a regression dialog with polynomial order and ANOVA table. Today the polynomials `Poly2`…`Poly4` of the fit library give the same coefficients with **Analysis → Fit…** (MCP tool `fit_plot`).

![Height of the thrown ball with the fitted parabola and its bands; the residuals below show no remaining curvature.](fig/polynomial-regression.png)

### Results

**Coefficients**

| Term | Value ± SE | t value | p value | 95 % interval | True |
|---|---:|---:|---:|---:|---:|
| c0 = h0 (m) | 1.811 ± 0.019 | 94.62 | 1.56e-34 | 1.7719 … 1.8506 | 1.800 |
| c1 = v0 (m/s) | 6.432 ± 0.063 | 101.6 | 2.46e-35 | 6.3021 … 6.5624 | 6.500 |
| c2 = −g/2 (m/s²) | -4.844 ± 0.044 | -110.9 | 2.55e-36 | -4.9342 … -4.7546 | -4.905 |

**Analysis of variance**

| Source | DF | Sum of squares | Mean square | F value | Prob > F |
|---|---:|---:|---:|---:|---:|
| Model | 2 | 17.2364 | 8.61819 | 6378.45 | 1.02e-35 |
| Error | 26 | 0.03513 | 0.001351 |  |  |
| Total | 28 | 17.2715 |  |  |  |

**Goodness of fit**

| Statistic | Value |
|---|---:|
| Points | 29 |
| R² | 0.997966 |
| Adjusted R² | 0.997810 |
| Residual standard deviation | 0.0368 |

**Derived quantities**

| Quantity | From the fit | True |
|---|---:|---:|
| Gravitational acceleration g = −2·c2 | 9.689 ± 0.087 | 9.81 |
| Time of the highest point −c1 / (2·c2) | 0.6639 | 0.6626 |

# Smoothing and calculus

These tools work on worksheet columns and insert their result as a new column right after the source, so the original data is never changed. Masked cells count as missing values.

## Smoothing: moving average, Savitzky–Golay, LOWESS

Smoothing removes noise from a curve by replacing each point with a local average. The **moving average** takes the mean of a window of points; **Savitzky–Golay** fits a small polynomial in the window and so keeps peaks and edges sharper; **LOWESS** fits a weighted straight line around every point and also works for unevenly spaced x.

**When to use it:** To show the trend of noisy measurements, or before taking derivatives. Choose the window by the width of the features you want to keep: a window wider than a peak flattens it.

### Example data

A noisy sensor signal: `y(t) = 2·sin(2π · 0.3 Hz · t) + 1.5·exp(−((t − 6 s) / 0.25 s)²) mV` plus noise with σ = 0.3 mV, 401 points from 0 to 10 s. The noise-free signal is included for comparison. The dataset has 401 rows and is in `data/smoothing.csv`.

### How to

1. Click the header of the `Signal` column in the workbook.
2. Choose **Analysis → Smooth…**, pick a method and its window.
3. Press **OK**; the smoothed copy is inserted right after the column. Repeat for the other methods.
4. Drag the new columns onto the graph to compare them.

![Noisy sensor signal (grey points) smoothed by a moving average over 15 points, Savitzky–Golay over 31 points (cubic) and LOWESS with fraction 0.06; the dashed line is the noise-free signal.](fig/smoothing.png)

![Zoom on the narrow bump at 6 s: every method lowers it a little; Savitzky–Golay keeps most of its height, LOWESS with this fraction the least.](fig/smoothing-2.png)

### Results

**Deviation from the noise-free signal and height of the bump at t = 6 s**

| Curve | RMS deviation (mV) | Value at 6 s (mV) |
|---|---:|---:|
| Noisy signal | 0.302 | -0.243 |
| moving average, window 15 | 0.102 | -0.541 |
| Savitzky–Golay, window 31, order 3 | 0.0902 | -0.496 |
| LOWESS, fraction 0.06 | 0.110 | -0.639 |
| Noise-free signal | 0 | -0.402 |

## Differentiate

Differentiation computes the slope dy/dx of a measured curve. **Central differences** use the two neighbours of each point and work for uneven x, but amplify noise. **Savitzky–Golay** differentiates a local polynomial fit and smooths at the same time.

**When to use it:** To get a velocity from positions, a current from a charge, a rate from a concentration, or to locate turning points (where the derivative has a maximum).

### Example data

The position of a cart oscillating on a track, recorded at 50 Hz for 4 s: `x(t) = 0.8 m · (1 − cos(π t / 2 s))` plus noise with σ = 2 mm. The exact velocity `v(t) = 0.4π m/s · sin(π t / 2 s)` is included for comparison. The dataset has 201 rows and is in `data/differentiate.csv`.

### How to

1. Click the header of the `Position` column.
2. Choose **Analysis → Differentiate…**, select the order (1st derivative) and the method.
3. Press **OK**; the derivative is inserted after the column with the units m/s.

![Top: measured position of the cart. Bottom: its derivative by central differences (noisy) and by Savitzky–Golay (smooth), with the exact velocity dashed.](fig/differentiate.png)

### Results

**Velocity from the measured positions**

| Method | Largest velocity (m/s) | at t (s) | RMS error (m/s) |
|---|---:|---:|---:|
| 1st derivative, central differences | 1.360 | 1.06 | 0.0731 |
| 1st derivative, Savitzky–Golay, window 21, order 3 | 1.258 | 1.06 | 0.0130 |
| Exact velocity | 1.257 | 1.00 | 0 |

## Integrate

Integration computes the area under a curve by the trapezoid rule (or Simpson's rule) and writes the running (cumulative) integral as a new column. The total area, the absolute area and the position of the largest value are reported.

**When to use it:** To turn a power into an energy, a flow into a volume, a current into a charge, or to measure the area of a peak.

### Example data

The electrical power of a heater during one heating cycle, sampled every 5 s for 10 min: 50 W standby plus 1200 W switched on at 60 s and off at 360 s with soft edges, `P(t) = 50 + 1200·(σ((t − 60 s) / 8 s) − σ((t − 360 s) / 8 s)) W` with the logistic function σ, plus noise with σ = 10 W. The dataset has 121 rows and is in `data/integrate.csv`.

### How to

1. Click the header of the `Power` column.
2. Choose **Analysis → Integrate…** and the rule (trapezoid).
3. Press **OK**; the cumulative energy is inserted after the column and the status bar reports the total area.

![Top: power of the heater (the shaded area is the energy). Bottom: the cumulative integral, which ends at the total energy.](fig/integrate.png)

### Results

**Integral of the power**

| Quantity | Value | Unit |
|---|---:|---|
| Energy (area under the curve) | 389931 | J |
| Energy | 0.1083 | kWh |
| Absolute area | 389931 | J |
| Largest power | 1272.7 | W |
| at time | 245.0 | s |
| Expected energy 1200 W · 300 s + 50 W · 600 s | 390000 | J |

## Normalize

Normalisation rescales a column so that curves of different size can be compared: to a largest value of 1, to the range [0, 1], to an area of 1, to z-scores, or by dividing by a number.

**When to use it:** To compare the shape of spectra or curves measured with different concentrations, gains or exposure times.

### Example data

Absorbance spectra of the same dye at two concentrations, 400–700 nm in steps of 2 nm: `A(λ) = b + a·(exp(−((λ − 520 nm)/35 nm)²) + 0.35·exp(−((λ − 590 nm)/25 nm)²))` with a = 0.82, b = 0.05 (sample 1) and a = 0.31, b = 0.02 (sample 2), plus noise with σ = 0.004. The dataset has 151 rows and is in `data/normalize.csv`.

### How to

1. Click the header of the first absorbance column.
2. Choose **Analysis → Normalize…** and the method **Range [0, 1]**.
3. Press **OK**; repeat for the second column. The normalised spectra lie on top of each other.

![Top: absorbance spectra of two concentrations. Bottom: both normalised to the range [0, 1]; the shapes agree.](fig/normalize.png)

### Results

**Range before and after normalising to [0, 1]**

| Column | Min before | Max before | Min after | Max after |
|---|---:|---:|---:|---:|
| Absorbance 1 | 0.0443 | 0.8697 | 0.000 | 1.000 |
| Absorbance 2 | 0.0122 | 0.3297 | 0.000 | 1.000 |

**Agreement of the shapes**

| Quantity | Value |
|---|---:|
| RMS difference of the normalised spectra | 0.019 |

## Interpolate

Interpolation computes values of a curve at new x positions: by straight lines between the points, by a smooth natural cubic spline, or by taking the nearest point. Outside the measured range the result stays empty unless you ask for extrapolation.

**When to use it:** To put data measured at different times onto one common x grid, e.g. to subtract or compare two loggers, or to resample unevenly spaced data before an FFT.

### Example data

A temperature logger that records at irregular intervals of 2–5 s: `T(t) = 20 + 5·(1 − exp(−t / 40 s)) + 0.6·sin(2π t / 30 s) °C`, without noise so the interpolation error is visible. The example adds a second sheet `Grid` with a regular time axis every 5 s. The dataset has 36 rows and is in `data/interpolate.csv`.

### How to

1. Open the sheet `Grid` (the target with the regular time axis).
2. Choose **Analysis → Interpolate onto this X…**.
3. Select the source sheet and its `Temperature` column, the method (linear or cubic spline), and press **OK**.

![Irregularly logged temperature (points) interpolated onto a regular 5 s grid, linearly and with a cubic spline.](fig/interpolate.png)

### Results

**Interpolated temperature (°C) on the 5 s grid**

| Time (s) | Linear | Cubic spline | Exact |
|---|---:|---:|---:|
| 15 | 21.561 | 21.564 | 21.564 |
| 45 | 23.377 | 23.377 | 23.377 |
| 75 | 24.236 | 24.233 | 24.233 |
| 105 | 24.632 | 24.638 | 24.638 |
| largest error on the grid | 0.057 | 0.002 | 0 |

# Peaks

Peak analysis usually runs in four steps: remove the background (baseline), find the peaks, integrate them, and fit overlapping peaks. The examples follow this order.

## Baseline correction

A baseline is the slowly varying background under the peaks of a spectrum or chromatogram. **Asymmetric least squares (ALS)** fits a smooth curve that stays below the peaks; **iterative polynomial** fitting cuts the peaks off step by step; the **rubber band** stretches a convex hull under the data. Subtracting the baseline leaves the peaks on a flat zero line.

**When to use it:** Before measuring peak heights and areas, whenever the background is not flat (fluorescence in Raman spectra, drift in chromatograms, scattering in absorbance).

### Example data

A Raman spectrum from 200 to 1800 cm⁻¹: five Lorentzian bands (520, 1001, 1032, 1450, 1600 cm⁻¹) on a curved fluorescence background `b(x) = 30 + 25·exp(−(x − 200)/500) + 0.008·(x − 200)` counts, plus noise with σ = 0.8 counts. The true background is included for comparison. The dataset has 1601 rows and is in `data/baseline.csv`.

### How to

1. Click the header of the `Intensity` column.
2. Choose **Peaks → Baseline…** and the method **Asymmetric least squares** with λ = 10⁶ and p = 0.01 (or iterative polynomial, rubber band, anchor points).
3. Press **Run**; the columns `Intensity baseline` and `Intensity corrected` (data − baseline) are inserted after the column and the baseline is drawn on the graph. One undo step.

![Raman spectrum on a curved background with three baselines; the dashed line is the true background.](fig/baseline.png)

![The spectrum after subtracting the ALS baseline: the bands stand on a flat zero line.](fig/baseline-2.png)

### Results

**Deviation of each baseline from the true background**

| Method | Settings | RMS deviation (counts) |
|---|---|---:|
| Asymmetric least squares | λ = 10⁶, p = 0.01 | 1.0 |
| Iterative polynomial | order 3 | 0.67 |
| Rubber band | 1 segment | 1.9 |

## Peak finding

Peak finding locates the local maxima of a curve that stand out from their surroundings. Each peak is described by its position, height, **prominence** (how far it rises above the higher of its two surrounding valleys) and width at half prominence. Filtering by prominence ignores small wiggles of the noise.

**When to use it:** To list the peaks of a spectrum, chromatogram or any signal, as start values for a multi-peak fit, or to count events.

### Example data

A chromatogram (UV absorbance at a detector over 20 min, sampled every 1.2 s): five Gaussian peaks at 3.2, 5.1, 5.6, 9.8 and 14.5 min with heights 42, 18, 30, 55 and 12 mAU and σ = 0.08–0.25 min, on a drifting baseline `1.5 + 0.12 mAU/min · t`, plus noise with σ = 0.25 mAU. The dataset has 1001 rows and is in `data/peak-finding.csv`.

### How to

1. Click the header of the `Absorbance` column.
2. Choose **Peaks → Find peaks…** (`Cmd+Alt+E`), leave the baseline at **None** and tick **Minimum prominence** with 3.
3. Press **Run**; the peak table `Peaks1` lists position, value, height, prominence, FWHM and the ends of the width, and the peaks are marked with triangles on the graph.

![Chromatogram with the found peaks (triangles, numbered as in the table); the shaded bands show the width at half prominence.](fig/peak-finding.png)

### Results

**Peaks with a prominence of at least 3 mAU**

| Peak | Time (min) | Height (mAU) | Prominence (mAU) | FWHM (min) |
|---|---:|---:|---:|---:|
| 1 | 3.20 | 44.28 | 42.79 | 0.188 |
| 2 | 5.12 | 20.18 | 16.03 | 0.219 |
| 3 | 5.60 | 32.22 | 30.46 | 0.241 |
| 4 | 9.80 | 57.94 | 55.84 | 0.354 |
| 5 | 14.48 | 15.58 | 12.90 | 0.593 |

## Peak integration

Peak integration measures the area of each peak after baseline subtraction, between the valleys on either side of the peak (or between given limits). It also reports the centroid (the centre of mass of the peak) and each peak's share of the total area.

**When to use it:** For quantitative analysis: in chromatography the area is proportional to the amount of substance; in spectroscopy to the number of absorbers.

### Example data

The chromatogram of the peak finding example (five Gaussian peaks on a drifting baseline). The baseline is a straight-line interpolation through automatically found anchor points in the valleys. The true area of a Gaussian peak is `height · σ · √(2π)`. The dataset has 1001 rows and is in `data/peak-integration.csv`.

### How to

1. Click the header of the `Absorbance` column.
2. Choose **Peaks → Integrate peaks…**, the baseline **Anchor points (auto)** with 12 anchors and a smoothing window of 25 points, and a minimum prominence of 3.
3. Keep the limits at **valleys** and press **Run**; the area table `PeakArea1` lists each peak's area, limits, centroid, height, FWHM and area fraction.

![The raw chromatogram with the baseline: straight lines through anchor points found in the valleys.](fig/peak-integration.png)

![Baseline-subtracted chromatogram; each shaded band is the integration range of one peak, labelled with its area in mAU·min.](fig/peak-integration-2.png)

### Results

**Peak areas after baseline subtraction**

| Peak | Limits (min) | Centroid (min) | Area (mAU·min) | Area % | True area |
|---|---:|---:|---:|---:|---:|
| 1 | 1.82 … 4.24 | 3.196 | 8.547 | 17.2 | 8.422 |
| 2 | 4.24 … 5.32 | 5.090 | 4.548 | 9.1 | 4.512 |
| 3 | 5.32 … 7.78 | 5.619 | 7.745 | 15.5 | 7.520 |
| 4 | 7.78 … 13.26 | 9.816 | 21.130 | 42.4 | 20.680 |
| 5 | 13.26 … 19.90 | 14.560 | 7.846 | 15.7 | 7.520 |

## Multi-peak fit

A multi-peak fit models overlapping peaks as a sum of peak functions (Gauss, Lorentz, Voigt, pseudo-Voigt) plus a background, and fits them all together. Each peak gets its centre, height, width (FWHM) and area with standard errors, even where the peaks overlap so much that they cannot be integrated separately.

**When to use it:** When peaks overlap, or when you need peak parameters with uncertainties. Start values come from the peak finder.

### Example data

A section of an X-ray diffraction pattern, 2θ from 20° to 35° in steps of 0.02°: three overlapping Gaussian reflections at 28.4°, 29.3° and 30.6° (heights 100, 55 and 30 counts, FWHM 0.6°, 0.7° and 0.9°) on a constant background of 8 counts, plus noise with σ = 1.5 counts. The dataset has 751 rows and is in `data/multi-peak-fit.csv`.

### How to

1. Click the header of the `Intensity` column.
2. Choose **Peaks → Multi-peak fit…**, no baseline, a minimum prominence of 10 counts and a minimum distance of 0.3°.
3. Pick the peak shape **Gauss** and the background **Constant**, then press **Run**.
4. The report `PeakFit1` lists centre, height, area and FWHM of each peak with standard errors and R²; `PeakFitCurve1` holds the total, the components and the residuals, which are drawn on the graph.

![Three overlapping diffraction peaks: the measured points, the fitted components (shaded) and their sum; the residuals below show only noise.](fig/multi-peak-fit.png)

### Results

**Fitted Gaussian peaks**

| Peak | Centre (°) | Height (counts) | FWHM (°) | Area (counts·°) | True centre / height / FWHM |
|---|---:|---:|---:|---:|---:|
| 1 | 28.4003 ± 0.0016 | 99.78 ± 0.40 | 0.5997 ± 0.0037 | 63.69 ± 0.37 | 28.4 / 100 / 0.6 |
| 2 | 29.3003 ± 0.0030 | 55.24 ± 0.38 | 0.6995 ± 0.0086 | 41.13 ± 0.43 | 29.3 / 55 / 0.7 |
| 3 | 30.5972 ± 0.0052 | 29.62 ± 0.33 | 0.915 ± 0.014 | 28.85 ± 0.37 | 30.6 / 30 / 0.9 |

**Fit statistics**

| Statistic | Value |
|---|---:|
| Background y0 (counts) | 7.977 ± 0.064 |
| R² | 0.99426 |
| Reduced χ² | 2.32 |
| Points | 751 |

# Signal processing

The signal tools need evenly spaced samples; interpolate uneven data onto a regular grid first. Frequencies are in cycles per x unit, i.e. hertz for times in seconds.

## FFT spectrum and windows

The fast Fourier transform (FFT) splits a signal into sine waves and shows how strong each frequency is. A **window** (Hann, Hamming, Blackman, flat top, …) tapers the ends of the record so that a tone between two frequency bins does not smear over the whole spectrum. The amplitude spectrum reads the amplitude of each tone directly.

**When to use it:** To find the frequencies in a vibration, an audio signal or any periodic disturbance (mains hum, resonances).

### Example data

An accelerometer on a machine, sampled at 1 kHz for 1 s: `a(t) = 1.2·sin(2π · 50 Hz · t) + 0.4·sin(2π · 120 Hz · t + 0.7) m/s²` plus noise with σ = 0.25 m/s². The dataset has 1000 rows and is in `data/fft-spectrum.csv`.

### How to

1. Click the header of the `Acceleration` column.
2. Choose **Signal → FFT spectrum…** (`Cmd+Alt+S`) and the window **hann**.
3. Press **Run**; the sheet `FFT1` holds frequency, amplitude, phase, power and dB, and a new graph shows the amplitude on a logarithmic axis. The tones read 1.2 and 0.4 m/s² at 50 and 120 Hz.

![The first 0.2 s of the vibration signal: the two tones are hard to see by eye.](fig/fft-spectrum.png)

![Amplitude spectrum (Hann window): the tones at 50 Hz and 120 Hz stand out with their amplitudes; the noise spreads evenly over all frequencies.](fig/fft-spectrum-2.png)

### Results

**Tones found in the amplitude spectrum (Hann window)**

| Tone | Frequency (Hz) | Amplitude (m/s²) | True amplitude |
|---|---:|---:|---:|
| 1 | 50.0 | 1.197 | 1.200 |
| 2 | 120.0 | 0.394 | 0.400 |

**Spectrum settings**

| Quantity | Value |
|---|---:|
| Points | 1000 |
| Sampling rate (Hz) | 1000 |
| Frequency resolution Δf (Hz) | 1.000 |
| Equivalent noise bandwidth of the window (bins) | 1.500 |
| Nyquist frequency (Hz) | 500.0 |

## Power spectral density (Welch)

The power spectral density (PSD) shows how the power of a signal is spread over frequency, in units² per hertz. **Welch's method** cuts the record into overlapping segments and averages their spectra, which makes the estimate much less noisy than a single FFT. The area under the PSD is the mean power of the signal.

**When to use it:** To characterise noise (its level and colour), to compare noise floors of instruments, or to find weak tones in noise.

### Example data

A sensor output with a weak tone in white noise, sampled at 1 kHz for 2 s: `u(t) = 0.5·sin(2π · 180 Hz · t) V` plus noise with σ = 0.2 V. The expected one-sided noise density is `2σ²/fs = 8·10⁻⁵ V²/Hz`. The dataset has 2000 rows and is in `data/psd.csv`.

### How to

1. Click the header of the `Voltage` column.
2. Choose **Signal → Power spectral density…**, the window **hann** and a segment length of 256 points.
3. Press **Run**; the sheet `PSD1` holds frequency and PSD in V²/Hz, plotted on a logarithmic axis, and the status bar reports the number of segments and the total power.

![Power spectral density by Welch's method on a logarithmic scale: the tone rises far above the flat white-noise floor, which matches the expected level 2σ²/fs (dashed).](fig/psd.png)

### Results

**Welch PSD (Hann window)**

| Quantity | Value |
|---|---:|
| Segments averaged (256 points, 50 % overlap) | 14 |
| Frequency resolution (Hz) | 3.906 |
| Tone frequency (Hz) | 179.7 |
| PSD at the tone (V²/Hz) | 0.0218 |
| Noise floor, median PSD (V²/Hz) | 7.76e-5 |
| Expected noise floor 2σ²/fs (V²/Hz) | 8.00e-5 |
| Total power ∫PSD df (V²) | 0.1685 |
| Variance of the signal (V²) | 0.1678 |

## Filters: FFT, IIR and FIR

Digital filters remove unwanted frequencies. An **IIR filter** (Butterworth, Chebyshev, elliptic, Bessel) needs few coefficients and has a smooth response; an **FIR filter** (window design) has an exactly linear phase; the **FFT filter** sets the unwanted frequencies to zero in the spectrum. Running a filter forwards and backwards (zero phase) avoids the time shift.

**When to use it:** To remove mains hum, high-frequency noise or a slow drift while keeping the frequencies of interest. Choose the cut-off between the signal and the disturbance.

### Example data

A 5 Hz measurement signal with 50 Hz mains hum and noise, sampled at 500 Hz for 2 s: `u(t) = sin(2π · 5 Hz · t) + 0.6·sin(2π · 50 Hz · t) V` plus noise with σ = 0.2 V. The clean 5 Hz signal is included for comparison. All three filters are low-pass filters with a cut-off of 20 Hz. The dataset has 1000 rows and is in `data/filters.csv`.

### How to

1. Click the header of the `Signal` column.
2. Choose **Signal → Filter…**, the operation **IIR filter**, band **low-pass** with a cut-off of 20 (Hz), design **Butterworth**, order 4 and **Zero phase** on.
3. Press **Run**; the filtered column `Signal low-pass` is inserted after the source.
4. Repeat with **FIR filter** (101 taps, window hamming) and **FFT filter** (shape order 0 = ideal) to compare the three.

![A 5 Hz signal with 50 Hz hum and noise (grey), and the three low-pass filtered versions; all follow the clean signal (dashed).](fig/filters.png)

![Frequency response of the two designed filters (one pass): both pass 5 Hz unchanged and suppress the 50 Hz hum.](fig/filters-2.png)

### Results

**Low-pass filters with a 20 Hz cut-off**

| Filter | Design | −3 dB at (Hz) | Gain at 50 Hz (dB) | RMS error vs clean (V) |
|---|---|---:|---:|---:|
| Butterworth IIR, zero phase | order 4, 20 Hz | 20.00 | -32.8 | 0.0537 |
| FIR (window design), zero phase | 101 taps, Hamming, 20 Hz | 18.02 | -64.6 | 0.0525 |
| FFT filter (ideal) | 20 Hz | 20 (step) | −∞ | 0.0563 |
| No filter | – | – | 0 | 0.472 |

## Correlation and time delay

Cross-correlation measures how similar two signals are when one is shifted in time against the other. The shift with the highest correlation is the time delay between them; the normalised correlation coefficient (−1 to 1) tells how alike they are. Convolution, its close relative, applies a response (e.g. a filter or an instrument function) to a signal.

**When to use it:** To find the delay between two sensors (and so a distance or a speed), to align repeated measurements, or to detect a known pattern in a signal.

### Example data

Two microphones recording the same noise burst, sampled at 1 kHz for 1 s. The source is white noise smoothed over 15 samples; microphone 2 receives it 23 ms later and attenuated by 0.7, each microphone adds its own noise with σ = 0.05 Pa. The dataset has 1000 rows and is in `data/correlation.csv`.

### How to

1. Click the header of `Microphone 2`, then Ctrl/⌘-click `Microphone 1`.
2. Choose **Signal → Correlation and convolution…**: signal `Microphone 2`, second signal `Microphone 1`, normalisation **Coefficient**, largest lag 100 samples, **Remove means** on.
3. Press **Run**; the sheet `Corr1` holds the correlation against the lag in seconds, and the status bar reports the maximum near a lag of 0.023 s, the delay of microphone 2.

![The first 0.25 s of both microphone signals: microphone 2 repeats the pattern of microphone 1 a little later and weaker.](fig/correlation.png)

![Normalised cross-correlation against the lag: the maximum lies at the delay between the microphones.](fig/correlation-2.png)

### Results

**Cross-correlation of microphone 2 against microphone 1**

| Quantity | Value |
|---|---:|
| Lag of the correlation maximum (ms) | 22.99 |
| Time delay estimate (ms) | 22.99 |
| True delay (ms) | 23.00 |
| Correlation coefficient at the maximum | 0.937 |
| Path difference at 343 m/s (m) | 7.89 |

## Signal-to-noise ratio and distortion

The signal-to-noise ratio (SNR) compares the power of a tone with the power of everything else in the spectrum, in decibels. The total harmonic distortion (THD) compares the power of the harmonics (2f, 3f, …) with the tone. Both are read from a windowed power spectrum.

**When to use it:** To test amplifiers, converters (ADC/DAC) and sensors with a pure test tone, or to quantify how clean a periodic signal is.

### Example data

An ADC test: a 100 Hz tone of 1 V amplitude with a 2nd harmonic of 0.05 V at 200 Hz, sampled at 1 kHz for 1 s, plus white noise with σ = 0.01 V. Expected: SNR = 10·log₁₀(0.5 / 10⁻⁴) ≈ 37 dB, THD = 20·log₁₀(0.05) ≈ −26 dB. The dataset has 1000 rows and is in `data/snr.csv`.

### How to

1. Click the header of the `Voltage` column.
2. Choose **Signal → SNR and THD…**, the window **hann** and 6 harmonics.
3. Press **Run**; the report sheet `SNR1` lists the tone frequency, signal, noise and harmonic power, SNR and THD in dB and %.

![Power spectral density of the ADC test in dB: the signal lobe at 100 Hz, its 2nd harmonic at 200 Hz, and the noise floor (dashed: mean noise per bin) that sets the SNR.](fig/snr.png)

### Results

**SNR and THD from the Hann-windowed power spectral density**

| Quantity | Value |
|---|---:|
| Signal frequency (Hz) | 100.0 |
| Signal power (V²) | 0.5004 |
| Noise power (V²) | 1.09e-4 |
| SNR (dB) | 36.62 |
| Harmonic power (V²) | 0.00123 |
| THD (dB) | -26.08 |
| THD (%) | 4.967 |

# Time–frequency

A spectrum says which frequencies a signal contains, but not when. Time–frequency tools follow the spectrum through time: the spectrogram cuts the signal into short windows and takes the spectrum of each; the wavelet transform uses long wavelets for slow oscillations and short ones for fast ones. Wavelets also separate a signal from noise.

## Spectrogram (STFT)

The spectrogram cuts the signal into short overlapping segments, multiplies each by a window and takes its power spectrum (short-time Fourier transform). Plotted with time on X, frequency on Y and the power as colour, it shows how the frequencies of a signal change. Short segments resolve time well and frequency poorly, long segments the opposite.

**When to use it:** For signals whose frequency content changes: machines running up, speech, bird song, vibration during a test, sweeps (chirps) used to measure a system.

### Example data

A linear chirp sampled at 1 kHz for 2 s: `u(t) = sin(2π(50 t + 50 t²)) V` plus normally distributed noise with σ = 0.3 V. The instantaneous frequency rises from 50 Hz to 250 Hz: `f(t) = 50 Hz + 100 Hz/s · t`. The dataset has 2000 rows and is in `data/spectrogram.csv`.

### How to

1. Click the header of the `Signal` column.
2. Choose **Signal → Time–frequency → Spectrogram (STFT)…**, the window **hann**, segment length 128 and overlap 112; keep *dB* on.
3. Press **Run**: the sheet `STFT1` holds time, frequency and power in long format, and the heatmap shows the rising line of the chirp.

![Spectrogram of the chirp (power in dB): the line rises from 50 Hz to 250 Hz.](fig/spectrogram.png)

### Results

**Peak frequency of the segments**

| Time (s) | Peak frequency (Hz) | Chirp frequency (Hz) |
|---|---:|---:|
| 0.256 | 78.1 | 75.6 |
| 0.752 | 125.0 | 125.2 |
| 1.248 | 171.9 | 174.8 |
| 1.744 | 226.6 | 224.4 |

**Spectrogram**

| Quantity | Value |
|---|---:|
| Segments | 118 |
| Frequency resolution (Hz) | 7.812 |
| Time step (s) | 0.016 |

## Continuous wavelet transform

The continuous wavelet transform (Torrence & Compo 1998) compares the signal with stretched copies of a wavelet, a short wave packet. The power |W|² over time and period shows when an oscillation of a given period is present. The period axis is logarithmic and reversed (short periods at the top). The dashed white line is the cone of influence: below it the edges of the record distort the power. The black contour encloses power above the 95 % level of red noise with the same lag-1 autocorrelation.

**When to use it:** When the period of an oscillation changes or the oscillation comes and goes: climate indices, heart rate variability, vibrations, any signal where the spectrogram's fixed window is too short for slow and too long for fast oscillations.

### Example data

60 s sampled every 0.1 s: a sine with period 4 s for the first 30 s and period 1 s afterwards, amplitude 1, plus normally distributed noise with σ = 0.5: `y = sin(2π t / P(t)) + 0.5·z`, `P = 4 s` before t = 30 s, 1 s from then on. The dataset has 600 rows and is in `data/wavelet-transform.csv`.

### How to

1. Click the header of the `Signal` column.
2. Choose **Signal → Time–frequency → Wavelet transform (CWT)…**, the wavelet **Morlet** and leave the period range empty (two samples to the record length); keep *significance* on.
3. Press **Run**: the sheet `CWT1` holds time, period, the power divided by the variance and the power over the 95 % level; the heatmap shows the 4 s band in the first half and the 1 s band in the second.

![Morlet wavelet power: the 4 s band in the first half, the 1 s band in the second; black contour: 95 % significance, dashed white: cone of influence.](fig/wavelet-transform.png)

### Results

**Period of the largest mean power (away from the edges)**

| Time | Period (s) | True period (s) | Power / variance |
|---|---:|---:|---:|
| 0–30 s | 3.93 | 4 | 51.4 |
| 30–60 s | 0.98 | 1 | 9.8 |

**What it means**

| Test | Reading |
|---|---:|
| Lag-1 autocorrelation of the red-noise background | 0.614 |

## Wavelet denoising

Wavelet denoising decomposes the signal with the discrete wavelet transform into a coarse approximation and details at several scales. Noise spreads over all detail coefficients with a small amplitude, while edges and peaks give a few large ones. The noise level is estimated from the finest details (σ = median|d|/0.6745); details below the universal threshold σ·√(2 ln n) are set to zero (hard) or shrunk (soft), and the signal is rebuilt. Unlike a low-pass filter this keeps sharp steps.

**When to use it:** For noisy signals with steps, spikes or peaks that a smoothing filter would blur: spectra, sensor signals with jumps, images rows.

### Example data

1024 samples, 1 ms apart: a sine with period 200 ms and amplitude 1 plus a step of height 1.5 between 300 and 500 ms, plus normally distributed noise with σ = 0.3: `y = sin(2π t / 200 ms) + 1.5·s(t) + 0.3·z` with the step s = 1 from 300 ms up to (not including) 500 ms, else 0. The dataset has 1024 rows and is in `data/wavelet-denoise.csv`.

### How to

1. Click the header of the `Signal` column.
2. Choose **Signal → Time–frequency → Wavelet denoise (DWT)…**, the Daubechies order 4 (db4), the level empty (largest) and the threshold **soft**.
3. Press **Run**: the column `Signal denoised` is inserted after the signal and a graph shows both. The status line gives the estimated noise σ and the threshold.

![The noisy signal (grey) and the denoised one (blue): the noise is gone, the step edges stay sharp.](fig/wavelet-denoise.png)

### Results

**Wavelet denoising (db4, soft)**

| Quantity | Value |
|---|---:|
| Noise σ (true 0.3) | 0.314 |
| Threshold | 1.168 |
| RMS error of the noisy signal | 0.297 |
| RMS error after denoising | 0.205 |

# Descriptive statistics and distributions

Before testing anything, look at the data: its centre and spread, the shape of its distribution, values that do not fit, and how categories are distributed. The tools in this chapter describe a sample; the following chapters compare samples.

## Descriptive statistics

Descriptive statistics summarise a sample in a few numbers: the size, the centre (mean, median), the spread (standard deviation, interquartile range, range), the shape (skewness, kurtosis) and the confidence interval of the mean. The box plot shows the same at a glance: the box spans the quartiles, the line is the median, the diamond the mean.

**When to use it:** As the first step of every analysis, to check the data (wrong units, typing errors, missing values) and to report the groups in a table.

### Example data

Dry weight of 20 plants per group after six weeks: a control group and two fertilisers, normally distributed with means 4.2, 4.9 and 5.6 g and standard deviations 0.60, 0.70 and 0.65 g. The dataset has 20 rows and is in `data/descriptive-statistics.csv`.

### How to

1. Select the columns `Control`, `Fertiliser A` and `Fertiliser B` (click the first header, Shift+click the last).
2. Choose **Analysis → Statistics on columns**.
3. The report sheet `DescStats1` opens with one row per column: N, missing values, mean, SD, SE, quartiles, sum, skewness, kurtosis and the 95 % confidence interval of the mean.
4. For the box plot, select the columns and choose a box chart in the plot gallery.

![Dry weight of the plants per group: box from Q1 to Q3 with the median line, whiskers to the last value within 1.5 IQR, the mean as a diamond, and all values as points.](fig/descriptive-statistics.png)

### Results

**Descriptive statistics (report sheet `DescStats1`)**

| Statistic | Control | Fertiliser A | Fertiliser B |
|---|---:|---:|---:|
| N | 20 | 20 | 20 |
| Mean (g) | 4.035 | 4.873 | 5.522 |
| Standard deviation (g) | 0.590 | 0.649 | 0.698 |
| Standard error (g) | 0.132 | 0.145 | 0.156 |
| Median (g) | 3.860 | 4.805 | 5.465 |
| First quartile Q1 (g) | 3.632 | 4.487 | 5.157 |
| Third quartile Q3 (g) | 4.425 | 5.152 | 5.910 |
| Minimum (g) | 3.220 | 3.830 | 4.400 |
| Maximum (g) | 5.480 | 6.640 | 7.210 |
| Skewness | 0.78 | 0.86 | 0.49 |
| Excess kurtosis | 0.31 | 1.8 | 0.54 |
| Lower 95 % limit of the mean (g) | 3.759 | 4.569 | 5.195 |
| Upper 95 % limit of the mean (g) | 4.311 | 5.177 | 5.848 |

## Frequency counts and histogram

A frequency count sorts the values into bins of equal width and counts how many fall into each; the histogram draws the counts as bars. Relative and cumulative frequencies give the share of values in each bin and up to it. The normal curve with the sample mean and SD shows whether the shape is bell-like.

**When to use it:** To see the shape of a distribution (symmetric, skewed, two peaks), to check a process against its tolerance, or to prepare a distribution fit.

### Example data

The diameter of 200 machined shafts, normally distributed with mean 25.000 mm and standard deviation 0.020 mm, measured to 1 µm. The dataset has 200 rows and is in `data/frequency-histogram.csv`.

> **Menu coming:** a Statistics menu with a dialog for this tool. The functions are in the analysis library (`novaplot_analysis::stats`); their results agree with R and SciPy.

![Histogram of the 200 shaft diameters in bins of 0.01 mm with the normal curve of the sample mean and SD; the shaded band is the tolerance 25.00 ± 0.04 mm.](fig/frequency-histogram.png)

### Results

**Frequency table (bins of 0.01 mm)**

| Bin (mm) | Centre (mm) | Count | Relative (%) | Cumulative | Cumulative (%) |
|---|---:|---:|---:|---:|---:|
| 24.94 … 24.95 | 24.945 | 3 | 1.5 | 3 | 1.5 |
| 24.95 … 24.96 | 24.955 | 2 | 1.0 | 5 | 2.5 |
| 24.96 … 24.97 | 24.965 | 9 | 4.5 | 14 | 7.0 |
| 24.97 … 24.98 | 24.975 | 12 | 6.0 | 26 | 13.0 |
| 24.98 … 24.99 | 24.985 | 31 | 15.5 | 57 | 28.5 |
| 24.99 … 25.00 | 24.995 | 33 | 16.5 | 90 | 45.0 |
| 25.00 … 25.01 | 25.005 | 38 | 19.0 | 128 | 64.0 |
| 25.01 … 25.02 | 25.015 | 35 | 17.5 | 163 | 81.5 |
| 25.02 … 25.03 | 25.025 | 20 | 10.0 | 183 | 91.5 |
| 25.03 … 25.04 | 25.035 | 13 | 6.5 | 196 | 98.0 |
| 25.04 … 25.05 | 25.045 | 2 | 1.0 | 198 | 99.0 |
| 25.05 … 25.06 | 25.055 | 2 | 1.0 | 200 | 100.0 |

**Summary**

| Quantity | Value |
|---|---:|
| Values counted | 200 |
| Values outside the bins | 0 |
| Mean (mm) | 25.0018 |
| Standard deviation (mm) | 0.0206 |
| Within the tolerance 25.00 ± 0.04 mm (%) | 95.5 |

## Distribution fit

A distribution fit finds the parameters of a probability distribution (normal, log-normal, Weibull, gamma, …) that make the observed data most likely (maximum likelihood). Goodness-of-fit tests (Kolmogorov–Smirnov, Anderson–Darling) check whether the data could come from the fitted distribution, and the information criteria AIC and BIC compare distributions: the smallest value fits best.

**When to use it:** To model lifetimes, wind speeds, particle sizes or waiting times, to compute probabilities of extreme values, or to choose the right test for the data.

### Example data

150 hourly mean wind speeds at a site, drawn from a Weibull distribution with shape k = 2.1 and scale λ = 7.5 m/s (the usual model for wind). The dataset has 150 rows and is in `data/distribution-fit.csv`.

> **Menu coming:** a Statistics menu with a dialog for this tool. The functions are in the analysis library (`novaplot_analysis::stats`); their results agree with R and SciPy.

![Histogram of the wind speeds as a probability density with the fitted Weibull, gamma and log-normal densities.](fig/distribution-fit.png)

### Results

**Maximum-likelihood fits (smallest AIC and BIC fit best)**

| Distribution | Parameters | ln L | AIC | BIC | KS p | AD p |
|---|---|---:|---:|---:|---:|---:|
| Weibull | shape = 2.159, scale = 7.593 | -386.02 | 776.04 | 782.07 | 0.87 | 0.88 |
| Gamma | shape = 3.438, scale = 1.959 | -390.65 | 785.29 | 791.31 | 0.23 | 0.25 |
| Log-normal | mu = 1.755, sigma = 0.6164 | -403.45 | 810.91 | 816.93 | 0.021 | 0.022 |
| Normal | mean = 6.733, sd = 3.270 | -390.54 | 785.09 | 791.11 | 0.76 | 0.71 |

**What it means**

| Test | Reading |
|---|---|
| Model choice | The Weibull distribution has the smallest AIC; the true model is Weibull with k = 2.1 and λ = 7.5 m/s. |

## Normality tests

Normality tests check whether a sample could come from a normal distribution. **Shapiro–Wilk** is the most powerful general test; **Lilliefors** (Kolmogorov–Smirnov with estimated parameters) and **Anderson–Darling** compare the distribution functions; **D'Agostino–Pearson** and **Jarque–Bera** test skewness and kurtosis. A small p-value means "not normal". The QQ plot shows the same: normal data lie on the straight line.

**When to use it:** Before a t-test or an ANOVA, which assume normally distributed data (or residuals). With large samples even tiny deviations become significant, so look at the QQ plot too.

### Example data

Two samples of 50 values: body temperatures, normally distributed with mean 36.8 °C and SD 0.35 °C, and reaction times, log-normally distributed (right-skewed) with median 350 ms and log-SD 0.35. The dataset has 50 rows and is in `data/normality-tests.csv`.

### How to

1. Select the columns `Body temperature` and `Reaction time`.
2. Choose **Statistics → Normality, outliers, cross tab…** and the test **Normality tests**.
3. Press **Run**: the report sheet `Normality1` lists Shapiro–Wilk, Lilliefors, Anderson–Darling, D'Agostino–Pearson and Jarque–Bera for each column with a one-line conclusion.
4. For the QQ plot, select a column and choose the QQ plot in the plot gallery.

![Normal QQ plot of the body temperatures: the points follow the reference line through the quartiles, as normal data do.](fig/normality-tests.png)

![Normal QQ plot of the reaction times: the points bend away from the line at both ends, the signature of a right-skewed distribution.](fig/normality-tests-2.png)

### Results

**Normality tests (a small p-value means "not normal")**

| Test | Temperature: statistic | p-value | Reaction time: statistic | p-value |
|---|---|---:|---|---:|
| Shapiro–Wilk | W = 0.9892 | 0.92 | W = 0.9574 | 0.069 |
| Lilliefors (Kolmogorov–Smirnov) | D = 0.05235 | 0.98 | D = 0.1143 | 0.11 |
| Anderson–Darling | A² = 0.1488 | 0.96 | A² = 0.6802 | 0.071 |
| D'Agostino–Pearson | K² = 1.289 | 0.52 | K² = 2.986 | 0.22 |
| Jarque–Bera | JB = 0.5655 | 0.75 | JB = 2.460 | 0.29 |

**What it means**

| Test | Reading |
|---|---|
| Body temperature | Consistent with a normal distribution (p = 0.92). |
| Reaction time | Consistent with a normal distribution (p = 0.069). |

## Outlier tests

Outlier tests flag values that lie unusually far from the rest. **Grubbs' test** checks the value farthest from the mean against the standard deviation; **Dixon's Q** compares the gap to the nearest value with the range (small samples); the generalized **ESD** test finds several outliers; **Tukey's fences** (1.5 IQR beyond the quartiles) and the **modified z-score** (based on the median) are robust rules.

**When to use it:** To find typing errors, failed measurements or contaminated samples. Check a flagged value for a cause before removing it; never remove values only to get a nicer result.

### Example data

20 repeated measurements of the lead concentration of a water sample, normally distributed with mean 12.0 µg/L and SD 0.35 µg/L. Measurement 14 is a gross error of 14.6 µg/L (a contaminated vial). The dataset has 20 rows and is in `data/outlier-tests.csv`.

### How to

1. Select the column `Lead`.
2. Choose **Statistics → Normality, outliers, cross tab…** and the test **Outlier tests**.
3. Press **Run**: the report sheet `Outliers1` lists Grubbs, Dixon's Q, the generalized ESD test, Tukey's fences and the modified z-score with the rows they flag.

![The 20 lead measurements with their mean and Tukey's fences (dashed); measurement 14 lies far above the upper fence and is flagged by all tests.](fig/outlier-tests.png)

### Results

**Outlier tests**

| Test | Statistic | Critical value / limits | p-value | Outliers |
|---|---|---:|---:|---|
| Grubbs (two-sided, α = 0.05) | G = 3.496 | 2.708 | 1.7e-4 | no. 14 |
| Dixon's Q (95 %) | Q = 0.4800 | 0.3420 | – | no. 14 |
| Generalized ESD (up to 3) | R₁ = 3.496 | 2.708 | – | no. 14 |
| Tukey's fences (1.5 IQR) | IQR = 0.477 | 11.25 … 13.16 | – | no. 14 |
| Modified z-score (|M| > 3.5) | max |M| = 8.03 | 3.5 | – | no. 14 |

**What it means**

| Test | Reading |
|---|---|
| Grubbs | Measurement 14 (14.60 µg/L) is an outlier (p = 1.7e-4). |

## Cross tabulation and χ² test

A cross tabulation (contingency table) counts how often each combination of two categorical variables occurs. The χ² test of independence compares these counts with the counts expected if the variables were unrelated; Cramér's V (0 to 1) measures the strength of the association.

**When to use it:** For survey answers, defect types by machine, treatment outcomes by group: any question whether the distribution of one category depends on another.

### Example data

A survey of 240 commuters: age group (1 = 18–34, 2 = 35–54, 3 = 55 and older) and main mode of transport (1 = car, 2 = bicycle, 3 = public transport). Younger people cycle more: the generating probabilities for car, bicycle and public transport are 35/30/35 %, 55/15/30 % and 60/8/32 % in the three age groups. The dataset has 240 rows and is in `data/cross-tabulation.csv`.

### How to

1. Select the columns `Age group` (rows) and `Mode of transport` (columns).
2. Choose **Statistics → Normality, outliers, cross tab…** and **Cross tabulation and χ² test**.
3. Press **Run**: the report sheet `CrossTab1` holds the table of counts with totals, the χ² test of independence and Cramér's V.

![Number of commuters per mode of transport in each age group: the share of cyclists falls with age.](fig/cross-tabulation.png)

### Results

**Counts by age group and mode of transport (percent of the row)**

| Age group | Car | Bicycle | Public transport | Total |
|---|---:|---:|---:|---:|
| 18–34 | 28 (35 %) | 21 (27 %) | 30 (38 %) | 79 |
| 35–54 | 46 (59 %) | 11 (14 %) | 21 (27 %) | 78 |
| 55+ | 53 (64 %) | 10 (12 %) | 20 (24 %) | 83 |
| Total | 127 | 42 | 71 | 240 |

**Test of independence**

| Test | Statistic | df | p-value | Cramér's V |
|---|---|---:|---:|---|
| χ² test of independence | χ² = 15.54 | 4 | 0.0037 | V = 0.180 |

**What it means**

| Test | Reading |
|---|---|
| χ² test | The choice of transport depends on the age group (p = 0.0037). |

# Hypothesis tests

A hypothesis test asks whether an observed difference is larger than chance alone would produce. It gives a test statistic, a p-value (the probability of a result at least this extreme if there were no real difference) and a confidence interval for the size of the effect. A small p-value (usually below 0.05) means the difference is unlikely to be chance; the interval and the effect size say whether it matters.

## t-tests

The t-tests compare means. The **one-sample** test compares a mean with a fixed value, the **two-sample** test compares two independent groups (Welch's version does not assume equal variances and is the safe default; Student's version does), and the **paired** test compares two measurements on the same subjects, using the differences. Cohen's d gives the size of the difference in standard deviations (0.2 small, 0.5 medium, 0.8 large).

**When to use it:** To compare the mean of normally distributed measurements between two conditions or with a target. Use the paired test whenever the same subjects are measured twice.

### Example data

Reaction times in a driving simulator of 24 rested and 24 sleep-deprived drivers (normal, means 268 and 301 ms, SDs 32 and 38 ms), and the systolic blood pressure of 15 patients before and after four weeks of a diet (before: mean 142 mmHg, SD 12; after: 6 mmHg lower on average, with an individual scatter of 6 mmHg). The dataset has 24 rows and is in `data/t-tests.csv`.

### How to

1. Select the columns `Rested` and `Sleep-deprived`.
2. Choose **Statistics → Hypothesis tests…** and **Two-sample t-test**; leave *Equal variances* off for Welch's test.
3. Press **Run**: the report sheet `TTest1` holds t, df, p, the 95 % interval of the difference, Cohen's d and the group summaries.
4. For the paired test select `Before diet` and `After diet` and choose **Paired t-test**. With the data in one column and a group column, choose *Indexed* and pick the value and group columns instead.

![Reaction times of rested and sleep-deprived drivers; the bracket gives the result of Welch's t-test.](fig/t-tests.png)

![Blood pressure of each patient before and after the diet (grey lines) and the mean (orange): most lines fall, which the paired t-test detects although the patients differ a lot.](fig/t-tests-2.png)

### Results

**t-tests (estimates in ms and mmHg)**

| Test | Statistic | df | p-value | Estimate | 95 % CI | Effect size |
|---|---|---:|---:|---:|---:|---|
| One-sample: rested against 250 ms | t = 1.718 | 23 | 0.099 | 261.7 | 247.6 … 275.7 | d = 0.35 |
| Welch two-sample: deprived − rested | t = 3.899 | 45.21 | 3.2e-4 | 40.21 | 19.44 … 60.97 | d = 1.1 |
| Student two-sample: deprived − rested | t = 3.899 | 46 | 3.1e-4 | 40.21 | 19.45 … 60.96 | d = 1.1 |
| Paired: after − before diet | t = -5.216 | 14 | 1.3e-4 | -8.000 | -11.29 … -4.710 | d = -1.3 |

**What it means**

| Test | Reading |
|---|---|
| One-sample | No evidence that rested drivers differ from 250 ms (p = 0.099). |
| Welch | Sleep-deprived drivers react 40 ms slower on average (p = 3.2e-4). |
| Paired | The diet lowers the blood pressure by 8.0 mmHg on average (p = 1.3e-4). |

## z-tests

The z-tests compare means like the t-tests, but with a standard deviation that is known in advance (e.g. from the specification or a long history of the process) instead of estimated from the sample. They use the normal distribution instead of Student's t.

**When to use it:** In quality control, when the process scatter is known and stable, e.g. a filling machine with a certified precision.

### Example data

The filling volume of 30 bottles from each of two filling machines with a known standard deviation of 1.5 mL; machine 1 fills 500.6 mL on average, machine 2 499.7 mL. The nominal volume is 500 mL. The dataset has 30 rows and is in `data/z-tests.csv`.

### How to

1. Select the columns `Machine 1` and `Machine 2`.
2. Choose **Statistics → Hypothesis tests…** and **Two-sample z-test**, and enter the known σ = 1.5 mL for both samples.
3. Press **Run**: the report sheet `ZTest1` holds z, p and the interval of the difference. For one machine against 500 mL choose **One-sample z-test** with μ0 = 500.

![Filling volumes of the two machines with the nominal volume; the bracket gives the result of the two-sample z-test.](fig/z-tests.png)

### Results

**z-tests with σ = 1.5 mL (estimates in mL)**

| Test | Statistic | df | p-value | Estimate | 95 % CI | Effect size |
|---|---|---:|---:|---:|---:|---|
| One-sample: machine 1 against 500 mL | z = 1.996 | – | 0.046 | 500.5 | 500.0 … 501.1 | d = 0.36 |
| Two-sample: machine 1 − machine 2 | z = 1.773 | – | 0.076 | 0.6867 | -0.07242 … 1.446 | d = 0.46 |

**What it means**

| Test | Reading |
|---|---|
| One-sample | Machine 1 overfills: its mean differs from 500 mL (p = 0.046). |
| Two-sample | No evidence that the machines differ (p = 0.076). |

## Variance tests

Variance tests compare the spread of measurements. The **F test** compares two variances by their ratio, the **χ² test** compares one variance with a specified value, and **Levene's** (Brown–Forsythe) and **Bartlett's** tests compare several groups. Bartlett's test is exact for normal data but sensitive to non-normality; Levene's test with the median is robust.

**When to use it:** To compare the precision of instruments or methods, and to check the equal-variance assumption of Student's t-test and the classic ANOVA.

### Example data

15 readings each of three thermometers in a bath at 25.00 °C: thermometers A and B scatter with SD 0.10 and 0.12 °C, thermometer C with 0.22 °C. The specification requires an SD of at most 0.12 °C. The dataset has 15 rows and is in `data/variance-tests.csv`.

### How to

1. Select the three thermometer columns.
2. Choose **Statistics → Hypothesis tests…** and **Levene's test (Brown–Forsythe)** (or **Bartlett's test**).
3. Press **Run**: the report sheet `VarTest1` holds the statistic and p-value. For two thermometers choose **F test of two variances**, for one against the specification **χ² test of one variance** with σ0² = 0.0144.

![Readings of the three thermometers in the same bath with their standard deviations: thermometer C scatters about twice as much.](fig/variance-tests.png)

### Results

**Variance tests (estimates: variance ratio, variance in °C²)**

| Test | Statistic | df | p-value | Estimate | 95 % CI | Effect size |
|---|---|---:|---:|---:|---:|---:|
| F test: variance C / variance A | F = 5.540 | 14, 14 | 0.0028 | 5.540 | 1.860 … 16.50 | – |
| χ² test: variance C against 0.12² °C² | χ² = 25.80 | 14 | 0.055 | 0.02654 | 0.01422 … 0.06600 | – |
| Levene (Brown–Forsythe), A, B, C | F = 1.748 | 2, 42 | 0.19 | – | – | – |
| Bartlett, A, B, C | K² = 9.155 | 2 | 0.010 | – | – | – |

**What it means**

| Test | Reading |
|---|---|
| F test | Thermometer C scatters more than A (its variance is 5.5 times larger) (p = 0.0028). |
| χ² test | No evidence that C misses the specification (p = 0.055). |
| Levene | No evidence that the precision differs (p = 0.19). |

## Proportion and binomial tests

Proportion tests compare a share of successes (germinated seeds, defective parts, cured patients) with a claimed value or between two groups. The **exact binomial test** is exact for any sample size; the **χ² proportion test** uses the normal approximation (with continuity correction) and also compares two proportions.

**When to use it:** For yes/no outcomes: germination rates, defect rates, response rates, election polls.

### Example data

Two seed lots, sown on 10 trays of 50 seeds each. Lot A germinates with probability 0.76, lot B with 0.86. The supplier of lot A claims a germination rate of 80 %. The dataset has 10 rows and is in `data/proportion-tests.csv`.

### How to

1. Select the column `Lot A germinated` (seeds germinated per tray).
2. Choose **Statistics → Hypothesis tests…** and **Exact binomial test**; set *Trials per row* to 50 and p0 to 0.8.
3. Press **Run**: the report sheet `PropTest1` holds the observed proportion, its exact interval and the p-value. For both lots select both columns and choose **Two-proportion test**.

![Germinated seeds per tray of 50 for both lots, with the claimed rate of 80 % (40 seeds).](fig/proportion-tests.png)

### Results

**Proportion tests (lot A: 390 of 500, lot B: 444 of 500 germinated)**

| Test | Statistic | df | p-value | Estimate | 95 % CI | Effect size |
|---|---|---:|---:|---:|---:|---|
| Exact binomial: lot A against 0.80 | x = 390 | – | 0.26 | 0.7800 | 0.7411 … 0.8156 | h = -0.049 |
| χ² proportion: lot A against 0.80 | χ² = 1.128 | 1 | 0.29 | 0.7800 | 0.7406 … 0.8150 | h = -0.049 |
| χ² two proportions: A − B | χ² = 20.29 | 1 | 6.7e-6 | -0.1080 | -0.1556 … -0.06037 | h = -0.29 |

**What it means**

| Test | Reading |
|---|---|
| Exact binomial | Lot A is consistent with the claimed 80 % (p = 0.26). |
| Two proportions | The lots differ in germination rate (p = 6.7e-6). |

## Poisson rate tests

The Poisson tests compare event rates: counts of rare, independent events per unit of time, area or volume (defects, accidents, radioactive decays). The **exact Poisson test** compares one rate with a target; the two-sample version compares the rates of two sources by their ratio.

**When to use it:** When the data are counts of events over an exposure (days, hours, square metres), especially small counts where a normal approximation fails.

### Example data

The number of defects found per day on two production lines over 30 days, Poisson distributed with 2.6 defects per day (line 1) and 1.7 per day (line 2). The target is at most 2 defects per day. The dataset has 30 rows and is in `data/poisson-rate.csv`.

### How to

1. Select the columns `Line 1 defects` and `Line 2 defects` (defects per day).
2. Choose **Statistics → Hypothesis tests…** and **Poisson rate ratio test** (*Exposure per row* 1 day).
3. Press **Run**: the report sheet `PoissonTest1` holds the rate ratio, its interval and the p-value. For one line against 2 defects per day choose **Poisson rate test** with rate 2.

![Defects found per day on both lines with their mean rates (solid lines) and the target of 2 defects per day (dashed grey).](fig/poisson-rate.png)

### Results

**Poisson tests (line 1: 69 defects, line 2: 40 defects in 30 days; estimates: rate per day, rate ratio)**

| Test | Statistic | df | p-value | Estimate | 95 % CI | Effect size |
|---|---|---:|---:|---:|---:|---:|
| Exact Poisson: line 1 against 2 per day | x = 69 | – | 0.24 | 2.300 | 1.790 … 2.911 | – |
| Rate ratio: line 1 / line 2 | x₁ = 69 | – | 0.0070 | 1.725 | 1.152 … 2.614 | – |

**What it means**

| Test | Reading |
|---|---|
| Exact Poisson | No evidence that line 1 exceeds the target (p = 0.24). |
| Rate ratio | Line 1 has 1.72 times the defect rate of line 2 (p = 0.0070). |

# ANOVA

The analysis of variance compares the means of more than two groups at once. It splits the total scatter into the part explained by the groups (factors) and the residual scatter within the groups; the F test says whether the factors explain more than chance. A post-hoc test then says which groups differ.

## One-way ANOVA with Tukey post-hoc test

The one-way ANOVA tests whether the means of several groups are all equal. The F value compares the scatter between the group means with the scatter within the groups. **Welch's ANOVA** does not assume equal variances. When the ANOVA is significant, **Tukey's HSD** post-hoc test compares all pairs of groups and keeps the overall error rate at 5 %. η² is the share of the total variance explained by the groups.

**When to use it:** To compare three or more groups (treatments, materials, machines). Do not run many t-tests instead: with six pairs the chance of a false positive rises to about 26 %.

### Example data

Dry weight of 12 plants per treatment with four fertiliser treatments: control, nitrogen, phosphate and a combined NPK fertiliser, normally distributed with means 4.1, 4.9, 4.4 and 5.5 g and SDs of about 0.6 g. The dataset has 12 rows and is in `data/one-way-anova.csv`.

### How to

1. Select the four treatment columns (or choose *Indexed* for a value column with a group column).
2. Choose **Statistics → ANOVA…**, the test **One-way ANOVA** and the post-hoc test **Tukey**.
3. Press **Run**: the report sheet `ANOVA1` holds the ANOVA table, the group summaries, Welch's ANOVA, η² and Tukey's pairwise comparisons.

![Dry weight per fertiliser; the brackets mark the pairs that differ in Tukey's HSD test (* p below 0.05, ** below 0.01, *** below 0.001).](fig/one-way-anova.png)

### Results

**One-way ANOVA (η² = 0.452)**

| Source | DF | Sum of squares | Mean square | F | p-value |
|---|---:|---:|---:|---:|---:|
| Fertiliser | 3 | 14.46 | 4.819 | 12.12 | 6.5e-6 |
| Residuals | 44 | 17.50 | 0.3977 |  |  |
| Total | 47 | 31.95 |  |  |  |

**Unequal variances**

| Test | Statistic | df | p-value | Estimate | 95 % CI | Effect size |
|---|---|---:|---:|---:|---:|---:|
| Welch's ANOVA | F = 10.78 | 3, 24.42 | 1.1e-4 | – | – | – |
| Levene (Brown–Forsythe) | F = 0.03382 | 3, 44 | 0.99 | – | – | – |

**Tukey's HSD: all pairs (difference in g)**

| Pair | Difference | 95 % simultaneous CI | Adjusted p | Significance |
|---|---:|---:|---:|---|
| NPK − Control | 1.51 | 0.819 … 2.19 | 3.3e-6 | *** |
| Nitrogen − Control | 0.731 | 0.0435 … 1.42 | 0.033 | * |
| Phosphate − Control | 0.442 | -0.246 … 1.13 | 0.33 | n.s. |
| Nitrogen − NPK | -0.776 | -1.46 … -0.0885 | 0.021 | * |
| Phosphate − NPK | -1.07 | -1.75 … -0.378 | 8.7e-4 | *** |
| Phosphate − Nitrogen | -0.289 | -0.977 … 0.398 | 0.68 | n.s. |

**What it means**

| Test | Reading |
|---|---|
| ANOVA | The fertilisers differ in their mean dry weight (p = 6.5e-6). |
| Tukey | 4 of the 6 pairs differ significantly at the 5 % level. |

## Two-way ANOVA with interaction

The two-way ANOVA tests two factors at once and their **interaction**: whether the effect of one factor depends on the level of the other. The sums of squares are of Type III. The interaction plot shows the cell means; parallel lines mean no interaction.

**When to use it:** For experiments with two factors, e.g. fertiliser and irrigation, temperature and catalyst, drug and dose.

### Example data

Yield of 8 plots per combination of three fertilisers (A, B, C) and two irrigation levels (low, high), normally distributed with SD 0.45 kg. Cell means (low/high water): A 3.8/4.4, B 4.0/5.6, C 4.6/5.2 kg; fertiliser B profits most from water. The dataset has 8 rows and is in `data/two-way-anova.csv`.

### How to

1. The two-way ANOVA needs indexed data: the example adds the sheet `Long` with the yields in one column and the factors `Fertiliser` and `Water` in two text columns.
2. Choose **Statistics → ANOVA…**, the test **Two-way ANOVA**, *Indexed*, the value column `Yield` and the factor columns `Fertiliser` and `Water`.
3. Press **Run**: the report sheet `ANOVA1` holds the Type III ANOVA table with the interaction.

![Yield of the six combinations of fertiliser and irrigation (light: low water, dark: high water).](fig/two-way-anova.png)

![Interaction plot of the cell means: the lines are not parallel, because fertiliser B gains much more from water than A and C.](fig/two-way-anova-2.png)

### Results

**Two-way ANOVA (Type III sums of squares)**

| Source | DF | Sum of squares | Mean square | F | p-value |
|---|---:|---:|---:|---:|---:|
| Fertiliser | 2 | 3.901 | 1.951 | 7.449 | 0.0017 |
| Water | 1 | 6.660 | 6.660 | 25.43 | 9.3e-6 |
| Fertiliser × Water | 2 | 1.807 | 0.9036 | 3.451 | 0.041 |
| Residuals | 42 | 11.00 | 0.2619 |  |  |

**Cell means (kg)**

| Fertiliser | Low water | High water | Gain from water |
|---|---:|---:|---:|
| A | 3.89 | 4.36 | 0.46 |
| B | 4.02 | 5.31 | 1.29 |
| C | 4.54 | 5.02 | 0.48 |

**What it means**

| Test | Reading |
|---|---|
| Fertiliser | The fertilisers differ in yield (p = 0.0017). |
| Water | More water increases the yield (p = 9.3e-6). |
| Interaction | The gain from water depends on the fertiliser (p = 0.041). |

## Repeated-measures ANOVA

The repeated-measures ANOVA compares conditions that were all measured on the same subjects. Removing the differences between subjects makes the test much more sensitive than a one-way ANOVA. Mauchly's test checks sphericity (equal variances of the differences); if it fails, the Greenhouse–Geisser or Huynh–Feldt corrected p-value is used.

**When to use it:** When every subject is measured under every condition or at every time point: learning curves, crossover trials, repeated tests.

### Example data

Number of words recalled from a list of 20 by 12 participants, each tested in silence, with background music and with traffic noise. Each person has an individual level (SD 2.5 words), the condition means are 14.0, 13.2 and 11.4 words, plus a scatter of 1.1 words; values are rounded to whole words. The dataset has 12 rows and is in `data/repeated-measures-anova.csv`.

### How to

1. Select the columns `Silence`, `Music` and `Noise` (one row per participant).
2. Choose **Statistics → ANOVA…** and **Repeated-measures ANOVA**.
3. Press **Run**: the report sheet `RMANOVA1` holds the ANOVA table with the Greenhouse–Geisser and Huynh–Feldt p-values, Mauchly's test and the condition means.

![Words recalled by each participant in the three conditions (grey) and the mean (orange): the levels of the participants differ a lot, but almost everyone recalls fewer words with noise.](fig/repeated-measures-anova.png)

### Results

**Repeated-measures ANOVA, 12 participants (partial η² = 0.737)**

| Source | DF | Sum of squares | Mean square | F | p-value |
|---|---:|---:|---:|---:|---:|
| Condition | 2 | 64.39 | 32.19 | 30.87 | 4.1e-7 |
| Participants | 11 | 292.2 | 26.57 |  |  |
| Error (condition × participant) | 22 | 22.94 | 1.043 |  |  |

**Sphericity (p-value of Mauchly's test, corrected p-values of the condition effect)**

| Quantity | Value | p-value |
|---|---:|---:|
| Mauchly's W | 0.5057 | 0.033 |
| Greenhouse–Geisser ε | 0.6692 | 2.2e-5 |
| Huynh–Feldt ε | 0.7277 | 1.1e-5 |

**Condition means (words)**

| Condition | Mean | SD |
|---|---:|---:|
| Silence | 13.33 | 2.77 |
| Music | 12.75 | 3.22 |
| Noise | 10.25 | 3.25 |

**What it means**

| Test | Reading |
|---|---|
| Condition | The background condition affects how many words are recalled (p = 4.1e-7). |

# Nonparametric tests

Rank tests compare groups without assuming normal distributions: they replace the values by their ranks, so they are robust against skewed data and outliers. Use them for small samples, ordinal scores (ratings), or clearly non-normal data.

## Wilcoxon and Mann–Whitney tests

The **Mann–Whitney U test** (Wilcoxon rank-sum test) compares two independent groups by the ranks of their values; the **Wilcoxon signed-rank test** compares paired measurements by the ranks of their differences, and the **sign test** only counts the signs. The estimate is the Hodges–Lehmann shift (median of the pairwise differences); the rank-biserial correlation is the effect size.

**When to use it:** Instead of the t-tests when the data are skewed, have outliers, or are ordinal scores.

### Example data

Recovery time in days of 14 patients with treatment A and 16 with treatment B, log-normally distributed (right-skewed) with medians 10.5 and 6.5 days and log-SD 0.45; and the tremor amplitude of 12 patients before and after a medication, log-normal with median 2.0 mm, reduced by a factor of exp(−0.25 ± 0.2). The dataset has 16 rows and is in `data/wilcoxon-mann-whitney.csv`.

### How to

1. Select the columns `Treatment A` and `Treatment B`.
2. Choose **Statistics → Nonparametric tests…** and **Mann–Whitney U test**.
3. Press **Run**: the report sheet `MannWhitney1` holds W, p and the Hodges–Lehmann shift with its interval. For the tremor data select `Tremor before` and `Tremor after` and choose **Wilcoxon signed-rank test** (or **Sign test**).

![Recovery times with treatments A and B: right-skewed with a few long recoveries, a case for the Mann–Whitney test (bracket).](fig/wilcoxon-mann-whitney.png)

![Tremor amplitude of each patient before and after the medication (grey) and the mean (orange).](fig/wilcoxon-mann-whitney-2.png)

### Results

**Rank tests (estimates: shift in days and mm; r = rank-biserial correlation)**

| Test | Statistic | df | p-value | Estimate | 95 % CI | Effect size |
|---|---|---:|---:|---:|---:|---|
| Mann–Whitney: A − B | W = 171.5 | – | 0.014 | 3.000 | 0.7000 … 6.100 | r = 0.53 |
| Wilcoxon signed-rank: after − before | V = 2 | – | 0.0015 | -0.5025 | -0.9000 … -0.2550 | r = -0.95 |
| Sign test: after − before | S = 1 | – | 0.0063 | -0.4650 | -0.8400 … -0.3500 | – |

**What it means**

| Test | Reading |
|---|---|
| Mann–Whitney | Recovery takes longer with treatment A (p = 0.014). |
| Wilcoxon | The medication reduces the tremor (p = 0.0015). |

## Kruskal–Wallis and Dunn's test

The **Kruskal–Wallis test** is the rank version of the one-way ANOVA: it tests whether several groups come from the same distribution. **Dunn's test** then compares all pairs of groups by their mean ranks, with p-values adjusted for the number of comparisons (Holm).

**When to use it:** To compare three or more groups with skewed data, such as lifetimes, concentrations or reaction times.

### Example data

Time to failure in a salt-spray test of 10 panels per coating (three coatings), log-normally distributed with medians 120, 150 and 260 h and log-SD 0.6, rounded to whole hours. The dataset has 10 rows and is in `data/kruskal-dunn.csv`.

### How to

1. Select the three coating columns.
2. Choose **Statistics → Nonparametric tests…**, **Kruskal–Wallis test** and the p-value adjustment **Holm**.
3. Press **Run**: the report sheet `KruskalWallis1` holds H and p, Dunn's pairwise comparisons and the mean ranks.

![Time to failure per coating as violins (density of the values) with the values as points; brackets mark the pairs that differ in Dunn's test.](fig/kruskal-dunn.png)

### Results

**Kruskal–Wallis rank sum test**

| Test | Statistic | df | p-value | Estimate | 95 % CI | Effect size |
|---|---|---:|---:|---:|---:|---|
| Kruskal–Wallis | H = 9.240 | 2 | 0.0099 | – | – | ε² = 0.32 |

**Dunn's test (Holm-adjusted)**

| Pair | Mean rank difference | z | p | Adjusted p | Significance |
|---|---:|---:|---:|---:|---|
| Coating 2 − Coating 1 | 8.85 | 2.25 | 0.025 | 0.049 | * |
| Coating 3 − Coating 1 | 11.4 | 2.90 | 0.0038 | 0.011 | * |
| Coating 3 − Coating 2 | 2.55 | 0.648 | 0.52 | 0.52 | n.s. |

**Mean ranks**

| Coating | Mean rank | Median (h) |
|---|---:|---:|
| Coating 1 | 8.75 | 118.0 |
| Coating 2 | 17.60 | 239.0 |
| Coating 3 | 20.15 | 243.0 |

**What it means**

| Test | Reading |
|---|---|
| Kruskal–Wallis | The coatings differ in their time to failure (p = 0.0099). |

## Friedman test

The **Friedman test** is the rank version of the repeated-measures ANOVA: each subject (block) ranks the conditions, and the test checks whether some conditions get consistently better ranks. Kendall's W (0 to 1) measures how much the subjects agree.

**When to use it:** For ratings or rankings by the same judges, and repeated measurements that are not normal.

### Example data

Ten judges score four recipes on a scale from 1 to 10. Each judge has a personal level (SD 1), the recipe means are 6.0, 6.4, 7.6 and 5.2 points, plus a scatter of 1 point; scores are whole numbers. The dataset has 10 rows and is in `data/friedman.csv`.

### How to

1. Select the columns `Recipe A` … `Recipe D` (one row per judge).
2. Choose **Statistics → Nonparametric tests…** and **Friedman test**.
3. Press **Run**: the report sheet `Friedman1` holds the Friedman χ² and its p-value.

![Scores of the four recipes by the ten judges (whole points, so the points overlap): recipe C scores best, recipe D worst.](fig/friedman.png)

### Results

**Friedman rank sum test (W = Kendall's W)**

| Test | Statistic | df | p-value | Estimate | 95 % CI | Effect size |
|---|---|---:|---:|---:|---:|---|
| Friedman | Q = 13.50 | 3 | 0.0037 | – | – | W = 0.45 |

**Mean rank within the judges and mean score**

| Recipe | Mean rank | Mean score |
|---|---:|---:|
| Recipe A | 2.20 | 6.20 |
| Recipe B | 2.55 | 6.40 |
| Recipe C | 3.60 | 7.70 |
| Recipe D | 1.65 | 5.40 |

**What it means**

| Test | Reading |
|---|---|
| Friedman | The judges consistently prefer some recipes (p = 0.0037). |

## Kolmogorov–Smirnov two-sample test

The two-sample **Kolmogorov–Smirnov test** compares the whole distributions of two samples: its statistic D is the largest vertical distance between their empirical distribution functions (ECDFs). Unlike the t-test or the Mann–Whitney test it also detects differences in spread or shape.

**When to use it:** When two samples may have the same centre but a different spread or shape, e.g. particle sizes, delays, or a simulation against measurements.

### Example data

Particle sizes of a powder from two mills: 80 particles from mill 1, normal with mean 50 µm and SD 5 µm, and 70 particles from mill 2, mean 50.5 µm and SD 9.5 µm: about the same centre, but mill 2 is much less uniform. The dataset has 80 rows and is in `data/ks-two-sample.csv`.

### How to

1. Select the columns `Mill 1` and `Mill 2`.
2. Choose **Statistics → Nonparametric tests…** and **Kolmogorov–Smirnov two-sample test**.
3. Press **Run**: the report sheet `KSTest1` holds D and its p-value.

![Empirical distribution functions of the particle sizes of both mills; the dimension line marks the largest distance D, the statistic of the Kolmogorov–Smirnov test.](fig/ks-two-sample.png)

### Results

**Two-sample tests: mill 1 against mill 2**

| Test | Statistic | df | p-value | Estimate | 95 % CI | Effect size |
|---|---|---:|---:|---:|---:|---|
| Kolmogorov–Smirnov | D = 0.2482 | – | 0.020 | – | – | – |
| Mann–Whitney (for comparison) | W = 2934 | – | 0.61 | 0.6000 | -1.900 … 3.600 | – |
| Welch t-test (for comparison) | t = 0.3408 | 92.15 | 0.73 | 0.4670 | -2.254 … 3.188 | d = 0.058 |

**What it means**

| Test | Reading |
|---|---|
| Kolmogorov–Smirnov | The size distributions differ (p = 0.020). |
| Welch | The means do not differ: only the KS test sees the different spread (p = 0.73). |

# Correlation

A correlation coefficient measures how closely two variables move together, from −1 (exactly opposite) through 0 (no relation) to +1 (exactly together). Pearson's r measures a straight-line relation; Spearman's ρ and Kendall's τ any monotonic one. Correlation does not prove cause: a third variable can drive both.

## Pearson, Spearman and Kendall correlation

**Pearson's r** measures the strength of a straight-line relation; it is tested with a t statistic and has a confidence interval (Fisher z). **Spearman's ρ** is Pearson's r of the ranks and **Kendall's τ** counts concordant pairs; both measure any monotonic relation and are robust against outliers. r² is the share of the variance of one variable explained by the other.

**When to use it:** To quantify how closely two measured variables are related, before or instead of a regression.

### Example data

Body height and weight of 40 adults: height normal with mean 172 cm and SD 9 cm, weight `−95 kg + 0.95 kg/cm · height` plus a normal scatter with SD 7 kg. The dataset has 40 rows and is in `data/correlation-tests.csv`.

### How to

1. Select the columns `Height` and `Weight`.
2. Choose **Statistics → Correlation…**, the test **Correlation (pairs and matrix)** and the coefficient **Pearson** (or Spearman, Kendall).
3. Press **Run**: the report sheet `Correlation1` holds the coefficient, its test and confidence interval.

![Weight against height with the regression line and its 95 % confidence and prediction bands.](fig/correlation-tests.png)

### Results

**Correlation of height and weight (estimate: coefficient)**

| Test | Statistic | df | p-value | Estimate | 95 % CI | Effect size |
|---|---|---:|---:|---:|---:|---|
| Pearson's r | t = 5.143 | 38 | 8.5e-6 | 0.6406 | 0.4111 … 0.7937 | r² = 0.41 |
| Spearman's ρ | S = 3981 | – | 1.5e-5 | 0.6265 | – | – |
| Kendall's τ | z = 4.370 | – | 1.2e-5 | 0.4817 | – | – |

**What it means**

| Test | Reading |
|---|---|
| Pearson | Taller people are heavier; height explains 41 % of the variance of the weight (p = 8.5e-6). |

## Partial correlation

The partial correlation measures the relation between two variables after removing the linear effect of one or more control variables. It is the correlation of the residuals of both variables regressed on the controls. A strong correlation that vanishes when a third variable is controlled is called spurious.

**When to use it:** When a third variable may drive both variables, e.g. temperature, age, time or size.

### Example data

40 summer days at a beach: the air temperature (normal, mean 25 °C, SD 3.5 °C) drives both the ice cream sales `150 + 14·(T − 25 °C)` cones and the sunburn cases `12 + 1.0·(T − 25 °C)`, each with independent normal scatter (SD 18 cones and 1.5 cases), rounded to whole numbers. The dataset has 40 rows and is in `data/partial-correlation.csv`.

### How to

1. Select `Ice cream sales`, then `Sunburn cases`, then the control variable `Temperature` (in this order).
2. Choose **Statistics → Correlation…** and **Partial correlation**.
3. Press **Run**: the report sheet `PartialCor1` holds the partial correlation and its test.

![Sunburn cases against ice cream sales: a strong correlation, although neither causes the other.](fig/partial-correlation.png)

![The same data after removing the effect of temperature from both variables (residuals of a regression on temperature): no relation is left; the partial correlation is their correlation.](fig/partial-correlation-2.png)

### Results

**Pearson and partial correlations (estimate: r)**

| Test | Statistic | df | p-value | Estimate | 95 % CI | Effect size |
|---|---|---:|---:|---:|---:|---:|
| Ice cream and sunburn | t = 11.75 | 38 | 3.2e-14 | 0.8855 | 0.7926 … 0.9382 | – |
| Ice cream and sunburn, temperature removed | t = -0.1495 | 37 | 0.88 | -0.02457 | -0.3375 … 0.2932 | – |
| Temperature and ice cream | t = 15.64 | 38 | 3.8e-18 | 0.9303 | 0.8713 … 0.9628 | – |
| Temperature and sunburn | t = 19.77 | 38 | 1.3e-21 | 0.9547 | 0.9154 … 0.9760 | – |

**What it means**

| Test | Reading |
|---|---|
| Ice cream and sunburn | Strongly correlated (p = 3.2e-14). |
| Partial | No correlation left once temperature is controlled: the relation is spurious (p = 0.88). |

## Correlation matrix

A correlation matrix shows the correlation of every pair of several variables at once, here as a heatmap: blue for negative, red for positive correlation, white for none. Asterisks mark the p-values of the individual tests (* below 0.05, ** below 0.01, *** below 0.001).

**When to use it:** To get an overview of many variables, to find related or redundant measurements, or to choose variables for a regression.

### Example data

Daily weather of 60 days: temperature (mean 18 °C, SD 6 °C), solar radiation rising with temperature (`450 + 25·(T − 18) W/m²` + SD 80), relative humidity falling with temperature (`70 − 1.8·(T − 18) %` + SD 6), air pressure (mean 1013 hPa, SD 6) and wind speed falling with pressure (`4 − 0.25·(p − 1013) m/s` + SD 1.2). The dataset has 60 rows and is in `data/correlation-matrix.csv`.

### How to

1. Select all five weather columns.
2. Choose **Statistics → Correlation…** and **Correlation (pairs and matrix)**.
3. Press **Run**: the report sheet `Correlation1` holds the test of every pair, the correlation matrix and the matrix of p-values. Plot the matrix as a heatmap for the figure.

![Correlation matrix of the weather variables as a heatmap with the coefficients written in the cells; the diagonal names the variables.](fig/correlation-matrix.png)

### Results

**Pearson correlation matrix (* p below 0.05, ** below 0.01, *** below 0.001)**

| Variable | Temp. | Solar | Humidity | Pressure | Wind |
|---|---:|---:|---:|---:|---:|
| Temperature | 1 | 0.90*** | -0.85*** | 0.21 | -0.04 |
| Solar radiation | 0.90*** | 1 | -0.78*** | 0.22 | 0.01 |
| Humidity | -0.85*** | -0.78*** | 1 | -0.15 | 0.04 |
| Pressure | 0.21 | 0.22 | -0.15 | 1 | -0.81*** |
| Wind speed | -0.04 | 0.01 | 0.04 | -0.81*** | 1 |

**What it means**

| Test | Reading |
|---|---|
| Strongest pair | Temperature and solar radiation are most closely related (r = 0.90) (p = 4.9e-23). |

# Multivariate analysis

These methods look at many variables at once: PCA condenses them into a few components, cluster analysis finds groups without knowing them in advance.

## Principal component analysis

PCA replaces correlated variables by uncorrelated principal components, ordered by the variance they explain (the eigenvalues). The loadings say how much each variable contributes to a component; the scores are the observations in the new coordinates. In the biplot, variables whose arrows point the same way are correlated.

**When to use it:** To reduce many correlated measurements to a few factors, to find the main directions of variation, or to spot groups and outliers.

### Example data

50 adults with hidden size s and girth g (standard normal): height 172 + 8s, arm span 173 + 8.5s, leg length 82 + 4.5s, waist 85 + 3s + 8g (cm), weight 72 + 6s + 9g (kg), plus normal noise (SD 1.5, 2, 1.2, 2, 3). The dataset has 50 rows and is in `data/pca.csv`.

### How to

1. Select the five measurement columns.
2. Choose **Statistics → Multivariate analysis…** and **Principal component analysis (PCA)** with the matrix **Correlation**.
3. Press **Run**: report `PCA1` (eigenvalues, loadings), scores `PCAScores1`, scree plot and biplot.

![Scree plot: two large eigenvalues (size and girth), the rest is noise.](fig/pca.png)

![Biplot: people as points, variables as arrows. The lengths point along PC1 (size), waist and weight towards PC2 (girth).](fig/pca-2.png)

### Results

**Eigenvalues**

| Component | Eigenvalue | Cumulative (%) |
|---|---:|---:|
| PC1 | 3.393 | 67.86 |
| PC2 | 1.443 | 96.72 |
| PC3 | 0.08192 | 98.35 |
| PC4 | 0.04812 | 99.32 |
| PC5 | 0.03421 | 100.0 |

**Loadings (eigenvectors)**

| Variable | PC1 | PC2 |
|---|---:|---:|
| Height | 0.5036 | -0.2791 |
| Arm span | 0.5098 | -0.2475 |
| Leg length | 0.4981 | -0.2962 |
| Waist | 0.2889 | 0.6880 |
| Weight | 0.3936 | 0.5475 |

**What it means**

| Test | Reading |
|---|---|
| Conclusion | PC1 explains 67.8558 % and PC1 and PC2 together 96.7151 % of the variance of the standardised variables; 2 component(s) explain at least 80 % (50 observations). |

## k-means cluster analysis

k-means splits the observations into k groups, each observation in the group with the nearest centre (centroid), so that the scatter within the groups is smallest. It tries several random starts and keeps the best. The silhouette width (−1 to 1) says how well the clusters are separated.

**When to use it:** To find natural groups without known labels: cell populations, customer segments, operating states of a machine.

### Example data

Forward and side scatter of 75 white blood cells, 25 per type, normal around (40, 15), (70, 40) and (60, 80) with SDs of 5–8 units. `Cell type` holds the true type (1–3). The dataset has 75 rows and is in `data/k-means.csv`.

### How to

1. Select `Forward scatter` and `Side scatter`.
2. Choose **Statistics → Multivariate analysis…** and **k-means cluster analysis** with k = 3.
3. Press **Run**: report `KMeans1`, a new `Cluster` column and a scatter plot by cluster. **Hierarchical cluster analysis** draws a dendrogram instead.

![The cells by k-means cluster with the centroids (crosses): the three cell types.](fig/k-means.png)

### Results

**Clusters and centroids**

| Cluster | Size | Forward scatter | Side scatter |
|---|---:|---:|---:|
| 1 | 25.00 | 41.06 | 13.56 |
| 2 | 25.00 | 62.17 | 77.32 |
| 3 | 25.00 | 69.14 | 42.49 |

**What it means**

| Test | Reading |
|---|---:|
| Conclusion | 3 clusters of sizes 25, 25, 25; they explain 92.1454 % of the total sum of squares (mean silhouette width 0.701633). |

# ROC and survival analysis

The ROC curve measures how well a score separates two classes; survival analysis estimates the time to an event when some observations are censored.

## ROC curve and AUC

A ROC curve plots, for every threshold of a score, the true positive rate (sensitivity) against the false positive rate (1 − specificity). The area under it (AUC) is the chance that a positive case scores higher than a negative one: 0.5 is guessing, 1 perfect. DeLong's test compares two scores on the same cases.

**When to use it:** To evaluate a diagnostic test or classifier, choose a threshold (Youden's J), or pick the better of two markers.

### Example data

Two markers in 60 patients, 30 sick (`Disease` = 1): marker A normal with mean 20 (SD 5) in healthy and 28 (SD 6) in sick patients, marker B 50 and 56 (SD 10). The dataset has 60 rows and is in `data/roc-curve.csv`.

### How to

1. Select `Marker A`, `Marker B`, then `Disease`.
2. Choose **Statistics → ROC curves and survival…** and **Compare two ROC curves (DeLong)**.
3. Press **Run**: report `ROC1` (AUC, SE, Youden threshold, DeLong's test) and the ROC graph.

![ROC curves with AUC ± SE; the diagonal is guessing.](fig/roc-curve.png)

### Results

**Area under the curve**

| Score | AUC | SE | Youden threshold |
|---|---:|---:|---:|
| Marker A | 0.8683 | 0.04678 | 22.00 |
| Marker B | 0.6133 | 0.07402 | 54.10 |

**DeLong test**

| AUC difference | z | p-value |
|---|---:|---:|
| 0.2550 | 2.877 | 0.004017 |

**What it means**

| Test | Reading |
|---|---|
| Conclusion | Significant at α = 0.05: the AUCs of Marker A and Marker B differ (p = 0.00401748). AUC of Marker A = 0.868333 ± 0.0467781 (95 % CI 0.77665 – 0.960017); AUC of Marker B = 0.613333 ± 0.0740232 (95 % CI 0.46825 – 0.758416). |

## Kaplan–Meier survival analysis

The Kaplan–Meier curve is the probability of no event yet at each time, from data where some observations end without an event (censored, + marks). The median survival is where it crosses 0.5. The log-rank test compares groups over the whole time; Peto–Peto weights early differences more.

**When to use it:** For times to an event with censoring: relapse in clinical studies, failure in reliability tests.

### Example data

R's `survival::aml`: weeks to relapse of 23 leukaemia patients, 11 with maintenance chemotherapy (`Maintenance` = 1); `Relapse` 0 means censored. The dataset has 23 rows and is in `data/kaplan-meier.csv`.

### How to

1. Select `Weeks`, `Relapse` and `Maintenance`, in this order.
2. Choose **Statistics → ROC curves and survival…** and **Kaplan–Meier survival**.
3. Press **Run**: report `Survival1` (medians, survival table, log-rank and Peto–Peto tests) and the step curves.

![Time to relapse with (1) and without (0) maintenance; + marks censored patients.](fig/kaplan-meier.png)

### Results

**Summary**

| Group | N | Events | Median |
|---|---:|---:|---:|
| 0 | 12.00 | 11.00 | 23.00 |
| 1 | 11.00 | 7.000 | 31.00 |

**Tests of equal survival**

| Test | χ² | p-value |
|---|---:|---:|
| Log-rank (Mantel–Cox) | 3.396 | 0.06534 |
| Peto–Peto (Wilcoxon) | 2.779 | 0.09549 |

**What it means**

| Test | Reading |
|---|---|
| Conclusion | Not significant at α = 0.05: the data give no evidence that survival differs between the Maintenance groups (log-rank test) (p = 0.0653393). Median survival: 0 23, 1 31. Peto–Peto p = 0.0954911. |

# Quality control

Statistical process control watches a running process. A control chart plots a statistic per sample (subgroup mean, range, proportion defective) with a centre line and control limits three sigma away; points beyond the limits or unusual runs (the Western Electric or Nelson rules) signal a special cause worth looking for. Capability indices compare the spread of a stable process with its specification.

## X̄–R control chart

The X̄–R chart watches a process measured in small subgroups (here 5 parts per hour). The upper panel shows the subgroup means against their grand mean with limits ± A2·R̄, the lower panel the subgroup ranges (the short-term spread) with limits D3·R̄ and D4·R̄. The sigma of the process is estimated as R̄/d2. Red points break a run rule. The X̄–S chart uses the subgroup standard deviations instead of the ranges and allows subgroups of different size.

**When to use it:** For measured values taken in rational subgroups (consecutive parts from one machine): to see when the process mean shifts or its spread grows, and to estimate its sigma for the capability analysis.

### Example data

Shaft diameters, 25 subgroups of 5 parts: `d = 25.000 mm + 0.010 mm · z` (z standard normal, fixed seed) for subgroups 1–17, and `25.012 mm + 0.010 mm · z` from subgroup 18 on: the mean shifts by 1.2 σ, 2.7 standard errors of a subgroup mean. `Subgroup` holds the subgroup number of each part. The dataset has 125 rows and is in `data/xbar-r-chart.csv`.

### How to

1. Select the column `Diameter`.
2. Choose **Statistics → Quality → Control chart…**, the chart **Xbar–R chart**, the subgroup size 5, *Phase-I points* 17 (the limits come from the stable start) and the run rules **Western Electric**.
3. Press **Run**: report `ControlChart1` (centre, limits, sigma, the violations with point and rule), data sheet `ControlChartData1` and the graph with the X̄ panel above the R panel. **Xbar–S chart** uses the subgroup standard deviations instead.
4. With the data in one column per subgroup, select those columns instead; with a subgroup id column, choose *Indexed* and pick `Diameter` and `Subgroup`.

![X̄–R chart with limits from subgroups 1–17: the subgroup means (top) shift up after subgroup 17 and break the Western Electric run rules (red); the ranges (bottom) stay in control.](fig/xbar-r-chart.png)

### Results

**Control limits**

| Chart | Centre | LCL | UCL | Signals |
|---|---:|---:|---:|---:|
| Xbar | 25.00 | 24.99 | 25.01 | 13.00 |
| R | 0.02094 | 0 | 0.04428 | 0 |

**Violations**

| Chart | Point | Value | Rule |
|---|---:|---:|---|
| Xbar | 19.00 | 25.02 | WE1: 1 point beyond 3σ |
| Xbar | 21.00 | 25.01 | WE2: 2 of 3 beyond 2σ |
| Xbar | 22.00 | 25.01 | WE2: 2 of 3 beyond 2σ |
| Xbar | 22.00 | 25.01 | WE3: 4 of 5 beyond 1σ |
| Xbar | 23.00 | 25.01 | WE3: 4 of 5 beyond 1σ |
| Xbar | 23.00 | 25.01 | WE4: 8 in a row on one side |
| Xbar | 24.00 | 25.01 | WE2: 2 of 3 beyond 2σ |
| Xbar | 24.00 | 25.01 | WE3: 4 of 5 beyond 1σ |
| Xbar | 24.00 | 25.01 | WE4: 8 in a row on one side |
| Xbar | 25.00 | 25.02 | WE1: 1 point beyond 3σ |
| Xbar | 25.00 | 25.02 | WE2: 2 of 3 beyond 2σ |
| Xbar | 25.00 | 25.02 | WE3: 4 of 5 beyond 1σ |
| Xbar | 25.00 | 25.02 | WE4: 8 in a row on one side |

**What it means**

| Test | Reading |
|---|---|
| Conclusion | Not in statistical control (the limits and the Western Electric rules): Xbar chart points 19, 21, 22, 23, 24, 25 (WE1, WE2, WE3, WE4). |

## I-MR control chart (individuals)

The individuals and moving-range (I-MR) chart is the control chart for one value per sample. The upper panel shows the values with limits x̄ ± 2.66·MR̄, the lower one the moving ranges of two consecutive values (limit 3.27·MR̄). The sigma is estimated as MR̄/1.128.

**When to use it:** When each sample gives a single value: batch processes, daily lab results, slow processes where subgroups make no sense.

### Example data

Viscosity of 40 batches: `η = 1200 mPa·s + 15 mPa·s · z` for batches 1–30, and 30 mPa·s higher (2 σ) for batches 31–40. The dataset has 40 rows and is in `data/imr-chart.csv`.

### How to

1. Select the column `Viscosity`.
2. Choose **Statistics → Quality → Control chart…** and **I-MR chart (individuals)**.
3. To take the limits from the stable start only, set *Phase-I points* to 30. Press **Run**: report, data sheet and the I and MR panels.

![I-MR chart: the last ten batches run high and break the run rules (red).](fig/imr-chart.png)

### Results

**Control limits**

| Chart | Centre | LCL | UCL | Signals |
|---|---:|---:|---:|---:|
| I | 1204 | 1155 | 1253 | 5.000 |
| MR | 18.38 | 0 | 60.03 | 0 |

**Violations**

| Chart | Point | Value | Rule |
|---|---:|---:|---|
| I | 8.000 | 1165 | WE2: 2 of 3 beyond 2σ |
| I | 8.000 | 1165 | WE3: 4 of 5 beyond 1σ |
| I | 34.00 | 1239 | WE2: 2 of 3 beyond 2σ |
| I | 35.00 | 1236 | WE3: 4 of 5 beyond 1σ |
| I | 38.00 | 1236 | WE4: 8 in a row on one side |

**What it means**

| Test | Reading |
|---|---|
| Conclusion | Not in statistical control (the limits and the Western Electric rules): I chart points 8, 34, 35, 38 (WE2, WE3, WE4). |

## p control chart (proportion defective)

The p chart plots the proportion of defective items per sample against the average proportion p̄ = Σd / Σn. Its limits p̄ ± 3·√(p̄(1 − p̄)/n) depend on the sample size, so they step from sample to sample when the sizes vary. The np chart plots the number defective for a constant sample size; the c and u charts plot defects (several per item possible) per sample or per unit.

**When to use it:** For pass/fail inspection results: the share of rejected parts per shift or day.

### Example data

30 days of final inspection: `Inspected` n = 180 + floor(41·u) parts (u uniform), each defective with probability 0.04, from day 22 to 26 with probability 0.09. The dataset has 30 rows and is in `data/p-chart.csv`.

### How to

1. Select the column `Defective`, then `Inspected`.
2. Choose **Statistics → Quality → Control chart…** and **p chart (proportion defective)**.
3. Press **Run**: report `ControlChart1` and the chart with step limits that follow the sample sizes.

![p chart: the limits step with the number inspected; days 22–26 stand out.](fig/p-chart.png)

### Results

**Control limits**

| Chart | Centre | LCL | UCL | Signals |
|---|---:|---:|---:|---:|
| p | 0.04739 | – | – | 8.000 |

**Violations**

| Chart | Point | Value | Rule |
|---|---:|---:|---|
| p | 23.00 | 0.1065 | WE1: 1 point beyond 3σ |
| p | 24.00 | 0.1250 | WE1: 1 point beyond 3σ |
| p | 24.00 | 0.1250 | WE2: 2 of 3 beyond 2σ |
| p | 25.00 | 0.1056 | WE1: 1 point beyond 3σ |
| p | 25.00 | 0.1056 | WE2: 2 of 3 beyond 2σ |
| p | 25.00 | 0.1056 | WE3: 4 of 5 beyond 1σ |
| p | 26.00 | 0.09045 | WE2: 2 of 3 beyond 2σ |
| p | 26.00 | 0.09045 | WE3: 4 of 5 beyond 1σ |

**What it means**

| Test | Reading |
|---|---|
| Conclusion | Not in statistical control (the limits and the Western Electric rules): p chart points 23, 24, 25, 26 (WE1, WE2, WE3). |

## Process capability (Cp, Cpk, Pp, Ppk)

Capability indices compare the specification width with the process spread. Cp = (USL − LSL)/6σ is the potential if the process were centred; Cpk = min(USL − x̄, x̄ − LSL)/3σ also accounts for the off-centre mean. Cp and Cpk use the within-subgroup sigma (short term, R̄/d2), Pp and Ppk the overall standard deviation (long term); Cpm penalises the distance from the target. The histogram shows the data with both normal curves and the specification limits.

**When to use it:** For a stable process (check the control chart first) with a tolerance: to state how many parts will be out of specification, and as the usual acceptance figure (Cpk ≥ 1.33).

### Example data

Lengths of 100 parts in 20 subgroups of 5: `L = 50.010 mm + 0.025 mm · z`; specification 50.00 ± 0.10 mm (LSL 49.90, USL 50.10). The dataset has 100 rows and is in `data/process-capability.csv`.

### How to

1. Select the column `Length`.
2. Choose **Statistics → Quality → Process capability…**, subgroup size 5, LSL 49.9 and USL 50.1 (leave the target empty for the middle).
3. Press **Run**: report `Capability1` (Cp, Cpk with confidence intervals, Pp, Ppk, Cpm, within and overall sigma, observed and expected ppm) and the histogram with both normal curves.

![Histogram of the lengths with the normal curves of the within (solid) and overall (dashed) sigma and the specification limits.](fig/process-capability.png)

### Results

**Capability indices**

| Index | Value | Lower CL | Upper CL |
|---|---:|---:|---:|
| Cp | 1.315 | 1.132 | 1.498 |
| Cpk | 1.224 | 1.042 | 1.407 |
| Cpl | 1.406 | – | – |
| Cpu | 1.224 | – | – |
| Pp | 1.255 | – | – |
| Ppk | 1.168 | – | – |
| Ppl | 1.342 | – | – |
| Ppu | 1.168 | – | – |
| Cpm | 1.214 | – | – |

**Performance (ppm)**

| Outside | Observed | Expected within | Expected overall |
|---|---:|---:|---:|
| Below LSL | 0 | 12.29 | 28.53 |
| Above USL | 0 | 120.1 | 229.4 |
| Total | 0 | 132.4 | 258.0 |

**What it means**

| Test | Reading |
|---|---|
| Conclusion | Cpk = 1.224 (95 % CI 1.042 – 1.407), Ppk = 1.168: the process is marginally capable (Cpk between 1 and 1.33); expected 258 ppm outside the specification (overall sigma). |

# Time series

A time series is a sequence of values in time order, such as monthly sales or daily temperatures. Neighbouring values are usually related, so the methods of the earlier chapters, which assume independent values, do not apply. The tools in this chapter measure that dependence (autocorrelation), split a series into trend and seasonal pattern, and forecast it with ARIMA models or exponential smoothing.

## Autocorrelation (ACF and PACF)

The autocorrelation function (ACF) is the correlation of a series with itself shifted by k steps (lag k). The partial autocorrelation (PACF) is the correlation at lag k after removing the effect of the shorter lags. For white noise both stay inside the band ±1.96/√n. The Ljung–Box test checks all lags up to k together. An AR(p) process has a PACF that cuts off after lag p and an ACF that decays slowly.

**When to use it:** Before modelling a time series: to see whether the values are independent (white noise), to choose the orders of an ARIMA model, and to check that the residuals of a model are white noise.

### Example data

200 daily temperature anomalies from an AR(1) process: `x(t) = 0.7·x(t−1) + e(t)`, e normally distributed with σ = 0.5 °C, x(0) = 0. Expected: ACF ≈ 0.7^k, PACF ≈ 0.7 at lag 1 and close to 0 afterwards. The dataset has 200 rows and is in `data/autocorrelation.csv`.

### How to

1. Click the header of the `Anomaly` column.
2. Choose **Statistics → Time series → Autocorrelation…** and set the largest lag to 20.
3. Press **Run**: the report `Autocorrelation1` lists ACF, PACF and the Ljung–Box test for each lag; the graph shows the ACF (top) and PACF (bottom) as stems with the 95 % band.

![ACF (top) and PACF (bottom) of the AR(1) anomalies with the 95 % band: the ACF decays like 0.7^k, the PACF cuts off after lag 1.](fig/autocorrelation.png)

### Results

**Autocorrelation**

| Lag | ACF | PACF | p-value |
|---|---:|---:|---:|
| 1.000 | 0.7132 | 0.7132 | 2.941e-24 |
| 2.000 | 0.4661 | -0.08655 | 8.953e-33 |
| 3.000 | 0.3250 | 0.05233 | 1.852e-36 |
| 4.000 | 0.2683 | 0.07589 | 9.906e-39 |
| 5.000 | 0.2580 | 0.07683 | 8.112e-41 |
| 6.000 | 0.1775 | -0.1097 | 2.159e-41 |
| 7.000 | 0.08876 | -0.03871 | 5.903e-41 |
| 8.000 | 0.01216 | -0.05287 | 3.285e-40 |
| 9.000 | -0.04316 | -0.04884 | 1.429e-39 |
| 10.00 | -0.09653 | -0.08347 | 2.728e-39 |
| 11.00 | -0.1482 | -0.05818 | 1.354e-39 |
| 12.00 | -0.1418 | 0.04830 | 7.802e-40 |
| 13.00 | -0.1491 | -0.05574 | 3.477e-40 |
| 14.00 | -0.1123 | 0.07575 | 4.029e-40 |
| 15.00 | -0.1164 | -0.06238 | 4.090e-40 |
| 16.00 | -0.1471 | -0.04755 | 1.749e-40 |
| 17.00 | -0.1660 | -0.04788 | 3.932e-41 |
| 18.00 | -0.2110 | -0.1132 | 1.479e-42 |
| 19.00 | -0.2288 | -0.06120 | 2.397e-44 |
| 20.00 | -0.2032 | 0.01462 | 1.197e-45 |

**Ljung-Box test**

| Test | Q | df | p-value |
|---|---:|---:|---:|
| Ljung-Box, lags 1-20 | 269.7 | 20.00 | 1.197e-45 |

**What it means**

| Test | Reading |
|---|---|
| Conclusion | Significant at α = 0.05: Anomaly is autocorrelated (not white noise) up to lag 20; 14 of 20 autocorrelations lie outside ±0.13859 (p = 1.1967e-45). |

## ARIMA model and forecast

An ARIMA(p,d,q) model differences the series d times to remove a trend, then explains each value by the p previous values (autoregressive part) and the q previous random shocks (moving average part). The coefficients are estimated by maximum likelihood and reported with standard errors, z and p-values; AIC, AICc and BIC compare models (smaller is better). The forecast continues the model; its prediction band widens with the horizon.

**When to use it:** To forecast a series without a fixed seasonal pattern (or with one, using the seasonal orders P, D, Q and the period), and to describe how a series depends on its past.

### Example data

144 months of a price index following ARIMA(1,1,1): the monthly changes w follow `w(t) = 0.6·w(t−1) + e(t) + 0.3·e(t−1)`, e normally distributed with σ = 1, and the index starts at 100. The dataset has 144 rows and is in `data/arima-forecast.csv`.

### How to

1. Click the header of the `Price index` column.
2. Choose **Statistics → Time series → ARIMA…**, the order p = 1, d = 1, q = 1, no seasonal part, the method *CSS, then exact ML* and the horizon 24.
3. Press **Run**: report `ARIMA1` (coefficients with SE, z and p, σ², log likelihood, AIC, AICc, BIC and the forecast), data sheet `ArimaData1` with fitted values and residuals, a residual graph and the forecast graph with the 95 % prediction band.

![Residuals of the ARIMA(1,1,1) model: no pattern left.](fig/arima-forecast.png)

![The price index with the ARIMA(1,1,1) forecast for 24 months and its 95 % prediction band.](fig/arima-forecast-2.png)

### Results

**Coefficients**

| Term | Estimate | SE | z | p-value |
|---|---:|---:|---:|---:|
| ar1 | 0.5323 | 0.09393 | 5.667 | 1.455e-8 |
| ma1 | 0.4300 | 0.1079 | 3.987 | 6.695e-5 |

**Model**

| Quantity | Value |
|---|---:|
| sigma^2 | 0.9114 |
| Log likelihood | -196.7 |
| AIC | 399.5 |
| AICc | 399.7 |
| BIC | 408.4 |
| Observations used | 143.0 |

**What it means**

| Test | Reading |
|---|---|
| Conclusion | ARIMA(1,1,1) of Price index (CSS, then exact ML): σ² = 0.911397, AIC = 399.499. Significant at α = 0.05: ar1, ma1. Forecast for 24 steps with 95 % prediction interval. |

## Exponential smoothing (Holt–Winters)

Exponential smoothing keeps a running level, trend and seasonal pattern and updates them with every new value; older values count less and less. α, β and γ (between 0 and 1) say how fast the level, trend and season adapt; they are chosen to minimise the squared one-step forecast errors. Holt–Winters multiplicative suits seasonal swings that grow with the level.

**When to use it:** For short-term forecasts of series with trend and seasonality, such as sales, demand or passenger numbers, when a simple and robust method is wanted.

### Example data

96 months of passenger numbers (thousands): `y = (200 + 1.5·t)·(1 + 0.15·sin(2π t / 12))·(1 + 0.02·z)`, t = 1 … 96 months, z standard normal. The seasonal swing grows with the level (multiplicative). The dataset has 96 rows and is in `data/holt-winters.csv`.

### How to

1. Click the header of the `Passengers` column.
2. Choose **Statistics → Time series → Exponential smoothing…**, the model **Holt–Winters multiplicative**, period 12 and horizon 24.
3. Press **Run**: report `Smoothing1` (α, β, γ, SSE and the forecast), data sheet `SmoothingData1` and the graph of the data, the one-step fitted values and the forecast.

![Passenger numbers with the one-step fitted values (dashed) and the Holt–Winters forecast with its band.](fig/holt-winters.png)

### Results

**Parameters**

| Parameter | Value |
|---|---:|
| alpha (level) | 0.1556 |
| beta (trend) | 2.998e-4 |
| gamma (season) | 0.4379 |
| phi (damping) | 1.000 |

**Fit**

| Quantity | Value |
|---|---:|
| SSE | 4248 |
| RMSE (one-step) | 7.111 |
| Start level | 208.5 |
| Start trend | 1.465 |
| Period | 12.00 |
| Predicted values | 84.00 |

**What it means**

| Test | Reading |
|---|---|
| Conclusion | Holt–Winters multiplicative of Passengers: α = 0.15564, β = 0.00029984, γ = 0.437864; one-step RMSE 7.11101. Forecast for 24 steps. |

## Seasonal decomposition (STL)

A decomposition writes the series as trend + seasonal + remainder. STL (Cleveland et al. 1990) estimates the trend and the seasonal pattern with local regression (loess), so it is robust and works for any period; the classical method uses moving averages. The strengths of trend and seasonality, 1 − Var(R)/Var(T + R) and 1 − Var(R)/Var(S + R), say how much each component stands out from the remainder (0 = none, 1 = strong).

**When to use it:** To see the long-term trend without the seasonal swing (and the reverse), to seasonally adjust a series, or to check the remainder for outliers and structural changes.

### Example data

120 months of CO₂ concentration: `c = 380 + 0.15·t + 3·sin(2π t / 12) + cos(4π t / 12) + 0.4·z` ppm, t = 1 … 120 months, z standard normal. The dataset has 120 rows and is in `data/stl-decomposition.csv`.

### How to

1. Click the header of the `CO2` column.
2. Choose **Statistics → Time series → Decomposition…**, the method **STL** and period 12.
3. Press **Run**: report `Decomposition1` (component variances, strengths and the seasonal figure), data sheet `DecompositionData1` and the four panels data, trend, seasonal and remainder.

![STL decomposition of the CO₂ series: data, trend, seasonal pattern and remainder.](fig/stl-decomposition.png)

### Results

**Strength**

| Quantity | Value |
|---|---:|
| Trend strength | 0.9945 |
| Seasonal strength | 0.9699 |

**Seasonal figure**

| Season | Effect |
|---|---:|
| 1.000 | 1.825 |
| 2.000 | 1.943 |
| 3.000 | 1.930 |
| 4.000 | 2.244 |
| 5.000 | 2.001 |
| 6.000 | 0.8180 |
| 7.000 | -1.128 |
| 8.000 | -2.868 |
| 9.000 | -3.972 |
| 10.00 | -2.882 |
| 11.00 | -0.9349 |
| 12.00 | 1.024 |

**What it means**

| Test | Reading |
|---|---|
| Conclusion | STL (loess) decomposition of CO2 with period 12: trend strength 0.994, seasonal strength 0.97 (0 = none, 1 = the component dominates the remainder). |

# Diffraction and texture

X-ray diffraction measures the spacing of lattice planes through Bragg's law λ = 2d sin θ. The tools under Analysis › Diffraction turn a scan into a peak table and from it into lattice parameters, strain, crystallite size and the quality of a film's orientation (rocking curve). A pole figure shows how the crystallites are oriented: the intensity of one reflection over the tilt χ and the rotation φ.

## X-ray diffraction: peaks, lattice, size and rocking curve

The peak table removes the Kα2 component of a θ/2θ scan (Rachinger) and fits each peak with a pseudo-Voigt profile: position 2θ, FWHM, area, Lorentz fraction η and the lattice spacing d = λ / (2 sin θ). From the table, **Lattice parameters** computes c (and a) of a hexagonal crystal and the strain against a reference, **Crystallite size and strain** the Scherrer size D = Kλ / (β cos θ), and **Rocking curve** fits an ω scan for the tilt and the dislocation density. **Sample series table** collects all results of a sample into one row; **Add d-spacing top axis** labels the top axis of the scan in d.

**When to use it:** For thin films and powders: to identify phases, to follow the lattice parameter (strain) and crystallite size of a sample series, and to rate the crystal quality of epitaxial layers by the width of the rocking curve.

### Example data

A θ/2θ scan of the (0002) reflection of a 4 µm AlN film, 2θ = 35–37.5° in steps of 0.005°, Cu Kα1 = 1.540593 Å and Kα2 = 1.544414 Å with the intensity ratio 0.5: a pseudo-Voigt doublet with c = 4.9808 Å, FWHM 0.15° and η = 0.5 (area 1000 counts·°) on a background of 20 counts. The rocking curve (ω scan) of the same reflection has a FWHM of 800 arcsec and lies 0.03° above 2θ/2. Both have counting noise with σ = √I. The sheet carries the metadata a RAS import writes (wavelengths, ratio, fixed 2θ). The dataset has 501 rows and is in `data/xrd-analysis.csv`.

### How to

1. Click the plot of the scan (or the header of the `Intensity` column).
2. Choose **Analysis → Diffraction → XRD peak table…**; keep the wavelength *auto* (read from the metadata) and *Strip Kα2* on, and press **Run**: the sheet `XrdPeaks1` lists 2θ, FWHM, η, d and the area of the peak.
3. With `XrdPeaks1` active, choose **Lattice parameters…** (material AlN, (000l) series) and **Crystallite size and strain…** (K = 0.9, FWHM).
4. Click the header of `Intensity ω` and choose **Rocking curve…**; the 2θ comes from the metadata.
5. Choose **Sample series table…** to collect c, strain, size, FWHM, rocking FWHM and tilt in `XrdSeries1`, and **Add d-spacing top axis** on the graph of the scan. Each step is one undo step.

![The (0002) reflection of the AlN film: the Kα1 peak with the Kα2 shoulder at higher 2θ; the top axis shows the lattice spacing d.](fig/xrd-analysis.png)

![The rocking curve of (0002): FWHM 800 arcsec, its centre lies 0.03° above 2θ/2 (the tilt).](fig/xrd-analysis-2.png)

### Results

**Peak table XrdPeaks1 (Kα2 stripped, pseudo-Voigt fit)**

| Quantity | Result | True value |
|---|---:|---:|
| 2θ (°) | 36.0353 | 36.0349 |
| FWHM (°) | 0.1505 | 0.1500 |
| η | 0.510 | 0.500 |
| d (Å) | 2.49037 | 2.49040 |

**Sample series table XrdSeries1**

| Quantity | Result | True value |
|---|---:|---:|
| c (Å) | 4.9807 | 4.9808 |
| Strain of c against AlN | 3.11e-4 | 3.21e-4 |
| Scherrer size (nm) | 55.5 | 55.7 |
| Rocking FWHM (arcsec) | 795 | 800 |
| Tilt Δω (°) | 0.030 | 0.030 |

## Pole figure and Find pole

A pole figure shows the intensity of one reflection for every direction of the sample: the tilt χ is the distance from the centre, the rotation φ the angle around it. A **polar map** plot draws a sheet with φ, χ and intensity columns as a coloured disc. **Find pole** reports the strongest grid point and the intensity-weighted centre on the sphere (from the intensities above the centre threshold of the plot), and marks the maximum with a callout.

**When to use it:** To see the texture of a film or a sheet metal (which crystal directions point where), to find the tilt of an epitaxial layer or the in-plane orientation of a reflection before a φ scan.

### Example data

A pole figure measured on a grid of χ = 0–80° in steps of 5° and φ = 0–350° in steps of 10°: a background of 20 counts plus one pole `I = 1000·exp(−δ² / (2·(6°)²))` counts, δ the angle on the sphere to the direction χ = 30°, φ = 120°, with counting noise σ = √I. The dataset has 612 rows and is in `data/pole-figure.csv`.

### How to

1. Select the `Intensity` column (its X is φ, the χ column is the Y).
2. Plot it with the plot type **Polar map / pole figure**: the graph gets a polar layer with φ as the angle and χ as the radius.
3. Click the polar map plot and set **Pole figure › Centre threshold** to 50 % in the inspector, so the background does not pull the centre towards the middle.
4. Choose **Plot → Find pole**: the status line reports χ, φ and the intensity of the maximum and the weighted centre, and a callout marks the maximum (one undo step).

![Pole figure as a polar map (φ around, χ outwards): one pole at χ = 30°, φ = 120°, marked by Find pole.](fig/pole-figure.png)

### Results

**Find pole**

|  | χ (°) | φ (°) | Intensity (counts) |
|---|---:|---:|---:|
| Maximum | 30.0 | 120.0 | 1026 |
| Weighted centre (above 50 % of the maximum) | 30.16 | 120.09 | – |
| True pole | 30.0 | 120.0 | 1020 |

# Files and projects

Measurement files of many instruments open directly with File › Import; their header values become metadata of the sheet, which later steps read (for example the X-ray wavelength). A project can be checked for references that point nowhere and for settings that this version of Novaplot does not know.

## Import of Rigaku .ras and MATLAB .mat files

**Rigaku SmartLab `.ras`** files hold one or more scans; each becomes a sheet with the scan axis, `Intensity` and (when used) the attenuator, and the header values become metadata: target, the Kα1 and Kα2 wavelengths, the scan axis and range, the fixed axes. The diffraction tools read the wavelength from there. **MATLAB `.mat`** files (version 5 and 7.3) open with a variable picker: it lists every variable with its class and size, groups the vectors of equal length into one sheet each, and proposes the X column of each group: a vector named like `t`, `time` or `x`, or a time column made from a sample rate (`fs`) or an interval (`dt`) scalar. Scalars become metadata.

**When to use it:** Whenever your data comes from a Rigaku diffractometer or from MATLAB: no export to text is needed, and the metadata stays with the data.

### Example data

A Rigaku `.ras` file written from the example scan: an AlN (0002) reflection at 2θ = 34–38° in steps of 0.01° (Cu Kα1 doublet, FWHM 0.15°, background 20 counts, counting noise), and a MAT-file `logger.mat` with the variables `u` (voltage, 200 samples of `2·sin(2π · 1.5 Hz · t)` V), `i` (current, `0.1·cos(2π · 1.5 Hz · t)` A) and the scalar `fs` = 100 Hz. The dataset has 401 rows and is in `data/ras-mat-import.csv`.

### How to

1. Choose **File → Import data…** (`Cmd+I`) and pick the `.ras` file; it opens directly. The sheet's metadata holds the target and the wavelengths.
2. Import the `.mat` file the same way: the variable picker lists `u`, `i` and `fs`. Leave all chosen; the X of the group of 200 samples is proposed as *Time from fs (sample rate)*.
3. Press **Import**: one sheet with the time column and `u`, `i`, the scalar `fs` as metadata, and a graph of each file (one undo step per import).

![The imported RAS scan: 2θ against the intensity, the wavelengths are in the metadata.](fig/ras-mat-import.png)

![The imported MAT-file: u and i against the time column made from fs = 100 Hz.](fig/ras-mat-import-2.png)

### Results

**Metadata of the sheet imported from AlN_0002.ras**

| Key | Value |
|---|---|
| target | Cu |
| wavelength alpha1 | 1.540593 |
| wavelength alpha2 | 1.544414 |
| scan axis | TwoThetaOmega |
| scan start | 34.0000 |
| scan stop | 38.0000 |
| scan step | 0.0100 |

**Variable picker of logger.mat**

| Variable | Class | Size | Imported as |
|---|---|---:|---|
| u | double | 200 × 1 | Y of group n=200 |
| i | double | 200 × 1 | Y of group n=200 |
| fs | double | 1 × 1 | metadata |
| X of group n=200 |  | 200 | proposed: Time from fs (sample rate) |

**Imported sheets**

| Sheet | Columns | Rows |
|---|---|---:|
| AlN_0002 | TwoThetaOmega (deg), Intensity (counts) | 401 |
| logger | t (s), u, i | 200 |

## Project check

The project check lists every reference in a project that points to something that does not exist: plots of a missing sheet or column, error and label columns, tick-label table rows, column references in formulas, annotations bound to a missing layer, layer links, and duplicate sheet or column names. When a project was saved by a newer Novaplot with settings this version does not know, opening it shows a notice that names them (they would be lost on saving), and the check lists it first.

**When to use it:** Before sending a project to someone, after editing a project file by hand or by a script, or when a graph shows less than expected.

### Example data

A calibration of 21 points, `U(T) = 100 mV + 0.385 mV/°C · T` plus noise with σ = 0.1 mV, T = 0–100 °C. Its graph has a plot of the measured points and two broken plots: `Model` refers to column C, which does not exist, and `Run 2` to a sheet `Run 2` that was deleted. The project is also saved with a layer setting `glow` that only a newer Novaplot knows, and opened again. The dataset has 21 rows and is in `data/project-check.csv`.

> **Menu coming:** a **Check project** command in the menu. Today AI clients run the MCP tool `check_project`, which returns exactly this list, and opening a project with unknown settings shows the notice in the window.

![The calibration graph: only the measured points are drawn; the plots Model and Run 2 refer to data that does not exist.](fig/project-check.png)

### Results

**Check project**

| Where | Problem |
|---|---|
| Project file (on opening) | This project contains settings this Novaplot version does not know (saved by an unknown version): graphs[0].layers[0].glow. They will be lost if you save. Update Novaplot. |
| Calibration layer 1 plot 2 (Model) | y column 'C' of Calibration does not exist |
| Calibration layer 1 plot 3 (Run 2) | x sheet Run 2 does not exist |
| Calibration layer 1 plot 3 (Run 2) | y sheet Run 2 does not exist |

# Working with analyses and graphs

Each example opens the data and the worked result. Follow the steps to repeat the workflow in Novaplot.

## Fit workbench

The docked fit workbench shows the model, fitted curve, residuals and parameters alongside a table of trial fits. **Fit** adds a trial to the table. **Keep** writes the chosen trial to the project in one undo step.

**When to use it:** Compare plausible models on the same points, estimate a common parameter across scans, or fit a model to measured heights on an XY grid.

### Example data

Two peak scans share a centre at 0.5 mm and a Gaussian standard deviation of 0.7 mm. Their peak heights are 3 and 5 mV above baselines of 0.2 and 0.4 mV, with small alternating offsets of 0.02 and 0.03 mV. Columns D, E and F hold a 7 × 7 grid of the plane Z = 1 + 2X − 0.5Y. The dataset has 49 rows and is in `data/fit-workbench.csv`.

### How to

1. In **Peak scans**, select **Scan A** and choose **Analysis → Fit workbench…**. In **Single fit**, select **Gauss** in the model picker, then click **Fit**. Try **Lorentz** on the same data and with the same X range.
2. In **Fits**, select a row to inspect its parameters and residuals. Tick the rows to overlay their curves. Click **AIC** to sort and look for the lower score. **Duplicate** loads a row's settings for another trial.
3. Click **Keep** on the Gauss row to add its curve and the report and curve sheets. Select that fitted curve and choose **Analysis → Refit with other settings…** to reload its model, weights and X range. Try a narrower X range by turning off **Auto** under **X range**. Keeping the new trial adds another fit.
4. From the original **Scan A** curve, open the workbench again and choose **Global fit**. Select **Gauss**, check that **Scan A** and **Scan B** are the datasets, and tick **xc** under **Shared parameters**. Click **Fit**, inspect the preview, then click **Keep** for the report and both fitted curves.
5. Open the workbench on **Scan A** again. Choose **Surface z = f(x, y)**, pick **Plane**, and choose **F** as Z. The workbench uses the nearest X and Y columns to its left (D and E). If you imported the CSV, set the roles of D, E and F to X, Y and Z first. Click **Fit** to preview the fitted grid, then **Keep** to write the report, grid and residual sheets.

![Measured peaks and the fits kept from the workbench.](fig/fit-workbench.png)

### Results

**Trial fits on Scan A**

| Model | AIC | RMSE (mV) |
|---|---:|---:|
| Gauss | -373.43 | 0.0209 |
| Lorentz | -207.52 | 0.1134 |

**Global Gauss fit**

| Dataset | Shared xc (mm) |
|---|---:|
| Scan A | 0.500 |
| Scan B | 0.500 |

**Fitted plane evaluated at two grid corners**

| (X, Y) in mm | Z (mm) |
|---|---:|
| (0, 0) | 1.00 |
| (6, 6) | 10.00 |

## Analysis pane

The analysis pane shows the inputs, options and a live preview beside the document. Run the analysis to save its result. **Change parameters…** opens the recorded settings for a result so you can update it in place.

**When to use it:** Compare smoothing windows and update a derived column that a graph already uses.

### Example data

A sensor at integer seconds t reads 20 + 0.25t °C, with an alternating offset of +0.8 °C at even seconds and −0.8 °C at odd seconds. The dataset has 17 rows and is in `data/analysis-pane.csv`.

### How to

1. In **Noisy sensor trace**, select the **Sensor reading** curve and choose **Analysis → Smooth…**. Choose **Moving average** and set **Window (points)** to 3. The live preview updates as you edit the window.
2. Leave **Add result to this graph** checked and click **Smooth**. A result column appears next to the source column and a curve is added to the graph.
3. In the **SmoothTrace** workbook, select the smoothed column and choose **Analysis → Change parameters…**. The result you just created starts at window 3. The preloaded result starts at 7. Compare both settings in the preview, then click **Apply** with 7. The result keeps its column name and its curve updates.

![The original sensor trace and its seven-point moving average.](fig/analysis-pane.png)

### Results

**Values at 8 s**

| Reading | Temperature (°C) |
|---|---:|
| Source | 22.800 |
| Window 3 | 21.733 |
| Window 7 | 21.886 |

## Results panel

The results panel shows the last analysis's message, any warnings and its result tables. Open the full sheet for more room or copy a table as tab-separated text.

**When to use it:** Check the numbers after an analysis and paste them into a report or spreadsheet.

### Example data

At integer seconds t the voltage is 10 + 0.5t mV. The graph shows the interval from 2 to 6 s, so five readings contribute to the statistics. The dataset has 9 rows and is in `data/results-panel.csv`.

### How to

1. Select the curve in **Voltage interval** and choose **Statistics → Statistics of curve…**. Keep the shown X interval and click **Statistics** in the analysis pane. This populates the results panel and creates the next **DescStats** sheet in the workbook.
2. The panel opens when an analysis writes a table. Expand the statistics table if it is collapsed and compare N and Mean with the values below. The sheet link labelled **Open …** opens the full worksheet.
3. Click **Copy as table** to copy tab-separated headers and values. Use **View → Results** to hide or reopen the panel.

![Five plotted readings in the interval used by Statistics of curve.](fig/results-panel.png)

### Results

**Selected values from DescStats1**

| Statistic | Value |
|---|---:|
| N | 5.00000 |
| Mean | 12.0000 |
| SD | 0.790569 |

## Row filters

Row filters hide worksheet rows and exclude them from linked plots, fits and statistics. The sheet retains the data and original row numbers. If filters are active on several columns, a row must pass every filter.

**When to use it:** Restrict a plot or an analysis to a steady part of a run while keeping the full recording in the project.

### Example data

At integer seconds t the reading is 10 + 0.5t mV. Use the time column to restrict the analysis to seconds 2 through 6, including both endpoints. The dataset has 9 rows and is in `data/row-filters.csv`.

### How to

1. Open **FilterTrace**. The example starts with the range filter active. Use **Data → Clear all filters** to see all nine readings.
2. Select a cell in **Time** and choose **Data → Filter…**, or click the funnel in the Time column header. Choose **Range**, enter **Min** 2 and **Max** 6 and click **Apply**.
3. Check **Filtered: 5 of 9 rows** above the sheet. The first shown row still has row number 3. The linked **Filtered voltage** graph shows the five points. Use **Data → Clear all filters** or the clear-filter funnel beside the count to show every row and restore all nine points.

![The linked graph uses the five rows that pass the time filter.](fig/row-filters.png)

### Results

**Rows used by the linked graph**

| Time filter | Rows |
|---|---:|
| Range 2–6 s | 5 |
| Filters cleared | 9 |

## Graph styles

Styles transfer visual properties such as page dimensions, fonts and line widths to matching graph objects. Each graph keeps its own data and text. A style saved in the project can be reused across its graphs.

**When to use it:** Prepare several figures for a journal or give future graphs the same starting look.

### Example data

Two calibration series at integer input x use 1 + 2x and 2 + 1.5x mV. Each series has its own graph. The dataset has 7 rows and is in `data/graph-styles.csv`.

### How to

1. Activate **Calibration A** and choose **Format → Styles → Journal: single column**. Inspect the 89 mm page width. **Journal: double column** is available in the same menu for wider figures.
2. Choose **Format → Styles → Save style as…** and enter a project style name, such as **Paper figures**. Choose **Format → Styles → Apply style to all graphs…**, select your style and click **Apply to all**. Both calibration graphs have the same page width. Use a project with just the example if you want the command to style only these two graphs.
3. To start future graphs with the active graph's look, choose **Format → Styles → Save style as my default**. Choose **File → New → New graph** to check that its page is 89 mm wide. The preference persists across restarts. To restore the original starting look, choose **Format → Styles → Use the built-in style for new graphs**.

![Calibration A with the journal single-column page and type sizes.](fig/graph-styles.png)

### Results

**Page widths after applying the project style**

| Graph | Width (mm) |
|---|---:|
| Calibration A | 89 |
| Calibration B | 89 |

