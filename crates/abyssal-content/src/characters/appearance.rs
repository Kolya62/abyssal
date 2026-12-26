// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What characters look like: the sprite children of each limb, sprite
//! deformations, head presets and head attachments.
//!
//! Rules: `docs/specs/character-rendering.md` §4.1 (sprite selection and
//! texture paths), §5.6 (wearable sprite attributes), §6.1 and §6.3
//! (deformable sprites and deformations), §13 (heads). This module only
//! reads data; drawing happens in the client.

use abyssal_core::random::{GameRng, weighted_index};
use abyssal_xml::{Element, color, values};

use super::ragdoll::{LimbParams, LimbType, RagdollParams};
use super::read::XmlEnum;
use crate::prefabs::decorative::parse_decorative;
use crate::prefabs::{DecorativeSprite, TextureContext};
use crate::status_effects::{Comparison, LogicOp, conditional::parse_conditional};

fn f32_attr(el: &Element, name: &str, default: f32) -> f32 {
    el.attr(name)
        .and_then(|v| values::parse_f32(v.trim()).ok())
        .unwrap_or(default)
}

fn bool_attr(el: &Element, name: &str, default: bool) -> bool {
    el.attr(name)
        .and_then(|v| values::parse_bool(v).ok())
        .unwrap_or(default)
}

fn vec2_attr(el: &Element, name: &str) -> Option<[f32; 2]> {
    el.attr(name)
        .map(|v| values::parse_vec2(v).unwrap_or([0.0; 2]))
}

fn vec4_attr(el: &Element, name: &str) -> Option<[f32; 4]> {
    el.attr(name).map(|v| {
        let parts: Vec<f32> = v
            .split(',')
            .map(|c| values::parse_f32(c.trim()).unwrap_or(0.0))
            .collect();
        match parts.as_slice() {
            [x, y, z] => [*x, *y, *z, 0.0],
            [x, y, z, w, ..] => [*x, *y, *z, *w],
            _ => [0.0; 4],
        }
    })
}

fn color_attr(el: &Element, name: &str, default: [u8; 4]) -> [u8; 4] {
    el.attr(name)
        .map(color::parse_color_or_white)
        .unwrap_or(default)
}

/// A limb type attribute (ignoring case; `None` and unknown names give `None`).
pub(crate) fn limb_type_attr(el: &Element, name: &str) -> Option<LimbType> {
    el.attr(name)
        .and_then(LimbType::parse)
        .filter(|t| *t != LimbType::None)
}

/// A sprite element of a limb (§4.1): the map entity sprite attributes
/// plus the character sprite params.
#[derive(Debug, Clone, PartialEq)]
pub struct LimbSprite {
    /// The texture path that applies (content path, before the humanoid
    /// `[VAR]` and tag rules); empty when nothing gives one.
    pub texture: String,
    /// Source rectangle in texels after `sourcerectscale` (each component
    /// truncated); a zero size means the whole texture.
    pub source: [f32; 4],
    /// Pivot relative to the source rectangle.
    pub origin: [f32; 2],
    /// `size` relative to the source rectangle.
    pub size: [f32; 2],
    /// Depth clamped to [0.001, 0.999].
    pub depth: f32,
    /// `color`.
    pub color: [u8; 4],
    /// `deadcolor`.
    pub dead_color: [u8; 4],
    /// `deadcolortime`, seconds.
    pub dead_color_time: f32,
    /// `ignoretint`.
    pub ignore_tint: bool,
}

impl LimbSprite {
    fn read(el: &Element, texture: String, source_rect_scale: f32) -> Self {
        let mut source = vec4_attr(el, "sourcerect").unwrap_or([0.0; 4]);
        if (source_rect_scale - 1.0).abs() > f32::EPSILON {
            for c in &mut source {
                *c = (*c * source_rect_scale).trunc();
            }
        }
        Self {
            texture,
            source,
            origin: vec2_attr(el, "origin").unwrap_or([0.5, 0.5]),
            size: vec2_attr(el, "size").unwrap_or([1.0, 1.0]),
            depth: f32_attr(el, "depth", 0.001).clamp(0.001, 0.999),
            color: color_attr(el, "color", [255; 4]),
            dead_color: color_attr(el, "deadcolor", [255; 4]),
            dead_color_time: f32_attr(el, "deadcolortime", 0.0),
            ignore_tint: bool_attr(el, "ignoretint", false),
        }
    }

    /// Source size in texels.
    pub fn source_size(&self) -> [f32; 2] {
        [self.source[2], self.source[3]]
    }
}

/// How a deformation's grid is combined (§6.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DeformBlend {
    /// Added (× sprite size).
    #[default]
    Add,
    /// Multiplied (no size factor).
    Multiply,
    /// Replaces (× sprite size).
    Override,
}

/// Type-specific parameters of a deformation (§6.3).
#[derive(Debug, Clone, PartialEq)]
pub enum DeformKind {
    /// Pushes points outward.
    Inflate {
        /// `frequency`.
        frequency: f32,
        /// `scale`.
        scale: f32,
    },
    /// A grid written row by row.
    Custom {
        /// `frequency`.
        frequency: f32,
        /// `amplitude`.
        amplitude: f32,
        /// `row0`, `row1`, … as written (rows of `x,y` vectors).
        rows: Vec<Vec<[f32; 2]>>,
    },
    /// Noise from the shared noise map.
    Noise {
        /// `frequency`.
        frequency: f32,
        /// `amplitude`.
        amplitude: f32,
        /// `changespeed`.
        change_speed: f32,
    },
    /// Bends with the limb's joints.
    JointBend,
    /// Reacts to triggerers (stays zero on limbs, §6.8;
    /// `level-objects.md` §6.3).
    Positional {
        /// `falloff`: how much less the far points move (0–1).
        falloff: f32,
        /// `maxdeformation` (1 = the sprite's size).
        max: f32,
        /// `reactionspeed`.
        reaction: f32,
        /// `recoverspeed`.
        recover: f32,
    },
}

