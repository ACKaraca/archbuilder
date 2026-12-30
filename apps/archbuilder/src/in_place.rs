//! The editing session of an element modeled in place (AB-FAM-003), headless: a definition of its
//! own, drawn on, pulled and joined form by form. Nothing of it is in the document until it is
//! finished, which is one command (`archbuilder.in_place.finish`); a session that is cancelled, or
//! that ends with the program, leaves the document as it was.
//!
//! The controller ([`crate::interaction`]) gives it rays, points and words, the session window
//! ([`crate::in_place_window`]) numbers; both reach the session of their tab through [`with`]. The
//! bodies are drawn with the project's record ([`draw`]) and the handles as overlays.
//!
//! - **Draw.** A form tool asks for its outlines on the session's plane: a level, or a face that
//!   was picked. Enter goes on to the next question and makes the form at the last one.
//! - **Handles.** One selected form has an arrow at each end, a square on each straight side and,
//!   when it is turned or climbs, one for that. Dragging the body moves it along the plane.
//! - **Undo** goes back form by form and ends at the start of the session.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

use arc_app::application::TabId;
use arc_base::math::{Point3, Transform3, Vector3};
use arc_base::{Error, Limits, ObjectId, Result, Tolerance};
use arc_doc::Snapshot;
use arc_geom::Polyhedron;
use arc_gpu::{Extraction, MeshInstance, MeshItem, RenderItem};
use arc_mesh::TriMesh;
use arc_ui::{OverlayColor, ProductOverlay};
use archbuilder_model::family::def::{
    Category, Definition, FormFrame, FormKind, Header, Hosting, TypeDef, Version,
};
use archbuilder_model::family::eval::{self, Outline};
use archbuilder_model::family::forming::{self, Dial, Drawing, Part, Shape};
use archbuilder_model::family::loaded::Component;
use archbuilder_model::family::starts;
use archbuilder_model::mass::Mass;
use archbuilder_model::sketch::bulge_through;
use archbuilder_model::types::{COMPONENT, MASS};
use archbuilder_model::{spatial, types};
use serde_json::json;

use crate::snap;

type P = [f64; 2];
type P3 = [f64; 3];
/// A view ray: a point and a direction.
pub type Ray = (P3, P3);

/// How far from a handle or a point a press still takes it, in pixels.
const HIT_PIXELS: f64 = 9.0;
/// Half the side of a handle, in pixels.
const HANDLE_HALF: f64 = 5.0;
/// The step a handle and a moved body go in, in meters.
const STEP: f64 = 0.01;
/// The step an angle goes in, in radians: one degree.
const TURN: f64 = std::f64::consts::PI / 180.0;
/// The most steps the session goes back.
const MAX_UNDO: usize = 200;
/// The most side handles of one form.
const MAX_SIDES: usize = 48;
/// The most lines drawn for one body.
const MAX_LINES: usize = 1500;

/// The color of a void (linear RGB).
const VOID: arc_base::Color = arc_base::Color {
    r: 0.85,
    g: 0.25,
    b: 0.15,
    a: 0.35,
};

/// What the outlines become.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Drawn out along the way out of the plane.
    Extrude,
    /// Between two outlines.
    Blend,
    /// Turned about a line.
    Revolve,
    /// A section along a path.
    Sweep,
    /// Two sections along a path.
    SweepBlend,
}

/// What a form tool asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    /// The outlines, or the path.
    Base,
    /// The outline at the far end.
    Top,
    /// Two points of the line it is turned about.
    Axis,
    /// The section at the start of the path.
    Section,
    /// The section at its end.
    SectionEnd,
}

/// What a click draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pen {
    /// Straight lines from point to point.
    Line,
    /// Arcs through three points, one after the other.
    Arc,
    /// A smooth line through points.
    Spline,
    /// A rectangle by two corners.
    Rectangle,
    /// A polygon by its middle and a corner.
    Polygon,
    /// A circle by its middle and a point.
    Circle,
    /// The outline of a face that is there.
    Pick,
}

impl Pen {
    /// Every pen with its word.
    pub const ALL: [(Self, &'static str); 7] = [
        (Self::Line, "line"),
        (Self::Rectangle, "rectangle"),
        (Self::Polygon, "polygon"),
        (Self::Circle, "circle"),
        (Self::Arc, "arc"),
        (Self::Spline, "spline"),
        (Self::Pick, "pick"),
    ];

    /// The word.
    #[must_use]
    pub fn word(self) -> &'static str {
        Self::ALL
            .iter()
            .find(|(p, _)| *p == self)
            .map_or("", |p| p.1)
    }
}

/// The section carried along a path when none is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Preset {
    /// A rectangle standing on the path.
    Rectangle,
    /// A circle about the path.
    Circle,
    /// A rectangle with its upper corners rounded.
    Rounded,
    /// An angle.
    Angle,
}

/// The numbers the next form is made with.
#[derive(Debug, Clone, PartialEq)]
pub struct Numbers {
    /// Where it begins, from the plane.
    pub start: f64,
    /// Where it ends, from the plane.
    pub end: f64,
    /// The size of its far end.
    pub taper: f64,
    /// The twist of its far end.
    pub twist: f64,
    /// The angle a turned form goes over.
    pub angle: f64,
    /// How far a path climbs.
    pub rise: f64,
    /// The section carried along a path.
    pub section: Preset,
    /// Its width.
    pub width: f64,
    /// Its height.
    pub height: f64,
    /// The size of the section at the end of the path against that at its start.
    pub end_size: f64,
    /// The sides of a polygon.
    pub sides: u32,
    /// How many copies a move, a turn or a mirror leaves behind it; none moves the form itself.
    pub copies: usize,
    /// The material of new forms.
    pub material: String,
}

impl Default for Numbers {
    fn default() -> Self {
        Self {
            start: 0.0,
            end: 3.0,
            taper: 1.0,
            twist: 0.0,
            angle: std::f64::consts::TAU,
            rise: 0.0,
            section: Preset::Rectangle,
            width: 0.2,
            height: 0.3,
            end_size: 0.5,
            sides: 6,
            copies: 0,
            material: "body".to_owned(),
        }
    }
}

/// A form being drawn.
#[derive(Debug, Clone)]
pub struct Draft {
    /// What it becomes.
    pub kind: Kind,
    /// What is asked for.
    pub stage: Stage,
    /// What a click draws.
    pub pen: Pen,
    /// The plane of this stage.
    pub frame: FormFrame,
    /// The outlines closed in this stage.
    pub loops: Vec<Outline>,
    /// The outline that is not closed yet.
    pub open: Outline,
    /// The point an arc goes through.
    via: Option<P>,
    /// The outlines of the first stage.
    base: Vec<Outline>,
    /// The section at the start of the path.
    section: Vec<Outline>,
}

/// An outline of a form that is changed.
#[derive(Debug, Clone)]
pub struct Reshape {
    /// The form.
    pub form: String,
    /// Which of its outlines.
    pub part: Part,
    /// The outlines on their plane.
    pub drawing: Drawing,
    /// The selected corner: its outline and its place in it.
    pub corner: Option<(usize, usize)>,
    drag: Option<Hold>,
}

#[derive(Debug, Clone, Copy)]
enum Hold {
    Corner(usize, usize),
    Side(usize, usize, P),
}

/// How the selected forms are displaced by two or three points.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Motion {
    /// From one point to another.
    Move,
    /// About a point, from one direction to another.
    Rotate,
    /// Across the line through two points.
    Mirror,
}

/// What the pointer does.
#[derive(Debug, Clone)]
pub enum Tool {
    /// Select forms and pull their handles.
    Select,
    /// Pick the face the next outlines lie on.
    Plane,
    /// Draw a form.
    Draw(Box<Draft>),
    /// Change an outline.
    Reshape(Box<Reshape>),
    /// Displace the selected forms; the points so far, on the plane.
    Displace(Motion, Vec<P>),
    /// Click the solids that the selected void cuts or leaves whole.
    Cut,
    /// Put a ready start where the next click is.
    Start(&'static str, Vec<f64>),
}

/// A part of a selected form that is pulled.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Grip {
    /// One of its numbers.
    Dial(Dial, f64),
    /// The straight side of an outline.
    Side(usize, usize),
    /// The whole form.
    Body,
}

/// A handle: what it pulls, where it is and which way it goes, in the project.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Handle {
    /// What it pulls.
    pub grip: Grip,
    /// Where it is.
    pub at: P3,
    /// Its direction, of length one.
    pub way: P3,
    /// How much of its number a meter along the direction is.
    scale: f64,
}

struct Pull {
    form: String,
    handle: Handle,
    base: Definition,
    /// Where along the way, or on which point of the plane through it, it was taken.
    from: f64,
    grabbed: P3,
    normal: P3,
}

/// What the session was opened on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// A new element on a storey.
    New(ObjectId),
    /// A component or a mass.
    Element(ObjectId),
}

/// One editing session.
pub struct Session {
    /// The document's project record, with which the bodies are drawn.
    project: Option<ObjectId>,
    /// What it was opened on.
    pub target: Target,
    /// The storey it stands on.
    pub storey: ObjectId,
    /// The definition as it is now.
    pub def: Definition,
    first: Definition,
    undo: Vec<Definition>,
    redo: Vec<Definition>,
    /// The frame of the definition in the project.
    place: FormFrame,
    /// The plane outlines are drawn on, in the project.
    pub plane: FormFrame,
    /// Whether the plane is the storey's own.
    pub on_level: bool,
    /// The outlines of the face the plane was picked on: they attract the pointer.
    face: Vec<Outline>,
    /// The level of the storey.
    level: f64,
    /// Whether the next form is a void.
    pub void: bool,
    /// The numbers of the next form.
    pub numbers: Numbers,
    /// What the pointer does.
    pub tool: Tool,
    /// The keys of the selected forms.
    pub selected: Vec<String>,
    /// How many other elements share the family, and whether only this one changes.
    pub others: usize,
    /// Whether only the element itself changes.
    pub alone: bool,
    /// The body of each form in the project.
    bodies: Vec<eval::Body>,
    /// What they make together, or why they make nothing.
    result: std::result::Result<Vec<eval::FormSolid>, Error>,
    pull: Option<Pull>,
    /// The number and the forms that are being typed over: one step back for all of it.
    typing: Option<(Dial, Vec<String>)>,
    /// The pointer on the plane of the running tool.
    pub cursor: Option<P>,
    /// What the pointer snapped to.
    pub snapped: Option<snap::Snapped>,
    /// Counts the changes of what is drawn.
    pub revision: u64,
}

