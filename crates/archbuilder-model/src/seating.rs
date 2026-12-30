//! Rows of seats that rise so that everyone sees over the heads in front: the auditorium and the
//! stand. From the point to be seen, the depth of a row and how far a line of sight passes over
//! the eyes in front follow the height of every row (EN 13200-1), the aisles with their steps, the
//! seats and the places for wheelchairs. Lengths are meters; `u` runs along the front row, `v`
//! away from the stage.

/// The height of the eyes of a seated person above the floor of the row.
const EYE: f64 = 1.2;
/// The highest step of an aisle.
const STEP: f64 = 0.19;
/// The width a wheelchair takes.
const WHEELCHAIR: f64 = 0.9;
/// The steepest rake, in degrees.
const STEEP: f64 = 35.0;
/// The people that pass a meter of a stepped way in a minute.
const FLOW: f64 = 66.0;
/// The people that pass a meter of a level way in a minute.
const LEVEL_FLOW: f64 = 82.0;
/// The free height of a tunnel.
const HEADROOM: f64 = 2.2;
/// The thickness of the walls of a tunnel, and the least of what lies over it.
const WALL: f64 = 0.1;
const OVER: f64 = 0.15;
/// The height of a guard at the sides and the back, and in front of the first row, where people
/// look over it.
const GUARD: f64 = 1.1;
const FRONT_GUARD: f64 = 0.8;
/// From this fall on the first row has a guard.
const FALL: f64 = 0.5;
/// The gap behind a seat.
pub const BEHIND: f64 = 0.02;
/// What is less than this is nothing.
const HAIR: f64 = 1.0e-6;

/// What the rows are for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// An auditorium: a theater, a cinema, a lecture hall.
    Hall,
    /// The stand of a sports ground.
    Stand,
}

impl Kind {
    /// The library family of its seats.
    #[must_use]
    pub const fn family(self) -> &'static str {
        match self {
            Self::Hall => "theater_seat",
            Self::Stand => "stand_seat",
        }
    }

    /// The width and depth of a seat.
    #[must_use]
    pub const fn seat(self) -> [f64; 2] {
        match self {
            Self::Hall => [0.55, 0.7],
            Self::Stand => [0.48, 0.45],
        }
    }

    /// The depth of a seat while nobody sits on it.
    const fn folded(self) -> f64 {
        match self {
            Self::Hall => 0.5,
            Self::Stand => 0.4,
        }
    }

    /// The free depth people pass a row in.
    const fn passage(self) -> f64 {
        match self {
            Self::Hall => 0.4,
            Self::Stand => 0.35,
        }
    }
}

/// What is asked of the rows.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Wanted {
    /// What they are for.
    pub kind: Kind,
    /// The length of the front row.
    pub width: f64,
    /// The rows.
    pub rows: usize,
    /// The depth of a row.
    pub depth: f64,
    /// How far the point to be seen lies in front of the eyes of the first row.
    pub distance: f64,
    /// How high it lies above the level.
    pub focus: f64,
    /// How far a line of sight passes over the eyes in front.
    pub clearance: f64,
    /// How high the first row lies above the level.
    pub first: f64,
    /// The width of an aisle.
    pub aisle: f64,
    /// The most seats between two aisles.
    pub between: usize,
    /// Whether an aisle runs along both ends of the rows.
    pub ends: bool,
    /// The radius of the front row around the stage; 0 for straight rows.
    pub curve: f64,
    /// The exit tunnels through the rows, each at an aisle.
    pub tunnels: usize,
    /// The free width of a tunnel.
    pub tunnel: f64,
    /// The row a tunnel comes out at, counted from the front, which is 0; from 1 on.
    pub tunnel_row: usize,
}

impl Wanted {
    /// What is usual.
    #[must_use]
    pub const fn of(kind: Kind) -> Self {
        let hall = matches!(kind, Kind::Hall);
        Self {
            kind,
            width: 12.0,
            rows: 10,
            depth: if hall { 1.0 } else { 0.8 },
            distance: if hall { 5.0 } else { 8.0 },
            focus: if hall { 0.9 } else { 0.0 },
            clearance: if hall { 0.09 } else { 0.06 },
            first: if hall { 0.0 } else { 0.5 },
            aisle: 1.2,
            between: if hall { 14 } else { 20 },
            ends: hall,
            curve: 0.0,
            tunnels: 0,
            tunnel: 1.8,
            tunnel_row: 3,
        }
    }