/// One `<spritedeformation>`.
#[derive(Debug, Clone, PartialEq)]
pub struct DeformParams {
    /// Type name as written (lowercase); instances are shared by
    /// (type name, `sync`).
    pub type_name: String,
    /// Type parameters.
    pub kind: DeformKind,
    /// Grid resolution, each axis clamped to 2..15.
    pub resolution: [usize; 2],
    /// `strength`.
    pub strength: f32,
    /// `blendmode`.
    pub blend: DeformBlend,
    /// `maxrotation`, degrees.
    pub max_rotation: f32,
    /// `sync` (≥ 0 shares one instance per ragdoll).
    pub sync: i32,
    /// `usemovementsine`.
    pub use_movement_sine: bool,
    /// `sineoffset` (× π).
    pub sine_offset: f32,
    /// `stopwhenhostisdead`.
    pub stop_when_host_is_dead: bool,
    /// `onlyinwater`.
    pub only_in_water: bool,
}

impl DeformParams {
    /// Reads a deformation; `None` (with an error) for unknown types.
    pub(crate) fn read(el: &Element, errors: &mut Vec<String>) -> Option<Self> {
        let type_name = el
            .attr("type")
            .or_else(|| el.attr("typename"))
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        let kind = match type_name.as_str() {
            "inflate" => DeformKind::Inflate {
                frequency: f32_attr(el, "frequency", 0.0),
                scale: f32_attr(el, "scale", 1.0),
            },
            "custom" => {
                let mut rows = Vec::new();
                while let Some(row) = el.attr(&format!("row{}", rows.len())) {
                    rows.push(
                        row.split_whitespace()
                            .map(|v| values::parse_vec2(v).unwrap_or([0.0; 2]))
                            .collect(),
                    );
                }
                DeformKind::Custom {
                    frequency: f32_attr(el, "frequency", 0.0),
                    amplitude: f32_attr(el, "amplitude", 1.0),
                    rows,
                }
            }
            "noise" => DeformKind::Noise {
                frequency: f32_attr(el, "frequency", 0.0),
                amplitude: f32_attr(el, "amplitude", 1.0),
                change_speed: f32_attr(el, "changespeed", 0.0),
            },
            "bendjoint" | "jointbend" => DeformKind::JointBend,
            "reacttotriggerers" => DeformKind::Positional {
                falloff: f32_attr(el, "falloff", 0.0),
                max: f32_attr(el, "maxdeformation", 1.0),
                reaction: f32_attr(el, "reactionspeed", 10.0),
                recover: f32_attr(el, "recoverspeed", 0.05),
            },
            other => {
                errors.push(format!("unknown sprite deformation type \"{other}\""));
                return None;
            }
        };
        let res = vec2_attr(el, "resolution").unwrap_or([2.0, 2.0]);
        if res[0] < 2.0 || res[1] < 2.0 {
            errors.push(format!(
                "sprite deformation resolution {res:?} is below 2; 2 is used"
            ));
        }
        let axis = |v: f32| (v as i32).clamp(2, 15) as usize;
        let blend = match el
            .attr("blendmode")
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase()
            .as_str()
        {
            "multiply" => DeformBlend::Multiply,
            "override" => DeformBlend::Override,
            _ => DeformBlend::Add,
        };
        Some(Self {
            type_name,
            kind,
            resolution: [axis(res[0]), axis(res[1])],
            strength: f32_attr(el, "strength", 1.0),
            blend,
            max_rotation: f32_attr(el, "maxrotation", 90.0),
            sync: f32_attr(el, "sync", -1.0) as i32,
            use_movement_sine: bool_attr(el, "usemovementsine", false),
            sine_offset: f32_attr(el, "sineoffset", 0.0),
            stop_when_host_is_dead: bool_attr(el, "stopwhenhostisdead", false),
            only_in_water: bool_attr(el, "onlyinwater", false),
        })
    }
}

/// A `<deformablesprite>` (§6.1).
#[derive(Debug, Clone, PartialEq)]
pub struct DeformableSprite {
    /// The sprite.
    pub sprite: LimbSprite,
    /// Mesh cells in x and y.
    pub subdivisions: [usize; 2],
    /// Deformations in document order (unknown types skipped).
    pub deformations: Vec<DeformParams>,
}

/// A `<conditionalsprite>` (§4.1).
#[derive(Debug, Clone, PartialEq)]
pub struct ConditionalSprite {
    /// `exclusive`.
    pub exclusive: bool,
    /// The plain sprite child.
    pub sprite: Option<LimbSprite>,
    /// The deformable sprite child.
    pub deformable: Option<DeformableSprite>,
    /// `<conditional>` children: when it shows.
    pub conditionals: Vec<Comparison>,
    /// How they combine (`comparison`).
    pub logic: LogicOp,
    /// `target="character"`: they are checked on the character instead of
    /// the limb.
    pub on_character: bool,
}

/// A `<decorativesprite>` of a limb (§5.8).
#[derive(Debug, Clone, PartialEq)]
pub struct LimbDecoration {
    /// Texture, source rectangle, origin and colours.
    pub look: LimbSprite,
    /// Animation and conditions; its own texture is not resolved.
    pub motion: DecorativeSprite,
}

/// The light texture used when an element names none.
const DEFAULT_LIGHT_TEXTURE: &str = "Content/Lights/pointlight_bright.png";

