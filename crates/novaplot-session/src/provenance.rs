//! Where a result came from (O-1): the operation that made a column, a sheet or the data of a
//! curve, with its options as text, so the inspector, tooltips and MCP can show "Made by …"
//! next to the result and offer to change or re-run it.
//!
//! The sources are the operation records of F-4 ([`crate::operations::OperationRecord`]) and,
//! for fitted curves, the parameter summary in the fit report sheet.

use novaplot_core::props::{PropKind, TypeSchema};
use serde_json::Value as Json;

use crate::Session;
use crate::operations::{Mode, OperationRecord, operation};

/// How a result was made, for people.
#[derive(Debug, Clone, PartialEq)]
pub struct Provenance {
    /// What made it: the operation's label ("Smoothing"), or "Fit: Gauss".
    pub label: String,
    /// The input, as `Sheet!Column` (with the X range if one was used).
    pub input: String,
    /// Primary source sheet, including the source of a fit saved before operation records.
    pub source_sheet: Option<crate::DocId>,
    /// The settings that mattered, as (label, value) in the order of the options form.
    pub settings: Vec<(String, String)>,
    /// The record in [`crate::Project::operations`], when the result can be changed and run
    /// again through it.
    pub record: Option<usize>,
    /// Whether the record produced a curve that can be evaluated.
    pub evaluate: bool,
    /// When the record runs again (`None` without a record).
    pub mode: Option<Mode>,
}

impl Provenance {
    /// Worksheets and columns read by the analysis, including additional fit datasets.
    pub fn sources(&self, project: &crate::Project) -> Vec<(crate::DocId, Vec<String>)> {
        if let Some(record) = self.record.and_then(|i| project.operations.get(i)) {
            let (columns, sheets) = crate::operations::record_inputs(project, record);
            return sheets
                .into_iter()
                .filter_map(|name| {
                    let id = project.source_sheet(&name)?.doc.id;
                    Some((
                        id,
                        columns
                            .iter()
                            .filter(|c| c.book == name)
                            .map(|c| c.column.clone())
                            .collect(),
                    ))
                })
                .collect();
        }
        self.source_sheet
            .map(|id| vec![(id, Vec::new())])
            .unwrap_or_default()
    }

    /// One line for tooltips and lists: "Smooth of Data!B (Method: Savitzky–Golay, …)".
    pub fn summary(&self) -> String {
        let mut s = format!("{} of {}", self.label, self.input);
        if !self.settings.is_empty() {
            let parts: Vec<String> = self
                .settings
                .iter()
                .map(|(k, v)| format!("{k}: {v}"))
                .collect();
            s.push_str(&format!(" ({})", parts.join(", ")));
        }
        s
    }
}

/// A value of the options as text: a choice by its label, numbers with up to 6 significant
/// digits, `on`/`off` for switches. `None` for values that do not read as one line.
fn value_text(kind: PropKind, v: &Json) -> Option<String> {
    Some(match v {
        Json::Bool(b) => if *b { "on" } else { "off" }.to_owned(),
        Json::Number(n) => novaplot_data::display::format_auto(n.as_f64()?, 6),
        Json::String(s) => match kind {
            PropKind::Choice(choices) => choices
                .iter()
                .find(|(k, _)| *k == s.trim())
                .map_or(s.clone(), |(_, label)| (*label).to_owned()),
            _ if s.is_empty() => return None,
            _ => s.clone(),
        },
        Json::Null => "auto".to_owned(),
        _ => return None,
    })
}

/// The options of `record` that matter, with labels from the operation's schema.
fn settings(
    schema: &TypeSchema,
    relevant: impl Fn(&str) -> bool,
    options: &Json,
) -> Vec<(String, String)> {
    schema
        .props
        .iter()
        .filter(|p| relevant(p.key))
        .filter_map(|p| {
            let text = value_text(p.kind, options.get(p.key)?)?;
            Some((p.label.to_owned(), format!("{text}{}", p.int_suffix)))
        })
        .collect()
}

impl Session {
    /// How record `index` made its result.
    pub fn record_provenance(&self, index: usize) -> Option<Provenance> {
        let r: &OperationRecord = self.project.operations.get(index)?;
        let op = operation(&r.op).ok()?;
        let wb = self.project.sheet(r.inputs.sheet);
        let sheet = wb.map_or("(deleted sheet)", |w| w.name.as_str());
        let mut input = format!("{sheet}!{}", r.inputs.columns.join(", "));
        if let Some([lo, hi]) = r.inputs.range {
            input.push_str(&format!(
                " for X from {} to {}",
                novaplot_data::display::format_auto(lo, 6),
                novaplot_data::display::format_auto(hi, 6)
            ));
        }
        Some(Provenance {
            evaluate: crate::operations::fit_evaluate::can_evaluate(r),
            label: op.label().to_owned(),
            source_sheet: Some(r.inputs.sheet),
            input,
            settings: settings(
                &op.options_schema(),
                |k| op.option_relevant(&r.options, k),
                &r.options,
            ),
            record: Some(index),
            mode: Some(r.mode),
        })
    }

    /// How column `column` of sheet `sheet` was made, if an analysis made it (or the whole
    /// sheet).
    pub fn column_provenance(&self, sheet: usize, column: usize) -> Option<Provenance> {
        self.record_provenance(self.record_of_column(sheet, column)?)
    }

