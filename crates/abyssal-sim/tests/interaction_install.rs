// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The worked examples of `docs/specs/interaction.md` §16 on the install's
//! Humpback, and a human opening a door with integrated buttons. Ignored by
//! default; run with
//! `ABYSSAL_GAME_DIR=<install> cargo test -p abyssal-sim --test interaction_install -- --ignored`.

#![allow(clippy::print_stderr)]

use abyssal_content::characters::CharacterPrefabs;
use abyssal_content::prefabs::MapPrefabs;
use abyssal_platform::{CaseInsensitiveResolver, GameInstall};
use abyssal_sim::sim::characters::MovementInput;
use abyssal_sim::sim::interaction::{InteractionInput, KeyState};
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

fn hit() -> KeyState {
    KeyState {
        held: true,
        hit: true,
    }
}

/// §16.1: grabbing the central ladder 401 with W, climbing, letting go with
/// D. Deselect does not release it.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn humpback_central_ladder() {
    let mut h = humpback();
    let ladder = EntityId(401);
    let r = h.rect(401);
    assert_eq!(r, [624.0, 525.0, 11.0, 597.0], "ladder rect");
    let (_, triggers) = h.sim.item_interaction_rects(ladder).expect("rects");
    let o = h.origin();
    let t = triggers[0];
    assert_eq!(
        [t[0] - o[0], t[1] - o[1], t[2], t[3]],
        [604.0, 535.0, 45.0, 597.0]
    );
    let ch = h.human([612.0, 40.0], false);
    let pos = h.collider(ch);
    eprintln!("human at {pos:?}");
    h.press(ch, [0.0, 0.0], |_| {});
    let view = h.sim.interaction(ch).expect("view");
    assert_eq!(view.ladder_candidate, Some(ladder), "{view:?}");
    let d = h.sim.can_interact_with(ch, ladder).expect("reachable");
    eprintln!("distance to the rails: {d:.1} px");
    assert!(d <= 43.0, "within the secondary reach: {d}");
    let up = MovementInput {
        up: true,
        ..MovementInput::default()
    };
    h.sim.set_character_input(ch, Some(up));
    h.press(ch, [0.0, 0.0], |_| {});
    assert_eq!(h.sim.interaction(ch).expect("view").secondary, Some(ladder));
    let (_, rd) = h.sim.character(ch).expect("human");
    let g = rd.anim.ladder.expect("grip");
    assert_eq!(
        [g.left - o[0], g.top - o[1], g.width, g.height],
        [624.0, 525.0, 11.0, 597.0],
        "no stacking"
    );
    for _ in 0..120 {
        h.sim.tick();
    }
    let climbed = h.collider(ch);
    eprintln!("after 2 s of climbing: {climbed:?}");
    assert!(
        climbed[1] > pos[1] + 30.0,
        "climbed from {pos:?} to {climbed:?}"
    );
    // The closed hatch 395 (with buttons) on gap 416 stops the climber
    // (§8.6: ladders do not open hatches). Its buttons are within the
    // climber's reduced reach: a click with an ID card opens it.
    let hatch = EntityId(395);
    let hr = h.rect(395);
    let hatch_centre = [hr[0] + hr[2] / 2.0, hr[1] - hr[3] / 2.0];
    assert!(h.sim.spawn_item_in_inventory(ch, "idcard").is_some());
    h.hover(ch, hatch_centre);
    assert_eq!(
        h.sim.interaction(ch).expect("view").focused_item,
        Some(hatch)
    );
    h.press(ch, hatch_centre, |i| i.select = hit());
    let hatch_open = h
        .sim
        .snapshot()
        .doors
        .iter()
        .any(|d| d.id == hatch && d.open);
    assert!(hatch_open, "the climber opened the hatch");
    for _ in 0..120 {
        h.sim.tick();
    }
    let above = h.collider(ch);
    eprintln!("after the hatch opened: {above:?}");
    assert!(
        above[1] > climbed[1] + 60.0,
        "climbed through the hatch: {above:?}"
    );
    h.sim
        .set_character_input(ch, Some(MovementInput::default()));
    h.press(ch, [0.0, 0.0], |i| i.deselect = hit());
    assert_eq!(h.sim.interaction(ch).expect("view").secondary, Some(ladder));
    let right = MovementInput {
        right: true,
        ..MovementInput::default()
    };
    h.sim.set_character_input(ch, Some(right));
    h.press(ch, [0.0, 0.0], |_| {});
    assert_eq!(h.sim.interaction(ch).expect("view").secondary, None);
}

