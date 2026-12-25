//! Port of numerical_domains/matrices.ml (`Matrice`): systems of affine
//! equalities in row echelon form, one line per equality, the variables
//! of a line kept in decreasing `Occu1.po` order (`Affine_cst` first).
//!
//! The OCaml record holds mutable tables and references, so a matrix is a
//! shared handle. The line tables are never iterated, only `find` / `add`
//! / `remove`d (with `add` shadowing), see [`STbl`]. `Not_found` and
//! `Failure "compteur_pivot_*"` are raised where OCaml raises them, after
//! the same partial updates.
//!
//! Not ported (unreachable from KaSa): `new_point`, `decomp_affine`,
//! `recomp_affine`, `somme_affine`, `insert_0`, `pushbool`, `equal`,
//! `affiche_cons`.

use crate::fraction::{fdiv, ffois, fplus, frac, Fraction};
use crate::occu1::{p, po, print_trans, Trans};
use crate::stbl::STbl;
use crate::tools_aff::{filtre, insert_sort, merge as lmerge, sub_list, vide};
use crate::working_list_imperative::WorkingList;
use kappa_logging::loggers::{fprintf, print_newline};
use kappa_params::exception::raise;
use kappa_params::exn::Exn;
use kappa_params::remanent_parameters::{get_empty_hashtbl_size, get_logger};
use kappa_params::remanent_parameters_sig::Parameters;
use ocaml_compat::format::Arg;
use ocaml_compat::int63;
use std::cell::RefCell;
use std::rc::Rc;

pub type LineTbl = STbl<Trans, Fraction>;

/// `Matrice.line`
pub type Line = (Vec<Trans>, LineTbl);

const ONE: Fraction = Fraction { num: 1, den: 1 };

#[derive(Debug, Clone)]
pub struct MatInner {
    entry: STbl<i64, Vec<Trans>>,
    content: STbl<i64, LineTbl>,
    all_entry: WorkingList<Trans>,
    nligne: i64,
    sorted_entry: Vec<Trans>,
}

/// `Matrice.matrice`
#[derive(Debug, Clone)]
pub struct Matrice(pub Rc<RefCell<MatInner>>);

fn not_found() -> ! {
    raise(Exn::NotFound)
}

pub fn print_frac(parameters: &Parameters, f: Fraction) {
    let log = get_logger(parameters);
    if f.den == 1 {
        fprintf(log, "%i", &mut [Arg::I(f.num)]);
    } else {
        fprintf(log, "(%i/%i)", &mut [Arg::I(f.num), Arg::I(f.den)]);
    }
}

impl MatInner {
    pub fn make(parameters: &Parameters) -> MatInner {
        MatInner {
            entry: STbl::create(),
            content: STbl::create(),
            nligne: 0,
            all_entry: WorkingList::make(get_empty_hashtbl_size(parameters)),
            sorted_entry: Vec::new(),
        }
    }

    pub fn is_key(&self, i: &Trans) -> bool {
        self.all_entry.member(i)
    }

    pub fn get_all_key(&self) -> Vec<Trans> {
        self.sorted_entry.clone()
    }

    pub fn n_ligne(&self) -> i64 {
        self.nligne
    }

    pub fn all_entry_list(&self) -> Vec<Trans> {
        self.all_entry.list()
    }

    pub fn add_entry(&mut self, j: Trans) {
        if !self.is_key(&j) {
            self.all_entry.push(j);
            self.sorted_entry = insert_sort(po, &self.sorted_entry, &j);
        }
    }

    pub fn new_empty_ligne(&mut self) {
        self.nligne += 1;
        self.entry.add(self.nligne, Vec::new());
        self.content.add(self.nligne, STbl::create());
    }

    pub fn new_copy_ligne(&mut self, ent: Vec<Trans>, cont: &LineTbl) {
        self.nligne += 1;
        let n = self.nligne;
        let mut tmp = STbl::create();
        for x in &ent {
            if let Some(v) = cont.find(x) {
                tmp.add(*x, *v);
                self.add_entry(*x);
            }
        }
        self.entry.add(n, ent);
        self.content.add(n, tmp);
    }

    pub fn read_val(&self, i: i64, j: &Trans) -> Fraction {
        self.content.find(&i).and_then(|c| c.find(j)).copied().unwrap_or(frac(0, 1))
    }

    fn find_entry(&self, i: i64) -> Vec<Trans> {
        match self.entry.find(&i) {
            Some(l) => l.clone(),
            None => not_found(),
        }
    }

