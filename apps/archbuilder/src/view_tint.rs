//! The colors the graphics of the open 3D view give the model's meshes: object styles, category
//! overrides and view filters ([`archbuilder_model::graphics`]). The extractors read them, so a
//! change asks for the changed elements to be extracted again.
//!
//! What a look does to the elements themselves is done here too: the white model, the edges drawn
//! by hand ([`archbuilder_model::hand`]) and the building taken apart
//! ([`archbuilder_model::explode`]). So is the map of the ground
//! ([`archbuilder_model::ground_map`]), which lies on the terrain in the colors of its classes.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;

use arc_app::shell;
use arc_base::math::{Point3, Vector3};
use arc_base::{Cancel, Color, Limits, ObjectId, Result, Tolerance};
use arc_doc::{Object, Snapshot};
use arc_gpu::{Extraction, LineItem, LinePath, LineStyle, LineWidth, MeshItem, RenderItem};
use archbuilder_model::ground_map::{self, GroundMap};
use archbuilder_model::model_view::VisualStyle;
use archbuilder_model::view::Category;
use archbuilder_model::view_look::Look;

use crate::extract_insert::GLASS;
use crate::extract_wall::GLAZING;
use archbuilder_model::{explode, graphics, hand, spatial, types};

// shortcut: one tint table for the whole application, so two tabs with different 3D views share
// the colors of the one in front; a table per tab needs the extractors to know their tab.
static TINTS: Mutex<Tints> = Mutex::new(Tints {
    of: None,
    colors: BTreeMap::new(),
    clear: BTreeMap::new(),
    hidden: BTreeSet::new(),
    faded: false,
    offsets: BTreeMap::new(),
    paint: Paint {
        all: None,
        hand: 0,
        glazing: false,
    },
    ground: None,
    versions: 0,
});

/// Whether everything steps back behind the element being modeled in place.
static FADED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// How far one sees through what steps back, in percent.
const FADE: u8 = 65;

/// Lets everything step back, or come forward again, from the next refresh on.
pub fn fade(on: bool) {
    FADED.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// Whether everything steps back now.
pub fn faded() -> bool {
    FADED.load(std::sync::atomic::Ordering::Relaxed)
}

/// The cardboard of a white model; the paper of a drawing by hand is [`Color::WHITE`].
const CARDBOARD: Color = Color::new(0.93, 0.925, 0.91, 1.0);
/// The pencil of a drawing by hand.
const PENCIL: Color = Color::new(0.13, 0.13, 0.15, 0.85);
/// The width of its lines, in pixels.
const PENCIL_PX: f32 = 1.3;
/// The most edges of one element that are drawn by hand; an element with more has them straight,
/// as nobody sees single lines there.
const MOST_EDGES: usize = 3000;

/// What a look does to every element.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Paint {
    /// The color of all of them.
    all: Option<Color>,
    /// How loose their edges are drawn by hand, in percent; 0 leaves them to the renderer.
    hand: u8,
    /// Whether the panes of windows, doors and curtain walls are seen through.
    glazing: bool,
}

impl Paint {
    fn of((style, look): (VisualStyle, Look)) -> Self {
        let hand = by_hand(style, &look);
        Self {
            all: if hand > 0 && style == VisualStyle::HiddenLine {
                Some(Color::WHITE)
            } else {
                look.white.then_some(CARDBOARD)
            },
            hand,
            glazing: style == VisualStyle::Realistic,
        }
    }
}

/// How loose a view draws the edges by hand: not at all without faces to hide those behind.
pub fn by_hand(style: VisualStyle, look: &Look) -> u8 {
    if style == VisualStyle::Wireframe {
        0
    } else {
        look.hand
    }
}

/// Whether the open 3D view draws elements away from their place, where nothing that knows only
/// their place (handles, outlines, picks) may point at them.
pub fn displaced() -> bool {
    TINTS.lock().is_ok_and(|t| !t.offsets.is_empty())
}

struct Tints {
    /// What the tints were computed from.
    of: Option<(Snapshot, Option<ObjectId>, (VisualStyle, Look))>,
    colors: BTreeMap<ObjectId, Color>,
    /// How far one sees through elements, in percent.
    clear: BTreeMap<ObjectId, u8>,
    hidden: BTreeSet<ObjectId>,
    /// Whether everything steps back.
    faded: bool,
    /// How far elements are drawn from their place.
    offsets: BTreeMap<ObjectId, [f64; 3]>,
    paint: Paint,
    /// The map the ground shows.
    ground: Option<GroundMap>,
    /// The comparison of two versions the colors count in ([`crate::versions::key`]).
    versions: usize,
}

