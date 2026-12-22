# In-game hints (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79. Describes the hint boxes that explain
a situation the first time it comes up: which exist, when each appears and closes, "don't show
again", and the box itself. Written in our own words; no code copied.

Related: `gui-layout.md` §10.10 (message boxes), `character-hud.md`, `crew-and-orders.md`,
`settings.md` (`disableingamehints`), `texts.md`.

## Sources

- `C/GameSession/HintManager.cs` (conditions, order, reminders)
- `C/GUI/GUIMessageBox.cs` (type `Hint`: layout, slide)
- `C/Settings/IgnoredHints.cs` (remembered hints)
- Install (read only): `hintmanager.xml` in the game folder (not in `Content/`), `hint.*` and
  `hintmessagebox.*` texts

(`C/` = `Barotrauma/BarotraumaClient/ClientSource/`.)

## 1. The hint file

`hintmanager.xml`: every element without children is a hint; its identifier is the path of
element names joined with dots (`onstartedinteracting.item.reactor`), compared without letter
case. Only hints in the file can appear. Attributes of a hint: `tags` (item tags it is about),
`order` with `orderoption` (an order given along with it). The `<reminder>` element holds
`timebeforereminders` (vanilla 300 s) and `remindercooldown` (120 s).

## 2. When hints can appear

All of: the setting `disableingamehints` is off; no other hint is open; a character is
controlled; the mode is a campaign or a mission mode (not the test mode or a tutorial); no
objective of an event is shown; the game screen is shown.

A hint then appears unless it was ticked "don't show again" (kept in the settings file) or
already appeared this round. Its text is `hint.<identifier>` (`divingsuitwarning` has no
prefix); without a text nothing appears. Appearing plays the UI sound `UIMessage` and flashes the
box for 0.75 s in the icon's colour, else orange.

While a hint is open nothing else is checked, only its own closing condition.

## 3. The hints

"User" = the controlled character.

| Hint | Appears when | Closes by itself when |
|---|---|---|
| `onstartedcontrolling.job.<job>` | round start, not in an outpost level, once the loading screen and the opening pan are over and no message box is open. Icon and colour of the job. With an `order`: the user gets that order at the highest priority (skipped when it needs a target and there is none) | – |
| `onstartedinteracting.brokenitem` | the user selects an item (not a ladder, not a connection panel in use) that is below a repair threshold | – |
| `onstartedinteracting.lootingisstealing` | … an item of an outpost that contains something that may not be taken | – |
| `onstartedinteracting.turretperiscope` | … a `periscope` connected to a turret. `[shootkey]`, `[deselectkey]` | – |
| `onstartedinteracting.item.<x>` | … an item with one of the hint's `tags` (file order). Not while the repair interface shows | – |
| `onisinteracting.reactorwithextrarods` | the selected reactor is on and holds more than one `reactorfuel` | – |
| `ondivinggearoutofoxygen` | worn outer clothes with `divinggear` whose contents are used up or missing | taken off, or refilled |
| `divingsuitwarning` | outer clothes with `deepdiving` that do not protect from the pressure here, and a door from the user's room to the outside within 400 units | – |
| `onadjacenthull.highpressure` | a door within 400 units in a friendly submarine leads to a room with lethal pressure > 5; no such suit worn | – |
| `onadjacenthull.highwaterpercentage` | … to a room more than 75 % under water that is not a ballast room | – |
| `onballastflorainfected` | the flora can be noticed in the user's room, or its report was added | – |
| `onafflictiondisplayed` | an affliction icon of the user appears (not a buff, not low oxygen, strength ≥ icon threshold). `[key]` = health key; the affliction's icon and colour | the health window opens |
| `onshowhealthinterface` | the health window opens | it closes |
| `onshowcommandinterface` | the command interface opens (also ends the reminder of it) | it closes |
| `onshowcampaigninterface.map` | the campaign map opens | it closes |
| `onshootwithoutaiming` | the user fires without aiming an item with one of the `tags` that needs aiming; nothing selected or focused, no selection ended in the last second, the mouse is on no interface. `[key]` = aim key | the aim key is held |
| `onweldingdoor` | the user welds a door that is ≥ 20 stuck | – |
| `ontryopenstuckdoor` | the user tries to open a stuck door | – |
| `onobtaineditem.<identifier or tag>` | such an item gets into the user's inventory (identifier first, then its tags) | – |
| `geneticmaterial.useinstructions` | the same with a `geneticmaterial` or `geneticdevice` | – |
| `onequip.<identifier or tag>` | the user equips such an item | – |
| `onstoleitem` | the user steals an item | the item left the user's inventory |
| `onhandcuffed` | the user's hands get locked | they are free |
| `onlimbsevered` | the user loses a limb and lives | – |
| `oncharacterunconscious`, `oncharacterkilled` | … happens to the user; killed: only while someone of the crew lives | – |
| `onrepairfailed` | a repair by the user fails | – |
| `onreactoroutoffuel` | the submarine's reactor has less than one unit of fuel available | it has fuel |
| `onsonarspottedenemy` | the sonar the user operates finds a hostile creature | – |
| `onautopilotreachedoutpost` | the autopilot of a player submarine, not maintaining its position, is on the last node of its path and that node lies in the main tunnel; with the level's start (end) chosen: only if there is an outpost and the submarine is at that exit | – |
| `onapproachingcheckpoint` | campaign, on the way between locations whose end location has an outpost, the end outpost without exit points: while the user has the navigation terminal open, one of its free ports comes within 2000 px of a fitting free port of the end outpost | docked to it |
| `onsubmarinehelpedagainstattacker` | a hit on a monster that attacks the submarine of an encounter mission raised its faction's reputation; `[faction]` = the name | – |
| `onitemmarkedfordeconstruction` | the user marks an item for deconstruction | – |
| `ondeconstructorder` | the order `deconstructitems` is given while no item is marked | – |
| `onitemmarkedforrelocation` | an item is noted to be moved to the main submarine, or a bot starts a deconstructor of an outpost | – |
| `repairingsabotageditem` | five seconds after the user began to repair an item that a traitor sabotaged | – |
| `prostheticinterfaceopened` | the prosthetics panel of the health window is opened by the quick action (not by its tick box) | the window closes |
| `onavailabletransition.<kind>` | the level can be left that way (vanilla: `progresstonextemptylocation`, `returntopreviousemptylocation`) | – |
| `geneticmaterial.onrefiningorcombining` | the station at which the user stands starts with nothing but genes in it | – |
| `radiojammed`, `ventinfestation`, traitor and voice chat hints | as named | – |

