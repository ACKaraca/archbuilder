//! Face regions: a closed outline on a face of an element with a material of its own
//! (`docs/product/editing-behavior.md`, section 7.2).
//!
//! A region record (`archbuilder.face_region`) names its host, the face, an outline in the
//! coordinates of that face and a material. A region without an outline is the whole face. The
//! type of the element does not change, so changing it keeps the regions.
//!
//! The coordinates of a side face of a wall are the distance along the baseline from the wall's
//! start and the height above its base, for the exterior and the interior side alike.
//!
//! What is visible of a region is derived and never stored: its outline clipped to the face, less
//! the openings of doors and windows and what a joined body or a cutter takes of the face, less
//! the regions with a material made after it where they overlap (the later one wins; a region
//! without a material only divides the face and takes nothing from a painted one). Clipping never deletes: a region the face no longer reaches is listed with
//! no area and comes back when the wall grows again. [`painted`] gives the visible areas, and
//! [`net_face`] the face with its openings out; the painted areas and what remains of the
//! finish add up to it, which the material takeoff uses.
//!
//! In the derivation order of an element (parameters, profile, openings, corners, joins, cuts,
//! face regions) the regions come last.
// shortcut: areas are derived for the two side faces of a wall; a region on another face or on a
// floor is stored and listed without an area. The area of a side face is its length by its
// height, less the openings and less what other bodies take of a straight wall's face: the cut
// of a corner is not taken out; upgrade with the face geometry of the resolved body.

use arc_base::{Limits, ObjectId, Tolerance};
use arc_doc::{Object, Snapshot, Value};
use arc_geom::{BooleanOp, Region as Area};

use crate::types::{self, FACE_REGION, WALL, face_region};
use crate::wall::Wall;
use crate::{bodies, spatial};

type P = [f64; 2];

/// The most points of an outline.
pub const MAX_POINTS: usize = 256;

/// A face of an element.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Face {
    /// The exterior side.
    Exterior,
    /// The interior side.
    Interior,
    /// The top.
    Top,
    /// The end at the start of the baseline.
    Start,
    /// The end at the end of the baseline.
    End,
}

impl Face {
    /// Every face, in code order.
    pub const ALL: [Self; 5] = [
        Self::Exterior,
        Self::Interior,
        Self::Top,
        Self::Start,
        Self::End,
    ];

    /// The stable name.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Exterior => "exterior",
            Self::Interior => "interior",
            Self::Top => "top",
            Self::Start => "start",
            Self::End => "end",
        }
    }

    /// The stored code.
    #[must_use]
    pub const fn code(self) -> u32 {
        match self {
            Self::Exterior => 0,
            Self::Interior => 1,
            Self::Top => 2,
            Self::Start => 3,
            Self::End => 4,
        }
    }

    /// The face of a stored code; the exterior side for an unknown one.
    #[must_use]
    pub fn from_code(code: u32) -> Self {
        Self::ALL
            .into_iter()
            .find(|f| f.code() == code)
            .unwrap_or(Self::Exterior)
    }

    /// The face of a name.
    #[must_use]
    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|f| f.name() == name.trim())
    }
}

/// A region record.
#[derive(Debug, Clone, PartialEq)]
pub struct Region {
    /// The record.
    pub id: ObjectId,
    /// The element the face belongs to.
    pub host: ObjectId,
    /// The face.
    pub face: Face,
    /// The closed outline in the coordinates of the face; empty for the whole face.
    pub outline: Vec<P>,
    /// The material; empty for a region that only divides the face.
    pub material: String,
    /// Its place in the order the regions of the element were made.
    pub order: i64,
}

impl Region {
    /// The region of a record; `None` without a host.
    #[must_use]
    pub fn of(object: &Object) -> Option<Self> {
        let host = match object.values.get(face_region::HOST)? {
            Some(Value::Reference(id)) => *id,
            _ => return None,
        };
        let face = match object.values.get(face_region::FACE) {
            Some(Some(Value::Enum(code))) => Face::from_code(*code),
            _ => Face::Exterior,
        };
        Some(Self {
            id: object.id,
            host,
            face,
            outline: crate::topo::rows::<2>(&object.values, face_region::OUTLINE, MAX_POINTS)
                .unwrap_or_default(),
            material: types::text(&object.values, face_region::MATERIAL)
                .unwrap_or_default()
                .trim()
                .to_owned(),
            order: match object.values.get(face_region::ORDER) {
                Some(Some(Value::I64(n))) => *n,
                _ => 0,
            },
        })
    }

