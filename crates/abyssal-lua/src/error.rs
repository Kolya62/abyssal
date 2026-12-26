// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What goes wrong in scripts.

use std::fmt;
use std::ops::Deref;

use crate::host::Host;
use crate::value::{Value, number_text};

/// An error a script has raised, or run into. Small, because every step of a script may give one.
#[derive(Debug, Clone)]
pub struct Error<H: Host>(Box<Details<H>>);

/// What an [`Error`] knows.
#[derive(Debug, Clone)]
pub struct Details<H: Host> {
    /// What was raised; a text unless the script raised something else.
    pub value: Value<H>,
    /// How many calls up the place belongs that is put before the text. 0: none.
    pub(crate) level: u32,
    /// The calls that led to it, the innermost first.
    pub trace: Vec<String>,
}

impl<H: Host> Deref for Error<H> {
    type Target = Details<H>;

    fn deref(&self) -> &Details<H> {
        &self.0
    }
}

impl<H: Host> Error<H> {
    /// What was raised.
    #[must_use]
    pub fn into_value(self) -> Value<H> {
        self.0.value
    }

    /// An error with a text; the place in the script is put before it.
    #[must_use]
    pub fn new(text: impl AsRef<str>) -> Self {
        Self(Box::new(Details {
            value: Value::text(text.as_ref()),
            level: 1,
            trace: Vec::new(),
        }))
    }

    /// What `error(value, level)` raises.
    pub(crate) fn raised(value: Value<H>, level: u32) -> Self {
        let level = if matches!(value, Value::Str(_)) {
            level
        } else {
            0
        };
        Self(Box::new(Details {
            value,
            level,
            trace: Vec::new(),
        }))
    }

    /// "bad argument #1 to 'insert' (table expected, got nil)".
    #[must_use]
    pub fn argument(number: usize, function: &str, expected: &str, got: &Value<H>) -> Self {
        let got = got.type_name();
        Self::new(format!(
            "bad argument #{number} to '{function}' ({expected} expected, got {got})"
        ))
    }

    /// A call was left: notes it, and puts the place before the text when it belongs there.
    pub(crate) fn passes(&mut self, place: &str, function: &str) {
        let details = &mut *self.0;
        if details.level > 0 {
            details.level -= 1;
            if details.level == 0
                && let Value::Str(text) = &details.value
            {
                details.value = Value::text(&format!("{place}: {text}"));
            }
        }
        if details.trace.len() < 32 {
            details.trace.push(format!("{place}: in {function}"));
        }
    }
}

impl<H: Host> fmt::Display for Error<H> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.value {
            Value::Str(text) => text.fmt(f),
            Value::Number(v) => f.write_str(&number_text(*v)),
            other => write!(f, "(a {} was raised)", other.type_name()),
        }
    }
}

impl<H: Host> std::error::Error for Error<H> {}

/// A script that cannot be read.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{script}:{line}: {text}")]
pub struct SyntaxError {
    /// The script.
    pub script: String,
    /// The line, counted from 1.
    pub line: u32,
    /// What is wrong.
    pub text: String,
}
