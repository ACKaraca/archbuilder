//! Escape lighting: where emergency lights and exit signs go on the ways out, and where they are
//! missing.
//!
//! The places follow EN 1838: a light within two meters of every exit, stair and change of
//! direction, light all along the way, and light over every room larger than 60 m². A sign shows
//! every exit and every turn. Everything is read from the model and nothing is kept; it is a help
//! for the designer and never a statement of compliance.

use std::collections::BTreeMap;

use arc_base::ObjectId;
use arc_doc::Snapshot;

use crate::family::loaded::{self, Component};
use crate::fire_water::{self, is_common};
use crate::floor::Boundary;
use crate::room::Entry;
use crate::types::COMPONENT;
use crate::{spatial, travel};

type P = [f64; 2];

/// How near to an exit, a stair or a turn a light is, in meters.
pub const NEAR: f64 = 2.0;
/// How far apart lights along a way are, in meters.
pub const SPACING: f64 = 10.0;
/// The area from which a room is lit all over, in m².
pub const LARGE: f64 = 60.0;
/// The clear width of a way out, in meters.
const WIDTH: f64 = 0.6;
/// How far from an exit or a stair its sign may be, in meters.
const SIGN_NEAR: f64 = 3.0;
/// The shortest legs of a way that make a turn, in meters, and the cosine of the least turn.
const LEG: f64 = 1.0;
const TURN: f64 = 0.75;

fn apart(a: P, b: P) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// Why a light is needed at a point.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Why {
    /// An exit to the outside.
    Exit,
    /// The foot or the top of a stair.
    Stair,
    /// The way out changes its direction.
    Turn,
    /// The way out.
    Way,
    /// A large room.
    Open,
}

impl Why {
    /// Its name in commands and reports.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Exit => "exit",
            Self::Stair => "stair",
            Self::Turn => "turn",
            Self::Way => "way",
            Self::Open => "large_room",
        }
    }

    /// How far from the point the light may be, in meters.
    const fn reach(self) -> f64 {
        match self {
            Self::Exit | Self::Stair | Self::Turn => NEAR,
            Self::Way => SPACING / 2.0 + 0.5,
            // Half the diagonal of a field of light.
            Self::Open => SPACING * std::f64::consts::FRAC_1_SQRT_2 + 0.5,
        }
    }
}

/// A point that needs light, with its room.
struct Need {
    why: Why,
    at: P,
    room: usize,
    /// The direction one comes from, for a sign.
    from: Option<P>,
}

/// A new light or sign.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Seat {
    /// Whether it is a sign.
    pub sign: bool,
    /// The storey.
    pub storey: ObjectId,
    /// Where it hangs under the ceiling, or a point in the room before the exit door.
    pub at: P,
    /// The direction a sign faces.
    pub facing: P,
    /// The exit door a sign hangs over.
    pub door: Option<P>,
}

/// What is missing.
#[derive(Debug, Clone, PartialEq)]
pub enum Finding {
    /// Points of a room without light, with their number.
    Dark(ObjectId, String, Why, usize),
    /// Exits, stairs or turns of a room without a sign, with their number.
    NoSign(ObjectId, String, Why, usize),
    /// There is no way out of the room.
    NoWay(ObjectId, String),
}

/// The escape lighting of a storey.
#[derive(Debug, Clone, PartialEq)]
pub struct Storey {
    /// The storey.
    pub id: ObjectId,
    /// Its name.
    pub name: String,
    /// Its emergency lights.
    pub lights: usize,
    /// Its exit signs.
    pub signs: usize,
    /// What is missing.
    pub findings: Vec<Finding>,
}

/// The lights and the signs of `storey`.
fn there(snapshot: &Snapshot, storey: ObjectId) -> [Vec<P>; 2] {
    let mut out = [Vec::new(), Vec::new()];
    for object in spatial::children(snapshot, COMPONENT, storey) {
        let Some(c) = Component::of(&object) else {
            continue;
        };
        let Ok(resolved) = loaded::resolve(snapshot, &c) else {
            continue;
        };
        let named = &resolved.definition.header.ifc_type;
        let [lights, signs] = &mut out;
        if named.eq_ignore_ascii_case("SECURITYLIGHTING") {
            lights.push(c.origin);
        } else if named.eq_ignore_ascii_case("EXITSIGN") {
            signs.push(c.origin);
        }
    }
    out
}