/// The map of the ground the open 3D view shows.
pub fn ground() -> Option<GroundMap> {
    TINTS.lock().ok()?.ground.clone()
}

/// Recomputes the tints for the 3D view `view` (`None` for the default one) displayed as `shown`
/// with the map `ground`, and returns the elements that are drawn differently and those the view's graphics hide.
pub fn refresh(
    snapshot: &Snapshot,
    view: Option<ObjectId>,
    shown: (VisualStyle, Look),
    ground: Option<GroundMap>,
) -> (Vec<ObjectId>, Vec<ObjectId>) {
    let versions = crate::versions::key(snapshot);
    let faded = faded();
    let Ok(mut tints) = TINTS.lock() else {
        return (Vec::new(), Vec::new());
    };
    if tints
        .of
        .as_ref()
        .is_some_and(|(s, v, l)| *v == view && *l == shown && s.ptr_eq(snapshot))
        && tints.ground == ground
        && tints.versions == versions
        && tints.faded == faded
    {
        return (Vec::new(), tints.hidden.iter().copied().collect());
    }
    let (mut colors, mut clear, hidden) = compute(snapshot, view);
    if faded {
        for id in types::ELEMENTS
            .iter()
            .flat_map(|k| spatial::objects(snapshot, k))
            .map(|o| o.id)
        {
            let own = clear.entry(id).or_insert(FADE);
            *own = FADE.max(*own);
        }
    }
    for (id, rgba) in crate::versions::colors(snapshot) {
        colors.insert(id, Color::from_srgb8(rgba));
    }
    let record = view.and_then(|id| spatial::get(snapshot, id));
    let offsets = explode::offsets(snapshot, record.as_deref(), shown.1.explode);
    let paint = Paint::of(shown);
    let mut changed: BTreeSet<ObjectId> = differing(&tints.colors, &colors)
        .chain(differing(&tints.clear, &clear))
        .chain(differing(&tints.offsets, &offsets))
        .collect();
    if paint != tints.paint {
        changed.extend(
            types::ELEMENTS
                .iter()
                .flat_map(|k| spatial::objects(snapshot, k))
                .map(|o| o.id),
        );
    }
    if ground != tints.ground {
        let terrains = spatial::objects(snapshot, types::TERRAIN);
        changed.extend(terrains.iter().map(|t| t.id));
    }
    let out = hidden.iter().copied().collect();
    *tints = Tints {
        of: Some((snapshot.clone(), view, shown)),
        colors,
        clear,
        hidden,
        faded,
        offsets,
        paint,
        ground,
        versions,
    };
    (changed.into_iter().collect(), out)
}

/// The keys whose values differ between `a` and `b`.
fn differing<'a, V: PartialEq>(
    a: &'a BTreeMap<ObjectId, V>,
    b: &'a BTreeMap<ObjectId, V>,
) -> impl Iterator<Item = ObjectId> + 'a {
    a.keys()
        .chain(b.keys())
        .filter(|id| a.get(id) != b.get(id))
        .copied()
}

fn compute(
    snapshot: &Snapshot,
    view: Option<ObjectId>,
) -> (
    BTreeMap<ObjectId, Color>,
    BTreeMap<ObjectId, u8>,
    BTreeSet<ObjectId>,
) {
    let elements = || -> Vec<ObjectId> {
        types::ELEMENTS
            .iter()
            .flat_map(|k| spatial::objects(snapshot, k))
            .map(|o| o.id)
            .collect()
    };
    let record = view.and_then(|id| spatial::get(snapshot, id));
    let mut overrides = arc_view::Overrides::default();
    graphics::apply(snapshot, record.as_deref(), elements, &mut overrides);
    let mut colors = BTreeMap::new();
    let mut hidden = BTreeSet::new();
    let mut clear = BTreeMap::new();
    let through: BTreeMap<Category, u8> = record
        .iter()
        .flat_map(|v| Category::ALL.map(|c| (c, graphics::transparency(snapshot, v, c))))
        .filter(|(_, percent)| *percent > 0)
        .collect();
    if overrides.by_object.is_empty() && overrides.by_category.is_empty() && through.is_empty() {
        return (colors, clear, hidden);
    }
    for id in elements() {
        // An element without a category, such as the terrain, is hidden by itself only.
        if overrides
            .by_object
            .get(&id)
            .is_some_and(|o| o.visible == Some(false))
        {
            hidden.insert(id);
        }
        let Some(category) = spatial::type_of(snapshot, id)
            .as_deref()
            .and_then(Category::of_key)
        else {
            continue;
        };
        if let Some(percent) = through.get(&category) {
            clear.insert(id, *percent);
        }
        let o = overrides.of(id, category.key());
        if o.visible == Some(false) {
            hidden.insert(id);
        }
        if let Some(color) = o.color {
            let mut c = color.rgba;
            if o.halftone == Some(true) {
                c = Color::new(0.5 + 0.5 * c.r, 0.5 + 0.5 * c.g, 0.5 + 0.5 * c.b, c.a);
            }
            colors.insert(id, c);
        }
    }
    (colors, clear, hidden)
}

