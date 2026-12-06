//! The command registry: the single source of truth for every user action.
//!
//! Menus, the toolbar, keyboard shortcuts, tooltips, the command palette and the help page
//! are all generated from [`COMMANDS`]. A new feature becomes visible everywhere by adding one
//! entry here.

mod arguments;
pub(crate) use arguments::column_fill;
use arguments::*;
use egui::{Key, KeyboardShortcut, Modifiers};
use novaplot_session::command_args::{ArgumentSpec, StyleCommand, style_fields};

/// Identifier of a user action.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[allow(missing_docs)]
pub enum Cmd {
    NewProject,
    OpenProject,
    OpenInNewWindow,
    SaveProject,
    SaveProjectAs,
    StartScreen,
    NewFromTemplate,
    SaveAsTemplate,
    ImportData,
    ImportAgain,
    ExportGraph,
    ExportAll,
    SendPowerPoint,
    SendWord,
    ExportData,
    Quit,
    Undo,
    Redo,
    DeleteSelection,
    Duplicate,
    CopyFormat,
    PasteFormat,
    CopyPlot,
    PastePlot,
    CopyGraph,
    CopyObject,
    PasteObject,
    CopyHtml,
    SelectParent,
    SelectCurveHere,
    SelectSameKind,
    SelectSameStyle,
    SelectSameData,
    Preferences,
    CommandPalette,
    Format,
    Properties,
    ToggleProjectPanel,
    ToggleInspector,
    ToggleHistoryPanel,
    ToggleResultsPanel,
    ToggleConsole,
    SplitView,
    ResetLayout,
    ZoomToFit,
    ZoomIn,
    ZoomOut,
    WheelZoomsData,
    PresentationView,
    PresentInNewWindow,
    ToggleTheme,
    DataReader,
    Cursors,
    SelectPoints,
    CloseTab,
    CloseOtherTabs,
    MaximizeFrame,
    NextTab,
    Back,
    Forward,
    PreviousTab,
    RenameTab,
    DuplicateTab,
    ZoomToFitAll,
    ZoomToSelection,
    Zoom100,
    ToggleMinimap,
    Cascade,
    Tile,
    TileVertical,
    ArrangeByType,
    ShowAllInFolder,
    OpenBeside,
    ShowOnCanvas,
    MaximiseInFolder,
    AlignFramesLeft,
    AlignFramesTop,
    DistributeFramesHorizontally,
    DistributeFramesVertically,
    NewWindow,
    MoveToNewWindow,
    DockBack,
    CloseWindow,
    NextWindow,
    MinimizeWindow,
    ShowInFolder,
    RemoveFromFolder,
    UnlinkCopy,
    GoToHomeFolder,
    ShowDependents,
    ShowSourcesHere,
    GoToData,
    ShowPlotsOfColumn,
    FocusLayer,
    NextPanel,
    PreviousPanel,
    ShowWholePage,
    Emphasis,
    SetColumnValues,
    AddColumn,
    AddSheet,
    DuplicateSheet,
    CopySheet,
    PasteSheet,
    Recalculate,
    MaskCells,
    UnmaskCells,
    MaskSelectedRows,
    UnmaskSelectedRows,
    CopySelectedRows,
    NewSheetFromRows,
    CopyWithHeaders,
    PasteValuesOnly,
    Cut,
    Copy,
    Paste,
    CopyHeaderShortName,
    CopyHeaderLongName,
    CopyHeaderUnits,
    CopyHeaderComments,
    Find,
    Replace,
    GoToRow,
    FillDown,
    FillRowNumbers,
    FillLinear,
    FillUniform,
    FillNormal,
    RenameColumn,
    DeleteColumns,
    EditCell,
    ClearCells,
    RoleX,
    RoleY,
    RoleZ,
    RoleXErr,
    RoleYErr,
    RoleLabel,
    RoleGroup,
    RoleIgnore,
    InsertCells,
    DeleteCells,
    SelectRows,
    SelectColumns,
    SortAscending,
    SortDescending,
    FilterColumn,
    ClearFilters,
    StackColumns,
    UnstackColumns,
    Transpose,
    PivotTable,
    MergeSheets,
    ReduceRows,
    RemoveDuplicates,
    NumberFormat,
    SetDigits,
    ConvertUnits,
    HideColumns,
    ShowAllColumns,
    FreezePanes,
    FreezeHeaderRowsOnly,
    UnfreezePanes,
    NewGraph,
    CloneGraphWithData,
    CloneBookWithData,
    ReloadBook,
    ReplaceSource,
    WatchSource,
    NewWorkbook,
    NewNote,
    NoteBold,
    NoteItalic,
    NoteStrike,
    NoteCode,
    NoteH1,
    NoteH2,
    NoteH3,
    NoteParagraph,
    NoteBullets,
    NoteNumbers,
    NoteChecklist,
    NoteQuote,
    NoteFence,
    NoteRule,
    NoteMath,
    NoteDisplay,
    NoteLink,
    NoteColor,
    NoteSmaller,
    NoteLarger,
    NoteSize,
    NoteHighlight,
    NoteClear,
    NoteLeft,
    NoteCenter,
    NoteRight,
    NewFolder,
    MoveToFolder,
    AddPlot,
    AddLayer,
    AddInsetWithPlot,
    FindPole,
    AddRightY,
    AddPanel,
    StackPanels,
    SwapPanels,
    FitLayersToPage,
    ApplyStyle,
    ApplyStyleAll,
    SaveStyleAs,
    DeleteStyle,
    ScaleFonts,
    ScaleLines,
    SaveDefaultStyle,
    ClearDefaultStyle,
    FollowData,
    Panels2x1,
    Panels1x2,
    Panels2x2,
    Panels3x1,
    AddAxisBreak,
    AddTickRow,
    AddText,
    ToggleLegend,
    BarReverse,
    BarAuto,
    BarLog,
    BarTicks,
    BarHide,
    ToggleGrid,
    /// Restore automatic mini toolbar placement for the selected kind of part.
    MiniToolbarReset,
    /// Put the mini toolbar in a strip above the graph.
    MiniToolbarDock,
    Rescale,
    ToolSelect,
    ToolText,
    ToolArrow,
    ToolLine,
    ToolRectangle,
    ToolEllipse,
    ToolBracket,
    ToolDimension,
    ToolZoom,
    BringToFront,
    SendToBack,
    BringForward,
    SendBackward,
    GroupObjects,
    UngroupObjects,
    AlignLeft,
    AlignCenter,
    AlignRight,
    AlignTop,
    AlignMiddle,
    AlignBottom,
    DistributeHorizontally,
    DistributeVertically,
    ToolPan,
    PlotAsLine,
    PlotAsScatter,
    PlotAsLineSymbol,
    PlotAsColumn,
    PlotAsArea,
    PlotSetup,
    QuickPlot,
    SheetPlotLine,
    SheetPlotScatter,
    SheetPlotLineSymbol,
    SheetPlotColumn,
    SheetPlotArea,
    SheetPlotHistogram,
    SheetPlotBox,
    SheetPlotViolin,
    SheetPlotStrip,
    SheetPlotQq,
    SheetPlotEcdf,
    SheetPlotDoubleY,
    LayerContents,
    Fit,
    StatsOnColumns,
    CurveStatistics,
    Smooth,
    ChangeParameters,
    FitWorkbench,
    FitCopyText,
    FitCopyTsv,
    FitCopyLatex,
    FitResultBox,
    FitLayer,
    FitRefit,
    FitEvaluate,
    FitCopyMcp,
    GridXyz,
    Differentiate,
    Integrate,
    Normalize,
    Interpolate,
    StatsHypothesis,
    StatsAnova,
    StatsNonparametric,
    StatsCorrelation,
    StatsDistribution,
    StatsMultivariate,
    StatsSurvival,
    StatsControlChart,
    StatsCapability,
    StatsAutocorrelation,
    StatsArima,
    StatsSmoothing,
    StatsDecomposition,
    StatsUnitRoot,
    SignalFft,
    SignalPsd,
    SignalFilter,
    SignalCorrelate,
    SignalConvolve,
    SignalSnr,
    SignalSpectrogram,
    SignalCwt,
    SignalDenoise,
    SignalHilbert,
    SignalLombScargle,
    PeaksBaseline,
    PeaksFind,
    PeaksIntegrate,
    PeaksFit,
    XrdPeakTable,
    XrdStripKa2,
    XrdSizeStrain,
    XrdLattice,
    XrdRocking,
    XrdReferenceLines,
    XrdSeries,
    XrdPoleCorrect,
    XrdDAxis,
    Help,
    Guide,
    SaveGuidePdf,
    KeyboardShortcuts,
    AiAccess,
    ReportIssue,
    CheckUpdates,
    About,
}

/// A top-level menu. It is also the section of a command on the help page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Menu {
    /// Project files, new documents, import and export.
    File,
    /// Undo, clipboard, find, selection.
    Edit,
    /// Panels, zoom, tools for exploring a graph, tabs.
    View,
    /// Worksheet columns, cells, sheets and reshaping.
    Data,
    /// New graphs, plot setup, plot types.
    Plot,
    /// Layers, panels, axes, legend, grid, drawing tools.
    Format,
    /// Curve fitting, column math, signal processing, peaks.
    Analysis,
    /// Statistical tests with report sheets.
    Statistics,
    /// Native windows of the project and the frames of the workspace.
    Window,
    /// Help.
    Help,
}

impl Menu {
    /// All menus in menu-bar order.
    pub const ALL: [Menu; 10] = [
        Menu::File,
        Menu::Edit,
        Menu::View,
        Menu::Data,
        Menu::Plot,
        Menu::Format,
        Menu::Analysis,
        Menu::Statistics,
        Menu::Window,
        Menu::Help,
    ];

    /// Menu title.
    pub fn label(self) -> &'static str {
        match self {
            Menu::File => "File",
            Menu::Edit => "Edit",
            Menu::View => "View",
            Menu::Data => "Data",
            Menu::Plot => "Plot",
            Menu::Format => "Format",
            Menu::Analysis => "Analysis",
            Menu::Statistics => "Statistics",
            Menu::Window => "Window",
            Menu::Help => "Help",
        }
    }

    /// The area of the interface the menu belongs to: its colour tints the toolbar icons of
    /// its commands and the title line of its dialogs.
    pub fn area(self) -> crate::theme::Area {
        use crate::theme::Area;
        match self {
            Menu::Data => Area::Data,
            Menu::Plot => Area::Graph,
            Menu::Format => Area::Draw,
            Menu::Analysis => Area::Analysis,
            Menu::Statistics => Area::Statistics,
            Menu::File | Menu::Edit | Menu::View | Menu::Window | Menu::Help => Area::Neutral,
        }
    }

    /// What the menu shows, top to bottom: the commands placed in it, ordered by group and
    /// then by their order in [`COMMANDS`]. A new group starts with [`MenuItem::Separator`];
    /// a submenu stands where its first command would be.
    pub fn items(self) -> Vec<MenuItem> {
        let placed = COMMANDS
            .iter()
            .flat_map(|c| c.places.iter().map(move |p| (p, c)))
            .filter(|(p, _)| p.menu == self)
            .map(|(p, c)| (p.group, p.submenu, c))
            .collect();
        build_menu_items(placed)
    }
}

fn build_menu_items(
    mut placed: Vec<(u8, Option<&'static str>, &'static CommandSpec)>,
) -> Vec<MenuItem> {
    placed.sort_by_key(|(g, _, _)| *g);
    let mut out: Vec<MenuItem> = Vec::new();
    let mut group = None;
    for (g, submenu, c) in placed {
        if group.is_some_and(|prev| prev != g) {
            out.push(MenuItem::Separator);
        }
        group = Some(g);
        match submenu {
            None => out.push(MenuItem::Command(c)),
            Some(title) => {
                let existing = out.iter_mut().find_map(|i| match i {
                    MenuItem::Submenu(t, cmds) if *t == title => Some(cmds),
                    _ => None,
                });
                match existing {
                    Some(cmds) => cmds.push(c),
                    None => out.push(MenuItem::Submenu(title, vec![c])),
                }
            }
        }
    }
    out
}

/// One entry of a menu ([`Menu::items`]).
#[derive(Debug, Clone)]
pub enum MenuItem {
    /// A command.
    Command(&'static CommandSpec),
    /// A submenu with its commands.
    Submenu(&'static str, Vec<&'static CommandSpec>),
    /// A line between two groups.
    Separator,
}

/// Where a command stands in the menu bar. A command can have several places; the first one
/// is its place on the help page and in the command palette.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Place {
    /// The menu.
    pub menu: Menu,
    /// Group within the menu: groups are shown in ascending order with a line between them.
    pub group: u8,
    /// Title of the submenu the command is in, if any.
    pub submenu: Option<&'static str>,
}

/// A place directly in `menu`.
const fn m(menu: Menu, group: u8) -> Place {
    Place {
        menu,
        group,
        submenu: None,
    }
}

/// A place in the submenu `title` of `menu`.
const fn s(menu: Menu, group: u8, title: &'static str) -> Place {
    Place {
        menu,
        group,
        submenu: Some(title),
    }
}

/// What is in front when a command is looked up: decides which of two commands with the same
/// shortcut runs and which buttons the context part of the toolbar shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrontKind {
    /// A note document.
    Note,
    /// A worksheet tab.
    Worksheet,
    /// A graph tab.
    Graph,
    /// Anything else (help, no document).
    Other,
}

/// Where a command belongs: a set of [`FrontKind`]s.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Scope(u8);

impl Scope {
    /// Only in a note.
    pub const NOTE: Scope = Scope(8);
    /// Outside a note, where document formatting shortcuts have other meanings.
    pub const NOT_NOTE: Scope = Scope(7);
    /// Only while a worksheet is in front.
    pub const WORKSHEET: Scope = Scope(1);
    /// Only while a graph is in front.
    pub const GRAPH: Scope = Scope(2);
    /// Everywhere except in a worksheet.
    pub const NOT_WORKSHEET: Scope = Scope(2 | 4 | 8);
    /// While a worksheet or a graph is in front.
    pub const DOCUMENT: Scope = Scope(1 | 2);
    /// Everywhere (the default).
    pub const ALWAYS: Scope = Scope(15);

    /// `true` if the scope includes `front`.
    pub fn contains(self, front: FrontKind) -> bool {
        let bit = match front {
            FrontKind::Note => 8,
            FrontKind::Worksheet => 1,
            FrontKind::Graph => 2,
            FrontKind::Other => 4,
        };
        self.0 & bit != 0
    }

    /// `true` if some [`FrontKind`] is in both scopes.
    pub fn overlaps(self, other: Scope) -> bool {
        self.0 & other.0 != 0
    }
}

/// Place of a command on the toolbar. Buttons of one group stand together, groups in
/// ascending order. Commands of one group with the same [`CommandSpec::toolbar_menu`] share
/// one drop-down button ([`ToolbarSlot::Menu`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Toolbar {
    /// Not on the toolbar.
    No,
    /// Always shown (group).
    Fixed(u8),
    /// Shown while what is in front is in the command's [`Scope`] (group).
    Context(u8),
}

/// Icon of a command, defined with the rest of the icon set in [`crate::icons`].
pub use crate::icons::Icon;

/// What must exist for a command to run: a set of the `N_…` flags. The check and the reason
/// shown when it fails are in [`crate::availability`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Needs(pub u16);

/// An active graph.
pub const N_GRAPH: u16 = 1;
/// An active workbook.
pub const N_BOOK: u16 = 1 << 1;
/// A selected plot.
pub const N_PLOT: u16 = 1 << 2;
/// A selected axis.
pub const N_AXIS: u16 = 1 << 3;
/// At least one graph in the project.
pub const N_GRAPHS: u16 = 1 << 4;
/// At least one workbook in the project.
pub const N_BOOKS: u16 = 1 << 5;
/// A document tab in front.
pub const N_TAB: u16 = 1 << 6;
/// A workbook or graph tab in front (the help tab has no name).
pub const N_NAMED_TAB: u16 = 1 << 7;
/// The window shows a canvas (the main window or a canvas window, not a document window).
pub const N_CANVAS: u16 = 1 << 8;
/// A front note document.
pub const N_NOTE: u16 = 1 << 9;
/// A selected colour bar.
pub const N_COLOR_BAR: u16 = 1 << 10;

impl Needs {
    /// `true` if `flag` (one of the `N_…` constants) is needed.
    pub fn has(self, flag: u16) -> bool {
        self.0 & flag != 0
    }
}

/// The page or the graph itself.
pub const P_PAGE: u16 = 1;
/// A layer.
pub const P_LAYER: u16 = 1 << 1;
/// A data plot.
pub const P_PLOT: u16 = 1 << 2;
/// An axis or one of its parts.
pub const P_AXIS: u16 = 1 << 3;
/// The legend.
pub const P_LEGEND: u16 = 1 << 4;
/// The graph title or a text label.
pub const P_TEXT: u16 = 1 << 5;
/// A drawn annotation.
pub const P_SHAPE: u16 = 1 << 6;
/// A colour bar.
pub const P_COLOR_BAR: u16 = 1 << 12;
/// Every kind of graph part.
pub const P_ALL: u16 = 0x7f | P_COLOR_BAR;
/// A worksheet column header.
pub const P_SHEET_HEADER: u16 = 1 << 7;
/// A worksheet row header (number or label title).
pub const P_SHEET_ROW: u16 = 1 << 8;
/// A worksheet cell (data, label or append row).
pub const P_SHEET_CELL: u16 = 1 << 9;
/// The empty canvas of the workspace (between the frames).
pub const P_CANVAS: u16 = 1 << 10;
/// The title bar of a frame on the workspace; with several frames selected the commands act
/// on all of them.
pub const P_FRAME: u16 = 1 << 11;

/// Place of a command in the right-click menus of graph parts or worksheet areas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ContextPlace {
    /// The kinds of parts whose menu lists the command (`P_…` flags).
    pub parts: u16,
    /// Group within the menu, as in [`Place::group`].
    pub group: u8,
    /// Title of the submenu the command is in, if any.
    pub submenu: Option<&'static str>,
}

/// Implementation state of a command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// Works.
    Ready,
    /// Shown but disabled; the text says when it arrives.
    Planned(&'static str),
}

/// Static description of a command. Everything the interface shows about a command comes
/// from here: its menu places, toolbar button, right-click menus, shortcut, tooltip, help
/// entry and when it is available.
#[derive(Debug, Clone, Copy)]
pub struct CommandSpec {
    /// The command.
    pub cmd: Cmd,
    /// Stable identifier for scripts and settings (`"file.save"`).
    pub id: &'static str,
    /// Menu label.
    pub label: &'static str,
    /// Tooltip / help description.
    pub description: &'static str,
    /// Typed inputs, in the order shown to the user. Empty for commands without arguments.
    pub arguments: &'static [ArgumentSpec],
    /// Places in the menu bar; the first one is the main place.
    pub places: &'static [Place],
    /// Icon.
    pub icon: Icon,
    /// Primary keyboard shortcut.
    pub shortcut: Option<KeyboardShortcut>,
    /// Alternative shortcut.
    pub alt_shortcut: Option<KeyboardShortcut>,
    /// Whether the command works yet.
    pub status: Status,
    /// Where the command belongs. Two commands may share a shortcut if their scopes do not
    /// overlap; the context part of the toolbar shows a command while its scope is in front.
    pub scope: Scope,
    /// Place on the toolbar.
    pub toolbar: Toolbar,
    /// Title of the drop-down button of the toolbar the command is in (`None`: a button of its
    /// own).
    pub toolbar_menu: Option<&'static str>,
    /// What must exist for the command to run.
    pub needs: Needs,
    /// Place in the right-click menus of graph parts or worksheet areas.
    pub context: Option<ContextPlace>,
    /// Optional second right-click menu place.
    pub extra_context: Option<ContextPlace>,
    /// Used often: must have a shortcut, and is a candidate for the mini toolbar.
    pub frequent: bool,
}

impl CommandSpec {
    #[allow(clippy::too_many_arguments)]
    const fn new(
        cmd: Cmd,
        id: &'static str,
        places: &'static [Place],
        icon: Icon,
        label: &'static str,
        description: &'static str,
        shortcut: Option<KeyboardShortcut>,
        alt_shortcut: Option<KeyboardShortcut>,
        status: Status,
    ) -> Self {
        Self {
            cmd,
            id,
            label,
            description,
            places,
            icon,
            shortcut,
            alt_shortcut,
            status,
            arguments: &[],
            scope: Scope::ALWAYS,
            toolbar: Toolbar::No,
            toolbar_menu: None,
            needs: Needs(0),
            context: None,
            extra_context: None,
            frequent: false,
        }
    }

    const fn args(mut self, fields: &'static [ArgumentSpec]) -> Self {
        self.arguments = fields;
        self
    }

