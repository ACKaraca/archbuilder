//! The room labels of a plan drawing: what each room of the view's storey is called on the plan
//! (name and number on one line, the area in the project's unit or the state on the next), where
//! the label is centered (the room's point) and how tall its text is. The window and the published
//! sheet both read this, so a plan on screen and on paper agree.
//!
//! Heights are the annotation text height on paper times the view's scale, in meters of the view
//! like [`crate::annotation`] texts. Nothing is stored: labels derive from the rooms.

use arc_base::ObjectId;
use arc_doc::Snapshot;

use arc_geom::Curve2;

use crate::annotation::{self, paper};
use crate::room::{self, Entry, State};
use crate::units::UnitSettings;
use crate::{spatial, view};

/// The size of a room on paper, in square millimeters, below which its number stands for it.
pub const SMALL: f64 = 500.0;
/// The width of a character of a label, in heights of the text.
const WIDTH: f64 = 0.55;

/// The label of one room.
#[derive(Debug, Clone, PartialEq)]
pub struct RoomLabel {
    /// The room record.
    pub room: ObjectId,
    /// The room's name.
    pub name: String,
    /// The room's number.
    pub number: Option<String>,
    /// The area in square meters; `None` unless the room is enclosed and its area is known.
    pub area: Option<f64>,
    /// What the walls make of the room.
    pub state: State,
    /// The center of the text, in the view's coordinates in meters: the room's point.
    pub at: [f64; 2],
    /// The text height in meters of the view.
    pub height: f64,
    /// Whether the number has a line of its own, because the room is too narrow for both.
    pub stacked: bool,
}

impl RoomLabel {
    /// The label of `entry` with `area` (its net area), for a view of scale denominator `scale`.
    #[must_use]
    pub fn of(entry: &Entry, area: Option<f64>, scale: f64) -> Self {
        Self {
            room: entry.id,
            name: entry.room.name.clone(),
            number: entry.room.number.clone(),
            area,
            state: entry.state(),
            at: entry.room.point,
            height: paper::TEXT * scale / 1000.0,
            stacked: false,
        }
    }

    /// The number of characters of the lines with the name and the number.
    fn characters(&self) -> usize {
        let name = self.name.chars().count();
        let number = self.number.as_ref().map_or(0, |n| n.chars().count());
        match (number, self.stacked) {
            (0, _) => name,
            (_, true) => name.max(number),
            (_, false) => name + number + 2,
        }
    }

    /// Puts the number below the name where both do not fit between the walls of `entry`; where
    /// the name alone does not fit either, the number stands for the room.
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
        // Square meters of the view to square millimeters of paper.
        let paper = (paper::TEXT / self.height).powi(2);
        if self.area.is_some_and(|a| a * paper < SMALL) {
            self.name.clear();
            self.area = None;
            return;
        }
        if fits(self) {
            return;
        }
        self.stacked = true;
        if !fits(self) {
            self.name.clear();
        }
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

/// The storey of the plan view `view` and its scale denominator.
fn plan_of(snapshot: &Snapshot, view: ObjectId) -> Option<(ObjectId, f64)> {
    // Neither a site plan nor a discipline plan names rooms.
    if crate::plan::unmarked(snapshot, view) {
        return None;
    }
    if crate::crop::is_drafting(snapshot, view) {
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
    fit(&entries, &mut labels);
    clear_of_things(snapshot, view, &entries, &mut labels);
    cropped(snapshot, view, labels)
}

/// Fits each label into its room.
fn fit(entries: &[Entry], labels: &mut [RoomLabel]) {
    for (entry, label) in entries.iter().zip(labels) {
        label.fit(entry);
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
            name: e.area.name,
            number: None,
            height: paper::TEXT * scale / 1000.0,
            stacked: false,
        })
        .collect()
}

/// An axis-aligned box `[min x, min y, max x, max y]`.
type Box2 = [f64; 4];

impl RoomLabel {
    /// The box the label occupies, estimated like the texts of [`crate::annotation`] (a monospace
    /// width, the area line eight characters wide), centered on `at`.
    fn bounds(&self, at: [f64; 2]) -> Box2 {
        let width = self.characters().max(8) as f64 * 0.6 * self.height;
        let lines = if self.stacked { 1.5 } else { 1.0 };
        let (hw, hh) = (width / 2.0, lines * self.height);
        [at[0] - hw, at[1] - hh, at[0] + hw, at[1] + hh]
    }
}

fn boxes_meet(a: Box2, b: Box2) -> bool {
    a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3]
}

