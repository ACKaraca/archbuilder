//! Phases of work: the ordered stages of a project (what exists, what is built), the stage each
//! element is created and demolished in, and what a view shows of them.
//!
//! An element names its phases in the optional `phase_created` and `phase_demolished` fields that
//! every physical element carries. An element that names no created phase belongs to the first
//! phase: in a document whose phases were just made it is existing work. A view chooses a phase
//! and a filter through its named settings ([`crate::view_settings`], [`PHASE_KEY`] and
//! [`FILTER_KEY`]); without them it shows the last phase with every status. A document without
//! phases is drawn as before.

use std::collections::BTreeMap;
use std::sync::Mutex;

use arc_base::ObjectId;
use arc_doc::{Object, Snapshot, Value, WorkingSet};

use crate::types::{PHASE, STOREY, phase as slot};
use crate::{spatial, view_settings};

/// The view setting that names the phase a view shows.
pub const PHASE_KEY: &str = "phase";
/// The view setting that names the view's [`PhaseFilter`].
pub const FILTER_KEY: &str = "phase.filter";
/// The most phases of a document.
pub const MAX_PHASES: usize = 64;

/// One phase.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Phase {
    /// The record.
    pub id: ObjectId,
    /// The name.
    pub name: String,
    /// Its place in the order of work, smaller first.
    pub sequence: i64,
    /// Whether new elements are created in it.
    pub current: bool,
}

/// The phases of the document in the order of work.
#[must_use]
pub fn all(snapshot: &Snapshot) -> Vec<Phase> {
    let mut found: Vec<Phase> = spatial::objects(snapshot, PHASE)
        .iter()
        .map(|o| Phase {
            id: o.id,
            name: crate::types::text(&o.values, slot::NAME)
                .unwrap_or_default()
                .to_owned(),
            sequence: match o.values.get(slot::SEQUENCE) {
                Some(Some(Value::I64(n))) => *n,
                _ => 0,
            },
            current: matches!(o.values.get(slot::CURRENT), Some(Some(Value::Bool(true)))),
        })
        .collect();
    found.sort_by_key(|p| (p.sequence, p.id));
    found.truncate(MAX_PHASES);
    found
}

/// The phase new elements are created in: the one marked current, else the last.
#[must_use]
pub fn current(snapshot: &Snapshot) -> Option<ObjectId> {
    let phases = all(snapshot);
    phases
        .iter()
        .find(|p| p.current)
        .or(phases.last())
        .map(|p| p.id)
}

/// The position of the field `name` in records of the type of `object`.
#[must_use]
pub fn field_at(snapshot: &Snapshot, key: &str, name: &str) -> Option<usize> {
    snapshot
        .registry()
        .get(key)?
        .schema
        .fields
        .iter()
        .position(|f| f.name == name)
}

/// The positions of the phase fields in records of type `key`. Like parameter values they are
/// data about an element, not its placement: a pinned element takes them.
#[must_use]
pub fn slots(snapshot: &Snapshot, key: &str) -> [Option<usize>; 3] {
    // The design option rides along: assigning it changes no geometry either.
    ["phase_created", "phase_demolished", "option"].map(|name| field_at(snapshot, key, name))
}

/// The phases `object` names itself: created and demolished.
#[must_use]
pub fn own(snapshot: &Snapshot, object: &Object) -> (Option<ObjectId>, Option<ObjectId>) {
    let Some(key) = spatial::type_of(snapshot, object.id) else {
        return (None, None);
    };
    let read =
        |name: &str| match field_at(snapshot, &key, name).and_then(|at| object.values.get(at)) {
            Some(Some(Value::Reference(id))) => Some(*id),
            _ => None,
        };
    (read("phase_created"), read("phase_demolished"))
}

/// Whether `id` is demolished in some phase, itself or through its host.
#[must_use]
pub fn is_demolished(snapshot: &Snapshot, id: ObjectId) -> bool {
    chain(snapshot, id)
        .iter()
        .any(|o| own(snapshot, o).1.is_some())
}

