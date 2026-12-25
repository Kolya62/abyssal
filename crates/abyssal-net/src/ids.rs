// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Comparing the 16-bit running numbers of messages, events and inputs, which wrap around.
//!
//! Rules: `docs/specs/net-replication.md` ("Event ids and acks").

/// Whether `new` was given out after `old`: it is ahead by less than half of the number range.
#[must_use]
pub fn is_newer(new: u16, old: u16) -> bool {
    let ahead = new.wrapping_sub(old);
    ahead != 0 && ahead <= u16::MAX / 2
}

/// Whether a number acknowledged by the other side can be believed: it is newer than the `previous`
/// one and not newer than the `latest` that exists. A side that has just rejoined starts again from
/// 0 and may jump to any number.
#[must_use]
pub fn is_valid_ack(current: u16, previous: u16, latest: u16) -> bool {
    !is_newer(current, latest)
        && (is_newer(current, previous) || (previous == 0 && current > u16::MAX / 2))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_wrap_around() {
        assert!(is_newer(2, 1));
        assert!(!is_newer(1, 2));
        assert!(!is_newer(7, 7));
        assert!(is_newer(3, u16::MAX - 2));
        assert!(!is_newer(u16::MAX - 2, 3));
    }

    #[test]
    fn an_ack_must_move_forward_but_not_past_the_latest() {
        assert!(is_valid_ack(5, 4, 9));
        assert!(!is_valid_ack(4, 4, 9));
        assert!(!is_valid_ack(10, 4, 9));
        assert!(is_valid_ack(40_000, 0, 40_001));
    }
}