/// A `<lightsource>` of a limb (§7).
#[derive(Debug, Clone, PartialEq)]
pub struct LimbLight {
    /// Range in world units.
    pub range: f32,
    /// Colour; a random limb colour replaces its RGB.
    pub color: [u8; 4],
    /// `castshadows`.
    pub cast_shadows: bool,
    /// Flicker amount and speed.
    pub flicker: [f32; 2],
    /// Pulse frequency (Hz) and amount.
    pub pulse: [f32; 2],
    /// Blink frequency (Hz).
    pub blink: f32,
    /// Offset of the glow sprite's pivot in texels, turned by `rotation`.
    pub offset: [f32; 2],
    /// Fixed extra rotation (radians).
    pub rotation: f32,
    /// The glow sprite.
    pub sprite: Option<LimbSprite>,
    /// The glow sprite bent like the limb; its mesh cells in x and y.
    pub deformable: Option<(LimbSprite, [usize; 2])>,
    /// The glow sprites' own alpha instead of the colour's.
    pub sprite_alpha: Option<f32>,
    /// Light texture (content path) and origin instead of the default.
    pub texture: Option<(String, [f32; 2])>,
    /// Lit only while these hold, combined by `logic`.
    pub conditionals: Vec<Comparison>,
    /// How the conditionals combine (`comparison`).
    pub logic: LogicOp,
    /// The conditionals look at the character (`target="character"`)
    /// instead of the limb.
    pub on_character: bool,
}

impl LimbLight {
    fn read(el: &Element, errors: &mut Vec<String>) -> Self {
        let path = |c: &Element| c.attr("texture").unwrap_or("").trim().to_owned();
        let mut out = Self {
            range: f32_attr(el, "range", 100.0).clamp(0.0, 4096.0),
            color: color_attr(el, "color", [255; 4]),
            cast_shadows: bool_attr(el, "castshadows", true),
            flicker: [
                f32_attr(el, "flicker", 0.0).clamp(0.0, 1.0),
                f32_attr(el, "flickerspeed", 1.0),
            ],
            pulse: [
                f32_attr(el, "pulsefrequency", 0.0).clamp(0.0, 60.0),
                f32_attr(el, "pulseamount", 0.0).clamp(0.0, 1.0),
            ],
            blink: f32_attr(el, "blinkfrequency", 0.0).clamp(0.0, 60.0),
            offset: vec2_attr(el, "offset").unwrap_or([0.0; 2]),
            rotation: f32_attr(el, "rotation", 0.0).to_radians(),
            sprite: None,
            deformable: None,
            sprite_alpha: None,
            texture: None,
            conditionals: Vec::new(),
            logic: LogicOp::parse(el.attr("comparison").unwrap_or(""), LogicOp::And),
            on_character: el
                .attr("target")
                .is_some_and(|t| t.trim().eq_ignore_ascii_case("character")),
        };
        for c in &el.children {
            let alpha = Some(f32_attr(c, "alpha", -1.0)).filter(|a| *a >= 0.0);
            match c.name.to_ascii_lowercase().as_str() {
                "sprite" | "lightsprite" => {
                    out.sprite = Some(LimbSprite::read(c, path(c), 1.0));
                    out.sprite_alpha = alpha.or(out.sprite_alpha);
                }
                "deformablesprite" => {
                    let cells = vec2_attr(c, "subdivisions")
                        .or_else(|| vec2_attr(c, "resolution"))
                        .unwrap_or([1.0; 2])
                        .map(|n| (n as usize).max(1));
                    out.deformable = Some((LimbSprite::read(c, path(c), 1.0), cells));
                    out.sprite_alpha = alpha.or(out.sprite_alpha);
                }
                "lighttexture" => {
                    let texture = Some(path(c)).filter(|p| !p.is_empty());
                    out.texture = Some((
                        texture.unwrap_or_else(|| DEFAULT_LIGHT_TEXTURE.to_owned()),
                        vec2_attr(c, "origin").unwrap_or([0.5; 2]),
                    ));
                }
                "conditional" => out.conditionals.extend(parse_conditional(c, errors)),
                _ => {}
            }
        }
        out
    }
}

/// The light textures the limbs of `ragdoll` name (content paths).
pub fn light_textures(ragdoll: &RagdollParams) -> impl Iterator<Item = String> + '_ {
    ragdoll
        .limbs
        .iter()
        .flat_map(|l| l.element.children.iter())
        .filter(|c| c.is("lightsource"))
        .filter_map(|c| LimbLight::read(c, &mut Vec::new()).texture)
        .map(|(path, _)| path)
}

/// Everything about a limb's looks (§4.1, §5).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LimbAppearance {
    /// `<sprite>` (the last one when there are several, §4.1).
    pub sprite: Option<LimbSprite>,
    /// Colour params of the first `<sprite>` when a second replaced it.
    pub first_sprite: Option<LimbSprite>,
    /// `<deformablesprite>`.
    pub deformable: Option<DeformableSprite>,
    /// `<damagedsprite>`.
    pub damaged: Option<LimbSprite>,
    /// `<conditionalsprite>` elements in document order.
    pub conditionals: Vec<ConditionalSprite>,
    /// `<decorativesprite>` elements in document order (§5.8).
    pub decorations: Vec<LimbDecoration>,
    /// `<randomcolor colors>` choices.
    pub random_colors: Vec<[u8; 4]>,
    /// `<tintmask texture>`.
    pub tint_mask: Option<String>,
    /// `<huskmask texture>`.
    pub husk_mask: Option<String>,
    /// `<lightsource>` elements in document order (§7).
    pub lights: Vec<LimbLight>,
    /// `mirrorhorizontally`.
    pub mirror_horizontally: bool,
    /// `mirrorvertically`.
    pub mirror_vertically: bool,
    /// `inheritlimbdepth`.
    pub inherit_limb_depth: Option<LimbType>,
    /// `inherithiding`.
    pub inherit_hiding: Option<LimbType>,
}

impl LimbAppearance {
    /// The sprite params (§4.1): the deformable sprite's if the limb has
    /// one, else the (first) `<sprite>`'s. `None` = the limb is not drawn.
    pub fn params(&self) -> Option<&LimbSprite> {
        self.deformable
            .as_ref()
            .map(|d| &d.sprite)
            .or(self.first_sprite.as_ref())
            .or(self.sprite.as_ref())
    }

