//! The temporary dimensions of the selection (editing behavior 5.1 and 5.2): what each kind of
//! element shows, where the ends can stand, and the commands a typed value and the keep mark run.

use arc_base::ObjectId;
use arc_doc::Snapshot;
use archbuilder_commands::annotation::DIMENSION;
use archbuilder_commands::meet::{self, FixedHint};
use archbuilder_commands::modify::MODIFY_MOVE;
use archbuilder_commands::wall::WALL_SET_LENGTH;
use archbuilder_commands::wall_shape::WALL_SET_ARC;
use archbuilder_model::insert::{self, Insert};
use archbuilder_model::spatial;
use archbuilder_model::structural::Column;
use archbuilder_model::types::{
    self, CEILING, DOOR, FAMILY_INSERT, FLOOR, ROOF, ROOM, WALL, WINDOW,
};
use archbuilder_model::units::{UnitSettings, length_text};
use archbuilder_model::wall::Wall;
use serde_json::{Value, json};

use super::{
    Command, Frame, HIT_PIXELS, HandleKind, MAX_WALLS, MIN_OVERLAP, PARALLEL, V2, V3, W, at_wall,
    axes, dist2, handles, kind_of, middle, wall_of,
};

/// How far a dimension line that runs along an element stands off it, in logical points.
const OFF_PIXELS: f64 = 28.0;
/// Where along its line a label is tried when its first place covers a handle.
const LABEL_PLACES: [f64; 4] = [0.75, 0.1, 0.9, 0.5];
/// The smallest distance worth a dimension, in meters.
const SHOWN: f64 = 1.0e-4;

/// What a typed value does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Measure {
    /// The distance from a reference to a face, axis or edge of the element: the element moves.
    Gap,
    /// A straight wall's length: the end `fixed` stays.
    Length {
        /// 0 the start, 1 the end.
        fixed: usize,
    },
    /// A curved wall's radius.
    Radius,
    /// A curved wall's angle.
    Angle,
    /// A curved wall's arc length.
    ArcLength,
    /// An opening's width, which is shown only: it belongs to the type.
    Width,
}

/// The anchor of a permanent dimension: its role on an element.
type Anchor = Option<(&'static str, ObjectId)>;

/// A place an end of a dimension can stand on.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Place {
    at: V2,
    /// The anchor a permanent dimension follows, when the place is one.
    anchor: Anchor,
}

fn free(at: V2) -> Place {
    Place { at, anchor: None }
}

fn on(at: V2, role: &'static str, id: ObjectId) -> Place {
    Place {
        at,
        anchor: Some((role, id)),
    }
}

/// Where the user put an end of a dimension, while the element stays selected.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Pick {
    /// The next of near face, center line and far face.
    Step(usize),
    /// A point the end was dragged to.
    At(V2),
}

/// A temporary dimension of the selected element.
#[derive(Debug, Clone, PartialEq)]
pub struct Dim {
    /// The end that stays.
    pub fixed: V2,
    /// The end on the element.
    pub moving: V2,
    /// The elevation of the work plane the dimension lies on.
    pub z: f64,
    /// The element a typed value changes.
    pub target: ObjectId,
    /// What a typed value does.
    pub measure: Measure,
    value: f64,
    /// Where the line is drawn, off the measured points: in meters, then in logical points.
    shift: V2,
    lift: V2,
    label_at: f64,
    /// Whether a line joins the two ends; the values of an arc have none.
    line: bool,
    /// Further lines to draw, as the two radii of an angle.
    extra: Vec<[V2; 2]>,
    /// The places the fixed and the moving end can take.
    places: [Vec<Place>; 2],
    /// The anchors of a permanent round dimension.
    round: Option<(&'static str, ObjectId)>,
}

fn unit(a: V2, b: V2) -> V2 {
    let length = dist2(a, b);
    if length > 1.0e-9 {
        [(b[0] - a[0]) / length, (b[1] - a[1]) / length]
    } else {
        [1.0, 0.0]
    }
}

fn add(a: V2, b: V2, t: f64) -> V2 {
    [a[0] + b[0] * t, a[1] + b[1] * t]
}

fn dot(a: V2, b: V2) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

impl Dim {
    /// A dimension between the first places of the two ends.
    fn between(
        measure: Measure,
        target: ObjectId,
        z: f64,
        fixed: Vec<Place>,
        moving: Vec<Place>,
    ) -> Option<Self> {
        let (a, b) = (fixed.first()?.at, moving.first()?.at);
        let value = dist2(a, b);
        (value > SHOWN).then(|| Self {
            fixed: a,
            moving: b,
            z,
            target,
            measure,
            value,
            shift: [0.0, 0.0],
            lift: [0.0, 0.0],
            label_at: 0.5,
            line: true,
            extra: Vec::new(),
            places: [fixed, moving],
            round: None,
        })
    }

