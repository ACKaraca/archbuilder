//! Doors, windows and openings of many walls at once: added, changed and taken away.

use std::collections::BTreeMap;

use arc_base::ObjectId;
use archbuilder_commands::element_type::OperationParam;
use archbuilder_model::element_type::InsertType;
use archbuilder_model::insert::Operation;
use archbuilder_model::{spatial, types};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::layout::{Edge, Hosted, Layout, Side, dot, sub, unit};
use super::{id_of, ids, round, uses};
use crate::agent::Answer;
use crate::agent::tools::{Toolbox, read, tool};
use crate::plan::Use;
use crate::provider::Tool;

/// The space an opening keeps to a wall or another opening.
pub(super) const JAMB: f64 = 0.1;
/// The space above an opening.
const HEAD: f64 = 0.1;
/// The openings an answer lists.
const LISTED: usize = 40;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
enum Action {
    /// New ones in the outer walls.
    Add,
    /// Another size, sill, type or operation.
    Change,
    /// Takes them away.
    Remove,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
enum What {
    #[default]
    Window,
    Door,
    /// A hole without a door or a window.
    Opening,
}

impl What {
    fn name(self) -> &'static str {
        match self {
            Self::Window => "window",
            Self::Door => "door",
            Self::Opening => "opening",
        }
    }
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct EditOpenings {
    /// What to do.
    action: Action,
    /// The kind; windows when absent.
    #[serde(default)]
    kind: What,
    /// Which ones, by identifier, name or `$found`.
    #[serde(default)]
    openings: Vec<String>,
    /// Those in the walls of these rooms, by number, name or identifier.
    #[serde(default)]
    rooms: Vec<String>,
    /// Only in the outer walls that face this side: `north`, `south`, `east` or `west`. Without
    /// rooms it means every room with an outer wall there.
    #[serde(default)]
    side: Option<Side>,
    /// Only on this storey, by name or identifier; on every storey when absent.
    #[serde(default)]
    storey: Option<String>,
    /// Those of this building, by name or identifier.
    #[serde(default)]
    building: Option<String>,
    /// The width in meters; with `change` the new one.
    #[serde(default)]
    width: Option<f64>,
    /// The height in meters.
    #[serde(default)]
    height: Option<f64>,
    /// The height of the sill above the floor, in meters.
    #[serde(default)]
    sill: Option<f64>,
    /// The type, by name or identifier.
    #[serde(default, rename = "type")]
    type_: Option<String>,
    /// How it opens.
    #[serde(default)]
    operation: Option<OperationParam>,
    /// With `add`: how many in each room; one when absent.
    #[serde(default)]
    #[schemars(range(min = 1, max = 20))]
    count: Option<usize>,
}

pub(super) fn tools() -> Vec<Tool> {
    vec![tool::<EditOpenings>(
        "edit_openings",
        "Adds, changes or removes windows, doors or openings, all that match at once. What is \
         given of openings, rooms, side, storey and building must hold together. `add` puts \
         `count` new ones in the outer walls of each room; the usual size when no size is given. \
         For \"a window in every room facing south\" give action add and side south, without \
         rooms: each room with an outer wall on the south gets one in that wall. With rooms and \
         no side the longest free outer wall is taken; the answer names the side of each. What \
         does not fit is left out and named with the reason. A door between two rooms is made \
         with `connect_rooms`.",
    )]
}

/// Where an opening may be along its wall, and the side of the facade it is in.
pub(super) struct Site {
    stretch: (f64, f64),
    pub(super) facade: Option<Side>,
    pub(super) rooms: Vec<usize>,
}

/// The distance from the start of the wall of both ends of a stretch of an edge, in order.
pub(super) fn along_wall(layout: &Layout, edge: &Edge, span: (f64, f64)) -> Option<(f64, f64)> {
    let wall = layout.wall(edge.wall).filter(|w| !w.is_arc())?;
    let d = unit(sub(wall.end, wall.start))?;
    let (at, sign) = (dot(sub(edge.a, wall.start), d), dot(edge.direction(), d));
    let (a, b) = (at + span.0 * sign, at + span.1 * sign);
    Some((a.min(b), a.max(b)))
}

pub(super) fn site(layout: &Layout, hosted: &Hosted) -> Site {
    let t = hosted.item.distance;
    let long = layout.wall(hosted.wall).map_or(0.0, |w| w.length());
    let mut out = Site {
        stretch: (0.0, long),
        facade: None,
        rooms: Vec::new(),
    };
    for (k, region) in layout.regions.iter().enumerate() {
        for edge in region.edges.iter().filter(|e| e.wall == hosted.wall) {
            let Some(whole) = along_wall(layout, edge, (0.0, edge.length())) else {
                continue;
            };
            if t < whole.0 || t > whole.1 {
                continue;
            }
            out.rooms.push(k);
            out.stretch = (out.stretch.0.max(whole.0), out.stretch.1.min(whole.1));
            for across in layout.across(k, edge) {
                let part = along_wall(layout, edge, across.span);
                if across.region.is_none() && part.is_some_and(|p| t >= p.0 && t <= p.1) {
                    out.facade = Some(edge.side());
                }
            }
        }
    }
    out
}

/// The free parts of a stretch of a wall between its openings.
pub(super) fn gaps(
    layout: &Layout,
    wall: ObjectId,
    stretch: (f64, f64),
    without: Option<ObjectId>,
) -> Vec<(f64, f64)> {
    let mut taken: Vec<(f64, f64)> = layout
        .hosted
        .iter()
        .filter(|h| h.wall == wall && Some(h.id) != without)
        .map(|h| {
            let half = h.item.width / 2.0;
            (h.item.distance - half, h.item.distance + half)
        })
        .collect();
    taken.push((stretch.1, stretch.1));
    taken.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out = Vec::new();
    let mut from = stretch.0;
    for (low, high) in taken {
        if low.min(stretch.1) > from {
            out.push((from, low.min(stretch.1)));
        }
        from = from.max(high);
    }
    out
}

/// What a new opening of a room is like when the request does not say.
fn usual(kind: What, use_: Option<Use>) -> (f64, f64, f64) {
    match (kind, use_) {
        (What::Door, _) => (0.9, 2.1, 0.0),
        (What::Opening, _) => (1.2, 2.1, 0.0),
        (_, Some(Use::Bath | Use::Wc | Use::Storage | Use::Technical | Use::Archive)) => {
            (0.6, 0.6, 1.5)
        }
        (_, Some(Use::Kitchen)) => (1.5, 1.2, 1.1),
        (_, Some(Use::Stair)) => (1.2, 0.7, 1.9),
        _ => (1.5, 1.5, 0.9),
    }
}

fn operation_of(o: OperationParam) -> Operation {
    Operation::from(o)
}

impl Toolbox<'_> {
    pub(super) fn edit_openings(&mut self, input: &Value) -> Answer {
        let ask: EditOpenings = read(input)?;
        for value in [ask.width, ask.height].into_iter().flatten() {
            if !(0.1..=20.0).contains(&value) {
                return Err("a width or height is between 0.1 and 20 m".to_owned());
            }
        }
        if ask.sill.is_some_and(|s| !(0.0..=20.0).contains(&s)) {
            return Err("a sill is between 0 and 20 m".to_owned());
        }
        if ask.openings.is_empty()
            && ask.rooms.is_empty()
            && ask.side.is_none()
            && ask.storey.is_none()
            && ask.building.is_none()
        {
            return Err("say which: openings, rooms, side, storey or building".to_owned());
        }
        let snapshot = self.workspace.snapshot();
        let mut storeys: Vec<ObjectId> = match &ask.storey {
            Some(s) => vec![self.storey(Some(s))?],
            None => spatial::objects(&snapshot, types::STOREY)
                .iter()
                .map(|s| s.id)
                .collect(),
        };
        if let Some(building) = &ask.building {
            let id = self.one(types::BUILDING, building, None)?;
            storeys.retain(|s| {
                spatial::get(&snapshot, *s).is_some_and(|o| o.header.owner == Some(id))
            });
        }
        let rooms: Vec<ObjectId> = if ask.rooms.is_empty() {
            Vec::new()
        } else {
            self.rooms(&ask.rooms, ask.storey.as_deref())?
                .into_iter()
                .map(|(r, _)| r)
                .collect()
        };
        if ask.action == Action::Add {
            if !ask.openings.is_empty() {
                return Err("`add` takes rooms, side, storey or building".to_owned());
            }
            return self.edit(|t| t.add_openings(&ask, &storeys, &rooms));
        }
        let mut chosen: Vec<ObjectId> = Vec::new();
        for text in &ask.openings {
            let key = match ask.kind {
                What::Window => types::WINDOW,
                What::Door => types::DOOR,
                What::Opening => types::WALL_OPENING,
            };
            // Names of doors and windows differ, so the kind need not be said with them.
            let found = self.named(key, text, None).or_else(|reason| {
                [types::DOOR, types::WINDOW, types::WALL_OPENING]
                    .iter()
                    .find_map(|k| self.named(k, text, None).ok())
                    .ok_or(reason)
            })?;
            chosen.extend(found);
        }
        let mut layouts: Vec<Layout> = Vec::new();
        let mut targets: Vec<(usize, usize)> = Vec::new();
        for storey in storeys {
            let layout = self.layout(storey);
            for (k, hosted) in layout.hosted.iter().enumerate() {
                let listed = chosen.contains(&hosted.id);
                if !listed && (!chosen.is_empty() || hosted.kind != ask.kind.name()) {
                    continue;
                }
                let site = site(&layout, hosted);
                let in_rooms = rooms.is_empty()
                    || site.rooms.iter().any(|r| {
                        layout.regions[*r]
                            .room
                            .as_ref()
                            .is_some_and(|n| rooms.contains(&n.id))
                    });
                if in_rooms && ask.side.is_none_or(|s| site.facade == Some(s)) {
                    targets.push((layouts.len(), k));
                }
            }
            layouts.push(layout);
        }
        if targets.is_empty() {
            return Err(format!("there is no {} there", ask.kind.name()));
        }
        if ask.action == Action::Remove {
            return self.edit(|t| t.remove_openings(&layouts, &targets));
        }
        if [ask.width, ask.height, ask.sill]
            .iter()
            .all(Option::is_none)
            && ask.type_.is_none()
            && ask.operation.is_none()
        {
            return Err("say what changes: width, height, sill, type or operation".to_owned());
        }
        self.edit(|t| t.change_openings(&ask, layouts, &targets))
    }

