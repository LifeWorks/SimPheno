//! Bit-exact port of OCaml 4.14 `Stdlib.Random.State` (determinism item D1).
//!
//! Source: ocaml-4.14.2/stdlib/random.ml. A lagged-Fibonacci F(55, 24, +)
//! generator with an MD5-based seeding procedure. OCaml 5 replaced this with
//! LXM, so the oracle must be built with OCaml 4.14.
//!
//! OCaml `int` is 63-bit; every value handled here fits in `i64` without
//! overflow, and the port keeps the OCaml operation order literally.

use md5::{Digest, Md5};

const MASK30: i64 = 0x3FFF_FFFF;
/// OCaml `max_int` on 64-bit platforms (63-bit ints).
pub const OCAML_MAX_INT: i64 = (1i64 << 62) - 1;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct State {
    st: [i64; 55],
    idx: usize,
}

/// Errors mirroring OCaml's `invalid_arg` cases.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RandomError {
    InvalidBound(&'static str),
}

impl std::fmt::Display for RandomError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RandomError::InvalidBound(name) => write!(f, "invalid_argument: {name}"),
        }
    }
}

impl std::error::Error for RandomError {}

impl State {
    /// The initial state of OCaml 4.14's global generator (`Random.default`)
    pub fn ocaml_default() -> State {
        State {
            st: [
                0x3ae2522b, 0x1d8d4634, 0x15b4fad0, 0x18b14ace, 0x12f8a3c4, 0x3b086c47, 0x16d467d6, 0x101d91c7,
                0x321df177, 0x0176c193, 0x1ff72bf1, 0x1e889109, 0x0b464b18, 0x2b86b97c, 0x0891da48, 0x03137463,
                0x085ac5a1, 0x15d61f2f, 0x3bced359, 0x29c1c132, 0x3a86766e, 0x366d8c86, 0x1f5b6222, 0x3ce1b59f,
                0x2ebf78e1, 0x27cd1b86, 0x258f3dc3, 0x389a8194, 0x02e4c44c, 0x18c43f7d, 0x0f6e534f, 0x1e7df359,
                0x055d0b7e, 0x10e84e7e, 0x126198e4, 0x0e7722cb, 0x1cbede28, 0x3391b964, 0x3d40e92a, 0x0c59933d,
                0x0b8cd0b7, 0x24efff1c, 0x2803fdaa, 0x08ebc72e, 0x0f522e32, 0x05398edc, 0x2144a04c, 0x0aef3cbd,
                0x01ad4719, 0x35b93cd6, 0x2a559d4f, 0x1e6fd768, 0x26e27f36, 0x186f18c3, 0x2fbf967a,
            ],
            idx: 0,
        }
    }

    /// `Random.State.make seed`
    pub fn make(seed: &[i64]) -> State {
        let mut s = State { st: [0; 55], idx: 0 };
        s.full_init(seed);
        s
    }

    fn full_init(&mut self, seed: &[i64]) {
        let default = [0i64];
        let seed: &[i64] = if seed.is_empty() { &default } else { seed };
        let l = seed.len();
        for (i, v) in self.st.iter_mut().enumerate() {
            *v = i as i64;
        }
        // accu starts as the 1-char string "x", then becomes a 16-byte digest
        let mut accu: Vec<u8> = b"x".to_vec();
        let upper = 54 + std::cmp::max(55, l);
        for i in 0..=upper {
            let j = i % 55;
            let k = i % l;
            // combine accu x = Digest.string (accu ^ Int.to_string x)
            let mut h = Md5::new();
            h.update(&accu);
            h.update(seed[k].to_string().as_bytes());
            let d = h.finalize();
            accu = d.to_vec();
            let extract = i64::from(d[0])
                + (i64::from(d[1]) << 8)
                + (i64::from(d[2]) << 16)
                + (i64::from(d[3]) << 24);
            self.st[j] = (self.st[j] ^ extract) & MASK30;
        }
        self.idx = 0;
    }

    /// Internal index (for lockstep fingerprints).
    pub fn idx(&self) -> usize {
        self.idx
    }

    /// Internal 55-word state (for lockstep fingerprints).
    pub fn words(&self) -> &[i64; 55] {
        &self.st
    }

