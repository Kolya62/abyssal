// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Tests of the character draw lists against the rules and worked examples
//! of `docs/specs/character-rendering.md` (hand-written fixtures).

use super::*;
use abyssal_render::world::characters::CharacterFrame;
use abyssal_sim::sim::BodySnapshot;
use abyssal_xml::Document;

/// Limbs of the default human (§15.1): id, type, XML depth.
const HUMAN: [(usize, &str, f32); 15] = [
    (0, "Torso", 0.06),
    (1, "Head", 0.05),
    (2, "RightArm", 0.02),
    (3, "RightHand", 0.015),
    (4, "LeftArm", 0.14),
    (5, "LeftHand", 0.16),
    (6, "LeftThigh", 0.13),
    (7, "LeftLeg", 0.131),
    (8, "LeftFoot", 0.132),
    (9, "RightThigh", 0.12),
    (10, "RightLeg", 0.121),
    (11, "RightFoot", 0.122),
    (12, "Waist", 0.121),
    (13, "LeftForearm", 0.15),
    (14, "RightForearm", 0.01),
];

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-6
}

#[test]
fn default_human_depths_and_order() {
    let depths: Vec<Option<f32>> = HUMAN.iter().map(|l| Some(l.2)).collect();
    let layers = limb_layers(&depths, &[None; 15], 0);
    let expected = [
        (14, 0.10000),
        (3, 0.10005),
        (2, 0.10010),
        (1, 0.10015),
        (0, 0.10020),
        (9, 0.10025),
        (10, 0.10030),
        (12, 0.10035),
        (11, 0.10040),
        (6, 0.10045),
        (7, 0.10050),
        (8, 0.10055),
        (4, 0.10060),
        (13, 0.10065),
        (5, 0.10070),
    ];
    for (limb, depth) in expected {
        assert!(
            close(layers.depths[limb].unwrap(), depth),
            "limb {limb}: {:?}",
            layers.depths[limb]
        );
    }
    // Back first: LeftHand first, RightForearm last; RightLeg and Waist
    // tie and keep id order (Waist further back).
    assert_eq!(layers.order.first(), Some(&5));
    assert_eq!(layers.order.last(), Some(&14));
    let pos = |l: usize| layers.order.iter().position(|&x| x == l).unwrap();
    assert!(pos(12) < pos(10));
    // A second human while the first exists: 0.101 … 0.10170, entirely
    // behind the first.
    let second = limb_layers(&depths, &[None; 15], 1);
    assert!(close(second.depths[14].unwrap(), 0.101));
    assert!(close(second.depths[5].unwrap(), 0.1017));
    let first_back = layers
        .depths
        .iter()
        .flatten()
        .fold(0.0f32, |a, b| a.max(*b));
    let second_front = second
        .depths
        .iter()
        .flatten()
        .fold(1.0f32, |a, b| a.min(*b));
    assert!(second_front > first_back);
}

#[test]
fn increment_cap_inherit_and_missing_sprites() {
    // 40 limbs: 0.0009 / 40 < 0.00005.
    let depths: Vec<Option<f32>> = (0..40).map(|i| Some(i as f32 / 100.0)).collect();
    let layers = limb_layers(&depths, &vec![None; 40], 5);
    assert!(close(layers.depths[0].unwrap(), 0.105));
    assert!(close(layers.depths[1].unwrap(), 0.105 + 0.0009 / 40.0));
    // Limb 2 inherits limb 0's depth − 0.0000001; limb 1 has no sprite.
    let layers = limb_layers(&[Some(0.5), None, Some(0.1)], &[None, None, Some(0)], 0);
    assert_eq!(layers.depths[1], None);
    let inc = 0.000_05;
    assert!(close(layers.depths[0].unwrap(), 0.1 + inc));
    assert!(close(layers.depths[2].unwrap(), 0.1 + inc - 0.000_000_1));
    assert_eq!(layers.order, vec![0, 2], "the order comes from the sort");
}

fn sprite_params() -> LimbSprite {
    LimbSprite {
        texture: String::new(),
        source: [0.0; 4],
        origin: [0.5; 2],
        size: [1.0; 2],
        depth: 0.5,
        color: [255, 255, 255, 255],
        dead_color: [0, 0, 0, 255],
        dead_color_time: 2.0,
        ignore_tint: false,
    }
}

