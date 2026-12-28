//! The colors the graphics of the open 3D view give the model's meshes: object styles, category
//! overrides and view filters ([`archbuilder_model::graphics`]). The extractors read them, so a
//! change asks for the changed elements to be extracted again.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;

use arc_app::shell;
use arc_base::{Cancel, Color, ObjectId, Result};
use arc_doc::{Object, Snapshot};
use arc_gpu::{Extraction, RenderItem};
use archbuilder_model::view::Category;
use archbuilder_model::{graphics, spatial, types};

// shortcut: one tint table for the whole application, so two tabs with different 3D views share
// the colors of the one in front; a table per tab needs the extractors to know their tab.
static TINTS: Mutex<Tints> = Mutex::new(Tints {
    of: None,
    colors: BTreeMap::new(),
    hidden: BTreeSet::new(),
});

struct Tints {
    /// What the tints were computed from.
    of: Option<(Snapshot, Option<ObjectId>)>,
    colors: BTreeMap<ObjectId, Color>,
    hidden: BTreeSet<ObjectId>,
}

/// Recomputes the tints for the 3D view `view` (`None` for the default one) and returns the
/// elements whose color changed and those the view's graphics hide.
pub fn refresh(snapshot: &Snapshot, view: Option<ObjectId>) -> (Vec<ObjectId>, Vec<ObjectId>) {
    let Ok(mut tints) = TINTS.lock() else {
        return (Vec::new(), Vec::new());
    };
    if tints
        .of
        .as_ref()
        .is_some_and(|(s, v)| *v == view && s.ptr_eq(snapshot))
    {
        return (Vec::new(), tints.hidden.iter().copied().collect());
    }
    let (colors, hidden) = compute(snapshot, view);
    let changed: BTreeSet<ObjectId> = tints
        .colors
        .keys()
        .chain(colors.keys())
        .filter(|id| tints.colors.get(id) != colors.get(id))
        .copied()
        .collect();
    let out = hidden.iter().copied().collect();
    *tints = Tints {
        of: Some((snapshot.clone(), view)),
        colors,
        hidden,
    };
    (changed.into_iter().collect(), out)
}

fn compute(
    snapshot: &Snapshot,
    view: Option<ObjectId>,
) -> (BTreeMap<ObjectId, Color>, BTreeSet<ObjectId>) {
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
    if overrides.by_object.is_empty() && overrides.by_category.is_empty() {
        return (colors, hidden);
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
    (colors, hidden)
}

/// Gives the meshes of `extraction` the tint of the element `id`, when it has one.
fn tint(id: ObjectId, mut extraction: Extraction) -> Extraction {
    let color = TINTS.lock().ok().and_then(|t| t.colors.get(&id).copied());
    if let Some(color) = color {
        for item in &mut extraction.items {
            // A tint is one color: it takes the place of a texture.
            if let RenderItem::Surface(surface) = item {
                *item = RenderItem::Mesh(surface.mesh.clone());
            }
            if let RenderItem::Mesh(mesh) = item {
                for instance in &mut mesh.instances {
                    instance.color = color;
                }
            }
        }
    }
    extraction
}

/// [`shell::extractor`] with the tint of the open 3D view applied to what `f` extracts.
pub fn extractor(
    f: impl Fn(&Snapshot, &Object, &Cancel) -> Result<Extraction> + Send + Sync + 'static,
) -> arc_gpu::extract::Extractor {
    shell::extractor(move |snapshot, object, cancel| {
        f(snapshot, object, cancel).map(|e| tint(object.id, e))
    })
}