/// `id` and the elements that host it, up to its storey.
fn chain(snapshot: &Snapshot, id: ObjectId) -> Vec<std::sync::Arc<Object>> {
    let mut out = Vec::new();
    let mut at = Some(id);
    while let Some(object) = at.and_then(|i| spatial::get(snapshot, i)) {
        let key = spatial::type_of(snapshot, object.id);
        if out.len() >= 4 || key.as_deref() == Some(STOREY) {
            break;
        }
        at = object.header.owner;
        // Buildings, views and other records have no phases.
        if key.is_some_and(|k| field_at(snapshot, &k, "phase_created").is_some()) {
            out.push(object);
        }
    }
    out
}

/// What an element is at the phase a view shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// Built in a later phase.
    Future,
    /// Demolished in an earlier phase.
    Past,
    /// Built in an earlier phase and still standing.
    Existing,
    /// Built in this phase.
    New,
    /// Built earlier and demolished in this phase.
    Demolished,
    /// Built and demolished in this phase.
    Temporary,
}

/// Which statuses a view shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PhaseFilter {
    /// Everything that stands or comes down: existing halftone, demolished dashed.
    #[default]
    All,
    /// The finished state of the phase: existing and new, drawn alike.
    Complete,
    /// The state before the phase's work: existing, and what is about to be demolished.
    Existing,
    /// The demolition plan: existing halftone and demolished dashed.
    Demolition,
    /// The new work alone.
    New,
    /// The new plan: existing halftone and new, without what was demolished.
    Proposed,
}

impl PhaseFilter {
    /// Every filter.
    pub const ALL: [Self; 6] = [
        Self::All,
        Self::Complete,
        Self::Existing,
        Self::Demolition,
        Self::New,
        Self::Proposed,
    ];

    /// The stable name stored in the view setting.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Complete => "complete",
            Self::Existing => "existing",
            Self::Demolition => "demolition",
            Self::New => "new",
            Self::Proposed => "proposed",
        }
    }

    /// The filter of the stored name; [`PhaseFilter::All`] for an unknown one.
    #[must_use]
    pub fn parse(name: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|f| f.name() == name)
            .unwrap_or_default()
    }

    /// Whether the filter shows the state before the work of the phase.
    const fn before(self) -> bool {
        matches!(self, Self::Existing | Self::Demolition)
    }

    /// How an element of `status` is drawn.
    #[must_use]
    pub const fn display(self, status: Status) -> Display {
        use Status as S;
        match (self, status) {
            (_, S::Future | S::Past)
            | (Self::Complete | Self::Proposed, S::Demolished | S::Temporary)
            | (Self::Existing, S::New | S::Temporary)
            | (Self::Demolition, S::New | S::Temporary)
            | (Self::New, S::Existing | S::Demolished) => Display::Hidden,
            (Self::All | Self::Demolition | Self::Proposed, S::Existing) => Display::Halftone,
            (Self::All | Self::Demolition | Self::New, S::Demolished | S::Temporary) => {
                Display::Dashed
            }
            (Self::All | Self::Complete | Self::New | Self::Proposed, S::New)
            | (Self::Complete, S::Existing)
            | (Self::Existing, S::Existing | S::Demolished) => Display::Normal,
        }
    }
}

impl Status {
    /// The name of the status in schedules.
    #[must_use]
    pub fn label(self, language: &str) -> &'static str {
        let turkish = language.starts_with("tr");
        match (self, turkish) {
            (Self::Future, false) => "Later",
            (Self::Future, true) => "Sonraki",
            (Self::Past, false) => "Demolished earlier",
            (Self::Past, true) => "Önceden yıkılan",
            (Self::Existing, false) => "Existing",
            (Self::Existing, true) => "Mevcut",
            (Self::New, false) => "New",
            (Self::New, true) => "Yeni",
            (Self::Demolished, false) => "Demolished",
            (Self::Demolished, true) => "Yıkılan",
            (Self::Temporary, false) => "Temporary",
            (Self::Temporary, true) => "Geçici",
        }
    }
}

/// How a view draws an element because of its phases.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Display {
    /// Not drawn.
    Hidden,
    /// As without phases.
    Normal,
    /// Lighter: existing work beside new work.
    Halftone,
    /// Dashed lines without fill: work that is demolished.
    Dashed,
}

/// The phase and filter of a view.
#[derive(Debug, Clone)]
pub struct Phasing {
    order: BTreeMap<ObjectId, usize>,
    at: usize,
    /// The filter of the view.
    pub filter: PhaseFilter,
}

