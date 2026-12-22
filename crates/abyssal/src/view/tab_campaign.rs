// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The campaign's part of the info tab menu: the location, the round's
//! missions, the factions and the bank balance.
//!
//! Rules: `docs/specs/tab-menu.md` §3.7, §6.2–§6.5, §7; the round's list and
//! the texts: `docs/specs/missions.md` §2.5, §5.2, §9.5.
//!
//! Not shown: the event log (only traitor events write one). The reward of
//! encounter missions needs their submarine (`missions.md` §7.9): it is left
//! out.

use std::sync::Arc;

use abyssal_content::campaign_map::CampaignMapContent;
use abyssal_content::factions::{FactionPrefab, FactionPrefabs, FactionReputation};
use abyssal_sim::Simulation;
use abyssal_ui::Color;
use abyssal_ui::hud::inventory::Icon;
use abyssal_ui::hud::tab_menu::{
    CampaignView, FactionView, LocationView, MissionEntry, MissionTabView, UnlockNotice,
};
use abyssal_world::campaign::path_notice::{self, PathNotice};
use abyssal_world::campaign::reputation;
use abyssal_world::map::Location;
use abyssal_world::map::missions::Mission;
use abyssal_world::missions::texts::{self, Reward};
use abyssal_world::round::{RoundContent, RoundView};
use abyssal_world::session::GameSession;
use abyssal_xml::Element;

/// What the campaign tabs are built with.
pub struct Sources<'a> {
    /// Game texts of the current language.
    pub text: &'a dyn Fn(&str) -> Option<String>,
    /// Sprite element → icon.
    pub icon: &'a mut dyn FnMut(&Element) -> Option<Icon>,
    /// Faction prefabs.
    pub factions: &'a FactionPrefabs,
    /// Label and value joined by the language's colon rule.
    pub colon: &'a dyn Fn(&str, &str) -> String,
}

impl Sources<'_> {
    fn t(&self, key: &str) -> String {
        (self.text)(key).unwrap_or_else(|| key.to_owned())
    }

    fn faction_name(&self, f: &FactionPrefab) -> String {
        faction_name(f, self.text)
    }
}

/// A faction's name (`tab-menu.md` §7.2).
pub fn faction_name(f: &FactionPrefab, text: &dyn Fn(&str) -> Option<String>) -> String {
    f.name
        .as_deref()
        .and_then(|n| text(n).or_else(|| Some(n.to_owned())))
        .or_else(|| text(&f.name_key()))
        .unwrap_or_else(|| "Unnamed".to_owned())
}

/// The picture of a location (`tab-menu.md` §6.2).
fn portrait(looks: &CampaignMapContent, location: &Location) -> Option<Icon> {
    let sprite = looks
        .location_type(&location.location_type)?
        .portrait(location.portrait_id)?;
    (sprite.source[2] > 0.0 && sprite.source[3] > 0.0).then_some(())?;
    Some(Icon {
        texture: sprite.texture.clone()?,
        source: sprite.source,
        origin: sprite.origin,
    })
}

/// The campaign views of a round; `None` outside a campaign or without a
/// level.
pub fn views(
    round: &RoundView<'_>,
    looks: &CampaignMapContent,
    sources: &mut Sources<'_>,
) -> Option<(CampaignView, MissionTabView)> {
    let session = round.session.as_deref()?;
    let content = round.campaign.content.as_deref()?;
    let campaign = session.campaign()?;
    let level = round.campaign.level.data.as_ref()?;
    let notices = path_notice::notices(content, &session.map);
    let prefabs = sources.factions;
    let factions = prefabs
        .factions
        .iter()
        .filter_map(|p| {
            let def = content.map.faction(&p.identifier)?;
            let value = reputation::value(campaign, def);
            let start = reputation::start_value(&round.campaign.reputation_start, def);
            let notice = notices
                .iter()
                .rfind(|n| n.faction.eq_ignore_ascii_case(&p.identifier));
            Some(faction_view(p, [value, start], notice, sources))
        })
        .collect();
    let index = round.campaign.level.start.or(round.campaign.level.end)?;
    let location = session.map.locations.get(index)?;
    let biome = (sources.text)(&format!("biomename.{}", level.biome));
    let multiplier = session.settings().mission_reward_multiplier;
    let missions = round
        .campaign
        .missions
        .list
        .iter()
        .filter(|m| m.mission.shown_in_menus())
        .map(|m| {
            let reward = m.reward(multiplier);
            let mut e = mission_entry(&m.mission, reward, round.sim, session, content, sources);
            // The messages of the round, then the result so far.
            e.texts.extend(m.shown.iter().map(|(_, text)| text.clone()));
            if m.mission.prefab.presentation.completion_state {
                e.state = m.display();
            }
            e
        })
        .collect();
    Some((
        CampaignView {
            factions,
            bank: i64::from(campaign.wallet.balance),
        },
        MissionTabView {
            location: LocationView {
                name: location.display_name.clone(),
                type_name: type_name(location, content, sources),
                faction: location
                    .faction
                    .as_deref()
                    .and_then(|f| sources.factions.get(f))
                    .map(|f| sources.faction_name(f)),
                biome: biome.unwrap_or_else(|| "Biome".to_owned()),
                difficulty: level.difficulty,
                portrait: portrait(looks, location),
            },
            round_duration: round.campaign.duration,
            missions: Some(missions),
            events: Vec::new(),
            unread_events: false,
        },
    ))
}

