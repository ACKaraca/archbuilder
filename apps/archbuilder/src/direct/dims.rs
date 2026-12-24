//! The temporary dimensions of the selection (editing behavior 5.1 and 5.2): what each kind of
//! element shows, where the ends can stand, and the commands a typed value and the keep mark run.

use arc_base::ObjectId;
use arc_doc::Snapshot;
use arc_ui::ProductOverlay;
use archbuilder_commands::annotation::DIMENSION;
use archbuilder_commands::insert::INSERT_REHOST;
use archbuilder_commands::meet::{self, FixedHint, Gesture, Request};
use archbuilder_commands::modify::MODIFY_MOVE;
use archbuilder_commands::wall::WALL_SET_LENGTH;
use archbuilder_commands::wall_shape::WALL_SET_ARC;
use archbuilder_model::annotation::{self, Role};
use archbuilder_model::datum;
use archbuilder_model::insert::{self, Insert};
use archbuilder_model::spatial;
use archbuilder_model::structural::Column;
use archbuilder_model::transform::Xform;
use archbuilder_model::types::{
    self, CEILING, DOOR, FAMILY_INSERT, FLOOR, GRID, ROOF, ROOM, WALL, WINDOW,
};
use archbuilder_model::units::{UnitSettings, length_text};
use archbuilder_model::wall::Wall;
use serde_json::{Value, json};

use super::{
    Command, Frame, HIT_PIXELS, HandleKind, KEEP_PIXELS, MAX_WALLS, MIN_OVERLAP, PARALLEL, V2, V3,
    W, at_wall, axes, corner_marks, dist2, followers, ghost, handles, kind_of, middle, originals,
    slide_of, wall_of,
};

/// How far a dimension line that runs along an element stands off it, in logical points.
const OFF_PIXELS: f64 = 28.0;
/// Where along its line a label is tried when its first place covers a handle.
const LABEL_PLACES: [f64; 4] = [0.75, 0.1, 0.9, 0.5];
/// The smallest distance worth a dimension, in meters.
const SHOWN: f64 = 1.0e-4;
/// How far down (negative: up) a label is tried, in logical points, when no place on its line is free.
const LABEL_ROWS: [f64; 7] = [0.0, 30.0, -30.0, 60.0, -60.0, 90.0, -90.0];
/// How far a door's dimensions stand off the face of its wall, in meters.
const INSERT_OFF: f64 = 0.3;

/// Which dimension of the selection one is, whatever the others are: choices are kept by it.
pub(super) type Slot = u8;
/// The clear distances of a wall, left then right.
const CLEAR: Slot = 0;
const LENGTH: Slot = 2;
const RADIUS: Slot = 3;
const ANGLE: Slot = 4;
const ARC_LENGTH: Slot = 5;
/// Four distances from the center of an arc.
const CENTER: Slot = 6;
/// Two distances on each of two axes of a box.
const AXIS: Slot = 10;
/// Before and after a hosted item, then its width.
const HOSTED: Slot = 14;
const WIDTH: Slot = 16;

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
    /// The end was dragged to the line of this index of an element, which it follows.
    On(ObjectId, usize),
}

