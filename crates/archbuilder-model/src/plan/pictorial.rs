//! The line drawing of a 3D view for a sheet: the solids the sections draw, seen along the
//! camera's direction, with the hidden lines left out. For a perspective camera the solids are
//! projected first, which keeps lines straight and faces flat, and the result is drawn in parallel.

use arc_base::math::{Matrix4, Point3, Transform3, Vector3};
use arc_geom::{ClipSide, Plane3, Polyhedron};
use arc_mesh::TriMesh;
use arc_view::ViewDirection;

use super::surface::Surfaces;
use super::{
    Arc, BTreeMap, Cancel, Detail, DetailLevel, Filter, Geometry, LAP, Limits, MODEL_VIEW, Mutex,
    Object, ObjectId, Pass, PlanRange, Point2, Result, Snapshot, SourceObject, Store, Tolerance,
    VERTICAL_REACH, VerticalSource, ViewDef, ViewResult, ViewSource, VisibilityClass, WALL, Wall,
    build_view, cached, cleanup, curve, deps, failed, flatten, hide, hide_structure, occluded,
    phase_overrides, phased, spatial, wall_seams,
};
use crate::model_view::{Camera, ModelView};
use crate::view::Category;

static PICTORIAL: Store<ViewResult> = Mutex::new(Vec::new());

/// Where a view without a camera of its own is seen from: the south-east, from above.
const FROM: [f64; 3] = [1.0, -1.0, 0.8];

/// How near to the eye a perspective drawing starts, as a part of the distance to the target.
const NEAR: f64 = 0.02;

/// How points of the model come onto the paper: a frame and, for a perspective camera, the
/// distance from the eye to the target, which is the origin of the frame. What lies at the target
/// has its true size.
#[derive(Clone, Copy)]
struct Lens {
    frame: ViewDirection,
    eye: Option<f64>,
}

impl Lens {
    fn of(camera: Option<&Camera>) -> Result<Self> {
        let frame = direction(camera)?;
        let eye = camera
            .filter(|c| c.perspective)
            .map(|c| (Point3::from(c.eye) - Point3::from(c.target)).norm());
        Ok(Self { frame, eye })
    }

    /// The place of `point` on the paper, z toward the eye, and how much larger it is drawn there.
    fn to_paper(self, point: Point3) -> (Point3, f64) {
        let p = self.frame.to_view(point);
        match self.eye {
            Some(eye) => {
                let zoom = eye / (eye - p.z).max(NEAR * eye);
                (
                    Point3::new(p.x * zoom, p.y * zoom, eye * (zoom - 1.0)),
                    zoom,
                )
            }
            None => (p, 1.0),
        }
    }

    /// The wall in front of the eye before which nothing is drawn.
    fn front(self) -> Result<Option<Plane3>> {
        self.eye
            .map(|eye| {
                let at = |z| self.frame.to_world(Point3::new(0.0, 0.0, z));
                let near = (1.0 - 2.0 * NEAR) * eye;
                Plane3::new(at(near), at(0.0) - at(near))
            })
            .transpose()
    }

    /// `geometry` in the coordinates of the paper; `None` for what cannot be drawn there.
    fn project(self, geometry: Geometry) -> Option<Geometry> {
        if self.eye.is_none() {
            return Some(geometry);
        }
        let limits = &Limits::DEFAULT;
        let mesh = match geometry {
            Geometry::Mesh(mesh) => mesh,
            Geometry::Solid(s) => TriMesh::from_polyhedron(&s, &Tolerance::DEFAULT, limits).ok()?,
            _ => return None,
        };
        let points = mesh.positions().iter().map(|p| self.to_paper(*p).0);
        TriMesh::new(points.collect(), mesh.triangles().to_vec(), limits)
            .ok()
            .map(Geometry::Mesh)
    }

    /// The frame the projected solids are drawn in.
    fn drawn(self) -> ViewDirection {
        self.eye.map_or(self.frame, |_| ViewDirection::Plan)
    }
}

