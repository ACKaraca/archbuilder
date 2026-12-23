//! Tags and dimensions that lost the element they belong to, and the marks and tags of new doors
//! and windows.

use std::collections::{BTreeMap, BTreeSet};

use arc_base::ObjectId;
use arc_doc::Snapshot;
use archbuilder_model::annotation::{self, Anchor, Annotation, Kind, Role, Style};
use archbuilder_model::view::{self, PlanView};
use archbuilder_model::{spatial, types};
use serde_json::{Value, json};

use super::ids;
use super::layout::{Layout, P, inside, length, plus, sub, unit};
use crate::agent::tools::Toolbox;
use crate::outside::{self, floor_outline};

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

/// How far the middle of a mark of a door or a window stands from it, across and along the wall,
/// in meters of the sheet.
const PLACES: [P; 4] = [
    [0.009, 0.004],
    [0.009, -0.004],
    [0.014, 0.0],
    [0.014, 0.008],
];

/// The mark after the last of the doors or windows on the storey of `wall`, as `D108` after
/// `D107`; none where they have no such marks.
pub(super) fn next_mark(snapshot: &Snapshot, wall: ObjectId, key: &str) -> Option<String> {
    let storey = spatial::get(snapshot, wall)?.header.owner?;
    let mut last: BTreeMap<String, (usize, u32, usize)> = BTreeMap::new();
    for wall in spatial::children(snapshot, types::WALL, storey) {
        for item in spatial::children(snapshot, key, wall.id) {
            let name = types::text(&item.values, 0).unwrap_or_default();
            let digits = name.trim_start_matches(char::is_alphabetic);
            let head = &name[..name.len() - digits.len()];
            let Some(number) = digits.parse().ok().filter(|_| digits.len() >= 3) else {
                continue;
            };
            let series = last.entry(head.to_owned()).or_insert((0, 0, 0));
            *series = (series.0 + 1, series.1.max(number), digits.len());
        }
    }
    let (head, (_, number, digits)) = last.into_iter().max_by_key(|(_, s)| s.0)?;
    Some(format!("{head}{:0digits$}", number.checked_add(1)?))
}

