//! Stairs that are built of members in place of a cast slab: treads on two beams, on one beam in
//! the middle, or between two cheeks. The members are derived from the layout of the stair
//! ([`crate::stair::Layout`]) and never stored; the material of the stair says what they are of.

use arc_doc::Value;

use crate::stair::{Layout, Run};
use crate::types::{self, stair as f};

type P = [f64; 2];

/// The range of the width of a beam or cheek, in meters.
pub const BEAM_WIDTH_RANGE: (f64, f64) = (0.005, 0.6);
/// The range of the depth of a beam or cheek, in meters.
pub const BEAM_DEPTH_RANGE: (f64, f64) = (0.05, 1.0);
/// The range of the thickness of the treads, in meters.
pub const PLATE_RANGE: (f64, f64) = (0.004, 0.2);
/// The thickness of the risers, in meters.
pub const RISER_BOARD: f64 = 0.018;
/// How far the top of a cheek is above the line of the nosings, in meters.
const CHEEK_ABOVE: f64 = 0.05;
/// How far beams stay from the edge of the stair, as a part of its width.
const INSET: f64 = 0.1;

coded! {
    /// What carries the treads.
    Carriage {
        /// A cast slab with the steps on it.
        #[default]
        Slab = 0, "slab";
        /// Two stepped beams under the treads.
        TwoBeams = 1, "two_beams";
        /// One stepped beam in the middle.
        MiddleBeam = 2, "middle_beam";
        /// A cheek at each end of the treads.
        Cheeks = 3, "cheeks";
    }
}

/// How a stair is built, lengths in meters. A slab reads none of the sizes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Build {
    /// What carries the treads.
    pub carriage: Carriage,
    /// The width of a beam or cheek.
    pub beam_width: f64,
    /// Its depth square to the slope; under the steps for a beam.
    pub beam_depth: f64,
    /// The thickness of the treads and the landings.
    pub plate: f64,
    /// Whether there are no risers between the treads.
    pub open: bool,
}

impl Default for Build {
    fn default() -> Self {
        Self::usual(Carriage::Slab)
    }
}

impl Build {
    /// The usual sizes of `carriage` in timber.
    #[must_use]
    pub const fn usual(carriage: Carriage) -> Self {
        let (beam_width, beam_depth, plate) = match carriage {
            Carriage::Slab | Carriage::TwoBeams => (0.08, 0.16, 0.04),
            // The treads stand out on both sides of the beam.
            Carriage::MiddleBeam => (0.16, 0.24, 0.05),
            Carriage::Cheeks => (0.05, 0.28, 0.04),
        };
        Self {
            carriage,
            beam_width,
            beam_depth,
            plate,
            open: false,
        }
    }

    /// Whether the stair is of members.
    #[must_use]
    pub fn framed(&self) -> bool {
        self.carriage != Carriage::Slab
    }

    /// How a record says the stair is built; the usual sizes where it says none.
    #[must_use]
    pub fn from_values(values: &[Option<Value>]) -> Self {
        let usual = Self::usual(Carriage::of_field(values, f::CARRIAGE));
        let m = |at, or| types::meters(values, at).unwrap_or(or);
        Self {
            carriage: usual.carriage,
            beam_width: m(f::STRING_WIDTH, usual.beam_width),
            beam_depth: m(f::STRING_DEPTH, usual.beam_depth),
            plate: m(f::TREAD_PLATE, usual.plate),
            open: values.get(f::OPEN_RISERS) == Some(&Some(Value::Bool(true))),
        }
    }

    /// The material of the treads of the stair of `values`: their own, else `whole`, the one of the
    /// stair.
    #[must_use]
    pub fn treads_of<'a>(values: &'a [Option<Value>], whole: &'a str) -> &'a str {
        types::text(values, f::TREAD_MATERIAL)
            .filter(|n| !n.trim().is_empty())
            .unwrap_or(whole)
    }

    /// Writes the fields of a stair of members; a slab leaves them away.
    pub(crate) fn write(&self, values: &mut Vec<Option<Value>>) {
        if !self.framed() {
            return;
        }
        values.resize(values.len().max(f::OPEN_RISERS + 1), None);
        values[f::CARRIAGE] = Some(Value::Enum(self.carriage.code()));
        values[f::STRING_WIDTH] = Some(types::length(self.beam_width));
        values[f::STRING_DEPTH] = Some(types::length(self.beam_depth));
        values[f::TREAD_PLATE] = Some(types::length(self.plate));
        values[f::OPEN_RISERS] = Some(Value::Bool(self.open));
    }
}

