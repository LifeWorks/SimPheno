//! Port of core/KaSa_rep/more_datastructures/int_storage.ml (`Int_storage`).
//!
//! The OCaml `Storage` signature is the trait [`Storage`]; every OCaml
//! module (or functor) is a marker type implementing it, so
//! `Int_storage.Nearly_inf_Imperatif.set parameters error k v a` is
//! `NearlyInfImperatif::set(&parameters, error, k, v, a)?` (with the trait
//! in scope). The `'a t` of a module is `<M as Storage>::T<A>`.
//!
//! Faithfulness points:
//! * Every operation returns `Result<_, Exn>`: `Err` is an OCaml exception
//!   escaping the call. The module itself raises `Invalid_argument`
//!   exactly where OCaml's array primitives do (see below); callbacks may
//!   raise too (their `Err` propagates, after the side effects of the
//!   earlier steps, as in OCaml).
//! * [`IntStorageImperatif`] is an OCaml record `{array: 'a option array;
//!   size}` whose array is mutated in place by `set`/`free`: values are
//!   shared handles (`Rc<RefCell<..>>`), `clone` aliases the array, and
//!   `set` returns the same handle. `expand_and_copy` (hence a
//!   `NearlyInf` `set` past the end) makes a new array; older handles keep
//!   the old one. Folds read the array slot by slot, so a callback that
//!   mutates the folded storage (`free_all`) sees its own updates.
//! * OCaml array primitives: `Array.make n` raises
//!   `Invalid_argument "Array.make"` when `n < 0` or
//!   `n > Sys.max_array_length` ([`MAX_ARRAY_LENGTH`], 64-bit), `Array.sub`
//!   raises `Invalid_argument "Array.sub"` for a negative length, and
//!   `a.(i)` / `a.(i) <- v` raise `Invalid_argument "index out of bounds"`
//!   outside `0 .. length - 1`. An allocation whose memory cannot be
//!   reserved at all (absurd lengths, beyond the address space) raises
//!   `Out_of_memory` in both; an allocation that is reserved but then
//!   exhausts the machine is not emulated (OCaml is killed or raises,
//!   Rust aborts).
//! * Elements are handed to callbacks and returned by `get` by value
//!   (`A: Clone`; store `Rc`s for big values, as OCaml shares them).
//! * Every `Exception.warn` has the OCaml file/line and the `Exit`
//!   exception, `get` prints `130:k`/`133:k` on the parameter's logger,
//!   and `IntStorageImperatif::set` out of range prints `"k size"` on the
//!   `stdout` channel, as OCaml does.
//! * `fold_with_interruption` stops (returning the accumulator from before
//!   the interrupted call) when the callback raises `Sys.Break`
//!   (`Err(Exn::SysBreak)`); other exceptions propagate. The accumulator is
//!   cloned before each call for that reason (`B: Clone`).
//! * Upstream bugs fixed here (batch b5; the OCaml oracle carries the
//!   same fixes, dev/oracle/known_diffs/UB-41.patch .. UB-44.patch):
//!   `expand_and_copy` copies the keys `0 .. dimension` when it grows
//!   (UB-41; upstream lost the last one), keeps `size + 1` slots when it
//!   shrinks (upstream made an array one short) and logs a negative size
//!   as `create` does (upstream raised `Invalid_argument "Array.sub"`);
//!   `fold2` of `IntStorageImperatif` visits the keys of both storages up
//!   to the larger size (UB-42; `fold2_common` stops at the smaller size,
//!   which is right); `QuickKeyList::free` removes a bound key from the key
//!   list (UB-43); `QuickKeyList::for_all`/`fold_with_interruption` visit
//!   the oldest key first, as `iter`/`fold` (UB-45), and
//!   `fold_with_interruption` threads the error log from step to step
//!   (UB-44).

use kappa_logging::channel::OutChannel;
use kappa_logging::lfprintf;
use kappa_logging::loggers::print_newline;
use kappa_params::exception::warn;
use kappa_params::exception_without_parameter::Errors;
use kappa_params::exn::Exn;
use kappa_params::plist::PList;
use kappa_params::remanent_parameters::{get_logger, get_prefix, update_prefix};
use kappa_params::remanent_parameters_sig::Parameters;
use std::cell::RefCell;
use std::marker::PhantomData;
use std::rc::Rc;

const FILE: &str = "core/KaSa_rep/more_datastructures/int_storage.ml";

/// OCaml `Sys.max_array_length` (64-bit)
pub const MAX_ARRAY_LENGTH: i64 = (1 << 54) - 1;

/// A result whose `Err` is an OCaml exception
pub type R<T> = Result<T, Exn>;

/// `Invalid_argument "index out of bounds"`
pub fn index_out_of_bounds() -> Exn {
    Exn::InvalidArgument("index out of bounds".into())
}

/// `invalid_arg parameters mh __POS__ Exit value`
fn invalid_arg<T>(parameters: &Parameters, error: Errors, line: i64, value: T) -> (Errors, T) {
    warn(parameters, error, (FILE, line), "", Exn::Exit, value)
}

/// `(key, 'a) unary`
pub type UnaryF<'f, K, A> = dyn FnMut(&Parameters, Errors, K) -> R<(Errors, A)> + 'f;
/// `'a unary_no_output` (element printers)
pub type PrintF<'f, A> = dyn FnMut(&Parameters, Errors, A) -> R<Errors> + 'f;
/// `(key, 'a) binary_no_output` (iter callbacks)
pub type IterF<'f, K, A> = dyn FnMut(&Parameters, Errors, K, A) -> R<Errors> + 'f;
/// `(key, 'a, bool) binary` (for_all callbacks)
pub type ForAllF<'f, K, A> = dyn FnMut(&Parameters, Errors, K, A) -> R<(Errors, bool)> + 'f;
/// `(key, 'a, 'b, 'b) ternary` (fold callbacks)
pub type FoldF<'f, K, A, B> = dyn FnMut(&Parameters, Errors, K, A, B) -> R<(Errors, B)> + 'f;
/// fold callbacks of `fold_with_interruption` (`Err(Exn::SysBreak)`
/// interrupts it); the same type as [`FoldF`]
pub type TryFoldF<'f, K, A, B> = FoldF<'f, K, A, B>;
/// `(key, 'a, 'b, 'c, 'c) quaternary` (fold2 callbacks)
pub type Fold2F<'f, K, A, B, C> = dyn FnMut(&Parameters, Errors, K, A, B, C) -> R<(Errors, C)> + 'f;

/// OCaml `module type Storage`
pub trait Storage {
    type Key: Clone + PartialEq;
    type Dimension: Clone;
    /// `'a t`
    type T<A: Clone>: Clone;

