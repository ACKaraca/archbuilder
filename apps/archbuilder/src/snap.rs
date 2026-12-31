//! Where the pointer lands on the level plane while a point is asked for or dragged.
//!
//! Candidates are ranked by class; the first class with a candidate within its reach wins, and
//! the nearest one inside it (distances in logical points):
//!
//! 1. wall ends, face corners, grid crossings (10);
//! 2. crossings of edges and guides (8);
//! 3. the middle of a baseline, the center of a room or an arc (6);
//! 4. from the start of the gesture: the perpendicular foot, the tangent point, the extension of
//!    a wall that ends there and the direction meeting an edge (6);
//! 5. on a face, a center line or a grid line (6);
//! 6. a guide through a tracked point; the 15 degree directions from the start (6);
//! 7. the grid.
//!
//! Guides come only from the tracked points the caller names, never from every wall. A wall end
//! that lands on a face lands on that wall's baseline. The candidate held last stays until
//! another is 3 points better or the pointer leaves its reach by 3 points. A curved wall is met
//! on its arc.
//!
//! Snapping can be switched off ([`Input::object_snaps`]): the pointer then lands on the 15 degree
//! directions and the grid only, as the status bar toggle says.
//!
//! The grid is 10 mm by default ([`Input::grid`]), and a coarser 1-2-5 step (at least four apertures wide on the screen)
//! when the pointer is within the aperture of one of its lines, so a click a few pixels off a
//! whole meter lands on it.

use arc_base::ObjectId;
use arc_doc::Snapshot;
use archbuilder_model::types::{COLUMN, FLOOR, ROOF, WALL};
use archbuilder_model::wall::Wall;
use archbuilder_model::{cleanup, spatial};

use crate::interaction::GRID;

/// How far from the pointer an end point or a corner attracts it, in pixels.
pub const APERTURE_PIXELS: f64 = 10.0;
/// The reach of a crossing.
const CROSSING_PIXELS: f64 = 8.0;
/// The reach of the other points and lines.
const NEAR_PIXELS: f64 = 6.0;
/// How much better another candidate must be to take over from the held one, and how far past
/// its reach the held one stays.
const HOLD_PIXELS: f64 = 3.0;
/// No column section reaches farther than this from its place, in meters.
const COLUMN_REACH: f64 = 6.0;
/// How far from a 15 degree step the pointer direction snaps, in degrees.
pub const ANGLE_WINDOW: f64 = 4.0;
/// The most columns, floors or roofs that attract.
const MAX_BODIES: usize = 1024;
/// The most points that throw guides.
const MAX_TRACKED: usize = 8;
/// The most edges near the pointer that are crossed with each other.
const MAX_NEAR: usize = 32;

type P = [f64; 2];

/// A message of the catalog.
#[derive(Debug, Clone, Copy)]
pub struct Name {
    /// Its identifier.
    pub message_id: &'static str,
}

/// What a snapped point lies on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// An end point or the origin.
    Endpoint,
    /// A corner of a wall's face.
    Corner,
    /// The middle of a wall's baseline.
    Midpoint,
    /// The center of a room or of an arc.
    Center,
    /// The foot of the perpendicular from the segment's start to a wall's baseline.
    Perpendicular,
    /// Where a line from the segment's start touches an arc.
    Tangent,
    /// The line of a wall that ends at the segment's start, carried on.
    Extension,
    /// Where two edges or guide lines meet.
    Intersection,
    /// The nearest point of a wall's face.
    Face,
    /// A wall end that lands on another wall's baseline, so that the two meet.
    Meets,
    /// The nearest point of a wall's baseline or of a grid line.
    Nearest,
    /// A tracking line through a tracked point.
    Tracking,
    /// A direction from the segment's start.
    Direction,
    /// The grid.
    Grid,
}

impl Kind {
    /// The marker the viewport draws for this kind; none for the guide-line kinds, which draw
    /// their own lines.
    #[must_use]
    pub fn marker(self) -> Option<arc_ui::SnapKind> {
        Some(match self {
            Self::Endpoint | Self::Corner => arc_ui::SnapKind::Endpoint,
            Self::Midpoint => arc_ui::SnapKind::Midpoint,
            Self::Center => arc_ui::SnapKind::Center,
            Self::Perpendicular => arc_ui::SnapKind::Perpendicular,
            Self::Tangent => arc_ui::SnapKind::Tangent,
            Self::Intersection => arc_ui::SnapKind::Intersection,
            Self::Extension | Self::Face | Self::Meets | Self::Nearest => arc_ui::SnapKind::Nearest,
            Self::Tracking | Self::Direction | Self::Grid => return None,
        })
    }

    /// Whether the marker writes all that [`Self::name`] says. The application then adds no
    /// label of its own; for the other kinds its label stands in the marker's place, as two
    /// names at one point cover each other.
    #[must_use]
    pub fn said_by_marker(self) -> bool {
        matches!(
            self,
            Self::Endpoint
                | Self::Midpoint
                | Self::Center
                | Self::Perpendicular
                | Self::Tangent
                | Self::Intersection
        )
    }

    /// The message of the short name shown at the marker; none for the kinds without one.
    #[must_use]
    pub fn name(self) -> Option<Name> {
        Some(match self {
            Self::Endpoint => Name {
                message_id: "ab-snap-end",
            },
            Self::Corner => Name {
                message_id: "ab-snap-corner",
            },
            Self::Midpoint => Name {
                message_id: "ab-snap-middle",
            },
            Self::Center => Name {
                message_id: "ab-snap-center",
            },
            Self::Perpendicular => Name {
                message_id: "ab-snap-perpendicular",
            },
            Self::Tangent => Name {
                message_id: "ab-snap-tangent",
            },
            Self::Extension => Name {
                message_id: "ab-snap-extension",
            },
            Self::Intersection => Name {
                message_id: "ab-snap-crossing",
            },
            Self::Face => Name {
                message_id: "ab-snap-face",
            },
            Self::Meets => Name {
                message_id: "ab-snap-line",
            },
            Self::Nearest => Name {
                message_id: "ab-snap-line",
            },
            Self::Tracking | Self::Direction | Self::Grid => return None,
        })
    }
}

/// A face of a wall as an edge to snap on, with the baseline a wall end put on it lands on.
#[derive(Debug, Clone, Copy)]
pub struct Face {
    /// The face.
    pub line: [P; 2],
    /// The wall's baseline.
    pub axis: [P; 2],
}

/// The segment as a face of the straight wall `wall`, when it lies on one.
#[must_use]
pub fn face_of(wall: &Wall, line: [P; 2]) -> Option<Face> {
    let length = wall.chord();
    if wall.is_arc() || length <= 0.0 {
        return None;
    }
    let n = [
        -(wall.end[1] - wall.start[1]) / length,
        (wall.end[0] - wall.start[0]) / length,
    ];
    let off = |p: P| (p[0] - wall.start[0]) * n[0] + (p[1] - wall.start[1]) * n[1];
    let (low, high) = wall.extent();
    [low, high]
        .into_iter()
        .any(|side| line.iter().all(|p| (off(*p) - side).abs() < 1.0e-6))
        .then_some(Face {
            line,
            axis: [wall.start, wall.end],
        })
}

