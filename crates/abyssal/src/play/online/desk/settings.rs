// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The server's settings window over the lobby.
//!
//! Rules: `docs/specs/net-admin.md` §6.

use std::path::Path;

use abyssal_content::prefabs::recipes::identifier_hash;
use abyssal_net::client_session::{ServerCommand, permission};
use abyssal_net::host::karma_sets;
use abyssal_net::server_settings::{
    BanRecord, ServerSettings, Setting, SettingsChange, Value, WITHOUT_EFFECT,
};
use abyssal_platform::CaseInsensitiveResolver;
use abyssal_ui::screens::server_settings::{
    BanView, CargoItem, ServerSettingsAction, ServerSettingsContent, ServerSettingsData,
    ServerSettingsWindow, SettingValue, WantedSettings,
};

use super::*;

/// The file with the languages, in the game's `Data` folder.
const LANGUAGES: &str = "languageoptions.xml";

/// The window and what it needs.
#[derive(Default)]
pub(super) struct SettingsFace {
    window: Option<ServerSettingsWindow>,
    /// The bans as they came, and as they are shown.
    bans: (Vec<BanRecord>, Vec<BanView>),
}

fn shown(value: &Value) -> SettingValue {
    match value {
        Value::Bool(v) => SettingValue::Bool(*v),
        Value::Int(v) => SettingValue::Int(*v),
        Value::Float(v) => SettingValue::Float(*v),
        Value::Text(v) => SettingValue::Text(v.clone()),
    }
}

fn meant(value: SettingValue) -> Value {
    match value {
        SettingValue::Bool(v) => Value::Bool(v),
        SettingValue::Int(v) => Value::Int(v),
        SettingValue::Float(v) => Value::Float(v),
        SettingValue::Text(v) => Value::Text(v),
    }
}

/// The change a server is asked for.
fn change_of(settings: &ServerSettings, wanted: WantedSettings) -> SettingsChange {
    let mut new = settings.clone();
    let mut changed = Vec::new();
    for (name, value) in wanted.values {
        if let Some(setting) = Setting::named(name)
            && new.set(setting, meant(value))
        {
            changed.push(setting);
        }
    }
    SettingsChange {
        properties: new.properties(changed.into_iter()),
        cargo: wanted.cargo,
        monsters: wanted.monsters,
        ..SettingsChange::default()
    }
}

/// The languages a server can be marked with: the name in the settings and the language's own.
fn languages(data: &Path) -> Vec<(String, String)> {
    let file = CaseInsensitiveResolver::new().resolve(&data.join(LANGUAGES));
    let Some(bytes) = file.and_then(|f| std::fs::read(f.path).ok()) else {
        return Vec::new();
    };
    match abyssal_xml::Document::parse_bytes(&bytes) {
        Ok(doc) => {
            let options = doc.root.children_named("option");
            let one = |e: &abyssal_xml::Element| {
                Some((
                    e.attr("identifier")?.to_owned(),
                    e.attr("label")?.to_owned(),
                ))
            };
            options.filter_map(one).collect()
        }
        Err(e) => {
            tracing::warn!("{LANGUAGES}: {e}");
            Vec::new()
        }
    }
}

/// What never changes while the player is on the server.
fn content(screens: &Screens, t: &Texts) -> ServerSettingsContent {
    let content = &screens.content;
    let data = content.install_root.join("Data");
    let own = server_settings_path(&screens.settings_path);
    let sets = karma_sets(Some(&own), Some(&data));
    let karma = sets.iter().map(|set| {
        let values = set.values.iter().map(|(s, v)| (s.name(), shown(v)));
        (set.name.clone(), values.collect())
    });
    let mut species: Vec<&str> = { content.characters.species.iter() }
        .map(|s| s.identifier.as_str())
        .collect();
    species.sort_by_key(|s| identifier_hash(s));
    let named = |s: &&str| {
        let name = t.game_opt(&format!("Character.{s}"));
        name.unwrap_or_else(|| (*s).to_owned())
    };
    let item = |p: &abyssal_content::prefabs::ItemPrefab| {
        let sold = p.prices.can_be_bought_anywhere();
        if !p.prices.allow_as_extra_cargo.unwrap_or(sold) {
            return None;
        }
        let icon = match &p.inventory_ui.icon {
            Some(icon) => Some((icon, p.inventory_ui.icon_color)),
            None => p.sprite.as_ref().map(|s| (s, p.sprite_color)),
        };
        Some(CargoItem {
            identifier: p.identifier.clone(),
            name: t
                .game_opt(&format!("entityname.{}", p.identifier.to_lowercase()))
                .unwrap_or_else(|| p.identifier.clone()),
            icon: icon.map(|(s, [r, g, b, a])| (picture(s), Color::rgba(r, g, b, a))),
        })
    };
    let mut cargo: Vec<CargoItem> = { content.prefabs.items.iter() }
        .filter_map(|p| item(p))
        .collect();
    cargo.sort_by_key(|i| i.name.to_lowercase());
    ServerSettingsContent {
        languages: languages(&data),
        karma: karma.collect(),
        cargo,
        monsters: species.iter().map(named).collect(),
    }
}