    fn create<A: Clone>(
        parameters: &Parameters,
        error: Errors,
        dimension: Self::Dimension,
    ) -> R<(Errors, Self::T<A>)>;
    fn create_biggest_key<A: Clone>(
        parameters: &Parameters,
        error: Errors,
        key: Self::Key,
    ) -> R<(Errors, Self::T<A>)>;
    fn expand_and_copy<A: Clone>(
        parameters: &Parameters,
        error: Errors,
        array: Self::T<A>,
        dimension: Self::Dimension,
    ) -> R<(Errors, Self::T<A>)>;
    fn init<A: Clone>(
        parameters: &Parameters,
        error: Errors,
        dimension: Self::Dimension,
        f: &mut UnaryF<'_, Self::Key, A>,
    ) -> R<(Errors, Self::T<A>)>;
    fn set<A: Clone>(
        parameters: &Parameters,
        error: Errors,
        key: Self::Key,
        value: A,
        array: Self::T<A>,
    ) -> R<(Errors, Self::T<A>)>;
    fn free<A: Clone>(
        parameters: &Parameters,
        error: Errors,
        key: Self::Key,
        array: Self::T<A>,
    ) -> R<(Errors, Self::T<A>)>;
    fn get<A: Clone>(
        parameters: &Parameters,
        error: Errors,
        key: Self::Key,
        array: &Self::T<A>,
    ) -> R<(Errors, Option<A>)>;
    fn unsafe_get<A: Clone>(
        parameters: &Parameters,
        error: Errors,
        key: Self::Key,
        array: &Self::T<A>,
    ) -> R<(Errors, Option<A>)>;
    fn dimension<A: Clone>(
        parameters: &Parameters,
        error: Errors,
        array: &Self::T<A>,
    ) -> R<(Errors, Self::Dimension)>;
    fn print<A: Clone>(
        parameters: &Parameters,
        error: Errors,
        print_elt: &mut PrintF<'_, A>,
        array: &Self::T<A>,
    ) -> R<Errors>;
    /// the key list, head first
    fn key_list<A: Clone>(
        parameters: &Parameters,
        error: Errors,
        array: &Self::T<A>,
    ) -> R<(Errors, Vec<Self::Key>)>;
    fn iter<A: Clone>(
        parameters: &Parameters,
        error: Errors,
        f: &mut IterF<'_, Self::Key, A>,
        array: &Self::T<A>,
    ) -> R<Errors>;
    fn fold_with_interruption<A: Clone, B: Clone>(
        parameters: &Parameters,
        error: Errors,
        f: &mut TryFoldF<'_, Self::Key, A, B>,
        array: &Self::T<A>,
        init: B,
    ) -> R<(Errors, B)>;
    fn fold<A: Clone, B>(
        parameters: &Parameters,
        error: Errors,
        f: &mut FoldF<'_, Self::Key, A, B>,
        array: &Self::T<A>,
        init: B,
    ) -> R<(Errors, B)>;
    #[allow(clippy::too_many_arguments)]
    fn fold2<A: Clone, B: Clone, C>(
        parameters: &Parameters,
        error: Errors,
        f: &mut FoldF<'_, Self::Key, A, C>,
        g: &mut FoldF<'_, Self::Key, B, C>,
        h: &mut Fold2F<'_, Self::Key, A, B, C>,
        a: &Self::T<A>,
        b: &Self::T<B>,
        init: C,
    ) -> R<(Errors, C)>;
    fn fold2_common<A: Clone, B: Clone, C>(
        parameters: &Parameters,
        error: Errors,
        f: &mut Fold2F<'_, Self::Key, A, B, C>,
        a: &Self::T<A>,
        b: &Self::T<B>,
        init: C,
    ) -> R<(Errors, C)>;
    fn for_all<A: Clone>(
        parameters: &Parameters,
        error: Errors,
        f: &mut ForAllF<'_, Self::Key, A>,
        array: &Self::T<A>,
    ) -> R<(Errors, bool)>;
    fn free_all<A: Clone>(
        parameters: &Parameters,
        error: Errors,
        array: Self::T<A>,
    ) -> R<(Errors, Self::T<A>)>;
}

// ---------------------------------------------------------------------------
// Int_storage_imperatif

/// `{ array: 'a option array; size: int }` (the array is shared and mutable)
#[derive(Debug)]
pub struct IntArray<A> {
    array: Rc<RefCell<Vec<Option<A>>>>,
    size: i64,
}

impl<A> Clone for IntArray<A> {
    fn clone(&self) -> Self {
        IntArray {
            array: Rc::clone(&self.array),
            size: self.size,
        }
    }
}

impl<A: Clone> IntArray<A> {
    /// `array.(k)`
    fn slot(&self, k: i64) -> R<Option<A>> {
        let a = self.array.borrow();
        match usize::try_from(k).ok().and_then(|k| a.get(k)) {
            Some(x) => Ok(x.clone()),
            None => Err(index_out_of_bounds()),
        }
    }

    /// `array.(k) <- v`
    fn put(&self, k: i64, v: Option<A>) -> R<()> {
        let mut a = self.array.borrow_mut();
        match usize::try_from(k).ok().and_then(|k| a.get_mut(k)) {
            Some(s) => {
                *s = v;
                Ok(())
            }
            None => Err(index_out_of_bounds()),
        }
    }

    /// `Array.length array` (one more than `size`, except after a
    /// shrinking `expand_and_copy`)
    pub fn length(&self) -> usize {
        self.array.borrow().len()
    }

    /// Same array (physical equality of the OCaml arrays)
    pub fn ptr_eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.array, &other.array) && self.size == other.size
    }
}

/// `Array.make n None`: `Invalid_argument "Array.make"` outside
/// `0 .. Sys.max_array_length`; a length whose memory cannot even be
/// reserved (e.g. `>= 2^48` slots: more than the address space) raises
/// `Out_of_memory`, as OCaml does when its `malloc` fails
fn array_make<A: Clone>(n: i64) -> R<Vec<Option<A>>> {
    if !(0..=MAX_ARRAY_LENGTH).contains(&n) {
        return Err(Exn::InvalidArgument("Array.make".into()));
    }
    let n = n as usize;
    let mut v = Vec::new();
    v.try_reserve_exact(n).map_err(|_| Exn::OutOfMemory)?;
    v.resize(n, None);
    Ok(v)
}

/// `Int_storage.Int_storage_imperatif` (simple array; key = dimension = int)
#[derive(Debug, Clone, Copy, Default)]
pub struct IntStorageImperatif;

impl IntStorageImperatif {
    /// `{ array = Array.make (size + 1) None; size }` (OCaml's 63-bit
    /// `size + 1` only overflows for `max_int`, where it is negative; both
    /// make `Array.make` raise)
    fn make<A: Clone>(size: i64) -> R<IntArray<A>> {
        let n = size.checked_add(1).unwrap_or(-1);
        Ok(IntArray {
            array: Rc::new(RefCell::new(array_make(n)?)),
            size,
        })
    }
}

