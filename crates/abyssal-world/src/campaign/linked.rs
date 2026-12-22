// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Where the shuttles and drones of the saved submarine are: left behind in
//! this level, or along with it.
//!
//! Rules: `docs/specs/submarine-format.md` §3.7, §4.9 step 3d.

use abyssal_sim::{EntityKind, Submarine};
use abyssal_xml::RawElement;
use abyssal_xml::format::float_s;
use abyssal_xml::lossless::RawNode;

/// Where a loaded linked submarine is at the end of the round.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Place {
    /// The main submarine leaves without it; its world position in the
    /// level as generated (not mirrored).
    LeftAt([f32; 2]),
    /// It comes along, at this offset from the main submarine.
    Along([f32; 2]),
}

/// What the save says about the linked submarines of one submarine.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LinkedPlaces {
    /// The level's seed.
    pub seed: String,
    /// Per placeholder in load order: its place; `None` when it was not
    /// loaded (it stays in the level it was left in).
    pub places: Vec<Option<Place>>,
}

impl LinkedPlaces {
    /// Collects the places of the linked submarines of `main`; `place`
    /// tells where a loaded one is.
    pub fn collect(seed: &str, main: &Submarine, place: impl Fn(usize) -> Option<Place>) -> Self {
        let places = main.entities.iter().filter_map(|e| match &e.kind {
            EntityKind::LinkedSub(p) => Some(p.child.and_then(&place)),
            _ => None,
        });
        Self {
            seed: seed.to_owned(),
            places: places.collect(),
        }
    }

    /// Writes them into the submarine's document.
    pub fn write(&self, root: &mut RawElement) {
        let linked = root
            .children_mut()
            .iter_mut()
            .filter_map(|c| match &mut c.node {
                RawNode::Element(e) if e.is("LinkedSubmarine") => Some(e),
                _ => None,
            });
        for (el, place) in linked.zip(&self.places) {
            let text = |p: [f32; 2]| format!("{},{}", float_s(p[0]), float_s(p[1]));
            match *place {
                None => continue,
                Some(Place::LeftAt(p)) => {
                    el.set_attr("location", self.seed.clone());
                    el.set_attr("worldpos", text(p));
                }
                Some(Place::Along(p)) => {
                    el.remove_attr("location");
                    el.remove_attr("worldpos");
                    el.set_attr("posrelativetomainsub", text(p));
                }
            }
            el.remove_attr("purchasedlostshuttle");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use abyssal_xml::lossless::RawDocument;

    #[test]
    fn a_lost_shuttle_is_marked_and_a_found_one_unmarked() {
        let mut doc = RawDocument::parse_bytes(
            b"<Submarine><LinkedSubmarine name=\"A\" pos=\"1,2\"/>\
              <LinkedSubmarine name=\"B\" location=\"old\" worldpos=\"5,6\" purchasedlostshuttle=\"true\"/>\
              <LinkedSubmarine name=\"C\" location=\"far\" worldpos=\"7,8\"/></Submarine>",
        )
        .expect("xml");
        let places = LinkedPlaces {
            seed: "here".to_owned(),
            places: vec![
                Some(Place::LeftAt([100.5, -200.0])),
                Some(Place::Along([0.0, -300.0])),
                None,
            ],
        };
        places.write(&mut doc.root);
        let subs: Vec<&RawElement> = doc.root.elements().map(|(_, e)| e).collect();
        assert_eq!(subs[0].attr("location"), Some("here"));
        assert_eq!(subs[0].attr("worldpos"), Some("100.5,-200"));
        assert_eq!(subs[0].attr("pos"), Some("1,2"));
        assert_eq!(subs[1].attr("location"), None);
        assert_eq!(subs[1].attr("worldpos"), None);
        assert_eq!(subs[1].attr("purchasedlostshuttle"), None);
        assert_eq!(subs[1].attr("posrelativetomainsub"), Some("0,-300"));
        // One that was not loaded keeps what it had.
        assert_eq!(subs[2].attr("location"), Some("far"));
        assert_eq!(subs[2].attr("worldpos"), Some("7,8"));
    }
}
