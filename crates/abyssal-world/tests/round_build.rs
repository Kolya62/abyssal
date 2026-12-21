// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Determinism of a campaign round build (ADR 0021 "Consequences": the same
//! session gives the same staging world inline and on the build thread with
//! delays injected between stages): entity ids, crew, info records and the
//! simulation after 60 ticks are equal. Hand-written fixtures only (the
//! character, item and job fixtures follow `abyssal-sim/tests/character_info.rs`).

#![allow(clippy::unwrap_used)]

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use abyssal_content::characters::{CharacterFile, CharacterFs, CharacterPrefabs};
use abyssal_content::jobs::{CrewContent, JobsFile};
use abyssal_content::prefabs::{MapPrefabs, PrefabFile, PrefabKind};
use abyssal_core::random::MtRandom;
use abyssal_formats::save::archive::{SaveArchive, SubEntry};
use abyssal_formats::save::session as saved;
use abyssal_l10n::TextStore;
use abyssal_world::flow::{
    BuildError, FlowCommand, FlowState, JobContext, JobMode, RoundBuilder, RoundFlow, SaveRequest,
};
use abyssal_world::map::{CampaignMap, Location, MapContent, MapContentFiles};
use abyssal_world::round::{BuiltRound, RoundContent, RoundTexts, TestSetup, start_campaign_round};
use abyssal_world::session::{GameSession, NewCampaignSetup};
use abyssal_xml::Document;

/// In-memory character files; lookups ignore case.
struct MemFs(Vec<(String, String)>);

impl CharacterFs for MemFs {
    fn resolve(&self, _package: usize, raw: &str) -> Option<PathBuf> {
        let wanted = format!("/{}", raw.replace('\\', "/").trim_end_matches('/')).to_lowercase();
        for (path, _) in &self.0 {
            let lower = path.to_lowercase();
            if lower == wanted {
                return Some(PathBuf::from(path));
            }
            if lower.starts_with(&format!("{wanted}/")) {
                return Some(PathBuf::from(&path[..wanted.len()]));
            }
        }
        None
    }

    fn list_files(&self, dir: &Path) -> Vec<PathBuf> {
        self.0
            .iter()
            .map(|(p, _)| PathBuf::from(p))
            .filter(|p| p.parent() == Some(dir))
            .collect()
    }

    fn load(&self, path: &Path) -> Result<Document, String> {
        let text = self
            .0
            .iter()
            .find(|(p, _)| Path::new(p) == path)
            .map(|(_, c)| c)
            .ok_or_else(|| format!("{} not found", path.display()))?;
        Document::parse(text).map_err(|e| e.to_string())
    }
}

const WALKER: &str = r#"<Character SpeciesName="Walker" humanoid="true" caninteract="true" specifierTags="true">
  <health vitality="100"/>
  <inventory slots="Card, Head, InnerClothes, RightHand, LeftHand, Any, Any, Any, Any, Any" accessiblewhenalive="true"/>
  <Heads><Head tags="head1,male" sheetindex="0,0"/></Heads>
  <ragdolls folder="default"/>
  <animations folder="default"/>
</Character>"#;

