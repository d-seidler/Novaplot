//! Right-click menus. Entries are commands from the registry, so labels, shortcuts, tooltips
//! and availability match the main menus, the command palette and the help page.

use egui::{RichText, Ui};
use novaplot_core::props::ObjectPath;

use crate::commands::{
    Cmd, MenuItem, P_AXIS, P_LAYER, P_LEGEND, P_PAGE, P_PLOT, P_SHAPE, P_SHEET_CELL,
    P_SHEET_HEADER, P_SHEET_ROW, P_TEXT, context_menu_items, shortcuts_text, spec,
};
use crate::icons::{IC_CHECKED, IC_UNCHECKED};

/// Which kind of graph part a path points to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GraphPart {
    /// The page or the graph itself.
    Page,
    /// A layer (plot area).
    Layer,
    /// A data plot.
    Plot,
    /// An axis or one of its parts (ticks, labels, title, grid).
    Axis,
    /// The colour scale of a plot.
    ColorBar,
    /// The legend.
    Legend,
    /// The graph title or a text label.
    Text,
    /// A drawn annotation (line, arrow, shape, callout…) or a part of it.
    Annotation,
}

impl GraphPart {
    /// Classifies an object path such as `layer:0/axes/bottom/labels`.
    pub fn of(path: &ObjectPath) -> GraphPart {
        let segs = &path.0;
        if segs.iter().any(|s| s == "axes") {
            return GraphPart::Axis;
        }
        if segs.first().is_some_and(|s| s.starts_with("shape:")) {
            return GraphPart::Annotation;
        }
        match segs.last().map(String::as_str) {
            None | Some("page") => GraphPart::Page,
            _ if segs.iter().any(|s| s == "color_bar") => GraphPart::ColorBar,
            _ if segs.iter().any(|s| s.starts_with("plot:")) => GraphPart::Plot,
            _ if segs.iter().any(|s| s == "legend") => GraphPart::Legend,
            // A text label or the graph title, or a part of it (its font).
            _ if segs.iter().any(|s| s == "title" || s.starts_with("text:")) => GraphPart::Text,
            _ => GraphPart::Layer,
        }
    }

    /// The `P_…` flag of this kind of part in [`CommandSpec::context`](crate::commands::CommandSpec).
    pub fn flag(self) -> u16 {
        match self {
            GraphPart::Page => P_PAGE,
            GraphPart::Layer => P_LAYER,
            GraphPart::Plot => P_PLOT,
            GraphPart::Axis => P_AXIS,
            GraphPart::ColorBar => crate::commands::P_COLOR_BAR,
            GraphPart::Legend => P_LEGEND,
            GraphPart::Text => P_TEXT,
            GraphPart::Annotation => P_SHAPE,
        }
    }
}

/// Which kind of worksheet region a right-click targets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SheetPart {
    /// A column header (`A`, `B`, …).
    Header,
    /// A row header (row number or label row title).
    Row,
    /// A cell inside the grid.
    Cell,
}

impl SheetPart {
    /// The `P_SHEET_…` flag of this worksheet region in
    /// [`CommandSpec::context`](crate::commands::CommandSpec).
    pub fn flag(self) -> u16 {
        match self {
            SheetPart::Header => P_SHEET_HEADER,
            SheetPart::Row => P_SHEET_ROW,
            SheetPart::Cell => P_SHEET_CELL,
        }
    }
}

/// Where "Duplicate to" puts the copy of a plot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DuplicateTo {
    /// At the end of this layer of the same graph.
    Layer(usize),
    /// Into a new inset of the plot's area ([`Cmd::AddInsetWithPlot`]).
    NewInset,
}