impl Storage for IntStorageImperatif {
    type Key = i64;
    type Dimension = i64;
    type T<A: Clone> = IntArray<A>;

    fn create<A: Clone>(
        parameters: &Parameters,
        error: Errors,
        size: i64,
    ) -> R<(Errors, IntArray<A>)> {
        if size < 0 {
            let (error, array) = Self::create(parameters, error, 0)?;
            Ok(invalid_arg(parameters, error, 137, array))
        } else {
            Ok((error, Self::make(size)?))
        }
    }

    fn create_biggest_key<A: Clone>(
        parameters: &Parameters,
        error: Errors,
        x: i64,
    ) -> R<(Errors, IntArray<A>)> {
        Self::create(parameters, error, x)
    }

    fn expand_and_copy<A: Clone>(
        parameters: &Parameters,
        error: Errors,
        array: IntArray<A>,
        size: i64,
    ) -> R<(Errors, IntArray<A>)> {
        let (error, dimension) = Self::dimension(parameters, error, &array)?;
        if dimension < size {
            let (error, array2) = Self::create::<A>(parameters, error, size)?;
            {
                // Array.blit array.array 0 array'.array 0 (dimension + 1):
                // the keys 0 .. dimension (UB-41; upstream copied
                // `dimension` slots and lost the last one)
                let src = array.array.borrow();
                let mut dst = array2.array.borrow_mut();
                let n = usize::try_from(dimension.saturating_add(1)).unwrap_or(0);
                if n > src.len() || n > dst.len() {
                    return Err(Exn::InvalidArgument("Array.blit".into()));
                }
                dst[..n].clone_from_slice(&src[..n]);
            }
            Ok((error, array2))
        } else if size < 0 {
            // UB-41: a negative size is logged as `create` does (upstream
            // raised `Invalid_argument "Array.sub"`)
            Self::create(parameters, error, size)
        } else {
            // Array.sub array.array 0 (size + 1): the keys 0 .. size
            // (UB-41; upstream made an array one slot short)
            let src = array.array.borrow();
            let n = match usize::try_from(size.saturating_add(1)) {
                Ok(n) if n <= src.len() => n,
                _ => return Err(Exn::InvalidArgument("Array.sub".into())),
            };
            let v: Vec<Option<A>> = src[..n].to_vec();
            Ok((
                error,
                IntArray {
                    array: Rc::new(RefCell::new(v)),
                    size,
                },
            ))
        }
    }

    fn set<A: Clone>(
        parameters: &Parameters,
        error: Errors,
        key: i64,
        value: A,
        array: IntArray<A>,
    ) -> R<(Errors, IntArray<A>)> {
        if key > array.size || key < 0 {
            OutChannel::stdout().output_string(format!("{} {}", key, array.size));
            Ok(invalid_arg(parameters, error, 155, array))
        } else {
            array.put(key, Some(value))?;
            Ok((error, array))
        }
    }

    fn init<A: Clone>(
        parameters: &Parameters,
        error: Errors,
        size: i64,
        f: &mut UnaryF<'_, i64, A>,
    ) -> R<(Errors, IntArray<A>)> {
        if size < 0 {
            let (error, array) = Self::create(parameters, error, 0)?;
            Ok(invalid_arg(parameters, error, 164, array))
        } else {
            let (mut error, mut array) = Self::create(parameters, error, size)?;
            let mut k = 0;
            while k <= size {
                let (e, value) = f(parameters, error, k)?;
                let (e, a) = Self::set(parameters, e, k, value, array)?;
                error = e;
                array = a;
                k += 1;
            }
            Ok((error, array))
        }
    }

    fn get<A: Clone>(
        parameters: &Parameters,
        error: Errors,
        key: i64,
        array: &IntArray<A>,
    ) -> R<(Errors, Option<A>)> {
        if key > array.size || key < 0 {
            lfprintf!(get_logger(parameters), "130:%i\n", key);
            Ok(invalid_arg(parameters, error, 186, None))
        } else {
            match array.slot(key)? {
                None => {
                    lfprintf!(get_logger(parameters), "133:%i\n", key);
                    Ok(invalid_arg(parameters, error, 195, None))
                }
                a => Ok((error, a)),
            }
        }
    }

    fn free<A: Clone>(
        parameters: &Parameters,
        error: Errors,
        key: i64,
        array: IntArray<A>,
    ) -> R<(Errors, IntArray<A>)> {
        if key > array.size || key < 0 {
            let (error, _) = invalid_arg(parameters, error, 201, ());
            Ok((error, array))
        } else if array.slot(key)?.is_none() {
            let (error, _) = invalid_arg(parameters, error, 206, ());
            Ok((error, array))
        } else {
            array.put(key, None)?;
            Ok((error, array))
        }
    }

    fn unsafe_get<A: Clone>(
        _parameters: &Parameters,
        error: Errors,
        key: i64,
        array: &IntArray<A>,
    ) -> R<(Errors, Option<A>)> {
        if key > array.size || key < 0 {
            Ok((error, None))
        } else {
            Ok((error, array.slot(key)?))
        }
    }

    fn dimension<A: Clone>(
        _parameters: &Parameters,
        error: Errors,
        array: &IntArray<A>,
    ) -> R<(Errors, i64)> {
        Ok((error, array.size))
    }

    fn print<A: Clone>(
        parameters: &Parameters,
        error: Errors,
        print_elt: &mut PrintF<'_, A>,
        array: &IntArray<A>,
    ) -> R<Errors> {
        let mut error = error;
        let mut i = 0;
        while i <= array.size {
            if let Some(elt) = array.slot(i)? {
                let logger = get_logger(parameters);
                lfprintf!(logger, "%s%d:", get_prefix(parameters), i);
                print_newline(logger);
                let parameters = update_prefix(parameters, &format!("{i}:"));
                error = print_elt(&parameters, error, elt)?;
            }
            i += 1;
        }
        Ok(error)
    }

    fn key_list<A: Clone>(
        _parameters: &Parameters,
        error: Errors,
        t: &IntArray<A>,
    ) -> R<(Errors, Vec<i64>)> {
        // OCaml reads from `size` down to 0
        let mut sol = Vec::new();
        let mut k = t.size;
        while k >= 0 {
            if t.slot(k)?.is_some() {
                sol.push(k);
            }
            k -= 1;
        }
        sol.reverse();
        Ok((error, sol))
    }

    fn iter<A: Clone>(
        parameters: &Parameters,
        error: Errors,
        f: &mut IterF<'_, i64, A>,
        t: &IntArray<A>,
    ) -> R<Errors> {
        let mut error = error;
        let mut k = 0;
        while k <= t.size {
            if let Some(x) = t.slot(k)? {
                error = f(parameters, error, k, x)?;
            }
            k += 1;
        }
        Ok(error)
    }

