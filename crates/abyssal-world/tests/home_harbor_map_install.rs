// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The DLC's outposts on a real campaign map: made, moved on by world steps,
//! saved and loaded (`docs/specs/home-harbor/02-resources.md`).

mod install;

use std::collections::BTreeMap;
use std::time::Instant;

use abyssal_core::random::MtRandom;
use abyssal_formats::save::archive::SaveArchive;
use abyssal_world::home_harbor::outpost::world_step;
use abyssal_world::map::generate::{GenerationMode, GenerationOptions, generate};
use abyssal_world::map::names::StoreTexts;
use abyssal_world::map::save::{LoadOptions, load, write};
use abyssal_xml::lossless::Layout;

const LAYOUT: Layout<'static> = Layout {
    newline: "\n",
    indent: "  ",
};

#[test]
#[ignore = "needs the game install with the DLC (ABYSSAL_GAME_DIR)"]
#[allow(clippy::print_stderr)]
fn a_campaign_with_the_dlc_goes_on() {
    let content = install::content();
    let c = &content.map;
    assert!(c.home_harbor.resources.len() >= 120);
    let options = GenerationOptions::single_player("harbor");
    let mut unsynced = MtRandom::from_u32(1);
    let texts = &StoreTexts {
        english: &content.texts.english,
        current: &content.texts.current,
    };
    let started = Instant::now();
    let mut map = generate(c, texts, &options, &mut unsynced).unwrap().map;
    let made = started.elapsed();
    let trading = |m: &abyssal_world::map::CampaignMap| {
        let outposts = m.locations.iter().filter_map(|l| l.outpost.as_ref());
        outposts.filter(|o| o.stock.is_some()).count()
    };
    let outposts = trading(&map);
    assert!(outposts > 20, "{outposts}");
    let started = Instant::now();
    const STEPS: u32 = 20;
    for _ in 0..STEPS {
        world_step(&mut map, c, &|_| false, &mut unsynced);
        map.world_step_count += 1;
    }
    let step = started.elapsed() / STEPS;
    // Outposts have sent missions to each other, all with a way there.
    let missions = map.locations.iter().flat_map(|l| l.missions.available());
    let sent: BTreeMap<&str, usize> =
        missions
            .filter(|m| !m.path.is_empty())
            .fold(BTreeMap::new(), |mut all, m| {
                assert!(m.path.len() >= 2 && m.origin == Some(m.path[0]));
                *all.entry(m.prefab.identifier.as_str()).or_default() += 1;
                all
            });
    eprintln!("sent: {sent:?}");
    assert!(!sent.is_empty());
    let load_options = LoadOptions {
        radiation_enabled: true,
        mode: GenerationMode::Client,
        level_difficulty_multiplier: 1.0,
    };
    let started = Instant::now();
    let first = write(&map, c);
    let written = started.elapsed();
    let again = |el| {
        let mut rng = MtRandom::from_u32(3);
        load(el, c, texts, &load_options, &mut rng).unwrap()
    };
    let started = Instant::now();
    let back = again(&first);
    let loaded = started.elapsed();
    let second = write(&back.map, c);
    let third = write(&again(&second).map, c);
    assert!(third.write(LAYOUT) == second.write(LAYOUT));
    assert_eq!(trading(&back.map), outposts);
    for (a, b) in map.locations.iter().zip(&back.map.locations) {
        let [a, b] = [a, b].map(|l| l.outpost.as_ref().unwrap());
        assert_eq!(
            a.stock.as_ref().map(|s| &s.log),
            b.stock.as_ref().map(|s| &s.log)
        );
    }
    eprintln!(
        "{} locations, {outposts} with resources; made in {made:?}, a step {step:?}, \
         written in {written:?} ({} KiB), loaded in {loaded:?}",
        map.locations.len(),
        first.write(LAYOUT).len() / 1024,
    );
}

