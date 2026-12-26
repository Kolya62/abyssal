// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Character prefabs: `Character` content files with their overrides and
//! variants, and the ragdoll and animation parameter files each species
//! resolves to.
//!
//! Rules: `docs/specs/character-params.md` (§1 loading, §2 root, §3
//! variants, §4 file lookup and caches, §5 animations, §6 ragdolls, §9
//! errors); overrides and the generic variant merge follow
//! `content-packages.md` §5.2–§5.3.
//!
//! The original fills its ragdoll and animation caches lazily at spawn time.
//! Abyssal resolves every species' spawn ragdoll (including the husk step,
//! §4.4) and default animation set while building the registry, in load
//! order, so the result is deterministic and errors are seen early. Those
//! findings are spawn-time errors in the original, so they never refuse a
//! package (§9): they go to [`CharacterPrefabs::deferred_errors`]. The
//! caches stay in the registry so later requests by file name reuse them
//! exactly like the original.

pub mod ai;
pub mod animation;
pub mod appearance;
mod appendage;
pub mod editing;
pub mod health;
mod husk;
pub mod inventory;
mod lookup;
pub mod params;
pub mod pet;
pub mod ragdoll;
pub(crate) mod read;

use abyssal_core::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use abyssal_xml::variant::{merge_variant, parent_identifier};
use abyssal_xml::{Document, Element, values};

pub use animation::{
    AnimationDetail, AnimationParams, AnimationType, CommonAnimation, CrouchExtras, FishGrounded,
    FishSwim, GroundedAnimation, HumanoidGrounded, HumanoidSwim, SwimAnimation,
};
pub use appendage::{FittedAppendage, HuskAppendage};
pub use health::{HealthConfig, HealthParams, LimbHealthParams, choose_health};
pub use husk::HuskAffliction;
pub use params::{AttackMultipliers, CharacterParams, VariantOverrides, VariantScale};
pub use ragdoll::{
    BlinkParams, BodyType, CanEnterSubmarine, ColliderParams, Easing, JointParams, LimbParams,
    LimbType, RagdollParams, Shape,
};

/// Ragdoll mass at or below which a character fits in a container by default.
// Matches original behaviour: `iscontainable` defaults to total limb mass <= 35.
pub const CONTAINABLE_MASS: f32 = 35.0;

/// File access for ragdoll and animation lookups. The install implementation
/// goes through the case-insensitive resolver; tests use an in-memory one.
pub trait CharacterFs {
    /// Resolves a content path (`%ModDir%` allowed) of the package with
    /// priority index `package` to an existing file or folder.
    fn resolve(&self, package: usize, raw: &str) -> Option<PathBuf>;
    /// The files (not folders) directly inside `dir`, in any order.
    fn list_files(&self, dir: &Path) -> Vec<PathBuf>;
    /// Reads and parses an XML file.
    fn load(&self, path: &Path) -> Result<Document, String>;
}

/// One `Character` file of an enabled package.
pub struct CharacterFile<'a> {
    /// Root element of the file.
    pub root: &'a Element,
    /// Package index: core 0, then regular packages from the top (lower wins
    /// for overrides).
    pub priority: usize,
    /// Package name (for `%ModDir%` pinning of cross-package variants).
    pub package: &'a str,
    /// The file's content path as written in the manifest.
    pub file: String,
    /// The file's real path (for the duplicate-file check).
    pub path: PathBuf,
    /// Whether the file belongs to the vanilla core package.
    pub vanilla: bool,
}

/// A loaded species.
#[derive(Debug, Clone)]
pub struct CharacterPrefab {
    /// Species identifier as written (compared ignoring case).
    pub identifier: String,
    /// Package index of the defining file.
    pub priority: usize,
    /// Package name.
    pub package: String,
    /// Whether it comes from the vanilla core package.
    pub vanilla: bool,
    /// Content path of the defining file.
    pub file: String,
    /// That file.
    pub path: PathBuf,
    /// The file's own element (after `override`): for a variant, the
    /// unmerged variant document several rules read (§3.1).
    pub own: Element,
    /// The merged element (equal to `own` for non-variants).
    pub element: Element,
    /// Parent species identifier, for variants.
    pub parent: Option<String>,
    /// Root parameters read from the merged element.
    pub params: CharacterParams,
    /// What the unmerged variant document overrides; `None` for non-variants.
    pub variant: Option<VariantOverrides>,
    /// `iscontainable` when written; otherwise it depends on the ragdoll mass
    /// ([`CharacterPrefab::is_containable`]).
    pub containable: Option<bool>,
    /// `disablecreaturesaving`.
    pub disable_creature_saving: bool,
    /// `hascharacterinfo`, or a `Heads` child exists.
    pub has_character_info: bool,
    /// Index of the ragdoll instance a spawned character of this species
    /// gets in [`CharacterPrefabs::ragdolls`]: the default one (shared with
    /// the parent for variants without their own `ragdoll` element), or for
    /// a non-variant husk the result of the husk step (§4.4; vanilla
    /// Humanhusk shares Human's instance). `None` if it cannot be spawned.
    pub ragdoll: Option<usize>,
    /// The non-husked species found by the husk step (§4.4 steps 2–3; the
    /// human/crawler replacement when no husk affliction matched); `None`
    /// when the step does not run. Character info of a husk is created for
    /// this species.
    pub non_husked: Option<String>,
    /// The husk appendages of its file (`afflictions.md` §7.2.1).
    pub husk_appendages: Vec<HuskAppendage>,
    /// The animation types this species uses and their instances in
    /// [`CharacterPrefabs::animations`].
    pub animations: Vec<(AnimationType, usize)>,
    /// The `<Health>` candidates (`character-health.md` §2.1); empty when
    /// the species has none (the fallback container applies, §2.4).
    pub health: Vec<HealthConfig>,
    /// `commonness` of the `<Inventory>` candidates (they shift the health
    /// choice, §2.1).
    pub inventory_commonness: Vec<f32>,
}

