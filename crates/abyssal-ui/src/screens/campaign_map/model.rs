// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What the client tells the map screen, and what the screen asks for.
//! Names and descriptions are already in the player's language.
//!
//! Rules: `docs/specs/campaign-ui/01-campaign-map.md` §1, §5–§7.

use crate::color::Color;
use crate::hud::inventory::Icon;

use super::ticker::News;

/// The faction of a location.
#[derive(Debug, Clone, PartialEq)]
pub struct FactionModel {
    /// Name.
    pub name: String,
    /// Icon (the overlay's corner).
    pub icon: Option<Icon>,
    /// Small icon (on the map), else the icon.
    pub small_icon: Option<Icon>,
    /// Icon colour.
    pub color: Color,
    /// Reputation: value, normalised value, minimum, maximum.
    pub reputation: [f32; 4],
}

/// A location.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LocationModel {
    /// Display name.
    pub name: String,
    /// Name of the displayed type.
    pub type_name: String,
    /// Description of the displayed type.
    pub description: String,
    /// Symbol of the displayed type (beside the description).
    pub description_icon: Option<Icon>,
    /// Map position.
    pub position: [f32; 2],
    /// Discovered.
    pub discovered: bool,
    /// Visited.
    pub visited: bool,
    /// The symbol drawn on the map (critical radiation considered).
    pub symbol: Option<Icon>,
    /// The type's symbol colour.
    pub color: Color,
    /// The controlling faction.
    pub faction: Option<FactionModel>,
    /// Not drawn: an end location after the first.
    pub later_end: bool,
    /// An end location.
    pub end: bool,
    /// The type asks for an indicator while off-screen.
    pub off_screen_indicator: bool,
    /// The message of a recent type change.
    pub type_change: Option<String>,
    /// Names of the visible missions that take place here.
    pub missions_inside: Vec<String>,
    /// Accent colour of the first of them from a mod.
    pub inside_accent: Option<Color>,
    /// Names of the current location's missions towards here (filled only
    /// while the party is at the current location).
    pub missions_towards: Vec<String>,
    /// Accent colour of the first of all these missions from a mod.
    pub missions_accent: Option<Color>,
    /// Too few people live here.
    pub low_population: bool,
    /// Nothing can change the type now (hides the overlay's warning).
    pub type_blocked: bool,
    /// Lines about the submarines for sale.
    pub sub_tiers: Vec<String>,
    /// The type's portrait.
    pub portrait: Option<Icon>,
    /// It is known that a shortcut ends here (Home & Harbor).
    pub shortcut: bool,
    /// Its outpost is the player's.
    pub owned: bool,
}

/// Why a connection warns about the depth.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DepthWarning {
    /// The level starts below the crush depth.
    High,
    /// The level reaches it.
    Low,
}

/// Compares a level's depth with a submarine's crush depth in metres
/// (§5.5). `initial` and `height` are the level's in display units,
/// `spawn` the deeper of its start and end, as a fraction from the top.
pub fn depth_warning(initial: i32, height: i32, spawn: f32, crush: f32) -> Option<DepthWarning> {
    let at = initial as f32 + height as f32 * spawn;
    if at * 0.01 > crush {
        Some(DepthWarning::High)
    } else if (at + height as f32) * 0.01 > crush {
        Some(DepthWarning::Low)
    } else {
        None
    }
}

/// A mission shown on a connection (§5.6).
#[derive(Debug, Clone, PartialEq)]
pub struct MissionMark {
    /// Mission identifier.
    pub mission: String,
    /// The mission's locations.
    pub locations: [usize; 2],
    /// Name.
    pub name: String,
    /// Name of its final destination.
    pub destination: String,
    /// `MapIcon` (`None`: the map's own mission icon).
    pub icon: Option<Icon>,
    /// Icon colour.
    pub color: Color,
    /// Icon scale.
    pub scale: f32,
    /// The icon turns with its direction (else an arrow shows it).
    pub rotate: bool,
    /// It also has an indicator while off-screen.
    pub pulsate: bool,
    /// How far it moves (0–1) when it has a time limit.
    pub moves_to: Option<f32>,
    /// World steps until it arrives, when that is shown.
    pub arrives_in: Option<i32>,
    /// The mission is over; its icon goes when it has arrived.
    pub ended: bool,
}

/// A connection between two locations.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ConnectionModel {
    /// Both locations.
    pub ends: [usize; 2],
    /// Passed by the party.
    pub passed: bool,
    /// Locked.
    pub locked: bool,
    /// Tooltip of the lock (`None`: the lock is not drawn, §5.5).
    pub lock_tooltip: Option<String>,
    /// Segments of its line, first to second location.
    pub line: Vec<[[f32; 2]; 2]>,
    /// The loaded level is this connection's.
    pub loaded: bool,
    /// Has level data.
    pub has_level: bool,
    /// Has a beacon station: is it active?
    pub beacon: Option<bool>,
    /// Hunting grounds.
    pub hunting_grounds: bool,
    /// Depth warning, with the level's initial depth and the submarine's
    /// crush depth in metres.
    pub depth: Option<(DepthWarning, i32, i32)>,
    /// Missions on it.
    pub missions: Vec<MissionMark>,
    /// Biome name.
    pub biome: String,
    /// Level difficulty.
    pub difficulty: f32,
}

