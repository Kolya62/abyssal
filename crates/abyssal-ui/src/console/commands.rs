// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The command list: names, own help texts and cheat flags.
//! Rules: docs/specs/debug-console.md §1, §10 (help wording is Abyssal's
//! own, §18 decision 3; Abyssal-only commands carry the `abyssal.` prefix,
//! decision 2).

/// One console command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CommandDef {
    /// Names; the first is the primary name.
    pub names: &'static [&'static str],
    /// Help text (empty = hidden from `help` without an argument).
    pub help: &'static str,
    /// Gated by the cheat flag (§5.2 step 5).
    pub cheat: bool,
}

impl CommandDef {
    /// The primary name.
    pub fn primary(&self) -> &'static str {
        self.names[0]
    }

    /// Does `name` name this command (ignoring case)?
    pub fn is(&self, name: &str) -> bool {
        self.names.iter().any(|n| n.eq_ignore_ascii_case(name))
    }
}

const fn c(names: &'static [&'static str], help: &'static str, cheat: bool) -> CommandDef {
    CommandDef { names, help, cheat }
}

/// Every command Abyssal knows, unsorted (see [`sorted`]).
pub const COMMANDS: &[CommandDef] = &[
    // §10.1 console, settings and meta.
    c(&["help"], "", false),
    c(
        &["enablecheats"],
        "Turns cheat commands on for this session; achievements stay off afterwards.",
        false,
    ),
    c(
        &["verboselogging"],
        "Shows (and saves) extra diagnostic messages until turned off again. Not saved in the settings.",
        false,
    ),
    c(
        &["dumptofile"],
        "dumptofile [file]: writes every message in the console to a text file in Abyssal's data folder (default consoleOutput.txt).",
        false,
    ),
    c(
        &["bindkey"],
        "bindkey [key] [command]: runs the command whenever the key is pressed while the console is closed. Quote commands with spaces.",
        false,
    ),
    c(
        &["unbindkey"],
        "unbindkey [key]: removes a command binding from the key.",
        false,
    ),
    c(
        &["savebinds"],
        "Saves the current command bindings in the settings file.",
        false,
    ),
    c(
        &["pause"],
        "Pauses or resumes the game (single player only).",
        false,
    ),
    c(
        &["gameversion", "version"],
        "Shows the version of Abyssal and of the supported game content.",
        false,
    ),
    c(
        &["messagebox", "guimessagebox"],
        "messagebox [header] [text] [default/ingame]: shows a message box.",
        false,
    ),
    c(&["listicons"], "Lists the icons of the icon font.", false),
    c(
        &["fpscounter"],
        "Shows or hides the frame rate counter.",
        false,
    ),
    c(
        &["showperf"],
        "Shows or hides frame time statistics.",
        false,
    ),
    c(
        &["listtasks"],
        "Lists the background tasks that are running.",
        false,
    ),
    c(&["listcoroutines"], "Lists the running coroutines.", false),
    c(
        &["copyitemnames"],
        "Copies the names of all items to the clipboard, one per line.",
        false,
    ),
    c(
        &["mainmenu", "menu"],
        "Ends the round and returns to the main menu.",
        false,
    ),
    // §10.2 spawning and prefabs.
    c(
        &["spawnitem"],
        "spawnitem [item] [cursor/inventory/cargo/character name] [amount] [condition %] [quality]: spawns items at the cursor, into an inventory or at a spawn point.",
        true,
    ),
    c(
        &["give", "giveitem"],
        "give [item] [amount] [condition %] [quality]: puts items into the controlled character's inventory.",
        true,
    ),
    c(
        &["spawn", "spawncharacter"],
        "spawn [species/job] [near/inside/outside/cursor] [team] [add to crew] [name]: spawns a creature or a human.",
        true,
    ),
    c(
        &["items", "itemlist"],
        "Lists every item prefab with its tags.",
        false,
    ),
    c(
        &["showitemxml"],
        "showitemxml [item]: shows the item's definition.",
        false,
    ),
    // §10.3 characters and health.
    c(
        &["heal"],
        "heal [character/me/crew] [all]: removes damage, bleeding and burns and restores oxygen; with \"all\" every affliction.",
        true,
    ),
    c(
        &["healme"],
        "healme [all]: heals the controlled character.",
        true,
    ),
    c(
        &["revive"],
        "revive [character]: brings a character back to life (default: the controlled one).",
        true,
    ),
    c(
        &["kill"],
        "kill [character]: kills a character (default: the controlled one).",
        true,
    ),
    c(&["killall"], "Kills every character.", true),
    c(&["killmonsters"], "Kills every monster.", true),
    c(
        &["ballastflora"],
        "ballastflora infect [identifier] / ballastflora growthwarp [amount]: infects a random ballast pump of the main submarine, or makes every ballast flora grow on consecutive ticks for the next [amount] branches.",
        true,
    ),
    c(
        &["growthdelay"],
        "growthdelay [seconds]: how often plants try to grow.",
        true,
    ),
    c(
        &["growfaster"],
        "growfaster [multiplier]: how fast plants grow; 1 is normal, 1000 the most.",
        true,
    ),
    c(
        &["setplanthealthvisible"],
        "setplanthealthvisible [0-100]: sets the health of every plant in view, in percent.",
        true,
    ),
    c(
        &["settainted"],
        "settainted [true/false]: taints or cleans the genetic material under the cursor.",
        true,
    ),
    c(&["disablecrewai"], "Turns the crew AI off.", true),
    c(&["enablecrewai"], "Turns the crew AI on.", true),
    c(&["disableenemyai"], "Turns the monster AI off.", true),
    c(&["enableenemyai"], "Turns the monster AI on.", true),
    c(
        &["monstersignoreplayer"],
        "Monsters ignore (or stop ignoring) player characters.",
        true,
    ),
    c(
        &["monstersignoresub"],
        "Monsters ignore (or stop ignoring) player submarines.",
        true,
    ),
    c(
        &["monstersrestoretargets"],
        "Removes every monster targeting restriction.",
        true,
    ),
    c(
        &["monstertargetingrestrictions"],
        "monstertargetingrestrictions [players,sub|none]: sets the monster targeting restrictions.",
        true,
    ),
    c(
        &["godmode"],
        "godmode [character/me/crew] [remove afflictions]: toggles invulnerability.",
        true,
    ),
    c(
        &["giveaffliction"],
        "giveaffliction [affliction] [strength] [character] [limb] [relative]: gives an affliction.",
        true,
    ),
    c(
        &["severlimb"],
        "severlimb [character] [limb] [limb]: severs the joint between two limbs.",
        true,
    ),
    c(
        &["makenugget"],
        "makenugget [character]: severs both arms and legs.",
        true,
    ),
    c(
        &["listsuitabletreatments"],
        "listsuitabletreatments [character]: lists treatments by how well they suit the character.",
        true,
    ),
    c(
        &["ragdoll"],
        "ragdoll [character]: toggles forced ragdolling.",
        true,
    ),
    c(
        &["freeze"],
        "Freezes or unfreezes the controlled character.",
        true,
    ),
    c(
        &["teleport", "teleportcharacter"],
        "teleport [character/me/crew] [location]: moves a character to the cursor or a location (see listlocations).",
        true,
    ),
    c(
        &["control"],
        "control [character]: takes control of a character.",
        true,
    ),
    c(
        &["despawnnow"],
        "despawnnow [character]: removes a dead character now (all dead ones without an argument).",
        true,
    ),
    c(
        &["setskill"],
        "setskill [skill/all] [level/max] [character]: sets skill levels.",
        true,
    ),
    c(
        &["givetalent"],
        "givetalent [talent] [character]: gives a talent.",
        true,
    ),
    c(
        &["unlocktalents"],
        "unlocktalents [all/job] [character]: gives every talent of a job.",
        true,
    ),
    c(
        &["togglecampaignteleport"],
        "togglecampaignteleport: a double click on the campaign map takes the crew to a location; with Alt held its level is loaded at once.",
        true,
    ),
    c(
        &["giveexperience"],
        "giveexperience [amount] [character]: gives experience.",
        true,
    ),
    c(
        &["head"],
        "head [id] [hair] [beard] [moustache] [face attachment]: changes the controlled character's head.",
        true,
    ),
    // §10.4 submarine, hulls and items.
    c(&["fixitems"], "Repairs every item to full condition.", true),
    c(&["fixhulls", "fixwalls"], "Repairs every wall.", true),
    c(
        &["cleanhulls"],
        "Removes dirt and paint from every hull.",
        true,
    ),
    c(&["power"], "Powers up the reactor at once.", true),
    c(&["oxygen", "air"], "Fills every hull with oxygen.", true),
    c(
        &["water", "editwater"],
        "Toggles water editing: hold the left mouse button to add water, the right one to remove it.",
        true,
    ),
    c(
        &["fire", "editfire"],
        "Toggles fire editing: click to start a fire.",
        true,
    ),
    c(
        &["explosion"],
        "explosion [range] [force] [damage] [structure damage] [item damage] [EMP] [ballast flora damage]: an explosion at the cursor.",
        true,
    ),
    c(
        &["lock"],
        "Locks or unlocks the submarine's movement on both axes.",
        true,
    ),
    c(
        &["lockx"],
        "Locks or unlocks the submarine's horizontal movement.",
        true,
    ),
    c(
        &["locky"],
        "Locks or unlocks the submarine's vertical movement.",
        true,
    ),
    c(
        &["godmode_mainsub"],
        "Makes the main submarine's walls indestructible (or not).",
        true,
    ),
    c(
        &["teleportsub"],
        "teleportsub [cursor] [submarine]: moves the submarine.",
        true,
    ),
    c(
        &["listlocations", "locations"],
        "Lists the places teleport accepts.",
        false,
    ),
    c(
        &["findentityids"],
        "findentityids [name]: lists the entity ids of matching items, structures and characters.",
        false,
    ),
    c(
        &["dumpids"],
        "dumpids [count] [file]: lists the most recent entity ids.",
        false,
    ),
    // §10.5 camera, rendering and debug drawing.
    c(
        &["freecam", "freecamera"],
        "Detaches the camera from the controlled character.",
        true,
    ),
    c(
        &["setfreecamspeed"],
        "setfreecamspeed [speed]: the free camera's speed factor.",
        false,
    ),
    c(
        &["followsub"],
        "Toggles the camera following the submarine.",
        false,
    ),
    c(&["shake"], "Shakes the camera.", false),
    c(
        &["togglescreenshake"],
        "Turns screen shake on or off.",
        false,
    ),
    c(&["los"], "los [on/off]: line of sight on or off.", true),
    c(
        &["lighting", "lights"],
        "lighting [on/off]: lighting on or off.",
        true,
    ),
    c(
        &["loslightingfreecam"],
        "Toggles line of sight, lighting and the free camera.",
        true,
    ),
    c(
        &["ambientlight"],
        "ambientlight [colour] [add] or restore: changes the ambient light.",
        true,
    ),
    c(
        &["debugdraw"],
        "debugdraw [on/off]: debug drawing of bodies, hulls and AI.",
        true,
    ),
    c(
        &["debugdrawlos"],
        "debugdrawlos [on/off]: debug drawing of line of sight.",
        true,
    ),
    c(
        &["debugwiring"],
        "debugwiring [on/off]: wiring debug mode.",
        true,
    ),
    c(
        &["interactdebugdraw", "debugdrawinteract"],
        "Draws interaction ranges.",
        true,
    ),
    c(
        &["hudlayoutdebugdraw", "debugdrawhudlayout"],
        "Draws the HUD layout areas.",
        false,
    ),
    c(
        &["debugdrawlocalization"],
        "debugdrawlocalization [on/off]: marks texts that do not come from text files.",
        false,
    ),
    c(
        &["devmode"],
        "devmode [on/off]: developer mode (lighting and line of sight off).",
        true,
    ),
    c(&["togglehud", "hud"], "Hides or shows the HUD.", false),
    c(
        &["toggleitemhighlights"],
        "Turns item highlights on or off.",
        false,
    ),
    c(
        &["togglecharacternames"],
        "Shows or hides the names above characters.",
        false,
    ),
    // Objectives HUD (`objectives-hud.md`, user decision 2026-12-20).
    c(
        &["objective", "abyssal.objective"],
        "objective add|complete|fail|remove [id] [parent id]: changes the objective list.",
        true,
    ),
    // Abyssal's own debug commands (§18 decisions 1–2).
    c(
        &["abyssal.aberration"],
        "Toggles chromatic aberration.",
        true,
    ),
    c(
        &["abyssal.loseye"],
        "Places or removes a line-of-sight eye at the cursor (free camera).",
        true,
    ),
    c(
        &["abyssal.door"],
        "Opens or closes the door nearest to the cursor.",
        true,
    ),
    c(
        &["abyssal.doors"],
        "Opens or closes every door and hatch.",
        true,
    ),
    c(
        &["abyssal.breakwalls"],
        "Damages the walls at the cursor (small explosion).",
        true,
    ),
    c(&["abyssal.fire"], "Starts a fire at the cursor.", true),
    c(
        &["abyssal.decal"],
        "abyssal.decal [identifier] [scale] [timer]: adds a hull decal at the cursor (blood by default).",
        true,
    ),
    c(
        &["abyssal.explosion"],
        "The view's debug explosion (a frag grenade's blast) at the cursor.",
        true,
    ),
    c(
        &["abyssal.kit"],
        "abyssal.kit [k/m/y/u/f9/f10/f11]: gives the controlled character a test kit.",
        true,
    ),
    c(
        &["abyssal.lowoxygen"],
        "Sets the controlled character's oxygen to 20.",
        true,
    ),
    c(
        &["abyssal.nextaffliction"],
        "Gives the controlled character the next test affliction.",
        true,
    ),
    c(
        &["abyssal.cycle"],
        "Takes control of the next spawned character, then the free camera.",
        true,
    ),
    // Temporary until outpost merchants spawn (store.md §9.1).
    c(
        &["abyssal.store"],
        "abyssal.store [store key]: opens a store of the current campaign location (temporary, until outpost merchants exist).",
        true,
    ),
];

/// The command list sorted by primary name, ignoring case (§1).
pub fn sorted() -> Vec<CommandDef> {
    let mut list = COMMANDS.to_vec();
    list.sort_by_key(|c| c.primary().to_lowercase());
    list
}

/// Finds a command by any of its names (ignoring case).
pub fn find<'a>(list: &'a [CommandDef], name: &str) -> Option<&'a CommandDef> {
    list.iter().find(|c| c.is(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_unique_and_lower_case() {
        let mut all: Vec<&str> = COMMANDS
            .iter()
            .flat_map(|c| c.names.iter().copied())
            .collect();
        assert!(all.iter().all(|n| *n == n.to_lowercase()));
        let n = all.len();
        all.sort_unstable();
        all.dedup();
        assert_eq!(all.len(), n);
        let list = sorted();
        assert_eq!(
            find(&list, "FIXWALLS").map(CommandDef::primary),
            Some("fixhulls")
        );
        assert!(list.windows(2).all(|w| w[0].primary() <= w[1].primary()));
    }
}
