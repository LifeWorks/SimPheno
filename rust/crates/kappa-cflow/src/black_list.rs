//! Port of core/cflow/black_list.ml: a black list of events, generic over
//! the way events are keyed and stored (the OCaml functor `Make (Event)`).
//! `set`/`get` may raise (`Array.set`/`Array.get` out of bounds in
//! Utilities' instance), so they return `Result`.

use kappa_logging::exn::Exn;

/// `module type Event`
pub trait Event {
    type Event;
    type Eid: Copy;
    type T<A: Clone>;

    /// `key_of_event`
    fn key_of_event(event: &Self::Event) -> Option<Self::Eid>;
    /// `init n a`
    fn init<A: Clone>(n: usize, a: A) -> Self::T<A>;
    /// `set t eid a`
    fn set<A: Clone>(t: Self::T<A>, eid: Self::Eid, a: A) -> Result<Self::T<A>, Exn>;
    /// `get t eid`
    fn get<A: Clone>(t: &Self::T<A>, eid: Self::Eid) -> Result<A, Exn>;
}

/// `Make (Event)`: `type t = bool Event.t`
pub struct Make<E: Event>(pub E::T<bool>);

impl<E: Event> Make<E> {
    /// `init n`
    pub fn init(n: usize) -> Self {
        Make(E::init(n, false))
    }

    /// `black_list event t`
    pub fn black_list(event: &E::Event, t: Self) -> Result<Self, Exn> {
        match E::key_of_event(event) {
            None => Ok(t),
            Some(eid) => Ok(Make(E::set(t.0, eid, true)?)),
        }
    }

    /// `is_black_listed event t`
    pub fn is_black_listed(event: &E::Event, t: &Self) -> Result<bool, Exn> {
        match E::key_of_event(event) {
            None => Ok(false),
            Some(eid) => E::get(&t.0, eid),
        }
    }
}
