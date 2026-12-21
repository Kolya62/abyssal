// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Decal rules with hand-written prefabs (`docs/specs/decals.md` §17).

use super::*;
use abyssal_content::prefabs::decals::DecalFile;
use abyssal_xml::Document;

const PREFABS: &str = r#"<prefabs>
  <grime texture="g.png" sourcerect="0,0,32,32"/>
  <blood color="102,0,0,255" minscale="1.0" maxscale="1.5" lifetime="6000" fadeouttime="20">
    <sprite texture="a.png" sourcerect="256,128,128,128"/>
    <sprite texture="a.png" sourcerect="256,254,128,128"/>
    <sprite texture="a.png" sourcerect="384,128,128,128"/>
  </blood>
  <burnt lifetime="1000000" fadeintime="30" fadeouttime="30" minscale="0.9" maxscale="1.1">
    <sprite texture="burnt.png" sourcerect="0,0,512,512"/>
  </burnt>
  <explosion lifetime="1000000" fadeouttime="20" minscale="0.9" maxscale="1.1">
    <sprite texture="e.png" sourcerect="0,0,512,512"/>
  </explosion>
  <short lifetime="0"><sprite texture="a.png" sourcerect="0,0,10,10"/></short>
  <nosprites/>
</prefabs>"#;

pub(crate) fn prefabs() -> DecalPrefabs {
    let doc = Document::parse(PREFABS).expect("xml");
    let none = |_: &str| None;
    DecalPrefabs::build(&[DecalFile {
        root: &doc.root,
        priority: 0,
        resolve: &none,
    }])
}

fn hull(x: i32, y: i32, w: i32, h: i32) -> HullGeometry {
    HullGeometry {
        rect: Rect { x, y, w, h },
        origin: [0.0; 2],
    }
}

fn fixed(point: [f32; 2], scale: f32, sprite: usize) -> AddDecal {
    AddDecal {
        point,
        scale,
        multiply: false,
        sprite: Some(sprite),
        network: false,
    }
}

fn make(p: &DecalPrefabs, id: &str, h: &HullGeometry, req: &AddDecal) -> Decal {
    let i = p.index(id).expect("prefab");
    let mut rng = MtRandom::from_u32(1);
    make_decal(&p.prefabs[i], i, h, req, &mut rng).expect("decal")
}

#[test]
fn revolver_blood_example() {
    // §16.1: s = 0.6, sprite 1, P = (100, −150) in a 400 × 200 hull.
    let p = prefabs();
    let h = hull(0, 0, 400, 200);
    let d = make(&p, "blood", &h, &fixed([100.0, -150.0], 0.6, 1));
    assert_eq!(d.center, [100.0, -150.0]);
    assert_eq!(d.size, [76, 76]);
    assert_eq!(d.source, [256, 254, 128, 128], "not clipped");
    assert!((d.top_left[0] - 61.6).abs() < 1e-4 && (d.top_left[1] + 111.6).abs() < 1e-4);
    let s = d.sections.expect("sections");
    assert_eq!((s.columns, s.rows, s.cols), ([3, 8], [6, 11], 25));
    let prefab = &p.prefabs[d.prefab];
    assert_eq!(d.draw_color(prefab), [102, 0, 0, 255]);
}

#[test]
fn burn_decal_example_is_clipped() {
    // §16.2: hull 1000 × 300, burn at (230, −220), s = 1.
    let p = prefabs();
    let h = hull(0, 0, 1000, 300);
    let d = make(&p, "burnt", &h, &fixed([230.0, -220.0], 1.0, 0));
    assert_eq!(d.source, [26, 36, 486, 300]);
    assert_eq!(d.top_left, [0.0, 0.0]);
    assert_eq!(d.visible_x(&h.rect), 243.0);
}

#[test]
fn clipping_on_each_edge_and_outside() {
    let p = prefabs();
    // A 128 px sprite at scale 1 in a hull at x 100…300, y 0…−200.
    let h = hull(100, 0, 200, 200);
    // Left edge: centre at x 110 → x0 = 46, oL = 54.
    let d = make(&p, "blood", &h, &fixed([110.0, -100.0], 1.0, 0));
    assert_eq!(d.source, [256 + 54, 128, 128 - 54, 128]);
    assert_eq!(d.top_left[0], 110.0 - 100.0 - 64.0 + 54.0);
    // Right and bottom edges.
    let d = make(&p, "blood", &h, &fixed([290.0, -190.0], 1.0, 0));
    assert_eq!(d.source, [256, 128, 128 - 54, 128 - 54]);
    // Negative coordinates truncate toward zero: centre x −0.5 in a hull
    // starting at −64 → x0 = trunc(−64.5) = −64 (floor would give −65).
    let neg = hull(-64, 0, 128, 128);
    let d = make(&p, "blood", &neg, &fixed([-0.5, -64.0], 1.0, 0));
    assert_eq!(d.source[0], 256, "no left clipping after truncation");
    // Fractional scale: 128 × 0.55 = 70.4 → 70.
    let d = make(&p, "blood", &h, &fixed([200.0, -100.0], 0.55, 0));
    assert_eq!(d.size, [70, 70]);
    // Entirely outside: nothing drawn.
    let d = make(&p, "blood", &h, &fixed([600.0, -100.0], 1.0, 0));
    assert!(d.source[2] <= 0 && !d.visible());
    // Scale 0: nothing drawn, no sections.
    let d = make(&p, "blood", &h, &fixed([200.0, -100.0], 0.0, 0));
    assert!(!d.visible() && d.sections.is_none());
}

