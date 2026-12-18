//! Port of numerical_domains/intertab.ml (`Tabinter`): a table of
//! intervals per variable, with the variables in a working list (their
//! order is the print / iteration order). The OCaml record holds mutable
//! tables, so a value is a shared handle (`Rc<RefCell>`): every alias sees
//! the updates, as in OCaml.
//!
//! `read` of an absent variable sets it to `[0, 0]` (and records it), as in
//! OCaml. Not ported (unreachable from KaSa): `inter`, `somme`, `pushbool`.

use crate::fraction::{ffinf, ffneg, FFraction};
use crate::intervalles::{cap_inter, get_wide_max, iiplus, string_of_intervalle, union as iunion, Intervalle, ZERO_I};
use crate::occu1::{print_trans, Trans};
use crate::stbl::STbl;
use crate::working_list_imperative::WorkingList;
use kappa_logging::loggers::{fprintf, print_newline};
use kappa_params::exception_without_parameter::Errors;
use kappa_params::remanent_parameters::{get_empty_hashtbl_size, get_logger};
use kappa_params::remanent_parameters_sig::Parameters;
use ocaml_compat::format::Arg;
use std::cell::RefCell;
use std::rc::Rc;

#[derive(Debug, Clone)]
pub struct TabInner {
    i: STbl<Trans, Intervalle>,
    k: WorkingList<Trans>,
}

/// `Tabinter.intervalle_tab`
#[derive(Debug, Clone)]
pub struct Tab(pub Rc<RefCell<TabInner>>);

const ONE_ONE: Intervalle = Intervalle { inf: FFraction::Frac(frac_c(1, 1)), sup: FFraction::Frac(frac_c(1, 1)) };

const fn frac_c(num: i64, den: i64) -> crate::fraction::Fraction {
    crate::fraction::Fraction { num, den }
}

impl Tab {
    pub fn make(n: i64) -> Tab {
        Tab(Rc::new(RefCell::new(TabInner { i: STbl::create(), k: WorkingList::make(n) })))
    }

    pub fn ptr_eq(&self, o: &Tab) -> bool {
        Rc::ptr_eq(&self.0, &o.0)
    }

    pub fn set(&self, lambda: Trans, v: Intervalle) {
        let mut t = self.0.borrow_mut();
        t.k.push(lambda);
        t.i.remove(&lambda);
        t.i.add(lambda, v);
    }

    pub fn read(&self, lambda: Trans) -> Intervalle {
        let found = self.0.borrow().i.find(&lambda).copied();
        match found {
            Some(v) => v,
            None => {
                self.set(lambda, ZERO_I);
                ZERO_I
            }
        }
    }

    pub fn copy(&self, parameters: &Parameters, error: Errors) -> (Errors, Tab) {
        let j = Tab::make(get_empty_hashtbl_size(parameters));
        for x in self.clef() {
            let v = self.read(x);
            j.set(x, v);
        }
        (error, j)
    }

    pub fn affiche(&self, parameters: &Parameters, mut error: Errors) -> Errors {
        let log = get_logger(parameters);
        for x in self.clef() {
            if x != Trans::AffineCst {
                print_newline(log);
                print_trans(parameters, &x);
                let v = self.read(x);
                let (e, s) = string_of_intervalle(parameters, error, &v);
                error = e;
                fprintf(log, ": %s", &mut [Arg::s(&s)]);
            }
        }
        print_newline(log);
        error
    }

    pub fn clef(&self) -> Vec<Trans> {
        self.0.borrow().k.list()
    }

