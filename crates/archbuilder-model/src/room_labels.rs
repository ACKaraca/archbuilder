//! The room labels of a plan drawing: what each room of the view's storey is called on the plan
//! (name and number on one line, the area in the project's unit or the state on the next), where
//! the label is centered (the place it was put, else the room's point) and how tall its text is. The window and the published
//! sheet both read this, so a plan on screen and on paper agree.
//!
//! Heights are the annotation text height on paper times the view's scale, in meters of the view
//! like [`crate::annotation`] texts. Labels derive from the rooms; the one thing stored is the
//! place a label was put (`label_x`, `label_y` of the room). A label stands where it was put,
//! inside its room or outside it: outside, a thin leader runs from the label to the nearest
//! point of the room (a small room whose text does not fit has its label beside it), and the
//! same holds when a change of the walls leaves the place outside. A label in another room
//! names its own room and counts for nothing of the room it stands in.

use std::sync::Mutex;

use arc_base::ObjectId;
use arc_doc::Snapshot;

use arc_geom::Curve2;

use crate::annotation::{self, paper};
use crate::cleanup::{Store, cached};
use crate::room::{self, Entry, State};
use crate::units::UnitSettings;
use crate::{spatial, types, view};

/// The size of a room on paper, in square millimeters, below which its area is left out.
pub const SMALL: f64 = 500.0;
/// The width of a character of a label, in heights of the text.
const WIDTH: f64 = 0.55;

/// The label of one room.
#[derive(Debug, Clone, PartialEq)]
pub struct RoomLabel {
    /// The room record.
    pub room: ObjectId,
    /// The room's name, on several lines in a narrow room.
    pub name: String,
    /// The room's number.
    pub number: Option<String>,
    /// The area in square meters; `None` unless the room is enclosed and its area is known.
    pub area: Option<f64>,
    /// What the walls make of the room.
    pub state: State,
    /// The center of the text, in the view's coordinates in meters: where it was put, else the
    /// room's point.
    pub at: [f64; 2],
    /// Whether the label stands where it was put: it is then not moved to make it fit or to
    /// clear other things.
    pub placed: bool,
    /// The leader of a label that stands outside its room: from the edge of the text to the
    /// nearest point of the room.
    pub leader: Option<([f64; 2], [f64; 2])>,
    /// The text height in meters of the view.
    pub height: f64,
    /// Whether the number has a line of its own, because the room is too narrow for both.
    pub stacked: bool,
}

impl RoomLabel {
    /// The label of `entry` with `area` (its net area), for a view of scale denominator `scale`.
    #[must_use]
    pub fn of(entry: &Entry, area: Option<f64>, scale: f64) -> Self {
        let placed = entry.room.label;
        Self {
            room: entry.id,
            name: entry.room.name.clone(),
            number: entry.room.number.clone(),
            area,
            state: entry.state(),
            at: placed.unwrap_or(entry.room.point),
            placed: placed.is_some(),
            leader: None,
            height: paper::TEXT * scale / 1000.0,
            stacked: false,
        }
    }

    /// Gives a label that stands outside its room its leader, once its text has its form.
    fn lead(&mut self, entry: &Entry) {
        if !self.placed || inside(entry, self.at) {
            return;
        }
        let Some(to) = nearest(entry, self.at) else {
            return;
        };
        // The leader starts where the way to the room leaves the box of the text.
        let b = self.bounds(self.at);
        let (dx, dy) = (to[0] - self.at[0], to[1] - self.at[1]);
        let reach = |d: f64, half: f64| {
            if d.abs() < 1e-12 {
                f64::MAX
            } else {
                half / d.abs()
            }
        };
        let t = reach(dx, (b[2] - b[0]) / 2.0).min(reach(dy, (b[3] - b[1]) / 2.0));
        // A room that reaches into the box of the text needs no line.
        if t < 1.0 {
            let from = [self.at[0] + dx * t, self.at[1] + dy * t];
            self.leader = Some((from, to));
        }
    }

    /// The number of characters of the lines with the name and the number.
    fn characters(&self) -> usize {
        let lines = self.name.lines().map(|l| l.chars().count());
        let name = lines.max().unwrap_or(0);
        let number = self.number.as_ref().map_or(0, |n| n.chars().count());
        match (number, self.stacked) {
            (0, _) => name,
            (_, true) => name.max(number),
            (_, false) => name + number + 2,
        }
    }

