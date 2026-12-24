# Home & Harbor 1: its own content files, research, and what it saves

The DLC's mechanics live in a C# plugin; Abyssal has them natively (`docs/ARCHITECTURE.md`, phase 5b). This part covers the
content types only the plugin knows, the research state built on them, and where its data stands in a campaign save. What the
resources, modules, dwellers and windows *do* follows in later parts; each names the fields it uses.

## Sources

Reference repository, below `DLC/Home & Harbor/SharedSource/`:

- `ContentFile/*.cs`, `Outposts/PurchasableOutpostModulesFile.cs` (content types)
- `Economy/ResourcePrefab.cs`, `Outposts/EconomySettingsPrefab.cs`, `Outposts/OutpostSettings.cs`
- `Research/TechnologyPrefab.cs`, `TechnologyTreePrefab.cs`, `ResearchRecipeUnlockPrefab.cs`, `Research.cs`, `ResearchManager.cs`
- `Outposts/PurchasableOutpostModulePrefab.cs`, `OutpostCatalogPrefab.cs`, `OutpostSwappableInfoPrefab.cs`
- `Campaign/CampaignSaveLoadHooks.cs`, `Campaign/ItemSwapStorage.cs`, `Outposts/PersistentOutpostData.cs`

Install: `DLC/Home & Harbor/filelist.xml` and the files it names (package 1.29.5.0 for game 1.15.40.0).

## 1. Content types

Element names ignore case. "List" is the root that holds many entries; entries may be wrapped in `Override` as everywhere
(`content-packages.md`). An entry is known by its identifier; a later package replaces it by an override.

| Type in the file list | List element | Entry element | In the install |
|---|---|---|---|
| `EconomySettings` | `EconomySettings` | any other name | 1 file, no entries |
| `OutpostResources` | `Resources` | any other name: the name is the resource's kind | 2 files, 110 + 10 |
| `Technology` | `Technologies` | `Technology` | 34 |
| `TechnologyTree` | `TechnologyTrees` | any other name | 1 (the root itself is the entry) |
| `TechnologyRecipeUnlock` | `TechnologyRecipeUnlocks` | any other name | 13 |
| `PurchasableOutpostModules` | `PurchasableOutpostModules` | `PurchasableOutpostModule` | 165 |
| `OutpostCatalog` | `OutpostCatalogs` | `OutpostCatalog` | 2 |
| `OutpostSwappableInfo` | `OutpostSwappableInfos` | `OutpostSwappableInfo` | 13 |
| `OutpostSettings` | none: the root is the one entry | | 1 |

`OutpostSettings` may have an `Override` root around its one element; an empty override is an error and loads nothing. Of
several files the active one is chosen like the skill settings: the last override, else the first.

## 2. Resources

Kinds in the install: `VariableResource` 29, `SimpleResource` 10, `ResearchPointResource` 1, `LinkedResource` 3,
`MissionResource` 3, `FacilityResource` 40, `CombinedResource` 5, `ItemResource` 21, `NPCResource` 1, `LightingResource` 1,
`FurnishedHullResource` 6. The kinds and their own fields are part 2; common to all:

| Attribute | Default | Meaning |
|---|---|---|
| `identifier` | empty | |
| `name` | text `resource.<identifier>`, else the identifier | a given name is shown as written |
| `description` | text `resource.<identifier>.description`, else empty | likewise |
| `readonly` | false | nobody may change the amount |
| `hidden` | false | not shown (the resource itself can overrule this) |
| `menuorder` | 0 | ascending order in windows |
| `showinresourcesuias` | empty | shown with another resource's name, icon and value |
| `showinresourcesui` | true if the attribute above is set, else false | |
| `showitemsinresourcesui` | false | |
| `consistsofsubresources` | true | changes of its parts are logged as its own |
| `logevents` | false | |
| `spawnorder` | 0 | order in which resources place items |
| `locationtypes`, else `locationtype` | none | only at these location types |
| `faction` | none | only at locations of these factions; one without a faction does not match |
| `decreaseonnpcdeath`, `decreasedurationonnpcdeath` | 0, 0 | taken when a character dies in the round; duration in world steps |
| `softmaxvalueintooltip` | not set | a number, or a resource whose amount is the full length of the tooltip's bar |
| `amounttexts` | none | comma-separated `amount:text` (text identifier, else shown as written), highest amount first; the first entry without a colon is the default text |

