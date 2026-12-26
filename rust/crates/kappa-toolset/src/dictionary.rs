//! Port of core/KaSa_rep/more_datastructures/dictionary.ml
//! (`Dictionary.Dictionary (Hash)` / `Dictionary_of_Ord (O)`): values
//! numbered 0, 1, ... with two associated data `'a` and `'b`.
//!
//! Faithfulness points:
//! * `allocate*` tests OCaml's physical equality `asso' == asso` first:
//!   here the [`PhysEq`] trait (value equality for immediate types, pointer
//!   equality for `Rc`).
//! * `translate`/`iter` stabilize a copy (O(n)) when the dictionary is not
//!   stabilized, and do not keep it.
//! * Upstream bug fixed (UB-50, batch b5; dev/oracle/known_diffs/UB-50.patch):
//!   `unsafe_allocate` marks the dictionary as unstabilized, as
//!   `allocate` does, so `translate`/`iter` see the new entry (upstream
//!   kept the flag). Re-allocating an existing value gives it a new id:
//!   that is the "unsafe" part.
//! * The exceptions are `Exn::Other` with OCaml's `Printexc` names
//!   (`exn_to_json` gives `"Unknown"` for them).

use crate::hash::{self, Hash};
use kappa_params::exception::warn;
use kappa_params::exception_without_parameter::Errors;
use kappa_params::exn::Exn;
use kappa_params::remanent_parameters_sig::Parameters;
use std::rc::Rc;

const FILE: &str = "core/KaSa_rep/more_datastructures/dictionary.ml";

/// `Association_is_existing_with_the_same_value_in_a_different_location_memory`
pub fn association_is_existing_with_the_same_value_in_a_different_location_memory() -> Exn {
    Exn::Other(
        "Kappa_kasa_kastor_toolset__Dictionary.Association_is_existing_with_the_same_value_in_a_different_location_memory"
            .into(),
    )
}

/// `Association_is_not_defined`
pub fn association_is_not_defined() -> Exn {
    Exn::Other("Kappa_kasa_kastor_toolset__Dictionary.Association_is_not_defined".into())
}

/// OCaml's physical equality `==` on the associated data
pub trait PhysEq {
    fn phys_eq(&self, other: &Self) -> bool;
}

macro_rules! phys_eq_value {
    ($($t:ty),*) => {$(
        impl PhysEq for $t {
            fn phys_eq(&self, other: &Self) -> bool {
                self == other
            }
        }
    )*};
}
phys_eq_value!((), bool, u8, char, i32, i64, usize);

impl<T: ?Sized> PhysEq for Rc<T> {
    fn phys_eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(self, other)
    }
}

#[derive(Debug)]
struct InConstruction<K, A, B> {
    hash_table: Hash<K, (A, B)>,
    fresh: i64,
}

impl<K, A, B> Clone for InConstruction<K, A, B> {
    fn clone(&self) -> Self {
        InConstruction {
            hash_table: self.hash_table.clone(),
            fresh: self.fresh,
        }
    }
}

type Stabilized<K, A, B> = Rc<Vec<Option<(K, A, B)>>>;

/// `('a, 'b) dictionary` (keys are ints, values of type `K`)
#[derive(Debug)]
pub struct Dictionary<K, A, B> {
    is_stabilized: bool,
    stabilized: Stabilized<K, A, B>,
    in_construction: InConstruction<K, A, B>,
}

impl<K, A, B> Clone for Dictionary<K, A, B> {
    fn clone(&self) -> Self {
        Dictionary {
            is_stabilized: self.is_stabilized,
            stabilized: Rc::clone(&self.stabilized),
            in_construction: self.in_construction.clone(),
        }
    }
}

/// `allocate*` result: `(key, 'a, 'b, dictionary)`
pub type Allocated<K, A, B> = (i64, A, B, Dictionary<K, A, B>);

fn invalid_arg<T>(
    parameters: &Parameters,
    error: Errors,
    line: i64,
    message: &str,
    exn: Exn,
    default: T,
) -> (Errors, T) {
    warn(parameters, error, (FILE, line), message, exn, default)
}

impl<K: Ord + Clone, A: Clone, B: Clone> Dictionary<K, A, B> {
    /// `init ()`
    pub fn init() -> Self {
        Dictionary {
            in_construction: InConstruction {
                hash_table: hash::create(1),
                fresh: 0,
            },
            stabilized: Rc::new(Vec::new()),
            is_stabilized: true,
        }
    }

