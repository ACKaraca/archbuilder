//! `archbuilder.element.renumber`: numbers elements in the order they lie in the plan, or along a
//! line drawn through them, after a pattern.
//!
//! The pattern is a text with places in braces: `{n}` the running number, `{storey}` the name of
//! the storey, `{level}` its place counted from the lowest storey at or above zero (0, 1, 2, and
//! -1 below), `{room}` the number of the room an element is in, or a door leads to. The numbers
//! run anew for every text the other places give, so `{room}-{n}` counts within each room.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use arc_base::{Error, ObjectId, Result};
use arc_command::{CommandSpec, Context, IdParam, Registry};
use arc_doc::{FieldPath, Object, Snapshot, Value};
use archbuilder_model::names::fold;
use archbuilder_model::room::State;
use archbuilder_model::types::{self, DOOR, FAMILY_INSERT, ROOM, STOREY, WALL_OPENING, WINDOW};
use archbuilder_model::wall::Wall;
use archbuilder_model::{coordinates, insert, room, spatial};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::codes;
use crate::points::PointsPrompts;
use crate::structure::ensure_valid;

/// The identifier of the command that numbers in the order of the plan.
pub const RENUMBER: &str = "archbuilder.element.renumber";
/// The identifier of the command that numbers along a line.
pub const RENUMBER_ALONG: &str = "archbuilder.element.renumber_along";

/// The most elements of one call.
const MAX_ELEMENTS: usize = 20_000;
/// The longest pattern, in characters.
const MAX_PATTERN: usize = 100;
/// How far apart two elements of one row may lie across it, in meters.
const ROW: f64 = 1.5;

/// The elements that can be numbered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Numbered {
    /// Rooms, by their number.
    Rooms,
    /// Doors, by their mark.
    Doors,
    /// Windows.
    Windows,
    /// Structural columns.
    Columns,
    /// Beams and braces.
    Beams,
    /// Foundations.
    Foundations,
    /// Walls.
    Walls,
    /// Placed components.
    Components,
}

impl Numbered {
    /// The type key.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Rooms => ROOM,
            Self::Doors => DOOR,
            Self::Windows => WINDOW,
            Self::Columns => types::COLUMN,
            Self::Beams => types::BEAM,
            Self::Foundations => types::FOUNDATION,
            Self::Walls => types::WALL,
            Self::Components => types::COMPONENT,
        }
    }
}

/// The order the elements are numbered in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Order {
    /// Row by row from the top of the plan, each from the left.
    #[default]
    Rows,
    /// Column by column from the left, each from the top.
    Columns,
    /// Around the middle, clockwise from the upper left.
    Around,
}

/// Parameters of `archbuilder.element.renumber`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Renumber {
    /// What is numbered.
    pub kind: Numbered,
    /// The elements; else those of the kind in the selection, else all of the storey.
    #[serde(default)]
    #[schemars(length(max = 20_000))]
    pub elements: Option<Vec<IdParam>>,
    /// The storey; every storey without one, each on its own.
    #[serde(default)]
    pub storey: Option<IdParam>,
    /// The pattern; `{n}` when absent.
    #[serde(default)]
    #[schemars(length(min = 1, max = 100))]
    pub pattern: Option<String>,
    /// The first number; 1 when absent.
    #[serde(default)]
    pub start: Option<u32>,
    /// The step between two numbers; 1 when absent.
    #[serde(default)]
    pub step: Option<u32>,
    /// The least digits of a number, filled with zeros.
    #[serde(default)]
    pub digits: Option<u8>,
    /// The order.
    #[serde(default)]
    pub order: Order,
    /// The line of [`RenumberAlong`].
    #[serde(skip)]
    path: Vec<[f64; 2]>,
    #[serde(skip)]
    reach: Option<f64>,
}

