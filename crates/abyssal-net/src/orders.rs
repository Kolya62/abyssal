// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Orders on their way between server and clients.
//!
//! Rules: `docs/specs/net-orders.md`.

use abyssal_content::orders::{DISMISSED, OrderPrefab, OrderPrefabs};
use abyssal_sim::EntityId;
use abyssal_sim::sim::crew::orders::{Order, OrderTarget};

use crate::bitstream::{BitReader, BitWriter};
use crate::error::{NetError, NetResult};

/// An option that is none of the prefab's.
const NO_OPTION: u8 = u8::MAX;
/// What stands between the order and its option in the option of a dismissal.
const SEPARATOR: char = '.';

/// The option of an order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NetOrderOption {
    /// Its place in the prefab's list; 255 for none.
    Index(u8),
    /// A dismissal of everything.
    DismissAll,
    /// A dismissal of one order, and the place of that order's option in its list.
    Dismiss(String, Option<u8>),
}

/// What an order is about, besides the entity it names.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum NetOrderPlace {
    /// Just that entity, or nothing.
    Entity,
    /// A position (px) and the room there (0 = none).
    Position([f32; 2], u16),
    /// A section of the wall.
    WallSection(u8),
}

/// An order as it travels.
#[derive(Debug, Clone, PartialEq)]
pub struct NetOrder {
    /// The prefab's identifier.
    pub order: String,
    /// Who gets it (0 = the whole crew).
    pub recipient: u16,
    /// The entity it is about (0 = none).
    pub target: u16,
    /// The option.
    pub option: NetOrderOption,
    /// Its manual priority.
    pub priority: u8,
    /// What it is about.
    pub place: NetOrderPlace,
    /// It has just been given, not only moved in the list.
    pub is_new: bool,
}

impl NetOrder {
    /// Writes the order.
    pub fn write(&self, w: &mut BitWriter) {
        w.write_string(&self.order);
        w.write_u16(self.recipient);
        w.write_u16(self.target);
        match &self.option {
            NetOrderOption::Index(i) => w.write_byte(*i),
            NetOrderOption::DismissAll => w.write_bool(false),
            NetOrderOption::Dismiss(order, option) => {
                w.write_bool(true);
                w.write_byte(1 + u8::from(option.is_some()));
                w.write_string(order);
                if let Some(option) = option {
                    w.write_byte(*option);
                }
            }
        }
        w.write_byte(self.priority);
        match self.place {
            NetOrderPlace::Entity => {
                w.write_byte(0);
                w.write_bool(false);
            }
            NetOrderPlace::Position(at, room) => {
                w.write_byte(1);
                w.write_bool(true);
                w.write_f32(at[0]);
                w.write_f32(at[1]);
                w.write_u16(room);
            }
            NetOrderPlace::WallSection(section) => {
                w.write_byte(2);
                w.write_bool(false);
                w.write_byte(section);
            }
        }
        w.write_bool(self.is_new);
    }

    /// Reads an order.
    pub fn read(r: &mut BitReader) -> NetResult<Self> {
        let order = r.read_string()?;
        let recipient = r.read_u16()?;
        let target = r.read_u16()?;
        let option = if !order.eq_ignore_ascii_case(DISMISSED) {
            NetOrderOption::Index(r.read_byte()?)
        } else if !r.read_bool()? {
            NetOrderOption::DismissAll
        } else {
            match r.read_byte()? {
                0 => NetOrderOption::DismissAll,
                parts => {
                    let dismissed = r.read_string()?;
                    let option = (parts > 1).then(|| r.read_byte()).transpose()?;
                    NetOrderOption::Dismiss(dismissed, option)
                }
            }
        };
        let priority = r.read_byte()?;
        let kind = r.read_byte()?;
        let place = if r.read_bool()? {
            let at = [r.read_f32()?, r.read_f32()?];
            NetOrderPlace::Position(at, r.read_u16()?)
        } else {
            match kind {
                0 => NetOrderPlace::Entity,
                // A position without one.
                1 => NetOrderPlace::Entity,
                2 => NetOrderPlace::WallSection(r.read_byte()?),
                n => return Err(NetError::Malformed(format!("no order target type {n}"))),
            }
        };
        Ok(Self {
            order,
            recipient,
            target,
            option,
            priority,
            place,
            is_new: r.read_bool()?,
        })
    }

