// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Runs the steps.

use std::cmp::Ordering;
use std::sync::Arc;

use crate::code::{ALL, Constant, From, Op, Proto};
use crate::error::Error;
use crate::host::{Arithmetic, Host, Result, Values};
use crate::library::coroutine;
use crate::value::{CellId, Closure, FunctionId, Str, Value, Walk, number_text};
use crate::vm::{Frame, Thread, Vm};

/// The most calls of functions inside one another.
const CALLS: usize = 20_000;

/// Why a thread has stopped.
pub(crate) enum Stop<H: Host> {
    /// Its first function has given back these.
    Returned(Values<H>),
    /// It gives these and waits; the values it gets go to this place, so many of them.
    Gave(Values<H>, usize, u16),
}

/// What a step does to the course of things.
enum Flow<H: Host> {
    On,
    /// The current function is another one.
    Changed,
    Stop(Box<Stop<H>>),
}

#[cold]
fn missing<H: Host>() -> Error<H> {
    Error::new("the script's stack is empty")
}

impl<H: Host> Thread<H> {
    #[inline(always)]
    fn pop(&mut self) -> Result<Value<H>, H> {
        self.stack.pop().ok_or_else(missing)
    }

    #[inline(always)]
    fn at(&self, place: usize) -> Result<&Value<H>, H> {
        self.stack.get(place).ok_or_else(missing)
    }

    #[inline(always)]
    fn put(&mut self, place: usize, value: Value<H>) -> Result<(), H> {
        *self.stack.get_mut(place).ok_or_else(missing)? = value;
        Ok(())
    }

    /// Puts results in the place of a call: so many of them, or all.
    pub(crate) fn results(&mut self, place: usize, values: Values<H>, wanted: u16) {
        self.stack.truncate(place);
        self.stack.extend(values);
        if wanted != ALL {
            self.stack.resize(place + usize::from(wanted), Value::Nil);
        }
    }
}

impl<H: Host> Vm<H> {
    /// Begins a call of a function whose arguments lie on the stack from a place on.
    pub(crate) fn enter(
        &mut self,
        thread: &mut Thread<H>,
        id: FunctionId,
        base: usize,
        wanted: u16,
    ) -> Result<(), H> {
        if thread.frames.len() >= CALLS {
            return Err(Error::new("stack overflow"));
        }
        self.spend()?;
        let Closure { proto, cells } = self.functions.get(id.0).cloned().ok_or_else(missing)?;
        let end = base + proto.parameters;
        let rest = if proto.rest && thread.stack.len() > end {
            thread.stack.split_off(end)
        } else {
            Vec::new()
        };
        thread.stack.resize(end, Value::Nil);
        thread.frames.push(Frame {
            proto,
            cells,
            base,
            next: 0,
            wanted,
            rest,
        });
        Ok(())
    }

    /// Scripts that never end are stopped.
    fn spend(&mut self) -> Result<(), H> {
        if self.patience == 0 {
            return Err(Error::new("the script runs for too long"));
        }
        self.patience -= 1;
        Ok(())
    }

