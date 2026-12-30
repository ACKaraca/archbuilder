//! Vehicles on their way: the ground a car or a truck sweeps along a drawn line, what stands in
//! it, and ramps they climb without touching the ground.
//!
//! The middle of the front axle follows the line, whose corners are rounded to the tightest turn
//! the vehicle makes; the rear axle is drawn along behind it, as on a stiff rod.
//!
//! In reverse the middle of the rear axle follows the line, and the front swings out.
//!
//! shortcut: a vehicle is one body; add an articulated body when loading bays for trailers are
//! designed.

use arc_base::ObjectId;
use arc_doc::Snapshot;

use crate::ramp::Layout;

type P = [f64; 2];

/// The step along the way, in meters.
const STEP: f64 = 0.1;
/// The longest way, in meters.
const MAX_WAY: f64 = 2_000.0;
/// How far the bumper is over the ground, as a part of what is free under the body.
const BUMPER: f64 = 1.4;

/// A vehicle; lengths in meters.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Vehicle {
    /// The width of its body.
    pub width: f64,
    /// The length of its body.
    pub length: f64,
    /// The body before the front axle.
    pub front: f64,
    /// The distance between the axles.
    pub wheelbase: f64,
    /// The radius the outer front wheel draws in the tightest turn.
    pub radius: f64,
    /// What is free under the body.
    pub clearance: f64,
    /// Its height.
    pub height: f64,
}

/// The kinds of vehicles with usual sizes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Kind {
    /// A large passenger car.
    #[default]
    Car,
    /// A van or a small bus.
    Van,
    /// A truck of two axles that collects refuse or delivers goods.
    Truck,
    /// A fire engine.
    FireEngine,
}

impl Kind {
    /// The usual sizes of the kind.
    #[must_use]
    pub fn vehicle(self) -> Vehicle {
        let (width, length, front, wheelbase, radius, clearance, height) = match self {
            Self::Car => (1.9, 4.9, 0.95, 2.9, 5.9, 0.14, 1.6),
            Self::Van => (2.1, 6.0, 1.0, 3.7, 7.0, 0.16, 2.7),
            Self::Truck => (2.5, 9.0, 1.4, 4.9, 9.4, 0.25, 3.6),
            Self::FireEngine => (2.5, 9.0, 1.6, 4.8, 9.2, 0.25, 3.4),
        };
        Vehicle {
            width,
            length,
            front,
            wheelbase,
            radius,
            clearance,
            height,
        }
    }
}

impl Vehicle {
    /// Whether its sizes make a vehicle that turns.
    #[must_use]
    pub fn valid(&self) -> bool {
        let sound = |v: f64, low: f64, high: f64| (low..=high).contains(&v);
        sound(self.width, 0.5, 5.0)
            && sound(self.length, 1.0, 25.0)
            && sound(self.wheelbase, 0.5, 15.0)
            && sound(self.front, 0.0, 5.0)
            && self.front + self.wheelbase <= self.length
            && sound(self.clearance, 0.02, 1.0)
            && sound(self.height, 0.5, 5.0)
            && sound(self.radius, 1.0, 50.0)
            && self.turn().is_some()
    }

    /// The radius of the middle of the front axle in the tightest turn.
    fn turn(&self) -> Option<f64> {
        let rear =
            (self.radius * self.radius - self.wheelbase * self.wheelbase).sqrt() - self.width / 2.0;
        (rear > 0.1).then(|| rear.hypot(self.wheelbase))
    }

    /// The sharpest crest it passes without touching the ground, as a change of the angle.
    #[must_use]
    pub fn crest(&self) -> f64 {
        2.0 * (2.0 * self.clearance / self.wheelbase).atan()
    }

    /// The sharpest dip its bumpers pass.
    #[must_use]
    pub fn dip(&self) -> f64 {
        let rear = self.length - self.front - self.wheelbase;
        let over = self.front.max(rear).max(0.1);
        (BUMPER * self.clearance / over).atan()
    }

    /// The corners of its body with the middle of the front axle at `at`: front left, front
    /// right, rear right, rear left.
    fn body(&self, at: P, heading: f64) -> [P; 4] {
        let (s, c) = heading.sin_cos();
        let half = self.width / 2.0;
        [
            (self.front, half),
            (self.front, -half),
            (self.front - self.length, -half),
            (self.front - self.length, half),
        ]
        .map(|(a, b)| [at[0] + a * c - b * s, at[1] + a * s + b * c])
    }
}

