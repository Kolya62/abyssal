// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Decorative sprites and property conditionals.
//! Rules: `docs/specs/map-entity-prefabs.md` §4.7, `docs/specs/item-sprites.md`
//! §2 (animation speeds, blink, active and animation conditionals).

use abyssal_xml::Element;

use super::attrs::{bool_or, color_or, f32_or, i32_or, str_or, vec2_or};
use super::sprite::{SpriteDef, TextureContext, parse_sprite};
use crate::status_effects::{Comparison, parse_conditional};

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
    /// `rotationspeed` in degrees per second (positive = clockwise on
    /// screen).
    pub rotation_speed: f32,
    /// Scale, clamped 0–10.
    pub scale: f32,
    /// Random scale range (replaces `scale` if non-zero).
    pub random_scale: [f32; 2],
    /// Scale animation.
    pub scale_anim: AnimKind,
    /// `scaleanimspeed`: the scale animates only when > 0.
    pub scale_anim_speed: f32,
    /// `scaleanimamount`: relative amplitude per axis.
    pub scale_anim_amount: [f32; 2],
    /// `blinkfrequency`: blinks per second when > 0.
    pub blink_frequency: f32,
    /// Extra flips.
    pub flip: [bool; 2],
    /// Colour multiplied with the entity colour.
    pub color: [u8; 4],
    /// Random group (0 = none).
    pub random_group: i32,
    /// Conditions that must all hold for the sprite to be active (the
    /// simple form used for resting pictures).
    pub conditions: Vec<Condition>,
    /// `<Conditional>` / `<IsActiveConditional>` comparisons, all combined
    /// with And (`item-sprites.md` §2.2): the sprite is drawn only when all
    /// hold.
    pub active_conditionals: Vec<Comparison>,
    /// `<AnimationConditional>` comparisons (And): the animation states
    /// advance only when all hold.
    pub animation_conditionals: Vec<Comparison>,
}

/// Comparisons of the children named like `names` (case ignored). The
/// `comparison` attribute does nothing on decorative sprites (always And,
/// `item-sprites.md` §2.1); empty values are skipped as the parser reports.
fn child_comparisons(el: &Element, names: &[&str]) -> Vec<Comparison> {
    let mut errors = Vec::new();
    let out: Vec<Comparison> = el
        .children
        .iter()
        .filter(|c| names.iter().any(|n| c.is(n)))
        .flat_map(|c| parse_conditional(c, &mut errors))
        .filter(|c| c.name != "comparison")
        .collect();
    for e in errors {
        tracing::warn!("decorative sprite: {e}");
    }
    out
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
        rotation_speed: f32_or(el, "rotationspeed", 0.0),
        scale: f32_or(el, "scale", 1.0).clamp(0.0, 10.0),
        random_scale: vec2_or(el, "randomscale", [0.0; 2]),
        scale_anim: AnimKind::parse(str_or(el, "scaleanim")),
        scale_anim_speed: f32_or(el, "scaleanimspeed", 0.0),
        scale_anim_amount: vec2_or(el, "scaleanimamount", [0.0; 2]),
        blink_frequency: f32_or(el, "blinkfrequency", 0.0),
        flip: [
            bool_or(el, "fliphorizontally", false),
            bool_or(el, "flipvertically", false),
        ],
        color: color_or(el, "color", [255; 4]),
        random_group: i32_or(el, "randomgroupid", 0),
        conditions,
        active_conditionals: child_comparisons(el, &["conditional", "isactiveconditional"]),
        animation_conditionals: child_comparisons(el, &["animationconditional"]),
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

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(xml: &str) -> DecorativeSprite {
        let doc = abyssal_xml::Document::parse(xml).unwrap();
        let none = |_: &str| -> Option<std::path::PathBuf> { None };
        let ctx = TextureContext {
            folder: "Content/Items",
            resolve: &none,
        };
        parse_decorative(&doc.root, ctx)
    }

    #[test]
    fn speeds_blink_and_conditional_children() {
        let d = parse(
            r#"<DecorativeSprite texture="vent.png" rotationspeed="360" scaleanim="Sine"
                 scaleanimspeed="20" scaleanimamount="0.01,0.02" blinkfrequency="2"
                 scale="25">
                 <IsActiveConditional Condition="gt 0.0"/>
                 <conditional targetitemcomponent="Pump" Voltage="gt 0.3" comparison="And"/>
                 <AnimationConditional targetitemcomponent="Vent" SmoothedTotalOxygenFlow="gt 10"/>
                 <Other foo="bar"/>
               </DecorativeSprite>"#,
        );
        assert_eq!(d.rotation_speed, 360.0);
        assert_eq!(d.scale_anim, AnimKind::Sine);
        assert_eq!(d.scale_anim_speed, 20.0);
        assert_eq!(d.scale_anim_amount, [0.01, 0.02]);
        assert_eq!(d.blink_frequency, 2.0);
        assert_eq!(d.scale, 10.0, "scale is clamped to 10");
        let names: Vec<&str> = d
            .active_conditionals
            .iter()
            .map(|c| c.name.as_str())
            .collect();
        assert_eq!(names, ["condition", "voltage"], "`comparison` does nothing");
        assert_eq!(d.active_conditionals[1].target_item_component, "Pump");
        assert_eq!(d.animation_conditionals.len(), 1);
        assert_eq!(d.animation_conditionals[0].name, "smoothedtotaloxygenflow");
        assert_eq!(d.animation_conditionals[0].number, Some(10.0));
        // No texture attribute: an empty random-group entry.
        let empty = parse(r#"<DecorativeSprite randomgroupid="1"/>"#);
        assert!(empty.sprite.is_none());
        assert_eq!(empty.random_group, 1);
        assert_eq!(empty.rotation_speed, 0.0);
    }
}
