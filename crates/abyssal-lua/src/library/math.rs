// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! `math`, with what LuaCs adds to it.

use super::{Args, add};
use crate::error::Error;
use crate::host::{Host, Native, Result, Values};
use crate::value::{TableId, Value};
use crate::vm::Vm;

/// A function of numbers.
macro_rules! of_numbers {
    ($vm:ident, $table:ident, $($name:literal => |$($arg:ident),+| $result:expr;)*) => {$(
        $vm.set_native($table, Native {
            name: $name,
            call: |_vm, _cx, args| {
                let a = Args { name: $name, values: &args };
                let mut place = 0..;
                $(let $arg = a.number(place.next().unwrap_or(0))?;)+
                Ok(vec![Value::Number($result)])
            },
        });
    )*};
}

pub(super) fn open<H: Host>(vm: &mut Vm<H>, table: TableId) {
    vm.set(table, "pi", std::f64::consts::PI);
    vm.set(table, "huge", f64::INFINITY);
    of_numbers! { vm, table,
        "abs" => |a| a.abs();
        "acos" => |a| a.acos();
        "asin" => |a| a.asin();
        "atan2" => |a, b| a.atan2(b);
        "ceil" => |a| a.ceil();
        "cos" => |a| a.cos();
        "cosh" => |a| a.cosh();
        "deg" => |a| a.to_degrees();
        "exp" => |a| a.exp();
        "floor" => |a| a.floor();
        "fmod" => |a, b| a % b;
        "ldexp" => |a, b| a * 2f64.powf(b);
        "log10" => |a| a.log10();
        "pow" => |a, b| a.powf(b);
        "rad" => |a| a.to_radians();
        "sin" => |a| a.sin();
        "sinh" => |a| a.sinh();
        "sqrt" => |a| a.sqrt();
        "tan" => |a| a.tan();
        "tanh" => |a| a.tanh();
        "lerp" => |a, b, t| a * (1.0 - t) + b * t;
        "clamp" => |v, low, high| low.max(high.min(v));
        "sign" => |v| if v >= 0.0 { 1.0 } else { -1.0 };
        "remap" => |v, a, b, c, d| c + (d - c) * ((v - a) / (b - a));
    }
    add(
        vm,
        table,
        &[
            ("atan", atan),
            ("frexp", frexp),
            ("log", log),
            ("max", max),
            ("min", min),
            ("modf", modf),
            ("random", random),
            ("randomseed", randomseed),
            ("round", round),
        ],
    );
}

fn atan<H: Host>(
    _vm: &mut Vm<H>,
    _cx: &mut H::Context<'_>,
    args: Values<H>,
) -> Result<Values<H>, H> {
    let a = Args {
        name: "atan",
        values: &args,
    };
    Ok(vec![a.number(0)?.atan2(a.number_or(1, 1.0)?).into()])
}

fn log<H: Host>(
    _vm: &mut Vm<H>,
    _cx: &mut H::Context<'_>,
    args: Values<H>,
) -> Result<Values<H>, H> {
    let a = Args {
        name: "log",
        values: &args,
    };
    let v = a.number(0)?;
    let base = a.number_or(1, std::f64::consts::E)?;
    let log = if base == std::f64::consts::E {
        v.ln()
    } else {
        v.log(base)
    };
    Ok(vec![log.into()])
}

fn round<H: Host>(
    _vm: &mut Vm<H>,
    _cx: &mut H::Context<'_>,
    args: Values<H>,
) -> Result<Values<H>, H> {
    let a = Args {
        name: "round",
        values: &args,
    };
    let unit = 10f64.powf(a.number_or(1, 0.0)?);
    Ok(vec![((a.number(0)? * unit + 0.5).floor() / unit).into()])
}

fn frexp<H: Host>(
    _vm: &mut Vm<H>,
    _cx: &mut H::Context<'_>,
    args: Values<H>,
) -> Result<Values<H>, H> {
    let a = Args {
        name: "frexp",
        values: &args,
    };
    let v = a.number(0)?;
    if v == 0.0 || !v.is_finite() {
        return Ok(vec![v.into(), 0.0.into()]);
    }
    let mut exponent = v.abs().log2().floor() + 1.0;
    let mut part = v / 2f64.powf(exponent);
    // The logarithm of a number just below a power of two can be rounded up.
    if part.abs() < 0.5 {
        exponent -= 1.0;
        part *= 2.0;
    }
    Ok(vec![part.into(), exponent.into()])
}

fn modf<H: Host>(
    _vm: &mut Vm<H>,
    _cx: &mut H::Context<'_>,
    args: Values<H>,
) -> Result<Values<H>, H> {
    let a = Args {
        name: "modf",
        values: &args,
    };
    let v = a.number(0)?;
    Ok(vec![v.trunc().into(), v.fract().into()])
}

fn best<H: Host>(
    name: &'static str,
    args: &Values<H>,
    choose: fn(f64, f64) -> f64,
) -> Result<Values<H>, H> {
    let a = Args { name, values: args };
    let mut best = a.number(0)?;
    for i in 1..args.len() {
        best = choose(best, a.number(i)?);
    }
    Ok(vec![best.into()])
}

fn max<H: Host>(
    _vm: &mut Vm<H>,
    _cx: &mut H::Context<'_>,
    args: Values<H>,
) -> Result<Values<H>, H> {
    best("max", &args, f64::max)
}

fn min<H: Host>(
    _vm: &mut Vm<H>,
    _cx: &mut H::Context<'_>,
    args: Values<H>,
) -> Result<Values<H>, H> {
    best("min", &args, f64::min)
}

fn random<H: Host>(
    vm: &mut Vm<H>,
    _cx: &mut H::Context<'_>,
    args: Values<H>,
) -> Result<Values<H>, H> {
    let a = Args {
        name: "random",
        values: &args,
    };
    // xorshift64*
    let mut x = vm.random;
    x ^= x >> 12;
    x ^= x << 25;
    x ^= x >> 27;
    vm.random = x;
    let unit = (x.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 11) as f64 / (1u64 << 53) as f64;
    if args.is_empty() {
        return Ok(vec![unit.into()]);
    }
    let (low, high) = if args.len() == 1 {
        (1.0, a.number(0)?)
    } else {
        (a.number(0)?, a.number(1)?)
    };
    let (low, high) = (low.floor(), high.floor());
    if low > high {
        let text = "bad argument #1 to 'random' (interval is empty)";
        return Err(Error::new(text));
    }
    Ok(vec![(low + (unit * (high - low + 1.0)).floor()).into()])
}

fn randomseed<H: Host>(
    vm: &mut Vm<H>,
    _cx: &mut H::Context<'_>,
    args: Values<H>,
) -> Result<Values<H>, H> {
    let a = Args {
        name: "randomseed",
        values: &args,
    };
    vm.seed(a.number(0)?.to_bits());
    Ok(Vec::new())
}
