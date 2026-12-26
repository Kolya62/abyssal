// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Structure prefabs (the parts needed to draw them and their body data).
//! Rules: `docs/specs/map-entity-prefabs.md` §3, `docs/specs/physics.md`
//! §3.3, §3.4, §3.11.

use abyssal_xml::Element;

use super::attrs::{bool_or, color_or, f32_or, str_or, vec2_or};
use super::decorative::{DecorativeSprite, parse_decorative};
use super::sprite::{SpriteDef, TextureContext, parse_sprite};

/// Direction of a staircase (`stairdirection`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StairDirection {
    /// Not stairs.
    #[default]
    None,
    /// Rising to the left.
    Left,
    /// Rising to the right.
    Right,
}

impl StairDirection {
    /// Parses the enum name case-insensitively; anything else is `None`.
    pub fn parse(value: &str) -> Self {
        let v = value.trim();
        if v.eq_ignore_ascii_case("left") {
            Self::Left
        } else if v.eq_ignore_ascii_case("right") {
            Self::Right
        } else {
            Self::None
        }
    }
}

/// A structure prefab.
#[derive(Debug, Clone, PartialEq)]
pub struct StructurePrefab {
    /// The package it is from.
    pub package: String,
    /// Identifier (original spelling).
    pub identifier: String,
    /// The `name` attribute (or the element name as a last resort).
    pub name: String,
    /// Lowercased aliases (the name is not one, §1.6).
    pub aliases: Vec<String>,
    /// Tags.
    pub tags: Vec<String>,
    /// `subcategory`.
    pub subcategory: String,
    /// What the submarine editor wants to know.
    pub editing: super::editing::EditingDef,
    /// Main sprite.
    pub sprite: Option<SpriteDef>,
    /// Background sprite (revealed through holes, drop shadows).
    pub background: Option<SpriteDef>,
    /// Decorative sprites.
    pub decoratives: Vec<DecorativeSprite>,
    /// Default size (§3.3).
    pub size: [f32; 2],
    /// Default scale.
    pub scale: f32,
    /// Default texture scale.
    pub texture_scale: [f32; 2],
    /// Default sprite colour of new instances.
    pub sprite_color: [u8; 4],
    /// Has a physics body (a wall unless a platform).
    pub body: bool,
    /// A platform.
    pub platform: bool,
    /// Body size (0 = rect size).
    pub body_size: [f32; 2],
    /// `bodyoffset`: body centre relative to the rect centre (display units).
    pub body_offset: [f32; 2],
    /// `bodyrotation` in degrees (clockwise on screen, like `Rotation`).
    pub body_rotation: f32,
    /// `stairdirection`.
    pub stair_direction: StairDirection,
    /// `stairangle` in degrees (default 45).
    pub stair_angle: f32,
    /// Casts shadows (default for instances).
    pub cast_shadow: bool,
    /// May be resized per axis.
    pub resize: [bool; 2],
    /// `ishorizontal`, if given.
    pub is_horizontal: Option<bool>,
    /// `health`: default max health of new instances (default 100, never
    /// below `minhealth`; `wall-damage.md` §3.4).
    pub health: f32,
    /// `minhealth`: section damage is capped at max health − this
    /// (default 0).
    pub min_health: f32,
    /// `indestructible`: the fallback when an instance does not save the
    /// flag (default false, `wall-damage.md` §2).
    pub indestructible: bool,
    /// `indestructibleinoutposts` (default true, `wall-damage.md` §2).
    pub indestructible_in_outposts: bool,
    /// `damagesound`: the sound of hits instead of the attack's own (empty:
    /// none; `wall-damage.md` §4.2).
    pub damage_sound: String,
    /// `damageparticle` (default `shrapnel`, `wall-damage.md` §12).
    pub damage_particle: String,
    /// `noaitarget`: walls of this prefab get no AI target (`ai-core.md`
    /// §4.1).
    pub no_ai_target: bool,
    /// `<Upgrade gameversion=…>` children, for legacy subs.
    pub upgrades: Vec<Element>,
    /// `<light>` children: glow sprites tiled over the structure
    /// (`world-rendering.md` §4.1).
    pub lights: Vec<super::LightDef>,
}

impl StructurePrefab {
    /// A damageable wall: a body that is not a platform.
    pub fn is_wall(&self) -> bool {
        self.body && !self.platform
    }

    /// Stairs: `stairdirection` is `Left` or `Right`.
    pub fn is_stairs(&self) -> bool {
        self.stair_direction != StairDirection::None
    }
}