    /// `Random.State.bits`: 30 random bits, 0 <= x < 2^30.
    pub fn bits(&mut self) -> i64 {
        self.idx = (self.idx + 1) % 55;
        let curval = self.st[self.idx];
        let newval = self.st[(self.idx + 24) % 55] + (curval ^ ((curval >> 25) & 0x1F));
        let newval30 = newval & MASK30;
        self.st[self.idx] = newval30;
        newval30
    }

    fn intaux(&mut self, n: i64) -> i64 {
        loop {
            let r = self.bits();
            let v = r % n;
            if r - v > MASK30 - n + 1 {
                continue;
            }
            return v;
        }
    }

    /// `Random.State.int`
    pub fn int(&mut self, bound: i64) -> Result<i64, RandomError> {
        if bound > MASK30 || bound <= 0 {
            Err(RandomError::InvalidBound("Random.int"))
        } else {
            Ok(self.intaux(bound))
        }
    }

    fn int63aux(&mut self, n: i64) -> i64 {
        loop {
            let max_int_32: i64 = (1 << 30) + MASK30;
            let b1 = self.bits();
            let b2 = self.bits();
            let (r, max_int) = if n <= max_int_32 {
                (((b2 & 0x3FFF_C000) << 1) | (b1 >> 15), max_int_32)
            } else {
                let b3 = self.bits();
                (
                    ((((b3 & 0x3FFF_FE00) << 12) | (b2 >> 9)) << 20) | (b1 >> 10),
                    OCAML_MAX_INT,
                )
            };
            let v = r % n;
            if r - v > max_int - n + 1 {
                continue;
            }
            return v;
        }
    }

    /// `Random.State.full_int`
    pub fn full_int(&mut self, bound: i64) -> Result<i64, RandomError> {
        if bound <= 0 || bound > OCAML_MAX_INT {
            Err(RandomError::InvalidBound("Random.full_int"))
        } else if bound > MASK30 {
            Ok(self.int63aux(bound))
        } else {
            Ok(self.intaux(bound))
        }
    }

    /// `Random.State.int64`
    pub fn int64(&mut self, bound: i64) -> Result<i64, RandomError> {
        if bound <= 0 {
            return Err(RandomError::InvalidBound("Random.int64"));
        }
        loop {
            let b1 = self.bits();
            let b2 = self.bits() << 30;
            let b3 = (self.bits() & 7) << 60;
            let r = b1 | b2 | b3;
            let v = r % bound;
            // Int64 arithmetic; no overflow possible since 1 <= bound <= i64::MAX
            if r - v > (i64::MAX - bound) + 1 {
                continue;
            }
            return Ok(v);
        }
    }

    /// `Random.State.float bound` = rawfloat * bound
    pub fn float(&mut self, bound: f64) -> f64 {
        let scale = 1_073_741_824.0_f64; // 2^30
        // OCaml evaluates `let ... and ...` bindings: r1 then r2 (left to right
        // in bytecode and native for simple lets). Verified by oracle tests.
        let r1 = self.bits() as f64;
        let r2 = self.bits() as f64;
        ((r1 / scale + r2) / scale) * bound
    }

    /// `Random.State.bool`
    pub fn bool(&mut self) -> bool {
        self.bits() & 1 == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bits_are_30_bits() {
        let mut s = State::make(&[42]);
        for _ in 0..10_000 {
            let b = s.bits();
            assert!((0..(1 << 30)).contains(&b));
        }
    }

    #[test]
    fn int_in_range() {
        let mut s = State::make(&[1, 2, 3]);
        for n in 1..500 {
            let v = s.int(n).unwrap_or(-1);
            assert!((0..n).contains(&v));
        }
        assert!(s.int(0).is_err());
        assert!(s.int(1 << 30).is_err());
    }

    #[test]
    fn float_in_range() {
        let mut s = State::make(&[7]);
        for _ in 0..10_000 {
            let f = s.float(1.0);
            assert!((0.0..=1.0).contains(&f));
        }
    }

    #[test]
    fn deterministic() {
        let mut a = State::make(&[226011309]);
        let mut b = State::make(&[226011309]);
        for _ in 0..1000 {
            assert_eq!(a.bits(), b.bits());
        }
    }
}
