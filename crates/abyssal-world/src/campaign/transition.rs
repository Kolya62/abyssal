// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Level exits, the leaving submarine, the available transition, the
//! end-round button and the map effects of a transition.
//!
//! Rules: `docs/specs/round-flow.md` §7.4–§7.6, §8 step 8;
//! `docs/specs/campaign-map.md` §10.2–§10.3.

use abyssal_core::random::{GameRng, random_index};

use crate::map::{CampaignMap, LevelData, LevelType, MapContent};

/// The transition kinds (round-flow §1, `campaign-map.md` §10.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum TransitionKind {
    /// No transition.
    #[default]
    None,
    /// Leave the current location along the selected connection.
    Leave,
    /// Enter the end location's outpost.
    Next,
    /// Return to the current location's outpost.
    Back,
    /// Return towards an empty current location.
    BackEmpty,
    /// Arrive at an empty end location.
    NextEmpty,
    /// Teleport.
    Teleport,
    /// Save and reload the same location (debug).
    Same,
    /// Campaign end.
    End,
}

impl TransitionKind {
    /// All, in the order of their numbers in messages.
    pub const ALL: [Self; 9] = [
        Self::None,
        Self::Leave,
        Self::Next,
        Self::Back,
        Self::BackEmpty,
        Self::NextEmpty,
        Self::Teleport,
        Self::Same,
        Self::End,
    ];

    /// Its number in messages.
    #[must_use]
    pub fn number(self) -> u8 {
        let at = Self::ALL.iter().position(|k| *k == self);
        at.and_then(|i| u8::try_from(i).ok()).unwrap_or(0)
    }

    /// The transition with this number.
    #[must_use]
    pub fn of_number(number: u8) -> Self {
        { Self::ALL.get(usize::from(number)).copied() }.unwrap_or_default()
    }

    /// The original's name (logs).
    pub fn name(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::Leave => "LeaveLocation",
            Self::Next => "ProgressToNextLocation",
            Self::Back => "ReturnToPreviousLocation",
            Self::BackEmpty => "ReturnToPreviousEmptyLocation",
            Self::NextEmpty => "ProgressToNextEmptyLocation",
            Self::Teleport => "TeleportToLocation",
            Self::Same => "SaveAndReloadSameLocation",
            Self::End => "End",
        }
    }

    /// Progresses to a next location (at least one world step, passed
    /// levels + 1).
    pub fn progresses(self) -> bool {
        matches!(self, Self::Next | Self::NextEmpty)
    }
}

// Matches original behaviour: exit distance (round-flow §7.4).
/// A sub is at an exit within this distance (px).
pub const EXIT_DISTANCE: f32 = 6000.0;

/// An `ExitPoint` waypoint of an outpost in world space.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ExitPoint {
    /// World position.
    pub position: [f32; 2],
    /// `exitpointsize` (0 = a point).
    pub size: [f32; 2],
}

/// A world rectangle, y-up: `y` is the top edge.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct WorldRect {
    /// Left.
    pub x: f32,
    /// Top.
    pub y: f32,
    /// Width.
    pub w: f32,
    /// Height.
    pub h: f32,
}

impl WorldRect {
    fn contains_strict(&self, p: [f32; 2]) -> bool {
        p[0] > self.x && p[0] < self.x + self.w && p[1] < self.y && p[1] > self.y - self.h
    }

    fn overlaps(&self, o: &WorldRect) -> bool {
        self.x <= o.x + o.w
            && o.x <= self.x + self.w
            && self.y - self.h <= o.y
            && o.y - o.h <= self.y
    }
}

/// What the exit rules need to know about a loaded submarine.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SubFacts {
    /// Of type outpost or outpost module.
    pub outpost: bool,
    /// Of type player.
    pub player: bool,
    /// Team 1.
    pub team1: bool,
    /// A shuttle.
    pub shuttle: bool,
    /// Above the level (hidden or despawned).
    pub above_level: bool,
    /// World position.
    pub position: [f32; 2],
    /// Docked borders in world space.
    pub borders: WorldRect,
    /// Directly docked subs.
    pub docked_to: Vec<usize>,
    /// Its parent (linked subs) is an outpost.
    pub belongs_to_outpost: bool,
}