static SESSIONS: Mutex<Option<HashMap<TabId, Session>>> = Mutex::new(None);

/// Runs `f` on the session of `tab`; `None` when there is none.
pub fn with<R>(tab: TabId, f: impl FnOnce(&mut Session) -> R) -> Option<R> {
    let mut all = SESSIONS.lock().unwrap_or_else(PoisonError::into_inner);
    all.as_mut()?.get_mut(&tab).map(f)
}

/// Whether `tab` has a session.
#[must_use]
pub fn active(tab: TabId) -> bool {
    with(tab, |_| ()).is_some()
}

/// Opens `session` in `tab`.
pub fn open(tab: TabId, session: Session) {
    let mut all = SESSIONS.lock().unwrap_or_else(PoisonError::into_inner);
    all.get_or_insert_with(HashMap::new).insert(tab, session);
}

/// Ends the session of `tab`; the project record to draw again.
pub fn close(tab: TabId) -> Option<ObjectId> {
    let mut all = SESSIONS.lock().unwrap_or_else(PoisonError::into_inner);
    all.as_mut()?.remove(&tab)?.project
}

fn sub(a: P3, b: P3) -> P3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn plus(a: P3, b: P3, by: f64) -> P3 {
    [a[0] + b[0] * by, a[1] + b[1] * by, a[2] + b[2] * by]
}

fn dot(a: P3, b: P3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn unit(a: P3) -> Option<P3> {
    let l = dot(a, a).sqrt();
    (l.is_finite() && l > 1.0e-12).then(|| a.map(|v| v / l))
}

fn dist(a: P, b: P) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn point(p: P3) -> Point3 {
    Point3::new(p[0], p[1], p[2])
}

/// How far along `way` from `p` the line there comes closest to the ray.
fn along(p: P3, way: P3, (o, d): Ray) -> Option<f64> {
    let d = unit(d)?;
    let b = dot(way, d);
    let w = sub(p, o);
    let below = 1.0 - b * b;
    (below > 1.0e-4).then(|| (b * dot(d, w) - dot(way, w)) / below)
}

/// Where the ray meets the plane of `frame`, in its coordinates.
#[must_use]
pub fn on_plane(frame: &FormFrame, (o, d): Ray) -> Option<P> {
    let d = unit(d)?;
    let slope = dot(frame.z, d);
    if slope.abs() < 1.0e-3 {
        return None;
    }
    let t = dot(frame.z, sub(frame.at, o)) / slope;
    let q = frame.inverse(plus(o, d, t));
    Some([q[0], q[1]])
}

fn step(v: f64, by: f64) -> f64 {
    (v / by).round() * by
}

/// An error that says why something is refused, without a form.
fn refused(reason: &str) -> Error {
    Error::new(archbuilder_model::error::codes::FAMILY_FORM)
        .with_arg("form", "none")
        .with_arg("reason", reason)
}

fn moved(solid: &Polyhedron, place: &FormFrame) -> Result<Polyhedron> {
    let m = place;
    let transform = Transform3::from_matrix_unchecked(arc_base::math::Matrix4::new(
        m.x[0], m.y[0], m.z[0], m.at[0], m.x[1], m.y[1], m.z[1], m.at[1], m.x[2], m.y[2], m.z[2],
        m.at[2], 0.0, 0.0, 0.0, 1.0,
    ));
    solid.transformed(&transform, &Tolerance::DEFAULT, &Limits::DEFAULT)
}

/// The point and the triangle of `mesh` that the ray meets first, and how far along it.
fn hit(mesh: &TriMesh, (o, d): Ray) -> Option<(f64, usize)> {
    let d = unit(d)?;
    let (o, d) = (Vector3::from(o), Vector3::from(d));
    mesh.triangles()
        .iter()
        .enumerate()
        .filter_map(|(k, t)| {
            let [a, b, c] = t.map(|i| mesh.positions().get(i as usize).map(|p| p.coords));
            let (a, b, c) = (a?, b?, c?);
            let (e, f) = (b - a, c - a);
            let p = d.cross(&f);
            let det = e.dot(&p);
            if det.abs() < 1.0e-14 {
                return None;
            }
            let s = o - a;
            let u = s.dot(&p) / det;
            let q = s.cross(&e);
            let v = d.dot(&q) / det;
            let far = f.dot(&q) / det;
            (u >= -1.0e-9 && v >= -1.0e-9 && u + v <= 1.0 + 1.0e-9 && far > 1.0e-6)
                .then_some((far, k))
        })
        .min_by(|x, y| x.0.total_cmp(&y.0))
}

/// The arcs of a smooth line through `points`: two for each leg, which meet the next without a
/// corner.
#[must_use]
pub fn spline(points: &[P], closed: bool) -> Outline {
    let n = points.len();
    let mut out = Outline {
        open: !closed,
        ..Outline::default()
    };
    if n < 3 {
        out.points = points.to_vec();
        out.bulges = vec![0.0; n];
        return out;
    }
    let at = |k: usize| points[k % n];
    // The direction at a point: along its neighbors, and at the ends of an open line so that the
    // first leg is an even arc.
    let way = |k: usize| -> P {
        let direct = |a: P, b: P| {
            let l = dist(a, b).max(1.0e-12);
            [(b[0] - a[0]) / l, (b[1] - a[1]) / l]
        };
        if closed || (k > 0 && k + 1 < n) {
            return direct(at(k + n - 1), at(k + 1));
        }
        let (chord, next) = if k == 0 {
            (direct(at(0), at(1)), direct(at(0), at(2)))
        } else {
            (direct(at(n - 2), at(n - 1)), direct(at(n - 3), at(n - 1)))
        };
        let c = 2.0 * (chord[0] * next[0] + chord[1] * next[1]);
        [c * chord[0] - next[0], c * chord[1] - next[1]]
    };
    let bulge = |a: P, b: P, t: P| -> f64 {
        // The angle between the direction at the start and the chord is half the arc's.
        let c = [b[0] - a[0], b[1] - a[1]];
        let half = (t[0] * c[1] - t[1] * c[0]).atan2(t[0] * c[0] + t[1] * c[1]);
        (half / 2.0).tan()
    };
    for k in 0..if closed { n } else { n - 1 } {
        let (a, b) = (at(k), at(k + 1));
        let (s, e) = (way(k % n), way((k + 1) % n));
        let v = [b[0] - a[0], b[1] - a[1]];
        let t = [s[0] + e[0], s[1] + e[1]];
        // Where the two arcs meet: both legs of the directions are as long as each other.
        let vt = v[0] * t[0] + v[1] * t[1];
        let vv = v[0] * v[0] + v[1] * v[1];
        let below = 2.0 * (1.0 - (s[0] * e[0] + s[1] * e[1]));
        let d = if below.abs() < 1.0e-9 {
            let along = 4.0 * (v[0] * e[0] + v[1] * e[1]);
            if along.abs() < 1.0e-12 {
                0.0
            } else {
                vv / along
            }
        } else {
            (-vt + (vt * vt + below * vv).sqrt()) / below
        };
        let middle = [
            (a[0] + b[0] + d * (s[0] - e[0])) / 2.0,
            (a[1] + b[1] + d * (s[1] - e[1])) / 2.0,
        ];
        let first = bulge(a, middle, s);
        let second = -bulge(b, middle, [-e[0], -e[1]]);
        out.points.extend([a, middle]);
        out.bulges.extend([first, second]);
    }
    if !closed {
        out.points.push(at(n - 1));
        out.bulges.push(0.0);
    }
    out
}

/// The outline of a shape through two points; `None` where they give none.
fn shape(pen: Pen, a: P, b: P, sides: u32) -> Option<Outline> {
    let (points, arcs) = archbuilder_commands::outline::outline(pen.word(), a, b, sides)?;
    let mut bulges = vec![0.0; points.len()];
    // An arc is named by the place of its first corner.
    for [k, bulge] in arcs {
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a place in the outline"
        )]
        if let Some(b) = bulges.get_mut(k as usize) {
            *b = bulge;
        }
    }
    Some(Outline {
        points,
        bulges,
        open: false,
    })
}

/// The section of a preset, `width` wide and `height` high, `size` times as large.
fn preset(kind: Preset, width: f64, height: f64, size: f64) -> Outline {
    let (w, h) = (width * size / 2.0, height * size);
    let sharp = |points: Vec<P>| Outline {
        bulges: vec![0.0; points.len()],
        points,
        open: false,
    };
    match kind {
        Preset::Rectangle => sharp(vec![[-w, 0.0], [w, 0.0], [w, h], [-w, h]]),
        Preset::Circle => Outline {
            points: vec![[-w, 0.0], [w, 0.0]],
            bulges: vec![1.0, 1.0],
            open: false,
        },
        Preset::Rounded => {
            let r = w.min(h) * 0.5;
            let q = std::f64::consts::FRAC_PI_8.tan();
            Outline {
                points: vec![
                    [-w, 0.0],
                    [w, 0.0],
                    [w, h - r],
                    [w - r, h],
                    [r - w, h],
                    [-w, h - r],
                ],
                bulges: vec![0.0, 0.0, q, 0.0, q, 0.0],
                open: false,
            }
        }
        Preset::Angle => {
            let t = (width.min(height) * size) * 0.2;
            sharp(vec![
                [-w, 0.0],
                [w, 0.0],
                [w, t],
                [t - w, t],
                [t - w, h],
                [-w, h],
            ])
        }
    }
}

/// A definition without forms.
fn empty(name: &str, category: Category, id: ObjectId) -> Definition {
    let version = Version {
        major: 1,
        minor: 0,
        patch: 0,
    };
    Definition {
        header: Header {
            id,
            version,
            name: name.trim().to_owned(),
            category,
            hosting: Hosting::None,
            flags: std::collections::BTreeSet::new(),
            ifc_entity: String::new(),
            ifc_type: String::new(),
            functions: (1, 0),
            source: String::new(),
            license: String::new(),
        },
        parameters: Vec::new(),
        types: vec![TypeDef {
            id,
            name: "1".to_owned(),
            values: std::collections::BTreeMap::new(),
        }],
        planes: Vec::new(),
        profiles: Vec::new(),
        forms: Vec::new(),
        symbols: Vec::new(),
        tables: Vec::new(),
        arrays: Vec::new(),
        nested: Vec::new(),
        connectors: Vec::new(),
        tests: Vec::new(),
    }
}

