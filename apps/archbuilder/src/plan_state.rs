//! Which plan view or model view each tab shows, and the temporary display state laid over it.
//! The default 3D view is the default (no view); opening a plan view or a model view (a saved 3D
//! view, a section, an elevation) makes it current. The state is the
//! application's, not the document's: it is read by the outliner, the viewport header, the
//! controller, the overlays and the extractor (on the extraction workers), which run in different
//! places, so it lives here, keyed by tab and by view. Only an open view is drawn
//! ([`is_open`]).
//!
//! shortcut: a filter is keyed by its view alone, so two open copies of one file, which have the
//! same identifiers, share it. Key it by document too once the extractor is told the document.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

use arc_app::application::TabId;
use arc_base::ObjectId;
use arc_doc::Snapshot;
use archbuilder_model::plan::Filter;
use archbuilder_model::{spatial, view};

use crate::kept::Kept;

static CURRENT: Mutex<BTreeMap<TabId, ObjectId>> = Mutex::new(BTreeMap::new());
static FILTERS: Mutex<BTreeMap<ObjectId, Arc<Filter>>> = Mutex::new(BTreeMap::new());

/// What a 3D view (the default one or a saved one) draws beside the elements of the model: nothing
/// by default, so that the model stands free. The names of the levels are always shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Extras {
    /// The fills and tags of the rooms.
    pub rooms: bool,
    /// The grids and reference planes.
    pub grids: bool,
    /// The outlines of the levels.
    pub levels: bool,
}

static EXTRAS: Mutex<BTreeMap<TabId, Extras>> = Mutex::new(BTreeMap::new());

/// What the 3D views of `tab` draw beside the elements.
#[must_use]
pub fn extras(tab: TabId) -> Extras {
    EXTRAS
        .lock()
        .ok()
        .and_then(|m| m.get(&tab).copied())
        .unwrap_or_default()
}

/// [`extras`], but a model without a building element shows its datums: there is nothing else to
/// see, and nothing they would cover.
#[must_use]
pub fn extras_shown(tab: TabId, snapshot: &Snapshot) -> Extras {
    use archbuilder_model::types::{ELEMENTS, GRID, REFERENCE_PLANE, ROOM, WORK_PLANE};
    let set = extras(tab);
    let built = ELEMENTS
        .into_iter()
        .filter(|k| ![GRID, REFERENCE_PLANE, ROOM, WORK_PLANE].contains(k))
        .any(|k| !spatial::objects(snapshot, k).is_empty());
    Extras {
        rooms: set.rooms,
        grids: set.grids || !built,
        levels: set.levels || !built,
    }
}

/// Sets what the 3D views of `tab` draw beside the elements.
pub fn set_extras(tab: TabId, extras: Extras) {
    if let Ok(mut m) = EXTRAS.lock() {
        if m.len() >= MAX_TABS && !m.contains_key(&tab) {
            m.clear();
        }
        m.insert(tab, extras);
    }
}

/// The most tabs whose view is remembered.
const MAX_TABS: usize = 256;

/// The plan view `tab` shows; `None` for the 3D view.
#[must_use]
pub fn current(tab: TabId) -> Option<ObjectId> {
    CURRENT.lock().ok().and_then(|m| m.get(&tab).copied())
}

/// What the view `id` a tab holds shows in `snapshot`: a plan view record itself; for a storey
/// (opened as its default view), its first view once it has one (an edit of the default view made
/// it) and the storey itself while it has none (so an undo of that edit shows the default again);
/// `None` when it is gone.
#[must_use]
pub fn resolve(snapshot: &Snapshot, id: ObjectId) -> Option<ObjectId> {
    if !view::is_shown_view(snapshot, id) {
        return None;
    }
    if spatial::type_of(snapshot, id).as_deref() == Some(archbuilder_model::types::STOREY) {
        return Some(view::of_storey(snapshot, id).first().map_or(id, |v| v.id));
    }
    Some(id)
}

/// The plan view `tab` shows in `snapshot` (a view record, or a storey for its default view), else
/// the 3D view (see [`resolve`]).
#[must_use]
pub fn current_in(tab: TabId, snapshot: &Snapshot) -> Option<ObjectId> {
    current(tab).and_then(|id| resolve(snapshot, id))
}

/// Whether a tab shows `view` in `snapshot`: only then is it drawn.
#[must_use]
pub fn is_open_in(snapshot: &Snapshot, view: ObjectId) -> bool {
    open()
        .into_iter()
        .any(|id| resolve(snapshot, id) == Some(view))
}

/// The model view (a saved 3D view, a section or an elevation) `tab` shows in `snapshot`; `None`
/// for a plan view, the default 3D view or a model view that is gone.
#[must_use]
pub fn model_in(tab: TabId, snapshot: &Snapshot) -> Option<ObjectId> {
    current(tab).filter(|id| archbuilder_model::model_view::is_model_view(snapshot, *id))
}