/// The moment a ban ends, in local time.
fn moment(hours: f64) -> String {
    let seconds = (hours * 3600.0).clamp(0.0, 1.0e10) as i64;
    let now = jiff::Zoned::now();
    let ends = now.checked_add(jiff::SignedDuration::from_secs(seconds));
    ends.map_or_else(
        |_| "?".to_owned(),
        |e| e.strftime("%Y-%m-%d %H:%M").to_string(),
    )
}

impl SettingsFace {
    fn data(&mut self, link: &Link, t: &Texts) -> ServerSettingsData {
        let lobby = link.session.lobby();
        if self.bans.0 != lobby.bans {
            let view = |b: &BanRecord| BanView {
                id: b.id,
                name: b.name.clone(),
                who: b.who.as_ref().map(|w| w.1.clone()),
                ends: b.hours_left.map(moment),
                reason: abyssal_l10n::server_message::server_message(&b.reason, &|k| t.game_opt(k)),
            };
            self.bans = (lobby.bans.clone(), lobby.bans.iter().map(view).collect());
        }
        let settings = &lobby.settings;
        let cargo = lobby.summary.extras.as_ref().map(|e| e.cargo.clone());
        let without = if link.hosting() { WITHOUT_EFFECT } else { &[] };
        ServerSettingsData {
            values: { Setting::ALL.iter() }
                .map(|s| (s.name(), shown(settings.get(*s))))
                .collect(),
            monsters: lobby.monsters.clone(),
            cargo: cargo.unwrap_or_default(),
            bans: self.bans.1.clone(),
            may_edit: lobby.may(permission::MANAGE_SETTINGS),
            may_see_bans: lobby.may(permission::BAN) || lobby.may(permission::UNBAN),
            may_unban: lobby.may(permission::UNBAN),
            round_running: lobby.round_running,
            without_effect: Arc::new(without.iter().map(|s| s.name()).collect()),
        }
    }

    /// The window is open.
    pub(super) fn is_open(&self) -> bool {
        self.window.is_some()
    }

    pub(super) fn close(&mut self, ui: &mut Ui) {
        if let Some(w) = self.window.take() {
            w.close(ui);
        }
    }
}

impl Stage {
    /// Opens the window with the server's settings.
    pub(super) fn open_settings(&mut self, link: &Link, t: &Texts, screens: &Screens) {
        self.settings.close(&mut self.ui);
        let data = self.settings.data(link, t);
        let content = Arc::new(content(screens, t));
        let window = ServerSettingsWindow::build(&mut self.ui, t, content, &data);
        self.settings.window = Some(window);
    }

    /// Escape with the window open: false if it is not.
    pub(super) fn escape_settings(&mut self, link: Option<&mut Link>) -> bool {
        let Some(window) = &mut self.settings.window else {
            return false;
        };
        let actions = window.escape(&mut self.ui);
        if let Some(link) = link {
            self.settings_actions(link, actions);
        }
        true
    }

    /// Shows what the server says and carries out what the player has done.
    pub(super) fn act_settings(&mut self, link: &mut Link, t: &Texts, events: &[UiEvent]) {
        if self.settings.window.is_none() {
            return;
        }
        let data = self.settings.data(link, t);
        let Some(window) = &mut self.settings.window else {
            return;
        };
        window.set_data(&mut self.ui, t, &data);
        let actions = window.update(&mut self.ui, t, events);
        self.settings_actions(link, actions);
    }

    fn settings_actions(&mut self, link: &mut Link, actions: Vec<ServerSettingsAction>) {
        for action in actions {
            match action {
                ServerSettingsAction::Change(wanted) => {
                    let change = change_of(&link.session.lobby().settings, wanted);
                    link.session.change_settings(&change);
                }
                ServerSettingsAction::LiftBan(id) => {
                    link.session.change_settings(&SettingsChange {
                        lifted_bans: vec![id],
                        ..SettingsChange::default()
                    });
                }
                ServerSettingsAction::Password(password) => {
                    let quoted = password.replace('\\', "\\\\").replace('"', "\\\"");
                    link.session.command(&ServerCommand::Console {
                        line: format!("setpassword \"{quoted}\""),
                        cursor: [0.0; 2],
                    });
                }
                ServerSettingsAction::Close => self.settings.close(&mut self.ui),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_changed_settings_travel() {
        let settings = ServerSettings::default();
        let wanted = WantedSettings {
            values: vec![
                ("AllowAFK", SettingValue::Bool(false)),
                ("MaxPlayers", SettingValue::Int(4)),
                // Not of its kind.
                ("BotCount", SettingValue::Bool(true)),
            ],
            cargo: Some(vec![("harpoon".to_owned(), 2)]),
            ..WantedSettings::default()
        };
        let change = change_of(&settings, wanted);
        assert_eq!(change.properties.len(), 2);
        let mut server = ServerSettings::default();
        server.apply(&change.properties);
        assert!(!server.on(Setting::AllowAFK));
        assert_eq!(server.max_players(), 4);
        assert_eq!(change.cargo, Some(vec![("harpoon".to_owned(), 2)]));
    }

    #[test]
    fn a_ban_ends_at_a_moment() {
        assert_eq!(moment(1.0).len(), "2026-12-25 12:00".len());
        assert_eq!(moment(f64::MAX).len(), "2343-12-25 12:00".len());
    }
}