    fn fold<A: Clone, B>(
        parameters: &Parameters,
        error: Errors,
        f: &mut FoldF<'_, i64, A, B>,
        t: &IntArray<A>,
        init: B,
    ) -> R<(Errors, B)> {
        let mut remanent = (error, init);
        let mut k = 0;
        while k <= t.size {
            if let Some(x) = t.slot(k)? {
                let (error, sol) = remanent;
                remanent = f(parameters, error, k, x, sol)?;
            }
            k += 1;
        }
        Ok(remanent)
    }

    fn for_all<A: Clone>(
        parameters: &Parameters,
        error: Errors,
        f: &mut ForAllF<'_, i64, A>,
        t: &IntArray<A>,
    ) -> R<(Errors, bool)> {
        let mut error = error;
        let mut k = 0;
        while k <= t.size {
            if let Some(x) = t.slot(k)? {
                let (e, b) = f(parameters, error, k, x)?;
                if !b {
                    return Ok((e, false));
                }
                error = e;
            }
            k += 1;
        }
        Ok((error, true))
    }

    fn fold_with_interruption<A: Clone, B: Clone>(
        parameters: &Parameters,
        error: Errors,
        f: &mut TryFoldF<'_, i64, A, B>,
        t: &IntArray<A>,
        init: B,
    ) -> R<(Errors, B)> {
        let mut remanent = (error, init);
        let mut k = 0;
        while k <= t.size {
            if let Some(x) = t.slot(k)? {
                let (error, sol) = remanent.clone();
                match f(parameters, error, k, x, sol) {
                    Ok(a) => remanent = a,
                    Err(Exn::SysBreak) => return Ok(remanent),
                    Err(e) => return Err(e),
                }
            }
            k += 1;
        }
        Ok(remanent)
    }

    fn fold2_common<A: Clone, B: Clone, C>(
        parameters: &Parameters,
        error: Errors,
        f: &mut Fold2F<'_, i64, A, B, C>,
        t1: &IntArray<A>,
        t2: &IntArray<B>,
        init: C,
    ) -> R<(Errors, C)> {
        let size = t1.size.min(t2.size);
        let mut remanent = (error, init);
        let mut k = 0;
        while k <= size {
            // OCaml evaluates the pair right to left
            let x2 = t2.slot(k)?;
            let x1 = t1.slot(k)?;
            if let (Some(x1), Some(x2)) = (x1, x2) {
                let (error, sol) = remanent;
                remanent = f(parameters, error, k, x1, x2, sol)?;
            }
            k += 1;
        }
        Ok(remanent)
    }

    fn fold2<A: Clone, B: Clone, C>(
        parameters: &Parameters,
        error: Errors,
        f: &mut FoldF<'_, i64, A, C>,
        g: &mut FoldF<'_, i64, B, C>,
        h: &mut Fold2F<'_, i64, A, B, C>,
        t1: &IntArray<A>,
        t2: &IntArray<B>,
        init: C,
    ) -> R<(Errors, C)> {
        // UB-42: up to the larger size (upstream stopped at the smaller
        // one and skipped the keys of the larger storage beyond it);
        // `fold2_common` is right to stop at the smaller size
        let size = t1.size.max(t2.size);
        let mut remanent = (error, init);
        let mut k = 0;
        while k <= size {
            let (error, sol) = remanent;
            let x2 = if k > t2.size { None } else { t2.slot(k)? };
            let x1 = if k > t1.size { None } else { t1.slot(k)? };
            remanent = match (x1, x2) {
                (Some(x1), None) => f(parameters, error, k, x1, sol)?,
                (None, Some(x2)) => g(parameters, error, k, x2, sol)?,
                (Some(x1), Some(x2)) => h(parameters, error, k, x1, x2, sol)?,
                (None, None) => (error, sol),
            };
            k += 1;
        }
        Ok(remanent)
    }

    fn free_all<A: Clone>(
        parameters: &Parameters,
        error: Errors,
        t: IntArray<A>,
    ) -> R<(Errors, IntArray<A>)> {
        let t2 = t.clone();
        Self::fold(
            parameters,
            error,
            &mut |p, e, a, _, t| Self::free(p, e, a, t),
            &t2,
            t,
        )
    }
}

// ---------------------------------------------------------------------------
// Nearly_infinite_arrays

/// `Int_storage.Nearly_infinite_arrays (Basic)`: expandable arrays
#[derive(Debug, Clone, Copy, Default)]
pub struct NearlyInfiniteArrays<B>(PhantomData<B>);

impl<Bs: Storage<Key = i64, Dimension = i64>> NearlyInfiniteArrays<Bs> {
    /// `expand`; the flag says that OCaml's `array == array'` holds (only
    /// when the array is already of the maximal size)
    fn expand<A: Clone>(
        parameters: &Parameters,
        error: Errors,
        array: Bs::T<A>,
    ) -> R<(Errors, Bs::T<A>, bool)> {
        let (error, old_dimension) = Bs::dimension(parameters, error, &array)?;
        if old_dimension == MAX_ARRAY_LENGTH {
            let (error, array) = invalid_arg(parameters, error, 379, array);
            Ok((error, array, true))
        } else {
            // `2 * old_dimension` does not overflow (|old_dimension| <=
            // Sys.max_array_length)
            let (error, array) = Bs::expand_and_copy(
                parameters,
                error,
                array,
                1i64.max(MAX_ARRAY_LENGTH.min(old_dimension.saturating_mul(2))),
            )?;
            Ok((error, array, false))
        }
    }
}

impl<Bs: Storage<Key = i64, Dimension = i64>> Storage for NearlyInfiniteArrays<Bs> {
    type Key = i64;
    type Dimension = i64;
    type T<A: Clone> = Bs::T<A>;

