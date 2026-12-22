# Talents, experience and levels (behaviour spec, index)

Target: game version 1.15.40.0, reference commit 0ff1b79. Covers how a character gains
experience and levels, how levels become talent points, the job talent trees and the rules
for choosing talents, every mechanism a talent can use (stat values, permanent stats,
ability flags, resistances, item stats, recipes, ability groups with their triggers,
conditions and abilities), how talents are stored and re-applied, the remaining talent UI
rules, and the multiplayer boundary. Phase 5 ("campaign").

**Sources**: each part starts with its own list (paths relative to the reference repo
root, abbreviations below); the install's data used is `Content/Talents/` (trees, six
talent files, six talent affliction files), `Content/Items/Jobgear/*/…_talent_items.xml`,
`Content/Items/Medical/buffs.xml` (`mindwipe`; the endocrine booster is in the medic file),
`Content/NPCPrefabs/SpecialNpcs.xml`, `Content/disembarkperks.xml`, `Content/Texts/` (text
keys only).

**Not repeated here** (owned elsewhere, referenced from the parts):

- Talent and tree **data format** (prefab attributes, description construction, sub-tree
  and stage attributes, defaults, load errors) and the **Character tab layout** (stat
  panel, tree rows, slot order, corner icons, colours, footer, reset popup layout):
  `tab-menu.md` §8.1–§8.6 and §8.3.1. Tab button talent dot: `tab-menu.md` §2.4, §3.5.
- **Save format** of `experiencepoints`, `additionaltalentpoints`, `talentResetCount`,
  `refundpoints`, `missionscompletedsincedeath`, `savedstatvalues` and `Talents`:
  `save-format.md` §5.9.1, §5.9.3. This spec adds only the runtime rules around them.
- Effective skill level, skill gain and the stat sum: `character-info.md` §4.5–§4.7
  (§14 is the old hook list this spec replaces).
- Status effects (the `OnAbility` action type, targets, `<GiveExperience>`,
  `<GiveTalentInfo>`, `<RefundTalents>`, `<TalentTrigger>`): `status-effects.md` §3, §4,
  §7.1, §11.6. Afflictions with `<StatValue>` / `<AbilityFlag>` and the `talentbuff`
  type: `afflictions.md`. Talent ability resistances in the damage formula:
  `character-health.md` §5.4. Attack data, talent afflictions, explosions:
  `character-health.md` §5.5, `attacks-and-explosions.md` §5, §9.
- Mission experience, money and reputation formulas: `missions.md` §3.3, §6.6. Round-end
  order (missions, "any/all missions completed", "round end" talents): `round-flow.md`
  §9 (the list at "3. Inside a guard"). Hire price multiplier: `round-flow.md` §16.
- Friendliness between characters: `ai-human.md` §6.1. Property conditionals:
  `conditionals.md`. Floating character messages: `character-hud.md` §10.7.
- Events `CheckTalentAction`, `GiveExpAction`: `event-actions.md` §9.17 and the
  `GiveExpAction` section.

Path abbreviations used in all parts: `S/` = `Barotrauma/BarotraumaShared/SharedSource/`,
`C/` = `Barotrauma/BarotraumaClient/ClientSource/`, `V/` = `Barotrauma/BarotraumaServer/ServerSource/`,
`T/` = `S/Characters/Talents/`, `L/` = `Libraries/BarotraumaLibs/BarotraumaCore/`.

## Parts

