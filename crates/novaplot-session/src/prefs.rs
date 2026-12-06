//! Preferences: the user's settings, kept across sessions in `settings.json` of Novaplot's data
//! folder (`~/.novaplot`).
//!
//! [`Preferences`] is the typed content. The settings a user chooses are properties
//! ([`Inspect`](novaplot_core::props::Inspect)), so the preferences page, its search, tooltips,
//! the help page and AI clients (MCP) all come from the one description here: a new setting is
//! one field and one line in `inspectable!`. Next to them are areas other code fills:
//! recent files, the options last used per operation, import options per file extension or
//! folder, and the window layout.
//!
//! [`PrefsStore`] reads and writes the file:
//!
//! - Keys this build does not know are kept, so an older Novaplot never deletes the settings of
//!   a newer one.
//! - A save changes only the keys that were changed here since the file was read, so two
//!   running windows (or the `--mcp-attach` bridge) do not overwrite each other's settings.
//! - The file is written to a temporary file and renamed, so it is never half-written.
//! - A file that cannot be read is moved aside (`settings.broken.json`) instead of being
//!   overwritten.
//! - Files written before this store existed (format 0: `settings.json` with `auto_register`
//!   only, and `recent.json`) are read once and migrated.

mod highlight;
pub use highlight::{HighlightColor, PlotLinks, Relatives};

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use novaplot_core::Color;
use novaplot_core::props::{ObjectPath, Value};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value as Json};
use unicode_normalization::UnicodeNormalization;

/// Format version of `settings.json` written by this build.
pub const PREFS_VERSION: u32 = 2;

/// Number of entries in the recent files list.
pub const RECENT_MAX: usize = 10;

/// How long after a change the file is written (several changes in a row are one write).
const SAVE_DELAY: Duration = Duration::from_millis(800);

const FILE: &str = "settings.json";
const OLD_RECENT: &str = "recent.json";

/// A comparison key for a path from this machine or from another OS. Keep the original
/// spelling separately for filesystem access.
fn path_key(path: &Path) -> PathBuf {
    let Some(s) = path.to_str() else {
        return path.to_owned();
    };
    let drive = s.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
        && s.as_bytes().get(1) == Some(&b':');
    let windows =
        cfg!(windows) || drive || s.starts_with("\\\\") || (s.contains('\\') && !s.contains('/'));
    let mut key: String = s.nfc().collect();
    if windows {
        key = key.replace('\\', "/");
        if drive {
            key[..1].make_ascii_lowercase();
        }
    }
    let key = PathBuf::from(key);
    if windows || key.is_absolute() {
        key
    } else {
        std::env::current_dir().map_or_else(|_| key.clone(), |dir| dir.join(&key))
    }
}

fn project_matches(old: &Path, old_id: Option<&str>, path: &Path, id: Option<&str>) -> bool {
    match (old_id, id) {
        (Some(old_id), Some(id)) => old_id == id,
        _ => same_path(old, path),
    }
}

pub(crate) fn same_path(old: &Path, path: &Path) -> bool {
    old == path || path_key(old) == path_key(path)
}

/// Light or dark interface.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeChoice {
    /// As the operating system.
    #[default]
    System,
    /// Light.
    Light,
    /// Dark.
    Dark,
}

novaplot_core::choice_enum!(ThemeChoice {
    System => ("system", "As the system"),
    Light => ("light", "Light"),
    Dark => ("dark", "Dark"),
});

/// The accent colour of the interface: selection, focus, the main button and the active tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AccentChoice {
    /// Blue (the default).
    #[default]
    Blue,
    /// Teal.
    Teal,
    /// Violet.
    Violet,
    /// Amber.
    Amber,
    /// Graphite: no colour in the interface.
    Graphite,
}

novaplot_core::choice_enum!(AccentChoice {
    Blue => ("blue", "Blue"),
    Teal => ("teal", "Teal"),
    Violet => ("violet", "Violet"),
    Amber => ("amber", "Amber"),
    Graphite => ("graphite", "Graphite (no colour)"),
});

/// How much room the controls of the interface take.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DensityChoice {
    /// 28 point controls.
    #[default]
    Comfortable,
    /// 24 point controls.
    Compact,
}

novaplot_core::choice_enum!(DensityChoice {
    Comfortable => ("comfortable", "Comfortable"),
    Compact => ("compact", "Compact"),
});

/// The background around the figure page on the canvas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SurroundChoice {
    /// The grey of the theme.
    #[default]
    Theme,
    /// Light grey.
    Light,
    /// Dark grey.
    Dark,
    /// White.
    White,
}

novaplot_core::choice_enum!(SurroundChoice {
    Theme => ("theme", "As the theme"),
    Light => ("light", "Light grey"),
    Dark => ("dark", "Dark grey"),
    White => ("white", "White"),
});

/// The smallest interface scale in percent ([`Preferences::ui_scale`]).
pub const UI_SCALE_MIN: i64 = 80;

/// The largest interface scale in percent ([`Preferences::ui_scale`]).
pub const UI_SCALE_MAX: i64 = 200;

/// The unit in which the inspector shows lengths, and in which a number typed without unit is
/// read. The model always stores points.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LengthUnit {
    /// Points (1/72 inch).
    #[default]
    Pt,
    /// Millimetres.
    Mm,
    /// Centimetres.
    Cm,
    /// Inches.
    In,
}

novaplot_core::choice_enum!(LengthUnit {
    Pt => ("pt", "Points (pt)"),
    Mm => ("mm", "Millimetres (mm)"),
    Cm => ("cm", "Centimetres (cm)"),
    In => ("in", "Inches (in)"),
});

impl LengthUnit {
    /// Points in one of this unit.
    pub const fn points(self) -> f64 {
        match self {
            LengthUnit::Pt => 1.0,
            LengthUnit::Mm => 72.0 / 25.4,
            LengthUnit::Cm => 72.0 / 2.54,
            LengthUnit::In => 72.0,
        }
    }

    /// The unit symbol (`"mm"`).
    pub const fn symbol(self) -> &'static str {
        match self {
            LengthUnit::Pt => "pt",
            LengthUnit::Mm => "mm",
            LengthUnit::Cm => "cm",
            LengthUnit::In => "in",
        }
    }
}

/// Reads a length typed by the user and returns it in points: `8 cm`, `3.5in`, `12 mm`,
/// `10 pt`, `2 pc` (pica, 12 pt), `1"`. A number without unit is in `default`. A decimal
/// comma is accepted (`3,5 mm`).
pub fn parse_length(text: &str, default: LengthUnit) -> Result<f64, String> {
    let t = text.trim();
    let split = t
        .char_indices()
        .rev()
        .take_while(|(_, c)| c.is_alphabetic() || *c == '"')
        .last()
        .map_or(t.len(), |(i, _)| i);
    let (num, unit) = (t[..split].trim(), t[split..].to_lowercase());
    let per = match unit.as_str() {
        "" => default.points(),
        "pt" | "pts" | "points" => 1.0,
        "pc" | "pica" => 12.0,
        "mm" => LengthUnit::Mm.points(),
        "cm" => LengthUnit::Cm.points(),
        "in" | "inch" | "inches" | "\"" => 72.0,
        _ => return Err(length_error(text)),
    };
    let num = if num.contains('.') {
        num.to_owned()
    } else {
        num.replace(',', ".")
    };
    match num.parse::<f64>() {
        Ok(x) if x.is_finite() => Ok(x * per),
        _ => Err(length_error(text)),
    }
}

fn length_error(text: &str) -> String {
    format!("'{text}' is not a length; type a number with pt, mm, cm, in or pc, e.g. 8 cm")
}

/// A length in points as text in `unit`, with at most 3 decimals (`"8 cm"`); reads back with
/// [`parse_length`].
pub fn format_length(points: f64, unit: LengthUnit) -> String {
    let v = (points / unit.points() * 1000.0).round() / 1000.0;
    format!("{} {}", v + 0.0, unit.symbol())
}

/// The graph format the export dialog starts with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ExportChoice {
    /// PDF (vector).
    #[default]
    Pdf,
    /// SVG (vector).
    Svg,
    /// EPS (vector).
    Eps,
    /// EMF (vector).
    Emf,
    /// PNG (image).
    Png,
}

novaplot_core::choice_enum!(ExportChoice {
    Pdf => ("pdf", "PDF (vector)"),
    Svg => ("svg", "SVG (vector)"),
    Eps => ("eps", "EPS (vector)"),
    Emf => ("emf", "EMF (vector)"),
    Png => ("png", "PNG (image)"),
});

impl ExportChoice {
    /// The file extension of the format (`"pdf"`).
    pub const fn extension(self) -> &'static str {
        match self {
            ExportChoice::Pdf => "pdf",
            ExportChoice::Svg => "svg",
            ExportChoice::Eps => "eps",
            ExportChoice::Emf => "emf",
            ExportChoice::Png => "png",
        }
    }
}

/// What a plain drag in the plot area of a graph does (the Pan, Zoom and Select tools).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PlainDrag {
    /// Pans the axes of the layer.
    #[default]
    Pan,
    /// Draws a zoom box.
    Zoom,
    /// Selects (box selection); the axes stay.
    Select,
}

novaplot_core::choice_enum!(PlainDrag {
    Pan => ("pan", "Pan"),
    Zoom => ("zoom", "Zoom box"),
    Select => ("select", "Select"),
});

/// Placement of the selected graph part's mini toolbar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MiniToolbarPlace {
    /// Choose a clear region of the view.
    #[default]
    Automatic,
    /// Reuse a position dragged into place for this kind of part.
    Remember,
    /// Reserve a strip above the graph.
    Docked,
    /// Hide the toolbar.
    Off,
}

novaplot_core::choice_enum!(MiniToolbarPlace {
    Automatic => ("automatic", "Automatic"),
    Remember => ("remember", "Remember where I put it"),
    Docked => ("docked", "Docked at top"),
    Off => ("off", "Off"),
});

/// Where a project opens while another one is open in the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OpenProjectIn {
    /// Ask each time (together with "Save changes?").
    #[default]
    Ask,
    /// Replace the open project (asking to save its changes first).
    ThisWindow,
    /// Start a new window for it; the open project stays.
    NewWindow,
}

novaplot_core::choice_enum!(OpenProjectIn {
    Ask => ("ask", "Ask"),
    ThisWindow => ("this_window", "In this window"),
    NewWindow => ("new_window", "In a new window"),
});

/// What Novaplot does when its daily startup check finds a newer release.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Updates {
    /// Show release notes and ask before downloading.
    #[default]
    Ask,
    /// Download and verify in the background, then ask when to restart.
    Automatic,
    /// Check only on request.
    Off,
}

novaplot_core::choice_enum!(Updates {
    Ask => ("ask", "Ask"),
    Automatic => ("automatic", "Automatic"),
    Off => ("off", "Off"),
});

/// How plot advice from the data ([`crate::infer::advise_plot`]) is used.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PlotAdviceMode {
    /// No advice: every plot is drawn as asked, Quick plot draws lines.
    Off,
    /// The advice is shown (chip in plot setup, hint after plotting); Quick plot uses the
    /// advised plot type and names the advised scales and layout without applying them.
    #[default]
    Suggest,
    /// Quick plot and a new graph of a whole workbook use the advised type, scales and layout.
    Apply,
}