/// The frame of a view seen by `camera`: y up on the paper and z toward the eye, from the target.
///
/// # Errors
/// `view.definition.invalid` for a camera whose eye is its target.
fn direction(camera: Option<&Camera>) -> Result<ViewDirection> {
    let back = camera.map_or(Vector3::from(FROM), |c| {
        Point3::from(c.eye) - Point3::from(c.target)
    });
    // Seen from straight above or below, north is up.
    let level = back.x.hypot(back.y);
    let right = if level > 1.0e-6 * back.norm() {
        Vector3::new(-back.y, back.x, 0.0)
    } else {
        Vector3::x()
    };
    let origin = camera.map_or(Point3::origin(), |c| Point3::from(c.target));
    ViewDirection::frame(origin, right, back.cross(&right))
}

/// How far a view draws elements from their place ([`crate::explode`]).
type Moved = BTreeMap<ObjectId, [f64; 3]>;

/// `geometry` moved by `by`; `None` for what cannot be there.
fn shifted(geometry: Geometry, by: [f64; 3]) -> Option<Geometry> {
    let by = Transform3::from_matrix_unchecked(Matrix4::new_translation(&Vector3::from(by)));
    match geometry {
        Geometry::Mesh(mesh) => mesh.transformed(&by).ok().map(Geometry::Mesh),
        Geometry::Solid(s) => s
            .transformed(&by, &Tolerance::DEFAULT, &Limits::DEFAULT)
            .ok()
            .map(Geometry::Solid),
        _ => None,
    }
}

/// The solids of a [`VerticalSource`] inside a box, on the paper.
struct Boxed<'a> {
    source: &'a VerticalSource<'a>,
    lens: Lens,
    walls: Vec<Plane3>,
    /// `None` at the coarse level of detail.
    surfaces: Option<Surfaces>,
    /// How far the view draws elements from their place.
    moved: &'a Moved,
}

impl Boxed<'_> {
    fn new<'a>(
        source: &'a VerticalSource<'a>,
        lens: Lens,
        corners: Option<([f64; 3], [f64; 3])>,
        surfaces: Option<Surfaces>,
        moved: &'a Moved,
    ) -> Result<Boxed<'a>> {
        let mut walls = Vec::from_iter(lens.front()?);
        if let Some((lo, hi)) = corners {
            for axis in [Vector3::x(), Vector3::y(), Vector3::z()] {
                walls.push(Plane3::new(Point3::from(lo), axis)?);
                walls.push(Plane3::new(Point3::from(hi), -axis)?);
            }
        }
        Ok(Boxed {
            source,
            lens,
            walls,
            surfaces,
            moved,
        })
    }

    /// The part of `solid` inside the box; whole when a wall of the box only touches it.
    fn inside(&self, solid: Polyhedron) -> Option<Polyhedron> {
        let mut kept = solid;
        for wall in &self.walls {
            match kept.clip(
                wall,
                ClipSide::Positive,
                0,
                &Tolerance::DEFAULT,
                &Limits::DEFAULT,
            ) {
                Ok(part) => kept = part?,
                Err(_) => {
                    let inside = |p: &Point3| (p - wall.origin()).dot(&wall.normal()) > 0.0;
                    kept.vertices().iter().any(inside).then_some(())?;
                }
            }
        }
        Some(kept)
    }

    fn holds(&self, points: &[Point3]) -> bool {
        self.walls.iter().all(|wall| {
            points
                .iter()
                .any(|p| (p - wall.origin()).dot(&wall.normal()) > 0.0)
        })
    }
}