/// The name of the wall of the level at `elevation` whose baseline or face the point `at` is on;
/// of several in reach, the nearest.
#[must_use]
pub fn wall_named(snapshot: &Snapshot, at: P, elevation: Option<f64>) -> Option<String> {
    spatial::objects(snapshot, WALL)
        .iter()
        // Walls stacked on other levels share their plan place, not their name.
        .filter(|o| {
            let level = o
                .header
                .owner
                .and_then(|s| spatial::get(snapshot, s))
                .map(|s| spatial::storey_elevation(snapshot, &s));
            elevation
                .zip(level)
                .is_none_or(|(a, b)| (a - b).abs() < 1.0e-6)
        })
        .filter_map(|o| {
            let wall = Wall::from_values(&o.values)?;
            let off = dist(wall.point_at(wall.distance_of(at)), at);
            // How far from the baseline or from a face, whichever the point is on.
            let apart = off.min((off - wall.thickness / 2.0).abs());
            (off <= wall.thickness).then_some((apart, o))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .and_then(|(_, o)| {
            archbuilder_model::types::text(&o.values, archbuilder_model::types::wall::NAME)
                .map(str::to_owned)
        })
}

/// A snapped point.
#[derive(Debug, Clone, PartialEq)]
pub struct Snapped {
    /// The point, project coordinates.
    pub point: P,
    /// What it lies on.
    pub kind: Kind,
    /// The tracking lines to draw, each from the end point that tracks to the point.
    pub guides: Vec<[P; 2]>,
    /// The angle in degrees when the point is on a direction from the segment's start.
    pub degrees: Option<i32>,
}

/// The walls as the snap reads them: straight ones by baseline, curved ones by arc, the faces
/// of the straight ones and every end.
#[derive(Debug, Default, Clone)]
pub struct Scene {
    /// The baselines of the straight walls (and other straight lines that attract like them).
    pub walls: Vec<[P; 2]>,
    /// The curved walls.
    pub arcs: Vec<Wall>,
    /// The faces of the straight walls.
    pub faces: Vec<Face>,
    /// The end points.
    pub ends: Vec<P>,
    /// The corners of the columns.
    pub corners: Vec<P>,
    /// The centers of the columns.
    pub column_centers: Vec<P>,
    /// The edges of columns, floors and roofs.
    pub edges: Vec<[P; 2]>,
    /// The corners of floors and roofs.
    pub edge_ends: Vec<P>,
}

impl Scene {
    /// The scene of `walls`.
    pub fn of(walls: impl IntoIterator<Item = Wall>) -> Self {
        let mut scene = Self::default();
        for wall in walls {
            scene.ends.extend([wall.start, wall.end]);
            if wall.is_arc() {
                scene.arcs.push(wall);
                continue;
            }
            let axis = [wall.start, wall.end];
            scene.walls.push(axis);
            let length = wall.chord();
            if length <= 0.0 {
                continue;
            }
            let n = [
                -(wall.end[1] - wall.start[1]) / length,
                (wall.end[0] - wall.start[0]) / length,
            ];
            let (low, high) = wall.extent();
            for side in [low, high] {
                let line = axis.map(|p| [p[0] + n[0] * side, p[1] + n[1] * side]);
                scene.faces.push(Face { line, axis });
            }
        }
        scene
    }

    /// The scene of `storey` as it is drawn: walls, columns, floors and roofs. What `unseen`
    /// (sorted) names attracts nothing. The walls in reach of `pointer` have the faces their joins
    /// leave; the others are too far for their faces to matter, and so are the columns and the
    /// lines of an underlay or a link beyond their reach.
    #[must_use]
    pub fn of_storey(
        snapshot: &Snapshot,
        storey: ObjectId,
        unseen: &[ObjectId],
        pointer: P,
        pixels_per_unit: Option<f64>,
    ) -> Self {
        let walls: Vec<(std::sync::Arc<arc_doc::Object>, Wall)> = spatial::walls(snapshot, storey)
            .into_iter()
            .filter(|o| unseen.binary_search(&o.id).is_err())
            .filter_map(|o| Wall::from_values(&o.values).map(|w| (o, w)))
            .collect();
        let mut scene = Self::of(walls.iter().map(|(_, w)| *w));
        let reach = pixels_per_unit.map_or(0.0, |s| (APERTURE_PIXELS + HOLD_PIXELS) / s);
        scene.faces.clear();
        for (object, wall) in &walls {
            let on = wall.point_at(wall.distance_of(pointer));
            if wall.is_arc() || dist(on, pointer) > wall.thickness + reach {
                continue;
            }
            for ring in cleanup::wall_outline(snapshot, object) {
                let closed = ring.iter().zip(ring.iter().cycle().skip(1));
                scene
                    .faces
                    .extend(closed.filter_map(|(a, b)| face_of(wall, [*a, *b])));
            }
        }
        // A column attracts only near the pointer, so the others are not outlined.
        let near = |values: &[Option<arc_doc::Value>]| {
            archbuilder_model::structural::anchors(COLUMN, values)
                .iter()
                .any(|a| dist(*a, pointer) <= COLUMN_REACH + reach)
        };
        // shortcut: outlined again on every pointer move; cache with the scene if it shows.
        for key in [COLUMN, FLOOR, ROOF] {
            for body in spatial::children(snapshot, key, storey)
                .iter()
                .filter(|o| unseen.binary_search(&o.id).is_err())
                .filter(|o| key != COLUMN || near(&o.values))
                .take(MAX_BODIES)
            {
                scene.add_body(snapshot, key, body.id);
            }
        }
        let mut lines = archbuilder_model::underlay::segments_near(
            snapshot,
            storey,
            unseen,
            (pointer, reach),
            MAX_NEAR,
        );
        if let Some(level) =
            spatial::get(snapshot, storey).map(|s| spatial::storey_elevation(snapshot, &s))
        {
            lines.extend(archbuilder_model::link::segments_near(
                snapshot,
                level,
                unseen,
                (pointer, reach),
                MAX_NEAR,
            ));
            lines.extend(crate::cloud_view::lines_near(
                snapshot, level, unseen, pointer,
            ));
        }
        for line in lines {
            scene.edges.push(line);
            scene.edge_ends.extend(line);
        }
        scene
    }

    /// The outline of a column, floor or roof: its corners and edges, and a column's center.
    fn add_body(&mut self, snapshot: &Snapshot, key: &str, id: ObjectId) {
        for line in archbuilder_model::pick::outline(snapshot, &[], id) {
            let ring: Vec<P> = line.iter().map(|p| [p[0], p[1]]).collect();
            self.edges.extend(
                ring.windows(2)
                    .filter_map(|w| Some([*w.first()?, *w.get(1)?])),
            );
            let Some(&first) = ring.first() else {
                continue;
            };
            if key != COLUMN {
                self.edge_ends.extend(ring);
                continue;
            }
            let (low, high) = ring.iter().fold((first, first), |(low, high), p| {
                (
                    [low[0].min(p[0]), low[1].min(p[1])],
                    [high[0].max(p[0]), high[1].max(p[1])],
                )
            });
            let center = [(low[0] + high[0]) / 2.0, (low[1] + high[1]) / 2.0];
            // The top and the bottom outline lie on each other in plan.
            if !self.column_centers.contains(&center) {
                self.column_centers.push(center);
                self.corners.extend(ring);
            }
        }
    }

    /// An input on this scene: its ends, walls, arcs, faces and columns.
    #[must_use]
    pub fn input<'a>(
        &'a self,
        pointer: P,
        pixels_per_unit: Option<f64>,
        from: Option<P>,
    ) -> Input<'a> {
        let mut input = Input::new(pointer, pixels_per_unit, &self.ends, &self.walls, from);
        input.arcs = &self.arcs;
        input.faces = &self.faces;
        input.corners = &self.corners;
        input.column_centers = &self.column_centers;
        input.edges = &self.edges;
        input.edge_ends = &self.edge_ends;
        input
    }
}

/// What the session adds to a scene: the settings and what was pointed at before.
#[derive(Debug, Clone, Copy)]
pub struct Session<'a> {
    /// The grid step in meters.
    pub grid: f64,
    /// Grid and reference lines.
    pub datums: &'a [[P; 2]],
    /// Their crossings.
    pub datum_points: &'a [P],
    /// The points the pointer rested on.
    pub rested: &'a [P],
    /// The point snapped to last.
    pub held: Option<P>,
    /// The candidates stepped past with the next and previous keys.
    pub skip: i32,
    /// What the view does not show, sorted: nothing of it attracts the pointer.
    pub unseen: &'a [ObjectId],
}

impl<'a> Session<'a> {
    /// Sets these on `input`; the tracked points are the caller's.
    pub fn apply(&self, input: &mut Input<'a>) {
        input.grid = self.grid;
        input.datums = self.datums;
        input.datum_points = self.datum_points;
        input.held = self.held;
        input.skip = self.skip;
    }
}

