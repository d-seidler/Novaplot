//! Worked examples for the fit, analysis and results panes, row filters and graph styles.

use serde_json::json;

use super::{BLUE, Ctx, DataCol, Example, ORANGE, figure, gauss, grid, line, scatter};
use crate::{FitMode, FitRequest, OpResult, Session, sheet_view::FilterKind};
use novaplot_data::ColumnRole::{X, Y, Z};

pub(super) const CHAPTER: &str = "Working with analyses and graphs";

pub(super) fn chapter_intro(chapter: &str) -> Option<&'static str> {
    (chapter == CHAPTER).then_some(
        "Each example opens the data and the worked result. Follow the steps to repeat the \
         workflow in Novaplot.",
    )
}

pub(super) fn examples() -> [Example; 5] {
    [
        Example {
            id: "fit-workbench",
            title: "Fit workbench",
            category: CHAPTER,
            summary: "Compare fits, share a peak centre and fit an XYZ surface.",
            in_menu: Some("analysis.fit_workbench"),
            what: "The docked fit workbench shows the model, fitted curve, residuals and parameters \
                   alongside a table of trial fits. **Fit** adds a trial to the table. **Keep** writes \
                   the chosen trial to the project in one undo step.",
            when: "Compare plausible models on the same points, estimate a common parameter across \
                   scans, or fit a model to measured heights on an XY grid.",
            data: "Two peak scans share a centre at 0.5 mm and a Gaussian standard deviation of \
                   0.7 mm. Their peak heights are 3 and 5 mV above baselines of 0.2 and 0.4 mV, \
                   with small alternating offsets of 0.02 and 0.03 mV. Columns D, E and F hold a \
                   7 × 7 grid of the plane Z = 1 + 2X − 0.5Y.",
            steps: &[
                "In **Peak scans**, select **Scan A** and choose **Analysis → Fit workbench…**. \
                 In **Single fit**, select **Gauss** in the model picker, then click **Fit**. \
                 Try **Lorentz** on the same data and with the same X range.",
                "In **Fits**, select a row to inspect its parameters and residuals. Tick the rows \
                 to overlay their curves. Click **AIC** to sort and look for the lower score. \
                 **Duplicate** loads a row's settings for another trial.",
                "Click **Keep** on the Gauss row to add its curve and the report and curve sheets. \
                 Select that fitted curve and choose **Analysis → Refit with other settings…** \
                 to reload its model, weights and X range. Try a narrower X range by turning off \
                 **Auto** under **X range**. Keeping the new trial adds another fit.",
                "From the original **Scan A** curve, open the workbench again and choose \
                 **Global fit**. Select **Gauss**, check that **Scan A** and **Scan B** are the \
                 datasets, and tick **xc** under **Shared parameters**. Click **Fit**, inspect \
                 the preview, then click **Keep** for the report and both fitted curves.",
                "Open the workbench on **Scan A** again. Choose **Surface z = f(x, y)**, pick \
                 **Plane**, and choose **F** as Z. The workbench uses the nearest X and Y \
                 columns to its left (D and E). If you imported the CSV, set the roles of D, E \
                 and F to X, Y and Z first. Click **Fit** to preview the fitted grid, then \
                 **Keep** to write the report, grid and residual sheets.",
            ],
            coming: "",
            book: "FitScans",
        },
        Example {
            id: "analysis-pane",
            title: "Analysis pane",
            category: CHAPTER,
            summary: "Preview smoothing and replace its result in place.",
            in_menu: Some("analysis.smooth"),
            what: "The analysis pane shows the inputs, options and a live preview beside the \
                   document. Run the analysis to save its result. **Change parameters…** opens \
                   the recorded settings for a result so you can update it in place.",
            when: "Compare smoothing windows and update a derived column that a graph already uses.",
            data: "A sensor at integer seconds t reads 20 + 0.25t °C, with an alternating offset \
                   of +0.8 °C at even seconds and −0.8 °C at odd seconds.",
            steps: &[
                "In **Noisy sensor trace**, select the **Sensor reading** curve and choose \
                 **Analysis → Smooth…**. Choose **Moving average** and set **Window (points)** \
                 to 3. The live preview updates as you edit the window.",
                "Leave **Add result to this graph** checked and click **Smooth**. A result \
                 column appears next to the source column and a curve is added to the graph.",
                "In the **SmoothTrace** workbook, select the smoothed column and choose \
                 **Analysis → Change parameters…**. The result you just created starts at \
                 window 3. The preloaded result starts at 7. Compare both settings in the \
                 preview, then click **Apply** with 7. The result keeps its column name \
                 and its curve updates.",
            ],
            coming: "",
            book: "SmoothTrace",
        },
        Example {
            id: "results-panel",
            title: "Results panel",
            category: CHAPTER,
            summary: "Read, copy and open a curve's statistics table.",
            in_menu: Some("view.results_panel"),
            what: "The results panel shows the last analysis's message, any warnings and its \
                   result tables. Open the full sheet for more room or copy a table as \
                   tab-separated text.",
            when: "Check the numbers after an analysis and paste them into a report or spreadsheet.",
            data: "At integer seconds t the voltage is 10 + 0.5t mV. The graph shows the interval \
                   from 2 to 6 s, so five readings contribute to the statistics.",
            steps: &[
                "Select the curve in **Voltage interval** and choose \
                 **Statistics → Statistics of curve…**. Keep the shown X interval and click \
                 **Statistics** in the analysis pane. This populates the results panel and \
                 creates the next **DescStats** sheet in the workbook.",
                "The panel opens when an analysis writes a table. Expand the statistics table \
                 if it is collapsed and compare N and Mean with the values below. The sheet \
                 link labelled **Open …** opens the full worksheet.",
                "Click **Copy as table** to copy tab-separated headers and values. Use \
                 **View → Results** to hide or reopen the panel.",
            ],
            coming: "",
            book: "VoltageInterval",
        },
        Example {
            id: "row-filters",
            title: "Row filters",
            category: CHAPTER,
            summary: "Limit the rows shown and used by a linked plot.",
            in_menu: Some("worksheet.filter"),
            what: "Row filters hide worksheet rows and exclude them from linked plots, fits and \
                   statistics. The sheet retains the data and original row numbers. If filters \
                   are active on several columns, a row must pass every filter.",
            when: "Restrict a plot or an analysis to a steady part of a run while keeping the \
                   full recording in the project.",
            data: "At integer seconds t the reading is 10 + 0.5t mV. Use the time column to \
                   restrict the analysis to seconds 2 through 6, including both endpoints.",
            steps: &[
                "Open **FilterTrace**. The example starts with the range filter active. Use \
                 **Data → Clear all filters** to see all nine readings.",
                "Select a cell in **Time** and choose **Data → Filter…**, or click the funnel \
                 in the Time column header. Choose **Range**, enter **Min** 2 and **Max** 6 \
                 and click **Apply**.",
                "Check **Filtered: 5 of 9 rows** above the sheet. The first shown row still \
                 has row number 3. The linked **Filtered voltage** graph shows the five points. \
                 Use **Data → Clear all filters** or the clear-filter funnel beside the count \
                 to show every row and restore all nine points.",
            ],
            coming: "",
            book: "FilterTrace",
        },
        Example {
            id: "graph-styles",
            title: "Graph styles",
            category: CHAPTER,
            summary: "Use a journal preset and share a style across figures.",
            in_menu: Some("format.apply_style"),
            what: "Styles transfer visual properties such as page dimensions, fonts and \
                   line widths to matching graph objects. Each graph keeps its own data \
                   and text. A style saved in the project can be reused across its graphs.",
            when: "Prepare several figures for a journal or give future graphs the same starting look.",
            data: "Two calibration series at integer input x use 1 + 2x and 2 + 1.5x mV. \
                   Each series has its own graph.",
            steps: &[
                "Activate **Calibration A** and choose **Format → Styles → Journal: single \
                 column**. Inspect the 89 mm page width. **Journal: double column** is \
                 available in the same menu for wider figures.",
                "Choose **Format → Styles → Save style as…** and enter a project style name, \
                 such as **Paper figures**. Choose **Format → Styles → Apply style to all \
                 graphs…**, select your style and click **Apply to all**. Both calibration \
                 graphs have the same page width. Use a project with just the example if \
                 you want the command to style only these two graphs.",
                "To start future graphs with the active graph's look, choose **Format → \
                 Styles → Save style as my default**. Choose **File → New → New graph** \
                 to check that its page is 89 mm wide. The preference persists across \
                 restarts. To restore the original starting look, choose \
                 **Format → Styles → Use the built-in style for new graphs**.",
            ],
            coming: "",
            book: "StyleCalibration",
        },
    ]
}