#[test]
fn sections_of_small_and_edge_hulls() {
    let p = prefabs();
    let tiny = hull(0, 0, 15, 200);
    let d = make(&p, "blood", &tiny, &fixed([5.0, -100.0], 1.0, 0));
    assert!(d.sections.is_none(), "no columns");
    let one = hull(0, 0, 16, 16);
    let d = make(&p, "blood", &one, &fixed([8.0, -8.0], 0.1, 0));
    let s = d.sections.expect("one section");
    assert!(s.contains(0) && !s.contains(1));
    // Beyond the right edge of a wide hull: no columns left.
    let wide = hull(0, 0, 160, 160);
    let d = make(&p, "blood", &wide, &fixed([400.0, -80.0], 0.5, 0));
    assert!(d.sections.is_none());
}

#[test]
fn fade_in_steady_fade_out_and_baking() {
    let p = prefabs();
    let burnt = p.get("burnt").expect("burnt");
    let h = hull(0, 0, 1000, 600);
    let mut d = make(&p, "burnt", &h, &fixed([500.0, -300.0], 1.0, 0));
    assert_eq!(d.alpha(burnt), 0.0);
    d.timer = 15.0;
    assert_eq!(d.alpha(burnt), 0.5);
    d.timer = 100.0;
    assert_eq!(d.alpha(burnt), 1.0);
    d.timer = burnt.lifetime - 15.0;
    assert_eq!(d.alpha(burnt), 0.5);
    // Cleaned during the fade-in: the fade-in ends at once.
    d.timer = 3.0;
    d.cleaned = true;
    assert_eq!(d.alpha(burnt), 1.0);
    // Refresh by the fire clears it.
    d.refresh(3.0);
    assert!(!d.cleaned && (d.alpha(burnt) - 0.1).abs() < 1e-6);
    // §16.2 step 6: extinguished after 12 s → alpha 102 baked, timer 30.
    d.timer = 12.0;
    d.stop_fade_in(burnt);
    assert_eq!(d.color, [255, 255, 255, 102]);
    assert_eq!(d.timer, 30.0);
    assert_eq!(d.draw_color(burnt)[3], 102);
    // Setting the timer clamps to the lifetime.
    d.set_timer(burnt, 2e6);
    assert_eq!(d.timer, burnt.lifetime);
    d.set_base_alpha(3.0);
    assert_eq!(d.base_alpha, 1.0);
}

#[test]
fn limit_and_removal() {
    let p = prefabs();
    let h = hull(0, 0, 1000, 600);
    let mut decals = HullDecals::default();
    let mut rng = MtRandom::from_u32(7);
    let blood = p.index("blood").expect("blood");
    for _ in 0..MAX_DECALS_PER_HULL {
        assert!(
            decals
                .add(&p, blood, &h, &AddDecal::at([500.0, -300.0], 1.0), &mut rng)
                .is_some()
        );
    }
    assert!(
        decals
            .add(&p, blood, &h, &AddDecal::at([500.0, -300.0], 1.0), &mut rng)
            .is_none(),
        "the 11th is refused, nothing evicted"
    );
    let first = decals.list[0].id;
    // Random factor within [1, 1.5) and a valid sprite.
    for d in &decals.list {
        assert!((1.0..=1.5).contains(&d.scale), "{}", d.scale);
        assert!(d.sprite < 3);
    }
    // Clients never remove.
    decals.list[0].timer = 7000.0;
    decals.update(&p, STEP as f32, false);
    assert_eq!(decals.list.len(), 10);
    // The authority removes at the lifetime and at alpha ≤ 0.001.
    decals.list[1].base_alpha = 0.0005;
    decals.update(&p, STEP as f32, true);
    assert_eq!(decals.list.len(), 8);
    assert!(decals.get_mut(first).is_none());
    // A zero lifetime is removed on its first update.
    let short = p.index("short").expect("short");
    decals.add(&p, short, &h, &AddDecal::at([500.0, -300.0], 1.0), &mut rng);
    decals.update(&p, STEP as f32, true);
    assert_eq!(decals.list.len(), 8);
    // A prefab without sprites makes no decal (§3.3).
    let none = p.index("nosprites").expect("nosprites");
    assert!(
        decals
            .add(&p, none, &h, &AddDecal::at([0.0; 2], 1.0), &mut rng)
            .is_none()
    );
}