fn inputs() -> ColorInputs {
    ColorInputs {
        random: None,
        ragdoll: [255; 4],
        skin: None,
        burn: 0.0,
        dead: 0.0,
        alpha: 1.0,
        fade_left: None,
        override_color: None,
    }
}

#[test]
fn colour_pipeline() {
    let p = sprite_params();
    // Skin × ragdoll colour, byte truncation: 200 × 128 / 255 = 100.39 → 100.
    let c = limb_colors(
        &p,
        &ColorInputs {
            ragdoll: [128, 255, 255, 255],
            skin: Some([200, 215, 255, 255]),
            ..inputs()
        },
    );
    assert_eq!(c.color[0], 100.0 / 255.0);
    assert_eq!(c.color[1], 215.0 / 255.0);
    assert_eq!(c.untinted, [1.0; 4], "untinted ignores skin and ragdoll");
    // Ignore tint.
    let c = limb_colors(
        &LimbSprite {
            ignore_tint: true,
            ..sprite_params()
        },
        &ColorInputs {
            skin: Some([0, 0, 0, 255]),
            burn: 1.0,
            ..inputs()
        },
    );
    assert_eq!(c.color, [1.0; 4], "no tint, burns count as 0");
    // Burns: brightness at least 0.2.
    let c = limb_colors(
        &p,
        &ColorInputs {
            burn: 1.0,
            ..inputs()
        },
    );
    assert!(close(c.blank[0], 0.2) && c.blank[3] == 1.0);
    // Dead colour halfway; alpha scales colour and blank, not untinted.
    let c = limb_colors(
        &p,
        &ColorInputs {
            dead: 0.5,
            alpha: 0.5,
            ..inputs()
        },
    );
    assert!(close(c.color[0], 0.25) && close(c.color[3], 0.5));
    assert!(close(c.untinted[0], 0.5) && close(c.untinted[3], 1.0));
    assert!(close(c.blank[3], 0.5));
    // Severed: last second of the fade.
    let c = limb_colors(
        &p,
        &ColorInputs {
            fade_left: Some(0.25),
            ..inputs()
        },
    );
    assert!(close(c.color[0], 0.25) && close(c.color[3], 0.25));
    // Override colour replaces all three.
    let c = limb_colors(
        &p,
        &ColorInputs {
            override_color: Some([0.1, 0.2, 0.3, 1.0]),
            ..inputs()
        },
    );
    assert_eq!(c.blank, [0.1, 0.2, 0.3, 1.0]);
}