    fn remove_openings(
        &mut self,
        layouts: &[Layout],
        targets: &[(usize, usize)],
    ) -> Result<Map<String, Value>, String> {
        let gone: Vec<&Hosted> = targets
            .iter()
            .map(|(l, k)| &layouts[*l].hosted[*k])
            .collect();
        self.erase(gone.iter().map(|h| h.id).collect())?;
        let mut answer = Map::new();
        let names: Vec<&str> = gone.iter().take(LISTED).map(|h| h.name.as_str()).collect();
        answer.insert(
            "done".into(),
            json!(format!("{} removed: {}", gone.len(), names.join(", "))),
        );
        Ok(answer)
    }

    #[allow(
        clippy::too_many_lines,
        reason = "one pass: what fits, the type, the change, what is left out"
    )]
    fn change_openings(
        &mut self,
        ask: &EditOpenings,
        mut layouts: Vec<Layout>,
        targets: &[(usize, usize)],
    ) -> Result<Map<String, Value>, String> {
        let snapshot = self.workspace.snapshot();
        let mut wanted_types: BTreeMap<&str, (ObjectId, InsertType)> = BTreeMap::new();
        if let Some(name) = &ask.type_ {
            for (kind, key) in [("window", types::WINDOW_TYPE), ("door", types::DOOR_TYPE)] {
                if targets
                    .iter()
                    .any(|(l, k)| layouts[*l].hosted[*k].kind == kind)
                {
                    let id = self.one(key, name, None)?;
                    let of = spatial::get(&snapshot, id)
                        .and_then(|o| InsertType::from_values(&o.values))
                        .ok_or("the type cannot be read")?;
                    wanted_types.insert(kind, (id, of));
                }
            }
        }
        let mut left_out = Vec::new();
        let mut changed = Vec::new();
        let mut moved: Vec<(ObjectId, f64)> = Vec::new();
        let mut sills: Vec<(ObjectId, f64)> = Vec::new();
        let mut holes: Vec<(ObjectId, f64, f64)> = Vec::new();
        // The objects by the type they have, or are asked to get, and their new size; with the
        // highest sill that fits into every wall.
        type Key = (ObjectId, i64, i64, u32);
        let mut groups: BTreeMap<Key, (InsertType, f64, Vec<ObjectId>)> = BTreeMap::new();
        for (l, k) in targets {
            let hosted = layouts[*l].hosted[*k].clone();
            let old = hosted.item;
            let of = wanted_types.get(hosted.kind);
            let width = ask.width.or(of.map(|t| t.1.width)).unwrap_or(old.width);
            let height = ask.height.or(of.map(|t| t.1.height)).unwrap_or(old.height);
            let sill = ask.sill.or(of.map(|t| t.1.sill)).unwrap_or(old.sill);
            let mut leave = |why: String| left_out.push(format!("{}: {why}", hosted.name));
            if hosted.kind == "door" && ask.sill.is_some_and(|s| s > 0.0) {
                leave("a door has no sill".to_owned());
                continue;
            }
            let Some(wall) = layouts[*l].wall(hosted.wall).copied() else {
                continue;
            };
            if sill + height > wall.height - HEAD + 1e-9 {
                leave(format!(
                    "its wall is {} m high; {} m of sill and height do not fit",
                    round(wall.height),
                    round(sill + height)
                ));
                continue;
            }
            let site = site(&layouts[*l], &hosted);
            let around = gaps(&layouts[*l], hosted.wall, site.stretch, Some(hosted.id))
                .into_iter()
                .find(|g| g.0 <= old.distance && g.1 >= old.distance)
                .unwrap_or(site.stretch);
            let room = around.1 - around.0;
            let grows = width > old.width + 1e-6;
            if grows && room + 1e-6 < width + 2.0 * JAMB {
                leave(format!(
                    "there is room for {} m of width between the walls and openings beside it",
                    round((room - 2.0 * JAMB).max(0.0))
                ));
                continue;
            }
            let distance = if grows {
                let half = width / 2.0 + JAMB;
                old.distance
                    .clamp(around.0 + half, (around.1 - half).max(around.0 + half))
            } else {
                old.distance
            };
            if (distance - old.distance).abs() > 1e-4 {
                moved.push((hosted.id, distance));
            }
            sills.push((hosted.id, sill));
            let sized = (width - old.width).abs() > 1e-6 || (height - old.height).abs() > 1e-6;
            let operation = ask
                .operation
                .map_or_else(|| of.map_or(old.operation, |t| t.1.operation), operation_of);
            let turns = operation != old.operation;
            if hosted.kind == "opening" {
                if sized {
                    holes.push((hosted.id, width, height));
                }
            } else if sized || turns || of.is_some() {
                let kind = if hosted.kind == "door" {
                    archbuilder_model::insert::Kind::Door
                } else {
                    archbuilder_model::insert::Kind::Window
                };
                if !operation.allowed(kind) {
                    leave(format!("a {} cannot be {}", hosted.kind, operation.name()));
                    continue;
                }
                let base = match of {
                    Some((id, _)) => Some(*id),
                    None => type_of_insert(&snapshot, hosted.id),
                };
                let Some(base) = base else {
                    leave("its type comes from a family; give it another type".to_owned());
                    continue;
                };
                let Some(mut size) =
                    spatial::get(&snapshot, base).and_then(|o| InsertType::from_values(&o.values))
                else {
                    leave("its type comes from a family; give it another type".to_owned());
                    continue;
                };
                size.width = width;
                size.height = height;
                size.operation = operation;
                size.sill = sill;
                #[allow(clippy::cast_possible_truncation, reason = "sizes are below 20 m")]
                let mm = |v: f64| (v * 1000.0).round() as i64;
                let group = groups
                    .entry((base, mm(width), mm(height), operation.code()))
                    .or_insert_with(|| (size, f64::MAX, Vec::new()));
                group.0.sill = group.0.sill.min(sill);
                group.1 = group.1.min(wall.height - HEAD - height);
                group.2.push(hosted.id);
            }
            changed.push((*l, hosted));
            // The next opening of the wall finds this one as it will be.
            let now = &mut layouts[*l].hosted[*k];
            now.item.width = width;
            now.item.distance = distance;
        }
        if changed.is_empty() {
            return Err(format!("nothing was changed. {}", left_out.join("; ")));
        }
        for (id, distance) in moved {
            self.set(&[id], "distance", json!(distance))?;
        }
        for (id, width, height) in holes {
            self.set(&[id], "width", json!(width))?;
            self.set(&[id], "height", json!(height))?;
        }
        for ((base, ..), (size, most, objects)) in groups {
            let id = self.sized_type(base, &size, most)?;
            self.act(
                "archbuilder.type.assign",
                json!({ "type": id.to_string(), "objects": ids(&objects) }),
            )?;
        }
        // A type brings its own sill, so these come last.
        self.set_sills(&sills)?;
        let now: Vec<Layout> = layouts.iter().map(|l| self.layout(l.storey)).collect();
        let of = |(l, was): &(usize, Hosted)| {
            let is = now[*l].hosted.iter().find(|h| h.id == was.id)?.item;
            Some(json!({
                "name": was.name, "id": was.id.to_string(),
                "size": format!("{} × {} m", round(is.width), round(is.height)),
                "was": format!("{} × {} m", round(was.item.width), round(was.item.height)),
                "sill": round(is.sill),
            }))
        };
        let shown: Vec<Value> = changed.iter().take(LISTED).filter_map(of).collect();
        let mut answer = Map::new();
        answer.insert(
            "done".into(),
            json!(format!("{} of {} changed", changed.len(), targets.len())),
        );
        if changed.len() > LISTED {
            answer.insert("not_listed".into(), json!(changed.len() - LISTED));
        }
        answer.insert("openings".into(), json!(shown));
        if !left_out.is_empty() {
            answer.insert("left_out".into(), json!(left_out));
        }
        Ok(answer)
    }

    /// Gives each opening its sill where it has another one.
    fn set_sills(&mut self, sills: &[(ObjectId, f64)]) -> Result<(), String> {
        let snapshot = self.workspace.snapshot();
        let mut groups: BTreeMap<u64, Vec<ObjectId>> = BTreeMap::new();
        for (id, sill) in sills {
            let has = sill_of(&snapshot, *id);
            if has.is_none_or(|has| (has - sill).abs() > 1e-6) {
                groups.entry(sill.to_bits()).or_default().push(*id);
            }
        }
        for (sill, objects) in groups {
            self.set(&objects, "sill", json!(f64::from_bits(sill)))?;
        }
        Ok(())
    }

    /// Makes a door or a window `width` wide, about its middle, with a type of that size.
    pub(super) fn narrow(&mut self, id: ObjectId, width: f64) -> Result<(), String> {
        let snapshot = self.workspace.snapshot();
        let (base, mut size) = type_of_insert(&snapshot, id)
            .and_then(|t| {
                let object = spatial::get(&snapshot, t)?;
                Some((t, InsertType::from_values(&object.values)?))
            })
            .ok_or("its type comes from a family; give it another type")?;
        size.width = width;
        let sill = sill_of(&snapshot, id).unwrap_or(size.sill);
        let kind = self.sized_type(base, &size, size.sill)?;
        self.act(
            "archbuilder.type.assign",
            json!({ "type": kind.to_string(), "objects": [id.to_string()] }),
        )?;
        self.set_sills(&[(id, sill)])
    }

    /// The type like `base` with this size and operation and a sill of at most `most`, which an
    /// opening gets with its type; a new one when the document has none.
    fn sized_type(
        &mut self,
        base: ObjectId,
        size: &InsertType,
        most: f64,
    ) -> Result<ObjectId, String> {
        let snapshot = self.workspace.snapshot();
        let key = spatial::type_of(&snapshot, base).ok_or("the type is gone")?;
        let same = |t: &InsertType| {
            [
                (t.width, size.width),
                (t.height, size.height),
                (t.frame_width, size.frame_width),
                (t.frame_depth, size.frame_depth),
            ]
            .iter()
            .all(|(a, b)| (a - b).abs() < 1e-6)
                && t.operation == size.operation
                && t.sill <= most + 1e-9
        };
        let fits = |id: ObjectId| {
            spatial::get(&snapshot, id)
                .and_then(|o| InsertType::from_values(&o.values))
                .is_some_and(|t| same(&t))
        };
        if fits(base) {
            return Ok(base);
        }
        if let Some(found) = spatial::objects(&snapshot, &key)
            .iter()
            .find(|o| fits(o.id))
        {
            return Ok(found.id);
        }
        let old = self.name_of(base);
        let stem = old
            .split(|c: char| c.is_ascii_digit())
            .next()
            .unwrap_or_default()
            .trim();
        let name = format!(
            "{stem} {:.0} × {:.0}",
            size.width * 1000.0,
            size.height * 1000.0
        );
        let copy = json!({ "type": base.to_string() });
        let mut named = copy.clone();
        named["name"] = json!(name.trim());
        // Another operation of the same size has the name already.
        let made = self
            .act("archbuilder.type.duplicate", named)
            .or_else(|_| self.act("archbuilder.type.duplicate", copy))?;
        let id = id_of(&made, "type")?;
        self.act(
            "archbuilder.type.set",
            json!({
                "type": id.to_string(), "width": size.width, "height": size.height,
                "operation": size.operation.name(), "sill": size.sill,
            }),
        )?;
        Ok(id)
    }

    #[allow(
        clippy::too_many_lines,
        reason = "one pass: the free walls of a room, the size, the places"
    )]
    fn add_openings(
        &mut self,
        ask: &EditOpenings,
        storeys: &[ObjectId],
        rooms: &[ObjectId],
    ) -> Result<Map<String, Value>, String> {
        let count = ask.count.unwrap_or(1).clamp(1, 20);
        let (mut made, mut left_out, mut notes) = (Vec::new(), Vec::new(), Vec::new());
        for storey in storeys {
            let before = self.contents(*storey);
            let mut layout = self.layout(*storey);
            let mut here = false;
            for k in 0..layout.regions.len() {
                let region = layout.regions[k].clone();
                let Some(room) = &region.room else { continue };
                let use_ = uses::of_name(&room.name);
                let named = rooms.contains(&room.id);
                if !(named || rooms.is_empty()) {
                    continue;
                }
                if !named && matches!(use_, Some(Use::Elevator | Use::Services)) {
                    continue;
                }
                let stretches: Vec<(ObjectId, (f64, f64), Side)> = region
                    .edges
                    .iter()
                    .filter(|e| ask.side.is_none_or(|s| s == e.side()))
                    .flat_map(|e| {
                        layout
                            .across(k, e)
                            .into_iter()
                            .filter(|a| a.region.is_none())
                            .filter_map(|a| {
                                Some((e.wall, along_wall(&layout, e, a.span)?, e.side()))
                            })
                            .collect::<Vec<_>>()
                    })
                    .collect();
                if stretches.is_empty() {
                    // Every room was meant only as far as it has a facade there.
                    if named {
                        left_out.push(format!("{}: it has no outer wall there", region.label()));
                    }
                    continue;
                }
                let (usual_width, usual_height, usual_sill) = usual(ask.kind, use_);
                let sill = ask.sill.unwrap_or(usual_sill);
                let mut left = count;
                while left > 0 {
                    let (wall, gap, side) = stretches
                        .iter()
                        .flat_map(|(w, s, side)| {
                            let free = gaps(&layout, *w, *s, None);
                            free.into_iter().map(|g| (*w, g, *side))
                        })
                        .max_by(|a, b| (a.1.1 - a.1.0).total_cmp(&(b.1.1 - b.1.0)))
                        .unwrap_or((stretches[0].0, (0.0, 0.0), stretches[0].2));
                    let long = gap.1 - gap.0;
                    let width = ask.width.unwrap_or_else(|| {
                        let most = long - 2.0 * JAMB;
                        [1.5, 1.2, 0.9, 0.6]
                            .into_iter()
                            .find(|w| *w <= usual_width && *w <= most)
                            .unwrap_or(usual_width)
                    });
                    if long + 1e-6 < width + 2.0 * JAMB {
                        left_out.push(format!(
                            "{}: the longest free part of its outer wall is {} m",
                            region.label(),
                            round(long)
                        ));
                        break;
                    }
                    let high = layout.wall(wall).map_or(3.0, |w| w.height);
                    let height = ask
                        .height
                        .unwrap_or_else(|| usual_height.min(high - HEAD - sill));
                    if height < 0.1 || sill + height > high - HEAD + 1e-9 {
                        left_out.push(format!(
                            "{}: its wall is {} m high",
                            region.label(),
                            round(high)
                        ));
                        break;
                    }
                    // As many as this part takes, evenly.
                    let mut here_now = 1;
                    while here_now < left
                        && long / f64::from(u8::try_from(here_now + 1).unwrap_or(1))
                            > width + 2.0 * JAMB
                    {
                        here_now += 1;
                    }
                    for i in 0..here_now {
                        let part = f64::from(u8::try_from(2 * i + 1).unwrap_or(1))
                            / f64::from(u8::try_from(2 * here_now).unwrap_or(1));
                        let mut params = json!({
                            "wall": wall.to_string(), "distance": gap.0 + long * part,
                            "width": width, "height": height,
                        });
                        if ask.kind != What::Door {
                            params["sill"] = json!(sill);
                        }
                        if ask.kind != What::Opening {
                            if let Some(name) = &ask.type_ {
                                params["type"] = json!(name);
                            }
                            if let Some(operation) = ask.operation {
                                params["operation"] = json!(operation);
                            }
                        }
                        let command = format!("archbuilder.{}.place", ask.kind.name());
                        let id = id_of(&self.act(&command, params)?, "insert")?;
                        made.push(json!({
                            "name": self.name_of(id), "id": id.to_string(),
                            "room": region.label(), "side": side.name(),
                            "size": format!("{} × {} m", round(width), round(height)),
                        }));
                    }
                    left -= here_now;
                    here = true;
                    layout = self.layout(*storey);
                }
            }
            if here && ask.kind != What::Window {
                notes.extend(self.refit(*storey, &before)?);
            }
        }
        if made.is_empty() {
            return Err(if left_out.is_empty() {
                "no room has an outer wall there".to_owned()
            } else {
                format!(
                    "nothing was added. {}. Make what is there wider with action `change`, or \
                     take another side",
                    left_out.join("; ")
                )
            });
        }
        let mut answer = Map::new();
        answer.insert("done".into(), json!(format!("{} added", made.len())));
        let mut sides: BTreeMap<String, usize> = BTreeMap::new();
        for one in &made {
            *sides
                .entry(one["side"].as_str().unwrap_or_default().to_owned())
                .or_insert(0) += 1;
        }
        answer.insert("sides".into(), json!(sides));
        if made.len() > LISTED {
            answer.insert("not_listed".into(), json!(made.len() - LISTED));
            made.truncate(LISTED);
        }
        answer.insert("openings".into(), json!(made));
        if !notes.is_empty() {
            answer.insert("also".into(), json!(notes));
        }
        if !left_out.is_empty() {
            answer.insert("left_out".into(), json!(left_out));
        }
        Ok(answer)
    }
}

fn sill_of(snapshot: &arc_doc::Snapshot, id: ObjectId) -> Option<f64> {
    let object = spatial::get(snapshot, id)?;
    archbuilder_model::insert::Insert::of(snapshot, &object).map(|i| i.sill)
}

/// The type of a door or a window.
fn type_of_insert(snapshot: &arc_doc::Snapshot, id: ObjectId) -> Option<ObjectId> {
    let object = spatial::get(snapshot, id)?;
    match object.values.get(types::insert::INSERT_TYPE)? {
        Some(arc_doc::Value::Reference(id)) => Some(*id),
        _ => None,
    }
}
