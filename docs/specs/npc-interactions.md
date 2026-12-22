# NPC interactions, interaction markers and conversations (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79 (.NET 8 runtime). Describes, for the
campaign: which characters offer an interaction (outpost service NPCs, event speakers, examined
NPCs), how a character gets and loses its interaction type, what pressing the Use key on such a
character does (which campaign window opens, how the NPC holds still), the markers drawn for those
characters (the bubble beside the head, the distance/off-screen indicator, the hover hint, the name
colour), the conversation dialog seen from the player's side (layout, timing, closing, movement,
sounds), and how outpost NPCs hand out missions.

Written in our own words from the reference source and the install's data; no code, comments or
code-only identifiers copied. XML element/attribute names, content identifiers, UI style names
and text keys are data-format facts. Texts are referred to by key only. Markers: "Derived" =
follows from reading the reference source and the data, not yet seen in the running game.
**UNVERIFIED** = needs the running game; each has its check in §14.

This spec is mostly glue: the detailed rules live in other specs and are referenced, not
repeated:

| Topic | Owner |
|---|---|
| Spawning outpost NPCs, NPC sets, human prefab attributes, spawn points | `outpost-generation.md` §2.4, §18 (OG) |
| `ConversationAction` state machine, interruption, dialog construction, wire format | `event-actions.md` §5 (EA) |
| `TriggerAction` interaction mode (Examine), `TutorialIconAction` | EA §7, §10.33 |
| `SpawnAction`, `MissionAction` | EA §6, §8 |
| Event sets, targets and the outpost NPC table lookup | `events.md` §4.7, §9.4 (EV) |
| Indicator primitive, distance alpha, interaction icons, name tags, hover texts | `character-hud.md` §10.2, §11, §12 (CH) |
| Focus finding (which character Use applies to), the interaction update chain | `interaction.md` §2.4, §3.6, §4.4–§4.5, §5 (INT) |
| Forced orders (`wait`, `follow`), go-to | `crew-and-orders.md` (CO), `ai-human.md` §11, §15 (AH) |
| In-game message box layout and slide animation | `tutorial-runtime.md` §4.2 (TR; `InGame` shares the `Tutorial` layout) |
| Camera placement while a dialog is open | `camera.md` §4–§5 (CAM) |
| Speech bubbles, chat lines, NPC chatter | `chat.md` §4.2, §4.5, §10 |
| Mission unlocks, the mission list on the map, mission name colours | `missions.md` §4.5, §5.1, §6.3, §9 (MI) |
| Map tab, the Start button, opening the map from the nav terminal | `round-flow.md` §7.6, `campaign-map.md` |
| Character titles (`npctitle.*`) | `character-info.md` §5 step 8 |

Windows opened by service NPCs (specs to write; names fixed here so they can cross-reference):
`store.md` (being written in parallel), `hire.md` (HR manager / crew tab), `upgrade-store.md`
(campaign side of `upgrades.md`), `submarine-shop.md` (sub purchase and switch), `medical-clinic.md`.
Hints shown when a campaign window opens belong to a future `hints.md`. Home & Harbor dwellers,
workstations and `OpenCampaignInteractionAction` belong to the future Home & Harbor outpost spec
(EA §12 intro).

Path abbreviations: `S/` = `Barotrauma/BarotraumaShared/SharedSource/`,
`C/` = `Barotrauma/BarotraumaClient/ClientSource/`, `V/` = `Barotrauma/BarotraumaServer/ServerSource/`,
`L/` = `Libraries/BarotraumaLibs/BarotraumaCore/`.

## Sources

- `S/GameSession/GameModes/CampaignMode.cs` (interaction type enum, hostility and blocking rules,
  NPC interaction handler, the NPC wait routine, assigning a menu interaction)
- `C/GameSession/GameModes/CampaignMode.cs` (opening the window per type, campaign interface
  visibility, chat box handling)
- `C/GameSession/GameModes/SinglePlayerCampaign.cs`, `C/GameSession/GameModes/MultiPlayerCampaign.cs`,
  `S/GameSession/GameModes/MultiPlayerCampaign.cs` (closing keys, pause rule, control lock,
  campaign interaction distance)
- `C/Screens/CampaignUI.cs` (tabs, tab selection)
- `C/GameMain.cs` (Escape handling order)
- `S/Characters/Character.cs` (interaction state, custom interaction, health window flag,
  focus preference, interaction with characters), `C/Characters/Character.cs` (name tag and
  interaction bubble, focus, name colour, local control lock while a dialog is open)
- `C/Characters/CharacterHUD.cs` (interaction icons, mission and objective indicators, hover
  texts, HUD gates while the campaign interface is open)
- `C/GUI/GUI.cs` (`DrawIndicator`)
- `S/Characters/HumanPrefab.cs` (interaction type, store identifiers, NPC initialisation)
- `S/Characters/CharacterInfo.cs` (title lookup and store fallback)
- `S/Characters/AI/HumanAIController.cs` (whether a busy NPC allows interaction, hostile faction,
  friendliness of service NPCs), `S/Characters/AI/NPCConversation.cs` (chatter flag)
- `S/Map/SubmarineInfo.cs` (outpost NPC table keys)
- `S/Map/Outposts/OutpostGenerationParams.cs` (`CanHaveCampaignInteraction`, store identifiers),
  `S/Map/Map/Location.cs` (subs for sale)
- `S/Events/EventActions/ConversationAction.cs`, `C/Events/EventActions/ConversationAction.cs`,
  `S/Events/EventActions/TriggerAction.cs`, `S/Events/EventActions/TutorialIconAction.cs`,
  `S/Events/EventActions/SpawnAction.cs`, `S/Events/EventActions/MissionAction.cs`
- `C/GUI/GUIMessageBox.cs` (in-game box type, queue per type, slide, background icon), `C/GUI/GUIButton.cs`
  (click sound)
- `C/Events/Missions/Mission.cs`, `C/Events/Missions/MissionPrefab.cs`,
  `S/Events/Missions/Mission.cs` (HUD icon targets, unique name colour)
- `S/GameSession/UpgradeManager.cs`, `C/GameSession/UpgradeManager.cs` (upgrade refusal line)
- `S/Items/Item.cs`, `C/Items/Item.cs`, `S/GameSession/CargoManager.cs`,
  `S/Items/CharacterInventory.cs` (item interaction icons: Examine, Cargo)
- `C/Characters/CharacterNetworking.cs`, `V/Characters/CharacterNetworking.cs` (pointers only)
- `C/Camera.cs`, `S/Screens/GameScreen.cs`, `C/GameSession/GameSession.cs`,
  `C/GameSession/CrewManager.cs` (side effects of an open dialog)
- `S/GameSession/Data/Reputation.cs`, `S/GameSession/Data/Factions.cs` (hostility threshold)
- `L/Utils/MathUtils.cs` (`InverseLerp` clamps)
- Data: `Content/NPCPrefabs/OutpostNpcs.xml`, `Content/NPCPrefabs/SpecialNpcs.xml`,
  `Content/Map/Outposts/OutpostGenerationParameters.xml`, `Content/UI/style.xml`,
  `Content/Events/MissionEvents.xml`, `Content/Events/OutpostEvents.xml`,
  `Content/Events/EventSets.xml`, `Content/Events/MainStoryEvents.xml`, `Content/Map/factions.xml`,
  `Content/Texts/English/*.xml` (key presence only)

---

## 0. Short answers

- **Who has a marker**: a character whose *campaign interaction type* is not `None` (§1.1). Outpost
  service NPCs get their type from their human prefab at spawn (§2.1); event speakers get `Talk`
  while a conversation waits for them (§2.2); `TriggerAction` gives `Examine` (§2.3). There are no
  other character markers in vanilla: missions mark characters only by a **name colour** (§6.7),
  and nothing is drawn on the sonar, status monitor or campaign map for NPCs (§6.8).