impl CharacterPrefab {
    /// What a character of the species without a name of its own is called:
    /// `displayname`, else the text of the species or of the one named by
    /// `speciestranslationoverride`, else the identifier.
    pub fn shown_name(&self, text: &dyn Fn(&str) -> Option<String>) -> String {
        let attr = |name: &str| self.element.attr(name).map(str::trim);
        let written = |name: &str| attr(name).filter(|v| !v.is_empty());
        let key = written("speciestranslationoverride").unwrap_or(&self.identifier);
        written("displayname")
            .map(str::to_owned)
            .or_else(|| text(&format!("character.{key}")).filter(|t| !t.trim().is_empty()))
            .unwrap_or_else(|| self.identifier.clone())
    }

    /// The health configuration a character with `seed` gets (§2.1); the
    /// fallback container without `<Health>` (§2.4).
    pub fn health_config(&self, seed: &str) -> HealthConfig {
        let i = choose_health(&self.health, &self.inventory_commonness, seed);
        self.health
            .get(i)
            .cloned()
            .unwrap_or_else(HealthConfig::fallback)
    }

    /// Whether the character fits in a container: `iscontainable` if written,
    /// else whether the ragdoll's total limb mass is at most 35 (§2).
    pub fn is_containable(&self, ragdoll: &RagdollParams) -> bool {
        self.containable
            .unwrap_or_else(|| ragdoll.total_mass() <= CONTAINABLE_MASS)
    }

    /// Impact tolerance: the variant's own `ragdoll impacttolerance` if
    /// written, else the ragdoll's (§3.3).
    pub fn impact_tolerance(&self, ragdoll: &RagdollParams) -> f32 {
        self.variant
            .as_ref()
            .and_then(|v| v.scale.impact_tolerance)
            .unwrap_or(ragdoll.impact_tolerance)
    }
}

/// A ragdoll parameter instance in the cache.
#[derive(Debug, Clone)]
pub struct RagdollInstance {
    /// Species the instance was loaded for (cache key part 1).
    pub species: String,
    /// Cache key part 2: file name, path or default name, lowercase.
    pub key: String,
    /// The file it was read from.
    pub source: PathBuf,
    /// True if this is the human or crawler fallback for a ragdoll that
    /// failed to load (§4.1 step 5).
    pub fallback: bool,
    /// The parameters as read (no variant scale; see [`RagdollBuilds`]).
    pub params: RagdollParams,
}

/// An animation parameter instance in the cache.
#[derive(Debug, Clone)]
pub struct AnimationInstance {
    /// Species the instance was loaded for.
    pub species: String,
    /// Cache key: file name, path or default name, lowercase.
    pub key: String,
    /// The file it was read from; `None` if nothing could be loaded.
    pub source: Option<PathBuf>,
    /// The parameters.
    pub params: AnimationParams,
}

/// The active character prefabs and the ragdoll and animation caches.
#[derive(Debug, Default, Clone)]
pub struct CharacterPrefabs {
    /// Species in load order.
    pub species: Vec<CharacterPrefab>,
    ids: HashMap<String, usize>,
    /// Ragdoll instances.
    pub ragdolls: Vec<RagdollInstance>,
    ragdoll_keys: HashMap<(String, String), usize>,
    /// Animation instances.
    pub animations: Vec<AnimationInstance>,
    animation_keys: HashMap<(String, String), usize>,
    /// Errors the original reports while loading content, which refuse the
    /// package (`content-packages.md` §6.3), with the package index: §1.1
    /// failures, duplicate base definitions, missing variant parents and
    /// cycles.
    pub errors: Vec<(usize, String)>,
    /// Errors the original reports only when a character is spawned (or
    /// during the round-start client preload), where a fallback applies and
    /// no package is refused (§9): value errors, missing `health`, human
    /// variants, the husk step, every ragdoll and animation lookup, load and
    /// build problem.
    pub deferred_errors: Vec<(usize, String)>,
    /// Warnings (do not refuse anything).
    pub warnings: Vec<(usize, String)>,
    /// The affliction registry the husk step used, shared with the
    /// simulation (character health). Empty for [`CharacterPrefabs::build`].
    pub afflictions: Arc<crate::afflictions::AfflictionPrefabs>,
    /// The temporary animations effects ask for, loaded with the content,
    /// by lower-case species identifier (`animation.md` §3.9).
    variants: HashMap<String, Arc<AnimationVariants>>,
}

