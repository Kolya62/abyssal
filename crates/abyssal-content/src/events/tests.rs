// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Loading tests with hand-written fixtures (`events.md` §19 item 1,
//! `event-actions.md` §15 item 1).

use abyssal_xml::Document;

use super::*;

fn src<'a>(doc: &'a Document, priority: usize, core: bool) -> EventSource<'a> {
    EventSource {
        root: &doc.root,
        priority,
        package: "Pkg",
        path: "Content/ev.xml",
        core,
    }
}

const FILE: &str = r#"<RandomEvents>
  <EventPrefabs>
    <ScriptedEvent identifier="alpha" tags="Tutorial,x" commonness="3">
      <icon texture="a.png" color="1,2,3,4"/>
      <WaitAction time="1.5"/>
      <Label name="top"/>
      <tutorialsegmentaction type="Complete" id="obj"/>
      <CheckItemAction targettag="player" itemtags="wrench" amount="2">
        <Success><GoTo name="top" maxtimes="2"/></Success>
        <Failure><TriggerEventAction identifier="beta"/></Failure>
      </CheckItemAction>
      <NoSuchAction/>
      <StatusEffect/>
      <OnRoundEndAction><SetDataAction identifier="k" value="1"/></OnRoundEndAction>
      <PersistentTagCharacterAction/>
    </ScriptedEvent>
    <MonsterEvent identifier="mon" characterfile="Crawler" amount="3" spawntype="mainpath,Cave"/>
    <WeirdEvent identifier="odd"/>
  </EventPrefabs>
  <EventSprites><Sprite identifier="captain"/><Sprite identifier="pic" texture="Content/x.png" sourcerect="1,2,30,40" origin="0.5,1"/></EventSprites>
  <EventSet identifier="root" leveltype="outpost" exhaustible="true" percave="true" chooserandom="true">
    <Commonness commonness="5"><Override leveltype="ColdCaverns" commonness="2"/><Override leveltype="coldcaverns" commonness="9"/></Commonness>
    <OverrideEventCount locationtype="city" eventcount="4"/>
    <Event identifier="alpha,missing" commonness="-1"/>
    <MonsterEvent characterfile="Mudraptor" commonness="7" probability="0.5"/>
    <EventSet chooserandom="false">
      <ScriptedEvent identifier="alpha"><WaitAction/></ScriptedEvent>
    </EventSet>
  </EventSet>
</RandomEvents>"#;

#[test]
fn loads_prefabs_sets_and_actions() {
    let doc = Document::parse(FILE).unwrap();
    let c = EventContent::build(&[src(&doc, 0, true)], &[]);
    assert_eq!(c.prefabs.len(), 3);
    let alpha = c.prefab("ALPHA").unwrap();
    assert!(alpha.standalone);
    assert_eq!(alpha.tags, ["tutorial", "x"]);
    assert!(!alpha.trigger_cooldown, "ScriptedEvent defaults to false");
    assert_eq!(alpha.icon_color, [1, 2, 3, 4]);
    let def = alpha.scripted().unwrap();
    // Unknown action and the StatusEffect are dropped; OnRoundEndAction is
    // stored separately.
    let names: Vec<_> = def.actions.iter().map(|a| a.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "WaitAction",
            "Label",
            "tutorialsegmentaction",
            "CheckItemAction",
            "PersistentTagCharacterAction"
        ]
    );
    assert!(def.on_round_end.is_some());
    assert_eq!(def.actions[4].support(), ActionSupport::Unsupported);
    assert!(matches!(
        def.actions[2].kind,
        ActionKind::EventObjective { op: 3, .. }
    ));
    // Descendant indices: icon 0, WaitAction 1, Label 2, segment 3, check 4.
    assert_eq!(def.actions[1].index, 2);
    assert_eq!(def.actions[3].index, 4);
    let errors: Vec<_> = c.errors.iter().map(|(_, e)| e.as_str()).collect();
    assert!(
        errors.iter().any(|e| e.contains("NoSuchAction")),
        "{errors:?}"
    );
    assert!(
        errors
            .iter()
            .any(|e| e.contains("inside a StatusEffectAction"))
    );
    assert!(
        errors
            .iter()
            .any(|e| e.contains("could not find an event class"))
    );
    let mon = c.prefab("mon").unwrap();
    match &mon.kind {
        EventKind::Monster(m) => {
            assert_eq!((m.min_amount, m.max_amount), (3, 3));
            assert_eq!(m.spawn_type, 1 | 4);
        }
        other => panic!("{other:?}"),
    }
    assert!(mon.trigger_cooldown);
    assert!(c.has_sprite("Captain"));
    let pic = c.sprite("PIC").expect("sprite");
    assert_eq!(pic.texture, "Content/x.png");
    assert_eq!(pic.source, Some([1.0, 2.0, 30.0, 40.0]));
    assert_eq!(pic.origin, [0.5, 1.0]);
    assert_eq!(c.sprite("captain").map(|s| s.source), Some(None));
}

