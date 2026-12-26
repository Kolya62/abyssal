// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! `string`. Texts are counted in characters.

use super::pattern::{Caught, Match, find as find_pattern};
use super::{Args, add, format};
use crate::error::Error;
use crate::host::{Host, Native, Result, Values};
use crate::run::first;
use crate::value::{Str, TableId, Value};
use crate::vm::Vm;

pub(super) fn open<H: Host>(vm: &mut Vm<H>, table: TableId) {
    add(
        vm,
        table,
        &[
            ("byte", byte),
            ("char", char_of),
            ("contains", contains),
            ("endsWith", ends_with),
            ("find", find),
            ("format", format::format),
            ("gmatch", gmatch),
            ("gsub", gsub),
            ("len", len),
            ("lower", lower),
            ("match", match_),
            ("rep", rep),
            ("reverse", reverse),
            ("startsWith", starts_with),
            ("sub", sub),
            ("upper", upper),
        ],
    );
}

/// How many characters a text has.
pub(crate) fn length(text: &str) -> usize {
    if text.is_ascii() {
        text.len()
    } else {
        text.chars().count()
    }
}

/// Places counted from 1, or from the end if negative, as a range of a text with so many characters.
fn range(from: f64, to: f64, length: usize) -> std::ops::Range<usize> {
    let end = length as f64;
    let from = if from < 0.0 {
        (end + from + 1.0).max(1.0)
    } else {
        from.max(1.0)
    };
    let to = if to < 0.0 {
        end + to + 1.0
    } else {
        to.min(end)
    };
    if to < from {
        return 0..0;
    }
    from as usize - 1..to as usize
}

fn sub<H: Host>(
    _vm: &mut Vm<H>,
    _cx: &mut H::Context<'_>,
    args: Values<H>,
) -> Result<Values<H>, H> {
    let a = Args {
        name: "sub",
        values: &args,
    };
    let text = a.text(0)?;
    let text = text.as_str();
    let range = range(a.number_or(1, 1.0)?, a.number_or(2, -1.0)?, length(text));
    if text.is_ascii() {
        return Ok(vec![text.get(range).unwrap_or("").into()]);
    }
    let part: String = { text.chars() }
        .skip(range.start)
        .take(range.len())
        .collect();
    Ok(vec![part.into()])
}

fn byte<H: Host>(
    _vm: &mut Vm<H>,
    _cx: &mut H::Context<'_>,
    args: Values<H>,
) -> Result<Values<H>, H> {
    let a = Args {
        name: "byte",
        values: &args,
    };
    let text = a.text(0)?;
    let from = a.number_or(1, 1.0)?;
    let range = range(from, a.number_or(2, from)?, length(text.as_str()));
    let chars = text.as_str().chars().skip(range.start).take(range.len());
    Ok(chars.map(|c| Value::from(c as u32)).collect())
}

fn char_of<H: Host>(
    _vm: &mut Vm<H>,
    _cx: &mut H::Context<'_>,
    args: Values<H>,
) -> Result<Values<H>, H> {
    let a = Args {
        name: "char",
        values: &args,
    };
    let mut text = String::new();
    for i in 0..args.len() {
        let c = char::from_u32(a.number(i)? as u32);
        text.push(c.ok_or_else(|| Error::new("bad argument to 'char' (value out of range)"))?);
    }
    Ok(vec![text.into()])
}

macro_rules! of_text {
    ($($function:ident $name:literal => |$text:ident| $result:expr;)*) => {$(
        fn $function<H: Host>(
            _vm: &mut Vm<H>,
            _cx: &mut H::Context<'_>,
            args: Values<H>,
        ) -> Result<Values<H>, H> {
            let a = Args { name: $name, values: &args };
            let given = a.text(0)?;
            let $text = given.as_str();
            Ok(vec![$result.into()])
        }
    )*};
}

of_text! {
    len "len" => |text| length(text);
    lower "lower" => |text| text.to_lowercase();
    upper "upper" => |text| text.to_uppercase();
    reverse "reverse" => |text| text.chars().rev().collect::<String>();
}

macro_rules! of_two_texts {
    ($($function:ident $name:literal => $method:ident;)*) => {$(
        fn $function<H: Host>(
            _vm: &mut Vm<H>,
            _cx: &mut H::Context<'_>,
            args: Values<H>,
        ) -> Result<Values<H>, H> {
            let a = Args { name: $name, values: &args };
            let (text, part) = (a.text(0)?, a.text(1)?);
            Ok(vec![Value::Bool(text.as_str().$method(part.as_str()))])
        }
    )*};
}