    /// The active sprite with no conditional sprite active: the deformable
    /// sprite's sprite, else `<sprite>`.
    pub fn default_sprite(&self) -> Option<&LimbSprite> {
        self.deformable
            .as_ref()
            .map(|d| &d.sprite)
            .or(self.sprite.as_ref())
    }

    /// Reads a limb's children. `fallback_texture` is the texture path that
    /// applies when an element has none (§4.1: variant root texture, else
    /// the ragdoll texture).
    pub fn read(
        limb: &LimbParams,
        ragdoll: &RagdollParams,
        fallback_texture: &str,
        errors: &mut Vec<String>,
    ) -> Self {
        let el = &limb.element;
        let scale = ragdoll.source_rect_scale;
        let own = |e: &Element| {
            e.attr("texture")
                .map(str::trim)
                .filter(|t| !t.is_empty())
                .map(str::to_owned)
        };
        // One path for <sprite> and <deformablesprite>: the first resolved
        // one (§4.1).
        let shared = el
            .children
            .iter()
            .filter(|c| c.is("sprite") || c.is("deformablesprite"))
            .find_map(own)
            .unwrap_or_else(|| fallback_texture.to_owned());
        let mut out = Self {
            mirror_horizontally: bool_attr(el, "mirrorhorizontally", false),
            mirror_vertically: bool_attr(el, "mirrorvertically", false),
            inherit_limb_depth: limb_type_attr(el, "inheritlimbdepth"),
            inherit_hiding: limb_type_attr(el, "inherithiding"),
            ..Self::default()
        };
        let deformable = |c: &Element, texture: String, errors: &mut Vec<String>| {
            let sub = vec2_attr(c, "subdivisions")
                .or_else(|| vec2_attr(c, "resolution"))
                .unwrap_or([1.0, 1.0]);
            if sub[0] <= 0.0 || sub[1] <= 0.0 {
                errors.push(format!(
                    "limb {}: deformable sprite subdivisions {sub:?} must be positive \
                     (the original fails to create the character)",
                    limb.id
                ));
                return None;
            }
            Some(DeformableSprite {
                sprite: LimbSprite::read(c, texture, scale),
                subdivisions: [sub[0] as usize, sub[1] as usize],
                deformations: c
                    .children
                    .iter()
                    .filter(|d| d.is("spritedeformation"))
                    .filter_map(|d| DeformParams::read(d, errors))
                    .collect(),
            })
        };
        for c in &el.children {
            match c.name.to_ascii_lowercase().as_str() {
                "sprite" => {
                    let s = LimbSprite::read(c, shared.clone(), scale);
                    if let Some(prev) = out.sprite.replace(s) {
                        out.first_sprite.get_or_insert(prev);
                    }
                }
                "deformablesprite" => out.deformable = deformable(c, shared.clone(), errors),
                "damagedsprite" => {
                    let texture = own(c).unwrap_or_else(|| fallback_texture.to_owned());
                    out.damaged = Some(LimbSprite::read(c, texture, scale));
                }
                "conditionalsprite" => {
                    let child_texture = |s: &Element| {
                        own(s).or_else(|| {
                            (!ragdoll.texture.trim().is_empty())
                                .then(|| ragdoll.texture.trim().to_owned())
                        })
                    };
                    let mut cond = ConditionalSprite {
                        exclusive: bool_attr(c, "exclusive", false),
                        sprite: None,
                        deformable: None,
                        conditionals: Vec::new(),
                        logic: LogicOp::parse(c.attr("comparison").unwrap_or(""), LogicOp::And),
                        on_character: c
                            .attr("target")
                            .is_some_and(|t| t.trim().eq_ignore_ascii_case("character")),
                    };
                    for s in &c.children {
                        if s.is("conditional") {
                            cond.conditionals.extend(parse_conditional(s, errors));
                            continue;
                        }
                        let Some(texture) = child_texture(s) else {
                            if s.is("sprite") || s.is("deformablesprite") {
                                errors.push(format!(
                                    "limb {}: conditional sprite without a texture",
                                    limb.id
                                ));
                            }
                            continue;
                        };
                        if s.is("sprite") {
                            cond.sprite = Some(LimbSprite::read(s, texture, scale));
                        } else if s.is("deformablesprite") {
                            cond.deformable = deformable(s, texture, errors);
                        }
                    }
                    out.conditionals.push(cond);
                }
                "decorativesprite" => {
                    let texture = own(c).unwrap_or_else(|| fallback_texture.to_owned());
                    let unresolved = TextureContext {
                        folder: "",
                        resolve: &|_: &str| None,
                    };
                    out.decorations.push(LimbDecoration {
                        look: LimbSprite::read(c, texture, scale),
                        motion: parse_decorative(c, unresolved),
                    });
                }
                "randomcolor" => {
                    out.random_colors = c
                        .attr("colors")
                        .unwrap_or("")
                        .split(';')
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(color::parse_color_or_white)
                        .collect();
                }
                "tintmask" => out.tint_mask = own(c),
                "huskmask" => out.husk_mask = own(c),
                "lightsource" => out.lights.push(LimbLight::read(c, errors)),
                _ => {}
            }
        }
        out
    }
}

/// The looks of every limb of a ragdoll, by limb index, plus the
/// character-level drawing flags.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RagdollAppearance {
    /// Per limb (same order as [`RagdollParams::limbs`]).
    pub limbs: Vec<LimbAppearance>,
    /// Character `drawlast`.
    pub draw_last: bool,
    /// Problems found while reading.
    pub errors: Vec<String>,
}