Child `Icon`: a sprite. A resource applies to a location when both its lists (types, factions) are empty or contain it.

## 3. Economy and outpost settings

- An economy entry has a population range: `population="min,max"` when both are above 0, else `populationmin` and
  `populationmax` (0). None in the install.
- `OutpostSettings`: `hulldirtinessmultiplier` and `oildecalchancemultiplier`, both 1 by default and at least 0. Without a file
  both are 1.

## 4. Technologies

- Text: `TechnologyName.<identifier>`, else the attribute `name`, else the identifier; `TechnologyDescription.<identifier>`,
  else `description`, else empty.
- `cost` (1), `unlockedbydefault` (false), `tier` and `category` (each missing one is an error message; the entry stays).
- `metadatarequirement`: a campaign metadata value that must be true. `metadatarequirementname` and `-tooltip` are text
  identifiers, else shown as written. No campaign: met.
- `hiddenuntilmetadatarequirementmet`: until then name, description, unlocks and requirements show `technology.hidden`, else
  "???"; the metadata requirement stays visible. A technology with a hidden prerequisite (any identifier of any of them, however
  deep) is hidden too; a circle of prerequisites counts as not hidden. Set without a requirement: a warning.
- `Prerequisite` children: `identifiers` and `comparison` (`And` by default, or `Or`). All children must hold.
- `Unlock` children: lines of text built like talent descriptions (`talents/README.md`). They describe, they do nothing.
- `row` in the install's file is not read; the tree says the rows.

**Tree**: children in file order. `Group` (`prefabs`) needs no identifier; every other child without one is an error and is
skipped. `Category`: `color` (white), child `Portrait`. `Tier`: `color`, `unlocktext` (text identifier, else as written), `Row`
children (`prefabs`), numbered from 0. `FineTune`: the identifier is `from->to`; `offset`; `preferright`. Any other name is an
error. A technology belongs to a tree that has its category and names it in a row; in the install all
but `clowndecoration` and `huskdecoration` do.

**Recipe unlocks**: known by `overrideidentifier`; `technologyprefab`, `unlockitemidentifiers`.

## 5. Research state

One per campaign. It holds technologies with progress in list order, and at most one active one.

- Finished: progress ≥ cost. Progress is kept between 0 and the cost.
- New campaign: every technology unlocked by default is finished. Loading: the saved ones first, then these if not finished.
- Finishing by any way unlocks the recipes of all unlock entries for that technology for the player's team, with the usual
  notification.
- **Tier unlocked**: without a campaign map always; else if a generator that is active names the tier among those it unlocks:
  first the workstations of the loaded level, then the generators of every discovered outpost of the player.
- **May be researched**: tier unlocked, metadata requirement met, all prerequisites met.
- **Points**: without an active technology they are lost. If the active one may no longer be researched it is deselected and
  they are lost as well. Else progress grows by at most what is missing (the rest is lost); when finished nothing is active.
- **Reset** (end of the campaign): every technology with a metadata requirement is forgotten, then repeatedly every one whose
  prerequisite named a forgotten one and is no longer met. A forgotten finished one locks its recipes again, unless another
  finished technology unlocks them too.

## 6. Modules, catalogs, exchangeable items

**Purchasable module**: `modulefile` (required; missing file: the entry fails), `price` (0: the price in the `.sub`),
`category`, `maxcountpercategory` (no limit), `timestepstobuild` (4 world steps), `sold` (true; false: only describes a module of
other people's outposts), `outpostsecondaryfaction`, `disallowmodulesabove` (false), `name` and `description` (text identifiers;
a missing text is a warning). Without a name: the `.sub`'s name if a text exists for it, else `submarinetype.outpostmodule`.
Children: `ResourceCost` (as for submarine upgrades), `RequiredResearch` (`identifier`; the last one counts).

From the module's file:

