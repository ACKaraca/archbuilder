//! `archbuilder.wall.draw`: walls in one of the shapes of [`archbuilder_model::shape`], one wall
//! per segment in one transaction, joined by the rules of walls drawn one by one.

use std::sync::Arc;

use arc_base::{Error, ObjectId, Result};
use arc_command::prompt::{
    Accept, KeywordOption, PointDims, Prompt, PromptInput, PromptMachine, PromptState, Step,
};
use arc_command::{CommandSpec, Context, IdParam, QuantityParam, Registry};
use arc_doc::{Snapshot, Value};
use archbuilder_model::datum::{self, Grid, RefPlane};
use archbuilder_model::floor::{FLAT_CHORD, Floor, flatten_edge};
use archbuilder_model::mass::Mass;
use archbuilder_model::separation::Separation;
use archbuilder_model::shape::{self, MAX_SIDES, MIN_SIDES, Segment, Shape};
use archbuilder_model::types::MIN_WALL_LENGTH;
use archbuilder_model::units::{decimal_separator, length_text};
use archbuilder_model::wall::Wall;
use archbuilder_model::{pick, spatial, types};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value as Json};

use crate::edit;
use crate::error::codes;
use crate::modify::MAX_OBJECTS;
use crate::structure::LANGUAGE_SETTING;
use crate::wall::{self, CreateWall, LocationLineParam, Msg, Shown, WallCreated};

/// The identifier of the command that draws walls in a shape.
pub const WALL_DRAW: &str = "archbuilder.wall.draw";

/// The sides of a polygon when none are given.
pub const DEFAULT_SIDES: u32 = 6;

/// The most points of a path.
pub const MAX_POINTS: usize = 256;

/// How far from its point the command looks for what it picks, in meters. A window picks within
/// pixels and hands over a point right beside what it found.
const REACH: f64 = 0.3;

/// The corner radius of a fillet when none is set, in meters.
const FILLET: f64 = 1.0;

/// The radius a fillet uses when `radius` is set.
#[must_use]
pub fn fillet_radius(radius: f64) -> f64 {
    if radius > 0.0 { radius } else { FILLET }
}

/// How far beside a picked line that point lies, in meters.
const BESIDE: f64 = 1.0e-4;

/// The most a shape is offset or its corners rounded, in meters.
const MAX_REACH: f64 = 1_000.0;

/// A shape of `archbuilder.wall.draw` and what its points are.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum DrawShape {
    /// A corner and the corner across from it.
    Rectangle,
    /// The center and a corner.
    Polygon,
    /// The center and the middle of a side.
    PolygonOutside,
    /// The center and a point on the circle.
    Circle,
    /// The center, the start and the direction of the end; the shorter arc.
    ArcCenter,
    /// The start, the end and a point of the arc between them.
    ArcEnds,
    /// A point behind the start, the start and the end: the arc leaves the start in the direction
    /// from the first point to it.
    ArcTangent,
    /// Straight runs through every point; closed when the last point is the first.
    Path,
    /// One point beside a line: a grid line, a reference plane, a room separation line, the
    /// center line of a wall or the edge of a floor. The position line of the wall goes on it.
    PickLine,
    /// One point beside the face of a wall, column, floor or mass: the wall stands against it,
    /// its exterior face on it.
    PickFace,
    /// A point on each of two straight walls: their corner is rounded by the radius (1 m when it
    /// is 0), with an arc wall like the first of them.
    Fillet,
}

impl DrawShape {
    /// Every shape.
    pub const ALL: [Self; 11] = [
        Self::Rectangle,
        Self::Polygon,
        Self::PolygonOutside,
        Self::Circle,
        Self::ArcCenter,
        Self::ArcEnds,
        Self::ArcTangent,
        Self::Path,
        Self::PickLine,
        Self::PickFace,
        Self::Fillet,
    ];

