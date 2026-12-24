// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Level object views (`docs/specs/level-objects.md` §11.1 "Client") on
//! hand-written prefabs.

use super::*;
use abyssal_content::level_objects::LevelObjectFile;
use abyssal_core::random::MtRandom;
use abyssal_world::level::Vec2;
use abyssal_xml::Document;

const PREFABS: &str = r#"<levelobjects>
  <a identifier="rock" fadeoutdepth="2000" spritecolor="200,100,50,255">
    <sprite texture="rock.png" sourcerect="0,0,100,40" origin="0.5,1"/>
  </a>
  <a identifier="weed" swingamount="90" swingfrequency="1" scaleoscillation="0.5,0"
     scaleoscillationfrequency="1">
    <sprite texture="weed.png" sourcerect="0,0,10,20"/>
    <deformablesprite texture="weed.png" sourcerect="0,0,30,60" origin="0.5,0" subdivisions="2,3">
      <spritedeformation type="inflate" resolution="3,3" scale="0.5"/>
    </deformablesprite>
    <lightsource range="100" color="255,128,0,255"/>
    <trigger><lightsource range="500"/></trigger>
  </a>
  <a identifier="current">
    <trigger radius="1000" force="0,2" forcemode="Acceleration" forcevelocitylimit="500"/>
    <trigger radius="1000" force="0.1" forcemode="Impulse"/>
    <trigger radius="1000" force="9" forcemode="LimitVelocity"/>
    <sound file="hum.ogg" position="0,100"/>
    <particleemitter particle="none"/>
  </a>
  <a identifier="silent"><trigger radius="10"/></a>
  <a identifier="trap" hidewhenbroken="true">
    <sprite texture="shut.png" sourcerect="0,0,10,20"/>
    <trigger radius="10">
      <lightsource range="300"/>
      <particleemitter particle="puff" particlespersecond="600"/>
      <sound file="snap.ogg"/>
      <overrideproperties><sprite texture="open.png" sourcerect="0,0,30,20"/></overrideproperties>
    </trigger>
  </a>
</levelobjects>"#;

fn object(prefab: usize, position: [f32; 3], sprite_index: i32) -> LevelObject {
    LevelObject {
        prefab,
        position,
        scale: 1.0,
        rotation: 0.0,
        sprite_index,
        parent_cave: None,
        triggers: Vec::new(),
    }
}

/// Views of hand-placed objects on a 20 000 × 20 000 grid.
fn views(objects: &[LevelObject]) -> LevelObjectViews {
    let doc = Document::parse(PREFABS).unwrap();
    let prefabs = Arc::new(LevelObjectPrefabs::build(&[LevelObjectFile {
        root: &doc.root,
        priority: 0,
        resolve: &|p| Some(p.into()),
    }]));
    let mut rng = MtRandom::from_u32(3);
    let noise = abyssal_core::perlin::noise_map();
    let mut out = LevelObjectViews {
        views: prefabs
            .prefabs
            .iter()
            .enumerate()
            .map(|(i, p)| PrefabView {
                sprites: vec![Some(i as u32); p.visual.sprites.len()],
                deformable: Some(100 + i as u32),
                lights: vec![
                    Some(LightView {
                        texture: 7,
                        origin: [0.5; 2],
                    });
                    p.visual.lights.len()
                ],
                overrides: p
                    .overrides
                    .iter()
                    .map(|o| {
                        let n = o.as_ref().map_or(0, |o| o.visual.sprites.len());
                        (vec![Some(50 + i as u32); n], None)
                    })
                    .collect(),
            })
            .collect(),
        objects: Vec::new(),
        grid: vec![Vec::new(); 100],
        size: [10, 10],
        bottom: 0.0,
        height: 20_000.0,
        tint: [0, 128, 255, 255],
        visible: Default::default(),
        shown: None,
        wait: 0.0,
        prefabs: Arc::clone(&prefabs),
    };
    let particles = ParticlePrefabs::default();
    for o in objects {
        out.add(o, &prefabs.prefabs[o.prefab], &particles, &mut rng, noise);
    }
    out
}

/// A 1920 × 1080 view around a point.
fn around(p: [f32; 2]) -> View {
    [p[0] - 960.0, p[1] + 540.0, 1920.0, 1080.0]
}

