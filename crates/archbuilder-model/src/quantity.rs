//! Base quantity rules (AB-SCHED-012): the one computation of the base quantities of every
//! element kind — length, width, height, perimeter, net and gross area, net and gross volume.
//! Schedules, material takeoffs and IFC quantity sets read these rules; no other code recomputes
//! a base quantity. Every value is in the model's base units: meters, square meters, cubic
//! meters.
//!
//! The measurement method, per kind:
//!
//! - **Wall:** the length of the baseline; the width the thickness; the height the constrained
//!   height ([`crate::wall::Wall::of`]), or the height of the solid clipped under the roof the top
//!   is attached to; the footprint area the length times the thickness, the
//!   same net and gross (no opening reaches the wall's footprint measure); the side area one
//!   face, the length times the height, openings in; the net volume the cleaned layers with the
//!   openings of the hosted doors and windows cut ([`crate::cleanup::wall_net_volume`]); the
//!   gross volume the same layers with the openings in.
//! - **Floor:** the width the thickness; the perimeter of the boundary; the net area the
//!   boundary, holes out; the gross area the outer loop, holes in; the volumes the areas times
//!   the thickness.
//! - **Room:** the net area at the interior wall faces, the shafts through it out; the gross
//!   area to the center lines of the walls; the perimeter the outer loop and every hole; the
//!   height under the surface that bounds the room; the net volume under that surface; the
//!   gross volume the gross area times the height.
//! - **Ceiling:** the width the thickness; the net area the openings through it out; the gross
//!   area the raw boundary before the openings.
//! - **Roof:** the gross area the sloped surface; the projected area its plan area. A roof by
//!   extrusion the same, from its own surface.
//! - **Stair:** the length the sum of the runs; the width of the runs; the net area the plan
//!   footprint; the net volume of the body.
//! - **Ramp:** the length of the run and both landings; the width; the net area the plan
//!   footprint; the net volume of the body; the height the rise.
//! - **Railing:** the length of the path along the walking surface.
//! - **Door, window, wall opening:** the width and height of the opening; the net area their
//!   product.
//!
//! The kinds that carry no material of their own — shafts and vertical openings are voids
//! their hosts already count net — have no rule and no row in a schedule. Voids aside, a kind
//! without a readable derivation has a row whose missing measures are absent.

use arc_base::ObjectId;
use arc_doc::{Object, Snapshot};

use crate::cleanup;
use crate::floor;
use crate::insert::{self, Insert};
use crate::join;
use crate::railing;
use crate::ramp;
use crate::roof;
use crate::roof_extrusion;
use crate::room::{self, Entry};
use crate::spatial;
use crate::stair;
use crate::types::{
    CEILING, DOOR, FLOOR, RAILING, RAMP, ROOF, ROOF_EXTRUSION, ROOM, STAIR, WALL, WALL_OPENING,
    WINDOW,
};
use crate::wall::{self, Wall};

/// The base quantities of one element, by the measurement method of its kind: `None` is a
/// measure the kind does not have, or the element does not have yet (a room that is not enclosed
/// has no area).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Quantities {
    /// The linear measure: a wall's baseline, a stair's runs, a ramp's run and landings, a
    /// railing's path.
    pub length: Option<f64>,
    /// The measure across: a wall's thickness, a floor's or ceiling's thickness, a stair's or
    /// ramp's width, an opening's width.
    pub width: Option<f64>,
    /// The vertical measure: a wall's or room's height, an opening's height, a ramp's rise.
    pub height: Option<f64>,
    /// The boundary length: a floor's boundary, a room's outer loop and holes.
    pub perimeter: Option<f64>,
    /// The plan area with the voids out: a floor's holes, a room's shafts, a ceiling's openings.
    pub net_area: Option<f64>,
    /// The plan area before the voids: a floor's outer loop, a room to the wall center lines, a
    /// ceiling's raw boundary.
    pub gross_area: Option<f64>,
    /// The area of one side face, openings in: a wall's length times its height.
    pub side_area: Option<f64>,
    /// The area projected onto the plan: a roof's plan area.
    pub projected_area: Option<f64>,
    /// The volume with the voids out: a wall's openings cut, a room under its bounding surface.
    pub net_volume: Option<f64>,
    /// The volume before the voids: a wall's layers with the openings in.
    pub gross_volume: Option<f64>,
    /// The volume the element shares with bodies it is not joined to: it is counted in the
    /// volumes above and in those of the other body too. `None` for an element that shares none.
    pub shared_volume: Option<f64>,
}

