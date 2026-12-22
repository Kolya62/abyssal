// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The shining parts of held items (`light-component.md` §9.4) on the
//! install. With `ABYSSAL_SHOTS=<folder>` and `ABYSSAL_SHOTS_GPU=1`
//! pictures through the real renderer.

use abyssal_platform::CaseInsensitiveResolver;
use abyssal_sim::sim::interaction::{InteractionInput, KeyState};

use super::characters::{CharacterViews, FrameInputs, ViewRect};
use super::prosthesis_tests::{load, photograph, round};

#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
#[allow(clippy::print_stderr)]
fn a_glowstick_glows_in_the_hand() {
    let content = load();
    let mut round = round(&content);
    let me = round.info.crew[0];
    let sim = &mut round.sim;
    sim.set_controlled(Some(me));
    sim.set_character_input(me, Some(Default::default()));
    let stick = sim.spawn_item_in_inventory(me, "glowstick").expect("it");
    assert!(sim.equip_item(me, stick));
    // Shaken once, it shines.
    for held in [false, true, true, false] {
        let key = KeyState { hit: held, held };
        sim.set_interaction_input(
            me,
            InteractionInput {
                shoot: key,
                use_key: key,
                use_like_shoot: true,
                ..InteractionInput::default()
            },
        );
        sim.tick();
    }
    let root = content.install_root.clone();
    let resolver = CaseInsensitiveResolver::new();
    let mut views = CharacterViews::new(Box::new(move |raw| {
        resolver.resolve(&root.join(raw)).map(|r| r.path)
    }));
    for (side, name) in [(200.0, "right"), (-200.0, "left")] {
        let at = sim.character_brief(me).expect("me").position;
        sim.set_character_cursor(me, Some([at[0] + side, at[1]]));
        for _ in 0..90 {
            sim.tick();
        }
        let lights = sim.lights_of(&[stick]);
        assert!(
            lights.iter().any(|l| l.enabled && l.brightness > 0.0),
            "{lights:?}"
        );
        let mut characters = sim.snapshot().characters;
        characters.retain(|c| c.id == me);
        let held = &characters[0].held[0];
        let pose = held.pose.expect("in the hand");
        assert_eq!(pose.dir, f32::signum(side));
        let camera = abyssal_render::world::Camera {
            position: characters[0].collider.position,
            zoom: 4.0,
            rotation: 0.0,
        };
        let mut count = |lit: bool| {
            views.set_held_lights(if lit {
                sim.lights_of(&[stick])
            } else {
                Vec::new()
            });
            let mut frame = views.frame(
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
            frame.textures = views.textures().to_vec();
            let n = frame.sorted.len() + frame.deferred_sprites.len();
            let what = if lit { "glow" } else { "dark" };
            photograph(frame, camera, &format!("glowstick-{what}-{name}"));
            n
        };
        let (dark, lit) = (count(false), count(true));
        eprintln!("{name}: {dark} sprites, {lit} with the glow");
        assert!(lit > dark);
    }
}
