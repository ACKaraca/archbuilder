//! What the services connect: the ends of runs and the connectors of components, joined where
//! they meet, and the fittings that follow from it. All of it is derived from the records.

use std::collections::{BTreeMap, BTreeSet};

use arc_base::ObjectId;
use arc_doc::Snapshot;

use crate::family::loaded::{self, Component, Connector};
use crate::phase;
use crate::run::{self, Class, Derived, Domain};
use crate::spatial;
use crate::types::COMPONENT;

/// How close two connectors are joined, in meters.
pub const JOIN: f64 = 0.005;

/// An end of a run or a connector of a component.
#[derive(Debug, Clone, PartialEq)]
pub struct Port {
    /// The run or component.
    pub element: ObjectId,
    /// The end of a run (0 start, 1 end) or the connector's position in its family.
    pub index: usize,
    /// Where it is, in project coordinates.
    pub point: [f64; 3],
    /// `duct`, `pipe` or `cable`.
    pub domain: &'static str,
    /// The system class: a run's from its system, a connector's from its family.
    pub class: Option<Class>,
    /// The outer size.
    pub size: f64,
    /// Whether it is a component's connector.
    pub connector: bool,
}

/// What a fitting is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FittingKind {
    /// A bend of a run, or two runs joined at an angle.
    Elbow,
    /// A run that ends on the body of another.
    Tee,
    /// Two joined runs of different sizes.
    Transition,
}

/// A fitting that follows from the runs.
#[derive(Debug, Clone, PartialEq)]
pub struct Fitting {
    /// What it is.
    pub kind: FittingKind,
    /// The run it belongs to (the branch of a tee).
    pub run: ObjectId,
    /// Which of the run's fittings it is, for a stable identifier.
    pub index: usize,
    /// Its middle.
    pub point: [f64; 3],
    /// What it carries.
    pub domain: Domain,
    /// The bend in radians (0 for a transition).
    pub angle: f64,
}

/// Something `archbuilder.system.check` reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Issue {
    /// A run end or a duct or pipe connector with nothing on it.
    OpenEnd,
    /// A run in no system.
    Unassigned,
    /// Joined parts of different classes.
    ClassConflict,
}

impl Issue {
    /// The name in command results.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::OpenEnd => "open_end",
            Self::Unassigned => "unassigned",
            Self::ClassConflict => "class_conflict",
        }
    }
}

/// The connected services of a document.
#[derive(Debug, Clone, Default)]
pub struct Network {
    /// Every run end and connector.
    pub ports: Vec<Port>,
    /// Pairs of ports that meet.
    pub links: Vec<(usize, usize)>,
    /// Run ends on another run's body: the port and that run.
    pub tees: Vec<(usize, ObjectId)>,
    /// The derived fittings.
    pub fittings: Vec<Fitting>,
    /// The runs.
    pub runs: Vec<Derived>,
}

/// The connector domain of a run domain.
#[must_use]
pub const fn connector_domain(domain: Domain) -> &'static str {
    match domain {
        Domain::Duct => "duct",
        Domain::Pipe => "pipe",
        Domain::Tray | Domain::Conduit => "cable",
    }
}

fn distance3(a: [f64; 3], b: [f64; 3]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1]).hypot(a[2] - b[2])
}

/// The distance of `p` to the segment from `a` to `b`, when `p` projects inside it.
fn to_body(p: [f64; 3], a: [f64; 3], b: [f64; 3]) -> Option<f64> {
    let d = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let len = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
    if len <= 0.0 {
        return None;
    }
    let t = ((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1] + (p[2] - a[2]) * d[2]) / len;
    (0.0..=1.0)
        .contains(&t)
        .then(|| distance3(p, [a[0] + t * d[0], a[1] + t * d[1], a[2] + t * d[2]]))
}

/// The connectors of every component of the document that has any, with its evaluated numbers.
#[must_use]
pub fn equipment(snapshot: &Snapshot) -> Vec<(ObjectId, Vec<Connector>, BTreeMap<String, f64>)> {
    spatial::objects(snapshot, COMPONENT)
        .iter()
        .filter_map(|o| Component::of(o))
        .filter(|c| !phase::is_demolished(snapshot, c.id))
        .filter_map(|c| {
            let (found, numbers) = loaded::connectors(snapshot, &c);
            (!found.is_empty()).then_some((c.id, found, numbers))
        })
        .collect()
}

