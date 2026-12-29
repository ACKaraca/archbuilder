//! The steel parts of the project as a workshop makes them: the members cut to length with the
//! holes of every bolt that goes through them, the plates of the connections with their outline
//! and holes, and the bolts. Equal parts are one part with a count and a mark.
//!
//! A beam that meets the web side of a column ends at the edges of its flanges like everywhere in the
//! model; the holes in the web are there once the beam reaches to it by its extension.

use std::collections::BTreeMap;

use arc_base::ObjectId;
use arc_base::math::{Point3, Vector3};
use arc_doc::Snapshot;
use arc_geom::Polyhedron;

use crate::connection::{self, BeamEnd, Connection, ConnectionKind};
use crate::profile::{Material, Section, Shape};
use crate::structural::{self, Beam, Body};
use crate::types::{BEAM, BEAM_SYSTEM, COLUMN, CONNECTION, TRUSS};
use crate::{framing, phase, spatial};

type P = [f64; 2];

/// Directions this near to parallel count as parallel.
const ALONG: f64 = 0.999;

/// The side of a profile a hole goes in from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Face {
    /// The web, seen from the front; the face of a plate.
    Front,
    /// The top flange.
    Top,
    /// The bottom flange.
    Bottom,
    /// The wall behind the front one of a hollow section.
    Behind,
}

/// A round hole, lengths in meters.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Drill {
    /// Its side.
    pub face: Face,
    /// From the start of the part, and from the lower edge of a web or the front edge of a flange.
    pub at: P,
    /// Its diameter.
    pub diameter: f64,
}

/// What a part is cut from.
#[derive(Debug, Clone, PartialEq)]
pub enum Stock {
    /// A length of a profile, with the contours cut out of its web.
    Profile {
        /// The profile.
        section: Section,
        /// Its length.
        length: f64,
        /// The contours cut out of the web, clockwise.
        cuts: Vec<Vec<P>>,
    },
    /// A plate with a closed outline, counterclockwise from the corner of its bounding box.
    Plate {
        /// The outline.
        outline: Vec<P>,
        /// Its thickness.
        thickness: f64,
    },
}

/// A part to make.
#[derive(Debug, Clone, PartialEq)]
pub struct Part {
    /// Its mark: `C1` a column, `B1` a beam, `T1` a member of a truss, `L1` an angle of a
    /// connection and `P1` a plate.
    pub mark: String,
    /// What it is cut from.
    pub stock: Stock,
    /// The grade of its steel.
    pub grade: String,
    /// Its holes.
    pub drills: Vec<Drill>,
    /// How many there are.
    pub count: usize,
    /// The mass of one, in kilograms, without its holes.
    pub mass: f64,
    /// The members or connections it is in.
    pub of: Vec<ObjectId>,
}

impl Part {
    /// The length and the width of its box.
    #[must_use]
    pub fn size(&self) -> P {
        match &self.stock {
            Stock::Profile {
                section, length, ..
            } => [*length, section.depth],
            Stock::Plate { outline, .. } => outline.iter().fold([0.0, 0.0], |m, p| {
                [f64::max(m[0], p[0]), f64::max(m[1], p[1])]
            }),
        }
    }
}

/// The parts of the project.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Steel {
    /// The parts, by mark.
    pub parts: Vec<Part>,
    /// How many bolts there are of each diameter in tenths of a millimeter.
    pub bolts: BTreeMap<u32, usize>,
    /// The steel members no part is made of: bent ones and leaning columns.
    pub skipped: Vec<ObjectId>,
}

/// The hole for a bolt of `diameter`, by EN 1090-2.
#[must_use]
pub fn hole_for(diameter: f64) -> f64 {
    diameter
        + if diameter < 0.0155 {
            0.001
        } else if diameter < 0.0265 {
            0.002
        } else {
            0.003
        }
}

/// A steel member in place.
struct Member {
    id: ObjectId,
    letter: char,
    section: Section,
    from: Point3,
    /// Along it, across its width and up its depth.
    axes: [Vector3; 3],
    length: f64,
    drills: Vec<Drill>,
    cuts: Vec<Vec<P>>,
}