    /// The name the parameter takes.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Rectangle => "rectangle",
            Self::Polygon => "polygon",
            Self::PolygonOutside => "polygon_outside",
            Self::Circle => "circle",
            Self::ArcCenter => "arc_center",
            Self::ArcEnds => "arc_ends",
            Self::ArcTangent => "arc_tangent",
            Self::Path => "path",
            Self::PickLine => "pick_line",
            Self::PickFace => "pick_face",
            Self::Fillet => "fillet",
        }
    }

    /// The points that define the shape; the least a path takes.
    #[must_use]
    pub fn points(self) -> usize {
        match self {
            Self::PickLine | Self::PickFace => 1,
            Self::ArcCenter | Self::ArcEnds | Self::ArcTangent => 3,
            _ => 2,
        }
    }

    /// For a shape that picks what it follows: whether it picks faces.
    #[must_use]
    pub fn picks(self) -> Option<bool> {
        match self {
            Self::PickLine => Some(false),
            Self::PickFace => Some(true),
            _ => None,
        }
    }

    /// Whether the shape is an arc.
    #[must_use]
    pub fn is_arc(self) -> bool {
        matches!(
            self,
            Self::ArcCenter | Self::ArcEnds | Self::ArcTangent | Self::Fillet
        )
    }

    /// Whether the shape has straight corners a radius can round.
    #[must_use]
    pub fn has_corners(self) -> bool {
        matches!(
            self,
            Self::Rectangle | Self::Polygon | Self::PolygonOutside | Self::Path
        )
    }

    /// Whether the walls through `points` enclose an area: they are read against it and are not
    /// flipped.
    #[must_use]
    pub fn closed(self, points: &[[f64; 2]]) -> bool {
        match (self, points) {
            (Self::Path, [first, .., last]) => points.len() >= 4 && near(*first, *last),
            (Self::Path | Self::PickLine | Self::PickFace, _) => false,
            _ => !self.is_arc(),
        }
    }
}

/// Whether two points are too close to have a wall between them.
fn near(a: [f64; 2], b: [f64; 2]) -> bool {
    (a[0] - b[0]).hypot(a[1] - b[1]) < MIN_WALL_LENGTH
}

/// The baselines of the walls of a shape, for the command and for the preview of it: the shape
/// through `points`, moved `offset` outward (to the left of an open shape) and its corners rounded
/// by `radius`. `None` when that gives no walls.
#[must_use]
pub fn path(
    shape: DrawShape,
    points: &[[f64; 2]],
    sides: u32,
    offset: f64,
    radius: f64,
) -> Option<Vec<Segment>> {
    let closed = shape.closed(points);
    let drawn = match (shape, points) {
        (DrawShape::Rectangle, &[corner, opposite]) => Shape::Rectangle { corner, opposite },
        (DrawShape::Polygon | DrawShape::PolygonOutside, &[center, through]) => Shape::Polygon {
            center,
            through,
            sides,
            circumscribed: shape == DrawShape::PolygonOutside,
        },
        (DrawShape::Circle, &[center, through]) => Shape::Circle { center, through },
        (DrawShape::ArcCenter, &[center, from, toward]) => Shape::CenterArc {
            center,
            from,
            toward,
            counterclockwise: (from[0] - center[0]) * (toward[1] - center[1])
                >= (from[1] - center[1]) * (toward[0] - center[0]),
        },
        (DrawShape::ArcEnds, &[from, to, through]) => Shape::Arc { from, to, through },
        (DrawShape::ArcTangent, &[tail, from, to]) => Shape::TangentArc {
            from,
            direction: [from[0] - tail[0], from[1] - tail[1]],
            to,
        },
        (DrawShape::Path, _) if points.len() <= MAX_POINTS => {
            let corners = &points[..points.len() - usize::from(closed)];
            return finish(
                shape,
                shape::polyline(corners, closed)?,
                closed,
                offset,
                radius,
            );
        }
        _ => return None,
    };
    finish(shape, drawn.segments()?, closed, offset, radius)
}

/// The segments through `points`, the last one back to the first.
fn ring(points: &[[f64; 2]], bulges: &[f64]) -> impl Iterator<Item = Segment> {
    points
        .iter()
        .zip(points.iter().cycle().skip(1))
        .enumerate()
        .map(|(k, (a, b))| Segment {
            start: *a,
            end: *b,
            bulge: bulges.get(k).copied().unwrap_or(0.0),
        })
}

