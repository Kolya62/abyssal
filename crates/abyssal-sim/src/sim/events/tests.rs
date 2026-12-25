// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Runner and action tests with hand-written event XML
//! (`event-actions.md` §15 items 2, 3, 8–10; `events.md` §19 item 9).

use std::sync::Arc;

use abyssal_content::events::{EventContent, EventSource};
use abyssal_content::prefabs::MapPrefabs;
use abyssal_xml::Document;

use super::*;
use crate::sim::{SimOptions, Simulation};

fn content(events: &str) -> Arc<EventContent> {
    let xml = format!("<RandomEvents><EventPrefabs>{events}</EventPrefabs></RandomEvents>");
    let doc = Document::parse(&xml).expect("fixture");
    let c = EventContent::build(
        &[EventSource {
            root: &doc.root,
            priority: 0,
            package: "Test",
            path: "events.xml",
            core: true,
        }],
        &[],
    );
    assert!(
        c.errors.iter().all(|(_, e)| !e.contains("could not find")),
        "{:?}",
        c.errors
    );
    Arc::new(c)
}

fn sim(events: &str) -> Simulation {
    let mut sim = Simulation::new(
        &crate::World::new(),
        &MapPrefabs::default(),
        SimOptions::default(),
    );
    let texts: TextLookup = Arc::new(|tag: &str| (tag == "hello").then(|| "Hello!".to_owned()));
    sim.set_event_content(content(events), Some(texts), EventSpawnContent::default());
    sim
}

fn index(sim: &Simulation, event: &str) -> i32 {
    sim.event_snapshot()
        .active
        .iter()
        .find(|(id, ..)| id == event)
        .map_or(-2, |(_, i, _)| *i)
}

fn finished(sim: &Simulation, event: &str) -> bool {
    sim.event_snapshot()
        .active
        .iter()
        .any(|(id, _, f)| id == event && *f)
}