    /// `wide_place t1 t2` (t1 = self, updated in place)
    pub fn wide_place(&self, parameters: &Parameters, error: Errors, t2: &Tab) -> (Errors, Vec<Trans>) {
        let t1 = self;
        let mut l = WorkingList::make(get_empty_hashtbl_size(parameters));
        let wide_max = FFraction::Frac(get_wide_max());
        let mut traite = |p: Trans| {
            let mut changed = false;
            let sup = if ffinf(t1.read(p).sup, t2.read(p).sup) {
                if ffinf(wide_max, t1.read(p).sup) {
                    if t1.read(p).sup == FFraction::Infinity {
                        FFraction::Infinity
                    } else {
                        changed = true;
                        FFraction::Infinity
                    }
                } else {
                    changed = true;
                    t2.read(p).sup
                }
            } else {
                t1.read(p).sup
            };
            let inf = if ffinf(t2.read(p).inf, t1.read(p).inf) {
                if ffinf(t1.read(p).inf, ffneg(wide_max)) {
                    if t1.read(p).inf == FFraction::Minfinity {
                        FFraction::Minfinity
                    } else {
                        changed = true;
                        FFraction::Minfinity
                    }
                } else {
                    changed = true;
                    t2.read(p).inf
                }
            } else {
                t1.read(p).inf
            };
            if changed {
                l.push(p);
                t1.set(p, Intervalle { inf, sup });
            }
        };
        for p in t2.clef() {
            traite(p);
        }
        for p in t1.clef() {
            traite(p);
        }
        (error, l.list())
    }

    /// `union_place t1 t2` (t1 = self, updated in place)
    pub fn union_place(&self, parameters: &Parameters, error: Errors, t2: &Tab) -> (Errors, Vec<Trans>) {
        let t1 = self;
        let mut l = WorkingList::make(get_empty_hashtbl_size(parameters));
        let mut traite = |p: Trans| {
            let mut changed = false;
            let sup = if ffinf(t1.read(p).sup, t2.read(p).sup) {
                changed = true;
                t2.read(p).sup
            } else {
                t1.read(p).sup
            };
            let inf = if ffinf(t2.read(p).inf, t1.read(p).inf) {
                changed = true;
                t2.read(p).inf
            } else {
                t1.read(p).inf
            };
            if changed {
                l.push(p);
                t1.set(p, Intervalle { inf, sup });
            }
        };
        for p in t2.clef() {
            traite(p);
        }
        for p in t1.clef() {
            traite(p);
        }
        (error, l.list())
    }

    pub fn union(&self, parameters: &Parameters, error: Errors, t2: &Tab) -> (Errors, Tab) {
        let t1 = self;
        let mut l = WorkingList::make(get_empty_hashtbl_size(parameters));
        for x in t1.clef() {
            l.push(x);
        }
        for x in t2.clef() {
            l.push(x);
        }
        let rep = Tab::make(get_empty_hashtbl_size(parameters));
        for x in l.list() {
            let b = t2.read(x);
            let a = t1.read(x);
            rep.set(x, iunion(a, b));
        }
        (error, rep)
    }

    pub fn inter(&self, parameters: &Parameters, error: Errors, t2: &Tab) -> (Errors, Tab) {
        let t1 = self;
        let mut l = WorkingList::make(get_empty_hashtbl_size(parameters));
        for x in t1.clef() {
            l.push(x);
        }
        for x in t2.clef() {
            l.push(x);
        }
        let rep = Tab::make(get_empty_hashtbl_size(parameters));
        for x in l.list() {
            let b = t2.read(x);
            let a = t1.read(x);
            rep.set(x, cap_inter(a, b));
        }
        (error, rep)
    }

    /// `merge t1 t2`: t1 updated with the intervals of t2
    pub fn merge(&self, _parameters: &Parameters, error: Errors, t2: &Tab) -> (Errors, Tab) {
        for x in t2.clef() {
            let v = t2.read(x);
            self.set(x, v);
        }
        (error, self.clone())
    }

    pub fn int_of_var_list(parameters: &Parameters, error: Errors, l: &[Trans]) -> (Errors, Tab) {
        let i = Tab::make(get_empty_hashtbl_size(parameters));
        for x in l {
            i.set(*x, ONE_ONE);
        }
        (error, i)
    }

    pub fn push(&self, x: Trans, k: crate::fraction::Fraction) -> Tab {
        let v = iiplus(self.read(x), k, ONE_ONE);
        self.set(x, v);
        self.clone()
    }

    pub fn equal(&self, i2: &Tab) -> bool {
        let mut keys = self.clef();
        keys.extend(i2.clef());
        keys.into_iter().all(|x| {
            let b = i2.read(x);
            let a = self.read(x);
            a == b
        })
    }

    pub fn abstract_away(&self, _parameters: &Parameters, error: Errors, keys: &[Trans]) -> (Errors, Tab) {
        for key in keys {
            self.set(*key, Intervalle { inf: FFraction::Minfinity, sup: FFraction::Infinity });
        }
        (error, self.clone())
    }
}

