# Tutorials (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79. Describes the `Tutorials`
content type (the tutorial definitions), the texts that name and describe each
tutorial, the order of the tutorial list, the player's completed-tutorial list in
`config_player.xml`, and the tutorial banner. Scope is what the main menu's Tutorials
panel needs; running a tutorial is out of scope and only listed as pointers (§7).
Written in our own words; no code copied. "Derived" = follows from reading the code
and the data, not yet seen in the running game.

The panel's layout (frames, list box, banner holder, header, description, start
button, check-mark geometry) is already specified in **`main-menu.md` §5.5** and is
not repeated here. Related: `content-packages.md` §2 and §5 (content types, prefab
overrides), `xml-reading.md` §4 (attribute parsing), `texts.md` §3 (text lookup),
`settings.md` §1 and §8 (config file layout and writing), `gui-layout.md` §9 and §10.2
(sprite attributes, image drawing).

Path abbreviations: `C/` = `Barotrauma/BarotraumaClient/ClientSource/`,
`S/` = `Barotrauma/BarotraumaShared/SharedSource/`.

## Sources

- `S/GameSession/GameModes/Tutorials/TutorialPrefab.cs` (tutorial definition: attributes,
  children, defaults)
- `S/ContentManagement/ContentFile/TutorialsFile.cs` (content type, element names)
- `S/ContentManagement/ContentFile/GenericPrefabFile.cs` (container, `Override`,
  `Clear`, invalid elements)
- `S/Prefabs/Prefab.cs` (empty identifier), `S/Prefabs/PrefabCollection.cs` (active
  prefab, sort callback, enumeration)
- `C/Screens/MainMenuScreen/MainMenuScreen.cs` (list building, order, selection,
  banner assignment, check marks, rebuild on content change)
- `C/GameSession/GameModes/Tutorials/Tutorial.cs` (completion identifier, text keys,
  completion sequence, start)
- `C/GameSession/GameModes/Tutorials/TutorialMode.cs`,
  `S/Events/EventActions/TutorialCompleteAction.cs` (what triggers completion)
- `C/Settings/CompletedTutorials.cs` (completed set: read, write)
- `S/Settings/GameSettings.cs` (where the `tutorials` element is read and written)
- `S/Sprite/Sprite.cs`, `C/Sprite/Sprite.cs` (banner sprite, lazy loading)
- `C/GUI/GUIImage.cs` (drawing a sprite or nothing), `C/GUI/GUIListBox.cs` (initial
  selection)
- `S/DebugConsole.cs` (which messages count as errors during package loading)
- `S/Events/EventSet.cs` (scripted event lookup), `S/Map/Outposts/OutpostGenerator.cs`
  (tutorial outposts excluded), `S/GameSession/GameModes/GameModePreset.cs` (game mode)
- Install: `Content/Tutorials/Tutorials.xml`, `Content/ContentPackages/Vanilla.xml`,
  `Content/Tutorials/TutorialEvents.xml`, `Content/Texts/<Language>/*.xml`,
  `config_player.xml`

## 1. The `Tutorials` content type

### 1.1 Package entry

- Listed in a package file as `<Tutorials file="…"/>` (`content-packages.md` §2.1).
  Synced in multiplayer and hashed like other synced types.
- Required for a core package (`content-packages.md` §2.2). A core package may still
  point at a file with no tutorials; then the list is empty (§3.3).
- Vanilla has exactly one: `Content/Tutorials/Tutorials.xml`. The Home & Harbor DLC
  adds none.

### 1.2 File structure

Element names are matched case-insensitively.

- The root may be the container `Tutorials`, a single `Tutorial`, `Override` or
  `Clear`.
- `Tutorials` containers may nest; each child is handled by the same rule.
- Inside `Override` (any depth), every `Tutorial` found is loaded as an override
  (`content-packages.md` §5.2).
- `Clear` marks the file as a clearing file for the tutorial type
  (`content-packages.md` §5.2: tutorials from higher-priority packages are hidden).
- Any other element name at a level the loader walks (root, container, override) is an
  **error** ("invalid element"), which fails the package (`content-packages.md` §6.3).