/// What a member of a stair is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// A tread, or the plate of a landing.
    Tread,
    /// The board between two treads.
    Riser,
    /// A beam or cheek along a run.
    Beam,
    /// A beam around a landing.
    Rim,
}

/// The form of a member.
#[derive(Debug, Clone, PartialEq)]
pub enum Form {
    /// A side view along and up from the foot of its run, `width` thick from `from` to the left of
    /// the middle of the run toward the right.
    Side {
        /// The corners, counterclockwise.
        outline: Vec<P>,
        /// Where it starts, to the left of the middle.
        from: f64,
        /// How wide it is.
        width: f64,
    },
    /// A level plate over an outline in plan.
    Flat {
        /// The corners, counterclockwise.
        outline: Vec<P>,
        /// Its top above the base of the stair.
        top: f64,
        /// Its thickness.
        thickness: f64,
    },
}

/// A member.
#[derive(Debug, Clone, PartialEq)]
pub struct Part {
    /// What it is.
    pub role: Role,
    /// Its form.
    pub form: Form,
}

impl Part {
    /// Its volume, in cubic meters.
    #[must_use]
    pub fn volume(&self) -> f64 {
        let area = |o: &[P]| crate::floor::signed_area(o).abs();
        match &self.form {
            Form::Side { outline, width, .. } => area(outline) * width,
            Form::Flat {
                outline, thickness, ..
            } => area(outline) * thickness,
        }
    }
}

/// The side view of a stepped run in its own `(along, up)` plane.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Stepped {
    pub risers: usize,
    pub riser: f64,
    pub tread: f64,
    /// The depth under the roots of the steps, square to the slope.
    pub depth: f64,
    /// How far the steps are below the walking surface.
    pub sunk: f64,
    /// The level the foot is cut at.
    pub foot: f64,
    /// The underside of the landing the run arrives at: it runs on below it, so that the whole
    /// depth is held.
    pub head: Option<f64>,
}

impl Stepped {
    fn slope(&self) -> f64 {
        self.riser / self.tread
    }

    /// The upright depth under the roots of the steps.
    fn drop(&self) -> f64 {
        self.depth * self.tread.hypot(self.riser) / self.tread + self.sunk
    }

    /// The horizontal length.
    fn length(&self) -> f64 {
        self.risers.saturating_sub(1) as f64 * self.tread
    }

    /// Where the underside reaches the elevation `z`.
    pub(crate) fn reaches(&self, z: f64) -> f64 {
        (z + self.drop()) / self.slope()
    }

    /// The corners, counterclockwise.
    pub(crate) fn outline(&self) -> Vec<P> {
        let (length, slope, drop) = (self.length(), self.slope(), self.drop());
        let mut out = vec![[0.0, self.foot.max(-drop)]];
        for k in 0..self.risers.saturating_sub(1) {
            let top = (k + 1) as f64 * self.riser - self.sunk;
            out.push([k as f64 * self.tread, top]);
            out.push([(k + 1) as f64 * self.tread, top]);
        }
        let end = slope * length - drop;
        match self.head.filter(|z| *z > end + 1.0e-6) {
            Some(z) => {
                if (slope * length - self.sunk - z).abs() > 1.0e-6 {
                    out.push([length, z]);
                }
                out.push([self.reaches(z), z]);
            }
            None => out.push([length, end.max(self.foot)]),
        }
        let foot = self.reaches(self.foot);
        if foot > 1.0e-6 && end > self.foot {
            out.push([foot, self.foot]);
        }
        out.reverse();
        out
    }
}

/// The side view of a cheek of `s`, whose `depth` is the one of the whole board.
fn cheek(s: &Stepped) -> Vec<P> {
    let (length, slope) = (s.length(), s.slope());
    let up = s.riser + CHEEK_ABOVE;
    let drop = s.depth * s.tread.hypot(s.riser) / s.tread - up;
    let end = slope * length - drop;
    let mut out = vec![[0.0, s.foot.max(-drop)]];
    let foot = (s.foot + drop) / slope;
    if foot > 1.0e-6 && end > s.foot {
        out.push([foot, s.foot]);
    }
    out.push([length, end.max(s.foot)]);
    out.push([length, slope * length + up]);
    out.push([0.0, up]);
    out
}