    /// The field values of a region record.
    #[must_use]
    pub fn values(
        host: ObjectId,
        face: Face,
        outline: &[P],
        material: &str,
        order: i64,
    ) -> Vec<Option<Value>> {
        vec![
            Some(Value::Reference(host)),
            Some(Value::Enum(face.code())),
            (!outline.is_empty()).then(|| crate::topo::list(outline)),
            (!material.trim().is_empty()).then(|| Value::String(material.trim().to_owned())),
            Some(Value::I64(order)),
        ]
    }
}

/// The regions of the element `host`, in the order they were made (their stored order; an
/// identifier does not tell it).
#[must_use]
pub fn of_host(snapshot: &Snapshot, host: ObjectId) -> Vec<Region> {
    let mut out: Vec<Region> = spatial::objects(snapshot, FACE_REGION)
        .iter()
        .filter_map(|o| Region::of(o))
        .filter(|r| r.host == host)
        .collect();
    out.sort_by_key(|r| (r.order, r.id));
    out
}

/// The size of a side face of the wall `object`: its length and its height. `None` for another
/// element or another face.
#[must_use]
pub fn face_size(snapshot: &Snapshot, object: &Object, face: Face) -> Option<(f64, f64)> {
    if spatial::type_of(snapshot, object.id).as_deref() != Some(WALL)
        || !matches!(face, Face::Exterior | Face::Interior)
    {
        return None;
    }
    let wall = Wall::of(snapshot, object)?;
    Some((wall.length(), wall.height))
}

fn rectangle(x: (f64, f64), y: (f64, f64)) -> Option<Area> {
    (x.1 - x.0 > 1.0e-9 && y.1 - y.0 > 1.0e-9)
        .then(|| bodies::region(&[[x.0, y.0], [x.1, y.0], [x.1, y.1], [x.0, y.1]]))
        .flatten()
}

fn combine(a: &Area, b: &Area, op: BooleanOp) -> Option<Area> {
    arc_geom::boolean(a, b, op, &Tolerance::DEFAULT, &Limits::DEFAULT)
        .ok()
        .flatten()
}

fn area(region: &Area) -> f64 {
    region.measure(&Tolerance::DEFAULT).map_or(0.0, |m| m.area)
}

/// The parts of `outline` between the distances `from` and `to` along the face, as outlines:
/// none when it lies outside, several when the stretch cuts it apart.
#[must_use]
pub fn within(outline: &[P], (from, to): (f64, f64)) -> Vec<Vec<P>> {
    let low = outline.iter().map(|p| p[1]).fold(f64::MAX, f64::min) - 1.0;
    let high = outline.iter().map(|p| p[1]).fold(f64::MIN, f64::max) + 1.0;
    bodies::region(outline)
        .zip(rectangle((from, to), (low, high)))
        .and_then(|(shape, stretch)| combine(&shape, &stretch, BooleanOp::Intersection))
        .map_or_else(Vec::new, |kept| {
            crate::cleanup::flatten_parts(&kept)
                .into_iter()
                .map(|(outer, _)| outer)
                .filter(|o| o.len() >= 3 && o.len() <= MAX_POINTS)
                .collect()
        })
}

/// The priority of the function of the outermost layer of a wall on the side `face`: 0 for a
/// wall without layers and for a core layer.
fn outer_rank(snapshot: &Snapshot, object: &Object, face: Face) -> u8 {
    use crate::element_type as et;
    let Some(layers) =
        et::type_of_object(snapshot, object).and_then(|(_, t)| et::Layers::from_values(&t.values))
    else {
        return 0;
    };
    let solid = |k: &usize| layers.layers[*k].thickness > 1.0e-9;
    let outer = if face == Face::Exterior {
        (0..layers.layers.len()).find(solid)
    } else {
        (0..layers.layers.len()).rev().find(solid)
    };
    match outer {
        Some(k) if k < layers.core.0 || k >= layers.core.1 => {
            crate::layered::rank(layers.layers[k].function)
        }
        _ => 0,
    }
}

