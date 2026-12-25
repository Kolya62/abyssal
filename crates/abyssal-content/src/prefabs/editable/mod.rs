// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The properties of items and components that can be edited, in the submarine editor or during a
//! round, and that a server and its clients tell each other by name.
//!
//! Rules: `docs/specs/net-entity-events.md` §9.3, `docs/specs/sub-editor/03-properties.md` §1.

mod table;

use abyssal_xml::format::{bool_s, float_s};
use abyssal_xml::{color, values};

/// The type of a property.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PropertyType {
    /// A text or an identifier.
    Text,
    /// A number.
    Float,
    /// A whole number.
    Int,
    /// Yes or no.
    Bool,
    /// RGBA.
    Color,
    /// Two numbers.
    Vec2,
    /// Two whole numbers.
    Point,
    /// Texts.
    List,
    /// One of these, or several if they are powers of two.
    Enum(&'static [(&'static str, i32)]),
}

/// The value of a property.
#[derive(Debug, Clone, PartialEq)]
#[allow(missing_docs)] // As in `PropertyType`.
pub enum PropertyValue {
    Text(String),
    Float(f32),
    Int(i32),
    Bool(bool),
    Color([u8; 4]),
    Vec2([f32; 2]),
    Point([i32; 2]),
    List(Vec<String>),
    Enum(i32),
}

/// What has to hold for a property to be edited during a round.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Condition {
    /// This is the server of a round: players change it by what they do, not in an editor.
    Server,
    /// The item has a connection panel.
    HasPanel,
    /// The item has a controller that is a toggle, and a connection panel.
    ToggleController,
    /// The server allows linking radios to the chat.
    LinksToChat,
}

/// Where a property can be edited.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditMark {
    /// In the submarine editor only.
    Editor,
    /// Also during a round.
    InGame,
    /// In the submarine editor, under a condition.
    EditorsWhen,
    /// Everywhere, under a condition.
    When(Condition),
}

/// A property that can be edited.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Property {
    /// Its name as it is written.
    pub name: &'static str,
    /// Its type.
    pub value: PropertyType,
    /// Where it can be edited.
    pub mark: EditMark,
    /// The most characters of a text; 0: any number.
    pub most: usize,
    /// It is saved with the item.
    pub saved: bool,
}

/// A property and the component it belongs to; `None`: the item itself.
pub type Place = (Option<usize>, &'static Property);

/// The kind of an item itself.
const ITEM: &str = "item";
/// What every component has.
const ANY_COMPONENT: &str = "itemcomponent";

fn kind(name: &str) -> Option<&'static table::Kind> {
    table::KINDS.iter().find(|k| k.name == name)
}

/// The properties of a kind, its own first, then those of the more general kinds.
fn properties(name: &str) -> impl Iterator<Item = &'static Property> {
    let first = kind(name).or_else(|| {
        let relative = table::RELATIVES.iter().find(|(n, _)| *n == name);
        kind(relative.map_or(ANY_COMPONENT, |(_, general)| general))
    });
    std::iter::successors(first, |k| kind(k.general)).flat_map(|k| k.own)
}

/// The properties of an item whose components have these element names (lower case): its own, then
/// those of the components in order.
pub fn all<S: AsRef<str>>(components: &[S]) -> impl Iterator<Item = Place> {
    let own = properties(ITEM).map(|p| (None, p));
    let of_components = components.iter().enumerate();
    own.chain(of_components.flat_map(|(k, name)| {
        let of_component = properties(name.as_ref());
        of_component.map(move |p| (Some(k), p))
    }))
}

/// The property a server means by this name.
///
/// Matches original behaviour: of several components with a property of this name it is the first
/// one's.
#[must_use]
pub fn find<S: AsRef<str>>(components: &[S], name: &str) -> Option<Place> {
    all(components).find(|(_, p)| p.name.eq_ignore_ascii_case(name))
}

/// The property a client means by this name: one that can be edited during a round.
///
/// Matches original behaviour: those with a condition come first, whether or not it holds.
#[must_use]
pub fn find_in_game<S: AsRef<str>>(components: &[S], name: &str) -> Option<Place> {
    let named = |mark: fn(EditMark) -> bool| {
        all(components).find(|(_, p)| mark(p.mark) && p.name.eq_ignore_ascii_case(name))
    };
    named(|m| matches!(m, EditMark::EditorsWhen | EditMark::When(_)))
        .or_else(|| named(|m| m == EditMark::InGame))
}

/// The property of this very component, or of the item itself.
#[must_use]
pub fn of<S: AsRef<str>>(components: &[S], component: Option<usize>, name: &str) -> Option<Place> {
    let mut all = all(components);
    all.find(|(k, p)| *k == component && p.name.eq_ignore_ascii_case(name))
}

impl PropertyType {
    /// Reads a value as it is saved.
    #[must_use]
    pub fn parse(self, text: &str) -> Option<PropertyValue> {
        use PropertyValue as V;
        Some(match self {
            Self::Text => V::Text(text.to_owned()),
            Self::Float => V::Float(values::parse_f32(text).ok()?),
            Self::Int => V::Int(values::parse_i32(text).ok()?),
            Self::Bool => V::Bool(values::parse_serialized_bool(text)),
            Self::Color => V::Color(color::parse_color_or_white(text)),
            Self::Vec2 => V::Vec2(values::parse_vec2(text).ok()?),
            Self::Point => V::Point(values::parse_vec2(text).ok()?.map(|v| v as i32)),
            Self::List => V::List(text.split(';').map(str::to_owned).collect()),
            Self::Enum(names) => {
                let one = |t: &str| {
                    let known = names.iter().find(|(n, _)| n.eq_ignore_ascii_case(t));
                    known.map(|(_, v)| *v).or_else(|| t.parse().ok())
                };
                let parts: Option<Vec<i32>> = text.split(',').map(|t| one(t.trim())).collect();
                V::Enum(parts?.into_iter().fold(0, |all, v| all | v))
            }
        })
    }
}

