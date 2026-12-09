//! Reproduction of the hashing primitives of `core/dataStructures/lockstep.ml`
//! so the Rust simulator can emit traces comparable with the OCaml oracle.

use crate::random::State;

const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;

#[derive(Clone, Debug)]
pub struct Hasher {
    h: u64,
}

impl Default for Hasher {
    fn default() -> Self {
        Hasher { h: FNV_OFFSET }
    }
}

impl Hasher {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn feed_str(&mut self, s: &str) {
        for b in s.bytes() {
            self.h = (self.h ^ u64::from(b)).wrapping_mul(FNV_PRIME);
        }
    }

    /// decimal representation followed by ';'
    pub fn feed_int(&mut self, i: i64) {
        self.feed_str(&i.to_string());
        self.feed_str(";");
    }

    /// 16 lowercase hex digits of the IEEE-754 bits followed by ';'
    pub fn feed_float(&mut self, f: f64) {
        self.feed_str(&format!("{:016x}", f.to_bits()));
        self.feed_str(";");
    }

    pub fn hex(&self) -> String {
        format!("{:016x}", self.h)
    }
}

/// Same as `Lockstep.rng_fingerprint`.
pub fn rng_fingerprint(rs: &State) -> String {
    let mut h = Hasher::new();
    h.feed_int(rs.idx() as i64);
    for &w in rs.words() {
        h.feed_int(w);
    }
    h.hex()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fnv1a_known_vectors() {
        // standard FNV-1a 64 test vectors
        let mut h = Hasher::new();
        assert_eq!(h.hex(), "cbf29ce484222325");
        h.feed_str("a");
        assert_eq!(h.hex(), "af63dc4c8601ec8c");
        let mut h = Hasher::new();
        h.feed_str("foobar");
        assert_eq!(h.hex(), "85944171f73967e8");
    }
}
