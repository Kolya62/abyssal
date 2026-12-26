// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Tables. They remember the order in which their keys came, and every loop over a table goes in that
//! order: scripts for LuaCs count on it.

use hashbrown::HashTable;

use crate::host::Host;
use crate::value::{CellId, FunctionId, Str, TableId, ThreadId, Value, mix};

/// What a table can have as a key: everything but `nil` and "not a number".
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Key<H: Host>(Value<H>);

/// A table of a script.
#[derive(Debug)]
pub(crate) struct Table<H: Host> {
    /// In the order the keys came. A key without a value was removed; it keeps its place until the
    /// table is tidied up.
    entries: Vec<(Key<H>, Value<H>)>,
    /// Where the keys 1, 2, 3 … are among the entries.
    numbers: Vec<u32>,
    /// Where all other keys are.
    others: HashTable<u32>,
    /// How many of the entries were removed.
    removed: usize,
    /// All of 1 to this have a value, and the next one has none.
    length: usize,
    /// The table with this one's special functions.
    pub meta: Option<TableId>,
}

impl<H: Host> Default for Table<H> {
    fn default() -> Self {
        Self {
            entries: Vec::new(),
            numbers: Vec::new(),
            others: HashTable::new(),
            removed: 0,
            length: 0,
            meta: None,
        }
    }
}

fn hash<H: Host>(key: &Value<H>) -> u64 {
    let id = |kind: u64, id: u32| mix((kind << 32) | u64::from(id));
    match key {
        Value::Bool(v) => mix(1 + u64::from(*v)),
        Value::Number(v) => mix(v.to_bits()),
        Value::Str(v) => v.hash_value(),
        Value::Table(TableId(v)) => id(1, *v),
        Value::Function(FunctionId(v)) => id(2, *v),
        Value::Thread(ThreadId(v)) => id(3, *v),
        Value::Cell(CellId(v)) => id(4, *v),
        Value::Native(v) => mix(v.name.len() as u64),
        Value::Object(v) => mix(H::hash(v)),
        Value::Nil | Value::Walk(_) => 0,
    }
}

/// The place of a whole number of at least 1 in a list.
fn list_index(v: f64) -> Option<usize> {
    let i = v as usize;
    (i >= 1 && i as f64 == v).then_some(i)
}

impl<H: Host> Table<H> {
    fn place(&self, key: &Value<H>) -> Option<usize> {
        if let Value::Number(v) = key
            && let Some(i) = list_index(*v)
            && let Some(&at) = self.numbers.get(i - 1)
        {
            return Some(at as usize);
        }
        let entries = &self.entries;
        self.others
            .find(hash(key), |&at| {
                entries.get(at as usize).is_some_and(|(k, _)| k.0 == *key)
            })
            .map(|&at| at as usize)
    }

    /// The value of a key.
    pub fn get(&self, key: &Value<H>) -> Value<H> {
        self.place(key)
            .and_then(|at| self.entries.get(at))
            .map_or(Value::Nil, |(_, v)| v.clone())
    }

    /// The value of a name.
    pub fn get_str(&self, name: &Str) -> Value<H> {
        let entries = &self.entries;
        let same = |&at: &u32| {
            let key = entries.get(at as usize).map(|(k, _)| &k.0);
            matches!(key, Some(Value::Str(s)) if s == name)
        };
        self.others
            .find(name.hash_value(), same)
            .and_then(|&at| entries.get(at as usize))
            .map_or(Value::Nil, |(_, v)| v.clone())
    }

    /// The value with a number, counted from 1.
    pub fn get_at(&self, i: usize) -> Value<H> {
        match self.numbers.get(i.wrapping_sub(1)) {
            Some(&at) => self
                .entries
                .get(at as usize)
                .map_or(Value::Nil, |(_, v)| v.clone()),
            None => self.get(&Value::Number(i as f64)),
        }
    }

    /// Gives a key a value; `nil` removes it. The key is neither `nil` nor "not a number".
    pub fn set(&mut self, key: Value<H>, value: Value<H>) {
        let index = match &key {
            Value::Number(v) => list_index(*v),
            _ => None,
        };
        let there = !value.is_nil();
        if let Some(at) = self.place(&key) {
            if let Some((_, old)) = self.entries.get_mut(at) {
                match (old.is_nil(), there) {
                    (true, true) => self.removed -= 1,
                    (false, false) => self.removed += 1,
                    _ => {}
                }
                *old = value;
            }
        } else if there {
            self.append(key, value);
        } else {
            return;
        }
        match index {
            Some(i) if there && i == self.length + 1 => {
                self.length = i;
                while !self.get_at(self.length + 1).is_nil() {
                    self.length += 1;
                }
            }
            Some(i) if !there && i <= self.length => self.length = i - 1,
            _ => {}
        }
    }

    fn append(&mut self, key: Value<H>, value: Value<H>) {
        if self.removed > 16 && self.removed > self.entries.len() / 2 {
            self.tidy();
        }
        let at = self.entries.len() as u32;
        self.register(&key, at);
        self.entries.push((Key(key), value));
    }

    /// Notes where a new key is.
    fn register(&mut self, key: &Value<H>, at: u32) {
        if let Value::Number(v) = key
            && list_index(*v) == Some(self.numbers.len() + 1)
        {
            self.numbers.push(at);
            return;
        }
        let entries = &self.entries;
        self.others.insert_unique(hash(key), at, |&at| {
            entries.get(at as usize).map_or(0, |(k, _)| hash(&k.0))
        });
    }

    /// Forgets the keys that were removed.
    fn tidy(&mut self) {
        let old = std::mem::take(&mut self.entries);
        self.numbers.clear();
        self.others.clear();
        self.removed = 0;
        for (key, value) in old {
            if !value.is_nil() {
                let at = self.entries.len() as u32;
                self.register(&key.0, at);
                self.entries.push((key, value));
            }
        }
    }

    /// How many values the list 1, 2, 3 … has.
    pub fn len(&self) -> usize {
        self.length
    }

    /// The entry after a key (`nil`: the first one). `None`: there is no such key.
    pub fn next(&self, key: &Value<H>) -> Option<Option<(Value<H>, Value<H>)>> {
        let from = if key.is_nil() {
            0
        } else {
            self.place(key)? + 1
        };
        Some(self.after(from).map(|(_, k, v)| (k, v)))
    }

    /// The first entry at or after a place, and its place.
    fn after(&self, from: usize) -> Option<(usize, Value<H>, Value<H>)> {
        let rest = self.entries.get(from..)?;
        let i = rest.iter().position(|(_, v)| !v.is_nil())?;
        let (k, v) = rest.get(i)?;
        Some((from + i, k.0.clone(), v.clone()))
    }

    /// All keys and values in their order.
    pub fn iter(&self) -> impl Iterator<Item = (&Value<H>, &Value<H>)> {
        { self.entries.iter() }
            .filter(|(_, v)| !v.is_nil())
            .map(|(k, v)| (&k.0, v))
    }

    /// Makes room at a place of the list, or closes it.
    pub fn shift(&mut self, from: usize, up: bool) {
        let end = self.length;
        if up {
            for i in (from..=end).rev() {
                let v = self.get_at(i);
                self.set(Value::Number((i + 1) as f64), v);
            }
        } else {
            for i in from..=end {
                let v = self.get_at(i + 1);
                self.set(Value::Number(i as f64), v);
            }
        }
    }
}