impl Network {
    /// The network of `snapshot`.
    #[must_use]
    pub fn of(snapshot: &Snapshot) -> Self {
        let mut net = Self {
            runs: run::all(snapshot)
                .into_iter()
                .filter(|d| !phase::is_demolished(snapshot, d.id))
                .collect(),
            ..Self::default()
        };
        for d in &net.runs {
            let path = d.world_path();
            for (index, point) in [path.first(), path.last()].into_iter().enumerate() {
                if let Some(point) = point {
                    net.ports.push(Port {
                        element: d.id,
                        index,
                        point: *point,
                        domain: connector_domain(d.run.domain),
                        class: d.system.as_ref().map(|s| s.class),
                        size: d.run.outer().0,
                        connector: false,
                    });
                }
            }
        }
        for (id, connectors, _) in equipment(snapshot) {
            for (index, c) in connectors.iter().enumerate() {
                let domain = match c.domain.as_str() {
                    "duct" => "duct",
                    "pipe" => "pipe",
                    _ => "cable",
                };
                net.ports.push(Port {
                    element: id,
                    index,
                    point: c.point,
                    domain,
                    class: Class::ALL.into_iter().find(|k| k.name() == c.class),
                    size: c.size,
                    connector: true,
                });
            }
        }
        net.join();
        net.derive_fittings();
        net
    }

    /// Pairs the ports that meet, then puts the free run ends that lie on a body on tees.
    fn join(&mut self) {
        // Sorted by x, so that only near ports are compared.
        let mut order: Vec<(f64, usize)> = self
            .ports
            .iter()
            .enumerate()
            .map(|(i, p)| (p.point[0], i))
            .collect();
        order.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut taken = BTreeSet::new();
        for (at, (x, i)) in order.iter().enumerate() {
            if taken.contains(i) {
                continue;
            }
            let found = order
                .iter()
                .skip(at + 1)
                .take_while(|(y, _)| y - x <= JOIN)
                .find(|(_, j)| {
                    !taken.contains(j)
                        && self
                            .ports
                            .get(*i)
                            .zip(self.ports.get(*j))
                            .is_some_and(|(a, b)| {
                                a.element != b.element
                                    && a.domain == b.domain
                                    && distance3(a.point, b.point) <= JOIN
                            })
                });
            if let Some((_, j)) = found {
                taken.insert(*i);
                taken.insert(*j);
                self.links.push((*i, *j));
            }
        }
        for (i, p) in self.ports.iter().enumerate() {
            if p.connector || taken.contains(&i) {
                continue;
            }
            let main = self.runs.iter().find(|d| {
                d.id != p.element
                    && connector_domain(d.run.domain) == p.domain
                    && d.world_path().windows(2).any(|w| {
                        to_body(p.point, w[0], w[1])
                            .is_some_and(|gap| gap <= d.run.outer().0 / 2.0 + JOIN)
                    })
            });
            if let Some(main) = main {
                self.tees.push((i, main.id));
            }
        }
    }

    fn derive_fittings(&mut self) {
        let mut found = Vec::new();
        for d in &self.runs {
            let path = d.world_path();
            for (index, w) in path.windows(3).enumerate() {
                let angle = run::turn(w[0], w[1], w[2]);
                if angle > 0.02 {
                    found.push(Fitting {
                        kind: FittingKind::Elbow,
                        run: d.id,
                        index,
                        point: w[1],
                        domain: d.run.domain,
                        angle,
                    });
                }
            }
        }
        let run_of = |id: ObjectId| self.runs.iter().find(|d| d.id == id);
        for (i, j) in &self.links {
            let (Some(a), Some(b)) = (self.ports.get(*i), self.ports.get(*j)) else {
                continue;
            };
            if a.connector || b.connector {
                continue;
            }
            let (Some(first), Some(second)) = (run_of(a.element), run_of(b.element)) else {
                continue;
            };
            // The points next to the joint on both runs give the bend between them.
            let beside = |d: &Derived, end: usize| {
                let path = d.world_path();
                if end == 0 {
                    path.get(1).copied()
                } else {
                    path.len().checked_sub(2).and_then(|k| path.get(k).copied())
                }
            };
            let angle = beside(first, a.index)
                .zip(beside(second, b.index))
                .map_or(0.0, |(before, after)| run::turn(before, a.point, after));
            let kind = if crate::fitting::steps(first, second) {
                FittingKind::Transition
            } else if angle > 0.02 {
                FittingKind::Elbow
            } else {
                continue;
            };
            found.push(Fitting {
                kind,
                run: first.id,
                index: path_len(first) + a.index,
                point: a.point,
                domain: first.run.domain,
                angle,
            });
        }
        for (i, _) in &self.tees {
            let Some(p) = self.ports.get(*i) else {
                continue;
            };
            if let Some(d) = run_of(p.element) {
                found.push(Fitting {
                    kind: FittingKind::Tee,
                    run: d.id,
                    index: path_len(d) + 2 + p.index,
                    point: p.point,
                    domain: d.run.domain,
                    angle: std::f64::consts::FRAC_PI_2,
                });
            }
        }
        self.fittings = found;
    }

