//! The roof of a building made again in another shape.

use std::collections::BTreeMap;

use arc_base::ObjectId;
use arc_doc::Snapshot;
use archbuilder_model::annotation::{self, Anchor, Annotation, Role};
use archbuilder_model::roof::Roof;
use archbuilder_model::{cleanup, element_type, floor, layered, spatial, types, validate, view};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use super::layout::{P, Side, axis, bounds, dot, inside, length, local, plus, sub, unit, world};
use super::{id_of, ids, round};
use crate::agent::Answer;
use crate::agent::tools::{Toolbox, read, tool};
use crate::catalog::Catalog;
use crate::docs::RoofNote;
use crate::emit::{falls, halves};
use crate::geom::{Mm, Rect, meters, mm};
use crate::outside;
use crate::plan;
use crate::provider::Tool;

/// The height of the low walls around a flat roof.
const PARAPET: f64 = 0.7;
/// The least slope the model has, for a flat roof.
const FLAT: f64 = 1.0;
/// How far a gable wall goes down into the slab: at its ends the roof comes down to the level.
const FOOT: f64 = 0.05;
/// Parts of the outline smaller than this get no roof of their own, in square meters.
const SMALL: f64 = 1.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
enum Shape {
    Flat,
    Gable,
    Hip,
    /// One slope over the whole building.
    Shed,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ReplaceRoof {
    /// The new shape.
    shape: Shape,
    /// The pitch in degrees; that of the old roof when absent, else a usual one.
    #[serde(default)]
    pitch: Option<f64>,
    /// With `gable`: a side with a gable, the other one is across; the short sides, or the ends of
    /// the wings, when absent.
    /// With `shed`: the high side.
    #[serde(default)]
    side: Option<Side>,
    /// How far the roof goes beyond the walls, in meters.
    #[serde(default)]
    overhang: Option<f64>,
    /// The building, by name or identifier, when there are several.
    #[serde(default)]
    building: Option<String>,
}

pub(super) fn tools() -> Vec<Tool> {
    vec![tool::<ReplaceRoof>(
        "replace_roof",
        "Replaces the roof of a building by a flat, gable, hip or shed roof over the outline of \
         its highest storey, with the walls that belong to it: gables, or low walls around a flat \
         roof.",
    )]
}

/// The loop without points on a straight line or on top of each other.
fn cleaned(points: &[P]) -> Vec<P> {
    let mut out = points.to_vec();
    loop {
        let n = out.len();
        let extra = (0..n).find(|k| {
            let (a, b, c) = (out[(k + n - 1) % n], out[*k], out[(k + 1) % n]);
            match (unit(sub(b, a)), unit(sub(c, b))) {
                (Some(u), Some(v)) => {
                    (u[0] * v[1] - u[1] * v[0]).abs() < 1e-3 || length(sub(b, a)) < 2e-3
                }
                _ => true,
            }
        });
        match extra {
            Some(k) if n > 3 => {
                out.remove(k);
            }
            _ => return out,
        }
    }
}

/// The outline of a storey at the outer faces of its walls, counterclockwise; one for each part
/// that stands by itself.
pub(super) fn footprints(toolbox: &Toolbox<'_>, storey: ObjectId) -> Vec<Vec<P>> {
    let snapshot = toolbox.workspace.snapshot();
    let layout = toolbox.layout(storey);
    let walls = spatial::walls(&snapshot, storey);
    let beside = outside::parts(&snapshot);
    let loops = walls
        .iter()
        .filter(|w| !beside.contains(&w.id))
        .flat_map(|w| cleanup::wall_outline(&snapshot, w))
        .chain(layout.regions.iter().map(|r| r.polygon.clone()));
    let polys: Vec<layered::Poly> = loops
        .map(|points| layered::Poly {
            wall: 0,
            layer: 0,
            function: element_type::Function::Structure,
            core: true,
            points,
        })
        .collect();
    let mut out: Vec<Vec<P>> = layered::outline(&polys)
        .iter()
        .map(|l| {
            let mut l = cleaned(l);
            if floor::signed_area(&l) < 0.0 {
                l.reverse();
            }
            l
        })
        .filter(|l| l.len() > 2 && floor::signed_area(l) > SMALL)
        .collect();
    out.sort_by(|a, b| floor::signed_area(b).total_cmp(&floor::signed_area(a)));
    out
}

fn roof_told(done: &Value) -> Value {
    json!({
        "roof": done["roof"],
        "area": done["area"].as_f64().map(round),
        "highest_point": done["top"].as_f64().map(round),
    })
}

/// The outline of a roof, its edges without a slope, and those where it meets another roof.
type Piece = (Vec<P>, Vec<usize>, Vec<usize>);

/// The roofs of a building around a court, and those of a flat roof around a notch: as a new
/// building gets them. None where one roof covers the outline.
fn around(
    points: &[P],
    court: Option<&Vec<P>>,
    shape: Shape,
    parapet: f64,
) -> Result<Option<Vec<Piece>>, String> {
    if court.is_none() && shape != Shape::Flat {
        return Ok(None);
    }
    let u = axis(points);
    let loops: Vec<Vec<[Mm; 2]>> = std::iter::once(points)
        .chain(court.map(Vec::as_slice))
        .map(|l| l.iter().map(|p| local(*p, u).map(mm)).collect())
        .collect();
    let frames: Vec<Rect> = loops.iter().filter_map(|l| plan::bounds(l)).collect();
    if let ([f, c], [outer, inner]) = (&frames[..], &loops[..])
        && !(is_rect(outer, *f) && is_rect(inner, *c))
    {
        return Err("the building or its court is not a rectangle".to_owned());
    }
    let pieces: Vec<_> = match (&frames[..], shape) {
        ([f, c], Shape::Gable | Shape::Hip) => halves(*f, *c)
            .into_iter()
            .map(|(points, seams)| (points, seams.clone(), seams))
            .collect(),
        _ => falls(&loops, mm(parapet))
            .into_iter()
            .map(|(points, open)| (points, open, vec![1, 3]))
            .collect(),
    };
    let world = |p: [Mm; 2]| world(p.map(meters), u);
    Ok((pieces.len() > 1).then(|| {
        pieces
            .into_iter()
            .map(|(points, open, seams)| (points.into_iter().map(world).collect(), open, seams))
            .collect()
    }))
}

fn is_rect(points: &[[Mm; 2]], frame: Rect) -> bool {
    points
        .iter()
        .all(|p| (p[0] == frame.x0 || p[0] == frame.x1) && (p[1] == frame.y0 || p[1] == frame.y1))
}

/// The outward direction of the edge `k` of a counterclockwise loop.
fn outward(points: &[P], k: usize) -> P {
    let d = unit(sub(points[(k + 1) % points.len()], points[k])).unwrap_or([1.0, 0.0]);
    [d[1], -d[0]]
}

/// The edges without a slope. The gables of a building with wings are at the ends of the wings.
fn gables(shape: Shape, points: &[P], side: Option<Side>) -> Vec<usize> {
    let n = points.len();
    let long = (0..n)
        .map(|k| sub(points[(k + 1) % n], points[k]))
        .max_by(|a, b| dot(*a, *a).total_cmp(&dot(*b, *b)))
        .and_then(unit)
        .unwrap_or([1.0, 0.0]);
    let extent = |d: P| {
        let (low, high) = bounds(&points.iter().map(|p| [dot(*p, d), 0.0]).collect::<Vec<_>>());
        high[0] - low[0]
    };
    let across = [-long[1], long[0]];
    // The directions of the building; a side means the one nearest to it.
    let (ridge, short) = if extent(long) >= extent(across) - 1e-6 {
        (long, across)
    } else {
        (across, long)
    };
    let toward = |side: Side| {
        [ridge, short, [-ridge[0], -ridge[1]], [-short[0], -short[1]]]
            .into_iter()
            .find(|d| Side::of(*d) == side)
            .unwrap_or(ridge)
    };
    // Whether the building turns inward at a corner. A gable cannot end there.
    let inward = |k: usize| {
        let (a, b) = (outward(points, (k + n - 1) % n), outward(points, k % n));
        a[0] * b[1] - a[1] * b[0] < 0.0
    };
    let turns = (0..n).any(inward);
    match shape {
        Shape::Flat | Shape::Hip => Vec::new(),
        Shape::Gable => (0..n)
            .filter(|k| !inward(*k) && !inward(k + 1))
            .filter(|k| match side {
                None if turns => inward(k + n - 1) || inward(k + 2),
                _ => dot(outward(points, *k), side.map_or(ridge, toward)).abs() > 0.9,
            })
            .collect(),
        Shape::Shed => {
            let high = side.map_or(short, toward);
            let low = points
                .iter()
                .map(|p| dot(*p, high))
                .fold(f64::MAX, f64::min);
            // Only the lowest edge slopes.
            (0..n)
                .filter(|k| {
                    dot(outward(points, *k), high) > -0.9 || dot(points[*k], high) > low + 0.01
                })
                .collect()
        }
    }
}

impl Toolbox<'_> {
    /// The building `wanted`, or the only one that has walls.
    pub(super) fn building(&self, wanted: Option<&str>) -> Result<ObjectId, String> {
        if let Some(wanted) = wanted {
            return self.one(types::BUILDING, wanted, None);
        }
        let snapshot = self.workspace.snapshot();
        let used: Vec<ObjectId> = spatial::buildings(&snapshot)
            .iter()
            .map(|b| b.id)
            .filter(|b| {
                spatial::children(&snapshot, types::STOREY, *b)
                    .iter()
                    .any(|s| !spatial::walls(&snapshot, s.id).is_empty())
            })
            .collect();
        match used.as_slice() {
            [one] => Ok(*one),
            [] => Err("there is no building with walls".to_owned()),
            many => Err(format!(
                "say which building: {}",
                many.iter()
                    .map(|b| self.name_of(*b))
                    .collect::<Vec<_>>()
                    .join(", ")
            )),
        }
    }

