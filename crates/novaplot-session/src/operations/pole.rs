//! Recorded corrections of pole figures. The first input is the intensity so the operation
//! inserts its result beside the measured values. The remaining inputs are χ and φ.

use novaplot_analysis::xrd::pole::{Background, Defocusing, correct};
use novaplot_core::props::TypeSchema;
use novaplot_data::ColumnRole;
use novaplot_plot::{AngleUnit, Plot, PlotKind};
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

use super::{ColKey, Inputs, OpOutcome, Operation, Output, read_options, schema_of};
use crate::signal_ops::data_column;
use crate::{OpResult, PlotRequest, PlotTarget, Project, Session};

#[derive(Clone, Copy, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum BackgroundMode {
    #[default]
    None,
    Constant,
    Column,
}

novaplot_core::choice_enum!(BackgroundMode {
    None => ("none", "None"),
    Constant => ("constant", "Constant"),
    Column => ("column", "Off-peak column"),
});

#[derive(Clone, Copy, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum DefocusingMode {
    #[default]
    None,
    Curve,
    Cosine,
}

novaplot_core::choice_enum!(DefocusingMode {
    None => ("none", "None"),
    Curve => ("curve", "Reference curve"),
    Cosine => ("cosine", "Cosine model"),
});

#[derive(Serialize, Deserialize)]
#[serde(default)]
struct PoleOptions {
    background: BackgroundMode,
    background_value: f64,
    background_column: String,
    defocusing: DefocusingMode,
    curve_column: String,
    exponent: f64,
    symmetry_fold: i64,
    phi_radians: bool,
    plot: bool,
}

impl Default for PoleOptions {
    fn default() -> Self {
        Self {
            background: BackgroundMode::None,
            background_value: 0.0,
            background_column: String::new(),
            defocusing: DefocusingMode::None,
            curve_column: String::new(),
            exponent: 1.0,
            symmetry_fold: 1,
            phi_radians: false,
            plot: false,
        }
    }
}

novaplot_core::inspectable!(PoleOptions, "Pole figure corrections", "Correct pole figure intensities.", {
    essentials ["background", "defocusing", "symmetry_fold", "plot"]
    props {
        background: "Background", "Subtract a constant or an off-peak measurement before defocusing correction.", section = Data;
        background_value: "Constant background", "Counts to subtract at every measured direction.", section = Advanced;
        background_column: "Off-peak column", "Short name of the background column in this sheet, measured at the same directions in the same row order.", section = Advanced;
        defocusing: "Defocusing", "Divide by a random reference response or a power of cos(χ).", section = Data;
        curve_column: "Reference column", "Short name of the column holding positive relative intensity factors from a random reference. Place factors alongside the corresponding χ values. Repeats at one tilt are averaged and intermediate tilts are linearly interpolated. Tilts outside the reference range are left blank.", section = Advanced;
        exponent: "Cosine exponent", "Nonnegative power p in the divisor cos(χ)ᵖ. For positive p, tilts of 90° and above are left blank.", section = Advanced;
        symmetry_fold: "Symmetry fold", "Average observations at the same χ whose φ values differ by multiples of 360°/n. Use 1 for no averaging or 6 for sixfold symmetry.", kind = novaplot_core::props::PropKind::Int { min: 1, max: i64::MAX }, section = Data;
        phi_radians: "φ in radians", "Read azimuth in radians. The tilt χ is always in degrees.", section = Advanced;
        plot: "Plot polar map", "Create a polar map of the corrected intensity. Find pole reads this column and rerunning the record updates the map.", section = Data;
    }
    children {}
    lists {}
});

pub(super) struct PoleCorrectOp;