/// The "Duplicate to ▸" submenu of a plot in layer `from` of `graph`: every layer of the
/// graph (its own one included) and a new inset. Returns the choice.
pub fn duplicate_to(ui: &mut Ui, graph: &novaplot_plot::Graph, from: usize) -> Option<DuplicateTo> {
    let mut chosen = None;
    ui.menu_button("Duplicate to", |ui| {
        for li in 0..graph.layers.len() {
            let mut label = crate::plot_setup::layer_label(graph, li);
            if li == from {
                label.push_str(" (this layer)");
            }
            if ui
                .button(label)
                .on_hover_text("Plot the same data again in this layer, with the same style.")
                .clicked()
            {
                chosen = Some(DuplicateTo::Layer(li));
                ui.close();
            }
        }
        ui.separator();
        if command_item(ui, Cmd::AddInsetWithPlot, true) {
            chosen = Some(DuplicateTo::NewInset);
        }
    });
    chosen
}

/// One menu entry for a command: label, shortcut hint, tooltip; disabled when not available.
/// Returns true if it was clicked.
pub fn command_item(ui: &mut Ui, cmd: Cmd, enabled: bool) -> bool {
    let state = if enabled { Ok(()) } else { Err(String::new()) };
    command_item_checked(ui, cmd, state, None)
}

/// [`command_item`] for a command whose state is known with its reason
/// ([`CommandStates::state`](crate::availability::CommandStates::state)): a greyed-out entry
/// says why it cannot run (an empty reason shows the description).
pub fn command_item_state(ui: &mut Ui, cmd: Cmd, state: Result<(), String>) -> bool {
    command_item_checked(ui, cmd, state, None)
}

fn command_item_checked(
    ui: &mut Ui,
    cmd: Cmd,
    state: Result<(), String>,
    checked: Option<bool>,
) -> bool {
    let s = spec(cmd);
    let enabled = state.is_ok();
    let why = match state {
        Err(why) if !why.is_empty() => why,
        _ => s.description.to_owned(),
    };
    let keys = shortcuts_text(s);
    let label = match checked {
        Some(on) => format!("{} {}", if on { IC_CHECKED } else { IC_UNCHECKED }, s.label),
        None => s.label.to_owned(),
    };
    let mut button = egui::Button::new(label);
    if !keys.is_empty() {
        button = button.shortcut_text(RichText::new(keys).weak());
    }
    let r = ui
        .add_enabled(enabled, button)
        .on_hover_text(s.description)
        .on_disabled_hover_text(why);
    if r.clicked() {
        ui.close();
        true
    } else {
        false
    }
}

/// The items of the right-click menu for `part` without the commands `shown` leaves out; a
/// group (or submenu) that loses all its commands goes, and so does its separator.
pub fn visible_items(part: u16, shown: &dyn Fn(Cmd) -> bool) -> Vec<MenuItem> {
    let mut out: Vec<MenuItem> = Vec::new();
    for item in context_menu_items(part) {
        match item {
            MenuItem::Separator => {
                if out
                    .last()
                    .is_some_and(|i| !matches!(i, MenuItem::Separator))
                {
                    out.push(MenuItem::Separator);
                }
            }
            MenuItem::Command(c) if shown(c.cmd) => out.push(MenuItem::Command(c)),
            MenuItem::Command(_) => {}
            MenuItem::Submenu(title, cmds) => {
                let cmds: Vec<_> = cmds.into_iter().filter(|c| shown(c.cmd)).collect();
                if !cmds.is_empty() {
                    out.push(MenuItem::Submenu(title, cmds));
                }
            }
        }
    }
    if matches!(out.last(), Some(MenuItem::Separator)) {
        out.pop();
    }
    out
}

fn menu_for(
    ui: &mut Ui,
    part: u16,
    state: &dyn Fn(Cmd) -> Result<(), String>,
    checked: &dyn Fn(Cmd) -> Option<bool>,
    shown: &dyn Fn(Cmd) -> bool,
) -> Option<Cmd> {
    let mut chosen = None;
    for item in visible_items(part, shown) {
        match item {
            MenuItem::Separator => {
                ui.separator();
            }
            MenuItem::Command(c) => {
                if command_item_checked(ui, c.cmd, state(c.cmd), checked(c.cmd)) {
                    chosen = Some(c.cmd);
                }
            }
            MenuItem::Submenu(title, cmds) => {
                ui.menu_button(title, |ui| {
                    for c in cmds {
                        if command_item_checked(ui, c.cmd, state(c.cmd), checked(c.cmd)) {
                            chosen = Some(c.cmd);
                        }
                    }
                });
            }
        }
    }
    if chosen.is_some() {
        egui::Popup::close_all(ui.ctx());
    }
    chosen
}

