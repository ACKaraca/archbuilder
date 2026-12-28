//! The annotation tools of a plan view, without any windowing: the dimension tool (hover the wall
//! face, wall end, door, window or grid end under the pointer, click to take it as an anchor,
//! click a second one, then a third click places the dimension line), the wall dimension tool
//! (click a wall), the tag tool (click a door or window) and the text note tool (click a point,
//! then type the text). The window and the tests drive the same functions; every result is one
//! command (`archbuilder.annotation.*`) run through the runner the caller gives.
//!
//! The pointer chooses between aligned and linear when the line is placed: a line pulled out
//! sideways from the measured line (within [`ALIGNED_DEGREES`] of its normal) is aligned; any
//! other direction measures along the x or y axis whose normal is nearer the pointer. The same
//! pointer logic backs [`drag`], which moves a dimension line, a note or a tag through
//! `archbuilder.annotation.set`.

use arc_base::{Error, ObjectId, Result};
use arc_command::Invocation;
use arc_command::prompt::{Feedback, Point, PointEntry, PromptInput, PromptSession};
use arc_doc::Snapshot;
use archbuilder_commands::annotation::{
    ANGLE_DIMENSION, ARC_DIMENSION, BASELINE_DIMENSION, CHAIN_DIMENSION, DIAMETER_DIMENSION,
    DIMENSION, ORDINATE_DIMENSION, RADIUS_DIMENSION, SET, SPOT, TAG, TEXT, WALL_DIMENSION,
};
use archbuilder_model::annotation::{self as model, Anchor, Annotation, Kind, Role};
use archbuilder_model::spatial;
use archbuilder_model::types::{DOOR, GRID, WALL, WINDOW};
use serde_json::{Value, json};

use crate::wall_tool::{Env, Runner};

/// How far from the normal of the measured line a pointer still gives an aligned dimension.
pub const ALIGNED_DEGREES: f64 = 30.0;

/// Which annotation the tool makes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Dimension between picked anchors.
    Dimension,
    /// The dimension chain of a picked wall.
    WallDimension,
    /// The tag of a picked door or window.
    Tag,
    /// A text note at a clicked point.
    Text,
    /// The elevation of a point of a section or elevation.
    SpotElevation,
    /// The angle between two picked walls.
    AngleDimension,
    /// The radius of a picked arc wall.
    RadiusDimension,
    /// The diameter of a picked arc wall.
    DiameterDimension,
    /// The length of a picked arc wall.
    ArcLengthDimension,
    /// Dimensions between any number of anchors that continue each other.
    ChainDimension,
    /// Dimensions of every anchor from the first, on stacked lines.
    BaselineDimension,
    /// The distance of every anchor from the first, at the end of its extension line.
    OrdinateDimension,
}

impl Mode {
    /// The command of a dimension of any number of anchors, which a click beside every object
    /// places; `None` for the other modes.
    #[must_use]
    pub const fn running(self) -> Option<&'static str> {
        match self {
            Self::ChainDimension => Some(CHAIN_DIMENSION),
            Self::BaselineDimension => Some(BASELINE_DIMENSION),
            Self::OrdinateDimension => Some(ORDINATE_DIMENSION),
            _ => None,
        }
    }

    /// Whether the mode dimensions between picked anchors.
    const fn between_anchors(self) -> bool {
        matches!(self, Self::Dimension) || self.running().is_some()
    }

    /// How many walls a dimension of an angle or an arc takes before its place; `None` for the
    /// other modes.
    #[must_use]
    pub const fn walls(self) -> Option<usize> {
        match self {
            Self::AngleDimension => Some(2),
            Self::RadiusDimension | Self::DiameterDimension | Self::ArcLengthDimension => Some(1),
            _ => None,
        }
    }
}

/// What the pointer is on: the element, the anchor a click would take and the outline to
/// highlight.
#[derive(Debug, Clone, PartialEq)]
pub struct Hit {
    /// The element (a wall, door, window or grid); `None` for a free point.
    pub element: Option<ObjectId>,
    /// The anchor a click takes.
    pub anchor: Anchor,
    /// The line to highlight: a wall's location line, a grid line, or empty.
    pub outline: Vec<[f64; 2]>,
}