| File | Content |
|---|---|
| `01-experience.md` | Experience, levels, level thresholds, talent points (level + additional), every experience source, the gain rule and its multipliers, refund points, reset count, the talent reset (respec) with its experience reduction |
| `02-trees-and-unlocking.md` | Talent prefabs at runtime, trees and their predicates (stage complete/full, sub-tree requirements and blocks), viability of a talent, the selection check, stage states, giving a talent, locked talents, extra talents (outside the tree, resettable), apprenticeship, "all talents unlocked", migrations, load and spawn application, set ordering |
| `03-abilities.md` | The character talent instance, ability groups (effect and interval), activation on unlock and on spawn, triggering, conditions (data/dataless, invert, target types), ability viability, effect delta time, the trigger table (every ability effect type: fire site, receivers, ability object, owning spec) |
| `04-catalogue.md` | Every ability type and every condition type: attributes and defaults, behaviour for each entry point, vanilla usage, which Abyssal systems it needs and whether they exist yet |
| `05-stats-and-effects.md` | Stat values (temporary, saved/permanent with identifier matching), the stat type list with consumers, ability flags, ability resistances, item talent stats (stacking, saving), recipes and store items unlocked by talents |
| `06-ui.md` | Talent UI rules not in `tab-menu.md`: click/selection rules, showcase popups, apply, reset/refund popup behaviour, refresh triggers, unlock and experience messages, console commands |
| `07-multiplayer.md` | Boundary: authority, entity events, client simulation flags, bot talent management, respawn experience retention, disembark perks |
| `08-examples.md` | Worked examples from vanilla data: level arithmetic, a reset, mission experience with talents, two talents per job |

## Terms (used in all parts)

- **Info**: a character's persistent record (`character-info.md` §1). Experience, unlocked
  talents, saved stats, refund points and reset count live on the info and survive death,
  respawn and saving. **Character**: the spawned body; talent **instances**, temporary
  stat values, ability flags and ability resistances live on the character and are
  rebuilt every time a body is spawned.
- **Unlocked talents** (U): the info's set of talent identifiers. **In-tree** = in the
  job's talent tree; **extra** = unlocked but not in the job's tree.
- **Selection** (S): the talent menu's working set = unlocked in-tree talents plus talents
  the player clicked but has not applied (`06-ui.md`).
- **Stage**: one `TalentOptions` row of a sub-tree (`tab-menu.md` §8.3.1). A stage is
  **complete** for a set X when |stage ∩ X| ≥ required, **full** when ≥ max chosen.
- **Talent points**: total = level + additional points; available = max(total − |U ∩
  tree|, 0).
- **Ability group**: an `<AbilityGroupEffect>` (runs when its trigger fires) or
  `<AbilityGroupInterval>` (runs on a timer). **Trigger** = an ability effect type such as
  `OnAttack` (`03-abilities.md` §5). **Ability object** = the data a trigger passes
  (attack data, item, mission, value to modify, …).
- **Friendly crew of C** (`GetFriendlyCrew`): every character in the global character list,
  in list order, that has an info, is not dead, is not a pet and is friendly to C with the
  "same team only" rule of `ai-human.md` §6.1. C itself is included.
- **Session crew**: the crew manager's characters (players and bots, `round-flow.md`).
- **Authority**: single player, or the server. Multiplayer clients skip what the server
  replicates (`07-multiplayer.md`).
- "Content error" = console error (`DebugConsole.ThrowError`); "warning" = console warning.
  Unlike prefab errors, errors raised while building a talent instance happen **at
  runtime** (when a character gets the talent), so they never refuse a package
  (`03-abilities.md` §1.3).

## Short answers

- Level n needs 450n + 250n(n−1) total experience (450, 1400, 2850, 4800, 7250, …); each
  level is one talent point; additional points (≤ 100) come from talents, perks and the
  console.
- A primary sub-tree's stages each need 2 talents and allow up to all of them (vanilla
  max 5–6); specialisations need the primary complete; specialisations block each other
  until the one in progress is **full** (every stage at its maximum), so a second
  specialisation opens only after the first is finished.
- Talents re-apply on every spawn: "first time" effects (permanent stats, talent points,
  item stats to tagged items, submarine upgrades, apprenticeship unlock) run only when the
  talent is unlocked; temporary effects (stats, flags, resistances, metadata) run on every
  spawn.
- A reset (respec, needs a refund point) clears unlocked talents **and all saved stats**,
  then removes experience worth `reset count` levels by a rule that sometimes removes two
  levels and sometimes none (`01-experience.md` §6.3).

## Status in Abyssal (2026-12-22)

Implemented for single player; the dispatcher's design is ADR 0028.