/// Everything a pick on `storey` may choose: lines, or the faces of elements.
fn pickable(snapshot: &Snapshot, storey: ObjectId, faces: bool) -> Vec<Segment> {
    let mut out = Vec::new();
    for object in spatial::walls(snapshot, storey).iter().take(MAX_OBJECTS) {
        let Some(w) = Wall::from_values(&object.values) else {
            continue;
        };
        let axis = Segment {
            start: w.start,
            end: w.end,
            bulge: w.bulge,
        };
        if faces {
            let (low, high) = w.extent();
            for side in [low, high] {
                out.extend(shape::offset(&[axis], side, false).into_iter().flatten());
            }
        } else {
            out.push(axis);
        }
    }
    let children = |key| {
        spatial::children(snapshot, key, storey)
            .into_iter()
            .take(MAX_OBJECTS)
    };
    for object in children(types::FLOOR) {
        let Some(b) = Floor::from_values(&object.values).and_then(|f| f.boundary_in(snapshot))
        else {
            continue;
        };
        for (k, points) in b.loops.iter().enumerate() {
            out.extend(ring(points, b.bulges.get(k).map_or(&[], Vec::as_slice)));
        }
    }
    if faces {
        for object in children(types::MASS) {
            if let Some(mass) = Mass::from_values(&object.values) {
                out.extend(ring(&mass.points, &[]));
            }
        }
        for object in children(types::COLUMN) {
            // The top and the bottom outline lie on each other in plan.
            if let Some(line) = pick::outline(snapshot, &[], object.id).first() {
                let points: Vec<[f64; 2]> = line.iter().map(|p| [p[0], p[1]]).collect();
                out.extend(points.windows(2).filter_map(|w| {
                    Some(Segment {
                        start: *w.first()?,
                        end: *w.get(1)?,
                        bulge: 0.0,
                    })
                }));
            }
        }
        return out;
    }
    for object in children(types::SEPARATION) {
        if let Some(l) = Separation::from_values(&object.values) {
            out.push(Segment {
                start: l.start,
                end: l.end,
                bulge: 0.0,
            });
        }
    }
    let elevation = spatial::get(snapshot, storey).map(|o| spatial::storey_elevation(snapshot, &o));
    for line in datum::lines(snapshot, elevation).iter().take(MAX_OBJECTS) {
        let Some(object) = spatial::get(snapshot, line.id) else {
            continue;
        };
        if let Some(grid) = Grid::from_values(&object.values) {
            let mut from = grid.start;
            for (to, bulge) in grid.via.iter().copied().chain([(grid.end, grid.bulge)]) {
                out.push(Segment {
                    start: from,
                    end: to,
                    bulge,
                });
                from = to;
            }
        } else if let Some(plane) = RefPlane::from_values(&object.values) {
            out.push(Segment {
                start: plane.start,
                end: plane.end,
                bulge: 0.0,
            });
        }
    }
    out
}

