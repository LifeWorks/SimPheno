//! `Mods.DynArray` (`DynamicArray.DynArray (LargeArray)`) with a constant
//! default (`DynArray.make n a`): reads past the end give the default,
//! writes past the end grow the array to `max (n+1) (2n)` slots filled with
//! the default. The length (capacity) is observable: `iteri` goes over
//! every slot.

#[derive(Debug, Clone)]
pub struct DynArray<T> {
    array: Vec<T>,
    default: T,
}

impl<T: Clone> DynArray<T> {
    /// `DynArray.make n a`
    pub fn make(n: usize, a: T) -> Self {
        DynArray { array: vec![a.clone(); n], default: a }
    }

    /// `DynArray.length`
    pub fn length(&self) -> usize {
        self.array.len()
    }

    /// `DynArray.get` (the default past the end)
    pub fn get(&self, i: usize) -> &T {
        self.array.get(i).unwrap_or(&self.default)
    }

    /// `DynArray.set` (grows the array)
    pub fn set(&mut self, i: usize, v: T) {
        while self.array.len() <= i {
            let n = self.array.len();
            let n2 = (n + 1).max(n * 2);
            self.array.resize(n2, self.default.clone());
        }
        self.array[i] = v;
    }

    /// Mutable access to an existing slot (`None` past the end).
    pub fn get_mut(&mut self, i: usize) -> Option<&mut T> {
        self.array.get_mut(i)
    }

    /// Every slot, index order (`DynArray.iteri`).
    pub fn as_slice(&self) -> &[T] {
        &self.array
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn growth_and_default() {
        let mut a = DynArray::make(1, 0i64);
        assert_eq!(*a.get(5), 0);
        a.set(1, 7);
        assert_eq!(a.length(), 2);
        a.set(2, 8);
        assert_eq!(a.length(), 4);
        a.set(9, 1);
        assert_eq!(a.length(), 16);
        assert_eq!(*a.get(9), 1);
        let mut b = DynArray::make(0, 0i64);
        b.set(0, 3);
        assert_eq!(b.length(), 1);
    }
}