    pub fn affiche(&self, parameters: &Parameters) {
        let log = get_logger(parameters);
        fprintf(log, "Variables:", &mut []);
        for i in self.get_all_key() {
            print_trans(parameters, &i);
            fprintf(log, ", ", &mut []);
        }
        print_newline(log);
        for i in 1..=self.nligne {
            fprintf(log, "---", &mut []);
            print_newline(log);
            let mut b = false;
            for x in self.find_entry(i) {
                if b {
                    fprintf(log, " + ", &mut []);
                }
                let f = self.read_val(i, &x);
                if f.num == 1 && f.den == 1 && x != Trans::AffineCst {
                } else {
                    print_frac(parameters, f);
                    if x != Trans::AffineCst {
                        fprintf(log, ".", &mut []);
                    }
                }
                print_trans(parameters, &x);
                b = true;
            }
            fprintf(log, " = 0", &mut []);
            print_newline(log);
        }
        print_newline(log);
    }

    pub fn new_eps_matrice(parameters: &Parameters, l: &[Trans]) -> MatInner {
        let mut m = MatInner::make(parameters);
        let mut l = l.to_vec();
        l.sort_by(|x, y| p(y, x).cmp(&0));
        for x in l {
            if x != Trans::AffineCst {
                let mut h = STbl::create();
                h.add(x, ONE);
                m.new_copy_ligne(vec![x], &h);
            }
        }
        m
    }

    fn safe_assign(&mut self, i: i64, j: Trans, k: Fraction) {
        let l = self.find_entry(i);
        self.entry.remove(&i);
        if let Some(c) = self.content.find_mut(&i) {
            c.remove(&j);
        }
        if k.num == 0 {
            self.entry.add(i, sub_list(po, &l, &j));
        } else {
            self.add_entry(j);
            match self.content.find_mut(&i) {
                Some(c) => c.add(j, k),
                None => not_found(),
            }
            self.entry.add(i, insert_sort(po, &l, &j));
        }
    }

    pub fn del_ligne(&mut self, i: i64) {
        if i < self.nligne + 1 {
            self.entry.remove(&i);
            self.content.remove(&i);
            for j in i + 1..=self.nligne {
                let e = self.find_entry(j);
                self.entry.add(j - 1, e);
                match self.content.take(&j) {
                    Some(c) => self.content.add(j - 1, c),
                    None => not_found(),
                }
                self.entry.remove(&j);
            }
            self.nligne -= 1;
        }
    }

    fn set_val(&mut self, i: i64, j: Trans, k: Fraction) {
        while i > self.nligne {
            self.new_empty_ligne();
        }
        self.safe_assign(i, j, k)
    }

    pub fn swap(&mut self, i: i64, j: i64) {
        if i == j {
            return;
        }
        while i > self.nligne || j > self.nligne {
            self.new_empty_ligne();
        }
        let entryi = self.find_entry(i);
        if self.content.find(&i).is_none() {
            not_found()
        }
        self.entry.remove(&i);
        let contenti = self.content.take(&i).unwrap_or_default();
        let ej = self.find_entry(j);
        self.entry.add(i, ej);
        match self.content.take(&j) {
            Some(cj) => self.content.add(i, cj),
            None => not_found(),
        }
        self.entry.remove(&j);
        self.entry.add(j, entryi);
        self.content.add(j, contenti);
    }

    pub fn mulligne(&mut self, i: i64, alpha: Fraction) {
        if i > self.nligne {
            return;
        }
        for j in self.find_entry(i) {
            let k = self.read_val(i, &j);
            self.set_val(i, j, ffois(alpha, k));
        }
    }

    pub fn addligne(&mut self, i: i64, alpha: Fraction, j: i64) {
        if alpha.num == 0 {
            return;
        }
        let li = self.find_entry(i);
        let lj = self.find_entry(j);
        let lrep = lmerge(po, &li, &lj);
        self.entry.remove(&i);
        if j > self.nligne {
            return;
        }
        for x in &lrep {
            let k = fplus(ffois(alpha, self.read_val(j, x)), self.read_val(i, x));
            match self.content.find_mut(&i) {
                Some(c) => {
                    c.remove(x);
                    c.add(*x, k)
                }
                None => not_found(),
            }
        }
        let l = vide(|x| self.read_val(i, x).num == 0, &lrep);
        self.entry.add(i, l);
    }

    pub fn del_last_ligne(&mut self) {
        while self.nligne > 0 {
            let n = self.nligne;
            if self.find_entry(n).is_empty() {
                self.entry.remove(&n);
                self.content.remove(&n);
                self.nligne -= 1;
            } else {
                return;
            }
        }
    }