const WALKER_RAGDOLL: &str = r#"<Ragdoll limbscale="1" jointscale="1" colliderheightfromfloor="70" impacttolerance="8" mainlimb="Torso" spritesheetorientation="180">
  <collider radius="15" height="50"/>
  <collider radius="15" height="20"/>
  <limb id="0" type="Torso" radius="12" height="40" density="10"/>
  <limb id="1" type="Head" radius="12" density="10"/>
  <limb id="2" type="Waist" radius="10" density="10"/>
  <limb id="3" type="LeftThigh" width="14" height="40" density="10"/>
  <limb id="4" type="LeftLeg" width="12" height="40" density="10"/>
  <limb id="5" type="LeftFoot" width="20" height="8" density="10" pullpos="6,0"/>
  <limb id="6" type="RightThigh" width="14" height="40" density="10"/>
  <limb id="7" type="RightLeg" width="12" height="40" density="10"/>
  <limb id="8" type="RightFoot" width="20" height="8" density="10" pullpos="6,0"/>
  <limb id="9" type="LeftArm" width="15" height="30" density="12"/>
  <limb id="10" type="LeftForearm" width="13" height="28" density="12"/>
  <limb id="11" type="LeftHand" width="13" height="20" density="12"/>
  <limb id="12" type="RightArm" width="15" height="30" density="12"/>
  <limb id="13" type="RightForearm" width="13" height="28" density="12"/>
  <limb id="14" type="RightHand" width="13" height="20" density="12"/>
  <joint limb1="0" limb2="1" limb1anchor="0,35" limb2anchor="0,-12" lowerlimit="-20" upperlimit="45"/>
  <joint limb1="0" limb2="2" limb1anchor="0,-30" limb2anchor="0,0" lowerlimit="-20" upperlimit="20"/>
  <joint limb1="2" limb2="3" limb1anchor="0,-5" limb2anchor="0,20" lowerlimit="-30" upperlimit="90"/>
  <joint limb1="3" limb2="4" limb1anchor="0,-20" limb2anchor="0,20" lowerlimit="-140" upperlimit="-2"/>
  <joint limb1="4" limb2="5" limb1anchor="0,-20" limb2anchor="-4,2" lowerlimit="-40" upperlimit="40"/>
  <joint limb1="2" limb2="6" limb1anchor="0,-5" limb2anchor="0,20" lowerlimit="-30" upperlimit="90"/>
  <joint limb1="6" limb2="7" limb1anchor="0,-20" limb2anchor="0,20" lowerlimit="-140" upperlimit="-2"/>
  <joint limb1="7" limb2="8" limb1anchor="0,-20" limb2anchor="-4,2" lowerlimit="-40" upperlimit="40"/>
  <joint limb1="0" limb2="9" limb1anchor="0,25" limb2anchor="0,13" limitenabled="false"/>
  <joint limb1="9" limb2="10" limb1anchor="0,-13" limb2anchor="0,12" lowerlimit="5" upperlimit="150"/>
  <joint limb1="10" limb2="11" limb1anchor="0,-12" limb2anchor="0,4" lowerlimit="-30" upperlimit="10"/>
  <joint limb1="0" limb2="12" limb1anchor="0,25" limb2anchor="0,13" limitenabled="false"/>
  <joint limb1="12" limb2="13" limb1anchor="0,-13" limb2anchor="0,12" lowerlimit="5" upperlimit="150"/>
  <joint limb1="13" limb2="14" limb1anchor="0,-12" limb2anchor="0,4" lowerlimit="-30" upperlimit="10"/>
</Ragdoll>"#;

const WALKER_WALK: &str = r#"<WalkerWalk animationtype="Walk" movementspeed="1.5" cyclespeed="3"
  stepsize="0.5,0.25" headposition="1.7" torsoposition="1.25" getupforce="1"
  headleanamount="0.05" torsoleanamount="0.05" footmovestrength="6" footangle="5"
  legbendtorque="15" handmoveamount="0.4,0.08" handclampy="-1" stepliftamount="3"
  stepliftoffset="-0.5" stepliftfrequency="2" headangle="0" torsoangle="-5"
  headtorque="60" torsotorque="100" foottorque="70" climbspeed="1.5" climbstepheight="30"
  climbbodymovedistance="0.2" climbbodymoveforce="10" climbhandmoveforce="10" climbfootmoveforce="10"/>"#;

const WALKER_RUN: &str = r#"<WalkerRun animationtype="Run" movementspeed="4" cyclespeed="2"
  stepsize="0.7,0.3" headposition="1.68" torsoposition="1.23" getupforce="0.7"
  headleanamount="0.1" torsoleanamount="0.07" footmovestrength="9" footangle="10"
  legbendtorque="50" handmoveamount="0.15,0" handclampy="-0.1" stepliftamount="5"
  stepliftoffset="-0.5" stepliftfrequency="2" headangle="0" torsoangle="-10"
  headtorque="60" torsotorque="200" foottorque="80"/>"#;

