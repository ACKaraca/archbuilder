//! One piece of furniture: put into a room, moved to another wall of it, or taken away.

use std::collections::BTreeMap;

use arc_base::ObjectId;
use archbuilder_model::family::library;
use archbuilder_model::family::loaded::Component;
use archbuilder_model::{spatial, types};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::furnish::{against_walls, blocks, families, footprint, is_furniture, overlap, standing};
use super::layout::{Layout, P, Side, axis, bounds, inside, length, local, plus, sub, world};
use super::uses;
use super::ways::{narrowest, too_narrow};
use crate::agent::Answer;
use crate::agent::tools::{Toolbox, read, tool};
use crate::plan::Use;
use crate::provider::Tool;

/// The space around a piece that stands free in the room.
const AROUND: f64 = 0.6;
/// The steps in which free places are tried, and how many of them.
const STEP: f64 = 0.25;
const TRIES: usize = 200;
/// How near a nightstand stands to its bed, and the gap a new one gets.
const BESIDE: f64 = 0.15;
const GAP: f64 = 0.03;

/// Pieces that stand free in the room where there is space.
const FREE: [&str; 4] = [
    "dining_table",
    "round_table",
    "coffee_table",
    "kitchen_island",
];

/// Words for several families.
const GENERAL: [(&str, &[&str]); 5] = [
    ("bed", &["bed_double", "bed_single"]),
    ("table", &["dining_table", "round_table", "desk"]),
    ("sofa", &["sofa_three", "sofa_two"]),
    ("chair", &["chair", "office_chair"]),
    ("cabinet", &["wardrobe", "base_cabinet"]),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
enum Action {
    Add,
    Move,
    Remove,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct EditFurniture {
    action: Action,
    /// The key or name of a family of the library, such as `wardrobe`, `desk`, `bookshelf` or
    /// `refrigerator`; or `bed`, `table`, `sofa`, `chair`, `cabinet` for the kind that suits.
    piece: String,
    /// The room, by number, name or identifier.
    room: String,
    #[serde(default)]
    storey: Option<String>,
    /// The wall it stands against; the best place when left out. `move` needs it.
    #[serde(default)]
    side: Option<Side>,
    /// `move` and `remove`: all pieces of the kind in the room, when there are several.
    #[serde(default)]
    all: bool,
}

pub(super) fn tools() -> Vec<Tool> {
    vec![tool::<EditFurniture>(
        "edit_furniture",
        "Puts one piece of furniture into a room, moves it to another wall of the room or takes \
         it away; the other furniture stays. It finds a place clear of the doors and of what \
         stands there, with a way of 0.9 m left.",
    )]
}

/// The families `piece` can mean in a room of the use, the most likely first.
fn meant(piece: &str, use_: Option<Use>) -> Result<Vec<&'static str>, String> {
    let kinds = || {
        library::FAMILIES
            .iter()
            .filter(|(_, group, ..)| matches!(*group, "furniture" | "sanitary" | "kitchen"))
    };
    let said = piece.trim().to_lowercase();
    if let Some((_, list)) = GENERAL.iter().find(|(word, _)| *word == said) {
        let mut list = list.to_vec();
        // A kitchen has cabinets of its own, and one writes at a table where nobody eats.
        let last = match said.as_str() {
            "cabinet" => use_ == Some(Use::Kitchen),
            "table" => !matches!(use_, Some(Use::Kitchen | Use::Living) | None),
            _ => false,
        };
        if last {
            list.rotate_right(1);
        }
        return Ok(list);
    }
    kinds()
        .find(|(key, _, en, tr)| {
            *key == said || en.to_lowercase() == said || tr.to_lowercase() == said
        })
        .map(|(key, ..)| vec![*key])
        .ok_or_else(|| {
            let keys: Vec<&str> = kinds().map(|(key, ..)| *key).collect();
            format!(
                "there is no piece \"{piece}\"; there are: {}",
                keys.join(", ")
            )
        })
}

/// The name of a family in the language of the document.
fn name_of(key: &str, turkish: bool) -> &'static str {
    library::FAMILIES
        .iter()
        .find(|(k, ..)| *k == key)
        .map_or("", |(.., en, tr)| if turkish { tr } else { en })
}

