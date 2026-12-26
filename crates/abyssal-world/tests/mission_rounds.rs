// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Missions played from their selection to the round's end, the reward and
//! the summary, with hand-written fixtures (`missions.md` §6, §7.1–§7.3,
//! §7.8, §7.12, §7.13; `event-actions.md` §9.4, §9.5, §9.11, §9.12, §10.12,
//! §10.27).

#![allow(clippy::unwrap_used)]

use std::path::PathBuf;
use std::sync::Arc;

use abyssal_content::events::{EventContent, EventSource};
use abyssal_content::jobs::Team;
use abyssal_content::missions::{MissionContent, MissionPackage, MissionSource};
use abyssal_content::outposts::OutpostContent;
use abyssal_content::prefabs::{MapPrefabs, PrefabFile, PrefabKind};
use abyssal_formats::save::session::MetaValue;
use abyssal_l10n::{TextFile, TextStore};
use abyssal_sim::EntityId;
use abyssal_sim::sim::feats::{Feat, Judge};
use abyssal_world::campaign::feats;
use abyssal_world::campaign::round_state::{RoundNotice, refresh_transition, update};
use abyssal_world::campaign::transition::TransitionKind;
use abyssal_world::campaign::{RoundSummary, reputation};
use abyssal_world::flow::{JobContext, RoundBuilder};
use abyssal_world::map::missions::{Mission, add};
use abyssal_world::map::{
    CampaignMap, Connection, LevelData, LevelType, Location, MapContent, MapContentFiles,
};
use abyssal_world::missions::Runtime;
use abyssal_world::missions::texts;
use abyssal_world::round::{
    BuiltRound, RoundBuilderImpl, RoundContent, RoundTexts, start_campaign_round,
};
use abyssal_world::session::GameSession;
use abyssal_xml::Document;

mod common;
use common::*;

const LEVELS: &str = r#"<LevelGenerationParameters>
  <Biomes><Biome identifier="testbiome" experiencefrommissionrewards="0.1"/><Biome identifier="testend" endbiome="true"/></Biomes>
  <SmallBasic identifier="smallbasic" biomes="testbiome" commonness="10"
    StartPosition="0.1,0.1" EndPosition="0.9,0.1"
    MinWidth="30000" MaxWidth="40000" Height="24000"
    InitialDepthMin="100000" InitialDepthMax="200000"
    MinTunnelRadius="3000" SideTunnelCount="1,2" MinSideTunnelRadius="1000,2000"
    VoronoiSiteInterval="2000,2000" VoronoiSiteVariance="600,600"
    MainPathNodeIntervalRange="4000,8000" CaveCount="0" IslandCount="0"
    AbyssIslandCount="0" SeaFloorDepth="-60000" SeaFloorVariance="1000"
    MountainCountMin="0" MountainCountMax="0" RuinCount="0" BottomHoleProbability="0"/>
  <EndSet identifier="endset" biomes="testend" commonness="1"/>
</LevelGenerationParameters>"#;

const TYPES: &str = r#"<locationtypes>
  <Wild hasoutpost="false" nameidentifiers="generic"/>
  <Camp hasoutpost="false" nameidentifiers="generic"/>
  <Ending hasoutpost="false" nameidentifiers="generic"><AreaSettings biome="testend" commonness="1"/></Ending>
</locationtypes>"#;

const FACTIONS: &str = r#"<Factions>
  <Faction identifier="guild" opposingfaction="raiders"/><Faction identifier="raiders" initialreputation="10"/>
</Factions>"#;

const NPCS: &str = r#"<NPCSets><NPCSet identifier="people">
  <NPC identifier="passenger" job="mechanic"><ItemSet><Item identifier="cap" equip="true"/></ItemSet></NPC>
  <NPC identifier="boss" job="any"/>
</NPCSet></NPCSets>"#;

const TEXTS: &str = r#"<infotexts language="English" nowhitespace="false" translatedname="English">
  <missionname.crates>Crates</missionname.crates>
  <missiondescription.crates>Bring them from [location1] to [location2] for [reward].</missiondescription.crates>
  <missionsuccess.crates>All there: [reward].</missionsuccess.crates>
  <missionfailed>Failed.</missionfailed><missioncompleted>Done.</missioncompleted>
  <missionmessage0.custom>First.</missionmessage0.custom><missionheader0.custom>News</missionheader0.custom>
  <missionreward>Reward [reward]</missionreward><currencyformat>[credits] mk</currencyformat>
  <missionrewardcargopercrate>[rewardpercrate] x [itemcount]/[maxitemcount] = [totalreward]</missionrewardcargopercrate>
</infotexts>"#;

const EXTRA_ITEMS: &str = r#"<Items>
  <Item identifier="shelf" tags="cargocontainer"><Sprite texture="s.png" sourcerect="0,0,40,40"/>
    <ItemContainer capacity="3" maxstacksize="1"><Containable items="crate"/></ItemContainer></Item>
  <Item identifier="metalcrate" tags="crate"><Sprite texture="c.png" sourcerect="0,0,20,20"/><Body width="20" height="20" density="10"/>
    <ItemContainer capacity="4"/></Item>
  <Item identifier="relic" tags="relictag"><Sprite texture="r.png" sourcerect="0,0,10,10"/><Body width="10" height="10" density="10"/>
    <Pickable slots="Any"/></Item>
  <Item identifier="helm" tags="navterminal"><Sprite texture="n.png" sourcerect="0,0,8,8"/><Steering powerconsumption="0"/></Item>
  <Item identifier="egg" health="100"><Sprite texture="e.png" sourcerect="0,0,10,10"/><Body width="10" height="10" density="20"/>
    <Pickable slots="Any"/></Item>
  <Item identifier="ore" tags="ore"><Sprite texture="o.png" sourcerect="0,0,20,20"/><Body width="20" height="20" density="20"/>
    <LevelResource/><Holdable slots="Any" attachable="true"/></Item>
  <Item identifier="cuffs" tags="handlocker"><Sprite texture="h.png" sourcerect="0,0,10,10"/><Body width="10" height="10" density="10"/>
    <Wearable slots="RightHand+LeftHand"><StatusEffect type="OnWearing" target="Character" lockhands="true" setvalue="true"/></Wearable></Item>
</Items>"#;

/// The common room with two shelves and a cargo waypoint.
const SUB: &str = r#"<Submarine name="Room" gameversion="1.15.40.0" recommendedcrewsizemin="2" recommendedcrewsizemax="4" type="Player">
  <Hull ID="1" rect="-1000,200,2000,400"/>
  <Structure ID="2" name="" identifier="wall" rect="-1016,-200,2032,32"/>
  <WayPoint ID="5" x="52" y="-77" spawn="Human" job="mechanic" idcardtags="ID_Mechanic" idcarddesc="Desc"/>
  <WayPoint ID="6" x="-300" y="-77" spawn="Human"/>
  <WayPoint ID="8" x="400" y="-77" spawn="Cargo"/>
  <Item ID="20" name="" identifier="shelf" rect="500,-100,40,40"/>
  <Item ID="21" name="" identifier="shelf" rect="600,-100,40,40"/>
</Submarine>"#;

const HUMAN: &str = r#"<Character SpeciesName="Human" humanoid="true" caninteract="true" specifierTags="true" disabledistance="9000">
  <health vitality="100"/>
  <inventory slots="Card, Head, InnerClothes, RightHand, LeftHand, Any, Any, Any, Any, Any" accessiblewhenalive="true"/>
  <Heads><Head tags="head1,male" sheetindex="0,0"/></Heads>
  <Vars><Var var="GENDER" tags="female,male"/></Vars>
  <ragdolls folder="default"/>
  <animations folder="default"/>
</Character>"#;

fn prefabs() -> MapPrefabs {
    let none = |_: &str| -> Option<PathBuf> { None };
    let parse = |x: &str| -> &'static Document { Box::leak(Box::new(Document::parse(x).unwrap())) };
    let walls = parse(
        r#"<prefabs><wall identifier="wall" body="true" width="16" height="16"><Sprite texture="w.png" sourcerect="0,0,16,16"/></wall></prefabs>"#,
    );
    let file = |d: &'static Document, kind| PrefabFile {
        root: &d.root,
        priority: 0,
        package: "Test",
        folder: String::new(),
        resolve: &none,
        kind,
    };
    let p = MapPrefabs::build(&[
        file(parse(ITEMS), PrefabKind::Item),
        file(parse(EXTRA_ITEMS), PrefabKind::Item),
        file(walls, PrefabKind::Structure),
    ]);
    assert!(p.errors.is_empty(), "{:?}", p.errors);
    p
}

