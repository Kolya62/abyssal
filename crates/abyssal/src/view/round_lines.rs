// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The lines at the top of the screen when a campaign round starts: where
//! the crew is, or where it goes and what for.
//!
//! Rules: `docs/specs/round-flow.md` §6.1.

use abyssal_l10n::TextStore;
use abyssal_ui::Color;
use abyssal_ui::hud::machines::frame::label_value;
use abyssal_world::map::missions::Mission;
use abyssal_world::round::RoundView;

/// A line at the top of the screen (`character-hud.md` §10.5).
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    /// The text.
    pub text: String,
    /// Colour.
    pub color: Color,
    /// Seconds; `None`: by its length.
    pub lifetime: Option<f32>,
}

const BLUE: Color = Color::rgba(95, 158, 160, 255);
const DARK_RED: Color = Color::rgba(139, 0, 0, 255);

/// The place a round is played at.
struct Trip<'a> {
    /// The biome's name and the level's difficulty; `None`: no level.
    level: Option<(String, f32)>,
    start: Option<&'a str>,
    end: Option<&'a str>,
    /// The mission line's value.
    missions: String,
}

fn lines(trip: &Trip<'_>, word: &dyn Fn(&str) -> String, language: &str) -> Vec<Line> {
    let blue = |label: &str, value: &str| Line {
        text: label_value(&word(label), value, language),
        color: BLUE,
        lifetime: None,
    };
    // An empty line first: the others wait until it is over.
    let mut out = vec![Line {
        text: String::new(),
        color: Color::rgba(0, 0, 0, 0),
        lifetime: Some(3.0),
    }];
    match (trip.end, &trip.level, trip.start) {
        (Some(end), Some((biome, difficulty)), _) => {
            out.push(Line {
                text: biome.clone(),
                color: BLUE.lerp(DARK_RED, (difficulty / 100.0).clamp(0.0, 1.0)),
                lifetime: Some(5.0),
            });
            out.push(blue("Destination", end));
            out.push(blue("Mission", &trip.missions));
        }
        (_, _, Some(start)) => out.push(blue("Location", start)),
        _ => {}
    }
    out
}

/// The missions as the mission line names them.
fn mission_names(missions: &[&Mission], name: &dyn Fn(&Mission) -> String, none: String) -> String {
    let told = |m: &&&Mission| m.prefab.presentation.start_message;
    if missions.iter().filter(told).count() > 1 {
        let shown = missions.iter().filter(|m| m.shown_in_menus());
        return shown.map(|m| name(m)).collect::<Vec<_>>().join(", ");
    }
    let mut told = missions.iter().filter(told);
    told.find(|m| m.shown_in_menus()).map_or(none, |m| name(m))
}

/// The lines of the round; none outside a campaign.
pub fn of_round(view: &RoundView<'_>, texts: &TextStore, language: &str) -> Vec<Line> {
    let Some(map) = abyssal_world::missions::places(view) else {
        return Vec::new();
    };
    let find = |key: &str| texts.get_pinned(key).map(abyssal_l10n::unescape);
    let word = |key: &str| find(key).unwrap_or_else(|| key.to_owned());
    let level = &view.campaign.level;
    let place = |i: Option<usize>| {
        let l = i.and_then(|i| map.locations.get(i));
        l.map(|l| l.display_name.as_str())
    };
    let missions: Vec<&Mission> = view
        .campaign
        .missions
        .list
        .iter()
        .map(|m| &m.mission)
        .collect();
    let trip = Trip {
        level: level.data.as_ref().map(|d| {
            let name = find(&format!("biomename.{}", d.biome));
            (name.unwrap_or_else(|| d.biome.clone()), d.difficulty)
        }),
        start: place(level.start),
        end: place(level.end),
        missions: mission_names(&missions, &|m| m.prefab.display_name(&find), word("None")),
    };
    lines(&trip, &word, language)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(trip: &Trip<'_>, language: &str) -> Vec<String> {
        let all = lines(trip, &str::to_owned, language);
        all.into_iter().map(|l| l.text).collect()
    }

    #[test]
    fn an_outpost_is_named_and_a_journey_described() {
        let mut trip = Trip {
            level: Some(("Cold Caverns".to_owned(), 50.0)),
            start: Some("Home"),
            end: None,
            missions: "None".to_owned(),
        };
        assert_eq!(texts(&trip, "English"), ["", "Location: Home"]);
        assert_eq!(texts(&trip, "French")[1], "Location\u{a0}: Home");
        trip.end = Some("Away");
        assert_eq!(
            texts(&trip, "English"),
            ["", "Cold Caverns", "Destination: Away", "Mission: None"]
        );
        let all = lines(&trip, &str::to_owned, "English");
        assert_eq!(all[1].lifetime, Some(5.0));
        assert_eq!(all[1].color, BLUE.lerp(DARK_RED, 0.5));
        assert_eq!((all[2].color, all[2].lifetime), (BLUE, None));
    }
}
