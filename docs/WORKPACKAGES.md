# Novaplot — Work packages

Function IDs refer to [FUNCTIONS.md](FUNCTIONS.md). Phases follow [ROADMAP.md](ROADMAP.md).

## Conventions

- **Owner:** `core` = done by the main developer (basis: data model, session, GUI, integration).
  `agent` = delegated to a CLI agent in its own worktree (one crate, clear interface, tests as
  acceptance criteria). `core+agent` = the core part (model, GUI, session) first, then the agent part.
- **Size:** S = one module, ≤ ~300 lines. M = one crate area, ≤ ~800 lines. L tasks are split.
- **Cost (agents, measured over 3 waves on Opus 5.5):** S ≈ $1.5 ≈ 3 % of the 5-hour window,
  M ≈ $2.2 ≈ 4.5 %. With a 25 % reserve, one 5-hour window fits about 10–12 M tasks.
- **Rules:** a package lists its dependencies. Parallel packages in one wave never touch the same
  crate. Every analysis package ships reference tests (NIST StRD, R or SciPy fixtures).
- Packages are numbered by phase: `WP-1xx` = Phase 1, `WP-2xx` = Phase 2, …

---

## Phase 1 — MVP (v0.1)

Goal: CSV/Excel → editable worksheet → publication figure → PDF, with basic fitting.

| WP | Package | IDs | Owner | Size | Depends on |
|---|---|---|---|---|---|
| WP-101 | **GUI on the new scene renderer**: graph view draws `build_scene` output, hit testing via scene ids, pan/zoom via `LayerGeometry` | Phase 0 render spike, GFX-06 | core | M | — |
| WP-102 | **Export dialog**: PNG (DPI, transparent), SVG, PDF; copy graph to clipboard | EXP-01, EXP-02, EXP-05 | core | S | WP-101 |
| WP-103a | **Worksheet interaction I — selection and editing**: select cells, ranges (Shift), several ranges (Ctrl/⌘), whole columns/rows via headers, select all; keyboard navigation (arrows, Tab, Enter, Home/End, Page Up/Down, Ctrl/⌘+arrows to data edges); edit in place (start typing, F2 or double-click, Enter/Tab commit, Esc cancel), parsing by column type with clear errors; Delete clears; each edit is one undo step and recalculates dependent formulas; formula cells are read-only with a hint to edit the formula; editable header rows (short name, long name, units, comments, formula) | DAT-01 | core | M | — |
| WP-103b | **Worksheet interaction II — clipboard and structure**: copy/cut/paste ranges with Excel, LibreOffice Calc, Google Sheets and other spreadsheet and plotting programs (TSV + HTML, decimal comma, dates), paste that grows the sheet, paste as new columns; insert/delete rows and columns, move columns; column widths; append rows by typing below the last row | DAT-01, DAT-13 | core | M | WP-103a, WP-125 |
| WP-103c | **Worksheet interaction III — feedback**: live statistics of the selection in the status bar (count, sum, mean, SD, min, max), mask/unmask cells and rows, find/replace, go to row, highlight of cells used by the selected plot | DAT-01, DAT-06, DAT-09 | core | S | WP-103a |
| WP-123 | **Context menus everywhere** (right-click and two-finger click): graph canvas parts (format in inspector, copy/paste format, delete/hide, change plot type, move plot to layer, add plot/text/legend/grid, rescale, export), axes (scale, range, ticks, title), plots, legend, texts, page; worksheet cells, rows, column headers (set values, role X/Y/…, insert/delete, sort, plot as …, statistics); project panel items (open, rename, duplicate, delete, new folder, export); document tabs (close, duplicate, split). Entries come from the command registry (a context field per command), so menus, palette, shortcuts, help and MCP stay consistent | UX-18 | core | M | WP-103a for cell menus |
| WP-124 | **Drag and drop**: columns from the worksheet header onto a graph (new plot), onto an axis (set X), onto a layer; workbook from the project panel onto a graph (plot all Y); plots between layers and graphs; reorder columns, legend entries, layers and project items; drag a cell range to move or (with Alt/Option) copy it; drop files onto the project panel or a workbook (append data). Drop targets highlight while dragging; every drop is one undo step | UX-09 | core | M | WP-101, WP-103a |
| WP-104 | Column fill and generators: row numbers, sequences, random (uniform/normal), date ranges | DAT-08 | agent (novaplot-data) | S | — |
| WP-105 | Sort, non-destructive filters, find/replace (data layer) | DAT-09 | agent (novaplot-data) | M | — |
| WP-106 | Multiple sheets per workbook (model, formulas `Sheet!col`, project file v2 migration) | DAT-12 | core | S | — |
| WP-107 | Excel/ODS import (calamine), CSV/XLSX export | IO-03, IO-11 | agent (novaplot-io) | M | — |
| WP-108 | Import wizard with live preview (options model in novaplot-io, dialog in GUI) | IO-01 | core+agent | S+S | — |
| WP-109 | Error bars and bands, stacked/grouped/floating bars, drop lines, data labels in the scene builder | 4.2 Bar/Error, GFX-14 | agent (novaplot-plot) | M | WP-101 merged |
| WP-110 | Plot setup panel: assign columns to X/Y/error/label roles, plot gallery with live thumbnails | PLT-01…03 | core | M | WP-101 |
| WP-111 | **Nonlinear fitting engine**: Levenberg–Marquardt + trust region, bounds, weights, fixed params, covariance; NIST StRD (all difficulties) | FIT-03 | agent (novaplot-analysis) | M | — |
| WP-112 | Linear and polynomial regression with ANOVA table, NIST Norris/Longley | FIT-01, FIT-02 | agent (novaplot-analysis) | S | — |
| WP-113 | Core fit function library (30 functions) with automatic initial guesses | FIT-04 (core) | agent (novaplot-analysis) | M | WP-111 |
| WP-114 | Fit UI and report document: parameters ± errors, χ², R², AIC/BIC, residuals, confidence/prediction bands; fit curve as live dependency node; MCP tool | FIT-08, REP-01 | core | M | WP-111 |
| WP-115 | Descriptive statistics on columns/rows/groups with R fixtures | STA-01 | agent (novaplot-analysis) | S | — |
| WP-116 | Smoothing (moving average, Savitzky–Golay, LOWESS, Gaussian, median) | SIG-01 | agent (novaplot-analysis) | S | — |
| WP-117 | Column math with interpolation onto common X, differentiate, integrate, normalize | MTH-01, 02, 03, 07 | agent (novaplot-analysis) | S | — |
| WP-118 | Analysis menu and dialogs for WP-115…117 (session ops, MCP, help) | — | core | S | WP-115…117 |
| WP-119 | Autosave and crash recovery, recent files | UX-13 | core | S | — |
| WP-120 | Data reader / cursor with snapping and read-out | INT-02 | core | S | WP-101 |
| WP-121 | Command history panel (visible command log) | AUT-02, UX-05 | core | S | — |
| WP-125 | Clipboard formats: parse and write TSV and HTML tables from Excel, LibreOffice Calc, Google Sheets and other spreadsheet and plotting programs (decimal comma, thousands separators, dates, empty cells, quoted line breaks) | DAT-13 | agent (novaplot-io) | S | — |
| WP-122 | Oscilloscope binaries: Tektronix .isf/.wfm, LeCroy .trc, R&S .bin, Keysight .bin (needs sample files from the lab) | IO-14 | agent (novaplot-io) | M | sample files |

