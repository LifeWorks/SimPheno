//! The parts of `Instantiation` (core/term/instantiation.ml) the compiler
//! needs: types, `empty_event`, `rename_abstract_event` and the JSON writers.
//! Concretization and the concrete printers come with the simulator.
//!
//! OCaml's `subst_map_*` functions keep physically equal values when nothing
//! changes; that is an allocation optimisation with no observable effect, so
//! the Rust versions just map.

use crate::matching::Place;
use kappa_ds::error::KResult;
use kappa_ds::json::Json;
use kappa_ds::renaming::Renaming;

/// `'a site = 'a * site_name`
pub type Site<A> = (A, usize);

/// `binding_type = agent_name * site_name`
pub type BindingType = (usize, usize);

/// `'a test`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Test<A> {
    IsHere(A),
    HasInternal(Site<A>, usize),
    IsFree(Site<A>),
    IsBound(Site<A>),
    HasBindingType(Site<A>, BindingType),
    IsBoundTo(Site<A>, Site<A>),
}

/// `'a action`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Action<A> {
    Create(A, Vec<(usize, Option<usize>)>),
    ModInternal(Site<A>, usize),
    Bind(Site<A>, Site<A>),
    BindTo(Site<A>, Site<A>),
    Free(Site<A>),
    Remove(A),
}

/// `'a binding_state`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BindingState<A> {
    Any,
    Free,
    Bound,
    BoundType(BindingType),
    BoundTo(Site<A>),
}

/// `'a event` (lists in OCaml order)
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Event<A> {
    pub tests: Vec<Vec<Test<A>>>,
    pub actions: Vec<Action<A>>,
    pub side_effects_src: Vec<(Site<A>, BindingState<A>)>,
    pub side_effects_dst: Vec<Site<A>>,
    pub connectivity_tests: Vec<Test<A>>,
}

impl<A> Default for Event<A> {
    fn default() -> Self {
        Event {
            tests: Vec::new(),
            actions: Vec::new(),
            side_effects_src: Vec::new(),
            side_effects_dst: Vec::new(),
            connectivity_tests: Vec::new(),
        }
    }
}

/// `empty_event`
pub fn empty_event<A>() -> Event<A> {
    Event::default()
}

fn site<A: Copy>(f: &mut impl FnMut(A) -> KResult<A>, (a, s): Site<A>) -> KResult<Site<A>> {
    Ok((f(a)?, s))
}

fn map_test<A: Copy>(f: &mut impl FnMut(A) -> KResult<A>, t: &Test<A>) -> KResult<Test<A>> {
    Ok(match *t {
        Test::IsHere(a) => Test::IsHere(f(a)?),
        Test::HasInternal(s, i) => Test::HasInternal(site(f, s)?, i),
        Test::IsFree(s) => Test::IsFree(site(f, s)?),
        Test::IsBound(s) => Test::IsBound(site(f, s)?),
        Test::HasBindingType(s, b) => Test::HasBindingType(site(f, s)?, b),
        Test::IsBoundTo(s1, s2) => {
            let s1 = site(f, s1)?;
            Test::IsBoundTo(s1, site(f, s2)?)
        }
    })
}

fn map_action<A: Copy>(f: &mut impl FnMut(A) -> KResult<A>, a: &Action<A>) -> KResult<Action<A>> {
    Ok(match a {
        Action::Create(ag, l) => Action::Create(f(*ag)?, l.clone()),
        Action::ModInternal(s, i) => Action::ModInternal(site(f, *s)?, *i),
        Action::Bind(s1, s2) => {
            let s1 = site(f, *s1)?;
            Action::Bind(s1, site(f, *s2)?)
        }
        Action::BindTo(s1, s2) => {
            let s1 = site(f, *s1)?;
            Action::BindTo(s1, site(f, *s2)?)
        }
        Action::Free(s) => Action::Free(site(f, *s)?),
        Action::Remove(ag) => Action::Remove(f(*ag)?),
    })
}

