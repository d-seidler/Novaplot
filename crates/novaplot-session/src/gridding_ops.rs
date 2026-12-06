//! Gridding of scattered XYZ data (MAT-03): interpolates three columns onto a regular grid
//! and writes it as a new sheet in XYZ long form (x, y, z columns, every x with every y),
//! which heatmap and contour plots read directly. Optionally plots the result (in
//! `GridXyzOp::after_apply`, so the operation pane does the same).

use novaplot_analysis::gridding::{self, IdwOptions, KrigingOptions, Method, TpsOptions};
use novaplot_plot::{Plot, PlotKind};
use serde::{Deserialize, Serialize};

use novaplot_data::{Column, ColumnMeta, ColumnRole};

use crate::operations::{GridOptions, GridPlot, Inputs};
use crate::{OpResult, Project, Session};
use crate::{Workbook, empty_workbook, sheet_address};

/// Default number of grid nodes per axis.
pub const DEFAULT_GRID_SIZE: usize = 50;

/// A gridding method with default options (see [`novaplot_analysis::gridding::Method`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GridMethod {
    /// Value of the nearest data point.
    Nearest,
    /// Linear on the Delaunay triangles (NaN outside the hull).
    Linear,
    /// Sibson's natural neighbour interpolation (NaN outside the hull).
    NaturalNeighbour,
    /// Inverse distance weighting, power 2.
    Idw,
    /// Interpolating thin-plate spline.
    #[default]
    ThinPlateSpline,
    /// Ordinary kriging with a fitted spherical variogram.
    Kriging,
}

// Keys as `GridMethod::id`; `label` is the name shown in the dialog.
novaplot_core::choice_enum!(GridMethod {
    ThinPlateSpline => ("thin_plate_spline", "Thin-plate spline"),
    Linear => ("linear", "Linear (triangulation)"),
    NaturalNeighbour => ("natural_neighbour", "Natural neighbour"),
    Nearest => ("nearest", "Nearest neighbour"),
    Idw => ("idw", "Inverse distance (power 2)"),
    Kriging => ("kriging", "Kriging (spherical variogram)"),
});

/// Every gridding method, in menu order.
pub const GRID_METHODS: [GridMethod; 6] = [
    GridMethod::ThinPlateSpline,
    GridMethod::Linear,
    GridMethod::NaturalNeighbour,
    GridMethod::Nearest,
    GridMethod::Idw,
    GridMethod::Kriging,
];

impl GridMethod {
    /// Name used in scripts and MCP.
    pub fn id(self) -> &'static str {
        match self {
            GridMethod::Nearest => "nearest",
            GridMethod::Linear => "linear",
            GridMethod::NaturalNeighbour => "natural_neighbour",
            GridMethod::Idw => "idw",
            GridMethod::ThinPlateSpline => "thin_plate_spline",
            GridMethod::Kriging => "kriging",
        }
    }

    /// The method with the given [`id`](Self::id).
    pub fn from_id(id: &str) -> Option<GridMethod> {
        GRID_METHODS.into_iter().find(|m| m.id() == id.trim())
    }

    /// One sentence for tooltips.
    pub fn description(self) -> &'static str {
        match self {
            GridMethod::Nearest => "Each node takes the value of the nearest data point (blocky).",
            GridMethod::Linear => {
                "Linear on the Delaunay triangles of the data; empty outside the convex hull."
            }
            GridMethod::NaturalNeighbour => {
                "Smooth weighting by Voronoi areas (Sibson); empty outside the convex hull."
            }
            GridMethod::Idw => {
                "Weighted mean of all points by inverse squared distance; flat spots at the data."
            }
            GridMethod::ThinPlateSpline => {
                "Smoothest surface through all points; extrapolates beyond the data. The default."
            }
            GridMethod::Kriging => {
                "Ordinary kriging with a spherical variogram fitted to the data; extrapolates."
            }
        }
    }

    pub(crate) fn method(self) -> Method {
        match self {
            GridMethod::Nearest => Method::Nearest,
            GridMethod::Linear => Method::Linear,
            GridMethod::NaturalNeighbour => Method::NaturalNeighbour,
            GridMethod::Idw => Method::Idw(IdwOptions::default()),
            GridMethod::ThinPlateSpline => Method::ThinPlateSpline(TpsOptions { smoothing: 0.0 }),
            GridMethod::Kriging => Method::Kriging(KrigingOptions::default()),
        }
    }
}

