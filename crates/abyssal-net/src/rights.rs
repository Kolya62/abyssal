// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Who may do what on a server: the rights, the presets of them, and the file they are kept in.
//!
//! Rules: `docs/specs/net-admin.md` §1.

use std::collections::BTreeSet;
use std::path::Path;

use abyssal_xml::lossless::{RawDocument, RawElement};
use abyssal_xml::{Document, Element};

use crate::client_session::permission;
use crate::who::Who;

/// The file of everybody's rights, beside the server's settings.
pub const FILE_NAME: &str = "clientpermissions.xml";
/// The file of the game's presets, in its `Data` folder.
pub const PRESETS: &str = "permissionpresets.xml";
/// The file of the player's own presets.
pub const OWN_PRESETS: &str = "permissionpresets_player.xml";

/// The flags by name, in the order of their bits.
pub const FLAGS: [(u32, &str); 19] = [
    (permission::MANAGE_ROUND, "ManageRound"),
    (permission::KICK, "Kick"),
    (permission::BAN, "Ban"),
    (permission::UNBAN, "Unban"),
    (permission::SELECT_SUB, "SelectSub"),
    (permission::SELECT_MODE, "SelectMode"),
    (permission::MANAGE_CAMPAIGN, "ManageCampaign"),
    (permission::CONSOLE_COMMANDS, "ConsoleCommands"),
    (permission::SERVER_LOG, "ServerLog"),
    (permission::MANAGE_SETTINGS, "ManageSettings"),
    (permission::MANAGE_PERMISSIONS, "ManagePermissions"),
    (permission::KARMA_IMMUNITY, "KarmaImmunity"),
    (permission::MANAGE_MONEY, "ManageMoney"),
    (permission::SELL_INVENTORY_ITEMS, "SellInventoryItems"),
    (permission::SELL_SUB_ITEMS, "SellSubItems"),
    (permission::MANAGE_MAP, "ManageMap"),
    (permission::MANAGE_HIRES, "ManageHires"),
    (permission::MANAGE_BOT_TALENTS, "ManageBotTalents"),
    (permission::SPAM_IMMUNITY, "SpamImmunity"),
];

/// Reads flags by name; `None` if one of them is not known.
#[must_use]
pub fn flags_of(text: &str) -> Option<u32> {
    let one = |name: &str| {
        let name = name.trim();
        if name.eq_ignore_ascii_case("None") || name.is_empty() {
            Some(0)
        } else if name.eq_ignore_ascii_case("All") {
            Some(permission::ALL)
        } else {
            let found = FLAGS.iter().find(|f| f.1.eq_ignore_ascii_case(name));
            found.map(|f| f.0)
        }
    };
    text.split(',')
        .try_fold(0, |all, name| Some(all | one(name)?))
}

/// The names of flags.
#[must_use]
pub fn names_of(flags: u32) -> String {
    match flags & permission::ALL {
        0 => "None".to_owned(),
        permission::ALL => "All".to_owned(),
        some => {
            let set = FLAGS.iter().filter(|f| some & f.0 != 0);
            set.map(|f| f.1).collect::<Vec<_>>().join(", ")
        }
    }
}

/// What somebody may do.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Rights {
    /// The flags ([`permission`]).
    pub flags: u32,
    /// The console commands, in lower case. They count only with the flag for them.
    pub commands: BTreeSet<String>,
}

impl Rights {
    /// These flags and commands.
    #[must_use]
    pub fn new<S: AsRef<str>>(flags: u32, commands: impl IntoIterator<Item = S>) -> Self {
        let names = commands
            .into_iter()
            .map(|c| c.as_ref().trim().to_lowercase());
        Self {
            flags: flags & permission::ALL,
            commands: names.filter(|c| !c.is_empty()).collect(),
        }
    }

    /// Whether all of `what` is allowed.
    #[must_use]
    pub fn may(&self, what: u32) -> bool {
        self.flags & what == what
    }

    /// Whether a console command is allowed.
    #[must_use]
    pub fn may_run(&self, command: &str) -> bool {
        self.may(permission::CONSOLE_COMMANDS) && self.commands.contains(command)
    }