    /// Puts the number below the name where both do not fit between the walls of `entry`. Where
    /// the name does not fit at the room's point it goes elsewhere in the room, or on several
    /// lines; a small room goes without its area. Only where no form of the name fits, the number
    /// stands for the room.
    fn fit(&mut self, entry: &Entry) {
        let fits = |label: &Self| {
            let half = label.characters() as f64 * WIDTH * label.height / 2.0;
            let [x, y] = label.at;
            let edges = entry.footprint.loops();
            !edges.iter().any(|l| {
                (0..l.len()).any(|i| {
                    let (a, b) = (l[i], l[(i + 1) % l.len()]);
                    segment_meets(
                        a,
                        b,
                        [x - half, y - label.height, x + half, y + label.height],
                    )
                })
            })
        };
        if self.number.is_none() {
            return;
        }
        // A label put by hand stays where it was put: only the number goes below the name
        // where both do not fit.
        if self.placed {
            self.stacked = inside(entry, self.at) && !fits(self);
            return;
        }
        // Square meters of the view to square millimeters of paper.
        let paper = (paper::TEXT / self.height).powi(2);
        if self.area.is_some_and(|a| a * paper < SMALL) {
            self.area = None;
        } else {
            if fits(self) {
                return;
            }
            self.stacked = true;
            if fits(self) {
                return;
            }
        }
        self.stacked = true;
        for name in broken(&self.name) {
            let form = Self {
                name,
                ..self.clone()
            };
            if let Some(at) = form.room_for(entry) {
                (self.name, self.at) = (form.name, at);
                return;
            }
        }
        self.name.clear();
    }

    /// Where the label has its place between the walls of `entry`: at its point, or as near to
    /// the middle as a coarse grid gives.
    fn room_for(&self, entry: &Entry) -> Option<[f64; 2]> {
        const STEPS: i32 = 4;
        let within = |at: &[f64; 2]| within(entry, self.bounds(*at));
        if within(&self.at) {
            return Some(self.at);
        }
        let [x0, y0, x1, y1] = around(entry.footprint.polygon.iter().copied())?;
        let along = |a: f64, b: f64, k: i32| {
            f64::midpoint(a, b) + (b - a) / 2.0 * f64::from(k) / f64::from(STEPS)
        };
        let mut places: Vec<(i32, [f64; 2])> = (-STEPS..=STEPS)
            .flat_map(|i| (-STEPS..=STEPS).map(move |j| (i, j)))
            .map(|(i, j)| (i * i + j * j, [along(x0, x1, i), along(y0, y1, j)]))
            .collect();
        places.sort_by_key(|p| p.0);
        places.into_iter().map(|p| p.1).find(within)
    }

    /// The text: `name  number` on the first line, or on two when it is stacked; on the next the area in `unit` with
    /// `separator` as decimal separator for an enclosed room, else `state_text` of the state.
    #[must_use]
    pub fn text(
        &self,
        unit: &UnitSettings,
        separator: char,
        state_text: &dyn Fn(State) -> String,
    ) -> String {
        let first = match &self.number {
            Some(n) if self.name.is_empty() => n.clone(),
            Some(n) if self.stacked => format!("{}\n{n}", self.name),
            Some(n) => format!("{}  {n}", self.name),
            None => self.name.clone(),
        };
        let second = match self.state {
            State::Enclosed => self.area.map(|a| unit.area_text(a, separator)),
            other => Some(state_text(other)),
        };
        match second {
            Some(s) => format!("{first}\n{s}"),
            None => first,
        }
    }
}

/// The leader of `label` as a thin line of the drawing, in the weight of the annotations: what
/// a published sheet prints of it. `None` for a label without a leader.
#[must_use]
pub fn leader_primitive(label: &RoomLabel) -> Option<arc_draft::display::Primitive> {
    use arc_base::math::Point2;
    let (from, to) = label.leader?;
    // No line for a leader without a length.
    let segment =
        arc_geom::Segment2::new(Point2::new(from[0], from[1]), Point2::new(to[0], to[1])).ok()?;
    Some(annotation::primitive(
        label.room,
        arc_draft::display::Shape::Stroke {
            curve: Curve2::Segment(segment),
            drawn: None,
        },
        0,
        arc_base::Color::WHITE,
        annotation::LINEWEIGHT,
    ))
}