pub(super) fn dataset(id: &str) -> Option<Vec<DataCol>> {
    Some(match id {
        "fit-workbench" => {
            let x = grid(-3.0, 0.125, 48);
            let scan = |offset, height, noise| {
                x.iter()
                    .enumerate()
                    .map(|(i, &x)| offset + gauss(x, height, 0.5, 0.7) + alternate(i, noise))
                    .collect()
            };
            let a = scan(0.2, 3.0, 0.02);
            let b = scan(0.4, 5.0, 0.03);
            let sx: Vec<_> = (0..49).map(|i| f64::from(i % 7)).collect();
            let sy: Vec<_> = (0..49).map(|i| f64::from(i / 7)).collect();
            let z = sx
                .iter()
                .zip(&sy)
                .map(|(x, y)| 1.0 + 2.0 * x - 0.5 * y)
                .collect();
            vec![
                DataCol::new("Position", "mm", X, 3, x),
                DataCol::new("Scan A", "mV", Y, 6, a),
                DataCol::new("Scan B", "mV", Y, 6, b),
                DataCol::new("Surface X", "mm", X, 0, sx),
                DataCol::new("Surface Y", "mm", Y, 0, sy),
                DataCol::new("Surface Z", "mm", Z, 1, z),
            ]
        }
        "analysis-pane" => vec![
            DataCol::new("Time", "s", X, 0, grid(0.0, 1.0, 16)),
            DataCol::new(
                "Sensor reading",
                "°C",
                Y,
                2,
                (0..17)
                    .map(|i| 20.0 + 0.25 * i as f64 + alternate(i, 0.8))
                    .collect(),
            ),
        ],
        "results-panel" | "row-filters" => vec![
            DataCol::new("Time", "s", X, 0, grid(0.0, 1.0, 8)),
            DataCol::new("Voltage", "mV", Y, 1, grid(10.0, 0.5, 8)),
        ],
        "graph-styles" => vec![
            DataCol::new("Input", "", X, 0, grid(0.0, 1.0, 6)),
            DataCol::new("Calibration A", "mV", Y, 0, grid(1.0, 2.0, 6)),
            DataCol::new("Calibration B", "mV", Y, 1, grid(2.0, 1.5, 6)),
        ],
        _ => return None,
    })
}

