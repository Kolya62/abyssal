// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! A field of a character file: its type, its usual value, and how it is
//! written.
//! Rules: `docs/specs/character-editor/fields.md` §B.

use abyssal_xml::format::float_s;
use abyssal_xml::lossless::RawElement;
use abyssal_xml::values;

use crate::catalogue::Type;

/// A field.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Field {
    /// Its name, which is that of the attribute.
    pub name: &'static str,
    /// Its type.
    pub ty: Type,
    /// The value it has when the file says nothing.
    pub default: &'static str,
    /// It is in the panel.
    pub shown: bool,
    /// It cannot be changed there.
    pub read_only: bool,
    /// The least and the greatest value.
    pub range: Option<(f32, f32)>,
    /// Digits behind the point.
    pub digits: u8,
    /// What a click on plus adds; 0: as the field decides.
    pub step: f32,
    /// It is saved when it is not the usual value.
    pub saved: bool,
    /// The title that begins with it.
    pub section: Option<&'static str>,
}

impl Field {
    pub(super) const fn new(name: &'static str, ty: Type, default: &'static str) -> Self {
        Self {
            name,
            ty,
            default,
            shown: true,
            read_only: false,
            range: None,
            digits: 1,
            step: 0.0,
            saved: true,
            section: None,
        }
    }

    pub(super) const fn hidden(mut self) -> Self {
        self.shown = false;
        self
    }

    pub(super) const fn read_only(mut self) -> Self {
        self.read_only = true;
        self
    }

    pub(super) const fn range(mut self, least: f32, most: f32) -> Self {
        self.range = Some((least, most));
        self
    }

    pub(super) const fn digits(mut self, digits: u8) -> Self {
        self.digits = digits;
        self
    }

    pub(super) const fn step(mut self, step: f32) -> Self {
        self.step = step;
        self
    }

    pub(super) const fn not_saved(mut self) -> Self {
        self.saved = false;
        self
    }

    pub(super) const fn under(mut self, title: &'static str) -> Self {
        self.section = Some(title);
        self
    }

    /// A value as it is written (§B.2); `None`: it is no value of this type.
    #[must_use]
    pub fn text(&self, value: &str) -> Option<String> {
        let text = self.ty.text(value)?;
        let Some((least, most)) = self.range.filter(|_| self.ty == Type::Float) else {
            return Some(text);
        };
        let number = values::parse_f32(&text).ok().filter(|n| !n.is_nan());
        Some(number.map_or(text, |n| float_s(n.clamp(least, most))))
    }

    /// Its value in an element.
    #[must_use]
    pub fn value(&self, element: &RawElement) -> String {
        let own = element
            .attr(self.name)
            .map(|v| self.text(v).unwrap_or_else(|| v.to_owned()));
        own.unwrap_or_else(|| self.default.to_owned())
    }

    /// Whether a value is the usual one (§B.3).
    #[must_use]
    pub fn is_default(&self, value: &str) -> bool {
        value == self.default
            || self.text(value) == self.text(self.default) && self.text(value).is_some()
    }
}

/// How the fields of an element are written (§B.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Only what is not usual.
    Params,
    /// Also everything the panel shows.
    Entity,
    /// Everything.
    Full,
}

/// Writes one value into an element; whether it was one of the field.
pub fn set(element: &mut RawElement, field: &Field, value: &str, mode: Mode) -> bool {
    let Some(text) = field.text(value) else {
        return false;
    };
    element.remove_attr(field.name);
    let written = match mode {
        Mode::Params => !field.is_default(&text),
        Mode::Entity => field.shown || !field.is_default(&text),
        Mode::Full => true,
    };
    if written {
        element.set_attr(field.name, text);
    }
    true
}

/// Brings all fields of an element into the form its mode has; what is no field stays (§B.1).
pub fn settle(element: &mut RawElement, fields: &[&Field], mode: Mode) {
    for field in fields {
        let there = element.attr(field.name).is_some();
        let value = field.value(element);
        let wanted = match mode {
            Mode::Params => there && field.saved,
            Mode::Entity => field.shown || (there && field.saved),
            Mode::Full => true,
        };
        if wanted {
            set(element, field, &value, mode);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SPEED: Field = Field::new("Speed", Type::Float, "1").range(0.0, 10.0);
    const NAME: Field = Field::new("Name", Type::Text, "").hidden();

    #[test]
    fn usual_values_are_not_written() {
        let mut e = RawElement::new("limb");
        e.set_attr("speed", "3");
        e.set_attr("odd", "x");
        assert_eq!(SPEED.value(&e), "3");
        assert!(set(&mut e, &SPEED, "25", Mode::Params));
        assert_eq!(
            (e.attr_exact("Speed"), e.attr_exact("speed")),
            (Some("10"), None)
        );
        assert!(set(&mut e, &SPEED, "1.0", Mode::Params) && e.attr("Speed").is_none());
        assert!(!set(&mut e, &SPEED, "fast", Mode::Params));
        settle(&mut e, &[&SPEED, &NAME], Mode::Entity);
        assert_eq!((e.attr("Speed"), e.attr("Name")), (Some("1"), None));
        settle(&mut e, &[&SPEED, &NAME], Mode::Full);
        assert_eq!((e.attr("Name"), e.attr("odd")), (Some(""), Some("x")));
    }

    #[test]
    fn texts_of_values() {
        let text = |ty, value: &str| Field::new("X", ty, "").text(value);
        assert_eq!(text(Type::Rect, "1, 2,30,4.0").as_deref(), Some("1,2,30,4"));
        assert_eq!(text(Type::Bool, "TRUE").as_deref(), Some("True"));
        assert_eq!(text(Type::Vector, "1.50,-2").as_deref(), Some("1.5,-2"));
        assert_eq!(
            text(Type::Choice(&["Walk", "Run"]), "run").as_deref(),
            Some("Run")
        );
        assert_eq!(text(Type::Int, "many"), None);
    }
}
