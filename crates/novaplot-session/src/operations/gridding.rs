//! Gridding of scattered XYZ data (MAT-03) onto a regular grid, written as a new sheet in XYZ
//! long form.

use novaplot_analysis::gridding::GridSpec;
use novaplot_core::props::TypeSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

use novaplot_plot::PlotKind;

use super::{Inputs, OpOutcome, Operation, Output, read_options, schema_of};
use crate::gridding_ops::{DEFAULT_GRID_SIZE, GridMethod, grid_sheet};
use crate::{OpResult, PlotRequest, PlotSelection, PlotTarget, Project, Session, XAssign};

/// What a new grid is plotted as, in a new graph made with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GridPlot {
    /// No graph.
    #[default]
    None,
    /// Contour plot.
    Contour,
    /// Heatmap.
    Heatmap,
    /// Image plot.
    Image,
}

novaplot_core::choice_enum!(GridPlot {
    None => ("none", "Don't plot"),
    Contour => ("contour", "Contour"),
    Heatmap => ("heatmap", "Heatmap"),
    Image => ("image", "Image"),
});

impl GridPlot {
    /// The plot kind, `None` for no graph.
    pub fn kind(self) -> Option<PlotKind> {
        match self {
            GridPlot::None => None,
            GridPlot::Contour => Some(PlotKind::Contour),
            GridPlot::Heatmap => Some(PlotKind::Heatmap),
            GridPlot::Image => Some(PlotKind::Image),
        }
    }

    /// The choice for plot kind `kind` (`None`: no graph); `None` for kinds that cannot show
    /// a grid.
    pub fn from_kind(kind: Option<PlotKind>) -> Option<Self> {
        match kind {
            None => Some(GridPlot::None),
            Some(PlotKind::Contour) => Some(GridPlot::Contour),
            Some(PlotKind::Heatmap) => Some(GridPlot::Heatmap),
            Some(PlotKind::Image) => Some(GridPlot::Image),
            Some(_) => None,
        }
    }
}

/// Options of [`GridXyzOp`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GridOptions {
    /// The interpolation method.
    pub method: GridMethod,
    /// Nodes along X (≥ 2).
    pub nx: i64,
    /// Nodes along Y (≥ 2).
    pub ny: i64,
    /// Left edge of the grid; all four edges or none (the data's bounding box).
    pub x_min: Option<f64>,
    /// Right edge of the grid.
    pub x_max: Option<f64>,
    /// Bottom edge of the grid.
    pub y_min: Option<f64>,
    /// Top edge of the grid.
    pub y_max: Option<f64>,
    /// Leave nodes outside the convex hull of the data empty.
    pub mask_outside_hull: bool,
    /// Also plot the new grid in a new graph (not when a result is changed in place).
    pub plot: GridPlot,
}

impl Default for GridOptions {
    fn default() -> Self {
        let n = DEFAULT_GRID_SIZE as i64;
        Self {
            method: GridMethod::default(),
            nx: n,
            ny: n,
            x_min: None,
            x_max: None,
            y_min: None,
            y_max: None,
            mask_outside_hull: false,
            plot: GridPlot::None,
        }
    }
}

novaplot_core::inspectable!(GridOptions, "Grid XYZ data", "Options of gridding scattered X, Y, Z data.", {
    essentials ["method", "nx", "ny", "mask_outside_hull", "plot"]
    props {
        method: "Method", "How the nodes are interpolated: thin-plate spline and kriging give smooth surfaces that extrapolate; linear and natural neighbour stay inside the convex hull of the data; nearest neighbour is blocky; inverse distance has flat spots at the data.", section = Data;
        nx: "Nodes along X", "Number of grid nodes along X, at least 2.", kind = novaplot_core::props::PropKind::Int { min: 2, max: 100_000 }, section = Data;
        ny: "Nodes along Y", "Number of grid nodes along Y, at least 2.", kind = novaplot_core::props::PropKind::Int { min: 2, max: 100_000 }, section = Data;
        x_min: "X min", "Left edge of the grid; empty: the bounding box of the data (give all four edges or none).", section = Advanced;
        x_max: "X max", "Right edge of the grid; empty: the bounding box of the data.", section = Advanced;
        y_min: "Y min", "Bottom edge of the grid; empty: the bounding box of the data.", section = Advanced;
        y_max: "Y max", "Top edge of the grid; empty: the bounding box of the data.", section = Advanced;
        mask_outside_hull: "Mask outside hull", "Leave the nodes outside the convex hull of the data empty.", section = Data;
        plot: "Plot", "Also plot the new grid in a new graph as contour, heatmap or image (one undo step with the new sheet). Changing a result in place keeps its graphs.", section = Data;
    }
    children {}
    lists {}
});

