// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Input events as the GUI receives them, independent of the windowing
//! library.

/// A mouse button.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MouseButton {
    /// Primary button.
    Left,
    /// Secondary button.
    Right,
    /// Wheel button.
    Middle,
    /// Any other button, by number.
    Other(u16),
}

/// A key, by its logical meaning.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Key {
    /// Escape.
    Escape,
    /// Enter / Return.
    Enter,
    /// Tab.
    Tab,
    /// Backspace.
    Backspace,
    /// Delete.
    Delete,
    /// Arrow keys.
    Left,
    /// Arrow keys.
    Right,
    /// Arrow keys.
    Up,
    /// Arrow keys.
    Down,
    /// Home.
    Home,
    /// End.
    End,
    /// A key producing a character (lower case where it has one).
    Character(String),
    /// Anything else, by the windowing library's name.
    Other(String),
}

/// Modifier keys held.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Modifiers {
    /// Control (Command is not mapped).
    pub ctrl: bool,
    /// Shift.
    pub shift: bool,
    /// Alt (AltGr included).
    pub alt: bool,
}

/// One input event, in the order the window received it.
#[derive(Debug, Clone, PartialEq)]
pub enum InputEvent {
    /// The pointer moved to this position in window pixels.
    PointerMoved([f32; 2]),
    /// The pointer left the window.
    PointerLeft,
    /// A mouse button changed state.
    Button {
        /// Which button.
        button: MouseButton,
        /// Pressed (true) or released.
        pressed: bool,
    },
    /// Wheel movement in lines (positive = away from the user).
    Wheel(f32),
    /// A key changed state.
    Key {
        /// Which key.
        key: Key,
        /// Pressed (true) or released.
        pressed: bool,
        /// Auto-repeat of a held key.
        repeat: bool,
        /// The key's name in the original's key table
        /// (`docs/specs/key-bindings.md` §8), if it has one.
        code: Option<String>,
    },
    /// Text typed (after keyboard layout and IME).
    Text(String),
    /// The window's drawable size changed.
    Resized(u32, u32),
    /// The window gained (true) or lost focus.
    Focused(bool),
    /// The held modifier keys changed.
    Modifiers(Modifiers),
    /// A file was dropped on the window.
    FileDropped(std::path::PathBuf),
    /// Testing: end the current input batch; the following events belong to
    /// the next GUI update.
    Barrier,
}
