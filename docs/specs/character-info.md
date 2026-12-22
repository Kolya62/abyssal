# Character info, jobs, skills and ID cards (behaviour spec)

Target game version: 1.15.40.0 (reference commit 0ff1b79).

Scope: everything a crew member needs that is not physics, health, animation or drawing:
the **character info** record (identity, appearance choice, name, personality, salary,
job, skills), **job prefabs** (`Jobs.xml`: skill ranges, item sets, job items), **skills**
(roll, effective level, gain), **spawn points with job and ID-card data**, the **ID card**
component's data and access rule, and **how the sub editor's test mode creates and spawns
the crew**. Saving, networking, talents, experience, hiring, death penalties and the
campaign are phase 5 or later and appear only as **hooks** (with the data formats where
saves must keep working both ways).

Related specs: `character-rendering.md` §13 (head presets, `[VAR]` replacement, sprite
tags, attachment lists and their weighted rolls, colours, head sheet cell — not repeated
here), `character-params.md` (species files, `hasinfo`, husks), `character-health.md`
(job vitality modifier §2/§4, skill gain from damage §15.4, CPR §11), `afflictions.md`
(`minskillmultiplier`/`maxskillmultiplier`), `inventory.md` (§6.10 equipping spawned items,
§9 combining, §10.1 job items), `interaction.md` (§3.8 required items/skills, degree of
success), `doors.md` (§5.3 access), `repair.md`, `engine-steering.md`, `turrets.md`,
`handheld-weapons.md` (skill users), `status-effects.md` (`<GiveSkill>`), `conditionals.md`
§4.3 (skill conditionals), `random.md` (streams, `StringToInt`, weighted pick, prefab
`GetRandom`), `submarine-format.md` §3.6 (waypoint attributes), `campaign-setup.md` §6
(crew page uses §5 here), `content-packages.md` §5.2 (prefab overrides), `xml-reading.md`
§4.8 (numeric prefab ids), `world-audio.md` (gendered damage sounds use the head tags).

## Sources

Reference source (paths relative to the reference repo root; `S/` =
`Barotrauma/BarotraumaShared/SharedSource/`, `C/` = `Barotrauma/BarotraumaClient/ClientSource/`,
`V/` = `Barotrauma/BarotraumaServer/ServerSource/`, `L/` = `Libraries/BarotraumaLibs/BarotraumaCore/`):

- `S/Characters/CharacterInfo.cs` (info prefab, creation, names, personality, salary, skill
  gain, experience, identity hash, load/save, rename)
- `C/Characters/CharacterInfo.cs` (skill/experience notifications), `V/Characters/CharacterInfo.cs`
  (skill/experience network events, `ServerWrite` field order)
- `S/Characters/Jobs/JobPrefab.cs`, `S/Characters/Jobs/Job.cs`, `S/Characters/Jobs/Skill.cs`,
  `S/Characters/Jobs/SkillPrefab.cs`, `C/Characters/Jobs/JobPrefab.cs` (outfit preview hook)
- `S/Characters/SkillSettings.cs`, `S/ContentManagement/ContentFile/SkillSettingsFile.cs`,
  `S/ContentManagement/ContentFile/JobsFile.cs`
- `S/Characters/NPCPersonalityTrait.cs`
- `S/Characters/Character.cs` (`Create`, constructor info handling, `GetSkillLevel`,
  `GetStatValue`, `OnWearablesChanged`, skill stat mapping, `GiveJobItems`,
  `GiveIdCardTags`, `Name`, team enum, damage/heal skill gain callers)
- `S/Items/Components/Wearable.cs` (`<SkillModifier>`, variant roll)
- `S/Items/Components/Holdable/IdCard.cs`, `S/Items/Components/ItemComponent.cs`
  (`CheckIdCardAccess`, `HasAccess`, `HasRequiredItems`), `S/Items/RelatedItem.cs`
  (`MatchesItem`), `S/Items/Item.cs` (instance tags), `S/Map/Submarine.cs`
  (`SubmarineSpecificIDTag`, `RequireSubmarineSpecificIdCards`)
- `S/Map/WayPoint.cs` (`Load`, `Save`, `IdCardTags`, `AssignedJob`, `GetRandom`,
  `SelectCrewSpawnPoints`)
- `S/GameSession/GameModes/TestGameMode.cs`, `C/GameSession/GameModes/TestGameMode.cs`,
  `C/Screens/SubEditorScreen.cs` (`TestSubmarine`), `S/GameSession/GameSession.cs`
  (constructor, `StartRound`, `InitializeLevel`), `S/GameSession/CrewManager.cs` (`InitRound`,
  `InitializeCharacter`), `C/GameSession/CrewManager.cs` (`InitSinglePlayerRound`)
- `S/DebugConsole.cs` (`spawn` command: human/job spawns)
- Skill gain callers: `S/Items/Components/Repairable.cs`, `S/Items/Components/Machines/Steering.cs`,
  `S/Items/Components/Turret.cs`, `S/Items/Components/Machines/Fabricator.cs`,
  `S/Map/Structure.cs`, `S/Characters/Animation/HumanoidAnimController.cs`,
  `S/StatusEffects/StatusEffect.cs`, `S/Events/EventActions/GiveSkillExpAction.cs`,
  `S/GameSession/GameModes/Tutorials/TutorialPrefab.cs`
- `S/Prefabs/PrefabCollection.cs` (enumeration, numeric ids), `L/Utils/Identifier.cs`
  (comparison, per-process hash)
- .NET 8 runtime (MIT, tag `v8.0.0`): `System/Collections/Generic/ArraySortHelper.cs`
  and `System/Array.cs` (`List<T>.Sort` with a comparison: introsort, size threshold 16)

Install data: `Content/Jobs.xml`, `Content/SkillSettings.xml`,
`Content/Characters/Human/Human.xml`, `Content/Characters/Human/names.xml`,
`Content/Characters/Human/PersonalityTraits.xml`, `Content/Items/idcard.xml`,
`Content/Items/Jobgear/**` (job outfits, `<SkillModifier>`), `Content/Items/Tools/tools.xml`,
`Content/Items/Jobgear/misc.xml` (headset), `Content/Submarines/Humpback.sub` (spawn
points), `DLC/Home & Harbor/Content/Jobs.xml`.

---

## 1. The character info record

A character info belongs to a character species and outlives the character body: it is
what the crew list, saves and the network carry between rounds. A character may have none
(most creatures). Fields (the record, not a class layout):

| Field | Meaning | New info | Notes |
|---|---|---|---|
| species | species identifier | constructor | must name a character prefab; else the info stays empty (§5.1) |
| has specifier tags | species root attribute `specifiertags` (legacy `genders`, `races`), default false | from the species file | only then are head, colours, job, name and salary filled |
| head | head preset + hair/beard/moustache/face-attachment indices + hair, facial hair and skin colours | §5 | `character-rendering.md` §13 |
| name | display name (string) | §5.3 | may be renamed |
| original name | the name at creation | = name unless given | "has nickname" = name ≠ original name |
| title | localized title (NPC prefabs only) | — | hook |
| human prefab ids | (NPC set, NPC id) | empty | NPC prefabs (AI/outpost spec) |
| job | actual job (§3, §4) | §5.2 | plus an optional temporary **job override** (§5.8) |
| salary | int | §5.6 | |
| personality trait | prefab reference or none | §5.5 | |
| team | `None` 0, `Team1` 1, `Team2` 2, `FriendlyNPC` 3 | `None` | set by the spawner (§10) |
| info id | 16-bit, non-persistent | counter (§5.7) | |
| experience, additional talent points, unlocked talents, refund points, reset count, saved stat values, missions since death | `talents/` | 0 / empty | §14 |
| start items given | bool | false | true after the first spawn (§10.4) |
| inventory / health / order data | saved XML kept for the next spawn | none | hooks §12 |
| permanently dead, bot status, renaming enabled, cause of death, new hire, pending spawn | campaign/multiplayer | defaults | hooks |
| sprite tags | from the head sprite file name | `character-rendering.md` §13.1 | |

"Is male" / "is female" = the head preset's tag set contains `male` / `female`
(case-insensitive). Everything gendered (names §5.3, damage sounds, pronouns) goes through
the head preset tags, never through a separate gender field.

---

## 2. Species data used by character info

From the species' main config element (`character-params.md`):

- `specifiertags` / `genders` / `races` (bool, first present wins, default false).
- `haircolors`, `facialhaircolors`, `skincolors`: weighted tuple lists `(#rrggbb, weight)`;
  defaults (`WhiteSmoke`, 100), (`WhiteSmoke`, 100), ((255, 215, 200), 100).
- `<Heads>`, `<Vars>`, `<MenuCategory var>`, `<Pronouns vars>`, `<HeadAttachments>`:
  `character-rendering.md` §13. A species with specifier tags but no `<Heads>` element is a
  load error for that character prefab ("no heads configured").
- `<names path="…"/>` (preferred) or legacy `<name firstname="…" lastname="…"/>` (§5.3).

Vanilla human (`Human.xml`): specifier tags on; 32 head presets in XML order
`head1,male` … `head16,male`, then `head1,female` … `head16,female`; 16 skin colours
(weight 100 each; one colour appears twice, so it has double probability), 16 hair and 16
facial hair colours (weight 100 each); names from `Content/Characters/Human/names.xml`.

---

## 3. Job prefabs (`Jobs` content files)

### 3.1 File loading

A `Jobs` file's root (any name) is walked element by element:

