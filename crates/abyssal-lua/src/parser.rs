// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Reads a script into a tree, and finds out which variable each name means.

use std::sync::Arc;

use crate::error::SyntaxError;
use crate::lexer::{Lexer, Token};
use crate::tree::{
    Binary, Block, Call, Capture, Expression, Field, Function, LocalId, Statement, Unary,
};
use crate::value::Str;

/// The most brackets, functions and blocks inside one another.
const DEEPEST: usize = 200;

type Read<T> = Result<T, String>;

/// The names of one function.
#[derive(Default)]
struct Names {
    shared: Vec<bool>,
    captures: Vec<(Str, Capture)>,
    /// The variables that can be named at this place, the newest last.
    visible: Vec<(Str, LocalId)>,
    rest: bool,
}

struct Parser<'a> {
    lexer: Lexer<'a>,
    token: Token,
    line: u32,
    ahead: Option<(Token, u32)>,
    functions: Vec<Names>,
    depth: usize,
}

/// Reads a whole script as a function that takes any arguments.
pub(crate) fn parse(source: &str, script: &str) -> Result<Function, SyntaxError> {
    let mut p = Parser {
        lexer: Lexer::new(source),
        token: Token::End,
        line: 1,
        ahead: None,
        functions: vec![Names {
            rest: true,
            ..Names::default()
        }],
        depth: 0,
    };
    let body = p.advance().and_then(|()| {
        let body = p.block()?;
        match p.token {
            Token::End => Ok(body),
            _ => Err(p.unexpected()),
        }
    });
    let line = p.line;
    let names = p.functions.pop().unwrap_or_default();
    match body {
        Ok(body) => Ok(Function {
            name: "main chunk".to_owned(),
            line: 0,
            parameters: 0,
            rest: true,
            shared: names.shared,
            captures: Vec::new(),
            body,
        }),
        Err(text) => Err(SyntaxError {
            script: script.to_owned(),
            line,
            text,
        }),
    }
}

