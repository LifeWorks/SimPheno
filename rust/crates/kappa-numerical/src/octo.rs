//! Port of numerical_domains/octo.ml: the octagon counters domain
//! (difference-bound matrix on `+x` / `-x`, with bounds doubled).
//!
//! The OCaml record holds mutable tables: a value is a shared handle and
//! `guard`, `union`, `widen`, `union_incr`, `plonge`, `push`,
//! `abstract_away` update their first argument in place, as in OCaml.
//! `affiche` prints on the logger (UB-118: upstream used stdout).

use crate::counters_domain_type::ComparisonOp;
use crate::fraction::{frac, FFraction, Fraction};
use crate::integer::{div2, min, minl, p as ip, plus, Unbounded};
use crate::mat_inter::MatInter;
use crate::occu1::{print_trans, Trans};
use crate::stbl::STbl;
use crate::working_list_imperative::WorkingList;
use kappa_logging::loggers::{fprintf, print_newline};
use ocaml_compat::format::Arg;
use kappa_params::exception_without_parameter::Errors;
use kappa_params::remanent_parameters::{get_empty_hashtbl_size, get_logger};
use kappa_params::remanent_parameters_sig::Parameters;
use ocaml_compat::int63;
use std::cell::RefCell;
use std::rc::Rc;
use Unbounded::{Bounded, Infinity};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VarSymb {
    Plus(Trans),
    Moins(Trans),
}

use VarSymb::{Moins, Plus};

fn var_of(x: VarSymb) -> Trans {
    match x {
        Plus(t) | Moins(t) => t,
    }
}

#[derive(Debug, Clone)]
pub struct OctoInner {
    key: WorkingList<(VarSymb, VarSymb)>,
    map: STbl<(VarSymb, VarSymb), Unbounded>,
    var: WorkingList<Trans>,
}

/// `Octo.prod`
#[derive(Debug, Clone)]
pub struct OctoProd(pub Rc<RefCell<OctoInner>>);

impl OctoInner {
    fn create(n: i64) -> OctoInner {
        OctoInner { key: WorkingList::make(n), map: STbl::create(), var: WorkingList::make(n) }
    }

    fn add_var(&mut self, x: VarSymb) {
        let t = var_of(x);
        if self.var.member(&t) {
            return;
        }
        self.var.push(t);
        let l = self.var.list();
        for z in l {
            let v = div2(self.get_cons(Plus(z), Moins(z)));
            self.set_cons(Plus(z), Plus(t), v);
            let v = div2(self.get_cons(Moins(z), Plus(z)));
            self.set_cons(Moins(z), Plus(t), v);
            let v = div2(self.get_cons(Moins(z), Plus(z)));
            self.set_cons(Plus(t), Plus(z), v);
            let v = div2(self.get_cons(Plus(z), Moins(z)));
            self.set_cons(Plus(t), Moins(z), v);
            let v = div2(self.get_cons(Plus(z), Moins(z)));
            self.set_cons(Plus(z), Moins(t), v);
            let v = div2(self.get_cons(Moins(z), Plus(z)));
            self.set_cons(Moins(z), Moins(t), v);
            let v = div2(self.get_cons(Moins(z), Plus(z)));
            self.set_cons(Moins(t), Plus(z), v);
            let v = div2(self.get_cons(Plus(z), Moins(z)));
            self.set_cons(Moins(t), Moins(z), v);
        }
        self.var.push(t);
    }

    fn get_cons(&self, i: VarSymb, j: VarSymb) -> Unbounded {
        self.map.find(&(i, j)).copied().unwrap_or(Bounded(0))
    }

    fn new_cons(&mut self, i: VarSymb, j: VarSymb, k: Unbounded) {
        self.key.push((i, j));
        self.add_var(i);
        self.add_var(j);
        match self.map.find(&(i, j)).copied() {
            Some(a) => {
                self.map.remove(&(i, j));
                self.map.add((i, j), min(a, k));
            }
            None => self.map.add((i, j), k),
        }
    }

    fn set_cons(&mut self, i: VarSymb, j: VarSymb, k: Unbounded) {
        self.key.push((i, j));
        self.add_var(i);
        self.add_var(j);
        if self.map.mem(&(i, j)) {
            self.map.remove(&(i, j));
        }
        self.map.add((i, j), k)
    }

    fn interval_of_pro(&self, x: Trans) -> (Unbounded, Unbounded) {
        let sup = div2(self.get_cons(Plus(x), Moins(x)));
        let inf = minus(div2(self.get_cons(Moins(x), Plus(x))));
        (inf, sup)
    }

