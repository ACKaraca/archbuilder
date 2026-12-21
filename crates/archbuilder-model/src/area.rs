//! Area schemes and areas. A scheme names the rule that draws the boundary; an area is a point on
//! a storey in one scheme. Its outline, size and perimeter are derived from the walls and
//! separation lines around the point, never stored.
//!
//! The rules: `gross` runs on the outer face of walls that face the outside and on the center line
//! of walls shared with a neighbor; `center` runs on center lines; `net` on the faces that look
//! into the area.

use arc_base::ObjectId;
use arc_doc::{Object, Snapshot, Value};

use crate::floor::{self, Boundary, Face, WallRegion};
use crate::room::State;
use crate::transform::Xform;
use crate::types::{self, AREA, AREA_SCHEME, area as field, area_scheme as scheme_field};
use crate::wall::Wall;
use crate::{separation, spatial};

/// The most areas derived for one storey.
const MAX_AREAS: usize = 2000;

coded! {
    /// How an area scheme draws its boundaries.
    Rule {
        /// Outer face of outside walls, center line of shared walls.
        #[default]
        Gross = 0, "gross";
        /// Center lines of all walls.
        Center = 1, "center";
        /// The faces that look into the area.
        Net = 2, "net";
    }
}

impl Rule {
    /// The rule named `name`.
    #[must_use]
    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|r| r.name() == name)
    }
}

/// An area scheme.
#[derive(Debug, Clone, PartialEq)]
pub struct Scheme {
    /// The name.
    pub name: String,
    /// The boundary rule.
    pub rule: Rule,
}

impl Scheme {
    /// The scheme in the stored values.
    #[must_use]
    pub fn from_values(values: &[Option<Value>]) -> Option<Self> {
        Some(Self {
            name: types::text(values, scheme_field::NAME)?.to_owned(),
            rule: Rule::of_field(values, scheme_field::RULE),
        })
    }

    /// The stored values.
    #[must_use]
    pub fn values(&self) -> Vec<Option<Value>> {
        vec![
            Some(Value::String(self.name.clone())),
            Some(Value::Enum(self.rule.code())),
        ]
    }
}

/// The authored data of one area.
#[derive(Debug, Clone, PartialEq)]
pub struct Area {
    /// The name.
    pub name: String,
    /// The scheme.
    pub scheme: ObjectId,
    /// The point that says which region it is.
    pub point: [f64; 2],
    /// What the area is used for (free text).
    pub usage: Option<String>,
}

impl Area {
    /// The area in the stored values.
    #[must_use]
    pub fn from_values(values: &[Option<Value>]) -> Option<Self> {
        let scheme = match values.get(field::SCHEME)? {
            Some(Value::Reference(id)) => *id,
            _ => return None,
        };
        Some(Self {
            name: types::text(values, field::NAME)
                .unwrap_or_default()
                .to_owned(),
            scheme,
            point: [
                types::meters(values, field::X)?,
                types::meters(values, field::Y)?,
            ],
            usage: types::text(values, field::USAGE).map(str::to_owned),
        })
    }

    /// The stored values.
    #[must_use]
    pub fn values(&self) -> Vec<Option<Value>> {
        let mut out = vec![None; field::USAGE + 1];
        out[field::NAME] = Some(Value::String(self.name.clone()));
        out[field::SCHEME] = Some(Value::Reference(self.scheme));
        out[field::X] = Some(types::length(self.point[0]));
        out[field::Y] = Some(types::length(self.point[1]));
        out[field::USAGE] = self.usage.clone().map(Value::String);
        out
    }

    /// The area with its point moved by `xf`.
    #[must_use]
    pub fn moved(&self, xf: &Xform) -> Self {
        Self {
            point: xf.point(self.point),
            ..self.clone()
        }
    }
}

/// An area with what the walls make of it.
#[derive(Debug, Clone)]
pub struct Entry {
    /// The record.
    pub id: ObjectId,
    /// The authored data.
    pub area: Area,
    /// Enclosed, redundant (another area of the scheme holds the region) or unenclosed.
    pub state: State,
    /// The outer loop, then the holes; empty unless enclosed.
    pub loops: Vec<Vec<[f64; 2]>>,
}

impl Entry {
    /// The size in square meters; `None` unless enclosed.
    #[must_use]
    pub fn square_meters(&self) -> Option<f64> {
        let (outer, holes) = self.loops.split_first()?;
        let size = |l: &Vec<[f64; 2]>| floor::signed_area(l).abs();
        Some((size(outer) - holes.iter().map(size).sum::<f64>()).max(0.0))
    }

    /// The length of the outer loop and the holes in meters; `None` unless enclosed.
    #[must_use]
    pub fn perimeter(&self) -> Option<f64> {
        (!self.loops.is_empty()).then(|| {
            self.loops
                .iter()
                .flat_map(|l| l.iter().zip(l.iter().cycle().skip(1)))
                .map(|(a, b)| (b[0] - a[0]).hypot(b[1] - a[1]))
                .sum()
        })
    }
}

