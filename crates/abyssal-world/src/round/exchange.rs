// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Items of a submarine that disembark perks exchange for others when a lobby round begins.
//!
//! Rules: `docs/specs/net-pvp.md` §5.1. The server decides what becomes what, and tells its clients;
//! both sides then load the new item in the place of the old one
//! ([`crate::services::refit::document`]) and give it the number the server says.

use std::collections::BTreeMap;

use abyssal_content::perks::PerkEffect;
use abyssal_content::prefabs::MapPrefabs;
use abyssal_sim::ids::IdRemap;
use abyssal_sim::{EntityId, Simulation, World};
use abyssal_xml::RawElement;

use crate::services::refit::document::{Marks, Supplies, Supply, swap_items, write_marks};

/// An item that has become another one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Exchange {
    /// The item that was loaded.
    pub old: EntityId,
    /// The one that stands there now.
    pub new: EntityId,
    /// Its kind, by its number in messages.
    pub prefab: u32,
}

/// What the perks exchange in a round.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Exchanges {
    /// What has been exchanged: what belongs to a turret before the turret.
    pub done: Vec<Exchange>,
    /// What a client expects to be told of. Until then its round is not the server's.
    pub awaited: Vec<EntityId>,
    /// What new items come with, for the server to make.
    pub supplies: Vec<(EntityId, Vec<String>)>,
    /// Numbers nobody has any more. On a client they are free once the round is built: the server
    /// may have given them to something else since.
    pub left: Vec<EntityId>,
}

impl Exchanges {
    /// Puts into the new items what they come with, on the server.
    pub(super) fn supply(&mut self, sim: &mut Simulation) {
        for (into, items) in std::mem::take(&mut self.supplies) {
            for item in items {
                if sim.spawn_item_in_container(into, 0, &item).is_none() {
                    tracing::warn!("cannot put \"{item}\" into the exchanged item {}", into.0);
                }
            }
        }
    }
}

/// Who decides about the exchanges of a round.
#[derive(Debug, Clone, Copy)]
pub(super) enum Says<'a> {
    /// This side, the server.
    Us,
    /// The server, but it has not told yet.
    NotYet,
    /// The server has told these.
    Them(&'a [Exchange]),
}

/// An item in the document that waits for its exchange.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Pending {
    id: i64,
    /// Its number once it is loaded.
    old: EntityId,
    prefab: u32,
}

/// The exchanges in one submarine, between its document and its records.
#[derive(Debug, Clone, Default)]
pub(super) struct Refitted {
    pending: Vec<Pending>,
    later: Vec<Supply>,
    awaited: bool,
}

fn file_id(el: &RawElement) -> Option<i64> {
    el.attr("ID")?.trim().parse().ok()
}

/// The exchanges `effects` ask for: which item becomes what, by its id in the document. Each takes
/// the first item of its kind that nobody else has taken.
fn wanted<'a>(
    root: &RawElement,
    effects: impl IntoIterator<Item = &'a PerkEffect>,
    prefabs: &MapPrefabs,
) -> BTreeMap<i64, Marks> {
    let mut marks = BTreeMap::new();
    for effect in effects {
        let PerkEffect::Swap {
            target,
            replacement,
        } = effect
        else {
            continue;
        };
        if prefabs.item(replacement).is_none() {
            tracing::error!("a perk wants the item \"{replacement}\", which does not exist");
            continue;
        }
        let is_target = |el: &&RawElement| {
            let kind = el.attr("identifier").unwrap_or("").trim();
            el.is("Item") && kind.eq_ignore_ascii_case(target)
        };
        let free = { root.elements().map(|(_, el)| el).filter(is_target) }
            .filter_map(file_id)
            .find(|id| !marks.contains_key(id));
        if let Some(id) = free {
            let becomes = Marks {
                pending: Some(replacement.clone()),
                available: Vec::new(),
                bought: true,
            };
            marks.insert(id, becomes);
        }
    }
    marks
}