/// What [`Session::grid_xyz`] does.
#[derive(Debug, Clone, PartialEq)]
pub struct GridXyzSpec {
    /// Sheet of the data (index in [`Project::workbooks`]).
    pub book: usize,
    /// X column index.
    pub x: usize,
    /// Y column index.
    pub y: usize,
    /// Z column index.
    pub z: usize,
    /// Interpolation method.
    pub method: GridMethod,
    /// Nodes along X (≥ 2).
    pub nx: usize,
    /// Nodes along Y (≥ 2).
    pub ny: usize,
    /// `[xmin, xmax, ymin, ymax]`; `None` = the data's bounding box.
    pub bounds: Option<[f64; 4]>,
    /// Leave nodes outside the convex hull of the data empty.
    pub mask_outside_hull: bool,
    /// Also plot the grid in a new graph as this kind (contour, heatmap or image).
    pub plot: Option<PlotKind>,
}

impl GridXyzSpec {
    /// Columns `x`, `y`, `z` of sheet `book` with the defaults: thin-plate spline,
    /// [`DEFAULT_GRID_SIZE`]² nodes over the bounding box, no mask, no plot.
    pub fn new(book: usize, x: usize, y: usize, z: usize) -> Self {
        Self {
            book,
            x,
            y,
            z,
            method: GridMethod::default(),
            nx: DEFAULT_GRID_SIZE,
            ny: DEFAULT_GRID_SIZE,
            bounds: None,
            mask_outside_hull: false,
            plot: None,
        }
    }
}

/// Result of [`Session::grid_xyz`].
#[derive(Debug, Clone, PartialEq)]
pub struct GridOutcome {
    /// The new sheet.
    pub sheet: usize,
    /// The new graph, if one was asked for.
    pub graph: Option<usize>,
    /// Status message.
    pub message: String,
    /// Warnings of the method (merged points, local neighbourhoods, …).
    pub warnings: Vec<String>,
}

/// `true` if the points `(x[i], y[i])` are scattered rather than on a rectilinear grid: more
/// than twice as many grid cells (distinct X × distinct Y) as points. The same rule the
/// heatmap and contour plots use before they warn about irregular data.
pub fn is_scattered(x: &[f64], y: &[f64]) -> bool {
    let pts: Vec<(f64, f64)> = x
        .iter()
        .zip(y)
        .filter(|(a, b)| a.is_finite() && b.is_finite())
        .map(|(a, b)| (*a, *b))
        .collect();
    let distinct = |v: Vec<f64>| {
        let mut v = v;
        v.sort_unstable_by(f64::total_cmp);
        let tol = match (v.first(), v.last()) {
            (Some(a), Some(b)) => a.abs().max(b.abs()).max(b - a) * 1e-9,
            _ => 0.0,
        };
        let mut n = 0usize;
        let mut last: Option<f64> = None;
        for x in v {
            if last.is_none_or(|l| x - l > tol) {
                n += 1;
                last = Some(x);
            }
        }
        n
    };
    let nx = distinct(pts.iter().map(|p| p.0).collect());
    let ny = distinct(pts.iter().map(|p| p.1).collect());
    nx >= 2 && ny >= 2 && nx.saturating_mul(ny) > pts.len().saturating_mul(2)
}