/// A bolt: the ends of its axis and its diameter.
struct Bolt {
    ends: [Point3; 2],
    diameter: f64,
}

impl Bolt {
    fn of(body: &Body) -> Self {
        Self {
            ends: [body.frame.0, body.frame.1],
            diameter: body.section.width,
        }
    }

    /// Its ends in the axes `axes` at `from`, and which of the axes it runs along.
    fn within(&self, from: Point3, axes: &[Vector3; 3]) -> Option<([[f64; 3]; 2], usize)> {
        let d = (self.ends[1] - self.ends[0]).try_normalize(1.0e-12)?;
        let along = axes.iter().position(|a| a.dot(&d).abs() > ALONG)?;
        Some((
            self.ends
                .map(|p| [0, 1, 2].map(|k| axes.get(k).map_or(0.0, |a| (p - from).dot(a)))),
            along,
        ))
    }
}

/// The walls of `s` a bolt can go through: whether it lies across the width, its face and where
/// its middle is on the axis of the bolt.
fn walls(s: &Section) -> Vec<(bool, Face, f64)> {
    let (w, d) = (s.width / 2.0, s.depth / 2.0);
    let (web, flange) = (s.web / 2.0, s.flange / 2.0);
    match s.shape {
        Shape::I => vec![
            (true, Face::Front, 0.0),
            (false, Face::Top, d - flange),
            (false, Face::Bottom, flange - d),
        ],
        Shape::Channel => vec![
            (true, Face::Front, web - w),
            (false, Face::Top, d - flange),
            (false, Face::Bottom, flange - d),
        ],
        Shape::Tee => vec![(true, Face::Front, 0.0), (false, Face::Top, d - flange)],
        Shape::Angle => vec![(true, Face::Front, web - w), (false, Face::Bottom, web - d)],
        Shape::Rhs => vec![
            (true, Face::Front, web - w),
            (true, Face::Behind, w - web),
            (false, Face::Top, d - web),
            (false, Face::Bottom, web - d),
        ],
        Shape::Rect => vec![(true, Face::Front, 0.0)],
        _ => Vec::new(),
    }
}

impl Member {
    fn of(id: ObjectId, letter: char, body: &Body) -> Option<Self> {
        let (a, b, u) = body.frame;
        let w = (b - a).try_normalize(1.0e-12)?;
        Some(Self {
            id,
            letter,
            section: body.section.clone(),
            from: a,
            axes: [w, u, w.cross(&u)],
            length: (b - a).norm(),
            drills: Vec::new(),
            cuts: Vec::new(),
        })
    }

    /// Takes `by` off the end `end`.
    fn shorten(&mut self, end: BeamEnd, by: f64) {
        self.length -= by;
        if end == BeamEnd::Start {
            self.from += self.axes[0] * by;
        }
    }

    /// The holes `bolt` makes in it.
    fn drill(&mut self, bolt: &Bolt) {
        let Some((ends, along)) = bolt.within(self.from, &self.axes) else {
            return;
        };
        let s = ends[0][0];
        if along == 0 || !(0.0..=self.length).contains(&s) {
            return;
        }
        let half = [0.0, self.section.width / 2.0, self.section.depth / 2.0];
        let other = 3 - along;
        let (Some(first), Some(last), Some(aside), Some(reach)) = (
            ends[0].get(along),
            ends[1].get(along),
            ends[0].get(other),
            half.get(other),
        ) else {
            return;
        };
        if aside.abs() >= *reach {
            return;
        }
        for (across, face, at) in walls(&self.section) {
            if across == (along == 1) && (first.min(*last)..=first.max(*last)).contains(&at) {
                self.drills.push(Drill {
                    face,
                    at: [s, aside + reach],
                    diameter: hole_for(bolt.diameter),
                });
            }
        }
    }

