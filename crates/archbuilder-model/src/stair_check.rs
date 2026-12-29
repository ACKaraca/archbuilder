//! Whether the runs of a stair carry what walks on them: the slab of a cast stair with its bars,
//! or the beams and treads of a stair of members, each as a part of what it can take. A run is a
//! beam on two supports, from the middle of one landing to the middle of the next. It helps to
//! choose sizes; it does not replace the design of an engineer.
//!
//! The factors are those of EN 1990 (1.35 and 1.5), EN 1992-1-1 for concrete, EN 1993-1-1 for
//! steel and EN 1995-1-1 for timber of the class C24 indoors under a load of medium duration.
// shortcut: turning treads, spirals, the beams of landings and the joints between the members are
// not checked; add them when a project needs a stair of that kind on its own.

use arc_doc::{Object, Snapshot};

use crate::material::{Class, Library, Material, element_material};
use crate::rebar_check::{self, Slab};
use crate::stair::{Layout, Placed, Run};
use crate::stair_frame::{Build, Carriage, Part, Role};
use crate::types::STAIR;

/// The gravity, in meters per square second.
const GRAVITY: f64 = 9.81;
/// The weight of a cubic meter of reinforced concrete, in newtons.
const CONCRETE: f64 = 25_000.0;
/// The factors of what is always there and of what comes and goes.
const DEAD: f64 = 1.35;
const LIVE: f64 = 1.5;
/// The most a beam or tread may bend, as a part of its span.
const BEND: f64 = 1.0 / 300.0;
/// The span of a cast slab on two supports, in times the depth of its bars.
const SLAB_SPAN: f64 = 20.0;

/// What is on the stair.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Load {
    /// On a square meter of the plan, in newtons.
    pub area: f64,
    /// On the middle of one tread, in newtons.
    pub step: f64,
}

impl Default for Load {
    fn default() -> Self {
        Self {
            area: 3_500.0,
            step: 2_000.0,
        }
    }
}

/// What a member is of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Made {
    /// Cast concrete.
    Concrete,
    /// Steel S235.
    Steel,
    /// Timber C24.
    Timber,
}

impl Made {
    /// The strength in bending and in shear and the elastic modulus, in Pa.
    const fn strength(self) -> (f64, f64, f64) {
        match self {
            Self::Steel => (235.0e6, 135.7e6, 210.0e9),
            // 24 and 4 MPa (cracked: 0.67 of it) with kmod 0.8 and the factor 1.3.
            Self::Concrete | Self::Timber => (14.8e6, 1.65e6, 11.0e9),
        }
    }
}

/// What a use is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum What {
    /// The bars at the underside of a slab.
    Bars,
    /// The depth of a slab for its span.
    Depth,
    /// The bending of a beam or cheek.
    Beam,
    /// The shear of a beam or cheek.
    Shear,
    /// How far a beam or cheek bends.
    Sag,
    /// The bending of a tread.
    Tread,
    /// How far a tread bends.
    TreadSag,
}

/// How much of a member is used.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Use {
    /// The run, from the bottom up.
    pub run: usize,
    /// What.
    pub what: What,
    /// The part of what it can take; more than one is too much.
    pub part: f64,
}

/// What the check of a stair comes to.
#[derive(Debug, Clone, PartialEq)]
pub struct Checked {
    /// What the members are of.
    pub made: Made,
    /// The span of every run in plan, in meters.
    pub spans: Vec<f64>,
    /// What is used, run by run.
    pub uses: Vec<Use>,
    /// The bars at the underside of a cast stair for the longest moment.
    pub slab: Option<Slab>,
}

impl Checked {
    /// Whether everything carries.
    #[must_use]
    pub fn holds(&self) -> bool {
        !self.uses.is_empty() && self.uses.iter().all(|u| u.part <= 1.0)
    }
}

/// The span of `run`, the run `k`: to the middle of the landings at its ends.
fn span(l: &Layout, k: usize, run: &Run) -> f64 {
    let half = l.stair.width / 2.0;
    // A turning run hangs in the winders beside it as in a landing.
    let ends = usize::from(k > 0) + usize::from(k + 1 < l.runs.len());
    #[allow(clippy::cast_precision_loss, reason = "two at most")]
    let more = ends as f64 * half;
    run.length + more
}