/// A human-like ragdoll: the §15.1 limbs, a head on a 512-px sheet.
fn human_ragdoll() -> String {
    let mut xml = String::from(
        r#"<Ragdoll texture="body_[GENDER].png" limbscale="0.5" jointscale="0.5" texturescale="1">"#,
    );
    for (id, ty, depth) in HUMAN {
        let (scale, sprite) = match ty {
            "Head" => (
                0.5,
                format!(
                    r#"<sprite texture="heads_[GENDER].png" sourcerect="0,0,128,128" origin="0.5,0.5" depth="{depth}"/>
                       <tintmask texture="heads_[GENDER]_mask.png"/>"#
                ),
            ),
            "RightHand" | "LeftHand" => (
                1.0,
                format!(
                    r#"<sprite sourcerect="272,160,64,48" origin="0.44,0.4" depth="{depth}"/>"#
                ),
            ),
            _ => (
                1.0,
                format!(r#"<sprite sourcerect="0,0,64,96" origin="0.5,0.5" depth="{depth}"/>"#),
            ),
        };
        xml.push_str(&format!(
            r#"<limb id="{id}" type="{ty}" scale="{scale}" radius="10">{sprite}</limb>"#
        ));
    }
    xml.push_str("</Ragdoll>");
    xml
}

const CHARACTER: &str = r##"<Character humanoid="true" skincolors="(#ffd7c8, 1)">
  <Heads>
    <Head tags="head1,male" sheetindex="0,0"/>
    <Head tags="head6,male" sheetindex="1,1"/>
  </Heads>
  <Vars><Var var="GENDER" tags="female,male"/></Vars>
  <HeadAttachments>
    <Wearable type="Hair" tags="male"><sprite texture="hair.png" sheetindex="2,0"/></Wearable>
    <Wearable type="Beard" tags="male"><sprite texture="beards.png" sheetindex="1,0"/></Wearable>
  </HeadAttachments>
</Character>"##;

fn human_art() -> Arc<Art> {
    let mut errors = Vec::new();
    let ragdoll = RagdollParams::read(
        &Document::parse(&human_ragdoll()).unwrap().root,
        &mut errors,
    );
    assert!(errors.is_empty(), "{errors:?}");
    let character = Document::parse(CHARACTER).unwrap().root;
    let looks = RagdollAppearance::read(&character, &ragdoll, None);
    let head = HeadLooks::read(&character);
    let extents = vec![20.0; ragdoll.limbs.len()];
    Arc::new(Art {
        ragdoll,
        looks,
        head,
        extents,
        deformable: false,
    })
}

fn views() -> CharacterViews {
    CharacterViews::new(Box::new(|raw: &str| Some(PathBuf::from(raw))))
}

fn snapshot(id: u16, art: &Art, dir: f32, hull: Option<EntityId>) -> CharacterSnapshot {
    let body = BodySnapshot {
        position: [100.0, 50.0],
        rotation: 0.0,
        prev_position: [100.0, 50.0],
        prev_rotation: 0.0,
        enabled: true,
    };
    CharacterSnapshot {
        id: EntityId(id),
        species: "human".to_owned(),
        submarine: None,
        hull,
        collider: body,
        dir,
        flipped: dir < 0.0,
        alive: true,
        ragdolled: false,
        stun: 0.0,
        in_water: false,
        on_ground: true,
        simple_physics: false,
        limbs: art
            .ragdoll
            .limbs
            .iter()
            .enumerate()
            .map(|(i, l)| LimbSnapshot {
                index: i,
                limb_type: l.limb_type,
                body,
                dir,
                severed: false,
                fade_timer: 0.0,
                fade_time: 10.0,
                hidden: false,
                in_water: false,
            })
            .collect(),
        health: None,
    }
}

/// Head6 (sheet 1,1), hair "2,0", a beard.
fn head_choice() -> HeadChoice {
    HeadChoice {
        preset: 1,
        hair: Some(0),
        beard: Some(1),
        moustache: None,
        face_attachment: None,
        hair_color: [200, 100, 50, 255],
        facial_hair_color: [10, 20, 30, 255],
        skin_color: [255, 215, 200, 255],
    }
}

fn texture_path(frame: &CharacterFrame, id: u32) -> String {
    frame.textures[(id - FRAME_TEXTURE_BASE) as usize]
        .display()
        .to_string()
}

#[test]
fn human_head_and_attachments() {
    let art = human_art();
    let mut views = views();
    let visual = views.create_with(Arc::clone(&art), EntityId(1), 0, Some(head_choice()));
    let c = snapshot(1, &art, 1.0, None);
    let mut grids = Vec::new();
    let parts = limb_parts(&visual, &c, 1, 1.0, None, &mut grids);
    assert!(parts.mesh.is_none());
    let [head, beard, hair] = parts.sprites.as_slice() else {
        panic!("head, beard, hair expected: {:?}", parts.sprites.len());
    };
    let frame = CharacterFrame {
        textures: views.textures.clone(),
        ..CharacterFrame::default()
    };
    // Head: the preset's sheet cell, [GENDER] replaced, tint mask, 0.25.
    assert_eq!(head.sprite.src, [128.0, 128.0, 128.0, 128.0]);
    assert_eq!(texture_path(&frame, head.texture), "heads_male.png");
    assert_eq!(
        texture_path(&frame, head.mask.unwrap()),
        "heads_male_mask.png"
    );
    assert_eq!(head.sprite.pad[1], SpriteMode::TintMask.value());
    assert!(close(head.depth, 0.10015));
    assert_eq!(head.sprite.size, [32.0, 32.0]);
    assert_eq!(head.sprite.offset, [-16.0, -16.0]);
    // Skin colour (255, 215, 200).
    assert_eq!(head.sprite.color[1], 215.0 / 255.0);
    // Beard then hair, each one step further forward.
    assert!(close(beard.depth, 0.10015 - STEP));
    assert!(close(hair.depth, 0.10015 - 2.0 * STEP));
    assert_eq!(beard.sprite.src, [128.0, 0.0, 128.0, 128.0]);
    assert_eq!(hair.sprite.src, [256.0, 0.0, 128.0, 128.0]);
    assert_eq!(texture_path(&frame, hair.texture), "hair.png");
    assert_eq!(hair.sprite.color[0], 200.0 / 255.0, "hair colour");
    assert_eq!(beard.sprite.color[2], 30.0 / 255.0, "facial hair colour");
    assert_eq!(hair.sprite.size, [32.0, 32.0], "head scale");
    // The torso uses the ragdoll texture with [GENDER] replaced.
    let torso = limb_parts(&visual, &c, 0, 1.0, None, &mut grids);
    assert_eq!(
        texture_path(&frame, torso.sprites[0].texture),
        "body_male.png"
    );
}

#[test]
fn facing_left_mirrors_origins_not_depths() {
    let art = human_art();
    let mut views = views();
    let visual = views.create_with(Arc::clone(&art), EntityId(1), 0, Some(head_choice()));
    let mut grids = Vec::new();
    let right = limb_parts(
        &visual,
        &snapshot(1, &art, 1.0, None),
        3,
        1.0,
        None,
        &mut grids,
    );
    let left = limb_parts(
        &visual,
        &snapshot(1, &art, -1.0, None),
        3,
        1.0,
        None,
        &mut grids,
    );
    let (r, l) = (&right.sprites[0], &left.sprites[0]);
    // §15.2: hand origin 0.44 × 64 = 28.16 → 35.84 px (scale 0.5).
    assert!(close(r.sprite.offset[0], -28.16 * 0.5));
    assert!(close(l.sprite.offset[0], -35.84 * 0.5));
    assert_eq!(r.depth, l.depth);
    assert_eq!(l.sprite.src, [272.0 + 64.0, 160.0, -64.0, 48.0], "flipped");
    // Hair inherits the mirrored head origin.
    let head_left = limb_parts(
        &visual,
        &snapshot(1, &art, -1.0, None),
        1,
        1.0,
        None,
        &mut grids,
    );
    assert_eq!(
        head_left.sprites[2].sprite.offset,
        head_left.sprites[0].sprite.offset
    );
    assert!(head_left.sprites[2].sprite.src[2] < 0.0);
}

#[test]
fn frame_passes_silhouettes_and_culling() {
    let art = human_art();
    let mut views = views();
    views.art.insert("human".to_owned(), Some(Arc::clone(&art)));
    let chars = [
        snapshot(1, &art, 1.0, Some(EntityId(7))),
        snapshot(2, &art, 1.0, None),
    ];
    let ambient = |_: EntityId| Some([0.5, 0.25, 0.0, 0.5]);
    let view = ViewRect {
        left: 0.0,
        right: 200.0,
        top: 100.0,
        height: 100.0,
    };
    let prefabs = CharacterPrefabs::default();
    let frame_at = |views: &mut CharacterViews, zoom: f32, view: ViewRect| {
        views.frame(
            &prefabs,
            &FrameInputs {
                characters: &chars,
                alpha: 1.0,
                ticks: 1,
                dt: 1.0 / 60.0,
                view,
                zoom,
                hull_ambient: &ambient,
            },
        )
    };
    let frame = frame_at(&mut views, 1.0, view);
    // Two humans, 15 limbs each plus their rolled head attachments, in
    // batch 1.
    let extra = |id: u16| views.visuals[&EntityId(id)].attachments.len();
    let (extra1, extra2) = (extra(1), extra(2));
    assert_eq!(frame.sorted.len(), 30 + extra1 + extra2);
    assert!(frame.deferred_sprites.is_empty() && frame.deferred_meshes.is_empty());
    assert!(
        frame.sorted.windows(2).all(|w| w[0].depth >= w[1].depth),
        "back to front"
    );
    // Silhouettes only for the character in a hull, solid, ambient colour.
    assert_eq!(frame.silhouettes.sprites.len(), 15 + extra1);
    let s = &frame.silhouettes.sprites[0];
    assert_eq!(s.sprite.pad[1], SpriteMode::Solid.value());
    assert_eq!(s.sprite.color, [0.25, 0.125, 0.0, 1.0]);
    // Zoom 0.5: no silhouettes.
    assert!(
        frame_at(&mut views, 0.5, view)
            .silhouettes
            .sprites
            .is_empty()
    );
    // Out of view (beyond the limb extent): nothing.
    let far = ViewRect {
        left: 1000.0,
        right: 1200.0,
        top: 100.0,
        height: 100.0,
    };
    assert!(frame_at(&mut views, 1.0, far).is_empty());
    // Just outside, within the extent (20): still visible.
    let near = ViewRect {
        left: 110.0,
        right: 300.0,
        top: 100.0,
        height: 100.0,
    };
    assert!(!frame_at(&mut views, 1.0, near).sorted.is_empty());
}

#[test]
fn sprite_tag_names() {
    assert_eq!(bracket_tags("Human_male_heads[a][b2]"), ["a", "b2"]);
    assert!(bracket_tags("Human_male_heads").is_empty());
}

const MONSTER: &str = r#"<Ragdoll texture="monster.png" limbscale="1" jointscale="1" texturescale="0.5">
  <limb id="0" type="Torso" radius="10">
    <deformablesprite sourcerect="0,0,100,50" origin="0.5,0.5" depth="0.2" subdivisions="4,2">
      <spritedeformation type="bendjoint" resolution="3,3" maxrotation="90"/>
    </deformablesprite>
  </limb>
  <limb id="1" type="Tail" radius="10">
    <deformablesprite sourcerect="0,50,100,50" origin="0.5,0.5" depth="0.3" subdivisions="2,2">
      <spritedeformation type="bendjoint" resolution="3,3" maxrotation="90"/>
    </deformablesprite>
  </limb>
  <limb id="2" type="Head" radius="10">
    <sprite sourcerect="0,100,20,20" origin="0.5,0.5" depth="0.1"/>
  </limb>
  <joint limb1="0" limb2="1" limb1anchor="-50,0" limb2anchor="50,0" lowerlimit="-90" upperlimit="90"/>
</Ragdoll>"#;

#[test]
fn deformable_characters_use_the_deferred_batch() {
    let mut errors = Vec::new();
    let ragdoll = RagdollParams::read(&Document::parse(MONSTER).unwrap().root, &mut errors);
    let character = Document::parse("<Character/>").unwrap().root;
    let looks = RagdollAppearance::read(&character, &ragdoll, None);
    let art = Arc::new(Art {
        extents: vec![10.0; 3],
        deformable: true,
        head: None,
        ragdoll,
        looks,
    });
    let mut views = views();
    views.art.insert("human".to_owned(), Some(Arc::clone(&art)));
    let mut a = snapshot(1, &art, 1.0, Some(EntityId(3)));
    // Bend the joint: body B turned 0.4 rad against body A.
    a.limbs[1].body.rotation = 0.4;
    let b = snapshot(2, &art, 1.0, None);
    let chars = [a, b];
    let ambient = |_: EntityId| None;
    let frame = views.frame(
        &CharacterPrefabs::default(),
        &FrameInputs {
            characters: &chars,
            alpha: 1.0,
            ticks: 1,
            dt: 1.0 / 60.0,
            view: ViewRect {
                left: 0.0,
                right: 200.0,
                top: 100.0,
                height: 100.0,
            },
            zoom: 1.0,
            hull_ambient: &ambient,
        },
    );
    assert!(frame.sorted.is_empty());
    // Newest character first; limbs back to front (tail, torso).
    assert_eq!(frame.deferred_meshes.len(), 4);
    assert_eq!(frame.deferred_sprites.len(), 2, "the heads, queued");
    let m = &frame.deferred_meshes[0].instance;
    assert_eq!(m.src, [0.0, 50.0, 100.0, 50.0], "the tail of character 2");
    assert_eq!(m.cells, [2.0, 2.0]);
    assert_eq!(m.scale, [0.5, 0.5]);
    assert_eq!(m.grid_res, [3.0, 3.0]);
    // Character 1's bent tail moves on its far half; character 2's does not.
    let grid = |m: &MeshInstance| {
        let base = m.grid_base as usize;
        frame.grids[base..base + 9].to_vec()
    };
    assert!(grid(m).iter().all(|g| *g == [0.0, 0.0]));
    let bent = grid(&frame.deferred_meshes[2].instance);
    assert!(bent.iter().any(|g| *g != [0.0, 0.0]));
    // Silhouettes: only character 1 is in a hull; its meshes are solid,
    // black (no ambient).
    assert_eq!(frame.silhouettes.meshes.len(), 2);
    assert_eq!(frame.silhouettes.sprites.len(), 1);
    assert_eq!(
        frame.silhouettes.meshes[0].instance.mode,
        SpriteMode::Solid.value()
    );
    assert_eq!(
        frame.silhouettes.meshes[0].instance.color,
        [0.0, 0.0, 0.0, 1.0]
    );
}
