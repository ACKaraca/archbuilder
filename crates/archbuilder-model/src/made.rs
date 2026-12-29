//! What is already derived for one snapshot.
//!
//! The stores of [`crate::cleanup`] find a result again after a commit, but list and compare
//! everything it was made from at each question. The checks of a commit, the drawings of a sheet
//! set and the exports of one snapshot ask the same questions many times over; here each is
//! answered once per snapshot and then found with one look-up.

use std::collections::HashMap;
use std::hash::Hash;
use std::sync::{Arc, Mutex, OnceLock};

use arc_base::ObjectId;
use arc_doc::{Object, Snapshot};

use crate::cleanup::{CleanFloor, Piece, StoreyLayers};
use crate::{floor, room, terrain};

/// The snapshots with results: the one before a command, the ones it makes, and the one a
/// proposal or a drag is compared with.
const SNAPSHOTS: usize = 4;
static MADE: Mutex<Vec<Arc<Made>>> = Mutex::new(Vec::new());

/// Results by what they are of.
pub(crate) type Memo<K, V> = Mutex<HashMap<K, V>>;
/// What bounds rooms from above.
pub(crate) type Surfaces = Vec<(room::Bound, Vec<terrain::Piece>)>;

/// The objects of one type, each list in identifier order. The lists after the first are made
/// when they are asked for: the groups and design options that decide them are lists too.
#[derive(Default)]
pub(crate) struct Listed {
    pub all: Vec<Arc<Object>>,
    /// Those outside of group definitions; `None` when there are no groups.
    pub outside: OnceLock<Option<Vec<Arc<Object>>>>,
    /// Those outside of group definitions and of hidden design options; `None` when there are no
    /// options.
    pub shown: OnceLock<Option<Vec<Arc<Object>>>>,
    /// The places of the objects of each owner in the list of those outside of definitions.
    pub owned: OnceLock<HashMap<ObjectId, Vec<usize>>>,
}

/// The results of one snapshot.
pub(crate) struct Made {
    snapshot: Snapshot,
    pub lists: Memo<String, Arc<Listed>>,
    pub clean_floors: OnceLock<Vec<Arc<CleanFloor>>>,
    pub floors: Memo<ObjectId, Option<Arc<floor::Derived>>>,
    /// The floors before joins and cuts.
    pub plain_floors: Memo<ObjectId, Option<Arc<floor::Derived>>>,
    pub layers: Memo<ObjectId, Arc<StoreyLayers>>,
    /// The solids of a wall, with its openings cut or not.
    pub pieces: Memo<(ObjectId, bool), Arc<Vec<Piece>>>,
    /// What bounds the rooms of a storey above a base (by its bits), with ceilings or without.
    pub surfaces: Memo<(ObjectId, u64, bool), Arc<Surfaces>>,
    pub shapes: Memo<ObjectId, Option<Arc<room::Shape>>>,
    /// The layers of a wall in bands, before joins and cuts, with its openings cut or not.
    pub parts: Memo<(ObjectId, bool), Option<Arc<Vec<crate::cleanup::Part>>>>,
    /// The join and cut records that count (see [`crate::bodies`]).
    pub relations: OnceLock<(Vec<crate::bodies::Join>, Vec<crate::bodies::Cut>)>,
    /// The bodies whose prisms share space without a record for the pair.
    pub marks: OnceLock<Arc<Vec<crate::bodies::Overlap>>>,
    /// The bodies that share space without a record for the pair.
    pub overlaps: OnceLock<Arc<Vec<crate::bodies::Overlap>>>,
    /// Whether a join has an effect, by its record.
    pub active: Memo<ObjectId, bool>,
    /// The exact body of an element before joins and cuts.
    pub spaces: Memo<ObjectId, Arc<Vec<crate::bodies::Space>>>,
    /// The totals of every circuit.
    pub circuits: OnceLock<HashMap<ObjectId, crate::circuit::Totals>>,
    /// The bending schedule.
    pub bar_list: OnceLock<Vec<crate::rebar::Position>>,
}

impl Made {
    /// The results of `snapshot` so far.
    pub fn of(snapshot: &Snapshot) -> Arc<Self> {
        let fresh = || {
            Arc::new(Self {
                snapshot: snapshot.clone(),
                lists: Mutex::default(),
                clean_floors: OnceLock::new(),
                floors: Mutex::default(),
                plain_floors: Mutex::default(),
                layers: Mutex::default(),
                pieces: Mutex::default(),
                surfaces: Mutex::default(),
                shapes: Mutex::default(),
                parts: Mutex::default(),
                relations: OnceLock::new(),
                overlaps: OnceLock::new(),
                marks: OnceLock::new(),
                active: Mutex::default(),
                spaces: Mutex::default(),
                circuits: OnceLock::new(),
                bar_list: OnceLock::new(),
            })
        };
        let Ok(mut all) = MADE.lock() else {
            return fresh();
        };
        if let Some(at) = all.iter().position(|m| m.snapshot.ptr_eq(snapshot)) {
            // The one that was asked for last goes last.
            let made = all.remove(at);
            all.push(Arc::clone(&made));
            return made;
        }
        let old = (all.len() >= SNAPSHOTS).then(|| all.remove(0));
        let made = fresh();
        all.push(Arc::clone(&made));
        drop(all);
        // Freed without the lock: it can be a whole building.
        drop(old);
        made
    }

    /// Whether `object` is the snapshot's own record: a caller may ask about a changed copy.
    pub fn owns(&self, object: &Object) -> bool {
        let handle = self.snapshot.resolve(object.id).ok();
        handle
            .and_then(|h| self.snapshot.get(h).ok())
            .is_some_and(|own| std::ptr::eq(Arc::as_ptr(own), object))
    }
}

/// The result kept in `memo` under `key`.
pub(crate) fn known<K: Hash + Eq, V: Clone>(memo: &Memo<K, V>, key: &K) -> Option<V> {
    memo.lock().ok().and_then(|m| m.get(key).cloned())
}

/// The result kept in `memo` under `key`, else what `make` gives. The lock is not held while it
/// is made, so making one result may ask for others.
pub(crate) fn once<K: Hash + Eq, V: Clone>(
    memo: &Memo<K, V>,
    key: K,
    make: impl FnOnce() -> V,
) -> V {
    known(memo, &key).unwrap_or_else(|| {
        let value = make();
        if let Ok(mut m) = memo.lock() {
            m.insert(key, value.clone());
        }
        value
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_result_is_made_once_and_may_ask_for_another() {
        let memo: Memo<u32, u32> = Mutex::default();
        let inner = || once(&memo, 1, || 7);
        assert_eq!(once(&memo, 2, || inner() + 1), 8);
        assert_eq!(once(&memo, 2, || 0), 8);
        assert_eq!(once(&memo, 1, || 0), 7);
    }
}