    const fn scope(mut self, scope: Scope) -> Self {
        self.scope = scope;
        self
    }

    const fn bar(mut self, toolbar: Toolbar) -> Self {
        self.toolbar = toolbar;
        self
    }

    /// On the toolbar in the drop-down button `title` of group `toolbar`.
    const fn bar_menu(mut self, toolbar: Toolbar, title: &'static str) -> Self {
        self.toolbar = toolbar;
        self.toolbar_menu = Some(title);
        self
    }

    const fn needs(mut self, flags: u16) -> Self {
        self.needs = Needs(flags);
        self
    }

    const fn ctx(mut self, parts: u16, group: u8) -> Self {
        self.context = Some(ContextPlace {
            parts,
            group,
            submenu: None,
        });
        self
    }

    const fn ctx_sub(mut self, parts: u16, group: u8, title: &'static str) -> Self {
        self.context = Some(ContextPlace {
            parts,
            group,
            submenu: Some(title),
        });
        self
    }

    const fn ctx2(mut self, parts: u16, group: u8) -> Self {
        self.extra_context = Some(ContextPlace {
            parts,
            group,
            submenu: None,
        });
        self
    }

    const fn ctx2_sub(mut self, parts: u16, group: u8, title: &'static str) -> Self {
        self.extra_context = Some(ContextPlace {
            parts,
            group,
            submenu: Some(title),
        });
        self
    }

    const fn frequent(mut self) -> Self {
        self.frequent = true;
        self
    }

    /// `true` if the command can be executed.
    pub fn is_ready(&self) -> bool {
        self.status == Status::Ready
    }

    /// The main menu of the command.
    pub fn menu(&self) -> Menu {
        self.places[0].menu
    }

    /// `true` if the command is listed in `menu` (in any of its places).
    pub fn in_menu(&self, menu: Menu) -> bool {
        self.places.iter().any(|p| p.menu == menu)
    }

    /// Title of the submenu of the command's main place.
    pub fn submenu(&self) -> Option<&'static str> {
        self.places[0].submenu
    }

    /// Where to find the command: `Analysis › Signal › FFT spectrum…`.
    pub fn menu_path(&self) -> String {
        let p = &self.places[0];
        match p.submenu {
            Some(sub) => format!("{} › {sub} › {}", p.menu.label(), self.label),
            None => format!("{} › {}", p.menu.label(), self.label),
        }
    }

    /// `true` if a shortcut has no Ctrl/⌘/Alt modifier and must not fire while typing.
    pub fn is_plain_key(shortcut: &KeyboardShortcut) -> bool {
        let m = shortcut.modifiers;
        !(m.command || m.ctrl || m.alt || m.mac_cmd)
    }
}

/// Whether `spec` runs when its shortcut `shortcut` is pressed with `front` in front. Of
/// two commands with the same shortcut, the one whose scope includes `front` runs; a scope
/// never switches a shortcut off where no other command has it.
pub fn runs_on_shortcut(spec: &CommandSpec, shortcut: &KeyboardShortcut, front: FrontKind) -> bool {
    runs_on_shortcut_with(spec, shortcut, front, &ShortcutOverrides::new())
}