/// How long the pointer stays on a point before it counts as rested on.
pub const REST: std::time::Duration = std::time::Duration::from_millis(400);
/// The most rested points that throw guides.
pub const MAX_RESTED: usize = 3;

/// The points the pointer rested on.
#[derive(Debug, Default)]
pub struct Rested {
    on: Option<(P, std::time::Instant)>,
    points: Vec<P>,
}

impl Rested {
    /// Notes that the pointer is snapped to the point `at` (none: to no point) at `now`.
    pub fn note(&mut self, at: Option<P>, now: std::time::Instant) {
        if let Some((point, since)) = self.on
            && now.saturating_duration_since(since) >= REST
            && !self.points.contains(&point)
        {
            self.points.push(point);
            if self.points.len() > MAX_RESTED {
                self.points.remove(0);
            }
        }
        if at != self.on.map(|(p, _)| p) {
            self.on = at.map(|p| (p, now));
        }
    }

    /// The rested points, the oldest first.
    #[must_use]
    pub fn points(&self) -> &[P] {
        &self.points
    }

    /// Forgets them: the gesture or the tool ended.
    pub fn clear(&mut self) {
        *self = Self::default();
    }
}

/// What the snap reads.
pub struct Input<'a> {
    /// The pointer on the plane.
    pub pointer: P,
    /// The scale, in screen pixels per meter; `None` when unknown (nothing but exact points).
    pub pixels_per_unit: Option<f64>,
    /// The end points that attract: the chain's start, the walls' ends, the origin.
    pub ends: &'a [P],
    /// The baselines of the straight walls.
    pub walls: &'a [[P; 2]],
    /// The curved walls, met on their arcs.
    pub arcs: &'a [Wall],
    /// The faces of the walls; their ends are corners.
    pub faces: &'a [Face],
    /// Corners that are no wall's faces (columns).
    pub corners: &'a [P],
    /// The centers of columns.
    pub column_centers: &'a [P],
    /// The edges of columns, floors and roofs, which no wall end lands behind.
    pub edges: &'a [[P; 2]],
    /// The corners of floors and roofs.
    pub edge_ends: &'a [P],
    /// The points that throw horizontal and vertical guides: the start of the gesture, the fixed
    /// end and the points the pointer rested on.
    pub tracked: &'a [P],
    /// Whether the point is a wall's end: it prefers ends to corners and lands on baselines.
    pub axis_end: bool,
    /// The point the pointer snapped to last, which holds on to it.
    pub held: Option<P>,
    /// A point whose direction from the segment's start is kept (Shift).
    pub keep: Option<P>,
    /// How many candidates to step past (negative: back), for the next and previous keys.
    pub skip: i32,
    /// The start of the segment being placed, when there is one.
    pub from: Option<P>,
    /// The centers of the rooms.
    pub centers: &'a [P],
    /// The step of the fine grid, in meters ([`GRID`] by default).
    pub grid: f64,
    /// Whether the pointer snaps to points and guide lines; off leaves directions and the grid.
    pub object_snaps: bool,
    /// The segments of the grid lines and snapping reference planes ([`archbuilder_model::datum`]).
    pub datums: &'a [[P; 2]],
    /// The ends and crossings of those lines, which attract like end points.
    pub datum_points: &'a [P],
    /// A grid crossing of the shown work plane near the pointer: where it lands when no object
    /// and no direction holds it.
    pub crossing: Option<P>,
}

impl<'a> Input<'a> {
    /// An input with the default grid, snapping on and no room centers.
    #[must_use]
    pub fn new(
        pointer: P,
        pixels_per_unit: Option<f64>,
        ends: &'a [P],
        walls: &'a [[P; 2]],
        from: Option<P>,
    ) -> Self {
        Self {
            pointer,
            pixels_per_unit,
            ends,
            walls,
            arcs: &[],
            faces: &[],
            corners: &[],
            column_centers: &[],
            edges: &[],
            edge_ends: &[],
            tracked: &[],
            axis_end: true,
            held: None,
            keep: None,
            skip: 0,
            from,
            centers: &[],
            grid: GRID,
            object_snaps: true,
            datums: &[],
            datum_points: &[],
            crossing: None,
        }
    }
}

/// The area-weighted center of a polygon; `None` for fewer than three points or no area.
#[must_use]
pub fn centroid(polygon: &[P]) -> Option<P> {
    if polygon.len() < 3 {
        return None;
    }
    let (mut area, mut cx, mut cy) = (0.0, 0.0, 0.0);
    for (i, a) in polygon.iter().enumerate() {
        let b = polygon.get((i + 1) % polygon.len())?;
        let cross = a[0] * b[1] - b[0] * a[1];
        area += cross;
        cx += (a[0] + b[0]) * cross;
        cy += (a[1] + b[1]) * cross;
    }
    (area.abs() > 1.0e-12).then(|| [cx / (3.0 * area), cy / (3.0 * area)])
}

/// A guide line: a point on it, its unit direction, the point that tracks it, and the angle.
#[derive(Clone, Copy)]
struct Guide {
    at: P,
    dir: P,
    tracker: Option<P>,
    degrees: Option<i32>,
}

impl Guide {
    fn axis(self) -> Option<bool> {
        // `Some(true)` for a horizontal line, `Some(false)` for a vertical one.
        if self.dir[1] == 0.0 {
            Some(true)
        } else if self.dir[0] == 0.0 {
            Some(false)
        } else {
            None
        }
    }
}

/// `to` moved onto the nearest 15 degree direction from `from` when the pointer is within the
/// window of one: the unit direction and the angle in degrees.
fn direction(from: P, to: P) -> Option<(P, i32)> {
    let (dx, dy) = (to[0] - from[0], to[1] - from[1]);
    if dx.hypot(dy) < GRID {
        return None;
    }
    let degrees = dy.atan2(dx).to_degrees();
    let step = (degrees / 15.0).round();
    if (degrees - step * 15.0).abs() > ANGLE_WINDOW {
        return None;
    }
    #[allow(
        clippy::cast_possible_truncation,
        reason = "a whole number from -12 to 12"
    )]
    let k = (step as i32).rem_euclid(24);
    let dir = match k {
        0 => [1.0, 0.0],
        6 => [0.0, 1.0],
        12 => [-1.0, 0.0],
        18 => [0.0, -1.0],
        _ => {
            let r = (f64::from(k) * 15.0).to_radians();
            [r.cos(), r.sin()]
        }
    };
    Some((dir, k * 15))
}

/// The point where two lines meet; the coordinate of an axis-aligned line is kept exactly.
fn meet(a: &Guide, b: &Guide) -> Option<P> {
    match (a.axis(), b.axis()) {
        (Some(true), Some(false)) => return Some([b.at[0], a.at[1]]),
        (Some(false), Some(true)) => return Some([a.at[0], b.at[1]]),
        (Some(x), Some(y)) if x == y => return None,
        _ => {}
    }
    let c = a.dir[0] * b.dir[1] - a.dir[1] * b.dir[0];
    if c.abs() < 1e-9 {
        return None;
    }
    let d = [b.at[0] - a.at[0], b.at[1] - a.at[1]];
    let t = (d[0] * b.dir[1] - d[1] * b.dir[0]) / c;
    let mut p = [a.at[0] + a.dir[0] * t, a.at[1] + a.dir[1] * t];
    for g in [a, b] {
        match g.axis() {
            Some(true) => p[1] = g.at[1],
            Some(false) => p[0] = g.at[0],
            None => {}
        }
    }
    Some(p)
}

fn dist(a: P, b: P) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// The point of the line through `seg` nearest to `p`, and how far along `seg` it lies (0 at the
/// start, 1 at the end).
fn project(seg: &[P; 2], p: P) -> Option<(f64, P)> {
    let d = [seg[1][0] - seg[0][0], seg[1][1] - seg[0][1]];
    let len2 = d[0] * d[0] + d[1] * d[1];
    if len2 <= 0.0 {
        return None;
    }
    let t = ((p[0] - seg[0][0]) * d[0] + (p[1] - seg[0][1]) * d[1]) / len2;
    Some((t, [seg[0][0] + d[0] * t, seg[0][1] + d[1] * t]))
}

