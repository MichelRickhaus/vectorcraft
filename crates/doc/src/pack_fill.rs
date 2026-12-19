//! Live fills of a shape with copies (Object › Plug-ins › Arrange Tools › Fill Shape with Copies,
//! `addon.packFill.*`): a group whose first child is a hidden group of the art the copies are made
//! of ([`PIECES`]), then the shape, then the copies (or a clip group of them cut by the shape). The
//! group keeps the settings it was made with, so changing one makes the copies again from the
//! pieces and the shape as they are now. The copies are ordinary objects for every renderer and
//! exporter, and the hidden pieces draw nowhere.
use serde::{Deserialize, Serialize};

use crate::node::{Node, NodeKind};

/// Name given to the hidden group of pieces, the first child of a live fill (a label only).
pub const PIECES: &str = "Fill Pieces";

/// The settings of a live fill ([`crate::NodeExtras::pack_fill`]).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PackFillSpec {
    /// `addon.packFill.make`'s params the copies were made with, each one given (no `container`).
    pub params: serde_json::Value,
}

impl Node {
    /// The settings of a live fill: a group with them whose first child is its group of pieces.
    pub fn pack_fill(&self) -> Option<&PackFillSpec> {
        let spec = self.extras().pack_fill.as_deref()?;
        let NodeKind::Group { children, clip: false } = &self.kind else { return None };
        let first = children.first()?;
        // The settings mark the fill; the pieces group's name is only its label, which a rename may change.
        (matches!(first.kind, NodeKind::Group { .. }) && children.len() >= 2).then_some(spec)
    }
}
