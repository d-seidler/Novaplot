# Novaplot — Functional Layout

Every function has an ID (`AREA-nn`) and a priority.

- **M**: MVP (needed for v0.1, "I can make a publication figure from a CSV")
- **1**: needed for v1.0
- **2**: post-1.0 / power-user features

---

## 0. Application shell & UX

### 0.1 Main window layout

```
┌──────────────────────────────────────────────────────────────────────────────┐
│  ☰  Project ▾   ⌘K Search commands…                     ↶ ↷   ▶ Recalc  ◐   │  ← top bar
├────────────┬───────────────────────────────────────────────┬─────────────────┤
│ PROJECT    │  [Book1] [Graph1 ×] [Fit: Graph1 ×] [Layout1] │  INSPECTOR      │
│ ▾ Folder 1 │ ┌───────────────────────────────────────────┐ │  ─ Plot: Data A │
│   ▤ Book1  │ │                                           │ │  Style  Line ▾  │
│   ◫ Graph1 │ │            active document                │ │  Color  ■ auto  │
│   ƒ Fit 1  │ │      (worksheet / graph / layout /        │ │  Width  1.5 pt  │
│ ▾ Folder 2 │ │        matrix / notes / report)           │ │  Symbol ● 6 pt  │
│            │ │                                           │ │  ─ Axis: Bottom │
│────────────│ │                                           │ │  Scale  Linear ▾│
│ DATA PANEL │ └───────────────────────────────────────────┘ │  Range  auto    │
│ cols of    │  contextual toolbar (changes with selection)  │                 │
│ active book├───────────────────────────────────────────────┤  (live updates, │
│ (drag to   │  CONSOLE / SCRIPT / MESSAGES / DEPENDENCIES   │   searchable)   │
│  plot)     │                                               │                 │
└────────────┴───────────────────────────────────────────────┴─────────────────┘
```

All panels are dockable, can be torn off into separate windows (multi-monitor) and are saved per workspace.

| ID | Function | Prio |
|---|---|---|
| UX-01 | Dockable, tabbed multi-document workspace | M |
| UX-02 | Project explorer: folders, drag & drop, rename, search, filter by type | M |
| UX-03 | **Inspector panel**: context-sensitive properties of the current selection, live preview, search field | M |
| UX-04 | **Command palette** (Ctrl/⌘+K): fuzzy search for every command, setting and object | M |
| UX-05 | Global undo/redo across all documents, with a history panel | M |
| UX-06 | Light/dark/high-contrast theme, HiDPI, UI scaling | M |
| UX-07 | Contextual toolbar that changes with the selection (graph / column / axis / text) | 1 |
| UX-08 | Keyboard-first operation, remappable shortcuts | 1 |
| UX-09 | Drag and drop everywhere: files → window/project, columns → graph/axis/layer, workbook → graph, plot → other layer/graph, reorder columns, legend entries and project items, cell ranges | M |
| UX-10 | Smart suggestions ("this looks like a time series", "fit a Gaussian to this peak?") | 2 |
| UX-11 | Start screen: recent projects, templates, sample data, interactive tutorials | 1 |
| UX-12 | Localization (EN, DE first) and accessibility (screen reader labels, keyboard focus) | 1 |
| UX-13 | Crash recovery and autosave | M |
| UX-14 | Preferences with search, per-project overrides | 1 |
| UX-15 | Mini toolbars at the selection (common style changes in one click) | 1 |
| UX-16 | Analysis advisor: suggests a test or fit from data shape and question | 2 |
| UX-17 | Domain modes, e.g. structured life-science tables (XY, column, grouped, contingency, survival) | 2 |
| UX-18 | **Context menus** (right-click) on every object: graph parts, plots, axes, legend, texts, page, worksheet cells, rows, column headers, project items, document tabs | M |

---

## 1. Project & documents

