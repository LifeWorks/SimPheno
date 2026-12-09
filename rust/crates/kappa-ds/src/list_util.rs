//! Port of the random choice of `List_util` (determinism item D6).

use ocaml_compat::random::{RandomError, State};

/// OCaml `List_util.random rs l = List.nth l (Random.State.int rs (List.length l))`.
/// An empty list makes `Random.State.int` raise `Invalid_argument`, before
/// drawing anything: same here (`Err`, RNG untouched).
pub fn random<'a, T>(rs: &mut State, l: &'a [T]) -> Result<&'a T, RandomError> {
    let i = rs.int(l.len() as i64)?;
    l.get(i as usize).ok_or(RandomError::InvalidBound("List.nth"))
}
