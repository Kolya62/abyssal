// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The end of the finalize message: what the missions brought, the active orders, the perks.
//!
//! Rules: `docs/specs/net-round-start.md` §4, `docs/specs/net-missions.md` §4.
//!
//! [`RoundFinalize`](crate::round_messages::RoundFinalize) keeps it as bytes, because reading it
//! takes the content and the missions of the round.

use abyssal_sim::{EntityId, Simulation};

use crate::bitstream::{BitReader, BitWriter};
use crate::entity_spawner::LimbHealths;
use crate::error::NetResult;
use crate::mission_messages::{MissionShape, MissionStart};
use crate::orders::NetOrder;

/// An order for the whole crew that still holds.
#[derive(Debug, Clone, PartialEq)]
pub struct ActiveOrder {
    /// The order; it has no recipient.
    pub order: NetOrder,
    /// Who gave it, if that is known.
    pub giver: Option<u16>,
}

impl ActiveOrder {
    fn write(&self, w: &mut BitWriter) {
        self.order.write(w);
        w.write_bool(self.giver.is_some());
        if let Some(giver) = self.giver {
            w.write_u16(giver);
        }
    }

    fn read(r: &mut BitReader) -> NetResult<Self> {
        Ok(Self {
            order: NetOrder::read(r)?,
            giver: r.read_bool()?.then(|| r.read_u16()).transpose()?,
        })
    }

    /// The crew-wide orders of a server's round that do not fade by themselves.
    #[must_use]
    pub fn all_of(sim: &Simulation) -> Vec<Self> {
        let prefabs = &sim.crew_content().orders;
        let orders = sim.active_orders();
        { orders.iter() }
            .filter(|o| o.fade_out.is_none())
            .map(|o| Self {
                order: NetOrder::of(&o.order, None, true, prefabs),
                giver: o.order.giver.map(|g| g.0),
            })
            .collect()
    }

    /// What the order is about exists.
    #[must_use]
    pub fn can_hold(&self, sim: &Simulation) -> bool {
        self.order.target == 0 || sim.has_entity(EntityId(self.order.target))
    }

    /// Gives the order in a client's round.
    pub fn apply(&self, sim: &mut Simulation) {
        let content = sim.crew_content();
        match self.order.order(self.giver.map(EntityId), &content.orders) {
            Some((_, order)) => {
                sim.as_told(|sim| sim.net_order(None, order));
            }
            None => tracing::warn!("an unknown order holds: {:?}", self.order),
        }
    }
}

/// What a client knows after it has read the end of the finalize message.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FinalizeTail {
    /// The missions in the order of the round.
    pub missions: Vec<MissionStart>,
    /// The active orders, if the round has a crew.
    pub orders: Option<Vec<ActiveOrder>>,
    /// The client applies the disembark perks.
    pub apply_perks: bool,
}

impl FinalizeTail {
    /// Reads the bytes of [`RoundFinalize::tail`](crate::round_messages::RoundFinalize::tail).
    pub fn read(tail: &[u8], shapes: &[MissionShape], limbs: LimbHealths<'_>) -> NetResult<Self> {
        let mut r = BitReader::new(tail);
        let missions = { shapes.iter() }
            .map(|&shape| MissionStart::read(shape, limbs, &mut r))
            .collect::<NetResult<_>>()?;
        let orders = if r.read_bool()? {
            let count = r.read_u16()?;
            Some(
                { 0..count }
                    .map(|_| ActiveOrder::read(&mut r))
                    .collect::<NetResult<_>>()?,
            )
        } else {
            None
        };
        Ok(Self {
            missions,
            orders,
            apply_perks: r.read_bool()?,
        })
    }

    /// Writes what follows the missions.
    pub fn write_end(orders: &[ActiveOrder], apply_perks: bool, w: &mut BitWriter) {
        w.write_bool(true);
        let count = u16::try_from(orders.len()).unwrap_or(u16::MAX);
        w.write_u16(count);
        for order in orders.iter().take(usize::from(count)) {
            order.write(w);
        }
        w.write_bool(apply_perks);
    }

    /// The largest entity id the missions create.
    #[must_use]
    pub fn last_id(&self) -> Option<u16> {
        self.missions.iter().filter_map(MissionStart::last_id).max()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mission_messages::MissionData;
    use crate::orders::{NetOrderOption, NetOrderPlace};
    use abyssal_content::missions::MissionClass;

    const SHAPE: MissionShape = MissionShape {
        class: Some(MissionClass::Cargo),
        count: 0,
    };

    fn start(state: i32) -> MissionStart {
        MissionStart {
            state,
            data: MissionData::Cargo(Vec::new()),
        }
    }

    #[test]
    fn missions_then_orders_then_perks() {
        let limbs: LimbHealths<'_> = &|_, _| 6;
        let mut w = BitWriter::new();
        for state in [0, 2] {
            start(state).write(SHAPE, limbs, &mut w).expect("writes");
        }
        FinalizeTail::write_end(&[], true, &mut w);
        let bytes = w.finish();
        let tail = FinalizeTail::read(&bytes, &[SHAPE; 2], limbs).expect("reads");
        assert_eq!(tail.missions, [start(0), start(2)]);
        assert_eq!(tail.orders, Some(Vec::new()));
        assert_eq!((tail.apply_perks, tail.last_id()), (true, None));
        for len in 0..bytes.len() {
            assert!(FinalizeTail::read(&bytes[..len], &[SHAPE; 2], limbs).is_err());
        }
    }

    #[test]
    fn orders_that_hold_come_through() {
        let order = |giver| ActiveOrder {
            order: NetOrder {
                order: "ignorethis".to_owned(),
                recipient: 0,
                target: 44,
                option: NetOrderOption::Index(u8::MAX),
                priority: 0,
                place: NetOrderPlace::Entity,
                is_new: true,
            },
            giver,
        };
        let orders = [order(Some(7)), order(None)];
        let mut w = BitWriter::new();
        FinalizeTail::write_end(&orders, true, &mut w);
        let bytes = w.finish();
        let tail = FinalizeTail::read(&bytes, &[], &|_, _| 1).expect("reads");
        assert_eq!(tail.orders.as_deref(), Some(&orders[..]));
        assert!(tail.apply_perks, "what follows the orders is read too");
        for len in 0..bytes.len() {
            assert!(FinalizeTail::read(&bytes[..len], &[], &|_, _| 1).is_err());
        }
    }
}