    pub(super) fn replace_roof(&mut self, input: &Value) -> Answer {
        let ask: ReplaceRoof = read(input)?;
        if ask.pitch.is_some_and(|p| !(1.0..=75.0).contains(&p)) {
            return Err("a pitch is between 1 and 75 degrees".to_owned());
        }
        if ask.overhang.is_some_and(|o| !(0.0..=3.0).contains(&o)) {
            return Err("an overhang is between 0 and 3 m".to_owned());
        }
        let building = self.building(ask.building.as_deref())?;
        self.edit(|t| t.new_roof(building, &ask))
    }

    fn new_roof(
        &mut self,
        building: ObjectId,
        ask: &ReplaceRoof,
    ) -> Result<Map<String, Value>, String> {
        let stack = self.stack(building);
        let at = stack
            .iter()
            .rposition(|f| f.rooms)
            .ok_or("the building has no storey with rooms")?;
        let (top, deck) = (&stack[at], stack.get(at + 1));
        let outlines = footprints(self, top.id);
        if outlines.is_empty() {
            return Err(format!("the outer walls of {} are not closed", top.name));
        }
        let above: Vec<ObjectId> = stack[at..].iter().map(|f| f.id).collect();
        let old: Vec<ObjectId> = above.iter().flat_map(|s| self.roofs(*s, top.id)).collect();
        let (pitch, overhang) = self.as_before(&old, ask);
        let mut gone = old.clone();
        if let Some(deck) = deck {
            gone.extend(self.elements(deck.id, |k| {
                k == types::WALL || (k == types::FLOOR && ask.shape == Shape::Flat)
            }));
        }
        let before = self.workspace.snapshot();
        self.erase(gone.clone())?;
        let kinds = Catalog::read(&self.workspace.snapshot());
        let kind = |role: &str| kinds.get(role).map(|id| json!(id.to_string()));
        let facade = self.facade_type(top.id);
        // On the level above, or on the walls of the storey where there is none.
        let (storey, base) = match deck {
            Some(deck) => (deck.id, 0.0),
            None => (top.id, self.height_of(&stack, at)),
        };
        let mut made = Vec::new();
        let courts = self.courts(top.id);
        for points in &outlines {
            let flat = ask.shape == Shape::Flat;
            let court = courts.iter().find(|c| inside(points, c[0]));
            let parapet = if flat && deck.is_some() {
                if let Some(court) = court {
                    self.parapet(storey, court, facade)?;
                }
                self.parapet(storey, points, facade)?
            } else {
                0.0
            };
            if !flat && deck.is_some() && self.elements(storey, |k| k == types::FLOOR).is_empty() {
                let mut params = json!({
                    "storey": storey.to_string(), "points": points, "holes": court.map(|c| [c]),
                });
                params["type"] = kind("floor.plain").unwrap_or_default();
                strip(&mut params);
                self.act("archbuilder.floor.create", params)?;
            }
            let own = deck.map(|_| facade);
            let mut params = json!({
                "storey": storey.to_string(), "slope": format!("{pitch} deg"),
                "overhang": overhang, "base_offset": base,
                "type": kind(if flat { "roof.flat" } else { "roof.pitched" }),
            });
            strip(&mut params);
            if let Some(pieces) = around(points, court, ask.shape, parapet)? {
                let shed = ask.shape == Shape::Shed;
                for piece in pieces {
                    made.push(self.roof_part(&params, piece, shed.then_some((storey, own)))?);
                }
            } else {
                params["points"] = json!(inset(points, parapet));
                let done = self.one_roof(&params, points, ask, (storey, own));
                made.push(done.map_err(|reason| {
                    format!(
                        "a {} roof does not fit the outline of {} that way; a hip roof does, or \
                         another side. {reason}",
                        json!(ask.shape).as_str().unwrap_or_default(),
                        top.name
                    )
                })?);
            }
        }
        let flat_top = deck
            .filter(|_| ask.shape == Shape::Flat)
            .map(|d| d.elevation + PARAPET);
        self.mark_heights(building, (&before, &gone), &made, flat_top)?;
        let level = deck.map_or(top.elevation + base, |d| d.elevation);
        self.note_slope(storey, ask.shape, pitch, level)?;
        let mut answer = Map::new();
        answer.insert(
            "done".into(),
            json!(format!(
                "{} roof of {pitch}° instead of {} old {}",
                json!(ask.shape).as_str().unwrap_or_default(),
                old.len(),
                if old.len() == 1 { "roof" } else { "roofs" }
            )),
        );
        answer.insert("roofs".into(), json!(made));
        Ok(answer)
    }

