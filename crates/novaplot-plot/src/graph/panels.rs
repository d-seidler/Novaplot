//! Layout of panel grids and the inset layers they contain.

use super::{AxisSide, Graph, Layer, axis_decoration_pt};

impl Graph {
    /// Layer areas before rearranging the panels, including insets and overlays.
    fn layer_areas(&self) -> Vec<(f64, f64, f64, f64)> {
        self.layers
            .iter()
            .map(|l| (l.left, l.top, l.width, l.height))
            .collect()
    }

    /// Panel indices in reading order when their areas align in rows and columns without
    /// overlapping. A right Y axis can narrow a panel while leaving its grid position intact.
    pub fn panel_grid(&self) -> Option<Vec<usize>> {
        let mut panels = self.panels();
        if panels.len() < 2 {
            return None;
        }
        let layer = |i: usize| &self.layers[i];
        panels.sort_by(|&a, &b| {
            layer(a)
                .top
                .total_cmp(&layer(b).top)
                .then_with(|| layer(a).left.total_cmp(&layer(b).left))
        });
        let first = layer(panels[0]);
        let cols = panels
            .iter()
            .take_while(|&&i| layer(i).top == first.top)
            .count();
        if cols == 0 || !panels.len().is_multiple_of(cols) {
            return None;
        }
        for (n, &i) in panels.iter().enumerate() {
            let l = layer(i);
            let col = n % cols;
            if !(l.width > 0.0 && l.height > 0.0)
                || l.left != layer(panels[col]).left
                || l.top != layer(panels[n - col]).top
                || (col > 0
                    && l.left < layer(panels[n - 1]).left + layer(panels[n - 1]).width - 1e-9)
                || (n >= cols
                    && l.top < layer(panels[n - cols]).top + layer(panels[n - cols]).height - 1e-9)
            {
                return None;
            }
        }
        Some(panels)
    }

    /// Exchanges the areas of two distinct grid panels. Their insets move with them and
    /// generated labels stay in their cells. Returns false if either index is ineligible.
    pub fn swap_panel_cells(&mut self, from: usize, to: usize) -> bool {
        if from == to
            || !self
                .panel_grid()
                .is_some_and(|p| p.contains(&from) && p.contains(&to))
        {
            return false;
        }
        let old = self.layer_areas();
        for (i, j) in [(from, to), (to, from)] {
            let l = &mut self.layers[i];
            (l.left, l.top, l.width, l.height) = old[j];
        }
        self.move_insets(&[from, to], &old);
        for a in &mut self.shapes {
            if crate::panel_label_style(a).is_some() {
                a.remap_layers(&|i| {
                    Some(if i == from {
                        to
                    } else if i == to {
                        from
                    } else {
                        i
                    })
                });
            }
        }
        true
    }

    /// Indices of the panels: layers with their own area that are not insets (insets are
    /// layers lying completely inside an earlier panel).
    pub fn panels(&self) -> Vec<usize> {
        let mut panels: Vec<usize> = Vec::new();
        for (j, l) in self.layers.iter().enumerate() {
            if Layer::linked(l.link_area, j).is_some() {
                continue;
            }
            let inside = |p: &Layer| {
                l.left >= p.left
                    && l.top >= p.top
                    && l.left + l.width <= p.left + p.width + 1e-9
                    && l.top + l.height <= p.top + p.height + 1e-9
                    && l.width * l.height < p.width * p.height * 0.7
            };
            if panels.iter().any(|&p| inside(&self.layers[p])) {
                continue;
            }
            panels.push(j);
        }
        panels
    }

    /// Stacks the panels ([`Graph::panels`]) top to bottom in the area of the default layer,
    /// with a small gap. All panels use the X range of the top panel; only the bottom panel
    /// shows X tick labels and title. Overlay layers follow their panels; insets keep their
    /// place relative to their panel.
    pub fn stack_panels(&mut self) {
        let panels = self.panels();
        let Some(&first) = panels.first() else {
            return;
        };
        let area = Layer::default();
        let gap = 3.0;
        let n = panels.len() as f64;
        let h = (area.height - gap * (n - 1.0)) / n;
        let old = self.layer_areas();
        for (k, &j) in panels.iter().enumerate() {
            let last = k + 1 == panels.len();
            let l = &mut self.layers[j];
            l.left = area.left;
            l.width = area.width;
            l.top = area.top + k as f64 * (h + gap);
            l.height = h;
            if j != first {
                l.link_x = first as i64 + 1;
            }
            l.axes.bottom.labels.visible = last;
            l.axes.bottom.title.visible = last;
        }
        self.move_insets(&panels, &old);
    }

