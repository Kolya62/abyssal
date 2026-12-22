// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! A pet, an infected crew member and a painted wall as the player sees
//! them, on the install (`pets.md` §9, `afflictions.md` §7.2.1,
//! `decals.md` §12.3). `ABYSSAL_SHOTS=<folder>` keeps pictures of the HUD.
//! Run with `ABYSSAL_GAME_DIR=<install> cargo test --release -p abyssal
//! --bin abyssal pets_tests -- --ignored --nocapture`.

use std::path::Path;

use abyssal_config::Settings;
use abyssal_platform::{CaseInsensitiveResolver, GameInstall};
use abyssal_sim::sim::interaction::InteractionInput;
use abyssal_sim::{EntityId, Simulation};
use abyssal_ui::{DrawCmd, UiDrawList};
use abyssal_world::flow::JobContext;
use abyssal_world::round::test_round::build_test_round;
use abyssal_world::round::{BuiltRound, TestSetup};

use super::characters::{CharacterViews, FrameInputs, ViewRect};
use super::cpu_paint::Painter;
use super::hud::HudView;

fn load() -> crate::play::Content {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    crate::play::load_content(&install, &Settings::default()).expect("content")
}

fn round(content: &crate::play::Content) -> BuiltRound {
    let sub = super::viewer::find_sub(&content.install_root, Path::new("Humpback"));
    let setup = TestSetup {
        sub: sub.expect("a submarine"),
        reactor_on: false,
        supplies: None,
        supplies_seed: None,
        start_item_set: String::new(),
        unsynced_seed: 3,
        outpost: None,
        level: None,
    };
    let rc = crate::play::flow::round_content(content, &Settings::default());
    build_test_round(&rc, setup, &JobContext::detached()).expect("a round")
}

/// Sprites drawn for all characters.
fn sprites(content: &crate::play::Content, views: &mut CharacterViews, sim: &Simulation) -> usize {
    let characters = sim.snapshot().characters;
    let camera = abyssal_render::world::Camera {
        position: characters[0].collider.position,
        zoom: 0.01,
        rotation: 0.0,
    };
    let frame = views.frame(
        &content.characters,
        &FrameInputs {
            characters: &characters,
            alpha: 1.0,
            skin: &|_| None,
            invisible: &|_| false,
            ticks: 1,
            dt: 1.0 / 60.0,
            view: ViewRect::of(&camera, (1920, 1080)),
            zoom: camera.zoom,
            hull_ambient: &|_| None,
            items: &content.prefabs.items,
            focused: None,
            lights: None,
            holds: &|_, _, _, _| false,
        },
    );
    frame.sorted.len() + frame.deferred_sprites.len() + frame.deferred_meshes.len()
}

fn infect(sim: &mut Simulation, id: EntityId, strength: f32) {
    use abyssal_sim::sim::characters::health::{AttackAffliction, DamageTarget};
    let i = sim
        .affliction_prefabs()
        .and_then(|r| r.index("huskinfection"))
        .expect("the infection");
    let hit = [AttackAffliction::new(i, strength)];
    sim.damage_character(id, DamageTarget::Limb(0), &hit, 0.0, 1.0, None);
}

/// An appendage that grows out of a body is drawn from then on.
#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn a_grown_appendage_is_drawn() {
    let content = load();
    let mut round = round(&content);
    let root = content.install_root.clone();
    let resolver = CaseInsensitiveResolver::new();
    let mut views = CharacterViews::new(Box::new(move |raw| {
        resolver.resolve(&root.join(raw)).map(|r| r.path)
    }));
    for _ in 0..30 {
        round.sim.tick();
    }
    let before = sprites(&content, &mut views, &round.sim);
    round
        .sim
        .set_character_content(std::sync::Arc::new(content.characters.clone()));
    infect(&mut round.sim, round.info.crew[0], 80.0);
    for _ in 0..30 {
        round.sim.tick();
    }
    assert!(round.sim.has_appendage(round.info.crew[0]));
    let after = sprites(&content, &mut views, &round.sim);
    eprintln!("{before} sprites, {after} with the appendage");
    assert!(before > 0 && after > before);
}

/// The icon of a hungry pet, its name and what can be done with it.
#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn a_pet_shows_its_mood_and_that_it_can_be_played_with() {
    let content = load();
    let mut painter = Painter::from_env();
    let mut round = round(&content);
    let me = round.info.crew[0];
    round.sim.set_controlled(Some(me));
    round.sim.set_character_input(me, Some(Default::default()));
    for _ in 0..60 {
        round.sim.tick();
    }
    let at = round.sim.character_brief(me).expect("me").position;
    let pet = round
        .sim
        .spawn_creature(&content.characters, "Peanut", [at[0] + 60.0, at[1]], "a")
        .expect("a pet");
    for _ in 0..30 {
        round.sim.tick();
        let to = round.sim.character_brief(pet).map(|b| b.position);
        round.sim.set_character_cursor(me, to);
        round
            .sim
            .set_interaction_input(me, InteractionInput::default());
    }
    round.sim.pet_mut(pet).expect("a pet").hunger = 90.0;
    let focus = round.sim.interaction(me).and_then(|v| v.focused_character);
    assert_eq!(focus, Some(pet));
    for lang in ["English", "Russian", "German"] {
        for size in [(1920u32, 1080u32), (1280, 720)] {
            let settings = Settings {
                language: Some(lang.to_owned()),
                ..Settings::default()
            };
            let mut hud = HudView::new(&content, &settings, size).expect("hud");
            let camera = abyssal_render::world::Camera {
                position: at,
                zoom: size.1 as f32 / 1080.0,
                rotation: 0.0,
            };
            let none = |_: EntityId| None;
            for _ in 0..3 {
                hud.update(
                    &round.sim,
                    Some(me),
                    &content.prefabs,
                    &content.characters,
                    &camera,
                    size,
                    [0.0; 2],
                    (false, false, false),
                    &none,
                    1.0 / 60.0,
                );
            }
            let mut list = UiDrawList::new(size);
            hud.draw_world(&mut list);
            hud.draw_prompts(&mut list);
            if let Some(p) = &mut painter {
                p.save(&list, &format!("pet-{lang}-{}", size.1));
            }
            let other = hud.others().iter().find(|o| o.character == pet.0);
            let sky = other.map(|o| o.name_color);
            assert_eq!(
                sky,
                Some(abyssal_ui::Color::rgba(135, 206, 235, 255)),
                "a friend"
            );
            let mood = other.and_then(|o| o.mood.clone()).expect("a mood");
            assert_eq!(mood.style, "PetIcon.Hungry");
            let texts: Vec<(&String, [f32; 2])> = list
                .cmds
                .iter()
                .filter_map(|c| match c {
                    DrawCmd::Text { text, origin, .. } => Some((text, *origin)),
                    _ => None,
                })
                .collect();
            eprintln!("{lang} {size:?}: {texts:?}");
            assert!(texts.iter().any(|(t, _)| t.contains('[')), "no hint");
            for (t, o) in texts {
                assert!(
                    o[0] >= 0.0 && o[1] >= 0.0 && o[0] < size.0 as f32 && o[1] < size.1 as f32,
                    "{t} at {o:?}"
                );
            }
        }
    }
}