novaplot_core::choice_enum!(PlotAdviceMode {
    Off => ("off", "Off"),
    Suggest => ("suggest", "Suggest"),
    Apply => ("apply", "Apply"),
});

/// Font size of the built-in graph style; [`Preferences::graph_font_size`] scales from it.
pub const BUILT_IN_FONT_SIZE: f64 = 10.0;

/// Number of colours kept in [`Preferences::recent_colors`].
pub const RECENT_COLORS_MAX: usize = 12;

fn yes() -> bool {
    true
}

/// Size of the main window (points) when nothing usable is remembered.
pub const DEFAULT_WINDOW_SIZE: [f32; 2] = [1400.0, 860.0];

/// The smallest size of the main window (points); a remembered smaller size is not used.
pub const MIN_WINDOW_SIZE: [f32; 2] = [800.0, 500.0];

/// The smallest remembered size of a secondary window (points); a smaller size is not used.
pub const MIN_SECONDARY_WINDOW_SIZE: [f32; 2] = [240.0, 180.0];

/// Maximum number of projects whose secondary windows are remembered in [`WindowLayout::projects`].
pub const PROJECTS_MAX: usize = 20;

/// A remembered window position farther from the origin than this (points) is taken for
/// garbage and not used.
pub const MAX_WINDOW_COORD: f32 = 100_000.0;

/// Size and visibility of a side or bottom panel of the window.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PanelLayout {
    /// Width (side panels) or height (bottom panels) in points.
    pub size: f32,
    /// The panel is shown.
    pub visible: bool,
}

/// One pane of the document area: its tabs, by document (`"graph:Graph1"`, `"book:Book1"`,
/// `"help"`, `"preferences"`), and the index of the tab in front.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PaneLayout {
    /// The tabs, left to right.
    pub tabs: Vec<String>,
    /// Index of the tab in front.
    pub active: usize,
}

/// Kind of a remembered secondary window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SavedWindowKind {
    /// The canvas of a project folder.
    Canvas,
    /// One workbook, graph or note filling the window.
    Document,
    /// A kind added by a newer Novaplot; written back unchanged.
    Other(String),
}

impl SavedWindowKind {
    fn as_str(&self) -> &str {
        match self {
            Self::Canvas => "canvas",
            Self::Document => "document",
            Self::Other(s) => s,
        }
    }
}

impl Serialize for SavedWindowKind {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for SavedWindowKind {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        Ok(match s.as_str() {
            "canvas" => Self::Canvas,
            "document" => Self::Document,
            _ => Self::Other(s),
        })
    }
}

fn lenient_opt<'de, T: serde::de::DeserializeOwned, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<Option<T>, D::Error> {
    let v = Json::deserialize(d)?;
    Ok(serde_json::from_value::<Option<T>>(v).unwrap_or(None))
}

fn lenient_bool<'de, D: serde::Deserializer<'de>>(d: D) -> Result<bool, D::Error> {
    let v = Json::deserialize(d)?;
    Ok(v.as_bool().unwrap_or(false))
}

fn lenient_u64<'de, D: serde::Deserializer<'de>>(d: D) -> Result<u64, D::Error> {
    let v = Json::deserialize(d)?;
    Ok(v.as_u64().unwrap_or(0))
}

fn is_zero(n: &u64) -> bool {
    *n == 0
}

fn lenient_windows<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<SavedWindow>, D::Error> {
    let Ok(items) = Vec::<Json>::deserialize(d) else {
        return Ok(Vec::new());
    };
    Ok(items
        .into_iter()
        .filter_map(|v| serde_json::from_value::<SavedWindow>(v).ok())
        .collect())
}

fn lenient_projects<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<BTreeMap<PathBuf, ProjectWindows>, D::Error> {
    let raw = Json::deserialize(d)?;
    let Json::Object(map) = raw else {
        return Ok(BTreeMap::new());
    };
    let mut out = BTreeMap::new();
    for (k, v) in map {
        if let Ok(pw) = serde_json::from_value::<ProjectWindows>(v) {
            out.insert(PathBuf::from(k), pw);
        }
    }
    Ok(out)
}

/// One remembered secondary window of a project (MW-5).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedWindow {
    /// Window kind (`"canvas"`, `"document"`, …).
    pub kind: SavedWindowKind,
    /// Folder path for a canvas window (`""` for the top level).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "lenient_opt"
    )]
    pub folder: Option<String>,
    /// Document id for a document window.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "lenient_opt"
    )]
    pub doc: Option<novaplot_core::DocId>,
    /// Outer position and inner size in points: `[x, y, width, height]`.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "lenient_opt"
    )]
    pub rect: Option<[f32; 4]>,
    /// Inner size in points when no outer position was reported (Wayland).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "lenient_opt"
    )]
    pub size: Option<[f32; 2]>,
    /// The window was full screen.
    #[serde(
        default,
        skip_serializing_if = "std::ops::Not::not",
        deserialize_with = "lenient_bool"
    )]
    pub fullscreen: bool,
    /// Keys this build does not know; written back unchanged.
    #[serde(flatten)]
    pub other: Map<String, Json>,
}

impl SavedWindow {
    /// The outer position to restore, if a usable one is remembered.
    pub fn start_position(&self) -> Option<[f32; 2]> {
        self.rect.map(|[x, y, _, _]| [x, y]).filter(|p| {
            p.iter()
                .all(|v| v.is_finite() && v.abs() <= MAX_WINDOW_COORD)
        })
    }

    /// The inner size to restore, if a usable one is remembered.
    pub fn start_size(&self) -> Option<[f32; 2]> {
        self.rect
            .map(|[_, _, w, h]| [w, h])
            .or(self.size)
            .filter(|[w, h]| {
                w.is_finite()
                    && h.is_finite()
                    && *w >= MIN_SECONDARY_WINDOW_SIZE[0]
                    && *h >= MIN_SECONDARY_WINDOW_SIZE[1]
            })
    }
}

/// Remembered secondary windows of one project file.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProjectWindows {
    /// The project's secondary windows, in open order.
    #[serde(
        skip_serializing_if = "Vec::is_empty",
        deserialize_with = "lenient_windows"
    )]
    pub windows: Vec<SavedWindow>,
    /// Monotonic update counter used to keep only the last [`PROJECTS_MAX`] projects.
    #[serde(skip_serializing_if = "is_zero", deserialize_with = "lenient_u64")]
    pub last_used: u64,
    /// Persistent project identity, when available.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    /// Keys this build does not know; written back unchanged.
    #[serde(flatten)]
    pub other: Map<String, Json>,
}

/// The window layout kept across sessions (the `window` area of the preferences). The window
/// fills it as the user changes the layout and applies it at start; keys it does not know are
/// kept.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WindowLayout {
    /// Inner size of the main window in points (not changed while maximized).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<[f32; 2]>,
    /// Position of the main window's outer top-left corner in points.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub position: Option<[f32; 2]>,
    /// The main window was maximized.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub maximized: bool,
    /// Panels by name (`"project"`, `"inspector"`, `"history"`, `"console"`).
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub panels: BTreeMap<String, PanelLayout>,
    /// Inspector section choices, shared by selections of each object kind.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub inspector_sections: BTreeMap<String, bool>,
    /// Top-left corner (points) of movable dialogs, by dialog id.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub dialogs: BTreeMap<String, [f32; 2]>,
    /// The project file whose tabs [`panes`](Self::panes) lists.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project: Option<PathBuf>,
    /// Persistent identity of the project whose tabs are remembered.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    /// The panes of the document area with their tabs, for [`project`](Self::project).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub panes: Vec<PaneLayout>,
    /// The tab in front (of the focused pane), as in [`PaneLayout::tabs`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub front: Option<String>,
    /// Secondary windows remembered per project file, bounded to the last [`PROJECTS_MAX`]
    /// projects.
    #[serde(
        skip_serializing_if = "BTreeMap::is_empty",
        deserialize_with = "lenient_projects"
    )]
    pub projects: BTreeMap<PathBuf, ProjectWindows>,
    /// Keys this build does not know; written back unchanged.
    #[serde(flatten)]
    pub other: Map<String, Json>,
}

impl WindowLayout {
    /// The size to open the window with: the remembered one if it is at least
    /// [`MIN_WINDOW_SIZE`], else [`DEFAULT_WINDOW_SIZE`].
    pub fn start_size(&self) -> [f32; 2] {
        match self.size {
            Some([w, h])
                if w.is_finite()
                    && h.is_finite()
                    && w >= MIN_WINDOW_SIZE[0]
                    && h >= MIN_WINDOW_SIZE[1] =>
            {
                [w, h]
            }
            _ => DEFAULT_WINDOW_SIZE,
        }
    }

    /// The position to open the window at, if a usable one is remembered (`None`: the system
    /// places it).
    pub fn start_position(&self) -> Option<[f32; 2]> {
        self.position.filter(|p| {
            p.iter()
                .all(|v| v.is_finite() && v.abs() <= MAX_WINDOW_COORD)
        })
    }

    /// Whether the open project owns the remembered tabs.
    pub fn matches_project(&self, project: &Path, id: Option<&str>) -> bool {
        self.project
            .as_deref()
            .is_some_and(|p| project_matches(p, self.project_id.as_deref(), project, id))
    }

    fn project_key(&self, project: &Path, id: Option<&str>) -> Option<&PathBuf> {
        if let Some(id) = id
            && let Some((path, _)) = self
                .projects
                .iter()
                .filter(|(_, s)| s.project_id.as_deref() == Some(id))
                .max_by_key(|(_, s)| s.last_used)
        {
            return Some(path);
        }
        let matches = |p: &Path, saved: &ProjectWindows| {
            project_matches(p, saved.project_id.as_deref(), project, id)
        };
        if let Some((path, _)) = self
            .projects
            .get_key_value(project)
            .filter(|(p, s)| matches(p, s))
        {
            return Some(path);
        }
        self.projects
            .iter()
            .filter(|(p, s)| matches(p, s))
            .max_by_key(|(_, s)| s.last_used)
            .map(|(p, _)| p)
    }

    /// The secondary windows remembered for `project`, empty if none.
    pub fn project_windows(&self, project: &Path) -> &[SavedWindow] {
        self.identified_project_windows(project, None)
    }

    /// The remembered secondary windows, also matching the project after a move when it has an id.
    pub fn identified_project_windows(&self, project: &Path, id: Option<&str>) -> &[SavedWindow] {
        self.project_key(project, id)
            .and_then(|key| self.projects.get(key))
            .map_or(&[], |p| p.windows.as_slice())
    }

    /// Records `windows` as the remembered secondary windows of `project`, keeping at most the
    /// last [`PROJECTS_MAX`] projects. Passing an empty list forgets `project` unless unknown
    /// keys of a newer build are attached to its entry.
    pub fn set_project_windows(&mut self, project: &Path, windows: Vec<SavedWindow>) {
        self.set_identified_project_windows(project, None, windows);
    }