    /// `pivot m i` with its exception
    pub fn pivot_r(&self, i: i64) -> Result<Trans, Exn> {
        if i > self.nligne {
            return Err(Exn::Failure("compteur_pivot_1".into()));
        }
        match self.entry.find(&i) {
            None => Err(Exn::NotFound),
            Some(l) => match l.as_slice() {
                [Trans::AffineCst, k, ..] => Ok(*k),
                [Trans::AffineCst] => Err(Exn::Failure("compteur_pivot_2".into())),
                [k, ..] => Ok(*k),
                [] => Err(Exn::Failure("compteur_pivot_3".into())),
            },
        }
    }

    pub fn pivot(&self, i: i64) -> Trans {
        match self.pivot_r(i) {
            Ok(k) => k,
            Err(e) => raise(e),
        }
    }

    pub fn normalise(&mut self) {
        let mut k = 1;
        loop {
            if k > self.nligne {
                self.del_last_ligne();
                return;
            }
            let (mut rep, mut wei) = (-1, Trans::AffineCst);
            let mut l = k;
            while l <= self.nligne {
                if let Ok(cur) = self.pivot_r(l) {
                    if po(&cur, &wei) || wei == Trans::AffineCst {
                        rep = l;
                        wei = cur;
                    }
                }
                l += 1;
            }
            let new_ligne = rep;
            if wei == Trans::AffineCst {
                k = self.nligne + 1;
                continue;
            }
            let col = self.pivot(new_ligne);
            self.swap(k, new_ligne);
            let v = self.read_val(k, &col);
            self.mulligne(k, fdiv(ONE, v));
            let n = self.nligne;
            for i in 1..=n {
                if i != k {
                    let alpha = ffois(frac(-1, 1), self.read_val(i, &col));
                    self.addligne(i, alpha, k);
                }
            }
            k += 1;
        }
    }

    pub fn push(&mut self, parameters: &Parameters, j: Trans, k: Fraction) {
        loop {
            if self.all_entry.member(&j) {
                let mut i = 1;
                while i <= self.nligne {
                    let rep = self.read_val(i, &Trans::AffineCst);
                    let r = self.read_val(i, &j);
                    let f = ffois(r, k);
                    self.set_val(i, Trans::AffineCst, fplus(rep, frac(int63::neg(f.num), f.den)));
                    i += 1;
                }
                return;
            }
            let _ = parameters;
            let mut h = STbl::create();
            h.add(j, ONE);
            self.new_copy_ligne(vec![j], &h);
            self.normalise();
        }
    }

    pub fn get_line(&self, k: i64) -> Line {
        match (self.entry.find(&k), self.content.find(&k)) {
            (Some(e), Some(c)) => (e.clone(), c.clone()),
            _ => (Vec::new(), STbl::create()),
        }
    }

    pub fn merge(parameters: &Parameters, m: &MatInner, m2: &MatInner) -> MatInner {
        let mut new_m = MatInner::make(parameters);
        for x in m.all_entry.list() {
            new_m.add_entry(x);
        }
        for x in m2.all_entry.list() {
            new_m.add_entry(x);
        }
        let n2 = m2.n_ligne();
        let n1 = m.n_ligne();
        let avant = |k1: i64, k2: i64| {
            let b = m2.pivot_r(k2).unwrap_or(Trans::AffineCst);
            let a = m.pivot_r(k1).unwrap_or(Trans::AffineCst);
            match (a, b) {
                (Trans::AffineCst, Trans::AffineCst) => true,
                (Trans::AffineCst, _) => false,
                (_, Trans::AffineCst) => true,
                (a, b) => po(&a, &b),
            }
        };
        let (mut k1, mut k2) = (1, 1);
        loop {
            if k2 > n2 && k1 > n1 {
                return new_m;
            }
            // UB-117: once the rows of `m` are exhausted, copy those of
            // `m2` (OCaml looped forever when the current row of `m2` had
            // no pivot); once those of `m2` are, copy those of `m`
            if k2 > n2 || (k1 <= n1 && avant(k1, k2)) {
                let (la, lb) = m.get_line(k1);
                new_m.new_copy_ligne(la, &lb);
                k1 += 1;
            } else {
                let (la, lb) = m2.get_line(k2);
                new_m.new_copy_ligne(la, &lb);
                k2 += 1;
            }
        }
    }

    pub fn copy(&self, parameters: &Parameters) -> MatInner {
        let mut nm = MatInner::make(parameters);
        for x in self.all_entry.list() {
            nm.add_entry(x);
        }
        let mut i = 1;
        while i <= self.nligne {
            let (la, lb) = self.get_line(i);
            let mut nl = STbl::create();
            for x in &la {
                match lb.find(x) {
                    Some(v) => nl.add(*x, *v),
                    None => not_found(),
                }
            }
            nm.new_copy_ligne(la, &nl);
            i += 1;
        }
        nm
    }