/// The base quantities of the wall `object`: its constrained measures and the volumes of its
/// cleaned layers. `None` when the record is not a readable wall; a volume is `None` when its
/// layers cannot be made.
///
/// A wall whose top follows a roof is as high as the clipped solid; a wall with no cleaned layers
/// is measured by its plain solid, the openings of its doors and windows cut for the net volume.
#[must_use]
pub fn wall(snapshot: &Snapshot, object: &Object) -> Option<Quantities> {
    let wall = Wall::of(snapshot, object)?;
    let length = wall.length();
    let footprint = join::footprint_of(snapshot, object).unwrap_or_else(|| wall.plain_footprint());
    let level = object
        .header
        .owner
        .and_then(|id| spatial::get(snapshot, id))
        .map_or(0.0, |s| spatial::storey_elevation(snapshot, &s));
    let clipped = insert::attached_roof(snapshot, object)
        .and_then(|(_, surface)| wall::under_roof(&wall, footprint, level, &surface).ok());
    let height = clipped.as_ref().map_or(wall.height, |solid| {
        solid.bounding_box().max().z - (level + wall.base_offset)
    });
    // A wall that joins and cuts leave nothing of has no pieces and counts nothing.
    let consumed = || !crate::bodies::takers(snapshot, object.id).is_empty();
    let whole = cleanup::wall_pieces_whole(snapshot, object)
        .and_then(Result::ok)
        .filter(|pieces| !pieces.is_empty() || consumed());
    let (gross_volume, net_volume) = if let Some(pieces) = &whole {
        let sum = |p: &[cleanup::Piece]| p.iter().map(|x| x.solid.volume()).sum::<f64>();
        (
            Some(sum(pieces)),
            cleanup::wall_net_volume(snapshot, object),
        )
    } else {
        let gross = match &clipped {
            Some(solid) => Some(solid.volume()),
            None => wall.solid_in(footprint, level).ok().map(|s| s.volume()),
        };
        let net = insert::wall_solid(snapshot, object)
            .and_then(Result::ok)
            .map(|s| s.volume());
        (gross, net)
    };
    let plan = length * wall.thickness;
    Some(Quantities {
        length: Some(length),
        width: Some(wall.thickness),
        height: Some(height),
        net_area: Some(plan),
        gross_area: Some(plan),
        side_area: Some(length * height),
        net_volume,
        gross_volume,
        ..Quantities::default()
    })
}

/// The base quantities of the floor slab `object`. `None` when the record is not a readable
/// floor.
#[must_use]
pub fn floor(snapshot: &Snapshot, object: &Object) -> Option<Quantities> {
    let derived = floor::Derived::of(snapshot, object)?;
    let thickness = derived.floor.thickness;
    let net = derived.area();
    // The outer loop before the holes, as the IFC quantities of the slab measure it.
    let loops = derived.boundary.faceted(floor::FLAT_CHORD).loops;
    let gross = loops
        .first()
        .map_or(0.0, |outer| floor::signed_area(outer).abs());
    Some(Quantities {
        width: Some(thickness),
        perimeter: Some(derived.boundary.perimeter()),
        net_area: Some(net),
        gross_area: Some(gross),
        net_volume: Some(derived.volume()),
        gross_volume: Some(gross * thickness),
        ..Quantities::default()
    })
}

/// The base quantities of the room `entry`, from its derived footprint and shape.
#[must_use]
pub fn room(snapshot: &Snapshot, entry: &Entry) -> Quantities {
    let shape = room::shape(snapshot, entry);
    let height = shape
        .as_ref()
        .map_or_else(|| (entry.top - entry.base).max(0.0), |s| s.height);
    let gross_area = entry.footprint.gross_area();
    Quantities {
        height: Some(height),
        perimeter: entry.perimeter(),
        net_area: room::net_area(snapshot, entry),
        gross_area,
        net_volume: room::net_volume(snapshot, entry),
        gross_volume: gross_area.map(|a| a * height),
        ..Quantities::default()
    }
}

/// The base quantities of the ceiling `object`. `None` when the record is not a readable
/// ceiling.
#[must_use]
pub fn ceiling(snapshot: &Snapshot, object: &Object) -> Option<Quantities> {
    let owned = spatial::get(snapshot, object.id)?;
    let derived = crate::ceiling::derived(snapshot, &owned)?;
    let thickness = derived.ceiling.thickness();
    let net = derived.boundary.faceted(floor::FLAT_CHORD).area();
    let gross = derived
        .raw
        .faceted(floor::FLAT_CHORD)
        .loops
        .first()
        .map_or(0.0, |outer| floor::signed_area(outer).abs());
    Some(Quantities {
        width: Some(thickness),
        net_area: Some(net),
        gross_area: Some(gross),
        net_volume: Some(derived.volume()),
        ..Quantities::default()
    })
}

