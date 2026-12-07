<h1 align="center">Novaplot</h1>

<p align="center">
  <b>Scientific plotting and data analysis, written in pure Rust.</b><br>
  Fast, direct and reactive data analysis and publication figures for Windows, macOS and Linux.<br>
  <b>Fully operable by AI assistants:</b> a built-in MCP server reaches every command, dataset, analysis and graph part.
</p>

<p align="center">
  <a href="#download"><b>Download</b></a> ·
  <a href="#features">Features</a> ·
  <a href="#ai-access-mcp"><b>AI access (MCP)</b></a> ·
  <a href="docs/HELP.md">User guide</a> ·
  <a href="CHANGELOG.md">What's new</a> ·
  <a href="#building-from-source">Build from source</a>
</p>

<p align="center">
  <img src="docs/images/novaplot.png" alt="Novaplot main window: project panel, a graph of a damped oscillation with model, measured points and envelope, and the inspector" width="900">
</p>

> **Status:** version 0.1.1, in open testing. The plotting, analysis and data core is complete enough for
> daily lab work (curve fitting, statistics, signal processing, X-ray diffraction, publication
> figures), and every change is covered by automated tests. Interfaces and the project format
> still change between versions; projects from older versions open and are migrated. Please
> report anything that looks wrong; see [Feedback](#feedback).

## Download

| System | Download | Requirements |
|---|---|---|
| **macOS** | [Novaplot-macos-universal.zip](https://github.com/d-seidler/Novaplot/releases/latest/download/Novaplot-macos-universal.zip) | macOS 11 or later, Apple Silicon or Intel |
| **Windows** | [Novaplot-windows-x64.zip](https://github.com/d-seidler/Novaplot/releases/latest/download/Novaplot-windows-x64.zip) | Windows 10 or 11, 64 bit |
| **Linux** | [Novaplot-linux-x64.tar.gz](https://github.com/d-seidler/Novaplot/releases/latest/download/Novaplot-linux-x64.tar.gz) | x86-64, glibc 2.35 or later (Ubuntu 22.04+, Debian 12+, Fedora 36+) |

These links always point to the newest release. Older versions and release notes are on the
[Releases page](https://github.com/d-seidler/Novaplot/releases). Novaplot is a single program
with no installer and no runtime to install. From 0.0.7 on it updates itself: when a new version
is out, Novaplot offers it at start, downloads and checks it, and restarts into it
(Preferences › Updates).

### Installing

<details open>
<summary><b>macOS</b></summary>

1. Unzip the download and move **Novaplot.app** to your Applications folder.
2. The first time, **right-click** Novaplot.app and choose **Open**, then **Open** again.
   Novaplot is not notarised by Apple yet, so a plain double-click is refused once.
3. If macOS says the app "is damaged and can't be opened", run this once in Terminal:
   ```bash
   xattr -dr com.apple.quarantine /Applications/Novaplot.app
   ```
</details>

<details open>
<summary><b>Windows</b></summary>

1. Unzip the download to a folder of your choice (e.g. `C:\Programs\Novaplot`).
2. Start **novaplot.exe**. If Windows SmartScreen warns, choose **More info › Run anyway**:
   the program is not code-signed yet.
3. Optional: right-click novaplot.exe › **Pin to Start** or create a desktop shortcut.
</details>

<details open>
<summary><b>Linux</b></summary>

```bash
tar -xzf Novaplot-linux-x64.tar.gz
./novaplot
```

Copy `novaplot` to a folder on your `PATH` (e.g. `~/.local/bin`) to start it from anywhere.
Wayland and X11 are both supported.
</details>

### Getting started

Novaplot opens with a start screen: recent projects, templates, example datasets and a guide
with worked examples. Drop a data file onto the window to import and plot it (Plot › Quick
plot picks a fitting plot type for you).

Each folder of a project is a **workspace canvas**: workbooks, graphs and notes are frames you
place, resize, tile and maximise freely, with a minimap and Back/Forward through places. The
**project panel** lists the folders and their documents (search, multi-select, previews; a
double-click shows a document on the canvas, a triple-click maximises it). Click
any part of a graph to change it in the **inspector**, or use the mini toolbar next to the
selection; every change can be undone. Press **F1** for help and **Ctrl/⌘+K** to search all
commands. The full reference is in [docs/HELP.md](docs/HELP.md) and the worked examples in
[docs/guide/GUIDE.md](docs/guide/GUIDE.md), both also inside the app.

## Features

**Data**
- Workbooks with several sheets; columns with long names, units, comments and roles (X, Y, Z,
  error, label, group), guessed on import and paste. Number formats per column, frozen header
  rows and columns, hidden columns, sparklines and live statistics of the selection.
- Column formulas with autocomplete, a live preview and error positions; masking, row filters,
  sort, find/replace, fill handle, drag rows, reshape (stack, unstack, pivot, merge, transpose).
- Import with live preview and remembered settings: CSV/TSV/TXT (decimal comma, encodings,
  instrument exports), Excel, ODS, Parquet, Arrow, JSON, HDF5, NetCDF-4, MATLAB `.mat` (v5/v7/v7.3,
  with a variable picker, X detection and time axes from sample rates), JCAMP-DX, SPC, mzML, FCS,
  ABF, Bruker OPUS, PANalytical XRDML and Rigaku SmartLab `.ras`/`.asc`. Reload a sheet from its
  file (or watch it), or clone a whole figure with the data of the next sample.
- Export of sheets to CSV, Excel, Parquet, Arrow/Feather and JSON.

**Plotting**
- 38 plot types: line, scatter, columns, areas, error bars and bands, histograms, box, violin,
  raincloud, ridgeline, contour, heat maps, 2D histograms and hexbins, 3D surfaces and scatter,
  vector fields and streamlines, polar plots and **pole figures** (stereographic or equal-area),
  ternary, radar, Smith, waterfall, stock, pie, Pareto, forest and Bland–Altman plots.
- Layers, panels with automatic (a), (b), (c) labels, insets, double Y, axis breaks; log, log₂,
  probability and date/time axes, a d-spacing or q top axis for diffraction.
- Graph styles and journal presets, smart axis titles from names and units, snap guides,
  align/distribute, annotations, callouts, reference lines, shaded regions, dimension lines.
- Export to PDF, SVG, EPS, EMF and PNG, identical to the screen; batch export; copy as picture.

**Analysis**
- Curve fitting in a docked workbench: a function library with suggested models and automatic
  start values, your own formulas, global fits with shared parameters, surface fits, fits by
  hand on the graph, a table of models to compare (R², AIC, BIC), progress and Cancel.
- Smoothing, baselines (incl. arPLS), peak finding, integration and multi-peak fits.
- Signal processing: FFT, PSD, filters, correlation, convolution, SNR/THD, spectrograms,
  wavelets, envelopes, Lomb–Scargle.
- Statistics: descriptive statistics, hypothesis tests, ANOVA, nonparametric and normality
  tests, regression, multivariate analysis (PCA, clustering), ROC, survival, time series
  (decomposition, ARIMA) and quality control charts.
- **X-ray diffraction:** Bragg/d-spacing and lattice parameters, Kα2 stripping, Scherrer and
  Williamson–Hall size/strain, rocking curves with tilt and dislocation densities, reference
  patterns, series tables against a sample variable, pole figures with Find pole.
- Every result remembers how it was made: change its parameters, or let it recalculate (one
  dependency graph for formulas, analyses and fits) when the source data change.

**Working style**
- Direct editing on the canvas and in a live inspector instead of nested dialogs; context
  menus and a command palette that offer what fits the selection, and greyed-out commands
  that say why.
- Smart help while you work: plot advice, a selected plot shows its data and its relatives,
  linked hover across graphs, worksheets and the project panel, emphasis of the selection,
  focus one panel, select similar parts, next-step hints, and previews of styles, plot types
  and drops before you commit them.
- Undo and redo for every change, each step named with where it came from (window, AI client
  or background job); keyboard shortcuts for frequent actions, several windows on one project,
  a presentation view, autosave and recovery. Projects move between macOS, Windows and Linux,
  and opening a file from Finder or Explorer works.
- **AI access:** everything above is also open to AI assistants; see the next section.

## AI access (MCP)

Novaplot is built to be worked with by AI assistants as fully as by hand. A built-in
[Model Context Protocol](https://modelcontextprotocol.io) server gives Claude and other MCP
clients the same reach as the window: nothing is a screen-scraping add-on, and nothing the
user can do is left out.

- **Every command.** All menu, toolbar and context-menu actions come from one registry, so an
  assistant can list and run each of them, with the same availability rules and the same
  "greyed out because …" reasons the menus show.
- **Every part of a graph.** Axes, ticks, labels, plots, legends, colour bars and annotations
  have a path in an object tree; every property can be read and set, with its type, range and
  help text. Several changes are one undo step.
- **Data and analyses.** Create and edit workbooks, cells, formulas and column roles; import
  files with a preview; run every analysis (fitting, peaks, signal processing, statistics,
  diffraction) and change or rerun its parameters later. The fit workbench is reachable too:
  try models, compare them and keep the best one where you choose.
- **Seeing the result.** Screenshots of graphs and windows, exports to PDF, SVG and PNG,
  messages and warnings, and a named undo history in which each step shows whether it came
  from you or from an AI client.
- **Live with you or on its own.** `novaplot --mcp-attach` connects an assistant to the open
  window, so you watch it work and can take over at any time; `novaplot --mcp` runs headless
  for scripts and batch jobs.

New commands and new editable objects become reachable by AI clients automatically, so the
AI access never lags behind the app. Setup for Claude Desktop, Claude Code and other clients
is in the app under **Help › AI access**.

## Feedback

Found a bug, or missing something your work needs? Use **Help › Report a bug / request a
feature**: it collects what Novaplot knows (version, system, what you did last) and sends it as an
[issue](https://github.com/d-seidler/Novaplot/issues), no GitHub account needed. Title,
description and that summary are public; a screenshot and your project stay on your computer. If
you are offline, the report is sent the next time Novaplot starts. You can also open an issue
directly or tell the maintainer.

## Building from source

Requirements: [Rust](https://rustup.rs) 1.92 or later. No C/C++ toolchain or system libraries
are needed for the default build (on Linux, the usual desktop libraries for X11/Wayland).

```bash
git clone git@github.com:d-seidler/Novaplot.git
cd Novaplot
cargo run --release -p novaplot
```

The macOS app bundle is built with `scripts/macos/build-app.sh` (into `dist/Novaplot.app`).

### Command line

After `cargo build`, use the `novaplot` executable in `target/debug` to work without a window or GPU.

```bash
novaplot render project.novaplot --graph Graph1 -o figure.pdf
novaplot render project.novaplot -o figures --format svg
novaplot export-sheet project.novaplot --sheet Book1/Sheet1 -o data.csv
novaplot convert data.csv -o data.parquet
novaplot info project.novaplot --json
novaplot recalc project.novaplot -o recalculated.novaplot
```

Use `novaplot help render` for render options or `novaplot --help` for all commands.

### Development

Novaplot is a Cargo workspace: libraries in `crates/novaplot-*` (data model, analysis, plotting,
rendering, GUI, …) and the desktop program in `apps/novaplot`. Before committing:

```bash
cargo fmt --all
```
```bash
cargo clippy --workspace --all-targets -- -D warnings
```
```bash
cargo test --workspace
```

Conventions for contributors and coding agents are in [CLAUDE.md](CLAUDE.md).

| Document | Contents |
|---|---|
| [docs/FUNCTIONS.md](docs/FUNCTIONS.md) | Every feature area with its function IDs and priority |
| [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) | Crate structure, data model, rendering pipeline, technology choices |
| [docs/ROADMAP.md](docs/ROADMAP.md) | Roadmap: the prioritised "Next up" list and open work ([done work](docs/ROADMAP_DONE.md)) |
| [docs/guide/GUIDE.md](docs/guide/GUIDE.md) | User guide with worked examples and figures (generated from the examples) |
| [docs/design/](docs/design/) | Design notes (smart interaction, data flow, multi-window, MCP coverage, undo) |
| [docs/HELP.md](docs/HELP.md) | User reference (generated from the app) |
| [CHANGELOG.md](CHANGELOG.md) | All user-visible changes |

## Design principles

1. **Direct manipulation instead of dialogs.** Edit everything in place or in a docked
   inspector that updates live.
2. **Non-destructive and reactive.** Every analysis is a node in a dependency graph: edit the
   source data and fits, statistics and plots recalculate on their own.
3. **WYSIWYG export.** Screen, PNG, SVG and PDF come from the same layout engine.
4. **Fast on large data.** A columnar data store, GPU rendering and level-of-detail decimation
   keep 10⁷+ points interactive.
5. **Everything is scriptable.** Every GUI action is a command that can be recorded and
   replayed.
6. **Open to AI.** Every command, graph part, dataset and analysis is reachable through MCP,
   automatically, as soon as it exists in the app.
7. **Pure Rust, single binary.** No C/C++ runtime dependencies in the default build.

Novaplot takes good ideas from many plotting, analysis and spreadsheet programs and adds its
own; it is not a copy of any of them, and its project format and workflows are its own.

Formerly UniPlot.

## License

MIT OR Apache-2.0, as declared in `Cargo.toml`.