/// The loop of the chain `ids` under `rule`. `others` are the center loops of the other regions;
/// `hole` says the chain is a hole of the region.
///
/// shortcut: a wall that is shared along part of its length only is classed by the middle of its
/// edge; split the wall where the neighbor ends when that matters.
fn outline(
    walls: &[(ObjectId, Wall)],
    ids: &[ObjectId],
    rule: Rule,
    others: &[Vec<[f64; 2]>],
    hole: bool,
) -> Option<Vec<[f64; 2]>> {
    let chain: Vec<(ObjectId, Wall)> = ids
        .iter()
        .filter_map(|id| walls.iter().find(|(w, _)| w == id).copied())
        .collect();
    let want = |k: usize, center: &[[f64; 2]]| -> Face {
        match (rule, hole) {
            (Rule::Net, false) => Face::Interior,
            (Rule::Net, true) => Face::Exterior,
            (Rule::Center, _) | (Rule::Gross, true) => Face::Center,
            (Rule::Gross, false) => {
                let (a, b) = (center[k], center[(k + 1) % center.len()]);
                let d = [b[0] - a[0], b[1] - a[1]];
                let length = d[0].hypot(d[1]).max(1.0e-9);
                let out = if floor::signed_area(center) > 0.0 {
                    [d[1] / length, -d[0] / length]
                } else {
                    [-d[1] / length, d[0] / length]
                };
                let reach = chain.get(k).map_or(0.0, |(_, w)| w.thickness) + 0.05;
                let probe = [
                    f64::midpoint(a[0], b[0]) + out[0] * reach,
                    f64::midpoint(a[1], b[1]) + out[1] * reach,
                ];
                let shared = others.iter().any(|l| {
                    Boundary {
                        loops: vec![l.clone()],
                        ..Boundary::default()
                    }
                    .contains(probe)
                });
                if shared { Face::Center } else { Face::Exterior }
            }
        }
    };
    let vertices = floor::vertices_by(&chain, 0.0, &want).ok()?;
    Some(vertices.iter().map(|v| v.point).collect())
}

fn loops_of(
    walls: &[(ObjectId, Wall)],
    regions: &[WallRegion],
    at: usize,
    centers: &[Vec<[f64; 2]>],
    rule: Rule,
) -> Option<Vec<Vec<[f64; 2]>>> {
    let region = regions.get(at)?;
    let others: Vec<Vec<[f64; 2]>> = centers
        .iter()
        .enumerate()
        .filter(|(k, l)| *k != at && !l.is_empty())
        .map(|(_, l)| l.clone())
        .collect();
    let mut loops = vec![outline(
        walls,
        region.walls.as_ref()?,
        rule,
        &others,
        false,
    )?];
    for hole in &region.holes {
        loops.push(outline(walls, hole, rule, &others, true)?);
    }
    Some(loops)
}

/// The areas of `storey`, of the scheme `scheme` or of every scheme, in identifier order.
#[must_use]
pub fn of_storey(snapshot: &Snapshot, storey: ObjectId, scheme: Option<ObjectId>) -> Vec<Entry> {
    let records: Vec<(ObjectId, Area)> = spatial::children(snapshot, AREA, storey)
        .iter()
        .take(MAX_AREAS)
        .filter_map(|o| Some((o.id, Area::from_values(&o.values)?)))
        .filter(|(_, a)| scheme.is_none_or(|s| s == a.scheme))
        .collect();
    if records.is_empty() {
        return Vec::new();
    }
    let walls = separation::room_bounds(snapshot, storey);
    let regions = floor::regions(&walls).unwrap_or_default();
    let centers: Vec<Vec<[f64; 2]>> = regions
        .iter()
        .map(|r| {
            r.walls
                .as_ref()
                .and_then(|ids| outline(&walls, ids, Rule::Center, &[], false))
                .unwrap_or_default()
        })
        .collect();
    let mut taken = std::collections::BTreeSet::new();
    records
        .into_iter()
        .map(|(id, area)| {
            let rule = spatial::get(snapshot, area.scheme)
                .and_then(|o| Scheme::from_values(&o.values))
                .map(|s| s.rule)
                .unwrap_or_default();
            let at = floor::smallest_around(&regions, area.point);
            let loops = at.and_then(|k| loops_of(&walls, &regions, k, &centers, rule));
            let (state, loops) = match (at, loops) {
                (Some(k), Some(loops)) => {
                    if taken.insert((area.scheme, k)) {
                        (State::Enclosed, loops)
                    } else {
                        (State::Redundant, Vec::new())
                    }
                }
                _ => (State::Unenclosed, Vec::new()),
            };
            Entry {
                id,
                area,
                state,
                loops,
            }
        })
        .collect()
}

/// The area entry of the record `object`.
#[must_use]
pub fn entry(snapshot: &Snapshot, object: &Object) -> Option<Entry> {
    of_storey(snapshot, object.header.owner?, None)
        .into_iter()
        .find(|e| e.id == object.id)
}

/// The view setting that names the area scheme a plan view shows.
pub const VIEW_SETTING: &str = "area_scheme";

/// The area scheme the plan view `view` shows: `None` for a plan that shows rooms.
#[must_use]
pub fn of_view(snapshot: &Snapshot, view: ObjectId) -> Option<ObjectId> {
    let id: ObjectId = crate::view_settings::of_view(snapshot, view, VIEW_SETTING)?
        .parse()
        .ok()?;
    (spatial::type_of(snapshot, id).as_deref() == Some(AREA_SCHEME)).then_some(id)
}

/// The area schemes of the document, in identifier order.
#[must_use]
pub fn schemes(snapshot: &Snapshot) -> Vec<(ObjectId, Scheme)> {
    spatial::objects(snapshot, AREA_SCHEME)
        .iter()
        .filter_map(|o| Some((o.id, Scheme::from_values(&o.values)?)))
        .collect()
}