- Children of a `Tutorial` element are not walked by the file loader: unknown children
  and unknown attributes of `Tutorial` are ignored silently.

### 1.3 `Tutorial` attributes

Attribute lookup and value parsing follow `xml-reading.md` §4 (helper getters: a value
that does not parse is a console error, which fails the package, and the default is
used).

| Attribute | Type | Default | Meaning |
|---|---|---|---|
| `identifier` | identifier | (required) | Prefab identifier. Missing or empty → the prefab cannot be created; the exception fails the whole file and therefore the package. |
| `order` | int | 2147483647 (largest 32-bit int) | Sort key of the list (§3). Negative values are allowed. |
| `disablebotconversations` | bool | `true` | Runtime only (§7). |
| `allowcharacterswitch` | bool | `false` | Runtime only (§7). |
| `submarinepath` | content path | `Content/Tutorials/Dugong_Tutorial.sub` | Player submarine. Empty value → default. Runtime only. |
| `outpostpath` | content path | `Content/Tutorials/TutorialOutpost.sub` | Start outpost. Empty value → default. Runtime only, but see §7 (excluded from random outposts). |
| `levelseed` | string | `nLoZLLtza` | Runtime only. |
| `levelparams` | string | `ColdCavernsTutorial` | Level generation parameters identifier. Runtime only. |

The defaults above are data facts of the original (Matches original behaviour) and
must be reproduced exactly, because vanilla relies on them (the `basic` tutorial gives
no `levelparams`/`levelseed`).

### 1.4 `Tutorial` child elements

Each child is looked up by name ignoring case; only the **first** child with that name
is used.

| Child | Attributes | Default when absent | Used by the panel |
|---|---|---|---|
| `Banner` | a sprite element (`gui-layout.md` §9.1: `texture`, `sourcerect`, `sheetindex`/`sheetelementsize`, `size`, `origin`, `compress`, `<override language="…">`) | no banner | yes (§5) |
| `ScriptedEvent` | `identifier` (identifier) | empty event identifier | no |
| `EndMessage` | `type` (enum `None`, `Continue`, `Restart`, case-insensitive; default `None`), `nexttutorial` (identifier, default empty) | type `None`, no next tutorial | no |
| `CharacterInfo` | `jobidentifier` (default `assistant`), `speciesname` (default the human species), `variant` (int, default 0), `startingitemtags` (identifier list, default empty); `Skill` children with `identifier` and `level` (float, default 0; a `Skill` with an empty identifier is skipped) | no character info | no |

Notes:

- `EndMessage type` that does not parse is a console error (package fails), value
  `None`.
- `Banner` without a `texture` (or with an empty one, and no language override that
  supplies one) is a console error, which fails the package (§5.1).
- Only the attributes of `CharacterInfo` and the `Skill` children are read when the
  tutorial starts, not at load, except `startingitemtags`, which is read at load.
  Errors in the other values therefore appear only when the tutorial starts (derived).

### 1.5 Identifiers, duplicates, overrides, variants

- Identifiers compare case-insensitively and keep their spelling (`xml-reading.md`
  §4.8). The spelling matters: it is used to build the text keys (§2) and the stored
  completion name (§4), and those are compared case-insensitively too.
- Two base (non-override) definitions with the same identifier, from any packages, is
  an error that fails the later package's load (`content-packages.md` §5.2).
- Override and clear rules: as for any prefab (`content-packages.md` §5.2). An override
  replaces the whole definition; nothing is merged from the base.
- `variantof` / `inherit` are **not supported** for tutorials; such attributes are
  ignored like any other unknown attribute.

### 1.6 Errors (summary)

Fail the package (as in `content-packages.md` §6.3; Abyssal may skip only the broken
element in lenient mode and must say that the original refuses the package):

- missing or empty `identifier`;
- duplicate base identifier;
- an unknown element name at a level the loader walks (§1.2);
- an attribute value that does not parse (`order`, booleans, `type`);
- a `Banner` with no texture path;
- an unreadable or broken XML file.

