//! Exclusion rules, validation choices and diagnostic plots for the fit workbench.

use egui::{ComboBox, RichText, Stroke, Ui, pos2, vec2};
use novaplot_session::fit_compare::{ExclusionKind, ExclusionRule, FitContour, ValidationSource};
use novaplot_session::fit_workbench::{FitTarget, FitWorkbench};
use novaplot_session::{FitTrial, Project, format_number as fmt};

use crate::fit_view::FitEvent;
use crate::theme::tokens;

pub(super) fn data(ui: &mut Ui, w: &FitWorkbench, project: &Project) -> Option<FitEvent> {
    let mut request = w.request.clone();
    let mut changed = false;
    ui.collapsing("Exclusion rules", |ui| {
        let mut remove = None;
        for (i, rule) in request.comparison.rules.iter_mut().enumerate() {
            ui.push_id(i, |ui| {
                ui.horizontal_wrapped(|ui| {
                    changed |= ui
                        .checkbox(&mut rule.enabled, "Use")
                        .on_hover_text("Enable exclusion rule")
                        .changed();
                    let old = rule.kind;
                    ComboBox::from_id_salt("kind")
                        .selected_text(rule.kind.label())
                        .show_ui(ui, |ui| {
                            for &kind in ExclusionKind::ALL {
                                changed |= ui
                                    .selectable_value(&mut rule.kind, kind, kind.label())
                                    .changed();
                            }
                        });
                    if rule.kind != old && rule.kind == ExclusionKind::Residual {
                        rule.threshold = 3.0;
                    }
                    let id = ui.id().with(("rule_threshold", w.edit_id()));
                    let mut threshold =
                        ui.data(|d| d.get_temp::<f64>(id)).unwrap_or(rule.threshold);
                    let mut value = egui::DragValue::new(&mut threshold)
                        .speed(0.1)
                        .update_while_editing(false);
                    if rule.kind == ExclusionKind::Residual {
                        value = value.range(0.01..=f64::MAX);
                    }
                    let response = ui.add(value).on_hover_text("Threshold for this rule");
                    if response.dragged() {
                        ui.data_mut(|d| d.insert_temp(id, threshold));
                    } else {
                        ui.data_mut(|d| d.remove::<f64>(id));
                        if response.changed() || response.drag_stopped() {
                            rule.threshold = threshold;
                            changed = true;
                        }
                    }
                    if ui
                        .small_button(crate::icons::IC_ERROR)
                        .on_hover_text("Remove exclusion rule")
                        .clicked()
                    {
                        remove = Some(i);
                    }
                })
            });
        }
        if let Some(i) = remove {
            request.comparison.rules.remove(i);
            changed = true;
        }
        if ui.button("Add exclusion rule").clicked() {
            request.comparison.rules.push(ExclusionRule {
                enabled: false,
                kind: ExclusionKind::XBelow,
                threshold: 0.0,
            });
            changed = true;
        }
        if request
            .comparison
            .rules
            .iter()
            .any(|r| r.kind == ExclusionKind::Residual)
        {
            ui.label(RichText::new("Residual rules use σ from a preliminary fit.").weak());
        }
    });
    let name = |target: FitTarget| {
        let g = project.graph(target.graph)?;
        let p = g.layers.get(target.layer)?.plots.get(target.plot)?;
        Some(format!("{} / {}", g.name, p.display_name(project)))
    };
    ui.horizontal_wrapped(|ui| {
        ui.label("Validation");
        let choice = &mut request.comparison.validation;
        let label = match *choice {
            ValidationSource::None => "None".into(),
            ValidationSource::Excluded => "Excluded points".into(),
            ValidationSource::Plot { target } => {
                name(target).unwrap_or_else(|| "Missing plot".into())
            }
        };
        ComboBox::from_id_salt("validation")
            .selected_text(label)
            .show_ui(ui, |ui| {
                changed |= ui
                    .selectable_value(choice, ValidationSource::None, "None")
                    .changed();
                changed |= ui
                    .selectable_value(choice, ValidationSource::Excluded, "Excluded points")
                    .changed();
                for g in &project.graphs {
                    for (layer, l) in g.layers.iter().enumerate() {
                        for (plot, p) in l.plots.iter().enumerate() {
                            let target = FitTarget {
                                graph: g.doc.id,
                                layer,
                                plot,
                            };
                            if target == w.target || p.kind.is_field() {
                                continue;
                            }
                            let label = format!("{} / {}", g.name, p.display_name(project));
                            changed |= ui
                                .selectable_value(choice, ValidationSource::Plot { target }, label)
                                .changed();
                        }
                    }
                }
            });
    });
    changed.then_some(FitEvent::SetRequest(request))
}