thread_local! {
    /// DV-4 (UB-140): when set, the `List_util.smart_map` recursion of
    /// `subst_map_agent_in_event` over the tests raises `Stack_overflow`
    /// past this depth, as OCaml does on its 8 MB stack.
    static SMART_MAP_DEPTH_LIMIT: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
}

/// Runs `f` with the DV-4 depth limit of `subst_map_agent_in_event` set to
/// `limit` (the calibration of one OCaml call context: see DEVIATIONS.md).
pub fn with_smart_map_depth_limit<R>(limit: usize, f: impl FnOnce() -> R) -> R {
    let old = SMART_MAP_DEPTH_LIMIT.with(|c| c.replace(Some(limit)));
    let r = f();
    SMART_MAP_DEPTH_LIMIT.with(|c| c.set(old));
    r
}

/// The deepest nesting of OCaml's `smart_map (smart_map f) tests`: the
/// outer recursion reaches the end of the list before applying the inner
/// map, so the element at index i (from the head) is mapped below i + 1
/// outer frames, and its own recursion adds its length.
fn smart_map_depth<T>(tests: &[Vec<T>]) -> usize {
    tests.iter().enumerate().map(|(i, l)| i + 1 + l.len()).max().unwrap_or(0)
}

/// `subst_map_agent_in_event f e` (fallible `f`)
pub fn subst_map_agent_in_event<A: Copy>(mut f: impl FnMut(A) -> KResult<A>, e: &Event<A>) -> KResult<Event<A>> {
    let f = &mut f;
    if let Some(limit) = SMART_MAP_DEPTH_LIMIT.with(|c| c.get()) {
        if smart_map_depth(&e.tests) > limit {
            // the other fields are evaluated first (right to left), then
            // the tests overflow before `f` is applied to any of them
            for t in &e.connectivity_tests {
                map_test(f, t)?;
            }
            for s in &e.side_effects_dst {
                site(f, *s)?;
            }
            for (s, b) in &e.side_effects_src {
                if let BindingState::BoundTo(x) = *b {
                    site(f, x)?;
                }
                site(f, *s)?;
            }
            for a in &e.actions {
                map_action(f, a)?;
            }
            return Err(kappa_ds::error::KappaError::Exn("Stack overflow".into()));
        }
    }
    // OCaml evaluates the record fields right to left; `f` is pure here
    // except for the exception raised, whose kind does not depend on order.
    Ok(Event {
        tests: e
            .tests
            .iter()
            .map(|l| l.iter().map(|t| map_test(f, t)).collect::<KResult<Vec<_>>>())
            .collect::<KResult<Vec<_>>>()?,
        actions: e.actions.iter().map(|a| map_action(f, a)).collect::<KResult<Vec<_>>>()?,
        side_effects_src: e
            .side_effects_src
            .iter()
            .map(|(s, b)| {
                let s = site(f, *s)?;
                let b = match *b {
                    BindingState::BoundTo(x) => BindingState::BoundTo(site(f, x)?),
                    x => x,
                };
                Ok((s, b))
            })
            .collect::<KResult<Vec<_>>>()?,
        side_effects_dst: e.side_effects_dst.iter().map(|s| site(f, *s)).collect::<KResult<Vec<_>>>()?,
        connectivity_tests: e.connectivity_tests.iter().map(|t| map_test(f, t)).collect::<KResult<Vec<_>>>()?,
    })
}

/// `rename_abstract_event ~debug_mode id inj e`
pub fn rename_abstract_event(debug_mode: bool, id: usize, inj: &Renaming, e: &Event<Place>) -> KResult<Event<Place>> {
    subst_map_agent_in_event(|p: Place| p.rename(debug_mode, id, inj), e)
}

/// `weight` (of `sort_abstract_action_list`)
fn weight<A>(a: &Action<A>) -> usize {
    match a {
        Action::Create(..) => 1,
        Action::ModInternal(..) | Action::Bind(..) | Action::BindTo(..) | Action::Free(..) => 2,
        Action::Remove(_) => 0,
    }
}

