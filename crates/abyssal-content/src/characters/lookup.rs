// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Finding and caching ragdoll and animation files.
//!
//! Rules: `docs/specs/character-params.md` §3.2 (ragdoll inheritance), §3.4
//! (animation inheritance), §4.1 (ragdoll files), §4.2 (animation files),
//! §4.3 (caches keyed by species and file key) and the ragdoll lookup of the
//! husk step (§4.4 step 4).

use abyssal_core::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use abyssal_xml::{Document, Element};

use super::animation::{AnimationParams, AnimationType};
use super::ragdoll::RagdollParams;
use super::{AnimationInstance, CharacterFs, CharacterPrefabs, RagdollInstance, unwrap_override};

/// Errors with the package index they belong to.
type Errors = Vec<(usize, String)>;

/// Lookup state for one build or request: file access, parsed documents
/// (folders are scanned once per type, §4.2 step 3) and the memo of
/// resolved default ragdolls.
pub(super) struct Cx<'a> {
    fs: &'a dyn CharacterFs,
    docs: HashMap<PathBuf, Result<Rc<Document>, String>>,
    default_ragdoll: Vec<Option<Option<usize>>>,
}

impl<'a> Cx<'a> {
    pub(super) fn new(fs: &'a dyn CharacterFs, species: usize) -> Self {
        Self {
            fs,
            docs: HashMap::default(),
            default_ragdoll: vec![None; species],
        }
    }

    fn load(&mut self, path: &Path) -> Result<Rc<Document>, String> {
        let fs = self.fs;
        self.docs
            .entry(path.to_path_buf())
            .or_insert_with(|| fs.load(path).map(Rc::new))
            .clone()
    }

    /// Loads the file at a content path of a package.
    pub(super) fn load_content(
        &mut self,
        package: usize,
        raw: &str,
    ) -> Result<Rc<Document>, String> {
        let raw = raw.to_owned();
        self.load_target(&Target::Content { raw, package })
            .map(|(_, d)| d)
    }

    /// Loads a target, returning the real path and the document.
    fn load_target(&mut self, target: &Target) -> Result<(PathBuf, Rc<Document>), String> {
        let path = match target {
            Target::Real(p) => p.clone(),
            Target::Content { raw, package } => self
                .fs
                .resolve(*package, raw)
                .ok_or_else(|| format!("file not found: {raw}"))?,
        };
        let doc = self.load(&path)?;
        Ok((path, doc))
    }

    /// Files of a folder sorted by full path, ordinal ignoring case.
    fn sorted_files(&self, dir: &Path) -> Vec<PathBuf> {
        let mut files = self.fs.list_files(dir);
        files.sort_by_cached_key(|p| p.to_string_lossy().to_uppercase());
        files
    }
}

/// A file to load: found in a folder, or a content path to resolve.
enum Target {
    Real(PathBuf),
    Content { raw: String, package: usize },
}

impl Target {
    fn describe(&self) -> String {
        match self {
            Self::Real(p) => p.display().to_string(),
            Self::Content { raw, .. } => raw.clone(),
        }
    }
}

/// One ragdoll selection (§4.1).
pub(super) struct RagdollPick<'p> {
    /// The character being built: its package resolves an explicit path and
    /// owns the errors; it decides the failure handling of §4.1 step 5.
    pub owner: usize,
    /// Cache species (first part of the cache key).
    pub species: String,
    /// The species whose folder is searched; `None` when no prefab of that
    /// name exists (empty folder, §4.1).
    pub ragdoll_species: Option<usize>,
    /// Name the default file name is built from.
    pub ragdoll_name: String,
    /// A requested file name.
    pub file_name: Option<&'p str>,
    /// An explicit content path.
    pub path: Option<&'p str>,
}

