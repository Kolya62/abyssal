// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Value text as the original writes it (invariant culture).
//! Rules: `docs/specs/save-format.md` §4.3 (paths X and S), float text of
//! `docs/specs/signals.md` §15.2.
//!
//! Path **X** is a typed attribute value formatted by the XML layer
//! (`true`, `INF`); path **S** is text made by the game itself (`True`,
//! `Infinity`). Both share the shortest round-trip digits.

// Matches original behaviour: the scientific switch of float text (exponent
// position above 9 digits for single, 17 for double precision).
const FLOAT_THRESHOLD: i32 = 9;
const DOUBLE_THRESHOLD: i32 = 17;

/// Shortest digits and decimal position p (value = 0.d₁d₂… × 10ᵖ) of a
/// finite non-zero magnitude, from Rust's shortest round-trip `{:e}` text.
fn shortest_digits(exp_text: &str) -> (String, i32) {
    let (mantissa, exp) = exp_text.split_once('e').unwrap_or((exp_text, "0"));
    let digits: String = mantissa.chars().filter(|c| *c != '.').collect();
    let exp: i32 = exp.parse().unwrap_or(0);
    (digits, exp + 1)
}

fn general_text(negative: bool, digits: &str, p: i32, threshold: i32) -> String {
    let n = i32::try_from(digits.len()).unwrap_or(i32::MAX);
    let mut out = String::with_capacity(digits.len() + 8);
    if negative {
        out.push('-');
    }
    if p > threshold.max(n) || p < -3 {
        out.push_str(&digits[..1]);
        if n > 1 {
            out.push('.');
            out.push_str(&digits[1..]);
        }
        let e = p - 1;
        out.push('E');
        out.push(if e < 0 { '-' } else { '+' });
        out.push_str(&format!("{:02}", e.unsigned_abs()));
    } else if p <= 0 {
        out.push_str("0.");
        for _ in 0..-p {
            out.push('0');
        }
        out.push_str(digits);
    } else if p >= n {
        out.push_str(digits);
        for _ in 0..(p - n) {
            out.push('0');
        }
    } else {
        let p = p.unsigned_abs() as usize;
        out.push_str(&digits[..p]);
        out.push('.');
        out.push_str(&digits[p..]);
    }
    out
}

fn finite_text(negative: bool, exp_text: &str, zero: bool, threshold: i32) -> String {
    if zero {
        return if negative { "-0" } else { "0" }.to_owned();
    }
    let (digits, p) = shortest_digits(exp_text);
    general_text(negative, &digits, p, threshold)
}

/// Float text, path S (`Infinity`, `-Infinity`, `NaN`).
pub fn float_s(v: f32) -> String {
    if v.is_nan() {
        return "NaN".to_owned();
    }
    if v.is_infinite() {
        return if v > 0.0 { "Infinity" } else { "-Infinity" }.to_owned();
    }
    finite_text(
        v.is_sign_negative(),
        &format!("{:e}", v.abs()),
        v == 0.0,
        FLOAT_THRESHOLD,
    )
}

/// Float text, path X (`INF`, `-INF`, `NaN`).
pub fn float_x(v: f32) -> String {
    if v.is_infinite() {
        return if v > 0.0 { "INF" } else { "-INF" }.to_owned();
    }
    float_s(v)
}

/// Double text, path X (threshold 17; `INF`, `-INF`, `NaN`).
pub fn double_x(v: f64) -> String {
    if v.is_nan() {
        return "NaN".to_owned();
    }
    if v.is_infinite() {
        return if v > 0.0 { "INF" } else { "-INF" }.to_owned();
    }
    finite_text(
        v.is_sign_negative(),
        &format!("{:e}", v.abs()),
        v == 0.0,
        DOUBLE_THRESHOLD,
    )
}

/// Boolean, path X (`true` / `false`).
pub fn bool_x(v: bool) -> &'static str {
    if v { "true" } else { "false" }
}

/// Boolean, path S (`True` / `False`).
pub fn bool_s(v: bool) -> &'static str {
    if v { "True" } else { "False" }
}

/// Reads a float written by either path: the attribute-helper form plus the
/// special values `INF`, `-INF`, `Infinity`, `-Infinity`, `NaN`.
pub fn parse_float_any(text: &str) -> Option<f32> {
    match text.trim() {
        "INF" | "Infinity" | "∞" => Some(f32::INFINITY),
        "-INF" | "-Infinity" | "-∞" => Some(f32::NEG_INFINITY),
        "NaN" => Some(f32::NAN),
        t => crate::values::parse_f32(t).ok(),
    }
}

/// Reads a double written by either path (see [`parse_float_any`]).
pub fn parse_double_any(text: &str) -> Option<f64> {
    match text.trim() {
        "INF" | "Infinity" | "∞" => Some(f64::INFINITY),
        "-INF" | "-Infinity" | "-∞" => Some(f64::NEG_INFINITY),
        "NaN" => Some(f64::NAN),
        t => {
            let t = t.strip_suffix('f').unwrap_or(t);
            if t.is_empty()
                || t.chars()
                    .any(|c| !(c.is_ascii_digit() || matches!(c, '.' | '-' | '+' | 'e' | 'E')))
            {
                return None;
            }
            t.parse().ok()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn float_text_examples() {
        assert_eq!(float_s(1.0 / 3.0), "0.33333334");
        assert_eq!(float_s(1e8), "100000000");
        assert_eq!(float_s(1e9), "1E+09");
        assert_eq!(float_s(0.0001), "0.0001");
        assert_eq!(float_s(0.00001), "1E-05");
        assert_eq!(float_s(-0.0), "-0");
        assert_eq!(float_s(123_456_789.0), "123456790");
        assert_eq!(float_s(f32::MAX), "3.4028235E+38");
        assert_eq!(float_s(f32::INFINITY), "Infinity");
        assert_eq!(float_x(f32::NEG_INFINITY), "-INF");
        assert_eq!(float_x(f32::NAN), "NaN");
        assert_eq!(float_s(48.264_797), "48.264797");
    }

    #[test]
    fn double_text_examples() {
        assert_eq!(double_x(44.332_828_521_728_516), "44.332828521728516");
        assert_eq!(double_x(1e16), "10000000000000000");
        assert_eq!(double_x(1e18), "1E+18");
        assert_eq!(double_x(0.0), "0");
        assert_eq!(double_x(f64::INFINITY), "INF");
    }

    #[test]
    fn parse_both_paths() {
        assert_eq!(parse_float_any("INF"), Some(f32::INFINITY));
        assert_eq!(parse_float_any("-Infinity"), Some(f32::NEG_INFINITY));
        assert!(parse_float_any("NaN").is_some_and(f32::is_nan));
        assert_eq!(parse_float_any("1E-05"), Some(0.00001));
        assert_eq!(
            parse_double_any("44.332828521728516"),
            Some(44.332_828_521_728_516)
        );
        assert_eq!(parse_double_any("x"), None);
        assert_eq!(bool_x(true), "true");
        assert_eq!(bool_s(false), "False");
    }
}
