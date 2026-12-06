//! Editor-only graph selection, preview, legend tints and worksheet links.
#[cfg(test)]
mod tests;
use super::*;

pub(super) fn foreground(
    graph: &Graph,
    state: &ViewState,
    selection: Option<&ObjectPath>,
    tokens: &crate::theme::Tokens,
    scale: f32,
) -> emphasis::Foreground {
    let plots = emphasis::selected_plots(selection.into_iter().chain(&state.also_selected));
    let rows = state
        .row_marks
        .iter()
        .filter(|(l, p, _)| {
            !plots.contains(&(*l, *p))
                && (state.emphasised() || state.picked_plot == Some((*l, *p)))
        })
        .cloned()
        .collect();
    let can_raise = |&(li, pi): &(usize, usize)| {
        graph
            .layers
            .get(li)
            .and_then(|l| l.plots.get(pi))
            .is_some_and(|p| !p.kind.is_color_field())
    };
    emphasis::Foreground {
        plots: plots.into_iter().filter(can_raise).collect(),
        rows,
        preview: state.overlap.preview,
        related: state
            .related_plots
            .iter()
            .copied()
            .filter(can_raise)
            .collect(),
        related_stroke: Stroke::new(3.0 / scale, tokens.related.gamma_multiply(0.6)),
        veil: state
            .emphasised()
            .then(|| tokens.surround.gamma_multiply(state.dim_opacity)),
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn overlays(
    painter: &egui::Painter,
    built: &Built,
    graph: &Graph,
    state: &ViewState,
    selection: Option<&ObjectPath>,
    plots: &[(usize, usize)],
    to_screen: &dyn Fn(Point) -> Pos2,
    screen_rect: &dyn Fn(kurbo::Rect) -> Rect,
) {
    let tokens = crate::theme::tokens(painter.ctx());
    let accent = tokens.selected_outline;
    // Persistent selection lineage marks peer entries in the related colour.
    let related = tokens.related;
    if !state.related_plots.is_empty()
        || !plots.is_empty()
        || state.overlap.preview.is_some()
        || state.picked_plot.is_some()
    {
        for li in 0..graph.layers.len() {
            let Some(rows) = built.legend_rows(graph, li) else {
                continue;
            };
            for (k, entry) in rows.entries.iter().enumerate() {
                if plots.contains(entry)
                    || Some(*entry) == state.picked_plot
                    || Some(*entry) == state.overlap.preview
                {
                    let mut marker = screen_rect(rows.row_rect(k));
                    marker.max.x = marker.min.x + 2.0;
                    painter.rect_filled(marker, 0.0, accent.gamma_multiply(0.65));
                } else if state.related_plots.contains(entry) {
                    painter.rect_filled(
                        screen_rect(rows.row_rect(k)),
                        0.0,
                        related.gamma_multiply(0.2),
                    );
                }
            }
        }
    }

    for &(li, pi) in plots {
        if graph
            .layers
            .get(li)
            .and_then(|l| l.plots.get(pi))
            .is_some_and(|p| p.kind.is_color_field())
        {
            let path = layer_path(li)
                .child(format!("plot:{pi}"))
                .child("modifiers")
                .child("color_bar");
            if let Some((strip, _)) = built
                .index
                .get(&path)
                .and_then(|id| built.scene.color_bars.get(id))
            {
                let r = screen_rect(*strip);
                painter.line_segment(
                    [r.left_top(), r.left_bottom()],
                    Stroke::new(2.0, accent.gamma_multiply(0.65)),
                );
            }
        }
    }

    // Selection highlight.
    if let Some(sel) = selection {
        highlight(painter, built, sel, to_screen, accent);
        for other in &state.also_selected {
            highlight(painter, built, other, to_screen, accent);
        }
    }
}

/// Related rows keep their lineage rings. Directly picked rows use the foreground raster.
pub(super) fn linked_rows(
    painter: &egui::Painter,
    built: &Built,
    state: &ViewState,
    curves: &[Curve],
    to_screen: &dyn Fn(Point) -> Pos2,
    related: Color32,
) {
    for (li, pi, rows) in &state.row_marks {
        if state.emphasised() || state.picked_plot == Some((*li, *pi)) {
            continue;
        }
        let Some(c) = curves.iter().find(|c| c.layer == *li && c.plot == *pi) else {
            continue;
        };
        let Some(g) = built.scene.layers.get(*li) else {
            continue;
        };
        for p in cursor::row_points(c, g, rows, MAX_ROW_MARKS) {
            painter.circle_stroke(to_screen(p), 5.0, Stroke::new(1.5, related));
        }
    }
}

/// Marks the selected editable part or its nearest drawn ancestor.
pub(super) fn highlight(
    painter: &egui::Painter,
    built: &Built,
    path: &ObjectPath,
    to_screen: &dyn Fn(Point) -> Pos2,
    accent: Color32,
) {
    if plot_at(path).is_some() && !path.0.iter().any(|s| s == "color_bar") {
        return;
    }
    if path.0.last().is_some_and(|s| s == "color_bar") && !built.index.contains_key(path) {
        return;
    }
    let mut target = Some(path.clone());
    while let Some(t) = target {
        if let Some(r) = built.rect_of(&t) {
            let r = Rect::from_min_max(to_screen(r.origin()), to_screen(Point::new(r.x1, r.y1)))
                .expand(3.0);
            let corners = [
                r.left_top(),
                r.right_top(),
                r.right_bottom(),
                r.left_bottom(),
                r.left_top(),
            ];

            painter.extend(Shape::dashed_line(
                &corners,
                Stroke::new(1.5, accent),
                4.0,
                3.0,
            ));
            return;
        }
        target = t.parent();
    }
}