impl ViewSource for Boxed<'_> {
    fn objects(&self, def: &ViewDef) -> Result<Vec<ObjectId>> {
        self.source.objects(def)
    }

    fn object(&self, id: ObjectId, def: &ViewDef) -> Result<Option<SourceObject>> {
        let Some(mut object) = self.source.object(id, def)? else {
            return Ok(None);
        };
        let by = self.moved.get(&id);
        object.parts = std::mem::take(&mut object.parts)
            .into_iter()
            .filter_map(|mut part| {
                if let Some(by) = by {
                    part.geometry = shifted(part.geometry, *by)?;
                }
                part.geometry = match part.geometry {
                    Geometry::Solid(solid) => Geometry::Solid(self.inside(solid)?),
                    // shortcut: a mesh on the border of the box stays whole; clip it when it shows.
                    Geometry::Mesh(mesh) if !self.holds(mesh.positions()) => return None,
                    other => other,
                };
                Some(part)
            })
            .collect();
        if let Some(surfaces) = &self.surfaces {
            // In a perspective a face that looks away from the picture may be seen from the side.
            let facing = (self.lens.eye.is_none()).then_some(def.direction);
            let cover = self.source.cover(id);
            surfaces.add(&mut object.parts, cover.as_deref(), facing);
        }
        object.parts = std::mem::take(&mut object.parts)
            .into_iter()
            .filter_map(|mut part| {
                part.geometry = self.lens.project(part.geometry)?;
                Some(part)
            })
            .collect();
        Ok((!object.parts.is_empty()).then_some(object))
    }
}

fn definition(settings: &ModelView, lens: Lens) -> Result<ViewDef> {
    let mut def = ViewDef::plan(PlanRange::new(VERTICAL_REACH, -VERTICAL_REACH, None));
    def.crease_angle = super::CREASE;
    def.direction = lens.drawn();
    // What stands beside the eye would spread over the whole sheet.
    if let Some(camera) = settings.camera.as_ref().filter(|c| c.perspective) {
        let half = camera.height() / 2.0;
        def.crop = Some(arc_view::crop_rectangle(
            Point2::new(-2.0 * half, -half),
            Point2::new(2.0 * half, half),
            &Tolerance::DEFAULT,
        )?);
    }
    def.scale = settings.scale;
    def.detail = match settings.detail {
        Detail::Coarse => DetailLevel::Coarse,
        Detail::Medium => DetailLevel::Medium,
        Detail::Fine => DetailLevel::Fine,
    };
    for category in Category::ALL {
        if !settings.shows(category) {
            def.overrides
                .by_category
                .insert(category.key().to_owned(), hide());
        }
    }
    for id in &settings.hidden {
        def.overrides.by_object.insert(*id, hide());
    }
    Ok(def)
}

/// What a 3D view shows and how it is seen, for a picture that lies under its line drawing.
#[derive(Debug, Clone)]
pub struct Seen {
    /// The elements drawn.
    pub shown: Vec<ObjectId>,
    /// The bodies of the elements whose type was asked for, at their place.
    pub bodies: Vec<(ObjectId, TriMesh)>,
    /// How far each is drawn from its place, for those that are.
    pub moved: BTreeMap<ObjectId, [f64; 3]>,
    /// The box outside which nothing is drawn: its lowest and highest corner.
    pub section: Option<[[f64; 3]; 2]>,
    /// Where the origin of the drawing lies in the model.
    pub origin: [f64; 3],
    /// The unit vectors right and up on the paper and toward the eye.
    pub axes: [[f64; 3]; 3],
    /// How far the eye is from the origin; `None` without perspective.
    pub eye: Option<f64>,
    /// The display settings of the view.
    pub look: crate::view_look::Look,
}