impl Toolbox<'_> {
    pub(super) fn edit_furniture(&mut self, input: &Value) -> Answer {
        let ask: EditFurniture = read(input)?;
        let rooms = self.rooms(std::slice::from_ref(&ask.room), ask.storey.as_deref())?;
        let [(room, storey)] = rooms[..] else {
            return Err(format!(
                "\"{}\" fits {} rooms; give the number of one",
                ask.room,
                rooms.len()
            ));
        };
        self.edit(|t| {
            let layout = t.layout(storey);
            let at = layout.of_room(room)?;
            let label = layout.regions[at].label();
            let use_ = layout.regions[at]
                .room
                .as_ref()
                .and_then(|r| uses::of_name(&r.name));
            let kinds = meant(&ask.piece, use_)?;
            if ask.action == Action::Add {
                let mut why = None;
                for kind in kinds {
                    match t.attempt(|t| t.put_piece(&layout, at, kind, ask.side)) {
                        Ok(_) => return Ok(Map::new()),
                        Err(reason) => _ = why.get_or_insert(reason),
                    }
                }
                return Err(why.unwrap_or_default());
            }
            let turkish = t.turkish();
            let snapshot = t.workspace.snapshot();
            let names = families(&snapshot, turkish);
            let wanted: Vec<&str> = kinds.iter().map(|k| name_of(k, turkish)).collect();
            let found: Vec<(ObjectId, &str)> = t
                .contents(storey)
                .pieces
                .iter()
                .filter(|(_, r)| **r == room)
                .filter_map(|(id, _)| {
                    let piece = Component::of(&*spatial::get(&snapshot, *id)?)?;
                    let name = names.get(&piece.family_type)?;
                    let k = wanted.iter().position(|w| w == name)?;
                    is_furniture(&snapshot, &piece).then_some((*id, kinds[k]))
                })
                .collect();
            if found.is_empty() {
                return Err(format!(
                    "{label} has no {} to move or take away",
                    wanted.join(" / ")
                ));
            }
            if found.len() > 1 && !ask.all {
                let mut there: Vec<&str> = found.iter().map(|f| name_of(f.1, turkish)).collect();
                there.sort_unstable();
                there.dedup();
                return Err(format!(
                    "{label} has {} of these: {}; say `all` or name one kind",
                    found.len(),
                    there.join(" / ")
                ));
            }
            if ask.action == Action::Remove {
                t.erase(found.iter().map(|f| f.0).collect())?;
                return Ok(Map::new());
            }
            let side = ask.side.ok_or("`move` needs a side")?;
            let mut beside = Vec::new();
            for (id, kind) in &found {
                if kind.starts_with("bed_") {
                    beside.extend(t.nightstands(storey, room, *id));
                }
            }
            let stands = beside.len();
            beside.extend(found.iter().map(|f| f.0));
            t.erase(beside)?;
            for (_, kind) in found {
                let piece = t.put_piece(&layout, at, kind, Some(side))?;
                if stands > 0 && kind.starts_with("bed_") {
                    t.put_nightstands(&layout, at, &piece, stands)?;
                }
            }
            Ok(Map::new())
        })
    }

    /// Puts a piece of the family into the region `at`, against the wall of the `side` when one is
    /// given.
    fn put_piece(
        &mut self,
        layout: &Layout,
        at: usize,
        family: &str,
        side: Option<Side>,
    ) -> Result<Component, String> {
        let piece = self.first_type(layout.storey, family)?;
        let snapshot = self.workspace.snapshot();
        let region = &layout.regions[at];
        let (low, high) = bounds(&region.polygon);
        let middle = [
            f64::midpoint(low[0], high[0]),
            f64::midpoint(low[1], high[1]),
        ];
        let piece = Component {
            origin: middle,
            ..piece
        };
        let others: Vec<Vec<P>> = spatial::children(&snapshot, types::COMPONENT, layout.storey)
            .iter()
            .filter_map(|o| Component::of(o))
            .filter(|c| is_furniture(&snapshot, c))
            .map(|c| footprint(&snapshot, &c))
            .collect();
        let obstacles = self.obstacles(layout.storey);
        let open = narrowest(layout, at, &obstacles, &others);
        let keeps = |shape: &[P]| {
            let all: Vec<Vec<P>> = others.iter().cloned().chain([shape.to_vec()]).collect();
            too_narrow(open, narrowest(layout, at, &obstacles, &all)).is_none()
        };
        let taken: Vec<Vec<P>> = obstacles
            .iter()
            .filter(|o| o.solid)
            .map(|o| o.points.clone())
            .chain(others.iter().cloned())
            .collect();
        let free = (side.is_none() && FREE.contains(&family))
            .then(|| {
                let shape = |c: &Component| footprint(&snapshot, c);
                standing_free(layout, at, &piece, &taken, shape, keeps)
            })
            .flatten();
        let place = free.or_else(|| {
            against_walls(&snapshot, layout, at, (&piece, middle), &taken, side, keeps)
                .first()
                .map(|(p, turn)| (*p, turn.to_radians()))
        });
        let Some((point, rotation)) = place else {
            let name = name_of(family, self.turkish());
            let label = region.label();
            return Err(match side {
                Some(side) => format!(
                    "{name} finds no place at the {} wall of {label} clear of the doors, the ways and what stands there",
                    side.name()
                ),
                None => format!(
                    "{name} finds no place in {label} clear of the doors, the ways and what stands there"
                ),
            });
        };
        let piece = Component {
            origin: point,
            rotation,
            ..piece
        };
        self.place(layout.storey, &piece)?;
        Ok(piece)
    }

    /// A piece of the first type of a family, at the origin.
    fn first_type(&mut self, storey: ObjectId, family: &str) -> Result<Component, String> {
        let loaded = self.act(
            "archbuilder.family.load_library",
            json!({ "families": [family] }),
        )?;
        let family_type: ObjectId = loaded["families"][0]["types"][0]["id"]
            .as_str()
            .and_then(|id| id.parse().ok())
            .ok_or("the type is not in the library")?;
        Ok(Component {
            work_plane: None,
            id: family_type,
            storey: Some(storey),
            name: String::new(),
            family_type,
            offset: 0.0,
            origin: [0.0; 2],
            rotation: 0.0,
            mirror: false,
            values: BTreeMap::new(),
        })
    }

    fn place(&mut self, storey: ObjectId, piece: &Component) -> Result<(), String> {
        self.act(
            "archbuilder.component.place",
            json!({
                "storey": storey.to_string(),
                "type": piece.family_type.to_string(),
                "point": piece.origin,
                "rotation": piece.rotation,
            }),
        )
        .map(|_| ())
    }

    /// The nightstands of the room that stand at a bed.
    fn nightstands(&self, storey: ObjectId, room: ObjectId, bed: ObjectId) -> Vec<ObjectId> {
        let snapshot = self.workspace.snapshot();
        let pieces = standing(&snapshot, storey);
        let Some(near) = pieces.iter().find(|p| p.0 == bed).map(|p| {
            let (low, high) = bounds(&p.2);
            (low.map(|v| v - BESIDE), high.map(|v| v + BESIDE))
        }) else {
            return Vec::new();
        };
        let rooms = self.contents(storey).pieces;
        pieces
            .iter()
            .filter(|(id, ..)| rooms.get(id) == Some(&room))
            .filter(|(_, name, shape)| {
                name == name_of("nightstand", false) && overlap(near, bounds(shape), 0.0)
            })
            .map(|p| p.0)
            .collect()
    }

    /// Puts up to `count` nightstands beside the head of a bed, where they fit.
    fn put_nightstands(
        &mut self,
        layout: &Layout,
        at: usize,
        bed: &Component,
        count: usize,
    ) -> Result<(), String> {
        let stand = self.first_type(layout.storey, "nightstand")?;
        let snapshot = self.workspace.snapshot();
        let straight = |c: &Component| {
            bounds(&footprint(
                &snapshot,
                &Component {
                    origin: [0.0; 2],
                    rotation: 0.0,
                    ..c.clone()
                },
            ))
        };
        let ((bed_low, bed_high), (low, high)) = (straight(bed), straight(&stand));
        let (sin, cos) = bed.rotation.sin_cos();
        let own = |points: &[P]| {
            bounds(
                &points
                    .iter()
                    .map(|p| local(*p, [cos, sin]))
                    .collect::<Vec<_>>(),
            )
        };
        let mut taken: Vec<Vec<P>> = standing(&snapshot, layout.storey)
            .into_iter()
            .map(|p| p.2)
            .collect();
        taken.extend(self.obstacles(layout.storey).into_iter().map(|o| o.points));
        let mut left = count;
        for x in [bed_low[0] - GAP - high[0], bed_high[0] + GAP - low[0]] {
            // The backs of both stand at the wall.
            let offset = world([x, bed_high[1] - high[1]], [cos, sin]);
            let piece = Component {
                origin: plus(bed.origin, offset, 1.0),
                rotation: bed.rotation,
                ..stand.clone()
            };
            let shape = footprint(&snapshot, &piece);
            let fits = shape.iter().all(|p| {
                inside(
                    &layout.regions[at].polygon,
                    plus(*p, sub(bed.origin, *p), 0.01),
                )
            }) && !taken.iter().any(|o| overlap(own(o), own(&shape), 0.0))
                && !layout.hosted.iter().any(|h| blocks(layout, h, &shape));
            if fits && left > 0 {
                self.place(layout.storey, &piece)?;
                left -= 1;
            }
        }
        Ok(())
    }
}