#[test]
fn sets_inherit_and_name_children() {
    let doc = Document::parse(FILE).unwrap();
    let c = EventContent::build(&[src(&doc, 0, true)], &[]);
    let root = &c.sets[0];
    assert_eq!(root.level_type, set::level_type::OUTPOST);
    assert!(root.campaign, "outpost sets default to campaign");
    assert!(root.ignore_cooldown, "per-cave sets ignore the cooldown");
    assert!(!root.delay_when_crew_away);
    assert_eq!(root.commonness, 5.0);
    assert_eq!(
        root.commonness_for(&["coldcaverns"]),
        2.0,
        "first override wins"
    );
    assert_eq!(root.event_count_for(Some("City")), 4);
    // Reference entry: unknown ids kept for reporting, weights from the
    // prefabs (largest) because the entry's own are negative.
    assert_eq!(root.entries[0].prefabs.len(), 1);
    assert_eq!(root.entries[0].missing, ["missing"]);
    assert_eq!(root.entries[0].commonness, 3.0);
    // Inline prefab: identifier `<set>-<index>`.
    assert_eq!(root.entries[1].prefabs[0].identifier, "root-3");
    assert_eq!(root.entries[1].probability, 0.5);
    let child = &root.children[0];
    assert_eq!(child.identifier, "root-4");
    assert!(child.exhaustible, "inherited");
    assert!(child.ignore_cooldown, "inherited from the parent");
    // The standalone prefab shadows the inline one of the same id.
    assert!(c.prefab("alpha").unwrap().standalone);
    assert!(c.prefab("root-3").is_some());
}