/// The exit facts of a round.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ExitInput {
    /// An outpost level (else a connection level).
    pub outpost_level: bool,
    /// The level's start outpost.
    pub start_outpost: Option<usize>,
    /// The level's end outpost.
    pub end_outpost: Option<usize>,
    /// The level's start exit position.
    pub start_exit: [f32; 2],
    /// The level's end exit position.
    pub end_exit: [f32; 2],
    /// Exit points of the start outpost.
    pub start_exit_points: Vec<ExitPoint>,
    /// Exit points of the end outpost.
    pub end_exit_points: Vec<ExitPoint>,
    /// The main submarine.
    pub main: usize,
    /// Every loaded submarine.
    pub subs: Vec<SubFacts>,
    /// The submarine each leaving player is in (single player: the
    /// controlled character when alive).
    pub players: Vec<Option<usize>>,
}

impl ExitInput {
    fn dist2(a: [f32; 2], b: [f32; 2]) -> f32 {
        (a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)
    }

    fn exit_point_test(&self, sub: usize, points: &[ExitPoint]) -> bool {
        let Some(s) = self.subs.get(sub) else {
            return false;
        };
        points.iter().any(|p| {
            if p.size[0] != 0.0 || p.size[1] != 0.0 {
                let r = WorldRect {
                    x: p.position[0] - p.size[0] / 2.0,
                    y: p.position[1] + p.size[1] / 2.0,
                    w: p.size[0],
                    h: p.size[1],
                };
                s.borders.overlaps(&r)
            } else {
                s.borders.contains_strict(p.position)
            }
        })
    }

    fn distance_test(&self, sub: usize, exit: [f32; 2]) -> bool {
        self.subs
            .get(sub)
            .is_some_and(|s| Self::dist2(s.position, exit) < EXIT_DISTANCE * EXIT_DISTANCE)
    }

    fn docked(&self, a: usize, b: usize) -> bool {
        self.subs.get(a).is_some_and(|s| s.docked_to.contains(&b))
    }

    /// The sub is at the start exit (§7.4).
    pub fn at_start_exit(&self, sub: usize) -> bool {
        match self.start_outpost {
            Some(o) if self.docked(sub, o) => true,
            Some(_) if !self.start_exit_points.is_empty() => {
                self.exit_point_test(sub, &self.start_exit_points)
            }
            _ => self.distance_test(sub, self.start_exit),
        }
    }

    /// The sub is at the end exit (§7.4).
    pub fn at_end_exit(&self, sub: usize) -> bool {
        match self.end_outpost {
            Some(o) if self.docked(sub, o) => true,
            Some(_) if !self.end_exit_points.is_empty() => {
                self.exit_point_test(sub, &self.end_exit_points)
            }
            Some(_) => self.distance_test(sub, self.end_exit),
            None if self.outpost_level && self.start_outpost.is_some() => {
                !self.start_exit_points.is_empty()
                    && self.exit_point_test(sub, &self.start_exit_points)
            }
            None => self.distance_test(sub, self.end_exit),
        }
    }

    /// The closest sub to a position (§7.4.1).
    pub fn closest_sub(&self, position: [f32; 2]) -> Option<usize> {
        let mut best: Option<(usize, f32)> = None;
        for (i, s) in self.subs.iter().enumerate() {
            if s.outpost || s.above_level || s.shuttle || !s.team1 {
                continue;
            }
            let d = Self::dist2(s.position, position);
            if best.is_none_or(|(_, b)| d < b) {
                best = Some((i, d));
            }
        }
        best.map(|(i, _)| i)
    }

    fn player_inside(&self, sub: usize) -> bool {
        self.players.contains(&Some(sub))
    }