/// The base quantities of the roof `object`: the sloped surface and its plan projection.
/// `None` when the record is not a readable roof.
#[must_use]
pub fn roof(snapshot: &Snapshot, object: &Object) -> Option<Quantities> {
    let derived = roof::Derived::of(snapshot, object).ok()?;
    let sloped: f64 = derived
        .surface
        .pieces()
        .iter()
        .map(|p| {
            let g = p.plane.grad;
            crate::terrain::double_area(&p.points).abs() / 2.0
                * (1.0 + g[0] * g[0] + g[1] * g[1]).sqrt()
        })
        .sum();
    Some(Quantities {
        gross_area: Some(sloped),
        projected_area: Some(derived.surface.plan_area()),
        ..Quantities::default()
    })
}

/// The base quantities of the roof by extrusion `object`. `None` when the record is not a
/// readable roof.
#[must_use]
pub fn roof_extrusion(snapshot: &Snapshot, object: &Object) -> Option<Quantities> {
    let derived = roof_extrusion::Derived::of(snapshot, object).ok()?;
    let projected: f64 = derived
        .pieces()
        .iter()
        .map(|p| crate::terrain::double_area(&p.points).abs() / 2.0)
        .sum();
    Some(Quantities {
        gross_area: Some(derived.surface_area()),
        projected_area: Some(projected),
        ..Quantities::default()
    })
}

/// The base quantities of the stair `object`, from its layout. `None` when the record is not a
/// readable stair or has no layout (no level to arrive at).
#[must_use]
pub fn stair(snapshot: &Snapshot, object: &Object) -> Option<Quantities> {
    let placed = stair::Placed::of(snapshot, object)?;
    let layout = placed.layout.ok()?;
    let length = layout.runs.iter().map(|r| r.length).sum::<f64>();
    Some(Quantities {
        length: Some(length),
        width: Some(placed.stair.width),
        height: Some(layout.height),
        net_area: Some(floor::signed_area(&layout.footprint()).abs()),
        net_volume: Some(layout.volume()),
        ..Quantities::default()
    })
}

/// The base quantities of the ramp `object`, from its layout. `None` when the record is not a
/// readable ramp.
#[must_use]
pub fn ramp(snapshot: &Snapshot, object: &Object) -> Option<Quantities> {
    let placed = ramp::Placed::of(snapshot, object)?;
    let layout = placed.layout.ok()?;
    Some(Quantities {
        length: Some(layout.total_length()),
        width: Some(placed.ramp.width),
        height: Some(layout.height),
        net_area: Some(floor::signed_area(&layout.footprint()).abs()),
        net_volume: Some(layout.volume()),
        ..Quantities::default()
    })
}

/// The base quantities of the railing `object`: the length of its path. `None` when the record
/// is not a readable railing.
#[must_use]
pub fn railing(snapshot: &Snapshot, object: &Object) -> Option<Quantities> {
    let derived = railing::Derived::of(snapshot, object).ok()?;
    Some(Quantities {
        length: Some(derived.length()),
        ..Quantities::default()
    })
}

/// The base quantities of a run: its length, its size, its outside surface and the volume of
/// its clear section. `None` when the record is not a readable run.
#[must_use]
pub fn run(object: &Object) -> Option<Quantities> {
    let r = crate::run::Run::from_values(&object.values)?;
    let (width, height) = r.outer();
    Some(Quantities {
        length: Some(r.length()),
        width: Some(width),
        height: Some(height),
        side_area: Some(r.surface_area()),
        net_volume: Some(r.section_area() * r.length()),
        ..Quantities::default()
    })
}

/// The base quantities of the door, window or wall opening `object`: the measures of its
/// opening. `None` when the record is not a readable insert.
#[must_use]
pub fn insert(snapshot: &Snapshot, object: &Object) -> Option<Quantities> {
    Insert::of(snapshot, object).map(|item| opening(&item))
}

/// The base quantities of the opening of `item`: for an insert that has no record of its own, such
/// as a panel of a curtain wall.
#[must_use]
pub fn opening(item: &Insert) -> Quantities {
    Quantities {
        width: Some(item.width),
        height: Some(item.height),
        net_area: Some(item.width * item.height),
        ..Quantities::default()
    }
}