    /// The value: meters, or radians for an angle.
    #[must_use]
    pub fn value(&self) -> f64 {
        self.value
    }

    /// The value as the project writes it.
    #[must_use]
    pub fn text(&self, units: UnitSettings, separator: char) -> String {
        if self.measure == Measure::Angle {
            units.angle_text(self.value, separator)
        } else {
            length_text(self.value, units, separator)
        }
    }

    /// The two ends of the drawn line, where the end dots or the fixed-end marks stand.
    #[must_use]
    pub fn drawn(&self, frame: &Frame) -> (V2, V2) {
        let px = frame.px([self.fixed[0], self.fixed[1], self.z]);
        let off = |p: V2| add(add(p, self.shift, 1.0), self.lift, px);
        (off(self.fixed), off(self.moving))
    }

    /// Where the label stands.
    #[must_use]
    pub fn anchor(&self, frame: &Frame) -> [f64; 3] {
        let (a, b) = self.drawn(frame);
        let t = self.label_at;
        [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, self.z]
    }

    /// Whether a line with ticks joins the ends.
    pub(super) fn has_line(&self) -> bool {
        self.line
    }

    /// The further lines of the dimension.
    pub(super) fn extra(&self) -> &[[V2; 2]] {
        &self.extra
    }

    /// The direction from the fixed end to the moving one.
    pub(super) fn direction(&self) -> V2 {
        unit(self.fixed, self.moving)
    }

    /// Puts `end` (0 fixed, 1 moving) where the user chose, along the line of the dimension.
    pub(super) fn stand(&mut self, end: usize, pick: Pick) {
        let now = [self.fixed, self.moving];
        let dir = self.direction();
        let (Some(from), Some(places)) = (now.get(end).copied(), self.places.get(end)) else {
            return;
        };
        let to = match pick {
            Pick::Step(n) => match places.get(n % places.len().max(1)) {
                Some(place) => place.at,
                None => return,
            },
            Pick::At(p) => add(from, dir, dot([p[0] - from[0], p[1] - from[1]], dir)),
        };
        if end == 0 {
            self.fixed = to;
        } else {
            self.moving = to;
        }
        self.value = dist2(self.fixed, self.moving);
    }

    /// The next step of a click on `end`, after `pick`.
    pub(super) fn step(&self, end: usize, pick: Option<Pick>) -> Pick {
        let count = self.places.get(end).map_or(1, Vec::len).max(1);
        let now = match pick {
            Some(Pick::Step(n)) => n,
            _ => 0,
        };
        Pick::Step((now + 1) % count)
    }

    /// The command that gives the dimension the typed `value` (`typed` is the text, which an
    /// angle reads itself). `None` when nothing would change.
    pub(super) fn command(&self, value: f64) -> Option<Command> {
        let id = self.target.to_string();
        if (value - self.value).abs() < 1.0e-9 {
            return None;
        }
        let end = |fixed: usize| if fixed == 0 { "start" } else { "end" };
        Some(match self.measure {
            Measure::Gap => {
                let dir = self.direction();
                let delta = value - self.value;
                Command {
                    name: MODIFY_MOVE,
                    params: json!({
                        "objects": [id],
                        "displacement": [dir[0] * delta, dir[1] * delta],
                    }),
                }
            }
            Measure::Length { fixed } => Command {
                name: WALL_SET_LENGTH,
                params: json!({"wall": id, "length": value, "fixed": end(fixed)}),
            },
            Measure::Radius => Command {
                name: WALL_SET_ARC,
                params: json!({"walls": [id], "radius": value}),
            },
            Measure::Angle => Command {
                name: WALL_SET_ARC,
                params: json!({"walls": [id], "angle": value}),
            },
            Measure::ArcLength => Command {
                name: WALL_SET_ARC,
                params: json!({"walls": [id], "length": value}),
            },
            Measure::Width => return None,
        })
    }