    /// Whether the figures can be worked with.
    #[must_use]
    pub fn valid(&self) -> bool {
        let within = |v: f64, a: f64, b: f64| v.is_finite() && v >= a && v <= b;
        within(self.width, 1.0, 200.0)
            && (1..=80).contains(&self.rows)
            && within(self.depth, 0.6, 3.0)
            && within(self.distance, 0.5, 200.0)
            && within(self.focus, -20.0, 20.0)
            && within(self.clearance, 0.0, 0.5)
            && within(self.first, 0.0, 10.0)
            && within(self.aisle, 0.6, 5.0)
            && (2..=60).contains(&self.between)
            && self.tunnels <= 20
            && within(self.tunnel, 1.0, 6.0)
            && (self.tunnels == 0 || (1..self.rows).contains(&self.tunnel_row))
            && (self.curve == 0.0
                || within(
                    self.curve,
                    crate::bend::RADIUS_RANGE.0,
                    crate::bend::RADIUS_RANGE.1,
                ) && self.width <= std::f64::consts::PI * self.curve + HAIR)
    }

    /// How much longer the row `k` is than the front, where the fronts of its seats stand.
    fn longer(&self, k: usize) -> f64 {
        if self.curve <= 0.0 {
            return 1.0;
        }
        let front = self.depth * count_f64(k + 1) - BEHIND - self.kind.seat()[1];
        1.0 + front.max(0.0) / self.curve
    }
}

/// What a reader should know about the rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Finding {
    /// They rise more steeply than people climb safely.
    Steep,
    /// Too little depth is left to pass a row.
    Narrow,
    /// The front row is too short for an aisle and seats.
    NoSeats,
    /// Not every tunnel asked for has room at an aisle and enough rows over it.
    NoTunnel,
}

impl Finding {
    /// The name in command results.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Steep => "too_steep",
            Self::Narrow => "passage_narrow",
            Self::NoSeats => "no_seats",
            Self::NoTunnel => "no_tunnel",
        }
    }
}

/// An exit tunnel: a level way from an aisle through the rows to behind the last one, with stairs
/// at both sides of its opening for the people above.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tunnel {
    /// Its middle in `u`, that of an aisle.
    pub middle: f64,
    /// Half its width with the walls, in the measure of the front row.
    pub half: f64,
    /// The row its floor is level with.
    pub row: usize,
    /// The first row that passes over it.
    pub over: usize,
}

/// The rows worked out.
#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    /// The height of each row above the level.
    pub levels: Vec<f64>,
    /// How far the line of sight of each row but the first passes over the eyes in front.
    pub clearances: Vec<f64>,
    /// The aisles from `u` to `u`.
    pub aisles: Vec<[f64; 2]>,
    /// The seats between them, from `u` to `u`.
    pub blocks: Vec<[f64; 2]>,
    /// The middle of each seat: its row and its `u`.
    pub seats: Vec<(usize, f64)>,
    /// The middle in `u` of each place for a wheelchair, in the first row.
    pub wheelchairs: Vec<f64>,
    /// The exit tunnels.
    pub tunnels: Vec<Tunnel>,
    /// The steepest rake between two rows, in degrees.
    pub rake: f64,
    /// The free depth to pass a row.
    pub passage: f64,
    /// How long everyone takes to leave, in minutes: through the tunnels, or without any along the
    /// aisles toward one end.
    pub leaving: f64,
    /// What a reader should know.
    pub findings: Vec<Finding>,
}

/// The height of every row, each at least as high as the one in front, on whole centimeters.
fn levels(w: &Wanted) -> Vec<f64> {
    let mut out = vec![w.first];
    let (mut level, mut away) = (w.first, w.distance);
    for _ in 1..w.rows {
        let eye = level + EYE - w.focus;
        let next = (eye + w.clearance) * (away + w.depth) / away;
        let rise = ((next - eye).max(0.0) * 100.0 - HAIR).ceil() / 100.0;
        level += rise;
        away += w.depth;
        out.push(level);
    }
    out
}