/// A temporary dimension of the selected element.
#[derive(Debug, Clone, PartialEq)]
pub struct Dim {
    /// Which dimension of the selection it is.
    pub(super) slot: Slot,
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
    /// The anchors of the two ends, for a permanent dimension.
    anchors: [Anchor; 2],
    /// The curved wall a hosted item's dimension runs along, and how far left of its baseline.
    curve: Option<(Wall, f64)>,
    /// The host and distance of a hosted item on a curved wall, which a typed value changes.
    slide: Option<(ObjectId, f64)>,
    /// For an angle and an arc length: the end of the wall that stays (0 the start).
    fixed_end: usize,
    /// Beside the two ends of the arc, the fixed one first, each with the way out from the wall:
    /// where the pin and the arrow stand, clear of the end handles.
    ends: Option<[(V2, V2); 2]>,
    /// How far down the label is moved to clear others, in logical points.
    nudge: f64,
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
        slot: Slot,
        measure: Measure,
        target: ObjectId,
        z: f64,
        fixed: Vec<Place>,
        moving: Vec<Place>,
    ) -> Option<Self> {
        let (a, b) = (fixed.first()?.at, moving.first()?.at);
        let value = dist2(a, b);
        let anchors = [fixed.first()?.anchor, moving.first()?.anchor];
        (value > SHOWN).then(|| Self {
            slot,
            anchors,
            curve: None,
            slide: None,
            fixed_end: 0,
            ends: None,
            nudge: 0.0,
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

    /// The line from the fixed end to the moving one as drawn: along the arc on a curved wall.
    pub(super) fn path(&self, frame: &Frame) -> Vec<V2> {
        let (a, b) = self.drawn(frame);
        match &self.curve {
            Some(_) => (0..=16)
                .map(|k| self.between_ends(frame, f64::from(k) / 16.0))
                .collect(),
            None => vec![a, b],
        }
    }

    /// The point `t` of the way from the fixed end to the moving one of the drawn line.
    fn between_ends(&self, frame: &Frame, t: f64) -> V2 {
        if let Some((wall, across)) = &self.curve {
            let (a, b) = (wall.distance_of(self.fixed), wall.distance_of(self.moving));
            return on_arc(wall, a + (b - a) * t, *across);
        }
        let (a, b) = self.drawn(frame);
        add(a, [b[0] - a[0], b[1] - a[1]], t)
    }

    /// Where the label stands.
    #[must_use]
    pub fn anchor(&self, frame: &Frame) -> [f64; 3] {
        let p = self.between_ends(frame, self.label_at);
        let q = frame.shifted([p[0], p[1], self.z], 0.0, -self.nudge);
        [q.x, q.y, q.z]
    }

    /// Where the pin of the end that stays and the arrow or dot of the other one stand.
    pub(super) fn marks(&self, frame: &Frame) -> Option<(V2, V2)> {
        match self.measure {
            Measure::Gap | Measure::Length { .. } => Some(self.drawn(frame)),
            _ => self.ends.map(|ends| {
                let [a, b] =
                    ends.map(|(p, out)| add(p, out, OFF_PIXELS * frame.px([p[0], p[1], self.z])));
                (a, b)
            }),
        }
    }

    /// Whether it is a distance from the center of an arc, not a clear distance.
    pub(super) fn is_from_center(&self) -> bool {
        (CENTER..CENTER + 4).contains(&self.slot)
    }

    /// What the typed `value` would leave: the ghost, and how many wall corners it opens.
    pub(super) fn preview(
        &self,
        snapshot: &Snapshot,
        value: f64,
        frame: &Frame,
    ) -> (Vec<ProductOverlay>, usize) {
        let id = self.target;
        let none = (Vec::new(), 0);
        let shift = if self.measure == Measure::Gap {
            let (dir, delta) = (self.direction(), value - self.value);
            [dir[0] * delta, dir[1] * delta]
        } else {
            [0.0, 0.0]
        };
        if let Some(slide) = slide_of(snapshot, id) {
            let along = self
                .command(value)
                .filter(|c| c.name == INSERT_REHOST)
                .and_then(|c| c.params["distance"].as_f64())
                .or_else(|| {
                    let (u, _) = axes(&slide.wall)?;
                    Some(slide.item.distance + dot(shift, u))
                });
            return along.map_or(none, |distance| (slide.outline(distance), 0));
        }
        let xf = Xform::Translate(shift);
        if kind_of(snapshot, id).as_deref() != Some(WALL) {
            return (ghost(snapshot, &[id], &xf, self.z, None), 0);
        }
        let length = |fixed: usize, length: f64| Gesture::Length { fixed, length };
        let gesture = match self.measure {
            Measure::Gap => Gesture::Move(xf),
            Measure::Length { fixed } => length(fixed, value),
            Measure::Radius => Gesture::Radius(value),
            Measure::Angle => {
                let Some(arc) = wall_of(snapshot, id).and_then(|w| w.wall.arc()) else {
                    return none;
                };
                length(self.fixed_end, value * arc.radius)
            }
            Measure::ArcLength => length(self.fixed_end, value),
            Measure::Width => return none,
        };
        let request = Request {
            held: &[id],
            gesture,
            toggled: false,
        };
        let Ok(plan) = meet::plan(snapshot, &request) else {
            return none;
        };
        let walls: Vec<Wall> = plan.changes.iter().map(|c| c.new).collect();
        let mut tinted = followers(&plan);
        tinted.push(id);
        let mut out = originals(snapshot, &tinted, self.z);
        out.extend(ghost(snapshot, &[id], &xf, self.z, Some(&walls)));
        out.extend(corner_marks(&plan, self.z, frame));
        (out, plan.opens())
    }

    /// The end that stays, for the values whose arrow swaps it.
    pub(super) fn stays(&self) -> Option<usize> {
        match self.measure {
            Measure::Length { fixed } => Some(fixed),
            _ => self.ends.map(|_| self.fixed_end),
        }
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

    /// The distance between the two ends: along the wall on a curved one.
    fn span(&self) -> f64 {
        match &self.curve {
            Some((wall, _)) => (wall.distance_of(self.moving) - wall.distance_of(self.fixed)).abs(),
            None => dist2(self.fixed, self.moving),
        }
    }

    /// Makes it run along the curved wall `wall`, `across` to the left of its baseline.
    fn along(&mut self, wall: Wall, across: f64) {
        self.curve = Some((wall, across));
        self.value = self.span();
    }

    /// Puts `end` (0 fixed, 1 moving) where the user chose, along the line of the dimension.
    pub(super) fn stand(&mut self, end: usize, pick: Pick, references: &[Reference]) {
        let now = [self.fixed, self.moving];
        let dir = self.direction();
        let (Some(from), Some(places)) = (now.get(end).copied(), self.places.get(end)) else {
            return;
        };
        let to = match pick {
            Pick::Step(n) => places.get(n % places.len().max(1)).copied(),
            Pick::At(p) => Some(free(match &self.curve {
                Some((wall, across)) => on_arc(wall, wall.distance_of(p), *across),
                None => add(from, dir, dot([p[0] - from[0], p[1] - from[1]], dir)),
            })),
            Pick::On(object, line) => references
                .iter()
                .filter(|r| r.object == object)
                .flat_map(|r| &r.lines)
                .nth(line)
                .and_then(|(line, anchor)| {
                    Some(Place {
                        at: crossing(from, dir, *line)?,
                        anchor: *anchor,
                    })
                }),
        };
        let Some(to) = to else {
            return;
        };
        if let Some(anchor) = self.anchors.get_mut(end) {
            *anchor = to.anchor;
        }
        if end == 0 {
            self.fixed = to.at;
        } else {
            self.moving = to.at;
        }
        self.value = self.span();
    }

    /// The choice that keeps an end dragged to `p`: the line it lies on, which it then follows,
    /// the one most across the dimension; else the point.
    pub(super) fn pick_at(&self, p: V2, references: &[Reference]) -> Pick {
        if self.curve.is_some() {
            return Pick::At(p);
        }
        line_through(p, self.direction(), references, 0.1)
            .map_or(Pick::At(p), |(object, line, _)| Pick::On(object, line))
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

    /// The command that gives the dimension the typed `value`. `None` when nothing would change.
    pub(super) fn command(&self, value: f64) -> Option<Command> {
        let id = self.target.to_string();
        if (value - self.value).abs() < 1.0e-9 {
            return None;
        }
        let end = |fixed: usize| if fixed == 0 { "start" } else { "end" };
        Some(match self.measure {
            Measure::Gap => {
                if let (Some((host, distance)), Some((wall, _))) = (self.slide, &self.curve) {
                    let toward =
                        (wall.distance_of(self.moving) - wall.distance_of(self.fixed)).signum();
                    return Some(Command {
                        name: INSERT_REHOST,
                        params: json!({
                            "inserts": [id],
                            "wall": host.to_string(),
                            "distance": distance + toward * (value - self.value),
                        }),
                    });
                }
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
                params: json!({"walls": [id], "angle": value, "fixed": end(self.fixed_end)}),
            },
            Measure::ArcLength => Command {
                name: WALL_SET_ARC,
                params: json!({"walls": [id], "length": value, "fixed": end(self.fixed_end)}),
            },
            Measure::Width => return None,
        })
    }

    /// The command that makes this dimension permanent in the plan view `view`; `None` when an
    /// end has nothing a permanent dimension can follow, so no keep mark is offered.
    pub(super) fn keep(
        &self,
        snapshot: &Snapshot,
        view: ObjectId,
        frame: &Frame,
    ) -> Option<Command> {
        let anchor = |role: &str, id: ObjectId| json!({"role": role, "object": id.to_string()});
        let round = match self.measure {
            Measure::Radius => Some("radial"),
            Measure::Angle => Some("angular"),
            Measure::ArcLength => Some("arc_length"),
            _ => None,
        };
        let params = if let Some(style) = round {
            let id = self.target;
            let arc = wall_of(snapshot, id)?.wall.arc()?;
            // A permanent angle is read between two rays: it cannot say more than half a turn.
            if style == "angular" && arc.sweep.abs() > std::f64::consts::PI + 1.0e-9 {
                return None;
            }
            // Arc length and angle are read counterclockwise from the second to the third anchor.
            let [first, last] = if arc.sweep < 0.0 {
                ["end", "start"]
            } else {
                ["start", "end"]
            };
            let mut anchors: Vec<Value> = vec![anchor("arc_center", id), anchor(first, id)];
            if style != "radial" {
                anchors.push(anchor(last, id));
            }
            json!({"view": view.to_string(), "anchors": anchors, "style": style})
        } else {
            if self.curve.is_some() {
                return None;
            }
            let dir = self.direction();
            // Where the model will find each end: it must lie where the dimension reads it.
            let mut found = [[0.0, 0.0]; 2];
            for (k, end) in [self.fixed, self.moving].into_iter().enumerate() {
                let (role, id) = self.anchors[k]?;
                let role = Role::ALL.iter().copied().find(|r| r.name() == role)?;
                let at =
                    annotation::resolve(snapshot, &annotation::Anchor::on(role, id, [0.0, 0.0]))?;
                if dot([at[0] - end[0], at[1] - end[1]], dir).abs() > 1.0e-6 {
                    return None;
                }
                found[k] = at;
            }
            let [a, b] = [0, 1].map(|k| self.anchors[k].map(|(r, o)| anchor(r, o)));
            // The line stays where the temporary one is, seen from the first anchor.
            let line = self.drawn(frame).0;
            json!({
                "view": view.to_string(),
                "anchors": [a?, b?],
                "style": "linear",
                "rotation": dir[1].atan2(dir[0]),
                "offset": dot([line[0] - found[0][0], line[1] - found[0][1]], [-dir[1], dir[0]]),
            })
        };
        Some(Command {
            name: DIMENSION,
            params,
        })
    }

    /// Where the label's plate lies from its anchor, in logical points (down is positive).
    pub(super) fn plate(&self, units: UnitSettings, separator: char) -> ([f64; 2], [f64; 2]) {
        let chars = self.text(units, separator).chars().count();
        #[allow(clippy::cast_precision_loss, reason = "a few characters")]
        let width = 7.0 * chars as f64;
        ([4.0, -28.0], [14.0 + width, -2.0])
    }
}

/// Moves labels that would cover a handle, an end mark or another label: along their line, else
/// above or below it. What is drawn and what is clicked then agree.
pub(super) fn keep_clear(
    dims: &mut [Dim],
    snapshot: &Snapshot,
    selection: &[ObjectId],
    frame: &Frame,
    units: UnitSettings,
    separator: char,
) {
    let around = |at: V3| {
        let [x, y] = frame.screen(at);
        [
            [x - HIT_PIXELS, y - HIT_PIXELS],
            [x + HIT_PIXELS, y + HIT_PIXELS],
        ]
    };
    let mut taken: Vec<[V2; 2]> = handles(snapshot, selection, frame)
        .into_iter()
        .filter(|h| !matches!(h.kind, HandleKind::Top { .. }))
        .map(|h| around(h.at))
        .collect();
    for dim in dims.iter() {
        if let Some((a, b)) = dim.marks(frame) {
            taken.extend([a, b].map(|p| around([p[0], p[1], dim.z])));
        }
    }
    for dim in dims {
        let (low, high) = dim.plate(units, separator);
        let place = |dim: &Dim| {
            let [x, y] = frame.screen(dim.anchor(frame));
            // The keep mark stands after the plate.
            [
                [x + low[0], y + low[1]],
                [x + high[0] + KEEP_PIXELS + 4.0, y + high[1]],
            ]
        };
        let is_free = |[a, b]: [V2; 2]| {
            taken
                .iter()
                .all(|[c, d]| b[0] < c[0] || a[0] > d[0] || b[1] < c[1] || a[1] > d[1])
        };
        let first = dim.label_at;
        let found = LABEL_ROWS.iter().any(|&row| {
            std::iter::once(first).chain(LABEL_PLACES).any(|t| {
                dim.nudge = row;
                dim.label_at = t;
                is_free(place(dim))
            })
        });
        if !found {
            dim.nudge = 0.0;
            dim.label_at = first;
        }
        taken.push(place(dim));
    }
}

/// The temporary dimensions of the selection: of one element. The elements `unseen` (sorted),
/// which the view hides, are not measured to. Floors, rooms, ceilings and roofs have no values:
/// their boundary shapes them.
pub(super) fn dims_with(
    snapshot: &Snapshot,
    selection: &[ObjectId],
    hint: &FixedHint,
    unseen: &[ObjectId],
) -> Vec<Dim> {
    let [id] = selection else {
        return Vec::new();
    };
    let Some(kind) = kind_of(snapshot, *id) else {
        return Vec::new();
    };
    match kind.as_str() {
        WALL => wall_dims(snapshot, *id, hint, unseen),
        // A room is where its walls are; the areas are shaped by their sketch.
        ROOM | FLOOR | CEILING | ROOF => Vec::new(),
        DOOR | WINDOW | types::WALL_OPENING => insert_dims(snapshot, *id, unseen),
        FAMILY_INSERT => {
            let found = insert_dims(snapshot, *id, unseen);
            if found.is_empty() {
                box_dims(snapshot, *id, &kind, unseen)
            } else {
                found
            }
        }
        k if types::is_element(k) => box_dims(snapshot, *id, k, unseen),
        _ => Vec::new(),
    }
}

/// A straight line something can be measured to: the lines of a wall (its near face, center and
/// far face as met by a ray), a grid line or reference plane, or the side of a column.
pub(super) struct Reference {
    /// The element the lines belong to.
    object: ObjectId,
    /// The two faces and the center line, or one line.
    lines: Vec<([V2; 2], Anchor)>,
}

/// What `id` can be measured to: not itself and nothing the view hides.
pub(super) fn references(snapshot: &Snapshot, id: ObjectId, unseen: &[ObjectId]) -> Vec<Reference> {
    let storey = spatial::get(snapshot, id).and_then(|o| {
        let owner = spatial::get(snapshot, o.header.owner?)?;
        // A hosted item is owned by its wall, whose owner is the storey.
        match kind_of(snapshot, owner.id).as_deref() {
            Some(WALL) => owner.header.owner,
            _ => Some(owner.id),
        }
    });
    let seen = |other: ObjectId| other != id && unseen.binary_search(&other).is_err();
    let mut out = Vec::new();
    if let Some(storey) = storey {
        for object in spatial::walls(snapshot, storey).iter().take(MAX_WALLS) {
            let Some(w) = Wall::from_values(&object.values) else {
                continue;
            };
            if !seen(object.id) || w.is_arc() || axes(&w).is_none() {
                continue;
            }
            let (low, high) = w.extent();
            let line = |across: f64| [at_wall(&w, 0.0, across), at_wall(&w, w.length(), across)];
            let center = middle(&w);
            out.push(Reference {
                object: object.id,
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
            if !seen(object.id) {
                continue;
            }
            for ring in archbuilder_model::pick::outline(snapshot, &[], object.id) {
                out.extend(ring.windows(2).map(|w| Reference {
                    object: object.id,
                    lines: vec![([[w[0][0], w[0][1]], [w[1][0], w[1][1]]], None)],
                }));
            }
        }
    }
    for line in datum::lines(snapshot, None) {
        if !seen(line.id) {
            continue;
        }
        // Only a straight grid has a start a permanent dimension can follow.
        let anchor = (line.points.len() == 2
            && kind_of(snapshot, line.id).as_deref() == Some(GRID))
        .then_some(("grid_start", line.id));
        out.extend(line.points.windows(2).map(|p| Reference {
            object: line.id,
            lines: vec![([p[0], p[1]], anchor)],
        }));
    }
    out
}

/// Where the infinite line through `origin` in `dir` crosses that of the segment.
fn crossing(origin: V2, dir: V2, [a, b]: [V2; 2]) -> Option<V2> {
    let e = [b[0] - a[0], b[1] - a[1]];
    let denom = dir[0] * e[1] - dir[1] * e[0];
    if denom.abs() < 1.0e-9 {
        return None;
    }
    let w = [a[0] - origin[0], a[1] - origin[1]];
    Some(add(origin, dir, (w[0] * e[1] - w[1] * e[0]) / denom))
}

/// The line of `references` through `p` that is most across `dir`, at least `least` of the sine:
/// its element, its index among the element's lines and its anchor.
fn line_through(
    p: V2,
    dir: V2,
    references: &[Reference],
    least: f64,
) -> Option<(ObjectId, usize, Anchor)> {
    let mut best: Option<(f64, ObjectId, usize, Anchor)> = None;
    let mut index = 0;
    let mut last = None;
    for reference in references {
        if last != Some(reference.object) {
            (last, index) = (Some(reference.object), 0);
        }
        for ([a, b], anchor) in &reference.lines {
            let e = unit(*a, *b);
            let w = [p[0] - a[0], p[1] - a[1]];
            let on = (w[0] * e[1] - w[1] * e[0]).abs() < 1.0e-6
                && (-1.0e-6..=dist2(*a, *b) + 1.0e-6).contains(&dot(w, e));
            let across = (dir[0] * e[1] - dir[1] * e[0]).abs();
            if on && across >= least && best.is_none_or(|(most, ..)| across > most) {
                best = Some((across, reference.object, index, *anchor));
            }
            index += 1;
        }
    }
    best.map(|(_, object, line, anchor)| (object, line, anchor))
}

/// A place on a face that crosses the dimension at a right angle, with its anchor when it lies on
/// such a face.
fn anchored(at: V2, dir: V2, references: &[Reference]) -> Place {
    Place {
        at,
        anchor: line_through(at, dir, references, 1.0 - 1.0e-9).and_then(|(.., anchor)| anchor),
    }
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

/// The clear distances from the straight edge `a`-`b` of the boundary of `id` to the nearest
/// parallel reference on each side. What the edge lies on is not measured to.
pub(crate) fn edge_gaps(
    snapshot: &Snapshot,
    id: ObjectId,
    a: V2,
    b: V2,
    unseen: &[ObjectId],
) -> Vec<[V2; 2]> {
    let along = unit(a, b);
    let mid = [f64::midpoint(a[0], b[0]), f64::midpoint(a[1], b[1])];
    let mut found = references(snapshot, id, unseen);
    found.retain(|r| {
        !r.lines.iter().any(|([p, q], _)| {
            let u = unit(*p, *q);
            let off = (mid[0] - p[0]) * u[1] - (mid[1] - p[1]) * u[0];
            (along[0] * u[1] - along[1] * u[0]).abs() <= PARALLEL && off.abs() <= SHOWN
        })
    });
    [[-along[1], along[0]], [along[1], -along[0]]]
        .into_iter()
        .filter_map(|out| {
            nearest(&found, mid, out, Some(along))
                .first()
                .map(|p| [mid, p.at])
        })
        .collect()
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

/// The nearest reference in `dir` from a side around `near` that reaches `reach` to each hand.
/// Measured from the middle and the two corners of the side, and from every corner that stands
/// within it: a face that ends in front of a part of the side, or that is turned, is still the
/// nearest.
fn nearest_beside(
    references: &[Reference],
    near: V2,
    dir: V2,
    reach: f64,
    along: Option<V2>,
) -> Vec<Place> {
    let side = [-dir[1], dir[0]];
    let corners = references
        .iter()
        .flat_map(|r| &r.lines)
        .flat_map(|(line, _)| line)
        .filter_map(|p| {
            let off = [p[0] - near[0], p[1] - near[1]];
            let s = dot(off, side);
            (dot(off, dir) > 0.0 && s.abs() < reach).then_some(s)
        });
    [0.0, reach, -reach]
        .into_iter()
        .chain(corners)
        .map(|s| {
            let from = add(near, side, s);
            let hits = nearest(references, from, dir, along);
            let first = hits.first().map_or(f64::INFINITY, |p| {
                dot([p.at[0] - from[0], p.at[1] - from[1]], dir)
            });
            (first, hits)
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, hits)| hits)
        .unwrap_or_default()
}

/// A column, furniture or anything else: from its sides to what lies in that direction.
fn box_dims(snapshot: &Snapshot, id: ObjectId, kind: &str, unseen: &[ObjectId]) -> Vec<Dim> {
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
    let middle_anchor = matches!(kind, types::COLUMN | FAMILY_INSERT).then_some(("insertion", id));
    let mut references = references(snapshot, id, unseen);
    // A column and furniture measure to faces: a grid or reference plane has none.
    if both {
        references.retain(|r| !kind_of(snapshot, r.object).is_some_and(|k| types::is_datum(&k)));
    }
    let mut out = Vec::new();
    let axes: &[(V2, (f64, f64))] = if both {
        &[(u, su), (n, sn)]
    } else {
        &[(n, sn)]
    };
    for (i, (e, (low, high))) in (0..).zip(axes) {
        let half = (high - low) / 2.0;
        for (j, dir) in (0..).zip([*e, [-e[0], -e[1]]]) {
            let near = add(center, dir, half);
            let side = [-dir[1], dir[0]];
            let (a, b) = span(side);
            let reach = ((b - a) / 2.0 - 1.0e-3).max(0.0);
            let along = (!both).then_some(u);
            let mut found = nearest_beside(&references, near, dir, reach, along);
            // Drawn from the middle of the side.
            for place in &mut found {
                place.at = add(
                    near,
                    dir,
                    dot([place.at[0] - near[0], place.at[1] - near[1]], dir),
                );
            }
            let own = vec![
                free(near),
                Place {
                    at: center,
                    anchor: middle_anchor,
                },
                free(add(center, dir, -half)),
            ];
            out.extend(Dim::between(
                AXIS + i * 2 + j,
                Measure::Gap,
                id,
                z,
                found,
                own,
            ));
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
    unseen: &[ObjectId],
) -> Vec<Dim> {
    let length = w.wall.length();
    let along = |p: V2| (p[0] - w.wall.start[0]) * u[0] + (p[1] - w.wall.start[1]) * u[1];
    let across = |p: V2| (p[0] - w.wall.start[0]) * n[0] + (p[1] - w.wall.start[1]) * n[1];
    let mid = middle(&w.wall);
    let (low, high) = w.wall.extent();
    // The nearest parallel wall on the left (positive) and on the right (negative).
    let mut best: [Option<(f64, f64, ObjectId, Wall)>; 2] = [None, None];
    for other in spatial::walls(snapshot, owner).iter().take(MAX_WALLS) {
        if other.id == id || unseen.binary_search(&other.id).is_ok() {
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
        let toward = if side == 0 { 1.0 } else { -1.0 };
        // By the faces: a thick wall can be nearer than a thin one with a nearer center.
        let (vlow, vhigh) = v.extent();
        let (a, b) = (
            across(at_wall(&v, 0.0, vlow)),
            across(at_wall(&v, 0.0, vhigh)),
        );
        let own = if side == 0 { high } else { low };
        let gap = ((a - own) * toward).min((b - own) * toward);
        // A wall that touches or overlaps leaves no clear distance and hides none.
        if gap > SHOWN && best[side].is_none_or(|(d, ..)| gap < d) {
            best[side] = Some((gap, f64::midpoint(from, to), other.id, v));
        }
    }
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
        let place = |(offset, anchor): (f64, Option<(&'static str, ObjectId)>)| Place {
            at: at_wall(&w.wall, at, offset),
            anchor,
        };
        if let Some(mut dim) = Dim::between(
            CLEAR + Slot::from(side > 0),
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
fn wall_dims(snapshot: &Snapshot, id: ObjectId, hint: &FixedHint, unseen: &[ObjectId]) -> Vec<Dim> {
    let (Some(w), Some(owner)) = (
        wall_of(snapshot, id),
        spatial::get(snapshot, id).and_then(|o| o.header.owner),
    ) else {
        return Vec::new();
    };
    let Some((u, n)) = axes(&w.wall) else {
        return Vec::new();
    };
    let fixed = meet::fixed_end(snapshot, id, hint).unwrap_or(0).min(1);
    if w.wall.is_arc() {
        return arc_dims(snapshot, id, &w.wall, w.base, fixed, unseen);
    }
    let mut out = clear_dims(snapshot, owner, id, &w, (u, n), unseen);
    let (_, high) = w.wall.extent();
    let ends = [(w.wall.start, "start"), (w.wall.end, "end")];
    let place = |(at, role): (V2, &'static str)| vec![on(at, role, id)];
    if let Some(mut dim) = Dim::between(
        LENGTH,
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
    fixed: usize,
    unseen: &[ObjectId],
) -> Vec<Dim> {
    let Some(arc) = wall.arc() else {
        return Vec::new();
    };
    let point = |angle: f64, radius: f64| add(arc.center, [angle.cos(), angle.sin()], radius);
    let halfway = arc.first + arc.sweep / 2.0;
    let mid = point(halfway, arc.radius);
    let center = vec![on(arc.center, "arc_center", id)];
    let mut out = Vec::new();
    if let Some(radius) = Dim::between(
        RADIUS,
        Measure::Radius,
        id,
        z,
        center.clone(),
        vec![free(mid)],
    ) {
        out.push(radius);
    }
    if let Some(mut angle) = Dim::between(
        ANGLE,
        Measure::Angle,
        id,
        z,
        center.clone(),
        vec![free(point(halfway, arc.radius * 0.4))],
    ) {
        angle.value = arc.sweep.abs();
        angle.fixed_end = fixed;
        angle.label_at = 1.0;
        angle.line = false;
        angle.extra = vec![
            [arc.center, point(arc.first, arc.radius)],
            [arc.center, point(arc.first + arc.sweep, arc.radius)],
        ];
        out.push(angle);
    }
    if let Some(mut length) = Dim::between(
        ARC_LENGTH,
        Measure::ArcLength,
        id,
        z,
        center.clone(),
        vec![free(mid)],
    ) {
        length.value = arc.radius * arc.sweep.abs();
        length.fixed_end = fixed;
        let (low, high) = wall.extent();
        let outer = arc.radius + high.max(-low);
        let ends =
            [arc.first, arc.first + arc.sweep].map(|a| (point(a, outer), [a.cos(), a.sin()]));
        length.ends = Some([ends[fixed], ends[1 - fixed]]);
        length.label_at = 1.0;
        length.line = false;
        let outward = unit(arc.center, mid);
        length.lift = [outward[0] * OFF_PIXELS, outward[1] * OFF_PIXELS];
        out.push(length);
    }
    let references = references(snapshot, id, unseen);
    for (k, dir) in (0..).zip([[1.0, 0.0], [-1.0, 0.0], [0.0, 1.0], [0.0, -1.0]]) {
        let found = nearest(&references, arc.center, dir, None);
        out.extend(Dim::between(
            CENTER + k,
            Measure::Gap,
            id,
            z,
            found,
            center.clone(),
        ));
    }
    out
}

/// The point `across` to the left of the baseline of a curved wall, `along` it from its start.
fn on_arc(wall: &Wall, along: f64, across: f64) -> V2 {
    let (p, t) = (wall.point_at(along), wall.tangent_at(along));
    [p[0] - t[1] * across, p[1] + t[0] * across]
}

/// A door, window or hosted item: to the next opening or wall face on both sides, and its width.
/// On a curved wall the values are taken along the wall and drawn beside its face.
#[allow(clippy::too_many_lines, reason = "one hosted item, one story")]
fn insert_dims(snapshot: &Snapshot, id: ObjectId, unseen: &[ObjectId]) -> Vec<Dim> {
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
    let curved = w.wall.is_arc();
    let point = |along: f64| {
        if curved {
            on_arc(&w.wall, along, face + INSERT_OFF)
        } else {
            at_wall(&w.wall, along, middle(&w.wall))
        }
    };
    let shift = if curved {
        [0.0, 0.0]
    } else {
        let by = face + INSERT_OFF - middle(&w.wall);
        [n[0] * by, n[1] * by]
    };
    let others: Vec<(ObjectId, (f64, f64))> = insert::hosted(snapshot, host.id)
        .into_iter()
        .filter(|(o, _)| o.id != id)
        .map(|(o, i)| (o.id, i.extent()))
        .collect();
    let center = f64::midpoint(from, to);
    let references = references(snapshot, id, unseen);
    // The wall's direction at the item: the faces of the walls that end it cross it.
    let dir = w.wall.tangent_at(center);
    let span_end = |along: f64| vec![anchored(point(along), dir, &references)];
    let opening = |(other, (a, b)): (ObjectId, (f64, f64)), near: f64, far: f64| {
        vec![
            free(point(near)),
            Place {
                at: point(f64::midpoint(a, b)),
                anchor: Some(("insertion", other)),
            },
            free(point(far)),
        ]
    };
    // The next thing on each side: the edge of an opening, else the wall's face.
    let before = others
        .iter()
        .filter(|(_, (a, b))| *b <= from + 1.0e-6 && *b > low && *a < from)
        .max_by(|a, b| a.1.1.total_cmp(&b.1.1))
        .map_or_else(
            || span_end(low),
            |&(other, (a, b))| opening((other, (a, b)), b, a),
        );
    let after = others
        .iter()
        .filter(|(_, (a, b))| *a >= to - 1.0e-6 && *a < high && *b > to)
        .min_by(|a, b| a.1.0.total_cmp(&b.1.0))
        .map_or_else(
            || span_end(high),
            |&(other, (a, b))| opening((other, (a, b)), a, b),
        );
    let own = |near: f64, far: f64| {
        vec![
            free(point(near)),
            Place {
                at: point(center),
                anchor: Some(("insertion", id)),
            },
            free(point(far)),
        ]
    };
    let mut out = Vec::new();
    for (k, (reference, near, far)) in (0..).zip([(before, from, to), (after, to, from)]) {
        if let Some(mut dim) = Dim::between(
            HOSTED + k,
            Measure::Gap,
            id,
            w.base,
            reference,
            own(near, far),
        ) {
            dim.shift = shift;
            if curved {
                dim.along(w.wall, face + INSERT_OFF);
                dim.slide = Some((host.id, item.distance));
            }
            out.push(dim);
        }
    }
    if let Some(mut width) = Dim::between(
        WIDTH,
        Measure::Width,
        id,
        w.base,
        vec![free(point(from))],
        vec![free(point(to))],
    ) {
        width.shift = shift;
        if curved {
            width.along(w.wall, face + 2.0 * INSERT_OFF);
        } else {
            width.lift = [n[0] * OFF_PIXELS, n[1] * OFF_PIXELS];
        }
        out.push(width);
    }
    out
}
