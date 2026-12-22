// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What the campaign map screen needs besides the map's records and keeps
//! while the session lives: the connections' crack lines, the camera, the
//! news and the moves to animate. Nothing of it is saved.
//!
//! Rules: `docs/specs/campaign-map.md` §4.15, §9.4 (the message of a type
//! change); `docs/specs/campaign-ui/01-campaign-map.md` §3.1, §8–§10.

use abyssal_core::random::{MtRandom, random_index, range_f32};

use super::content::MapGenerationParams;
use super::model::CampaignMap;
use super::type_change::TypeChangeNotice;

/// The jagged line of a connection: its segments from the first to the
/// second location.
pub type CrackLine = Vec<[[f32; 2]; 2]>;

/// Draws a connection's crack line (§4.15): `2^iterations − 1` ranges.
pub fn crack_line(
    rng: &mut MtRandom,
    a: [f32; 2],
    b: [f32; 2],
    params: &MapGenerationParams,
) -> CrackLine {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let length = (dx * dx + dy * dy).sqrt();
    let n = f64::from(length * params.connection_indicator_iteration_multiplier).sqrt() as i32;
    let mut offset = length * params.connection_indicator_displacement_multiplier;
    let mut line = vec![[a, b]];
    for _ in 0..n.clamp(0, 5) {
        line = line
            .into_iter()
            .flat_map(|[s, e]| {
                let (dx, dy) = (e[0] - s[0], e[1] - s[1]);
                let len = dx.hypot(dy);
                let shift = range_f32(rng, -offset, offset);
                // A segment without a length has no normal.
                let k = if len > 0.0 { shift / len } else { 0.0 };
                let mid = [(s[0] + e[0]) / 2.0 - dy * k, (s[1] + e[1]) / 2.0 + dx * k];
                [[s, mid], [mid, e]]
            })
            .collect();
        offset *= 0.5;
    }
    line
}

/// The view of the map (`01-campaign-map.md` §3.1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MapCamera {
    /// Draw offset in map units.
    pub offset: [f32; 2],
    /// Zoom, including the GUI scale.
    pub zoom: f32,
    /// Zoom the view eases to, without the GUI scale.
    pub target_zoom: f32,
    /// The current-location indicator in map units.
    pub indicator: [f32; 2],
}

/// An item of the news ticker (§8).
#[derive(Debug, Clone, PartialEq)]
pub struct NewsItem {
    /// Rich text.
    pub text: String,
    /// The location it is about.
    pub location: Option<usize>,
    /// Position right of the ticker's right edge (`None`: not placed yet).
    pub offset: Option<f32>,
    /// How often it ran through.
    pub times_shown: i32,
}

/// The position of a moving mission icon on its connection (§5.6).
#[derive(Debug, Clone, PartialEq)]
pub struct MissionIconMemory {
    /// Mission identifier.
    pub mission: String,
    /// The mission's locations.
    pub locations: [usize; 2],
    /// Position 0–1 between them.
    pub position: f32,
    /// World steps since the mission was unlocked, as long as it existed:
    /// where the icon of an ended mission goes.
    pub steps: i32,
}

/// The screen's state between openings and rounds.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MapMemory {
    /// One line per connection, in connection order.
    pub crack_lines: Vec<CrackLine>,
    /// The view; `None` until the map was shown.
    pub camera: Option<MapCamera>,
    /// The ticker's items.
    pub news: Vec<NewsItem>,
    /// Location changes not animated yet: previous and new location.
    pub moves: Vec<(usize, usize)>,
    /// Moving mission icons.
    pub mission_icons: Vec<MissionIconMemory>,
    /// The radiation amount shown last.
    pub radiation_shown: Option<f32>,
    /// A console command lets the party jump about the map
    /// (`campaign-ui/01-campaign-map.md` §3.3 step 13).
    pub teleport: bool,
}

impl MapMemory {
    /// The memory of a new or loaded map.
    pub fn new(crack_lines: Vec<CrackLine>) -> Self {
        Self {
            crack_lines,
            ..Self::default()
        }
    }

    /// The party moved from one location to another (§9).
    pub fn moved(&mut self, from: Option<usize>, to: Option<usize>) {
        if let (Some(a), Some(b)) = (from, to)
            && a != b
        {
            self.moves.push((a, b));
        }
    }

