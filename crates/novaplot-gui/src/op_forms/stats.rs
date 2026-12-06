//! The Statistics menu on the operation pane (F-8, QOL-06): the statistical tests and models
//! (`stats.<test>`), the time series analyses (`timeseries.<kind>`) and the control charts
//! and process capability (`quality.<chart>`). Above the generated options the pane shows the
//! analysis of the menu entry's family, the data layout (sample columns, or indexed data: a
//! value column with its group columns) and the columns; the preview is the main table of the
//! report with its conclusion instead of a plot.

use egui::{RichText, Ui};
use novaplot_data::{Column, Value};
use novaplot_session::operations::{Output, analysis_of_op, analysis_op_id, operation};
use novaplot_session::{InputKind, StatFamily, StatTest, Workbook};
use serde_json::Value as Json;

use crate::commands::Cmd;

/// Largest number of rows of the main table the preview shows.
const PREVIEW_ROWS: usize = 4;

/// The family a Statistics command opens on the pane, and the analysis it preselects (one
/// command per time series analysis); `None` for other commands.
pub fn pane_analysis(cmd: Cmd) -> Option<(StatFamily, Option<StatTest>)> {
    Some(match cmd {
        Cmd::StatsHypothesis => (StatFamily::Hypothesis, None),
        Cmd::StatsAnova => (StatFamily::Anova, None),
        Cmd::StatsNonparametric => (StatFamily::Nonparametric, None),
        Cmd::StatsCorrelation => (StatFamily::Correlation, None),
        Cmd::StatsDistribution => (StatFamily::Distribution, None),
        Cmd::StatsMultivariate => (StatFamily::Multivariate, None),
        Cmd::StatsSurvival => (StatFamily::Survival, None),
        Cmd::StatsAutocorrelation => (StatFamily::TimeSeries, Some(StatTest::Autocorrelation)),
        Cmd::StatsArima => (StatFamily::TimeSeries, Some(StatTest::Arima)),
        Cmd::StatsSmoothing => (StatFamily::TimeSeries, Some(StatTest::ExpSmoothing)),
        Cmd::StatsDecomposition => (StatFamily::TimeSeries, Some(StatTest::Decomposition)),
        Cmd::StatsUnitRoot => (StatFamily::TimeSeries, Some(StatTest::UnitRoot)),
        Cmd::StatsControlChart => (StatFamily::ControlCharts, None),
        Cmd::StatsCapability => (StatFamily::Capability, None),
        _ => return None,
    })
}

/// Whether operation `op` is an analysis of the Statistics menu (drawn by this form).
pub fn is_analysis(op: &str) -> bool {
    analysis_of_op(op).is_some()
}

/// The analyses of `family` that are operations, in menu order.
pub fn pane_tests(family: StatFamily) -> Vec<StatTest> {
    family
        .tests()
        .into_iter()
        .filter(|&t| analysis_op_id(t).is_some())
        .collect()
}

/// Whether column `c` holds numbers.
fn is_numeric(c: &Column) -> bool {
    c.analysis_values().iter().any(|v| v.is_finite())
}

/// Whether the options say the input is indexed data.
fn indexed(options: &Json) -> bool {
    options
        .get("indexed")
        .and_then(Json::as_bool)
        .unwrap_or(false)
}

/// Number of group columns of indexed data for `kind`.
fn group_count(kind: InputKind) -> usize {
    if matches!(kind, InputKind::TwoFactors | InputKind::Repeated) {
        2
    } else {
        1
    }
}