/// The nearest point of the segment to `p`, with its distance, strictly inside the segment.
fn nearest_on(seg: &[P; 2], p: P) -> Option<(f64, P)> {
    let (t, q) = project(seg, p)?;
    (t > 0.0 && t < 1.0).then(|| (dist(p, q), q))
}

/// The nearest point of an arc wall's baseline to `p`, strictly inside it.
fn nearest_on_arc(wall: &Wall, p: P) -> Option<P> {
    let d = wall.distance_of(p);
    (d > 0.0 && d < wall.length()).then(|| wall.point_at(d))
}

/// Where the line through `at` along `dir` meets the arc of `wall`.
fn line_meets_arc(at: P, dir: P, wall: &Wall) -> Vec<P> {
    let Some(arc) = wall.arc() else {
        return Vec::new();
    };
    let f = [at[0] - arc.center[0], at[1] - arc.center[1]];
    let b = f[0] * dir[0] + f[1] * dir[1];
    let c = f[0] * f[0] + f[1] * f[1] - arc.radius * arc.radius;
    let root = (b * b - c).sqrt();
    if root.is_nan() {
        return Vec::new();
    }
    [-b - root, -b + root]
        .into_iter()
        .map(|t| [at[0] + dir[0] * t, at[1] + dir[1] * t])
        .filter(|q| dist(wall.point_at(wall.distance_of(*q)), *q) < 1.0e-6)
        .collect()
}

/// Where the lines from `from` touch the circle of `wall`, on the wall.
fn tangents(from: P, wall: &Wall) -> Vec<P> {
    let Some(arc) = wall.arc() else {
        return Vec::new();
    };
    let apart = dist(from, arc.center);
    if apart <= arc.radius {
        return Vec::new();
    }
    let toward = (from[1] - arc.center[1]).atan2(from[0] - arc.center[0]);
    let off = (arc.radius / apart).acos();
    [toward - off, toward + off]
        .into_iter()
        .map(|a| {
            [
                arc.center[0] + arc.radius * a.cos(),
                arc.center[1] + arc.radius * a.sin(),
            ]
        })
        .filter(|q| dist(wall.point_at(wall.distance_of(*q)), *q) < 1.0e-6)
        .collect()
}

/// A candidate point.
struct Candidate {
    class: u8,
    /// 0 for the kind of point that wins among near ends and corners.
    rank: u8,
    away: f64,
    snapped: Snapped,
    /// The baseline a wall end put here lands on.
    axis: Option<[P; 2]>,
    /// Whether the point held last is this one, or lies on the line it is on.
    held: bool,
}

/// The candidates within reach of the pointer.
struct Found<'a> {
    input: &'a Input<'a>,
    /// Model units per logical point; 0 without a scale, when only exact points are in reach.
    point: f64,
    list: Vec<Candidate>,
    /// Whether the candidates offered now lie on the line of the point held last.
    on_held_line: bool,
}

impl Found<'_> {
    fn reach(&self, class: u8) -> f64 {
        self.point
            * match class {
                1 => APERTURE_PIXELS,
                2 => CROSSING_PIXELS,
                _ => NEAR_PIXELS,
            }
    }

    fn offer(&mut self, class: u8, at: P, kind: Kind) {
        self.offer_with(class, at, kind, Vec::new(), None, None);
    }

    fn offer_with(
        &mut self,
        class: u8,
        at: P,
        kind: Kind,
        guides: Vec<[P; 2]>,
        degrees: Option<i32>,
        axis: Option<[P; 2]>,
    ) {
        let away = dist(at, self.input.pointer);
        let landed = axis
            .filter(|_| self.input.axis_end)
            .and_then(|a| project(&a, at))
            .map_or(at, |(_, q)| q);
        let held = self.on_held_line
            || self
                .input
                .held
                .is_some_and(|h| dist(h, at) < 1.0e-9 || dist(h, landed) < 1.0e-9);
        let slack = if held { HOLD_PIXELS * self.point } else { 0.0 };
        if away > self.reach(class) + slack {
            return;
        }
        let preferred = if self.input.axis_end {
            Kind::Endpoint
        } else {
            Kind::Corner
        };
        let rank = u8::from(!(class == 1 && kind == preferred && away <= NEAR_PIXELS * self.point));
        self.list.push(Candidate {
            class,
            rank,
            away,
            snapped: Snapped {
                point: at,
                kind,
                guides,
                degrees,
            },
            axis,
            held,
        });
    }
}

/// The edges with their baselines: walls, grid and reference lines, faces.
fn edges<'a>(input: &'a Input<'a>) -> impl Iterator<Item = ([P; 2], Option<[P; 2]>)> + 'a {
    let lines = input.walls.iter().chain(input.datums).map(|w| (*w, None));
    lines
        .chain(input.faces.iter().map(|f| (f.line, Some(f.axis))))
        .chain(input.edges.iter().map(|e| (*e, None)))
}

/// The guide lines: through the tracked points near the pointer.
fn tracking(input: &Input<'_>, reach: f64) -> Vec<Guide> {
    let p = input.pointer;
    let mut out: Vec<Guide> = Vec::new();
    for e in input.tracked.iter().take(MAX_TRACKED) {
        for (dir, off) in [([1.0, 0.0], p[1] - e[1]), ([0.0, 1.0], p[0] - e[0])] {
            let guide = Guide {
                at: *e,
                dir,
                tracker: Some(*e),
                degrees: None,
            };
            let same = |h: &Guide| guide.axis() == h.axis() && meet_offset(h, *e) < 1.0e-9;
            if off.abs() <= reach && !out.iter().any(same) {
                out.push(guide);
            }
        }
    }
    out
}

/// How far `p` lies from an axis-aligned guide.
fn meet_offset(g: &Guide, p: P) -> f64 {
    (g.at[0] - p[0]).abs() * g.dir[1].abs() + (g.at[1] - p[1]).abs() * g.dir[0].abs()
}

fn drawn(with: &[&Guide], at: P) -> Vec<[P; 2]> {
    with.iter()
        .filter_map(|g| g.tracker.map(|t| [t, at]))
        .collect()
}

fn halfway([a, b]: [P; 2]) -> P {
    [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0]
}

/// Classes 1 to 3: the points of the model.
fn points(found: &mut Found<'_>) {
    let input = found.input;
    for e in input.ends {
        found.offer(1, *e, Kind::Endpoint);
    }
    for e in input.datum_points {
        found.offer(1, *e, Kind::Intersection);
    }
    for face in input.faces {
        for e in face.line {
            found.offer_with(1, e, Kind::Corner, Vec::new(), None, Some(face.axis));
        }
        let middle = halfway(face.line);
        found.offer_with(3, middle, Kind::Midpoint, Vec::new(), None, Some(face.axis));
    }
    for e in input.edge_ends {
        found.offer(2, *e, Kind::Corner);
    }
    for edge in input.edges {
        found.offer(3, halfway(*edge), Kind::Midpoint);
    }
    for e in input.corners {
        found.offer(1, *e, Kind::Corner);
    }
    for e in input.column_centers {
        found.offer(1, *e, Kind::Center);
    }
    for w in input.walls {
        found.offer(3, halfway(*w), Kind::Midpoint);
    }
    for wall in input.arcs {
        found.offer(3, wall.point_at(wall.length() / 2.0), Kind::Midpoint);
        if let Some(arc) = wall.arc() {
            found.offer(3, arc.center, Kind::Center);
        }
    }
    for c in input.centers {
        found.offer(3, *c, Kind::Center);
    }
}

