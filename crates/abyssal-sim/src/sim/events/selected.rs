// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! A map enumerated in the slot order of the original's dictionary: the
//! selected events per event set.
//!
//! Rules: `docs/specs/events.md` §3 (correction from
//! `docs/specs/level-creatures.md` §3.10): removing a key frees its slot,
//! the next new key takes the most recently freed slot (LIFO), adding to
//! an existing key never moves it, clearing resets every slot.

/// Slot-ordered map.
#[derive(Debug, Clone)]
pub struct SlotMap<K, V> {
    slots: Vec<Option<(K, V)>>,
    free: Vec<usize>,
}

impl<K, V> Default for SlotMap<K, V> {
    fn default() -> Self {
        Self {
            slots: Vec::new(),
            free: Vec::new(),
        }
    }
}

impl<K: PartialEq, V> SlotMap<K, V> {
    /// The value of a key.
    pub fn get_mut(&mut self, key: &K) -> Option<&mut V> {
        self.slots
            .iter_mut()
            .flatten()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v)
    }

    /// The value of a key, inserted with `make` when missing (a new key
    /// takes the most recently freed slot).
    pub fn entry_or_insert_with(&mut self, key: K, make: impl FnOnce() -> V) -> &mut V {
        let index = match self
            .slots
            .iter()
            .position(|s| s.as_ref().is_some_and(|(k, _)| *k == key))
        {
            Some(i) => i,
            None => {
                let slot = Some((key, make()));
                match self.free.pop() {
                    Some(i) => {
                        self.slots[i] = slot;
                        i
                    }
                    None => {
                        self.slots.push(slot);
                        self.slots.len() - 1
                    }
                }
            }
        };
        match &mut self.slots[index] {
            Some((_, v)) => v,
            None => unreachable!("the slot was just filled"),
        }
    }

    /// Removes a key; its slot becomes free.
    pub fn remove(&mut self, key: &K) -> Option<V> {
        let i = self
            .slots
            .iter()
            .position(|s| s.as_ref().is_some_and(|(k, _)| k == key))?;
        self.free.push(i);
        self.slots[i].take().map(|(_, v)| v)
    }

    /// Removes everything and resets the slots.
    pub fn clear(&mut self) {
        self.slots.clear();
        self.free.clear();
    }

    /// Entries in slot order, to change the values.
    pub fn iter_mut(&mut self) -> impl Iterator<Item = (&K, &mut V)> {
        self.slots.iter_mut().flatten().map(|(k, v)| (&*k, v))
    }

    /// Entries in slot order.
    pub fn iter(&self) -> impl Iterator<Item = (&K, &V)> {
        self.slots.iter().flatten().map(|(k, v)| (k, v))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(m: &SlotMap<&'static str, u32>) -> Vec<&'static str> {
        m.iter().map(|(k, _)| *k).collect()
    }

    #[test]
    fn freed_slots_are_reused_last_in_first_out() {
        let mut m = SlotMap::default();
        for k in ["a", "b", "c", "d"] {
            m.entry_or_insert_with(k, || 0);
        }
        // a's re-creation yields nothing: its slot is freed …
        m.remove(&"a");
        m.remove(&"c");
        // … and the next new keys take c's, then a's slot.
        m.entry_or_insert_with("e", || 0);
        m.entry_or_insert_with("f", || 0);
        assert_eq!(keys(&m), ["f", "b", "e", "d"]);
        // Adding to an existing key does not move it.
        *m.entry_or_insert_with("b", || 0) += 1;
        assert_eq!(keys(&m), ["f", "b", "e", "d"]);
        // Re-adding a removed key at once keeps its place.
        m.remove(&"e");
        m.entry_or_insert_with("e", || 0);
        assert_eq!(keys(&m), ["f", "b", "e", "d"]);
        m.clear();
        m.entry_or_insert_with("z", || 0);
        assert_eq!(keys(&m), ["z"]);
    }
}