Do **not** fail the package (release build of the original):

- a `Banner` texture path that names a missing file: reported as a red console message
  only (in debug builds of the original it is a real error and would fail the package;
  derived). The banner then shows nothing (§5.3).
- a `ScriptedEvent`, `nexttutorial`, `levelparams`, submarine or outpost that does not
  exist: not checked at load; only matters when the tutorial runs.

## 2. Display texts

For a tutorial whose prefab identifier is `<id>` (spelled as in the XML):

- **Completion name** and **display-name key**: `tutorial.<id>` (e.g. `tutorial.basic`).
- **Description key**: `tutorial.<id>.description`.
- End message key (runtime only): `tutorial.<id>.completed`.

Lookup follows `texts.md` §3 with no explicit fallback: current language, then English;
if neither has the key, the text is empty (`texts.md` §3.1). Keys are case-insensitive,
so a prefab spelled `Basic` uses the same keys as `basic`. Texts are resolved lazily and
follow language changes (`main-menu.md` §8).

The display name is used both as the list entry text and as the header above the
description; the description is shown wrapped below it. Description texts contain
`\n` line breaks (vanilla `roles` lists the five jobs on separate lines), which
`texts.md` §1.2 already turns into newlines.

An empty display name gives an empty entry (still selectable). Its minimum height is
twice the measured height of an empty string; what that measures to is **UNVERIFIED**
(verify: a test mod with a tutorial whose name key is missing; measure the entry).

Other keys on the panel (`main-menu.md` §5.5): `startgamebutton` (start button),
`TutorialButton` (the menu button that opens the panel).

## 3. Order and filtering

### 3.1 Which tutorials are listed

Every **active** tutorial prefab (`content-packages.md` §5.2: the winning override or
the base, minus those hidden by a clearing file) gets one entry. There is no other
filter: no hidden or disabled flag, no platform check, no DLC check, no check that the
tutorial can actually run (missing event, submarine and so on), and no check of
completion. Completed tutorials stay listed (with a check mark, §4.5).

### 3.2 Order

- Entries are sorted by `order`, ascending (int comparison; missing `order` sorts last
  with the largest int).
- Ties: the original uses a stable sort over the prefab collection's enumeration order,
  which is the iteration order of a concurrent hash map, i.e. **not defined** by the
  data. Abyssal breaks ties by the identifier compared case-insensitively (ordinal), so
  the result is deterministic. Original tie order in practice: **UNVERIFIED** (verify:
  test mod with two tutorials without `order`, observe the list in the original over a
  few restarts).