**Agent effort:** 6 M + 7 S ≈ 48 % of a 5-hour window, in 3–4 waves. **Core effort:** 15 packages.

**Order of the core packages** (user feedback from testing 0.0.1, 2026-10-24: no right-click
menus, no drag and drop, no proper interaction with worksheet data): WP-103a → WP-123 →
WP-103b → WP-101 → WP-124 → WP-103c, then the rest of Phase 1.

---

## Phase 2 — Plotting breadth

| WP | Package | IDs | Owner | Size | Depends on |
|---|---|---|---|---|---|
| WP-201 | Multi-layer model: double-Y, multi-Y, stacked panels, insets, linked axes | GFX-10, GFX-12, GFX-17 | core | M | WP-101 |
| WP-202 | Multi-layer layout and drawing in the scene builder | GFX-10 | agent (novaplot-plot) | M | WP-201 |
| WP-203 | Axis scales (ln, log2, reciprocal, probability, symlog, custom formula, date/time, categorical), axis breaks, reference lines/bands, tick-label tables | GFX-02, GFX-04, GFX-15 | agent (novaplot-plot) | M | — |
| WP-204 | Statistical plots: histogram (+ fit curve), box, violin, strip/jitter, QQ, ECDF | 4.2 Statistical | agent (novaplot-plot) | M | WP-115 |
| WP-205 | Grouping by category with automatic style increments | PLT-04 | core | S | — |
| WP-206 | Color maps (perceptual, custom, discrete), color bars, modifier columns (color/size/shape from data), bubble and color-mapped scatter | GFX-08, GFX-13 | agent (novaplot-plot) | M | — |
| WP-207 | Stylesheets, graph templates, journal presets, project templates | PLT-05, PLT-06, PRJ-06 | core | M | — |
| WP-208 | Polar, ternary, waterfall (offset curves), radar | 4.2 Specialty | agent (novaplot-plot) | M | WP-203 |
| WP-209 | LaTeX-subset math layout | GFX-06 | agent (novaplot-text) | M | — |
| WP-210 | Layout pages, multi-panel figure builder with panel labels, merge/extract graphs | LAY-01, LAY-02, GFX-17 | core | M | WP-201 |
| WP-211 | EPS and EMF writers, batch export, publishing resize | EXP-03, EXP-04, EXP-08 | agent (novaplot-render) | M | — |
| WP-212 | Send to PowerPoint/Word (.pptx/.docx writer), HTML table copy | EXP-07 | agent (novaplot-io) | S | — |
| WP-213 | Annotations: arrows, lines, shapes, images, tables, date stamps | GFX-07, GFX-16 | core+agent | S+S | WP-101 |
| WP-214 | Contextual toolbar, mini toolbars, start screen with templates | UX-07, UX-11, UX-15 | core | M | WP-207 |
| WP-215 | Visual regression gallery: 50 reference figures, perceptual diff in CI | Phase 2 exit | agent (tests) | M | WP-202…209 |
| WP-216 | Batch plotting: same graph for many sheets/files/groups | PLT-07 | core | S | WP-207 |