- **What is drawn** (§6): near the player, a small coloured **bubble** left of the NPC's head next to
  its name tag (style `CampaignInteractionBubble.<type>`, only for Store, Crew, Upgrade,
  PurchaseSub, Talk); farther away (≥ 500 units from the view centre in the player's room, ≥ 100
  elsewhere), an **indicator icon** (`CampaignInteractionIcon.<type>`) on the NPC's body that slides
  to the screen edge with an arrow when the NPC is off screen; on hover, the NPC's name, title and a
  green hint "press [Use] to …".
- **Use on the NPC** (§4): the NPC stops and faces the player (forced `wait` order) and the campaign
  interface opens on the tab of its type (store, crew, upgrades, submarines, clinic). `Talk` starts
  the waiting conversation; `Examine` fires the event trigger.
- **Conversations** (§8): an in-game box slides up from the bottom, above the inventory; portrait
  (or event picture), wrapped text appearing at once (no typewriter), green option buttons or a
  bouncing continue arrow. The player cannot move while it is open; the camera lifts the player to
  40 % of the screen height. No sounds except button clicks.
- **Mission givers** (§9): outpost managers and spawned commoners say one line (`Small` dialog) and
  the event unlocks a mission in the location (`missionunlocked` box); the player then ticks it on
  the campaign map (map tab via the nav terminal's undock prompt or the end-round button).

---

## 1. Terms and data

### 1.1 Campaign interaction types

An enumeration shared by characters and items. Wire values (one byte, compatibility-critical for
the character and item entity events, §12):

| Value | Name | Used on | Purpose |
|---|---|---|---|
| 0 | `None` | – | no interaction, no marker |
| 1 | `Talk` | characters | a conversation waits for this speaker (§2.2) |
| 2 | `Examine` | characters, items | a `TriggerAction` waits for the player to interact (§2.3) |
| 3 | `Map` | – | campaign interface tab only (map); no vanilla NPC has it |
| 4 | `Crew` | characters | HR manager → crew tab (`hire.md`) |
| 5 | `Store` | characters | merchant → store tab (`store.md`) |
| 6 | `Upgrade` | characters | sub upgrades → upgrade tab (`upgrade-store.md`) |
| 7 | `PurchaseSub` | characters | sub sales → submarine tab (`submarine-shop.md`) |
| 8 | `MedicalClinic` | characters | doctor → clinic tab (`medical-clinic.md`) |
| 9 | `Cargo` | items | purchased goods waiting in the sub (`store.md`) |

The same enum indexes the campaign interface's tabs (§5).

Two classification rules:

- **Disabled by a hostile faction**: every type except `None`, `Store` and `Examine` (stores stay
  open so a player cannot be stranded without supplies; examine stays because events may want it).
- **Blocks normal interaction** (items only, INT §6.1 step 1): every type except `None` and
  `Cargo`.

### 1.2 Interaction state of a character

Per character (all reset to the defaults when the character is created):

| Field | Default | Meaning |
|---|---|---|
| interaction type | `None` | §1.1 |
| merchant identifier | empty | store key for `Store` NPCs (§2.1 step 2) |
| custom interaction | none | the handler run when a player presses Use on it, plus its hint text (§3) |
| requires consciousness | true | the custom interaction is refused while the NPC is incapacitated or stunned |
| active conversation | none | the `ConversationAction` that set `Talk` on it (EA §5.4) |
| health window disabled | false | set for service types (§2.1 step 3) |
| unique name colour | none | name colour override (missions, §6.7) |

**Custom interaction allowed** (used by the interaction update, the bubble and the hover hint):
false if the type is disabled by a hostile faction (§1.1) and the NPC's human AI is *in a hostile
faction* (AH §6.8: campaign only, not escorted, no ceasefire, its faction — or the outpost's
faction for a friendly NPC without one in an outpost level — has normalized reputation < 0.2;
vanilla factions range −100…100, so below −60); else true when (consciousness is not required, or
the NPC is neither incapacitated nor stunned) and it is not removed.

**Campaign interaction available** (a property of the NPC's human AI; NPCs without one: always):
false if the NPC is removed. For `Talk`, `Examine` and `None`: true. For a service type: false if
the NPC is incapacitated, or its current objective is combat, find safety, extinguish fires, fight
intruders or fix leaks; else true.

**Show hover hint**: the hint text is non-empty, the custom interaction is allowed, and campaign
interaction is available.

### 1.3 Outpost NPC table keys

An outpost's NPC table (OG §18.4 "recorded on the outpost info"; read by the event target lookup,
EV §9.4.2) registers every NPC under the tag `outpostnpc`, under its human prefab identifier (e.g.
`merchantoutpost`, `outpostdoctor`) and under each of the prefab's `tags` (e.g. `outpostmanager`).
Event `speakertag`s such as `outpostmanager` or `outpostdoctor` therefore find outpost NPCs without
any `TagAction`. NPCs spawned by `SpawnAction` or mission characters spawned into an outpost are
registered the same way.

---

## 2. How a character gets and loses its interaction type

### 2.1 Service NPCs from human prefabs (campaign only)

At the end of NPC initialisation (OG §18.4 step 5; the same initialisation runs for NPCs spawned
by `SpawnAction`, EA §6, and for mission humans, MI §6.3.1), if the prefab's
`campaigninteractiontype` is not `None` **and the game mode is a campaign**:

1. Interaction type := the prefab's type (campaign only, as steps 2–4).
2. `Store`: merchant identifier := the given one, else the prefab's store key (its
   `storeidentifier` list joined with `;`, e.g. `merchantuusiturcu;merchantcity`, or the prefab
   identifier when the list is empty). The current location's store with that key (if any) takes
   the NPC's faction as its merchant faction (`store.md`).
3. Health window disabled := true unless the NPC grants friendly access (a Home & Harbor flag;
   always false in vanilla) — for every type except `None`, `Examine`, `Talk`. The player cannot
   open the health window of a merchant (INT §5 step 4 fails: "can be healed" requires it).
4. Custom interaction := the NPC interaction handler (§4.1) with hint text key
   `CampaignInteraction.<type>`, `[key]` replaced by the Use binding's display text (single player
   and clients; the server keeps the plain text).
5. Then, if a stay position was given and the NPC has a human AI: a forced repeating go-to order to
   that position (close enough 100, minimum close-enough 200, no diving gear, no facing, marked
   as a wait order). Merchants therefore stand at their counter (`spawnpointtags` such as `shop`).

Steps 1–4 need a campaign game mode; outside it (tutorials, mission mode, sub editor test) no
interaction is assigned and no marker is drawn. Step 5 (the stay order) runs in every mode for
prefabs whose type is not `None`.

Assigning `None` clears the custom interaction (and the merchant identifier is left as it was).

### 2.2 `Talk` from conversations

EA §5.4 step 3.3.6: a `ConversationAction` with a speaker that waits for interaction sets the
speaker's type to `Talk`, its active conversation, and the custom interaction "start this
conversation" with hint `CampaignInteraction.Talk`. This **overwrites** any service type. When the
dialog opens (EA §5.4.2 step 8) and when the speaker is released (EA §5.4.1), the type becomes
`None` and the custom interaction is cleared.

Consequence (derived, **UNVERIFIED** U3): nothing restores the prefab's service type, so a service
NPC used as an event speaker stops offering its service for the rest of the round (vanilla case:
`MainStoryEvents.xml` uses `outpostdoctor` as the speaker of a conversation with an event sprite;
after it the doctor offers no clinic until the next round, when outpost NPCs are created again).
Abyssal reproduces this.

Priority between conversations on one speaker: EA §5.4 "Blocking" (default priority 1; a higher
priority conversation takes over a speaker whose lower-priority dialog has not opened yet).

### 2.3 `Examine` from trigger actions

EA §7.2 interaction mode: a `TriggerAction` with `waitforinteraction="true"` gives the NPC
`Examine` (unless it currently offers `Talk`), consciousness requirement per
`DisableIfTargetIncapacitated`, and a custom interaction that fires the trigger; hint text
`CampaignInteraction.Examine` (server: `CampaignInteraction.Talk`). On trigger or reset the type
returns to `None`. Items get `Examine` the same way (item icon, §6.6). Examine is never disabled by
faction hostility (§1.1).

