// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Looking for a newer Abyssal, when the player asks for it and never by
//! itself (`docs/ARCHITECTURE.md` §14).

use std::sync::mpsc::{Receiver, TryRecvError, channel};

/// Where the project's releases are listed.
const RELEASES: &str = "https://api.github.com/repos/Kolya62/abyssal/releases/latest";
/// Where a player finds them.
const PAGE: &str = "https://github.com/Kolya62/abyssal/releases/latest";
/// The most bytes of an answer.
const MOST: usize = 1 << 20;

/// What is known of newer versions.
#[derive(Debug, Default)]
pub enum Updates {
    /// Nobody has asked.
    #[default]
    Unasked,
    /// The answer is on its way.
    Asking(Receiver<Option<String>>),
    /// This is the newest one.
    None,
    /// There is a newer one, of this version.
    Newer(String),
    /// There was no answer.
    Failed,
}

/// The numbers of a version: `v0.2.1-beta` has 0, 2 and 1. Those of a release's name are Abyssal's
/// own first and then the game's: `1.15.41.0-0.2.0` is 0.2.0 for 1.15.41.0.
fn numbers(version: &str) -> [Vec<u32>; 2] {
    let version = version.trim().trim_start_matches(['v', 'V']);
    let mut parts = version.split(['-', '+']).map(|part| -> Vec<u32> {
        let mut numbers: Vec<u32> = { part.split('.') }.map_while(|n| n.parse().ok()).collect();
        // `1.0` and `1.0.0` are the same.
        while numbers.last() == Some(&0) && numbers.len() > 1 {
            numbers.pop();
        }
        numbers
    });
    let first = parts.next().unwrap_or_default();
    match parts.next().filter(|own| !own.is_empty()) {
        Some(own) => [own, first],
        None => [first, Vec::new()],
    }
}

/// Whether a version is newer than another: Abyssal's own number decides, and between equal ones
/// that of the game.
fn is_newer(new: &str, old: &str) -> bool {
    numbers(new) > numbers(old)
}

/// The version of the newest release in an answer.
fn version(answer: &[u8]) -> Option<String> {
    let answer: serde_json::Value = serde_json::from_slice(answer).ok()?;
    let tag = answer.get("tag_name")?.as_str()?;
    // It is shown to the player, so it has to look like a version.
    let version = tag.trim_start_matches('v');
    let good = version.len() <= 32 && !numbers(version)[0].is_empty();
    let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+');
    (good && version.chars().all(plain)).then(|| version.to_owned())
}

impl Updates {
    /// Asks for the newest release.
    pub fn ask(&mut self) {
        let (to, from) = channel();
        let work = move || {
            let answer = abyssal_web::get(RELEASES, MOST)
                .map_err(|e| tracing::warn!("no answer about newer versions: {e}"));
            let _ = to.send(answer.ok().and_then(|a| version(&a)));
        };
        *self = match std::thread::Builder::new()
            .name("updates".to_owned())
            .spawn(work)
        {
            Ok(_) => Self::Asking(from),
            Err(_) => Self::Failed,
        };
    }

    /// Takes an answer that has come. Whether one is awaited yet.
    pub fn poll(&mut self) -> bool {
        let Self::Asking(answer) = self else {
            return false;
        };
        *self = match answer.try_recv() {
            Ok(Some(new)) if is_newer(&new, &abyssal_core::release_name()) => Self::Newer(new),
            Ok(Some(_)) => Self::None,
            Ok(None) | Err(TryRecvError::Disconnected) => Self::Failed,
            Err(TryRecvError::Empty) => return true,
        };
        false
    }

    /// Opens the page of the newest release.
    pub fn open_page() {
        if let Err(e) = open::that_detached(PAGE) {
            tracing::error!("{PAGE}: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_are_compared_by_their_numbers() {
        for (new, old) in [
            ("0.2.0", "0.1.9"),
            ("v0.10.0", "0.9.0"),
            ("1", "0.9.9"),
            ("0.1.0.1", "0.1.0"),
            // The first release was named without the game.
            ("v1.15.41.0-0.2.0", "0.1.0"),
            ("1.15.41.0-0.3.0", "1.15.41.0-0.2.9"),
            ("1.15.41.0-0.3.0", "1.16.0.0-0.2.0"),
            ("1.16.0.0-0.2.0", "1.15.41.0-0.2.0"),
        ] {
            assert!(is_newer(new, old), "{new} {old}");
            assert!(!is_newer(old, new), "{old} {new}");
        }
        assert!(!is_newer("0.1.0", "0.1") && !is_newer("v0.1.0-beta", "0.1.0"));
        assert!(!is_newer("nonsense", "0.1.0"));
        let own = abyssal_core::release_name();
        assert!(!is_newer(&own, &own) && is_newer(&own, "v0.1.0"));
    }

    #[test]
    fn an_answer_has_a_version_or_nothing() {
        assert_eq!(
            version(br#"{"tag_name":"v0.2.0","x":1}"#).as_deref(),
            Some("0.2.0")
        );
        let named = version(br#"{"tag_name":"v1.15.41.0-0.2.0"}"#);
        assert_eq!(named.as_deref(), Some("1.15.41.0-0.2.0"));
        for wrong in [
            &b"{}"[..],
            b"no",
            br#"{"tag_name":"latest"}"#,
            br#"{"tag_name":"1<b>"}"#,
        ] {
            assert_eq!(version(wrong), None);
        }
        let (to, from) = channel();
        let mut updates = Updates::Asking(from);
        assert!(updates.poll());
        to.send(Some("999.0.0".to_owned())).unwrap();
        assert!(!updates.poll() && matches!(&updates, Updates::Newer(v) if v == "999.0.0"));
        let (to, from) = channel::<Option<String>>();
        drop(to);
        let mut updates = Updates::Asking(from);
        assert!(!updates.poll() && matches!(updates, Updates::Failed));
    }
}