fn events(actions: &str) -> EventContent {
    let doc = Document::parse(&format!(
        "<RandomEvents><EventPrefabs>{actions}</EventPrefabs></RandomEvents>"
    ))
    .unwrap();
    let e = EventContent::build(
        &[EventSource {
            root: &doc.root,
            priority: 0,
            package: "Test",
            path: "e.xml",
            core: true,
        }],
        &[],
    );
    assert!(e.errors.is_empty(), "{:?}", e.errors);
    e
}

fn mission_content(missions: &str) -> MissionContent {
    let doc = Document::parse(&format!("<Missions>{missions}</Missions>")).unwrap();
    let m = MissionContent::build(&[MissionSource {
        root: &doc.root,
        priority: 0,
        package: MissionPackage {
            vanilla: true,
            ..MissionPackage::default()
        },
        folder: String::new(),
        resolve: &|_| None,
    }]);
    assert!(m.errors.is_empty(), "{:?}", m.errors);
    m
}

fn content_of(missions: &str, scripts: &str) -> Arc<RoundContent> {
    let mut c = content_with(characters_with("Human", HUMAN));
    let docs: Vec<Document> = [LEVELS, TYPES, FACTIONS, TEXTS, NPCS]
        .iter()
        .map(|x| Document::parse(x).unwrap())
        .collect();
    c.map = Arc::new(
        MapContent::build(&MapContentFiles {
            level_params: vec![&docs[0].root],
            location_types: vec![&docs[1].root],
            factions: vec![&docs[2].root],
            ..MapContentFiles::default()
        })
        .with_missions(mission_content(missions)),
    );
    let texts = [TextFile::from_element(&docs[3].root)];
    c.texts = Arc::new(RoundTexts {
        english: TextStore::build(&texts, "English"),
        current: TextStore::build(&texts, "English"),
    });
    let mut outposts = OutpostContent::default();
    outposts.npc_sets.add_file(&docs[4].root);
    c.outposts = Arc::new(outposts);
    c.prefabs = Arc::new(prefabs());
    c.events = Some(Arc::new(events(scripts)));
    Arc::new(c)
}

fn level(seed: &str) -> LevelData {
    LevelData {
        seed: seed.to_owned(),
        level_type: LevelType::LocationConnection,
        difficulty: 20.0,
        biome: "testbiome".to_owned(),
        generation_params: "smallbasic".to_owned(),
        size: [36_000, 24_000],
        initial_depth: 150_000,
        has_beacon_station: false,
        is_beacon_active: false,
        has_hunting_grounds: false,
        originally_had_hunting_grounds: false,
        forced_outpost_params: None,
        event_history: Vec::new(),
        non_repeatable_events: Vec::new(),
        finished_events: Vec::new(),
        exhausted_event_sets: Vec::new(),
        events_exhausted: false,
        finished_source: None,
        source: None,
    }
}

/// Three empty locations in a row; at the first one, the second selected.
/// The missions are offered at the first towards the second and selected.
fn session_with(c: &RoundContent, dir: &str, missions: &[&str]) -> GameSession {
    let mut s = session();
    let path = std::env::temp_dir()
        .join(format!("abyssal-missions-{dir}-{}", std::process::id()))
        .join("Campaign.save");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    s.save_path = path.clone();
    s.load_path = path;
    s.archive.subs[0].data = abyssal_formats::save::write::gzip(SUB.as_bytes());
    let mut m = map();
    m.locations = (0..3)
        .map(|i| {
            let mut l = Location::new("Wild", [i as f32 * 100.0, 0.0]);
            l.name_identifier = format!("generic.{i}");
            l.display_name = format!("Loc{i}");
            l
        })
        .collect();
    m.locations[0].faction = Some("guild".into());
    m.locations[0].connections = vec![0];
    m.locations[1].connections = vec![0, 1];
    m.locations[2].connections = vec![1];
    let conn = |a: usize, b: usize, seed: &str| Connection {
        locations: [a, b],
        length: 100.0,
        biome: Some("testbiome".to_owned()),
        difficulty: 20.0,
        level: Some(level(seed)),
        passed: false,
        locked: false,
        source: None,
    };
    m.connections = vec![conn(0, 1, "leg-one"), conn(1, 2, "leg-two")];
    m.selected_location = Some(1);
    m.selected_connection = Some(0);
    for id in missions {
        let mut x = Mission::new(c.map.missions.get(id).expect(id), [0, 1]);
        x.selected = true;
        add(&mut m, 0, x);
    }
    s.map = m;
    if let Some(campaign) = s.campaign_mut() {
        for r in &mut campaign.crew.characters {
            r.species_name = "Human".into();
        }
        campaign.wallet.set_balance(1000);
    }
    s
}

struct Game {
    content: Arc<RoundContent>,
    round: BuiltRound,
    notices: Vec<RoundNotice>,
}

impl Game {
    fn new(name: &str, missions: &str, scripts: &str, selected: &[&str]) -> Self {
        let content = content_of(missions, scripts);
        let s = session_with(&content, name, selected);
        Self::play(content, s)
    }

    fn play(content: Arc<RoundContent>, s: GameSession) -> Self {
        let round = start_campaign_round(&content, s, &JobContext::detached()).unwrap();
        Self {
            content,
            round,
            notices: Vec::new(),
        }
    }

    fn run(&mut self, ticks: usize) {
        for _ in 0..ticks {
            self.round.sim.tick();
            update(&mut self.round.view(), &self.content, 1.0 / 60.0);
            self.notices.extend(self.round.campaign.take_notices());
        }
    }

    /// Header and text of the message boxes so far.
    fn boxes(&self) -> Vec<(String, String)> {
        self.notices
            .iter()
            .chain(&self.round.campaign.notices)
            .filter_map(|n| match n {
                RoundNotice::Box(b) => Some((b.header.clone(), b.text.clone())),
                _ => None,
            })
            .collect()
    }

    fn mission(&self, i: usize) -> &Mission {
        &self.round.campaign.missions.list[i].mission
    }

    fn map(&self) -> &CampaignMap {
        &self.round.session.as_ref().unwrap().map
    }

    fn offered(&self, l: usize) -> Vec<(String, i32)> {
        self.map().locations[l]
            .missions
            .available()
            .map(|m| (m.prefab.identifier.clone(), m.times_attempted))
            .collect()
    }

    fn balance(&self) -> i32 {
        let s = self.round.session.as_ref().unwrap();
        s.campaign().unwrap().wallet.balance
    }

    fn reputation(&self, f: &str) -> f32 {
        let c = self.round.session.as_ref().unwrap().campaign().unwrap();
        reputation::value(c, self.content.map.faction(f).unwrap())
    }

    /// Moves the submarine to the level's end and ends the round there.
    fn arrive(&mut self) -> RoundSummary {
        let main = self.round.info.main_sub;
        let level = self.round.level.level.clone().unwrap();
        let p = self
            .round
            .sim
            .physics()
            .submarine_world_position(main)
            .unwrap();
        let to = [level.end_exit.x as f32, level.end_exit.y as f32];
        self.round
            .sim
            .move_submarine(main, [to[0] - p[0], to[1] - p[1]]);
        self.end()
    }

    /// Ends the round with the transition that is available.
    fn end(&mut self) -> RoundSummary {
        // The next leg must be chosen before the round can end here.
        if let Some(s) = self.round.session.as_mut() {
            abyssal_world::campaign::transition::select_from(&mut s.map, 1, 2);
        }
        refresh_transition(&mut self.round.view(), &self.content);
        let kind = self.round.campaign.available.kind;
        assert_ne!(kind, TransitionKind::None);
        let builder = RoundBuilderImpl::new(Arc::clone(&self.content));
        let out = builder.end_round(&mut self.round, kind, false).unwrap();
        let save = out.save.unwrap();
        save.payload.write(&save.path.clone(), false).unwrap();
        out.summary
    }

    fn metadata(&self, key: &str) -> Option<MetaValue> {
        let s = self.round.session.as_ref().unwrap();
        s.campaign().unwrap().metadata.get(key).cloned()
    }
}

