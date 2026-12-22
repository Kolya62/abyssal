// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! `BackgroundCreaturePrefabs` content: the fish, jellyfish, clouds and
//! lightning drawn far behind the level.
//!
//! Rules: `docs/specs/level-creatures.md` §12.1.

use std::path::Path;

use abyssal_xml::{Element, values};

use crate::level_objects::{
    LevelDeformable, LevelObjectFile, RegistryKind, bool_or, f32_or, registry, sprite_size,
    with_files,
};
use crate::prefabs::sprite::{SpriteDef, TextureContext};

const KIND: RegistryKind = RegistryKind {
    root: "backgroundcreatures",
    name: "background creature",
    wants_identifier: false,
};

/// A background creature prefab (§12.1).
#[derive(Debug, Clone, PartialEq)]
#[allow(missing_docs)] // fields are the data-format attributes of §12.1
pub struct BackgroundCreature {
    /// Identifier, else the element name.
    pub identifier: String,
    pub speed: f32,
    pub wander_amount: f32,
    pub wander_z_amount: f32,
    pub swarm: [i32; 2],
    pub swarm_radius: f32,
    pub swarm_cohesion: f32,
    pub depth: [f32; 2],
    pub fade_out_depth: f32,
    pub fade_out: bool,
    pub disable_rotation: bool,
    pub disable_flipping: bool,
    pub scale: f32,
    pub commonness: f32,
    pub max_count: i32,
    pub flash_interval: f32,
    pub flash_duration: f32,
    /// `overridecommonness`: level type and weight, in document order.
    pub commonness_overrides: Vec<(String, f32)>,
    /// `sprite` and `lightsprite`.
    pub sprite: Option<SpriteDef>,
    pub light_sprite: Option<SpriteDef>,
    /// `deformablesprite` and `deformablelightsprite`.
    pub deformable: Option<LevelDeformable>,
    pub deformable_light: Option<LevelDeformable>,
}

fn i32_or(el: &Element, n: &str, d: i32) -> i32 {
    el.attr(n)
        .and_then(|v| values::parse_i32(v).ok())
        .unwrap_or(d)
}

impl BackgroundCreature {
    fn read(
        el: &Element,
        identifier: String,
        ctx: TextureContext<'_>,
        errors: &mut Vec<String>,
    ) -> Self {
        let f = |n: &str, d: f32| f32_or(el, n, d);
        let mut out = Self {
            identifier,
            speed: f("speed", 1.0),
            wander_amount: f("wanderamount", 0.0),
            wander_z_amount: f("wanderzamount", 0.0),
            swarm: [i32_or(el, "swarmmin", 1), i32_or(el, "swarmmax", 1)],
            swarm_radius: f("swarmradius", 200.0),
            swarm_cohesion: f("swarmcohesion", 0.2),
            depth: [f("mindepth", 10.0), f("maxdepth", 1000.0)],
            fade_out_depth: f("fadeoutdepth", 10_000.0),
            fade_out: bool_or(el, "fadeout", true),
            disable_rotation: bool_or(el, "disablerotation", false),
            disable_flipping: bool_or(el, "disableflipping", false),
            scale: f("scale", 1.0),
            commonness: f("commonness", 1.0),
            max_count: i32_or(el, "maxcount", 1000),
            flash_interval: f("flashinterval", 0.0),
            flash_duration: f("flashduration", 0.0),
            commonness_overrides: Vec::new(),
            sprite: None,
            light_sprite: None,
            deformable: None,
            deformable_light: None,
        };
        for c in &el.children {
            let sprite = |errors: &mut Vec<String>| sprite_size(c, ctx, errors).map(|(_, d)| d);
            if c.is("sprite") {
                out.sprite = sprite(errors);
            } else if c.is("lightsprite") {
                out.light_sprite = sprite(errors);
            } else if c.is("deformablesprite") {
                let s = sprite(errors);
                out.deformable = s.map(|s| LevelDeformable::read(c, s, errors));
            } else if c.is("deformablelightsprite") {
                let s = sprite(errors);
                out.deformable_light = s.map(|s| LevelDeformable::read(c, s, errors));
            } else if c.is("overridecommonness")
                && let Some(level) = c.attr("leveltype")
            {
                let weight = f32_or(c, "commonness", 1.0);
                out.commonness_overrides
                    .push((level.trim().to_owned(), weight));
            }
        }
        out
    }