impl RagdollAppearance {
    /// Reads all limbs. `character` is the merged character element,
    /// `variant_texture` the variant file's root `texture` if any.
    pub fn read(
        character: &Element,
        ragdoll: &RagdollParams,
        variant_texture: Option<&str>,
    ) -> Self {
        let mut errors = Vec::new();
        let fallback = variant_texture
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .unwrap_or(ragdoll.texture.trim());
        let limbs = ragdoll
            .limbs
            .iter()
            .map(|l| LimbAppearance::read(l, ragdoll, fallback, &mut errors))
            .collect();
        Self {
            limbs,
            draw_last: bool_attr(character, "drawlast", false),
            errors,
        }
    }
}

// ---- heads (§13) ----

/// A head preset (`<Head>`).
#[derive(Debug, Clone, PartialEq)]
pub struct HeadPreset {
    /// Tags, lowercase (legacy `id`, `gender`, `race` turned into tags).
    pub tags: Vec<String>,
    /// `sheetindex`: column, row.
    pub sheet_index: [f32; 2],
}

/// Kinds of head attachments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AttachmentKind {
    /// Hair.
    Hair,
    /// Beard.
    Beard,
    /// Moustache.
    Moustache,
    /// Face attachment.
    FaceAttachment,
    /// Husk overlay.
    Husk,
    /// Herpes overlay.
    Herpes,
    /// Anything else (lowercase name).
    Other(String),
}

impl AttachmentKind {
    fn parse(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "hair" => Self::Hair,
            "beard" => Self::Beard,
            "moustache" => Self::Moustache,
            "faceattachment" => Self::FaceAttachment,
            "husk" => Self::Husk,
            "herpes" => Self::Herpes,
            other => Self::Other(other.to_owned()),
        }
    }
}

/// A wearable sprite (§5.6) as head attachments use it.
#[derive(Debug, Clone, PartialEq)]
pub struct WearableSprite {
    /// `texture`.
    pub texture: String,
    /// `sourcerect`.
    pub source: [f32; 4],
    /// `sheetindex`.
    pub sheet_index: Option<[f32; 2]>,
    /// `origin` (relative).
    pub origin: [f32; 2],
    /// `depth`.
    pub depth: f32,
    /// `scale`.
    pub scale: f32,
    /// `rotation`, degrees.
    pub rotation: f32,
    /// `color`.
    pub color: [u8; 4],
    /// `inheritsourcerect`.
    pub inherit_source_rect: bool,
    /// `inheritorigin`.
    pub inherit_origin: bool,
    /// `inheritlimbdepth`.
    pub inherit_limb_depth: bool,
    /// `inheritscale` (also read from `inherittexturescale`).
    pub inherit_scale: bool,
    /// `ignoretexturescale`.
    pub ignore_texture_scale: bool,
    /// `ignorelimbscale`.
    pub ignore_limb_scale: bool,
    /// `ignoreragdollscale`.
    pub ignore_ragdoll_scale: bool,
    /// `relativedepth`.
    pub relative_depth: f32,
    /// `hidelimb`.
    pub hide_limb: bool,
    /// `hidewearablesoftype`, lowercase.
    pub hide_wearables_of_type: Vec<String>,
}

impl WearableSprite {
    /// Reads a `<sprite>` of a non-item wearable (inherit defaults true).
    pub fn read(el: &Element) -> Self {
        Self::read_with(el, false)
    }

    /// Reads a `<sprite>` of a wearable; `item` selects the item defaults
    /// (§5.6: source rect, origin and scale are not inherited unless the
    /// attribute says so; `inheritlimbdepth` stays true).
    pub fn read_with(el: &Element, item: bool) -> Self {
        let inherit = !item;
        let inherit_scale = el
            .attr("inheritscale")
            .or_else(|| el.attr("inherittexturescale"))
            .and_then(|v| values::parse_bool(v).ok())
            .unwrap_or(inherit);
        Self {
            texture: el.attr("texture").unwrap_or("").trim().to_owned(),
            source: vec4_attr(el, "sourcerect").unwrap_or([0.0; 4]),
            sheet_index: vec2_attr(el, "sheetindex"),
            origin: vec2_attr(el, "origin").unwrap_or([0.5, 0.5]),
            depth: f32_attr(el, "depth", 0.001).clamp(0.001, 0.999),
            scale: f32_attr(el, "scale", 1.0),
            rotation: f32_attr(el, "rotation", 0.0),
            color: color_attr(el, "color", [255; 4]),
            inherit_source_rect: bool_attr(el, "inheritsourcerect", inherit),
            inherit_origin: bool_attr(el, "inheritorigin", inherit),
            inherit_limb_depth: bool_attr(el, "inheritlimbdepth", true),
            inherit_scale,
            ignore_texture_scale: bool_attr(el, "ignoretexturescale", false),
            ignore_limb_scale: bool_attr(el, "ignorelimbscale", false),
            ignore_ragdoll_scale: bool_attr(el, "ignoreragdollscale", false),
            relative_depth: f32_attr(el, "relativedepth", 0.0),
            hide_limb: bool_attr(el, "hidelimb", false),
            hide_wearables_of_type: el
                .attr("hidewearablesoftype")
                .map(|v| {
                    values::identifier_list(v)
                        .map(str::to_ascii_lowercase)
                        .collect()
                })
                .unwrap_or_default(),
        }
    }
}

/// A `<Wearable>` of `<HeadAttachments>`.
#[derive(Debug, Clone, PartialEq)]
pub struct HeadAttachment {
    /// `type`.
    pub kind: AttachmentKind,
    /// `tags`, lowercase (empty = matches every head).
    pub tags: Vec<String>,
    /// `commonness`.
    pub commonness: f32,
    /// `replacewhenwearinghat` (index into the hair list), if written.
    pub replace_when_wearing_hat: Option<i32>,
    /// The `<sprite>` children.
    pub sprites: Vec<WearableSprite>,
}

/// A `(#rrggbb, weight)` colour choice.
pub type WeightedColor = ([u8; 4], f32);