/// Draw the optional correlation matrix and parameter contour controls.
pub(crate) fn parameters(ui: &mut Ui, w: &FitWorkbench) -> Option<FitEvent> {
    let row = w.current?;
    let trial = w.rows.get(row)?;
    if trial.parameters.is_empty() {
        return None;
    }
    ui.collapsing("Parameter correlation", |ui| {
        egui::ScrollArea::horizontal()
            .id_salt("correlation_scroll")
            .show(ui, |ui| {
                egui::Grid::new("correlation").striped(true).show(ui, |ui| {
                    let p = trial.parameters.len();
                    ui.label("");
                    for par in &trial.parameters {
                        ui.strong(&par.name);
                    }
                    ui.end_row();
                    for (i, par) in trial.parameters.iter().enumerate() {
                        ui.strong(&par.name);
                        for j in 0..p {
                            let r = trial.result.correlation[i * p + j];
                            let valid = trial.result.correlation[i * p + i] > 0.0
                                && trial.result.correlation[j * p + j] > 0.0;
                            ui.label(if valid {
                                format!("{r:.3}")
                            } else {
                                "—".into()
                            });
                        }
                        ui.end_row();
                    }
                });
            });
        for warning in trial.correlation_warnings() {
            ui.label(RichText::new(warning.message()).color(tokens(ui.ctx()).warning));
        }
    });
    let mut event = None;
    ui.collapsing("SSE contour", |ui| {
        let eligible: Vec<_> = (0..trial.parameters.len())
            .filter(|&i| trial.contour_parameter(i))
            .collect();
        if eligible.len() < 2 {
            ui.label("Two estimated parameters with standard errors are needed.");
            return;
        }
        let id = ui.id().with(("contour_axes", w.edit_id(), row));
        let mut axes = ui
            .data(|d| d.get_temp::<[usize; 2]>(id))
            .filter(|axes| axes.iter().all(|i| eligible.contains(i)))
            .unwrap_or([eligible[0], eligible[1]]);
        for (i, axis) in axes.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                ui.label(if i == 0 { "Horizontal" } else { "Vertical" });
                ComboBox::from_id_salt(i)
                    .selected_text(&trial.parameters[*axis].name)
                    .show_ui(ui, |ui| {
                        for &j in &eligible {
                            ui.selectable_value(axis, j, &trial.parameters[j].name);
                        }
                    });
            });
        }
        ui.data_mut(|d| d.insert_temp(id, axes));
        if w.contour_job.is_some() {
            ui.horizontal(|ui| {
                ui.spinner();
                if ui.button("Cancel contour").clicked() {
                    event = Some(FitEvent::CancelContour);
                }
            });
        } else if ui
            .add_enabled(axes[0] != axes[1], egui::Button::new("Compute contour"))
            .clicked()
        {
            event = Some(FitEvent::Contour(row, axes));
        }
        if let Some(c) = w
            .contour
            .as_ref()
            .filter(|c| c.row == row && c.axes == axes)
        {
            contour(ui, c);
        }
    });
    event
}

fn contour(ui: &mut Ui, contour: &FitContour) {
    let t = tokens(ui.ctx());
    ui.label(if contour.weighted {
        "Weighted χ² · other parameters held fixed"
    } else {
        "SSE · other parameters held fixed"
    });
    ui.label(format!(
        "{} on X · {} on Y",
        contour.names[0], contour.names[1]
    ));
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 126.0), egui::Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, t.radius, t.window);
    let rect = rect.shrink(5.0);
    let x_range = contour.x[contour.x.len() - 1] - contour.x[0];
    let y_range = contour.y[contour.y.len() - 1] - contour.y[0];
    for (lines, color) in contour.lines.iter().zip([t.accent, t.warning]) {
        for path in lines {
            let points = path
                .iter()
                .map(|&(x, y)| {
                    pos2(
                        rect.left() + rect.width() * ((x - contour.x[0]) / x_range) as f32,
                        rect.bottom() - rect.height() * ((y - contour.y[0]) / y_range) as f32,
                    )
                })
                .collect();
            painter.add(egui::Shape::line(points, Stroke::new(1.5, color)));
        }
    }
    painter.circle_filled(rect.center(), 2.0, t.text);
    ui.horizontal(|ui| {
        ui.colored_label(t.accent, "68 %");
        ui.colored_label(t.warning, "95 %");
    });
    if contour.lines.iter().all(Vec::is_empty) {
        ui.label(RichText::new("No confidence line crosses this grid.").weak());
    }
}

