// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Building the crew content (jobs, skill settings, personality traits and
//! the species' name tables) from loaded packages.
//! Rules: docs/specs/character-info.md §3.1, §4.4, §5.3, §5.5.

use abyssal_core::collections::HashMap;
use std::path::{Path, PathBuf};

use abyssal_xml::{Document, Element};

use super::names::{NameTable, SpeciesNames};
use super::settings::{SkillSettings, settings_element};
use super::traits::PersonalityTraits;
use super::{JobPrefabs, JobsFile};
use crate::characters::CharacterPrefabs;
use crate::characters::appearance::HeadLooks;

/// The vanilla names table, the fallback of legacy name files (§5.3).
pub const VANILLA_NAMES: &str = "Content/Characters/Human/names.xml";

/// Everything character infos are made from.
#[derive(Debug, Clone, Default)]
pub struct CrewContent {
    /// Job prefabs.
    pub jobs: JobPrefabs,
    /// Skill settings (code defaults without a file).
    pub skill_settings: SkillSettings,
    /// Personality traits by numeric id.
    pub traits: PersonalityTraits,
    /// Name sources by lower-cased species identifier.
    pub names: HashMap<String, SpeciesNames>,
    /// Talents and talent trees.
    pub talents: std::sync::Arc<crate::talents::TalentContent>,
    /// What a crew can be told to do.
    pub orders: std::sync::Arc<crate::orders::OrderPrefabs>,
    /// What bots talk about.
    pub conversations: std::sync::Arc<crate::conversations::Conversations>,
    /// What the crews of a lobby round can have from the start.
    pub perks: std::sync::Arc<crate::perks::Perks>,
    /// Content errors: (package index, message), jobs' included.
    pub errors: Vec<(usize, String)>,
}

impl CrewContent {
    /// The names of a species.
    pub fn names(&self, species: &str) -> Option<&SpeciesNames> {
        self.names.get(&species.to_lowercase())
    }