    /// The holes that the beam itself has through its web.
    fn open(&mut self, beam: &Beam, start: Point3) {
        let off = (self.from - start).dot(&self.axes[0]);
        for hole in &beam.holes {
            let [x, y] = [hole.along - off, hole.up + self.section.depth / 2.0];
            if hole.round {
                self.drills.push(Drill {
                    face: Face::Front,
                    at: [x, y],
                    diameter: hole.width,
                });
            } else {
                let (w, h) = (hole.width / 2.0, hole.height / 2.0);
                self.cuts.push(vec![
                    [x - w, y - h],
                    [x - w, y + h],
                    [x + w, y + h],
                    [x + w, y - h],
                ]);
            }
        }
    }

    fn part(self) -> Part {
        Part {
            mark: self.letter.to_string(),
            mass: self.section.properties().area * self.length * self.section.class.density(),
            grade: self.section.material.clone(),
            stock: Stock::Profile {
                section: self.section,
                length: self.length,
                cuts: self.cuts,
            },
            drills: self.drills,
            count: 1,
            of: vec![self.id],
        }
    }
}

/// A plate in place: its outline and thickness, and where the corner of its box is.
struct Flat {
    outline: Vec<P>,
    thickness: f64,
    from: Point3,
    /// Along its longest edge, across it and out of it.
    axes: [Vector3; 3],
}

impl Flat {
    /// The plate `solid`, its longest edge or the one along `along` first.
    fn of(solid: &Polyhedron, along: Option<Vector3>) -> Option<Self> {
        let (face, _) = (0..solid.faces().len())
            .filter_map(|i| Some((i, solid.face_area(i)?)))
            .reduce(|a, b| if b.1 > a.1 + 1.0e-9 { b } else { a })?;
        let normal = solid.face_normal(face)?;
        let ring: Vec<Point3> = solid
            .faces()
            .get(face)?
            .outer
            .iter()
            .filter_map(|v| solid.vertices().get(*v as usize).copied())
            .collect();
        let edges = ring.iter().zip(ring.iter().cycle().skip(1));
        let longest = edges
            .map(|(a, b)| b - a)
            .reduce(|a, b| if b.norm() > a.norm() + 1.0e-9 { b } else { a })?;
        let x = along.unwrap_or(longest).try_normalize(1.0e-12)?;
        let y = normal.cross(&x);
        let first = *ring.first()?;
        let flat = |p: Point3| [(p - first).dot(&x), (p - first).dot(&y)];
        let least = ring.iter().map(|p| flat(*p)).fold([f64::MAX; 2], |m, p| {
            [f64::min(m[0], p[0]), f64::min(m[1], p[1])]
        });
        let depths = solid.vertices().iter().map(|p| (first - p).dot(&normal));
        Some(Self {
            outline: ring
                .iter()
                .map(|p| flat(*p))
                .map(|p| [p[0] - least[0], p[1] - least[1]])
                .collect(),
            thickness: depths.fold(0.0, f64::max),
            from: first + x * least[0] + y * least[1],
            axes: [x, y, normal],
        })
    }

    /// Where the bolts go through it, with their diameter.
    fn drills(&self, bolts: &[Bolt]) -> Vec<Drill> {
        let through = |b: &Bolt| {
            let (ends, along) = b.within(self.from, &self.axes)?;
            let middle = -self.thickness / 2.0;
            let (lo, hi) = (ends[0][2].min(ends[1][2]), ends[0][2].max(ends[1][2]));
            let at = [ends[0][0], ends[0][1]];
            let inside = crate::floor::inside(&self.outline, at);
            (along == 2 && lo <= middle && middle <= hi && inside).then_some(Drill {
                face: Face::Front,
                at,
                diameter: hole_for(b.diameter),
            })
        };
        bolts.iter().filter_map(through).collect()
    }

    fn part(self, grade: &str, drills: Vec<Drill>, of: ObjectId) -> Part {
        let area = crate::floor::signed_area(&self.outline).abs();
        Part {
            mark: "P".to_owned(),
            mass: area * self.thickness * Material::Steel.density(),
            stock: Stock::Plate {
                outline: self.outline,
                thickness: self.thickness,
            },
            grade: grade.to_owned(),
            drills,
            count: 1,
            of: vec![of],
        }
    }
}

