// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! `json`, which LuaCs' scripts keep their settings in.
//!
//! A table with a list is written as a list, any other one as an object, an empty one too.

use super::{Args, add};
use crate::error::Error;
use crate::host::{Host, Result, Values};
use crate::value::{TableId, Value, number_text};
use crate::vm::Vm;

/// The most tables inside one another.
const DEEPEST: usize = 100;

pub(super) fn open<H: Host>(vm: &mut Vm<H>, table: TableId) {
    let functions: [(_, crate::host::Body<H>); 4] = [
        ("isnull", is_null),
        ("null", null),
        ("parse", parse),
        ("serialize", serialize),
    ];
    add(vm, table, &functions);
}

fn null<H: Host>(
    _vm: &mut Vm<H>,
    _cx: &mut H::Context<'_>,
    _args: Values<H>,
) -> Result<Values<H>, H> {
    Ok(vec![Value::Nil])
}

fn is_null<H: Host>(
    _vm: &mut Vm<H>,
    _cx: &mut H::Context<'_>,
    args: Values<H>,
) -> Result<Values<H>, H> {
    Ok(vec![Value::Bool(args.first().is_none_or(Value::is_nil))])
}

fn serialize<H: Host>(
    vm: &mut Vm<H>,
    _cx: &mut H::Context<'_>,
    args: Values<H>,
) -> Result<Values<H>, H> {
    let a = Args {
        name: "serialize",
        values: &args,
    };
    let mut out = String::new();
    write(vm, &a.table(0)?.into(), &mut out, 0)?;
    Ok(vec![out.into()])
}

fn write<H: Host>(vm: &Vm<H>, value: &Value<H>, out: &mut String, depth: usize) -> Result<(), H> {
    if depth > DEEPEST {
        return Err(Error::new("too many tables inside one another for JSON"));
    }
    match value {
        Value::Number(v) if v.is_finite() => out.push_str(&number_text(*v)),
        Value::Bool(v) => out.push_str(if *v { "true" } else { "false" }),
        Value::Str(text) => write_text(text.as_str(), out),
        Value::Table(id) if vm.len(*id) > 0 => {
            out.push('[');
            for (i, item) in vm.items(*id).iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write(vm, item, out, depth + 1)?;
            }
            out.push(']');
        }
        Value::Table(id) => {
            out.push('{');
            let mut first = true;
            for (key, value) in vm.pairs(*id) {
                let plain = matches!(
                    value,
                    Value::Number(_) | Value::Bool(_) | Value::Str(_) | Value::Table(_)
                );
                let (Some(key), true) = (key.string(), plain) else {
                    continue;
                };
                if !std::mem::take(&mut first) {
                    out.push(',');
                }
                write_text(key.as_str(), out);
                out.push(':');
                write(vm, &value, out, depth + 1)?;
            }
            out.push('}');
        }
        _ => out.push_str("null"),
    }
    Ok(())
}

fn write_text(text: &str, out: &mut String) {
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 32 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

fn parse<H: Host>(
    vm: &mut Vm<H>,
    _cx: &mut H::Context<'_>,
    args: Values<H>,
) -> Result<Values<H>, H> {
    let a = Args {
        name: "parse",
        values: &args,
    };
    let text = a.text(0)?;
    let mut reader = Reader {
        rest: text.as_str().trim_start_matches('\u{feff}'),
    };
    let value = reader.value(vm, 0)?;
    reader.blank();
    if !reader.rest.is_empty() {
        return Err(reader.wrong());
    }
    Ok(vec![value])
}

struct Reader<'a> {
    rest: &'a str,
}

impl<'a> Reader<'a> {
    fn blank(&mut self) {
        self.rest = self.rest.trim_start();
    }

    fn wrong<H: Host>(&self) -> Error<H> {
        let near: String = self.rest.chars().take(12).collect();
        Error::new(format!("invalid JSON near '{near}'"))
    }

    fn take(&mut self, sign: &str) -> bool {
        self.blank();
        let rest = self.rest.strip_prefix(sign);
        self.rest = rest.unwrap_or(self.rest);
        rest.is_some()
    }

    fn value<H: Host>(&mut self, vm: &mut Vm<H>, depth: usize) -> Result<Value<H>, H> {
        if depth > DEEPEST {
            return Err(Error::new("too many levels in JSON"));
        }
        if self.take("{") {
            let table = vm.new_table();
            while !self.take("}") {
                let key = self.text()?;
                if !self.take(":") {
                    return Err(self.wrong());
                }
                let value = self.value(vm, depth + 1)?;
                vm.set(table, key.as_str(), value);
                if !self.take(",") && !self.rest.trim_start().starts_with('}') {
                    return Err(self.wrong());
                }
            }
            return Ok(table.into());
        }
        if self.take("[") {
            let table = vm.new_table();
            let mut i = 0;
            while !self.take("]") {
                i += 1;
                let value = self.value(vm, depth + 1)?;
                vm.set(table, i, value);
                if !self.take(",") && !self.rest.trim_start().starts_with(']') {
                    return Err(self.wrong());
                }
            }
            return Ok(table.into());
        }
        for (word, value) in [
            ("null", Value::Nil),
            ("true", Value::Bool(true)),
            ("false", Value::Bool(false)),
        ] {
            if self.take(word) {
                return Ok(value);
            }
        }
        if self.rest.starts_with('"') {
            return Ok(self.text()?.into());
        }
        let end = { self.rest }
            .find(|c: char| !matches!(c, '0'..='9' | '+' | '-' | '.' | 'e' | 'E'))
            .unwrap_or(self.rest.len());
        let (number, rest) = self.rest.split_at(end);
        let value = number.parse::<f64>().map_err(|_| self.wrong())?;
        self.rest = rest;
        Ok(Value::Number(value))
    }

    fn text<H: Host>(&mut self) -> Result<String, H> {
        if !self.take("\"") {
            return Err(self.wrong());
        }
        let mut out = String::new();
        loop {
            let end = { self.rest }
                .find(['"', '\\'])
                .ok_or_else(|| Error::new("unfinished text in JSON"))?;
            let (plain, rest) = self.rest.split_at(end);
            out.push_str(plain);
            self.rest = &rest[1..];
            if rest.starts_with('"') {
                return Ok(out);
            }
            let sign = self.rest.chars().next().unwrap_or(' ');
            self.rest = &self.rest[sign.len_utf8().min(self.rest.len())..];
            out.push(match sign {
                '"' | '\\' | '/' => sign,
                'n' => '\n',
                'r' => '\r',
                't' => '\t',
                'b' => '\u{8}',
                'f' => '\u{c}',
                'u' => self.unicode()?,
                _ => return Err(self.wrong()),
            });
        }
    }

    /// Four hexadecimal digits; characters beyond them come as two such numbers.
    fn unicode<H: Host>(&mut self) -> Result<char, H> {
        let mut unit = || {
            let (digits, rest) = self.rest.split_at_checked(4)?;
            self.rest = rest;
            u32::from_str_radix(digits, 16).ok()
        };
        let code = match unit() {
            Some(high @ 0xd800..0xdc00) => {
                let low = self.rest.strip_prefix("\\u").and_then(|rest| {
                    let (digits, rest) = rest.split_at_checked(4)?;
                    self.rest = rest;
                    u32::from_str_radix(digits, 16).ok()
                });
                low.map(|low| {
                    0x10000 + ((high - 0xd800) << 10) + (low.wrapping_sub(0xdc00) & 0x3ff)
                })
            }
            code => code,
        };
        Ok(code.and_then(char::from_u32).unwrap_or('\u{fffd}'))
    }
}
