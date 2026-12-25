# Campaign interface, part 6: disembark perks (boundary spec)

Part 6 of the campaign interface spec; index: `docs/specs/campaign-ui/README.md`. Answers
whether the 1.x pre-round **disembark perk** selection exists in a single-player campaign of
1.15.40.0 (it does not) and records the data and rules found, so that the multiplayer spec can
start from them. Written in our own words; no code copied.

Target: game version 1.15.40.0, reference commit 0ff1b79.

## Sources

- `S/DisembarkPerks/DisembarkPerkPrefab.cs` (prefab fields, texts)
- `S/DisembarkPerks/PerkBehaviors/PerkBase.cs`, `GiveTalentPointPerk.cs`, `SpawnItemPerk.cs`,
  `SubItemSwapPerk.cs`, `UpgradeSubmarinePerk.cs` (behaviours)
- `S/ContentManagement/ContentFile/DisembarkPerkFile.cs` (content type)
- `S/GameSession/GameSession.cs` (perk collection from the server settings, which game modes
  apply perks, point validation, applying at round start)
- `C/Networking/GameClient.cs`, `V/Networking/GameServer.cs` (the only callers) —
  `V/` = `Barotrauma/BarotraumaServer/ServerSource/`
- `C/Screens/NetLobbyScreen.cs`, `S/Networking/ServerSettings.cs` (the selection UI and
  settings live in the multiplayer lobby)
- Install (read only): `Content/disembarkperks.xml` (27 perks, content type `DisembarkPerks`
  in `Content/ContentPackages/Vanilla.xml`), English texts

## 1. Result

**There is no disembark perk selection and no perk effect in a single-player campaign.**

- The perks a round uses come only from the **server settings** of a network session (the
  selected coalition perks and separatist perks). Without a network session the collection is
  empty.
- Even on a server, perks apply only when the selected game mode is **sandbox**, **mission**
  or **PvP** (or when no mode is known); campaigns never apply them.
- The selection UI is part of the multiplayer lobby's settings, not of any single-player
  screen.

So Abyssal's single-player campaign needs nothing here: no UI, no data use at round start, no
save data (perks are never saved in a campaign save). The content type must still load
(content packages list it) so that mods with perk files are not refused
(`content-packages.md`).

## 2. Data

What a server does with them: `net-pvp.md` §5; the lobby's page: `net-lobby-screen.md` §7.2.

Content type `DisembarkPerks` (file element `<DisembarkPerk file="…"/>` in the package
list). Root `<DisembarkPerks>`; each `<DisembarkPerk>`:

| Attribute | Default | Meaning |
|---|---|---|
| `identifier` | (required) | prefab id; name text `disembarkperk.<id>` (fallback: the id), description `disembarkperkdescription.<id>` (fallback empty) |
| `cost` | 0 | points against the server's allowance |
| `sortcategory` | the identifier | grouping in the lobby list (vanilla: Talents, Diving, Armory, Medbay, Engineering, HullUpgrades, Turrets) |
| `sortkey` | 0 | order within equal category and cost |
| `prerequisite` | none | another perk that must be selected first |
| `mutuallyexclusiveperks` | none | perks that cannot be selected together with it |

Children are **behaviours**, chosen by element name (case-insensitive; unknown names → console
error, skipped), each with its own attributes:

| Behaviour | Attributes | Effect at round start (team's characters, team's sub) |
|---|---|---|
| `GiveTalentPointPerk` | `amount` (0) | each team character's info gains `amount` additional talent points |
| `SpawnItemPerk` | `identifier`, `tag`, `minamount` (0), `perplayer` (0), `prioritycontainertag` | n = max(minamount, ceil(perplayer × team size)) items placed into suitable containers of the spawn location (the outpost in outpost combat, else the sub), in crates, with cargo icons; by identifier, or n random (unsynced) prefabs carrying the tag; errors for missing data |
| `SubItemSwapPerk` | `targetitem`, `replacementitem` | the first item of the sub with the target identifier is replaced by the replacement (with linked items and contained items); "can apply" only if the sub file has such an item |
| `UpgradeSubmarinePerk` | `upgradeidentifier`, `categoryidentifier`, `level` (0) | adds `level` of the module to every wall (wall module) or every accepting item (with connected subs) directly, not through the upgrade store |

Every behaviour reports "cannot apply without a submarine", so in mission/PvP modes whose
missions do not load submarines the perks are skipped and their cost is not counted.

Vanilla costs in file order (`Content/disembarkperks.xml`): Talents 1/2/4 (a prerequisite
chain), Diving 0/2/3, Armory 0/2/3/2, Medbay 0/2/2, Engineering 0/4/2/2/2, HullUpgrades
0/4/3, Turrets 1/2/2/3/3/3 (six perks use `mutuallyexclusiveperks`).

## 3. Ledger notes (applied 2026-12-21)

- `ledger/disembarkperks.toml`: all six entries: add notes "Multiplayer only (server
  settings, sandbox/mission/PvP); not used in single-player campaigns. (spec:
  docs/specs/campaign-ui/06-disembark-perks.md)"; status stays as is (`todo`/`studying`) until
  the multiplayer spec.