/// What the bodies that take space from the straight wall `object` take of its side `face`, as
/// rectangles in the coordinates of the face: where a joined column runs through the outer
/// layer, or a cutter removes it, there is no face to paint.
fn taken(snapshot: &Snapshot, object: &Object, wall: &Wall, face: Face) -> Vec<Area> {
    let takers = bodies::takers(snapshot, object.id);
    if takers.is_empty() || wall.is_arc() || !bodies::gives_way(snapshot, object) {
        return Vec::new();
    }
    let rank = outer_rank(snapshot, object, face);
    let foot = wall.plain_footprint();
    // The footprint runs start right, end right, end left, start left; the exterior is on the
    // left of the baseline.
    let (from, to) = if face == Face::Exterior {
        (foot[3], foot[2])
    } else {
        (foot[0], foot[1])
    };
    let length = (to[0] - from[0]).hypot(to[1] - from[1]);
    if length <= 1.0e-9 {
        return Vec::new();
    }
    let u = [(to[0] - from[0]) / length, (to[1] - from[1]) / length];
    // A strip of the body a millimeter deep behind the face: a taker that holds it holds the face.
    let inward = if face == Face::Exterior {
        [u[1], -u[0]]
    } else {
        [-u[1], u[0]]
    };
    let deep = |p: P| [p[0] + inward[0] * 0.001, p[1] + inward[1] * 0.001];
    let Some(strip) = bodies::region(&[from, to, deep(to), deep(from)]) else {
        return Vec::new();
    };
    let base = wall_base(snapshot, object, wall);
    let mut out = Vec::new();
    for taker in takers.iter().filter(|t| t.takes_from(rank)) {
        let Some(held) = combine(&strip, &taker.region, BooleanOp::Intersection) else {
            continue;
        };
        for (outer, _) in crate::cleanup::flatten_parts(&held) {
            let along = |p: &P| (p[0] - from[0]) * u[0] + (p[1] - from[1]) * u[1];
            let low = outer.iter().map(along).fold(f64::MAX, f64::min);
            let high = outer.iter().map(along).fold(f64::MIN, f64::max);
            out.extend(rectangle((low, high), (taker.z.0 - base, taker.z.1 - base)));
        }
    }
    out
}

/// The elevation of the base of a wall.
fn wall_base(snapshot: &Snapshot, object: &Object, wall: &Wall) -> f64 {
    let storey = object
        .header
        .owner
        .and_then(|id| spatial::get(snapshot, id))
        .map_or(0.0, |s| spatial::storey_elevation(snapshot, &s));
    storey + wall.base_offset
}

/// The part of the side `face` of the wall `object` that lies under the roof its top is
/// attached to, in the coordinates of the face: below the underside of the roof along the face,
/// read at a row of points (the underside is flat between the lines of a roof, so the row is
/// exact but near them). The roof may lie above the height the wall's record has: the wall
/// reaches up to it. `None` for a wall that is not attached to a roof.
fn under_roof(
    snapshot: &Snapshot,
    object: &Object,
    face: Face,
    (length, height): (f64, f64),
) -> Option<Area> {
    const STEPS: u32 = 64;
    let roof = crate::wall::attachment(&object.values)
        .and_then(|id| spatial::get(snapshot, id))
        .filter(|o| spatial::type_of(snapshot, o.id).as_deref() == Some(types::ROOF))?;
    let surface = crate::roof::Derived::of(snapshot, &roof).ok()?.surface;
    let wall = Wall::of(snapshot, object)?;
    let base = wall_base(snapshot, object, &wall);
    let (low, high) = wall.extent();
    let offset = if face == Face::Exterior { high } else { low };
    let top = |u: f64| {
        let (p, t) = (wall.point_at(u), wall.tangent_at(u));
        let at = [p[0] - t[1] * offset, p[1] + t[0] * offset];
        surface
            .underside(at)
            .or_else(|| surface.eave_at(at))
            .map_or(height, |z| (z - base).max(0.0))
    };
    let mut outline = vec![[0.0, 0.0], [length, 0.0]];
    outline.extend((0..=STEPS).rev().map(|k| {
        let u = length * f64::from(k) / f64::from(STEPS);
        [u, top(u)]
    }));
    // Points of no height at the ends would repeat the corners of the base.
    outline.dedup_by(|a, b| (a[0] - b[0]).abs() < 1.0e-9 && (a[1] - b[1]).abs() < 1.0e-9);
    if outline.first() == outline.last() {
        outline.pop();
    }
    bodies::region(&outline)
}