/// Classes 2 and 6: crossings of edges and guides, and single guides.
fn crossings(found: &mut Found<'_>, guides: &[Guide], ray: Option<&Guide>) {
    let input = found.input;
    let p = input.pointer;
    let reach = found.reach(2);
    let near: Vec<([P; 2], Option<[P; 2]>)> = edges(input)
        .filter(|(seg, _)| {
            project(seg, p)
                .is_some_and(|(t, q)| (-1.0e-9..=1.0 + 1.0e-9).contains(&t) && dist(p, q) <= reach)
        })
        .take(MAX_NEAR)
        .collect();
    let line_of = |seg: &[P; 2]| {
        let len = dist(seg[0], seg[1]);
        Guide {
            at: seg[0],
            dir: [(seg[1][0] - seg[0][0]) / len, (seg[1][1] - seg[0][1]) / len],
            tracker: None,
            degrees: None,
        }
    };
    let on = |seg: &[P; 2], at: P| {
        project(seg, at)
            .is_some_and(|(t, q)| (-1.0e-9..=1.0 + 1.0e-9).contains(&t) && dist(at, q) < 1.0e-6)
    };
    for (i, (a, axis)) in near.iter().enumerate() {
        for (b, _) in near.iter().skip(i + 1) {
            if let Some(at) = meet(&line_of(a), &line_of(b))
                && on(a, at)
                && on(b, at)
            {
                found.offer_with(2, at, Kind::Intersection, Vec::new(), None, *axis);
            }
        }
        for wall in input.arcs {
            let line = line_of(a);
            for at in line_meets_arc(line.at, line.dir, wall) {
                if on(a, at) {
                    found.offer(2, at, Kind::Intersection);
                }
            }
        }
    }
    for (i, a) in guides.iter().enumerate() {
        for b in guides.iter().skip(i + 1).chain(ray) {
            if let Some(at) = meet(a, b) {
                let shown = drawn(&[a, b], at);
                found.offer_with(2, at, Kind::Intersection, shown, b.degrees, None);
            }
        }
        for (seg, axis) in &near {
            if let Some(at) = meet(a, &line_of(seg))
                && on(seg, at)
            {
                found.offer_with(2, at, Kind::Intersection, drawn(&[a], at), None, *axis);
            }
        }
        for wall in input.arcs {
            for at in line_meets_arc(a.at, a.dir, wall) {
                found.offer_with(2, at, Kind::Intersection, drawn(&[a], at), None, None);
            }
        }
    }
    // The direction from the start meeting an edge is one of the start's own snaps.
    if let Some(g) = ray {
        for (seg, axis) in &near {
            if let Some(at) = meet(g, &line_of(seg))
                && on(seg, at)
            {
                found.offer_with(4, at, Kind::Intersection, Vec::new(), g.degrees, *axis);
            }
        }
        for wall in input.arcs {
            for at in line_meets_arc(g.at, g.dir, wall) {
                found.offer_with(4, at, Kind::Intersection, Vec::new(), g.degrees, None);
            }
        }
    }
}

/// Class 4: what follows from the start of the gesture.
fn from_start(found: &mut Found<'_>, from: P) {
    let input = found.input;
    for w in input.walls {
        if let Some((_, q)) = nearest_on(w, from) {
            found.offer(4, q, Kind::Perpendicular);
        }
        // A wall that ends at the start carries on past that end.
        let beyond = |t: f64| {
            (dist(w[1], from) < 1.0e-6 && t > 1.0) || (dist(w[0], from) < 1.0e-6 && t < 0.0)
        };
        if let Some((t, q)) = project(w, input.pointer)
            && beyond(t)
        {
            found.offer(4, q, Kind::Extension);
        }
    }
    for wall in input.arcs {
        if let Some(q) = nearest_on_arc(wall, from) {
            found.offer(4, q, Kind::Perpendicular);
        }
        for q in tangents(from, wall) {
            found.offer(4, q, Kind::Tangent);
        }
    }
}

/// Class 5: on a baseline, a grid line, a face or an edge.
fn lines(found: &mut Found<'_>) {
    let input = found.input;
    let p = input.pointer;
    let baselines = input.walls.len();
    let step = input.pixels_per_unit.and_then(major_step);
    let reach = NEAR_PIXELS * found.point;
    let grid = Some(input.grid).filter(|g| g.is_finite() && *g > 0.0);
    let grid = grid.unwrap_or(GRID);
    for (k, (seg, face_axis)) in edges(input).enumerate() {
        if let Some((_, q)) = nearest_on(&seg, p) {
            let q = on_grid(&seg, q, |v| round_coordinate(v, step, reach, grid));
            let kind = if face_axis.is_some() {
                Kind::Face
            } else {
                Kind::Nearest
            };
            // A wall end put on a center line meets that wall as one put on a face does.
            let axis = face_axis.or_else(|| (k < baselines).then_some(seg));
            found.on_held_line = input
                .held
                .is_some_and(|h| nearest_on(&seg, h).is_some_and(|(d, _)| d < 1.0e-9));
            found.offer_with(5, q, kind, Vec::new(), None, axis);
        }
    }
    found.on_held_line = false;
    for wall in input.arcs {
        if let Some(q) = nearest_on_arc(wall, p) {
            found.offer(5, q, Kind::Nearest);
        }
    }
}

/// `q` of the segment `seg`, moved along it onto the grid by `round`: the coordinate along an
/// axis, else the distance from the segment's start.
fn on_grid(seg: &[P; 2], q: P, round: impl Fn(f64) -> f64) -> P {
    let [a, b] = *seg;
    let within = |v: f64, k: usize| v.clamp(a[k].min(b[k]), a[k].max(b[k]));
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    if dy.abs() < 1.0e-9 {
        [within(round(q[0]), 0), q[1]]
    } else if dx.abs() < 1.0e-9 {
        [q[0], within(round(q[1]), 1)]
    } else {
        let length = dx.hypot(dy);
        let t = round((q[0] - a[0]).hypot(q[1] - a[1])).min(length) / length;
        [a[0] + dx * t, a[1] + dy * t]
    }
}

/// The coarse grid step for a scale: the smallest of 1, 2, 5, 10, ... meters that is at least
/// four apertures wide on the screen, so the grid does not catch the whole plane.
fn major_step(pixels_per_unit: f64) -> Option<f64> {
    if !(pixels_per_unit.is_finite() && pixels_per_unit > 0.0) {
        return None;
    }
    let mut decade = 1.0e-2;
    for _ in 0..12 {
        for m in [1.0, 2.0, 5.0] {
            let step = decade * m;
            if step * pixels_per_unit >= 4.0 * APERTURE_PIXELS {
                return Some(step);
            }
        }
        decade *= 10.0;
    }
    None
}

/// A coordinate on the coarse grid when within `reach` of one of its lines, else on the 10 mm
/// grid.
fn round_coordinate(v: f64, step: Option<f64>, reach: f64, grid: f64) -> f64 {
    if let Some(step) = step {
        let r = (v / step).round() * step;
        if (r - v).abs() <= reach {
            return r;
        }
    }
    (v / grid).round() * grid
}