    /// `member parameters error value dictionary`
    pub fn member(
        parameters: &Parameters,
        error: Errors,
        value: &K,
        dictionary: &Self,
    ) -> (Errors, bool) {
        let (error, output) = hash::find_option_without_logs(
            parameters,
            error,
            value,
            &dictionary.in_construction.hash_table,
        );
        (error, output.is_some())
    }

    fn prestabilize(ic: &InConstruction<K, A, B>) -> Stabilized<K, A, B> {
        let mut array: Vec<Option<(K, A, B)>> = vec![None; ic.fresh.max(0) as usize];
        hash::iter(
            &mut |a: &K, (asso, asso2): &(A, B), i| {
                if let Some(slot) = usize::try_from(i).ok().and_then(|i| array.get_mut(i)) {
                    *slot = Some((a.clone(), asso.clone(), asso2.clone()));
                }
            },
            &ic.hash_table,
        );
        Rc::new(array)
    }

    /// `stabilize dictionary`
    pub fn stabilize(dictionary: &Self) -> Self {
        if dictionary.is_stabilized {
            dictionary.clone()
        } else {
            Dictionary {
                in_construction: dictionary.in_construction.clone(),
                is_stabilized: true,
                stabilized: Self::prestabilize(&dictionary.in_construction),
            }
        }
    }