    /// A start/end candidate for a connection level with an outpost at
    /// that end.
    fn docked_candidate(&self, outpost: usize, at_exit: impl Fn(usize) -> bool) -> Option<usize> {
        let docked = self
            .subs
            .iter()
            .enumerate()
            .find(|(i, s)| {
                *i != outpost
                    && !s.shuttle
                    && s.team1
                    && !s.outpost
                    && s.docked_to.contains(&outpost)
            })
            .map(|(i, _)| i);
        if let Some(d) = docked {
            return Some(d);
        }
        if self.player_inside(outpost) {
            let pos = self.subs.get(outpost)?.position;
            return self.closest_sub(pos).filter(|&c| at_exit(c));
        }
        None
    }

    fn normalise(&self, c: Option<usize>) -> Option<usize> {
        c.map(|c| {
            if c != self.main && self.docked(c, self.main) {
                self.main
            } else {
                c
            }
        })
    }

    fn players_at(&self, candidate: Option<usize>, at: bool, outpost: Option<usize>) -> usize {
        let Some(c) = candidate.filter(|_| at) else {
            return 0;
        };
        self.players
            .iter()
            .filter(|p| p.is_some_and(|s| s == c || self.docked(s, c) || Some(s) == outpost))
            .count()
    }

    /// The leaving sub (§7.4).
    pub fn leaving_sub(&self) -> Option<usize> {
        if self.subs.is_empty() {
            return None;
        }
        if self.outpost_level {
            return Some(self.main);
        }
        let start = match self.start_outpost {
            None => self.closest_sub(self.start_exit),
            Some(o) => self.docked_candidate(o, |c| self.at_start_exit(c)),
        };
        let end = match self.end_outpost {
            Some(o) if !self.end_exit_points.is_empty() => {
                let pos = self.subs.get(o).map(|s| s.position);
                pos.and_then(|p| self.closest_sub(p))
                    .filter(|&c| self.at_end_exit(c))
            }
            None => self.closest_sub(self.end_exit),
            Some(o) => self.docked_candidate(o, |c| self.at_end_exit(c)),
        };
        let start = self.normalise(start);
        let end = self.normalise(end);
        let at_start = start.is_some_and(|s| self.at_start_exit(s));
        let at_end = end.is_some_and(|s| self.at_end_exit(s));
        let n_start = self.players_at(start, at_start, self.start_outpost);
        let n_end = self.players_at(end, at_end, self.end_outpost);
        if n_start == 0 && n_end == 0 {
            return None;
        }
        if n_start > n_end { start } else { end }
    }

    /// Subs that would be left behind by `leaving` (§7.4).
    pub fn left_behind(&self, leaving: usize) -> Vec<usize> {
        let l_end = self.at_end_exit(leaving);
        let l_start = self.at_start_exit(leaving);
        let lp = self.subs.get(leaving).map_or([0.0; 2], |s| s.position);
        self.subs
            .iter()
            .enumerate()
            .filter(|(i, s)| {
                *i != leaving
                    && !self.docked(leaving, *i)
                    && s.player
                    && s.team1
                    && !s.shuttle
                    && !s.belongs_to_outpost
            })
            .filter(|(i, s)| {
                if self.outpost_level {
                    Self::dist2(s.position, lp) > EXIT_DISTANCE * EXIT_DISTANCE
                } else if l_end {
                    self.at_end_exit(*i) != l_end
                } else {
                    self.at_start_exit(*i) != l_start
                }
            })
            .map(|(i, _)| i)
            .collect()
    }
}

/// The level the round runs and its ends (`campaign-map.md` §5.4).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LoadedLevel {
    /// The loaded level's data.
    pub data: Option<LevelData>,
    /// The level's start location (the current location).
    pub start: Option<usize>,
    /// The level's end location.
    pub end: Option<usize>,
    /// The level has a start outpost.
    pub has_start_outpost: bool,
    /// The level has an end outpost.
    pub has_end_outpost: bool,
}

