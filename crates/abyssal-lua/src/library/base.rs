// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! `print` and the other functions without a table of their own.

use super::{Args, add};
use crate::error::Error;
use crate::host::{Host, Native, Result, Values};
use crate::run::first;
use crate::value::{TableId, Value, Walk};
use crate::vm::Vm;

pub(super) fn open<H: Host>(vm: &mut Vm<H>, globals: TableId) {
    add(
        vm,
        globals,
        &[
            ("assert", assert),
            ("error", error),
            ("getmetatable", getmetatable),
            ("ipairs", ipairs),
            ("load", load),
            ("loadstring", load),
            ("next", next),
            ("pairs", pairs),
            ("pcall", pcall),
            ("rawequal", rawequal),
            ("rawget", rawget),
            ("rawlen", rawlen),
            ("rawset", rawset),
            ("select", select),
            ("setmetatable", setmetatable),
            ("tonumber", tonumber),
            ("tostring", tostring),
            ("type", type_of),
            ("unpack", super::table::unpack),
            ("xpcall", xpcall),
        ],
    );
}

fn assert<H: Host>(
    _vm: &mut Vm<H>,
    _cx: &mut H::Context<'_>,
    args: Values<H>,
) -> Result<Values<H>, H> {
    if args.first().is_some_and(Value::truthy) {
        return Ok(args);
    }
    Err(match args.into_iter().nth(1) {
        Some(value) if !value.is_nil() => Error::raised(value, 0),
        _ => Error::raised(Value::text("assertion failed!"), 0),
    })
}

fn error<H: Host>(
    _vm: &mut Vm<H>,
    _cx: &mut H::Context<'_>,
    args: Values<H>,
) -> Result<Values<H>, H> {
    let level = args.get(1).and_then(Value::number).unwrap_or(1.0);
    Err(Error::raised(first(args), level.max(0.0) as u32))
}

fn getmetatable<H: Host>(
    vm: &mut Vm<H>,
    _cx: &mut H::Context<'_>,
    args: Values<H>,
) -> Result<Values<H>, H> {
    let Some(Value::Table(id)) = args.first() else {
        return Ok(vec![Value::Nil]);
    };
    let Some(meta) = vm.tables.get(id.0).and_then(|t| t.meta) else {
        return Ok(vec![Value::Nil]);
    };
    let shown = vm.field(meta, "__metatable");
    Ok(vec![if shown.is_nil() { meta.into() } else { shown }])
}

fn setmetatable<H: Host>(
    vm: &mut Vm<H>,
    _cx: &mut H::Context<'_>,
    args: Values<H>,
) -> Result<Values<H>, H> {
    let a = Args {
        name: "setmetatable",
        values: &args,
    };
    let table = a.table(0)?;
    let meta = match a.get(1) {
        Value::Nil => None,
        _ => Some(a.table(1)?),
    };
    if vm.special(&Value::Table(table), "__metatable").is_some() {
        return Err(Error::new("cannot change a protected metatable"));
    }
    vm.set_metatable(table, meta);
    Ok(vec![table.into()])
}

/// The iterator of `ipairs`.
fn ipairs_next<H: Host>(
    vm: &mut Vm<H>,
    cx: &mut H::Context<'_>,
    args: Values<H>,
) -> Result<Values<H>, H> {
    let i = args.get(1).and_then(Value::number).unwrap_or(0.0) + 1.0;
    let value = vm.index(cx, &first(args), &Value::Number(i))?;
    Ok(if value.is_nil() {
        vec![Value::Nil]
    } else {
        vec![Value::Number(i), value]
    })
}

/// A loop over what an object has, with numbers from 1.
fn numbered<H: Host>(
    vm: &mut Vm<H>,
    cx: &mut H::Context<'_>,
    value: &Value<H>,
) -> Option<Values<H>> {
    let Value::Object(object) = value else {
        return None;
    };
    let items = H::items(vm, cx, object)?;
    let items = { items.into_iter().enumerate() }
        .map(|(i, v)| [Value::from(i + 1), v])
        .collect();
    Some(vec![Value::Walk(Walk { items }.into())])
}

