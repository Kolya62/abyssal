// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Generational arenas and typed handles: bodies, fixtures, contacts and
//! joints live in arenas and refer to each other by handle instead of by
//! pointer (ADR 0012). A stale handle (its slot was freed or reused) is
//! detected by the generation and never aliases a newer object.

use std::marker::PhantomData;

/// A slot index plus the generation it was issued for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct Index {
    pub(crate) index: u32,
    pub(crate) generation: u32,
}

impl Index {
    pub(crate) const INVALID: Index = Index {
        index: u32::MAX,
        generation: u32::MAX,
    };
}

macro_rules! handle_type {
    ($(#[$meta:meta])* $name:ident) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub struct $name(pub(crate) Index);

        impl Default for $name {
            /// An invalid handle.
            fn default() -> Self {
                $name(Index::INVALID)
            }
        }

        impl $name {
            /// The slot index (stable while the object lives; reused afterwards).
            pub fn index(self) -> u32 {
                self.0.index
            }

            /// The slot generation.
            pub fn generation(self) -> u32 {
                self.0.generation
            }
        }

        impl From<Index> for $name {
            fn from(i: Index) -> Self {
                $name(i)
            }
        }

        impl From<$name> for Index {
            fn from(h: $name) -> Self {
                h.0
            }
        }
    };
}

handle_type!(
    /// Handle of a body.
    BodyHandle
);
handle_type!(
    /// Handle of a fixture.
    FixtureHandle
);
handle_type!(
    /// Handle of a contact. Contacts come and go every step; handles of
    /// destroyed contacts are detected as stale.
    ContactHandle
);
handle_type!(
    /// Handle of a joint.
    JointHandle
);

#[derive(Clone, Debug)]
struct Slot<T> {
    generation: u32,
    value: Option<T>,
}

/// A generational arena keyed by the handle type `H`. Freed slots are reused
/// last-freed-first; the order of slots never affects simulation results
/// (the world keeps its own ordered lists).
#[derive(Clone, Debug)]
pub(crate) struct Arena<T, H> {
    slots: Vec<Slot<T>>,
    free: Vec<u32>,
    len: usize,
    _handle: PhantomData<H>,
}

impl<T, H> Default for Arena<T, H> {
    fn default() -> Self {
        Arena {
            slots: Vec::new(),
            free: Vec::new(),
            len: 0,
            _handle: PhantomData,
        }
    }
}

impl<T, H: Copy + From<Index> + Into<Index>> Arena<T, H> {
    pub(crate) fn insert(&mut self, value: T) -> H {
        self.len += 1;
        if let Some(index) = self.free.pop() {
            let slot = &mut self.slots[index as usize];
            slot.value = Some(value);
            H::from(Index {
                index,
                generation: slot.generation,
            })
        } else {
            let index = self.slots.len() as u32;
            self.slots.push(Slot {
                generation: 0,
                value: Some(value),
            });
            H::from(Index {
                index,
                generation: 0,
            })
        }
    }

    pub(crate) fn remove(&mut self, handle: H) -> Option<T> {
        let i: Index = handle.into();
        let slot = self.slots.get_mut(i.index as usize)?;
        if slot.generation != i.generation || slot.value.is_none() {
            return None;
        }
        let value = slot.value.take();
        slot.generation = slot.generation.wrapping_add(1);
        self.free.push(i.index);
        self.len -= 1;
        value
    }

    pub(crate) fn get(&self, handle: H) -> Option<&T> {
        let i: Index = handle.into();
        let slot = self.slots.get(i.index as usize)?;
        if slot.generation != i.generation {
            return None;
        }
        slot.value.as_ref()
    }

    pub(crate) fn get_mut(&mut self, handle: H) -> Option<&mut T> {
        let i: Index = handle.into();
        let slot = self.slots.get_mut(i.index as usize)?;
        if slot.generation != i.generation {
            return None;
        }
        slot.value.as_mut()
    }

    pub(crate) fn contains(&self, handle: H) -> bool {
        self.get(handle).is_some()
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.len
    }
}

impl<T, H: Copy + From<Index> + Into<Index>> std::ops::Index<H> for Arena<T, H> {
    type Output = T;

    /// Internal access with a handle the world itself stored; a stale handle
    /// here is a bug in the world's bookkeeping, not bad input.
    fn index(&self, handle: H) -> &T {
        match self.get(handle) {
            Some(v) => v,
            None => panic!("stale handle in physics world bookkeeping"),
        }
    }
}

impl<T, H: Copy + From<Index> + Into<Index>> std::ops::IndexMut<H> for Arena<T, H> {
    fn index_mut(&mut self, handle: H) -> &mut T {
        match self.get_mut(handle) {
            Some(v) => v,
            None => panic!("stale handle in physics world bookkeeping"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stale_handles_are_detected() {
        let mut a: Arena<u32, BodyHandle> = Arena::default();
        let h1 = a.insert(1);
        let h2 = a.insert(2);
        assert_eq!(a.remove(h1), Some(1));
        assert!(a.get(h1).is_none());
        let h3 = a.insert(3);
        assert_eq!(h3.index(), h1.index());
        assert_ne!(h3, h1);
        assert!(a.get(h1).is_none());
        assert_eq!(a[h3], 3);
        assert_eq!(a[h2], 2);
        assert_eq!(a.len(), 2);
        assert!(a.remove(h1).is_none());
        assert!(!a.contains(BodyHandle::default()));
    }
}
