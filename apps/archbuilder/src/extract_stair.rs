//! What the viewport draws for a stair: the solids of its runs and its landing, shaded in a
//! concrete gray, and the bars of its railings in a darker tone, all derived from the record and
//! the levels ([`archbuilder_model::stair::Placed`]). A change of a level or a storey extracts
//! every stair again ([`dependents`]); a change of a stair extracts the floors again, as their
//! shaft openings follow it.

use arc_base::{Cancel, Color, ObjectId, Result};
use arc_doc::events::Changes;
use arc_doc::{Object, Snapshot};
use arc_gpu::Extraction;
use archbuilder_model::material::element_material;
use archbuilder_model::spatial;
use archbuilder_model::stair::Placed;
use archbuilder_model::stair_frame::Build;
use archbuilder_model::types::{FLOOR, LEVEL, STAIR, STOREY};

use crate::material_panel::cover_solids;

/// The color of a stair's concrete (linear RGB): a warm light gray.
pub const COLOR: Color = Color {
    r: 0.72,
    g: 0.70,
    b: 0.66,
    a: 1.0,
};

/// The color of beams and treads without a material: timber.
const TIMBER: Color = Color {
    r: 0.40,
    g: 0.22,
    b: 0.09,
    a: 1.0,
};

/// The color of the railings: a dark steel gray.
pub const RAILING: Color = Color {
    r: 0.25,
    g: 0.27,
    b: 0.30,
    a: 1.0,
};

/// The extraction of a stair: one mesh per run, landing, rail bar and post.
///
/// # Errors
/// The solid kernel's errors for a record it cannot make a solid of; the shell shows the stair as
/// failed to extract. A stair without a layout (no level above) draws nothing.
pub fn extract_stair(snapshot: &Snapshot, object: &Object, cancel: &Cancel) -> Result<Extraction> {
    let Some(placed) = Placed::of(snapshot, object) else {
        return Ok(Extraction::default());
    };
    let Ok(layout) = &placed.layout else {
        return Ok(Extraction::default());
    };
    let mut extraction = Extraction::default();
    let [solids, boards] = if layout.stair.build.framed() {
        layout.framed_solids(placed.base)?
    } else {
        [layout.solids(placed.base)?, Vec::new()]
    };
    let rails = layout.railing_solids(placed.base)?;
    let material = element_material(snapshot, STAIR, object);
    // The usual color of a stair of members is the one of timber, unless its material says else.
    let color = if layout.stair.build.framed() {
        TIMBER
    } else {
        COLOR
    };
    let treads = Build::treads_of(&object.values, &material);
    for (look, solids) in [
        ((material.as_str(), color), solids),
        ((treads, color), boards),
        (("", RAILING), rails),
    ] {
        cover_solids(
            &mut extraction,
            snapshot,
            look,
            &solids,
            placed.base,
            cancel,
        )?;
    }
    Ok(extraction)
}

/// The objects to extract again after a commit: every stair when a level or a storey changed
/// (the height follows them), and every floor when a stair changed or went (its shaft opening).
#[must_use]
pub fn dependents(snapshot: &Snapshot, changes: &Changes) -> Vec<ObjectId> {
    let Changes::Listed(by_type) = changes else {
        return Vec::new();
    };
    let mut levels = false;
    let mut stairs = false;
    for (key, group) in by_type {
        let any = !(group.created.is_empty()
            && group.modified.is_empty()
            && group.recreated.is_empty()
            && group.deleted.is_empty());
        match key.as_str() {
            LEVEL | STOREY => levels |= any,
            STAIR => stairs |= any,
            _ => {}
        }
    }
    let mut out = Vec::new();
    if levels {
        out.extend(spatial::objects(snapshot, STAIR).iter().map(|o| o.id));
    }
    if stairs || levels {
        out.extend(spatial::objects(snapshot, FLOOR).iter().map(|o| o.id));
    }
    out
}