/// The side face of a wall with the openings of its doors and windows out, and what joined
/// bodies and cutters take of it; `None` when nothing of it is left or it has no size.
fn open_face(snapshot: &Snapshot, object: &Object, face: Face) -> Option<Area> {
    let (length, height) = face_size(snapshot, object, face)?;
    // A wall whose top is attached to a roof ends under the roof, above or below the height
    // its record has: its face ends there too.
    let mut rest = match under_roof(snapshot, object, face, (length, height)) {
        Some(under) => under,
        None => rectangle((0.0, length), (0.0, height))?,
    };
    // A wall with a profile has the face its profile leaves: the outline, less its holes.
    if let Some(profile) =
        crate::wall::Profile::of(&object.values).filter(|p| p.fits(length, height))
    {
        let mut loops = profile.loops.iter().filter_map(|l| bodies::region(l));
        rest = combine(&rest, &loops.next()?, BooleanOp::Intersection)?;
        for hole in loops {
            rest = combine(&rest, &hole, BooleanOp::Difference)?;
        }
    }
    for insert in crate::insert::openings_of(snapshot, object.id) {
        let (from, to) = insert.extent();
        let Some(hole) = rectangle(
            (from.max(0.0), to.min(length)),
            (insert.sill.max(0.0), insert.top().min(height)),
        ) else {
            continue;
        };
        rest = combine(&rest, &hole, BooleanOp::Difference)?;
    }
    if let Some(wall) = Wall::of(snapshot, object) {
        for hole in taken(snapshot, object, &wall, face) {
            rest = combine(&rest, &hole, BooleanOp::Difference)?;
        }
    }
    Some(rest)
}

/// The area of the side face `face` of the wall `object` with its openings and what other bodies
/// take of it out, in square meters; `None` for another element or face.
#[must_use]
pub fn net_face(snapshot: &Snapshot, object: &Object, face: Face) -> Option<f64> {
    face_size(snapshot, object, face)?;
    Some(open_face(snapshot, object, face).map_or(0.0, |r| area(&r)))
}

/// What is visible of one region.
#[derive(Debug, Clone, PartialEq)]
pub struct Painted {
    /// The region.
    pub region: ObjectId,
    /// Its face.
    pub face: Face,
    /// Its material; empty for a region that only divides the face.
    pub material: String,
    /// The visible area in square meters: the outline on the face, less openings and later
    /// regions. `None` for a face whose areas are not derived.
    pub area: Option<f64>,
}

/// What is visible of each region of the element `object`, in the order they were made, as a
/// shape in the coordinates of its face: the outline on the face, less openings, what other
/// bodies take and the later regions. `None` for a face whose shapes are not derived, an empty
/// list of loops for a region of which nothing shows.
fn shapes(snapshot: &Snapshot, object: &Object) -> Vec<(Region, Option<Option<Area>>)> {
    let regions = of_host(snapshot, object.id);
    let mut out = Vec::with_capacity(regions.len());
    for (k, region) in regions.iter().enumerate() {
        let shape = |r: &Region, face: &Area| -> Option<Area> {
            if r.outline.is_empty() {
                Some(face.clone())
            } else {
                combine(face, &bodies::region(&r.outline)?, BooleanOp::Intersection)
            }
        };
        let visible = open_face(snapshot, object, region.face).map(|face| {
            let mut own = shape(region, &face)?;
            // The later region wins where two overlap; one without a material only divides the
            // face and takes nothing.
            for later in regions[k + 1..]
                .iter()
                .filter(|l| l.face == region.face && !l.material.is_empty())
            {
                let Some(over) = shape(later, &face) else {
                    continue;
                };
                own = combine(&own, &over, BooleanOp::Difference)?;
            }
            Some(own)
        });
        out.push((region.clone(), visible));
    }
    out
}

/// What is visible of each region of the element `object`, in the order they were made. A
/// region that the face no longer reaches is listed with no area, not dropped.
#[must_use]
pub fn painted(snapshot: &Snapshot, object: &Object) -> Vec<Painted> {
    shapes(snapshot, object)
        .into_iter()
        .map(|(region, visible)| Painted {
            region: region.id,
            face: region.face,
            area: visible
                .map(|shape| shape.as_ref().map_or(0.0, area))
                .or_else(|| face_size(snapshot, object, region.face).map(|_| 0.0)),
            material: region.material,
        })
        .collect()
}

/// How far the solid of a painted region stands proud of its face, in meters: enough to be
/// seen as a surface of its own in a 3D view and to have its outline in an elevation, too
/// little to count for anything.
pub const PROUD: f64 = 0.002;

