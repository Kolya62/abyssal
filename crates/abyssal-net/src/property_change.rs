// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! A changed property of an item: its name, then its value in the form of its type.
//!
//! Rules: `docs/specs/net-entity-events.md` §9.3.

use abyssal_content::prefabs::editable::{self, Place, PropertyType, PropertyValue};

use crate::bitstream::{BitReader, BitWriter};
use crate::codec::{Codec, ReadCodec, WriteCodec};
use crate::error::{NetError, NetResult};
use crate::item_events::{ItemLayout, rest};

/// A changed property.
#[derive(Debug, Clone, PartialEq)]
pub enum PropertyChange {
    /// One that is known.
    Known {
        /// The component (`None`: the item itself) and the property.
        place: Place,
        /// Its value.
        value: PropertyValue,
    },
    /// One of a component that only a mod has: without its type the value cannot be read.
    Unknown {
        /// Its name.
        name: String,
        /// The rest of the body.
        value: Vec<u8>,
    },
}

/// Whether the name of a property means this one, and not that of another component: only then may
/// it be sent. `in_game`: a client sends it.
#[must_use]
pub fn is_meant(layout: &ItemLayout, place: Place, in_game: bool) -> bool {
    let meant = if in_game {
        editable::find_in_game(layout.names(), place.1.name)
    } else {
        editable::find(layout.names(), place.1.name)
    };
    meant == Some(place)
}

impl Default for PropertyChange {
    fn default() -> Self {
        Self::Unknown {
            name: String::new(),
            value: Vec::new(),
        }
    }
}

fn blank(kind: PropertyType) -> PropertyValue {
    match kind {
        PropertyType::Text => PropertyValue::Text(String::new()),
        PropertyType::Float => PropertyValue::Float(0.0),
        PropertyType::Int => PropertyValue::Int(0),
        PropertyType::Bool => PropertyValue::Bool(false),
        PropertyType::Color => PropertyValue::Color([0; 4]),
        PropertyType::Vec2 => PropertyValue::Vec2([0.0; 2]),
        PropertyType::Point => PropertyValue::Point([0; 2]),
        PropertyType::List => PropertyValue::List(Vec::new()),
        PropertyType::Enum(_) => PropertyValue::Enum(0),
    }
}

fn code_value<C: Codec>(value: &mut PropertyValue, c: &mut C) -> NetResult<()> {
    match value {
        PropertyValue::Text(t) => c.string(t),
        PropertyValue::Float(v) => c.f32(v),
        PropertyValue::Int(v) | PropertyValue::Enum(v) => c.i32(v),
        PropertyValue::Bool(v) => c.bool(v),
        PropertyValue::Color(bytes) => bytes.iter_mut().try_for_each(|b| c.u8(b)),
        PropertyValue::Vec2(v) => v.iter_mut().try_for_each(|v| c.f32(v)),
        PropertyValue::Point(v) => v.iter_mut().try_for_each(|v| c.i32(v)),
        PropertyValue::List(list) => {
            let mut count = i32::try_from(list.len()).unwrap_or(0);
            c.i32(&mut count)?;
            if C::READING {
                // Every text takes a byte at least.
                let count = usize::try_from(count).ok();
                let count = count.filter(|n| n.saturating_mul(8) <= c.bits_left());
                let count = count.ok_or_else(|| {
                    NetError::Malformed("a list longer than its message".to_owned())
                })?;
                list.resize(count, String::new());
            }
            list.iter_mut().try_for_each(|t| c.string(t))
        }
    }
}

impl PropertyChange {
    /// `in_game`: a client says it, who can only mean what can be edited during a round.
    pub(crate) fn code<C: Codec>(
        &mut self,
        layout: &ItemLayout,
        in_game: bool,
        c: &mut C,
    ) -> NetResult<()> {
        // Matches original behaviour: a writer leaves the name out if the item has just one such
        // property, and a reader wants it all the same. Every item has several.
        let mut name = match self {
            Self::Known { place, .. } => place.1.name.to_owned(),
            Self::Unknown { name, .. } => std::mem::take(name),
        };
        c.string(&mut name)?;
        if C::READING {
            let place = if in_game {
                editable::find_in_game(layout.names(), &name)
            } else {
                editable::find(layout.names(), &name)
            };
            *self = match place {
                Some(place) => Self::Known {
                    place,
                    value: blank(place.1.value),
                },
                None => Self::Unknown {
                    name: std::mem::take(&mut name),
                    value: Vec::new(),
                },
            };
        }
        match self {
            Self::Known { value, .. } => code_value(value, c),
            Self::Unknown { name: own, value } => {
                if !C::READING {
                    *own = name;
                }
                rest(value, c)
            }
        }
    }

    /// Reads what a client wants to change.
    pub fn read_wish(layout: &ItemLayout, r: &mut BitReader) -> NetResult<Self> {
        let mut change = Self::default();
        change.code(layout, true, &mut ReadCodec(r))?;
        Ok(change)
    }

