//! The toolbar (QOL-101): a fixed part, then the buttons for what is in front, as the
//! registry places them ([`crate::commands::toolbar`]). Commands that share a drop-down
//! button (Draw, Plot type, New, Read values, Export or copy) show the one used last as the
//! button's icon: a click runs it, the arrow next to it lists them all.

use super::*;
use crate::commands::ToolbarSlot;
use crate::icons::*;

/// Memory key of the command a drop-down button runs: the one picked or active last.
fn last_used_id(title: &str) -> Id {
    Id::new(("toolbar_menu_last", title))
}

impl NovaplotApp {
    /// The plot-type commands of the toolbar and their plot kinds: they change the selected
    /// plot on a graph and plot the selected columns in a worksheet.
    pub(super) const PLOT_TYPE_BUTTONS: [(Cmd, PlotKind); 5] = [
        (Cmd::PlotAsLine, PlotKind::Line),
        (Cmd::PlotAsScatter, PlotKind::Scatter),
        (Cmd::PlotAsLineSymbol, PlotKind::LineSymbol),
        (Cmd::PlotAsColumn, PlotKind::Column),
        (Cmd::PlotAsArea, PlotKind::Area),
    ];

    /// With a worksheet in front: its sheet and the columns the toolbar's plot-type buttons
    /// plot (empty while nothing plottable is selected).
    pub(super) fn sheet_plot_columns(&self) -> Option<(usize, Vec<usize>)> {
        match self.front_tab() {
            Some((_, Tab::Workbook(b))) => Some((b, self.column_selection(b))),
            _ => None,
        }
    }

    /// The plot kind a plot-type command sets.
    fn plot_kind_of(cmd: Cmd) -> Option<PlotKind> {
        Self::PLOT_TYPE_BUTTONS
            .iter()
            .find(|(c, _)| *c == cmd)
            .map(|(_, k)| *k)
    }

    /// Kind of the selected plot of the active graph.
    fn selected_plot_kind(&self) -> Option<PlotKind> {
        let (g, l, p) = self.session.selected_plot()?;
        let plot = self
            .session
            .project
            .graphs
            .get(g)?
            .layers
            .get(l)?
            .plots
            .get(p)?;
        Some(plot.kind)
    }

    pub(super) fn toolbar(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let ctx = ui.ctx().clone();
        let front = self.front();
        // Wraps into a second row in narrow windows (or with labels), so no button is cut off.
        let row = ui.horizontal_wrapped(|ui| {
            // The fixed part, then the buttons for what is in front; secondary windows have a
            // compact toolbar with the context part only.
            let groups = crate::commands::toolbar(front.kind)
                .into_iter()
                .filter(|g| {
                    self.is_main()
                        || g.iter()
                            .flat_map(|s| s.commands())
                            .all(|c| matches!(c.toolbar, crate::commands::Toolbar::Context(_)))
                });
            for (i, group) in groups.enumerate() {
                if i > 0 {
                    ui.separator();
                }
                for slot in group {
                    match slot {
                        ToolbarSlot::Button(s) => self.toolbar_button(ui, &ctx, &front, s, actions),
                        ToolbarSlot::Menu(title, cmds) => {
                            self.toolbar_menu(ui, &ctx, &front, title, &cmds, actions);
                        }
                    }
                }
            }
        });
        ctx.data_mut(|d| d.insert_temp(Id::new("context toolbar rect"), row.response.rect));
    }

    /// Whether a toolbar command can run now, or why not. A plot-type command needs a
    /// selected plot on a graph, or selected columns in a worksheet.
    fn bar_state(&self, s: &CommandSpec, front: &Front) -> Result<(), String> {
        if Self::plot_kind_of(s.cmd).is_some() {
            return match self.sheet_plot_columns() {
                Some((_, cols)) if cols.is_empty() => {
                    Err("Select columns in the worksheet first".into())
                }
                Some(_) => Ok(()),
                None if self.selected_plot_kind().is_some() => Ok(()),
                None => Err("Select a plot first (click a curve)".into()),
            };
        }
        availability(s, &self.session, front).map_err(|why| super::menus::disabled_tip(s, &why))
    }

    /// Whether a toolbar command is switched on (a tool, a read-out, the selected plot's type).
    fn bar_active(&self, ctx: &egui::Context, s: &CommandSpec) -> bool {
        if s.needs.has(crate::commands::N_NOTE) {
            return self.note_active(ctx, s.cmd);
        }
        match s.cmd {
            Cmd::DataReader => self.cursor_mode() == CursorMode::Reader,
            Cmd::Cursors => self.cursor_mode() == CursorMode::Cursors,
            c => match Self::plot_kind_of(c) {
                Some(k) => {
                    self.sheet_plot_columns().is_none() && self.selected_plot_kind() == Some(k)
                }
                None => c.tool().is_some() && graph_view::tool_active(ctx, c, self.tool()),
            },
        }
    }

    /// What a toolbar command does: a plot-type command in a worksheet plots the selected
    /// columns in a new graph of that type.
    fn bar_action(&self, s: &CommandSpec) -> Action {
        match (Self::plot_kind_of(s.cmd), self.sheet_plot_columns()) {
            (Some(kind), Some((b, cols))) => Action::Grid(b, GridEvent::PlotColumns { cols, kind }),
            _ => Action::Run(s.cmd),
        }
    }