impl Toolbox<'_> {
    /// Tags the doors and windows that are new since `before` in the plans that tag the others.
    pub(super) fn tag_new(&mut self, before: &Snapshot) -> Result<(), String> {
        let now = self.workspace.snapshot();
        let opening = |s: &Snapshot, id| {
            matches!(
                spatial::type_of(s, id).as_deref(),
                Some(types::DOOR | types::WINDOW)
            )
        };
        // The wall around the plot is not in the plans that have tags.
        let fence: BTreeSet<ObjectId> = outside::all(&now)
            .into_iter()
            .filter(|o| o.kind == outside::Kind::BoundaryWall)
            .flat_map(|o| o.parts)
            .collect();
        for object in spatial::objects(before, types::PLAN_VIEW) {
            let tags: Vec<_> = annotation::of_view(before, object.id)
                .into_iter()
                .filter(|e| e.annotation.kind == Kind::Tag)
                .filter_map(|e| Some((e.annotation.anchors.first()?.object?, e.annotation)))
                .filter(|(of, _)| opening(before, *of))
                .collect();
            let (Some((_, like)), Some((storey, ..)), Some(scale)) = (
                tags.first(),
                view::levels_of(&now, &object),
                PlanView::from_values(&object.values).map(|v| v.scale),
            ) else {
                continue;
            };
            let layout = Layout::without(&now, storey, &BTreeSet::new());
            let mut taken: Vec<P> = tags
                .iter()
                .filter_map(|(_, a)| {
                    Some(plus(
                        annotation::resolve(&now, a.anchors.first()?)?,
                        a.position?,
                        1.0,
                    ))
                })
                .collect();
            for item in &layout.hosted {
                if spatial::get(before, item.id).is_some()
                    || !opening(&now, item.id)
                    || fence.contains(&item.wall)
                {
                    continue;
                }
                let wall = layout.wall(item.wall);
                let Some((wall, [x, y])) = wall.and_then(|w| Some((w, unit(sub(w.end, w.start))?)))
                else {
                    continue;
                };
                // Outside when it is in a facade.
                let mut away = [-y, x];
                let beyond = plus(item.at, away, wall.thickness + 0.3);
                if layout.regions.iter().any(|r| inside(&r.polygon, beyond)) {
                    away = [y, -x];
                }
                let to = |[a, b]: P| plus(plus([0.0; 2], away, a * scale), [x, y], b * scale);
                let free = |o: &P| {
                    let at = plus(item.at, *o, 1.0);
                    taken.iter().all(|t| length(sub(*t, at)) > 0.008 * scale)
                };
                let offset = PLACES.map(to).into_iter().find(free);
                let offset = offset.unwrap_or_else(|| to(PLACES[0]));
                taken.push(plus(item.at, offset, 1.0));
                self.act(
                    "archbuilder.annotation.tag",
                    json!({
                        "view": object.id.to_string(), "element": item.id.to_string(),
                        "offset": offset,
                        "mark_only": like.text.as_deref() == Some(annotation::TAG_MARK),
                    }),
                )?;
            }
        }
        Ok(())
    }

    /// A dimension that shows every opening and crossing wall of its wall goes on doing so when
    /// they change. Of two that say the same the one nearer to the wall is that chain.
    pub(super) fn whole_chains(&mut self, before: &Snapshot) -> Result<(), String> {
        let now = self.workspace.snapshot();
        let key = |a: &Anchor| (a.role, a.object, a.other);
        let chain = |s: &Snapshot, wall| -> Option<Vec<_>> {
            Some(
                annotation::wall_chain(s, wall, true, true)?
                    .iter()
                    .map(key)
                    .collect(),
            )
        };
        let mut found: BTreeMap<(ObjectId, ObjectId), (f64, ObjectId)> = BTreeMap::new();
        let views = spatial::objects(before, types::PLAN_VIEW);
        for entry in views.iter().flat_map(|v| annotation::of_view(before, v.id)) {
            let a = &entry.annotation;
            let start = a.anchors.iter().find(|a| a.role == Role::Start);
            let (Some(wall), offset) = (start.and_then(|a| a.object), a.offset) else {
                continue;
            };
            if a.kind != Kind::Dimension
                || a.style != Style::Aligned
                || a.text.is_some()
                || spatial::get(&now, entry.id).is_none()
            {
                continue;
            }
            let was = chain(before, wall);
            if was != Some(a.anchors.iter().map(key).collect()) {
                continue;
            }
            // Without a wall there is nothing left to measure: that is an orphan.
            if chain(&now, wall).is_none_or(|is| Some(is) == was) {
                continue;
            }
            let near = found
                .entry((entry.view, wall))
                .or_insert((offset, entry.id));
            if offset.abs() < near.0.abs() {
                *near = (offset, entry.id);
            }
        }
        for ((view, wall), (offset, old)) in found {
            self.act(
                "archbuilder.annotation.delete",
                json!({ "annotations": ids(&[old]) }),
            )?;
            self.act(
                "archbuilder.annotation.wall_dimension",
                json!({ "view": view.to_string(), "wall": wall.to_string(), "offset": offset }),
            )?;
        }
        Ok(())
    }

    /// Dimensions between free points on the corners of a slab beside the house follow the slab,
    /// and go with it.
    pub(super) fn loose_dimensions(&mut self, before: &Snapshot) -> Result<(), String> {
        let now = self.workspace.snapshot();
        let slabs: Vec<(Vec<P>, Option<Vec<P>>)> = outside::parts(before)
            .into_iter()
            .filter_map(|id| Some((floor_outline(before, id)?, floor_outline(&now, id))))
            .filter(|(was, is)| is.as_ref() != Some(was))
            .collect();
        if slabs.is_empty() {
            return Ok(());
        }
        let mut gone = Vec::new();
        let views = spatial::objects(before, types::PLAN_VIEW);
        let entries = views.iter().flat_map(|v| annotation::of_view(before, v.id));
        for entry in entries {
            let a = &entry.annotation;
            let free = a.anchors.iter().all(|a| a.role == Role::Free);
            if a.kind != Kind::Dimension || !free || spatial::get(&now, entry.id).is_none() {
                continue;
            }
            let corners = |slab: &[P]| -> Option<Vec<usize>> {
                let on = |p: P| slab.iter().position(|q| length(sub(*q, p)) < 1e-3);
                a.anchors.iter().map(|a| on(a.at)).collect()
            };
            let found = slabs
                .iter()
                .find_map(|(was, is)| Some((corners(was)?, is.as_ref())));
            let Some((corners, slab)) = found else {
                continue;
            };
            let points: Option<Vec<Value>> = slab.and_then(|s| {
                let at = |k: &usize| s.get(*k).map(|p| json!({ "role": "free", "at": p }));
                corners.iter().map(at).collect()
            });
            if let Some(points) = points {
                let style = if a.style == Style::Linear {
                    "linear"
                } else {
                    "aligned"
                };
                self.act(
                    "archbuilder.annotation.dimension",
                    json!({
                        "view": entry.view.to_string(), "anchors": points, "style": style,
                        "rotation": a.rotation, "offset": a.offset,
                    }),
                )?;
            }
            gone.push(entry.id);
        }
        if gone.is_empty() {
            return Ok(());
        }
        self.act(
            "archbuilder.annotation.delete",
            json!({ "annotations": ids(&gone) }),
        )
        .map(|_| ())
    }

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
