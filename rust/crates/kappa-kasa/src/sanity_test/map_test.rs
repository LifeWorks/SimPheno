//! Port of map_test.ml: the map wrappers with logs (`add`, `overwrite`,
//! `add_or_overwrite`) and the projections.

use super::{Remanent, Test};
use kappa_ds::map::Map;
use kappa_params::remanent_parameters_sig::Parameters;
use kappa_toolset::map_wrapper::{map as lmap, proj};

fn p(i: &i64, j: &i64) -> bool {
    i == j
}

fn pl(i: &Vec<i64>, j: &Vec<i64>) -> bool {
    i == j
}

fn projf(i: &i64) -> char {
    if i % 2 == 0 {
        'a'
    } else {
        'b'
    }
}

/// `SetMap.Proj.proj_map f identity merge map`
#[allow(clippy::ptr_arg)]
fn setmap_proj(f: &dyn Fn(&i64) -> char, identity: &Vec<i64>, merge: &dyn Fn(&Vec<i64>, &Vec<i64>) -> Vec<i64>, m: &Map<i64, Vec<i64>>) -> Map<char, Vec<i64>> {
    m.fold(Map::empty(), &mut |k, d, mb: Map<char, Vec<i64>>| {
        let kb = f(k);
        let old = mb.find_option(&kb).cloned().unwrap_or_else(|| identity.clone());
        mb.add(kb, merge(&old, d))
    })
}

fn append(a: &[i64], b: &[i64]) -> Vec<i64> {
    a.iter().chain(b.iter()).copied().collect()
}

fn rev(a: &[i64]) -> Vec<i64> {
    a.iter().rev().copied().collect()
}

/// `map_test remanent parameters`
pub fn map_test(remanent: Remanent, parameters: &Parameters) -> Vec<(&'static str, Test)> {
    let error0 = remanent.error.clone();
    let f1 = Map::empty().add(2, 4);
    let f2 = f1.add(3, 5);
    let f3 = f2.add(2, 4);
    let f4 = f3.add(6, 8);
    let f5 = f4.add(10, 12);
    let (error1, f1p) = lmap::add(parameters, error0.clone(), 2, 4, &Map::empty());
    let f2p = f1p.add(3, 5);
    let (error2, f3p) = lmap::overwrite(parameters, error1.clone(), 2, 4, &f2p);
    let (error3, f4p) = lmap::add_or_overwrite(parameters, error2.clone(), 6, 8, &f3p);
    let (error4, _) = lmap::add(parameters, error3.clone(), 2, 9, &f4p);
    let (error5, f5p) = lmap::overwrite(parameters, error3.clone(), 10, 12, &f4p);
    let f: Map<i64, Vec<i64>> = [(1, vec![2, 3]), (2, vec![3, 4]), (5, vec![6, 7]), (8, vec![12, 13])]
        .into_iter()
        .fold(Map::empty(), |m, (a, b)| m.add(a, b));
    let g = setmap_proj(&projf, &Vec::new(), &|x, y| append(x, y), &f);
    let gp = setmap_proj(&projf, &Vec::new(), &|x, y| append(&rev(y), x), &f).map(&mut |l: &Vec<i64>| rev(l));
    let (error6, h) = proj::monadic_proj_map(
        &mut |_, b, i: &i64| (b, projf(i)),
        parameters,
        error5.clone(),
        &Vec::new(),
        &mut |_, a, l: &Vec<i64>, lp: &Vec<i64>| (a, append(l, lp)),
        &f,
    );
    let (error7, hp) = proj::monadic_proj_map(
        &mut |_, b, i: &i64| (b, projf(i)),
        parameters,
        error6.clone(),
        &Vec::new(),
        &mut |_, a, x: &Vec<i64>, y: &Vec<i64>| (a, append(&rev(y), x)),
        &f,
    );
    let hp = hp.map(&mut |l: &Vec<i64>| rev(l));
    let (error8, i) = proj::proj_map(&mut projf, parameters, error7.clone(), &Vec::new(), &mut |l: &Vec<i64>, lp: &Vec<i64>| append(l, lp), &f);
    let (error9, ip) =
        proj::proj_map(&mut projf, parameters, error8.clone(), &Vec::new(), &mut |x: &Vec<i64>, y: &Vec<i64>| append(&rev(y), x), &f);
    let ip = ip.map(&mut |l: &Vec<i64>| rev(l));
    let eq = |a: &Map<i64, i64>, b: &Map<i64, i64>| lmap::equal(&mut p, a, b);
    let eqc = |a: &Map<char, Vec<i64>>, b: &Map<char, Vec<i64>>| lmap::equal(&mut pl, a, b);
    vec![
        ("map1", Test::Bool(eq(&f1, &f1p))),
        ("map2", Test::Bool(eq(&f2, &f2p))),
        ("map3", Test::Bool(eq(&f3, &f3p))),
        ("map4", Test::Bool(eq(&f4, &f4p))),
        ("map5", Test::Bool(eq(&f5, &f5p))),
        ("nowarn_add", Test::Bool(error1.ptr_eq(&error0))),
        ("nowarn_overwrite", Test::Bool(error2.ptr_eq(&error1))),
        ("nowarn_overwrite_or_add", Test::Bool(error3.ptr_eq(&error2))),
        ("warn_add", Test::Bool(!error4.ptr_eq(&error3))),
        ("warn_overwrite", Test::Bool(!error5.ptr_eq(&error4))),
        ("nowarn_proj1", Test::Bool(error6.ptr_eq(&error5))),
        ("nowarn_proj2", Test::Bool(error7.ptr_eq(&error6))),
        ("nowarn_proj3", Test::Bool(error8.ptr_eq(&error7))),
        ("nowarn_proj4", Test::Bool(error8.ptr_eq(&error9))),
        ("proj1", Test::Bool(eqc(&g, &gp))),
        ("proj2", Test::Bool(eqc(&g, &h))),
        ("proj3", Test::Bool(eqc(&g, &hp))),
        ("proj4", Test::Bool(g.find_option(&'a').cloned().unwrap_or_default() == vec![3, 4, 12, 13])),
        ("proj5", Test::Bool(eqc(&i, &ip))),
        ("proj6", Test::Bool(eqc(&i, &g))),
    ]
}