/// One button of the toolbar.
#[derive(Debug, Clone)]
pub enum ToolbarSlot {
    /// A button that runs its command.
    Button(&'static CommandSpec),
    /// A drop-down button: its title and its commands. A click runs the one used last, the
    /// arrow lists them all.
    Menu(&'static str, Vec<&'static CommandSpec>),
}

impl ToolbarSlot {
    /// The commands of the button.
    pub fn commands(&self) -> &[&'static CommandSpec] {
        match self {
            ToolbarSlot::Button(c) => std::slice::from_ref(c),
            ToolbarSlot::Menu(_, cmds) => cmds,
        }
    }
}

/// The buttons of the toolbar with `front` in front: the fixed part, then the context part
/// (commands whose scope includes `front`). Each inner list is one group; commands with the
/// same [`CommandSpec::toolbar_menu`] in a group are one drop-down button, at the place of
/// the first of them.
pub fn toolbar(front: FrontKind) -> Vec<Vec<ToolbarSlot>> {
    let mut out: Vec<(u8, u8, Vec<ToolbarSlot>)> = Vec::new();
    for c in COMMANDS {
        let key = match c.toolbar {
            Toolbar::No => continue,
            Toolbar::Fixed(g) => (0, g),
            Toolbar::Context(g) if c.scope.contains(front) => (1, g),
            Toolbar::Context(_) => continue,
        };
        let group = match out.iter_mut().find(|(a, b, _)| (*a, *b) == key) {
            Some((_, _, slots)) => slots,
            None => {
                out.push((key.0, key.1, Vec::new()));
                &mut out.last_mut().expect("just pushed").2
            }
        };
        match c.toolbar_menu {
            None => group.push(ToolbarSlot::Button(c)),
            Some(title) => match group
                .iter_mut()
                .find(|s| matches!(s, ToolbarSlot::Menu(t, _) if *t == title))
            {
                Some(ToolbarSlot::Menu(_, cmds)) => cmds.push(c),
                _ => group.push(ToolbarSlot::Menu(title, vec![c])),
            },
        }
    }
    out.sort_by_key(|(a, b, _)| (*a, *b));
    out.into_iter().map(|(_, _, slots)| slots).collect()
}

fn context_places_for(part: u16) -> Vec<(ContextPlace, &'static CommandSpec)> {
    let mut placed: Vec<(ContextPlace, &'static CommandSpec)> = COMMANDS
        .iter()
        .flat_map(|c| {
            [c.context, c.extra_context]
                .into_iter()
                .flatten()
                .map(move |p| (p, c))
        })
        .filter(|(p, _)| p.parts & part != 0)
        .collect();
    placed.sort_by_key(|(p, _)| p.group);
    placed
}

/// The right-click menu of a kind of graph part or worksheet area (`part` is one `P_…` flag):
/// groups of commands in ascending order, each with the title of its submenu if it is one.
pub fn context_groups(part: u16) -> Vec<(Option<&'static str>, Vec<&'static CommandSpec>)> {
    let placed = context_places_for(part);
    let mut out: Vec<(u8, Option<&'static str>, Vec<&'static CommandSpec>)> = Vec::new();
    for (p, c) in placed {
        match out
            .iter_mut()
            .find(|(g, sub, _)| *g == p.group && *sub == p.submenu)
        {
            Some((_, _, cmds)) => cmds.push(c),
            None => out.push((p.group, p.submenu, vec![c])),
        }
    }
    out.into_iter().map(|(_, sub, cmds)| (sub, cmds)).collect()
}

/// Items of a right-click menu for `part` (`P_…` flag), preserving command order within each
/// group and placing separators between groups (just like [`Menu::items`]).
pub fn context_menu_items(part: u16) -> Vec<MenuItem> {
    let placed = context_places_for(part)
        .into_iter()
        .map(|(p, c)| (p.group, p.submenu, c))
        .collect();
    build_menu_items(placed)
}

/// The sheet reshaping commands (Data menu, column header and sheet context menus).
pub const RESHAPE_COMMANDS: [Cmd; 7] = [
    Cmd::StackColumns,
    Cmd::UnstackColumns,
    Cmd::Transpose,
    Cmd::PivotTable,
    Cmd::MergeSheets,
    Cmd::ReduceRows,
    Cmd::RemoveDuplicates,
];

const CMD: Modifiers = Modifiers::COMMAND;
const CMD_SHIFT: Modifiers = Modifiers::COMMAND.plus(Modifiers::SHIFT);
const CMD_ALT: Modifiers = Modifiers::COMMAND.plus(Modifiers::ALT);
const ALT: Modifiers = Modifiers::ALT;
const CTRL: Modifiers = Modifiers::CTRL;
const CTRL_SHIFT: Modifiers = Modifiers::CTRL.plus(Modifiers::SHIFT);
const NONE: Modifiers = Modifiers::NONE;

const fn sc(m: Modifiers, k: Key) -> Option<KeyboardShortcut> {
    Some(KeyboardShortcut::new(m, k))
}

macro_rules! commands {
    ($( $cmd:ident, $id:literal, $places:expr, $icon:ident, $label:literal, $desc:literal,
        $sc:expr, $alt:expr, $status:expr $(=> $($m:ident($($a:expr),*)),+)? ; )*) => {
        /// All commands. The order here is the order within a menu group.
        pub const COMMANDS: &[CommandSpec] = &[$(
            CommandSpec::new(
                Cmd::$cmd, $id, $places, Icon::$icon, $label, $desc, $sc, $alt, $status,
            )$($(.$m($($a),*))+)?
        ),*];
    };
}

use Menu::{Analysis, Data, Edit, File, Format, Plot, Statistics, View, Window};
use Status::Ready;

commands! {
    NoteBold, "note.bold", &[s(Format, 20, "Note")], NoteBold, "Bold",
        "Toggle strong emphasis.", sc(CMD, Key::B), None, Ready
        => needs(N_NOTE), scope(Scope::NOTE), bar(Toolbar::Context(0));
    NoteItalic, "note.italic", &[s(Format, 20, "Note")], NoteItalic, "Italic",
        "Toggle emphasis.", sc(CMD, Key::I), None, Ready
        => needs(N_NOTE), scope(Scope::NOTE), bar(Toolbar::Context(0));
    NoteStrike, "note.strike", &[s(Format, 20, "Note")], NoteStrike, "Strikethrough",
        "Strike through the selected text.", None, None, Ready
        => needs(N_NOTE), scope(Scope::NOTE), bar(Toolbar::Context(0));
    NoteCode, "note.code", &[s(Format, 20, "Note")], NoteCode, "Inline code",
        "Mark the selection as literal code.", None, None, Ready
        => needs(N_NOTE), scope(Scope::NOTE), bar(Toolbar::Context(0));
    NoteH1, "note.heading_1", &[s(Format, 20, "Note")], NoteH1, "Heading 1",
        "Make the selected paragraph a first-level heading.", None, None, Ready
        => needs(N_NOTE), scope(Scope::NOTE), bar_menu(Toolbar::Context(1), "Paragraph style");
    NoteH2, "note.heading_2", &[s(Format, 20, "Note")], NoteH2, "Heading 2",
        "Make the selected paragraph a second-level heading.", None, None, Ready
        => needs(N_NOTE), scope(Scope::NOTE), bar_menu(Toolbar::Context(1), "Paragraph style");
    NoteH3, "note.heading_3", &[s(Format, 20, "Note")], NoteH3, "Heading 3",
        "Make the selected paragraph a third-level heading.", None, None, Ready
        => needs(N_NOTE), scope(Scope::NOTE), bar_menu(Toolbar::Context(1), "Paragraph style");
    NoteParagraph, "note.paragraph", &[s(Format, 20, "Note")], NoteParagraph, "Paragraph",
        "Change the selected block to a paragraph.", None, None, Ready
        => needs(N_NOTE), scope(Scope::NOTE), bar_menu(Toolbar::Context(1), "Paragraph style");
    NoteBullets, "note.bullets", &[s(Format, 20, "Note")], NoteBullets, "Bulleted list",
        "Turn the selected lines into bullet items.", None, None, Ready
        => needs(N_NOTE), scope(Scope::NOTE), bar_menu(Toolbar::Context(1), "Blocks");
    NoteNumbers, "note.numbers", &[s(Format, 20, "Note")], NoteNumbers, "Numbered list",
        "Number the selected lines.", None, None, Ready
        => needs(N_NOTE), scope(Scope::NOTE), bar_menu(Toolbar::Context(1), "Blocks");
    NoteChecklist, "note.checklist", &[s(Format, 20, "Note")], NoteChecklist, "Checklist",
        "Add a checkbox to each selected line.", None, None, Ready
        => needs(N_NOTE), scope(Scope::NOTE), bar_menu(Toolbar::Context(1), "Blocks");
    NoteQuote, "note.quote", &[s(Format, 20, "Note")], NoteQuote, "Quote",
        "Set the selected lines as a quotation.", None, None, Ready
        => needs(N_NOTE), scope(Scope::NOTE), bar_menu(Toolbar::Context(1), "Blocks");
    NoteFence, "note.code_block", &[s(Format, 20, "Note")], NoteFence, "Code block",
        "Enclose the selection in a fenced code block.", None, None, Ready
        => needs(N_NOTE), scope(Scope::NOTE), bar_menu(Toolbar::Context(1), "Blocks");
    NoteRule, "note.rule", &[s(Format, 20, "Note")], NoteRule, "Horizontal rule",
        "Insert a horizontal rule at the paragraph.", None, None, Ready
        => needs(N_NOTE), scope(Scope::NOTE), bar_menu(Toolbar::Context(1), "Blocks");
    NoteMath, "note.inline_equation", &[s(Format, 20, "Note")], NoteMath, "Inline equation",
        "Typeset the selection as an inline equation.", sc(CMD, Key::M), None, Ready
        => needs(N_NOTE), scope(Scope::NOTE), bar(Toolbar::Context(2));
    NoteDisplay, "note.display_equation", &[s(Format, 20, "Note")], NoteDisplay, "Display equation",
        "Typeset an equation on its own line.", None, None, Ready
        => needs(N_NOTE), scope(Scope::NOTE), bar(Toolbar::Context(2));
    NoteLink, "note.link", &[s(Format, 20, "Note")], NoteLink, "Insert document link…",
        "Choose a project document. Selected text becomes its link label.", sc(CMD, Key::K), None, Ready
        => needs(N_NOTE), scope(Scope::NOTE), bar(Toolbar::Context(2));
    NoteColor, "note.color", &[s(Format, 20, "Note")], NoteColor, "Text colour…",
        "Choose the foreground colour of the selection.", None, None, Ready
        => needs(N_NOTE), scope(Scope::NOTE), bar(Toolbar::Context(3));
    NoteSmaller, "note.smaller", &[s(Format, 20, "Note")], NoteSmaller, "Smaller text",
        "Decrease the relative font size.", None, None, Ready
        => needs(N_NOTE), scope(Scope::NOTE), bar(Toolbar::Context(3));
    NoteLarger, "note.larger", &[s(Format, 20, "Note")], NoteLarger, "Larger text",
        "Increase the relative font size.", None, None, Ready
        => needs(N_NOTE), scope(Scope::NOTE), bar(Toolbar::Context(3));
    NoteSize, "note.size", &[s(Format, 20, "Note")], NoteSize, "Text size…",
        "Set the relative font size of the selection.", None, None, Ready
        => needs(N_NOTE), scope(Scope::NOTE), bar(Toolbar::Context(3));
    NoteHighlight, "note.highlight", &[s(Format, 20, "Note")], NoteHighlight, "Highlight…",
        "Choose a background colour for the selection.", None, None, Ready
        => needs(N_NOTE), scope(Scope::NOTE), bar(Toolbar::Context(3));
    NoteClear, "note.clear", &[s(Format, 20, "Note")], NoteClear, "Clear formatting",
        "Remove Markdown formatting from the selection.", None, None, Ready
        => needs(N_NOTE), scope(Scope::NOTE), bar(Toolbar::Context(3));
    NoteLeft, "note.align_left", &[s(Format, 20, "Note")], NoteLeft, "Align left",
        "Align the current paragraph to the left.", None, None, Ready
        => needs(N_NOTE), scope(Scope::NOTE), bar_menu(Toolbar::Context(4), "Alignment");
    NoteCenter, "note.align_center", &[s(Format, 20, "Note")], NoteCenter, "Align centre",
        "Centre the current paragraph.", None, None, Ready
        => needs(N_NOTE), scope(Scope::NOTE), bar_menu(Toolbar::Context(4), "Alignment");
    NoteRight, "note.align_right", &[s(Format, 20, "Note")], NoteRight, "Align right",
        "Align the current paragraph to the right.", None, None, Ready
        => needs(N_NOTE), scope(Scope::NOTE), bar_menu(Toolbar::Context(4), "Alignment");
    NewProject, "file.new", &[s(File, 0, "New")], New, "New project",
        "Start an empty project. The current project is replaced (undo restores it).",
        sc(CMD, Key::N), None, Ready
        => bar_menu(Toolbar::Fixed(0), "New");
    OpenProject, "file.open", &[m(File, 1)], Open, "Open…",
        "Open a .novaplot project, or import a data file (CSV, TSV, Excel, …) as a new workbook. You can also drop files onto the window.",
        sc(CMD, Key::O), None, Ready
        => bar(Toolbar::Fixed(0)), frequent();
    OpenInNewWindow, "file.open_new_window", &[m(File, 1)], Open, "Open in new window…",
        "Open a .novaplot project in a window of its own; the project open here stays open, so you can look at both side by side. When you open a project while another is open, Novaplot asks where (preference Open project).",
        sc(CMD_SHIFT, Key::O), None, Ready;
    SaveProject, "file.save", &[m(File, 1)], Save, "Save project",
        "Save the project (data, formulas and graphs) to its .novaplot file.",
        sc(CMD, Key::S), None, Ready
        => bar(Toolbar::Fixed(0)), frequent();
    SaveProjectAs, "file.save_as", &[m(File, 1)], Blank, "Save project as…",
        "Save the project under a new name or in another folder; from then on Save writes to the new file.",
        sc(CMD_SHIFT, Key::S), None, Ready;
    StartScreen, "file.start", &[m(File, 0)], Blank, "Start screen",
        "Show the start screen: recent projects with a thumbnail of their first graph, a new project, a project from a template, data to import, the example datasets, the analysis guide and the demo project. Novaplot shows it when it starts without a file (preference Show start screen).",
        None, None, Ready;
    NewFromTemplate, "file.new_from_template", &[m(File, 0)], New, "New from template…",
        "Start an untitled project from a template: the start screen lists the templates (projects saved with Save as template…); click one. The template file stays as it is.",
        None, None, Ready;
    SaveAsTemplate, "file.save_template", &[m(File, 1)], Blank, "Save as template…",
        "Save the project as a template under its name in the templates folder of Novaplot's data folder (~/.novaplot/templates); a template of the same name is replaced. New from template and the start screen offer it. The project keeps its own file.",
        None, None, Ready;
    ImportData, "file.import", &[m(File, 2)], Import, "Import data…",
        "Import CSV/TSV/TXT, Excel and ODS data files into new workbooks. Text files open the Import dialog with a live preview: delimiter, decimal separator, header rows (Long Name, Units, Comments), lines to skip, comment prefix, encoding and the type of each column (detected automatically unless you choose), whether to plot them after the import and, for several files, one sheet or one column block per file in one workbook. The options are remembered per extension and folder; named import filters keep them for later. You can also drop files onto the window.",
        sc(CMD, Key::I), None, Ready
        => scope(Scope::NOT_NOTE), bar(Toolbar::Fixed(0)), frequent();
    ImportAgain, "file.import_again", &[m(File, 2)], Import, "Import like last time…",
        "Choose data files and import them without the Import dialog, with the options remembered for their folder or extension, plotted and laid out as the last import of such files. Dropping files with Shift held does the same.",
        None, None, Ready;
    ExportGraph, "file.export", &[m(File, 3)], Export, "Export graph…",
        "Export the active graph as PDF, SVG, EPS, EMF (vector) or PNG. The dialog sets the format, the size (the page size, or a width in cm or inches with the aspect ratio kept, scaling text and lines along or keeping their size) and the PNG resolution and background.",
        sc(CMD, Key::E), None, Ready
        => needs(N_GRAPH), scope(Scope::GRAPH), bar_menu(Toolbar::Context(5), "Export or copy"), ctx(P_PAGE | P_FRAME, 6), frequent();
    ExportAll, "file.export_all", &[m(File, 3)], Blank, "Export all graphs…",
        "Export all graphs, or the graphs selected in the project panel, into one folder in one format. File names come from a pattern: {graph} is the graph name, {n} its number. A message lists the files written.",
        sc(CMD_SHIFT, Key::E), None, Ready
        => needs(N_GRAPHS);
    SendPowerPoint, "file.send_pptx", &[m(File, 3)], Blank, "Send graphs to PowerPoint…",
        "Write the active graph, or all graphs, to a PowerPoint file with one slide per graph titled with its name, and open it. The pictures are EMF, so they stay vector graphics in Office.",
        None, None, Ready
        => needs(N_GRAPHS);
    SendWord, "file.send_docx", &[m(File, 3)], Blank, "Send graphs to Word…",
        "Write the active graph, or all graphs, to a Word document with one picture per graph and its name as caption, and open it. The pictures are EMF, so they stay vector graphics in Office.",
        None, None, Ready
        => needs(N_GRAPHS);
    ExportData, "file.export_data", &[m(File, 2)], ExportSheet, "Export sheet…",
        "Save the active sheet as CSV, tab-separated text, Excel (all sheets of the workbook), Parquet, Arrow/Feather or JSON (records, columns or NDJSON). The format follows the file type you choose.",
        None, None, Ready
        => needs(N_BOOK), scope(Scope::WORKSHEET), bar(Toolbar::Context(5));
    Quit, "file.quit", &[m(File, 9)], Blank, "Quit",
        "Close Novaplot. If the project has unsaved changes, you are asked whether to save them first.",
        sc(CMD, Key::Q), None, Ready;

    Undo, "edit.undo", &[m(Edit, 0)], Undo, "Undo",
        "Undo the last change. Every change to data and graphs can be undone.",
        sc(CMD, Key::Z), None, Ready
        => bar(Toolbar::Fixed(1)), frequent();
    Redo, "edit.redo", &[m(Edit, 0)], Redo, "Redo",
        "Redo the last change that Undo took back. A new change after Undo clears what can be redone.",
        sc(CMD_SHIFT, Key::Z), sc(CMD, Key::Y), Ready
        => bar(Toolbar::Fixed(1)), frequent();
    DeleteSelection, "edit.delete", &[m(Edit, 1)], Delete, "Delete",
        "Delete the selected plot, layer, text or annotation, or hide the selected part (axis, legend, title…). A part of an annotation (a callout's text) deletes the whole annotation. In the project panel, delete the selected documents or sheet in one undo step.",
        sc(NONE, Key::Delete), sc(NONE, Key::Backspace), Ready
        => ctx(P_LAYER | P_PLOT | P_AXIS | P_TEXT | P_SHAPE, 6), frequent();
    Duplicate, "edit.duplicate", &[m(Edit, 1)], Blank, "Duplicate",
        "Duplicate the selected project documents, graph parts or, when nothing is selected, the active graph. One undo step.",
        sc(CMD, Key::D), None, Ready
        => needs(N_GRAPH), scope(Scope::NOT_WORKSHEET), ctx(P_PAGE | P_LAYER | P_PLOT | P_TEXT | P_SHAPE, 6);
    MoveToFolder, "edit.move_to_folder", &[m(Edit, 1)], Blank, "Move to folder…",
        "Choose a home folder for all documents selected in the project panel. One undo step.",
        None, None, Ready;
    CopyFormat, "edit.copy_format", &[m(Edit, 2)], Blank, "Copy format",
        "Copy all style properties (lines, symbols, fills, fonts) of the selected object, to apply them to others with Paste format.",
        sc(CMD_SHIFT, Key::C), None, Ready
        => needs(N_GRAPH), ctx(P_ALL, 4);
    PasteFormat, "edit.paste_format", &[m(Edit, 2)], Blank, "Paste format",
        "Apply the style copied with Copy format to all selected objects of the same type; data and names stay. One undo step.",
        sc(CMD_SHIFT, Key::V), None, Ready
        => needs(N_GRAPH), ctx(P_ALL, 4);
    CopyPlot, "edit.copy_plot", &[m(Edit, 3)], Blank, "Copy plot",
        "Copy the selected plot (its data and style) to paste it into any layer or graph. In the project panel: select a plot entry and press Ctrl/⌘+C.",
        None, None, Ready
        => needs(N_PLOT), ctx(P_PLOT, 5);
    PastePlot, "edit.paste_plot", &[m(Edit, 3)], Blank, "Paste plot",
        "Paste a copy of the copied plot after the selected plot, or at the end of the selected layer (style kept, one undo step). In the project panel: select a graph, layer or plot entry and press Ctrl/⌘+V.",
        None, None, Ready
        => needs(N_GRAPH), ctx(P_PLOT | P_LAYER, 5);
    CopyGraph, "edit.copy_graph", &[m(Edit, 3)], Copy, "Copy graph",
        "Put the active graph on the clipboard as a picture (PNG at the export resolution, 300 dpi unless changed in Export graph) to paste into slides, documents or mail. Where the system has no image clipboard, the graph is copied as SVG text. Ctrl/⌘+C on a graph with nothing selected in it does the same.",
        None, None, Ready
        => needs(N_GRAPH), scope(Scope::GRAPH), bar_menu(Toolbar::Context(5), "Export or copy");
    CopyObject, "edit.copy_object", &[m(Edit, 3)], Blank, "Copy object",
        "Copy the selected text, annotation or plot as a whole (content, position and style; a plot keeps its data references) to paste it into this or another graph. Ctrl/⌘+C on a graph with such an object selected does the same.",
        None, None, Ready
        => needs(N_GRAPH);
    PasteObject, "edit.paste_object", &[m(Edit, 3)], Blank, "Paste object",
        "Paste the copied text, annotation or plot into the active graph: a plot at the end of the selected layer, a text or annotation onto the page (moved a little if the original is there). One undo step. Ctrl/⌘+V on a graph does the same.",
        None, None, Ready
        => needs(N_GRAPH);
    CopyHtml, "edit.copy_html", &[m(Edit, 4)], Blank, "Copy sheet as HTML table",
        "Copy the active sheet as an HTML table (names and units as header rows) to paste into Word, PowerPoint, Outlook or a web page with its table layout.",
        None, None, Ready
        => needs(N_BOOK);
    Preferences, "edit.preferences", &[m(Edit, 9)], Settings, "Preferences…",
        "Settings that are kept when Novaplot is closed: theme, wheel behaviour, what the inspector lists, registration with AI clients. With a search field; changes take effect at once.",
        sc(CMD, Key::Comma), None, Ready;
    SelectCurveHere, "edit.select_curve_here", &[s(Edit, 6, "Select")], Select, "Select curve here…",
        "List curves under the pointer, front to back. Hover a row to preview its curve, click to select it, or Shift-click to add it. Holding the primary button opens the same picker.",
        None, None, Ready
        => needs(N_PLOT), scope(Scope::GRAPH), ctx(P_PLOT, 1);
    SelectParent, "edit.select_parent", &[m(Edit, 6)], Blank, "Select parent",
        "Select the object that contains the current selection (e.g. tick labels → axis → layer). In the editor, Escape first dismisses tools, panel focus and selection highlights before restoring tiles.",
        sc(NONE, Key::Escape), None, Ready
        => ctx(P_PLOT | P_AXIS | P_LEGEND, 7);
    SelectSameKind, "edit.select_same_kind", &[s(Edit, 6, "Select")], Select, "Select same kind",
        "Select every part of the same kind in this graph, such as all axis titles or all line plots.",
        None, None, Ready
        => needs(N_GRAPH), scope(Scope::GRAPH), ctx(P_PLOT | P_TEXT | P_AXIS | P_SHAPE, 8);
    SelectSameStyle, "edit.select_same_style", &[s(Edit, 6, "Select")], Select, "Select same style",
        "Select plots in this graph with the same kind, colour, line and symbol style as the selected plot.",
        None, None, Ready
        => needs(N_GRAPH | N_PLOT), scope(Scope::GRAPH), ctx(P_PLOT | P_TEXT | P_AXIS | P_SHAPE, 8);
    SelectSameData, "edit.select_same_data", &[s(Edit, 6, "Select")], Select, "Select same data",
        "Select plots in this graph that read a sheet the selected plot reads.",
        None, None, Ready
        => needs(N_GRAPH | N_PLOT), scope(Scope::GRAPH), ctx(P_PLOT | P_TEXT | P_AXIS | P_SHAPE, 8);

    CommandPalette, "view.palette", &[m(View, 0)], Search, "Command palette…",
        "Search all commands and all parts of the active graph by name.",
        sc(CMD, Key::K), sc(CMD_SHIFT, Key::P), Ready
        => scope(Scope::NOT_NOTE), frequent();
    Format, "view.format", &[m(View, 1)], Blank, "Format…",
        "Open a compact format popup for the selected graph part (axis, grid, plot, legend, text, layer or page) next to the pointer. Double-clicking a part opens it too.",
        sc(CMD, Key::Num1), None, Ready
        => needs(N_GRAPH), ctx(P_ALL, 0);
    Properties, "view.properties", &[m(View, 1)], Blank, "Properties…",
        "Show the properties of the selected object in the inspector.",
        sc(ALT, Key::Enter), None, Ready
        => ctx(P_ALL, 0);
    ToggleProjectPanel, "view.project_panel", &[m(View, 2)], Blank, "Project panel",
        "Show or hide the project explorer on the left of this window. Each window has its own (off in a second window until you show it), with its own width.",
        sc(CMD, Key::B), None, Ready => scope(Scope::NOT_NOTE);
    ToggleInspector, "view.inspector", &[m(View, 2)], Blank, "Inspector",
        "Show or hide the inspector on the right of this window, where every property of the selection is edited. Each window has its own (off in a second window until you show it), with its own width; every inspector shows the front document of the window that has the focus.",
        sc(CMD_ALT, Key::B), None, Ready;
    ToggleHistoryPanel, "view.history_panel", &[m(View, 2)], Blank, "History",
        "Show each edit, its source and the documents it changed. Undone steps appear greyed. Filter by document to find an edit. Clicking a step moves the whole project to that state, including edits hidden by the filter.",
        None, None, Ready;
    ToggleResultsPanel, "view.results_panel", &[m(View, 2)], Statistics, "Results",
        "Show or hide the results of the last analysis beside the document: its message, warnings and result tables (collapsible, numbers with 6 significant digits), each with Copy as table (tab-separated) and a link to its sheet. Opens by itself after an analysis that makes a table.",
        None, None, Ready;
    ToggleConsole, "view.console", &[m(View, 2)], Blank, "Messages",
        "Show or hide the message log at the bottom of the window: every info, warning and error of this session.",
        sc(CMD, Key::J), None, Ready;
    SplitView, "view.split", &[m(View, 2)], Blank, "Split view",
        "Show two workspace canvases side by side in this window, each with its own folder, pan and zoom (compare two folders on one screen). The one clicked last is active: the explorer shows and changes its folder, and commands act on its frames. Again to go back to one canvas, which keeps the active folder.",
        None, None, Ready
        => needs(N_CANVAS);
    ResetLayout, "view.reset_layout", &[m(View, 2)], Blank, "Reset layout",
        "Restore the default window layout: window size, panels and their widths, dialog positions and the document tabs. Novaplot otherwise keeps the layout as you leave it, also across restarts.",
        None, None, Ready;
    ZoomToFit, "view.zoom_fit", &[m(View, 3)], FitPage, "Fit page",
        "Fit the whole page into the window. In a worksheet: back to the normal text size.",
        sc(CMD, Key::Num0), None, Ready
        => needs(N_NAMED_TAB), scope(Scope::GRAPH), bar(Toolbar::Context(2)), ctx(P_PAGE, 7);
    ZoomIn, "view.zoom_in", &[m(View, 3)], Blank, "Zoom in",
        "Enlarge the page view (does not change the figure). In a worksheet: larger text, as Ctrl/⌘ + wheel (Ctrl/⌘++ there inserts rows or columns).",
        sc(CMD, Key::Plus), sc(CMD, Key::Equals), Ready
        => needs(N_NAMED_TAB), scope(Scope::NOT_WORKSHEET);
    ZoomOut, "view.zoom_out", &[m(View, 3)], Blank, "Zoom out",
        "Shrink the page view (does not change the figure). In a worksheet: smaller text, as Ctrl/⌘ + wheel (Ctrl/⌘+− there deletes rows or columns).",
        sc(CMD, Key::Minus), None, Ready
        => needs(N_NAMED_TAB), scope(Scope::NOT_WORKSHEET);
    WheelZoomsData, "view.wheel_zooms_data", &[m(View, 3)], Blank, "Wheel zooms data",
        "Off (default): the wheel or two-finger scroll moves the page view and Ctrl/⌘ + wheel zooms the axes of the layer under the pointer. On: the wheel zooms the axes and Ctrl/⌘ + wheel zooms the page view. Pinching always zooms the page view.",
        None, None, Ready;
    PresentationView, "view.presentation", &[m(View, 5)], Present, "Presentation view",
        "Show the front note or active graph full screen without menus, toolbar and panels, fitted on a neutral background. Notes are read-only and document links open their targets. For graphs, left/right arrow or Page Up/Page Down step through the project's graphs (while the data reader, cursors or zoom tool is on only Page Up/Page Down; the arrows move the cursor). Clicks do not select or edit the graph; drawing tools and editing commands are not available. A floating toolbar at the bottom, shown when the mouse moves, offers data reader, cursors, zoom tool, Rescale and Exit. Esc first leaves an active tool, then presentation view; F5 leaves directly and restores the layout.",
        sc(NONE, Key::F5), None, Ready
        => needs(N_GRAPH), ctx(P_FRAME, 0);
    PresentInNewWindow, "view.present_new_window", &[m(View, 5)], Present, "Present in new window",
        "Open a borderless full-screen presentation window (on a projector or second screen) while keeping the main window editable. Left/right arrow or Page Up/Page Down step through the graphs when the presentation window has the focus; Esc or F5 closes it. Its position is remembered across sessions.",
        None, None, Ready
        => needs(N_GRAPH);
    ToggleTheme, "view.theme", &[m(View, 5)], Theme, "Light/dark theme",
        "Switch between light and dark user interface. The figure itself is not affected.",
        None, None, Ready;
    DataReader, "view.data_reader", &[s(View, 4, "Tools")], Reader, "Data reader",
        "Read exact values off the graph: the point of the nearest curve under the pointer is marked with its plot, row, X and Y (double-Y layers included). Click to pin cursor A, click again for B; the read-out shows their differences. Esc leaves the reader.",
        sc(CMD_SHIFT, Key::D), None, Ready
        => needs(N_GRAPH), scope(Scope::GRAPH), bar_menu(Toolbar::Context(1), "Read values");
    Cursors, "view.cursors", &[s(View, 4, "Tools")], Cursors, "Cursors",
        "Two cursors A and B on the curves with a read-out: X and Y of each, Δx, Δy, slope, 1/Δx and mean/min/max of the curve between them. Drag a cursor along its curve (optionally interpolating between points), move the active one with the left/right arrow keys (Shift: 10 points), Tab switches A/B, a click moves the active cursor. Copy values copies the read-out; Reference line adds a line at a cursor. Esc leaves.",
        sc(CMD_SHIFT, Key::K), None, Ready
        => needs(N_GRAPH), scope(Scope::GRAPH), bar_menu(Toolbar::Context(1), "Read values");
    SelectPoints, "view.select_points", &[s(View, 4, "Tools")], Select, "Select points",
        "Drag a box around data points to select their worksheet rows (a click selects one point, a click beside the points clears). The rows are marked on every graph that plots them and selected in the worksheet; right-click them to mask, unmask, copy them or make a new sheet of them. With the data reader on, dragging a box does the same. Esc leaves.",
        None, None, Ready
        => needs(N_GRAPH), scope(Scope::GRAPH);
    CloseTab, "view.close_tab", &[s(Window, 3, "Frames")], CloseWindow, "Close frame",
        "Close the frame in front (a workbook, graph or note on the workspace, or a tool page such as Help). The document stays in the project; open it again from the project panel. The × on its title bar does the same.",
        sc(CMD, Key::W), None, Ready
        => needs(N_TAB | N_CANVAS), ctx(P_FRAME, 1);
    CloseOtherTabs, "view.close_other_tabs", &[s(Window, 3, "Frames")], Blank, "Close other frames",
        "Close every frame of the workspace except the one in front.",
        None, None, Ready
        => needs(N_TAB | N_CANVAS), ctx(P_FRAME, 1);
    MaximizeFrame, "view.maximize_frame", &[s(Window, 3, "Frames")], Maximize, "Maximize frame",
        "Let the frame in front fill the workspace, or restore it to its place if it fills it already. With several frames selected (drag a box on the empty canvas, Shift+click title bars), they share the workspace as tiles. A double-click on the title bar or body of a frame does the same.",
        None, None, Ready
        => needs(N_TAB | N_CANVAS), ctx(P_FRAME, 0);
    Back, "view.back", &[m(View, 0)], Back, "Back",
        "Return to the previous folder, frame, panel or worksheet row visited in this window. Mouse button 4 also goes back.",
        sc(ALT, Key::ArrowLeft), None, Ready => scope(Scope::NOT_WORKSHEET), frequent();
    Forward, "view.forward", &[m(View, 0)], Forward, "Forward",
        "Revisit the next place after going back. Mouse button 5 also goes forward.",
        sc(ALT, Key::ArrowRight), None, Ready => scope(Scope::NOT_WORKSHEET), frequent();
    NextTab, "view.next_tab", &[s(Window, 3, "Frames")], Blank, "Next frame",
        "Bring the next frame of the workspace to the front (after the last one, the first).",
        sc(CTRL, Key::Tab), None, Ready
        => needs(N_TAB | N_CANVAS);
    PreviousTab, "view.previous_tab", &[s(Window, 3, "Frames")], Blank, "Previous frame",
        "Bring the previous frame of the workspace to the front (before the first one, the last).",
        sc(CTRL_SHIFT, Key::Tab), None, Ready
        => needs(N_TAB | N_CANVAS);
    RenameTab, "view.rename_tab", &[s(Window, 3, "Frames")], Blank, "Rename frame…",
        "Rename the graph or workbook in front, in place on its title bar: type the name, Enter keeps it, Esc cancels.",
        None, None, Ready
        => needs(N_NAMED_TAB | N_CANVAS), ctx(P_FRAME, 2);
    DuplicateTab, "view.duplicate_tab", &[s(Window, 3, "Frames")], Blank, "Duplicate frame",
        "Copy the graph or workbook in front (as in the project panel) and show the copy in a frame of its own.",
        None, None, Ready
        => needs(N_NAMED_TAB | N_CANVAS), ctx(P_FRAME, 2);
    ZoomToFitAll, "view.zoom_to_fit_all", &[s(Window, 3, "Frames")], ZoomAll, "Zoom to fit all frames",
        "Pan and zoom the workspace so that all its frames are in view (down to 30 %).",
        None, None, Ready
        => needs(N_CANVAS), ctx(P_CANVAS, 1);
    ZoomToSelection, "view.zoom_to_selection", &[s(Window, 3, "Frames")], ZoomAll, "Zoom to selection",
        "Pan and zoom the workspace so that the selected frames fill the view (30 % to 100 %); without a selection, the frame in front.",
        None, None, Ready
        => needs(N_CANVAS), ctx(P_CANVAS, 1);
    Zoom100, "view.zoom_100", &[s(Window, 3, "Frames")], Blank, "Workspace at 100 %",
        "Show the workspace at its natural size again. Frames are fully interactive at 100 %; below, a click only brings a frame to the front. Below 50 % frames show a thumbnail of their contents.",
        None, None, Ready
        => needs(N_CANVAS), ctx(P_CANVAS, 1);
    ToggleMinimap, "view.minimap", &[s(Window, 3, "Frames")], Blank, "Minimap",
        "Show or hide the overview of the workspace in its bottom right corner: every frame of the folder as a rectangle in the colour of its type, the visible part as a border. Click or drag on it to move the view there.",
        None, None, Ready
        => needs(N_CANVAS), ctx(P_CANVAS, 1);
    Cascade, "view.cascade", &[s(Window, 3, "Frames")], Cascade, "Cascade frames",
        "Arrange the shown frames of the workspace one above the other, each a bit further right and down, at their default size.",
        None, None, Ready
        => needs(N_CANVAS), ctx(P_CANVAS, 2);
    Tile, "view.tile_horizontal", &[s(Window, 3, "Frames")], Tile, "Tile horizontally",
        "Arrange the shown frames of the workspace side by side, left to right, filling the visible area (from four frames on in a grid of rows).",
        None, None, Ready
        => needs(N_CANVAS), ctx(P_CANVAS, 2);
    TileVertical, "view.tile_vertical", &[s(Window, 3, "Frames")], Blank, "Tile vertically",
        "Arrange the shown frames of the workspace one above the other, top to bottom, filling the visible area (from four frames on in a grid of columns).",
        None, None, Ready
        => needs(N_CANVAS), ctx(P_CANVAS, 2);
    ArrangeByType, "view.arrange_by_type", &[s(Window, 3, "Frames")], Blank, "Arrange by type",
        "Arrange the shown frames of the workspace by kind: the workbooks in one column at the left, the graphs in a grid beside them. The frames keep their sizes.",
        None, None, Ready
        => needs(N_CANVAS), ctx(P_CANVAS, 2);
    ShowAllInFolder, "view.show_all_in_folder", &[s(Window, 3, "Frames")], Blank, "Show all in folder",
        "Show the closed frames of the folder on its workspace again. Below this entry the menu lists the folder's frames; a click brings one to the front (restoring it if it is minimised or closed).",
        None, None, Ready
        => needs(N_CANVAS), ctx(P_CANVAS, 2);
    OpenBeside, "view.open_beside", &[s(Window, 3, "Frames")], Blank, "Open beside",
        "Show the document selected in the project panel maximised beside the maximised frames of the workspace (split view), instead of in place of the focused one as a double-click does. Ctrl/⌘+double-click on a project panel entry does the same. Without maximised frames it opens the document as usual.",
        None, None, Ready;
    ShowOnCanvas, "view.show_on_canvas", &[s(Window, 3, "Frames")], Blank, "Show on canvas",
        "Move the workspace to the frame of the document selected in the project panel: its folder is shown, the frame restored if minimised or closed, brought to the front, selected, centred and zoomed out only as far as needed to fit, and its border flashes. Double-click on a project panel entry does the same.",
        None, None, Ready;
    MaximiseInFolder, "view.maximise_in_folder", &[s(Window, 3, "Frames")], Blank, "Maximise in its folder",
        "Maximise the frame of the document selected in the project panel in its folder, as its Maximise button does. Triple-click on a project panel entry does the same.",
        None, None, Ready;
    AlignFramesLeft, "view.align_frames_left", &[s(Window, 3, "Frames")], Blank, "Align frames left",
        "Move the selected frames of the workspace (drag a box on the empty canvas, Shift+click title bars) so their left edges line up with the leftmost one.",
        None, None, Ready
        => needs(N_CANVAS), ctx(P_CANVAS | P_FRAME, 3);
    AlignFramesTop, "view.align_frames_top", &[s(Window, 3, "Frames")], Blank, "Align frames top",
        "Move the selected frames of the workspace so their top edges line up with the topmost one.",
        None, None, Ready
        => needs(N_CANVAS), ctx(P_CANVAS | P_FRAME, 3);
    DistributeFramesHorizontally, "view.distribute_frames_horizontally", &[s(Window, 3, "Frames")], Blank, "Distribute frames horizontally",
        "Space three or more selected frames of the workspace evenly from left to right: the outer ones stay, the gaps between them become equal.",
        None, None, Ready
        => needs(N_CANVAS), ctx(P_CANVAS | P_FRAME, 3);
    DistributeFramesVertically, "view.distribute_frames_vertically", &[s(Window, 3, "Frames")], Blank, "Distribute frames vertically",
        "Space three or more selected frames of the workspace evenly from top to bottom: the outer ones stay, the gaps between them become equal.",
        None, None, Ready
        => needs(N_CANVAS), ctx(P_CANVAS | P_FRAME, 3);
    NewWindow, "window.new", &[m(Window, 0)], NewWindow, "New window",
        "Open a second window on this project that shows the canvas of the folder shown here, with its own pan, zoom and frame selection; put it on another screen. Every window shows the same project: an edit in one is seen in all, the selection and the undo history are one. Closing it changes nothing in the project.",
        None, None, Ready;
    MoveToNewWindow, "window.move_to_new", &[m(Window, 0)], Blank, "Move to new window",
        "Show the workbook, graph or note in front alone in a window of its own, filling it (put a graph on a second screen at full size). Its frame on the canvas stays where it is; closing the window shows the document only on the canvas again.",
        None, None, Ready
        => needs(N_NAMED_TAB | N_CANVAS), ctx(P_FRAME, 5);
    DockBack, "window.dock_back", &[m(Window, 0)], Blank, "Dock back",
        "Close this document window and show the document on its canvas again, where its frame is (a frame dragged out of a window opens in a document window). In a canvas, it docks back the window of the document in front.",
        None, None, Ready
        => ctx(P_FRAME, 5);
    MinimizeWindow, "window.minimize", &[m(Window, 1)], Blank, "Minimize",
        "Minimise this window to the Dock or taskbar.",
        sc(CMD, Key::M), None, Ready => scope(Scope::NOT_NOTE);
    NextWindow, "window.next", &[m(Window, 1)], Blank, "Next window",
        "Bring the next window of this project to the front (after the last one, the main window).",
        sc(CMD, Key::Backtick), sc(CTRL, Key::F6), Ready;
    CloseWindow, "window.close", &[m(Window, 1)], Blank, "Close window",
        "Close this window. A canvas or document window only closes the view, nothing changes in the project. The main window closes the project with all its windows (asking to save changes first).",
        sc(CMD_SHIFT, Key::W), None, Ready;
    ShowInFolder, "view.show_in_folder", &[s(View, 7, "Linked copies")], Link, "Show in folder…",
        "Show the workbook or graph in front in another folder too, as a linked copy: the same document, with a frame of its own there. Editing it anywhere changes it everywhere. A dialog asks for the folder. In the project panel, Alt/Option-drag a document onto a folder does the same.",
        None, None, Ready
        => needs(N_NAMED_TAB), ctx(P_PAGE | P_FRAME, 7);
    RemoveFromFolder, "view.remove_from_folder", &[s(View, 7, "Linked copies")], Blank, "Remove from this folder",
        "Take the linked copy in front out of the shown folder. The document stays in its home folder and in the other folders it is shown in.",
        None, None, Ready
        => needs(N_NAMED_TAB), ctx(P_FRAME, 7);
    UnlinkCopy, "view.unlink", &[s(View, 7, "Linked copies")], Blank, "Unlink",
        "Turn the linked copy in front into an independent document in the shown folder (a copy with a name of its own). Later edits of either no longer reach the other.",
        None, None, Ready
        => needs(N_NAMED_TAB), ctx(P_FRAME, 7);
    GoToHomeFolder, "view.go_to_home_folder", &[s(View, 7, "Linked copies")], Blank, "Go to home folder",
        "Show the home folder of the linked copy in front, with the document's frame there in front.",
        None, None, Ready
        => needs(N_NAMED_TAB), ctx(P_FRAME, 7);
    ShowDependents, "view.show_dependents", &[s(View, 7, "Data flow")], Blank, "Show dependents…",
        "List the graphs and result sheets that use the active workbook, in every folder (graphs that plot one of its sheets, sheets that an analysis of it made). Click an entry to open it in its folder.",
        None, None, Ready
        => needs(N_BOOK), ctx(P_FRAME, 8);
    ShowSourcesHere, "view.show_sources_here", &[s(View, 7, "Data flow")], Blank, "Show sources here",
        "Show the workbooks the active graph plots in the folder shown, as linked copies (references) beside it: the same data, edited in one place. Workbooks filed or shown here already are left out. One undo step.",
        None, None, Ready
        => needs(N_GRAPH), ctx(P_FRAME, 8);
    GoToData, "plot.go_to_data", &[s(View, 7, "Data flow")], Workbook, "Go to data",
        "Show the worksheet of the selected plot with its columns (X, Y, errors, labels) selected and scrolled into view. The status bar names the same data while a plot is selected; click it there to do the same.",
        None, None, Ready
        => needs(N_PLOT), ctx(P_PLOT, 5);
    ShowPlotsOfColumn, "column.show_plots", &[s(View, 7, "Data flow")], Graph, "Show plots of this column",
        "Select the frames of the graphs that plot the selected columns, in the folder shown (a graph without a frame here is opened). The status bar lists these graphs while whole columns are selected.",
        None, None, Ready
        => needs(N_BOOK), scope(Scope::WORKSHEET), ctx(P_SHEET_HEADER, 4);
    FocusLayer, "view.focus_layer", &[m(View, 3)], Maximize, "Focus this panel",
        "Zoom the page view so the selected layer (panel), with its axis labels and titles, fills the view; the other layers are veiled. A view only: the figure and its export do not change, and every edit works as usual. Page Down/Page Up step to the next/previous panel; Esc, Show whole page or this command again return to the view before. Also the button in the top-right corner of a layer under the pointer.",
        None, None, Ready
        => needs(N_GRAPH), scope(Scope::GRAPH), ctx(P_LAYER | P_PLOT | P_AXIS, 7);
    NextPanel, "view.next_panel", &[m(View, 3)], Blank, "Next panel",
        "While a panel is focused: focus the next layer in reading order (top to bottom, left to right; insets after the layer they lie on).",
        sc(NONE, Key::PageDown), None, Ready
        => needs(N_GRAPH), scope(Scope::GRAPH);
    PreviousPanel, "view.previous_panel", &[m(View, 3)], Blank, "Previous panel",
        "While a panel is focused: focus the previous layer in reading order.",
        sc(NONE, Key::PageUp), None, Ready
        => needs(N_GRAPH), scope(Scope::GRAPH);
    ShowWholePage, "view.show_whole_page", &[m(View, 3)], Restore, "Show whole page",
        "End the focus on one panel: back to the zoom and pan of the page view before focusing (Esc does the same).",
        None, None, Ready
        => needs(N_GRAPH), scope(Scope::GRAPH), ctx(P_PAGE | P_LAYER | P_PLOT | P_AXIS, 7);
    Emphasis, "view.emphasis", &[m(View, 3)], Blank, "Emphasise selection",
        "Switch emphasis on or off: the layers holding the selected plots are dimmed and the selected plots are drawn on top in their own colours; with worksheet rows selected, their points are drawn on top instead of ringed. A view only: export, copy as picture and presentation view never show it. Esc or a click on empty space ends it with the selection. The preference Emphasise the selection makes it the default.",
        sc(NONE, Key::E), None, Ready
        => needs(N_GRAPH), scope(Scope::GRAPH), ctx(P_PLOT | P_LAYER, 7);

    SetColumnValues, "column.set_values", &[m(Data, 0)], Formula, "Set column values…",
        "Compute a column from a formula, e.g. sin(2*pi*A) * 1e3. It is recalculated automatically when the columns it uses change.",
        sc(CMD_SHIFT, Key::F), None, Ready
        => needs(N_BOOK), scope(Scope::WORKSHEET), bar(Toolbar::Context(0)), ctx(P_SHEET_HEADER, 0), ctx2(P_SHEET_CELL, 3);
    RenameColumn, "column.rename", &[m(Data, 0)], Blank, "Rename…",
        "Rename the selected column (short name used in formulas; formulas in the project adjust automatically).",
        None, None, Ready
        => needs(N_BOOK), scope(Scope::WORKSHEET), ctx(P_SHEET_HEADER, 0);
    AddColumn, "column.add", &[m(Data, 0)], Blank, "Add column",
        "Add an empty column at the end of the active sheet, with the next free short name (C, D, …); one undo step.",
        sc(CMD_ALT, Key::N), None, Ready
        => needs(N_BOOK), ctx(P_SHEET_HEADER, 3), ctx2(P_SHEET_CELL, 4);
    DeleteColumns, "column.delete", &[m(Data, 0)], Blank, "Delete columns",
        "Delete the selected columns. Plots of them are removed; undo restores everything.",
        None, None, Ready
        => needs(N_BOOK), scope(Scope::WORKSHEET), ctx(P_SHEET_HEADER, 3);
    AddSheet, "sheet.add", &[s(File, 0, "New"), m(Data, 3)], Blank, "Add sheet",
        "Add a worksheet to the active workbook. Formulas reach other sheets with Sheet2!col(A), other workbooks with [Book2]Sheet1!col(A).",
        sc(CMD_SHIFT, Key::T), None, Ready
        => needs(N_BOOK);
    DuplicateSheet, "sheet.duplicate", &[m(Data, 3)], Blank, "Duplicate sheet",
        "Copy the active sheet (data, roles, formulas, metadata) into a new sheet right after it. Formulas that refer to the sheet itself refer to the copy; plots are not copied. In the project panel: right-click a sheet.",
        None, None, Ready
        => needs(N_BOOK);
    CopySheet, "sheet.copy", &[m(Edit, 4)], Blank, "Copy sheet",
        "Copy the active sheet to paste it into this or another workbook. In the project panel: select a sheet and press Ctrl/⌘+C.",
        None, None, Ready
        => needs(N_BOOK);
    PasteSheet, "sheet.paste", &[m(Edit, 4)], Blank, "Paste sheet",
        "Paste the copied sheet after the active sheet (renamed if the workbook has a sheet of its name; one undo step). In the project panel: select a sheet or workbook and press Ctrl/⌘+V. Drag sheets in the project panel to reorder them or move them to another workbook.",
        None, None, Ready
        => needs(N_BOOK);
    Recalculate, "column.recalculate", &[m(Data, 0)], Blank, "Recalculate",
        "Recalculate every column formula of the active sheet now, e.g. after changing a value the formulas use; one undo step.",
        sc(NONE, Key::F9), None, Ready
        => needs(N_BOOK), ctx(P_SHEET_HEADER, 4), ctx2(P_SHEET_CELL, 4);
    MaskCells, "column.mask", &[m(Data, 2)], Blank, "Mask cells",
        "Mask the selected worksheet cells: they stay in the sheet (red, struck through) but are left out of plots, fits and the selection statistics.",
        None, None, Ready
        => needs(N_BOOK), ctx(P_SHEET_ROW | P_SHEET_CELL, 2);
    UnmaskCells, "column.unmask", &[m(Data, 2)], Blank, "Unmask cells",
        "Remove the mask from the selected worksheet cells, so plots and analysis use them again.",
        None, None, Ready
        => needs(N_BOOK), ctx(P_SHEET_ROW | P_SHEET_CELL, 2);
    MaskSelectedRows, "rows.mask", &[m(Data, 2)], Blank, "Mask selected rows",
        "Mask the selected rows (picked in the worksheet or as points on a graph) in every column of their sheet, as one undo step: their points disappear from every plot and are left out of fits and statistics.",
        None, None, Ready;
    UnmaskSelectedRows, "rows.unmask", &[m(Data, 2)], Blank, "Unmask selected rows",
        "Remove the mask from the selected rows in every column of their sheet, as one undo step.",
        None, None, Ready;
    CopySelectedRows, "rows.copy", &[m(Edit, 4)], Copy, "Copy selected rows",
        "Copy the selected rows (picked in the worksheet or as points on a graph) with all columns as tab-separated text, with a first line of column names.",
        None, None, Ready;
    NewSheetFromRows, "rows.new_sheet", &[m(Data, 3)], Blank, "New sheet from selected rows",
        "Copy the selected rows (all columns, with names, units and masks; formulas become values) into a new sheet \"Selected rows\" of the same workbook, as one undo step.",
        None, None, Ready;
    Cut, "column.cut", &[m(Edit, 4)], Blank, "Cut",
        "Copy the selected worksheet cells to the clipboard and clear them.",
        None, None, Ready
        => needs(N_BOOK), scope(Scope::WORKSHEET), ctx(P_SHEET_ROW | P_SHEET_CELL, 0);
    Copy, "column.copy", &[m(Edit, 4)], Copy, "Copy",
        "Copy the selected worksheet cells to the clipboard (values only; skips rows hidden by the filter).",
        None, None, Ready
        => needs(N_BOOK), scope(Scope::WORKSHEET), ctx(P_SHEET_ROW | P_SHEET_CELL, 0);
    CopyWithHeaders, "column.copy_with_headers", &[m(Edit, 4)], Blank, "Copy with headers",
        "Copy the selected worksheet cells with header rows above the values (Long Name and Units; choose the rows in the cell menu under Header rows to copy). Pasting into Novaplot restores names and units; Copy (Ctrl/⌘+C) copies values only.",
        sc(CMD_ALT, Key::C), None, Ready
        => needs(N_BOOK), ctx(P_SHEET_ROW | P_SHEET_CELL, 0);
    CopyHeaderShortName, "column.copy_header_short_name", &[s(Edit, 4, "Header rows to copy")], Blank, "Short Name",
        "Include the Short Name row when Copy with headers runs.",
        None, None, Ready
        => needs(N_BOOK), ctx_sub(P_SHEET_ROW | P_SHEET_CELL, 0, "Header rows to copy");
    CopyHeaderLongName, "column.copy_header_long_name", &[s(Edit, 4, "Header rows to copy")], Blank, "Long Name",
        "Include the Long Name row when Copy with headers runs.",
        None, None, Ready
        => needs(N_BOOK), ctx_sub(P_SHEET_ROW | P_SHEET_CELL, 0, "Header rows to copy");
    CopyHeaderUnits, "column.copy_header_units", &[s(Edit, 4, "Header rows to copy")], Blank, "Units",
        "Include the Units row when Copy with headers runs.",
        None, None, Ready
        => needs(N_BOOK), ctx_sub(P_SHEET_ROW | P_SHEET_CELL, 0, "Header rows to copy");
    CopyHeaderComments, "column.copy_header_comments", &[s(Edit, 4, "Header rows to copy")], Blank, "Comments",
        "Include the Comments row when Copy with headers runs.",
        None, None, Ready
        => needs(N_BOOK), ctx_sub(P_SHEET_ROW | P_SHEET_CELL, 0, "Header rows to copy");
    Paste, "column.paste", &[m(Edit, 4)], Blank, "Paste",
        "Paste cells from Novaplot, Excel, LibreOffice or Google Sheets. Text rows above numbers (or the header rows of Copy with headers) set Long Name, Units and Comments.",
        None, None, Ready
        => needs(N_BOOK), scope(Scope::WORKSHEET), ctx(P_SHEET_ROW | P_SHEET_CELL, 0);
    PasteValuesOnly, "column.paste_values", &[m(Edit, 4)], Blank, "Paste values only",
        "Paste into the worksheet with every clipboard row as values: text rows at the top stay cells instead of becoming Long Name, Units and Comments.",
        sc(CMD_ALT, Key::V), None, Ready
        => needs(N_BOOK), ctx(P_SHEET_ROW | P_SHEET_CELL, 0);
    Find, "column.find", &[m(Edit, 5)], Blank, "Find…",
        "Find a number or text in the active workbook. Find next moves the cursor to the next match.",
        sc(CMD, Key::F), None, Ready
        => needs(N_BOOK);
    Replace, "column.replace", &[m(Edit, 5)], Blank, "Replace…",
        "Find and replace numbers or text in the active workbook (formula columns are skipped). Replace all is one undo step.",
        sc(CMD_ALT, Key::F), None, Ready
        => needs(N_BOOK);
    GoToRow, "column.go_to_row", &[m(Edit, 5)], Blank, "Go to row…",
        "Move the worksheet cursor to a row number and scroll it into view.",
        sc(CMD_ALT, Key::G), None, Ready
        => args(ROW), needs(N_BOOK);
    EditCell, "cell.edit", &[m(Data, 1)], Blank, "Edit",
        "Edit the active worksheet cell in place (F2).",
        None, None, Ready
        => needs(N_BOOK), scope(Scope::WORKSHEET), ctx(P_SHEET_CELL, 2);
    ClearCells, "cell.clear", &[m(Data, 1)], Blank, "Clear",
        "Clear the selected worksheet cells and editable header rows (Delete).",
        None, None, Ready
        => needs(N_BOOK), scope(Scope::WORKSHEET), ctx(P_SHEET_ROW | P_SHEET_CELL, 2);
    FillDown, "column.fill_down", &[m(Data, 1)], Blank, "Fill down",
        "Copy the first row of the worksheet selection into the rows below it (with one row selected: the row above into it); one undo step. Ctrl/⌘+D in a worksheet (on a graph it duplicates). To continue a series (1, 2 → 3, 4 …; dates; text repeated), drag the small square at the bottom-right corner of the selection down or right.",
        sc(CMD, Key::D), None, Ready
        => needs(N_BOOK), scope(Scope::WORKSHEET);
    FillRowNumbers, "column.fill_row_numbers", &[s(Data, 1, "Fill with")], Blank, "Row numbers",
        "Fill the selected columns with 1, 2, 3, … (visible rows only when a filter is active).",
        None, None, Ready
        => needs(N_BOOK), scope(Scope::WORKSHEET), ctx_sub(P_SHEET_HEADER, 1, "Fill with");
    FillLinear, "column.fill_linear", &[s(Data, 1, "Fill with")], Blank, "Linear sequence…",
        "Fill the selected columns with a sequence starting at the chosen value and advancing by the chosen step (visible rows only when a filter is active).",
        None, None, Ready
        => args(LINEAR), needs(N_BOOK), scope(Scope::WORKSHEET), ctx_sub(P_SHEET_HEADER, 1, "Fill with");
    FillUniform, "column.fill_uniform", &[s(Data, 1, "Fill with")], Blank, "Uniform random…",
        "Fill the selected columns with uniform random numbers between two bounds (visible rows only when a filter is active).",
        None, None, Ready
        => args(UNIFORM), needs(N_BOOK), scope(Scope::WORKSHEET), ctx_sub(P_SHEET_HEADER, 1, "Fill with");
    FillNormal, "column.fill_normal", &[s(Data, 1, "Fill with")], Blank, "Normal random…",
        "Fill the selected columns with normal random numbers with the chosen mean and standard deviation (visible rows only when a filter is active).",
        None, None, Ready
        => args(NORMAL), needs(N_BOOK), scope(Scope::WORKSHEET), ctx_sub(P_SHEET_HEADER, 1, "Fill with");
    RoleX, "column.role_x", &[s(Data, 2, "Set as")], Blank, "X",
        "Mark the selected columns as X columns: the Y columns to their right are plotted against them. One undo step.",
        None, None, Ready
        => needs(N_BOOK), scope(Scope::WORKSHEET), ctx_sub(P_SHEET_HEADER, 2, "Set as");
    RoleY, "column.role_y", &[s(Data, 2, "Set as")], Blank, "Y",
        "Mark the selected columns as Y columns, plotted against the nearest X column to their left. One undo step.",
        None, None, Ready
        => needs(N_BOOK), scope(Scope::WORKSHEET), ctx_sub(P_SHEET_HEADER, 2, "Set as");
    RoleZ, "column.role_z", &[s(Data, 2, "Set as")], Blank, "Z",
        "Mark the selected columns as Z columns, the values of contour, heatmap, 3D and polar map plots. One undo step.",
        None, None, Ready
        => needs(N_BOOK), scope(Scope::WORKSHEET), ctx_sub(P_SHEET_HEADER, 2, "Set as");
    RoleXErr, "column.role_x_err", &[s(Data, 2, "Set as")], Blank, "X error",
        "Mark the selected columns as X error bars of the Y column to their left (± the value). One undo step.",
        None, None, Ready
        => needs(N_BOOK), scope(Scope::WORKSHEET), ctx_sub(P_SHEET_HEADER, 2, "Set as");
    RoleYErr, "column.role_y_err", &[s(Data, 2, "Set as")], Blank, "Y error",
        "Mark the selected columns as Y error bars of the Y column to their left (± the value). One undo step.",
        None, None, Ready
        => needs(N_BOOK), scope(Scope::WORKSHEET), ctx_sub(P_SHEET_HEADER, 2, "Set as");
    RoleLabel, "column.role_label", &[s(Data, 2, "Set as")], Blank, "Label",
        "Mark the selected columns as point labels: their text is written next to the points of the Y column to their left. One undo step.",
        None, None, Ready
        => needs(N_BOOK), scope(Scope::WORKSHEET), ctx_sub(P_SHEET_HEADER, 2, "Set as");
    RoleGroup, "column.role_group", &[s(Data, 2, "Set as")], Blank, "Group",
        "Mark the selected columns as grouping columns: rows with the same value form one group (one curve or box each). One undo step.",
        None, None, Ready
        => needs(N_BOOK), scope(Scope::WORKSHEET), ctx_sub(P_SHEET_HEADER, 2, "Set as");
    RoleIgnore, "column.role_ignore", &[s(Data, 2, "Set as")], Blank, "Disregard",
        "Mark the selected columns as disregarded: plotting a whole sheet leaves them out; their data stays. One undo step.",
        None, None, Ready
        => needs(N_BOOK), scope(Scope::WORKSHEET), ctx_sub(P_SHEET_HEADER, 2, "Set as");
    InsertCells, "column.insert_cells", &[m(Data, 1)], Blank, "Insert rows or columns",
        "Insert empty rows above the selected rows, or empty columns before the selected columns when whole columns are selected; as many as are selected. Ctrl/⌘++ in a worksheet (on a graph it zooms in).",
        sc(CMD, Key::Plus), sc(CMD, Key::Equals), Ready
        => needs(N_BOOK), scope(Scope::WORKSHEET), ctx(P_SHEET_ROW, 1);
    DeleteCells, "column.delete_cells", &[m(Data, 1)], Blank, "Delete rows or columns",
        "Delete the selected rows, or the selected columns when whole columns are selected (plots of them are removed); undo restores them. Ctrl/⌘+− in a worksheet (on a graph it zooms out).",
        sc(CMD, Key::Minus), None, Ready
        => needs(N_BOOK), scope(Scope::WORKSHEET), ctx(P_SHEET_ROW, 1);
    SelectRows, "column.select_rows", &[m(Edit, 6)], Blank, "Select rows",
        "Select the whole rows of the worksheet selection (all columns).",
        sc(Modifiers::SHIFT, Key::Space), None, Ready
        => needs(N_BOOK);
    SelectColumns, "column.select_columns", &[m(Edit, 6)], Blank, "Select columns",
        "Select the whole columns of the worksheet selection (all rows).",
        sc(CTRL, Key::Space), None, Ready
        => needs(N_BOOK);
    SortAscending, "worksheet.sort_ascending", &[m(Data, 5)], Blank, "Sort ascending",
        "Sort all rows of the worksheet by the column of the cursor, smallest first; all columns move together, missing values go last. One undo step. The sorted column shows an arrow in its header; a click on a header's arrow sorts by that column, a second click reverses.",
        None, None, Ready
        => needs(N_BOOK), scope(Scope::WORKSHEET), ctx_sub(P_SHEET_HEADER, 1, "Sort worksheet by this column");
    SortDescending, "worksheet.sort_descending", &[m(Data, 5)], Blank, "Sort descending",
        "Sort all rows of the worksheet by the column of the cursor, largest first; all columns move together, missing values go last. One undo step.",
        None, None, Ready
        => needs(N_BOOK), scope(Scope::WORKSHEET), ctx_sub(P_SHEET_HEADER, 1, "Sort worksheet by this column");
    FilterColumn, "worksheet.filter", &[m(Data, 5)], Blank, "Filter…",
        "Show only the rows whose value in the column of the cursor is in a range, contains or starts with a text, is among the top or bottom n, or is (not) missing. Hidden rows stay in the sheet but are left out of plots, fits and statistics; row numbers keep their values. Also the funnel button in each column header.",
        sc(CMD_ALT, Key::L), None, Ready
        => needs(N_BOOK), scope(Scope::WORKSHEET);
    ClearFilters, "worksheet.clear_filters", &[m(Data, 5)], Blank, "Clear all filters",
        "Remove the row filters of every column of the worksheet, so all rows show and count again (one undo step). Also the funnel button next to \"Filtered: k of n rows\" above the sheet and in the status bar.",
        None, None, Ready
        => needs(N_BOOK), scope(Scope::WORKSHEET);

    StackColumns, "worksheet.stack", &[m(Data, 4)], Blank, "Stack columns…",
        "Wide to long format (pandas melt): the chosen id columns repeat once per remaining column, a column 'variable' holds the name of the stacked column and 'value' its values (units kept if they agree). Writes a new sheet Stacked1, or replaces the active sheet; one undo step.",
        None, None, Ready
        => needs(N_BOOK), ctx_sub(P_SHEET_HEADER, 2, "Worksheet");
    UnstackColumns, "worksheet.unstack", &[m(Data, 4)], Blank, "Unstack columns…",
        "Long to wide format, the inverse of Stack columns: one row per combination of the id columns, one column per distinct value of the variable column holding the matching values. Writes a new sheet Unstacked1, or replaces the active sheet; one undo step.",
        None, None, Ready
        => needs(N_BOOK), ctx_sub(P_SHEET_HEADER, 2, "Worksheet");
    Transpose, "worksheet.transpose", &[m(Data, 4)], Blank, "Transpose…",
        "Rows become columns: the first column lists the column names, then one column per row, named by a header column or by row number. Writes a new sheet Transposed1, or replaces the active sheet; one undo step.",
        None, None, Ready
        => needs(N_BOOK), ctx_sub(P_SHEET_HEADER, 2, "Worksheet");
    PivotTable, "worksheet.pivot", &[m(Data, 4)], Blank, "Pivot table…",
        "Summarize a value column by two key columns: one row per distinct row key, one column per distinct column key (both sorted naturally), each cell the sum, mean, count, minimum, maximum or first of the matching values. Writes a new sheet Pivot1, or replaces the active sheet; one undo step.",
        sc(CMD_ALT, Key::K), None, Ready
        => needs(N_BOOK), ctx_sub(P_SHEET_HEADER, 2, "Worksheet");
    MergeSheets, "worksheet.merge", &[m(Data, 4)], Blank, "Merge sheets on key…",
        "Join the active sheet with another sheet on a key column (inner, left, right or outer join, as in SQL): matching rows are put side by side, clashing column names get _2. Writes a new sheet Merged1, or replaces the active sheet; one undo step.",
        None, None, Ready
        => needs(N_BOOK), ctx_sub(P_SHEET_HEADER, 2, "Worksheet");
    ReduceRows, "worksheet.reduce_rows", &[m(Data, 4)], Blank, "Reduce rows…",
        "Thin out a sheet: keep every n-th row, combine blocks of n rows, or combine rows whose X falls into the same interval, by mean, sum, minimum, maximum, count or first value. Writes a new sheet Reduced1, or replaces the active sheet; one undo step.",
        None, None, Ready
        => needs(N_BOOK), ctx_sub(P_SHEET_HEADER, 2, "Worksheet");
    RemoveDuplicates, "worksheet.remove_duplicates", &[m(Data, 4)], Blank, "Remove duplicate rows…",
        "Remove rows that repeat an earlier row in the chosen key columns (all columns if none is chosen), keeping the first or the last of each group. Writes a new sheet Unique1, or replaces the active sheet; one undo step.",
        None, None, Ready
        => needs(N_BOOK), ctx_sub(P_SHEET_HEADER, 2, "Worksheet");
    NumberFormat, "column.number_format", &[m(Data, 6)], Blank, "Number format…",
        "How the selected columns write numbers: automatic (6 significant digits unless set), fixed decimals, scientific or engineering notation, thousands grouped. Only the display changes; the status bar shows the full value of the current cell. One undo step.",
        None, None, Ready
        => needs(N_BOOK), scope(Scope::WORKSHEET), ctx(P_SHEET_HEADER, 1);
    SetDigits, "column.set_digits", &[m(Data, 6)], Blank, "Set display digits…",
        "Set the display precision of the selected columns in their current notation. One undo step.",
        None, None, Ready
        => args(DIGITS), needs(N_BOOK), scope(Scope::WORKSHEET), ctx(P_SHEET_HEADER, 1);
    ConvertUnits, "column.convert_units", &[m(Data, 6)], Blank, "Convert units…",
        "Convert the values of the selected columns from their unit (Units row) to another one of the same kind: time (s, min, h, d), length, mass, temperature (°C, K, °F), pressure, energy, currency and more; the unit changes with them. Currencies use the exchange rates of the preferences (approximate built-in ones unless you enter current rates). A date/time column becomes the elapsed seconds since its first time, ready for fitting. Enter the target unit (s for elapsed seconds). One undo step.",
        None, None, Ready
        => args(TARGET_UNIT), needs(N_BOOK), scope(Scope::WORKSHEET), ctx(P_SHEET_HEADER, 1);
    HideColumns, "column.hide", &[m(Data, 6)], Blank, "Hide columns",
        "Hide the selected columns in the worksheet; their values still count for plots and analysis. A thin marker in the header shows where they are: click it to show them again. One undo step.",
        None, None, Ready
        => needs(N_BOOK), scope(Scope::WORKSHEET), ctx(P_SHEET_HEADER, 1);
    ShowAllColumns, "column.show_all", &[m(Data, 6)], Blank, "Show all columns",
        "Show every hidden column of the active sheet again (one undo step).",
        None, None, Ready
        => needs(N_BOOK);
    FreezePanes, "sheet.freeze_panes", &[m(Data, 6)], Blank, "Freeze panes",
        "Keep the header rows, the data rows above the current cell and the columns left of it in view while scrolling. Stored with the sheet; one undo step.",
        None, None, Ready
        => needs(N_BOOK), scope(Scope::WORKSHEET);
    FreezeHeaderRowsOnly, "sheet.freeze_header_rows_only", &[m(Data, 6)], Blank, "Freeze header rows only",
        "Keep the label and sparkline rows in view while all data rows and columns scroll. Stored with the active sheet.",
        None, None, Ready
        => needs(N_BOOK), scope(Scope::WORKSHEET);
    UnfreezePanes, "sheet.unfreeze_panes", &[m(Data, 6)], Blank, "Unfreeze panes",
        "Let all rows and columns of the active sheet scroll again.",
        None, None, Ready
        => needs(N_BOOK);

    NewGraph, "graph.new", &[s(File, 0, "New"), m(Plot, 0)], Graph, "New graph",
        "Create a line graph of the columns selected in the active worksheet, each against its designated X (X1, X2 …). Without a selection, an empty graph (one layer, no plots) is created: drag columns onto it, paste data or use Add plot.",
        sc(CMD, Key::G), None, Ready
        => bar_menu(Toolbar::Fixed(0), "New"), ctx(P_CANVAS, 0), frequent();
    CloneGraphWithData, "graph.clone_with_data", &[m(Plot, 0)], Blank, "Clone with new data…",
        "The same figure for the next sample: copy the active graph onto another sheet with the same columns (matched by short name, else long name). Analyses and fits shown in it run again on the new data, formula columns are carried over, styles and annotations are kept. A dialog asks for the new sheet; columns that cannot be matched are listed and nothing changes. One undo step.",
        None, None, Ready
        => needs(N_GRAPH | N_BOOKS), ctx(P_PAGE, 6);
    CloneBookWithData, "book.clone_with_data", &[m(Data, 3)], Blank, "Clone workbook with new data…",
        "Copy the active sheet's analyses and every graph that uses it onto another sheet or a data file (imported first) with the same columns. Formula columns are carried over, analyses and fits run again on the new data. A dialog asks for the sheet or file; columns that cannot be matched are listed and nothing changes. One undo step. In the project panel: right-click a workbook.",
        None, None, Ready
        => needs(N_BOOK);
    ReloadBook, "book.reload", &[m(Data, 3)], Import, "Reload from file",
        "Read the active sheet's data file again (with the import options remembered for it) and update everything that depends on it: formulas, analyses, fits and graphs. Columns are matched by long name, else short name; new columns are added, columns the file no longer has are removed unless a plot or analysis uses them. The message lists what changed. One undo step.",
        sc(CMD_SHIFT, Key::R), None, Ready
        => needs(N_BOOK), ctx(P_SHEET_HEADER, 4);
    ReplaceSource, "book.replace_source", &[m(Data, 3)], Blank, "Replace data file…",
        "Read another data file with the same columns into the active sheet and make it the sheet's source: the next sample in the same workbook, with its formulas, analyses, fits and graphs updated. A file that lacks a column of the sheet is refused and nothing changes. One undo step.",
        None, None, Ready
        => needs(N_BOOK);
    WatchSource, "book.watch_source", &[m(Data, 3)], Blank, "Watch data file",
        "Turn watching the active sheet's data file on or off: while on, the window checks the file every few seconds and reloads the sheet when it changed (e.g. while a measurement writes it). Saved with the project; one undo step.",
        None, None, Ready
        => needs(N_BOOK);
    NewWorkbook, "graph.new_workbook", &[s(File, 0, "New")], Workbook, "New workbook",
        "Create an empty workbook with two columns, A (X) and B (Y), to type or paste data into.",
        sc(CMD_SHIFT, Key::N), None, Ready
        => bar_menu(Toolbar::Fixed(0), "New"), ctx(P_CANVAS, 0);
    NewNote, "file.new_note", &[s(File, 0, "New")], Note, "New note",
        "Create a note in the folder shown on the workspace: text with simple Markdown (# heading, - list, **bold**, [[Document name]] links that open the document). Click the note to write, Esc or a click outside to finish.",
        None, None, Ready
        => ctx(P_CANVAS, 0);
    NewFolder, "file.new_folder", &[s(File, 0, "New")], NewFolder, "New folder",
        "Make a folder inside the folder shown on the canvas and name it in the project explorer.",
        None, None, Ready;
    AddPlot, "graph.add_plot", &[m(Plot, 0)], AddPlot, "Add plot…",
        "Open Plot setup aimed at the selected layer with an empty plot list: check the columns to plot there (from any sheet), press Add, then Plot. Nothing is added until you choose. The same column may be plotted more than once.",
        sc(CMD_SHIFT, Key::A), None, Ready
        => needs(N_GRAPH | N_BOOKS), scope(Scope::GRAPH), bar(Toolbar::Context(3)), ctx(P_PAGE | P_LAYER, 1);
    AddLayer, "graph.add_layer", &[m(Format, 0)], Blank, "Add inset",
        "Add a small layer with its own axes inside the selected layer, e.g. for a zoomed detail. Move and size it in the inspector (Position).",
        sc(CMD_SHIFT, Key::L), None, Ready
        => needs(N_GRAPH), ctx(P_PAGE | P_LAYER, 2);
    AddInsetWithPlot, "plot.add_inset", &[m(Plot, 2)], Blank, "Add inset with this plot",
        "Add an inset to the plot area of the selected plot showing a copy of the same curve, e.g. to zoom into a detail: set the inset's axis ranges, move and size it in the inspector (Position). One undo step.",
        None, None, Ready
        => needs(N_PLOT), ctx(P_PLOT, 6);
    FindPole, "plot.find_pole", &[m(Plot, 2)], Blank, "Find pole",
        "For the selected polar map (pole figure) plot: report χ, φ and intensity of the strongest grid point and the intensity-weighted centre on the sphere (intensities above the centre threshold under Pole figure), and mark the maximum with a callout. One undo step.",
        None, None, Ready
        => needs(N_PLOT), ctx(P_PLOT, 6);
    AddRightY, "graph.add_right_y", &[m(Format, 0)], Blank, "Add right Y axis",
        "Add a layer on the same plot area with its own Y axis on the right and the shared X axis (double-Y). Each further one gets an axis further right (multi-Y). Drag columns onto the graph near the right axis or move plots into the new layer.",
        sc(CMD_ALT, Key::Y), None, Ready
        => needs(N_GRAPH), ctx(P_PAGE | P_LAYER, 2);
    AddPanel, "graph.add_panel", &[m(Format, 0)], Blank, "Add panel below",
        "Add a panel below the existing ones. All panels are stacked, share the X range of the top panel and only the bottom one shows X labels.",
        None, None, Ready
        => needs(N_GRAPH), ctx(P_PAGE | P_LAYER, 2);
    StackPanels, "graph.stack_panels", &[m(Format, 0)], Blank, "Stack panels",
        "Arrange all panels of the graph top to bottom with a shared X axis (insets and right Y axes move with their panel).",
        None, None, Ready
        => needs(N_GRAPH), ctx(P_PAGE, 2);
    SwapPanels, "graph.swap_panels", &[s(Format, 1, "Arrange panels")], Blank, "Swap panels",
        "Exchange the cells of two selected grid panels, including their insets. Shift-drag a panel onto another cell to do the same. Panel labels stay in reading order.",
        None, None, Ready
        => needs(N_GRAPH), ctx_sub(P_LAYER, 9, "Arrange panels");
    FitLayersToPage, "graph.fit_layers", &[m(Format, 0)], Blank, "Fit layers to page",
        "Bring back layers that stick out of the page or are too small to grab: moves and shrinks them to lie inside the page (at least 2 % in size). One undo step.",
        None, None, Ready
        => needs(N_GRAPH), ctx(P_PAGE, 2);
    ApplyStyle, "format.apply_style", &[s(Format, 6, "Styles")], Blank, "Apply style…",
        "Give this graph the look of a saved style: a journal preset, the presentation preset or a style kept in the project (page size, fonts, lines, axes; texts and data stay). The styles are also listed right below this entry. One undo step.",
        None, None, Ready
        => args(style_fields(StyleCommand::Apply)), needs(N_GRAPH), ctx(P_PAGE, 7);
    ApplyStyleAll, "format.apply_style_all", &[s(Format, 6, "Styles")], Blank, "Apply style to all graphs…",
        "Give every graph of the project the look of a style you choose, as one undo step.",
        None, None, Ready
        => args(style_fields(StyleCommand::ApplyAll)), needs(N_GRAPH);
    SaveStyleAs, "format.save_style", &[s(Format, 6, "Styles")], Blank, "Save style as…",
        "Keep the look of this graph in the project under a name, to apply it to other graphs (Apply style). A style of the same name is replaced.",
        None, None, Ready
        => args(style_fields(StyleCommand::Save)), needs(N_GRAPH), ctx(P_PAGE, 7);
    DeleteStyle, "format.delete_style", &[s(Format, 6, "Styles")], Blank, "Delete style…",
        "Remove a style kept in the project (the presets stay). Graphs that use its look keep it. One undo step.",
        None, None, Ready
        => args(style_fields(StyleCommand::Delete)), needs(0);
    ScaleFonts, "format.scale_fonts", &[s(Format, 6, "Styles")], Blank, "Scale all fonts…",
        "Make every text of this graph larger or smaller by a factor, e.g. 120 % (tick labels, axis titles, legend, labels). One undo step.",
        None, None, Ready
        => args(style_fields(StyleCommand::ScaleFonts)), needs(N_GRAPH);
    ScaleLines, "format.scale_lines", &[s(Format, 6, "Styles")], Blank, "Scale all line widths…",
        "Make every line of this graph thicker or thinner by a factor, e.g. 120 % (axes, ticks, frames, grids, curves, annotations). One undo step.",
        None, None, Ready
        => args(style_fields(StyleCommand::ScaleLines)), needs(N_GRAPH);
    SaveDefaultStyle, "format.save_default_style", &[s(Format, 6, "Styles")], Blank, "Save style as my default",
        "Every new graph gets the look of this graph: page size, fonts, lines, axes and the other style settings you changed (not its texts or data). Kept across restarts.",
        None, None, Ready
        => needs(N_GRAPH), ctx(P_PAGE, 7);
    ClearDefaultStyle, "format.clear_default_style", &[s(Format, 6, "Styles")], Blank, "Use the built-in style for new graphs",
        "Forget the style saved with Save style as my default: new graphs get the built-in look again. Existing graphs keep theirs.",
        None, None, Ready
        => needs(0);
    FollowData, "format.follow_data", &[m(Format, 7)], Blank, "Follow the data",
        "Restore the generated text on the selected axis titles and legend entries. Their text updates when the plotted columns change. One undo step.",
        None, None, Ready
        => needs(N_GRAPH), scope(Scope::GRAPH), ctx(P_AXIS, 7);
    Panels2x1, "graph.panels_2x1", &[s(Format, 1, "Arrange panels")], Blank, "Panels 2 × 1 (shared X)",
        "Arrange the panels in 2 rows, one above the other, sharing the X range; only the bottom panel shows X labels. Empty panels are added as needed.",
        None, None, Ready
        => needs(N_GRAPH), ctx_sub(P_PAGE | P_LAYER, 9, "Arrange panels");
    Panels1x2, "graph.panels_1x2", &[s(Format, 1, "Arrange panels")], Blank, "Panels 1 × 2 (shared Y)",
        "Arrange the panels side by side in 2 columns sharing the Y range; only the left panel shows Y labels. Empty panels are added as needed.",
        None, None, Ready
        => needs(N_GRAPH), ctx_sub(P_PAGE | P_LAYER, 9, "Arrange panels");
    Panels2x2, "graph.panels_2x2", &[s(Format, 1, "Arrange panels")], Blank, "Panels 2 × 2 (shared X and Y)",
        "Arrange the panels in a 2 × 2 grid sharing X and Y ranges; X labels only on the bottom row, Y labels only on the left column. Empty panels are added as needed.",
        None, None, Ready
        => needs(N_GRAPH), ctx_sub(P_PAGE | P_LAYER, 9, "Arrange panels");
    Panels3x1, "graph.panels_3x1", &[s(Format, 1, "Arrange panels")], Blank, "Panels 3 × 1 (shared X)",
        "Arrange the panels in 3 rows sharing the X range; only the bottom panel shows X labels. Empty panels are added as needed.",
        None, None, Ready
        => needs(N_GRAPH), ctx_sub(P_PAGE | P_LAYER, 9, "Arrange panels");
    AddAxisBreak, "axis.add_break", &[m(Format, 2)], Blank, "Add axis break",
        "Leave out a range of the selected axis: adds a break over the middle 10 % of its current range. Set the range, gap position and marks (slashes, zigzag or gap only) in the inspector.",
        None, None, Ready
        => needs(N_AXIS), ctx(P_AXIS, 1);
    AddTickRow, "axis.add_tick_row", &[m(Format, 2)], Blank, "Add tick-label row",
        "Add a row of worksheet values under the tick labels of the selected axis (a tick-label table), e.g. a second quantity or sample names. Choose the column in the inspector.",
        None, None, Ready
        => needs(N_AXIS), ctx(P_AXIS, 1);
    AddText, "graph.add_text", &[m(Format, 3)], Text, "Add text",
        "Add a text annotation to the active graph and select it to type; drag it to move it. One undo step.",
        sc(NONE, Key::T), None, Ready
        => needs(N_GRAPH), ctx(P_PAGE | P_LAYER, 1);
    BarReverse, "color_bar.reverse", &[s(Format, 3, "Colour bar")], Blank, "Reverse colormap",
        "Reverse the colour mapping for the selected bars and their plots.", None, None, Ready => needs(N_COLOR_BAR), ctx(P_COLOR_BAR, 1);
    BarAuto, "color_bar.auto", &[s(Format, 3, "Colour bar")], Blank, "Auto range",
        "Use the data range for both limits of each selected colour scale.", None, None, Ready => needs(N_COLOR_BAR), ctx(P_COLOR_BAR, 1);
    BarLog, "color_bar.log", &[s(Format, 3, "Colour bar")], Blank, "Log scale",
        "Switch the selected colour scales between logarithmic and linear mapping.", None, None, Ready => needs(N_COLOR_BAR), ctx(P_COLOR_BAR, 1);
    BarTicks, "color_bar.ticks", &[s(Format, 3, "Colour bar")], Blank, "Show/hide ticks",
        "Toggle tick marks and value labels on the selected colour bars.", None, None, Ready => needs(N_COLOR_BAR), ctx(P_COLOR_BAR, 1);
    BarHide, "color_bar.hide", &[s(Format, 3, "Colour bar")], Blank, "Hide colour bar",
        "Hide the selected colour bars.", None, None, Ready => needs(N_COLOR_BAR), ctx(P_COLOR_BAR, 1);
    ToggleLegend, "graph.legend", &[m(Format, 3)], Blank, "Show/hide legend",
        "Show or hide the legend of the selected layer (the layer of the selected part); one undo step.",
        sc(CMD, Key::L), None, Ready
        => needs(N_GRAPH), ctx(P_PAGE | P_LAYER | P_LEGEND, 3);
    MiniToolbarReset, "view.mini_toolbar_reset", &[s(View, 4, "Mini toolbar")], Restore, "Reset position",
        "Return the mini toolbar for this kind of graph part to automatic placement.",
        None, None, Ready => needs(N_GRAPH);
    MiniToolbarDock, "view.mini_toolbar_dock", &[s(View, 4, "Mini toolbar")], Maximize, "Dock at the top of the graph",
        "Reserve a strip for the mini toolbar above the graph view.",
        None, None, Ready => needs(N_GRAPH);
    ToggleGrid, "graph.grid", &[m(Format, 3)], Grid, "Show/hide grid",
        "Show or hide the major grid lines of the bottom and left axes of the selected layer; one undo step.",
        sc(CMD_SHIFT, Key::G), None, Ready
        => needs(N_GRAPH), scope(Scope::GRAPH), ctx(P_PAGE | P_LAYER | P_AXIS, 3), frequent();
    Rescale, "graph.rescale", &[m(Format, 3)], Rescale, "Rescale",
        "Set all axes of the selected layer back to automatic ranges that fit the data.",
        sc(CMD, Key::R), None, Ready
        => needs(N_GRAPH), scope(Scope::GRAPH), bar(Toolbar::Context(2)), ctx(P_PAGE | P_LAYER | P_AXIS | P_PLOT, 3), frequent();

    ToolSelect, "annotate.select", &[s(View, 4, "Tools")], Select, "Select tool",
        "Back to selecting: click a part to select it, drag to move it; a plain drag in the plot area selects and does not pan (the choice is remembered, see the Pan and Zoom tools). Drag the square handles of a selected annotation to reshape it (its ends snap to data points; Alt places them freely, Shift keeps 15° steps). Esc also leaves a drawing tool.",
        None, None, Ready
        => needs(N_GRAPH), scope(Scope::GRAPH), bar(Toolbar::Context(0));
    ToolText, "annotate.text", &[s(Format, 4, "Draw")], TextTool, "Text tool",
        "Click to write a text; click on a data point to label it with its values (a callout). Drag from a data point to where the text goes to draw a callout with a leader line; the text then follows the point when the axes change. Alt: no snapping.",
        sc(ALT, Key::T), None, Ready
        => needs(N_GRAPH), scope(Scope::GRAPH), bar_menu(Toolbar::Context(4), "Draw"), ctx_sub(P_PAGE | P_LAYER, 8, "Draw");
    ToolArrow, "annotate.arrow", &[s(Format, 4, "Draw")], Arrow, "Arrow tool",
        "Drag on the graph to draw an arrow from where you press to where you release. Ends near a data point snap to it and stay on the data when the axes change; hold Alt to place them freely on the page, Shift for 15° steps.",
        sc(ALT, Key::A), None, Ready
        => needs(N_GRAPH), scope(Scope::GRAPH), bar_menu(Toolbar::Context(4), "Draw"), ctx_sub(P_PAGE | P_LAYER, 8, "Draw");
    ToolLine, "annotate.line", &[s(Format, 4, "Draw")], Line, "Line tool",
        "Drag to draw a straight line. Ends snap to data points (Alt: free), Shift keeps 15° steps.",
        sc(ALT, Key::L), None, Ready
        => needs(N_GRAPH), scope(Scope::GRAPH), bar_menu(Toolbar::Context(4), "Draw"), ctx_sub(P_PAGE | P_LAYER, 8, "Draw");
    ToolRectangle, "annotate.rectangle", &[s(Format, 4, "Draw")], Rectangle, "Rectangle tool",
        "Drag to draw a rectangle, e.g. to mark a region. Corners snap to data points (Alt: free), Shift draws a square. Set fill and outline in the format popup.",
        sc(ALT, Key::R), None, Ready
        => needs(N_GRAPH), scope(Scope::GRAPH), bar_menu(Toolbar::Context(4), "Draw"), ctx_sub(P_PAGE | P_LAYER, 8, "Draw");
    ToolEllipse, "annotate.ellipse", &[s(Format, 4, "Draw")], Ellipse, "Ellipse tool",
        "Drag to draw an ellipse inside the dragged rectangle. Shift draws a circle; Alt: no snapping.",
        sc(ALT, Key::E), None, Ready
        => needs(N_GRAPH), scope(Scope::GRAPH), bar_menu(Toolbar::Context(4), "Draw"), ctx_sub(P_PAGE | P_LAYER, 8, "Draw");
    ToolBracket, "annotate.bracket", &[s(Format, 4, "Draw")], Bracket, "Bracket tool",
        "Drag to draw a square bracket between two points, e.g. over two bars for a significance mark (add ** as its text). Shift keeps 15° steps.",
        sc(ALT, Key::K), None, Ready
        => needs(N_GRAPH), scope(Scope::GRAPH), bar_menu(Toolbar::Context(4), "Draw"), ctx_sub(P_PAGE | P_LAYER, 8, "Draw");
    ToolDimension, "annotate.dimension", &[s(Format, 4, "Draw")], Dimension, "Dimension tool",
        "Drag between two points to draw a dimension line labelled with Δx and Δy in data units. Ends snap to data points; elsewhere in a plot area they are placed in data coordinates, so the line follows the axes. Alt: free on the page.",
        sc(ALT, Key::M), None, Ready
        => needs(N_GRAPH), scope(Scope::GRAPH), bar_menu(Toolbar::Context(4), "Draw"), ctx_sub(P_PAGE | P_LAYER, 8, "Draw");
    ToolZoom, "annotate.zoom", &[s(View, 4, "Tools")], Zoom, "Zoom tool",
        "Drag a box in a layer to zoom its X and Y ranges to it (all axes on that plot area, e.g. both Y axes of a double-Y graph); a flat or narrow box zooms only X or only Y. Click to zoom in 2× around the point, Alt/Option+click to zoom out. Each zoom is one undo step; Rescale (Ctrl/⌘+R) goes back to the full data. Esc leaves the tool; a plain drag in the plot area then still draws a zoom box until you pick the Pan or Select tool (the choice is remembered).",
        sc(ALT, Key::Z), None, Ready
        => needs(N_GRAPH), scope(Scope::GRAPH), bar_menu(Toolbar::Context(0), "Pan or zoom");
    BringToFront, "graph.bring_to_front", &[s(Format, 5, "Order")], Blank, "Bring to front",
        "Draw the selected layers, texts or annotations above all others of their kind. One undo step.",
        sc(CMD_SHIFT, Key::CloseBracket), None, Ready
        => needs(N_GRAPH), scope(Scope::GRAPH), ctx_sub(P_TEXT | P_SHAPE, 7, "Order");
    SendToBack, "graph.send_to_back", &[s(Format, 5, "Order")], Blank, "Send to back",
        "Draw the selected layers, texts or annotations below all others of their kind. One undo step.",
        sc(CMD_SHIFT, Key::OpenBracket), None, Ready
        => needs(N_GRAPH), scope(Scope::GRAPH), ctx_sub(P_TEXT | P_SHAPE, 7, "Order");
    BringForward, "graph.bring_forward", &[s(Format, 5, "Order")], Blank, "Bring forward",
        "Draw the selected layers, texts or annotations one step higher. Drag layer rows in the Objects tree or project explorer to choose their drawing order. One undo step.",
        sc(CMD, Key::CloseBracket), None, Ready
        => needs(N_GRAPH), scope(Scope::GRAPH), ctx_sub(P_TEXT | P_SHAPE, 7, "Order");
    SendBackward, "graph.send_backward", &[s(Format, 5, "Order")], Blank, "Send backward",
        "Draw the selected layers, texts or annotations one step lower. One undo step.",
        sc(CMD, Key::OpenBracket), None, Ready
        => needs(N_GRAPH), scope(Scope::GRAPH), ctx_sub(P_TEXT | P_SHAPE, 7, "Order");
    GroupObjects, "graph.group", &[m(Format, 5)], Blank, "Group",
        "Group the selected texts and annotations: a click on one then selects all of them, and they move, align and delete together. Saved with the project.",
        None, None, Ready
        => needs(N_GRAPH), ctx(P_TEXT | P_SHAPE, 7);
    UngroupObjects, "graph.ungroup", &[m(Format, 5)], Blank, "Ungroup",
        "Dissolve the groups of the selected texts and annotations, so each can be selected and moved on its own again.",
        None, None, Ready
        => needs(N_GRAPH), ctx(P_TEXT | P_SHAPE, 7);
    AlignLeft, "graph.align_left", &[s(Format, 5, "Align")], Blank, "Align left",
        "Move the selected texts, annotations, legends or layers (two or more) so their left edges line up with the leftmost one. A group moves as one. One undo step.",
        None, None, Ready
        => needs(N_GRAPH), ctx_sub(P_TEXT | P_SHAPE | P_LEGEND, 7, "Align");
    AlignCenter, "graph.align_center", &[s(Format, 5, "Align")], Blank, "Align centre",
        "Move the selected texts, annotations, legends or layers so their horizontal centres line up on the centre of all of them. One undo step.",
        None, None, Ready
        => needs(N_GRAPH), ctx_sub(P_TEXT | P_SHAPE | P_LEGEND, 7, "Align");
    AlignRight, "graph.align_right", &[s(Format, 5, "Align")], Blank, "Align right",
        "Move the selected texts, annotations, legends or layers so their right edges line up with the rightmost one. One undo step.",
        None, None, Ready
        => needs(N_GRAPH), ctx_sub(P_TEXT | P_SHAPE | P_LEGEND, 7, "Align");
    AlignTop, "graph.align_top", &[s(Format, 5, "Align")], Blank, "Align top",
        "Move the selected texts, annotations, legends or layers so their top edges line up with the topmost one. One undo step.",
        None, None, Ready
        => needs(N_GRAPH), ctx_sub(P_TEXT | P_SHAPE | P_LEGEND, 7, "Align");
    AlignMiddle, "graph.align_middle", &[s(Format, 5, "Align")], Blank, "Align middle",
        "Move the selected texts, annotations, legends or layers so their vertical centres line up on the middle of all of them. One undo step.",
        None, None, Ready
        => needs(N_GRAPH), ctx_sub(P_TEXT | P_SHAPE | P_LEGEND, 7, "Align");
    AlignBottom, "graph.align_bottom", &[s(Format, 5, "Align")], Blank, "Align bottom",
        "Move the selected texts, annotations, legends or layers so their bottom edges line up with the lowest one. One undo step.",
        None, None, Ready
        => needs(N_GRAPH), ctx_sub(P_TEXT | P_SHAPE | P_LEGEND, 7, "Align");
    DistributeHorizontally, "graph.distribute_horizontally", &[s(Format, 5, "Align")], Blank, "Distribute horizontally",
        "Space the selected texts, annotations, legends or layers (three or more) evenly from left to right: the outer ones stay, the gaps between them become equal. One undo step.",
        None, None, Ready
        => needs(N_GRAPH), ctx_sub(P_TEXT | P_SHAPE | P_LEGEND, 7, "Align");
    DistributeVertically, "graph.distribute_vertically", &[s(Format, 5, "Align")], Blank, "Distribute vertically",
        "Space the selected texts, annotations, legends or layers (three or more) evenly from top to bottom: the outer ones stay, the gaps between them become equal. One undo step.",
        None, None, Ready
        => needs(N_GRAPH), ctx_sub(P_TEXT | P_SHAPE | P_LEGEND, 7, "Align");
    ToolPan, "annotate.pan", &[s(View, 4, "Tools")], Pan, "Pan tool",
        "A plain drag in the plot area pans the axes of the layer (the default); clicks still select and parts still move when dragged. The choice is remembered. Dragging along an axis pans only that axis, near its end stretches it, whatever the tool.",
        sc(ALT, Key::H), None, Ready
        => needs(N_GRAPH), scope(Scope::GRAPH), bar_menu(Toolbar::Context(0), "Pan or zoom");

    PlotAsLine, "plot.line", &[s(Plot, 1, "Plot type")], PlotLine, "Line",
        "Draw the selected plot as a line through its points, without symbols; data and colours stay. One undo step.",
        sc(ALT, Key::Num1), None, Ready
        => needs(N_GRAPH), scope(Scope::DOCUMENT), bar_menu(Toolbar::Context(3), "Plot type"), ctx_sub(P_PLOT, 8, "Plot type");
    PlotAsScatter, "plot.scatter", &[s(Plot, 1, "Plot type")], PlotScatter, "Scatter",
        "Draw the selected plot as symbols at its points, without a line; data and colours stay. One undo step.",
        sc(ALT, Key::Num2), None, Ready
        => needs(N_GRAPH), scope(Scope::DOCUMENT), bar_menu(Toolbar::Context(3), "Plot type"), ctx_sub(P_PLOT, 8, "Plot type");
    PlotAsLineSymbol, "plot.line_symbol", &[s(Plot, 1, "Plot type")], PlotLineSymbol, "Line + symbol",
        "Draw the selected plot as a line with a symbol at each point; data and colours stay. One undo step.",
        sc(ALT, Key::Num3), None, Ready
        => needs(N_GRAPH), scope(Scope::DOCUMENT), bar_menu(Toolbar::Context(3), "Plot type"), ctx_sub(P_PLOT, 8, "Plot type");
    PlotAsColumn, "plot.column", &[s(Plot, 1, "Plot type")], PlotColumn, "Column",
        "Draw the selected plot as vertical columns (bars) from zero to each value; data and colours stay. One undo step.",
        sc(ALT, Key::Num4), None, Ready
        => needs(N_GRAPH), scope(Scope::DOCUMENT), bar_menu(Toolbar::Context(3), "Plot type"), ctx_sub(P_PLOT, 8, "Plot type");
    PlotAsArea, "plot.area", &[s(Plot, 1, "Plot type")], PlotArea, "Area",
        "Draw the selected plot as a line with the area below it filled; data and colours stay. One undo step.",
        sc(ALT, Key::Num5), None, Ready
        => needs(N_GRAPH), scope(Scope::DOCUMENT), bar_menu(Toolbar::Context(3), "Plot type"), ctx_sub(P_PLOT, 8, "Plot type");
    PlotSetup, "plot.setup", &[m(Plot, 0)], PlotSetup, "Plot setup…",
        "Choose the data and the plot type: collect plots from columns of any sheets and workbooks in a plot list (Y, X, errors, axis), compare plot types in previews of your data, and plot into a new graph, an existing layer, a new right-Y layer or a new panel.",
        sc(CMD_ALT, Key::P), None, Ready
        => needs(N_BOOKS), frequent(), ctx_sub(P_SHEET_HEADER, 2, "Plot"), ctx2_sub(P_SHEET_CELL, 3, "Plot");
    QuickPlot, "plot.smart", &[m(Plot, 0)], PlotSetup, "Quick plot",
        "Plot the selected worksheet columns (all Y columns if none is selected) in a new graph in the type that fits the data: a heatmap for an X/Y grid or a Z column, polar coordinates for angles, columns for categories. The message says why. With the preference Plot advice set to apply, log axes and stacked panels are used too; set to off, lines are drawn. One undo step.",
        sc(CMD_ALT, Key::Q), None, Ready
        => needs(N_BOOK), scope(Scope::WORKSHEET), bar(Toolbar::Context(0)), frequent(), ctx_sub(P_SHEET_HEADER, 2, "Plot"), ctx2_sub(P_SHEET_CELL, 3, "Plot");
    SheetPlotLine, "plot.sheet_line", &[s(Plot, 3, "Plot columns")], PlotLine, "Line",
        "Plot the selected worksheet columns as connected lines in a new graph against the X column to their left.",
        None, None, Ready
        => needs(N_BOOK), scope(Scope::WORKSHEET), ctx_sub(P_SHEET_HEADER, 2, "Plot"), ctx2_sub(P_SHEET_CELL, 3, "Plot");
    SheetPlotScatter, "plot.sheet_scatter", &[s(Plot, 3, "Plot columns")], PlotScatter, "Scatter",
        "Plot the selected worksheet columns as symbols in a new graph against the X column to their left.",
        None, None, Ready
        => needs(N_BOOK), scope(Scope::WORKSHEET), ctx_sub(P_SHEET_HEADER, 2, "Plot"), ctx2_sub(P_SHEET_CELL, 3, "Plot");
    SheetPlotLineSymbol, "plot.sheet_line_symbol", &[s(Plot, 3, "Plot columns")], PlotLineSymbol, "Line + symbol",
        "Plot the selected worksheet columns as lines with symbols in a new graph against the X column to their left.",
        None, None, Ready
        => needs(N_BOOK), scope(Scope::WORKSHEET), ctx_sub(P_SHEET_HEADER, 2, "Plot"), ctx2_sub(P_SHEET_CELL, 3, "Plot");
    SheetPlotColumn, "plot.sheet_column", &[s(Plot, 3, "Plot columns")], PlotColumn, "Column",
        "Plot the selected worksheet columns as vertical columns in a new graph against the X column to their left.",
        None, None, Ready
        => needs(N_BOOK), scope(Scope::WORKSHEET), ctx_sub(P_SHEET_HEADER, 2, "Plot"), ctx2_sub(P_SHEET_CELL, 3, "Plot");
    SheetPlotArea, "plot.sheet_area", &[s(Plot, 3, "Plot columns")], PlotArea, "Area",
        "Plot the selected worksheet columns as filled areas in a new graph against the X column to their left.",
        None, None, Ready
        => needs(N_BOOK), scope(Scope::WORKSHEET), ctx_sub(P_SHEET_HEADER, 2, "Plot"), ctx2_sub(P_SHEET_CELL, 3, "Plot");
    SheetPlotHistogram, "plot.sheet_histogram", &[s(Plot, 3, "Plot columns")], Blank, "Histogram",
        "Plot a histogram (counts per bin) of each selected worksheet column; the bin width is chosen automatically.",
        None, None, Ready
        => needs(N_BOOK), scope(Scope::WORKSHEET), ctx_sub(P_SHEET_HEADER, 2, "Plot"), ctx2_sub(P_SHEET_CELL, 3, "Plot");
    SheetPlotBox, "plot.sheet_box", &[s(Plot, 3, "Plot columns")], Blank, "Box",
        "Plot box charts of the selected worksheet columns side by side: median, quartiles and whiskers of each column.",
        None, None, Ready
        => needs(N_BOOK), scope(Scope::WORKSHEET), ctx_sub(P_SHEET_HEADER, 2, "Plot"), ctx2_sub(P_SHEET_CELL, 3, "Plot");
    SheetPlotViolin, "plot.sheet_violin", &[s(Plot, 3, "Plot columns")], Blank, "Violin",
        "Violin plots (kernel density) of the selected worksheet columns side by side.",
        None, None, Ready
        => needs(N_BOOK), scope(Scope::WORKSHEET), ctx_sub(P_SHEET_HEADER, 2, "Plot"), ctx2_sub(P_SHEET_CELL, 3, "Plot");
    SheetPlotStrip, "plot.sheet_strip", &[s(Plot, 3, "Plot columns")], Blank, "Strip",
        "The values of each selected worksheet column as points with random horizontal spread, side by side.",
        None, None, Ready
        => needs(N_BOOK), scope(Scope::WORKSHEET), ctx_sub(P_SHEET_HEADER, 2, "Plot"), ctx2_sub(P_SHEET_CELL, 3, "Plot");
    SheetPlotQq, "plot.sheet_qq", &[s(Plot, 3, "Plot columns")], Blank, "QQ (normal)",
        "Normal probability plot of each selected worksheet column: normal data lies on a straight line.",
        None, None, Ready
        => needs(N_BOOK), scope(Scope::WORKSHEET), ctx_sub(P_SHEET_HEADER, 2, "Plot"), ctx2_sub(P_SHEET_CELL, 3, "Plot");
    SheetPlotEcdf, "plot.sheet_ecdf", &[s(Plot, 3, "Plot columns")], Blank, "ECDF",
        "Plot the empirical cumulative distribution (fraction of values ≤ x) of each selected worksheet column.",
        None, None, Ready
        => needs(N_BOOK), scope(Scope::WORKSHEET), ctx_sub(P_SHEET_HEADER, 2, "Plot"), ctx2_sub(P_SHEET_CELL, 3, "Plot");
    SheetPlotDoubleY, "plot.sheet_double_y", &[s(Plot, 3, "Plot columns")], Blank, "Double Y",
        "The first selected column on the left Y axis, every further one on its own right Y axis, all with a shared X axis.",
        None, None, Ready
        => needs(N_BOOK), scope(Scope::WORKSHEET), ctx_sub(P_SHEET_HEADER, 2, "Plot"), ctx2_sub(P_SHEET_CELL, 3, "Plot");
    LayerContents, "plot.layer_contents", &[m(Plot, 0)], Blank, "Layer contents…",
        "List the plots of every layer of the active graph with their data (sheet!column and designation). Replace a plot's X, Y, error or label column by a column of any sheet, move a plot to another layer or axis, add or remove plots. Every change is one undo step.",
        None, None, Ready
        => needs(N_GRAPH);

    Fit, "analysis.fit", &[m(Analysis, 0)], Fit, "Fit…",
        "Open the fit workbench on the selected curve or worksheet column. Choose a library or user-defined model, fit several datasets with shared parameters, or preview a fitted XYZ grid. Keep a fit to add its report and results as one undo step.",
        sc(CMD_SHIFT, Key::Y), None, Ready
        => scope(Scope::GRAPH), bar(Toolbar::Context(3)), ctx(P_PLOT, 1), frequent();
    StatsOnColumns, "analysis.stats_columns", &[m(Statistics, 0)], Statistics, "Statistics on columns",
        "Descriptive statistics of the selected worksheet columns (all columns if none is selected): N, missing, mean, SD, SE, min, quartiles, median, max, sum, skewness, kurtosis and the 95 % confidence interval of the mean, written to a new sheet DescStats1. Masked cells are left out.",
        None, None, Ready
        => needs(N_BOOK), scope(Scope::WORKSHEET), bar(Toolbar::Context(0)), ctx(P_SHEET_HEADER, 2);
    CurveStatistics, "analysis.curve_statistics", &[m(Statistics, 0)], Statistics, "Statistics of curve…",
        "Descriptive statistics of the selected curve (N, mean, SD, SE, min, quartiles, median, max, sum, skewness, kurtosis, 95 % interval of the mean) over the visible X range of its layer, or between the data cursors when they are shown, in a pane beside the graph. Writes a sheet DescStats1 and shows it in the results panel; one undo step.",
        None, None, Ready
        => needs(N_PLOT), scope(Scope::GRAPH), ctx(P_PLOT, 1);
    Smooth, "analysis.smooth", &[m(Analysis, 1)], Blank, "Smooth…",
        "Smooth the selected worksheet column or curve (moving average, Savitzky–Golay, LOWESS, Gaussian kernel or median filter) in a pane beside the document, with a live preview. The result is inserted as a new column right after the source; masked cells are left out. It is recalculated when the source changes.",
        None, None, Ready
        => needs(N_BOOKS), ctx(P_PLOT, 1), ctx2(P_SHEET_HEADER, 2);
    FitWorkbench, "analysis.fit_workbench", &[m(Analysis, 0)], Fit, "Fit workbench…",
        "Try and compare models in the fit tab. Fit one curve, share parameters across several plots, or select a Z column and preview a fitted surface. Keep a row to add its report and fitted data in one undo step.",
        None, None, Ready
        => needs(N_PLOT), scope(Scope::GRAPH), ctx(P_PLOT, 1);
    FitCopyText, "analysis.fit_copy_text", &[s(Analysis, 0, "Copy fit parameters")], Copy, "As text",
        "Copy the parameters of the selected fitted curve (or of the row shown in the fit workbench) as readable lines: the equation, each parameter as value ± standard error with its unit (from the units of the X and Y columns), R², reduced χ² and the number of points.",
        None, None, Ready
        => ctx_sub(P_PLOT, 1, "Copy fit parameters");
    FitCopyTsv, "analysis.fit_copy_tsv", &[s(Analysis, 0, "Copy fit parameters")], Copy, "As TSV (spreadsheet)",
        "Copy the parameters of the selected fitted curve (or of the row shown in the fit workbench) as tab-separated rows (parameter, value, standard error, unit, then R², reduced χ², AIC, BIC and N), to paste into a spreadsheet.",
        None, None, Ready
        => ctx_sub(P_PLOT, 1, "Copy fit parameters");
    FitCopyLatex, "analysis.fit_copy_latex", &[s(Analysis, 0, "Copy fit parameters")], Copy, "As LaTeX table",
        "Copy the parameters of the selected fitted curve (or of the row shown in the fit workbench) as a LaTeX tabular: value ± error in math mode, the unit in its own column, R², reduced χ² and N below.",
        None, None, Ready
        => ctx_sub(P_PLOT, 1, "Copy fit parameters");
    FitResultBox, "analysis.fit_result_box", &[m(Analysis, 0)], Text, "Add fit result box",
        "Add a text box with the equation and the parameters (value ± error with units) and R² of the selected fitted curve to its graph, next to the curve, as one undo step. Edit or move it like any text.",
        None, None, Ready
        => needs(N_PLOT), scope(Scope::GRAPH), ctx(P_PLOT, 1);
    FitLayer, "analysis.fit_layer", &[m(Analysis, 0)], Fit, "Fit all plots of the layer",
        "Fit the model of the selected fitted curve (or the fit workbench's model) to every data plot of its layer and write one summary sheet FitAll1 with one row per plot: each parameter with its error, R², reduced χ², AIC, BIC and N; plots that cannot be fitted get the reason. One undo step.",
        None, None, Ready
        => needs(N_PLOT), scope(Scope::GRAPH), ctx(P_PLOT, 1);
    FitRefit, "analysis.fit_refit", &[m(Analysis, 0)], Fit, "Refit with other settings…",
        "Open the fit workbench on the data curve of the selected fitted curve, with that fit's function, weighting and X range, to try other settings and models and keep the better fit.",
        None, None, Ready
        => needs(N_PLOT), scope(Scope::GRAPH), ctx(P_PLOT, 1);
    FitEvaluate, "analysis.fit_evaluate", &[m(Analysis, 0)], Fit, "Evaluate…",
        "Evaluate a fitted curve at values from a worksheet column, list or range. Write values, derivatives, integrals or inverse roots to a worksheet that follows refits. Evaluating a workbench row also keeps it.",
        None, None, Ready
        => ctx(P_PLOT, 1);
    FitCopyMcp, "analysis.fit_copy_mcp", &[m(Analysis, 0)], Copy, "Copy as MCP call",
        "Copy the fit_plot arguments of a fit workbench row as JSON.",
        None, None, Ready;
    ChangeParameters, "analysis.change_parameters", &[m(Analysis, 1)], Blank, "Change parameters…",
        "Open the analysis that made the selected column (smoothing, filters, calculus, peaks, time series, gridding, reshaping) with its options, and replace the result in place: the column keeps its name, plots of it keep working.",
        None, None, Ready
        => needs(N_BOOK), scope(Scope::WORKSHEET);
    GridXyz, "analysis.grid_xyz", &[m(Analysis, 1)], Blank, "Grid XYZ data…",
        "Interpolate scattered X, Y, Z columns (the selected ones, or those of the selected contour plot) onto a regular grid (thin-plate spline, linear or natural neighbour on the triangulation, nearest, inverse distance or kriging), with grid size, bounds and an optional mask outside the convex hull, in a pane beside the document with a live preview. Writes a new sheet Gridded1 with x, y and z columns (every x with every y) and can plot it as contour, heatmap or image; one undo step.",
        None, None, Ready
        => needs(N_BOOK);
    Differentiate, "analysis.differentiate", &[m(Analysis, 1)], Blank, "Differentiate…",
        "First or second derivative of the selected worksheet column or curve against its X column: central differences (uneven X spacing allowed) or Savitzky–Golay (evenly spaced X, smooths too), in a pane beside the document with a live preview. The result is inserted as a new column right after it; masked cells are left out.",
        None, None, Ready
        => needs(N_BOOKS), ctx(P_PLOT, 1), ctx2_sub(P_SHEET_HEADER, 2, "Column math");
    Integrate, "analysis.integrate", &[m(Analysis, 1)], Blank, "Integrate…",
        "Integrate the selected worksheet column or curve over its X column (trapezoid or Simpson rule), in a pane beside the document with a live preview. Inserts the cumulative integral as a new column right after it and reports the area, absolute area and peak position.",
        None, None, Ready
        => needs(N_BOOKS), ctx(P_PLOT, 1), ctx2_sub(P_SHEET_HEADER, 2, "Column math");
    Normalize, "analysis.normalize", &[m(Analysis, 1)], Blank, "Normalize…",
        "Normalize the selected worksheet column or curve: to a largest absolute value of 1, to the range [0, 1], to area 1, as z-scores, or divided by a value, in a pane beside the document with a live preview. The result is inserted as a new column right after it.",
        None, None, Ready
        => needs(N_BOOKS), ctx(P_PLOT, 1), ctx2_sub(P_SHEET_HEADER, 2, "Column math");
    Interpolate, "analysis.interpolate", &[m(Analysis, 1)], Blank, "Interpolate onto this X…",
        "Interpolate Y columns of a sheet (linear, natural cubic spline or nearest point) onto the X column of the active sheet and append them, e.g. to subtract or compare curves measured at different X, in a pane beside the document with a live preview. Outside the source data the cells stay empty unless you choose to extrapolate.",
        None, None, Ready
        => needs(N_BOOK), ctx_sub(P_SHEET_HEADER, 2, "Column math");

    StatsHypothesis, "statistics.hypothesis", &[m(Statistics, 1)], Blank, "Hypothesis tests…",
        "t-tests (one-sample, two-sample Welch or Student, paired), z-tests with known σ, variance tests (F, χ², Levene, Bartlett), exact binomial and proportion tests, and Poisson rate tests on the selected columns, or on a value column with a group column (indexed). Choose the alternative, confidence level and null value; Run writes a report sheet (TTest1, …) to the workbook with the result tables and a one-line conclusion. One undo step.",
        sc(CMD_ALT, Key::T), None, Ready
        => needs(N_BOOK);
    StatsAnova, "statistics.anova", &[m(Statistics, 1)], Blank, "ANOVA…",
        "One-way ANOVA with Welch's ANOVA, η² and a post-hoc test (Tukey, Bonferroni, Holm, Scheffé, Šidák, Fisher LSD, Games–Howell), two-way ANOVA with interaction (indexed data: a value column and two factor columns; Type I/II/III sums of squares) and repeated-measures ANOVA with Mauchly's test and Greenhouse–Geisser/Huynh–Feldt corrections. Writes a report sheet (ANOVA1, RMANOVA1) with a one-line conclusion; one undo step.",
        None, None, Ready
        => needs(N_BOOK);
    StatsNonparametric, "statistics.nonparametric", &[m(Statistics, 1)], Blank, "Nonparametric tests…",
        "Rank tests: Wilcoxon signed-rank (one sample or paired), Mann–Whitney U, Kruskal–Wallis with Dunn's pairwise test, Friedman, two-sample Kolmogorov–Smirnov, sign test and Mood's median test, on the selected columns or indexed data. Writes a report sheet with the statistic, p-value, estimate and a one-line conclusion; one undo step.",
        None, None, Ready
        => needs(N_BOOK);
    StatsCorrelation, "statistics.correlation", &[m(Statistics, 2)], Blank, "Correlation…",
        "Pearson, Spearman or Kendall correlation of the selected columns: each pair with its test and confidence interval, and for three or more columns the correlation matrix and the matrix of p-values. Partial correlation of the first two columns controlling for the others. Writes a report sheet (Correlation1, PartialCor1); one undo step.",
        None, None, Ready
        => needs(N_BOOK);
    StatsDistribution, "statistics.distribution", &[m(Statistics, 0)], Blank, "Normality, outliers, cross tab…",
        "Normality tests (Shapiro–Wilk, Lilliefors, Anderson–Darling, D'Agostino–Pearson, Jarque–Bera) and outlier tests (Grubbs, Dixon's Q, generalized ESD, Tukey's fences, modified z-score) for each selected column or group, and the cross tabulation of two category columns with the χ² test of independence, Fisher's exact test (2 × 2) and Cramér's V. Writes a report sheet; one undo step.",
        None, None, Ready
        => needs(N_BOOK);
    StatsMultivariate, "statistics.multivariate", &[m(Statistics, 3)], Blank, "Multivariate analysis…",
        "Principal component analysis (covariance or correlation: eigenvalues, explained variance, loadings, a scores sheet, scree plot and biplot), k-means clustering (k, seed, restarts: a cluster column, the centroids and a scatter coloured by cluster), hierarchical clustering (Ward, average, complete or single linkage: merge table, dendrogram and a cluster column for k clusters) and linear discriminant analysis (variables, then the class column: classification tables and functions). One undo step.",
        None, None, Ready
        => needs(N_BOOK);
    StatsSurvival, "statistics.survival", &[m(Statistics, 3)], Blank, "ROC curves and survival…",
        "ROC curve of one or more score columns against a class label column (the last selected) with AUC ± DeLong SE, its confidence interval and the Youden threshold, or DeLong's test comparing two scores; Kaplan–Meier survival curves from a time, an event (1 = event, 0 = censored) and an optional group column, with censor marks, median survival and the log-rank and Peto–Peto tests. Report sheet, curve sheet and graph in one undo step.",
        None, None, Ready
        => needs(N_BOOK);
    StatsControlChart, "statistics.control_chart", &[s(Statistics, 4, "Quality")], Blank, "Control chart…",
        "Shewhart control charts: X̄–R and X̄–S (one column cut into subgroups, one column per subgroup, or a value and a subgroup id column), I-MR for individual values, and the p, np, c and u charts for counts with their sample sizes. Limits from all points, the first (phase-I) points or a given mean and sigma; Western Electric or Nelson run rules. Writes a report sheet (centre, limits, sigma, violations with point and rule), a data sheet and the chart with the R, S or MR panel below; signals in red. One undo step.",
        None, None, Ready
        => needs(N_BOOK);
    StatsCapability, "statistics.capability", &[s(Statistics, 4, "Quality")], Blank, "Process capability…",
        "Process capability of the selected column against LSL, USL and target (any may be empty): Cp, Cpk with confidence intervals, Cpl, Cpu, Pp, Ppk, Cpm, within sigma (R̄/d2 of the subgroups, or the moving range for subgroup size 1) and overall sigma, observed and expected ppm outside the specification. Writes a report sheet and a histogram with the within and overall normal curves and the specification lines. One undo step.",
        None, None, Ready
        => needs(N_BOOK);
    StatsAutocorrelation, "statistics.autocorrelation", &[s(Statistics, 5, "Time series")], Blank, "Autocorrelation…",
        "Autocorrelation (ACF) and partial autocorrelation (PACF) of the selected column (values in time order) up to the largest lag, with the white-noise band ±1.96/√n and the Ljung–Box test at every lag. Writes a report sheet, a data sheet and a graph with the ACF and PACF as stems in two panels. One undo step.",
        None, None, Ready
        => needs(N_BOOK);
    StatsArima, "statistics.arima", &[s(Statistics, 5, "Time series")], Blank, "ARIMA…",
        "ARIMA(p,d,q) model of the selected column, optionally with a seasonal part (P,D,Q) and period, estimated by CSS, exact ML or CSS then ML: coefficients with SE, z and p-values, σ², log likelihood, AIC, AICc and BIC, and the forecast for the horizon with its prediction interval. Writes a report sheet, a data sheet with fitted values and residuals, the forecast graph with the prediction band and a residual graph. One undo step.",
        None, None, Ready
        => needs(N_BOOK);
    StatsSmoothing, "statistics.exp_smoothing", &[s(Statistics, 5, "Time series")], Blank, "Exponential smoothing…",
        "Exponential smoothing of the selected column: simple, Holt (linear trend), damped Holt, or Holt–Winters with additive or multiplicative seasonality of the given period. The smoothing parameters α, β, γ, φ are fitted by least squares of the one-step errors; writes a report sheet with the parameters and the forecast, a data sheet and a graph of the data, the fitted values and the forecast with its band. One undo step.",
        None, None, Ready
        => needs(N_BOOK);
    StatsDecomposition, "statistics.decomposition", &[s(Statistics, 5, "Time series")], Blank, "Decomposition…",
        "Seasonal decomposition of the selected column into trend, seasonal and remainder: STL (loess) or classical additive or multiplicative (moving averages), for the given period. Writes a report sheet with the component variances, the strength of trend and seasonality and the seasonal figure, a data sheet with the components and a four-panel graph (data, trend, seasonal, remainder). One undo step.",
        None, None, Ready
        => needs(N_BOOK);
    StatsUnitRoot, "statistics.unit_root", &[s(Statistics, 5, "Time series")], Blank, "Unit-root tests…",
        "Augmented Dickey–Fuller test (null: unit root) and KPSS test (null: level or trend stationary) of the selected column, with statistic, lags and p-value and a one-line conclusion on whether the series is stationary or should be differenced. Writes a report sheet; one undo step.",
        None, None, Ready
        => needs(N_BOOK);

    SignalFft, "signal.fft", &[s(Analysis, 2, "Signal")], Blank, "FFT spectrum…",
        "Amplitude spectrum of the selected column by FFT: choose the window (Hann, Hamming, Blackman, flat top, …) and detrending. X must be evenly spaced (frequencies in cycles per X unit, Hz for seconds); without an X column the row number is used. Writes a sheet FFT1 with frequency, amplitude, phase (°), power and dB and plots the amplitude on a log axis. One undo step.",
        sc(CMD_ALT, Key::S), None, Ready
        => needs(N_BOOK), ctx(P_PLOT, 1);
    SignalPsd, "signal.psd", &[s(Analysis, 2, "Signal")], Blank, "Power spectral density…",
        "Power spectral density of the selected column by Welch's method (overlapping windowed segments, averaged; SciPy-compatible): choose the window and the segment length. Writes a sheet PSD1 with frequency and PSD (units²/Hz) and plots it on a log axis; the area under the PSD is the mean power. One undo step.",
        None, None, Ready
        => needs(N_BOOK);
    SignalFilter, "signal.filter", &[s(Analysis, 2, "Signal")], Blank, "Filter…",
        "Low-pass, high-pass, band-pass or band-stop filter of the selected column: FFT filter (ideal or Butterworth-shaped), IIR filter (Butterworth, Chebyshev I/II, elliptic, Bessel; order, ripple, attenuation) or FIR filter (window design, number of taps), run forwards and backwards for zero phase or causal. The filtered column is inserted right after the source; one undo step.",
        None, None, Ready
        => needs(N_BOOK);
    SignalCorrelate, "signal.correlate", &[s(Analysis, 2, "Signal")], Blank, "Correlation…",
        "Auto-correlation of the selected column, or cross-correlation with a second signal (the second selected column; raw, biased, unbiased or as correlation coefficient, optional maximum lag, means removed), with the lag of the maximum (the time delay). Writes a sheet Corr1 and plots it; one undo step.",
        None, None, Ready
        => needs(N_BOOK);
    SignalConvolve, "signal.convolve", &[s(Analysis, 2, "Signal")], Blank, "Convolution…",
        "Convolution of the selected column with a second signal (the second selected column, else the next Y column; full, same or valid part). Writes a sheet Conv1 and plots it; one undo step.",
        None, None, Ready
        => needs(N_BOOK);
    SignalSnr, "signal.snr", &[s(Analysis, 2, "Signal")], Blank, "SNR and THD…",
        "Signal-to-noise ratio and total harmonic distortion of a test tone in the selected column, from its windowed power spectrum: the strongest tone is the signal, its harmonics (2f, 3f, …) count for the THD and are left out of the noise. Writes a report sheet SNR1; one undo step.",
        None, None, Ready
        => needs(N_BOOK);
    SignalSpectrogram, "signal.spectrogram", &[s(Analysis, 2, "Time–frequency")], Blank, "Spectrogram (STFT)…",
        "Spectrogram of the selected column (evenly spaced X): the power spectrum of overlapping windowed segments (window, segment length, overlap, density or spectrum scaling, optionally in dB). Writes a sheet STFT1 with time, frequency and power in long format and a heatmap with time on X, frequency on Y and a colour bar. One undo step.",
        None, None, Ready
        => needs(N_BOOK);
    SignalCwt, "signal.cwt", &[s(Analysis, 2, "Time–frequency")], Blank, "Wavelet transform (CWT)…",
        "Continuous wavelet transform of the selected column (Morlet, Paul or Mexican hat wavelet, period range): the wavelet power divided by the variance over time and period as a heatmap on a logarithmic, reversed period axis, with the cone of influence and the 95 % significance contour against red noise. Writes a sheet CWT1; one undo step.",
        None, None, Ready
        => needs(N_BOOK);
    SignalDenoise, "signal.wavelet_denoise", &[s(Analysis, 2, "Time–frequency")], Blank, "Wavelet denoise (DWT)…",
        "Wavelet denoising of the selected column: discrete wavelet transform with a Daubechies wavelet (db1 = Haar … db10) to the given level, soft or hard universal threshold estimated from the finest details, and reconstruction. The denoised column is inserted after the source and drawn over it in a new graph; one undo step.",
        None, None, Ready
        => needs(N_BOOK);
    SignalHilbert, "signal.hilbert", &[s(Analysis, 2, "Time–frequency")], Blank, "Envelope and instantaneous frequency…",
        "Hilbert transform of the selected column (evenly spaced X): the envelope (instantaneous amplitude), the unwrapped instantaneous phase and the instantaneous frequency are inserted as new columns after the source, and a graph shows the signal with its envelope. One undo step.",
        None, None, Ready
        => needs(N_BOOK);
    SignalLombScargle, "signal.lomb_scargle", &[s(Analysis, 2, "Time–frequency")], Blank, "Lomb–Scargle periodogram…",
        "Periodogram of unevenly sampled data (the selected Y column against its X column) by the Lomb–Scargle method over a frequency range (default 1/T to the average Nyquist frequency). Writes a sheet LombScargle1 with frequency, normalised and Scargle power and period, plots it, and gives the highest peak with its false-alarm probability (Baluev). One undo step.",
        None, None, Ready
        => needs(N_BOOK);

    PeaksBaseline, "peaks.baseline", &[s(Analysis, 3, "Peaks")], Blank, "Baseline…",
        "Baseline of the selected column or curve, in a pane beside the document with a live preview: asymmetric least squares (λ, p), iterative polynomial (order), rubber band (segments) or straight lines through automatic anchor points. Inserts the baseline and the corrected data (data − baseline) right after the column and draws the baseline on the graph; one undo step.",
        None, None, Ready
        => needs(N_BOOKS), ctx_sub(P_PLOT, 1, "Peaks");
    PeaksFind, "peaks.find", &[s(Analysis, 3, "Peaks")], Blank, "Find peaks…",
        "Find the peaks (or dips) of the selected column or curve after an optional baseline, in a pane beside the document with a live preview, filtered by minimum prominence, height, width and distance (SciPy's find_peaks with X units). Writes a peak table Peaks1 (position, value, height, prominence, FWHM, width ends) and marks the peaks on the graph; one undo step.",
        sc(CMD_ALT, Key::E), None, Ready
        => needs(N_BOOKS), ctx_sub(P_PLOT, 1, "Peaks");
    PeaksIntegrate, "peaks.integrate", &[s(Analysis, 3, "Peaks")], Blank, "Integrate peaks…",
        "Find the peaks of the selected column or curve after an optional baseline and integrate each one (trapezoid rule) between its valleys or the ends of its width, in a pane beside the document with a live preview. Writes an area table PeakArea1 (area, limits, centroid, height, FWHM, area fraction); one undo step.",
        None, None, Ready
        => needs(N_BOOKS), ctx_sub(P_PLOT, 1, "Peaks");
    PeaksFit, "peaks.fit", &[s(Analysis, 3, "Peaks")], Blank, "Multi-peak fit…",
        "Fit all found peaks of the selected column or curve together as Gauss, Lorentz, Voigt or pseudo-Voigt peaks (start values from the peak finder) with an optional constant or linear background, after an optional baseline, in a pane beside the document whose preview shows the fitted total. Writes a report PeakFit1 (centre, height, area, FWHM ± standard errors, R²) and the curves PeakFitCurve1, and draws the total and the components on the graph; one undo step.",
        None, None, Ready
        => needs(N_BOOKS), ctx_sub(P_PLOT, 1, "Peaks");

    XrdPeakTable, "xrd.peak_table", &[s(Analysis, 3, "Diffraction")], Blank, "XRD peak table…",
        "Peak table of the selected diffraction scan (2θ), in a pane beside the document: Kα2 stripped first (optional), each peak fitted with a pseudo-Voigt and a linear background (or read from the data), found automatically or in given 2θ windows. Writes XrdPeaks1 with one row per scan and peak: 2θ, FWHM, integral breadth, area, height, η, d (wavelength from the file's metadata, an anode or a number) and the nearest reference line; one undo step.",
        None, None, Ready
        => needs(N_BOOKS), ctx_sub(P_PLOT, 1, "Diffraction");
    XrdStripKa2, "xrd.strip_ka2", &[s(Analysis, 3, "Diffraction")], Blank, "Strip Kα2…",
        "Remove the Kα2 component of the selected diffraction scan (Rachinger, wavelengths and ratio from the metadata or the options) and insert the Kα1 scan as a column after it; one undo step.",
        None, None, Ready
        => needs(N_BOOKS), ctx_sub(P_PLOT, 1, "Diffraction");
    XrdSizeStrain, "xrd.size_strain", &[s(Analysis, 3, "Diffraction")], Blank, "Crystallite size and strain…",
        "From the selected XRD peak table: Scherrer crystallite size per peak (shape factor K, FWHM or integral breadth, instrument correction by Caglioti U, V, W or a standard's peak table) and, with two or more orders, Williamson–Hall and size–strain plot results (size, strain, R², standard errors) with the Williamson–Hall points to plot. Writes XrdSizeStrain1; one undo step.",
        None, None, Ready
        => needs(N_BOOK);
    XrdLattice, "xrd.lattice", &[s(Analysis, 3, "Diffraction")], Blank, "Lattice parameters…",
        "From the selected XRD peak table and the (hkl) of its peaks ((000l) series of a symmetric scan, a list or columns h, k, l): the lattice parameters c and a of a hexagonal crystal and their strain against AlN, GaN or custom reference values. Writes XrdLattice1; one undo step.",
        None, None, Ready
        => needs(N_BOOK);
    XrdRocking, "xrd.rocking", &[s(Analysis, 3, "Diffraction")], Blank, "Rocking curve…",
        "Fit the selected rocking curve (ω scan) with a pseudo-Voigt peak: FWHM in degrees and arcseconds, centre, tilt Δω = ω − 2θ/2 (2θ from the options or the scan's metadata) and the screw or edge dislocation density (Burgers vector of AlN, GaN or custom). Writes XrdRocking1; one undo step.",
        None, None, Ready
        => needs(N_BOOKS), ctx_sub(P_PLOT, 1, "Diffraction");
    XrdReferenceLines, "xrd.reference_lines", &[s(Analysis, 3, "Diffraction")], Blank, "Reference lines…",
        "Read a line list or calculate a powder pattern from a CIF structure (file or pasted text) at the wavelength of the selected scan. Write XrdReference1 and draw the lines as sticks on the graph in one undo step.",
        None, None, Ready
        => needs(N_BOOKS), ctx_sub(P_PLOT, 1, "Diffraction");
    XrdSeries, "xrd.series", &[s(Analysis, 3, "Diffraction")], Blank, "Sample series table…",
        "Collect the diffraction results (peak tables, lattice, size–strain and rocking results) of several samples into one table XrdSeries1 with one row per sample, the sample variable taken from a metadata key or the number in the sheet name (e.g. 2 µm): c, strain, Scherrer size, 2θ FWHM, rocking FWHM, tilt and area; one undo step.",
        None, None, Ready
        => needs(N_BOOK);
    XrdPoleCorrect, "xrd.pole_correct", &[s(Analysis, 3, "Diffraction")], Blank, "Correct pole figure…",
        "Subtract off-peak background, correct defocusing and average symmetry-equivalent azimuths. Write a corrected intensity column and optionally draw its polar map.",
        None, None, Ready
        => needs(N_BOOKS), ctx_sub(P_PLOT, 1, "Diffraction");
    XrdDAxis, "xrd.d_axis", &[s(Analysis, 3, "Diffraction")], Blank, "Add d-spacing top axis",
        "Show the top axis of the selected layer with tick labels in d-spacing (Å) computed from the 2θ bottom axis with the wavelength of the plotted scan's metadata (else Cu Kα1); the ticks fall on round d values and follow zoom and pan. The axis's Show as can also be set to q (Å⁻¹). One undo step.",
        None, None, Ready
        => needs(N_GRAPH);

    Help, "help.contents", &[m(Menu::Help, 0)], Help, "Help",
        "Open the help page: all commands, shortcuts, plot parts and properties, and what is new.",
        sc(NONE, Key::F1), None, Ready
        => frequent();
    Guide, "help.guide", &[m(Menu::Help, 0)], Blank, "Analysis guide",
        "Open the analysis guide in the help tab: every analysis tool with an explanation, an example dataset, figures and the computed results. Open example loads the dataset and graphs into the project and runs the tool (one undo step).",
        sc(Modifiers::SHIFT, Key::F1), None, Ready;
    SaveGuidePdf, "help.save_guide_pdf", &[m(Menu::Help, 0)], Blank, "Save guide as PDF…",
        "Save the whole analysis guide as a PDF document (A4, table of contents, vector figures).",
        None, None, Ready;
    KeyboardShortcuts, "help.shortcuts", &[m(Menu::Help, 0)], Blank, "Keyboard shortcuts",
        "Open the help page at the list of keyboard shortcuts.",
        sc(CMD, Key::Slash), None, Ready;
    AiAccess, "help.ai_access", &[m(Menu::Help, 1)], Ai, "AI access (MCP)…",
        "Let AI assistants such as Claude operate Novaplot via the Model Context Protocol: shows status and setup.",
        None, None, Ready;
    ReportIssue, "help.report", &[m(Menu::Help, 2)], Blank, "Report a bug / request a feature…",
        "Send a bug report, feature request or question as a public GitHub issue. Novaplot saves a local bundle and publishes the title, description and environment summary. Screenshot and project stay on this computer. Offline reports are sent at the next start.",
        None, None, Ready;
    CheckUpdates, "help.check_updates", &[m(Menu::Help, 2)], Blank, "Check for updates",
        "Check for a newer Novaplot release and read its release notes. Installed builds can download the verified update and restart. Choose how startup checks work in Preferences › Updates.",
        None, None, Ready;
    About, "help.about", &[m(Menu::Help, 2)], Blank, "About Novaplot",
        "Show the version of Novaplot and its licence (MIT or Apache-2.0), and whether a newer version is available.",
        None, None, Ready;
}

impl Cmd {
    /// The drawing tool a tool command switches to.
    pub fn tool(self) -> Option<crate::annotate::Tool> {
        use crate::annotate::Tool;
        Some(match self {
            Cmd::ToolSelect => Tool::Select,
            Cmd::ToolText => Tool::Text,
            Cmd::ToolArrow => Tool::Arrow,
            Cmd::ToolLine => Tool::Line,
            Cmd::ToolRectangle => Tool::Rectangle,
            Cmd::ToolEllipse => Tool::Ellipse,
            Cmd::ToolBracket => Tool::Bracket,
            Cmd::ToolDimension => Tool::Dimension,
            Cmd::ToolZoom => Tool::Zoom,
            Cmd::ToolPan => Tool::Select,
            _ => return None,
        })
    }

    /// What a plain drag in the plot area does after this tool command (the remembered
    /// choice of the Pan, Zoom and Select tools).
    pub fn plain_drag(self) -> Option<novaplot_session::prefs::PlainDrag> {
        use novaplot_session::prefs::PlainDrag;
        Some(match self {
            Cmd::ToolSelect => PlainDrag::Select,
            Cmd::ToolZoom => PlainDrag::Zoom,
            Cmd::ToolPan => PlainDrag::Pan,
            _ => return None,
        })
    }
}

/// The spec of a command.
pub fn spec(cmd: Cmd) -> &'static CommandSpec {
    COMMANDS
        .iter()
        .find(|c| c.cmd == cmd)
        .expect("every command is registered")
}

/// Shortcut as text, platform-neutral (`Ctrl/⌘+Shift+S`). Used for the help page.
pub fn shortcut_text(sc: &KeyboardShortcut) -> String {
    let m = sc.modifiers;
    let mut parts = Vec::new();
    if m.command || m.mac_cmd {
        parts.push("Ctrl/⌘".to_owned());
    }
    if m.ctrl && !m.command {
        parts.push("Ctrl".to_owned());
    }
    if m.alt {
        parts.push("Alt/Option".to_owned());
    }
    if m.shift {
        parts.push("Shift".to_owned());
    }
    parts.push(sc.logical_key.symbol_or_name().to_owned());
    parts.join("+")
}

/// All shortcuts of a command, platform-neutral, joined with " or ".
pub fn shortcuts_text(spec: &CommandSpec) -> String {
    [spec.shortcut, spec.alt_shortcut]
        .iter()
        .flatten()
        .map(shortcut_text)
        .collect::<Vec<_>>()
        .join(" or ")
}

/// Shortcuts the user changed: command id → shortcut text ([`shortcut_text`]); an empty text
/// removes the command's shortcut (`Preferences::shortcuts`).
pub type ShortcutOverrides = std::collections::BTreeMap<String, String>;

/// Reads a shortcut written by [`shortcut_text`] (`Ctrl/⌘+Shift+S`, `Alt/Option+F1`, `Ctrl/⌘++`).
pub fn parse_shortcut(text: &str) -> Option<KeyboardShortcut> {
    let text = text.trim();
    let (mods, key) = match text.strip_suffix("++") {
        Some(rest) => (rest, "+"),
        None => text.rsplit_once('+').unwrap_or(("", text)),
    };
    let mut m = Modifiers::NONE;
    for part in mods.split('+').filter(|p| !p.is_empty()) {
        match part {
            "Ctrl/⌘" | "Cmd" | "⌘" => m.command = true,
            "Ctrl" => m.ctrl = true,
            "Alt/Option" | "Alt" | "Option" => m.alt = true,
            "Shift" => m.shift = true,
            _ => return None,
        }
    }
    Some(KeyboardShortcut::new(m, Key::from_name(key)?))
}

/// The shortcuts of `spec` with the user's `overrides` applied: a changed shortcut replaces
/// both built-in ones.
pub fn shortcuts_with(spec: &CommandSpec, overrides: &ShortcutOverrides) -> Vec<KeyboardShortcut> {
    match overrides.get(spec.id) {
        Some(text) if text.trim().is_empty() => Vec::new(),
        Some(text) if parse_shortcut(text).is_some() => parse_shortcut(text).into_iter().collect(),
        _ => [spec.shortcut, spec.alt_shortcut]
            .into_iter()
            .flatten()
            .collect(),
    }
}

fn overrides_id() -> egui::Id {
    egui::Id::new("novaplot_shortcut_overrides")
}

/// Makes the user's shortcut overrides the ones menus, tooltips and key handling of the
/// window behind `ctx` use.
pub fn set_overrides(ctx: &egui::Context, overrides: &ShortcutOverrides) {
    ctx.data_mut(|d| d.insert_temp(overrides_id(), std::sync::Arc::new(overrides.clone())));
}

/// The shortcut overrides of the window behind `ctx` ([`set_overrides`]).
pub fn overrides(ctx: &egui::Context) -> std::sync::Arc<ShortcutOverrides> {
    ctx.data(|d| d.get_temp(overrides_id())).unwrap_or_default()
}

/// The shortcuts of `spec` in the window behind `ctx`, overrides applied.
pub fn shortcuts_in(ctx: &egui::Context, spec: &CommandSpec) -> Vec<KeyboardShortcut> {
    shortcuts_with(spec, &overrides(ctx))
}

/// The command other than `spec` that already has `shortcut` where `spec` runs too (their
/// scopes overlap), with `overrides` applied. Such a shortcut cannot be given to `spec`.
pub fn shortcut_conflict(
    spec: &CommandSpec,
    shortcut: &KeyboardShortcut,
    overrides: &ShortcutOverrides,
) -> Option<&'static CommandSpec> {
    COMMANDS.iter().find(|o| {
        o.cmd != spec.cmd
            && o.scope.overlaps(spec.scope)
            && shortcuts_with(o, overrides).contains(shortcut)
    })
}

/// [`runs_on_shortcut`] with the user's `overrides` applied.
pub fn runs_on_shortcut_with(
    spec: &CommandSpec,
    shortcut: &KeyboardShortcut,
    front: FrontKind,
    overrides: &ShortcutOverrides,
) -> bool {
    spec.scope.contains(front)
        || !COMMANDS.iter().any(|o| {
            o.cmd != spec.cmd
                && o.scope.contains(front)
                && shortcuts_with(o, overrides).contains(shortcut)
        })
}

#[cfg(test)]
mod tests;