    fn push(&mut self, x: Trans, f: Fraction) {
        self.add_var(Plus(x));
        let k = f.num;
        for y in self.var.list() {
            for s in [true, false] {
                let y = if s { Plus(y) } else { Moins(y) };
                let v = plus(self.get_cons(Plus(x), y), Bounded(k));
                self.set_cons(Plus(x), y, v);
                let v = plus(self.get_cons(y, Moins(x)), Bounded(k));
                self.set_cons(y, Moins(x), v);
                let v = plus(self.get_cons(Moins(x), y), Bounded(int63::neg(k)));
                self.set_cons(Moins(x), y, v);
                let v = plus(self.get_cons(y, Plus(x)), Bounded(int63::neg(k)));
                self.set_cons(y, Plus(x), v);
            }
        }
    }

    /// `solve_all`: `true` when the octagon is not empty
    fn solve_all(&mut self) -> bool {
        let signe = |s: bool, x: Trans| if s { Plus(x) } else { Moins(x) };
        for x in self.var.list() {
            self.new_cons(Plus(x), Plus(x), Bounded(0));
            self.new_cons(Moins(x), Moins(x), Bounded(0));
        }
        for i in self.var.list() {
            for x0 in self.var.list() {
                for xsigne in [true, false] {
                    for y0 in self.var.list() {
                        for ysigne in [true, false] {
                            let x = signe(xsigne, x0);
                            let y = signe(ysigne, y0);
                            let g = |a: VarSymb, b: VarSymb| self.get_cons(a, b);
                            let v = minl(&[
                                g(x, y),
                                plus(g(x, Moins(i)), g(Moins(i), y)),
                                plus(g(x, Plus(i)), g(Plus(i), y)),
                                plus(g(x, Plus(i)), plus(g(Plus(i), Moins(i)), g(Moins(i), y))),
                                plus(g(x, Moins(i)), plus(g(Moins(i), Plus(i)), g(Plus(i), y))),
                            ]);
                            self.set_cons(x, y, v);
                        }
                    }
                }
            }
            for x in self.var.list() {
                for y in self.var.list() {
                    let v = min(
                        self.get_cons(Moins(x), Moins(y)),
                        div2(plus(self.get_cons(Moins(x), Plus(x)), self.get_cons(Plus(y), Moins(y)))),
                    );
                    self.set_cons(Moins(x), Moins(y), v);
                    let v = min(
                        self.get_cons(Plus(x), Moins(y)),
                        div2(plus(self.get_cons(Plus(x), Moins(x)), self.get_cons(Plus(y), Moins(y)))),
                    );
                    self.set_cons(Plus(x), Moins(y), v);
                    let v = min(
                        self.get_cons(Plus(x), Plus(y)),
                        div2(plus(self.get_cons(Plus(x), Moins(x)), self.get_cons(Moins(y), Plus(y)))),
                    );
                    self.set_cons(Plus(x), Plus(y), v);
                    let v = min(
                        self.get_cons(Moins(x), Plus(y)),
                        div2(plus(self.get_cons(Moins(x), Plus(x)), self.get_cons(Moins(y), Plus(y)))),
                    );
                    self.set_cons(Moins(x), Plus(y), v);
                }
            }
        }
        !self.var.list().into_iter().any(|x| {
            [Plus(x), Moins(x)].into_iter().any(|v| match self.get_cons(v, v) {
                Infinity => false,
                Bounded(a) => a < 0,
            })
        })
    }
}

fn minus(x: Unbounded) -> Unbounded {
    match x {
        Bounded(x) => Bounded(int63::neg(x)),
        Infinity => Infinity,
    }
}

fn print(parameters: &Parameters, x: Unbounded) -> String {
    match x {
        Bounded(x) => x.to_string(),
        Infinity => kappa_params::remanent_parameters::get_symbols(parameters).plus_infinity.to_string(),
    }
}

/// `merge p q` (the internal one: share the variables)
fn merge_vars(p: &OctoProd, q: &OctoProd) {
    let a = p.0.borrow().var.list();
    let b = q.0.borrow().var.list();
    for x in b {
        p.0.borrow_mut().add_var(Plus(x));
    }
    for x in a {
        q.0.borrow_mut().add_var(Plus(x));
    }
}

/// the keys of `n` then of `m`, without duplicates, in the order of
/// `Working_list_imperative.list`
fn keys_nm(parameters: &Parameters, m: &OctoProd, n: &OctoProd) -> Vec<(VarSymb, VarSymb)> {
    let mut a = WorkingList::make(get_empty_hashtbl_size(parameters));
    let mut l = n.0.borrow().key.list();
    l.extend(m.0.borrow().key.list());
    for x in l {
        a.push(x);
    }
    a.list()
}

/// `Octo.Octo`
pub struct Octo;

impl MatInter for Octo {
    type Prod = OctoProd;
    const ADDZERO: bool = false;