/// The outline a beam of `width` leaves inside the convex `outline`, corner by corner; `None` when
/// nothing is left.
fn inside(outline: &[P], width: f64) -> Option<Vec<P>> {
    let n = outline.len();
    let mut out = Vec::with_capacity(n);
    for k in 0..n {
        let (a, b, c) = (outline[(k + n - 1) % n], outline[k], outline[(k + 1) % n]);
        let unit = |p: P, q: P| {
            let d = [q[0] - p[0], q[1] - p[1]];
            let l = d[0].hypot(d[1]).max(f64::MIN_POSITIVE);
            [d[0] / l, d[1] / l]
        };
        let (u, v) = (unit(a, b), unit(b, c));
        let turn = u[0] * v[1] - u[1] * v[0];
        if turn < 0.05 {
            return None;
        }
        // The two lines `width` to the left of the edges meet along both of them.
        let s = width / turn;
        out.push([b[0] + (v[0] - u[0]) * s, b[1] + (v[1] - u[1]) * s]);
    }
    let left = crate::floor::signed_area(&out);
    let kept = (0..n).all(|k| {
        let (p, q) = (outline[k], outline[(k + 1) % n]);
        let (i, j) = (out[k], out[(k + 1) % n]);
        (q[0] - p[0]) * (j[0] - i[0]) + (q[1] - p[1]) * (j[1] - i[1]) > 0.0
    });
    (left > 0.0 && kept).then_some(out)
}

impl Layout {
    /// How thick the treads of a framed stair can be.
    pub(crate) fn plate(&self) -> f64 {
        self.stair.build.plate.min(self.riser * 0.9)
    }

    /// The depth of the beams around a landing of a framed stair: they hold the whole end of the
    /// run below.
    fn rim(&self) -> f64 {
        let b = &self.stair.build;
        self.riser + b.beam_depth * self.stair.tread.hypot(self.riser) / self.stair.tread
    }

    /// The members of a run of a framed stair; none of a cast one.
    #[must_use]
    pub fn run_parts(&self, run: &Run) -> Vec<Part> {
        let (b, s) = (&self.stair.build, &self.stair);
        if !b.framed() {
            return Vec::new();
        }
        let plate = self.plate();
        let stepped = Stepped {
            risers: run.risers,
            riser: self.riser,
            tread: s.tread,
            depth: b.beam_depth,
            sunk: plate,
            foot: if run.base > 0.0 {
                -plate - self.rim()
            } else {
                0.0
            },
            head: None,
        };
        let cheeks = b.carriage == Carriage::Cheeks;
        let wide = b.beam_width.min(s.width * 0.4);
        let half = s.width / 2.0;
        let (outline, starts) = match b.carriage {
            Carriage::Slab => return Vec::new(),
            Carriage::TwoBeams => {
                let away = (s.width * INSET).min((s.width - 2.0 * wide) / 2.0);
                (stepped.outline(), vec![half - away, away + wide - half])
            }
            Carriage::MiddleBeam => (stepped.outline(), vec![wide / 2.0]),
            Carriage::Cheeks => (cheek(&stepped), vec![half, wide - half]),
        };
        let mut out: Vec<Part> = starts
            .into_iter()
            .map(|from| Part {
                role: Role::Beam,
                form: Form::Side {
                    outline: outline.clone(),
                    from,
                    width: wide,
                },
            })
            .collect();
        let from = if cheeks { half - wide } else { half };
        let mut board = |role, [a, z]: P, [low, high]: P| {
            out.push(Part {
                role,
                form: Form::Side {
                    outline: vec![[a, low], [z, low], [z, high], [a, high]],
                    from,
                    width: 2.0 * from,
                },
            });
        };
        for k in 0..run.risers {
            let (a, top) = (k as f64 * s.tread, (k + 1) as f64 * self.riser);
            if k + 1 < run.risers {
                board(Role::Tread, [a, a + s.tread], [top - plate, top]);
            }
            if !b.open {
                board(
                    Role::Riser,
                    [a - RISER_BOARD, a],
                    [top - self.riser, top - plate],
                );
            }
        }
        out
    }