impl Phasing {
    /// The phasing of the view record `values` of type `key`; `None` when the document has no
    /// phases.
    #[must_use]
    pub fn of_values(snapshot: &Snapshot, key: &str, values: &[Option<Value>]) -> Option<Self> {
        let phases = all(snapshot);
        let last = phases.len().checked_sub(1)?;
        let setting = |name: &str| {
            view_settings::slot(key).and_then(|at| view_settings::get(values, at, name))
        };
        let order: BTreeMap<ObjectId, usize> =
            phases.iter().enumerate().map(|(n, p)| (p.id, n)).collect();
        let at = setting(PHASE_KEY)
            .and_then(|text| text.parse::<ObjectId>().ok())
            .and_then(|id| order.get(&id).copied())
            .unwrap_or(last);
        Some(Self {
            order,
            at,
            filter: setting(FILTER_KEY).map_or_else(PhaseFilter::default, PhaseFilter::parse),
        })
    }

    /// The phasing of the view `view`; `None` when the document has no phases.
    #[must_use]
    pub fn of_view(snapshot: &Snapshot, view: &Object) -> Option<Self> {
        let key = spatial::type_of(snapshot, view.id)?;
        Self::of_values(snapshot, &key, &view.values)
    }

    /// The status of the element `id`; `None` for what has no phases (a datum, a view).
    #[must_use]
    pub fn status(&self, snapshot: &Snapshot, id: ObjectId) -> Option<Status> {
        let chain = chain(snapshot, id);
        if chain.is_empty() {
            return None;
        }
        // A hosted element stands no earlier and no longer than its host.
        let (mut created, mut demolished) = (0, usize::MAX);
        for object in &chain {
            let (from, to) = own(snapshot, object);
            if from == Some(object.id) {
                return Some(Status::Demolished);
            }
            let from = from.and_then(|p| self.order.get(&p).copied()).unwrap_or(0);
            created = created.max(from);
            if let Some(to) = to.and_then(|p| self.order.get(&p).copied()) {
                demolished = demolished.min(to);
            }
        }
        let demolished = demolished.max(created);
        Some(if created > self.at {
            Status::Future
        } else if demolished < self.at {
            Status::Past
        } else if demolished == self.at {
            if created == self.at {
                Status::Temporary
            } else {
                Status::Demolished
            }
        } else if created == self.at {
            Status::New
        } else {
            Status::Existing
        })
    }

    /// How the view draws `id`.
    #[must_use]
    pub fn display(&self, snapshot: &Snapshot, id: ObjectId) -> Display {
        self.status(snapshot, id)
            .map_or(Display::Normal, |s| self.filter.display(s))
    }
}

/// Whether the record `object` itself is demolished in some phase. Its opening is closed and its
/// wall no longer joins others: the model is the state after all the work.
#[must_use]
pub fn comes_down(snapshot: &Snapshot, object: &Object) -> bool {
    own(snapshot, object).1.is_some()
}

/// Whether the elements `a` and `b` stand at the same time in some phase. A new door may take the
/// place of one that is demolished in its phase.
#[must_use]
pub fn together(snapshot: &Snapshot, a: ObjectId, b: ObjectId) -> bool {
    let span = |id: ObjectId| {
        let (mut from, mut to) = (0, usize::MAX);
        let mut order = None;
        for object in chain(snapshot, id) {
            let (created, demolished) = own(snapshot, &object);
            if created.is_none() && demolished.is_none() {
                continue;
            }
            let order = order.get_or_insert_with(|| all(snapshot));
            let at = |p: ObjectId| order.iter().position(|q| q.id == p);
            from = from.max(created.and_then(at).unwrap_or(0));
            to = to.min(demolished.and_then(at).unwrap_or(usize::MAX));
        }
        (from, to)
    };
    let (a, b) = (span(a), span(b));
    // What is built and demolished in one phase stands during that phase.
    a.0 < b.1.max(b.0.saturating_add(1)) && b.0 < a.1.max(a.0.saturating_add(1))
}

/// A copy of a snapshot that is kept for the next reader.
type Kept<K> = Mutex<Vec<(Snapshot, K, Option<Snapshot>)>>;

/// The most copies kept.
const KEPT: usize = 8;