#[test]
fn layers_split_at_zero_and_minus_one_and_draw_far_to_near() {
    let at = |z| object(0, [5000.0, 5000.0, z], 0);
    let mut v = views(&[
        at(10.0),
        at(0.0),
        at(-0.01),
        at(-1.0),
        at(-1.5),
        at(2000.0),
        at(-3.0),
    ]);
    v.update_visible(around([5000.0, 5000.0]), 1.0, 0.0);
    assert_eq!(v.visible[LevelLayer::Back as usize], vec![5, 0, 1]);
    // The jitter of equal boxes is positive and tiny: −1 stays in the mid
    // layer.
    assert_eq!(v.visible[LevelLayer::Mid as usize], vec![2, 3]);
    assert_eq!(v.visible[LevelLayer::Front as usize], vec![4, 6]);
}

#[test]
fn lists_follow_the_covered_buckets_and_wait_when_zoomed_out() {
    let mut v = views(&[
        object(0, [1000.0, 1000.0, 0.0], 0),
        object(0, [15_000.0, 15_000.0, 0.0], 0),
    ]);
    v.update_visible(around([1000.0, 1000.0]), 1.0, 0.0);
    assert_eq!(v.visible[0], vec![0]);
    v.update_visible(around([15_000.0, 15_000.0]), 0.06, 0.1);
    assert_eq!(v.visible[0], vec![1]);
    // Zoom 0.06: the next refresh is 0.4 s away.
    v.update_visible(around([1000.0, 1000.0]), 0.06, 0.1);
    assert_eq!(v.visible[0], vec![1], "too soon");
    v.update_visible(around([1000.0, 1000.0]), 0.06, 0.4);
    assert_eq!(v.visible[0], vec![0]);
    // Outside the grid nothing is visible.
    v.update_visible(around([-9000.0, 1000.0]), 1.0, 0.0);
    assert!(v.visible.iter().all(Vec::is_empty));
}

#[test]
fn lists_are_capped_and_hold_an_object_once() {
    // Larger than a bucket, so it is in several.
    let mut big = object(0, [5000.0, 5000.0, 1.0], 0);
    big.scale = 60.0;
    let mut objects = vec![big];
    objects.extend((0..700).map(|i| object(0, [5000.0, 5000.0, 2.0 + i as f32], 0)));
    let mut v = views(&objects);
    v.update_visible(around([5000.0, 5000.0]), 1.0, 0.0);
    let list = &v.visible[0];
    assert_eq!(list.len(), MAX_VISIBLE);
    assert_eq!(list.iter().filter(|&&i| i == 0).count(), 1);
}

#[test]
fn objects_without_anything_to_show_are_left_out() {
    let mut silent = object(3, [5000.0, 5000.0, 0.0], -1);
    silent.triggers = vec![Vec2::new(5000.0, 5000.0)];
    let mut v = views(&[silent]);
    v.update_visible(around([5000.0, 5000.0]), 1.0, 0.0);
    assert!(v.visible.iter().all(Vec::is_empty));
}

#[test]
fn parallax_and_depth_colour() {
    // At depth 3000 an object moves 30 % less than the camera.
    let p = |cam: f32| parallax([1000.0, 0.0], 3000.0, [cam, 0.0])[0] - cam;
    assert!((p(100.0) - p(0.0) + 70.0).abs() < 1e-2);
    assert_eq!(parallax([10.0, 20.0], 0.0, [500.0, 0.0]), [10.0, 20.0]);
    let bytes = |z| {
        depth_color([200, 100, 50, 255], [0, 128, 255, 255], z, 2000.0)
            .map(|c| (c * 255.0).round() as u8)
    };
    assert_eq!(bytes(0.0), [200, 100, 50, 255]);
    assert_eq!(bytes(-5.0), [200, 100, 50, 255]);
    // Far: 200 × 0, trunc(100 × 128 ÷ 255), 50.
    assert_eq!(bytes(2000.0), [0, 50, 50, 255]);
    assert_eq!(bytes(1000.0), [100, 75, 50, 255]);
}

