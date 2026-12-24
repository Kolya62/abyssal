// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The game screen's side of the campaign map: the map screen's model from
//! the campaign session and the round.
//!
//! Rules: `docs/specs/campaign-ui/01-campaign-map.md` §5–§7;
//! `docs/specs/missions.md` §3.6, §5.1, §9.1, §9.5.

use abyssal_core::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use abyssal_content::campaign_map::{CampaignMapContent, SUB_CLASSES, unlock_path_event};
use abyssal_content::events::EventContent;
use abyssal_content::factions::FactionPrefabs;
use abyssal_content::missions::MissionClass;
use abyssal_content::talents::stats::StatType;
use abyssal_l10n::TextStore;
use abyssal_platform::CaseInsensitiveResolver;
use abyssal_sim::Simulation;
use abyssal_ui::hud::inventory::Icon;
use abyssal_ui::hud::machines::frame::label_value;
use abyssal_ui::hud::tab_menu::rules::{ReputationTier, format_reputation};
use abyssal_ui::screens::campaign_map::{
    CampaignMapScreen, ConnectionModel, FactionModel, LocationModel, MapModel, MapState,
    MissionMark, MissionRow, News, PanelModel, RadiationModel, WayRow, depth_warning, icon,
};
use abyssal_ui::screens::main_menu::MenuTexts;
use abyssal_ui::{Color, StyleRegistry};
use abyssal_world::campaign::{leave, reputation, transition};
use abyssal_world::home_harbor::shortcuts;
use abyssal_world::map::drawing::{MapCamera, MapMemory, MissionIconMemory, NewsItem};
use abyssal_world::map::missions::{Mission, in_connection};
use abyssal_world::map::selection::{self, ListedKind};
use abyssal_world::map::{CampaignMap, Connection, Location};
use abyssal_world::missions::texts as mission_texts;
use abyssal_world::round::{RoundContent, RoundView};
use abyssal_world::session::GameSession;
use abyssal_world::store::CrewStats;
use abyssal_xml::Element;

/// Where the map's texts and pictures come from.
pub struct MapSource {
    content: Arc<CampaignMapContent>,
    factions: Arc<FactionPrefabs>,
    events: Arc<EventContent>,
    styles: Arc<StyleRegistry>,
    language: String,
    /// Location types whose outposts have a shipyard.
    shipyards: Vec<String>,
    resolve: Box<super::screen_effects::ContentResolve>,
    sizes: HashMap<PathBuf, Option<[f32; 2]>>,
}

fn color(c: [u8; 4]) -> Color {
    Color::rgba(c[0], c[1], c[2], c[3])
}

fn text(t: &TextStore, key: &str) -> Option<String> {
    t.get_pinned(key).map(abyssal_l10n::unescape)
}

/// Sprites with an already resolved path.
fn resolved(raw: &str) -> Option<PathBuf> {
    let p = Path::new(raw);
    p.is_absolute().then(|| p.to_path_buf())
}

/// The mission limit (`missions.md` §5.1) with what the crew's talents add.
pub fn mission_limit(session: &GameSession, sim: &Simulation) -> usize {
    let extra = CrewStats::of(sim).best(StatType::ExtraMissionCount) as i32;
    usize::try_from(session.settings().max_mission_count + extra).unwrap_or(0)
}

/// What every part of the model reads.
struct Here<'a> {
    round: &'a RoundView<'a>,
    session: &'a GameSession,
    content: &'a RoundContent,
    texts: &'a TextStore,
}

impl MapSource {
    /// The sources of the loaded content.
    pub fn new(content: &crate::play::Content, language: &str) -> Self {
        let outposts = &content.outposts;
        let shipyards = content
            .map
            .location_types
            .iter()
            .map(|t| &t.identifier)
            .filter(|id| {
                outposts
                    .params
                    .iter()
                    .filter(|p| {
                        p.allowed_location_types
                            .iter()
                            .any(|a| a.eq_ignore_ascii_case(id))
                    })
                    .flat_map(|p| p.npc_collections.iter().flatten())
                    .filter_map(|n| n.resolve(&outposts.npc_sets))
                    .any(|n| {
                        n.campaign_interaction_type
                            .eq_ignore_ascii_case("purchasesub")
                    })
            })
            .cloned()
            .collect();
        let root = content.install_root.clone();
        let resolver = CaseInsensitiveResolver::new();
        Self {
            resolve: Box::new(move |raw: &str| {
                resolved(raw).or_else(|| resolver.resolve(&root.join(raw)).map(|r| r.path))
            }),
            content: Arc::clone(&content.campaign_map),
            factions: Arc::clone(&content.factions),
            events: Arc::clone(&content.events),
            styles: Arc::clone(&content.styles),
            language: language.to_owned(),
            shipyards,
            sizes: HashMap::default(),
        }
    }