    /// Tooltip of a toolbar command, with the step Undo/Redo would take.
    fn bar_tooltip(&self, ctx: &egui::Context, s: &CommandSpec) -> String {
        if Self::plot_kind_of(s.cmd).is_some() && self.sheet_plot_columns().is_some() {
            return format!(
                "Plot the selected columns as {} in a new graph (X from their designations, as in Plot setup).",
                s.label.to_lowercase()
            );
        }
        let tip = Self::tooltip(ctx, s);
        let step = match s.cmd {
            Cmd::Undo => self
                .session
                .history
                .undo_label()
                .map(|l| format!("Undo: {l}")),
            Cmd::Redo => self
                .session
                .history
                .redo_label()
                .map(|l| format!("Redo: {l}")),
            _ => None,
        };
        match step {
            Some(step) => format!("{step}\n{tip}"),
            None => tip,
        }
    }

    fn toolbar_button(
        &self,
        ui: &mut Ui,
        ctx: &egui::Context,
        front: &Front,
        s: &CommandSpec,
        actions: &mut Vec<Action>,
    ) {
        let state = self.bar_state(s, front);
        let btn = crate::theme::toolbar_button(ctx, s.icon.glyph(), s.label, s.menu().area())
            .selected(self.bar_active(ctx, s));
        let r = ui
            .add_enabled(state.is_ok(), btn)
            .on_hover_text(self.bar_tooltip(ctx, s))
            .on_disabled_hover_text(state.err().unwrap_or_default());
        if r.clicked() {
            actions.push(self.bar_action(s));
        }
    }

    /// The command a drop-down button runs on a click: the active one, else the one used
    /// last, else the first.
    fn menu_current(
        &self,
        ctx: &egui::Context,
        title: &str,
        cmds: &[&'static CommandSpec],
    ) -> &'static CommandSpec {
        if let Some(s) = cmds.iter().find(|s| self.bar_active(ctx, s)) {
            ctx.data_mut(|d| d.insert_temp(last_used_id(title), s.cmd));
            return s;
        }
        let last = ctx.data(|d| d.get_temp::<Cmd>(last_used_id(title)));
        cmds.iter()
            .find(|s| Some(s.cmd) == last)
            .unwrap_or(&cmds[0])
    }

    /// A drop-down button: the icon of [`Self::menu_current`] runs it, the arrow lists all.
    fn toolbar_menu(
        &self,
        ui: &mut Ui,
        ctx: &egui::Context,
        front: &Front,
        title: &'static str,
        cmds: &[&'static CommandSpec],
        actions: &mut Vec<Action>,
    ) {
        let current = self.menu_current(ctx, title, cmds);
        // Button and arrow stay together: when the rest of the row is narrower than they were
        // last frame, they start a new row instead of running out of the window.
        let width_id = Id::new(("toolbar_menu_width", title));
        let width = ctx.data(|d| d.get_temp::<f32>(width_id)).unwrap_or(0.0);
        if ui.available_size_before_wrap().x < width {
            ui.end_row();
        }
        let r = ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            let state = self.bar_state(current, front);
            let btn = crate::theme::toolbar_button(
                ctx,
                current.icon.glyph(),
                current.label,
                current.menu().area(),
            )
            .selected(self.bar_active(ctx, current));
            let tip = format!("{title}: {}", self.bar_tooltip(ctx, current));
            let r = ui
                .add_enabled(state.is_ok(), btn)
                .on_hover_text(tip)
                .on_disabled_hover_text(state.err().unwrap_or_default());
            if r.clicked() {
                actions.push(self.bar_action(current));
            }
            // As tall as the button beside it, which grows with its label.
            let arrow = egui::Button::new(RichText::new(IC_DROPDOWN).size(TOOLBAR_SIZE * 0.6))
                .min_size(egui::vec2(14.0, r.rect.height().max(28.0)));
            let r = ui.add(arrow).on_hover_text(format!("{title}: show all"));
            egui::Popup::menu(&r).show(|ui| {
                for s in cmds {
                    let state = self.bar_state(s, front);
                    let mut btn = egui::Button::selectable(
                        self.bar_active(ctx, s),
                        format!("{}  {}", s.icon.glyph(), s.label),
                    );
                    if let Some(sc) = crate::commands::shortcuts_in(ctx, s).first() {
                        btn = btn.shortcut_text(ctx.format_shortcut(sc));
                    }
                    let r = ui
                        .add_enabled(state.is_ok(), btn)
                        .on_hover_text(self.bar_tooltip(ctx, s))
                        .on_disabled_hover_text(state.err().unwrap_or_default());
                    if let Some(kind) = Self::plot_kind_of(s.cmd)
                        && self.sheet_plot_columns().is_none()
                    {
                        graph_view::preview::offer(&r, || {
                            novaplot_session::preview::GraphPreview::PlotType(kind)
                        });
                    }
                    if r.clicked() {
                        ctx.data_mut(|d| d.insert_temp(last_used_id(title), s.cmd));
                        actions.push(self.bar_action(s));
                        ui.close();
                    }
                }
                // The common plot types first; every other type is in Plot setup.
                if cmds.iter().any(|s| Self::plot_kind_of(s.cmd).is_some()) {
                    ui.separator();
                    let setup = spec(Cmd::PlotSetup);
                    let r = ui
                        .add_enabled(
                            self.command_enabled(setup),
                            egui::Button::new(format!("{IC_MORE}  More…")),
                        )
                        .on_hover_text(Self::tooltip(ctx, setup))
                        .on_disabled_hover_text(self.disabled_reason(setup));
                    if r.clicked() {
                        actions.push(Action::Run(Cmd::PlotSetup));
                        ui.close();
                    }
                }
            });
        });
        ctx.data_mut(|d| d.insert_temp(width_id, r.response.rect.width()));
    }
}
