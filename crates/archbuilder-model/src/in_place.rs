//! Elements modeled in place (AB-FAM-003): a component whose family belongs to it alone, or a mass
//! whose body is a definition. Here is what their category makes of them beyond a body: a wall of
//! a free shape bounds rooms.

use std::sync::Arc;

use arc_base::ObjectId;
use arc_base::math::{Point3, Vector3};
use arc_base::{Limits, Tolerance};
use arc_doc::{Object, Snapshot};
use arc_geom::Plane3;

use crate::family::def::{Category, Definition, Hosting, IN_PLACE, Scope};
use crate::family::loaded::{self, Component};
use crate::separation::Separation;
use crate::spatial;
use crate::types::{self, COMPONENT, FAMILY, FAMILY_TYPE};
use crate::wall::Wall;

/// The height above the storey at which the outline of a free wall bounds a room, in meters; a
/// lower or higher one is taken at its middle.
const BREAST: f64 = 1.0;
/// How near the lines are to the outline, in meters.
const CLOSE: f64 = 0.005;
/// The least length of a side, in meters.
const LEAST_SIDE: f64 = 0.001;
/// The most sides of free walls one storey looks at.
const MAX_SIDES: usize = 20_000;

/// The components of `storey` whose family is of the category wall.
#[must_use]
pub fn free_walls(snapshot: &Snapshot, storey: ObjectId) -> Vec<Arc<Object>> {
    let wall = Category::Wall.name();
    let families: Vec<ObjectId> = spatial::objects(snapshot, FAMILY)
        .iter()
        .filter(|o| types::text(&o.values, types::family::CATEGORY) == Some(wall))
        .map(|o| o.id)
        .collect();
    if families.is_empty() {
        return Vec::new();
    }
    let kinds: Vec<ObjectId> = spatial::objects(snapshot, FAMILY_TYPE)
        .iter()
        .filter_map(|o| loaded::FamilyType::of(o))
        .filter(|t| families.contains(&t.family))
        .map(|t| t.id)
        .collect();
    spatial::children(snapshot, COMPONENT, storey)
        .into_iter()
        .filter(|o| Component::of(o).is_some_and(|c| kinds.contains(&c.family_type)))
        .collect()
}

/// The sides of the free walls of `storey` as lines that bound rooms: the outlines of their bodies
/// at breast height.
#[must_use]
pub fn room_bounds(snapshot: &Snapshot, storey: ObjectId) -> Vec<(ObjectId, Wall)> {
    let level =
        spatial::get(snapshot, storey).map_or(0.0, |s| spatial::storey_elevation(snapshot, &s));
    let mut out = Vec::new();
    for object in free_walls(snapshot, storey) {
        let Some(placed) = Component::of(&object).and_then(|c| loaded::place(snapshot, &c).ok())
        else {
            continue;
        };
        for part in &placed.solids {
            let bounds = part.solid.bounding_box();
            let (low, high) = (bounds.min()[2], bounds.max()[2]);
            let z = if (low + 0.01..high - 0.01).contains(&(level + BREAST)) {
                level + BREAST
            } else {
                f64::midpoint(low, high)
            };
            let Ok(plane) = Plane3::new(Point3::new(0.0, 0.0, z), Vector3::z()) else {
                continue;
            };
            let Ok(Some(region)) =
                part.solid
                    .section(&plane, &Tolerance::DEFAULT, &Limits::DEFAULT)
            else {
                continue;
            };
            let frame = plane.frame(&Tolerance::DEFAULT);
            let flat = |p: &[f64; 2]| {
                let q = frame.to_world(&arc_base::math::Point2::new(p[0], p[1]));
                [q.x, q.y]
            };
            // A ring of wall bounds its room by the sides of its hole.
            let parts = crate::cleanup::flatten_parts(&region);
            for ring in parts
                .iter()
                .flat_map(|(outer, holes)| std::iter::once(outer).chain(holes))
            {
                let ring: Vec<_> = ring.iter().map(flat).collect();
                // The facets of a round side are much shorter than a room needs.
                let ring = crate::plan::presentation::straightened(&ring, CLOSE);
                let next = ring.iter().cycle().skip(1);
                out.extend(ring.iter().zip(next).map(|(a, b)| {
                    let side = Separation { start: *a, end: *b };
                    (object.id, side.as_wall())
                }));
            }
        }
        if out.len() > MAX_SIDES {
            out.truncate(MAX_SIDES);
            break;
        }
    }
    out.retain(|(_, w)| w.length() > LEAST_SIDE);
    out
}

/// Whether the body of a definition can be formed in place: it stands by itself, has one type and
/// nothing that differs from one instance to the next.
#[must_use]
pub fn can_be_formed(def: &Definition) -> bool {
    def.header.hosting == Hosting::None
        && def.header.category.in_place()
        && def.types.len() == 1
        && def.nested.is_empty()
        && def.symbols.is_empty()
        && !def.forms.is_empty()
        && def.parameters.iter().all(|p| p.scope == Scope::Type)
}

/// The components beside `component` that use its family.
#[must_use]
pub fn copies_of(snapshot: &Snapshot, component: &Component) -> usize {
    loaded::resolve(snapshot, component).map_or(0, |r| {
        loaded::components_of(snapshot, r.family.record)
            .len()
            .saturating_sub(1)
    })
}

/// Whether `def` is the family of an element modeled in place.
#[must_use]
pub fn is_own(def: &Definition) -> bool {
    def.header.flags.contains(IN_PLACE)
}