/// Animations by type and lower-case file name.
pub type AnimationVariants = HashMap<(AnimationType, String), AnimationParams>;

/// A temporary animation some status effect asks for.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct AnimationRequest {
    /// Type.
    pub kind: AnimationType,
    /// File name.
    pub file: String,
    /// The species it is made for (lower case; empty: humans).
    pub species: Vec<String>,
}

struct Candidate<'a> {
    element: &'a Element,
    file: usize,
    is_override: bool,
    identifier: String,
}

/// Species identifier of a character element (§1.1 rule 5).
fn species_identifier(el: &Element, warnings: &mut Vec<String>) -> Option<String> {
    let mut id = el.attr("speciesname").unwrap_or("");
    if let Some(name) = el.attr("name").filter(|n| !n.trim().is_empty()) {
        warnings.push(format!(
            "character \"{name}\" uses the deprecated \"name\" attribute instead of \"speciesname\""
        ));
        id = name;
    }
    (!id.trim().is_empty()).then(|| id.to_owned())
}

/// The real element of a file root: `override`'s first child (§1.1 rule 3).
fn unwrap_override(root: &Element) -> Option<(&Element, bool)> {
    if root.is("override") {
        root.children.first().map(|c| (c, true))
    } else {
        Some((root, false))
    }
}

/// Merges a character variant (§3.1): the generic merge, then the `ai`
/// children merged by `tag`; the merged root keeps the parent's name.
fn merge_character(parent: &Element, own: &Element, pin: Option<&str>) -> Element {
    let mut merged = merge_variant(parent, own, pin);
    merged.name.clone_from(&parent.name);
    let parent_ai = parent.child("ai").filter(|a| !a.children.is_empty());
    let own_ai = own.child("ai").filter(|a| !a.children.is_empty());
    if let (Some(pa), Some(va)) = (parent_ai, own_ai) {
        let mut list = pa.children.clone();
        let mut seen: HashMap<String, usize> = HashMap::default();
        for child in &va.children {
            let tag = child.attr("tag").unwrap_or("").to_lowercase();
            let k = seen.entry(tag.clone()).or_insert(0);
            let target = list
                .iter()
                .enumerate()
                .filter(|(_, c)| c.attr("tag").unwrap_or("").to_lowercase() == tag)
                .nth(*k)
                .map(|(i, _)| i);
            match target {
                Some(i) => list[i] = child.clone(),
                None => list.push(child.clone()),
            }
            *k += 1;
        }
        if let Some(ai) = merged.children.iter_mut().find(|c| c.is("ai")) {
            ai.children = list;
        }
    }
    merged
}

/// A helper-getter bool (`xml-reading.md` §4.1): invalid → error and false.
fn helper_bool(el: &Element, name: &str, errors: &mut Vec<String>) -> Option<bool> {
    el.attr(name).map(|v| {
        values::parse_bool(v).unwrap_or_else(|e| {
            errors.push(format!("character \"{name}\": {e}"));
            false
        })
    })
}