/// Columns `[x, y, z]` of sheet `book` interpolated onto the grid `spec` with `method`
/// (rows up to the shortest of the three), as a new sheet `GriddedN` (the first free name in
/// the workbook) in XYZ long form; with the status message and the method's warnings. Does
/// not change the project.
pub(crate) fn grid_sheet(
    project: &Project,
    book: usize,
    [x, y, z]: [usize; 3],
    spec: &gridding::GridSpec,
    method: GridMethod,
    progress: Option<&novaplot_analysis::Progress<'_>>,
) -> OpResult<(Workbook, String, Vec<String>)> {
    let wb = &project.workbooks[book];
    let (cx, cy, cz) = (&wb.columns[x], &wb.columns[y], &wb.columns[z]);
    let (mut x, mut y, mut z) = (cx.to_f64_vec(), cy.to_f64_vec(), cz.to_f64_vec());
    let n = x.len().min(y.len()).min(z.len());
    x.truncate(n);
    y.truncate(n);
    z.truncate(n);
    let r = gridding::grid_xyz_with_progress(&x, &y, &z, spec, method.method(), progress)
        .map_err(|e| format!("Gridding failed: {e}."))?;
    let meta = |src: &Column, name: &str, role: ColumnRole| {
        let mut m = ColumnMeta::named(name);
        m.long_name = if src.meta.long_name.is_empty() {
            src.meta.short_name.clone()
        } else {
            src.meta.long_name.clone()
        };
        m.units = src.meta.units.clone();
        m.role = role;
        m
    };
    let (nx, ny) = (r.xs.len(), r.ys.len());
    let gx: Vec<f64> = (0..nx * ny).map(|k| r.xs[k % nx]).collect();
    let gy: Vec<f64> = (0..nx * ny).map(|k| r.ys[k / nx]).collect();
    let columns = vec![
        Column::from_f64(gx).with_meta(meta(cx, "x", ColumnRole::X)),
        Column::from_f64(gy).with_meta(meta(cy, "y", ColumnRole::Y)),
        Column::from_f64(r.z).with_meta(meta(cz, "z", ColumnRole::Z)),
    ];
    let taken: Vec<String> = project
        .sheets_of(book)
        .iter()
        .map(|&i| project.workbooks[i].sheet_name().to_owned())
        .collect();
    let sheet = (1..)
        .map(|k| format!("Gridded{k}"))
        .find(|s| !taken.contains(s))
        .expect("a free name");
    let mut new = empty_workbook(&sheet_address(wb.book_name(), &sheet));
    new.columns = columns;
    new.metadata = vec![
        ("source".into(), wb.name.clone()),
        ("analysis".into(), "Grid XYZ data".into()),
        ("method".into(), method.label().into()),
    ];
    let message = format!(
        "Gridded {} points ({}) onto {nx} × {ny} nodes in {}.",
        r.info.n_used,
        method.label(),
        new.name
    );
    Ok((new, message, r.info.warnings))
}

impl Project {
    /// The (sheet, X, Y, Z column indices) of a heatmap, contour or image plot whose X/Y
    /// data is scattered (see [`is_scattered`]), i.e. that has to be gridded first; `None`
    /// for other plots and for gridded data.
    pub fn scattered_field(&self, plot: &Plot) -> Option<(usize, usize, usize, usize)> {
        if !plot.kind.is_field() || plot.z_column.is_empty() || !plot.x_source.is_empty() {
            return None;
        }
        let s = self.source_index(&plot.source)?;
        let wb = &self.workbooks[s];
        let idx = |n: &str| wb.columns.iter().position(|c| c.meta.short_name == n);
        let (x, y, z) = (
            idx(&plot.x_column)?,
            idx(&plot.y_column)?,
            idx(&plot.z_column)?,
        );
        let xs = wb.columns[x].to_f64_vec();
        let ys = wb.columns[y].to_f64_vec();
        is_scattered(&xs, &ys).then_some((s, x, y, z))
    }
}