#[test]
fn sprites_stand_on_their_origin() {
    let mut o = object(0, [5000.0, 5000.0, 0.0], 0);
    o.scale = 2.0;
    let mut v = views(&[o]);
    v.update_visible(around([5000.0, 5000.0]), 1.0, 0.0);
    let mut frame = CharacterFrame::default();
    v.draw([5000.0, 5000.0], [1000.0, 0.0], 1.0, None, &mut frame);
    let run = &frame.level_objects[LevelLayer::Back as usize][0];
    let s = &run.sprites[0].sprite;
    assert_eq!(s.pivot, [4000.0, 5000.0], "in the drawn frame");
    assert_eq!(s.size, [200.0, 80.0]);
    // Origin (0.5, 1): the bottom centre is at the object's position.
    assert_eq!(s.offset, [-100.0, -80.0]);
    assert!(run.meshes.is_empty());
}

#[test]
fn runs_split_where_deformable_sprites_begin_and_end() {
    let mut v = views(&[
        object(0, [5000.0, 5000.0, 4.0], 0),
        object(1, [5000.0, 5000.0, 3.0], 0),
        object(1, [5000.0, 5000.0, 2.0], 0),
        object(0, [5000.0, 5000.0, 1.0], 0),
    ]);
    v.update_visible(around([5000.0, 5000.0]), 1.0, 0.0);
    let mut frame = CharacterFrame::default();
    v.draw([5000.0, 5000.0], [0.0; 2], 1.0, None, &mut frame);
    let runs = &frame.level_objects[LevelLayer::Back as usize];
    let counts: Vec<_> = runs
        .iter()
        .map(|r| (r.meshes.len(), r.sprites.len()))
        .collect();
    assert_eq!(counts, vec![(0, 1), (2, 2), (0, 1)]);
    let m = &runs[1].meshes[1].instance;
    assert_eq!((m.cells, m.grid_res), ([2.0, 3.0], [3.0, 3.0]));
    assert_eq!(m.grid_base, 9.0, "after the first mesh's grid");
    assert_eq!(m.origin, [15.0, 0.0]);
    assert_eq!(frame.grids.len(), 18);
}

#[test]
fn swing_and_pulse() {
    let v = views(&[object(1, [5000.0, 5000.0, 0.0], 0)]);
    let p = &v.prefabs.prefabs[1];
    let mut o = v.objects[0].clone();
    o.swing_phase = 0.0;
    o.pulse_phase = 0.0;
    let quarter = std::f32::consts::FRAC_PI_2;
    o.animate(p, quarter);
    assert!((o.shown_rotation - quarter).abs() < 1e-3, "90° at the peak");
    assert!((o.shown_scale[0] - 1.5).abs() < 1e-3);
    assert_eq!(o.shown_scale[1], 1.0);
}

#[test]
fn only_unbound_lights_shine_and_not_above_the_level() {
    let mut v = views(&[
        object(1, [5000.0, 5000.0, 1000.0], 0),
        object(1, [5000.0, 20_500.0, 0.0], 0),
    ]);
    let view = around([6000.0, 5000.0]);
    v.update_visible(view, 1.0, 0.0);
    let lights = v.lights(view, 0.0, [0.0; 2]);
    assert_eq!(lights.len(), 1);
    let l = &lights[0];
    assert!(l.behind_subs && !l.cast_shadows);
    assert_eq!(l.position, [5100.0, 5000.0], "with the parallax");
    assert_eq!((l.range, l.texture), (100.0, 7));
    let view = around([5000.0, 20_400.0]);
    v.shown = Some([0; 4]);
    v.visible = [vec![1], Vec::new(), Vec::new()];
    assert!(v.lights(view, 0.0, [0.0; 2]).is_empty(), "above the level");
}

#[test]
fn flow_takes_the_strongest_trigger_and_fades_with_distance() {
    let mut current = object(2, [5000.0, 5000.0, 0.0], -1);
    current.triggers = vec![Vec2::new(5000.0, 5000.0); 3];
    let mut v = views(&[current.clone(), current]);
    let centre = [5500.0, 5000.0];
    assert_eq!(v.flow(centre), [0.0; 2], "not visible yet");
    v.update_visible(around(centre), 1.0, 0.0);
    // Force 2 × 1000 limited to 500, half way to the radius; two objects.
    assert_eq!(v.flow(centre), [0.0, 500.0]);
    assert_eq!(v.flow([6100.0, 5000.0]), [0.0; 2]);
    let sounds = v.sounds();
    assert_eq!(sounds.len(), 2);
    assert_eq!(sounds[0].position, [5000.0, 5100.0]);
}