/// The plan views some tab holds, as opened (resolve them with [`resolve`]).
#[must_use]
pub fn open() -> Vec<ObjectId> {
    CURRENT
        .lock()
        .map(|m| m.values().copied().collect())
        .unwrap_or_default()
}

/// Shows `view` in `tab`; `None` shows the 3D view. The filter of the view it showed before ends.
pub fn set(tab: TabId, view: Option<ObjectId>) {
    let Ok(mut m) = CURRENT.lock() else {
        return;
    };
    let before = match view {
        Some(id) => {
            if m.len() >= MAX_TABS && !m.contains_key(&tab) {
                m.clear();
            }
            m.insert(tab, id)
        }
        None => m.remove(&tab),
    };
    drop(m);
    if let Some(old) = before.filter(|old| Some(*old) != view && !open().contains(old))
        && let Ok(mut f) = FILTERS.lock()
    {
        f.remove(&old);
    }
}

/// The temporary display state laid over `view` (empty when none).
#[must_use]
pub fn filter(view: ObjectId) -> Arc<Filter> {
    FILTERS
        .lock()
        .ok()
        .and_then(|f| f.get(&view).cloned())
        .unwrap_or_default()
}

/// Lays `filter` over `view`; whether it differs from the one before (the drawing must then be
/// extracted again).
pub fn set_filter(view: ObjectId, filter: Filter) -> bool {
    let Ok(mut f) = FILTERS.lock() else {
        return false;
    };
    let same = f.get(&view).is_some_and(|old| **old == filter);
    if same || (filter.is_empty() && !f.contains_key(&view)) {
        return false;
    }
    if filter.is_empty() {
        f.remove(&view);
    } else {
        if f.len() >= MAX_TABS && !f.contains_key(&view) {
            f.clear();
        }
        f.insert(view, Arc::new(filter));
    }
    true
}

/// The storey and level elevation of the plan view `id`.
#[must_use]
pub fn storey_of(snapshot: &Snapshot, id: ObjectId) -> Option<(ObjectId, f64)> {
    let object = spatial::get(snapshot, id)?;
    view::levels_of(snapshot, &object).map(|(s, level, _)| (s, level))
}

/// The drawing of the plan view `id` with its filter, when it is built already (nothing is
/// built here).
#[must_use]
pub fn peek(snapshot: &Snapshot, id: ObjectId) -> Option<Arc<archbuilder_model::plan::Built>> {
    static BUILT: Kept<(ObjectId, Arc<Filter>), archbuilder_model::plan::Built> = Kept::new();
    let filter = filter(id);
    BUILT.get(snapshot, (id, Arc::clone(&filter)), || {
        let object = spatial::get(snapshot, id)?;
        archbuilder_model::plan::peek(snapshot, &object, &filter)
    })
}

/// What the drawing of the plan view `id` has within `aperture` of `at`, when it is built already.
/// One move of the pointer asks this more than once.
#[must_use]
pub fn hits(
    snapshot: &Snapshot,
    id: ObjectId,
    at: [f64; 2],
    aperture: f64,
) -> Option<Arc<archbuilder_model::plan::Hits>> {
    type Asked = (ObjectId, Arc<Filter>, [f64; 2], f64);
    static HITS: Kept<Asked, archbuilder_model::plan::Hits> = Kept::new();
    HITS.get(snapshot, (id, filter(id), at, aperture), || {
        let built = peek(snapshot, id)?;
        Some(Arc::new(archbuilder_model::plan::hits(
            &built, at, aperture,
        )))
    })
}

/// Every object the drawing of the plan view `id` holds, when it is built already.
#[must_use]
pub fn drawn(snapshot: &Snapshot, id: ObjectId) -> Option<Arc<BTreeSet<ObjectId>>> {
    static DRAWN: Kept<(ObjectId, Arc<Filter>), BTreeSet<ObjectId>> = Kept::new();
    DRAWN.get(snapshot, (id, filter(id)), || {
        let built = peek(snapshot, id)?;
        Some(Arc::new(
            built
                .results()
                .iter()
                .flat_map(|r| r.links.iter())
                .flat_map(|l| std::iter::once(l.source).chain(l.joined.iter().map(|j| j.0)))
                .collect(),
        ))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use arc_base::id::Identifier;

    #[test]
    fn a_filter_change_is_reported_once_and_an_empty_filter_ends_it() {
        let view = ObjectId::from_u128(0xfeed_0001);
        let wall = ObjectId::from_u128(0xfeed_0002);
        let hide = Filter {
            hidden: [wall].into(),
            only: None,
            reveal: None,
            ..Filter::default()
        };
        assert!(!set_filter(view, Filter::default()));
        assert!(set_filter(view, hide.clone()));
        assert!(!set_filter(view, hide.clone()));
        assert_eq!(*filter(view), hide);
        assert!(set_filter(view, Filter::default()));
        assert!(filter(view).is_empty());
    }
}
