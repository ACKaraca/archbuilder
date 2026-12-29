//! The building site: its tower cranes, how far they reach, and what they lift there and what they
//! do not. The cranes, offices and stores are families of the starter library and the fence is a
//! railing; the loads are the precast and timber panels and the columns and beams that are not
//! poured in place. Nothing is stored.

use arc_base::ObjectId;
use arc_doc::{Object, Snapshot};

use crate::family::library;
use crate::family::loaded::{self, Component};
use crate::profile::Material;
use crate::types::{BEAM, COLUMN, COMPONENT, RAILING, railing, railing_type};
use crate::{floor, lightning, phase, precast, railing as rail, spatial, structural, types};

type P = [f64; 2];

/// The names the type of a site fence begins with, in English and Turkish.
pub const FENCE: [&str; 2] = ["Site fence", "Şantiye çiti"];
/// The part of the length of a crane that is before its mast.
const JIB: f64 = 0.75;
/// How far the hook stays under the top of the crane, in meters.
const HOOK: f64 = 3.0;
/// The room between the top of a building and the hook, in meters: the load, its ropes and air.
const CLEAR: f64 = 5.0;
/// How much higher one of two cranes that meet has to be, in meters.
const PASS: f64 = 4.0;
/// The most loads looked at.
const MOST: usize = 50_000;

/// A tower crane.
#[derive(Debug, Clone, PartialEq)]
pub struct Crane {
    /// The component.
    pub id: ObjectId,
    /// Its mark.
    pub name: String,
    /// Its mast.
    pub at: P,
    /// How far it reaches, in meters.
    pub reach: f64,
    /// How long it is behind the mast, in meters.
    pub tail: f64,
    /// Its highest point, above the project's zero.
    pub top: f64,
}

impl Crane {
    /// The edge of its reach.
    #[must_use]
    pub fn circle(&self) -> Vec<P> {
        (0..96)
            .map(|k| {
                let (sin, cos) = (f64::from(k) * std::f64::consts::TAU / 96.0).sin_cos();
                [self.at[0] + self.reach * cos, self.at[1] + self.reach * sin]
            })
            .collect()
    }

    fn away(&self, p: P) -> f64 {
        (p[0] - self.at[0]).hypot(p[1] - self.at[1])
    }
}

/// The library family of the component `c`, when it is one of the building site.
fn of_site(snapshot: &Snapshot, c: &Component) -> Option<&'static str> {
    let kind = spatial::get(snapshot, c.family_type)?;
    let family = loaded::FamilyType::of(&kind)?.family;
    let family = loaded::Loaded::of(&*spatial::get(snapshot, family)?)?.family;
    (library::FAMILIES.iter())
        .find(|f| f.1 == "building_site" && library::family_id(f.0) == family)
        .map(|f| f.0)
}

/// The crane that the component `object` is; `None` for anything else.
#[must_use]
pub fn crane(snapshot: &Snapshot, object: &Object) -> Option<Crane> {
    let c = Component::of(object)?;
    if of_site(snapshot, &c)? != "tower_crane" {
        return None;
    }
    let (corners, (_, top)) = loaded::standing(snapshot, &c)?;
    let &[a, b, _, d] = corners.as_slice() else {
        return None;
    };
    let long = (b[0] - a[0]).hypot(b[1] - a[1]);
    let at = [0, 1].map(|k: usize| a[k] + (b[k] - a[k]) * (1.0 - JIB) + (d[k] - a[k]) / 2.0);
    let level = (c.storey)
        .and_then(|s| spatial::get(snapshot, s))
        .map_or(0.0, |s| spatial::storey_elevation(snapshot, &s));
    Some(Crane {
        id: c.id,
        name: c.name,
        at,
        reach: long * JIB,
        tail: long * (1.0 - JIB),
        top: level + top,
    })
}

/// The cranes of the project.
#[must_use]
pub fn cranes(snapshot: &Snapshot) -> Vec<Crane> {
    (spatial::objects(snapshot, COMPONENT).iter())
        .filter_map(|o| crane(snapshot, o))
        .collect()
}

/// What stands only while the building is built: the cranes, offices, stores and site fences.
#[must_use]
pub fn temporary(snapshot: &Snapshot) -> Vec<ObjectId> {
    let of_railing = |o: &Object| {
        let Some(Some(arc_doc::Value::Reference(kind))) = o.values.get(railing::RAILING_TYPE)
        else {
            return false;
        };
        spatial::get(snapshot, *kind).is_some_and(|t| {
            types::text(&t.values, railing_type::NAME)
                .is_some_and(|n| FENCE.iter().any(|own| n.starts_with(own)))
                && rail::RailingType::from_values(&t.values).is_some()
        })
    };
    let components = spatial::objects(snapshot, COMPONENT);
    let railings = spatial::objects(snapshot, RAILING);
    (components.iter())
        .filter(|o| Component::of(o).is_some_and(|c| of_site(snapshot, &c).is_some()))
        .chain(railings.iter().filter(|o| of_railing(o)))
        .map(|o| o.id)
        .collect()
}

/// What the cranes can lift.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Lifts {
    /// The heaviest load, in kilograms.
    pub most: f64,
    /// The load at the end of the jib, in kilograms.
    pub far: f64,
}

impl Default for Lifts {
    fn default() -> Self {
        Self {
            most: 6000.0,
            far: 1500.0,
        }
    }
}