/// The base quantities of the element `object`, by the rule of its kind: the one entry point a
/// schedule, takeoff or quantity set calls. `None` when the kind has no rule (the spatial
/// structure, datums, and the voids their hosts already count net) or the record is unreadable.
///
/// A room is measured through the entry its storey derives; an unenclosed room keeps its row
/// with the plan measures absent.
#[must_use]
pub fn of(snapshot: &Snapshot, object: &Object) -> Option<Quantities> {
    let mut found = measured(snapshot, object)?;
    // Quantities are not reduced by an overlap: the element says how much it shares instead.
    let key = spatial::type_of(snapshot, object.id)?;
    if crate::bodies::KINDS.contains(&key.as_str()) {
        // Where three bodies stand in one place the pairs name the common part more than once:
        // an element never shares more than it has.
        let own = found.gross_volume.or(found.net_volume).unwrap_or(f64::MAX);
        let shared = crate::bodies::shared_volume(snapshot, object.id).min(own);
        found.shared_volume = (shared > 0.0).then_some(shared);
    }
    Some(found)
}

/// The quantities the element itself has, without what it shares with others.
fn measured(snapshot: &Snapshot, object: &Object) -> Option<Quantities> {
    match spatial::type_of(snapshot, object.id)?.as_str() {
        WALL => wall(snapshot, object),
        FLOOR => floor(snapshot, object),
        ROOM => {
            let entry = entry_of(snapshot, object)?;
            Some(room(snapshot, &entry))
        }
        CEILING => ceiling(snapshot, object),
        ROOF => roof(snapshot, object),
        ROOF_EXTRUSION => roof_extrusion(snapshot, object),
        STAIR => stair(snapshot, object),
        RAMP => ramp(snapshot, object),
        RAILING => railing(snapshot, object),
        crate::types::RUN => run(object),
        DOOR | WINDOW | WALL_OPENING => insert(snapshot, object),
        k if crate::structural::KINDS.contains(&k) => structural(snapshot, object),
        _ => None,
    }
}

/// The base quantities of a structural element: its length along the axis (a beam's cut length)
/// and its volume.
fn structural(snapshot: &Snapshot, object: &Object) -> Option<Quantities> {
    let body = crate::structural::body(snapshot, object)?;
    Some(Quantities {
        length: Some(body.length),
        width: Some(body.section.width),
        height: Some(body.section.depth),
        net_volume: Some(body.volume),
        gross_volume: Some(body.volume),
        ..Quantities::default()
    })
}