    /// Builds the collections from file roots (tests and
    /// [`build_from_reports`]). Name tables are added separately.
    pub fn build(
        jobs: &[JobsFile<'_>],
        settings: &[(&Element, usize)],
        traits: &[(&Element, usize)],
    ) -> Self {
        let jobs = JobPrefabs::build(jobs);
        let mut errors = jobs.errors.clone();
        // Skill settings: one prefab; the override from the highest
        // priority package wins, else the base (content-packages.md §5.2).
        let mut chosen: Option<(&Element, usize, bool)> = None;
        for &(root, package) in settings {
            let Some((el, is_override)) = settings_element(root) else {
                errors.push((
                    package,
                    "skill settings file without a SkillSettings element".to_owned(),
                ));
                continue;
            };
            chosen = match chosen {
                None => Some((el, package, is_override)),
                Some(c) if is_override && (!c.2 || package < c.1) => Some((el, package, true)),
                Some(c) if !is_override && !c.2 => {
                    errors.push((
                        package,
                        "skill settings already exist; try overriding".to_owned(),
                    ));
                    Some(c)
                }
                Some(c) => Some(c),
            };
        }
        let skill_settings = chosen.map_or_else(SkillSettings::default, |(el, package, _)| {
            let mut e = Vec::new();
            let s = SkillSettings::read(el, &mut e);
            errors.extend(e.into_iter().map(|m| (package, m)));
            s
        });
        let mut elements = Vec::new();
        let mut owners = Vec::new();
        for &(root, package) in traits {
            for el in PersonalityTraits::elements(root) {
                elements.push(el);
                owners.push(package);
            }
        }
        let mut e = Vec::new();
        let traits = PersonalityTraits::build(&elements, &mut e);
        errors.extend(
            e.into_iter()
                .map(|m| (owners.first().copied().unwrap_or(0), m)),
        );
        Self {
            jobs,
            skill_settings,
            traits,
            names: HashMap::default(),
            talents: Default::default(),
            orders: Default::default(),
            conversations: Default::default(),
            perks: Default::default(),
            errors,
        }
    }

    /// Reads the name source of every species with character info and
    /// specifier tags (§5.3 steps 1–3). `resolve(package, raw)` finds a
    /// content path of a package; `read` loads a file's text.
    pub fn add_names(
        &mut self,
        characters: &CharacterPrefabs,
        resolve: &dyn Fn(usize, &str) -> Option<PathBuf>,
        vanilla: Option<&Path>,
        read: &dyn Fn(&Path) -> Result<String, String>,
    ) {
        let load_table = |path: &Path| -> Result<NameTable, String> {
            let text = read(path)?;
            let doc = Document::parse(&text).map_err(|e| format!("{}: {e}", path.display()))?;
            Ok(NameTable::read(&doc.root))
        };
        let mut vanilla_table: Option<Option<NameTable>> = None;
        for prefab in &characters.species {
            if !prefab.has_character_info || !super::info::has_specifier_tags(&prefab.element) {
                continue;
            }
            let el = &prefab.element;
            let package = prefab.priority;
            if let Some(names) = el.child("names") {
                let path = names.attr("path").unwrap_or("").trim();
                if !path.is_empty() {
                    match resolve(package, path)
                        .ok_or_else(|| format!("names file {path:?} not found"))
                        .and_then(|p| load_table(&p))
                    {
                        Ok(t) => {
                            self.names
                                .insert(prefab.identifier.to_lowercase(), SpeciesNames::Table(t));
                        }
                        Err(e) => self
                            .errors
                            .push((package, format!("{}: {e}", prefab.identifier))),
                    }
                    continue;
                }
            }
            let Some(legacy) = el.child("name") else {
                continue;
            };
            let Some(looks) = HeadLooks::read(el) else {
                continue;
            };
            let first = legacy.attr("firstname").unwrap_or("").trim();
            let last = legacy.attr("lastname").unwrap_or("").trim();
            let mut tables = Vec::new();
            for preset in &looks.presets {
                let file = |raw: &str| -> Option<String> {
                    if raw.is_empty() {
                        return None;
                    }
                    let p = resolve(package, &looks.replace_vars(raw, preset))?;
                    read(&p).ok()
                };
                match (file(first), file(last)) {
                    (Some(f), Some(l)) => tables.push(NameTable::legacy(&f, &l)),
                    _ => {
                        let v = vanilla_table
                            .get_or_insert_with(|| vanilla.and_then(|p| load_table(p).ok()));
                        tables.push(v.clone().unwrap_or_default());
                    }
                }
            }
            self.names.insert(
                prefab.identifier.to_lowercase(),
                SpeciesNames::PerPreset(tables),
            );
        }
    }
}

/// Builds the crew content from loaded package files. `selected` are the
/// enabled packages in priority order and `reports` their loaded files;
/// `installed` every known package (for `%ModDir:<x>%`).
pub fn build_from_reports(
    selected: &[crate::ContentPackage],
    reports: &[crate::PackageLoadReport],
    installed: &[crate::ContentPackage],
    install_root: &Path,
    resolver: &abyssal_platform::CaseInsensitiveResolver,
    characters: &CharacterPrefabs,
) -> CrewContent {
    let mut jobs = Vec::new();
    let mut settings = Vec::new();
    let mut traits = Vec::new();
    let mut orders = crate::orders::OrderPrefabs::default();
    let mut conversations = crate::conversations::Conversations::default();
    for report in reports {
        for (entry, result) in &report.files {
            let Ok(loaded) = result else { continue };
            let Some(doc) = &loaded.document else {
                continue;
            };
            let kind = entry.kind.to_ascii_lowercase();
            match kind.as_str() {
                "jobs" => jobs.push(JobsFile {
                    root: &doc.root,
                    package: report.package,
                }),
                "skillsettings" => settings.push((&doc.root, report.package)),
                "npcpersonalitytraits" => traits.push((&doc.root, report.package)),
                "orders" => orders.add_file(&doc.root),
                "npcconversations" => conversations.add_file(&doc.root),
                _ => {}
            }
        }
    }
    let mut out = CrewContent::build(&jobs, &settings, &traits);
    let resolve = |package: usize, raw: &str| -> Option<PathBuf> {
        let owner = selected.get(package)?;
        let wanted = crate::ContentPath::new(raw)
            .resolve(owner, install_root, installed)
            .ok()?;
        resolver.resolve(&wanted).map(|r| r.path)
    };
    let vanilla = resolver
        .resolve(&install_root.join(VANILLA_NAMES))
        .map(|r| r.path);
    let read = |p: &Path| -> Result<String, String> {
        let bytes = std::fs::read(p).map_err(|e| format!("cannot read {}: {e}", p.display()))?;
        Ok(String::from_utf8_lossy(&bytes)
            .trim_start_matches('\u{feff}')
            .to_owned())
    };
    out.add_names(characters, &resolve, vanilla.as_deref(), &read);
    out.talents = std::sync::Arc::new(crate::talents::build_from_reports(reports));
    out.orders = std::sync::Arc::new(orders);
    out.conversations = std::sync::Arc::new(conversations);
    out.perks = std::sync::Arc::new(crate::perks::build_from_reports(reports));
    out
}