const CRATES: &str = r#"<CargoMission identifier="crates" type="Cargo" difficulty="2" reward="7">
  <Items><Item identifier="metalcrate" reward="250" maxcount="5"><Item identifier="tank" amount="2"/></Item></Items>
  <Reputation identifier="location" amount="5" amountforopposingfaction="-3"/>
  <Reputation identifier="nobody" amount="50"/>
  <Metadata identifier="crates.done" value="1" operation="Add"/>
</CargoMission>"#;

#[test]
fn cargo_from_selection_to_the_reward() {
    let mut g = Game::new("cargo", CRATES, "", &["crates"]);
    // Two shelves of three: five crates with two tanks each.
    let Runtime::Cargo(cargo) = &g.round.campaign.missions.list[0].runtime else {
        panic!("a cargo mission");
    };
    assert_eq!((cargo.plan.crates.len(), cargo.items.len()), (5, 15));
    let items = cargo.items.clone();
    let state = g.round.sim.mission_item(items[0]).unwrap();
    assert!(state.container.is_some() && state.sub == Some(0));
    let tank = g.round.sim.mission_item(items[1]).unwrap();
    assert_eq!(tank.container, Some(items[0]));
    assert!(g.round.sim.items_with_tag("cargomission").len() == 15);
    // The start message, with its variables.
    g.run(2);
    let orange = |s: &str| format!("‖color:gui.orange‖{s}‖end‖");
    assert_eq!(
        g.boxes(),
        [(
            "Crates".to_owned(),
            format!(
                "Bring them from {} to {} for {}.",
                orange("Loc0"),
                orange("Loc1"),
                orange("1,250")
            )
        )]
    );
    assert_eq!(g.mission(0).round_slot, Some(0));
    let summary = g.arrive();
    // 5 × 250 mk; 1250 × 0.1 × 1.1 experience for each of the two.
    assert_eq!(g.balance(), 1000 + 1250);
    assert_eq!((g.reputation("guild"), g.reputation("raiders")), (5.0, 7.0));
    assert_eq!(g.metadata("crates.done"), Some(MetaValue::Float(1.0)));
    let s = g.round.session.as_ref().unwrap();
    for c in &s.campaign().unwrap().crew.characters {
        assert_eq!(c.experience_points, 137, "{}", c.name);
        assert_eq!(c.missions_completed_since_death, 1);
    }
    // The cargo is gone and the mission with it.
    assert!(items.iter().all(|i| g.round.sim.mission_item(*i).is_none()));
    assert!(g.offered(0).is_empty());
    let m = &summary.missions[0];
    assert_eq!(
        (m.header.as_str(), m.state, m.difficulty),
        ("Crates", Some(true), 2)
    );
    assert_eq!(
        m.texts,
        [
            format!("250 mk x 5/5 = {}", orange("1,250 mk")),
            format!("All there: {}.", orange("1,250"))
        ]
    );
    assert!(
        m.reputation
            .as_ref()
            .unwrap()
            .1
            .contains("reputationformat")
    );
}

#[test]
fn lost_cargo_fails_the_mission() {
    let mut g = Game::new("lost", CRATES, "", &["crates"]);
    let Runtime::Cargo(cargo) = &g.round.campaign.missions.list[0].runtime else {
        panic!("a cargo mission");
    };
    let crate_ = cargo.items[0];
    g.round.sim.remove_mission_item(crate_);
    let summary = g.arrive();
    assert_eq!(g.balance(), 1000);
    assert_eq!(g.reputation("guild"), 0.0);
    assert!(g.offered(0).is_empty(), "a failed mission is gone");
    let m = &summary.missions[0];
    assert_eq!(m.state, Some(false));
    assert_eq!(m.texts, ["Failed."]);
    assert!(m.reputation.is_none());
}

#[test]
fn two_cargo_missions_share_the_shelves() {
    let two = format!(
        "{CRATES}{}",
        CRATES
            .replace("\"crates\"", "\"more\"")
            .replace("maxcount=\"5\"", "maxcount=\"9\"")
    );
    let content = content_of(&two, "");
    let mut s = session_with(&content, "two", &["crates", "more"]);
    // Before the round: five and one, as the map screen shows them.
    let mut other = session_with(&content, "two-preview", &[]);
    std::mem::swap(
        &mut other.map.locations[0].missions,
        &mut s.map.locations[0].missions,
    );
    let mut preview = Game::play(Arc::clone(&content), s);
    preview.round.session.as_mut().unwrap().map.locations[0].missions =
        other.map.locations[0].missions.clone();
    let view = preview.round.view();
    let shown: Vec<_> = other.map.locations[0]
        .missions
        .available()
        .map(|m| texts::reward(&view, m).unwrap())
        .collect();
    let crates = |r: &texts::Reward| (r.total, r.cargo.unwrap().crates, r.cargo.unwrap().max);
    assert_eq!(
        shown.iter().map(crates).collect::<Vec<_>>(),
        [(1250, 5, 5), (250, 1, 9)]
    );
    // Unticking the first one gives the second all the room.
    let map = &mut preview.round.session.as_mut().unwrap().map;
    map.locations[0].missions.available_mut()[0].selected = false;
    let second = map.locations[0]
        .missions
        .available()
        .nth(1)
        .unwrap()
        .clone();
    let r = texts::reward(&preview.round.view(), &second).unwrap();
    assert_eq!(crates(&r), (1500, 6, 9));
    // At the start the first mission's crates count twice (quirk): the
    // second one gets its minimum.
    let g = Game::play(content, other);
    let plans: Vec<usize> = g
        .round
        .campaign
        .missions
        .list
        .iter()
        .map(|m| match &m.runtime {
            Runtime::Cargo(c) => c.plan.crates.len(),
            _ => 0,
        })
        .collect();
    assert_eq!(plans, [5, 1]);
}

fn creatures(g: &Game, i: usize) -> Vec<EntityId> {
    match &g.round.campaign.missions.list[i].runtime {
        Runtime::Monster(m) => m.monsters.clone(),
        _ => panic!("a monster mission"),
    }
}

#[test]
fn monsters_are_hunted() {
    let xml = r#"<MonsterMission identifier="hunt" type="Monster" reward="500" monsterfile="Human" monstercount="2" tags="huntinggrounds">
      <Monster character="Human" min="1" max="1"/><message header="Good" text="Dead at [location1]."/></MonsterMission>
      <MonsterMission identifier="later" type="Monster" reward="100" monsterfile="Human" startdelay="2"/>"#;
    let content = content_of(xml, "");
    let mut s = session_with(&content, "monsters", &["hunt", "later"]);
    s.map.connections[0]
        .level
        .as_mut()
        .unwrap()
        .has_hunting_grounds = true;
    let mut g = Game::play(content, s);
    let hunted = creatures(&g, 0);
    assert_eq!(hunted.len(), 3);
    // Far from the submarine: disabled, and not a part of the crew's world.
    let enabled = |g: &Game, id| g.round.sim.character(id).unwrap().0.enabled;
    g.run(2);
    assert!(hunted.iter().all(|m| !enabled(&g, *m)));
    let Runtime::Monster(m) = &g.round.campaign.missions.list[0].runtime else {
        panic!();
    };
    assert!(!m.shown.is_empty(), "a sonar marker");
    // They wake up when the submarine comes near; the delayed ones do not.
    let at = g.round.sim.mission_creature(hunted[0]).position;
    let waiting = creatures(&g, 1)[0];
    let main = g.round.info.main_sub;
    let p = g
        .round
        .sim
        .physics()
        .submarine_world_position(main)
        .unwrap();
    g.round
        .sim
        .move_submarine(main, [at[0] - p[0] + 5000.0, at[1] - p[1]]);
    g.run(2);
    assert!(hunted.iter().all(|m| enabled(&g, *m)));
    assert!(g.round.sim.mission_creature(waiting).held && !enabled(&g, waiting));
    for m in &hunted {
        g.round.sim.kill_character(*m);
    }
    g.run(2);
    assert_eq!((g.mission(0).state, g.mission(1).state), (1, 0));
    let orange = "‖color:gui.orange‖Loc0‖end‖";
    assert_eq!(
        g.boxes().last().unwrap(),
        &("Good".to_owned(), format!("Dead at {orange}."))
    );
    g.run(130);
    assert!(!g.round.sim.mission_creature(waiting).held);
    let summary = g.arrive();
    // Hunting is done wherever the round ends; the other one stays.
    assert_eq!(g.balance(), 1500);
    assert_eq!(g.offered(0), [("later".to_owned(), 1)]);
    let states: Vec<_> = summary.missions.iter().map(|m| m.state).collect();
    assert_eq!(states, [Some(true), None]);
    let level = g.map().connections[0].level.as_ref().unwrap();
    assert!(
        !level.has_hunting_grounds,
        "the hunting grounds are cleared"
    );
}