    /// An order of the simulation, ready to travel.
    #[must_use]
    pub fn of(
        order: &Order,
        recipient: Option<EntityId>,
        is_new: bool,
        prefabs: &OrderPrefabs,
    ) -> Self {
        let (target, place) = match &order.target {
            OrderTarget::None => (0, NetOrderPlace::Entity),
            OrderTarget::Entity(e) => (e.0, NetOrderPlace::Entity),
            OrderTarget::Position { pos, hull } => {
                (0, NetOrderPlace::Position(*pos, hull.map_or(0, |h| h.0)))
            }
            OrderTarget::WallSection { wall, section } => (
                wall.0,
                NetOrderPlace::WallSection(u8::try_from(*section).unwrap_or(u8::MAX)),
            ),
        };
        let option = if !order.is_dismissal() {
            NetOrderOption::Index(place_of(&order.prefab, &order.option))
        } else if order.option.is_empty() {
            NetOrderOption::DismissAll
        } else {
            let (id, option) = match order.option.split_once(SEPARATOR) {
                Some((id, option)) => (id, Some(option)),
                None => (order.option.as_str(), None),
            };
            let prefab = prefabs.get(id);
            let place = |o| prefab.map_or(NO_OPTION, |p| place_of(p, o));
            NetOrderOption::Dismiss(id.to_owned(), option.map(place))
        };
        Self {
            order: order.prefab.identifier.clone(),
            recipient: recipient.map_or(0, |r| r.0),
            target,
            option,
            priority: u8::try_from(order.manual_priority).unwrap_or(0),
            place,
            is_new,
        }
    }

    /// The order for the simulation, and who gets it; `None` if this machine does not know it.
    #[must_use]
    pub fn order(
        &self,
        giver: Option<EntityId>,
        prefabs: &OrderPrefabs,
    ) -> Option<(Option<EntityId>, Order)> {
        let entity = |id: u16| (id != 0).then_some(EntityId(id));
        let mut order = Order::new(prefabs.get(&self.order)?.clone());
        order.option = match &self.option {
            NetOrderOption::Index(i) => option_at(&order.prefab, *i).unwrap_or_default(),
            NetOrderOption::DismissAll => String::new(),
            NetOrderOption::Dismiss(id, option) => {
                let dismissed = prefabs.get(id)?;
                match option.and_then(|i| option_at(dismissed, i)) {
                    Some(option) => format!("{}{SEPARATOR}{option}", dismissed.identifier),
                    None => dismissed.identifier.clone(),
                }
            }
        };
        order.manual_priority = i32::from(self.priority);
        order.giver = giver;
        order.target = match self.place {
            NetOrderPlace::Entity => {
                entity(self.target).map_or(OrderTarget::None, OrderTarget::Entity)
            }
            NetOrderPlace::Position(pos, hull) => {
                if !pos.iter().all(|v| v.is_finite()) {
                    return None;
                }
                let hull = entity(hull);
                OrderTarget::Position { pos, hull }
            }
            NetOrderPlace::WallSection(section) => OrderTarget::WallSection {
                wall: entity(self.target)?,
                section: usize::from(section),
            },
        };
        Some((entity(self.recipient), order))
    }
}

fn place_of(prefab: &OrderPrefab, option: &str) -> u8 {
    let mut all = prefab.options.iter();
    all.position(|o| o.eq_ignore_ascii_case(option))
        .and_then(|i| u8::try_from(i).ok())
        .unwrap_or(NO_OPTION)
}

