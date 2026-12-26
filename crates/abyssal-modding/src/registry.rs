// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Who listens to what (ADR 0035; `docs/specs/lua-mods.md` §4, §5, §7).
//!
//! The registry knows no language: `F` is whatever a language calls its functions.

use std::collections::HashMap;

/// A function that listens to an event.
#[derive(Debug, Clone, PartialEq)]
struct Listener<F> {
    name: String,
    function: F,
}

/// When a patch is called.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum When {
    /// Before the method; it can leave the method out.
    Before,
    /// After it; it can change what the method gives.
    After,
}

/// A function that is called with a method.
#[derive(Debug, Clone, PartialEq)]
struct Patch<F> {
    name: String,
    when: When,
    function: F,
}

/// A function that is called later.
#[derive(Debug, Clone, PartialEq)]
struct Later<F> {
    at: f64,
    function: F,
}

/// All functions of mods that wait for something.
#[derive(Debug, Clone)]
pub struct Registry<F> {
    events: HashMap<String, Vec<Listener<F>>>,
    /// By type and method.
    patches: HashMap<String, Vec<Patch<F>>>,
    timers: Vec<Later<F>>,
    /// The seconds since the beginning.
    now: f64,
    unnamed: u64,
}

impl<F> Default for Registry<F> {
    fn default() -> Self {
        Self {
            events: HashMap::new(),
            patches: HashMap::new(),
            timers: Vec::new(),
            now: 0.0,
            unnamed: 0,
        }
    }
}

fn event_key(event: &str) -> String {
    event.to_lowercase()
}

fn method_key(of: &str, method: &str) -> String {
    format!("{of}.{method}")
}

impl<F: Clone> Registry<F> {
    fn name(&mut self, name: Option<&str>) -> String {
        name.map_or_else(
            || {
                self.unnamed += 1;
                format!("unnamed {}", self.unnamed)
            },
            str::to_owned,
        )
    }

    /// Lets a function listen to an event; gives back the one that listened under the same name.
    pub fn add(&mut self, event: &str, name: Option<&str>, function: F) -> Option<F> {
        let name = self.name(name);
        let listeners = self.events.entry(event_key(event)).or_default();
        if let Some(known) = listeners.iter_mut().find(|l| l.name == name) {
            return Some(std::mem::replace(&mut known.function, function));
        }
        listeners.push(Listener { name, function });
        None
    }

    /// Ends the listening; gives back the function.
    pub fn remove(&mut self, event: &str, name: &str) -> Option<F> {
        let listeners = self.events.get_mut(&event_key(event))?;
        let i = listeners.iter().position(|l| l.name == name)?;
        Some(listeners.remove(i).function)
    }

    /// Whether anybody listens to an event.
    #[must_use]
    pub fn hears(&self, event: &str) -> bool {
        // Most names come in small letters already.
        let known = |key: &str| self.events.get(key).is_some_and(|l| !l.is_empty());
        !self.events.is_empty() && (known(event) || known(&event_key(event)))
    }

    /// The functions of an event in the order in which they came.
    #[must_use]
    pub fn listeners(&self, event: &str) -> Vec<F> {
        { self.events.get(&event_key(event)).into_iter().flatten() }
            .map(|l| l.function.clone())
            .collect()
    }

    /// Lets a function be called with a method; gives the name of the patch and the function that had
    /// this name before.
    pub fn patch(
        &mut self,
        name: Option<&str>,
        of: &str,
        method: &str,
        when: When,
        function: F,
    ) -> (String, Option<F>) {
        let name = self.name(name);
        let patches = self.patches.entry(method_key(of, method)).or_default();
        let known = { patches.iter_mut() }.find(|p| p.name == name && p.when == when);
        if let Some(known) = known {
            let before = std::mem::replace(&mut known.function, function);
            return (name, Some(before));
        }
        patches.push(Patch {
            name: name.clone(),
            when,
            function,
        });
        (name, None)
    }

    /// Ends a patch; gives back the function.
    pub fn unpatch(&mut self, name: &str, of: &str, method: &str, when: When) -> Option<F> {
        let patches = self.patches.get_mut(&method_key(of, method))?;
        let i = { patches.iter() }.position(|p| p.name == name && p.when == when)?;
        Some(patches.remove(i).function)
    }

    /// Whether anybody has patched a method.
    #[must_use]
    pub fn patched(&self, of: &str, method: &str) -> bool {
        !self.patches.is_empty() && { self.patches.get(&method_key(of, method)) }
            .is_some_and(|p| !p.is_empty())
    }

    /// The functions that are called with a method in the order in which they came.
    #[must_use]
    pub fn patches(&self, of: &str, method: &str, when: When) -> Vec<F> {
        {
            self.patches
                .get(&method_key(of, method))
                .into_iter()
                .flatten()
        }
        .filter(|p| p.when == when)
        .map(|p| p.function.clone())
        .collect()
    }

    /// Calls a function after so many seconds.
    pub fn later(&mut self, seconds: f64, function: F) {
        let at = self.now + seconds.max(0.0);
        self.timers.push(Later { at, function });
    }

    /// Time goes by; gives the functions whose time has come, the earliest first. What they ask for
    /// themselves waits for the next time.
    pub fn advance(&mut self, seconds: f64) -> Vec<F> {
        self.now += seconds;
        let now = self.now;
        let mut due: Vec<_> = self.timers.extract_if(.., |t| t.at <= now).collect();
        due.sort_by(|a, b| a.at.total_cmp(&b.at));
        due.into_iter().map(|t| t.function).collect()
    }

    /// The seconds since the beginning.
    #[must_use]
    pub fn now(&self) -> f64 {
        self.now
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events() {
        let mut r = Registry::default();
        assert!(!r.hears("think"));
        assert_eq!(r.add("Think", Some("a"), 1), None);
        r.add("think", None, 2);
        r.add("think", None, 3);
        assert_eq!(r.add("THINK", Some("a"), 4), Some(1));
        assert!(r.hears("think") && r.hears("tHink") && !r.hears("other"));
        assert_eq!(r.listeners("think"), [4, 2, 3]);
        assert_eq!(r.remove("think", "a"), Some(4));
        assert_eq!(r.remove("think", "a"), None);
        assert_eq!(r.listeners("think"), [2, 3]);
    }

    #[test]
    fn patches() {
        let mut r = Registry::default();
        let (name, _) = r.patch(None, "T", "M", When::Before, 1);
        r.patch(Some("x"), "T", "M", When::After, 2);
        assert_eq!(r.patch(Some("x"), "T", "M", When::After, 3).1, Some(2));
        assert!(r.patched("T", "M") && !r.patched("T", "N"));
        assert_eq!(r.patches("T", "M", When::After), [3]);
        assert_eq!(r.unpatch(&name, "T", "M", When::After), None);
        assert_eq!(r.unpatch(&name, "T", "M", When::Before), Some(1));
        assert!(r.patches("T", "M", When::Before).is_empty());
    }

    #[test]
    fn timers() {
        let mut r = Registry::default();
        r.later(0.2, 'b');
        r.later(0.1, 'a');
        r.later(1.0, 'c');
        r.later(-1.0, 'n');
        assert_eq!(r.advance(0.0), ['n']);
        assert_eq!(r.advance(0.5), ['a', 'b']);
        assert!(r.advance(0.4).is_empty());
        assert_eq!(r.advance(0.1 + 1e-9), ['c']);
    }
}