- `ItemRepairPriorities` (case-insensitive): each child is a repair priority prefab keyed by
  its `tag` attribute with `priority` (float; missing or negative → warning "priority
  missing", value kept). Used by the AI (hook).
- `Override` (case-insensitive): its children are loaded the same way as overrides
  (recursively, so nested containers work).
- Any other element is a **job prefab**, identifier = attribute `identifier`. Prefab
  collection rules (duplicates, overrides, `<Clear>`): `content-packages.md` §5.2.

Every job prefab gets a 32-bit numeric id (`xml-reading.md` §4.8) used by the network and
by random picks over the collection (§3.6).

### 3.2 Job attributes

Read with the usual case-insensitive attribute rules (`xml-reading.md`):

| Attribute | Type | Default | Use |
|---|---|---|---|
| `identifier` | identifier | — | key; texts `JobName.<id>`, `JobDescription.<id>` |
| `uicolor` | colour | `1,1,1,1` (white) | job name colour in UI |
| `idlebehavior` | `Patrol`, `Passive`, `StayInHull`, `Active` | `Passive` | AI idle (hook) |
| `onlyjobspecificdialog` | bool | false | NPC conversations (hook) |
| `initialcount` | int | 0 | crew members of this job in a new single-player crew (campaign setup, test mode §10) |
| `campaignsetupuiorder` | int | 10 | campaign setup column order |
| `allowalways` | bool | false | multiplayer job assignment (hook) |
| `maxnumber` | int | 100 | multiplayer job assignment (hook) |
| `minnumber` | int | 0 | multiplayer job assignment (hook) |
| `minkarma` | float | 0 | multiplayer (hook) |
| `pricemultiplier` | float | 1.0 | hiring cost and salary (§5.6) |
| `vitalitymodifier` | float | 0 | added to max vitality (`character-health.md`) |
| `hiddenjob` | bool | false | not selectable by players; excluded from random jobs (§3.6) |

Children (element name compared case-insensitively; unknown children ignored):

- `<ItemSet>`: one **item set** (job variant). Item sets are numbered 0, 1, 2 … in document
  order; the number of item sets is the job's **variant count** (0 allowed).
- `<Skills>`: **every** child element (whatever its name) is a skill prefab (§4.1).
- `<AutonomousObjectives>`: children `identifier` (legacy `aitag`), `option`,
  `prioritymodifier` (default 1, negative → 0), `ignoreatoutpost`, `ignoreatnonoutpost`
  (AI hook).
- `<AppropriateOrders>` or `<AppropriateObjectives>`: children's `identifier` (AI/orders hook).
- `<JobIcon>`, `<JobIconSmall>`: the first child is a sprite (UI hook).

The **primary skill** is the first skill prefab (after sorting, §4.1) with `primary="true"`,
if any.

### 3.3 Job items

Inside an `<ItemSet>`, `<Item>` children (case-insensitive name) are read recursively; a
nested `<Item>` is a **child job item** of the enclosing one:

| Attribute | Type | Default | Meaning |
|---|---|---|---|
| `identifier` | identifier | — | item prefab |
| `identifierteam2` | identifier | empty | used instead when the character is on `Team2` |
| `showpreview` | bool | true | shown in job previews (UI hook) |
| `gamemode` | `Any`, `PvP`, `PvE` | the parent job item's mode, else `Any` | `PvP`: only in PvP modes; `PvE`: only outside them |
| `amount` | int | 1 | how many to create |
| `equip` | bool | false | equip on spawn (`inventory.md` §6.10) |
| `outfit` | bool | false | the item shown as the job's outfit in previews (UI hook) |
| `infinite` | bool | false | AI may use it without consuming (AI hook) |

Errors while reading (each a reported content error):

- an `<Item>` with a `name` attribute: "use identifiers instead of names"; the element
  **and its children** are skipped;
- an `<Item>` with an empty `identifier`: reported; the element is skipped but its children
  are still read, **as root items** of the set (they get no parent).

The item set keeps the items in document order (depth-first: a parent before its children).

### 3.4 Effective identifier of a job item

For a character on team T in a mode that is PvP or not:

1. `PvP` items outside PvP and `PvE` items in PvP → **none** (nothing is created, and the
   item's children are not created either).
2. Otherwise: if T is `Team2` and `identifierteam2` is set → `identifierteam2`; else
   `identifier`.

Single player, editor test mode and the campaign are not PvP; their characters are on
`Team1`.

### 3.5 Vanilla jobs (`Content/Jobs.xml`)

| Job | init | order | price× | vit. | idle | item sets | skills (level range; price× if not 15) |
|---|---|---|---|---|---|---|---|
| captain | 1 | 0 | 1.3 | 0 | StayInHull | 3 | helm 40–50 primary (20), weapons 25–35, mechanical 15–25, electrical 15–25, medical 5–10 (10) |
| engineer | 1 | 1 | 1 | 0 | Active | 2 | electrical 40–50 primary (20), mechanical 25–35, weapons 15–25, medical 15–25, helm 5–10 (10) |
| mechanic | 1 | 2 | 1 | 0 | Active | 2 | mechanical 40–50 primary (20), electrical 25–35, weapons 15–25, medical 15–25, helm 5–10 (10) |
| securityofficer | 0 | 10 | 1.15 | 0 | Patrol | 3 | weapons 40–50 primary (20), medical 25–35, mechanical 15–25, electrical 15–25, helm 5–10 (10) |
| medicaldoctor | 0 | 10 | 1.15 | 0 | Active | 2 | medical 40–50 primary (20), weapons 15–25, mechanical 15–25, electrical 15–25, helm 5–10 (10) |
| assistant | 0 | 10 | 0.8 | 0 | Active | 1 | weapons 20–30, mechanical 20–30, electrical 20–30, medical 20–30, helm 17.5–20 (`allowalways`) |

Every vanilla skill has a `pvplevel` (50–70), used only in PvP. Hidden vanilla jobs
(initial count 0): watchman (1 set, no skills), commoner, prisoner (no sets, no skills), vip
(1 empty set), vipsecurityofficer, outpostsecurityofficer (vitality +10), outpostmanager,
farmer (6 skills incl. `farming`), killer, structuredefender. Home & Harbor adds 8 hidden
jobs (`outpostdweller` with 7 skills incl. `farming`, `hospitality`; seven `dweller_*` jobs
without skills or sets), none with an initial count.

Vanilla item sets (PvE view; `equip` marked E, child items in brackets):

- mechanic (both sets): idcard E; baseballcap E; bluejumpsuit1 / bluejumpsuit2 E outfit;
  headset E; toolbelt E; wrench; screwdriver; weldingtool [weldingfueltank];
  plasmacutter [oxygentank]. PvP only: divingknife, revolver [6 × revolverround].
- engineer: idcard E; orangejumpsuit1/2 E outfit; headset E; toolbelt E; wrench;
  screwdriver; fuelrod.
- captain: idcard E; captainscap1/2/3 E; captainsuniform1/2/3 E outfit; headset E;
  captainspipe [pipetobacco] (PvE); revolver [6 × revolverround] (any mode).
- securityofficer: securityuniform1/2/3 E outfit; idcard E; headset E; divingknife (any);
  handcuffs; stunbaton [batterycell].
- medicaldoctor: idcard E; doctorsuniform1/2 E outfit; headset E; syringegun;
  antibleeding1; antidama1.
- assistant: idcard E; assistantclothes E outfit; wrench; screwdriver; headset E.

Team 2 variants (`identifierteam2`) replace hats and uniforms with separatist/pirate gear.

### 3.6 Random job

"A random job" = the prefab collection's random pick (`random.md` §3.4: prefabs sorted by
numeric id, then one `Range(0, count)` draw) among **non-hidden** jobs, then a variant
`Range(0, variant count)` on the same stream (0 when the job has no item sets: the draw
still happens), then the job's skills (§4.2).

Note: plain enumeration of the job collection (used e.g. by campaign setup) follows the
internal concurrent dictionary keyed by identifier, whose hash is the .NET per-process
randomized string hash, so that order is **not stable between runs**. Only the paths that
sort (random picks by numeric id, test mode by identifier §10.1) are deterministic.

---

## 4. Skills

### 4.1 Skill prefabs

Each child of a job's `<Skills>`:

| Attribute | Type | Default | Meaning |
|---|---|---|---|
| `identifier` | identifier | empty | skill id; texts `SkillName.<id>`, `SkillDescription.<id>` (optional) |
| `level` | range | (0, 0) | initial level range outside PvP |
| `pvplevel` | range | = `level` | initial level range in PvP |
| `pricemultiplier` | float | **15** | weight of this skill in salary/hiring cost (§5.6) |
| `primary` | bool | false | primary skill of the job |

Range parsing: if the text contains a comma it is a 2-vector (`min,max`, `xml-reading.md`
vector rules); otherwise a single invariant-culture float in .NET's permissive "any"
number style (surrounding white space, sign, decimal point, exponent, parentheses for
negatives, currency symbol) gives (v, v); anything else → the default.

**Sort**: after reading, the job's skill list is sorted by the **non-PvP minimum level,
descending**, with the .NET 8 `List.Sort` algorithm, which is not stable in general. Its
exact behaviour for lists up to 16 entries (all real jobs):

- 0 or 1 entries: unchanged.
- 2 entries: swap if the first has the smaller minimum.
- 3 entries: three compare-and-swap steps on positions (0,1), (0,2), (1,2), each swapping
  when the left one has the smaller minimum. This can reorder equal minimums: minimums
  (5, 5, 10) in XML order A, B, C end as C, B, A.
- 4 to 16 entries: insertion sort that moves an entry left only past entries with a
  strictly smaller minimum, i.e. **stable**.
- More than 16: introsort (median-of-three pivot, heap sort fallback); reproduce exactly if
  a mod ever needs it, otherwise treat as unspecified order for equal minimums.

Float comparison of the minimums is .NET's total order (NaN sorts below every number).
The sorted order is the order in which skills are **rolled** (§4.2) and stored.

Vanilla: every job's XML order is already sorted; equal minimums (e.g. 15–25 twice) keep
XML order. Home & Harbor `outpostdweller`: farming, hospitality (10), then weapons,
mechanical, electrical, medical, helm (5) in XML order.

### 4.2 Rolling skills (new job)

For a job prefab, a variant and a stream S: for each skill prefab in sorted order, if the
caller supplied a fixed skill with that identifier it is copied; otherwise
level = `Range(min, max, S)` (float helper, `random.md` §3.3: one draw, double arithmetic,
one rounding to float; one draw even when min = max). Skills live in a map keyed by
identifier that **keeps insertion order** (supplied skills first, then rolled ones) — this
order is the save order (§12.1).

### 4.3 Skill record and limits

- Level: float. "Highest level during the round" tracks the maximum ever assigned (death
  penalty hook).
- **Increase** by v (with "may exceed default maximum" flag): max = 200 (`MaximumSkillWithTalents`)
  if the flag is set, else **100**. If the level is already above that max and v > 0:
  unchanged (levels set above the max by console stay). Otherwise level =
  clamp(level + v, 0, max).
- Icon: skills `electrical`, `helm`, `mechanical`, `medical`, `weapons` borrow the icon of
  `engineer`, `captain`, `mechanic`, `medicaldoctor`, `securityofficer`; others use UI style
  `SkillIcon.<id>` (UI hook).
- **Outpost skills**: the skill settings list `OutpostSkills` (vanilla `farming;hospitality`);
  UI lists may hide them (hook).

### 4.4 Skill settings (`SkillSettings` content file)

One prefab (overridable: a root `<Override>` wraps it). Attributes (code default →
vanilla value):

| Attribute | Default | Vanilla | Use |
|---|---|---|---|
| `SingleRoundSkillGainMultiplier` | 4 | **5** | multiplies every `SkillIncreasePer…` value below **unless the game mode is a campaign** (test mode, sandbox, missions: ×5) |
| `SkillIncreasePerRepair` | 5 | 40 | `repair.md` |
| `SkillIncreasePerSabotage` | 3 | 3 (absent) | `repair.md` |
| `SkillIncreasePerCprRevive` | 0.5 | 40 | `character-health.md` CPR |
| `SkillIncreasePerRepairedStructureDamage` | 0.0025 | 0.1 | wall repair |
| `SkillIncreasePerSecondWhenSteering` | 0.005 | 0.6 | `engine-steering.md` |
| `SkillIncreasePerFabricatorRequiredSkill` | 0.5 | 2 | fabricator spec |
| `SkillIncreasePerHostileDamage` | 0.01 | 0.25 | `character-health.md` §15.4 |
| `SkillIncreasePerSecondWhenOperatingTurret` | 0.001 | 0.1 | `turrets.md` |
| `SkillIncreasePerFriendlyHealed` | 0.001 | 2.0 | healing |
| `AssistantSkillIncreaseMultiplier` | 1.1 | 1.0 | §4.6 |
| `MaximumSkillWithTalents` | 200 | 200 | §4.3 |
| `SkillIncreaseExponent` | 1.5 | 1.5 | §4.6 |
| `OutpostSkills` | empty | `farming;hospitality` | §4.3 |

### 4.5 Effective skill level (the skill check)

Every skill check in the game (degree of success, required skills, conditionals, reload,
steering, CPR, …) reads the character's **effective** level for an identifier:

1. No info or no job → **0** (nothing else applies).
2. base = the job's level for that skill (0 if the job lacks it; empty identifier → 0).
3. **Override stat** (talents/afflictions, phase-5 data): for `helm`, `medical`, `weapons`,
   `electrical`, `mechanical` the stat `<Skill>SkillOverride`; if its value (§4.7) > base,
   base = that value.
4. Multiply by each affliction's skill multiplier (`afflictions.md`: 1 below the activation
   threshold or without an active effect, else lerp(min, max, strength factor)), in health
   container order.