fn option_at(prefab: &OrderPrefab, place: u8) -> Option<String> {
    prefab.options.get(usize::from(place)).cloned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use abyssal_xml::Document;

    fn prefabs() -> OrderPrefabs {
        let doc = Document::parse(
            r#"<Orders>
              <Order identifier="dismissed"/>
              <Order identifier="wait"/>
              <Order identifier="shoot" options="atwill,hold"/>
              <Order identifier="ignorethis" targetallcharacters="true"/>
            </Orders>"#,
        )
        .expect("xml");
        let mut all = OrderPrefabs::default();
        all.add_file(&doc.root);
        all
    }

    fn sent(order: &NetOrder) -> NetOrder {
        let mut w = BitWriter::new();
        order.write(&mut w);
        let bytes = w.finish();
        let mut r = BitReader::new(&bytes);
        let read = NetOrder::read(&mut r).expect("reads");
        assert!(r.bits_remaining() < 8);
        read
    }

    fn there_and_back(order: &Order, to: Option<EntityId>) {
        let all = prefabs();
        let net = NetOrder::of(order, to, true, &all);
        assert_eq!(sent(&net), net);
        assert_eq!(net.order(order.giver, &all), Some((to, order.clone())));
    }

    #[test]
    fn orders_come_through() {
        let all = prefabs();
        let make = |id: &str, option: &str, target| Order {
            option: option.to_owned(),
            manual_priority: 2,
            giver: Some(EntityId(7)),
            target,
            ..Order::new(all.get(id).expect("known").clone())
        };
        let to = Some(EntityId(9));
        there_and_back(&make("wait", "", OrderTarget::None), to);
        let gun = OrderTarget::Entity(EntityId(300));
        there_and_back(&make("shoot", "hold", gun), to);
        let place = OrderTarget::Position {
            pos: [12.5, -3.0],
            hull: Some(EntityId(4)),
        };
        there_and_back(&make("wait", "", place), to);
        let wall = OrderTarget::WallSection {
            wall: EntityId(44),
            section: 3,
        };
        there_and_back(&make("ignorethis", "", wall), None);
        for what in ["", "wait", "shoot.atwill"] {
            there_and_back(&make("dismissed", what, OrderTarget::None), to);
        }
    }

    #[test]
    fn the_layout_is_the_original_one() {
        let order = NetOrder {
            order: "wait".to_owned(),
            recipient: 0x0102,
            target: 0,
            option: NetOrderOption::Index(NO_OPTION),
            priority: 3,
            place: NetOrderPlace::Entity,
            is_new: true,
        };
        let mut w = BitWriter::new();
        order.write(&mut w);
        // The text with its length, two ids, option, priority, target type, then two bits.
        let expected = [4, b'w', b'a', b'i', b't', 2, 1, 0, 0, 255, 3, 0, 0b10];
        assert_eq!(w.finish(), expected);
    }

    #[test]
    fn nonsense_is_refused() {
        let all = prefabs();
        let good = NetOrder {
            order: "wait".to_owned(),
            recipient: 1,
            target: 0,
            option: NetOrderOption::Index(NO_OPTION),
            priority: 1,
            place: NetOrderPlace::Entity,
            is_new: true,
        };
        let unknown = NetOrder {
            order: "dance".to_owned(),
            ..good.clone()
        };
        assert_eq!(unknown.order(None, &all), None);
        let nowhere = NetOrder {
            place: NetOrderPlace::Position([f32::NAN, 0.0], 0),
            ..good.clone()
        };
        assert_eq!(nowhere.order(None, &all), None);
        let no_wall = NetOrder {
            place: NetOrderPlace::WallSection(1),
            ..good
        };
        assert_eq!(no_wall.order(None, &all), None);
        let mut w = BitWriter::new();
        w.write_string("wait");
        w.write_u16(1);
        w.write_u16(0);
        w.write_byte(0);
        w.write_byte(0);
        w.write_byte(9);
        w.write_bool(false);
        assert!(NetOrder::read(&mut BitReader::new(&w.finish())).is_err());
    }
}