/// The place nearest to the middle of the region where a piece has space all around: its insertion
/// point and its rotation.
fn standing_free(
    layout: &Layout,
    at: usize,
    piece: &Component,
    taken: &[Vec<P>],
    shape: impl Fn(&Component) -> Vec<P>,
    keeps: impl Fn(&[P]) -> bool,
) -> Option<(P, f64)> {
    let region = &layout.regions[at];
    let u = axis(&region.polygon);
    let own = |points: &[P]| bounds(&points.iter().map(|p| local(*p, u)).collect::<Vec<_>>());
    let (low, high) = own(&region.polygon);
    let center = [
        f64::midpoint(low[0], high[0]),
        f64::midpoint(low[1], high[1]),
    ];
    let mut points: Vec<P> = Vec::new();
    let mut x = low[0];
    while x < high[0] {
        let mut y = low[1];
        while y < high[1] {
            points.push([x, y]);
            y += STEP;
        }
        x += STEP;
    }
    points.push(center);
    points.sort_by(|a, b| length(sub(*a, center)).total_cmp(&length(sub(*b, center))));
    let turn = u[1].atan2(u[0]);
    points.into_iter().take(TRIES).find_map(|p| {
        [0.0, std::f64::consts::FRAC_PI_2]
            .into_iter()
            .find_map(|r| {
                let mut piece = Component {
                    rotation: turn + r,
                    ..piece.clone()
                };
                let (low, high) = own(&shape(&piece));
                let now = [
                    f64::midpoint(low[0], high[0]),
                    f64::midpoint(low[1], high[1]),
                ];
                piece.origin = plus(piece.origin, world(sub(p, now), u), 1.0);
                let covers = shape(&piece);
                let (low, high) = own(&covers);
                let wide = (
                    [low[0] - AROUND, low[1] - AROUND],
                    [high[0] + AROUND, high[1] + AROUND],
                );
                let clear = [wide.0[0], p[0], wide.1[0]].iter().all(|x| {
                    [wide.0[1], p[1], wide.1[1]]
                        .iter()
                        .all(|y| inside(&region.polygon, world([*x, *y], u)))
                }) && !taken.iter().any(|o| overlap(own(o), wide, 0.0))
                    && !layout.hosted.iter().any(|h| blocks(layout, h, &covers))
                    && keeps(&covers);
                clear.then_some((piece.origin, piece.rotation))
            })
    })
}