    /// The command that makes this dimension permanent in the plan view `view`.
    pub(super) fn keep(&self, view: ObjectId, frame: &Frame) -> Command {
        let anchor = |role: &str, id: ObjectId| json!({"role": role, "object": id.to_string()});
        let params = if let Some((style, wall)) = self.round {
            let mut anchors: Vec<Value> = vec![anchor("arc_center", wall), anchor("start", wall)];
            if style != "radial" {
                anchors.push(anchor("end", wall));
            }
            json!({"view": view.to_string(), "anchors": anchors, "style": style})
        } else {
            let end = |k: usize, at: V2| {
                self.places[k]
                    .iter()
                    .find(|p| dist2(p.at, at) < 1.0e-9)
                    .and_then(|p| p.anchor)
                    .map_or_else(|| json!({"role": "free", "at": at}), |(r, o)| anchor(r, o))
            };
            let dir = self.direction();
            let label = self.anchor(frame);
            let side = [-dir[1], dir[0]];
            json!({
                "view": view.to_string(),
                "anchors": [end(0, self.fixed), end(1, self.moving)],
                "style": "linear",
                "rotation": dir[1].atan2(dir[0]),
                "offset": dot([label[0] - self.fixed[0], label[1] - self.fixed[1]], side),
            })
        };
        Command {
            name: DIMENSION,
            params,
        }
    }