    fn create<A: Clone>(parameters: &Parameters, error: Errors, d: i64) -> R<(Errors, Bs::T<A>)> {
        Bs::create(parameters, error, d)
    }
    fn create_biggest_key<A: Clone>(
        parameters: &Parameters,
        error: Errors,
        k: i64,
    ) -> R<(Errors, Bs::T<A>)> {
        Bs::create_biggest_key(parameters, error, k)
    }
    fn expand_and_copy<A: Clone>(
        parameters: &Parameters,
        error: Errors,
        a: Bs::T<A>,
        d: i64,
    ) -> R<(Errors, Bs::T<A>)> {
        Bs::expand_and_copy(parameters, error, a, d)
    }
    fn init<A: Clone>(
        parameters: &Parameters,
        error: Errors,
        d: i64,
        f: &mut UnaryF<'_, i64, A>,
    ) -> R<(Errors, Bs::T<A>)> {
        Bs::init(parameters, error, d, f)
    }
    fn set<A: Clone>(
        parameters: &Parameters,
        error: Errors,
        key: i64,
        value: A,
        array: Bs::T<A>,
    ) -> R<(Errors, Bs::T<A>)> {
        let mut error = error;
        let mut array = array;
        loop {
            let (e, dimension) = Bs::dimension(parameters, error, &array)?;
            if key >= dimension {
                let (e, array2, same) = Self::expand(parameters, e, array)?;
                if same {
                    return Ok(invalid_arg(parameters, e, 395, array2));
                }
                error = e;
                array = array2;
            } else {
                return Bs::set(parameters, e, key, value, array);
            }
        }
    }
    fn free<A: Clone>(
        parameters: &Parameters,
        error: Errors,
        k: i64,
        a: Bs::T<A>,
    ) -> R<(Errors, Bs::T<A>)> {
        Bs::free(parameters, error, k, a)
    }
    fn get<A: Clone>(
        parameters: &Parameters,
        error: Errors,
        k: i64,
        a: &Bs::T<A>,
    ) -> R<(Errors, Option<A>)> {
        Bs::get(parameters, error, k, a)
    }
    fn unsafe_get<A: Clone>(
        parameters: &Parameters,
        error: Errors,
        k: i64,
        a: &Bs::T<A>,
    ) -> R<(Errors, Option<A>)> {
        Bs::unsafe_get(parameters, error, k, a)
    }
    fn dimension<A: Clone>(
        parameters: &Parameters,
        error: Errors,
        a: &Bs::T<A>,
    ) -> R<(Errors, i64)> {
        Bs::dimension(parameters, error, a)
    }
    fn print<A: Clone>(
        parameters: &Parameters,
        error: Errors,
        f: &mut PrintF<'_, A>,
        a: &Bs::T<A>,
    ) -> R<Errors> {
        Bs::print(parameters, error, f, a)
    }
    fn key_list<A: Clone>(
        parameters: &Parameters,
        error: Errors,
        a: &Bs::T<A>,
    ) -> R<(Errors, Vec<i64>)> {
        Bs::key_list(parameters, error, a)
    }
    fn iter<A: Clone>(
        parameters: &Parameters,
        error: Errors,
        f: &mut IterF<'_, i64, A>,
        a: &Bs::T<A>,
    ) -> R<Errors> {
        Bs::iter(parameters, error, f, a)
    }
    fn fold_with_interruption<A: Clone, B: Clone>(
        parameters: &Parameters,
        error: Errors,
        f: &mut TryFoldF<'_, i64, A, B>,
        a: &Bs::T<A>,
        init: B,
    ) -> R<(Errors, B)> {
        Bs::fold_with_interruption(parameters, error, f, a, init)
    }
    fn fold<A: Clone, B>(
        parameters: &Parameters,
        error: Errors,
        f: &mut FoldF<'_, i64, A, B>,
        a: &Bs::T<A>,
        init: B,
    ) -> R<(Errors, B)> {
        Bs::fold(parameters, error, f, a, init)
    }
    fn fold2<A: Clone, B: Clone, C>(
        parameters: &Parameters,
        error: Errors,
        f: &mut FoldF<'_, i64, A, C>,
        g: &mut FoldF<'_, i64, B, C>,
        h: &mut Fold2F<'_, i64, A, B, C>,
        a: &Bs::T<A>,
        b: &Bs::T<B>,
        init: C,
    ) -> R<(Errors, C)> {
        Bs::fold2(parameters, error, f, g, h, a, b, init)
    }
    fn fold2_common<A: Clone, B: Clone, C>(
        parameters: &Parameters,
        error: Errors,
        f: &mut Fold2F<'_, i64, A, B, C>,
        a: &Bs::T<A>,
        b: &Bs::T<B>,
        init: C,
    ) -> R<(Errors, C)> {
        Bs::fold2_common(parameters, error, f, a, b, init)
    }
    fn for_all<A: Clone>(
        parameters: &Parameters,
        error: Errors,
        f: &mut ForAllF<'_, i64, A>,
        a: &Bs::T<A>,
    ) -> R<(Errors, bool)> {
        Bs::for_all(parameters, error, f, a)
    }
    fn free_all<A: Clone>(
        parameters: &Parameters,
        error: Errors,
        a: Bs::T<A>,
    ) -> R<(Errors, Bs::T<A>)> {
        Bs::free_all(parameters, error, a)
    }
}

// ---------------------------------------------------------------------------
// Extend

/// `{ matrix: 'a Underlying.t Extension.t; dimension: dimension }`
#[derive(Debug, Clone)]
pub struct Matrix<M, D> {
    pub matrix: M,
    pub dimension: D,
}

/// `Int_storage.Extend (Extension) (Underlying)`: cartesian product
#[derive(Debug, Clone, Copy, Default)]
pub struct Extend<E, U>(PhantomData<(E, U)>);

impl<E: Storage, U: Storage> Storage for Extend<E, U> {
    type Key = (E::Key, U::Key);
    type Dimension = (E::Dimension, U::Dimension);
    type T<A: Clone> = Matrix<E::T<U::T<A>>, (E::Dimension, U::Dimension)>;

    fn create<A: Clone>(
        parameters: &Parameters,
        error: Errors,
        dimension: Self::Dimension,
    ) -> R<(Errors, Self::T<A>)> {
        let (error, matrix) = E::create(parameters, error, dimension.0.clone())?;
        Ok((error, Matrix { matrix, dimension }))
    }

    fn create_biggest_key<A: Clone>(
        parameters: &Parameters,
        error: Errors,
        key: Self::Key,
    ) -> R<(Errors, Self::T<A>)> {
        let (error, matrix) = E::create_biggest_key::<U::T<A>>(parameters, error, key.0)?;
        let (error, matrix2) = U::create_biggest_key::<A>(parameters, error, key.1)?;
        let (error, dimension) = E::dimension(parameters, error, &matrix)?;
        let (error, dimension2) = U::dimension(parameters, error, &matrix2)?;
        Ok((
            error,
            Matrix {
                matrix,
                dimension: (dimension, dimension2),
            },
        ))
    }

    fn key_list<A: Clone>(
        parameters: &Parameters,
        error: Errors,
        t: &Self::T<A>,
    ) -> R<(Errors, Vec<Self::Key>)> {
        let (mut error, ext_list) = E::key_list(parameters, error, &t.matrix)?;
        // the OCaml list is built by consing; `rev_out` is it reversed
        let mut rev_out: Vec<Self::Key> = Vec::new();
        for key in ext_list.into_iter().rev() {
            let (e, t2) = E::get(parameters, error, key.clone(), &t.matrix)?;
            match t2 {
                None => {
                    let (e, ()) = invalid_arg(parameters, e, 447, ());
                    error = e;
                }
                Some(t2) => {
                    let (e, l2) = U::key_list(parameters, e, &t2)?;
                    for key2 in l2.into_iter().rev() {
                        rev_out.push((key.clone(), key2));
                    }
                    error = e;
                }
            }
        }
        rev_out.reverse();
        Ok((error, rev_out))
    }

