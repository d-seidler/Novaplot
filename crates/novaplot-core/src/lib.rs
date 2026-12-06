//! Data model, commands, undo/redo, dependency graph, project I/O.
//!
//! See `docs/ARCHITECTURE.md` §2. Implemented so far:
//!
//! - [`props`]: the property system every editable object implements ([`props::Inspect`]).
//! - [`Color`]: sRGB colour used throughout the document model.
//! - [`doc`]: identity and folder of documents ([`DocId`], [`DocInfo`]).
//! - [`style`]: styles as data, the changed property values of an object tree ([`style::Style`]).
//! - [`sheet_view`]: properties of the sheet display model (number format, frozen panes).
//! - [`deps`]: reactive dependency graph with dirty propagation, recalculation modes and cycle
//!   detection ([`DepGraph`]).

pub mod color;
pub mod deps;
pub mod doc;
pub mod props;
pub mod sheet_view;
pub mod style;

pub use color::Color;
pub use deps::DepGraph;
pub use doc::{DocId, DocInfo};
