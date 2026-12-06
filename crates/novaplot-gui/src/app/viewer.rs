//! Drawing the document area: the dock pages (workspace, tool pages) and the contents of
//! document frames.

use super::*;
use crate::icons::*;

pub(super) struct Viewer<'a> {
    pub(super) mini_toolbar: bool,
    /// The folder whose workspace is shown.
    pub(super) folder: &'a str,
    /// In split view, the folder of the workspace page that is not the active one.
    pub(super) other_folder: Option<&'a str>,
    /// In split view, whether [`Tab::Split`] is the active page (it shows `folder`).
    pub(super) split_active: bool,
    /// Window state of the workspace canvas.
    pub(super) canvas: &'a mut canvas::CanvasState,
    pub(super) project: &'a Project,
    pub(super) revision: u64,
    pub(super) views: &'a mut HashMap<usize, ViewState>,
    pub(super) grids: &'a mut HashMap<usize, GridState>,
    pub(super) enabled: &'a CommandStates,
    pub(super) highlights: &'a highlight::HighlightState,
    /// This window's linked hover, which the graphs and worksheets report their hovered plot
    /// or column header to.
    pub(super) hover: &'a mut linked_hover::HoverLink,
    pub(super) help: &'a mut HelpState,
    pub(super) prefs: &'a novaplot_session::prefs::Preferences,
    pub(super) prefs_filter: &'a mut String,
    pub(super) start: &'a mut crate::start_view::StartState,
    /// Recent project files that exist, newest first (start screen).
    pub(super) recent: &'a [std::path::PathBuf],
    pub(super) actions: &'a mut Vec<Action>,
    /// The fit workbench (its tab).
    pub(super) fit: Option<&'a novaplot_session::fit_workbench::FitWorkbench>,
}

/// Longest document tab title in characters; longer names end in "…" (full name on hover).
pub(super) const MAX_TAB_TITLE: usize = 40;

/// Longest message shown in the status bar, in characters (the rest is in the tooltip).
pub(super) const MAX_STATUS_MESSAGE: usize = 120;

/// `text` cut to at most `max` characters, ending in "…" if it was cut.
pub(super) fn shorten(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_owned();
    }
    let mut s: String = text.chars().take(max.saturating_sub(1)).collect();
    s.push('…');
    s
}

impl<'a> Viewer<'a> {
    /// The folder workspace page `pane` ([`Tab::Workspace`] or [`Tab::Split`]) shows.
    pub(super) fn pane_folder(&self, pane: Tab) -> &'a str {
        match self.other_folder {
            Some(other) if (pane == Tab::Split) != self.split_active => other,
            _ => self.folder,
        }
    }

    /// Draws workspace page `pane`; in split view, a press into the page that is not the
    /// active one makes it active before anything else of this pass is applied.
    fn workspace_pane(&mut self, ui: &mut Ui, pane: Tab) {
        if self.other_folder.is_some() {
            let active = if self.split_active {
                Tab::Split
            } else {
                Tab::Workspace
            };
            let area = ui.max_rect();
            let pressed = ui.input(|i| {
                i.pointer.any_pressed()
                    && i.pointer.interact_pos().is_some_and(|p| area.contains(p))
            });
            if pane != active && pressed {
                self.actions.insert(0, Action::ActivatePane(pane));
            }
        }
        let keep = self.folder;
        self.folder = self.pane_folder(pane);
        self.workspace(ui);
        self.folder = keep;
    }
}