fn level_plane(z: f64) -> FormFrame {
    FormFrame {
        at: [0.0, 0.0, z],
        ..FormFrame::default()
    }
}

/// Whether the element `id` can be changed in a session, and whether it was modeled in place or
/// only has a family that could have been, such as a body drawn in the plan; `None` for neither.
#[must_use]
pub fn editable(snapshot: &Snapshot, id: ObjectId) -> Option<bool> {
    let object = spatial::get(snapshot, id)?;
    match spatial::type_of(snapshot, id).as_deref() {
        Some(MASS) => types::text(&object.values, types::mass::BODY).map(|_| true),
        Some(COMPONENT) => {
            let component = Component::of(&object)?;
            let r = archbuilder_model::family::loaded::resolve(snapshot, &component).ok()?;
            archbuilder_model::in_place::can_be_formed(&r.definition)
                .then(|| archbuilder_model::in_place::is_own(&r.definition))
        }
        _ => None,
    }
}

impl Session {
    fn with(
        snapshot: &Snapshot,
        target: Target,
        storey: ObjectId,
        def: Definition,
        place: FormFrame,
    ) -> Self {
        let level =
            spatial::get(snapshot, storey).map_or(0.0, |s| spatial::storey_elevation(snapshot, &s));
        let mut session = Self {
            project: spatial::project(snapshot).map(|p| p.id),
            target,
            storey,
            first: def.clone(),
            def,
            undo: Vec::new(),
            redo: Vec::new(),
            place: FormFrame {
                at: [place.at[0], place.at[1], place.at[2] + level],
                ..place
            },
            plane: level_plane(level),
            on_level: true,
            face: Vec::new(),
            level,
            void: false,
            numbers: Numbers::default(),
            tool: Tool::Select,
            selected: Vec::new(),
            others: 0,
            alone: false,
            bodies: Vec::new(),
            result: Ok(Vec::new()),
            pull: None,
            typing: None,
            cursor: None,
            snapped: None,
            revision: 0,
        };
        session.refresh();
        session
    }

    /// A session for a new element of `category` on `storey`.
    ///
    /// # Errors
    /// A name or a category that cannot be.
    pub fn new(
        snapshot: &Snapshot,
        storey: ObjectId,
        name: &str,
        category: Category,
    ) -> Result<Self> {
        if name.trim().is_empty() || !category.in_place() {
            return Err(Error::new(
                archbuilder_commands::error::codes::VALUE_INVALID,
            ));
        }
        // The command gives the family its own identifier.
        let def = empty(name, category, storey);
        Ok(Self::with(
            snapshot,
            Target::New(storey),
            storey,
            def,
            FormFrame::default(),
        ))
    }

    /// A session on the element `id`.
    ///
    /// # Errors
    /// `ab.cmd.kind_mismatch` for an element that was not modeled in place, and the errors of its
    /// definition.
    pub fn edit(snapshot: &Snapshot, id: ObjectId) -> Result<Self> {
        let mismatch = || Error::new(archbuilder_commands::error::codes::KIND_MISMATCH);
        let object = spatial::get(snapshot, id).ok_or_else(mismatch)?;
        let storey = object.header.owner.ok_or_else(mismatch)?;
        if spatial::type_of(snapshot, id).as_deref() == Some(MASS) {
            let mass = Mass::from_values(&object.values).ok_or_else(mismatch)?;
            let mut def = Definition::from_text(&mass.body.ok_or_else(mismatch)?)?;
            def.header.name = mass.name;
            let place = level_plane(mass.offset);
            return Ok(Self::with(
                snapshot,
                Target::Element(id),
                storey,
                def,
                place,
            ));
        }
        let component = Component::of(&object).ok_or_else(mismatch)?;
        let def = archbuilder_commands::in_place_session::begin(snapshot, &component)?;
        let place = archbuilder_commands::in_place_session::frame_of(snapshot, &component);
        let mut session = Self::with(snapshot, Target::Element(id), storey, def, place);
        session.others = archbuilder_model::in_place::copies_of(snapshot, &component);
        Ok(session)
    }

    /// The element the session changes.
    #[must_use]
    pub fn element(&self) -> Option<ObjectId> {
        match self.target {
            Target::Element(id) => Some(id),
            Target::New(_) => None,
        }
    }

    /// Whether anything is there that the document does not have.
    #[must_use]
    pub fn changed(&self) -> bool {
        self.def != self.first
    }

    /// Whether an outline is being drawn or changed that [`Self::def`] does not have yet.
    #[must_use]
    pub fn drawing(&self) -> bool {
        match &self.tool {
            Tool::Draw(d) => {
                d.stage != Stage::Base || !d.loops.is_empty() || !d.open.points.is_empty()
            }
            Tool::Reshape(_) => true,
            _ => false,
        }
    }

    /// Why the forms make no body together.
    #[must_use]
    pub fn problem(&self) -> Option<&Error> {
        self.result.as_ref().err()
    }

    /// The volume of the bodies together, in cubic meters.
    #[must_use]
    pub fn volume(&self) -> f64 {
        let solids = self.result.iter().flatten();
        solids.map(|s| s.solid.volume()).sum()
    }

    /// The parameters of `archbuilder.in_place.finish`.
    ///
    /// # Errors
    /// Why the forms make no body.
    pub fn params(&self) -> Result<serde_json::Value> {
        if self.def.forms.is_empty() {
            return Err(refused("no_material"));
        }
        // What the bodies are refused for is said by the evaluation itself.
        eval::solids(&self.def)?;
        let mut def = self.def.clone();
        forming::tidy(&mut def);
        let text = def.to_text()?;
        Ok(match self.target {
            Target::New(storey) => json!({"text": text, "storey": storey.to_string()}),
            Target::Element(id) => {
                json!({"text": text, "element": id.to_string(), "alone": self.alone})
            }
        })
    }

    /// Works the bodies out again.
    fn refresh(&mut self) {
        self.revision = self.revision.wrapping_add(1);
        self.bodies = eval::bodies(&self.def)
            .unwrap_or_default()
            .into_iter()
            .filter_map(|b| {
                Some(eval::Body {
                    solid: moved(&b.solid, &self.place).ok()?,
                    ..b
                })
            })
            .collect();
        self.result = eval::solids(&self.def).and_then(|solids| {
            solids
                .into_iter()
                .map(|s| {
                    Ok(eval::FormSolid {
                        solid: moved(&s.solid, &self.place)?,
                        ..s
                    })
                })
                .collect()
        });
        let keys: Vec<&String> = self.def.forms.iter().map(|f| &f.key).collect();
        self.selected.retain(|k| keys.contains(&k));
    }

    /// Changes the definition by `change` as one step back; nothing happens when it is refused.
    ///
    /// # Errors
    /// Those of `change`.
    pub fn change<R>(&mut self, change: impl FnOnce(&mut Definition) -> Result<R>) -> Result<R> {
        let before = self.def.clone();
        let made = change(&mut self.def)?;
        self.keep(before);
        Ok(made)
    }

    fn keep(&mut self, before: Definition) {
        if before == self.def {
            return;
        }
        self.typing = None;
        self.undo.push(before);
        if self.undo.len() > MAX_UNDO {
            self.undo.remove(0);
        }
        self.redo.clear();
        self.refresh();
    }

    /// Goes one step back: a point of what is drawn, else a change. Whether there was one.
    pub fn undo(&mut self) -> bool {
        match &mut self.tool {
            Tool::Draw(d) => {
                if d.via.take().is_some() || d.open.points.pop().is_some() {
                    d.open.bulges.truncate(d.open.points.len());
                    return true;
                }
                if d.loops.pop().is_some() {
                    return true;
                }
                self.tool = Tool::Select;
                return true;
            }
            Tool::Displace(_, points) if !points.is_empty() => {
                points.pop();
                return true;
            }
            _ => {}
        }
        let Some(mut before) = self.undo.pop() else {
            return false;
        };
        // The name and the category are no forms.
        before.header = self.def.header.clone();
        self.typing = None;
        self.redo.push(std::mem::replace(&mut self.def, before));
        self.tool = Tool::Select;
        self.refresh();
        true
    }

    /// Takes a step back again. Whether there was one.
    pub fn redo(&mut self) -> bool {
        let Some(mut after) = self.redo.pop() else {
            return false;
        };
        after.header = self.def.header.clone();
        self.undo.push(std::mem::replace(&mut self.def, after));
        self.tool = Tool::Select;
        self.refresh();
        true
    }

    /// Escape: ends what is running, else lets the selection go. Whether there was either.
    pub fn escape(&mut self) -> bool {
        self.snapped = None;
        if let Some(pull) = self.pull.take() {
            self.def = pull.base;
            self.refresh();
            return true;
        }
        if let Tool::Draw(d) = &mut self.tool
            && !d.open.points.is_empty()
        {
            d.open = Outline::default();
            d.via = None;
            return true;
        }
        if !matches!(self.tool, Tool::Select) {
            self.tool = Tool::Select;
            return true;
        }
        !std::mem::take(&mut self.selected).is_empty()
    }

    /// Starts a form tool.
    pub fn draw(&mut self, kind: Kind) {
        self.selected.clear();
        let path = matches!(kind, Kind::Sweep | Kind::SweepBlend);
        self.tool = Tool::Draw(Box::new(Draft {
            kind,
            stage: Stage::Base,
            pen: if path { Pen::Line } else { Pen::Rectangle },
            frame: self.plane,
            loops: Vec::new(),
            open: Outline::default(),
            via: None,
            base: Vec::new(),
            section: Vec::new(),
        }));
    }

    /// Changes what a click draws; an outline that was begun stays.
    pub fn choose(&mut self, pen: Pen) {
        if let Tool::Draw(d) = &mut self.tool {
            let lines = |p: Pen| matches!(p, Pen::Line | Pen::Arc);
            if !(lines(d.pen) && lines(pen)) {
                d.open = Outline::default();
            }
            d.via = None;
            d.pen = pen;
        }
    }

    /// Lays the plane on the storey's level again.
    pub fn use_level(&mut self) {
        self.set_plane(level_plane(self.level), true);
    }

    fn set_plane(&mut self, plane: FormFrame, level: bool) {
        self.plane = plane;
        self.on_level = level;
        self.face.clear();
        if let Tool::Draw(d) = &mut self.tool
            && d.stage == Stage::Base
            && d.loops.is_empty()
            && d.open.points.is_empty()
        {
            d.frame = plane;
        } else {
            self.tool = Tool::Select;
        }
    }