#[test]
fn top_level_actions_advance_one_per_frame() {
    // E3: five labels, then a wait; the wait is current after five frames.
    let mut s = sim(r#"<ScriptedEvent identifier="e">
        <Label name="a"/><Label name="b"/><Label name="c"/><Label name="d"/><Label name="e"/>
        <WaitAction time="1"/></ScriptedEvent>"#);
    s.start_event("e").unwrap();
    for _ in 0..5 {
        s.tick();
    }
    assert_eq!(index(&s, "e"), 5);
    // The wait is updated from the next frame, in f32 steps of 1/60 s,
    // and found finished one frame after it reached 0.
    let mut t = 1.0f32;
    let mut updates = 0;
    while t > 0.0 {
        t = (t - crate::sim::STEP as f32).max(0.0);
        updates += 1;
    }
    for _ in 0..updates {
        s.tick();
    }
    assert!(!finished(&s, "e"));
    s.tick();
    assert!(finished(&s, "e"));
}

#[test]
fn groups_advance_in_the_same_frame() {
    // A failure group of three zero-time waits and a one-shot: the group
    // moves past finished sub-actions during Finished? (§4 table).
    let mut s = sim(r#"<ScriptedEvent identifier="e">
        <CheckDataAction identifier="x" condition="true">
          <Failure><WaitAction/><WaitAction/><WaitAction/><SetDataAction identifier="y" value="1"/></Failure>
        </CheckDataAction>
        <SetDataAction identifier="z" value="1"/></ScriptedEvent>"#);
    s.set_event_campaign(true);
    s.start_event("e").unwrap();
    // Frame 1: evaluate (failure) and update the first wait. The cursor
    // moves at most one step per frame (§2.3): frames 2 and 3 update the
    // other waits, frame 4 runs SetData.
    for _ in 0..3 {
        s.tick();
    }
    assert_eq!(s.event_metadata("y"), None);
    s.tick();
    assert_eq!(s.event_metadata("y"), Some(MetaValue::Float(1.0)));
    // Frame 5: the group finishes; the check is done, index advances.
    s.tick();
    assert_eq!(index(&s, "e"), 1);
    s.tick();
    assert_eq!(s.event_metadata("z"), Some(MetaValue::Float(1.0)));
}

#[test]
fn goto_max_times_and_missing_label() {
    let mut s = sim(r#"<ScriptedEvent identifier="e">
        <Label name="top"/><SetDataAction identifier="n" value="1" operation="Add"/>
        <GoTo name="top" maxtimes="2"/></ScriptedEvent>
        <ScriptedEvent identifier="lost"><GoTo name="nowhere"/><WaitAction time="10"/></ScriptedEvent>"#);
    s.set_event_campaign(true);
    s.start_event("e").unwrap();
    s.start_event("lost").unwrap();
    for _ in 0..30 {
        s.tick();
    }
    assert_eq!(s.event_metadata("n"), Some(MetaValue::Float(3.0)));
    assert!(finished(&s, "e"));
    assert!(finished(&s, "lost"), "label not found finishes the event");
}

#[test]
fn data_checks_and_writes() {
    let mut s = sim(r#"<ScriptedEvent identifier="e">
        <SetDataAction identifier="b" value="TRUE"/>
        <SetDataAction identifier="f" value="2"/>
        <SetDataAction identifier="f" value="3" operation="Multiply"/>
        <SetDataAction identifier="s" value="easy"/>
        <SetDataAction identifier="s" value="1" operation="Add"/>
        <CheckDataAction identifier="f" condition="gte 6"><Failure><SetDataAction identifier="bad" value="1"/></Failure></CheckDataAction>
        <CheckDataAction identifier="b" condition="eq true"><Failure><SetDataAction identifier="bad" value="2"/></Failure></CheckDataAction>
        <CheckDataAction identifier="s" condition="EASY"><Failure><SetDataAction identifier="bad" value="3"/></Failure></CheckDataAction>
        <CheckDataAction identifier="missing" condition="lt 1"><Failure><SetDataAction identifier="bad" value="4"/></Failure></CheckDataAction>
        <CheckDataAction identifier="missing" condition="eq false"><Failure><SetDataAction identifier="bad" value="5"/></Failure></CheckDataAction>
        </ScriptedEvent>"#);
    s.set_event_campaign(true);
    s.start_event("e").unwrap();
    for _ in 0..40 {
        s.tick();
    }
    assert_eq!(s.event_metadata("b"), Some(MetaValue::Bool(true)));
    assert_eq!(s.event_metadata("f"), Some(MetaValue::Float(6.0)));
    // Adding to a string changes nothing.
    assert_eq!(
        s.event_metadata("s"),
        Some(MetaValue::Str("easy".to_owned()))
    );
    assert_eq!(s.event_metadata("bad"), None);
    assert!(finished(&s, "e"));
}

#[test]
fn trigger_and_cancel_events() {
    let mut s = sim(r#"<ScriptedEvent identifier="a">
        <TriggerEventAction identifier="b"/><TriggerEventAction identifier="c"/>
        <WaitAction time="100"/></ScriptedEvent>
        <ScriptedEvent identifier="b"><WaitAction time="100"/></ScriptedEvent>
        <ScriptedEvent identifier="c" tags="x"><CancelEventAction identifier="a"/><CancelEventAction/></ScriptedEvent>"#);
    s.start_event("a").unwrap();
    // a: tick 1 queues b, b moves to active at the end of the same tick.
    s.tick();
    assert_eq!(index(&s, "b"), 0);
    assert_eq!(index(&s, "c"), -2);
    s.tick();
    s.tick();
    assert_eq!(index(&s, "c"), 0);
    s.tick();
    assert!(finished(&s, "a"), "cancelled by c");
    s.tick();
    s.tick();
    assert!(finished(&s, "c"), "cancelled itself");
    assert!(!finished(&s, "b"));
}

#[test]
fn objectives_and_message_boxes() {
    let mut s = sim(r#"<ScriptedEvent identifier="e">
        <EventObjectiveAction type="add" identifier="p"/>
        <EventObjectiveAction type="add" identifier="q"/>
        <EventObjectiveAction type="add" identifier="c1" parentobjectiveid="p"/>
        <TutorialSegmentAction type="AddIfNotFound" id="q"/>
        <MessageBoxAction text="hello" tag="m" closeonselecttag="x" closeoninput="Use" objectivetag="o" identifier="mb"/>
        <EventObjectiveAction type="completeandremove" identifier="p"/>
        <CheckObjectiveAction identifier="p" type="Completed"><Failure><GoTo name="never"/></Failure></CheckObjectiveAction>
        <MessageBoxAction type="close" tag="m"/>
        </ScriptedEvent>"#);
    s.start_event("e").unwrap();
    let mut ui = Vec::new();
    for _ in 0..20 {
        s.tick();
        ui.extend(s.take_event_ui());
    }
    let objectives = s.event_snapshot().objectives;
    let ids: Vec<_> = objectives.iter().map(|o| o.id.as_str()).collect();
    // The child goes right after its parent; p fades out for 1.5 s.
    assert_eq!(ids, ["p", "c1", "q", "mb"]);
    assert!(objectives[0].completed && objectives[0].removing);
    assert!(finished(&s, "e"));
    let boxes: Vec<_> = ui
        .iter()
        .filter_map(|u| match u {
            EventUi::MessageBox { text, close_on, .. } => Some((text.clone(), close_on.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(boxes, [("Hello!".to_owned(), Some((1, "Use".to_owned())))]);
    assert!(ui.contains(&EventUi::CloseMessageBoxes {
        tag: "m".to_owned()
    }));
    for _ in 0..90 {
        s.tick();
    }
    let ids: Vec<_> = s
        .event_snapshot()
        .objectives
        .iter()
        .map(|o| o.id.clone())
        .collect();
    assert_eq!(ids, ["c1", "q", "mb"]);
}

/// The obsolete `Trigger` segment goes to the client as an info box with
/// its video fields (`video-playback.md` §9); no objective row yet.
#[test]
fn trigger_segment_sends_the_info_box() {
    let mut s = sim(r#"<ScriptedEvent identifier="e">
        <EventObjectiveAction type="trigger" identifier="seg" texttag="body" objectivetag="obj"
            autoplayvideo="true" videofile="Content/Tutorials/v.webm" width="500" height="90"/>
        </ScriptedEvent>"#);
    s.start_event("e").unwrap();
    let mut ui = Vec::new();
    for _ in 0..5 {
        s.tick();
        ui.extend(s.take_event_ui());
    }
    assert!(ui.contains(&EventUi::InfoBox {
        id: "seg".to_owned(),
        text_tag: "body".to_owned(),
        objective_tag: "obj".to_owned(),
        video_file: "Content/Tutorials/v.webm".to_owned(),
        autoplay: true,
        size: [500, 90],
    }));
    assert!(s.event_snapshot().objectives.is_empty());
}

#[test]
fn conversation_without_speaker() {
    let mut s = sim(r#"<ScriptedEvent identifier="e">
        <ConversationAction text="hello">
          <Option text="a"><SetDataAction identifier="a" value="1"/></Option>
          <Option text="b" endconversation="true"><SetDataAction identifier="b" value="1"/></Option>
        </ConversationAction>
        <WaitAction time="100"/></ScriptedEvent>"#);
    s.set_event_campaign(true);
    s.start_event("e").unwrap();
    s.tick();
    let ui = s.take_event_ui();
    let Some(EventUi::Conversation {
        id, text, ending, ..
    }) = ui.first().cloned()
    else {
        panic!("{ui:?}")
    };
    assert_eq!(text, "Hello!");
    // Option 0 ends (no sub-conversation, but no GoTo either? it has an
    // action, so not ending); option 1 ends; −1: the close button.
    assert_eq!(ending, [1, -1]);
    assert!(s.event_snapshot().conversation_open);
    // Nothing happens while waiting for the player.
    for _ in 0..10 {
        s.tick();
    }
    assert_eq!(index(&s, "e"), 0);
    s.event_conversation_response(id, 1);
    s.tick();
    s.tick();
    assert_eq!(s.event_metadata("b"), Some(MetaValue::Float(1.0)));
    assert_eq!(s.event_metadata("a"), None);
    assert!(
        !s.event_snapshot().conversation_open,
        "ending option closes"
    );
    s.tick();
    s.tick();
    assert_eq!(index(&s, "e"), 1);
}

#[test]
fn conversation_closed_elsewhere_reopens() {
    let mut s =
        sim(r#"<ScriptedEvent identifier="e"><ConversationAction text="x"/></ScriptedEvent>"#);
    s.start_event("e").unwrap();
    s.tick();
    assert_eq!(s.take_event_ui().len(), 1);
    s.event_conversation_closed();
    s.tick();
    s.tick();
    let again = s.take_event_ui();
    assert!(
        again
            .iter()
            .any(|u| matches!(u, EventUi::Conversation { .. })),
        "{again:?}"
    );
}

#[test]
fn rng_and_unsupported_actions() {
    let mut s = sim(r#"<ScriptedEvent identifier="e">
        <RNGAction chance="0.999999"><Success><SetDataAction identifier="r" value="1"/></Success></RNGAction>
        <PersistentTagCharacterAction/>
        <CheckLocationAction><Failure><SetDataAction identifier="u" value="1"/></Failure></CheckLocationAction>
        <TutorialCompleteAction/></ScriptedEvent>"#);
    s.set_event_campaign(true);
    s.start_event("e").unwrap();
    let mut ui = Vec::new();
    for _ in 0..20 {
        s.tick();
        ui.extend(s.take_event_ui());
    }
    assert_eq!(s.event_metadata("r"), Some(MetaValue::Float(1.0)));
    assert_eq!(s.event_metadata("u"), Some(MetaValue::Float(1.0)));
    assert!(ui.contains(&EventUi::TutorialComplete));
    assert!(s.event_snapshot().tutorial_completed);
    assert!(finished(&s, "e"));
}

#[test]
fn round_end_action_runs_once_with_its_budget() {
    let mut s = sim(r#"<ScriptedEvent identifier="e"><WaitAction time="100"/>
        <OnRoundEndAction><SetDataAction identifier="k" value="1" operation="Add"/><WaitAction time="5"/>
          <SetDataAction identifier="k" value="1" operation="Add"/></OnRoundEndAction></ScriptedEvent>"#);
    s.set_event_campaign(true);
    s.start_event("e").unwrap();
    s.tick();
    s.run_round_end_actions();
    // dt 1.0: the 5 s wait passes within the 100 steps.
    assert_eq!(s.event_metadata("k"), Some(MetaValue::Float(2.0)));
}

#[test]
fn unknown_event_is_an_error() {
    let mut s = sim(r#"<ScriptedEvent identifier="e"><WaitAction/></ScriptedEvent>"#);
    assert_eq!(
        s.start_event("nope"),
        Err(EventError::NotFound("nope".to_owned()))
    );
}

/// The campaign requests of the simulation so far.
fn requests(s: &mut Simulation) -> Vec<CampaignRequest> {
    s.take_campaign_events()
        .into_iter()
        .filter_map(|e| match e {
            crate::sim::campaign::CampaignEvent::Request(r) => Some(r),
            _ => None,
        })
        .collect()
}

#[test]
fn campaign_actions_leave_as_requests() {
    let xml = r#"<ScriptedEvent identifier="e">
        <ReputationAction targettype="faction" identifier="guild" increase="-2"/>
        <MoneyAction amount="-50" targettag="x"/>
        <UnlockPathAction/>
        <MissionAction missiontag="cargo" expireafter="3"/>
        <WaitAction time="100"/></ScriptedEvent>"#;
    let mut s = sim(xml);
    s.set_event_campaign(true);
    s.start_event("e").unwrap();
    let mut got = Vec::new();
    // An action asks when it is updated; the next one is updated two frames
    // later, after the campaign has answered.
    let mut frames = Vec::new();
    for i in 0..12 {
        s.tick();
        let new = requests(&mut s);
        frames.extend(new.iter().map(|_| i));
        got.extend(new);
    }
    assert_eq!(frames, [0, 2, 4, 6]);
    assert_eq!(
        got[0],
        CampaignRequest::Reputation {
            target: abyssal_content::events::actions::ReputationTarget::Faction,
            faction: "guild".into(),
            increase: -2.0,
            range: [f32::MIN, f32::MAX],
            event: "e".into(),
        }
    );
    assert_eq!(
        got[1],
        CampaignRequest::Money {
            amount: -50,
            payee: Payee::Bank
        }
    );
    assert_eq!(got[2], CampaignRequest::UnlockPath);
    let CampaignRequest::Mission(m) = &got[3] else {
        panic!("{:?}", got[3]);
    };
    assert_eq!((m.def.tag.as_str(), m.def.expire_after), ("cargo", 3));
    // Outside a campaign the actions only finish.
    let mut s = sim(xml);
    s.start_event("e").unwrap();
    for _ in 0..12 {
        s.tick();
    }
    assert!(requests(&mut s).is_empty());
    assert_eq!(index(&s, "e"), 4);
}

#[test]
fn mission_generators_follow_the_event_and_the_top_level_action() {
    use abyssal_core::random::{MtRandom, string_to_int};
    let mut s = sim(r#"<ScriptedEvent identifier="Evt">
        <Label name="top"/>
        <CheckDataAction identifier="x" condition="eq 0">
          <Success><MissionAction missiontag="a"/><MissionAction missiontag="b"/></Success></CheckDataAction>
        <MissionAction missiontag="c"/>
        <GoTo name="top" maxtimes="1"/>
        <WaitAction time="100"/></ScriptedEvent>"#);
    s.set_event_campaign(true);
    s.world_mut().resource_mut::<EventManager>().round_seed = -77;
    s.start_event("Evt").unwrap();
    let expected = |built: i32| {
        let seed = (-77i32)
            .wrapping_add(string_to_int("Evt"))
            .wrapping_add(built);
        MtRandom::new(seed).unwrap().next_int()
    };
    let mut firsts = Vec::new();
    for _ in 0..40 {
        s.tick();
        for r in requests(&mut s) {
            let CampaignRequest::Mission(mut m) = r else {
                panic!("{r:?}");
            };
            firsts.push((m.def.tag.clone(), m.generator.next_int()));
            s.return_mission_generator(m.action, m.generator);
        }
    }
    // Nested actions share the seed of the action that holds them.
    assert_eq!(firsts[0], ("a".to_owned(), expected(1)));
    assert_eq!(firsts[1], ("b".to_owned(), expected(1)));
    assert_eq!(firsts[2], ("c".to_owned(), expected(2)));
    // The jump runs them again: their generators go on.
    let mut g = MtRandom::new((-77i32).wrapping_add(string_to_int("Evt")).wrapping_add(1)).unwrap();
    g.next_int();
    assert_eq!(firsts.len(), 6);
    assert_eq!(firsts[3], ("a".to_owned(), g.next_int()));
}

/// The DLC's questions wait for the campaign, its deeds go there.
#[test]
fn questions_of_the_dlc_wait_for_their_answer() {
    let mut s = sim(r#"<ScriptedEvent identifier="e">
        <Label name="top"/>
        <CheckResourceAction resource="food" condition="gt 5" targetlocation="endlocation">
          <Success><ModifyResourceAction resource="wealth" operation="add" value="2"/></Success>
          <Failure><UnlockTechnologyAction technologyidentifier="farm"/></Failure>
        </CheckResourceAction>
        <GoTo name="top" maxtimes="1"/></ScriptedEvent>"#);
    s.set_event_campaign(true);
    s.start_event("e").unwrap();
    let mut answers = [true, false].into_iter();
    let mut deeds = Vec::new();
    for _ in 0..60 {
        s.tick();
        for r in requests(&mut s) {
            match r {
                CampaignRequest::Question { action, .. } => {
                    // Asked once, however long the answer takes.
                    for _ in 0..3 {
                        s.tick();
                        assert!(requests(&mut s).is_empty());
                    }
                    let answer = answers.next().expect("asked twice");
                    s.answer_event_question(action, answer);
                }
                CampaignRequest::HomeHarbor { deed, .. } => deeds.push(*deed),
                other => panic!("{other:?}"),
            }
        }
    }
    assert!(answers.next().is_none());
    use abyssal_content::home_harbor::events::Deed;
    assert!(matches!(&deeds[0], Deed::Resource(d) if d.resource == "wealth" && d.value == 2.0));
    assert_eq!(deeds[1..], [Deed::Technology("farm".into())]);
}

/// Somebody of the player's outpost says what the campaign tells them; the
/// event goes on when the box is closed.
#[test]
fn services_of_the_outpost_talk() {
    use abyssal_content::home_harbor::events::Service;
    let mut s = sim(r#"<ScriptedEvent identifier="e">
        <CollectOutpostMoneyAction speakertag="nobody"/>
        <CleanupSubmarineItemsAction itemidentifiers="can,bottle" text="done"/>
        <OpenOutpostManagementUIAction/></ScriptedEvent>"#);
    s.set_event_campaign(true);
    s.start_event("e").unwrap();
    let mut seen = Vec::new();
    for _ in 0..80 {
        s.tick();
        for r in requests(&mut s) {
            match r {
                CampaignRequest::Service { action, what } => {
                    let words = match *what {
                        Service::Money => Some("Here is your money".to_owned()),
                        // It could not be done: no box.
                        _ => None,
                    };
                    seen.push(format!("{}", words.is_some()));
                    s.answer_event_talk(action, words);
                }
                CampaignRequest::HomeHarbor { .. } => seen.push("window".to_owned()),
                other => panic!("{other:?}"),
            }
        }
        for u in s.take_event_ui() {
            if let EventUi::Conversation {
                id, text, ending, ..
            } = u
            {
                assert_eq!(
                    (text.as_str(), &ending[..]),
                    ("Here is your money", &[0, -1][..])
                );
                seen.push("box".to_owned());
                // It waits for the player.
                for _ in 0..5 {
                    s.tick();
                    assert!(requests(&mut s).is_empty());
                }
                s.event_conversation_response(id, 0);
                s.event_conversation_closed();
            }
        }
    }
    assert_eq!(seen, ["true", "box", "false", "window"]);
    assert!(finished(&s, "e"));
}

/// Away from an outpost of the player nobody lives anywhere: such actions
/// wait, the question is answered with no.
#[test]
fn people_of_the_outpost_are_waited_for() {
    let xml = |first: &str| {
        format!(
            r#"<ScriptedEvent identifier="e">{first}
              <SetDataAction identifier="r" value="yes"/></ScriptedEvent>"#
        )
    };
    for (first, goes_on) in [
        (
            r#"<DwellerTagAction criteria="speciesname:human" tag="a" ContinueIfNoTargetsFound="true"/>"#,
            false,
        ),
        (r#"<ConvertNPCToDwellerAction targettag="a"/>"#, false),
        (
            r#"<SetDwellerUnavailableAction targettag="a" workshifts="5"/>"#,
            false,
        ),
        (
            r#"<CheckWorkstationAction npctag="a" workstationidentifier="b"/>"#,
            true,
        ),
        (r#"<OutpostCeasefireAction/>"#, true),
    ] {
        let mut s = sim(&xml(first));
        s.set_event_campaign(true);
        s.start_event("e").unwrap();
        for _ in 0..90 {
            s.tick();
        }
        assert_eq!(finished(&s, "e"), goes_on, "{first}");
    }
}

/// A mission's result has no ticks: its actions stop at a question and go
/// on when it is answered, in their order.
#[test]
fn results_of_missions_go_on_after_an_answer() {
    use abyssal_content::events::prefab::EventKind;
    let xml = r#"<ScriptedEvent identifier="e">
        <ModifyResourceAction resource="a"/>
        <CheckResourceAction resource="security" condition="gte 70" probabilitybased="true">
          <Success><ModifyResourceAction resource="b"/></Success>
          <Failure><ModifyResourceAction resource="c"/></Failure>
        </CheckResourceAction>
        <ModifyResourceAction resource="d"/></ScriptedEvent>"#;
    for (answer, expected) in [(true, ["a", "b", "d"]), (false, ["a", "c", "d"])] {
        let mut s = sim(xml);
        s.set_event_campaign(true);
        let events = content(xml);
        let prefab = events.prefabs.iter().find(|p| p.identifier == "e").unwrap();
        let EventKind::Scripted(def) = &prefab.kind else {
            panic!("scripted");
        };
        let mut run = s.mission_actions("m", &def.actions).unwrap();
        let mut changed = Vec::new();
        for round in 0.. {
            let waits = s.run_mission_actions(&mut run);
            assert_eq!(waits, round == 0);
            for r in requests(&mut s) {
                match r {
                    CampaignRequest::Question { action, .. } => {
                        s.answer_event_question(action, answer);
                    }
                    CampaignRequest::HomeHarbor { deed, .. } => {
                        let abyssal_content::home_harbor::events::Deed::Resource(d) = *deed else {
                            panic!("a resource");
                        };
                        changed.push(d.resource);
                    }
                    other => panic!("{other:?}"),
                }
            }
            if !waits {
                break;
            }
        }
        assert_eq!(changed, expected);
    }
}

#[test]
fn reputation_checks_read_the_factions() {
    let xml = |attrs: &str| {
        format!(
            r#"<ScriptedEvent identifier="e"><CheckReputationAction {attrs}>
              <Success><SetDataAction identifier="r" value="yes"/></Success>
              <Failure><SetDataAction identifier="r" value="no"/></Failure>
            </CheckReputationAction></ScriptedEvent>"#
        )
    };
    let run = |attrs: &str| {
        let mut s = sim(&xml(attrs));
        s.set_event_campaign(true);
        let faction = |id: &str, value| crate::sim::npcs::FactionReputation {
            identifier: id.into(),
            value,
            min: -100.0,
            max: 100.0,
        };
        s.set_npc_rules(true, true, Some("guild".into()), Vec::new());
        s.set_faction_reputations(vec![faction("guild", 20.0), faction("raiders", -30.0)]);
        s.start_event("e").unwrap();
        for _ in 0..5 {
            s.tick();
        }
        s.event_metadata("r") == Some(MetaValue::Str("yes".into()))
    };
    assert!(run(
        r#"targettype="faction" identifier="GUILD" condition="gte 20""#
    ));
    assert!(!run(
        r#"targettype="faction" identifier="raiders" condition="gte 0""#
    ));
    assert!(run(r#"targettype="location" condition="gt 10""#));
    // An unknown faction counts as 0, a bool condition compares with false.
    assert!(run(
        r#"targettype="faction" identifier="nobody" condition="eq 0""#
    ));
    assert!(run(
        r#"targettype="faction" identifier="guild" condition="eq false""#
    ));
}

#[test]
fn a_missing_bool_counts_as_false() {
    let mut s = sim(
        r#"<ScriptedEvent identifier="e"><CheckDataAction identifier="none" condition="neq true">
          <Success><SetDataAction identifier="r" value="1"/></Success></CheckDataAction></ScriptedEvent>"#,
    );
    s.set_event_campaign(true);
    s.start_event("e").unwrap();
    for _ in 0..4 {
        s.tick();
    }
    assert_eq!(s.event_metadata("r"), Some(MetaValue::Float(1.0)));
}

#[test]
fn points_wait_until_somebody_can_have_them() {
    use abyssal_content::jobs::Team;
    let mut s = sim(r#"<ScriptedEvent identifier="e">
        <AddScoreAction team="Team2" amount="-3"/>
        <AddScoreAction targettag="nobody"/></ScriptedEvent>"#);
    s.start_event("e").unwrap();
    for _ in 0..5 {
        s.tick();
    }
    assert_eq!(s.take_scores(), [(Team::Team2, -3)]);
    assert!(!finished(&s, "e"), "nobody has the tag");
    assert!(s.take_scores().is_empty());
}