impl Property {
    /// A value as it is saved.
    #[must_use]
    pub fn text(&self, value: &PropertyValue) -> String {
        match value {
            PropertyValue::Text(t) => t.clone(),
            PropertyValue::Float(v) => float_s(*v),
            PropertyValue::Int(v) => v.to_string(),
            PropertyValue::Bool(v) => bool_s(*v).to_owned(),
            PropertyValue::Color([r, g, b, a]) => format!("{r},{g},{b},{a}"),
            PropertyValue::Vec2([x, y]) => format!("{},{}", float_s(*x), float_s(*y)),
            PropertyValue::Point([x, y]) => format!("{x},{y}"),
            PropertyValue::List(list) => list.join(";"),
            PropertyValue::Enum(v) => self.names(*v),
        }
    }

    fn names(&self, value: i32) -> String {
        let PropertyType::Enum(names) = self.value else {
            return value.to_string();
        };
        if let Some((name, _)) = names.iter().find(|(_, v)| *v == value) {
            return (*name).to_owned();
        }
        let parts = names.iter().filter(|(_, v)| *v != 0 && value & v == *v);
        let known = parts.clone().fold(0, |all, (_, v)| all | v);
        if known != value || value == 0 {
            return value.to_string();
        }
        let parts: Vec<&str> = parts.map(|(n, _)| *n).collect();
        parts.join(", ")
    }

    /// The same value within what the property allows.
    #[must_use]
    pub fn fit(&self, value: PropertyValue) -> PropertyValue {
        match value {
            PropertyValue::Text(t) if self.most > 0 => {
                let units: Vec<u16> = t.encode_utf16().take(self.most).collect();
                PropertyValue::Text(String::from_utf16_lossy(&units))
            }
            other => other,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_leads_to_every_component() {
        for k in table::KINDS.iter().filter(|k| !k.general.is_empty()) {
            assert!(kind(k.general).is_some(), "{}", k.name);
        }
        for (name, general) in table::RELATIVES {
            assert!(kind(general).is_some() && kind(name).is_none(), "{name}");
        }
        let names: Vec<&str> = properties("relaycomponent").map(|p| p.name).collect();
        assert_eq!(names[..3], ["MaxPower", "IsOn", "CanBeOverloaded"]);
        assert_eq!(names.last(), Some(&"Msg"));
        // Kinds without own properties, and those of mods.
        let first = |name: &str| properties(name).next().map(|p| p.name);
        assert_eq!(first("addercomponent"), Some("ClampMax"));
        assert_eq!(first("somethingelse"), Some("PickingTime"));
    }

    #[test]
    fn a_name_means_the_first_property_of_that_name() {
        let headset = ["wearable", "wificomponent", "itemcontainer"];
        let (k, p) = find_in_game(&headset, "channel").expect("the channel");
        assert_eq!(
            (k, p.name, p.value),
            (Some(1), "Channel", PropertyType::Int)
        );
        // What only the editor changes a client cannot mean.
        assert!(find_in_game(&headset, "Range").is_none());
        assert_eq!(find(&headset, "range").map(|f| f.0), Some(Some(1)));
        assert_eq!(find(&headset, "Tags").map(|f| f.0), Some(None));
        // Two components have an output: that of the controller depends on something.
        let both = ["andcomponent", "controller"];
        assert_eq!(find(&both, "Output").map(|f| f.0), Some(Some(0)));
        assert_eq!(find_in_game(&both, "Output").map(|f| f.0), Some(Some(1)));
        assert_eq!(of(&both, Some(1), "output").map(|f| f.0), Some(Some(1)));
        assert!(of(&both, None, "output").is_none());
    }

    #[test]
    fn values_read_as_they_are_saved() {
        let sensor = ["motionsensor", "oscillatorcomponent", "nametag"];
        let read = |name: &str, text: &str| {
            let (_, p) = find(&sensor, name).expect("a property");
            let value = p.value.parse(text).expect("a value");
            assert_eq!(p.text(&value), text, "{name}");
            value
        };
        assert_eq!(read("Target", "Human, Pet"), PropertyValue::Enum(9));
        assert_eq!(read("OutputType", "Sine"), PropertyValue::Enum(2));
        assert_eq!(read("RangeX", "12.5"), PropertyValue::Float(12.5));
        assert_eq!(
            read("DetectOffset", "1,-2"),
            PropertyValue::Vec2([1.0, -2.0])
        );
        assert_eq!(read("IgnoreDead", "True"), PropertyValue::Bool(true));
        assert_eq!(
            read("GuiFrameOffset", "-7,8"),
            PropertyValue::Point([-7, 8])
        );
        let (_, name) = find(&sensor, "WrittenName").expect("a name tag");
        let long = PropertyValue::Text("x".repeat(40));
        assert_eq!(name.fit(long), PropertyValue::Text("x".repeat(32)));
    }
}
