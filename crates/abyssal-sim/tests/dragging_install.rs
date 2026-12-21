// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Dragging and treatment on the install's Humpback
//! (`docs/specs/cpr-and-dragging.md` §9.1, `docs/specs/medical-treatment.md`
//! §9.1). Ignored by default; run with
//! `ABYSSAL_GAME_DIR=<install> cargo test -p abyssal-sim --test dragging_install -- --ignored`.

#![allow(clippy::print_stderr, dead_code)]

use abyssal_content::characters::{CharacterPrefabs, LimbType};
use abyssal_content::prefabs::MapPrefabs;
use abyssal_platform::{CaseInsensitiveResolver, GameInstall};
use abyssal_sim::sim::EntityIndex;
use abyssal_sim::sim::characters::{MovementInput, Ragdoll};
use abyssal_sim::sim::interaction::InteractionInput;
use abyssal_sim::{EntityId, SimOptions, Simulation, World};

fn shipped(
    install: &GameInstall,
) -> (
    Vec<abyssal_content::ContentPackage>,
    abyssal_content::Discovery,
) {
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
    (shipped, discovery)
}

fn content(install: &GameInstall) -> (MapPrefabs, CharacterPrefabs) {
    let (shipped, discovery) = shipped(install);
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

struct Humpback {
    sim: Simulation,
    characters: CharacterPrefabs,
}

fn humpback() -> Humpback {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let (prefabs, characters) = content(&install);
    let path = install.root.join("Content/Submarines/Humpback.sub");
    let doc = abyssal_formats::sub_file::read_submarine_file(&path).expect("readable");
    let mut world = World::new();
    world
        .load_submarine(&doc.root, &prefabs, [0.0; 2])
        .expect("loads");
    let sim = Simulation::new(&world, &prefabs, SimOptions::default());
    Humpback { sim, characters }
}

impl Humpback {
    /// The sub's world offset (local → world).
    fn origin(&self) -> [f32; 2] {
        self.sim
            .physics()
            .submarine_world_position(0)
            .unwrap_or([0.0; 2])
    }

    /// A controlled human with an inventory (and an ID card) spawned at a
    /// sub-local point, settled for 1 s.
    fn human(&mut self, at: [f32; 2], id_card: bool) -> EntityId {
        let o = self.origin();
        let id = self
            .sim
            .spawn_character(&self.characters, "Human", [at[0] + o[0], at[1] + o[1]])
            .expect("human");
        assert!(
            self.sim
                .create_character_inventory(&self.characters, id, "")
        );
        if id_card {
            assert!(self.sim.spawn_item_in_inventory(id, "idcard").is_some());
        }
        assert!(
            self.sim
                .set_character_input(id, Some(MovementInput::default()))
        );
        for _ in 0..60 {
            self.sim.tick();
        }
        id
    }

    /// One tick with the cursor at a sub-local point.
    fn press(&mut self, ch: EntityId, at: [f32; 2], f: impl FnOnce(&mut InteractionInput)) {
        let o = self.origin();
        let mut input = InteractionInput::default();
        f(&mut input);
        self.sim
            .set_character_cursor(ch, Some([at[0] + o[0], at[1] + o[1]]));
        self.sim.set_interaction_input(ch, input);
        self.sim.tick();
        self.sim
            .set_interaction_input(ch, InteractionInput::default());
    }

    fn hover(&mut self, ch: EntityId, at: [f32; 2]) {
        for _ in 0..4 {
            self.press(ch, at, |_| {});
        }
    }

    fn collider(&self, ch: EntityId) -> [f32; 2] {
        let o = self.origin();
        let c = self
            .sim
            .snapshot()
            .characters
            .into_iter()
            .find(|c| c.id == ch)
            .expect("character")
            .collider
            .position;
        [c[0] - o[0], c[1] - o[1]]
    }

    /// An item's rect relative to the sub.
    fn rect(&self, item: u16) -> [f32; 4] {
        let o = self.origin();
        let (r, _) = self
            .sim
            .item_interaction_rects(EntityId(item))
            .expect("interaction data");
        [r[0] - o[0], r[1] - o[1], r[2], r[3]]
    }
}

fn unconscious(sim: &Simulation, ch: EntityId) -> bool {
    sim.snapshot()
        .characters
        .iter()
        .find(|c| c.id == ch)
        .and_then(|c| c.health.clone())
        .is_some_and(|h| h.unconscious)
}

fn bleeding(sim: &Simulation, ch: EntityId, limb_health: usize) -> f32 {
    let reg = sim.affliction_prefabs().expect("registry");
    sim.character_health(ch)
        .expect("health")
        .afflictions()
        .filter(|(a, l)| reg.prefabs[a.prefab].identifier == "bleeding" && *l == Some(limb_health))
        .map(|(a, _)| a.strength)
        .sum()
}

/// A human drags an unconscious crew member through Humpback's crew
/// quarters, then stops its bleeding with a bandage through the health
/// window.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn humpback_drag_and_bandage() {
    let mut h = humpback();
    let holder = h.human([-790.0, 40.0], false);
    let patient = h.human([-730.0, 40.0], false);
    h.sim.set_character_input(patient, None);
    for _ in 0..30 {
        h.sim.set_character_oxygen(patient, -60.0);
        h.sim.tick();
    }
    assert!(unconscious(&h.sim, patient), "suffocated");
    // Grab (§9.1): knocked down → draggable.
    assert!(h.sim.can_drag_character(holder, patient));
    let at = h.collider(patient);
    h.hover(holder, at);
    h.press(holder, at, |i| {
        i.grab = abyssal_sim::sim::interaction::KeyState {
            held: true,
            hit: true,
        };
    });
    assert_eq!(
        h.sim.interaction(holder).and_then(|v| v.selected_character),
        Some(patient)
    );
    // Let the pull settle (the patient is pulled to the holder's hands).
    for _ in 0..45 {
        h.sim.set_character_oxygen(patient, -60.0);
        h.sim.tick();
    }
    // Walk right for 2 s: the patient follows, the holder cannot outpace it.
    let start = h.collider(patient);
    h.sim.set_character_input(
        holder,
        Some(MovementInput {
            right: true,
            run: true,
            ..MovementInput::default()
        }),
    );
    for _ in 0..120 {
        h.sim.set_character_oxygen(patient, -60.0);
        h.sim
            .set_interaction_input(holder, InteractionInput::default());
        h.sim.tick();
    }
    h.sim
        .set_character_input(holder, Some(MovementInput::default()));
    let end = h.collider(patient);
    let gap = (h.collider(holder)[0] - end[0]).abs();
    eprintln!("patient moved {:.1} px, gap {gap:.1} px", end[0] - start[0]);
    assert!(end[0] - start[0] > 30.0, "dragged along");
    assert!(gap < 150.0, "kept close");
    assert_eq!(
        h.sim.interaction(holder).and_then(|v| v.selected_character),
        Some(patient)
    );
    // A bandage on a bleeding arm (medical-treatment.md §9.1).
    let e = h
        .sim
        .world()
        .resource::<EntityIndex>()
        .get(patient)
        .expect("entity");
    let arm = h
        .sim
        .world()
        .get::<Ragdoll>(e)
        .and_then(|rd| rd.limb_of_type(LimbType::LeftArm))
        .expect("left arm");
    assert!(
        h.sim
            .apply_affliction(patient, "bleeding", 20.0, Some(arm), false)
    );
    let reg = h.sim.affliction_prefabs().expect("registry");
    let limb_health = h
        .sim
        .character_health(patient)
        .expect("health")
        .afflictions()
        .find(|(a, _)| reg.prefabs[a.prefab].identifier == "bleeding")
        .and_then(|(_, l)| l)
        .expect("limb health");
    let bandage = h
        .sim
        .spawn_item_in_inventory(holder, "antibleeding1")
        .expect("bandage");
    h.sim
        .treat_limb_health(holder, patient, bandage, Some(limb_health))
        .expect("treated");
    for _ in 0..60 * 20 {
        h.sim.tick();
    }
    let left = bleeding(&h.sim, patient, limb_health);
    eprintln!("bleeding after 20 s: {left}");
    assert!(left < 0.01, "the bandage stopped the bleeding: {left}");
}