    /// Lays the plane on the work plane of `view`, else the active one of the building.
    ///
    /// # Errors
    /// `ab.cmd.no_work_plane` when there is none.
    pub fn use_work_plane(&mut self, snapshot: &Snapshot, view: Option<ObjectId>) -> Result<()> {
        let building = spatial::get(snapshot, self.storey).and_then(|s| s.header.owner);
        let own = view.and_then(|v| archbuilder_model::datum::of_view(snapshot, v));
        let plane = own
            .map(|(_, plane)| plane)
            .or_else(|| {
                building
                    .and_then(|b| archbuilder_model::datum::active(snapshot, b))
                    .and_then(|(_, plane)| plane)
            })
            .ok_or_else(|| Error::new(archbuilder_commands::error::codes::NO_WORK_PLANE))?;
        let normal = unit(plane.normal).ok_or_else(|| refused("plane"))?;
        self.set_plane(forming::plane_at(plane.origin, normal), false);
        Ok(())
    }

    /// Lays the plane `by` further out.
    pub fn shift_plane(&mut self, by: f64) {
        let plane = FormFrame {
            at: plus(self.plane.at, self.plane.z, by),
            ..self.plane
        };
        self.set_plane(plane, false);
    }

    /// The form whose body the ray meets first, with where; voids too.
    #[must_use]
    pub fn under(&self, ray: Ray) -> Option<(String, P3)> {
        let d = unit(ray.1)?;
        self.bodies
            .iter()
            .filter_map(|b| {
                let mesh = mesh_of(&b.solid)?;
                let (far, _) = hit(&mesh, ray)?;
                Some((far, b.form.clone()))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(far, form)| (form, plus(ray.0, d, far)))
    }

    /// The face of the session's own bodies the ray meets first, and how far.
    fn own_face(&self, ray: Ray) -> Option<(f64, Drawing)> {
        self.bodies
            .iter()
            .filter(|b| b.kind == FormKind::Solid)
            .filter_map(|b| {
                let mesh = mesh_of(&b.solid)?;
                let (far, k) = hit(&mesh, ray)?;
                Some((far, forming::face_of(&mesh, k)?))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
    }

    /// The nearer of a face of the model and one of the session's own.
    fn nearer(&self, ray: Ray, model: Option<(f64, Drawing)>) -> Option<Drawing> {
        match (self.own_face(ray), model) {
            (Some(a), Some(b)) => Some(if a.0 <= b.0 { a.1 } else { b.1 }),
            (a, b) => a.or(b).map(|f| f.1),
        }
    }

    /// The outline of `frame`'s plane that the running tool draws on.
    #[must_use]
    pub fn working(&self) -> FormFrame {
        match &self.tool {
            Tool::Draw(d) => d.frame,
            Tool::Reshape(r) => r.drawing.frame.within(&self.place),
            _ => self.plane,
        }
    }

    /// What attracts the pointer on the plane of the running tool: `storey` when it is level, and
    /// the corners and edges of the session's own bodies that lie on it.
    #[must_use]
    pub fn scene(&self, storey: Option<snap::Scene>) -> snap::Scene {
        let frame = self.working();
        let flat = frame.z[2] > 1.0 - 1.0e-9
            && frame.x[0] > 1.0 - 1.0e-9
            && frame.at[0].abs() + frame.at[1].abs() < 1.0e-9;
        let mut scene = storey.filter(|_| flat).unwrap_or_default();
        scene.ends.push([0.0, 0.0]);
        for b in &self.bodies {
            let mesh = &b.solid;
            let on: Vec<Option<P>> = mesh
                .vertices()
                .iter()
                .map(|v| {
                    let q = frame.inverse([v.x, v.y, v.z]);
                    (q[2].abs() < 1.0e-6).then_some([q[0], q[1]])
                })
                .collect();
            scene.ends.extend(on.iter().flatten().take(MAX_LINES));
            let at = |i: u32| on.get(i as usize).copied().flatten();
            for f in mesh.faces().iter().take(MAX_LINES) {
                for l in f.loops() {
                    let next = l.iter().cycle().skip(1);
                    let sides = l.iter().zip(next);
                    scene
                        .edges
                        .extend(sides.filter_map(|(a, b)| Some([at(*a)?, at(*b)?])));
                }
            }
        }
        if frame == self.plane {
            for l in &self.face {
                scene.ends.extend(&l.points);
                let next = l.points.iter().cycle().skip(1);
                scene
                    .edges
                    .extend(l.points.iter().zip(next).map(|(a, b)| [*a, *b]));
            }
        }
        match &self.tool {
            Tool::Draw(d) => {
                scene.ends.extend(&d.open.points);
                let drawn = d.loops.iter().chain(&d.base);
                scene.ends.extend(drawn.flat_map(|l| l.points.iter()));
            }
            Tool::Displace(_, points) => scene.ends.extend(points),
            _ => {}
        }
        scene
    }

    /// The point a line goes on from. The corners of a rectangle say no direction.
    #[must_use]
    pub fn from(&self) -> Option<P> {
        match &self.tool {
            Tool::Draw(d) if d.pen == Pen::Rectangle && d.stage != Stage::Axis => None,
            Tool::Draw(d) => d.via.or(d.open.points.last().copied()),
            Tool::Displace(_, points) => points.last().copied(),
            _ => None,
        }
    }

    /// Whether the running tool takes points that snap.
    #[must_use]
    pub fn takes_points(&self) -> bool {
        match &self.tool {
            Tool::Draw(d) => d.pen != Pen::Pick || d.stage == Stage::Axis,
            Tool::Displace(..) | Tool::Start(..) => true,
            Tool::Reshape(r) => r.drag.is_some(),
            _ => false,
        }
    }

    /// Whether a click takes a face of the model.
    #[must_use]
    pub fn takes_face(&self) -> bool {
        match &self.tool {
            Tool::Plane => true,
            Tool::Draw(d) => d.pen == Pen::Pick && d.stage != Stage::Axis,
            _ => false,
        }
    }

    /// A click with the ray and the point it has on the plane of the tool; `model` is the face of
    /// the model under it, with how far it is, and `ppu` the pixels of a meter.
    ///
    /// # Errors
    /// What the click could not do.
    pub fn click(
        &mut self,
        ray: Ray,
        at: Option<P>,
        model: Option<(f64, Drawing)>,
        ppu: f64,
        add: bool,
    ) -> Result<()> {
        let reach = HIT_PIXELS / ppu.max(1.0e-9);
        match &mut self.tool {
            Tool::Select => {
                let found = self.under(ray).map(|(key, _)| key);
                match found {
                    Some(key) if add => {
                        if self.selected.contains(&key) {
                            self.selected.retain(|k| *k != key);
                        } else {
                            self.selected.push(key);
                        }
                    }
                    found => self.selected = found.into_iter().collect(),
                }
                self.revision = self.revision.wrapping_add(1);
                Ok(())
            }
            Tool::Plane => {
                let face = self.nearer(ray, model).ok_or_else(|| refused("face"))?;
                self.set_plane(face.frame, false);
                self.face = face.loops;
                self.tool = Tool::Select;
                Ok(())
            }
            Tool::Draw(d) if d.pen == Pen::Pick && d.stage != Stage::Axis => {
                let frame = d.frame;
                let face = self.nearer(ray, model).ok_or_else(|| refused("face"))?;
                // The outlines of the face as they are seen along the way out of the plane.
                let loops = face.loops.iter().map(|l| Outline {
                    points: l
                        .points
                        .iter()
                        .map(|p| {
                            let q = frame.inverse(face.frame.point([p[0], p[1], 0.0]));
                            [q[0], q[1]]
                        })
                        .collect(),
                    ..l.clone()
                });
                let loops: Vec<Outline> = loops.collect();
                if let Tool::Draw(d) = &mut self.tool {
                    d.loops.extend(loops);
                }
                Ok(())
            }
            Tool::Draw(_) => {
                let at = at.ok_or_else(|| refused("plane"))?;
                self.put_point(at, reach)
            }
            Tool::Displace(motion, points) => {
                points.push(at.ok_or_else(|| refused("plane"))?);
                let wanted = if *motion == Motion::Rotate { 3 } else { 2 };
                if points.len() < wanted {
                    return Ok(());
                }
                let (motion, points) = (*motion, points.clone());
                self.tool = Tool::Select;
                let by = self
                    .motion(motion, &points)
                    .ok_or_else(|| refused("frame"))?;
                self.displace(&by)
            }
            Tool::Cut => {
                let Some((solid, _)) = self.under_solid(ray) else {
                    return Err(refused("spares"));
                };
                self.toggle_cut(&solid)
            }
            Tool::Start(id, values) => {
                let at = at.ok_or_else(|| refused("plane"))?;
                let (id, values) = (*id, values.clone());
                self.put_start(id, &values, at)?;
                self.tool = Tool::Select;
                Ok(())
            }
            Tool::Reshape(r) => {
                let Some(at) = at else {
                    return Ok(());
                };
                r.corner = near_corner(&r.drawing.loops, at, reach);
                Ok(())
            }
        }
    }

    fn under_solid(&self, ray: Ray) -> Option<(String, f64)> {
        self.bodies
            .iter()
            .filter(|b| b.kind == FormKind::Solid)
            .filter_map(|b| Some((b.form.clone(), hit(&mesh_of(&b.solid)?, ray)?.0)))
            .min_by(|a, b| a.1.total_cmp(&b.1))
    }

    /// Lets the selected voids cut `solid`, or leave it whole when they cut it.
    ///
    /// # Errors
    /// Nothing selected that cuts.
    pub fn toggle_cut(&mut self, solid: &str) -> Result<()> {
        let voids: Vec<String> = self.of_kind(FormKind::Void);
        if voids.is_empty() {
            return Err(refused("spares"));
        }
        self.change(|def| {
            for v in &voids {
                let cut = forming::cuts(def, v, solid);
                forming::set_cut(def, v, solid, !cut)?;
            }
            Ok(())
        })
    }

    /// The selected forms of a kind.
    #[must_use]
    pub fn of_kind(&self, kind: FormKind) -> Vec<String> {
        let of = |k: &&String| {
            self.def
                .forms
                .iter()
                .any(|f| f.key == **k && f.kind == kind)
        };
        self.selected.iter().filter(of).cloned().collect()
    }

    /// Puts a ready start with its origin at the point `at` of the plane.
    ///
    /// # Errors
    /// Numbers that make no body.
    pub fn put_start(&mut self, id: &str, values: &[f64], at: P) -> Result<()> {
        let mut plane = self.plane;
        plane.at = plane.point([at[0], at[1], 0.0]);
        let plane = plane.within(&self.place.undone());
        let keys = self.change(|def| starts::put(def, id, values, &plane))?;
        self.selected = keys;
        Ok(())
    }

    /// The motion in the project that the points say.
    fn motion(&self, motion: Motion, points: &[P]) -> Option<FormFrame> {
        let on = |p: P| self.plane.point([p[0], p[1], 0.0]);
        let (a, b) = (*points.first()?, *points.get(1)?);
        if dist(a, b) < 1.0e-6 {
            return None;
        }
        Some(match motion {
            Motion::Move => forming::shift(sub(on(b), on(a))),
            Motion::Rotate => {
                let c = *points.get(2)?;
                let turn = (c[1] - a[1]).atan2(c[0] - a[0]) - (b[1] - a[1]).atan2(b[0] - a[0]);
                forming::rotation(on(a), self.plane.z, turn)
            }
            Motion::Mirror => {
                let normal = [a[1] - b[1], b[0] - a[0]];
                forming::mirror(on(a), self.plane.way([normal[0], normal[1], 0.0]))
            }
        })
    }

    /// Displaces the selected forms by `by` in the project, or leaves them and makes the copies
    /// that are asked for.
    ///
    /// # Errors
    /// Nothing selected, or too many copies.
    pub fn displace(&mut self, by: &FormFrame) -> Result<()> {
        if self.selected.is_empty() {
            return Err(Error::new(
                archbuilder_commands::error::codes::NOTHING_SELECTED,
            ));
        }
        let by = self.place.within(by).within(&self.place.undone());
        let (keys, copies) = (self.selected.clone(), self.numbers.copies);
        if copies == 0 {
            return self.change(|def| forming::displace(def, &keys, &by));
        }
        let made = self.change(|def| forming::copy(def, &keys, &by, copies))?;
        self.selected = made;
        Ok(())
    }

    /// Adds a point to what is drawn.
    ///
    /// # Errors
    /// Two points that make no shape, and what the last stage makes.
    fn put_point(&mut self, at: P, reach: f64) -> Result<()> {
        let sides = self.numbers.sides;
        let Tool::Draw(d) = &mut self.tool else {
            return Ok(());
        };
        let near = 1.0e-6;
        if d.stage == Stage::Axis {
            if d.open.points.last().is_some_and(|p| dist(*p, at) < near) {
                return Ok(());
            }
            d.open.points.push(at);
            return if d.open.points.len() == 2 {
                self.enter()
            } else {
                Ok(())
            };
        }
        let first = d.open.points.first().copied();
        match d.pen {
            Pen::Rectangle | Pen::Polygon | Pen::Circle => {
                let Some(a) = first else {
                    d.open.points.push(at);
                    return Ok(());
                };
                let made = shape(d.pen, a, at, sides)
                    .ok_or_else(|| Error::new(archbuilder_commands::error::codes::OUTLINE_SHAPE))?;
                d.open = Outline::default();
                d.loops.push(made);
            }
            Pen::Line | Pen::Arc | Pen::Spline | Pen::Pick => {
                if d.pen == Pen::Arc
                    && d.via.is_none()
                    && let Some(last) = d.open.points.last()
                {
                    if dist(*last, at) > near {
                        d.via = Some(at);
                    }
                    return Ok(());
                }
                let closes = d.open.points.len() > 1
                    && first.is_some_and(|f| dist(f, at) <= reach.max(near));
                let to = first.filter(|_| closes).unwrap_or(at);
                if let Some(last) = d.open.points.last().copied() {
                    if dist(last, to) < near {
                        return Ok(());
                    }
                    let bulge = match d.via.take() {
                        Some(via) => {
                            bulge_through(last, via, to).ok_or_else(|| refused("outline"))?
                        }
                        None => 0.0,
                    };
                    if let Some(b) = d.open.bulges.last_mut() {
                        *b = bulge;
                    }
                }
                if closes {
                    close_outline(d);
                } else {
                    d.open.points.push(at);
                    d.open.bulges.push(0.0);
                }
            }
        }
        Ok(())
    }

    /// Enter: closes the outline that is open and goes on, or makes the form.
    ///
    /// # Errors
    /// Why the form cannot be made; what was drawn stays.
    pub fn enter(&mut self) -> Result<()> {
        if let Tool::Reshape(_) = &self.tool {
            return self.apply_outline();
        }
        let Tool::Draw(d) = &mut self.tool else {
            return Ok(());
        };
        let path = matches!(d.kind, Kind::Sweep | Kind::SweepBlend);
        if d.stage != Stage::Axis && !d.open.points.is_empty() {
            let line = matches!(d.pen, Pen::Line | Pen::Arc | Pen::Spline);
            if !line {
                // A first corner without a second is let go.
                d.open = Outline::default();
            } else if path && d.stage == Stage::Base {
                let mut open = std::mem::take(&mut d.open);
                if d.pen == Pen::Spline {
                    open = spline(&open.points, false);
                }
                open.open = true;
                d.loops.push(open);
            } else {
                close_outline(d);
            }
            d.via = None;
        }
        self.next_stage()
    }

    #[allow(clippy::too_many_lines, reason = "one arm per form and stage")]
    fn next_stage(&mut self) -> Result<()> {
        let n = self.numbers.clone();
        let Tool::Draw(d) = &self.tool else {
            return Ok(());
        };
        let d = d.as_ref();
        let go =
            |stage: Stage, frame: FormFrame, base: Vec<Outline>, section: Vec<Outline>| Draft {
                stage,
                pen: if stage == Stage::Axis {
                    Pen::Line
                } else {
                    Pen::Rectangle
                },
                frame,
                loops: Vec::new(),
                open: Outline::default(),
                via: None,
                base,
                section,
                kind: d.kind,
            };
        let sweep = matches!(d.kind, Kind::Sweep | Kind::SweepBlend);
        if d.stage == Stage::Base && (d.loops.is_empty() || sweep && d.loops.len() != 1) {
            return Err(refused(if sweep { "path" } else { "outline" }));
        }
        let next = match (d.kind, d.stage) {
            (Kind::Blend, Stage::Base) => {
                let mut frame = d.frame;
                frame.at = plus(frame.at, frame.z, n.end);
                Some(go(Stage::Top, frame, d.loops.clone(), Vec::new()))
            }
            (Kind::Revolve, Stage::Base) => {
                Some(go(Stage::Axis, d.frame, d.loops.clone(), Vec::new()))
            }
            (Kind::Sweep | Kind::SweepBlend, Stage::Base) => {
                let frame = d
                    .loops
                    .first()
                    .and_then(|p| forming::section_frame(p, 0.0, 0.0, false));
                let frame = frame.ok_or_else(|| refused("path"))?.within(&d.frame);
                Some(go(Stage::Section, frame, d.loops.clone(), Vec::new()))
            }
            (Kind::SweepBlend, Stage::Section) => {
                let path = d.base.first().filter(|p| p.open);
                let frame = path.and_then(|p| forming::section_frame(p, 0.0, n.rise, true));
                let frame = frame.ok_or_else(|| refused("path"))?.within(&self.plane);
                let section = if d.loops.is_empty() {
                    vec![preset(n.section, n.width, n.height, 1.0)]
                } else {
                    d.loops.clone()
                };
                Some(go(Stage::SectionEnd, frame, d.base.clone(), section))
            }
            _ => None,
        };
        if let Some(next) = next {
            self.tool = Tool::Draw(Box::new(next));
            return Ok(());
        }
        let only = |loops: &[Outline]| match loops {
            [one] => Ok(one.clone()),
            _ => Err(refused("outline")),
        };
        let (loops, shape) = match (d.kind, d.stage) {
            (Kind::Blend, _) => (
                d.base.clone(),
                Shape::Blend {
                    top: only(&d.loops)?,
                    start: n.start,
                    end: n.end,
                    twist: n.twist,
                },
            ),
            (Kind::Revolve, _) => {
                let axis = match d.open.points.as_slice() {
                    [a, b] => [*a, *b],
                    _ => return Err(refused("axis")),
                };
                let shape = Shape::Revolve {
                    axis,
                    from: 0.0,
                    angle: n.angle,
                };
                (d.base.clone(), shape)
            }
            (Kind::Sweep, _) => {
                let section = if d.loops.is_empty() {
                    vec![preset(n.section, n.width, n.height, 1.0)]
                } else {
                    d.loops.clone()
                };
                let shape = Shape::Sweep {
                    section,
                    end: None,
                    rise: n.rise,
                };
                (d.base.clone(), shape)
            }
            (Kind::SweepBlend, _) => {
                let end = if d.loops.is_empty() {
                    preset(n.section, n.width, n.height, n.end_size)
                } else {
                    only(&d.loops)?
                };
                let shape = Shape::Sweep {
                    section: d.section.clone(),
                    end: Some(end),
                    rise: n.rise,
                };
                (d.base.clone(), shape)
            }
            (Kind::Extrude, _) => (
                d.loops.clone(),
                Shape::Extrusion {
                    start: n.start,
                    end: n.end,
                    taper: n.taper,
                    twist: n.twist,
                },
            ),
        };
        let drawing = Drawing {
            frame: self.plane.within(&self.place.undone()),
            loops,
        };
        let kind = if self.void {
            FormKind::Void
        } else {
            FormKind::Solid
        };
        let made = self.change(|def| forming::add(def, &drawing, &shape, kind, &n.material));
        match made {
            Ok(keys) => {
                self.selected = keys;
                self.tool = Tool::Select;
                Ok(())
            }
            Err(e) => {
                // The axis is asked for again.
                if let Tool::Draw(d) = &mut self.tool
                    && d.stage == Stage::Axis
                {
                    d.open = Outline::default();
                }
                Err(e)
            }
        }
    }

    /// Opens an outline of the selected form to be changed.
    ///
    /// # Errors
    /// Not one form selected, or no such outline.
    pub fn reshape(&mut self, part: Part) -> Result<()> {
        let [form] = self.selected.as_slice() else {
            return Err(refused("part"));
        };
        let form = form.clone();
        let drawing = forming::drawing(&self.def, &form, part)?;
        self.tool = Tool::Reshape(Box::new(Reshape {
            form,
            part,
            drawing,
            corner: None,
            drag: None,
        }));
        Ok(())
    }

    /// Gives the form the outlines as they are.
    fn apply_outline(&mut self) -> Result<()> {
        let Tool::Reshape(r) = &self.tool else {
            return Ok(());
        };
        let r = r.as_ref().clone();
        self.change(|def| forming::redraw(def, &r.form, r.part, &r.drawing.loops))?;
        self.tool = Tool::Select;
        self.selected = vec![r.form];
        Ok(())
    }

    /// Does `word` to the selected corner: `add` a corner after it, `delete` it, make the side
    /// after it `straight` or an `arc`. Whether it was one of these.
    pub fn corner_word(&mut self, word: &str) -> bool {
        let Tool::Reshape(r) = &mut self.tool else {
            return false;
        };
        let Some((l, k)) = r.corner else {
            return matches!(word, "add" | "delete" | "straight" | "arc");
        };
        let Some(outline) = r.drawing.loops.get_mut(l) else {
            return false;
        };
        let n = outline.points.len();
        if k >= n {
            return false;
        }
        let least = if outline.open { 2 } else { 3 };
        let last = outline.open && k + 1 == n;
        let (a, b) = (outline.points[k], outline.points[(k + 1) % n]);
        let bulge = outline.bulges.get(k).copied().unwrap_or(0.0);
        match word {
            "add" if !last && n < archbuilder_model::family::def::limits::VERTICES => {
                // The middle of the side, on its arc.
                let half = bulge / 2.0;
                let middle = [
                    f64::midpoint(a[0], b[0]) + (b[1] - a[1]) * half,
                    f64::midpoint(a[1], b[1]) - (b[0] - a[0]) * half,
                ];
                let part = bulge / (1.0 + bulge.hypot(1.0));
                outline.points.insert(k + 1, middle);
                outline.bulges[k] = part;
                outline.bulges.insert(k + 1, part);
                r.corner = Some((l, k + 1));
            }
            "delete" if n > least => {
                outline.points.remove(k);
                outline.bulges.remove(k);
                r.corner = None;
            }
            "straight" if !last => outline.bulges[k] = 0.0,
            "arc" if !last => {
                // Out, in, and straight again.
                outline.bulges[k] = if bulge > 0.0 {
                    -0.3
                } else if bulge < 0.0 {
                    0.0
                } else {
                    0.3
                };
            }
            "add" | "delete" | "straight" | "arc" => {}
            _ => return false,
        }
        true
    }

    /// The handles of the one selected form.
    #[must_use]
    pub fn handles(&self, dir: P3) -> Vec<Handle> {
        let ([key], Tool::Select) = (self.selected.as_slice(), &self.tool) else {
            return Vec::new();
        };
        self.handles_of(key)
            .unwrap_or_default()
            .into_iter()
            // What goes towards the eye cannot be pulled.
            .filter(|h| dot(h.way, dir).abs() < 0.97)
            .collect()
    }

    fn handles_of(&self, key: &str) -> Result<Vec<Handle>> {
        let form = self.def.forms.iter().find(|f| f.key == key);
        let form = form.ok_or_else(|| refused("form"))?;
        let drawing = forming::drawing(&self.def, key, Part::Base)?;
        let frame = drawing.frame.within(&self.place);
        let flat = drawing.loops.first().map(Outline::flat).unwrap_or_default();
        let middle = center(&flat);
        let mut out = Vec::new();
        for (dial, value) in forming::dials(&self.def, key)? {
            let (at, way, scale) = match dial {
                Dial::Start | Dial::End => {
                    let start = forming::dials(&self.def, key)?
                        .iter()
                        .find(|(d, _)| *d == Dial::Start)
                        .map_or(0.0, |d| d.1);
                    let at = frame.point([middle[0], middle[1], value - start]);
                    (at, frame.z, 1.0)
                }
                Dial::Rise => {
                    let last = flat.last().copied().unwrap_or(middle);
                    (frame.point([last[0], last[1], value]), frame.z, 1.0)
                }
                Dial::From | Dial::Angle => {
                    // The outline is found at the angle 0; the axis is the x axis of its plane.
                    let from = forming::dials(&self.def, key)?
                        .iter()
                        .find(|(d, _)| *d == Dial::From)
                        .map_or(0.0, |d| d.1);
                    let turn = if dial == Dial::From {
                        from
                    } else {
                        from + value
                    };
                    let r = middle[1];
                    if r < 1.0e-3 {
                        continue;
                    }
                    let (s, c) = turn.sin_cos();
                    // Out at the angle 0 is the y axis of the plane, and it turns to its z axis.
                    let at = frame.point([middle[0], r * c, r * s]);
                    (at, frame.way([0.0, -s, c]), 1.0 / r)
                }
                Dial::Taper | Dial::Twist => continue,
            };
            out.push(Handle {
                grip: Grip::Dial(dial, value),
                at,
                way,
                scale,
            });
        }
        if form.path.is_none() && !form.turned {
            let dials = forming::dials(&self.def, key)?;
            let height = match dials.as_slice() {
                [(_, start), (_, end), ..] => (end - start) / 2.0,
                _ => 0.0,
            };
            for (l, outline) in drawing.loops.iter().enumerate() {
                let n = outline.points.len();
                let side = archbuilder_model::floor::signed_area(&outline.flat()).signum();
                for k in 0..n {
                    let (a, b) = (outline.points[k], outline.points[(k + 1) % n]);
                    let length = dist(a, b);
                    if outline.bulges.get(k).is_some_and(|v| *v != 0.0)
                        || length < 0.05
                        || out.len() > MAX_SIDES
                    {
                        continue;
                    }
                    let way = [
                        (b[1] - a[1]) / length * side,
                        (a[0] - b[0]) / length * side,
                        0.0,
                    ];
                    let m = [f64::midpoint(a[0], b[0]), f64::midpoint(a[1], b[1]), height];
                    out.push(Handle {
                        grip: Grip::Side(l, k),
                        at: frame.point(m),
                        way: frame.way(way),
                        scale: 1.0,
                    });
                }
            }
        }
        Ok(out)
    }

    /// A press: takes a handle, a selected body or a corner. `apart` says how far in pixels a
    /// point of the project is seen from the pointer. Whether something was taken.
    pub fn press(&mut self, ray: Ray, apart: &dyn Fn(P3) -> Option<f64>, ppu: f64) -> bool {
        if matches!(self.tool, Tool::Reshape(_)) {
            let frame = self.working();
            let Some(at) = on_plane(&frame, ray) else {
                return false;
            };
            let reach = HIT_PIXELS / ppu.max(1.0e-9);
            if let Tool::Reshape(r) = &mut self.tool {
                r.drag = near_corner(&r.drawing.loops, at, reach)
                    .map(|(l, k)| Hold::Corner(l, k))
                    .or_else(|| {
                        near_side(&r.drawing.loops, at, reach).map(|(l, k)| Hold::Side(l, k, at))
                    });
                if let Some(Hold::Corner(l, k) | Hold::Side(l, k, _)) = r.drag {
                    r.corner = Some((l, k));
                }
                return r.drag.is_some();
            }
        }
        let Some(dir) = unit(ray.1) else {
            return false;
        };
        let handle = self
            .handles(dir)
            .into_iter()
            .filter_map(|h| Some((apart(h.at).filter(|d| *d <= HIT_PIXELS)?, h)))
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, h)| h);
        let taken = match handle {
            Some(h) => {
                let Some(from) = along(h.at, h.way, ray) else {
                    return false;
                };
                (h, from, h.at)
            }
            None => {
                if !matches!(self.tool, Tool::Select) {
                    return false;
                }
                let Some((_, at)) = self
                    .under(ray)
                    .filter(|(key, _)| self.selected.contains(key))
                else {
                    return false;
                };
                let body = Handle {
                    grip: Grip::Body,
                    at,
                    way: self.plane.z,
                    scale: 1.0,
                };
                (body, 0.0, at)
            }
        };
        // A body goes along the session's plane, or across the view where that is seen from its
        // edge.
        let normal = if dot(self.plane.z, dir).abs() > 0.2 {
            self.plane.z
        } else {
            dir
        };
        self.pull = Some(Pull {
            form: self.selected.first().cloned().unwrap_or_default(),
            handle: taken.0,
            base: self.def.clone(),
            from: taken.1,
            grabbed: taken.2,
            normal,
        });
        true
    }

    /// The pointer moved while something is held; `at` is the snapped point on the plane. Whether
    /// something is.
    pub fn drag(&mut self, ray: Ray, at: Option<P>) -> bool {
        if let Tool::Reshape(r) = &mut self.tool {
            let (Some(hold), Some(at)) = (r.drag, at) else {
                return false;
            };
            match hold {
                Hold::Corner(l, k) => {
                    if let Some(p) = r.drawing.loops.get_mut(l).and_then(|o| o.points.get_mut(k)) {
                        *p = at;
                    }
                }
                Hold::Side(l, k, from) => {
                    let by = [at[0] - from[0], at[1] - from[1]];
                    if let Some(o) = r.drawing.loops.get_mut(l) {
                        let n = o.points.len();
                        for i in [k, (k + 1) % n.max(1)] {
                            if let Some(p) = o.points.get_mut(i) {
                                *p = [p[0] + by[0], p[1] + by[1]];
                            }
                        }
                    }
                    r.drag = Some(Hold::Side(l, k, at));
                }
            }
            return true;
        }
        let Some(pull) = &self.pull else {
            return false;
        };
        let mut def = pull.base.clone();
        let h = pull.handle;
        let made = match h.grip {
            Grip::Body => {
                let Some((o, d)) = unit(ray.1).map(|d| (ray.0, d)) else {
                    return true;
                };
                let slope = dot(pull.normal, d);
                if slope.abs() < 1.0e-3 {
                    return true;
                }
                let t = dot(pull.normal, sub(pull.grabbed, o)) / slope;
                let by = sub(plus(o, d, t), pull.grabbed);
                // Along the axes of the plane in whole steps.
                let p = self.plane;
                let by = [p.x, p.y, p.z].map(|a| step(dot(by, a), STEP));
                let by = p.way(by);
                let by = self
                    .place
                    .within(&forming::shift(by))
                    .within(&self.place.undone());
                forming::displace(&mut def, &self.selected, &by)
            }
            grip => {
                let Some(to) = along(h.at, h.way, ray) else {
                    return true;
                };
                let by = to - pull.from;
                match grip {
                    Grip::Dial(dial, value) => {
                        let angle = matches!(dial, Dial::From | Dial::Angle);
                        let wanted = value + by * h.scale;
                        let wanted = step(wanted, if angle { TURN } else { STEP });
                        forming::turn(&mut def, &pull.form, dial, wanted)
                    }
                    Grip::Side(l, k) => push(&mut def, &pull.form, l, k, step(by, STEP)),
                    Grip::Body => Ok(()),
                }
            }
        };
        // What cannot be is not shown: the form stays as it was last.
        if made.is_ok() {
            self.def = def;
            self.refresh();
        }
        true
    }

    /// The button went up. Whether something was held.
    pub fn release(&mut self) -> bool {
        if let Tool::Reshape(r) = &mut self.tool {
            return r.drag.take().is_some();
        }
        let Some(pull) = self.pull.take() else {
            return false;
        };
        self.keep(pull.base);
        true
    }

    /// Whether something is held.
    #[must_use]
    pub fn holding(&self) -> bool {
        self.pull.is_some() || matches!(&self.tool, Tool::Reshape(r) if r.drag.is_some())
    }

    /// The value of what is pulled: its length or its angle.
    #[must_use]
    pub fn pulled(&self) -> Option<(P3, Dial, f64)> {
        let pull = self.pull.as_ref()?;
        let Grip::Dial(dial, _) = pull.handle.grip else {
            return None;
        };
        let value = forming::dials(&self.def, &pull.form)
            .ok()?
            .into_iter()
            .find(|(d, _)| *d == dial)?
            .1;
        Some((pull.handle.at, dial, value))
    }

    /// Typed numbers: the size of what is drawn from its first point, a point `x y` where nothing
    /// is begun, the length of a line along the pointer, or how far a displacement goes.
    ///
    /// # Errors
    /// Numbers that give no shape.
    pub fn typed(&mut self, numbers: &[f64]) -> Result<bool> {
        let cursor = self.cursor;
        let toward = |from: P, length: f64| -> Option<P> {
            let c = cursor?;
            let far = dist(from, c);
            (far > 1.0e-9).then(|| {
                [
                    from[0] + (c[0] - from[0]) / far * length,
                    from[1] + (c[1] - from[1]) / far * length,
                ]
            })
        };
        let at = match &self.tool {
            Tool::Draw(d) => match (d.from(), d.pen, numbers) {
                (None, _, [x, y]) => Some([*x, *y]),
                (Some(a), Pen::Rectangle, [w, h]) if d.stage != Stage::Axis => {
                    // Towards the pointer.
                    let sign =
                        |k: usize| cursor.map_or(1.0, |c| if c[k] < a[k] { -1.0 } else { 1.0 });
                    Some([a[0] + w * sign(0), a[1] + h * sign(1)])
                }
                (Some(a), Pen::Circle | Pen::Polygon, [r]) => {
                    Some(toward(a, *r).unwrap_or([a[0] + r, a[1]]))
                }
                (Some(a), _, [length]) => toward(a, *length),
                (Some(a), _, [x, y]) => Some([a[0] + x, a[1] + y]),
                _ => None,
            },
            Tool::Displace(motion, points) => match (points.last(), motion, numbers) {
                (None, _, [x, y]) => Some([*x, *y]),
                (Some(a), Motion::Move, [length]) => toward(*a, *length),
                (Some(a), Motion::Move | Motion::Mirror, [x, y]) => Some([a[0] + x, a[1] + y]),
                _ => None,
            },
            Tool::Start(..) => match numbers {
                [x, y] => Some([*x, *y]),
                _ => None,
            },
            _ => None,
        };
        let Some(at) = at else {
            return Ok(false);
        };
        let frame = self.working();
        let o = frame.point([at[0], at[1], 1.0]);
        self.click((o, frame.z.map(|v| -v)), Some(at), None, 1.0e9, false)?;
        Ok(true)
    }

    /// Turns the selection about the first point by a typed angle.
    ///
    /// # Errors
    /// As [`Self::displace`].
    pub fn typed_angle(&mut self, angle: f64) -> Result<bool> {
        let Tool::Displace(Motion::Rotate, points) = &self.tool else {
            return Ok(false);
        };
        let Some(c) = points.first() else {
            return Ok(false);
        };
        let by = forming::rotation(self.plane.point([c[0], c[1], 0.0]), self.plane.z, angle);
        self.tool = Tool::Select;
        self.displace(&by).map(|()| true)
    }

    /// Sets a number of the selected forms that have it, as one step back.
    ///
    /// # Errors
    /// A number a form cannot be made with.
    pub fn set_dial(&mut self, dial: Dial, value: f64) -> Result<()> {
        let keys = self.selected.clone();
        let on = Some((dial, keys.clone()));
        let again = self.typing == on;
        let steps = self.undo.len();
        self.change(|def| {
            for key in &keys {
                if forming::dials(def, key)?.iter().any(|(d, _)| *d == dial) {
                    forming::turn(def, key, dial, value)?;
                }
            }
            Ok(())
        })?;
        if again && self.undo.len() > steps {
            self.undo.pop();
        }
        self.typing = on;
        Ok(())
    }

    /// The lines, handles and marks of the session. `solid` says that the bodies themselves are
    /// drawn, as in a 3D view.
    #[must_use]
    pub fn overlays(&self, dir: P3, ppu: f64, solid: bool) -> Vec<ProductOverlay> {
        let mut out = Vec::new();
        for b in &self.bodies {
            let chosen = self.selected.contains(&b.form);
            if solid && !chosen && b.kind == FormKind::Solid {
                continue;
            }
            let color = match (chosen, b.kind) {
                (true, _) => OverlayColor::Selection,
                (false, FormKind::Void) => OverlayColor::Rgba([220, 90, 60, 230]),
                (false, FormKind::Solid) => OverlayColor::Accent,
            };
            out.extend(edges(&b.solid).into_iter().map(|[p, q]| {
                ProductOverlay::Path {
                    points: vec![p, q],
                    dashed: b.kind == FormKind::Void,
                }
                .colored(color)
            }));
        }
        self.draw_plane(&mut out);
        let half = HANDLE_HALF / ppu.max(1.0e-9);
        for h in self.handles(dir) {
            out.extend(mark(&h, dir, half));
        }
        match &self.tool {
            Tool::Draw(d) => self.draw_draft(d, &mut out),
            Tool::Reshape(r) => self.draw_outline(r, half, &mut out),
            Tool::Displace(_, points) => {
                let on = |p: P| point(self.plane.point([p[0], p[1], 0.0]));
                let line: Vec<Point3> = points.iter().copied().chain(self.cursor).map(on).collect();
                if line.len() > 1 {
                    out.push(ProductOverlay::Path {
                        points: line,
                        dashed: true,
                    });
                }
            }
            Tool::Start(id, values) => {
                if let Some(at) = self.cursor {
                    let mut plane = self.plane;
                    plane.at = plane.point([at[0], at[1], 0.0]);
                    out.extend(ghost(&self.def.header, id, values, &plane));
                }
            }
            _ => {}
        }
        out
    }

    /// The plane, when it is not the level: a sheet with its axes around what is drawn.
    fn draw_plane(&self, out: &mut Vec<ProductOverlay>) {
        if self.on_level {
            return;
        }
        let f = self.plane;
        let mut r: [f64; 4] = [-0.5, -0.5, 1.5, 1.5];
        for b in &self.bodies {
            for v in b.solid.vertices() {
                let q = f.inverse([v.x, v.y, v.z]);
                if q[2].abs() < 1.0e-6 {
                    r = [
                        r[0].min(q[0] - 0.5),
                        r[1].min(q[1] - 0.5),
                        r[2].max(q[0] + 0.5),
                        r[3].max(q[1] + 0.5),
                    ];
                }
            }
        }
        let at = |x: f64, y: f64| point(f.point([x, y, 0.0]));
        let ring = vec![
            at(r[0], r[1]),
            at(r[2], r[1]),
            at(r[2], r[3]),
            at(r[0], r[3]),
        ];
        out.push(
            ProductOverlay::Fill {
                rings: vec![ring.clone()],
            }
            .colored(OverlayColor::Rgba([90, 150, 230, 36])),
        );
        let closed = ring.iter().chain(ring.first()).copied().collect();
        out.push(
            ProductOverlay::Path {
                points: closed,
                dashed: true,
            }
            .colored(OverlayColor::Datum),
        );
        for (x, y, color) in [
            (0.5, 0.0, OverlayColor::Rgba([210, 70, 60, 255])),
            (0.0, 0.5, OverlayColor::Rgba([70, 160, 80, 255])),
        ] {
            out.push(
                ProductOverlay::Line {
                    from: at(0.0, 0.0),
                    to: at(x, y),
                }
                .colored(color),
            );
        }
    }

    fn draw_draft(&self, d: &Draft, out: &mut Vec<ProductOverlay>) {
        let line = |frame: &FormFrame, outline: &Outline| {
            let mut flat = outline.flat();
            if !outline.open {
                flat.extend(flat.first().copied());
            }
            ProductOverlay::Path {
                points: flat
                    .iter()
                    .map(|p| point(frame.point([p[0], p[1], 0.0])))
                    .collect(),
                dashed: false,
            }
        };
        out.extend(d.loops.iter().map(|l| line(&d.frame, l)));
        out.extend(
            d.base
                .iter()
                .map(|l| line(&self.plane, l).colored(OverlayColor::Muted)),
        );
        // What the next click would make.
        let mut open = d.open.clone();
        open.open = true;
        if let Some(c) = self.cursor.filter(|_| !open.points.is_empty()) {
            let first = open.points[0];
            match d.pen {
                Pen::Rectangle | Pen::Polygon | Pen::Circle if d.stage != Stage::Axis => {
                    match shape(d.pen, first, c, self.numbers.sides) {
                        Some(made) => out.push(line(&d.frame, &made)),
                        None => open.points.push(c),
                    }
                }
                _ => {
                    let last = open.points[open.points.len() - 1];
                    let bulge = d.via.and_then(|via| bulge_through(last, via, c));
                    if let (Some(bulge), Some(b)) = (bulge, open.bulges.last_mut()) {
                        *b = bulge;
                    }
                    open.points.push(c);
                    open.bulges.push(0.0);
                }
            }
        }
        if d.pen == Pen::Spline && d.stage != Stage::Axis {
            open = spline(&open.points, false);
        }
        open.bulges.resize(open.points.len(), 0.0);
        if open.points.len() > 1 {
            out.push(line(&d.frame, &open));
        }
    }

    fn draw_outline(&self, r: &Reshape, half: f64, out: &mut Vec<ProductOverlay>) {
        let frame = r.drawing.frame.within(&self.place);
        let at = |p: P| point(frame.point([p[0], p[1], 0.0]));
        for (l, outline) in r.drawing.loops.iter().enumerate() {
            let mut flat = outline.flat();
            if !outline.open {
                flat.extend(flat.first().copied());
            }
            out.push(
                ProductOverlay::Path {
                    points: flat.into_iter().map(at).collect(),
                    dashed: false,
                }
                .colored(OverlayColor::Selection),
            );
            for (k, p) in outline.points.iter().enumerate() {
                let chosen = r.corner == Some((l, k));
                let square = [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]]
                    .map(|d: P| at([p[0] + d[0] * half, p[1] + d[1] * half]));
                out.push(
                    ProductOverlay::Fill {
                        rings: vec![square.to_vec()],
                    }
                    .colored(if chosen {
                        OverlayColor::Rgba([255, 170, 0, 255])
                    } else {
                        OverlayColor::Rgba([60, 120, 220, 255])
                    }),
                );
            }
        }
    }
}

