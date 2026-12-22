// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Locked paths to the next biome that a faction opens for a good enough
//! reputation: the notices beside the faction in the tab menu and in the
//! round summary.
//!
//! Rules: `docs/specs/tab-menu.md` §7.7.

use abyssal_content::campaign_map::unlock_path_event;
use abyssal_content::events::EventContent;

use crate::map::CampaignMap;
use crate::map::model::Connection;
use crate::round::RoundContent;

/// A locked path and what opens it.
#[derive(Debug, Clone, PartialEq)]
pub struct PathNotice {
    /// The faction whose reputation counts.
    pub faction: String,
    /// The reputation needed.
    pub required: f32,
    /// The biome of the path.
    pub biome: String,
}

/// The notices of a map, in connection order.
pub fn notices(content: &RoundContent, map: &CampaignMap) -> Vec<PathNotice> {
    let events = content.events.as_deref();
    events.map_or_else(Vec::new, |e| on_map(e, map))
}

fn on_map(events: &EventContent, map: &CampaignMap) -> Vec<PathNotice> {
    let biome = |l: usize| {
        let level = map.locations.get(l).and_then(|l| l.level.as_ref());
        level.map_or("", |l| l.biome.as_str())
    };
    let between: Vec<(&Connection, [&str; 2])> = map
        .connections
        .iter()
        .map(|c| (c, c.locations.map(biome)))
        .filter(|(_, [a, b])| a != b)
        .collect();
    let mut out = Vec::new();
    for (c, [a, b]) in &between {
        let known = c.locations.iter().any(|l| map.discovered.contains(l));
        // Another way into the biome is open already.
        let open = between
            .iter()
            .any(|(o, ends)| !o.locked && (ends == &[*a, *b] || ends == &[*b, *a]));
        if !c.locked || !known || open {
            continue;
        }
        let gate = c
            .locations
            .iter()
            .find(|&&l| {
                map.locations
                    .get(l)
                    .is_some_and(|l| l.is_gate_between_biomes)
            })
            .unwrap_or(&c.locations[1]);
        let faction = map.locations.get(*gate).and_then(|l| l.faction.as_deref());
        // Events without a faction ask for the location's reputation, which
        // no faction shows.
        let Some(event) =
            unlock_path_event(events, biome(*gate), faction).filter(|e| !e.faction.is_empty())
        else {
            continue;
        };
        out.push(PathNotice {
            faction: event.faction.clone(),
            required: event.unlock_path_reputation as f32,
            biome: c
                .level
                .as_ref()
                .map_or_else(String::new, |l| l.biome.clone()),
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use abyssal_content::events::EventSource;

    use super::*;
    use crate::map::missions::tests::{content, map};

    fn events() -> EventContent {
        let doc = abyssal_xml::Document::parse(
            r#"<RandomEvents><EventPrefabs>
              <ScriptedEvent identifier="open1" biome="next" faction="coalition"
                unlockpathevent="true" unlockpathreputation="25"/>
            </EventPrefabs></RandomEvents>"#,
        )
        .expect("fixture");
        let source = EventSource {
            root: &doc.root,
            priority: 0,
            package: "Test",
            path: "events.xml",
            core: true,
        };
        EventContent::build(&[source], &[])
    }

    #[test]
    fn a_locked_path_names_its_faction() {
        let mut m = map(&content());
        let [a, b] = m.connections[0].locations;
        for (l, biome) in [(a, "here"), (b, "next")] {
            m.locations[l].level.as_mut().expect("level").biome = biome.to_owned();
        }
        m.locations[b].is_gate_between_biomes = true;
        m.connections[0].level.as_mut().expect("level").biome = "next".to_owned();
        m.connections[0].locked = true;
        m.connections.truncate(1);
        m.discovered.clear();
        let events = events();
        assert!(on_map(&events, &m).is_empty(), "nobody has been there");
        m.discovered.push(a);
        let expected = PathNotice {
            faction: "coalition".to_owned(),
            required: 25.0,
            biome: "next".to_owned(),
        };
        assert_eq!(on_map(&events, &m), [expected]);
        let mut open = m.connections[0].clone();
        open.locked = false;
        m.connections.push(open);
        assert!(on_map(&events, &m).is_empty(), "another way is open");
    }
}