#[test]
fn cleaning_numbers() {
    // §16.1 step 10: 4 targeted sections of −50 / 4 / 60 each.
    let p = prefabs();
    let h = hull(0, 0, 400, 200);
    let mut decals = HullDecals::default();
    let mut rng = MtRandom::from_u32(3);
    let blood = p.index("blood").expect("blood");
    decals.add(&p, blood, &h, &fixed([100.0, -150.0], 0.6, 1), &mut rng);
    let v = -50.0 / 4.0 / 60.0;
    // Sections (column 3..8, row 6..11): index = column + row × 25.
    let targeted = [3 + 6 * 25, 4 + 6 * 25, 3 + 7 * 25, 4 + 7 * 25];
    for s in targeted {
        assert!(decals.clean_section(&p, s, v));
    }
    let b = decals.list[0].base_alpha;
    assert!((b - (1.0 + 4.0 * v)).abs() < 1e-5, "{b}");
    assert!(decals.list[0].cleaned);
    assert!(!decals.clean_section(&p, 0, v), "section 0 not covered");
    for s in targeted {
        decals.clean_section(&p, s, v);
    }
    assert_eq!(decals.list[0].base_alpha, 0.0);
    assert!(!decals.clean_section(&p, targeted[0], v), "about to go");
    decals.update(&p, STEP as f32, true);
    assert!(decals.list.is_empty());
    // Size modifier clamp: a full 512² explosion decal at scale 1 → 25.
    let explosion = p.index("explosion").expect("explosion");
    let big = hull(0, 0, 1000, 1000);
    decals.add(
        &p,
        explosion,
        &big,
        &fixed([500.0, -500.0], 1.0, 0),
        &mut rng,
    );
    decals.clean_section(&p, 31 + 31 * 62, -1.0);
    assert!((decals.list[0].base_alpha - (1.0 - 1.0 / 25.0)).abs() < 1e-6);
}

#[test]
fn save_round_trip() {
    let p = prefabs();
    let h = HullGeometry {
        rect: Rect {
            x: -200,
            y: 100,
            w: 400,
            h: 200,
        },
        origin: [0.0, 0.0],
    };
    let doc = Document::parse(
        r#"<Hull>
          <decal id="blood" pos="100,-150" scale="0.6" timer="12.5" alpha="0.75" note="x"/>
          <decal id="nosuchdecal" pos="1,2" scale="1" timer="0" alpha="1"/>
          <Decal id="BURNT" pos="-50.25,-20" scale="1.05" timer="9999999" alpha="2"/>
        </Hull>"#,
    )
    .expect("xml");
    let mut decals = HullDecals::default();
    let mut issues = Vec::new();
    let mut rng = MtRandom::from_u32(5);
    decals.load(&p, &h, &doc.root.children, &mut rng, &mut issues);
    assert_eq!(issues.len(), 1, "{issues:?}");
    assert_eq!(decals.list.len(), 2);
    assert_eq!(decals.kept.len(), 1);
    let saved = decals.save(&p);
    let text = |e: &Element| {
        e.attributes
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect::<Vec<_>>()
            .join(" ")
    };
    assert_eq!(
        text(&saved[0]),
        "id=blood pos=100,-150 scale=0.6 timer=12.5 alpha=0.75 note=x"
    );
    assert_eq!(
        text(&saved[1]),
        "id=burnt pos=-50.25,-20 scale=1.05 timer=1000000 alpha=1",
        "timer clamped to the lifetime, alpha to 1"
    );
    assert_eq!(
        saved[2], doc.root.children[1],
        "unknown kept verbatim, last"
    );
    // Load what was saved: same values.
    let mut again = HullDecals::default();
    again.load(&p, &h, &saved, &mut rng, &mut issues);
    assert_eq!(again.save(&p), saved);
    // Twelve saved decals: ten load.
    let many: Vec<Element> = (0..12).map(|_| saved[0].clone()).collect();
    let mut full = HullDecals::default();
    full.load(&p, &h, &many, &mut rng, &mut issues);
    assert_eq!(full.list.len(), MAX_DECALS_PER_HULL);
}

#[test]
fn caller_scales() {
    assert_eq!(blood_scale(0.5), 0.5);
    assert_eq!(blood_scale(1.6), 0.5);
    assert_eq!(blood_scale(2.5), 0.5);
    assert_eq!(blood_scale(10.0), 1.0);
    assert_eq!(blood_scale(4.0), 0.8);
    assert_eq!(sever_scale(0.3, 5.0), 0.5);
    assert_eq!(sever_scale(3.0, 5.0), 2.0);
    assert_eq!(sever_scale(1.2, 5.0), 1.2);
}