    /// Runs a thread until its first function returns, or it gives something.
    pub(crate) fn run(
        &mut self,
        cx: &mut H::Context<'_>,
        thread: &mut Thread<H>,
    ) -> Result<Stop<H>, H> {
        loop {
            let Some(frame) = thread.frames.last() else {
                return Ok(Stop::Returned(std::mem::take(&mut thread.stack)));
            };
            let (proto, cells) = (Arc::clone(&frame.proto), Arc::clone(&frame.cells));
            let (base, mut next) = (frame.base, frame.next);
            let flow = loop {
                let Some(&op) = proto.code.get(next) else {
                    break Err(missing());
                };
                next += 1;
                match self.step(cx, thread, &proto, &cells, base, &mut next, op) {
                    Ok(Flow::On) => {}
                    other => break other,
                }
            };
            match flow {
                Ok(Flow::Stop(stop)) => return Ok(*stop),
                Ok(_) => {}
                Err(mut error) => {
                    // The function that ran notes its place first.
                    if let Some(frame) = thread.frames.last_mut()
                        && Arc::ptr_eq(&frame.proto, &proto)
                    {
                        frame.next = next;
                    }
                    for frame in thread.frames.iter().rev() {
                        let name = &frame.proto.name;
                        error.passes(&frame.proto.place(frame.next), name);
                    }
                    return Err(error);
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    #[inline(always)]
    fn step(
        &mut self,
        cx: &mut H::Context<'_>,
        thread: &mut Thread<H>,
        proto: &Arc<Proto>,
        cells: &[CellId],
        base: usize,
        next: &mut usize,
        op: Op,
    ) -> Result<Flow<H>, H> {
        let constant = |i: u16| match proto.constants.get(usize::from(i)) {
            Some(Constant::Number(v)) => Value::Number(*v),
            Some(Constant::Text(text)) => Value::Str(text.clone()),
            None => Value::Nil,
        };
        let name = |i: u16| match proto.constants.get(usize::from(i)) {
            Some(Constant::Text(text)) => Ok(text),
            _ => Err(missing()),
        };
        // Who asks, if this is about something of the game.
        if let Op::Index
        | Op::Field(_)
        | Op::SetIndex(_)
        | Op::Method(_)
        | Op::Call(..)
        | Op::CallMethod(..) = op
        {
            match &mut self.here {
                Some((of, place)) if Arc::ptr_eq(of, proto) => *place = *next,
                here => *here = Some((Arc::clone(proto), *next)),
            }
        }
        match op {
            Op::Nil => thread.stack.push(Value::Nil),
            Op::True => thread.stack.push(Value::Bool(true)),
            Op::False => thread.stack.push(Value::Bool(false)),
            Op::Constant(i) => thread.stack.push(constant(i)),
            Op::Local(slot) => {
                let value = thread.at(base + usize::from(slot))?.clone();
                thread.stack.push(value);
            }
            Op::SetLocal(slot) => {
                let value = thread.pop()?;
                thread.put(base + usize::from(slot), value)?;
            }
            Op::Shared(slot) => {
                let value = self.shared(thread, base + usize::from(slot))?;
                thread.stack.push(value);
            }
            Op::SetShared(slot) => {
                let value = thread.pop()?;
                if let Value::Cell(id) = thread.at(base + usize::from(slot))? {
                    *self.cells.get_mut(id.0).ok_or_else(missing)? = value;
                }
            }
            Op::Share(slot) => {
                let place = base + usize::from(slot);
                let value = std::mem::take(thread.stack.get_mut(place).ok_or_else(missing)?);
                let cell = self.new_cell(value);
                thread.put(place, Value::Cell(cell))?;
            }
            Op::Captured(i) => {
                let cell = cells.get(usize::from(i)).ok_or_else(missing)?;
                let value = self.cells.get(cell.0).ok_or_else(missing)?.clone();
                thread.stack.push(value);
            }
            Op::SetCaptured(i) => {
                let cell = cells.get(usize::from(i)).ok_or_else(missing)?;
                *self.cells.get_mut(cell.0).ok_or_else(missing)? = thread.pop()?;
            }
            Op::Global(i) => {
                let name = name(i)?;
                let mut value = self.field_str(self.globals(), name);
                if value.is_nil() {
                    let globals = Value::Table(self.globals());
                    value = self.index(cx, &globals, &Value::Str(name.clone()))?;
                }
                thread.stack.push(value);
            }
            Op::SetGlobal(i) => {
                let value = thread.pop()?;
                let globals = Value::Table(self.globals());
                self.set_index(cx, &globals, Value::Str(name(i)?.clone()), value)?;
            }
            Op::Index => {
                let key = thread.pop()?;
                let thing = thread.pop()?;
                let value = self.index(cx, &thing, &key)?;
                thread.stack.push(value);
            }
            Op::Field(i) => {
                let name = name(i)?;
                let thing = thread.pop()?;
                let known = match &thing {
                    Value::Table(id) => self.field_str(*id, name),
                    _ => Value::Nil,
                };
                let value = if known.is_nil() {
                    self.index(cx, &thing, &Value::Str(name.clone()))?
                } else {
                    known
                };
                thread.stack.push(value);
            }
            Op::SetIndex(slot) => {
                let value = thread.pop()?;
                let place = base + usize::from(slot);
                let (thing, key) = (thread.at(place)?.clone(), thread.at(place + 1)?.clone());
                self.set_index(cx, &thing, key, value)?;
            }
            Op::Method(i) => {
                let thing = thread.pop()?;
                let method = self.index(cx, &thing, &Value::Str(name(i)?.clone()))?;
                thread.stack.push(method);
                thread.stack.push(thing);
            }
            Op::Table => {
                let table = self.new_table();
                thread.stack.push(Value::Table(table));
            }
            Op::Items(slot, from) => {
                let place = base + usize::from(slot);
                let items = thread.stack.split_off((place + 1).min(thread.stack.len()));
                if let Value::Table(id) = thread.at(place)?
                    && let Some(table) = self.tables.get_mut(id.0)
                {
                    for (i, item) in items.into_iter().enumerate() {
                        table.set(Value::Number((usize::from(from) + i + 1) as f64), item);
                    }
                }
            }
            Op::Pair => {
                let value = thread.pop()?;
                let key = thread.pop()?;
                if let Some(Value::Table(id)) = thread.stack.last() {
                    self.raw_set(*id, key, value)?;
                }
            }
            Op::Function(i) => {
                let proto = proto.functions.get(usize::from(i)).ok_or_else(missing)?;
                let found = { proto.captures.iter() }.map(|from| match from {
                    From::Slot(slot) => match thread.at(base + usize::from(*slot))? {
                        Value::Cell(id) => Ok(*id),
                        _ => Err(missing()),
                    },
                    From::Captured(i) => cells.get(usize::from(*i)).copied().ok_or_else(missing),
                });
                let cells = found.collect::<Result<Arc<[CellId]>, H>>()?;
                let function = self.new_function(Closure {
                    proto: Arc::clone(proto),
                    cells,
                });
                thread.stack.push(Value::Function(function));
            }
            Op::Rest(wanted) => {
                let place = thread.stack.len();
                let rest = thread
                    .frames
                    .last()
                    .map_or_else(Vec::new, |f| f.rest.clone());
                thread.results(place, rest, wanted);
            }
            Op::Call(slot, wanted) | Op::CallMethod(slot, wanted) => {
                let place = base + usize::from(slot);
                let method = matches!(op, Op::CallMethod(..));
                return self.call_on(cx, thread, place, wanted, method, *next);
            }
            Op::Return(slot) => {
                let from = base + usize::from(slot);
                let values = thread.stack.split_off(from.min(thread.stack.len()));
                let wanted = thread.frames.pop().map_or(ALL, |f| f.wanted);
                thread.results(base.saturating_sub(1), values, wanted);
                return Ok(Flow::Changed);
            }
            Op::Keep(slot) => {
                let depth = base + usize::from(slot);
                thread.stack.resize(depth, Value::Nil);
            }
            Op::Jump(to) => {
                if (to as usize) < *next {
                    self.spend()?;
                }
                *next = to as usize;
            }
            Op::JumpIfNot(to) => {
                if !thread.pop()?.truthy() {
                    *next = to as usize;
                }
            }
            Op::JumpIfNotOr(to) | Op::JumpIfOr(to) => {
                let truthy = thread.stack.last().is_some_and(Value::truthy);
                if truthy == matches!(op, Op::JumpIfOr(_)) {
                    *next = to as usize;
                } else {
                    thread.pop()?;
                }
            }
            Op::Count(slot) => {
                let place = base + usize::from(slot);
                for (i, what) in ["initial", "limit", "step"].into_iter().enumerate() {
                    let Some(v) = thread.at(place + i)?.number() else {
                        return Err(Error::new(format!("'for' {what} value must be a number")));
                    };
                    thread.put(place + i, Value::Number(v))?;
                }
            }
            Op::CountOn(slot, out) => {
                let place = base + usize::from(slot);
                let read = |i: usize| match thread.stack.get(place + i) {
                    Some(Value::Number(v)) => *v,
                    _ => f64::NAN,
                };
                let (value, limit, step) = (read(0), read(1), read(2));
                let goes_on = if step > 0.0 {
                    value <= limit
                } else {
                    value >= limit
                };
                if goes_on {
                    thread.stack.push(Value::Number(value));
                } else {
                    *next = out as usize;
                }
            }
            Op::CountStep(slot) => {
                let place = base + usize::from(slot);
                if let (Value::Number(v), Value::Number(step)) =
                    (thread.at(place)?, thread.at(place + 2)?)
                {
                    let sum = Value::Number(v + step);
                    thread.put(place, sum)?;
                }
            }
            Op::Each(slot) => {
                let place = base + usize::from(slot);
                let over = thread.at(place)?.clone();
                let walk = match &over {
                    Value::Table(id) if self.special(&over, "__call").is_none() => self
                        .tables
                        .get(id.0)
                        .map(|t| t.iter().map(|(_, v)| [v.clone(), Value::Nil]).collect()),
                    Value::Object(object) => H::items(self, cx, object)
                        .map(|items| items.into_iter().map(|v| [v, Value::Nil]).collect()),
                    _ => None,
                };
                if let Some(items) = walk {
                    thread.put(place, Value::Walk(Arc::new(Walk { items })))?;
                    thread.put(place + 2, Value::Nil)?;
                }
            }
            Op::EachCall(slot, wanted) => {
                let place = base + usize::from(slot);
                if let Value::Walk(walk) = thread.at(place)? {
                    // The third value counts the rounds.
                    let round = thread.at(place + 2)?.number().unwrap_or(0.0);
                    let given = walk.items.get(round as usize).cloned();
                    let values = given.map_or_else(Vec::new, Vec::from);
                    thread.put(place + 2, Value::Number(round + 1.0))?;
                    thread.results(place + 3, values, wanted);
                    return Ok(Flow::On);
                }
                for i in 0..3 {
                    let value = thread.at(place + i)?.clone();
                    thread.stack.push(value);
                }
                return self.call_on(cx, thread, place + 3, wanted, false, *next);
            }
            Op::EachOn(slot, out) => {
                let place = base + usize::from(slot);
                let first = thread.at(place + 3)?.clone();
                if first.is_nil() {
                    thread.stack.truncate(place + 3);
                    *next = out as usize;
                } else if !matches!(thread.at(place)?, Value::Walk(_)) {
                    thread.put(place + 2, first)?;
                }
            }
            Op::Arithmetic(what) => {
                let b = thread.pop()?;
                let a = thread.pop()?;
                let value = match (&a, &b) {
                    (Value::Number(a), Value::Number(b)) => Value::Number(calculate(what, *a, *b)),
                    _ => self.arithmetic(cx, what, &a, &b)?,
                };
                thread.stack.push(value);
            }
            Op::Equal(wanted) => {
                let b = thread.pop()?;
                let a = thread.pop()?;
                let equal = self.equal(cx, &a, &b)?;
                thread.stack.push(Value::Bool(equal == wanted));
            }
            Op::Less | Op::LessEqual => {
                let b = thread.pop()?;
                let a = thread.pop()?;
                let result = if op == Op::Less {
                    self.less(cx, &a, &b)?
                } else {
                    self.less_equal(cx, &a, &b)?
                };
                thread.stack.push(Value::Bool(result));
            }
            Op::Swap => {
                let top = thread.stack.len();
                if top >= 2 {
                    thread.stack.swap(top - 1, top - 2);
                }
            }
            Op::Concat(count) => {
                let from = thread.stack.len().saturating_sub(usize::from(count));
                let values = thread.stack.split_off(from);
                let value = self.concat(cx, values)?;
                thread.stack.push(value);
            }
            Op::Minus => {
                let value = thread.pop()?;
                let value = match value.number() {
                    Some(v) => Value::Number(-v),
                    None => match (self.special(&value, "__unm"), &value) {
                        (Some(minus), _) => {
                            let args = vec![value.clone(), value.clone()];
                            first(self.call(cx, &minus, args)?)
                        }
                        (None, Value::Object(_)) => {
                            { H::arithmetic(Arithmetic::Multiply, &value, &Value::Number(-1.0)) }
                                .ok_or_else(|| cannot("perform arithmetic on", &value))?
                        }
                        _ => return Err(cannot("perform arithmetic on", &value)),
                    },
                };
                thread.stack.push(value);
            }
            Op::Not => {
                let value = thread.pop()?;
                thread.stack.push(Value::Bool(!value.truthy()));
            }
            Op::Length => {
                let value = thread.pop()?;
                let length = self.length(cx, &value)?;
                thread.stack.push(length);
            }
        }
        Ok(Flow::On)
    }

    fn shared(&self, thread: &Thread<H>, place: usize) -> Result<Value<H>, H> {
        match thread.at(place)? {
            Value::Cell(id) => self.cells.get(id.0).cloned().ok_or_else(missing),
            _ => Err(missing()),
        }
    }

    /// Calls what lies at a place of the stack with everything above it.
    fn call_on(
        &mut self,
        cx: &mut H::Context<'_>,
        thread: &mut Thread<H>,
        place: usize,
        wanted: u16,
        method: bool,
        next: usize,
    ) -> Result<Flow<H>, H> {
        if let Some(frame) = thread.frames.last_mut() {
            frame.next = next;
        }
        let function = thread.at(place)?.clone();
        if let Value::Function(id) = function {
            self.enter(thread, id, place + 1, wanted)?;
            return Ok(Flow::Changed);
        }
        let mut args = thread.stack.split_off(place + 1);
        if let Value::Native(native) = &function
            && coroutine::yields(native)
        {
            return Ok(Flow::Stop(Box::new(Stop::Gave(args, place, wanted))));
        }
        // What belongs to an object already knows it.
        if method && matches!(function, Value::Object(_)) && !args.is_empty() {
            args.remove(0);
        }
        self.spend()?;
        let values = self.call(cx, &function, args)?;
        thread.results(place, values, wanted);
        Ok(Flow::On)
    }

    // --- what the steps mean for things that are no numbers ---

    /// `thing[key]`
    pub fn index(
        &mut self,
        cx: &mut H::Context<'_>,
        thing: &Value<H>,
        key: &Value<H>,
    ) -> Result<Value<H>, H> {
        let mut thing = thing.clone();
        for _ in 0..100 {
            let special = match &thing {
                Value::Table(id) => {
                    let value = self.get(*id, key);
                    if !value.is_nil() {
                        return Ok(value);
                    }
                    match self.special(&thing, "__index") {
                        Some(special) => special,
                        None => return Ok(Value::Nil),
                    }
                }
                Value::Str(_) => return Ok(self.get(self.strings, key)),
                Value::Object(object) => return H::index(self, cx, object, key),
                other => return Err(nothing_there(other, key)),
            };
            if let Value::Function(_) | Value::Native(_) = special {
                return Ok(first(self.call(cx, &special, vec![thing, key.clone()])?));
            }
            thing = special;
        }
        Err(Error::new("a loop in __index"))
    }

    /// `thing[key] = value`
    pub fn set_index(
        &mut self,
        cx: &mut H::Context<'_>,
        thing: &Value<H>,
        key: Value<H>,
        value: Value<H>,
    ) -> Result<(), H> {
        let mut thing = thing.clone();
        for _ in 0..100 {
            let special = match &thing {
                Value::Table(id) => {
                    let known = !self.get(*id, &key).is_nil();
                    match self.special(&thing, "__newindex") {
                        Some(special) if !known => special,
                        _ => return self.raw_set(*id, key, value),
                    }
                }
                Value::Object(object) => return H::set_index(self, cx, object, &key, value),
                other => return Err(nothing_there(other, &key)),
            };
            if let Value::Function(_) | Value::Native(_) = special {
                self.call(cx, &special, vec![thing, key, value])?;
                return Ok(());
            }
            thing = special;
        }
        Err(Error::new("a loop in __newindex"))
    }

    pub(crate) fn raw_set(
        &mut self,
        table: crate::value::TableId,
        key: Value<H>,
        value: Value<H>,
    ) -> Result<(), H> {
        match key {
            Value::Nil => return Err(Error::new("table index is nil")),
            Value::Number(v) if v.is_nan() => return Err(Error::new("table index is NaN")),
            _ => {}
        }
        if let Some(t) = self.tables.get_mut(table.0) {
            t.set(key, value);
        }
        Ok(())
    }

    fn special_of_two(&self, name: &str, a: &Value<H>, b: &Value<H>) -> Option<Value<H>> {
        self.special(a, name).or_else(|| self.special(b, name))
    }

    fn arithmetic(
        &mut self,
        cx: &mut H::Context<'_>,
        what: Arithmetic,
        a: &Value<H>,
        b: &Value<H>,
    ) -> Result<Value<H>, H> {
        if let (Some(a), Some(b)) = (a.number(), b.number()) {
            return Ok(Value::Number(calculate(what, a, b)));
        }
        let name = match what {
            Arithmetic::Add => "__add",
            Arithmetic::Subtract => "__sub",
            Arithmetic::Multiply => "__mul",
            Arithmetic::Divide => "__div",
            Arithmetic::Modulo => "__mod",
            Arithmetic::Power => "__pow",
        };
        if let Some(special) = self.special_of_two(name, a, b) {
            return Ok(first(self.call(
                cx,
                &special,
                vec![a.clone(), b.clone()],
            )?));
        }
        let object = matches!(a, Value::Object(_)) || matches!(b, Value::Object(_));
        if object && let Some(value) = H::arithmetic(what, a, b) {
            return Ok(value);
        }
        let wrong = if a.number().is_none() { a } else { b };
        Err(cannot("perform arithmetic on", wrong))
    }

    /// `a == b`
    pub fn equal(
        &mut self,
        cx: &mut H::Context<'_>,
        a: &Value<H>,
        b: &Value<H>,
    ) -> Result<bool, H> {
        if a == b {
            return Ok(true);
        }
        match (a, b) {
            (Value::Object(object), other) | (other, Value::Object(object)) => {
                Ok(H::equals(self, cx, object, other))
            }
            (Value::Table(_), Value::Table(_)) => match self.special_of_two("__eq", a, b) {
                Some(special) => {
                    let args = vec![a.clone(), b.clone()];
                    Ok(first(self.call(cx, &special, args)?).truthy())
                }
                None => Ok(false),
            },
            _ => Ok(false),
        }
    }

    fn compare(
        &mut self,
        cx: &mut H::Context<'_>,
        special: &str,
        a: &Value<H>,
        b: &Value<H>,
        wanted: fn(Ordering) -> bool,
    ) -> Result<Option<bool>, H> {
        let order = match (a, b) {
            (Value::Number(a), Value::Number(b)) => a.partial_cmp(b),
            (Value::Str(a), Value::Str(b)) => Some(a.as_str().cmp(b.as_str())),
            _ => {
                let Some(special) = self.special_of_two(special, a, b) else {
                    return Ok(None);
                };
                let args = vec![a.clone(), b.clone()];
                return Ok(Some(first(self.call(cx, &special, args)?).truthy()));
            }
        };
        Ok(Some(order.is_some_and(wanted)))
    }

    /// `a < b`
    pub fn less(&mut self, cx: &mut H::Context<'_>, a: &Value<H>, b: &Value<H>) -> Result<bool, H> {
        { self.compare(cx, "__lt", a, b, Ordering::is_lt)? }
            .or_else(|| H::less(a, b))
            .ok_or_else(|| incomparable(a, b))
    }

    fn less_equal(
        &mut self,
        cx: &mut H::Context<'_>,
        a: &Value<H>,
        b: &Value<H>,
    ) -> Result<bool, H> {
        if let Some(result) = self.compare(cx, "__le", a, b, Ordering::is_le)? {
            return Ok(result);
        }
        if self.special_of_two("__lt", a, b).is_some() {
            return Ok(!self.less(cx, b, a)?);
        }
        H::less(b, a)
            .map(|less| !less)
            .ok_or_else(|| incomparable(a, b))
    }

    fn concat(&mut self, cx: &mut H::Context<'_>, values: Values<H>) -> Result<Value<H>, H> {
        let plain = |v: &Value<H>| matches!(v, Value::Str(_) | Value::Number(_));
        if values.iter().all(plain) {
            let mut text = String::new();
            for value in &values {
                match value {
                    Value::Str(s) => text.push_str(s.as_str()),
                    Value::Number(v) => text.push_str(&number_text(*v)),
                    _ => {}
                }
            }
            return Ok(Value::text(&text));
        }
        // From the right, two at a time.
        let mut values = values;
        let mut right = values.pop().unwrap_or_default();
        while let Some(left) = values.pop() {
            right = if let (Some(a), Some(b)) = (left.string(), right.string()) {
                Value::text(&format!("{a}{b}"))
            } else if let Some(special) = self.special_of_two("__concat", &left, &right) {
                first(self.call(cx, &special, vec![left, right])?)
            } else {
                let mut text = String::new();
                for value in [&left, &right] {
                    match value {
                        Value::Str(_) | Value::Number(_) => {}
                        Value::Object(_) => {}
                        other => return Err(cannot("concatenate", other)),
                    }
                    text.push_str(self.text(cx, value)?.as_str());
                }
                Value::text(&text)
            };
        }
        Ok(right)
    }

    fn length(&mut self, cx: &mut H::Context<'_>, value: &Value<H>) -> Result<Value<H>, H> {
        if let Value::Str(text) = value {
            return Ok(Value::from(crate::library::string::length(text.as_str())));
        }
        if let Some(special) = self.special(value, "__len") {
            return Ok(first(self.call(cx, &special, vec![value.clone()])?));
        }
        let length = match value {
            Value::Table(id) => Some(self.len(*id)),
            Value::Object(object) => H::items(self, cx, object).map(|v| v.len()),
            _ => None,
        };
        length
            .map(Value::from)
            .ok_or_else(|| cannot("get length of", value))
    }

    /// A value as `tostring` writes it.
    pub fn text(&mut self, cx: &mut H::Context<'_>, value: &Value<H>) -> Result<Str, H> {
        if let Some(special) = self.special(value, "__tostring") {
            let text = first(self.call(cx, &special, vec![value.clone()])?);
            return { text.string() }
                .ok_or_else(|| Error::new("'__tostring' must return a string"));
        }
        Ok(match value {
            Value::Str(text) => text.clone(),
            Value::Object(object) => H::text(self, cx, object),
            Value::Nil => Str::new("nil"),
            Value::Bool(v) => Str::new(if *v { "true" } else { "false" }),
            Value::Number(v) => Str::new(&number_text(*v)),
            Value::Table(id) => Str::new(&format!("table: {:08X}", id.0)),
            Value::Function(id) => Str::new(&format!("function: {:08X}", id.0)),
            Value::Native(native) => Str::new(&format!("function: {}", native.name)),
            Value::Thread(id) => Str::new(&format!("thread: {:08X}", id.0)),
            Value::Walk(_) | Value::Cell(_) => Str::new("userdata"),
        })
    }
}

/// The first of some values.
pub(crate) fn first<H: Host>(values: Values<H>) -> Value<H> {
    values.into_iter().next().unwrap_or_default()
}

fn calculate(what: Arithmetic, a: f64, b: f64) -> f64 {
    match what {
        Arithmetic::Add => a + b,
        Arithmetic::Subtract => a - b,
        Arithmetic::Multiply => a * b,
        Arithmetic::Divide => a / b,
        Arithmetic::Modulo => {
            // The sign of the result is that of the divisor.
            let rest = a % b;
            if rest != 0.0 && (rest < 0.0) != (b < 0.0) {
                rest + b
            } else {
                rest
            }
        }
        Arithmetic::Power => a.powf(b),
    }
}

fn cannot<H: Host>(what: &str, value: &Value<H>) -> Error<H> {
    Error::new(format!("attempt to {what} a {} value", value.type_name()))
}

fn incomparable<H: Host>(a: &Value<H>, b: &Value<H>) -> Error<H> {
    let (a, b) = (a.type_name(), b.type_name());
    Error::new(format!("attempt to compare {a} with {b}"))
}

fn nothing_there<H: Host>(thing: &Value<H>, key: &Value<H>) -> Error<H> {
    let kind = thing.type_name();
    let key = key
        .string()
        .map_or_else(String::new, |k| format!(" (for '{k}')"));
    Error::new(format!("attempt to index a {kind} value{key}"))
}
