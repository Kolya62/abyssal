// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Background creatures on hand-written prefabs (`level-creatures.md` §12).

use abyssal_content::level_objects::LevelObjectFile;
use abyssal_xml::Document;

use super::*;

const PREFABS: &str = r#"<backgroundcreatures>
  <fish speed="50" swarmmin="3" swarmmax="3" swarmradius="300" wanderamount="1"
        mindepth="4000" maxdepth="6000">
    <sprite texture="fish.png" sourcerect="0,0,100,50"/>
  </fish>
  <whale speed="10" maxcount="1" mindepth="9000" maxdepth="9500" commonness="100">
    <sprite texture="whale.png" sourcerect="0,0,400,200"/>
    <lightsprite texture="whale.png" sourcerect="0,200,400,200"/>
  </whale>
</backgroundcreatures>"#;

fn prefabs() -> Vec<BackgroundCreature> {
    let doc = Document::parse(PREFABS).expect("fixture");
    let all = BackgroundCreatures::build(&[LevelObjectFile {
        root: &doc.root,
        priority: 0,
        resolve: &|p| Some(p.into()),
    }]);
    all.prefabs
}

fn groups_of(amount: i32) -> (Vec<Creature>, Vec<Vec<usize>>) {
    let points = [Vec2::new(5000.0, 5000.0)];
    let mut synced = MtRandom::from_u32(11);
    let mut rng = MtRandom::from_u32(12);
    let weight = |p: &BackgroundCreature| p.commonness;
    spawn(&prefabs(), &weight, &points, amount, &mut synced, &mut rng)
}

/// §12.3: groups near the waypoints; a kind stops once there are more of it
/// than its limit.
#[test]
fn groups_come_until_a_kind_is_used_up() {
    let (all, groups) = groups_of(20);
    let whales = all.iter().filter(|c| c.prefab == 1).count();
    assert_eq!(whales, 2, "one more than `maxcount`");
    assert_eq!(all.len(), 2 + 18 * 3);
    assert_eq!(groups.len(), 18);
    for c in &all {
        let d = (c.position[0] - 5000.0).hypot(c.position[1] - 5000.0);
        assert!(d < 200.0 + 300.0 + 5.0, "{d}");
        let range = [[4000.0, 6000.0], [9000.0, 9500.0]][c.prefab];
        assert!(c.depth >= range[0] && c.depth <= range[1]);
    }
    // Always the same ones.
    let places = |(all, _): (Vec<Creature>, _)| -> Vec<[f32; 2]> {
        all.iter().map(|c| c.position).collect()
    };
    assert_eq!(places(groups_of(20)), places(groups_of(20)));
}

fn swimmers() -> BackCreatures {
    let (creatures, groups) = groups_of(20);
    BackCreatures {
        prefabs: Arc::new(BackgroundCreatures {
            prefabs: prefabs(),
            errors: Vec::new(),
        }),
        textures: vec![[Some(1), None, None, None], [Some(2), Some(3), None, None]],
        creatures,
        groups,
        visible: Vec::new(),
        look: 0.0,
        time: 0.0,
        rng: MtRandom::from_u32(5),
        tint: [0, 0, 100, 255],
    }
}

/// §12.6: the deeper, the smaller, the paler and the nearer to the view's
/// centre; lights keep their colour.
#[test]
fn depth_changes_the_picture() {
    let mut b = swimmers();
    b.look_around([0.0, 10_000.0, 10_000.0, 10_000.0], [5000.0, 5000.0]);
    let depths: Vec<f32> = b.depths(1.0).iter().map(|(_, d)| *d).collect();
    assert_eq!(depths.len(), b.creatures.len());
    assert!(depths.windows(2).all(|w| w[0] >= w[1]), "deepest first");
    assert!(b.depths(0.04).is_empty(), "too far away");
    let (whale, _) = b.depths(1.0)[0];
    let c = &mut b.creatures[whale];
    (c.position, c.depth, c.velocity) = ([7000.0, 5000.0], 9000.0, [-5.0, 0.0, 0.0]);
    c.flipped = true;
    let mut frame = CharacterFrame::default();
    let p = b.draw(whale, [5000.0, 5000.0], [100.0, 0.0], &mut frame);
    let s = p.sprite.expect("a sprite").sprite;
    assert!((s.pivot[0] - 5100.0).abs() < 0.01, "{:?}", s.pivot);
    assert!((s.size[0] - 40.0).abs() < 0.01, "{:?}", s.size);
    assert_eq!(s.src, [400.0, 0.0, -400.0, 200.0], "mirrored");
    assert!(s.rotation.abs() < 1e-5 || (s.rotation.abs() - std::f32::consts::TAU).abs() < 1e-5);
    let bytes = s.color.map(|v| (v * 255.0).round() as u8);
    assert_eq!(bytes, [25, 25, 115, 255]);
    let light = p.light.expect("a light").sprite;
    assert_eq!(light.color, [1.0; 4]);
    assert!(p.mesh.is_none() && p.light_mesh.is_none());
}