    /// Remembers how old the missions with a moving icon are, before
    /// missions leave the lists.
    pub fn date_missions(&mut self, map: &CampaignMap) {
        for icon in &mut self.mission_icons {
            let age = map
                .locations
                .iter()
                .flat_map(|l| l.missions.available())
                .find(|m| m.prefab.identifier == icon.mission && m.locations == icon.locations)
                .map(|m| m.steps_since_unlocked);
            icon.steps = age.unwrap_or(icon.steps);
        }
    }

    /// The same for missions that ended while the world moved on.
    pub fn missions_ended(&mut self, map: &CampaignMap) {
        let ended = map.locations.iter().flat_map(|l| l.missions.ended());
        for m in ended {
            for icon in &mut self.mission_icons {
                if m.prefab.identifier == icon.mission && m.locations == icon.locations {
                    icon.steps = m.steps_since_unlocked;
                }
            }
        }
    }

    /// A type change becomes the location's last change message and news
    /// (`campaign-map.md` §9.4 "Applying"). `texts` gives every text of a
    /// key.
    pub fn type_changed(
        &mut self,
        map: &mut CampaignMap,
        change: &TypeChangeNotice,
        texts: &dyn Fn(&str) -> Vec<String>,
        unsynced: &mut MtRandom,
    ) {
        let Some(l) = map.locations.get_mut(change.location) else {
            return;
        };
        let mut messages = l
            .faction
            .as_deref()
            .map(|f| texts(&format!("{}.{f}", change.message_tag)))
            .unwrap_or_default();
        if messages.is_empty() {
            messages = texts(&change.message_tag);
        }
        let Some(i) = random_index(unsynced, messages.len()) else {
            return;
        };
        let yellow = |name: &str| format!("‖color:gui.yellow‖{name}‖end‖");
        let text = messages[i]
            .replace("[previousname]", &yellow(&change.previous_name))
            .replace("[name]", &yellow(&l.display_name));
        l.last_type_change_message = Some(text.clone());
        self.news.push(NewsItem {
            text,
            location: Some(change.location),
            offset: None,
            times_shown: 0,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::map::missions::tests::{content, map, rng};
    use crate::map::rules::crack_line_draws;

    #[test]
    fn a_crack_line_joins_its_ends_and_draws_as_generation_does() {
        let params = MapGenerationParams {
            connection_indicator_iteration_multiplier: 0.07,
            ..MapGenerationParams::default()
        };
        let (a, b) = ([10.0, 20.0], [160.0, 20.0]);
        // sqrt(150 × 0.07) = 3.2: three iterations.
        let (mut r, mut same) = (rng(), rng());
        let line = crack_line(&mut r, a, b, &params);
        assert_eq!(line.len(), 8);
        assert_eq!((line[0][0], line[7][1]), (a, b));
        for w in line.windows(2) {
            assert_eq!(w[0][1], w[1][0]);
        }
        // The first split moves the middle at most 15 units sideways.
        let mid = line[3][1];
        assert_eq!(mid[0], 85.0);
        assert!((mid[1] - 20.0).abs() <= 15.0 && mid[1] != 20.0);
        crack_line_draws(&mut same, 150.0, &params);
        assert_eq!(r.next_int(), same.next_int());
    }

    #[test]
    fn a_type_change_leaves_a_message_and_news() {
        let c = content();
        let mut m = map(&c);
        let mut memory = MapMemory::default();
        let change = TypeChangeNotice {
            location: 0,
            previous_name: "Old".to_owned(),
            message_tag: "tag".to_owned(),
        };
        m.locations[0].display_name = "New".to_owned();
        let texts = |k: &str| match k {
            "tag" => vec!["[previousname] is gone".to_owned()],
            "tag.alpha" => vec!["[previousname] is now [name]".to_owned()],
            _ => Vec::new(),
        };
        memory.type_changed(&mut m, &change, &texts, &mut rng());
        let text = "‖color:gui.yellow‖Old‖end‖ is now ‖color:gui.yellow‖New‖end‖";
        assert_eq!(
            m.locations[0].last_type_change_message.as_deref(),
            Some(text)
        );
        assert_eq!(memory.news.len(), 1);
        assert_eq!(memory.news[0].location, Some(0));
        // Without a message nothing changes.
        memory.type_changed(&mut m, &change, &|_| Vec::new(), &mut rng());
        assert_eq!(memory.news.len(), 1);
    }

    #[test]
    fn only_real_moves_are_animated() {
        let mut m = MapMemory::default();
        m.moved(None, Some(1));
        m.moved(Some(1), Some(1));
        m.moved(Some(1), Some(2));
        assert_eq!(m.moves, [(1, 2)]);
    }
}