### 2.4 Other sources

- Tutorial icons (`TutorialIconAction`, EA §10.33): not an interaction type; an (entity, style)
  list drawn with the same icon routine (§6.3), tutorial mode only (TR §4.4).
- Multiplayer clients receive the type with the character's spawn data and through the
  "assign campaign interaction" entity event (§12).
- Home & Harbor (dwellers, workstations): out of scope.

---

## 3. Custom interaction: input path

- Focus (INT §4.4): a character with an interaction type other than `None` is preferred over a
  plain one when 0.9 × its cursor distance < the best distance; an item with an interaction type
  beats such a character only when closer to the cursor (INT §4.5). Focusing needs "can interact
  with a character" (INT §3.6: within 200 px, or the NPC's collider extent; visible), which for a
  live character never refuses on the custom-interaction clause.
- Interaction update (INT §5 step 5): the focused character, Use hit, a custom interaction set and
  allowed (§1.2) → run it with (NPC, player). Rules 1–4 of that chain come first (Grab, pet play,
  Health), so with the default bindings Use goes to the custom interaction.
- The custom interaction is run by whoever runs the interaction update for that player: single
  player locally; in multiplayer the server (from the client's input message, INT §2.4) and the
  client itself (for the UI part).

---

## 4. Using a service NPC

### 4.1 The NPC interaction handler (shared)

On Use (§3) with (NPC, player):

1. Custom interaction not allowed (§1.2), or campaign interaction not available → nothing.
2. Open the window for the NPC's current type (§4.2; client side only).
3. Unless a wait routine is already running for this NPC: start the **wait routine**:
   - give the NPC (human AI only) a forced `wait` order (target type entity, CO) and make it face
     the player;
   - each tick, continue while: neither is removed, the distance between their world positions is
     < **300** px, the NPC's forced order is still that wait order, the NPC allows campaign
     interaction (§1.2) and the player is not incapacitated;
   - when it stops: (client) close the campaign interface (§5.3 "close"); if the NPC is not removed,
     clear its forced order.
   - An NPC without a human AI: the routine ends at once without closing the interface and without
     any order (checked in the reference 2026-12-21); the window then stays open until the player
     closes it.

Derived consequence (**UNVERIFIED** U4): clearing the forced order also discards the "stand at the
counter" go-to of §2.1 step 5, which is never given back; a merchant served once falls back to its
idle behaviour (`StayInHull` in its spawn hull) and wanders inside the shop room. While the player
keeps standing within 300 px after closing the window, the NPC keeps waiting.

### 4.2 Which window opens (client)

By the type passed in:

| Type | Result |
|---|---|
| `None`, `Talk`, `Examine` | nothing (Talk/Examine run their own custom interaction instead, §2.2–§2.3) |
| `Upgrade` while a submarine switch to another sub is pending | refusal: the NPC says `Dialog.CantUpgrade` as a normal chat line (at most once per 10 s of wall-clock time) and the UI sound `PickItemFail` plays every time; nothing opens |
| `Crew` (multiplayer only) | request the crew state from the server (`hire.md`), then as default |
| `MedicalClinic` | request the latest pending treatments (`medical-clinic.md`), then as default |
| anything else (`Store`, `Crew`, `Upgrade`, `PurchaseSub`, `MedicalClinic`, `Map`) | show the campaign interface (§5) and select the tab of that type with this NPC; ask the upgrade store to refresh (`upgrade-store.md`) |

After a window was opened (not after the refusal or the no-op types), if the NPC's human AI is in a
hostile faction (§1.2), the NPC says
`dialoglowrepcampaigninteraction` (normal chat line; similar lines at most once per 60 s, chat.md
§4.2). In practice only merchants reach this, because the other service types are refused in step 1.

### 4.3 What each tab does (pointers)

| Tab | On selection | Spec |
|---|---|---|
| Store | select the store of the NPC's merchant identifier (closes the interface if that store no longer exists) | `store.md` |
| Crew | refresh the crew list and the hireable list of the location | `hire.md`, `campaign-map.md` §9.3 |
| Upgrade | (refresh requested in §4.2) | `upgrade-store.md`, `upgrades.md` |
| PurchaseSub | create the submarine selection once (its close action hides the interface), refresh it with "transfer items" preselected | `submarine-shop.md` |
| MedicalClinic | the clinic panel | `medical-clinic.md` |
| Map | clear the pending sub, refresh mission reward texts | `campaign-map.md`, `round-flow.md` §7.6 |

A location can sell submarines only when it has an outpost and one of its suitable outpost
generation parameter sets lists an NPC with `PurchaseSub` (`submarine-shop.md` will use this).

---

## 5. The campaign interface (container)

The "campaign UI" is one full-screen container per campaign session holding one frame per tab;
NPC interactions, the nav terminal (map), the end-round button and the death prompt (multiplayer)
open it.

### 5.1 Layout (only what this spec needs)

- Container: a frame covering the canvas, style `InnerGlow`, colour black.
- Map tab: an inner frame of 90 % × 90 % centred (with the item-frame margin), a black × 0.9 map
  frame, notification ticker, location panel (`campaign-map.md`).
- Crew, Store, Upgrade, PurchaseSub, MedicalClinic tabs: each a frame filling the container, colour
  black × 0.9, with the owning UI inside.
- Only the selected tab is visible. Rebuilt when the resolution changes (the map draw notices it).

### 5.2 Opening

"Show" (from §4.2, the map paths, the multiplayer death prompt):

1. If not already shown: remember whether the chat box was open and close it.
2. Shown := true; selecting a tab (if called) runs the tab hook of §4.3 and the hint hook
   (`hints.md`).

While shown (single player campaign update, every tick): the controlled character's controls are
disabled (`Character.DisableControls`), the interface updates its selected tab. The character HUD
hides the health bar/portrait area, the inventory, hover texts and every world indicator of §6
while it is shown (CH §3 gate; the indicators are inside the "not incapacitated, not stunned,
interface not open" block).

**Pause**: single player pauses only for the map tab (and only when no conversation dialog is
open; RF §7.1). The store, crew, upgrade, submarine and clinic tabs **do not pause**: the world and
the NPCs keep running while the player shops. Multiplayer never pauses.

### 5.3 Closing

Close = shown := false; first the selected tab's close hook (PurchaseSub: close the submarine
preview; MedicalClinic and Store: their deselect hooks); restore the chat box to its remembered
state.

Triggers:
- Escape (single player and clients): in the global Escape chain (after text boxes, the social
  overlay, verification prompts, round summaries, objective content, the tab menu, the bug reporter,
  plugins, the pause menu) — closes the interface if shown and the map is not forced.
- In the campaign update: a right-mouse click (secondary button) or Escape → close (both modes).
- The NPC wait routine ends (§4.1): player > 300 px away, NPC busy or forced order changed, player
  incapacitated.
- Multiplayer client: the Store tab is open and no `Store` NPC is within **225** px (0.9 × 250,
  where 250 = 1.25 × the 200 px character interaction distance; the server rejects store actions
  beyond 250 unless the server allows remote campaign interactions).
- The Store tab's store disappears; the PurchaseSub selection closes itself; map-specific closes
  (`round-flow.md` §7.6).
- The round ends (campaign end of round clears it).

---

## 6. Markers

All markers below are client-side HUD, drawn only for the controlled character C (character-hud
gates, CH §3) and only while C is not incapacitated, not stunned, the campaign interface is not
shown, and C is not aiming a sprayer. No marker plays a sound.

### 6.1 Summary per type (vanilla `style.xml`)

| Type | Bubble style (§6.2) | Indicator style (§6.3) | Colour (RGB) | Hint key |
|---|---|---|---|---|
| Store | `CampaignInteractionBubble.Store` | `CampaignInteractionIcon.Store` | 206,162,138 | `CampaignInteraction.Store` |
| Crew | `…Bubble.Crew` | `…Icon.Crew` | 198,211,242 | `CampaignInteraction.Crew` |
| Upgrade | `…Bubble.Upgrade` | `…Icon.Upgrade` | 106,250,115 | `CampaignInteraction.Upgrade` |
| PurchaseSub | `…Bubble.PurchaseSub` | `…Icon.PurchaseSub` | 169,212,187 | `CampaignInteraction.PurchaseSub` |
| MedicalClinic | **none** | `…Icon.MedicalClinic` | 245,105,105 | `CampaignInteraction.MedicalClinic` |
| Talk | `…Bubble.Talk` | `…Icon.Talk` | 255,255,255 | `CampaignInteraction.Talk` |
| Examine | **none** | `…Icon.Examine` | #ffda00 | `CampaignInteraction.Examine` |
| Cargo (items) | none | `…Icon.Cargo` | 153,217,234 | none |
| Map | none | none | – | (`CampaignInteraction.Map` exists, unused for NPCs) |

Sprites (data, `Content/UI/CampaignUIAtlas2.png`): bubbles are 35 × 28 texel cells (Store 701,1;
Crew 701,32; Upgrade 737,32; PurchaseSub 737,63; Talk 774,1); the icons are the upper 35 × 18 part
of the same cells (MedicalClinic 738,2, 33 × 17; Cargo reuses the Store cell); Examine is a 36 × 36
sprite in `UIAtlasGeneral.png` (536,563). All have origin (0.5, 0.5). `Repair` and `RepairUpgrade`
bubbles/icons also exist in the style file but no interaction type uses them. A missing style means
"not drawn" (and the name colour is not replaced, §6.2).

### 6.2 Interaction bubble beside the head (near)

Drawn with the character's name tag (CH §12.3), in world space after lighting, for every character
other than C that:
- has an interaction type ≠ `None` and its custom interaction is **allowed** (§1.2; campaign
  interaction availability is *not* checked, so a busy merchant still shows it);
- has character info, and the name tag itself is drawn: character names not disabled, its HUD
  visibility timer says visible (C can see it, CH §12.1), it is **not C's focused character**, and
  camera zoom > 0.4; plus the name tag's LOS/floor gate (CH §12.3);
- a style `CampaignInteractionBubble.<type>` exists.

Then:
- name colour := the style colour (instead of SkyBlue / the unique name colour);
- position = the head limb's draw position (the character's draw position + 100 up when it has no
  head) moved **35 units left and 25 units up** in world units (so it scales with zoom), sprite
  centred there;