5. Add the **wearable skill modifiers** for that identifier (below).
6. Add the stat `<Skill>SkillBonus` for the five standard skills (§4.7).
7. Result max(…, 0). There is **no** upper clamp: 100+ is possible (degree of success may
   exceed 1, `repair.md`).

Wearable skill modifiers: rebuilt whenever the character's worn items change. Walk the
inventory slots in index order, skipping `Any` and hand slots; each distinct wearable
component counts once (an item occupying several slots is counted once), and only if its
required contained items are present (hook, item spec). Each `<SkillModifier
skillidentifier="…" skillvalue="…"/>` child of the `<Wearable>` (values of repeated
identifiers in one wearable add up) adds to a per-identifier sum. The same walk sums
`<StatValue stattype value>` children into the wearable stat values (§4.7).

Vanilla job gear with skill modifiers: `baseballcap` (mechanical +10, mechanic's head),
`assistantclothes` (+5 to all five skills); other outfits have none.

### 4.6 Skill gain

Two entry points on the info (no character needed, but then talent effects are skipped):

**Apply skill gain** (identifier, base gain g, max gain m = 2 unless the caller says
otherwise): current = the **job's** level (not the effective level);
divider = max(current, 15) ^ `SkillIncreaseExponent` (single-precision power);
increase = min(g ÷ divider, m); then **increase skill level** with it.

**Increase skill level** (identifier, v):

1. No job → nothing. On a multiplayer **client** → nothing (server authority; the server
   sends the result, §13).
2. Job identifier `assistant` → v × `AssistantSkillIncreaseMultiplier`.
3. With a character: v × (1 + stat `SkillGainSpeed`), then for the five standard skills
   × (1 + stat `<Skill>SkillGainSpeed`) (§4.7; 0 without talents).
4. Increase the job's skill (§4.3) with "may exceed default maximum" = the character has the
   ability flag `GainSkillPastMaximum` (phase 5; false). A job lacking the skill **gains
   it**, with level = v (unclamped first value).
5. With a character, if the integer part of the level rose: increase again by stat
   `ExtraLevelGain`; run the ability hooks "on gain skill point" for the character and
   "on ally gain skill point" for its friendly crew (phase 5).
6. Notification hook (§13): client shows "+N <SkillName>" when the integer part rose
   (orange when the change was ≥ 1 in one step, else green), or a signed two-decimal
   message when the caller forces a notification and |change| > 0.01; nothing for
   `FriendlyNPC` infos or infos of another team than the controlled character's.

**Set skill level** (console, tutorials, network): sets the level directly (adds the skill
if missing, via the increase rule with v = level), then the notification hook.

Gain sites (data and formulas live in the named specs; listed so the hooks are complete):

| Site | Skill | Base gain | Spec |
|---|---|---|---|
| Finishing a repair | each required skill | `SkillIncreasePerRepair` (apply) | `repair.md` §7 |
| Sabotage | each required skill | `SkillIncreasePerSabotage` (increase) | `repair.md` |
| Steering manually | helm | per second, × speed² | `engine-steering.md` |
| Operating a turret | weapons | per second | `turrets.md` |
| Fabricating | each required skill | × required level | fabricator spec |
| Damaging hostiles | medical/weapons by damage type | × damage, max 1 | `character-health.md` §15.4 |
| Healing friendlies | medical | × health gained (+ buff strength × `medicalskillgain`) | `character-health.md` §15.4 |
| CPR revive | medical | `SkillIncreasePerCprRevive` | `character-health.md` CPR |
| Repairing walls | mechanical | × repaired damage | wall repair (welder) spec |
| `<GiveSkill>` | any | amount (apply if `proportional`, else increase) | `status-effects.md` |
| Event action `GiveSkillExp` | any | amount (increase) | events (phase 5) |
| Talent abilities | any | various | `talents/04-catalogue.md` |

### 4.7 Stat values (hook)

A character's stat value for a stat type = its own talent/ability stats + the health
container's affliction stats + the info's saved stats + the wearable stats (§4.5) + held
items' `Holdable` stats; 0 without info. All sources except wearables, afflictions and
held items are phase-5 talent data; until then the sum is wearables + afflictions + held
items. Stat type names used here: `SkillGainSpeed`, `HelmSkillGainSpeed`,
`WeaponsSkillGainSpeed`, `MedicalSkillGainSpeed`, `ElectricalSkillGainSpeed`,
`MechanicalSkillGainSpeed`, `ExtraLevelGain`, `<Skill>SkillOverride`, `<Skill>SkillBonus`
(skills helm, medical, weapons, electrical, mechanical), `ExperienceGainMultiplier`.

---

## 5. Creating a new character info

Inputs: species, optional name, optional original name, optional **job** (ready-made) or
**job prefab**, variant (default 0), stream S (default **unsynced**), optional NPC ids.
`random.md` §3 for every draw named here.

### 5.1 Steps, in order

1. Info id from the counter (§5.7). Species stored. Find the species' character prefab;
   none → the info stays empty (no head, no job, no name; the character falls back to its
   species name as display name).
2. If the species has **no** specifier tags: stop here (creatures with `hasinfo`).
3. Colour lists read (§2).
4. **Head preset**: `GetRandom` over the preset array on S (1 draw).
5. **Attachments** and **colours** on S: hair, beard, moustache, face attachment (one
   weighted draw each), then hair colour, facial hair colour, skin colour (one weighted draw
   each) — `character-rendering.md` §13.3.
   Abyssal: a caller may supply a ready head (preset, attachments, colours) instead —
   the New Game panel's appearance (`campaign-setup.md` §6.4), whose infos the original
   creates in the panel itself; then steps 4–5 make no draws.
6. **Job**: a supplied job is used as is (no draws). Else, with a job prefab: a new job
   with that variant, skills rolled on **S** (§4.2). Else: a random job (§3.6) on the
   **unsynced** stream regardless of S.
7. **Name**: the supplied name if not empty (no draws); else generated on S (§5.3).
8. NPC name and title from texts when NPC ids are set (`npctitle.<npc>`, falling back to the
   NPC prefab's store identifiers' titles; `charactername.<npc>` replaces the name if that
   text exists) — NPC hook.
9. **Personality trait** (§5.5).
10. **Salary** (§5.6).
11. Original name = the supplied original name if not empty, else the name.

Draw count on S for a human with a job prefab and no name: 1 + 4 + 3 + (skill count) +
(name placeholder elements, §5.3) = vanilla **15** (5 skills, first and last name). Callers
(`character-rendering.md` §13.3 lists them) pass S = unsynced except NPC prefabs.

### 5.2 The job's variant

The variant is stored on the job and selects the item set (§8). It is a number, not
validated: a variant ≥ the item set count gives no items.

### 5.3 Name generation

1. Names element: the species' `<names>` child, else legacy `<name>`.
2. If it has a non-empty `path` (content path): load that XML file; its root is the name
   table.
3. Otherwise (legacy): a table with format `[firstname] [lastname]` filled from two text
   files given by `firstname` and `lastname` (content paths, with `[VAR]` replacement from
   the head preset, `character-rendering.md` §13.1), one entry per line, if **both** files
   exist; else the vanilla table `Content/Characters/Human/names.xml`.
4. Name = the root's `format` attribute (default empty).
5. Group the root's children by element name (case-insensitive), groups ordered by first
   appearance. A child joins its group only if its `tags` (identifier list; none = always)
   are all in the head preset's tag set; its value is the `value` attribute (default empty).
   A group whose children are all filtered out still exists (empty).
6. For each group in order: pick `GetRandom` on S from its list (1 draw; **no** draw for an
   empty list, which yields an empty replacement) and replace every
   `[<group name>]` in the name, case-insensitively, with it. A draw happens even if the
   format does not contain that placeholder.

Vanilla `names.xml`: format `[firstname] [lastname]`; `firstname` entries: 4 untagged,
205 `female`, 229 `male` (so 209 candidates for female heads, 233 for male, in XML order);
262 untagged `lastname` entries. Two draws: `Range(0, 233 or 209)` then `Range(0, 262)`.

### 5.4 Loading a name for a saved info without one

When a saved info has an empty name and the species has a `<names>` element (only that
name, not legacy `<name>`), a name is generated by §5.3 on the **server-and-client** stream
(quirk; it shifts the synced stream).

### 5.5 Personality trait

Personality trait prefabs (`NPCPersonalityTraits` files, `<PersonalityTrait>` with
`identifier` (legacy `name`), `alloweddialogtags`, `commonness` default 1) are picked
**deterministically**:

1. seed text = name + the head preset's tags **sorted** (identifier comparison:
   culture-invariant, case-insensitive) and concatenated without separator;