    /// One roof over the whole outline `points`, with the walls under its open ends.
    fn one_roof(
        &mut self,
        params: &Value,
        points: &[P],
        ask: &ReplaceRoof,
        place: (ObjectId, Option<Option<ObjectId>>),
    ) -> Result<Value, String> {
        // A shed roof fits some outlines toward some sides only; without a wish the first that
        // fits counts.
        let mut sides = vec![ask.side];
        if ask.shape == Shape::Shed && ask.side.is_none() {
            sides.extend(Side::ALL.map(Some));
        }
        let mut done = Err(String::new());
        for side in sides {
            let open = gables(ask.shape, points, side);
            let mut params = params.clone();
            params["gables"] = json!(open);
            done = self.attempt(|t| {
                let done = t.act("archbuilder.roof.create", params)?;
                if !open.is_empty() {
                    t.gable_walls(place, id_of(&done, "roof")?, points, &open)?;
                }
                Ok(roof_told(&done))
            });
            if done.is_ok() {
                break;
            }
        }
        done
    }

    /// One of the roofs that cover a building together; a shed roof gets a wall under its high
    /// edge on the storey of `high`.
    fn roof_part(
        &mut self,
        params: &Value,
        (points, open, seams): Piece,
        high: Option<(ObjectId, Option<Option<ObjectId>>)>,
    ) -> Result<Value, String> {
        let mut params = params.clone();
        params["points"] = json!(points);
        params["gables"] = json!(open);
        let done = self.act("archbuilder.roof.create", params)?;
        self.act(
            "archbuilder.roof.set_edge",
            json!({ "roof": done["roof"], "edges": seams, "overhang": 0.0 }),
        )?;
        if let Some(place) = high {
            self.gable_walls(place, id_of(&done, "roof")?, &points, &[2])?;
        }
        Ok(roof_told(&done))
    }

