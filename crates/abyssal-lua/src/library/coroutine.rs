// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Coroutines.

use super::add;
use crate::error::Error;
use crate::host::{Host, Native, Result, Values};
use crate::run::{Stop, first};
use crate::value::{TableId, ThreadId, Value};
use crate::vm::{Coroutine, Thread, Vm};

const YIELD: &str = "yield";

pub(super) fn open<H: Host>(vm: &mut Vm<H>, table: TableId) {
    add(
        vm,
        table,
        &[
            ("create", create),
            ("resume", resume),
            ("running", running),
            ("status", status),
            ("wrap", wrap),
            (YIELD, outside),
        ],
    );
}

/// Whether a function is `coroutine.yield`, which the machine does itself.
pub(crate) fn yields<H: Host>(native: &Native<H>) -> bool {
    native.name == YIELD
}

fn outside<H: Host>(
    _vm: &mut Vm<H>,
    _cx: &mut H::Context<'_>,
    _args: Values<H>,
) -> Result<Values<H>, H> {
    Err(Error::new("attempt to yield from outside a coroutine"))
}

fn made<H: Host>(vm: &mut Vm<H>, args: Values<H>) -> Result<ThreadId, H> {
    let function = first(args);
    if function.type_name() != "function" {
        return Err(Error::argument(1, "create", "function", &function));
    }
    Ok(ThreadId(vm.threads.insert(Coroutine::New(function))))
}

fn create<H: Host>(
    vm: &mut Vm<H>,
    _cx: &mut H::Context<'_>,
    args: Values<H>,
) -> Result<Values<H>, H> {
    Ok(vec![Value::Thread(made(vm, args)?)])
}

/// Lets a coroutine run until it gives something, ends or fails.
fn go_on<H: Host>(
    vm: &mut Vm<H>,
    cx: &mut H::Context<'_>,
    id: ThreadId,
    args: Values<H>,
) -> Result<Values<H>, H> {
    let Some(state) = vm.threads.get_mut(id.0) else {
        return Err(Error::new("cannot resume dead coroutine"));
    };
    let mut thread = Thread {
        stack: Vec::new(),
        frames: Vec::new(),
    };
    match std::mem::replace(state, Coroutine::Running) {
        Coroutine::New(function) => {
            let Value::Function(function) = function else {
                *state = Coroutine::Dead;
                return vm.call(cx, &function, args);
            };
            thread.stack.push(Value::Nil);
            thread.stack.extend(args);
            vm.enter(&mut thread, function, 1, crate::code::ALL)?;
        }
        Coroutine::Waiting(waiting, place, wanted) => {
            thread = waiting;
            thread.results(place, args, wanted);
        }
        Coroutine::Running => return Err(Error::new("cannot resume non-suspended coroutine")),
        Coroutine::Dead => {
            *state = Coroutine::Dead;
            return Err(Error::new("cannot resume dead coroutine"));
        }
    }
    let before = vm.current.replace(id);
    let result = vm.run(cx, &mut thread);
    vm.current = before;
    let (state, result) = match result {
        Ok(Stop::Returned(values)) => (Coroutine::Dead, Ok(values)),
        Ok(Stop::Gave(values, place, wanted)) => {
            (Coroutine::Waiting(thread, place, wanted), Ok(values))
        }
        Err(error) => (Coroutine::Dead, Err(error)),
    };
    if let Some(place) = vm.threads.get_mut(id.0) {
        *place = state;
    }
    result
}

fn resume<H: Host>(
    vm: &mut Vm<H>,
    cx: &mut H::Context<'_>,
    mut args: Values<H>,
) -> Result<Values<H>, H> {
    let Some(Value::Thread(id)) = args.first().cloned() else {
        return Err(Error::argument(1, "resume", "coroutine", &first(args)));
    };
    args.remove(0);
    Ok(match go_on(vm, cx, id, args) {
        Ok(mut values) => {
            values.insert(0, Value::Bool(true));
            values
        }
        Err(error) => vec![Value::Bool(false), error.into_value()],
    })
}

fn wrap<H: Host>(
    vm: &mut Vm<H>,
    _cx: &mut H::Context<'_>,
    args: Values<H>,
) -> Result<Values<H>, H> {
    let id = made(vm, args)?;
    // A table that runs it when it is called.
    let (table, meta) = (vm.new_table(), vm.new_table());
    vm.set(table, 1.0, Value::Thread(id));
    let call = Native {
        name: "__call",
        call: wrapped,
    };
    vm.set_native(meta, call);
    vm.set_metatable(table, Some(meta));
    Ok(vec![table.into()])
}

fn wrapped<H: Host>(
    vm: &mut Vm<H>,
    cx: &mut H::Context<'_>,
    mut args: Values<H>,
) -> Result<Values<H>, H> {
    let Some(Value::Table(table)) = args.first().cloned() else {
        return Err(Error::new("not a coroutine"));
    };
    args.remove(0);
    match vm.get(table, &Value::Number(1.0)) {
        Value::Thread(id) => go_on(vm, cx, id, args),
        _ => Err(Error::new("not a coroutine")),
    }
}

fn status<H: Host>(
    vm: &mut Vm<H>,
    _cx: &mut H::Context<'_>,
    args: Values<H>,
) -> Result<Values<H>, H> {
    let Some(Value::Thread(id)) = args.first() else {
        return Err(Error::argument(1, "status", "coroutine", &first(args)));
    };
    let text = match vm.threads.get(id.0) {
        Some(Coroutine::New(_) | Coroutine::Waiting(..)) => "suspended",
        Some(Coroutine::Running) if vm.current == Some(*id) => "running",
        Some(Coroutine::Running) => "normal",
        _ => "dead",
    };
    Ok(vec![text.into()])
}

fn running<H: Host>(
    vm: &mut Vm<H>,
    _cx: &mut H::Context<'_>,
    _args: Values<H>,
) -> Result<Values<H>, H> {
    let current = vm.current.map_or(Value::Nil, Value::Thread);
    let main = Value::Bool(current.is_nil());
    Ok(vec![current, main])
}