### 3.1 Reminders

Checked last, in a level: not before `timebeforereminders` after the round start and
`remindercooldown` after the last reminder. The first that can appear: `characterchange` (single
player), `commandinterface` (not in outpost levels; closes when it opens), `tabmenu` (closes when
it opens), `toolbelt` (while one is worn in the bag slot). Switching characters, opening the
command interface or the tab menu, and hovering a toolbelt's contents end the matching reminder
for the round.

## 4. The box

Style `GUIMessageBox.Hint` for the frame; hidden with the HUD. Width = the default message box
width × 1.25. With s = a fifth of the item frame margin (x, y): content inside the frame less 2 s,
column with spacing s.y:

- top: the icon (0.15 of the width, at most 40 px × the vertical UI scale high; `GUIButtonInfo` in orange without an icon
  of its own) beside the wrapped text (0.85), vertically centred;
- bottom (0.9 of the width): left (0.67) two tick boxes, `hintmessagebox.dontshowagain` and
  `hintmessagebox.disablehints`, each with its `…tooltip`; right (0.33) a small button
  `hintmessagebox.dismiss`.

Height = s.y + max(s.y + text + s.y, icon) + s.y + both tick boxes + s.y.

The box is anchored to the top right, 64 GUI units from the right edge. It slides in from above
the screen to y = 114 GUI units (the height of the top button row, 50, + 64) and out to the right,
half a second each (smoothstep, `gui-layout.md` §10.10).

Ticking "don't show again" remembers the hint, unticking forgets it; ticking "disable hints"
switches the setting on and saves it. The remembered hints are the comma-separated attribute
`identifiers` of `<ignoredhints>` in the settings file.

## 5. Test plan

File parsing (nesting, dotted names, tags, orders); one hint at a time, once per round, never a
remembered one; reminder times; closing conditions; the layout test of `AGENTS.md` §5 in English,
Russian and German at 1920×1080 and 1280×720; a screenshot.

## Implementation status (Abyssal)

2026-12-22: `abyssal-content/src/hints.rs` (file), `sim/hint_facts.rs` (the character's situation, looked
at four times a second), `view/hints.rs` (rules, triggers), `abyssal-ui/src/hud/hints.rs` (box). The
remembered hints are `gameplay.ignored_hints`, imported from the original's settings; "Reset in-game
hints" clears them. Scripted runs show none.

`onsonarspottedenemy` appears as soon as a hostile creature is in range of the active sonar the user
works, not when the ping passes it.

Since 2026-12-22 also: `onautopilotreachedoutpost`, `onapproachingcheckpoint`,
`onsubmarinehelpedagainstattacker` (the faction comes from `missions::encounter_helped`),
`onitemmarkedfordeconstruction`, `ondeconstructorder`, `onitemmarkedforrelocation` (a bot starts a
deconstructor of an outpost).

`prostheticinterfaceopened` since 2026-12-22 too. The triggers added on 2026-12-22 have no tests of
their conditions.

Not triggered: traitor and voice chat hints (phase 6); `repairingsabotageditem`: only
sabotage by a traitor starts the timer it asks for (phase 6); `ventinfestation`: **nothing in the
original calls it** (searched 2026-12-22), so it never appears there either. "Obtained" and "equipped" are found by comparing the inventory, so items a character had when
it was taken over are no news.