#[test]
fn overrides_clear_and_unnamed_sets() {
    let base = Document::parse(
        r#"<RandomEvents><EventPrefabs><ScriptedEvent identifier="a"><WaitAction time="1"/></ScriptedEvent></EventPrefabs>
           <EventSet><EventSet/></EventSet></RandomEvents>"#,
    )
    .unwrap();
    let modded = Document::parse(
        r#"<Override><EventPrefabs><ScriptedEvent identifier="A"><WaitAction time="2"/></ScriptedEvent></EventPrefabs></Override>"#,
    )
    .unwrap();
    // Core package: an unnamed root set is fatal.
    let c = EventContent::build(&[src(&base, 1, true), src(&modded, 0, false)], &[]);
    assert!(c.sets.is_empty());
    assert!(c.errors.iter().any(|(_, e)| e.contains("fatal")));
    let a = c.prefab("a").unwrap();
    match &a.scripted().unwrap().actions[0].kind {
        ActionKind::Wait { time } => assert_eq!(*time, 2.0),
        other => panic!("{other:?}"),
    }
    // A non-core package gets a generated identifier.
    let c = EventContent::build(&[src(&base, 1, false)], &[]);
    assert_eq!(c.sets[0].identifier, "Pkg-Content/ev.xml-1");
    assert_eq!(c.sets[0].children[0].identifier, "Pkg-Content/ev.xml-1-0");
    // A clearing file hides earlier ones.
    let clear = Document::parse(r#"<RandomEvents><Clear/></RandomEvents>"#).unwrap();
    let c = EventContent::build(&[src(&base, 0, false), src(&clear, 1, false)], &[]);
    assert!(c.prefabs.is_empty());
}

#[test]
fn conversation_and_labels() {
    let doc = Document::parse(
        r#"<RandomEvents><EventPrefabs><ScriptedEvent identifier="c">
          <Label name="unused"/>
          <ConversationAction text="hello" speakertag="npc" continueconversation="true">
            <Option text="a"><GoTo name="missing"/></Option>
            <Option text="b" endconversation="true"><WaitAction/></Option>
            <Option text="c"><ConversationAction text="x"/></Option>
            <Option text="d"/>
            <Text tag="t1"><Replace tag="[x]" value="eventtag:npc" color=""/></Text>
            <Bogus/>
          </ConversationAction>
        </ScriptedEvent></EventPrefabs></RandomEvents>"#,
    )
    .unwrap();
    let c = EventContent::build(&[src(&doc, 0, true)], &[]);
    let def = c.prefab("c").unwrap().scripted().unwrap().clone();
    let ActionKind::Conversation(conv) = &def.actions[1].kind else {
        panic!()
    };
    assert_eq!(conv.text.tag, "t1");
    assert_eq!(conv.text.replace[0].2.as_deref(), Some(""));
    // Option 0: GoTo with EndConversation=true and no direct conversation;
    // 1: endconversation; 3: no actions. No −1: continueconversation.
    assert_eq!(conv.ending_options(), [0, 1, 3]);
    let errors: Vec<_> = c.errors.iter().map(|(_, e)| e.clone()).collect();
    assert!(errors.iter().any(|e| e.contains("Bogus")));
    assert!(
        errors
            .iter()
            .any(|e| e.contains("\"missing\" has no matching label"))
    );
    assert!(c.warnings.iter().any(|(_, w)| w.contains("\"unused\"")));
}

#[test]
fn legacy_conditional_form_and_tag_criteria() {
    let doc = Document::parse(
        r#"<RandomEvents><EventPrefabs><ScriptedEvent identifier="c">
          <CheckConditionalAction targettag="door" targetitemcomponent="Door" IsOpen="true" ApplyTagToTarget="t"/>
          <TagAction criteria="itemtag:Button;bogus" tag="b" submarinetype="Player,Enemy"/>
          <NPCChangeTeamAction npctag="n" teamtag="3"/>
          <SpawnAction itemidentifier="wrench" spawnpointtype="Human,Cargo"/>
        </ScriptedEvent></EventPrefabs></RandomEvents>"#,
    )
    .unwrap();
    let c = EventContent::build(&[src(&doc, 0, true)], &[]);
    let def = c.prefab("c").unwrap().scripted().unwrap().clone();
    let ActionKind::Binary {
        check: actions::Check::Conditional { conditionals, .. },
        ..
    } = &def.actions[0].kind
    else {
        panic!()
    };
    // IsOpen plus the bogus ApplyTagToTarget conditional (§9.2 quirk).
    let names: Vec<_> = conditionals.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["isopen", "applytagtotarget"]);
    assert_eq!(conditionals[0].target_item_component, "Door");
    let ActionKind::Tag(tag) = &def.actions[1].kind else {
        panic!()
    };
    assert_eq!(tag.criteria, [("itemtag".to_owned(), "Button".to_owned())]);
    assert_eq!(tag.submarine_type, 1 | 16);
    assert!(c.errors.iter().any(|(_, e)| e.contains("bogus")));
    assert!(matches!(
        def.actions[2].kind,
        ActionKind::NpcChangeTeam {
            team: actions::TeamId::FriendlyNpc,
            ..
        }
    ));
    let ActionKind::Spawn(s) = &def.actions[3].kind else {
        panic!()
    };
    assert_eq!(s.spawn_point_type, Some(1 | 4));
    assert_eq!(s.team, actions::TeamId::FriendlyNpc);
}

