// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Property effect values and the number rules effects and conditionals
//! share.
//! Rules: `docs/specs/status-effects.md` §6.1, `docs/specs/conditionals.md`
//! §2.2, §5.1.

/// A property effect's value, typed once at load (§6.1).
#[derive(Debug, Clone, PartialEq)]
pub enum PropertyValue {
    /// Text with a `.` that parses as a float.
    Float(f32),
    /// A 32-bit integer.
    Int(i32),
    /// `true` / `false` (trimmed, any case).
    Bool(bool),
    /// Anything else, as written.
    Str(String),
}

impl PropertyValue {
    /// Types an attribute's text (§6.1).
    pub fn parse(text: &str) -> Self {
        if text.contains('.')
            && let Some(f) = invariant_f32(text)
        {
            return Self::Float(f);
        }
        if let Some(i) = invariant_i32(text) {
            return Self::Int(i);
        }
        let t = text.trim().to_ascii_lowercase();
        if t == "true" {
            return Self::Bool(true);
        }
        if t == "false" {
            return Self::Bool(false);
        }
        Self::Str(text.to_owned())
    }

    /// The value as a float when it is a number.
    pub fn number(&self) -> Option<f32> {
        match self {
            Self::Float(f) => Some(*f),
            Self::Int(i) => Some(*i as f32),
            _ => None,
        }
    }

    /// The text the value was written as (numbers in their invariant
    /// form), for generic writes that parse text (§6.4 step 4).
    pub fn text(&self) -> String {
        match self {
            Self::Float(f) => f.to_string(),
            Self::Int(i) => i.to_string(),
            Self::Bool(b) => if *b { "True" } else { "False" }.to_owned(),
            Self::Str(s) => s.clone(),
        }
    }
}

/// An invariant float: white space around, a sign, digits with an optional
/// decimal point, an optional exponent; no group separators. Values past
/// the float range round to ±max as .NET does for in-range text like
/// `3.402823466E+38`, and to infinity beyond.
pub fn invariant_f32(text: &str) -> Option<f32> {
    let t = text.trim();
    if t.is_empty() {
        return None;
    }
    let body = t.strip_prefix(['+', '-']).unwrap_or(t);
    let mut digits = 0;
    let mut seen_exp = false;
    let mut chars = body.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '0'..='9' => digits += 1,
            '.' if !seen_exp => {}
            'e' | 'E' if !seen_exp && digits > 0 => {
                seen_exp = true;
                if matches!(chars.peek(), Some('+' | '-')) {
                    chars.next();
                }
                if !chars.peek().is_some_and(char::is_ascii_digit) {
                    return None;
                }
            }
            _ => return None,
        }
    }
    if digits == 0 || body.matches('.').count() > 1 {
        return None;
    }
    t.parse::<f32>().ok()
}

/// An invariant 32-bit integer: white space around and a sign allowed.
pub fn invariant_i32(text: &str) -> Option<i32> {
    let t = text.trim();
    let body = t.strip_prefix(['+', '-']).unwrap_or(t);
    if body.is_empty() || !body.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    t.parse::<i32>().ok()
}

/// The relative "nearly equal" test with ε = 10⁻⁴ (`conditionals.md`
/// §5.1): exact equality (also equal infinities); absolute when either
/// side is 0; true when both are tiny; else relative to |a| + |b|.
pub fn nearly_equal(a: f32, b: f32) -> bool {
    const EPS: f32 = 1e-4;
    if a == b {
        return true;
    }
    let diff = (a - b).abs();
    if a == 0.0 || b == 0.0 {
        return diff < EPS;
    }
    let sum = a.abs() + b.abs();
    if sum < EPS {
        return true;
    }
    diff / sum < EPS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn value_typing() {
        assert_eq!(PropertyValue::parse("-0.5"), PropertyValue::Float(-0.5));
        assert_eq!(PropertyValue::parse("5"), PropertyValue::Int(5));
        assert_eq!(PropertyValue::parse(" 7 "), PropertyValue::Int(7));
        assert_eq!(
            PropertyValue::parse("1e3"),
            PropertyValue::Str("1e3".into())
        );
        assert_eq!(
            PropertyValue::parse("3.402823466E+38"),
            PropertyValue::Float(f32::MAX)
        );
        assert_eq!(PropertyValue::parse("True"), PropertyValue::Bool(true));
        assert_eq!(PropertyValue::parse(" false "), PropertyValue::Bool(false));
        assert_eq!(
            PropertyValue::parse("-10,-15"),
            PropertyValue::Str("-10,-15".into())
        );
        assert_eq!(
            PropertyValue::parse("0,0,0,0"),
            PropertyValue::Str("0,0,0,0".into())
        );
        assert_eq!(PropertyValue::parse("1."), PropertyValue::Float(1.0));
        assert_eq!(
            PropertyValue::parse("All"),
            PropertyValue::Str("All".into())
        );
        // Out of the int range and without a dot: a string.
        assert_eq!(
            PropertyValue::parse("99999999999"),
            PropertyValue::Str("99999999999".into())
        );
    }

    #[test]
    fn nearly_equal_cases() {
        assert!(nearly_equal(0.0, 5e-5));
        assert!(!nearly_equal(0.0, 2e-4));
        assert!(nearly_equal(50.0, 50.004));
        assert!(!nearly_equal(50.0, 50.02));
        assert!(nearly_equal(f32::INFINITY, f32::INFINITY));
        assert!(!nearly_equal(f32::NAN, 1.0));
        assert!(nearly_equal(1e-6, 2e-6));
    }
}