    /// Where the label's plate lies from its anchor, in logical points (down is positive).
    pub(super) fn plate(&self, units: UnitSettings, separator: char) -> ([f64; 2], [f64; 2]) {
        let chars = self.text(units, separator).chars().count();
        #[allow(clippy::cast_precision_loss, reason = "a few characters")]
        let width = 7.0 * chars as f64;
        ([4.0, -28.0], [14.0 + width, -2.0])
    }
}

/// Moves labels that would cover a handle to another place along their line.
pub(super) fn keep_clear(
    dims: &mut [Dim],
    snapshot: &Snapshot,
    selection: &[ObjectId],
    frame: &Frame,
    units: UnitSettings,
    separator: char,
) {
    let taken: Vec<V3> = handles(snapshot, selection, frame)
        .into_iter()
        .filter(|h| !matches!(h.kind, HandleKind::Top { .. }))
        .map(|h| h.at)
        .collect();
    for dim in dims {
        let (low, high) = dim.plate(units, separator);
        let covers = |dim: &Dim| {
            let a = dim.anchor(frame);
            let k = 1.0 / frame.px(a);
            taken.iter().any(|h| {
                let w = [h[0] - a[0], h[1] - a[1], h[2] - a[2]];
                let x = (w[0] * frame.right[0] + w[1] * frame.right[1] + w[2] * frame.right[2]) * k;
                let y = -(w[0] * frame.up[0] + w[1] * frame.up[1] + w[2] * frame.up[2]) * k;
                x > low[0] - HIT_PIXELS
                    && x < high[0] + HIT_PIXELS
                    && y > low[1] - HIT_PIXELS
                    && y < high[1] + HIT_PIXELS
            })
        };
        let first = dim.label_at;
        for t in LABEL_PLACES {
            if !covers(dim) {
                break;
            }
            dim.label_at = t;
        }
        if covers(dim) {
            dim.label_at = first;
        }
    }
}

/// The temporary dimensions of the selection: of one element.
#[must_use]
pub fn dims(snapshot: &Snapshot, selection: &[ObjectId]) -> Vec<Dim> {
    dims_with(snapshot, selection, &FixedHint::default(), &[])
}

pub(super) fn dims_with(
    snapshot: &Snapshot,
    selection: &[ObjectId],
    hint: &FixedHint,
    datums: &[[V2; 2]],
) -> Vec<Dim> {
    let [id] = selection else {
        return Vec::new();
    };
    let Some(kind) = kind_of(snapshot, *id) else {
        return Vec::new();
    };
    match kind.as_str() {
        WALL => wall_dims(snapshot, *id, hint, datums),
        // A room is where its walls are; the areas are shaped by their sketch.
        ROOM | FLOOR | CEILING | ROOF => Vec::new(),
        DOOR | WINDOW | types::WALL_OPENING => insert_dims(snapshot, *id),
        FAMILY_INSERT => {
            let found = insert_dims(snapshot, *id);
            if found.is_empty() {
                box_dims(snapshot, *id, &kind, datums)
            } else {
                found
            }
        }
        k if types::is_element(k) => box_dims(snapshot, *id, k, datums),
        _ => Vec::new(),
    }
}

/// A straight line something can be measured to: the lines of a wall (its near face, center and
/// far face as met by a ray), a grid line or the side of a column.
struct Reference {
    /// The two faces and the center line, or one line.
    lines: Vec<([V2; 2], Anchor)>,
}

fn references(snapshot: &Snapshot, id: ObjectId, datums: &[[V2; 2]]) -> Vec<Reference> {
    let storey = spatial::get(snapshot, id).and_then(|o| o.header.owner);
    let mut out = Vec::new();
    if let Some(storey) = storey {
        for object in spatial::walls(snapshot, storey).iter().take(MAX_WALLS) {
            let Some(w) = Wall::from_values(&object.values) else {
                continue;
            };
            if object.id == id || w.is_arc() || axes(&w).is_none() {
                continue;
            }
            let (low, high) = w.extent();
            let line = |across: f64| [at_wall(&w, 0.0, across), at_wall(&w, w.length(), across)];
            let center = middle(&w);
            out.push(Reference {
                lines: vec![
                    (line(low), Some(("face_right_start", object.id))),
                    (
                        line(center),
                        (center.abs() < 1.0e-9).then_some(("start", object.id)),
                    ),
                    (line(high), Some(("face_left_start", object.id))),
                ],
            });
        }
        for object in spatial::children(snapshot, types::COLUMN, storey)
            .iter()
            .take(MAX_WALLS)
        {
            if object.id == id {
                continue;
            }
            for ring in archbuilder_model::pick::outline(snapshot, &[], object.id) {
                out.extend(ring.windows(2).map(|w| Reference {
                    lines: vec![([[w[0][0], w[0][1]], [w[1][0], w[1][1]]], None)],
                }));
            }
        }
    }
    out.extend(datums.iter().map(|line| Reference {
        lines: vec![(*line, None)],
    }));
    out
}

/// How far along the ray from `origin` in `dir` it meets the segment.
fn meets(origin: V2, dir: V2, [a, b]: [V2; 2]) -> Option<f64> {
    let e = [b[0] - a[0], b[1] - a[1]];
    let denom = dir[0] * e[1] - dir[1] * e[0];
    if denom.abs() < 1.0e-12 {
        return None;
    }
    let w = [a[0] - origin[0], a[1] - origin[1]];
    let t = (w[0] * e[1] - w[1] * e[0]) / denom;
    let s = (w[0] * dir[1] - w[1] * dir[0]) / denom;
    (t > SHOWN && (-1.0e-9..=1.0 + 1.0e-9).contains(&s)).then_some(t)
}

/// The places of the nearest reference a ray from `origin` in `dir` meets: near face, center,
/// far face. With `along`, only references parallel to that direction.
fn nearest(references: &[Reference], origin: V2, dir: V2, along: Option<V2>) -> Vec<Place> {
    let parallel = |[a, b]: [V2; 2]| {
        along.is_none_or(|u| {
            let v = unit(a, b);
            (u[0] * v[1] - u[1] * v[0]).abs() <= PARALLEL
        })
    };
    let mut best: Vec<(f64, Place)> = Vec::new();
    for reference in references {
        let mut hits: Vec<(f64, Place)> = reference
            .lines
            .iter()
            .filter(|(line, _)| parallel(*line))
            .filter_map(|(line, anchor)| {
                let t = meets(origin, dir, *line)?;
                let at = add(origin, dir, t);
                Some((
                    t,
                    Place {
                        at,
                        anchor: *anchor,
                    },
                ))
            })
            .collect();
        hits.sort_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((t, _)) = hits.first()
            && best.first().is_none_or(|(d, _)| t < d)
        {
            best = hits;
        }
    }
    best.into_iter().map(|(_, place)| place).collect()
}

/// A column, furniture or anything else: from its sides to what lies in that direction.
fn box_dims(snapshot: &Snapshot, id: ObjectId, kind: &str, datums: &[[V2; 2]]) -> Vec<Dim> {
    let Some(object) = spatial::get(snapshot, id) else {
        return Vec::new();
    };
    let rings = archbuilder_model::pick::outline(snapshot, &[], id);
    let points: Vec<V2> = rings.iter().flatten().map(|p| [p[0], p[1]]).collect();
    if points.len() < 2 {
        return Vec::new();
    }
    let z = object
        .header
        .owner
        .and_then(|s| spatial::get(snapshot, s))
        .map_or(0.0, |s| spatial::storey_elevation(snapshot, &s));
    // Its own axis: a column's rotation, else the direction of its longest side.
    let longest = rings
        .iter()
        .flat_map(|r| r.windows(2))
        .map(|w| ([w[0][0], w[0][1]], [w[1][0], w[1][1]]))
        .max_by(|a, b| dist2(a.0, a.1).total_cmp(&dist2(b.0, b.1)))
        .map_or([1.0, 0.0], |(a, b)| unit(a, b));
    let u = Column::from_values(&object.values)
        .filter(|_| kind == types::COLUMN)
        .map_or(longest, |c| [c.rotation.cos(), c.rotation.sin()]);
    let n = [-u[1], u[0]];
    // A column and furniture measure along both axes to the nearest face; the rest across
    // their own run to the nearest parallel reference.
    let both = matches!(kind, types::COLUMN | FAMILY_INSERT);
    let span = |e: V2| {
        points
            .iter()
            .map(|p| dot(*p, e))
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| {
                (lo.min(v), hi.max(v))
            })
    };
    let (su, sn) = (span(u), span(n));
    let center = add(
        add([0.0, 0.0], u, f64::midpoint(su.0, su.1)),
        n,
        f64::midpoint(sn.0, sn.1),
    );
    let references = references(snapshot, id, datums);
    let mut out = Vec::new();
    let axes: &[(V2, (f64, f64))] = if both {
        &[(u, su), (n, sn)]
    } else {
        &[(n, sn)]
    };
    for (e, (low, high)) in axes {
        let half = (high - low) / 2.0;
        for dir in [*e, [-e[0], -e[1]]] {
            let near = add(center, dir, half);
            let found = nearest(&references, near, dir, (!both).then_some(u));
            let own = vec![free(near), free(center), free(add(center, dir, -half))];
            out.extend(Dim::between(Measure::Gap, id, z, found, own));
        }
    }
    out
}