/// `sort_abstract_action_list` (`Tools.sort_by_priority weight 2`): a
/// stable sort by increasing weight
pub fn sort_abstract_action_list<A>(l: Vec<Action<A>>) -> Vec<Action<A>> {
    let mut buckets: [Vec<Action<A>>; 3] = [Vec::new(), Vec::new(), Vec::new()];
    for a in l {
        let k = weight(&a);
        buckets[k].push(a);
    }
    let [b0, b1, b2] = buckets;
    b0.into_iter().chain(b1).chain(b2).collect()
}

/// `concretize_test ~debug_mode inj2graph` (`f` is
/// `Matching.Agent.concretize ~debug_mode inj2graph`)
pub fn concretize_test<A: Copy, B>(f: &impl Fn(&A) -> KResult<B>, t: &Test<A>) -> KResult<Test<B>> {
    Ok(match t {
        Test::IsHere(a) => Test::IsHere(f(a)?),
        Test::HasInternal((a, s), i) => Test::HasInternal((f(a)?, *s), *i),
        Test::IsFree((a, s)) => Test::IsFree((f(a)?, *s)),
        Test::IsBound((a, s)) => Test::IsBound((f(a)?, *s)),
        Test::HasBindingType((a, s), b) => Test::HasBindingType((f(a)?, *s), *b),
        Test::IsBoundTo((a, s), (a2, s2)) => {
            let x = f(a)?;
            Test::IsBoundTo((x, *s), (f(a2)?, *s2))
        }
    })
}

/// `concretize_action ~debug_mode inj2graph`
pub fn concretize_action<A: Copy, B>(f: &impl Fn(&A) -> KResult<B>, a: &Action<A>) -> KResult<Action<B>> {
    Ok(match a {
        Action::Create(ag, l) => Action::Create(f(ag)?, l.clone()),
        Action::ModInternal((a, s), i) => Action::ModInternal((f(a)?, *s), *i),
        Action::Bind((a, s), (a2, s2)) => {
            let x = f(a)?;
            Action::Bind((x, *s), (f(a2)?, *s2))
        }
        Action::BindTo((a, s), (a2, s2)) => {
            let x = f(a)?;
            Action::BindTo((x, *s), (f(a2)?, *s2))
        }
        Action::Free((a, s)) => Action::Free((f(a)?, *s)),
        Action::Remove(a) => Action::Remove(f(a)?),
    })
}

/// `concretize_binding_state ~debug_mode inj2graph`
pub fn concretize_binding_state<A: Copy, B>(
    f: &impl Fn(&A) -> KResult<B>,
    b: &BindingState<A>,
) -> KResult<BindingState<B>> {
    Ok(match b {
        BindingState::Any => BindingState::Any,
        BindingState::Free => BindingState::Free,
        BindingState::Bound => BindingState::Bound,
        BindingState::BoundType(t) => BindingState::BoundType(*t),
        BindingState::BoundTo((a, s)) => BindingState::BoundTo((f(a)?, *s)),
    })
}

/// `concretize_event ~debug_mode inj2graph e` (`List.rev_map` everywhere,
/// actions then sorted by `sort_abstract_action_list`)
pub fn concretize_event<A: Copy, B>(f: &impl Fn(&A) -> KResult<B>, e: &Event<A>) -> KResult<Event<B>> {
    Ok(Event {
        tests: e
            .tests
            .iter()
            .map(|l| l.iter().rev().map(|t| concretize_test(f, t)).collect::<KResult<Vec<_>>>())
            .collect::<KResult<Vec<_>>>()?,
        actions: sort_abstract_action_list(
            e.actions.iter().rev().map(|a| concretize_action(f, a)).collect::<KResult<Vec<_>>>()?,
        ),
        side_effects_src: e
            .side_effects_src
            .iter()
            .rev()
            .map(|((a, s), b)| Ok(((f(a)?, *s), concretize_binding_state(f, b)?)))
            .collect::<KResult<Vec<_>>>()?,
        side_effects_dst: e.side_effects_dst.iter().rev().map(|(a, s)| Ok((f(a)?, *s))).collect::<KResult<Vec<_>>>()?,
        connectivity_tests: e
            .connectivity_tests
            .iter()
            .rev()
            .map(|t| concretize_test(f, t))
            .collect::<KResult<Vec<_>>>()?,
    })
}