/// Where the pointer lands; `None` for a pointer that is not a finite point.
#[must_use]
#[allow(
    clippy::too_many_lines,
    reason = "the kinds of snaps, one after another"
)]
pub fn snap(input: &Input<'_>) -> Option<Snapped> {
    let p = input.pointer;
    if !(p[0].is_finite() && p[1].is_finite()) {
        return None;
    }
    let point = input.pixels_per_unit.map_or(0.0, |s| 1.0 / s);
    let reach = NEAR_PIXELS * point;
    let step = input.pixels_per_unit.and_then(major_step);
    let grid = if input.grid.is_finite() && input.grid > 0.0 {
        input.grid
    } else {
        GRID
    };
    let mut found = Found {
        input,
        point,
        list: Vec::new(),
        on_held_line: false,
    };
    // A direction also has to be near: a few degrees are many points on a long segment.
    let ray = input.from.and_then(|from| {
        direction(from, p)
            .filter(|(dir, _)| {
                (dir[0] * (p[1] - from[1]) - dir[1] * (p[0] - from[0])).abs() <= reach
            })
            .map(|(dir, degrees)| (from, dir, degrees))
    });
    let ray_guide = ray.map(|(from, dir, degrees)| Guide {
        at: from,
        dir,
        tracker: None,
        degrees: Some(degrees),
    });
    if input.object_snaps {
        let mut guides = tracking(input, reach);
        // A tracking line that runs the same way as the direction is no help.
        if let Some(g) = &ray_guide {
            guides.retain(|h| h.axis() != g.axis());
        }
        points(&mut found);
        crossings(&mut found, &guides, ray_guide.as_ref());
        if let Some(from) = input.from {
            from_start(&mut found, from);
        }
        lines(&mut found);
        if ray_guide.is_none()
            && let Some(g) = guides
                .iter()
                .min_by(|a, b| meet_offset(a, p).total_cmp(&meet_offset(b, p)))
            && let Some(horizontal) = g.axis()
        {
            let at = if horizontal {
                [round_coordinate(p[0], step, reach, grid), g.at[1]]
            } else {
                [g.at[0], round_coordinate(p[1], step, reach, grid)]
            };
            found.offer_with(6, at, Kind::Tracking, drawn(&[g], at), None, None);
        }
    }
    // The direction from the start; along an axis the coordinate on the grid, else the length on
    // the 10 mm grid. It and the grid are where the pointer lands when nothing else is near, so
    // they are not held to a reach.
    let free = match ray {
        Some((from, dir, degrees)) => {
            let at = match (dir[0] == 0.0, dir[1] == 0.0) {
                (_, true) => [round_coordinate(p[0], step, reach, grid), from[1]],
                (true, _) => [from[0], round_coordinate(p[1], step, reach, grid)],
                _ => {
                    let t = (p[0] - from[0]) * dir[0] + (p[1] - from[1]) * dir[1];
                    let t = (t / grid).round() * grid;
                    [from[0] + dir[0] * t, from[1] + dir[1] * t]
                }
            };
            Snapped {
                point: at,
                kind: Kind::Direction,
                guides: Vec::new(),
                degrees: Some(degrees),
            }
        }
        None => Snapped {
            point: input.crossing.unwrap_or_else(|| {
                [
                    round_coordinate(p[0], step, reach, grid),
                    round_coordinate(p[1], step, reach, grid),
                ]
            }),
            kind: Kind::Grid,
            guides: Vec::new(),
            degrees: None,
        },
    };
    let mut snapped = choose(found, free);
    // A kept direction is never overruled: what was found is projected onto it.
    if let (Some(from), Some(keep)) = (input.from, input.keep)
        && let Some((_, q)) = project(&[from, keep], snapped.point)
        && dist(q, snapped.point) > 1.0e-9
    {
        let mut guides = vec![[from, q]];
        guides.extend(snapped.kind.marker().map(|_| [snapped.point, q]));
        snapped = Snapped {
            point: q,
            kind: Kind::Direction,
            guides,
            degrees: None,
        };
    }
    Some(snapped)
}

/// The candidate that wins: the first class, the preferred kind, the nearest; the held one unless
/// another is clearly better; stepped past as often as asked.
fn choose(mut found: Found<'_>, free: Snapped) -> Snapped {
    let input = found.input;
    found.list.sort_by(|a, b| {
        (a.class, a.rank)
            .cmp(&(b.class, b.rank))
            .then(a.away.total_cmp(&b.away))
    });
    // One candidate per point a click would give, under its most telling name.
    let lands = |c: &Candidate| {
        c.axis
            .filter(|_| input.axis_end)
            .and_then(|a| project(&a, c.snapped.point))
            .map_or(c.snapped.point, |(_, q)| q)
    };
    let mut list: Vec<Candidate> = Vec::new();
    for c in found.list {
        let same = |k: &&mut Candidate| dist(lands(k), lands(&c)) < 1.0e-9;
        if let Some(kept) = list.iter_mut().find(same) {
            kept.held |= c.held;
            // The foot of the perpendicular on a wall that is also hit meets that wall.
            if kept.snapped.kind == Kind::Perpendicular {
                kept.axis = kept.axis.or(c.axis);
            }
            let told = matches!(
                c.snapped.kind,
                Kind::Midpoint | Kind::Center | Kind::Perpendicular | Kind::Tangent
            );
            if kept.snapped.kind == Kind::Intersection && told {
                kept.snapped.kind = c.snapped.kind;
            }
        } else {
            list.push(c);
        }
    }
    // Stepping through the candidates starts from the best one, not from the held one.
    let held = (input.skip == 0)
        .then(|| list.iter().position(|c| c.held))
        .flatten();
    let mut at = 0;
    if let Some(k) = held
        && let (Some(best), Some(old)) = (list.first(), list.get(k))
        && best.class >= old.class
        && best.away + HOLD_PIXELS * found.point >= old.away
    {
        at = k;
    }
    let total = i32::try_from(list.len()).unwrap_or(i32::MAX - 1) + 1;
    let at = i32::try_from(at).unwrap_or(0) + input.skip % total;
    let at = usize::try_from(at.rem_euclid(total)).unwrap_or(0);
    let Some(chosen) = list.into_iter().nth(at) else {
        return free;
    };
    let mut snapped = chosen.snapped;
    if input.axis_end
        && let Some(axis) = chosen.axis
        && let Some((_, q)) = project(&axis, snapped.point)
    {
        // A held or stepped direction is not broken: the end is where it runs into the baseline.
        let along = input.from.zip(input.keep).or_else(|| {
            input
                .from
                .filter(|_| snapped.degrees.is_some())
                .map(|from| (from, snapped.point))
        });
        let near = 4.0 * NEAR_PIXELS * found.point;
        snapped.point = along
            .and_then(|(a, b)| cross([a, b], axis))
            .filter(|x| dist(*x, input.pointer) <= near)
            .unwrap_or(q);
        // With a start point the wall being placed or stretched runs into this one.
        if input.from.is_some() {
            snapped.kind = Kind::Meets;
        }
    }
    snapped
}

