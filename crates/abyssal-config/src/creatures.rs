// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Which creatures the player has met and killed, over all campaigns. The
//! original keeps them in `creature_metrics.xml` in its own folder; Abyssal
//! has a file of the same form beside its settings, which starts as a copy
//! of what the original knows.
//!
//! Rules: `docs/specs/save-format.md` §5.8.1.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use abyssal_xml::{Document, Element, RawDocument, RawElement};

/// File name, the original's.
pub const FILE_NAME: &str = "creature_metrics.xml";

/// Species identifiers in lower case.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CreatureMetrics {
    /// `UnlockAll`: every creature is open in the character editor.
    pub unlock_all: bool,
    /// Open in the character editor.
    pub unlocked: BTreeSet<String>,
    /// Met.
    pub encountered: BTreeSet<String>,
    /// Killed.
    pub killed: BTreeSet<String>,
}

fn list(el: &Element, name: &str) -> BTreeSet<String> {
    let text = el.attr(name).unwrap_or_default().to_lowercase();
    let all = text.split(',').map(str::trim).filter(|s| !s.is_empty());
    all.map(str::to_owned).collect()
}

impl CreatureMetrics {
    fn parse(bytes: &[u8]) -> Option<Self> {
        let root = Document::parse_bytes(bytes).ok()?.root;
        let mut out = Self {
            unlock_all: root
                .attr("UnlockAll")
                .is_some_and(|v| v.trim().eq_ignore_ascii_case("true")),
            unlocked: list(&root, "Unlocked"),
            encountered: list(&root, "Encountered"),
            killed: list(&root, "Killed"),
        };
        out.complete();
        Some(out)
    }

    /// Whoever was killed was met, and whoever was met is unlocked.
    fn complete(&mut self) {
        self.encountered.extend(self.killed.iter().cloned());
        self.unlocked.extend(self.encountered.iter().cloned());
    }

    /// The file beside the settings file.
    pub fn path_beside(settings: &Path) -> PathBuf {
        settings.with_file_name(FILE_NAME)
    }

    /// Reads our file; without one, that of the original.
    pub fn load(path: &Path, install_root: &Path) -> Self {
        [path, &install_root.join(FILE_NAME)]
            .into_iter()
            .find_map(|p| {
                let bytes = std::fs::read(p).ok()?;
                let read = Self::parse(&bytes);
                if read.is_none() {
                    tracing::warn!("cannot read {}", p.display());
                }
                read
            })
            .unwrap_or_default()
    }

    /// Adds species; true when any of them is new.
    pub fn add(
        &mut self,
        encountered: impl IntoIterator<Item = String>,
        killed: impl IntoIterator<Item = String>,
    ) -> bool {
        let before = self.clone();
        let lower = |s: String| s.to_lowercase();
        self.encountered.extend(encountered.into_iter().map(lower));
        self.killed.extend(killed.into_iter().map(lower));
        self.complete();
        *self != before
    }

    /// Writes the file, creating its folder.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let mut root = RawElement::new("CreatureMetrics");
        let text = |s: &BTreeSet<String>| s.iter().cloned().collect::<Vec<_>>().join(",");
        root.set_attr("UnlockAll", if self.unlock_all { "true" } else { "false" });
        root.set_attr("Unlocked", text(&self.unlocked));
        root.set_attr("Encountered", text(&self.encountered));
        root.set_attr("Killed", text(&self.killed));
        let tmp = path.with_extension("xml.tmp");
        std::fs::write(&tmp, RawDocument::bare(root).to_bytes())?;
        std::fs::rename(&tmp, path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_met_is_remembered() {
        let name = format!("abyssal-creatures-{}", std::process::id());
        let dir = std::env::temp_dir().join(name);
        let install = dir.join("game");
        std::fs::create_dir_all(&install).expect("folder");
        let original = r#"<CreatureMetrics UnlockAll="false" Unlocked="Crawler" Encountered="" Killed="Mudraptor" />"#;
        std::fs::write(install.join(FILE_NAME), original).expect("file");
        let ours = CreatureMetrics::path_beside(&dir.join("config/settings.toml"));
        let mut m = CreatureMetrics::load(&ours, &install);
        assert!(m.encountered.contains("mudraptor") && m.unlocked.contains("crawler"));
        assert!(!m.add(["mudraptor".to_owned()], []), "nothing new");
        assert!(m.add([], ["Moloch".to_owned()]));
        m.save(&ours).expect("saved");
        let again = CreatureMetrics::load(&ours, &install);
        assert_eq!(again, m);
        assert!(again.encountered.contains("moloch"));
        let text = std::fs::read_to_string(install.join(FILE_NAME)).expect("file");
        assert_eq!(text, original, "the install is not touched");
        std::fs::remove_dir_all(&dir).expect("clean");
    }
}