/// What the 3D view record `view` shows, with the bodies of the elements of the types `bodied`
/// takes; `None` for another record.
#[must_use]
pub fn seen(
    snapshot: &Snapshot,
    view: &Arc<Object>,
    bodied: impl Fn(&str) -> bool,
) -> Option<Seen> {
    let settings = crate::model_view::effective(snapshot, view).filter(|v| !v.is_drawing())?;
    let source = source_of(snapshot, view, settings.scale);
    let lens = Lens::of(settings.camera.as_ref()).ok()?;
    let mut def = definition(&settings, lens).ok()?;
    crate::graphics::apply(snapshot, Some(view), || source.ids(), &mut def.overrides);
    phase_overrides(&mut def, &source.phased);
    hide_structure(&mut def, MODEL_VIEW, view);
    let mut shown = source.ids();
    shown.retain(|id| {
        let category = spatial::type_of(snapshot, *id)
            .zip(spatial::get(snapshot, *id))
            .and_then(|(key, o)| Category::of_element(&key, &o.values))
            .map_or("", Category::key);
        def.overrides.of(*id, category).visible != Some(false)
    });
    let mut bodies = Vec::new();
    for id in &shown {
        if spatial::type_of(snapshot, *id).is_some_and(|key| bodied(&key))
            && let Ok(Some(object)) = source.object(*id, &def)
        {
            let meshes = object
                .parts
                .into_iter()
                .filter_map(|part| match part.geometry {
                    Geometry::Mesh(mesh) => Some(TriMesh::clone(&mesh)),
                    Geometry::Solid(s) => {
                        TriMesh::from_polyhedron(&s, &Tolerance::DEFAULT, &Limits::DEFAULT).ok()
                    }
                    _ => None,
                });
            bodies.extend(meshes.map(|mesh| (*id, mesh)));
        }
    }
    let look = crate::view_look::of_view(snapshot, view)
        .map(|(_, look)| look)
        .unwrap_or_default();
    let at = |x, y, z| lens.frame.to_world(Point3::new(x, y, z));
    let origin = at(0.0, 0.0, 0.0);
    let axis = |p: Point3| [p.x - origin.x, p.y - origin.y, p.z - origin.z];
    Some(Seen {
        shown,
        bodies,
        moved: crate::explode::offsets(snapshot, Some(view), look.explode),
        section: corners_of(snapshot, &settings).map(|(lo, hi)| [lo, hi]),
        origin: [origin.x, origin.y, origin.z],
        axes: [
            axis(at(1.0, 0.0, 0.0)),
            axis(at(0.0, 1.0, 0.0)),
            axis(at(0.0, 0.0, 1.0)),
        ],
        eye: lens.eye,
        look,
    })
}

/// The section box of a view that has one.
fn corners_of(snapshot: &Snapshot, settings: &ModelView) -> Option<([f64; 3], [f64; 3])> {
    settings
        .section_box
        .then(|| {
            settings
                .corners
                .or_else(|| crate::model_view::bounds(snapshot, None))
        })
        .flatten()
}

fn source_of<'a>(snapshot: &'a Snapshot, view: &Arc<Object>, scale: f64) -> VerticalSource<'a> {
    let mut source = VerticalSource {
        snapshot,
        buildings: spatial::buildings(snapshot).iter().map(|b| b.id).collect(),
        scale,
        materials: std::cell::OnceCell::new(),
        phased: BTreeMap::new(),
        runs: crate::selection::of_view(snapshot, view.id).is_some(),
    };
    source.phased = phased(snapshot, view, source.ids());
    source
}