| What | Where |
|---|---|
| Programs of talents, stat names, records, tree rules (`01`, `02` §1–§8) | `crates/abyssal-content/src/talents.rs`, `talents/` |
| Bodies, triggers, conditions, abilities, item stats, resets (`02` §7–§10, `03`, `04`, `05`) | `crates/abyssal-sim/src/sim/talents/` |
| Mission rewards, standing, prices, free upgrades, recipes, locations | `crates/abyssal-world/src/campaign/talents.rs`, `store/price.rs`, `services/refit` |
| Saving and loading | `crates/abyssal-world/src/round/crew.rs`, `campaign/capture.rs` (`<itemstats>`) |
| Character tab (`06`) | `crates/abyssal-ui/src/hud/tab_menu/talents.rs`, `character.rs`; `crates/abyssal/src/view/tab_menu.rs` |
| Console commands | `crates/abyssal/src/view/console.rs` |

Combining genetic materials (`genetics.md` §3) raises its two triggers and reads its two stats since
2026-12-22. Not done: everything of `07-multiplayer.md`.

Deviations: an empty `<itemstats />` is written only when a talent touched the item or the
source had one (`05` §5.4); messages show in the player's HUD and not over other crew
members (`06` §6); the icons of extra talents shrink instead of being scrolled, and the
texts of the reset popup shrink when a translation is too long (user rule on text).

## Implementation order (phases)

