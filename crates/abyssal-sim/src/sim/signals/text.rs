// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Numbers in signal text: reading and writing floats and integers with
//! the invariant-culture rules the original's runtime uses.
//! Rules: `docs/specs/signals.md` §15.

/// White space the number parser trims (the runtime's leading/trailing
/// white-space set for number parsing).
fn is_number_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\u{b}' | '\u{c}' | '\r')
}

/// Trims number white space and trailing NUL characters (§15.1).
fn trim_number(s: &str) -> &str {
    s.trim_matches(is_number_space)
        .trim_end_matches('\0')
        .trim_matches(is_number_space)
}

/// True for `[+-]? digits* (. digits*)? ([eE] [+-]? digits+)?` with at
/// least one mantissa digit.
fn is_float_syntax(s: &str) -> bool {
    let b = s.as_bytes();
    let mut i = 0;
    if matches!(b.first(), Some(b'+' | b'-')) {
        i += 1;
    }
    let mut digits = 0;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
        digits += 1;
    }
    if i < b.len() && b[i] == b'.' {
        i += 1;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
            digits += 1;
        }
    }
    if digits == 0 {
        return false;
    }
    if i < b.len() && matches!(b[i], b'e' | b'E') {
        i += 1;
        if i < b.len() && matches!(b[i], b'+' | b'-') {
            i += 1;
        }
        let start = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        if i == start {
            return false;
        }
    }
    i == b.len()
}

/// "Float parse" (§15.1): `None` when the text is not a number; callers
/// decide whether that means 0 or "ignore". Overflow gives ±∞, underflow
/// ±0; the special names are compared case-insensitively.
pub fn parse_float(s: &str) -> Option<f32> {
    let t = trim_number(s);
    if is_float_syntax(t) {
        return t.parse::<f32>().ok();
    }
    // Matches original behaviour: the invariant culture's symbols.
    const SPECIAL: [(&str, f32); 6] = [
        ("Infinity", f32::INFINITY),
        ("-Infinity", f32::NEG_INFINITY),
        ("+Infinity", f32::INFINITY),
        ("NaN", f32::NAN),
        ("+NaN", f32::NAN),
        ("-NaN", f32::NAN),
    ];
    SPECIAL
        .iter()
        .find(|(name, _)| t.eq_ignore_ascii_case(name))
        .map(|&(_, v)| v)
}

/// Float parse with failure read as 0 (the common component rule).
pub fn parse_float_or_zero(s: &str) -> f32 {
    parse_float(s).unwrap_or(0.0)
}

/// The permissive "any" number style (§15.1: `set_delay`, custom interface
/// float inputs): group separators, currency symbol, parentheses, trailing
/// sign. Shared with the pump's signal inputs.
pub fn parse_any_float(s: &str) -> Option<f32> {
    crate::sim::machines::pump::parse_signal_number(s)
}

/// "Integer parse" (§15.3): white space, an optional leading sign and
/// decimal digits only, within 32-bit range.
pub fn parse_int(s: &str) -> Option<i32> {
    let t = trim_number(s);
    let digits = t.strip_prefix(['+', '-']).unwrap_or(t);
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    t.parse::<i32>().ok()
}

/// Shortest round-trip text of a finite non-zero magnitude as (digits,
/// decimal point position p with value = 0.d₁d₂… × 10ᵖ).
fn shortest_digits(exp_text: &str) -> (String, i32) {
    let (mantissa, exp) = exp_text.split_once('e').unwrap_or((exp_text, "0"));
    let digits: String = mantissa.chars().filter(|c| *c != '.').collect();
    let exp: i32 = exp.parse().unwrap_or(0);
    (digits, exp + 1)
}

/// Formats shortest digits with the general-format switch of §15.2.
fn general_text(negative: bool, digits: &str, p: i32, threshold: i32) -> String {
    let n = digits.len() as i32;
    let mut out = String::with_capacity(digits.len() + 8);
    if negative {
        out.push('-');
    }
    if p > threshold.max(n) || p < -3 {
        // Scientific: d.ddd E±xx.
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
        let p = p as usize;
        out.push_str(&digits[..p]);
        out.push('.');
        out.push_str(&digits[p..]);
    }
    out
}

// Matches original behaviour: the scientific switch of §15.2 (exponent
// position above 9 digits for single, 17 for double precision).
const FLOAT_THRESHOLD: i32 = 9;
const DOUBLE_THRESHOLD: i32 = 17;

/// "Float text" (§15.2): shortest round-trip digits of a 32-bit float.
pub fn float_text(v: f32) -> String {
    if v.is_nan() {
        return "NaN".to_owned();
    }
    if v.is_infinite() {
        return if v > 0.0 { "Infinity" } else { "-Infinity" }.to_owned();
    }
    if v == 0.0 {
        return if v.is_sign_negative() { "-0" } else { "0" }.to_owned();
    }
    let (digits, p) = shortest_digits(&format!("{:e}", v.abs()));
    general_text(v < 0.0, &digits, p, FLOAT_THRESHOLD)
}

/// Shortest round-trip text of a 64-bit double (§15.2, threshold 17).
pub fn double_text(v: f64) -> String {
    if v.is_nan() {
        return "NaN".to_owned();
    }
    if v.is_infinite() {
        return if v > 0.0 { "Infinity" } else { "-Infinity" }.to_owned();
    }
    if v == 0.0 {
        return if v.is_sign_negative() { "-0" } else { "0" }.to_owned();
    }
    let (digits, p) = shortest_digits(&format!("{:e}", v.abs()));
    general_text(v < 0.0, &digits, p, DOUBLE_THRESHOLD)
}

