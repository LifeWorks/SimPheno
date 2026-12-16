//! Port of core/dataStructures/circular_buffers.ml.
//!
//! Capacity `max size 2 - 1` (one slot is always free). Faithfulness
//! point: `clean` resets every slot to the default value but leaves
//! `start`/`final` alone, so a cleaned buffer still iterates over the same
//! number of (now default) elements.

/// `'a Circular_buffers.t`
#[derive(Debug, Clone)]
pub struct CircularBuffer<T: Clone> {
    size: usize,
    default: T,
    start: usize,
    final_: usize,
    content: Vec<T>,
}

impl<T: Clone> CircularBuffer<T> {
    /// `create i default`
    pub fn create(i: i64, default: T) -> Self {
        let size = i.max(2) as usize;
        CircularBuffer { size, default: default.clone(), start: 0, final_: 0, content: vec![default; size] }
    }

    fn succ(&self, i: usize) -> usize {
        if i == self.size - 1 {
            0
        } else {
            i + 1
        }
    }

    fn full(&self) -> bool {
        self.succ(self.final_) == self.start
    }

    /// `add x t` (in place)
    pub fn add(&mut self, x: T) {
        if self.full() {
            self.start = self.succ(self.start);
        }
        self.content[self.final_] = x;
        self.final_ = self.succ(self.final_);
    }

    /// `iter f t`
    pub fn iter(&self, mut f: impl FnMut(&T)) {
        let mut i = self.start;
        while i != self.final_ {
            f(&self.content[i]);
            i = self.succ(i);
        }
    }

    /// `clean t` (in place)
    pub fn clean(&mut self) {
        for c in self.content.iter_mut() {
            *c = self.default.clone();
        }
    }
}
