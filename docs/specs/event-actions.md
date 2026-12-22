# Event actions (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79 (`$ABYSSAL_REFERENCE_SRC`), .NET 8.
Describes every action a scripted event can run: how actions are built from XML, the common
execution protocol (finished / go to / update / reset), sub-action groups and branching,
target tags, and the behaviour of each vanilla action type plus the Home & Harbor actions.
Companion of `events.md`, which owns the event manager, event sets, monster/artifact/
malfunction events, the scripted-event runner, the event log and the save state. Written in
our own words; no code copied. Constants and formulas are reproduced because behaviour
depends on them.

Markers: "Derived" = read from the reference source, not yet seen in a running game.
"Data" = read from the install (`$ABYSSAL_GAME_DIR`, read
only). **UNVERIFIED** = needs the running game; each has its check in §14.

Path abbreviations: `S/` = `Barotrauma/BarotraumaShared/SharedSource/`, `C/` =
`Barotrauma/BarotraumaClient/ClientSource/`, `V/` = `Barotrauma/BarotraumaServer/ServerSource/`,
`A/` = `S/Events/EventActions/`, `H/` = `DLC/Home & Harbor/SharedSource/`. Inside the
per-action chapters (§9–§12) paths without a prefix are relative to `Barotrauma/`.

Related specs: `events.md` (runner, targets cache, event log, network frame), `random.md`
(streams, `SH` = string hash §4.1, weighted pick §3.5), `status-effects.md` and
`conditionals.md` (status effects and property conditionals used by actions), `missions.md`
(mission prefabs, `ActionsOnSuccess`/`ActionsOnFailure`, mission state, unlock helpers),
`campaign-map.md` (locations, connections, discovery, type changes), `outpost-generation.md`
§2.4 and §18 (NPC sets, human prefabs, outpost NPC creation, spawn point search),
`ai-objectives.md` / `ai-human.md` (objectives the NPC actions add), `crew-and-orders.md`
(orders), `inventory.md`, `character-health.md`, `afflictions.md`, `texts.md` (text lookup,
`ConstructDescription`-style text elements), `gui-layout.md` and `ui-style.md` (message boxes,
styles), `objectives-hud.md` (objective list), `tutorials.md` (tutorial mode),
`save-format.md` §5.10 (campaign metadata), `chat.md` (force-say lines).

## Sources

- `A/EventAction.cs` (instantiation, sub-action groups, hull tagging helper)
- `A/BinaryOptionAction.cs`, `A/Label.cs`, `A/GoTo.cs`, `A/WaitAction.cs`,
  `A/OnRoundEndAction.cs`
- `A/ConversationAction.cs`, `C/Events/EventActions/ConversationAction.cs`,
  `V/Events/EventActions/ConversationAction.cs`, `V/Events/EventManager.cs` (`ServerRead`),
  `C/Events/EventManager.cs` (`ClientApplyNetworkMessage`)
- `A/SpawnAction.cs`, `A/TriggerAction.cs`, `A/MissionAction.cs`,
  `V/Events/EventActions/MissionAction.cs`
- Every other file in `A/` and its client (`C/Events/EventActions/`) and server
  (`V/Events/EventActions/`) partials, listed at the top of each section in §6–§11
- `S/Events/ScriptedEvent.cs` (target lookup, used by every action)
- `S/Events/Missions/Mission.cs` (`ApplyActions`), `S/Events/Missions/MissionPrefab.cs`
- `S/GameSession/Data/CampaignMetadata.cs`, `S/StatusEffects/PropertyConditional.cs`,
  `S/Characters/AI/Objectives/AIObjectiveManager.cs`, `S/Characters/HumanPrefab.cs`,
  `S/Map/WayPoint.cs`, `S/Networking/INetSerializableStruct.cs`
- `C/GameSession/ObjectiveManager.cs`, `C/GUI/GUIMessageBox.cs`
- `S/Plugins/PluginData.cs`, `S/Plugins/Services/Implementation/ImplEventActionRegistrar.cs`
- Home & Harbor: `H/Plugin.cs`, `H/Events/*.cs` and the DLC systems they call (listed per
  section in §11)
- Data: every `RandomEvents` file of `Content/ContentPackages/Vanilla.xml`,
  `Content/Missions.xml`, the DLC's `filelist.xml` and `Content/Events/*.xml`

---

## 1. Building actions from XML

### 1.1 Element name → action type

Every child element of a scripted event (and of a sub-action group, §2.3) is one action. The
element name chooses the type:

1. `TutorialSegmentAction` → `EventObjectiveAction`; `TutorialHighlightAction` →
   `HighlightAction` (case-insensitive).
2. Otherwise a base-game action type with that name, case-insensitive. Renamed types keep
   their old names as aliases (`SetTraitorEventStateAction` → `SetEventStateAction`).
3. Otherwise an action type registered by a loaded plugin (Home & Harbor, §12), matched
   **case-sensitively** by exact name. Base-game names win on a clash.
4. Nothing found → error "could not find an event action class" and the element is
   **dropped**: the event (or group) simply has one action fewer. A constructor failure is
   reported and drops the action the same way.

Elements that are never actions: `icon` directly under the event root (event log icon,
`events.md` §2.3); `OnRoundEndAction` directly under the event root (stored separately,
§10.31); `StatusEffect` as an action or sub-action (error, skipped; status effects belong
inside `StatusEffectAction`).

Abyssal: a registry from lower-cased element name to an action constructor, plus a second
registry for plugin/DLC names with exact-case lookup. Unknown names are reported through the
content error path (`AGENTS.md` §5); the original drops only the action, not the event or
package, so Abyssal does the same.

### 1.2 Attributes

Attributes bind to the action's declared properties by name, case-insensitively, with the
type parsing of `xml-reading.md` §4 (booleans case-insensitive, enums by case-insensitive
name or number, comma lists for arrays, `x,y` vectors). An attribute that matches no property
is ignored (no warning). Each section lists attribute name, type and default. Some actions
read extra attributes by hand (legacy aliases); those are listed per action.

### 1.3 Owners

An action has either a **parent event** (every action inside a scripted event) or, when it
was built from a mission prefab's `ActionsOnSuccess`/`ActionsOnComplete`/`ActionsOnFailure`,
no parent event and later a **parent mission** (`missions.md` §6.6). Actions that need the
parent event (tags, event identifier) misbehave or crash in the mission context; the
per-action notes say so. Vanilla has no mission-owned actions; the DLC's `Missions.xml` has
some (`EventLogAction`, `DiscoverLocationAction`, `SetOutpostOwnershipAction`).

---

## 2. Execution protocol

### 2.1 Interface of an action

Every action answers four requests:

- **Finished?** → yes/no, and optionally a **go-to label** (text). Asked by its owner every
  frame before updating it.
- **Update(dt)** → advances the action. Only called while the action is not finished.
- **Reset(end conversations: bool, default true)** → returns the action to its initial
  state. Called on every top-level action when the event jumps to a label (§2.5), and by a few
  actions on their own groups.
- **Set go-to target(label)** → true if this action is, or contains, the label; it then
  positions itself (and its groups) at the label. Default: false.

Plus **can be finished?** (default yes): if the current top-level action answers no, the
whole event finishes at once (`events.md` §9.5). No vanilla action overrides it (derived).

### 2.2 One-shot actions

Most actions follow one pattern: a private "done" flag; the first Update performs the whole
effect and sets the flag; Finished? returns the flag; Reset clears it (so after a jump the
action runs again when reached again). Each section says "one-shot" when it follows this
pattern and lists exceptions (actions that wait, retry or never finish).

### 2.3 Sub-action groups

Several actions own **groups** of sub-actions: `Success`/`Failure` of check actions (§2.4),
the options and the `Interrupt` group of `ConversationAction` (§5), `OnRoundEndAction`.
A group is an ordered list of actions with a cursor (starts at 0):

- **Finished?**: if the cursor is inside the list, ask the current sub-action. If it is
  finished **without** a label, move the cursor by one. If it is finished **with** a label,
  report finished with that label (the cursor stays). Then the group is finished when the
  cursor is past the end. So per frame the cursor advances **at most one** step per group.
- **Update(dt)**: updates only the sub-action at the cursor (nothing past the end).
- **Reset**: resets every sub-action (passing the end-conversations flag), cursor to 0.
- **Set go-to target**: cursor to 0, then the first sub-action that accepts the label
  (searching into its own groups) becomes the cursor; returns whether one did.
- A group's element can carry attributes bound to group properties (only conversation options
  have any, §5.2).

Timing consequence (matters for parity of frame counts): each frame the owner asks
Finished? first and, only if not finished, calls Update. A chain of N one-shot sub-actions
therefore takes about N + 1 frames: frame k updates sub-action k (it performs its effect),
frame k + 1's Finished? advances past it and the same frame's Update runs sub-action k + 1.

### 2.4 Check actions ("binary option")

All `Check…` actions, `RNGAction`, `SkillCheckAction`, `CountTargetsAction` and several DLC
actions share this base:

- Children `Success` and `Failure` (case-insensitive; the first of each name counts, later
  ones are ignored) become groups; any other child element is ignored by the base.
- State: result = undecided / success / failure.
- **Update**: if undecided, evaluate the condition; the result may stay undecided (only
  `CheckItemAction` ever returns undecided, so it re-evaluates every frame). If decided,
  update the chosen group.
- **Finished?**: decided, and the chosen group is absent or finished (labels from the group
  pass up).
- **Reset**: reset both groups, result undecided.
- **Set go-to target**: if the `Success` group accepts the label → result success; else if
  `Failure` accepts it → result failure; else false.
- A parent mission given to the action is passed on to every sub-action of both groups.

The evaluation happens once per decision: the condition is **not** re-checked later unless a
jump resets the action. Vanilla builds "wait until" loops explicitly (`Failure` → `WaitAction`
→ `GoTo` a label placed before the check).

### 2.5 Labels and jumps

- `Label` (attribute `Name`, string, default empty): finished immediately; accepts a go-to
  target when the label text equals `Name` (ordinal, case-insensitive). Reset: nothing.
- `GoTo` (attributes `Name` string empty; `MaxTimes` int −1; `EndConversation` bool true):
  when asked Finished?, if its counter < `MaxTimes` or `MaxTimes` ≤ 0, it returns finished
  with label `Name` and increments the counter; otherwise it returns finished without a label
  (execution continues after it). The counter is **never reset** (Reset does nothing), so
  `MaxTimes` limits jumps over the whole life of the event instance. Its Update is never
  needed (it is finished on the first ask).
- When the event's current top-level action reports a label, the runner (`events.md` §9.5)
  looks up the **first** `GoTo` in the whole action tree (depth-first, §2.6) whose `Name`
  equals the label (ordinal, case-sensitive comparison of the stored texts) to read its
  `EndConversation`; no such GoTo (labels can also come from
  `ConversationAction.InterruptedGotoLabel`) → end conversations = true. Then it resets
  **every top-level action** with that flag, and asks the top-level actions in order to set
  the go-to target; the first that accepts becomes the current action. None accepts → warning
  "could not find the label", and the event finishes.
- Load-time checks (warnings/errors only, behaviour unchanged): a label with no GoTo (or
  conversation interrupt label) pointing at it → warning; a GoTo with no matching label or
  with several matching labels → error.

`InterruptedGotoLabel` defaults to `_end`; vanilla never defines a label `_end`, so an
interrupted conversation normally ends the event through the "label not found" path (with a
warning).

### 2.6 The action tree

"All actions of an event" = depth-first walk over the top-level actions: each action, then
the sub-actions it exposes (binary options: `Success` actions then `Failure` actions;
conversations: the actions of every option in order; others: none), each with its depth
(top level = 1). Used by jumps (§2.5), the conversation follow-up warning (§5.9),
`CancelEventAction`, and the server's conversation lookup (§5.7). The `Interrupt` group of a
conversation and the `OnRoundEndAction` are **not** part of the tree.

### 2.7 Common conventions for all actions

- **Where actions run.** Scripted events run only in single player or on the multiplayer
  server; clients never run them (`events.md` §5). Client-build code paths of actions
  therefore only matter in single player; whatever clients must see comes through the
  `EVENTACTION` messages (`events.md` §14) or normal entity sync.
- **deltaTime**: the session's frame step for normal event flow; 1.0 inside
  `OnRoundEndAction` and mission-owned actions.
- **Random numbers.** Unless a section says otherwise, actions draw from the **unsynced**
  stream (`random.md` §3.1). The exact sequence is never visible to clients, so Abyssal may use
  any generator for these draws (`random.md` §8). The only seeded generator is
  `MissionAction`'s (§8).
- **Numbers and booleans in text values** (`CheckDataAction`, `SetDataAction`): the original
  runs with invariant globalization: `.` is the decimal point and the default float parse
  also accepts thousands separators, so `"1,5"` parses as 15; booleans parse
  case-insensitively with surrounding spaces trimmed.