impl Parser<'_> {
    fn advance(&mut self) -> Read<()> {
        let next = match self.ahead.take() {
            Some(next) => next,
            None => self
                .lexer
                .next()
                .inspect_err(|_| self.line = self.lexer.line)?,
        };
        (self.token, self.line) = next;
        Ok(())
    }

    fn unexpected(&self) -> String {
        match &self.token {
            Token::End => "unexpected end of the script".to_owned(),
            Token::Name(name) | Token::Text(name) => format!("unexpected symbol near '{name}'"),
            Token::Number(v) => format!("unexpected symbol near '{v}'"),
            Token::Sign(sign) => format!("unexpected symbol near '{sign}'"),
        }
    }

    fn at(&self, sign: &str) -> bool {
        matches!(self.token, Token::Sign(s) if s == sign)
    }

    fn accept(&mut self, sign: &str) -> Read<bool> {
        let there = self.at(sign);
        if there {
            self.advance()?;
        }
        Ok(there)
    }

    fn expect(&mut self, sign: &str) -> Read<()> {
        if self.accept(sign)? {
            return Ok(());
        }
        Err(format!("'{sign}' expected, {}", self.unexpected()))
    }

    fn name(&mut self) -> Read<Str> {
        let Token::Name(name) = &self.token else {
            return Err(format!("name expected, {}", self.unexpected()));
        };
        let name = name.clone();
        self.advance()?;
        Ok(name)
    }

    fn deeper<T>(&mut self, read: impl FnOnce(&mut Self) -> Read<T>) -> Read<T> {
        if self.depth >= DEEPEST {
            return Err("too many levels inside one another".to_owned());
        }
        self.depth += 1;
        let result = read(self);
        self.depth -= 1;
        result
    }

    // --- names ---

    fn names(&mut self) -> &mut Names {
        if self.functions.is_empty() {
            self.functions.push(Names::default());
        }
        let last = self.functions.len() - 1;
        &mut self.functions[last]
    }

    /// A new local variable that no name means yet.
    fn new_local(&mut self) -> LocalId {
        let names = self.names();
        names.shared.push(false);
        names.shared.len() - 1
    }

    fn show(&mut self, name: Str, id: LocalId) {
        self.names().visible.push((name, id));
    }

    fn declare(&mut self, name: Str) -> LocalId {
        let id = self.new_local();
        self.show(name, id);
        id
    }

    fn scope<T>(&mut self, read: impl FnOnce(&mut Self) -> Read<T>) -> Read<T> {
        let before = self.names().visible.len();
        let result = read(self);
        self.names().visible.truncate(before);
        result
    }

    fn variable(&mut self, name: Str) -> Expression {
        let level = self.functions.len() - 1;
        match self.find(level, &name) {
            Some(Capture::Local(id)) => Expression::Local(id),
            Some(Capture::Outer(i)) => Expression::Captured(i),
            None => Expression::Global(name),
        }
    }

    /// What a name means in the function at a level: a variable of its own, or one it captures.
    fn find(&mut self, level: usize, name: &Str) -> Option<Capture> {
        let names = &self.functions[level];
        if let Some((_, id)) = names.visible.iter().rev().find(|(n, _)| n == name) {
            return Some(Capture::Local(*id));
        }
        let outer = level.checked_sub(1)?;
        let from = self.find(outer, name)?;
        if let Capture::Local(id) = from {
            self.functions[outer].shared[id] = true;
        }
        // The same name can mean two variables one after another.
        let captures = &mut self.functions[level].captures;
        let known = { captures.iter() }.position(|(n, c)| n == name && *c == from);
        Some(Capture::Outer(known.unwrap_or_else(|| {
            captures.push((name.clone(), from));
            captures.len() - 1
        })))
    }

    // --- statements ---

    fn block_ends(&self) -> bool {
        match self.token {
            Token::End => true,
            Token::Sign(s) => matches!(s, "end" | "else" | "elseif" | "until"),
            _ => false,
        }
    }

    fn block(&mut self) -> Read<Block> {
        self.deeper(|p| p.scope(Self::statements))
    }

    fn statements(&mut self) -> Read<Block> {
        let mut body = Block::new();
        while !self.block_ends() {
            let line = self.line;
            if self.accept(";")? {
                continue;
            }
            let last = self.at("return");
            body.push((self.statement()?, line));
            if last {
                break;
            }
        }
        Ok(body)
    }

    fn statement(&mut self) -> Read<Statement> {
        let line = self.line;
        let Token::Sign(sign) = self.token else {
            return self.assignment();
        };
        match sign {
            "local" => {
                self.advance()?;
                self.local()
            }
            "if" => self.condition(),
            "while" => {
                self.advance()?;
                let condition = self.expression()?;
                self.expect("do")?;
                let body = self.block()?;
                self.expect("end")?;
                Ok(Statement::While(condition, body))
            }
            "do" => {
                self.advance()?;
                let body = self.block()?;
                self.expect("end")?;
                Ok(Statement::Do(body))
            }
            "for" => {
                self.advance()?;
                self.scope(|p| p.loop_with_variables(line))
            }
            // What is said after `until` can name the variables of the block.
            "repeat" => {
                self.advance()?;
                self.deeper(|p| {
                    p.scope(|p| {
                        let body = p.statements()?;
                        p.expect("until")?;
                        Ok(Statement::Repeat(body, p.expression()?))
                    })
                })
            }
            "function" => {
                self.advance()?;
                self.named_function(line)
            }
            "return" => {
                self.advance()?;
                let mut values = Vec::new();
                if !self.block_ends() && !self.at(";") {
                    values = self.expressions()?;
                }
                self.accept(";")?;
                Ok(Statement::Return(values, line))
            }
            "break" => {
                self.advance()?;
                Ok(Statement::Break(line))
            }
            "goto" => {
                self.advance()?;
                Ok(Statement::Goto(self.name()?, line))
            }
            "::" => {
                self.advance()?;
                let name = self.name()?;
                self.expect("::")?;
                Ok(Statement::Label(name))
            }
            _ => self.assignment(),
        }
    }

    fn local(&mut self) -> Read<Statement> {
        let line = self.line;
        if self.accept("function")? {
            let name = self.name()?;
            // The function can call itself.
            let id = self.declare(name.clone());
            let function = self.function(name.as_str().to_owned(), None, line)?;
            return Ok(Statement::LocalFunction(id, function));
        }
        let mut names = vec![self.name()?];
        while self.accept(",")? {
            names.push(self.name()?);
        }
        let values = if self.accept("=")? {
            self.expressions()?
        } else {
            Vec::new()
        };
        let ids = names.into_iter().map(|n| self.declare(n)).collect();
        Ok(Statement::Local(ids, values))
    }

    fn condition(&mut self) -> Read<Statement> {
        let mut cases = Vec::new();
        let mut otherwise = None;
        self.advance()?;
        loop {
            let condition = self.expression()?;
            self.expect("then")?;
            cases.push((condition, self.block()?));
            if self.accept("elseif")? {
                continue;
            }
            if self.accept("else")? {
                otherwise = Some(self.block()?);
            }
            self.expect("end")?;
            return Ok(Statement::If(cases, otherwise));
        }
    }

    fn loop_with_variables(&mut self, line: u32) -> Read<Statement> {
        let first = self.name()?;
        if self.accept("=")? {
            let from = self.expression()?;
            self.expect(",")?;
            let to = self.expression()?;
            let step = if self.accept(",")? {
                Some(self.expression()?)
            } else {
                None
            };
            self.expect("do")?;
            let variable = self.declare(first);
            let body = self.block()?;
            self.expect("end")?;
            return Ok(Statement::Count {
                variable,
                from,
                to,
                step,
                body,
                line,
            });
        }
        let mut names = vec![first];
        while self.accept(",")? {
            names.push(self.name()?);
        }
        self.expect("in")?;
        let over = self.expressions()?;
        self.expect("do")?;
        let variables = names.into_iter().map(|n| self.declare(n)).collect();
        let body = self.block()?;
        self.expect("end")?;
        Ok(Statement::Each {
            variables,
            over,
            body,
            line,
        })
    }

    /// `function a.b.c:d(…) … end`
    fn named_function(&mut self, line: u32) -> Read<Statement> {
        let first = self.name()?;
        let mut full = first.as_str().to_owned();
        let mut target = self.variable(first);
        loop {
            let method = self.at(":");
            if !method && !self.at(".") {
                break;
            }
            self.advance()?;
            let name = self.name()?;
            full = format!("{full}{}{name}", if method { ':' } else { '.' });
            target = Expression::Index(Box::new(target), Box::new(Expression::Text(name)), line);
            if method {
                let function = self.function(full, Some(Str::new("self")), line)?;
                return Ok(Statement::Assign(
                    vec![target],
                    vec![Expression::Function(function)],
                    line,
                ));
            }
        }
        let function = self.function(full, None, line)?;
        Ok(Statement::Assign(
            vec![target],
            vec![Expression::Function(function)],
            line,
        ))
    }

    fn assignment(&mut self) -> Read<Statement> {
        let line = self.line;
        let first = self.suffixed()?;
        if !self.at("=") && !self.at(",") {
            return match first {
                Expression::Call(call) => Ok(Statement::Call(*call)),
                _ => Err(self.unexpected()),
            };
        }
        let mut targets = vec![first];
        while self.accept(",")? {
            targets.push(self.suffixed()?);
        }
        let place = |t: &Expression| {
            matches!(
                t,
                Expression::Local(_)
                    | Expression::Captured(_)
                    | Expression::Global(_)
                    | Expression::Index(..)
            )
        };
        if !targets.iter().all(place) {
            return Err("cannot assign to this".to_owned());
        }
        self.expect("=")?;
        Ok(Statement::Assign(targets, self.expressions()?, line))
    }

    // --- expressions ---

    fn expressions(&mut self) -> Read<Vec<Expression>> {
        let mut list = vec![self.expression()?];
        while self.accept(",")? {
            list.push(self.expression()?);
        }
        Ok(list)
    }

    fn expression(&mut self) -> Read<Expression> {
        self.binary(0)
    }

    fn binary(&mut self, limit: u8) -> Read<Expression> {
        self.deeper(|p| {
            let line = p.line;
            let unary = match p.token {
                Token::Sign("not") => Some(Unary::Not),
                Token::Sign("-") => Some(Unary::Minus),
                Token::Sign("#") => Some(Unary::Length),
                _ => None,
            };
            let mut left = if let Some(what) = unary {
                p.advance()?;
                match (what, p.binary(12)?) {
                    (Unary::Minus, Expression::Number(v)) => Expression::Number(-v),
                    (what, value) => Expression::Unary(what, Box::new(value), line),
                }
            } else {
                p.simple()?
            };
            while let Token::Sign(sign) = p.token {
                let Some((what, before, after)) = strength(sign) else {
                    break;
                };
                if before <= limit {
                    break;
                }
                let line = p.line;
                p.advance()?;
                let right = p.binary(after)?;
                left = Expression::Binary(what, Box::new(left), Box::new(right), line);
            }
            Ok(left)
        })
    }

    fn simple(&mut self) -> Read<Expression> {
        let value = match &self.token {
            Token::Number(v) => Expression::Number(*v),
            Token::Text(text) => Expression::Text(text.clone()),
            Token::Sign("nil") => Expression::Nil,
            Token::Sign("true") => Expression::True,
            Token::Sign("false") => Expression::False,
            Token::Sign("...") => {
                if !self.names().rest {
                    return Err("cannot use '...' outside a function that takes it".to_owned());
                }
                Expression::Rest
            }
            Token::Sign("{") => return self.table(),
            Token::Sign("|") => return self.short_function(),
            Token::Sign("function") => {
                let line = self.line;
                self.advance()?;
                let name = format!("function <{line}>");
                return Ok(Expression::Function(self.function(name, None, line)?));
            }
            _ => return self.suffixed(),
        };
        self.advance()?;
        Ok(value)
    }

    fn suffixed(&mut self) -> Read<Expression> {
        let line = self.line;
        let mut value = if self.accept("(")? {
            let inner = self.expression()?;
            self.expect(")")?;
            if inner.many() {
                Expression::One(Box::new(inner))
            } else {
                inner
            }
        } else if matches!(self.token, Token::Name(_)) {
            let name = self.name()?;
            self.variable(name)
        } else {
            return Err(self.unexpected());
        };
        let mut length = 0;
        loop {
            // A chain of calls is a tree as deep as it is long.
            length += 1;
            if length > DEEPEST * 4 {
                return Err("too long an expression".to_owned());
            }
            match self.token {
                Token::Sign(".") => {
                    self.advance()?;
                    let key = Expression::Text(self.name()?);
                    value = Expression::Index(Box::new(value), Box::new(key), line);
                }
                Token::Sign("[") => {
                    self.advance()?;
                    let key = self.expression()?;
                    self.expect("]")?;
                    value = Expression::Index(Box::new(value), Box::new(key), line);
                }
                Token::Sign(":") => {
                    self.advance()?;
                    let method = self.name()?;
                    value = self.call(value, Some(method))?;
                }
                Token::Sign("(" | "{") | Token::Text(_) => value = self.call(value, None)?,
                _ => return Ok(value),
            }
        }
    }

    fn call(&mut self, function: Expression, method: Option<Str>) -> Read<Expression> {
        let line = self.line;
        let args = match &self.token {
            Token::Text(text) => {
                let text = Expression::Text(text.clone());
                self.advance()?;
                vec![text]
            }
            Token::Sign("{") => vec![self.table()?],
            _ => {
                self.expect("(")?;
                let args = if self.at(")") {
                    Vec::new()
                } else {
                    self.expressions()?
                };
                self.expect(")")?;
                args
            }
        };
        Ok(Expression::Call(Box::new(Call {
            function,
            method,
            args,
            line,
        })))
    }

    fn table(&mut self) -> Read<Expression> {
        self.expect("{")?;
        let mut fields = Vec::new();
        while !self.at("}") {
            if self.accept("[")? {
                let key = self.expression()?;
                self.expect("]")?;
                self.expect("=")?;
                fields.push(Field::Pair(key, self.expression()?));
            } else if let Token::Name(name) = &self.token {
                let name = name.clone();
                let next = match self.ahead.take() {
                    Some(next) => next,
                    None => self.lexer.next()?,
                };
                let pair = next.0 == Token::Sign("=");
                self.ahead = Some(next);
                if pair {
                    self.advance()?;
                    self.advance()?;
                    fields.push(Field::Pair(Expression::Text(name), self.expression()?));
                } else {
                    fields.push(Field::Item(self.expression()?));
                }
            } else {
                fields.push(Field::Item(self.expression()?));
            }
            if !self.accept(",")? && !self.accept(";")? {
                break;
            }
        }
        self.expect("}")?;
        Ok(Expression::Table(fields))
    }

    /// What follows the word `function` and a name.
    fn function(&mut self, name: String, own: Option<Str>, line: u32) -> Read<Arc<Function>> {
        self.functions.push(Names::default());
        let read = self.function_rest(own);
        let names = self.functions.pop().unwrap_or_default();
        let (parameters, body) = read?;
        Ok(Arc::new(Function {
            name,
            line,
            parameters,
            rest: names.rest,
            shared: names.shared,
            captures: names.captures.into_iter().map(|(_, c)| c).collect(),
            body,
        }))
    }

    fn function_rest(&mut self, own: Option<Str>) -> Read<(usize, Block)> {
        self.expect("(")?;
        let mut parameters = 0;
        if let Some(own) = own {
            self.declare(own);
            parameters += 1;
        }
        while !self.at(")") {
            if self.accept("...")? {
                self.names().rest = true;
                break;
            }
            let name = self.name()?;
            self.declare(name);
            parameters += 1;
            if !self.accept(",")? {
                break;
            }
        }
        self.expect(")")?;
        let body = self.block()?;
        self.expect("end")?;
        Ok((parameters, body))
    }

    /// `|a, b| a + b`: a function that gives one value.
    fn short_function(&mut self) -> Read<Expression> {
        let line = self.line;
        self.advance()?;
        self.functions.push(Names::default());
        let read = self.short_function_rest(line);
        let names = self.functions.pop().unwrap_or_default();
        let (parameters, body) = read?;
        Ok(Expression::Function(Arc::new(Function {
            name: format!("function <{line}>"),
            line,
            parameters,
            rest: false,
            shared: names.shared,
            captures: names.captures.into_iter().map(|(_, c)| c).collect(),
            body,
        })))
    }

    fn short_function_rest(&mut self, line: u32) -> Read<(usize, Block)> {
        let mut parameters = 0;
        while !self.at("|") {
            let name = self.name()?;
            self.declare(name);
            parameters += 1;
            if !self.accept(",")? {
                break;
            }
        }
        self.expect("|")?;
        let value = self.expression()?;
        Ok((
            parameters,
            vec![(Statement::Return(vec![value], line), line)],
        ))
    }
}

/// How strongly a sign holds what is before and after it.
fn strength(sign: &str) -> Option<(Binary, u8, u8)> {
    Some(match sign {
        "or" => (Binary::Or, 1, 1),
        "and" => (Binary::And, 2, 2),
        "<" => (Binary::Less, 3, 3),
        ">" => (Binary::Greater, 3, 3),
        "<=" => (Binary::LessEqual, 3, 3),
        ">=" => (Binary::GreaterEqual, 3, 3),
        "~=" => (Binary::Unequal, 3, 3),
        "==" => (Binary::Equal, 3, 3),
        // To the right.
        ".." => (Binary::Concat, 9, 8),
        "+" => (Binary::Add, 10, 10),
        "-" => (Binary::Subtract, 10, 10),
        "*" => (Binary::Multiply, 11, 11),
        "/" => (Binary::Divide, 11, 11),
        "%" => (Binary::Modulo, 11, 11),
        "^" => (Binary::Power, 14, 13),
        _ => return None,
    })
}