| ID | Function | Prio |
|---|---|---|
| PRJ-01 | Project file `.novaplot` (single file, versioned, compressed, git-friendly export option) | M |
| PRJ-02 | Document types: Workbook, Matrix book, Graph, Layout page, Notes (Markdown), Report | M (Matrix/Layout: 1) |
| PRJ-03 | Folders, tags, document search | M |
| PRJ-04 | **Dependency graph view**: shows how data → operations → plots are connected | 1 |
| PRJ-05 | Embedded or linked external data files (reload on change) | 1 |
| PRJ-06 | Templates: workbook, graph, analysis, and full project templates | 1 |
| PRJ-07 | Import `.opj`/`.opju` project files as a migration aid, best effort | 2 |
| PRJ-08 | Project diff/merge (text-based project format) | 2 |
| PRJ-09 | Find in project and across project files (names, metadata, notes, labels, cells) | 1 |
| PRJ-10 | Project password, audit log, 21 CFR Part 11 support | 2 |
| PRJ-11 | Attachments and comments on documents | 2 |

---

## 2. Data: worksheets & matrices

### 2.1 Workbooks / worksheets

| ID | Function | Prio |
|---|---|---|
| DAT-01 | Virtualized spreadsheet grid (10⁷ rows smooth scrolling) | M |
| DAT-02 | Column types: f64, i64, text, datetime, duration, categorical, complex | M (complex: 1) |
| DAT-03 | Column roles: X, Y, Z, xErr, yErr, Label, Ignore, grouping | M |
| DAT-04 | Column metadata: long name, units (with dimensional checking), comments, user parameters | M (unit checking: 1) |
| DAT-05 | Sparklines and mini statistics in column header | 1 |
| DAT-06 | Missing values (NaN / masked), cell masking that excludes points from analysis | M |
| DAT-07 | **Column formulas** (Set Column Values) using the expression language, auto-updating | M |
| DAT-08 | Fill: row numbers, uniform/normal random, linear sequences, date ranges | M |
| DAT-09 | Sort, filter (non-destructive view filters), find/replace | M |
| DAT-10 | Stack/unstack, transpose, pivot, split/join workbooks, merge on key | 1 |
| DAT-11 | Normalize, reduce rows, remove duplicates, data cleaning | 1 |
| DAT-12 | Multiple sheets per book, cross-sheet references in formulas | M |
| DAT-13 | Copy/paste interoperability with Excel/LibreOffice (TSV + HTML) | M |
| DAT-14 | Conditional formatting, cell styles | 2 |
| DAT-15 | Embedded graphs/images in cells | 2 |
| DAT-16 | Cell formulas (per cell, Excel-like references, named ranges, auto-update) | 1 |
| DAT-17 | Fill by example (Flash Fill) and formula suggestion from examples (Smart Formula) | 2 |
| DAT-18 | Mirror columns and sheets: reference data elsewhere without copying | 2 |
| DAT-19 | Data slicer: filter graphs by metadata/categories without touching the data | 2 |
| DAT-20 | Freeze panes, cell comments, sheet protection | 2 |

### 2.2 Matrices

| ID | Function | Prio |
|---|---|---|
| MAT-01 | Matrix sheets with X/Y mapping (coordinates of rows/columns) | 1 |
| MAT-02 | Multiple matrix objects per sheet (e.g. image stacks) | 1 |
| MAT-03 | Convert: worksheet XYZ ↔ matrix (gridding: regular, Delaunay, kriging, thin plate spline) | 1 |
| MAT-04 | Matrix operations: transpose, rotate, flip, shrink/expand, set values with formula | 1 |
| MAT-05 | Image as matrix (load PNG/TIFF, grayscale/RGB channels) | 2 |
| MAT-06 | Matrix linear algebra and statistics (inverse, determinant, eigen, per-matrix stats) | 2 |

---

## 3. Import & export