    /// Records secondary windows with the persistent project id, when available.
    pub fn set_identified_project_windows(
        &mut self,
        project: &Path,
        id: Option<&str>,
        windows: Vec<SavedWindow>,
    ) {
        let key = self.project_key(project, id).cloned();
        if windows.is_empty() {
            if let Some(key) = key
                && let Some(entry) = self.projects.get_mut(&key)
            {
                if entry.other.is_empty() {
                    self.projects.remove(&key);
                } else {
                    entry.windows.clear();
                }
            }
            return;
        }
        let next = self
            .projects
            .values()
            .map(|p| p.last_used)
            .max()
            .unwrap_or(0)
            .saturating_add(1);
        let previous = key.and_then(|key| self.projects.remove(&key));
        let entry = self.projects.entry(project.to_path_buf()).or_default();
        *entry = previous.unwrap_or_default();
        if let Some(id) = id {
            entry.project_id = Some(id.to_owned());
        }
        entry.windows = windows;
        entry.last_used = next;
        while self.projects.len() > PROJECTS_MAX {
            let oldest = self
                .projects
                .iter()
                .filter(|(p, _)| p.as_path() != project)
                .min_by_key(|(_, e)| e.last_used)
                .map(|(p, _)| p.clone());
            let Some(key) = oldest else { break };
            self.projects.remove(&key);
        }
    }

    /// Back to the default layout; keys of a newer Novaplot are kept.
    pub fn reset(&mut self) {
        *self = Self {
            other: std::mem::take(&mut self.other),
            ..Self::default()
        };
    }

    /// Back to the default layout for `project`, forgetting its secondary windows while keeping
    /// the remembered windows of other projects and unknown keys.
    pub fn reset_for(&mut self, project: Option<&Path>) {
        self.reset_for_project(project, None);
    }

    /// Back to the default layout, forgetting the open project's windows by path or id.
    pub fn reset_for_project(&mut self, project: Option<&Path>, id: Option<&str>) {
        let mut projects = std::mem::take(&mut self.projects);
        if let Some(p) = project {
            projects
                .retain(|path, saved| !project_matches(path, saved.project_id.as_deref(), p, id));
        }
        self.reset();
        self.projects = projects;
    }

    /// Reads the `window` area, keeping what can be kept: a known key with a value of the
    /// wrong type is dropped, unknown keys are kept.
    fn lenient<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let raw = Json::deserialize(d)?;
        if let Ok(ok) = serde_json::from_value::<Self>(raw.clone()) {
            return Ok(ok);
        }
        let Json::Object(map) = raw else {
            return Ok(Self::default());
        };
        let mut out = Self::default();
        for (k, v) in map {
            let one = Json::Object(Map::from_iter([(k.clone(), v)]));
            if let Ok(part) = serde_json::from_value::<Self>(one) {
                let mut all = serde_json::to_value(&out).unwrap_or_default();
                let part = serde_json::to_value(part).unwrap_or_default();
                if let (Json::Object(a), Json::Object(p)) = (&mut all, part) {
                    a.extend(p);
                }
                out = serde_json::from_value(all).unwrap_or(out);
            }
        }
        Ok(out)
    }
}

/// The user's settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    /// Format version of the file ([`PREFS_VERSION`]); 0 for files written before the store.
    pub version: u32,
    /// Light or dark interface.
    pub theme: ThemeChoice,
    /// Accent colour of the interface.
    pub accent: AccentChoice,
    /// Size of the controls.
    pub density: DensityChoice,
    /// Size of the whole interface in percent ([`UI_SCALE_MIN`] to [`UI_SCALE_MAX`]).
    pub ui_scale: i64,
    /// Toolbar icons in the colour of their menu's area; off: plain.
    pub colored_icons: bool,
    /// Toolbar buttons show their label under the icon.
    pub toolbar_labels: bool,
    /// Background around the figure page on the canvas.
    pub canvas_surround: SurroundChoice,
    /// The wheel zooms the axes of the layer under the pointer instead of scrolling the page.
    pub wheel_zooms_data: bool,
    /// Show interactive fit handles and previews on the graph as well as in the workbench.
    pub fit_on_graph: bool,
    /// Absolute studentised residual cutoff for suggested fit outliers.
    pub fit_outlier_threshold: f64,
    /// What a plain drag in the plot area does: pan, zoom box or select.
    pub plain_drag: PlainDrag,
    /// The inspector shows every part and property, also those that do not apply.
    pub show_all_parts: bool,
    /// Unit of lengths in the inspector.
    pub length_unit: LengthUnit,
    /// Colours picked last in a colour field, newest first, as hex codes separated by spaces.
    pub recent_colors: String,
    /// Plot types used last in the plot setup dialog, newest first, as type ids separated by
    /// spaces (`line`, `box`, `polar_line`).
    pub recent_plot_types: String,
    /// Novaplot registers itself with installed AI clients.
    #[serde(default = "yes")]
    pub auto_register: bool,
    /// Novaplot looks once a day, at start, whether a newer version is available.
    #[serde(default = "yes")]
    pub check_updates: bool,
    /// Startup update preference (synchronised with the legacy check_updates switch).
    pub updates: Updates,
    /// The start screen is shown when Novaplot starts without a file (else the demo project).
    #[serde(default = "yes")]
    pub show_start_screen: bool,
    /// Font family of the texts of a new graph; empty: the built-in one.
    pub graph_font: String,
    /// Font size of a new graph's axis labels in points; the other texts keep their sizes
    /// relative to it.
    pub graph_font_size: f64,
    /// Base text size for notes, in points.
    pub note_font_size: f64,
    /// Minutes between autosave copies of unsaved work; 0 switches autosave off.
    pub autosave_minutes: i64,
    /// Where a project opens while another one is open: ask, this window or a new window.
    pub open_project_in: OpenProjectIn,
    /// The format the export dialog starts with.
    pub export_format: ExportChoice,
    /// The PNG resolution the export dialog starts with.
    pub export_dpi: f64,
    /// A new workbook or graph opens maximised on the workspace; off: as a frame.
    pub new_windows_maximized: bool,
    /// Width of a newly placed frame on the workspace (canvas units = points at 100 %).
    pub frame_width: i64,
    /// Height of a newly placed frame on the workspace (canvas units).
    pub frame_height: i64,
    /// Keyboard shortcuts changed by the user: command id → shortcut text (as the help page
    /// writes it, `Ctrl/⌘+Shift+S`); an empty text removes the command's shortcut.
    pub shortcuts: BTreeMap<String, String>,
    /// Recently opened or saved project files, newest first.
    pub recent_files: Vec<PathBuf>,
    /// Persistent identities of recent project files, when available.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub recent_project_ids: BTreeMap<PathBuf, String>,
    /// The options last used per operation, by operation or command id (free-form JSON, owned
    /// by the dialog of that operation).
    pub last_options: BTreeMap<String, Json>,
    /// Import options by file extension (`"csv"`) or folder (`"/data/run7"`), free-form JSON.
    pub import: BTreeMap<String, Json>,
    /// Window layout: size, position, panels, dialog positions and the open tabs (owned by
    /// the window).
    #[serde(deserialize_with = "WindowLayout::lenient")]
    pub window: WindowLayout,
    /// The style every new graph gets (F-11, "Save style as my default"); `None` = the
    /// built-in look.
    pub default_style: Option<novaplot_core::style::Style>,
    /// The details the project explorer shows right of each name, as column ids separated by
    /// spaces (`type size comment order`); empty: only the names. Default: `size`.
    pub explorer_columns: String,
    /// The workspace shows its minimap (an overview of all frames) in the bottom right corner.
    pub show_minimap: bool,
    /// Frames on the workspace snap to the edges, centres and sizes of the other frames
    /// while they are moved or resized.
    #[serde(default = "yes")]
    pub snap_frames: bool,
    /// Texts, legends, insets and panels moved in a graph snap to the edges, centres and gaps
    /// of the other parts.
    #[serde(default = "yes")]
    pub snap_graph_parts: bool,
    /// The fit workbench's suggested models also rank the project's user functions.
    pub suggest_user_functions: bool,
    /// Import and paste as a new workbook guess column roles beyond "first X, rest Y"
    /// (error and label columns) and take units from headers like `Voltage (mV)`
    /// ([`crate::infer::guess_roles`]).
    #[serde(default = "yes")]
    pub guess_column_roles: bool,
    /// Whenever plots or worksheet rows are selected, the rest of their layers is dimmed so
    /// the selection stands out, as with View › Emphasise selection (a view only).
    pub emphasis_dims: bool,
    /// A small toolbar with the most used properties floats next to the selected graph part.
    #[serde(default = "yes")]
    pub mini_toolbar: bool,
    /// How to place the mini toolbar.
    pub mini_toolbar_place: MiniToolbarPlace,
    /// Grip positions as fractions of the available travel inside the view, by part kind.
    pub mini_toolbar_positions: BTreeMap<String, [f32; 2]>,
    /// How plot advice from the data (plot type, axis scales, panels) is used: off, suggest
    /// or apply ([`crate::infer::advise_plot`]).
    pub plot_advice: PlotAdviceMode,
    /// Resting the pointer on a plot or a column tints, in every visible frame, the columns,
    /// plots, result sheets and graphs that belong to it (linked hover).
    #[serde(default = "yes")]
    pub link_hover: bool,
    /// Set how long the pointer must rest before linked highlights appear.
    pub hover_delay_ms: i64,
    /// Mark related plots in the source graph or across the workspace, including related documents.
    pub selection_relatives: Relatives,
    /// Tint source headers, picked rows and linked graph points, with optional scrolling to a picked row.
    pub plot_links: PlotLinks,
    /// Set the opacity of the veil for emphasis and panel focus.
    pub dim_strength: i64,
    /// Carry canvas highlights into the maximised view.
    pub keep_maximise_selection: bool,
    /// Briefly outline the destination of Show on canvas.
    pub attention_flash: bool,
    /// Suppress temporary attention flashes.
    pub reduced_motion: bool,
    /// Choose the colour for selected objects and ranges.
    pub selection_color: HighlightColor,
    /// Choose the colour for data related to a selection or hovered object.
    pub related_color: HighlightColor,
    /// Preview a style, plot type or colour while the pointer rests on its menu entry or swatch.
    #[serde(default = "yes")]
    pub hover_previews: bool,
    /// After an import, a new graph of one curve, a kept fit or found peaks, a toast offers
    /// the usual next step ([`crate::notice::NEXT`]).
    #[serde(default = "yes")]
    pub next_step_hints: bool,
    /// Ids of the next-step rules ([`crate::notice::NEXT`]) the user turned off with "Don't
    /// suggest this again", separated by spaces.
    pub dismissed_hints: String,
    /// Exchange rates for converting between currencies (unit conversion); default: the
    /// built-in approximate table of [`CurrencyRates`](novaplot_data::units::CurrencyRates).
    pub currency_rates: crate::units::CurrencyTable,
    /// Keys this build does not know (settings of a newer Novaplot); written back unchanged.
    #[serde(flatten)]
    pub other: BTreeMap<String, Json>,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            version: PREFS_VERSION,
            theme: ThemeChoice::System,
            accent: AccentChoice::Blue,
            density: DensityChoice::Comfortable,
            ui_scale: 100,
            colored_icons: true,
            toolbar_labels: false,
            canvas_surround: SurroundChoice::Theme,
            wheel_zooms_data: false,
            fit_on_graph: true,
            fit_outlier_threshold: 3.0,
            plain_drag: PlainDrag::Pan,
            show_all_parts: false,
            length_unit: LengthUnit::Pt,
            recent_colors: String::new(),
            recent_plot_types: String::new(),
            auto_register: true,
            check_updates: true,
            updates: Updates::Ask,
            show_start_screen: true,
            graph_font: String::new(),
            graph_font_size: BUILT_IN_FONT_SIZE,
            note_font_size: 14.0,
            autosave_minutes: 1,
            open_project_in: OpenProjectIn::Ask,
            export_format: ExportChoice::Pdf,
            export_dpi: 300.0,
            new_windows_maximized: false,
            frame_width: i64::from(crate::frames::DEFAULT_FRAME_SIZE[0]),
            frame_height: i64::from(crate::frames::DEFAULT_FRAME_SIZE[1]),
            shortcuts: BTreeMap::new(),
            recent_files: Vec::new(),
            recent_project_ids: BTreeMap::new(),
            last_options: BTreeMap::new(),
            import: BTreeMap::new(),
            window: WindowLayout::default(),
            default_style: None,
            explorer_columns: "size".to_owned(),
            show_minimap: true,
            snap_frames: true,
            snap_graph_parts: true,
            suggest_user_functions: false,
            guess_column_roles: true,
            emphasis_dims: false,
            mini_toolbar: true,
            mini_toolbar_place: MiniToolbarPlace::Automatic,
            mini_toolbar_positions: BTreeMap::new(),
            plot_advice: PlotAdviceMode::Suggest,
            link_hover: false,
            hover_delay_ms: 120,
            selection_relatives: Relatives::Everywhere,
            plot_links: PlotLinks::Tint,
            dim_strength: 70,
            keep_maximise_selection: false,
            attention_flash: true,
            reduced_motion: false,
            selection_color: HighlightColor::Theme,
            related_color: HighlightColor::Theme,
            hover_previews: true,
            next_step_hints: true,
            dismissed_hints: String::new(),
            currency_rates: Default::default(),
            other: BTreeMap::new(),
        }
    }
}

