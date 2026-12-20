// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Tab completion of command names and arguments.
//! Rules: docs/specs/debug-console.md §4.3.

use super::tokens::{join_quoted, quote, split_command};

/// Lists of valid arguments per position for a command (by primary name);
/// `None` = the command has no provider.
pub type ArgProvider<'a> = dyn Fn(&str) -> Option<Vec<Vec<String>>> + 'a;

/// The completion cycle: the seed text and the index into its candidates.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Completion {
    seed: String,
    index: i64,
}

/// Sorts by length (in characters), then alphabetically ignoring case;
/// stable, so equal names keep their order.
fn sort_candidates(list: &mut [String]) {
    list.sort_by(|a, b| {
        a.chars()
            .count()
            .cmp(&b.chars().count())
            .then_with(|| a.to_lowercase().cmp(&b.to_lowercase()))
    });
}

fn starts_with_ci(text: &str, prefix: &str) -> bool {
    text.to_lowercase().starts_with(&prefix.to_lowercase())
}

impl Completion {
    /// Ends the cycle (any other key in the input box).
    pub fn reset(&mut self) {
        self.seed.clear();
        self.index = 0;
    }

    /// Is a cycle running?
    pub fn active(&self) -> bool {
        !self.seed.is_empty()
    }

    fn pick(&mut self, candidates: &[String], first: bool, backwards: bool) -> Option<String> {
        if candidates.is_empty() {
            return None;
        }
        let step = match (first, backwards) {
            (true, _) => 0,
            (false, true) => -1,
            (false, false) => 1,
        };
        self.index = (self.index + step).rem_euclid(candidates.len() as i64);
        candidates.get(self.index as usize).cloned()
    }

    /// One Tab (Shift+Tab with `backwards`): the new input text, or `None`
    /// to leave it unchanged. `names` lists every alias of every command
    /// (with the primary name of its command).
    pub fn complete(
        &mut self,
        text: &str,
        backwards: bool,
        names: &[(&str, &str)],
        provider: &ArgProvider<'_>,
    ) -> Option<String> {
        let tokens = split_command(text);
        let ends_in_space = text.ends_with(' ');
        if tokens.len() <= 1 && !ends_in_space {
            // Command names.
            let first_tab = !self.active();
            let seed = if first_tab { text } else { self.seed.as_str() };
            let mut candidates: Vec<String> = names
                .iter()
                .filter(|(alias, _)| starts_with_ci(alias, seed))
                .map(|(alias, _)| (*alias).to_owned())
                .collect();
            sort_candidates(&mut candidates);
            candidates.dedup();
            if first_tab {
                if candidates.is_empty() {
                    return None;
                }
                self.seed = text.to_owned();
                self.index = 0;
            }
            return self.pick(&candidates, first_tab, backwards);
        }
        let command = tokens.first()?;
        let primary = names
            .iter()
            .find(|(alias, _)| alias.eq_ignore_ascii_case(command))
            .map(|(_, p)| *p)?;
        let lists = provider(primary)?;
        // Index into the argument lists of the position completed.
        let (position, earlier) = if ends_in_space {
            (tokens.len() - 1, &tokens[..])
        } else {
            (tokens.len() - 2, &tokens[..tokens.len() - 1])
        };
        let list = lists.get(position)?;
        let first_tab = !self.active();
        let seed = if first_tab {
            if ends_in_space {
                " ".to_owned()
            } else {
                tokens.last().cloned().unwrap_or_default()
            }
        } else {
            self.seed.clone()
        };
        let wanted = seed.trim().to_lowercase();
        let mut prefix: Vec<String> = list
            .iter()
            .filter(|c| c.to_lowercase().starts_with(&wanted))
            .cloned()
            .collect();
        sort_candidates(&mut prefix);
        let mut containing: Vec<String> = list
            .iter()
            .filter(|c| c.to_lowercase().contains(&wanted) && !prefix.contains(c))
            .cloned()
            .collect();
        sort_candidates(&mut containing);
        prefix.extend(containing);
        if prefix.is_empty() {
            return None;
        }
        if first_tab {
            self.seed = seed;
            self.index = 0;
        }
        let choice = self.pick(&prefix, first_tab, backwards)?;
        Some(format!("{} {}", join_quoted(earlier), quote(&choice)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NAMES: &[(&str, &str)] = &[
        ("spawnitem", "spawnitem"),
        ("spawn", "spawn"),
        ("spawncharacter", "spawn"),
        ("heal", "heal"),
        ("healme", "healme"),
        ("help", "help"),
    ];

    fn items(cmd: &str) -> Option<Vec<Vec<String>>> {
        (cmd == "spawnitem").then(|| {
            vec![
                [
                    "Revolver",
                    "Revolver Round",
                    "Harpoon Gun",
                    "revolver",
                    "revolverround",
                    "Prevention",
                ]
                .map(String::from)
                .to_vec(),
                ["cursor", "inventory"].map(String::from).to_vec(),
            ]
        })
    }

    #[test]
    fn command_names_cycle_by_length_then_name() {
        let mut c = Completion::default();
        let p: &ArgProvider<'_> = &items;
        assert_eq!(c.complete("spa", false, NAMES, p).as_deref(), Some("spawn"));
        assert_eq!(
            c.complete("spawn", false, NAMES, p).as_deref(),
            Some("spawnitem")
        );
        assert_eq!(
            c.complete("spawnitem", false, NAMES, p).as_deref(),
            Some("spawncharacter")
        );
        assert_eq!(
            c.complete("spawncharacter", false, NAMES, p).as_deref(),
            Some("spawn")
        );
        // Backwards wraps.
        assert_eq!(
            c.complete("spawn", true, NAMES, p).as_deref(),
            Some("spawncharacter")
        );
        c.reset();
        assert_eq!(c.complete("xyz", false, NAMES, p), None);
        assert!(!c.active());
    }

    #[test]
    fn worked_example_argument_completion() {
        // §15.1 step 2.
        let mut c = Completion::default();
        let p: &ArgProvider<'_> = &items;
        assert_eq!(
            c.complete("spawni", false, NAMES, p).as_deref(),
            Some("spawnitem")
        );
        c.reset();
        let first = c.complete("spawnitem rev", false, NAMES, p).unwrap();
        assert_eq!(first, "spawnitem Revolver");
        let second = c.complete(&first, false, NAMES, p).unwrap();
        assert_eq!(second, "spawnitem revolver");
        let third = c.complete(&second, false, NAMES, p).unwrap();
        assert_eq!(third, "spawnitem revolverround");
        let fourth = c.complete(&third, false, NAMES, p).unwrap();
        assert_eq!(fourth, "spawnitem \"Revolver Round\"");
        // Then the names merely containing the seed.
        let fifth = c.complete(&fourth, false, NAMES, p).unwrap();
        assert_eq!(fifth, "spawnitem Prevention");
    }

    #[test]
    fn new_position_lists_everything_and_requotes() {
        let mut c = Completion::default();
        let p: &ArgProvider<'_> = &items;
        assert_eq!(
            c.complete("spawnitem \"Harpoon Gun\" ", false, NAMES, p)
                .as_deref(),
            Some("spawnitem \"Harpoon Gun\" cursor")
        );
        c.reset();
        // Beyond the lists, unknown commands and commands without a
        // provider leave the text alone.
        assert_eq!(c.complete("spawnitem a b ", false, NAMES, p), None);
        assert_eq!(c.complete("nothing x", false, NAMES, p), None);
        assert_eq!(c.complete("heal x", false, NAMES, p), None);
        assert_eq!(c.complete("spawnitem zzz", false, NAMES, p), None);
    }
}
