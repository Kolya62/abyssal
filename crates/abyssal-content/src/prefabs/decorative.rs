// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Decorative sprites and property conditionals.
//! Rules: `docs/specs/map-entity-prefabs.md` §4.7.

use abyssal_xml::Element;

use super::attrs::{bool_or, color_or, f32_or, i32_or, str_or, vec2_or};
use super::sprite::{SpriteDef, TextureContext, parse_sprite};

/// Animation kinds of decorative sprites.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AnimKind {
    /// Not animated.
    #[default]
    None,
    /// Sine wave.
    Sine,
    /// Perlin noise.
    Noise,
    /// Circle (offsets only).
    Circle,
}

impl AnimKind {
    fn parse(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "sine" => Self::Sine,
            "noise" => Self::Noise,
            "circle" => Self::Circle,
            _ => Self::None,
        }
    }
}

/// One property comparison of a conditional (`<IsActiveConditional
/// IsOn="true"/>`). The value keeps the comparison operator if any.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Condition {
    /// Property name (lowercase).
    pub property: String,
    /// Value as written (may start with an operator such as `gt`).
    pub value: String,
}

/// Parses the attributes of a conditional element into comparisons.
pub fn parse_conditions(el: &Element) -> Vec<Condition> {
    el.attributes
        .iter()
        .filter(|(n, _)| {
            !matches!(
                n.to_ascii_lowercase().as_str(),
                "comparison" | "targetitemcomponent" | "targetself" | "targetcontaineditem"
            )
        })
        .map(|(n, v)| Condition {
            property: n.to_ascii_lowercase(),
            value: v.clone(),
        })
        .collect()
}

/// A decorative sprite (or an empty random-group entry without a texture).
#[derive(Debug, Clone, PartialEq)]
pub struct DecorativeSprite {
    /// The sprite; `None` for an entry without a texture.
    pub sprite: Option<SpriteDef>,
    /// Offset from the entity position (Y up), × entity scale.
    pub offset: [f32; 2],
    /// ± random part of the offset per axis.
    pub random_offset: [f32; 2],
    /// Offset animation.
    pub offset_anim: AnimKind,
    /// Offset animation speed.
    pub offset_anim_speed: f32,
    /// Rotation in degrees.
    pub rotation: f32,
    /// Random rotation range in degrees.
    pub random_rotation: [f32; 2],
    /// Rotation animation.
    pub rotation_anim: AnimKind,
    /// Scale, clamped 0–10.
    pub scale: f32,
    /// Random scale range (replaces `scale` if non-zero).
    pub random_scale: [f32; 2],
    /// Scale animation.
    pub scale_anim: AnimKind,
    /// Extra flips.
    pub flip: [bool; 2],
    /// Colour multiplied with the entity colour.
    pub color: [u8; 4],
    /// Random group (0 = none).
    pub random_group: i32,
    /// Conditions that must all hold for the sprite to be active.
    pub conditions: Vec<Condition>,
}

/// Parses a `<DecorativeSprite>`. A missing texture gives an empty entry.
pub fn parse_decorative(el: &Element, ctx: TextureContext<'_>) -> DecorativeSprite {
    let sprite = if str_or(el, "texture").trim().is_empty() {
        None
    } else {
        parse_sprite(el, ctx, true).ok()
    };
    let conditions = el
        .children
        .iter()
        .filter(|c| c.is("isactiveconditional") || c.is("conditional"))
        .flat_map(parse_conditions)
        .collect();
    DecorativeSprite {
        sprite,
        offset: vec2_or(el, "offset", [0.0; 2]),
        random_offset: vec2_or(el, "randomoffset", [0.0; 2]),
        offset_anim: AnimKind::parse(str_or(el, "offsetanim")),
        offset_anim_speed: f32_or(el, "offsetanimspeed", 0.0),
        rotation: f32_or(el, "rotation", 0.0),
        random_rotation: vec2_or(el, "randomrotation", [0.0; 2]),
        rotation_anim: AnimKind::parse(str_or(el, "rotationanim")),
        scale: f32_or(el, "scale", 1.0).clamp(0.0, 10.0),
        random_scale: vec2_or(el, "randomscale", [0.0; 2]),
        scale_anim: AnimKind::parse(str_or(el, "scaleanim")),
        flip: [
            bool_or(el, "fliphorizontally", false),
            bool_or(el, "flipvertically", false),
        ],
        color: color_or(el, "color", [255; 4]),
        random_group: i32_or(el, "randomgroupid", 0),
        conditions,
    }
}

/// Indices of the decorative sprites that take part for an entity id:
/// group 0 sprites always, one sprite per random group chosen by
/// `id mod group size` (empty entries count) (§4.7).
pub fn candidates(sprites: &[DecorativeSprite], entity_id: u16) -> Vec<usize> {
    let mut groups: Vec<(i32, Vec<usize>)> = Vec::new();
    let mut out = Vec::new();
    for (i, d) in sprites.iter().enumerate() {
        if d.random_group > 0 {
            match groups.iter_mut().find(|(g, _)| *g == d.random_group) {
                Some((_, members)) => members.push(i),
                None => groups.push((d.random_group, vec![i])),
            }
        } else {
            out.push(i);
        }
    }
    for (_, members) in groups {
        out.push(members[usize::from(entity_id) % members.len()]);
    }
    out.sort_unstable();
    out
}