impl CharacterPrefabs {
    /// Builds the registry without husk afflictions: every husk the husk
    /// step applies to (§4.4) reports a missing affliction and takes the
    /// human/crawler replacement. Use [`CharacterPrefabs::build_with_husks`]
    /// when afflictions are loaded.
    pub fn build(files: &[CharacterFile<'_>], fs: &dyn CharacterFs) -> Self {
        Self::build_with_husks(files, fs, &[])
    }

    /// Builds the registry with an affliction registry: its husk
    /// afflictions feed the husk step, and it is kept in
    /// [`CharacterPrefabs::afflictions`] for character health.
    pub fn build_with_afflictions(
        files: &[CharacterFile<'_>],
        fs: &dyn CharacterFs,
        afflictions: crate::afflictions::AfflictionPrefabs,
    ) -> Self {
        let husks = HuskAffliction::from_registry(&afflictions);
        let mut out = Self::build_with_husks(files, fs, &husks);
        out.afflictions = Arc::new(afflictions);
        out
    }

    /// Builds the registry from the character files of the enabled packages
    /// and resolves every species' spawn ragdoll and animations through
    /// `fs`. `husks` are the husk afflictions in affliction registry order,
    /// the input of the husk step (§4.4 step 2).
    pub fn build_with_husks(
        files: &[CharacterFile<'_>],
        fs: &dyn CharacterFs,
        husks: &[HuskAffliction],
    ) -> Self {
        let mut out = Self::default();
        let active = out.collect_active(files);
        out.build_species(files, &active);
        out.inherit_limb_healths();
        let mut cx = lookup::Cx::new(fs, out.species.len());
        for s in 0..out.species.len() {
            let mut errors = Vec::new();
            let ragdoll = out.spawn_ragdoll(&mut cx, s, husks, &mut errors);
            out.species[s].ragdoll = ragdoll;
            out.load_appendages(&mut cx, s, &mut errors);
            out.deferred_errors.extend(errors);
        }
        out.validate_ragdolls();
        for s in 0..out.species.len() {
            let humanoid = out.species[s].params.humanoid;
            let can_walk = out.species[s]
                .ragdoll
                .is_some_and(|r| out.ragdolls[r].params.can_walk);
            let mut errors = Vec::new();
            let set = AnimationType::used_by(humanoid, can_walk)
                .iter()
                .map(|&t| {
                    (
                        t,
                        out.resolve_animation(&mut cx, s, t, None, None, &mut errors),
                    )
                })
                .collect();
            out.species[s].animations = set;
            out.deferred_errors.extend(errors);
        }
        tracing::debug!(
            species = out.species.len(),
            ragdolls = out.ragdolls.len(),
            animations = out.animations.len(),
            errors = out.errors.len(),
            deferred = out.deferred_errors.len(),
            "character prefabs built"
        );
        out
    }

    /// The husk step (§4.4) and the ragdoll a character of species `s`
    /// spawns with: the husk lookup for a non-variant husk the step applies
    /// to, the default lookup (§3.2) otherwise.
    fn spawn_ragdoll(
        &mut self,
        cx: &mut lookup::Cx<'_>,
        s: usize,
        husks: &[HuskAffliction],
        errors: &mut Vec<(usize, String)>,
    ) -> Option<usize> {
        let prefab = &self.species[s];
        if !husk::step_applies(&prefab.params) {
            return self.resolve_ragdoll(cx, s, errors);
        }
        let (non_husked, matched) = match husk::non_husked_species(
            &prefab.identifier,
            &prefab.params,
            husks,
        ) {
            Ok(n) => (n, true),
            Err(replacement) => {
                errors.push((
                        prefab.priority,
                        format!(
                            "{}: no husk affliction turns a character into this husk; using \"{replacement}\"",
                            prefab.identifier
                        ),
                    ));
                (replacement, false)
            }
        };
        let lookup = if !matched || prefab.params.use_husk_appendage {
            non_husked.clone()
        } else {
            prefab.identifier.clone()
        };
        let is_variant = prefab.parent.is_some();
        self.species[s].non_husked = Some(non_husked);
        if is_variant {
            return self.resolve_ragdoll(cx, s, errors);
        }
        self.husk_ragdoll(cx, s, &lookup, errors)
    }

    /// The husk appendages of species `s` (`afflictions.md` §7.2.1).
    fn load_appendages(
        &mut self,
        cx: &mut lookup::Cx<'_>,
        s: usize,
        errors: &mut Vec<(usize, String)>,
    ) {
        let prefab = &self.species[s];
        let (priority, identifier) = (prefab.priority, prefab.identifier.clone());
        let list: Vec<_> = prefab
            .element
            .children
            .iter()
            .filter(|c| c.is("huskappendage"))
            .map(HuskAppendage::reference)
            .collect();
        for (affliction, path, only) in list {
            let doc = path
                .ok_or_else(|| "it names no file".to_owned())
                .and_then(|p| cx.load_content(priority, &p));
            match doc {
                Ok(doc) => {
                    let mut issues = Vec::new();
                    let a = HuskAppendage::read(affliction, only, &doc.root, &mut issues);
                    errors.extend(
                        issues
                            .into_iter()
                            .map(|e| (priority, format!("{identifier}: husk appendage: {e}"))),
                    );
                    self.species[s].husk_appendages.push(a);
                }
                // The original opens the file only when somebody turns, so a
                // missing one does not spoil the package (vanilla's crawler
                // husk names one that is not there).
                Err(e) => self.warnings.push((
                    priority,
                    format!("{identifier}: husk appendage of \"{affliction}\": {e}"),
                )),
            }
        }
    }

    /// Picks the active element per species (`content-packages.md` §5.2).
    fn collect_active<'a>(&mut self, files: &[CharacterFile<'a>]) -> Vec<Candidate<'a>> {
        let mut seen_paths: Vec<&Path> = Vec::new();
        let mut order: Vec<String> = Vec::new();
        let mut chosen: HashMap<String, Candidate<'a>> = HashMap::default();
        for (i, f) in files.iter().enumerate() {
            if seen_paths.contains(&f.path.as_path()) {
                self.errors.push((
                    f.priority,
                    format!("duplicate path: {} is registered twice", f.file),
                ));
                continue;
            }
            seen_paths.push(&f.path);
            let Some((element, is_override)) = unwrap_override(f.root) else {
                self.errors.push((
                    f.priority,
                    format!("{}: <override> without a character element", f.file),
                ));
                continue;
            };
            let mut warnings = Vec::new();
            let identifier = species_identifier(element, &mut warnings);
            self.warnings
                .extend(warnings.into_iter().map(|w| (f.priority, w)));
            let Some(identifier) = identifier else {
                self.errors
                    .push((f.priority, format!("{}: no species name", f.file)));
                continue;
            };
            let key = identifier.to_lowercase();
            let candidate = Candidate {
                element,
                file: i,
                is_override,
                identifier,
            };
            match chosen.get(&key) {
                None => {
                    order.push(key.clone());
                    chosen.insert(key, candidate);
                }
                Some(existing) => {
                    let existing_priority = files[existing.file].priority;
                    if is_override {
                        if !existing.is_override || f.priority < existing_priority {
                            chosen.insert(key, candidate);
                        }
                    } else if !existing.is_override {
                        self.errors.push((
                            f.priority,
                            format!(
                                "a character with the species name \"{}\" already exists; try overriding",
                                candidate.identifier
                            ),
                        ));
                    }
                }
            }
        }
        order
            .into_iter()
            .filter_map(|k| chosen.remove(&k))
            .collect()
    }