impl Viewer<'_> {
    /// The untruncated title of `tab`.
    pub(super) fn full_title(&self, tab: Tab) -> String {
        match tab {
            Tab::Graph(i) => format!(
                "{IC_GRAPH} {}",
                self.project.graphs.get(i).map_or("?", |g| g.name.as_str())
            ),
            Tab::Workbook(i) => match self.project.workbooks.get(i) {
                Some(w) if self.project.sheets_of(i).len() > 1 => {
                    format!("{IC_WORKBOOK} {} · {}", w.book_name(), w.sheet_name())
                }
                Some(w) => format!("{IC_WORKBOOK} {}", w.name),
                None => format!("{IC_WORKBOOK} ?"),
            },
            Tab::Note(i) => format!(
                "{IC_NOTE} {}",
                self.project.notes.get(i).map_or("?", |n| n.name.as_str())
            ),
            Tab::Workspace | Tab::Split if self.pane_folder(tab).is_empty() => {
                format!("{} Workspace", crate::commands::Icon::Open.glyph())
            }
            Tab::Workspace | Tab::Split => format!(
                "{} {}",
                crate::commands::Icon::Open.glyph(),
                self.pane_folder(tab)
            ),
            Tab::Help => format!("{IC_HELP} Help"),
            Tab::Preferences => format!("{IC_SETTINGS} Preferences"),
            Tab::Start => format!("{IC_START} Start"),
            Tab::Fit => format!("{IC_FIT} Fit workbench"),
        }
    }

    /// The area whose colour marks the tab of `tab`: data for worksheets, analysis for
    /// report sheets, graph for graphs; `None` for help and preferences.
    pub(super) fn tab_area(&self, tab: Tab) -> Option<crate::theme::Area> {
        use crate::theme::Area;
        match tab {
            Tab::Graph(_) => Some(Area::Graph),
            Tab::Workbook(i) => {
                let report = self.project.workbooks.get(i).is_some_and(is_report_sheet);
                Some(if report { Area::Analysis } else { Area::Data })
            }
            Tab::Note(_)
            | Tab::Workspace
            | Tab::Split
            | Tab::Help
            | Tab::Preferences
            | Tab::Start
            | Tab::Fit => None,
        }
    }
}

/// Whether sheet `wb` was written by an analysis (a fit, test or other report sheet): its
/// metadata names the analysis, its conclusion or the fitted function.
pub(super) fn is_report_sheet(wb: &novaplot_session::Workbook) -> bool {
    wb.metadata
        .iter()
        .any(|(k, _)| matches!(k.as_str(), "analysis" | "conclusion" | "function"))
}

impl TabViewer for Viewer<'_> {
    type Tab = Tab;

    fn id(&mut self, tab: &mut Tab) -> Id {
        Id::new(*tab)
    }

    fn title(&mut self, tab: &mut Tab) -> WidgetText {
        shorten(&self.full_title(*tab), MAX_TAB_TITLE).into()
    }

    fn on_tab_button(&mut self, tab: &mut Tab, response: &egui::Response) {
        response.ctx.data_mut(|d| {
            d.get_temp_mut_or_default::<Vec<egui::Rect>>(tab_buttons_id())
                .push(response.rect);
        });
        let tab = *tab;
        let full = self.full_title(tab);
        if full.chars().count() > MAX_TAB_TITLE {
            response.clone().on_hover_text(full);
        }
        let ctx = &response.ctx;
        ctx.data_mut(|d| d.insert_temp(Id::new(("tab_rect", tab)), response.rect));
        // A stripe in the colour of the document's area along the top of the tab.
        if let Some(area) = self.tab_area(tab) {
            let r = response.rect;
            let stripe =
                egui::Rect::from_min_size(r.min, egui::vec2(r.width(), crate::theme::TAB_STRIPE));
            let color = crate::theme::tokens(ctx).area(area);
            ctx.layer_painter(response.layer_id)
                .rect_filled(stripe, 0.0, color);
        }
        let name = doc_name(self.project, tab);
        let id = rename_tab_id(tab);
        if response.double_clicked()
            && let Some(n) = &name
        {
            start_tab_rename(ctx, tab, n.clone());
        }
        if let Some(text) = ctx.data(|d| d.get_temp::<String>(id)) {
            tab_rename_field(response, tab, text, self.actions);
        }
        let enabled = self.enabled;
        let actions = &mut *self.actions;
        response.context_menu(|ui| {
            let mut item = |ui: &mut Ui, cmd: Cmd, on: bool| {
                if context_menu::command_item_state(ui, cmd, enabled.state_if(cmd, on)) {
                    actions.push(Action::Open(tab));
                    actions.push(Action::Run(cmd));
                }
            };
            if matches!(tab, Tab::Workspace | Tab::Split) {
                item(ui, Cmd::ZoomToFitAll, true);
                item(ui, Cmd::Zoom100, true);
                ui.separator();
                item(ui, Cmd::Cascade, true);
                item(ui, Cmd::Tile, true);
                ui.separator();
                item(ui, Cmd::SplitView, true);
                return;
            }
            item(ui, Cmd::CloseTab, true);
            ui.separator();
            item(ui, Cmd::RenameTab, name.is_some());
            item(ui, Cmd::DuplicateTab, name.is_some());
            if matches!(tab, Tab::Graph(_)) {
                item(ui, Cmd::ExportGraph, enabled.contains(&Cmd::ExportGraph));
            }
        });
    }

    fn is_closeable(&self, tab: &Tab) -> bool {
        // The workspace is the document area itself.
        *tab != Tab::Workspace
    }

    fn scroll_bars(&self, tab: &Tab) -> [bool; 2] {
        // The canvas pans by itself; frames and tool pages scroll inside.
        if *tab == Tab::Fit
            && self
                .fit
                .is_some_and(|w| w.mode == novaplot_session::FitMode::Single)
        {
            return [false, true];
        }
        let free = !matches!(tab, Tab::Workspace | Tab::Split);
        [free, free]
    }

    fn ui(&mut self, ui: &mut Ui, tab: &mut Tab) {
        match *tab {
            Tab::Workspace | Tab::Split => self.workspace_pane(ui, *tab),
            Tab::Graph(_) | Tab::Workbook(_) | Tab::Note(_) => {
                self.use_page_view(*tab, canvas_frames::PageView::Tab);
                self.document_ui(ui, *tab);
            }
            Tab::Preferences => {
                let edits = crate::prefs_view::show(ui, self.prefs, self.prefs_filter);
                for (key, value) in edits.settings {
                    self.actions.push(Action::SetPreference(key, value));
                }
                for edit in edits.shortcuts {
                    self.actions.push(Action::EditShortcut(edit));
                }
            }
            Tab::Fit => {
                if let Some(e) = crate::fit_view::show(ui, self.fit, self.project, self.prefs) {
                    self.actions.push(Action::Fit(e));
                }
            }
            Tab::Start => {
                let on = self.prefs.show_start_screen;
                if let Some(e) = crate::start_view::show(ui, self.start, self.recent, on) {
                    self.actions.push(Action::Start(e));
                }
            }
            Tab::Help => match help::show(ui, self.help) {
                Some(GuideEvent::OpenExample(id)) => self.actions.push(Action::OpenExample(id)),
                Some(GuideEvent::SavePdf) => self.actions.push(Action::Run(Cmd::SaveGuidePdf)),
                None => {}
            },
        }
    }
}