const ESCORT: &str = r#"<EscortMission identifier="trip" type="Escort" reward="800" baseescortedcharacters="1" scalingescortedcharacters="0.5" EXTRA>
  <Characters><Character identifier="passenger" from="people"/><Character identifier="boss" from="people" escortidentifier="vip" color="255,0,0"/></Characters>
  <TerroristItems><Item identifier="welder"/><ChooseRandom><Item identifier="badge" mindifficulty="90"/></ChooseRandom></TerroristItems>
  <message text="Somebody died."/></EscortMission>"#;

fn escortees(g: &Game) -> Vec<EntityId> {
    match &g.round.campaign.missions.list[0].runtime {
        Runtime::Escort(e) => e.characters.clone(),
        _ => panic!("an escort mission"),
    }
}

#[test]
fn passengers_arrive() {
    let mut g = Game::new("escort", &ESCORT.replace("EXTRA", ""), "", &["trip"]);
    // 1 + 0.5 × (2 + 4) / 2 = 2.5 → 2 of each kind.
    let all = escortees(&g);
    assert_eq!(all.len(), 4);
    let team = |g: &Game, c| g.round.sim.character_brief(c).unwrap().team;
    assert!(all.iter().all(|c| team(&g, *c) == Team::FriendlyNpc));
    // Quirk: k + i, not i × count + k.
    let Runtime::Escort(e) = &g.round.campaign.missions.list[0].runtime else {
        panic!();
    };
    assert_eq!(e.vip, Some(all[2]));
    let color = |c| g.round.sim.name_color(c);
    assert_eq!(color(all[1]), Some([255, 0, 0, 255]));
    assert_eq!(
        (color(all[0]), color(all[3])),
        (Some([144, 238, 144, 255]), None)
    );
    assert!(!g.round.info.crew.contains(&all[0]));
    let hat = g.round.sim.carried_items(all[0]);
    assert_eq!(hat.len(), 1);
    g.run(60);
    let summary = g.arrive();
    assert_eq!(g.balance(), 1800);
    assert_eq!(summary.missions[0].state, Some(true));
    assert!(g.round.sim.mission_item(hat[0]).is_none(), "taken along");
    // The passengers are no crew: the save has two characters.
    let s = g.round.session.as_ref().unwrap();
    assert_eq!(s.campaign().unwrap().crew.characters.len(), 2);
}

#[test]
fn a_dead_passenger_fails_the_escort() {
    let mut g = Game::new("escort-dead", &ESCORT.replace("EXTRA", ""), "", &["trip"]);
    let all = escortees(&g);
    g.round.sim.kill_character(all[3]);
    g.run(1);
    assert_eq!(g.mission(0).state, 1);
    assert_eq!(g.round.campaign.missions.list[0].display(), Some(false));
    assert!(g.boxes().iter().any(|b| b.1 == "Somebody died."));
    let summary = g.arrive();
    assert_eq!(
        (g.balance(), summary.missions[0].state),
        (1000, Some(false))
    );
    assert!(g.offered(0).is_empty());
}