/// Where the lines through two segments cross.
fn cross(a: [P; 2], b: [P; 2]) -> Option<P> {
    let line = |[from, to]: [P; 2]| {
        let len = dist(from, to);
        (len > 0.0).then(|| Guide {
            at: from,
            dir: [(to[0] - from[0]) / len, (to[1] - from[1]) / len],
            tracker: None,
            degrees: None,
        })
    };
    meet(&line(a)?, &line(b)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PPU: f64 = 20.0;

    fn at(pointer: P, ends: &[P], walls: &[[P; 2]], from: Option<P>) -> Snapped {
        snap(&Input::new(pointer, Some(PPU), ends, walls, from)).unwrap()
    }

    #[test]
    fn a_crossing_of_the_work_plane_grid_gives_way_to_an_object() {
        let mut input = Input::new([1.1, 0.0], Some(PPU), &[], &[], None);
        input.crossing = Some([1.0, 0.0]);
        assert_eq!(snap(&input).unwrap().point, [1.0, 0.0]);
        input.ends = &[[1.3, 0.0]];
        assert_eq!(snap(&input).unwrap().point, [1.3, 0.0]);
    }

    #[test]
    fn grid_crossings_win_then_grid_lines_are_found_nearest() {
        let lines = [[[0.0, 0.0], [10.0, 0.0]], [[5.0, -5.0], [5.0, 5.0]]];
        let crossings = [[5.0, 0.0]];
        let mut input = Input::new([5.2, 0.1], Some(PPU), &[], &[], None);
        input.datums = &lines;
        input.datum_points = &crossings;
        let s = snap(&input).unwrap();
        assert_eq!((s.point, s.kind), ([5.0, 0.0], Kind::Intersection));
        // Beside the line, not at a crossing: the nearest point of the line.
        let mut input = Input::new([2.0, 0.2], Some(PPU), &[], &[], None);
        input.datums = &lines;
        input.datum_points = &crossings;
        let s = snap(&input).unwrap();
        assert_eq!((s.point, s.kind), ([2.0, 0.0], Kind::Nearest));
    }

    #[test]
    fn four_clicks_a_few_pixels_off_and_the_start_make_an_exact_rectangle() {
        // The scenario of a house closed by the mouse: every click a few pixels off.
        let mut ends = vec![[0.0, 0.0]];
        let mut points: Vec<P> = Vec::new();
        let mut from: Option<P> = None;
        let mut walls: Vec<[P; 2]> = Vec::new();
        for pointer in [
            [-0.04, 0.03],
            [10.15, 0.12],
            [10.09, 6.14],
            [-0.12, 6.07],
            [0.06, 0.2],
        ] {
            let s = at(pointer, &ends, &walls, from);
            if let Some(f) = from {
                walls.push([f, s.point]);
                ends.push(s.point);
            }
            if points.is_empty() {
                ends.push(s.point);
            }
            points.push(s.point);
            from = Some(s.point);
        }
        assert_eq!(
            points,
            [[0.0, 0.0], [10.0, 0.0], [10.0, 6.0], [0.0, 6.0], [0.0, 0.0]]
        );
    }

    #[test]
    fn the_first_point_lands_on_the_origin_or_a_whole_meter() {
        assert_eq!(at([0.3, -0.2], &[[0.0, 0.0]], &[], None).point, [0.0, 0.0]);
        // At this scale the coarse grid is 2 m.
        let s = at([2.1, 4.04], &[], &[], None);
        assert_eq!((s.point, s.kind), ([2.0, 4.0], Kind::Grid));
        // Away from its lines the 10 mm grid applies.
        let s = at([3.3, 5.0], &[], &[], None);
        assert!((s.point[0] - 3.3).abs() < 1e-9 && s.point[1] == 5.0);
    }

    #[test]
    fn a_tracking_line_aligns_with_the_end_it_tracks_and_draws_a_guide() {
        let points = [[1.234, 5.0]];
        let tracked = |pointer: P, from: Option<P>| {
            let mut input = Input::new(pointer, Some(PPU), &points, &[], from);
            input.tracked = &points;
            snap(&input).unwrap()
        };
        let s = tracked([1.3, 9.2], None);
        assert_eq!((s.point[0], s.kind), (1.234, Kind::Tracking));
        assert_eq!(s.guides, vec![[[1.234, 5.0], s.point]]);
        // With the direction from the start: the intersection, exactly aligned.
        let s = tracked([1.3, 2.1], Some([4.0, 2.0]));
        assert_eq!((s.point, s.kind), ([1.234, 2.0], Kind::Intersection));
        // An end that is not tracked throws no guide.
        let s = at([1.3, 9.2], &points, &[], None);
        assert_eq!((s.kind, s.guides.len()), (Kind::Grid, 0));
    }

    #[test]
    fn the_nearest_tracking_line_is_taken_not_the_first() {
        let points = [[1.0, 5.0], [1.2, 8.0]];
        let mut input = Input::new([1.19, 2.0], Some(PPU), &[], &[], None);
        input.tracked = &points;
        assert_eq!(snap(&input).unwrap().point[0], 1.2);
    }

    fn arc_wall() -> Wall {
        // A half circle of radius 2 about (2, 0), over the top from (0, 0) to (4, 0).
        Wall {
            start: [0.0, 0.0],
            end: [4.0, 0.0],
            thickness: 0.2,
            core: [0.0, 0.0],
            height: 3.0,
            base_offset: 0.0,
            location: archbuilder_model::wall::LocationLine::Center,
            start_join: archbuilder_model::wall::JoinStyle::Butt,
            end_join: archbuilder_model::wall::JoinStyle::Butt,
            bulge: -1.0,
            lean: [0.0, 0.0],
        }
    }

    #[test]
    fn a_point_rested_on_is_tracked_and_only_the_last_three_stay() {
        let start = std::time::Instant::now();
        let mut rested = Rested::default();
        rested.note(Some([0.0, 0.0]), start);
        rested.note(Some([1.0, 0.0]), start + REST / 2);
        assert!(rested.points().is_empty(), "passed over");
        for k in 1..6u32 {
            rested.note(Some([f64::from(k) + 1.0, 0.0]), start + REST * 2 * k);
        }
        assert_eq!(rested.points(), [[3.0, 0.0], [4.0, 0.0], [5.0, 0.0]]);
    }

    #[test]
    fn a_curved_wall_is_met_on_its_arc_not_on_its_chord() {
        let arcs = [arc_wall()];
        let on_arc = arcs[0].point_at(arcs[0].length() / 4.0);
        let mut input = Input::new(
            [on_arc[0] + 0.05, on_arc[1] + 0.05],
            Some(PPU),
            &[],
            &[],
            None,
        );
        input.arcs = &arcs;
        let s = snap(&input).unwrap();
        assert_eq!(s.kind, Kind::Nearest);
        assert!(
            (dist(s.point, [2.0, 0.0]) - 2.0).abs() < 1e-9,
            "{:?}",
            s.point
        );
        // The chord is not a wall: nothing there but the center of the arc.
        input.pointer = [1.0, 0.02];
        assert_eq!(snap(&input).unwrap().kind, Kind::Grid);
        input.pointer = [2.05, 0.05];
        let s = snap(&input).unwrap();
        assert_eq!((s.point, s.kind), ([2.0, 0.0], Kind::Center));
    }

    #[test]
    fn a_wall_end_on_a_face_lands_on_the_baseline_and_ends_beat_corners() {
        let faces = [
            Face {
                line: [[0.0, 0.1], [4.0, 0.1]],
                axis: [[0.0, 0.0], [4.0, 0.0]],
            },
            Face {
                line: [[0.0, -0.1], [4.0, -0.1]],
                axis: [[0.0, 0.0], [4.0, 0.0]],
            },
        ];
        let walls = [[[0.0, 0.0], [4.0, 0.0]]];
        let ends = [[0.0, 0.0], [4.0, 0.0]];
        let mut input = Input::new([1.0, 0.22], Some(PPU), &ends, &walls, None);
        input.faces = &faces;
        let s = snap(&input).unwrap();
        assert_eq!((s.point, s.kind), ([1.0, 0.0], Kind::Face));
        // Near the end of the wall, its end wins over the corner that is as near.
        input.pointer = [4.0, 0.08];
        let s = snap(&input).unwrap();
        assert_eq!((s.point, s.kind), ([4.0, 0.0], Kind::Endpoint));
        // Placing something other than an axis takes the corner where it is.
        input.axis_end = false;
        let s = snap(&input).unwrap();
        assert_eq!((s.point, s.kind), ([4.0, 0.1], Kind::Corner));
    }

    #[test]
    fn a14_the_snap_classes_and_their_reach() {
        let scene = Scene::of([Wall {
            end: [5.0, 0.0],
            bulge: 0.0,
            ..arc_wall()
        }]);
        let at = |pointer: P, held: Option<P>| {
            let mut input = scene.input(pointer, Some(100.0), None);
            input.held = held;
            let s = snap(&input).unwrap();
            (s.point, s.kind)
        };
        // 1 point from the face, out of the middle's reach: on the wall, on its baseline.
        assert_eq!(at([2.58, 0.09], None), ([2.58, 0.0], Kind::Face));
        assert_eq!(at([2.55, 0.0], None), ([2.5, 0.0], Kind::Midpoint));
        assert_eq!(at([4.91, 0.0], None), ([5.0, 0.0], Kind::Endpoint));
        // Once on the middle, it holds a little past its reach.
        assert_eq!(
            at([2.57, 0.0], Some([2.5, 0.0])),
            ([2.5, 0.0], Kind::Midpoint)
        );
        assert_eq!(at([2.57, 0.0], None).1, Kind::Nearest);
    }

    #[test]
    fn a15_a_wall_end_on_a_face_meets_that_wall() {
        let scene = Scene::of([Wall {
            end: [5.0, 0.0],
            bulge: 0.0,
            ..arc_wall()
        }]);
        let input = scene.input([2.0, 0.11], Some(100.0), Some([2.0, 3.0]));
        let s = snap(&input).unwrap();
        assert_eq!((s.point, s.kind), ([2.0, 0.0], Kind::Meets));
    }

    #[test]
    fn a_kept_direction_is_not_overruled_by_a_point_beside_it() {
        let ends = [[2.0, 0.2]];
        let mut input = Input::new([2.0, 0.19], Some(PPU), &ends, &[], Some([0.0, 0.0]));
        input.keep = Some([1.0, 0.0]);
        let s = snap(&input).unwrap();
        assert_eq!((s.point, s.kind), ([2.0, 0.0], Kind::Direction));
        assert_eq!(s.guides.len(), 2);
    }

    #[test]
    fn the_held_point_stays_until_another_is_clearly_better_and_keys_step_past_it() {
        // Two ends 0.2 m (4 points) apart.
        let ends = [[0.0, 0.0], [0.2, 0.0]];
        let mut input = Input::new([0.11, 0.0], Some(PPU), &ends, &[], None);
        assert_eq!(snap(&input).unwrap().point, [0.2, 0.0]);
        input.held = Some([0.0, 0.0]);
        assert_eq!(snap(&input).unwrap().point, [0.0, 0.0]);
        input.pointer = [0.19, 0.0];
        assert_eq!(snap(&input).unwrap().point, [0.2, 0.0]);
        input.held = None;
        input.pointer = [0.11, 0.0];
        input.skip = 1;
        assert_eq!(snap(&input).unwrap().point, [0.0, 0.0]);
        // Past the last candidate: the grid; then round again.
        input.skip = 2;
        assert_eq!(snap(&input).unwrap().kind, Kind::Grid);
        input.skip = -1;
        assert_eq!(snap(&input).unwrap().kind, Kind::Grid);
    }

    #[test]
    fn a_point_on_a_baseline_is_a_nearest_point_and_a_direction_meets_it() {
        let wall = [[[0.0, 0.0], [10.0, 0.0]]];
        let s = at([3.3, 0.2], &[[0.0, 0.0], [10.0, 0.0]], &wall, None);
        assert_eq!((s.point[1], s.kind), (0.0, Kind::Nearest));
        // Coming up from a point at x = 4.2: the direction meets the baseline there, which is also
        // the foot of the perpendicular, the stronger name.
        let s = at(
            [4.25, 0.15],
            &[[0.0, 0.0], [10.0, 0.0]],
            &wall,
            Some([4.2, 3.0]),
        );
        assert_eq!((s.point, s.kind), ([4.2, 0.0], Kind::Perpendicular));
    }

    #[test]
    fn an_end_point_beats_everything_and_a_far_pointer_goes_to_the_grid() {
        let ends = [[2.0, 2.0]];
        let s = at([2.2, 2.2], &ends, &[], Some([2.0, 0.0]));
        assert_eq!((s.point, s.kind), ([2.0, 2.0], Kind::Endpoint));
        let s = at([7.4, 3.33], &[], &[], None);
        assert!((s.point[0] - 7.4).abs() < 1e-9 && (s.point[1] - 3.33).abs() < 1e-9);
        assert_eq!(s.kind, Kind::Grid);
    }

    #[test]
    fn a_midpoint_is_exact_and_beats_the_baseline_under_it() {
        let wall = [[[1.0, 2.0], [8.0, 2.0]]];
        // The ends are far; the pointer is a few pixels from the middle, off the line.
        let s = at([4.55, 2.2], &[[1.0, 2.0], [8.0, 2.0]], &wall, None);
        assert_eq!((s.point, s.kind), ([4.5, 2.0], Kind::Midpoint));
        // A skewed baseline's midpoint is the exact mean of its ends.
        let skew = [[[0.1, 0.3], [4.7, 2.9]]];
        let s = at([2.45, 1.7], &[[0.1, 0.3], [4.7, 2.9]], &skew, None);
        assert_eq!(s.kind, Kind::Midpoint);
        assert_eq!(s.point, [(0.1 + 4.7) / 2.0, (0.3 + 2.9) / 2.0]);
    }

    #[test]
    fn the_foot_of_the_perpendicular_from_the_start_is_exact() {
        // From (3, 5) to the baseline y = 1: the foot is (3, 1).
        let wall = [[[0.0, 1.0], [10.0, 1.0]]];
        let s = at(
            [3.1, 1.15],
            &[[0.0, 1.0], [10.0, 1.0]],
            &wall,
            Some([3.0, 5.0]),
        );
        assert_eq!((s.point, s.kind), ([3.0, 1.0], Kind::Perpendicular));
        // A slanted baseline: the foot is the projection, and the vector from the start to it
        // is at right angles to the baseline.
        let slant = [[[0.0, 0.0], [6.0, 3.0]]];
        let from = [1.0, 4.0];
        let foot = {
            let d = [6.0, 3.0];
            let t = (from[0] * d[0] + from[1] * d[1]) / (d[0] * d[0] + d[1] * d[1]);
            [d[0] * t, d[1] * t]
        };
        let s = at(
            [foot[0] + 0.05, foot[1] - 0.05],
            &[[0.0, 0.0], [6.0, 3.0]],
            &slant,
            Some(from),
        );
        assert_eq!((s.point, s.kind), (foot, Kind::Perpendicular));
        let dot = (s.point[0] - from[0]) * 6.0 + (s.point[1] - from[1]) * 3.0;
        assert!(dot.abs() < 1e-12, "{dot}");
    }

    #[test]
    fn a_room_center_snaps_and_the_centroid_is_the_polygon_center() {
        let square = [[0.0, 0.0], [4.0, 0.0], [4.0, 2.0], [0.0, 2.0]];
        let c = centroid(&square).unwrap();
        assert_eq!(c, [2.0, 1.0]);
        let centers = [c];
        let mut input = Input::new([2.1, 1.1], Some(PPU), &[], &[], None);
        input.centers = &centers;
        let s = snap(&input).unwrap();
        assert_eq!((s.point, s.kind), ([2.0, 1.0], Kind::Center));
        assert_eq!(centroid(&[[0.0, 0.0], [1.0, 1.0]]), None);
    }

    #[test]
    fn with_snapping_off_only_directions_and_the_grid_remain_and_the_grid_step_is_a_setting() {
        let wall = [[[0.0, 0.0], [10.0, 0.0]]];
        let mut input = Input::new([4.97, 0.73], Some(PPU), &[[0.0, 0.0]], &wall, None);
        input.object_snaps = false;
        let s = snap(&input).unwrap();
        assert_eq!(s.kind, Kind::Grid);
        assert!(
            (s.point[1] - 0.73).abs() < 1e-9,
            "no pull onto the baseline"
        );
        // A 50 mm grid rounds to 50 mm.
        input.grid = 0.05;
        input.pointer = [3.337, 7.211];
        let s = snap(&input).unwrap();
        assert!((s.point[0] - 3.35).abs() < 1e-9 && (s.point[1] - 7.2).abs() < 1e-9);
    }

    #[test]
    fn a_wall_meets_a_wall_without_leaving_the_held_direction() {
        let scene = Scene::of([Wall {
            end: [5.0, 0.0],
            bulge: 0.0,
            ..arc_wall()
        }]);
        // 315 degrees from (1, 3), the pointer just short of the upper face.
        let mut input = scene.input([3.88, 0.12], Some(50.0), Some([1.0, 3.0]));
        input.keep = Some([2.0, 2.0]);
        let s = snap(&input).unwrap();
        assert!(dist(s.point, [4.0, 0.0]) < 1.0e-9, "{:?}", s.point);
        assert_eq!(s.kind, Kind::Meets);
    }

    #[test]
    fn a_held_line_stays_between_a_face_and_the_center_line() {
        let scene = Scene::of([Wall {
            end: [5.0, 0.0],
            bulge: 0.0,
            ..arc_wall()
        }]);
        let at = |y: f64, held: Option<P>| {
            let mut input = scene.input([1.2, y], Some(100.0), None);
            input.axis_end = false;
            input.held = held;
            snap(&input).unwrap().point
        };
        assert_eq!(at(0.051, None), [1.2, 0.1]);
        assert_eq!(at(0.049, None), [1.2, 0.0]);
        assert_eq!(at(0.049, Some([1.3, 0.1])), [1.2, 0.1]);
        assert_eq!(at(0.051, Some([1.3, 0.0])), [1.2, 0.0]);
    }

    #[test]
    fn a_point_on_a_line_lands_on_a_whole_step_along_it() {
        assert_eq!(
            at([6.003, 0.02], &[], &[[[0.0, 0.0], [9.0, 0.0]]], None).point,
            [6.0, 0.0]
        );
        let slanted = [[[0.0, 0.0], [3.0, 4.0]]];
        let s = at([1.8011, 2.4009], &[], &slanted, None);
        assert!(
            (s.point[0].hypot(s.point[1]) - 3.0).abs() < 1.0e-9,
            "{:?}",
            s.point
        );
    }
}
