// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Gives freed memory back to the system (`docs/adr/0024-build-optimizations.md`).
//!
//! mimalloc keeps freed memory for a second, and what a thread that sleeps
//! now has allocated stays with that thread. Loading content and pictures
//! frees gigabytes that way, on every worker, and then the game kept them.

use std::ffi::{c_int, c_long};

/// `mi_option_purge_delay` of mimalloc 3.
const PURGE_DELAY: c_int = 15;

// From the mimalloc that is the global allocator of this program; its crate
// offers no safe way to them.
#[allow(unsafe_code)]
unsafe extern "C" {
    fn mi_option_set(option: c_int, value: c_long);
    #[cfg(test)]
    fn mi_option_get(option: c_int) -> c_long;
    fn mi_collect(force: bool);
}

/// Freed memory goes back at once instead of after a second. Called before
/// anything is loaded.
#[allow(unsafe_code)]
pub fn return_at_once() {
    // SAFETY: sets one number in mimalloc's table of options, which is
    // atomic; the index lies inside the table (it has 47 entries).
    unsafe { mi_option_set(PURGE_DELAY, 0) };
}

/// Hands back what this thread and the worker pool have freed, when the
/// content has been loaded.
pub fn hand_back() {
    collect();
    workers_hand_back();
}

/// Hands back what the worker pool has freed, when the pictures and sounds
/// of a round have been read. The workers do it when they get to it; nobody
/// waits.
pub fn workers_hand_back() {
    rayon::spawn_broadcast(|_| collect());
}

#[allow(unsafe_code)]
fn collect() {
    // SAFETY: only frees unused pages of the calling thread's own heap.
    unsafe { mi_collect(true) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[allow(unsafe_code)]
    fn the_option_is_the_purge_delay() {
        // SAFETY: reads one number of the table of options.
        let read = || unsafe { mi_option_get(PURGE_DELAY) };
        // Its default in this version; another one would mean another table.
        assert!([0, 1000].contains(&read()), "{}", read());
        return_at_once();
        assert_eq!(read(), 0);
        hand_back();
    }
}