novaplot_core::inspectable!(Preferences, "Preferences", "Settings that are kept when Novaplot is closed. They apply to every project.", {
    essentials ["theme", "accent", "density", "ui_scale", "length_unit", "autosave_minutes"]
    props {
        theme: "Theme", "Light or dark interface, or the same as the operating system. Figures are not affected.", group = "Appearance", section = Appearance;
        accent: "Accent colour", "Colour of selections, focus, the main button of a dialog and the active tool. Graphite: no colour in the interface. Figures are not affected.", group = "Appearance", section = Appearance;
        density: "Density", "How much room controls take: comfortable (28 pt high) or compact (24 pt, more fits on the screen).", group = "Appearance", section = Appearance;
        ui_scale: "Interface scale", "Size of the whole interface: text, controls and panels (100: normal). Figures keep their size on paper.", kind = novaplot_core::props::PropKind::Int { min: 80, max: 200 }, group = "Appearance", int_suffix = " %", section = Appearance;
        colored_icons: "Coloured icons", "Toolbar icons in the colour of their area (data green, plot blue, analysis orange, statistics purple, format rose). Off: plain icons in the text colour.", group = "Appearance", section = Appearance;
        toolbar_labels: "Labels under toolbar icons", "Toolbar buttons show their name under the icon. Off: icons only; the name is in the tooltip.", group = "Appearance", section = Layout;
        canvas_surround: "Canvas surround", "Background around the figure page on the canvas: the grey of the theme, light grey, dark grey or white.", group = "Appearance", section = Layout;
        show_all_parts: "Show all parts", "The inspector lists every part and property of an object, also those that do not apply to its current kind (the pie settings of a line plot).", group = "General", section = Appearance;
        length_unit: "Length unit", "The unit in which the inspector shows line widths, sizes and other lengths, and in which a number typed without unit is read. A length can always be typed with its unit: 8 cm, 3.5in, 12 mm, 10 pt, 2 pc.", group = "General", section = Data;
        recent_colors: "Recent colours", "Colours you picked last in a colour field, newest first (hex codes). They are offered again in the colour popup; clear the field to forget them.", group = "General", section = Advanced;
        auto_register: "Register with AI clients", "Novaplot enters itself into the configuration of the AI clients it finds (Claude Desktop, Claude Code and others), so they can control the open window. Off: removes those entries again.", group = "General", section = Advanced;
        updates: "Updates", "Check once a day at startup. Ask shows release notes before downloading. Automatic downloads and verifies an installed build's update in the background, then offers to restart. Off checks only through Help › Check for updates.", group = "General", section = Advanced;
        show_start_screen: "Show start screen", "When Novaplot starts without a file it shows the start screen: recent projects with thumbnails, a new project or one from a template, data to import, the example datasets and the analysis guide. Off: it starts in the demo project. File › Start screen shows it at any time.", group = "General", section = Appearance;
        wheel_zooms_data: "Wheel zooms data", "The mouse wheel (two-finger scroll) zooms the axes of the layer under the pointer, and with Ctrl/⌘ the page view. Off: the wheel scrolls the page view, and with Ctrl/⌘ it zooms the axes.", group = "Graphs", section = Appearance;
        fit_on_graph: "Fit on the graph", "Show the fit workbench's start curve, handles, fit range and result on the graph. Click points to toggle exclusions or Shift-drag to select several.", group = "Graphs", section = Appearance;
        fit_outlier_threshold: "Fit outlier threshold", "Suggest points whose absolute studentised residual exceeds this cutoff.", kind = novaplot_core::props::PropKind::Float { min: 0.1, max: 100.0, step: 0.1, unit: "" }, group = "Graphs", section = Advanced;
        mini_toolbar: "Show mini toolbar", "Show common properties of the selected graph part. Turning this on restores automatic placement.", group = "Graphs", section = Appearance;
        mini_toolbar_place: "Mini toolbar placement", "Choose a clear space near the selection, remember a dragged position for each kind of part, dock above the graph, or hide the toolbar. Double-click its grip to reset the position.", group = "Graphs", section = Layout;
        plain_drag: "Plain drag", "What dragging in the plot area of a graph does: pan the axes, draw a zoom box, or select. Chosen with the Pan, Zoom and Select tools of the toolbar; the choice stays until you pick another tool.", group = "Graphs", section = Appearance;
        snap_graph_parts: "Snap graph parts", "A text, legend, inset or panel that is moved in a graph snaps to the edges and centres of the other parts and of the page, and to equal gaps between them; thin lines show what it snapped to. Hold Alt/Option while dragging to place it freely.", group = "Graphs", section = Appearance;
        recent_plot_types: "Recent plot types", "Plot types you plotted last from the plot setup dialog, newest first (type ids such as line, box, polar_line). They come first in its type list; clear the field to forget them.", group = "Graphs", section = Advanced;
        graph_font: "Font family", "Font family of all texts of a new graph (axis labels, titles, legend). Empty: the built-in font. Graphs that exist keep their fonts.", group = "Graphs", section = Appearance;
        graph_font_size: "Font size", "Size in points of the tick labels of a new graph; titles and other texts keep their sizes relative to it (10: the built-in sizes). Graphs that exist keep their fonts.", kind = novaplot_core::props::PropKind::Float { min: 4.0, max: 72.0, step: 0.5, unit: "" }, group = "Graphs", section = Appearance;
        note_font_size: "Note font size", "Base size in points for note paragraphs. Headings and size attributes scale from it.", kind = novaplot_core::props::PropKind::Float { min: 6.0, max: 48.0, step: 0.5, unit: "" }, group = "Notes", section = Appearance;
        autosave_minutes: "Autosave every", "Minutes between the copies of unsaved work that Novaplot keeps for crash recovery. 0: no autosave copies.", kind = novaplot_core::props::PropKind::Int { min: 0, max: 120 }, group = "Files", int_suffix = " min", section = Data;
        open_project_in: "Open project", "Where a project opens while another one is open in the window. Ask: a dialog offers a new window (the open project stays) or this window (with saving its changes). In a new window: always a window of its own. In this window: replaces the open project, asking to save changes first.", group = "Files", section = Layout;
        export_format: "Export format", "The graph format the export dialog starts with. A format chosen in the dialog is kept until Novaplot is closed.", group = "Files", section = Data;
        export_dpi: "Export resolution", "The PNG resolution the export dialog starts with, in dots per inch (300: print, 600: fine print, 150: slides).", kind = novaplot_core::props::PropKind::Float { min: 36.0, max: 2400.0, step: 10.0, unit: "dpi" }, group = "Files", section = Data;
        explorer_columns: "Explorer columns", "The details the project explorer shows right of the names, separated by spaces: type, size (rows × columns of a workbook, plots of a graph), comment, order (presentation order of graphs). Empty: only the names. Choose them under Details in the explorer's ⋯ menu.", group = "General", section = Layout;
        suggest_user_functions: "Suggest user functions", "The suggested models of the fit workbench also rank the user fit functions of the project (by the AIC of a quick fit from their start values), next to the library functions. Off: only library functions are suggested.", group = "General", section = Appearance;
        currency_rates: "Currency rates", "Exchange rates used when a column is converted from one currency to another (Data › Number format › Unit), written as CODE=rate separated by semicolons: how much of each currency one unit of the first one buys, then the date as as_of=YYYY-MM-DD. The built-in rates are approximate ECB reference rates of the date in as_of, good for a rough conversion only: edit them or paste current ones for anything that matters.", group = "General", section = Advanced;
        new_windows_maximized: "New frames maximised", "A new workbook or graph opens maximised, filling the workspace (as one document with tabs did). Off: it opens as a frame at the next free place of the folder's canvas.", group = "Workspace", section = Layout;
        frame_width: "Frame width", "Width in points of a newly placed frame on the workspace (at 100 %). Frames that exist keep their size.", kind = novaplot_core::props::PropKind::Int { min: 200, max: 4000 }, group = "Workspace", section = Layout;
        frame_height: "Frame height", "Height in points of a newly placed frame on the workspace (at 100 %). Frames that exist keep their size.", kind = novaplot_core::props::PropKind::Int { min: 120, max: 4000 }, group = "Workspace", section = Layout;
        show_minimap: "Minimap", "The workspace shows an overview of all frames of the folder in its bottom right corner, with the visible part as a border; click or drag on it to move the view. Window › Frames › Minimap switches it too.", group = "Workspace", section = Layout;
        snap_frames: "Snap frames", "A frame that is moved or resized snaps to the edges and centres of the other frames, to the arranging gap next to them, and (when resized) to their width or height; thin lines show what it snapped to. Hold Alt/Option while dragging to place it freely.", group = "Workspace", section = Layout;
        guess_column_roles: "Guess column roles", "Importing a file or pasting cells as a new workbook guesses roles beyond first X, rest Y: a numeric column right after a Y (or X) whose name says error (err, sd, std, sigma, unc, ±, dB after B, B_err) becomes its error column, a text column becomes labels, and a header like Voltage (mV) or U [V] gives long name and units. A notice says what was guessed and offers Undo guesses. Off: first X, rest Y.", group = "Interaction", section = Data;
        link_hover: "Linked hover", "Rest the pointer on a plot or column to tint related worksheet headers and project panel entries.", group = "Highlighting", section = Appearance;
        hover_delay_ms: "Hover delay", "Set how long the pointer must rest before linked highlights appear.", kind = novaplot_core::props::PropKind::Int { min: 0, max: 2000 }, group = "Highlighting", int_suffix = " ms", section = Appearance;
        selection_relatives: "Selection relatives", "Mark related plots in the source graph or across the workspace, including related documents.", group = "Highlighting", section = Advanced;
        plot_links: "Plot and worksheet links", "Tint source headers, picked rows and linked graph points, with optional scrolling to a picked row.", group = "Highlighting", section = Appearance;
        dim_strength: "Dim strength", "Set the opacity of the veil for emphasis and panel focus.", kind = novaplot_core::props::PropKind::Int { min: 0, max: 100 }, group = "Highlighting", int_suffix = " %", section = Appearance;
        keep_maximise_selection: "Keep selection when maximising", "Carry canvas highlights into the maximised view.", group = "Highlighting", section = Advanced;
        attention_flash: "Attention flash", "Briefly outline the destination of Show on canvas.", group = "Highlighting", section = Appearance;
        reduced_motion: "Reduced motion", "Suppress temporary attention flashes.", group = "Highlighting", section = Appearance;
        selection_color: "Selection colour", "Choose the colour for selected objects and ranges.", group = "Highlighting", section = Appearance;
        related_color: "Related colour", "Choose the colour for data related to a selection or hovered object.", group = "Highlighting", section = Appearance;
        hover_previews: "Hover previews", "Rest the pointer on a style in the Format menu, a plot type in the toolbar list or a colour swatch to preview it on the active graph. Move away to restore the graph, or click to apply. Previews are skipped in presentation view and for graphs that are slow to draw.", group = "Interaction", section = Appearance;
        emphasis_dims: "Emphasise the selection", "Dim the rest of each affected layer while plots or rows are selected.", group = "Highlighting", section = Advanced;
        plot_advice: "Plot advice", "Looks at the data to plot and advises a plot type, axis scales and panels, each with its reason: a heatmap when X and Y form a grid or a Z column is designated, polar coordinates for angles, a log axis for values over three or more decades, columns for categories, stacked panels for more than six quantities in different units. Off: no advice. Suggest: plot setup preselects the advised type and shows why, Quick plot uses the advised type and only names the scales and layout. Apply: Quick plot and a new graph of a whole workbook use type, scales and layout.", group = "Interaction", section = Appearance;
        next_step_hints: "Next-step hints", "After a step, a message in the bottom corner offers the usual next one as buttons: Quick plot or Plot setup after an import, Fit or Find peaks after a new graph of one curve, Add result box or Fit all plots of the layer after a kept fit, Multi-peak fit after Find peaks. It fades after a few seconds and never changes anything by itself. Off: no such hints.", group = "Interaction", section = Appearance;
        dismissed_hints: "Dismissed hints", "The next-step hints you turned off with Don't suggest this again (rule ids such as import, graph_of_one_curve, fit_kept, peaks_found, separated by spaces). Clear the field to see them all again.", group = "Interaction", section = Advanced;
    }
    children {}
    lists {}
});