**Agent effort:** 8 M + 2 S ≈ 42 %. **Core effort:** 7 packages.

---

## Phase 3 — Analysis core

| WP | Package | IDs | Owner | Size | Depends on |
|---|---|---|---|---|---|
| WP-301 | Global fit with shared parameters, replica fits | FIT-06, FIT-14 (part) | agent (novaplot-analysis) | M | WP-111 |
| WP-302 | Fit comparison and model ranking (F-test, AIC, BIC), compare datasets | FIT-09, FIT-16 (part) | agent (novaplot-analysis) | S | WP-111 |
| WP-303 | ODR / fits with X errors, York/Deming linear fit, implicit fits | FIT-07, FIT-13 | agent (novaplot-analysis) | M | WP-111 |
| WP-304 | Multiple linear regression, partial leverage, confidence ellipse | FIT-12 | agent (novaplot-analysis) | S | WP-112 |
| WP-305 | User-defined fit functions (expression + AD from novaplot-expr), function builder UI | FIT-05 | core | S | WP-111 |
| WP-306 | Interactive fitting: drag the curve, live parameter preview | FIT-11 | core | S | WP-114 |
| WP-307 | Baselines (anchor points, ALS, polynomial, rubber band, XPS), peak finding (prominence, width, CWT) | PK-01, PK-02 | agent (novaplot-analysis) | M | — |
| WP-308 | Peak integration, multi-peak fitting with deconvolution, batch peak analysis | PK-03, PK-04, PK-05 | agent (novaplot-analysis) | M | WP-307, WP-113 |
| WP-309 | Peak analyzer UI | PK-01…05 | core | M | WP-307, WP-308 |
| WP-310 | FFT/IFFT, windows, power spectrum, PSD, SNR, zoom FFT | SIG-02, SIG-07 | agent (novaplot-analysis) | M | — |
| WP-311 | Filters: FFT filters, IIR/FIR design (Butterworth, Chebyshev, elliptic), comb | SIG-03 | agent (novaplot-analysis) | M | WP-310 |
| WP-312 | Convolution, deconvolution, auto/cross correlation, coherence | SIG-04 | agent (novaplot-analysis) | S | WP-310 |
| WP-313 | Interpolation family, average curves, trace interpolation, Y from X, area and volume | MTH-04, 06, 08, 09 | agent (novaplot-analysis) | M | — |
| WP-314 | Distributions, frequency counts, distribution fit, normality tests, outlier tests, cross tabulation | STA-02, STA-06, STA-10 | agent (novaplot-analysis) | M | WP-115 |
| WP-315 | Hypothesis tests: t, z, F, χ², variance, proportion, Poisson rate | STA-03, STA-11 (part) | agent (novaplot-analysis) | M | WP-314 |
| WP-316 | ANOVA one/two/three-way, repeated measures, Welch, post-hoc (Tukey, Bonferroni, Scheffé, Dunn–Šidák, Fisher LSD, Holm) | STA-04, STA-11 (part) | agent (novaplot-analysis) | M | WP-314 |
| WP-317 | Nonparametric suite and correlation (Pearson, Spearman, Kendall, partial) | STA-05, STA-07 | agent (novaplot-analysis) | M | WP-314 |
| WP-318 | Statistics and signal menus, report documents for WP-310…317 | — | core | M | above |
| WP-319 | ROI tools, gadgets (quick fit, quick peaks, integrate, FFT, statistics, cursor, intersect), linked selection, masking on graph | INT-03…06, INT-08 | core | M | WP-101, WP-114 |
| WP-320 | Dependency graph view, auto/manual recalculation UI | PRJ-04 | core | S | — |