/// The aisles and the blocks of seats between them, from `u` to `u`.
fn blocks(w: &Wanted) -> (Vec<[f64; 2]>, Vec<[f64; 2]>) {
    let [seat, _] = w.kind.seat();
    let count = |long: f64| (long / seat + HAIR).floor();
    #[allow(clippy::cast_precision_loss, reason = "a few seats")]
    let most = w.between as f64;
    // The aisles are as wide in the last row as in the first one.
    let far = w.longer(w.rows.saturating_sub(1));
    let last_row = |part: f64, aisles: f64| part * far + aisles * w.aisle * (far - 1.0);
    for blocks in 1_u32..=200 {
        let n = f64::from(blocks);
        // Without aisles at the ends the outer blocks have one aisle and half the seats.
        let (aisles, parts) = if w.ends { (n + 1.0, n) } else { (n, n) };
        let free = w.width - aisles * w.aisle;
        if free < seat {
            break;
        }
        let part = free / parts;
        if count(last_row(part, 1.0)) > most
            || (!w.ends && count(last_row(part / 2.0, 0.5)) > (most / 2.0).floor())
        {
            continue;
        }
        let (mut walk, mut sit) = (Vec::new(), Vec::new());
        let mut at = 0.0;
        if !w.ends {
            sit.push([0.0, part / 2.0]);
            at = part / 2.0;
        }
        for k in 0..blocks {
            walk.push([at, at + w.aisle]);
            at += w.aisle;
            let last = !w.ends && k + 1 == blocks;
            let long = if last { part / 2.0 } else { part };
            sit.push([at, at + long]);
            at += long;
        }
        if w.ends {
            walk.push([at, at + w.aisle]);
        }
        return (walk, sit);
    }
    (Vec::new(), Vec::new())
}

/// The tunnels, spread over the aisles that have room for one.
fn tunnels(w: &Wanted, levels: &[f64], aisles: &[[f64; 2]]) -> Vec<Tunnel> {
    let row = w.tunnel_row;
    let Some(floor) = levels.get(row).filter(|_| w.tunnels > 0) else {
        return Vec::new();
    };
    let base = floor + HEADROOM;
    let Some(over) = levels.iter().position(|l| *l >= base + OVER - HAIR) else {
        return Vec::new();
    };
    let long = w.longer(row);
    let half = (w.tunnel / 2.0 + WALL) / long;
    let reach = half + w.aisle / long;
    let fits: Vec<f64> = aisles
        .iter()
        .map(|[a, b]| f64::midpoint(*a, *b))
        .filter(|m| m - reach >= -HAIR && m + reach <= w.width + HAIR)
        .collect();
    let count = w.tunnels.min(fits.len());
    let mut out: Vec<Tunnel> = Vec::new();
    for n in 0..count {
        let Some(middle) = fits.get((2 * n + 1) * fits.len() / (2 * count)).copied() else {
            continue;
        };
        if out
            .last()
            .is_none_or(|t| middle - t.middle >= 2.0 * reach - HAIR)
        {
            out.push(Tunnel {
                middle,
                half,
                row,
                over,
            });
        }
    }
    out
}

