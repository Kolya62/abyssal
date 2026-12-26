// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What is selected, in the order the original goes through it.
//! Rules: `docs/specs/sub-editor/02-entity-editing.md` §1.5.

/// An ordered set. Who is added takes the place of the one that was removed last, if there is such a place, else the
/// next one at the end. The first in this order shows its panel and its handles.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Selection<T> {
    places: Vec<Option<T>>,
    /// Empty places, the newest last.
    free: Vec<usize>,
}

impl<T> Default for Selection<T> {
    fn default() -> Self {
        Self {
            places: Vec::new(),
            free: Vec::new(),
        }
    }
}

impl<T: Copy + PartialEq> Selection<T> {
    /// All that is selected.
    pub fn iter(&self) -> impl Iterator<Item = T> + '_ {
        self.places.iter().filter_map(|p| *p)
    }

    /// How many there are.
    #[must_use]
    pub fn len(&self) -> usize {
        self.places.len() - self.free.len()
    }

    /// Whether nothing is selected.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Whether this one is selected.
    #[must_use]
    pub fn contains(&self, one: T) -> bool {
        self.iter().any(|o| o == one)
    }

    /// Adds one; `false`: it was selected already.
    pub fn add(&mut self, one: T) -> bool {
        if self.contains(one) {
            return false;
        }
        match self.free.pop() {
            Some(place) => self.places[place] = Some(one),
            None => self.places.push(Some(one)),
        }
        true
    }

    /// Takes one out; `false`: it was not selected.
    pub fn remove(&mut self, one: T) -> bool {
        let Some(place) = self.places.iter().position(|p| *p == Some(one)) else {
            return false;
        };
        self.places[place] = None;
        self.free.push(place);
        true
    }

    /// Adds it, or takes it out.
    pub fn toggle(&mut self, one: T) {
        if !self.remove(one) {
            self.add(one);
        }
    }

    /// Nothing is selected.
    pub fn clear(&mut self) {
        self.places.clear();
        self.free.clear();
    }
}

impl<T: Copy + PartialEq> FromIterator<T> for Selection<T> {
    fn from_iter<I: IntoIterator<Item = T>>(all: I) -> Self {
        let mut selection = Self::default();
        for one in all {
            selection.add(one);
        }
        selection
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn order(of: &Selection<u8>) -> Vec<u8> {
        of.iter().collect()
    }

    #[test]
    fn who_comes_later_takes_the_newest_empty_place() {
        let mut s: Selection<u8> = [1, 2, 3, 4].into_iter().collect();
        assert!(s.remove(1) && s.remove(3) && !s.remove(9));
        assert_eq!((order(&s), s.len()), (vec![2, 4], 2));
        assert!(s.add(5));
        assert_eq!(order(&s), [2, 5, 4]);
        assert!(s.add(6) && s.add(7) && !s.add(6));
        assert_eq!(order(&s), [6, 2, 5, 4, 7]);
        s.toggle(2);
        s.toggle(8);
        assert_eq!(order(&s), [6, 8, 5, 4, 7]);
        s.clear();
        assert!(s.is_empty() && !s.contains(6));
        s.add(9);
        assert_eq!(order(&s), [9]);
    }
}