/// Makes `columns` and the `indexed` option suit `test`: indexed data for the two-way ANOVA,
/// columns for the tests that take only columns, and for indexed data the value column
/// followed by the right number of group columns (text columns first). Returns whether the
/// input is indexed.
pub fn fit_layout(
    wb: &Workbook,
    test: StatTest,
    columns: &mut Vec<String>,
    options: &mut Json,
) -> bool {
    let kind = test.input();
    let on = match kind {
        InputKind::TwoFactors => true,
        k if k.columns_only() => false,
        _ => indexed(options),
    };
    if let Some(v) = options.get_mut("indexed")
        && v.as_bool() != Some(on)
    {
        *v = Json::Bool(on);
    }
    let n = 1 + group_count(kind);
    if on && columns.len() != n {
        let short = |c: &Column| c.meta.short_name.clone();
        let numeric = |name: &String| wb.column(name).is_some_and(is_numeric);
        let values = columns
            .iter()
            .find(|c| numeric(c))
            .cloned()
            .or_else(|| wb.columns.iter().find(|c| is_numeric(c)).map(short))
            .unwrap_or_default();
        // Groups: the text columns, then the other columns, in sheet order.
        let mut groups: Vec<String> = wb
            .columns
            .iter()
            .filter(|c| !is_numeric(c))
            .chain(wb.columns.iter().filter(|c| is_numeric(c)))
            .map(short)
            .filter(|c| *c != values)
            .take(n - 1)
            .collect();
        while groups.len() < n - 1 {
            groups.push(values.clone());
        }
        *columns = std::iter::once(values).chain(groups).collect();
    }
    on
}

/// What the columns of raw data mean for `test`, shown above the column list.
fn raw_hint(test: StatTest) -> &'static str {
    match test.input() {
        InputKind::One => "Pick one column.",
        InputKind::Two => "Pick two columns (the samples to compare).",
        InputKind::Paired => "Pick two columns with the paired values in the same rows.",
        InputKind::OneOrPaired => "Pick one column, or two paired columns.",
        InputKind::Groups => "Pick two or more columns, one per group.",
        InputKind::Repeated => "Pick the condition columns (one row per subject).",
        InputKind::TwoFactors => "Needs indexed data.",
        InputKind::Variables => "Pick two or more columns (variables).",
        InputKind::Partial => "Pick X, Y, then the control variables, in this order.",
        InputKind::EachSample => "Pick the columns to test (each on its own).",
        InputKind::Categories => "Pick two columns of categories (rows, then columns).",
        InputKind::Classified => "Pick the variables, then the class column last.",
        InputKind::Scores => {
            "Pick the score column(s) (higher = positive), then the class label column last."
        }
        InputKind::Survival => {
            "Pick time, event (1 = event, 0 = censored) and optionally a group column, in this order."
        }
        InputKind::Individuals => "Pick one column of values in time order.",
        InputKind::Subgroups => {
            "Pick one column (cut into subgroups of the subgroup size) or one column per subgroup."
        }
        InputKind::Counts if test == StatTest::CChart => "Pick one column of defect counts.",
        InputKind::Counts if test == StatTest::NpChart => {
            "Pick the counts, then the constant sample sizes, or set Subgroup size."
        }
        InputKind::Counts => "Pick the counts, then the sample sizes.",
    }
}

/// Switches the pane from operation `op` to the operation of `test`: the options both share
/// keep their values, the others start at the new operation's defaults.
fn switch_test(op: &mut String, options: &mut Json, test: StatTest) {
    let Some(id) = analysis_op_id(test) else {
        return;
    };
    let Ok(new) = operation(id) else {
        return;
    };
    let mut fresh = new.default_options();
    if let (Some(f), Some(old)) = (fresh.as_object_mut(), options.as_object()) {
        for (k, v) in old {
            if f.contains_key(k) {
                f.insert(k.clone(), v.clone());
            }
        }
    }
    *op = id.to_owned();
    *options = fresh;
}