of_two_texts! {
    contains "contains" => contains;
    starts_with "startsWith" => starts_with;
    ends_with "endsWith" => ends_with;
}

fn rep<H: Host>(
    _vm: &mut Vm<H>,
    _cx: &mut H::Context<'_>,
    args: Values<H>,
) -> Result<Values<H>, H> {
    let a = Args {
        name: "rep",
        values: &args,
    };
    let text = a.text(0)?;
    let count = a.number(1)?.max(0.0) as usize;
    let between = match a.get(2) {
        Value::Nil => Str::new(""),
        _ => a.text(2)?,
    };
    let size = (text.as_str().len() + between.as_str().len()).saturating_mul(count);
    if size > 50_000_000 {
        return Err(Error::new("resulting string too large"));
    }
    Ok(vec![
        vec![text.as_str(); count].join(between.as_str()).into(),
    ])
}

/// What the brackets of a match caught; without brackets the match itself.
fn caught<H: Host>(text: &[char], found: &Match, whole: bool) -> Values<H> {
    let part = |from: usize, to: usize| {
        let part: String = text.get(from..to).unwrap_or(&[]).iter().collect();
        Value::from(part)
    };
    if found.caught.is_empty() {
        return if whole {
            vec![part(found.from, found.to)]
        } else {
            Vec::new()
        };
    }
    { found.caught.iter() }
        .map(|c| match *c {
            Caught::Text(from, to) => part(from, to),
            Caught::Open(from) | Caught::Place(from) => Value::from(from + 1),
        })
        .collect()
}

/// The text, the pattern and the place to begin of `find` and `match`.
type Search = (Vec<char>, Vec<char>, usize);

fn search<H: Host>(a: &Args<'_, H>) -> Result<Option<Search>, H> {
    let text: Vec<char> = a.text(0)?.as_str().chars().collect();
    let pattern = a.text(1)?.as_str().chars().collect();
    let from = a.number_or(2, 1.0)?;
    let from = if from < 0.0 {
        (text.len() as f64 + from + 1.0).max(1.0)
    } else {
        from.max(1.0)
    } as usize;
    Ok((from <= text.len() + 1).then_some((text, pattern, from - 1)))
}

fn find<H: Host>(
    _vm: &mut Vm<H>,
    _cx: &mut H::Context<'_>,
    args: Values<H>,
) -> Result<Values<H>, H> {
    let a = Args {
        name: "find",
        values: &args,
    };
    let Some((text, pattern, from)) = search(&a)? else {
        return Ok(vec![Value::Nil]);
    };
    let plain = a.get(3).truthy() || !pattern.iter().any(|c| "^$*+?.([%-".contains(*c));
    if plain {
        let place = (from..=text.len()).find(|&i| text[i..].starts_with(&pattern));
        return Ok(place.map_or_else(
            || vec![Value::Nil],
            |i| vec![Value::from(i + 1), Value::from(i + pattern.len())],
        ));
    }
    let found = find_pattern(&text, &pattern, from).map_err(Error::new)?;
    Ok(found.map_or_else(
        || vec![Value::Nil],
        |m| {
            let mut values = vec![Value::from(m.from + 1), Value::from(m.to)];
            values.extend(caught(&text, &m, false));
            values
        },
    ))
}

fn match_<H: Host>(
    _vm: &mut Vm<H>,
    _cx: &mut H::Context<'_>,
    args: Values<H>,
) -> Result<Values<H>, H> {
    let a = Args {
        name: "match",
        values: &args,
    };
    let Some((text, pattern, from)) = search(&a)? else {
        return Ok(vec![Value::Nil]);
    };
    let found = find_pattern(&text, &pattern, from).map_err(Error::new)?;
    Ok(found.map_or_else(|| vec![Value::Nil], |m| caught(&text, &m, true)))
}

fn gmatch<H: Host>(
    vm: &mut Vm<H>,
    _cx: &mut H::Context<'_>,
    args: Values<H>,
) -> Result<Values<H>, H> {
    let a = Args {
        name: "gmatch",
        values: &args,
    };
    // The state is a table that is called.
    let (state, meta) = (vm.new_table(), vm.new_table());
    vm.set(state, 1.0, a.text(0)?);
    vm.set(state, 2.0, a.text(1)?);
    vm.set(state, 3.0, 0.0);
    let call = Native {
        name: "__call",
        call: gmatch_next,
    };
    vm.set_native(meta, call);
    vm.set_metatable(state, Some(meta));
    Ok(vec![state.into()])
}