/// Whether a submarine has everything the exchanges of a perk need.
#[must_use]
pub fn has_targets<'a>(
    root: &abyssal_xml::Element,
    effects: impl IntoIterator<Item = &'a PerkEffect>,
) -> bool {
    effects.into_iter().all(|effect| match effect {
        PerkEffect::Swap { target, .. } => root.children.iter().any(|el| {
            let kind = el.attr("identifier").unwrap_or("").trim();
            el.is("item") && kind.eq_ignore_ascii_case(target)
        }),
        _ => true,
    })
}

/// Exchanges the items of a submarine in its document. `offset`: where its numbers will begin.
pub(super) fn refit<'a>(
    root: &mut RawElement,
    effects: impl IntoIterator<Item = &'a PerkEffect>,
    says: Says<'_>,
    offset: u16,
    prefabs: &MapPrefabs,
) -> Refitted {
    let all = root.elements().map(|(_, e)| file_id(e));
    let Ok(remap) = IdRemap::new(all, offset) else {
        return Refitted::default();
    };
    // What a campaign has ordered does not belong here.
    for (_, el) in elements_mut(root) {
        el.remove_attr("pendingswap");
    }
    let mut untouched = matches!(says, Says::NotYet).then(|| root.clone());
    let mut last = Vec::new();
    if let Says::Them(told) = says {
        for (id, el) in elements_mut(root) {
            let old = id.map(|id| remap.get(id));
            let Some(e) = told.iter().find(|e| Some(e.old) == old) else {
                continue;
            };
            match prefabs.items.iter().find(|p| p.uint_id == e.prefab) {
                Some(p) => el.set_attr("pendingswap", p.identifier.clone()),
                None => tracing::error!("item {:?} becomes something unknown", e.old),
            }
        }
    } else {
        let marks = wanted(root, effects, prefabs);
        write_marks(root, &marks, prefabs);
        last.extend(marks.into_keys());
    }
    let mut pending = pending(root, &remap, prefabs);
    // What belongs to a turret comes before it.
    pending.sort_by_key(|p| last.iter().position(|id| *id == p.id).map_or(0, |i| i + 1));
    if let Some(as_it_was) = untouched.take() {
        *root = as_it_was;
        return Refitted {
            pending,
            awaited: true,
            ..Refitted::default()
        };
    }
    let mut issues = Vec::new();
    let done = swap_items(root, prefabs, Supplies::Later, &mut issues);
    for issue in issues {
        tracing::error!("a perk: {issue}");
    }
    Refitted {
        pending,
        later: done.later,
        awaited: false,
    }
}

fn elements_mut(root: &mut RawElement) -> impl Iterator<Item = (Option<i64>, &mut RawElement)> {
    root.children_mut().iter_mut().filter_map(|c| {
        if let abyssal_xml::lossless::RawNode::Element(e) = &mut c.node
            && !e.is_hole()
            && e.is("Item")
        {
            Some((file_id(e), e))
        } else {
            None
        }
    })
}

fn pending(root: &RawElement, remap: &IdRemap, prefabs: &MapPrefabs) -> Vec<Pending> {
    let of = |el: &RawElement| {
        let id = file_id(el)?;
        let becomes = prefabs.item(el.attr("pendingswap")?.trim())?;
        Some(Pending {
            id,
            old: remap.get(id),
            prefab: prefabs.items.get(becomes)?.uint_id,
        })
    };
    root.elements().filter_map(|(_, el)| of(el)).collect()
}