/// The derived entry of the room record `object`, from the storey that owns it.
fn entry_of(snapshot: &Snapshot, object: &Object) -> Option<Entry> {
    let owner: ObjectId = object.header.owner?;
    room::of_storey(snapshot, owner)
        .into_iter()
        .find(|entry| entry.id == object.id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::register_types;
    use crate::room::{Footprint, State};
    use crate::types::{self, PROJECT, STOREY, WALL};
    use crate::wall::LocationLine;
    use arc_base::id::Identifier;
    use arc_doc::{Header, SchemaVersion, TypeRegistry, Value, WorkingSet};
    use std::sync::Arc;

    fn id(n: u128) -> ObjectId {
        ObjectId::from_u128(n)
    }

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1.0e-9
    }

    /// A snapshot of a project, a site, a building, two levels, a storey and the walls named by
    /// their baseline end points, all 0.2 m thick and 3 m high, centered on the baseline.
    fn house(walls: &[(f64, f64, f64, f64)]) -> (Snapshot, ObjectId) {
        let mut registry = TypeRegistry::new();
        register_types(&mut registry).unwrap();
        let base = Snapshot::empty(Arc::new(registry));
        let mut set = WorkingSet::new(&base);
        let v = SchemaVersion::new(1, 0);
        let owned = |owner: u128| Header {
            owner: Some(id(owner)),
            ..Header::default()
        };
        let named = |n: &str| Some(Value::String(n.to_owned()));
        let level = |name: &str, z: f64| {
            vec![
                Some(Value::String(name.to_owned())),
                Some(types::length(z)),
                Some(Value::Enum(0)),
                Some(Value::Bool(true)),
            ]
        };
        let mut items: Vec<(&'static str, Object)> = vec![
            (
                PROJECT,
                Object::new(id(1), v, Header::default(), vec![named("P")]),
            ),
            (
                types::SITE,
                Object::new(id(2), v, owned(1), vec![named("S")]),
            ),
            (
                types::BUILDING,
                Object::new(
                    id(3),
                    v,
                    owned(2),
                    vec![named("B"), Some(types::length(0.0)), None],
                ),
            ),
            (
                types::LEVEL,
                Object::new(id(10), v, owned(3), level("L0", 0.0)),
            ),
            (
                types::LEVEL,
                Object::new(id(11), v, owned(3), level("L1", 3.0)),
            ),
            (
                STOREY,
                Object::new(
                    id(12),
                    v,
                    owned(3),
                    vec![named("Ground Floor"), Some(Value::Reference(id(10)))],
                ),
            ),
        ];
        for (k, (sx, sy, ex, ey)) in walls.iter().enumerate() {
            let k = u128::try_from(k).unwrap();
            items.push((
                WALL,
                Object::new(
                    id(100 + k),
                    v,
                    owned(12),
                    vec![
                        named("W"),
                        Some(types::length(*sx)),
                        Some(types::length(*sy)),
                        Some(types::length(*ex)),
                        Some(types::length(*ey)),
                        Some(types::length(0.2)),
                        Some(types::length(3.0)),
                        Some(types::length(0.0)),
                        Some(Value::Enum(LocationLine::Center.code())),
                    ],
                ),
            ));
        }
        for (key, object) in items {
            set.create(key, object).unwrap();
        }
        let snapshot = set.current().clone();
        let wall = spatial::objects(&snapshot, WALL)[0].clone();
        (snapshot, wall.id)
    }

    #[test]
    fn the_wall_rule_measures_the_baseline_and_the_cleaned_layers() {
        let (snapshot, wall) = house(&[(0.0, 0.0, 10.0, 0.0)]);
        let object = spatial::get(&snapshot, wall).unwrap();
        let found = super::wall(&snapshot, &object).unwrap();
        assert!(close(found.length.unwrap_or_default(), 10.0));
        assert!(close(found.width.unwrap_or_default(), 0.2));
        assert!(close(found.height.unwrap_or_default(), 3.0));
        // The footprint: 10 x 0.2, the side face: 10 x 3.
        assert!(close(found.net_area.unwrap_or_default(), 2.0));
        assert!(close(found.gross_area.unwrap_or_default(), 2.0));
        assert!(close(found.side_area.unwrap_or_default(), 30.0));
        // One lone wall, no openings: the net and gross volumes are the prism itself.
        let net = found.net_volume.unwrap();
        let gross = found.gross_volume.unwrap();
        assert!(close(net, 6.0), "{net}");
        assert!(close(gross, 6.0), "{gross}");
        assert_eq!(found, super::of(&snapshot, &object).unwrap());
    }

    #[test]
    fn the_room_rule_reads_the_derived_entry() {
        let mut registry = TypeRegistry::new();
        register_types(&mut registry).unwrap();
        let snapshot = Snapshot::empty(Arc::new(registry));
        let entry = Entry {
            id: id(50),
            room: crate::room::Room {
                name: "Living".into(),
                number: Some("101".into()),
                point: [5.0, 3.0],
                department: None,
                finishes: [None, None, None, None],
                upper_level: None,
                upper_offset: 0.0,
                base_offset: 0.0,
                label: None,
            },
            footprint: Footprint {
                state: State::Enclosed,
                polygon: vec![[0.0, 0.0], [4.0, 0.0], [4.0, 3.0], [0.0, 3.0]],
                holes: Vec::new(),
                gross: 4.4 * 3.4,
            },
            base: 0.0,
            top: 3.0,
        };
        let found = room(&snapshot, &entry);
        // 4 x 3 clear, 2 x (4 + 3) around, 4.4 x 3.4 to the wall center lines, 3 m high.
        assert!(close(found.net_area.unwrap_or_default(), 12.0));
        assert!(close(found.perimeter.unwrap_or_default(), 14.0));
        assert!(close(found.gross_area.unwrap_or_default(), 4.4 * 3.4));
        assert!(close(found.height.unwrap_or_default(), 3.0));
        assert!(close(found.net_volume.unwrap_or_default(), 36.0));
        assert!(close(
            found.gross_volume.unwrap_or_default(),
            4.4 * 3.4 * 3.0
        ));
    }

    #[test]
    fn a_kind_without_a_rule_has_no_quantities() {
        let mut registry = TypeRegistry::new();
        register_types(&mut registry).unwrap();
        let snapshot = Snapshot::empty(Arc::new(registry));
        let object = Object::new(
            id(60),
            SchemaVersion::new(1, 0),
            Header::default(),
            vec![Some(Value::String("G".into()))],
        );
        assert_eq!(of(&snapshot, &object), None);
    }
}
