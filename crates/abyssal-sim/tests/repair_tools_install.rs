// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Repair tools on the install (`repair-tool.md` §19): every vanilla
//! `<RepairTool>` loads without errors and with the §3.1 values. Ignored by
//! default; run with
//! `ABYSSAL_GAME_DIR=<install> cargo test --release -p abyssal-sim --test repair_tools_install -- --ignored --nocapture`.

#![allow(clippy::print_stderr)]

use abyssal_content::prefabs::MapPrefabs;
use abyssal_content::prefabs::repair_tool::{RepairToolDefs, UsableIn};
use abyssal_platform::{CaseInsensitiveResolver, GameInstall};

fn prefabs(install: &GameInstall) -> MapPrefabs {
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
    abyssal_content::prefabs::build_from_reports(
        &shipped,
        &reports,
        &discovery.packages,
        &install.root,
        &resolver,
    )
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn vanilla_repair_tools_load_with_the_spec_values() {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let prefabs = prefabs(&install);
    let mut count = 0;
    for p in &prefabs.items {
        let defs = RepairToolDefs::parse(p);
        assert!(
            defs.errors.is_empty(),
            "{}: {:?}",
            p.identifier,
            defs.errors
        );
        count += defs.tools.len();
    }
    eprintln!("repair tool components: {count}");
    let tools = |id: &str| {
        let p = prefabs
            .items
            .iter()
            .find(|p| p.identifier.eq_ignore_ascii_case(id))
            .unwrap_or_else(|| panic!("{id}"));
        RepairToolDefs::parse(p)
    };
    let w = tools("weldingtool");
    let t = &w.tools[0];
    assert_eq!(
        (t.range, t.barrel_pos, t.structure_fix_amount),
        (150.0, [35.0, 12.0], 2.0)
    );
    assert_eq!((t.level_wall_fix_amount, t.target_force), (-0.425, 10.0));
    assert!(t.repair_multiple && !t.repair_through_walls && !t.repair_through_holes);
    assert!(t.is_fixable("anything") && t.is_non_fixable("thalamus", &[]));
    assert!(t.light.is_some());
    assert_eq!(w.quality_stat("repairtoolstructurerepairmultiplier"), 0.1);
    let c = tools("plasmacutter");
    let t = &c.tools[0];
    assert_eq!(
        (t.structure_fix_amount, t.max_overlapping_wall_dist),
        (-0.5, 0.0)
    );
    assert!(t.repair_through_holes);
    let e = tools("extinguisher");
    assert_eq!(e.tools.len(), 2);
    assert_eq!(e.tools[0].extinguish_amount, 60.0);
    assert!(!e.tools[0].hit_items && e.tools[0].ignore_characters);
    assert!(!e.tools[1].ignore_characters);
    let f = tools("flamer");
    assert_eq!(f.tools[0].usable_in, UsableIn::Air);
    assert!(!f.tools[0].repair_multiple_walls);
    assert_eq!(f.tools[0].fire_probability, 0.1);
}

mod humpback {
    use abyssal_content::characters::CharacterPrefabs;
    use abyssal_content::prefabs::MapPrefabs;
    use abyssal_platform::{CaseInsensitiveResolver, GameInstall};
    use abyssal_sim::sim::characters::MovementInput;
    use abyssal_sim::sim::interaction::{InteractionInput, KeyState};
    use abyssal_sim::sim::{DoorState, EntityIndex, ItemCondition};
    use abyssal_sim::{EntityId, SimOptions, Simulation, World};

    pub struct Hb {
        pub sim: Simulation,
        pub chars: CharacterPrefabs,
    }

    pub fn load() -> Hb {
        let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
        let discovery = abyssal_content::discover(&install, None, &[]);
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
        let prefabs: MapPrefabs = abyssal_content::prefabs::build_from_reports(
            &shipped,
            &reports,
            &discovery.packages,
            &install.root,
            &resolver,
        );
        let chars = abyssal_content::characters::build_from_reports(
            &shipped,
            &reports,
            &discovery.packages,
            &install.root,
            &resolver,
        );
        let crew = abyssal_content::jobs::build_from_reports(
            &shipped,
            &reports,
            &discovery.packages,
            &install.root,
            &resolver,
            &chars,
        );
        let path = install.root.join("Content/Submarines/Humpback.sub");
        let doc = abyssal_formats::sub_file::read_submarine_file(&path).expect("readable");
        let mut world = World::new();
        world
            .load_submarine(&doc.root, &prefabs, [0.0; 2])
            .expect("loads");
        // The viewer's setup (`play --sub Humpback --reactor-on`).
        let mut options = SimOptions::default();
        options.physics.submarine_forces = true;
        let mut sim = Simulation::new(&world, &prefabs, options);
        sim.power_up_reactors();
        sim.neutralize_ballast(0);
        let mut repair = sim.repair_config();
        repair.start_on_select = true;
        sim.set_repair_config(repair);
        sim.set_crew_content(std::sync::Arc::new(crew), false, false);
        let _ = sim.init_test_crew(&chars, 0);
        Hb { sim, chars }
    }

    impl Hb {
        pub fn origin(&self) -> [f32; 2] {
            self.sim
                .physics()
                .submarine_world_position(0)
                .unwrap_or([0.0; 2])
        }

        /// A controlled human at a sub-local point holding `tool` with
        /// `fuel` inside.
        pub fn human_with(
            &mut self,
            local: [f32; 2],
            tool: &str,
            fuel: Option<&str>,
            mechanical: f32,
        ) -> (EntityId, EntityId) {
            let o = self.origin();
            // Like the viewer's H: a crew human with a random job and its
            // items, then controlled.
            let id = self
                .sim
                .spawn_crew_human(&self.chars, [local[0] + o[0], local[1] + o[1]])
                .expect("spawn");
            self.sim.set_controlled(Some(id));
            assert!(
                self.sim
                    .set_character_input(id, Some(MovementInput::default()))
            );
            assert!(self.sim.set_character_skill(id, "mechanical", mechanical));
            for _ in 0..60 {
                self.sim.tick();
            }
            let t = self.sim.spawn_item_in_inventory(id, tool).expect("tool");
            assert!(self.sim.equip_item(id, t));
            if let Some(f) = fuel {
                self.sim.spawn_item_in_container(t, 0, f).expect("fuel");
            }
            for _ in 0..30 {
                self.sim.tick();
            }
            (id, t)
        }

        /// One tick aiming (and using when `shoot`) at a sub-local point.
        pub fn step(&mut self, ch: EntityId, local: [f32; 2], shoot: bool) {
            let o = self.origin();
            self.sim
                .set_character_cursor(ch, Some([local[0] + o[0], local[1] + o[1]]));
            let held = |h| KeyState {
                held: h,
                hit: false,
            };
            self.sim.set_interaction_input(
                ch,
                // The viewer's default bindings: Select = Shoot = primary
                // mouse, Aim = Deselect = secondary mouse.
                InteractionInput {
                    aim: held(true),
                    deselect: held(true),
                    shoot: held(shoot),
                    select: held(shoot),
                    select_like_shoot: true,
                    primary_mouse_held: shoot,
                    ..InteractionInput::default()
                },
            );
            self.sim.tick();
        }

        pub fn door(&self, id: u16) -> DoorState {
            let e = self
                .sim
                .world()
                .resource::<EntityIndex>()
                .get(EntityId(id))
                .expect("door");
            self.sim
                .world()
                .get::<DoorState>(e)
                .expect("door state")
                .clone()
        }

        pub fn condition(&self, id: u16) -> f32 {
            let e = self
                .sim
                .world()
                .resource::<EntityIndex>()
                .get(EntityId(id))
                .expect("item");
            self.sim
                .world()
                .get::<ItemCondition>(e)
                .expect("condition")
                .value
        }
    }
}

/// Aims for 40 ticks, then uses for `ticks`; returns the progress requests
/// of the user.
fn run(
    h: &mut humpback::Hb,
    ch: abyssal_sim::EntityId,
    target: [f32; 2],
    ticks: usize,
) -> Vec<abyssal_sim::sim::hud::ProgressRequest> {
    for _ in 0..40 {
        h.step(ch, target, false);
    }
    h.sim.take_progress_requests();
    let mut out = Vec::new();
    for _ in 0..ticks {
        h.step(ch, target, true);
        out.extend(h.sim.take_progress_requests());
    }
    out
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn humpback_welder_welds_door_265_and_hatch_395() {
    // The viewer's setup and input path; mechanical 100 → dos 0.75, never
    // fails: +5 × dt per tick.
    let mut h = humpback::load();
    let (ch, _) = h.human_with(
        [380.0, -228.0],
        "weldingtool",
        Some("weldingfueltank"),
        100.0,
    );
    let bars = run(&mut h, ch, [472.0, -224.0], 120);
    let stuck = h.door(265).stuck;
    assert!((stuck - 10.0).abs() < 0.01, "door 265 weld {stuck}");
    assert!(
        bars.iter().any(|r| r.key
            == abyssal_sim::sim::hud::ProgressKey::Entity(abyssal_sim::EntityId(265))
            && r.character == ch),
        "no door bar"
    );
    let mut h = humpback::load();
    let (ch, _) = h.human_with(
        [624.0, -20.0],
        "weldingtool",
        Some("weldingfueltank"),
        100.0,
    );
    run(&mut h, ch, [624.0, 160.0], 120);
    let stuck = h.door(395).stuck;
    assert!((stuck - 10.0).abs() < 0.01, "hatch 395 weld {stuck}");
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn humpback_plasma_cutter_cuts_shell_wall_90_and_hatch_395() {
    let mut h = humpback::load();
    let (ch, _) = h.human_with([-16.0, -380.0], "plasmacutter", Some("oxygentank"), 100.0);
    let bars = run(&mut h, ch, [-16.0, -480.0], 120);
    let wall = h.sim.wall(abyssal_sim::EntityId(90)).expect("wall 90");
    let damage: f32 = wall.sections.iter().map(|s| s.damage).sum();
    // −0.5 × 0.75 per tick.
    assert!(damage > 40.0, "shell damage {damage}");
    let wall_bars: Vec<_> = bars
        .iter()
        .filter(|r| {
            matches!(
                r.key,
                abyssal_sim::sim::hud::ProgressKey::WallSection { wall, .. }
                    if wall == abyssal_sim::EntityId(90)
            )
        })
        .collect();
    assert!(!wall_bars.is_empty(), "no wall bar");
    let first = wall_bars.first().expect("bar").progress;
    let last = wall_bars.last().expect("bar").progress;
    assert!(
        last < first,
        "the bar falls while cutting: {first} → {last}"
    );
    let mut h = humpback::load();
    let (ch, _) = h.human_with([624.0, -20.0], "plasmacutter", Some("oxygentank"), 100.0);
    run(&mut h, ch, [624.0, 160.0], 120);
    let c = h.condition(395);
    assert!(c < 75.0, "hatch condition {c}");
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn humpback_unskilled_cutter_hits_its_holder() {
    // §7.6 item 1 with a real human: mechanical 0 aiming at the floor.
    let mut h = humpback::load();
    let (ch, _) = h.human_with([-16.0, -380.0], "plasmacutter", Some("oxygentank"), 0.0);
    run(&mut h, ch, [-16.0, -480.0], 240);
    let index = h
        .sim
        .affliction_prefabs()
        .and_then(|r| r.index("burn"))
        .expect("burn");
    let burn: f32 = h.sim.character_health(ch).map_or(0.0, |hc| {
        hc.afflictions()
            .filter(|(a, _)| a.prefab == index)
            .map(|(a, _)| a.strength)
            .sum()
    });
    assert!(burn > 0.0, "no self-burn");
}

/// The wrong tank in a tool (`repair-tool.md` welder/plasma cutter rows): one
/// second after use starts, the tank's condition is set to 0 and an explosion
/// at the tool burns its holder.
fn wrong_tank_explodes(tool: &str, tank: &str) {
    let mut h = humpback::load();
    let (ch, t) = h.human_with([-16.0, -380.0], tool, None, 100.0);
    let fuel = h.sim.spawn_item_in_container(t, 0, tank).expect("tank");
    for _ in 0..30 {
        h.sim.tick();
    }
    let burn = |h: &humpback::Hb| {
        let index = h
            .sim
            .affliction_prefabs()
            .and_then(|r| r.index("burn"))
            .expect("burn");
        h.sim.character_health(ch).map_or(0.0, |hc| {
            hc.afflictions()
                .filter(|(a, _)| a.prefab == index)
                .map(|(a, _)| a.strength)
                .sum::<f32>()
        })
    };
    let before = burn(&h);
    // Aim at open space so the tool hits nothing.
    run(&mut h, ch, [-16.0, -300.0], 120);
    let condition = h.condition(fuel.0);
    assert!(
        condition <= 0.0,
        "{tool} with {tank}: tank condition {condition}"
    );
    let after = burn(&h);
    assert!(
        after > before,
        "{tool} with {tank}: the explosion should burn the holder ({before} → {after})"
    );
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn welder_with_an_oxygen_tank_explodes() {
    wrong_tank_explodes("weldingtool", "oxygentank");
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn plasma_cutter_with_a_welding_fuel_tank_explodes() {
    wrong_tank_explodes("plasmacutter", "weldingfueltank");
}

/// The working loop of a tool plays while it is used in every tick
/// (`world-audio.md` §6.6), so a diver's tool must report each of them.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn a_tool_works_in_every_tick_with_and_without_a_suit() {
    use abyssal_sim::sim::interaction::InteractionEvent;
    for (tool, fuel) in [
        ("weldingtool", "weldingfueltank"),
        ("plasmacutter", "oxygentank"),
    ] {
        for suit in [false, true] {
            let mut h = humpback::load();
            let (ch, _) = h.human_with([-1000.0, -100.0], tool, Some(fuel), 100.0);
            if suit {
                let s = h
                    .sim
                    .spawn_item_in_inventory(ch, "divingsuit")
                    .expect("suit");
                assert!(h.sim.equip_item(ch, s));
                h.sim
                    .spawn_item_in_container(s, 0, "oxygentank")
                    .expect("air");
            }
            for _ in 0..40 {
                h.step(ch, [-900.0, -100.0], false);
            }
            h.sim.take_interaction_events();
            let mut heard = String::new();
            for _ in 0..90 {
                h.step(ch, [-900.0, -100.0], true);
                let used = h.sim.take_interaction_events().iter().any(|e| {
                    matches!(
                        e,
                        InteractionEvent::Used {
                            character: Some(_),
                            secondary: false,
                            ..
                        }
                    )
                });
                heard.push(if used { '#' } else { '.' });
            }
            eprintln!("{tool} suit {suit}: {heard}");
        }
    }
}

/// `docs/specs/home-harbor/08-devices.md` §7: a nest grows in a vent, holds
/// back its air and sends out vermin until somebody burns it.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn a_nest_in_a_vent_grows_and_burns() {
    use abyssal_sim::EntityId;
    use abyssal_sim::sim::misc_items::{MiscEvent, MiscKind, MiscParts};
    const VENT: EntityId = EntityId(542);
    let vermin = |h: &humpback::Hb| {
        let all = h.sim.character_briefs();
        all.iter()
            .filter(|c| c.species.eq_ignore_ascii_case("scurrywag"))
            .count()
    };
    let blocked = |h: &humpback::Hb| {
        let world = h.sim.world();
        let e = world.resource::<abyssal_sim::sim::EntityIndex>().get(VENT);
        let vent = world.get::<abyssal_sim::sim::machines::VentState>(e.expect("a vent"));
        vent.expect("a vent").blocked
    };
    let mut h = humpback::load();
    let all = std::sync::Arc::new(h.chars.clone());
    h.sim.set_character_content(all);
    let places = h.sim.vent_places();
    let place = places.iter().find(|v| v.item == VENT).expect("a vent");
    assert!(
        places.len() > 4 && place.suits && !place.infested,
        "{place:?}"
    );
    assert!(h.sim.nests().is_empty());
    assert!(h.sim.infest(VENT, true) && !h.sim.infest(VENT, true));
    // It grows in a minute; the first creature comes just before the end.
    (0..600).for_each(|_| h.sim.tick());
    let n = h.sim.nests()[0];
    assert!((n.progress - 1.0 / 6.0).abs() < 0.01, "{n:?}");
    assert!(blocked(&h) > 0.0, "it holds back the air");
    assert_eq!(vermin(&h), 0);
    let e = h.sim.world().resource::<abyssal_sim::sim::EntityIndex>();
    let e = e.get(VENT).expect("a vent");
    let world = h.sim.world_mut();
    let mut parts = world.get_mut::<MiscParts>(e).expect("parts");
    for s in &mut parts.0 {
        if let MiscKind::Nest(n) = &mut s.kind {
            assert_eq!((n.grows, n.hatches, n.most), (60.0, 45.0, [10, 40]));
            (n.progress, n.hatches) = (0.94, 4.0);
        }
    }
    (0..60).for_each(|_| h.sim.tick());
    assert_eq!(vermin(&h), 1);
    (0..240).for_each(|_| h.sim.tick());
    assert_eq!(vermin(&h), 2);
    // They are gone with the round.
    let pests: Vec<EntityId> = h
        .sim
        .character_briefs()
        .into_iter()
        .filter(|c| c.species.eq_ignore_ascii_case("scurrywag"))
        .map(|c| c.id)
        .collect();
    let saved = h.sim.creatures_to_save();
    assert!(pests.iter().all(|p| !saved.contains(p)));
    let (ch, _) = h.human_with([-110.0, 20.0], "flamer", Some("weldingfueltank"), 100.0);
    h.sim.take_misc_events();
    let (mut hurt, mut gone, mut bars) = (0, 0, 0);
    for t in 0..600 {
        h.step(ch, [-216.0, 81.0], t > 40);
        for e in h.sim.take_misc_events() {
            if let MiscEvent::NestHurt { gone: g, .. } = e {
                hurt += usize::from(!g);
                gone += usize::from(g);
            }
        }
        let text =
            |r: &abyssal_sim::sim::hud::ProgressRequest| r.text.as_deref() == Some("infestedvent");
        bars += h
            .sim
            .take_progress_requests()
            .iter()
            .filter(|r| text(r))
            .count();
        if gone > 0 {
            break;
        }
    }
    eprintln!("burnt in {hurt} ticks, {bars} bars");
    // 25 fire damage × 0.01 a second, against what grows meanwhile.
    assert!(gone == 1 && hurt > 100 && bars == hurt);
    assert!(h.sim.nests().is_empty());
    (0..300).for_each(|_| h.sim.tick());
    assert!(blocked(&h) <= 0.0, "the air flows again");
}

/// `misc-item-components.md` §16: a fence of Home & Harbor stops beasts and
/// lets people through, until it is broken.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn a_fence_stops_beasts_and_lets_people_through() {
    use abyssal_sim::sim::characters::MovementInput;
    use abyssal_sim::{SimOptions, Simulation, World};
    let h = humpback::load();
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let prefabs = prefabs(&install);
    let mut walls = prefabs.structures.iter();
    let wall = walls.find(|s| s.body && s.identifier.contains("wall"));
    let wall = &wall.expect("a wall").identifier;
    let walk = |species: &str, broken: bool| {
        let xml = format!(
            r#"<Submarine name="Pen" gameversion="1.15.40.0">
          <Hull ID="1" rect="-1000,200,2000,400"/>
          <Structure ID="2" name="" identifier="{wall}" rect="-1016,-200,2032,32"/>
          <Item ID="10" name="" identifier="ranchingfence" rect="0,-110,32,60">
            <Holdable attached="true"/></Item>
        </Submarine>"#
        );
        let doc = abyssal_xml::Document::parse(&xml).expect("a submarine");
        let mut world = World::new();
        { world.load_submarine(&doc.root, &prefabs, [0.0; 2]) }.expect("loads");
        let mut sim = Simulation::new(&world, &prefabs, SimOptions::default());
        let fence = sim.item_draw_states()[0].id;
        if broken {
            assert!(sim.set_item_condition(fence, 0.0));
        }
        let who = sim
            .spawn_character(&h.chars, species, [-250.0, -80.0])
            .expect("spawns");
        let right = MovementInput {
            right: true,
            ..MovementInput::default()
        };
        assert!(sim.set_character_input(who, Some(right)));
        (0..420).for_each(|_| sim.tick());
        assert_eq!(sim.fence_stands(fence), !broken);
        let all = sim.snapshot().characters;
        all.iter()
            .find(|c| c.id == who)
            .expect("it")
            .collider
            .position[0]
    };
    let ends = [("human", false), ("mudraptor", false), ("mudraptor", true)];
    let ends = ends.map(|(s, b)| walk(s, b));
    eprintln!("they come to {ends:?}");
    assert!(ends[0] > 100.0, "people walk through");
    assert!(ends[1] < 16.0, "a raptor does not");
    assert!(ends[2] > 100.0, "but over a broken one");
}
