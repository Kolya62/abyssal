// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The sprites of an item's `<Wearable>` component: what a worn item draws
//! on the limbs of its wearer.
//!
//! Rules: `docs/specs/character-rendering.md` §5.6 (wearable sprite
//! attributes and their item defaults), `docs/specs/map-entity-prefabs.md`
//! §2.5 (texture paths: bare file names of wearable sprites get the item
//! file's folder, §7 counts them among the places that prepend a folder),
//! `docs/specs/world-audio.md` §8.4 (the sprite's step `sound`),
//! `docs/specs/inventory-hud.md` §9.4.1 (the skill modifiers the item
//! tooltip lists).

use std::path::Path;
use std::sync::Arc;

use abyssal_xml::Element;

use super::attrs::{bool_or, f32_or, str_or, vec2_or};
use super::sprite::{TextureContext, texture_path};
use crate::characters::LimbType;
use crate::characters::appearance::{WearableSprite, limb_type_attr};

/// One `<sprite>` of an item's `<Wearable>`.
#[derive(Debug, Clone, PartialEq)]
pub struct ItemWearableSprite {
    /// The limb type it attaches to (`limb`); `None` when missing or
    /// unknown (the sprite is not attached).
    pub limb: Option<LimbType>,
    /// Draw attributes with the item defaults.
    pub sprite: WearableSprite,
    /// The texture file, if it exists.
    pub texture: Option<Arc<Path>>,
    /// The content path the texture was looked up at.
    pub texture_path: String,
    /// `depthlimb`: the limb whose depth this sprite takes.
    pub depth_limb: Option<LimbType>,
    /// `hideotherwearables`.
    pub hide_other_wearables: bool,
    /// `canbehiddenbyotherwearables` (vanilla only ever writes `false`, so
    /// the default is true).
    pub can_be_hidden_by_other_wearables: bool,
    /// `canbehiddenbyitem`: identifiers or tags of other worn items that
    /// hide this sprite (lowercase).
    pub can_be_hidden_by_item: Vec<String>,
    /// `alphaclipotherwearables` (the clip shader is a hook).
    pub alpha_clip_other_wearables: bool,
    /// `sound`: a step sound tag played with the limb's own (§8.4).
    pub sound: Option<String>,
    /// Lights nested in the sprite (`light-component.md` §6.5): indices
    /// into the item's lights.
    pub lights: Vec<usize>,
}

/// An item's `<Wearable>` component.
#[derive(Debug, Clone, PartialEq)]
pub struct WearableDef {
    /// Index among the item's components.
    pub component: usize,
    /// The `<sprite>` children in document order.
    pub sprites: Vec<ItemWearableSprite>,
    /// The `<damagemodifier>` children in document order
    /// (`character-health.md` §5.5.1).
    pub damage_modifiers: Vec<crate::damage_modifier::DamageModifier>,
    /// The `<skillmodifier>` children (`inventory-hud.md` §9.4.1):
    /// (`skillidentifier` trimmed, summed `skillvalue`). Identifiers are
    /// compared ignoring case; the list keeps the order and casing of each
    /// identifier's first appearance.
    pub skill_modifiers: Vec<(String, f32)>,
    /// Content errors of the modifiers.
    pub errors: Vec<String>,
}

/// Parses a `<Wearable>` component element.
pub fn parse_wearable(el: &Element, component: usize, ctx: TextureContext<'_>) -> WearableDef {
    let sprites = el
        .children
        .iter()
        .filter(|c| c.is("sprite"))
        .map(|c| parse_sprite(c, ctx))
        .collect();
    let mut errors = Vec::new();
    let damage_modifiers = crate::damage_modifier::DamageModifier::children(el, &mut errors);
    let mut skill_modifiers: Vec<(String, f32)> = Vec::new();
    for c in el.children.iter().filter(|c| c.is("skillmodifier")) {
        let id = str_or(c, "skillidentifier").trim();
        let value = f32_or(c, "skillvalue", 0.0);
        match skill_modifiers
            .iter_mut()
            .find(|(k, _)| k.eq_ignore_ascii_case(id))
        {
            Some((_, sum)) => *sum += value,
            None => skill_modifiers.push((id.to_owned(), value)),
        }
    }
    WearableDef {
        component,
        sprites,
        damage_modifiers,
        skill_modifiers,
        errors,
    }
}

