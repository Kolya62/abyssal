// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The ECS world as conditionals see it.
//! Rules: `docs/specs/conditionals.md` §4 (what one comparison reads),
//! `docs/specs/status-effects.md` §5.7 (container owners).

use abyssal_content::characters::LimbType;
use abyssal_content::status_effects::{ConditionalEnv, InventoryOwner, PropRead, TargetKind};
use bevy_ecs::prelude::World;

use super::target::{self, Target};
use super::{EffectLists, props};
use crate::sim::EntityIndex;
use crate::sim::characters::health::{AfflictionRegistry, Healths};
use crate::sim::characters::{Character, Ragdoll};
use crate::sim::components::{GameId, ItemRef};
use crate::sim::inventory::{Inventories, Placements};

/// Conditional evaluation over the world.
pub(crate) struct WorldEnv<'w> {
    pub world: &'w World,
}

impl WorldEnv<'_> {
    fn store(&self) -> Option<&Inventories> {
        self.world.get_resource::<Inventories>()
    }
}

impl ConditionalEnv for WorldEnv<'_> {
    type T = Target;

    fn kind(&self, t: Target) -> TargetKind {
        match t {
            Target::Character(_) => TargetKind::Character,
            Target::Limb(..) => TargetKind::Limb,
            Target::Item(_) => TargetKind::Item,
            Target::Component(..) => TargetKind::Component,
            Target::Structure(_) => TargetKind::Structure,
            Target::Hull(_) => TargetKind::Other,
        }
    }

    fn character_of(&self, t: Target) -> Option<Target> {
        t.character().map(Target::Character)
    }

    fn affliction_exists(&self, id: &str) -> bool {
        self.world
            .get_resource::<AfflictionRegistry>()
            .is_some_and(|r| r.0.index(id).is_some())
    }

    fn affliction_strength(&self, character: Target, id: &str) -> Option<f32> {
        let e = character.character()?;
        let cid = self.world.get::<Character>(e)?.id;
        let h = self.world.get_resource::<Healths>()?.0.get(&cid)?;
        let reg = &self.world.get_resource::<AfflictionRegistry>()?.0;
        let prefab = reg.index(id)?;
        Some(
            h.afflictions()
                .find(|(a, _)| a.prefab == prefab)
                .map_or(0.0, |(a, _)| a.strength),
        )
    }

    fn property(&self, t: Target, name: &str) -> Option<PropRead> {
        props::read(self.world, t, name).map(|v| v.to_read())
    }

    fn ragdoll_property(&self, character: Target, name: &str) -> Option<PropRead> {
        let rd = self.world.get::<Ragdoll>(character.character()?)?;
        match name {
            "onground" => Some(PropRead::Bool(rd.on_ground)),
            "inwater" => Some(PropRead::Bool(rd.in_water)),
            _ => None,
        }
    }

    fn skill_level(&self, t: Target, skill: &str) -> f32 {
        // The effective skill level (`character-info.md` §4.5).
        t.character()
            .map_or(0.0, |c| crate::sim::info::skill_level(self.world, c, skill))
    }

    fn species_has_tag(&self, character: Target, tag: &str) -> bool {
        let Some(e) = character.character() else {
            return false;
        };
        let Some(ch) = self.world.get::<Character>(e) else {
            return false;
        };
        super::species_has_tag(self.world, &ch.species, tag)
    }

    fn item_has_tag(&self, item: Target, tag: &str) -> bool {
        let Some(e) = item.item() else {
            return false;
        };
        let Some(id) = self.world.get::<GameId>(e).map(|g| g.0) else {
            return false;
        };
        if let Some(p) = self
            .world
            .get_resource::<Placements>()
            .and_then(|p| p.0.get(&id))
            && p.tags.iter().any(|t| t.eq_ignore_ascii_case(tag))
        {
            return true;
        }
        props::prefab_tags(self.world, e)
            .iter()
            .any(|t| t.eq_ignore_ascii_case(tag))
    }

    fn has_status_tag(&self, t: Target, tag: &str) -> bool {
        let Some(lists) = self.world.get_resource::<EffectLists>() else {
            return false;
        };
        lists
            .duration
            .iter()
            .any(|d| d.targets.contains(&t) && d.effect.def.tags.iter().any(|g| g == tag))
            || lists
                .delayed
                .iter()
                .any(|d| d.targets.contains(&t) && d.effect.def.tags.iter().any(|g| g == tag))
    }

    fn display_name(&self, t: Target) -> Option<String> {
        match t {
            Target::Item(e) => {
                let prefab = self.world.get::<ItemRef>(e)?.prefab;
                // Item names are localised in the original; the prefab's
                // `name` attribute stands in until texts are wired in.
                self.world
                    .get_resource::<props::PrefabAttributes>()?
                    .items
                    .get(prefab)?
                    .iter()
                    .find(|(k, _)| k.eq_ignore_ascii_case("name"))
                    .map(|(_, v)| v.clone())
            }
            Target::Component(e, k) => target::component_name(self.world, e, k),
            Target::Character(e) => self.world.get::<Character>(e).map(|c| c.species.clone()),
            Target::Limb(..) => None,
            Target::Hull(_) => Some("Hull".to_owned()),
            Target::Structure(_) => None,
        }
    }

    fn specifier_tags(&self, _: Target) -> Option<Vec<String>> {
        // Characters have no info (head presets) yet.
        None
    }

    fn species_name(&self, character: Target) -> String {
        character
            .character()
            .and_then(|e| self.world.get::<Character>(e))
            .map(|c| c.species.clone())
            .unwrap_or_default()
    }

    fn species_group(&self, character: Target) -> String {
        character
            .character()
            .and_then(|e| self.world.get::<Character>(e))
            .map(|c| super::species_group(self.world, &c.species))
            .unwrap_or_default()
    }

    fn limb_type(&self, t: Target) -> Option<LimbType> {
        let Target::Limb(e, k) = t else {
            return None;
        };
        Some(
            self.world
                .get::<Ragdoll>(e)?
                .limbs
                .get(k as usize)?
                .limb_type,
        )
    }

    fn world_hostility(&self) -> Option<i64> {
        crate::sim::difficulty::rules(self.world).hostility
    }

    fn level_difficulty(&self) -> Option<f32> {
        crate::sim::difficulty::rules(self.world).level_difficulty
    }

    fn contained_items(&self, t: Target) -> Vec<Target> {
        let mut out = Vec::new();
        match t {
            Target::Item(e) | Target::Component(e, _) => {
                let mut items = Vec::new();
                target::contained_items(self.world, e, false, &mut items);
                out.extend(items.into_iter().map(Target::Item));
            }
            Target::Character(e) => {
                out.extend(
                    target::character_items(self.world, e)
                        .into_iter()
                        .map(Target::Item),
                );
            }
            _ => {}
        }
        out
    }

    fn item_of(&self, t: Target) -> Option<Target> {
        t.item().map(Target::Item)
    }

    fn component_name(&self, t: Target) -> Option<String> {
        match t {
            Target::Component(e, k) => target::component_name(self.world, e, k),
            _ => None,
        }
    }

    fn inventory_owner(&self, item: Target) -> InventoryOwner<Target> {
        let Some(e) = item.item() else {
            return InventoryOwner::Other;
        };
        let Some(id) = self.world.get::<GameId>(e).map(|g| g.0) else {
            return InventoryOwner::Other;
        };
        let Some(store) = self.store() else {
            return InventoryOwner::NoInventory;
        };
        let Some(inv) = store.parent(id).and_then(|p| store.get(p)) else {
            return InventoryOwner::NoInventory;
        };
        let index = self.world.resource::<EntityIndex>();
        if let Some(c) = inv.owner_character().and_then(|c| index.get(c)) {
            InventoryOwner::Character(Target::Character(c))
        } else if let Some(i) = inv.owner_item().and_then(|i| index.get(i)) {
            InventoryOwner::Item(Target::Item(i))
        } else {
            InventoryOwner::Other
        }
    }

    fn container_item(&self, item: Target) -> Option<Target> {
        target::container_item(self.world, item.item()?).map(Target::Item)
    }

    fn property_objects(&self, item: Target) -> Vec<Target> {
        let mut out = Vec::new();
        if let Some(e) = item.item() {
            target::property_objects(self.world, e, &mut out);
        }
        out
    }

    fn components_named(&self, item: Target, name: &str) -> Vec<Target> {
        let Some(e) = item.item() else {
            return Vec::new();
        };
        (0..target::component_count(self.world, e) as u16)
            .filter(|&k| target::component_name(self.world, e, k).as_deref() == Some(name))
            .map(|k| Target::Component(e, k))
            .collect()
    }

    fn report(&self, message: &str) {
        tracing::debug!("conditional: {message}");
    }
}
