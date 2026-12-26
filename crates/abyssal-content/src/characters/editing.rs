// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Values of species that differ from those of the files, for the character
//! editor (ADR 0039).

use std::path::PathBuf;

use abyssal_xml::Element;

use super::{
    AnimationParams, AnimationType, CharacterParams, CharacterPrefabs, HealthConfig, RagdollParams,
    health, helper_bool,
};

/// The files a species is made of.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpeciesFiles {
    /// The character.
    pub character: PathBuf,
    /// Its ragdoll.
    pub ragdoll: PathBuf,
    /// Its animations.
    pub animations: Vec<(AnimationType, PathBuf)>,
}

impl CharacterPrefabs {
    /// The files of a species; `None`: something of it could not be read. Nothing is said of those that another
    /// species' ragdoll stands in for.
    pub fn files_of(&self, identifier: &str) -> Option<SpeciesFiles> {
        let species = self.get(identifier)?;
        let ragdoll = &self.ragdolls[species.ragdoll?];
        let animations = { species.animations.iter() }
            .filter_map(|&(kind, i)| Some((kind, self.animations[i].source.clone()?)))
            .collect();
        (!ragdoll.fallback).then(|| SpeciesFiles {
            character: species.path.clone(),
            ragdoll: ragdoll.source.clone(),
            animations,
        })
    }

    /// Gives a species the values of another character element. A variant takes only its own file's: what it has from
    /// its parent stays.
    pub fn replace_character(&mut self, identifier: &str, root: &Element) -> Vec<String> {
        let mut errors = Vec::new();
        let Some(i) = self.index(identifier) else {
            return vec![format!("no species \"{identifier}\"")];
        };
        let species = &mut self.species[i];
        if species.parent.is_some() {
            return errors;
        }
        let human = identifier.trim().eq_ignore_ascii_case("human");
        species.params = CharacterParams::read(root, &mut errors);
        species.containable = helper_bool(root, "iscontainable", &mut errors);
        let mut warnings = Vec::new();
        species.health = health::candidates(root, None, "health")
            .into_iter()
            .map(|h| HealthConfig::read(h, human, &mut errors, &mut warnings))
            .collect();
        species.own = root.clone();
        species.element = root.clone();
        errors.extend(warnings);
        errors
    }

    /// Gives a species, and all others with the same file, another ragdoll.
    pub fn replace_ragdoll(&mut self, identifier: &str, root: &Element) -> Vec<String> {
        let mut errors = Vec::new();
        if let Some(i) = self.get(identifier).and_then(|s| s.ragdoll) {
            self.ragdolls[i].params = RagdollParams::read(root, &mut errors);
            errors.extend(self.ragdolls[i].params.validate());
        }
        errors
    }

    /// Gives a species, and all others with the same file, other values of an animation.
    pub fn replace_animation(
        &mut self,
        identifier: &str,
        kind: AnimationType,
        root: &Element,
    ) -> Vec<String> {
        let mut errors = Vec::new();
        let Some(species) = self.get(identifier) else {
            return errors;
        };
        let humanoid = species.params.humanoid;
        if let Some(&(_, i)) = species.animations.iter().find(|(k, _)| *k == kind) {
            self.animations[i].params = AnimationParams::read(root, kind, humanoid, &mut errors);
        }
        errors
    }
}