/// The name on one line, on two as even as its words allow, and with a line for each word.
fn broken(name: &str) -> Vec<String> {
    let words: Vec<&str> = name.split_whitespace().collect();
    let long = |s: &String| s.lines().map(|l| l.chars().count()).max();
    let halves = (1..words.len())
        .map(|k| format!("{}\n{}", words[..k].join(" "), words[k..].join(" ")))
        .min_by_key(long);
    let mut forms = vec![name.to_owned()];
    forms.extend(halves);
    if words.len() > 2 {
        forms.push(words.join("\n"));
    }
    forms
}

/// The storey of the plan view `view` and its scale denominator.
fn plan_of(snapshot: &Snapshot, view: ObjectId) -> Option<(ObjectId, f64)> {
    // Neither a site plan nor a discipline plan names rooms.
    if crate::plan::unmarked(snapshot, view) {
        return None;
    }
    if crate::crop::is_drafting(snapshot, view)
        || crate::selection::of_view(snapshot, view).is_some()
    {
        return None;
    }
    let object = spatial::get(snapshot, view)?;
    let scale = view::settings_of(snapshot, &object)?.scale;
    let (storey, _, _) = view::levels_of(snapshot, &object)?;
    (scale.is_finite() && scale > 0.0).then_some((storey, scale))
}

/// The labels of the rooms of the storey of the plan view `view`, in identifier order; none for
/// anything that is not a plan view. Derives the rooms when they are not yet.
#[must_use]
pub fn labels(snapshot: &Snapshot, view: ObjectId) -> Vec<RoomLabel> {
    if let Some(seen) = crate::design_option::seen_by(snapshot, view) {
        return labels(&seen, view);
    }
    let Some((storey, scale)) = plan_of(snapshot, view) else {
        return Vec::new();
    };
    if let Some(scheme) = crate::area::of_view(snapshot, view) {
        return cropped(snapshot, view, area_labels(snapshot, storey, scheme, scale));
    }
    let entries = room::of_storey(snapshot, storey);
    let mut labels: Vec<RoomLabel> = entries
        .iter()
        .map(|e| RoomLabel::of(e, room::net_area(snapshot, e), scale))
        .collect();
    into_crop(snapshot, view, &entries, &mut labels);
    fit(&entries, &mut labels);
    clear_of_things(snapshot, view, &entries, &mut labels);
    cropped(snapshot, view, labels)
}

/// Fits each label into its room, and leads one that stands outside to its room.
fn fit(entries: &[Entry], labels: &mut [RoomLabel]) {
    for (entry, label) in entries.iter().zip(labels) {
        label.fit(entry);
        label.lead(entry);
    }
}

/// In a cropped view, a label that was put outside the crop while its room's point is inside
/// stands at the automatic place: the view shows the room, so it names it.
fn into_crop(snapshot: &Snapshot, view: ObjectId, entries: &[Entry], labels: &mut [RoomLabel]) {
    let Some(crop) = crate::spatial::get(snapshot, view).and_then(|v| crate::crop::of(&v.values))
    else {
        return;
    };
    for (entry, label) in entries.iter().zip(labels) {
        if label.placed && !crop.contains(label.at) && crop.contains(entry.room.point) {
            label.at = entry.room.point;
            label.placed = false;
        }
    }
}

/// The labels that lie inside the crop of `view`.
fn cropped(snapshot: &Snapshot, view: ObjectId, mut labels: Vec<RoomLabel>) -> Vec<RoomLabel> {
    if let Some(crop) = crate::spatial::get(snapshot, view).and_then(|v| crate::crop::of(&v.values))
    {
        labels.retain(|l| crop.contains(l.at));
    }
    labels
}