fn gmatch_next<H: Host>(
    vm: &mut Vm<H>,
    _cx: &mut H::Context<'_>,
    args: Values<H>,
) -> Result<Values<H>, H> {
    let state = first(args);
    let Value::Table(state) = state else {
        return Ok(vec![Value::Nil]);
    };
    let part = |i: usize| vm.get(state, &Value::from(i));
    let chars = |v: Value<H>| -> Vec<char> {
        v.string()
            .map_or_else(Vec::new, |t| t.as_str().chars().collect())
    };
    let (text, pattern) = (chars(part(1)), chars(part(2)));
    let from = part(3).number().unwrap_or(0.0) as usize;
    if from > text.len() {
        return Ok(vec![Value::Nil]);
    }
    let Some(m) = find_pattern(&text, &pattern, from).map_err(Error::new)? else {
        vm.set(state, 3.0, text.len() + 1);
        return Ok(vec![Value::Nil]);
    };
    // After an empty match one character is left out.
    vm.set(state, 3.0, if m.to == m.from { m.to + 1 } else { m.to });
    Ok(caught(&text, &m, true))
}

fn gsub<H: Host>(vm: &mut Vm<H>, cx: &mut H::Context<'_>, args: Values<H>) -> Result<Values<H>, H> {
    let a = Args {
        name: "gsub",
        values: &args,
    };
    let text: Vec<char> = a.text(0)?.as_str().chars().collect();
    let pattern: Vec<char> = a.text(1)?.as_str().chars().collect();
    let with = a.get(2);
    let most = a.number_or(3, f64::INFINITY)?;
    let template: Vec<char> = match &with {
        Value::Str(_) | Value::Number(_) => a.text(2)?.as_str().chars().collect(),
        Value::Table(_) | Value::Function(_) | Value::Native(_) | Value::Object(_) => Vec::new(),
        other => {
            let expected = "string/function/table";
            return Err(Error::argument(3, "gsub", expected, other));
        }
    };
    let anchored = pattern.first() == Some(&'^');
    let mut out = String::new();
    let (mut place, mut count) = (0, 0u32);
    while f64::from(count) < most {
        let Some(m) = find_pattern(&text, &pattern, place).map_err(Error::new)? else {
            break;
        };
        count += 1;
        out.extend(&text[place..m.from]);
        let parts = caught::<H>(&text, &m, true);
        let whole: String = text[m.from..m.to].iter().collect();
        let new = match &with {
            Value::Str(_) | Value::Number(_) => {
                fill(&template, &whole, &parts, &mut out)?;
                Value::Str(Str::new(""))
            }
            Value::Table(_) => vm.index(cx, &with, &first(parts))?,
            function => first(vm.call(cx, function, parts)?),
        };
        match new.string() {
            Some(new) => out.push_str(new.as_str()),
            None if !new.truthy() => out.push_str(&whole),
            None => {
                let kind = new.type_name();
                return Err(Error::new(format!("invalid replacement value (a {kind})")));
            }
        }
        place = m.to;
        if m.to == m.from {
            out.extend(text.get(place));
            place += 1;
        }
        if place > text.len() || anchored {
            break;
        }
    }
    out.extend(text.get(place.min(text.len())..).unwrap_or(&[]));
    Ok(vec![out.into(), count.into()])
}

/// Writes a replacement: `%1` is what the first brackets caught, `%0` the whole match.
fn fill<H: Host>(
    template: &[char],
    whole: &str,
    parts: &Values<H>,
    out: &mut String,
) -> Result<(), H> {
    let mut chars = template.iter();
    while let Some(&c) = chars.next() {
        if c != '%' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('0') => out.push_str(whole),
            Some(c) if c.is_ascii_digit() => {
                let i = c.to_digit(10).unwrap_or(1) as usize;
                let part = parts.get(i - 1).and_then(Value::string);
                let part = part.ok_or_else(|| {
                    Error::new(format!("invalid capture index %{i} in replacement string"))
                })?;
                out.push_str(part.as_str());
            }
            Some(&c) => out.push(c),
            None => out.push('%'),
        }
    }
    Ok(())
}