    pub fn mat_of_var_list(parameters: &Parameters, l: &[Trans]) -> MatInner {
        let mut m = MatInner::new_eps_matrice(parameters, l);
        for x in l {
            m.push(parameters, *x, ONE);
        }
        m
    }

    pub fn plonge(&self, parameters: &Parameters, l: &[Trans]) -> MatInner {
        let nm = MatInner::new_eps_matrice(parameters, &filtre(|p| !self.all_entry.member(p), l));
        MatInner::merge(parameters, self, &nm)
    }

    fn unify_domain(parameters: &Parameters, m: &MatInner, m2: &MatInner) -> (MatInner, MatInner) {
        let km = m.get_all_key();
        let km2 = m2.get_all_key();
        let key1: Vec<Trans> = km2.iter().filter(|x| !km.contains(x)).copied().collect();
        let key2: Vec<Trans> = km.iter().filter(|x| !km2.contains(x)).copied().collect();
        let m1 = m.plonge(parameters, &key1);
        let m2 = m2.plonge(parameters, &key2);
        (m1, m2)
    }

    pub fn union(parameters: &Parameters, ma: &MatInner, nb: &MatInner) -> MatInner {
        let (mut ma, mut mb) = MatInner::unify_domain(parameters, ma, nb);
        let traite = |ma: &mut MatInner, mb: &mut MatInner, s: Trans, r: i64| -> i64 {
            let one = |f: Fraction| f.num == 1 && f.den == 1;
            let (va, vb) = (ma.read_val(r, &s), mb.read_val(r, &s));
            if one(va) && one(vb) {
                r + 1
            } else if one(va) {
                for i in 1..r {
                    let a = mb.read_val(i, &s);
                    ma.addligne(i, a, r);
                }
                ma.del_ligne(r);
                r
            } else if one(vb) {
                for i in 1..r {
                    let a = ma.read_val(i, &s);
                    mb.addligne(i, a, r);
                }
                mb.del_ligne(r);
                r
            } else {
                let mut t = r - 1;
                let t = loop {
                    if t < 0 {
                        break 0;
                    } else if ma.read_val(t, &s) == mb.read_val(t, &s) {
                        t -= 1;
                    } else {
                        break t;
                    }
                };
                if t > 0 {
                    for i in 1..t {
                        let a = fdiv(
                            crate::fraction::fmoins(ma.read_val(i, &s), mb.read_val(i, &s)),
                            crate::fraction::fmoins(mb.read_val(t, &s), ma.read_val(t, &s)),
                        );
                        ma.addligne(i, a, t);
                        mb.addligne(i, a, t);
                    }
                    ma.del_ligne(t);
                    mb.del_ligne(t);
                    r - 1
                } else {
                    r
                }
            }
        };
        let l = lmerge(po, &ma.get_all_key(), &mb.get_all_key());
        let mut r = 1;
        for s in l {
            if s != Trans::AffineCst {
                r = traite(&mut ma, &mut mb, s, r);
            }
        }
        let _ = traite(&mut ma, &mut mb, Trans::AffineCst, r);
        ma
    }

    pub fn abstract_away(&self, parameters: &Parameters, vars: &[Trans]) -> MatInner {
        let mut matrice = self.clone();
        for var in vars {
            let mut matrice_copy = matrice.copy(parameters);
            matrice_copy.push(parameters, *var, ONE);
            let mut m = MatInner::union(parameters, &matrice, &matrice_copy);
            m.normalise();
            matrice = m;
        }
        matrice
    }
}

impl Matrice {
    pub fn new(m: MatInner) -> Matrice {
        Matrice(Rc::new(RefCell::new(m)))
    }

    pub fn make(parameters: &Parameters) -> Matrice {
        Matrice::new(MatInner::make(parameters))
    }

    pub fn n_ligne(&self) -> i64 {
        self.0.borrow().nligne
    }

    pub fn copy(&self, parameters: &Parameters) -> Matrice {
        Matrice::new(self.0.borrow().copy(parameters))
    }

    pub fn get_all_key(&self) -> Vec<Trans> {
        self.0.borrow().get_all_key()
    }

    /// `abstract_away m l`: `m` itself when `l` is empty, otherwise a new
    /// matrix (the fold starts from `m`, and `union` builds new ones)
    pub fn abstract_away(&self, parameters: &Parameters, l: &[Trans]) -> Matrice {
        if l.is_empty() {
            return self.clone();
        }
        let r = self.0.borrow().abstract_away(parameters, l);
        Matrice::new(r)
    }
}
