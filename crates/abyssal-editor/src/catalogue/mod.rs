// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What can be edited: the properties of every kind of entity and component.
//! The property panel, the writer and undo use the same table.
//! Rules: `docs/specs/sub-editor/03-properties.md` §1 and Appendix A.

mod kinds;

use abyssal_xml::format::float_s;
use abyssal_xml::{color, values};

pub use kinds::*;

/// The type of a property, which decides its field and its text in a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Type {
    /// Yes or no.
    Bool,
    /// A whole number.
    Int,
    /// A number.
    Float,
    /// Two whole numbers.
    Point,
    /// A rectangle: x, y, width and height.
    Rect,
    /// Two numbers.
    Vector,
    /// Red, green, blue and alpha.
    Color,
    /// A text.
    Text,
    /// A name of the content.
    Identifier,
    /// Several texts.
    TextList,
    /// One of these names.
    Choice(&'static [&'static str]),
    /// Any of these names together.
    Flags(&'static [&'static str]),
}

impl Type {
    /// A value as the original writes it into a file (`docs/specs/sub-editor/06-saving.md` §5.2); `None`: it is no value of this type.
    #[must_use]
    pub fn text(self, value: &str) -> Option<String> {
        let numbers = |count: usize| -> Option<Vec<f32>> {
            let all: Option<Vec<f32>> = { value.split(',') }
                .map(|p| values::parse_f32(p.trim()).ok())
                .collect();
            all.filter(|a| a.len() == count)
        };
        let joined = |all: Vec<f32>| all.into_iter().map(float_s).collect::<Vec<_>>().join(",");
        match self {
            Type::Bool => {
                let yes = values::parse_bool(value).ok()?;
                Some(if yes { "True" } else { "False" }.to_owned())
            }
            Type::Int => values::parse_i32(value).ok().map(|v| v.to_string()),
            Type::Float => values::parse_f32(value.trim()).ok().map(float_s),
            Type::Point => {
                let all = numbers(2)?;
                Some(format!("{},{}", all[0] as i32, all[1] as i32))
            }
            Type::Rect => {
                let all: Vec<String> = numbers(4)?
                    .iter()
                    .map(|v| (*v as i32).to_string())
                    .collect();
                Some(all.join(","))
            }
            Type::Vector => numbers(2).map(joined),
            Type::Color => {
                let [r, g, b, a] = color::parse_color_or_white(value);
                Some(format!("{r},{g},{b},{a}"))
            }
            Type::Text | Type::Identifier | Type::TextList => Some(value.to_owned()),
            Type::Choice(names) => {
                let known = |n: &&&str| n.eq_ignore_ascii_case(value.trim());
                names.iter().find(known).map(|n| (*n).to_owned())
            }
            Type::Flags(_) => Some(value.to_owned()),
        }
    }
}

/// When a property with a condition is shown (§1.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum When {
    /// Only on a server, so never here.
    Server,
    /// The item can be swapped for another.
    Swappable,
    /// The prefab may be turned in the editor.
    Rotatable,
    /// The item feels the submarine's collisions.
    Impacts,
    /// The item can be picked up.
    Pickable,
    /// The item is a turret.
    Turret,
    /// It has a body now.
    HasBody,
    /// Its prefab has a body.
    BodyByDefault,
    /// The item can be attached to walls.
    Attachable,
    /// The item has a connection panel.
    HasPanel,
    /// A controller that stays on or off, with a connection panel.
    ToggleController,
    /// A door with buttons of its own.
    IntegratedButtons,
    /// The server allows radios to be linked to the chat.
    WifiChat,
}

/// Who may edit a property (§1.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    /// Only the editor.
    Editor,
    /// Players in a round too.
    InGame,
    /// Only when something holds; `anywhere`: in a round too.
    When(When, bool),
}

/// One property.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Property {
    /// Its name, which is also that of the attribute.
    pub name: &'static str,
    /// Its type.
    pub ty: Type,
    /// The default as it is written in a file; `None`: the prefab or the item decides.
    pub default: Option<&'static str>,
    /// Who may edit it.
    pub mark: Mark,
    /// The least and the greatest value.
    pub range: Option<(f32, f32)>,
    /// Digits behind the point.
    pub decimals: u8,
    /// What a click on plus adds; 0: as the field decides.
    pub step: f32,
    /// The field has plus and minus whatever its range.
    pub plus_minus: bool,
    /// The most letters.
    pub longest: Option<u16>,
    /// The two numbers are called "Min" and "Max" instead of X and Y.
    pub min_max: bool,
    /// The key of its name when it has none of its own.
    pub fallback: Option<&'static str>,
    /// Written when it is not the default, even if nobody could edit it.
    pub saved: bool,
    /// The item keeps its own value whatever its prefab says.
    pub own: bool,
    /// Goes along when the item is swapped.
    pub follows_swap: bool,
    /// What keys of texts for it begin with.
    pub translated: Option<&'static str>,
    /// The key of the title over it and what follows.
    pub header: Option<&'static str>,
}