/// The available transition with its next level (§7.5).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Available {
    /// The kind.
    pub kind: TransitionKind,
    /// The next level (none → no transition can start).
    pub next: Option<LevelData>,
    /// The leaving sub.
    pub leaving: Option<usize>,
    /// The leaving sub is at the start exit.
    pub at_start: bool,
    /// The leaving sub is at the end exit.
    pub at_end: bool,
}

fn has_outpost(map: &CampaignMap, content: &MapContent, loc: Option<usize>) -> bool {
    loc.and_then(|l| map.locations.get(l))
        .is_some_and(|l| l.has_outpost(content, map.radiation.as_ref()))
}

/// The available transition (§7.5; the original's `GetAvailableTransition`).
pub fn available(
    map: &CampaignMap,
    content: &MapContent,
    level: &LoadedLevel,
    exits: &ExitInput,
    teleport_to: Option<usize>,
) -> Available {
    let Some(data) = &level.data else {
        return Available::default();
    };
    let Some(leaving) = exits.leaving_sub() else {
        return Available::default();
    };
    let at_start = exits.at_start_exit(leaving);
    let at_end = exits.at_end_exit(leaving);
    let mut out = Available {
        leaving: Some(leaving),
        at_start,
        at_end,
        ..Available::default()
    };
    if let Some(t) = teleport_to {
        out.kind = TransitionKind::Teleport;
        out.next = map.locations.get(t).and_then(|l| l.level.clone());
        return out;
    }
    if exits.left_behind(leaving).contains(&exits.main) {
        return out;
    }
    let selected_connection = map.selected_connection.and_then(|c| map.connections.get(c));
    match data.level_type {
        LevelType::LocationConnection => {
            if at_end {
                if has_outpost(map, content, level.end) && level.has_end_outpost {
                    out.kind = TransitionKind::Next;
                    out.next = level
                        .end
                        .and_then(|e| map.locations.get(e))
                        .and_then(|l| l.level.clone());
                } else {
                    out.kind = TransitionKind::NextEmpty;
                    out.next = selected_connection.and_then(|c| c.level.clone());
                }
            } else if at_start {
                let current_outpost = has_outpost(map, content, map.current_location);
                if current_outpost && level.has_start_outpost {
                    out.kind = TransitionKind::Back;
                    out.next = map
                        .current_location
                        .and_then(|c| map.locations.get(c))
                        .and_then(|l| l.level.clone());
                } else if map.selected_location.is_some()
                    && map.selected_location != map.current_location
                    && !current_outpost
                    && selected_connection
                        .is_some_and(|c| c.level.as_ref().is_some_and(|l| l.seed != data.seed))
                {
                    out.kind = TransitionKind::Leave;
                    out.next = selected_connection.and_then(|c| c.level.clone());
                } else {
                    out.kind = TransitionKind::BackEmpty;
                    out.next = selected_connection.and_then(|c| c.level.clone());
                }
            }
        }
        LevelType::Outpost => {
            let end_index = map
                .current_location
                .and_then(|c| map.end_locations.iter().position(|&e| e == c));
            match end_index {
                Some(i) if i + 1 == map.end_locations.len() => {
                    out.kind = TransitionKind::End;
                    out.next = map
                        .start_location
                        .and_then(|s| map.locations.get(s))
                        .and_then(|l| l.level.clone());
                }
                Some(i) if at_end => {
                    out.kind = TransitionKind::Next;
                    out.next = map
                        .end_locations
                        .get(i + 1)
                        .and_then(|&e| map.locations.get(e))
                        .and_then(|l| l.level.clone());
                }
                Some(_) => {}
                None => {
                    out.next = map
                        .selected_location
                        .and(selected_connection)
                        .and_then(|c| c.level.clone());
                    if out.next.is_some() {
                        out.kind = TransitionKind::Leave;
                    }
                }
            }
        }
    }
    out
}

/// The end-round button's label (§7.6): the text key and the location
/// whose name fills `[locationname]`; `None` = hidden.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ButtonLabel {
    /// Text key (`EnterLocation`, `EnterEmptyLocation`, `LeaveLocation`).
    pub key: &'static str,
    /// The location.
    pub location: Option<usize>,
}