/// How a vehicle goes along its line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Gear {
    /// Forward from end to end.
    #[default]
    Forward,
    /// In reverse from end to end, as out of a parking bay.
    Reverse,
    /// Forward past the bay and in reverse into it: it changes at the sharpest corner of the
    /// line, or at the last one when none turns back.
    BackIn,
}

/// The ground a vehicle sweeps.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Sweep {
    /// The lines its front corners, the sides at its rear axle and its rear corners draw.
    pub traces: Vec<Vec<P>>,
    /// Its body every few meters.
    pub bodies: Vec<[P; 4]>,
    /// The corners of the line that are too tight for it.
    pub tight: Vec<P>,
    /// The places where something stands in its way.
    pub hits: Vec<P>,
    /// The length of the way.
    pub length: f64,
    /// Where it changes from forward to reverse.
    pub change: Option<P>,
}

fn far(a: P, b: P) -> f64 {
    (b[0] - a[0]).hypot(b[1] - a[1])
}

/// `line` with its corners rounded to `radius`, as points `STEP` apart, and the corners that have
/// no room for it.
fn rounded(line: &[P], radius: f64) -> (Vec<P>, Vec<P>) {
    let (mut out, mut tight) = (vec![line[0]], Vec::new());
    let last = line.len() - 1;
    for k in 1..last {
        let (a, b, c) = (line[k - 1], line[k], line[k + 1]);
        let (ab, bc) = (far(a, b), far(b, c));
        let u = [(b[0] - a[0]) / ab, (b[1] - a[1]) / ab];
        let v = [(c[0] - b[0]) / bc, (c[1] - b[1]) / bc];
        let turn = (u[0] * v[1] - u[1] * v[0]).atan2(u[0] * v[0] + u[1] * v[1]);
        if turn.abs() < 1.0e-3 {
            continue;
        }
        // The next corner needs its half of the stretch between them.
        let before = if k == 1 { ab } else { ab / 2.0 };
        let after = if k + 1 == last { bc } else { bc / 2.0 };
        let slope = (turn.abs() / 2.0).tan().min(1.0e6);
        let room = before.min(after);
        let mut r = radius;
        if radius * slope > room + 1.0e-6 {
            r = room / slope;
            tight.push(b);
        }
        let start = [b[0] - u[0] * r * slope, b[1] - u[1] * r * slope];
        let side = turn.signum();
        let center = [start[0] - u[1] * r * side, start[1] + u[0] * r * side];
        let steps = (r * turn.abs() / STEP).ceil().max(2.0);
        let mut n = 0.0;
        while n <= steps {
            let (s, c) = (turn * n / steps).sin_cos();
            let d = [start[0] - center[0], start[1] - center[1]];
            out.push([
                center[0] + d[0] * c - d[1] * s,
                center[1] + d[0] * s + d[1] * c,
            ]);
            n += 1.0;
        }
    }
    out.push(line[last]);
    let mut even = vec![out[0]];
    for w in out.windows(2) {
        let long = far(w[0], w[1]);
        let steps = (long / STEP).ceil();
        let mut n = 1.0;
        while n <= steps {
            even.push([0, 1].map(|k| w[0][k] + (w[1][k] - w[0][k]) * n / steps));
            n += 1.0;
        }
    }
    (even, tight)
}

/// The points of `line` that keep it within 1 cm.
fn thinned(line: &[P]) -> Vec<P> {
    let mut keep = vec![false; line.len()];
    let mut open = vec![(0, line.len().saturating_sub(1))];
    while let Some((a, b)) = open.pop() {
        keep[a] = true;
        keep[b] = true;
        let off = |k: &usize| crate::pick::segment_distance(line[a], line[b], line[*k]);
        if let Some(k) = (a + 1..b).max_by(|p, q| off(p).total_cmp(&off(q)))
            && off(&k) > 0.01
        {
            open.extend([(a, k), (k, b)]);
        }
    }
    line.iter()
        .zip(keep)
        .filter_map(|(p, k)| k.then_some(*p))
        .collect()
}

/// The front axle and the heading of `vehicle` along the forward `way`, from the heading of its
/// first stretch.
fn drawn_along(way: &[P], vehicle: &Vehicle, first: f64) -> Vec<(P, f64)> {
    let mut rear = [
        way[0][0] - vehicle.wheelbase * first.cos(),
        way[0][1] - vehicle.wheelbase * first.sin(),
    ];
    way.iter()
        .map(|at| {
            let heading = (at[1] - rear[1]).atan2(at[0] - rear[0]);
            let (s, c) = heading.sin_cos();
            rear = [at[0] - vehicle.wheelbase * c, at[1] - vehicle.wheelbase * s];
            (*at, heading)
        })
        .collect()
}

