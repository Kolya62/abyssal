// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Items with a `Wearable` and a `Holdable` (`divingsuit`) or a `Wearable`
//! allowed in a general slot (`bodyarmor`) on the install: slot drops,
//! quick actions and picking (`inventory.md` §6.4–§6.9, §7.3, §12.3,
//! §16.2; `inventory-hud.md` §8.5, §8.6, §8.8). Ignored by default; run
//! with `ABYSSAL_GAME_DIR=<install> cargo test -p abyssal-sim --test wear_or_hold_install -- --ignored`.

#![allow(clippy::print_stderr)]

use abyssal_content::characters::CharacterPrefabs;
use abyssal_content::prefabs::MapPrefabs;
use abyssal_platform::{CaseInsensitiveResolver, GameInstall};
use abyssal_sim::sim::characters::MovementInput;
use abyssal_sim::sim::interaction::Force;
use abyssal_sim::sim::inventory::{InvId, QuickFlags};
use abyssal_sim::{EntityId, SimOptions, Simulation, World};

fn content(install: &GameInstall) -> (MapPrefabs, CharacterPrefabs) {
    let discovery = abyssal_content::discover(install, None, &[]);
    let mut shipped: Vec<_> = discovery
        .packages
        .iter()
        .filter(|p| {
            matches!(
                p.origin,
                abyssal_content::PackageOrigin::Vanilla | abyssal_content::PackageOrigin::Dlc
            )
        })
        .cloned()
        .collect();
    shipped.sort_by_key(|p| !p.is_core);
    let resolver = CaseInsensitiveResolver::new();
    let reports = abyssal_content::load_package_files(
        &shipped,
        &discovery.packages,
        &install.root,
        &resolver,
    );
    let prefabs = abyssal_content::prefabs::build_from_reports(
        &shipped,
        &reports,
        &discovery.packages,
        &install.root,
        &resolver,
    );
    let characters = abyssal_content::characters::build_from_reports(
        &shipped,
        &reports,
        &discovery.packages,
        &install.root,
        &resolver,
    );
    (prefabs, characters)
}

fn slots_of(sim: &Simulation, ch: EntityId, item: EntityId) -> Vec<usize> {
    let s = sim.inventories().expect("inventories");
    let inv = s.character_inventory(ch).expect("inventory");
    s.get(inv).expect("inventory").find_all(item)
}

struct Scene {
    sim: Simulation,
    ch: EntityId,
    inv: InvId,
    at: [f32; 2],
}

/// Humpback with a controlled human (human inventory: 4 = outer clothes,
/// 5/6 = hands, 8–17 = general slots).
fn scene() -> Scene {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let (prefabs, characters) = content(&install);
    let path = install.root.join("Content/Submarines/Humpback.sub");
    let doc = abyssal_formats::sub_file::read_submarine_file(&path).expect("readable");
    let mut world = World::new();
    world
        .load_submarine(&doc.root, &prefabs, [0.0; 2])
        .expect("loads");
    let mut sim = Simulation::new(&world, &prefabs, SimOptions::default());
    let o = sim
        .physics()
        .submarine_world_position(0)
        .unwrap_or([0.0; 2]);
    let ch = sim.spawn_character(&characters, "Human", o).expect("human");
    assert!(sim.create_character_inventory(&characters, ch, ""));
    assert!(sim.set_character_input(ch, Some(MovementInput::default())));
    for _ in 0..60 {
        sim.tick();
    }
    let inv = sim
        .inventories()
        .and_then(|s| s.character_inventory(ch))
        .expect("inventory");
    let at = sim
        .snapshot()
        .characters
        .into_iter()
        .find(|c| c.id == ch)
        .expect("character")
        .collider
        .position;
    Scene { sim, ch, inv, at }
}

impl Scene {
    fn ticks(&mut self, n: u32) {
        for _ in 0..n {
            self.sim.tick();
        }
    }

    /// Worn per the character snapshot (wearable sprites, §6.9 rule).
    fn worn(&self, item: EntityId) -> bool {
        self.sim
            .snapshot()
            .characters
            .into_iter()
            .find(|c| c.id == self.ch)
            .is_some_and(|c| c.worn.iter().any(|w| w.id == item))
    }