fn quark_to_json<A>(f: &impl Fn(&A) -> Json, (a, s): &Site<A>) -> Json {
    Json::List(vec![f(a), Json::Int(*s as i64)])
}

fn bt_to_json((t, s): &BindingType) -> Json {
    Json::List(vec![Json::Int(*t as i64), Json::Int(*s as i64)])
}

/// `test_to_json f`
pub fn test_to_json<A>(f: &impl Fn(&A) -> Json, t: &Test<A>) -> Json {
    let i = |n: i64| Json::Int(n);
    Json::List(match t {
        Test::IsHere(a) => vec![i(0), f(a)],
        Test::HasInternal(s, v) => vec![i(1), quark_to_json(f, s), i(*v as i64)],
        Test::IsFree(s) => vec![i(2), quark_to_json(f, s)],
        Test::IsBound(s) => vec![i(3), quark_to_json(f, s)],
        Test::HasBindingType(s, b) => vec![i(4), quark_to_json(f, s), bt_to_json(b)],
        Test::IsBoundTo(s1, s2) => vec![i(5), quark_to_json(f, s1), quark_to_json(f, s2)],
    })
}

/// `action_to_json f`
pub fn action_to_json<A>(f: &impl Fn(&A) -> Json, a: &Action<A>) -> Json {
    let i = |n: i64| Json::Int(n);
    Json::List(match a {
        Action::Create(ag, info) => vec![
            i(0),
            f(ag),
            Json::List(
                info.iter()
                    .map(|(s, v)| {
                        let mut l = vec![i(*s as i64)];
                        if let Some(v) = v {
                            l.push(i(*v as i64));
                        }
                        Json::List(l)
                    })
                    .collect(),
            ),
        ],
        Action::ModInternal(s, v) => vec![i(1), quark_to_json(f, s), i(*v as i64)],
        Action::Bind(s1, s2) => vec![i(2), quark_to_json(f, s1), quark_to_json(f, s2)],
        Action::BindTo(s1, s2) => vec![i(3), quark_to_json(f, s1), quark_to_json(f, s2)],
        Action::Free(s) => vec![i(4), quark_to_json(f, s)],
        Action::Remove(a) => vec![i(5), f(a)],
    })
}

/// `binding_state_to_json f`
pub fn binding_state_to_json<A>(f: &impl Fn(&A) -> Json, b: &BindingState<A>) -> Json {
    let i = |n: i64| Json::Int(n);
    Json::List(match b {
        BindingState::Any => vec![i(0)],
        BindingState::Free => vec![i(1)],
        BindingState::Bound => vec![i(2)],
        BindingState::BoundType(t) => vec![i(3), bt_to_json(t)],
        BindingState::BoundTo(s) => vec![i(4), quark_to_json(f, s)],
    })
}

/// `event_to_json f e`
pub fn event_to_json<A>(f: &impl Fn(&A) -> Json, e: &Event<A>) -> Json {
    Json::List(vec![
        Json::List(e.tests.iter().map(|l| Json::List(l.iter().map(|t| test_to_json(f, t)).collect())).collect()),
        Json::List(e.actions.iter().map(|a| action_to_json(f, a)).collect()),
        Json::List(
            e.side_effects_src
                .iter()
                .map(|(s, b)| Json::List(vec![quark_to_json(f, s), binding_state_to_json(f, b)]))
                .collect(),
        ),
        Json::List(e.side_effects_dst.iter().map(|s| quark_to_json(f, s)).collect()),
        Json::List(e.connectivity_tests.iter().map(|t| test_to_json(f, t)).collect()),
    ])
}

// ---------------------------------------------------------------------------
// JSON readers (`*_of_json f`): OCaml evaluates the components of a
// constructor or a tuple and the fields of a record right to left, and
// `List.map` from the first element to the last; the first error met is
// OCaml's. Integers are taken as they are (OCaml accepts negative ones; they
// are stored wrapped in `usize`).
// ---------------------------------------------------------------------------