impl Operation for PoleCorrectOp {
    fn id(&self) -> &'static str {
        "xrd.pole_correct"
    }
    fn label(&self) -> &'static str {
        "Correct pole figure"
    }
    fn description(&self) -> &'static str {
        "Select intensity, tilt χ and azimuth φ, in that order. Write a corrected intensity column using background subtraction, defocusing correction and φ symmetry averaging."
    }
    fn default_options(&self) -> Json {
        serde_json::to_value(PoleOptions::default()).expect("options serialize")
    }
    fn options_schema(&self) -> TypeSchema {
        schema_of::<PoleOptions>()
    }
    fn option_relevant(&self, options: &Json, key: &str) -> bool {
        match key {
            "background_value" => options["background"] == "constant",
            "background_column" => options["background"] == "column",
            "curve_column" => options["defocusing"] == "curve",
            "exponent" => options["defocusing"] == "cosine",
            _ => true,
        }
    }
    fn watched(&self, project: &Project, inputs: &Inputs, options: &Json) -> Vec<ColKey> {
        let Some(sheet) = project.sheet(inputs.sheet) else {
            return Vec::new();
        };
        ["background_column", "curve_column"]
            .iter()
            .filter(|key| self.option_relevant(options, key))
            .filter_map(|key| options[key].as_str())
            .map(|column| ColKey::new(&sheet.name, column))
            .collect()
    }
    fn compute(&self, project: &Project, inputs: &Inputs, options: &Json) -> OpResult<Output> {
        let o: PoleOptions = read_options(options)?;
        let (sheet, cols, _) = inputs.resolve(project)?;
        let &[i, chi, phi] = cols.as_slice() else {
            return Err("Select three columns in order: intensity, χ and φ.".into());
        };
        if i == chi || i == phi || chi == phi {
            return Err("Select distinct columns for intensity, χ and φ.".into());
        }
        let auxiliary = |name: &str| {
            let index = sheet
                .columns
                .iter()
                .position(|c| c.meta.short_name == name)
                .ok_or_else(|| format!("Worksheet {} has no column '{name}'.", sheet.name))?;
            Ok::<_, String>(sheet.counted_values(index))
        };
        let bg;
        let background = match o.background {
            BackgroundMode::None => Background::Constant(0.0),
            BackgroundMode::Constant => Background::Constant(o.background_value),
            BackgroundMode::Column => {
                bg = auxiliary(&o.background_column)?;
                Background::Column(&bg)
            }
        };
        let factors;
        let defocusing = match o.defocusing {
            DefocusingMode::None => Defocusing::None,
            DefocusingMode::Cosine => Defocusing::Cosine(o.exponent),
            DefocusingMode::Curve => {
                factors = auxiliary(&o.curve_column)?;
                Defocusing::Curve(&factors)
            }
        };
        let mut azimuth = sheet.counted_values(phi);
        if o.phi_radians {
            azimuth.iter_mut().for_each(|p| *p = p.to_degrees());
        }
        let values = correct(
            &sheet.counted_values(chi),
            &azimuth,
            &sheet.counted_values(i),
            background,
            defocusing,
            usize::try_from(o.symmetry_fold).unwrap_or(0),
        )?;
        let meta = &sheet.columns[i].meta;
        let column = data_column(
            0,
            "Corrected intensity",
            &meta.units,
            ColumnRole::Z,
            &format!(
                "Pole figure corrected from {}!{}.",
                sheet.name, meta.short_name
            ),
            values,
        );
        Ok(Output {
            columns: vec![column],
            message: "Wrote corrected pole figure intensities to column {columns}.".into(),
            ..Output::default()
        })
    }
    fn after_apply(
        &self,
        session: &mut Session,
        outcome: &OpOutcome,
        options: &Json,
    ) -> OpResult<()> {
        let o: PoleOptions = read_options(options)?;
        if o.plot {
            let record = &session.project.operations[outcome.record];
            let [_, chi, phi] = record.inputs.columns.as_slice() else {
                return Err("A pole figure needs intensity, χ and φ columns.".into());
            };
            let sheet = &session.project.workbooks[outcome.sheet];
            let mut plot = Plot::new(&sheet.name, phi, chi, 0).with_kind(PlotKind::PolarMap);
            plot.z_column.clone_from(&record.outputs[0]);
            plot.in_legend = false;
            let placed = session.place_plots(
                vec![plot],
                &PlotRequest::new(PlotKind::PolarMap, PlotTarget::NewGraph),
            )?;
            session.project.graphs[placed.graph].layers[0]
                .polar
                .angle
                .unit = if o.phi_radians {
                AngleUnit::Radians
            } else {
                AngleUnit::Degrees
            };
        }
        Ok(())
    }
}