impl<'a> Viewer<'a> {
    pub(super) fn graph_fit(
        &self,
        ctx: &egui::Context,
        i: usize,
    ) -> Option<&'a novaplot_session::fit_workbench::FitWorkbench> {
        let w = self.fit.filter(|_| self.prefs.fit_on_graph)?;
        let graph = self.project.graphs.get(i)?;
        graph_view::fit_overlay::applies(ctx, graph, w).then_some(w)
    }

    /// Draws the contents of the document `tab` (a graph or a workbook sheet) into `ui`: the
    /// body of its frame on the workspace.
    pub(super) fn document_ui(&mut self, ui: &mut Ui, tab: Tab) {
        match tab {
            Tab::Graph(i) => {
                let Some(graph) = self.project.graphs.get(i) else {
                    return;
                };
                let fit = self.graph_fit(ui.ctx(), i);
                let view = self.views.entry(i).or_default();
                let sel = self.highlights.apply_graph(self.project, i, view);
                let toolbar = sel.filter(|s| {
                    self.mini_toolbar
                        && !view.read_only
                        && crate::mini_toolbar::selection_target(graph, s).is_some()
                });
                let dock = (toolbar.is_some()
                    && self.prefs.mini_toolbar_place
                        == novaplot_session::prefs::MiniToolbarPlace::Docked)
                    .then(|| {
                        ui.allocate_space(egui::vec2(
                            ui.available_width(),
                            ui.spacing().interact_size.y + 8.0,
                        ))
                        .1
                    });
                // Where the canvas is, for files dropped onto the graph (see `file_drop`).
                let canvas = (
                    ui.available_rect_before_wrap(),
                    ui.ctx().cumulative_pass_nr(),
                );
                ui.data_mut(|d| d.insert_temp(graph_canvas_id(i), canvas));
                // Shift- or Ctrl/⌘-click adds to the selection (or takes out of it).
                let extend = ui.input(|i| i.modifiers.shift || i.modifiers.command);
                let enabled = self.enabled;
                let mut chosen = None;
                let mut dup = None;
                let mut bar_edits = Vec::new();
                let previous_layer = view.focus.as_ref().map(|f| f.layer);
                let events = graph_view::show_with_fit(
                    ui,
                    graph,
                    i,
                    self.project,
                    self.revision,
                    view,
                    sel,
                    toolbar.is_some(),
                    fit.map(|w| (w, self.prefs.fit_outlier_threshold)),
                    &mut |ui, path| {
                        let color_bar =
                            context_menu::GraphPart::of(path) == context_menu::GraphPart::ColorBar;
                        if color_bar {
                            bar_edits.extend(crate::mini_toolbar::color_bar_fields(
                                ui,
                                graph,
                                sel.filter(|s| {
                                    s.0.last().is_some_and(|k| k == "color_bar")
                                        && self.highlights.paths.contains(path)
                                })
                                .unwrap_or(path),
                            ));
                        }
                        let evaluate = plot_of(path).is_some_and(|(l, p)| {
                            self.project.fit_evaluation_of_plot(i, l, p).is_some()
                        });
                        if let Some(cmd) = context_menu::graph_menu(
                            ui,
                            path,
                            &|c| {
                                if c == Cmd::FitEvaluate && evaluate {
                                    Ok(())
                                } else {
                                    enabled.state(c)
                                }
                            },
                            evaluate,
                        ) {
                            chosen = Some(cmd);
                        }
                        if !color_bar && let Some((li, pi)) = plot_of(path) {
                            ui.separator();
                            if let Some(to) = context_menu::duplicate_to(ui, graph, li) {
                                dup = Some((li, pi, to));
                            }
                        }
                    },
                );
                if let Some((li, pi)) = view.hovered_plot
                    && let Some(key) = linked_hover::plot_key(self.project, i, li, pi)
                {
                    self.hover.offer(key);
                }
                if view.focus.as_ref().map(|f| f.layer) != previous_layer {
                    self.actions.push(Action::PanelVisited(i, previous_layer));
                }
                inspector_actions(self.project, i, bar_edits, None, self.actions);
                if let Some(cmd) = chosen {
                    self.actions.push(Action::Run(cmd));
                }
                if let Some((li, pi, to)) = dup {
                    self.actions.extend(duplicate_actions(i, li, pi, to));
                }
                for e in events {
                    self.actions.push(match e {
                        ViewEvent::Select(p) if extend => Action::ToggleSelect(i, p),
                        ViewEvent::Select(p) => Action::Select(i, p),
                        ViewEvent::Format(p, pos) => Action::Format(i, p, Some(pos)),
                        ViewEvent::Set {
                            path,
                            key,
                            value,
                            merge,
                            label,
                        } => Action::SetOne {
                            label: format!(
                                "{label} · {}",
                                graph_view::ObjectNames::new(graph, self.project).label(&path)
                            ),
                            graph: i,
                            path,
                            key,
                            value,
                            merge: format!("{i}:{merge}"),
                        },
                        ViewEvent::Drop(drop) => Action::Drop(drop),
                        ViewEvent::AddReference { layer, axis, value } => Action::AddReference {
                            graph: i,
                            layer,
                            axis,
                            value,
                        },
                        ViewEvent::AddAnnotation(a) => Action::AddAnnotation(i, Box::new(a)),
                        ViewEvent::SetAnnotation {
                            index,
                            annotation,
                            merge,
                        } => Action::SetAnnotation {
                            graph: i,
                            index,
                            annotation: Box::new(annotation),
                            merge,
                        },
                        ViewEvent::AnnotatePoint { layer, plot, row } => Action::AnnotatePoint {
                            graph: i,
                            layer,
                            plot,
                            row,
                        },
                        ViewEvent::GoToRow { layer, plot, row } => Action::GoToRow {
                            graph: i,
                            layer,
                            plot,
                            row,
                        },
                        ViewEvent::SelectPoints(points) => Action::SelectPoints(i, points),
                        ViewEvent::Command(cmd) => Action::Run(cmd),
                        ViewEvent::Fit(event) => Action::Fit(event),
                    });
                }
                if let Some(selection) = toolbar {
                    self.mini_toolbar_ui(ui, i, selection, dock);
                }
            }
            Tab::Workbook(i) => {
                if let Some(wb) = self.project.workbooks.get(i) {
                    let state = self.grids.entry(i).or_default();
                    self.highlights.apply_sheet(self.project, wb, state);
                    state.set_revision(self.revision);
                    egui::Frame::new()
                        .inner_margin(ui.style().spacing.window_margin)
                        .show(ui, |ui| {
                            sheet_bar(ui, self.project, i, self.actions);
                            for e in workbook_view::show(ui, i, wb, state) {
                                self.actions.push(Action::Grid(i, e));
                            }
                            if let Some(key) = state
                                .hovered_column
                                .and_then(|c| linked_hover::column_key(self.project, i, c))
                            {
                                self.hover.offer(key);
                            }
                        });
                }
            }
            Tab::Note(i) => self.note_ui(ui, i, false),
            Tab::Workspace | Tab::Split | Tab::Help | Tab::Preferences | Tab::Start | Tab::Fit => {}
        }
    }
}

