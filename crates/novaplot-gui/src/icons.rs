//! The icon set: Phosphor (regular weight, MIT), bundled as a font by `egui-phosphor`, so an
//! icon is a character that can stand in any label. All icons of the interface are named
//! here or in [`crate::commands::Icon`]; views use these names and no glyphs of their own, so
//! every picture has one stroke weight and can be exchanged in one place.

use egui_phosphor::regular as ph;

/// Icon of a command (`crate::commands::Icon`). The picture behind each id is defined in one
/// place ([`Icon::glyph`]), so the icon set can change without touching the commands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[allow(missing_docs)]
pub enum Icon {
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
    /// No icon.
    Blank,
    New,
    Open,
    Save,
    Import,
    Export,
    ExportSheet,
    Undo,
    Redo,
    /// Return to the previous place in the window.
    Back,
    /// Revisit the next place in the window.
    Forward,
    Delete,
    Search,
    Theme,
    Reader,
    Cursors,
    Formula,
    Graph,
    Workbook,
    Note,
    Text,
    Grid,
    Rescale,
    Select,
    TextTool,
    Arrow,
    Line,
    Rectangle,
    Ellipse,
    Dimension,
    Zoom,
    Pan,
    Help,
    Ai,
    Bracket,
    Fit,
    PlotSetup,
    AddPlot,
    Copy,
    Present,
    Settings,
    PlotLine,
    PlotScatter,
    PlotLineSymbol,
    PlotColumn,
    PlotArea,
    Statistics,
    FitPage,
    /// Minimise a frame of the workspace (title bar button).
    Minimize,
    /// Maximise a frame of the workspace (title bar button).
    Maximize,
    /// Restore a maximised frame (title bar button).
    Restore,
    /// Close a window.
    CloseWindow,
    /// Cascade the frames of the workspace.
    Cascade,
    /// Tile the frames of the workspace.
    Tile,
    /// Show all frames of the workspace.
    ZoomAll,
    /// A linked copy of a document in another folder.
    Link,
    /// A new native window of the project.
    NewWindow,
    /// A new folder of the project.
    NewFolder,
}