fn parse_sprite(el: &Element, ctx: TextureContext<'_>) -> ItemWearableSprite {
    let mut sprite = WearableSprite::read_with(el, true);
    // An own sheet cell (`map-entity-prefabs.md` §2.3) when the source rect
    // is not inherited.
    if !sprite.inherit_source_rect
        && let Some(index) = sprite.sheet_index
    {
        let cell = vec2_or(el, "sheetelementsize", [0.0; 2]);
        sprite.source = [index[0] * cell[0], index[1] * cell[1], cell[0], cell[1]];
    }
    let texture_path = texture_path(&sprite.texture, ctx.folder, true);
    let texture = if texture_path.is_empty() {
        None
    } else {
        (ctx.resolve)(&texture_path).map(|p| Arc::from(p.as_path()))
    };
    let sound = str_or(el, "sound").trim();
    ItemWearableSprite {
        limb: limb_type_attr(el, "limb"),
        texture,
        texture_path,
        depth_limb: limb_type_attr(el, "depthlimb"),
        hide_other_wearables: bool_or(el, "hideotherwearables", false),
        can_be_hidden_by_other_wearables: bool_or(el, "canbehiddenbyotherwearables", true),
        can_be_hidden_by_item: abyssal_xml::values::identifier_list(str_or(
            el,
            "canbehiddenbyitem",
        ))
        .map(str::to_ascii_lowercase)
        .collect(),
        alpha_clip_other_wearables: bool_or(el, "alphaclipotherwearables", false),
        sound: (!sound.is_empty()).then(|| sound.to_owned()),
        // The item's components are not known here (`item.rs`).
        lights: Vec::new(),
        sprite,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use abyssal_xml::Document;
    use std::path::PathBuf;

    fn parse(xml: &str) -> WearableDef {
        let doc = Document::parse(xml).expect("fixture parses");
        let resolve = |p: &str| -> Option<PathBuf> { Some(PathBuf::from(format!("/game/{p}"))) };
        let ctx = TextureContext {
            folder: "Content/Items/Jobgear/Captain",
            resolve: &resolve,
        };
        parse_wearable(&doc.root, 3, ctx)
    }

    #[test]
    fn item_defaults_and_folder() {
        let w = parse(
            r#"<Wearable slots="Any,InnerClothes">
                 <sprite texture="uniform.png" limb="Torso" hidelimb="false"/>
                 <Sprite texture="Content/Items/hats.png" limb="head" sourcerect="1,2,30,40"
                   origin="0.5,1.0" inheritlimbdepth="true" inheritscale="true"
                   ignorelimbscale="true" scale="0.7" hidewearablesoftype="Hair"
                   depthLimb="RightArm" CanBeHiddenByOtherWearables="false"
                   hideotherwearables="true" sound="footstep_armor_heavy"/>
               </Wearable>"#,
        );
        assert_eq!(w.component, 3);
        assert_eq!(w.sprites.len(), 2);
        let a = &w.sprites[0];
        assert_eq!(a.limb, Some(LimbType::Torso));
        assert_eq!(a.texture_path, "Content/Items/Jobgear/Captain/uniform.png");
        // Item defaults: nothing inherited except the limb depth.
        assert!(!a.sprite.inherit_source_rect);
        assert!(!a.sprite.inherit_origin);
        assert!(!a.sprite.inherit_scale);
        assert!(a.sprite.inherit_limb_depth);
        assert!(a.can_be_hidden_by_other_wearables);
        assert!(!a.hide_other_wearables);
        assert_eq!(a.sound, None);
        let b = &w.sprites[1];
        assert_eq!(b.limb, Some(LimbType::Head));
        assert_eq!(b.texture_path, "Content/Items/hats.png");
        assert_eq!(b.sprite.source, [1.0, 2.0, 30.0, 40.0]);
        assert_eq!(b.sprite.origin, [0.5, 1.0]);
        assert!(b.sprite.inherit_scale && b.sprite.ignore_limb_scale);
        assert_eq!(b.sprite.scale, 0.7);
        assert_eq!(b.sprite.hide_wearables_of_type, vec!["hair".to_owned()]);
        assert_eq!(b.depth_limb, Some(LimbType::RightArm));
        assert!(!b.can_be_hidden_by_other_wearables);
        assert!(b.hide_other_wearables);
        assert_eq!(b.sound.as_deref(), Some("footstep_armor_heavy"));
    }

    #[test]
    fn skill_modifiers_sum_per_identifier() {
        let w = parse(
            r#"<Wearable>
                 <SkillModifier skillidentifier=" Helm " skillvalue="5"/>
                 <skillmodifier skillidentifier="weapons" skillvalue="2.5"/>
                 <damagemodifier afflictionidentifiers="Burn ,x" damagemultiplier="0.5"/>
                 <skillmodifier skillidentifier="HELM" skillvalue="-1"/>
                 <skillmodifier skillvalue="3"/>
               </Wearable>"#,
        );
        assert_eq!(
            w.skill_modifiers,
            vec![
                ("Helm".to_owned(), 4.0),
                ("weapons".to_owned(), 2.5),
                (String::new(), 3.0),
            ]
        );
        let m = &w.damage_modifiers[0];
        assert_eq!(m.identifiers, vec!["burn".to_owned(), "x".to_owned()]);
        assert_eq!(
            m.written_identifiers,
            vec!["Burn".to_owned(), "x".to_owned()]
        );
    }

    #[test]
    fn own_sheet_cell_without_inheritance() {
        let w = parse(
            r#"<Wearable><sprite texture="a.png" limb="Head" sheetindex="2,1"
                 sheetelementsize="64,32"/></Wearable>"#,
        );
        assert_eq!(w.sprites[0].sprite.source, [128.0, 32.0, 64.0, 32.0]);
    }
}