/// The menu for a graph part: the commands the registry places in the menus of this kind of
/// part ([`crate::commands::context_groups`]), groups separated by lines, submenus as they are named there.
/// `state` tells for each command whether it can run, or why not (shown on a greyed-out entry).
pub fn graph_menu(
    ui: &mut Ui,
    path: &ObjectPath,
    state: &dyn Fn(Cmd) -> Result<(), String>,
    evaluate: bool,
) -> Option<Cmd> {
    // Keep the plot action list within reach on short graph tabs and tiles.
    if matches!(GraphPart::of(path), GraphPart::Plot) {
        ui.spacing_mut().item_spacing.y = ui.spacing().item_spacing.y.min(1.0);
    }
    menu_for(ui, GraphPart::of(path).flag(), state, &|_| None, &|cmd| {
        cmd != Cmd::FitEvaluate || evaluate
    })
}

/// The right-click menu of the workspace: [`P_CANVAS`](crate::commands::P_CANVAS) for the
/// empty canvas, [`P_FRAME`](crate::commands::P_FRAME) for
/// the title bar of a frame. `state` tells whether a command can run (or why not), `shown`
/// leaves out the commands that do not apply to what was clicked (Align with one frame
/// selected, Dock back for a frame not in a window of its own).
pub fn canvas_menu(
    ui: &mut Ui,
    part: u16,
    state: &dyn Fn(Cmd) -> Result<(), String>,
    shown: &dyn Fn(Cmd) -> bool,
) -> Option<Cmd> {
    menu_for(ui, part, state, &|_| None, shown)
}