/// The inputs of a statistics operation in the pane: the analysis (of the family of `op`),
/// the data layout and the columns of sheet `wb`. Changes `op`, `columns` and `options` (the
/// `indexed` option); `record`: the pane changes a result, whose analysis and inputs stay.
/// Returns whether something changed.
pub fn inputs_ui(
    ui: &mut Ui,
    wb: &Workbook,
    op: &mut String,
    columns: &mut Vec<String>,
    options: &mut Json,
    record: bool,
) -> bool {
    let Some(mut test) = analysis_of_op(op) else {
        return false;
    };
    let mut changed = false;
    let name = |c: &str| {
        wb.column(c).map_or(c.to_owned(), |col| {
            format!("{} ({})", col.meta.display_name(), col.meta.short_name)
        })
    };
    ui.add_enabled_ui(!record, |ui| {
        egui::Grid::new("op_stats_inputs")
            .num_columns(2)
            .spacing([12.0, 6.0])
            .show(ui, |ui| {
                ui.label(match test.family() {
                    StatFamily::TimeSeries | StatFamily::Capability => "Analysis",
                    StatFamily::ControlCharts => "Chart",
                    _ => "Test",
                });
                let mut picked = test;
                egui::ComboBox::from_id_salt("op_stats_test")
                    .selected_text(test.label())
                    .show_ui(ui, |ui| {
                        for t in pane_tests(test.family()) {
                            ui.selectable_value(&mut picked, t, t.label());
                        }
                    });
                ui.end_row();
                if picked != test {
                    switch_test(op, options, picked);
                    test = picked;
                    changed = true;
                }
                let kind = test.input();
                if options.get("indexed").is_some() && !kind.columns_only() {
                    ui.label("Data");
                    ui.horizontal(|ui| {
                        let mut on = indexed(options);
                        ui.add_enabled_ui(kind != InputKind::TwoFactors, |ui| {
                            ui.radio_value(&mut on, false, "Columns").on_hover_text(
                                "Raw layout: each column is one sample, group, condition or variable.",
                            );
                        });
                        ui.radio_value(&mut on, true, "Indexed").on_hover_text(
                            "One column of values and a group column (text or numbers) saying which group each value belongs to.",
                        );
                        if on != indexed(options) {
                            options["indexed"] = Json::Bool(on);
                            if !on {
                                columns.retain(|c| wb.column(c).is_some_and(is_numeric));
                            }
                            changed = true;
                        }
                    });
                    ui.end_row();
                }
                let before = columns.clone();
                if fit_layout(wb, test, columns, options) {
                    let labels: &[&str] = match kind {
                        InputKind::TwoFactors => &["Values", "Factor A", "Factor B"],
                        InputKind::Repeated => &["Values", "Subject", "Condition"],
                        InputKind::Subgroups => &["Values", "Subgroup"],
                        _ => &["Values", "Groups"],
                    };
                    for (k, c) in columns.iter_mut().enumerate() {
                        ui.label(labels.get(k).copied().unwrap_or(""));
                        egui::ComboBox::from_id_salt(("op_stats_column", k))
                            .selected_text(name(c))
                            .show_ui(ui, |ui| {
                                for col in &wb.columns {
                                    let short = &col.meta.short_name;
                                    ui.selectable_value(c, short.clone(), name(short));
                                }
                            });
                        ui.end_row();
                    }
                } else {
                    ui.label("Columns");
                    ui.label(RichText::new(raw_hint(test)).weak());
                    ui.end_row();
                    ui.label("");
                    ui.vertical(|ui| {
                        for col in &wb.columns {
                            let short = &col.meta.short_name;
                            let pos = columns.iter().position(|k| k == short);
                            let mut on = pos.is_some();
                            let label = match pos {
                                Some(p) => format!("{}. {}", p + 1, name(short)),
                                None => name(short),
                            };
                            if ui.checkbox(&mut on, label).changed() {
                                match pos {
                                    Some(p) => {
                                        columns.remove(p);
                                    }
                                    None => columns.push(short.clone()),
                                }
                            }
                        }
                    });
                    ui.end_row();
                }
                changed |= *columns != before;
            });
    });
    changed
}

/// The text of cell `row` of `c` in the preview (empty for a missing cell).
fn cell(c: &Column, row: usize) -> String {
    match c.get(row) {
        Ok(Value::F64(v)) if v.is_finite() => novaplot_session::format_number(v),
        Ok(Value::F64(_) | Value::Missing) | Err(_) => String::new(),
        Ok(v) => v.to_string(),
    }
}