| ID | Function | Prio |
|---|---|---|
| IO-01 | **Import wizard** with live preview: delimiter/encoding/header detection, skip rows, column type inference | M |
| IO-02 | CSV / TSV / generic delimited text, fixed width | M |
| IO-03 | Excel .xlsx/.xls/.ods (read), .xlsx (write) | M |
| IO-04 | Apache Parquet, Arrow IPC, JSON, NDJSON | 1 |
| IO-05 | HDF5, NetCDF, MATLAB .mat | 1 |
| IO-06 | Instrument formats via a plugin interface (SPC, JCAMP-DX, WAV, TDMS, …) | 2 |
| IO-07 | Multi-file import (glob, folder), each file → sheet or stacked | 1 |
| IO-08 | Saved import filters, re-import on file change | 1 |
| IO-09 | SQL databases (SQLite, PostgreSQL) | 2 |
| IO-10 | **Graph digitizer**: extract data from an image of a plot | 2 |
| IO-11 | Export data: CSV, XLSX, Parquet | M |
| IO-12 | Excel round trip keeping formulas and formatting | 2 |
| IO-13 | Live data connectors (web, JSON, HTML, cloud) with periodic refresh | 2 |
| IO-14 | Oscilloscope and DAQ binaries: R&S, Tektronix (.wfm/.isf), LeCroy (.trc), Keysight, TDMS, MDF4, WAV | 1 |
| IO-15 | Spectroscopy, chromatography and lab formats: SPC, JCAMP-DX, mzML, NMR, ChemStation, XRDML, RAS, FCS, ABF | 2 |
| IO-16 | Statistics formats: SPSS .sav, SAS, Minitab, GraphPad Prism .pzfx | 2 |
| IO-17 | Tables from PDF files | 2 |
| IO-18 | Image stacks, GeoTIFF, shapefiles, NetCDF slicing | 2 |

---

## 4. Plotting

### 4.1 Plot creation

| ID | Function | Prio |
|---|---|---|
| PLT-01 | Select columns → choose plot type from a gallery with **live thumbnails** of the actual data | M |
| PLT-02 | Drag columns onto a graph to add plots; drag onto axis to set X | M |
| PLT-03 | Plot setup panel: assign columns to X/Y/Z/error/label/color/size roles, grouping | M |
| PLT-04 | Group by categorical column → automatic series with color/symbol increment | 1 |
| PLT-05 | Graph templates and **stylesheets** (CSS-like, cascading: theme → template → graph → plot) | 1 |
| PLT-06 | Journal presets (figure width, fonts, line widths: Nature, Science, ACS, IEEE, APS, …) | 1 |
| PLT-07 | Batch plotting: the same graph for many sheets, files or groups | 1 |
| PLT-08 | Browser graph: flip through columns/sheets in one graph | 2 |

### 4.2 Plot types

| Category | Types | Prio |
|---|---|---|
| Basic 2D | Line, scatter, line+symbol, step, spline, drop lines, area, fill between | M |
| Bar | Column, bar, stacked, 100 % stacked, grouped, floating | M |
| Error | X/Y error bars (symmetric, asymmetric), error bands | M |
| Statistical | Histogram (+ distribution curve), box, violin, strip/jitter, QQ, probability, ECDF, scatter matrix, 2D histogram, KDE | 1 |
| Multi-axis | Double-Y, multi-Y (stacked axes), broken axis, inset, panel grids (stacked, 2×2, …), shared axes | 1 |
| Contour & image | Contour (lines/filled), heatmap, image plot, vector field (XYAM/XYXY), streamlines | 1 |
| Specialty 2D | Polar, ternary, Smith chart, pie/donut, radar, waterfall (offset curves), wind rose, polar map / pole figure (stereographic, equal-area), bubble, color-mapped scatter | 1 (polar, ternary, waterfall, bubble), 2 (rest) |
| Financial | Candlestick, OHLC | 2 |
| 3D | Surface, wireframe, 3D scatter, 3D bar, 3D line/trajectory, isosurface, colormap on surface | 1 (surface, scatter), 2 (rest) |
| Extended charts | Lollipop, bridge (waterfall) chart, bullet, gauge, population pyramid, stock-style ranges | 2 |
| Extended statistical | Pareto, control charts, Bland–Altman, forest, before–after, means plot, raincloud, ridgeline, marginal histograms, 2D KDE | 2 |
| Categorical & flow | Sankey/alluvial, chord, network, treemap, sunburst, circular packing, Venn, parallel coordinates | 2 |
| Domain plots | Piper/Durov/stiff, Manhattan, volcano, heatmap with dendrogram, Taylor, chromaticity, Nyquist, XRD | 2 |
| Maps | Image/GeoTIFF backgrounds, shapefiles, bubble/pie maps | 2 |
| 3D extended | Wall, ribbon, 3D waterfall, tetrahedral, 3D vector, stacked heatmaps | 2 |