- **Identifiers** compare case-insensitively (ordinal ignore-case).
- **Text lookups**: "lookup X, fallback literal" means: the text with tag X in the active
  language (`texts.md`); if there is none, the raw attribute text after XML symbol
  replacement (`&amp;`-style entities and the game's symbol escapes).
- **Hull tagging helper** (used by several actions): given an item or character with a
  current hull, "tag hull" adds that hull to a tag; "tag linked hulls" adds the hull **and**
  every hull linked to it. Entities without a current hull are skipped.
- **Target lookup** is `GetTargets(tag)` of `events.md` §9.4.2: explicit targets, predicate
  matches, waypoints carrying the tag, outpost NPCs registered under it; cached per tag.

### 2.8 AI objective helpers used by the NPC actions

(`S/Characters/AI/Objectives/AIObjectiveManager.cs`; full behaviour in `ai-objectives.md`.)

- Priority constants: maximum 100, emergency 90, highest order 70, lowest order 60.
- Adding an objective of a type that does not allow several instances (go-to, combat) first
  removes **every** objective of exactly that type from the manager's top-level list.
  Operate-item objectives allow several; adding one removes only an existing duplicate with
  the same option and the same component.
- "Active objectives of type T" searches only the currently executing objective and its
  sub-objectives (recursively). An objective of type T that exists but is not currently
  executing is **not** found.
- Marking an objective abandoned makes it remove itself on its next update.

---

## 3. Flow actions

### 3.1 `WaitAction`

Attribute `Time` (float, 0). Remaining time starts at `Time` (at construction and on Reset).
Update subtracts dt and clamps at 0. Finished when remaining ≤ 0, so `Time` = 0 finishes on
the first ask without any Update. Vanilla: common (`time` 0.5–600).

### 3.2 `Label`, `GoTo`

§2.5.

### 3.3 `OnRoundEndAction`

Covered in §10.31 (with the other event-control actions).

---

## 4. Time and frames summary

| Position | `Label`, `GoTo` or zero-time `WaitAction` | One-shot action |
|---|---|---|
| top level of the event | finished on the first ask; the next action is updated on the next frame | updated (effect) on frame k, found finished on frame k + 1, next action updated on frame k + 2 |
| inside a group | no extra frame: the group moves past it during Finished? and updates the next sub-action in the same frame | updated on frame k; on frame k + 1 the group moves past it and updates the next sub-action |

Top level vs groups: the event runner advances its index by one when the current action is
finished and does **not** update the next action in the same frame (`events.md` §9.5); a
group advances its cursor during Finished? and the owner then updates the new current
sub-action in the same frame (§2.3). Abyssal must keep both rules: event timing (e.g. how long
a dialog waits before the next line) depends on them.

---

## 5. `ConversationAction`

Sources: `A/ConversationAction.cs`, `C/Events/EventActions/ConversationAction.cs`,
`V/Events/EventActions/ConversationAction.cs`, `V/Events/EventManager.cs` (`ServerRead`),
`C/Events/EventManager.cs` (cases `CONVERSATION`, `CONVERSATION_SELECTED_OPTION`).

Shows a dialog (text plus options) to players, optionally tied to a speaking NPC that the
player must talk to. Each option holds sub-actions that run when it is chosen.

### 5.1 Attributes

| Attribute | Type | Default | Meaning |
|---|---|---|---|
| `Text` | string | "" | Text tag or literal (§5.3). Replaced by a `Text` child if present. |
| `SpeakerTag` | identifier | "" | Event tag of the speaker. Empty = no speaker. |
| `TargetTag` | identifier | "" | Event tag of the player characters the dialog is for. Empty = everyone (or, with a speaker, the player who talks to them). |
| `WaitForInteraction` | bool | true | With a speaker: the dialog opens only when a player interacts with the speaker. |
| `InvokerTag` | identifier | "" | Tag given to the player who started the dialog (the tag is cleared first, so it holds only the latest invoker). |
| `FadeToBlack` | bool | false | Darken the screen while the dialog is open. |
| `EndEventIfInterrupted` | bool | true | With no `Interrupt` group: jump to `InterruptedGotoLabel` when interrupted. |
| `InterruptedGotoLabel` | string | `_end` | §2.5. |
| `EventSprite` | string | "" | Identifier of an event sprite (`events.md` §2.6) drawn as the dialog's background icon; also suppresses the speaker portrait. |
| `DialogType` | enum `Regular`, `Small`, `Mission` | Regular | Dialog size (§5.6). |
| `ContinueConversation` | bool | false | Keep the dialog box open after this action (successive conversations append to the same box). |
| `ContinueAutomatically` | bool | false | With no options: the action finishes as soon as the dialog is shown. |
| `IgnoreInterruptDistance` | bool | false | Do not interrupt when the players walk away from the speaker. |
| `Priority` | int | 1 | Conversation priority on the speaker (§5.4). Outpost service conversations use 0. |
| `DisableCloseButton` | bool | false | No close/continue button when there are no options. |
| `OnlyInterruptInDialogue` | bool | true | Before the dialog opens, do not check for interruption. |
| `ForceSay` | bool | false | The speaker also says the line in chat. |
| `ForceSayInRadio` | bool | false | … over the radio. |
| `ForceSayText` | string | "" | Chat line instead of `Text` (lookup, fallback literal). |
| `ForceSayRemoveQuotes` | bool | true | Strip quotation marks from the chat line. |
| `ForceSayRemoveSquareBrackets` | bool | true | Strip `[…]` spans (with the brackets). |
| `ForceSayEvenIfCantSpeak` | bool | false | Say it despite speech impediments. |
| `ForceSayOnlyShowToOthers` | bool | true | Send the chat line to everyone except the player in the dialog (single player: no chat line at all, unless debug drawing is on). |

Children (names case-insensitive):

- `Option` (any number, in order): an option group (§2.3) with its own attributes (§5.2) and
  sub-actions.
- `Interrupt` (last one wins): a group run when the conversation is interrupted.
- `Text` (last one wins): attribute `tag` replaces `Text`; the element is a text description
  element with `Replace` children (§5.3).
- Anything else: error "unrecognised child element … should be after the conversation, not
  inside it"; ignored.

Every constructed conversation action takes the next value of a **process-wide 16-bit
counter** (first is 1, wraps after 65535) as its network id. Only uniqueness on the server
matters; clients echo it back.

### 5.2 Option attributes

| Attribute | Type | Default | Meaning |
|---|---|---|---|
| `Text` | string | "" | Option label: lookup, fallback literal (resolved on the displaying machine). |
| `EndConversation` | bool | false | Choosing it closes the dialog (see ending options). |
| `ForceSay` | bool | false | The choosing player says the option in chat. |
| `ForceSayInRadio` | bool | false | |
| `ForceSayText` | string | "" | Instead of `Text`. |
| `ForceSayRemoveQuotes` | bool | true | |
| `ForceSayRemoveSquareBrackets` | bool | true | |
| `ForceSayEvenIfCantSpeak` | bool | false | |
| `ForceSayOnlyShowToOthers` | bool | true | |

**Ending options** (which choices close the dialog box): every option that has
`EndConversation`, or has no sub-actions, or has no `ConversationAction` among its direct
sub-actions but has a direct `GoTo` with `EndConversation` true; plus the value −1 when
`ContinueConversation` is false (meaning "the close button / no option closes it").

### 5.3 Text

- Display text: with a `Text` child, the description construction of `texts.md`: base text =
  lookup of `tag` (fallback literal); each `Replace` child (`tag`, `value`, optional `color`)
  replaces every occurrence of its tag. The value is first offered to the event's replacement
  hook (`events.md` §9.6: `eventtag:<tag>` → name of the first target; `location` → the
  level's start location name); if that gives an empty text, the value is split on commas,
  each part looked up (fallback literal) and joined with ", ". With `color`, the value is
  wrapped in the rich-text colour markup (`‖color:<c>‖…‖color:end‖`; an empty `color` means
  `255,255,255,255`). Without a `Text` child: lookup of `Text`, fallback literal.
- Then event variables: `[location]` and `[location1]` → the session's start location name,
  `[location2]` → the end location name (empty when absent).
- On the displaying machine (single player, or the client from the server's text): the
  two-character sequence `\n` becomes a newline, `[speakername]` becomes the speaker's
  display name (if there is a speaker), and input placeholders (`[InputType.X]`, `texts.md`)
  are expanded to key names; the result is rich text.
- In multiplayer the **server** resolves the display text in the server's language and sends
  it; option texts are sent raw and resolved by each client.

### 5.4 State and Update

State: speaker (character or none), a fallback "force-say entity" (an item that speaks),
selected option (−1 = none), dialog opened, interrupted, start delay, invoking character,
"opened from a parent conversation" flag, last active time, the speaker's remembered idle
and go-to objectives, and the follow objective given to the speaker.

**Update(dt)**:

1. start delay −= dt; if still > 0, return.
2. If interrupted: update the `Interrupt` group; return.
3. If no option is selected:
   1. If (dialog opened, or `OnlyInterruptInDialogue` is false) and the interrupt test with
      targets (§5.5) says interrupt: release the speaker (§5.4.1), set interrupted, return.
   2. If the dialog is opened: remember the time as last active. Single player: if a
      conversation message box is open, disable character controls for this frame; if not
      (the box was closed some other way), **reset** this action (it will open again).
      Return.
   3. With a `SpeakerTag`:
      1. If a follow objective was given earlier, force it to the highest priority.
      2. If the current speaker exists, is not removed, offers a "talk" interaction and its
         active conversation belongs to another event, and that conversation **blocks**
         (below), return.
      3. New speaker = the first character among the targets of `SpeakerTag`. If the old
         speaker differs and its active conversation is this action, clear its talk
         interaction (§5.4.1). Speaker = new speaker.
      4. No speaker (or removed): the first target that can speak (item or character) becomes
         the force-say entity; if there is one, start the conversation (§5.4.2) without a
         speaker. Return.
      5. If the speaker offers "talk" for a conversation of another event: if it blocks,
         return; otherwise set up the talk interaction. Else, if `WaitForInteraction` is false
         or this conversation was opened from a parent conversation, start the conversation
         now with this speaker. Else set up the talk interaction.
      6. Setting up the talk interaction (only if the speaker's active conversation is not
         already this action): the speaker's interaction type becomes Talk, its active
         conversation this action, and its custom interaction "start this conversation with
         the interacting character" with the hint text `CampaignInteraction.Talk` (single
         player: with `[key]` = the Use key binding). The server sends the speaker's
         campaign-interaction entity event. Return.
   4. Without a speaker tag: start the conversation (§5.4.2) with no speaker and no target
      character.
4. If an option is selected: if the interrupt test without targets says interrupt, release
   the speaker and set interrupted; else update the selected option's group (if there are
   options).

**Blocking**: the speaker's active conversation has its dialog opened → blocks; otherwise, if
this action's `Priority` ≤ the active conversation's priority (0 if none) **and** this action
waits for interaction → blocks. (So a higher priority conversation takes over a speaker whose
lower priority dialog has not opened yet.)

#### 5.4.1 Releasing the speaker

Clear the force-say entity. If there is a speaker: clear its talk interaction (interaction
type none, active conversation none, custom interaction none; server: campaign-interaction
entity event, unless the speaker is removed); if it has a human AI and is alive and not
removed: clear its forced order, give back the remembered idle objective and the remembered
go-to objective (unless that one was abandoned), and re-sort its objectives.

#### 5.4.2 Starting the conversation (with a speaker or none, and optionally the character who interacted)

1. With `TargetTag`: valid targets = targets of `TargetTag` that are valid (§5.5). None, or
   blocked by another conversation (below), → return (try again next frame). If an
   interacting character is given and it is not among the valid targets → return.
2. Without `TargetTag`: server: if no connected client can receive (in game, has a character,
   not ignoring this action) → return. Blocked by another conversation (for the interacting
   character, or for everyone when there is none) → return.
   - Blocked (single player): the last conversation shown belongs to an unfinished event
     other than this one and was active less than **5 s** ago. Server: the same test per
     client, against that client's last conversation; with no specific targets, any client
     being blocked blocks.
3. If the speaker has a human AI: remember its idle and go-to objectives. If there are valid
   targets or an interacting character: the closest of them to the speaker (starting from the
   interacting character with infinite distance, so any target closer wins; ties keep the
   earlier) — if it is a character, give the speaker a forced `follow` order with that
   character as order giver and force it to the highest priority; then make the speaker face
   it.
4. The interacting character (if any) becomes the invoker; with `InvokerTag`, clear that tag
   and tag the invoker.
5. Force-say (if `ForceSay`; in single player not when `ForceSayOnlyShowToOthers` unless
   debug drawing): the speaker, or the force-say entity, says `ForceSayText` or `Text`
   (lookup, fallback literal) with the radio flag, the quote/bracket options, the impediment
   flag and a **0.7 s delay**; with `ForceSayOnlyShowToOthers` the line is hidden from the
   first client whose character is the invoker or among the targets.
6. Show the dialog (§5.6 single player, §5.7 server).
7. Every `ConversationAction` among the **direct** sub-actions of the options inherits the
   speaker (if there is one), the force-say entity, the invoker, and is marked "opened from a
   parent conversation" (so it opens without waiting for another interaction).
8. Dialog opened = true. With a speaker: clear its interaction type and custom interaction
   (server: campaign-interaction entity event).

### 5.5 Interruption test

Inputs: "with targets" (before an option is chosen) or "without targets" (after).

- With targets: if `TargetTag` is set, valid targets = its targets that are characters, not
  removed, not dead, not incapacitated and player-controlled (the controlled character or a
  remote player); none → **interrupt**. Else if there is an invoker: if it is not valid →
  interrupt; otherwise it is the only target.
  - Server, while the dialog is not open: characters of clients that ignore this action are
    not valid. Single player, while the dialog is not open: the controlled character is not
    valid while an input-blocking menu is open (any such menu except the campaign map tab).
- With a speaker: if there are targets, `IgnoreInterruptDistance` is false and **every**
  target is farther than **300 px** from the speaker → interrupt. If the speaker's human AI
  does not currently allow campaign interaction (`ai-human.md`) → interrupt. Interrupt if the
  speaker is removed or dead, or the dialog is open and the speaker is incapacitated.
- No speaker and the target checks passed → no interrupt.

**Finished?**:

1. Interrupted: if the dialog is open, close it (single player: close this box and every
   conversation box; server: send the interrupt form of the conversation message (§5.7) to
   every in-game client with a character, and also for that client's last active
   conversation when it is another action of the same event), release the speaker, dialog
   opened = false. Then: no `Interrupt` group → finished, with label `InterruptedGotoLabel`
   when `EndEventIfInterrupted`; else finished when the `Interrupt` group is finished (its
   labels pass up).
2. `ContinueAutomatically` and no options → finished when the dialog has been opened.
3. An option is selected: finished when there are no options or the selected option's group
   is finished (labels pass up); on finishing, release the speaker.
4. Otherwise not finished.

**Reset(end conversations)**: reset every option group, release the speaker, selected
option −1, not interrupted, dialog not opened, speaker none; when ending conversations: invoker
none and (single player) close this action's dialog box. The start delay and the "opened from a
parent conversation" flag are **not** reset.

**Set go-to target**: selected option −1; the first option whose group accepts the label
becomes the selected option, with interrupted = false and dialog opened = true (the jump
lands inside an option without showing anything again).

**Retrigger after(delay)** (server, §5.7): start delay = delay, dialog not opened, no option,
no invoker.

### 5.6 The dialog (single player and clients)

Creating a dialog (text, speaker, option texts, ending options, sprite id, dialog type,
continue flag, close-button flag; single player passes the action itself, a client the
network id):

1. If an input-blocking menu (other than the campaign map tab) is open: a client sends
   "ignore" for the id (§5.7); nothing is shown.
2. Remember the fade-to-black flag (the screen is darkened while any conversation box is open
   and the flag is set; `world-rendering.md` fade).
3. Event sprite = the event sprite with that identifier (`events.md` §2.6), if any.
4. **Append** case: if the previous conversation box is still open: if there is an event sprite
   and that box has no background icon, close it and continue with step 5. Otherwise (client:
   if the box already shows this id, stop; else retag it with this id) disable all its
   buttons (§ below), grey the last text block (dark grey × 0.8), append the new text and
   option buttons to the box's list, set up the buttons, scroll smoothly to the end over
   0.5 s, set the background icon, mark the box as the last active one, done.
5. **New box**: an in-game message box without header or buttons; relative size (0.3, 0.2)
   and minimum 512×256 px for `Regular`, (0.3, 0.15) and 512×128 otherwise; background icon =
   event sprite; it never closes by itself; it closes at once if it appears while the current
   screen is not the game screen. Inner frame style `DialogBox`; padding 16 px (scaled); a
   list box filling the inner frame minus the padding; a shadow frame (style `OuterGlow`,
   black at 0.7 alpha) 2 × padding larger, drawn behind. Minimum inner height = max(list
   minimum + 2 × padding, 100 × vertical UI scale).
6. Conversation part (one per text): a horizontal row. If the speaker has character info and
   no event sprite is used: a chat head (the character's portrait) square of 15 % of the row
   width. Then a vertical column (spacing 5 px scaled): the wrapped rich text block, then one
   button per option (90 % width, style `ListBoxElement`, text left-aligned, wrapped, green
   text and green hover text; label = lookup of the option text, fallback literal). Each button's
   minimum height = 1.2 × its text height. When appended to an existing box, the new text fades
   in over 0.5 s (after 0.5 s if the list scrolls) and buttons over 1 s.
7. Buttons:
   - No options and close button allowed: a "continue" arrow button (style
     `GUIButtonVerticalArrow`, flipped vertically) at the bottom-right of the inner frame,
     offset (48, 16) px scaled, size 24 px scaled (minimum 24), bouncing, fading in over 0.5 s
     and sliding in from 16 px above over 0.33 s after 0.5 s. Clicking it selects option 0
     (single player) or sends response 0 (client); then closes the box, or with
     `ContinueConversation` fades the button out over 0.33 s. Keyboard: the Use binding if it
     is not a mouse button, else the Select binding if it is not a mouse button, presses the
     button (with a green flash) once 0.5 s have passed; tooltip `Close` plus the key in
     brackets.
   - Option buttons: clicking option i: single player — if the option has `ForceSay` (and not
     `ForceSayOnlyShowToOthers` unless debug drawing) the controlled character says it (no
     delay); selected option = i; client — send response i. Then all buttons of the box are
     disabled: the chosen one shows selected, the others get dark-grey text. Ending options
     also close the box.
8. While a conversation box is open (single player), the action's Update disables the
   controlled character's controls each frame (§5.4 step 3.2).

Box behaviour (slide-in from below, slide-out, anchoring above the inventory) is the in-game
message box of `gui-layout.md`; no sound is played by the box itself.

A client receiving "selected option" for the box's id (another player chose): disables the
buttons with that option shown selected and, if it is an ending option, closes the box after
**2 s**.

### 5.7 Multiplayer

Server-side state per action: the set of target clients (who were shown the dialog) and
ignored clients (client → time until which it is ignored). Per client: its last active
conversation action.

- **Showing**: with `TargetTag`: for every target that is a remote player's character, that
  client becomes a target client, its last active action = this, last active time = now, and
  it gets the conversation message. Without: every client that can receive (in game, has a
  character, not ignored), restricted to the interacting character's client when there is
  one, gets the same.
- **Conversation message** (`EVENTACTION`, type `CONVERSATION` = 0, reliable): u16 action id;
  string event sprite; byte dialog type; bool continue conversation; u16 speaker entity id
  (null id when none); then either the **open form**: string display text (resolved on the
  server, §5.3), bool fade to black, bool disable close button, byte option count, that many
  strings (raw option texts), byte ending count, that many bytes (ending option indices; −1 is
  written as 255) — or the **interrupt form**: empty string, false, false, 0, 0.
  - Client: empty text and no options → close any conversation box with that id; otherwise
    create the dialog (§5.6) with the id. In both cases clear the speaker's local interaction
    (type none, no custom interaction). Messages that arrive while the round is still loading
    are held until it runs (`events.md` §14.3).
- **Selected option to others** (`CONVERSATION_SELECTED_OPTION` = 1): u16 id, byte (selected
  option + 1), bool "is an ending option".
- **Client response** (`ClientPacketHeader.EVENTMANAGER_RESPONSE`): u16 action id, byte option
  (255 = ignore).
- **Server handling of a response** (searches every active scripted event's action tree for a
  conversation with that id; the first match handles it):
  1. Sender not among the target clients → ignore the sender for **3 s** (which resets the
     action, §5.5) and stop looking at this action (continue with the next match).
  2. Dialog not open on the server (another player already moved the event on) → send the
     interrupt form to the sender.
  3. An option was already selected → send the interrupt form to the sender.
  4. Ignore response: ignore the sender for 3 s; if no target clients remain, retrigger the
     action after 4 s.
  5. Options exist and the index is out of range → ignored (logged).
  6. Otherwise: selected option = index. If there are options: when the chosen option has
     `ForceSay` and the sender has a character, that character says the option (text as in
     §5.2; hidden from the sender when `ForceSayOnlyShowToOthers`); send "selected option" to
     every other target client.
  Then stop.
- Ignored clients expire on their time (wall clock).

### 5.8 Other users of conversation state

- "Is a conversation open for character C": single player — C is the controlled character and
  a conversation box is open; server — C's client has a last active conversation that is
  waiting for a response (dialog opened, no option, not interrupted, its event not finished).
  Used by the AI and HUD to avoid interrupting a talking player (other specs).
- `CancelEventAction` resets conversations of the cancelled event (§10.28).

### 5.9 Load-time warning

For each conversation with options that is the **last** conversation at its depth in its
branch (no later `ConversationAction` at the same depth before the depth decreases): every
option that is not an ending option and contains no `ConversationAction` (at any depth below
it) and no `GoTo` with `EndConversation` false gets a warning "option doesn't end the
conversation, but could not find any follow-ups". Behaviour is unchanged.

### 5.10 Sounds

None of its own. Force-said lines are chat messages (`chat.md`); the message box plays no
sound.

### 5.11 Vanilla usage (data)

The most common action (`ConversationAction` in every scripted event file; 56 in
`MissionEvents.xml` alone). Attributes seen include `speakertag`, `targettag`, `text`,
`eventsprite`, `dialogtype`, `continueconversation`, `waitforinteraction`, `invokertag`,
`fadetoblack`, `endeventifinterrupted`, `ignoreinterruptdistance`, `priority`,
`continueautomatically`, `forcesay`; options with `text`, `endconversation`, `forcesay`.

---

## 6. `SpawnAction`

Source: `A/SpawnAction.cs` (spawn point search shared with outpost NPCs,
`outpost-generation.md` §18.7–§18.8 describes the outpost/Human special case of §6.4).

Spawns an NPC (from an NPC set), a creature (by species) or items, optionally into an
inventory, and tags what was spawned.

### 6.1 Attributes

| Attribute | Type | Default | Meaning |
|---|---|---|---|
| `SpeciesName` | identifier | "" | Creature species. |
| `NPCSetIdentifier` | identifier | "" | NPC set (`outpost-generation.md` §2.4). |
| `NPCIdentifier` | identifier | "" | NPC inside the set; may contain `[faction]`. |
| `LootingIsStealing` | bool | true | NPC items count as stolen when taken. |
| `DisableCreatureSaving` | bool | false | The spawned character is not saved with the campaign creatures. |
| `ItemIdentifier` | identifier | "" | Item to spawn. |
| `ItemTag` | identifier | "" | Item tag: a random item prefab having it (unsynced, prefab list in numeric-id order, `random.md` §3.4). |
| `TargetTag` | identifier | "" | Tag given to every spawned entity. |
| `TargetInventory` | identifier | "" | Tag of a character or item to spawn the items into. |
| `SpawnLocation` | enum `Any`, `MainSub`, `Outpost`, `OutsideOutpost`, `MainPath`, `Cave`, `AbyssCave`, `Ruin`, `Wreck`, `BeaconStation`, `NearMainSub` | Any | Where to look for a spawn point. |
| `SpawnPointType` | `SpawnType` flags (`Path`=0, `Human`=1, `Enemy`=2, `Cargo`=4, `Corpse`=8, `Submarine`=16, `ExitPoint`=32, `Disabled`=64) | Human | Spawn point type; **ignored unless the attribute is present** (absent = any type). |
| `SpawnPointTag` | identifier | "" | Tag of a spawn point / item / event target to spawn at. |
| `TeamID` | team | FriendlyNPC | Team of a spawned NPC. Legacy attributes `teamtag`, then `team`, override it when present. |
| `IgnoreOwnSubmarine` | bool | true | A spawned creature does not attack the sub it spawned in (and connected subs). |
| `IgnoreOutpost` | bool | false | … nor outposts (and connected subs). |
| `IgnoreSubmarineTeam` | team | None | … nor subs of this team; only when the attribute is present. |
| `MinDistanceFromOutpost` | float | 0 | Prefer spawn points farther than this from the start outpost. |
| `RequireSpawnPointTag` | bool | false | Spawn only at a point with `SpawnPointTag`. |
| `AllowDuplicates` | bool | true | If false and a character of the same NPC (set + id) or species already exists, spawn nothing. |
| `Amount` | int | 1 | Number of entities. |
| `SpawnIfInventoryFull` | bool | true | Items into a full inventory are dropped at its position instead. |
| `Offset` | float | 100 | Maximum random offset of the position. |
| `PosOffset` | vector | 0,0 | Fixed offset added to the position. |
| `AllowedSlots` | `InvSlotType` | None | Slots allowed when spawning into an inventory. |
| `TargetModuleTags` | comma list | "" | Preferred outpost module tags. |
| `IgnoreByAI` | bool | false | Spawned items get the tag `ignorebyai`. |
| `AllowInPlayerView` | bool | true | If false, prefer positions no living player can see. |
| `ContinueIfFailedToSpawn` | bool | false | §6.3. |
| `ForceFriendlyWithGroup` | identifier | "" | Spawned creature is friendly to this AI group. |
| `MultiplayerOnly` | bool | false | Do nothing in single player. |
| `MinPlayerCount` | int | 0 | Do nothing unless at least this many playing clients (single player counts as 1, so > 1 never spawns there). |

A `submarinetype` attribute is reported as an error ("did you mean SpawnLocation?"), ignored.

### 6.2 Update

1. If the player-count requirements are not met (`MultiplayerOnly` in a single-player mode;
   `MinPlayerCount` > 1 and not a server, or fewer playing clients — spectators and AFK
   excluded), do nothing.
2. If already spawned, do nothing.
3. **NPC** (both `NPCSetIdentifier` and `NPCIdentifier` set): human prefab = with a loaded
   level and start location, the NPC with `[faction]` replaced by the location's faction
   identifier (or removed when the location has no faction), else with `coalition`; then the
   same for the secondary faction; else the NPC id as written (error logged when missing).
   With a prefab: if `AllowDuplicates` is false and a character with the same NPC set and NPC
   id exists → mark spawned, stop. Spawn position (§6.4); if found, queue `Amount` humans at
   the offset position (§6.5), each with a new character info from the prefab (unsynced,
   `outpost-generation.md` §18.3). When each spawns: creature saving flag; human prefab
   remembered; original team set to `TeamID` and the team changed at once; despawning
   disabled; items given from the prefab (`outpost-generation.md` §18.4) with the spawn
   waypoint; with `LootingIsStealing` every item it carries (recursively) is marked as spawned
   in a non-player outpost and not allowed to be stolen; the prefab's character set-up
   (behaviour, spawn-point stay position); tagged with `TargetTag`; remembered as the spawned
   entity; registered as an outpost NPC of the loaded start outpost (if any); server: talents
   loaded and a talents entity event.
4. **Creature** (`SpeciesName`): if `AllowDuplicates` is false and a character of that species
   exists → mark spawned, stop. Spawn position; queue `Amount` creatures. When each spawns:
   creature-saving flag, `ForceFriendlyWithGroup`, tag, remembered; with an enemy AI: make
   outposts (with `IgnoreOutpost`), subs of `IgnoreSubmarineTeam` (when the attribute was
   given; without their connected subs), and the sub it spawned in (with
   `IgnoreOwnSubmarine`, including connected subs) unattackable (`ai-enemy.md`), keeping
   earlier entries.
5. **Item** (`ItemIdentifier` or `ItemTag`): the prefab by identifier (error when missing; the
   queue then gets a null prefab and spawns nothing) or a random prefab with the tag. With
   `TargetInventory`: if the tag has targets, the first one that is an item or a character →
   its own inventory (item) or inventory (character). (When the tag has targets but none is an
   item or character, the original's lookup throws and the update is aborted; Abyssal treats
   it as "no inventory".) No inventory → error, and the items spawn at a position instead. Into an inventory: queue `Amount` items into it (respecting `SpawnIfInventoryFull`
   and `AllowedSlots`). At a position: spawn position, queue `Amount` items at offset
   positions. When each spawns: tag, `ignorebyai` if requested, remembered as spawned entity
   (also when it is null).
6. Mark spawned (also when no position was found).

All spawns go through the entity spawner's queue (`game-loop.md` §3.7): they appear at the
end of the map-entity stage, and the callbacks above run then.

### 6.3 Finished?

- Requirements not met (step 1) → finished.
- Spawned entity known, or `ContinueIfFailedToSpawn` → finished when marked spawned.
- Otherwise **not finished**: the event waits until a spawn callback has set the spawned
  entity. If nothing ever spawns (no spawn point, duplicate check, missing prefab), the event
  stays on this action for the rest of the round (derived; vanilla relies on spawn points
  existing). Reset clears both the spawned flag and the spawned entity.

### 6.4 Spawn position

1. With `SpawnPointTag`: candidates = all items that are in a submarine of the right kind for
   `SpawnLocation` (table below), filtered to "not in player view" when `AllowInPlayerView` is
   false (only if some candidate is not in view); pick a random one (unsynced) **having the
   tag** as an item tag. Found → spawn at that item. Else candidates = the event targets of
   that tag that are not waypoints and are in a submarine of the right kind, same view
   filter, random pick → spawn there.
2. Otherwise (or nothing found) the general waypoint search with: location `SpawnLocation`,
   spawn type (only if the attribute was given), module tags `TargetModuleTags`, spawn point
   tags `[SpawnPointTag]` (if set), required tag flag, view flag, minimum outpost distance:
   1. Waypoints of a submarine of the right kind. `MainSub`/`Outpost` require a waypoint
      inside a hull unless it carries a requested tag; `OutsideOutpost` requires one outside
      hulls. Drop waypoints that sit in a hull of another submarine, and waypoints outside
      hulls that are inside level walls.
   2. Drop door waypoints, ladder waypoints and non-traversable ones.
   3. With a spawn type: keep those whose type is in the flags (a type-0 `Path` point only
      when the requested flags are exactly 0), if any remain.
   4. Module tags: keep points whose hull's outpost module tags or own tags include one, if
      any (else a warning unless every tag is `none`).
   5. Spawn point tags given: keep tagged points (no door, traversable) if there are any or
      the tag is required; else prefer untagged points if any. No tags given: prefer untagged
      points if any.
   6. Empty → nothing (an informational message when a required tag is missing, else an
      error).
   7. Prefer non-`Path` points unless the requested type is `Path`; drop airlock-module points
      if that leaves some. Empty → error and a random pick among step 6's points.
   8. Location filter: `MainPath`/`NearMainSub`: not inside any submarine, above the abyss
      start, not in a cave or ruin; `Cave`: above the abyss, in a cave; `AbyssCave`: below the
      abyss start, in a cave. Empty → warning, undo this step.
   9. Prefer non-`Path` points again; without requested tags prefer untagged points.
   10. View filter (if requested; only when some point is out of view).
   11. Minimum outpost distance: prefer points farther than it from the start outpost.
   12. `NearMainSub` with a main sub: the point closest to the main sub (first on ties). Else
       a random pick (unsynced).

   Submarine kinds: `Any` any (including none); `MainSub` the main submarine; `NearMainSub`,
   `MainPath`, `Cave`, `AbyssCave` no submarine; `Outpost` and `OutsideOutpost` an outpost;
   `Wreck` a wreck; `Ruin` a ruin; `BeaconStation` a beacon station.

   "In player view": some living player character can see the entity (`ai-core.md` sight).

### 6.5 Position offset

Per spawned entity: r = `Range(0, Offset)` (unsynced); then: the hull at the base position;
position += a random direction of length r (`Vector(r)`, unsynced) + `PosOffset`; if the base
position was in a hull, clamp the result inside that hull with a 50 px margin on every side.
Draw order per entity: r, then the direction.

### 6.6 Vanilla usage

Frequent in outpost and story events (`npcsetidentifier`/`npcidentifier`,
`speciesname`, `itemidentifier`, `targettag`, `spawnlocation`, `spawnpointtag`,
`spawnpointtype`, `teamid`, `amount`, `targetinventory`, `allowduplicates`,
`requirespawnpointtag`, `targetmoduletags`, `ignorebyai`). 3 in `MissionEvents.xml`.

---

## 7. `TriggerAction`

Source: `A/TriggerAction.cs`. Waits until a player triggers it: two tagged entities come
within (or leave) a radius of each other, an entity enters an outpost module of a type, or
a player interacts with a tagged NPC or item.

### 7.1 Attributes

| Attribute | Type | Default | Meaning |
|---|---|---|---|
| `Target1Tag` | identifier | "" | First entities. |
| `Target2Tag` | identifier | "" | Second entities. |
| `TargetModuleType` | identifier | "" | If set: the first entity must be in (or within `Radius` of) a hull with this outpost module tag; the second tag is not used. |
| `ApplyToTarget1` | identifier | "" | Tag given to the first entity on trigger. |
| `ApplyToTarget2` | identifier | "" | Tag given to the second entity (the hull, in module mode). |
| `Type` | enum `Inside`, `Outside` | Inside | Trigger inside or outside the radius / module. |
| `Radius` | float | 0 | Trigger distance. |
| `DisableInCombat` | bool | true | Characters in combat cannot trigger. |
| `DisableIfTargetIncapacitated` | bool | true | Dead or incapacitated characters cannot trigger. |
| `WaitForInteraction` | bool | false | Trigger only when a player interacts with the NPC/item. |
| `AllowMultipleTargets` | bool | false | Interaction mode: offer the interaction on every matching NPC, not just the first. |
| `CheckAllTargets` | bool | false | All pairs must satisfy the condition (else the first satisfying pair triggers). |
| `SelectOnTrigger` | bool | false | On trigger, the player selects the other entity. |

An `IgnoreIncapacitatedCharacters` attribute (a `TagAction` property) gets a warning
suggesting `DisableIfTargetIncapacitated`.

### 7.2 Update (until triggered)

1. Targets 1 = targets of `Target1Tag`; none → return. Clear the pending pair list.
2. For each first entity e1:
   - In combat (with `DisableInCombat`) or a dead/incapacitated character (with
     `DisableIfTargetIncapacitated`): with `CheckAllTargets` → return (no trigger this frame);
     else skip it.
   - **Module mode** (`TargetModuleType` set): module test (below). Without `CheckAllTargets`:
     passes → trigger (e1, hull), return. With it: passes → add the pair; fails → return.
     Next e1.
   - Otherwise for each e2 among the targets of `Target2Tag`, skipping e2 = e1, with the same
     combat/incapacity rules for e2:
     - **Interaction mode** (`WaitForInteraction`): the pair must contain a player character
       (the player) and an NPC character or an item (the first non-player character found
       among e1, e2 is the NPC; the first non-character is the item).
       - NPC: remember it (for clean-up). If the NPC currently offers a Talk interaction
         (a conversation is pending), skip it until that is done. Otherwise, if its
         interaction type is not already Examine: set it to Examine, require consciousness for
         the custom interaction according to `DisableIfTargetIncapacitated`, and set the custom
         interaction: when a character interacts with it, trigger with the NPC and the
         interactor in the configured order (if e1 is the NPC and the interactor is among the
         targets of `Target2Tag` → (NPC, interactor); else if the interactor is among the
         targets of `Target1Tag` and e2 is the NPC → (interactor, NPC)). Hint text: single
         player `CampaignInteraction.Examine` with `[key]` = Use binding; server
         `CampaignInteraction.Talk` plus the campaign-interaction entity event. Without
         `AllowMultipleTargets` → return after the first NPC.
       - Item: remember it; give it the Examine campaign interaction (server: for the clients
         whose characters are among targets 2). If the player has it selected (primary or
         secondary), holds it in the inventory, or focuses it and pressed Use this frame →
         trigger (e1, e2), return.
     - **Distance mode**: distance = |e1 − e2| (kept for debugging). "Within" = e1 is a map
       entity whose world rectangle contains e2's position, or e2 is a map entity whose
       rectangle contains e1's position, or the squared distance < `Radius`². If within matches
       `Type` (inside ↔ within): without `CheckAllTargets` trigger (e1, e2) and return; with it
       add the pair. Otherwise with `CheckAllTargets` → return.
3. Trigger every pending pair (only reached with `CheckAllTargets` when nothing returned).

**Module test** for an entity: with `Radius` ≤ 0: a character or item whose current hull has
the module tag → passes for Inside (that hull); otherwise passes for Outside. With a radius:
the first hull (hull list order) with the module tag whose world rectangle inflated by
`Radius` contains the entity's position → passes for Inside; none → passes for Outside (with no
hull).

**In combat** (character only): any living, enabled, conscious, not removed character that
either is a bot whose current objective is combat against this character, or has an enemy AI
in the aggressive/attack state that targets this character or is in the same hull.

**Trigger(a, b)**: remove the interaction icons/handlers from every remembered NPC (type none,
no custom interaction, consciousness required again; server entity event) and item
(interaction none); tag a with `ApplyToTarget1` and b with `ApplyToTarget2`; with
`SelectOnTrigger` and a player among a, b: the player selects the other (character →
selected character; item → selected secondary item if it is a secondary item, else selected
item); finished.

Finished? = triggered. **Reset**: remove the interaction icons as above, not triggered.

Quirks (derived): the pending pair list is cleared every frame, but with `CheckAllTargets`
the loop returns early on the first failing pair, so pairs are only triggered when every
pair passed in the same frame. With an empty `Target2Tag` and no module type nothing ever
triggers. In module mode with `Type` = Outside and a radius, the pair is (e1, no hull):
`ApplyToTarget2` then tags nothing (the original passes a null entity; Abyssal: skip).

### 7.3 Vanilla usage

Very common (`target1tag`/`target2tag` with `player`/`triggerer_player`, `radius`,
`waitforinteraction`, `applytotarget1/2`, `targetmoduletype`, `disableincombat`,
`selectontrigger`).

---

## 8. `MissionAction`

Sources: `A/MissionAction.cs`, `V/Events/EventActions/MissionAction.cs`; mission unlock
helpers of `missions.md` (`Location.UnlockMissionByIdentifier`/`ByTag`).

Unlocks a mission in the current location or in a location found by criteria (campaign
only). One-shot (always finishes after its first Update, success or not).

### 8.1 Attributes

| Attribute | Type | Default |
|---|---|---|
| `MissionIdentifier` | identifier | "" |
| `MissionTag` | identifier | "" (one of the missions with this tag, weighted, §8.3) |
| `TargetLocation` | enum `Default`, `MissionStartLocation`, `MissionEndLocation` | Default |
| `RequiredFaction` | identifier | "" |
| `AllowedBiomes` | identifier list | empty |
| `locationtype` (read by hand) | identifier list | empty |
| `MinLocationDistance` | int | 0 |
| `MaxLocationDistance` | int | int max (2147483647) |
| `UnlockFurtherOnMap` | bool | true |
| `MarkLocationAsDiscovered` | bool | **= `CreateUnlockNotification`'s value** when the attribute is absent |
| `CreateLocationIfNotFound` | bool | false |
| `UnlockInitialMission` | bool | true |
| `CreateUnlockNotification` | bool | true |
| `DisallowBiomeGates` | bool | false |
| `MinLevelDifficulty` | float | 0 |
| `MaxLevelDifficulty` | float | float max |
| `MinMapPosition` | float | 0 |
| `MaxMapPosition` | float | 1 |
| `UnlockInLevelLeadingToLocation` | bool | false |
| `ExpireAfter` | int | −1 |

Load errors (logged): neither id nor tag; both (the tag is ignored); max distance < min.

### 8.2 Generator

With a parent event: an `MTRandom` seeded with event seed + `SH(event prefab identifier)` +
**the number of top-level actions the event had already built when this action was built**
(wrapping 32-bit addition). For a top-level `MissionAction` that is its own index; for a
nested one it is the index of the top-level action containing it (the containing action is
added to the list only after it is fully built). Event seed = the event manager's round seed
when the event instance was created (`events.md` §4.2). Without a parent event (mission
context): an unseeded `MTRandom` (`random.md` §2.1). The generator lives as long as the action
(it continues across resets).

### 8.3 Update

1. Multiplayer client → finished (never happens for events).
2. Not a campaign → finished.
3. Unlock location = find-or-create (§8.4). If none, `CreateLocationIfNotFound` and the max
   distance is limited: retry with no maximum distance (restored afterwards).
4. With a location:
   - `UnlockInLevelLeadingToLocation`: matching prefabs = missions with the id (or the tag).
     Try the location's connections in a random order (each connection gets a key
     `generator.Next()` — one full-range draw per connection, in connection order — then
     sorted ascending, stable): skip connections where no matching prefab is allowed from the
     other location to this one (`missions.md` allowed check); otherwise unlock the mission in
     the other location on that connection (§8.5). The first success wins; its origin =
     the other location. None → warning.
   - Else unlock in the location (§8.5).
   - After a successful unlock: with a parent mission, the new mission's origin = the parent
     mission's origin; if `ExpireAfter` > 0 and the mission prefab has no world-step time
     limit, the mission expires after `ExpireAfter` world steps (`missions.md`); callbacks of
     other systems (DLC) run.
5. No location → warning.
6. Finished.

### 8.4 Finding the location

`FindUnlockLocation(min distance, further on map, location types, must allow type changes,
require faction = true)`:

- Start = current location (`Default`), or the parent mission's first/second location
  (falling back to the current one) for the mission targets.
- **No location types and min distance ≤ 1 → the start location itself, without any
  checks.**
- Otherwise a breadth-first walk: ring 0 = {start}; for each location of the ring (in the
  ring's order: rings are built as sets in insertion order of discovery through
  `Connections` order) — if valid (below) → return it; else add its unchecked neighbours to
  the next ring (quirk: a neighbour later in the same ring is still unchecked, so it comes up
  again in the next ring and can become valid by the larger distance). Distance increases per ring; stop when the next ring is empty or distance >
  max distance.
- **Valid**: not a biome gate when disallowed; type changes allowed when required; faction
  (if required and set) is the location's primary or secondary faction; level difficulty in
  [min, max]; relative map position (x / map width) in [min, max]; biome allowed (if a list
  is given); location type in the list, or the list contains `anyoutpost` and the location has
  an outpost; distance ≥ min distance; with "further on map", x ≥ the start location's x;
  any extra predicate (DLC) passes.

Find-or-create:
1. Find with (min distance, `UnlockFurtherOnMap`, the location types, no type-change
   requirement). None and `UnlockFurtherOnMap` → find again without "further on map".
2. None and `CreateLocationIfNotFound`: d = min(max(min distance, 3), max distance). Find an
   **empty** location (type `none`) with type changes allowed, no faction requirement, further
   on the map, at distance ≥ d; else not further; else any outpost (`anyoutpost`) not further;
   else, if max difficulty or max map position is limited, an empty location ignoring those two
   limits. Found → change its type to the **first** listed location type (with initial missions
   per `UnlockInitialMission`, network event; `campaign-map.md` §9.4) and, with
   `RequiredFaction`, set its faction. (An empty type list would fail here; vanilla always
   lists one with this flag.)

### 8.5 Unlocking

By identifier: the location's unlock-by-identifier (optionally on a forced connection). By
tag: unlock-by-tag with this action's generator (weighted by commonness, `missions.md`).
Multiplayer campaign: the map-and-missions update counter is incremented (whether or not
anything unlocked). On success: origin = the campaign's current location; with
`MarkLocationAsDiscovered` the location is discovered (no talent checks); single player with
`CreateUnlockNotification`: an in-game message box (text `missionunlocked` with
`[missionname]` = the mission name with its content package, icon = mission icon in its icon
colour, relative size (0.3, 0.15), minimum 512×128). Server: remember the unlock for this
round and send `MISSION` to every client.