/// §16.2: the nav terminal 254 is focused at its centre, selected with a
/// click and deselected with the secondary button.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn humpback_nav_terminal() {
    let mut h = humpback();
    let terminal = EntityId(254);
    assert_eq!(h.rect(254), [1685.0, 134.0, 192.0, 152.0]);
    let ch = h.human([1760.0, 60.0], false);
    eprintln!("human at {:?}", h.collider(ch));
    // The terminal is displayed side by side with its linked sonar monitor
    // (`DisplaySideBySideWhenLinked`), so §3.4 step 7 answers with the
    // linked item's distance before its own (0, the body overlaps it).
    let d = h.sim.can_interact_with(ch, terminal).expect("reachable");
    eprintln!("distance (from the linked monitor): {d:.1} px");
    let at = [1781.0, 58.0];
    h.hover(ch, at);
    assert_eq!(
        h.sim.interaction(ch).expect("view").focused_item,
        Some(terminal)
    );
    h.press(ch, at, |i| i.select = hit());
    assert_eq!(
        h.sim.interaction(ch).expect("view").selected,
        Some(terminal)
    );
    // Use (E) with no screwdriver: the connection panel and repair
    // components lack their tool, nothing changes.
    h.press(ch, at, |i| i.use_key = hit());
    assert_eq!(
        h.sim.interaction(ch).expect("view").selected,
        Some(terminal)
    );
    h.press(ch, at, |i| i.deselect = hit());
    assert_eq!(h.sim.interaction(ch).expect("view").selected, None);
}

/// §16.3: the periscope 534 walks its user to x = 1331.5, aims the coilgun
/// (view target, camera offset 750) and lets go on Deselect.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn humpback_periscope() {
    let mut h = humpback();
    let scope = EntityId(534);
    assert_eq!(h.rect(534), [1333.0, 137.0, 67.0, 101.0]);
    let ch = h.human([1366.0, 90.0], false);
    let at = [1366.5, 86.5];
    h.hover(ch, at);
    assert_eq!(
        h.sim.interaction(ch).expect("view").focused_item,
        Some(scope)
    );
    h.press(ch, at, |i| i.select = hit());
    assert_eq!(h.sim.interaction(ch).expect("view").selected, Some(scope));
    for _ in 0..180 {
        h.sim.tick();
    }
    let p = h.collider(ch);
    eprintln!("periscope user at {p:?}");
    assert!((p[0] - 1331.5).abs() <= 12.0, "user position x {}", p[0]);
    h.press(ch, at, |_| {});
    let view = h.sim.interaction(ch).expect("view");
    eprintln!("view: {view:?}");
    assert_eq!(view.view_target, Some(EntityId(584)), "coilgun");
    assert!(view.camera.is_some_and(|(_, offset)| offset == 750.0));
    let (_, rd) = h.sim.character(ch).expect("human");
    assert!(rd.anim.state.using_item());
    assert_eq!(rd.anim.target_dir, 1.0, "faces right");
    h.press(ch, at, |i| i.deselect = hit());
    h.press(ch, at, |_| {});
    h.press(ch, at, |_| {});
    let view = h.sim.interaction(ch).expect("view");
    assert_eq!((view.selected, view.view_target), (None, None));
}

/// §16.4: the engineering cabinet 442 is selected; an item taken from it
/// needs access to the cabinet; a crowbar swings with Aim + Shoot.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn humpback_cabinet() {
    let mut h = humpback();
    let cabinet = EntityId(442);
    assert_eq!(h.rect(442), [-827.0, 112.0, 87.0, 187.0]);
    let ch = h.human([-790.0, 40.0], false);
    let at = [-783.0, 18.0];
    h.hover(ch, at);
    h.press(ch, at, |i| i.select = hit());
    assert_eq!(h.sim.interaction(ch).expect("view").selected, Some(cabinet));
    // A crowbar goes in and comes back out (the quick action is UI).
    let crowbar = h
        .sim
        .spawn_item_in_inventory(ch, "crowbar")
        .expect("crowbar");
    assert!(h.sim.put_in_container(cabinet, 0, crowbar, Some(ch)));
    assert!(
        h.sim.can_interact_with(ch, crowbar).is_some(),
        "access through the cabinet"
    );
    assert!(h.sim.put_in_character(ch, crowbar, None, Some(ch)));
    assert_eq!(h.sim.interaction(ch).expect("view").selected, Some(cabinet));
}

/// A human with an ID card clicks a door with integrated buttons (263, no
/// circuit wired to it) and the door opens; without the card nothing
/// happens.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn humpback_human_opens_a_door_with_buttons() {
    let mut h = humpback();
    let door = EntityId(263);
    let r = h.rect(263);
    eprintln!("door rect {r:?}");
    let centre = [r[0] + r[2] / 2.0, r[1] - r[3] / 2.0];
    let ch = h.human([r[0] - 30.0, r[1] - 100.0], false);
    eprintln!("human at {:?}", h.collider(ch));
    h.hover(ch, centre);
    assert_eq!(
        h.sim.interaction(ch).expect("view").focused_item,
        Some(door)
    );
    h.press(ch, centre, |i| i.select = hit());
    let open = |h: &Humpback| {
        h.sim
            .snapshot()
            .doors
            .iter()
            .find(|d| d.id == door)
            .expect("door")
            .open
    };
    assert!(!open(&h), "no ID card: no access");
    assert!(h.sim.spawn_item_in_inventory(ch, "idcard").is_some());
    h.press(ch, centre, |i| i.select = hit());
    assert!(open(&h), "the door opened");
    for _ in 0..60 {
        h.sim.tick();
    }
    let amount = h
        .sim
        .snapshot()
        .doors
        .iter()
        .find(|d| d.id == door)
        .expect("door")
        .amount;
    assert!(amount >= 1.0, "fully open after 1 s: {amount}");
}