impl Draft {
    fn from(&self) -> Option<P> {
        self.via.or(self.open.points.last().copied())
    }
}

/// Closes the open outline of a draft when it has enough points.
fn close_outline(d: &mut Draft) {
    let mut open = std::mem::take(&mut d.open);
    if d.pen == Pen::Spline {
        open = spline(&open.points, true);
    }
    open.open = false;
    let round = open.points.len() == 2 && open.bulges.iter().any(|b| *b != 0.0);
    if open.points.len() > 2 || round {
        d.loops.push(open);
    }
}

fn center(points: &[P]) -> P {
    let (lo, hi) = points
        .iter()
        .fold(([f64::MAX; 2], [f64::MIN; 2]), |(lo, hi), p| {
            (
                [lo[0].min(p[0]), lo[1].min(p[1])],
                [hi[0].max(p[0]), hi[1].max(p[1])],
            )
        });
    [f64::midpoint(lo[0], hi[0]), f64::midpoint(lo[1], hi[1])]
}

fn near_corner(loops: &[Outline], at: P, reach: f64) -> Option<(usize, usize)> {
    let all = loops.iter().enumerate().flat_map(|(l, o)| {
        o.points
            .iter()
            .enumerate()
            .map(move |(k, p)| (l, k, dist(*p, at)))
    });
    all.filter(|(_, _, d)| *d <= reach)
        .min_by(|a, b| a.2.total_cmp(&b.2))
        .map(|(l, k, _)| (l, k))
}