2. a dedicated game MT seeded with `StringToInt(seed text)` (`random.md` §2, §4.1);
3. weighted pick (`random.md` §3.5) over all traits ordered by numeric id, weight
   `commonness`.

So the trait changes with the name and the head; a rename later does not re-roll it.

Display name: text `personalitytrait.<identifier>`, falling back to the identifier.
Legacy: a trait with a `name` attribute uses that value literally (no text lookup) as its
display name, and as its identifier when `identifier` is missing. Vanilla traits have
`identifier` only (e.g. `personalitytrait.laid-back`).

Vanilla: 8 traits; ordered by numeric id they are joker 0.5, laid-back 1, professional 1,
rude 1, brokenenglish 0.5, crazy 0.5, fearful 0.5, tough 1 (total 6).

### 5.6 Salary

salary = (int)(base + Σ over the job's skills of (int)(level × skill price multiplier) ×
job price multiplier × salary multiplier), base 0 and salary multiplier 1 by default;
products in single precision, truncation toward zero. 0 without a name or a job. Used for
hiring (phase 5); computed at creation, saved.

### 5.7 Info id

A process-wide 16-bit counter starting at 1: each new info takes the current value and the
counter increments, skipping 0 when it wraps. Loading a saved info also takes and
increments the counter but **without** the zero skip (quirk). Not saved; multiplayer uses
it to match infos in round summaries (hook).

### 5.8 Job override (hook)

A temporary job may be laid over the actual job (events). While set, "the job" means the
override; skills are copied to the override when it is set and copied back when it is
cleared and before saving. Phase 5 / events.

### 5.9 Identity hash

Used by saves to refer to characters (order givers, pet owners, persistent event tags,
cargo buyers) and by hiring UI:

hash(name) = `StringToInt(name + sorted head tags concatenated)` (as §5.5) XOR
(hair index << 12) XOR (beard index << 18) XOR (moustache index << 24) XOR
(face attachment index << 30) XOR `StringToInt(job identifier as written)` if there is a
job. 32-bit wrapping shifts. Two variants: with the current name and with the original
name.

---

## 6. Spawning a character body from an info

`Character.Create(info, position, seed)` (`character-params.md`, `ragdoll.md`):

- The species comes from the info; the **seed text is the info's name** for crew spawns
  (test mode, campaign, respawns); the construction MT is seeded with `StringToInt(seed)`
  (`character-health.md` §2.1: inventory/health element picks; humans have one of each,
  so no draws).
- The character's **team = the info's team** at creation; "new hire" is cleared.
- A human spawned without an info gets a new one (species `human`, §5 with no job: random
  job). Any other species with `hasinfo` gets one for its species (non-husked species for
  husks, `character-params.md` §4.4) — no head/job unless the species has specifier tags.
- Display name = the info's name if not blank, else the species name. Disguise hook: when
  the character hides its face and disguises are allowed, others see the name stored on
  the ID card in its card slot, or `???` without one (HUD/affliction `disguised` hook).
- Vitality: job `vitalitymodifier` (`character-health.md`).

---

## 7. Spawn points (waypoints with job and ID-card data)

Waypoint attributes (`submarine-format.md` §3.6) relevant here:

| Attribute | Meaning |
|---|---|
| `spawn` | spawn type; crew uses exactly `Human` |
| `job` | assigned job prefab; an unknown identifier reports "couldn't find a job prefab" and leaves the point without a job |
| `idcardtags` | comma list; each entry trimmed and lowercased; added as tags to ID cards (§9.2) |
| `idcarddesc` | text; becomes the ID card's description |
| `tags` | identifiers (spawn point tags for events/PvP) |

Saving writes `idcarddesc` only if not blank, `idcardtags` only if non-empty (joined with
`,`), `job` only if set. `IsDisabled` does not affect crew spawn point selection.

### 7.1 Choosing crew spawn points in the main sub

Input: the crew infos in crew order, the main submarine.

1. Candidates = every waypoint of that submarine (all spawn types, also paths), in the
   global waypoint list order. If the submarine has a forced outpost-module list, use and
   clear it instead (outpost modules, hook).
2. **Shuffle** the candidates on the unsynced stream (`random.md` §3.4: count − 1 draws).
3. Unassigned = the candidates whose spawn type is exactly `Human`, in shuffled order.
4. First pass, crew order: give each member the first unassigned point whose job is the
   member's job prefab (same prefab object), and remove it from the unassigned list.
5. Second pass, crew order, members still without a point:
   a. the first `Human` point (shuffled order) with the member's job, even if already taken;
   b. else, if there are `Human` points without a job: pick one with
      `Int(count)` on the **server-and-client** stream;
   c. else: a random waypoint of that submarine whose spawn type is exactly `Human` (any
      job, i.e. a point of another job), on the server-and-client stream (filtered
      `GetRandom`, 1 draw; none without such points);
6. Still none → warning "couldn't find a waypoint for <name>", use the first waypoint in the
   global list.

The result is one point per member (members may share points).

---

## 8. Giving job items

For a character with info and job, at a spawn point P (may be none), PvP flag:

1. If the info has NPC ids and that NPC prefab gives its own items successfully → done (NPC
   hook). Otherwise:
2. Take the job's item set for its **variant**; none → nothing.
3. For each **root** job item in set order, `amount` times: create it (§8.1).
4. Traitor hook: if the session has traitors enabled and the character is security
   (`securityofficer`, `vipsecurityofficer`, `outpostsecurityofficer`), spawn the item tagged
   `traitorguidelinesforsecurity` into its inventory (phase 5).

### 8.1 Creating one job item (recursive)

1. Effective identifier (§3.4); none → stop (children are skipped too).
2. Find the item prefab by identifier, else by name; none → error "tried to spawn <job>
   with the item <id>, matching item prefab not found", stop.
3. Create the item at the character's position, outside any submarine. Creating an item
   with a `Wearable` draws its sprite variant from the **server-and-client** stream
   (`Range(1, variants + 1)`, 1 draw even with 0 variants; item spec). Server: a spawn
   event first (network hook).
