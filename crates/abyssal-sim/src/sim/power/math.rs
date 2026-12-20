// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Single-precision helpers with the NaN rules the solve depends on.
//! Rules: `docs/specs/power.md` §1.2.

/// The constant charge-accounting step: 1/60 stored in single precision
/// (0.016666668), §1.1.
pub const CONST_STEP: f32 = (1.0f64 / 60.0) as f32;

/// `a` if `a > b`, else `b` (either NaN → `b`).
pub fn xmax(a: f32, b: f32) -> f32 {
    if a > b { a } else { b }
}

/// `a` if `a < b`, else `b` (either NaN → `b`).
pub fn xmin(a: f32, b: f32) -> f32 {
    if a < b { a } else { b }
}

/// `v := hi` if `v > hi`, then `v := lo` if `v < lo`; NaN stays NaN.
pub fn xclamp(v: f32, lo: f32, hi: f32) -> f32 {
    let v = if v > hi { hi } else { v };
    if v < lo { lo } else { v }
}

/// Standard-library maximum: NaN propagates, +0 is larger than −0.
pub fn nmax(a: f32, b: f32) -> f32 {
    if a.is_nan() || b.is_nan() {
        f32::NAN
    } else if a == b {
        if a.is_sign_negative() { b } else { a }
    } else if a > b {
        a
    } else {
        b
    }
}

/// Standard-library minimum: NaN propagates, −0 is smaller than +0.
pub fn nmin(a: f32, b: f32) -> f32 {
    if a.is_nan() || b.is_nan() {
        f32::NAN
    } else if a == b {
        if a.is_sign_negative() { a } else { b }
    } else if a < b {
        a
    } else {
        b
    }
}

/// Standard-library clamp: `lo` if `v < lo`, `hi` if `v > hi`; NaN stays
/// NaN. (The original's clamp throws when `lo > hi`; here `lo` wins, see
/// `power.md` §16.)
pub fn nclamp(v: f32, lo: f32, hi: f32) -> f32 {
    if v < lo {
        lo
    } else if v > hi {
        hi
    } else {
        v
    }
}

/// Linear interpolation `a + (b − a) × t`.
pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Round half to even, as an integer (saturating; NaN → 0).
pub fn round_i32(v: f32) -> i32 {
    v.round_ties_even() as i32
}

/// Truncation toward zero, as an integer (saturating; NaN → 0).
pub fn trunc_i32(v: f32) -> i32 {
    v as i32
}

/// A `[Serialize]` float: `.` decimal point, exponent allowed, no group
/// separators or `f` suffix; `None` leaves the property unchanged
/// (`xml-reading.md` §4.3).
pub fn parse_serialized_f32(value: &str) -> Option<f32> {
    let v = value.trim();
    let lower = v.to_ascii_lowercase();
    match lower.trim_start_matches(['+', '-']) {
        "infinity" | "∞" => {
            return Some(if lower.starts_with('-') {
                f32::NEG_INFINITY
            } else {
                f32::INFINITY
            });
        }
        "nan" => return Some(f32::NAN),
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

/// A float signal value (invariant culture: group separators ignored);
/// `None` for unparsable, NaN and infinite values, which signal inputs
/// ignore (§6.5, §9).
pub fn parse_signal_f32(value: &str) -> Option<f32> {
    let v: String = value.trim().chars().filter(|c| *c != ',').collect();
    if v.is_empty()
        || v.chars()
            .any(|c| c.is_ascii_alphabetic() && !matches!(c, 'e' | 'E'))
    {
        return None;
    }
    v.parse::<f32>().ok().filter(|f| f.is_finite())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nan_rules() {
        assert_eq!(xmax(f32::NAN, 1.0), 1.0);
        assert!(xmax(1.0, f32::NAN).is_nan());
        assert_eq!(xmin(f32::NAN, 1000.0), 1000.0);
        assert!(xclamp(f32::NAN, 0.0, 1.0).is_nan());
        assert!(nmax(f32::NAN, 1.0).is_nan());
        assert!(nmin(1.0, f32::NAN).is_nan());
        assert!(nmax(-0.0, 0.0).is_sign_positive());
        assert!(nmin(0.0, -0.0).is_sign_negative());
        assert_eq!(CONST_STEP, 0.016_666_668);
    }

    #[test]
    fn rounding_and_parsing() {
        assert_eq!(round_i32(10.5), 10);
        assert_eq!(round_i32(11.5), 12);
        assert_eq!(round_i32(-2.5), -2);
        assert_eq!(trunc_i32(-2.7), -2);
        assert_eq!(parse_serialized_f32("1.5"), Some(1.5));
        assert_eq!(parse_serialized_f32("1e3"), Some(1000.0));
        assert_eq!(parse_serialized_f32("1,5"), None);
        assert_eq!(parse_serialized_f32("1.5f"), None);
        assert_eq!(parse_signal_f32("1,000"), Some(1000.0));
        assert_eq!(parse_signal_f32("NaN"), None);
        assert_eq!(parse_signal_f32("abc"), None);
    }
}
