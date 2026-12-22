// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The texts of a mission prefab: lookups with their fallbacks, before
//! variables are filled in. Rules: `docs/specs/missions.md` §2.5.

use super::prefab::MissionPrefab;

/// Looks up a game text by tag; `None` = the tag does not exist.
pub type Lookup<'a> = &'a dyn Fn(&str) -> Option<String>;

/// A lookup where an empty tag finds nothing.
fn tag(t: Lookup<'_>, key: &str) -> Option<String> {
    if key.is_empty() { None } else { t(key) }
}

impl MissionPrefab {
    fn named(&self, value: &str, prefix: &str, t: Lookup<'_>) -> String {
        let default = || t(&format!("{prefix}.{}", self.text_identifier));
        if value.is_empty() {
            return default().unwrap_or_default();
        }
        t(value)
            .or_else(default)
            .unwrap_or_else(|| value.to_owned())
    }

    /// The display name.
    pub fn display_name(&self, t: Lookup<'_>) -> String {
        self.named(&self.name, "MissionName", t)
    }

    /// The description, variables not replaced.
    pub fn description_text(&self, t: Lookup<'_>) -> String {
        self.named(&self.description, "MissionDescription", t)
    }

    fn result(&self, prefix: &str, value: &str, t: Lookup<'_>) -> Option<String> {
        t(&format!("{prefix}.{}", self.text_identifier))
            .or_else(|| tag(t, value))
            .or_else(|| (!value.is_empty()).then(|| value.to_owned()))
    }

    /// The success message.
    pub fn success_text(&self, t: Lookup<'_>) -> String {
        self.result("MissionSuccess", &self.success_message, t)
            .or_else(|| t("missioncompleted"))
            .unwrap_or_default()
    }

    /// The failure message.
    pub fn failure_text(&self, t: Lookup<'_>) -> String {
        self.result("MissionFailure", &self.failure_message, t)
            .or_else(|| t("missionfailed"))
            .unwrap_or_default()
    }

    /// The message of a mission that neither succeeded nor failed.
    pub fn neutral_text(&self, t: Lookup<'_>) -> Option<String> {
        self.result("MissionResultNeutral", &self.neutral_message, t)
    }

    /// The sonar label.
    pub fn sonar_label_text(&self, t: Lookup<'_>) -> Option<String> {
        let label = &self.sonar_label;
        t(&format!("MissionSonarLabel.{label}"))
            .or_else(|| tag(t, label))
            .or_else(|| t(&format!("MissionSonarLabel.{}", self.text_identifier)))
            .or_else(|| (!label.is_empty()).then(|| label.clone()))
    }

    /// The in-round messages: (header, text) per message index.
    pub fn message_texts(&self, t: Lookup<'_>) -> Vec<(String, String)> {
        let id = &self.text_identifier;
        // The numbered texts, compacted: a missing index is skipped.
        let mut out: Vec<(String, String)> = (0..100)
            .filter_map(|i| {
                let text = t(&format!("MissionMessage{i}.{id}")).filter(|m| !m.is_empty())?;
                let header = t(&format!("MissionHeader{i}.{id}")).unwrap_or_default();
                Some((header, text))
            })
            .collect();
        for (n, m) in self.messages.iter().enumerate() {
            let pick = |prefix: &str, value: &str| {
                t(&format!("{prefix}{n}.{id}"))
                    .or_else(|| tag(t, value))
                    .unwrap_or_else(|| value.to_owned())
            };
            let pair = (
                pick("MissionHeader", &m.header),
                pick("MissionMessage", &m.text),
            );
            match out.get_mut(n) {
                Some(slot) => *slot = pair,
                None => out.push(pair),
            }
        }
        out
    }

    /// The name with the line of its package (§2.5 last item): prefabs from
    /// outside the vanilla package get `[package]` in the accent colour on a
    /// second line.
    pub fn name_with_package(&self, t: Lookup<'_>) -> String {
        let name = self.display_name(t);
        if self.package.vanilla {
            return name;
        }
        format!(
            "{name}\n‖color:{}‖[{}]‖color:end‖",
            self.package.accent_color, self.package.name
        )
    }
}
