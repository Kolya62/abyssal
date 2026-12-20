// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Reading serialisable parameter fields from an element.
//!
//! Rules: `docs/specs/character-params.md` §1.2, `docs/specs/xml-reading.md`
//! §2 and §4 (the `[Serialize]` forms). Every field starts at its declared
//! default, then every attribute whose name matches the field (ignoring case)
//! is applied in document order, so with case duplicates the later one wins.

use abyssal_xml::{Element, values};

/// An enum read from XML by name (ignoring case).
pub(crate) trait XmlEnum: Copy + 'static {
    /// Names in declaration order; the position is the numeric value.
    const NAMES: &'static [(&'static str, Self)];
    /// Kind name for error messages.
    const KIND: &'static str;

    /// The variant with numeric value 0 (what an unloaded params object holds).
    fn zero() -> Self {
        Self::NAMES[0].1
    }

    /// Parses a name (ignoring case, surrounding whitespace allowed) or a
    /// numeric value of a declared variant.
    fn parse(value: &str) -> Option<Self> {
        let v = value.trim();
        if let Some((_, e)) = Self::NAMES.iter().find(|(n, _)| n.eq_ignore_ascii_case(v)) {
            return Some(*e);
        }
        let index: usize = v.parse().ok()?;
        Self::NAMES.get(index).map(|(_, e)| *e)
    }
}

/// A `[Serialize]` float: `.` decimal point, exponent allowed, no group
/// separators or `f` suffix; .NET's `NaN` / `Infinity` spellings accepted.
/// `None` leaves the field unchanged.
pub(crate) fn serialized_f32(value: &str) -> Option<f32> {
    let v = value.trim();
    let lower = v.to_ascii_lowercase();
    match lower.trim_start_matches(['+', '-']) {
        "nan" => return Some(f32::NAN),
        "infinity" | "∞" => {
            return Some(if lower.starts_with('-') {
                f32::NEG_INFINITY
            } else {
                f32::INFINITY
            });
        }
        _ => {}
    }
    if v.is_empty()
        || v.chars()
            .any(|c| c.is_ascii_alphabetic() && !matches!(c, 'e' | 'E'))
    {
        return None;
    }
    v.parse::<f32>().ok()
}

/// A `[Serialize]` int: plain integer form (surrounding whitespace, a
/// leading sign). `None` leaves the field unchanged.
pub(crate) fn serialized_i32(value: &str) -> Option<i32> {
    value.trim().parse().ok()
}

/// Reads fields of one element. In "unloaded" mode (a params object whose
/// file failed to load, §4.2 step 5) there are no attributes and every
/// default is zero, except NaN angle defaults, which stay NaN.
pub(crate) struct Reader<'a> {
    el: &'a Element,
    unloaded: bool,
    context: String,
    errors: &'a mut Vec<String>,
}

impl<'a> Reader<'a> {
    /// A reader for `el`; errors are pushed to `errors`, prefixed with
    /// `context`.
    pub(crate) fn new(el: &'a Element, context: String, errors: &'a mut Vec<String>) -> Self {
        Self {
            el,
            unloaded: false,
            context,
            errors,
        }
    }

    /// A reader with no attributes and zero defaults.
    pub(crate) fn unloaded(el: &'a Element, errors: &'a mut Vec<String>) -> Self {
        Self {
            el,
            unloaded: true,
            context: String::new(),
            errors,
        }
    }