    /// The map's drawing content.
    pub fn content(&self) -> Arc<CampaignMapContent> {
        Arc::clone(&self.content)
    }

    /// Builds the whole model; `None` without a campaign.
    pub fn model(
        &mut self,
        round: &RoundView<'_>,
        screen: &mut CampaignMapScreen,
        texts: &TextStore,
        revision: u64,
    ) -> Option<MapModel> {
        let session = round.session.as_deref()?;
        let content = round.campaign.content.clone()?;
        let map = &session.map;
        let h = Here {
            round,
            session,
            content: &content,
            texts,
        };
        let level = &round.campaign.level;
        let displayed = leave::displayed_location(map, level, &round.campaign.available)?;
        let tile = screen.tile_width().max(1.0);
        let columns = (0..(map.width as f32 / tile).ceil() as usize)
            .map(|x| {
                content
                    .map
                    .biome_at(x as f32 * tile)
                    .and_then(|b| content.map.level.biomes.get(b))
                    .map(|b| b.identifier.clone())
                    .unwrap_or_default()
            })
            .collect();
        let locations: Vec<LocationModel> = map
            .locations
            .iter()
            .enumerate()
            .map(|(i, l)| self.location(&h, screen, i, l, displayed))
            .collect();
        let crush = match &round.campaign.content {
            Some(c) => abyssal_world::services::shipyard::next_crush_depth(round, c),
            None => leave::crush_depth(round),
        };
        let steps = transition::world_steps(
            round.campaign.duration,
            abyssal_world::campaign::TransitionKind::None,
        );
        let connections = map
            .connections
            .iter()
            .enumerate()
            .map(|(i, c)| {
                let loaded = level.data.as_ref().is_some_and(|d| {
                    c.level
                        .as_ref()
                        .is_some_and(|l| l.seed == d.seed && l.level_type == d.level_type)
                });
                self.connection(&h, i, c, loaded, crush, steps)
            })
            .collect::<Vec<_>>();
        let selected_connection = map.selected_location.and(map.selected_connection);
        let playing = displayed == map.current_location.unwrap_or(displayed)
            && selected_connection
                .and_then(|c| connections.get(c))
                .is_some_and(|c| c.loaded);
        let level_ends = level
            .data
            .as_ref()
            .filter(|d| d.level_type == abyssal_world::map::LevelType::LocationConnection)
            .and(level.start.zip(level.end))
            .map(|(a, b)| [a, b]);
        // Where the shortcut here leads.
        let per_km = self.content.look.pixels_per_km.max(1.0);
        let row = |w: shortcuts::Way| {
            let l: &LocationModel = &locations[w.to];
            let km = format!("{:.1}", w.distance / per_km);
            let far = text(texts, "kilometerformatted").unwrap_or_default();
            let color = l.faction.as_ref().map_or(Color::WHITE, |f| f.color);
            let own = w.owned.then_some(l.color);
            WayRow {
                to: w.to,
                name: l.name.clone(),
                kind: l.type_name.clone(),
                distance: far.replace("[value]", &km),
                icon: l.symbol.clone().map(|i| (i, own.unwrap_or(color))),
                color: own,
            }
        };
        let ways = shortcuts::ways(session, &content.map);
        let ways = ways.map(|w| w.into_iter().map(row).collect());
        Some(MapModel {
            revision,
            size: [map.width as f32, map.height as f32],
            columns,
            locations,
            connections,
            start: map.start_location,
            displayed: Some(displayed),
            current: map.current_location,
            selected: map.selected_location,
            selected_connection,
            level: level_ends,
            radiation: map
                .radiation
                .as_ref()
                .filter(|r| r.enabled)
                .map(|r| RadiationModel { amount: r.amount }),
            panel: map
                .selected_location
                .map(|to| self.panel(&h, displayed, to, playing))
                .unwrap_or_default(),
            can_start: false,
            teleport: session.map_memory.teleport,
            shortcuts: ways,
        })
    }

