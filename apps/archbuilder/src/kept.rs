//! What the interface derives from the document and reads again at every frame and every move of
//! the pointer, kept while the document stays as it is. In a project of thousands of elements even
//! asking whether a drawing is still current takes milliseconds.

use std::sync::{Arc, Mutex};

use arc_doc::Snapshot;

/// Values of `V` for the last few keys, each with the state of the document it was made from.
#[derive(Debug)]
pub struct Kept<K, V>(Mutex<Vec<(Snapshot, K, Arc<V>)>>);

/// The views shown at once are few.
const MAX: usize = 8;

impl<K: PartialEq, V> Kept<K, V> {
    /// Nothing kept yet.
    #[must_use]
    pub const fn new() -> Self {
        Self(Mutex::new(Vec::new()))
    }

    /// The value for `key` in `snapshot`: the one kept, or else what `make` gives, which is kept
    /// unless it is `None`.
    pub fn get(
        &self,
        snapshot: &Snapshot,
        key: K,
        make: impl FnOnce() -> Option<Arc<V>>,
    ) -> Option<Arc<V>> {
        let held = self.0.lock().ok().and_then(|kept| {
            kept.iter()
                .find(|(s, k, _)| s.ptr_eq(snapshot) && *k == key)
                .map(|(_, _, v)| Arc::clone(v))
        });
        if held.is_some() {
            return held;
        }
        let value = make()?;
        if let Ok(mut kept) = self.0.lock() {
            kept.retain(|(_, k, _)| *k != key);
            if kept.len() >= MAX {
                kept.remove(0);
            }
            kept.push((snapshot.clone(), key, Arc::clone(&value)));
        }
        Some(value)
    }
}

impl<K: PartialEq, V> Default for Kept<K, V> {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_value_is_made_once_for_each_state_of_the_document() {
        let state = || Snapshot::empty(Arc::new(arc_doc::TypeRegistry::new()));
        let (first, second) = (state(), state());
        let kept = Kept::new();
        let made = std::cell::Cell::new(0);
        let ask = |snapshot: &Snapshot, key: u8| {
            kept.get(snapshot, key, || {
                made.set(made.get() + 1);
                Some(Arc::new(made.get()))
            })
            .map(|v| *v)
        };
        assert_eq!((ask(&first, 1), ask(&first, 1)), (Some(1), Some(1)));
        assert_eq!((ask(&first, 2), ask(&second, 1)), (Some(2), Some(3)));
        assert_eq!(kept.get(&second, 9, || None), None);
        assert_eq!(ask(&second, 9), Some(4));
    }
}