impl Lifts {
    /// What `crane` lifts `away` meters from its mast: load and distance multiplied stay what they
    /// are at the end of the jib.
    #[must_use]
    pub fn at(&self, crane: &Crane, away: f64) -> f64 {
        if away > crane.reach {
            0.0
        } else {
            (self.far * crane.reach / away.max(1.0)).min(self.most)
        }
    }
}

/// A load.
#[derive(Debug, Clone, PartialEq)]
pub struct Load {
    /// The wall, floor, column or beam.
    pub id: ObjectId,
    /// Its middle.
    pub at: P,
    /// Its mass, in kilograms.
    pub mass: f64,
    /// The most a crane lifts there, in kilograms; zero out of reach.
    pub lifts: f64,
}

/// What `check` finds.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Report {
    /// The cranes.
    pub cranes: Vec<Crane>,
    /// The part of the buildings' plan within reach of a crane, 0 to 1.
    pub covered: f64,
    /// The loads there are.
    pub loads: usize,
    /// The heaviest one, in kilograms.
    pub heaviest: f64,
    /// The loads no crane lifts, the heaviest first.
    pub lacks: Vec<Load>,
    /// Cranes whose hook is too low for a building they turn over: the place in `cranes` and the
    /// meters that are missing.
    pub low: Vec<(usize, f64)>,
    /// Cranes that can touch: their places in `cranes`.
    pub meet: Vec<[usize; 2]>,
}

fn middle(ring: &[P]) -> Option<P> {
    let count = ring.iter().map(|_| 1.0).sum::<f64>();
    (count > 0.0).then(|| [0, 1].map(|k: usize| ring.iter().map(|p| p[k]).sum::<f64>() / count))
}

fn loads(snapshot: &Snapshot) -> Vec<(ObjectId, P, f64)> {
    let panels = precast::of_project(snapshot).pieces;
    let mut out: Vec<(ObjectId, P, f64)> = (panels.iter())
        .flat_map(|p| &p.panels)
        .filter_map(|p| Some((p.host, middle(&p.plan)?, p.mass)))
        .collect();
    for key in [COLUMN, BEAM] {
        for object in spatial::objects(snapshot, key) {
            if phase::is_demolished(snapshot, object.id) {
                continue;
            }
            let body = structural::body(snapshot, &object)
                .filter(|b| b.section.class != Material::Concrete);
            if let Some(b) = body
                && let Some(at) = b.outlines.first().and_then(|o| middle(o))
            {
                out.push((object.id, at, b.mass()));
            }
        }
    }
    out.truncate(MOST);
    out
}

/// What the cranes of the project do and do not reach and lift.
#[must_use]
pub fn check(snapshot: &Snapshot, lifts: &Lifts) -> Report {
    let cranes = cranes(snapshot);
    let shapes = lightning::shapes(snapshot);
    let mut report = Report {
        covered: covered(&shapes, &cranes),
        ..Report::default()
    };
    for (id, at, mass) in loads(snapshot) {
        report.loads += 1;
        report.heaviest = report.heaviest.max(mass);
        let best = (cranes.iter())
            .map(|c| lifts.at(c, c.away(at)))
            .fold(0.0, f64::max);
        if best < mass {
            report.lacks.push(Load {
                id,
                at,
                mass,
                lifts: best,
            });
        }
    }
    report.lacks.sort_by(|a, b| b.mass.total_cmp(&a.mass));
    for (k, c) in cranes.iter().enumerate() {
        let over = (shapes.iter())
            .filter(|s| {
                floor::inside(&s.outline, c.at)
                    || (s.outline.iter().zip(s.outline.iter().cycle().skip(1)))
                        .any(|(a, b)| crate::pick::segment_distance(*a, *b, c.at) < c.reach)
            })
            .map(|s| s.top)
            .fold(f64::NEG_INFINITY, f64::max);
        let lack = over + CLEAR - (c.top - HOOK);
        if lack > 0.0 {
            report.low.push((k, lack));
        }
        for (j, o) in cranes.iter().enumerate().skip(k + 1) {
            let apart = c.away(o.at);
            // The lower one turns under the jib of the other, and must not touch its mast.
            let lower = if c.top < o.top { c } else { o };
            if (apart < c.reach + o.reach && (c.top - o.top).abs() < PASS)
                || apart < lower.reach + 2.0
            {
                report.meet.push([k, j]);
            }
        }
    }
    report.cranes = cranes;
    report
}

/// The part of `shapes` in plan that `cranes` reach, over points at even distances.
fn covered(shapes: &[lightning::Shape], cranes: &[Crane]) -> f64 {
    let (mut all, mut within) = (0.0, 0.0);
    for s in shapes {
        let bounds = |k: usize| {
            let of = s.outline.iter().map(|p| p[k]);
            of.fold((f64::MAX, f64::MIN), |(l, h), v| (l.min(v), h.max(v)))
        };
        let ((x0, x1), (y0, y1)) = (bounds(0), bounds(1));
        let step = ((x1 - x0).max(y1 - y0) / 40.0).max(0.5);
        let mut y = y0 + step / 2.0;
        while y < y1 {
            let mut x = x0 + step / 2.0;
            while x < x1 {
                if floor::inside(&s.outline, [x, y]) {
                    all += step * step;
                    if cranes.iter().any(|c| c.away([x, y]) <= c.reach) {
                        within += step * step;
                    }
                }
                x += step;
            }
            y += step;
        }
    }
    if all > 0.0 { within / all } else { 0.0 }
}