`MISSION` message (type 3, reliable): identifier mission prefab; i32 index of the mission's
first location in the map's location list (−1 if none); i32 index of the second; i32 the
mission's index among the first location's available missions; bool create notification;
string mission name (server language); bool first location discovered. Clients joining
mid-round receive one `MISSION` per mission unlocked this round (the list is cleared at the
server's round start). Client: unless in the lobby: with a known prefab — notification box as
in single player (name from the message); discover the location (and the second one) if
flagged; unlock the mission in the location (on the connection between the two locations if
they differ); compare the resulting index with the server's (error log on mismatch).

### 8.6 Vanilla usage

55 in `MissionEvents.xml` plus outpost/story events: `missionidentifier`, `missiontag`,
`locationtype`, `minlocationdistance`, `maxlocationdistance`, `unlockfurtheronmap`,
`createlocationifnotfound`, `requiredfaction`, `createunlocknotification`.

---

## 9. Checks, campaign data and tags

Binary-option actions (§2.4) unless stated otherwise; "evaluated once" = decided on the first
Update. Paths in §9–§10 are relative to `Barotrauma/`; `.../EventActions/` =
`BarotraumaShared/SharedSource/Events/EventActions/`.

### 9.1 CheckAfflictionAction
File: `.../EventActions/CheckAfflictionAction.cs`

**Purpose:** succeeds if any tagged character has an affliction of a given identifier with enough strength.

**Attributes**
| name | type | default | meaning |
|---|---|---|---|
| `Identifier` | Identifier | "" | affliction prefab identifier |
| `TargetTag` | Identifier | "" | event tag of the character(s) |
| `SourceCharacter` | Identifier | "" | event tag. If set, the affliction's source character must be among this tag's targets (only in the per-affliction path, see below) |
| `TargetLimb` | LimbType | None | `None, LeftHand, RightHand, LeftArm, RightArm, LeftForearm, RightForearm, LeftLeg, RightLeg, LeftFoot, RightFoot, Head, Torso, Tail, Legs, RightThigh, LeftThigh, Waist, Jaw` |
| `AllowLimbAfflictions` | bool | true | only used in the whole-body sum path |
| `MinStrength` | float | 0 | strength threshold |

**Strength rule (`MinStrength`)**
- If `MinStrength <= 0`, the test is strict: strength > `MinStrength`.
- Otherwise the test is inclusive: strength >= `MinStrength`.

**Behaviour** (evaluated once)
1. If `Identifier` or `TargetTag` is empty → false.
2. Targets = the Character entities in `GetTargets(TargetTag)`. Characters without a health component are skipped. For each character, in order:
   - **(a) Whole-body path, only when `TargetLimb` is None.**
     - Sum the strengths of all afflictions with that identifier whose strength is at or above the prefab's `ActivationThreshold`.
     - If `AllowLimbAfflictions` is false, afflictions stored on a limb health are excluded from the sum.
     - If the sum passes the strength rule → true.
     - `SourceCharacter` is **ignored** in this path.
   - **(b) Per-affliction path, always runs if (a) did not succeed.** It goes over every affliction instance; the activation threshold is not checked here. An instance qualifies when all of these hold:
     - If its prefab is `LimbSpecific`: the limb it sits on must have type == `TargetLimb`. The limb is found as the first limb whose health index matches. If no limb is found → rejected. So with `TargetLimb=None`, limb-specific afflictions never qualify here.
     - Afflictions that are not limb-specific pass the limb test whatever `TargetLimb` is.
     - If `SourceCharacter` is set, the affliction's source must be in `GetTargets(SourceCharacter)`.
     - Its own strength (not summed) passes the strength rule.
     - If any qualifying instance has the wanted identifier → true.
3. Otherwise → false. There is no waiting; no targets → false.

**Quirks**
- With `TargetLimb=None` and `SourceCharacter` set, path (a) can succeed for an affliction caused by anyone. Vanilla has exactly this case: TraitorEvents `mysteryaffliction` with `sourcecharacter="murderer"`.
- `TargetLimb=Torso` still matches an affliction that is not limb-specific, wherever it is.
- A negative `MinStrength` makes path (a) always true: a sum of 0 is greater than a negative number.

**RNG:** none. **SP/MP:** identical.

**Vanilla:** 27 uses (MainStoryEvents, TraitorEvents, TutorialEvents).
- Attributes used: `identifier`, `targettag`, `minstrength` (0.01 to 85), `TargetLimb` (RightArm, Torso), `sourcecharacter` (once).
- Children: `Success`, `Failure`.


### 9.2 CheckConditionalAction
File: `.../EventActions/CheckConditionalAction.cs`. Conditional semantics come from `BarotraumaShared/SharedSource/StatusEffects/PropertyConditional.cs` (the same as StatusEffect conditionals; `conditionals.md`).

**Purpose:** evaluates property conditionals against tagged entities. Optionally tags the matching targets or their hulls.

**Attributes**
| name | type | default | meaning |
|---|---|---|---|
| `TargetTag` | Identifier | "" | targets |
| `LogicalOperator` | `And`/`Or` | Or | how multiple conditionals combine per target |
| `ApplyTagToLinkedHulls` | Identifier | "" | on success, tag the matching target's current hull **and** every hull linked to it |
| `ApplyTagToHull` | Identifier | "" | on success, tag the matching target's current hull |
| `ApplyTagToTarget` | Identifier | "" | on success, tag each matching target |
| `FailIfTargetNotFound` | bool | true | result when there are no targets |

**How conditionals are parsed**
- If the element has one or more `<Conditional>` children, every attribute of every child becomes a conditional.
  - Each child also reads its own modifiers: `TargetItemComponent`, `TargetContainer`, `TargetSelf`, `TargetGrandParent`, `TargetContainedItem`, `ItemComponentComparison`, `SkillRequirement`.
  - These modifier names (and `targetslot`) are never conditionals themselves.
- **Legacy form:** with no `<Conditional>` children, the action element's **own** attributes become conditionals.
  - Excluded: `TargetTag`, `LogicalOperator`, `ApplyTagToLinkedHulls`, `ApplyTagToHull`, and the modifier names above.
  - **Not excluded** (a bug to reproduce): `ApplyTagToTarget` and `FailIfTargetNotFound`. They become property conditionals that test a property of that name on the target. No such property exists, so an equality test yields false.
  - Harmless under the default `Or`. Under `And` it makes the check always fail.
  - Vanilla hits this in 4 places: TraitorEvents ×3 `FailIfTargetNotFound="false"`, PvPEvents ×1 `ApplyTagToTarget="emptycrate"`, all under `Or`.
- A conditional value has the form `"[op ]value"`. The operator is the text before the first space; see the operator list in §9.4. An empty value is an error and that conditional is skipped.
- If `TargetTag` is empty or there are no conditionals, an error is logged at load time.

**Behaviour** (evaluated once)
1. Targets = `GetTargets(TargetTag)` filtered to entities that support conditionals: Character, Item, Hull, Structure, Gap. Waypoints and Submarines drop out.
   - If `TargetTag` is empty, the original dereferences a null list and throws.
2. No targets → result = NOT `FailIfTargetNotFound`.
3. No conditionals → tag every target (as in step 5) → true.
4. Otherwise test **every** target; it does not stop at the first match. A target matches when its conditionals combine to true (And = all, Or = any). The match test for one conditional depends on the target:
   - **Item:** if the conditional names a `TargetItemComponent` and none of the item's components has exactly that class name, it fails. The name compare is **case-sensitive ordinal**. Otherwise the item's own conditional matcher decides; it handles `TargetContainer`/`TargetGrandParent`, components with Or/And `ItemComponentComparison`, and contained items.
   - **Any other target:** the conditional's direct match decides.
5. For each matching target:
   - add it to `ApplyTagToTarget`, if that is set;
   - if the target is an Item or Character with a current hull, add that hull to `ApplyTagToHull`;
   - add that hull plus all linked hulls to `ApplyTagToLinkedHulls`.
   - Hull or structure targets get no hull tagging.
6. Result = whether any target matched.

**RNG:** none. **SP/MP:** identical.

**Vanilla:** 82 uses in 7 files.
- Conditional attributes include `IsDead`, `IsOpen`, `voltage="gt 0.8"`, `ConditionPercentage="gt 50"`, `temperature`, `AutoTemp`, `IsIncapacitated`, `CurrentMode="Active"`, `IsCaptain`, `IsEngineer`, `Docked`, `WaterDetected`, `hastag`, `speciesgroup`, `scale`, `WorldPositionX`, `SkillRequirementMultiplier`, `Anim="CPR"`, `SelectedItemIdentifier`, among others.
- `targetitemcomponent` values: Reactor, Door, PowerTransfer, DockingPort, Sonar, Fabricator, Steering, WaterDetector, ItemContainer, PowerContainer.
- `<Conditional>` children are used 7 times; `logicaloperator="And"` 3 times.


### 9.3 CheckConnectionAction
File: `.../EventActions/CheckConnectionAction.cs`

**Purpose:** counts wires on a named connection of tagged items.

**Attributes**
| name | type | default |
|---|---|---|
| `ItemTag` | Identifier | "" |
| `ConnectionName` | Identifier | "" |
| `ConnectedItemTag` | Identifier | "" |
| `OtherConnectionName` | Identifier | "" |
| `MinAmount` | int | 1 |

**Behaviour** (evaluated once)
- Keep a running counter across all target items and their connections.
- For each Item in `GetTargets(ItemTag)` that has a connection panel with connections:
  - Look at each connection whose name equals `ConnectionName` (case-insensitive).
  - **If `ConnectedItemTag` and `OtherConnectionName` are both empty:** add that connection's wire count; succeed as soon as the counter ≥ `MinAmount`.
  - **Otherwise:** for each wire, take its other end, skipping wires with no other end.
    - **If `ConnectedItemTag` is set:** the other end's name must equal `OtherConnectionName`, and the other end's item must be in `GetTargets(ConnectedItemTag)`.
    - Count the wire; succeed when the counter ≥ `MinAmount`.
- End → false.

**Quirks**
- `OtherConnectionName` without `ConnectedItemTag`: any wire counts, and the name is not checked.
- `ConnectedItemTag` without `OtherConnectionName`: the name comparison is against an empty name, so the check never succeeds.
- An empty `ConnectionName` matches nothing.
- `MinAmount <= 0` still needs at least one matching connection to reach the comparison.

**RNG:** none.

**Vanilla:** 2 uses (TutorialEvents): `itemtag` junctionbox/lamp, `connectionname="power"`, `minamount="2"`.


### 9.4 CheckDataAction (campaign metadata)
Files:
- `.../EventActions/CheckDataAction.cs`
- metadata store: `BarotraumaShared/SharedSource/GameSession/Data/CampaignMetadata.cs`
- operators: `PropertyConditional.cs` (`ExtractComparisonOperatorFromConditionString`, `GetComparisonOperatorType`, `CompareFloat`)

**Purpose:** compares a campaign metadata value with a constant or with another metadata value.

**Attributes**
| name | type | default |
|---|---|---|
| `Identifier` | Identifier | "" |
| `Condition` | string | "" |
| `ForceString` | bool | false |
| `CheckAgainstMetadata` | bool | false |

- **Legacy alias:** if `Condition` is empty, the attribute `value` is used. If both are empty, an error is logged at load time.
- The class has a second constructor with no parent event. Missions use it for the `<CompleteCheckDataAction>` child of a mission prefab (`Missions/Mission.cs`). It is re-evaluated on every call (`GetSuccess`; "not determined" counts as false).
  - Vanilla `Missions.xml` uses it 4 times: `condition="false"`, `"true"`, `"eq 6"`, `"gte 2"`.

**Splitting the condition into operator and value**
- If the string contains a space, the part before the **first** space is looked up case-insensitively:
  - `e`, `eq`, `equals` → Equals
  - `ne`, `neq`, `notequals`, `!`, `!e`, `!eq`, `!equals` → NotEquals
  - `gt`, `greaterthan` → GreaterThan
  - `lt`, `lessthan` → LessThan
  - `gte`, `gteq`, `greaterthanequals` → GreaterThanEquals
  - `lte`, `lteq`, `lessthanequals` → LessThanEquals
- If it matches, the value is the rest after that space. If it does not match, or there is no space, the operator is **Equals** and the value is the whole string.
- So the "no operator" error branch in the action can never fire.

**Behaviour** (evaluated once; if the game mode is not a campaign → false)

*Normal mode* tries interpretations in order:
1. **Bool** (skipped if `ForceString`): if the value parses as a bool, read the metadata as a bool and compare.
   - Missing key → the value false (compared like a stored one).
   - Stored value of a different type → console error, then false is used.
   - Only Equals/NotEquals are allowed; any other operator → false.
   - The result is final.
2. **Float** (skipped if `ForceString`): if the value parses as a float, read the metadata as a float and compare with `CompareFloat`.
   - Missing key → 0.
   - Stored value of a different type → console error, then 0 is used. This includes a stored `System.Int32`.
   - The result is final.
3. **String:** read the metadata as a string.
   - Missing key → "".
   - Stored value of a different type, including the `Identifier` type → console error, then "".
   - The comparison is ordinal ignore-case.
   - Only Equals/NotEquals are allowed; any other operator → false.

`CompareFloat`:
- Equals and NotEquals use the "nearly equal" test from `Libraries/BarotraumaLibs/BarotraumaCore/Utils/MathUtils.cs`:
  - exactly equal → equal;
  - if either value is 0 → |a−b| < 1e-4;
  - if |a|+|b| < 1e-4 → equal;
  - otherwise |a−b|/(|a|+|b|) < 1e-4.
- The other operators are plain `<`, `<=`, `>`, `>=`.

Consequences:
- `"eq false"`, `"eq 0"` and `"lt 1"` are true when the key is missing.
- `"eq true"` against a key stored as float 1 is false, with an error.

*`CheckAgainstMetadata=true`:* the value part is a second metadata key.
- If either key is missing:
  - Equals → true only if both are missing;
  - NotEquals → true if exactly one is missing;
  - any other operator → false.
- Otherwise:
  - if not `ForceString`: bool vs bool → bool compare; float vs float → `CompareFloat`;
  - then string vs string → ignore-case Equals/NotEquals.
  - Any other type combination → false.

**RNG:** none. **SP/MP:** server or SP only; nothing is sent.

**Vanilla:** 132 uses in 6 files.
- 69 distinct identifiers.
- Conditions: `eq true` ×54, `eq 1`, `eq 0`, `neq true`, `gt 0`, `eq 2`, `lt 3`, `lt 1`, `gt 3`, `eq false`, …
- The legacy `value=` is used once (`"eq true"`).


### 9.5 SetDataAction (campaign metadata writes)
File: `.../EventActions/SetDataAction.cs`. Client receive path: `BarotraumaClient/ClientSource/Events/EventManager.cs` (case `SETCAMPAIGNMETADATA`).

**Purpose:** sets, adds to, or multiplies a campaign metadata value.

**Attributes**
| name | type | default |
|---|---|---|
| `Operation` | `Set`/`Multiply`/`Add` | Set |
| `Value` | string | null |
| `Identifier` | Identifier | "" |

**Behaviour** (on the first Update, then finished; `Reset` clears the flag)
1. If the game mode is a campaign, convert the value:
   - a parseable bool is stored as a **bool**;
   - otherwise a parseable float is stored as a **float**;
   - otherwise as a **string**, kept exactly as written.
2. Apply the operation to the current value:
   - The current value counts as numeric only if it is a float or an int. A missing key counts as 0.
   - For Add or Multiply where the current value or the new value is not numeric: a console error is logged and **nothing changes**. Examples: adding "true", or adding to a string.
   - **Set:** store the converted value. The stored type can change.
   - **Add / Multiply:** store current + new or current × new as a **float**. This also turns a stored int into a float.
   - Multiply on a missing key → 0.
3. Every write goes through `CampaignMetadata.SetValue`. That logs and calls the achievement hook (`AchievementManager.OnCampaignMetadataSet(id, value, unlockClients: true)`); metadata-driven achievements belong in the achievements spec.
4. **Server only:** after applying, send one reliable message to **every connected client**:
   - byte `ServerPacketHeader.EVENTACTION`;
   - byte `EventManager.NetworkEventType.SETCAMPAIGNMETADATA`, which is ordinal 10 in `CONVERSATION, CONVERSATION_SELECTED_OPTION, STATUSEFFECT, MISSION, UNLOCKPATH, EVENTLOG, EVENTOBJECTIVE, MODIFYLOCATION, EVENTLOGSTATE, MESSAGEBOXACTION, SETCAMPAIGNMETADATA, EVENTLOGREMOVE`;
   - a net-serializable struct `(OperationType enum 0..2, Value string, Identifier)`, encoded by the INetSerializableStruct rules.
   - The client re-runs **the same operation** on its own metadata copy using the raw string, but only if its game mode is a campaign. So the client recomputes Add/Multiply from its own current value; the result is not sent.
5. Outside a campaign: nothing happens, but the action still finishes.

**Persistence** (`CampaignMetadata.Save`/`Load`): metadata is saved in the campaign save as:

`<Metadata><Data key="…" value="…" type="<.NET full type name>"/>…</Metadata>`

- The `Metadata` element is a child of the game-mode element.
- Saving:
  - floats are written with invariant "G" formatting;
  - bools as `True`/`False`;
  - types such as `System.Single`, `System.Boolean`, `System.String`; `Barotrauma.Identifier` and `System.Int32` can also appear.
- Loading:
  - converts with the invariant culture; the `Identifier` type is special-cased;
  - **rejects** entries with an empty key, a blank value or a blank type, with an error;
  - so a string set to "" or whitespace is lost on reload.

**Quirks**
- A missing `Value` attribute stores null under Set. Writing the save then dereferences null, which looks like a crash (**UNVERIFIED**, §14 E1). The network write with a null string is part of the same check.
- Keys are case-insensitive identifiers.
- `TagAction`'s `persistenttag:` reads keys of the form `charactertag_<characterInfoId>_<tag>`.

**RNG:** none.

**Vanilla:** 176 uses.
- Values: `true` ×75, `1`, `2`, `false`, `3`, `10`, `4`, `20`, `5`, `7`, `easy`, `medium`, …
- `operation`: `Add` ×17, `set`/`Set` ×6; Multiply is unused.


### 9.6 CheckReputationAction (subclass of CheckDataAction)
File: `.../EventActions/CheckReputationAction.cs`

**Purpose:** compares a faction's reputation, or the current location's, with a condition.

**Attributes:** everything from CheckDataAction, plus `TargetType` (ReputationType `None`/`Location`/`Faction`, default None). `Identifier` is the **faction identifier**.

**Behaviour:** the same pipeline as CheckDataAction, with the reads overridden:
- **Float read:**
  - Faction → that faction's reputation value from the campaign, or 0 if the faction is unknown.
  - Location → the reputation of the current map location's faction, or 0 if none.
  - None → console error and 0.
- **Bool read:** always a console error and false. So a bool condition always evaluates the comparison against false.
- **String read:** not overridden. It reads the metadata string under the faction id, which is nonsense but reachable.
- `CheckAgainstMetadata` still reads raw metadata.

**RNG:** none.

**Vanilla:** 29 uses.
- `targettype` is always `faction`.
- Factions: separatists, coalition, clowns, huskcult.
- Conditions are all `gte N` with N in {0, 15, 20, 30, 40, 50, 60, 80, 200}.


### 9.7 CheckDifficultyAction
File: `.../EventActions/CheckDifficultyAction.cs`

**Attributes**
- `TargetLocation`: enum shared with CheckLocationAction, values `Default`/`MissionStartLocation`/`MissionEndLocation`; default Default.
- `MinDifficulty`: float, default 0.
- `MaxDifficulty`: float, default 100.
- At load, an error is logged if Max ≤ Min.

**Behaviour** (evaluated once). The difficulty used is:
- **Default:** the loaded level's difficulty.
- **MissionStartLocation:** the level-data difficulty of the parent mission's `Locations[0]`; with no mission, the loaded level's start location.
- **MissionEndLocation:** the parent mission's **final destination**; with no mission, the loaded level's end location.

If it is null → false. Otherwise the check is inclusive: Min ≤ d ≤ Max.

**Vanilla:** 1 use (randomevents_campaign, `mindifficulty="50"`).


### 9.8 CheckFireAction
File: `.../EventActions/CheckFireAction.cs`

**Attributes**
- `SubmarineType`: SubmarineType `Player, Outpost, OutpostModule, Wreck, BeaconStation, AIControlled, Ruin`; default Player.
- `CheckForConnectedSubmarines`: bool, default false.
- `MinFireSize`: float, default 1.

**Behaviour** (evaluated once)
- For each loaded submarine whose type is **exactly** that value: take its hulls (plus hulls of connected subs of the same type, if enabled) and sum the width (`Size.X`) of every fire source.
- If any submarine's sum ≥ `MinFireSize` → true; otherwise false.

**Vanilla:** 0 uses.


### 9.9 CheckItemAction
File: `.../EventActions/CheckItemAction.cs`

**Purpose:** checks tagged items directly, or items inside a tagged character or container.

**Attributes**
| name | type | default |
|---|---|---|
| `TargetTag` | Identifier | "" |
| `ItemIdentifiers` | string, comma list | "" |
| `ItemTags` | string, comma list | "" |
| `Amount` | int | 1 |
| `HullTag` | Identifier | "" |
| `ApplyTagToTarget` | Identifier | "" |
| `ApplyTagToItem` | Identifier | "" |
| `RequireEquipped` | bool | false |
| `RequireWorn` | bool | false |
| `Recursive` | bool | true |
| `ItemContainerIndex` | int | -1 |
| `RequiredConditionalMatchPercentage` | float clamped 0..100 | 100 |
| `CompareToInitialAmount` | bool | false |

**Children**
- `<Conditional>` children are parsed as in §9.2. They are **all required** (AND); there is no logical-operator option.
- Other children besides Success/Failure are ignored. Vanilla has an `EventLogAction` child that is silently dropped.

**Percentage mode** is on when the `RequiredConditionalMatchPercentage` attribute is **present**, whatever its value. Load-time errors (logged only):
- no tags, no identifiers and no `TargetTag`;
- percentage mode without conditionals;
- `Amount != 1` together with percentage mode.

**"Enough"**
- *Percentage mode:* 100·matched/total ≥ the percentage. If `CompareToInitialAmount`, total is replaced by `GetInitialTargetCount(TargetTag)`, even in the inventory phase. Dividing by zero gives Inf (passes) or NaN (fails).
- *Otherwise:* matched ≥ `Amount`.

**Item test ("conditionals match")**
- All conditionals must match, using the item's own conditional matcher.
- Then, if `RequireEquipped`: there must be a character, and the item must sit in one of that character's non-`Any` slots. This returns at once; `RequireWorn` is not checked.
- Otherwise, if `RequireWorn`: there must be a character, and for some Wearable component of the item, some allowed slot other than `Any` must have the character holding the item in an inventory slot whose type is contained in that slot flag.
- With no character, either requirement fails.

**Behaviour.** This is the **only** check that can return "undetermined". It is re-evaluated every frame while undetermined.
1. Targets = `GetTargets(TargetTag)`. If `HullTag` is set, keep only items and characters whose current hull is a Hull in `GetTargets(HullTag)`.
2. **No targets:**
   - with conditionals → false;
   - without conditionals → **undetermined** (wait and retry next frame).
3. **Phase 1, targets are the items themselves.** Runs only if the target count (all entity kinds) ≥ `Amount`.
   - Candidates are the item targets that have any of `ItemTags`, or whose identifier is in `ItemIdentifiers`, or (when both lists are empty and conditionals exist) any item.
   - Collect the candidates that pass the item test, with no character.
   - If "enough" holds, using the **total target count** as total, tag the collected items with `ApplyTagToItem` → true.
   - `ApplyTagToTarget` is not applied in this phase.
4. **Phase 2, targets as holders.** For each target in order:
   - **Character:** search its inventory.
   - **Item:** search each of its ItemContainer components, counted from 0. Only the one at `ItemContainerIndex` is searched, or all of them if it is −1.
   - The inventory search:
     - collects every item (recursively into each item's own inventory if `Recursive`) that has any of `ItemTags`, or an identifier in `ItemIdentifiers`, **or is an event target of any tag named in `ItemTags`**. That is, `ItemTags` entries double as event tags.
     - total = the number found; matched = those passing the item test (with the character, for character targets).
     - If "enough": tag the matched items with `ApplyTagToItem`, tag the holder with `ApplyTagToTarget` → true.
5. Otherwise → false.

**Quirk:** in percentage mode with character targets and a percentage of 0, phase 1 succeeds immediately (0 ≥ 0).

**RNG:** none.

**Vanilla:** 152 uses.
- `targettag` is mostly `player` (×50) or `triggerer_player`.
- `RequireEquipped` ×27, `RequireWorn` ×2, `RequiredConditionalMatchPercentage` 25/50/100 ×9, `CompareToInitialAmount` ×2, `itemcontainerindex` 0/1, `ApplyTagToItem` ×2, `applytagtotarget` ×7, `hulltag` ×1, `amount` 1–12.
- Conditionals: `InPlayerSubmarine`, `TargetContainedItem` + `HasTag`, `IsRed` + `targetitemcomponent="LightComponent"`, `condition="gt 0"`.
- **Unknown attribute in data:** `MinAmount="1"` (TraitorEvents:454) is ignored.


### 9.10 CheckLocationAction
File: `.../EventActions/CheckLocationAction.cs`

**Attributes**
- `TargetLocation`: `Default`/`MissionStartLocation`/`MissionEndLocation`, default Default.
- `RequiredFaction`: Identifier, default "".
- `RequiredLocationType`: Identifier[] as a comma list, default empty.
- `MinPopulationPercentage`: float, default −1.
- `MaxPopulationPercentage`: float, default 1.

**Behaviour** (evaluated once). The location is:
- **Default:** the loaded level's **start location**.
- **MissionStartLocation:** the mission's `Locations[0]`, falling back to the level start location.
- **MissionEndLocation:** the mission's `Locations[1]`, falling back to the level end location. Note this differs from CheckDifficultyAction, which uses the final destination.

Rules:
- Null location → false.
- If `RequiredFaction` is set, the location's faction prefab id must equal it.
- If `RequiredLocationType` is set, the location type id must be in the list.
- The population percentage must be **strictly** greater than Min and **at most** Max. This is a 0..1 value: 1 if the base population is unknown, 0 if the base population is 0.

**Vanilla:** 0 uses.


### 9.11 CheckMissionAction
File: `.../EventActions/CheckMissionAction.cs`

**Attributes**
- `Type`: `Current`/`Selected`/`Available`, default Current.
- `MissionIdentifier`: Identifier, default "".
- `MissionTag`: Identifier, default "".
- `MissionCount`: int, default 1; clamped to ≥ 0 at load.
- `MissionState`: int, default −1.

**Behaviour** (evaluated once). The mission set is:
- **Current:** the game session's active missions.
- **Selected:** the campaign's missions selected for the round.
- **Available:** the current map location's available missions.

If the set exists:
- If `MissionState != −1`, keep only missions whose integer state equals it.
- If `MissionIdentifier` is set → true if **any** mission has that prefab id. `MissionCount` is ignored.
- Else if `MissionTag` is set → the number of missions whose prefab tags contain it must be ≥ `MissionCount`.
- Else → the total count must be ≥ `MissionCount`.

If the set is null (no session, campaign or map), the result is true only when both id and tag are empty and `MissionCount == 0`.

**Vanilla:** 7 uses.
- Types: `available` ×6, `Current` ×1.
- Tags: timetrial, cargo, killmonster_set1, escortcommoners.
- `MissionIdentifier="gotoclownhaven"`.


### 9.12 CheckMoneyAction
File: `.../EventActions/CheckMoneyAction.cs`. Wallet lookup:
- `BarotraumaShared/SharedSource/GameSession/GameModes/CampaignMode.cs`
- `BarotraumaServer/ServerSource/GameSession/GameModes/MultiPlayerCampaign.cs`

**Attributes**
- `Amount`: int, default 0.
- `TargetTag`: Identifier, default "".

**Behaviour** (evaluated once). Affordable means balance ≥ `Amount`.
- **Server:** if `TargetTag` is set, find the first Character among its targets that is some connected client's character. If none is found → false.
- **Campaign:**
  - no tag → the shared bank must afford it;
  - with a tag → that client's wallet must afford it. On the server this is the client character's personal wallet.
- **Single player:** a tag gives no client. The wallet lookup with no client returns the shared bank, so the result is the same as with no tag.
- Not a campaign → false.

**Vanilla:** 18 uses.
- Amounts 5 to 16000.
- `targettag="triggerer_player"` ×2.
- **Unknown attribute in data:** `endconversation="true"` (MainStoryEvents:350) is ignored.


### 9.13 CheckObjectiveAction
Files:
- shared: `.../EventActions/CheckObjectiveAction.cs`
- client partial: `BarotraumaClient/ClientSource/Events/EventActions/CheckObjectiveAction.cs`
- objective manager: `BarotraumaClient/ClientSource/GameSession/ObjectiveManager.cs`

**Purpose:** checks the state of an on-screen objective created by `EventObjectiveAction`.

**Attributes** (exist **only in the client build**):
- `Type`: `Added`/`Completed`/`Incomplete`, default Completed.
- `Identifier`: Identifier, default "".

**Behaviour** (evaluated once)
- **Single player:**
  - If `Identifier` is empty → true when there are no active objectives, or every active objective is either not completable or completed.
  - Else, if an active objective with that id exists:
    - Added → true;
    - Completed → its completed flag;
    - Incomplete → NOT its completed flag.
  - Else (not found) → true only if Type is Incomplete.
- **Server:** the partial has no body, so the result is **always false** (Failure), and the attributes are not bound.

**Vanilla:** 14 uses (tutorials only).
- Identifiers like `tutorial.campaign.objective_*`.
- `type="Incomplete"` ×1.


### 9.14 CheckOrderAction
File: `.../EventActions/CheckOrderAction.cs`. Order data comes from `Characters/Character.cs`.

**Attributes**
- `TargetTag`: Identifier, default "".
- `OrderIdentifier`: Identifier, default "".
- `OrderOption`: Identifier, default "".
- `OrderTargetTag`: Identifier, default "".
- `Priority`: `Top`/`Any`, default Any.

**Behaviour** (evaluated once)
- No targets for `TargetTag` → error logged, false.
- For each Character target:
  - **Top:** take the first current order (the list is kept sorted by manual priority, highest first) that is not `dismissed` and has manual priority ≥ 1.
  - **Any:** take every current order.
- An order matches when:
  - its identifier equals `OrderIdentifier`;
  - if `OrderTargetTag` is set, its target entity is an Item having that tag. This is the item's **own tag** (`HasTag`), not an event tag, despite the documentation;
  - `OrderOption` is empty, or equals the order's option.
- Any match → true; otherwise false.

**Vanilla:** 10 uses (tutorials).
- Orders: operatereactor, fixleaks, repairelectrical, repairmechanical, operateweapons.
- `priority="top"` ×5, `orderoption="powerup"`, `ordertargettag="bottomcoilgun"`.


### 9.15 CheckPurchasedItemsAction
File: `.../EventActions/CheckPurchasedItemsAction.cs`. Cargo data: `GameSession/CargoManager.cs`.

**Attributes**
- `Type`: `Purchased`/`Sold`, default Purchased.
- `ItemIdentifier`: Identifier, default "".
- `ItemTag`: Identifier, default "".
- `MinCount`: int, default 1; clamped to ≥ 1.

**Behaviour** (evaluated once)
- If both `ItemIdentifier` and `ItemTag` are empty, or there is no campaign cargo manager → false.
- **Purchased** uses the per-store lists of **pending purchases**. These are cleared when the purchases are delivered at round start.
  - With an identifier: for each store, add the quantity of only the **first** entry with that prefab id.
  - With a tag: add the quantity of every entry whose prefab has the tag.
- **Sold** uses the per-store sold-item records. These are cleared when store stock is updated before saving. Each record counts as 1, matched by id or tag.
- The running total is checked after each store; ≥ `MinCount` → true.

**Vanilla:** 5 uses (CampaignTutorialEvents).
- `itemtag` reactorfuel, weldingtoolfuel, coilgunammo, revolverammo.
- `mincount="1"`.


### 9.16 CheckSelectedAction
File: `.../EventActions/CheckSelectedAction.cs`

**Attributes**
- `CharacterTag`: Identifier, default "".
- `TargetTag`: Identifier, default "".
- `ItemType`: `Primary`/`Secondary`/`Any`, default Any.

**Behaviour** (evaluated once)
1. The character is the first Character among `GetTargets(CharacterTag)`. None → error logged, false.
2. **If `TargetTag` is set:**
   - No targets → error, false.
   - For each target:
     - **Character target:** matches only when ItemType is Any and it is the character's selected character (grab or treatment).
     - **Item target:**
       - Any → it is the primary or the secondary selected item;
       - Primary → it is the primary selected item;
       - Secondary → it is the secondary selected item.
   - Any match → true, else false.
3. **If `TargetTag` is empty, the meaning is inverted: "nothing selected".**
   - Any → neither a primary nor a secondary item is selected;
   - Primary → no primary item;
   - Secondary → no secondary item.
   - Vanilla relies on this to detect deselection (TutorialEvents:235).

**Vanilla:** 17 uses.
- `charactertag`: player ×13, traitor, anytraitor, nontraitor.
- `targettag` set in 16 uses.


### 9.17 CheckTalentAction
File: `.../EventActions/CheckTalentAction.cs`

**Attributes**
- `TalentIdentifier`: Identifier, default "".
- `TargetTag`: Identifier, default "".

**Behaviour:** if `TargetTag` is empty → false. Otherwise take the first Character among the targets; the result is true only if that character's info has the talent unlocked. No character, or no info → false.

**Vanilla:** 0 uses.


### 9.18 CheckTraitorEventStateAction
File: `.../EventActions/CheckTraitorEventStateAction.cs`. The parent event class is `BarotraumaShared/SharedSource/Traitors/TraitorEvent.cs`.

**Attributes**
- `State`: the scripted-event state enum `Incomplete`/`Completed`/`Failed` (traitor events inherit it), default Completed.

**Behaviour**
- At load: if the parent event is not a traitor event, an error is logged and no event is remembered.
- At evaluation (once): true if the remembered traitor event's current state equals `State`. With no traitor event → false.

**Vanilla:** 23 uses, all `state="Completed"` (TraitorEvents).


### 9.19 CheckTraitorVoteAction
File: `.../EventActions/CheckTraitorVoteAction.cs`. Vote lookup: `BarotraumaServer/ServerSource/Traitors/TraitorManager.cs` (`GetClientAccusedAsTraitor`).

**Attributes**
- `Target`: Identifier, default "". This is a character tag.

**Behaviour** (evaluated once)
- At load: an error is logged if the parent event is not a traitor event.
- **Server:**
  1. Find the accused client. It is the client with the most traitor votes among connected clients whose character is alive.
  2. Set it to none if its vote count is below (connected client count × `MinPercentageOfPlayersForTraitorAccusation` / 100).
  3. If an accused client exists → true when any Character in `GetTargets(Target)` is that client's character.
  4. Otherwise false.
  - Tie-breaking inside the vote tally belongs in the voting spec.
- **Single player:** always false.

**Vanilla:** 1 use (`target="victim"`).


### 9.20 CheckVisibilityAction
File: `.../EventActions/CheckVisibilityAction.cs`. The visibility test is `BarotraumaShared/SharedSource/Map/ISpatialEntity.cs` (`IsTargetVisible`).

**Attributes**
| name | type | default |
|---|---|---|
| `EntityTag` | Identifier | "" |
| `ExcludedEntityTag` | Identifier | "" |
| `TargetTag` | Identifier | "" |
| `CheckFacing` | bool | false |
| `MaxDistance` | float | 1000 |
| `ApplyTagToEntity` | Identifier | "" |
| `ApplyTagToTarget` | Identifier | "" |
| `AllowSameEntity` | bool | true |

**Behaviour** (evaluated once)
- For each seer in `GetTargets(EntityTag)`, skipping seers that are also in `GetTargets(ExcludedEntityTag)`:
  - For each target in `GetTargets(TargetTag)`:
    - skip if it is the same entity as the seer and `AllowSameEntity` is false;
    - skip if the squared world distance > `MaxDistance`²;
    - run the shared visibility test with **see-through windows on** and `CheckFacing`. If the seer is a character, its own can-see-target test is used; otherwise a visibility test with a limb-extremity fallback for character targets.
  - The **first** visible pair tags the seer with `ApplyTagToEntity` and the target with `ApplyTagToTarget` → true.
- No visible pair → false.

**Vanilla:** 7 uses.
- `EntityTag`: nontraitor, victim, cultist. `TargetTag`: traitor, player, victim.
- `maxdistance` 750/1000, `ExcludedEntityTag`, `AllowSameEntity="false"`, both apply-tags.


### 9.21 CountTargetsAction
File: `.../EventActions/CountTargetsAction.cs`

**Attributes**
| name | type | default |
|---|---|---|
| `TargetTag` | Identifier | "" |
| `SecondRequiredTargetTag` | Identifier | "" |
| `HullTag` | Identifier | "" |
| `MinAmount` | int | −1 |
| `MaxAmount` | int | −1 |
| `CompareToTarget` | Identifier | "" |
| `MinPercentageRelativeToTarget` | float | −1 |
| `MaxPercentageRelativeToTarget` | float | −1 |

- **Legacy alias:** when `CompareToTarget` is empty, the attribute `amount` (int), if > −1, sets both Min and Max to it.
- Load-time errors: Min > Max (when Max > −1); or `CompareToTarget` set with neither percentage set.
- `<Conditional>` children are parsed as in §9.2.

**Behaviour** (evaluated once)
1. Start with `GetTargets(TargetTag)`.
2. If `SecondRequiredTargetTag` is set, keep only those also in that tag.
3. If `HullTag` is set, keep only items and characters in a hull of that tag.
4. If there are conditionals, keep the entities for which **any** conditional matches.
   - The test is the conditional's direct match. `TargetItemComponent`, `TargetContainer` and `TargetGrandParent` have **no effect** here; `TargetContainedItem` does work.
   - Entities without properties are tested as null.
5. With no `CompareToTarget`: fail if Min > −1 and count < Min, or Max > −1 and count > Max.
6. With `CompareToTarget`:
   - the comparison count is `GetTargets(CompareToTarget)`; 0 → false;
   - percentage = 100·count/compare;
   - fail if Min% > −1 and pct < Min%, or Max% > −1 and pct > Max%.
7. Otherwise → true.

**Vanilla:** 39 uses.
- `CompareToTarget` ×17 (anytraitor, anyhull, ballast, …), `MinPercentageRelativeToTarget` 1–100, `minamount`/`MinAmount`, `amount` ×2, `hulltag`, `SecondRequiredTargetTag` ×1.
- Conditionals: `IsGreen`, `FireCount="gt 0"`, `ParentInventory="null"`.


### 9.22 SkillCheckAction
File: `.../EventActions/SkillCheckAction.cs`

**Attributes**
- `RequiredSkill`: Identifier, default "".
- `RequiredLevel`: float, default 0.
- `ProbabilityBased`: bool, default true.
- `TargetTag`: Identifier, default "". If empty, an error is logged at load time.

**Behaviour** (evaluated once). Look at the Characters in `GetTargets(TargetTag)` in target order:
- **Probability-based:** a character succeeds if (its effective skill level ÷ `RequiredLevel`) > u, where u is a fresh **unsynced** float in [0,1).
  - One draw per character examined; it stops at the first success.
  - `RequiredLevel` = 0 gives +∞ (always succeeds) or NaN when the skill is 0 (always fails).
- **Not probability-based:** some character's skill level ≥ `RequiredLevel`.
- No characters → false.
- The skill level comes from the character's skill lookup, including bonuses; that belongs in the skills spec.

**Vanilla:** 26 uses.
- Skills: weapons, Helm, Medical, Mechanical, electrical, with mixed case.
- Levels 30–80. `targettag` triggerer_player ×23.
- An editor attribute `_npos` appears once and is ignored.


### 9.23 RNGAction
File: `.../EventActions/RNGAction.cs`

**Attributes**
- `Chance`: float, default 0.
- At load, an error is logged if ≥ 1 or ≤ 0, but the value is still used.

**Behaviour:** on the first evaluation, draw one **unsynced double** r in [0,1). The result is Success if r ≤ `Chance`. Each `Reset` (GoTo) draws again on re-entry.

**Vanilla:** 57 uses (chance 0.1–0.9; one `_npos`).


### 9.24 ClearTagAction
File: `.../EventActions/ClearTagAction.cs`, plus `ScriptedEvent.RemoveTag`.

**Attributes**
- `Tag`: Identifier, default "".

**Behaviour:** on the first Update, if `Tag` is not empty, remove from the event all of the following for that tag:
- its explicit targets;
- its cached result;
- all of its stored predicates.

Then the action finishes in the same Update.

Notes:
- The "initial amount" record for the tag is **not** removed.
- Waypoints carrying that tag and outpost NPCs registered under it are still returned by later lookups, because they are recomputed.

**Vanilla:** 67 uses (`triggerer_player` ×37, player ×9, …).


### 9.25 TagAction
File: `.../EventActions/TagAction.cs`. Helpers:
- `ScriptedEvent.cs`
- `Extensions/IEnumerableExtensions.cs` (`GetRandomUnsynced`)
- `Events/EventActions/PersistentTagCharacterAction.cs` (metadata key)
- `Tags.cs`

No subclasses exist.

**Attributes**
| name | type | default | meaning |
|---|---|---|---|
| `Criteria` | string | "" | criteria separated by `;`, combined with **OR** |
| `Tag` | Identifier | "" | tag to apply |
| `SubmarineType` | flags `Any=0, Player=1, Outpost=2, Wreck=4, BeaconStation=8, AIControlled=16, Ruin=32`; `Enemy` = alias of AIControlled | Any | submarine filter |
| `Team` | `Any=0, None=1, Team1=2, Team2=4, FriendlyNPC=8` | Any | character team; equality test, so combined flags never match |
| `RequiredModuleTag` | Identifier | "" | entity's hull must carry this outpost module tag |
| `IgnoreIncapacitatedCharacters` | bool | true | |
| `AllowHiddenItems` | bool | false | |
| `AllowNonPlayerInteractableItems` | bool | true | |
| `ChooseRandom` | bool | false | |
| `ChooseRandomExcludingTag` | Identifier | "" | |
| `ContinueIfNoTargetsFound` | bool | false | |
| `ChoosePercentage` | float | 0 | percentage 0..100; takes precedence over `ChooseRandom` |

#### Parsing criteria
- Split `Criteria` on `;`.
- Split each entry on `:`. The key is part 0, trimmed; the value is part 1, trimmed. Anything after a second `:` is dropped.
- Keys are case-insensitive.
- An unknown key, including an empty entry (empty `Criteria` or a trailing `;`), logs an error (plus analytics) and is skipped.

#### Shared filters
- **Character filter:**
  - if `IgnoreIncapacitatedCharacters`, the character must not be incapacitated. Incapacitated means dead, or vitality ≤ 0 without the "always stay conscious" ability, or paralyzed;
  - the `Team` must match.
- **Module tag:**
  - if `RequiredModuleTag` is set, the entity must belong to a submarine, and its hull must list that tag among its outpost module tags;
  - the hull is the current hull for characters, items and waypoints, and the hull itself for hulls;
  - any other entity kind gets a warning and fails.
- **Submarine type:** Any → pass. A null submarine → fail. Otherwise:
  - a Player sub needs the Player flag and must not be the respawn shuttle;
  - Outpost and OutpostModule need the Outpost flag;
  - Wreck, BeaconStation, AIControlled and Ruin need their own flags.
- **"Requirements" (general entities):**
  - characters must pass the character filter;
  - all entities must pass the module tag check;
  - the submarine-type check uses the entity's submarine, or the entity itself if it is a submarine.
- **Valid item:**
  - disabled items are always rejected;
  - hidden-in-game items are rejected unless `AllowHiddenItems`;
  - items not interactable by the player team (non-interactable, or player-team non-interactable) are rejected unless `AllowNonPlayerInteractableItems`;
  - the module tag must match;
  - the submarine type is checked against the item's submarine, else its current hull's submarine, else its parent inventory owner's submarine.

#### Criteria
"Dynamic" criteria store a predicate in the event, unless random or percentage selection applies (below). "Direct" criteria tag a snapshot immediately.

| key | kind | matches |
|---|---|---|
| `players`, `player` | dynamic | characters that are players (SP: the currently controlled character; server: client-controlled characters) and pass the character filter. Module tag and sub type are **not** checked |
| `traitor` | dynamic, **always under tag `traitor`**, ignores `Tag` | player or bot characters flagged traitor that pass the character filter |
| `nontraitor` | dynamic, **always under tag `nontraitor`** | player or bot characters, not traitor, on the player team (Team1, or Team2 unless the friendly NPC turned hostile), passing the character filter |
| `nontraitorplayer` | dynamic, **always under tag `nontraitorplayer`** | the same, but players only |
| `bot` | dynamic | AI-controlled human characters (not players, with an enabled human AI) that pass the incapacitation rule, module tag, team and filter. Sub type is not checked |
| `crew` | SP: **direct**. Server: dynamic | SP: every character in the crew manager, with **no** incapacitation, team, module or sub filter. Server: the `player` rule plus the `bot` rule restricted to Team1 |
| `humanprefabidentifier:<id>` | direct | characters whose human prefab id equals it; character filter only |
| `humanprefabtag:<tag>` | direct | characters whose human prefab tags contain it; character filter only |
| `jobidentifier:<id>` | direct | characters whose job prefab id equals it; character filter only |
| `speciesname:<id>` | direct | characters of that species; character filter only |
| `persistenttag:<tag>` | direct; campaign only, otherwise nothing and *no* "not found" | characters passing the character filter whose campaign metadata bool `charactertag_<characterInfo id>_<tag>` is true. A character without info would throw |
| `eventtag:<tag>` | direct | the event's current targets of `<tag>` that pass the "requirements" |
| `structureidentifier:<id>` | dynamic | structures passing "requirements" with that prefab id |
| `structurespecialtag:<tag>` | dynamic | structures passing "requirements" whose special tag equals it |
| `itemidentifier:<id>` | dynamic | valid items with that prefab id |
| `itemtag:<tag>` | dynamic | valid items having that tag |
| `hull` | dynamic | hulls passing "requirements" |
| `hullname:<name>` | dynamic | hulls passing "requirements" whose room-name text key **contains** the value as a case-insensitive substring (e.g. `ballast` matches `RoomName.Ballast`) |
| `submarine[:<type>]` | dynamic | loaded submarines passing "requirements" whose type name equals the value, or any type if the value is empty. With `RequiredModuleTag` set, submarines always fail the module check |
| `playersubmarineoutpostentrancehull` | direct | for each docking connection of the main sub to an **outpost** sub: find the docking port's hull, or a hull of that outpost linked through the port door's gap. Search connected hulls up to depth 3 and tag the **first** hull that belongs to a player sub. One per docking connection. If there is no main sub, nothing happens and this is not "not found" |

#### Selection modes
These apply per criterion, both to direct snapshots and to dynamic criteria. For dynamic criteria the predicate is evaluated **once** over **all entities** instead of being stored.
- **`ChoosePercentage` > 0:**
  - empty set → "not found";
  - otherwise make ceil(count × pct/100) independent **unsynced** picks **with replacement** and tag each pick;
  - duplicates collapse, so fewer distinct entities may be tagged;
  - the exclusion tag is not applied.
- **Else `ChooseRandom`:**
  - remove the entities that are in `GetTargets(ChooseRandomExcludingTag)`;
  - empty → "not found";
  - otherwise tag **one** unsynced uniform pick.
  - With several criteria, each picks its own one.
- **Else:**
  - direct criteria tag the whole set; an empty set → "not found";
  - dynamic criteria store the predicate under the tag and mark that the action must recheck. Stored predicates are re-evaluated on every target lookup, so later-spawned or newly-qualifying entities become targets.

#### Update and finishing
- Tagging runs once, on the first Update.
- If `ContinueIfNoTargetsFound` → finished.
- Else, if any predicate was stored → finished when `GetTargets(Tag)` is not empty, checked against the **`Tag` attribute**.
- Else → finished when no criterion reported "not found".

#### Quirks to reproduce
- After the first Update, the action returns early whenever the "not found" flag is set. Once any direct or random criterion found nothing (without `ContinueIfNoTargetsFound`), the action **never finishes**, even if other criteria tagged entities. The event is stuck for the rest of the round; no GoTo can reach it, so `Reset` never comes.
- Predicate-only actions keep re-checking every frame, i.e. they wait until a target exists.
- The "must recheck" flag is not cleared by `Reset`.
- `traitor`, `nontraitor` and `nontraitorplayer` ignore `Tag`. If `Tag` differs, the predicate-wait checks the wrong tag and can wait forever. Vanilla always uses `criteria="traitor" tag="traitor"`.
- The `ForceFinished` hook exists but nothing calls it.

**RNG:** unsynced only. Random selection picks a uniform index over the filtered sequence; percentage selection makes repeated independent picks. Order of draws: criteria left to right, one or more draws each.

**SP/MP:** only `crew` differs (SP snapshot of the crew manager versus a server predicate), together with the meaning of "player". Nothing is sent over the network.

#### Vanilla usage
574 uses in 10 files.
- Criteria keys, by count: `player` ×241, `itemtag` ×185, `humanprefabidentifier` ×64, `itemidentifier` ×36, `eventtag` ×15, `hullname` ×9, `crew` ×7, `structurespecialtag` ×6, `jobidentifier` ×4, `submarine` ×3 (two bare, one `:BeaconStation`), `hull` ×3, `traitor` ×1, `humanprefabtag` ×1, `bot` ×1.
- No entry combines several criteria with `;`.
- Attributes used:
  - `submarinetype`/`SubmarineType`: Player, Outpost, BeaconStation, in mixed case;
  - `chooserandom` ×40;
  - `ContinueIfNoTargetsFound` true ×12 / false ×3;
  - `allowhiddenitems` ×16;
  - `RequiredModuleTag`: CrewModule, adminmodule, MedicalModule;
  - `AllowNonPlayerInteractableItems="false"` ×5;
  - `IgnoreIncapacitatedCharacters="false"` ×5;
  - `ChooseRandomExcludingTag` ×4.
- `Team` and `ChoosePercentage` are unused.


### 9.26 Attributes in vanilla data that the code does not know

| attribute | where | effect |
|---|---|---|
| `endconversation` | CheckMoneyAction | ignored |
| `MinAmount` | CheckItemAction | ignored |
| `_npos` | SkillCheckAction, RNGAction | editor position, ignored |
| `EventLogAction` child | CheckItemAction | not inside Success/Failure, so ignored |
| `ApplyTagToTarget`, `FailIfTargetNotFound` | legacy-form CheckConditionalAction | turned into bogus conditionals, as described in §9.2 |

Everything else used in data corresponds to a known property, legacy alias (`value`, `amount`) or conditional attribute.

---

## 10. World, NPC, campaign and event-control actions

One-shot actions (§2.2) unless stated otherwise. Common facts (RNG, deltaTime, AI objective
helpers) are in §2.7–§2.8. Note on the target cache (`events.md` §9.4.2): `GetTargets`
returns the live cached list; actions that keep a lazy view of it (CombatAction,
NPCFollowAction, NPCWaitAction) see entities added to the tag later, until the cache is
dropped.

### 10.1 AddScoreAction
**File:** `BarotraumaShared/SharedSource/Events/EventActions/AddScoreAction.cs`

1. **Purpose:** adds to a team's win score in PvP combat missions.

2. **Attributes:**

| Attribute | Type | Default | Meaning |
|---|---|---|---|
| `TargetTag` | Identifier | "" | If set, the team is taken from the first `Character` among `GetTargets(TargetTag)`, and `Team` is ignored. |
| `Team` | CharacterTeamType | None | Used when `TargetTag` is empty. Values: `None=0, Team1=1, Team2=2, FriendlyNPC=3`. Names are case-insensitive; numbers are also accepted. |
| `Amount` | int | 1 | May be negative. |

   Constructor content errors:
   - `Amount == 0`.
   - Both `TargetTag` and `Team` unset.

3. **Behaviour:**
   - Resolves the team. If the result is `None` (no character found, or Team=None), it returns **without finishing**. It retries every frame and blocks the event until a team resolves.
   - Otherwise, on the server only, it calls `AddToScore(team, Amount)` on every active `CombatMission` in `GameSession.Missions`.
     - `AddToScore` (`BarotraumaServer/.../CombatMission.cs`) does nothing if the mission has no win score.
     - It accepts only Team1 (index 0) and Team2 (index 1). Other teams log an error.
   - Then it finishes.
   - Reset: flag only.

4. **RNG:** none.

5. **SP/MP:** the score change exists only in the server build. In single-player the action resolves the team, does nothing, and finishes.

6. **Sounds:** none.

7. **Quirks:** blocks forever if the target never resolves to a team other than None.

8. **Vanilla usage:** 0.


### 10.2 AfflictionAction
**File:** `EventActions/AfflictionAction.cs`. Helpers: `Characters/Health/CharacterHealth.cs` (`ApplyAffliction`, `ReduceAfflictionOnLimb`, `ReduceAfflictionOnAllLimbs`).

1. **Purpose:** adds or removes affliction strength on tagged characters.

2. **Attributes:**

| Attribute | Type | Default | Meaning |
|---|---|---|---|
| `Affliction` | Identifier | "" | Affliction prefab identifier. Empty gives a content error. |
| `Strength` | float | 0 | |
| `LimbType` | LimbType | None | Case-insensitive enum name, e.g. Head, Torso, RightArm, LeftHand. |
| `TargetTag` | Identifier | "" | |
| `MultiplyByMaxVitality` | bool | false | |

3. **Behaviour** (first Update; always finishes the same frame):
   - If the prefab is not found, nothing happens but the action still finishes.
   - For each `Character` in `GetTargets(TargetTag)`:
     - `s = Strength`, multiplied by `MaxVitality` if `MultiplyByMaxVitality`.
     - **With a limb** (LimbType ≠ None): limb = the ragdoll's limb of that type.
       - `s > 0`: apply a new affliction instance of strength `s` to that limb, *ignoring unkillability*.
       - `s < 0`: reduce afflictions on that limb by `−s`. Matching is by prefab identifier **or** affliction type.
     - **Without a limb**:
       - `s > 0`: apply with no limb. A limb-specific affliction then goes to all limbs.
       - `s < 0`: reduce on all limbs.
     - `s == 0`: nothing.
   - GodMode characters receive nothing: `ApplyAffliction` returns early when `Character.GodMode` is set. Unkillable characters still receive it because of the ignore flag.
   - Reset: flag only.

4. **RNG:** none directly.

5. **SP/MP:** server or SP only. The health result syncs through normal character sync.

6. **Sounds:** none directly. Affliction effects may have their own.

7. **Quirks:** negative strength plus a LimbType the character lacks: the limb is null and the reduce call throws (crash).

8. **Vanilla usage:** 81 uses in 7 files.
   - Every use has `targettag`, `affliction` and `strength`. Negative strengths such as −50 and −100 are common.
   - `limbtype` appears 13 times, in mixed case.
   - `MultiplyByMaxVitality="true"` appears 9 times.
   - No unknown attributes.


### 10.3 CombatAction
**File:** `EventActions/CombatAction.cs`. Consumers: `Characters/Character.cs` (field `CombatAction`, `IsInstigator`), `Characters/AI/HumanAIController.cs` (~l.1188, 1552, 1744–1762), `AIObjectiveCombat.cs`.

1. **Purpose:** puts tagged NPCs into combat against the nearest tagged enemy. It also stores reaction rules on the NPC.

2. **Attributes:**

| Attribute | Type | Default | Meaning |
|---|---|---|---|
| `CombatMode` | AIObjectiveCombat.CombatMode | Offensive | Values: `Defensive, Offensive, Arrest, Retreat, None`. |
| `IsInstigator` | bool | false | |
| `GuardReaction` | CombatMode | None | |
| `WitnessReaction` | CombatMode | None | |
| `NPCTag` | Identifier | "" | |
| `EnemyTag` | Identifier | "" | |
| `CoolDown` | float | 120 | Passed as the combat objective's cooldown timer. |
| `AbandonOnReset` | bool | true | |

3. **Behaviour** (first Update; always finishes):
   - the affected-NPC list is a **lazy** filter over the list returned by `GetTargets(NPCTag)`, keeping Characters.
   - For each NPC that is not removed and has a HumanAIController:
     - **Enemy:** the `Character` in `GetTargets(EnemyTag)` with the smallest squared world distance. A tie keeps the first. If there is none, the NPC is skipped.
     - Sets `npc.CombatAction = this`. This is **never cleared**, not even on Reset or when the event ends.
     - Abandons every *active* GoTo objective (active subtree only).
     - Adds a new combat objective (npc, enemy, mode, cooldown = CoolDown). This replaces every existing combat objective in the top-level list. The objective's constructor:
       - sets FindSafety priority to 0 and clears unreachable hulls;
       - switches to Retreat if the enemy is null or both hands are disabled;
       - draws random numbers (see RNG).
   - **Reset:** if the affected-NPC list was set and AbandonOnReset is true, then for each NPC (re-enumerating the lazy list) that is not removed and has human AI, it abandons **all active** combat objectives. These include ones this action did not create. A combat objective that is not currently active is not abandoned. Then it clears the affected-NPC list and the flag.
   - **What the stored CombatAction changes** (HumanAIController):
     - An NPC with a CombatAction does not instantly add a combat objective when it spots an enemy.
     - Its hits are not treated as "accidental bot fire".
     - Witnesses that have a CombatAction and are not security use **its** `WitnessReaction`.
     - When an instigator is around, non-security witnesses use the instigator's `WitnessReaction` (default Retreat if it has none). Security does nothing.
     - When a FriendlyNPC attacker attacks: security reacts with the attacker's `GuardReaction` (default Offensive if no CombatAction), and others with `WitnessReaction` (default Retreat).
     - `IsInstigator=true` makes `Character.IsInstigator` true. Per the attribute's intent, attacking such a character costs no reputation and does not trigger security.

4. **RNG:** the combat objective's constructor draws two Unsynced values in this order: spread timer `Range(−10,10)`, then aim timer `Range(1,1.5)`. One pair per affected NPC, in target-list order.

5. **SP/MP:** server or SP only. AI runs on the server.

6. **Sounds:** none directly.

7. **Quirks:**
   - `CombatMode=None` creates an objective in mode None (only a debug assert).
   - The persistent `CombatAction` reference survives Reset and the event's end.
   - Reset ignores inactive combat objectives.

8. **Vanilla usage:** 43 uses in 4 files.
   - Every use has `combatmode`: Offensive, retreat, arrest, defensive. Case is mixed.
   - `npctag` and `enemytag` appear on all 43; `enemytag` is mostly `triggerer_player`.
   - `isinstigator` appears 42 times.
   - `guardreaction` appears 40 times: arrest or none.
   - `witnessreaction` appears 42 times: retreat or none.
   - `AbandonOnReset="false"` appears once.


### 10.4 DamageBeaconStationAction
**File:** `EventActions/DamageBeaconStationAction.cs`. Helper: `Map/Levels/Level.cs` (~l.5315–5385).

1. **Purpose:** randomly disconnects wires, holes walls and damages devices in the level's beacon station.

2. **Attributes:**

| Attribute | Type | Default |
|---|---|---|
| `DisconnectWireProbability` | float | 0 |
| `DamageWallProbability` | float | 0 |
| `DamageDeviceProbability` | float | 0 |

   If all three are ≤ 0, it logs a "potential error". This is a log message, not a thrown content error.

3. **Behaviour** (first Update; always finishes): if `Level.Loaded` exists, it runs three steps **in this order**.

   **a) Wires.**
   - Skipped if the beacon's `BeaconStationInfo.AllowDisconnectedWires` is false, or if p ≤ 0.
   - Considers every item in `Item.ItemList` whose submarine equals the beacon station and that has a Wire component, in ItemList order.
   - Skips the item if it is non-interactable, invulnerable, or its wire is locked.
   - Skips it if either connected item is non-interactable or has a locked connection panel.
   - Draws `r = Range(0,1)`. If `r < p`, then for each non-null end: add the wire to that panel's "disconnected wires" list and remove the connection.
   - The server creates an event for the panel and for the wire.

   **b) Walls.**
   - Skipped if `AllowDamagedWalls` is false, or if p ≤ 0.
   - For each structure in the wall list that belongs to the beacon station: draw `r`.
   - If `r < p`: `section = RangeInt(0, SectionCount−1)` (max exclusive, so the last section is never chosen), then add damage `Range(0.2·MaxHealth, MaxHealth)` to that section.

   **c) Devices.**
   - Skipped if `AllowDamagedDevices` is false, or if p ≤ 0.
   - Considers beacon items that have both a Powered and a Repairable component and are neither non-interactable nor invulnerable.
   - Draws `r`. If `r < p`, multiplies condition by `Range(0.6, 0.8)`.

   Reset: flag only.

