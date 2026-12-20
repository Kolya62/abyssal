// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Named colour tables. Values: `docs/specs/ui-style.md` §5 (generated from
//! its tables; XNA names are public CSS/X11 values plus three XNA extras).

/// Built-in UI colour slots and their fallback values (§5.1).
pub(crate) const GUI_COLORS: [(&str, [u8; 4]); 39] = [
    ("Green", [154, 213, 163, 255]),
    ("ItemQualityColorPoor", [128, 128, 128, 255]),
    ("Orange", [243, 162, 50, 255]),
    ("ItemQualityColorNormal", [255, 255, 255, 255]),
    ("Red", [245, 105, 105, 255]),
    ("ItemQualityColorGood", [144, 238, 144, 255]),
    ("Blue", [126, 211, 224, 255]),
    ("ItemQualityColorExcellent", [173, 216, 230, 255]),
    ("Yellow", [255, 255, 0, 255]),
    ("ItemQualityColorMasterwork", [147, 112, 219, 255]),
    ("ModdedServerColor", [154, 185, 160, 255]),
    ("ColorReputationVeryLow", [192, 60, 60, 255]),
    ("DlcServerColor", [126, 242, 255, 255]),
    ("ColorReputationLow", [203, 145, 23, 255]),
    ("ColorInventoryEmpty", [245, 105, 105, 255]),
    ("ColorReputationNeutral", [228, 217, 167, 255]),
    ("ColorInventoryHalf", [243, 162, 50, 255]),
    ("ColorReputationHigh", [51, 152, 64, 255]),
    ("ColorInventoryFull", [96, 222, 146, 255]),
    ("ColorReputationVeryHigh", [71, 160, 164, 255]),
    ("ColorInventoryBackground", [56, 56, 56, 255]),
    ("InteractionLabelColor", [255, 255, 255, 255]),
    ("ColorInventoryEmptyOverlay", [125, 125, 125, 255]),
    ("InteractionLabelHoverColor", [0, 255, 255, 255]),
    ("TextColorNormal", [228, 217, 167, 255]),
    ("EquipmentSlotIconColor", [99, 70, 64, 255]),
    ("TextColorBright", [255, 255, 255, 255]),
    ("BuffColorLow", [66, 170, 73, 255]),
    ("TextColorDark", [0, 0, 0, 230]),
    ("BuffColorMedium", [110, 168, 118, 255]),
    ("TextColorDim", [153, 153, 153, 153]),
    ("BuffColorHigh", [154, 213, 163, 255]),
    ("HealthBarColorLow", [255, 0, 0, 255]),
    ("DebuffColorLow", [243, 162, 50, 255]),
    ("HealthBarColorMedium", [255, 165, 0, 255]),
    ("DebuffColorMedium", [155, 55, 55, 255]),
    ("HealthBarColorHigh", [78, 114, 88, 255]),
    ("DebuffColorHigh", [228, 27, 27, 255]),
    ("HealthBarColorPoisoned", [100, 150, 0, 255]),
];