### 4.3 Graph objects & formatting

| ID | Function | Prio |
|---|---|---|
| GFX-01 | Hierarchy: Page → Layers → Plots / Axes / Legend / Annotations | M |
| GFX-02 | Axes: linear, log10, ln, log2, reciprocal, probability, date/time, categorical; reverse; per-axis range; auto-range with rules | M (advanced scales: 1) |
| GFX-03 | Ticks: major/minor, custom positions, tick label formats (scientific, engineering, SI prefix, custom), rotated labels | M |
| GFX-04 | Grid lines, axis breaks, axis offsets, reference lines/bands | 1 |
| GFX-05 | Legend: auto-generated, editable, drag to position, multi-column | M |
| GFX-06 | Rich text: sub/superscript, Greek, math (LaTeX subset), units, links to column metadata (`%(1,@LU)` style but readable: `{col.unit}`) | M (LaTeX: 1) |
| GFX-07 | Annotations: text, arrows, lines, shapes, images, data labels | M |
| GFX-08 | Color maps (perceptual: viridis, cividis, …, custom, discrete), color bars | 1 |
| GFX-09 | Direct manipulation: click any element to select, drag to move/resize, double-click to edit text, scroll on axis to zoom it | M |
| GFX-10 | Layer alignment, snapping, guides, consistent spacing tools | 1 |
| GFX-11 | Copy format / paste format between plots, graphs, axes | 1 |
| GFX-12 | Linked graphs: shared axes across graphs, synchronized zoom | 1 |
| GFX-13 | Modifier columns: color, size, shape, width taken from columns (3–5-dimensional plots) | 1 |
| GFX-14 | Data labels, drop lines, skip points, offsets, error bands | 1 |
| GFX-15 | Advanced scales: custom formula, symmetric log, probability, discrete; tick-label tables; isometric | 1 |
| GFX-16 | Annotations: shapes, images, tables, embedded worksheets, date stamps, slope annotation | 1 |
| GFX-17 | Merge/extract graphs, link layers, zoomed insets | 1 |

### 4.4 Interaction

| ID | Function | Prio |
|---|---|---|
| INT-01 | Pan, zoom (box, wheel, per-axis), reset, zoom history | M |
| INT-02 | Data cursor / reader with snapping to points, crosshair, read-out panel | M |
| INT-03 | Region of interest (ROI) selection → drives gadgets and analysis | 1 |
| INT-04 | Brush/select points on graph ↔ highlight rows in worksheet (linked selection) | 1 |
| INT-05 | Mask points on graph (exclude from fits) | 1 |
| INT-06 | **Gadgets**: live statistics, quick fit, integration, FFT, peak finder on ROI | 1 |
| INT-07 | Level-of-detail rendering for very large datasets (min/max decimation) | M |
| INT-08 | Vertical cursor across graphs, screen reader, data highlighter, point tooltips | 1 |
| INT-09 | Classify points by drawing on the graph | 2 |

### 4.5 Layout pages & figure export