/// A faction's element (`tab-menu.md` §7.4): its reputation now and at the
/// round start, and the locked path it opens.
pub fn faction_view(
    p: &Arc<FactionPrefab>,
    [value, start]: [f32; 2],
    notice: Option<&PathNotice>,
    sources: &mut Sources<'_>,
) -> FactionView {
    let own = |value: &Option<String>, key: String| {
        value
            .clone()
            .map(|v| (sources.text)(&v).unwrap_or(v))
            .or_else(|| (sources.text)(&key))
            .unwrap_or_default()
    };
    let texts = [
        sources.faction_name(p),
        own(&p.short_description, p.short_description_key()),
        own(&p.description, p.description_key()),
    ];
    let unlock_notice = notice.map(|n| UnlockNotice {
        required: n.required,
        normalized: p.normalized(n.required),
        biome: (sources.text)(&format!("biomename.{}", n.biome)).unwrap_or(n.biome.clone()),
    });
    let icon = p.icon.as_ref().and_then(|e| (sources.icon)(e));
    let portrait = p.portrait.as_ref().and_then(|e| (sources.icon)(e));
    let rep = FactionReputation {
        prefab: Arc::clone(p),
        value,
    };
    FactionView {
        unlock_notice,
        ..FactionView::from_reputation(&rep, start, texts, icon, portrait)
    }
}

fn type_name(l: &Location, content: &RoundContent, sources: &Sources<'_>) -> String {
    let name = |id: &str| (sources.text)(&format!("LocationName.{id}"));
    content
        .map
        .location_type(&l.location_type)
        .and_then(|t| t.force_type_name.as_deref())
        .and_then(name)
        .or_else(|| name(&l.location_type))
        .unwrap_or_else(|| "unknown".to_owned())
}

/// A mission entry (`tab-menu.md` §6.5): the reward and reputation lines,
/// then the description.
fn mission_entry(
    m: &Mission,
    reward: Option<Reward>,
    sim: &Simulation,
    session: &GameSession,
    content: &RoundContent,
    sources: &mut Sources<'_>,
) -> MissionEntry {
    let p = &m.prefab;
    let mut texts: Vec<String> = reward
        .iter()
        .map(|r| texts::reward_line(&content.texts, r, 0))
        .collect();
    texts.extend(
        texts::reputation_line(content, session, sim, m)
            .map(|(label, value)| (sources.colon)(&label, &value)),
    );
    texts.push(texts::description(content, &session.map, m, reward));
    let c = p.icon_color();
    // One skull adds no experience, each further one 10 % (missions.md §3.3).
    let bonus = p.difficulty.map_or(0, |d| (d - 1) * 10);
    MissionEntry {
        header: p.name_with_package(sources.text),
        package: None,
        texts,
        difficulty: p.difficulty.map_or(0, |d| d.max(0) as u32),
        icon: p
            .presentation
            .icon
            .as_ref()
            .and_then(|i| (sources.icon)(&i.element)),
        icon_color: Color::rgba(c[0], c[1], c[2], c[3]),
        difficulty_tooltip: Some(
            sources
                .t("missiondifficultyxpbonustooltip")
                .replace("[bonus]", &bonus.to_string()),
        ),
        state: None,
    }
}