    /// Merges variants and reads the root parameters of every species.
    fn build_species(&mut self, files: &[CharacterFile<'_>], active: &[Candidate<'_>]) {
        let by_id: HashMap<String, usize> = active
            .iter()
            .enumerate()
            .map(|(i, c)| (c.identifier.to_lowercase(), i))
            .collect();
        let mut merged: Vec<Option<Element>> = vec![None; active.len()];
        for i in 0..active.len() {
            let mut stack = Vec::new();
            if let Err(e) = merge_species(i, active, files, &by_id, &mut merged, &mut stack) {
                self.errors.push((files[active[i].file].priority, e));
            }
        }
        for (i, c) in active.iter().enumerate() {
            let Some(element) = merged[i].take() else {
                continue;
            };
            let file = &files[c.file];
            let parent = parent_identifier(c.element).map(str::to_owned);
            let mut deferred = Vec::new();
            let is_human = |id: &str| id.trim().eq_ignore_ascii_case("human");
            if parent
                .as_deref()
                .is_some_and(|p| is_human(p) || is_human(&c.identifier))
            {
                deferred.push(format!(
                    "\"{}\" is a variant of the human species, which is not supported",
                    c.identifier
                ));
            }
            let params = CharacterParams::read(&element, &mut deferred);
            if element.child("health").is_none() {
                deferred.push(format!(
                    "character \"{}\" has no <health> element; defaults are used",
                    c.identifier
                ));
            }
            let variant = parent
                .is_some()
                .then(|| VariantOverrides::read(c.element, &mut deferred));
            let containable = helper_bool(&element, "iscontainable", &mut deferred);
            let disable_creature_saving =
                helper_bool(&element, "disablecreaturesaving", &mut deferred).unwrap_or(false);
            let has_character_info = helper_bool(&element, "hascharacterinfo", &mut deferred)
                .unwrap_or(false)
                || element.child("heads").is_some();
            let own = parent.is_some().then_some(c.element);
            let human = c.identifier.trim().eq_ignore_ascii_case("human");
            let mut health_warnings = Vec::new();
            let health = health::candidates(&element, own, "health")
                .into_iter()
                .map(|h| HealthConfig::read(h, human, &mut deferred, &mut health_warnings))
                .collect();
            self.warnings.extend(
                health_warnings
                    .into_iter()
                    .map(|w| (file.priority, format!("{}: {w}", c.identifier))),
            );
            let inventory_commonness = health::candidates(&element, own, "inventory")
                .into_iter()
                .map(|i| {
                    i.attr("commonness")
                        .and_then(read::serialized_f32)
                        .unwrap_or(1.0)
                })
                .collect();
            self.deferred_errors.extend(
                deferred
                    .into_iter()
                    .map(|e| (file.priority, format!("{}: {e}", c.identifier))),
            );
            self.ids
                .insert(c.identifier.to_lowercase(), self.species.len());
            self.species.push(CharacterPrefab {
                identifier: c.identifier.clone(),
                priority: file.priority,
                package: file.package.to_owned(),
                vanilla: file.vanilla,
                file: file.file.clone(),
                path: file.path.clone(),
                own: c.element.clone(),
                element,
                parent,
                params,
                variant,
                containable,
                disable_creature_saving,
                has_character_info,
                ragdoll: None,
                non_husked: None,
                husk_appendages: Vec::new(),
                animations: Vec::new(),
                health,
                inventory_commonness,
            });
        }
    }