/// [`labels`] when the rooms and their areas are derived already; `None` while they are not (an
/// interface thread never derives them itself).
#[must_use]
pub fn labels_ready(snapshot: &Snapshot, view: ObjectId) -> Option<Vec<RoomLabel>> {
    if let Some(seen) = crate::design_option::seen_by(snapshot, view) {
        return labels_ready(&seen, view);
    }
    let (storey, scale) = plan_of(snapshot, view)?;
    if let Some(scheme) = crate::area::of_view(snapshot, view) {
        let labels = area_labels(snapshot, storey, scheme, scale);
        return Some(cropped(snapshot, view, labels));
    }
    let entries = room::of_storey_ready(snapshot, storey)?;
    let mut labels = entries
        .iter()
        .map(|e| Some(RoomLabel::of(e, room::net_area_ready(snapshot, e)?, scale)))
        .collect::<Option<Vec<_>>>()?;
    into_crop(snapshot, view, &entries, &mut labels);
    fit(&entries, &mut labels);
    clear_of_things(snapshot, view, &entries, &mut labels);
    Some(cropped(snapshot, view, labels))
}

/// The plan boxes of the components the view draws on its storey.
fn component_boxes(snapshot: &Snapshot, view: ObjectId) -> Vec<Box2> {
    use crate::family::loaded;
    let storey = crate::spatial::get(snapshot, view).and_then(|v| v.header.owner);
    let left_out = crate::view_settings::of_view(snapshot, view, crate::plan::DISCIPLINE_VIEW)
        .map(|d| crate::plan::outside_discipline(snapshot, &d))
        .unwrap_or_default();
    loaded::components(snapshot)
        .iter()
        .filter(|c| c.storey == storey && !left_out.contains(&c.id))
        .filter_map(|c| {
            let points = loaded::outline(snapshot, c);
            let first = *points.first()?;
            Some(
                points
                    .iter()
                    .fold([first[0], first[1], first[0], first[1]], |b, p| {
                        [
                            b[0].min(p[0]),
                            b[1].min(p[1]),
                            b[2].max(p[0]),
                            b[3].max(p[1]),
                        ]
                    }),
            )
        })
        .collect()
}

/// The labels of an area plan: the name and size of each area of `scheme` on `storey`.
fn area_labels(
    snapshot: &Snapshot,
    storey: ObjectId,
    scheme: ObjectId,
    scale: f64,
) -> Vec<RoomLabel> {
    crate::area::of_storey(snapshot, storey, Some(scheme))
        .into_iter()
        .map(|e| RoomLabel {
            room: e.id,
            area: e.square_meters(),
            state: e.state,
            at: e.area.point,
            placed: false,
            leader: None,
            name: e.area.name,
            number: None,
            height: paper::TEXT * scale / 1000.0,
            stacked: false,
        })
        .collect()
}

/// An axis-aligned box `[min x, min y, max x, max y]`.
pub(crate) type Box2 = [f64; 4];

impl RoomLabel {
    /// The box the label occupies (a monospace width, 1.2 text heights a line, the area line
    /// eight characters wide), centered on `at`.
    pub(crate) fn bounds(&self, at: [f64; 2]) -> Box2 {
        // A small room has no line for its area.
        let second = self.area.is_some() || self.state != State::Enclosed;
        let width = self.characters().max(if second { 8 } else { 0 }) as f64 * WIDTH * self.height;
        let name = self.name.lines().count().max(1);
        let number = self.stacked && !self.name.is_empty() && self.number.is_some();
        let lines = name + usize::from(number) + usize::from(second);
        let (hw, hh) = (width / 2.0, 0.6 * lines as f64 * self.height);
        [at[0] - hw, at[1] - hh, at[0] + hw, at[1] + hh]
    }
}

/// Whether the segment `p`-`q` crosses or lies in `b` (slab clipping).
pub(crate) fn segment_meets(p: [f64; 2], q: [f64; 2], b: Box2) -> bool {
    let (mut t0, mut t1) = (0.0_f64, 1.0_f64);
    for axis in 0..2 {
        let d = q[axis] - p[axis];
        let (lo, hi) = (b[axis], b[axis + 2]);
        if d.abs() < 1e-12 {
            if p[axis] < lo || p[axis] > hi {
                return false;
            }
        } else {
            let (a, c) = ((lo - p[axis]) / d, (hi - p[axis]) / d);
            t0 = t0.max(a.min(c));
            t1 = t1.min(a.max(c));
        }
    }
    t0 <= t1
}

