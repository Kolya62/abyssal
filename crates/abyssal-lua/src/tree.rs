// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! A script as it was understood, before it becomes code.

use std::sync::Arc;

use crate::value::Str;

/// A local variable of a function, by the order of their appearance in it.
pub(crate) type LocalId = usize;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Unary {
    Minus,
    Not,
    Length,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Binary {
    Add,
    Subtract,
    Multiply,
    Divide,
    Modulo,
    Power,
    Concat,
    Equal,
    Unequal,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
    And,
    Or,
}

#[derive(Debug)]
pub(crate) enum Expression {
    Nil,
    True,
    False,
    Number(f64),
    Text(Str),
    /// `...`
    Rest,
    Local(LocalId),
    /// A variable of a function around this one, by its place among the captured ones.
    Captured(usize),
    Global(Str),
    Index(Box<Self>, Box<Self>, u32),
    Call(Box<Call>),
    Function(Arc<Function>),
    Unary(Unary, Box<Self>, u32),
    Binary(Binary, Box<Self>, Box<Self>, u32),
    Table(Vec<Field>),
    /// In brackets: one value, whatever is inside.
    One(Box<Self>),
}

impl Expression {
    /// Whether it can give any number of values.
    pub fn many(&self) -> bool {
        matches!(self, Self::Call(_) | Self::Rest)
    }
}

#[derive(Debug)]
pub(crate) struct Call {
    pub function: Expression,
    /// `function:method(…)`
    pub method: Option<Str>,
    pub args: Vec<Expression>,
    pub line: u32,
}

#[derive(Debug)]
pub(crate) enum Field {
    Item(Expression),
    Pair(Expression, Expression),
}

#[derive(Debug)]
pub(crate) enum Statement {
    Local(Vec<LocalId>, Vec<Expression>),
    LocalFunction(LocalId, Arc<Function>),
    Assign(Vec<Expression>, Vec<Expression>, u32),
    Call(Call),
    Do(Block),
    While(Expression, Block),
    Repeat(Block, Expression),
    If(Vec<(Expression, Block)>, Option<Block>),
    Count {
        variable: LocalId,
        from: Expression,
        to: Expression,
        step: Option<Expression>,
        body: Block,
        line: u32,
    },
    Each {
        variables: Vec<LocalId>,
        over: Vec<Expression>,
        body: Block,
        line: u32,
    },
    Return(Vec<Expression>, u32),
    Break(u32),
    Goto(Str, u32),
    Label(Str),
}

pub(crate) type Block = Vec<(Statement, u32)>;

/// Where a captured variable comes from when the function is made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Capture {
    /// A local variable of the function around.
    Local(LocalId),
    /// What the function around has captured itself.
    Outer(usize),
}

#[derive(Debug)]
pub(crate) struct Function {
    pub name: String,
    pub line: u32,
    /// The first locals are the parameters.
    pub parameters: usize,
    pub rest: bool,
    /// For every local, whether a function inside uses it.
    pub shared: Vec<bool>,
    pub captures: Vec<Capture>,
    pub body: Block,
}