use kappa_ds::json_read::{type_error, JResult, NOT_FOUND};

/// `binding_type_of_json`
pub fn binding_type_of_json(j: &Json) -> JResult<BindingType> {
    if let Json::List(l) = j {
        if let [Json::Int(ty), Json::Int(s)] = l.as_slice() {
            return Ok((*ty as usize, *s as usize));
        }
    }
    Err(type_error("Not a binding_type", j))
}

/// `quark_of_json f`
pub fn quark_of_json<A>(f: &dyn Fn(&Json) -> JResult<A>, j: &Json) -> JResult<Site<A>> {
    if let Json::List(l) = j {
        if let [ag, Json::Int(s)] = l.as_slice() {
            return Ok((f(ag)?, *s as usize));
        }
    }
    Err(type_error("Incorrect quark", j))
}

/// `test_of_json f`
pub fn test_of_json<A>(f: &dyn Fn(&Json) -> JResult<A>, j: &Json) -> JResult<Test<A>> {
    if let Json::List(l) = j {
        match l.as_slice() {
            [Json::Int(0), a] => return Ok(Test::IsHere(f(a)?)),
            [Json::Int(1), s, Json::Int(i)] => return Ok(Test::HasInternal(quark_of_json(f, s)?, *i as usize)),
            [Json::Int(2), s] => return Ok(Test::IsFree(quark_of_json(f, s)?)),
            [Json::Int(3), s] => return Ok(Test::IsBound(quark_of_json(f, s)?)),
            [Json::Int(4), s, b] => {
                let b = binding_type_of_json(b)?;
                return Ok(Test::HasBindingType(quark_of_json(f, s)?, b));
            }
            [Json::Int(5), s1, s2] => {
                let s2 = quark_of_json(f, s2)?;
                return Ok(Test::IsBoundTo(quark_of_json(f, s1)?, s2));
            }
            _ => {}
        }
    }
    Err(type_error("Wrong test", j))
}

/// `action_of_json f`
pub fn action_of_json<A>(f: &dyn Fn(&Json) -> JResult<A>, j: &Json) -> JResult<Action<A>> {
    if let Json::List(l) = j {
        match l.as_slice() {
            [Json::Int(0), ag, Json::List(info)] => {
                let info = info
                    .iter()
                    .map(|x| match x {
                        Json::List(p) => match p.as_slice() {
                            [Json::Int(s)] => Ok((*s as usize, None)),
                            [Json::Int(s), Json::Int(i)] => Ok((*s as usize, Some(*i as usize))),
                            _ => Err(type_error("Invalid action info", x)),
                        },
                        _ => Err(type_error("Invalid action info", x)),
                    })
                    .collect::<JResult<Vec<_>>>()?;
                return Ok(Action::Create(f(ag)?, info));
            }
            [Json::Int(1), s, Json::Int(i)] => return Ok(Action::ModInternal(quark_of_json(f, s)?, *i as usize)),
            [Json::Int(2), s1, s2] => {
                let s2 = quark_of_json(f, s2)?;
                return Ok(Action::Bind(quark_of_json(f, s1)?, s2));
            }
            [Json::Int(3), s1, s2] => {
                let s2 = quark_of_json(f, s2)?;
                return Ok(Action::BindTo(quark_of_json(f, s1)?, s2));
            }
            [Json::Int(4), s] => return Ok(Action::Free(quark_of_json(f, s)?)),
            [Json::Int(5), a] => return Ok(Action::Remove(f(a)?)),
            _ => {}
        }
    }
    Err(type_error("Wrong action", j))
}