    /// The weight in a level whose generation parameters and biome have
    /// these identifiers, most telling first (§12.1).
    pub fn commonness_in(&self, keys: &[&str]) -> f32 {
        let of = |key: &&str| {
            let mut all = self.commonness_overrides.iter();
            all.find(|(k, _)| k.eq_ignore_ascii_case(key))
                .map(|(_, v)| *v)
        };
        keys.iter().find_map(of).unwrap_or(self.commonness)
    }
}

/// The active prefabs, sorted by identifier.
#[derive(Debug, Clone, Default)]
pub struct BackgroundCreatures {
    /// The prefabs.
    pub prefabs: Vec<BackgroundCreature>,
    /// Content errors: (package index, message).
    pub errors: Vec<(usize, String)>,
}

impl BackgroundCreatures {
    /// Builds the registry (`content-packages.md` §5.2 override rules).
    pub fn build(files: &[LevelObjectFile<'_>]) -> Self {
        let mut out = Self::default();
        for c in registry(files, KIND, &mut out.errors) {
            let f = &files[c.file];
            let ctx = TextureContext {
                folder: "",
                resolve: f.resolve,
            };
            let mut errors = Vec::new();
            let p = BackgroundCreature::read(c.el, c.identifier, ctx, &mut errors);
            out.errors
                .extend(errors.into_iter().map(|e| (f.priority, e)));
            out.prefabs.push(p);
        }
        out.prefabs.sort_by(|a, b| a.identifier.cmp(&b.identifier));
        out
    }

    /// Builds the registry from the load reports of the enabled packages
    /// (`selected[i]` is the package of the report with `package == i`).
    pub fn build_from_reports(
        selected: &[crate::ContentPackage],
        reports: &[crate::PackageLoadReport],
        installed: &[crate::ContentPackage],
        install_root: &Path,
        resolver: &abyssal_platform::CaseInsensitiveResolver,
    ) -> Self {
        with_files(
            "backgroundcreatureprefabs",
            selected,
            reports,
            installed,
            install_root,
            resolver,
            Self::build,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use abyssal_xml::Document;

    #[test]
    fn creatures_are_read_with_their_weights() {
        let doc = Document::parse(
            r#"<BackgroundCreatures>
              <Zebra speed="20" swarmmin="2" swarmmax="5" mindepth="100" maxdepth="900">
                <Sprite texture="z.png" sourcerect="0,0,10,20"/>
                <overridecommonness leveltype="ridge" commonness="7"/>
                <overridecommonness leveltype="ridgebasic" commonness="3"/>
              </Zebra>
              <Cloud identifier="aCloud" commonness="0" flashinterval="15">
                <DeformableSprite texture="c.png" sourcerect="0,0,10,20" subdivisions="3,4">
                  <SpriteDeformation type="inflate" resolution="3,3" sync="1"/>
                </DeformableSprite>
              </Cloud>
            </BackgroundCreatures>"#,
        )
        .expect("fixture");
        let c = BackgroundCreatures::build(&[LevelObjectFile {
            root: &doc.root,
            priority: 0,
            resolve: &|p| Some(p.into()),
        }]);
        assert!(c.errors.is_empty(), "{:?}", c.errors);
        // Ordinal order: capitals first.
        let [zebra, cloud] = &c.prefabs[..] else {
            panic!("{} prefabs", c.prefabs.len());
        };
        assert_eq!((zebra.identifier.as_str(), zebra.swarm), ("Zebra", [2, 5]));
        assert_eq!(zebra.commonness_in(&["ridgebasic", "ridge"]), 3.0);
        assert_eq!(zebra.commonness_in(&["ridgeadvanced", "ridge"]), 7.0);
        assert_eq!(zebra.commonness_in(&["cold"]), 1.0);
        let d = cloud.deformable.as_ref().expect("a mesh");
        assert_eq!((d.subdivisions, d.deformations.len()), ([3, 4], 1));
        assert_eq!(cloud.commonness_in(&["ridge"]), 0.0);
    }
}