Abyssal-internal design: talent instances are ECS data on the character entity in
`abyssal-sim` (one component holding the instances with their mutable state); prefab-level
parsed ability programs live in `abyssal-content` (immutable, shared); triggers are calls
from the systems that own the fire sites (attacks, repairs, missions, …) into one
dispatcher, on the simulation thread only (`AGENTS.md` §4). The shape of the dispatcher is
ADR 0028 (a requirement of it: a `TalentEvents` queue is **not** acceptable for
value-modifying triggers such as `OnAttack` or `OnGainMissionMoney`, which must run
synchronously inside the caller; use a direct function call with `&mut World` access
from the caller's system).

1. **Data**: experience/level arithmetic, talent points, info fields (already parsed by the
   save reader), tree predicates, viability, selection check, stage states
   (`01`, `02` §1–§7). Unit tests only.
2. **Stats**: temporary stat store on the character, saved stats with identifier matching,
   the stat sum of `character-info.md` §4.7 extended, ability flags, ability resistances
   (`05` §1–§4). Wire `GetStatValue` consumers that already exist in phase 4 (skills, speed,
   health, repair, weapons, medical).
3. **Instances and groups**: parse ability groups, activation on unlock/spawn, interval
   updates in the character update (`game-loop.md` §4.2), the dispatcher, conditions and
   the "now" abilities of `04-catalogue.md`; fire sites that exist in phase 4.
4. **UI**: talent menu selection/apply/reset (`06-ui.md`), messages, console commands;
   enables manual testing in `play --sub` with `giveexperience`.
5. **Campaign-dependent** abilities, conditions and stats (missions, money, reputation,
   stores, locations, metadata, upgrades) as those systems land.

## Test plan (cross-part)

Fixtures are hand-written XML (`AGENTS.md` §7): one tree with a primary sub-tree of two
stages (required 2, max 3) and three specialisations of two stages each, one showcase
stage, and a dozen tiny talents using `CharacterAbilityGiveStat`, `GivePermanentStat`,
`ModifyStat` (interval), `ModifyValue`, `ApplyStatusEffects`, a fallback group, a
`maxtriggercount`, an invert condition and a migration.

1. Level/threshold table and talent points (`01` §2, `08` §1): unit tests incl. 0, 449,
   450, 1399, 1400, 27 000, int overflow guard.
2. Gain rule: multiplier truncation, negative results ignored, level-target ability
   (`01` §3, `08` §5.1).
3. Reset: both reduction quirks (`01` §6.3, `08` §2); extra talents survive, resettable
   ones do not; saved stats cleared; `talentbuff` afflictions removed.
4. Tree predicates, viability and selection check against the fixture (`02` §3–§5),
   including block release after a specialisation is full, locked talents, already
   unlocked talents removed from the tree later (still viable).
5. Stage states for every branch of `02` §6; the colour table of `tab-menu.md` §8.3.
6. Group semantics: activation conditions for `None` groups; fallbacks; trigger counts;
   interval timing with `effectdelay`; data conditions in a dataless context (error,
   false); preview runs only value modifiers (`03`).
7. Every catalogue entry marked "now" gets one unit test with the fixture
   (`04-catalogue.md`), and its condition partners.
8. Saved stats: identifier `~` matching, `*` reset, placeholders, `maxvalue`/`setvalue`,
   order on save (`05` §2, `save-format.md` §5.9.3 round trip).
9. Item talent stats: stackable per character, non-stackable keeps the highest, saved
   ones written in `<itemstats>` (`05` §5).
10. Install tests (`#[ignore]`, `ABYSSAL_GAME_DIR`): all 173 vanilla talents build
    instances with **no** errors and no unknown ability/condition names; all 6 trees
    load with 172 tree talents; the round trip of the user's real saves keeps talents,
    saved stats and item stats byte-exact (`save-format.md` §13).
11. Parity (`crates/abyssal-parity`, when the probe exists): unlock sequences and resets
    on a real save compared with the original's saved `<Character>` element; mission XP
    with talents compared with the original's round summary.

## UNVERIFIED (collected; details and exact checks in the parts)

- U1 (`02-trees-and-unlocking.md` §11): the shipped 1.15.40.0 assembly matching reference
  commit 0ff1b79 for the talent code (as for every spec; `random.md` has the general
  check).

## Decisions for the user

None. Every open point is either settled from the reference, the data or the .NET 8
runtime source, or is an Abyssal-internal design choice recorded in the parts
("Abyssal" notes) or for the ADR above.

## Findings for other specs (applied 2026-12-21)

All applied 2026-12-21 after checking the reference: `submarine-format.md` §3.3 step 10 and
`save-format.md` §6.2 (`<itemstats>`); `save-format.md` §5.9.3 (orders); `character-info.md` §14
(pointer, constants kept); `repair-tool.md` §4 step 9 (hook named `OnRepairedOutsideLeak`);
`status-effects.md` §7.4; `attacks-and-explosions.md` §9.3 and `handheld-weapons.md` §4.6.


- `save-format.md` / `submarine-format.md`: an item writes `<itemstats>` (after its
  components and upgrades, before stored swap states) whenever its item stat manager
  **exists**, even when empty; the manager is created lazily on first use (reading an
  engine's, pump's, reactor's, battery's, fabricator's, deconstructor's, repairable's
  adjusted value, or the stack size inside an item's inventory). So many machine items of
  a saved sub get an empty `<itemstats />`. Byte-exact sub regeneration must reproduce
  when it exists (`05-stats-and-effects.md` §5.4). Only saved stats (`save="true"`, vanilla:
  `jengamaster`) are written inside it: `<Stat type talent value/>`.
- `save-format.md` §5.9.3: saved stat values are written in the order of the info's
  stat-type map (insertion order of stat types, a freed slot reused by the next new type,
  .NET 8 dictionary rules) and within a type in insertion order; a talent reset clears the
  whole map (`05-stats-and-effects.md` §2.6). Unlocked talents are written in the info's
  set order (`02-trees-and-unlocking.md` §11).
- `character-info.md` §14: replace the hook list by a pointer to this spec; its §15
  constants "Experience per level" and "Max additional talent points" stay.
- `repair-tool.md`: "repaired outside leak" talents fire when a weld turns a section from
  leaking-from-outside to not leaking (`03-abilities.md` §5); check the spec names the hook.
- `status-effects.md` §7.4: reductions pass the effect's **user** as the "attacker" of the
  reduction, which is what fires the user's `OnReduceAffliction` talents (vanilla
  `nobodyimportantdies`); say so explicitly.
- `handheld-weapons.md` §4.6 / `attacks-and-explosions.md` §9.3: an explosion builds the
  attack data, and so runs `OnAttack`/`OnAttacked` talents, **once per damaged limb**.

## Ledger notes (applied 2026-12-21)

All entries: status `studying`, source `reference`, notes end with the spec path.

- `ledger/characters.toml` — `T/TalentPrefab.cs`, `T/TalentTree.cs`, `T/CharacterTalent.cs`,
  `T/TalentMigration.cs`: "Talent prefabs at runtime, trees, viability, selection check,
  stage states, instances, migrations. (spec: docs/specs/talents/02-trees-and-unlocking.md,
  03-abilities.md §1)"
- `ledger/characters.toml` — `T/AbilityGroups/CharacterAbilityGroup.cs`,
  `CharacterAbilityGroupEffect.cs`, `CharacterAbilityGroupInterval.cs`: "Ability groups:
  parsing, activation, triggering, intervals, fallbacks, trigger counts. (spec:
  docs/specs/talents/03-abilities.md §2–§4)"
- `ledger/characters.toml` — every `T/Abilities/*.cs`, `T/Abilities/CustomAbilities/*.cs`,
  `T/Abilities/AbilityConditionals/**/*.cs`, `AbilityInterfaces.cs`, `AbilityObjects.cs`:
  "Ability/condition <name>. (spec: docs/specs/talents/04-catalogue.md)". Abilities and
  conditions not used by vanilla stay `studying` too (they are specified).
- `ledger/characters.toml` — `S/Characters/CharacterInfo.cs`: add to notes "experience,
  levels, talent points, refund/reset, saved stats, talent load and migrations (spec:
  docs/specs/talents/01-experience.md, 02-trees-and-unlocking.md §9, 05-stats-and-effects.md §2)".
- `ledger/characters.toml` — `S/Characters/Character.cs`: add to notes "talents region:
  give/load/reset talents, stat values, ability flags, ability resistances, friendly crew,
  recipes/store access, ability objects (spec: docs/specs/talents/02, 03, 05)".
- `ledger/root.toml` — `S/Enums.cs`: add to notes
  "AbilityEffectType, StatTypes, ItemTalentStats, AbilityFlags lists (spec:
  docs/specs/talents/03-abilities.md §5, 05-stats-and-effects.md)".