- The first entry in this order is selected when the panel is built (no selection sound
  for this initial selection; derived from the list box's default).

### 3.3 Empty list

With no tutorial prefabs, the list is empty, nothing is selected, header and
description are empty, the banner holder shows no image, and the start button does
nothing (derived).

### 3.4 Rebuild on content changes

The list is rebuilt whenever the tutorial prefab collection is re-sorted (any change of
the enabled packages that loads or unloads tutorial files), if the main menu already
exists. A rebuild selects the first entry again and starts without check marks; check
marks come back the next time the panel is opened (§4.5). The original's rebuild
duplicates the panel content (`main-menu.md` §5.5); Abyssal rebuilds cleanly.

## 4. Completed tutorials

### 4.1 Storage

- In `config_player.xml` (`settings.md` §1): a child `tutorials` of the root
  `<config>` element.
- Each completed tutorial is one child element `Tutorial` with one attribute `name`,
  whose value is the completion name `tutorial.<id>` (§2), e.g.
  `<Tutorial name="tutorial.basic" />`.
- Nothing else is stored: no date, no count, no per-role progress.
- The shipped `config_player.xml` contains an empty `<tutorials />`.

### 4.2 Reading

- Read once when the player config is loaded at startup.
- The first child of `<config>` named `tutorials` (ignoring case) is used. If there is
  none, or the config file is missing or unreadable, the completed set is empty.
- **Every** child element of it counts, whatever its name (not only `Tutorial`);
  comments and text are ignored.
- Its `name` attribute (name matched ignoring case) is read as an identifier. A missing
  or empty `name` adds the **empty** identifier to the set (harmless; it never matches a
  tutorial, but it is written back, §4.3).
- The set compares case-insensitively; duplicates collapse to the first spelling.
- Names that match no current tutorial are kept (and written back); the set is
  independent of the loaded content.

### 4.3 Writing

- Written as part of every save of the player config (`settings.md` §8), in the place
  given there (after `debugconsolemapping`, before `submarinesettings`). The element is
  always written, empty if the set is empty (`<tutorials />`).
- One `Tutorial` element with a `name` attribute per set member, using the spelling
  kept in the set. Formatting as in `settings.md` §8 (each attribute on its own line).
- Order: the set's iteration order. Derived from the .NET hash set used: entries read
  from the file in document order (first spelling of each), followed by tutorials
  completed in this session in completion order, since entries are never removed.
  **UNVERIFIED** (verify: config with three names, complete a fourth, compare the file).
  Abyssal writes exactly this order so that files round-trip unchanged.
- The empty identifier (from §4.2) is written as `name=""` (derived).

### 4.4 When a tutorial becomes completed

- The tutorial's scripted event contains a `TutorialCompleteAction` element; when that
  action runs inside a tutorial session it starts the completion sequence. Vanilla
  `TutorialEvents.xml` has six of them (the `roles` tutorial completes once per job
  path).
- The completion sequence (runtime, summarised for the panel's sake): wait while the
  pause menu is open; take control away from the player; wait 4 s; if the definition
  has an end message (`Restart`, or `Continue` whose `nexttutorial` exists), show it and
  wait for either button; then start the 3 s fade/camera transition. **At the start of
  that transition** the completion name is added to the set and the whole player config
  is saved immediately. After the transition the game returns to the main menu,
  restarts, or starts the next tutorial.
- Both end-message buttons lead to completion. Dying, quitting through the pause menu
  or closing the game before that point does not complete the tutorial.
- The config is saved once per tutorial session that completes, even if the name was
  already in the set (a session started again through Restart does not save again;
  derived).
- Completing tutorials does not change `tutorialskipwarning` (`main-menu.md` §5.4).

### 4.5 Check marks in the panel

- Every time the Tutorials panel is selected (opened), each entry whose completion name
  is in the set gets a check mark if it does not have one yet (geometry and style in
  `main-menu.md` §5.5).
- Check marks are only added, never removed while the entries exist. They are not
  updated while the panel stays open; completion happens in game, so returning to the
  menu and opening the panel again shows the new mark.
- Comparison is case-insensitive (`tutorial.Basic` in the config marks `basic`).

## 5. Banner

### 5.1 Loading

- The `Banner` child is turned into a sprite when the tutorial definition is loaded,
  with **lazy** texture loading: the image file is not read at load.
- The texture path is a content path (`content-packages.md` §4; `%ModDir%` allowed,
  case-insensitive resolution), relative to the game folder as usual. A per-language
  `<override language="…">` child replaces `texture` and/or `sourcerect` for the
  language active **when the definition is loaded** (`gui-layout.md` §9.1).
- Missing `texture` → error, package fails (§1.6). A path whose file does not exist
  is detected at load and reported (non-fatal in release, §1.6).
- The texture is read the first time the tutorial is selected in the panel. Because the
  first entry is selected when the panel is built, the first tutorial's banner is read
  when the main menu is created (or rebuilt), not when the panel opens (derived). A
  read that fails leaves the sprite without a texture for the rest of the session (no
  retry, apart from a few immediate retries on I/O errors).
- `sourcerect` with zero width or height takes the texture's size (`gui-layout.md`
  §9.1); without `sourcerect` the whole image is used. Vanilla banners are whole
  1280×568 images.

### 5.2 Drawing

- The banner is drawn by the panel's image (`main-menu.md` §5.5) as a given sprite, not
  a style: `gui-layout.md` §10.2, scaling mode `ScaleToFitSmallestExtent` (the whole
  banner visible, centred, letter-boxed inside the holder), colour white.
- Selecting another tutorial swaps the sprite and recomputes the scale.

### 5.3 No banner or no texture

- A tutorial without a `Banner` element: the image has no sprite and no style, so
  **nothing** is drawn; the banner holder's `InnerFrame` style shows through. The
  original also sets the image colour to black in this case, but with nothing to draw
  that has no visible effect (derived; note that `main-menu.md` §5.5 says "black",
  which this section corrects: verify in the original with a test mod whose tutorial
  has no banner).
- A banner whose texture could not be read: also nothing drawn (the magenta outline of
  `gui-layout.md` §9.1 is not used by this image; derived).

## 6. Start button

The start button starts the tutorial of the selected entry; with no selection it does
nothing. Starting leaves the main menu through the loading screen. Everything after
that is out of scope (§7).

## 7. Running a tutorial (out of scope; pointers)

A later `tutorial-mode.md` spec will need, at least:

- Game mode preset `tutorial` (single-player); session with the tutorial's submarine
  (`submarinepath`), forced start outpost (`outpostpath`), level from `levelseed` and
  the level generation parameters named by `levelparams` (identifier lookup; biome =
  first biome that allows those parameters, else the first biome; if the parameters do
  not exist, a level from the seed alone). Sources: `C/GameSession/GameModes/Tutorials/Tutorial.cs`,
  `C/GameSession/GameModes/Tutorials/TutorialMode.cs`.
- The scripted event named by `ScriptedEvent identifier`, looked up among all event
  prefabs (`RandomEvents` files; vanilla `Content/Tutorials/TutorialEvents.xml`); a
  missing event is an error only at run time. Source: `S/Events/EventSet.cs`.
- The player character from `CharacterInfo` (job, species, variant, skills), spawned at
  a human spawn point of the start outpost; items without one of the
  `startingitemtags` removed from the inventory; the ID card gets extra access tags. A
  definition without `CharacterInfo` is not handled by the original when starting
  (derived); Abyssal must report an error instead of crashing.
- World tweaks: main submarine invulnerable, outpost walls indestructible, doors cannot
  be welded, door item requirements cleared unless locked; oxygen never below a
  minimum; `allowcharacterswitch`; `disablebotconversations` stops idle crew chatter.
- End message flow (§4.4) with text keys `tutorial.<id>.completed`, `restart`,
  `campaigncontinue`, `pausemenuquit`; death flow with `Tutorial.TryAgainHeader`,
  `Tutorial.TryAgain`, `Yes`, `No`.
- Tutorial segment, highlight and objective event actions, and the objective UI
  (`C/GameSession/ObjectiveManager.cs`, `S/Events/EventActions/`).
- Outpost generation: outpost files whose path equals any tutorial's `outpostpath` are
  never chosen as random outposts (the "include tutorial outposts" option of the
  original has no effect). Vanilla lists `BasicsTutorial.sub` and `TutorialOutpost.sub`
  as `Outpost` entries for this reason. Source: `S/Map/Outposts/OutpostGenerator.cs`.
- Analytics design events on completion and death (`gameanalytics.md`, when written).

## 8. Vanilla data (1.15.40.0)

| Order | Identifier | Completion name / name key | Description key | Banner | End message |
|---|---|---|---|---|---|
| 1 | `basic` | `tutorial.basic` | `tutorial.basic.description` | `Content/Tutorials/BasicTutorialBanner.png` (1280×568) | `continue`, next `roles` |
| 2 | `roles` | `tutorial.roles` | `tutorial.roles.description` | `Content/Tutorials/RolesTutorialBanner.png` (1280×568) | `restart` |

- `basic`: submarine `Content/Submarines/Selkie.sub`, outpost
  `Content/Tutorials/BasicsTutorial.sub`, level defaults (§1.3), event
  `tutorial_basic_1`, character `assistant` with five skills at 50, starting tags
  `clothing,mobileradio`.
- `roles`: submarine `Content/Tutorials/Dugong_Tutorial.sub`, outpost
  `Content/Tutorials/TutorialOutpost.sub`, `levelparams="ColdCavernsTutorial"`,
  `levelseed="nLoZLLtza"` (both equal to the defaults), `allowcharacterswitch="true"`,
  event `tutorial_roles_start`, character `assistant` with five skills at 10, starting
  tags `clothing,mobileradio,identitycard`.
- All thirteen shipped languages contain the name and description keys of both
  tutorials (one entry each, no overrides). Display names: English "Basics" / "Roles",
  Russian "Основы" / "Роли".
- Expected panel on a fresh install: two entries, "Basics" selected, its banner and
  description shown, no check marks.

## 9. Abyssal notes

- Load tutorial definitions with the generic prefab loader (`content-packages.md` §5).
  Keep the parsed runtime fields (§1.3, §1.4) even though the menu does not use them,
  so the future runtime spec needs no reload.
- The completed set is part of the player config model (`settings.md`); it must
  round-trip: names of unknown tutorials, spellings, order (§4.3) and the empty-name
  quirk are preserved.
- Tie-breaking of equal `order` values (§3.2) is Abyssal's choice, made for
  determinism; it can only differ from the original when two tutorials share an order.
- Banner texture reads happen off the simulation thread and must not block the main
  thread (`AGENTS.md` §4); until the texture is ready nothing is drawn in the holder.

## 10. Test plan

Hand-written fixtures only (no vanilla files):

1. **Parse defaults**: a `Tutorials` file with one `<Tutorial identifier="a"/>` →
   order 2147483647, `disablebotconversations` true, `allowcharacterswitch` false,
   default paths, seed and level params, no banner, end type `None`, empty event.
2. **Parse full**: a tutorial with every attribute and child (`Banner` with
   `sourcerect`, `EndMessage type="CONTINUE" nexttutorial="b"`, `CharacterInfo` with two
   `Skill`s, `ScriptedEvent`) → all values read; element and attribute names in mixed
   case accepted; second `Banner` child ignored.
3. **Containers**: root `<Tutorial>`; nested `<Tutorials><Tutorials>…`; `<Override>`
   root and `<Override>` inside `<Tutorials>`; `<Clear/>` → loaded / overriding /
   hiding as in `content-packages.md` §5.2.
4. **Errors**: missing identifier, empty identifier, unknown element `<Tutorialz>`,
   `order="x"`, `EndMessage type="later"`, `Banner` without `texture`, duplicate base
   identifier across two packages → each fails the package (strict mode) and is
   reported; lenient mode skips only the element. Banner with a missing image file →
   reported, package still loads.
5. **Order**: orders 5, -1, missing, 5 → sequence -1, then the two 5s by identifier,
   then the missing one; first entry selected.
6. **Texts**: fixture text packs in English and a second language; the second language
   lacks `tutorial.a.description` → English description shown; neither language has
   `tutorial.b` → empty entry text. Prefab spelled `A` finds key `tutorial.a`.
7. **Completed, read**: config with `<TUTORIALS><Tutorial name="tutorial.a"/><Foo
   name="Tutorial.A"/><Tutorial/><Tutorial name="tutorial.gone"/></TUTORIALS>` → set
   {`tutorial.a`, empty, `tutorial.gone`}; `a` checked, case-insensitively.
8. **Completed, write**: round-trip of fixture 7 gives `Tutorial` elements in the order
   `tutorial.a`, `""`, `tutorial.gone`; after completing `b`, `tutorial.b` is appended;
   missing `<tutorials>` in input → empty `<tutorials />` written.
9. **Check marks**: open panel → marks on completed entries only; complete a tutorial
   (simulated) and reopen → mark added; content rebuild → no marks until reopened.
10. **Banner**: tutorial with banner (small hand-made PNG fixture, e.g. 64×32) in a
    holder of 100×100 → drawn at scale min(100/64, 100/32), centred; tutorial without
    banner → nothing drawn in the holder.
11. **Parity (ignored, needs install)**: load vanilla `Tutorials.xml` and compare with
    §8; screenshot parity of the Tutorials panel on a fresh config and on one with
    `tutorial.basic` completed.
