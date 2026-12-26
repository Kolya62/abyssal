// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The machine: everything scripts have made, and the ways into them.

use std::sync::Arc;

use crate::code::Proto;
use crate::compile::compile;
use crate::error::{Error, SyntaxError};
use crate::host::{Host, Native, Result, Values};
use crate::library;
use crate::store::{Store, Trace};
use crate::table::Table;
use crate::value::{CellId, Closure, FunctionId, Str, TableId, ThreadId, Value};

/// The most calls from the engine into scripts inside one another. Each needs some of the thread's
/// own stack.
const DEEPEST: u32 = 120;

/// Steps back and calls a script may take before it is stopped, for one call from outside.
const PATIENCE: u64 = 200_000_000;

/// How many new things are made at least before the unused ones are looked for.
const GARBAGE: usize = 200_000;

/// The calls of one thread of a script.
#[derive(Debug)]
pub(crate) struct Thread<H: Host> {
    pub stack: Vec<Value<H>>,
    pub frames: Vec<Frame<H>>,
}

/// A call of a function written in Lua.
#[derive(Debug)]
pub(crate) struct Frame<H: Host> {
    pub proto: Arc<Proto>,
    pub cells: Arc<[CellId]>,
    /// Where its part of the stack begins; the function itself lies below it.
    pub base: usize,
    /// The next step.
    pub next: usize,
    /// How many values the caller wants, or [`crate::code::ALL`].
    pub wanted: u16,
    /// What was given beyond the parameters.
    pub rest: Vec<Value<H>>,
}

/// A coroutine.
#[derive(Debug)]
pub(crate) enum Coroutine<H: Host> {
    /// Not begun: what it will call.
    New(Value<H>),
    /// It has given something and waits, for so many values.
    Waiting(Thread<H>, usize, u16),
    Running,
    Dead,
}

/// Values the engine keeps between calls.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct KeptId(u32);

/// Everything scripts have made.
pub struct Vm<H: Host> {
    pub(crate) tables: Store<Table<H>>,
    pub(crate) functions: Store<Closure>,
    pub(crate) cells: Store<Value<H>>,
    pub(crate) threads: Store<Coroutine<H>>,
    kept: Store<Value<H>>,
    globals: TableId,
    /// The table with the functions of strings (`("x"):upper()`).
    pub(crate) strings: TableId,
    /// The coroutine that runs, if one does.
    pub(crate) current: Option<ThreadId>,
    pub(crate) depth: u32,
    pub(crate) patience: u64,
    /// What [`Self::patience`] is at the beginning of a call from outside.
    most_steps: u64,
    made: usize,
    limit: usize,
    /// The step that last asked the engine for something.
    pub(crate) here: Option<(Arc<Proto>, usize)>,
    /// The state of `math.random`.
    pub(crate) random: u64,
}

/// An empty shell, for the time the machine is somewhere else. It can run nothing.
impl<H: Host> Default for Vm<H> {
    fn default() -> Self {
        Self {
            tables: Store::default(),
            functions: Store::default(),
            cells: Store::default(),
            threads: Store::default(),
            kept: Store::default(),
            globals: TableId(u32::MAX),
            strings: TableId(u32::MAX),
            current: None,
            depth: 0,
            patience: 0,
            most_steps: PATIENCE,
            made: 0,
            limit: GARBAGE,
            here: None,
            random: 0x2545_f491_4f6c_dd1d,
        }
    }
}

impl<H: Host> Vm<H> {
    /// A machine with the functions every script can use.
    #[must_use]
    pub fn new() -> Self {
        let mut vm = Self::default();
        vm.globals = vm.new_table();
        vm.strings = vm.new_table();
        library::open(&mut vm);
        vm
    }

    /// "script:line" of what last asked the engine for something: who calls a [`Native`] or asks an
    /// object.
    #[must_use]
    pub fn place(&self) -> Option<String> {
        let (proto, next) = self.here.as_ref()?;
        Some(proto.place(*next))
    }

