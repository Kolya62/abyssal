// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! `string.format`.

use super::Args;
use crate::error::Error;
use crate::host::{Host, Result, Values};
use crate::value::{Value, number_text};
use crate::vm::Vm;

/// What stands between `%` and the letter.
#[derive(Default)]
struct Form {
    left: bool,
    sign: Option<char>,
    zeros: bool,
    marked: bool,
    width: usize,
    precision: Option<usize>,
}

impl Form {
    /// Fills a text up to the width; zeros come after the sign.
    fn fill(&self, text: String, out: &mut String) {
        let missing = self.width.saturating_sub(text.chars().count());
        if self.left {
            out.push_str(&text);
            out.extend(std::iter::repeat_n(' ', missing));
        } else if self.zeros {
            let digits = text.trim_start_matches(['-', '+', ' ']);
            out.push_str(&text[..text.len() - digits.len()]);
            out.extend(std::iter::repeat_n('0', missing));
            out.push_str(digits);
        } else {
            out.extend(std::iter::repeat_n(' ', missing));
            out.push_str(&text);
        }
    }

    fn signed(&self, negative: bool, digits: &str) -> String {
        match (negative, self.sign) {
            (true, _) => format!("-{digits}"),
            (false, Some(sign)) => format!("{sign}{digits}"),
            (false, None) => digits.to_owned(),
        }
    }
}

/// The digits that come next; 99 at most.
fn number(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) -> usize {
    let mut number = 0;
    while let Some(digit) = chars.peek().and_then(|c| c.to_digit(10)) {
        number = (number * 10 + digit as usize).min(99);
        chars.next();
    }
    number
}

/// `1.5e+01`
fn exponential(v: f64, precision: usize) -> String {
    let text = format!("{v:.precision$e}");
    let (digits, exponent) = text.split_once('e').unwrap_or((&text, "0"));
    let (sign, exponent) = match exponent.strip_prefix('-') {
        Some(e) => ('-', e),
        None => ('+', exponent),
    };
    format!("{digits}e{sign}{exponent:0>2}")
}

/// `%g`: whichever of the two forms is shorter, without zeros at the end.
fn general(v: f64, precision: usize) -> String {
    let precision = precision.max(1);
    if v == 0.0 {
        return "0".to_owned();
    }
    let rounded = format!("{v:.*e}", precision - 1);
    let exponent = { rounded.split_once('e') }.map_or(0, |(_, e)| e.parse::<i32>().unwrap_or(0));
    let cut = |text: &str| {
        if text.contains('.') {
            text.trim_end_matches('0').trim_end_matches('.').to_owned()
        } else {
            text.to_owned()
        }
    };
    if exponent < -4 || exponent >= precision as i32 {
        let text = exponential(v, precision - 1);
        let (digits, exponent) = text.split_once('e').unwrap_or((&text, "+00"));
        return format!("{}e{exponent}", cut(digits));
    }
    cut(&format!(
        "{v:.*}",
        (precision as i32 - 1 - exponent).max(0) as usize
    ))
}

pub(super) fn format<H: Host>(
    vm: &mut Vm<H>,
    cx: &mut H::Context<'_>,
    args: Values<H>,
) -> Result<Values<H>, H> {
    let a = Args {
        name: "format",
        values: &args,
    };
    let template = a.text(0)?;
    let mut out = String::new();
    let mut chars = template.as_str().chars().peekable();
    let mut next = 0;
    while let Some(c) = chars.next() {
        if c != '%' {
            out.push(c);
            continue;
        }
        let mut form = Form::default();
        while let Some(&c) = chars.peek() {
            match c {
                '-' => form.left = true,
                '+' => form.sign = Some('+'),
                ' ' => form.sign = form.sign.or(Some(' ')),
                '0' => form.zeros = true,
                '#' => form.marked = true,
                _ => break,
            }
            chars.next();
        }
        form.width = number(&mut chars);
        if chars.peek() == Some(&'.') {
            chars.next();
            form.precision = Some(number(&mut chars));
        }
        let letter = chars.next();
        if letter == Some('%') {
            out.push('%');
            continue;
        }
        next += 1;
        if next >= args.len() {
            return Err(Error::new(format!(
                "bad argument #{} to 'format' (no value)",
                next + 1
            )));
        }
        let precision = form.precision.unwrap_or(6);
        let text = match letter {
            Some('d' | 'i') => {
                let v = a.number(next)?.trunc();
                let digits = format!("{:0>1$}", v.abs(), form.precision.unwrap_or(1));
                form.signed(v < 0.0, &digits)
            }
            Some('u') => a.number(next)?.trunc().abs().to_string(),
            Some('c') => {
                { char::from_u32(a.number(next)? as u32) }.map_or_else(String::new, String::from)
            }
            Some('x') => {
                let digits = format!("{:x}", a.number(next)? as i64);
                if form.marked {
                    format!("0x{digits}")
                } else {
                    digits
                }
            }
            Some('X') => {
                let digits = format!("{:X}", a.number(next)? as i64);
                if form.marked {
                    format!("0X{digits}")
                } else {
                    digits
                }
            }
            Some('o') => format!("{:o}", a.number(next)? as i64),
            Some(letter @ ('f' | 'F' | 'e' | 'E' | 'g' | 'G')) => {
                let v = a.number(next)?;
                let size = v.abs();
                let digits = match letter {
                    _ if !v.is_finite() => number_text(size),
                    'f' | 'F' => format!("{size:.precision$}"),
                    'e' | 'E' => exponential(size, precision),
                    _ => general(size, precision),
                };
                let digits = if letter.is_uppercase() {
                    digits.to_uppercase()
                } else {
                    digits
                };
                form.signed(v.is_sign_negative() && !v.is_nan(), &digits)
            }
            Some('s') => {
                form.zeros = false;
                let text = vm.text(cx, &a.get(next))?;
                match form.precision {
                    Some(most) => text.as_str().chars().take(most).collect(),
                    None => text.as_str().to_owned(),
                }
            }
            Some('q') => quoted(&a.get(next)),
            other => {
                let letter = other.map_or_else(String::new, String::from);
                return Err(Error::new(format!(
                    "invalid option '%{letter}' to 'format'"
                )));
            }
        };
        form.fill(text, &mut out);
    }
    Ok(vec![out.into()])
}

fn quoted<H: Host>(value: &Value<H>) -> String {
    let text = value
        .string()
        .map_or_else(String::new, |t| t.as_str().to_owned());
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' | '\\' | '\n' => out.extend(['\\', c]),
            '\r' => out.push_str("\\r"),
            '\0' => out.push_str("\\0"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}
