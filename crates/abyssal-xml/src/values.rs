// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Attribute value parsing with the original's leniency.
//! Rules: `docs/specs/xml-reading.md` §3–4.
//!
//! Numbers always use `.` as the decimal separator and `,` as a group
//! separator (the original runs with invariant globalization). Each function
//! returns an error where the original reports one; the caller then applies
//! the original's fallback (default value, `false` or zero, as documented).
//! Colours and enums follow once the UI and prefab loading need them.

/// A value the original would report as invalid.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("invalid {kind} value {value:?}")]
pub struct ValueError {
    /// Expected kind of value.
    pub kind: &'static str,
    /// The text that failed to parse.
    pub value: String,
}

impl ValueError {
    /// An error for `value`, which should have been a `kind`.
    pub fn new(kind: &'static str, value: &str) -> Self {
        error(kind, value)
    }
}

fn error(kind: &'static str, value: &str) -> ValueError {
    ValueError {
        kind,
        value: value.to_owned(),
    }
}

/// Boolean as read by the original's attribute helpers: trimmed, any case,
/// `true` or `false`. Anything else is an error (the original then uses
/// `false`, not the default).
pub fn parse_bool(value: &str) -> Result<bool, ValueError> {
    let v = value.trim();
    if v.eq_ignore_ascii_case("true") {
        Ok(true)
    } else if v.eq_ignore_ascii_case("false") {
        Ok(false)
    } else {
        Err(error("bool", value))
    }
}

/// Boolean as read for serialized properties: true only for `true` in any
/// case (not trimmed); everything else is silently `false`.
pub fn parse_serialized_bool(value: &str) -> bool {
    value.eq_ignore_ascii_case("true")
}

/// Float as read by the attribute helpers: one trailing `f` is removed,
/// `,` group separators are ignored (`"1,5"` is 15), exponents and
/// `Infinity` are allowed.
pub fn parse_f32(value: &str) -> Result<f32, ValueError> {
    let v = value.trim();
    let (negative, digits) = match v.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, v.strip_prefix('+').unwrap_or(v)),
    };
    if digits.eq_ignore_ascii_case("infinity") {
        return Ok(if negative {
            f32::NEG_INFINITY
        } else {
            f32::INFINITY
        });
    }
    let v = v.strip_suffix('f').unwrap_or(v);
    parse_number(v)
        .map(|n| n as f32)
        .ok_or_else(|| error("float", value))
}

/// Integer as read by the attribute helpers: the permissive number form
/// (signs, parentheses for negative, group separators, exponent, a zero
/// fraction), and otherwise a float truncated toward zero (`"1.7"` is 1).
pub fn parse_i32(value: &str) -> Result<i32, ValueError> {
    parse_number(value)
        .map(f64::trunc)
        .filter(|n| (f64::from(i32::MIN)..=f64::from(i32::MAX)).contains(n))
        .map(|n| n as i32)
        .ok_or_else(|| error("int", value))
}

/// Parses the permissive .NET number form into an `f64`.
fn parse_number(value: &str) -> Option<f64> {
    let mut v: String = value
        .trim()
        .chars()
        .filter(|c| *c != ',' && *c != '¤')
        .collect();
    let mut negative = false;
    if v.starts_with('(') && v.ends_with(')') && v.len() >= 2 {
        negative = true;
        v = v[1..v.len() - 1].trim().to_owned();
    }
    if let Some(rest) = v.strip_suffix('-') {
        negative = !negative;
        v = rest.trim_end().to_owned();
    } else if let Some(rest) = v.strip_suffix('+') {
        v = rest.trim_end().to_owned();
    }
    // Rust accepts "inf"/"nan" spellings that .NET does not; reject them.
    if v.is_empty()
        || v.chars()
            .any(|c| c.is_ascii_alphabetic() && !matches!(c, 'e' | 'E'))
    {
        return None;
    }
    let n: f64 = v.parse().ok()?;
    Some(if negative { -n } else { n })
}

/// Splits a string list on `,` and the full-width comma `，`, trimming each
/// item. Empty items are kept, as the original's string lists do.
pub fn string_list(value: &str) -> impl Iterator<Item = &str> {
    value.split([',', '，']).map(str::trim)
}

/// Splits an identifier list like [`string_list`] but drops empty items.
pub fn identifier_list(value: &str) -> impl Iterator<Item = &str> {
    string_list(value).filter(|s| !s.is_empty())
}

/// Two components separated by `,`; a component that does not parse is 0.
/// Any other component count is an error (the original then uses zero).
pub fn parse_vec2(value: &str) -> Result<[f32; 2], ValueError> {
    let parts: Vec<f32> = value
        .split(',')
        .map(|c| parse_number(c).map_or(0.0, |n| n as f32))
        .collect();
    match parts.as_slice() {
        [x, y] => Ok([*x, *y]),
        _ => Err(error("vector2", value)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bools() {
        assert_eq!(parse_bool(" True "), Ok(true));
        assert_eq!(parse_bool("FALSE"), Ok(false));
        assert!(parse_bool("yes").is_err());
        assert!(parse_serialized_bool("TRUE"));
        assert!(!parse_serialized_bool(" true"));
    }

    #[test]
    fn floats_treat_comma_as_group_separator() {
        assert_eq!(parse_f32("1.5"), Ok(1.5));
        assert_eq!(parse_f32("1.5f"), Ok(1.5));
        assert_eq!(parse_f32("1,5"), Ok(15.0));
        assert_eq!(parse_f32("-2e2"), Ok(-200.0));
        assert!(parse_f32("abc").is_err());
        assert!(parse_f32("inf").is_err());
        assert_eq!(parse_f32("Infinity"), Ok(f32::INFINITY));
        assert_eq!(parse_f32("-infinity"), Ok(f32::NEG_INFINITY));
    }

    #[test]
    fn ints_are_permissive_and_truncate() {
        assert_eq!(parse_i32(" -3 "), Ok(-3));
        assert_eq!(parse_i32("1.7"), Ok(1));
        assert_eq!(parse_i32("-1.7"), Ok(-1));
        assert_eq!(parse_i32("(5)"), Ok(-5));
        assert_eq!(parse_i32("5-"), Ok(-5));
        assert_eq!(parse_i32("1,000"), Ok(1000));
        assert!(parse_i32("x").is_err());
        assert!(parse_i32("1e20").is_err());
    }

    #[test]
    fn lists() {
        assert_eq!(
            string_list("a, b,,c ，d").collect::<Vec<_>>(),
            ["a", "b", "", "c", "d"]
        );
        assert_eq!(
            identifier_list("a, b,,c ").collect::<Vec<_>>(),
            ["a", "b", "c"]
        );
    }

    #[test]
    fn vectors() {
        assert_eq!(parse_vec2("1.5, x"), Ok([1.5, 0.0]));
        assert!(parse_vec2("1,2,3").is_err());
    }
}