/// Works the rows out.
#[must_use]
pub fn plan(w: &Wanted) -> Plan {
    let levels = levels(w);
    let eye = |k: usize| levels.get(k).map_or(0.0, |l| l + EYE - w.focus);
    let mut away = w.distance;
    let mut clearances = Vec::new();
    let mut rake: f64 = 0.0;
    for k in 1..levels.len() {
        let next = away + w.depth;
        clearances.push(eye(k) * away / next - eye(k - 1));
        rake = rake.max((eye(k) - eye(k - 1)).atan2(w.depth).to_degrees());
        away = next;
    }
    let (aisles, blocks) = blocks(w);
    let [seat, _] = w.kind.seat();
    let mut seats: Vec<(usize, f64)> = Vec::new();
    for k in 0..levels.len() {
        // In the measure of the front row a seat and half an aisle are smaller farther out.
        let long = w.longer(k);
        let (seat, more) = (seat / long, w.aisle / 2.0 * (1.0 - 1.0 / long));
        for [a, b] in &blocks {
            let a = a - if *a > HAIR { more } else { 0.0 };
            let b = b + if *b < w.width - HAIR { more } else { 0.0 };
            let count = ((b - a) / seat + HAIR).floor();
            let first = f64::midpoint(a, b) - count * seat / 2.0;
            #[allow(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "a few hundred seats"
            )]
            seats.extend(
                (0..count.max(0.0) as u32).map(|n| (k, first + seat * (f64::from(n) + 0.5))),
            );
        }
    }
    // One place in a hundred, two at least, side by side at the first aisle with room for them.
    let wanted = seats.len().div_ceil(100).max(2);
    let mut wheelchairs = Vec::new();
    for [a, b] in &blocks {
        let mut at = a + WHEELCHAIR / 2.0;
        while at + WHEELCHAIR / 2.0 <= b + HAIR && wheelchairs.len() < wanted {
            wheelchairs.push(at);
            at += WHEELCHAIR;
        }
    }
    let free = |u: f64| {
        let reach = (WHEELCHAIR + seat) / 2.0 - HAIR;
        wheelchairs.iter().all(|c| (c - u).abs() >= reach)
    };
    seats.retain(|(k, u)| *k > 0 || free(*u));
    // Beside an opening are the stairs of the people above, who cross behind it.
    let tunnels = tunnels(w, &levels, &aisles);
    seats.retain(|(k, u)| {
        tunnels.iter().all(|t| {
            !(t.row..=t.over).contains(k)
                || (u - t.middle).abs() >= t.half + (w.aisle + seat / 2.0) / w.longer(*k) - HAIR
        })
    });
    let passage = w.depth - w.kind.folded();
    let wide: f64 = aisles.iter().map(|[a, b]| b - a).sum();
    let people = count_f64(seats.len() + wheelchairs.len());
    let leaving = if !tunnels.is_empty() {
        // Into a tunnel come the aisle from below and the stairs from above.
        let each = (w.tunnel * LEVEL_FLOW).min(3.0 * w.aisle * FLOW);
        people / each / count_f64(tunnels.len())
    } else if wide > 0.0 {
        people / wide / FLOW
    } else {
        0.0
    };
    let mut findings = Vec::new();
    if rake > STEEP {
        findings.push(Finding::Steep);
    }
    if passage < w.kind.passage() - HAIR {
        findings.push(Finding::Narrow);
    }
    if seats.is_empty() {
        findings.push(Finding::NoSeats);
    }
    if tunnels.len() < w.tunnels {
        findings.push(Finding::NoTunnel);
    }
    Plan {
        levels,
        clearances,
        aisles,
        blocks,
        seats,
        wheelchairs,
        tunnels,
        rake,
        passage,
        leaving,
        findings,
    }
}

/// The outline `[v, z]` of the rows seen along them, with the steps of an aisle when `aisle` says
/// so; solid down to the level, or a slab of the thickness `slab` under the inner corners. Empty
/// when no row is raised.
#[must_use]
pub fn outline(levels: &[f64], depth: f64, slab: Option<f64>, aisle: bool) -> Vec<[f64; 2]> {
    // The treads from `v` to `v` with their height.
    let mut treads: Vec<[f64; 3]> = Vec::new();
    let mut below: Vec<[f64; 2]> = Vec::new();
    for (k, level) in levels.iter().enumerate() {
        let (from, to) = (depth * count_f64(k), depth * count_f64(k + 1));
        let rise = levels.get(k + 1).map_or(0.0, |next| next - level);
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a few steps"
        )]
        let parts = (rise / STEP - HAIR).ceil().max(1.0) as u32;
        let parts = if aisle { parts } else { 1 };
        let each = depth / f64::from(parts);
        for s in 0..parts {
            let (at, up) = (f64::from(s), rise * f64::from(s) / f64::from(parts));
            treads.push([from + each * at, from + each * (at + 1.0), level + up]);
        }
        below.push([to, slab.map_or(0.0, |s| (level - s).max(0.0))]);
    }
    // What lies on the level itself is its floor.
    treads.retain(|t| t[2] > HAIR);
    let Some([from, ..]) = treads.first().copied() else {
        return Vec::new();
    };
    let mut out: Vec<[f64; 2]> = Vec::new();
    for [a, b, z] in treads {
        // Rows of the same height are one tread.
        if out.last().is_some_and(|l| (l[1] - z).abs() < HAIR) {
            out.pop();
        } else {
            out.push([a, z]);
        }
        out.push([b, z]);
    }
    for (k, p) in below.iter().enumerate().rev() {
        let last = k + 1 == below.len();
        // Of the points on the level only the last one bends the line.
        let bends = p[1] > HAIR || last || below.get(k + 1).is_some_and(|n| n[1] > HAIR);
        if bends && p[0] > from + HAIR {
            out.push(*p);
        }
    }
    out.push([from, 0.0]);
    out
}

