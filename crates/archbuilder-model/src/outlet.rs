//! Where a flue or an exhaust duct leaves a room: up a shaft of the storey, or through an outer
//! wall clear of the openings beside and above it.

use arc_base::ObjectId;
use arc_doc::Snapshot;

use crate::gas::{Floor, clear, ground, openings, places, plan_distance};
use crate::{lightning, names, room, spatial, types};

type P = [f64; 2];

/// How far a duct keeps from the openings of the wall it leaves through, in meters.
const FROM_OPENING: f64 = 0.3;
/// How far the wall outside is from a riser on it, in meters.
const OFF_WALL: f64 = 0.05;
/// How far a shaft may be away, in meters.
const TO_SHAFT: f64 = 15.0;
/// How high a flue ends over the building, in meters.
pub const OVER_ROOF: f64 = 1.0;

/// A place where a duct leaves a room.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Outlet {
    /// The middle of the shaft, or the point on the inner face of the wall.
    pub at: P,
    /// The direction into the room and how thick the wall is; `None` for a shaft.
    pub wall: Option<(P, f64)>,
}

impl Outlet {
    /// The way of a duct of the radius `r` at one height from `from` to the end: inside the shaft,
    /// or outside, where one that goes `up` is free of the wall.
    #[must_use]
    pub fn way(&self, from: P, r: f64, up: bool) -> Vec<P> {
        let Some((n, thick)) = self.wall else {
            return vec![[self.at[0], from[1]], self.at];
        };
        // Along the wall first, then straight out.
        let off = (from[0] - self.at[0]) * n[0] + (from[1] - self.at[1]) * n[1];
        let corner = [self.at[0] + n[0] * off, self.at[1] + n[1] * off];
        let out = thick + OFF_WALL + if up { r } else { 0.0 };
        vec![corner, [self.at[0] - n[0] * out, self.at[1] - n[1] * out]]
    }
}

/// The outlet nearest to `from` for a duct of the radius `r` that leaves `room` at the height `z`:
/// the nearest shaft, else a place on an outer wall over the ground. A duct that goes `up` outside
/// keeps clear of the openings above as well.
#[must_use]
pub fn nearest(
    snapshot: &Snapshot,
    (storey, room): (ObjectId, ObjectId),
    from: P,
    (z, r): (f64, f64),
    up: bool,
) -> Option<Outlet> {
    let floor = Floor::of(snapshot, storey);
    let shaft = floor
        .rooms
        .iter()
        .filter(|(e, _)| e.id != room && is_shaft(&e.room.name))
        .map(|(e, _)| e.room.point)
        .filter(|p| plan_distance(*p, from) < TO_SHAFT)
        .min_by(|a, b| plan_distance(*a, from).total_cmp(&plan_distance(*b, from)));
    if let Some(at) = shaft {
        return Some(Outlet { at, wall: None });
    }
    if z - r < ground(snapshot) {
        return None;
    }
    let (_, boundary) = floor.rooms.iter().find(|(e, _)| e.id == room)?;
    let openings = openings(snapshot);
    places(&floor, storey, boundary, from)
        .into_iter()
        .filter(|(_, behind)| behind.open)
        .find(|(seat, _)| {
            openings.iter().all(|o| {
                let over = up && o.z[1] > z;
                let at = if over { z.max(o.z[0]) } else { z };
                clear(o, [seat.at[0], seat.at[1], at], r) >= FROM_OPENING
            })
        })
        .map(|(seat, behind)| Outlet {
            at: seat.at,
            wall: Some((seat.inward, behind.thick)),
        })
}

/// Whether a room of this name is a shaft for ducts and flues.
fn is_shaft(name: &str) -> bool {
    let name = names::fold(name);
    ["shaft", "saft", "chimney", "baca"]
        .iter()
        .any(|w| name.contains(w))
}

/// The highest point of the buildings, above the project's zero: their roofs, else the rooms.
#[must_use]
pub fn top(snapshot: &Snapshot) -> f64 {
    let roofs = lightning::shapes(snapshot).into_iter().map(|s| s.top);
    let storeys = spatial::objects(snapshot, types::STOREY);
    let rooms = storeys
        .iter()
        .flat_map(|s| room::of_storey(snapshot, s.id))
        .map(|r| r.top);
    roofs.chain(rooms).fold(f64::MIN, f64::max)
}