    /// A variant's `<Health>` without `<Limb>` children takes the limb
    /// healths of the original file's first `<Health>` (`character-health.md`
    /// §2.1): the nearest ancestor whose first health element has limbs.
    fn inherit_limb_healths(&mut self) {
        for s in 0..self.species.len() {
            if self.species[s].parent.is_none()
                || self.species[s].health.iter().all(|h| h.has_limbs)
            {
                continue;
            }
            let mut current = s;
            let mut limbs = None;
            for _ in 0..self.species.len() {
                let Some(p) = self.species[current]
                    .parent
                    .as_deref()
                    .and_then(|p| self.index(p))
                else {
                    break;
                };
                if let Some(first) = self.species[p].health.first()
                    && first.has_limbs
                {
                    limbs = Some(first.limbs.clone());
                    break;
                }
                current = p;
            }
            if let Some(limbs) = limbs {
                for h in &mut self.species[s].health {
                    if !h.has_limbs {
                        h.limbs.clone_from(&limbs);
                    }
                }
            }
        }
    }

    /// Reports the build-time ragdoll problems (§9) once per instance.
    fn validate_ragdolls(&mut self) {
        for (i, inst) in self.ragdolls.iter().enumerate() {
            let Some(owner) = self.species.iter().find(|s| s.ragdoll == Some(i)) else {
                continue;
            };
            for problem in inst.params.validate() {
                self.deferred_errors.push((
                    owner.priority,
                    format!(
                        "{} (ragdoll {}): {problem}",
                        owner.identifier,
                        inst.source.display()
                    ),
                ));
            }
        }
    }

    /// Index of a species by identifier (case-insensitive).
    pub fn index(&self, identifier: &str) -> Option<usize> {
        self.ids.get(&identifier.to_lowercase()).copied()
    }

    /// The husk species of a species for a husk affliction with this name
    /// suffix (`afflictions.md` §7.2 "Species name helpers").
    pub fn husked_species(&self, species: &str, suffix: &str) -> String {
        let own = self
            .get(species)
            .map_or("", |p| p.params.husked_species.trim());
        if own.is_empty() {
            format!("{species}{suffix}")
        } else {
            own.to_owned()
        }
    }

    /// The appendage a husk affliction gives a species, and where it
    /// attaches (`afflictions.md` §7.2.1): a husk's own, else that of the
    /// species it turns into.
    pub fn husk_appendage(
        &self,
        species: &str,
        affliction: &str,
    ) -> Option<(&HuskAppendage, Option<&crate::afflictions::AttachLimb>)> {
        let husk = self.afflictions.get(affliction)?.husk.as_ref()?;
        let turned = self.husked_species(species, &husk.husked_species_name);
        [species, turned.as_str()].into_iter().find_map(|s| {
            let list = &self.get(s)?.husk_appendages;
            let a = list
                .iter()
                .find(|a| a.affliction.eq_ignore_ascii_case(affliction))?;
            Some((a, husk.attach_limb.as_ref()))
        })
    }

    /// A species by identifier (case-insensitive).
    pub fn get(&self, identifier: &str) -> Option<&CharacterPrefab> {
        self.index(identifier).map(|i| &self.species[i])
    }

    /// Index of the root of a species' variant chain (itself if it is not a
    /// variant).
    pub fn chain_root(&self, species: usize) -> usize {
        let mut current = species;
        // Bounded: merging already rejected cycles.
        for _ in 0..self.species.len() {
            let parent = self.species[current]
                .parent
                .as_deref()
                .and_then(|p| self.index(p));
            match parent {
                Some(p) => current = p,
                None => break,
            }
        }
        current
    }

    /// The species' default ragdoll as read, without its variant scale.
    pub fn ragdoll(&self, identifier: &str) -> Option<&RagdollParams> {
        let i = self.get(identifier)?.ragdoll?;
        Some(&self.ragdolls[i].params)
    }

    /// The ragdoll a species gets when it is the first to build its instance
    /// (its own variant scale applied).
    pub fn scaled_ragdoll(&self, identifier: &str) -> Option<RagdollParams> {
        RagdollBuilds::default().build(self, identifier).cloned()
    }

    /// The species' default animation of a type.
    pub fn animation(&self, identifier: &str, t: AnimationType) -> Option<&AnimationParams> {
        let prefab = self.get(identifier)?;
        let (_, i) = prefab.animations.iter().find(|(at, _)| *at == t)?;
        Some(&self.animations[*i].params)
    }