    /// The faction of a location with its reputation.
    fn faction(&mut self, h: &Here<'_>, id: &str) -> Option<FactionModel> {
        let p = Arc::clone(self.factions.get(id)?);
        let def = h.content.map.faction(id)?;
        let value = reputation::value(h.session.campaign()?, def);
        let name = p
            .name
            .as_deref()
            .and_then(|n| text(h.texts, n).or_else(|| Some(n.to_owned())))
            .or_else(|| text(h.texts, &p.name_key()))
            .unwrap_or_else(|| p.identifier.clone());
        Some(FactionModel {
            name,
            icon: self.faction_icon(p.icon.as_ref()),
            small_icon: self.faction_icon(p.icon_small.as_ref()),
            color: color(p.icon_color),
            reputation: [
                value,
                p.normalized(value),
                p.min_reputation,
                p.max_reputation,
            ],
        })
    }

    fn faction_icon(&mut self, el: Option<&Element>) -> Option<Icon> {
        super::crew::sprite_icon(el?, &*self.resolve, &mut self.sizes)
    }

    /// The formatted reputation in its colour.
    fn reputation_text(&self, h: &Here<'_>, value: f32, normalized: f32) -> String {
        let tier = ReputationTier::of(normalized);
        let name = text(h.texts, tier.key()).unwrap_or_default();
        let format = text(h.texts, "reputationformat").unwrap_or_default();
        let (style, fallback) = tier.color_style();
        let c = self.styles.color(style).unwrap_or(fallback);
        let s = format_reputation(&format, &name, value);
        format!("‖color:{},{},{}‖{s}‖end‖", c.r, c.g, c.b)
    }

    fn location(
        &mut self,
        h: &Here<'_>,
        screen: &mut CampaignMapScreen,
        i: usize,
        l: &Location,
        displayed: usize,
    ) -> LocationModel {
        let map = &h.session.map;
        let types = &h.content.map;
        let ty = types.location_type(&l.location_type);
        let critical = l.is_critically_radiated(map.radiation.as_ref());
        // Critical radiation shows another type (`campaign-map.md` §7).
        let replaced = ty
            .filter(|_| critical)
            .and_then(|t| t.replace_in_radiation.as_deref())
            .and_then(|r| types.location_type(r));
        let shown = replaced.or(ty);
        let shown_id = shown.map_or(l.location_type.as_str(), |t| &t.identifier);
        let look = self.content.location_type(&l.location_type);
        let shown_look = self.content.location_type(shown_id);
        let named = |prefix: &str, forced: Option<&str>| {
            forced
                .and_then(|f| text(h.texts, &format!("{prefix}.{f}")))
                .or_else(|| text(h.texts, &format!("{prefix}.{shown_id}")))
        };
        let description = match shown_look {
            Some(s) if replaced.is_some() && !s.description_in_radiation.is_empty() => {
                text(h.texts, &s.description_in_radiation)
            }
            Some(s) => named("LocationDescription", s.force_description.as_deref()),
            None => None,
        };
        let sizes = screen.ui().textures();
        let mut sprite = |s: Option<&abyssal_content::prefabs::sprite::SpriteDef>| {
            s.and_then(|s| icon(s, sizes))
        };
        let symbol = look.and_then(|k| {
            critical
                .then_some(k.radiation_symbol.as_ref())
                .flatten()
                .or(k.symbol.as_ref())
        });
        let symbol = sprite(symbol);
        let description_icon = sprite(shown_look.and_then(|k| k.symbol.as_ref()));
        let portrait = sprite(look.and_then(|k| k.portrait(l.portrait_id)));
        let visible = |l: &Location| -> Vec<Mission> {
            l.missions
                .available()
                .filter(|m| m.shown_in_menus())
                .cloned()
                .collect()
        };
        let name = |m: &Mission| mission_texts::header(&|k| text(h.texts, k), &m.prefab);
        let accent = |m: &Mission| self.accent(m);
        let inside: Vec<Mission> = visible(l)
            .into_iter()
            .filter(Mission::in_location)
            .collect();
        let towards: Vec<Mission> = map
            .current_location
            .filter(|c| *c == displayed && *c != i)
            .and_then(|c| map.locations.get(c))
            .map(visible)
            .unwrap_or_default()
            .into_iter()
            .filter(|m| m.locations.contains(&i))
            .collect();
        let end = map.end_locations.contains(&i);
        let population = abyssal_world::round::npcs::Population {
            replace_after: ty.map_or(0, |t| t.replace_killed_characters_after),
            threshold: ty.map_or(0.0, |t| t.insufficient_population_threshold),
        };
        LocationModel {
            name: l.display_name.clone(),
            type_name: named(
                "LocationName",
                shown.and_then(|t| t.force_type_name.as_deref()),
            )
            .unwrap_or_default(),
            description: description.unwrap_or_default(),
            description_icon,
            position: l.position,
            discovered: map.discovered.contains(&i),
            visited: map.visited.contains(&i),
            symbol,
            color: look.map_or(Color::WHITE, |k| color(k.symbol_color)),
            later_end: end && map.end_locations.first() != Some(&i),
            end,
            off_screen_indicator: look.is_some_and(|k| k.off_screen_indicator),
            type_change: l
                .last_type_change_message
                .clone()
                .filter(|m| !m.is_empty() && l.time_since_last_type_change < 3),
            missions_inside: inside.iter().map(name).collect(),
            inside_accent: inside.first().and_then(accent),
            missions_towards: towards.iter().map(name).collect(),
            missions_accent: towards.iter().chain(&inside).find_map(accent),
            low_population: population.below_threshold(l),
            type_blocked: l.type_changes_blocked(types),
            sub_tiers: self.sub_tiers(h, l),
            portrait,
            faction: l.faction.as_deref().and_then(|f| self.faction(h, f)),
            shortcut: shortcuts::marked(h.session, types, i),
            owned: l.outpost.as_ref().is_some_and(|o| o.player_owned),
        }
    }