/// Gives the new items of a loaded submarine their numbers: those the server has told, or new ones.
pub(super) fn settle(
    world: &mut World,
    sub: usize,
    refitted: Refitted,
    says: Says<'_>,
    out: &mut Exchanges,
) {
    if refitted.awaited {
        out.awaited.extend(refitted.pending.iter().map(|p| p.old));
        return;
    }
    let mut pending: Vec<(Pending, Option<EntityId>)> = Vec::new();
    if let Says::Them(told) = says {
        // In the order in which it has happened: a new item can have the number of one that was
        // exchanged before it.
        for e in told {
            let which = refitted.pending.iter().find(|p| p.old == e.old);
            pending.extend(which.map(|p| (p.clone(), Some(e.new))));
        }
    } else {
        pending.extend(refitted.pending.into_iter().map(|p| (p, None)));
    }
    let mut numbers = BTreeMap::new();
    for (p, new) in pending {
        let Some(new) = new.or_else(|| world.ids.far_free()) else {
            continue;
        };
        if let Some(k) = out.left.iter().position(|id| *id == new) {
            out.left.remove(k);
            world.ids.free(new);
        }
        if !world.renumber(sub, p.old, new) {
            tracing::error!(
                "the exchanged item {:?} cannot have the number {new:?}",
                p.old
            );
            continue;
        }
        out.left.push(p.old);
        numbers.insert(p.id, new);
        out.done.push(Exchange {
            old: p.old,
            new,
            prefab: p.prefab,
        });
    }
    let into = |s: Supply| Some((*numbers.get(&s.into)?, s.items));
    out.supplies
        .extend(refitted.later.into_iter().filter_map(into));
}

#[cfg(test)]
mod tests {
    use abyssal_content::prefabs::{PrefabFile, PrefabKind};
    use abyssal_sim::EntityKind;
    use abyssal_xml::{Document, RawDocument};

    use super::*;

    const ITEMS: &str = r#"<Items>
      <Item identifier="mount" tags="turret,hardpoint">
        <Sprite texture="m.png" sourcerect="0,0,100,60"/>
        <SwappableItem price="0" origin="50,60" swapidentifier="small"/>
      </Item>
      <Item identifier="gun" tags="turret">
        <Sprite texture="g.png" sourcerect="0,0,100,60"/>
        <SwappableItem price="50" origin="50,60" swapidentifier="small">
          <SwapConnectedItem tag="turretammosource" swapto="gunloader"/>
        </SwappableItem>
      </Item>
      <Item identifier="emptyloader" tags="turretammosource">
        <Sprite texture="l.png" sourcerect="0,0,40,80"/>
        <SwappableItem canbebought="false" origin="20,80"/>
        <ItemContainer capacity="1"/>
      </Item>
      <Item identifier="gunloader" tags="turretammosource">
        <Sprite texture="l.png" sourcerect="0,0,40,80"/>
        <SwappableItem canbebought="false" origin="20,80" spawnwithid="shells"/>
        <ItemContainer capacity="1"/>
      </Item>
      <Item identifier="shells"><Sprite texture="s.png" sourcerect="0,0,10,10"/></Item>
    </Items>"#;
    const SUB: &str = r#"<Submarine name="T" gameversion="1.15.40.0">
      <Hull ID="1" rect="-96,64,192,128"/>
      <Item ID="2" name="" identifier="shells" rect="0,0,10,10"/>
      <Item ID="3" name="" identifier="mount" rect="0,0,100,60" linked="4"/>
      <Item ID="4" name="" identifier="emptyloader" rect="0,0,40,80" linked="3"/>
      <Item ID="5" name="" identifier="mount" rect="50,0,100,60"/>
      <Item ID="6" name="" identifier="shells" rect="9,0,10,10"/>
    </Submarine>"#;

    fn prefabs() -> MapPrefabs {
        let items = Document::parse(ITEMS).unwrap();
        MapPrefabs::build(&[PrefabFile {
            root: &items.root,
            priority: 0,
            package: "Test",
            folder: String::new(),
            resolve: &|_| None,
            kind: PrefabKind::Item,
        }])
    }

    fn perk(target: &str) -> PerkEffect {
        PerkEffect::Swap {
            target: target.to_owned(),
            replacement: "gun".to_owned(),
        }
    }

    /// Every item of the submarine as (number, kind, links), and what was exchanged.
    type Loaded = (Vec<(u16, String, Vec<u16>)>, Exchanges);