/// The point of the boundary of `entry` nearest to `p`: where the leader of a label outside
/// the room ends. `None` for a room without a boundary.
#[must_use]
pub fn nearest(entry: &Entry, p: [f64; 2]) -> Option<[f64; 2]> {
    let on = |a: [f64; 2], b: [f64; 2]| {
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let length = dx * dx + dy * dy;
        let t = if length < 1e-18 {
            0.0
        } else {
            (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / length).clamp(0.0, 1.0)
        };
        [a[0] + dx * t, a[1] + dy * t]
    };
    let far = |q: &[f64; 2]| (q[0] - p[0]).hypot(q[1] - p[1]);
    entry
        .footprint
        .loops()
        .iter()
        .flat_map(|l| (0..l.len()).map(move |i| on(l[i], l[(i + 1) % l.len()])))
        .min_by(|a, b| far(a).total_cmp(&far(b)))
}

/// How far `p` is from the room `entry`: 0 inside it. `None` for a room without a boundary.
#[must_use]
pub fn distance(entry: &Entry, p: [f64; 2]) -> Option<f64> {
    if inside(entry, p) {
        return Some(0.0);
    }
    nearest(entry, p).map(|q| (q[0] - p[0]).hypot(q[1] - p[1]))
}

fn inside(entry: &Entry, p: [f64; 2]) -> bool {
    let crossings: usize = entry
        .footprint
        .loops()
        .iter()
        .map(|l| {
            (0..l.len())
                .filter(|&i| {
                    let (a, b) = (l[i], l[(i + 1) % l.len()]);
                    (a[1] > p[1]) != (b[1] > p[1])
                        && p[0] < a[0] + (p[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0])
                })
                .count()
        })
        .sum();
    crossings % 2 == 1
}

/// Whether `b` lies in the region of `entry` and meets none of its edges.
fn within(entry: &Entry, b: Box2) -> bool {
    let corners = [[b[0], b[1]], [b[2], b[1]], [b[2], b[3]], [b[0], b[3]]];
    corners.iter().all(|&c| inside(entry, c))
        && !entry
            .footprint
            .loops()
            .iter()
            .any(|l| (0..l.len()).any(|i| segment_meets(l[i], l[(i + 1) % l.len()], b)))
}

/// What a room name keeps off on a plan.
#[derive(Debug, Default)]
struct Taken {
    /// Dimension figures and tags.
    texts: Vec<Box2>,
    /// Dimension lines.
    lines: Vec<([f64; 2], [f64; 2])>,
    /// Furniture, fixtures, stairs and columns.
    things: Vec<Box2>,
    /// Doors with their swing.
    swings: Vec<Box2>,
    /// The dashed outlines of beams.
    dashes: Vec<([f64; 2], [f64; 2])>,
}

/// The smallest box around `points`; `None` for none.
fn around(points: impl IntoIterator<Item = [f64; 2]>) -> Option<Box2> {
    points.into_iter().fold(None, |b, p| {
        let b = b.unwrap_or([p[0], p[1], p[0], p[1]]);
        Some([
            b[0].min(p[0]),
            b[1].min(p[1]),
            b[2].max(p[0]),
            b[3].max(p[1]),
        ])
    })
}

impl Taken {
    fn of(snapshot: &Snapshot, view: ObjectId) -> Self {
        let mut out = Self {
            things: component_boxes(snapshot, view),
            ..Self::default()
        };
        let notes: Vec<ObjectId> = annotation::of_view(snapshot, view)
            .iter()
            .filter(|e| {
                matches!(
                    e.annotation.kind,
                    annotation::Kind::Dimension | annotation::Kind::Tag
                )
            })
            .map(|e| e.id)
            .collect();
        let drawing = annotation::drawing(snapshot, view, '.');
        out.texts = drawing
            .texts
            .iter()
            .filter(|t| notes.contains(&t.annotation))
            .map(|t| {
                let w = t.text.chars().count() as f64 * 0.6 * t.height;
                let (c, s) = (t.rotation.cos(), t.rotation.sin());
                let (hw, hh) = (w / 2.0 + t.height * 0.3, t.height * 0.7);
                let (ex, ey) = (hw * c.abs() + hh * s.abs(), hw * s.abs() + hh * c.abs());
                [t.at[0] - ex, t.at[1] - ey, t.at[0] + ex, t.at[1] + ey]
            })
            .collect();
        out.lines = drawing
            .strokes
            .iter()
            .filter(|s| notes.contains(&s.annotation))
            .filter_map(|s| match &s.curve {
                Curve2::Segment(g) => Some(([g.start().x, g.start().y], [g.end().x, g.end().y])),
                _ => None,
            })
            .collect();
        out.structure(snapshot, view);
        out
    }