impl Icon {
    /// The character of the icon font drawn for the icon (empty for [`Icon::Blank`]).
    pub fn glyph(self) -> &'static str {
        match self {
            Icon::Blank => "",
            Icon::NoteBold => ph::TEXT_B,
            Icon::NoteItalic => ph::TEXT_ITALIC,
            Icon::NoteStrike => ph::TEXT_STRIKETHROUGH,
            Icon::NoteCode => ph::CODE,
            Icon::NoteH1 => ph::TEXT_H_ONE,
            Icon::NoteH2 => ph::TEXT_H_TWO,
            Icon::NoteH3 => ph::TEXT_H_THREE,
            Icon::NoteParagraph => ph::PARAGRAPH,
            Icon::NoteBullets => ph::LIST_BULLETS,
            Icon::NoteNumbers => ph::LIST_NUMBERS,
            Icon::NoteChecklist => ph::LIST_CHECKS,
            Icon::NoteQuote => ph::QUOTES,
            Icon::NoteFence => ph::CODE_BLOCK,
            Icon::NoteRule => ph::MINUS,
            Icon::NoteMath => ph::PI,
            Icon::NoteDisplay => ph::MATH_OPERATIONS,
            Icon::NoteLink => ph::LINK_SIMPLE,
            Icon::NoteColor => ph::PALETTE,
            Icon::NoteSmaller => ph::TEXT_SUBSCRIPT,
            Icon::NoteLarger => ph::TEXT_SUPERSCRIPT,
            Icon::NoteSize => ph::TEXT_A_UNDERLINE,
            Icon::NoteHighlight => ph::HIGHLIGHTER,
            Icon::NoteClear => ph::ERASER,
            Icon::NoteLeft => ph::TEXT_ALIGN_LEFT,
            Icon::NoteCenter => ph::TEXT_ALIGN_CENTER,
            Icon::NoteRight => ph::TEXT_ALIGN_RIGHT,
            Icon::New => ph::FILE_PLUS,
            Icon::Open => ph::FOLDER_OPEN,
            Icon::Save => ph::FLOPPY_DISK,
            Icon::Import => ph::ARROW_SQUARE_IN,
            Icon::Export => ph::FILE_IMAGE,
            Icon::ExportSheet => ph::ARROW_SQUARE_OUT,
            Icon::Undo => ph::ARROW_U_UP_LEFT,
            Icon::Back => IC_PREVIOUS,
            Icon::Forward => IC_NEXT,
            Icon::Redo => ph::ARROW_U_UP_RIGHT,
            Icon::Delete => ph::TRASH,
            Icon::Search => ph::MAGNIFYING_GLASS,
            Icon::Theme => ph::MOON,
            Icon::Reader => ph::CROSSHAIR,
            Icon::Cursors => ph::COLUMNS,
            Icon::Formula => ph::FUNCTION,
            Icon::Graph => ph::CHART_LINE,
            Icon::Workbook => ph::TABLE,
            Icon::Note => IC_NOTE,
            Icon::Text => ph::TEXT_T,
            Icon::Grid => ph::GRID_FOUR,
            Icon::Rescale => ph::ARROWS_OUT,
            Icon::Select => ph::CURSOR,
            Icon::TextTool => ph::TEXT_AA,
            Icon::Arrow => ph::ARROW_UP_RIGHT,
            Icon::Line => ph::LINE_SEGMENT,
            Icon::Rectangle => ph::RECTANGLE,
            Icon::Ellipse => ph::CIRCLE,
            Icon::Dimension => ph::RULER,
            Icon::Bracket => ph::BRACKETS_SQUARE,
            Icon::Zoom => ph::MAGNIFYING_GLASS_PLUS,
            Icon::Pan => ph::HAND,
            Icon::Help => ph::QUESTION,
            Icon::Ai => ph::ROBOT,
            Icon::Fit => ph::BEZIER_CURVE,
            Icon::PlotSetup => ph::SLIDERS_HORIZONTAL,
            Icon::AddPlot => ph::PLUS_SQUARE,
            Icon::Copy => ph::COPY,
            Icon::Present => ph::PRESENTATION_CHART,
            Icon::Settings => ph::GEAR,
            Icon::PlotLine => ph::WAVE_SINE,
            Icon::PlotScatter => ph::CHART_SCATTER,
            Icon::PlotLineSymbol => ph::GRAPH,
            Icon::PlotColumn => ph::CHART_BAR,
            Icon::PlotArea => ph::MOUNTAINS,
            Icon::Statistics => ph::SIGMA,
            Icon::FitPage => ph::CORNERS_OUT,
            Icon::Minimize => ph::MINUS,
            Icon::Maximize => ph::CORNERS_OUT,
            Icon::Restore => ph::CORNERS_IN,
            Icon::CloseWindow => ph::X,
            Icon::Cascade => ph::STACK,
            Icon::Tile => ph::SQUARES_FOUR,
            Icon::ZoomAll => ph::FRAME_CORNERS,
            Icon::Link => IC_LINK,
            Icon::NewWindow => IC_WINDOW,
            Icon::NewFolder => ph::FOLDER_PLUS,
        }
    }
}

/// Phosphor symbol for a plot kind in the graph and project trees.
pub fn plot_icon(kind: novaplot_plot::PlotKind) -> &'static str {
    use novaplot_plot::PlotKind as K;
    match kind {
        K::Line => Icon::PlotLine.glyph(),
        K::Scatter => Icon::PlotScatter.glyph(),
        K::LineSymbol => Icon::PlotLineSymbol.glyph(),
        K::Column => Icon::PlotColumn.glyph(),
        K::Area => Icon::PlotArea.glyph(),
        K::Dot => ph::DOT_OUTLINE,
        K::Lollipop => ph::DOTS_THREE_VERTICAL,
        K::Histogram => ph::CHART_BAR,
        K::Box => ph::SLIDERS,
        K::Violin => ph::WAVE_SINE,
        K::Ridgeline => ph::WAVES,
        K::Strip => ph::DOTS_NINE,
        K::Qq => ph::TREND_UP,
        K::Ecdf => ph::CHART_LINE_UP,
        K::Histogram2D => ph::GRID_NINE,
        K::Hexbin => ph::HEXAGON,
        K::Heatmap => ph::GRID_FOUR,
        K::Contour => ph::WAVES,
        K::Radar => ph::POLYGON,
        K::Parallel => ph::COLUMNS,
        K::Pie => ph::CHART_PIE,
        K::Donut => ph::CHART_DONUT,
        K::WindRose => ph::CHART_POLAR,
        K::Ohlc => ph::SLIDERS,
        K::Candlestick => ph::SLIDERS_HORIZONTAL,
        K::Image => ph::IMAGE,
        K::Vector => ph::ARROWS_OUT_CARDINAL,
        K::Streamline => ph::WIND,
        K::Surface => ph::PERSPECTIVE,
        K::Wireframe => ph::CUBE_TRANSPARENT,
        K::Scatter3D => ph::CUBE_FOCUS,
        K::Bars3D => ph::CUBE,
        K::Pareto => ph::CHART_BAR_HORIZONTAL,
        K::BlandAltman => ph::CHART_SCATTER,
        K::Forest => ph::ALIGN_CENTER_VERTICAL,
        K::Raincloud => ph::CLOUD_RAIN,
        K::Kde2D => ph::CIRCLES_THREE,
        K::PolarMap => ph::TARGET,
    }
}