/// `binding_state_of_json f`
pub fn binding_state_of_json<A>(f: &dyn Fn(&Json) -> JResult<A>, j: &Json) -> JResult<BindingState<A>> {
    if let Json::List(l) = j {
        match l.as_slice() {
            [Json::Int(0)] => return Ok(BindingState::Any),
            [Json::Int(1)] => return Ok(BindingState::Free),
            [Json::Int(2)] => return Ok(BindingState::Bound),
            [Json::Int(3), Json::List(p)] => {
                if let [Json::Int(ty), Json::Int(s)] = p.as_slice() {
                    return Ok(BindingState::BoundType((*ty as usize, *s as usize)));
                }
            }
            [Json::Int(4), Json::List(p)] => {
                if let [ag, Json::Int(s)] = p.as_slice() {
                    return Ok(BindingState::BoundTo((f(ag)?, *s as usize)));
                }
            }
            _ => {}
        }
    }
    Err(type_error("Incorrect binding_state", j))
}

/// `event_of_json f` (fields read right to left: connectivity tests, side
/// effect destinations, sources, actions, tests; `Not_found` becomes
/// "Incorrect event")
pub fn event_of_json<A>(f: &dyn Fn(&Json) -> JResult<A>, j: &Json) -> JResult<Event<A>> {
    if let Json::List(l) = j {
        if let [Json::List(t), Json::List(a), Json::List(src), Json::List(dst), Json::List(ct)] = l.as_slice() {
            let r = (|| {
                let connectivity_tests = ct.iter().map(|x| test_of_json(f, x)).collect::<JResult<Vec<_>>>()?;
                let side_effects_dst = dst.iter().map(|x| quark_of_json(f, x)).collect::<JResult<Vec<_>>>()?;
                let side_effects_src = src
                    .iter()
                    .map(|x| match x {
                        Json::List(p) if p.len() == 2 => {
                            let b = binding_state_of_json(f, &p[1])?;
                            Ok((quark_of_json(f, &p[0])?, b))
                        }
                        _ => Err(NOT_FOUND.to_string()),
                    })
                    .collect::<JResult<Vec<_>>>()?;
                let actions = a.iter().map(|x| action_of_json(f, x)).collect::<JResult<Vec<_>>>()?;
                let tests = t
                    .iter()
                    .map(|x| match x {
                        Json::List(ccl) => ccl.iter().map(|x| test_of_json(f, x)).collect::<JResult<Vec<_>>>(),
                        _ => Err(NOT_FOUND.to_string()),
                    })
                    .collect::<JResult<Vec<_>>>()?;
                Ok(Event { tests, actions, side_effects_src, side_effects_dst, connectivity_tests })
            })();
            return kappa_ds::json_read::catch_nf(r, "Incorrect event", j);
        }
    }
    Err(type_error("Incorrect event", j))
}

// ---------------------------------------------------------------------------
// Printers of concrete values (`print_concrete_*`): output is produced piece
// by piece as `Format.fprintf` does, so that a lookup failing half-way
// leaves the same partial output.
// ---------------------------------------------------------------------------

use kappa_sitegraph::agent::{self as cagent, Agent as CAgent};
use kappa_sitegraph::signature::Signatures;
use ocaml_compat::format::Formatter;

/// `print_concrete_agent_site ?sigs f (agent, id)`: `"%a.%a"`
pub fn print_concrete_agent_site(f: &mut Formatter, sigs: Option<&Signatures>, (agent, id): &Site<CAgent>) -> KResult<()> {
    cagent::print(f, sigs, true, agent)?;
    f.print_string(".");
    cagent::print_site(f, sigs, agent, *id)
}