/// Draws `extraction` of the object `id` of type `key` as the open 3D view does: in its tint, by
/// hand and away from its place.
fn dress(id: ObjectId, key: &str, mut extraction: Extraction) -> Extraction {
    let Ok((color, clear, offset, paint)) = TINTS.lock().map(|t| {
        (
            t.colors.get(&id).copied(),
            t.clear.get(&id).copied(),
            t.offsets.get(&id).copied(),
            t.paint,
        )
    }) else {
        return extraction;
    };
    // The colored bodies of rooms are signs, and drawings are no elements: neither is painted.
    let element = types::is_element(key) && key != types::ROOM;
    let all = paint.all.filter(|_| element);
    for item in &mut extraction.items {
        // A tint is one color: it takes the place of a texture, and so does an element one sees
        // through.
        if (color.is_some() || all.is_some() || clear.is_some())
            && let RenderItem::Surface(surface) = item
        {
            *item = RenderItem::Mesh(surface.mesh.clone());
        }
        if let RenderItem::Mesh(mesh) = item {
            for instance in &mut mesh.instances {
                // White glass is still seen through.
                instance.color = match all {
                    Some(c) => Color::new(c.r, c.g, c.b, instance.color.a),
                    None => color.unwrap_or(instance.color),
                };
                // A pane without a material of its own is clear glass in the realistic style.
                if paint.glazing && (instance.color == GLASS || instance.color == GLAZING) {
                    instance.color.a = 0.35;
                }
                // What a tint or cardboard covers takes light like plaster.
                if all.is_some() || color.is_some() {
                    instance.finish = arc_gpu::Finish::DEFAULT;
                }
                if let Some(percent) = clear {
                    instance.color.a *= 1.0 - f32::from(percent) / 100.0;
                }
            }
        }
    }
    if element && paint.hand > 0 {
        let lines = pencil(&extraction, paint.hand);
        extraction.items.extend(lines);
    }
    if let Some(by) = offset {
        let by = Vector3::from(by);
        for item in &mut extraction.items {
            *origin_of(item) += by;
        }
    }
    extraction
}

fn origin_of(item: &mut RenderItem) -> &mut Point3 {
    match item {
        RenderItem::Mesh(m) => &mut m.origin,
        RenderItem::Image(i) | RenderItem::Surface(i) => &mut i.mesh.origin,
        RenderItem::Lines(l) => &mut l.origin,
        RenderItem::Curves(c) => &mut c.origin,
    }
}

/// The edges of the meshes of `extraction`, drawn by hand.
fn pencil(extraction: &Extraction, strength: u8) -> Vec<RenderItem> {
    // The handles of an extraction are given in the order its meshes were added.
    let mut again = Extraction::default();
    let handles: Vec<_> = extraction
        .geometries
        .iter()
        .map(|(_, origin)| again.add_geometry(arc_mesh::TriMesh::default(), *origin))
        .collect();
    let style = LineStyle {
        on_faces: true,
        ..LineStyle::round(LineWidth::Screen(PENCIL_PX))
    };
    let edges = |item: &MeshItem| -> Option<Vec<[[f64; 3]; 2]>> {
        let at = handles.iter().position(|id| *id == item.geometry)?;
        let (mesh, origin) = extraction.geometries.get(at)?;
        let pairs = arc_mesh::features::outline_edges(
            mesh,
            arc_gpu::FEATURE_EDGE_ANGLE,
            &Tolerance::DEFAULT,
            &Limits::DEFAULT,
        )
        .ok()?;
        let point = |i: u32| {
            let p = mesh.positions().get(i as usize)? - origin;
            Some([p.x, p.y, p.z])
        };
        Some(
            pairs
                .into_iter()
                .filter_map(|[a, b]| Some([point(a)?, point(b)?]))
                .collect(),
        )
    };
    let mut out = Vec::new();
    for item in &extraction.items {
        let item = match item {
            RenderItem::Mesh(m) => m,
            RenderItem::Surface(s) => &s.mesh,
            _ => continue,
        };
        let Some(edges) = edges(item) else { continue };
        let strength = if edges.len() * item.instances.len() > MOST_EDGES {
            0
        } else {
            strength
        };
        let mut paths = Vec::new();
        for instance in &item.instances {
            let rows = instance.transform.map(|r| r.map(f64::from));
            let place = |[a, b, c]: [f64; 3]| rows.map(|[x, y, z, t]| x * a + y * b + z * c + t);
            for [a, b] in &edges {
                let strokes = hand::strokes(place(*a), place(*b), strength);
                paths.extend(strokes.into_iter().map(|points| LinePath {
                    #[allow(clippy::cast_possible_truncation, reason = "near the origin")]
                    points: points.into_iter().map(|p| p.map(|v| v as f32)).collect(),
                    closed: false,
                }));
            }
        }
        if !paths.is_empty() {
            out.push(RenderItem::Lines(LineItem {
                origin: item.origin,
                paths,
                style,
                color: PENCIL,
            }));
        }
    }
    out
}

