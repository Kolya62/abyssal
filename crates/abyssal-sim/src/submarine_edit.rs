// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Changes level generation makes to a loaded submarine before the
//! simulation is built: removing entities (the Thalamus of a wreck without
//! one), new items and structures (its brain, its ammunition), crush depths,
//! the mirroring of ruins.
//!
//! Rules: `docs/specs/level-ruins-wrecks.md` §2.2, §5.1, §5.2;
//! `docs/specs/submarine-format.md` §7.2.

use abyssal_core::collections::HashSet;

use abyssal_content::prefabs::MapPrefabs;

use crate::entities::{EntityKind, MapEntity, Rect, Structure};
use crate::submarine::default_item_record;
use crate::{EntityId, IdError, World};

/// `crushdepth` of a new wall (m).
const DEFAULT_CRUSH_DEPTH: f32 = 3500.0;

/// Mirrored turret limits (degrees, `submarine-format.md` §7.2 step 7).
fn mirrored_limits([min, max]: [f32; 2]) -> [f32; 2] {
    if min.abs() < 0.01 && (max - 360.0).abs() < 0.01 {
        return [min, max];
    }
    let (mut min, mut max) = (180.0 - max, 180.0 - min);
    while min < 0.0 {
        min += 360.0;
        max += 360.0;
    }
    [min, max]
}

fn set_attribute(el: &mut abyssal_xml::Element, name: &str, value: &str) {
    match el
        .attributes
        .iter_mut()
        .find(|(n, _)| n.eq_ignore_ascii_case(name))
    {
        Some(a) => a.1 = value.to_owned(),
        None => el.attributes.push((name.to_owned(), value.to_owned())),
    }
}