/// Parameters of `archbuilder.element.renumber_along`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RenumberAlong {
    /// The line `[x, y]` in meters through the elements, which gives their order.
    #[schemars(length(min = 2, max = 1000))]
    pub points: Vec<[f64; 2]>,
    /// The elements; rooms when absent.
    #[serde(default)]
    pub kind: Option<Numbered>,
    /// The storey; every storey without one, each on its own.
    #[serde(default)]
    pub storey: Option<IdParam>,
    /// The pattern; `{n}` when absent.
    #[serde(default)]
    #[schemars(length(min = 1, max = 100))]
    pub pattern: Option<String>,
    /// The first number; 1 when absent.
    #[serde(default)]
    pub start: Option<u32>,
    /// The step between two numbers; 1 when absent.
    #[serde(default)]
    pub step: Option<u32>,
    /// The least digits of a number, filled with zeros.
    #[serde(default)]
    pub digits: Option<u8>,
    /// How far from the line an element is still taken, in meters; 5 when absent. The others keep
    /// their number.
    #[serde(default)]
    pub reach: Option<f64>,
}

fn renumber_along(ctx: &mut Context<'_>, p: RenumberAlong) -> Result<Renumbered> {
    if p.points.len() < 2 {
        return Err(invalid());
    }
    let p = Renumber {
        kind: p.kind.unwrap_or(Numbered::Rooms),
        elements: None,
        storey: p.storey,
        pattern: p.pattern,
        start: p.start,
        step: p.step,
        digits: p.digits,
        order: Order::default(),
        path: p.points,
        reach: p.reach,
    };
    renumber(ctx, &p)
}

/// A number given.
#[derive(Debug, Serialize, JsonSchema)]
pub struct Given {
    /// The element.
    pub element: IdParam,
    /// Its number or mark.
    pub number: String,
}

/// What `archbuilder.element.renumber` returns.
#[derive(Debug, Serialize, JsonSchema)]
pub struct Renumbered {
    /// The elements in their order.
    pub numbers: Vec<Given>,
    /// How many of them changed.
    pub changed: usize,
}

fn invalid() -> Error {
    Error::new(arc_command::error::codes::PARAMS_INVALID)
}

/// An element with where it stands.
struct Item {
    id: ObjectId,
    storey: ObjectId,
    at: [f64; 2],
    /// The number of the room it belongs to.
    room: String,
}

/// The storeys of the document with their name and their place from the ground.
fn storeys(snapshot: &Snapshot) -> BTreeMap<ObjectId, (usize, String, i64)> {
    let mut out = BTreeMap::new();
    let mut rank = 0;
    for building in spatial::buildings(snapshot) {
        let all = spatial::storeys(snapshot, building.id);
        let ground = all
            .iter()
            .position(|s| s.elevation() >= -0.01)
            .unwrap_or_default();
        for (k, s) in all.iter().enumerate() {
            let place = i64::try_from(k).unwrap_or(0) - i64::try_from(ground).unwrap_or(0);
            let name = types::text(&s.storey.values, types::storey::NAME).unwrap_or_default();
            out.insert(s.storey.id, (rank, name.to_owned(), place));
            rank += 1;
        }
    }
    out
}

/// Where the element `object` stands, with its storey; `None` for one without a place.
fn place(snapshot: &Snapshot, key: &str, object: &Object) -> Option<(ObjectId, [f64; 2])> {
    if [DOOR, WINDOW, WALL_OPENING, FAMILY_INSERT].contains(&key) {
        let host = spatial::get(snapshot, object.header.owner?)?;
        let wall = Wall::of(snapshot, &host)?;
        let item = insert::Insert::of(snapshot, object)?;
        let (wall, item) = insert::on_arc(&wall, &item);
        let t = item.distance / wall.length().max(1.0e-9);
        let at = [0, 1].map(|k| wall.start[k] + (wall.end[k] - wall.start[k]) * t);
        return Some((host.header.owner?, at));
    }
    let points = coordinates::anchors(object, key);
    #[expect(clippy::cast_precision_loss, reason = "a small count")]
    let n = points.len() as f64;
    if points.is_empty() {
        return None;
    }
    let at = [0, 1].map(|k| points.iter().map(|p| p[k]).sum::<f64>() / n);
    Some((object.header.owner?, at))
}

