// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Where the machine keeps what scripts make, and how it finds what is still in use.

use crate::host::Host;
use crate::value::{CellId, FunctionId, TableId, ThreadId, Value};
use crate::vm::{Coroutine, Thread, Vm};

/// Things with a number each. Numbers of things that are gone are given again.
#[derive(Debug)]
pub(crate) struct Store<T> {
    things: Vec<Option<T>>,
    free: Vec<u32>,
}

impl<T> Default for Store<T> {
    fn default() -> Self {
        Self {
            things: Vec::new(),
            free: Vec::new(),
        }
    }
}

impl<T> Store<T> {
    pub fn insert(&mut self, thing: T) -> u32 {
        if let Some(id) = self.free.pop()
            && let Some(place) = self.things.get_mut(id as usize)
        {
            *place = Some(thing);
            return id;
        }
        self.things.push(Some(thing));
        self.things.len() as u32 - 1
    }

    pub fn get(&self, id: u32) -> Option<&T> {
        self.things.get(id as usize)?.as_ref()
    }

    pub fn get_mut(&mut self, id: u32) -> Option<&mut T> {
        self.things.get_mut(id as usize)?.as_mut()
    }

    pub fn remove(&mut self, id: u32) {
        if let Some(place) = self.things.get_mut(id as usize)
            && place.take().is_some()
        {
            self.free.push(id);
        }
    }

    pub fn iter(&self) -> impl Iterator<Item = &T> {
        self.things.iter().flatten()
    }

    pub fn len(&self) -> usize {
        self.things.len() - self.free.len()
    }

    pub fn capacity(&self) -> usize {
        self.things.len()
    }

    /// Forgets everything that is not marked.
    pub fn retain(&mut self, marked: &[bool]) {
        for id in 0..self.things.len() {
            if !marked.get(id).copied().unwrap_or(false) {
                self.remove(id as u32);
            }
        }
    }
}

/// What has been found to be in use.
pub(crate) struct Trace {
    pub tables: Vec<bool>,
    pub functions: Vec<bool>,
    pub cells: Vec<bool>,
    pub threads: Vec<bool>,
    /// Found, but not looked into yet.
    open: Vec<Found>,
}

#[derive(Clone, Copy)]
enum Found {
    Table(u32),
    Function(u32),
    Cell(u32),
    Thread(u32),
}

impl Trace {
    pub fn new(tables: usize, functions: usize, cells: usize, threads: usize) -> Self {
        Self {
            tables: vec![false; tables],
            functions: vec![false; functions],
            cells: vec![false; cells],
            threads: vec![false; threads],
            open: Vec::new(),
        }
    }

    fn mark(&mut self, found: Found) {
        let place = match found {
            Found::Table(id) => self.tables.get_mut(id as usize),
            Found::Function(id) => self.functions.get_mut(id as usize),
            Found::Cell(id) => self.cells.get_mut(id as usize),
            Found::Thread(id) => self.threads.get_mut(id as usize),
        };
        if let Some(place) = place
            && !std::mem::replace(place, true)
        {
            self.open.push(found);
        }
    }

    pub fn table(&mut self, TableId(id): TableId) {
        self.mark(Found::Table(id));
    }

    pub fn value<H: Host>(&mut self, value: &Value<H>) {
        match value {
            Value::Table(TableId(id)) => self.mark(Found::Table(*id)),
            Value::Function(FunctionId(id)) => self.mark(Found::Function(*id)),
            Value::Cell(CellId(id)) => self.mark(Found::Cell(*id)),
            Value::Thread(ThreadId(id)) => self.mark(Found::Thread(*id)),
            Value::Walk(walk) => {
                for value in walk.items.iter().flatten() {
                    self.value(value);
                }
            }
            _ => {}
        }
    }

    fn thread<H: Host>(&mut self, thread: &Thread<H>) {
        for value in &thread.stack {
            self.value(value);
        }
        for frame in &thread.frames {
            for CellId(id) in frame.cells.iter() {
                self.mark(Found::Cell(*id));
            }
            for value in &frame.rest {
                self.value(value);
            }
        }
    }

    /// Looks into everything that was found until there is nothing new.
    pub fn follow<H: Host>(&mut self, vm: &Vm<H>) {
        while let Some(found) = self.open.pop() {
            match found {
                Found::Table(id) => {
                    if let Some(table) = vm.tables.get(id) {
                        if let Some(meta) = table.meta {
                            self.table(meta);
                        }
                        for (key, value) in table.iter() {
                            self.value(key);
                            self.value(value);
                        }
                    }
                }
                Found::Function(id) => {
                    if let Some(function) = vm.functions.get(id) {
                        for CellId(id) in function.cells.iter() {
                            self.mark(Found::Cell(*id));
                        }
                    }
                }
                Found::Cell(id) => {
                    if let Some(value) = vm.cells.get(id) {
                        self.value(value);
                    }
                }
                Found::Thread(id) => match vm.threads.get(id) {
                    Some(Coroutine::New(function)) => self.value(function),
                    Some(Coroutine::Waiting(thread, ..)) => self.thread(thread),
                    _ => {}
                },
            }
        }
    }
}
