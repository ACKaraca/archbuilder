//! Balconies: a slab on the facade, a railing around it and a door to it.

use arc_base::ObjectId;
use archbuilder_model::railing::{Railing, RailingType};
use archbuilder_model::{element_type, floor, spatial, types};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::layout::{Edge, P, Side, bounds, inside, local, plus, sub, world};
use super::openings::{JAMB, along_wall, gaps};
use super::roof::strip;
use super::{id_of, round};
use crate::agent::Answer;
use crate::agent::tools::{Toolbox, read, tool};
use crate::catalog::Catalog;
use crate::provider::Tool;

/// The height of a new railing.
const GUARD: f64 = 1.1;
/// How far the railing stands inside the edge of the slab.
const INSIDE: f64 = 0.06;

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct AddBalcony {
    /// The rooms that get one, by number, name or identifier.
    #[schemars(length(min = 1, max = 100))]
    rooms: Vec<String>,
    /// The storey, when a name or a number stands on several.
    #[serde(default)]
    storey: Option<String>,
    /// The outer wall it is on: `north`, `south`, `east` or `west`; the longest when absent.
    #[serde(default)]
    side: Option<Side>,
    /// The length along the facade in meters; up to 3 m when absent.
    #[serde(default)]
    width: Option<f64>,
    /// How far it stands out, in meters; 1.5 m when absent.
    #[serde(default)]
    depth: Option<f64>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ChangeBalcony {
    /// The rooms whose balcony is meant, by number, name or identifier.
    #[schemars(length(min = 1, max = 100))]
    rooms: Vec<String>,
    /// The storey, when a name or a number stands on several.
    #[serde(default)]
    storey: Option<String>,
    /// The side of the room it is on, when the room has several.
    #[serde(default)]
    side: Option<Side>,
    /// The new length along the facade in meters.
    #[serde(default)]
    width: Option<f64>,
    /// How far it stands out from now on, in meters.
    #[serde(default)]
    depth: Option<f64>,
    /// Takes the balcony away.
    #[serde(default)]
    remove: bool,
}

/// A balcony that stands.
pub(super) struct Standing {
    pub(super) floor: ObjectId,
    pub(super) guards: Vec<ObjectId>,
    side: Side,
    middle: P,
    /// Along the facade and out of it.
    size: (f64, f64),
}

pub(super) fn tools() -> Vec<Tool> {
    vec![
        tool::<AddBalcony>(
            "add_balcony",
            "Adds a balcony with a railing to rooms, and a door to it where the room has none. A \
             window that is in the way becomes the door.",
        ),
        tool::<ChangeBalcony>(
            "change_balcony",
            "Makes the balcony of rooms wider, narrower, deeper or less deep, or takes it away. \
             A door that led to it upstairs becomes a window then.",
        ),
    ]
}

fn sizes_are_usable(sizes: [(Option<f64>, f64); 2]) -> Result<(), String> {
    let usable = sizes
        .iter()
        .all(|(size, least)| size.is_none_or(|s| (*least..=30.0).contains(&s)));
    if usable {
        Ok(())
    } else {
        Err("a balcony is at least 0.8 m wide and 0.5 m deep".to_owned())
    }
}

impl Toolbox<'_> {
    pub(super) fn add_balcony(&mut self, input: &Value) -> Answer {
        let ask: AddBalcony = read(input)?;
        sizes_are_usable([(ask.width, 0.8), (ask.depth, 0.5)])?;
        let rooms = self.rooms(&ask.rooms, ask.storey.as_deref())?;
        self.edit(|t| {
            let mut made = Vec::new();
            for (room, storey) in rooms {
                made.push(t.balcony(room, storey, &ask, None)?);
            }
            let mut answer = Map::new();
            let word = if made.len() == 1 {
                "balcony"
            } else {
                "balconies"
            };
            answer.insert("done".into(), json!(format!("{} {word} added", made.len())));
            answer.insert("balconies".into(), json!(made));
            Ok(answer)
        })
    }

    pub(super) fn change_balcony(&mut self, input: &Value) -> Answer {
        let ask: ChangeBalcony = read(input)?;
        sizes_are_usable([(ask.width, 0.8), (ask.depth, 0.5)])?;
        if ask.remove == (ask.width.is_some() || ask.depth.is_some()) {
            return Err("give a new width or depth, or `remove`".to_owned());
        }
        let rooms = self.rooms(&ask.rooms, ask.storey.as_deref())?;
        self.edit(|t| {
            let (mut made, mut windows) = (Vec::new(), 0);
            for (room, storey) in rooms {
                let old = t.balcony_of(room, storey, ask.side)?;
                if ask.remove {
                    made.push(json!(t.name_of(old.floor)));
                    t.erase(old.guards.into_iter().chain([old.floor]).collect())?;
                    if storey != t.ground_of(storey)? {
                        windows += t.close_doors(storey, Some(room))?;
                    }
                    continue;
                }
                let new = AddBalcony {
                    rooms: Vec::new(),
                    storey: None,
                    side: Some(old.side),
                    width: ask.width.or(Some(old.size.0)),
                    depth: ask.depth.or(Some(old.size.1)),
                };
                made.push(t.balcony(room, storey, &new, Some(&old))?);
            }
            let mut answer = Map::new();
            let word = if made.len() == 1 {
                "balcony"
            } else {
                "balconies"
            };
            let done = if ask.remove { "removed" } else { "changed" };
            answer.insert(
                "done".into(),
                json!(format!("{} {word} {done}", made.len())),
            );
            answer.insert("balconies".into(), json!(made));
            if windows > 0 {
                let note = format!("{windows} doors to a balcony became windows");
                answer.insert("also".into(), json!([note]));
            }
            Ok(answer)
        })
    }

    pub(super) fn ground_of(&self, storey: ObjectId) -> Result<ObjectId, String> {
        let stack = self.stack(self.building_of(storey)?);
        let ground = stack
            .iter()
            .find(|f| f.rooms)
            .ok_or("the building has no storey with rooms")?;
        Ok(ground.id)
    }

    /// The balcony in front of a room: a floor slab at its facade with no room on it.
    pub(super) fn balcony_of(
        &self,
        room: ObjectId,
        storey: ObjectId,
        side: Option<Side>,
    ) -> Result<Standing, String> {
        let snapshot = self.workspace.snapshot();
        let layout = self.layout(storey);
        let at = layout.of_room(room)?;
        let label = layout.regions[at].label();
        let floors: Vec<(ObjectId, Vec<P>)> = spatial::children(&snapshot, types::FLOOR, storey)
            .iter()
            .filter_map(|f| {
                let floor = floor::Floor::from_values(&f.values)?;
                Some((
                    f.id,
                    floor.boundary_in(&snapshot)?.loops.into_iter().next()?,
                ))
            })
            .collect();
        for edge in &layout.regions[at].edges {
            let Some(wall) = layout.wall(edge.wall).filter(|w| !w.is_arc()) else {
                continue;
            };
            if side.is_some_and(|s| s != edge.side()) {
                continue;
            }
            let (d, n) = (edge.direction(), edge.outward());
            for span in layout.across(at, edge) {
                if span.region.is_some() {
                    continue;
                }
                let mut t = span.span.0 + 0.1;
                while t < span.span.1 {
                    let probe = plus(plus(edge.a, d, t), n, wall.thickness + 0.2);
                    t += 0.2;
                    let Some((floor, points)) = floors.iter().find(|(_, f)| inside(f, probe))
                    else {
                        continue;
                    };
                    let along: Vec<P> = points.iter().map(|p| local(sub(*p, edge.a), d)).collect();
                    let (low, high) = bounds(&along);
                    let middle = world(
                        [
                            f64::midpoint(low[0], high[0]),
                            f64::midpoint(low[1], high[1]),
                        ],
                        d,
                    );
                    let middle = plus(edge.a, middle, 1.0);
                    if layout.regions.iter().any(|r| inside(&r.polygon, middle)) {
                        continue;
                    }
                    let guards = spatial::children(&snapshot, types::RAILING, storey)
                        .iter()
                        .filter(|r| {
                            Railing::from_values(&r.values).is_some_and(|r| {
                                !r.path.is_empty()
                                    && r.path.iter().all(|p| {
                                        let p = local(sub([p.point[0], p.point[1]], edge.a), d);
                                        (0..2).all(|i| p[i] > low[i] - 0.2 && p[i] < high[i] + 0.2)
                                    })
                            })
                        })
                        .map(|r| r.id)
                        .collect();
                    return Ok(Standing {
                        floor: *floor,
                        guards,
                        side: edge.side(),
                        middle,
                        size: (high[0] - low[0], high[1] - low[1]),
                    });
                }
            }
        }
        Err(format!("{label} has no balcony there"))
    }

    fn balcony(
        &mut self,
        room: ObjectId,
        storey: ObjectId,
        ask: &AddBalcony,
        old: Option<&Standing>,
    ) -> Result<Value, String> {
        let layout = self.layout(storey);
        let at = layout.of_room(room)?;
        let label = layout.regions[at].label();
        let (edge, span) = layout.regions[at]
            .edges
            .iter()
            .filter(|e| ask.side.is_none_or(|s| s == e.side()))
            .filter(|e| layout.wall(e.wall).is_some_and(|w| !w.is_arc()))
            .flat_map(|e| layout.across(at, e).into_iter().map(move |a| (*e, a)))
            .filter(|(_, a)| a.region.is_none())
            .map(|(e, a)| (e, a.span))
            .max_by(|a, b| (a.1.1 - a.1.0).total_cmp(&(b.1.1 - b.1.0)))
            .ok_or_else(|| format!("{label} has no outer wall there"))?;
        let wall = *layout.wall(edge.wall).ok_or("the wall is gone")?;
        let (d, n) = (edge.direction(), edge.outward());
        let long = span.1 - span.0;
        let width = ask.width.unwrap_or(3.0_f64.min(long));
        let longer = |old: &Standing| width > old.size.0 + 0.01;
        if width > long + 0.01 && old.is_none_or(longer) {
            return Err(format!(
                "the outer wall of {label} is only {} m long there",
                round(long)
            ));
        }
        let depth = ask.depth.unwrap_or(1.5);
        // In front of the door that is there, else of the largest window, else in the middle.
        let there = layout.along(&edge, span);
        let place = |p: P| super::layout::dot(super::layout::sub(p, edge.a), d);
        let door = there.iter().find(|h| h.kind != "window");
        let window = there
            .iter()
            .filter(|h| h.kind == "window")
            .max_by(|a, b| a.item.width.total_cmp(&b.item.width));
        let middle = door
            .or(window)
            .map_or(f64::midpoint(span.0, span.1), |h| place(h.at));
        let middle = old.map_or(middle, |o| place(o.middle));
        let mut from = middle - width / 2.0;
        if old.is_none_or(longer) {
            from = from.clamp(span.0, (span.1 - width).max(span.0));
        }
        let mut name = format!(
            "{} {label}",
            if self.turkish() { "Balkon" } else { "Balcony" }
        );
        let mut floor_type = Catalog::read(&self.workspace.snapshot()).get("floor.plain");
        let mut railing_type = self.guard_type()?;
        if let Some(old) = old {
            let snapshot = self.workspace.snapshot();
            let slab = spatial::get(&snapshot, old.floor).ok_or("the wall is gone")?;
            floor_type = element_type::type_of_object(&snapshot, &slab)
                .map(|(_, t)| t.id)
                .or(floor_type);
            name = self.name_of(old.floor);
            let guard = old.guards.iter().find_map(|g| {
                Railing::from_values(&spatial::get(&snapshot, *g)?.values)?.railing_type
            });
            railing_type = guard.map_or(railing_type, |g| g.to_string());
            self.erase(old.guards.iter().copied().chain([old.floor]).collect())?;
        }
        let point = |along: f64, out: f64| plus(plus(edge.a, d, along), n, wall.thickness + out);
        let slab = [
            point(from, 0.0),
            point(from, depth),
            point(from + width, depth),
            point(from + width, 0.0),
        ];
        self.free_for_balcony(storey, &label, &slab)?;
        let door = match door {
            Some(door) => door.id,
            None => self.balcony_door(storey, &edge, span, (from, width), window.map(|w| w.id))?,
        };
        let mut params = json!({
            "storey": storey.to_string(),
            "points": slab,
            "type": floor_type.map(|t| t.to_string()),
            "name": name,
        });
        strip(&mut params);
        let slab = id_of(&self.act("archbuilder.floor.create", params)?, "floor")?;
        let (a, b) = (from + INSIDE, from + width - INSIDE);
        let mut params = json!({
            "storey": storey.to_string(),
            "points": [
                point(a, 0.0), point(a, depth - INSIDE), point(b, depth - INSIDE), point(b, 0.0),
            ],
            "railing_type": railing_type,
        });
        strip(&mut params);
        let railing = id_of(&self.act("archbuilder.railing.create", params)?, "railing")?;
        Ok(json!({
            "room": label, "side": edge.side().name(),
            "size": format!("{} × {} m", round(width), round(depth)),
            "floor": slab.to_string(), "railing": railing.to_string(),
            "door": self.name_of(door),
        }))
    }

    /// Refuses a balcony that would stand in a room or in another balcony.
    fn free_for_balcony(&self, storey: ObjectId, label: &str, slab: &[P]) -> Result<(), String> {
        let snapshot = self.workspace.snapshot();
        let (low, high) = bounds(slab);
        let probes: Vec<P> = [0.05, 0.5, 0.95]
            .iter()
            .flat_map(|x| [0.05, 0.5, 0.95].map(|y| (*x, y)))
            .map(|(x, y)| {
                let along = plus(slab[0], super::layout::sub(slab[3], slab[0]), x);
                plus(along, super::layout::sub(slab[1], slab[0]), y)
            })
            .collect();
        let layout = self.layout(storey);
        if layout
            .regions
            .iter()
            .any(|r| probes.iter().any(|p| inside(&r.polygon, *p)))
        {
            return Err(format!(
                "another part of the building is in front of {label} there"
            ));
        }
        for object in spatial::children(&snapshot, types::FLOOR, storey) {
            let Some(boundary) =
                floor::Floor::from_values(&object.values).and_then(|f| f.boundary_in(&snapshot))
            else {
                continue;
            };
            let (l, h) = bounds(boundary.loops.first().map_or(&[], Vec::as_slice));
            let near = (0..2).all(|i| l[i] < high[i] && low[i] < h[i]);
            if near && probes.iter().any(|p| boundary.contains(*p)) {
                return Err(format!(
                    "{} is already in front of {label} there",
                    self.name_of(object.id)
                ));
            }
        }
        Ok(())
    }

    /// A door in the stretch a balcony lies on; the window there gives way.
    pub(super) fn balcony_door(
        &mut self,
        storey: ObjectId,
        edge: &Edge,
        span: (f64, f64),
        (from, width): (f64, f64),
        window: Option<ObjectId>,
    ) -> Result<ObjectId, String> {
        let before = self.contents(storey);
        self.erase(window.into_iter().collect())?;
        let layout = self.layout(storey);
        let on_slab = (from.max(span.0), (from + width).min(span.1));
        let stretch = along_wall(&layout, edge, on_slab).ok_or("the wall is gone")?;
        let gap = gaps(&layout, edge.wall, stretch, None)
            .into_iter()
            .max_by(|a, b| (a.1 - a.0).total_cmp(&(b.1 - b.0)))
            .unwrap_or_default();
        let free = gap.1 - gap.0 - 2.0 * JAMB;
        let leaf = [1.8, 1.5, 0.9, 0.8]
            .into_iter()
            .find(|w| *w <= free + 1e-6)
            .ok_or_else(|| {
                format!(
                    "there is no space for a door to the balcony: {} m are free",
                    round(free.max(0.0))
                )
            })?;
        let made = self.act(
            "archbuilder.door.place",
            json!({
                "wall": edge.wall.to_string(), "distance": f64::midpoint(gap.0, gap.1),
                "width": leaf, "height": 2.1,
                "operation": if leaf > 1.0 { "sliding" } else { "single" },
            }),
        )?;
        self.refit(storey, &before)?;
        id_of(&made, "insert")
    }

    /// The railing type of the guards in the document, or one that is high enough.
    pub(super) fn guard_type(&mut self) -> Result<String, String> {
        let snapshot = self.workspace.snapshot();
        let used = spatial::objects(&snapshot, types::RAILING)
            .iter()
            .filter_map(|r| Railing::from_values(&r.values))
            .filter(|r| r.host.is_none())
            .find_map(|r| r.railing_type);
        let known = spatial::objects(&snapshot, types::RAILING_TYPE);
        let high = known.iter().find(|t| {
            RailingType::from_values(&t.values).is_some_and(|t| t.height > GUARD - 0.001)
        });
        if let Some(id) = used.or(high.map(|t| t.id)) {
            return Ok(id.to_string());
        }
        let name = if self.turkish() {
            "Korkuluk 1100"
        } else {
            "Guard rail 1100"
        };
        let made = self.act(
            "archbuilder.railing_type.define",
            json!({ "name": name, "height": GUARD }),
        )?;
        Ok(id_of(&made, "type")?.to_string())
    }
}