/// The front axle and the heading of `vehicle` whose rear axle goes backward along `way`.
fn backed(way: &[P], vehicle: &Vehicle) -> Vec<(P, f64)> {
    let last = way.len() - 1;
    (0..=last)
        .map(|k| {
            let (a, b) = (way[k.saturating_sub(1)], way[(k + 1).min(last)]);
            let heading = (a[1] - b[1]).atan2(a[0] - b[0]);
            let (s, c) = heading.sin_cos();
            let at = way[k];
            (
                [at[0] + vehicle.wheelbase * c, at[1] + vehicle.wheelbase * s],
                heading,
            )
        })
        .collect()
}

/// The corner of `line` where a vehicle that backs in changes its gear.
fn change_of(line: &[P]) -> usize {
    let turn = |k: usize| {
        let (a, b, c) = (line[k - 1], line[k], line[k + 1]);
        let (u, v) = ([b[0] - a[0], b[1] - a[1]], [c[0] - b[0], c[1] - b[1]]);
        (u[0] * v[1] - u[1] * v[0])
            .atan2(u[0] * v[0] + u[1] * v[1])
            .abs()
    };
    let last = line.len() - 1;
    (1..last)
        .max_by(|a, b| turn(*a).total_cmp(&turn(*b)))
        .filter(|k| turn(*k) > 1.75)
        .unwrap_or(last - 1)
}

/// The places of the front axle and the headings, the corners that are too tight and the place of
/// the change of gear.
type Drive = (Vec<(P, f64)>, Vec<P>, Option<P>);

fn drive(line: &[P], vehicle: &Vehicle, gear: Gear) -> Option<Drive> {
    let front = vehicle.turn()?;
    let rear = (front * front - vehicle.wheelbase * vehicle.wheelbase).sqrt();
    let forward = |line: &[P]| {
        let (way, tight) = rounded(line, front);
        let first = (line[1][1] - line[0][1]).atan2(line[1][0] - line[0][0]);
        (drawn_along(&way, vehicle, first), tight)
    };
    match gear {
        Gear::Forward => {
            let (poses, tight) = forward(line);
            Some((poses, tight, None))
        }
        Gear::Reverse => {
            let (way, tight) = rounded(line, rear);
            Some((backed(&way, vehicle), tight, None))
        }
        Gear::BackIn if line.len() < 3 => None,
        Gear::BackIn => {
            let k = change_of(line);
            let (mut poses, mut tight) = forward(&line[..=k]);
            let (at, heading) = *poses.last()?;
            let (s, c) = heading.sin_cos();
            let axle = [at[0] - vehicle.wheelbase * c, at[1] - vehicle.wheelbase * s];
            // It first goes straight back: to the place beside the bay when the line has none.
            let next = line[k + 1];
            let back = (next[0] - axle[0]) * c + (next[1] - axle[1]) * s;
            let beside = [axle[0] + back * c, axle[1] + back * s];
            let mut way = vec![axle];
            if back > -1.0e-3 {
                tight.push(line[k]);
            } else if far(beside, next) > 0.05 {
                way.push(beside);
            }
            way.extend(&line[k + 1..]);
            let (way, too) = rounded(&way, rear);
            tight.extend(too);
            poses.extend(backed(&way, vehicle));
            Some((poses, tight, Some(line[k])))
        }
    }
}

/// The ground `vehicle` sweeps along `line` in `gear`; `None` for a line or a vehicle that is
/// none. `apart` is the distance of a point from what stands there, and `margin` what stays free.
#[must_use]
pub fn sweep(
    line: &[P],
    vehicle: &Vehicle,
    gear: Gear,
    margin: f64,
    apart: impl Fn(P) -> f64,
) -> Option<Sweep> {
    let mut line = line.to_vec();
    line.dedup_by(|a, b| far(*a, *b) < 1.0e-3);
    let whole: f64 = line.windows(2).map(|w| far(w[0], w[1])).sum();
    if !vehicle.valid() || line.len() < 2 || !whole.is_finite() || whole > MAX_WAY {
        return None;
    }
    let (poses, tight, change) = drive(&line, vehicle, gear)?;
    let mut out = Sweep {
        traces: vec![Vec::new(); 6],
        tight,
        length: poses.windows(2).map(|w| far(w[0].0, w[1].0)).sum(),
        change,
        ..Sweep::default()
    };
    let (mut run, mut shown) = (0.0, f64::MIN);
    for (k, (at, heading)) in poses.iter().enumerate() {
        run += k.checked_sub(1).map_or(0.0, |p| far(poses[p].0, *at));
        let (s, c) = heading.sin_cos();
        let rear = [at[0] - vehicle.wheelbase * c, at[1] - vehicle.wheelbase * s];
        let body = vehicle.body(*at, *heading);
        let half = vehicle.width / 2.0;
        let sides = [half, -half].map(|b| [rear[0] - b * s, rear[1] + b * c]);
        let points = [body[0], body[1], sides[0], sides[1], body[3], body[2]];
        for (trace, p) in out.traces.iter_mut().zip(points) {
            trace.push(p);
        }
        if run - shown >= vehicle.length || k + 1 == poses.len() {
            out.bodies.push(body);
            shown = run;
        }
        if k % 2 == 0
            && let Some(p) = hit(&body, margin, &apart)
            && out.hits.last().is_none_or(|q| far(*q, p) > 0.5)
        {
            out.hits.push(p);
        }
    }
    for trace in &mut out.traces {
        *trace = thinned(trace);
    }
    Some(out)
}