    fn load(p: &MapPrefabs, says: Says<'_>) -> Loaded {
        let mut doc = RawDocument::parse(SUB).unwrap();
        let mut world = World::new();
        let offset = world.ids.next_offset();
        let refitted = refit(&mut doc.root, [&perk("MOUNT")], says, offset, p);
        let root = doc.root.to_element();
        let sub = world.load_submarine(&root, p, [0.0; 2]).unwrap();
        let mut out = Exchanges::default();
        settle(&mut world, sub, refitted, says, &mut out);
        let items = { world.submarines[sub].entities.iter() }
            .filter_map(|e| match &e.kind {
                EntityKind::Item(i) => Some((
                    e.id.0,
                    p.items.get(i.prefab)?.identifier.clone(),
                    e.links.iter().map(|l| l.0).collect(),
                )),
                _ => None,
            })
            .collect();
        (items, out)
    }

    fn kinds(items: &Loaded) -> Vec<(u16, &str)> {
        items.0.iter().map(|i| (i.0, i.1.as_str())).collect()
    }

    #[test]
    fn a_server_exchanges_the_first_mount_and_its_loader() {
        let p = prefabs();
        let loaded = load(&p, Says::Us);
        let expected = [
            (2, "shells"),
            (64_999, "gun"),
            (65_000, "gunloader"),
            (5, "mount"),
            (6, "shells"),
        ];
        assert_eq!(kinds(&loaded), expected, "nobody else has moved");
        assert_eq!(loaded.0[1].2, [65_000], "they are still linked");
        assert_eq!(loaded.0[2].2, [64_999]);
        let out = loaded.1;
        let told: Vec<_> = out.done.iter().map(|e| (e.old.0, e.new.0)).collect();
        assert_eq!(told, [(4, 65_000), (3, 64_999)], "the loader first");
        let shells = vec!["shells".to_owned()];
        assert_eq!(out.supplies, [(EntityId(65_000), shells)]);
        assert!(out.awaited.is_empty());
    }

    #[test]
    fn a_client_waits_and_then_has_the_same() {
        let p = prefabs();
        let before = load(&p, Says::NotYet);
        assert_eq!(kinds(&before)[1], (3, "mount"), "as it is in the file");
        assert_eq!(before.1.awaited, [EntityId(4), EntityId(3)]);
        assert!(before.1.done.is_empty());

        let server = load(&p, Says::Us);
        let client = load(&p, Says::Them(&server.1.done));
        assert_eq!(client.0, server.0);
        assert_eq!(client.1.done, server.1.done);
        assert!(client.1.supplies.is_empty(), "the server makes them");
        assert_eq!(client.1.left, [EntityId(4), EntityId(3)]);
    }

    #[test]
    fn a_new_item_can_have_the_number_of_one_that_is_gone() {
        let p = prefabs();
        let kind = |name: &str| p.items.get(p.item(name).unwrap()).unwrap().uint_id;
        let told = [
            Exchange {
                old: EntityId(4),
                new: EntityId(70),
                prefab: kind("gunloader"),
            },
            Exchange {
                old: EntityId(3),
                new: EntityId(4),
                prefab: kind("gun"),
            },
        ];
        let loaded = load(&p, Says::Them(&told));
        assert_eq!(kinds(&loaded)[1..3], [(4, "gun"), (70, "gunloader")]);
        assert_eq!(loaded.0[1].2, [70]);
        assert_eq!(loaded.1.left, [EntityId(3)], "the other one is in use");
    }

    #[test]
    fn a_perk_needs_what_it_exchanges() {
        let root = Document::parse(SUB).unwrap().root;
        assert!(has_targets(&root, [&perk("Mount")]));
        assert!(!has_targets(&root, [&perk("mount"), &perk("bigmount")]));
        assert!(has_targets(&root, [&PerkEffect::TalentPoints(1)]));
    }
}