4. **RNG:** all draws are Unsynced, in the order above.
   - Per eligible wire: 1 draw.
   - Per wall: 1 draw, plus 2 more if hit.
   - Per device: 1 draw, plus 1 more if hit.

5. **SP/MP:** server or SP. Wire changes are sent as item events. Wall damage and condition sync normally.

6. **Sounds:** none directly. Wall damage or leaks may make sounds through their own systems.

7. **Quirks:**
   - If the level has **no** beacon station, the "submarine == beacon" checks match entities whose submarine is null. Free-floating level items and walls can then be damaged. The Allow* checks pass vacuously.
   - The last wall section is never selected. With 1 section, index 0 is used.

8. **Vanilla usage:** 18 uses in 2 files.
   - All three attributes are on every use.
   - Walls are always 0.25 and devices always 0.5. Wire probability varies from 0 to 0.5.


### 10.5 FireAction
**File:** `EventActions/FireAction.cs`. Helper: `Map/FireSource.cs` (constructor, `Size` setter).

1. **Purpose:** starts a fire at each target's position.

2. **Attributes:**

| Attribute | Type | Default | Meaning |
|---|---|---|---|
| `Size` | float | 10 | Width in pixels; also used for height. |
| `TargetTag` | Identifier | "" | |

3. **Behaviour** (first Update; always finishes):
   - For **every** entity in `GetTargets(TargetTag)` (any type: item, character, hull, waypoint…), it creates a fire source at the entity's `WorldPosition`, then sets size to (Size, Size).
   - The fire source attaches itself only if both hold:
     - the position is inside a hull;
     - the position is not below that hull's water surface.
     Otherwise it is a no-op.
   - The size setter re-centres horizontally: x shifts by half the size change. It then clamps to the hull.
   - Reset: flag only.

4. **RNG:** none here.

5. **SP/MP:** server or SP. Fire on clients arrives through hull sync; client-side creation is suppressed unless it comes from a network message.

6. **Sounds:** the fire's own loop and light come from the fire subsystem. The action has none of its own.

7. **Quirks:** non-spatial-in-hull targets silently produce nothing.

8. **Vanilla usage:** 2 uses, both with `size` and `targettag` (sizes 100 and 10).


### 10.6 ForceSayAction
**File:** `EventActions/ForceSayAction.cs`. Helpers: `Map/ISpeakable.cs`; `Character.ForceSay` (~l.4804); `Item.ForceSay` (~l.4258).

1. **Purpose:** makes tagged speakers (characters or items) say a chat line.

2. **Attributes:**

| Attribute | Type | Default | Meaning |
|---|---|---|---|
| `TargetTag` | Identifier | "" | |
| `Message` | string | "" | A text key, or raw text. |
| `SayInRadio` | bool | false | |
| `RemoveQuotes` | bool | true | |
| `RemoveSquareBrackets` | bool | true | Removes `[...]` spans, brackets included. |

   The two Remove flags form the speech options.

3. **Behaviour** (first Update; always finishes):
   - Resolves the message once: look up `Message` as a text key; if it is missing, use the raw text after XML symbol replacement.
   - For each target implementing ISpeakable (Character, Item), it calls ForceSay with radio flag and options.
   - **Character:**
     - Silent if dead or if speech impediment ≥ 100.
     - Strips quotes and/or bracketed spans per the options.
     - Uses the Radio channel only if the character can use a radio *and* SayInRadio is set; otherwise Default.
     - Server: broadcasts a chat message. SP: a local AI chat message.
   - **Item:** skipped if removed.
     - Radio channel exactly when SayInRadio is set.
     - Server: creates an item "say" entity event.
     - Client/SP: a speech bubble plus a chat-box line, with distance garbling.
   - Reset: flag only.

4. **RNG:** none here.

5. **SP/MP:** as above.

6. **Sounds:** none specific (normal chat).

7. **Quirks:** no `[variable]` replacement is done.

8. **Vanilla usage:** 8 uses.
   - `message` appears 8 times. Some are raw English sentences; others are `EventText.*` keys.
   - `targettag` appears 10 times across mixed-case spellings.
   - `SayInRadio="true"` appears 5 times.


### 10.7 GiveExpAction
**File:** `EventActions/GiveExpAction.cs`. Helper: `CharacterInfo.GiveExperience` (`Characters/CharacterInfo.cs` ~l.1580).

1. **Purpose:** gives experience points to tagged characters.

2. **Attributes:**

| Attribute | Type | Default | Meaning |
|---|---|---|---|
| `Amount` | int | 0 | |
| `TargetTag` | Identifier | "" | Empty gives a content error. |

3. **Behaviour** (first Update; always finishes):
   - For each Character with `Info`:
     - `amount = (int)(Amount × (1 + ExperienceGainMultiplier stat))`.
     - If the result is negative, nothing happens. Otherwise XP is added and the experience-changed hook fires.
   - Reset: flag only.

4. **RNG:** none.

5. **SP/MP:** server or SP. XP syncs through the character info path.

6. **Sounds:** indirectly, the client's experience-changed hook posts a "+N XP" HUD message. It plays the `UIMessage` UI sound when the character is the controlled one.

7. **Quirks:** characters without Info are skipped.

8. **Vanilla usage:** 7 uses, all in TraitorMissions.
   - `targettag`: traitor / nontraitor.
   - `amount`: 500, 800 or 1000.
   - One use sits inside an OnRoundEndAction.


### 10.8 GiveSkillExpAction
**File:** `EventActions/GiveSkillExpAction.cs`. Helper: `CharacterInfo.IncreaseSkillLevel` (~l.1505).

1. **Purpose:** raises one skill of tagged characters.

2. **Attributes:**

| Attribute | Type | Default | Meaning |
|---|---|---|---|
| `Skill` | Identifier | "" | |
| `Amount` | float | 0 | |
| `TargetTag` | Identifier | "" | Empty gives a content error. |

3. **Behaviour** (first Update; always finishes): for each Character with Info, it increases the skill level. That routine:
   - does nothing without a Job, or on an MP client;
   - applies the assistant multiplier from SkillSettings;
   - applies the `SkillGainSpeed` and skill-specific gain stats;
   - clamps to the maximum unless the character has the "gain past maximum" ability;
   - on crossing an integer level, applies the `ExtraLevelGain` stat and runs talent hooks;
   - fires skill-changed.

   Reset: flag only.

4. **RNG:** none here.

5. **SP/MP:** server or SP.

6. **Sounds:** indirectly, the client skill-changed hook shows "+N SkillName" with the `UIMessage` sound for the controlled character.

7. **Quirks:** none notable.

8. **Vanilla usage:** 19 uses: `skill` (helm, mechanical, electrical, medical, weapons), `amount` (mostly 5), `targettag` (mostly `triggerer_player`).


### 10.9 GodModeAction
**File:** `EventActions/GodModeAction.cs`.

1. **Purpose:** makes tagged characters invulnerable or unkillable, or turns that off.

2. **Attributes:**

| Attribute | Type | Default |
|---|---|---|
| `Enabled` | bool | true |
| `UpdateAfflictions` | bool | false |
| `TargetTag` | Identifier | "" |

3. **Behaviour** (first Update; always finishes). For each Character target:
   - **Enabled and UpdateAfflictions:** sets `CharacterHealth.Unkillable = true`. GodMode is untouched.
     - Afflictions keep updating and showing.
     - Non-buff afflictions are refused unless the caller ignores unkillability.
     - Vitality cannot kill the character.
   - **Enabled, no UpdateAfflictions:** sets `Character.GodMode = true`. Unkillable is untouched.
     - GodMode blocks all afflictions, stun, limb severing and pressure, and fixes oxygen at 100.
   - **Disabled:** sets both Unkillable and GodMode to false.

   Reset: flag only. It does not revert the change.

4. **RNG:** none.

5. **SP/MP:** server or SP. There is no explicit network message. GodMode and Unkillable are not networked: clients keep their own (false) values; the effect exists only on the server, which is authoritative for health (derived).

6. **Sounds:** none.

7. **Quirks:** enabling with one mode never clears the other mode.

8. **Vanilla usage:** 31 uses: `targettag`; `enabled` (true 16 / false 13; two uses rely on the default true); `updateafflictions="true"` 5 times.


### 10.10 LayerAction
**File:** `EventActions/LayerAction.cs`. Helpers: `Map/Submarine.cs` (`LayerExists` ~l.1286, `SetLayerEnabled` ~l.1296), `TagAction.SubmarineTypeMatches`.

1. **Purpose:** enables or disables a named entity layer in loaded submarines. It can also make the layer shake or accelerate.

2. **Attributes:**

| Attribute | Type | Default | Meaning |
|---|---|---|---|
| `Layer` | Identifier | "" | |
| `Enabled` | bool | false | |
| `ShakeAmount` | float | 0 | |
| `Acceleration` | Vector2 | "0,0" | |
| `SubmarineType` | TagAction.SubType (flags) | Any | `Any=0, Player=1, Outpost=2, Wreck=4, BeaconStation=8, AIControlled=16, Ruin=32`; `Enemy` is an alias of AIControlled. |
| `ContinueIfNotFound` | bool | true | |

   SubmarineType matching:
   - Player: Player-type subs, but not the respawn shuttle.
   - Outpost: Outpost or OutpostModule.
   - Wreck, BeaconStation, AIControlled, Ruin: their respective sub types.
   - Any: everything, including null.

3. **Behaviour.** Each Update:
   - For every loaded submarine whose type matches, if `LayerExists(Layer)` is true:
     - Disable or enable every map entity of that sub whose layer equals Layer (`SetDisabled(!Enabled)`).
     - If shake = 0 and acceleration ≈ 0: remove the layer's motion modifier.
     - Otherwise update or create it. A new modifier caches the sub's entities on that layer, with offset, position and velocity at zero.
     - The server sends a "set layer enabled" entity event for the submarine (layer, enabled, shake, acceleration).
   - It finishes if ContinueIfNotFound is set, or if at least one sub "had" the layer. Otherwise it retries next frame.
   - Motion (in `Submarine.Update`, outside editors), each frame:
     - velocity += acceleration·dt;
     - position += velocity·dt;
     - a shake offset is drawn as two Unsynced `Range(−shake, shake)` (x, then y);
     - the rounded total is applied as an integer pixel delta to the cached entities.
   - Reset: flag only.

4. **RNG:** none in the action. The per-frame shake draws are Unsynced and local per machine.