/// The bodies of the rows, each an outline `[v, z]` from `u` to `u`: with the steps of the aisles
/// when `stepped`, and with the openings, the walls and the roofs of the tunnels.
#[must_use]
pub fn bodies(
    w: &Wanted,
    plan: &Plan,
    slab: Option<f64>,
    stepped: bool,
) -> Vec<([f64; 2], Vec<[f64; 2]>)> {
    let spans: Vec<([f64; 2], bool)> = if stepped {
        let sit = plan.blocks.iter().map(|s| (*s, false));
        sit.chain(plan.aisles.iter().map(|s| (*s, true))).collect()
    } else {
        vec![([0.0, w.width], false)]
    };
    let mut out = Vec::new();
    for (span, aisle) in spans {
        let whole = outline(&plan.levels, w.depth, slab, aisle);
        let mut at = span[0];
        for t in &plan.tunnels {
            let a = (t.middle - t.half).max(at);
            let b = (t.middle + t.half).min(span[1]);
            if b - a <= HAIR {
                continue;
            }
            if a - at > HAIR {
                out.push(([at, a], whole.clone()));
            }
            for part in through(w, &plan.levels, t, slab, aisle) {
                out.push(([a, b], part));
            }
            at = b;
        }
        if span[1] - at > HAIR {
            out.push(([at, span[1]], whole));
        }
    }
    for t in &plan.tunnels {
        out.extend(tunnel_walls(w, &plan.levels, t));
    }
    out.retain(|b| !b.1.is_empty());
    out
}

/// What is left of the rows where a tunnel is: up to its floor, and over its headroom.
fn through(
    w: &Wanted,
    levels: &[f64],
    t: &Tunnel,
    slab: Option<f64>,
    aisle: bool,
) -> [Vec<[f64; 2]>; 2] {
    let floor = levels.get(t.row).copied().unwrap_or(0.0);
    let base = floor + HEADROOM;
    let flat: Vec<f64> = levels.iter().map(|l| l.min(floor)).collect();
    let above: Vec<f64> = levels.iter().skip(t.over).map(|l| l - base).collect();
    let mut roof = outline(&above, w.depth, slab, aisle);
    for p in &mut roof {
        *p = [p[0] + w.depth * count_f64(t.over), p[1] + base];
    }
    [outline(&flat, w.depth, slab, aisle), roof]
}

/// The walls at both sides of a tunnel, which are guards beside its opening, and the guard of the
/// row over it.
fn tunnel_walls(w: &Wanted, levels: &[f64], t: &Tunnel) -> [([f64; 2], Vec<[f64; 2]>); 3] {
    let floor = levels.get(t.row).copied().unwrap_or(0.0);
    let base = floor + HEADROOM;
    let at = |k: usize| w.depth * count_f64(k);
    let mut side = vec![[at(t.row + 1), floor]];
    for k in t.row + 1..t.over {
        let z = levels.get(k).copied().unwrap_or(0.0) + GUARD;
        side.extend([[at(k), z], [at(k + 1), z]]);
    }
    let back = at(levels.len());
    side.extend([[at(t.over), base], [back, base], [back, floor]]);
    let thick = WALL / w.longer(t.row);
    let (a, b) = (t.middle - t.half, t.middle + t.half);
    let (v, top) = (
        at(t.over),
        levels.get(t.over).copied().unwrap_or(0.0) + GUARD,
    );
    let front = vec![[v - WALL, base], [v, base], [v, top], [v - WALL, top]];
    [
        ([a, a + thick], side.clone()),
        ([b - thick, b], side),
        ([a + thick, b - thick], front),
    ]
}

/// A step that lies on the tread of a row.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tread {
    /// Its middle in `u`; it is as wide as an aisle.
    pub middle: f64,
    /// From `v` to `v`.
    pub v: [f64; 2],
    /// From `z` to `z`.
    pub z: [f64; 2],
}