    /// Sets how many loops and calls a script may make for one call from outside.
    pub fn set_most_steps(&mut self, steps: u64) {
        self.most_steps = steps;
    }

    /// Begins the numbers of `math.random` anew.
    pub fn seed(&mut self, seed: u64) {
        self.random = crate::value::mix(seed ^ 0x9e37_79b9_7f4a_7c15) | 1;
    }

    // --- tables ---

    /// A new, empty table.
    pub fn new_table(&mut self) -> TableId {
        self.made += 1;
        TableId(self.tables.insert(Table::default()))
    }

    /// A list.
    pub fn list(&mut self, values: impl IntoIterator<Item = Value<H>>) -> TableId {
        let id = self.new_table();
        if let Some(table) = self.tables.get_mut(id.0) {
            for (i, value) in values.into_iter().enumerate() {
                table.set(Value::Number((i + 1) as f64), value);
            }
        }
        id
    }

    /// The table of all global variables.
    #[must_use]
    pub fn globals(&self) -> TableId {
        self.globals
    }

    /// What a table has for a key, without asking its metatable.
    #[must_use]
    pub fn get(&self, table: TableId, key: &Value<H>) -> Value<H> {
        { self.tables.get(table.0) }.map_or(Value::Nil, |t| t.get(key))
    }

    /// The same for a name.
    #[must_use]
    pub fn field(&self, table: TableId, name: &str) -> Value<H> {
        self.field_str(table, &Str::new(name))
    }

    pub(crate) fn field_str(&self, table: TableId, name: &Str) -> Value<H> {
        { self.tables.get(table.0) }.map_or(Value::Nil, |t| t.get_str(name))
    }

    /// Gives a table a value; a key of `nil` or "not a number" is ignored.
    pub fn set(&mut self, table: TableId, key: impl Into<Value<H>>, value: impl Into<Value<H>>) {
        let key = key.into();
        if key.is_nil() || matches!(key, Value::Number(v) if v.is_nan()) {
            return;
        }
        if let Some(t) = self.tables.get_mut(table.0) {
            t.set(key, value.into());
        }
    }

    /// Gives a table a function of the engine.
    pub fn set_native(&mut self, table: TableId, native: Native<H>) {
        self.set(table, native.name, native);
    }

    /// How many values the list in a table has.
    #[must_use]
    pub fn len(&self, table: TableId) -> usize {
        self.tables.get(table.0).map_or(0, Table::len)
    }

    /// Whether a table has nothing.
    #[must_use]
    pub fn is_empty(&self, table: TableId) -> bool {
        { self.tables.get(table.0) }.is_none_or(|t| t.iter().next().is_none())
    }

    /// The keys and values of a table in the order in which they came.
    #[must_use]
    pub fn pairs(&self, table: TableId) -> Vec<(Value<H>, Value<H>)> {
        { self.tables.get(table.0).into_iter() }
            .flat_map(Table::iter)
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect()
    }

    /// The values of the list in a table.
    #[must_use]
    pub fn items(&self, table: TableId) -> Values<H> {
        self.tables
            .get(table.0)
            .map_or_else(Vec::new, |t| (1..=t.len()).map(|i| t.get_at(i)).collect())
    }

    /// Gives a table another one with its special functions.
    pub fn set_metatable(&mut self, table: TableId, meta: Option<TableId>) {
        if let Some(t) = self.tables.get_mut(table.0) {
            t.meta = meta;
        }
    }

    // --- what the engine keeps ---

    /// Keeps a value, a function of a script for example, until it is given back.
    pub fn keep(&mut self, value: Value<H>) -> KeptId {
        KeptId(self.kept.insert(value))
    }

    /// A value that is kept.
    #[must_use]
    pub fn kept(&self, id: KeptId) -> Value<H> {
        self.kept.get(id.0).cloned().unwrap_or_default()
    }

    /// Gives a value back.
    pub fn release(&mut self, id: KeptId) {
        self.kept.remove(id.0);
    }