    fn list_var(_parameters: &Parameters, p: &OctoProd) -> Vec<Trans> {
        p.0.borrow().var.list()
    }

    fn solve_inf(parameters: &Parameters, error: Errors, prod: &OctoProd, _l: &[Trans]) -> (Errors, Option<OctoProd>) {
        Self::solve_all(parameters, error, prod)
    }

    fn create(_parameters: &Parameters, n: i64) -> OctoProd {
        OctoProd(Rc::new(RefCell::new(OctoInner::create(n))))
    }

    fn plonge(_parameters: &Parameters, error: Errors, m: &OctoProd, l: &[Trans]) -> (Errors, OctoProd) {
        for x in l {
            m.0.borrow_mut().add_var(Plus(*x));
        }
        (error, m.clone())
    }

    fn copy(parameters: &Parameters, error: Errors, m: &OctoProd) -> (Errors, OctoProd) {
        let rep = Self::create(parameters, get_empty_hashtbl_size(parameters));
        let keys = m.0.borrow().key.list();
        for (i, j) in keys {
            let v = m.0.borrow().get_cons(i, j);
            rep.0.borrow_mut().set_cons(i, j, v);
        }
        (error, rep)
    }

    fn guard(
        parameters: &Parameters,
        error: Errors,
        prod: &OctoProd,
        l: &[(Trans, ComparisonOp, i64)],
    ) -> (Errors, Option<OctoProd>) {
        {
            let mut m = prod.0.borrow_mut();
            for (x, cmp, i) in l {
                let (x, i) = (*x, *i);
                match cmp {
                    ComparisonOp::Gteq => m.set_cons(Moins(x), Plus(x), Bounded(int63::mul(-2, i))),
                    ComparisonOp::Gt => m.set_cons(Moins(x), Plus(x), Bounded(int63::mul(-2, int63::add(i, 1)))),
                    ComparisonOp::Lteq => m.set_cons(Plus(x), Moins(x), Bounded(int63::mul(2, i))),
                    ComparisonOp::Lt => m.set_cons(Plus(x), Moins(x), Bounded(int63::mul(2, int63::sub(i, 1)))),
                    ComparisonOp::Eq => {
                        m.set_cons(Plus(x), Moins(x), Bounded(int63::mul(2, i)));
                        m.set_cons(Moins(x), Plus(x), Bounded(int63::mul(-2, i)));
                    }
                }
            }
        }
        Self::solve_all(parameters, error, prod)
    }

    fn solve_all(_parameters: &Parameters, error: Errors, prod: &OctoProd) -> (Errors, Option<OctoProd>) {
        let ok = prod.0.borrow_mut().solve_all();
        (error, if ok { Some(prod.clone()) } else { None })
    }

    fn compt_of_var_list(parameters: &Parameters, error: Errors, l: &[Trans]) -> (Errors, OctoProd) {
        let tmp = Self::create(parameters, get_empty_hashtbl_size(parameters));
        let mut error = error;
        for x in l {
            tmp.0.borrow_mut().add_var(Plus(*x));
            let (e, _) = Self::push(parameters, error, &tmp, *x, frac(1, 1));
            error = e;
        }
        (error, tmp)
    }

    /// on the logger, one variable per line, as `Intertab.affiche` (UB-118:
    /// upstream printed on stdout, between `<HR>` and `<BR>`)
    fn affiche_mat(parameters: &Parameters, error: Errors, prod: &OctoProd) -> Errors {
        let log = get_logger(parameters);
        let vars = prod.0.borrow().var.list();
        let mut error = error;
        for x in vars {
            let (e, s) = Self::string_of_pro(parameters, error, prod, x);
            error = e;
            print_newline(log);
            print_trans(parameters, &x);
            fprintf(log, ": %s", &mut [Arg::s(&s)]);
        }
        print_newline(log);
        error
    }

    /// `Octo.merge` = `intersection`
    fn merge(parameters: &Parameters, error: Errors, m: &OctoProd, n: &OctoProd) -> (Errors, Option<OctoProd>) {
        let r = Self::create(parameters, get_empty_hashtbl_size(parameters));
        {
            let mut rr = r.0.borrow_mut();
            for (i, j) in m.0.borrow().key.list() {
                let v = m.0.borrow().get_cons(i, j);
                rr.set_cons(i, j, v);
            }
            for (i, j) in n.0.borrow().key.list() {
                let v = n.0.borrow().get_cons(i, j);
                rr.set_cons(i, j, v);
            }
            let set8 = |rr: &mut OctoInner, i: Trans, j: Trans| {
                rr.set_cons(Plus(i), Moins(j), Infinity);
                rr.set_cons(Moins(i), Plus(j), Infinity);
                rr.set_cons(Plus(i), Plus(j), Infinity);
                rr.set_cons(Moins(i), Moins(j), Infinity);
                rr.set_cons(Plus(j), Moins(i), Infinity);
                rr.set_cons(Moins(j), Plus(i), Infinity);
                rr.set_cons(Plus(j), Plus(i), Infinity);
                rr.set_cons(Moins(j), Moins(i), Infinity);
            };
            for i in m.0.borrow().var.list() {
                for j in n.0.borrow().var.list() {
                    set8(&mut rr, i, j);
                }
            }
            for i in n.0.borrow().var.list() {
                for j in m.0.borrow().var.list() {
                    set8(&mut rr, i, j);
                }
            }
        }
        Self::solve_all(parameters, error, &r)
    }