    /// The stairs, doors, columns and beams of the storey of `view`.
    fn structure(&mut self, snapshot: &Snapshot, view: ObjectId) {
        let Some(storey) = spatial::get(snapshot, view).and_then(|v| v.header.owner) else {
            return;
        };
        let level = spatial::get(snapshot, storey)
            .and_then(|s| spatial::level_of(snapshot, &s))
            .map(|l| l.id);
        for stair in spatial::objects(snapshot, types::STAIR) {
            let Some(placed) = crate::stair::Placed::of(snapshot, &stair) else {
                continue;
            };
            // One of this storey, or one that arrives at it from below.
            if stair.header.owner == Some(storey) || (level.is_some() && placed.top_level == level)
            {
                self.things.extend(around(placed.outline()));
            }
        }
        for wall in spatial::walls(snapshot, storey) {
            let Some(shape) = crate::wall::Wall::of(snapshot, &wall) else {
                continue;
            };
            for door in spatial::children(snapshot, types::DOOR, wall.id) {
                let lines = crate::insert::Insert::of(snapshot, &door)
                    .and_then(|i| crate::insert::symbol(&shape, 0.0, &i).ok())
                    .unwrap_or_default();
                self.swings
                    .extend(around(lines.iter().flatten().map(|p| [p[0], p[1]])));
            }
        }
        for key in [types::COLUMN, types::BEAM, types::BEAM_SYSTEM] {
            for object in spatial::children(snapshot, key, storey) {
                let Some(body) = crate::structural::body(snapshot, &object) else {
                    continue;
                };
                for outline in &body.outlines {
                    if key == types::COLUMN {
                        self.things.extend(around(outline.iter().copied()));
                    } else {
                        let next = outline.iter().cycle().skip(1);
                        self.dashes
                            .extend(outline.iter().zip(next).map(|(a, b)| (*a, *b)));
                    }
                }
            }
        }
    }

    /// How much `b` covers of what is there; 0 where it is free. A figure or a tag counts for
    /// more than a thing or a dimension line; a swing, which a name reads through, and the
    /// dashes of a beam count for less.
    fn cost(&self, b: Box2, height: f64) -> f64 {
        let shared = |a: &Box2| {
            (b[2].min(a[2]) - b[0].max(a[0])).max(0.0) * (b[3].min(a[3]) - b[1].max(a[1])).max(0.0)
        };
        let crossed = |lines: &[([f64; 2], [f64; 2])]| {
            lines
                .iter()
                .filter(|(p, q)| segment_meets(*p, *q, b))
                .count() as f64
                * height
                * height
        };
        8.0 * self.texts.iter().map(shared).sum::<f64>()
            + crossed(&self.lines)
            + self.things.iter().map(shared).sum::<f64>()
            + 0.25 * self.swings.iter().map(shared).sum::<f64>()
            + 0.25 * crossed(&self.dashes)
    }
}

