//! Port of core/dataStructures/stop.ml (`Stop.stop`): the result of a fold
//! that may be stopped early.

/// `('a, 'b) Stop.stop`
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stop<A, B> {
    Success(A),
    Stop(B),
}

impl<A, B> Stop<A, B> {
    /// `Stop.success_or_stop f g x`
    pub fn success_or_stop<C>(self, f: impl FnOnce(A) -> C, g: impl FnOnce(B) -> C) -> C {
        match self {
            Stop::Success(a) => f(a),
            Stop::Stop(b) => g(b),
        }
    }
}