    fn is_vide(prod: &OctoProd, x: Trans) -> bool {
        !ip(prod.0.borrow().get_cons(Plus(x), Moins(x)), Bounded(0))
    }

    fn string_of_pro(parameters: &Parameters, error: Errors, m: &OctoProd, x: Trans) -> (Errors, String) {
        let (inf, sup) = m.0.borrow().interval_of_pro(x);
        (error, format!("[|{};{}|]", print(parameters, inf), print(parameters, sup)))
    }

    fn interval_of_pro(
        _parameters: &Parameters,
        error: Errors,
        pro: &OctoProd,
        x: Trans,
    ) -> (Errors, Option<(FFraction, FFraction)>) {
        let (inf, sup) = pro.0.borrow().interval_of_pro(x);
        let inf = match inf {
            Infinity => FFraction::Minfinity,
            Bounded(x) => FFraction::Frac(frac(x, 1)),
        };
        let sup = match sup {
            Infinity => FFraction::Infinity,
            Bounded(x) => FFraction::Frac(frac(x, 1)),
        };
        (error, Some((inf, sup)))
    }

    fn is_infinite(m: &OctoProd, x: Trans) -> bool {
        m.0.borrow().get_cons(Plus(x), Moins(x)) == Infinity
    }

    fn union(parameters: &Parameters, error: Errors, m: &OctoProd, n: &OctoProd) -> (Errors, OctoProd) {
        merge_vars(m, n);
        for (i, j) in keys_nm(parameters, m, n) {
            let b = n.0.borrow().get_cons(i, j);
            let a = m.0.borrow().get_cons(i, j);
            if ip(b, a) {
                m.0.borrow_mut().set_cons(i, j, b);
            }
        }
        let (error, _) = Self::solve_all(parameters, error, m);
        (error, m.clone())
    }

    fn widen(parameters: &Parameters, error: Errors, m: &OctoProd, n: &OctoProd) -> (Errors, (OctoProd, bool)) {
        merge_vars(m, n);
        let mut changed = false;
        for (i, j) in keys_nm(parameters, m, n) {
            let b = n.0.borrow().get_cons(i, j);
            let a = m.0.borrow().get_cons(i, j);
            if ip(b, a) {
                changed = true;
                if ip(Bounded(1), a) {
                    m.0.borrow_mut().set_cons(i, j, b);
                } else {
                    m.0.borrow_mut().set_cons(i, j, Infinity);
                }
            }
        }
        (error, (m.clone(), changed))
    }

    fn union_incr(parameters: &Parameters, error: Errors, m: &OctoProd, n: &OctoProd) -> (Errors, (OctoProd, bool)) {
        merge_vars(m, n);
        let mut changed = false;
        for (i, j) in keys_nm(parameters, m, n) {
            let b = n.0.borrow().get_cons(i, j);
            let a = m.0.borrow().get_cons(i, j);
            if ip(b, a) {
                changed = true;
                m.0.borrow_mut().set_cons(i, j, b);
            }
        }
        let (error, _) = Self::solve_all(parameters, error, m);
        (error, (m.clone(), changed))
    }

    fn push(_parameters: &Parameters, error: Errors, m: &OctoProd, x: Trans, f: Fraction) -> (Errors, OctoProd) {
        m.0.borrow_mut().push(x, f);
        (error, m.clone())
    }

    fn abstract_away(_parameters: &Parameters, error: Errors, prod: &OctoProd, xs: &[Trans]) -> (Errors, OctoProd) {
        {
            let mut m = prod.0.borrow_mut();
            let a = m.var.list();
            for x in xs {
                for var in &a {
                    for c1 in [Plus(*x), Moins(*x)] {
                        for c2 in [Plus(*var), Moins(*var)] {
                            m.set_cons(c1, c2, Infinity);
                            m.set_cons(c2, c1, Infinity);
                        }
                    }
                }
            }
        }
        (error, prod.clone())
    }
}