/// The number of the room the element is in, or the door or window leads to.
fn room_of(snapshot: &Snapshot, key: &str, object: &Object, at: [f64; 2]) -> String {
    let number = |id: ObjectId| {
        spatial::get(snapshot, id)
            .and_then(|o| types::text(&o.values, types::room::NUMBER).map(str::to_owned))
    };
    if [DOOR, WINDOW].contains(&key) {
        return insert::relation(snapshot, object)
            .and_then(|r| {
                // A door is numbered after the room it leads into from a corridor: the smaller.
                r.to.or(r.from)
            })
            .and_then(number)
            .unwrap_or_default();
    }
    object
        .header
        .owner
        .and_then(|storey| {
            room::of_storey(snapshot, storey)
                .iter()
                .find(|e| e.state() == State::Enclosed && e.footprint.boundary().contains(at))
                .map(|e| e.id)
        })
        .and_then(number)
        .unwrap_or_default()
}

/// How far along `path` the point `p` is, and how far beside it.
fn along(path: &[[f64; 2]], p: [f64; 2]) -> (f64, f64) {
    let mut best = (0.0, f64::MAX);
    let mut before = 0.0;
    for pair in path.windows(2) {
        let [a, b] = pair else { continue };
        let d = [b[0] - a[0], b[1] - a[1]];
        let length = d[0].hypot(d[1]);
        if length <= 0.0 {
            continue;
        }
        let t = (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / (length * length)).clamp(0.0, 1.0);
        let off = (a[0] + d[0] * t - p[0]).hypot(a[1] + d[1] * t - p[1]);
        if off < best.1 - 1.0e-9 {
            best = (before + length * t, off);
        }
        before += length;
    }
    best
}

/// Puts `items` of one storey in their order.
fn sort(items: &mut [Item], order: Order) {
    let (down, across) = if order == Order::Columns {
        (0, 1)
    } else {
        (1, 0)
    };
    if order == Order::Around {
        #[expect(clippy::cast_precision_loss, reason = "a small count")]
        let n = items.len().max(1) as f64;
        let c = [0, 1].map(|k| items.iter().map(|i| i.at[k]).sum::<f64>() / n);
        // Clockwise from the upper left.
        let turn = |i: &Item| {
            (std::f64::consts::PI * 0.75 - (i.at[1] - c[1]).atan2(i.at[0] - c[0]))
                .rem_euclid(std::f64::consts::TAU)
        };
        items.sort_by(|a, b| turn(a).total_cmp(&turn(b)).then(a.id.cmp(&b.id)));
        return;
    }
    // Rows from the top down, columns from the left on.
    let sign = |k: usize| if k == 1 { -1.0 } else { 1.0 };
    items.sort_by(|a, b| {
        (a.at[down] * sign(down))
            .total_cmp(&(b.at[down] * sign(down)))
            .then(a.id.cmp(&b.id))
    });
    let mut from = 0;
    while from < items.len() {
        let first = items.get(from).map_or(0.0, |i| i.at[down]);
        let count = items
            .iter()
            .skip(from)
            .take_while(|i| (i.at[down] - first).abs() <= ROW)
            .count()
            .max(1);
        if let Some(row) = items.get_mut(from..from + count) {
            row.sort_by(|a, b| {
                (a.at[across] * sign(across))
                    .total_cmp(&(b.at[across] * sign(across)))
                    .then(a.id.cmp(&b.id))
            });
        }
        from += count;
    }
}

/// The pattern with everything but the running number filled in.
fn filled(
    pattern: &str,
    item: &Item,
    storeys: &BTreeMap<ObjectId, (usize, String, i64)>,
) -> String {
    let (name, level) = storeys
        .get(&item.storey)
        .map_or(("", 0), |(_, name, level)| (name.as_str(), *level));
    pattern
        .replace("{level}", &level.to_string())
        .replace("{storey}", name)
        .replace("{room}", &item.room)
}

/// Whether `pattern` has the running number once and no other unknown place.
#[must_use]
pub fn sound(pattern: &str) -> bool {
    let rest = ["{level}", "{storey}", "{room}"]
        .iter()
        .fold(pattern.to_owned(), |t, k| t.replace(k, ""));
    pattern.chars().count() <= MAX_PATTERN
        && rest.matches("{n}").count() == 1
        && !rest.replace("{n}", "").contains(['{', '}'])
}