/// The moment of a cast run for a meter of its width, in Nm.
pub(crate) fn slab_moment(l: &Layout, k: usize, run: &Run, load: &Load) -> f64 {
    let slant = l.stair.tread.hypot(l.riser) / l.stair.tread;
    let own = CONCRETE * (l.stair.waist * slant + l.riser / 2.0);
    (DEAD * own + LIVE * load.area) * span(l, k, run).powi(2) / 8.0
}

/// Checks the stair `object`; `None` when it has no runs or no layout.
#[must_use]
pub fn check(snapshot: &Snapshot, object: &Object, load: &Load) -> Option<Checked> {
    let l = Placed::of(snapshot, object)?.layout.ok()?;
    if l.runs.is_empty() {
        return None;
    }
    let spans = || {
        let each = l.runs.iter().enumerate();
        each.map(|(k, r)| span(&l, k, r)).collect::<Vec<_>>()
    };
    if !l.stair.build.framed() {
        let moments = l.runs.iter().enumerate();
        let moments = moments.map(|(k, r)| slab_moment(&l, k, r, load)).collect();
        return Some(cast(snapshot, object, &l, moments, spans()));
    }
    let name = element_material(snapshot, STAIR, object);
    let library = Library::of(snapshot);
    let made = |name: &str| {
        let own = library.get(name).cloned();
        let material = own.unwrap_or_else(|| Material::guess(name));
        let (made, usual) = if material.class == Class::Metal {
            (Made::Steel, 7850.0)
        } else {
            (Made::Timber, 500.0)
        };
        let density = Some(material.density).filter(|d| *d > 0.0);
        Of {
            made,
            weight: GRAVITY * density.unwrap_or(usual),
        }
    };
    let of = [made(&name), made(Build::treads_of(&object.values, &name))];
    let mut uses = Vec::new();
    for (k, run) in l.runs.iter().enumerate() {
        framed(&l, (k, run), of, load, &mut uses);
    }
    Some(Checked {
        made: of[0].made,
        spans: spans(),
        uses,
        slab: None,
    })
}

fn cast(
    snapshot: &Snapshot,
    object: &Object,
    l: &Layout,
    moments: Vec<f64>,
    spans: Vec<f64>,
) -> Checked {
    let mut worst: Option<Slab> = None;
    let mut uses = Vec::new();
    for (k, (moment, span)) in moments.into_iter().zip(&spans).enumerate() {
        let slab = rebar_check::stair_slab(snapshot, object, l.stair.waist, moment);
        let asked = slab.needed.max(slab.least);
        let bars = if slab.small {
            f64::INFINITY
        } else if slab.given > 0.0 {
            asked / slab.given
        } else {
            f64::INFINITY
        };
        uses.push(Use {
            run: k,
            what: What::Bars,
            part: bars,
        });
        uses.push(Use {
            run: k,
            what: What::Depth,
            part: span / (SLAB_SPAN * slab.depth.max(0.01)),
        });
        if worst.as_ref().is_none_or(|w| slab.needed > w.needed) {
            worst = Some(slab);
        }
    }
    Checked {
        made: Made::Concrete,
        spans,
        uses,
        slab: worst,
    }
}

/// What beams or treads are of, and the weight of a cubic meter of it in newtons.
#[derive(Clone, Copy)]
struct Of {
    made: Made,
    weight: f64,
}

