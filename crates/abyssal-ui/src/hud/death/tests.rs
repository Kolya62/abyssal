// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

use super::*;

#[test]
fn parts_appear_one_after_another() {
    assert_eq!(faded_in(0.0, 2.0, 1.0), 0.0);
    assert_eq!(faded_in(2.25, 2.0, 1.0), 0.25);
    assert_eq!(faded_in(60.0, 2.0, 1.0), 1.0);
    assert_eq!(faded_in(2.5, 0.0, BACKGROUND_FADE), 0.5);
}

#[test]
fn a_number_can_be_red() {
    let (plain, ranges) = crate::text::parse_rich(&red("-7"));
    assert_eq!(plain, "-7");
    assert_eq!(ranges.len(), 1);
}
