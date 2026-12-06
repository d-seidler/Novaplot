# Help text audit, December 2026

What the user sees as help: property help in the inspector and tooltips (`inspectable!`), command
descriptions (tooltips, palette, help page; `crates/novaplot-gui/src/commands.rs`), and the guide
(`docs/guide/GUIDE.md`, generated from `crates/novaplot-session/src/examples/`). MCP tool and
parameter descriptions were out of scope (`crates/novaplot-gui/src/mcp/`).

## What was checked

| Source | Count | How |
|---|---:|---|
| Commands in the registry | 280 | every description under about 70 characters read in full; the rest sampled |
| `inspectable!` types (plot, session incl. prefs and operation options) | 87 | type descriptions sampled |
| Property lines in those types | about 565 | every help text under 60 characters read in full, plus the Plot, Layer, colour bar, tick label, annotation, statistics and pole figure blocks |
| Guide chapters | 16 (2 new) | checked that each recent feature has a page |

Criteria: help that only repeats the label; no unit, range or meaning of "auto"/empty; no
`details` where the effect depends on another setting or on the plot kind; command descriptions
under about eight words, or that do not say what they act on and that a data change is one undo
step.

## What changed

### Guide (new chapters, generated)
- **Diffraction and texture › X-ray diffraction** (`xrd-analysis`): AlN (0002) θ/2θ scan and rocking curve; peak table, lattice, size–strain, rocking curve and series table run through `run_operation`, d-spacing top axis, results against the true values.
- **Diffraction and texture › Pole figure and Find pole** (`pole-figure`): χ/φ grid with one pole, polar map plot, centre threshold 50 %, `find_pole` callout, maximum and weighted centre against the true pole.
- **Files and projects › Import of Rigaku .ras and MATLAB .mat files** (`ras-mat-import`): a RAS file written from the dataset and read with `read_ras_bytes` (metadata table); a MAT-file written with `write_mat`, its variable picker (`catalog_mat_bytes`) and proposed X (`propose_layout`, time from `fs`), both imported as one step each with a graph.
- **Files and projects › Project check** (`project-check`): a graph with two broken plots and a project file with a layer setting of a newer build; the table lists the unknown-fields notice and every `check_project` finding. Marked "Menu coming" (only MCP and the open notice exist today).
- `tests/guide.rs`: the new menu commands (`xrd.`, `plot.`, `file.`) are accepted and their results checked.

### Command descriptions (`commands.rs`)
- Save as, Quit, Redo, About: say what happens (new file is used from then on; unsaved-changes question; redo cleared by a new change; licence and update notice).
- Duplicate, Copy/Paste format: name what they act on (all selected parts), one undo step.
- Add column, Recalculate, New workbook, Add text, Show/hide legend and grid: what they create or toggle and where; one undo step.
- Set as X/Y/Z/X error/Y error/Label/Group/Disregard: what the role means for plotting; one undo step.
- Plot type Line/Scatter/Line + symbol/Column/Area: what is drawn, that data and colours stay, one undo step.
- Plot columns Histogram/Box/ECDF: what each plot shows.
- Messages: what the log holds.

### Property help (plot model)
- Symbol shape, arrow head style and size (unit; only at the ends Arrow heads chooses), violin inside, waterfall colour map (only with Colour map on), marginal panel size (unit, which edge).
- Tick labels format (the choices, what automatic does) and decimals (what auto means); tick-label table row workbook and digits.
- Data label distance (unit), colour bar thickness and ticks, layer name and clip, text rotation (about its centre).
- Plot: Z column also for polar maps; column width only for column plots.

### Property help (operation options)
- Signal: decibels (formula, spectrogram only), periodogram frequencies (range they span).
- Time series ARIMA: p, d, q, seasonal D and Q (meaning, range, how to choose).
- Diffraction: Caglioti U, V, W (which term, used only with the Caglioti correction).
- Statistics: post-hoc test (the choices and when), linkage (the choices), both continuity corrections (what they do).
- Peaks: ALS p, polynomial order, rubber band segments, prominence and height (Y units), peak shape (choices, multi-peak fit only).

## Still thin, and why it was left

- **Generic one-word helps that the label and inspector group already explain** (Show, Bold, Italic, Text colour, Tick colour, Line width in points): rewriting them adds words, not information.
- **Option texts of the statistics tests** (`conf_level`, `alpha` "between 0 and 1" in many option types): correct and complete; a shared wording change belongs in one place, not 15 copies.
- **Reshape option texts** (key, other key, variable, value column): they name the operation they belong to; better help needs the reshape dialog's wording, which another change may touch.
- **Command descriptions above 70 characters** were only sampled; most already say what they act on. Some of the plot-columns commands (violin, strip, QQ, double Y) and the window/frame commands could still name the undo behaviour.
- **Project check has no menu command**, so its guide page is "Menu coming"; a command would make the guide page a How-to.
- **Prefs (`prefs.rs`)**: all 31 helps are longer than 60 characters and were sampled only; none looked thin.