impl Session {
    /// Interpolates columns X, Y, Z of `spec.book` onto a regular `nx × ny` grid and writes it
    /// as a new sheet `GriddedN` of the same workbook in XYZ long form (columns x, y, z,
    /// `nx · ny` rows, x varying fastest), with `spec.plot` also a new graph of it; all one
    /// undo step. Makes the new sheet active.
    pub fn grid_xyz(&mut self, spec: &GridXyzSpec) -> OpResult<GridOutcome> {
        // The record refers to the sheet by id: a sheet added without one (or with a copied
        // one) gets its own now.
        let id = self.workbook(spec.book)?.doc.id;
        if id.is_unset() || self.project.sheet_pos(id) != Some(spec.book) {
            self.project.assign_ids();
        }
        let wb = self.workbook(spec.book)?;
        let col = |c: usize, what: &str| {
            wb.columns
                .get(c)
                .ok_or_else(|| format!("{what}: workbook {} has no column {}.", wb.name, c + 1))
        };
        let (cx, cy, cz) = (col(spec.x, "X")?, col(spec.y, "Y")?, col(spec.z, "Z")?);
        let plot = GridPlot::from_kind(spec.plot).ok_or_else(|| {
            format!(
                "Gridded data is plotted as contour, heatmap or image, not {}.",
                spec.plot.map_or("", |k| k.label())
            )
        })?;
        let options = GridOptions {
            plot,
            ..GridOptions::new(
                spec.method,
                spec.nx,
                spec.ny,
                spec.bounds,
                spec.mask_outside_hull,
            )
        };
        // Options are stored as JSON, which has no NaN or infinity: such bounds get the
        // library's error here.
        if spec
            .bounds
            .is_some_and(|b| b.iter().any(|v| !v.is_finite()))
        {
            let grid = gridding::GridSpec {
                nx: spec.nx,
                ny: spec.ny,
                bounds: spec.bounds,
                mask_outside_hull: spec.mask_outside_hull,
            };
            grid_sheet(
                &self.project,
                spec.book,
                [spec.x, spec.y, spec.z],
                &grid,
                spec.method,
                None,
            )?;
            return Err("Gridding failed: the grid bounds must be finite.".into());
        }
        let inputs = Inputs {
            sheet: wb.doc.id,
            columns: vec![
                cx.meta.short_name.clone(),
                cy.meta.short_name.clone(),
                cz.meta.short_name.clone(),
            ],
            x: None,
            range: None,
        };
        let options = serde_json::to_value(options).map_err(|e| e.to_string())?;
        // The graph (or the active sheet) comes from `GridXyzOp::after_apply`.
        let graphs = self.project.graphs.len();
        let out = self.run_operation("grid.xyz", inputs, options)?;
        let at = out.sheets[0];
        let graph = (self.project.graphs.len() > graphs).then(|| self.project.graphs.len() - 1);
        let mut message = out.message;
        if let Some(g) = graph {
            message.push_str(&format!(" Plotted it in {}.", self.project.graphs[g].name));
        }
        Ok(GridOutcome {
            sheet: at,
            graph,
            message,
            warnings: out.warnings,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::PlotSelection;

    /// A session with sheet `Pts`: 30 scattered points of z = x + 2y.
    fn session() -> Session {
        let n = 30;
        // Deterministic scatter (golden-ratio sequence).
        let x: Vec<f64> = (0..n)
            .map(|i| (i as f64 * 0.618_033_988_7).fract())
            .collect();
        let y: Vec<f64> = (0..n)
            .map(|i| (i as f64 * 0.754_877_666_2).fract())
            .collect();
        let z: Vec<f64> = x.iter().zip(&y).map(|(a, b)| a + 2.0 * b).collect();
        let mut wb = empty_workbook("Pts");
        let named = |n: &str, role| {
            let mut m = ColumnMeta::named(n);
            m.role = role;
            m
        };
        wb.columns = vec![
            Column::from_f64(x).with_meta(named("A", ColumnRole::X)),
            Column::from_f64(y).with_meta(named("B", ColumnRole::Y)),
            Column::from_f64(z).with_meta(named("C", ColumnRole::Y)),
        ];
        let mut p = Project::empty();
        p.workbooks.push(wb);
        Session::new(p)
    }

    /// The grid sheet holds nx × ny nodes, is one undo step and leaves a record of the
    /// `grid.xyz` operation; a second run makes the next sheet with its own record.
    #[test]
    fn writes_nx_ny_rows_as_one_undo_step_with_a_record() {
        let mut s = session();
        let before = s.project.clone();
        let steps = s.history.undo_steps();
        let mut spec = GridXyzSpec::new(0, 0, 1, 2);
        spec.nx = 7;
        spec.ny = 5;
        let out = s.grid_xyz(&spec).unwrap();
        assert_eq!(s.history.undo_steps(), steps + 1);
        assert_eq!(s.history.undo_label(), Some("Grid XYZ data"));
        assert!(
            out.message.starts_with(
                "Gridded 30 points (Thin-plate spline) onto 7 × 5 nodes in [Pts]Gridded1."
            ),
            "{}",
            out.message
        );
        let wb = &s.project.workbooks[out.sheet];
        let r = &s.project.operations[0];
        assert_eq!(r.op, "grid.xyz");
        assert_eq!(r.inputs.columns, ["A", "B", "C"]);
        assert!(r.outputs.is_empty());
        assert_eq!(r.output_sheets, [wb.doc.id]);
        assert_eq!(r.options["method"], "thin_plate_spline");
        assert_eq!(r.options["nx"], 7);
        assert_eq!(r.options["x_min"], serde_json::Value::Null);
        assert_eq!(wb.name, "[Pts]Gridded1");
        assert_eq!(wb.rows(), 35);
        let x = wb.columns[0].to_f64_vec();
        let y = wb.columns[1].to_f64_vec();
        let z = wb.columns[2].to_f64_vec();
        // x varies fastest; a thin-plate spline reproduces the plane z = x + 2y.
        assert!(x[1] > x[0] && y[7] > y[0] && y[1] == y[0]);
        for k in 0..35 {
            assert!((z[k] - (x[k] + 2.0 * y[k])).abs() < 1e-6, "{k}");
        }
        assert!(!is_scattered(&x, &y));
        assert_eq!(s.active_book, Some(out.sheet));
        s.execute("edit.undo").unwrap();
        assert_eq!(s.project, before);

        s.grid_xyz(&spec).unwrap();
        let out = s.grid_xyz(&spec).unwrap();
        assert_eq!(s.project.workbooks[out.sheet].name, "[Pts]Gridded2");
        assert_eq!(s.project.operations.len(), 2);
    }

    #[test]
    fn plots_the_grid_as_contour() {
        let mut s = session();
        let steps = s.history.undo_steps();
        let mut spec = GridXyzSpec::new(0, 0, 1, 2);
        spec.plot = Some(PlotKind::Contour);
        spec.mask_outside_hull = true;
        spec.method = GridMethod::Linear;
        let out = s.grid_xyz(&spec).unwrap();
        assert_eq!(
            s.history.undo_steps(),
            steps + 1,
            "sheet and graph: one step"
        );
        let g = out.graph.unwrap();
        let p = &s.project.graphs[g].layers[0].plots[0];
        assert_eq!(p.kind, PlotKind::Contour);
        assert_eq!(
            (
                p.x_column.as_str(),
                p.y_column.as_str(),
                p.z_column.as_str()
            ),
            ("x", "y", "z")
        );
        assert!(s.project.scattered_field(p).is_none());
        // The masked corners are empty.
        let z = s.project.workbooks[out.sheet].columns[2].to_f64_vec();
        assert!(z.iter().any(|v| v.is_nan()));
        let built = novaplot_plot::scene::build_scene(
            &s.project.graphs[g],
            &s.project,
            &novaplot_plot::scene::SceneOptions::default(),
        );
        assert!(built.warnings.is_empty(), "{:?}", built.warnings);
    }

    #[test]
    fn scattered_fields_are_detected() {
        let s = session();
        let p = s
            .project
            .selection_plots(&[PlotSelection::designated(0, &[1])], PlotKind::Contour, 0)
            .unwrap()
            .remove(0);
        assert_eq!(p.z_column, "C");
        assert_eq!(s.project.scattered_field(&p), Some((0, 0, 1, 2)));
        assert!(is_scattered(&[0.0, 1.0, 2.0], &[0.0, 1.0, 2.0]));
        assert!(!is_scattered(&[0.0, 1.0, 0.0, 1.0], &[0.0, 0.0, 1.0, 1.0]));
    }

    #[test]
    fn refuses_bad_input() {
        let mut s = session();
        let before = s.project.clone();
        let mut spec = GridXyzSpec::new(0, 0, 1, 9);
        assert!(s.grid_xyz(&spec).unwrap_err().contains("Z"));
        spec.z = 2;
        spec.nx = 1;
        assert!(s.grid_xyz(&spec).unwrap_err().contains("2 × 2"));
        spec.nx = 10;
        spec.plot = Some(PlotKind::Line);
        assert!(s.grid_xyz(&spec).is_err());
        spec.plot = None;
        spec.bounds = Some([1.0, 0.0, 0.0, 1.0]);
        assert!(s.grid_xyz(&spec).unwrap_err().contains("bounds"));
        assert!(s.grid_xyz(&GridXyzSpec::new(5, 0, 1, 2)).is_err());
        assert_eq!(s.project, before);
    }
}
