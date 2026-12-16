//! Port of core/KaSa_rep/more_datastructures/wrapped_modules.ml: the
//! logged sets/maps of strings, ints, int pairs and chars. They share their
//! types with the plain `kappa_ds` sets/maps (`Logged*` and `Parano*` are
//! the same here); the logging operations are in [`crate::map_wrapper`].

use kappa_ds::map::Map;
use kappa_ds::set::Set;

pub type LoggedStringSet = Set<String>;
pub type LoggedStringMap<V> = Map<String, V>;
pub type LoggedIntSet = Set<i64>;
pub type LoggedIntMap<V> = Map<i64, V>;
pub type LoggedInt2Set = Set<(i64, i64)>;
pub type LoggedInt2Map<V> = Map<(i64, i64), V>;
pub type LoggedCharSet = Set<u8>;
pub type LoggedCharMap<V> = Map<u8, V>;
pub type ParanoStringSet = Set<String>;
pub type ParanoStringMap<V> = Map<String, V>;
pub type ParanoIntSet = Set<i64>;
pub type ParanoIntMap<V> = Map<i64, V>;
pub type ParanoInt2Set = Set<(i64, i64)>;
pub type ParanoInt2Map<V> = Map<(i64, i64), V>;
pub type ParanoCharSet = Set<u8>;
pub type ParanoCharMap<V> = Map<u8, V>;