    /// The note on the plan of the roof tells the new shape and its heights.
    fn note_slope(
        &mut self,
        storey: ObjectId,
        shape: Shape,
        pitch: f64,
        level: f64,
    ) -> Result<(), String> {
        let snapshot = self.workspace.snapshot();
        let note = match shape {
            Shape::Flat => RoofNote::Flat,
            Shape::Gable => RoofNote::Gables,
            Shape::Hip => RoofNote::AllSides,
            Shape::Shed => RoofNote::OneSide,
        };
        for view in view::of_storey(&snapshot, storey) {
            for entry in annotation::of_view(&snapshot, view.id) {
                let Some(old) = entry.annotation.text.as_deref() else {
                    continue;
                };
                let of_shape = |starts: &[&str; 5]| starts[..2].iter().any(|s| old.starts_with(s));
                let Some(language) = RoofNote::STARTS.iter().position(of_shape) else {
                    continue;
                };
                let mut text = note.text(language == 1, pitch, level);
                // What a person added to the note stays.
                for line in old.lines() {
                    if !RoofNote::STARTS[language]
                        .iter()
                        .any(|s| line.starts_with(s))
                    {
                        text = format!("{text}\n{line}");
                    }
                }
                self.act(
                    "archbuilder.annotation.set",
                    json!({ "annotation": entry.id.to_string(), "text": text }),
                )?;
            }
        }
        Ok(())
    }