    fn quick(&mut self, item: EntityId, flags: QuickFlags) {
        let ctx = self.sim.quick_context(self.ch, None, &[], false);
        let out = self.sim.quick_action(&[item], flags, &ctx);
        assert_eq!(out.moved, vec![item], "{out:?}");
        self.ticks(5);
    }
}

/// `bodyarmor` (`Wearable slots="Any,OuterClothes"`): unworn in a hotbar
/// slot, worn by its number key, taken off by a double click.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn armour_in_the_hotbar() {
    let mut sc = scene();
    let armour = sc
        .sim
        .spawn_item_in_inventory(sc.ch, "bodyarmor")
        .expect("armour");
    assert_eq!(slots_of(&sc.sim, sc.ch, armour), vec![8]);
    let out = sc.sim.drop_on_slot(&[armour], sc.inv, 10, sc.ch);
    assert_eq!(out.moved, vec![armour]);
    sc.ticks(10);
    assert_eq!(slots_of(&sc.sim, sc.ch, armour), vec![10]);
    assert!(!sc.worn(armour));
    sc.quick(armour, QuickFlags::HOTKEY);
    assert_eq!(slots_of(&sc.sim, sc.ch, armour), vec![4]);
    assert!(sc.worn(armour));
    sc.quick(armour, QuickFlags::DOUBLE_CLICK);
    assert_eq!(slots_of(&sc.sim, sc.ch, armour), vec![8]);
    assert!(!sc.worn(armour));
}

/// `divingsuit` (`Wearable slots="OuterClothes" pickkey="Select"`,
/// `Holdable slots="RightHand+LeftHand" pickkey="Use"`): the use key picks
/// it into both hands, the select key wears it; a double click toggles; a
/// drop onto a hand slot holds it, a drop onto the hotbar wears it while
/// the outer clothes slot is free (`inventory.md` §16.2).
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn diving_suit_worn_or_held() {
    let mut sc = scene();
    let suit = sc
        .sim
        .spawn_item_at("divingsuit", sc.at, Some(0))
        .expect("suit");
    sc.ticks(2);
    assert!(sc.sim.try_interact(sc.ch, suit, Force::Use), "use key");
    sc.ticks(5);
    assert_eq!(slots_of(&sc.sim, sc.ch, suit), vec![5, 6]);
    assert!(!sc.worn(suit));
    sc.quick(suit, QuickFlags::DOUBLE_CLICK);
    assert_eq!(slots_of(&sc.sim, sc.ch, suit), vec![4]);
    assert!(sc.worn(suit));
    sc.quick(suit, QuickFlags::DOUBLE_CLICK);
    assert_eq!(slots_of(&sc.sim, sc.ch, suit), vec![5, 6]);
    // From the hands onto the outer clothes slot, then onto a hand slot.
    assert_eq!(
        sc.sim.drop_on_slot(&[suit], sc.inv, 4, sc.ch).moved,
        vec![suit]
    );
    assert_eq!(slots_of(&sc.sim, sc.ch, suit), vec![4]);
    assert_eq!(
        sc.sim.drop_on_slot(&[suit], sc.inv, 6, sc.ch).moved,
        vec![suit]
    );
    assert_eq!(slots_of(&sc.sim, sc.ch, suit), vec![5, 6]);
    assert!(!sc.worn(suit));
    // A second suit on the floor, picked with the select key: worn (the
    // held one stays in the hands).
    let second = sc
        .sim
        .spawn_item_at("divingsuit", sc.at, Some(0))
        .expect("suit");
    sc.ticks(2);
    assert!(
        sc.sim.try_interact(sc.ch, second, Force::Select),
        "select key"
    );
    sc.ticks(5);
    assert_eq!(slots_of(&sc.sim, sc.ch, second), vec![4]);
    assert!(sc.worn(second));
    // With a suit worn and the hands free, the automatic put of another
    // suit (as a hotbar drop does) holds it.
    assert_eq!(sc.sim.drop_items(&[suit], Some(sc.ch)), 1);
    let third = sc
        .sim
        .spawn_item_in_inventory(sc.ch, "divingsuit")
        .expect("third suit");
    assert_eq!(slots_of(&sc.sim, sc.ch, third), vec![5, 6]);
}