**Agent effort:** 11 M + 3 S ≈ 59 %. **Core effort:** 6 packages.

---

## Phase 4 — Advanced data & 3D

| WP | Package | IDs | Owner | Size | Depends on |
|---|---|---|---|---|---|
| WP-401 | Matrix books: model, XY mapping, matrix objects, project file support | MAT-01, MAT-02 | core | M | — |
| WP-402 | Matrix operations and statistics (transpose, rotate, shrink, formula, inverse, eigen) | MAT-04, MAT-06 | agent (novaplot-data) | M | WP-401 |
| WP-403 | XYZ gridding: regular, Delaunay, kriging, thin plate spline; 2D/3D interpolation | MAT-03, MTH-05 | agent (novaplot-analysis) | M | — |
| WP-404 | Contour (lines/filled), heatmap, image plot, vector field, streamlines | 4.2 Contour & image | agent (novaplot-plot) | M | WP-206 |
| WP-405 | 3D viewer (wgpu) for surface and 3D scatter, with vector export of 3D views | 4.2 3D | core+agent | M+M | WP-401 |
| WP-406 | Surface fitting | FIT-10 | agent (novaplot-analysis) | S | WP-111 |
| WP-407 | Parquet/Arrow/JSON import and export | IO-04 | agent (novaplot-io) | S | — |
| WP-408 | HDF5, NetCDF, MATLAB .mat (pure Rust where mature, feature-gated fallback) | IO-05 | agent (novaplot-io) | M | — |
| WP-409 | Multi-file import, saved import filters, linked files with reload | IO-07, IO-08, PRJ-05 | core | M | WP-108 |
| WP-410 | Worksheet power tools: stack/unstack, transpose, pivot, merge on key, reduce, remove duplicates | DAT-10, DAT-11 | agent (novaplot-data) | M | — |
| WP-411 | Unit system: unit-aware formulas, dimensional checks, unit conversion in axis titles | DAT-04 | agent (novaplot-expr) | M | — |
| WP-412 | Cell formulas and named ranges | DAT-16 | core | M | WP-103 |

**Agent effort:** 7 M + 2 S ≈ 38 %. **Core effort:** 4 packages.

---

## Phase 5 — Automation

| WP | Package | IDs | Owner | Size | Depends on |
|---|---|---|---|---|---|
| WP-501 | Command trait and serializable command log for every session operation | AUT-02 (full), Phase 0 core item | core | M | — |
| WP-502 | Rhai scripting API over the command set and object model, script editor with autocomplete | AUT-04 | core+agent | M+M | WP-501 |
| WP-503 | Macro recorder: command history → script | AUT-03 | core | S | WP-501 |
| WP-504 | Analysis templates and batch processing with summary tables | AUT-05 | core | M | WP-501 |
| WP-505 | Headless CLI: render, convert, run scripts and batches | AUT-06 | agent (novaplot-cli) | S | WP-502 |
| WP-506 | Report export to HTML/PDF/Markdown, notes documents | REP-02, REP-03 | agent (novaplot-io) | M | WP-114 |
| WP-507 | Find in project and across project files | PRJ-09 | core | S | — |

**Agent effort:** 2 M + 1 S ≈ 12 %. **Core effort:** 5 packages.

---

## Phase 6 — v1.0 polish

| WP | Package | IDs | Owner | Size | Depends on |
|---|---|---|---|---|---|
| WP-601…603 | Full fit function library (~200 functions) in three batches: peaks/spectroscopy, growth/kinetics/pharmacology, physics/engineering | FIT-04 (all) | agent (novaplot-analysis) | 3 × M | WP-113 |
| WP-604 | Remaining specialty plots (pie/donut, Smith, wind rose, stock, 3D bar/wireframe) | 4.2 rest of prio 1/2 | agent (novaplot-plot) | M | WP-208 |
| WP-605 | Performance pass: startup, memory, 10⁷-point benchmarks | — | core | M | — |
| WP-606 | Localization EN/DE, accessibility, preferences, shortcut editor | UX-08, UX-12, UX-14 | core | M | — |
| WP-607 | User guide, function reference, migration guide, tutorials | docs | core+agent | M | — |
| WP-608 | Installers (MSI, notarized DMG, AppImage/Flatpak), auto-update | — | core | M | — |
| WP-609 | Project format freeze with migration guarantees | PRJ-01 | core | S | all |