/// The line (or with `faces` the face) of `storey` nearest `at` within `reach` meters, turned so
/// that `at` lies to its right (the interior side of a wall along it), and a point right beside
/// it on that side, which picks the same again. The command and its preview both use this.
#[must_use]
pub fn picked(
    snapshot: &Snapshot,
    storey: ObjectId,
    at: [f64; 2],
    reach: f64,
    faces: bool,
) -> Option<(Segment, [f64; 2])> {
    // The distance from `at`, whether it is left of the segment there, and the point beside it.
    let measure = |s: Segment| -> Option<(f64, bool, [f64; 2], Segment)> {
        if near(s.start, s.end) {
            return None;
        }
        let mut points = flatten_edge(s.start, s.end, s.bulge, FLAT_CHORD);
        points.push(s.end);
        points
            .windows(2)
            .filter_map(|w| {
                let (a, b) = (*w.first()?, *w.get(1)?);
                let d = [b[0] - a[0], b[1] - a[1]];
                let to = [at[0] - a[0], at[1] - a[1]];
                let length = d[0].mul_add(d[0], d[1] * d[1]);
                if length <= 0.0 {
                    return None;
                }
                let t = ((to[0] * d[0] + to[1] * d[1]) / length).clamp(0.0, 1.0);
                let away = (to[0] - d[0] * t).hypot(to[1] - d[1] * t);
                let left = d[0] * to[1] - d[1] * to[0] > 0.0;
                let step = if left { BESIDE } else { -BESIDE } / length.sqrt();
                let beside = [a[0] + d[0] * t - d[1] * step, a[1] + d[1] * t + d[0] * step];
                Some((away, left, beside, s))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
    };
    let (_, left, beside, mut s) = pickable(snapshot, storey, faces)
        .into_iter()
        .filter_map(measure)
        .filter(|(away, ..)| *away <= reach)
        .min_by(|a, b| a.0.total_cmp(&b.0))?;
    if left {
        std::mem::swap(&mut s.start, &mut s.end);
        s.bulge = -s.bulge;
    }
    Some((s, beside))
}

/// The baseline of a wall along a picked segment, moved `offset` toward the point of the pick.
#[must_use]
pub fn picked_path(segment: Segment, offset: f64) -> Option<Vec<Segment>> {
    // The pick is to the right; `offset` moves to the left.
    shape::offset(&[segment], -offset, false)
}

/// The offset and the corner radius of a drawn shape.
fn finish(
    shape: DrawShape,
    mut segments: Vec<Segment>,
    closed: bool,
    offset: f64,
    radius: f64,
) -> Option<Vec<Segment>> {
    if offset != 0.0 {
        segments = shape::offset(&segments, offset, closed)?;
    }
    if shape.has_corners() {
        segments = shape::fillet(&segments, radius, closed)?;
    }
    Some(segments)
}

/// Parameters of `archbuilder.wall.draw`. The wall values are those of `archbuilder.wall.create`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DrawWalls {
    /// The shape.
    pub shape: DrawShape,
    /// The points that define it, in meters, project coordinates.
    #[schemars(length(max = 256))]
    pub points: Vec<[f64; 2]>,
    /// The sides of a polygon; 6 when absent.
    #[serde(default)]
    pub sides: Option<u32>,
    /// How far the walls are moved outward from the drawn shape (to the left of an arc), in
    /// meters; negative moves inward.
    #[serde(default)]
    pub offset: Option<f64>,
    /// The radius that rounds the corners of a rectangle or polygon, in meters.
    #[serde(default)]
    pub radius: Option<f64>,
    /// Whether the walls join their neighbors at their ends; true when absent.
    #[serde(default)]
    pub join: Option<bool>,
    /// The storey.
    #[serde(default)]
    pub storey: Option<IdParam>,
    /// The wall type: its identifier or name.
    #[serde(default, rename = "type")]
    #[schemars(length(max = 256))]
    pub wall_type: Option<String>,
    /// The thickness.
    #[serde(default)]
    pub thickness: Option<QuantityParam>,
    /// The height above the base; unconnected at the top.
    #[serde(default)]
    pub height: Option<QuantityParam>,
    /// The level the wall's top is constrained to.
    #[serde(default)]
    pub top_level: Option<IdParam>,
    /// The base's distance above the storey's level.
    #[serde(default)]
    pub base_offset: Option<QuantityParam>,
    /// Which line of the wall the shape is. A closed shape reads it against the enclosed side.
    #[serde(default)]
    pub location_line: Option<LocationLineParam>,
    /// Whether the walls are flipped. A closed shape is not flipped: its exterior faces out.
    #[serde(default)]
    pub flip: Option<bool>,
}

/// What `archbuilder.wall.draw` returns: the walls and the values of the last one.
#[derive(Debug, Serialize, JsonSchema)]
pub struct WallsDrawn {
    /// The new walls, in drawing order.
    pub walls: Vec<IdParam>,
    /// The thickness in meters.
    pub thickness: f64,
    /// The wall type.
    #[serde(rename = "type")]
    pub wall_type: IdParam,
    /// The height in meters.
    pub height: f64,
    /// The level the top is constrained to, when it is.
    pub top_level: Option<IdParam>,
    /// Whether the walls were flipped.
    pub flip: bool,
    /// The location line.
    pub location_line: LocationLineParam,
    /// The sides of a polygon.
    pub sides: u32,
    /// The offset in meters.
    pub offset: f64,
    /// The corner radius in meters.
    pub radius: f64,
    /// Whether the walls join at their ends.
    pub join: bool,
    /// A point behind the end of the last wall, and that end.
    pub leaves: [[f64; 2]; 2],
}

/// The shape `fillet`: the two walls are cut back and an arc wall like the first joins them.
fn fillet(ctx: &mut Context<'_>, p: &DrawWalls) -> Result<WallsDrawn> {
    let storey = wall::storey_for(ctx, p.storey)?.id;
    let &[first, other] = p.points.as_slice() else {
        return Err(Error::new(codes::WALL_SHAPE));
    };
    let radius = p.radius.unwrap_or(0.0);
    let snapshot = ctx.snapshot().clone();
    let corner = edit::rounded_corner(
        &snapshot,
        storey,
        [first, other],
        fillet_radius(radius),
        REACH,
    )?;
    let [(like, _), _] = corner.walls;
    let like = spatial::get(&snapshot, like).ok_or_else(|| Error::new(codes::NO_WALL_AT))?;
    let model = Wall::from_values(&like.values).ok_or_else(|| Error::new(codes::NO_WALL_AT))?;
    for (id, wall) in &corner.walls {
        edit::reshape(ctx, *id, wall)?;
    }
    let wall_type = match like.values.get(types::wall::WALL_TYPE) {
        Some(Some(Value::Reference(id))) => Some(id.to_string()),
        _ => None,
    };
    let top_level = Wall::top_level(&like.values).map(IdParam);
    let length = |value: f64| Some(QuantityParam::Si(value));
    let made = wall::create_wall(
        ctx,
        CreateWall {
            start: corner.arc.start,
            end: corner.arc.end,
            storey: Some(IdParam(storey)),
            thickness: wall_type
                .is_none()
                .then_some(QuantityParam::Si(model.thickness)),
            wall_type,
            height: length(model.height).filter(|_| top_level.is_none()),
            top_level,
            base_offset: length(model.base_offset),
            location_line: Some(model.location.into()),
            name: None,
            flip: None,
            close_to: None,
            arc: None,
            bulge: Some(corner.arc.bulge),
            through: None,
            join: p.join,
        },
    )?;
    Ok(WallsDrawn {
        walls: vec![made.wall],
        thickness: made.thickness,
        wall_type: made.wall_type,
        height: made.height,
        top_level: made.top_level,
        flip: made.flip,
        location_line: made.location_line,
        sides: p.sides.unwrap_or(DEFAULT_SIDES),
        offset: p.offset.unwrap_or(0.0),
        radius,
        join: made.join,
        leaves: made.leaves,
    })
}

fn draw(ctx: &mut Context<'_>, p: DrawWalls) -> Result<WallsDrawn> {
    if p.shape == DrawShape::Fillet {
        return fillet(ctx, &p);
    }
    let offset = p.offset.unwrap_or(0.0).clamp(-MAX_REACH, MAX_REACH);
    let segments = match p.shape.picks() {
        Some(faces) => {
            let storey = wall::storey_for(ctx, p.storey)?.id;
            let &[at] = p.points.as_slice() else {
                return Err(Error::new(codes::WALL_SHAPE));
            };
            let (segment, _) = picked(ctx.snapshot(), storey, at, REACH, faces)
                .ok_or_else(|| Error::new(codes::NO_LINE_AT))?;
            picked_path(segment, offset)
        }
        None => path(
            p.shape,
            &p.points,
            p.sides.unwrap_or(DEFAULT_SIDES),
            offset,
            p.radius.unwrap_or(0.0),
        ),
    }
    .ok_or_else(|| Error::new(codes::WALL_SHAPE))?;
    // A wall against a face has that face as its position line.
    let location_line = if p.shape == DrawShape::PickFace {
        Some(LocationLineParam::Exterior)
    } else {
        p.location_line
    };
    let flip = p.flip.unwrap_or(false) && !p.shape.closed(&p.points);
    let mut walls = Vec::with_capacity(segments.len());
    let mut last: Option<WallCreated> = None;
    for segment in segments {
        let made = wall::create_wall(
            ctx,
            CreateWall {
                start: segment.start,
                end: segment.end,
                storey: p.storey,
                wall_type: p.wall_type.clone(),
                thickness: p.thickness.clone(),
                height: p.height.clone(),
                top_level: p.top_level,
                base_offset: p.base_offset.clone(),
                location_line,
                name: None,
                flip: Some(flip),
                close_to: None,
                arc: None,
                bulge: Some(segment.bulge),
                through: None,
                join: p.join,
            },
        )?;
        walls.push(made.wall);
        last = Some(made);
    }
    let last = last.ok_or_else(|| Error::new(codes::WALL_SHAPE))?;
    Ok(WallsDrawn {
        walls,
        thickness: last.thickness,
        wall_type: last.wall_type,
        height: last.height,
        top_level: last.top_level,
        flip: last.flip,
        location_line: last.location_line,
        sides: p.sides.unwrap_or(DEFAULT_SIDES),
        offset: p.offset.unwrap_or(0.0),
        radius: p.radius.unwrap_or(0.0),
        join: last.join,
        leaves: last.leaves,
    })
}

const KEY_OFFSET: Msg = Msg {
    message_id: "ab-keyword-wall-offset",
};
const KEY_RADIUS: Msg = Msg {
    message_id: "ab-keyword-wall-radius",
};
const KEY_DONE: Msg = Msg {
    message_id: "ab-keyword-wall-done",
};
const KEY_CLOSE_PATH: Msg = Msg {
    message_id: "ab-keyword-wall-close",
};
const KEY_SIDES: Msg = Msg {
    message_id: "ab-keyword-wall-sides",
};
const PROMPT_OFFSET: Msg = Msg {
    message_id: "ab-prompt-wall-offset",
};
const PROMPT_RADIUS: Msg = Msg {
    message_id: "ab-prompt-wall-radius",
};
const PROMPT_SIDES: Msg = Msg {
    message_id: "ab-prompt-wall-sides",
};

const PROMPT_POINT: Msg = Msg {
    message_id: "ab-prompt-draw",
};

/// Which point the prompt asks for: the selector of its message.
fn step_name(shape: DrawShape, at: usize) -> &'static str {
    match (shape, at) {
        (DrawShape::PickLine, _) => "pick_line",
        (DrawShape::PickFace, _) => "pick_face",
        (DrawShape::Fillet, 0) => "fillet_first",
        (DrawShape::Fillet, _) => "fillet_other",
        (DrawShape::Path, 0) => "path_start",
        (DrawShape::Path, 1) => "path_next",
        (DrawShape::Path, _) => "path_more",
        (DrawShape::ArcEnds, 0) => "arc_start",
        (DrawShape::ArcEnds, 1) => "arc_far",
        (DrawShape::ArcEnds, _) => "arc_through",
        (DrawShape::ArcTangent, 0) => "tail",
        (DrawShape::ArcTangent, 1) => "arc_start",
        (DrawShape::Rectangle, 0) => "corner",
        (DrawShape::Rectangle, _) => "opposite",
        (_, 0) => "center",
        (DrawShape::Polygon, _) => "vertex",
        (DrawShape::PolygonOutside, _) => "side",
        (DrawShape::Circle, _) => "rim",
        (DrawShape::ArcCenter, 1) => "arc_start",
        (DrawShape::ArcCenter | DrawShape::ArcTangent, _) => "arc_end",
    }
}