    /// Requests an animation by file name (e.g. `HumanWalkDivingSuit`) or
    /// the default one, through the cache, like a temporary animation swap
    /// does (§4.2). Errors go to [`CharacterPrefabs::deferred_errors`].
    pub fn request_animation(
        &mut self,
        fs: &dyn CharacterFs,
        identifier: &str,
        t: AnimationType,
        file_name: Option<&str>,
    ) -> Option<&AnimationParams> {
        let s = self.index(identifier)?;
        let mut cx = lookup::Cx::new(fs, self.species.len());
        let mut errors = Vec::new();
        let i = self.resolve_animation(&mut cx, s, t, file_name, None, &mut errors);
        self.deferred_errors.extend(errors);
        Some(&self.animations[i].params)
    }

    /// Loads the animations effects may switch characters to, so a round
    /// never reads files for them. A name a species does not have is left
    /// out (its lookup would fall back to another file).
    pub fn preload_animations(&mut self, fs: &dyn CharacterFs, requests: &[AnimationRequest]) {
        let mut found: HashMap<String, AnimationVariants> = HashMap::default();
        for r in requests {
            let human = ["human".to_owned()];
            let species: &[String] = if r.species.is_empty() {
                &human
            } else {
                &r.species
            };
            for id in species {
                let Some(s) = self.index(id) else { continue };
                let mut cx = lookup::Cx::new(fs, self.species.len());
                let mut errors = Vec::new();
                let i =
                    self.resolve_animation(&mut cx, s, r.kind, Some(&r.file), None, &mut errors);
                self.deferred_errors.extend(errors);
                let a = &self.animations[i];
                let same = a
                    .source
                    .as_deref()
                    .and_then(Path::file_stem)
                    .is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(&r.file));
                if same {
                    found
                        .entry(id.to_lowercase())
                        .or_default()
                        .insert((r.kind, r.file.to_lowercase()), a.params.clone());
                }
            }
        }
        for (id, v) in found {
            self.variants.insert(id, Arc::new(v));
        }
    }

    /// The temporary animations of a species.
    pub fn animation_variants(&self, identifier: &str) -> Arc<AnimationVariants> {
        self.variants
            .get(&identifier.to_lowercase())
            .cloned()
            .unwrap_or_default()
    }

    /// Requests a ragdoll by file name through the cache (§4.1). Errors go to
    /// [`CharacterPrefabs::deferred_errors`].
    pub fn request_ragdoll(
        &mut self,
        fs: &dyn CharacterFs,
        identifier: &str,
        file_name: &str,
    ) -> Option<&RagdollParams> {
        let s = self.index(identifier)?;
        let mut cx = lookup::Cx::new(fs, self.species.len());
        let mut errors = Vec::new();
        let mut pick = self.own_pick(s, s, None);
        pick.file_name = Some(file_name);
        let i = self.select_ragdoll(&mut cx, &pick, &mut errors);
        self.deferred_errors.extend(errors);
        i.map(|i| &self.ragdolls[i].params)
    }
}

/// Merges species `i` with its ancestors (memoised in `merged`).
fn merge_species(
    i: usize,
    active: &[Candidate<'_>],
    files: &[CharacterFile<'_>],
    by_id: &HashMap<String, usize>,
    merged: &mut Vec<Option<Element>>,
    stack: &mut Vec<usize>,
) -> Result<(), String> {
    if merged[i].is_some() {
        return Ok(());
    }
    let c = &active[i];
    let Some(parent_id) = parent_identifier(c.element) else {
        merged[i] = Some(c.element.clone());
        return Ok(());
    };
    if stack.contains(&i) {
        return Err(format!("variant cycle at \"{}\"", c.identifier));
    }
    let Some(&p) = by_id.get(&parent_id.to_lowercase()) else {
        return Err(format!(
            "character \"{}\" is a variant of \"{parent_id}\", which does not exist",
            c.identifier
        ));
    };
    stack.push(i);
    let result = merge_species(p, active, files, by_id, merged, stack);
    stack.pop();
    result?;
    let Some(parent_el) = merged[p].as_ref() else {
        return Err(format!("parent of \"{}\" failed to load", c.identifier));
    };
    let file = &files[c.file];
    let parent_file = &files[active[p].file];
    let pin = (parent_file.package != file.package).then_some(parent_file.package);
    merged[i] = Some(merge_character(parent_el, c.element, pin));
    Ok(())
}

/// Ragdoll instances as the running game mutates them: a variant's scale is
/// applied once per instance, by the first variant character that builds it
/// (§3.3, including the shared-instance edge case).
#[derive(Debug, Default, Clone)]
pub struct RagdollBuilds {
    scaled: HashMap<usize, RagdollParams>,
}

impl RagdollBuilds {
    /// The ragdoll a character of `identifier` is built with now.
    pub fn build<'a>(
        &'a mut self,
        prefabs: &'a CharacterPrefabs,
        identifier: &str,
    ) -> Option<&'a RagdollParams> {
        let prefab = prefabs.get(identifier)?;
        let i = prefab.ragdoll?;
        if let Some(variant) = &prefab.variant {
            self.scaled.entry(i).or_insert_with(|| {
                let mut params = prefabs.ragdolls[i].params.clone();
                params.apply_variant_scale(&variant.scale);
                params
            });
        }
        Some(self.scaled.get(&i).unwrap_or(&prefabs.ragdolls[i].params))
    }
}

