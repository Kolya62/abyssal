// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Inventory probes the automatic item placer needs: "is full" with stacks,
//! prefab probes with a quality, "how many can be put", and the container's
//! "should contain" check.
//!
//! Rules: `docs/specs/inventory.md` §2.4 (is full), §3.5 (prefab probes);
//! `docs/specs/item-containers.md` §4 (prefab containment), §5.1 (slot
//! limits); `docs/specs/initial-supplies.md` §5.2 step 4.3, §7.5, §9.2.

use abyssal_content::prefabs::inventory::InventoryDef;

use super::{Facts, InvId, Inventories, nearly_equal};
use crate::EntityId;

impl Inventories {
    /// *Is full*, taking stacks into account (§2.4): every slot holds items
    /// and its first item's effective stack limit is reached. Unknown
    /// inventories count as full.
    pub fn is_full_with_stacks(&self, f: &dyn Facts, inv: InvId) -> bool {
        let Some(i) = self.get(inv) else {
            return true;
        };
        i.slots.iter().enumerate().all(|(s, stack)| {
            let Some(&first) = stack.first() else {
                return false;
            };
            let Some(def) = f.def(first) else {
                return true;
            };
            stack.len() as i32 >= self.slot_limit(f, def, inv, s)
        })
    }

    /// Does slot `s` take one more item of the prefab (§3.5 without a
    /// condition; quality compared when given), container rules included?
    fn prefab_slot_fits(
        &self,
        f: &dyn Facts,
        def: &InventoryDef,
        inv: InvId,
        s: usize,
        quality: Option<i32>,
    ) -> bool {
        let Some(i) = self.get(inv) else {
            return false;
        };
        let Some(stack) = i.slots.get(s) else {
            return false;
        };
        if let Some(c) = i.container()
            && !c.slot_matches(s, def, &def.tags)
        {
            return false;
        }
        if stack.is_empty() {
            return true;
        }
        let same = stack.iter().all(|&x| {
            f.def(x)
                .is_some_and(|d| d.identifier.eq_ignore_ascii_case(&def.identifier))
                && nearly_equal(f.condition(x), f.max_condition(x))
                && quality.is_none_or(|q| f.quality(x) == q)
        });
        same && (stack.len() as i32) < self.slot_limit(f, def, inv, s)
    }

    /// *Can probably be put* for a prefab with an optional quality (§3.5):
    /// any slot passes.
    pub fn prefab_fits_quality(
        &self,
        f: &dyn Facts,
        def: &InventoryDef,
        inv: InvId,
        quality: Option<i32>,
    ) -> bool {
        let n = self.get(inv).map_or(0, |i| i.slots.len());
        (0..n).any(|s| self.prefab_slot_fits(f, def, inv, s, quality))
    }

    /// *How many can be put* of a prefab, summed over the slots (§3.5,
    /// no condition): an empty slot takes its limit, a stack of the same
    /// full-condition prefab takes the rest, other slots none.
    pub fn how_many_can_be_put(&self, f: &dyn Facts, def: &InventoryDef, inv: InvId) -> i32 {
        let Some(i) = self.get(inv) else {
            return 0;
        };
        (0..i.slots.len())
            .map(|s| {
                if let Some(c) = i.container()
                    && !c.slot_matches(s, def, &def.tags)
                {
                    return 0;
                }
                let limit = self.slot_limit(f, def, inv, s);
                let stack = &i.slots[s];
                if stack.is_empty() {
                    return limit;
                }
                let same = stack.iter().all(|&x| {
                    f.def(x)
                        .is_some_and(|d| d.identifier.eq_ignore_ascii_case(&def.identifier))
                        && nearly_equal(f.condition(x), f.max_condition(x))
                });
                if same {
                    (limit - stack.len() as i32).max(0)
                } else {
                    0
                }
            })
            .sum()
    }

    /// The container can contain the prefab in some slot (IC §4, prefab
    /// version: no dropped rule).
    pub fn prefab_can_be_contained(&self, def: &InventoryDef, inv: InvId) -> bool {
        let Some(i) = self.get(inv) else {
            return false;
        };
        let Some(c) = i.container() else {
            return false;
        };
        (0..i.slots.len()).any(|s| c.slot_matches(s, def, &def.tags))
    }

    /// Quality of the first item of the prefab in the inventory, in slot
    /// order (`initial-supplies.md` §7.5 step 4.2).
    pub fn first_quality_of(&self, f: &dyn Facts, inv: InvId, identifier: &str) -> Option<i32> {
        self.get(inv)?
            .all_items()
            .into_iter()
            .find(|&x| {
                f.def(x)
                    .is_some_and(|d| d.identifier.eq_ignore_ascii_case(identifier))
            })
            .map(|x| f.quality(x))
    }

    /// The container "should contain" the item (`initial-supplies.md` §5.2
    /// step 4.3): some slot accepts it, and the instance's containable
    /// restrictions, when there are any, name its identifier or a tag.
    pub fn should_be_contained(&self, f: &dyn Facts, item: EntityId, inv: InvId) -> bool {
        if !self.is_container(inv) || !self.can_be_contained_anywhere(f, item, inv) {
            return false;
        }
        let Some(c) = self.get(inv).and_then(super::Inventory::container) else {
            return false;
        };
        if c.containable_restrictions.is_empty() {
            return true;
        }
        let Some(def) = f.def(item) else {
            return false;
        };
        c.containable_restrictions.iter().any(|r| {
            r.eq_ignore_ascii_case(&def.identifier)
                || f.tags(item).iter().any(|t| t.eq_ignore_ascii_case(r))
        })
    }
}