const WALKER_CROUCH: &str = r#"<WalkerCrouch animationtype="Crouch" movementspeed="1.2" cyclespeed="3.5"
  stepsize="0.45,0.25" headposition="1.4" torsoposition="1.0" getupforce="1"
  footmovestrength="8" footangle="5" legbendtorque="15" handclampy="-0.2"
  movedownamountwhenstationary="0.2" headangle="0" torsoangle="-10"
  headtorque="50" torsotorque="170" foottorque="25"/>"#;

const WALKER_SWIM_SLOW: &str = r#"<WalkerSwimSlow animationtype="SwimSlow" movementspeed="1.5" cyclespeed="3.6"
  steertorque="2" legtorque="12" legmoveamount="0.37" legcyclelength="8.2"
  footangle="65" handmoveamount="0.53,0.06" handcyclespeed="4" headangle="20"
  torsoangle="0" headtorque="10" torsotorque="20" foottorque="1"/>"#;

const WALKER_SWIM_FAST: &str = r#"<WalkerSwimFast animationtype="SwimFast" movementspeed="2.5" cyclespeed="3.6"
  steertorque="2" legtorque="12" legmoveamount="1.7" legcyclelength="5.2"
  footangle="65" handmoveamount="0.53,0.06" handcyclespeed="4" headangle="20"
  torsoangle="0" headtorque="10" torsotorque="40" foottorque="5"/>"#;

fn characters() -> CharacterPrefabs {
    let dir = "/Content/Characters/Walker";
    let files: Vec<(String, &str)> = vec![
        (format!("{dir}/Walker.xml"), WALKER),
        (
            format!("{dir}/Ragdolls/WalkerDefaultRagdoll.xml"),
            WALKER_RAGDOLL,
        ),
        (format!("{dir}/Animations/WalkerWalk.xml"), WALKER_WALK),
        (format!("{dir}/Animations/WalkerRun.xml"), WALKER_RUN),
        (format!("{dir}/Animations/WalkerCrouch.xml"), WALKER_CROUCH),
        (
            format!("{dir}/Animations/WalkerSwimSlow.xml"),
            WALKER_SWIM_SLOW,
        ),
        (
            format!("{dir}/Animations/WalkerSwimFast.xml"),
            WALKER_SWIM_FAST,
        ),
    ];
    let fs = MemFs(
        files
            .iter()
            .map(|(p, c)| (p.clone(), (*c).to_owned()))
            .collect(),
    );
    let doc: &'static Document = Box::leak(Box::new(Document::parse(WALKER).expect("character")));
    let list = vec![CharacterFile {
        root: &doc.root,
        priority: 0,
        package: "Test",
        file: files[0].0.trim_start_matches('/').to_owned(),
        path: PathBuf::from(&files[0].0),
        vanilla: true,
    }];
    let prefabs = CharacterPrefabs::build(&list, &fs);
    assert!(prefabs.errors.is_empty(), "{:?}", prefabs.errors);
    prefabs
}

const ITEMS: &str = r#"<Items>
  <Item identifier="idcard" tags="smallitem,identitycard"><Sprite texture="c.png" sourcerect="0,0,8,8"/>
    <IdCard slots="Card,Any"/></Item>
  <Item identifier="cap" tags="smallitem"><Sprite texture="h.png" sourcerect="0,0,8,8"/>
    <Wearable slots="Head,Any">
      <SkillModifier skillidentifier="mechanical" skillvalue="10"/>
      <StatValue stattype="MechanicalSkillBonus" value="2"/>
    </Wearable></Item>
  <Item identifier="suit"><Sprite texture="s.png" sourcerect="0,0,8,8"/>
    <Wearable slots="InnerClothes,Any"/></Item>
  <Item identifier="badge" tags="smallitem"><Sprite texture="b.png" sourcerect="0,0,8,8"/>
    <Wearable slots="Any"><SkillModifier skillidentifier="mechanical" skillvalue="50"/></Wearable></Item>
  <Item identifier="welder" tags="smallitem"><Sprite texture="w.png" sourcerect="0,0,16,8"/>
    <Holdable slots="RightHand,LeftHand,Any"/>
    <ItemContainer capacity="1"><Containable items="tank"/></ItemContainer></Item>
  <Item identifier="tank" tags="smallitem"><Sprite texture="t.png" sourcerect="0,0,8,8"/>
    <Pickable slots="Any"/></Item>
  <Item identifier="lock"><Sprite texture="l.png" sourcerect="0,0,40,40"/>
    <ItemComponent canbeselected="true"><RequiredItem items="id_mechanic" type="Picked"/></ItemComponent></Item>
  <Item identifier="anylock"><Sprite texture="l.png" sourcerect="0,0,40,40"/>
    <ItemComponent canbeselected="true"><RequiredItem items="idcard" type="Picked"/></ItemComponent></Item>