fn keywords(shape: DrawShape, turkish: bool, points: usize) -> Vec<KeywordOption> {
    let key = |id: &str, message: &Msg, english: char, turkish_key: char| {
        KeywordOption::new(id, message.message_id).with_shortcut(if turkish {
            turkish_key
        } else {
            english
        })
    };
    let mut out = vec![
        key("thickness", &wall::KEY_THICKNESS, 't', 'k'),
        key("height", &wall::KEY_HEIGHT, 'h', 'y'),
        key("location", &wall::KEY_LOCATION, 'l', 'o'),
        key("offset", &KEY_OFFSET, 'o', 'e'),
        key("top", &wall::KEY_TOP, 'u', 'ü'),
    ];
    if shape.has_corners() || shape == DrawShape::Fillet {
        out.push(key("radius", &KEY_RADIUS, 'r', 'r'));
    }
    if matches!(shape, DrawShape::Polygon | DrawShape::PolygonOutside) {
        out.push(key("sides", &KEY_SIDES, 's', 'n'));
    }
    if shape.is_arc() || shape.picks().is_some() || shape == DrawShape::Path {
        out.push(key("flip", &wall::KEY_FLIP, 'f', 'ç'));
    }
    out.push(key("join", &wall::KEY_JOIN, 'j', 'b'));
    if shape == DrawShape::Path {
        if points >= 2 {
            out.push(key("done", &KEY_DONE, 'd', 'm'));
        }
        if points >= 3 {
            out.push(key("close", &KEY_CLOSE_PATH, 'c', 'p'));
        }
    }
    out
}