    fn accent(&self, m: &Mission) -> Option<Color> {
        let p = &m.prefab.package;
        (!p.vanilla)
            .then(|| self.styles.parse_color(&p.accent_color).ok())
            .flatten()
    }

    /// The lines about submarines for sale (`01-campaign-map.md` §6.2).
    fn sub_tiers(&self, h: &Here<'_>, l: &Location) -> Vec<String> {
        let sells = l.has_outpost(&h.content.map, h.session.map.radiation.as_ref())
            && self
                .shipyards
                .iter()
                .any(|t| t.eq_ignore_ascii_case(&l.location_type));
        if !sells {
            return Vec::new();
        }
        let tier = |class| {
            self.content
                .highest_tier(l.biome.as_deref(), &l.location_type, class)
        };
        let line = |key: &str, tier: i32| {
            text(h.texts, &format!("advancedsub.{key}"))
                .map(|s| s.replace("[tiernumber]", &tier.to_string()))
        };
        let all = tier(None);
        let mut out = Vec::new();
        if all > 0 {
            out.extend(line("all", all));
        }
        for class in SUB_CLASSES {
            let own = tier(Some(class));
            if own > all {
                out.extend(line(class, own));
            }
        }
        out
    }

    /// The lock's tooltip (§5.5 "Locked"); `None`: no lock is drawn.
    fn lock_tooltip(&self, h: &Here<'_>, c: &Connection) -> Option<String> {
        let map = &h.session.map;
        let [a, b] = c.locations;
        let gate = map
            .locations
            .get(a)
            .filter(|l| l.is_gate_between_biomes)
            .or_else(|| map.locations.get(b))?;
        let biome = gate.level.as_ref().map_or("", |l| &l.biome);
        let plain = || text(h.texts, "LockedPathTooltip");
        let Some(event) = unlock_path_event(&self.events, biome, gate.faction.as_deref()) else {
            return plain();
        };
        let faction = if event.faction.is_empty() {
            map.current_location
                .and_then(|c| map.locations.get(c))
                .and_then(|l| l.faction.as_deref())
        } else {
            Some(event.faction.as_str())
        }?;
        let def = h.content.map.faction(faction)?;
        let prefab = self.factions.get(faction)?;
        let value = reputation::value(h.session.campaign()?, def);
        let required = event.unlock_path_reputation as f32;
        let show = |v: f32| self.reputation_text(h, v, prefab.normalized(v));
        text(h.texts, &event.unlock_path_tooltip)
            .or_else(plain)
            .map(|s| {
                s.replace("[requiredreputation]", &show(required))
                    .replace("[currentreputation]", &show(value))
            })
    }

