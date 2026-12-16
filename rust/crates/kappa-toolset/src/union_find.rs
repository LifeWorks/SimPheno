//! Port of core/KaSa_rep/more_datastructures/union_find.ml
//! (`Union_find.Make (Storage)`): union-find with path compression over an
//! `Int_storage` module mapping each key to its parent.

use crate::int_storage::{IterF, Storage, R};
use kappa_params::exception_without_parameter::Errors;
use kappa_params::remanent_parameters_sig::Parameters;
use std::marker::PhantomData;

/// `Union_find.Make (S)`; `t = key S.t`
#[derive(Debug, Clone, Copy, Default)]
pub struct UnionFind<S>(PhantomData<S>);

impl<S: Storage> UnionFind<S>
where
    S::Key: PartialEq,
{
    /// `create parameters error n`: every key is its own parent
    pub fn create(
        parameters: &Parameters,
        error: Errors,
        n: S::Dimension,
    ) -> R<(Errors, S::T<S::Key>)> {
        S::init(parameters, error, n, &mut |_, e, x| Ok((e, x)))
    }

    /// `findSet`: the root of `e`, compressing the path
    fn find_set(
        parameter: &Parameters,
        error: Errors,
        e: S::Key,
        t: S::T<S::Key>,
    ) -> R<(Errors, (S::T<S::Key>, S::Key))> {
        let mut error = error;
        let mut e = e;
        // the OCaml list `l` (head = last pushed)
        let mut l: Vec<S::Key> = Vec::new();
        loop {
            let (err, parent) = S::unsafe_get(parameter, error, e.clone(), &t)?;
            match parent {
                None => return Ok((err, (t, e))),
                Some(p) if p != e => {
                    l.push(e);
                    e = p;
                    error = err;
                }
                Some(p) => {
                    let mut error = err;
                    let mut t = t;
                    for i in l.into_iter().rev() {
                        let (e2, t2) = S::set(parameter, error, i, p.clone(), t)?;
                        error = e2;
                        t = t2;
                    }
                    return Ok((error, (t, p)));
                }
            }
        }
    }

    /// `get_representent parameters error e t`
    pub fn get_representent(
        parameters: &Parameters,
        error: Errors,
        e: S::Key,
        t: S::T<S::Key>,
    ) -> R<(Errors, S::T<S::Key>, S::Key)> {
        let (error, (union, elt)) = Self::find_set(parameters, error, e, t)?;
        Ok((error, union, elt))
    }

    fn union(
        parameter: &Parameters,
        error: Errors,
        x: S::Key,
        y: S::Key,
        t: S::T<S::Key>,
    ) -> R<(Errors, S::T<S::Key>)> {
        let (error, (t, root_x)) = Self::find_set(parameter, error, x, t)?;
        let (error, (t, root_y)) = Self::find_set(parameter, error, y, t)?;
        S::set(parameter, error, root_x, root_y, t)
    }

    /// `union_list parameter error a list`: merges the classes of all the
    /// elements of `list` (each with the first one)
    pub fn union_list(
        parameter: &Parameters,
        error: Errors,
        a: S::T<S::Key>,
        list: &[S::Key],
    ) -> R<(Errors, S::T<S::Key>)> {
        match list.split_first() {
            None => Ok((error, a)),
            Some((t, q)) => {
                let mut error = error;
                let mut a = a;
                for t2 in q {
                    let (e, a2) = Self::union(parameter, error, t.clone(), t2.clone(), a)?;
                    error = e;
                    a = a2;
                }
                Ok((error, a))
            }
        }
    }

    /// `iteri` (= `S.iter`)
    pub fn iteri(
        parameters: &Parameters,
        error: Errors,
        f: &mut IterF<'_, S::Key, S::Key>,
        t: &S::T<S::Key>,
    ) -> R<Errors> {
        S::iter(parameters, error, f, t)
    }
}