4. Put it in the inventory: `equip` → the equip placement of `inventory.md` §6.10 with "no
   user", and the item's "unequip automatically" flag cleared; else the automatic put with
   the item's allowed slots (`inventory.md` §6.4). A failed put leaves it loose.
5. **Wearable variant interplay**: let J = the job's variant, W = the wearable's variant
   count. If 0 < J ≤ W → the wearable's variant = J. Otherwise the wearable keeps its rolled
   variant, and if W > 0 and J = 0 → **the job's variant becomes the wearable's** (affects
   later items of the set only through their own wearables, and the saved variant).
   Vanilla job wearables have no variants, so nothing changes.
6. ID card component → initialise it (§9.2) with P and the character.
7. Every `WifiComponent` of the item → team = the character's team (radios, headset).
8. If this job item has a parent job item, the item is **combined** into the parent's item
   (`inventory.md` §9; user none), e.g. fuel tank into welder.
9. For every job item of the set whose parent is this job item (set order), `amount` times:
   recurse with this item as parent.

Item ids are allocated in this creation order (depth-first).

---

## 9. ID cards

### 9.1 Component data (`<IdCard>`, saved per item instance)

All are saved on the item and always read from the instance (the prefab's values are
only defaults):

| Property | Type | Default | Meaning |
|---|---|---|---|
| `TeamID` | team | `None` | team of the owner |
| `SubmarineSpecificID` | int | 0 | non-zero: card bound to a submarine |
| `RestrictToSpecificSubmarine` | bool | true | non-zero id: true → works only in that sub; false → also grants that sub, otherwise normal |
| `OwnerTags` | identifier list | empty | owner's head preset tags |
| `Description` | string | empty | copied to the item's description on load |
| `OwnerName` | string | empty | |
| `OwnerNameLocalized` | text key | empty | setting it (non-blank) sets `OwnerName` to that text (or the key itself) |
| `OwnerJobId` | identifier | empty | |
| `OwnerHairIndex`, `OwnerBeardIndex`, `OwnerMoustacheIndex`, `OwnerFaceAttachmentIndex` | int | −1 | owner's appearance |
| `OwnerHairColor`, `OwnerFacialHairColor`, `OwnerSkinColor` | colour | `#ffffff` | |
| `OwnerSheetIndex` | 2-vector | `0,0` | head sheet cell |

The card's portrait/job icon in the UI is drawn from these (HUD hook). Equipping or
unequipping a card re-checks the wearer's disguise (§6).

Vanilla: `idcard` (tags `smallitem,identitycard`, slots `Card,Any`) and `idcardwreck`
(also `wreck_id`).

### 9.2 Initialising a card for its owner

1. Add instance tag `name:<character name>`.
2. Without info: stop.
3. With a spawn point P: add each of P's ID-card tags; in PvP also `id_<team>`; if P has a
   non-blank description, set it on the item and the card.
4. `TeamID` = the info's team.
5. Without a head (species without specifier tags): stop.
6. Owner name, job id (and instance tag `jobid:<job>`; `jobid:` with an empty id when there
   is no job), owner tags, appearance indices, colours, sheet index from the info.

Instance tags are identifiers (case-insensitive, no duplicates); adding an existing tag
does nothing.

**Adding spawn point tags later** (crew init, console spawns): for each ID card in the
character's inventory whose `OwnerName` equals the character's name (cards of others get
nothing, so a card handed over cannot collect access), add P's ID-card tags; in PvP
`id_<team>`; in mission modes every mission's `GiveIdCardTagsToEveryoneInMissionMode`
tags; server: a tag-change network event when asked.

**Rename** (§12): every item in the world tagged `identitycard` or `despawncontainer`
whose first `name:<x>` tag matches the old name exactly (case-sensitive) gets that tag
replaced by `name:<new>`, and a card's `OwnerName` updated.

### 9.3 Access rule

Items require ID cards through `<RequiredItem items="…" type="Picked">` (`interaction.md`
§3.8): an inventory item matches if its prefab identifier, one of its tags (prefab or
**instance**), or its parent prefab (when variants are allowed) is in the list, and it is not
excluded. So spawn point tags such as `id_captain` work exactly like item tags. Vanilla
doors ask for `idcard` (optional), the docking hatch for `id_captain`.

When the matching item has an ID card component it must also pass this check, done for the
item that asks (the door), only when that item is in a submarine that is not a respawn
shuttle (else it passes):

1. The sub requires submarine-specific cards (a runtime flag set by missions, not saved) and
   the card's `SubmarineSpecificID` ≠ the sub's specific id tag → **deny**.
2. "Dweller on player outpost" = the sub's team is `Team1`, the sub is an outpost, and the
   card's team is `FriendlyNPC`.
3. If the card's team is not `None`, differs from the sub's team, is not a dweller on a
   player outpost, **and** the rule lists any identifier other than `idcard` and
   `identitycard`: in PvP deny only if the sub's team is neither `FriendlyNPC` nor `None`;
   outside PvP **deny**.
4. Else if the card's `SubmarineSpecificID` ≠ 0, `RestrictToSpecificSubmarine` is true and
   it differs from the sub's specific id tag → **deny**.
5. Otherwise pass.

Submarine specific id tag = `StringToInt(loaded level seed (empty without a level) + sub
name)`, computed once per submarine and cached.

Doors' "has access" (`doors.md` §5.3) and AI access use the `Picked` rules only, with the
same card check; plain required-item checks (`interaction.md` §3.8) skip cards with
condition ≤ 0.

---

## 10. Sub editor test mode: creating and spawning the crew

### 10.1 Before the round (game mode construction)

"Test" in the sub editor first refuses (message box, nothing starts) if the sub has no
hulls ("NoHullsWarning") or no saved waypoint with spawn type `Human`
("NoHumanSpawnpointWarning"). Otherwise a game session in test mode is created. The test
mode builds the crew:

1. Job prefabs sorted by **identifier** (culture-invariant, case-insensitive comparison;
   vanilla: assistant, captain, engineer, mechanic, medicaldoctor, securityofficer, then
   hidden ones — LINQ sort, stable).
2. For each job, `initialcount` times: variant = `Range(0, variant count)` on the unsynced
   stream; a new human info with that job prefab and variant (§5, stream unsynced).

Vanilla crew: **captain** (variant 0–2), **engineer** (0–1), **mechanic** (0–1), in that
order. Hidden jobs are not excluded (none has an initial count). With no job having an
initial count the crew is empty and nobody spawns (unlike campaign setup).

### 10.2 Round start