    /// The commands as far as they count.
    #[must_use]
    pub fn told_commands(&self) -> Vec<String> {
        if self.may(permission::CONSOLE_COMMANDS) {
            self.commands.iter().cloned().collect()
        } else {
            Vec::new()
        }
    }
}

/// The names in the `<command>` children.
fn commands_in(e: &Element) -> impl Iterator<Item = &str> {
    let commands = e.children.iter().filter(|c| c.is("command"));
    commands.filter_map(|c| c.attr("name"))
}

/// A set of rights with a name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Preset {
    /// The name, which is also the end of the keys of its texts.
    pub name: String,
    /// What the file says about it.
    pub description: String,
    /// The rights.
    pub rights: Rights,
}

/// The presets there are.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Presets(Vec<Preset>);

impl Presets {
    /// Reads the presets from files; those of a later one replace earlier ones of the same name.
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

    /// Adds the presets of a file.
    pub fn add(&mut self, root: &Element) {
        for e in &root.children {
            let name = e.attr("name").unwrap_or_default().trim().to_owned();
            if name.is_empty() {
                continue;
            }
            let text = e.attr("permissions").unwrap_or_default();
            let flags = flags_of(text).unwrap_or_else(|| {
                tracing::warn!("the permission preset \"{name}\" has unknown permissions: {text}");
                0
            });
            let commands = commands_in(e).filter(|_| flags & permission::CONSOLE_COMMANDS != 0);
            let rights = Rights::new(flags, commands);
            self.0.retain(|p| !p.name.eq_ignore_ascii_case(&name));
            self.0.push(Preset {
                name,
                description: e.attr("description").unwrap_or_default().to_owned(),
                rights,
            });
        }
    }

    /// All of them, in the order in which they are shown.
    pub fn iter(&self) -> impl Iterator<Item = &Preset> {
        self.0.iter()
    }

    /// The preset of this name.
    #[must_use]
    pub fn find(&self, name: &str) -> Option<&Preset> {
        let name = name.trim();
        self.0.iter().find(|p| p.name.eq_ignore_ascii_case(name))
    }

    /// The preset with exactly these rights.
    #[must_use]
    pub fn of(&self, rights: &Rights) -> Option<&Preset> {
        self.0.iter().find(|p| p.rights == *rights)
    }

    /// What somebody has of whom nothing is known.
    #[must_use]
    pub fn usual(&self) -> Rights {
        self.find("None")
            .map(|p| p.rights.clone())
            .unwrap_or_default()
    }
}

/// The rights of a player as they are kept.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Saved {
    name: String,
    who: Who,
    rights: Rights,
}

/// Everybody's rights.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RightsBook {
    saved: Vec<Saved>,
}

impl RightsBook {
    /// The rights kept for one of these.
    #[must_use]
    pub fn find(&self, who: &[Who]) -> Option<&Rights> {
        // What nobody can prove gives nothing.
        let proven = |w: &&Who| !matches!(w, Who::Account(a) if a.is_unproven());
        who.iter()
            .filter(proven)
            .find_map(|w| self.saved.iter().find(|s| s.who == *w))
            .map(|s| &s.rights)
    }

    /// Keeps the rights of a player.
    pub fn set(&mut self, name: &str, who: Who, rights: Rights) {
        self.saved.retain(|s| s.who != who);
        if rights.flags != 0 {
            self.saved.push(Saved {
                name: name.to_owned(),
                who,
                rights,
            });
        }
    }

    /// Reads the file; without a (good) one nobody has any.
    #[must_use]
    pub fn load(path: &Path, presets: &Presets) -> Self {
        let Ok(bytes) = std::fs::read(path) else {
            return Self::default();
        };
        match Document::parse_bytes(&bytes) {
            Ok(doc) => Self::of(&doc.root, presets),
            Err(e) => {
                tracing::error!("{}: {e}", path.display());
                Self::default()
            }
        }
    }

