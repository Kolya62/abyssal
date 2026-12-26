// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Changing the document, undoing and doing again.
//! Rules: `docs/specs/sub-editor/02-entity-editing.md` §11; ADR 0038, 4: what was before and after is kept as
//! elements, whatever was done.

use abyssal_content::prefabs::MapPrefabs;
use abyssal_xml::lossless::RawElement;

use crate::document::{Document, Entity, EntityType, Handle, Look, shift};

/// An entity as it was or is: its place in the list and its element. `None`: it was not there.
type State = Option<(usize, RawElement)>;

/// What a command has done to one entity.
#[derive(Debug, Clone, PartialEq)]
struct Change {
    handle: Handle,
    kind: EntityType,
    look: Look,
    before: State,
    after: State,
}

/// What a command is called in the list of commands: the key of its text, and what it speaks of.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Label {
    /// The key, such as `Undo.MovedItem`.
    pub key: &'static str,
    /// The names in brackets in the text and what they stand for.
    pub args: Vec<(&'static str, String)>,
}

/// Everything one command has done.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Step {
    /// What it is called.
    pub label: Label,
    changes: Vec<Change>,
}

impl Step {
    /// Whether nothing is different.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.changes.iter().all(|c| c.before == c.after)
    }

    /// The entities it is about.
    pub fn entities(&self) -> impl Iterator<Item = Handle> + '_ {
        self.changes.iter().map(|c| c.handle)
    }

    fn apply(&self, document: &mut Document, back: bool) {
        let set = |c: &Change, document: &mut Document| {
            let state = if back { &c.before } else { &c.after };
            let Some((place, element)) = state else {
                document.take(c.handle);
                return;
            };
            match document.entity_mut(c.handle) {
                Some(entity) => entity.element.clone_from(element),
                None => {
                    let element = element.clone();
                    document.insert(*place, c.kind, element, c.look, Some(c.handle));
                }
            }
        };
        // Places in the list are right only in the order in which they were noted.
        if back {
            self.changes.iter().rev().for_each(|c| set(c, document));
        } else {
            self.changes.iter().for_each(|c| set(c, document));
        }
    }
}

/// A command at work: everything goes through it, so that it can be undone.
#[derive(Debug)]
pub struct Edit<'a> {
    document: &'a mut Document,
    changes: Vec<Change>,
}

impl<'a> Edit<'a> {
    /// Begins a command.
    pub fn new(document: &'a mut Document) -> Self {
        Self {
            document,
            changes: Vec::new(),
        }
    }

    /// The document as it is now.
    #[must_use]
    pub fn document(&self) -> &Document {
        self.document
    }

    /// Adds an entity with the first free id, where the original's list has it. `None`: all ids are taken.
    pub fn add(
        &mut self,
        kind: EntityType,
        mut element: RawElement,
        prefabs: &MapPrefabs,
    ) -> Option<Handle> {
        if kind == EntityType::LinkedSubmarine {
            element.remove_attr("ID");
        } else {
            element.set_attr("ID", self.document.free_id()?.to_string());
        }
        let look = self.document.look(kind, &element, prefabs);
        let place = self.document.place_for(look);
        let copy = element.clone();
        let handle = self.document.insert(place, kind, copy, look, None);
        self.changes.push(Change {
            handle,
            kind,
            look,
            before: None,
            after: Some((place, element)),
        });
        Some(handle)
    }

    /// Deletes an entity, and only this one.
    pub fn delete(&mut self, handle: Handle) -> Option<Entity> {
        let (place, entity) = self.document.take(handle)?;
        self.changes.push(Change {
            handle,
            kind: entity.kind,
            look: entity.look(),
            before: Some((place, entity.element.clone())),
            after: None,
        });
        Some(entity)
    }

    /// Changes the element of an entity; what `change` returns, or `None` when there is no such entity.
    pub fn change<R>(
        &mut self,
        handle: Handle,
        change: impl FnOnce(&mut RawElement) -> R,
    ) -> Option<R> {
        let place = self.document.place(handle)?;
        let entity = self.document.entity_mut(handle)?;
        let before = entity.element.clone();
        let result = change(&mut entity.element);
        if entity.element != before {
            let (kind, look, after) = (entity.kind, entity.look(), entity.element.clone());
            self.changes.push(Change {
                handle,
                kind,
                look,
                before: Some((place, before)),
                after: Some((place, after)),
            });
        }
        Some(result)
    }

    /// Moves an entity by whole units.
    pub fn shift(&mut self, handle: Handle, by: [i32; 2]) {
        let Some(kind) = self.document.get(handle).map(|e| e.kind) else {
            return;
        };
        self.change(handle, |element| shift(element, kind, by));
    }

    /// Ends the command.
    #[must_use]
    pub fn finish(self, label: Label) -> Step {
        Step {
            label,
            changes: self.changes,
        }
    }
}

/// The commands that can be undone, and those that were.
#[derive(Debug, Clone)]
pub struct History {
    steps: Vec<Step>,
    /// How many of them count now.
    done: usize,
    most: usize,
}

impl History {
    /// Remembers this many commands (`subeditorundobuffer`, 1 to 10 240).
    #[must_use]
    pub fn new(most: usize) -> Self {
        Self {
            steps: Vec::new(),
            done: 0,
            most: most.clamp(1, 10_240),
        }
    }

    /// Stores a command that has been done; those that were undone are forgotten.
    pub fn store(&mut self, step: Step) {
        self.steps.truncate(self.done);
        self.steps.push(step);
        if self.steps.len() > self.most {
            self.steps.remove(0);
        }
        self.done = self.steps.len();
    }

    /// Undoes the last command.
    pub fn undo(&mut self, document: &mut Document) -> Option<&Step> {
        let step = self.steps.get(self.done.checked_sub(1)?)?;
        step.apply(document, true);
        self.done -= 1;
        Some(step)
    }

    /// Does the last command again that was undone.
    pub fn redo(&mut self, document: &mut Document) -> Option<&Step> {
        let step = self.steps.get(self.done)?;
        step.apply(document, false);
        self.done += 1;
        Some(step)
    }

    /// All commands, the oldest first, and how many of them count.
    #[must_use]
    pub fn steps(&self) -> (&[Step], usize) {
        (&self.steps, self.done)
    }

    /// Forgets everything: another submarine was opened.
    pub fn clear(&mut self) {
        self.steps.clear();
        self.done = 0;
    }
}

#[cfg(test)]
mod tests;