/// The solid of what is visible of a painted region: for 3D views, sections and elevations.
#[derive(Debug, Clone)]
pub struct Slab {
    /// The region.
    pub region: ObjectId,
    /// Its face.
    pub face: Face,
    /// Its material.
    pub material: String,
    /// What shows of it, [`PROUD`] thick, on the face of the wall in the model's coordinates.
    pub solid: arc_geom::Polyhedron,
}

/// The painted regions of the wall `object` as thin solids on its side faces, from the same
/// shapes whose areas [`painted`] gives: a region with a material, where it shows. A curved
/// wall has one solid for each facet of its face. Regions without a material, and those of
/// other faces and elements, have none.
#[must_use]
pub fn slabs(snapshot: &Snapshot, object: &Object) -> Vec<Slab> {
    let Some(wall) = Wall::of(snapshot, object) else {
        return Vec::new();
    };
    let base = wall_base(snapshot, object, &wall);
    let (low, high) = wall.extent();
    let marks = wall.facet_marks();
    let (tolerance, limits) = (Tolerance::DEFAULT, Limits::DEFAULT);
    let mut out = Vec::new();
    for (region, shape) in shapes(snapshot, object) {
        let Some(Some(shape)) = shape.filter(|_| !region.material.is_empty()) else {
            continue;
        };
        // The exterior side is on the left of the baseline.
        let (offset, outward) = match region.face {
            Face::Exterior => (high, -PROUD),
            Face::Interior => (low, PROUD),
            _ => continue,
        };
        let on_face = |s: f64| {
            let (p, t) = (wall.point_at(s), wall.tangent_at(s));
            [p[0] - t[1] * offset, p[1] + t[0] * offset]
        };
        for pair in marks.windows(2) {
            let (from, to) = (pair[0], pair[1]);
            let (a, b) = (on_face(from), on_face(to));
            let chord = (b[0] - a[0]).hypot(b[1] - a[1]);
            if to - from <= 1.0e-9 || chord <= 1.0e-9 {
                continue;
            }
            // The part of the shape on this facet, in the plane of the facet: along it from
            // its first point, and the elevation.
            let Some(strip) = rectangle(
                (from, to),
                (-types::COORDINATE_RANGE.1, types::COORDINATE_RANGE.1),
            )
            .and_then(|facet| combine(&shape, &facet, BooleanOp::Intersection)) else {
                continue;
            };
            let along = chord / (to - from);
            let Ok(frame) = arc_geom::PlaneFrame::new(
                arc_base::math::Point3::new(a[0], a[1], 0.0),
                arc_base::math::Vector3::new((b[0] - a[0]) / chord, (b[1] - a[1]) / chord, 0.0),
                arc_base::math::Vector3::z(),
                &tolerance,
            ) else {
                continue;
            };
            for (outer, holes) in crate::cleanup::flatten_parts(&strip) {
                let placed = |ring: Vec<P>| -> Vec<P> {
                    ring.iter()
                        .map(|p| [(p[0] - from) * along, base + p[1]])
                        .collect()
                };
                let loops: Vec<Vec<P>> = std::iter::once(outer).chain(holes).map(placed).collect();
                let solid = crate::floor::Boundary::polygons(loops)
                    .region()
                    .and_then(|r| {
                        arc_geom::extrude(&r, &frame, outward, 0.01, &tolerance, &limits)
                    });
                if let Ok(solid) = solid {
                    out.push(Slab {
                        region: region.id,
                        face: region.face,
                        material: region.material.clone(),
                        solid,
                    });
                }
            }
        }
    }
    out
}

/// The painted area of the side `face` of the wall `object` by material, for the regions that
/// have one: what the takeoff takes from the finish of that side and gives to the material.
#[must_use]
pub fn by_material(snapshot: &Snapshot, object: &Object, face: Face) -> Vec<(String, f64)> {
    let mut out: Vec<(String, f64)> = Vec::new();
    for p in painted(snapshot, object) {
        let Some(a) = p.area.filter(|a| *a > 0.0) else {
            continue;
        };
        if p.face != face || p.material.is_empty() {
            continue;
        }
        match out
            .iter_mut()
            .find(|(m, _)| crate::names::same(m, &p.material))
        {
            Some(row) => row.1 += a,
            None => out.push((p.material, a)),
        }
    }
    out
}