</Items>"#;

const JOBS: &str = r#"<Jobs>
  <Job identifier="mechanic" initialcount="1" vitalitymodifier="10">
    <Skills>
      <Skill identifier="mechanical" level="40,50" primary="true" pricemultiplier="20"/>
      <Skill identifier="electrical" level="25,35"/>
    </Skills>
    <ItemSet>
      <Item identifier="idcard" equip="true"/>
      <Item identifier="cap" equip="true"/>
      <Item identifier="suit" equip="true"/>
      <Item identifier="badge"/>
      <Item identifier="welder"><Item identifier="tank"/></Item>
      <Item identifier="badge" gamemode="PvP"/>
      <Item identifier="missing"/>
    </ItemSet>
  </Job>
</Jobs>"#;

fn map_prefabs() -> MapPrefabs {
    let none = |_: &str| -> Option<PathBuf> { None };
    let doc: &'static Document = Box::leak(Box::new(Document::parse(ITEMS).expect("items")));
    let walls: &'static Document = Box::leak(Box::new(
        Document::parse(
            r#"<prefabs><wall identifier="wall" body="true" width="16" height="16"><Sprite texture="w.png" sourcerect="0,0,16,16"/></wall></prefabs>"#,
        )
        .expect("walls"),
    ));
    let prefabs = MapPrefabs::build(&[
        PrefabFile {
            root: &doc.root,
            priority: 0,
            package: "Test",
            folder: String::new(),
            resolve: &none,
            kind: PrefabKind::Item,
        },
        PrefabFile {
            root: &walls.root,
            priority: 0,
            package: "Test",
            folder: String::new(),
            resolve: &none,
            kind: PrefabKind::Structure,
        },
    ]);
    assert!(prefabs.errors.is_empty(), "{:?}", prefabs.errors);
    prefabs
}

const SUB: &str = r#"<Submarine name="Room" gameversion="1.15.40.0">
  <Hull ID="1" rect="-1000,200,2000,400"/>
  <Structure ID="2" name="" identifier="wall" rect="-1016,-200,2032,32"/>
  <WayPoint ID="5" x="52" y="-77" spawn="Human" job="mechanic" idcardtags="ID_Mechanic" idcarddesc="Desc"/>
  <WayPoint ID="6" x="-300" y="-77" spawn="Human"/>
  <WayPoint ID="7" x="0" y="-77" spawn="Path"/>
</Submarine>"#;

fn content() -> RoundContent {
    let jobs = Document::parse(JOBS).expect("jobs");
    let settings = Document::parse(
        r#"<SkillSettings SingleRoundSkillGainMultiplier="5" SkillIncreasePerRepair="40"/>"#,
    )
    .expect("settings");
    let crew = CrewContent::build(
        &[JobsFile {
            root: &jobs.root,
            package: 0,
        }],
        &[(&settings.root, 0)],
        &[],
    );
    assert!(crew.errors.is_empty(), "{:?}", crew.errors);
    RoundContent {
        prefabs: Arc::new(map_prefabs()),
        characters: Arc::new(characters()),
        crew: Arc::new(crew),
        outposts: Arc::default(),
        map: Arc::new(MapContent::build(&MapContentFiles::default())),
        item_sets: Arc::default(),
        presets: Arc::default(),
        texts: Arc::new(RoundTexts {
            english: TextStore::build(&[], "English"),
            current: TextStore::build(&[], "English"),
        }),
        content_packages: Vec::new(),
        level_objects: None,
    }
}

