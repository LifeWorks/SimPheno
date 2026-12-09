//! OCaml 4.14 `Hashtbl` for `int` keys (determinism item D7).
//!
//! Iteration order is observable in KaSim: `Hashtbl.fold` over
//! `changed_connectivity` (generic_rule_interpreter.ml) decides the insertion
//! order into a `ValMap`, hence its shape and random picks. This reproduces
//! the bucket layout exactly: `caml_hash` on the tagged int, power-of-two
//! bucket arrays, new cells prepended, order-preserving in-place `resize`
//! when `size > 2 * buckets`, `fold` from bucket 0, head first.
//!
//! Not modelled: `OCAMLRUNPARAM=R` (randomized tables), which KaSim does not
//! set and which makes OCaml itself non-reproducible.

fn rotl(x: u32, r: u32) -> u32 {
    x.rotate_left(r)
}

fn mix(mut h: u32, mut d: u32) -> u32 {
    d = d.wrapping_mul(0xcc9e_2d51);
    d = rotl(d, 15);
    d = d.wrapping_mul(0x1b87_3593);
    h ^= d;
    h = rotl(h, 13);
    h.wrapping_mul(5).wrapping_add(0xe654_6b64)
}

fn final_mix(mut h: u32) -> u32 {
    h ^= h >> 16;
    h = h.wrapping_mul(0x85eb_ca6b);
    h ^= h >> 13;
    h = h.wrapping_mul(0xc2b2_ae35);
    h ^ (h >> 16)
}

/// `Hashtbl.hash` (= `caml_hash 10 100 0`) of an OCaml `int`.
pub fn hash_int(x: i64) -> i64 {
    let v = x.wrapping_mul(2).wrapping_add(1); // tagged representation
    let n = ((v >> 32) ^ (v >> 63) ^ v) as u32; // caml_hash_mix_intnat
    i64::from(final_mix(mix(0, n)) & 0x3FFF_FFFF)
}

#[derive(Debug, Clone)]
pub struct Hashtbl<V> {
    initial_size: usize,
    size: usize,
    /// each bucket is head-first, like the OCaml `Cons` list
    data: Vec<Vec<(i64, V)>>,
}

fn power_2_above(mut x: usize, n: usize) -> usize {
    while x < n {
        x *= 2;
    }
    x
}

impl<V> Hashtbl<V> {
    pub fn create(initial_size: usize) -> Self {
        let s = power_2_above(16, initial_size);
        Hashtbl { initial_size: s, size: 0, data: (0..s).map(|_| Vec::new()).collect() }
    }

    fn key_index(&self, key: i64) -> usize {
        (hash_int(key) as usize) & (self.data.len() - 1)
    }

    pub fn length(&self) -> usize {
        self.size
    }

    pub fn is_empty(&self) -> bool {
        self.size == 0
    }

    pub fn mem(&self, key: i64) -> bool {
        self.data[self.key_index(key)].iter().any(|(k, _)| *k == key)
    }

    pub fn find(&self, key: i64) -> Option<&V> {
        self.data[self.key_index(key)].iter().find(|(k, _)| *k == key).map(|(_, v)| v)
    }

    pub fn replace(&mut self, key: i64, data: V) {
        let i = self.key_index(key);
        if let Some(slot) = self.data[i].iter_mut().find(|(k, _)| *k == key) {
            slot.1 = data;
            return;
        }
        self.data[i].insert(0, (key, data));
        self.size += 1;
        if self.size > self.data.len() << 1 {
            self.resize();
        }
    }

    /// `Hashtbl.add`: always prepends (shadowing an existing binding).
    pub fn add(&mut self, key: i64, data: V) {
        let i = self.key_index(key);
        self.data[i].insert(0, (key, data));
        self.size += 1;
        if self.size > self.data.len() << 1 {
            self.resize();
        }
    }

    /// `Hashtbl.remove`: removes the most recent binding.
    pub fn remove(&mut self, key: i64) {
        let i = self.key_index(key);
        if let Some(p) = self.data[i].iter().position(|(k, _)| *k == key) {
            self.data[i].remove(p);
            self.size -= 1;
        }
    }

    /// In-place resize: old buckets in index order, each head to tail,
    /// appended at the tail of their new bucket.
    fn resize(&mut self) {
        let nsize = self.data.len() * 2;
        let old = std::mem::replace(&mut self.data, (0..nsize).map(|_| Vec::new()).collect());
        for bucket in old {
            for (k, v) in bucket {
                let i = self.key_index(k);
                self.data[i].push((k, v));
            }
        }
    }

    /// `Hashtbl.reset`: back to the initial bucket count.
    pub fn reset(&mut self) {
        self.size = 0;
        if self.data.len() == self.initial_size {
            self.data.iter_mut().for_each(Vec::clear);
        } else {
            self.data = (0..self.initial_size).map(|_| Vec::new()).collect();
        }
    }

    /// Bindings in OCaml `fold`/`iter` visit order.
    pub fn iter(&self) -> impl Iterator<Item = (i64, &V)> {
        self.data.iter().flat_map(|b| b.iter().map(|(k, v)| (*k, v)))
    }

    pub fn fold<A>(&self, acc: A, mut f: impl FnMut(i64, &V, A) -> A) -> A {
        self.iter().fold(acc, |a, (k, v)| f(k, v, a))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_hashes() {
        assert_eq!(hash_int(0), 129_913_994);
        assert_eq!(hash_int(1), 883_721_435);
        assert_eq!(hash_int(-1), 911_466_517);
        assert_eq!(hash_int((1 << 62) - 1), 952_257_787);
        assert_eq!(hash_int(123_456_789), 661_516_754);
    }
}