/// [`CharacterFs`] over an install: content paths resolve through the
/// owning package and the case-insensitive resolver.
struct InstallFs<'a> {
    selected: &'a [crate::ContentPackage],
    installed: &'a [crate::ContentPackage],
    install_root: &'a Path,
    resolver: &'a abyssal_platform::CaseInsensitiveResolver,
}

impl CharacterFs for InstallFs<'_> {
    fn resolve(&self, package: usize, raw: &str) -> Option<PathBuf> {
        let owner = self.selected.get(package)?;
        let wanted = crate::ContentPath::new(raw)
            .resolve(owner, self.install_root, self.installed)
            .ok()?;
        self.resolver.resolve(&wanted).map(|r| r.path)
    }

    fn list_files(&self, dir: &Path) -> Vec<PathBuf> {
        // `dir` was found through the resolver; listing it is the lookup
        // the original does (§4.1 step 3).
        let Ok(entries) = std::fs::read_dir(dir) else {
            return Vec::new();
        };
        entries
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| p.is_file())
            .collect()
    }

    fn load(&self, path: &Path) -> Result<Document, String> {
        let bytes =
            std::fs::read(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        let mut doc =
            Document::parse_bytes(&bytes).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut packages = self.selected.iter().chain(self.installed);
        let owner = packages.find(|p| p.dir.is_absolute() && path.starts_with(&p.dir));
        if let Some(owner) = owner.filter(|p| p.origin != crate::PackageOrigin::Vanilla) {
            crate::path::expand_folders(&mut doc.root, owner, self.install_root, self.installed);
        }
        Ok(doc)
    }
}

/// Builds the character registry from loaded package files. `selected` are
/// the enabled packages in priority order (core first) and `reports` their
/// loaded files; `installed` is every known package (for `%ModDir:<x>%`).
/// The affliction registry is built from the same reports
/// ([`crate::afflictions::build_from_reports`]); its husk afflictions feed
/// the husk step and it is kept in [`CharacterPrefabs::afflictions`].
pub fn build_from_reports(
    selected: &[crate::ContentPackage],
    reports: &[crate::PackageLoadReport],
    installed: &[crate::ContentPackage],
    install_root: &Path,
    resolver: &abyssal_platform::CaseInsensitiveResolver,
) -> CharacterPrefabs {
    let mut files = Vec::new();
    for report in reports {
        let owner = &selected[report.package];
        for (entry, result) in &report.files {
            if !entry.kind.eq_ignore_ascii_case("character") {
                continue;
            }
            let Ok(loaded) = result else { continue };
            let Some(doc) = &loaded.document else {
                continue;
            };
            files.push(CharacterFile {
                root: &doc.root,
                priority: report.package,
                package: &owner.name,
                file: entry.path.raw().to_owned(),
                path: loaded.path.clone(),
                vanilla: owner.is_core && owner.origin == crate::PackageOrigin::Vanilla,
            });
        }
    }
    let fs = InstallFs {
        selected,
        installed,
        install_root,
        resolver,
    };
    let afflictions = crate::afflictions::build_from_reports(reports);
    let mut out = CharacterPrefabs::build_with_afflictions(&files, &fs, afflictions);
    let mut requests = Vec::new();
    for report in reports {
        for (_, result) in &report.files {
            if let Ok(f) = result
                && let Some(doc) = &f.document
            {
                collect_animation_requests(&doc.root, &mut requests);
            }
        }
    }
    out.preload_animations(&fs, &requests);
    out
}

/// Every `<TriggerAnimation>` below `el`, each once.
fn collect_animation_requests(el: &Element, out: &mut Vec<AnimationRequest>) {
    if el.is("triggeranimation") {
        let file = ["filename", "file", "path"]
            .iter()
            .find_map(|a| el.attr(a))
            .unwrap_or("")
            .trim();
        let kind = AnimationType::parse_name(el.attr("type").unwrap_or(""));
        if let Some(kind) = kind.filter(|_| !file.is_empty()) {
            let r = AnimationRequest {
                kind,
                file: file.to_owned(),
                species: el
                    .attr("expectedspecies")
                    .unwrap_or("")
                    .split(',')
                    .map(|s| s.trim().to_lowercase())
                    .filter(|s| !s.is_empty())
                    .collect(),
            };
            if !out.contains(&r) {
                out.push(r);
            }
        }
    }
    for child in &el.children {
        collect_animation_requests(child, out);
    }
}

#[cfg(test)]
mod tests;
