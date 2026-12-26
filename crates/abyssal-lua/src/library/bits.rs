// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! `bit32`.

use super::{Args, add};
use crate::host::{Host, Native, Result, Values};
use crate::value::{TableId, Value};
use crate::vm::Vm;

/// A number as 32 bits: what is beyond them is cut off.
fn bits<H: Host>(a: &Args<'_, H>, i: usize) -> Result<u32, H> {
    Ok(a.number(i)?.rem_euclid(4_294_967_296.0) as u32)
}

/// Shifts to the left, by a negative number to the right.
fn shift(v: u32, by: i64) -> u32 {
    match by {
        0..32 => v << by,
        -31..0 => v >> -by,
        _ => 0,
    }
}

macro_rules! of_bits {
    ($vm:ident, $table:ident, $($name:literal => |$a:ident| $result:expr;)*) => {$(
        $vm.set_native($table, Native {
            name: $name,
            call: |_vm, _cx, args| {
                let $a = Args { name: $name, values: &args };
                Ok(vec![$result])
            },
        });
    )*};
}

fn all<H: Host>(a: &Args<'_, H>, begin: u32, with: fn(u32, u32) -> u32) -> Result<u32, H> {
    (0..a.values.len()).try_fold(begin, |sum, i| Ok(with(sum, bits(a, i)?)))
}

pub(super) fn open<H: Host>(vm: &mut Vm<H>, table: TableId) {
    of_bits! { vm, table,
        "band" => |a| all(&a, u32::MAX, |a, b| a & b)?.into();
        "btest" => |a| Value::Bool(all(&a, u32::MAX, |a, b| a & b)? != 0);
        "bor" => |a| all(&a, 0, |a, b| a | b)?.into();
        "bxor" => |a| all(&a, 0, |a, b| a ^ b)?.into();
        "bnot" => |a| (!bits(&a, 0)?).into();
        "lshift" => |a| shift(bits(&a, 0)?, a.number(1)? as i64).into();
        "rshift" => |a| shift(bits(&a, 0)?, -(a.number(1)? as i64)).into();
        "lrotate" => |a| bits(&a, 0)?.rotate_left(a.number(1)?.rem_euclid(32.0) as u32).into();
        "rrotate" => |a| bits(&a, 0)?.rotate_right(a.number(1)?.rem_euclid(32.0) as u32).into();
    }
    add(
        vm,
        table,
        &[
            ("arshift", arshift),
            ("extract", extract),
            ("replace", replace),
        ],
    );
}

fn arshift<H: Host>(
    _vm: &mut Vm<H>,
    _cx: &mut H::Context<'_>,
    args: Values<H>,
) -> Result<Values<H>, H> {
    let a = Args {
        name: "arshift",
        values: &args,
    };
    let (v, by) = (bits(&a, 0)?, a.number(1)? as i64);
    let shifted = if by < 0 {
        shift(v, -by)
    } else {
        (v as i32 >> by.min(31)) as u32
    };
    Ok(vec![shifted.into()])
}

/// The place of a field, and a number with that many bits set.
fn field<H: Host>(a: &Args<'_, H>, i: usize) -> Result<(u32, u32), H> {
    let from = a.number(i)?.clamp(0.0, 31.0) as u32;
    let width = a.number_or(i + 1, 1.0)?.clamp(1.0, f64::from(32 - from)) as u32;
    Ok((from, u32::MAX >> (32 - width)))
}

fn extract<H: Host>(
    _vm: &mut Vm<H>,
    _cx: &mut H::Context<'_>,
    args: Values<H>,
) -> Result<Values<H>, H> {
    let a = Args {
        name: "extract",
        values: &args,
    };
    let (from, mask) = field(&a, 1)?;
    Ok(vec![((bits(&a, 0)? >> from) & mask).into()])
}

fn replace<H: Host>(
    _vm: &mut Vm<H>,
    _cx: &mut H::Context<'_>,
    args: Values<H>,
) -> Result<Values<H>, H> {
    let a = Args {
        name: "replace",
        values: &args,
    };
    let (from, mask) = field(&a, 2)?;
    let kept = bits(&a, 0)? & !(mask << from);
    Ok(vec![(kept | ((bits(&a, 1)? & mask) << from)).into()])
}
