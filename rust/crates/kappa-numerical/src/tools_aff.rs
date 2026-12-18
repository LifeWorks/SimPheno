//! Port of the parts of numerical_domains/tools_aff.ml that the domains
//! use (list helpers on ordered lists).

/// `insert_sort p l k`
pub fn insert_sort<T: Clone + PartialEq>(p: impl Fn(&T, &T) -> bool, l: &[T], k: &T) -> Vec<T> {
    let mut i = 0;
    while i < l.len() && p(&l[i], k) {
        i += 1;
    }
    let mut rep: Vec<T> = l[..i].to_vec();
    if i < l.len() && l[i] == *k {
        rep.extend_from_slice(&l[i..]);
    } else {
        rep.push(k.clone());
        rep.extend_from_slice(&l[i..]);
    }
    rep
}

/// `sub_list p l k`
pub fn sub_list<T: Clone + PartialEq>(p: impl Fn(&T, &T) -> bool, l: &[T], k: &T) -> Vec<T> {
    let mut i = 0;
    loop {
        if i < l.len() && l[i] == *k {
            let mut rep = l[..i].to_vec();
            rep.extend_from_slice(&l[i + 1..]);
            return rep;
        }
        if i < l.len() && p(&l[i], k) {
            i += 1;
            continue;
        }
        return l.to_vec();
    }
}

/// `merge p l k` (= `fusion`)
pub fn merge<T: Clone>(p: impl Fn(&T, &T) -> bool, l: &[T], k: &[T]) -> Vec<T> {
    let (mut i, mut j) = (0, 0);
    let mut rep = Vec::with_capacity(l.len() + k.len());
    loop {
        match (l.get(i), k.get(j)) {
            (Some(t), Some(a)) if p(t, a) => {
                rep.push(t.clone());
                i += 1;
            }
            (Some(t), Some(a)) if p(a, t) => {
                rep.push(a.clone());
                j += 1;
            }
            (Some(t), Some(_)) => {
                rep.push(t.clone());
                i += 1;
                j += 1;
            }
            (Some(t), None) => {
                rep.push(t.clone());
                i += 1;
            }
            (None, Some(a)) => {
                rep.push(a.clone());
                j += 1;
            }
            (None, None) => return rep,
        }
    }
}

/// `vide f l`: the elements that do not satisfy `f`
pub fn vide<T: Clone>(mut f: impl FnMut(&T) -> bool, l: &[T]) -> Vec<T> {
    l.iter().filter(|x| !f(x)).cloned().collect()
}

/// `filtre f l`
pub fn filtre<T: Clone>(mut f: impl FnMut(&T) -> bool, l: &[T]) -> Vec<T> {
    vide(|x| !f(x), l)
}