impl Preferences {
    /// True if the next-step rule `id` is in [`dismissed_hints`](Self::dismissed_hints).
    pub fn hint_dismissed(&self, id: &str) -> bool {
        self.dismissed_hints.split_whitespace().any(|d| d == id)
    }

    /// Adds the next-step rule `id` to [`dismissed_hints`](Self::dismissed_hints).
    pub fn dismiss_hint(&mut self, id: &str) {
        if !self.hint_dismissed(id) {
            if !self.dismissed_hints.trim().is_empty() {
                self.dismissed_hints.push(' ');
            }
            self.dismissed_hints.push_str(id);
        }
    }

    /// Moves `path` to the top of the recent files list.
    pub fn add_recent(&mut self, path: &Path) {
        self.add_recent_project(path, None);
    }

    /// Records the latest location of a project, replacing an earlier path with the same id.
    pub fn add_recent_project(&mut self, path: &Path, id: Option<&str>) {
        self.recent_files.retain(|p| {
            p != path
                && !project_matches(
                    p,
                    self.recent_project_ids.get(p).map(String::as_str),
                    path,
                    id,
                )
        });
        self.recent_files.insert(0, path.to_path_buf());
        self.recent_files.truncate(RECENT_MAX);
        self.recent_project_ids
            .retain(|p, _| self.recent_files.contains(p));
        if let Some(id) = id {
            self.recent_project_ids
                .insert(path.to_owned(), id.to_owned());
        }
    }

    /// The recently picked colours, newest first (entries that are not colours are skipped).
    pub fn recent_colors(&self) -> Vec<Color> {
        self.recent_colors
            .split_whitespace()
            .filter_map(|s| s.parse().ok())
            .collect()
    }

    /// Moves `color` to the front of the recently picked colours.
    pub fn add_recent_color(&mut self, color: Color) {
        let mut list = self.recent_colors();
        list.retain(|c| *c != color);
        list.insert(0, color);
        list.truncate(RECENT_COLORS_MAX);
        self.recent_colors = list
            .iter()
            .map(Color::to_string)
            .collect::<Vec<_>>()
            .join(" ");
    }

    /// Gives the texts of a new graph the chosen font family and size
    /// ([`graph_font`](Self::graph_font), [`graph_font_size`](Self::graph_font_size)): every
    /// font of the graph gets the family, and its size is scaled so the built-in size becomes
    /// the chosen one. Then the user's [`default_style`](Self::default_style) is applied. With
    /// the built-in settings the graph is unchanged.
    pub fn style_new_graph(&self, graph: &mut novaplot_plot::Graph) {
        self.style_fonts(graph);
        if let Some(style) = &self.default_style {
            crate::styles::apply_role_style(style, graph);
        }
    }

    /// The font part of [`Preferences::style_new_graph`].
    fn style_fonts(&self, graph: &mut novaplot_plot::Graph) {
        let family = self.graph_font.trim();
        let scale = self.graph_font_size / BUILT_IN_FONT_SIZE;
        if family.is_empty() && (scale - 1.0).abs() < 1e-9 || !scale.is_finite() || scale <= 0.0 {
            return;
        }
        // Fonts sit in many parts (axes, titles, legend, annotations); the serialised graph
        // reaches them all. A font is an object with `family`, `size` and `markup`.
        fn walk(v: &mut Json, family: &str, scale: f64) {
            match v {
                Json::Object(m) => {
                    if m.contains_key("family") && m.contains_key("markup") {
                        if !family.is_empty() {
                            m.insert("family".into(), Json::from(family));
                        }
                        if let Some(s) = m.get("size").and_then(Json::as_f64) {
                            m.insert("size".into(), Json::from(s * scale));
                        }
                    }
                    m.values_mut().for_each(|x| walk(x, family, scale));
                }
                Json::Array(a) => a.iter_mut().for_each(|x| walk(x, family, scale)),
                _ => {}
            }
        }
        let Ok(mut json) = serde_json::to_value(&*graph) else {
            return;
        };
        walk(&mut json, family, scale);
        if let Ok(styled) = serde_json::from_value(json) {
            *graph = styled;
        }
    }

    /// The recent files that still exist, newest first.
    pub fn recent_existing(&self) -> Vec<PathBuf> {
        self.recent_files
            .iter()
            .filter_map(|p| crate::file::equivalent_path(p).filter(|path| path.exists()))
            .collect()
    }

    fn to_json(&self) -> Map<String, Json> {
        match serde_json::to_value(self) {
            Ok(Json::Object(m)) => m,
            _ => Map::new(),
        }
    }
}

/// Why `settings.json` could not be used as it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PrefsProblem {
    /// The file was not valid; it was moved to this path and the defaults are used.
    Broken(PathBuf),
    /// The file could not be written.
    Write(String),
}

impl std::fmt::Display for PrefsProblem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PrefsProblem::Broken(p) => write!(
                f,
                "The settings file could not be read; it was kept as {} and the default settings are used.",
                p.display()
            ),
            PrefsProblem::Write(e) => write!(f, "The settings could not be saved: {e}."),
        }
    }
}

/// The preferences with their file.
#[derive(Debug)]
pub struct PrefsStore {
    /// `settings.json`, or `None` for a store that lives in memory only (tests, sessions
    /// without a data folder).
    file: Option<PathBuf>,
    prefs: Preferences,
    /// The content as it was last read from or written to the file.
    base: Map<String, Json>,
    /// When the oldest change that is not saved yet was made.
    dirty: Option<Instant>,
    /// What went wrong when the file was opened, to tell the user once.
    pub problem: Option<PrefsProblem>,
}

impl Default for PrefsStore {
    fn default() -> Self {
        Self::in_memory()
    }
}

impl PrefsStore {
    /// Preferences that are not read from or written to a file.
    pub fn in_memory() -> Self {
        let prefs = Preferences::default();
        Self {
            file: None,
            base: prefs.to_json(),
            prefs,
            dirty: None,
            problem: None,
        }
    }

    /// Opens the preferences in data folder `dir` (`~/.novaplot`): reads `settings.json`,
    /// migrates files of older formats (and writes the result), or starts with the defaults.
    pub fn open(dir: &Path) -> Self {
        Self::read(dir, true)
    }

    /// Reads saved preferences for a headless command without writing to the data folder.
    pub fn read_only(dir: &Path) -> Self {
        Self::read(dir, false)
    }

    fn read(dir: &Path, writable: bool) -> Self {
        let file = dir.join(FILE);
        let mut store = Self {
            file: writable.then(|| file.clone()),
            ..Self::in_memory()
        };
        let mut raw = match std::fs::read_to_string(&file) {
            Err(_) => Map::new(),
            Ok(text) => match serde_json::from_str::<Json>(&text) {
                Ok(Json::Object(m)) => m,
                _ => {
                    let aside = dir.join("settings.broken.json");
                    if writable {
                        let _ = std::fs::rename(&file, &aside);
                        store.problem = Some(PrefsProblem::Broken(aside));
                    }
                    Map::new()
                }
            },
        };
        let version = raw.get("version").and_then(Json::as_u64).unwrap_or(0);
        let migrated = version < u64::from(PREFS_VERSION) && migrate(&mut raw, dir);
        if !raw.contains_key("mini_toolbar_place")
            && raw.get("mini_toolbar") == Some(&Json::Bool(false))
        {
            raw.insert("mini_toolbar_place".into(), "off".into());
        }
        if !raw.contains_key("updates") && raw.get("check_updates") == Some(&Json::Bool(false)) {
            raw.insert("updates".into(), "off".into());
        }
        store.prefs = serde_json::from_value(Json::Object(raw.clone())).unwrap_or_else(|_| {
            // A known key with a value of the wrong type: keep what can be kept.
            let mut p = Preferences::default();
            for (k, v) in &raw {
                if p.to_json().contains_key(k) {
                    let mut one = p.to_json();
                    one.insert(k.clone(), v.clone());
                    if let Ok(ok) = serde_json::from_value(Json::Object(one)) {
                        p = ok;
                    }
                } else {
                    p.other.insert(k.clone(), v.clone());
                }
            }
            p
        });
        store.prefs.version = store.prefs.version.max(PREFS_VERSION);
        store.prefs.mini_toolbar = store.prefs.mini_toolbar_place != MiniToolbarPlace::Off;
        store.prefs.check_updates = store.prefs.updates != Updates::Off;
        // Everything as it was read, defaults included: a later save writes only what was
        // changed here (a key missing in the file is not a change).
        store.base = store.prefs.to_json();
        if migrated {
            // The on-disk values must be replaced even when flush merges another window's edits.
            store.base.remove("version");
            store.base.remove("link_hover");
        }
        if writable && migrated && store.flush().is_ok() && version == 0 {
            let _ = std::fs::remove_file(dir.join(OLD_RECENT));
        }
        store
    }

