// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The husk ragdoll step and the husk afflictions it depends on.
//!
//! Rules: `docs/specs/character-params.md` §4.4 (husk ragdolls at spawn).
//! The husk affliction fields this step reads (identifier,
//! `huskedspeciesname`, `targets`) come from the affliction registry
//! (`docs/specs/afflictions.md` §1, §2.2, §2.3).

use crate::afflictions::{AfflictionClass, AfflictionPrefabs};

use super::params::CharacterParams;

/// The part of a husk-class affliction prefab the husk ragdoll step needs
/// (`afflictions.md` §2.3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HuskAffliction {
    /// `identifier`.
    pub identifier: String,
    /// `huskedspeciesname` (default `husk`, the legacy text `[speciesname]`
    /// removed): the suffix of the husk species.
    pub husked_species_name: String,
    /// `targets` (lower-cased); `human` when the attribute is missing.
    pub targets: Vec<String>,
}

impl HuskAffliction {
    /// The husk-class prefabs of an affliction registry, in registry order.
    pub fn from_registry(afflictions: &AfflictionPrefabs) -> Vec<Self> {
        afflictions
            .prefabs
            .iter()
            .filter(|p| p.class == AfflictionClass::Husk)
            .filter_map(|p| {
                let husk = p.husk.as_ref()?;
                Some(Self {
                    identifier: p.identifier.clone(),
                    husked_species_name: husk.husked_species_name.clone(),
                    targets: p.targets.clone(),
                })
            })
            .collect()
    }

    /// The husk afflictions of the `Afflictions` content files of loaded
    /// packages, in registry order (builds the affliction registry).
    pub fn from_reports(reports: &[crate::PackageLoadReport]) -> Vec<Self> {
        Self::from_registry(&crate::afflictions::build_from_reports(reports))
    }
}

/// Whether the husk ragdoll step runs for a character (§4.4 step 1).
pub(super) fn step_applies(params: &CharacterParams) -> bool {
    params.husk && (!params.non_husked_species.trim().is_empty() || params.use_husk_appendage)
}

/// `species` with every occurrence of `part` removed, ignoring case.
fn remove_ignoring_case(species: &str, part: &str) -> String {
    if part.is_empty() {
        return species.to_owned();
    }
    let lower = species.to_lowercase();
    let part = part.to_lowercase();
    // Lower-casing keeps byte offsets for the ASCII identifiers content
    // uses; fall back to no removal if it does not.
    if lower.len() != species.len() {
        return species.to_owned();
    }
    let mut out = String::new();
    let mut rest = 0;
    for (at, _) in lower.match_indices(&part) {
        out.push_str(&species[rest..at]);
        rest = at + part.len();
    }
    out.push_str(&species[rest..]);
    out
}

/// The non-husked species of a husk (§4.4 steps 2–3): `Ok` with the species
/// of the first matching husk affliction, or `Err` with the replacement
/// (`human` for humanoids, `crawler` otherwise) when none matches.
pub(super) fn non_husked_species(
    identifier: &str,
    params: &CharacterParams,
    husks: &[HuskAffliction],
) -> Result<String, String> {
    let written = params.non_husked_species.trim();
    for affliction in husks {
        if affliction.husked_species_name.is_empty() {
            continue;
        }
        let candidate = if written.is_empty() {
            remove_ignoring_case(identifier, &affliction.husked_species_name)
        } else {
            written.to_owned()
        };
        if affliction
            .targets
            .iter()
            .any(|t| t.eq_ignore_ascii_case(&candidate))
        {
            return Ok(candidate);
        }
    }
    Err(if params.humanoid { "human" } else { "crawler" }.to_owned())
}

#[cfg(test)]
mod tests {
    use abyssal_xml::Document;

    use super::*;
    use crate::afflictions::AfflictionFile;

    #[test]
    fn husk_afflictions_come_from_the_registry_in_order() {
        let base = Document::parse(
            r#"<Afflictions>
                <Affliction identifier="burn"/>
                <AfflictionHusk identifier="huskinfection" targets="human, crawler" huskedspeciesname="husk"/>
                <Husk identifier="legacy" huskedspeciesname="[speciesname]zombie"/>
                <CPRSettings/>
            </Afflictions>"#,
        )
        .unwrap();
        let modded = Document::parse(
            r#"<Override><Affliction identifier="LEGACY"/><Husk identifier="x"/></Override>"#,
        )
        .unwrap();
        let registry = AfflictionPrefabs::build(&[
            AfflictionFile {
                root: &base.root,
                priority: 0,
                file: "a.xml".to_owned(),
            },
            AfflictionFile {
                root: &modded.root,
                priority: 1,
                file: "b.xml".to_owned(),
            },
        ]);
        let list = HuskAffliction::from_registry(&registry);
        // The override turned `legacy` into a generic affliction.
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].identifier, "huskinfection");
        assert_eq!(list[0].targets, ["human", "crawler"]);
        assert_eq!(list[1].identifier, "x");
        assert_eq!(list[1].husked_species_name, "husk");
        assert_eq!(list[1].targets, ["human"]);

        let legacy = Document::parse(
            r#"<Afflictions><Husk identifier="y" huskedspeciesname="[speciesname]zombie"/></Afflictions>"#,
        )
        .unwrap();
        let registry = AfflictionPrefabs::build(&[AfflictionFile {
            root: &legacy.root,
            priority: 0,
            file: "c.xml".to_owned(),
        }]);
        assert_eq!(
            HuskAffliction::from_registry(&registry)[0].husked_species_name,
            "zombie"
        );
    }

    #[test]
    fn removal_ignores_case() {
        assert_eq!(remove_ignoring_case("Humanhusk", "husk"), "Human");
        assert_eq!(remove_ignoring_case("HuskCrawlerHUSK", "husk"), "Crawler");
        assert_eq!(remove_ignoring_case("Husk", ""), "Husk");
    }
}