/// The right-click menu for a worksheet part (`part`), built from [`COMMANDS`](crate::commands::COMMANDS).
/// `state` tells for each command whether it can run, or why not (shown on a greyed-out entry).
pub fn sheet_menu(
    ui: &mut Ui,
    part: SheetPart,
    state: &dyn Fn(Cmd) -> Result<(), String>,
    checked: &dyn Fn(Cmd) -> Option<bool>,
) -> Option<Cmd> {
    menu_for(ui, part.flag(), state, checked, &|_| true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::context_groups;

    #[test]
    fn parts_are_classified() {
        let p = |s: &str| GraphPart::of(&ObjectPath::parse(s));
        assert_eq!(p(""), GraphPart::Page);
        assert_eq!(p("page"), GraphPart::Page);
        assert_eq!(p("title"), GraphPart::Text);
        assert_eq!(p("text:2"), GraphPart::Text);
        assert_eq!(p("layer:0"), GraphPart::Layer);
        assert_eq!(p("layer:0/plot:1"), GraphPart::Plot);
        assert_eq!(p("layer:0/plot:1/symbol"), GraphPart::Plot);
        assert_eq!(p("layer:0/axes/bottom/labels"), GraphPart::Axis);
        assert_eq!(p("layer:0/legend"), GraphPart::Legend);
        assert_eq!(p("layer:0/legend/font"), GraphPart::Legend);
        assert_eq!(p("shape:3"), GraphPart::Annotation);
        assert_eq!(p("shape:3/text/font"), GraphPart::Annotation);
    }

    /// The workspace menus come from the registry; a group whose commands are all left out
    /// leaves no separator behind (none first, last or twice in a row).
    #[test]
    fn canvas_and_frame_menus_drop_empty_groups() {
        use crate::commands::{P_CANVAS, P_FRAME};
        let cmds = |items: &[MenuItem]| -> Vec<Cmd> {
            items
                .iter()
                .filter_map(|i| match i {
                    MenuItem::Command(c) => Some(c.cmd),
                    _ => None,
                })
                .collect()
        };
        let canvas = visible_items(P_CANVAS, &|_| true);
        assert!(cmds(&canvas).contains(&Cmd::NewGraph));
        assert!(cmds(&canvas).contains(&Cmd::AlignFramesLeft));
        assert!(!cmds(&canvas).contains(&Cmd::CloseTab));
        let frame = visible_items(P_FRAME, &|_| true);
        for cmd in [Cmd::MaximizeFrame, Cmd::ShowDependents, Cmd::CloseTab] {
            assert!(cmds(&frame).contains(&cmd), "{cmd:?}");
        }
        assert!(!cmds(&frame).contains(&Cmd::NewGraph));

        let only = |keep: &'static [Cmd]| visible_items(P_FRAME, &|c| keep.contains(&c));
        let items = only(&[Cmd::CloseTab, Cmd::ShowDependents]);
        assert_eq!(items.len(), 3, "two groups, one separator");
        assert!(matches!(items[1], MenuItem::Separator));
        assert!(only(&[]).is_empty());
        let items = only(&[Cmd::MaximizeFrame]);
        assert_eq!(cmds(&items), [Cmd::MaximizeFrame]);
        assert_eq!(items.len(), 1);
    }

    /// Regression: a part of a text label or the graph title (e.g. its font) got the layer's
    /// menu (Add plot, Delete layer…) instead of the text's. Every part of a text, plot,
    /// axis, legend or annotation gets the menu of that object.
    #[test]
    fn parts_get_the_menu_of_their_object() {
        use novaplot_core::props::Inspect;
        fn walk(obj: &dyn Inspect, path: ObjectPath, parent: GraphPart, bad: &mut Vec<String>) {
            let part = GraphPart::of(&path);
            if !matches!(parent, GraphPart::Page | GraphPart::Layer)
                && part != parent
                && !(parent == GraphPart::Plot
                    && path.0.last().is_some_and(|s| s == "color_bar")
                    && part == GraphPart::ColorBar)
            {
                bad.push(format!("{path}: {part:?} under {parent:?}"));
            }
            for (seg, child) in obj.children() {
                walk(child, path.child(seg), part, bad);
            }
        }
        let mut s = novaplot_session::Session::new(novaplot_session::Project::demo());
        crate::annotate::add_demo(&mut s).unwrap();
        s.selection = ObjectPath::parse("layer:0");
        s.execute(spec(Cmd::AddText).id).unwrap();
        let mut bad = Vec::new();
        walk(
            &s.project.graphs[0],
            ObjectPath::root(),
            GraphPart::Page,
            &mut bad,
        );
        assert!(bad.is_empty(), "{bad:#?}");
    }

    const PARTS: [GraphPart; 8] = [
        GraphPart::ColorBar,
        GraphPart::Page,
        GraphPart::Layer,
        GraphPart::Plot,
        GraphPart::Axis,
        GraphPart::Legend,
        GraphPart::Text,
        GraphPart::Annotation,
    ];

    /// Every part has a menu from the registry that starts with Format and Properties and
    /// lists only commands that work.
    #[test]
    fn menus_come_from_the_registry_and_use_ready_commands() {
        for part in PARTS {
            let groups = context_groups(part.flag());
            let first: Vec<Cmd> = groups[0].1.iter().map(|c| c.cmd).collect();
            assert_eq!(first, [Cmd::Format, Cmd::Properties], "{part:?}");
            for (_, cmds) in &groups {
                for s in cmds {
                    assert!(
                        s.is_ready(),
                        "{part:?} menu has unavailable command {}",
                        s.id
                    );
                }
            }
        }
    }

    /// The menus hold what belongs to the part: a plot has Fit and its plot types, a layer
    /// the drawing tools and panel layouts, a text neither.
    #[test]
    fn menus_hold_what_belongs_to_the_part() {
        let menu = |part: GraphPart| context_groups(part.flag());
        let has = |part, cmd| {
            menu(part)
                .iter()
                .any(|(_, c)| c.iter().any(|s| s.cmd == cmd))
        };
        let submenus = |part| -> Vec<&str> { menu(part).iter().filter_map(|(t, _)| *t).collect() };
        assert!(has(GraphPart::Plot, Cmd::Fit) && has(GraphPart::Plot, Cmd::CopyPlot));
        assert_eq!(
            submenus(GraphPart::Plot),
            ["Copy fit parameters", "Peaks", "Diffraction", "Plot type"]
        );
        assert_eq!(submenus(GraphPart::Layer), ["Draw", "Arrange panels"]);
        assert_eq!(submenus(GraphPart::Page), ["Draw", "Arrange panels"]);
        assert!(has(GraphPart::Layer, Cmd::AddPlot) && has(GraphPart::Layer, Cmd::PastePlot));
        assert!(has(GraphPart::Axis, Cmd::AddAxisBreak) && !has(GraphPart::Axis, Cmd::AddPlot));
        assert!(has(GraphPart::Legend, Cmd::ToggleLegend));
        for part in [GraphPart::Text, GraphPart::Annotation] {
            assert!(has(part, Cmd::DeleteSelection) && has(part, Cmd::Duplicate));
            assert!(!has(part, Cmd::AddPlot), "{part:?}");
            assert!(has(part, Cmd::GroupObjects) && has(part, Cmd::BringToFront));
            assert_eq!(submenus(part), ["Order", "Align"], "{part:?}");
        }
    }

    /// In the whole window: a right-click on a plot in the project panel opens its menu, and
    /// choosing Copy plot there copies that plot.
    #[test]
    fn right_click_on_a_panel_plot_opens_its_menu() {
        use crate::app::testkit::*;
        let mut app = test_app();
        session_mut(&mut app).plot_clipboard = None;
        open_panel_plots(&mut app, 0);
        let entry = texts(&mut app)
            .into_iter()
            .find(|(t, r)| r.min.x < 200.0 && t.ends_with(" Measured"))
            .expect("plot entry")
            .1;
        right_click_at(&mut app, entry.center());
        assert!(egui::Popup::is_any_open(&app_ctx(&app)), "the menu is open");
        let copy = text_rect(&mut app, "Copy plot").center();
        click_at(&mut app, copy, 1);
        run_frame(&mut app, vec![]);
        let copied = session(&app)
            .plot_clipboard
            .as_ref()
            .expect("a plot is copied");
        assert_eq!(copied.name, "Measured");
    }

    #[test]
    fn sheet_menus_come_from_registry_and_hold_expected_entries() {
        for part in [SheetPart::Header, SheetPart::Row, SheetPart::Cell] {
            for (_, cmds) in context_groups(part.flag()) {
                for s in cmds {
                    assert!(
                        s.is_ready(),
                        "{part:?} menu has unavailable command {}",
                        s.id
                    );
                }
            }
        }
        let items = context_menu_items(SheetPart::Header.flag());
        let sort_cmds = items
            .iter()
            .find_map(|i| match i {
                MenuItem::Submenu("Sort worksheet by this column", cmds) => {
                    Some(cmds.iter().map(|c| c.cmd).collect::<Vec<_>>())
                }
                _ => None,
            })
            .expect("Sort worksheet by this column submenu in header menu");
        assert_eq!(sort_cmds, [Cmd::SortAscending, Cmd::SortDescending]);
        let has = |part: SheetPart, cmd: Cmd| {
            context_groups(part.flag())
                .iter()
                .any(|(_, cmds)| cmds.iter().any(|s| s.cmd == cmd))
        };
        assert!(has(SheetPart::Header, Cmd::SetColumnValues));
        assert!(has(SheetPart::Header, Cmd::RenameColumn));
        assert!(has(SheetPart::Header, Cmd::DeleteColumns));
        assert!(has(SheetPart::Row, Cmd::Copy));
        assert!(has(SheetPart::Row, Cmd::DeleteCells));
        assert!(has(SheetPart::Cell, Cmd::EditCell));
        assert!(has(SheetPart::Cell, Cmd::ClearCells));
        assert!(has(SheetPart::Cell, Cmd::CopyWithHeaders));
    }
}