fn record(name: &str, crew_list_index: i32, items_given: bool) -> saved::CharacterInfo {
    saved::CharacterInfo {
        name: name.to_owned(),
        original_name: name.to_owned(),
        species_name: "Walker".to_owned(),
        salary: 100,
        start_items_given: items_given,
        head: Some(saved::Head {
            tags: vec!["head1".to_owned(), "male".to_owned()],
            hair_index: -1,
            beard_index: -1,
            moustache_index: -1,
            face_attachment_index: -1,
            ..saved::Head::default()
        }),
        job: Some(saved::Job {
            identifier: "mechanic".to_owned(),
            skills: vec![saved::Skill {
                identifier: "mechanical".to_owned(),
                level: 42.5,
                ..saved::Skill::default()
            }],
            ..saved::Job::default()
        }),
        crew_list_index,
        last_controlled: crew_list_index == 1,
        ..saved::CharacterInfo::default()
    }
}

fn map() -> CampaignMap {
    CampaignMap {
        seed: "fixture".to_owned(),
        width: 100,
        height: 100,
        locations: vec![Location::new("outpost", [0.0, 0.0])],
        connections: Vec::new(),
        start_location: Some(0),
        end_locations: Vec::new(),
        current_location: Some(0),
        selected_location: None,
        selected_connection: None,
        current_location_connection: None,
        world_step_count: 0,
        discovered: vec![0],
        visited: vec![0],
        visited_remotely: Vec::new(),
        furthest_discovered: Some(0),
        order_tracking_unknown: false,
        radiation: None,
        loaded_version: None,
        discovered_source: None,
        visited_source: None,
        source: None,
    }
}

/// A loaded-like session: a sub entry, a crew of two saved records.
fn session() -> GameSession {
    let mut s = saved::Session::new();
    s.submarine = "Room".to_owned();
    s.campaign = Some(saved::Campaign {
        crew: saved::Crew {
            characters: vec![record("Ann", 0, false), record("Bo", 1, true)],
            ..saved::Crew::default()
        },
        ..saved::Campaign::default()
    });
    GameSession {
        load_path: PathBuf::from("fixture.save"),
        save_path: PathBuf::from("fixture.save"),
        archive: SaveArchive {
            session: s,
            subs: vec![SubEntry {
                name: "Room".to_owned(),
                entry_name: "Room.sub".to_owned(),
                data: abyssal_formats::save::write::gzip(SUB.as_bytes()),
            }],
            other: Vec::new(),
        },
        map: map(),
        synced: MtRandom::from_u32(11),
        unsynced: MtRandom::from_u32(29),
        first_round: false,
        saved_on_start: true,
        pending_crew: Vec::new(),
        info_ids: Default::default(),
        trade: Default::default(),
    }
}

/// A crew member's id, name, job and skills.
type CrewDigest = (u16, String, Option<String>, Vec<(String, u32)>);

/// What must not depend on thread timing.
#[derive(Debug, PartialEq)]
struct Digest {
    ids: Vec<Vec<u16>>,
    positions: Vec<[f32; 2]>,
    crew: Vec<CrewDigest>,
    controlled: Option<u16>,
    snapshot: abyssal_sim::SimSnapshot,
}

