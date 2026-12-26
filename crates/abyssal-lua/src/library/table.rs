// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! `table`.

use super::{Args, add};
use crate::error::Error;
use crate::host::{Host, Result, Values};
use crate::run::first;
use crate::value::{TableId, Value};
use crate::vm::Vm;

pub(super) fn open<H: Host>(vm: &mut Vm<H>, table: TableId) {
    add(
        vm,
        table,
        &[
            ("concat", concat),
            ("insert", insert),
            ("pack", pack),
            ("remove", remove),
            ("sort", sort),
            ("unpack", unpack),
        ],
    );
}

fn concat<H: Host>(
    vm: &mut Vm<H>,
    cx: &mut H::Context<'_>,
    args: Values<H>,
) -> Result<Values<H>, H> {
    let a = Args {
        name: "concat",
        values: &args,
    };
    let table = a.table(0)?;
    let between = match a.get(1) {
        Value::Nil => crate::value::Str::new(""),
        _ => a.text(1)?,
    };
    let from = a.number_or(2, 1.0)? as i64;
    let to = a.number_or(3, vm.len(table) as f64)? as i64;
    let mut text = String::new();
    for i in from..=to {
        let value = vm.get(table, &Value::Number(i as f64));
        let piece = match &value {
            Value::Object(_) => vm.text(cx, &value)?,
            _ => value.string().ok_or_else(|| {
                let kind = value.type_name();
                Error::new(format!(
                    "invalid value (at index {i}) in table for 'concat': {kind}"
                ))
            })?,
        };
        if i > from {
            text.push_str(between.as_str());
        }
        text.push_str(piece.as_str());
    }
    Ok(vec![text.into()])
}

fn insert<H: Host>(
    vm: &mut Vm<H>,
    _cx: &mut H::Context<'_>,
    args: Values<H>,
) -> Result<Values<H>, H> {
    let a = Args {
        name: "insert",
        values: &args,
    };
    let table = a.table(0)?;
    let end = vm.len(table) + 1;
    let (at, value) = match args.len() {
        0 | 1 => return Err(Error::new("wrong number of arguments to 'insert'")),
        2 => (end, a.get(1)),
        _ => (a.number(1)? as usize, a.get(2)),
    };
    if at == 0 || at > end {
        let text = "bad argument #2 to 'insert' (position out of bounds)";
        return Err(Error::new(text));
    }
    if let Some(t) = vm.tables.get_mut(table.0) {
        if at < end {
            t.shift(at, true);
        }
        t.set(Value::Number(at as f64), value);
    }
    Ok(Vec::new())
}

fn remove<H: Host>(
    vm: &mut Vm<H>,
    _cx: &mut H::Context<'_>,
    args: Values<H>,
) -> Result<Values<H>, H> {
    let a = Args {
        name: "remove",
        values: &args,
    };
    let table = a.table(0)?;
    let length = vm.len(table);
    let at = a.number_or(1, length as f64)?;
    let value = vm.get(table, &Value::Number(at));
    if at >= 1.0
        && at <= length as f64
        && let Some(t) = vm.tables.get_mut(table.0)
    {
        t.shift(at as usize, false);
    }
    Ok(vec![value])
}

fn pack<H: Host>(
    vm: &mut Vm<H>,
    _cx: &mut H::Context<'_>,
    args: Values<H>,
) -> Result<Values<H>, H> {
    let count = args.len();
    let table = vm.list(args);
    vm.set(table, "n", count);
    Ok(vec![table.into()])
}

pub(super) fn unpack<H: Host>(
    vm: &mut Vm<H>,
    _cx: &mut H::Context<'_>,
    args: Values<H>,
) -> Result<Values<H>, H> {
    let a = Args {
        name: "unpack",
        values: &args,
    };
    let table = a.table(0)?;
    let from = a.number_or(1, 1.0)?;
    let to = a.number_or(2, vm.len(table) as f64)?;
    if to - from > 100_000.0 {
        return Err(Error::new("too many results to unpack"));
    }
    Ok((from as i64..=to as i64)
        .map(|i| vm.get(table, &Value::Number(i as f64)))
        .collect())
}

/// Sorts by halves, so that a comparison that makes no sense gives some order instead of an error.
fn sort<H: Host>(vm: &mut Vm<H>, cx: &mut H::Context<'_>, args: Values<H>) -> Result<Values<H>, H> {
    let a = Args {
        name: "sort",
        values: &args,
    };
    let table = a.table(0)?;
    let compare = a.get(1);
    let mut sorted = vm.items(table);
    let mut width = 1;
    while width < sorted.len() {
        let mut merged = Vec::with_capacity(sorted.len());
        for pair in sorted.chunks(width * 2) {
            let (left, right) = pair.split_at(width.min(pair.len()));
            let (mut left, mut right) = (left.iter().peekable(), right.iter().peekable());
            while let (Some(l), Some(r)) = (left.peek(), right.peek()) {
                let right_first = if compare.is_nil() {
                    vm.less(cx, r, l)?
                } else {
                    let pair = vec![(*r).clone(), (*l).clone()];
                    first(vm.call(cx, &compare, pair)?).truthy()
                };
                let next = if right_first {
                    right.next()
                } else {
                    left.next()
                };
                merged.extend(next.cloned());
            }
            merged.extend(left.chain(right).cloned());
        }
        sorted = merged;
        width *= 2;
    }
    if let Some(t) = vm.tables.get_mut(table.0) {
        for (i, value) in sorted.into_iter().enumerate() {
            t.set(Value::Number((i + 1) as f64), value);
        }
    }
    Ok(Vec::new())
}