    fn connection(
        &mut self,
        h: &Here<'_>,
        index: usize,
        c: &Connection,
        loaded: bool,
        crush: f32,
        steps: i32,
    ) -> ConnectionModel {
        let map = &h.session.map;
        let level = c.level.as_ref();
        let depth = level.and_then(|l| {
            let p = h.content.map.level_params_by_id(&l.generation_params)?;
            let spawn = p.start_position.y.max(p.end_position.y);
            let w = depth_warning(l.initial_depth, l.size[1], spawn, crush)?;
            Some((w, (l.initial_depth as f32 * 0.01) as i32, crush as i32))
        });
        let line = h
            .session
            .map_memory
            .crack_lines
            .get(index)
            .filter(|_| h.session.map_memory.crack_lines.len() == map.connections.len())
            .cloned()
            .unwrap_or_else(|| {
                let p = c
                    .locations
                    .map(|l| map.locations.get(l).map(|l| l.position));
                match p {
                    [Some(a), Some(b)] => vec![[a, b]],
                    _ => Vec::new(),
                }
            });
        let biome = level.map(|l| l.biome.as_str()).or(c.biome.as_deref());
        let mut missions: Vec<MissionMark> = in_connection(map, index)
            .into_iter()
            .filter(|m| m.prefab.presentation.on_map)
            .map(|m| self.mark(h, m, steps))
            .collect();
        // Icons of ended missions finish their way (§5.6).
        for icon in &h.session.map_memory.mission_icons {
            let here = map.connection_between(icon.locations[0], icon.locations[1]);
            if icon.locations[0] == icon.locations[1] || here != Some(index) {
                continue;
            }
            let known =
                |m: &MissionMark| m.mission == icon.mission && m.locations == icon.locations;
            if missions.iter().any(known) {
                continue;
            }
            if let Some(p) = h.content.map.missions.get(&icon.mission) {
                let mut gone = Mission::new(p, icon.locations);
                gone.steps_since_unlocked = icon.steps;
                missions.push(MissionMark {
                    ended: true,
                    ..self.mark(h, &gone, steps)
                });
            }
        }
        ConnectionModel {
            ends: c.locations,
            passed: c.passed,
            locked: c.locked,
            lock_tooltip: c.locked.then(|| self.lock_tooltip(h, c)).flatten(),
            line,
            loaded,
            has_level: level.is_some(),
            beacon: level
                .filter(|l| l.has_beacon_station)
                .map(|l| l.is_beacon_active),
            hunting_grounds: level.is_some_and(|l| l.has_hunting_grounds),
            depth,
            missions,
            biome: biome
                .and_then(|b| text(h.texts, &format!("biomename.{b}")))
                .unwrap_or_default(),
            difficulty: level.map_or(c.difficulty, |l| l.difficulty),
        }
    }

    fn mark(&mut self, h: &Here<'_>, m: &Mission, steps: i32) -> MissionMark {
        let icon = m.prefab.presentation.map_icon.as_ref();
        let limit = m.prefab.time_limit;
        let left = (limit >= 0).then(|| {
            // Later legs of a longer way take the limit again (§3.6).
            let legs = m
                .path
                .iter()
                .position(|l| *l == m.locations[1])
                .map_or(0, |i| m.path.len() - 1 - i) as i32;
            (limit - m.steps_since_unlocked).max(0) + limit * legs
        });
        MissionMark {
            mission: m.prefab.identifier.clone(),
            locations: m.locations,
            name: mission_texts::name(&|k| text(h.texts, k), &m.prefab),
            destination: h
                .session
                .map
                .locations
                .get(m.destination())
                .map(|l| l.display_name.clone())
                .unwrap_or_default(),
            icon: icon.and_then(|i| {
                super::crew::sprite_icon(&i.sprite.element, &resolved, &mut self.sizes)
            }),
            color: match icon.and_then(|i| i.sprite.color).map(color) {
                Some(c) if c != Color::WHITE => c,
                own => self.encounter_faction(m).or(own).unwrap_or(Color::WHITE),
            },
            ended: false,
            scale: icon.map_or(0.5, |i| i.scale),
            rotate: icon.is_some_and(|i| i.rotate),
            pulsate: icon.is_some_and(|i| i.pulsate),
            moves_to: (limit >= 0).then(|| {
                let done = (m.steps_since_unlocked.max(0) + steps) as f32;
                // Without a limit to run out it stays where it is.
                if limit == 0 {
                    0.0
                } else {
                    (done / limit as f32).min(1.0)
                }
            }),
            arrives_in: left
                .filter(|_| m.prefab.presentation.arrival_time)
                .map(|n| (n - steps).max(0)),
        }
    }

    /// The colour of the faction a submarine encounter belongs to.
    fn encounter_faction(&self, m: &Mission) -> Option<Color> {
        if m.prefab.class != Some(MissionClass::SubmarineEncounter) {
            return None;
        }
        let faction = m.prefab.element.attr("faction")?;
        Some(color(self.factions.get(faction)?.icon_color))
    }