fn dist(a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn segment_distance(a: [f64; 2], b: [f64; 2], p: [f64; 2]) -> f64 {
    let d = [b[0] - a[0], b[1] - a[1]];
    let len2 = d[0] * d[0] + d[1] * d[1];
    let t = if len2 > 0.0 {
        (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    dist([a[0] + d[0] * t, a[1] + d[1] * t], p)
}

const WALL_ROLES: [Role; 6] = [
    Role::Start,
    Role::End,
    Role::FaceLeftStart,
    Role::FaceRightStart,
    Role::FaceLeftEnd,
    Role::FaceRightEnd,
];

/// What `mode` would take at `at` (meters) when `aperture` meters count as on an object: the first
/// element of the picking order ([`archbuilder_model::pick::stack`]) the mode accepts, with its
/// anchor nearest the pointer (a door or window: its insertion point; a wall: an end or a face
/// corner; a grid: the nearer end). A dimension with nothing under the pointer takes a snapped
/// free point ([`crate::snap`]).
#[must_use]
pub fn hover(
    snapshot: &Snapshot,
    mode: Mode,
    at: [f64; 2],
    aperture: f64,
    pixels_per_unit: Option<f64>,
    unseen: &[ObjectId],
) -> Option<Hit> {
    // What the view does not show, such as the storey above, is not taken.
    let seen = |id: ObjectId| unseen.binary_search(&id).is_err();
    // A dimension takes four kinds: the bodies of all others need no look.
    let only = (mode != Mode::Tag).then(|| {
        [WALL, DOOR, WINDOW, GRID]
            .into_iter()
            .flat_map(|key| spatial::objects(snapshot, key))
            .map(|o| o.id)
            .collect()
    });
    let stack = archbuilder_model::pick::stack_of(snapshot, &[], at, aperture, None, only.as_ref());
    for id in stack.into_iter().filter(|id| seen(*id)) {
        let key = spatial::type_of(snapshot, id)?;
        let accepted = match mode {
            Mode::Dimension
            | Mode::ChainDimension
            | Mode::BaselineDimension
            | Mode::OrdinateDimension => matches!(key.as_str(), WALL | DOOR | WINDOW | GRID),
            Mode::WallDimension
            | Mode::AngleDimension
            | Mode::RadiusDimension
            | Mode::DiameterDimension
            | Mode::ArcLengthDimension => key == WALL,
            Mode::Tag => model::taggable(&key),
            Mode::Text | Mode::SpotElevation => false,
        };
        if !accepted {
            continue;
        }
        let roles: &[Role] = match key.as_str() {
            WALL if mode.between_anchors() => &WALL_ROLES,
            // A straight wall has no center, so only arc walls are taken.
            WALL if mode.walls() == Some(1) => &[Role::ArcCenter],
            WALL if mode != Mode::Tag => &[Role::Start],
            GRID => &[Role::GridStart, Role::GridEnd],
            _ => &[Role::Insertion],
        };
        let mut best: Option<(f64, Anchor)> = None;
        for role in roles {
            let mut anchor = Anchor::on(*role, id, [0.0, 0.0]);
            let Some(point) = model::resolve(snapshot, &anchor) else {
                continue;
            };
            anchor.at = point;
            let d = dist(point, at);
            if best.as_ref().is_none_or(|(b, _)| d < *b) {
                best = Some((d, anchor));
            }
        }
        let Some((_, anchor)) = best else {
            continue;
        };
        let outline = match key.as_str() {
            WALL => {
                let wall = archbuilder_model::wall::Wall::from_values(
                    &spatial::get(snapshot, id)?.values,
                )?;
                vec![wall.start, wall.end]
            }
            GRID => {
                let a = Anchor::on(Role::GridStart, id, [0.0; 2]);
                let b = Anchor::on(Role::GridEnd, id, [0.0; 2]);
                [a, b]
                    .iter()
                    .filter_map(|x| model::resolve(snapshot, x))
                    .collect()
            }
            _ => Vec::new(),
        };
        return Some(Hit {
            element: Some(id),
            anchor,
            outline,
        });
    }
    if !mode.between_anchors() {
        return None;
    }
    let ends: Vec<[f64; 2]> = spatial::objects(snapshot, WALL)
        .iter()
        .filter(|o| seen(o.id))
        .filter_map(|o| archbuilder_model::wall::Wall::from_values(&o.values))
        .flat_map(|w| [w.start, w.end])
        .collect();
    let input = crate::snap::Input::new(at, pixels_per_unit, &ends, &[], None);
    let point = crate::snap::snap(&input).map_or(at, |s| s.point);
    Some(Hit {
        element: None,
        anchor: Anchor::free(point),
        outline: Vec::new(),
    })
}

/// What `mode` would take at `at` (along the view and up) of the section or elevation `view`: a
/// tag the element there, a dimension or spot elevation a level, sill, head or free point.
#[must_use]
pub fn side_hover(
    snapshot: &Snapshot,
    view: ObjectId,
    mode: Mode,
    at: [f64; 2],
    aperture: f64,
) -> Option<Hit> {
    match mode {
        Mode::Tag => {
            let element = model::side_element(snapshot, view, at)?;
            let (low, high) = model::side_extent(snapshot, view, element)?;
            Some(Hit {
                element: Some(element),
                anchor: Anchor::free(at),
                outline: vec![low, [high[0], low[1]], high, [low[0], high[1]], low],
            })
        }
        Mode::Dimension
        | Mode::ChainDimension
        | Mode::BaselineDimension
        | Mode::OrdinateDimension
        | Mode::SpotElevation => {
            let anchor = model::side_snap(snapshot, view, at, aperture);
            // A snapped height is shown as a short level line.
            let outline = anchor.object.map_or_else(Vec::new, |_| {
                let (u, z, reach) = (anchor.at[0], anchor.at[1], aperture * 4.0);
                vec![[u - reach, z], [u + reach, z]]
            });
            Some(Hit {
                element: None,
                anchor,
                outline,
            })
        }
        Mode::WallDimension
        | Mode::Text
        | Mode::AngleDimension
        | Mode::RadiusDimension
        | Mode::DiameterDimension
        | Mode::ArcLengthDimension => None,
    }
}

/// [`placement`] for a section or elevation, where a dimension measures a height or a width and
/// never the slant between its points.
#[must_use]
pub fn side_placement(a: [f64; 2], b: [f64; 2], through: [f64; 2]) -> (&'static str, f64, f64) {
    let v = [
        through[0] - f64::midpoint(a[0], b[0]),
        through[1] - f64::midpoint(a[1], b[1]),
    ];
    let height = (b[1] - a[1]).abs() > 1.0e-6;
    let width = (b[0] - a[0]).abs() > 1.0e-6;
    if height && (!width || v[0].abs() >= v[1].abs()) {
        ("linear", std::f64::consts::FRAC_PI_2, a[0] - through[0])
    } else {
        ("linear", 0.0, through[1] - a[1])
    }
}

/// The `anchors` entry of a command's parameters for `anchor`.
fn param(anchor: &Anchor) -> Value {
    match anchor.object {
        Some(object) if anchor.role.is_side() => {
            json!({"role": anchor.role.name(), "object": object.to_string(), "at": anchor.at})
        }
        Some(object) if anchor.role != Role::Free => {
            json!({"role": anchor.role.name(), "object": object.to_string()})
        }
        _ => json!({"role": "free", "at": anchor.at}),
    }
}

/// The aligned or linear dimension the pointer `through` asks for between `a` and `b`: the style
/// (`"aligned"` or `"linear"`), the rotation of a linear one and the offset of the line.
#[must_use]
pub fn placement(a: [f64; 2], b: [f64; 2], through: [f64; 2]) -> (&'static str, f64, f64) {
    let d = [b[0] - a[0], b[1] - a[1]];
    let length = d[0].hypot(d[1]);
    let mid = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
    let v = [through[0] - mid[0], through[1] - mid[1]];
    let reach = v[0].hypot(v[1]);
    if length > 0.0 && reach > 0.0 {
        let normal = [-d[1] / length, d[0] / length];
        let cos = ((v[0] * normal[0] + v[1] * normal[1]) / reach).abs();
        if cos >= ALIGNED_DEGREES.to_radians().cos() {
            let offset = (through[0] - a[0]) * normal[0] + (through[1] - a[1]) * normal[1];
            return ("aligned", 0.0, offset);
        }
    }
    // Linear along the axis whose normal the pointer is nearer: its line lies on that side.
    if v[1].abs() >= v[0].abs() {
        ("linear", 0.0, through[1] - a[1])
    } else {
        ("linear", std::f64::consts::FRAC_PI_2, a[0] - through[0])
    }
}

/// The direction a dimension of the anchors at `places` measures when its line goes through
/// `through`: along the row they stand in (a slanted one only when `slant`), else along x for a
/// line above or below them and along y for one beside them.
fn running_direction(places: &[[f64; 2]], through: [f64; 2], slant: bool) -> Option<f64> {
    let quarter = std::f64::consts::FRAC_PI_2;
    let (first, last) = (*places.first()?, *places.last()?);
    let d = [last[0] - first[0], last[1] - first[1]];
    let length = d[0].hypot(d[1]);
    // Points this near a common line stand in one row (meters).
    let near = 1e-3;
    let row = length > near
        && places
            .iter()
            .all(|p| ((p[0] - first[0]) * d[1] - (p[1] - first[1]) * d[0]).abs() <= near * length);
    let straight = d[0].abs() <= near || d[1].abs() <= near;
    if row && (straight || (slant && places.len() > 2)) {
        let angle = d[1].atan2(d[0]);
        // The same line read from left to right, or upward.
        return Some(if angle > quarter {
            angle - 2.0 * quarter
        } else if angle <= -quarter {
            angle + 2.0 * quarter
        } else {
            angle
        });
    }
    // How far the line stands outside the anchors along each axis.
    let [aside, above] = [0, 1].map(|k| {
        let low = places.iter().map(|p| p[k]).fold(f64::INFINITY, f64::min);
        let high = places
            .iter()
            .map(|p| p[k])
            .fold(f64::NEG_INFINITY, f64::max);
        (low - through[k]).max(through[k] - high)
    });
    Some(if above >= aside { 0.0 } else { quarter })
}

/// The rubber band of a dimension through `through`: its line, the extension lines from the two
/// anchors to it, and its length.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rubber {
    /// The dimension line.
    pub line: [[f64; 2]; 2],
    /// The extension lines, from each anchor to the end of the line above it.
    pub extensions: [[[f64; 2]; 2]; 2],
    /// The measured length.
    pub length: f64,
}

/// The rubber band of the dimension that a third click at `through` would place between `a` and `b`
/// (the style and offset are those of [`placement`]).
#[must_use]
pub fn rubber(a: [f64; 2], b: [f64; 2], through: [f64; 2]) -> Rubber {
    rubber_of(a, b, placement(a, b, through))
}

/// The rubber band of a dimension between `a` and `b` placed as [`placement`] or
/// [`side_placement`] says.
#[must_use]
pub fn rubber_of(
    a: [f64; 2],
    b: [f64; 2],
    (style, rotation, offset): (&'static str, f64, f64),
) -> Rubber {
    let d = [b[0] - a[0], b[1] - a[1]];
    let l = d[0].hypot(d[1]).max(1.0e-9);
    let u = if style == "aligned" {
        [d[0] / l, d[1] / l]
    } else {
        [rotation.cos(), rotation.sin()]
    };
    // The line lies `offset` from `a` along the normal of `u`; `b` is carried to it the same way.
    let n = [-u[1], u[0]];
    let from = [a[0] + n[0] * offset, a[1] + n[1] * offset];
    let back = offset - (d[0] * n[0] + d[1] * n[1]);
    let to = [b[0] + n[0] * back, b[1] + n[1] * back];
    Rubber {
        line: [from, to],
        extensions: [[a, from], [b, to]],
        length: (to[0] - from[0]).hypot(to[1] - from[1]),
    }
}

/// The point typed as `text`, read as the point prompt of the annotation commands reads it: absolute
/// `x,y`, relative `@dx,dy`, polar `@distance<angle`, or a bare length along `direction` from `last`.
///
/// # Errors
/// The error of the prompt that could not read the text.
pub fn typed_point(
    env: &Env<'_>,
    text: &str,
    last: Option<[f64; 2]>,
    direction: Option<[f64; 2]>,
) -> Result<[f64; 2]> {
    let spec = env
        .registry
        .get(TEXT)
        .cloned()
        .ok_or_else(|| Error::new(archbuilder_commands::error::codes::KIND_MISMATCH))?;
    let mut entry = PointEntry::new();
    entry.set_last_point(last.map(|p| Point {
        x: p[0],
        y: p[1],
        z: None,
    }))?;
    // A direction without length is dropped: a bare length then has none to go along.
    let _ = entry.set_direction(direction);
    let snapshot = env.document.snapshot();
    let (mut session, _) = PromptSession::start_with_entry(
        spec,
        serde_json::Map::new(),
        env.session,
        &snapshot,
        entry,
    );
    match session.answer_text(text, &snapshot) {
        Feedback::Rejected { error, .. } | Feedback::Failed(error) => Err(error),
        _ => match session.answers().first().map(|a| &a.input) {
            Some(PromptInput::Point(p)) => Ok([p.x, p.y]),
            _ => Err(Error::new(arc_command::error::codes::PROMPT_UNREADABLE)),
        },
    }
}

/// The state of the annotation tool of one tab.
#[derive(Debug, Default)]
pub struct AnnotationTool {
    mode: Option<Mode>,
    view: Option<ObjectId>,
    anchors: Vec<Anchor>,
    note_at: Option<[f64; 2]>,
    unseen: Vec<ObjectId>,
}

impl AnnotationTool {
    /// An idle tool.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The mode while the tool runs.
    #[must_use]
    pub fn mode(&self) -> Option<Mode> {
        self.mode
    }

    /// The anchors taken so far.
    #[must_use]
    pub fn anchors(&self) -> &[Anchor] {
        &self.anchors
    }

    /// Whether the tool waits for the text of a note.
    #[must_use]
    pub fn awaiting_text(&self) -> bool {
        self.note_at.is_some()
    }

    /// Starts `mode` in the plan view `view` (`None`: the view the application shows).
    pub fn begin(&mut self, mode: Mode, view: Option<ObjectId>) {
        *self = Self {
            mode: Some(mode),
            view,
            ..Self::default()
        };
    }

    /// What a click at `at` would take, for the hover highlight.
    #[must_use]
    pub fn hover(
        &self,
        snapshot: &Snapshot,
        at: [f64; 2],
        aperture: f64,
        pixels_per_unit: Option<f64>,
    ) -> Option<Hit> {
        if self.awaiting_text() {
            return None;
        }
        self.hit(snapshot, self.mode?, at, aperture, pixels_per_unit)
    }

    /// The elements the view does not show, sorted.
    pub fn set_unseen(&mut self, unseen: Vec<ObjectId>) {
        self.unseen = unseen;
    }

    /// The view the next command goes to (`None`: the view the application shows).
    pub fn set_view(&mut self, view: Option<ObjectId>) {
        self.view = view;
    }

    /// The view of the tool when it is a section or elevation.
    #[must_use]
    pub fn side_view(&self, snapshot: &Snapshot) -> Option<ObjectId> {
        self.view
            .filter(|v| archbuilder_model::model_view::is_model_view(snapshot, *v))
    }

    fn hit(
        &self,
        snapshot: &Snapshot,
        mode: Mode,
        at: [f64; 2],
        aperture: f64,
        pixels_per_unit: Option<f64>,
    ) -> Option<Hit> {
        match self.side_view(snapshot) {
            Some(view) => side_hover(snapshot, view, mode, at, aperture),
            None => hover(snapshot, mode, at, aperture, pixels_per_unit, &self.unseen),
        }
    }

    /// The dimension a third click at `through` would place, for the rubber band: the anchors'
    /// points, the style, the rotation and the offset.
    #[must_use]
    pub fn preview(&self, through: [f64; 2]) -> Option<(&'static str, f64, f64)> {
        let [a, b] = self.anchors.as_slice() else {
            return None;
        };
        (self.mode == Some(Mode::Dimension)).then(|| placement(a.at, b.at, through))
    }

    fn run(
        &mut self,
        env: &Env<'_>,
        run: Runner<'_>,
        command: &str,
        mut params: Value,
    ) -> Result<Value> {
        if let (Some(view), Some(map)) = (self.view, params.as_object_mut()) {
            map.insert("view".into(), Value::from(view.to_string()));
        }
        let mut invocation = Invocation::new(command, params);
        invocation.seed = env.seed;
        run(invocation).map(|outcome| outcome.value)
    }

    /// A click at `at`. A refusal of the command is returned and the tool keeps waiting; the returned value is what the command made, when it ran.
    ///
    /// # Errors
    /// The error of the command that refused.
    pub fn click(
        &mut self,
        env: &Env<'_>,
        run: Runner<'_>,
        at: [f64; 2],
        aperture: f64,
        pixels_per_unit: Option<f64>,
    ) -> Result<Option<Value>> {
        let Some(mode) = self.mode else {
            return Ok(None);
        };
        let snapshot = env.document.snapshot();
        let hit = self.hit(&snapshot, mode, at, aperture, pixels_per_unit);
        match mode {
            Mode::Text => {
                if self.note_at.is_none() {
                    self.note_at = Some(at);
                }
                Ok(None)
            }
            Mode::WallDimension | Mode::Tag => {
                let Some(element) = hit.and_then(|h| h.element) else {
                    return Ok(None);
                };
                let (command, key) = if mode == Mode::Tag {
                    (TAG, "element")
                } else {
                    (WALL_DIMENSION, "wall")
                };
                self.run(env, run, command, json!({ key: element.to_string() }))
                    .map(Some)
            }
            Mode::SpotElevation => {
                let anchor = hit.map_or_else(|| Anchor::free(at), |h| h.anchor);
                self.run(env, run, SPOT, json!({"point": param(&anchor)}))
                    .map(Some)
            }
            Mode::Dimension => {
                if self.anchors.len() < 2 {
                    if let Some(hit) = hit {
                        self.anchors.push(hit.anchor);
                    }
                    return Ok(None);
                }
                self.place(env, run, at)
            }
            Mode::ChainDimension | Mode::BaselineDimension | Mode::OrdinateDimension => {
                let hit = hit.map(|h| h.anchor);
                match hit.filter(|a| a.object.is_some() || self.anchors.len() < 2) {
                    Some(anchor) => {
                        // An anchor taken twice would measure nothing.
                        if self.anchors.iter().all(|a| dist(a.at, anchor.at) > 1e-4) {
                            self.anchors.push(anchor);
                        }
                        Ok(None)
                    }
                    None => self.place_running(env, run, at),
                }
            }
            Mode::AngleDimension
            | Mode::RadiusDimension
            | Mode::DiameterDimension
            | Mode::ArcLengthDimension => {
                if mode.walls().is_some_and(|n| self.anchors.len() < n) {
                    if let Some(a) = hit
                        .map(|h| h.anchor)
                        .filter(|a| self.anchors.iter().all(|p| p.object != a.object))
                    {
                        self.anchors.push(a);
                    }
                    return Ok(None);
                }
                self.place_on_walls(env, run, mode, at)
            }
        }
    }

    /// The place of the dimension of an angle or an arc: makes it and starts over.
    fn place_on_walls(
        &mut self,
        env: &Env<'_>,
        run: Runner<'_>,
        mode: Mode,
        at: [f64; 2],
    ) -> Result<Option<Value>> {
        let walls: Vec<String> = self
            .anchors
            .iter()
            .filter_map(|a| a.object.map(|id| id.to_string()))
            .collect();
        let (command, params) = match mode {
            Mode::AngleDimension => (ANGLE_DIMENSION, json!({"walls": walls, "at": at})),
            _ => (
                match mode {
                    Mode::RadiusDimension => RADIUS_DIMENSION,
                    Mode::DiameterDimension => DIAMETER_DIMENSION,
                    _ => ARC_DIMENSION,
                },
                json!({"wall": walls.first(), "at": at}),
            ),
        };
        let made = self.run(env, run, command, params);
        self.anchors.clear();
        made.map(Some)
    }

    /// The dimension of the taken anchors with its line through `through`: as the command makes it.
    /// The anchors of a chain are put in order along the measured direction.
    #[must_use]
    pub fn running(&self, snapshot: &Snapshot, through: [f64; 2]) -> Option<Annotation> {
        let mode = self.mode?;
        mode.running()?;
        let mut anchors = self.anchors.clone();
        let places: Vec<[f64; 2]> = anchors.iter().map(|a| a.at).collect();
        let rotation = running_direction(&places, through, self.side_view(snapshot).is_none())?;
        let u = [rotation.cos(), rotation.sin()];
        if mode == Mode::ChainDimension {
            let along = |p: [f64; 2]| p[0] * u[0] + p[1] * u[1];
            anchors.sort_by(|p, q| along(p.at).total_cmp(&along(q.at)));
        }
        let first = anchors.first()?.at;
        let offset = (through[1] - first[1]) * u[0] - (through[0] - first[0]) * u[1];
        let style = match mode {
            Mode::BaselineDimension => model::Style::Baseline,
            Mode::OrdinateDimension => model::Style::Ordinate,
            _ => model::Style::Linear,
        };
        let mut a = Annotation::dimension(anchors, style, offset);
        a.rotation = rotation;
        (a.anchors.len() > 1).then_some(a)
    }

    /// Places the dimension of the taken anchors and starts over.
    fn place_running(
        &mut self,
        env: &Env<'_>,
        run: Runner<'_>,
        through: [f64; 2],
    ) -> Result<Option<Value>> {
        let made = self.running(&env.document.snapshot(), through);
        let Some((command, a)) = self.mode.and_then(Mode::running).zip(made) else {
            return Ok(None);
        };
        let anchors: Vec<Value> = a.anchors.iter().map(param).collect();
        let params = json!({"anchors": anchors, "rotation": a.rotation, "offset": a.offset});
        let made = self.run(env, run, command, params);
        self.anchors.clear();
        made.map(Some)
    }

    /// The third point of a dimension: places the line through `through` and starts over.
    fn place(
        &mut self,
        env: &Env<'_>,
        run: Runner<'_>,
        through: [f64; 2],
    ) -> Result<Option<Value>> {
        let [a, b] = [self.anchors[0], self.anchors[1]];
        let (style, rotation, offset) = match self.side_view(&env.document.snapshot()) {
            Some(_) => side_placement(a.at, b.at, through),
            None => placement(a.at, b.at, through),
        };
        let made = self.run(
            env,
            run,
            DIMENSION,
            json!({"anchors": [param(&a), param(&b)], "style": style,
                   "rotation": rotation, "offset": offset}),
        );
        self.anchors.clear();
        made.map(Some)
    }

    /// A line typed at the prompt. While a note waits for its text, the line is the text. In the
    /// dimension and note tools it is a point (`x,y`, `@dx,dy`, `@distance<angle`, or a bare length
    /// along the direction from the last point to `toward`) that acts like a click there:
    /// an anchor, the dimension line, or the place of a note. A refusal is returned and the tool
    /// keeps waiting.
    ///
    /// # Errors
    /// The error of the point that could not be read or of the command that refused.
    pub fn type_line(
        &mut self,
        env: &Env<'_>,
        run: Runner<'_>,
        text: &str,
        toward: Option<[f64; 2]>,
    ) -> Result<Option<Value>> {
        if self.awaiting_text() {
            return self.type_text(env, run, text);
        }
        let Some(mode) = self.mode.filter(|m| {
            m.between_anchors()
                || *m == Mode::Text
                || m.walls().is_some_and(|n| self.anchors.len() >= n)
        }) else {
            return Ok(None);
        };
        let base = self.anchors.last().map(|a| a.at);
        let direction = base.zip(toward).map(|(b, t)| [t[0] - b[0], t[1] - b[1]]);
        let at = typed_point(env, text, base, direction)?;
        if mode == Mode::Text {
            self.note_at = Some(at);
            return Ok(None);
        }
        if mode.walls().is_some() {
            return self.place_on_walls(env, run, mode, at);
        }
        if self.anchors.len() < 2 {
            self.anchors.push(Anchor::free(at));
            return Ok(None);
        }
        if mode.running().is_some() {
            return self.place_running(env, run, at);
        }
        self.place(env, run, at)
    }

    /// The text of a note whose point was clicked.
    ///
    /// # Errors
    /// The error of the command that refused (an empty text).
    pub fn type_text(
        &mut self,
        env: &Env<'_>,
        run: Runner<'_>,
        text: &str,
    ) -> Result<Option<Value>> {
        let Some(at) = self.note_at else {
            return Ok(None);
        };
        let made = self.run(env, run, TEXT, json!({"text": text, "at": at}));
        if made.is_ok() {
            self.note_at = None;
        }
        made.map(Some)
    }

    /// Escape: takes back the pending anchors or note point, else ends the tool. Returns whether
    /// the tool ended.
    pub fn escape(&mut self) -> bool {
        if self.anchors.is_empty() && self.note_at.is_none() {
            self.mode = None;
            true
        } else {
            self.anchors.clear();
            self.note_at = None;
            false
        }
    }
}

/// The center and the size of the box a text of a drawing fills.
fn text_box(text: &model::Text) -> ([f64; 2], [f64; 2]) {
    let lines = text.text.lines().count().max(1) as f64;
    let width = text
        .text
        .lines()
        .map(|l| l.chars().count())
        .max()
        .unwrap_or(0) as f64
        * 0.6
        * text.height;
    let height = lines * text.height;
    let center = match text.align {
        model::Align::Center => text.at,
        model::Align::TopLeft => [text.at[0] + width / 2.0, text.at[1] - height / 2.0],
    };
    (center, [width, height])
}

/// The annotations of the plan view `view` a rubber band takes, as
/// [`archbuilder_model::plan::in_band`] takes elements.
#[must_use]
pub fn annotations_in(
    snapshot: &Snapshot,
    view: ObjectId,
    to: &dyn Fn([f64; 2]) -> [f64; 2],
    band: ([f64; 2], [f64; 2]),
    crossing: bool,
) -> Vec<ObjectId> {
    let drawing = crate::annotation_view::drawing(snapshot, view, '.');
    let mut found = std::collections::BTreeMap::new();
    let lines = drawing
        .strokes
        .iter()
        .map(|s| (s.annotation, archbuilder_model::plan::flatten(&s.curve)))
        .chain(drawing.texts.iter().map(|t| {
            let ([x, y], [w, h]) = text_box(t);
            let corner = |i: f64, j: f64| [x + i * w / 2.0, y + j * h / 2.0];
            let corners = [
                corner(-1.0, -1.0),
                corner(1.0, -1.0),
                corner(1.0, 1.0),
                corner(-1.0, 1.0),
                corner(-1.0, -1.0),
            ];
            (t.annotation, corners.to_vec())
        }));
    for (id, line) in lines {
        let line: Vec<[f64; 2]> = line.into_iter().map(to).collect();
        let taken = archbuilder_model::plan::band_takes(&line, band, crossing);
        let entry = found.entry(id).or_insert(!crossing);
        *entry = if crossing {
            *entry || taken
        } else {
            *entry && taken
        };
    }
    found
        .into_iter()
        .filter_map(|(id, taken)| taken.then_some(id))
        .collect()
}

/// The annotation of the plan view `view` that has a line or text within `aperture` meters of
/// `at`: what a drag would move.
#[must_use]
pub fn annotation_at(
    snapshot: &Snapshot,
    view: ObjectId,
    at: [f64; 2],
    aperture: f64,
) -> Option<ObjectId> {
    let drawing = crate::annotation_view::drawing(snapshot, view, '.');
    let mut found: Option<(f64, ObjectId)> = None;
    let mut offer = |d: f64, id: ObjectId| {
        if d <= aperture && found.as_ref().is_none_or(|(b, _)| d < *b) {
            found = Some((d, id));
        }
    };
    for stroke in &drawing.strokes {
        let points = archbuilder_model::plan::flatten(&stroke.curve);
        for pair in points.windows(2) {
            offer(segment_distance(pair[0], pair[1], at), stroke.annotation);
        }
    }
    for text in &drawing.texts {
        let (center, [width, height]) = text_box(text);
        let out = [
            ((at[0] - center[0]).abs() - width / 2.0).max(0.0),
            ((at[1] - center[1]).abs() - height / 2.0).max(0.0),
        ];
        offer(out[0].hypot(out[1]), text.annotation);
    }
    found.map(|(_, id)| id)
}

/// The anchored ends of the linear dimensions of `view` that `selection` holds: the dimension,
/// the anchor's place in it and where it lies.
#[must_use]
pub fn ends(
    snapshot: &Snapshot,
    view: ObjectId,
    selection: &[ObjectId],
) -> Vec<(ObjectId, usize, [f64; 2])> {
    selection
        .iter()
        .filter_map(|id| {
            let object = spatial::get(snapshot, *id)?;
            let a = Annotation::from_values(&object.values)?;
            (object.header.owner == Some(view)
                && a.kind == Kind::Dimension
                // A round dimension's anchors are not interchangeable points.
                && a.style.anchors().is_none())
            .then(|| (*id, model::points(snapshot, &a)))
        })
        .flat_map(|(id, points)| points.into_iter().enumerate().map(move |(k, p)| (id, k, p)))
        .collect()
}

/// The dimension `id` with its anchor `index` on `hit`, and the parameters of the
/// `archbuilder.annotation.reattach` that makes it so; `None` when the hit names no element.
#[must_use]
pub fn reattached(
    snapshot: &Snapshot,
    id: ObjectId,
    index: usize,
    hit: &Hit,
) -> Option<(Annotation, Value)> {
    hit.anchor.object?;
    let mut a = Annotation::from_values(&spatial::get(snapshot, id)?.values)?;
    let end = a.anchors.get_mut(index)?;
    // Back on its own reference is no change.
    if (end.role, end.object, end.other) == (hit.anchor.role, hit.anchor.object, hit.anchor.other) {
        return None;
    }
    *end = hit.anchor;
    // An end on the place of another would measure nothing.
    let places = model::points(snapshot, &a);
    if places.windows(2).any(|w| dist(w[0], w[1]) < 1e-4)
        || model::measured(snapshot, &a).iter().any(|v| *v < 1e-4)
    {
        return None;
    }
    let params = json!({
        "annotation": id.to_string(), "index": index, "anchor": param(&hit.anchor)
    });
    Some((a, params))
}

/// Annotation `id` as it is after the pointer's move from `from` to `to`: a dimension's line (its
/// offset changes by the part of the move across the measured direction), a note's position or a
/// tag's offset. `None` for anything else.
#[must_use]
pub fn dragged(
    snapshot: &Snapshot,
    id: ObjectId,
    from: [f64; 2],
    to: [f64; 2],
) -> Option<Annotation> {
    let mut a = Annotation::from_values(&spatial::get(snapshot, id)?.values)?;
    let delta = [to[0] - from[0], to[1] - from[1]];
    match a.kind {
        Kind::Dimension => {
            let points = model::points(snapshot, &a);
            let (first, last) = (*points.first()?, *points.last()?);
            if a.style.anchors().is_some() {
                // A round dimension's line moves toward or away from its first anchor.
                let reach = |p: [f64; 2]| (p[0] - first[0]).hypot(p[1] - first[1]);
                a.offset = (a.offset.abs() + reach(to) - reach(from)).max(0.0);
                return Some(a);
            }
            let u = match a.style {
                style if style.directed() => [a.rotation.cos(), a.rotation.sin()],
                _ => {
                    let d = [last[0] - first[0], last[1] - first[1]];
                    let l = d[0].hypot(d[1]);
                    if l <= 0.0 {
                        return None;
                    }
                    [d[0] / l, d[1] / l]
                }
            };
            a.offset += -u[1] * delta[0] + u[0] * delta[1];
        }
        Kind::Line
        | Kind::Region
        | Kind::Mask
        | Kind::Insulation
        | Kind::BreakLine
        | Kind::RevisionCloud
        | Kind::PlanRegion
        | Kind::Matchline
        | Kind::TravelPath
        | Kind::Fabrication
        | Kind::Component
        | Kind::Legend => {
            for anchor in &mut a.anchors {
                anchor.at = [anchor.at[0] + delta[0], anchor.at[1] + delta[1]];
            }
        }
        Kind::SpotElevation => return None,
        Kind::Text | Kind::Tag => {
            let p = a.position.unwrap_or_default();
            a.position = Some([p[0] + delta[0], p[1] + delta[1]]);
        }
    }
    Some(a)
}

/// The parameters of `archbuilder.annotation.set` that move annotation `id` by the pointer's move
/// from `from` to `to` ([`dragged`]).
#[must_use]
pub fn drag_params(
    snapshot: &Snapshot,
    id: ObjectId,
    from: [f64; 2],
    to: [f64; 2],
) -> Option<Value> {
    let a = dragged(snapshot, id, from, to)?;
    Some(match a.kind {
        Kind::Dimension => json!({"annotation": id.to_string(), "offset": a.offset}),
        Kind::Text | Kind::Tag => json!({"annotation": id.to_string(), "position": a.position}),
        // Not dragged: `dragged` has returned nothing.
        Kind::SpotElevation => return None,
        // A detail item moves as a whole.
        Kind::Line
        | Kind::Region
        | Kind::Mask
        | Kind::Insulation
        | Kind::BreakLine
        | Kind::RevisionCloud
        | Kind::PlanRegion
        | Kind::Matchline
        | Kind::TravelPath
        | Kind::Fabrication
        | Kind::Component
        | Kind::Legend => {
            json!({"annotation": id.to_string(), "shift": [to[0] - from[0], to[1] - from[1]]})
        }
    })
}

/// Moves annotation `id` by the pointer's move from `from` to `to` (one `archbuilder.annotation.set`).
///
/// # Errors
/// The error of the command; `ab.cmd.kind_mismatch` for something that cannot be dragged.
pub fn drag(
    env: &Env<'_>,
    run: Runner<'_>,
    id: ObjectId,
    from: [f64; 2],
    to: [f64; 2],
) -> Result<()> {
    let params = drag_params(&env.document.snapshot(), id, from, to)
        .ok_or_else(|| Error::new(archbuilder_commands::error::codes::KIND_MISMATCH))?;
    let mut invocation = Invocation::new(SET, params);
    invocation.seed = env.seed;
    run(invocation).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::rubber;

    #[test]
    fn the_rubber_band_carries_both_anchors_to_the_dimension_line() {
        // Aligned: pulled out sideways from a 4 m measured line.
        let r = rubber([0.0, 0.0], [4.0, 0.0], [2.0, 1.5]);
        assert_eq!(r.line, [[0.0, 1.5], [4.0, 1.5]]);
        assert_eq!(
            r.extensions,
            [[[0.0, 0.0], [0.0, 1.5]], [[4.0, 0.0], [4.0, 1.5]]]
        );
        assert!((r.length - 4.0).abs() < 1.0e-9);
        // Linear: pulled out to the side of a slanted line, the dimension is vertical.
        let r = rubber([0.0, 0.0], [3.0, 3.0], [6.0, 0.4]);
        assert!(
            (r.line[0][0] - r.line[1][0]).abs() < 1.0e-9 && (r.line[0][0] - 6.0).abs() < 1.0e-9
        );
        assert!((r.length - 3.0).abs() < 1.0e-9);
    }
}