impl GridOptions {
    /// The options with `method`, `nx × ny` nodes, `bounds` (`[xmin, xmax, ymin, ymax]`,
    /// `None` = the data's bounding box) and masking.
    pub fn new(
        method: GridMethod,
        nx: usize,
        ny: usize,
        bounds: Option<[f64; 4]>,
        mask_outside_hull: bool,
    ) -> Self {
        let int = |v: usize| i64::try_from(v).unwrap_or(i64::MAX);
        let [x_min, x_max, y_min, y_max] = bounds.map_or([None; 4], |b| b.map(Some));
        Self {
            method,
            nx: int(nx),
            ny: int(ny),
            x_min,
            x_max,
            y_min,
            y_max,
            mask_outside_hull,
            plot: GridPlot::None,
        }
    }

    /// The grid of the analysis library.
    pub fn grid_spec(&self) -> OpResult<GridSpec> {
        // Negative counts become 0, which the library refuses with its own message.
        let size = |v: i64| usize::try_from(v).unwrap_or(0);
        let bounds = match (self.x_min, self.x_max, self.y_min, self.y_max) {
            (Some(a), Some(b), Some(c), Some(d)) => Some([a, b, c, d]),
            (None, None, None, None) => None,
            _ => {
                return Err(
                    "Give all four grid bounds, or none for the bounding box of the data.".into(),
                );
            }
        };
        Ok(GridSpec {
            nx: size(self.nx),
            ny: size(self.ny),
            bounds,
            mask_outside_hull: self.mask_outside_hull,
        })
    }
}

/// Interpolates columns X, Y, Z (`Inputs::columns = [x, y, z]`) onto a regular grid and writes
/// it as a new sheet `GriddedN` of the same workbook in XYZ long form (columns x, y, z,
/// `nx · ny` rows, x varying fastest).
pub struct GridXyzOp;

impl Operation for GridXyzOp {
    fn id(&self) -> &'static str {
        "grid.xyz"
    }
    fn label(&self) -> &'static str {
        "Grid XYZ data"
    }
    fn description(&self) -> &'static str {
        "Interpolate scattered X, Y, Z columns onto a regular grid, written as a new sheet in XYZ long form (for heatmap and contour plots)."
    }
    fn default_options(&self) -> Json {
        serde_json::to_value(GridOptions::default()).expect("options serialize")
    }
    fn options_schema(&self) -> TypeSchema {
        schema_of::<GridOptions>()
    }
    fn compute(&self, project: &Project, inputs: &Inputs, options: &Json) -> OpResult<Output> {
        self.compute_with(project, inputs, options, &Default::default())
    }
    fn compute_with(
        &self,
        project: &Project,
        inputs: &Inputs,
        options: &Json,
        progress: &crate::jobs::Progress,
    ) -> OpResult<Output> {
        progress.check()?;
        let o = read_options::<GridOptions>(options)?;
        let spec = o.grid_spec()?;
        let (_, cols, _) = inputs.resolve(project)?;
        let &[x, y, z] = cols.as_slice() else {
            return Err("Gridding needs three columns: X, Y and Z.".into());
        };
        let book = project
            .sheet_pos(inputs.sheet)
            .ok_or("The sheet of this operation no longer exists.")?;
        let (sheet, message, warnings) = progress.analysis(0.0, 1.0, |p| {
            grid_sheet(project, book, [x, y, z], &spec, o.method, Some(p))
        })?;
        Ok(Output {
            columns: Vec::new(),
            sheets: vec![sheet],
            message,
            warnings,
        })
    }
    /// Plots the new grid as asked for (option `plot`), else makes its sheet active.
    fn after_apply(
        &self,
        session: &mut Session,
        outcome: &OpOutcome,
        options: &Json,
    ) -> OpResult<()> {
        let o = read_options::<GridOptions>(options)?;
        let &[sheet, ..] = outcome.sheets.as_slice() else {
            return Ok(());
        };
        match o.plot.kind() {
            Some(kind) => {
                let sel = PlotSelection {
                    sheet,
                    ys: vec![1],
                    x: XAssign::Designated,
                };
                session.plot_selection(&[sel], &PlotRequest::new(kind, PlotTarget::NewGraph))?;
            }
            None => session.active_book = Some(sheet),
        }
        Ok(())
    }
}