    /// The elements joined to each other, each set sorted.
    #[must_use]
    pub fn connected(&self) -> Vec<BTreeSet<ObjectId>> {
        let mut sets: Vec<BTreeSet<ObjectId>> = self
            .ports
            .iter()
            .map(|p| BTreeSet::from([p.element]))
            .collect();
        sets.dedup();
        let pairs = self
            .links
            .iter()
            .filter_map(|(i, j)| Some((self.ports.get(*i)?.element, self.ports.get(*j)?.element)))
            .chain(
                self.tees
                    .iter()
                    .filter_map(|(i, main)| Some((self.ports.get(*i)?.element, *main))),
            );
        for (a, b) in pairs {
            let (joined, mut rest): (Vec<_>, Vec<_>) = sets
                .into_iter()
                .partition(|s| s.contains(&a) || s.contains(&b));
            let mut one: BTreeSet<ObjectId> = joined.into_iter().flatten().collect();
            one.extend([a, b]);
            rest.push(one);
            sets = rest;
        }
        sets
    }

    /// The open ends, runs without a system and class conflicts, with the element each is on.
    #[must_use]
    pub fn check(&self) -> Vec<(Issue, ObjectId)> {
        let mut used = BTreeSet::new();
        used.extend(self.links.iter().flat_map(|(i, j)| [*i, *j]));
        used.extend(self.tees.iter().map(|(i, _)| *i));
        let drawn = |class| self.ports.iter().any(|p| !p.connector && p.class == class);
        let later: Vec<_> = [Some(Class::Gas), Some(Class::Exhaust)]
            .into_iter()
            .filter(|class| !drawn(*class))
            .collect();
        let mut found: Vec<(Issue, ObjectId)> = self
            .ports
            .iter()
            .enumerate()
            // Electrical connectors are joined by circuits, not only by drawn runs, and a boiler
            // needs its gas only once the project has gas pipes, a cooker hood its duct only once
            // it has exhaust ducts: until then it may clean the air and give it back.
            .filter(|(i, p)| {
                let apart = p.domain == "cable" || later.contains(&p.class);
                !(used.contains(i) || p.connector && apart)
            })
            .map(|(_, p)| (Issue::OpenEnd, p.element))
            .collect();
        found.extend(
            self.runs
                .iter()
                .filter(|d| d.system.is_none())
                .map(|d| (Issue::Unassigned, d.id)),
        );
        let class_of = |id: ObjectId| {
            self.runs
                .iter()
                .find(|d| d.id == id)
                .and_then(|d| d.system.as_ref().map(|s| s.class))
        };
        let joined = self
            .links
            .iter()
            .filter_map(|(i, j)| {
                let (a, b) = (self.ports.get(*i)?, self.ports.get(*j)?);
                Some((a.class, b.class, a.element))
            })
            .chain(self.tees.iter().filter_map(|(i, main)| {
                let a = self.ports.get(*i)?;
                Some((a.class, class_of(*main), a.element))
            }));
        found.extend(
            joined
                .filter(|(a, b, _)| a.zip(*b).is_some_and(|(a, b)| a != b))
                .map(|(_, _, element)| (Issue::ClassConflict, element)),
        );
        found.sort_unstable();
        found
    }
}

/// Positions of a run's fittings below this are its own bends.
fn path_len(d: &Derived) -> usize {
    d.run.path.len()
}