/// Icon of an inspectable graph part in the object tree.
pub(crate) fn object_icon(kind: &str) -> &'static str {
    match kind {
        "Graph" => IC_GRAPH,
        "Layer" => IC_LAYER,
        "Page" => IC_DOCUMENT,
        "Legend" => ph::LIST_BULLETS,
        "Colour bar" | "Modifiers" | "Fill" => ph::PALETTE,
        "Annotation" => ph::CHAT_TEXT,
        "Point" | "Symbol" => ph::CROSSHAIR,
        "Line" | "Reference line" => ph::LINE_SEGMENT,
        "Text" | "Font" | "Axis title" | "Annotation text" => ph::TEXT_T,
        "Grid" | "Polar axes" => ph::GRID_FOUR,
        k if k.contains("axis") || k.contains("Axis") || k == "Axes" => ph::COMPASS,
        _ => IC_SETTINGS,
    }
}

/// Where a result came from ("Result of …" in the inspector), and the badge of a graph that
/// uses data from another folder.
pub const IC_PROVENANCE: &str = ph::FLOW_ARROW;

/// The project, the root of the project explorer.
pub const IC_PROJECT: &str = ph::BRIEFCASE;
/// The folder whose canvas is shown (project explorer).
pub const IC_FOLDER_OPEN: &str = ph::FOLDER_OPEN;
/// One sheet (table) of a workbook (project explorer).
pub const IC_SHEET: &str = ph::GRID_FOUR;
/// A layer (coordinate frame) of a graph (project explorer).
pub const IC_LAYER: &str = ph::STACK;

/// A graph (tabs, project panel).
pub const IC_GRAPH: &str = ph::CHART_LINE;
/// A workbook or sheet: a table grid, everywhere one is meant.
pub const IC_WORKBOOK: &str = ph::TABLE;
/// A note (frames, project explorer, File › New).
pub const IC_NOTE: &str = ph::NOTE;
/// A project folder (project explorer).
pub const IC_FOLDER: &str = ph::FOLDER;
/// A linked copy (a document shown in a folder other than its home).
pub const IC_LINK: &str = ph::LINK;
/// A column of a sheet.
pub const IC_COLUMN: &str = ph::TEXT_COLUMNS;
/// Search and filter fields.
pub const IC_SEARCH: &str = ph::MAGNIFYING_GLASS;
/// A part that is shown (click hides it).
pub const IC_EYE: &str = ph::EYE;
/// A part that is hidden (click shows it).
pub const IC_EYE_OFF: &str = ph::EYE_SLASH;
/// Presentation view.
pub const IC_PRESENT: &str = ph::PRESENTATION_CHART;
/// The preferences.
pub const IC_SETTINGS: &str = ph::GEAR;
/// The help.
pub const IC_HELP: &str = ph::QUESTION;
/// The start screen.
pub const IC_START: &str = ph::HOUSE;
/// A native window of the project (Window menu, its list of windows).
pub const IC_WINDOW: &str = ph::APP_WINDOW;
/// The fit workbench.
pub const IC_FIT: &str = ph::BEZIER_CURVE;
/// A document to save (PDF of the guide).
pub const IC_DOCUMENT: &str = ph::FILE_TEXT;
/// A menu entry that is switched on.
pub const IC_CHECKED: &str = ph::CHECK_SQUARE;
/// A menu entry that is switched off.
pub const IC_UNCHECKED: &str = ph::SQUARE;
/// AI access is on.
pub const IC_AI_ON: &str = ph::PLUGS_CONNECTED;
/// AI access is off.
pub const IC_AI_OFF: &str = ph::PLUGS;
/// Notice: information.
pub const IC_INFO: &str = ph::INFO;
/// Notice: success.
pub const IC_SUCCESS: &str = ph::CHECK_CIRCLE;
/// Notice: warning.
pub const IC_WARNING: &str = ph::WARNING;
/// Notice: error.
pub const IC_ERROR: &str = ph::X_CIRCLE;
/// A newer version of Novaplot is available (version label at the top right).
pub const IC_UPDATE: &str = ph::ARROW_CIRCLE_UP;

/// The arrow of a drop-down button (opens its list).
pub const IC_DROPDOWN: &str = ph::CARET_DOWN;
/// Step to the previous item (the previous focused panel of a graph).
pub const IC_PREVIOUS: &str = ph::CARET_LEFT;
/// Step to the next item (the next focused panel of a graph).
pub const IC_NEXT: &str = ph::CARET_RIGHT;
/// More choices than a list shows (opens a dialog with all of them).
pub const IC_MORE: &str = ph::DOTS_THREE;