    /// Writes what the player wants to change.
    pub fn write_wish(&self, layout: &ItemLayout, w: &mut BitWriter) -> NetResult<()> {
        self.clone().code(layout, true, &mut WriteCodec(w))
    }
}

#[cfg(test)]
mod tests {
    use abyssal_content::prefabs::TextureContext;
    use abyssal_content::prefabs::item::parse_item;

    use super::*;
    use crate::item_events::ItemEvent;

    fn layout(components: &str) -> ItemLayout {
        let xml = format!(r#"<Item identifier="thing">{components}</Item>"#);
        let doc = abyssal_xml::Document::parse(&xml).expect("well-formed");
        let none = |_: &str| -> Option<std::path::PathBuf> { None };
        let ctx = TextureContext {
            folder: "",
            resolve: &none,
        };
        ItemLayout::from_prefab(&parse_item(&doc.root, "thing".to_owned(), ctx))
    }

    fn sample(kind: PropertyType) -> PropertyValue {
        match kind {
            PropertyType::Text => PropertyValue::Text("Łódź".to_owned()),
            PropertyType::Float => PropertyValue::Float(-1.5),
            PropertyType::Int => PropertyValue::Int(-70_000),
            PropertyType::Bool => PropertyValue::Bool(true),
            PropertyType::Color => PropertyValue::Color([1, 2, 3, 4]),
            PropertyType::Vec2 => PropertyValue::Vec2([0.25, -8.0]),
            PropertyType::Point => PropertyValue::Point([-3, 900]),
            PropertyType::List => PropertyValue::List(vec!["a".to_owned(), String::new()]),
            PropertyType::Enum(_) => PropertyValue::Enum(9),
        }
    }

    /// Every property of these components, so every type, both ways and cut short.
    #[test]
    fn properties_round_trip() {
        let layout = layout(
            "<MotionSensor/><ButtonTerminal/><LightComponent/><WifiComponent/><Turret/>\
             <DockingPort/><SingularityReactor/>",
        );
        let mut kinds = Vec::new();
        for place in editable::all(layout.names()) {
            if editable::find(layout.names(), place.1.name) != Some(place) {
                // Another component's of the same name: nobody can mean it.
                continue;
            }
            let value = sample(place.1.value);
            let change = PropertyChange::Known { place, value };
            let event = ItemEvent::ChangeProperty(change.clone());
            let mut w = BitWriter::new();
            event.write(&layout, &mut w).expect("writes");
            let bits = w.len_bits();
            let bytes = w.finish();
            let mut r = BitReader::new(&bytes);
            assert_eq!(ItemEvent::read(&layout, &mut r), Ok(event));
            assert_eq!(r.bit_position(), bits, "{}", place.1.name);
            for len in 0..bytes.len() {
                let _ = ItemEvent::read(&layout, &mut BitReader::new(&bytes[..len]));
            }
            if editable::find_in_game(layout.names(), place.1.name) == Some(place) {
                let mut w = BitWriter::new();
                change.write_wish(&layout, &mut w).expect("writes");
                let bytes = w.finish();
                let read = PropertyChange::read_wish(&layout, &mut BitReader::new(&bytes));
                assert_eq!(read, Ok(change));
            }
            let kind = std::mem::discriminant(&place.1.value);
            if !kinds.contains(&kind) {
                kinds.push(kind);
            }
        }
        assert_eq!(kinds.len(), 9, "every type");
    }

    /// What an original client sends when its player sets the channel of a headset.
    #[test]
    fn the_channel_of_a_headset() {
        let layout = layout("<Wearable/><WifiComponent/><ItemContainer/>");
        let body = b"\x07Channel\x2a\0\0\0";
        let read = PropertyChange::read_wish(&layout, &mut BitReader::new(body));
        let Ok(PropertyChange::Known { place, value }) = read else {
            panic!("{read:?}");
        };
        assert_eq!((place.0, place.1.name), (Some(1), "Channel"));
        assert_eq!(value, PropertyValue::Int(42));
        // What only the editor changes nobody can mean, and mods have their own.
        for name in [&b"\x05Range\0\0\0\0"[..], &b"\x05Thing\x01"[..]] {
            let read = PropertyChange::read_wish(&layout, &mut BitReader::new(name));
            assert!(
                matches!(read, Ok(PropertyChange::Unknown { .. })),
                "{read:?}"
            );
        }
        // A list that says it is longer than its message.
        let signals = self::layout("<ButtonTerminal/>");
        let mut w = BitWriter::new();
        w.write_ranged_i32(3, 0, 15);
        w.write_string("Signals");
        w.write_i32(i32::MAX);
        assert!(ItemEvent::read(&signals, &mut BitReader::new(&w.finish())).is_err());
    }
}
