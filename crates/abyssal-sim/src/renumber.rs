// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Another number for a loaded entity, before the simulation is made of the records.
//!
//! An item that is exchanged when a multiplayer round begins gets a number of its own: the server
//! tells its clients "this one has become that one" (`docs/specs/net-pvp.md` §5.1). Both sides load
//! the new item in the place of the old one, so that nothing that is loaded after it moves, and give
//! it the number afterwards.

use crate::entities::{EntityKind, Item, MapEntity};
use crate::sim::walls::Ids;
use crate::{EntityId, Simulation, World};

impl World {
    /// Gives the entity `old` of submarine `sub` and everything that refers to it the number `new`,
    /// which must be free. The old number stays taken: nobody else may get it, because whoever has
    /// not heard of the exchange still means the old thing by it. False: there is no such entity, or
    /// the number is taken.
    pub fn renumber(&mut self, sub: usize, old: EntityId, new: EntityId) -> bool {
        let Some(s) = self.submarines.get_mut(sub) else {
            return false;
        };
        if s.entity(old).is_none() || self.ids.take(new).is_err() {
            return false;
        }
        let put = |id: &mut EntityId| {
            if *id == old {
                *id = new;
            }
        };
        for s in &mut self.submarines {
            s.entities.iter_mut().for_each(|e| entity(e, &put));
            s.hull_decals.iter_mut().for_each(|(id, _)| put(id));
            if let Some((theirs, ours)) = &mut s.docked_at_load {
                put(theirs);
                put(ours);
            }
        }
        true
    }
}

impl Simulation {
    /// Lets others have these numbers, which belong to nothing any more ([`World::renumber`]).
    pub fn free_ids(&mut self, ids: &[EntityId]) {
        let mut taken = self.world_mut().resource_mut::<Ids>();
        ids.iter().for_each(|&id| taken.0.free(id));
    }
}

fn entity(e: &mut MapEntity, put: &dyn Fn(&mut EntityId)) {
    put(&mut e.id);
    e.links.iter_mut().for_each(put);
    match &mut e.kind {
        EntityKind::Item(i) => item(i, put),
        EntityKind::WayPoint(w) => {
            w.ladder.iter_mut().for_each(put);
            w.gap.iter_mut().for_each(put);
        }
        EntityKind::LinkedSub(l) => {
            l.linked_to.iter_mut().for_each(put);
            l.original_linked_to.iter_mut().for_each(put);
        }
        EntityKind::Hull(h) => {
            { h.ballast_flora.iter_mut() }
                .flat_map(|f| &mut f.ids)
                .for_each(|(_, id)| put(id));
        }
        EntityKind::Structure(_) | EntityKind::Gap(_) => {}
    }
}

fn item(i: &mut Item, put: &dyn Fn(&mut EntityId)) {
    for c in &mut i.connections {
        c.wires.iter_mut().for_each(|w| put(&mut w.wire));
    }
    i.contained.iter_mut().flatten().for_each(put);
    { i.containers.iter_mut().flatten() }.for_each(|slot| slot.iter_mut().for_each(put));
    i.container.iter_mut().for_each(put);
    i.disconnected_wires.iter_mut().for_each(put);
}

#[cfg(test)]
mod tests {
    use abyssal_content::prefabs::{MapPrefabs, PrefabFile, PrefabKind};
    use abyssal_xml::Document;

    use super::*;

    const ITEMS: &str = r#"<Items>
      <Item identifier="box"><Sprite texture="b.png" sourcerect="0,0,32,32"/><ItemContainer/></Item>
      <Item identifier="nut"><Sprite texture="n.png" sourcerect="0,0,8,8"/></Item>
    </Items>"#;
    const SUB: &str = r#"<Submarine name="T" gameversion="1.15.40.0">
        <Hull ID="1" rect="-96,64,192,128"/>
        <Item ID="2" name="" identifier="box" rect="0,0,32,32" linked="4"><ItemContainer contained="3"/></Item>
        <Item ID="3" name="" identifier="nut" rect="0,0,8,8"/>
        <Item ID="4" name="" identifier="box" rect="40,0,32,32" linked="2"/>
        <WayPoint ID="5" x="0" y="0" spawn="Path" linkedto0="6"/>
        <WayPoint ID="6" x="9" y="0" spawn="Path" linkedto0="5"/>
    </Submarine>"#;

    #[test]
    fn everybody_knows_the_new_number() {
        let items = Document::parse(ITEMS).unwrap();
        let prefabs = MapPrefabs::build(&[PrefabFile {
            root: &items.root,
            priority: 0,
            package: "Test",
            folder: String::new(),
            resolve: &|_| None,
            kind: PrefabKind::Item,
        }]);
        let doc = Document::parse(SUB).unwrap();
        let mut world = World::new();
        let sub = { world.load_submarine(&doc.root, &prefabs, [0.0; 2]) }.unwrap();
        let far = world.ids.far_free().unwrap();
        assert_eq!(far, EntityId(65_000));

        assert!(!world.renumber(sub, EntityId(99), far), "nobody");
        assert!(!world.renumber(sub, EntityId(2), EntityId(3)), "taken");
        assert!(world.renumber(sub, EntityId(2), far));

        let of = |id: u16| world.submarines[sub].entity(EntityId(id));
        assert!(of(2).is_none());
        let place = { world.submarines[sub].entities.iter() }.position(|e| e.id == far);
        assert_eq!(place, Some(1), "it stays where it is in the list");
        assert_eq!(of(4).unwrap().links, vec![far]);
        let EntityKind::Item(nut) = &of(3).unwrap().kind else {
            panic!("the nut")
        };
        assert_eq!(nut.container, Some(far));
        assert!(
            world.ids.contains(EntityId(2)),
            "nobody else gets the old one"
        );
        assert_eq!(world.ids.far_free(), Some(EntityId(64_999)));
    }
}