/// Head data of a humanoid with character info (§13).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct HeadLooks {
    /// `<Heads>` presets.
    pub presets: Vec<HeadPreset>,
    /// `<Vars>`: variable name (uppercase) and its tag list (lowercase).
    pub vars: Vec<(String, Vec<String>)>,
    /// `<HeadAttachments>` in document order.
    pub attachments: Vec<HeadAttachment>,
    /// `haircolors`.
    pub hair_colors: Vec<WeightedColor>,
    /// `facialhaircolors`.
    pub facial_hair_colors: Vec<WeightedColor>,
    /// `skincolors`.
    pub skin_colors: Vec<WeightedColor>,
}

fn tag_list(value: &str) -> Vec<String> {
    values::identifier_list(value)
        .map(str::to_ascii_lowercase)
        .collect()
}

/// Parses `(#rrggbb, w); (#rrggbb, w)`; an empty or missing list gives the
/// default with weight 1.
fn weighted_colors(value: Option<&str>, default: [u8; 4]) -> Vec<WeightedColor> {
    let list: Vec<WeightedColor> = value
        .unwrap_or("")
        .split(';')
        .filter_map(|item| {
            let item = item.trim().trim_start_matches('(').trim_end_matches(')');
            let (c, w) = item.rsplit_once(',')?;
            let weight = values::parse_f32(w.trim()).ok()?;
            Some((color::parse_color_or_white(c.trim()), weight))
        })
        .collect();
    if list.is_empty() {
        vec![(default, 1.0)]
    } else {
        list
    }
}

/// WhiteSmoke.
const WHITE_SMOKE: [u8; 4] = [245, 245, 245, 255];
/// Default skin colour (§13.3).
pub const DEFAULT_SKIN: [u8; 4] = [255, 215, 200, 255];

/// The tags of a head attachment, also in the old format (§13.1).
fn attachment_tags(wearable: &Element) -> Vec<String> {
    let mut tags = wearable.attr("tags").map(tag_list).unwrap_or_default();
    let gender = wearable.attr("gender").map(str::trim).unwrap_or_default();
    if !gender.is_empty() {
        tags.push(gender.to_ascii_lowercase());
    }
    let head = { wearable.attr("headspriteid") }.and_then(|v| values::parse_i32(v).ok());
    if let Some(head) = head.filter(|h| *h > 0) {
        tags.push(format!("head{head}"));
    }
    tags
}

impl HeadLooks {
    /// Reads the head data of a character element; `None` without presets.
    pub fn read(character: &Element) -> Option<Self> {
        let heads = character.child("heads")?;
        let presets: Vec<HeadPreset> = heads
            .children_named("head")
            .map(|h| {
                let mut tags = h.attr("tags").map(tag_list).unwrap_or_default();
                if let Some(id) = h.attr("id") {
                    tags.push(format!("head{}", id.trim()).to_ascii_lowercase());
                }
                for legacy in ["gender", "race"] {
                    if let Some(v) = h.attr(legacy).filter(|v| !v.trim().is_empty()) {
                        tags.push(v.trim().to_ascii_lowercase());
                    }
                }
                HeadPreset {
                    tags,
                    sheet_index: vec2_attr(h, "sheetindex").unwrap_or([0.0; 2]),
                }
            })
            .collect();
        if presets.is_empty() {
            return None;
        }
        let vars = character
            .child("vars")
            .map(|v| {
                v.children_named("var")
                    .map(|var| {
                        (
                            var.attr("var").unwrap_or("").trim().to_ascii_uppercase(),
                            var.attr("tags").map(tag_list).unwrap_or_default(),
                        )
                    })
                    .collect()
            })
            // Matches original behaviour: characters in the old format do not
            // name the variable.
            .unwrap_or_else(|| {
                let tags = ["female", "male"].map(str::to_owned).to_vec();
                vec![("GENDER".to_owned(), tags)]
            });
        let attachments = character
            .child("headattachments")
            .map(|a| {
                a.children_named("wearable")
                    .map(|w| HeadAttachment {
                        kind: AttachmentKind::parse(w.attr("type").unwrap_or("")),
                        tags: attachment_tags(w),
                        commonness: f32_attr(w, "commonness", 1.0),
                        replace_when_wearing_hat: w
                            .attr("replacewhenwearinghat")
                            .and_then(|v| values::parse_i32(v).ok()),
                        sprites: w
                            .children_named("sprite")
                            .map(WearableSprite::read)
                            .collect(),
                    })
                    .collect()
            })
            .unwrap_or_default();
        Some(Self {
            presets,
            vars,
            attachments,
            hair_colors: weighted_colors(character.attr("haircolors"), WHITE_SMOKE),
            facial_hair_colors: weighted_colors(character.attr("facialhaircolors"), WHITE_SMOKE),
            skin_colors: weighted_colors(character.attr("skincolors"), DEFAULT_SKIN),
        })
    }

    /// The attachment list of a kind for a head (§13.3): an empty entry
    /// first (`None`), then the attachments whose tags are a subset of the
    /// head's tags, with their weights.
    pub fn attachment_list(
        &self,
        kind: &AttachmentKind,
        head: &HeadPreset,
    ) -> Vec<(Option<usize>, f32)> {
        let empty = if *kind == AttachmentKind::Hair {
            0.1
        } else {
            1.0
        };
        std::iter::once((None, empty))
            .chain(
                self.attachments
                    .iter()
                    .enumerate()
                    .filter(|(_, a)| a.kind == *kind)
                    .filter(|(_, a)| a.tags.iter().all(|t| head.tags.contains(t)))
                    .map(|(i, a)| (Some(i), a.commonness)),
            )
            .collect()
    }

