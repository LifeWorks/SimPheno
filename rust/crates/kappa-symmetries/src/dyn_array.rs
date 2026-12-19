//! `Mods.DynArray` with a constant default (`DynArray.create n a`):
//! `get` past the end reads the default, `set` grows the array
//! (`max (n + 1) (n * 2)` at a time, as OCaml).

#[derive(Debug, Clone, PartialEq)]
pub struct DynArray<T> {
    array: Vec<T>,
    default: T,
}

impl<T: Clone> DynArray<T> {
    /// `DynArray.create n a`
    pub fn create(n: usize, a: T) -> Self {
        DynArray { array: vec![a.clone(); n], default: a }
    }

    pub fn length(&self) -> usize {
        self.array.len()
    }

    pub fn get(&self, i: usize) -> T {
        self.array.get(i).cloned().unwrap_or_else(|| self.default.clone())
    }

    pub fn set(&mut self, i: usize, v: T) {
        while self.array.len() <= i {
            let n = self.array.len();
            let n2 = (n + 1).max(n * 2);
            self.array.resize(n2, self.default.clone());
        }
        self.array[i] = v;
    }

    /// `get` by reference (`None` past the end: the default)
    pub fn get_ref(&self, i: usize) -> Option<&T> {
        self.array.get(i)
    }

    /// a cell inside the array
    pub fn get_mut(&mut self, i: usize) -> Option<&mut T> {
        self.array.get_mut(i)
    }

    pub fn as_slice(&self) -> &[T] {
        &self.array
    }
}