/// What decides the button besides the transition (§7.6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ButtonFacts {
    /// The leaving sub is docked to the end outpost.
    pub docked_to_end: bool,
    /// The leaving sub is docked to the start outpost.
    pub docked_to_start: bool,
    /// The level is in the end biome.
    pub end_biome: bool,
    /// The controlled character is in a friendly sub or an airlock hull.
    pub in_friendly_sub_or_airlock: bool,
}

/// The end-round button label (§7.6 table).
pub fn button_label(
    available: &Available,
    level: &LoadedLevel,
    outpost_level: bool,
    facts: ButtonFacts,
) -> Option<ButtonLabel> {
    match available.kind {
        TransitionKind::Next | TransitionKind::NextEmpty if !facts.docked_to_end => {
            Some(ButtonLabel {
                key: if available.kind == TransitionKind::Next {
                    "EnterLocation"
                } else {
                    "EnterEmptyLocation"
                },
                location: level.end,
            })
        }
        TransitionKind::Leave => Some(ButtonLabel {
            key: "LeaveLocation",
            location: level.start,
        }),
        TransitionKind::Back | TransitionKind::BackEmpty if !facts.docked_to_start => {
            Some(ButtonLabel {
                key: if available.kind == TransitionKind::Back {
                    "EnterLocation"
                } else {
                    "EnterEmptyLocation"
                },
                location: level.start,
            })
        }
        TransitionKind::None
            if outpost_level && !facts.end_biome && facts.in_friendly_sub_or_airlock =>
        {
            Some(ButtonLabel {
                key: "LeaveLocation",
                location: level.start,
            })
        }
        _ => None,
    }
}

/// The map effects of a transition (`campaign-map.md` §10.3, round-flow §8
/// step 8). Returns false for *none* (the coroutine's error).
pub fn apply_map_effects(
    map: &mut CampaignMap,
    kind: TransitionKind,
    level: &LoadedLevel,
    teleport_to: Option<usize>,
    metadata: &mut abyssal_formats::save::session::Metadata,
) -> bool {
    match kind {
        TransitionKind::None => return false,
        TransitionKind::Back => {
            if let Some(c) = map.current_location {
                map.visit(c, true, true, false);
            }
            map.selected_location = None;
            map.selected_connection = None;
        }
        TransitionKind::Next => move_to_next(map, level, false, metadata),
        TransitionKind::NextEmpty => {
            if let Some(c) = map.current_location {
                map.visit(c, true, true, false);
            }
        }
        TransitionKind::Teleport => {
            if let Some(t) = teleport_to {
                select_location(map, t);
                move_to_next(map, level, true, metadata);
            }
        }
        TransitionKind::End
        | TransitionKind::Leave
        | TransitionKind::BackEmpty
        | TransitionKind::Same => {}
    }
    true
}

/// Selects a destination (`campaign-map.md` §10.1): the connection between
/// the current location and `location`.
pub fn select_location(map: &mut CampaignMap, location: usize) {
    let Some(cur) = map.current_location else {
        map.selected_location = Some(location);
        map.selected_connection = None;
        return;
    };
    map.selected_location = Some(location);
    map.selected_connection = map.connection_between(cur, location);
}

/// Selects a destination seen from `from` (mid-round the map shows the
/// level's end location after a progress to an empty location,
/// `campaign-map.md` §10.1 "the displayed location").
pub fn select_from(map: &mut CampaignMap, from: usize, location: usize) {
    map.selected_location = Some(location);
    map.selected_connection = map.connection_between(from, location);
}