/// The copy of `snapshot` for `key`, made by `make` once. A copy is its own copy.
fn copied<K: PartialEq>(
    kept: &Kept<K>,
    snapshot: &Snapshot,
    key: K,
    make: impl FnOnce() -> Option<Snapshot>,
) -> Option<Snapshot> {
    if let Ok(kept) = kept.lock() {
        let is = |s: &Option<Snapshot>| s.as_ref().is_some_and(|s| s.ptr_eq(snapshot));
        if kept.iter().any(|(_, k, copy)| *k == key && is(copy)) {
            return None;
        }
        if let Some((_, _, copy)) = kept
            .iter()
            .find(|(of, k, _)| *k == key && of.ptr_eq(snapshot))
        {
            return copy.clone();
        }
    }
    let copy = make();
    if let Ok(mut kept) = kept.lock() {
        if kept.len() >= KEPT {
            kept.remove(0);
        }
        kept.push((snapshot.clone(), key, copy.clone()));
    }
    copy
}

static AT_PHASE: Kept<(usize, PhaseFilter)> = Mutex::new(Vec::new());
static STANDING: Kept<()> = Mutex::new(Vec::new());

/// Every record of `snapshot` that carries phases.
fn phased(snapshot: &Snapshot) -> impl Iterator<Item = std::sync::Arc<Object>> + '_ {
    crate::types::ELEMENTS
        .iter()
        .flat_map(|key| spatial::objects_raw(snapshot, key))
}

/// The model as `view` sees it because of its phase and filter: without what is built later, and
/// with what comes down later still standing, so that walls join and openings cut as they do at
/// that time. A copy beside the document; `None` when the view sees the model as it is.
#[must_use]
pub fn seen_at(snapshot: &Snapshot, view: ObjectId) -> Option<Snapshot> {
    let phasing = Phasing::of_view(snapshot, spatial::get(snapshot, view)?.as_ref())?;
    let before = phasing.filter.before();
    if !before && phasing.at + 1 == phasing.order.len() {
        return None;
    }
    let filter = if before {
        phasing.filter
    } else {
        PhaseFilter::All
    };
    copied(&AT_PHASE, snapshot, (phasing.at, filter), || {
        let mut work = WorkingSet::new(snapshot);
        for object in phased(snapshot) {
            let Some(status) = phasing.status(snapshot, object.id) else {
                continue;
            };
            let Ok(handle) = snapshot.resolve(object.id) else {
                continue;
            };
            let gone = status == Status::Future
                || (before && matches!(status, Status::New | Status::Temporary));
            if gone {
                work.delete(handle).ok()?;
                continue;
            }
            let (created, Some(demolished)) = own(snapshot, &object) else {
                continue;
            };
            let at = phasing.order.get(&demolished).copied().unwrap_or(0);
            if created == Some(object.id) || at < phasing.at || (at == phasing.at && !before) {
                continue;
            }
            let key = spatial::type_of(snapshot, object.id)?;
            let [Some(from), Some(to), _] = slots(snapshot, &key) else {
                continue;
            };
            let mut values = object.values.clone();
            *values.get_mut(to)? = None;
            if at == phasing.at && filter == PhaseFilter::Demolition {
                // It stands in the copy and is still drawn as demolished: a record that names
                // itself as its phase says so, see [`Phasing::status`].
                *values.get_mut(from)? = Some(Value::Reference(object.id));
            }
            work.replace_values(handle, values).ok()?;
        }
        (!work.touched().is_empty()).then(|| work.current().clone())
    })
}

/// Which copy of [`seen_at`] `snapshot` is, other than 0; 0 for the model itself.
pub(crate) fn copy_key(snapshot: &Snapshot) -> u64 {
    let Ok(kept) = AT_PHASE.lock() else {
        return 0;
    };
    kept.iter()
        .find(|(_, _, copy)| copy.as_ref().is_some_and(|c| c.ptr_eq(snapshot)))
        .map_or(0, |(_, (at, filter), _)| {
            (*at as u64 + 1) * 16 + *filter as u64
        })
}

/// The model without what is demolished, for quantities; `None` when nothing is.
#[must_use]
pub fn standing(snapshot: &Snapshot) -> Option<Snapshot> {
    if all(snapshot).is_empty() {
        return None;
    }
    copied(&STANDING, snapshot, (), || {
        let mut work = WorkingSet::new(snapshot);
        for object in phased(snapshot) {
            if is_demolished(snapshot, object.id) {
                work.delete(snapshot.resolve(object.id).ok()?).ok()?;
            }
        }
        (!work.touched().is_empty()).then(|| work.current().clone())
    })
}