/// The elements to number, storey by storey in their order.
fn chosen(ctx: &Context<'_>, p: &Renumber, wants_room: bool) -> Result<Vec<Item>> {
    let snapshot = ctx.snapshot();
    let key = p.kind.key();
    let is = |id: &ObjectId| spatial::type_of(snapshot, *id).as_deref() == Some(key);
    let selected = || {
        ctx.selection()
            .iter()
            .copied()
            .filter(is)
            .collect::<Vec<_>>()
    };
    let ids: BTreeSet<ObjectId> = match &p.elements {
        Some(list) if list.iter().all(|i| is(&i.0)) => list.iter().map(|i| i.0).collect(),
        Some(_) => return Err(Error::new(codes::KIND_MISMATCH)),
        None if p.storey.is_none() && p.path.is_empty() && !selected().is_empty() => {
            selected().into_iter().collect()
        }
        None => spatial::objects(snapshot, key)
            .iter()
            .map(|o| o.id)
            .collect(),
    };
    if ids.len() > MAX_ELEMENTS {
        return Err(invalid());
    }
    let rank = storeys(snapshot);
    let mut by_storey: BTreeMap<(usize, ObjectId), Vec<Item>> = BTreeMap::new();
    for id in ids {
        let Some(object) = spatial::get(snapshot, id) else {
            continue;
        };
        let Some((storey, at)) = place(snapshot, key, &object) else {
            continue;
        };
        // What is in a group definition has no storey.
        let Some((k, ..)) = rank.get(&storey) else {
            continue;
        };
        if p.storey.as_ref().is_some_and(|s| s.0 != storey) {
            continue;
        }
        let room = if wants_room {
            room_of(snapshot, key, &object, at)
        } else {
            String::new()
        };
        by_storey.entry((*k, storey)).or_default().push(Item {
            id,
            storey,
            at,
            room,
        });
    }
    let reach = p.reach.unwrap_or(5.0);
    Ok(by_storey
        .into_values()
        .flat_map(|mut items| {
            if p.path.len() > 1 {
                items.retain(|i| along(&p.path, i.at).1 <= reach);
                items.sort_by(|a, b| {
                    let (a, b) = ((along(&p.path, a.at), a.id), (along(&p.path, b.at), b.id));
                    a.0.0.total_cmp(&b.0.0).then(a.1.cmp(&b.1))
                });
            } else {
                sort(&mut items, p.order);
            }
            items
        })
        .collect())
}

fn renumber(ctx: &mut Context<'_>, p: &Renumber) -> Result<Renumbered> {
    let pattern = p.pattern.as_deref().unwrap_or("{n}").trim().to_owned();
    let (start, step) = (p.start.unwrap_or(1), p.step.unwrap_or(1));
    let digits = usize::from(p.digits.unwrap_or(1));
    if !sound(&pattern)
        || step == 0
        || digits > 9
        || p.path.len() > 1000
        || p.path.iter().flatten().any(|v| !v.is_finite())
        || p.reach.is_some_and(|r| !(0.0..=1000.0).contains(&r))
    {
        return Err(invalid());
    }
    if let Some(storey) = &p.storey {
        crate::structure::expect(ctx.snapshot(), storey.0, STOREY)?;
    }
    let items = chosen(ctx, p, pattern.contains("{room}"))?;
    if items.is_empty() {
        return Err(Error::new(codes::NOTHING_TO_NUMBER));
    }
    let snapshot = ctx.snapshot().clone();
    let key = p.kind.key();
    let at = if key == ROOM { types::room::NUMBER } else { 0 };
    let rank = storeys(&snapshot);
    let own: BTreeSet<ObjectId> = items.iter().map(|i| i.id).collect();
    // The numbers the other elements of the kind keep, by what holds them; rooms by storey, doors
    // and windows over the whole document, since a mark names one of them.
    let scope = |owner: Option<ObjectId>| if key == ROOM { owner } else { None };
    let mut taken: BTreeSet<(Option<ObjectId>, String)> = spatial::objects(&snapshot, key)
        .iter()
        .filter(|o| !own.contains(&o.id))
        .filter_map(|o| Some((scope(o.header.owner), fold(types::text(&o.values, at)?))))
        .collect();
    let mut next: BTreeMap<String, u64> = BTreeMap::new();
    let mut numbers = Vec::with_capacity(items.len());
    let mut changed = 0;
    for item in &items {
        let text = filled(&pattern, item, &rank);
        // Rooms start anew on every storey; the others would repeat a mark.
        let group = if key == ROOM {
            format!("{}\n{text}", item.storey)
        } else {
            text.clone()
        };
        let n = next.entry(group).or_insert_with(|| u64::from(start));
        let number = loop {
            let number = text.replace("{n}", &format!("{n:0digits$}"));
            *n += u64::from(step);
            if taken.insert((scope(Some(item.storey)), fold(&number))) {
                break number;
            }
        };
        let before = spatial::get(&snapshot, item.id);
        if before.and_then(|o| types::text(&o.values, at).map(str::to_owned))
            != Some(number.clone())
        {
            let field = if key == ROOM { "number" } else { "name" };
            ctx.txn()?.modify(
                item.id,
                FieldPath::new(field),
                Some(Value::String(number.clone())),
            )?;
            changed += 1;
        }
        numbers.push(Given {
            element: IdParam(item.id),
            number,
        });
    }
    ensure_valid(ctx)?;
    Ok(Renumbered { numbers, changed })
}