impl Property {
    const fn new(name: &'static str, ty: Type, default: Option<&'static str>) -> Self {
        Self {
            name,
            ty,
            default,
            mark: Mark::Editor,
            range: None,
            decimals: 1,
            step: 0.0,
            plus_minus: false,
            longest: None,
            min_max: false,
            fallback: None,
            saved: true,
            own: false,
            follows_swap: false,
            translated: None,
            header: None,
        }
    }

    /// A property of something that is no item and no structure.
    pub(crate) const fn plain(name: &'static str, ty: Type, default: &'static str) -> Self {
        Self::new(name, ty, Some(default))
    }

    const fn in_game(mut self) -> Self {
        self.mark = Mark::InGame;
        self
    }

    const fn when(mut self, when: When, anywhere: bool) -> Self {
        self.mark = Mark::When(when, anywhere);
        self
    }

    const fn range(mut self, least: f32, most: f32) -> Self {
        self.range = Some((least, most));
        self
    }

    const fn decimals(mut self, digits: u8) -> Self {
        self.decimals = digits;
        self
    }

    const fn step(mut self, step: f32) -> Self {
        self.step = step;
        self
    }

    const fn plus_minus(mut self) -> Self {
        self.plus_minus = true;
        self
    }

    const fn longest(mut self, letters: u16) -> Self {
        self.longest = Some(letters);
        self
    }

    const fn min_max(mut self) -> Self {
        self.min_max = true;
        self
    }

    const fn fallback(mut self, key: &'static str) -> Self {
        self.fallback = Some(key);
        self
    }

    const fn not_saved(mut self) -> Self {
        self.saved = false;
        self
    }

    const fn own(mut self) -> Self {
        self.own = true;
        self
    }

    const fn follows_swap(mut self) -> Self {
        self.follows_swap = true;
        self
    }

    const fn translated(mut self, prefix: &'static str) -> Self {
        self.translated = Some(prefix);
        self
    }

    const fn header(mut self, key: &'static str) -> Self {
        self.header = Some(key);
        self
    }

    /// A value as the original writes it into a file; `None`: it is no value of this type.
    #[must_use]
    pub fn text(&self, value: &str) -> Option<String> {
        self.ty.text(value)
    }

    /// Whether two values are the same for the game, however they are written.
    #[must_use]
    pub fn same(&self, a: &str, b: &str) -> bool {
        a == b || self.text(a).is_some_and(|t| Some(t) == self.text(b))
    }
}

/// A kind of thing with properties.
#[derive(Debug)]
pub struct Kind {
    /// Its name, which keys of texts have (§2).
    pub name: &'static str,
    /// The more general kind it is one of.
    pub base: Option<&'static Kind>,
    /// The properties it adds.
    pub own: &'static [Property],
}

impl Kind {
    /// All properties with the kind that has them, the most special first. One that a special kind has again stands
    /// only there.
    pub fn properties(&'static self) -> impl Iterator<Item = (&'static Self, &'static Property)> {
        let mut kinds: Vec<&'static Self> = Vec::new();
        let mut next = Some(self);
        while let Some(kind) = next {
            kinds.push(kind);
            next = kind.base;
        }
        let of = kinds.clone();
        { kinds.into_iter().enumerate() }
            .flat_map(|(i, kind)| kind.own.iter().map(move |p| (i, kind, p)))
            .filter(move |(i, _, p)| {
                !{ of[..*i].iter() }.any(|k| k.own.iter().any(|o| o.name == p.name))
            })
            .map(|(_, kind, p)| (kind, p))
    }

    /// A property by its name, in any case.
    #[must_use]
    pub fn property(&'static self, name: &str) -> Option<&'static Property> {
        { self.properties() }
            .map(|(_, p)| p)
            .find(|p| p.name.eq_ignore_ascii_case(name))
    }
}

/// The kind of a component by the name of its element: the name of its type, with or without "Component".
#[must_use]
pub fn component(element: &str) -> &'static Kind {
    let is = |name: &str| {
        name.eq_ignore_ascii_case(element)
            || name
                .strip_suffix("Component")
                .is_some_and(|short| short.eq_ignore_ascii_case(element))
    };
    let known = COMPONENTS.iter().find(|(name, _)| is(name));
    known.map_or(&ITEM_COMPONENT, |(_, kind)| kind)
}

#[cfg(test)]
mod tests;