/// Selects some neighbour of the current location, one nobody has seen if
/// there is any (`net-campaign.md` §4: a server does not stay without a
/// destination).
pub fn select_random(map: &mut CampaignMap, rng: &mut impl GameRng) {
    let Some(here) = { map.current_location }.and_then(|l| map.locations.get(l)) else {
        return;
    };
    let current = map.current_location.unwrap_or(0);
    let open: Vec<usize> = { here.connections.iter() }
        .filter_map(|&c| map.connections.get(c))
        .filter(|c| !c.locked)
        .map(|c| c.other(current))
        .collect();
    let unseen: Vec<usize> = { open.iter().copied() }
        .filter(|l| !map.discovered.contains(l))
        .collect();
    let list = if unseen.is_empty() { open } else { unseen };
    if let Some(i) = random_index(rng, list.len()) {
        select_location(map, list[i]);
    }
}

/// Clears the destination (selection by index −1).
pub fn clear_selection(map: &mut CampaignMap) {
    map.selected_location = None;
    map.selected_connection = None;
}

/// Set location (`campaign-map.md` §10.3): discover it; mark the connection
/// between the old and new current location passed. Stores are created by
/// the caller (store content).
pub fn set_location(map: &mut CampaignMap, location: Option<usize>) {
    let Some(new) = location else {
        map.current_location = None;
        return;
    };
    let old = map.current_location;
    map.current_location = Some(new);
    map.discover(new);
    if let Some(old) = old.filter(|o| *o != new)
        && let Some(c) = map.connection_between(old, new)
        && let Some(conn) = map.connections.get_mut(c)
    {
        conn.passed = true;
    }
}

/// Move to the next location (`campaign-map.md` §10.3). `directly`: a
/// connection to it is not needed (teleports).
fn move_to_next(
    map: &mut CampaignMap,
    level: &LoadedLevel,
    directly: bool,
    metadata: &mut abyssal_formats::save::session::Metadata,
) {
    use abyssal_formats::save::session::MetaValue;
    if map.selected_location.is_none()
        && let Some(end) = level.end
    {
        select_location(map, end);
    }
    let at_end_location = map
        .current_location
        .is_some_and(|c| map.end_locations.contains(&c));
    if map.selected_connection.is_none() && !at_end_location && !directly {
        tracing::error!("cannot move to the next location: no connection selected");
        return;
    }
    if map.selected_location.is_none()
        && let Some(i) = map
            .current_location
            .and_then(|c| map.end_locations.iter().position(|&e| e == c))
    {
        let next = map.end_locations.get(i + 1).copied().or(map.start_location);
        map.selected_location = next;
    }
    if let Some(c) = map.selected_connection
        && let Some(conn) = map.connections.get_mut(c)
    {
        conn.passed = true;
    }
    let Some(sel) = map.selected_location else {
        return;
    };
    map.current_location = Some(sel);
    map.discover(sel);
    map.visit(sel, true, true, false);
    map.selected_location = None;
    // The selected connection stays set, as in the original (the next
    // round's level is passed explicitly; the save writes only the
    // selected location).
    if let Some(l) = map.locations.get(sel) {
        // The name is an identifier, or the display text when the name
        // identifier is empty; biome and type are identifiers ("null" when
        // missing).
        let name = if l.name_identifier.is_empty() {
            MetaValue::String(l.display_name.clone())
        } else {
            MetaValue::Identifier(l.name_identifier.clone())
        };
        metadata.set("campaign.location.id", MetaValue::Int(sel as i32));
        metadata.set("campaign.location.name", name);
        metadata.set(
            "campaign.location.biome",
            MetaValue::Identifier(l.biome.clone().unwrap_or_else(|| "null".to_owned())),
        );
        metadata.set(
            "campaign.location.type",
            MetaValue::Identifier(l.location_type.clone()),
        );
    }
}

/// World steps of a round (`campaign-map.md` §10.4): floor(min(max(
/// duration ÷ 600 s, 1 if progressing), 5)).
pub fn world_steps(round_duration: f32, kind: TransitionKind) -> i32 {
    // Matches original behaviour: one step per 10 minutes, at most 5.
    let mut steps = round_duration / 600.0;
    if kind.progresses() {
        steps = steps.max(1.0);
    }
    steps.min(5.0).floor() as i32
}