    /// The window layout stored in data folder `dir`, read without changing any file (to
    /// open the window before the store is opened); the default if there is none.
    pub fn read_window(dir: &Path) -> WindowLayout {
        std::fs::read_to_string(dir.join(FILE))
            .ok()
            .and_then(|t| serde_json::from_str::<Json>(&t).ok())
            .and_then(|mut j| j.get_mut("window").map(Json::take))
            .and_then(|w| WindowLayout::lenient(w).ok())
            .unwrap_or_default()
    }

    /// The preferences.
    pub fn get(&self) -> &Preferences {
        &self.prefs
    }

    /// Changes the preferences with `f`. The file is written a moment later by
    /// [`tick`](Self::tick), or at once by [`flush`](Self::flush). Returns `true` if
    /// something changed.
    pub fn edit(&mut self, f: impl FnOnce(&mut Preferences)) -> bool {
        let before = self.prefs.clone();
        f(&mut self.prefs);
        if self.prefs.mini_toolbar_place != before.mini_toolbar_place {
            self.prefs.mini_toolbar = self.prefs.mini_toolbar_place != MiniToolbarPlace::Off;
        } else if self.prefs.mini_toolbar != before.mini_toolbar {
            self.prefs.mini_toolbar_place = if self.prefs.mini_toolbar {
                MiniToolbarPlace::Automatic
            } else {
                MiniToolbarPlace::Off
            };
        }
        if self.prefs.updates != before.updates {
            self.prefs.check_updates = self.prefs.updates != Updates::Off;
        } else if self.prefs.check_updates != before.check_updates {
            self.prefs.updates = if self.prefs.check_updates {
                Updates::Ask
            } else {
                Updates::Off
            };
        }
        let changed = self.prefs != before;
        if changed && self.dirty.is_none() {
            self.dirty = Some(Instant::now());
        }
        changed
    }

    /// Sets the setting `key` (a property of [`Preferences`]); the value is checked against
    /// the property's type and range. Returns `true` if it changed.
    pub fn set(&mut self, key: &str, value: Value) -> Result<bool, String> {
        if key == "check_updates"
            && let Value::Bool(enabled) = value
        {
            return Ok(self.edit(|p| p.check_updates = enabled));
        }
        let mut next = self.prefs.clone();
        ObjectPath::root()
            .set(&mut next, key, value)
            .map_err(|e| e.to_string())?;
        Ok(self.edit(|p| *p = next))
    }

    /// `true` while a change waits to be written.
    pub fn is_dirty(&self) -> bool {
        self.dirty.is_some()
    }

    /// Writes the file if a change is older than the save delay. Call it regularly (once per
    /// frame). Returns the time to wait until the next call is needed, if a change is pending.
    pub fn tick(&mut self) -> Result<Option<Duration>, PrefsProblem> {
        match self.dirty {
            None => Ok(None),
            Some(since) if since.elapsed() >= SAVE_DELAY => self.flush().map(|()| None),
            Some(since) => Ok(Some(SAVE_DELAY - since.elapsed())),
        }
    }

    /// Writes pending changes now (before the program ends, or when another process should
    /// see them at once).
    pub fn flush(&mut self) -> Result<(), PrefsProblem> {
        self.dirty = None;
        let ours = self.prefs.to_json();
        let Some(file) = &self.file else {
            self.base = ours;
            return Ok(());
        };
        // Start from what is in the file now (another window may have changed it) and put in
        // only what was changed here since it was read.
        let mut out = std::fs::read_to_string(file)
            .ok()
            .and_then(|t| serde_json::from_str::<Json>(&t).ok())
            .and_then(|v| match v {
                Json::Object(m) => Some(m),
                _ => None,
            })
            .unwrap_or_default();
        for (k, v) in &ours {
            if self.base.get(k) != Some(v) || !out.contains_key(k) {
                out.insert(k.clone(), v.clone());
            }
        }
        for k in self.base.keys() {
            if !ours.contains_key(k) {
                out.remove(k);
            }
        }
        let text = serde_json::to_string_pretty(&Json::Object(out.clone())).unwrap_or_default();
        let write = || -> std::io::Result<()> {
            if let Some(dir) = file.parent() {
                std::fs::create_dir_all(dir)?;
            }
            let tmp = file.with_extension(format!("json.tmp{}", std::process::id()));
            std::fs::write(&tmp, text + "\n")?;
            std::fs::rename(&tmp, file)
        };
        write().map_err(|e| PrefsProblem::Write(e.to_string()))?;
        // What the other process changed is now ours too.
        if let Ok(p) = serde_json::from_value::<Preferences>(Json::Object(out.clone())) {
            self.prefs = p;
        }
        self.base = out;
        Ok(())
    }

    /// The options last used for operation or command `id`.
    pub fn last_options(&self, id: &str) -> Option<&Json> {
        self.prefs.last_options.get(id)
    }

    /// Remembers `options` as the ones last used for operation or command `id`.
    pub fn set_last_options(&mut self, id: &str, options: Json) {
        self.edit(|p| {
            p.last_options.insert(id.to_owned(), options);
        });
    }

    /// The import options remembered for `file`: those of its folder and extension
    /// ([`import_key`]) if there are any, else those of its folder, else those of its
    /// extension (lower case).
    pub fn import_options(&self, file: &Path) -> Option<&Json> {
        self.folder_import_options(file)
            .or_else(|| self.prefs.import.get(&import_key(file, false)))
    }

    fn folder_import_options(&self, file: &Path) -> Option<&Json> {
        let options = &self.prefs.import;
        let folder = file.parent()?;
        let key = import_key(file, true);
        let legacy = |path: &Path| {
            options.iter().find_map(|(k, v)| {
                (!k.starts_with(IMPORT_FILTER)
                    && !k.starts_with(PROJECT_IMPORT)
                    && path_key(Path::new(k)) == path)
                    .then_some(v)
            })
        };
        options
            .get(&key)
            .or_else(|| legacy(Path::new(&key)))
            .or_else(|| options.get(folder.to_str()?))
            .or_else(|| legacy(&path_key(folder)))
    }

    /// Remembers import `options` under `key`: a file extension in lower case, a folder, or
    /// both ([`import_key`]).
    pub fn set_import_options(&mut self, key: &str, options: Json) {
        self.edit(|p| {
            p.import.insert(key.to_owned(), options);
        });
    }

    /// The named import filters, by name.
    pub fn import_filters(&self) -> Vec<(&str, &Json)> {
        self.prefs
            .import
            .iter()
            .filter_map(|(k, v)| k.strip_prefix(IMPORT_FILTER).map(|n| (n, v)))
            .collect()
    }

    /// Saves import `options` as the named filter `name` (replacing one of that name).
    pub fn set_import_filter(&mut self, name: &str, options: Json) {
        self.set_import_options(&format!("{IMPORT_FILTER}{}", name.trim()), options);
    }

    /// Removes the named import filter `name`. Returns `true` if there was one.
    pub fn remove_import_filter(&mut self, name: &str) -> bool {
        let key = format!("{IMPORT_FILTER}{name}");
        let mut removed = false;
        self.edit(|p| removed = p.import.remove(&key).is_some());
        removed
    }
}

/// Key prefix of named import filters in [`Preferences::import`].
const IMPORT_FILTER: &str = "filter:";
const PROJECT_IMPORT: &str = "project:";

/// The key under which [`PrefsStore::set_import_options`] keeps the options for files like
/// `file`: its extension in lower case (`csv`), or with `per_folder` its folder and extension
/// (`/data/run7/*.csv`).
pub fn import_key(file: &Path, per_folder: bool) -> String {
    let ext = file
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    match folder_import_path(file).filter(|_| per_folder) {
        Some(path) => path_key(&path).display().to_string(),
        None => ext,
    }
}

fn folder_import_path(file: &Path) -> Option<PathBuf> {
    let ext = file
        .extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_lowercase();
    Some(file.parent()?.join(format!("*.{ext}")))
}

impl crate::Session {
    fn project_import_key(&self, file: &Path) -> Option<String> {
        let id = self.project_id()?;
        let root = path_key(self.file.as_deref()?.parent()?);
        let path = path_key(&folder_import_path(file)?);
        let relative = path.strip_prefix(root).ok()?;
        Some(format!("{PROJECT_IMPORT}{id}/{}", relative.display()))
    }

    /// Remembered options for a source, including folders that moved with the project.
    pub fn remembered_import_options(&self, file: &Path) -> Option<&Json> {
        self.project_import_key(file)
            .and_then(|key| self.prefs.get().import.get(&key))
            .or_else(|| self.prefs.import_options(file))
    }

    /// Remembers import options by extension and, on request, by folder.
    pub fn remember_import_options(&mut self, file: &Path, per_folder: bool, options: Json) {
        self.prefs
            .set_import_options(&import_key(file, false), options.clone());
        if per_folder {
            if let Some(key) = self.project_import_key(file) {
                self.prefs.set_import_options(&key, options.clone());
            }
            self.prefs
                .set_import_options(&import_key(file, true), options);
        }
    }

    /// Associates previously imported sources with the new project identity on first save.
    pub(crate) fn keep_source_import_options(&mut self) {
        let options: BTreeMap<_, _> = self
            .project
            .workbooks
            .iter()
            .filter_map(|book| {
                let (_, stored) = book.metadata.iter().find(|(key, _)| key == "file")?;
                let file = crate::file::stored_path(stored);
                let key = self.project_import_key(&file)?;
                Some((key, self.prefs.folder_import_options(&file)?.clone()))
            })
            .collect();
        self.prefs.edit(|p| p.import.extend(options));
    }
}

/// Upgrades the content of a `settings.json` of an older format to [`PREFS_VERSION`]. Returns
/// `true` if something was taken over from an old file.
fn migrate(raw: &mut Map<String, Json>, dir: &Path) -> bool {
    // Format 0: `settings.json` held only `auto_register`; recent files were in `recent.json`.
    let recent = (raw.get("version").and_then(Json::as_u64).unwrap_or(0) == 0)
        .then(|| std::fs::read_to_string(dir.join(OLD_RECENT)).ok())
        .flatten()
        .and_then(|t| serde_json::from_str::<Vec<String>>(&t).ok());
    let had = !raw.is_empty() || recent.is_some();
    if let Some(list) = recent
        && !raw.contains_key("recent_files")
    {
        raw.insert("recent_files".into(), serde_json::json!(list));
    }
    raw.insert("link_hover".into(), Json::Bool(false));
    raw.insert("version".into(), Json::from(PREFS_VERSION));
    had
}

#[cfg(test)]
mod tests {
    use super::*;
    use novaplot_core::props::Inspect;
    use serde_json::json;

    fn dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("novaplot-prefs-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn file_json(d: &Path) -> Json {
        serde_json::from_str(&std::fs::read_to_string(d.join(FILE)).unwrap()).unwrap()
    }