/// The drawing of the 3D view record `view`, rebuilt only when what it reads changed. `None` for
/// another record or a cancelled build; a build that fails gives an empty drawing whose diagnostic
/// says why.
#[must_use]
pub fn build_pictorial(
    snapshot: &Snapshot,
    view: &Arc<Object>,
    cancel: &Cancel,
) -> Option<Arc<ViewResult>> {
    if let Some(seen) = crate::design_option::seen_by(snapshot, view.id) {
        return build_pictorial(&seen, view, cancel);
    }
    let settings = crate::model_view::effective(snapshot, view).filter(|v| !v.is_drawing())?;
    let source = source_of(snapshot, view, settings.scale);
    let key = Filter::default().key();
    let look = crate::view_look::of_view(snapshot, view).map(|(_, look)| look);
    let look = look.unwrap_or_default();
    let moved = crate::explode::offsets(snapshot, Some(view), look.explode);
    let made = || {
        let corners = corners_of(snapshot, &settings);
        let drawn = Lens::of(settings.camera.as_ref()).and_then(|lens| {
            let mut def = definition(&settings, lens)?;
            crate::graphics::apply(snapshot, Some(view), || source.ids(), &mut def.overrides);
            phase_overrides(&mut def, &source.phased);
            hide_structure(&mut def, MODEL_VIEW, view);
            let surfaces =
                (settings.detail != Detail::Coarse && !look.white).then(|| source.surfaces());
            let boxed = Boxed::new(&source, lens, corners, surfaces, &moved)?;
            let seen = occluded::seen(&boxed, &def)?;
            let mut whole = build_view(&def, &seen, &Tolerance::DEFAULT, cancel)?;
            without_seams(snapshot, lens, &moved, &mut whole);
            super::surface::soften(&mut whole, settings.scale);
            by_hand(&mut whole, look.hand);
            Ok(whole)
        });
        drawn.unwrap_or_else(|error| failed(view.id, error))
    };
    let stored = cached(
        &PICTORIAL,
        view.id,
        key,
        deps(snapshot, view, Pass::Geometry),
        made,
    );
    if cancel.is_cancelled() {
        cleanup::forget(&PICTORIAL, view.id, key);
        return None;
    }
    Some(stored)
}

/// A line on a face of a wall where two of its solids meet: its ends on the paper with how much
/// larger each is drawn, and the parts of it along the openings, in which the line stays.
struct Seam {
    ends: [([f64; 2], f64); 2],
    kept: Vec<(f64, f64)>,
}

impl Seam {
    /// Which part of the way along the wall `p` lies at, when it is on the line.
    fn at(&self, p: [f64; 2]) -> Option<f64> {
        let [(a, near), (b, far)] = self.ends;
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let (x, y) = (p[0] - a[0], p[1] - a[1]);
        let square = dx * dx + dy * dy;
        let off = (x * dy - y * dx).abs() / square.sqrt();
        let t = (x * dx + y * dy) / square;
        // Halfway on the paper is not halfway along a wall that runs away from the eye.
        (off < 10.0 * LAP * near.max(far)).then(|| t * far / (t * far + (1.0 - t) * near))
    }