    /// Replaces each `[KEY]` (case-insensitive) in a texture path by the
    /// preset tag that belongs to that variable's list (§13.1).
    pub fn replace_vars(&self, path: &str, head: &HeadPreset) -> String {
        let mut out = path.to_owned();
        for (var, tags) in &self.vars {
            let tag = { head.tags.iter() }.find(|t| tags.contains(t));
            let tag = tag.map_or("", String::as_str);
            let key = format!("[{var}]");
            let mut from = 0;
            // Goes on behind what it has put in, which may look like the variable.
            while let Some(at) = { out.get(from..) }.and_then(|o| o.to_ascii_uppercase().find(&key))
            {
                let pos = from + at;
                out.replace_range(pos..pos + key.len(), tag);
                from = pos + tag.len();
            }
        }
        out
    }

    /// Rolls a new character's head (§13.3), in the original's draw order
    /// on one stream.
    pub fn roll(&self, rng: &mut impl GameRng) -> HeadChoice {
        let preset = rng.next_below(self.presets.len() as i32).max(0) as usize;
        let head = &self.presets[preset.min(self.presets.len() - 1)];
        let mut pick = |kind: AttachmentKind| {
            let list = self.attachment_list(&kind, head);
            let weights: Vec<f32> = list.iter().map(|(_, w)| *w).collect();
            weighted_index(rng, &weights)
                .and_then(|i| list.get(i))
                .and_then(|(a, _)| *a)
        };
        let hair = pick(AttachmentKind::Hair);
        let beard = pick(AttachmentKind::Beard);
        let moustache = pick(AttachmentKind::Moustache);
        let face = pick(AttachmentKind::FaceAttachment);
        let mut color = |list: &[WeightedColor]| {
            let weights: Vec<f32> = list.iter().map(|(_, w)| *w).collect();
            weighted_index(rng, &weights)
                .and_then(|i| list.get(i))
                .map_or([255; 4], |(c, _)| *c)
        };
        let hair_color = color(&self.hair_colors);
        let facial_hair_color = color(&self.facial_hair_colors);
        let skin_color = color(&self.skin_colors);
        HeadChoice {
            preset,
            hair,
            beard,
            moustache,
            face_attachment: face,
            hair_color,
            facial_hair_color,
            skin_color,
        }
    }
}

/// A character's head (indices into [`HeadLooks`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HeadChoice {
    /// Index into [`HeadLooks::presets`].
    pub preset: usize,
    /// Hair attachment ([`HeadLooks::attachments`] index).
    pub hair: Option<usize>,
    /// Beard.
    pub beard: Option<usize>,
    /// Moustache.
    pub moustache: Option<usize>,
    /// Face attachment.
    pub face_attachment: Option<usize>,
    /// Hair colour.
    pub hair_color: [u8; 4],
    /// Facial hair colour.
    pub facial_hair_color: [u8; 4],
    /// Skin colour.
    pub skin_color: [u8; 4],
}

#[cfg(test)]
mod tests {
    use super::*;
    use abyssal_core::random::MtRandom;
    use abyssal_xml::Document;

    const CHARACTER: &str = r##"<Character skincolors="(#102030, 1); (#405060, 3)">
      <Heads>
        <Head tags="head1,male" sheetindex="0,0"/>
        <Head id="2" gender="female" sheetindex="1,0"/>
      </Heads>
      <Vars><Var var="GENDER" tags="female,male"/></Vars>
      <HeadAttachments>
        <Wearable type="Hair" tags="male"><sprite texture="hair.png" sheetindex="2,0"/></Wearable>
        <Wearable type="Hair" tags="female"><sprite texture="fhair.png" sheetindex="1,0"/></Wearable>
        <Wearable type="FaceAttachment" commonness="0.5"><sprite texture="f.png"/></Wearable>
        <Wearable type="Husk"><sprite texture="husk.png" hidewearablesoftype="Beard"/></Wearable>
      </HeadAttachments>
    </Character>"##;

    const RAGDOLL: &str = r#"<Ragdoll texture="body_[GENDER].png" sourcerectscale="0.5">
      <limb id="0" type="Torso" mirrorhorizontally="true" inheritlimbdepth="Head">
        <sprite sourcerect="10,20,31,40" origin="0.25,0.5" depth="1"/>
        <tintmask texture="mask.png"/>
        <damagedsprite texture="dmg.png" sourcerect="0,0,8,8"/>
      </limb>
      <limb id="1" type="Head">
        <deformablesprite texture="head.png" sourcerect="0,0,64,64" subdivisions="3,2">
          <spritedeformation type="inflate" resolution="5,5" frequency="2" scale="0.2"/>
          <spritedeformation type="custom" resolution="1,20" row0="0,0 1,1" row1="0.5,0.5 1,0"/>
          <spritedeformation type="bezier"/>
        </deformablesprite>
        <randomcolor colors="255,0,0,255;0,255,0,255"/>
      </limb>
    </Ragdoll>"#;

    #[test]
    fn limb_lights() {
        const XML: &str = r#"<Ragdoll texture="a.png">
          <limb id="0" type="Torso">
            <sprite sourcerect="0,0,8,8"/>
            <lightsource range="150" color="255,0,0,100" castshadows="false" flicker="0.5"
                flickerspeed="2" rotation="180" offset="3,4" target="Character" comparison="Or">
              <lightsprite texture="glow.png" sourcerect="1,2,3,4" alpha="0.6"/>
              <lighttexture texture="cone.png" origin="0,0.5"/>
              <conditional HealthPercentage="gt 30"/>
            </lightsource>
            <lightsource color="255,255,255,0" range="0">
              <deformablesprite texture="b.png" subdivisions="4,2"/>
              <lighttexture/>
            </lightsource>
          </limb>
        </Ragdoll>"#;
        let mut errors = Vec::new();
        let rd = RagdollParams::read(&Document::parse(XML).unwrap().root, &mut errors);
        let ch = Document::parse("<Character/>").unwrap().root;
        let app = RagdollAppearance::read(&ch, &rd, None);
        assert!(app.errors.is_empty(), "{:?}", app.errors);
        let [a, b] = app.limbs[0].lights.as_slice() else {
            panic!("two lights");
        };
        assert_eq!(
            (a.range, a.color, a.cast_shadows),
            (150.0, [255, 0, 0, 100], false)
        );
        assert_eq!((a.flicker, a.offset), ([0.5, 2.0], [3.0, 4.0]));
        assert!((a.rotation - std::f32::consts::PI).abs() < 1e-6);
        let glow = a.sprite.as_ref().unwrap();
        assert_eq!(
            (glow.texture.as_str(), glow.source),
            ("glow.png", [1.0, 2.0, 3.0, 4.0])
        );
        assert_eq!(a.sprite_alpha, Some(0.6));
        assert_eq!(a.texture, Some(("cone.png".to_owned(), [0.0, 0.5])));
        assert_eq!(
            (a.conditionals.len(), a.logic, a.on_character),
            (1, LogicOp::Or, true)
        );
        assert_eq!(b.deformable.as_ref().map(|d| d.1), Some([4, 2]));
        assert_eq!(b.sprite_alpha, None);
        // A light texture without a file is the default one.
        assert_eq!(b.texture.as_ref().unwrap().0, DEFAULT_LIGHT_TEXTURE);
        assert_eq!(light_textures(&rd).count(), 2);
    }