/// The angle whose legs are the plates `web`, on the web of the beam, and `support`.
fn angle(web: &Body, support: &Body, bolts: &[Bolt], grade: &str, of: ObjectId) -> Option<Part> {
    // The long edge of both legs is the line they share.
    let (first, second) = (web.solids.first()?, support.solids.first()?);
    let middle = |s: &Polyhedron| {
        let b = s.bounding_box();
        b.min() + (b.max() - b.min()) / 2.0
    };
    let normals = [first, second].map(|s| Flat::of(s, None).map(|f| f.axes[2]));
    let [Some(n), Some(m)] = normals else {
        return None;
    };
    let along = n.cross(&m);
    let mut drills = Vec::new();
    let mut leg = 0.0_f64;
    let mut size = (0.0, 0.0);
    for (solid, other, face) in [(first, second, Face::Front), (second, first, Face::Bottom)] {
        let flat = Flat::of(solid, Some(along))?;
        let [length, wide] = flat.outline.iter().fold([0.0, 0.0], |a, p| {
            [f64::max(a[0], p[0]), f64::max(a[1], p[1])]
        });
        // The leg on the support begins behind the other one.
        let behind = if face == Face::Bottom {
            flat.thickness
        } else {
            0.0
        };
        let heel_low = (middle(other) - flat.from).dot(&flat.axes[1]) < wide / 2.0;
        drills.extend(flat.drills(bolts).into_iter().map(|d| Drill {
            face,
            at: [
                (flat.from + flat.axes[0] * d.at[0] - middle(first)).dot(&along.normalize())
                    + length / 2.0,
                behind + if heel_low { d.at[1] } else { wide - d.at[1] },
            ],
            ..d
        }));
        leg = leg.max(wide + behind);
        size = (length, flat.thickness);
    }
    let (length, thickness) = size;
    let mm = |v: f64| (v * 1000.0).round();
    let section = Section {
        name: format!("L{}x{}", mm(leg), mm(thickness)),
        shape: Shape::Angle,
        depth: leg,
        width: leg,
        web: thickness,
        flange: thickness,
        radius: 0.0,
        material: grade.to_owned(),
        class: Material::Steel,
    };
    Some(Part {
        mark: "L".to_owned(),
        mass: section.properties().area * length * Material::Steel.density(),
        grade: grade.to_owned(),
        stock: Stock::Profile {
            section,
            length,
            cuts: Vec::new(),
        },
        drills,
        count: 1,
        of: vec![of],
    })
}

/// The members of steel of the project; what no part can be made of goes to `skipped`.
fn members(snapshot: &Snapshot, skipped: &mut Vec<ObjectId>) -> Vec<Member> {
    let mut out = Vec::new();
    for (key, letter) in [(COLUMN, 'C'), (BEAM, 'B')] {
        for object in spatial::objects(snapshot, key) {
            if phase::is_demolished(snapshot, object.id) {
                continue;
            }
            let Some(body) = structural::plain_body(snapshot, &object) else {
                continue;
            };
            if body.section.class != Material::Steel {
                continue;
            }
            let member = Member::of(object.id, letter, &body).filter(|_| body.path.is_empty());
            let Some(mut member) = member else {
                skipped.push(object.id);
                continue;
            };
            if key == BEAM
                && let Some(beam) = Beam::from_values(&object.values)
                && let Some(level) = structural::level_of(snapshot, &object)
            {
                let start = Point3::new(beam.start[0], beam.start[1], level + beam.start_z);
                member.open(&beam, start);
            }
            out.push(member);
        }
    }
    for (key, letter) in [(BEAM_SYSTEM, 'B'), (TRUSS, 'T')] {
        for object in spatial::objects(snapshot, key) {
            if phase::is_demolished(snapshot, object.id) {
                continue;
            }
            out.extend(
                framing::pieces(snapshot, &object)
                    .iter()
                    .filter_map(|p| framing::piece_body(snapshot, p))
                    .filter(|b| b.section.class == Material::Steel)
                    .filter_map(|b| Member::of(object.id, letter, &b)),
            );
        }
    }
    out
}