/// Lays the classes of `map` on the terrain `id`, just over its surface.
fn lay(
    snapshot: &Snapshot,
    id: ObjectId,
    map: &GroundMap,
    extraction: &mut Extraction,
) -> Result<()> {
    const LIFT: f64 = 0.01;
    for class in ground_map::classes(snapshot, &[id], map, '.') {
        let first = class.pieces.first().and_then(|p| p.points.first());
        let Some(&[x, y]) = first else { continue };
        let origin = Point3::new(x, y, 0.0);
        let mut points = Vec::new();
        let mut triangles = Vec::new();
        for piece in &class.pieces {
            let Ok(from) = u32::try_from(points.len()) else {
                break;
            };
            points.extend(
                piece
                    .points
                    .iter()
                    .map(|p| Point3::new(p[0], p[1], piece.plane.z(*p) + LIFT)),
            );
            let count = u32::try_from(piece.points.len()).unwrap_or(0);
            triangles.extend((2..count).map(|k| [from, from + k - 1, from + k]));
        }
        let mesh = arc_mesh::TriMesh::new(points, triangles, &Limits::DEFAULT)?;
        let geometry = extraction.add_geometry(mesh, origin);
        let mut colored = arc_gpu::MeshInstance::new(class.color);
        // Pavements and floors on the ground show whole.
        colored.flags |= arc_gpu::draft::GROUND;
        extraction.items.push(RenderItem::Mesh(MeshItem {
            geometry,
            origin,
            instances: vec![colored],
        }));
    }
    Ok(())
}

/// [`shell::extractor`] with what the open 3D view does to the elements applied to what `f`
/// extracts.
pub fn extractor(
    f: impl Fn(&Snapshot, &Object, &Cancel) -> Result<Extraction> + Send + Sync + 'static,
) -> arc_gpu::extract::Extractor {
    shell::extractor(move |snapshot, object, cancel| {
        let key = spatial::type_of(snapshot, object.id).unwrap_or_default();
        let mut out = f(snapshot, object, cancel)?;
        // The ground keeps its color, but for its map.
        if key != types::TERRAIN {
            return Ok(dress(object.id, &key, out));
        }
        if let Some(map) = ground() {
            lay(snapshot, object.id, &map, &mut out)?;
        }
        Ok(out)
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]
    use super::*;

    #[test]
    fn the_edges_of_a_box_are_drawn_by_hand_where_it_stands() {
        let at = |i: u32| {
            let c = |bit: u32, size: f64| if i >> bit & 1 == 1 { size } else { 0.0 };
            Point3::new(100.0 + c(0, 4.0), c(1, 3.0), c(2, 2.0))
        };
        let quads = [
            [0, 2, 3, 1],
            [4, 5, 7, 6],
            [0, 1, 5, 4],
            [2, 6, 7, 3],
            [0, 4, 6, 2],
            [1, 3, 7, 5],
        ];
        let triangles = quads
            .iter()
            .flat_map(|[a, b, c, d]| [[*a, *b, *c], [*a, *c, *d]])
            .collect();
        let mesh =
            arc_mesh::TriMesh::new((0..8).map(at).collect(), triangles, &Limits::DEFAULT).unwrap();
        let mut box_ = Extraction::default();
        let origin = Point3::new(100.0, 0.0, 0.0);
        let geometry = box_.add_geometry(mesh, origin);
        box_.items.push(RenderItem::Mesh(MeshItem {
            geometry,
            origin,
            instances: vec![arc_gpu::MeshInstance::new(Color::WHITE)],
        }));
        let made = pencil(&box_, 50);
        let [RenderItem::Lines(lines)] = made.as_slice() else {
            panic!("{made:?}");
        };
        // Twelve edges, each gone over twice.
        assert_eq!(lines.paths.len(), 24);
        assert_eq!(lines.origin, origin);
        for p in lines.paths.iter().flat_map(|p| &p.points) {
            assert!((-0.3..4.3).contains(&p[0]), "{p:?}");
        }
    }
}
