// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The rules of karma as sets with names: the file they are kept in, and choosing one.
//!
//! Rules: `docs/specs/net-admin.md` §6.4. The rules are settings like the others and travel with
//! them; what they mean is in the parent module.

use std::path::Path;

use abyssal_xml::Document;
use abyssal_xml::lossless::{RawDocument, RawElement};

use crate::server_settings::{ServerSettings, Setting, Value};

/// The file, in the game's `Data` folder and beside the server's own settings.
pub const FILE_NAME: &str = "karmasettings.xml";
/// The set a player changes.
pub const CUSTOM: &str = "custom";

/// A set of rules.
#[derive(Debug, Clone, PartialEq)]
pub struct KarmaPreset {
    /// Its name, in lower case.
    pub name: String,
    /// The rules in it.
    pub values: Vec<(Setting, Value)>,
}

/// All sets.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct KarmaPresets(Vec<KarmaPreset>);

impl KarmaPresets {
    /// Reads the sets from files; those of a later one replace earlier ones of the same name.
    /// A file that is not there does not matter.
    #[must_use]
    pub fn read<P: AsRef<Path>>(files: impl IntoIterator<Item = P>) -> Self {
        let mut all = Self::default();
        for file in files {
            let file = file.as_ref();
            let Ok(bytes) = std::fs::read(file) else {
                continue;
            };
            match Document::parse_bytes(&bytes) {
                Ok(doc) => all.add(&doc.root),
                Err(e) => tracing::error!("{}: {e}", file.display()),
            }
        }
        all
    }

    /// Adds the sets of a file.
    pub fn add(&mut self, root: &abyssal_xml::Element) {
        for e in &root.children {
            let name = e.attr("name").unwrap_or_default().trim().to_lowercase();
            if name.is_empty() {
                continue;
            }
            // What a set does not say is as usual.
            let usual = ServerSettings::default();
            let value = |s: Setting| {
                let read = e.attr(s.name()).and_then(|t| Value::parse(s.kind(), t));
                (s, read.unwrap_or_else(|| usual.get(s).clone()))
            };
            let values = Setting::karma().map(value).collect();
            match self.0.iter_mut().find(|p| p.name == name) {
                Some(old) => old.values = values,
                None => self.0.push(KarmaPreset { name, values }),
            }
        }
    }

    /// All of them, in the order of the files.
    pub fn iter(&self) -> impl Iterator<Item = &KarmaPreset> {
        self.0.iter()
    }

    /// The set with this name, or the player's.
    #[must_use]
    pub fn find(&self, name: &str) -> Option<&KarmaPreset> {
        let of = |name: &str| self.0.iter().find(|p| p.name.eq_ignore_ascii_case(name));
        of(name).or_else(|| of(CUSTOM))
    }

    /// Takes over the rules of the set that is chosen in the settings.
    pub fn apply(&self, settings: &mut ServerSettings) {
        let Some(preset) = self.find(settings.text(Setting::KarmaPreset)) else {
            return;
        };
        for (setting, value) in &preset.values {
            settings.set(*setting, value.clone());
        }
    }

    /// Keeps the rules in the settings as the player's own set.
    pub fn keep_custom(&mut self, settings: &ServerSettings) {
        let values: Vec<_> = { Setting::karma() }
            .map(|s| (s, settings.get(s).clone()))
            .collect();
        match self.0.iter_mut().find(|p| p.name == CUSTOM) {
            Some(own) => own.values = values,
            None => self.0.push(KarmaPreset {
                name: CUSTOM.to_owned(),
                values,
            }),
        }
    }

    /// Writes the player's own set.
    pub fn save_custom(&self, path: &Path) -> std::io::Result<()> {
        let Some(own) = self.0.iter().find(|p| p.name == CUSTOM) else {
            return Ok(());
        };
        let mut preset = RawElement::new("Preset");
        preset.set_attr("name", CUSTOM);
        for (setting, value) in &own.values {
            preset.set_attr(&setting.name().to_lowercase(), value.to_string());
        }
        let mut root = RawElement::new("KarmaManager");
        root.push(preset);
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder)?;
        }
        std::fs::write(path, RawDocument::with_declaration(root).to_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn presets() -> KarmaPresets {
        let xml = r#"<KarmaManager>
          <Preset name="Custom" karmadecay="0.5"/>
          <Preset name="Default" karmadecay="0.2" kicksbeforeban="3"/></KarmaManager>"#;
        let mut all = KarmaPresets::default();
        all.add(&Document::parse(xml).expect("xml").root);
        all
    }

    #[test]
    fn a_set_gives_the_settings_its_rules() {
        let mut settings = ServerSettings::default();
        presets().apply(&mut settings);
        assert_eq!(settings.number(Setting::KarmaDecay), 0.2);
        assert_eq!(settings.int(Setting::KicksBeforeBan), 3);
        settings.set(Setting::KarmaPreset, Value::Text("gone".into()));
        presets().apply(&mut settings);
        assert_eq!(
            settings.number(Setting::KarmaDecay),
            0.5,
            "the player's own"
        );
        assert_eq!(settings.int(Setting::KicksBeforeBan), 0);
    }

    #[test]
    fn the_players_own_set_survives_a_restart() {
        let mut settings = ServerSettings::default();
        settings.set(Setting::KarmaDecay, Value::Float(0.31));
        let mut all = presets();
        all.keep_custom(&settings);
        let path = std::env::temp_dir().join(format!("abyssal-karma-{}.xml", std::process::id()));
        all.save_custom(&path).expect("writes");
        let read = KarmaPresets::read([&path]);
        std::fs::remove_file(&path).expect("removes");
        assert_eq!(read.find(CUSTOM), all.find(CUSTOM));
        assert_eq!(read.iter().count(), 1);
    }
}