fn ipairs<H: Host>(
    vm: &mut Vm<H>,
    cx: &mut H::Context<'_>,
    args: Values<H>,
) -> Result<Values<H>, H> {
    let value = first(args);
    if value.is_nil() {
        return Err(Error::argument(1, "ipairs", "table", &value));
    }
    if let Some(walk) = numbered(vm, cx, &value) {
        return Ok(walk);
    }
    let iterator = Native {
        name: "ipairs iterator",
        call: ipairs_next,
    };
    Ok(vec![iterator.into(), value, Value::Number(0.0)])
}

fn pairs<H: Host>(
    vm: &mut Vm<H>,
    cx: &mut H::Context<'_>,
    args: Values<H>,
) -> Result<Values<H>, H> {
    let value = first(args);
    if let Some(special) = vm.special(&value, "__pairs") {
        let mut values = vm.call(cx, &special, vec![value])?;
        values.resize(3, Value::Nil);
        return Ok(values);
    }
    if let Some(walk) = numbered(vm, cx, &value) {
        return Ok(walk);
    }
    if !matches!(value, Value::Table(_)) {
        return Err(Error::argument(1, "pairs", "table", &value));
    }
    let iterator = Native {
        name: "next",
        call: next,
    };
    Ok(vec![iterator.into(), value, Value::Nil])
}

fn next<H: Host>(
    vm: &mut Vm<H>,
    _cx: &mut H::Context<'_>,
    args: Values<H>,
) -> Result<Values<H>, H> {
    let a = Args {
        name: "next",
        values: &args,
    };
    let table = a.table(0)?;
    let found = vm.tables.get(table.0).and_then(|t| t.next(&a.get(1)));
    match found {
        Some(Some((key, value))) => Ok(vec![key, value]),
        Some(None) => Ok(vec![Value::Nil]),
        None => Err(Error::new("invalid key to 'next'")),
    }
}

fn pcall<H: Host>(
    vm: &mut Vm<H>,
    cx: &mut H::Context<'_>,
    mut args: Values<H>,
) -> Result<Values<H>, H> {
    if args.is_empty() {
        return Err(Error::argument(1, "pcall", "value", &Value::Nil));
    }
    let function = args.remove(0);
    Ok(match vm.call(cx, &function, args) {
        Ok(mut values) => {
            values.insert(0, Value::Bool(true));
            values
        }
        Err(error) => vec![Value::Bool(false), error.into_value()],
    })
}

fn xpcall<H: Host>(
    vm: &mut Vm<H>,
    cx: &mut H::Context<'_>,
    mut args: Values<H>,
) -> Result<Values<H>, H> {
    if args.len() < 2 {
        return Err(Error::argument(2, "xpcall", "function", &Value::Nil));
    }
    let function = args.remove(0);
    let handler = args.remove(0);
    Ok(match vm.call(cx, &function, args) {
        Ok(mut values) => {
            values.insert(0, Value::Bool(true));
            values
        }
        Err(error) => {
            let mut values = vm.call(cx, &handler, vec![error.into_value()])?;
            values.insert(0, Value::Bool(false));
            values
        }
    })
}

fn rawequal<H: Host>(
    _vm: &mut Vm<H>,
    _cx: &mut H::Context<'_>,
    args: Values<H>,
) -> Result<Values<H>, H> {
    Ok(vec![Value::Bool(args.first() == args.get(1))])
}

fn rawget<H: Host>(
    vm: &mut Vm<H>,
    _cx: &mut H::Context<'_>,
    args: Values<H>,
) -> Result<Values<H>, H> {
    let a = Args {
        name: "rawget",
        values: &args,
    };
    Ok(vec![vm.get(a.table(0)?, &a.get(1))])
}

fn rawset<H: Host>(
    vm: &mut Vm<H>,
    _cx: &mut H::Context<'_>,
    args: Values<H>,
) -> Result<Values<H>, H> {
    let a = Args {
        name: "rawset",
        values: &args,
    };
    let table = a.table(0)?;
    vm.raw_set(table, a.get(1), a.get(2))?;
    Ok(vec![table.into()])
}