/// A new campaign equals the original's: the map, and what every outpost
/// has, drawn from the name and place of its location. Needs a save the
/// original made at once after the start (`ABYSSAL_DLC_SAVE`).
#[test]
#[ignore = "needs the game install with the DLC and a save of the original (ABYSSAL_DLC_SAVE)"]
#[allow(clippy::print_stderr)]
fn a_new_campaign_is_the_originals() {
    let Some(path) = std::env::var_os("ABYSSAL_DLC_SAVE") else {
        eprintln!("skipped: ABYSSAL_DLC_SAVE is not set");
        return;
    };
    let content = install::content();
    let c = &content.map;
    let texts = &StoreTexts {
        english: &content.texts.english,
        current: &content.texts.current,
    };
    let (archive, _) = SaveArchive::read_file(std::path::Path::new(&path)).unwrap();
    let campaign = archive.session.campaign.as_ref().unwrap();
    let settings = &campaign.settings.settings;
    let options = LoadOptions {
        radiation_enabled: settings.radiation_enabled,
        mode: GenerationMode::Client,
        level_difficulty_multiplier: 1.0,
    };
    let mut rng = MtRandom::from_u32(3);
    let theirs = load(&campaign.map.element, c, texts, &options, &mut rng).unwrap();
    let theirs = theirs.map;
    let seed = archive.session.map_seed.as_deref().unwrap();
    let options = GenerationOptions {
        radiation_enabled: settings.radiation_enabled,
        tutorial_enabled: settings.tutorial_enabled,
        ..GenerationOptions::single_player(seed)
    };
    let ours = generate(c, texts, &options, &mut rng).unwrap().map;
    assert_eq!(theirs.locations.len(), ours.locations.len());
    let place = |l: &abyssal_world::map::Location| {
        let at = l.position.map(|x| (x * 100.0).round());
        (l.location_type.clone(), l.name_identifier.clone(), at)
    };
    let both = || theirs.locations.iter().zip(&ours.locations).enumerate();
    for (i, (a, b)) in both().filter(|(_, (a, b))| place(a) != place(b)) {
        eprintln!("location {i}: {:?} / {:?}", place(a), place(b));
    }
    assert!(both().all(|(_, (a, b))| place(a) == place(b)));
    let shortcuts = |m: &abyssal_world::map::CampaignMap| -> Vec<usize> {
        let has = |i: &usize| {
            m.locations[*i]
                .outpost
                .as_ref()
                .is_some_and(|o| o.has_shortcut)
        };
        (0..m.locations.len()).filter(has).collect()
    };
    assert!(shortcuts(&theirs).len() > 10);
    assert_eq!(shortcuts(&ours), shortcuts(&theirs));
    let (mut same, mut picked) = (0, 0);
    let mut other = BTreeMap::<String, Vec<String>>::new();
    for (i, (a, b)) in both() {
        let [x, y] = [a, b].map(|l| l.outpost.as_ref().unwrap().amounts(c, l, i));
        assert_eq!(x.len(), y.len(), "{}", a.display_name);
        for (id, amount) in x {
            let own = y.iter().find(|(o, _)| *o == id).unwrap().1;
            // These count items that others hold: which ones is a matter of
            // chance in the original too.
            const BY_CHANCE: [&str; 4] = [
                "biofuelprocessableitems",
                "creatureproducts",
                "ethanol",
                "goods_essentials_raw",
            ];
            if (own - amount).abs() < 0.01 {
                same += 1;
            } else if BY_CHANCE.contains(&id.as_str()) {
                picked += 1;
            } else {
                let what = format!("{} {i}: {amount} / {own}", a.location_type);
                other.entry(id).or_default().push(what);
            }
        }
    }
    eprintln!("{same} amounts equal, {picked} by chance, others: {other:#?}");
    assert!(same > 1000 && other.is_empty());
}

/// The Descendants settle near the shortcuts, no more of them than they
/// want, and a mission leads to where nobody has been.
#[test]
#[ignore = "needs the game install with the DLC (ABYSSAL_GAME_DIR)"]
fn the_descendants_spread_over_the_map() {
    use abyssal_content::home_harbor::events::Spreading;
    use abyssal_world::home_harbor::spreading::Settlers;
    use abyssal_world::map::type_change::TypeChangeInput;
    let content = install::content();
    let c = &content.map;
    let texts = &StoreTexts {
        english: &content.texts.english,
        current: &content.texts.current,
    };
    for seed in ["harbor", "abyssal", "x"] {
        let mut rng = MtRandom::from_u32(3);
        let options = GenerationOptions::single_player(seed);
        let mut map = generate(c, texts, &options, &mut rng).unwrap().map;
        let theirs = |map: &abyssal_world::map::CampaignMap| -> Vec<usize> {
            let is = |i: &usize| {
                let l = &map.locations[*i];
                l.faction
                    .as_deref()
                    .is_some_and(|f| f.eq_ignore_ascii_case("descendants"))
            };
            (0..map.locations.len()).filter(is).collect()
        };
        // A new map has some of theirs already.
        let before = theirs(&map);
        let mut s = Settlers::default();
        let input = TypeChangeInput { content: c, texts };
        let mut news = Vec::new();
        // Nothing happens before the event.
        for _ in 0..10 {
            s.world_step(&mut map, &input, &mut rng, &mut news);
        }
        assert!(news.is_empty());
        let wanted = Spreading::default();
        s.begin(&map, c, &wanted);
        let all: i32 = s.left.as_ref().unwrap().iter().sum();
        for step in 0..200 {
            let count = news.len();
            s.world_step(&mut map, &input, &mut rng, &mut news);
            assert!(
                news.len() - count <= usize::from(step % 2 == 0),
                "{seed} {step}"
            );
        }
        let now = theirs(&map);
        eprintln!(
            "{seed}: {} outposts and {} new of {all}, still to come {:?}",
            before.len(),
            news.len(),
            s.left
        );
        assert_eq!(now.len(), before.len() + news.len());
        assert!(!news.is_empty() && news.len() as i32 <= all);
        assert!(s.left.as_ref().unwrap().iter().all(|n| *n >= 0));
        for i in now.into_iter().filter(|i| !before.contains(i)) {
            let l = &map.locations[i];
            assert!(l.is_type("DescendantOutpost") && !l.is_gate_between_biomes);
            assert_eq!(
                (l.original_faction.as_deref(), l.times_visited),
                (Some("descendants"), 0)
            );
            assert!(map.current_location != Some(i));
        }
    }
}