    /// The heights that sections and elevations give for the old roof, in `before`, now give the
    /// new one: `flat_top` is the top of the low walls around a flat roof.
    fn mark_heights(
        &mut self,
        building: ObjectId,
        (before, gone): (&Snapshot, &[ObjectId]),
        made: &[Value],
        flat_top: Option<f64>,
    ) -> Result<(), String> {
        let height = |v: &&Value| v["highest_point"].as_f64().unwrap_or_default();
        let Some(roof) = made.iter().max_by(|a, b| height(a).total_cmp(&height(b))) else {
            return Ok(());
        };
        let head = |id: &ObjectId| {
            let anchor = Anchor {
                role: Role::Head,
                object: Some(*id),
                ..Anchor::default()
            };
            annotation::resolve(before, &anchor).map(|p| p[1])
        };
        let Some(top) = gone.iter().filter_map(head).max_by(f64::total_cmp) else {
            return Ok(());
        };
        let views: Vec<ObjectId> = spatial::children(before, types::MODEL_VIEW, building)
            .iter()
            .map(|v| v.id)
            .collect();
        for object in spatial::objects(before, types::ANNOTATION) {
            let ours = object.header.owner.is_some_and(|v| views.contains(&v));
            let Some(annotation) = Annotation::from_values(&object.values).filter(|_| ours) else {
                continue;
            };
            for (index, old) in annotation.anchors.iter().enumerate() {
                let ours = old.object.is_some_and(|id| gone.contains(&id));
                let role = match old.role {
                    Role::Head if ours => "head",
                    Role::Free if (old.at[1] - top).abs() < 0.01 => "head",
                    Role::Sill if ours && flat_top.is_none() => "sill",
                    _ => continue,
                };
                let anchor = match flat_top {
                    Some(z) => json!({ "role": "free", "at": [old.at[0], z] }),
                    None => json!({ "role": role, "object": roof["roof"], "at": old.at }),
                };
                self.act(
                    "archbuilder.annotation.reattach",
                    json!({ "annotation": object.id.to_string(), "index": index, "anchor": anchor }),
                )?;
            }
        }
        Ok(())
    }