fn alternate(i: usize, amplitude: f64) -> f64 {
    if i.is_multiple_of(2) {
        amplitude
    } else {
        -amplitude
    }
}

pub(super) fn build(s: &mut Session, c: &mut Ctx, id: &str) -> Option<OpResult<()>> {
    Some(match id {
        "fit-workbench" => {
            // Opening an example must not discard a workbench the user is already using.
            let previous = s.fit_workbench.take();
            let result = fit_workbench(s, c);
            s.workbench_close();
            s.fit_workbench = previous;
            result
        }
        "analysis-pane" => analysis_pane(s, c),
        "results-panel" => results_panel(s, c),
        "row-filters" => row_filters(s, c),
        "graph-styles" => graph_styles(s, c),
        _ => return None,
    })
}

fn fit_workbench(s: &mut Session, c: &mut Ctx) -> OpResult<()> {
    let mut scans = figure("Peak scans", "Position (mm)", "Signal (mV)");
    scans.layers[0].plots = vec![
        scatter(&c.src, "A", "B", BLUE, 2.5, "Scan A"),
        scatter(&c.src, "A", "C", ORANGE, 2.5, "Scan B"),
    ];
    let g = c.graph(
        s,
        scans,
        "Measured peaks and the fits kept from the workbench.",
    );
    s.workbench_open(g, 0, 0, "Gauss")?;
    let mut rows = Vec::new();
    for function in ["Gauss", "Lorentz"] {
        let row = s.workbench_try(FitRequest {
            function: function.into(),
            ..Default::default()
        })?;
        let trial = &s.fit_workbench.as_ref().expect("workbench open").rows[row];
        rows.push(vec![
            function.into(),
            c.r.d(trial.result.aic, 2),
            c.r.d(trial.rmse, 4),
        ]);
    }
    c.r.table("Trial fits on Scan A", &["Model", "AIC", "RMSE (mV)"], rows);
    s.workbench_keep(0)?;

    s.workbench_open(g, 0, 0, "Gauss")?;
    s.workbench_set_mode(FitMode::Global)?;
    let mut options = s
        .fit_workbench
        .as_ref()
        .expect("workbench open")
        .options
        .clone();
    options.shared = vec![false, true, false, false];
    let row = s.workbench_try_mode(options)?;
    let global = s.workbench_keep_mode(row)?;
    let report = &s.project.workbooks[global.sheets[0]];
    let centre = report.columns[3].to_f64_vec();
    let rows = ["Scan A", "Scan B"]
        .into_iter()
        .zip(centre)
        .map(|(scan, value)| vec![scan.into(), c.r.d(value, 3)])
        .collect();
    c.r.table("Global Gauss fit", &["Dataset", "Shared xc (mm)"], rows);

    s.workbench_set_mode(FitMode::Surface)?;
    let mut options = s
        .fit_workbench
        .as_ref()
        .expect("workbench open")
        .options
        .clone();
    options.function = "Plane".into();
    let row = s.workbench_try_mode(options)?;
    let surface = s.workbench_keep_mode(row)?;
    let grid = &s.project.workbooks[surface.sheets[1]];
    let z = grid.columns[2].to_f64_vec();
    let rows = vec![
        vec!["(0, 0)".into(), c.r.d(z[0], 2)],
        vec!["(6, 6)".into(), c.r.d(z[z.len() - 1], 2)],
    ];
    c.r.table(
        "Fitted plane evaluated at two grid corners",
        &["(X, Y) in mm", "Z (mm)"],
        rows,
    );
    Ok(())
}