/// The steps that lie on the rows: those beside the tunnels, and with `aisles` those of the aisles.
#[must_use]
pub fn treads(w: &Wanted, plan: &Plan, aisles: bool) -> Vec<Tread> {
    let steps = steps(&plan.levels, w.depth);
    let mut out = Vec::new();
    let opens = |t: &Tunnel, k: usize| (t.row..t.over).contains(&k);
    for [a, b] in plan.aisles.iter().filter(|_| aisles) {
        let middle = f64::midpoint(*a, *b);
        let here = |t: &&Tunnel| (t.middle - middle).abs() < HAIR;
        let tunnel = plan.tunnels.iter().find(here);
        for (k, v, z) in &steps {
            if !tunnel.is_some_and(|t| opens(t, *k)) {
                out.push(Tread {
                    middle,
                    v: *v,
                    z: *z,
                });
            }
        }
    }
    for t in &plan.tunnels {
        for side in [-1.0, 1.0] {
            for (k, v, z) in steps.iter().filter(|s| opens(t, s.0)) {
                out.push(Tread {
                    middle: t.middle + side * (t.half + w.aisle / 2.0 / w.longer(*k)),
                    v: *v,
                    z: *z,
                });
            }
        }
    }
    out
}

/// The steps an aisle has on the treads of the rows, each its row, `[v, v]` and `[z, z]`.
fn steps(levels: &[f64], depth: f64) -> Vec<(usize, [f64; 2], [f64; 2])> {
    let mut out = Vec::new();
    for (k, pair) in levels.windows(2).enumerate() {
        let rise = pair[1] - pair[0];
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a few steps"
        )]
        let parts = (rise / STEP - HAIR).ceil().max(1.0) as u32;
        let from = depth * count_f64(k);
        for s in 1..parts {
            let part = f64::from(s) / f64::from(parts);
            out.push((
                k,
                [from + depth * part, from + depth],
                // Each lies on the one before.
                [
                    pair[0] + rise * f64::from(s - 1) / f64::from(parts),
                    pair[0] + rise * part,
                ],
            ));
        }
    }
    out
}

/// The guards of the rows, each an outline `[v, z]` from `u` to `u`: a panel and a rail on it at
/// both ends, behind the last row and, when the first row is raised, in front of it.
#[must_use]
pub fn guards(w: &Wanted, levels: &[f64]) -> Vec<([f64; 2], Vec<[f64; 2]>)> {
    let Some((first, last)) = levels.first().zip(levels.last()) else {
        return Vec::new();
    };
    // A band over the rows from `low` to `high` above each.
    let band = |low: f64, high: f64| -> Vec<[f64; 2]> {
        // The upper edge climbs a little earlier, or the rail would have no thickness there.
        let edge = |by: f64, before: f64| {
            let mut line: Vec<[f64; 2]> = Vec::new();
            for (k, level) in levels.iter().enumerate() {
                let z = level + by;
                if line.last().is_some_and(|l| (l[1] - z).abs() < HAIR) {
                    line.pop();
                } else {
                    let early = if k == 0 { 0.0 } else { before };
                    line.push([w.depth * count_f64(k) - early, z]);
                }
                let early = if k + 1 == levels.len() { 0.0 } else { before };
                line.push([w.depth * count_f64(k + 1) - early, z]);
            }
            line
        };
        let (mut out, top) = (edge(low, 0.0), edge(high, 0.05));
        out.extend(top.into_iter().rev());
        out
    };
    let level =
        |v: [f64; 2], z: [f64; 2]| vec![[v[0], z[0]], [v[1], z[0]], [v[1], z[1]], [v[0], z[1]]];
    // The panel stands in the middle under a rail of five centimeters.
    let mut out = Vec::new();
    for u in [-0.05, w.width] {
        out.push(([u + 0.015, u + 0.035], band(-0.1, GUARD - 0.05)));
        out.push(([u, u + 0.05], band(GUARD - 0.05, GUARD)));
    }
    let back = w.depth * count_f64(levels.len());
    let mut across = vec![(back, *last, GUARD)];
    if *first >= FALL {
        across.push((-0.05, *first, FRONT_GUARD));
    }
    for (v, z, high) in across {
        let (whole, top) = ([0.0, w.width], z + high);
        out.push((whole, level([v + 0.015, v + 0.035], [z - 0.1, top - 0.05])));
        out.push((whole, level([v, v + 0.05], [top - 0.05, top])));
    }
    out
}