/// The point of the edge or the middle of `body` that is nearest to what stands there, when that
/// is less than `margin`.
fn hit(body: &[P; 4], margin: f64, apart: &impl Fn(P) -> f64) -> Option<P> {
    let between = |a: P, b: P, t: f64| [0, 1].map(|k| a[k] + (b[k] - a[k]) * t);
    let front = between(body[0], body[1], 0.5);
    let rear = between(body[3], body[2], 0.5);
    let rings = [
        (body[0], body[1]),
        (body[1], body[2]),
        (body[2], body[3]),
        (body[3], body[0]),
        (front, rear),
    ];
    let mut worst: Option<(f64, P)> = None;
    for (a, b) in rings {
        let steps = (far(a, b) / 0.2).ceil().max(1.0);
        let mut n = 0.0;
        while n < steps {
            let p = between(a, b, n / steps);
            let d = apart(p);
            if d < margin.max(1.0e-6) && worst.is_none_or(|(w, _)| d < w) {
                worst = Some((d, p));
            }
            n += 1.0;
        }
    }
    worst.map(|(_, p)| p)
}

/// The ground `vehicle` sweeps along `line` on `storey`, with the walls, columns, stairs and
/// furniture in its way.
#[must_use]
pub fn on_storey(
    snapshot: &Snapshot,
    storey: ObjectId,
    line: &[P],
    (vehicle, gear): (&Vehicle, Gear),
    margin: f64,
) -> Option<Sweep> {
    let there = crate::travel::Standing::of(snapshot, storey);
    sweep(line, vehicle, gear, margin, |p| there.distance(p))
}

/// How a ramp is divided so that a vehicle does not touch the ground at its ends.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Division {
    /// The length of the gentle stretch at each end, at half the slope.
    pub end: f64,
    /// The length of the stretch between them.
    pub main: f64,
}

/// The division of a ramp that rises `rise` at `slope` with ends of `end` meters; shorter ends
/// for a ramp too low for them.
#[must_use]
pub fn divide(rise: f64, slope: f64, end: f64) -> Option<Division> {
    let sound = [rise, slope, end].iter().all(|v| v.is_finite() && *v > 0.0);
    sound.then(|| {
        let whole = rise / slope;
        let end = end.min(whole / 2.0);
        Division {
            end,
            main: whole - end,
        }
    })
}

/// What a vehicle finds on a ramp.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Climb {
    /// The steepest slope.
    pub slope: f64,
    /// The sharpest crest, as a change of the angle.
    pub crest: f64,
    /// The sharpest dip.
    pub dip: f64,
    /// The width of the ramp.
    pub width: f64,
}

/// What a vehicle finds on the ramp `layout`.
#[must_use]
pub fn climb(layout: &Layout) -> Climb {
    let ramp = &layout.ramp;
    let mut slopes = vec![0.0];
    let landings = std::iter::once(ramp.landing_end).chain(ramp.runs.iter().map(|r| r.landing));
    for (slope, landing) in layout.slopes().iter().zip(landings) {
        slopes.push(*slope);
        if landing > 1.0e-6 {
            slopes.push(0.0);
        }
    }
    slopes.push(0.0);
    let changes = slopes.windows(2).map(|w| w[1].atan() - w[0].atan());
    let (mut crest, mut dip) = (0.0_f64, 0.0_f64);
    for change in changes {
        crest = crest.max(-change);
        dip = dip.max(change);
    }
    Climb {
        slope: layout.slope(),
        crest,
        dip,
        width: ramp.width,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "test code")]