/// `print_concrete_test ?sigs f t`
pub fn print_concrete_test(f: &mut Formatter, sigs: Option<&Signatures>, t: &Test<CAgent>) -> KResult<()> {
    match t {
        Test::IsHere(agent) => {
            f.print_string("Is_Here(");
            cagent::print(f, sigs, true, agent)?;
            f.print_string(")");
        }
        Test::HasInternal((ag, id), int) => {
            f.print_string("Has_Internal(");
            cagent::print(f, sigs, true, ag)?;
            f.print_string(".");
            cagent::print_internal(f, sigs, ag, *id, *int)?;
            f.print_string(")");
        }
        Test::IsFree(site) => {
            f.print_string("Is_Free(");
            print_concrete_agent_site(f, sigs, site)?;
            f.print_string(")");
        }
        Test::IsBound(site) => {
            f.print_string("Is_Bound(");
            print_concrete_agent_site(f, sigs, site)?;
            f.print_string(")");
        }
        Test::HasBindingType(site, (ty, sid)) => {
            f.print_string("Btype(");
            print_concrete_agent_site(f, sigs, site)?;
            f.print_string(",");
            match sigs {
                None => f.print_string(format!("{}.{}", *ty as i64, *sid as i64)),
                Some(sigs) => {
                    sigs.print_agent(f, *ty)?;
                    f.print_string(".");
                    sigs.print_site(f, *ty, *sid)?;
                }
            }
            f.print_string(")");
        }
        Test::IsBoundTo(s1, s2) => {
            f.print_string("Is_Bound(");
            print_concrete_agent_site(f, sigs, s1)?;
            f.print_string(",");
            print_concrete_agent_site(f, sigs, s2)?;
            f.print_string(")");
        }
    }
    Ok(())
}

/// `print_concrete_action ?sigs f a`
pub fn print_concrete_action(f: &mut Formatter, sigs: Option<&Signatures>, a: &Action<CAgent>) -> KResult<()> {
    match a {
        Action::Create(agent, list) => {
            let ty = agent.1;
            f.print_string("Create(");
            cagent::print(f, sigs, true, agent)?;
            f.print_string("[");
            f.open_hbox();
            for (k, (x, y)) in list.iter().enumerate() {
                if k > 0 {
                    // `Pp.comma`: ",@ "
                    f.print_string(",");
                    f.print_space();
                }
                match sigs {
                    Some(sigs) => sigs.print_site_internal_state(f, ty, *x, *y)?,
                    None => match y {
                        None => f.print_int(*x as i64),
                        Some(y) => f.print_string(format!("{}.{}", *x as i64, *y as i64)),
                    },
                }
            }
            f.close_box();
            f.print_string("])");
        }
        Action::ModInternal((ag, id), int) => {
            f.print_string("Mod(");
            cagent::print(f, sigs, true, ag)?;
            f.print_string(".");
            cagent::print_internal(f, sigs, ag, *id, *int)?;
            f.print_string(")");
        }
        Action::Bind(s1, s2) | Action::BindTo(s1, s2) => {
            f.print_string(if matches!(a, Action::Bind(..)) { "Bind(" } else { "Bind_to(" });
            print_concrete_agent_site(f, sigs, s1)?;
            f.print_string(",");
            print_concrete_agent_site(f, sigs, s2)?;
            f.print_string(")");
        }
        Action::Free(site) => {
            f.print_string("Free(");
            print_concrete_agent_site(f, sigs, site)?;
            f.print_string(")");
        }
        Action::Remove(agent) => {
            f.print_string("Remove(");
            cagent::print(f, sigs, true, agent)?;
            f.print_string(")");
        }
    }
    Ok(())
}

/// `print_concrete_binding_state ?sigs f b`
pub fn print_concrete_binding_state(
    f: &mut Formatter,
    sigs: Option<&Signatures>,
    b: &BindingState<CAgent>,
) -> KResult<()> {
    match b {
        BindingState::Any => f.print_string("*"),
        BindingState::Free => {}
        BindingState::Bound => f.print_string("!_"),
        BindingState::BoundType((s, a)) => {
            f.print_string("!");
            match sigs {
                Some(sigs) => sigs.print_site(f, *s, *a)?,
                None => f.print_int(*a as i64),
            }
            f.print_string(".");
            match sigs {
                Some(sigs) => sigs.print_agent(f, *s)?,
                None => f.print_int(*s as i64),
            }
        }
        BindingState::BoundTo(((ag_id, ag), s)) => {
            f.print_string("!");
            match sigs {
                Some(sigs) => sigs.print_agent(f, *ag)?,
                None => f.print_int(*ag as i64),
            }
            f.print_string(format!("_{}.", *ag_id as i64));
            match sigs {
                Some(sigs) => sigs.print_site(f, *ag, *s)?,
                None => f.print_int(*s as i64),
            }
        }
    }
    Ok(())
}