fn count_f64(n: usize) -> f64 {
    f64::from(u32::try_from(n).unwrap_or(u32::MAX))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(p: &[[f64; 2]]) -> f64 {
        let next = p.iter().cycle().skip(1);
        let twice: f64 = p
            .iter()
            .zip(next)
            .map(|(a, b)| a[0] * b[1] - b[0] * a[1])
            .sum();
        (twice / 2.0).abs()
    }

    #[test]
    fn everyone_sees_over_the_row_in_front() {
        for kind in [Kind::Hall, Kind::Stand] {
            let w = Wanted::of(kind);
            let p = plan(&w);
            assert_eq!(p.levels.len(), w.rows);
            for c in &p.clearances {
                assert!(
                    *c >= w.clearance - 1.0e-9 && *c < w.clearance + 0.012,
                    "{c}"
                );
            }
            // Each row rises at least as much as the one before, but for the rounding.
            let rises: Vec<f64> = p.levels.windows(2).map(|l| l[1] - l[0]).collect();
            assert!(rises.windows(2).all(|r| r[1] >= r[0] - 0.0101), "{rises:?}");
        }
    }

    #[test]
    fn seats_stand_clear_of_aisles_and_wheelchairs() {
        for ends in [true, false] {
            let w = Wanted {
                ends,
                width: 24.0,
                ..Wanted::of(Kind::Hall)
            };
            let p = plan(&w);
            let half = w.kind.seat()[0] / 2.0 - 1.0e-6;
            assert_eq!(p.wheelchairs.len(), p.seats.len().div_ceil(100).max(2));
            for (row, u) in &p.seats {
                assert!(*u >= half && *u <= w.width - half);
                assert!(
                    p.aisles
                        .iter()
                        .all(|a| u + half <= a[0] || u - half >= a[1])
                );
                assert!(*row > 0 || p.wheelchairs.iter().all(|c| (c - u).abs() > 0.45 + half));
            }
            // The longest run between two aisles.
            let back = p.seats.iter().filter(|s| s.0 == 1).count();
            assert!(back <= w.between * p.aisles.len());
            assert!(p.aisles.len() >= 2 && p.findings.is_empty());
        }
        let short = Wanted {
            width: 1.5,
            ..Wanted::of(Kind::Hall)
        };
        assert!(plan(&short).findings.contains(&Finding::NoSeats));
    }

    #[test]
    fn curved_rows_hold_more_seats_farther_out() {
        let w = Wanted {
            curve: 10.0,
            width: 24.0,
            rows: 12,
            ..Wanted::of(Kind::Hall)
        };
        assert!(w.valid());
        let p = plan(&w);
        let row = |k: usize| p.seats.iter().filter(|s| s.0 == k).count();
        assert!(row(11) > row(1) + 10, "{} {}", row(1), row(11));
        assert!(row(11) <= w.between * p.blocks.len());
        // No seat stands in an aisle or in its neighbor.
        let half = w.kind.seat()[0] / 2.0 - 1.0e-6;
        for (k, u) in &p.seats {
            let long = w.longer(*k);
            assert!(p.aisles.iter().all(|a| {
                let away = (f64::midpoint(a[0], a[1]) - u).abs() * long;
                away >= half + w.aisle / 2.0
            }));
        }
        let steps = steps(&p.levels, w.depth);
        assert!(steps.iter().all(|(_, _, z)| z[1] - z[0] <= STEP + HAIR));
        assert!(!Wanted { curve: 7.0, ..w }.valid());
    }

    #[test]
    fn tunnels_open_at_aisles_and_seats_keep_clear() {
        for curve in [0.0, 40.0] {
            let w = Wanted {
                rows: 20,
                width: 60.0,
                tunnels: 2,
                tunnel_row: 5,
                curve,
                ..Wanted::of(Kind::Stand)
            };
            let p = plan(&w);
            assert!(p.findings.is_empty(), "{:?}", p.findings);
            assert_eq!(p.tunnels.len(), 2);
            let t = p.tunnels[0];
            assert!(p.levels[t.over] - p.levels[t.row] >= HEADROOM + OVER - HAIR);
            assert!(
                p.aisles
                    .iter()
                    .any(|a| (f64::midpoint(a[0], a[1]) - t.middle).abs() < HAIR)
            );
            // People walk beside the opening and behind it, and sit there in the other rows.
            let near = |k: usize| {
                let of = p.seats.iter().filter(|s| s.0 == k);
                of.map(|s| (s.1 - t.middle).abs() * w.longer(k))
                    .fold(f64::MAX, f64::min)
            };
            let half = w.kind.seat()[0] / 2.0;
            assert!(
                near(t.row) >= 1.0 + w.aisle + half - 1.0e-6,
                "{}",
                near(t.row)
            );
            assert!(near(t.over) >= 1.0 + w.aisle + half - 1.0e-6);
            assert!(near(t.over + 1) < 1.5 && near(t.row - 1) < 1.5);
            // Fewer seats than without, and the exits take 2 x 1.8 m x 82 people a minute.
            let bare = plan(&Wanted { tunnels: 0, ..w });
            assert!(p.seats.len() < bare.seats.len());
            let people = count_f64(p.seats.len() + p.wheelchairs.len());
            assert!((p.leaving - people / (2.0 * 1.8 * 82.0)).abs() < 1.0e-9);
            // The bodies are the whole stand but for what the tunnels take.
            let volume = |of: &Wanted, p: &Plan| -> f64 {
                let all = bodies(of, p, None, true);
                all.iter().map(|(s, o)| (s[1] - s[0]) * area(o)).sum()
            };
            let less = volume(&Wanted { tunnels: 0, ..w }, &bare) - volume(&w, &p);
            let covered = w.depth * count_f64(w.rows - t.over) * HEADROOM * 2.0 * t.half * 2.0;
            assert!(
                less > covered * 0.8 && less < covered * 1.6,
                "{less} {covered}"
            );
            assert!(!treads(&w, &p, false).is_empty());
        }
        let few = Wanted {
            tunnels: 1,
            ..Wanted::of(Kind::Hall)
        };
        assert!(plan(&few).findings.contains(&Finding::NoTunnel));
        assert!(!Wanted { rows: 3, ..few }.valid());
    }

    #[test]
    fn guards_follow_the_rows() {
        let w = Wanted::of(Kind::Stand);
        let p = plan(&w);
        let all = guards(&w, &p.levels);
        assert_eq!(all.len(), 8);
        let top = |k: usize| all[k].1.iter().map(|q| q[1]).fold(f64::MIN, f64::max);
        let last = p.levels[w.rows - 1];
        assert!((top(1) - last - GUARD).abs() < 1.0e-9 && (top(7) - w.first - 0.8).abs() < 1.0e-9);
        // A rail of five centimeters over the whole depth and up every step.
        let long = w.depth * count_f64(w.rows) + last - w.first;
        assert!((area(&all[1].1) - 0.05 * long).abs() < 1.0e-9);
        assert_eq!(guards(&Wanted::of(Kind::Hall), &[0.0, 0.0]).len(), 6);
        assert!(p.leaving > 0.5 && p.leaving < 8.0, "{}", p.leaving);
    }

    #[test]
    fn terraces_and_steps_close() {
        let levels = [0.0, 0.0, 0.2, 0.5, 0.5, 0.9];
        let solid = outline(&levels, 1.0, None, false);
        assert!((area(&solid) - 2.1).abs() < 1.0e-9, "{solid:?}");
        let slab = outline(&levels, 1.0, Some(0.15), false);
        assert!(area(&slab) < 2.1 && area(&slab) > 0.6, "{slab:?}");
        assert!(outline(&[0.0, 0.0], 1.0, None, false).is_empty());
        // A step of half the depth and half the rise before 0.2 and 0.3, two before 0.4.
        let steps = outline(&levels, 1.0, None, true);
        let more = 0.5 * 0.1 + 0.5 * 0.15 + (0.4 / 3.0 + 0.8 / 3.0) / 3.0;
        assert!((area(&steps) - 2.1 - more).abs() < 1.0e-9, "{steps:?}");
    }
}