    /// `translate parameters error key dictionary`
    pub fn translate(
        parameters: &Parameters,
        error: Errors,
        key: i64,
        dictionary: &Self,
    ) -> (Errors, Option<(K, A, B)>) {
        let d = Self::stabilize(dictionary);
        let st = &d.stabilized;
        if key >= 0 && (key as usize) < st.len() {
            match &st[key as usize] {
                Some(a) => (error, Some(a.clone())),
                None => invalid_arg(
                    parameters,
                    error,
                    155,
                    "missing entry",
                    association_is_not_defined(),
                    None,
                ),
            }
        } else if key < 0 {
            invalid_arg(
                parameters,
                error,
                158,
                "negative key are not allowed",
                association_is_not_defined(),
                None,
            )
        } else {
            invalid_arg(
                parameters,
                error,
                161,
                "missing entry",
                association_is_not_defined(),
                None,
            )
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn allocate_uniquely_or_not(
        uniquely: bool,
        parameters: &Parameters,
        error: Errors,
        compare: &mut dyn FnMut(&A, &A) -> i64,
        value: K,
        asso: A,
        build: &mut dyn FnMut(i64) -> B,
        dictionary: &Self,
    ) -> (Errors, (bool, Option<Allocated<K, A, B>>))
    where
        A: PhysEq,
    {
        let ic = &dictionary.in_construction;
        match hash::find_option_without_logs(parameters, error, &value, &ic.hash_table) {
            (error, None) => {
                let fresh = ic.fresh;
                let asso_id = build(fresh);
                let (error, hash_table) = hash::add(
                    parameters,
                    error,
                    value,
                    (asso.clone(), asso_id.clone()),
                    fresh,
                    &ic.hash_table,
                );
                let d = Dictionary {
                    is_stabilized: false,
                    stabilized: Rc::clone(&dictionary.stabilized),
                    in_construction: InConstruction {
                        hash_table,
                        fresh: fresh + 1,
                    },
                };
                (error, (true, Some((fresh, asso, asso_id, d))))
            }
            (error, Some((i, (asso2, asso2_id)))) => {
                if asso2.phys_eq(&asso) {
                    (
                        error,
                        (false, Some((i, asso2, asso2_id, dictionary.clone()))),
                    )
                } else if compare(&asso, &asso2) == 0 {
                    if uniquely {
                        invalid_arg(
                            parameters,
                            error,
                            225,
                            "wrong association (the image is not uniquely described in memory)",
                            association_is_existing_with_the_same_value_in_a_different_location_memory(),
                            (false, None),
                        )
                    } else {
                        (
                            error,
                            (false, Some((i, asso2, asso2_id, dictionary.clone()))),
                        )
                    }
                } else {
                    invalid_arg(
                        parameters,
                        error,
                        232,
                        "wrong association (several images for the same key)",
                        association_is_existing_with_the_same_value_in_a_different_location_memory(
                        ),
                        (false, None),
                    )
                }
            }
        }
    }

    /// `allocate parameters error compare value asso build dictionary`
    #[allow(clippy::too_many_arguments)]
    pub fn allocate(
        parameters: &Parameters,
        error: Errors,
        compare: &mut dyn FnMut(&A, &A) -> i64,
        value: K,
        asso: A,
        build: &mut dyn FnMut(i64) -> B,
        dictionary: &Self,
    ) -> (Errors, Option<Allocated<K, A, B>>)
    where
        A: PhysEq,
    {
        let (e, (_, c)) = Self::allocate_uniquely_or_not(
            false, parameters, error, compare, value, asso, build, dictionary,
        );
        (e, c)
    }

    /// `allocate_uniquely`
    #[allow(clippy::too_many_arguments)]
    pub fn allocate_uniquely(
        parameters: &Parameters,
        error: Errors,
        compare: &mut dyn FnMut(&A, &A) -> i64,
        value: K,
        asso: A,
        build: &mut dyn FnMut(i64) -> B,
        dictionary: &Self,
    ) -> (Errors, Option<Allocated<K, A, B>>)
    where
        A: PhysEq,
    {
        let (e, (_, c)) = Self::allocate_uniquely_or_not(
            true, parameters, error, compare, value, asso, build, dictionary,
        );
        (e, c)
    }

    /// `allocate_bool` (the flag: a new entry was made)
    #[allow(clippy::too_many_arguments)]
    pub fn allocate_bool(
        parameters: &Parameters,
        error: Errors,
        compare: &mut dyn FnMut(&A, &A) -> i64,
        value: K,
        asso: A,
        build: &mut dyn FnMut(i64) -> B,
        dictionary: &Self,
    ) -> (Errors, (bool, Option<Allocated<K, A, B>>))
    where
        A: PhysEq,
    {
        Self::allocate_uniquely_or_not(
            false, parameters, error, compare, value, asso, build, dictionary,
        )
    }

    /// `unsafe_allocate parameters error value asso build dictionary`
    pub fn unsafe_allocate(
        parameters: &Parameters,
        error: Errors,
        value: K,
        asso: A,
        build: &mut dyn FnMut(i64) -> B,
        dictionary: &Self,
    ) -> (Errors, Allocated<K, A, B>) {
        let ic = &dictionary.in_construction;
        let fresh = ic.fresh;
        let asso_id = build(fresh);
        let (error, hash_table) = hash::add_or_overwrite(
            parameters,
            error,
            value,
            (asso.clone(), asso_id.clone()),
            fresh,
            &ic.hash_table,
        );
        let d = Dictionary {
            // UB-50: the new entry needs a new stabilization
            is_stabilized: false,
            stabilized: Rc::clone(&dictionary.stabilized),
            in_construction: InConstruction {
                hash_table,
                fresh: fresh + 1,
            },
        };
        (error, (fresh, asso, asso_id, d))
    }

    /// `iter parameters error f dic` (increasing keys of the stabilized
    /// copy)
    #[allow(clippy::type_complexity)]
    pub fn iter(
        parameters: &Parameters,
        error: Errors,
        f: &mut dyn FnMut(&Parameters, Errors, i64, &K, &A, &B) -> Errors,
        dic: &Self,
    ) -> Errors {
        let d = Self::stabilize(dic);
        let mut error = error;
        for (key, x) in d.stabilized.iter().enumerate() {
            if let Some((value, a, b)) = x {
                error = f(parameters, error, key as i64, value, a, b);
            }
        }
        error
    }

    /// `last_entry` (= `fresh - 1`)
    pub fn last_entry(_parameters: &Parameters, error: Errors, dic: &Self) -> (Errors, i64) {
        (error, dic.in_construction.fresh - 1)
    }

    /// `last_entry` without the error log
    pub fn last_entry_value(&self) -> i64 {
        self.in_construction.fresh - 1
    }

    /// `fold f dictionary acc`: `f value (a, b) key acc` in increasing value
    /// order
    pub fn fold<C>(f: &mut dyn FnMut(&K, &(A, B), i64, C) -> C, dictionary: &Self, acc: C) -> C {
        hash::fold(f, &dictionary.in_construction.hash_table, acc)
    }
}