    /// Arranges the panels ([`Graph::panels`]) in a grid of `rows` × `cols` cells in the area
    /// of the default layer, row by row, adding empty panels to fill the grid (more panels
    /// than cells get extra rows). With `link_x`, all panels use the X range of the first
    /// panel and only the bottom panel of each column shows X tick labels and title; with
    /// `link_y` likewise for Y and the left column. Without a link, the gaps leave room for
    /// the labels and the links are cleared. Overlay layers and insets follow their panels.
    /// Returns the panel indices in grid order.
    ///
    /// The room left for the axes in a gap is estimated from the axis styles, since the tick labels depend on data the graph does not hold:
    /// a vertical axis is given tick labels of six characters, a horizontal one a line of
    /// text, each with its title, ticks and offsets. Gaps take at most half the area.
    pub fn arrange_panels(
        &mut self,
        rows: usize,
        cols: usize,
        link_x: bool,
        link_y: bool,
    ) -> Vec<usize> {
        let cols = cols.max(1);
        let mut panels = self.panels();
        let rows = rows.max(1).max(panels.len().div_ceil(cols));
        let old = self.layer_areas();
        while panels.len() < rows * cols {
            let mut l = Layer {
                name: (self.layers.len() + 1).to_string(),
                ..Layer::default()
            };
            l.legend.visible = false;
            panels.push(self.layers.len());
            self.layers.push(l);
        }
        let area = Layer::default();
        let (gap_x, gap_y) = self.panel_gaps(&panels, rows, cols, link_x, link_y, &area);
        let w = (area.width - gap_x * (cols - 1) as f64) / cols as f64;
        let h = (area.height - gap_y * (rows - 1) as f64) / rows as f64;
        let n = panels.len();
        let first = panels[0];
        for (k, &j) in panels.iter().enumerate() {
            let (r, c) = (k / cols, k % cols);
            let bottom = k + cols >= n;
            let l = &mut self.layers[j];
            l.left = area.left + c as f64 * (w + gap_x);
            l.top = area.top + r as f64 * (h + gap_y);
            l.width = w;
            l.height = h;
            let number = first as i64 + 1;
            l.link_x = if link_x && j != first { number } else { 0 };
            l.link_y = if link_y && j != first { number } else { 0 };
            let show_x = !link_x || bottom;
            l.axes.bottom.labels.visible = show_x;
            l.axes.bottom.title.visible = show_x;
            let show_y = !link_y || c == 0;
            let y = l.axes.get_mut(l.y_side.side());
            y.labels.visible = show_y;
            y.title.visible = show_y;
        }
        self.move_insets(&panels, &old);
        panels
    }

    /// Horizontal and vertical gaps between grid cells in percent of the page for
    /// [`Graph::arrange_panels`]. A gap between columns holds the right axis of the panels on
    /// its left and the Y axis of the panels on its right; one between rows holds the bottom
    /// axis of the upper panels and the top axis of the lower ones. Axes whose labels and
    /// title the arrangement hides (linked ranges) only need room for their ticks.
    fn panel_gaps(
        &self,
        panels: &[usize],
        rows: usize,
        cols: usize,
        link_x: bool,
        link_y: bool,
        area: &Layer,
    ) -> (f64, f64) {
        const MIN_GAP: f64 = 3.0;
        let (w_pt, h_pt) = (self.page.width_pt(), self.page.height_pt());
        if !(w_pt > 0.0 && h_pt > 0.0) {
            return (MIN_GAP, MIN_GAP);
        }
        let mut need_x: f64 = 0.0;
        let mut need_y: f64 = 0.0;
        for (k, &j) in panels.iter().enumerate() {
            let (r, c) = (k / cols, k % cols);
            let l = &self.layers[j];
            let side = l.y_side.side();
            // The labels and title this panel will show once arranged.
            let y_shown = !link_y || c == 0;
            let x_shown = !link_x || k + cols >= panels.len();
            let axis = |s: AxisSide| {
                let shown = match s {
                    AxisSide::Bottom => x_shown,
                    _ if s == side => y_shown,
                    _ => true,
                };
                axis_decoration_pt(l.axes.get(s), shown)
            };
            if cols > 1 {
                let mut gap = 0.0;
                if c > 0 {
                    gap += axis(AxisSide::Left);
                }
                if c + 1 < cols {
                    gap += axis(AxisSide::Right);
                }
                need_x = need_x.max(gap);
            }
            if rows > 1 {
                let mut gap = 0.0;
                if r > 0 {
                    gap += axis(AxisSide::Top);
                }
                if r + 1 < rows {
                    gap += axis(AxisSide::Bottom);
                }
                need_y = need_y.max(gap);
            }
        }
        let pct = |need: f64, len: f64, span: f64, n: usize| {
            let max = if n > 1 {
                span * 0.5 / (n - 1) as f64
            } else {
                MIN_GAP
            };
            (need / len * 100.0).clamp(MIN_GAP, max.max(MIN_GAP))
        };
        (
            pct(need_x, w_pt, area.width, cols),
            pct(need_y, h_pt, area.height, rows),
        )
    }

    /// Moves and scales the insets with the panel they sat in; `old` holds the positions of
    /// all layers (left, top, width, height) before the panels moved.
    fn move_insets(&mut self, panels: &[usize], old: &[(f64, f64, f64, f64)]) {
        for j in 0..old.len() {
            if panels.contains(&j) || Layer::linked(self.layers[j].link_area, j).is_some() {
                continue;
            }
            let (l, t, w, hh) = old[j];
            let Some(&p) = panels.iter().filter(|&&p| p < old.len()).find(|&&p| {
                let (pl, pt, pw, ph) = old[p];
                l >= pl && t >= pt && l + w <= pl + pw + 1e-9 && t + hh <= pt + ph + 1e-9
            }) else {
                continue;
            };
            let (pl, pt, pw, ph) = old[p];
            let np = &self.layers[p];
            let (sx, sy) = (np.width / pw, np.height / ph);
            let (nl, nt) = (np.left, np.top);
            let inset = &mut self.layers[j];
            inset.left = nl + (l - pl) * sx;
            inset.top = nt + (t - pt) * sy;
            inset.width = w * sx;
            inset.height = hh * sy;
        }
    }
}