    #[test]
    fn mini_toolbar_migrates_and_remembers_placement() {
        let d = dir("mini-toolbar");
        std::fs::write(d.join(FILE), r#"{"mini_toolbar":false}"#).unwrap();
        let mut store = PrefsStore::open(&d);
        assert_eq!(store.get().mini_toolbar_place, MiniToolbarPlace::Off);
        store.edit(|p| {
            p.mini_toolbar_place = MiniToolbarPlace::Remember;
            p.mini_toolbar_positions.insert("curve".into(), [1.0, 0.0]);
        });
        store.flush().unwrap();
        let reopened = PrefsStore::read_only(&d);
        assert!(reopened.get().mini_toolbar);
        assert_eq!(
            reopened.get().mini_toolbar_place,
            MiniToolbarPlace::Remember
        );
        assert_eq!(reopened.get().mini_toolbar_positions["curve"], [1.0, 0.0]);
        std::fs::remove_dir_all(d).unwrap();
    }

    /// Done-when of F-2: the settings survive a restart.
    #[test]
    fn settings_survive_a_restart() {
        let d = dir("restart");
        let mut s = PrefsStore::open(&d);
        assert_eq!(*s.get(), Preferences::default());
        assert!(
            !d.join(FILE).exists(),
            "nothing is written before something changes"
        );
        assert!(s.set("theme", Value::Choice("dark".into())).unwrap());
        assert!(
            !s.set("theme", Value::Choice("dark".into())).unwrap(),
            "no change"
        );
        s.set("wheel_zooms_data", Value::Bool(true)).unwrap();
        s.set("show_all_parts", Value::Bool(true)).unwrap();
        s.set("auto_register", Value::Bool(false)).unwrap();
        s.edit(|p| p.add_recent(Path::new("/tmp/a.novaplot")));
        s.set_last_options("analysis.smooth", json!({ "window": 7 }));
        s.set_import_options("csv", json!({ "delimiter": ";" }));
        // QOL-105: the appearance settings.
        s.set("accent", Value::Choice("violet".into())).unwrap();
        s.set("density", Value::Choice("compact".into())).unwrap();
        s.set("ui_scale", Value::Int(150)).unwrap();
        s.set("colored_icons", Value::Bool(false)).unwrap();
        s.set("toolbar_labels", Value::Bool(true)).unwrap();
        s.set("canvas_surround", Value::Choice("white".into()))
            .unwrap();
        assert!(s.set("theme", Value::Choice("purple".into())).is_err());
        assert!(s.set("no_such", Value::Bool(true)).is_err());
        assert!(s.set("ui_scale", Value::Int(500)).is_err(), "out of range");
        assert!(s.set("accent", Value::Choice("pink".into())).is_err());
        assert!(s.is_dirty());
        s.flush().unwrap();
        assert!(!s.is_dirty());

        let again = PrefsStore::open(&d);
        let p = again.get();
        assert_eq!(p.theme, ThemeChoice::Dark);
        assert!(p.wheel_zooms_data && p.show_all_parts && !p.auto_register);
        assert_eq!(p.recent_files, [PathBuf::from("/tmp/a.novaplot")]);
        assert_eq!(
            again.last_options("analysis.smooth"),
            Some(&json!({ "window": 7 }))
        );
        assert_eq!(
            again.import_options(Path::new("/data/x.CSV")),
            Some(&json!({ "delimiter": ";" }))
        );
        assert_eq!(p.version, PREFS_VERSION);
        assert_eq!(p.accent, AccentChoice::Violet);
        assert_eq!(p.density, DensityChoice::Compact);
        assert_eq!(p.ui_scale, 150);
        assert!(!p.colored_icons && p.toolbar_labels);
        assert_eq!(p.canvas_surround, SurroundChoice::White);
        let _ = std::fs::remove_dir_all(d);
    }

    /// QOL-11: import options per extension and per folder + extension, and named filters,
    /// survive a restart.
    #[test]
    fn import_options_per_folder_and_named_filters_survive_a_restart() {
        let d = dir("import");
        let mut s = PrefsStore::open(&d);
        let file = Path::new("/data/run7/a.CSV");
        assert_eq!(import_key(file, false), "csv");
        let folder_key = import_key(file, true);
        assert!(folder_key.ends_with("*.csv") && folder_key.contains("run7"));
        s.set_import_options("csv", json!({ "delimiter": 59 }));
        s.set_import_options(&folder_key, json!({ "delimiter": 9 }));
        s.set_import_filter(" Keithley ", json!({ "skip_lines": 4 }));
        s.flush().unwrap();
        let mut again = PrefsStore::open(&d);
        assert_eq!(again.import_options(file), Some(&json!({ "delimiter": 9 })));
        assert_eq!(
            again.import_options(Path::new("/data/other/b.csv")),
            Some(&json!({ "delimiter": 59 }))
        );
        assert_eq!(
            again.import_options(Path::new("/data/run7/b.txt")),
            None,
            "the folder entry is for its extension only"
        );
        assert_eq!(
            again.import_filters(),
            [("Keithley", &json!({ "skip_lines": 4 }))]
        );
        assert!(again.remove_import_filter("Keithley"));
        assert!(again.import_filters().is_empty());
        let _ = std::fs::remove_dir_all(d);
    }

    /// Files of format 0 are read once: `auto_register` from the old `settings.json`, the
    /// list from `recent.json`, which is removed after the new file is written.
    #[test]
    fn old_files_are_migrated_once() {
        let d = dir("migrate");
        std::fs::write(d.join(FILE), "{\n  \"auto_register\": false\n}\n").unwrap();
        std::fs::write(
            d.join(OLD_RECENT),
            r#"["/tmp/b.novaplot", "/tmp/a.novaplot"]"#,
        )
        .unwrap();
        let s = PrefsStore::open(&d);
        assert!(!s.get().auto_register);
        assert_eq!(
            s.get().recent_files,
            [
                PathBuf::from("/tmp/b.novaplot"),
                PathBuf::from("/tmp/a.novaplot")
            ]
        );
        assert!(!d.join(OLD_RECENT).exists(), "taken over, so removed");
        let j = file_json(&d);
        assert_eq!(j["version"], PREFS_VERSION);
        assert_eq!(j["auto_register"], false);
        assert_eq!(j["recent_files"][0], "/tmp/b.novaplot");
        // A second start changes nothing.
        let before = std::fs::read_to_string(d.join(FILE)).unwrap();
        let s2 = PrefsStore::open(&d);
        assert_eq!(s2.get(), s.get());
        assert_eq!(std::fs::read_to_string(d.join(FILE)).unwrap(), before);
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn version_one_resets_linked_hover_only_once() {
        let d = dir("linked-hover-v1");
        std::fs::write(d.join(FILE), r#"{"version":1,"link_hover":true}"#).unwrap();
        let mut store = PrefsStore::open(&d);
        assert!(!store.get().link_hover);
        assert_eq!(file_json(&d)["link_hover"], false);
        store.edit(|p| p.link_hover = true);
        store.flush().unwrap();
        assert!(PrefsStore::open(&d).get().link_hover);
        std::fs::remove_dir_all(d).unwrap();
    }

    /// Settings of a newer Novaplot stay in the file, and so do changes another window made
    /// while this one was open.
    #[test]
    fn unknown_keys_and_other_windows_changes_are_kept() {
        let d = dir("merge");
        std::fs::write(
            d.join(FILE),
            r#"{ "version": 1, "theme": "light", "future_setting": { "a": 1 } }"#,
        )
        .unwrap();
        let mut a = PrefsStore::open(&d);
        let mut b = PrefsStore::open(&d);
        assert_eq!(a.get().other["future_setting"], json!({ "a": 1 }));
        // Window B turns registration off; window A changes the theme afterwards.
        b.set("auto_register", Value::Bool(false)).unwrap();
        b.flush().unwrap();
        a.set("theme", Value::Choice("dark".into())).unwrap();
        a.flush().unwrap();
        let j = file_json(&d);
        assert_eq!(j["theme"], "dark", "A's change");
        assert_eq!(j["auto_register"], false, "B's change is not overwritten");
        assert_eq!(j["future_setting"], json!({ "a": 1 }));
        assert!(!a.get().auto_register, "A sees B's change after saving");
        let _ = std::fs::remove_dir_all(d);
    }

    /// A file that is not valid JSON is moved aside, not overwritten; a value of the wrong
    /// type costs only that setting.
    #[test]
    fn broken_files_are_kept_aside() {
        let d = dir("broken");
        std::fs::write(d.join(FILE), "{ not json").unwrap();
        let s = PrefsStore::open(&d);
        assert_eq!(*s.get(), Preferences::default());
        assert!(matches!(s.problem, Some(PrefsProblem::Broken(_))));
        assert!(
            s.problem
                .as_ref()
                .unwrap()
                .to_string()
                .contains("settings.broken.json")
        );
        assert_eq!(
            std::fs::read_to_string(d.join("settings.broken.json")).unwrap(),
            "{ not json"
        );

        std::fs::write(
            d.join(FILE),
            r#"{ "version": 1, "theme": 7, "wheel_zooms_data": true }"#,
        )
        .unwrap();
        let s = PrefsStore::open(&d);
        assert_eq!(s.get().theme, ThemeChoice::System);
        assert!(s.get().wheel_zooms_data, "the valid setting is kept");
        let _ = std::fs::remove_dir_all(d);
    }

    /// QOL-89: lengths with units are read as points; a bare number is in the chosen unit.
    #[test]
    fn lengths_with_units_are_points() {
        let pt = |s: &str, d| parse_length(s, d).unwrap();
        let close = |a: f64, b: f64| assert!((a - b).abs() < 1e-9, "{a} != {b}");
        close(pt("8 cm", LengthUnit::Pt), 8.0 * 72.0 / 2.54);
        close(pt("3.5in", LengthUnit::Pt), 252.0);
        close(pt("12 mm", LengthUnit::Pt), 12.0 * 72.0 / 25.4);
        close(pt("10 pt", LengthUnit::Mm), 10.0);
        close(pt("2 pc", LengthUnit::Pt), 24.0);
        close(pt(" 1\" ", LengthUnit::Pt), 72.0);
        close(pt("2 IN", LengthUnit::Pt), 144.0);
        close(pt("3,5 mm", LengthUnit::Pt), 3.5 * 72.0 / 25.4);
        close(pt("1e1", LengthUnit::Pt), 10.0);
        close(pt("1.5", LengthUnit::Pt), 1.5);
        close(pt("1.5", LengthUnit::Mm), 1.5 * 72.0 / 25.4);
        close(pt("-2 mm", LengthUnit::Pt), -2.0 * 72.0 / 25.4);
        for bad in ["", "cm", "8 km", "abc", "1..2 mm", "inf"] {
            let e = parse_length(bad, LengthUnit::Pt).unwrap_err();
            assert!(e.contains("not a length"), "{bad}: {e}");
        }
        assert_eq!(format_length(8.0 * 72.0 / 2.54, LengthUnit::Cm), "8 cm");
        assert_eq!(format_length(1.0, LengthUnit::Mm), "0.353 mm");
        assert_eq!(format_length(1.5, LengthUnit::Pt), "1.5 pt");
        assert_eq!(format_length(-0.0001, LengthUnit::In), "0 in");
        for unit in [
            LengthUnit::Pt,
            LengthUnit::Mm,
            LengthUnit::Cm,
            LengthUnit::In,
        ] {
            close(pt(&format_length(72.0, unit), LengthUnit::Pt), 72.0);
        }
    }

    #[test]
    fn length_unit_and_recent_colours_are_preferences() {
        let mut s = PrefsStore::in_memory();
        assert_eq!(s.get().length_unit, LengthUnit::Pt);
        s.set("length_unit", Value::Choice("cm".into())).unwrap();
        assert_eq!(s.get().length_unit, LengthUnit::Cm);
        let mut p = Preferences::default();
        let red = Color::rgb(255, 0, 0);
        for i in 0..20u8 {
            p.add_recent_color(Color::rgb(i, i, i));
        }
        p.add_recent_color(red);
        p.add_recent_color(Color::rgb(5, 5, 5));
        p.add_recent_color(red);
        let list = p.recent_colors();
        assert_eq!(list.len(), RECENT_COLORS_MAX);
        assert_eq!(list[..2], [red, Color::rgb(5, 5, 5)]);
        assert_eq!(list.iter().filter(|c| **c == red).count(), 1);
        p.recent_colors = "#ff0000 nonsense #00ff0080".into();
        assert_eq!(
            p.recent_colors(),
            [red, Color::rgba(0, 255, 0, 0x80)],
            "a hand-edited list keeps what it can"
        );
    }

    /// QOL-74: the window layout survives a restart; unknown keys in the `window` area stay,
    /// a value of the wrong type costs only that entry, and unusable sizes and positions fall
    /// back to the defaults.
    #[test]
    fn window_layout_survives_a_restart() {
        let d = dir("window");
        std::fs::write(
            d.join(FILE),
            r#"{ "version": 1, "window": { "size": "huge", "maximized": true, "dock_v2": [1, 2] } }"#,
        )
        .unwrap();
        let mut s = PrefsStore::open(&d);
        let w = &s.get().window;
        assert!(w.maximized, "the valid entry is kept");
        assert_eq!(w.size, None, "the broken entry is dropped");
        assert_eq!(w.other["dock_v2"], json!([1, 2]));
        s.edit(|p| {
            let w = &mut p.window;
            w.size = Some([1000.0, 700.0]);
            w.position = Some([-1500.0, 30.0]);
            w.panels.insert(
                "project".into(),
                PanelLayout {
                    size: 250.0,
                    visible: false,
                },
            );
            w.dialogs.insert("fit_dialog".into(), [300.0, 120.0]);
            w.project = Some(PathBuf::from("/tmp/p.novaplot"));
            w.panes = vec![PaneLayout {
                tabs: vec!["graph:Graph1".into(), "help".into()],
                active: 1,
            }];
        });
        s.flush().unwrap();
        let again = PrefsStore::open(&d);
        let w = &again.get().window;
        assert_eq!(*w, s.get().window);
        assert_eq!(w.start_size(), [1000.0, 700.0]);
        assert_eq!(w.start_position(), Some([-1500.0, 30.0]));
        assert_eq!(file_json(&d)["window"]["dock_v2"], json!([1, 2]));
        assert_eq!(PrefsStore::read_window(&d), *w);
        assert_eq!(
            PrefsStore::read_window(&d.join("missing")),
            WindowLayout::default()
        );

        let mut w = w.clone();
        w.size = Some([300.0, 200.0]);
        w.position = Some([f32::NAN, 0.0]);
        assert_eq!(
            w.start_size(),
            DEFAULT_WINDOW_SIZE,
            "smaller than the minimum"
        );
        assert_eq!(w.start_position(), None);
        w.position = Some([5.0e6, 0.0]);
        assert_eq!(w.start_position(), None);
        w.reset();
        assert_eq!(w.panes, []);
        assert_eq!(w.start_size(), DEFAULT_WINDOW_SIZE);
        assert_eq!(
            w.other["dock_v2"],
            json!([1, 2]),
            "reset keeps unknown keys"
        );
        let _ = std::fs::remove_dir_all(d);
    }

    /// MW-5: remembered secondary windows per project survive a restart, keep unknown keys and
    /// unknown window kinds, drop only broken fields, and stay bounded to the last 20 projects.
    #[test]
    fn project_windows_survive_a_restart_with_unknown_keys_and_bound_to_20() {
        let d = dir("project_windows");
        std::fs::write(
            d.join(FILE),
            r#"{
                "version": 1,
                "window": {
                    "future_window_key": "keep",
                    "projects": {
                        "/tmp/future.novaplot": {
                            "future_project_key": 42,
                            "last_used": 3,
                            "windows": [
                                {
                                    "kind": "canvas",
                                    "folder": "Report/Ch2",
                                    "rect": [100.0, 80.0, 900.0, 640.0],
                                    "fullscreen": false,
                                    "future_win_key": [1, 2]
                                },
                                {
                                    "kind": "presentation",
                                    "doc": 7,
                                    "rect": "bad",
                                    "fullscreen": true,
                                    "monitor": "HDMI-1"
                                },
                                {
                                    "kind": 123
                                }
                            ]
                        },
                        "/tmp/broken.novaplot": "not an object"
                    }
                }
            }"#,
        )
        .unwrap();

        let mut s = PrefsStore::open(&d);
        let w = &s.get().window;
        assert_eq!(w.other["future_window_key"], json!("keep"));
        assert!(!w.projects.contains_key(Path::new("/tmp/broken.novaplot")));
        let entry = &w.projects[Path::new("/tmp/future.novaplot")];
        assert_eq!(entry.other["future_project_key"], json!(42));
        assert_eq!(
            entry.windows.len(),
            2,
            "broken kind entry dropped, valid kept"
        );
        assert_eq!(entry.windows[0].kind, SavedWindowKind::Canvas);
        assert_eq!(entry.windows[0].folder.as_deref(), Some("Report/Ch2"));
        assert_eq!(entry.windows[0].other["future_win_key"], json!([1, 2]));
        assert_eq!(
            entry.windows[1].kind,
            SavedWindowKind::Other("presentation".into())
        );
        assert_eq!(entry.windows[1].rect, None, "broken rect dropped");
        assert!(entry.windows[1].fullscreen);
        assert_eq!(entry.windows[1].other["monitor"], json!("HDMI-1"));

        // Round-trip through flush + reopen preserves every unknown key.
        s.edit(|p| p.wheel_zooms_data = true);
        s.flush().unwrap();
        let raw = file_json(&d);
        let reopened = PrefsStore::open(&d);
        assert_eq!(reopened.get().window.projects, s.get().window.projects);
        assert_eq!(
            raw["window"]["projects"]["/tmp/future.novaplot"]["future_project_key"],
            json!(42)
        );
        assert_eq!(
            raw["window"]["projects"]["/tmp/future.novaplot"]["windows"][1]["kind"],
            json!("presentation")
        );
        assert_eq!(
            raw["window"]["projects"]["/tmp/future.novaplot"]["windows"][1]["monitor"],
            json!("HDMI-1")
        );

        // Bounding to the last 20 projects: touch `/tmp/p0.novaplot` before inserting 20 more
        // so `/tmp/p1.novaplot` (the oldest untouched) is evicted and `/tmp/p0.novaplot` stays.
        let mut wl = WindowLayout::default();
        for i in 0..20 {
            wl.set_project_windows(
                Path::new(&format!("/tmp/p{i}.novaplot")),
                vec![SavedWindow {
                    kind: SavedWindowKind::Canvas,
                    folder: Some(String::new()),
                    doc: None,
                    rect: Some([10.0, 20.0, 500.0, 400.0]),
                    size: None,
                    fullscreen: false,
                    other: Map::new(),
                }],
            );
        }
        assert_eq!(wl.projects.len(), PROJECTS_MAX);
        // Refresh p0 so p1 becomes the oldest.
        wl.set_project_windows(
            Path::new("/tmp/p0.novaplot"),
            wl.project_windows(Path::new("/tmp/p0.novaplot")).to_vec(),
        );
        wl.set_project_windows(
            Path::new("/tmp/p20.novaplot"),
            vec![SavedWindow {
                kind: SavedWindowKind::Document,
                folder: None,
                doc: Some(novaplot_core::DocId(5)),
                rect: Some([30.0, 40.0, 600.0, 500.0]),
                size: None,
                fullscreen: true,
                other: Map::new(),
            }],
        );
        assert_eq!(wl.projects.len(), PROJECTS_MAX);
        assert!(!wl.projects.contains_key(Path::new("/tmp/p1.novaplot")));
        assert!(wl.projects.contains_key(Path::new("/tmp/p0.novaplot")));
        assert!(wl.projects.contains_key(Path::new("/tmp/p20.novaplot")));

        // `reset_for` forgets only the named project.
        wl.reset_for(Some(Path::new("/tmp/p0.novaplot")));
        assert!(!wl.projects.contains_key(Path::new("/tmp/p0.novaplot")));
        assert!(wl.projects.contains_key(Path::new("/tmp/p20.novaplot")));

        let _ = std::fs::remove_dir_all(d);
    }

    /// QOL-23: a new graph gets the chosen font family and size; texts keep their sizes
    /// relative to each other.
    #[test]
    fn new_graphs_get_the_chosen_font() {
        let built_in = novaplot_plot::Graph::default();
        let mut g = built_in.clone();
        Preferences::default().style_new_graph(&mut g);
        assert_eq!(g, built_in, "the built-in settings change nothing");
        let p = Preferences {
            graph_font: "Serif".into(),
            graph_font_size: 12.0,
            ..Preferences::default()
        };
        p.style_new_graph(&mut g);
        assert_ne!(g, built_in);
        let fonts = |g: &novaplot_plot::Graph| {
            let mut out = Vec::new();
            fn walk(v: &Json, out: &mut Vec<(String, f64)>) {
                match v {
                    Json::Object(m) if m.contains_key("markup") && m.contains_key("family") => {
                        out.push((
                            m["family"].as_str().unwrap().to_owned(),
                            m["size"].as_f64().unwrap(),
                        ));
                    }
                    Json::Object(m) => m.values().for_each(|x| walk(x, out)),
                    Json::Array(a) => a.iter().for_each(|x| walk(x, out)),
                    _ => {}
                }
            }
            walk(&serde_json::to_value(g).unwrap(), &mut out);
            out
        };
        let (before, after) = (fonts(&built_in), fonts(&g));
        assert!(!before.is_empty());
        assert_eq!(before.len(), after.len());
        for ((_, a), (family, b)) in before.iter().zip(&after) {
            assert_eq!(family, "Serif");
            assert!((b - a * 1.2).abs() < 1e-9, "{a} → {b}");
        }
    }

    #[test]
    fn in_memory_store_writes_nothing_and_changes_are_saved_after_a_delay() {
        let mut s = PrefsStore::in_memory();
        s.set("wheel_zooms_data", Value::Bool(true)).unwrap();
        assert!(matches!(s.tick(), Ok(Some(_))), "waits for the save delay");
        s.flush().unwrap();
        assert!(s.get().wheel_zooms_data);
        assert_eq!(s.tick(), Ok(None));

        let mut p = Preferences::default();
        for i in 0..15 {
            p.add_recent(Path::new(&format!("/tmp/{i}.novaplot")));
        }
        p.add_recent(Path::new("/tmp/9.novaplot"));
        assert_eq!(p.recent_files.len(), RECENT_MAX);
        assert_eq!(p.recent_files[0], PathBuf::from("/tmp/9.novaplot"));
        assert!(p.recent_existing().is_empty());
        // Every setting has a label and a help text for the preferences page.
        for spec in p.type_schema().props {
            assert!(
                !spec.label.is_empty() && !spec.help.is_empty(),
                "{}",
                spec.key
            );
        }
    }
}