fn rawlen<H: Host>(
    vm: &mut Vm<H>,
    _cx: &mut H::Context<'_>,
    args: Values<H>,
) -> Result<Values<H>, H> {
    Ok(vec![match args.first() {
        Some(Value::Str(text)) => super::string::length(text.as_str()).into(),
        Some(Value::Table(id)) => vm.len(*id).into(),
        _ => {
            let expected = "table or string";
            return Err(Error::argument(1, "rawlen", expected, &first(args)));
        }
    }])
}

fn select<H: Host>(
    _vm: &mut Vm<H>,
    _cx: &mut H::Context<'_>,
    mut args: Values<H>,
) -> Result<Values<H>, H> {
    let a = Args {
        name: "select",
        values: &args,
    };
    let count = args.len().saturating_sub(1);
    if matches!(a.get(0), Value::Str(s) if s.as_str() == "#") {
        return Ok(vec![count.into()]);
    }
    let from = a.number(0)?;
    let skip = if from < 0.0 {
        (count as f64 + from).max(-1.0) + 1.0
    } else {
        from
    };
    if skip < 1.0 {
        return Err(Error::new(
            "bad argument #1 to 'select' (index out of range)",
        ));
    }
    Ok(args.split_off((skip as usize).min(args.len())))
}

fn tonumber<H: Host>(
    _vm: &mut Vm<H>,
    _cx: &mut H::Context<'_>,
    args: Values<H>,
) -> Result<Values<H>, H> {
    let a = Args {
        name: "tonumber",
        values: &args,
    };
    if a.get(1).is_nil() {
        return Ok(vec![a.get(0).number().into()]);
    }
    let base = a.number(1)? as u32;
    if !(2..=36).contains(&base) {
        return Err(Error::new(
            "bad argument #2 to 'tonumber' (base out of range)",
        ));
    }
    let text = a.text(0)?;
    let digits = text.as_str().trim();
    let (sign, digits) = match digits.strip_prefix('-') {
        Some(rest) => (-1.0, rest),
        None => (1.0, digits),
    };
    let value = digits.chars().try_fold(0.0, |sum, c| {
        Some(sum * f64::from(base) + f64::from(c.to_digit(base)?))
    });
    let value = value.filter(|_| !digits.is_empty()).map(|v: f64| v * sign);
    Ok(vec![value.into()])
}

fn tostring<H: Host>(
    vm: &mut Vm<H>,
    cx: &mut H::Context<'_>,
    args: Values<H>,
) -> Result<Values<H>, H> {
    Ok(vec![vm.text(cx, &first(args))?.into()])
}

fn type_of<H: Host>(
    _vm: &mut Vm<H>,
    _cx: &mut H::Context<'_>,
    args: Values<H>,
) -> Result<Values<H>, H> {
    match args.first() {
        Some(value) => Ok(vec![value.type_name().into()]),
        None => Err(Error::argument(1, "type", "value", &Value::Nil)),
    }
}

fn load<H: Host>(vm: &mut Vm<H>, cx: &mut H::Context<'_>, args: Values<H>) -> Result<Values<H>, H> {
    let source = match args.first() {
        Some(Value::Str(text)) => text.as_str().to_owned(),
        // A function that gives one piece after another.
        Some(piece @ (Value::Function(_) | Value::Native(_))) => {
            let mut source = String::new();
            while let Some(text) = first(vm.call(cx, piece, Vec::new())?).string() {
                if text.as_str().is_empty() {
                    break;
                }
                source.push_str(text.as_str());
            }
            source
        }
        other => {
            let got = other.cloned().unwrap_or_default();
            return Err(Error::argument(1, "load", "string", &got));
        }
    };
    let name = args.get(1).and_then(Value::string);
    let name = name.as_ref().map_or("chunk", |n| n.as_str());
    Ok(
        match vm.load(&source, name.trim_start_matches(['=', '@'])) {
            Ok(function) => vec![function],
            Err(error) => vec![Value::Nil, error.to_string().into()],
        },
    )
}