    fn of(root: &Element, presets: &Presets) -> Self {
        let mut book = Self::default();
        for e in &root.children {
            let any = |names: [&str; 3]| names.into_iter().find_map(|n| e.attr(n));
            let name = e.attr("name").unwrap_or_default().trim();
            let who = Who::from_file(
                any(["accountid", "steamid", "steamid"]),
                any(["address", "endpoint", "ip"]),
            );
            let Some(who) = who.filter(|_| !name.is_empty()) else {
                tracing::warn!("an entry of {FILE_NAME} says not whom it is about: \"{name}\"");
                continue;
            };
            let base = match (e.attr("preset"), e.attr("permissions")) {
                (Some(preset), _) => presets.find(preset).map(|p| p.rights.clone()),
                (None, flags) => {
                    flags_of(flags.unwrap_or_default()).map(|flags| Rights::new::<&str>(flags, []))
                }
            };
            let Some(mut rights) = base else {
                tracing::warn!("{FILE_NAME} gives {name} something unknown");
                continue;
            };
            if rights.may(permission::CONSOLE_COMMANDS) {
                rights
                    .commands
                    .extend(Rights::new(0, commands_in(e)).commands);
            }
            book.set(name, who, rights);
        }
        book
    }

    /// Writes the file.
    pub fn save(&self, path: &Path, presets: &Presets) -> std::io::Result<()> {
        let mut root = RawElement::new("ClientPermissions");
        for s in &self.saved {
            let preset = presets.of(&s.rights);
            if preset.is_some_and(|p| p.name.eq_ignore_ascii_case("None")) {
                continue;
            }
            let mut client = RawElement::new("Client");
            client.set_attr("name", s.name.as_str());
            let kind = match &s.who {
                Who::Address(_) => "address",
                Who::Account(_) => "accountid",
            };
            client.set_attr(kind, s.who.to_string());
            match preset {
                Some(p) => client.set_attr("preset", p.name.as_str()),
                None => client.set_attr("permissions", names_of(s.rights.flags)),
            }
            for command in s.rights.told_commands() {
                let mut e = RawElement::new("command");
                e.set_attr("name", command);
                client.push(e);
            }
            root.push(client);
        }
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder)?;
        }
        std::fs::write(path, RawDocument::with_declaration(root).to_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GAME: &str = r#"<PermissionPresets>
      <Preset name="None" description="Nothing." permissions="None"/>
      <Preset name="Helper" description="Some." permissions="Kick,ConsoleCommands">
        <Command name="clientlist"/><Command name="Kick"/></Preset>
      <Preset name="Quiet" permissions="Ban"><Command name="ban"/></Preset>
      <Preset name="Boss" permissions="All"><Command name="ban"/></Preset>
    </PermissionPresets>"#;

    fn presets() -> Presets {
        let mut all = Presets::default();
        all.add(&Document::parse(GAME).expect("xml").root);
        all
    }

    fn ip(s: &str) -> Who {
        Who::parse_address(s).expect("an address")
    }

    #[test]
    fn flags_have_names() {
        assert_eq!(FLAGS.iter().fold(0, |all, f| all | f.0), permission::ALL);
        assert!(FLAGS.iter().enumerate().all(|(i, f)| f.0 == 1 << i));
        assert_eq!(flags_of("ManageRound, kick"), Some(3));
        assert_eq!((flags_of("None"), flags_of("")), (Some(0), Some(0)));
        assert_eq!(flags_of("all"), Some(permission::ALL));
        assert_eq!(flags_of("Kick,Fly"), None);
        assert_eq!(names_of(3), "ManageRound, Kick");
        assert_eq!(
            (names_of(0), names_of(u32::MAX)),
            ("None".into(), "All".into())
        );
        for flags in [0, 0x5, 0x4_0080, permission::ALL] {
            assert_eq!(flags_of(&names_of(flags)), Some(flags));
        }
    }

    #[test]
    fn a_later_preset_replaces_an_earlier_one() {
        let mut all = presets();
        let helper = all.find("HELPER").expect("there");
        assert!(helper.rights.may_run("kick") && !helper.rights.may_run("ban"));
        let quiet = all.find("Quiet").expect("there");
        assert!(quiet.rights.commands.is_empty(), "they do not count");
        assert_eq!(
            all.of(&helper.rights.clone()).map(|p| p.name.as_str()),
            Some("Helper")
        );
        let other = Rights::new(permission::KICK | permission::CONSOLE_COMMANDS, ["kick"]);
        assert!(all.of(&other).is_none());

        let own = r#"<P><Preset name="helper" permissions="Kick"/><Preset name="Odd" permissions="Fly"/>
          <Preset permissions="All"/></P>"#;
        all.add(&Document::parse(own).expect("xml").root);
        let names: Vec<&str> = all.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["None", "Quiet", "Boss", "helper", "Odd"]);
        assert_eq!(
            all.find("Helper").expect("there").rights.flags,
            permission::KICK
        );
        assert_eq!(all.find("Odd").expect("there").rights, Rights::default());
        assert_eq!(all.usual(), Rights::default());
    }

    #[test]
    fn rights_survive_a_restart() {
        let all = presets();
        let mut book = RightsBook::default();
        let boss = all.find("Boss").expect("there").rights.clone();
        let odd = Rights::new(
            permission::KICK | permission::CONSOLE_COMMANDS,
            ["mute", "say"],
        );
        book.set("A <\"&", ip("10.0.0.5"), boss.clone());
        book.set("Ben", ip("10.0.0.6"), odd.clone());
        book.set("Cleo", ip("10.0.0.7"), odd.clone());
        book.set("Cleo", ip("10.0.0.7"), Rights::default());
        let path = std::env::temp_dir().join(format!("abyssal-rights-{}.xml", std::process::id()));
        book.save(&path, &all).expect("writes");
        let text = std::fs::read_to_string(&path).expect("the file");
        let read = RightsBook::load(&path, &all);
        std::fs::remove_file(&path).expect("removes");
        assert_eq!(read, book);
        assert!(text.contains(r#"preset="Boss""#), "{text}");
        assert!(
            text.contains(r#"permissions="Kick, ConsoleCommands""#),
            "{text}"
        );
        assert_eq!(read.find(&[ip("10.0.0.6")]), Some(&odd));
        assert_eq!(read.find(&[ip("10.0.0.7")]), None);
        assert_eq!(RightsBook::load(&path, &all), RightsBook::default());
    }

    /// Files of the original: old names of attributes, accounts, commands on top of a preset, and
    /// what cannot be understood.
    #[test]
    fn a_file_of_the_original_is_understood() {
        let xml = r#"<ClientPermissions>
          <Client name="Ann" accountid="STEAM_1:1:12345" preset="Helper"><command name="Say"/></Client>
          <Client name="Ben" ip="10.0.0.6" permissions="all"/>
          <Client name="Cleo" address="10.0.0.7" preset="Gone"/>
          <Client name="Dan" address="10.0.0.8" permissions="Fly"/>
          <Client address="10.0.0.9" permissions="All"/>
          <Client name="Eve" permissions="All"/>
          <Client name="Flo" accountid="UNAUTHENTICATED_Flo" permissions="All"/>
        </ClientPermissions>"#;
        let book = RightsBook::of(&Document::parse(xml).expect("xml").root, &presets());
        let account = |s| Who::from_file(Some(s), None).expect("an account");
        let ann = book
            .find(&[ip("10.0.0.1"), account("STEAM_1:1:12345")])
            .expect("known");
        assert!(ann.may_run("say") && ann.may_run("clientlist"));
        assert!(
            book.find(&[ip("10.0.0.6")])
                .is_some_and(|r| r.may(permission::ALL))
        );
        for unknown in ["10.0.0.7", "10.0.0.8", "10.0.0.9"] {
            assert_eq!(book.find(&[ip(unknown)]), None);
        }
        assert_eq!(book.saved.len(), 3);
        assert_eq!(
            book.find(&[account("UNAUTHENTICATED_Flo")]),
            None,
            "a name proves nothing"
        );
    }
}