    /// The pitch in degrees and the overhang: as asked, else as the old roof has them where that
    /// suits the new shape.
    fn as_before(&self, old: &[ObjectId], ask: &ReplaceRoof) -> (f64, f64) {
        let snapshot = self.workspace.snapshot();
        let before = old
            .iter()
            .filter_map(|id| Roof::from_values(&spatial::get(&snapshot, *id)?.values))
            .filter_map(|r| {
                let slope = r.edges.iter().filter_map(|e| e.slope).reduce(f64::max)?;
                Some((slope.to_degrees(), r.overhang))
            })
            .find(|(slope, _)| *slope > 5.0);
        let (pitch, overhang) = match ask.shape {
            Shape::Flat => (FLAT, 0.0),
            // One slope over the whole depth gets high soon.
            Shape::Shed => (10.0, before.map_or(0.5, |b| b.1)),
            Shape::Gable | Shape::Hip => before.unwrap_or((30.0, 0.5)),
        };
        (
            (ask.pitch.unwrap_or(pitch) * 10.0).round() / 10.0,
            ask.overhang.unwrap_or(overhang),
        )
    }

    /// The type most of the outer walls of a storey have.
    fn facade_type(&self, storey: ObjectId) -> Option<ObjectId> {
        let snapshot = self.workspace.snapshot();
        let layout = self.layout(storey);
        let mut long: BTreeMap<ObjectId, f64> = BTreeMap::new();
        for (k, region) in layout.regions.iter().enumerate() {
            for edge in &region.edges {
                let free = layout.across(k, edge).iter().any(|a| a.region.is_none());
                let kind = spatial::get(&snapshot, edge.wall)
                    .filter(|_| free)
                    .and_then(|o| element_type::type_of_object(&snapshot, &o));
                if let Some((_, kind)) = kind {
                    *long.entry(kind.id).or_default() += edge.length();
                }
            }
        }
        long.into_iter()
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(id, _)| id)
    }

    /// The courts of a storey: windows look into them, and they are no room among rooms.
    pub(super) fn courts(&self, storey: ObjectId) -> Vec<Vec<P>> {
        let layout = self.layout(storey);
        if layout.regions.iter().all(|r| r.room.is_none()) {
            return Vec::new();
        }
        layout
            .regions
            .iter()
            .filter(|r| r.room.is_none())
            .filter(|r| {
                r.edges.iter().any(|e| {
                    layout
                        .along(e, (0.0, e.length()))
                        .iter()
                        .any(|h| h.kind == "window")
                })
            })
            .map(|r| {
                let mut court = cleaned(&r.polygon);
                court.reverse();
                court
            })
            .collect()
    }

    /// Low walls around a flat roof. Gives their thickness.
    fn parapet(
        &mut self,
        storey: ObjectId,
        points: &[P],
        kind: Option<ObjectId>,
    ) -> Result<f64, String> {
        let mut last = None;
        for (k, end) in points.iter().enumerate() {
            // Clockwise, so that their outer face is outside.
            let start = points[(k + 1) % points.len()];
            let mut params = json!({
                "start": start, "end": end, "storey": storey.to_string(),
                "location_line": "exterior", "height": PARAPET,
                "type": kind.map(|k| k.to_string()),
            });
            strip(&mut params);
            last = Some(id_of(
                &self.act("archbuilder.wall.create", params)?,
                "wall",
            )?);
        }
        let layout = self.layout(storey);
        Ok(last
            .and_then(|id| layout.wall(id))
            .map_or(0.3, |w| w.thickness))
    }

    /// Closes the ends of a roof up to its underside: with walls of their own on the level above
    /// the rooms, or by the outer walls of the storey itself.
    fn gable_walls(
        &mut self,
        (storey, own): (ObjectId, Option<Option<ObjectId>>),
        roof: ObjectId,
        points: &[P],
        open: &[usize],
    ) -> Result<(), String> {
        let mut walls = Vec::new();
        if let Some(kind) = own {
            for k in open {
                let mut params = json!({
                    "start": points[(k + 1) % points.len()], "end": points[*k],
                    "storey": storey.to_string(), "location_line": "exterior", "height": 1.0,
                    "base_offset": -FOOT,
                    "type": kind.map(|k| k.to_string()),
                });
                strip(&mut params);
                walls.push(id_of(
                    &self.act("archbuilder.wall.create", params)?,
                    "wall",
                )?);
            }
        } else {
            let layout = self.layout(storey);
            for region in &layout.regions {
                for edge in &region.edges {
                    let under = open.iter().any(|k| {
                        let n = outward(points, *k);
                        let thick = layout.wall(edge.wall).map_or(0.0, |w| w.thickness);
                        dot(edge.outward(), n) > 0.99
                            && (dot(sub(points[*k], edge.a), n) - thick).abs() < 0.05
                    });
                    if under && !walls.contains(&edge.wall) {
                        walls.push(edge.wall);
                    }
                }
            }
        }
        if walls.is_empty() {
            return Ok(());
        }
        self.act(
            "archbuilder.wall.attach_top",
            json!({ "walls": ids(&walls), "target": roof.to_string() }),
        )?;
        let snapshot = self.workspace.snapshot();
        let fails = walls.iter().any(|w| {
            spatial::get(&snapshot, *w)
                .is_some_and(|w| validate::attach_problem(&snapshot, &w).is_some())
        });
        if fails {
            return Err("a wall under it cannot be closed up to the roof.".to_owned());
        }
        Ok(())
    }
}