/// The room `p` is in, else the one beside it with a point in it.
fn into(boundaries: &[Boundary], p: P) -> Option<(usize, P)> {
    let of = |q: P| boundaries.iter().position(|b| b.contains(q));
    if let Some(i) = of(p) {
        return Some((i, p));
    }
    [0.5, 0.9].into_iter().find_map(|far| {
        (0..8).find_map(|k| {
            let (s, c) = (f64::from(k) * std::f64::consts::FRAC_PI_4).sin_cos();
            let q = [p[0] + c * far, p[1] + s * far];
            Some((of(q)?, q))
        })
    })
}

/// The points of `storey` that need light: exits, stairs and turns first.
fn needs(snapshot: &Snapshot, storey: ObjectId, rooms: &[Entry]) -> Vec<Need> {
    let boundaries: Vec<Boundary> = rooms.iter().map(|r| r.footprint.boundary()).collect();
    let mut out: Vec<Need> = Vec::new();
    let mut add = |why: Why, p: P, from: Option<P>| {
        let Some((room, at)) = into(&boundaries, p) else {
            return;
        };
        // An exit keeps the place of its door.
        let at = if why == Why::Exit { p } else { at };
        let again = out.iter().any(|n| {
            let near = if why == Why::Way { SPACING / 2.0 } else { 1.0 };
            n.room == room && apart(n.at, at) < near
        });
        if !again {
            out.push(Need {
                why,
                at,
                room,
                from,
            });
        }
    };
    for (_, _, at) in travel::doors_out(snapshot, storey) {
        add(Why::Exit, at, None);
    }
    for (placed, arrives) in travel::stairs(snapshot, storey) {
        if let Ok(layout) = &placed.layout {
            add(Why::Stair, travel::stair_end(layout, arrives), None);
        }
    }
    let ways: Vec<Vec<P>> = travel::escapes(snapshot, storey, WIDTH)
        .into_iter()
        .filter_map(|e| Some(e.path?.points))
        .collect();
    let lit = |p: P| {
        boundaries
            .iter()
            .position(|b| b.contains(p))
            .and_then(|i| rooms.get(i))
            .is_some_and(|r| is_common(r) || r.area().is_some_and(|a| a > LARGE))
    };
    for way in &ways {
        for w in way.windows(3) {
            let [a, b, c] = [w[0], w[1], w[2]];
            let (before, after) = (apart(a, b), apart(b, c));
            let turn = (b[0] - a[0]) * (c[0] - b[0]) + (b[1] - a[1]) * (c[1] - b[1]);
            let sharp = before > LEG && after > LEG && turn < TURN * before * after;
            if sharp && lit(b) {
                add(Why::Turn, b, Some([0, 1].map(|i| (a[i] - b[i]) / before)));
            }
        }
    }
    for way in &ways {
        // From the exit back, a point every meter.
        let back: Vec<P> = way.iter().rev().copied().collect();
        for w in back.windows(2) {
            let long = apart(w[0], w[1]);
            let mut t = 0.0;
            while t < long {
                let p = [0, 1].map(|i| w[0][i] + (w[1][i] - w[0][i]) * t / long);
                if lit(p) {
                    add(Why::Way, p, None);
                }
                t += 1.0;
            }
        }
    }
    for (i, (room, boundary)) in rooms.iter().zip(&boundaries).enumerate() {
        if room.area().is_some_and(|a| a > LARGE) {
            let most = SPACING * std::f64::consts::SQRT_2;
            let all = fire_water::spread(boundary, most, SPACING * SPACING);
            out.extend(all.into_iter().map(|at| Need {
                why: Why::Open,
                at,
                room: i,
                from: None,
            }));
        }
    }
    out
}

/// Whether one of `lights` lights `need`; through a wall it does not.
fn covered(need: &Need, boundary: &Boundary, lights: &[P]) -> bool {
    lights
        .iter()
        .any(|l| apart(*l, need.at) <= need.why.reach() + 0.01 && boundary.contains(*l))
}