/// Mirrors a loaded submarine that nothing is docked to about its local
/// x = 0 (`submarine-format.md` §7.2). The simulation derives walls, stairs,
/// triggers and controllers from the flags, as for a saved flipped entity.
pub fn flip_x(sub: &mut crate::Submarine, prefabs: &MapPrefabs) {
    // Matches original behaviour: the offset is computed in the world.
    let sx = sub.position[0];
    for e in &mut sub.entities {
        let inside = matches!(&e.kind, EntityKind::Item(i) if i.container.is_some());
        if !inside {
            let rel = (sx + (e.rect.x as f32 + e.rect.w as f32 / 2.0)) - sx;
            e.rect.x += (-2.0 * rel) as i32;
        }
        match &mut e.kind {
            EntityKind::Structure(s) => s.flipped[0] = !s.flipped[0],
            EntityKind::Item(item) => {
                let Some(p) = prefabs.items.get(item.prefab) else {
                    continue;
                };
                if p.allow_rotating && item.rotation != 0.0 {
                    let r = -item.rotation;
                    item.rotation = if r <= -180.0 { r + 360.0 } else { r };
                }
                if !p.can_flip[0] {
                    continue;
                }
                item.flipped[0] = !item.flipped[0];
                if !inside {
                    for n in &mut item.wire_nodes {
                        n[0] = -n[0];
                    }
                }
                if let Some(l) = item.rotation_limits.as_mut() {
                    *l = mirrored_limits(*l);
                    let text = format!("{},{}", l[0], l[1]);
                    for (c, el) in p.components.iter().zip(&mut item.components) {
                        if c.name.eq_ignore_ascii_case("turret")
                            && let Some(el) = el
                        {
                            set_attribute(el, "rotationlimits", &text);
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

impl World {
    /// Removes entities of a submarine and every reference to them; their
    /// ids are free again. What a removed container held lies loose.
    pub fn remove_entities(&mut self, sub: usize, ids: &HashSet<EntityId>) {
        if ids.is_empty() {
            return;
        }
        let Some(s) = self.submarines.get_mut(sub) else {
            return;
        };
        let gone = |id: &EntityId| ids.contains(id);
        s.entities.retain(|e| !gone(&e.id));
        s.hull_decals.retain(|(h, _)| !gone(h));
        for e in &mut s.entities {
            e.links.retain(|l| !gone(l));
            match &mut e.kind {
                EntityKind::Item(item) => {
                    if item.container.as_ref().is_some_and(gone) {
                        item.container = None;
                    }
                    for slot in item
                        .contained
                        .iter_mut()
                        .chain(item.containers.iter_mut().flatten())
                    {
                        slot.retain(|i| !gone(i));
                    }
                    item.disconnected_wires.retain(|w| !gone(w));
                    for c in &mut item.connections {
                        c.wires.retain(|w| !gone(&w.wire));
                    }
                }
                EntityKind::WayPoint(w) => {
                    if w.ladder.as_ref().is_some_and(gone) {
                        w.ladder = None;
                    }
                    if w.gap.as_ref().is_some_and(gone) {
                        w.gap = None;
                    }
                }
                _ => {}
            }
        }
        for id in ids {
            self.ids.free(*id);
        }
    }

    /// The number of something new in a submarine: the first free one from where the submarine's own
    /// begin, whatever is free before (`submarine-format.md` §4.4).
    fn free_id_in(&mut self, sub: usize) -> Result<EntityId, IdError> {
        let from = self.submarines.get(sub).map_or(1, |s| s.id_offset);
        self.ids.take_first_free(from)
    }

    /// Creates an item with the prefab's values in a submarine, its centre
    /// at `centre` (sub-local).
    pub fn add_item(
        &mut self,
        sub: usize,
        prefab: usize,
        prefabs: &MapPrefabs,
        centre: [f32; 2],
    ) -> Result<EntityId, IdError> {
        let p = prefabs.items.get(prefab).ok_or(IdError::Exhausted)?;
        let id = self.free_id_in(sub)?;
        let [w, h] = p.size;
        let mut item = default_item_record(prefab, p);
        item.containers = p
            .inventory
            .containers
            .iter()
            .map(|c| {
                let own = usize::try_from(c.capacity_raw).unwrap_or(0);
                let slots = own + c.sub_containers.iter().map(|s| s.capacity).sum::<usize>();
                vec![Vec::new(); slots]
            })
            .collect();
        item.contained = item.containers.first().cloned().unwrap_or_default();
        // Matches original behaviour: the corner is truncated
        // (`level-resources.md` §6.2 step 1).
        let rect = Rect {
            x: (centre[0] - w / 2.0 * p.scale) as i32,
            y: (centre[1] + h / 2.0 * p.scale) as i32,
            w: (w * p.scale) as i32,
            h: (h * p.scale) as i32,
        };
        self.push(sub, id, rect, p.scale, EntityKind::Item(Box::new(item)));
        Ok(id)
    }

    /// Creates a structure with the prefab's values over `rect` (sub-local).
    pub fn add_structure(
        &mut self,
        sub: usize,
        prefab: usize,
        prefabs: &MapPrefabs,
        rect: Rect,
    ) -> Result<EntityId, IdError> {
        let p = prefabs.structures.get(prefab).ok_or(IdError::Exhausted)?;
        let id = self.free_id_in(sub)?;
        let s = Structure {
            prefab,
            flipped: [false; 2],
            rotation: 0.0,
            sprite_color: p.sprite_color,
            texture_scale: p.texture_scale,
            texture_offset: [0.0; 2],
            cast_shadow: p.cast_shadow,
            use_drop_shadow: p.body,
            drop_shadow_offset: [0.0; 2],
            sections: Vec::new(),
            ignored_sections: Vec::new(),
            max_health: p.health,
            indestructible: p.indestructible,
            disable_collision: false,
            crush_depth: DEFAULT_CRUSH_DEPTH,
            upgrades: Vec::new(),
        };
        self.push(sub, id, rect, p.scale, EntityKind::Structure(s));
        Ok(id)
    }

    fn push(&mut self, sub: usize, id: EntityId, rect: Rect, scale: f32, kind: EntityKind) {
        if let Some(s) = self.submarines.get_mut(sub) {
            s.entities.push(MapEntity {
                id,
                rect,
                layer: String::new(),
                hidden_in_game: false,
                disabled: false,
                sprite_depth: None,
                scale,
                links: Vec::new(),
                kind,
            });
        }
    }

    /// Puts an item into a slot of an item's `index`-th container.
    pub fn put_into(
        &mut self,
        sub: usize,
        item: EntityId,
        container: EntityId,
        index: usize,
        slot: usize,
    ) {
        let Some(s) = self.submarines.get_mut(sub) else {
            return;
        };
        for e in &mut s.entities {
            let EntityKind::Item(i) = &mut e.kind else {
                continue;
            };
            if e.id == item {
                i.container = Some(container);
            } else if e.id == container {
                if let Some(s) = i.containers.get_mut(index).and_then(|c| c.get_mut(slot)) {
                    s.push(item);
                }
                if index == 0
                    && let Some(s) = i.contained.get_mut(slot)
                {
                    s.push(item);
                }
            }
        }
    }

    /// The submarine and everything docked to it at load, at any depth
    /// (linked submarines), in load order.
    pub fn connected_at_load(&self, sub: usize) -> Vec<usize> {
        let mut out = vec![sub];
        let mut k = 0;
        while let Some(&s) = out.get(k) {
            for (j, o) in self.submarines.iter().enumerate() {
                let linked =
                    o.parent == Some(s) || self.submarines.get(s).and_then(|x| x.parent) == Some(j);
                if linked && !out.contains(&j) {
                    out.push(j);
                }
            }
            k += 1;
        }
        out.sort_unstable();
        out
    }

    /// The smallest crush depth of a submarine's walls (§2.2; m), +∞
    /// without walls that can break.
    pub fn crush_depth(&self, sub: usize, prefabs: &MapPrefabs) -> f32 {
        self.submarines.get(sub).map_or(f32::INFINITY, |s| {
            s.entities
                .iter()
                .filter_map(|e| breakable(e, prefabs))
                .fold(f32::INFINITY, |a, w| a.min(w.crush_depth))
        })
    }

    /// Gives every wall of a submarine that can break this crush depth.
    pub fn set_crush_depth(&mut self, sub: usize, prefabs: &MapPrefabs, depth: f32) {
        let Some(s) = self.submarines.get_mut(sub) else {
            return;
        };
        for e in &mut s.entities {
            if breakable(e, prefabs).is_none() {
                continue;
            }
            if let EntityKind::Structure(w) = &mut e.kind {
                w.crush_depth = depth;
            }
        }
    }
}

/// A wall with a body that is not indestructible.
fn breakable<'a>(e: &'a MapEntity, prefabs: &MapPrefabs) -> Option<&'a Structure> {
    let EntityKind::Structure(w) = &e.kind else {
        return None;
    };
    let body = prefabs.structures.get(w.prefab).is_some_and(|p| p.body);
    (body && !w.indestructible).then_some(w)
}

#[cfg(test)]
mod tests {
    use super::*;
    use abyssal_content::prefabs::{PrefabFile, PrefabKind};
    use abyssal_xml::Document;

    /// Two wrecks, one of them with a hole among its numbers: what grows in the other one stays
    /// with it, and whatever is loaded next begins behind that.
    #[test]
    fn something_new_gets_a_number_of_its_own_submarine() {
        let items = r#"<Items><Item identifier="gem"><Sprite texture="g.png" sourcerect="0,0,8,8"/></Item></Items>"#;
        let items = Document::parse(items).expect("items");
        let prefabs = MapPrefabs::build(&[PrefabFile {
            root: &items.root,
            priority: 0,
            package: "Test",
            folder: String::new(),
            resolve: &|_| None,
            kind: PrefabKind::Item,
        }]);
        let wreck = r#"<Submarine name="W" gameversion="1.15.40.0">
  <Hull ID="1" rect="-100,100,300,200"/>
  <Item ID="2" name="" identifier="gem" rect="60,20,8,8"/>
  <Item ID="3" name="" identifier="gem" rect="60,20,8,8"/>
</Submarine>"#;
        let wreck = Document::parse(wreck).expect("a wreck");
        let mut world = World::new();
        for _ in 0..2 {
            { world.load_submarine(&wreck.root, &prefabs, [0.0; 2]) }.expect("loads");
        }
        world.remove_entities(0, &HashSet::from_iter([EntityId(2)]));
        world.remove_entities(1, &HashSet::from_iter([EntityId(5)]));
        let mut grow = || world.add_item(1, 0, &prefabs, [0.0; 2]).expect("a number");
        assert_eq!([grow(), grow()], [EntityId(5), EntityId(7)]);
        assert_eq!(world.ids.next_offset(), 8);
        assert_eq!(world.add_item(0, 0, &prefabs, [0.0; 2]), Ok(EntityId(2)));
    }

    #[test]
    fn mirroring_a_ruin() {
        let items = Document::parse(
            r#"<Items>
  <Item identifier="wire"><Sprite texture="w.png" sourcerect="0,0,4,4"/><Wire/></Item>
  <Item identifier="box"><Sprite texture="w.png" sourcerect="0,0,40,20"/>
    <ItemContainer capacity="1"><Containable items="gem"/></ItemContainer></Item>
  <Item identifier="gem"><Sprite texture="w.png" sourcerect="0,0,8,8"/></Item>
  <Item identifier="stiff" canflipx="false"><Sprite texture="w.png" sourcerect="0,0,8,8"/></Item>
</Items>"#,
        )
        .expect("items");
        let walls = Document::parse(
            r#"<prefabs><wall identifier="wall" body="true"><Sprite texture="w.png" sourcerect="0,0,16,16"/></wall></prefabs>"#,
        )
        .expect("walls");
        let none = |_: &str| -> Option<std::path::PathBuf> { None };
        let part = |root, kind| PrefabFile {
            root,
            priority: 0,
            package: "Test",
            folder: String::new(),
            resolve: &none,
            kind,
        };
        let prefabs = MapPrefabs::build(&[
            part(&items.root, PrefabKind::Item),
            part(&walls.root, PrefabKind::Structure),
        ]);
        let sub = Document::parse(
            r#"<Submarine name="R" gameversion="1.15.40.0">
  <Hull ID="1" rect="-100,100,300,200"/>
  <Structure ID="2" name="" identifier="wall" rect="-100,100,15,200"/>
  <Item ID="3" name="" identifier="box" rect="50,20,40,20" rotation="30">
    <ItemContainer contained="4"/></Item>
  <Item ID="4" name="" identifier="gem" rect="60,20,8,8"/>
  <Item ID="5" name="" identifier="wire" rect="0,0,4,4"><Wire nodes="10;20;-30;40"/></Item>
  <Item ID="6" name="" identifier="stiff" rect="20,20,8,8"/>
</Submarine>"#,
        )
        .expect("sub");
        let mut world = World::new();
        world
            .load_submarine(&sub.root, &prefabs, [0.0; 2])
            .expect("loads");
        let before = world.submarines[0].clone();
        flip_x(&mut world.submarines[0], &prefabs);
        let s = &world.submarines[0];
        let e = |i: u16| s.entity(EntityId(i)).expect("entity");
        let item = |i: u16| match &e(i).kind {
            EntityKind::Item(x) => x,
            _ => panic!("no item"),
        };
        // Loading centres the submarine: compare with what was loaded.
        let old = |i: u16| before.entity(EntityId(i)).expect("entity");
        let mirrored = |i: u16| -old(i).rect.x - old(i).rect.w;
        assert_eq!(e(1).rect.x, mirrored(1));
        assert_eq!(e(2).rect.x, mirrored(2), "an odd width");
        assert!(matches!(&e(2).kind, EntityKind::Structure(w) if w.flipped[0]));
        assert_eq!((e(3).rect.x, item(3).rotation), (mirrored(3), -30.0));
        assert!(item(3).flipped[0]);
        assert_eq!(e(4).rect.x, old(4).rect.x, "what lies in a container stays");
        let EntityKind::Item(wire) = &old(5).kind else {
            panic!("no item");
        };
        let nodes: Vec<[f32; 2]> = wire.wire_nodes.iter().map(|n| [-n[0], n[1]]).collect();
        assert_eq!(item(5).wire_nodes, nodes);
        assert_eq!((e(6).rect.x, item(6).flipped[0]), (mirrored(6), false));
        flip_x(&mut world.submarines[0], &prefabs);
        assert_eq!(world.submarines[0].entities, before.entities);
    }

    #[test]
    fn turret_limits_mirror() {
        assert_eq!(mirrored_limits([0.0, 360.0]), [0.0, 360.0]);
        assert_eq!(mirrored_limits([180.0, 270.0]), [270.0, 360.0]);
        assert_eq!(mirrored_limits([270.0, 270.0]), [270.0, 270.0]);
        assert_eq!(mirrored_limits([10.0, 40.0]), [140.0, 170.0]);
    }
}