#[test]
fn settings_are_ordered_by_difficulty() {
    let doc = Document::parse(
        r#"<EventManagerSettings>
          <Hard DefaultEventThreshold="0.45" MinLevelDifficulty="65" MaxLevelDifficulty="80"/>
          <Easy EventCooldown="60" MinLevelDifficulty="15" MaxLevelDifficulty="35"/>
        </EventManagerSettings>"#,
    )
    .unwrap();
    let c = EventContent::build(&[], &[src(&doc, 0, true)]);
    let ids: Vec<_> = c.settings.iter().map(|s| s.identifier.as_str()).collect();
    assert_eq!(ids, ["Easy", "Hard"]);
    assert_eq!(c.settings[0].cooldown, 60.0);
    assert_eq!(c.settings[0].default_threshold, 0.2);
    assert_eq!(c.settings[1].threshold_increase, 0.0005);
}

#[test]
fn campaign_actions() {
    let doc = Document::parse(
        r#"<RandomEvents><EventPrefabs><ScriptedEvent identifier="e">
        <MissionAction missiontag="cargo" expireafter="3"/>
        <MissionAction MissionIdentifier="m" createunlocknotification="false" locationtype="City, Outpost"
            minlocationdistance="4" maxlocationdistance="2" targetlocation="MissionEndLocation"/>
        <MissionAction/>
        <ReputationAction targettype="Faction" identifier="guild" increase="-2.5"/>
        <ReputationAction increase="1"/>
        <GiveSkillExpAction skill="helm" amount="5"/>
        <GiveExpAction targettag="t" amount="500"/>
        <UnlockPathAction/>
        <CheckReputationAction targettype="faction" identifier="guild" condition="gte 20"/>
      </ScriptedEvent></EventPrefabs></RandomEvents>"#,
    )
    .unwrap();
    let c = EventContent::build(&[src(&doc, 0, true)], &[]);
    let def = c.prefab("e").unwrap().scripted().unwrap().clone();
    let mission = |i: usize| match &def.actions[i].kind {
        ActionKind::Mission(m) => m.clone(),
        other => panic!("{other:?}"),
    };
    let m = mission(0);
    assert_eq!((m.tag.as_str(), m.expire_after), ("cargo", 3));
    assert!(m.notification && m.mark_discovered && m.further_on_map && m.unlock_initial);
    assert_eq!((m.min_distance, m.max_distance), (0, i32::MAX));
    assert_eq!(
        (m.difficulty, m.map_position),
        ([0.0, f32::MAX], [0.0, 1.0])
    );
    let m = mission(1);
    assert!(
        !m.notification && !m.mark_discovered,
        "follows the notification"
    );
    assert_eq!(m.location_types, ["City", "Outpost"]);
    assert_eq!(m.target, actions::MissionTarget::MissionEndLocation);
    assert!(matches!(
        def.actions[3].kind,
        ActionKind::Reputation {
            increase: -2.5,
            range: [f32::MIN, f32::MAX],
            target: actions::ReputationTarget::Faction,
            ..
        }
    ));
    assert!(matches!(
        &def.actions[8].kind,
        ActionKind::Binary {
            check: actions::Check::Data {
                reputation: Some(actions::ReputationTarget::Faction),
                ..
            },
            ..
        }
    ));
    assert!(
        def.actions
            .iter()
            .all(|a| a.support() == ActionSupport::Implemented)
    );
    // Distances, no mission, no target type, no target tag.
    assert_eq!(c.errors.len(), 4, "{:?}", c.errors);
}
