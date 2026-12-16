//! OCaml 4.14 (non-randomized) `Hashtbl` with the key types core/cflow uses:
//! `int` and `int * int * int` (the quarks of `Causal.grid`).
//!
//! Same layout as `ocaml_compat::hashtbl` (which only has `int` keys):
//! `Hashtbl.hash` = `caml_hash 10 100 0` (a tuple mixes its header
//! `wosize lsl 10` and then its fields), power-of-two bucket arrays of at
//! least 16 slots, new bindings prepended to their bucket, order-preserving
//! resize when `size > 2 * buckets`, `iter`/`fold` from bucket 0, head
//! first. The visit order of `iter`/`fold` is therefore OCaml's.

fn mix(mut h: u32, mut d: u32) -> u32 {
    d = d.wrapping_mul(0xcc9e_2d51);
    d = d.rotate_left(15);
    d = d.wrapping_mul(0x1b87_3593);
    h ^= d;
    h = h.rotate_left(13);
    h.wrapping_mul(5).wrapping_add(0xe654_6b64)
}

fn final_mix(mut h: u32) -> u32 {
    h ^= h >> 16;
    h = h.wrapping_mul(0x85eb_ca6b);
    h ^= h >> 13;
    h = h.wrapping_mul(0xc2b2_ae35);
    h ^ (h >> 16)
}

/// `caml_hash_mix_intnat` on the tagged representation of an OCaml int
fn mix_int(h: u32, x: i64) -> u32 {
    let v = x.wrapping_mul(2).wrapping_add(1);
    mix(h, ((v >> 32) ^ (v >> 63) ^ v) as u32)
}

/// Keys with OCaml's structural hash
pub trait OHash: Eq + Clone {
    /// `Hashtbl.hash key`
    fn ocaml_hash(&self) -> u32;
}

impl OHash for i64 {
    fn ocaml_hash(&self) -> u32 {
        final_mix(mix_int(0, *self)) & 0x3FFF_FFFF
    }
}

impl OHash for (i64, i64, i64) {
    fn ocaml_hash(&self) -> u32 {
        // header of a 3-field block, tag 0 (colour bits cleared)
        let h = mix(0, 3 << 10);
        let h = mix_int(h, self.0);
        let h = mix_int(h, self.1);
        let h = mix_int(h, self.2);
        final_mix(h) & 0x3FFF_FFFF
    }
}

/// `('k, 'v) Hashtbl.t`
#[derive(Debug, Clone)]
pub struct Hashtbl<K, V> {
    initial_size: usize,
    size: usize,
    /// each bucket head first, like the OCaml `Cons` chain
    data: Vec<Vec<(K, V)>>,
}

fn power_2_above(mut x: usize, n: usize) -> usize {
    while x < n {
        x *= 2;
    }
    x
}

impl<K: OHash, V> Hashtbl<K, V> {
    /// `Hashtbl.create n`
    pub fn create(n: i64) -> Self {
        let s = power_2_above(16, usize::try_from(n).unwrap_or(0));
        Hashtbl { initial_size: s, size: 0, data: (0..s).map(|_| Vec::new()).collect() }
    }

    fn key_index(&self, key: &K) -> usize {
        (key.ocaml_hash() as usize) & (self.data.len() - 1)
    }

    /// `Hashtbl.length`
    pub fn length(&self) -> usize {
        self.size
    }

    /// `Hashtbl.mem`
    pub fn mem(&self, key: &K) -> bool {
        self.data[self.key_index(key)].iter().any(|(k, _)| k == key)
    }

    /// `Hashtbl.find` (`None` = `Not_found`): the most recent binding
    pub fn find(&self, key: &K) -> Option<&V> {
        self.data[self.key_index(key)].iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }

    /// `Hashtbl.find_all`: every binding, most recent first
    pub fn find_all(&self, key: &K) -> Vec<&V> {
        self.data[self.key_index(key)].iter().filter(|(k, _)| k == key).map(|(_, v)| v).collect()
    }

    fn grow(&mut self) {
        if self.size > self.data.len() << 1 {
            let nsize = self.data.len() * 2;
            let old = std::mem::replace(&mut self.data, (0..nsize).map(|_| Vec::new()).collect());
            for bucket in old {
                for (k, v) in bucket {
                    let i = self.key_index(&k);
                    self.data[i].push((k, v));
                }
            }
        }
    }

    /// `Hashtbl.replace`
    pub fn replace(&mut self, key: K, data: V) {
        let i = self.key_index(&key);
        if let Some(slot) = self.data[i].iter_mut().find(|(k, _)| *k == key) {
            slot.1 = data;
            return;
        }
        self.data[i].insert(0, (key, data));
        self.size += 1;
        self.grow();
    }

    /// `Hashtbl.add` (prepends, shadowing an older binding)
    pub fn add(&mut self, key: K, data: V) {
        let i = self.key_index(&key);
        self.data[i].insert(0, (key, data));
        self.size += 1;
        self.grow();
    }

    /// `Hashtbl.remove` (the most recent binding)
    pub fn remove(&mut self, key: &K) {
        let i = self.key_index(key);
        if let Some(p) = self.data[i].iter().position(|(k, _)| k == key) {
            self.data[i].remove(p);
            self.size -= 1;
        }
    }

    /// `Hashtbl.reset`
    pub fn reset(&mut self) {
        self.size = 0;
        self.data = (0..self.initial_size).map(|_| Vec::new()).collect();
    }

    /// The bindings in `Hashtbl.iter`/`fold` order
    pub fn iter(&self) -> impl Iterator<Item = (&K, &V)> {
        self.data.iter().flat_map(|b| b.iter().map(|(k, v)| (k, v)))
    }

    /// `Hashtbl.fold f tbl acc`
    pub fn fold<A>(&self, acc: A, mut f: impl FnMut(&K, &V, A) -> A) -> A {
        self.iter().fold(acc, |a, (k, v)| f(k, v, a))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashes() {
        // values of OCaml 4.14 `Hashtbl.hash`
        assert_eq!((1i64, 2i64, 3i64).ocaml_hash(), 369_955_794);
        assert_eq!((0i64, -1i64, 1i64).ocaml_hash(), 275_636_892);
        assert_eq!(5i64.ocaml_hash(), 378_313_623);
    }
}