fn analysis_pane(s: &mut Session, c: &mut Ctx) -> OpResult<()> {
    let mut graph = figure("Noisy sensor trace", "Time (s)", "Temperature (°C)");
    graph.layers[0]
        .plots
        .push(line(&c.src, "A", "B", BLUE, 1.0, "Sensor reading"));
    let g = c.graph(
        s,
        graph,
        "The original sensor trace and its seven-point moving average.",
    );
    let inputs = s.curve_inputs(g, 0, 0, None)?;
    let options = |window| json!({"method": "moving_average", "window": window});
    let out = s.run_operation_into_layer("smooth", inputs, options(3), g, 0)?;
    let first = c.values(s, out.columns[0])[8];
    let out = s.rerun_with(out.record, options(7))?;
    let updated = c.values(s, out.columns[0])[8];
    let source = c.values(s, 1)[8];
    let rows = vec![
        vec!["Source".into(), c.r.d(source, 3)],
        vec!["Window 3".into(), c.r.d(first, 3)],
        vec!["Window 7".into(), c.r.d(updated, 3)],
    ];
    c.r.table("Values at 8 s", &["Reading", "Temperature (°C)"], rows);
    Ok(())
}

fn results_panel(s: &mut Session, c: &mut Ctx) -> OpResult<()> {
    let mut graph = figure("Voltage interval", "Time (s)", "Voltage (mV)");
    let layer = &mut graph.layers[0];
    layer.axes.bottom.min = Some(2.0);
    layer.axes.bottom.max = Some(6.0);
    layer
        .plots
        .push(scatter(&c.src, "A", "B", BLUE, 4.0, "Voltage"));
    let g = c.graph(
        s,
        graph,
        "Five plotted readings in the interval used by Statistics of curve.",
    );
    let inputs = s.curve_inputs(g, 0, 0, None)?;
    let out = s.run_operation("stats.describe", inputs, json!({}))?;
    let report = &s.project.workbooks[out.sheets[0]];
    let mut rows = Vec::new();
    for col in &report.columns {
        let name = col.meta.long_name.as_str();
        if matches!(name, "N" | "Mean" | "SD") {
            rows.push(vec![name.into(), c.r.n(col.to_f64_vec()[0], 6)]);
        }
    }
    c.r.table(
        "Selected values from DescStats1",
        &["Statistic", "Value"],
        rows,
    );
    Ok(())
}