| ID | Function | Prio |
|---|---|---|
| LAY-01 | Layout page: arrange graphs, tables, text and images on a physical page (mm/in/pt) | 1 |
| LAY-02 | Multi-panel figure builder with automatic labels (a, b, c…) | 1 |
| EXP-01 | Export PNG/JPEG/TIFF with DPI, transparent background | M |
| EXP-02 | Export SVG, PDF (vector, embedded fonts) | M |
| EXP-03 | Export EPS, EMF (Windows Office) | 1 |
| EXP-04 | Batch export of all/selected graphs | 1 |
| EXP-05 | Copy graph to clipboard (PNG + SVG/PDF where the OS supports it) | M |
| EXP-06 | Animation / video export (parameter sweep, frames) | 2 |
| EXP-07 | Send graphs to PowerPoint/Word, copy tables as HTML | 1 |
| EXP-08 | Publishing resize: set figure width, scale or keep element sizes, trim margins | 1 |
| EXP-09 | Slide show of graphs | 2 |

---

## 5. Analysis

All analysis operations share these properties:

- They run **non-destructively**. Output goes to new columns, sheets or report documents.
- They are **nodes in the dependency graph**, set to auto or manual recalculation.
- Their parameters are edited in the inspector with a **live preview** on the graph before you commit.
- They are recorded as commands, so they can be reused as analysis templates and in batch runs.

### 5.1 Mathematics

| ID | Function | Prio |
|---|---|---|
| MTH-01 | Arithmetic between columns/datasets (with interpolation onto common X) | M |
| MTH-02 | Differentiate (finite differences, Savitzky-Golay derivative) | M |
| MTH-03 | Integrate (trapezoid, Simpson; area, cumulative) | M |
| MTH-04 | Interpolate / extrapolate (linear, cubic spline, Akima, PCHIP, B-spline) | 1 |
| MTH-05 | 2D/3D interpolation, gridding | 1 |
| MTH-06 | Average multiple curves, subtract reference/baseline | 1 |
| MTH-07 | Normalize (max, area, range, z-score) | M |
| MTH-08 | Polygon area, surface area, 2D volume integration | 1 |
| MTH-09 | Trace interpolation, Y at given X, Z at given X/Y | 1 |
| MTH-10 | Equation solver, optimizer, propagation of error | 2 |
| MTH-11 | Geometry helpers: tangent, curvature radius, level crossing, intersections | 2 |

### 5.2 Curve fitting

| ID | Function | Prio |
|---|---|---|
| FIT-01 | Linear regression (with/without intercept, weighting, ANOVA table) | M |
| FIT-02 | Polynomial regression | M |
| FIT-03 | **Nonlinear least squares** (Levenberg–Marquardt, trust-region), weights, bounds, fixed params | M |
| FIT-04 | Built-in function library (~200: Gaussian, Lorentz, Voigt, exponential decays, power, logistic, Hill, Boltzmann, sine, peak functions, …) with auto initial parameter guess | M (core 30), 1 (all) |
| FIT-05 | User-defined fit functions (expression or script), with analytic or automatic derivatives | 1 |
| FIT-06 | Global fit with shared parameters across datasets | 1 |
| FIT-07 | Implicit fit, orthogonal distance regression (errors in X), multiple-variable fit | 2 |
| FIT-08 | Fit outputs: parameters ± errors, χ², R², adj. R², AIC/BIC, covariance/correlation matrix, residuals, confidence and prediction bands | M |
| FIT-09 | Fit comparison (F-test, AIC), compare datasets | 1 |
| FIT-10 | Surface fit (z = f(x, y)) | 1 |
| FIT-11 | Interactive fit: drag the curve and parameters update; see the result while you edit | 1 |
| FIT-12 | Multiple linear regression, partial leverage plots, confidence ellipse | 1 |
| FIT-13 | Linear fit with X and Y errors (York/Deming) | 1 |
| FIT-14 | Replica/concatenated fits, sequential and piecewise fits | 2 |
| FIT-15 | Fit ODE models, quantile regression, neural-network regression | 2 |
| FIT-16 | Find a fitting function and rank models across the library | 2 |
| FIT-17 | Domain presets: dose–response, enzyme kinetics, adsorption isotherms | 2 |