    fn point(&self, s: f64) -> [f64; 2] {
        let [(a, near), (b, far)] = self.ends;
        let t = s * near / (s * near + (1.0 - s) * far);
        [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
    }
}

/// The seams of the wall `id`.
///
/// shortcut: a curved wall keeps its seams; follow its arc when such drawings need it.
fn seams_of(snapshot: &Snapshot, id: ObjectId, lens: Lens, moved: &Moved) -> Vec<Seam> {
    let wall = (spatial::type_of(snapshot, id).as_deref() == Some(WALL))
        .then(|| spatial::get(snapshot, id).and_then(|o| Wall::of(snapshot, &o)))
        .flatten();
    let Some(wall) = wall.filter(|w| !w.is_arc() && w.length() > 0.0) else {
        return Vec::new();
    };
    let [a, b, c, d] = wall.plain_footprint();
    let length = wall.length();
    let along = [(b[0] - a[0]) / length, (b[1] - a[1]) / length];
    let by = Vector3::from(moved.get(&id).copied().unwrap_or_default());
    let mut out = Vec::new();
    for (z, spans) in wall_seams(snapshot, id, wall.start, along) {
        for (p, q) in [(a, b), (d, c)] {
            let ends = [p, q].map(|p| {
                let (at, zoom) = lens.to_paper(Point3::new(p[0], p[1], z) + by);
                ([at.x, at.y], zoom)
            });
            let [(p, _), (q, _)] = ends;
            // Seen along the wall its lines are points.
            if (q[0] - p[0]).hypot(q[1] - p[1]) > 1.0e-3 * length {
                let part = |(from, to): &(f64, f64)| (from / length, to / length);
                out.push(Seam {
                    ends,
                    kept: spans.iter().map(part).collect(),
                });
            }
        }
    }
    out
}

/// Takes the lines away where the solids of a wall meet at the sill and the head of an opening,
/// but along the opening itself.
fn without_seams(snapshot: &Snapshot, lens: Lens, moved: &Moved, result: &mut ViewResult) {
    use arc_draft::display::Shape;
    const LEAST: f64 = 1.0e-6;
    let mut walls: BTreeMap<ObjectId, Vec<Seam>> = BTreeMap::new();
    let primitives = std::mem::take(&mut result.list.primitives);
    let links = std::mem::take(&mut result.links);
    for (primitive, link) in primitives.into_iter().zip(links) {
        let ends = match &primitive.shape {
            Shape::Stroke { curve, .. } if link.class != VisibilityClass::Cut => {
                match flatten(curve).as_slice() {
                    [p, q] => Some((*p, *q)),
                    _ => None,
                }
            }
            _ => None,
        };
        let found = ends.and_then(|(p, q)| {
            walls
                .entry(link.source)
                .or_insert_with(|| seams_of(snapshot, link.source, lens, moved))
                .iter()
                .find_map(|seam| Some((seam, seam.at(p)?, seam.at(q)?)))
        });
        let Some((seam, s, t)) = found else {
            result.list.primitives.push(primitive);
            result.links.push(link);
            continue;
        };
        for (from, to) in &seam.kept {
            let (from, to) = (from.max(s.min(t)), to.min(s.max(t)));
            if to - from > LEAST
                && let Some(curve) = curve(&[seam.point(from), seam.point(to)], false)
            {
                let mut piece = primitive.clone();
                piece.shape = Shape::Stroke { curve, drawn: None };
                result.list.primitives.push(piece);
                result.links.push(link.clone());
            }
        }
    }
}

/// Draws the straight lines of `result` by hand, `strength` percent loose.
fn by_hand(result: &mut ViewResult, strength: u8) {
    use arc_draft::display::Shape;
    if strength == 0 {
        return;
    }
    let primitives = std::mem::take(&mut result.list.primitives);
    let links = std::mem::take(&mut result.links);
    for (primitive, link) in primitives.into_iter().zip(links) {
        let strokes: Vec<_> = match &primitive.shape {
            Shape::Stroke { curve: line, .. } => match flatten(line).as_slice() {
                [[ax, ay], [bx, by]] => {
                    crate::hand::strokes([*ax, *ay, 0.0], [*bx, *by, 0.0], strength)
                        .iter()
                        .filter_map(|s| {
                            let points: Vec<_> = s.iter().map(|[x, y, _]| [*x, *y]).collect();
                            curve(&points, false)
                        })
                        .collect()
                }
                _ => Vec::new(),
            },
            _ => Vec::new(),
        };
        if strokes.is_empty() {
            result.list.primitives.push(primitive);
            result.links.push(link);
            continue;
        }
        for curve in strokes {
            let mut piece = primitive.clone();
            piece.shape = Shape::Stroke { curve, drawn: None };
            result.list.primitives.push(piece);
            result.links.push(link.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "test code")]
    use super::*;

    #[test]
    fn a_place_along_a_wall_is_found_again_in_perspective() {
        let lens = Lens::of(Some(&Camera {
            eye: [-3.0, -6.0, 2.0],
            target: [2.0, 0.0, 1.0],
            perspective: true,
            fov: 0.8,
        }))
        .unwrap();
        let paper = |x: f64| {
            let (p, zoom) = lens.to_paper(Point3::new(x, 0.0, 1.0));
            ([p.x, p.y], zoom)
        };
        let seam = Seam {
            ends: [paper(0.0), paper(8.0)],
            kept: Vec::new(),
        };
        let (at, _) = paper(2.0);
        assert!((seam.at(at).unwrap() - 0.25).abs() < 1.0e-9);
        let back = seam.point(0.25);
        assert!((back[0] - at[0]).abs() < 1.0e-9 && (back[1] - at[1]).abs() < 1.0e-9);
    }
}