fn row_filters(s: &mut Session, c: &mut Ctx) -> OpResult<()> {
    let condition = FilterKind::Range.condition("2", "6")?;
    s.set_column_filter(c.book, "A", Some(condition))?;
    let mut graph = figure("Filtered voltage", "Time (s)", "Voltage (mV)");
    graph.layers[0]
        .plots
        .push(scatter(&c.src, "A", "B", BLUE, 4.0, "Voltage"));
    c.graph(
        s,
        graph,
        "The linked graph uses the five rows that pass the time filter.",
    );
    let (shown, total) = s.filter_counts(c.book)?.expect("just filtered");
    let rows = vec![
        vec!["Range 2–6 s".into(), c.r.i(shown)],
        vec!["Filters cleared".into(), c.r.i(total)],
    ];
    c.r.table(
        "Rows used by the linked graph",
        &["Time filter", "Rows"],
        rows,
    );
    Ok(())
}

fn graph_styles(s: &mut Session, c: &mut Ctx) -> OpResult<()> {
    let mut a = figure("Calibration A", "Input", "Voltage (mV)");
    a.layers[0]
        .plots
        .push(line(&c.src, "A", "B", BLUE, 1.0, "Calibration A"));
    let mut b = figure("Calibration B", "Input", "Voltage (mV)");
    b.layers[0]
        .plots
        .push(line(&c.src, "A", "C", ORANGE, 1.0, "Calibration B"));
    let a = c.graph(
        s,
        a,
        "Calibration A with the journal single-column page and type sizes.",
    );
    let b = s.add_graph(b);
    let preset = crate::styles::preset_styles()
        .into_iter()
        .find(|style| style.name == "Journal: single column")
        .ok_or("Missing the journal single-column preset.")?;
    s.apply_style(&preset, &[a])?;
    let name = (1..)
        .map(|n| format!("Calibration paper {n}"))
        .find(|name| s.project.styles.iter().all(|style| &style.name != name))
        .expect("an unused style name");
    s.save_project_style(a, &name)?;
    let style = s.find_style(&name)?;
    s.apply_style(&style, &[a, b])?;
    let rows = [a, b]
        .into_iter()
        .map(|g| {
            let graph = &s.project.graphs[g];
            vec![graph.name.clone(), c.r.d(graph.page.width, 0)]
        })
        .collect();
    c.r.table(
        "Page widths after applying the project style",
        &["Graph", "Width (mm)"],
        rows,
    );
    Ok(())
}