- `ledger/items.toml` — `S/Items/ItemStatManager.cs`: "Item talent stats: stacking keys,
  highest-wins, adjusted values, saving. (spec: docs/specs/talents/05-stats-and-effects.md §5)"
- `ledger/gui.toml` — `C/GUI/TalentMenu.cs`: add to notes "selection, showcase popups,
  apply, reset/refund popup (spec: docs/specs/talents/06-ui.md)".
- `ledger/gamesession.toml` — `C/GameSession/GameSession.cs`: talent dot already noted;
  add "(rules: docs/specs/talents/02-trees-and-unlocking.md §8)".
- `ledger/text.toml` — `S/Text/TextManager.cs`: add to notes "talent description
  construction (spec: tab-menu.md §8.3.1)" if not present.
- `ledger/disembarkperks.toml` — `GiveTalentPointPerk.cs`: "Adds additional talent points
  to each team character at round start. (spec: docs/specs/talents/07-multiplayer.md §6)"
- `ledger/characters.toml` — `C/Characters/CharacterNetworking.cs`,
  `V/Characters/CharacterNetworking.cs`, `S/Characters/CharacterEventData.cs`: add to
  notes "talent/experience/refund/permanent-stat events (boundary: docs/specs/talents/07-multiplayer.md)".
- `ledger/root.toml` — `S/DebugConsole.cs`: add to notes "`givetalent`, `unlocktalents`,
  `giveexperience` (spec: docs/specs/talents/06-ui.md §7)".
- `ledger/utils.toml` — `S/Utils/ToolBox.cs`: add to notes "stat identifier matching with
  `~` (spec: docs/specs/talents/05-stats-and-effects.md §2.2)".
- `ReflectionUtils.cs` (core library) has no ledger entry (library files are listed only
  when ported); the name lookup rule is specified in `03-abilities.md` §1.2.
