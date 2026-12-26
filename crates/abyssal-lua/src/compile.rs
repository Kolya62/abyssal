// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Turns the tree of a script into steps.
//!
//! The compiler knows at every step how many values lie on the function's part of the stack, except
//! right after something that gives any number of them; that is always followed by a step that takes
//! everything from a place on.

use std::sync::Arc;

use crate::code::{ALL, Constant, From, Op, Proto, Slot};
use crate::error::SyntaxError;
use crate::host::Arithmetic;
use crate::parser::parse;
use crate::tree::{
    Binary, Block, Call, Capture, Expression, Field, Function, LocalId, Statement, Unary,
};
use crate::value::Str;

type Made<T> = Result<T, (String, u32)>;

/// Reads a script.
pub(crate) fn compile(source: &str, script: &str) -> Result<Proto, SyntaxError> {
    let tree = parse(source, script)?;
    function(&tree, &Arc::from(script)).map_err(|(text, line)| SyntaxError {
        script: script.to_owned(),
        line,
        text,
    })
}

/// A place to jump to that is named, or will be.
struct Label {
    name: Str,
    at: u32,
    depth: Slot,
}

struct Goto {
    name: Str,
    /// The step that leaves the stack as it is at the label, before the jump.
    keep: usize,
    line: u32,
}

/// The labels and jumps of a block.
#[derive(Default)]
struct Jumps {
    labels: Vec<Label>,
    gotos: Vec<Goto>,
}

struct Compiler<'a> {
    of: &'a Function,
    proto: Proto,
    /// Where each local variable lies.
    slots: Vec<Slot>,
    depth: Slot,
    line: u32,
    /// Jumps out of the loops around this place, to be aimed when they end.
    breaks: Vec<(Slot, Vec<usize>)>,
    blocks: Vec<Jumps>,
}

fn function(of: &Function, script: &Arc<str>) -> Made<Proto> {
    let mut c = Compiler {
        of,
        proto: Proto {
            script: Arc::clone(script),
            name: of.name.clone(),
            parameters: of.parameters,
            rest: of.rest,
            code: Vec::new(),
            lines: Vec::new(),
            constants: Vec::new(),
            functions: Vec::new(),
            captures: Vec::new(),
        },
        slots: vec![0; of.shared.len()],
        depth: of.parameters as Slot,
        line: of.line,
        breaks: Vec::new(),
        blocks: Vec::new(),
    };
    for id in 0..of.parameters {
        c.place(id, id as Slot);
    }
    c.block(&of.body)?;
    let end = c.depth;
    c.push(Op::Return(end));
    Ok(c.proto)
}

