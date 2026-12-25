// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Hiring at the start outpost.

use abyssal_ui::screens::crew_hiring::List;
use abyssal_world::services::hiring::{MAX_CANDIDATES, crew_size, offer};

use super::*;

impl Game {
    fn person(&self, list: List, id: usize) -> (Rect, Rect) {
        self.services
            .hiring
            .screen
            .row(list, id)
            .unwrap_or_else(|| panic!("{list:?} {id} has no row"))
    }

    /// The number of somebody of the crew list who is in the round.
    fn member(&self, record: usize) -> usize {
        let mut live = self.round.campaign.crew_records.iter();
        let (_, id) = live.find(|(r, _)| *r == record).expect("here");
        usize::from(self.round.sim.character_info(*id).expect("an info").id)
    }

    fn fits(&self, what: &str) {
        let problems = self.services.hiring.screen.layout_problems();
        assert!(problems.is_empty(), "{what}: {problems:#?}");
    }
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
#[allow(clippy::print_stderr)]
fn a_hire_is_in_the_next_round() {
    let content = load();
    let dir = Folder::new("hire");
    let mut g = Game::new(&content, &dir, "English", (1920, 1080), 1_000_000);
    g.visit(InteractionType::Crew);
    g.picture("hiring-start");
    let people = offer(&g.round.view()).expect("an offer").clone();
    assert!(people.available.len() >= MAX_CANDIDATES);
    for c in &people.available {
        let job = c.info.job.as_ref().expect("a job").identifier().to_owned();
        eprintln!(
            "{} ({job}) {} {:?}",
            c.info.name, c.info.salary, c.requirement
        );
        assert!(c.info.head.is_some() && c.info.salary > 0);
    }
    let first = people.available[0].clone();
    let second = people.available[1].clone();
    let id = |c: &abyssal_world::services::hiring::Candidate| usize::from(c.info.id);
    for c in [&first, &second] {
        let (_, add) = g.person(List::Candidates, id(c));
        g.click(add);
    }
    assert!(g.sounds.contains(&UiSound::Cart));
    // A nickname for the first.
    let (row, _) = g.person(List::Pending, id(&first));
    g.click(Rect::new(row.x + 60, row.y + 8, 40, 20));
    let (text, confirm) = g.services.hiring.screen.name_box().expect("the dialog");
    g.click(text);
    g.write("Rusty");
    g.picture("hiring-name");
    g.click(confirm);
    let (row, _) = g.person(List::Pending, id(&first));
    g.point(row);
    g.frames(5);
    g.picture("hiring-pending");
    let before = g.balance();
    let hire = g.services.hiring.screen.validate_button().expect("button");
    g.click(hire);
    assert!(g.sounds.contains(&UiSound::ConfirmTransaction));
    assert_eq!(g.balance(), before - first.info.salary - second.info.salary);
    g.picture("hiring-hired");
    let ok = g.services.hiring.screen.first_answer().expect("a message");
    g.click(ok);
    // Fire Bo, who is here.
    let bo = g.member(1);
    let (_, fire) = g.person(List::Crew, bo);
    g.click(fire);
    g.picture("hiring-fire");
    let yes = g.services.hiring.screen.first_answer().expect("a question");
    g.click(yes);
    assert_eq!(crew_size(&g.round.view()), 4);
    g.fits("after everything");

    let mut next = g.reload(&content, "English");
    let campaign = next.round.session.as_ref().and_then(|s| s.campaign());
    let names: Vec<String> = campaign
        .expect("campaign")
        .crew
        .characters
        .iter()
        .map(|r| r.name.clone())
        .collect();
    assert_eq!(names, ["Ann", "Cid", "Rusty", &second.info.name]);
    assert_eq!(next.round.info.crew.len(), 4);
    let new = next.round.info.crew[2];
    let info = next.round.sim.character_info(new).expect("info").clone();
    assert_eq!(info.original_name, first.info.name);
    assert_eq!(info.head, first.info.head);
    let holds = next
        .round
        .sim
        .item_saves()
        .iter()
        .filter(|i| {
            matches!(i.place, abyssal_sim::sim::item_view::ItemPlace::Character { character, .. }
                if character == new)
        })
        .count();
    assert!(holds >= 2, "dressed for the job: {holds}");
    next.frames(60);
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
#[allow(clippy::print_stderr)]
fn no_text_leaves_its_place() {
    let content = load();
    let dir = Folder::new("hire-layout");
    for language in LANGUAGES {
        for size in SIZES {
            let what = format!("{language} {size:?}");
            let mut g = Game::new(&content, &dir, language, size, 1_999_999_999);
            // Faction people with their long titles too.
            {
                let s = g.round.session.as_mut().expect("session");
                let here = s.map.current_location.expect("location");
                s.map.locations[here].faction = Some("coalition".to_owned());
                s.map.locations[here].secondary_faction = Some("separatists".to_owned());
            }
            g.visit(InteractionType::Crew);
            g.fits(&what);
            g.picture(&format!("hiring-{language}-{}", size.0));
            // Long names and prices everywhere.
            {
                let mut view = g.round.view();
                let s = view.session.as_deref_mut().expect("session");
                for r in &mut s.campaign_mut().expect("campaign").crew.characters {
                    r.name = LONG.to_owned();
                }
                for c in s.services.hiring.everybody() {
                    c.info.original_name = LONG.to_owned();
                    c.info.salary = 123_456_789;
                }
                let ids: Vec<u16> = offer(&view)
                    .expect("an offer")
                    .available
                    .iter()
                    .map(|c| c.info.id)
                    .collect();
                for id in &ids[..4] {
                    abyssal_world::services::hiring::add_pending(&mut view, *id, false);
                }
            }
            g.services.open(InteractionType::Crew, &mut g.round.view());
            g.frames(3);
            g.fits(&what);
            let free = offer(&g.round.view()).expect("an offer").available[4]
                .info
                .id;
            let (row, _) = g.person(List::Candidates, usize::from(free));
            g.point(row);
            g.frames(3);
            g.fits(&format!("{what}, preview"));
            g.picture(&format!("hiring-{language}-{}-long", size.0));
            let (row, _) = g.person(List::Crew, g.member(1));
            g.click(Rect::new(row.x + 40, row.y + 6, 30, 12));
            assert!(g.services.hiring.screen.name_box().is_some(), "{what}");
            g.fits(&format!("{what}, nickname"));
            g.picture(&format!("hiring-{language}-{}-name", size.0));
            eprintln!("{what}: fits");
        }
    }
}