mod tests {
    use super::*;

    #[test]
    fn the_rear_cuts_the_corner_and_a_wall_there_is_hit() {
        let car = Kind::Car.vehicle();
        let line = [[0.0, 0.0], [20.0, 0.0], [20.0, 20.0]];
        let free = sweep(&line, &car, Gear::Forward, 0.0, |_| 10.0).unwrap();
        assert!(free.tight.is_empty() && free.hits.is_empty());
        // On the straight before the turn the body is as wide as the car.
        let front = &free.traces[0];
        assert!((front[0][1] - 0.95).abs() < 1e-6);
        // At the end it has nearly straightened behind the front axle.
        let last = free.bodies.last().unwrap();
        assert!((last[0][1] - 20.95).abs() < 0.05, "{last:?}");
        // The inner side at the rear axle runs nearer to the corner than the front wheel's way.
        let corner = [13.0, 7.0];
        let near = |t: &[P]| t.iter().map(|p| far(*p, corner)).fold(f64::MAX, f64::min);
        assert!(near(&free.traces[2]) < near(&free.traces[0]));
        // A post on the inner side.
        let post = [18.0, 2.5];
        let met = sweep(&line, &car, Gear::Forward, 0.1, |p| far(p, post)).unwrap();
        assert!(!met.hits.is_empty());
        // The outer front corner stays within the way of the wheel and the bumper.
        let outer = &free.traces[1];
        let wide = outer.iter().map(|p| p[0]).fold(f64::MIN, f64::max);
        assert!((20.9..22.5).contains(&wide), "{wide}");
    }

    #[test]
    fn a_car_backs_into_a_bay_beside_its_way() {
        let car = Kind::Car.vehicle();
        // Along the aisle, past a bay 2.5 m wide around x = 10, and back into it.
        let line = [[0.0, 0.0], [20.0, 0.0], [10.0, -10.0]];
        let walls = |p: P| {
            // The bay reaches from y = -5 down between two cars.
            if p[1] < -5.0 {
                1.25 - (p[0] - 10.0).abs()
            } else {
                9.0
            }
        };
        let back = sweep(&line, &car, Gear::BackIn, 0.05, walls).unwrap();
        assert!(back.tight.is_empty(), "{:?}", back.tight);
        assert_eq!(back.change, Some([20.0, 0.0]));
        let last = back.bodies.last().unwrap();
        // It stands in the bay with its front to the aisle.
        assert!(last[0][1] > last[3][1] && (last[0][0] + last[1][0] - 20.0).abs() < 0.05);
        assert!(back.hits.is_empty(), "{:?}", back.hits);
        // Straight on in reverse it is as wide as it is.
        let out = sweep(&line[..2], &car, Gear::Reverse, 0.0, |_| 9.0).unwrap();
        assert!(out.traces.iter().flatten().all(|p| p[1].abs() < 0.951));
        assert!(out.bodies[0][0][0] < out.bodies[0][3][0], "it looks back");
        assert_eq!(sweep(&line[..2], &car, Gear::BackIn, 0.0, |_| 9.0), None);
    }

    #[test]
    fn a_corner_without_room_is_too_tight() {
        let truck = Kind::Truck.vehicle();
        let line = [[0.0, 0.0], [4.0, 0.0], [4.0, 4.0], [0.0, 4.0]];
        assert_eq!(
            sweep(&line, &truck, Gear::Forward, 0.0, |_| 9.0)
                .unwrap()
                .tight
                .len(),
            2
        );
        assert_eq!(sweep(&line[..1], &truck, Gear::Forward, 0.0, |_| 9.0), None);
        for kind in [Kind::Car, Kind::Van, Kind::Truck, Kind::FireEngine] {
            assert!(kind.vehicle().valid(), "{kind:?}");
        }
    }

    #[test]
    fn gentle_ends_keep_a_car_off_the_ground() {
        let car = Kind::Car.vehicle();
        // A slope of 20 % right at a level floor scrapes, two steps of 10 % do not.
        assert!(0.2_f64.atan() > car.crest());
        assert!(0.1_f64.atan() < car.crest() && 0.1_f64.atan() < car.dip());
        let d = divide(3.0, 0.2, 4.0).unwrap();
        assert!((d.end * 0.1 * 2.0 + d.main * 0.2 - 3.0).abs() < 1e-9);
        let low = divide(0.5, 0.2, 4.0).unwrap();
        assert!((low.end * 0.1 * 2.0 + low.main * 0.2 - 0.5).abs() < 1e-9 && low.main > 0.0);
    }
}