/// What two equal parts have in common: everything but their mark and place.
fn key(part: &Part) -> String {
    let tenth = |v: f64| (v * 1.0e4).round() + 0.0;
    let mut drills: Vec<String> = part
        .drills
        .iter()
        .map(|d| {
            let [x, y] = d.at.map(tenth);
            format!("{:?} {x} {y} {}", d.face, tenth(d.diameter))
        })
        .collect();
    drills.sort_unstable();
    drills.dedup();
    let ring = |r: &[P]| r.iter().map(|p| p.map(tenth)).collect::<Vec<_>>();
    let stock = match &part.stock {
        Stock::Profile {
            section,
            length,
            cuts,
        } => format!(
            "{} {:09} {:?}",
            section.name,
            tenth(*length),
            cuts.iter().map(|c| ring(c)).collect::<Vec<_>>()
        ),
        Stock::Plate { outline, thickness } => {
            format!("{:06} {:?}", tenth(*thickness), ring(outline))
        }
    };
    format!("{} {stock} {} {drills:?}", part.mark, part.grade)
}

/// The steel parts of the project.
#[must_use]
pub fn parts(snapshot: &Snapshot) -> Steel {
    let mut out = Steel::default();
    let mut members = members(snapshot, &mut out.skipped);
    let mut all = Vec::new();
    let mut every: Vec<Bolt> = Vec::new();
    for object in spatial::objects(snapshot, CONNECTION) {
        let Some(d) = Connection::from_values(&object.values) else {
            continue;
        };
        if phase::is_demolished(snapshot, d.host) {
            continue;
        }
        let Some(host) = members.iter_mut().find(|m| m.id == d.host) else {
            continue;
        };
        let Some(found) = connection::parts(snapshot, &object) else {
            continue;
        };
        // The plate across the end takes its thickness off the member.
        if matches!(d.kind, ConnectionKind::EndPlate | ConnectionKind::Haunch) {
            host.shorten(d.end, d.thickness);
        }
        let grade = host.section.material.clone();
        let bolts: Vec<Bolt> = found.bolts.iter().map(Bolt::of).collect();
        for bolt in &bolts {
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "a bolt is 64 mm at most"
            )]
            let tenths = (bolt.diameter * 1.0e4).round() as u32;
            *out.bolts.entry(tenths).or_default() += 1;
        }
        if d.kind == ConnectionKind::AngleCleat {
            all.extend(found.plates.chunks_exact(2).filter_map(|pair| match pair {
                [web, support] => angle(web, support, &bolts, &grade, object.id),
                _ => None,
            }));
        } else {
            let solids = found.plates.iter().flat_map(|b| &b.solids);
            all.extend(solids.filter_map(|s| Flat::of(s, None)).map(|flat| {
                let drills = flat.drills(&bolts);
                flat.part(&grade, drills, object.id)
            }));
        }
        every.extend(bolts);
    }
    for member in &mut members {
        for bolt in &every {
            member.drill(bolt);
        }
    }
    all.extend(members.into_iter().map(Member::part));
    let mut same: BTreeMap<String, Part> = BTreeMap::new();
    for part in all {
        let key = key(&part);
        match same.get_mut(&key) {
            Some(first) => {
                first.count += 1;
                first.of.extend(part.of);
            }
            None => {
                same.insert(key, part);
            }
        }
    }
    let mut numbers: BTreeMap<String, usize> = BTreeMap::new();
    for mut part in same.into_values() {
        let n = numbers.entry(part.mark.clone()).or_default();
        *n += 1;
        part.mark = format!("{}{n}", part.mark);
        part.of.sort_unstable();
        part.of.dedup();
        out.parts.push(part);
    }
    out
}
