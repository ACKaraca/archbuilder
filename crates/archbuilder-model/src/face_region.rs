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
//! the openings of doors and windows, less the regions made after it where they overlap (the
//! later one wins). Clipping never deletes: a region the face no longer reaches is listed with
//! no area and comes back when the wall grows again. [`painted`] gives the visible areas, and
//! [`net_face`] the face with its openings out; the painted areas and what remains of the
//! finish add up to it, which the material takeoff uses.
//!
//! In the derivation order of an element (parameters, profile, openings, corners, joins, cuts,
//! face regions) the regions come last.
// shortcut: areas are derived for the two side faces of a wall; a region on another face or on a
// floor is stored and listed without an area. The area of a side face is its length by its
// height: the cut of a corner or of a joined body is not taken out; upgrade with the face
// geometry of the resolved body.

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

/// The side face of a wall with the openings of its doors and windows out; `None` when nothing
/// of it is left or it has no size.
fn open_face(snapshot: &Snapshot, object: &Object, face: Face) -> Option<Area> {
    let (length, height) = face_size(snapshot, object, face)?;
    let mut rest = rectangle((0.0, length), (0.0, height))?;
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
    Some(rest)
}

/// The area of the side face `face` of the wall `object` with its openings out, in square
/// meters; `None` for another element or face.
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

/// What is visible of each region of the element `object`, in the order they were made. A
/// region that the face no longer reaches is listed with no area, not dropped.
#[must_use]
pub fn painted(snapshot: &Snapshot, object: &Object) -> Vec<Painted> {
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
            let Some(mut own) = shape(region, &face) else {
                return 0.0;
            };
            // The later region wins where two overlap.
            for later in regions[k + 1..].iter().filter(|l| l.face == region.face) {
                let Some(over) = shape(later, &face) else {
                    continue;
                };
                match combine(&own, &over, BooleanOp::Difference) {
                    Some(rest) => own = rest,
                    None => return 0.0,
                }
            }
            area(&own)
        });
        out.push(Painted {
            region: region.id,
            face: region.face,
            material: region.material.clone(),
            area: visible.or_else(|| face_size(snapshot, object, region.face).map(|_| 0.0)),
        });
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