- size: scale = 30 / sprite width / zoom × GUI scale, i.e. **30 × GUI-scale screen pixels wide**
  (≈ 30 × 24 px at 1920 × 1080) at any zoom;
- colour = style colour × HUD alpha, where HUD alpha is **1** for any character with an
  interaction type (plain characters fade with cursor distance, CH §12.3). The name text alpha is
  also 1.

The bubble does not move or animate. It disappears while the player hovers the NPC (the hover
texts of §6.4 replace the name tag).

### 6.3 Interaction indicator (far and off-screen)

For every character in the character list with type ≠ `None` (no "allowed" check), in list order,
then for the tutorial icon list (TR §4.4), with style `CampaignInteractionIcon.<type>` (tutorial:
the given style). Skipped when the entity is null or removed, a character is dead or incapacitated,
or the style does not exist.

- **Visible range** (distance from the **camera view centre** to the entity's world position):
  [500, ∞) when the entity is in C's current hull, else [100, ∞).
- **Examine** characters instead: only within 500 world units of C (positions, not world
  positions — same thing inside one sub) and with a clear line from C (visibility ray, level
  geometry ignored; a hit on anything but the NPC hides it); range [−100, 500].
- **Label** = the character's title (`npctitle.<prefab>`, store-identifier fallback,
  character-info §5 step 8), shown only while the mouse is within one icon width of the icon.
- **Distance factor**: d = distance from C to the entity (world); alpha_d = lerp(0.3, 1,
  1 − clamp((d − 1000) / 2000, 0, 1)) → full up to 1000 units, down to 0.3 at ≥ 3000.
- Drawn with the CH §11.1 indicator primitive, **offset mode**, at the entity's **draw position**
  (the main limb, i.e. the torso — not above the head), colour = style colour × alpha_d, scale
  multiplier 1 (icons narrower than 64 px are drawn at their own size × GUI scale: 35 × 18 px at
  1920 × 1080).

What that looks like (from CH §11.1, worked through):
- the range alpha fades the icon in over the first 100 units past the range start
  (min((dist − start) / 100, 1)); with an infinite end there is no fade-out;
- with screen distance sd from the screen centre to the NPC: if sd ≤ 0.4 × screen height the icon
  sits exactly on the NPC's torso (the de-overlap angle shift is blended back to zero there);
  beyond, it is clamped to the ellipse with semi-axes 0.4 W and 0.4 H around the screen centre, in
  the NPC's direction, and an `Arrow` sprite (scale 0.5) points from the icon toward the NPC —
  this is the off-screen edge marker;
- several indicators in nearly the same direction are spread by ≥ 0.05 rad.

So in the player's own room the near bubble shows and the indicator is hidden (the camera centre
is near C); NPCs in other rooms or far away show the indicator, also through walls (no line-of-
sight check except Examine), at 30–100 % opacity.

### 6.4 Hover texts (focused NPC)

CH §10.2: when C focuses the NPC and is not in label mode: name (SubHeadingFont, name colour), its
title (if any, the NPC not on team 1), then green SmallFont lines; the last one is the custom
interaction hint (§2.1 step 4, §2.2, §2.3) when "show hover hint" (§1.2) holds. Service NPCs have
no `HealHint` (health window disabled).

### 6.5 Speech bubbles are a different thing

| Marker | When | Spec |
|---|---|---|
| Interaction bubble (§6.2) | static, while an interaction is offered | this spec |
| Text speech bubble | the character says a chat line (NPC chatter, `ForceSay`, refusal lines of §4.2) | chat.md §10.1–§10.3 |
| Textless speech icon (`SpeechBubbleIcon`) | a line is said while the speech-bubble setting is off | chat.md §10.4 |

NPC chatter (chat.md §4.5, AH §17.2) adds the dialogue flag `CampaignNPC.<type>` for speakers
with an interaction type (and `OutpostNPC`, `OutpostNPC<faction>` for outpost NPCs), so service
NPCs say their own idle lines.

### 6.6 Item interaction icons

Items with an interaction type get the style `CampaignInteractionIcon.<type>` as their icon style
(cleared at `None`). Drawn for items in C's submarine within 500 units of C with a clear line:
indicator **without offset** at the item's draw position + 0.65 × its rectangle height (above
the item), range [−100, 500] from the view centre, style colour. Users: `Examine` items of
`TriggerAction` (e.g. the outpost flyers of `missionevent_clownoutbreak`), and `Cargo` on
delivered store goods (or their crate) until a character picks the item up (`store.md`). The
focused item's hover text shows `CampaignInteraction.<type>` in cyan instead of the component
messages when the type blocks interaction (INT, CH §10.1).

### 6.7 Mission characters

Mission prefabs may mark targets with HUD icons (`displaytargethudicons`; CH §11.3), but in vanilla
only salvage and scan missions provide targets, and they are items. Characters created by missions
with a `color` attribute get a **unique name colour** (default red; escort characters light green,
MI §6.3, §7.8), used by their name tag only when they are on the friendly-NPC team (CH §12.2); it is
cleared at the mission's end. Scripted events clear the unique name colour of their tagged
characters when they finish (EV §9.5). There is no "quest giver" icon; quest givers are marked by
the `Talk` bubble/icon of §2.2.

The character "objective entity" indicator list (CH §11.3, last item) exists in the client but no
vanilla code adds entries; Abyssal keeps it as an unused hook.

### 6.8 Map, sonar, status monitor

No NPC markers. The campaign map shows locations and missions, the sonar shows the level, subs and
mission targets (`sonar.md`), the status monitor shows hulls — none mark characters with an
interaction.

---

## 7. Talking to an event speaker (player's view)