/// Cuts `s` to at most `max` UTF-16 code units (the original's string
/// length unit). A surrogate pair that would be split is dropped whole.
pub fn truncate_utf16(s: &mut String, max: usize) {
    let mut units = 0usize;
    for (i, c) in s.char_indices() {
        units += c.len_utf16();
        if units > max {
            s.truncate(i);
            return;
        }
    }
}

/// `s` cut to `max` UTF-16 code units, as a new string.
pub fn truncated_utf16(s: &str, max: usize) -> String {
    let mut out = s.to_owned();
    truncate_utf16(&mut out, max);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn float_parse_table() {
        assert_eq!(parse_float(" 2 "), Some(2.0));
        assert_eq!(parse_float(".5"), Some(0.5));
        assert_eq!(parse_float("5."), Some(5.0));
        assert_eq!(parse_float("-.5"), Some(-0.5));
        assert_eq!(parse_float("1,5"), None);
        assert_eq!(parse_float("1e39"), Some(f32::INFINITY));
        assert_eq!(parse_float("-1e39"), Some(f32::NEG_INFINITY));
        assert_eq!(parse_float("1e-50"), Some(0.0));
        assert!(parse_float("nan").is_some_and(f32::is_nan));
        assert!(parse_float("-NaN").is_some_and(f32::is_nan));
        assert_eq!(parse_float("INFINITY"), Some(f32::INFINITY));
        assert_eq!(parse_float("inf"), None);
        assert_eq!(parse_float(""), None);
        assert_eq!(parse_float("."), None);
        assert_eq!(parse_float("1e"), None);
        assert_eq!(parse_float("0x10"), None);
        assert_eq!(parse_float("1 0"), None);
        assert_eq!(parse_float("(5)"), None);
        assert_eq!(parse_float("5\0\0"), Some(5.0));
        assert!(parse_float("-0").is_some_and(|v| v == 0.0 && v.is_sign_negative()));
        assert_eq!(parse_float("+1E+2"), Some(100.0));
        assert_eq!(parse_float_or_zero("abc"), 0.0);
    }

    #[test]
    fn float_text_table() {
        // §15.2 examples.
        assert_eq!(float_text(1.0 / 3.0), "0.33333334");
        assert_eq!(float_text(0.1 + 0.2), "0.3");
        assert_eq!(float_text(1e8), "100000000");
        assert_eq!(float_text(1e9), "1E+09");
        assert_eq!(float_text(16_777_216.0), "16777216");
        assert_eq!(float_text(0.0001), "0.0001");
        assert_eq!(float_text(0.00001), "1E-05");
        assert_eq!(float_text(2_432_902_008_176_640_000.0), "2.432902E+18");
        assert_eq!(float_text(999_999.0), "999999");
        assert_eq!(float_text(123_456_789.0), "123456790");
        assert_eq!(float_text(3.402_823_5e38), "3.4028235E+38");
        assert_eq!(float_text(-0.0), "-0");
        assert_eq!(float_text(0.0), "0");
        assert_eq!(float_text(f32::NAN), "NaN");
        assert_eq!(float_text(f32::INFINITY), "Infinity");
        assert_eq!(float_text(f32::NEG_INFINITY), "-Infinity");
        assert_eq!(float_text(-1.5), "-1.5");
        assert_eq!(float_text(1_000_000.0), "1000000");
        assert_eq!(float_text(0.016_666_668), "0.016666668");
        assert_eq!(double_text(1e16), "10000000000000000");
        assert_eq!(double_text(1e17), "1E+17");
        assert_eq!(double_text(0.104_528_473_575_547_97), "0.10452847357554797");
    }

    /// §15.2: the digit limit is max(digit count, 9); scientific when the
    /// position p is above it or below −3.
    #[test]
    fn float_text_switch() {
        // p = 9 with one digit stays fixed; p = 10 switches.
        assert_eq!(float_text(1e8), "100000000");
        assert_eq!(float_text(-1e8), "-100000000");
        assert_eq!(float_text(1e9), "1E+09");
        assert_eq!(float_text(-1e9), "-1E+09");
        assert_eq!(float_text(1.5e9), "1.5E+09");
        assert_eq!(float_text(1_234_567_890.0), "1.234568E+09");
        assert_eq!(float_text(999_999_940.0), "999999940");
        assert_eq!(float_text(1e10), "1E+10");
        assert_eq!(float_text(1e-30), "1E-30");
        // p = −3 stays fixed, p = −4 switches.
        assert_eq!(float_text(0.000_123_4), "0.0001234");
        assert_eq!(float_text(0.000_012_34), "1.234E-05");
        // Doubles use 17.
        assert_eq!(double_text(1e8), "100000000");
        assert_eq!(double_text(1e9), "1000000000");
    }

    #[test]
    fn int_parse_table() {
        assert_eq!(parse_int(" 12 "), Some(12));
        assert_eq!(parse_int("-3"), Some(-3));
        assert_eq!(parse_int("+3"), Some(3));
        assert_eq!(parse_int("1.0"), None);
        assert_eq!(parse_int("1e3"), None);
        assert_eq!(parse_int(""), None);
        assert_eq!(parse_int("-"), None);
        assert_eq!(parse_int("2147483648"), None);
        assert_eq!(parse_int("-2147483648"), Some(i32::MIN));
    }

    #[test]
    fn utf16_truncation() {
        let mut s = String::from("héllo");
        truncate_utf16(&mut s, 3);
        assert_eq!(s, "hél");
        let mut s = String::from("a😀b");
        truncate_utf16(&mut s, 2);
        assert_eq!(s, "a", "a split surrogate pair is dropped");
        assert_eq!(truncated_utf16("abc", 10), "abc");
    }
}