    fn expand_and_copy<A: Clone>(
        parameters: &Parameters,
        error: Errors,
        array: Self::T<A>,
        _dimension: Self::Dimension,
    ) -> R<(Errors, Self::T<A>)> {
        Ok(invalid_arg(parameters, error, 457, array))
    }

    fn init<A: Clone>(
        parameters: &Parameters,
        error: Errors,
        dim: Self::Dimension,
        f: &mut UnaryF<'_, Self::Key, A>,
    ) -> R<(Errors, Self::T<A>)> {
        let d2 = dim.1.clone();
        let (error, array) = E::init(parameters, error, dim.0.clone(), &mut |p, e, i| {
            U::init(p, e, d2.clone(), &mut |p2, e2, j| f(p2, e2, (i.clone(), j)))
        })?;
        Ok((
            error,
            Matrix {
                matrix: array,
                dimension: dim,
            },
        ))
    }

    fn set<A: Clone>(
        parameters: &Parameters,
        error: Errors,
        (i, j): Self::Key,
        value: A,
        array: Self::T<A>,
    ) -> R<(Errors, Self::T<A>)> {
        let (error, old_underlying) = E::unsafe_get(parameters, error, i.clone(), &array.matrix)?;
        let (error, old_underlying) = match old_underlying {
            Some(o) => (error, o),
            None => U::create(parameters, error, array.dimension.1.clone())?,
        };
        let (error, new_underlying) = U::set(parameters, error, j, value, old_underlying)?;
        let (error, new_matrix) = E::set(parameters, error, i, new_underlying, array.matrix)?;
        Ok((
            error,
            Matrix {
                matrix: new_matrix,
                dimension: array.dimension,
            },
        ))
    }

    fn get<A: Clone>(
        parameters: &Parameters,
        error: Errors,
        (i, j): Self::Key,
        array: &Self::T<A>,
    ) -> R<(Errors, Option<A>)> {
        let (error, underlying) = E::get(parameters, error, i, &array.matrix)?;
        match underlying {
            Some(u) => U::get(parameters, error, j, &u),
            None => Ok(invalid_arg(parameters, error, 488, None)),
        }
    }

    fn unsafe_get<A: Clone>(
        parameters: &Parameters,
        error: Errors,
        (i, j): Self::Key,
        array: &Self::T<A>,
    ) -> R<(Errors, Option<A>)> {
        let (error, underlying) = E::unsafe_get(parameters, error, i, &array.matrix)?;
        match underlying {
            Some(u) => U::unsafe_get(parameters, error, j, &u),
            None => Ok((error, None)),
        }
    }

    fn free<A: Clone>(
        parameters: &Parameters,
        error: Errors,
        (i, j): Self::Key,
        array: Self::T<A>,
    ) -> R<(Errors, Self::T<A>)> {
        let (error, old_underlying) = E::unsafe_get(parameters, error, i.clone(), &array.matrix)?;
        match old_underlying {
            None => {
                let (error, _) = invalid_arg(parameters, error, 505, ());
                Ok((error, array))
            }
            Some(o) => {
                let (error, new_underlying) = U::free(parameters, error, j, o)?;
                let (error, new_matrix) =
                    E::set(parameters, error, i, new_underlying, array.matrix)?;
                Ok((
                    error,
                    Matrix {
                        matrix: new_matrix,
                        dimension: array.dimension,
                    },
                ))
            }
        }
    }

    fn dimension<A: Clone>(
        _parameters: &Parameters,
        error: Errors,
        a: &Self::T<A>,
    ) -> R<(Errors, Self::Dimension)> {
        Ok((error, a.dimension.clone()))
    }

    fn print<A: Clone>(
        parameters: &Parameters,
        error: Errors,
        print_of: &mut PrintF<'_, A>,
        a: &Self::T<A>,
    ) -> R<Errors> {
        E::print(
            parameters,
            error,
            &mut |p, e, u: U::T<A>| U::print(p, e, &mut *print_of, &u),
            &a.matrix,
        )
    }

    fn iter<A: Clone>(
        parameters: &Parameters,
        error: Errors,
        f: &mut IterF<'_, Self::Key, A>,
        a: &Self::T<A>,
    ) -> R<Errors> {
        E::iter(
            parameters,
            error,
            &mut |p, e, k, u: U::T<A>| {
                U::iter(
                    p,
                    e,
                    &mut |p2, e2, k2, a2| f(p2, e2, (k.clone(), k2), a2),
                    &u,
                )
            },
            &a.matrix,
        )
    }

    fn for_all<A: Clone>(
        parameters: &Parameters,
        error: Errors,
        f: &mut ForAllF<'_, Self::Key, A>,
        a: &Self::T<A>,
    ) -> R<(Errors, bool)> {
        E::for_all(
            parameters,
            error,
            &mut |p, e, k, u: U::T<A>| {
                U::for_all(
                    p,
                    e,
                    &mut |p2, e2, k2, a2| f(p2, e2, (k.clone(), k2), a2),
                    &u,
                )
            },
            &a.matrix,
        )
    }

    fn fold<A: Clone, B>(
        parameters: &Parameters,
        error: Errors,
        f: &mut FoldF<'_, Self::Key, A, B>,
        a: &Self::T<A>,
        b: B,
    ) -> R<(Errors, B)> {
        E::fold(
            parameters,
            error,
            &mut |p, e, k, u: U::T<A>, b| {
                U::fold(
                    p,
                    e,
                    &mut |p2, e2, k2, a2, b2| f(p2, e2, (k.clone(), k2), a2, b2),
                    &u,
                    b,
                )
            },
            &a.matrix,
            b,
        )
    }

    fn fold_with_interruption<A: Clone, B: Clone>(
        parameters: &Parameters,
        error: Errors,
        f: &mut TryFoldF<'_, Self::Key, A, B>,
        a: &Self::T<A>,
        b: B,
    ) -> R<(Errors, B)> {
        E::fold_with_interruption(
            parameters,
            error,
            &mut |p, e, k, u: U::T<A>, b| {
                U::fold_with_interruption(
                    p,
                    e,
                    &mut |p2, e2, k2, a2, b2| f(p2, e2, (k.clone(), k2), a2, b2),
                    &u,
                    b,
                )
            },
            &a.matrix,
            b,
        )
    }

    fn fold2_common<A: Clone, B: Clone, C>(
        parameters: &Parameters,
        error: Errors,
        f: &mut Fold2F<'_, Self::Key, A, B, C>,
        a: &Self::T<A>,
        b: &Self::T<B>,
        c: C,
    ) -> R<(Errors, C)> {
        Self::fold(
            parameters,
            error,
            &mut |p, e, k: Self::Key, x, c| {
                let (e, got) = Self::unsafe_get(p, e, k.clone(), b)?;
                match got {
                    None => Ok((e, c)),
                    Some(y) => f(p, e, k, x, y, c),
                }
            },
            a,
            c,
        )
    }