1. The speaker shows the Talk bubble and icon (§6) while its conversation waits (EA §5.4). The
   hover hint is `CampaignInteraction.Talk`.
2. Use on it (§3) → the conversation starts with the player as the interacting character (EA
   §5.4.2): it is refused silently (try again next frame, the icon stays) when another event's
   conversation was shown less than 5 s ago (single player) or the player is not among the valid
   targets.
3. On start: the speaker gets a forced `follow` order toward the closest valid target (normally the
   player) at top priority and turns to face them (it walks up to the player if needed); the
   speaker's interaction type is cleared (bubble and icon disappear); the dialog appears (§8).
4. When the conversation ends or is interrupted, the speaker is released: forced order cleared,
   its previous idle and go-to objectives are given back (EA §5.4.1).

Conversations without a speaker (`speakertag` empty, e.g. after a `TriggerAction` Examine or in
tutorials) show the dialog directly to their targets; the NPC is usually held by `NPCWaitAction`.

---

## 8. The conversation dialog

Construction, appending, buttons and network messages are EA §5.6–§5.7; this section collects the
player-visible behaviour and fills in what EA leaves to other specs.

### 8.1 Box and position

- An in-game message box (type `InGame`; TR §4.2 layout and slide animation): width = 30 % of the
  screen width, height = 20 % (`Regular`) or 15 % (`Small`, `Mission`) of the screen height, at
  least 512 × 256 / 512 × 128 px; inner frame restyled `DialogBox` (sliced frame, white at alpha
  229, text colour 228,217,167) with a black × 0.7 `OuterGlow` shadow 64 px (4 × 16 scaled) larger
  in each dimension (32 px on every side) behind it.
- Anchored top-centre; it **slides up from below the screen** to rest with its bottom 20 × GUI scale
  px above the top of the lower inventory area (CH §2), over 0.5 s (smoothstep); on close it slides
  **out to the right** over 0.5 s and is then removed.
- Event sprite (`eventsprite`): shown as the box's background icon at its natural size, to the left
  of the box (its left edge at inner-frame left − width / 1.25, vertically centred on the resting
  top edge), fading in with the slide; when an appended conversation changes the sprite, the old
  one fades out (× 0.9 per update) and the new one fades in over 0.5 s.
- **One box per message-box type is shown at a time** (oldest first, gui-layout §10.10). The
  conversation box shares the `InGame` type with mission-unlocked notices and other in-game boxes,
  so a new dialog waits behind such a box until it closes (derived; **UNVERIFIED** U5). The box is
  "open" for the conversation logic (controls locked, §8.4) even while it waits.

### 8.2 Content

Inside, a scrolling list (keeps space for the scroll bar) with one row per conversation text:
- **Portrait** ("chat head"): when the speaker has character info and no event sprite: a square of
  15 % of the row width with the speaker's head icon (head sprite, hair, beard and attachments, as
  the CH §5 step 3 head icon), centred, fitted.
- **Text**: rich text, wrapped, top-left, colour from the style; `\n` → newline,
  `[speakername]` → the speaker's display name, input placeholders → key names (EA §5.3). The
  speaker's **name is not shown** separately; vanilla texts that need it use `[speakername]`.
- **Option buttons** below the text (90 % wide, style `ListBoxElement`, green text, left-aligned,
  wrapped, min height 1.2 × text height); or, with no options, the **continue arrow** at the
  bottom-right (EA §5.6 step 7).
- No typewriter effect: the whole text appears at once. A new box's content appears with the
  slide; text appended to an open box fades in over 0.5 s (after 0.5 s when the list must scroll),
  option buttons over 1 s, and the list scrolls to the end over 0.5 s; the previous text turns
  dark grey × 0.8 and its buttons are disabled.
- There is no keyboard selection of options (no number keys); options need the mouse. The
  continue arrow also reacts to the Use key (or Select when Use is a mouse button) once 0.5 s have
  passed since it was created.

### 8.3 Closing rules

- Choosing an ending option closes the box (EA §5.2 "ending options"); other options keep it open
  and the follow-up conversation is appended.
- The continue arrow closes it, or only fades the arrow out (0.33 s) with `ContinueConversation`.
- Interruption closes every conversation box (EA §5.5 "Finished?").
- No auto-close timeout (unlike other in-game boxes) and **Escape does not close it** (Escape goes
  down the global chain, usually opening the pause menu, §5.3).
- It closes immediately if it is drawn while the current screen is not the game screen.
- Single player: if the box disappears some other way while the action still thinks it is open, the
  action resets and will open again (EA §5.4 step 3.2) — e.g. the speaker shows Talk again.
- Multiplayer client: another player's ending choice closes it after 2 s (EA §5.6).

### 8.4 Movement and the rest of the game while open

While any conversation box exists (queued or shown):
- the local player's input keys are reset every frame (no walking, using or aiming); the
  character's cursor is held at its position (with a tiny mouse-driven offset against AFK kicks).
  Single player additionally disables character controls from the action's update (EA §5.4 step
  3.2). The player therefore stops where they stand;
- the camera drops its cursor look-ahead and places the player at 40 % of the screen height
  (CAM §5);
- the tab menu cannot be opened and the crew list does not switch characters;
- conversations of other events cannot start (EA §5.4.2 step 2);
- `FadeToBlack` darkens the screen and hides the inventory while the flag of the last dialog is set;
- the game is **not paused**: the world, the speaker (walking to the player under its follow order)
  and enemies keep running.

Interruption (EA §5.5) ends it when the player dies or is incapacitated, the speaker dies, is
removed, or is incapacitated with the dialog open, or — unless `IgnoreInterruptDistance` — every
target is more than 300 px from the speaker (possible although the player cannot walk: pushed,
falling, the speaker dragged away). Derived note: the "speaker's AI does not allow campaign
interaction" test of EA §5.5 never interrupts in practice, because a speaker's type is `Talk` or
`None` at that point and both always allow it (§1.2).

### 8.5 Sounds

- Clicking an option or the continue arrow with the mouse: the default button click sound
  `Select` (`audio.md`). Pressing the continue arrow by key: no sound (the key path calls the
  button directly), only a green flash.
- The box, its slide, the text and the event sprite: silent. Force-said lines become chat messages
  (`ChatMessage` UI sound, chat.md §12) — in single player only when `ForceSayOnlyShowToOthers` is
  false.
- Markers (§6) and opening the campaign interface: silent. The upgrade refusal plays
  `PickItemFail` (§4.2).

---

## 9. Mission givers

### 9.1 How missions are offered

Missions are never accepted inside a conversation. An outpost NPC conversation is a scripted event
that, after the player has talked to the NPC, **unlocks** a mission in a location (EA §8); the
player then chooses it on the campaign map before leaving.

1. Outpost levels run the event set `outpostevents` (`leveltype="outpost"`, location types outpost,
   city, research, military, mine), whose children are biome- and difficulty-specific mission event
   sets (e.g. `missionevents.coldcaverns.start` with `eventcount="3"`). EV §4.
2. Each mission event is a short script: optional `SpawnAction` of an NPC (e.g. a `commoner` from
   `outpostnpcs1` tagged `missionnpc`, spawned on a `Human` waypoint of the outpost), a
   `ConversationAction` with `speakertag` (`outpostmanager` or the spawned tag),
   `dialogtype="Small"`, `endeventifinterrupted="false"`, then a `MissionAction` with a
   `missiontag` and `expireafter="3"`.
3. The speaker shows the Talk marker (§6) until the player uses it; the dialog has no options, so the
   continue arrow ends it (§8.3).
4. `MissionAction` unlocks one mission of the tag in a suitable location (EA §8.3–§8.5) and shows the
   `missionunlocked` in-game box (`[missionname]`, mission icon and colour; MI §4.5). It expires
   after 3 world steps if not done.
5. The player opens the campaign map — from the navigation terminal's undock prompt in an outpost
   (`engine-steering.md` / `round-flow.md` §7.6) or the end-round button — and ticks the mission in
   the destination's mission list (MI §5.1, §9.1). There is no separate mission board or terminal
   item in vanilla.