/// A message identifier.
struct Msg {
    message_id: &'static str,
}

/// Registers the commands of this module.
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    registry.register(CommandSpec::new(
        RENUMBER,
        Msg {
            message_id: "ab-cmd-element-renumber-label",
        }
        .message_id,
        Msg {
            message_id: "ab-cmd-element-renumber-description",
        }
        .message_id,
        |ctx: &mut Context<'_>, p: Renumber| renumber(ctx, &p),
    ))?;
    registry.register(
        CommandSpec::new(
            RENUMBER_ALONG,
            Msg {
                message_id: "ab-cmd-element-renumber-along-label",
            }
            .message_id,
            Msg {
                message_id: "ab-cmd-element-renumber-along-description",
            }
            .message_id,
            renumber_along,
        )
        .with_prompt(Arc::new(PointsPrompts {
            first: Msg {
                message_id: "ab-prompt-renumber-first",
            }
            .message_id,
            next: Msg {
                message_id: "ab-prompt-renumber-next",
            }
            .message_id,
            least: 2,
            keep: &[
                "kind", "storey", "pattern", "start", "step", "digits", "reach",
            ],
            shapes: false,
        })),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn items(points: &[[f64; 2]]) -> Vec<Item> {
        let id = arc_base::id::Identifier::from_u128;
        (1..)
            .zip(points)
            .map(|(k, at)| Item {
                id: id(k),
                storey: id(1),
                at: *at,
                room: String::new(),
            })
            .collect()
    }

    fn order(points: &[[f64; 2]], order: Order) -> Vec<[f64; 2]> {
        let mut items = items(points);
        sort(&mut items, order);
        items.iter().map(|i| i.at).collect()
    }

    #[test]
    fn rows_run_from_the_top_left_and_a_little_out_of_line_is_one_row() {
        let (a, b, c, d) = ([0.0, 9.5], [5.0, 10.0], [0.0, 0.0], [5.0, 0.4]);
        assert_eq!(order(&[c, d, b, a], Order::Rows), [a, b, c, d]);
        assert_eq!(order(&[c, d, b, a], Order::Columns), [a, c, b, d]);
        assert_eq!(order(&[c, d, b, a], Order::Around), [a, b, d, c]);
    }

    #[test]
    fn a_line_tells_how_far_along_and_beside_it_a_point_is() {
        let path = [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0]];
        assert_eq!(along(&path, [4.0, 2.0]), (4.0, 2.0));
        assert_eq!(along(&path, [12.0, 5.0]), (15.0, 2.0));
    }

    #[test]
    fn a_pattern_needs_its_number_once_and_knows_its_places() {
        assert!(sound("K{level}-{n}"));
        assert!(!sound("K{level}"));
        assert!(!sound("{n}{n}"));
        assert!(!sound("{n}{floor}"));
    }
}