/// The clear distance, face to face, to the nearest parallel wall on each side.
fn clear_dims(
    snapshot: &Snapshot,
    owner: ObjectId,
    id: ObjectId,
    w: &W,
    (u, n): (V2, V2),
) -> Vec<Dim> {
    let length = w.wall.length();
    let along = |p: V2| (p[0] - w.wall.start[0]) * u[0] + (p[1] - w.wall.start[1]) * u[1];
    let across = |p: V2| (p[0] - w.wall.start[0]) * n[0] + (p[1] - w.wall.start[1]) * n[1];
    let mid = middle(&w.wall);
    // The nearest parallel wall on the left (positive) and on the right (negative).
    let mut best: [Option<(f64, f64, ObjectId, Wall)>; 2] = [None, None];
    for other in spatial::walls(snapshot, owner).iter().take(MAX_WALLS) {
        if other.id == id {
            continue;
        }
        let Some(v) = Wall::from_values(&other.values) else {
            continue;
        };
        let Some((vu, _)) = axes(&v) else {
            continue;
        };
        if v.is_arc() || (u[0] * vu[1] - u[1] * vu[0]).abs() > PARALLEL {
            continue;
        }
        let (s, e) = (along(v.start), along(v.end));
        let (from, to) = (s.min(e).max(0.0), s.max(e).min(length));
        if to - from < MIN_OVERLAP {
            continue;
        }
        let q = across(at_wall(&v, 0.0, middle(&v))) - mid;
        if q.abs() < 1.0e-4 {
            continue;
        }
        let side = usize::from(q < 0.0);
        if best[side].is_none_or(|(d, ..)| q.abs() < d) {
            best[side] = Some((q.abs(), f64::midpoint(from, to), other.id, v));
        }
    }
    let (low, high) = w.wall.extent();
    let mut out = Vec::new();
    for (side, found) in best.into_iter().enumerate() {
        let Some((_, at, other, v)) = found else {
            continue;
        };
        let toward = if side == 0 { 1.0 } else { -1.0 };
        let (vlow, vhigh) = v.extent();
        let center = middle(&v);
        // Each face of the other wall as a distance across this one, with its own name.
        let across_of = |offset: f64| across(at_wall(&v, 0.0, offset));
        let mut theirs = [
            (across_of(vlow), Some(("face_right_start", other))),
            (
                across_of(center),
                (center.abs() < 1.0e-9).then_some(("start", other)),
            ),
            (across_of(vhigh), Some(("face_left_start", other))),
        ];
        theirs.sort_by(|a, b| ((a.0 - mid) * toward).total_cmp(&((b.0 - mid) * toward)));
        let mine = {
            let right = (low, Some(("face_right_start", id)));
            let left = (high, Some(("face_left_start", id)));
            let axis = (mid, (mid.abs() < 1.0e-9).then_some(("start", id)));
            if side == 0 {
                [left, axis, right]
            } else {
                [right, axis, left]
            }
        };
        // Faces that overlap leave no clear distance.
        if (theirs[0].0 - mine[0].0) * toward <= SHOWN {
            continue;
        }
        let place = |(offset, anchor): (f64, Option<(&'static str, ObjectId)>)| Place {
            at: at_wall(&w.wall, at, offset),
            anchor,
        };
        if let Some(mut dim) = Dim::between(
            Measure::Gap,
            id,
            w.base,
            theirs.map(place).to_vec(),
            mine.map(place).to_vec(),
        ) {
            // Off the middle of the room, where its tag usually stands.
            dim.label_at = 0.25;
            out.push(dim);
        }
    }
    out
}

/// The wall's clear distances to the nearest parallel walls, then its length.
fn wall_dims(snapshot: &Snapshot, id: ObjectId, hint: &FixedHint, datums: &[[V2; 2]]) -> Vec<Dim> {
    let (Some(w), Some(owner)) = (
        wall_of(snapshot, id),
        spatial::get(snapshot, id).and_then(|o| o.header.owner),
    ) else {
        return Vec::new();
    };
    let Some((u, n)) = axes(&w.wall) else {
        return Vec::new();
    };
    if w.wall.is_arc() {
        return arc_dims(snapshot, id, &w.wall, w.base, datums);
    }
    let mut out = clear_dims(snapshot, owner, id, &w, (u, n));
    let (_, high) = w.wall.extent();
    let fixed = meet::fixed_end(snapshot, id, hint).unwrap_or(0).min(1);
    let ends = [(w.wall.start, "start"), (w.wall.end, "end")];
    let place = |(at, role): (V2, &'static str)| vec![on(at, role, id)];
    if let Some(mut dim) = Dim::between(
        Measure::Length { fixed },
        id,
        w.base,
        place(ends[fixed]),
        place(ends[1 - fixed]),
    ) {
        dim.shift = [n[0] * high, n[1] * high];
        dim.lift = [n[0] * OFF_PIXELS, n[1] * OFF_PIXELS];
        out.push(dim);
    }
    out
}

/// A curved wall: radius, angle and arc length, and the distances from its center.
fn arc_dims(
    snapshot: &Snapshot,
    id: ObjectId,
    wall: &Wall,
    z: f64,
    datums: &[[V2; 2]],
) -> Vec<Dim> {
    let Some(arc) = wall.arc() else {
        return Vec::new();
    };
    let point = |angle: f64, radius: f64| add(arc.center, [angle.cos(), angle.sin()], radius);
    let halfway = arc.first + arc.sweep / 2.0;
    let mid = point(halfway, arc.radius);
    let center = vec![on(arc.center, "arc_center", id)];
    let mut out = Vec::new();
    if let Some(mut radius) = Dim::between(Measure::Radius, id, z, center.clone(), vec![free(mid)])
    {
        radius.round = Some(("radial", id));
        out.push(radius);
    }
    if let Some(mut angle) = Dim::between(
        Measure::Angle,
        id,
        z,
        center.clone(),
        vec![free(point(halfway, arc.radius * 0.4))],
    ) {
        angle.value = arc.sweep.abs();
        angle.label_at = 1.0;
        angle.line = false;
        angle.extra = vec![
            [arc.center, point(arc.first, arc.radius)],
            [arc.center, point(arc.first + arc.sweep, arc.radius)],
        ];
        angle.round = Some(("angular", id));
        out.push(angle);
    }
    if let Some(mut length) =
        Dim::between(Measure::ArcLength, id, z, center.clone(), vec![free(mid)])
    {
        length.value = arc.radius * arc.sweep.abs();
        length.label_at = 1.0;
        length.line = false;
        let outward = unit(arc.center, mid);
        length.lift = [outward[0] * OFF_PIXELS, outward[1] * OFF_PIXELS];
        length.round = Some(("arc_length", id));
        out.push(length);
    }
    let references = references(snapshot, id, datums);
    for dir in [[1.0, 0.0], [-1.0, 0.0], [0.0, 1.0], [0.0, -1.0]] {
        let found = nearest(&references, arc.center, dir, None);
        out.extend(Dim::between(Measure::Gap, id, z, found, center.clone()));
    }
    out
}

/// A door, window or hosted item: to the next opening or wall face on both sides, and its width.
fn insert_dims(snapshot: &Snapshot, id: ObjectId) -> Vec<Dim> {
    let Some(object) = spatial::get(snapshot, id) else {
        return Vec::new();
    };
    let Some(item) = Insert::of(snapshot, &object) else {
        return Vec::new();
    };
    let Some(host) = object.header.owner.and_then(|h| spatial::get(snapshot, h)) else {
        return Vec::new();
    };
    let (Some(w), Some((low, high))) = (
        wall_of(snapshot, host.id),
        insert::clear_span_of(snapshot, &host),
    ) else {
        return Vec::new();
    };
    let (from, to) = item.extent();
    let (_, face) = w.wall.extent();
    let (_, n) = axes(&w.wall).unwrap_or(([1.0, 0.0], [0.0, 1.0]));
    let point = |along: f64| at_wall(&w.wall, along, middle(&w.wall));
    let shift = {
        let by = face + 0.3 - middle(&w.wall);
        [n[0] * by, n[1] * by]
    };
    let others: Vec<(f64, f64)> = insert::hosted(snapshot, host.id)
        .into_iter()
        .filter(|(o, _)| o.id != id)
        .map(|(_, i)| i.extent())
        .collect();
    let center = f64::midpoint(from, to);
    // The next thing on each side: the edge of an opening, else the wall's face.
    let before = others
        .iter()
        .filter(|(a, b)| *b <= from + 1.0e-6 && *b > low && *a < from)
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .map_or_else(
            || vec![free(point(low))],
            |(a, b)| {
                vec![
                    free(point(*b)),
                    free(point(f64::midpoint(*a, *b))),
                    free(point(*a)),
                ]
            },
        );
    let after = others
        .iter()
        .filter(|(a, b)| *a >= to - 1.0e-6 && *a < high && *b > to)
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map_or_else(
            || vec![free(point(high))],
            |(a, b)| {
                vec![
                    free(point(*a)),
                    free(point(f64::midpoint(*a, *b))),
                    free(point(*b)),
                ]
            },
        );
    let mut out = Vec::new();
    for (reference, near, far) in [(before, from, to), (after, to, from)] {
        let own = vec![free(point(near)), free(point(center)), free(point(far))];
        if let Some(mut dim) = Dim::between(Measure::Gap, id, w.base, reference, own) {
            dim.shift = shift;
            out.push(dim);
        }
    }
    if let Some(mut width) = Dim::between(
        Measure::Width,
        id,
        w.base,
        vec![free(point(from))],
        vec![free(point(to))],
    ) {
        width.shift = shift;
        width.lift = [n[0] * OFF_PIXELS, n[1] * OFF_PIXELS];
        out.push(width);
    }
    out
}
