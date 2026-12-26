// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Steam while the program runs: started with the game if the player wants achievements, otherwise
//! when they first go online.
//!
//! Rules: `docs/specs/net-steam.md` §11. From the moment it starts friends see that the player
//! plays, and Steam counts the time. The setting "use Steam" keeps the library from being loaded at
//! all. What is told about achievements is in `honours.rs`.

use std::path::{Path, PathBuf};
use std::time::Duration;

use abyssal_config::OnlineSettings;
use abyssal_steam::{Library, State, Steam, SteamError, SteamLibrary, locate_steam_library};

use super::honours::Rules;

/// How long the end of the program waits for Steam's.
const LAST_WORDS: Duration = Duration::from_secs(3);

/// The folder in Abyssal's own data where the player can put a Steam library for their system.
const OWN_FOLDER: &str = "steam";

/// The Steam library to use: the install's, else the one the player has put into Abyssal's own
/// folder. The Windows version of the game has none for Linux, for example.
#[must_use]
pub fn library(install: &Path) -> Option<SteamLibrary> {
    locate_steam_library(install).or_else(|| locate_steam_library(&own_folder()?))
}

/// Tests never see the player's own library: they must not reach the real Steam.
fn own_folder() -> Option<PathBuf> {
    if cfg!(test) {
        return None;
    }
    super::console::data_dir().map(|d| d.join(OWN_FOLDER))
}

/// Why there is no Steam.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Without {
    /// The player does not want it.
    Setting,
    /// The install has no library for this system.
    Library,
}

/// The program's handle of Steam.
#[derive(Debug, Default)]
pub struct Seat {
    steam: Option<Steam>,
    without: Option<Without>,
    pub(super) rules: Rules,
    /// The settings that were last seen: Steam, achievements.
    seen: Option<[bool; 2]>,
}

impl Seat {
    /// The game starts, or its settings may have changed: whoever wants achievements needs Steam
    /// from the beginning.
    pub fn begin(&mut self, online: &OnlineSettings, install: &Path) {
        let now = Some([online.use_steam, online.achievements]);
        if std::mem::replace(&mut self.seen, now) == now {
            return;
        }
        let wanted = online.use_steam && online.achievements;
        if wanted {
            self.go_online(true, install);
        }
        self.want_honours(wanted);
    }

    /// Steam, whether the player is logged on or not.
    pub(super) fn steam(&self) -> Option<&Steam> {
        self.steam.as_ref()
    }

    /// The player goes online: starts Steam, unless it runs or the player does not want it. If they
    /// have changed their mind it ends.
    pub fn go_online(&mut self, wanted: bool, install: &Path) {
        if !wanted {
            self.steam = None;
            self.without = Some(Without::Setting);
            return;
        }
        let failed = |s: &Steam| matches!(s.state(), State::Off(_));
        let known = self.without == Some(Without::Library);
        if known || self.steam.as_ref().is_some_and(|s| !failed(s)) {
            return;
        }
        let Some(library) = library(install) else {
            tracing::info!("no Steam library for this system in the install: direct IP only");
            self.without = Some(Without::Library);
            return;
        };
        self.without = None;
        self.steam = Some(Steam::start(move || {
            let started = Library::player(&library);
            if let Err(e) = &started {
                tracing::warn!("no Steam: {e}");
            }
            Ok::<Box<dyn abyssal_steam::Backend>, SteamError>(Box::new(started?))
        }));
    }

    /// A seat with this Steam, for tests.
    #[cfg(test)]
    pub fn with(steam: Steam) -> Self {
        Self {
            steam: Some(steam),
            without: None,
            rules: Rules::default(),
            seen: None,
        }
    }

    /// Steam, if the player is logged on to it.
    #[must_use]
    pub fn ready(&self) -> Option<&Steam> {
        self.steam.as_ref().filter(|s| s.me().is_some())
    }

    /// Steam for a server of this player, also while it still starts.
    #[must_use]
    pub fn for_host(&self) -> Option<Steam> {
        let gone = |s: &&Steam| !matches!(s.state(), State::Off(_));
        self.steam.as_ref().filter(gone).cloned()
    }

    /// Whether it may still come up.
    #[must_use]
    pub fn starting(&self) -> bool {
        { self.steam.as_ref() }.is_some_and(|s| s.state() == State::Starting)
    }

    /// Why the parts that need Steam are not there, as the key of one of Abyssal's own texts.
    #[must_use]
    pub fn notice(&self) -> Option<&'static str> {
        match (&self.steam, self.without) {
            (None, Some(Without::Setting)) => Some("steam-off-by-setting"),
            (None, Some(Without::Library)) => Some("steam-off-no-library"),
            (None, None) => None,
            (Some(steam), _) => match steam.state() {
                State::Starting | State::Running(Some(_)) => None,
                State::Running(None) => Some("steam-off-logged-off"),
                State::Off(_) => Some("steam-off-failed"),
            },
        }
    }
}

impl Drop for Seat {
    /// Steam gets the time to hear that the player leaves their server.
    fn drop(&mut self) {
        if let Some(steam) = self.steam.take() {
            steam.end(LAST_WORDS);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn without_a_library_or_the_wish_nothing_starts() {
        let empty = std::env::temp_dir().join(format!("abyssal-seat-{}", std::process::id()));
        std::fs::create_dir_all(&empty).unwrap();
        let mut seat = Seat::default();
        assert_eq!(seat.notice(), None);
        // A library that must not even be opened.
        let name = abyssal_steam::steam_library_file_names()[0];
        std::fs::write(empty.join(name), b"no library").unwrap();
        seat.go_online(false, &empty);
        assert_eq!(seat.notice(), Some("steam-off-by-setting"));
        assert!(seat.steam.is_none() && seat.ready().is_none());

        seat.go_online(true, &empty);
        while seat.starting() {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(seat.notice(), Some("steam-off-failed"));
        assert!(seat.ready().is_none());

        std::fs::remove_file(empty.join(name)).unwrap();
        let mut seat = Seat::default();
        seat.go_online(true, &empty);
        assert_eq!(seat.notice(), Some("steam-off-no-library"));
        assert!(!seat.starting());
        std::fs::remove_dir_all(&empty).unwrap();
    }
}
