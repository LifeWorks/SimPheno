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

/// `subst_map_agent_in_event f e` (fallible `f`)
pub fn subst_map_agent_in_event<A: Copy>(mut f: impl FnMut(A) -> KResult<A>, e: &Event<A>) -> KResult<Event<A>> {
    let f = &mut f;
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