/// The place for `label` in `entry` and how much it covers there: where it is when that is free;
/// else the free place wholly inside the room nearest to its middle; else the one that covers the
/// least.
fn place(entry: &Entry, label: &RoomLabel, taken: &Taken) -> (f64, [f64; 2]) {
    let h = label.height;
    let now = label.bounds(label.at);
    let cost = taken.cost(now, h);
    if cost <= 0.0 {
        return (cost, label.at);
    }
    let Some([x0, y0, x1, y1]) = around(entry.footprint.polygon.iter().copied()) else {
        return (cost, label.at);
    };
    let middle = [f64::midpoint(x0, x1), f64::midpoint(y0, y1)];
    // A quarter of a text height apart, and at most sixty steps across a large room.
    let step = (0.25 * h).max((x1 - x0).max(y1 - y0) / 60.0);
    // The grid, and the places that just clear the sides of what is there: a narrow slot is
    // missed by the grid.
    let half = [
        (now[2] - now[0]) / 2.0 + 1e-4,
        (now[3] - now[1]) / 2.0 + 1e-4,
    ];
    let along = |k: usize, from: f64, to: f64| {
        let sides = taken
            .things
            .iter()
            .chain(&taken.texts)
            .filter(|t| t[0] < x1 && x0 < t[2] && t[1] < y1 && y0 < t[3])
            .flat_map(move |t| [t[k] - half[k], t[k + 2] + half[k]]);
        std::iter::successors(Some(from), move |at| Some(at + step))
            .take_while(move |at| *at <= to)
            .chain(sides)
            .collect::<Vec<f64>>()
    };
    let (xs, ys) = (along(0, x0, x1), along(1, y0, y1));
    let mut places: Vec<[f64; 2]> = xs
        .iter()
        .flat_map(|&x| ys.iter().map(move |&y| [x, y]))
        .collect();
    let away = |p: &[f64; 2]| (p[0] - middle[0]).hypot(p[1] - middle[1]);
    places.sort_by(|a, b| away(a).total_cmp(&away(b)));
    let mut best = (taken.cost(now, h), label.at);
    for at in places {
        let b = label.bounds(at);
        if !within(entry, b) {
            continue;
        }
        let cost = taken.cost(b, h);
        if cost <= 0.0 {
            return (cost, at);
        }
        if cost < best.0 {
            best = (cost, at);
        }
    }
    best
}

/// Where a name stands, whether the number is below it, and whether it is there at all.
type Settled = ([f64; 2], bool, bool);

/// The place of `label` and its form: where it does not fit free, the number goes below the name
/// or beside it when that covers less, and in a small room full of things the number is alone.
fn settle(entry: &Entry, label: &RoomLabel, taken: &Taken) -> Settled {
    let (mut least, at) = place(entry, label, taken);
    let mut best = (at, label.stacked, true);
    if least <= 0.0 || label.name.is_empty() || label.number.is_none() {
        return best;
    }
    let small = label.area.is_none() && label.state == State::Enclosed;
    let mut forms = Vec::new();
    if !label.stacked || (small && !label.name.contains('\n')) {
        forms.push((!label.stacked, true));
    }
    if small {
        forms.push((true, false));
    }
    for (stacked, named) in forms {
        let mut form = label.clone();
        form.stacked = stacked;
        if !named {
            form.name.clear();
        }
        let (cost, at) = place(entry, &form, taken);
        if cost < least && within(entry, form.bounds(at)) {
            (least, best) = (cost, (at, stacked, named));
        }
    }
    best
}

/// Where the names stand, per plan view: the screen asks every frame.
static PLACES: Store<Places> = Mutex::new(Vec::new());

/// For each room, where its name stands and how.
type Places = Vec<(ObjectId, Settled)>;

/// Moves the label of a room off what the plan `view` draws there ([`settle`]). Deterministic.
fn clear_of_things(
    snapshot: &Snapshot,
    view: ObjectId,
    entries: &[Entry],
    labels: &mut [RoomLabel],
) {
    let Some(object) = spatial::get(snapshot, view) else {
        return;
    };
    let mut deps = vec![object];
    for key in [
        types::ANNOTATION,
        types::ROOM,
        types::SEPARATION,
        types::COMPONENT,
        types::WALL,
        types::WALL_TYPE,
        types::DOOR,
        types::STAIR,
        types::COLUMN,
        types::BEAM,
        types::BEAM_SYSTEM,
        types::LEVEL,
        types::STOREY,
    ] {
        deps.extend(spatial::objects(snapshot, key));
    }
    let places = cached(&PLACES, view, 0, deps, || {
        let taken = Taken::of(snapshot, view);
        labels
            .iter()
            .filter_map(|label| {
                let entry = entries.iter().find(|e| e.id == label.room)?;
                Some((label.room, settle(entry, label, &taken)))
            })
            .collect()
    });
    for label in labels.iter_mut().filter(|l| !l.placed) {
        if let Some(&(_, (at, stacked, named))) = places.iter().find(|p| p.0 == label.room) {
            (label.at, label.stacked) = (at, stacked);
            if !named {
                label.name.clear();
            }
        }
    }
}