/// The preview of a statistics operation: the main table of its report (the statistic, p
/// and the other key numbers) and the conclusion.
pub fn preview_ui(ui: &mut Ui, out: &Output) {
    let Some(report) = out.sheets.first() else {
        return;
    };
    let title = report
        .columns
        .first()
        .map_or(String::new(), |c| c.meta.comments.clone());
    let main: Vec<&Column> = report
        .columns
        .iter()
        .take_while(|c| c.meta.comments == title && c.meta.long_name != "Conclusion")
        .collect();
    let rows = (0..PREVIEW_ROWS)
        .take_while(|&r| main.iter().any(|c| !cell(c, r).is_empty()))
        .count();
    ui.label(RichText::new(&title).strong());
    // Transposed to fit the pane: one line per quantity, one column per row of the table
    // (headed by its label when the first column is the row labels).
    let labelled = main
        .first()
        .is_some_and(|c| c.meta.role == novaplot_data::ColumnRole::Label);
    egui::ScrollArea::horizontal()
        .id_salt("op_stats_preview")
        .show(ui, |ui| {
            egui::Grid::new("op_stats_preview_grid")
                .striped(true)
                .spacing([10.0, 3.0])
                .show(ui, |ui| {
                    if labelled && rows > 1 {
                        ui.label("");
                        for r in 0..rows {
                            ui.label(RichText::new(cell(main[0], r)).strong());
                        }
                        ui.end_row();
                    }
                    for c in main.iter().skip(usize::from(labelled && rows > 1)) {
                        if (0..rows).all(|r| cell(c, r).is_empty()) {
                            continue;
                        }
                        ui.label(&c.meta.long_name);
                        for r in 0..rows {
                            ui.label(cell(c, r));
                        }
                        ui.end_row();
                    }
                });
        });
    let conclusion = report
        .metadata
        .iter()
        .find(|(k, _)| k == "conclusion")
        .map_or("", |(_, v)| v.as_str());
    if !conclusion.is_empty() {
        ui.label(conclusion);
    }
    for w in &out.warnings {
        ui.label(RichText::new(w).color(ui.visuals().warn_fg_color));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use novaplot_session::{Project, Session};

    /// Every Statistics command opens an analysis that is an operation; the time series
    /// commands preselect theirs.
    #[test]
    fn statistics_commands_open_operations() {
        for c in crate::commands::COMMANDS {
            let Some((family, test)) = pane_analysis(c.cmd) else {
                continue;
            };
            assert!(c.id.starts_with("statistics."), "{}", c.id);
            assert!(!pane_tests(family).is_empty(), "{family:?}");
            if let Some(t) = test {
                assert_eq!(t.family(), family);
                assert_eq!(c.submenu(), Some("Time series"), "{}", c.id);
            }
        }
        for f in StatFamily::ALL {
            let on_pane = crate::commands::COMMANDS
                .iter()
                .any(|c| pane_analysis(c.cmd).is_some_and(|(g, _)| g == f));
            assert!(on_pane, "{f:?}");
            assert_eq!(
                pane_tests(f),
                f.tests(),
                "{f:?}: every analysis on the pane"
            );
        }
    }

    /// Indexed data for the two-way ANOVA: values and two factor columns; columns only for
    /// the correlation.
    #[test]
    fn layouts_suit_the_test() {
        let s = Session::new(Project::demo());
        let wb = &s.project.workbooks[0];
        let mut options = operation("stats.anova_two_way").unwrap().default_options();
        let mut columns = vec![wb.columns[1].meta.short_name.clone()];
        assert!(fit_layout(
            wb,
            StatTest::AnovaTwoWay,
            &mut columns,
            &mut options
        ));
        assert_eq!(columns.len(), 3);
        assert_eq!(options["indexed"], true);
        let mut options = operation("stats.correlation").unwrap().default_options();
        assert!(!fit_layout(
            wb,
            StatTest::Correlation,
            &mut columns,
            &mut options
        ));
        assert_eq!(columns.len(), 3);
    }
}
