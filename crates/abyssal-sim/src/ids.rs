// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Entity ids: the 16-bit id space, the registry of taken ids and the remap
//! of file ids. Compatibility-critical: the multiplayer protocol and saves
//! refer to entities by these ids.
//!
//! Rules: `docs/specs/submarine-format.md` §4.

use abyssal_core::collections::HashMap;
use std::collections::BTreeSet;

/// Where [`EntityIds::far_free`] begins.
const FAR: u16 = 65_000;

/// A 16-bit entity id. 0 means "no entity".
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct EntityId(pub u16);

impl EntityId {
    /// "No entity".
    pub const NULL: Self = Self(0);
    /// The entity spawner.
    pub const SPAWNER: Self = Self(65_535);
    /// The respawn manager.
    pub const RESPAWN_MANAGER: Self = Self(65_534);
    /// The dummy entity.
    pub const DUMMY: Self = Self(65_533);
    /// The first submarine's entity; the n-th loaded sub gets this − n.
    pub const FIRST_SUBMARINE: Self = Self(65_532);
    /// The largest id of an ordinary entity.
    pub const MAX_REGULAR: u16 = 65_531;

    /// True for the null id.
    pub fn is_null(self) -> bool {
        self.0 == 0
    }
}

/// Why an id could not be taken.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum IdError {
    /// The id is already used by another entity.
    #[error("ID {0} is taken")]
    Taken(u16),
    /// No free id is left.
    #[error("maximum amount of entities ({}) exceeded", EntityId::MAX_REGULAR)]
    Exhausted,
    /// Two children of one entity list carry the same `ID`.
    #[error("duplicate ID: {0}")]
    Duplicate(i64),
}

/// Which ids are taken, and which of them belong to submarine entities.
#[derive(Debug, Clone, Default)]
pub struct EntityIds {
    taken: BTreeSet<u16>,
    submarines: BTreeSet<u16>,
    /// Every id from 1 up to here (exclusive) is taken: a level has
    /// thousands, and everything created during a round asks for the first
    /// free one.
    full_below: u16,
    /// The id the next entity must get (a multiplayer client creates what
    /// the server names).
    given: Option<EntityId>,
    /// The next entity list starts above this id, whatever is taken.
    room: u16,
}

impl EntityIds {
    /// An empty registry (nothing loaded, as after unloading a round).
    pub fn new() -> Self {
        Self::default()
    }

    /// Number of taken ids.
    pub fn len(&self) -> usize {
        self.taken.len()
    }

    /// True if no id is taken.
    pub fn is_empty(&self) -> bool {
        self.taken.is_empty()
    }

    /// True if `id` is taken.
    pub fn contains(&self, id: EntityId) -> bool {
        self.taken.contains(&id.0)
    }

    /// Takes a specific id.
    pub fn take(&mut self, id: EntityId) -> Result<EntityId, IdError> {
        if id.is_null() || !self.taken.insert(id.0) {
            return Err(IdError::Taken(id.0));
        }
        Ok(id)
    }

    /// Sets (or clears) the id the next entity gets instead of a free one.
    pub fn give(&mut self, id: Option<EntityId>) {
        self.given = id;
    }

    /// The id waiting for the next entity.
    pub fn given(&self) -> Option<EntityId> {
        self.given
    }

    /// Takes the first free id searching upward from `from` (stopping below
    /// the submarine range), as an entity without a mapped id gets at
    /// creation (§4.4).
    pub fn take_first_free(&mut self, from: u16) -> Result<EntityId, IdError> {
        if let Some(id) = self.given.take() {
            return self.take(id);
        }
        let lowest = from.max(1);
        let start = lowest.max(self.full_below);
        let mut candidate = start;
        for &used in self.taken.range(start..) {
            if used != candidate {
                break;
            }
            candidate = candidate.checked_add(1).ok_or(IdError::Exhausted)?;
        }
        if candidate > EntityId::MAX_REGULAR {
            return Err(IdError::Exhausted);
        }
        self.taken.insert(candidate);
        if lowest <= self.full_below.max(1) {
            self.full_below = candidate + 1;
        }
        Ok(EntityId(candidate))
    }