    /// The destination's missions (§7.2) and their count.
    fn panel(&mut self, h: &Here<'_>, here: usize, to: usize, playing: bool) -> PanelModel {
        let map: &CampaignMap = &h.session.map;
        let max = mission_limit(h.session, h.round.sim);
        let missions = selection::listed(map, here, to)
            .into_iter()
            .filter_map(|(r, kind)| {
                let m = selection::mission(map, r)?;
                let accent = self.accent(m);
                let reward = mission_texts::reward(h.round, m);
                let reputation =
                    mission_texts::reputation_line(h.content, h.session, h.round.sim, m)
                        .map(|(label, value)| label_value(&label, &value, &self.language));
                let mut texts = Vec::new();
                texts.extend(
                    reward
                        .as_ref()
                        .map(|r| mission_texts::reward_line(&h.content.texts, r, 0)),
                );
                texts.extend(reputation);
                texts.push(mission_texts::description(h.content, map, m, reward));
                texts.retain(|t| !t.trim().is_empty());
                let difficulty = m.prefab.difficulty.unwrap_or(0).max(0);
                // One skull adds no experience, each further one 10 %
                // (missions.md §3.3).
                let bonus = ((difficulty - 1).clamp(0, 3) * 10).to_string();
                Some(MissionRow {
                    id: (r.location, r.index),
                    name: mission_texts::name(&|k| text(h.texts, k), &m.prefab),
                    package: accent.map(|c| (m.prefab.package.name.clone(), c)),
                    ticked: (kind == ListedKind::Main).then_some(m.selected),
                    next_location: kind == ListedKind::NextLocation,
                    difficulty: difficulty as u32,
                    difficulty_tooltip: text(h.texts, "missiondifficultyxpbonustooltip")
                        .unwrap_or_default()
                        .replace("[bonus]", &bonus),
                    texts,
                })
            })
            .collect();
        PanelModel {
            missions,
            count: selection::selected_count(map, to, true),
            max,
            full: selection::selected_count(map, to, false) >= max,
            playing,
        }
    }
}

/// Continues the map screen from the session's memory.
pub fn restore(screen: &mut CampaignMapScreen, memory: &mut MapMemory) {
    screen.set_state(MapState {
        camera: memory
            .camera
            .map(|c| (c.offset, c.zoom, c.target_zoom, c.indicator)),
        news: memory
            .news
            .iter()
            .map(|n| News {
                text: n.text.clone(),
                location: n.location,
                offset: n.offset,
                times_shown: n.times_shown,
            })
            .collect(),
        mission_icons: memory
            .mission_icons
            .iter()
            .map(|m| (m.mission.clone(), m.locations, m.position))
            .collect(),
        radiation: memory.radiation_shown,
    });
    screen.follow(memory.moves.drain(..));
}

/// Remembers the map screen's state in the session.
pub fn remember(screen: &CampaignMapScreen, memory: &mut MapMemory) {
    let s = screen.state();
    memory.camera = s
        .camera
        .map(|(offset, zoom, target_zoom, indicator)| MapCamera {
            offset,
            zoom,
            target_zoom,
            indicator,
        });
    memory.news = s
        .news
        .into_iter()
        .map(|n| NewsItem {
            text: n.text,
            location: n.location,
            offset: n.offset,
            times_shown: n.times_shown,
        })
        .collect();
    let before = std::mem::take(&mut memory.mission_icons);
    memory.mission_icons = s
        .mission_icons
        .into_iter()
        .map(|(mission, locations, position)| MissionIconMemory {
            steps: before
                .iter()
                .find(|b| b.mission == mission && b.locations == locations)
                .map_or(0, |b| b.steps),
            mission,
            locations,
            position,
        })
        .collect();
    memory.radiation_shown = s.radiation;
}

/// The map screen's texts: the game's and Abyssal's own.
pub struct MapTexts<'a> {
    /// Game texts.
    pub game: &'a TextStore,
    /// Own texts.
    pub own: &'a abyssal_l10n::fluent::Localizer,
}

impl MenuTexts for MapTexts<'_> {
    fn game(&self, key: &str) -> String {
        text(self.game, key).unwrap_or_else(|| key.to_owned())
    }

    fn own(&self, key: &str, args: &[(&str, &str)]) -> String {
        self.own.tr_args(key, args)
    }

    fn game_opt(&self, key: &str) -> Option<String> {
        text(self.game, key)
    }
}

#[cfg(test)]
#[path = "campaign_map_tests.rs"]
mod tests;