/// The run `run` of beams and of treads as `of` says.
fn framed(l: &Layout, (k, run): (usize, &Run), of: [Of; 2], load: &Load, uses: &mut Vec<Use>) {
    let (b, s) = (&l.stair.build, &l.stair);
    let (bending, shear, modulus) = of[0].made.strength();
    let parts = l.run_parts(run);
    let beams: f64 = if b.carriage == Carriage::MiddleBeam {
        1.0
    } else {
        2.0
    };
    let wide = b.beam_width.min(s.width * 0.4);
    let length = span(l, k, run);
    let weight = |p: &Part| {
        let board = matches!(p.role, Role::Tread | Role::Riser);
        p.volume() * of[usize::from(board)].weight
    };
    let own = parts.iter().map(weight).sum::<f64>() / run.length.max(s.tread);
    let (own, live) = (own / beams, load.area * s.width / beams);
    let q = DEAD * own + LIVE * live;
    let (deep, slant) = (b.beam_depth, s.tread.hypot(l.riser) / s.tread);
    let mut put = |what, part| uses.push(Use { run: k, what, part });
    put(
        What::Beam,
        q * length.powi(2) / 8.0 / (wide * deep * deep / 6.0) / bending,
    );
    put(What::Shear, 1.5 * q * length / 2.0 / (wide * deep) / shear);
    let inertia = wide * deep.powi(3) / 12.0;
    let sag = 5.0 * (own + live) * length.powi(4) * slant / (384.0 * modulus * inertia);
    put(What::Sag, sag / (length * BEND));
    if !parts.iter().any(|p| p.role == Role::Tread) {
        return;
    }
    let (bending, _, modulus) = of[1].made.strength();
    let plate = l.plate();
    // The middle of a tread between its beams, or its end beside the one in the middle.
    let (free, moment, bent) = if b.carriage == Carriage::MiddleBeam {
        let free = (s.width - wide) / 2.0;
        (
            free,
            LIVE * load.step * free,
            load.step * free.powi(3) / 3.0,
        )
    } else {
        let free = s.width - 2.0 * wide;
        (
            free,
            LIVE * load.step * free / 4.0,
            load.step * free.powi(3) / 48.0,
        )
    };
    put(
        What::Tread,
        moment / (s.tread * plate * plate / 6.0) / bending,
    );
    let inertia = s.tread * plate.powi(3) / 12.0;
    let most = free.max(0.05) * BEND * if beams > 1.0 { 1.0 } else { 2.0 };
    put(What::TreadSag, bent / (modulus * inertia) / most);
}

/// The bars of the smallest weight, a diameter and a spacing in meters, whose steel for a meter is
/// at least `area`.
#[must_use]
pub fn bars_for(area: f64) -> Option<(f64, f64)> {
    let of = |d: f64, s: f64| std::f64::consts::PI * d * d / 4.0 / s;
    [0.008, 0.01, 0.012, 0.014, 0.016, 0.02]
        .into_iter()
        .flat_map(|d| [0.2, 0.15, 0.125, 0.1].map(|s| (d, s)))
        .filter(|(d, s)| of(*d, *s) >= area)
        .min_by(|a, b| of(a.0, a.1).total_cmp(&of(b.0, b.1)))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "test code")]
mod tests {
    use super::*;
    use crate::stair::{Shape, Stair, Turn};

    #[test]
    fn a_timber_run_is_used_as_far_as_a_hand_calculation_says() {
        let stair = Stair {
            shape: Shape::Straight,
            turn: Turn::Left,
            start: [0.0, 0.0],
            direction: 0.0,
            width: 1.0,
            tread: 0.28,
            max_riser: 0.18,
            waist: 0.15,
            railings: [true, true],
            top_level: None,
            radius: 0.1,
            build: Build {
                open: true,
                ..Build::usual(Carriage::Cheeks)
            },
        };
        let l = Layout::new(&stair, 3.0).unwrap();
        let mut uses = Vec::new();
        let run = l.runs[0];
        let load = Load::default();
        let of = Of {
            made: Made::Timber,
            weight: 500.0 * GRAVITY,
        };
        framed(&l, (0, &run), [of; 2], &load, &mut uses);
        let part = |w| uses.iter().find(|u| u.what == w).map_or(0.0, |u| u.part);
        // Cheeks of 5 x 28 cm over 4.48 m: about 2.85 kN/m each, 7.2 kNm on 653 cm3 of 14.8 MPa.
        assert!((part(What::Beam) - 0.745).abs() < 0.03, "{uses:?}");
        // 2 kN in the middle of 90 cm: 0.675 kNm on 74.7 cm3.
        assert!((part(What::Tread) - 0.611).abs() < 0.01, "{uses:?}");
        assert!(uses.iter().all(|u| u.part > 0.0));
        assert_eq!(bars_for(5.0e-4), Some((0.008, 0.1)));
        assert_eq!(bars_for(1.0), None);
    }
}