    #[test]
    fn limb_sprites_and_deformations() {
        let mut errors = Vec::new();
        let rd = RagdollParams::read(&Document::parse(RAGDOLL).unwrap().root, &mut errors);
        let ch = Document::parse(CHARACTER).unwrap().root;
        let app = RagdollAppearance::read(&ch, &rd, None);
        let torso = &app.limbs[0];
        let s = torso.sprite.as_ref().unwrap();
        assert_eq!(
            s.texture, "body_[GENDER].png",
            "the ragdoll texture applies"
        );
        assert_eq!(s.source, [5.0, 10.0, 15.0, 20.0], "scaled and truncated");
        assert_eq!(s.depth, 0.999);
        assert_eq!(torso.tint_mask.as_deref(), Some("mask.png"));
        assert_eq!(torso.damaged.as_ref().unwrap().texture, "dmg.png");
        assert!(torso.mirror_horizontally);
        assert_eq!(torso.inherit_limb_depth, Some(LimbType::Head));
        let head = &app.limbs[1];
        let d = head.deformable.as_ref().unwrap();
        assert_eq!(d.sprite.texture, "head.png");
        assert_eq!(d.subdivisions, [3, 2]);
        assert_eq!(d.deformations.len(), 2, "the unknown type is skipped");
        assert_eq!(d.deformations[0].resolution, [5, 5]);
        assert_eq!(d.deformations[1].resolution, [2, 15], "clamped to 2..15");
        let DeformKind::Custom { rows, .. } = &d.deformations[1].kind else {
            panic!("custom expected");
        };
        assert_eq!(rows[1], vec![[0.5, 0.5], [1.0, 0.0]]);
        assert_eq!(head.random_colors.len(), 2);
        assert_eq!(head.params().unwrap().texture, "head.png");
        assert!(app.errors.iter().any(|e| e.contains("bezier")));
        assert!(app.errors.iter().any(|e| e.contains("below 2")));
    }

    #[test]
    fn heads_of_the_old_format() {
        const OLD: &str = r#"<Character>
          <Heads>
            <Head id="1" sheetindex="0,0" gender="male"/>
            <Head id="1" sheetindex="0,0" gender="Female"/>
            <Head id="2" sheetindex="1,0"/>
          </Heads>
          <HeadAttachments>
            <Wearable type="Hair" gender="female"/>
            <Wearable type="Hair" headspriteid="2"/>
          </HeadAttachments>
        </Character>"#;
        let looks = HeadLooks::read(&Document::parse(OLD).unwrap().root).unwrap();
        let path = |i: usize| looks.replace_vars("Human_[GENDER].png", &looks.presets[i]);
        assert_eq!(path(0), "Human_male.png");
        assert_eq!(path(1), "Human_female.png");
        assert_eq!(path(2), "Human_.png", "it has none");
        let hair = |i: usize| looks.attachment_list(&AttachmentKind::Hair, &looks.presets[i]);
        assert_eq!(hair(0).len(), 1);
        assert_eq!(hair(1)[1].0, Some(0));
        assert_eq!(hair(2)[1].0, Some(1));
    }

    #[test]
    fn heads_vars_lists_and_roll() {
        let ch = Document::parse(CHARACTER).unwrap().root;
        let looks = HeadLooks::read(&ch).unwrap();
        assert_eq!(looks.presets[1].tags, ["head2", "female"]);
        assert_eq!(
            looks.replace_vars("a/Human_[gender]_heads.png", &looks.presets[0]),
            "a/Human_male_heads.png"
        );
        let hairs = looks.attachment_list(&AttachmentKind::Hair, &looks.presets[0]);
        assert_eq!(hairs, vec![(None, 0.1), (Some(0), 1.0)]);
        let faces = looks.attachment_list(&AttachmentKind::FaceAttachment, &looks.presets[1]);
        assert_eq!(faces, vec![(None, 1.0), (Some(2), 0.5)]);
        assert_eq!(looks.skin_colors[1], ([0x40, 0x50, 0x60, 255], 3.0));
        assert_eq!(looks.hair_colors, vec![(WHITE_SMOKE, 1.0)]);
        assert_eq!(
            looks.attachments[3].sprites[0].hide_wearables_of_type,
            ["beard"]
        );
        // Same seed, same head; the draw count is fixed (1 + 4 + 3).
        let a = looks.roll(&mut MtRandom::new(7).unwrap());
        let b = looks.roll(&mut MtRandom::new(7).unwrap());
        assert_eq!(a, b);
        let mut rng = MtRandom::new(7).unwrap();
        let _ = looks.roll(&mut rng);
        let mut reference = MtRandom::new(7).unwrap();
        for _ in 0..8 {
            reference.next_double();
        }
        assert_eq!(rng.next_double(), reference.next_double());
    }
}