#[test]
fn terrorists_show_their_face_near_the_end() {
    let xml = ESCORT.replace("EXTRA", r#"terroristchance="0.4""#);
    let mut g = Game::new("terrorists", &xml, "", &["trip"]);
    let Runtime::Escort(e) = &g.round.campaign.missions.list[0].runtime else {
        panic!();
    };
    // ceil(0.4 × 0.8…1.2 × 4) = 2: the first two.
    let terrorists = e.terrorists.clone();
    let all = e.characters.clone();
    assert_eq!(terrorists, all[..2]);
    g.run(5);
    let team = |g: &Game, c| g.round.sim.character_brief(c).unwrap().team;
    assert_eq!(team(&g, all[0]), Team::FriendlyNpc);
    let main = g.round.info.main_sub;
    let level = g.round.level.level.clone().unwrap();
    let p = g
        .round
        .sim
        .physics()
        .submarine_world_position(main)
        .unwrap();
    g.round.sim.move_submarine(
        main,
        [
            level.end_exit.x as f32 - 7000.0 - p[0],
            level.end_exit.y as f32 - p[1],
        ],
    );
    g.run(3);
    for t in &terrorists {
        assert_eq!(team(&g, *t), Team::None);
        let tools = g.round.sim.carried_items(*t);
        assert_eq!(
            tools.len(),
            2,
            "their hat and a welder; the badge is too hard"
        );
    }
    assert_eq!(team(&g, all[2]), Team::FriendlyNpc);
    for t in &terrorists {
        g.round.sim.kill_character(*t);
    }
    g.run(1);
    assert_eq!(g.mission(0).state, 2);
    // Only the honest passengers must arrive.
    g.arrive();
    assert_eq!(g.balance(), 1800);
}

/// `ai-objectives.md` §16: nobody works on handcuffs under the crew's eyes.
#[test]
fn handcuffs_come_off_when_nobody_looks() {
    let mut g = Game::new("cuffs", &ESCORT.replace("EXTRA", ""), "", &["trip"]);
    let prisoner = escortees(&g)[0];
    let doc = Document::parse(r#"<Item identifier="cuffs" equip="true"/>"#).unwrap();
    let cuffs = abyssal_content::outposts::npcs::parse_item(&doc.root);
    g.round.sim.give_npc_item(prisoner, &cuffs);
    g.round.sim.start_escaping(prisoner);
    g.run(5);
    assert!(g.round.sim.hands_locked(prisoner));
    // At most ⌈16 / 2⌉ steps of 7.5 s × 1.25 are needed; the crew is in the
    // same room all the time.
    let enough = 60 * 80;
    g.run(enough);
    assert!(g.round.sim.hands_locked(prisoner), "watched");
    for c in g.round.info.crew.clone() {
        g.round.sim.kill_character(c);
    }
    g.run(enough);
    assert!(!g.round.sim.hands_locked(prisoner), "free");
}

const CUSTOM: &str = r#"<CustomMission identifier="custom" type="Test" reward="100" failurestate="5" allowretry="true">
  <TriggerEvent eventidentifier="start" state="0"/><TriggerEvent eventidentifier="after" state="1"/>
</CustomMission>
<GotoMission identifier="reach" type="GoTo" reward="50"><CompleteCheckDataAction identifier="flag" condition="eq true"/></GotoMission>
<BeaconMission identifier="beacon" type="Beacon" reward="900"/>"#;

#[test]
fn events_and_missions_drive_each_other() {
    let scripts = r#"
      <ScriptedEvent identifier="start"><CheckMissionAction missionidentifier="custom" missionstate="0">
        <Success><MissionStateAction operation="Add" value="1"/></Success></CheckMissionAction>
        <WaitAction time="100"/></ScriptedEvent>
      <ScriptedEvent identifier="after"><SetDataAction identifier="flag" value="true"/>
        <CheckMoneyAction amount="1001"><Failure><MoneyAction amount="1"/></Failure></CheckMoneyAction>
        <CheckMoneyAction amount="1001"><Success><SetDataAction identifier="rich" value="yes"/></Success></CheckMoneyAction>
        <WaitAction time="100"/><OnRoundEndAction><SetDataAction identifier="over" value="2"/></OnRoundEndAction></ScriptedEvent>"#;
    let mut g = Game::new("custom", CUSTOM, scripts, &["custom", "reach", "beacon"]);
    assert_eq!(g.mission(0).state, 0);
    g.run(30);
    assert_eq!(g.mission(0).state, 1);
    // State message 0, header included; the goto mission's data is set.
    assert!(g.boxes().contains(&("News".into(), "First.".into())));
    assert_eq!(g.metadata("flag"), Some(MetaValue::Bool(true)));
    assert_eq!(g.metadata("rich"), Some(MetaValue::String("yes".into())));
    // The map's copy knows the state too.
    assert_eq!(
        g.map().locations[0]
            .missions
            .available()
            .next()
            .unwrap()
            .state,
        1
    );
    let summary = g.arrive();
    // Custom is done; "reach" needs an outpost at the end, so it stays, and
    // so does the beacon: the level has no station.
    assert_eq!(g.balance(), 1101);
    let left = [("reach".to_owned(), 1), ("beacon".to_owned(), 1)];
    assert_eq!(g.offered(0), left);
    assert_eq!(g.metadata("over"), Some(MetaValue::Float(2.0)));
    let states: Vec<_> = summary.missions.iter().map(|m| m.state).collect();
    assert_eq!(states, [Some(true), None, None]);
    // All of it is in the save, and events of the next round read it.
    let path = g.round.session.as_ref().unwrap().save_path.clone();
    let loaded = GameSession::load(&path, &path, &g.content, 1).unwrap();
    let c = loaded.campaign().unwrap();
    assert_eq!(c.metadata.get("flag"), Some(&MetaValue::Bool(true)));
    assert_eq!(c.metadata.get("over"), Some(&MetaValue::Float(2.0)));
    let list: Vec<_> = loaded.map.locations[0]
        .missions
        .available()
        .map(|m| (m.prefab.identifier.clone(), m.times_attempted))
        .collect();
    assert_eq!(list, left);
    let next = Game::play(Arc::clone(&g.content), loaded);
    use abyssal_sim::sim::events::MetaValue as Sim;
    assert_eq!(next.round.sim.event_metadata("flag"), Some(Sim::Bool(true)));
    assert_eq!(
        next.round.sim.event_metadata("rich"),
        Some(Sim::Str("yes".into()))
    );
}

#[test]
fn unknown_metadata_survives_events() {
    let scripts = r#"<ScriptedEvent identifier="start"><SetDataAction identifier="count" value="2" operation="Add"/>
      <CheckDataAction identifier="who" condition="eq smith"><Failure><SetDataAction identifier="nobody" value="true"/></Failure></CheckDataAction>
      </ScriptedEvent>"#;
    let content = content_of(CUSTOM, scripts);
    let mut s = session_with(&content, "metadata", &["custom"]);
    let odd = MetaValue::Other {
        type_name: "Mod.Thing".into(),
        text: "x;y".into(),
    };
    let who = MetaValue::Identifier("smith".into());
    if let Some(c) = s.campaign_mut() {
        c.metadata.set("odd", odd.clone());
        c.metadata.set("count", MetaValue::Int(3));
        c.metadata.set("who", who.clone());
    }
    let mut g = Game::play(content, s);
    g.run(10);
    g.arrive();
    let path = g.round.session.as_ref().unwrap().save_path.clone();
    let loaded = GameSession::load(&path, &path, &g.content, 1).unwrap();
    let c = loaded.campaign().unwrap();
    assert_eq!(c.metadata.get("odd"), Some(&odd));
    assert_eq!(c.metadata.get("who"), Some(&who), "an identifier stays one");
    assert_eq!(c.metadata.get("count"), Some(&MetaValue::Float(5.0)));
    // An identifier is no string to `CheckDataAction`.
    assert_eq!(c.metadata.get("nobody"), Some(&MetaValue::Bool(true)));
}

#[test]
fn results_run_their_actions() {
    let xml = r#"<CustomMission identifier="good" type="a" successstate="0" reward="10" allowmultipleinsamelevel="true">
        <LocationTypeChange from="Wild" to="Camp"/>
        <ActionsOnComplete><SetDataAction identifier="won" value="1"/><MoneyAction amount="5"/>
          <ModifyLocationAction targetlocation="MissionEndLocation" faction="raiders" name="New Place"/></ActionsOnComplete>
        <ActionsOnFailure><SetDataAction identifier="lost" value="1"/></ActionsOnFailure></CustomMission>
      <CustomMission identifier="bad" type="b" reward="10">
        <ActionsOnFailure><SetDataAction identifier="lost" value="1"/><WaitAction time="5"/>
          <SetDataAction identifier="lost" value="1" operation="Add"/></ActionsOnFailure></CustomMission>
      <CustomMission identifier="late" type="c" timelimitworldsteps="1">
        <ActionsOnFailure><SetDataAction identifier="toolate" value="true"/></ActionsOnFailure></CustomMission>"#;
    let scripts = r#"<ScriptedEvent identifier="give up"><MissionStateAction missionidentifier="bad" forcefailure="true"/></ScriptedEvent>"#;
    let mut g = Game::new("results", xml, scripts, &["good", "bad", "late"]);
    g.round.sim.start_event("give up").unwrap();
    g.run(5);
    assert!(g.mission(1).force_failure);
    assert!(
        !g.offered(0).iter().any(|(i, _)| i == "bad"),
        "gone at once"
    );
    let summary = g.arrive();
    assert_eq!(g.balance(), 1015);
    assert_eq!(g.metadata("won"), Some(MetaValue::Float(1.0)));
    // The failure actions run one second per step.
    assert_eq!(g.metadata("lost"), Some(MetaValue::Float(2.0)));
    assert_eq!(g.metadata("toolate"), Some(MetaValue::Bool(true)));
    let l = &g.map().locations;
    assert_eq!(
        (l[0].location_type.as_str(), l[1].display_name.as_str()),
        ("Camp", "New Place")
    );
    assert_eq!(l[1].faction.as_deref(), Some("raiders"));
    let states: Vec<_> = summary.missions.iter().map(|m| m.state).collect();
    assert_eq!(states, [Some(true), Some(false), None]);
}

#[test]
fn an_item_in_the_open_level_is_brought_home() {
    let xml = r#"<SalvageMission identifier="relic" type="Salvage" reward="300" itemidentifier="relic" spawntype="MainPath"
        pickedupmessage="Got it." allretrievedmessage="All of it."/>
      <CombatMission identifier="wrecked" type="Combat"/>"#;
    let mut g = Game::new("salvage", xml, "", &["relic", "wrecked"]);
    assert!(matches!(
        g.round.campaign.missions.list[1].runtime,
        Runtime::Later
    ));
    let Runtime::Salvage(s) = &g.round.campaign.missions.list[0].runtime else {
        panic!("a salvage mission");
    };
    let item = s.targets[0].item.unwrap();
    let at = g.round.sim.mission_item(item).unwrap();
    assert!(at.sub.is_none() && at.position != [0.0; 2]);
    g.run(3);
    assert_eq!(g.mission(0).state, 0);
    // In somebody's hands on board: picked up and retrieved at once.
    let me = g.round.info.controlled.unwrap();
    assert!(g.round.sim.pick_item(me, item));
    g.run(1);
    assert_eq!(g.mission(0).state, 2);
    let said: Vec<String> = g.boxes().into_iter().map(|b| b.1).collect();
    assert_eq!(said, ["Got it.", "All of it."]);
    g.arrive();
    assert_eq!(g.balance(), 1300);
    assert!(g.round.sim.mission_item(item).is_none());
    assert_eq!(g.offered(0), [("wrecked".to_owned(), 1)]);
}

/// A nest (§7.5): its guards come when somebody is near, it is done when
/// every egg is broken, and the crew has to get away.
#[test]
fn a_nest_is_destroyed() {
    let xml = r#"<NestMission identifier="nest" type="Nest" reward="400" spawntype="MainPath" monsterspawnradius="3000">
        <Items><Item identifier="egg"/><Item identifier="egg"/></Items><Monster character="Human" amount="2"/></NestMission>"#;
    let nest = |g: &Game| match &g.round.campaign.missions.list[0].runtime {
        Runtime::Nest(n) => (n.items(), n.position),
        r => panic!("a nest: {r:?}"),
    };
    let mut g = Game::new("nest", xml, "", &["nest"]);
    let (eggs, at) = nest(&g);
    assert_eq!(eggs.len(), 2);
    let people = |g: &Game| g.round.sim.character_briefs().len();
    let crew = people(&g);
    g.run(30);
    assert_eq!((g.mission(0).state, people(&g)), (0, crew));
    // The eggs hang still in the open water.
    let p = g.round.sim.mission_item(eggs[0]).unwrap();
    assert!(p.sub.is_none() && (p.position[1] - at[1]).abs() < 5.0);
    let me = g.round.info.controlled.unwrap();
    g.round.sim.teleport_character(me, [at[0], at[1] + 500.0]);
    g.run(2);
    assert_eq!(people(&g), crew + 2, "the guards");
    for e in eggs {
        assert_eq!(g.mission(0).state, 0);
        g.round.sim.set_item_condition(e, 0.0);
        g.run(1);
    }
    assert_eq!(g.mission(0).state, 1);
    let home = g.round.sim.physics().submarine_world_position(0).unwrap();
    g.round.sim.teleport_character(me, home);
    let summary = g.arrive();
    assert_eq!(summary.missions[0].state, Some(true));
    assert_eq!(g.balance(), 1400);

    // An untouched nest is no failure: it waits for the next time.
    let mut g = Game::new("nest-left", xml, "", &["nest"]);
    g.run(3);
    g.arrive();
    assert_eq!(g.balance(), 1000);
    assert_eq!(g.offered(0), [("nest".to_owned(), 1)]);
}

/// Minerals (§7.6): a cluster on the walls, collected by hand; the outpost
/// keeps its share, and losing them again fails the mission.
#[test]
fn minerals_are_collected() {
    let xml = r#"<MineralMission identifier="dig" type="Mineral" reward="500" positiontype="MainPath" resourcehandoveramount="0.5">
        <Items><Item identifier="ore"/><Item identifier="ore"/><Item identifier="ore"/></Items></MineralMission>"#;
    let ores = |g: &Game| match &g.round.campaign.missions.list[0].runtime {
        Runtime::Mineral(m) => m.resources[0].grown.clone(),
        r => panic!("minerals: {r:?}"),
    };
    let collected = |name: &str| {
        let mut g = Game::new(name, xml, "", &["dig"]);
        let list = ores(&g);
        assert_eq!(list.len(), 3);
        for o in &list {
            let (_, hangs) = g.round.sim.level_resource(*o).expect("a resource");
            assert!(hangs && g.round.sim.mission_item(*o).unwrap().sub.is_none());
        }
        g.run(3);
        assert_eq!(g.mission(0).state, 0);
        let me = g.round.info.controlled.unwrap();
        for o in &list {
            assert!(g.round.sim.pick_item(me, *o), "taken off the wall");
        }
        g.run(1);
        assert_eq!(g.mission(0).state, 1);
        (g, list)
    };
    let (mut g, list) = collected("minerals");
    let summary = g.arrive();
    assert_eq!(summary.missions[0].state, Some(true));
    assert_eq!(g.balance(), 1500);
    // Half of three, to the even number: two.
    let left = |g: &Game, l: &[EntityId]| {
        l.iter()
            .filter(|o| g.round.sim.mission_item(**o).is_some())
            .count()
    };
    assert_eq!(left(&g, &list), 1);

    let (mut g, list) = collected("minerals-lost");
    g.round.sim.remove_mission_item(list[0]);
    let summary = g.arrive();
    assert_eq!(summary.missions[0].state, Some(false));
    assert_eq!(g.balance(), 1000);
}

/// Content with two vessels for encounters; that of the raiders has a helm.
fn with_vessels(xml: &str, scripts: &str) -> Arc<RoundContent> {
    use abyssal_content::level_subs::EnemySubFile;
    use abyssal_content::outposts::modules::SubFile;
    let vessel = |tags: &str, extra: &str| {
        let xml = format!(
            r#"<Submarine name="Raider" gameversion="1.15.40.0" type="AIControlled" missiontags="{tags}" reward="750"
              layerhiddenbydefault="extra" recommendedcrewsizemin="2" recommendedcrewsizemax="4">
              <Hull ID="1" rect="-1000,200,2000,400"/>
              <Structure ID="2" name="" identifier="wall" rect="-1016,-200,2032,32" maxhealth="100"/>
              <WayPoint ID="6" x="-300" y="-77" spawn="Human"/><WayPoint ID="8" x="400" y="-77" spawn="Cargo"/>
              <Item ID="20" name="" identifier="shelf" rect="500,-100,40,40"/>
              <Item ID="22" name="" identifier="shelf" rect="700,-100,40,40" layer="extra"/>{extra}</Submarine>"#
        );
        let doc = Document::parse(&xml).unwrap();
        EnemySubFile::new(SubFile::new(
            format!("{tags}.sub").into(),
            0,
            Arc::new(doc.root),
        ))
    };
    let helm = r#"<Item ID="21" name="" identifier="helm" rect="-300,-60,40,40"/>"#;
    let mut content = (*content_of(xml, scripts)).clone();
    let mut outposts = (*content.outposts).clone();
    outposts.level_subs.enemies = vec![vessel("others", ""), vessel("raiders", helm)];
    content.outposts = Arc::new(outposts);
    Arc::new(content)
}

/// A vessel with a crew of its own (§7.9, `ship-command.md`): its commander
/// has somebody at the helm, sails to the enemy and rams it for want of guns;
/// the crew's death completes the mission.
#[test]
fn a_pirate_vessel_is_commanded_and_beaten() {
    use abyssal_content::orders::OrderPrefabs;
    use abyssal_sim::sim::ship_command::{State, Work};
    use abyssal_world::missions::encounter;
    let xml = r#"<SubmarineEncounterMission identifier="raid" type="Pirate" team="Team2" tags="raiders" EnableLayers="extra">
        <Characters><Character typeidentifier="chief"/><Character identifier="passenger" from="people" minamount="2" maxamount="2"/></Characters>
        <CharacterTypes><T typeidentifier="chief"><C identifier="boss" from="people" iscommander="true"/></T></CharacterTypes>
        <Items><Item identifier="tank" infinite="true"/><Item identifier="relic" requireitemonsub="nothing"/></Items>
        </SubmarineEncounterMission>"#;
    let content = with_vessels(xml, "");
    let start = |name: &str| {
        let s = session_with(&content, name, &["raid"]);
        let mut g = Game::play(Arc::clone(&content), s);
        let orders = Document::parse(
            r#"<Orders><Order identifier="dismissed"/>
              <Order identifier="steer" options="maintainposition" hiddenoptions="navigatetactical" category="operate" mustsettarget="true"/>
              <Order identifier="fixleaks"/><Order identifier="repairsystems"/></Orders>"#,
        )
        .unwrap();
        let mut p = OrderPrefabs::default();
        p.add_file(&orders.root);
        g.round.sim.set_order_prefabs(Arc::new(p));
        g
    };
    let mut g = start("pirates");
    let raid = |g: &Game| match &g.round.campaign.missions.list[0].runtime {
        Runtime::Encounter(e) => (e.sub.unwrap(), e.command.unwrap(), e.crew.clone(), e.reward),
        r => panic!("an encounter: {r:?}"),
    };
    let (sub, command, crew, reward) = raid(&g);
    assert_eq!(
        (crew.len(), reward),
        (3, 750),
        "the submarine names the reward"
    );
    let shown = g.round.records.submarines[sub]
        .entities
        .iter()
        .filter(|e| e.layer == "extra")
        .all(|e| !e.disabled);
    assert!(shown, "its layer is on");
    let view = |g: &Game| g.round.sim.ship_command(command).unwrap();
    assert_eq!(view(&g).commander, crew[0]);
    let steers = |g: &Game| {
        let v = view(g);
        let d = v.duties.iter().find(|d| matches!(d.0, Work::Steer(_)));
        d.unwrap().2
    };
    g.run(60 * 8);
    let first = steers(&g).expect("somebody steers");
    assert!(crew.contains(&first));
    // A used up tank is replaced; nobody has the thing for the relic.
    let tanks = |g: &Game| {
        let list = g.round.sim.items_in(sub);
        assert!(!list.iter().any(|(_, i)| i == "relic"));
        list.into_iter()
            .filter(|(_, i)| i == "tank")
            .collect::<Vec<_>>()
    };
    let old = tanks(&g);
    assert_eq!(old.len(), 1);
    g.round.sim.remove_mission_item(old[0].0);
    g.run(2);
    assert_eq!(tanks(&g).len(), 1);
    // The next steersman.
    g.round.sim.kill_character(first);
    g.run(60 * 8);
    let second = steers(&g).expect("somebody else steers");
    assert_ne!(first, second);
    // Within reach: found, and rammed.
    let (main, at) = {
        let p = g.round.sim.physics();
        let m = p.submarine_world_position(g.round.info.main_sub).unwrap();
        (m, p.submarine_world_position(sub).unwrap())
    };
    g.round
        .sim
        .move_submarine(sub, [main[0] + 5000.0 - at[0], main[1] - at[1]]);
    g.run(60 * 5);
    assert_eq!(g.mission(0).state, encounter::FOUND);
    assert_eq!(view(&g).state, State::Ram);
    g.round.sim.stop_ship_command_fighting(command);
    g.run(60 * 5);
    assert_eq!(view(&g).state, State::Stationary);
    for c in crew {
        g.round.sim.kill_character(c);
    }
    g.run(2);
    assert_eq!(g.mission(0).state, encounter::DONE);
    let summary = g.arrive();
    assert_eq!(summary.missions[0].state, Some(true));
    assert_eq!(g.balance(), 1750);

    // They got away: failed, and not offered again.
    let mut g = start("pirates-away");
    g.run(3);
    let summary = g.arrive();
    assert_eq!(summary.missions[0].state, Some(false));
    assert_eq!((g.balance(), g.offered(0).len()), (1000, 0));
}

/// A vessel that waits above the level until an event shows it, crewed by
/// people of the mission's faction, which is thankful for help against
/// creatures (§7.9 "Character attacked", `event-actions.md` §10.23).
#[test]
fn a_hidden_vessel_appears_and_is_thankful() {
    use abyssal_world::missions::{encounter, encounter_helped};
    let xml = r#"<SubmarineEncounterMission identifier="friends" type="SubmarineEncounter" team="FriendlyNPC" tags="raiders"
          faction="guild" ShouldSubmarineStartHidden="true" sonarlabel="x">
        <Characters><Character identifier="boss" from="people" iscommander="true"/></Characters>
        </SubmarineEncounterMission>"#;
    let content = with_vessels(
        xml,
        r#"<ScriptedEvent identifier="reveal"><UnhideSubmarineEncounterAction/></ScriptedEvent>"#,
    );
    let s = session_with(&content, "hidden", &["friends"]);
    let mut g = Game::play(Arc::clone(&content), s);
    let raid = |g: &Game| match &g.round.campaign.missions.list[0].runtime {
        Runtime::Encounter(e) => (e.sub.unwrap(), e.crew.clone(), e.faction.clone()),
        r => panic!("an encounter: {r:?}"),
    };
    let (sub, crew, faction) = raid(&g);
    let height = |g: &Game| g.round.sim.physics().submarine_world_position(sub).unwrap()[1];
    let top = g.round.level.level.as_ref().unwrap().height as f32;
    g.run(5);
    assert!(height(&g) > top + 500.0, "above the level: {}", height(&g));
    assert_eq!(g.mission(0).state, 0, "nobody finds it there");
    assert_eq!(faction, "guild");
    assert_eq!(g.round.sim.outpost_npc(crew[0]).unwrap().faction, "guild");
    g.round.sim.start_event("reveal").unwrap();
    g.run(5);
    assert_eq!(g.mission(0).state, encounter::FOUND);
    assert!(height(&g) < top, "in the level: {}", height(&g));

    // Help: 0.025 per damage, no more than 2 in all, only for this vessel.
    let me = g.round.sim.controlled().unwrap();
    let help = |g: &mut Game, by, damage, prey| {
        let before = g.reputation("guild");
        encounter_helped(&mut g.round.view(), &content, by, damage, prey);
        g.reputation("guild") - before
    };
    assert_eq!(help(&mut g, me, 40.0, sub + 1), 0.0, "somebody else's prey");
    assert_eq!(help(&mut g, crew[0], 40.0, sub), 0.0, "their own shots");
    assert!((help(&mut g, me, 40.0, sub) - 1.0).abs() < 1e-3);
    assert!((help(&mut g, me, 80.0, sub) - 2.0).abs() < 1e-3);
    assert_eq!(help(&mut g, me, 40.0, sub), 0.0, "thankful enough");
}

/// Events that need a certain place to go to look at the connections of the
/// current location (`events.md` §9.1).
#[test]
fn events_look_where_one_can_go() {
    use abyssal_sim::sim::events::EventError;
    let event = |id: &str, rules: &str| {
        format!(
            r#"<ScriptedEvent identifier="{id}" {rules}><WaitAction time="1"/></ScriptedEvent>"#
        )
    };
    let scripts = [
        event("anywhere", ""),
        event("wild", r#"requireddestinationtypes="wild""#),
        event("camp", r#"requireddestinationtypes="camp""#),
        event(
            "raiders",
            r#"requireddestinationtypes="wild" requireddestinationfaction="raiders""#,
        ),
        event(
            "beacon",
            r#"requireddestinationtypes="wild" requirebeaconstation="true""#,
        ),
    ]
    .concat();
    let mut g = Game::new("ways", "", &scripts, &[]);
    g.run(2);
    for (id, starts) in [
        ("anywhere", true),
        ("wild", true),
        ("camp", false),
        ("raiders", false),
        ("beacon", false),
    ] {
        match g.round.sim.start_event(id) {
            Ok(_) => assert!(starts, "{id}"),
            Err(EventError::NoDestination(e)) => assert!(!starts && e == id),
            Err(e) => panic!("{id}: {e}"),
        }
    }
}

/// The synced stream after the start is the one the draws of §6.9 and §7.2
/// leave: positions first, in session order.
#[test]
fn synced_draws_follow_the_missions() {
    use abyssal_core::random::{GameRng, MtRandom, random_index, range_f32};
    use abyssal_sim::sim::info::SyncedRng;
    let xml = r#"<CustomMission identifier="none" type="a"/>
      <CargoMission identifier="one" type="Cargo"><Items><Item identifier="tank" maxcount="1"/></Items></CargoMission>
      <MonsterMission identifier="hunt" type="Monster" monsterfile="Human" minDistFromSubs="0"/>"#;
    let stream = |missions: &[&str]| -> (MtRandom, BuiltRound) {
        let content = content_of(xml, "");
        let mut s = session_with(&content, "draws", missions);
        // Without shelves nothing draws from the stream after the missions.
        let bare = SUB
            .lines()
            .filter(|l| !l.contains("<Item "))
            .collect::<String>();
        s.archive.subs[0].data = abyssal_formats::save::write::gzip(bare.as_bytes());
        let g = Game::play(content, s);
        (
            g.round.sim.world().resource::<SyncedRng>().0.clone(),
            g.round,
        )
    };
    let (mut bare, _) = stream(&["none"]);
    let (mut played, round) = stream(&["one", "hunt"]);
    // One cargo waypoint and its offset, then one position of interest.
    assert_eq!(random_index(&mut bare, 1), Some(0));
    let x = range_f32(&mut bare, -20.0, 20.0);
    let Runtime::Cargo(c) = &round.campaign.missions.list[0].runtime else {
        panic!();
    };
    let main = round.sim.physics().submarine_world_position(0).unwrap();
    let tank = round.sim.mission_item(c.items[0]).unwrap();
    // The submarine is recentred when it loads.
    let waypoint = round.records.submarines[0]
        .entities
        .iter()
        .find(|e| matches!(&e.kind, abyssal_sim::EntityKind::WayPoint(w) if w.spawn == "Cargo"))
        .unwrap();
    let expected = main[0] + waypoint.rect.x as f32 + 8.0 + x;
    assert!(
        (tank.position[0] - expected).abs() < 2.0,
        "{tank:?} {expected}"
    );
    let level = round.level.level.as_ref().unwrap();
    use abyssal_world::level::PositionType;
    let open: Vec<_> = level
        .positions_of_interest
        .iter()
        .filter(|p| {
            matches!(
                p.position_type,
                PositionType::MainPath | PositionType::SidePath
            )
        })
        .filter(|p| {
            !level.is_inside_wall(abyssal_world::level::math::Vec2::new(
                p.position.x as f32,
                p.position.y as f32,
            ))
        })
        .collect();
    let i = random_index(&mut bare, open.len()).unwrap();
    let Runtime::Monster(m) = &round.campaign.missions.list[1].runtime else {
        panic!();
    };
    let p = open[i].position;
    assert_eq!(m.positions, [[p.x as f32, p.y as f32]]);
    assert_eq!(bare.next_double(), played.next_double(), "no other draw");
}

/// `talents/03-abilities.md` §5 and `missions.md` §3.3, §6.6: money,
/// experience and reputation with talents; what a talent asks of the
/// campaign; the record in the save and the next round.
#[test]
fn talents_change_what_a_mission_brings() {
    use abyssal_content::prefab_files::PrefabSource;
    use abyssal_content::talents::TalentContent;
    use abyssal_formats::save::session::{SavedStat, Talent};

    let talents: &'static Document = Box::leak(Box::new(
        Document::parse(
            r#"<Talents><Talent identifier="trader">
          <AbilityGroupEffect><Abilities>
            <CharacterAbilityGiveStat stattype="MissionMoneyGainMultiplier" value="0.1"/>
            <CharacterAbilityGiveStat stattype="MissionExperienceGainMultiplier" value="0.2"/>
            <CharacterAbilitySetMetadataInt identifier="traded" value="4"/></Abilities></AbilityGroupEffect>
          <AbilityGroupEffect abilityeffecttype="OnGainMissionMoney"><Conditions><AbilityConditionMission missiontype="Cargo"/></Conditions>
            <Abilities><CharacterAbilityModifyValue multiplyvalue="1.2"/></Abilities></AbilityGroupEffect>
          <AbilityGroupEffect abilityeffecttype="OnGainMissionExperience"><Abilities><CharacterAbilityModifyValue multiplyvalue="2"/></Abilities></AbilityGroupEffect>
          <AbilityGroupEffect abilityeffecttype="OnCrewGainMissionReputation"><Abilities><CharacterAbilityModifyValue multiplyvalue="2"/></Abilities></AbilityGroupEffect>
          <AbilityGroupEffect abilityeffecttype="OnAnyMissionCompleted"><Abilities><CharacterAbilityGiveMoney amount="10"/>
            <CharacterAbilityGivePermanentStat statidentifier="done" value="1"/></Abilities></AbilityGroupEffect>
          <AbilityGroupEffect abilityeffecttype="OnLocationVisited"><Abilities><CharacterAbilityGiveExperience amount="3"/></Abilities></AbilityGroupEffect>
        </Talent></Talents>"#,
        )
        .unwrap(),
    ));
    let source = PrefabSource {
        root: &talents.root,
        priority: 0,
    };
    let learned = TalentContent::build(&[source], &[]);
    assert!(learned.errors.is_empty(), "{:?}", learned.errors);
    let mut content = Arc::into_inner(content_of(CRATES, "")).unwrap();
    // Temporary stats live with the health of a body.
    let mut people = characters_with("Human", HUMAN);
    people.afflictions = Arc::new(afflictions());
    content.characters = Arc::new(people);
    let mut crew = Arc::into_inner(content.crew).unwrap();
    crew.talents = Arc::new(learned);
    content.crew = Arc::new(crew);
    let mut s = session_with(&content, "talents", &["crates"]);
    let ann = &mut s.campaign_mut().unwrap().crew.characters[0];
    ann.talents.talents.push(Talent {
        identifier: "trader".into(),
        ..Talent::default()
    });
    ann.saved_stats.stats.push(SavedStat {
        stat_type: "FromTheFuture".into(),
        identifier: "x".into(),
        value: 2.5,
        ..SavedStat::default()
    });
    let mut g = Game::play(Arc::new(content), s);
    let who = g.round.info.crew[0];
    assert_eq!(g.round.sim.active_talents(who), ["trader"]);
    g.run(5);
    assert_eq!(g.metadata("traded"), Some(MetaValue::Int(4)));
    let stat = abyssal_content::talents::stats::StatType::MissionMoneyGainMultiplier;
    assert_eq!(g.round.sim.stat(who, stat), 0.1);
    let summary = g.arrive();
    // 1250 × (1.2 + 0.1), and 10 for the mission.
    assert_eq!(g.balance(), 1000 + 1625 + 10);
    // Twice the gain; the opposing faction's share stays.
    assert_eq!(
        (g.reputation("guild"), g.reputation("raiders")),
        (10.0, 7.0)
    );
    assert!(summary.missions[0].texts[0].ends_with("+ 375"));
    let path = g.round.session.as_ref().unwrap().save_path.clone();
    let loaded = GameSession::load(&path, &path, &g.content, 1).unwrap();
    let crew = &loaded.campaign().unwrap().crew.characters;
    // 137.5 × 1.2 for each; Ann twice that, and 3 for the new place.
    let gained: Vec<i32> = crew.iter().map(|c| c.experience_points).collect();
    assert_eq!(gained, [333, 165]);
    let stats: Vec<_> = crew[0]
        .saved_stats
        .stats
        .iter()
        .map(|s| (s.stat_type.as_str(), s.identifier.as_str(), s.value))
        .collect();
    assert_eq!(stats, [("None", "done", 1.0), ("FromTheFuture", "x", 2.5)]);
    assert_eq!(crew[0].talents.talents.len(), 1);
    let next = Game::play(Arc::clone(&g.content), loaded);
    let who = next.round.info.crew[0];
    assert_eq!(next.round.sim.active_talents(who), ["trader"]);
}

/// `docs/specs/achievements.md` §3.1, §4, §5.1: a round from its start to its end.
#[test]
fn a_round_earns_its_achievements() {
    let missions = CRATES.replace(
        "<CargoMission ",
        r#"<CargoMission achievementidentifier="CargoMission" "#,
    );
    let hired = "coalitionspecialhire1_hired";
    let scripts = format!(
        r#"<ScriptedEvent identifier="start"><SetDataAction identifier="{hired}" value="true"/>
        <SetDataAction identifier="pathofthebikehorn" value="6"/></ScriptedEvent>
      <ScriptedEvent identifier="horn"><SetDataAction identifier="pathofthebikehorn" value="1" operation="Add"/></ScriptedEvent>"#
    );
    let mut g = Game::new("feats", &missions, &scripts, &["crates"]);
    let names = |g: &mut Game| -> Vec<&'static str> {
        { g.round.sim.take_feats().into_iter() }
            .filter_map(|f| match f {
                Feat::Achievement { name, .. } => Some(name),
                _ => None,
            })
            .collect()
    };
    // Nobody has asked yet.
    assert!(!g.round.sim.watches_feats());
    // The biome of the fixture is none that Steam knows; the first real one is.
    g.round.level.biome = Some("Cold Caverns".to_owned());
    feats::begin(&mut g.round.view(), Judge::Alone { campaign: true });
    assert_eq!(names(&mut g), ["discovercoldcaverns"]);

    g.round.sim.start_event("start").unwrap();
    g.run(10);
    let hired = "campaignmetadata_coalitionspecialhire1_hired_true";
    assert_eq!(names(&mut g), [hired]);
    g.round.sim.start_event("horn").unwrap();
    g.run(5);
    assert_eq!(names(&mut g), ["campaignmetadata_pathofthebikehorn_7"]);

    let width = g.round.level.level.as_ref().unwrap().width;
    // The builder takes them away with the round; here they are asked for before.
    let main = g.round.info.main_sub;
    let end = g.round.level.level.clone().unwrap().end_exit;
    let at = { g.round.sim.physics().submarine_world_position(main) }.unwrap();
    let way = [end.x as f32 - at[0], end.y as f32 - at[1]];
    g.round.sim.move_submarine(main, way);
    for m in &mut g.round.campaign.missions.list {
        m.mission.completed = true;
    }
    feats::end(&mut g.round.view());
    let told = g.round.sim.take_feats();
    let has = |name: &str| {
        { told.iter() }.any(|f| matches!(f, Feat::Achievement { name: n, .. } if *n == name))
    };
    assert!(told.contains(&Feat::Travelled(width)), "{told:?}");
    assert!(has("cargomission") && has("nodamagerun"), "{told:?}");
    // Two of the crew have made it, and nobody has died.
    assert!(!has("lonesailor") && !has("lastmanstanding"), "{told:?}");
    assert!(!has("survivereactormeltdown"), "{told:?}");
    // The own character's job.
    let me = g.round.sim.controlled().unwrap();
    let job = { g.round.sim.character_info(me) }.and_then(|i| i.job.as_ref());
    let job = format!("{}round", job.unwrap().identifier());
    if let Some(known) = abyssal_sim::sim::feats::known(&job) {
        assert!(has(known), "{known}: {told:?}");
    }
    feats::end(&mut g.round.view());
    assert_eq!(g.round.sim.take_feats(), [], "a round ends once");
}