    // --- scripts ---

    /// Reads a script; the function runs it.
    pub fn load(&mut self, source: &str, name: &str) -> std::result::Result<Value<H>, SyntaxError> {
        let proto = Arc::new(compile(source, name)?);
        Ok(Value::Function(self.new_function(Closure {
            proto,
            cells: Arc::from([]),
        })))
    }

    pub(crate) fn new_function(&mut self, closure: Closure) -> FunctionId {
        self.made += 1;
        FunctionId(self.functions.insert(closure))
    }

    pub(crate) fn new_cell(&mut self, value: Value<H>) -> CellId {
        self.made += 1;
        CellId(self.cells.insert(value))
    }

    /// Calls anything that can be called.
    pub fn call(
        &mut self,
        cx: &mut H::Context<'_>,
        function: &Value<H>,
        args: Values<H>,
    ) -> Result<Values<H>, H> {
        if self.depth == 0 {
            self.patience = self.most_steps;
        }
        if self.depth >= DEEPEST {
            return Err(Error::new("stack overflow"));
        }
        self.depth += 1;
        let result = self.call_deeper(cx, function, args);
        self.depth -= 1;
        if self.depth == 0 && self.made >= self.limit {
            // Nothing runs, so everything in use can be reached from here.
            if let Ok(values) = &result {
                self.collect(values);
            } else {
                self.collect(&[]);
            }
        }
        result
    }

    fn call_deeper(
        &mut self,
        cx: &mut H::Context<'_>,
        function: &Value<H>,
        args: Values<H>,
    ) -> Result<Values<H>, H> {
        match function {
            Value::Function(id) => {
                let mut thread = Thread {
                    stack: Vec::with_capacity(args.len() + 16),
                    frames: Vec::new(),
                };
                thread.stack.push(Value::Nil);
                thread.stack.extend(args);
                self.enter(&mut thread, *id, 1, crate::code::ALL)?;
                match self.run(cx, &mut thread)? {
                    crate::run::Stop::Returned(values) => Ok(values),
                    crate::run::Stop::Gave(..) => {
                        Err(Error::new("attempt to yield across a call of the engine"))
                    }
                }
            }
            Value::Native(native) => (native.call)(self, cx, args),
            Value::Object(object) => H::call(self, cx, object, args),
            other => {
                let Some(meta) = self.special(other, "__call") else {
                    let kind = other.type_name();
                    return Err(Error::new(format!("attempt to call a {kind} value")));
                };
                let mut all = vec![other.clone()];
                all.extend(args);
                self.call(cx, &meta, all)
            }
        }
    }

    /// A special function of a value (`__index` and so on).
    pub(crate) fn special(&self, value: &Value<H>, name: &str) -> Option<Value<H>> {
        let meta = match value {
            Value::Table(id) => self.tables.get(id.0)?.meta?,
            _ => return None,
        };
        Some(self.field(meta, name)).filter(|v| !v.is_nil())
    }

    // --- tidying up ---

    /// Forgets what no script can reach any more.
    pub fn tidy_up(&mut self) {
        if self.depth == 0 {
            self.collect(&[]);
        }
    }

    /// How many things there are.
    #[must_use]
    pub fn size(&self) -> usize {
        self.tables.len() + self.functions.len() + self.cells.len() + self.threads.len()
    }

    fn collect(&mut self, held: &[Value<H>]) {
        let mut trace = Trace::new(
            self.tables.capacity(),
            self.functions.capacity(),
            self.cells.capacity(),
            self.threads.capacity(),
        );
        trace.table(self.globals);
        trace.table(self.strings);
        for value in self.kept.iter().chain(held) {
            trace.value(value);
        }
        trace.follow(self);
        self.tables.retain(&trace.tables);
        self.functions.retain(&trace.functions);
        self.cells.retain(&trace.cells);
        self.threads.retain(&trace.threads);
        self.made = 0;
        self.limit = GARBAGE.max(self.size());
    }
}