/// An object without a sprite is found from the world origin to where it
/// stands (original quirk, §4.8).
#[test]
fn spriteless_objects_span_from_the_origin() {
    let mut current = object(2, [9000.0, 9000.0, 0.0], -1);
    current.triggers = vec![Vec2::new(9000.0, 9000.0); 3];
    let mut v = views(&[current]);
    v.update_visible(around([3000.0, 3000.0]), 1.0, 0.0);
    assert_eq!(v.visible[0], vec![0]);
    v.update_visible(around([17_000.0, 3000.0]), 1.0, 0.0);
    assert!(v.visible[0].is_empty());
}

#[test]
fn local_points_turn_clockwise_with_the_object() {
    let mut placed = object(0, [100.0, 200.0, 0.0], 0);
    placed.rotation = std::f32::consts::FRAC_PI_2;
    placed.scale = 2.0;
    let v = views(&[placed]);
    // Up in the object's space is right in the world.
    let p = local_to_world(&v.objects[0], [0.0, 10.0]);
    assert!((p[0] - 120.0).abs() < 1e-3 && (p[1] - 200.0).abs() < 1e-3);
}

/// Light, emitter, sound and look of a trigger follow the simulation
/// (§2.4, §2.5, §6.2).
#[test]
fn a_trigger_switches_what_is_bound_to_it() {
    let at = [5000.0, 5000.0];
    let mut v = views(&[object(4, [at[0], at[1], 0.0], 0)]);
    let doc = Document::parse(
        r#"<prefabs><puff lifetime="5"><sprite texture="p.png" sourcerect="0,0,8,8"/></puff></prefabs>"#,
    )
    .unwrap();
    let mut particles = ParticleSystem::new(
        ParticlePrefabs::build(&[abyssal_content::prefabs::particles::ParticleFile {
            root: &doc.root,
            priority: 0,
            resolve: &|_| None,
        }]),
        1000,
        1,
    );
    let env = Env {
        view: [0.0, 10_000.0, 10_000.0, 10_000.0],
        ..Env::default()
    };
    let noise = abyssal_core::perlin::noise_map();
    let view = around(at);
    v.update_visible(view, 1.0, 0.0);
    let state = |on: bool| LevelObjectView {
        triggered: vec![on],
        fluctuation: vec![1.0],
        active: on.then_some(0),
        hidden: false,
        pushes: Vec::new(),
    };
    let texture = |v: &LevelObjectViews| {
        let mut frame = CharacterFrame::default();
        v.draw(at, [0.0; 2], 1.0, None, &mut frame);
        frame.level_objects[LevelLayer::Back as usize][0].sprites[0].texture
    };
    let mut emitted = 0;
    // Before the first state, off, on, off.
    for (s, on) in [
        (None, false),
        (Some(false), false),
        (Some(true), true),
        (Some(false), false),
    ] {
        if let Some(s) = s {
            v.set_states(&mut [(0, state(s))]);
        }
        let before = particles.count();
        for _ in 0..10 {
            v.tick(1.0 / 60.0, &mut particles, &env, noise);
        }
        assert_eq!(particles.count() > before, on, "emitter {s:?}");
        emitted = emitted.max(particles.count());
        assert_eq!(
            v.lights(view, 0.0, [0.0; 2]).len(),
            usize::from(on),
            "light {s:?}"
        );
        let sounds = v.sounds();
        assert_eq!((sounds.len(), sounds[0].on), (1, on), "sound {s:?}");
        assert_eq!(texture(&v), if on { 54 } else { 4 }, "sprite {s:?}");
    }
    assert!(emitted > 0);
    // Destroyed: it leaves the lists at once.
    let gone = LevelObjectView {
        hidden: true,
        ..state(false)
    };
    v.set_states(&mut [(0, gone)]);
    v.update_visible(view, 1.0, 0.0);
    assert!(v.visible[0].is_empty());
}