The session starts a round without level data: the sub is loaded, the sub and its
connected subs get team `Team1` (and their items' Wi-Fi components that team), no level is
generated, the sub is placed at its initial position, a new entity spawner is created, then
the game mode starts:

- the crew list UI is cleared, then crew init (§10.3);
- subs of type outpost/outpost module/wreck/beacon in test mode get static bodies, ruin
  flag, team (`FriendlyNPC` for outposts, else `None`) — editor hook;
- optional outpost generation around the sub and optional test event (editor hooks);
- without a level, a random non-endzone level generation parameter set (unsynced) provides
  the ambient light (render hook).

No synced reseed happens in single player: the server-and-client stream continues from its
previous state (unpredictable), so synced draws below are not reproducible either.

### 10.3 Crew init (single player, also campaign rounds)

1. Spawn points = §7.1 for the crew in crew order. (In a level whose crew should start in
   the outpost, outpost points are used instead — campaign hook.)
2. For each member i, in crew order:
   a. info team = `Team1`;
   b. create the character at point i's world position, seed = the info's name, "loaded
      from save" = the info has saved state (start items given or inventory data);
   c. initialise (§10.4) with the main-sub point = the spawn point = point i;
   d. add to the crew; client single player: becomes the controlled character if none is
      controlled yet or the info was the last controlled one → vanilla: the **captain**.
3. Client: sort the crew list by saved crew list index (HUD hook).
4. Conversation timer = `Range(5, 10)` unsynced (single player; multiplayer 45–60) — NPC
   chatter hook.

The camera then starts at the controlled character. Line of sight is on unless dev mode.

### 10.4 Initialising a spawned crew member

1. Saved inventory data present but start items not given → warning (inventory data wins).
2. Saved health data → applied (`character-health.md`, hook).
3. Saved inventory data → those items are spawned (save hook); **else if start items were
   not given → give job items (§8)** at the main-sub point, then every ID card in the
   inventory gets `SubmarineSpecificID` = 0.
4. Talents loaded (`talents/02-trees-and-unlocking.md` §9.2).
5. Add spawn point tags (§9.2) for the main-sub point, then for the spawn point (the same
   point in the main sub, so the second call adds nothing new).
6. Start items given = true. Saved orders applied (hook).

### 10.5 Console `spawn` (for Abyssal's manual spawn key)

`spawn human [pos]` creates a human info with **no job** (random job, §3.6, unsynced),
queues the character, then gives job items and spawn point tags (point = the one named by
the arguments, if any) and marks start items given; a spawned human joins the **crew** by
default (team = the controlled character's team, else team 1; an optional argument turns
this off) and so gets a crew-list row (`crew-and-orders.md` §2.2). `spawn <job identifier or job name>`
uses that job with variant `Range(0, variant count)` on the **server-and-client** stream.
Other species: an info only if the prefab has `hasinfo`.

---

## 11. Random streams used (summary)

| What | Stream | Draws |
|---|---|---|
| Test mode / campaign crew variant | unsynced | 1 per member |
| Head preset, attachments, colours, skills, name (new info) | S (unsynced except NPC prefabs) | 1 + 4 + 3 + skills + name groups |
| Random job (no job given) | unsynced | 1 (job) + 1 (variant) + skills |
| Console `spawn <job>` variant | server-and-client | 1 |
| Name for a loaded info without one | server-and-client | name groups |
| Loaded colour exactly black (re-pick) | unsynced | 1 per colour |
| Loaded head tags matching no preset | unsynced | 1 (`GetRandomUnsynced`) |
| Personality trait | dedicated MT seeded from name + tags | 1 |
| Character construction | dedicated MT seeded from the name | 0 for humans |
| Crew spawn point shuffle | unsynced | waypoints − 1 |
| Spawn point fallbacks (§7.1 5b/5c) | server-and-client | 1 |
| Wearable variant of each job item with `Wearable` | server-and-client | 1 per wearable item |
| Conversation timer | unsynced | 1 |

Abyssal may implement the unsynced stream with any generator (`random.md`), so test-mode
crews cannot be compared value by value with the original; the **draw order and counts**
above are still reproduced so a seeded Abyssal run is repeatable and so NPC prefab crews
(synced S) stay aligned when that path is implemented.

---

## 12. Save format (hooks; must round-trip both ways)

### 12.1 `<Character>` element (campaign saves, crew lists)

Written attributes, in this order: `name`, `originalname`, `speciesname`, `salary`,
`experiencepoints`, `additionaltalentpoints`, `talentResetCount`, `startitemsgiven`,
`personality` (trait identifier, empty if none), `refundpoints`, `lastrewarddistribution`
(−1 = none), `permanentlydead`, `IsOnReserveBench`, `renamingenabled`; then with a head:
`tags` (preset tags joined with `,`; order of the in-memory set, which is not stable between
runs — any order loads), `hairindex`, `beardindex`, `moustacheindex`,
`faceattachmentindex`, `skincolor`, `haircolor`, `facialhaircolor` (colour strings,
`xml-reading.md`); with NPC ids: `npcsetid`, `npcid`; `missionscompletedsincedeath`;
with a faction: `factionId`, `minreputation`; with a spawned character in a hull: `hull`
(entity id). Children: the actual job (§12.2), `<savedstatvalues>` (one `<savedstatvalue
stattype statidentifier statvalue removeondeath>` per non-zero value), `<Talents
version="<game version>">` with `<Talent identifier resettable>`, then optionally the
kept inventory, health and order data elements. Client saves add `crewlistindex` and, for
the last controlled character, `lastcontrolled="true"`. Booleans as `true`/`false`, floats
in .NET shortest round-trip form.

Reading (defaults): `name` "", `originalname` none (→ name), `salary` 1000,
`experiencepoints` 0, `additionaltalentpoints` 0, `talentresetcount` 0, `tags` + legacy
`gender` and `headspriteid` (> 0 → `head<n>`), `speciesname` (empty → **error**, the load
fails), `permanentlydead`, `isonreservebench`, `renamingenabled` false, `lastcontrolled`,
`crewlistindex` −1, `npcsetid`/`npcid`. Head: the preset whose tag set equals the saved
tags; else, with exactly one saved tag, the first preset containing it; else a random
preset (unsynced). Attachment indices default −1, colours default transparent and are
re-picked when black (`character-rendering.md` §13.3). `startitemsgiven` false;
`personality`: identifier, then the same with spaces removed; not found → error, no trait;
missing → no trait (not re-rolled). `missionscompletedsincedeath` 0, `factionId` /
`minreputation`. Children (case-insensitive): the **first** `job` only; `savedstatvalues`
(unknown stat type → error and skip; value 0 skipped; empty identifier → error and the
**rest of the info's loading stops**); `talents` (talent migrations, `talents/02-trees-and-unlocking.md` §9);
`inventory`, `health`, `orders` kept as data. `refundpoints` 0, `lastrewarddistribution`
(≥ 0 → set).

Abyssal keeps unknown attributes and children and writes them back (AGENTS.md §5.1).

### 12.2 `<job>` element

Written: `name` = the job's display name **in the current language** (ignored when
loading), `identifier`, then one `<skill identifier level/>` per skill in the job's
skill-map order. Reading: unknown job identifier → error "could not find the job … giving
the character a random job" and a random job (unsynced; §3.6, its own skills are rolled but
then replaced as below); `<skill>` children (case-insensitive) with a non-empty identifier
give skills with `level` (default 0) in element order; a duplicate skill identifier is a
load failure in the original (Abyssal: report and keep the first); the primary skill is the
loaded skill with the prefab's primary identifier; **no** skill children → the prefab's
skills are rolled (unsynced). The variant is not saved here (worn items keep their own).

---

## 13. Network (hooks; formats belong to the networking spec)

- Server → client info (`ServerWrite`), in order: info id (u16), name, "has nickname" bool
  (+ original name), renaming enabled, bot status (byte), salary (i32), head tag count
  (byte) + tags, hair/beard/moustache/face indices (bytes), skin/hair/facial hair colours
  (RGB8), NPC set id, NPC id, faction id (+ min reputation if set), job numeric id (u32, 0 =
  none) + variant (byte) + skill count (byte) + (identifier, f32) per skill **sorted by
  identifier**, experience (i32), additional talent points (ranged 0–100), permanently dead,
  refund points (ranged 0–100), reset count (ranged).
- Client → server character settings: new name, tags, four attachment indices, three
  colours, job preferences (job numeric id + variant byte); hidden jobs are rejected.
- Server skill events: per skill, sent when the level moved more than 0.1 since the last
  sent value, or on forced notification; experience events on every change.

---

## 14. Talents, experience and campaign

Experience, levels, talent points, talents (unlock, refund, reset count, migrations),
saved stat values, ability flags (`GainSkillPastMaximum`), ability effects on skill gain
and the multiplayer boundary are specified in **`talents/`** (`talents/README.md`; experience
and levels: `01-experience.md`; unlocking, refund, reset, migrations:
`02-trees-and-unlocking.md`; saved stats: `05-stats-and-effects.md` §2). The constants
"Experience per level" and "Max additional talent points" of §15 stay here. (Applied
2026-12-21 from the talents findings; the earlier hook list is replaced.)

Remaining campaign hooks owned by other specs: hiring, firing and renaming rules
(`round-flow.md` §16.1–§16.3, crew tab `campaign-ui/02-crew-hiring.md`; rename effects
§12 here), disembark perks (`campaign-ui/06-disembark-perks.md`), NPC prefabs and outpost
crew spawns (`outpost-generation.md` §18); still unspecified (multiplayer): skill loss on
death/respawn (resistance multipliers stored on the info), the reserve bench (single player
has none), job assignment in multiplayer.

---

## 15. Constants

| Constant | Value | Source |
|---|---|---|
| Default maximum skill | 100 | `Skill` |
| Maximum skill with talents | 200 (settings) | `SkillSettings.xml` |
| Skill gain divider floor | 15 | apply skill gain |
| Skill gain exponent | 1.5 (settings) | `SkillSettings.xml` |
| Default max gain per apply | 2 (hostile damage: 1) | callers |
| Single-round gain multiplier | 5 (settings; code default 4) | `SkillSettings.xml` |
| Skill price multiplier default | 15 | skill prefab |
| Job price multiplier default | 1 | job prefab |
| Saved salary default | 1000 | info load |
| Hair empty-entry weight | 0.1 (others 1) | `character-rendering.md` §13.3 |
| Experience per level | 450 + 500·L | info |
| Max additional talent points | 100 | info |
| Notification threshold (forced) | 0.01 | client |
| Network skill resend threshold | 0.1 | server |
| Sort insertion threshold | 16 entries | .NET 8 |
| Disguise name | `???` | info |

---

## 16. Worked examples

### 16.1 Humpback test mode: the mechanic

Humpback's crew spawn points (`.sub` ids before remapping; spawn `Human`):

| id | x, y | job | `idcardtags` |
|---|---|---|---|
| 616 | 128, 40 | medicaldoctor | id_medic |
| 617, 618 | 864, 40 / 1232, 40 | securityofficer | id_security |
| 619 | 1776, 40 | captain | id_captain |
| 620, 621 | −1120, 40 / −1440, 40 | engineer | id_engineer |
| 623, 624 | −352, −200 / 0, 40 | assistant | id_assistant |
| 625 | −48, −200 | mechanic | id_mechanic |
| 626–629 | four points | none | none |

Crew (§10.1): captain, engineer, mechanic. Spawn points (§7.1, first pass): captain → 619,
engineer → 620 or 621 (whichever comes first after the shuffle), mechanic → **625**,
independent of the shuffle. No synced fallback draws. The mechanic appears at the
waypoint's position (−48 + 8, −200 − 8) = (−40, −208) in the sub's coordinate frame.

Creating the mechanic's info, with these assumed unsynced draws (doubles u):

| # | Draw | u | Result |
|---|---|---|---|
| 1 | variant `Range(0, 2)` | 0.30 | 0 → item set 0 (`bluejumpsuit1`) |
| 2 | head `Range(0, 32)` | 0.17 | 5 → preset `head6,male`, sheet cell (1,1) |
| 3–6 | hair, beard, moustache, face attachment | — | weighted picks (`character-rendering.md` §13.3; moustache list is only the empty entry but still draws) |
| 7–9 | hair, facial hair, skin colour | — | weighted picks among 16 each |
| 10 | mechanical `Range(40, 50)` | 0.37 | 43.7 |
| 11 | electrical `Range(25, 35)` | 0.81 | 33.1 |
| 12 | weapons `Range(15, 25)` | 0.05 | 15.5 |
| 13 | medical `Range(15, 25)` | 0.62 | 21.2 |
| 14 | helm `Range(5, 10)` | 0.50 | 7.5 |
| 15 | first name `Range(0, 233)` | — | entry k of the 233 untagged + `male` first names, in XML order |
| 16 | last name `Range(0, 262)` | — | entry of the 262 last names |

