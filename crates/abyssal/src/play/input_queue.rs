// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The client's end of the window event channel. The screens take turns
//! reading it, and each one draws the cursor itself, so the queue remembers
//! where the pointer is: a screen that opens under a resting mouse would
//! otherwise show no cursor (or one in the corner) until the mouse moves.
//!
//! Rules: docs/specs/gui-layout.md §6 (the cursor is at the latest mouse
//! position on every screen).

use std::cell::Cell;

use abyssal_ui::InputEvent;
use crossbeam_channel::{Receiver, TryRecvError};

/// The window events and the last pointer position.
#[derive(Debug)]
pub struct InputQueue {
    rx: Receiver<InputEvent>,
    pointer: Cell<Option<[f32; 2]>>,
}

impl InputQueue {
    /// Wraps the channel.
    pub fn new(rx: Receiver<InputEvent>) -> Self {
        Self {
            rx,
            pointer: Cell::new(None),
        }
    }

    /// The next event, if any.
    pub fn try_recv(&self) -> Result<InputEvent, TryRecvError> {
        let ev = self.rx.try_recv()?;
        match &ev {
            InputEvent::PointerMoved(p) => self.pointer.set(Some(*p)),
            InputEvent::PointerLeft => self.pointer.set(None),
            _ => {}
        }
        Ok(ev)
    }

    /// The pointer's position as an event for a new screen; `None` while
    /// it is outside the window or was never seen.
    pub fn pointer(&self) -> Option<InputEvent> {
        self.pointer.get().map(InputEvent::PointerMoved)
    }

    /// Where a screen without components draws the cursor at first: where the mouse rests.
    pub fn pointer_at(&self) -> [f32; 2] {
        self.pointer.get().unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pointer_is_remembered_for_the_next_screen() {
        let (tx, rx) = crossbeam_channel::unbounded();
        let q = InputQueue::new(rx);
        assert_eq!(q.pointer(), None);
        tx.send(InputEvent::PointerMoved([3.0, 4.0])).expect("send");
        tx.send(InputEvent::Barrier).expect("send");
        while q.try_recv().is_ok() {}
        assert_eq!(q.pointer(), Some(InputEvent::PointerMoved([3.0, 4.0])));
        tx.send(InputEvent::PointerLeft).expect("send");
        while q.try_recv().is_ok() {}
        assert_eq!(q.pointer(), None);
    }
}