fn points_of(value: Option<&Json>) -> Vec<[f64; 2]> {
    value
        .and_then(Json::as_array)
        .map(|list| {
            list.iter()
                .take(MAX_POINTS)
                .filter_map(|p| wall::point_of(Some(p)))
                .collect()
        })
        .unwrap_or_default()
}

/// The prompt for the value of `keyword`, with the value in effect as its default.
fn value_prompt(keyword: &str, key: String, shown: &Shown, offset: f64, radius: f64) -> Prompt {
    let length = |key: String, message: &Msg, range: (f64, f64), now: f64| {
        Prompt::new(key, message.message_id, wall::distance(range))
            .with_default(PromptInput::Distance(now))
    };
    match keyword {
        "thickness" => length(
            key,
            &wall::PROMPT_THICKNESS,
            (types::MIN_WALL_THICKNESS, types::THICKNESS_RANGE.1),
            shown.meters.0,
        ),
        "height" => length(
            key,
            &wall::PROMPT_HEIGHT,
            types::HEIGHT_RANGE,
            shown.meters.1,
        ),
        "offset" => length(key, &PROMPT_OFFSET, (-MAX_REACH, MAX_REACH), offset),
        "radius" => length(key, &PROMPT_RADIUS, (0.0, MAX_REACH), radius),
        "sides" => Prompt::new(
            key,
            PROMPT_SIDES.message_id,
            Accept::Number {
                dimension: arc_base::Dimension::NONE,
                min: Some(f64::from(MIN_SIDES)),
                max: Some(f64::from(MAX_SIDES)),
                integer: true,
            },
        ),
        _ => wall::location_prompt(key, shown),
    }
}