    /// The members of a landing of a framed stair with its top at `top`: the plate and a beam
    /// along each side; for a turning tread the plate alone.
    #[must_use]
    pub fn landing_parts(&self, corners: &[P], top: f64) -> Vec<Part> {
        let b = &self.stair.build;
        if !b.framed() || corners.len() < 3 {
            return Vec::new();
        }
        let plate = self.plate();
        let flat = |role, outline, top, thickness| Part {
            role,
            form: Form::Flat {
                outline,
                top,
                thickness,
            },
        };
        let mut out = vec![flat(Role::Tread, corners.to_vec(), top, plate)];
        if self.winds() {
            return out;
        }
        if let Some(inner) = inside(corners, b.beam_width) {
            let n = corners.len();
            // A beam never goes below the floor the stair stands on.
            let depth = self.rim().min(top - plate);
            out.extend((0..n).map(|k| {
                let j = (k + 1) % n;
                let ring = vec![corners[k], corners[j], inner[j], inner[k]];
                flat(Role::Rim, ring, top - plate, depth)
            }));
        }
        out
    }

    /// Every member of a framed stair; none of a cast one.
    #[must_use]
    pub fn parts(&self) -> Vec<Part> {
        let runs = self.runs.iter().flat_map(|r| self.run_parts(r));
        let own = self.landing_parts(&self.landing, self.landing_top);
        let more = self
            .landings
            .iter()
            .flat_map(|(c, top)| self.landing_parts(c, *top));
        runs.chain(own).chain(more).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stair::{Shape, Stair, Turn};
    use arc_geom::Polyhedron;

    fn stair(shape: Shape, carriage: Carriage) -> Stair {
        Stair {
            shape,
            turn: Turn::Left,
            start: [0.0, 0.0],
            direction: 0.0,
            width: 1.0,
            tread: 0.28,
            max_riser: 0.18,
            waist: 0.15,
            railings: [true, true],
            top_level: None,
            radius: crate::stair::DEFAULT_RADIUS,
            build: Build::usual(carriage),
        }
    }

    #[test]
    fn a_framed_stair_has_a_tread_on_every_step_and_its_solids_carry_its_volume() {
        for shape in Shape::ALL.into_iter().filter(|s| *s != Shape::Sketch) {
            for carriage in Carriage::ALL {
                let s = stair(shape, carriage);
                assert_eq!(Stair::from_values(&s.values("S")), Some(s), "{shape:?}");
                let l = Layout::new(&s, 3.0).unwrap();
                let parts = l.parts();
                assert_eq!(parts.is_empty(), carriage == Carriage::Slab);
                if carriage != Carriage::Slab {
                    let treads = parts.iter().filter(|p| p.role == Role::Tread).count();
                    // A tread less than risers; a landing is one of them.
                    assert_eq!(treads, l.risers - 1, "{shape:?} {carriage:?}");
                    let beams = parts.iter().filter(|p| p.role == Role::Beam).count();
                    let each = if carriage == Carriage::MiddleBeam {
                        1
                    } else {
                        2
                    };
                    assert_eq!(beams, each * l.runs.len());
                }
                let solids = l.solids(0.0).unwrap();
                let sum: f64 = solids.iter().map(Polyhedron::volume).sum();
                assert!(
                    (sum - l.volume()).abs() < 1.0e-6,
                    "{shape:?} {carriage:?} {sum} {}",
                    l.volume()
                );
                let low = solids
                    .iter()
                    .flat_map(|s| s.vertices().iter().map(|p| p.z))
                    .fold(f64::MAX, f64::min);
                assert!(low > -1.0e-9, "{shape:?} {carriage:?} {low}");
            }
        }
    }

    #[test]
    fn a_cast_run_holds_its_landing_over_its_whole_depth() {
        let l = Layout::new(&stair(Shape::UTurn, Carriage::Slab), 3.0).unwrap();
        let [up, on] = [0, 1].map(|k| l.side(&l.runs[k]).outline());
        let landing = l.landing_top - l.landing_thickness();
        // The waist runs on below the landing until it meets its underside.
        let far = up.iter().map(|p| p[0]).fold(0.0, f64::max);
        assert!(far > l.runs[0].length + 0.2, "{far}");
        assert!(
            up.iter()
                .any(|p| p[0] == far && (p[1] - landing).abs() < 1.0e-9)
        );
        // The run above starts at the edge of the landing, down to its underside at most.
        let low = on.iter().map(|p| p[1]).fold(0.0, f64::min);
        assert!(
            low < -0.17 && low >= -l.landing_thickness() - 1.0e-9,
            "{low}"
        );
    }
}