/// Whether one of `signs` shows what `need` is.
fn shown(need: &Need, signs: &[P]) -> bool {
    signs.iter().any(|s| apart(*s, need.at) <= SIGN_NEAR)
}

/// The new lights and signs of `storey`; what it has already stays and counts.
#[must_use]
pub fn seats(snapshot: &Snapshot, storey: ObjectId) -> Vec<Seat> {
    let rooms = fire_water::rooms(snapshot, storey);
    let [mut lights, mut signs] = there(snapshot, storey);
    let mut hanging = fire_water::components(snapshot, storey);
    let mut out = Vec::new();
    for need in needs(snapshot, storey, &rooms) {
        let Some(room) = rooms.get(need.room) else {
            continue;
        };
        let boundary = room.footprint.boundary();
        let (s, c) = fire_water::longest_edge(&room.footprint.polygon).sin_cos();
        let door = (need.why == Why::Exit).then_some(need.at);
        let inside = into(std::slice::from_ref(&boundary), need.at).map_or(need.at, |i| i.1);
        if !covered(&need, &boundary, &lights) {
            let at = fire_water::beside(&boundary, &hanging, inside, [c, s]);
            hanging.push(at);
            lights.push(at);
            out.push(Seat {
                sign: false,
                storey,
                at,
                facing: [s, -c],
                door: None,
            });
        }
        if matches!(need.why, Why::Exit | Why::Stair | Why::Turn) && !shown(&need, &signs) {
            // Before a stair it faces the longest way of the room.
            // It hangs square to the room, toward the side one comes from.
            let facing = need.from.map_or([c, s], |f| {
                [[c, s], [-s, c], [-c, -s], [s, -c]]
                    .into_iter()
                    .max_by(|a, b| {
                        let along = |d: &P| d[0] * f[0] + d[1] * f[1];
                        along(a).total_cmp(&along(b))
                    })
                    .unwrap_or(f)
            });
            let at = if door.is_some() {
                inside
            } else {
                fire_water::beside(&boundary, &hanging, inside, [-facing[1], facing[0]])
            };
            hanging.push(at);
            signs.push(need.at);
            out.push(Seat {
                sign: true,
                storey,
                at,
                facing,
                door,
            });
        }
    }
    out
}

/// The lights and signs of the storeys with rooms, and what is missing.
#[must_use]
pub fn report(snapshot: &Snapshot) -> Vec<Storey> {
    let mut out = Vec::new();
    for building in spatial::buildings(snapshot) {
        for placed in spatial::storeys(snapshot, building.id) {
            let id = placed.storey.id;
            let rooms = fire_water::rooms(snapshot, id);
            if rooms.is_empty() {
                continue;
            }
            let [lights, signs] = there(snapshot, id);
            let mut missing: BTreeMap<(usize, Why, bool), usize> = BTreeMap::new();
            for need in needs(snapshot, id, &rooms) {
                let Some(room) = rooms.get(need.room) else {
                    continue;
                };
                if !covered(&need, &room.footprint.boundary(), &lights) {
                    *missing.entry((need.room, need.why, false)).or_default() += 1;
                }
                let signed = matches!(need.why, Why::Exit | Why::Stair | Why::Turn);
                if signed && !shown(&need, &signs) {
                    *missing.entry((need.room, need.why, true)).or_default() += 1;
                }
            }
            let mut findings: Vec<Finding> = missing
                .into_iter()
                .filter_map(|((room, why, sign), n)| {
                    let room = rooms.get(room)?;
                    let name = room.room.name.clone();
                    Some(if sign {
                        Finding::NoSign(room.id, name, why, n)
                    } else {
                        Finding::Dark(room.id, name, why, n)
                    })
                })
                .collect();
            let closed = travel::escapes(snapshot, id, WIDTH)
                .into_iter()
                .filter(|e| e.path.is_none());
            findings.extend(closed.map(|e| Finding::NoWay(e.room, e.name)));
            out.push(Storey {
                id,
                name: crate::element_type::name(&placed.storey).to_owned(),
                lights: lights.len(),
                signs: signs.len(),
                findings,
            });
        }
    }
    out
}