/// Puts the answer to the value prompt of `keyword` among the options.
fn take_value(over: &mut Map<String, Json>, keyword: &str, input: &PromptInput) {
    match (keyword, input) {
        ("thickness" | "height" | "offset" | "radius", PromptInput::Distance(d)) => {
            over.insert(keyword.to_owned(), Json::from(*d));
        }
        ("sides", PromptInput::Number(n)) => {
            #[allow(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "a whole number between the side limits"
            )]
            over.insert("sides".to_owned(), Json::from(n.value() as u32));
        }
        ("location", PromptInput::Keyword(l)) => {
            over.insert("location_line".to_owned(), Json::from(l.as_str()));
        }
        _ => {}
    }
}

/// The prompts of `archbuilder.wall.draw`: the points of the shape, with the options set on the
/// way.
#[derive(Debug)]
pub struct DrawPrompts;

impl DrawPrompts {
    /// The shape, its points so far and the next step.
    fn scan(state: &PromptState<'_>) -> Result<(DrawShape, Vec<[f64; 2]>, Step)> {
        let name = state.preset.get("shape").and_then(Json::as_str);
        let shape = DrawShape::ALL
            .into_iter()
            .find(|s| Some(s.name()) == name)
            .ok_or_else(|| Error::new(arc_command::error::codes::PARAMS_INVALID))?;
        let mut over = Map::new();
        let mut points = points_of(state.preset.get("points"));
        let number = |over: &Map<String, Json>, key: &str, or: f64| {
            over.get(key)
                .or_else(|| state.preset.get(key))
                .and_then(Json::as_f64)
                .unwrap_or(or)
        };
        let unit = spatial::unit_settings(state.snapshot);
        let separator = decimal_separator(
            state
                .setting(LANGUAGE_SETTING)
                .and_then(|v| v.as_str().map(str::to_owned))
                .as_deref()
                .unwrap_or_default(),
        );
        let mut at = 0;
        // A path given whole, as a program gives it, is not asked to go on.
        let mut done = state.answers.is_empty() && points.len() >= shape.points();
        while !done
            && (points.len() < shape.points()
                || shape == DrawShape::Path && points.len() < MAX_POINTS)
        {
            let shown = Shown::of(state, &over);
            let offset = number(&over, "offset", 0.0);
            let radius = number(&over, "radius", 0.0);
            let sides = number(&over, "sides", f64::from(DEFAULT_SIDES));
            // The values in effect, for a host that draws a preview.
            let args = |prompt: Prompt| {
                shown
                    .arg(prompt)
                    .with_arg("offset", length_text(offset, unit, separator))
                    .with_arg("radius", length_text(radius, unit, separator))
                    .with_arg("shape", shape.name())
                    .with_arg("offset_m", offset.to_string())
                    .with_arg("radius_m", radius.to_string())
                    .with_arg("sides", sides.to_string())
            };
            let Some(answer) = state.answers.get(at) else {
                let prompt = Prompt::new(
                    format!("point-{at}"),
                    PROMPT_POINT.message_id,
                    Accept::Point {
                        dims: PointDims::Two,
                    },
                )
                .or(Accept::keywords(keywords(
                    shape,
                    shown.turkish,
                    points.len(),
                )))
                .with_arg("step", step_name(shape, points.len()));
                return Ok((shape, points, Step::Ask(args(prompt))));
            };
            at += 1;
            match &answer.input {
                PromptInput::Point(p) => {
                    let point = [p.x, p.y];
                    // A path ends where it started.
                    done = shape == DrawShape::Path && points.len() >= 3 && near(points[0], point);
                    points.push(if done { points[0] } else { point });
                }
                PromptInput::Keyword(k) if k == "done" && points.len() >= 2 => done = true,
                PromptInput::Keyword(k) if k == "close" && points.len() >= 3 => {
                    points.push(points[0]);
                    done = true;
                }
                PromptInput::Keyword(k) if k == "top" => wall::take_top(state, &mut over, &shown),
                PromptInput::Keyword(k) if k == "flip" => {
                    over.insert("flip".to_owned(), Json::from(!shown.flip));
                }
                PromptInput::Keyword(k) if k == "join" => {
                    over.insert("join".to_owned(), Json::from(!shown.join));
                }
                PromptInput::Keyword(k) => {
                    let ask = value_prompt(k, format!("value-{at}"), &shown, offset, radius);
                    let Some(value) = state.answers.get(at) else {
                        return Ok((shape, points, Step::Ask(args(ask))));
                    };
                    at += 1;
                    take_value(&mut over, k, &value.input);
                }
                _ => {}
            }
        }
        let mut params = over;
        if params.get("height").is_some_and(|h| !h.is_null()) {
            params.insert("top_level".to_owned(), Json::Null);
        }
        params.insert(
            "points".to_owned(),
            Json::from(points.iter().map(|p| p.to_vec()).collect::<Vec<_>>()),
        );
        Ok((shape, points, Step::Done(params)))
    }
}