fn digest(mut round: BuiltRound) -> Digest {
    let crew = round
        .info
        .crew
        .iter()
        .map(|&id| {
            let info = round.sim.character_info(id).unwrap();
            (
                id.0,
                info.name.clone(),
                info.job.as_ref().map(|j| j.identifier().to_owned()),
                info.job
                    .as_ref()
                    .map(|j| {
                        j.skills
                            .iter()
                            .map(|s| (s.identifier.clone(), s.level.to_bits()))
                            .collect()
                    })
                    .unwrap_or_default(),
            )
        })
        .collect();
    for _ in 0..60 {
        round.sim.tick();
    }
    Digest {
        ids: round
            .records
            .submarines
            .iter()
            .map(|s| s.entities.iter().map(|e| e.id.0).collect())
            .collect(),
        positions: round
            .records
            .submarines
            .iter()
            .map(|s| s.position)
            .collect(),
        crew,
        controlled: round.info.controlled.map(|c| c.0),
        snapshot: round.sim.snapshot(),
    }
}

/// Hands the fixture session to the flow and starts its round with the
/// real procedure.
struct FixtureBuilder(Arc<RoundContent>);

impl RoundBuilder for FixtureBuilder {
    type NewCampaign = NewCampaignSetup;
    type Test = TestSetup;
    type Session = GameSession;
    type Round = BuiltRound;

    fn new_campaign(
        &self,
        _: NewCampaignSetup,
        _: u32,
        _: &JobContext,
    ) -> Result<GameSession, BuildError> {
        Err(BuildError::Data("not in this test".into()))
    }

    fn load_save(
        &self,
        _: &Path,
        _: &Path,
        _: u32,
        _: &JobContext,
    ) -> Result<GameSession, BuildError> {
        Ok(session())
    }

    fn start_round(&self, s: GameSession, cx: &JobContext) -> Result<BuiltRound, BuildError> {
        start_campaign_round(&self.0, s, cx)
    }

    fn start_test(&self, _: TestSetup, _: &JobContext) -> Result<BuiltRound, BuildError> {
        Err(BuildError::Data("not in this test".into()))
    }

    fn paths(&self, _: &BuiltRound) -> Option<(PathBuf, PathBuf)> {
        None
    }

    fn capture_save(&self, _: &mut BuiltRound) -> Result<Option<SaveRequest>, BuildError> {
        Ok(None)
    }
}

fn on_thread(content: &Arc<RoundContent>, seed: u64) -> BuiltRound {
    let mut flow = RoundFlow::new(
        Arc::new(FixtureBuilder(Arc::clone(content))),
        JobMode::Thread,
    );
    // Delays between the stages, different per run.
    let state = std::sync::Mutex::new(seed);
    flow.set_stage_hook(Some(Arc::new(move |_| {
        let mut s = state.lock().unwrap();
        *s = s.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        std::thread::sleep(Duration::from_micros((*s >> 33) % 3000));
    })));
    flow.command(FlowCommand::LoadSave {
        load: "fixture.save".into(),
        save: "fixture.save".into(),
    })
    .unwrap();
    let started = Instant::now();
    while !matches!(flow.state(), FlowState::LoadingRound { ready: true, .. }) {
        assert!(
            flow.state() != FlowState::MainMenu,
            "{:?}",
            flow.take_events()
        );
        assert!(started.elapsed() < Duration::from_secs(60));
        flow.poll();
        std::thread::sleep(Duration::from_millis(1));
    }
    flow.command(FlowCommand::RoundShown).unwrap();
    flow.take_round().unwrap()
}

#[test]
fn a_round_build_does_not_depend_on_thread_timing() {
    let content = Arc::new(content());
    let inline = start_campaign_round(&content, session(), &JobContext::detached()).unwrap();
    assert_eq!(inline.info.crew.len(), 2, "{:?}", inline.info);
    assert_eq!(
        inline.info.controlled,
        Some(inline.info.crew[1]),
        "the last controlled member"
    );
    // Saved records keep their skill levels; the record without start items
    // got its job items.
    let bo = inline.sim.character_info(inline.info.crew[1]).unwrap();
    assert_eq!(bo.job.as_ref().unwrap().skills[0].level, 42.5);
    let ann = inline.info.crew[0];
    assert!(inline.sim.character_info(ann).unwrap().start_items_given);
    let reference = digest(inline);
    for seed in [1, 2] {
        assert_eq!(digest(on_thread(&content, seed)), reference, "run {seed}");
    }
}
