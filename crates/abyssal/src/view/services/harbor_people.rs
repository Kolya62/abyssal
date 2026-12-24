// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The people of the outpost for the management window: who lives there,
//! the crew, and the workstations.
//!
//! Rules: `docs/specs/home-harbor/06-windows.md` §6.

use abyssal_content::jobs::CharacterInfo;
use abyssal_sim::EntityKind;
use abyssal_sim::outpost::geometry::BRect;
use abyssal_sim::sim::makers::MakerView;
use abyssal_ui::screens::crew_hiring::Person;
use abyssal_ui::screens::harbor::{Household, Mate, Post, Resident, Want};
use abyssal_ui::screens::main_menu::MenuTexts;
use abyssal_world::home_harbor::people;
use abyssal_world::round::{RoundContent, RoundView};
use abyssal_world::services::hiring;

use super::Shared;
use super::harbor::At;
use super::harbor_stores::item_name;
use super::harbor_yard::flat;
use super::hiring::{person, rgba};

/// The workstations of the outpost in the order they are shown.
pub(super) fn stations(
    view: &mut RoundView<'_>,
    content: &RoundContent,
    sh: &Shared,
) -> Vec<MakerView> {
    people::stations(view, |m| {
        let id = &m.def.origin.item;
        let own = sh.texts.game_opt(&format!("entityname.{id}"));
        own.unwrap_or_else(|| {
            let item = content.prefabs.item(id);
            let item = item.and_then(|i| content.prefabs.items.get(i));
            item.map_or_else(|| id.clone(), |p| p.name.clone())
        })
    })
}

/// Somebody as a row shows them. `at_work`: the title of their workstation,
/// whose job they have.
fn row(
    id: usize,
    info: &CharacterInfo,
    at_work: Option<&str>,
    content: &RoundContent,
    sh: &mut Shared,
) -> Person {
    let mut out = person(id, info, content, sh);
    let job = info.job.as_ref();
    let mut skills: Vec<_> = job.map(|j| j.skills.clone()).unwrap_or_default();
    skills.sort_by(|a, b| b.level.total_cmp(&a.level));
    // What the work asks for, else what they can do best.
    let asked = job
        .filter(|_| at_work.is_some())
        .and_then(|j| j.prefab.primary_skill());
    let asked = asked.and_then(|p| {
        let mut all = skills.iter();
        all.find(|s| s.identifier.eq_ignore_ascii_case(&p.identifier))
    });
    let shown = asked.or(skills.first());
    out.skill = shown.map(|s| s.level);
    // Its own colour, else that of the work.
    let of = job.filter(|_| at_work.is_some());
    let of = of.map(|j| rgba(j.prefab.ui_color));
    out.skill_icon = shown.and_then(|s| sh.skill_icon(content, &s.identifier, of));
    // Jobs that only inhabitants have carry no name; the title of the
    // workstation tells instead.
    let t = &sh.texts;
    let name = job.and_then(|j| t.game_opt(&format!("JobName.{}", j.identifier())));
    let title = at_work.filter(|key| !key.is_empty());
    out.job = name
        .or_else(|| title.map(|key| t.game(key)))
        .unwrap_or_else(|| t.game("dwellerui.nojob"));
    out
}

/// Everything of the tab.
pub(super) fn household(
    at: &At<'_>,
    view: &RoundView<'_>,
    stations: &[MakerView],
    sh: &mut Shared,
) -> Household {
    let content = at.content;
    let record = view.level.start_outpost_record();
    let record = record.and_then(|r| view.records.submarines.get(r.submarine));
    let mut posts = Vec::new();
    for m in stations {
        let Some(s) = m.def.station() else { continue };
        let place = record.and_then(|r| r.entity(m.item)).map(|e| e.rect);
        let place = place.or_else(|| view.sim.item_draw_state(m.item).map(|d| d.rect));
        let of = content.crew.jobs.get(&s.job).map(|j| rgba(j.ui_color));
        let icon = sh.skill_icon(content, &s.skill, of);
        let t = &sh.texts;
        let skill = (!s.skill.is_empty()).then(|| {
            let name = t.game(&format!("SkillName.{}", s.skill));
            let ask = t.game("fabricatorrequiredskills");
            Want {
                tooltip: format!("{ask}: ‖color:gui.orange‖{name}‖end‖"),
                name,
                icon,
            }
        });
        posts.push(Post {
            id: m.id,
            name: item_name(at, t, "", &m.def.origin.item),
            color: rgba(s.color),
            workers: m.workers.iter().map(|w| w.0).collect(),
            places: s.places.max(1),
            place: place.map_or([0.0; 4], |r| flat(&BRect::from_rect(&r))),
            skill,
        });
    }
    let mut residents = Vec::new();
    for d in &view.campaign.dwellers {
        let Some(info) = view.sim.character_info(d.character).cloned() else {
            continue;
        };
        let station = view.sim.workplace(d.character).map(|(_, id)| id);
        let title = station.and_then(|id| {
            let m = stations.iter().find(|m| m.id == id)?;
            Some(m.def.station()?.title.as_str())
        });
        let station = station.and_then(|id| posts.iter().find(|p| p.id == id));
        let station = station.map(|p| (p.id, p.name.clone(), p.color));
        let id = d.character.0;
        residents.push(Resident {
            id,
            person: row(usize::from(id), &info, title, content, sh),
            station,
            off_work: people::off_work(&d.data).map(|why| {
                let t = &sh.texts;
                let own = t.game_opt(why);
                own.unwrap_or_else(|| t.game("dwellerui.unavailable"))
            }),
        });
    }
    residents.sort_by(|a, b| a.person.name.cmp(&b.person.name));
    let (me, size) = (view.sim.controlled(), hiring::crew_size(view));
    let mut crew: Vec<Mate> = Vec::new();
    // Who was only just hired is not there yet.
    for m in hiring::crew(view, content) {
        if m.character.is_some() {
            crew.push(Mate {
                record: m.record,
                person: row(m.record, &m.info, None, content, sh),
                stays: m.character == me || size <= 1,
            });
        }
    }
    crew.sort_by(|a, b| a.person.name.cmp(&b.person.name));
    let entities = record.map_or(&[][..], |r| &r.entities[..]);
    let rooms = { entities.iter() }
        .filter(|e| matches!(e.kind, EntityKind::Hull(_)) && !e.disabled)
        .map(|e| flat(&BRect::from_rect(&e.rect)));
    Household {
        residents,
        crew,
        crew_size: (size, hiring::MAX_CREW),
        rooms: rooms.collect(),
        posts,
    }
}