    /// The element being read.
    pub(crate) fn element(&self) -> &'a Element {
        self.el
    }

    /// Values of every attribute named `name` (ignoring case), in document order.
    fn values(&self, name: &'a str) -> impl Iterator<Item = &'a str> + 'a {
        let el = self.el;
        let unloaded = self.unloaded;
        el.attributes
            .iter()
            .filter(move |(n, _)| !unloaded && n.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    /// Reports a value error for this element.
    pub(crate) fn report(&mut self, message: String) {
        self.errors.push(format!("{}: {message}", self.context));
    }

    /// Whether the element has an attribute named `name`.
    pub(crate) fn has(&self, name: &'a str) -> bool {
        self.values(name).next().is_some()
    }

    /// A float field; unparsable values are ignored silently.
    pub(crate) fn f32(&mut self, name: &'a str, default: f32) -> f32 {
        let mut v = if self.unloaded { 0.0 } else { default };
        for s in self.values(name) {
            if let Some(x) = serialized_f32(s) {
                v = x;
            }
        }
        v
    }

    /// A float field written in degrees and stored in radians; the
    /// conversion also applies to the default (§1.2 rule 1). A NaN default
    /// stays NaN even when unloaded.
    pub(crate) fn degrees(&mut self, name: &'a str, default_degrees: f32) -> f32 {
        let default = if self.unloaded && !default_degrees.is_nan() {
            0.0
        } else {
            default_degrees
        };
        let mut v = default;
        if !self.unloaded {
            for s in self.values(name) {
                if let Some(x) = serialized_f32(s) {
                    v = x;
                }
            }
        }
        v.to_radians()
    }

    /// A float field clamped by its setter, also when defaulted.
    pub(crate) fn clamped(&mut self, name: &'a str, default: f32, min: f32, max: f32) -> f32 {
        clamp(self.f32(name, default), min, max)
    }

    /// An int field; unparsable values are ignored silently.
    pub(crate) fn i32(&mut self, name: &'a str, default: i32) -> i32 {
        let mut v = if self.unloaded { 0 } else { default };
        for s in self.values(name) {
            if let Some(x) = serialized_i32(s) {
                v = x;
            }
        }
        v
    }

    /// A bool field: true only for `true` in any case, anything else false.
    pub(crate) fn bool(&mut self, name: &'a str, default: bool) -> bool {
        let mut v = !self.unloaded && default;
        for s in self.values(name) {
            v = values::parse_serialized_bool(s);
        }
        v
    }

    /// A two-component vector; a wrong component count is an error and
    /// gives (0, 0), not the default.
    pub(crate) fn vec2(&mut self, name: &'a str, default: [f32; 2]) -> [f32; 2] {
        let mut v = if self.unloaded { [0.0; 2] } else { default };
        let found: Vec<&str> = self.values(name).collect();
        for s in found {
            match values::parse_vec2(s) {
                Ok(x) => v = x,
                Err(e) => {
                    self.report(format!("attribute \"{name}\": {e}"));
                    v = [0.0; 2];
                }
            }
        }
        v
    }

    /// A string field, as written.
    pub(crate) fn string(&mut self, name: &'a str, default: &str) -> String {
        let mut v = if self.unloaded { "" } else { default };
        for s in self.values(name) {
            v = s;
        }
        v.to_owned()
    }

    /// An enum field; an unknown name is an error and keeps the current value.
    pub(crate) fn enumeration<E: XmlEnum>(&mut self, name: &'a str, default: E) -> E {
        let mut v = if self.unloaded { E::zero() } else { default };
        let found: Vec<&str> = self.values(name).collect();
        for s in found {
            match E::parse(s) {
                Some(x) => v = x,
                None => self.report(format!(
                    "attribute \"{name}\": invalid {} value {s:?}",
                    E::KIND
                )),
            }
        }
        v
    }
}

/// `f32::clamp` without its panic on NaN bounds; a NaN value stays NaN.
pub(crate) fn clamp(v: f32, min: f32, max: f32) -> f32 {
    if v < min {
        min
    } else if v > max {
        max
    } else {
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use abyssal_xml::Document;

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Abc {
        A,
        B,
    }

    impl XmlEnum for Abc {
        const NAMES: &'static [(&'static str, Self)] = &[("A", Abc::A), ("B", Abc::B)];
        const KIND: &'static str = "abc";
    }

    #[test]
    fn later_case_duplicate_wins_and_bad_values_follow_the_rules() {
        let doc = Document::parse(
            r#"<x Speed="1" speed="2" bad="1,5" B="yes" v="1,2,3" e="b" e2="zzz" i=" 4 " j="4.5"/>"#,
        )
        .unwrap();
        let mut errors = Vec::new();
        let mut r = Reader::new(&doc.root, "x".into(), &mut errors);
        assert_eq!(r.f32("SPEED", 0.0), 2.0);
        assert_eq!(r.f32("bad", 7.0), 7.0);
        assert!(!r.bool("b", true));
        assert_eq!(r.vec2("v", [1.0, 1.0]), [0.0, 0.0]);
        assert_eq!(r.enumeration("e", Abc::A), Abc::B);
        assert_eq!(r.enumeration("e2", Abc::B), Abc::B);
        assert_eq!(r.enumeration("missing", Abc::B), Abc::B);
        assert_eq!(r.i32("i", 0), 4);
        assert_eq!(r.i32("j", 9), 9);
        assert_eq!(errors.len(), 2, "{errors:?}");
    }

    #[test]
    fn serialized_floats() {
        assert!(serialized_f32("NaN").is_some_and(f32::is_nan));
        assert_eq!(serialized_f32("-Infinity"), Some(f32::NEG_INFINITY));
        assert_eq!(serialized_f32("1e2"), Some(100.0));
        assert_eq!(serialized_f32("-0"), Some(-0.0));
        assert_eq!(serialized_f32("1,5"), None);
        assert_eq!(serialized_f32("1.5f"), None);
    }

    #[test]
    fn unloaded_reader_zeroes_everything_but_nan_angles() {
        let doc = Document::parse(r#"<x a="5"/>"#).unwrap();
        let mut errors = Vec::new();
        let mut r = Reader::unloaded(&doc.root, &mut errors);
        assert_eq!(r.f32("a", 3.0), 0.0);
        assert!(r.degrees("h", f32::NAN).is_nan());
        assert_eq!(r.degrees("f", 30.0), 0.0);
        assert!(!r.bool("b", true));
        assert_eq!(r.vec2("v", [1.0, 1.0]), [0.0, 0.0]);
        assert_eq!(r.enumeration("e", Abc::B), Abc::A);
    }
}