(All levels are the float results, e.g. 43.7 is 43.70000076.)

Salary: (int)(43.7 × 20) = 874, (int)(33.1 × 15) = 496, (int)(15.5 × 15) = 232,
(int)(21.2 × 15) = 318, (int)(7.5 × 10) = 75; sum 1995 × 1 × 1 → **1995**.

Personality (deterministic): for an illustrative name "Test Name" with preset `head6,male`
the seed text is `Test Namehead6male`, `StringToInt` = −604 427 102, first MT double =
0.86621 → r = 5.1973 over total 6 → walk: joker, laid-back, professional, rude,
brokenenglish, crazy, fearful leave 0.1973 → **tough**. With `head6,female` the seed text is
`Test Namefemalehead6` (sorted tags), `StringToInt` = 854 112 785, double 0.65866 → r =
3.9520 → **brokenenglish**.

Job items (variant 0, not PvP, team `Team1`), in creation order with their placement:

1. `idcard` — equip → `Card` slot. Instance tags `name:<name>`, `id_mechanic`, `jobid:mechanic`;
   team `Team1`; owner name, tags `head6,male`, appearance and colours copied;
   `SubmarineSpecificID` 0. Later spawn-point tag passes add nothing.
2. `baseballcap` — wearable (1 synced draw) → `Head`; skill modifier mechanical +10.
3. `bluejumpsuit1` — wearable (1 synced draw) → `InnerClothes`.
4. `headset` — wearable (1 synced draw) → `Headset`; its Wi-Fi team = `Team1`.
5. `toolbelt` — wearable (1 synced draw) → `Bag`.
6. `wrench`, 7. `screwdriver` — automatic put into the first allowed free slots.
8. `weldingtool`, then `weldingfueltank` created and combined into it.
9. `plasmacutter`, then `oxygentank` combined into it.
`divingknife` and `revolver` (+ rounds) are PvP only: not created.

Effective skills with the cap worn and no afflictions: mechanical 43.7 + 10 = **53.7**,
others as rolled. A device requiring mechanical 50 gives degree of success
((53.7 − 50) + 100) ÷ 2 ÷ 100 = 0.5185 (`interaction.md` §3.8). The mechanic can open
doors requiring `idcard` (any Humpback door) but not the docking hatch requiring
`id_captain`.

Repair skill gain in test mode (not a campaign): base gain 40 × 5 = 200;
divider = 43.7^1.5 = 288.88 → min(200 ÷ 288.88, 2) = 0.692 → mechanical 44.39.
At level 10 the divider floor gives 200 ÷ 15^1.5 = 3.44 → capped at **2**.

### 16.2 Skill sort with three equal-ish skills (mod)

A modded job with `<Skills>` A (level 5,6), B (5,9), C (10,12): the 3-entry sort steps
(0,1) no swap (equal minimums), (0,2) swap (5 < 10) → C, B, A, (1,2) no swap (equal).
Rolled and stored in order C, B, A — B now before A although A came first in the XML.

### 16.3 Experience levels

Experience 0 → level 0; 450 → level 1; 1399 → level 1; 1400 (= 450 + 950) → level 2;
2850 (= 450·3 + 250·3·2) → level 3.

---

## 17. Edge cases and quirks (reproduce)

1. Name generation draws for every name group even if the format does not use it; empty
   groups draw nothing and replace with an empty string.
2. A random job (no job given) uses the unsynced stream even when the caller's stream is
   synced.
3. Skills with min = max still consume a draw.
4. Skill sorting is unstable for exactly 3 skills (§4.1).
5. A job item whose effective identifier is empty also suppresses its children.
6. An `<Item>` without identifier promotes its children to root items; one with `name` drops
   them.
7. Job variant 0 adopts the variant of the first equipped item with wearable variants.
8. Wearable creation consumes the synced stream even for items without variants.
9. ID cards only collect spawn point tags while their `OwnerName` equals the holder's name.
10. The info id counter skips 0 only for new infos, not for loaded ones.
11. A saved info with an empty name generates one on the synced stream.
12. A saved stat value without identifier ends the whole info load at that point: later
    children (talents, inventory, health, orders), `refundpoints`,
    `lastrewarddistribution` are not loaded (the head attachment lists were already built
    when the head was recreated, so appearance is unaffected).
13. Increasing a skill the job lacks adds it with level = the increase, without clamping.
14. Skill increase on a level already above the maximum does nothing (no clamp down).
15. Effective skill has no upper clamp.
16. Test mode with no job initial counts spawns nobody (no fallback crew).
17. A spawn point with an unknown `job` is treated as job-less (after the error).
18. `Range(0, 0)` for a job without item sets still draws (variant 0).

---

## 18. Test plan

Unit tests with hand-written fixtures (`crates/*/tests/fixtures/`, no install files):

1. **Jobs file**: a fixture with two jobs (one hidden), an override, `ItemRepairPriorities`,
   item sets with nested items, `gamemode` inheritance, `identifierteam2`, an `<Item name>`
   and an `<Item>` without identifier (error + child promotion), unknown children ignored.
   Check attributes/defaults (§3.2), variant count, primary skill, sorted skills.
2. **Skill sort**: 2, 3 (the A/B/C case of §16.2), 5 and 7 skills with ties; 17 skills
   against a reference introsort implementation.
3. **Skill roll** with a stub stream returning fixed doubles: levels, draw count, order;
   min = max draws once.
4. **Info creation** draw order with a recording stream: 1 + 4 + 3 + skills + name groups;
   supplied name skips the name draws; supplied job skips skill draws; no job → random
   job on the unsynced stream.
5. **Names**: fixture table with tagged/untagged entries, a group absent from the format, an
   empty group, legacy text files present/missing (fallback path).
6. **Personality**: §16.1 vectors (`Test Namehead6male` → tough, `Test Namefemalehead6` →
   brokenenglish) with the vanilla trait identifiers/commonness written in the fixture.
7. **Salary** and **identity hash** vectors (hash computed from `random.md` §9.3 hash vectors).
8. **Effective skill**: override stat, affliction multipliers, wearable modifiers (Any/hand
   slots ignored, multi-slot item once), bonus stat, floor at 0, no info → 0.
9. **Skill gain**: §16.1 numbers; assistant multiplier; past-maximum rule; missing skill
   added; client no-op.
10. **Spawn points**: §7.1 with a fixed shuffle: unique job points, duplicate jobs, job-less
    fallback (synced draw count), no human points (warning, first waypoint).
11. **Job items**: creation order, PvP/PvE filtering with children, equip vs put, combine,
    ID card fields and tags, Wi-Fi team, wearable variant interplay.
12. **Access rule** truth table (§9.3): teams, outpost dweller, generic `idcard` rule,
    sub-specific ids with both restrict settings, respawn shuttle.
13. **Save round trip**: write → read → write equality (attribute order, unknown attributes
    kept), legacy `gender`/`headspriteid`, unknown job, duplicate skill, empty name.

Install tests (`#[ignore]`, `ABYSSAL_GAME_DIR`):

14. Load vanilla + Home & Harbor jobs: 16 + 8 prefabs, the §3.5 table, skill orders, no
    errors.
15. Test-mode crew on every vanilla sub: crew = captain, engineer, mechanic; each gets the
    job's point where the sub has one (Humpback: §16.1), items as §3.5, ID card tags from the
    points.
16. `names.xml` counts (233/209/262) and that every generated name is "first last".

Parity (`abyssal-parity`, needs the running game; see UNVERIFIED): a saved crew from the
original loads in Abyssal with identical skills, appearance, personality and identity
hashes; an Abyssal-saved crew loads in the original.

---

## UNVERIFIED (needs the running game)

1. Test mode crew order and controlled character: start "Test" on Humpback in the original
   editor; expect captain controlled, crew list captain, engineer, mechanic; the mechanic
   at the `id_mechanic` point with the §16.1 items in the listed slots (inspect inventory).
2. ID card tags in test mode: hover the mechanic's ID card (debug tooltip or `debugdraw`) and
   check `name:…`, `id_mechanic`, `jobid:mechanic`; try the Humpback docking hatch (needs
   `id_captain`) with the mechanic: denied.
3. Skill gain multiplier outside the campaign: in test mode give a skill value with the
   console, repair a broken device, compare the gain with §16.1 (×5).
4. Personality determinism: in a campaign rename nothing, read the personality of a crew
   member from the save, recompute with §5.5 from the saved name and tags (must match).

---

## Decisions for the user

1. **Abyssal's `play --sub` start**: the original's editor test spawns the `initialcount`
   crew (captain, engineer, mechanic) and controls the captain. Should `play --sub` do the
   same by default (keeping the manual spawn key as the console `spawn human` equivalent,
   §10.5), or keep starting with no crew? Proposed default: spawn the crew like test mode
   and keep H as `spawn human` at the cursor.
   **Decided (user, 2026-12-20):** yes — `play --sub` spawns the test-mode crew and
   controls the captain, like the original; H stays as `spawn human` at the cursor.

---

## Findings for other specs

