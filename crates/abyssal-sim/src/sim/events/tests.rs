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
        <CheckDataAction identifier="missing" condition="eq false"><Success><SetDataAction identifier="bad" value="5"/></Success></CheckDataAction>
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
        <MissionAction/>
        <CheckReputationAction><Failure><SetDataAction identifier="u" value="1"/></Failure></CheckReputationAction>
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