Other givers: examined objects (`missionevent_clownoutbreak`: an `Examine` flyer item opens a
speakerless dialog with options, two of which unlock a mission), story events.

### 9.2 Several mission events on one manager

When several active events use the same speaker (vanilla: up to three `outpostmanager` events at
once): the first event (in update order) claims the speaker with `Talk`; the others find it
offering Talk for another event and are blocked (equal priority 1, both waiting, EA §5.4). After
the first dialog closes, its event finishes (the `MissionAction` completes at once), the speaker
is released, and in the next ticks the next event claims it. The player sees the Talk marker come
back right after each dialog and talks to the manager once per mission (derived; U6).

---

## 10. Worked examples (vanilla data)

### 10.1 NPCs of the `outpost` configuration

`OutpostGenerationParameters.xml`, config `outpost`, NPC set `outpostnpcs1`
(`OutpostNpcs.xml`); spawn order and population: OG §2.4.1, §18. Entries with an interaction:

| NPC identifier | Type | Spawn point tags | Title key | Bubble / icon colour |
|---|---|---|---|---|
| `merchantoutpost` | Store (store key `merchantoutpost`) | `shop` | `npctitle.merchantoutpost` | 206,162,138 |
| `hrmanager` | Crew | `hr` | `npctitle.hrmanager` | 198,211,242 |
| `subupgradenpc` | Upgrade | `engineeringsubupgrades` (module flags shipyard/engineering) | `npctitle.subupgradenpc` | 106,250,115 |
| `subsalesnpc` | PurchaseSub | `engineeringsubsales` | `npctitle.subsalesnpc` | 169,212,187 |
| `outpostdoctor` | MedicalClinic | `doctor` (module flag `MedicalModule`) | `npctitle.outpostdoctor` | none / 245,105,105 |
| `merchantengineering` | Store | `engineeringstore` | `npctitle.merchantengineering` | Store |
| `merchantmedical` | Store | `medical` | `npctitle.merchantmedical` | Store |
| `merchantnightclub` | Store (only with a `nightclubcounter` point: `RequireSpawnPointTag`) | `nightclubcounter` | none (no title text) | Store |
| `merchantclown` / `merchanthusk` | Store, only when the clowns / husk cult faction matches | `clown` / `husk` | `npctitle.merchantclown` / `…husk` | Store |

All have `behavior="StayInHull"` (clown/husk merchants: `Passive`), so they stand at their spawn
point (§2.1 step 5). Managers (`outpostmanagercoalition`, … with tag `outpostmanager`), security,
reactor operator, farmer and commoners have no interaction type and no marker until an event
makes them a speaker.

Other configurations: `city`, `researchoutpost`, `miningoutpost`, `militaryoutpost`,
`newiapetus` and `uusiturcu` have the same service set with their own main merchant
(`merchantcity`, `merchantresearch`, `merchantmine`, `merchantmilitary` (+ `merchantarmory` in
city/military/newiapetus), `merchantnewiapetus`, `merchantuusiturcu`); `tutorialoutpost` has only
`merchanttutorial` (`SpecialNpcs.xml`). `merchantuusiturcu` has no own title text: its title falls
back to `npctitle.merchantcity` through its store list `merchantuusiturcu;merchantcity`. The
vanilla `armsdealer` prefab (Store) is not listed in any outpost configuration.

What the player sees, standing in the shop room at zoom 1 with the merchant 300 units away: the
merchant's name tag in the Store colour with title on a second line, the Store bubble 35 units left
of and 25 units above its head; no indicator (same hull, < 500 from the view centre). The HR
manager two rooms away: its Crew icon on its torso at full opacity (< 1000 units), visible through
the walls; hovering the icon shows its title. The doctor in the far medical module (2500 units):
red clinic icon at ≈ 0.48 opacity (lerp(0.3, 1, 0.25)), clamped to the screen edge with an arrow
if off screen. Moving the cursor onto the merchant and pressing E: the merchant turns to the
player, the store opens, the player cannot move; Escape or right-click closes it.

### 10.2 A manager mission conversation

`MissionEvents.xml` `missionevent_cargoany`: a `ConversationAction` with
`text="EventText.missionevent_cargo1.c1"`, `speakertag="outpostmanager"`, `dialogtype="Small"`,
`endeventifinterrupted="false"`, followed by `MissionAction missiontag="cargo" expireafter="3"`.

1. Event starts with the round (`missionevents.coldcaverns.start`). The conversation resolves
   `outpostmanager` through the outpost NPC table (§1.3) → the faction's manager; it waits for
   interaction → manager type `Talk` (white bubble and icon, hint `CampaignInteraction.Talk`).
2. The player presses E on the manager → follow order toward the player, the manager turns; box
   `Small` (≥ 512 × 128) slides up with the manager's portrait, the text and the continue arrow.
3. E again after 0.5 s (or a click) → option 0, the box slides out; the action finishes and
   releases the manager (its idle/go-to objectives return).
4. `MissionAction` → a cargo mission unlocked; the `missionunlocked` in-game box slides up after
   the dialog has slid out (same box type, §8.1) and auto-closes after 15 s.
5. On leaving, the map's mission list shows the cargo mission with a tick box.

### 10.3 An Examine conversation with options

`OutpostEvents.xml` `givingdirections`: `SpawnAction` of a `captain` NPC (tag
`givingdirections_captain`) on a path waypoint in a crew module; `TriggerAction` with
`target1tag` the captain, `target2tag="player"`, `radius="100"`, `waitforinteraction="true"` →
the captain gets `Examine`: yellow Examine icon when within 500 units with a clear line (no bubble,
normal SkyBlue name), hint `CampaignInteraction.Examine`. E on it → trigger; `NPCWaitAction` holds
the captain; a speakerless `ConversationAction` (`EventText.givingdirections.c1`, event sprite
`captain`: the picture appears left of the box and no portrait is drawn) with three options; the
nested conversations append to the same box; the last options end it.

---

## 11. Edge cases and quirks (reproduce)

1. Service type lost after the NPC was an event speaker (§2.2).
2. Counter position lost after a service interaction (§4.1).
3. The bubble ignores "campaign interaction available" (a merchant fighting a fire still shows it),
   the indicator ignores "custom interaction allowed" (a hostile-faction HR manager still shows its
   far icon although Use does nothing) — derived, U7.
4. No bubble for `MedicalClinic` and `Examine` (no style) → their name tags keep the normal colour.
5. The indicator uses the camera view centre for its range and C's position for its opacity.
6. Escape does not close a conversation; a queued conversation box locks controls while invisible.
7. The upgrade refusal line uses a 10 s wall-clock cooldown; the "upgrade purchased" line a 5 min
   wall-clock cooldown (`upgrade-store.md`).
8. `TutorialIconAction` `type="clear"` without a target does nothing (EA §10.33).
9. Interaction types are assigned only in campaign modes; the same prefab spawned in other modes has
   no marker.

---

## 12. Multiplayer (pointers only)

- Character spawn data carries the interaction type byte (§1.1), the merchant identifier for
  `Store`, and the faction; the client assigns the menu interaction itself.
- "Assign campaign interaction" character entity event: type byte (for `Talk`, `None` is sent to a
  client that may not start that conversation), require-consciousness flag, merchant identifier for
  `Store`. Item variant: per target clients.
- The server checks distance (250 px) before accepting store, upgrade and hire requests unless
  remote campaign interactions are allowed; the client closes the store at 225 px (§5.3).
- Conversation messages, responses and ignore rules: EA §5.7.
- Death prompt / round-start "HR manager" buttons open the crew tab without an NPC (multiplayer,
  permadeath / respawn flows).

---

## 13. Abyssal mapping (non-normative)

- Simulation (`abyssal-sim`): a `CampaignInteraction` component (type, merchant identifier, handler
  kind {service, start conversation, examine trigger}, hint key, requires consciousness, active
  conversation, health window disabled) plus the wait routine as a per-NPC state processed in the
  AI stage. Nothing here draws.