### 5.3 Peaks & baselines

| ID | Function | Prio |
|---|---|---|
| PK-01 | Baseline creation (anchor points, asymmetric least squares, polynomial, rubber band) and subtraction | 1 |
| PK-02 | Peak finding (local max, prominence, width, CWT) | 1 |
| PK-03 | Peak integration (area, centroid, FWHM) | 1 |
| PK-04 | Multi-peak fitting with peak deconvolution, interactive peak add/remove | 1 |
| PK-05 | Batch peak analysis with summary table | 1 |
| PK-06 | Peak deconvolution, global peak fit, align peaks, tangential/XPS baselines | 2 |
| PK-07 | 2D peak analysis, X-ray diffraction analysis | 2 |

PK-07 status: the XRD numerics exist in `novaplot_analysis::xrd` (Bragg/d/q conversion and
lattice parameters, anode wavelengths and reading them from XRDML/RAS metadata, Rachinger
Kα2 stripping, Scherrer, instrument-breadth correction, Caglioti, Williamson–Hall and
size–strain plot, rocking-curve metrics and dislocation densities, reference line lists and
phase identification by 2θ, peak-table rows). They are operations of the common interface
(`novaplot_session::operations::DiffractionOp`, menu Analysis › Diffraction, MCP
`list_operations` / `run_operation`), each recorded and re-run in auto mode: `xrd.peak_table`
(find or pseudo-Voigt fit per peak, optional Kα2 stripping and 2θ windows, one row per scan
and peak with 2θ, FWHM, integral breadth, area, height, η, d and the nearest reference line),
`xrd.strip_ka2`, `xrd.size_strain` (Scherrer with Caglioti or standard instrument correction,
Williamson–Hall and size–strain plot), `xrd.lattice` (c and a from a (000l) series, an (hkl)
list or columns, strain against AlN, GaN or custom values), `xrd.rocking` (FWHM in ° and
arcsec, tilt, screw or edge dislocation density), `xrd.reference_lines` (stick plot of a line
list or powder pattern calculated from a CIF structure at the scan's wavelength) and `xrd.series` (one row of figures of merit per sample). The
wavelength option is `auto` (file metadata), an anode or a number; result sheets carry it, so
re-running a peak table with another wavelength updates the steps that read it. A horizontal
axis shows d (Å) or q (Å⁻¹) of a 2θ axis (`Axis::show_as`, command "Add d-spacing top
axis"), with ticks on round values that follow zoom and pan. Not yet: 2D peak analysis.

### 5.4 Signal processing

| ID | Function | Prio |
|---|---|---|
| SIG-01 | Smoothing: moving average, Savitzky-Golay, LOWESS, Gaussian, median | M |
| SIG-02 | FFT / IFFT, power spectrum, windowing, phase | 1 |
| SIG-03 | Digital filters: FFT filter, IIR/FIR (Butterworth, Chebyshev, …), band pass/stop | 1 |
| SIG-04 | Convolution, deconvolution, correlation (auto/cross), coherence | 1 |
| SIG-05 | Hilbert transform, envelope, wavelet transform, STFT/spectrogram | 2 |
| SIG-06 | Resampling, decimation, rise time, pulse analysis | 2 |
| SIG-07 | Power spectral density, signal-to-noise ratio, zoom FFT | 1 |
| SIG-08 | Advanced: empirical mode decomposition, ICA, dynamic time warping, rainflow counting, Fourier self-deconvolution, 2D FFT/correlation | 2 |
| SIG-09 | Signal generator (noise, functions) | 2 |

### 5.5 Statistics

| ID | Function | Prio |
|---|---|---|
| STA-01 | Descriptive statistics on columns/rows/groups (mean, SD, SE, quantiles, skewness, kurtosis…) | M |
| STA-02 | Frequency counts, histograms with binning rules, distribution fitting | 1 |
| STA-03 | Hypothesis tests: t-tests (one, two, paired), z-test, F-test, χ² | 1 |
| STA-04 | ANOVA: one-way, two-way, repeated measures, post-hoc tests (Tukey, Bonferroni, …) | 1 |
| STA-05 | Nonparametric: Mann-Whitney, Wilcoxon, Kruskal-Wallis, Friedman | 1 |
| STA-06 | Normality tests: Shapiro-Wilk, Kolmogorov-Smirnov, Anderson-Darling | 1 |
| STA-07 | Correlation (Pearson, Spearman, Kendall), covariance matrices | 1 |
| STA-08 | Multivariate: PCA, clustering (k-means, hierarchical), discriminant analysis | 2 |
| STA-09 | Survival analysis, ROC curves, power and sample size | 2 |
| STA-10 | Outlier tests (Grubbs, Dixon Q), discrete frequency, cross tabulation, χ² contingency | 1 |
| STA-11 | Tests for variance, proportion, Poisson rate; Welch, three-way and repeated-measures ANOVA, MANOVA | 1 |
| STA-12 | Regression family: logistic, Poisson, probit, GLM, mixed models (LMM/GLMM), GAM | 2 |
| STA-13 | Machine learning: decision tree, random forest, SVM, Gaussian mixtures, PLS(-DA), factor analysis, CCA, MDS | 2 |
| STA-14 | Quality: control charts (SPC), Gage R&R, acceptance sampling, tolerance intervals, stability study, DOE | 2 |
| STA-15 | Time series: ARIMA, change points, Mann–Kendall, Hurst exponent | 2 |
| STA-16 | Resampling and effect sizes: bootstrap, random sampling, effect size for ANOVA | 2 |

### 5.6 Reports

| ID | Function | Prio |
|---|---|---|
| REP-01 | Structured report document per analysis (tables, embedded graphs, notes), live-updating | M |
| REP-02 | Export report to Markdown/HTML/PDF | 1 |
| REP-03 | Notes documents (Markdown) with links to live results | 1 |
| REP-04 | Automated/periodic reports | 2 |

---

## 6. Automation & extensibility

| ID | Function | Prio |
|---|---|---|
| AUT-01 | **Expression language** for column formulas, fit functions and labels (vectorized, unit-aware) | M |
| AUT-02 | Command log: every action is a serializable command, shown in a history panel | M |
| AUT-03 | Macro recorder: turn a command history into a reusable macro | 1 |
| AUT-04 | Embedded scripting (Rhai) with full API access to project, data, graphs and analysis | 1 |
| AUT-05 | **Batch processing**: apply an analysis template to N files/datasets and get a summary table | 1 |
| AUT-06 | Headless CLI: `novaplot render project.novaplot --graph Fig1 -o fig1.pdf`, `novaplot run script.rhai` | 1 |
| AUT-07 | Plugin system (WASM plugins, sandboxed): importers, plot types, analysis, panels | 2 |
| AUT-08 | Optional Python bridge (feature flag, not in the default pure-Rust build) | 2 |
| AUT-09 | Jupyter / external control API (local socket/JSON-RPC) | 2 |
| AUT-10 | **AI access via MCP**: every command, object, property, workbook and screenshot (done in 0.0.1) | M |
| AUT-11 | Custom buttons and toolbars bound to scripts | 2 |
| AUT-12 | Bridges to R, MATLAB, Mathematica, LabVIEW | 2 |
| AUT-13 | Distributed batch processing | 2 |

---

## 7. Imaging, GIS and domain packs

| ID | Function | Prio |
|---|---|---|
| IMG-01 | Image processing: object counting, line/area profiles, image stacks, LSM/NIfTI import | 2 |
| GIS-01 | NetCDF/GeoTIFF analysis: ROI statistics, time extraction, resampling | 2 |