    /// The analyses whose results are in sheet `sheet`: those that made the sheet first, then
    /// those that added columns to it.
    pub fn sheet_provenance(&self, sheet: usize) -> Vec<Provenance> {
        let Some(id) = self.project.workbooks.get(sheet).map(|w| w.doc.id) else {
            return Vec::new();
        };
        let ops = &self.project.operations;
        let made = (0..ops.len()).filter(|&i| ops[i].output_sheets.contains(&id));
        let added =
            (0..ops.len()).filter(|&i| ops[i].inputs.sheet == id && !ops[i].outputs.is_empty());
        made.chain(added)
            .filter_map(|i| self.record_provenance(i))
            .collect()
    }

    /// How the data of plot `plot` in layer `layer` of graph `graph` were made: the fit of a
    /// fitted curve, else the analysis that made its Y column (or its sheet).
    pub fn plot_provenance(&self, graph: usize, layer: usize, plot: usize) -> Option<Provenance> {
        if let Ok(fit) = self.kept_fit(graph, layer, plot) {
            let s = &fit.summary;
            let plot = fit
                .source
                .and_then(|(g, l, p)| self.project.graphs.get(g)?.layers.get(l)?.plots.get(p));
            let input = plot
                .map(|src| format!("{}!{}", src.source, src.y_column))
                .unwrap_or_else(|| "(curve removed)".to_owned());
            let mut settings: Vec<(String, String)> = s
                .parameters
                .iter()
                .enumerate()
                .map(|(i, p)| {
                    let mut value = novaplot_data::display::format_auto(p.value, 6);
                    if let Some(unit) = s.units.get(i).filter(|u| !u.is_empty()) {
                        value.push(' ');
                        value.push_str(unit);
                    }
                    (p.name.clone(), value)
                })
                .collect();
            settings.push((
                "R²".to_owned(),
                novaplot_data::display::format_auto(s.r_squared, 6),
            ));
            let record = self.fit_record_of_report(fit.report);
            return Some(Provenance {
                evaluate: record.is_some_and(|i| self.fit_evaluation_target(i).is_some()),
                label: format!("Fit: {}", s.function),
                source_sheet: plot
                    .and_then(|src| self.project.source_sheet(&src.source))
                    .map(|wb| wb.doc.id),
                input,
                settings,
                record,
                mode: record.map(|i| self.project.operations[i].mode),
            });
        }
        let p = self
            .project
            .graphs
            .get(graph)?
            .layers
            .get(layer)?
            .plots
            .get(plot)?;
        let sheet = self.project.source_index(&p.source)?;
        let column = self.project.workbooks[sheet]
            .columns
            .iter()
            .position(|c| c.meta.short_name == p.y_column)?;
        self.column_provenance(sheet, column)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::operations::Inputs;
    use crate::{Project, Workbook};
    use novaplot_data::{Column, ColumnRole};

    fn session() -> Session {
        let mut x = Column::from_f64((0..40).map(f64::from).collect::<Vec<_>>());
        x.meta.short_name = "A".into();
        x.meta.role = ColumnRole::X;
        let mut y = Column::from_f64((0..40).map(|i| f64::from(i).sin()).collect::<Vec<_>>());
        y.meta.short_name = "B".into();
        Session::new(Project {
            workbooks: vec![Workbook {
                name: "Data".into(),
                columns: vec![x, y],
                metadata: Vec::new(),
                sheet: String::new(),
                doc: Default::default(),
                view: Default::default(),
            }]
            .into(),
            ..Project::default()
        })
    }

    #[test]
    fn a_smoothed_column_says_how_it_was_made() {
        let mut s = session();
        let id = s.project.workbooks[0].doc.id;
        let out = s
            .run_operation(
                "smooth",
                Inputs::column(id, "B"),
                serde_json::json!({ "method": "moving_average", "window": 5 }),
            )
            .unwrap();
        let col = out.columns[0];
        let p = s.column_provenance(0, col).expect("recorded");
        assert_eq!(p.label, "Smooth");
        assert_eq!(p.input, "Data!B");
        assert_eq!(p.record, Some(out.record));
        assert_eq!(p.mode, Some(Mode::Auto));
        assert!(
            p.settings
                .iter()
                .any(|(k, v)| k == "Window size" && v == "5 points"),
            "{:?}",
            p.settings
        );
        assert!(
            p.summary().starts_with("Smooth of Data!B ("),
            "{}",
            p.summary()
        );
        // The source column was not made by an analysis.
        assert!(s.column_provenance(0, 1).is_none());
        assert_eq!(s.sheet_provenance(0), vec![p]);
    }

    #[test]
    fn a_fitted_curve_lists_its_parameters_with_units() {
        let mut s = Session::new(Project::demo());
        let request = crate::FitRequest {
            function: "Gauss".into(),
            ..Default::default()
        };
        s.fit_plot(0, 0, 1, &request).unwrap();
        let p = s.plot_provenance(0, 0, 3).expect("a kept fit");
        assert_eq!(p.label, "Fit: Gauss");
        // The demo's X is in s and Y in mV.
        let value = |name: &str| {
            p.settings
                .iter()
                .find(|(k, _)| k == name)
                .map(|(_, v)| v.clone())
                .unwrap()
        };
        assert!(value("xc").ends_with(" s"), "{:?}", p.settings);
        assert!(value("y0").ends_with(" mV"), "{:?}", p.settings);
        assert!(value("A").ends_with(" mV·s"), "{:?}", p.settings);
        // R² has no unit.
        assert!(!value("R²").contains(' '), "{:?}", p.settings);
    }
}