- `campaign-setup.md` §6.1 says "prefab-collection order" for creating the crew and for the
  three-job fallback: that enumeration order is the concurrent dictionary's, i.e. the
  .NET per-process randomized string hash of the identifiers (§3.6). The vanilla crew is
  then sorted by `campaignsetupuiorder`, so only the fallback (and ties) are affected; the
  spec should say "per-run order, not data-defined" and pick a deterministic order for
  Abyssal (e.g. numeric id).
- `campaign-setup.md` §6.4 can now point to this spec (§5).
- The character info panel UI (job icon, head icon, name, job, trait, skill list) is in
  `tab-menu.md` §4.5; the Character tab's stat panel and skill list in `tab-menu.md` §8.2.
- `conditionals.md` (limits: "skill levels are 0") and `interaction.md` (status: "characters
  have no skills yet") are lifted once this spec is implemented.
- `inventory.md` §10.1 matches §8 here; the variant interplay (§8.1 step 5) and the "empty
  identifier suppresses children" rule could be cross-referenced there.

---

## Ledger notes (to apply)

- `Barotrauma/BarotraumaShared/SharedSource/Characters/CharacterInfo.cs` (studying): "Info
  record, creation order and streams, name generation, personality seed, salary, info id
  counter, identity hash, skill gain (apply/increase/set), experience formula (hook), load
  and save format, rename. (spec: docs/specs/character-info.md §1, §5, §4.6, §12, §14)"
- `Barotrauma/BarotraumaClient/ClientSource/Characters/CharacterInfo.cs` (append): "Skill and
  experience notifications. (spec: docs/specs/character-info.md §4.6)"
- `Barotrauma/BarotraumaServer/ServerSource/Characters/CharacterInfo.cs` (studying): "Info
  network write order, skill resend threshold. (spec: docs/specs/character-info.md §13)"
- `Barotrauma/BarotraumaShared/SharedSource/Characters/Jobs/JobPrefab.cs` (studying): "Job
  attributes, children, item sets, job items and their errors, game-mode filter, team 2
  identifiers, skill sort, random job. (spec: docs/specs/character-info.md §3, §4.1)"
- `Barotrauma/BarotraumaShared/SharedSource/Characters/Jobs/Job.cs` (studying): "Skill roll,
  skill map order, job load/save, giving job items recursively, wearable variant interplay.
  (spec: docs/specs/character-info.md §4.2, §8, §12.2)"
- `Barotrauma/BarotraumaShared/SharedSource/Characters/Jobs/Skill.cs` (studying): "Increase
  rule and maxima, icon jobs. (spec: docs/specs/character-info.md §4.3)"
- `Barotrauma/BarotraumaShared/SharedSource/Characters/Jobs/SkillPrefab.cs` (studying):
  "Level ranges, pvp ranges, price multiplier 15, primary. (spec:
  docs/specs/character-info.md §4.1)"
- `Barotrauma/BarotraumaShared/SharedSource/Characters/SkillSettings.cs` (studying):
  "Settings and campaign-only exemption from the single-round multiplier. (spec:
  docs/specs/character-info.md §4.4)"
- `Barotrauma/BarotraumaShared/SharedSource/Characters/NPCPersonalityTrait.cs` (studying):
  "Deterministic trait pick from name + sorted head tags. (spec:
  docs/specs/character-info.md §5.5)"
- `Barotrauma/BarotraumaShared/SharedSource/Characters/Character.cs` (append): "Effective
  skill level, stat value sum, wearable skill modifiers, info on creation, give job items /
  ID card tags. (spec: docs/specs/character-info.md §4.5, §4.7, §6, §8, §9.2)"
- `Barotrauma/BarotraumaShared/SharedSource/Items/Components/Holdable/IdCard.cs` (studying):
  "Card properties and initialisation. (spec: docs/specs/character-info.md §9.1, §9.2)"
- `Barotrauma/BarotraumaShared/SharedSource/Items/Components/ItemComponent.cs` (append): "ID
  card access check. (spec: docs/specs/character-info.md §9.3)"
- `Barotrauma/BarotraumaShared/SharedSource/Map/WayPoint.cs` (append): "Spawn point job and ID
  card data, crew spawn point selection. (spec: docs/specs/character-info.md §7)"
- `Barotrauma/BarotraumaShared/SharedSource/GameSession/GameModes/TestGameMode.cs` (studying)
  and `Barotrauma/BarotraumaClient/ClientSource/GameSession/GameModes/TestGameMode.cs`
  (studying): "Test crew from initial counts sorted by identifier; start sequence. (spec:
  docs/specs/character-info.md §10)"
- `Barotrauma/BarotraumaShared/SharedSource/GameSession/CrewManager.cs` (append): "Crew init:
  spawn, initialise, controlled character. (spec: docs/specs/character-info.md §10.3,
  §10.4)"
- `Barotrauma/BarotraumaShared/SharedSource/ContentManagement/ContentFile/JobsFile.cs`
  (studying): "Jobs file walk, overrides, repair priorities. (spec:
  docs/specs/character-info.md §3.1)"

---

## Implementation status (Abyssal)

Implemented (2026-12-20) from this spec only:

- **Content** (`crates/abyssal-content/src/jobs/`): job prefabs with every §3.2 attribute,
  children, item sets and job items with the §3.3 errors and child promotion, `gamemode`
  inheritance, team-2 identifiers (§3.4), `ItemRepairPriorities`, `<Override>`/`<Clear>`
  and duplicate rules, numeric ids (MD5 fold, collision increment), random job (§3.6),
  test-mode crew order (§10.1); skill prefabs and range parsing (§4.1) with the .NET 8
  sort (`sort.rs`: 2/3-entry swaps, insertion sort ≤ 16, introsort above — the large
  case follows the .NET algorithm but is not checked against .NET output); skill
  settings (§4.4); name tables (§5.3, `<names path>`, legacy text files per head preset,
  vanilla fallback); personality traits (§5.5); the info record, creation draw order
  (§5.1), skill roll (§4.2), increase/set/apply-gain arithmetic (§4.3, §4.6), salary
  (§5.6), info id counter (§5.7), identity hash (§5.9). `build_from_reports` builds it
  all from the enabled packages.
- **Simulation** (`crates/abyssal-sim/src/sim/info/`): `Info` component; effective skill
  level (§4.5: override and bonus stats, affliction multipliers, wearable skill
  modifiers walked over non-`Any`, non-hand slots); stat values = wearable stats +
  health container stats (§4.7); skill gain (§4.6) with the assistant multiplier, gain
  speed stats, extra level gain and notification events; gain sites wired: repair
  completion and sabotage (`repair.md`), `<GiveSkill>`; spawn points from waypoint data
  (`job`, `idcardtags`, `idcarddesc`, `tags`) and the §7.1 selection; job items (§8)
  with equip/put, combining children into parents, ID card initialisation and the
  wearable-variant draw on a synced-stream stand-in; ID card component (§9.1, read
  from prefab and saved instance data), card init and spawn point tags (§9.2), the
  access rule (§9.3) inside the required-item check; test-mode crew (§10) and
  `spawn human` (§10.5). Skill readers switched to the effective level: repair degree of
  success, turret/weapon degree of success and reload, engine helm, conditionals.
- **Client**: `play --sub` spawns the test-mode crew and controls the captain (with
  `--camera` the view starts free); H is `spawn human` (random job, job items); heads
  are drawn from the info; drowning sounds and character `Die` sounds use the head
  tags.

Not yet (hooks): network (§13), talents (§14), NPC prefabs, job override (§5.8),
healing/hostile-damage/wall-repair gain sites (the systems do not call them yet; the
settings' `GainKind`s exist), held items' stat values, `GainSkillPastMaximum`,
Wi-Fi team of runtime job items, the "unequip automatically" flag, traitor guidelines,
the HUD portrait box (`character-hud.md` §5) and skill notifications on screen, rename
(§9.2), the per-run job collection order (Abyssal keeps load order).

Assumptions: spawn type "exactly `Human`" is checked on the written flag names only
(numeric spawn values are not mapped); tags are sorted for the seed text with a
lower-case ordinal comparison (equal to the invariant culture order for ASCII letters and
digits); a head without a `female` tag drowns with the male set.

Campaign records (2026-12-21): `crates/abyssal-world/src/round/crew.rs` reads saved
`<Character>` records into infos (§12.1–§12.2: head by tag set, saved skills, unknown job →
random job, personality by identifier; §5.4 name generation for an empty name is not done)
and writes records for new crew (§12.1); the campaign crew spawn follows §10.3–§10.4 with
saved inventories restored partially (`round-flow.md` §28 item 3).

New campaign crew (2026-12-21): the New Game panel's head (preset, attachments,
colours), name and job variant are used for the first round's infos (§5.1 steps 4–5
take a ready head without draws); the variant, which records do not save, is applied
to the first round's spawned infos.

Campaign continuation (2026-12-21, campaign chain step 1b): the info carries experience and
additional talent points (`talents/01-experience.md` §1–§3.1: level thresholds, the gain rule
`CharacterInfo::give_experience`; loaded from and written to the `<Character>` record); the
round-end and save-and-quit saves write the live skills, experience, health and inventory
(`abyssal-world/src/campaign/capture.rs`). Gain sites added: manual steering (helm, ×
clamp(|V| ÷ 100, 0, 1) per second, not while docked in a campaign; `machines/devices.rs`)
and turret operation (weapons per second, not in a campaign's outpost level;
`weapons/turret.rs`), both through "apply skill gain"; repair, sabotage, fabricating, CPR and
`<GiveSkill>` were already wired. Not yet: skill and experience notifications on screen
(the `InfoEvent::SkillChanged` events exist), experience sources (missions, events,
abilities), level-up talent points used by talents.
