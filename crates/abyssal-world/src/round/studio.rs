// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The room of the character editor: the install's test room, repeated side
//! by side so that a character that is moved back by the length of the floor
//! sees no difference (ADR 0039 §3).
//! Rules: `docs/specs/character-editor/01-screen.md` §3.1, §3.2.

use std::path::Path;
use std::sync::Arc;

use abyssal_content::prefabs::MapPrefabs;
use abyssal_sim::{SimOptions, Simulation, World};
use abyssal_xml::{Element, values};

use crate::flow::BuildError;

/// How many rooms there are on either side of the middle one.
const NEIGHBOURS: i32 = 9;
/// Swimmers are up here, where nothing is in their way.
const OPEN_WATER: f32 = 6_000.0;
/// The height of the air over the floor.
const AIR: f32 = 3_000.0;

/// The room and the world in it.
pub struct Studio {
    /// The loader's records, for the picture of the room.
    pub records: World,
    /// The world.
    pub sim: Simulation,
    /// Where characters appear.
    pub start: [f32; 2],
    /// The length of the floor.
    pub length: f32,
}

impl std::fmt::Debug for Studio {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Studio")
            .field("start", &self.start)
            .field("length", &self.length)
            .finish_non_exhaustive()
    }
}

impl Studio {
    /// The place of a character that swims.
    pub fn water(&self) -> [f32; 2] {
        [self.start[0], self.start[1] + OPEN_WATER]
    }

    /// By how much a character at `x` is to be moved so that it stays over the middle room.
    pub fn way_back(&self, x: f32) -> f32 {
        if self.length <= 0.0 {
            return 0.0;
        }
        -((x - self.start[0]) / self.length).trunc() * self.length
    }
}

fn rect(e: &Element) -> Option<[f32; 4]> {
    let all: Vec<f32> = { e.attr("rect")?.split(',') }
        .filter_map(|v| values::parse_f32(v.trim()).ok())
        .collect();
    all.try_into().ok()
}

fn set(e: &mut Element, name: &str, value: String) {
    let old = { e.attributes.iter_mut() }.find(|(n, _)| n.eq_ignore_ascii_case(name));
    match old {
        Some((_, v)) => *v = value,
        None => e.attributes.push((name.to_owned(), value)),
    }
}

/// The room repeated at both sides, where it starts characters, and the length of its floor.
fn repeated(room: &Element) -> (Element, [f32; 2], f32) {
    let first = { room.children.iter() }
        .find(|e| e.is("structure"))
        .and_then(rect);
    let length = first.map_or(0.0, |r| r[2]);
    let point = room.children.iter().find(|e| e.is("waypoint"));
    let number = |name| point.and_then(|p| values::parse_f32(p.attr(name)?).ok());
    let start = [number("x").unwrap_or(0.0), number("y").unwrap_or(0.0)];
    let id = |e: &Element| e.attr("ID").and_then(|v| values::parse_i32(v).ok());
    let ids = room.children.iter().filter_map(id).max().unwrap_or(0) + 1;
    let mut out = room.clone();
    for i in (-NEIGHBOURS..=NEIGHBOURS).filter(|i| *i != 0 && length > 0.0) {
        for e in room.children.iter().filter(|e| !e.is("waypoint")) {
            let (Some(old), Some([x, y, w, h])) = (id(e), rect(e)) else {
                continue;
            };
            let mut e = e.clone();
            // The middle room keeps its numbers.
            let turn = if i < 0 { i + 2 * NEIGHBOURS + 1 } else { i };
            set(&mut e, "ID", (old + turn * ids).to_string());
            let x = x + i as f32 * length;
            set(&mut e, "rect", format!("{x},{y},{w},{h}"));
            out.children.push(e);
        }
    }
    // A room full of air over all floors: who is in it stands on the submarine's floor and not on its outside. The
    // original says so to the character instead (§3.3).
    if let Some([x, y, ..]) = first {
        let mut air = Element {
            name: "Hull".to_owned(),
            ..Element::default()
        };
        let turns = 2 * NEIGHBOURS + 1;
        set(&mut air, "ID", (ids * (turns + 1)).to_string());
        let left = x - NEIGHBOURS as f32 * length;
        let wide = length * turns as f32;
        set(&mut air, "rect", format!("{left},{},{wide},{AIR}", y + AIR));
        out.children.push(air);
    }
    (out, start, length)
}

/// Builds the room of the file `room`.
pub fn build_studio(prefabs: &Arc<MapPrefabs>, room: &Path) -> Result<Studio, BuildError> {
    let data = |e: &dyn std::fmt::Display| BuildError::Data(e.to_string());
    let doc = abyssal_formats::sub_file::read_submarine_file(room).map_err(|e| data(&e))?;
    let (root, start, length) = repeated(&doc.root);
    let mut records = World::new();
    let index = records
        .load_submarine(&root, prefabs, [0.0, 0.0])
        .map_err(|e| data(&e))?;
    for issue in &records.submarines[index].issues {
        tracing::warn!("the character editor's room: {issue}");
    }
    // The loader has put the middle of the submarine where its origin is.
    let point = { records.submarines[index].entities.iter() }
        .find(|e| matches!(e.kind, abyssal_sim::EntityKind::WayPoint(_)))
        .map(|e| {
            [
                e.rect.x as f32 + e.rect.w as f32 / 2.0,
                e.rect.y as f32 - e.rect.h as f32 / 2.0,
            ]
        });
    let start = point.unwrap_or(start);
    // Nothing pushes the room: it has no water around it that would lift it.
    let mut sim = Simulation::new(&records, prefabs, SimOptions::default());
    sim.set_god_mode(index, true);
    Ok(Studio {
        records,
        sim,
        start,
        length,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn room() -> Element {
        let text = r#"<Submarine>
          <Structure ID="1" identifier="floor" rect="-50,0,100,10"/>
          <WayPoint ID="2" x="-3" y="40"/>
          <Item ID="7" identifier="sign" rect="10,8,4,4"/>
        </Submarine>"#;
        abyssal_xml::Document::parse(text).expect("a room").root
    }

    #[test]
    fn the_room_is_repeated_without_a_gap() {
        let (all, start, length) = repeated(&room());
        assert_eq!((start, length), ([-3.0, 40.0], 100.0));
        let floors: Vec<[f32; 4]> = { all.children.iter() }
            .filter(|e| e.is("structure"))
            .filter_map(rect)
            .collect();
        let mut left: Vec<i32> = floors.iter().map(|r| r[0] as i32).collect();
        left.sort_unstable();
        assert_eq!(left.len(), 2 * NEIGHBOURS as usize + 1);
        assert!(left.windows(2).all(|w| w[1] - w[0] == 100), "{left:?}");
        assert_eq!(all.children.iter().filter(|e| e.is("waypoint")).count(), 1);
        let mut ids: Vec<&str> = all.children.iter().filter_map(|e| e.attr("ID")).collect();
        let count = ids.len();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), count);
    }

    #[test]
    fn whoever_walks_on_is_brought_back() {
        let studio = Studio {
            records: World::new(),
            sim: Simulation::new(&World::new(), &MapPrefabs::default(), SimOptions::default()),
            start: [10.0, 0.0],
            length: 100.0,
        };
        assert_eq!(studio.way_back(60.0), 0.0);
        assert_eq!(studio.way_back(111.0), -100.0);
        assert_eq!(studio.way_back(-195.0), 200.0);
        assert!(studio.water()[1] > 1_000.0);
    }
}
