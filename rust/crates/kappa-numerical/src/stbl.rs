//! An OCaml `Hashtbl` that is never iterated: only `find` / `add` /
//! `remove` / `replace`, with `add` shadowing an existing binding and
//! `remove` revealing it again. The bucket order of OCaml is not
//! observable through these operations, so a `HashMap` of stacks is
//! enough.

use std::collections::HashMap;
use std::hash::Hash;

#[derive(Debug, Clone)]
pub struct STbl<K: Eq + Hash, V> {
    m: HashMap<K, Vec<V>>,
}

impl<K: Eq + Hash, V> Default for STbl<K, V> {
    fn default() -> Self {
        STbl { m: HashMap::new() }
    }
}

impl<K: Eq + Hash, V> STbl<K, V> {
    pub fn create() -> Self {
        Self::default()
    }

    pub fn find(&self, k: &K) -> Option<&V> {
        self.m.get(k).and_then(|v| v.last())
    }

    pub fn find_mut(&mut self, k: &K) -> Option<&mut V> {
        self.m.get_mut(k).and_then(|v| v.last_mut())
    }

    pub fn mem(&self, k: &K) -> bool {
        self.find(k).is_some()
    }

    pub fn add(&mut self, k: K, v: V) {
        self.m.entry(k).or_default().push(v);
    }

    pub fn remove(&mut self, k: &K) {
        if let Some(s) = self.m.get_mut(k) {
            s.pop();
            if s.is_empty() {
                self.m.remove(k);
            }
        }
    }
}

impl<K: Eq + Hash, V> STbl<K, V> {
    /// `let v = find t k in remove t k; v` (the most recent binding)
    pub fn take(&mut self, k: &K) -> Option<V> {
        let s = self.m.get_mut(k)?;
        let v = s.pop();
        if s.is_empty() {
            self.m.remove(k);
        }
        v
    }
}