/// The name a tab's document is renamed by: the graph, workbook or note name (`None` for
/// the help page).
pub(super) fn doc_name(project: &Project, tab: Tab) -> Option<String> {
    match tab {
        Tab::Graph(g) => project.graphs.get(g).map(|g| g.name.clone()),
        Tab::Workbook(b) => project.workbooks.get(b).map(|w| w.book_name().to_owned()),
        Tab::Note(n) => project.notes.get(n).map(|n| n.name.clone()),
        Tab::Workspace | Tab::Split | Tab::Help | Tab::Preferences | Tab::Start | Tab::Fit => None,
    }
}

/// Memory id of the text being typed while `tab` is renamed in place.
pub(super) fn rename_tab_id(tab: Tab) -> Id {
    Id::new(("rename_tab", tab))
}

/// Starts renaming `tab` in place, with `name` in the field.
pub(super) fn start_tab_rename(ctx: &egui::Context, tab: Tab, name: String) {
    let id = rename_tab_id(tab);
    ctx.data_mut(|d| {
        d.insert_temp(id, name);
        d.insert_temp(id.with("focus"), true);
    });
}

/// The text field over a tab being renamed: Enter or a click elsewhere renames the document,
/// Esc cancels.
pub(super) fn tab_rename_field(
    response: &egui::Response,
    tab: Tab,
    mut text: String,
    actions: &mut Vec<Action>,
) {
    let ctx = &response.ctx;
    let id = rename_tab_id(tab);
    egui::Area::new(id.with("field"))
        .fixed_pos(response.rect.left_top())
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            // egui drops the focus on Esc before the field sees it, and Select parent takes
            // the key: any Esc (in the raw input) cancels.
            let cancel = ui.input(|i| {
                i.raw.events.iter().any(|e| {
                    matches!(
                        e,
                        egui::Event::Key {
                            key: egui::Key::Escape,
                            pressed: true,
                            ..
                        }
                    )
                })
            });
            let r = ui.add(
                egui::TextEdit::singleline(&mut text)
                    .desired_width(response.rect.width().max(140.0)),
            );
            // Focus until the field has it once; then Enter or a click elsewhere ends it.
            let pending = id.with("focus");
            if ctx.data(|d| d.get_temp::<bool>(pending)).is_some() {
                if r.has_focus() {
                    ctx.data_mut(|d| d.remove::<bool>(pending));
                } else {
                    r.request_focus();
                }
            }
            if cancel {
                r.surrender_focus();
                ctx.data_mut(|d| {
                    d.remove::<String>(id);
                    d.remove::<bool>(pending);
                });
            } else if r.lost_focus() {
                ctx.data_mut(|d| d.remove::<String>(id));
                match tab {
                    Tab::Graph(g) => actions.push(Action::Doc(DocOp::RenameGraph(g, text))),
                    Tab::Workbook(b) => actions.push(Action::Doc(DocOp::RenameBook(b, text))),
                    Tab::Note(n) => actions.push(Action::Doc(DocOp::RenameNote(n, text))),
                    Tab::Workspace
                    | Tab::Split
                    | Tab::Help
                    | Tab::Preferences
                    | Tab::Start
                    | Tab::Fit => {}
                }
            } else {
                ctx.data_mut(|d| d.insert_temp(id, text));
            }
        });
}