fn near_side(loops: &[Outline], at: P, reach: f64) -> Option<(usize, usize)> {
    for (l, o) in loops.iter().enumerate() {
        let n = o.points.len();
        for k in 0..if o.open { n.saturating_sub(1) } else { n } {
            let bulge = o.bulges.get(k).copied().unwrap_or(0.0);
            let (a, b) = (o.points[k], o.points[(k + 1) % n]);
            let mut flat = archbuilder_model::floor::flatten_edge(a, b, bulge, 0.002);
            flat.push(b);
            let close = flat.windows(2).any(|w| {
                let d = [w[1][0] - w[0][0], w[1][1] - w[0][1]];
                let l2 = d[0] * d[0] + d[1] * d[1];
                let t = if l2 > 0.0 {
                    (((at[0] - w[0][0]) * d[0] + (at[1] - w[0][1]) * d[1]) / l2).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                dist([w[0][0] + d[0] * t, w[0][1] + d[1] * t], at) <= reach
            });
            if close {
                return Some((l, k));
            }
        }
    }
    None
}

/// Moves the side `k` of the outline `l` of a form outward by `by`.
fn push(def: &mut Definition, form: &str, l: usize, k: usize, by: f64) -> Result<()> {
    let mut drawing = forming::drawing(def, form, Part::Base)?;
    let outline = drawing.loops.get(l).ok_or_else(|| refused("outline"))?;
    // The way out of a hole is into the material.
    let new = forming::pushed(outline, k, by).ok_or_else(|| refused("outline"))?;
    drawing.loops[l] = new;
    forming::redraw(def, form, Part::Base, &drawing.loops)
}

fn mesh_of(solid: &Polyhedron) -> Option<TriMesh> {
    TriMesh::from_polyhedron(solid, &Tolerance::DEFAULT, &Limits::DEFAULT).ok()
}

/// The edges of `solid` that are seen as edges.
fn edges(solid: &Polyhedron) -> Vec<[Point3; 2]> {
    let Some(mesh) = mesh_of(solid) else {
        return Vec::new();
    };
    let pairs = arc_mesh::features::outline_edges(
        &mesh,
        arc_gpu::FEATURE_EDGE_ANGLE,
        &Tolerance::DEFAULT,
        &Limits::DEFAULT,
    )
    .unwrap_or_default();
    let at = |i: u32| mesh.positions().get(i as usize).copied();
    pairs
        .into_iter()
        .take(MAX_LINES)
        .filter_map(|[a, b]| Some([at(a)?, at(b)?]))
        .collect()
}

/// The edges a ready start would have on `plane` of the project.
fn ghost(header: &Header, id: &str, values: &[f64], plane: &FormFrame) -> Vec<ProductOverlay> {
    let mut def = empty(&header.name, header.category, header.id);
    if starts::put(&mut def, id, values, plane).is_err() {
        return Vec::new();
    }
    let bodies = eval::bodies(&def).unwrap_or_default();
    bodies
        .iter()
        .flat_map(|b| edges(&b.solid))
        .map(|[p, q]| ProductOverlay::Path {
            points: vec![p, q],
            dashed: false,
        })
        .collect()
}

/// The mark of a handle: an arrow for a number, a square for a side.
fn mark(h: &Handle, dir: P3, half: f64) -> Vec<ProductOverlay> {
    // Across the way and the view, so that it is seen flat.
    let w = h.way;
    let across = [
        w[1] * dir[2] - w[2] * dir[1],
        w[2] * dir[0] - w[0] * dir[2],
        w[0] * dir[1] - w[1] * dir[0],
    ];
    let Some(across) = unit(across) else {
        return Vec::new();
    };
    let at = |a: f64, b: f64| point(plus(plus(h.at, w, a * half), across, b * half));
    let (ring, color) = match h.grip {
        Grip::Side(..) => (
            vec![at(-0.8, -0.8), at(0.8, -0.8), at(0.8, 0.8), at(-0.8, 0.8)],
            OverlayColor::Rgba([60, 120, 220, 255]),
        ),
        _ => (
            vec![at(3.2, 0.0), at(0.8, 1.3), at(0.8, -1.3)],
            OverlayColor::Rgba([240, 140, 20, 255]),
        ),
    };
    let mut out = vec![ProductOverlay::Fill { rings: vec![ring] }.colored(color)];
    if !matches!(h.grip, Grip::Side(..)) {
        out.push(
            ProductOverlay::Line {
                from: point(h.at),
                to: at(0.8, 0.0),
            }
            .colored(color),
        );
    }
    out
}

/// Adds the bodies of the session whose project has the record `project` to `extraction`: what the
/// forms make together, and the voids of it that are seen through.
///
/// # Errors
/// Those of the meshes.
pub fn draw(project: ObjectId, extraction: &mut Extraction) -> Result<()> {
    let all = SESSIONS.lock().unwrap_or_else(PoisonError::into_inner);
    let session = all
        .iter()
        .flat_map(HashMap::values)
        .find(|s| s.project == Some(project));
    let Some(session) = session else {
        return Ok(());
    };
    let mut put = |solid: &Polyhedron, color: arc_base::Color| -> Result<()> {
        let mesh = TriMesh::from_polyhedron(solid, &Tolerance::DEFAULT, &Limits::DEFAULT)?;
        let origin = solid.centroid();
        let geometry = extraction.add_geometry(mesh, origin);
        extraction.items.push(RenderItem::Mesh(MeshItem {
            geometry,
            origin,
            instances: vec![MeshInstance::new(color)],
        }));
        Ok(())
    };
    match &session.result {
        Ok(solids) => {
            for s in solids {
                put(&s.solid, crate::extract_component::color(&s.material))?;
            }
        }
        // Nothing is left of them: each form is still seen.
        Err(_) => {
            for b in session.bodies.iter().filter(|b| b.kind == FormKind::Solid) {
                put(&b.solid, arc_base::Color { a: 0.4, ..VOID })?;
            }
        }
    }
    for b in session.bodies.iter().filter(|b| b.kind == FormKind::Void) {
        put(&b.solid, VOID)?;
    }
    Ok(())
}

/// The face of the model that the ray meets first, with how far it is. What `hidden` names is not
/// there.
#[must_use]
pub fn face_under(snapshot: &Snapshot, hidden: &[ObjectId], ray: Ray) -> Option<(f64, Drawing)> {
    crate::photo::meshes_on(snapshot, hidden, ray)
        .iter()
        .filter_map(|m| hit(m, ray).map(|(far, k)| (far, k, m)))
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .and_then(|(far, k, mesh)| Some((far, forming::face_of(mesh, k)?)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_smooth_line_goes_through_its_points_without_a_corner() {
        let points = [[0.0, 0.0], [1.0, 1.0], [2.0, 0.0], [3.0, 2.0]];
        for closed in [false, true] {
            let line = spline(&points, closed);
            for p in points {
                assert!(line.points.iter().any(|q| dist(*q, p) < 1.0e-9));
            }
            // The direction at the end of each arc is that at the start of the next.
            let n = line.points.len();
            let way = |k: usize, end: bool| {
                let (a, b) = (line.points[k % n], line.points[(k + 1) % n]);
                let half = 2.0 * line.bulges[k % n].atan();
                let chord = (b[1] - a[1]).atan2(b[0] - a[0]);
                if end { chord + half } else { chord - half }
            };
            for k in 0..if closed { n } else { n - 2 } {
                let turn = way(k, true) - way(k + 1, false);
                assert!(
                    turn.sin().abs() < 1.0e-6 && turn.cos() > 0.0,
                    "{closed} {k}"
                );
            }
        }
    }
}
