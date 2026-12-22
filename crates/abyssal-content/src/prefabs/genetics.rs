// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Prefab data of genes (`GeneticMaterial`).
//! Rules: `docs/specs/genetics.md` §2, §6.

use abyssal_xml::Element;

use super::attrs::{bool_or, f32_or, str_or};

/// A `GeneticMaterial` component.
#[derive(Debug, Clone, PartialEq)]
pub struct GeneDef {
    /// Component index.
    pub component: usize,
    /// `nameidentifier`: text key of the species' name.
    pub species_name: String,
    /// `effect`: identifier or type of the affliction.
    pub effect: String,
    /// `taintedeffect`: identifier or type of the drawback.
    pub drawback: String,
    /// `tainted`.
    pub tainted: bool,
    /// `settaintedondeath`.
    pub taints_on_death: bool,
    /// `canbeuntainted`.
    pub can_be_cleaned: bool,
    /// Random quality bonus of refining and combining.
    pub random_bonus: [f32; 2],
    /// Refining bonus when the worse gene is worthless and when it is good.
    pub refine_bonus: [f32; 2],
    /// The tooltip's number at no and at full condition.
    pub tooltip_value: [f32; 2],
}

impl GeneDef {
    /// Reads the component.
    pub fn parse(el: &Element, component: usize) -> Self {
        Self {
            component,
            species_name: str_or(el, "nameidentifier").trim().to_owned(),
            effect: str_or(el, "effect").trim().to_owned(),
            drawback: el
                .attr("taintedeffect")
                .map_or("geneticmaterialdebuff", str::trim)
                .to_owned(),
            tainted: bool_or(el, "tainted", false),
            taints_on_death: bool_or(el, "settaintedondeath", false),
            can_be_cleaned: bool_or(el, "canbeuntainted", false),
            random_bonus: [
                f32_or(el, "conditionincreaseoncombinemin", 0.0),
                f32_or(el, "conditionincreaseoncombinemax", 0.0),
            ],
            refine_bonus: [
                f32_or(el, "conditionincreaseonlowqualitycombine", 3.0),
                f32_or(el, "conditionincreaseonhighqualitycombine", 25.0),
            ],
            tooltip_value: [
                f32_or(el, "tooltipvaluemin", 0.0),
                f32_or(el, "tooltipvaluemax", 0.0),
            ],
        }
    }
}
