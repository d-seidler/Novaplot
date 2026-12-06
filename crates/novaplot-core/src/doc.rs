//! Identity of documents (sheets and graphs): a [`DocId`] that stays the same across rename,
//! reorder, undo and save/load, and the folder a document is filed in.
//!
//! Each collection has a file and UI order independent of document identity. Anything that must
//! keep pointing at a document while others are added, removed or renamed (tabs, report links,
//! operation records) stores its id instead (ARCHITECTURE.md §2.1).

use serde::{Deserialize, Serialize};

/// The id of a document, unique within its project. `0` means "not assigned yet": a document
/// made with `Default` gets its id when it is added to a project (the project assigns the
/// next free one).
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
#[serde(transparent)]
pub struct DocId(pub u64);

impl DocId {
    /// Whether no id was assigned yet.
    pub fn is_unset(&self) -> bool {
        self.0 == 0
    }
}

impl std::fmt::Display for DocId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// Identity and filing of a document: its id and its folder.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct DocInfo {
    /// The document's id.
    #[serde(skip_serializing_if = "DocId::is_unset")]
    pub id: DocId,
    /// Folder path with `/` between levels (`"Sample A/raw"`); empty for the top level.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub folder: String,
    /// Where the document's frame is on the workspace canvas of its folder; `None` until it
    /// is placed (ARCHITECTURE.md §5.8). Only the first sheet of a workbook has one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub frame: Option<Frame>,
    /// The other folders the document is shown in as a reference (the same document, not a
    /// copy), each with its own frame; `folder` stays its home. A document appears at most
    /// once per folder. As with `frame`, only the first sheet of a workbook has them
    /// (`docs/design/data-flow.md`).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub also: Vec<Placement>,
}

impl DocInfo {
    /// Whether nothing is set (no id, top level, no frame, no references).
    pub fn is_empty(&self) -> bool {
        self.id.is_unset() && self.folder.is_empty() && self.frame.is_none() && self.also.is_empty()
    }

    /// The reference of the document in `folder`, if it has one there.
    pub fn placement(&self, folder: &str) -> Option<&Placement> {
        self.also.iter().find(|p| p.folder == folder)
    }

    /// Whether the document is shown in `folder`: its home or a reference.
    pub fn is_shown_in(&self, folder: &str) -> bool {
        self.folder == folder || self.placement(folder).is_some()
    }
}

/// A reference of a document in a folder other than its home: the folder and the frame the
/// document has on that folder's canvas (`None` until it is placed).
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct Placement {
    /// Folder path with `/` between levels; empty for the top level.
    pub folder: String,
    /// The document's frame on the canvas of `folder`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub frame: Option<Frame>,
}

/// A document's window on the workspace canvas of its folder.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct Frame {
    /// Left, top, width and height in canvas units (points at zoom 100 %).
    pub rect: [i32; 4],
    /// Normal, minimised, maximised or hidden.
    #[serde(skip_serializing_if = "FrameState::is_normal")]
    pub state: FrameState,
    /// Stacking order: a frame with a larger `z` is drawn above one with a smaller.
    pub z: u32,
}

impl Frame {
    /// Smallest frame width and height in canvas units.
    pub const MIN_SIZE: [i32; 2] = [200, 120];
}

const COORDINATE: crate::props::PropKind = crate::props::PropKind::Int {
    min: i32::MIN as i64,
    max: i32::MAX as i64,
};

crate::inspectable!(Frame, "Frame", "Position and size of a document on this folder's canvas.", {
    essentials ["x", "y", "width", "height"]
    props {
        x: "Left", "Left edge of the document frame at 100 % canvas zoom.", kind = COORDINATE, get = |f: &Frame| i64::from(f.rect[0]), set = |f: &mut Frame, x: i64| f.rect[0] = x as i32, int_suffix = " pt", section = Layout;
        y: "Top", "Top edge of the document frame at 100 % canvas zoom.", kind = COORDINATE, get = |f: &Frame| i64::from(f.rect[1]), set = |f: &mut Frame, y: i64| f.rect[1] = y as i32, int_suffix = " pt", section = Layout;
        width: "Width", "Width of the document frame at 100 % canvas zoom.", kind = crate::props::PropKind::Int { min: Frame::MIN_SIZE[0] as i64, max: i32::MAX as i64 }, get = |f: &Frame| i64::from(f.rect[2]), set = |f: &mut Frame, w: i64| f.rect[2] = w as i32, int_suffix = " pt", section = Layout;
        height: "Height", "Height of the document frame at 100 % canvas zoom.", kind = crate::props::PropKind::Int { min: Frame::MIN_SIZE[1] as i64, max: i32::MAX as i64 }, get = |f: &Frame| i64::from(f.rect[3]), set = |f: &mut Frame, h: i64| f.rect[3] = h as i32, int_suffix = " pt", section = Layout;
    }
    children {}
    lists {}
});