/// `path`, else `file`, of a `ragdolls`/`ragdoll` element, if not empty.
fn explicit_path(el: &Element) -> Option<&str> {
    el.attr("path")
        .or_else(|| el.attr("file"))
        .map(str::trim)
        .filter(|p| !p.is_empty())
}

/// `<Species>` with the first character upper-cased, the rest as written.
pub(super) fn capitalized(species: &str) -> String {
    let mut chars = species.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// Default ragdoll file name of a species (§4.1).
pub(super) fn default_ragdoll_name(species: &str) -> String {
    format!("{}DefaultRagdoll", capitalized(species))
}

/// Whether a `folder` attribute means the default folder.
fn is_default_folder(value: Option<&str>) -> bool {
    value
        .map(str::trim)
        .is_none_or(|f| f.is_empty() || f.eq_ignore_ascii_case("default"))
}

fn join(folder: &str, name: &str) -> String {
    format!("{}/{name}", folder.trim_end_matches(['/', '\\']))
}

fn stem(path: &Path) -> String {
    path.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Which parameter folder a lookup wants.
#[derive(Clone, Copy)]
enum FolderKind {
    Ragdolls,
    Animations,
}

impl CharacterPrefabs {
    /// The folder of species `x` (§4.1, §4.2) as a content path and the
    /// package it resolves in.
    fn folder_of(&self, x: usize, kind: FolderKind) -> (String, usize) {
        let prefab = &self.species[x];
        let el = &prefab.element;
        let (child, default) = match kind {
            FolderKind::Ragdolls => (
                el.child("ragdolls").or_else(|| el.child("ragdoll")),
                "Ragdolls",
            ),
            FolderKind::Animations => (el.child("animations"), "Animations"),
        };
        let folder = child.and_then(|c| c.attr("folder"));
        let raw = if is_default_folder(folder) {
            let file = prefab.file.replace('\\', "/");
            let dir = file.rsplit_once('/').map_or("", |(d, _)| d);
            join(dir, default)
        } else {
            folder.unwrap_or("").trim().to_owned()
        };
        (raw, prefab.priority)
    }

    /// A selection for species `s` from ragdoll species `rs`, built by `s`.
    pub(super) fn own_pick<'p>(
        &self,
        s: usize,
        rs: usize,
        path: Option<&'p str>,
    ) -> RagdollPick<'p> {
        RagdollPick {
            owner: s,
            species: self.species[s].identifier.clone(),
            ragdoll_species: Some(rs),
            ragdoll_name: self.species[rs].identifier.clone(),
            file_name: None,
            path,
        }
    }

    /// The default ragdoll of species `s` (§3.2), memoised per build.
    pub(super) fn resolve_ragdoll(
        &mut self,
        cx: &mut Cx<'_>,
        s: usize,
        errors: &mut Errors,
    ) -> Option<usize> {
        if let Some(done) = cx.default_ragdoll[s] {
            return done;
        }
        // Guards against re-entry through the fallback ragdoll.
        cx.default_ragdoll[s] = Some(None);
        let prefab = &self.species[s];
        let is_variant = prefab.parent.is_some();
        let own = &prefab.own;
        let child = own.child("ragdolls").or_else(|| own.child("ragdoll"));
        let result = match child {
            Some(c) => {
                let path = explicit_path(c).map(str::to_owned);
                let rs = if path.is_none() && is_variant && is_default_folder(c.attr("folder")) {
                    self.chain_root(s)
                } else {
                    s
                };
                let pick = self.own_pick(s, rs, path.as_deref());
                self.select_ragdoll(cx, &pick, errors)
            }
            None => {
                let parent = prefab.parent.as_deref().and_then(|p| self.index(p));
                match parent {
                    // The variant shares its parent's cached instance.
                    Some(p) => self.resolve_ragdoll(cx, p, errors),
                    None => {
                        let pick = self.own_pick(s, s, None);
                        self.select_ragdoll(cx, &pick, errors)
                    }
                }
            }
        };
        cx.default_ragdoll[s] = Some(result);
        result
    }

    /// The husk ragdoll step (§4.4 step 4) for the non-variant husk `s`:
    /// the default lookup with species and ragdoll species `lookup` and the
    /// husk's own element. The result is cached under `lookup`, so a husk
    /// whose lookup name is an existing species shares that species'
    /// instance.
    pub(super) fn husk_ragdoll(
        &mut self,
        cx: &mut Cx<'_>,
        s: usize,
        lookup: &str,
        errors: &mut Errors,
    ) -> Option<usize> {
        let n = self.index(lookup);
        let name = n.map_or_else(|| lookup.to_owned(), |n| self.species[n].identifier.clone());
        let own = &self.species[s].own;
        let path = own
            .child("ragdolls")
            .or_else(|| own.child("ragdoll"))
            .and_then(explicit_path)
            .map(str::to_owned);
        let pick = RagdollPick {
            owner: s,
            species: name.clone(),
            ragdoll_species: n,
            ragdoll_name: name,
            file_name: None,
            path: path.as_deref(),
        };
        self.select_ragdoll(cx, &pick, errors)
    }

    /// Selects and loads a ragdoll (§4.1), through the cache.
    pub(super) fn select_ragdoll(
        &mut self,
        cx: &mut Cx<'_>,
        pick: &RagdollPick<'_>,
        errors: &mut Errors,
    ) -> Option<usize> {
        let owner = &self.species[pick.owner];
        let who = owner.identifier.clone();
        let priority = owner.priority;
        let default_name = default_ragdoll_name(&pick.ragdoll_name);
        let key = pick
            .file_name
            .or(pick.path)
            .unwrap_or(&default_name)
            .to_lowercase();
        let cache_key = (pick.species.to_lowercase(), key);
        if let Some(&i) = self.ragdoll_keys.get(&cache_key) {
            return Some(i);
        }
        let mut err = |e: String| errors.push((priority, format!("{who}: {e}")));
        let mut loaded = None;
        if let Some(path) = pick.path {
            let target = Target::Content {
                raw: path.to_owned(),
                package: priority,
            };
            match cx.load_target(&target) {
                Ok(found) => loaded = Some(found),
                Err(e) => err(format!("cannot load ragdoll {path}: {e}")),
            }
        }
        let target = if loaded.is_none() {
            let target = match pick.ragdoll_species {
                Some(rs) => self.ragdoll_target(cx, rs, pick.file_name, &default_name, &mut err),
                None => {
                    // No prefab: an empty folder, so only the default name.
                    err(format!(
                        "species \"{}\" not found; it has no ragdoll folder",
                        pick.ragdoll_name
                    ));
                    Target::Content {
                        raw: format!("{default_name}.xml"),
                        package: priority,
                    }
                }
            };
            match cx.load_target(&target) {
                Ok(found) => loaded = Some(found),
                Err(e) => err(format!("cannot load ragdoll {}: {e}", target.describe())),
            }
            Some(target)
        } else {
            None
        };
        if let Some((source, doc)) = loaded {
            let root = unwrap_override(&doc.root).map_or(&doc.root, |(el, _)| el);
            let mut value_errors = Vec::new();
            let params = RagdollParams::read(root, &mut value_errors);
            for e in value_errors {
                err(format!("{}: {e}", source.display()));
            }
            return Some(self.push_ragdoll(cache_key, source, false, params));
        }
        let owner = &self.species[pick.owner];
        let parent_vanilla = owner
            .parent
            .as_deref()
            .and_then(|p| self.get(p))
            .is_none_or(|p| p.vanilla);
        if owner.vanilla && parent_vanilla {
            err(format!(
                "vanilla ragdoll {} failed to load (the original crashes here); the species cannot be spawned",
                target.map_or_else(String::new, |t| t.describe())
            ));
            return None;
        }
        let fallback = if owner.params.humanoid {
            "human"
        } else {
            "crawler"
        };
        err(format!("using the {fallback} ragdoll instead"));
        let failing = self.index(&pick.species);
        let fb = self
            .index(fallback)
            .filter(|&f| f != pick.owner && Some(f) != failing)?;
        let fb_instance = self.resolve_ragdoll(cx, fb, errors)?;
        let inst = &self.ragdolls[fb_instance];
        let (source, params) = (inst.source.clone(), inst.params.clone());
        Some(self.push_ragdoll(cache_key, source, true, params))
    }

    /// Where the ragdoll file of species `rs` is (§4.1 step 3).
    fn ragdoll_target(
        &self,
        cx: &mut Cx<'_>,
        rs: usize,
        file_name: Option<&str>,
        default_name: &str,
        err: &mut impl FnMut(String),
    ) -> Target {
        let (folder, package) = self.folder_of(rs, FolderKind::Ragdolls);
        let default_path = Target::Content {
            raw: join(&folder, &format!("{default_name}.xml")),
            package,
        };
        let Some(dir) = cx.fs.resolve(package, &folder) else {
            err(format!("ragdoll folder {folder} not found"));
            return default_path;
        };
        let files = cx.sorted_files(&dir);
        if files.is_empty() {
            err(format!("no ragdoll files in {folder}"));
            return default_path;
        }
        match file_name {
            None => {
                let wanted = default_name.to_uppercase();
                let found = files
                    .iter()
                    .find(|p| p.to_string_lossy().to_uppercase().contains(&wanted))
                    .unwrap_or(&files[0]);
                Target::Real(found.clone())
            }
            Some(name) => match files.iter().find(|p| stem(p).eq_ignore_ascii_case(name)) {
                Some(found) => Target::Real(found.clone()),
                None => {
                    err(format!("ragdoll file {name} not found in {folder}"));
                    default_path
                }
            },
        }
    }

    fn push_ragdoll(
        &mut self,
        (species, key): (String, String),
        source: PathBuf,
        fallback: bool,
        params: RagdollParams,
    ) -> usize {
        let i = self.ragdolls.len();
        self.ragdolls.push(RagdollInstance {
            species: species.clone(),
            key: key.clone(),
            source,
            fallback,
            params,
        });
        self.ragdoll_keys.insert((species, key), i);
        i
    }

    /// Selects and loads an animation of type `t` for species `s` (§3.4,
    /// §4.2), through the cache. Always returns an instance: on failure an
    /// unloaded one.
    pub(super) fn resolve_animation(
        &mut self,
        cx: &mut Cx<'_>,
        s: usize,
        t: AnimationType,
        file_name: Option<&str>,
        path: Option<&str>,
        errors: &mut Errors,
    ) -> usize {
        let prefab = &self.species[s];
        let species = prefab.identifier.clone();
        let priority = prefab.priority;
        let humanoid = prefab.params.humanoid;
        let root = self.chain_root(s);
        let a = if prefab.parent.is_some()
            && is_default_folder(
                prefab
                    .own
                    .child("animations")
                    .and_then(|c| c.attr("folder")),
            ) {
            root
        } else {
            s
        };
        let default_name = format!("{}{}", capitalized(&self.species[a].identifier), t.name());
        let key = file_name.or(path).unwrap_or(&default_name).to_lowercase();
        let cache_key = (species.to_lowercase(), key);
        if let Some(&i) = self.animation_keys.get(&cache_key)
            && self.animations[i].params.requested == t
        {
            return i;
        }
        let mut err = |e: String| errors.push((priority, format!("{species}: {e}")));
        let can_walk = self.species[s]
            .ragdoll
            .is_none_or(|r| self.ragdolls[r].params.can_walk);
        let allowed = match t {
            AnimationType::NotDefined => false,
            AnimationType::Crouch => humanoid,
            AnimationType::Walk | AnimationType::Run => humanoid || can_walk,
            AnimationType::SwimSlow | AnimationType::SwimFast => true,
        };
        if !allowed {
            err(format!("the character has no {} animation", t.name()));
            return self.push_animation(cache_key, None, AnimationParams::unloaded(t, humanoid));
        }

        let mut chosen: Option<(PathBuf, Rc<Document>)> = None;
        if let Some(path) = path {
            let target = Target::Content {
                raw: path.to_owned(),
                package: priority,
            };
            match cx.load_target(&target) {
                Ok((p, doc)) if AnimationType::of_root(root_of(&doc)) == t => {
                    chosen = Some((p, doc));
                }
                Ok(_) => err(format!("animation {path} is not of type {}", t.name())),
                Err(e) => err(format!("cannot load animation {path}: {e}")),
            }
        }
        if chosen.is_none() {
            chosen = self.animation_in_folder(cx, a, t, file_name, &default_name, &mut err);
        }
        let loaded = match chosen {
            Some(found) => Ok(found),
            None => {
                let (folder, package) = self.folder_of(root, FolderKind::Animations);
                let name = format!(
                    "{}{}.xml",
                    capitalized(&self.species[root].identifier),
                    t.name()
                );
                let target = Target::Content {
                    raw: join(&folder, &name),
                    package,
                };
                cx.load_target(&target)
                    .map_err(|e| format!("cannot load animation {}: {e}", target.describe()))
            }
        };
        match loaded {
            Ok((source, doc)) => {
                let mut value_errors = Vec::new();
                let params = AnimationParams::read(root_of(&doc), t, humanoid, &mut value_errors);
                for e in value_errors {
                    err(format!("{}: {e}", source.display()));
                }
                self.push_animation(cache_key, Some(source), params)
            }
            Err(e) => {
                err(e);
                self.push_animation(cache_key, None, AnimationParams::unloaded(t, humanoid))
            }
        }
    }

    /// §4.2 step 3: the file of type `t` in the animation folder of `a`.
    fn animation_in_folder(
        &self,
        cx: &mut Cx<'_>,
        a: usize,
        t: AnimationType,
        file_name: Option<&str>,
        default_name: &str,
        err: &mut impl FnMut(String),
    ) -> Option<(PathBuf, Rc<Document>)> {
        let (folder, package) = self.folder_of(a, FolderKind::Animations);
        let Some(dir) = cx.fs.resolve(package, &folder) else {
            err(format!("animation folder {folder} not found"));
            return None;
        };
        let mut matching = Vec::new();
        for file in cx.sorted_files(&dir) {
            match cx.load(&file) {
                Ok(doc) if AnimationType::of_root(root_of(&doc)) == t => matching.push((file, doc)),
                Ok(_) => {}
                Err(e) => err(format!("cannot load animation file: {e}")),
            }
        }
        if matching.is_empty() {
            err(format!("no {} animation in {folder}", t.name()));
            return None;
        }
        let wanted = file_name.unwrap_or(default_name);
        match matching
            .iter()
            .position(|(p, _)| stem(p).eq_ignore_ascii_case(wanted))
        {
            Some(i) => Some(matching.swap_remove(i)),
            None => {
                if let Some(name) = file_name {
                    err(format!("animation file {name} not found in {folder}"));
                }
                Some(matching.swap_remove(0))
            }
        }
    }

    fn push_animation(
        &mut self,
        (species, key): (String, String),
        source: Option<PathBuf>,
        params: AnimationParams,
    ) -> usize {
        let i = self.animations.len();
        self.animations.push(AnimationInstance {
            species: species.clone(),
            key: key.clone(),
            source,
            params,
        });
        self.animation_keys.insert((species, key), i);
        i
    }
}

/// The real root of a parameter file: `override`'s first child if wrapped.
fn root_of(doc: &Document) -> &Element {
    unwrap_override(&doc.root).map_or(&doc.root, |(el, _)| el)
}