/// Whether the segment `p`-`q` crosses or lies in `b` (slab clipping).
fn segment_meets(p: [f64; 2], q: [f64; 2], b: Box2) -> bool {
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

/// Whether `p` lies inside the region of `entry` (outer loop, holes excluded).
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

/// Moves the label of a room that overlaps a dimension (its text or its lines) or a component
/// drawn in the plan `view` to the nearest of a few offsets that is clear and still wholly inside
/// its room; where components fill the room, the label only avoids the dimensions. A label with
/// no spot stays at the room's point. Deterministic: the offsets are tried in a fixed order.
fn clear_of_things(
    snapshot: &Snapshot,
    view: ObjectId,
    entries: &[Entry],
    labels: &mut [RoomLabel],
) {
    let components = component_boxes(snapshot, view);
    let dimensions: Vec<ObjectId> = annotation::of_view(snapshot, view)
        .iter()
        .filter(|e| e.annotation.kind == annotation::Kind::Dimension)
        .map(|e| e.id)
        .collect();
    if (dimensions.is_empty() && components.is_empty()) || labels.is_empty() {
        return;
    }
    let drawing = annotation::drawing(snapshot, view, '.');
    let boxes: Vec<Box2> = drawing
        .texts
        .iter()
        .filter(|t| dimensions.contains(&t.annotation))
        .map(|t| {
            let w = t.text.chars().count() as f64 * 0.6 * t.height;
            let (c, s) = (t.rotation.cos(), t.rotation.sin());
            let (hw, hh) = (w / 2.0 + t.height * 0.3, t.height * 0.7);
            let (ex, ey) = (hw * c.abs() + hh * s.abs(), hw * s.abs() + hh * c.abs());
            [t.at[0] - ex, t.at[1] - ey, t.at[0] + ex, t.at[1] + ey]
        })
        .collect();
    let segments: Vec<([f64; 2], [f64; 2])> = drawing
        .strokes
        .iter()
        .filter(|s| dimensions.contains(&s.annotation))
        .filter_map(|s| match &s.curve {
            Curve2::Segment(g) => Some(([g.start().x, g.start().y], [g.end().x, g.end().y])),
            _ => None,
        })
        .collect();
    let blocked = |b: Box2| {
        boxes.iter().any(|t| boxes_meet(b, *t))
            || segments.iter().any(|(p, q)| segment_meets(*p, *q, b))
    };
    let covered = |b: Box2| components.iter().any(|c| boxes_meet(b, *c));
    for label in labels.iter_mut() {
        if !blocked(label.bounds(label.at)) && !covered(label.bounds(label.at)) {
            continue;
        }
        let Some(entry) = entries.iter().find(|e| e.id == label.room) else {
            continue;
        };
        let h = label.height;
        let free = |furniture: bool| {
            (0..=8)
                .flat_map(|k| {
                    let d = f64::from(k) * 1.5 * h;
                    [
                        [0.0, d],
                        [0.0, -d],
                        [d, 0.0],
                        [-d, 0.0],
                        [d, d],
                        [-d, d],
                        [d, -d],
                        [-d, -d],
                    ]
                })
                .map(|o| [label.at[0] + o[0], label.at[1] + o[1]])
                .find(|&at| {
                    let b = label.bounds(at);
                    !(blocked(b) || furniture && covered(b))
                        && [[b[0], b[1]], [b[2], b[1]], [b[2], b[3]], [b[0], b[3]]]
                            .iter()
                            .all(|&c| inside(entry, c))
                })
        };
        if let Some(at) = free(true).or_else(|| free(false)) {
            label.at = at;
        }
    }
}
