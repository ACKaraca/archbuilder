//! Tags and dimensions that lost the element they belong to.

use std::collections::BTreeSet;

use arc_base::ObjectId;
use arc_doc::Snapshot;
use archbuilder_model::annotation::{self, Anchor, Annotation, Kind, Role, Style};
use serde_json::{Value, json};

use super::ids;
use crate::agent::tools::Toolbox;

/// The anchor as a parameter; none for one on the outline of an element in a section or elevation.
pub(super) fn anchor(a: &Anchor) -> Option<Value> {
    let role = match a.role {
        Role::Free => return Some(json!({ "role": "free", "at": a.at })),
        Role::Start => "start",
        Role::End => "end",
        Role::FaceLeftStart => "face_left_start",
        Role::FaceRightStart => "face_right_start",
        Role::FaceLeftEnd => "face_left_end",
        Role::FaceRightEnd => "face_right_end",
        Role::Insertion => "insertion",
        Role::Crossing => "crossing",
        Role::GridStart => "grid_start",
        Role::GridEnd => "grid_end",
        Role::Level => "level",
        Role::Sill => "sill",
        Role::Head => "head",
        _ => return None,
    };
    let mut out = json!({ "role": role, "object": a.object?.to_string(), "at": a.at });
    if let Some(other) = a.other {
        out["other"] = json!(other.to_string());
    }
    Some(out)
}

/// The chain without the anchors that are gone, when two or more are left.
fn rest(snapshot: &Snapshot, view: ObjectId, a: &Annotation) -> Option<Value> {
    let style = match (a.kind, a.style) {
        (Kind::Dimension, Style::Aligned) => "aligned",
        (Kind::Dimension, Style::Linear) => "linear",
        _ => return None,
    };
    let left: Vec<Value> = a
        .anchors
        .iter()
        .filter(|a| annotation::resolve(snapshot, a).is_some())
        .map(anchor)
        .collect::<Option<_>>()?;
    // Free points alone measure nothing.
    let measures = left.iter().any(|a| a["role"] != "free");
    (left.len() > 1 && measures).then(|| {
        json!({
            "view": view.to_string(), "anchors": left, "style": style,
            "rotation": a.rotation, "offset": a.offset,
        })
    })
}

impl Toolbox<'_> {
    /// Removes the tags and dimensions whose element is gone since `before`; a chain keeps the
    /// points that are still there. Those that were orphaned before stay, and so do those out of
    /// reach. Gives how many were removed or shortened.
    pub(in crate::agent) fn drop_orphans(&mut self, before: &Snapshot) -> usize {
        let snapshot = self.workspace.snapshot();
        let mut now = annotation::orphans(&snapshot);
        if now.is_empty() {
            return 0;
        }
        let old: BTreeSet<ObjectId> = annotation::orphans(before).iter().map(|e| e.id).collect();
        // A note keeps its text without the thing it points at.
        now.retain(|e| !old.contains(&e.id) && e.annotation.kind != Kind::Text);
        let gone: Vec<ObjectId> = now.iter().map(|e| e.id).collect();
        if gone.is_empty() {
            return 0;
        }
        let done = self.attempt(|t| {
            for entry in &now {
                if let Some(params) = rest(&snapshot, entry.view, &entry.annotation) {
                    t.act("archbuilder.annotation.dimension", params)?;
                }
            }
            t.act(
                "archbuilder.annotation.delete",
                json!({ "annotations": ids(&gone) }),
            )
        });
        if done.is_ok() { gone.len() } else { 0 }
    }
}