/// A table sorted by this column, ascending.
pub const IC_SORT_UP: &str = ph::SORT_ASCENDING;
/// A table sorted by this column, descending.
pub const IC_SORT_DOWN: &str = ph::SORT_DESCENDING;
/// A column the table can be sorted by (not sorted by it now).
pub const IC_SORT_NONE: &str = ph::ARROWS_DOWN_UP;
/// The row filter of a column (header button; highlighted when the column has a filter).
pub const IC_FILTER: &str = ph::FUNNEL;
/// Remove all row filters of a sheet.
pub const IC_FILTER_CLEAR: &str = ph::FUNNEL_X;
/// The best entry of a comparison (e.g. the smallest AIC).
pub const IC_BEST: &str = ph::STAR;
/// Duplicate an entry to vary it.
pub const IC_DUPLICATE: &str = ph::COPY_SIMPLE;
/// Drag handle of the mini toolbar.
pub const IC_GRIP: &str = ph::DOTS_SIX_VERTICAL;
/// Bold text (mini toolbar).
pub const IC_BOLD: &str = ph::TEXT_B;
/// Italic text (mini toolbar).
pub const IC_ITALIC: &str = ph::TEXT_ITALIC;
/// Subscript markup (mini toolbar).
pub const IC_SUBSCRIPT: &str = ph::TEXT_SUBSCRIPT;
/// Superscript markup (mini toolbar).
pub const IC_SUPERSCRIPT: &str = ph::TEXT_SUPERSCRIPT;
/// The frame of a layer: its top and right axes (mini toolbar).
pub const IC_FRAME: &str = ph::BOUNDING_BOX;

/// Size of an icon on a toolbar button, in points.
pub const TOOLBAR_SIZE: f32 = 18.0;

/// Adds the icon font to `ctx` (once per context), behind the text font, so icons can be
/// mixed into labels.
pub fn install(ctx: &egui::Context) {
    let id = egui::Id::new("novaplot_icons_installed");
    if ctx.data(|d| d.get_temp::<bool>(id)).unwrap_or(false) {
        return;
    }
    let mut fonts = egui::FontDefinitions::default();
    egui_phosphor::add_to_fonts(&mut fonts, egui_phosphor::Variant::Regular);
    ctx.set_fonts(fonts);
    ctx.data_mut(|d| d.insert_temp(id, true));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::COMMANDS;

    /// Every icon is a glyph of the fonts the window uses, and no two commands on a toolbar
    /// share a picture.
    #[test]
    fn every_icon_is_in_the_font() {
        let ctx = egui::Context::default();
        install(&ctx);
        install(&ctx);
        let mut out = ctx.run_ui(Default::default(), |_| {});
        out.textures_delta.clear();
        let has = |g: &str| ctx.fonts_mut(|f| f.has_glyphs(&egui::FontId::proportional(16.0), g));
        for g in [
            IC_GRAPH,
            IC_WORKBOOK,
            IC_NOTE,
            IC_FOLDER,
            IC_PROJECT,
            IC_FOLDER_OPEN,
            IC_SHEET,
            IC_LAYER,
            IC_PROVENANCE,
            IC_LINK,
            IC_COLUMN,
            IC_SEARCH,
            IC_EYE,
            IC_EYE_OFF,
            IC_PRESENT,
            IC_SETTINGS,
            IC_HELP,
            IC_DOCUMENT,
            IC_CHECKED,
            IC_UNCHECKED,
            IC_AI_ON,
            IC_AI_OFF,
            IC_INFO,
            IC_SUCCESS,
            IC_WARNING,
            IC_ERROR,
            IC_UPDATE,
            IC_DROPDOWN,
            IC_MORE,
            IC_SORT_UP,
            IC_SORT_DOWN,
            IC_SORT_NONE,
            IC_FILTER,
            IC_FILTER_CLEAR,
            IC_BOLD,
            IC_ITALIC,
            IC_SUBSCRIPT,
            IC_SUPERSCRIPT,
            IC_FRAME,
        ] {
            assert!(has(g), "{g:?}");
        }
        let mut on_bar = std::collections::HashMap::new();
        for c in COMMANDS.iter() {
            let g = c.icon.glyph();
            assert!(has(g), "{}: {g:?}", c.id);
            if c.toolbar != crate::commands::Toolbar::No {
                assert!(!g.is_empty(), "{}", c.id);
                if let Some(other) = on_bar.insert(g, c.id) {
                    panic!("{} and {other} share an icon", c.id);
                }
            }
        }
    }
}