/// Removes the parameters without a value: the command takes its default.
pub(super) fn strip(params: &mut Value) {
    if let Some(map) = params.as_object_mut() {
        map.retain(|_, v| !v.is_null());
    }
}

/// The loop moved inward by `by` on every side.
fn inset(points: &[P], by: f64) -> Vec<P> {
    let n = points.len();
    (0..n)
        .map(|k| {
            let (a, b) = (outward(points, (k + n - 1) % n), outward(points, k));
            // The corner moves so that both sides move by `by`.
            let scale = by / (1.0 + dot(a, b)).max(0.1);
            plus(points[k], [a[0] + b[0], a[1] + b[1]], -scale)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_l_shape_loses_the_same_on_every_side() {
        let l = [
            [0.0, 0.0],
            [6.0, 0.0],
            [6.0, 4.0],
            [3.0, 4.0],
            [3.0, 8.0],
            [0.0, 8.0],
        ];
        let small = inset(&l, 0.5);
        assert_eq!(small[3], [2.5, 3.5]);
        assert_eq!(small[0], [0.5, 0.5]);
        assert_eq!(gables(Shape::Gable, &l, None), [1, 4]);
        assert_eq!(gables(Shape::Gable, &l, Some(Side::West)), [1, 5]);
        let r = [[0.0, 0.0], [9.0, 0.0], [9.0, 6.0], [0.0, 6.0]];
        assert_eq!(gables(Shape::Gable, &r, None), [1, 3]);
        assert_eq!(gables(Shape::Gable, &r, Some(Side::South)), [0, 2]);
        // Every edge but the one at the foot.
        assert_eq!(gables(Shape::Shed, &l, Some(Side::North)), [1, 2, 3, 4, 5]);
    }
}