- `RenderSnapshot` / HUD snapshot: per character the type, "allowed", head and main-limb draw
  positions, title, hull; the UI crate (`abyssal-ui`) computes bubbles and indicators with the
  existing indicator primitive (`hud/character/indicators.rs`, CH §11.1).
- The campaign interface container and tab switching live in `abyssal-ui`; tab contents come from
  the specs listed at the top.
- Text keys come from the install (`abyssal-l10n`); no Abyssal strings are needed.

---

## 14. UNVERIFIED (running game checks)

| Id | Claim | Check |
|---|---|---|
| U1 | Bubble 35 left / 25 up of the head centre, 30 px wide at GUI scale 1, any zoom | Screenshot next to a merchant at zooms 0.5, 1, 1.5 at 1920 × 1080; measure the bubble's centre relative to the head and its width |
| U2 | Indicator hidden within 500 units of the view centre in the same hull, fades in over 100 units; 0.3 opacity beyond 3000 units; edge clamp at 0.4 W / 0.4 H with arrow | Walk away from the HR manager in a city outpost, screenshots every 100 units; read the icon's alpha and position |
| U3 | A service NPC used as an event speaker loses its service for the round | Trigger `healreaperstax` (`MainStoryEvents.xml`, doctor as speaker), finish it, then press E on the doctor: no clinic, no icon |
| U4 | After one store visit the merchant no longer returns to the counter | Shop once, walk out > 300 px, wait 60 s, observe the merchant |
| U5 | A conversation box waits behind an open `missionunlocked` box and controls stay locked meanwhile | Two manager mission events; talk again while the first notice is still shown |
| U6 | The manager's Talk marker returns right after each mission dialog (three in a row at a start outpost) | New campaign, first outpost, talk to the manager repeatedly |
| U7 | A hostile-faction HR manager: far icon drawn, no bubble, E does nothing; a hostile-faction merchant opens the store and says `dialoglowrepcampaigninteraction` | Console-set reputation of the outpost's faction to −80 |
| U8 | The store/crew/upgrade tabs do not pause single player | Open the store while a fire burns nearby; watch the fire spread |
| U9 | Keyboard continue (E) plays no click sound; mouse click plays `Select` | Listen in a manager dialog |

---

## 15. Test plan

Unit tests (hand-written fixtures: a minimal NPC set XML with one prefab per interaction type and a
`storeidentifier` list, a minimal style fixture with bubble/icon styles, a two-hull test outpost):

1. Assignment (§2.1): campaign vs non-campaign mode; store key from the list / identifier; health
   window disabled per type; hint key per type; forced go-to with the stay position.
2. Hostility and availability (§1.2): every type × hostile/not hostile × incapacitated × each busy
   objective; `Store`/`Examine` stay allowed when hostile.
3. Talk overwrite and release (§2.2): service type replaced by Talk, `None` afterwards; priority
   blocking between two conversations on one speaker (EA §5.4).
4. Wait routine (§4.1): each end condition (300 px, removed, order changed, busy, incapacitated)
   closes the interface and clears the forced order; not restarted while running.
5. Window selection (§4.2): each type → tab; upgrade refusal with a pending switch (line cooldown
   10 s, sound every time); hostile merchant line.
6. Campaign interface (§5): open/close hooks, chat box restore, Escape/right-click, pause only on the
   map tab, controls disabled while shown, HUD indicators suppressed.
7. Bubble geometry (§6.2): position/scale at zoom 0.5/1/2; gates (focused, zoom ≤ 0.4, no info,
   not allowed, missing style); name colour from the style.
8. Indicator (§6.3): range start 500/100 by hull; Examine range and LOS; alpha formula at d = 500,
   1000, 2000, 3000, 5000; label hover radius; off-screen clamp and arrow (shared with CH §11.1
   tests).
9. Item icons (§6.6): Examine and Cargo, cleared on pickup.
10. Dialog (§8): box size per dialog type and minimum; queueing behind another in-game box; key
    continue after 0.5 s only; no Escape close; controls reset while queued or shown; camera
    target at 40 % height.
11. Mission events (§9.2): three events on one speaker unlock three missions in order with one
    interaction each.

Install tests (`#[ignore]`, `ABYSSAL_GAME_DIR`): every vanilla prefab with an interaction type
resolves its style(s), its `CampaignInteraction.<type>` key and a title (direct or fallback; the
night-club merchant has none); the §10.1 table regenerated from the data; every `speakertag` in
`MissionEvents.xml` resolves to an outpost NPC table key of some vanilla NPC prefab.

Screenshot parity (1920 × 1080, GUI scale 1): a city outpost with the merchant near the player
(bubble), the HR manager off screen (edge icon and arrow), the manager dialog open (`Small` box,
portrait, continue arrow), an Examine event dialog with an event sprite and three options.

---

## Decisions for the user

1. **Marker visibility.** The user asked for "markers above key characters and dialogues". Vanilla
   draws the near marker beside the head (not above it), only together with the name tag, and the
   far indicator on the torso only beyond 500 units of the view centre in the same room. Options:
   (a) reproduce vanilla exactly (default; required for screenshot parity); (b) add an Abyssal
   option (off by default) that, for example, always draws the indicator icon above the head of
   service and Talk NPCs. Recommendation: (a), with (b) only if the user wants it after seeing (a).
2. **Quirks that hurt play** (§11 items 1–2: a doctor/merchant losing its service or counter spot
   after an event or a visit). Default: reproduce (behaviour parity, AGENTS §5). An Abyssal tweak
   (like the existing `AiTweaks` switches, on or off by default as the user decides) could restore
   the prefab's type and stay order afterwards. Raise with the user; nothing is decided here.

---


**Decided 2026-12-21 (coordinator, design questions delegated by the user).** 1: (a) exact
vanilla markers (beside the head near, the off-screen indicator far), for screenshot parity.
2: Abyssal switches in the style of `AiTweaks`, **on by default** (as for the other
play-hurting AI quirks the user asked to fix): a service NPC gets its service type back when an
event releases it as a speaker, and a merchant returns to its counter after a store visit; off
= the original's behaviour exactly.
## Cross-spec findings (applied 2026-12-21)

Applied 2026-12-21 after checking the reference: `outpost-generation.md` §18.4 (table keys; campaign-only
assignment), `character-hud.md` §12.3 and §11.6, `gui-layout.md` §10.10, `ai-human.md` §11.10
(controller query). The `event-actions.md` §5.5 item belongs to the events agent (not applied here).


- `outpost-generation.md` §18.4: name the outpost NPC table keys (`outpostnpc`, the prefab
  identifier, every prefab tag; §1.3) and note that the interaction type is assigned only in
  campaign modes.
- `character-hud.md` §12.3: the bubble offset "(−35, −25)" is in the y-down draw space; in world
  terms it is 35 left and 25 **up** (§6.2). §11.6: the indicator is drawn at the draw position (main
  limb) in offset mode, and the "allowed" check applies to the bubble only.
- `event-actions.md` §5.5: add the note that the speaker-AI interruption test cannot fire for
  `Talk`/`None` speakers (§8.4).
- `gui-layout.md` §10.10: the `InGame` box layout and animation are in `tutorial-runtime.md` §4.2;
  conversations and notices share the one-per-type queue (§8.1).
- `ai-human.md`: add "campaign interaction available" (§1.2) to the controller queries.

---

## Ledger notes (applied 2026-12-21)

`ledger/gamesession.toml`:
- `Barotrauma/BarotraumaClient/ClientSource/GameSession/GameModes/CampaignMode.cs`: `todo` →
  `studying`, source `reference`, notes "NPC menu interaction → campaign interface tab, chat box
  handling. (spec: docs/specs/npc-interactions.md §4.2, §5)".
- `Barotrauma/BarotraumaShared/SharedSource/GameSession/GameModes/CampaignMode.cs`: notes add
  "Interaction types, hostility/blocking rules, NPC interaction handler and wait routine, menu
  interaction assignment. (spec: docs/specs/npc-interactions.md §1–§4)".
