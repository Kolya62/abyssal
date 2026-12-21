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

use abyssal_world::flow::{
    BuildError, FlowCommand, FlowState, JobContext, JobMode, RoundBuilder, RoundFlow, SaveRequest,
};
use abyssal_world::round::{BuiltRound, RoundContent, TestSetup, start_campaign_round};
use abyssal_world::session::{GameSession, NewCampaignSetup};

mod common;
use common::*;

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
    type EndKind = abyssal_world::campaign::TransitionKind;
    type Summary = abyssal_world::campaign::RoundSummary;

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

    fn end_round(
        &self,
        _: &mut BuiltRound,
        _: abyssal_world::campaign::TransitionKind,
        _: bool,
    ) -> Option<abyssal_world::flow::RoundEndOutcome<abyssal_world::campaign::RoundSummary>> {
        None
    }

    fn take_session(&self, round: &mut BuiltRound) -> Option<GameSession> {
        round.session.take()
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

/// A walker as the human species (new campaign crews are human) with
/// several heads, attachments and colour lists.
const WALKER_LOOKS: &str = r##"<Character SpeciesName="Human" humanoid="true" caninteract="true" specifierTags="true"
    haircolors="(#102030,1);(#405060,1)" facialhaircolors="(#706050,1)" skincolors="(#c08070,1);(#604030,1)">
  <health vitality="100"/>
  <inventory slots="Card, Head, InnerClothes, RightHand, LeftHand, Any, Any, Any, Any, Any" accessiblewhenalive="true"/>
  <Heads>
    <Head tags="head1,male" sheetindex="0,0"/>
    <Head tags="head2,male" sheetindex="1,0"/>
    <Head tags="head1,female" sheetindex="0,1"/>
  </Heads>
  <Vars><Var var="GENDER" tags="female,male"/></Vars>
  <HeadAttachments>
    <Wearable type="Hair" tags="male"><sprite texture="h.png" sheetindex="0,0"/></Wearable>
    <Wearable type="Hair" tags="female"><sprite texture="h.png" sheetindex="1,0"/></Wearable>
    <Wearable type="Hair" tags="female"><sprite texture="h.png" sheetindex="2,0"/></Wearable>
    <Wearable type="FaceAttachment"><sprite texture="f.png" sheetindex="0,0"/></Wearable>
  </HeadAttachments>
  <ragdolls folder="default"/>
  <animations folder="default"/>
</Character>"##;

/// `campaign-setup.md` §6.4, §7.2: the head, name and job variant chosen in
/// the New Game panel are those of the spawned crew of the first round
/// (through the on-load records), not rolled at round start.
#[test]
fn the_new_game_appearance_reaches_the_spawned_crew() {
    use abyssal_content::characters::appearance::HeadChoice;
    use abyssal_world::session::NewMember;
    let content = content_with(characters_with("Human", WALKER_LOOKS));
    let female = HeadChoice {
        preset: 2,
        hair: Some(2),
        beard: None,
        moustache: None,
        face_attachment: Some(3),
        hair_color: [0x40, 0x50, 0x60, 255],
        facial_hair_color: [0x70, 0x60, 0x50, 255],
        skin_color: [0x60, 0x40, 0x30, 255],
    };
    let male = HeadChoice {
        preset: 1,
        hair: None,
        face_attachment: None,
        skin_color: [0xc0, 0x80, 0x70, 255],
        ..female
    };
    let mut s = session();
    if let Some(c) = s.campaign_mut() {
        c.crew.characters.clear();
    }
    s.first_round = true;
    s.saved_on_start = false;
    // The on-load save is written: into a temporary folder.
    let dir = std::env::temp_dir().join(format!("abyssal-new-crew-{}", std::process::id()));
    s.save_path = dir.join("fixture.save");
    s.load_path = s.save_path.clone();
    s.pending_crew = vec![
        NewMember {
            job: "mechanic".into(),
            name: "Ann Doe".into(),
            variant: Some(1),
            head: Some(female),
        },
        NewMember {
            job: "mechanic".into(),
            name: "Bob Roe".into(),
            variant: Some(0),
            head: Some(male),
        },
    ];
    let round = start_campaign_round(&content, s, &JobContext::detached()).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(round.info.crew.len(), 2, "{:?}", round.info);
    let infos: Vec<_> = round
        .info
        .crew
        .iter()
        .map(|&id| round.sim.character_info(id).unwrap().clone())
        .collect();
    let by_name = |n: &str| infos.iter().find(|i| i.name == n).expect(n);
    let ann = by_name("Ann Doe");
    assert_eq!(ann.head.as_ref().unwrap().choice, female);
    assert!(ann.head.as_ref().unwrap().is_female());
    // Records do not save the variant; the first round keeps the panel's.
    assert_eq!(ann.job.as_ref().unwrap().variant, 1);
    let bob = by_name("Bob Roe");
    assert_eq!(bob.head.as_ref().unwrap().choice, male);
    // The on-load records carry the choice (tags, list indices, colours).
    let records = &round
        .session
        .as_ref()
        .unwrap()
        .campaign()
        .unwrap()
        .crew
        .characters;
    let rec = records.iter().find(|r| r.name == "Ann Doe").unwrap();
    let head = rec.head.as_ref().unwrap();
    assert_eq!(head.tags, ["head1", "female"]);
    assert_eq!((head.hair_index, head.face_attachment_index), (2, 1));
    assert_eq!(head.skin_color, [0x60, 0x40, 0x30, 255]);
}