5. **SP/MP:** server or SP. Clients get the entity event.

6. **Sounds:** none.

7. **Quirks:**
   - `LayerExists` returns true when *any* map entity belongs to that sub **or** *any* entity anywhere is on that layer. In practice it is almost always true, so `ContinueIfNotFound=false` only blocks when no loaded sub matches the type.
   - The attribute's documentation mentions the special layer name "All", but the code has **no** handling for it. Only entities whose layer is literally "All" are affected.

8. **Vanilla usage:** 61 uses: `layer` (encounters, crawler_nest, mudraptor_nest, portaldevice…) and `enabled` (59 true, 2 false). SubmarineType, shake and acceleration are never used.


### 10.11 MoneyAction
**File:** `EventActions/MoneyAction.cs`. Helpers: `GameSession/Data/Wallet.cs`; `CampaignMode.GetWallet`; server `MultiPlayerCampaign.GetWallet`.

1. **Purpose:** gives money to, or takes it from, the campaign bank or a specific player's wallet.

2. **Attributes:**

| Attribute | Type | Default | Meaning |
|---|---|---|---|
| `Amount` | int | 0 | May be negative. |
| `TargetTag` | Identifier | "" | |

3. **Behaviour** (first Update; always finishes). Only in a campaign; otherwise it just finishes.
   - **Server:**
     - TargetTag empty: `Bank.Give(Amount)`.
     - TargetTag set: scan `GetTargets` in order and take the **first** Character that is some connected client's character. That client's wallet (its character's personal wallet) gets `Give(Amount)`. If nobody matches (bots, unconnected), nobody gets money.
   - **Single-player:** `TargetTag` is ignored; the campaign wallet (the bank) gets `Give(Amount)`.
   - `Give` adds, then clamps the balance to `[0, MaxMoney = int.MaxValue/2]`. Negative amounts therefore cannot go below 0.
   - The change raises the wallet-changed transaction. The server queues it for sync. The client raises `OnMoneyChanged` for UI refreshes.
   - An analytics money event is logged in campaign whether or not a wallet was found.
   - Reset: flag only.

4. **RNG:** none.

5. **SP/MP:** as above. Sync is through the normal wallet transaction sync.

6. **Sounds:** none found.

7. **Quirks:**
   - Only one tagged player is paid even if several match.
   - The debug string mislabels the action as SetDataAction (cosmetic).

8. **Vanilla usage:** 56 uses: `amount` (±250…4000, also −5); `targettag` 12 times (traitor, triggerer_player, player, anytraitor, victim).


### 10.12 ModifyLocationAction
**File:** `EventActions/ModifyLocationAction.cs`. Helpers: `Map/Map/Location.cs` (`ChangeType` ~l.1283, `ForceName` ~l.2120, `ResetKilledCharacters`, `ResetHireableCharacters`, `ClearMissions`, `LocationTypeChangesBlocked`). Client handler: `BarotraumaClient/ClientSource/Events/EventManager.cs` (~l.763).

1. **Purpose:** changes a campaign location's faction(s), type or name, and can reset its killed list or missions.

2. **Attributes:**

| Attribute | Type | Default | Meaning |
|---|---|---|---|
| `TargetLocation` | enum | Default | `Default` = current location; `MissionStartLocation` = ParentMission location 0, else current; `MissionEndLocation` = ParentMission location 1, else current; `LocationType` = first map location (map order) whose type identifier equals `TargetLocationType`. |
| `Faction` | Identifier | "" | |
| `SecondaryFaction` | Identifier | "" | |
| `ResetKilledCharacters` | bool | false | |
| `Type` | Identifier | "" | |
| `TargetLocationType` | Identifier | "" | |
| `Name` | Identifier | "" | |
| `ClearMissions` | bool | false | |

3. **Behaviour** (first Update; always finishes). Only in campaign. If the location is null, nothing changes.
   - **Faction:** looked up with the campaign's exact-identifier lookup. Not found: content error. Found:
     - "faction changed" = differs from the current one;
     - `PreviousFaction` ← current;
     - set the new faction.
   - **SecondaryFaction:** the same, without PreviousFaction.
   - **Type:**
     - Not found: content error.
     - Found but the location blocks type changes (its own flag, its type's flag, or an available mission that blocks): nothing happens.
     - Otherwise ChangeType with a network event. ChangeType does the following:
       - Returns if the type is the same.
       - Recomputes the display name using the type's name formats and forced name.
       - Reassigns factions from the type. For an empty node becoming an outpost, random factions are drawn Unsynced if missing, and plugins may supply candidates. Otherwise factions not dictated by the type are nulled.
       - Sets population to unknown (−1).
       - Unlocks initial missions (Unsynced RNG) unless the location is critically radiated.
       - Revalidates all missions' destinations.
       - Recreates stores; if a round is running, this is deferred to the round's end.
       - Resets hires (not on clients).
       - Server: sends MODIFYLOCATION to all clients, and a crew-state update if mid-round at the current location.
   - **Name:** `ForceName`: clear the raw name, store the name identifier, and set the display name to the text for that key, falling back to the identifier string.
   - **ResetKilledCharacters:** clear the killed list and mark it reset this round.
   - **Hires:** if a faction changed and the type did not, reset hireable characters (not on MP clients).
   - **ClearMissions:** empty both the available and the selected mission lists.
   - **Server:** send MODIFYLOCATION to every connected client. If hires were reset at the current location in an MP campaign, also send the crew state without notification.

   Reset: flag only.

4. **RNG:** only inside ChangeType (Unsynced).

5. **SP/MP: MODIFYLOCATION wire format**
   - Bytes: `EVENTACTION`, `7`, `UInt16` location index in `Map.Locations`, Identifier type, Identifier faction (empty if none), Identifier secondary faction (empty if none). Sent reliable.
   - The client handler:
     - range-checks the index;
     - looks up the type (on failure: error, then still calls ChangeType with null, which logs an error and returns);
     - calls `ChangeType` (no-op if same);
     - sets both factions from the identifiers (empty gives null).
   - **The name, killed-list reset and mission clearing are not sent.**

6. **Sounds:** none.

7. **Quirks:**
   - On a type change the server sends MODIFYLOCATION **twice**: once from ChangeType and once at the end of the action.
   - With `TargetLocation=Default`/Mission* and no ParentMission, the current location is used (not the triggering mission).
   - The `LocationType` target can yield null, which is silently ignored.
   - Error paths dereference ParentEvent, which crashes for mission-owned actions.

8. **Vanilla usage:** 1 use: `faction="Clowns"` `name="location.clownhaven"`.


### 10.13 NPCChangeTeamAction
**File:** `EventActions/NPCChangeTeamAction.cs`. Helpers: `Character.SetOriginalTeamAndChangeTeam` / `UpdateTeam` / `ChangeTeam` (`Characters/Character.cs` ~l.326–420), `CrewManager.AddCharacter`/`RemoveCharacter`.

1. **Purpose:** moves NPCs to another team and optionally adds them to, or removes them from, the player crew.

2. **Attributes:**

| Attribute | Type | Default |
|---|---|---|
| `NPCTag` | Identifier | "" |
| `TeamID` | CharacterTeamType | None |
| `AddToCrew` | bool | false |
| `RemoveFromCrew` | bool | false |

   **Legacy aliases:** the constructor overrides TeamID with `teamtag` if present, else `team` if present, else keeps `teamid`. Values parse as case-insensitive enum names or integers: `teamtag="3"` → FriendlyNPC, `"1"` → Team1. An undefined numeric value gives a content error.

3. **Behaviour** (first Update; always finishes). `isPlayerTeam` = TeamID is Team1 or Team2. For each Character target that is not dead and not removed:
   - Replace its "original" team change with a Base-priority change to TeamID and process immediately. The team actually changes only if no higher-priority (Willful/Absolute) team change is active.
   - On an actual change (`ChangeTeam`):
     - Records the original team.
     - If not an MP client and the character has human AI: gives it a Dismissal order at the highest manual priority.
     - Server: team-change entity event.
     - If the winning change is "aggressive", a fightintruders order is given.
   - Every item in `npc.Inventory.AllItems` with an IdCard: set the card's team to TeamID. If isPlayerTeam, also clear the card's submarine-specific id (0).
   - If a CrewManager exists:
     - **AddToCrew and isPlayerTeam:** requires Info (otherwise a warning). Marks start items as given, then adds to the crew (change item teams, network event).
     - **Else if RemoveFromCrew and the NPC's current team is Team1/Team2** (checked *after* the change): requires Info. Marks start items as given, then removes from the crew (remove info, change item teams, network event).

   Reset: flag only. The team change is not reverted.

4. **RNG:** none.

5. **SP/MP:** server or SP.

6. **Sounds:** none.

7. **Quirks:**
   - RemoveFromCrew works only when the resulting team is still Team1/Team2. Moving someone to FriendlyNPC with RemoveFromCrew does **not** remove them.
   - An NPC without an inventory crashes the action (null inventory).

8. **Vanilla usage:** 61 uses: `npctag`; `teamid` 31 (Team1 23, Team2 7, FriendlyNPC 1); legacy `teamtag` 30 (numeric "3" and "1"); `addtocrew` 33; `removefromcrew` 20.


### 10.14 NPCFollowAction
**File:** `EventActions/NPCFollowAction.cs`. Helper: `AIObjectiveGoTo.cs`.

1. **Purpose:** makes NPCs follow a tagged entity (persistent GoTo), or stops that.

2. **Attributes:**

| Attribute | Type | Default | Meaning |
|---|---|---|---|
| `NPCTag` | Identifier | "" | |
| `TargetTag` | Identifier | "" | |
| `Follow` | bool | true | |
| `ForceWalk` | bool | false | |
| `MaxTargets` | int | −1 | |
| `AbandonOnReset` | bool | true | |
| `Priority` | float | 90 | Clamped to [60, 100] in the setter. |
| `RandomizeTarget` | bool | false | |
| `FaceTargetTag` | Identifier | "" | |

3. **Behaviour:**
   - candidates = a copy of `GetTargets(TargetTag)`. If empty, it returns **without finishing** and retries every frame.
   - the chosen targets = all candidates if RandomizeTarget, otherwise only the first.
   - The face target is the first entity of FaceTargetTag (if set).
   - the affected-NPC list is a lazy filter of `GetTargets(NPCTag)` to Characters. A counter starts at 0.
   - For each NPC that is not removed and has human AI (others do not count):
     - **Follow:**
       - Target = targets[0]. With RandomizeTarget it comes from a pool: when the pool is empty, refill it with the non-removed targets ordered by an Unsynced random key per element, then pop the front. If still empty, skip the NPC without counting it.
       - Add a GoTo(target, repeat) with override priority = Priority, follow-order flag, force-walk-permanently = ForceWalk, face-override = face target.
       - That GoTo replaces every existing GoTo in the top-level list, including NPCWaitAction's.
       - Set the wait timer to 0.
     - **Not Follow:** abandon every GoTo in the top-level `Objectives` list whose target is in the chosen targets. Without RandomizeTarget that is only the first tagged entity.
     - counter++. If MaxTargets > −1 and counter ≥ MaxTargets, stop.
   - Finishes.
   - **Reset:** if the affected-NPC list is set, the chosen targets is non-empty, and AbandonOnReset:
     - For each NPC from the lazy list that is not removed and has human AI, abandon the **active-subtree** GoTos whose target is in the chosen targets.
     - Clear the chosen targets and the affected-NPC list.
     - Always clears the flag.

4. **RNG:** with RandomizeTarget, one Unsynced `Range(0,1)` per non-removed target at each pool refill, in target-list order.

5. **SP/MP:** server or SP.

6. **Sounds:** none.

7. **Quirks:**
   - Reset only sees *active* GoTos, so a follow GoTo that is currently overshadowed survives.
   - Reset also runs for `Follow=false` actions (harmless).
   - Waits for the target to exist.

8. **Vanilla usage:** 160 uses: `npctag`, `targettag` (mostly `triggerer_player`), `follow` (true 82 / false 78), `Priority` 13 times (100 or 90), `maxtargets` 4, `AbandonOnReset="false"` 6, `forcewalk` 2. RandomizeTarget and FaceTargetTag are unused.


### 10.15 NPCOperateItemAction
**File:** `EventActions/NPCOperateItemAction.cs`. Helper: `AIObjectiveOperateItem.cs`.

1. **Purpose:** makes NPCs operate (or select) a tagged item, or stop operating it.

2. **Attributes:**

| Attribute | Type | Default | Meaning |
|---|---|---|---|
| `NPCTag` | Identifier | "" | |
| `TargetTag` | Identifier | "" | |
| `ItemComponentName` | Identifier | "Controller" | Component class name, e.g. Controller, Reactor, Fabricator. |
| `OrderOption` | Identifier | "" | |
| `RequireEquip` | bool | false | |
| `Operate` | bool | true | |
| `MaxTargets` | int | −1 | |
| `Priority` | float | 100 | Clamped to [60, 100]. |
| `AbandonOnReset` | bool | true | |

3. **Behaviour:**
   - Candidates = Items in `GetTargets(TargetTag)`.
   - "Free" = candidates whose Controller component has no user. Items without a Controller count as free.
   - Target = a random free item if any, else a random candidate. One Unsynced draw. If none, return **without finishing** (retry every frame).
   - NPC list = Characters of `GetTargets(NPCTag)`, copied eagerly. All NPCs use the **same** item.
   - For each NPC that is not removed and has human AI (others do not count):
     - **Operate:**
       - Component = the item's first component whose name equals ItemComponentName (case-insensitive). Missing: a warning, but it still counts.
       - Otherwise add an operate objective (component, option, requireEquip) with override priority. It replaces an existing duplicate (same option and component).
       - Wait timer 0.
       - Then **remove every GoTo objective** from the top-level list outright. This includes follow and wait GoTos.
     - **Not Operate:** abandon top-level operate objectives whose component's item is the target.
     - Count; MaxTargets cap as in NPCFollowAction.
   - Finishes.
   - **Reset:** if the NPC list and target are set and AbandonOnReset: abandon **active-subtree** operate objectives on the target item; clear both. Always clears the flag.

4. **RNG:** one Unsynced `Next(count)` for the target item, per execution.

5. **SP/MP:** server or SP.

6. **Sounds:** none directly.

7. **Quirks:**
   - Reset only sees active objectives.
   - `Operate=false` re-picks a random item, which may differ from the one being operated.

8. **Vanilla usage:** 11 uses: `npctag`, `targettag` (chairs, beds, vending machine…), `itemcomponentname`/`ItemComponentName` 7 (controller, Fabricator), `operate` 11 (true), `Priority="70"` once.


### 10.16 NPCWaitAction
**File:** `EventActions/NPCWaitAction.cs`.

1. **Purpose:** makes NPCs stand and wait in their current hull, or stops that.

2. **Attributes:**

| Attribute | Type | Default | Meaning |
|---|---|---|---|
| `NPCTag` | Identifier | "" | |
| `Wait` | bool | true | |
| `AbandonOnReset` | bool | true | |
| `Priority` | float | 90 | Clamped to [60, 100]. |

3. **Behaviour** (first Update; always finishes). the affected-NPC list is a lazy filter of `GetTargets(NPCTag)` to Characters. For each NPC that is not removed and has human AI:
   - **Wait:** add a GoTo whose target is the NPC's hull (current hull, else the ragdoll's hull), or the NPC itself if it has none. Settings:
     - repeat;
     - do not face the target on completion;
     - override priority = Priority;
     - source action = this;
     - wait-order flag;
     - close-enough distance 100.

     This replaces every existing GoTo (including follow GoTos). Wait timer 0.
   - **Not Wait:** abandon every GoTo in the **top-level** list whose source action belongs to **this event instance**. That means any NPCWaitAction of the same event.
   - **Reset:** if the affected-NPC list is set and AbandonOnReset, apply the same "abandon GoTos sourced from this event" to each NPC from the lazy list that is not removed and has human AI. Clear the affected-NPC list and the flag.
   - Unlike the other NPC actions, this reset uses the top-level list, not only active objectives.

4. **RNG:** none.

5. **SP/MP:** server or SP.

6. **Sounds:** none.

7. **Quirks:** the wait target is fixed at execution time; it does not follow the NPC.

8. **Vanilla usage:** 140 uses: `npctag`, `wait` (true 108 / false 32), `Priority="100"` 6, `AbandonOnReset="false"` 6.


### 10.17 PersistentTagCharacterAction
**File:** `EventActions/PersistentTagCharacterAction.cs`. Consumers: `TagAction` criterion `persistenttag:<tag>` (~l.257); `CharacterInfo.GetIdentifier` (`CharacterInfo.cs` ~l.1208); `CampaignMetadata`.

1. **Purpose:** stores or removes a per-character tag in the campaign metadata, so it persists in the save.

2. **Attributes:**

| Attribute | Type | Default |
|---|---|---|
| `Identifier` | Identifier | "" |
| `TargetTag` | Identifier | "" |
| `Remove` | bool | false |

3. **Behaviour** (first Update; always finishes). Only in campaign.
   - If there are no Character targets: a warning, then finish.
   - For each Character, compute the key `charactertag_<id>_<Identifier>`.
     - `<id>` is a signed 32-bit integer in decimal.
     - It is a deterministic string hash (the "StringToInt" djb-style pair hash) of the character's **current Name** concatenated with the head preset's tags sorted ordinally.
     - That hash is XOR'd with hairIndex<<12, beardIndex<<18, moustacheIndex<<24 and faceAttachmentIndex<<30.
     - It is then XOR'd with StringToInt(job identifier) if the character has a job.
   - Set: store the boolean `true` under the key. Remove: delete the key if present.
   - TagAction `persistenttag:X` matches characters whose key reads as boolean true.

   Reset: flag only.

4. **RNG:** none.

5. **SP/MP:** server or SP. No network message (clients do not need it).

6. **Sounds:** none.

7. **Quirks:**
   - Uses the current Name, not OriginalName: renaming breaks the link.
   - A character with null Info crashes the action.
   - The key format and value type are **save-format-critical**.

8. **Vanilla usage:** 0.


### 10.18 RemoveItemAction
**File:** `EventActions/RemoveItemAction.cs`.

1. **Purpose:** deletes tagged items, items from tagged characters' inventories, or the contents of tagged containers.

2. **Attributes:**

| Attribute | Type | Default | Meaning |
|---|---|---|---|
| `TargetTag` | Identifier | "" | |
| `ItemIdentifiers` | string | "" | Comma list. Legacy fallbacks if empty: `itemidentifier`, then `identifier`. |
| `ItemTags` | string | "" | Comma list. Legacy fallback if empty: `tag`. |
| `Amount` | int | 1 | Maximum total removed. |
| `RemoveContainedItems` | bool | false | |

3. **Behaviour:**
   - **Validity check:** if no target is a character with an inventory, or an item, it returns **without finishing** and retries every frame.
   - The counter of removed items is shared across all targets.
   - **Character target:** repeat while the count < Amount:
     - Find the first inventory item (top-level slots first, then recursively into containers) that is not already chosen, has any of ItemTags (if given), and has an identifier in ItemIdentifiers (if given).
     - Queue it for removal. Stop when nothing is found.
   - **Item target:** if it passes the tag and identifier filters:
     - With RemoveContainedItems: queue its contained items one by one, stopping at Amount. **The contained items are not filtered.**
     - Otherwise queue the item itself.
     - Reaching Amount stops the whole target loop.
   - Removal is deferred to the entity spawner's remove queue.
   - Finishes.

   Reset: flag only.

4. **RNG:** none.

5. **SP/MP:** server or SP. Removal syncs through the spawner.

6. **Sounds:** none.

7. **Quirks:**
   - Blocks the event until a valid target exists.
   - The filters apply to the container, not to its contents, when RemoveContainedItems is set.
   - RemoveContainedItems is ignored for character targets.

8. **Vanilla usage:** 38 uses (26 inside OnRoundEndAction): `targettag`; `amount`/`Amount` 13 times (2…100); legacy `itemidentifier` 4 times (including a comma list); `itemidentifiers` twice.


### 10.19 ReputationAction
**File:** `EventActions/ReputationAction.cs`. Helper: `GameSession/Data/Reputation.cs`.

1. **Purpose:** adds reputation with a faction, or with the current location's faction.

2. **Attributes:**

| Attribute | Type | Default | Meaning |
|---|---|---|---|
| `Increase` | float | 0 | |
| `Min` | float | float.MinValue | |
| `Max` | float | float.MaxValue | |
| `Identifier` | Identifier | "" | Faction identifier. |
| `TargetType` | enum | None | `None, Location, Faction`. |

3. **Behaviour** (first Update; always finishes). Only in campaign.
   - **Faction:** exact faction lookup by identifier. The "location" keyword is not supported. Not found: content error.
   - **Location:** the current map location's faction reputation. A null faction does nothing.
   - **None:** content error.
   - **Modify:**
     - `AddReputation(Increase)` with no per-round cap.
     - The change is multiplied by the crew talent multiplier: `(1 + max crew ReputationGain or Loss stat) × (1 + max saved stat for this faction)`.
     - The result is clamped to the faction's [MinReputation, MaxReputation] and stored in metadata key `reputation.faction.<id>`.
     - Then: if value < Min, set it to Min; else if value > Max, set it to Max.

   Reset: flag only.

4. **RNG:** none.

5. **SP/MP:** server or SP. Faction reputation values are written in the MP campaign state sync.

6. **Sounds:** on the client/SP, a value change whose *integer part* changes, with a controlled character present, posts a "reputationgainnotification" HUD message and plays the `UIMessage` UI sound.

7. **Quirks:** the Min/Max clamp can *raise* a reputation that was already below Min (or lower one above Max), whatever the sign of Increase.

8. **Vanilla usage:** 102 uses: `targettype` (Faction 83, Location 19), `increase` (±1…15), `identifier` (clowns, huskcult, separatists, coalition). Min and Max are unused.


### 10.20 SetPriceMultiplierAction
**File:** `EventActions/SetPriceMultiplierAction.cs`. Helper: `Location.PriceMultiplier` / `MechanicalPriceMultiplier` (each clamped to [0.1, 10]).

1. **Purpose:** changes the current location's store price multiplier or its mechanical price multiplier (repairs, shuttle restoring).

2. **Attributes:**

| Attribute | Type | Default | Values |
|---|---|---|---|
| `Multiplier` | float | 1.0 | |
| `Operation` | enum | Set | `Set, Multiply, Min, Max` |
| `TargetMultiplier` | enum | Store | `Store, Mechanical` |

3. **Behaviour** (first Update; always finishes). Only in campaign with a current location.
   - cur = the selected multiplier.
   - Set: new = M. Multiply: new = cur·M.
   - Min: new = min(M, **store** multiplier). Max: new = max(M, **store** multiplier).
   - Write new to the selected multiplier, clamped to [0.1, 10].

   Reset: flag only.

4. **RNG:** none.

5. **SP/MP:** server or SP. There is no dedicated message; it persists in the location save. Clients learn it only from the campaign state sent with the save at the end of the round (derived).

6. **Sounds:** none.

7. **Quirks:** Min and Max always compare against the store multiplier, even for the Mechanical target.

8. **Vanilla usage:** 1 use: `multiplier="0.85" operation="Multiply" targetmultiplier="Mechanical"`.


### 10.21 StatusEffectAction
**Files:** `EventActions/StatusEffectAction.cs`; `BarotraumaServer/ServerSource/Events/EventActions/StatusEffectAction.cs`. Client handler: `BarotraumaClient/ClientSource/Events/EventManager.cs` (~l.583). Helper: `StatusEffects/StatusEffect.cs` (`Apply` overloads ~l.1919/1954, `IsValidTarget` ~l.1814, `AddNearbyTargets` ~l.1641).

1. **Purpose:** runs child StatusEffects on the tagged entities.

2. **Attributes and children:**
   - `TargetTag` (Identifier, ""). No other attributes.
   - **Children:** only elements named `StatusEffect` (case-insensitive) are loaded as status effects. If the effect has a `delay` or `delaytype` attribute it becomes a delayed effect.
   - Any other child is silently ignored.
   - A `<StatusEffect>` placed directly as an event action, or as a sub-action, is a content error.
   - **Action index:** the constructor counts how many elements of the event prefab's config precede this element in document order (depth-first, root excluded). The result is the element's 0-based descendant index; it is used on the wire.

3. **Behaviour** (first Update; always finishes):
   - Targets T = `GetTargets(TargetTag)`. Loop over effects (outer), then targets (inner).
   - **If the effect's target types include `NearbyCharacters`:**
     - Collect nearby targets around the target's world position. This needs `range > 0`. It respects `onlysharedhull`.
       - All enabled, non-removed characters within the circle that pass the target filter.
       - If `NearbyItems` is also set: nearby items' property objects as well (the item plus each component).
     - Apply the effect to each collected object in turn, cast to Entity. The tagged entity itself is not targeted.
   - **Otherwise:** apply to the tagged entity itself.
     - **Item:** the multi-target apply with the item's property objects (the item and every component).
       - Interval wait applies.
       - Each object is filtered by the chosen targets/target identifiers, `targetitemcomponent`, onlyinside/onlyoutside.
       - If nothing passes and target identifiers or inside/outside flags are set, abort.
       - Required items and conditionals are checked.
       - Non-stackable duration effects refresh the existing entry instead of adding.
     - **Character, Hull, Structure:** the single-target apply.
     - **Non-serializable entities (WayPoint, Submarine):** run with a *null* property target. Positional parts still work at the entity's position: explosions, sounds, particles, spawns. Property and affliction parts skip the null.
   - **The effect's own `type` is passed as the trigger type, so any `type` value fires.**
   - The effect's `target` flags (This, Character, Parent, Contained, NearbyItems alone, UseTarget, Hull…) are **not** used to choose targets; the tagged entity is used as is. The only exception is NearbyCharacters.
   - The source entity passed to the effect is the target itself (each nearby object, for the nearby path). That entity is used for position, hull and required items.
   - **deltaTime:** the frame delta. Additive property changes and non-`setvalue` afflictions are scaled by it unless `disabledeltatime` is set. Inside OnRoundEndAction it is 1.0.
   - **Server:** after applying, sends STATUSEFFECT to every connected client: `EVENTACTION`, `2`, Identifier event prefab id, UInt16 action index, UInt16 target count, then one UInt16 entity ID per original tagged target. Sent reliable, even when the count is 0.
   - **Client handler:**
     - Resolves the IDs, skipping missing ones.
     - Finds the event prefab and walks its descendants to the index.
     - Reloads every `StatusEffect` child freshly.
     - Applies each effect directly to each received target with deltaTime **1.0**, using the same item/non-item split.
     - **No NearbyCharacters expansion** on the client.

   Reset: flag only.

4. **RNG:** whatever the effects draw (e.g. `randomCondition`, spawn spread, affliction trigger probability). These are Unsynced in StatusEffect and occur in effect × target order.

5. **SP/MP:** as above. Server-authoritative state (health, conditions) is corrected by normal sync. Client-local results (particles, sounds, explosions' visuals) come from the client re-apply.

6. **Sounds:** the effects' own `<sound>` children play on the client/SP when the effect is applied. In MP this happens through the client re-apply.

7. **Quirks:**
   - Effect deltaTime differs between server (frame delta) and client (1.0).
   - Nearby targets are not reproduced on clients.
   - In the nearby path, item components are cast to Entity and become null. With target identifiers set, null targets crash (the `IsValidTarget` name lookup). The same crash happens for WayPoint/Submarine targets when the chosen targets is set.
   - Only the `NearbyCharacters` flag triggers the nearby path; `NearbyItems` alone is ignored.

8. **Vanilla usage:** 95 actions with 103 `StatusEffect` children.
   - Child `target`: This 101, Character 1, NearbyCharacters 1 (FactionEvents, range 800, duration 10, Conditional TeamID).
   - Child `type`: OnActive once, otherwise absent.
   - The children's children include Sound/sound, Explosion, Affliction, ParticleEmitter, Remove, SpawnItem and Conditional.
   - One stray direct `<Sound>` child under StatusEffectAction (OutpostEvents.xml) is ignored by the code.


### 10.22 TeleportAction
**File:** `EventActions/TeleportAction.cs`. Helpers: `WayPoint.GetRandom` (`Map/WayPoint.cs` ~l.962), `Character.TeleportTo` (~l.5895).

1. **Purpose:** teleports tagged characters to a random spawn point in the main sub or the start outpost.

2. **Attributes:**

| Attribute | Type | Default | Meaning |
|---|---|---|---|
| `Position` | enum | MainSub | `MainSub, Outpost`. |
| `SpawnType` | SpawnType | Human | `Path=0, Human=1, Enemy=2, Cargo=4, Corpse=8, Submarine=16, ExitPoint=32, Disabled=64`. |
| `SpawnPointTag` | string | "" | |
| `TargetTag` | Identifier | "" | |

3. **Behaviour** (first Update; always finishes):
   - sub = `Submarine.MainSub`, or the level's start outpost (null if none).
   - One random waypoint is chosen from those that:
     - belong to that sub (a null sub selects waypoints without a submarine);
     - are not Disabled;
     - have a spawn type **exactly** equal;
     - carry the tag, case-insensitively, if a tag is given.
   - If none qualifies, nothing happens.
   - All Character targets are teleported to that **same** waypoint:
     - Clear hull and submarine.
     - Set the ragdoll position without interpolation.
     - Find the hull (and submarine) at the new position.
     - Reset the AI path.
   - Non-characters are ignored.

   Reset: flag only.

4. **RNG:** one Unsynced `Next(count)` over the filtered waypoints in `WayPointList` order, only when count > 0.

5. **SP/MP:** server or SP. Position is synced normally.

6. **Sounds:** none.

7. **Quirks:** none beyond the above.

8. **Vanilla usage:** 9 uses (tutorials): `targettag`, `position` (outpost 5, MainSub 4), `spawnpointtag` (traineespawn4, or "" 4 times).


### 10.23 UnhideSubmarineEncounterAction
**File:** `EventActions/UnhideSubmarineEncounterAction.cs`. Helper: `Events/Missions/SubmarineEncounterMission.cs` (`UnhideSubmarine` ~l.406).

1. **Purpose:** reveals the hidden submarine of submarine-encounter missions.

2. **Attributes:** none.

3. **Behaviour** (first Update; always finishes):
   - For every active SubmarineEncounterMission whose prefab has `ShouldSubmarineStartHidden`:
     - If its mission sub exists: move the sub to its stored spawn position.
     - Set mission State = 1 ("found"). The usual state-change processing follows: mission triggers, server state update, client progress bar and messages.
     - Clear the hidden flag.

   Reset: flag only.

4. **RNG:** none.

5. **SP/MP:** server or SP. Mission state is sent through the server's mission-state update.

6. **Sounds:** possibly mission state messages (see the mission spec).

7. **Quirks:**
   - It does not check whether the sub is still hidden. Running it again re-teleports the sub and can set State back from 2 (completed) to 1.

8. **Vanilla usage:** 0.


### 10.24 UnlockPathAction
**File:** `EventActions/UnlockPathAction.cs`. Hooks: `EventManager.StartRound` (server clears the per-round set), `GameServer.cs` ~l.1407 (late joiners). Client handler: `EventManager.cs` ~l.735.

1. **Purpose:** unlocks every locked map connection adjacent to the current location.

2. **Attributes:** none.

3. **Behaviour** (first Update; always finishes). If `GameSession.Map.CurrentLocation.Connections` exists, then for each connection in order that is locked:
   - Set `Locked = false` (this persists in the map save).
   - Add it to a static per-round set.
   - Server: send UNLOCKPATH to all clients.
   - SP: show an in-game message box with text key `pathunlockedgeneric`, icon style `UnlockPathIcon`, relative size (0.3, 0.15), minimum 512×128. The box auto-closes and is anchored top-centre.

   Reset: flag only.

4. **RNG:** none.

5. **SP/MP: UNLOCKPATH wire format**
   - Bytes: `EVENTACTION`, `4`, `UInt16` index into `Map.Connections`. Sent reliable.
   - The client range-checks, unlocks, and shows the same message box.
   - Clients joining mid-round receive one UNLOCKPATH per connection unlocked this round. The set is cleared at server round start.

6. **Sounds:** none found. The message box plays no sound of its own.

7. **Quirks:**
   - One message box per unlocked connection.
   - If nothing is locked, nothing is shown.

8. **Vanilla usage:** 18 uses (all inside `Success` branches), no attributes.


### 10.25 WaitForItemFabricatedAction
**File:** `EventActions/WaitForItemFabricatedAction.cs`. Hook: `Items/Components/Machines/Fabricator.cs` (`OnItemFabricated`, invoked from the spawn callback ~l.573).

1. **Purpose:** waits until N matching items have been fabricated, optionally by tagged characters.

2. **Attributes:**

| Attribute | Type | Default | Meaning |
|---|---|---|---|
| `CharacterTag` | Identifier | "" | |
| `ItemIdentifier` | Identifier | "" | |
| `ItemTag` | Identifier | "" | |
| `Amount` | int | 1 | |
| `ApplyTagToItem` | Identifier | "" | |

   If both ItemTag and ItemIdentifier are empty: content error.

3. **Behaviour:**
   - **Subscription:** the constructor subscribes to the fabricated callback of every fabricator that exists in `Item.ItemList` **when the event instance is created**. It never unsubscribes; the callback is cleared only when the fabricator is removed.
   - **On each fabricated item:** this happens in the spawn callback, once per spawned item, after the item is put into the user's slot.
     - Skip a null item.
     - If CharacterTag is set, the fabricating character must be in `GetTargets(CharacterTag)`. A null user fails.
     - The item matches if its prefab identifier equals ItemIdentifier, or it has the tag ItemTag (either condition suffices).
     - On a match: tag it with ApplyTagToItem (if set) through AddTarget, and increment the counter.
   - **No Update logic.** IsFinished means counter ≥ Amount. Reset sets the counter to 0.

4. **RNG:** none.

5. **SP/MP:** server or SP. Fabrication completes on the server.

6. **Sounds:** none.

7. **Quirks:**
   - Counting runs **all the time**, including before the action is reached and after the event finishes. A GoTo resets the count.
   - Fabricators created after the event instance are never observed.

8. **Vanilla usage:** 3 uses (TraitorMissions): `itemidentifier` (handcuffs, deepdiverduck, huskfigurine), `amount` (4/6/8), `charactertag="traitor"`, `ApplyTagToItem`.


### 10.26 WaitForItemUsedAction
**File:** `EventActions/WaitForItemUsedAction.cs`. Hook: `ItemComponent.OnUsed`, invoked in `Item.UseItemComponent` (`Items/Item.cs` ~l.3899) when a component's Use succeeds.

1. **Purpose:** waits until tagged items are used N times. It can then tag the item, the user and hulls.

2. **Attributes:**

| Attribute | Type | Default | Meaning |
|---|---|---|---|
| `ItemTag` | Identifier | "" | An event tag. Empty gives a content error. |
| `UserTag` | Identifier | "" | |
| `TargetItemComponent` | Identifier | "" | Component class name. |
| `ApplyTagToItem` | Identifier | "" | |
| `ApplyTagToUser` | Identifier | "" | |
| `ApplyTagToHull` | Identifier | "" | |
| `ApplyTagToLinkedHulls` | Identifier | "" | |
| `RequiredUseCount` | int | 1 | |

3. **Behaviour:**
   - **Each Update:** for each Item in `GetTargets(ItemTag)` not yet registered, register on all components (TargetItemComponent empty), or on the first component with that name. If no such component exists, it is silently skipped (logged in debug builds).
   - Registration subscribes under an id unique per action instance (event id + index + a global counter), overwriting any existing subscription with the same id.
   - **On use** (once per successful component Use, i.e. per frame for continuous use, and per registered component used):
     - The user is the using character, or the turret operator for loader-fired ammo.
     - If UserTag is set, the user must be in `GetTargets(UserTag)`.
     - Increment the use count. Below RequiredUseCount, return.
     - Otherwise:
       - Tag the item with ApplyTagToItem.
       - Tag the user (if non-null) with ApplyTagToUser.
       - Tag the item's current hull with ApplyTagToHull.
       - Tag that hull plus all hulls linked to it with ApplyTagToLinkedHulls.
       - Unregister everything and finish.
   - **Reset:** clear the flag and the count, and unregister.

4. **RNG:** none.

5. **SP/MP:** server or SP.

6. **Sounds:** none (the item's own use sounds are separate).

7. **Quirks:**
   - Items are registered only while this action is current.
   - Uses are not deduplicated per item: holding a ranged weapon or tool counts every use frame.

8. **Vanilla usage:** 9 uses: `itemtag`/`ItemTag` (bikehorn, huskcaller, partybanner, eventfigurine, blankammobox), `targetitemcomponent` (RangedWeapon 6, Holdable 2), `ApplyTagToLinkedHulls` 2, `usertag` 1, `RequiredUseCount="20"` 1.


### 10.27 MissionStateAction
**File:** `EventActions/MissionStateAction.cs`. Helper: `Events/Missions/Mission.cs` (State setter ~l.62, `ForceFailure`/`ForceRetry` ~l.204, `ShouldBeRemovedFromLocation` ~l.1305).

1. **Purpose:** sets or adds to mission states, and can force a mission to fail or to be retried.

2. **Attributes:**

| Attribute | Type | Default | Meaning |
|---|---|---|---|
| `MissionIdentifier` | Identifier | "" | A single identifier. A comma list would not match. |
| `Operation` | enum | Set | `Set, Add`. |
| `State` | int | 0 | Alias **`value`**: if a `value` attribute exists it overrides `state`. |
| `ForceFailure` | bool | false | |
| `ForceRetry` | bool | false | |

   The constructor records whether each attribute is *present* (case-insensitive): forcefailure, forceretry, and value-or-state. Only present attributes are applied.

   Warning: Add with State 0 and not ForceFailure.

3. **Behaviour** (first Update; always finishes):
   - If MissionIdentifier is set: every mission in the current `GameSession.Missions` with that prefab identifier.
   - Otherwise: the event's triggering mission, if any. Otherwise nothing.
   - Per mission:
     - If present: set ForceFailure. ForceFailure makes `Failed` true and removes the mission from its location.
     - If present: set ForceRetry. ForceRetry prevents removal even when completed or failed.
     - If state is present: Set, or Add.
   - A real State change:
     - triggers the mission's state-based trigger events;
     - server: sends the mission state update;
     - client/SP: shows the progress bar (if the prefab wants one), may show a previously hidden start message, and shows the state message;
     - raises state-changed.

   Reset: flag only.

4. **RNG:** none here.

5. **SP/MP:** the state goes through the server's mission-state sync. ForceFailure and ForceRetry have no dedicated sync; clients cannot always know them.

6. **Sounds:** possibly mission messages.

7. **Quirks:** none beyond the above.

8. **Vanilla usage:** 3 uses: `missionidentifier` 2 (abandonedoutposthusks, gotoclownhaven), `ForceFailure="true"` 1, `operation="Add"` + `value="1"` 1, `state="1"` 1.


### 10.28 CancelEventAction
**File:** `EventActions/CancelEventAction.cs`.

1. **Purpose:** ends active scripted events with a given prefab identifier (default: its own event).

2. **Attributes:** `Identifier` (Identifier, ""). If empty, the constructor sets it to the parent event's prefab identifier. With no parent event it logs an error.

3. **Behaviour** (first Update; always finishes). If an EventManager exists, then for each event in ActiveEvents whose prefab identifier matches:
   - "ActiveEvents" includes events that have already finished. Queued, not-yet-activated events are not included. Non-scripted events are skipped.
   - For every action in the event's full action tree (depth-first):
     - ConversationAction → its Reset (default: end conversations).
     - TriggerAction → its Reset.
   - Then the event's Finish():
     - sets the finished flag and raises Finished;
     - analytics;
     - clears unique name colours of every tagged, non-removed character.

   NPC objectives (Combat, Follow, Wait, Operate) are **not** reset. Reset: flag only.

4. **RNG:** none.

5. **SP/MP:** server or SP.

6. **Sounds:** none.

7. **Quirks:**
   - Cancelling one's own event takes effect immediately: the event is not updated again.
   - Already-finished events are "finished" again.
   - The cancelled event's OnRoundEndAction still runs at round end, because it stays in ActiveEvents.
   - The action tree does not include OnRoundEndAction's sub-actions.

8. **Vanilla usage:** 0.


### 10.29 SetEventStateAction (legacy name SetTraitorEventStateAction)
**Files:** `EventActions/SetEventStateAction.cs`; client `BarotraumaClient/ClientSource/Events/EventLog.cs`; server `BarotraumaServer/ServerSource/Events/EventLog.cs`, `EventManager.cs` (`ServerWriteEventState`).

1. **Purpose:** sets the event's state (Incomplete/Completed/Failed) and its event-log state.

2. **Attributes:**

| Attribute | Type | Default | Meaning |
|---|---|---|---|
| `State` | ScriptedEvent.State | Completed | `Incomplete=0, Completed=1, Failed=2`. |
| `TargetTag` | Identifier | "" | Characters whose clients receive the update. |

3. **Behaviour** (first Update). If ParentEvent is null, it returns **without finishing**.
   - Set `ParentEvent.CurrentState = State`. A change raises the state-changed callback, which traitor events use.
   - If the event log exists:
     - **SP/client:** set the log state for the event prefab id, creating the entry if missing.
     - **Server:**
       - If TargetTag is empty, the event is a TraitorEvent, and the round is not ending: use the tag `anytraitor`, so non-traitors don't see it mid-round.
       - Still empty: target all connected clients.
       - Otherwise: the owning clients of Character targets. Non-characters give a warning.
       - Set the server log state, then send EVENTLOGSTATE to each target client: `EVENTACTION`, `8`, then a net-serialized struct (EventPrefabId: Identifier, State: enum). Sent reliable.
       - The client sets its log state.
   - Finishes.

   Reset: flag only.

4. **RNG:** none.

5. **SP/MP:** as above.

6. **Sounds:** none.

7. **Quirks:** none beyond the above.

8. **Vanilla usage:**
   - `SetTraitorEventStateAction`: 77 uses (TraitorMissions), all with `state` (Completed 47, Failed 30).
   - `SetEventStateAction` under its new name: 0.


### 10.30 TriggerEventAction
**Files:** `EventActions/TriggerEventAction.cs`; `Events/EventManager.cs` (`TryTriggerEvent` ~l.360, `StartRound` queue ~l.323, `Update` ~l.1029, `Save`/`Load` ~l.1368); `Events/EventPrefab.cs` (`FindEventPrefab` ~l.199, `CreateInstance`).

1. **Purpose:** starts another event (scripted, monster, etc.) now or at the start of the next round.

2. **Attributes:**

| Attribute | Type | Default |
|---|---|---|
| `Identifier` | Identifier | "" |
| `EventTag` | Identifier | "" |
| `NextRound` | bool | false |

3. **Behaviour** (first Update; always finishes, success or not). Requires an EventManager.
   - **NextRound:**
     - Enqueue **Identifier only** (EventTag is ignored) into the next-round queue.
     - The queue is saved in the campaign save as `<eventmanager QueuedEventsForNextRound="id1,id2"/>` and loaded back.
     - At the next round start (not on MP clients), each id resolves as: prefab by identifier, else a random prefab having that id as a **tag** (Unsynced uniform pick).
     - Not found: error. Otherwise create the instance with the manager's round seed. It is dropped if the level fails its requirements, else queued.
   - **Now:**
     - With an identifier: look up the prefab; error if missing.
     - Otherwise with a tag: weighted random by `Commonness` among all prefabs having that tag (Unsynced). Error if none.
     - Neither: error.
     - The instance gets the manager's `RandomSeed`. Instance creation returns null when the scripted event's destination requirements are not met.
     - The instance goes to the `QueuedEvents` queue.
   - **Activation:** each EventManager update moves **one** queued event into ActiveEvents, after updating the existing ones. It is not initialized (no parent set; MonsterEvent's PvP disallow check is skipped). It starts updating the next frame.
   - There is no duplicate check, and the triggering mission is not passed on.

   Reset: flag only.

4. **RNG:** tag selection is Unsynced (weighted, or uniform for next-round). The event instance is seeded with `EventManager.RandomSeed`, which is the level seed hash XOR'd with the hashes of the event history.

5. **SP/MP:** server or SP.

6. **Sounds:** none.

7. **Quirks:** NextRound with only `eventtag` enqueues an empty id, which fails to resolve next round.

8. **Vanilla usage:** 246 uses: `identifier` 237, `eventtag` 9 (emptybeaconevent1..3), `nextround="true"` 1.


### 10.31 OnRoundEndAction
**Files:** `EventActions/OnRoundEndAction.cs`; `EventAction.SubactionGroup`; `ScriptedEvent` constructor (~l.88); `EventManager.TriggerOnEndRoundActions` (~l.495); `GameSession.EndRound` (~l.1312–1335).

1. **Purpose:** a container of sub-actions that run once, synchronously, when the round ends.

2. **Attributes and children:**
   - No attributes.
   - Children are any event actions, parsed as a sub-action group. A `<StatusEffect>` child is an error and skipped. A nested `OnRoundEndAction` logs an error but **is still added**.
   - It is recognized only as a **direct child of the event root** (name compare case-insensitive). There it is stored separately and is **not** part of the event's action list.
   - With several such elements, the last one wins.

3. **Behaviour:**
   - **When it fires:** in `GameSession.EndRound`, after setting "round ending" and processing all pending spawns and removals, but **before** missions are ended (so it can affect mission results):
     - The manager calls Update(1.0) once on the OnRoundEndAction of every ScriptedEvent in ActiveEvents.
     - That includes events that already finished or were cancelled. Events still queued are excluded.
     - On MP clients ActiveEvents is empty, so this is effectively server or SP only.
   - **Update:**
     - Up to 100 iterations: while the group is not finished, update its current sub-action with dt 1.0, then process the entity spawner without network events.
     - A GoTo produced by a sub-action ends the loop. It is swallowed, with no jump.
   - IsFinished is always false. Reset does nothing.
   - Its sub-actions are invisible to the event's action tree. GoTo/Label validation and CancelEventAction's reset do not see them.

4. **RNG:** that of the sub-actions.

5. **SP/MP:** server or SP.

6. **Sounds:** none.

7. **Quirks:**
   - Waiting sub-actions simply exhaust the 100 tries.
   - Placed as a nested sub-action, it never reports finished and blocks its parent group. Its Update would loop each frame.

8. **Vanilla usage:** 43 uses (35 in TraitorEvents, 8 in ScriptedEvents). Children: EventLogAction 27, RemoveItemAction 26, CheckTraitorEventStateAction 23, CheckItemAction 9, CheckDataAction 8, SetDataAction 7, EventObjectiveAction 2, CheckConditionalAction 1, CheckTraitorVoteAction 1, CountTargetsAction 1, GiveExpAction 1.


### 10.32 TutorialCompleteAction
**Files:** `EventActions/TutorialCompleteAction.cs`; `BarotraumaClient/ClientSource/GameSession/GameModes/Tutorials/Tutorial.cs` (`Complete` ~l.283).

1. **Purpose:** completes the running tutorial.

2. **Attributes:** none.

3. **Behaviour** (first Update; always finishes). Client build only, in TutorialMode, calls `Tutorial.Complete`. That starts a coroutine which:
   - waits while the pause menu is open;
   - blocks pause toggling, clears inputs and releases control;
   - waits 4 s;
   - if the tutorial's end type is Restart, or Continue with a valid next tutorial: shows a message box with text `<tutorialid>.completed` and buttons "restart"/"campaigncontinue" and "pausemenuquit", and waits for a choice;
   - runs a 3 s camera transition to the main sub and marks the tutorial completed;
   - stops the tutorial, then returns to the main menu, restarts it, or starts the next tutorial.

   Server build: no-op. Reset: flag only.

4. **RNG:** none.

5. **SP/MP:** SP only.

6. **Sounds:** none directly.

7. **Quirks:** none notable.

8. **Vanilla usage:** 6 uses (TutorialEvents), no attributes.


### 10.33 TutorialIconAction
**Files:** `EventActions/TutorialIconAction.cs`; `Tutorial.Icons`; `BarotraumaClient/ClientSource/Characters/CharacterHUD.cs` (~l.610).

1. **Purpose:** adds or removes HUD interaction icons on entities during a tutorial.

2. **Attributes:**

| Attribute | Type | Default | Meaning |
|---|---|---|---|
| `Type` | enum | Add | `Add, Remove, RemoveTarget, RemoveIcon, Clear`. |
| `TargetTag` | Identifier | "" | |
| `IconStyle` | Identifier | "" | A GUI style name, e.g. `CampaignInteractionIcon.Talk`. |

3. **Behaviour** (first Update; always finishes). Client build only, in TutorialMode. **Only if** `GetTargets(TargetTag)` has a first entity:
   - Add: append (entity, style).
   - Remove: delete entries with that entity and style.
   - RemoveTarget: delete entries with that entity.
   - RemoveIcon: delete entries with that style.
   - Clear: empty the list.

   The HUD draws every entry with the interaction-icon drawer. Reset: flag only.

4. **RNG:** none.

5. **SP/MP:** SP only.

6. **Sounds:** none.

7. **Quirks:**
   - Every type, including RemoveIcon and Clear, requires a resolvable target.
   - Vanilla's `type="clear"` lines have no targettag, so they do **nothing** per the code. **UNVERIFIED** (§14 E2): the Talk icons should then remain until the tutorial instance ends.

8. **Vanilla usage:** 10 uses: 5 Add (`targettag` instructor + `iconstyle="CampaignInteractionIcon.Talk"`), 5 `type="clear"` with no target.

### 10.34 Data check

Every attribute used on these elements in vanilla is known to the code. Legacy forms in use: `teamtag` (numeric), `itemidentifier`, the `value` alias, and the `SetTraitorEventStateAction` element name.

The only unknown content is the ignored direct `<Sound>` child of one StatusEffectAction (`Events/OutpostEvents.xml`).

There are no vanilla uses of AddScoreAction, PersistentTagCharacterAction, UnhideSubmarineEncounterAction, CancelEventAction, or SetEventStateAction under its new name.

---

## 11. UI, log and objective actions

One-shot actions. Paths: Shared = `S/`, Client = `C/`, Server = `V/` (see the header). The
event log itself is `events.md` §12; the message frame, the struct encoding and the wire values
of the event message types are `events.md` §14.2.

### 11.1 EventLogAction

Sources: Shared/Client/Server `Events/EventActions/EventLogAction.cs`, Shared `Events/ScriptedEvent.cs` (variable replacement), Shared `Traitors/TraitorEvent.cs`, Shared `Events/Missions/Mission.cs` (`ReplaceVariablesInMissionMessage`), Shared `Text/TextManager.cs` (`ConstructDescription`).

#### Attributes

| Attribute | Type | Default | Meaning |
|---|---|---|---|
| `EventIdentifier` | identifier | "" | Groups the entry. Empty → the parent event's prefab identifier. Also the group removed by `Remove`. |
| `Id` | identifier | "" | Entry id. May contain text variables (`[location2]` etc.), resolved at update time. |
| `Text` | string | "" | Literal text or a text tag. |
| `TargetTag` | identifier | "" | Characters who receive the entry (multiplayer only). |
| `SendMessage` | bool | false | Also pop up a message box. |
| `Persistent` | bool | false | Saved, survives round start. |
| `Remove` | bool | false | Delete all entries of the `EventIdentifier` group instead of adding. |
| `ShowInServerLog` | bool | **true if the parent is a `TraitorEvent`, else false** | Read by hand, not a `[Serialize]` property. |

Optional child element `Text` (name case-insensitive; the first one wins) with the attribute `tag` and `<Replace tag="[var]" value="…" color="…"/>` children.

#### Construction (only when `Remove` is false)
- An empty `Id` logs an error ("no id"). Construction continues.
- **Id becomes Id + TargetTag:** the raw string `TargetTag` is appended with no separator. For example `status` + `traitor` gives `statustraitor`. This keeps entries for different target groups separate.
- If there is no `Text` child:
  - an empty `Text` logs an error;
  - otherwise `Text` is resolved **once at load**: text lookup by that tag, falling back to the literal string.
- With a null parent event (mission context) and an empty id, building the error message fails. Instantiate catches this and the action is dropped. No vanilla or DLC data hits this case.

#### Display text (computed at update)
1. If there is a `Text` child, the text is built like a "description" element:
   - The base text comes from `tag` (lookup, fallback literal).
   - For each `Replace` child (other child names are ignored):
     - The replacement value is first asked of the event's replacement hook with the raw `value` string.
     - If that returns blank, `value` is split as a comma list and each part is looked up as text (fallback literal), joined with ", ".
     - If a `color` attribute is present, the value is wrapped as `‖color:<color>‖value‖color:end‖`. The default colour string when the attribute is present but empty is `255,255,255,255`.
     - Every occurrence of the `tag` placeholder in the base text is replaced by this value.
   - The event replacement hook (ScriptedEvent):
     - Values starting with `eventtag:<tag>` → the first target with that tag:
       - Item → item name;
       - Character → character name;
       - Hull → hull display name;
       - Submarine → sub display name;
       - other → its string form, plus a warning;
       - no target → `[target "<tag>" not found]`.
     - The value `location` → the loaded level's start location display name, or `unknown`.
     - Anything else → empty, which triggers the fallback above.
2. Variable replacement, applied to the final text and also to the id:
   - With a parent event:
     - `[location]` and `[location1]` → the session start location name;
     - `[location2]` → the session end location name;
     - empty string when missing.
     - A `TraitorEvent` also replaces `[traitor]` (traitor client name or `none`), `[target]` (display name of the first character with tag `target`, or `none`) and `[codeword]`. The code word is a random `traitor.codeword` text, chosen once per event instance and reused.
   - Without a parent event but with a parent mission (mission context), mission replacement is used. Each value is wrapped in `‖color:gui.orange‖…‖end‖`:
     - `[location1]` and `[location2]` (the mission's two locations);
     - `[destination]` (if the mission has a destination);
     - `[reward]` (reward formatted with thousands separators, invariant culture).
   - **Quirk:** in mission context the resolved entry id contains this colour markup. This is harmless because it is only an id.

#### Update
- Runs once.
- `Remove`: remove the group named by `EventIdentifier` (resolved as above).
- Otherwise: add an entry with the resolved event id, resolved id and display text.
- Then the action is finished.

Per build:
- **Single-player** (client build): `TargetTag` is ignored and the entry is always added locally (see `events.md` §12.4).
- **Server, add:**
  - If `TargetTag` is set, each target that is a Character controlled by a connected client adds that client to the recipients. Non-character targets give the warning "not a valid target". Bots are skipped silently.
  - If `TargetTag` is empty, all connected clients receive it.
  - When try-add reports a change and `ShowInServerLog` is set, the server log receives `Event "<event prefab name>" (<client log names, comma-separated>): <text>`. The client list is omitted when untargeted. The log category is `Traitors` for a traitor event, `Chat` otherwise.
- **Server, remove:** broadcast to all connected clients. If something was removed and `ShowInServerLog` is set, it logs `Event "<name>": Removed event log entries associated with "<id>".`
- **Quirk:** the resolved event identifier reads the parent event's prefab when `EventIdentifier` is empty. In mission context this would crash, so mission usages always set `EventIdentifier` (the data does).

**Finish / Reset:** finished after the single update. Reset clears the finished flag.

**Sounds:** none of its own. A `SendMessage` box is a normal InGame message box (see §11.4).

### 11.2 EventObjectiveAction (legacy element name `TutorialSegmentAction`)

Sources: Shared/Client/Server `Events/EventActions/EventObjectiveAction.cs`, Client `GameSession/ObjectiveManager.cs`, Client `GUI/HUDLayoutSettings.cs`, Shared `GameSession/GameSession.cs`.

#### Segment types (`SegmentActionType`, wire values 0..7)

| Value | Name | Effect |
|---|---|---|
| 0 | `Trigger` | Obsolete info-box segment. |
| 1 | `Add` | Add an objective. |
| 2 | `AddIfNotFound` | Add only if no active objective has the same id. |
| 3 | `Complete` | Mark completed. |
| 4 | `CompleteAndRemove` | Mark completed, then remove. |
| 5 | `Remove` | Remove. |
| 6 | `Fail` | Mark failed. |
| 7 | `FailAndRemove` | Mark failed, then remove. |

#### Attributes

| Attribute | Type | Default | Notes |
|---|---|---|---|
| `Type` | enum above | `Add` | Case-insensitive. |
| `Identifier` | identifier | "" | If empty, the attribute `id` is read instead. Also the default text tag. |
| `ObjectiveTag` | identifier | "" | Obsolete. Text tag for the objective line; overrides `Identifier` as the text tag when set. |
| `CanBeCompleted` | bool | true | Obsolete. |
| `ParentObjectiveId` | identifier | "" | Shows the objective as a child of that objective. |
| `AutoPlayVideo` | bool | false | Obsolete; `Trigger` only. |
| `TextTag` | identifier | "" | Obsolete; `Trigger` only. |
| `VideoFile` | string | "" | Obsolete; `Trigger` only. |
| `Width` | int | 450 | Obsolete; `Trigger` only. |
| `Height` | int | 80 | Obsolete; `Trigger` only. |
| `TargetTag` | identifier | "" | Multiplayer recipients. |

#### Construction errors (logged; the action is still created)
- `TextTag` set while `Type` is not `Trigger`.
- A child element named `Replace` exists (unsupported).

#### Update
Runs once, then finishes. Reset clears the finished flag.
- **Single-player:** calls the client "trigger" routine directly. `TargetTag` is ignored and everyone sees it.
- **Server:** builds `NetEventObjective` and sends `EVENTOBJECTIVE`:
  - Empty `TargetTag` → every connected client **that has a character**.
  - Otherwise → the owner client of each Character target. Non-characters and characters without a client are skipped.
  - The obsolete video and size fields are **not** sent, so clients use defaults (no autoplay, no video, 450×80).
- **`EVENTOBJECTIVE` (6)** field order: `Type` (enum 0..7), `Identifier`, `ObjectiveTag`, `TextTag`, `ParentObjectiveId`, `CanBeCompleted` (bool). The client calls the trigger routine with these values.

#### Client trigger routine
- `AddIfNotFound`: if an objective with this id is active, do nothing at all.
- `Trigger`: create an info-box segment (see the info box below).
- `Add` / `AddIfNotFound`: create an objective segment. Id = `Identifier`. Text tag = `ObjectiveTag` if set, else `Identifier`.
- New segments get `CanBeCompleted` and `ParentId = ParentObjectiveId`.
- Then:
  - add types → "trigger segment";
  - `Complete` → complete(id);
  - `Remove` → remove(id);
  - `CompleteAndRemove` → complete then remove;
  - `Fail` → fail(id);
  - `FailAndRemove` → fail then remove.

#### Objective manager (what the action needs)
Client-only static state: the list of active segments, plus one info box.

- **Objective text** = text lookup of the text tag (fallback: the raw tag), with input-binding placeholders (`[InputType.X]` style) expanded. There is no event-variable replacement.
- **Trigger segment** (non-info-box): append to the active list, then build its row.
  - There is **no duplicate check** for plain `Add`. A second `Add` with the same id creates a second row. Complete, fail and remove act on the **first** match only.
- **Row layout**
  - The list area is `HUDLayoutSettings.TutorialObjectiveListArea`:
    - x = right edge of the left health window area + padding;
    - y = bottom of the top button area + padding;
    - width up to screen width − padding;
    - height down to the top of the health-bar affliction area − padding.
  - It is a vertical layout group with spacing equal to the font line height (L).
  - Each row: a frame containing:
    - a right-anchored wrapped text block, width = row width − L (or − 2L for a child);
    - a square state indicator of size L at the left, shifted right by L for children, style `ObjectiveIndicatorIncomplete`;
    - an invisible button over the text with tooltip text `Tutorial.Objective`.
  - The button is clickable only for message-box and info-box segments:
    - a message-box segment reopens its message box;
    - an info-box segment replays its video or shows its text.
  - Rows slide in from the right edge over **1.5 s**.
  - A child is inserted right after its parent and any existing children: index = parent index + number of segments with the same parent id. The active list is reordered to match. If the index is out of range, an error is logged.
  - **Pre-completed check:** if the session is a campaign and the campaign metadata holds boolean `true` under the key = segment id, the row is immediately shown completed, without flash.
- **Complete(id):** nothing happens if there is no active segment with that id, or if it is already completed, or if `CanBeCompleted` is false.
- **Fail(id):** no `CanBeCompleted` check.
- **Mark** (complete or fail):
  - Sets `IsCompleted`.
  - Switches the indicator style to `ObjectiveIndicatorCompleted` (complete) or `MissionFailedIcon` (fail). If the indicator already has that style, nothing more happens.
  - Flashes the row with a rectangle flash, green or red, for 0.35 s.
  - Disables the button.
  - In tutorial mode it also records an analytics event; irrelevant here.
- **Remove(id):**
  - Fades the indicator, the text and the row out over 1.5 s while moving the row to the hidden position (right edge).
  - Disables the button.
  - The segment leaves the active list **only when the fade ends**. Until then `AddIfNotFound` still sees it as active (quirk).
- **Visibility:** the list is drawn only while there is at least one active segment and the campaign UI (map/store) is not open. It uses draw order −1 (behind other HUD).
- **Reset:** at round start the list is cleared and rebuilt (`ResetObjectives`). At round end the info box and video player are closed (`ResetUI`).
- **Info box** (obsolete `Trigger` only; not used by any shipped data):
  - Full-screen `GUIBackgroundBlocker`.
  - Inner frame width = Width·scale; height = (Height + 60)·scale + wrapped text height + (title height + 150·scale if a title exists).
  - Green flash.
  - Title = text lookup of the segment id with no fallback, large font, colour (253,174,0).
  - Body = formatted lookup of `TextTag`, input placeholders expanded.
  - Buttons:
    - "Video" (`GUIButtonLarge`) when not autoplaying;
    - "OK" (`GUIButtonLarge`).
  - Plays the UI sound `UIMessage`.
  - OK with autoplay → loads the video from `VideoFile`; then the segment is added to the objective list when the video stops.
  - OK without autoplay → adds the segment to the list immediately (only if its objective text is non-empty).

### 11.3 HighlightAction (legacy element name `TutorialHighlightAction`)

Sources: Shared/Client/Server `Events/EventActions/HighlightAction.cs`, Server `Items/ItemEventData.cs`, Server `Items/Item.cs` (SetHighlight write), Client `Items/Item.cs` (SetHighlight read).

#### Attributes

| Attribute | Type | Default |
|---|---|---|
| `TargetTag` | identifier | "" (entities to highlight) |
| `TargetCharacter` | identifier | "" (only players controlling these characters see it; empty = everyone) |
| `State` | bool | true |

The highlight colour is fixed **orange** (XNA `Color.Orange`, 255,165,0).

#### Update
Runs once, then finishes. Reset clears the flag.
- The target characters are resolved first, then the action is applied to each entity with `TargetTag`.
- **Single-player / client build:**
  - If `TargetCharacter` is set and the controlled character is not among its targets, nothing happens.
  - Item:
    - If its external-highlight flag already equals `State`, it is left untouched.
    - Otherwise the highlight colour is set to orange (or cleared when false) and the external-highlight flag is set to `State`.
  - Structure: sprite colour = orange when on, **white** when off. This overwrites any original structure tint (quirk). The external-highlight flag is set.
  - Character: external-highlight flag only.
- **Server:** only **items** are networked. Structures and characters are not highlighted in multiplayer at all.
  - If `TargetCharacter` is set, the recipients are the owner clients of the target characters. If none are found, no event is sent.
  - Otherwise there is no recipient restriction.
  - It creates an item entity event of type `SetHighlight` (= 11 in the item `EventType` enum). Per-client payload:
    - bool `targetedForThisClient` (true if the recipient list is empty or contains this client);
    - if targeted: bool `highlighted`;
    - if highlighted: colour as R8G8B8A8.
  - The client sets the external highlight; it sets the colour, or clears it when false.
  - The server does not change its own item state.

### 11.4 MessageBoxAction

Sources: Shared/Client/Server `Events/EventActions/MessageBoxAction.cs`, Client `GUI/GUIMessageBox.cs`, Client `GameSession/ObjectiveManager.cs`.

Enums:
- `ActionType`: `Create` (0), `ConnectObjective` (1), `Close` (2), `Clear` (3).
- `BoxStyle`: `Tutorial` (0), `Default` (1).

#### Attributes (all `[Serialize]`)

| Attribute | Type | Default |
|---|---|---|
| `Type` | ActionType | `Create` |
| `Identifier` | identifier | "" (falls back to attribute `id`) |
| `Tag` | string | "" |
| `Header` | identifier | "" |
| `Text` | identifier | "" |
| `IconStyle` | string | "" |
| `Style` | BoxStyle | `Tutorial` |
| `HideCloseButton` | bool | false |
| `TargetTag` | identifier | "" |
| `CloseOnInput` | string | "" |
| `CloseOnSelectTag` | identifier | "" |
| `CloseOnPickUpTag` | identifier | "" |
| `CloseOnEquipTag` | identifier | "" |
| `CloseOnExitRoomName` | identifier | "" |
| `CloseOnInRoomName` | identifier | "" |
| `ObjectiveTag` | identifier | "" |
| `ObjectiveCanBeCompleted` | bool | true |
| `ParentObjectiveId` | identifier | "" |

#### Update
Runs once, then finishes. Reset clears the flag.
- **Single-player:** shows locally.
- **Server:** sends `MESSAGEBOXACTION` (9).
  - With `TargetTag`: to the owner client of each target that is a Character **and is a remote player**.
  - Otherwise: to every connected client, including those without a character.
- **`MESSAGEBOXACTION` struct fields, in order:** `Type` (enum 0..3), `Identifier`, `Tag` (string), `Header`, `Text`, `IconStyle` (string), `Style` (enum 0..1), `HideCloseButton` (bool), `TargetTag`, `CloseOnInput` (string), `CloseOnSelectTag`, `CloseOnPickUpTag`, `CloseOnEquipTag`, `CloseOnExitRoomName`, `CloseOnInRoomName`, `ObjectiveTag`, `ObjectiveCanBeCompleted` (bool), `ParentObjectiveId`.
- The client runs the same "show" routine as single-player.

#### Show routine (client)

**`Create` or `ConnectObjective`:**
1. Create the box:
   - Header = text lookup of `Header`, falling back to the literal.
   - Body = text lookup of `Text` (fallback literal), with input placeholders expanded **with colour highlighting**, rendered as rich text.
   - `Style = Default`:
     - centred standard box with one button, text `OK` from the text files, which closes it;
     - the icon and close-button settings do not take effect in this branch.
   - `Style = Tutorial`:
     - message box of type Tutorial, no buttons;
     - icon from `IconStyle` (a UI style name) if non-empty;
     - a small close toggle button (style `UIToggleButton`) unless `HideCloseButton`. Its user data is `MessageBoxCloseButton` (see §11.6).
   - The box carries `Tag`. When an auto-close condition fires, the box flashes green as it closes.
2. If `ObjectiveTag` is non-empty:
   - Create a message-box objective segment. Id = `Identifier`, or `Text` if `Identifier` is empty. Objective text tag = `ObjectiveTag`. Clicking the objective re-creates this message box.
   - Set `CanBeCompleted = ObjectiveCanBeCompleted` and the parent id.
   - Trigger the segment with "connect" = (Type is `ConnectObjective`).
   - Connect mode: the new segment is appended to the active list, then the **first** active segment with that id is converted to a message-box segment and its click handler is set. No new row is built.
   - **Quirk:** the appended segment stays in the active list without a row. If no earlier segment with that id existed, the lookup finds the new row-less segment itself and dereferences its missing button, which crashes. Only one usage exists in the data.

**`Close`:** closes every open message box whose tag equals `Tag` (case-insensitive identifier).

**`Clear`:** clears the global message-box list immediately. This removes all boxes, including non-event ones, without animation.

#### Auto-close condition
Only the **first** non-empty condition applies, in this priority order. The character is the one controlled when the box was created.

| Order | Attribute | Closes when |
|---|---|---|
| 1 | `CloseOnInput` | The named `InputType` is held. Enum parse is case-insensitive; an invalid name falls through to the next condition. |
| 2 | `CloseOnSelectTag` | The character's selected item has that tag. |
| 3 | `CloseOnPickUpTag` | The inventory (recursive) contains an item with that tag. |
| 4 | `CloseOnEquipTag` | The character has an equipped item with that tag. |
| 5 | `CloseOnExitRoomName` | The character has no hull, or the hull's `RoomName` (the raw room-name text tag, e.g. `roomname.lounge`) differs. |
| 6 | `CloseOnInRoomName` | The hull's `RoomName` equals it. |

#### Tutorial / InGame box behaviour (GUIMessageBox)
- Width = 1.5 × the default width.
- Anchored top-centre.
- Slides in from below to just above the lower inventory area: y = InventoryAreaLower.Y − height − 20·scale. The opening state advances 2 per second with smooth-step easing.
- Slides out to the right on close.
- InGame boxes auto-close after 15 s unless hovered. **Tutorial boxes do not auto-close.**
- The close button also responds to the key bound to Use (or Select) when that binding is not a mouse button. Its tooltip is `Close ([InputType.X])`.
- No sound is played by the message box itself.

### 11.5 InventoryHighlightAction

Sources: Shared/Client `Events/EventActions/InventoryHighlightAction.cs`, Client `Items/Inventory.cs` (border highlight).

#### Attributes

| Attribute | Type | Default |
|---|---|---|
| `TargetTag` | identifier | "" (characters, or items with an inventory) |
| `ItemIdentifier` | identifier | "" |
| `ItemContainerIndex` | int | −1 |
| `Recursive` | bool | false |

#### Update
Runs once, then finishes. Reset clears the flag.
- **There is no server part**, so this action does nothing in multiplayer. It is single-player and tutorial only.

For each target:
- **Item:** walk its ItemContainer components in order. Highlight container i if `ItemContainerIndex == -1` or i equals the index.
  - **Quirk:** any other negative value matches nothing, despite the documented "negative = any".
- **Character:** use its inventory.

For each visual slot of the inventory (skipped if the slot UI has not been created):
- Skip slots whose highlight timer is still > 0.
- The item in the slot is "suitable" if either:
  - `ItemIdentifier` is empty and the slot is empty — **so an empty `ItemIdentifier` highlights empty slots**; or
  - the item's prefab identifier equals `ItemIdentifier`, or the item has it as a tag.
- With `Recursive`, a slot also qualifies if the item's own inventory contains a suitable item at any depth.
- Matching slots get a border highlight: orange; fade in 0.5 s, then fade out 0.5 s (linear colour lerp from transparent → orange → transparent); scale-up amount 0.1.
  - The slot highlight timer goes from 1 to 0 over the total time, so the slot is not re-highlighted while it is pulsing.

### 11.6 UIHighlightAction

Sources: Shared/Client `Events/EventActions/UIHighlightAction.cs`, Client `GUI/GUIComponent.cs` (Flash), Client `GUI/GUI.cs` (`GetAdditions`). Also the places that assign the UI user data listed below.

`ElementId` values, in order (case-insensitive parse), with where the user data is set:

| Value | Name | Set on |
|---|---|---|
| 0 | `None` | — |
| 1 | `RepairButton` | Repairable |
| 2 | `PumpSpeedSlider` | Pump |
| 3 | `PassiveSonarIndicator` | Sonar |
| 4 | `ActiveSonarIndicator` | Sonar |
| 5 | `SonarModeSwitch` | Sonar |
| 6 | `DirectionalSonarFrame` | Sonar |
| 7 | `SteeringModeSwitch` | Steering |
| 8 | `MaintainPosTickBox` | Steering |
| 9 | `AutoTempSwitch` | Reactor |
| 10 | `PowerButton` | Reactor, Pump |
| 11 | `FissionRateSlider` | Reactor |
| 12 | `TurbineOutputSlider` | Reactor |
| 13 | `DeconstructButton` | Deconstructor |
| 14 | `RechargeSpeedSlider` | PowerContainer |
| 15 | `CPRButton` | CharacterHealth |
| 16 | `CloseButton` | Reactor UI close button |
| 17 | `MessageBoxCloseButton` | Tutorial/InGame message box close button |

#### Attributes

| Attribute | Type | Default |
|---|---|---|
| `Id` | ElementId | `None` |
| `EntityIdentifier` | identifier | "" |
| `OrderCategory` | OrderCategory | `Emergency` |
| `OrderIdentifier` | identifier | "" |
| `OrderOption` | identifier | "" |
| `OrderTargetTag` | identifier | "" |
| `Bounce` | bool | true |
| `HighlightMultiple` | bool | false |

#### Update
Runs once, then finishes. Reset clears the flag.
- **No server part**: it does nothing in multiplayer.
- It searches the GUI components added to the update list in the current frame. The flash colour is orange.

Selection, by the first matching branch:
1. **`Id` ≠ None:** components whose user data equals the id.
   - If none is found among the frame's additions, it tries the topmost visible message box itself, then all descendants of that box.
2. **Else `EntityIdentifier` set:** components whose user data is an entity prefab with that identifier, or a map entity whose prefab has it.
3. **Else `OrderIdentifier` set:** uses circular flashing.
   - If `OrderTargetTag` is set, it first looks for minimap order nodes whose order has that identifier and option, and whose target entity is an item with that tag.
   - Failing that, it tries predicates in order:
     - (a) an order with identifier and option;
     - (b) an order with the identifier only;
     - (c) the `OrderCategory` value.
4. Otherwise nothing happens.

Matching rules:
- With `HighlightMultiple`, every match of the **first predicate only** is flashed. If that predicate has no match, the remaining fallbacks are **not** tried (quirk).
- Without it, the first match of the first predicate that matches anything is flashed.

Flash:
- Only flashes a component whose flash timer is ≤ 0.
- Flash duration 1.5 s, orange; circular flash for orders.
- `Bounce` is OR-ed into the component's bounce flag.
- Abyssal draws the order highlights in the command interface (`CommandWheel::highlight`); target
  nodes stand for the minimap nodes. The bounce of the nodes is not drawn.

---

---

## 12. Home & Harbor actions

The Home & Harbor DLC (`DLC/Home & Harbor/`, a content package with plugin assemblies;
installed DLC package version 1.29.5.0) registers extra action types through its plugin.
Native support is phase 8 (`docs/ARCHITECTURE.md` §8.4); until then these elements run through
the plugin fallback of §1.1 (the DLC assemblies through the code-mod layer) or, without it, are
dropped like unknown actions. The behaviour below is what a native implementation must
reproduce. Paths prefixed "DLC" are relative to `DLC/Home & Harbor/`. Registered action types
**not** described here (they belong to the future Home & Harbor outpost/economy spec, which
must cover them): `ModifyResourceAction`, `CheckResourceAction`, `ConvertNPCToDwellerAction`,
`RemoveNPCDwellerAction`, `DwellerTagAction`, `SetDwellerUnavailableAction`,
`CheckWorkstationAction`, `WaitForPlayerOwnedOutpostAction`, `OpenOutpostManagementUIAction`,
`OpenCampaignInteractionAction`, `OutpostStatusConversationAction`,
`CollectOutpostMoneyAction`, `CleanupSubmarineItemsAction`.

### 12.0 Registration, content files and shared notes

Sources: DLC `SharedSource/Plugin.cs`, Shared `Plugins/PluginData.cs`, Shared `Plugins/Services/Implementation/ImplEventActionRegistrar.cs`, Shared `Plugins/Services/Implementation/ImplGameNetwork.cs`, install `DLC/Home & Harbor/filelist.xml`, `Content/PluginInfo.xml`.

**How the actions are registered**
- `filelist.xml` (`ContentPackage name="Home & Harbor Expansion"`, `corepackage="False"`, `gameversion="1.15.40.0"`, `steamappid="3714450"`, `checksteamappownership="true"`, `requiresfreshsave="true"`) contains `<PluginInfo file="%ModDir%/Content/PluginInfo.xml"/>`.
- PluginInfo lists the client and server main assemblies per platform: `HomeAndHarborClient.dll` / `HomeAndHarborServer.dll` under `Windows|Linux|Mac/net8.0/`.
- The plugin's `Init` registers event action types through the event-action registrar. Each registration adds the type to the plugin's `EventActions` set, and `EventAction.Instantiate` falls back to that set by **exact class name**.
- Registered names (this exact spelling is the XML element name):
  - `SetOutpostOwnershipAction`
  - `OutpostCeasefireAction`
  - `CreateShortcutAction`
  - **`EnableShortcutNetworkAction`** — defined in the file `EnableShortcutsAction.cs`; the element name `EnableShortcutsAction` does not exist
  - `EnableDescendantsSpreadingAction`
  - `MissionActionExtended`
  - `ModifyResourceAction`
  - `CheckResourceAction`
  - `ConvertNPCToDwellerAction`
  - `RemoveNPCDwellerAction`
  - `DwellerTagAction`
  - `SetDwellerUnavailableAction`
  - `CheckWorkstationAction`
  - `WaitForPlayerOwnedOutpostAction`
  - `OpenOutpostManagementUIAction`
  - `OpenCampaignInteractionAction`
  - `OutpostStatusConversationAction`
  - `CollectOutpostMoneyAction`
  - `CleanupSubmarineItemsAction`
  - `CheckModuleConstructionAction`
  - `UnlockTechnologyAction`
  - `CheckTechnologyAction`
  - `DlcEndingAction`
  - `TryTriggerResourceMissionAction`
  - `DiscoverLocationAction`
  - `UnlockMissionToUnvisitedLocationAction`
  - `SetOutpostConqueredAction`
  - `CheckOutpostConqueredAction`
- Base-game types win on a name clash.

**Plugin network messages**
- Frame: `ServerPacketHeader.PLUGIN_CUSTOM`, then a uint32 plugin identifier hash, then the opcode as a ranged integer over 0..29, then the struct. Reliable.
- Broadcast means all connected clients.
- `Plugin.NetworkHeaders` order:

| Opcode | Name |
|---|---|
| 0 | UpdatePersistentOutpostData |
| 1 | RenameOutpost |
| 2 | AddOutpostModule |
| 3 | RemoveOutpostModule |
| 4 | MoveOutpostModule |
| 5 | MovePendingModule |
| 6 | CancelOutpostModuleRemoval |
| 7 | CancelOutpostModuleAddition |
| 8 | OutpostModuleChanges |
| 9 | SetOutpostOwnership |
| 10 | SwapOutpostItem |
| 11 | UpdateItemSwapStorage |
| 12 | SyncItemSwapStorage |
| 13 | SaveAndReloadLevel |
| 14 | AddDweller |
| 15 | RemoveDweller |
| 16 | AssignDwellerToWorkstation |
| 17 | SetDwellerWorkAvailability |
| 18 | MoveDwellerToCrew |
| 19 | MoveCrewToDweller |
| 20 | UpdateResources |
| 21 | OpenOutpostManagementUI |
| 22 | OpenCampaignInteraction |
| 23 | ShowOutpostMessage |
| 24 | UpdateResearch |
| 25 | SyncResearch |
| 26 | ClientSetResearch |
| 27 | UpdateShortcutsUnlocked |
| 28 | RequestCatalog |
| 29 | TriggerEnding |

**Event-related DLC content files**
- `RandomEvents` (all in `Content/Events/`):
  - `EventSets.xml`
  - `OutpostOwnerEvents.xml`
  - `DLCMainStoryEvents.xml`
  - `OutpostEvents.xml`
  - `OutpostManagerConversation.xml`
  - `MechanicConversation.xml`
  - `RandomEventsCampaign.xml`
  - `RandomEventsLinear.xml`
- Mission actions live in `Missions` `Content/Missions.xml` and `Content/MissionsPvP.xml`.
- Related data:
  - `OutpostResources` `Content/Economy/Resources.xml`, `ResourcesHappiness.xml` (mission and event triggers)
  - `EconomySettings` `Content/Economy/EconomySettings.xml`
  - `Technology` `Content/Research/Technologies.xml`, `TechnologyTree` `Content/Research/TechnologyTree.xml`, `TechnologyRecipeUnlock` `Content/Research/TechnologyRecipeUnlocks.xml`
  - `Slideshows` `Content/Slideshows.xml`
  - `PurchasableOutpostModules` `Content/Map/Outposts/OutpostModulePrefabs.xml`
  - `LocationTypes` `Content/Map/locationTypes.xml`
  - `Factions` `Content/factions.xml`
  - `NPCConversations` (13 languages)
  - DLC texts `Content/Texts/<Lang>/<Lang>DLC.xml` and `EnglishDLCFinal.xml`
- Event images in `Content/Events/`: `DLC_Endgame*.png`, `DLC_Event_pic*.png`.

**Shared notes for all DLC actions**
- The DLC actions run on the server or in single-player only.
- "No campaign" handling varies; it is listed per action. Several actions **do not finish** without a campaign: they log an error every frame and stall the event.
- `PersistentOutpostData` is per-location DLC data, created lazily by `GetPersistentOutpostData(location)`.
  - It is saved as the child element `PersistentOutpostData` of each location element; its serialisable properties become attributes.
  - Relevant properties: `IsPlayerOwned`, `HasShortcut`, `ConqueredFromFaction`, `OriginalLocationType`; resource manager; pending modules.

### 12.1 CheckModuleConstructionAction (a binary-option action)

Sources: DLC `SharedSource/Events/CheckModuleConstructionAction.cs`, Shared `Events/EventActions/BinaryOptionAction.cs`, DLC `SharedSource/Outposts/PersistentOutpostData.cs`.

**Binary-option framework** (applies to every binary-option action in §12):
- `Success` and `Failure` children; the first of each name counts, case-insensitive.
- The first update evaluates the condition. Later updates run the chosen branch.
- Finished when the condition is decided and the chosen branch is missing or finished.
- Reset resets both branches and clears the decision.

**Attributes**

| Attribute | Type | Default |
|---|---|---|
| `Identifier` | identifier | "" |
| `Category` | identifier | "" |
| `State` | `ModuleState` = `InProgress` / `InProgressOrDone` / `Done` | `InProgressOrDone` |

Construction error (logged) if both `Identifier` and `Category` are empty.

**Condition**
- No campaign → error, failure.
- Look up the persistent outpost data of the campaign's current location.
- A purchasable module prefab *matches* when `Identifier` is empty or equal to the prefab identifier, **and** `Category` is empty or equal to the prefab `Category`.
- *in progress* = any pending (queued) outpost module of that location whose prefab matches.
- *done* = the loaded level's start outpost exists and any of its placed modules maps to a matching purchasable prefab. The mapping is the first purchasable prefab whose outpost-module file path equals the placed module's file path.
  - The loaded level is not checked to be the current location.
- Result by `State`: `InProgress` → in progress; `InProgressOrDone` → either; `Done` → done.

### 12.2 CheckOutpostConqueredAction (binary option)

Sources: DLC `SharedSource/Events/CheckOutpostConqueredAction.cs`, DLC `SharedSource/Outposts/PersistentOutpostData.cs`.

No attributes.

**Condition:** no campaign → error, false. No current location → false. Otherwise the current location's `WasConquered`:
- false if `ConqueredFromFaction` is empty;
- true if the location now has no faction (abandoned after the conquest);
- otherwise true only if the current faction identifier equals `ConqueredFromFaction`.

### 12.3 CheckTechnologyAction (binary option)

Sources: DLC `SharedSource/Events/CheckTechnologyAction.cs`, DLC `SharedSource/Research/ResearchManager.cs`, DLC `SharedSource/Research/Research.cs`.

**Attribute:** `TechnologyIdentifier` (identifier, default "").

**Construction errors** (logged): the attribute is empty, or no `TechnologyPrefab` with that id exists. Technologies must therefore be loaded before events are built.

**Condition:**
- No campaign → false.
- Otherwise use the campaign's research manager, which is created empty on demand as a campaign extra field `ResearchManager`.
- Result: true if a research record for that technology exists **and is finished**.
- An empty id counts as finished.

### 12.4 CreateShortcutAction

Sources: DLC `SharedSource/Events/CreateShortcutAction.cs`, DLC `SharedSource/LocationShortcutManager.cs`, DLC `SharedSource/Outposts/PersistentOutpostData.cs`, DLC `ServerSource/ServerSource/Outposts/PersistentOutpostDataServer.cs`.

**Attribute:** `IsPlayerOwned` (bool, default true). **Unused** by the code.

**Update:**
- No campaign → error and the action **does not finish**.
- Otherwise:
  - The campaign's current location's persistent data gets `HasShortcut = true`, if it was not already.
  - If the flag changed, the server broadcasts `UpdatePersistentOutpostData`. The struct carries the location display name, the location index, `IsPlayerOwned`, `HasShortcut` and the outpost wallet balance.
  - The action finishes.

Saved through the location's `PersistentOutpostData` `HasShortcut` attribute.

### 12.5 DiscoverLocationAction

Sources: DLC `SharedSource/Events/DiscoverLocationAction.cs`, Shared `Map/Map/Map.cs` (`Discover`, `Visit`).

**Attributes**

| Attribute | Type | Default |
|---|---|---|
| `TargetLocation` | `CurrentLocation` / `StartLocation` / `EndLocation` | `EndLocation` |
| `MarkAsVisited` | bool | false |

**Update:** always finishes on its first update.
- No campaign or map → warning only.
- Target:
  - `CurrentLocation` → campaign current location;
  - `StartLocation` → the parent mission's origin location, else the mission's first location, else the loaded level's start location;
  - `EndLocation` → the parent mission's destination, else the loaded level's end location.
- If no target → warning.
- Otherwise:
  - Discover the target on the map, without talent checks.
    - Discovery adds the location to the discovered set and updates the furthest-discovered location when it lies further right.
  - If `MarkAsVisited`, visit the target with: reset steps-since-visit = yes, increment the visit count = **no**, visited remotely = yes.
    - A remote visit marks the location visited (removing fog of war) and records it as remotely visited. It does not count as an in-person visit for the highest-visited-difficulty calculation or for talents.
- No explicit network message; clients get it through the campaign save.

### 12.6 DlcEndingAction

Sources: DLC `SharedSource/Events/DlcEndingAction.cs`, DLC `SharedSource/Campaign/DlcEndingManager.cs`, DLC `ClientSource/ClientSource/Campaign/ClientDlcEndingManager.cs`, DLC `ServerSource/ServerSource/Campaign/ServerDlcEndingManager.cs`.

**Attribute:** `SlideshowPrefab` (identifier, default "").

**Update (campaign present, the normal case):**
- Gets or creates the campaign's ending manager (campaign extra field `DlcEndingManager`) and triggers the slideshow.
- The action finishes **the same update**. The event continues while the ending runs.

**Without a campaign:**
- A private manager is created once and updated from the action every frame.
- The action never finishes.
- Reset does not clear the private manager.

**Ending manager**
- Every frame it is updated through a pre-update plugin hook.
- Trigger: starts a countdown of **14 s** (transition delay).
- Server: broadcasts `TriggerEnding` with the slideshow identifier. The client handler triggers the same on its campaign's manager.
- Client-side trigger effects:
  - Start the ending music: override music type `dlcending`, override duration 30 s, refreshed every frame while the countdown runs or the ending screen is shown.
  - Hide the HUD.
  - Camera transition to the first item whose identifier or tag is `endingfocus`:
    - pan 6 s;
    - LOS fade-in;
    - end zoom 1 × UI vertical scale;
    - then wait 14 − 6 = 8 s with LOS off;
    - does not run while paused.
  - Force fade to black at speed 1/10 per second.
  - Look up the `SlideshowPrefab`. If it is missing → error, and on the client the manager's update then does nothing further. **Quirk:** in single-player this means the save/quit never happens.
- Client update order: return if there is no slideshow; refresh the music; return if paused.
- When the countdown reaches 0:
  - Client: create the ending slideshow screen. When it finishes, go to the multiplayer lobby with the "quit campaign" button disabled, or to the main menu in single-player.
  - Campaign (if any):
    - Multiplayer server: save the players first.
    - Then save-and-quit handling, refresh the session's submarine info from the current main sub, and write the save.
  - Server: end the game with transition type `EndCustom`, already saved.
  - Single-player client: end the round with no summary, unload the submarines, then show the slideshow.

### 12.7 EnableDescendantsSpreadingAction

Sources: DLC `SharedSource/Events/EnableDescendantsSpreadingAction.cs`, DLC `SharedSource/Campaign/CampaignSaveLoadHooks.cs`, Shared `Map/Map/Map.cs` (`ProgressWorld`, `GetZoneIndex`, `ChangeLocationType`).

**Attributes**

| Attribute | Type | Default |
|---|---|---|
| `Enabled` | bool | true |
| `WorldStepsPerSpreadAttempt` | int | 2 |
| `MaxDistanceFromShortcut` | int | 2 |
| `MinOutpostsPerZone` | string | `"1,2,3,4,5"` |
| `MaxOutpostsPerZone` | string | `"2,4,6,6,6"` |

**Update:**
- No campaign → error, does not finish.
- Otherwise set these campaign extra fields:
  - `DescendantsSpreadingEnabled` = Enabled;
  - `DescendantsWorldStepsPerSpreadAttempt`;
  - `DescendantsMaxDistanceFromShortcut`;
  - zone targets (below);
  - `DescendantSpreadStepCounter` = 0.
- Then finish.

**Zone targets** (`DescendantsToAdd`, int array)
- The zone count Z comes from the map generation params `DifficultyZones` (6 in vanilla `MapGenerationParameters.xml`).
- Count the existing outposts per zone: location types with an outpost whose faction is `descendants`. The zone index is `GetZoneIndex(x) − 1`, where `GetZoneIndex` = clamp(floor(x / (mapWidth / Z)) + 1, 1, Z).
- RNG: `MTRandom(StringToInt(map seed) + 0x4321)`.
- For each zone i:
  - min = the i-th comma value (trimmed, parsed), else 0; max likewise;
  - max = max(max, min);
  - target = max(0, rng.Next(min, max + 1) − existing[i]).
- Zones beyond the list get 0, so zone 6 gets 0 with the defaults.

**Spreading**
- Hooked on the world-progress plugin hook, which runs at the end of each map world step, after location type changes, stores and automatic missions, and before the step counter increments.
- Steps:
  1. Skip if spreading is disabled.
  2. Read the counter and store counter + 1. Proceed only if counter % stepsPerAttempt == 0.
  3. Missing array → warning. All zeros → return.
  4. The location type `DescendantOutpost` is required (warning if missing).
  5. Two passes: the first with empty locations only, the second also allowing conversion of existing outposts. Stop at the first success.
  6. Each pass is a breadth-first search over rings, starting from every location whose persistent data has `HasShortcut` (the data flag, not "available"). Rings go from distance 0 to `MaxDistanceFromShortcut`.
  7. Each ring is shuffled with **unsynced** RNG.
  8. For each zone index in ascending order with remaining > 0, take each ring location in that zone that is eligible:
     - not an end biome;
     - not a biome gate;
     - not the current location;
     - not the selected location;
     - type changes not blocked;
     - not already a Descendants outpost;
     - not an outpost (first pass);
     - not player-owned;
     - its zone still needs outposts.
  9. Try `map.ChangeLocationType(location → DescendantOutpost)`. On success:
     - decrement that zone's count;
     - set the location's last type-change message to `map.locationchange.descendantsestablished`, with `[name]` = `‖color:gui.yellow‖<name>‖end‖` (the client also shows a map notification);
     - set the original faction to `descendants`;
     - set times-visited to 0;
     - stop.
  10. Otherwise expand to the next ring (unvisited neighbours).
- `ResetSpreading`, called when the campaign ends:
  - Disables spreading, restores the default fields, nulls the target array and zeroes the counter.
  - Locations that will revert type and are held by `descendants` lose their faction and original faction.

**Save** (attributes on the campaign mode element, written by the DLC save hook):
- `DescendantsSpreadingEnabled`
- `DescendantsWorldStepsPerSpreadAttempt` (only if > 0)
- `DescendantsMaxDistanceFromShortcut` (only if ≥ 0)
- `DescendantsToAdd` (comma-joined, if present)

**Load:**
- Spreading enabled defaults to the value of `ShortcutsUnlocked`.
- Steps per attempt is clamped to ≥ 1; max distance to ≥ 0.
- The array is loaded only if non-empty.
- The **step counter is not saved**; it restarts at 0 after loading.
- **Quirk:** `WorldStepsPerSpreadAttempt = 0` from the action would cause a modulo by zero in the next world step. Only the load path clamps it.

### 12.8 EnableShortcutNetworkAction (file `EnableShortcutsAction.cs`)

Sources: DLC `SharedSource/Events/EnableShortcutsAction.cs`, DLC `SharedSource/LocationShortcutManager.cs`, DLC `ServerSource/ServerSource/LocationShortcutManagerServer.cs`, DLC `ClientSource/ClientSource/LocationShortcutManagerClient.cs`.

No attributes.

**Update:**
- No campaign → error, does not finish.
- Otherwise set the campaign extra field `AreShortcutsUnlocked = true`. If the value changed, the server broadcasts `UpdateShortcutsUnlocked` with a struct containing one bool (Unlocked).
- Then finish.

**Network and save**
- The server also sends `UpdateShortcutsUnlocked` to each client when they join a round.
- Saved as the attribute `ShortcutsUnlocked` on the campaign mode element.

**Shortcut availability** = the location type has an outpost, shortcuts are unlocked, and the location's `HasShortcut` is set.

(Shortcut generation at map creation uses `Rand ServerAndClient`: probability 0.66, minimum distance 200 between shortcuts in the same biome, at least 2 per biome, up to 100 attempts. Not part of the action.)

### 12.9 MissionActionExtended

Sources: DLC `SharedSource/Events/MissionActionExtended.cs`, Shared `Events/EventActions/MissionAction.cs`.

**Own attributes**

| Attribute | Type | Default |
|---|---|---|
| `RequirePlayerOwned` | bool | false |
| `RequireShortcut` | bool | false |
| `CreateShortcut` | bool | false |

**Inner MissionAction**
- It wraps a regular `MissionAction` built from the **same element**, so all `MissionAction` attributes apply: `MissionIdentifier`, `MissionTag`, `TargetLocation`, `RequiredFaction`, `AllowedBiomes`, `locationtype`, `MinLocationDistance`, `MaxLocationDistance`, `UnlockFurtherOnMap`, `MarkLocationAsDiscovered`, `CreateLocationIfNotFound`, `UnlockInitialMission`, `CreateUnlockNotification`, `DisallowBiomeGates`, `MinLevelDifficulty`/`MaxLevelDifficulty`, `MinMapPosition`/`MaxMapPosition`, `UnlockInLevelLeadingToLocation`, `ExpireAfter`.
- Update, IsFinished and Reset forward to the inner action. Reset is called without the "end conversations" argument.

**Extensions**
- A location predicate adds two filters to every candidate check in the inner location search, including the create-location fallbacks:
  - with `RequirePlayerOwned`, the location must be player-owned;
  - with `RequireShortcut`, the location's `HasShortcut` flag must be set (the flag only, not "available").
  - **Quirk:** the inner search returns the target location without any checks when `locationtype` is empty and the minimum distance is ≤ 1, so the predicate is bypassed then.
- After a mission is unlocked, with `CreateShortcut`, the **unlock location** gets `HasShortcut = true` (network event as in §12.4). When "unlock in level leading to location" is used, the unlock location is the found location, not the mission's origin.

**Quirks and RNG**
- The parent mission is not propagated to the inner action, so mission-relative targets fall back to the current location.
- The inner action's RNG is `MTRandom(event RandomSeed + StringToInt(event prefab id) + number of top-level actions already built in the event)`. It is used for weighted mission-by-tag choice and connection order.
- Clients skip it (MissionAction finishes immediately on clients).

### 12.10 OutpostCeasefireAction

Sources: DLC `SharedSource/Events/OutpostCeasefireAction.cs`, Shared `Characters/AI/HumanAIController.cs`.

**Attribute:** `Enabled` (bool, default true).

**Update:** finishes on the first update even without an outpost.
- If the loaded level has a start outpost, go through the distinct characters in its outpost-NPC table.
- Skip characters that are not on the `FriendlyNPC` team, that are dead or removed, or that are not human AI.
- Set the AI's `Ceasefire` flag to `Enabled`.
- When enabling, also rebuild the autonomous objectives and re-sort them, so that running combat objectives are dropped.

**Ceasefire effects**
- The AI treats no team as hostile.
- It is not in a hostile faction.
- It refuses to start non-retreat combat against player-team targets.
- Fleeing is still allowed. Monsters are unaffected.

**Lifetime:** not saved and not networked (AI is server-side). It ends with the round or when an action disables it.

### 12.11 SetOutpostConqueredAction

Sources: DLC `SharedSource/Events/SetOutpostConqueredAction.cs`, DLC `SharedSource/Outposts/PersistentOutpostData.cs`.

**Attribute:** `Conquered` (bool, default false).

**Update:** always finishes; no campaign → error, finish.
- If there is a current location, set its `WasConquered`:
  - true stores the current faction id, or the no-faction tag if there is none, in `ConqueredFromFaction`;
  - false clears it.
- No network message. Saved as the `ConqueredFromFaction` attribute of the location's `PersistentOutpostData`.

### 12.12 SetOutpostOwnershipAction

Sources: DLC `SharedSource/Events/SetOutpostOwnershipAction.cs`, DLC `SharedSource/Outposts/PersistentOutpostData.cs` (`SetPlayerOwned`).

**Attributes**

| Attribute | Type | Default |
|---|---|---|
| `IsPlayerOwned` | bool | true |
| `Force` | bool | false |
| `TargetLocation` | `CurrentLocation` / `MissionStartLocation` / `MissionEndLocation` | `CurrentLocation` |

**Update:**
- No campaign → error, does not finish.
- Target:
  - current location;
  - or the parent mission's location 0 / location 1, falling back to the current location.
- Calls set-player-owned with message box and network event enabled, then finishes.

**Set-player-owned** (summary; the DLC outpost spec should own the details)
- No-op if the value is unchanged.
- Without `Force`, it refuses (error) when ownership changes are not allowed: biome gate, type changes blocked, or a loaded fallback outpost.
- Updates the dweller manager and the campaign extra field `PlayerHasOwnedOutpost`.
- On claim:
  - clear the conquered state;
  - remember the previous faction;
  - set faction = none and icon colour light green;
  - remember `OriginalLocationType`;
  - change the type to `PlayerOutpost`, keeping the initial population;
  - set the outpost team;
  - complete every active "unlock path" event: run its UnlockPathActions, reset its conversations, finish it.
- On release: clear the icon override and change back to `OriginalLocationType`.
- If the loaded outpost belongs to this location: fill module categories, lock or unlock wires, make devices detachable or not, allow item selling, and make devices interactable for the player team.
- All crew AIs get their orders cleared and their autonomous objectives rebuilt.
- Client: popup `outpostclaimedpopup.title/text` or `outpostlostpopup.title/text`, with `[outpostname]`.
- Server: sends `SetOutpostOwnership`, plus `UpdateResources` (no UI notification).

### 12.13 TryTriggerResourceMissionAction (binary option)

Sources: DLC `SharedSource/Events/TryTriggerResourceMissionAction.cs`, DLC `SharedSource/Economy/Resource.cs` (`MissionTrigger`, `TryTriggerMission`), Shared `Map/Map/Location.cs` (`UnlockMissionByTag`).

**Own attributes**

| Attribute | Type | Default |
|---|---|---|
| `Direction` | `ToCurrentLocation` / `FromCurrentLocation` | `ToCurrentLocation` |
| `CreateUnlockNotification` | bool | true |

The same element is also parsed as a **MissionTrigger**, whose attributes are read by hand:

| Attribute | Default |
|---|---|
| `MissionIdentifier` | "" |
| `MissionTag` | "" |
| `Probability` | 1 (ignored here) |
| `AllowedFactions` | — |
| `AllowedPreviousFactions` | — |
| `RequireSameFactionDestinationOutpost` | false |
| `RequirePreviouslySameFactionDestinationOutpost` | false |
| `RequireDifferentFactionDestinationOutpost` | false |
| `RequireNoFactionDestinationOutpost` | false |
| `RequireHostileDestinationOutpost` | false |
| `RequireDestinationPlayerOutpost` | false |
| `MaxDistanceFromDestinationOutpost` | 1 |
| `DifficultyBasedOnFurthestExploredLevel` | false |
| `RequireEnteringLocation` | false |
| `MarkLocationAsDiscovered` | false |
| `RequireNonHostileToPlayer` | false |
| `AllowBiomeGateDestination` | true |
| `DisallowIfMissionsOfTypeInPath` | — |

MissionTrigger children:
- `Conditional`: resource requirements, which can compare against the destination via `CompareToDestinationOutpost` / `CompareFromDestinationOutpost`.
- `Generation`: attributes `resource` and `target` (`destination` or the origin by default); resource generation applied on trigger.

`[faction]` in the mission id or tag is replaced by the origin's faction id.

**Condition**
- Needs a campaign with a current location; error → false.
- The current location's persistent data must have a resource manager; error → false.
- Synchronise the resources from the loaded outpost's items.
- The nearby list:
  - all locations within `MaxDistanceFromDestinationOutpost` (excluding current);
  - shuffled with **unsynced** RNG;
  - then stably sorted by path length, so ties stay in random order.
- **`ToCurrentLocation`:** for each nearby origin with a resource manager, build a trigger bound to that origin's manager. Try to trigger with the only destination candidate = the current location. Success on the first hit.
- **`FromCurrentLocation`:** trigger from the current location's manager, with destination candidates = the nearby list.
- On success, write the resource changes back into the loaded outpost's items.

**Trigger routine (summary)**
1. Check the faction and previous-faction allow-lists.
2. Check the origin-side requirements.
3. For max distance > 0: for each candidate, in order:
   - it must match the destination rules:
     - within distance;
     - gate rule;
     - entering rule;
     - player-outpost rule;
     - non-hostile rule (neither side's faction hostile);
     - same / no / different (non-null and different) / previously-same faction rules;
     - hostile rule;
   - it must have a resource manager;
   - the first connection of the path must not carry a mission of a disallowed type;
   - destination-side requirements must pass.
4. Unlock on the forced first connection of the path:
   - the mission by id, or by tag (weighted by commonness with **unsynced** RNG);
   - level difficulty = furthest-explored difficulty if that option is set, else the origin's difficulty;
   - set the mission path;
   - network event and notification as requested.
5. Set the origin location, apply the origin and destination generations, logging them as economy log entries.
6. Server: send `UpdateResources` (with UI notification) for both outposts.

### 12.14 UnlockMissionToUnvisitedLocationAction (binary option)

Sources: DLC `SharedSource/Events/UnlockMissionToUnvisitedLocationAction.cs`, Shared `Events/EventActions/MissionAction.cs` (`UnlockMission`), Shared `Map/Map/Map.cs`.

**Attributes**

| Attribute | Type | Default |
|---|---|---|
| `MissionIdentifier` | identifier | "" |
| `MissionTag` | identifier | "" |
| `MinDistance` | int | 2 |
| `MaxDistance` | int | 4 |
| `UseShortcuts` | bool | true |
| `CreateUnlockNotification` | bool | true |

Construction error if both mission fields are empty.

**Condition:** needs a campaign and a current location (error → false).
- **Start locations:** the current location. If `UseShortcuts` and the current location's shortcut is *available*, add every other visited location whose shortcut is available.
- **Existing destinations:** the destinations of every available mission on every map location that matches (id equal, or tag contained).
- **Traversable connection:** not locked, and neither endpoint is in an end biome or is a map end location.
- **Destinations:** the union of locations within `MaxDistance` of any start location, over traversable connections. A destination is kept only if:
  - it is not visited;
  - it is not an existing destination;
  - it lies further right than at least one start location.
- **Per destination:**
  - shortest path from any start location; the current location wins ties because it is first;
  - skip if there is no path or if path length − 1 < `MinDistance`.
- **Ordering:** undiscovered destinations first, then by map x descending.
- **For each candidate:**
  - Unlock the mission at the start location on the connection to `path[1]`: by id, or by tag with **unsynced** weighted RNG; no "mark discovered"; notification as configured; network event.
  - Skip the candidate on failure.
  - On success:
    - set the mission's path to the destination;
    - set the origin to the **current** location;
    - discover `path[1]`;
    - set the parent mission of every `Success` sub-action to the unlocked mission;
    - log a debug line;
    - result true.
- No candidate succeeded → false.

### 12.15 UnlockTechnologyAction

Sources: DLC `SharedSource/Events/UnlockTechnologyAction.cs`, DLC `SharedSource/Research/ResearchManager.cs`, DLC `SharedSource/Research/Research.cs`.

**Attribute:** `TechnologyIdentifier` (identifier, default "").

**Update:** finishes on its first update.
- If there is a campaign, get or create its research manager.
- Unknown technology → error.
- Otherwise unlock it:
  - no-op if a finished record already exists;
  - else append a research record with progress = cost. A second record is appended even if an unfinished one exists (quirk).
  - Run its "finished" effect, which unlocks the technology's recipes from the recipe-unlock definitions.
  - Server: broadcast `UpdateResearch` with technology id, progress and whether it is the active research.
- Saved inside the campaign's `ResearchManager` element (`Research` children with `prefab`, `progress`, `isfinished`).

---

---

## 13. Usage survey (UI, log, objective and Home & Harbor actions)

Method: a survey script (outside the repository) of all `*.xml` under `game/Content` (vanilla) and `game/DLC/Home & Harbor/Content` (DLC). Element-name matching was case-insensitive; there were 0 parse errors. All usages spell the element names exactly as the class names. Attribute names are listed with their observed casing and counts.

| Element | Vanilla | DLC | Files |
|---|---|---|---|
| EventLogAction | 273 | 79 | TraitorEvents 273; DLC: DLCMainStoryEvents 61, Missions.xml 15 (mission `ActionsOnSuccess`), OutpostOwnerEvents 3 |
| EventObjectiveAction | 473 | 0 | TraitorEvents 253, TutorialEvents 185, CampaignTutorialEvents 35 |
| TutorialSegmentAction | 0 | 0 | — |
| HighlightAction | 6 | 20 | TraitorEvents 6; DLCMainStoryEvents 20 |
| TutorialHighlightAction | 88 | 0 | TutorialEvents |
| InventoryHighlightAction | 51 | 0 | TutorialEvents |
| MessageBoxAction | 217 | 7 | TutorialEvents 216, CampaignTutorialEvents 1; DLC: OutpostOwnerEvents 4, DLCMainStoryEvents 3 |
| UIHighlightAction | 46 | 0 | TutorialEvents 39, CampaignTutorialEvents 7 |
| CheckModuleConstructionAction | 0 | 4 | OutpostOwnerEvents |
| CheckOutpostConqueredAction | 0 | 1 | OutpostOwnerEvents |
| CheckTechnologyAction | 0 | 11 | OutpostEvents 5, OutpostOwnerEvents 3, DLCMainStoryEvents 2, OutpostManagerConversation 1 |
| CreateShortcutAction | 0 | 9 | DLCMainStoryEvents 7, OutpostOwnerEvents 2 |
| DiscoverLocationAction | 0 | 1 | Missions.xml (`ActionsOnSuccess`) |
| DlcEndingAction | 0 | 5 | DLCMainStoryEvents |
| EnableDescendantsSpreadingAction | 0 | 11 | DLCMainStoryEvents 10, OutpostOwnerEvents 1 (all without attributes) |
| EnableShortcutNetworkAction | 0 | 8 | DLCMainStoryEvents 7, OutpostOwnerEvents 1 (no attributes) |
| MissionActionExtended | 0 | 3 | DLCMainStoryEvents |
| OutpostCeasefireAction | 0 | 2 | OutpostOwnerEvents |
| SetOutpostConqueredAction | 0 | 2 | OutpostOwnerEvents |
| SetOutpostOwnershipAction | 0 | 7 | OutpostOwnerEvents 4, Missions.xml 3 (`ActionsOnFailure`) |
| TryTriggerResourceMissionAction | 0 | 8 | OutpostManagerConversation |
| UnlockMissionToUnvisitedLocationAction | 0 | 1 | OutpostManagerConversation |
| UnlockTechnologyAction | 0 | 2 | OutpostOwnerEvents |

**Attributes actually used**

- **EventLogAction**
  - `id` 345 (top values: status, initialinfo, failure, result, success, progress, …)
  - `text` 309
  - `targettag` 226 (traitor 121, nontraitor 60, anytraitor 36, secondarytraitor 5, knowsweapon 3, knowsvictim 1)
  - `EventIdentifier` 76 (lostnetwork1_goto 63, outpostmanagerconversation 13)
  - `Persistent` 69 (true 56, false 13)
  - `SendMessage` 15 (true)
  - `Remove` 7 (true; all `EventIdentifier="lostnetwork1_goto"` with no id)
  - Child `<Text>` 36 times. `Replace` values seen: `eventtag:victim` with `color="gui.orange"`, and numeric literals.
  - The mission usages in DLC `Missions.xml` set `EventIdentifier` explicitly. Their ids contain `[location1]`/`[location2]`.
  - `ShowInServerLog` is never used.
- **EventObjectiveAction**
  - `type` 473: add 169, complete 157, remove 66+9, completeandremove 48, addifnotfound 11, fail 5+4, FailAndRemove 3, Add 1 (mixed case). `Trigger` is never used.
  - `id` 296, `identifier` 177
  - `targettag` 253
  - `ParentObjectiveId` 54
  - `objectivetag` 7
  - `canbecompleted` 2 (false)
  - Video, size and `TextTag` attributes are never used.
- **HighlightAction:** `TargetTag`/`targettag` 26, `State`/`state` 23 (false 13, true 10), `targetcharacter` 3. `TutorialHighlightAction`: `targettag` 88 (37 distinct), `state` 47 (false 46).
- **InventoryHighlightAction:** `targettag` 51, `itemidentifier` 51, `itemcontainerindex` 3 (1, 1, 0). `Recursive` is never used.
- **MessageBoxAction**
  - `tag` 193
  - `text`/`Text` 126
  - `iconstyle`/`IconStyle` 123 (`GUINotificationButton` 108; DLC: `UnlockPathIcon`, `CoalitionIcon`, `SeparatistIcon`, `ClownsIcon`, `HusksIcon`)
  - `type`/`Type` 100 (close 97, clear 1, connectobjective 1, Create 1)
  - `targettag` 45 (player)
  - `identifier` 21, `objectivetag` 20
  - `hideclosebutton` 16
  - `CloseOnInput` 14 (Down, Select, CrewOrders, Use, Right, Run, Aim, Shoot, Command)
  - `CloseOnSelectTag` 12, `CloseOnExitRoomName` 8, `CloseOnEquipTag` 5, `CloseOnInRoomName` 5, `CloseOnPickUpTag` 2
  - `Style` 1 (Default), `Header` 1 (DLC post-ending "thank you")
  - `ObjectiveCanBeCompleted` and `ParentObjectiveId` are never used.
- **UIHighlightAction**
  - `id`/`Id` 30 (FissionRateSlider 4, TurbineOutputSlider 4, RepairButton 3, AutoTempSwitch 3, SonarModeSwitch 2, DirectionalSonarFrame 2, SteeringModeSwitch 2, PassiveSonarIndicator, activeSonarIndicator, MaintainPosTickBox, CloseButton, PowerButton, PumpSpeedSlider)
  - `ordercategory` 11 (Maintenance 6, Operate 5)
  - `orderidentifier` 11
  - `EntityIdentifier`/`entityidentifier` 5
  - `orderoption` 2 (powerup), `ordertargettag` 2
  - `highlightmultiple` 1
  - `Bounce` is never used.
- **CheckModuleConstructionAction:** `State` 4 (Done 2, InProgress 1, InProgressOrDone 1), `Category` 4 (admin). `Identifier` is never used.
- **CheckTechnologyAction:** `TechnologyIdentifier` 11 (rocketlaunchinfrastructure 5, dwellerfacilities 3, advancedsolidstatefuels, advancedguidancesystems, advancedengineering).
- **CreateShortcutAction:** no attributes.
- **DiscoverLocationAction:** `TargetLocation="EndLocation"` with `MarkAsVisited="true"` (1).
- **DlcEndingAction:** `SlideshowPrefab` = descendants_ending_slideshow, coalition_ending_slideshow, separatist_ending_slideshow, clown_ending_slideshow, cultist_ending_slideshow.
- **MissionActionExtended** (3)
  - `missionidentifier` (gotosecondnodeoutpost_lostnetwork ×2, gotoresearchoutpost_lostnetwork)
  - `minlocationdistance` 1, `maxlocationdistance` 3
  - `locationtype` ("City,Outpost,Military,Research,Mine" ×2, "Research")
  - `CreateLocationIfNotFound` true
  - **`CreateShortcut` true**
  - `CreateUnlockNotification` (true ×2, false)
  - `UnlockFurtherOnMap` true, `MarkLocationAsDiscovered` true
  - `MaxMapPosition` 0.14/0.13
  - `RequirePlayerOwned`/`RequireShortcut` are never used.
- **OutpostCeasefireAction:** `Enabled="false"` once; the other use relies on the default (true).
- **SetOutpostConqueredAction:** `Conquered="false"` ×2.
- **SetOutpostOwnershipAction:** `IsPlayerOwned` 7 (true 4, false 3), `force` 6 (true), `TargetLocation="MissionStartLocation"` 3 (mission `ActionsOnFailure`).
- **TryTriggerResourceMissionAction** (8)
  - `Direction` (ToCurrentLocation 4, FromCurrentLocation 4)
  - `MissionTag` (`[faction]playerimport{food,weapons,essentials,ore}`, `freelancetransport{food,weapons,essentials,ore}`)
  - `MaxDistanceFromDestinationOutpost` 3
  - `RequireNonHostileToPlayer` true
  - `AllowedFactions` "Coalition,Separatists" ×4
  - `MarkLocationAsDiscovered` true ×4
  - `RequireDifferentFactionDestinationOutpost` true ×4
  - Children: `Conditional` 28, `Generation` 20, `Success` 8, `Failure` 8.
  - `CreateUnlockNotification` is never set (default true).
- **UnlockMissionToUnvisitedLocationAction:** `MissionTag="playeroutpostexpedition"`, `MinDistance` 2, `MaxDistance` 4, `UseShortcuts` true. Its `Success` branch contains `ModifyResourceAction` and `ConversationAction`.
- **UnlockTechnologyAction:** `TechnologyIdentifier` clowndecoration, huskdecoration.

**Notes for implementers**
- No shipped data uses `EventObjectiveAction Type="Trigger"` (the info box or video) or `TutorialSegmentAction`.
- Only one usage of `MessageBoxAction Type="ConnectObjective"` exists (in `TutorialEvents.xml`), so the crash path in 1.5 matters only if no matching objective already exists.
- No `UIHighlightAction` or `InventoryHighlightAction` appears outside the single-player tutorials.

Usage of the other actions is given in their own sections (§5–§10).

---

## 14. UNVERIFIED

- **E1** `SetDataAction` without a `Value` attribute (§9.5): the code stores a null value
  under `Set`; writing the campaign save then appears to fail. Check: a test mod event with
  `<SetDataAction identifier="x" />`, finish the round in a single-player campaign and see
  whether the save succeeds and what `Metadata` contains; in multiplayer also whether clients
  receive the `SETCAMPAIGNMETADATA` message. Abyssal until checked: report a content error and
  skip the write.
- **E2** `TutorialIconAction type="clear"` without a target (§10.33): per the code it does
  nothing, so the instructor's Talk icon should stay visible. Check in the vanilla tutorial
  (`TutorialEvents.xml`) after the line that clears icons.
- **E3** Frame counts of §4 (one-frame advance at top level, same-frame advance in groups):
  check with the debug event panel (`debugdraw`) on a test event of five `Label`s followed by a
  `WaitAction` that the current action reaches the wait after five frames.

Everything else here is derived from the source; no other questions are open.

## 15. Test plan

Unit tests with hand-written event XML (no vanilla text), driving the runner with a scripted
world (`abyssal-sim` test harness):

1. **Instantiation**: known names in any case, the two legacy names, `SetTraitorEventStateAction`
   alias, plugin-registered names (exact case only), unknown names dropped with an error,
   `StatusEffect` and nested `OnRoundEndAction` errors, unknown attributes ignored.
2. **Protocol and timing**: one-shot pattern; §4 frame counts at top level and in groups;
   reset on jump of all top-level actions; `GoTo` `MaxTimes` across resets; label matching
   case rules; "label not found" finishes the event; first-goto end-conversation flag;
   `CanBeFinished` false ends the event.
3. **Binary options**: one evaluation per decision; `Success`/`Failure` first-wins; jump into a
   branch sets the result; `CheckItemAction` undecided re-evaluation.
4. **ConversationAction**: speaker flow (talk interaction set-up, priority takeover, blocking),
   wait-for-interaction vs immediate, invoker tag, target validity and 300 px interruption,
   incapacitated speaker only when the dialog is open, `OnlyInterruptInDialogue`,
   `Interrupt` group, `InterruptedGotoLabel`, ending options and −1, nested conversations
   opening without interaction, `ContinueAutomatically`, reset rules, force-say delay 0.7 s and
   hiding; dialog layout numbers (sizes per dialog type, padding, chat head 15 %, buttons);
   append mode; multiplayer: message bytes for open/interrupt/selected option, server response
   handling cases 1–6, ignore 3 s and retrigger 4 s, 2 s close on another player's ending choice.
5. **SpawnAction**: NPC prefab resolution with `[faction]` and fallbacks, duplicate rule (and
   the resulting stall), player-count rules, spawn point search steps 1–12 with fixture
   waypoints (types, tags, module tags, airlocks, path points, abyss/cave filters, view
   filter, outpost distance, nearest to main sub), offset clamp inside hulls, item into
   inventory and the "no inventory" fallback, creature unattackable submarines.
6. **TriggerAction**: distance and rectangle containment, inside/outside, `CheckAllTargets`
   (all-in-one-frame rule), module mode with and without radius, interaction mode for NPCs and
   items (custom interaction order, Talk pending), combat and incapacity exclusions,
   `SelectOnTrigger`, reset removing icons.
7. **MissionAction**: generator seed formula (top-level index rule for nested actions),
   breadth-first location search order and validity, fallbacks (not further on map,
   create location chain, lifting max distance / difficulty / map position), connection
   ordering for `UnlockInLevelLeadingToLocation`, `ExpireAfter`, `MISSION` message bytes.
8. **Checks and data** (§9): every operator and type path of `CheckDataAction` (missing keys,
   type mismatches, `ForceString`, `CheckAgainstMetadata`, near-equality), `SetDataAction`
   conversions and add/multiply rules, legacy attributes, `CheckItemAction` phases and
   percentage mode, `TagAction` every criterion, selection modes and the never-finishing
   "not found" quirk, `CountTargetsAction` percentages, `CheckConditionalAction` legacy-form
   bogus conditionals.
9. **World and NPC actions** (§10): objective replacement and reset semantics (active-only vs
   top-level lists), team change with crew add/remove, reputation clamp, price multiplier
   operations, status effect targets (tagged entity, nearby characters), `STATUSEFFECT`
   message and the client's descendant index, `OnRoundEndAction` 100-step budget with spawner
   processing, `TriggerEventAction` next-round queue and one-per-tick activation,
   `CancelEventAction`, `SetEventStateAction` log state per client.
10. **UI actions** (§11): event log entries (id + target tag concatenation, variable
    replacement, persistence), objective list insertion order for children and the fade-out
    removal delay, message box auto-close conditions in priority order, highlight messages.
11. **Home & Harbor** (§12, phase 8): descendant spreading zone targets with the seeded
    generator, shortcut flags, technology unlock records.

Parity (`crates/abyssal-parity`, need the install, `#[ignore]`):

- Load every vanilla and DLC event file: every action element resolves to a known type
  (plugin names only with the DLC), every attribute is known or listed in §9.26/§10.34, the
  load-time warnings match the original's console output for the same files (capture once from
  the original).
- Network byte parity for `CONVERSATION`, `CONVERSATION_SELECTED_OPTION`, `MISSION`,
  `STATUSEFFECT`, `UNLOCKPATH`, `MODIFYLOCATION` and the struct messages against captures from
  a dedicated server (`AGENTS.md` §5.2).

## 16. Ledger notes

Apply to `ledger/events.toml` (status → `studying`, note "spec: docs/specs/event-actions.md §…"):

- `S/Events/EventActions/EventAction.cs`, `BinaryOptionAction.cs`, `Label.cs`, `GoTo.cs`,
  `WaitAction.cs` — "(spec: event-actions.md §1–§3)"
- `ConversationAction.cs` (shared, client, server) — "(spec: event-actions.md §5)"
- `SpawnAction.cs` — "(spec: event-actions.md §6; outpost-generation.md §18.7–§18.8)"
- `TriggerAction.cs` — "(spec: event-actions.md §7)"
- `MissionAction.cs` (shared, server) — "(spec: event-actions.md §8)"
- every `Check*Action.cs`, `CountTargetsAction.cs`, `SkillCheckAction.cs`, `RNGAction.cs`,
  `SetDataAction.cs`, `ClearTagAction.cs`, `TagAction.cs` (and client `CheckObjectiveAction.cs`)
  — "(spec: event-actions.md §9.<n>)"
- `AddScoreAction.cs` … `TutorialIconAction.cs` (the actions of §10, including server
  `StatusEffectAction.cs`) — "(spec: event-actions.md §10.<n>)"
- `EventLogAction.cs`, `EventObjectiveAction.cs`, `HighlightAction.cs`,
  `InventoryHighlightAction.cs`, `MessageBoxAction.cs`, `UIHighlightAction.cs` (shared, client,
  server partials) — "(spec: event-actions.md §11.<n>)"
- `S/GameSession/Data/CampaignMetadata.cs` (gamesession ledger) — append "Value typing and
  operations used by events. (spec: event-actions.md §9.4–§9.5)"
- `C/GameSession/ObjectiveManager.cs` (gamesession ledger) — append "Objective segments driven
  by events. (spec: event-actions.md §11.2)"
- `S/Plugins/Services/Implementation/ImplEventActionRegistrar.cs` (plugins ledger) — append
  "Plugin action registration and lookup. (spec: event-actions.md §1.1, §12)"
- Home & Harbor event files (if the DLC is tracked in a ledger) — "(spec: event-actions.md
  §12)"

## 17. Implementation status (Abyssal, 2026-12-21)

Code: `crates/abyssal-content/src/events/actions.rs` (building, §1), `crates/abyssal-sim/src/
sim/events/` (protocol in `runner.rs`, §5 in `conversation.rs`, the rest in `actions.rs`).
Single player only; no multiplayer messages (§5.7, `STATUSEFFECT`, struct messages).
UI-facing actions emit `EventUi` messages for the client; the submarine view draws them
(`crates/abyssal/src/view/events.rs`, widgets in `crates/abyssal-ui/src/hud/events/`; status in
`tutorial-runtime.md` "Implementation status").

Implemented: §2 protocol, groups, binary options, labels/jumps, frame timing (§4, tested);
§3 flow; §5 `ConversationAction` (speaker talk interaction through
`Simulation::event_interact`, responses through `event_conversation_response`; the speaker's
follow order, facing and objective restore of §5.4.1/§5.4.2 step 3 and the AI's campaign
interaction test are not modelled; force-say only when not "only to others"); §6
`SpawnAction` (items by identifier/tag, into an inventory or at a position; creatures; NPCs
from NPC sets with job items instead of the prefab's item sets; spawn point search without the
level-dependent steps 8, 10, 11; NPCs are registered as
outpost NPCs by prefab identifier); §7 `TriggerAction` (distance, rectangle and interaction
and module modes; items offer `Examine` while it waits, `npc-interactions.md` §6.6; "in
combat" not modelled); §9.1–§9.5, §9.8, §9.9, §9.13, §9.14, §9.16, §9.21–§9.25 (TagAction:
`persistenttag`, `structurespecialtag` and the outpost entrance hull
need data not loaded yet; traitor criteria never match in single player); §10.2, §10.5,
§10.6 (characters), §10.9, §10.13 (no dismissal order or ID card team), §10.14–§10.16 (resets
abandon top-level objectives), §10.18, §10.21 (no `NearbyCharacters` path), §10.22, §10.28–
§10.33; §11.1–§11.6 as client messages (objective list state is kept in the simulation;
`CloseOn*` conditions are evaluated by the client).

Campaign actions (2026-12-22): the simulation knows no campaign, so §8, §10.11, §10.19 and
§10.24 leave as `CampaignRequest`s in the campaign event list
(`abyssal-sim/src/sim/events/campaign.rs`) and are answered after the tick by
`abyssal-world/src/campaign/event_requests.rs`, before the event's next action runs.
- §8 `MissionAction` complete for a scripted event (`campaign/mission_action.rs`: search,
  creating a location, levels leading to it, expiry, discovery, notification). The action's
  generator travels with the request and is given back.
- §9.6 reads the faction values the campaign keeps up to date in the simulation (the ones of
  the NPC hostility rule); §10.7, §10.8 change the character info; the messages are campaign
  notices (`RoundNotice`).
- §10.3 `CombatAction` (`sim/events/combat.rs`; the reactions in `sim/ai/reactions.rs`,
  `ai-human.md` §6.5.1 steps 5–7). Resets end the running fight. Not modelled: instigators do
  not seek weapons and are not rescued (neither exists yet), the enemy spotting rule.
- In-game message boxes (`missions.md` §9.3): `EventHud::notify`, one queue with the
  conversation dialogs, 15 s, no sound.

Campaign metadata and checks (2026-12-22): the campaign owns the metadata; the event manager
has a mirror of it that is renewed at the round start and after every change
(`abyssal-world/src/campaign/facts.rs`). `SetDataAction` (§9.5) changes the mirror at once and
leaves as `CampaignRequest::Metadata`; values of types no check reads (`Identifier`, unknown
types) are visible as existing keys and never rewritten. `CampaignFacts` carries what §9.7
(default target only), §9.11 and §9.12 read: the level's difficulty, the round's, selected and
offered missions, the bank.
- §10.27 `MissionStateAction` and §10.12 `ModifyLocationAction` run in `event_requests.rs`
  (hires do not exist yet, so none are reset).
- Actions of a mission's result (`missions.md` §6.6) run through
  `Simulation::run_mission_actions`; what they ask of the campaign is answered after the whole
  list, with the mission as "parent mission" (§8.3, §8.4, §10.12).
- Round-end actions (§10.31) run when a campaign round ends.

Decided without a campaign: §9.15 evaluates as with no session (false), also in a campaign.

`LayerAction` (§10.10): `sim/layers.rs`; its shake and acceleration (never used by vanilla) are
ignored. The client draws a layer that was hidden at the start as soon as it is shown
(`view/end_scene.rs` `Loose`, `view/items`), but its structures get no body and no shadow (vanilla's
are decorations), and item labels in it stay hidden. `UnhideSubmarineEncounterAction` (§10.23):
`missions::unhide_encounters`.

`SetPriceMultiplierAction` (§10.20) and `CheckVisibilityAction` (§9.20) work since 2026-12-22.

Not implemented (parsed, reported once at run time, finish at once; binary ones decide
Failure); vanilla uses them in traitor and PvP events only: `AddScoreAction`, `PersistentTagCharacterAction`, `WaitForItemFabricatedAction`, `WaitForItemUsedAction`,
`CheckLocationAction`, `CheckTraitorEventStateAction`, `CheckTraitorVoteAction`,
`CheckTalentAction`, and every Home & Harbor action of §12.0's
registration list.

Property gaps found by the tutorial install test (resolved 2026-12-21; the report now gives 148
of 148 tutorial events without a gap): character job tests `IsAssistant`, `IsCaptain`, `IsEngineer`, `IsMechanic`,
`IsMedic`, `IsSecurity`, `Anim`; item `WorldPositionX`; DockingPort `AnotherPortInProximity`,
`AtEndExit`; Sonar `CurrentMode`, `UseDirectionalPing`, `UseAutoDocking`; WaterDetector
`WaterDetected`; Reactor `IsInfographicVisible`; Fabricator `SelectedItemIdentifier`.

Spec findings: §12 does not say which of the undescribed DLC actions are binary options
(Abyssal takes `CheckResourceAction` and `CheckWorkstationAction` as binary by name); E1 is
handled as proposed (no write, error).