    fn fold2<A: Clone, B: Clone, C>(
        parameters: &Parameters,
        error: Errors,
        f: &mut FoldF<'_, Self::Key, A, C>,
        g: &mut FoldF<'_, Self::Key, B, C>,
        h: &mut Fold2F<'_, Self::Key, A, B, C>,
        a: &Self::T<A>,
        b: &Self::T<B>,
        c: C,
    ) -> R<(Errors, C)> {
        let (error, c) = Self::fold(
            parameters,
            error,
            &mut |p, e, k: Self::Key, x, c| {
                let (e, got) = Self::unsafe_get(p, e, k.clone(), b)?;
                match got {
                    None => f(p, e, k, x, c),
                    Some(y) => h(p, e, k, x, y, c),
                }
            },
            a,
            c,
        )?;
        Self::fold(
            parameters,
            error,
            &mut |p, e, k: Self::Key, y, c| {
                let (e, got) = Self::unsafe_get::<A>(p, e, k.clone(), a)?;
                match got {
                    None => g(p, e, k, y, c),
                    Some(_) => Ok((e, c)),
                }
            },
            b,
            c,
        )
    }

    fn free_all<A: Clone>(
        parameters: &Parameters,
        error: Errors,
        t: Self::T<A>,
    ) -> R<(Errors, Self::T<A>)> {
        let t2 = t.clone();
        Self::fold(
            parameters,
            error,
            &mut |p, e, a, _, t| Self::free(p, e, a, t),
            &t2,
            t,
        )
    }
}

// ---------------------------------------------------------------------------
// Quick_key_list

/// `{ basic: 'a Basic.t; keys: key list }`
#[derive(Debug)]
pub struct Quick<T, K> {
    pub basic: T,
    pub keys: PList<K>,
}

impl<T: Clone, K> Clone for Quick<T, K> {
    fn clone(&self) -> Self {
        Quick {
            basic: self.basic.clone(),
            keys: self.keys.clone(),
        }
    }
}

/// `Int_storage.Quick_key_list (Basic)`: also records the list of keys
#[derive(Debug, Clone, Copy, Default)]
pub struct QuickKeyList<B>(PhantomData<B>);

impl<Bs: Storage> Storage for QuickKeyList<Bs> {
    type Key = Bs::Key;
    type Dimension = Bs::Dimension;
    type T<A: Clone> = Quick<Bs::T<A>, Bs::Key>;

    fn create<A: Clone>(
        parameters: &Parameters,
        error: Errors,
        i: Self::Dimension,
    ) -> R<(Errors, Self::T<A>)> {
        let (error, basic) = Bs::create(parameters, error, i)?;
        Ok((
            error,
            Quick {
                basic,
                keys: PList::new(),
            },
        ))
    }

    fn create_biggest_key<A: Clone>(
        parameters: &Parameters,
        error: Errors,
        key: Self::Key,
    ) -> R<(Errors, Self::T<A>)> {
        let (error, basic) = Bs::create_biggest_key(parameters, error, key)?;
        Ok((
            error,
            Quick {
                basic,
                keys: PList::new(),
            },
        ))
    }

    fn key_list<A: Clone>(
        _parameters: &Parameters,
        error: Errors,
        t: &Self::T<A>,
    ) -> R<(Errors, Vec<Self::Key>)> {
        Ok((error, t.keys.to_vec()))
    }

    fn expand_and_copy<A: Clone>(
        parameters: &Parameters,
        error: Errors,
        array: Self::T<A>,
        j: Self::Dimension,
    ) -> R<(Errors, Self::T<A>)> {
        let (error, basic) = Bs::expand_and_copy(parameters, error, array.basic, j)?;
        Ok((
            error,
            Quick {
                basic,
                keys: array.keys,
            },
        ))
    }

    fn init<A: Clone>(
        parameters: &Parameters,
        error: Errors,
        n: Self::Dimension,
        f: &mut UnaryF<'_, Self::Key, A>,
    ) -> R<(Errors, Self::T<A>)> {
        let (error, basic) = Bs::init(parameters, error, n, f)?;
        let (error, keys) = Bs::fold(
            parameters,
            error,
            &mut |_, e, k, _, list: PList<Bs::Key>| Ok((e, list.cons(k))),
            &basic,
            PList::new(),
        )?;
        Ok((error, Quick { basic, keys }))
    }

    fn set<A: Clone>(
        parameters: &Parameters,
        error: Errors,
        key: Self::Key,
        value: A,
        array: Self::T<A>,
    ) -> R<(Errors, Self::T<A>)> {
        let (error, old) = Bs::unsafe_get(parameters, error, key.clone(), &array.basic)?;
        let keys = match old {
            Some(_) => array.keys,
            None => array.keys.cons(key.clone()),
        };
        let (error, basic) = Bs::set(parameters, error, key, value, array.basic)?;
        Ok((error, Quick { basic, keys }))
    }

    fn free<A: Clone>(
        parameters: &Parameters,
        error: Errors,
        key: Self::Key,
        array: Self::T<A>,
    ) -> R<(Errors, Self::T<A>)> {
        // UB-43: a bound key leaves the key list too (upstream kept it:
        // later folds logged errors for it, and setting it again listed
        // it twice)
        let (error, old) = Bs::unsafe_get(parameters, error, key.clone(), &array.basic)?;
        let (error, basic) = Bs::free(parameters, error, key.clone(), array.basic)?;
        let keys = match old {
            Some(_) => PList::of_slice(&array.keys.iter().filter(|k| **k != key).cloned().collect::<Vec<_>>()),
            None => array.keys,
        };
        Ok((error, Quick { basic, keys }))
    }

    fn get<A: Clone>(
        parameters: &Parameters,
        error: Errors,
        key: Self::Key,
        array: &Self::T<A>,
    ) -> R<(Errors, Option<A>)> {
        Bs::get(parameters, error, key, &array.basic)
    }

    fn unsafe_get<A: Clone>(
        parameters: &Parameters,
        error: Errors,
        key: Self::Key,
        array: &Self::T<A>,
    ) -> R<(Errors, Option<A>)> {
        Bs::unsafe_get(parameters, error, key, &array.basic)
    }

    fn dimension<A: Clone>(
        parameters: &Parameters,
        error: Errors,
        a: &Self::T<A>,
    ) -> R<(Errors, Self::Dimension)> {
        Bs::dimension(parameters, error, &a.basic)
    }

