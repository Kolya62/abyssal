// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The scripted interface tour for the hitch detector
//! (`docs/adr/0027-interface-hitches.md`): with `ABYSSAL_HITCH_TOUR=1` the
//! view opens every interface in turn (machine panels and containers of the
//! controlled character's sub, the health window, the tab menu, the command
//! interface), keeps each open for a while and closes it again, marking a
//! hitch phase for each (`abyssal_core::hitch`), so
//! `RUST_LOG=abyssal::hitch=info` reports the worst frame per interface.
//! A measuring aid only; it does nothing unless the variable is set.

use std::collections::VecDeque;

use abyssal_content::prefabs::MapPrefabs;
use abyssal_sim::sim::components::{GameId, ItemRef};
use abyssal_sim::{EntityId, Simulation};
use abyssal_ui::InputEvent;

/// Item prefabs whose interfaces the tour opens, first instance of each.
const ITEMS: &[&str] = &[
    "reactor1",
    "navterminal",
    "sonarmonitor",
    "pump",
    "smallpump",
    "fabricator",
    "medicalfabricator",
    "deconstructor",
    "oxygengenerator",
    "junctionbox",
    "battery",
    "supercapacitor",
    "statusmonitor",
    "engine",
    "largeengine",
    "supplycabinet",
    "medcabinet",
    "toxcabinet",
    "securesteelcabinet",
    "steelcabinet",
];

/// Frames before the first interface (start-up settles).
const SETTLE_FRAMES: u32 = 600;
/// Frames an interface stays open.
const OPEN_FRAMES: u32 = 150;
/// Frames between closing one interface and opening the next.
const CLOSED_FRAMES: u32 = 60;

#[derive(Debug, Clone)]
enum Opener {
    /// Select an item (teleporting the character next to it first).
    Item(EntityId),
    /// Press a key once to open and once to close.
    Toggle(String),
    /// Hold a key while open.
    Hold(String),
}

#[derive(Debug, Clone)]
struct Stop {
    name: String,
    opener: Opener,
}

/// The tour's state.
#[derive(Debug)]
pub struct HitchTour {
    stops: Vec<Stop>,
    index: usize,
    frame: u32,
    open: bool,
    finished: bool,
}

/// One key press or release as the window sends it.
fn key(name: &str, pressed: bool) -> InputEvent {
    InputEvent::Key {
        key: abyssal_ui::Key::Character(name.to_lowercase()),
        pressed,
        repeat: false,
        code: Some(name.to_owned()),
    }
}

impl HitchTour {
    /// The tour, if `ABYSSAL_HITCH_TOUR` is set: the listed interfaces
    /// present in the round (first item of each prefab by id), then the
    /// health window, tab menu and command interface.
    pub fn from_env(sim: &mut Simulation, prefabs: &MapPrefabs, health: &str) -> Option<Self> {
        std::env::var_os("ABYSSAL_HITCH_TOUR")?;
        let world = sim.world_mut();
        let mut q = world.query::<(&GameId, &ItemRef)>();
        let mut items: Vec<(EntityId, usize)> =
            q.iter(world).map(|(g, r)| (g.0, r.prefab)).collect();
        items.sort_by_key(|(id, _)| id.0);
        let mut stops = Vec::new();
        for wanted in ITEMS {
            let found = items.iter().find(|(_, p)| {
                prefabs
                    .items
                    .get(*p)
                    .is_some_and(|p| p.identifier.eq_ignore_ascii_case(wanted))
            });
            if let Some((id, _)) = found {
                stops.push(Stop {
                    name: (*wanted).to_owned(),
                    opener: Opener::Item(*id),
                });
            }
        }
        stops.push(Stop {
            name: "health window".into(),
            opener: Opener::Toggle(health.to_owned()),
        });
        stops.push(Stop {
            name: "tab menu".into(),
            opener: Opener::Toggle("Tab".into()),
        });
        stops.push(Stop {
            name: "command interface".into(),
            opener: Opener::Hold("C".into()),
        });
        tracing::info!(
            "hitch tour: {}",
            stops
                .iter()
                .map(|s| s.name.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        );
        Some(Self {
            stops,
            index: 0,
            frame: 0,
            open: false,
            finished: false,
        })
    }

    /// Runs one view frame: opens or closes the current interface. Input
    /// events to feed into the view this frame are added to `events`.
    pub fn frame(
        &mut self,
        sim: &mut Simulation,
        controlled: Option<EntityId>,
        events: &mut VecDeque<InputEvent>,
    ) {
        if self.finished {
            return;
        }
        self.frame += 1;
        let wait = if self.open {
            OPEN_FRAMES
        } else if self.index == 0 {
            SETTLE_FRAMES
        } else {
            CLOSED_FRAMES
        };
        if self.frame < wait {
            return;
        }
        self.frame = 0;
        let Some(stop) = self.stops.get(self.index).cloned() else {
            tracing::info!(target: "abyssal::hitch", phase = "end");
            tracing::info!("hitch tour: done");
            self.finished = true;
            return;
        };
        if self.open {
            // Close it; the closed gap is its own phase.
            tracing::info!(target: "abyssal::hitch", phase = format!("after {}", stop.name));
            match &stop.opener {
                Opener::Item(_) => {
                    if let Some(c) = controlled {
                        sim.select_item(c, None);
                    }
                }
                Opener::Toggle(k) => {
                    events.push_back(key(k, true));
                    events.push_back(key(k, false));
                }
                Opener::Hold(k) => events.push_back(key(k, false)),
            }
            self.open = false;
            self.index += 1;
            return;
        }
        tracing::info!(target: "abyssal::hitch", phase = stop.name.as_str());
        match &stop.opener {
            Opener::Item(item) => {
                if let Some(c) = controlled {
                    if let Some((r, _)) = sim.item_interaction_rects(*item) {
                        sim.teleport_character(c, [r[0] + r[2] / 2.0, r[1] - r[3] / 2.0]);
                    }
                    if !sim.select_item(c, Some(*item)) {
                        tracing::warn!("hitch tour: {} could not be selected", stop.name);
                    }
                }
            }
            Opener::Toggle(k) => {
                events.push_back(key(k, true));
                events.push_back(key(k, false));
            }
            Opener::Hold(k) => events.push_back(key(k, true)),
        }
        self.open = true;
    }
}
