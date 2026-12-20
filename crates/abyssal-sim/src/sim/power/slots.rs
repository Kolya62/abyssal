// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! An insertion-ordered collection with the original runtime's hash-table
//! slot reuse: enumeration visits slots in order, a removal frees its slot
//! and the next insertion takes the most recently freed slot.
//! Rules: `docs/specs/power.md` §2.1 (wire sets), §2.5 (grid registry,
//! changed set).

/// A slot list with a LIFO free list.
#[derive(Debug, Clone)]
pub struct SlotList<T> {
    slots: Vec<Option<T>>,
    free: Vec<usize>,
}

impl<T> Default for SlotList<T> {
    fn default() -> Self {
        Self {
            slots: Vec::new(),
            free: Vec::new(),
        }
    }
}

impl<T: Copy + PartialEq> SlotList<T> {
    /// Inserts `value` into the most recently freed slot or a new one;
    /// returns the slot.
    pub fn insert(&mut self, value: T) -> usize {
        if let Some(slot) = self.free.pop() {
            self.slots[slot] = Some(value);
            slot
        } else {
            self.slots.push(Some(value));
            self.slots.len() - 1
        }
    }

    /// Frees `slot` (no-op if it is already free).
    pub fn remove_slot(&mut self, slot: usize) {
        if let Some(s) = self.slots.get_mut(slot)
            && s.take().is_some()
        {
            self.free.push(slot);
        }
    }

    /// Removes `value` if present; returns whether it was.
    pub fn remove(&mut self, value: T) -> bool {
        match self.position(value) {
            Some(slot) => {
                self.remove_slot(slot);
                true
            }
            None => false,
        }
    }

    /// The slot holding `value`.
    pub fn position(&self, value: T) -> Option<usize> {
        self.slots.iter().position(|s| *s == Some(value))
    }

    /// True if `value` is present.
    pub fn contains(&self, value: T) -> bool {
        self.position(value).is_some()
    }

    /// Inserts `value` unless present (set semantics); returns whether it
    /// was inserted.
    pub fn insert_unique(&mut self, value: T) -> bool {
        if self.contains(value) {
            false
        } else {
            self.insert(value);
            true
        }
    }

    /// Values in slot order.
    pub fn iter(&self) -> impl Iterator<Item = T> + '_ {
        self.slots.iter().filter_map(|s| *s)
    }

    /// Number of values.
    pub fn len(&self) -> usize {
        self.slots.len() - self.free.len()
    }

    /// True when empty.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Removes everything and resets the slot order.
    pub fn clear(&mut self) {
        self.slots.clear();
        self.free.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn freed_slots_are_reused_last_freed_first() {
        let mut s = SlotList::default();
        for v in [10, 20, 30, 40] {
            s.insert(v);
        }
        s.remove(20);
        s.remove(40);
        assert_eq!(s.iter().collect::<Vec<_>>(), vec![10, 30]);
        // 40's slot (3) was freed last, so 50 goes there, 60 into 20's.
        s.insert(50);
        s.insert(60);
        assert_eq!(s.iter().collect::<Vec<_>>(), vec![10, 60, 30, 50]);
        s.insert(70);
        assert_eq!(s.len(), 5);
        s.clear();
        assert!(s.is_empty());
        s.insert(1);
        assert_eq!(s.iter().collect::<Vec<_>>(), vec![1]);
    }
}