/// How a document's frame is shown.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FrameState {
    /// At its place and size.
    #[default]
    Normal,
    /// Only the title bar, in a row along the bottom of the view.
    Minimized,
    /// Fills the visible canvas area.
    Maximized,
    /// Closed: the document stays in the project but is not shown.
    Hidden,
}

impl FrameState {
    /// Whether this is [`FrameState::Normal`].
    pub fn is_normal(&self) -> bool {
        *self == FrameState::Normal
    }

    /// The state's name as used in files and by AI clients (`"normal"`, `"minimized"`, …).
    pub fn name(&self) -> &'static str {
        match self {
            FrameState::Normal => "normal",
            FrameState::Minimized => "minimized",
            FrameState::Maximized => "maximized",
            FrameState::Hidden => "hidden",
        }
    }

    /// The state named `name` (see [`FrameState::name`]).
    pub fn from_name(name: &str) -> Option<Self> {
        [
            FrameState::Normal,
            FrameState::Minimized,
            FrameState::Maximized,
            FrameState::Hidden,
        ]
        .into_iter()
        .find(|s| s.name() == name)
    }
}

/// `folder` in its normal form: levels separated by one `/`, no `/` at either end, no empty
/// levels, each level trimmed.
pub fn normalize_folder(folder: &str) -> String {
    folder
        .split(['/', '\\'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("/")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_and_folders_serialize_compactly() {
        let empty = DocInfo::default();
        assert!(empty.is_empty());
        assert_eq!(serde_json::to_string(&empty).unwrap(), "{}");
        let mut d = DocInfo {
            id: DocId(7),
            folder: "Sample A/raw".into(),
            frame: None,
            also: Vec::new(),
        };
        let json = serde_json::to_string(&d).unwrap();
        assert_eq!(json, r#"{"id":7,"folder":"Sample A/raw"}"#);
        assert_eq!(serde_json::from_str::<DocInfo>(&json).unwrap(), d);
        assert_eq!(DocId(3).to_string(), "3");

        d.frame = Some(Frame {
            rect: [10, -20, 640, 440],
            state: FrameState::Minimized,
            z: 3,
        });
        let json = serde_json::to_string(&d).unwrap();
        assert_eq!(
            json,
            r#"{"id":7,"folder":"Sample A/raw","frame":{"rect":[10,-20,640,440],"state":"minimized","z":3}}"#
        );
        assert_eq!(serde_json::from_str::<DocInfo>(&json).unwrap(), d);
        let normal = r#"{"frame":{"rect":[0,0,1,1],"z":0}}"#;
        let n: DocInfo = serde_json::from_str(normal).unwrap();
        assert_eq!(n.frame.unwrap().state, FrameState::Normal);
        assert_eq!(FrameState::from_name("hidden"), Some(FrameState::Hidden));
        assert_eq!(FrameState::from_name("x"), None);
    }

    #[test]
    fn references_serialize_only_when_present() {
        let mut d = DocInfo {
            id: DocId(2),
            folder: "raw".into(),
            ..Default::default()
        };
        assert!(d.is_shown_in("raw") && !d.is_shown_in("Ch1"));
        d.also.push(Placement {
            folder: "Ch1".into(),
            frame: None,
        });
        assert!(!d.is_empty());
        assert!(d.is_shown_in("Ch1"));
        assert_eq!(d.placement("Ch1").unwrap().folder, "Ch1");
        let json = serde_json::to_string(&d).unwrap();
        assert_eq!(json, r#"{"id":2,"folder":"raw","also":[{"folder":"Ch1"}]}"#);
        assert_eq!(serde_json::from_str::<DocInfo>(&json).unwrap(), d);
    }

    #[test]
    fn folders_are_normalized() {
        assert_eq!(normalize_folder(" /Sample A// raw /"), "Sample A/raw");
        assert_eq!(normalize_folder("a\\b"), "a/b");
        assert_eq!(normalize_folder("  "), "");
    }
}
