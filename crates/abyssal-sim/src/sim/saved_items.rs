// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Items that come out of a save one by one: those in the inventories of
//! characters, and luggage on the way to another submarine. They get the
//! state of their components like the items of a loaded submarine.
//!
//! Rules: `docs/specs/save-format.md` §5.9.4; `docs/specs/submarine-format.md`
//! §3.3.

use abyssal_content::prefabs::MapPrefabs;
use abyssal_xml::Element;
use abyssal_xml::values::parse_serialized_bool;

use super::weapons::gid;
use super::weapons::spawn::{self, Saved};
use super::{EntityIndex, Simulation};
use crate::EntityId;
use crate::submarine::{Version, lone_item_record};

impl Simulation {
    /// Creates the item an `<Item>` element describes, without its
    /// contents, at a world position. `version` is that of the document.
    /// `None`: its prefab is unknown.
    pub fn spawn_saved_item(
        &mut self,
        prefabs: &MapPrefabs,
        element: &Element,
        version: Version,
        position: [f32; 2],
        sub: Option<usize>,
    ) -> Option<EntityId> {
        let mut issues = Vec::new();
        let record = lone_item_record(prefabs, element, version, &mut issues);
        for issue in issues {
            tracing::warn!("saved item: {issue}");
        }
        let record = record?;
        let saved = Saved {
            record: &record,
            version,
        };
        let world = self.world_mut();
        let e = spawn::create_saved(world, record.prefab, sub, position, Some(saved))?;
        let id = gid(world, e)?;
        spawn::lay_down(world, e, id, position, sub);
        self.apply_saved_item_state(id, None, element.child("IdCard"));
        if let Some(stats) = &record.item_stats {
            self.load_item_stats(id, stats);
        }
        self.load_growth(id, element);
        let marked = |name: &str| element.attr(name).is_some_and(parse_serialized_bool);
        self.mark_item(
            id,
            marked("orderedtobeignored"),
            marked("markedfordeconstruction"),
        );
        Some(id)
    }

    /// The rest of [`Simulation::spawn_saved_item`], once the contents of
    /// the item are back in it: a circuit box connects them.
    pub fn finish_saved_item(&mut self, id: EntityId, element: &Element) {
        if let Some(el) = element.child("CircuitBox") {
            super::wiring::circuit_box::load_saved(self.world_mut(), id, el);
        }
    }

    /// An entity with this id exists.
    pub fn has_entity(&self, id: EntityId) -> bool {
        self.world().resource::<EntityIndex>().get(id).is_some()
    }
}