- `Barotrauma/BarotraumaClient/ClientSource/GameSession/GameModes/SinglePlayerCampaign.cs`: notes
  add "campaign interface close keys, pause only on the map tab, controls disabled while shown
  (npc-interactions.md §5.2–§5.3)".
- `Barotrauma/BarotraumaShared/SharedSource/GameSession/GameModes/MultiPlayerCampaign.cs` and the
  client file: notes "campaign interaction distance 250 / client store close 225
  (npc-interactions.md §5.3, §12)".
- `Barotrauma/BarotraumaShared/SharedSource/GameSession/UpgradeManager.cs` and the client file:
  notes add "upgrade refusal line and sound (npc-interactions.md §4.2)".

`ledger/screens.toml`:
- `Barotrauma/BarotraumaClient/ClientSource/Screens/CampaignUI.cs`: `todo` → `studying`, source
  `reference`, notes "Container, tabs and tab selection hooks. (spec: docs/specs/npc-interactions.md
  §4.3, §5.1)".

`ledger/characters.toml`:
- `Barotrauma/BarotraumaClient/ClientSource/Characters/CharacterHUD.cs`: notes add "interaction
  indicators, item icons, objective-entity hook, HUD gates with the campaign interface
  (npc-interactions.md §6.3, §6.6–§6.7)".
- `Barotrauma/BarotraumaClient/ClientSource/Characters/Character.cs`: notes add "interaction bubble
  beside the head, name colour from the style, control reset while a dialog is open
  (npc-interactions.md §6.2, §8.4)".
- `Barotrauma/BarotraumaShared/SharedSource/Characters/Character.cs`: notes add "campaign
  interaction state, custom interaction allowed, hover hint (npc-interactions.md §1.2, §3)".
- `Barotrauma/BarotraumaShared/SharedSource/Characters/HumanPrefab.cs`: notes add "interaction type
  and store key assignment (npc-interactions.md §2.1)".
- `Barotrauma/BarotraumaShared/SharedSource/Characters/AI/HumanAIController.cs`: notes add
  "campaign interaction availability, service NPCs ignore faction hostility in friendly outposts
  (npc-interactions.md §1.2)".
- `Barotrauma/BarotraumaShared/SharedSource/Characters/AI/NPCConversation.cs`: notes "chatter flags
  `CampaignNPC.<type>`, `OutpostNPC` (npc-interactions.md §6.5; chatter itself: ai-human.md §17.2)".

`ledger/events.toml`:
- `Barotrauma/BarotraumaClient/ClientSource/Events/EventActions/ConversationAction.cs`: notes add
  "player-side dialog behaviour, queueing, sounds (npc-interactions.md §8)".
- `Barotrauma/BarotraumaShared/SharedSource/Events/EventActions/ConversationAction.cs`,
  `.../TriggerAction.cs`: notes add "Talk/Examine assignment and its effect on service NPCs
  (npc-interactions.md §2.2–§2.3)".

`ledger/gui.toml`:
- `Barotrauma/BarotraumaClient/ClientSource/GUI/GUIMessageBox.cs`: notes add "conversation box
  restyle, background icon placement and fade (npc-interactions.md §8.1)".
- `Barotrauma/BarotraumaClient/ClientSource/GUI/GUI.cs`: notes add "indicator offset mode as seen
  for interaction icons (npc-interactions.md §6.3)".

`ledger/map.toml`:
- `Barotrauma/BarotraumaShared/SharedSource/Map/SubmarineInfo.cs`: notes add "outpost NPC table
  keys (npc-interactions.md §1.3)".

`ledger/items.toml`:
- `Barotrauma/BarotraumaClient/ClientSource/Items/Item.cs`, `Barotrauma/BarotraumaShared/SharedSource/Items/Item.cs`:
  notes add "item interaction type and icon style (npc-interactions.md §6.6)".

---

## Implementation status (Abyssal)

2026-12-21: §6.2 `Talk` bubbles (characters with a drawn name tag, zoom > 0.4), §6.3
interaction indicators for `Talk`/`Examine` NPCs and the tutorial icon list (no labels yet; the
`Examine` line-of-sight test is not done), §7 step 2 (Use on a focused NPC offering an
interaction calls `Simulation::event_interact`) and §8 (the dialog, its closing rules, locked
controls, sounds) are implemented in `crates/abyssal-ui/src/hud/events/` and
`crates/abyssal/src/view/events.rs`. The rest below is not. Available building blocks: the indicator primitive and
broken-item icons (`crates/abyssal-ui/src/hud/character/indicators.rs`, CH §11.1, §11.4), name
tags (CH §12.3), focus finding and the interaction chain without custom interactions (INT), outpost
generation without NPC spawning (OG §26). Prerequisites in order: NPC spawning (OG §18), the events
engine (being written), the campaign session (round flow, ADR 0021), then §2–§6 here; the windows
need `store.md` and the other tab specs.

2026-12-21 (outpost NPCs agent): **§1–§6 implemented** for campaign rounds.
- Simulation (`crates/abyssal-sim/src/sim/npcs.rs`): the interaction types (§1.1, wire order),
  the `OutpostNpc` component (service type, merchant identifier, health window disabled, stay
  order, identity hash), the effective type (events' `Talk`/`Examine` overwrite the service,
  §2.2–§2.3), "allowed" with the hostile-faction rule from the campaign's reputations and
  "available" with the busy objectives (§1.2), the focus preference 0.9 × distance (§3), the
  health window refusal (§2.1 step 3), the NPC interaction handler with the wait routine
  (§4.1: forced `wait` order, facing, 300 px, busy, player incapacitated; the client is told
  when it ends), the stay-at-counter forced go-to (§2.1 step 5) through the new forced order
  of the objective manager (`ai-human.md` §11.9). Both "Decided" switches exist as
  `NpcTweaks` (on by default): service restored after an event released the speaker, merchant
  back to its counter after a visit; off = the original.
- Client (`crates/abyssal/src/view/events.rs`, `npcs.rs`, `hud.rs`): bubbles for every type with a
  style while allowed, indicators for every type (no "allowed" check) with the NPC's title as
  label (§6.1–§6.3), name colour from the bubble style, full name-tag alpha, the title on the
  name tag and in the hover texts, the green hover hint `CampaignInteraction.<type>` (§6.4).
  Use on a merchant opens the store with its store key and faction (`store.md` §3.8); the store
  closes when the wait routine ends. Crew, Upgrade, PurchaseSub and MedicalClinic open their
  windows (`campaign-ui/02`–`04`, since 2026-12-22; `crates/abyssal/src/view/services/`), which close
  with the wait routine too; the upgrade NPC refuses while another submarine is chosen (§4.2).
- The map tab (§5) exists since 2026-12-22 as its own screen with its pause rule and right-click
  closing (`campaign-ui/01-campaign-map.md` status).
- Not yet: one container for all tabs (§5: the store is a screen of its own), `dialoglowrepcampaigninteraction` (§4.2), `CampaignNPC.<type>` chatter flags (§6.5), the speaker's
  forced follow order and release (§7 steps 3–4, events engine), multiplayer (§12).
- Icons over NPCs, items and cargo waiting to be taken (§6.3, §6.6) need a free line of sight
  (2026-12-22, `view/events.rs`, `sim::npcs::clear_line_between`, `supplies/cargo.rs`).
- Items (2026-12-22): a waiting `TriggerAction` gives its items `Examine` (`events::item_examinable`):
  campaign-gated items become focusable, the normal interaction is blocked, the hover text is
  `CampaignInteraction.Examine`, the icon is drawn; test `the_notice_board_offers_a_job`
  (`outpost_reactions_install`).
- Tests: `cargo test -p abyssal-sim --test outpost_npcs`, `cargo test -p abyssal --bin abyssal
  view::npcs`, `cargo test -p abyssal-ui markers`; install: `cargo test -p abyssal-ui --test
  npc_markers_install -- --ignored`, `cargo test --release -p abyssal-world --test
  outpost_npcs_install -- --ignored --nocapture`.
