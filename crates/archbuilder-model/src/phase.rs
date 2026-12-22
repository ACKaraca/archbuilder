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

use arc_base::ObjectId;
use arc_doc::{Object, Snapshot, Value};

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
}

impl PhaseFilter {
    /// Every filter.
    pub const ALL: [Self; 5] = [
        Self::All,
        Self::Complete,
        Self::Existing,
        Self::Demolition,
        Self::New,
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

    /// How an element of `status` is drawn.
    #[must_use]
    pub const fn display(self, status: Status) -> Display {
        use Status as S;
        match (self, status) {
            (_, S::Future | S::Past)
            | (Self::Complete, S::Demolished | S::Temporary)
            | (Self::Existing, S::New | S::Temporary)
            | (Self::Demolition, S::New | S::Temporary)
            | (Self::New, S::Existing | S::Demolished) => Display::Hidden,
            (Self::All | Self::Demolition, S::Existing) => Display::Halftone,
            (Self::All | Self::Demolition | Self::New, S::Demolished | S::Temporary) => {
                Display::Dashed
            }
            (Self::All | Self::Complete | Self::New, S::New)
            | (Self::Complete, S::Existing)
            | (Self::Existing, S::Existing | S::Demolished) => Display::Normal,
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
