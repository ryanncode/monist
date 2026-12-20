use bytemuck::Zeroable;

/// A memory arena whose backing storage is deterministically zero-initialized
/// for types where the all-zero bit pattern is strictly valid (`bytemuck::Zeroable`).
///
/// Bounding `T: Zeroable + Copy` eliminates safe-Rust undefined behavior from
/// zeroing non-zeroable types (references, `NonZero*`, `bool`, or `Drop` types)
/// while guaranteeing no `undef` reads for bounded model checkers.
pub struct StabilizedArena<T: Zeroable + Copy> {
    data: Vec<T>,
}

impl<T: Zeroable + Copy> StabilizedArena<T> {
    /// Creates a deterministically zero-initialized arena with `capacity` slots.
    pub fn new(capacity: usize) -> Self {
        Self {
            data: vec![T::zeroed(); capacity],
        }
    }

    pub fn len(&self) -> usize {
        self.data.len()
    }

    pub fn is_empty(&self) -> bool {
        self.data.is_empty()
    }

    /// Reads an element from the arena.
    pub fn read(&self, index: usize) -> Option<&T> {
        self.data.get(index)
    }

    /// Writes an element into the arena. Returns `true` if `index` was in bounds.
    pub fn write(&mut self, index: usize, value: T) -> bool {
        if let Some(slot) = self.data.get_mut(index) {
            *slot = value;
            true
        } else {
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_stabilized_arena_zero_init_and_rw() {
        let mut arena: StabilizedArena<u64> = StabilizedArena::new(4);
        assert_eq!(arena.len(), 4);
        assert_eq!(arena.read(0), Some(&0));
        assert_eq!(arena.read(3), Some(&0));
        assert_eq!(arena.read(4), None);

        assert!(arena.write(2, 42));
        assert!(!arena.write(9, 99));
        assert_eq!(arena.read(2), Some(&42));
    }
}