impl Compiler<'_> {
    fn push(&mut self, op: Op) -> usize {
        self.proto.code.push(op);
        self.proto.lines.push(self.line);
        self.proto.code.len() - 1
    }

    fn here(&self) -> u32 {
        self.proto.code.len() as u32
    }

    /// Lets a jump that was made before lead here.
    fn land(&mut self, jump: usize) {
        let here = self.here();
        if let Some(op) = self.proto.code.get_mut(jump) {
            *op = match *op {
                Op::JumpIfNot(_) => Op::JumpIfNot(here),
                Op::JumpIfNotOr(_) => Op::JumpIfNotOr(here),
                Op::JumpIfOr(_) => Op::JumpIfOr(here),
                Op::CountOn(slot, _) => Op::CountOn(slot, here),
                Op::EachOn(slot, _) => Op::EachOn(slot, here),
                _ => Op::Jump(here),
            };
        }
    }

    /// Another value lies on the stack.
    fn grow(&mut self, by: usize) -> Made<()> {
        let depth = usize::from(self.depth) + by;
        if depth > 60_000 {
            return Err((
                "too many variables and values at once".to_owned(),
                self.line,
            ));
        }
        self.depth = depth as Slot;
        Ok(())
    }

    fn keep(&mut self, depth: Slot) {
        self.push(Op::Keep(depth));
        self.depth = depth;
    }

    fn constant(&mut self, constant: Constant) -> Made<u16> {
        let list = &mut self.proto.constants;
        let known = list.iter().position(|c| *c == constant);
        let i = known.unwrap_or_else(|| {
            list.push(constant);
            list.len() - 1
        });
        u16::try_from(i).map_err(|_| ("too many constants".to_owned(), self.line))
    }

    /// A variable begins, with its value already in its place.
    fn place(&mut self, id: LocalId, slot: Slot) {
        self.slots[id] = slot;
        if self.of.shared[id] {
            self.push(Op::Share(slot));
        }
    }

    // --- statements ---

    fn block(&mut self, body: &Block) -> Made<()> {
        let before = self.depth;
        self.blocks.push(Jumps::default());
        for (statement, line) in body {
            self.line = *line;
            self.statement(statement)?;
        }
        if self.depth != before {
            self.keep(before);
        }
        self.end_block(before)
    }

    /// Aims the jumps to the labels of the block that ends; the others belong to the blocks around.
    fn end_block(&mut self, before: Slot) -> Made<()> {
        let jumps = self.blocks.pop().unwrap_or_default();
        for goto in jumps.gotos {
            if let Some(label) = jumps.labels.iter().find(|l| l.name == goto.name) {
                self.proto.code[goto.keep] = Op::Keep(label.depth);
                self.proto.code[goto.keep + 1] = Op::Jump(label.at);
            } else if let Some(outer) = self.blocks.last_mut() {
                outer.gotos.push(goto);
            } else {
                let text = format!("no visible label '{}' for goto", goto.name);
                return Err((text, goto.line));
            }
        }
        self.depth = before;
        Ok(())
    }

    fn statement(&mut self, statement: &Statement) -> Made<()> {
        match statement {
            Statement::Local(ids, values) => {
                let first = self.depth;
                self.exactly(values, ids.len())?;
                for (i, &id) in ids.iter().enumerate() {
                    self.place(id, first + i as Slot);
                }
            }
            Statement::LocalFunction(id, function) => {
                let slot = self.depth;
                self.push(Op::Nil);
                self.grow(1)?;
                self.place(*id, slot);
                self.closure(function)?;
                self.set_local(*id);
                self.depth -= 1;
            }
            Statement::Assign(targets, values, line) => self.assign(targets, values, *line)?,
            Statement::Call(call) => self.call(call, 0)?,
            Statement::Do(body) => self.block(body)?,
            Statement::While(condition, body) => {
                let start = self.here();
                self.expression(condition)?;
                let out = self.jump_if_not();
                self.breaks.push((self.depth, Vec::new()));
                self.block(body)?;
                self.push(Op::Jump(start));
                self.land(out);
                self.land_breaks();
            }
            Statement::Repeat(body, condition) => self.repeat(body, condition)?,
            Statement::If(cases, otherwise) => {
                let mut ends = Vec::new();
                for (condition, body) in cases {
                    self.expression(condition)?;
                    let next = self.jump_if_not();
                    self.block(body)?;
                    ends.push(self.push(Op::Jump(0)));
                    self.land(next);
                }
                if let Some(body) = otherwise {
                    self.block(body)?;
                }
                for end in ends {
                    self.land(end);
                }
            }
            Statement::Count {
                variable,
                from,
                to,
                step,
                body,
                line,
            } => {
                let at = self.depth;
                self.expression(from)?;
                self.expression(to)?;
                match step {
                    Some(step) => self.expression(step)?,
                    None => self.expression(&Expression::Number(1.0))?,
                }
                self.line = *line;
                self.push(Op::Count(at));
                let start = self.here();
                let out = self.push(Op::CountOn(at, 0));
                self.breaks.push((at + 3, Vec::new()));
                self.grow(1)?;
                self.place(*variable, at + 3);
                self.block(body)?;
                self.line = *line;
                self.keep(at + 3);
                self.push(Op::CountStep(at));
                self.push(Op::Jump(start));
                self.land(out);
                self.land_breaks();
                self.keep(at);
            }
            Statement::Each {
                variables,
                over,
                body,
                line,
            } => {
                let at = self.depth;
                self.exactly(over, 3)?;
                self.line = *line;
                self.push(Op::Each(at));
                let start = self.here();
                self.push(Op::EachCall(at, variables.len() as u16));
                let out = self.push(Op::EachOn(at, 0));
                self.breaks.push((at + 3, Vec::new()));
                self.grow(variables.len())?;
                for (i, &id) in variables.iter().enumerate() {
                    self.place(id, at + 3 + i as Slot);
                }
                self.block(body)?;
                self.keep(at + 3);
                self.push(Op::Jump(start));
                self.land(out);
                self.land_breaks();
                self.keep(at);
            }
            Statement::Return(values, line) => {
                let from = self.depth;
                self.any(values)?;
                self.line = *line;
                self.push(Op::Return(from));
                self.depth = from;
            }
            Statement::Break(line) => {
                let Some(&(depth, _)) = self.breaks.last() else {
                    return Err(("no loop to break".to_owned(), *line));
                };
                self.push(Op::Keep(depth));
                let jump = self.push(Op::Jump(0));
                if let Some((_, jumps)) = self.breaks.last_mut() {
                    jumps.push(jump);
                }
            }
            Statement::Goto(name, line) => {
                let keep = self.push(Op::Keep(self.depth));
                self.push(Op::Jump(0));
                if let Some(block) = self.blocks.last_mut() {
                    block.gotos.push(Goto {
                        name: name.clone(),
                        keep,
                        line: *line,
                    });
                }
            }
            Statement::Label(name) => {
                let (at, depth, line) = (self.here(), self.depth, self.line);
                if let Some(block) = self.blocks.last_mut() {
                    if block.labels.iter().any(|l| l.name == *name) {
                        return Err((format!("label '{name}' already defined"), line));
                    }
                    block.labels.push(Label {
                        name: name.clone(),
                        at,
                        depth,
                    });
                }
            }
        }
        Ok(())
    }

    fn jump_if_not(&mut self) -> usize {
        self.depth -= 1;
        self.push(Op::JumpIfNot(0))
    }

    /// The jumps out of the loop that ends lead here.
    fn land_breaks(&mut self) {
        if let Some((_, jumps)) = self.breaks.pop() {
            for jump in jumps {
                self.land(jump);
            }
        }
    }

    fn repeat(&mut self, body: &Block, condition: &Expression) -> Made<()> {
        let before = self.depth;
        let start = self.here();
        self.breaks.push((before, Vec::new()));
        self.blocks.push(Jumps::default());
        for (statement, line) in body {
            self.line = *line;
            self.statement(statement)?;
        }
        self.expression(condition)?;
        let again = self.jump_if_not();
        self.push(Op::Keep(before));
        let out = self.push(Op::Jump(0));
        self.land(again);
        self.push(Op::Keep(before));
        self.push(Op::Jump(start));
        self.end_block(before)?;
        self.land(out);
        self.land_breaks();
        Ok(())
    }

    fn assign(&mut self, targets: &[Expression], values: &[Expression], line: u32) -> Made<()> {
        let before = self.depth;
        if let ([target], [value]) = (targets, values) {
            if let Expression::Index(thing, key, _) = target {
                self.expression(thing)?;
                self.expression(key)?;
            }
            self.expression(value)?;
            self.line = line;
            self.set(target, before);
            self.depth = before;
            if let Expression::Index(..) = target {
                self.keep(before);
            }
            return Ok(());
        }
        // Things and keys first, then all values, then the assignments.
        let mut places = Vec::new();
        for target in targets {
            places.push(self.depth);
            if let Expression::Index(thing, key, _) = target {
                self.expression(thing)?;
                self.expression(key)?;
            }
        }
        self.exactly(values, targets.len())?;
        self.line = line;
        for (target, place) in targets.iter().zip(places).rev() {
            self.set(target, place);
            self.depth -= 1;
        }
        if self.depth != before {
            self.keep(before);
        }
        Ok(())
    }

    /// Takes a value for a target whose thing and key are at a place.
    fn set(&mut self, target: &Expression, place: Slot) {
        match target {
            Expression::Local(id) => self.set_local(*id),
            Expression::Captured(i) => {
                self.push(Op::SetCaptured(*i as u16));
            }
            Expression::Global(name) => {
                if let Ok(name) = self.constant(Constant::Text(name.clone())) {
                    self.push(Op::SetGlobal(name));
                }
            }
            _ => {
                self.push(Op::SetIndex(place));
            }
        }
    }

    fn set_local(&mut self, id: LocalId) {
        let slot = self.slots[id];
        self.push(if self.of.shared[id] {
            Op::SetShared(slot)
        } else {
            Op::SetLocal(slot)
        });
        // What was taken lay above; the callers count it off themselves.
    }

    // --- expressions ---

    /// The values, as many as they are, on top of the stack; counts only what is certain.
    fn any(&mut self, values: &[Expression]) -> Made<()> {
        let Some((last, first)) = values.split_last() else {
            return Ok(());
        };
        for value in first {
            self.expression(value)?;
        }
        self.many(last, ALL)
    }

    /// Exactly so many values.
    fn exactly(&mut self, values: &[Expression], count: usize) -> Made<()> {
        let start = self.depth;
        for (i, value) in values.iter().enumerate() {
            let last = i + 1 == values.len();
            if last && value.many() && count > i {
                self.many(value, (count - i) as u16)?;
            } else {
                self.expression(value)?;
            }
        }
        let have = usize::from(self.depth - start);
        for _ in have..count {
            self.push(Op::Nil);
            self.grow(1)?;
        }
        if have > count {
            self.keep(start + count as Slot);
        }
        Ok(())
    }

    /// An expression with a wish for so many values.
    fn many(&mut self, value: &Expression, count: u16) -> Made<()> {
        match value {
            Expression::Call(call) => self.call(call, count),
            Expression::Rest => {
                self.push(Op::Rest(count));
                if count != ALL {
                    self.grow(usize::from(count))?;
                }
                Ok(())
            }
            _ => self.expression(value),
        }
    }

    /// One value.
    fn expression(&mut self, value: &Expression) -> Made<()> {
        let op = match value {
            Expression::Nil => Op::Nil,
            Expression::True => Op::True,
            Expression::False => Op::False,
            Expression::Number(v) => Op::Constant(self.constant(Constant::Number(*v))?),
            Expression::Text(text) => Op::Constant(self.constant(Constant::Text(text.clone()))?),
            Expression::Rest => Op::Rest(1),
            Expression::Local(id) if self.of.shared[*id] => Op::Shared(self.slots[*id]),
            Expression::Local(id) => Op::Local(self.slots[*id]),
            Expression::Captured(i) => Op::Captured(*i as u16),
            Expression::Global(name) => Op::Global(self.constant(Constant::Text(name.clone()))?),
            Expression::One(inner) => return self.expression(inner),
            Expression::Call(call) => return self.call(call, 1),
            Expression::Function(function) => return self.closure(function),
            Expression::Table(fields) => return self.table(fields),
            Expression::Index(thing, key, line) => {
                self.expression(thing)?;
                if let Expression::Text(name) = &**key {
                    let name = self.constant(Constant::Text(name.clone()))?;
                    self.line = *line;
                    self.push(Op::Field(name));
                } else {
                    self.expression(key)?;
                    self.line = *line;
                    self.push(Op::Index);
                    self.depth -= 1;
                }
                return Ok(());
            }
            Expression::Unary(what, value, line) => {
                self.expression(value)?;
                self.line = *line;
                self.push(match what {
                    Unary::Minus => Op::Minus,
                    Unary::Not => Op::Not,
                    Unary::Length => Op::Length,
                });
                return Ok(());
            }
            Expression::Binary(what, a, b, line) => return self.binary(*what, a, b, *line),
        };
        self.push(op);
        self.grow(1)
    }

    fn binary(&mut self, what: Binary, a: &Expression, b: &Expression, line: u32) -> Made<()> {
        let swapped = matches!(what, Binary::Greater | Binary::GreaterEqual);
        self.expression(a)?;
        if matches!(what, Binary::And | Binary::Or) {
            let jump = self.push(if what == Binary::And {
                Op::JumpIfNotOr(0)
            } else {
                Op::JumpIfOr(0)
            });
            self.depth -= 1;
            self.expression(b)?;
            self.land(jump);
            return Ok(());
        }
        if what == Binary::Concat {
            // `a .. b .. c` is put together at once.
            let mut count = 1;
            let mut rest = b;
            while let Expression::Binary(Binary::Concat, b, c, _) = rest {
                self.expression(b)?;
                count += 1;
                rest = c;
            }
            self.expression(rest)?;
            self.line = line;
            self.push(Op::Concat(count + 1));
            self.depth -= count;
            return Ok(());
        }
        self.expression(b)?;
        self.line = line;
        let op = match what {
            Binary::Add => Op::Arithmetic(Arithmetic::Add),
            Binary::Subtract => Op::Arithmetic(Arithmetic::Subtract),
            Binary::Multiply => Op::Arithmetic(Arithmetic::Multiply),
            Binary::Divide => Op::Arithmetic(Arithmetic::Divide),
            Binary::Modulo => Op::Arithmetic(Arithmetic::Modulo),
            Binary::Power => Op::Arithmetic(Arithmetic::Power),
            Binary::Equal => Op::Equal(true),
            Binary::Unequal => Op::Equal(false),
            Binary::Less | Binary::Greater => Op::Less,
            _ => Op::LessEqual,
        };
        if swapped {
            self.push(Op::Swap);
        }
        self.push(op);
        self.depth -= 1;
        Ok(())
    }

    fn call(&mut self, call: &Call, results: u16) -> Made<()> {
        let at = self.depth;
        self.expression(&call.function)?;
        if let Some(method) = &call.method {
            let method = self.constant(Constant::Text(method.clone()))?;
            self.line = call.line;
            self.push(Op::Method(method));
            self.grow(1)?;
        }
        self.any(&call.args)?;
        self.line = call.line;
        self.push(if call.method.is_some() {
            Op::CallMethod(at, results)
        } else {
            Op::Call(at, results)
        });
        self.depth = at;
        if results != ALL {
            self.grow(usize::from(results))?;
        }
        Ok(())
    }

    fn closure(&mut self, of: &Arc<Function>) -> Made<()> {
        let mut proto = function(of, &self.proto.script)?;
        proto.captures = { of.captures.iter() }
            .map(|c| match c {
                Capture::Local(id) => From::Slot(self.slots[*id]),
                Capture::Outer(i) => From::Captured(*i as u16),
            })
            .collect();
        self.proto.functions.push(Arc::new(proto));
        let i = u16::try_from(self.proto.functions.len() - 1)
            .map_err(|_| ("too many functions".to_owned(), of.line))?;
        self.push(Op::Function(i));
        self.grow(1)
    }

    fn table(&mut self, fields: &[Field]) -> Made<()> {
        /// How many items are held on the stack before they go into the table.
        const BATCH: u16 = 50;
        let at = self.depth;
        self.push(Op::Table);
        self.grow(1)?;
        let (mut stored, mut held) = (0, 0);
        for (i, field) in fields.iter().enumerate() {
            match field {
                Field::Item(value) => {
                    let last = i + 1 == fields.len();
                    if last && value.many() {
                        self.many(value, ALL)?;
                        held = 0;
                        self.push(Op::Items(at, stored));
                        self.depth = at + 1;
                    } else {
                        self.expression(value)?;
                        held += 1;
                    }
                }
                Field::Pair(key, value) => {
                    // The order of the keys is the order in which they are written.
                    if held > 0 {
                        self.push(Op::Items(at, stored));
                        stored += held;
                        held = 0;
                        self.depth = at + 1;
                    }
                    self.expression(key)?;
                    self.expression(value)?;
                    self.push(Op::Pair);
                    self.depth -= 2;
                }
            }
            if held >= BATCH {
                self.push(Op::Items(at, stored));
                stored = { stored.checked_add(held) }
                    .ok_or_else(|| ("too many items in a table".to_owned(), self.line))?;
                held = 0;
                self.depth = at + 1;
            }
        }
        if held > 0 {
            self.push(Op::Items(at, stored));
            self.depth = at + 1;
        }
        Ok(())
    }
}