impl PromptMachine for DrawPrompts {
    fn next(&self, state: &PromptState<'_>) -> Result<Step> {
        Ok(Self::scan(state)?.2)
    }

    fn check(&self, state: &PromptState<'_>, prompt: &Prompt, input: &PromptInput) -> Result<()> {
        let PromptInput::Point(p) = input else {
            return Ok(());
        };
        let (shape, mut points, _) = Self::scan(state)?;
        points.push([p.x, p.y]);
        let number = |name: &str| {
            prompt
                .message
                .args
                .get(name)
                .and_then(|v| v.parse::<f64>().ok())
                .unwrap_or(0.0)
        };
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a side count between the limits"
        )]
        let sides = number("sides") as u32;
        // The last point must give walls.
        // What a pick finds depends on the storey: the command says when there is nothing.
        if shape.picks().is_none()
            && shape != DrawShape::Fillet
            && points.len() >= shape.points()
            && path(
                shape,
                &points,
                sides,
                number("offset_m"),
                number("radius_m"),
            )
            .is_none()
        {
            return Err(Error::new(codes::WALL_SHAPE));
        }
        Ok(())
    }
}

/// Registers the commands of this module.
///
/// # Errors
/// `cmd.duplicate` when an identifier is already registered.
pub fn register(registry: &mut Registry) -> Result<()> {
    const LABEL: Msg = Msg {
        message_id: "ab-cmd-wall-draw-label",
    };
    const DESCRIPTION: Msg = Msg {
        message_id: "ab-cmd-wall-draw-description",
    };
    registry.register(
        CommandSpec::new(
            WALL_DRAW,
            LABEL.message_id,
            DESCRIPTION.message_id,
            |ctx: &mut Context<'_>, p: DrawWalls| draw(ctx, p),
        )
        .with_prompt(Arc::new(DrawPrompts)),
    )
}