**Agent effort:** 4 M (+ docs) ≈ 20 %.

---

## Phase 7+ — Post-1.0

Ordered by expected demand; each line is one or more M packages for agents, mostly in new crates
or plugins.

| WP | Package | IDs |
|---|---|---|
| WP-701 | Multivariate: PCA, k-means and hierarchical clustering, discriminant analysis, PLS | STA-08 |
| WP-702 | Survival and reliability, ROC, power and sample size | STA-09 |
| WP-703 | Regression family: logistic, Poisson, probit, GLM, mixed models, GAM | STA-12 |
| WP-704 | Machine learning: decision tree, random forest, SVM, Gaussian mixtures, factor analysis, CCA, MDS | STA-13 |
| WP-705 | Quality: SPC/control charts, Gage R&R, acceptance sampling, tolerance intervals, DOE | STA-14 |
| WP-706 | Time series and resampling | STA-15, STA-16 |
| WP-707 | Wavelets, STFT/spectrogram, Hilbert/envelope, decimation, rise time, advanced signal apps | SIG-05, SIG-06, SIG-08, SIG-09 |
| WP-708 | Extended and domain plot types, maps | 4.2 extended rows |
| WP-709 | Fitting apps: ODE fits, piecewise/sequential, quantile, neural network, domain presets | FIT-14…17 |
| WP-710 | Peak apps: deconvolution, global peak fit, XRD, 2D peaks | PK-06, PK-07 |
| WP-711 | Connectors: spectroscopy/lab, statistics formats, PDF tables, Excel round trip, live connectors, databases | IO-06, IO-09, IO-12, IO-13, IO-15…18 |
| WP-712 | Digitizer, video export, slide show | IO-10, EXP-06, EXP-09 |
| WP-713 | WASM plugin system and registry (the "App Center") | AUT-07 |
| WP-714 | Legacy project import as a migration aid | PRJ-07 |
| WP-715 | Python bridge, R/MATLAB bridges, custom toolbars | AUT-08, AUT-11, AUT-12 |
| WP-716 | Worksheet extras: Flash Fill, mirror columns, slicer, conditional formatting, protection | DAT-14, DAT-17…20 |
| WP-717 | Imaging and GIS packs, life-science table mode, analysis advisor | IMG-01, GIS-01, UX-16, UX-17 |
| WP-718 | Project security: password, audit log, 21 CFR Part 11 | PRJ-10 |

---

## Suggested next waves

**Superseded (2026-11-11):** the next waves are the quality-of-life packages `QOL-01…45` in
[ROADMAP.md](ROADMAP.md#priority-a-quality-of-life), which come before the open feature packages
above. The shared interfaces they need (`F-0…F-11`: selection, preferences, jobs, operations,
command registry, notices, dialog host, document ids, sheet display, styles) are done in the main
session first; they also cover the core part of WP-207, WP-214, WP-306, WP-319, WP-320, WP-409,
WP-501 and WP-606. The table below is the historical plan for waves 4–7.

Agent waves follow the core packages they depend on.

| Wave | Agent packages (parallel, different crates) | Cost | Core work in parallel |
|---|---|---|---|
| 4 | WP-111 fitting engine (analysis, M) · WP-125 clipboard formats (io, S) · WP-104 column fill (data, S) | ≈ 10.5 % | WP-103a worksheet selection and editing, WP-123 context menus |
| 5 | WP-112 regression (analysis, S) · WP-107 Excel import (io, M) · WP-105 sort/filter (data, M) | ≈ 12 % | WP-103b clipboard and structure, WP-101 GUI on the scene renderer |
| 5b | WP-109 error bars/bars (plot, M) | ≈ 4.5 % | WP-124 drag and drop, WP-103c, WP-102 export dialog |
| 6 | WP-113 fit library core (analysis, M) · WP-122 scope binaries (io, M, needs sample files) · WP-209 LaTeX (text, M) | ≈ 13.5 % | WP-114 fit UI and report |
| 7 | WP-115, WP-116, WP-117 (analysis, 3 × S, sequential in one worktree or one M) · WP-203 axis scales (plot, M) | ≈ 13.5 % | WP-106 multiple sheets, WP-110 plot setup |

All waves together cost about 54 % of one 5-hour window and complete the agent share of
Phase 1 plus the first Phase 2 packages.