    fn print<A: Clone>(
        parameters: &Parameters,
        error: Errors,
        f: &mut PrintF<'_, A>,
        a: &Self::T<A>,
    ) -> R<Errors> {
        Bs::print(parameters, error, f, &a.basic)
    }

    fn iter<A: Clone>(
        parameters: &Parameters,
        error: Errors,
        f: &mut IterF<'_, Self::Key, A>,
        a: &Self::T<A>,
    ) -> R<Errors> {
        let (mut error, list) = Self::key_list(parameters, error, a)?;
        for k in list.into_iter().rev() {
            let (e, im) = Self::get(parameters, error, k.clone(), a)?;
            error = match im {
                None => invalid_arg(parameters, e, 677, ()).0,
                Some(im) => f(parameters, e, k, im)?,
            };
        }
        Ok(error)
    }

    fn fold<A: Clone, B>(
        parameters: &Parameters,
        error: Errors,
        f: &mut FoldF<'_, Self::Key, A, B>,
        a: &Self::T<A>,
        b: B,
    ) -> R<(Errors, B)> {
        let (error, list) = Self::key_list(parameters, error, a)?;
        let mut acc = (error, b);
        for k in list.into_iter().rev() {
            let (error, b) = acc;
            let (e, im) = Self::get(parameters, error, k.clone(), a)?;
            acc = match im {
                None => invalid_arg(parameters, e, 688, b),
                Some(im) => f(parameters, e, k, im, b)?,
            };
        }
        Ok(acc)
    }

    fn for_all<A: Clone>(
        parameters: &Parameters,
        error: Errors,
        f: &mut ForAllF<'_, Self::Key, A>,
        a: &Self::T<A>,
    ) -> R<(Errors, bool)> {
        let (mut error, list) = Self::key_list(parameters, error, a)?;
        // UB-45: oldest key first, as `iter`/`fold` (upstream: newest first)
        for h in list.into_iter().rev() {
            match Self::get(parameters, error, h.clone(), a)? {
                (e, None) => {
                    let (e, ()) = warn(parameters, e, (FILE, 700), "", Exn::Exit, ());
                    error = e;
                }
                (e, Some(data)) => {
                    let (e, b) = f(parameters, e, h, data)?;
                    if !b {
                        return Ok((e, false));
                    }
                    error = e;
                }
            }
        }
        Ok((error, true))
    }

    fn free_all<A: Clone>(
        parameters: &Parameters,
        error: Errors,
        t: Self::T<A>,
    ) -> R<(Errors, Self::T<A>)> {
        let t2 = t.clone();
        let (error, t) = Self::fold(
            parameters,
            error,
            &mut |p, e, a, _, t| Self::free(p, e, a, t),
            &t2,
            t,
        )?;
        Ok((
            error,
            Quick {
                basic: t.basic,
                keys: PList::new(),
            },
        ))
    }

    fn fold_with_interruption<A: Clone, B: Clone>(
        parameters: &Parameters,
        error: Errors,
        f: &mut TryFoldF<'_, Self::Key, A, B>,
        a: &Self::T<A>,
        b: B,
    ) -> R<(Errors, B)> {
        let (error, list) = Self::key_list(parameters, error, a)?;
        let mut output = (error, b);
        // UB-45: oldest key first, as `iter`/`fold` (upstream: newest
        // first); UB-44: each step starts from the error log of the
        // previous one (upstream restarted from the log given to the
        // fold); the `try .. with Sys.Break` covers the `get` too
        for head in list.into_iter().rev() {
            let b = output.1.clone();
            let r = match Self::get(parameters, output.0.clone(), head.clone(), a) {
                Ok((e, None)) => Ok(invalid_arg(parameters, e, 730, b)),
                Ok((e, Some(im))) => f(parameters, e, head, im, b),
                Err(x) => Err(x),
            };
            match r {
                Ok(o) => output = o,
                Err(Exn::SysBreak) => return Ok(output),
                Err(e) => return Err(e),
            }
        }
        Ok(output)
    }

    fn fold2_common<A: Clone, B: Clone, C>(
        parameters: &Parameters,
        error: Errors,
        f: &mut Fold2F<'_, Self::Key, A, B, C>,
        a: &Self::T<A>,
        b: &Self::T<B>,
        c: C,
    ) -> R<(Errors, C)> {
        Self::fold(
            parameters,
            error,
            &mut |p, e, k: Self::Key, x, c| {
                let (e, got) = Self::unsafe_get(p, e, k.clone(), b)?;
                match got {
                    None => Ok((e, c)),
                    Some(y) => f(p, e, k, x, y, c),
                }
            },
            a,
            c,
        )
    }

    fn fold2<A: Clone, B: Clone, C>(
        parameters: &Parameters,
        error: Errors,
        f: &mut FoldF<'_, Self::Key, A, C>,
        g: &mut FoldF<'_, Self::Key, B, C>,
        h: &mut Fold2F<'_, Self::Key, A, B, C>,
        a: &Self::T<A>,
        b: &Self::T<B>,
        c: C,
    ) -> R<(Errors, C)> {
        let (error, c) = Self::fold(
            parameters,
            error,
            &mut |p, e, k: Self::Key, x, c| {
                let (e, got) = Self::unsafe_get(p, e, k.clone(), b)?;
                match got {
                    None => f(p, e, k, x, c),
                    Some(y) => h(p, e, k, x, y, c),
                }
            },
            a,
            c,
        )?;
        Self::fold(
            parameters,
            error,
            &mut |p, e, k: Self::Key, y, c| {
                let (e, got) = Self::unsafe_get::<A>(p, e, k.clone(), a)?;
                match got {
                    None => g(p, e, k, y, c),
                    Some(_) => Ok((e, c)),
                }
            },
            b,
            c,
        )
    }
}

/// `Int_storage.Nearly_inf_Imperatif` (expandable 1-dim array)
pub type NearlyInfImperatif = NearlyInfiniteArrays<IntStorageImperatif>;
/// `Int_storage.Quick_Nearly_inf_Imperatif` (expandable, sparse fold/iter)
pub type QuickNearlyInfImperatif = QuickKeyList<NearlyInfImperatif>;
/// `Int_storage.Int_Int_storage_Imperatif_Imperatif`
pub type IntIntStorageImperatifImperatif = Extend<IntStorageImperatif, IntStorageImperatif>;
/// `Int_storage.Nearly_Inf_Int_Int_storage_Imperatif_Imperatif`
pub type NearlyInfIntIntStorageImperatifImperatif =
    Extend<QuickNearlyInfImperatif, QuickNearlyInfImperatif>;
/// `Int_storage.Nearly_Inf_Int_Int_Int_storage_Imperatif_Imperatif_Imperatif`
pub type NearlyInfIntIntIntStorageImperatifImperatifImperatif =
    Extend<QuickNearlyInfImperatif, Extend<QuickNearlyInfImperatif, QuickNearlyInfImperatif>>;