- *Bounds* of all entities with a non-empty `rect`, and of its hulls. The origin is the centre of the hulls' bounds, each axis
  moved toward 0 onto the 16-pixel grid (as `submarine-format.md` places entities).
- *Openings*: gaps with a hull on exactly one side, looked for one pixel beyond the gap's edge at its middle; taller than wide
  means left/right. Which side: right when the gap's centre x is greater than **half** the hull's centre x (quirk: not the
  centre itself), else left; top when the gap's middle is above the hull's middle, else bottom. Gaps linked to a door with
  `usebetweenoutpostmodules="false"` do not count.
- *Exchangeable items* and *workstations* (tag `workstation`), one per item in the file; not those that are non-interactable or
  hidden in game.

**Catalog**: `displayname`, `tooltip` (text identifiers, else as written), `requiresoutpostmanagement` (false),
`catalogitemidentifier`, `requiredtechnologyidentifier`, `buttonstyle` (empty: a text button), `disabledbuttonstyle`.

**Exchangeable item info**: known by `swappableitem`; `requiredtechnology`.

**Storage of exchanged items**, one per campaign: a count per item prefab. An item taken out is stored only if its swap price is
above 0; putting one in that is stored takes it from there (free).

## 7. In the save

On the campaign element (`save-format.md`):

| Attribute | Default | |
|---|---|---|
| `LastAssignedUniqueId` | 0 | last id given to a generator; written only if known |
| `PlayerHasOwnedOutpost` | false | set when an outpost becomes the player's; when one stops being it, whether another still is; on loading true also when some location belongs to the player |
| `ShortcutsUnlocked` | false | |
| `DescendantsSpreadingEnabled` | the value of `ShortcutsUnlocked` | the spreading itself: a later part |
| `DescendantsWorldStepsPerSpreadAttempt` | 2, at least 1 | written if set and above 0 |
| `DescendantsMaxDistanceFromShortcut` | 2, at least 0 | written if set |
| `DescendantsToAdd` | none | numbers, comma-separated; written if set |

Children: `ItemSwapStorage` (`Item` with `identifier`, `count`; unknown items are an error message and dropped, counts ≤ 0
ignored) and `ResearchManager` (`activeresearch`; `Research` children with `prefab`, `progress`, `isfinished`). `isfinished="true"`
wins over the progress, so a changed cost does not take a finished technology away. An unknown technology is an error message.

On each location's element one child `PersistentOutpostData`. The original writes it for **every** location while the DLC is on,
also for those without an outpost:

| Part | Written |
|---|---|
| `ResourceManager` | when the location has an outpost with a team and its type does not say `hasresources="false"` |
| attributes `IsPlayerOwned` (false), `ConqueredFromFaction`, `HasShortcut` (false), `OriginalLocationType`, `PendingWealthGainToLog` (0), `OutpostWalletBalance` (0 to the most money a wallet holds), `WorldStepOnLastVisit` (0) | always |
| `PendingOutpostModule` children, attribute `pendingModuleRemovals` (module numbers) | always |
| creatures, `Outpost` (the built outpost as a submarine), dwellers | only the player's |
| `ResourceGenerator` children, after the outpost | always |
| facilities | once known |
| `Logs`: `Step` children (`step`) with entries, newest first, of the last 3 world steps | always |

A location of others with a known base population but unknown initial population is repaired on loading: the base population
becomes unknown again (an old bug of the DLC).

**Abyssal**: `abyssal-formats` and `abyssal-world` already write unknown attributes and children of the campaign and the
locations back unchanged, so a DLC save survives Abyssal without these mechanics. As each part is implemented it takes over its
own attributes and children; what it does not know stays as it was.

## 8. Test plan

- Fixtures of our own for each type: defaults, both spellings of the list and entry elements, override, errors.
- Install (`#[ignore]`): the counts of §1 and §2; every technology of the tree exists and every recipe unlock names a known one;
  every module file is found and has at least one opening unless it is not sold.
- Research: default unlocks, points beyond the cost, a lost prerequisite, reset with a recipe two technologies unlock, hidden
  through a chain and in a circle.
- Save: a fixture campaign with all of §7 is written back unchanged; research and storage read and written; `isfinished` with a
  higher cost.

## Decisions for the user

None in this part.
