// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Words and signs of a script.

use crate::value::{Str, parse_number};

/// A word or a sign.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Token {
    Name(Str),
    Text(Str),
    Number(f64),
    /// A word of the language or a sign.
    Sign(&'static str),
    End,
}

const WORDS: [&str; 22] = [
    "and", "break", "do", "else", "elseif", "end", "false", "for", "function", "goto", "if", "in",
    "local", "nil", "not", "or", "repeat", "return", "then", "true", "until", "while",
];

/// The longest first.
const SIGNS: [&str; 33] = [
    "...", "..", "==", "~=", "!=", "<=", ">=", "::", "+", "-", "*", "/", "%", "^", "#", "<", ">",
    "=", "(", ")", "{", "}", "[", "]", ";", ":", ",", ".", "|", "//", "<<", ">>", "&",
];

/// Reads tokens one after another.
pub(crate) struct Lexer<'a> {
    rest: &'a str,
    /// The line of what comes next.
    pub line: u32,
}

impl<'a> Lexer<'a> {
    pub fn new(source: &'a str) -> Self {
        let source = source.strip_prefix('\u{feff}').unwrap_or(source);
        // A first line for a shell.
        let rest = match source.strip_prefix('#') {
            Some(shell) => shell.find('\n').map_or("", |i| &shell[i..]),
            None => source,
        };
        Self { rest, line: 1 }
    }

    fn take(&mut self, len: usize) -> &'a str {
        let (taken, rest) = self.rest.split_at(len);
        self.line += taken.bytes().filter(|&b| b == b'\n').count() as u32;
        self.rest = rest;
        taken
    }

    fn skip_blank(&mut self) -> Result<(), String> {
        loop {
            let blank = self.rest.len() - self.rest.trim_start().len();
            self.take(blank);
            let Some(comment) = self.rest.strip_prefix("--") else {
                return Ok(());
            };
            if long_level(comment).is_some() {
                self.take(2);
                self.long_text()?;
            } else {
                let end = self.rest.find('\n').unwrap_or(self.rest.len());
                self.take(end);
            }
        }
    }

    /// The next token and its line.
    pub fn next(&mut self) -> Result<(Token, u32), String> {
        self.skip_blank()?;
        let line = self.line;
        Ok((self.token()?, line))
    }

    fn token(&mut self) -> Result<Token, String> {
        let Some(first) = self.rest.chars().next() else {
            return Ok(Token::End);
        };
        if first == '_' || first.is_alphabetic() {
            let end = { self.rest }
                .find(|c: char| c != '_' && !c.is_alphanumeric())
                .unwrap_or(self.rest.len());
            let word = self.take(end);
            return Ok(match WORDS.iter().find(|w| **w == word) {
                Some(word) => Token::Sign(word),
                None => Token::Name(Str::new(word)),
            });
        }
        let second = self.rest.chars().nth(1).unwrap_or(' ');
        if first.is_ascii_digit() || (first == '.' && second.is_ascii_digit()) {
            return self.number();
        }
        if first == '"' || first == '\'' {
            return self.quoted(first);
        }
        if first == '[' && long_level(self.rest).is_some() {
            return Ok(Token::Text(Str::new(self.long_text()?)));
        }
        // `//` is no division here, and `<<` no shift: two signs that make no sense together.
        let sign = { SIGNS.iter() }.find(|s| {
            s.len() < 3 && self.rest.starts_with(**s)
                || **s == "..." && self.rest.starts_with("...")
        });
        match sign {
            Some(&sign) => {
                self.take(sign.len());
                Ok(Token::Sign(if sign == "!=" { "~=" } else { sign }))
            }
            None => Err(format!("unexpected symbol near '{first}'")),
        }
    }

    fn number(&mut self) -> Result<Token, String> {
        let hex = self.rest.starts_with("0x") || self.rest.starts_with("0X");
        let mut before = ' ';
        let end = { self.rest.char_indices() }
            .find(|&(_, c)| {
                let sign = matches!(c, '+' | '-')
                    && (matches!(before, 'p' | 'P') || (!hex && matches!(before, 'e' | 'E')));
                before = c;
                !(sign || c == '.' || c == '_' || c.is_ascii_alphanumeric())
            })
            .map_or(self.rest.len(), |(i, _)| i);
        // `1..2`: two numbers put together.
        let end = self.rest[..end].find("..").unwrap_or(end);
        let text = self.take(end);
        let value = parse_number(text).ok_or_else(|| format!("malformed number near '{text}'"))?;
        Ok(Token::Number(value))
    }

    fn long_text(&mut self) -> Result<&'a str, String> {
        let level = long_level(self.rest).unwrap_or(0);
        self.take(level + 2);
        let close = format!("]{}]", "=".repeat(level));
        let end = self.rest.find(&close).ok_or("unfinished long string")?;
        let text = self.take(end);
        self.take(close.len());
        let text = text.strip_prefix('\r').unwrap_or(text);
        Ok(text.strip_prefix('\n').unwrap_or(text))
    }

    fn quoted(&mut self, mark: char) -> Result<Token, String> {
        self.take(1);
        let mut out = String::new();
        loop {
            let Some(c) = self.rest.chars().next() else {
                return Err("unfinished string".to_owned());
            };
            self.take(c.len_utf8());
            match c {
                '\n' => return Err("unfinished string".to_owned()),
                '\\' => self.escape(&mut out)?,
                c if c == mark => return Ok(Token::Text(Str::new(&out))),
                c => out.push(c),
            }
        }
    }

    fn escape(&mut self, out: &mut String) -> Result<(), String> {
        let c = self.rest.chars().next().ok_or("unfinished string")?;
        if c.is_ascii_digit() {
            let len = { self.rest.bytes().take(3) }
                .take_while(u8::is_ascii_digit)
                .count();
            let code = self.take(len).parse().unwrap_or(u32::MAX);
            let c = { char::from_u32(code) }.filter(|_| code < 256);
            out.push(c.ok_or("decimal escape too large")?);
            return Ok(());
        }
        self.take(c.len_utf8());
        out.push(match c {
            'n' => '\n',
            't' => '\t',
            'r' => '\r',
            'a' => '\u{7}',
            'b' => '\u{8}',
            'f' => '\u{c}',
            'v' => '\u{b}',
            '\\' | '"' | '\'' | '\n' | '/' | '[' | ']' => c,
            'z' => {
                let blank = self.rest.len() - self.rest.trim_start().len();
                self.take(blank);
                return Ok(());
            }
            'x' => {
                let code = self
                    .rest
                    .get(..2)
                    .and_then(|t| u32::from_str_radix(t, 16).ok());
                self.take(2.min(self.rest.len()));
                code.and_then(char::from_u32)
                    .ok_or("hexadecimal digit expected")?
            }
            'u' => {
                let inner = self.rest.strip_prefix('{').and_then(|t| t.split_once('}'));
                let digits = inner
                    .map(|(digits, _)| digits)
                    .ok_or("missing '{' in \\u{xxxx}")?;
                self.take(digits.len() + 2);
                { u32::from_str_radix(digits, 16).ok() }
                    .and_then(char::from_u32)
                    .ok_or("UTF-8 value too large")?
            }
            _ => return Err(format!("invalid escape sequence near '\\{c}'")),
        });
        Ok(())
    }
}

/// How many `=` are in the long bracket at the beginning of a text, if there is one.
fn long_level(text: &str) -> Option<usize> {
    let level = text
        .strip_prefix('[')?
        .bytes()
        .take_while(|&b| b == b'=')
        .count();
    (text.as_bytes().get(level + 1) == Some(&b'[')).then_some(level)
}