    /// The highest free id that is far from everything: from 65 000 down. Submarines count down from
    /// 65 532, everything else up from 1.
    #[must_use]
    pub fn far_free(&self) -> Option<EntityId> {
        (1..=FAR)
            .rev()
            .find(|id| !self.taken.contains(id))
            .map(EntityId)
    }

    /// Frees an id (entity removed, or a temporary entity such as a breach
    /// gap that frees its id at once).
    pub fn free(&mut self, id: EntityId) {
        self.taken.remove(&id.0);
        self.full_below = self.full_below.min(id.0);
        self.submarines.remove(&id.0);
    }

    /// Takes the id of a new submarine entity: 65 532 − (subs loaded) (§4.1).
    pub fn take_submarine(&mut self) -> Result<EntityId, IdError> {
        let n = u16::try_from(self.submarines.len()).map_err(|_| IdError::Exhausted)?;
        let id = EntityId(
            EntityId::FIRST_SUBMARINE
                .0
                .checked_sub(n)
                .ok_or(IdError::Exhausted)?,
        );
        self.take(id)?;
        self.submarines.insert(id.0);
        Ok(id)
    }

    /// Leaves room for entities up to `last` that come later: the next entity
    /// lists start above it. A multiplayer client loads the respawn shuttle
    /// before it creates what the server's missions brought, but the server
    /// had that first (`net-missions.md` §3).
    pub fn leave_room(&mut self, last: EntityId) {
        self.room = last.0.min(EntityId::MAX_REGULAR);
    }

    /// The offset for the next entity list: 1 + the largest id of an
    /// existing entity, ignoring submarine entities and the reserved ids
    /// above them (§4.3).
    pub fn next_offset(&self) -> u16 {
        self.taken
            .iter()
            .rev()
            .find(|id| **id <= EntityId::MAX_REGULAR && !self.submarines.contains(id))
            .map_or(0, |max| *max)
            .max(self.room)
            .saturating_add(1)
    }
}

/// Maps the `ID`s of one entity list (a sub root, a linked sub, an outpost
/// module) to runtime ids (§4.2).
#[derive(Debug, Clone)]
pub struct IdRemap {
    map: HashMap<i64, u16>,
    max: u16,
    discard: bool,
    same: bool,
}

impl IdRemap {
    /// Builds the remap from the `ID` values of every direct child (`None`
    /// for a child without a readable `ID`) and the offset. A duplicate
    /// positive value is an error that aborts the whole load.
    pub fn new(ids: impl IntoIterator<Item = Option<i64>>, offset: u16) -> Result<Self, IdError> {
        let mut values = Vec::new();
        let mut any_child = false;
        for id in ids {
            any_child = true;
            if let Some(v) = id.filter(|v| *v > 0) {
                values.push(v);
            }
        }
        values.sort_unstable();
        if let Some(w) = values.windows(2).find(|w| w[0] == w[1]) {
            return Err(IdError::Duplicate(w[0]));
        }
        let map: HashMap<i64, u16> = values
            .iter()
            .enumerate()
            // Matches original behaviour: the result is truncated to 16 bits.
            .map(|(k, v)| (*v, (usize::from(offset) + k) as u16))
            .collect();
        let max = if !any_child {
            offset
        } else if values.is_empty() {
            // Matches original behaviour: children without positive ids
            // leave the maximum at 0.
            0
        } else {
            (usize::from(offset) + values.len() - 1) as u16
        };
        Ok(Self {
            map,
            max,
            discard: false,
            same: false,
        })
    }

    /// A remap that maps everything to "unmapped" (negative offset, used for
    /// outpost hallways).
    pub fn discarding() -> Self {
        Self {
            map: HashMap::default(),
            max: 0,
            discard: true,
            same: false,
        }
    }

