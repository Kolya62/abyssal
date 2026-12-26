// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! `os`: only the time.

use std::time::{SystemTime, UNIX_EPOCH};

use super::{Args, add};
use crate::host::{Host, Result, Values};
use crate::value::{TableId, Value};
use crate::vm::Vm;

pub(super) fn open<H: Host>(vm: &mut Vm<H>, table: TableId) {
    let functions: [(_, crate::host::Body<H>); 4] = [
        ("clock", clock),
        ("date", date),
        ("difftime", difftime),
        ("time", time),
    ];
    add(vm, table, &functions);
}

fn now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64())
}

fn clock<H: Host>(
    _vm: &mut Vm<H>,
    _cx: &mut H::Context<'_>,
    _args: Values<H>,
) -> Result<Values<H>, H> {
    // Scripts only compare two of them.
    Ok(vec![(now() % 1_000_000.0).into()])
}

fn difftime<H: Host>(
    _vm: &mut Vm<H>,
    _cx: &mut H::Context<'_>,
    args: Values<H>,
) -> Result<Values<H>, H> {
    let a = Args {
        name: "difftime",
        values: &args,
    };
    Ok(vec![(a.number(0)? - a.number_or(1, 0.0)?).into()])
}

/// Days since 1970 of a date of our calendar.
fn days(year: i64, month: i64, day: i64) -> i64 {
    // Years that begin in March have the odd day at their end.
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let of_era = year.rem_euclid(400);
    let of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719_468
}

/// The date of a day since 1970.
fn civil(days: i64) -> (i64, i64, i64) {
    let days = days + 719_468;
    let era = days.div_euclid(146_097);
    let of_era = days.rem_euclid(146_097);
    let year = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year + year / 4 - year / 100);
    let month = (5 * of_year + 2) / 153;
    let day = of_year - (153 * month + 2) / 5 + 1;
    let month = if month < 10 { month + 3 } else { month - 9 };
    let year = year + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

fn time<H: Host>(
    vm: &mut Vm<H>,
    _cx: &mut H::Context<'_>,
    args: Values<H>,
) -> Result<Values<H>, H> {
    let Some(Value::Table(table)) = args.first() else {
        return Ok(vec![now().floor().into()]);
    };
    let part = |name: &str, or: f64| vm.field(*table, name).number().unwrap_or(or) as i64;
    let day = days(part("year", 1970.0), part("month", 1.0), part("day", 1.0));
    let seconds = part("hour", 12.0) * 3600 + part("min", 0.0) * 60 + part("sec", 0.0);
    Ok(vec![((day * 86_400 + seconds) as f64).into()])
}

/// The date in universal time: the machine does not know the player's zone.
fn date<H: Host>(
    vm: &mut Vm<H>,
    _cx: &mut H::Context<'_>,
    args: Values<H>,
) -> Result<Values<H>, H> {
    let a = Args {
        name: "date",
        values: &args,
    };
    let form = match a.get(0) {
        Value::Nil => crate::value::Str::new("%c"),
        _ => a.text(0)?,
    };
    let form = form.as_str().trim_start_matches('!');
    let at = a.number_or(1, now())? as i64;
    let (day, second) = (at.div_euclid(86_400), at.rem_euclid(86_400));
    let (year, month, of_month) = civil(day);
    let (hour, minute, second) = (second / 3600, second / 60 % 60, second % 60);
    let of_year = day - days(year, 1, 1) + 1;
    // The first of January 1970 was a Thursday.
    let of_week = (day + 4).rem_euclid(7);
    if form == "*t" {
        let table = vm.new_table();
        let parts = [
            ("year", year),
            ("month", month),
            ("day", of_month),
            ("hour", hour),
            ("min", minute),
            ("sec", second),
            ("wday", of_week + 1),
            ("yday", of_year),
        ];
        for (name, value) in parts {
            vm.set(table, name, value as f64);
        }
        vm.set(table, "isdst", false);
        return Ok(vec![table.into()]);
    }
    let mut text = String::new();
    let mut form = form.chars();
    while let Some(c) = form.next() {
        if c != '%' {
            text.push(c);
            continue;
        }
        text.push_str(&match form.next() {
            Some('Y') => year.to_string(),
            Some('y') => format!("{:02}", year % 100),
            Some('m') => format!("{month:02}"),
            Some('d') => format!("{of_month:02}"),
            Some('H') => format!("{hour:02}"),
            Some('M') => format!("{minute:02}"),
            Some('S') => format!("{second:02}"),
            Some('j') => format!("{of_year:03}"),
            Some('w') => of_week.to_string(),
            Some('x' | 'D') => format!("{month:02}/{of_month:02}/{:02}", year % 100),
            Some('X' | 'T') => format!("{hour:02}:{minute:02}:{second:02}"),
            Some('F') => format!("{year}-{month:02}-{of_month:02}"),
            Some('c') => {
                format!("{year}-{month:02}-{of_month:02} {hour:02}:{minute:02}:{second:02}")
            }
            Some('%') => "%".to_owned(),
            Some(other) => format!("%{other}"),
            None => "%".to_owned(),
        });
    }
    Ok(vec![text.into()])
}