/// The front of the Jovian radiation (§5.3).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RadiationModel {
    /// How far it reaches in map units.
    pub amount: f32,
}

/// An entry of the mission list (§7.2).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MissionRow {
    /// Names the mission in [`MapAction::Tick`]: the location that offers
    /// it and its index there.
    pub id: (usize, usize),
    /// Name.
    pub name: String,
    /// `[package]` with its accent colour (mods).
    pub package: Option<(String, Color)>,
    /// Can be ticked: is it?
    pub ticked: Option<bool>,
    /// It takes place inside the destination.
    pub next_location: bool,
    /// Skulls (0: none).
    pub difficulty: u32,
    /// Tooltip of the skulls.
    pub difficulty_tooltip: String,
    /// Reward, reputation and description, without empty ones.
    pub texts: Vec<String>,
}

/// The location panel (§7).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PanelModel {
    /// Missions, in list order. Unless one of them is not inside the
    /// destination, the list starts with "no mission".
    pub missions: Vec<MissionRow>,
    /// Selected missions towards the destination that are not in the round.
    pub count: usize,
    /// The mission limit.
    pub max: usize,
    /// The limit is reached.
    pub full: bool,
    /// The level of the connection is being played: no Start button, and
    /// the list does not react.
    pub playing: bool,
}

/// Everything the map shows.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MapModel {
    /// Bumped when the client rebuilt the model.
    pub revision: u64,
    /// Map size.
    pub size: [f32; 2],
    /// Biome identifier of each tile column.
    pub columns: Vec<String>,
    /// Locations.
    pub locations: Vec<LocationModel>,
    /// Connections.
    pub connections: Vec<ConnectionModel>,
    /// The start location.
    pub start: Option<usize>,
    /// Where the party is shown.
    pub displayed: Option<usize>,
    /// The current location.
    pub current: Option<usize>,
    /// The selected destination.
    pub selected: Option<usize>,
    /// The connection to it.
    pub selected_connection: Option<usize>,
    /// The ends of the loaded connection level.
    pub level: Option<[usize; 2]>,
    /// Radiation, when enabled.
    pub radiation: Option<RadiationModel>,
    /// The panel of the selected destination.
    pub panel: PanelModel,
    /// The controlled character can act (enables the Start button).
    pub can_start: bool,
    /// A console command lets the party jump about the map (§3.3 step 13).
    pub teleport: bool,
    /// Where the shortcut at the current location leads (Home & Harbor);
    /// `None`: there is none here.
    pub shortcuts: Option<Vec<WayRow>>,
}

/// A place a shortcut leads to.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct WayRow {
    /// The location.
    pub to: usize,
    /// Its name.
    pub name: String,
    /// What it is.
    pub kind: String,
    /// How far away it is.
    pub distance: String,
    /// Its picture.
    pub icon: Option<(Icon, Color)>,
    /// The colour of its name; `None`: the ordinary one.
    pub color: Option<Color>,
}

/// What the player asks for.
#[derive(Debug, Clone, PartialEq)]
pub enum MapAction {
    /// Select a destination (`None`: clear it).
    Select(Option<usize>),
    /// Tick or untick a mission ([`MissionRow::id`]).
    Tick((usize, usize), bool),
    /// The shown location is new: discover it.
    Discover(usize),
    /// The Start button.
    Start,
    /// Put the party at a location; `load`: go into its level at once.
    Teleport {
        /// The location.
        to: usize,
        /// Alt was held.
        load: bool,
    },
    /// The party takes the shortcut to this location.
    Shortcut(usize),
    /// A prompt was confirmed (the caller's identifier).
    Confirmed(u32),
    /// The screen was closed.
    Closed,
}

/// The part of the screen's state that outlives it (§3.1, §8, §10).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MapState {
    /// Draw offset, zoom, target zoom and indicator position.
    pub camera: Option<([f32; 2], f32, f32, [f32; 2])>,
    /// The news.
    pub news: Vec<News>,
    /// Positions of the moving mission icons: mission, locations, position.
    pub mission_icons: Vec<(String, [usize; 2], f32)>,
    /// The radiation amount shown last.
    pub radiation: Option<f32>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn depth_warnings() {
        // §13.4: the level starts at 3040 m and reaches 4240 m.
        let at = |crush| depth_warning(280_000, 120_000, 0.2, crush);
        assert_eq!(at(3500.0), Some(DepthWarning::Low));
        assert_eq!(at(3000.0), Some(DepthWarning::High));
        assert_eq!(at(3040.0), Some(DepthWarning::Low), "not above");
        assert_eq!(at(4240.0), None);
    }
}