    /// For a list whose ids are the runtime ids already.
    pub fn same() -> Self {
        Self {
            map: HashMap::default(),
            max: 0,
            discard: false,
            same: true,
        }
    }

    /// The runtime id for a file id; [`EntityId::NULL`] if unmapped.
    pub fn get(&self, file_id: i64) -> EntityId {
        if self.discard {
            return EntityId::NULL;
        }
        if self.same {
            return u16::try_from(file_id).map_or(EntityId::NULL, EntityId);
        }
        self.map
            .get(&file_id)
            .copied()
            .map_or(EntityId::NULL, EntityId)
    }

    /// The id after the current maximum, incremented on every call (linked
    /// sub placeholders, §3.7).
    pub fn next_after_max(&mut self) -> EntityId {
        self.max = self.max.wrapping_add(1);
        EntityId(self.max)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remap_compacts_and_keeps_order() {
        let remap = IdRemap::new([Some(5), Some(9), Some(7)], 1).unwrap();
        assert_eq!(remap.get(5), EntityId(1));
        assert_eq!(remap.get(7), EntityId(2));
        assert_eq!(remap.get(9), EntityId(3));
        assert_eq!(remap.get(6), EntityId::NULL);
        assert_eq!(remap.get(0), EntityId::NULL);
    }

    #[test]
    fn the_first_free_id_is_found_whatever_was_taken_and_freed() {
        let mut ids = EntityIds::new();
        let mut state = 7u32;
        let mut random = |below: u32| {
            state = state.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            ((state >> 16) % below) as u16
        };
        for _ in 0..4000 {
            let id = 1 + random(300);
            match random(4) {
                0 => ids.free(EntityId(id)),
                1 => {
                    let _ = ids.take(EntityId(id));
                }
                n => {
                    let from = if n == 2 { 0 } else { id };
                    let first = (from.max(1)..).find(|&i| !ids.contains(EntityId(i)));
                    assert_eq!(ids.take_first_free(from).ok().map(|i| i.0), first);
                }
            }
        }
    }

    #[test]
    fn duplicate_ids_fail() {
        assert_eq!(
            IdRemap::new([Some(3), Some(3)], 1).unwrap_err(),
            IdError::Duplicate(3)
        );
    }

    #[test]
    fn maximum_quirks() {
        let mut r = IdRemap::new([Some(10), None, Some(20)], 100).unwrap();
        assert_eq!(r.next_after_max(), EntityId(102));
        assert_eq!(r.next_after_max(), EntityId(103));
        let mut empty = IdRemap::new([], 7).unwrap();
        assert_eq!(empty.next_after_max(), EntityId(8));
        let mut no_ids = IdRemap::new([None, Some(-3)], 7).unwrap();
        assert_eq!(no_ids.next_after_max(), EntityId(1));
        assert_eq!(IdRemap::discarding().get(1), EntityId::NULL);
    }

    #[test]
    fn registry_offsets_and_submarines() {
        let mut ids = EntityIds::new();
        assert_eq!(ids.next_offset(), 1);
        assert_eq!(ids.take_submarine().unwrap(), EntityId(65_532));
        assert_eq!(ids.next_offset(), 1);
        for i in 1..=10 {
            ids.take(EntityId(i)).unwrap();
        }
        assert_eq!(ids.take_submarine().unwrap(), EntityId(65_531));
        assert_eq!(ids.next_offset(), 11);
        assert_eq!(ids.take(EntityId(3)), Err(IdError::Taken(3)));
        ids.free(EntityId(4));
        assert_eq!(ids.take_first_free(1).unwrap(), EntityId(4));
        assert_eq!(ids.take_first_free(1).unwrap(), EntityId(11));
        assert_eq!(ids.take_first_free(20).unwrap(), EntityId(20));
        // Room for what comes later moves only the lists.
        ids.leave_room(EntityId(40));
        assert_eq!(ids.next_offset(), 41);
        assert_eq!(ids.take_first_free(1).unwrap(), EntityId(12));
        ids.leave_room(EntityId(5));
        assert_eq!(ids.next_offset(), 21);
    }
}