/// The residual checks of `trial` in one line (the verdict, the tests on hover) with the
/// choice of residual view, then the histogram or normal Q–Q plot of the residuals if chosen.
pub(super) fn residuals(ui: &mut Ui, trial: &FitTrial) {
    let t = tokens(ui.ctx());
    let d = trial.diagnostics;
    let verdict = |random: Option<bool>| match random {
        Some(true) => "residuals look random",
        Some(false) => "systematic misfit: try another model",
        None => "verdict unavailable",
    };
    let normality = match d.shapiro_wilk_p {
        Some(p) if p < 0.05 => "residuals depart from normality",
        Some(_) => "residuals look normal",
        None => "verdict unavailable",
    };
    let details = format!(
        "Durbin–Watson {} · {}\nRuns test p {} · {}\nShapiro–Wilk p {} · {normality}\n\n\
         Durbin–Watson checks serial correlation in source order (large-sample \
         approximation); the runs test checks the sequence of signs of the residuals.",
        d.durbin_watson.map_or_else(|| "—".into(), fmt),
        verdict(d.durbin_watson_random),
        d.runs.map_or_else(|| "—".into(), |r| fmt(r.p_value)),
        verdict(d.runs.map(|r| r.p_value >= 0.05)),
        d.shapiro_wilk_p.map_or_else(|| "—".into(), fmt),
    );
    let misfit = d.durbin_watson_random == Some(false) || d.runs.is_some_and(|r| r.p_value < 0.05);
    let random_known = d.durbin_watson_random.is_some() || d.runs.is_some();
    let (text, color) = if misfit {
        (
            format!("{} Systematic misfit", crate::icons::IC_WARNING),
            t.warning,
        )
    } else if random_known {
        (
            format!("{} Residuals look random", crate::icons::IC_SUCCESS),
            t.muted,
        )
    } else {
        ("Residual checks unavailable".to_owned(), t.muted)
    };
    let id = ui.id().with("residual_distribution");
    let mut mode = ui.data(|d| d.get_temp::<usize>(id)).unwrap_or_default();
    ui.horizontal_wrapped(|ui| {
        for (i, label) in [(0, "Residuals only"), (1, "Histogram"), (2, "Normal Q–Q")] {
            ui.selectable_value(&mut mode, i, label);
        }
        ui.separator();
        let normal = match d.shapiro_wilk_p {
            Some(p) if p < 0.05 => " · not normal",
            Some(_) => " · normal",
            None => "",
        };
        ui.add(egui::Label::new(RichText::new(format!("{text}{normal}")).color(color)).truncate())
            .on_hover_text(format!(
                "{details}\n\nA systematic misfit means another model may fit better."
            ));
    });
    ui.data_mut(|d| d.insert_temp(id, mode));
    if mode != 0 {
        residual_distribution(ui, &trial.result.residuals, mode == 2);
    }
}

/// Height of the residual check line, and of the distribution plot under it if one is
/// chosen: what the curve panel keeps free below the residual strip.
pub(super) fn residuals_height(ui: &Ui) -> f32 {
    let line = ui.spacing().interact_size.y + ui.spacing().item_spacing.y;
    let mode = ui
        .data(|d| d.get_temp::<usize>(ui.id().with("residual_distribution")))
        .unwrap_or_default();
    if mode == 0 {
        line
    } else {
        line + DISTRIBUTION_HEIGHT + 2.0 * line
    }
}

/// Height of the histogram or Q–Q plot of the residuals.
const DISTRIBUTION_HEIGHT: f32 = 100.0;

fn residual_distribution(ui: &mut Ui, residuals: &[f64], qq: bool) {
    use novaplot_plot::stats::{bin_counts, bin_edges, qq_line, qq_points, sorted_finite};
    let sorted = sorted_finite(residuals);
    let (Some(&lo), Some(&hi)) = (sorted.first(), sorted.last()) else {
        return;
    };
    let t = tokens(ui.ctx());
    let (rect, _) = ui.allocate_exact_size(
        vec2(ui.available_width(), DISTRIBUTION_HEIGHT),
        egui::Sense::hover(),
    );
    let p = ui.painter_at(rect);
    p.rect_filled(rect, t.radius, t.window);
    let rect = rect.shrink(5.0);
    if qq {
        let points = qq_points(&sorted);
        let xmin = points[0].0;
        let xmax = points[points.len() - 1].0;
        let map = |x: f64, y: f64| {
            pos2(
                rect.left() + rect.width() * ((x - xmin) / (xmax - xmin).max(f64::EPSILON)) as f32,
                rect.bottom() - rect.height() * ((y - lo) / (hi - lo).max(f64::EPSILON)) as f32,
            )
        };
        if let Some((slope, intercept)) = qq_line(&sorted) {
            p.line_segment(
                [
                    map(xmin, intercept + slope * xmin),
                    map(xmax, intercept + slope * xmax),
                ],
                Stroke::new(1.0, t.muted),
            );
        }
        for &(x, y) in points.iter().step_by(points.len().div_ceil(1000).max(1)) {
            p.circle_filled(map(x, y), 1.8, t.accent);
        }
        ui.small("Normal quantiles · ordered residuals");
    } else {
        let edges = bin_edges(
            &sorted,
            novaplot_plot::stat_style::BinRule::Count,
            sorted.len().isqrt().clamp(4, 30),
            0.0,
            None,
        );
        let counts = bin_counts(&sorted, &edges);
        let max = counts.iter().copied().fold(1.0, f64::max);
        let width = rect.width() / counts.len() as f32;
        for (i, count) in counts.into_iter().enumerate() {
            let x = rect.left() + width * i as f32;
            p.rect_filled(
                egui::Rect::from_min_max(
                    pos2(x, rect.bottom() - rect.height() * (count / max) as f32),
                    pos2(x + width - 1.0, rect.bottom()),
                ),
                0.0,
                t.accent,
            );
        }
        ui.small("Residual · count");
    }
}