/// Parses a structure prefab element (identifier already decided).
pub fn parse_structure(
    el: &Element,
    identifier: String,
    ctx: TextureContext<'_>,
    errors: &mut Vec<String>,
) -> StructurePrefab {
    let mut sprite = None;
    let mut background = None;
    let mut decoratives = Vec::new();
    let mut upgrades = Vec::new();
    let mut lights = Vec::new();
    for child in &el.children {
        if child.is("sprite") {
            // The last <Sprite> wins.
            match parse_sprite(child, ctx, false) {
                Ok(s) => sprite = Some(s),
                Err(e) => errors.push(format!("{identifier}: {e}")),
            }
        } else if child.is("backgroundsprite") {
            match parse_sprite(child, ctx, false) {
                Ok(mut s) => {
                    if child.attr("sourcerect").is_none()
                        && let Some(main) = &sprite
                    {
                        s.source = main.source;
                    }
                    background = Some(s);
                }
                Err(e) => errors.push(format!("{identifier}: {e}")),
            }
        } else if child.is("decorativesprite") {
            decoratives.push(parse_decorative(child, ctx));
        } else if child.is("upgrade") {
            upgrades.push(child.clone());
        } else if child.is("light") {
            let mut light = super::item::parse_light(child, 0, ctx);
            // Structures read these with their own default.
            light.flicker_speed = f32_or(child, "flickerspeed", 0.0);
            light.color = color_or(child, "lightcolor", [255; 4]);
            lights.push(light);
        }
    }
    let size = if el.attr("size").is_some() {
        vec2_or(el, "size", [0.0; 2])
    } else if el.attr("width").is_none() && el.attr("height").is_none() {
        sprite.as_ref().map_or([0.0; 2], SpriteDef::source_size)
    } else {
        [f32_or(el, "width", 0.0), f32_or(el, "height", 0.0)]
    };
    let body = bool_or(el, "body", false);
    let mut tags: Vec<String> = str_or(el, "tags")
        .split(',')
        .map(|t| t.trim().to_owned())
        .collect();
    if body {
        tags.push("wall".to_owned());
    }
    let ts = vec2_or(el, "texturescale", [1.0, 1.0]);
    let min_health = f32_or(el, "minhealth", 0.0);
    StructurePrefab {
        package: String::new(),
        name: el
            .attr("name")
            .map_or_else(|| el.name.clone(), str::to_owned),
        aliases: abyssal_xml::values::string_list(str_or(el, "aliases"))
            .filter(|a| !a.is_empty())
            .map(str::to_ascii_lowercase)
            .collect(),
        tags,
        identifier,
        sprite,
        background,
        decoratives,
        size,
        scale: f32_or(el, "scale", 1.0),
        texture_scale: [ts[0].clamp(0.01, 10.0), ts[1].clamp(0.01, 10.0)],
        sprite_color: color_or(el, "spritecolor", [255; 4]),
        body,
        platform: bool_or(el, "platform", false),
        body_size: [f32_or(el, "bodywidth", 0.0), f32_or(el, "bodyheight", 0.0)],
        body_offset: vec2_or(el, "bodyoffset", [0.0; 2]),
        body_rotation: f32_or(el, "bodyrotation", 0.0),
        stair_direction: el
            .attr("stairdirection")
            .map_or(StairDirection::None, StairDirection::parse),
        stair_angle: f32_or(el, "stairangle", 45.0),
        subcategory: crate::level_subs::subcategory(el.attr("category"), el.attr("subcategory"))
            .to_owned(),
        editing: super::editing::EditingDef::parse(el),
        cast_shadow: bool_or(el, "castshadow", false),
        resize: [
            bool_or(el, "resizehorizontal", false),
            bool_or(el, "resizevertical", false),
        ],
        is_horizontal: el
            .attr("ishorizontal")
            .and_then(|v| abyssal_xml::values::parse_bool(v).ok()),
        health: f32_or(el, "health", 100.0).max(min_health),
        min_health,
        indestructible: bool_or(el, "indestructible", false),
        indestructible_in_outposts: bool_or(el, "indestructibleinoutposts", true),
        damage_sound: str_or(el, "damagesound").trim().to_owned(),
        damage_particle: el
            .attr("damageparticle")
            .unwrap_or("shrapnel")
            .trim()
            .to_owned(),
        no_ai_target: bool_or(el, "noaitarget", false),
        upgrades,
        lights,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn body_attributes() {
        let doc = abyssal_xml::Document::parse(
            r#"<TailFin identifier="fin" body="true" bodywidth="250" bodyheight="60"
                 bodyrotation="-32" BodyOffset="0,-30" platform="false" width="10" height="10"/>"#,
        )
        .unwrap();
        let none = |_: &str| -> Option<std::path::PathBuf> { None };
        let ctx = TextureContext {
            folder: "",
            resolve: &none,
        };
        let mut errors = Vec::new();
        let p = parse_structure(&doc.root, "fin".into(), ctx, &mut errors);
        assert!(p.body && p.is_wall() && !p.is_stairs());
        assert_eq!(p.body_size, [250.0, 60.0]);
        assert_eq!(p.body_offset, [0.0, -30.0]);
        assert_eq!(p.body_rotation, -32.0);
        let doc = abyssal_xml::Document::parse(
            r#"<stairsleft identifier="s" width="256" height="320" stairangle="40" stairdirection="Left"/>"#,
        )
        .unwrap();
        let p = parse_structure(&doc.root, "s".into(), ctx, &mut errors);
        assert!(!p.body && p.is_stairs());
        assert_eq!(p.stair_direction, StairDirection::Left);
        assert_eq!(p.stair_angle, 40.0);
        assert_eq!(StairDirection::parse("RIGHT"), StairDirection::Right);
        assert_eq!(StairDirection::parse("None"), StairDirection::None);
        let doc =
            abyssal_xml::Document::parse(r#"<wall identifier="w" width="1" height="1"/>"#).unwrap();
        let p = parse_structure(&doc.root, "w".into(), ctx, &mut errors);
        assert_eq!(
            (p.body_offset, p.body_rotation, p.stair_angle),
            ([0.0; 2], 0.0, 45.0)
        );
        assert_eq!((p.health, p.min_health), (100.0, 0.0));
        assert!(!p.indestructible && p.indestructible_in_outposts);
        let doc = abyssal_xml::Document::parse(
            r#"<ice identifier="i" body="true" health="125" minhealth="200" indestructible="true" indestructibleinoutposts="false"/>"#,
        )
        .unwrap();
        let p = parse_structure(&doc.root, "i".into(), ctx, &mut errors);
        assert_eq!(
            (p.health, p.min_health),
            (200.0, 200.0),
            "raised to minhealth"
        );
        assert!(p.indestructible && !p.indestructible_in_outposts);
        assert!(errors.is_empty());
    }
}
