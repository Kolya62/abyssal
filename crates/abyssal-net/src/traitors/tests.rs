// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

use abyssal_content::events::Issues;
use abyssal_xml::lossless::RawDocument;

use super::*;

/// A traitor event with these attributes.
fn event(id: &str, attributes: &str) -> Arc<EventPrefab> {
    let xml =
        format!(r#"<TraitorEvent identifier="{id}" {attributes}><Label name="a"/></TraitorEvent>"#);
    let el = abyssal_xml::Document::parse(&xml).expect("parses").root;
    Arc::new(EventPrefab::parse(&el, id, true, &mut Issues::default()))
}

fn person(client: u8) -> Candidate {
    Candidate {
        client,
        who: Identity {
            account: format!("P{client}"),
            address: "127.0.0.1".to_owned(),
        },
    }
}

fn earlier(event: &str, state: EventState, client: u8) -> Earlier {
    Earlier {
        event: event.to_owned(),
        state,
        who: person(client).who,
    }
}

const RULES: Rules = Rules {
    danger: 3,
    min_players: 1,
    players: 3,
    campaign: false,
};

/// How often each event and each client is chosen in 400 tries.
fn tally(
    traitors: &Traitors,
    events: &[Arc<EventPrefab>],
    people: &[Candidate],
    rules: Rules,
) -> (Vec<usize>, Vec<usize>) {
    let mut rng = fastrand::Rng::with_seed(7);
    let all = |id: &str| { events.iter() }.find(|e| e.identifier == id).cloned();
    let (mut which, mut who) = (vec![0; events.len()], vec![0; people.len()]);
    for _ in 0..400 {
        if let Some(c) = traitors.choose(events, people, rules, &all, &mut rng) {
            let e = events.iter().position(|e| Arc::ptr_eq(e, &c.event));
            which[e.expect("one of them")] += 1;
            who[people
                .iter()
                .position(|p| *p == c.traitor)
                .expect("one of them")] += 1;
        }
    }
    (which, who)
}

#[test]
fn time_and_the_way_decide_when() {
    let mut rng = fastrand::Rng::with_seed(1);
    let mut t = Traitors::default();
    t.begin(0.0, &mut rng);
    assert!(!t.is_due(true, 1000.0, &mut rng), "not in this round");
    t.begin(1.0, &mut rng);
    assert!(!t.is_due(false, 59.0, &mut rng));
    // Half of the way done: ten seconds at most.
    assert!(!t.is_due(true, 1.0, &mut rng));
    assert!(t.is_due(true, 9.5, &mut rng));
    assert!(!t.is_due(false, 30.0, &mut rng), "the next try comes later");
    t.hurry();
    assert!(t.is_due(false, 0.1, &mut rng));
}

#[test]
fn danger_players_and_weight() {
    let events = [
        event("mild", r#"dangerlevel="1" commonness="3""#),
        event("bad", r#"dangerlevel="2" commonness="1""#),
        event("crowd", r#"minplayercount="4""#),
        event("worst", r#"dangerlevel="3""#),
    ];
    let people = [person(1), person(2), person(3)];
    let rules = Rules { danger: 2, ..RULES };
    let (which, who) = tally(&Traitors::default(), &events, &people, rules);
    assert_eq!((which[2], which[3]), (0, 0));
    assert!(which[0] > 250 && which[1] > 60, "{which:?}");
    assert!(who.iter().all(|n| *n > 90), "{who:?}");
    let few = Rules {
        min_players: 4,
        ..RULES
    };
    assert_eq!(tally(&Traitors::default(), &events, &people, few).1, [0; 3]);
}

#[test]
fn what_has_just_been_comes_seldom() {
    let events = [event("a", ""), event("b", "")];
    let people = [person(1), person(2)];
    let t = Traitors {
        earlier: vec![
            earlier("b", EventState::Failed, 2),
            earlier("a", EventState::Failed, 1),
        ],
        ..Traitors::default()
    };
    let (which, who) = tally(&t, &events, &people, RULES);
    // Weights 0.01 and 0.04.
    assert!(which[1] > 3 * which[0], "{which:?}");
    assert!(who[1] > 3 * who[0], "{who:?}");
}

#[test]
fn success_leads_on() {
    let events = [
        event("first", r#"faction="husk" tags="cult""#),
        event("next", r#"dangerlevel="2" requiredcompletedtags="CULT""#),
        event("worse", r#"dangerlevel="2" faction="husk""#),
        event("other", r#"dangerlevel="3" faction="clown""#),
    ];
    let people = [person(1), person(2)];
    let mut t = Traitors {
        earlier: vec![earlier("first", EventState::Completed, 2)],
        ..Traitors::default()
    };
    // The event that names it, for the same player.
    assert_eq!(
        tally(&t, &events, &people, RULES),
        (vec![0, 400, 0, 0], vec![0, 400])
    );
    // Without it something worse of the same faction.
    let (which, who) = tally(
        &t,
        &[events[0].clone(), events[2].clone(), events[3].clone()],
        &people,
        RULES,
    );
    assert_eq!((which[1], who[1]), (400, 400));
    // Only the last event of a player counts.
    t.earlier.push(earlier("first", EventState::Failed, 2));
    let (which, _) = tally(&t, &events, &people, RULES);
    assert!(which[0] > 0 && which[3] > 0, "{which:?}");
}

#[test]
fn a_campaign_begins_with_the_harmless_ones() {
    let events = [
        event("one", ""),
        event("two", r#"dangerlevel="2""#),
        event("three", r#"dangerlevel="3""#),
        event("follows", r#"requiredcompletedtags="x""#),
    ];
    let people = [person(1)];
    let rules = Rules {
        campaign: true,
        ..RULES
    };
    let (which, _) = tally(&Traitors::default(), &events, &people, rules);
    assert_eq!(which, [400, 0, 0, 0]);
    let t = Traitors {
        earlier: vec![earlier("two", EventState::Failed, 5)],
        ..Traitors::default()
    };
    let (which, _) = tally(&t, &events, &people, rules);
    assert!(which[1] > 0 && which[2] > 0 && which[3] == 0, "{which:?}");
    // Nothing else suits: then any.
    let (which, _) = tally(&Traitors::default(), &events[2..3], &people, rules);
    assert_eq!(which, [400]);
}

#[test]
fn helpers_come_along() {
    let mut rng = fastrand::Rng::with_seed(3);
    let people: Vec<Candidate> = (1..=6).map(person).collect();
    let count = |attributes: &str, rng: &mut fastrand::Rng| {
        let list = helpers(&event("e", attributes), &people[0], &people, rng);
        assert!(list.iter().all(|h| h.client != 1));
        list.len()
    };
    assert_eq!(count("", &mut rng), 0);
    assert_eq!(count(r#"secondarytraitoramount="2""#, &mut rng), 2);
    assert_eq!(count(r#"secondarytraitorpercentage="50""#, &mut rng), 3);
    assert_eq!(count(r#"secondarytraitoramount="9""#, &mut rng), 5);
}

#[test]
fn accusing_needs_enough_votes() {
    assert_eq!(accused(&[], 4, 50.0), None);
    assert_eq!(accused(&[(3, 1), (5, 2)], 4, 50.0), Some(5));
    assert_eq!(accused(&[(3, 1), (5, 1)], 4, 50.0), None);
    assert_eq!(accused(&[(3, 1)], 4, 0.0), Some(3));
}

#[test]
fn earlier_events_are_kept_in_the_save() {
    let text = r#"<TraitorManager version="1.15.41.0" other="kept">
  <PreviousTraitorEvent id="first" state="Completed" steamid="STEAM_1:1:1" endpoint="10.0.0.2" />
</TraitorManager>"#;
    let mut element = RawDocument::parse(text).expect("parses").root;
    let mut t = Traitors::default();
    t.load(Some(&element));
    let mut rng = fastrand::Rng::with_seed(1);
    for i in 0..11 {
        t.begin(1.0, &mut rng);
        t.begun(Choice {
            event: event(&format!("e{i}"), ""),
            traitor: person(1),
            helpers: Vec::new(),
        });
        t.end(|_| EventState::Failed);
    }
    t.save(&mut element);
    let mut again = Traitors::default();
    again.load(Some(&element));
    assert_eq!(again.earlier, t.earlier);
    assert_eq!(again.earlier.len(), REMEMBERED, "the oldest are gone");
    assert_eq!(again.earlier[0].event, "e1");
    assert_eq!(element.attr("other"), Some("kept"));
    let mut first = Traitors::default();
    first.load(Some(&RawDocument::parse(text).expect("parses").root));
    assert_eq!(first.earlier[0].who.account, "STEAM_1:1:1");
    assert_eq!(first.earlier[0].who.address, "10.0.0.2");
}
