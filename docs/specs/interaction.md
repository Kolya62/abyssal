# Character–item interaction (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79. Describes how a character
(mainly the player-controlled one) finds, selects, picks, uses and lets go of items:
the inputs that matter, focus finding under the cursor, the reach and line-of-sight
tests, the per-tick interaction update, the generic "interact with an item" routine and
which components react to it, the selected-item state over time, the `Ladder` and
`Controller` components in full, using held and selected items, the hooks into picking
and dropping (`inventory.md`), repair hooks, and the boundary of the machine interfaces
(item GUI frames), which get their own spec.

Not here: animation of climbing and of using items (`animation.md` §10, §12; this spec
only decides *when* a ladder or item is held), inventory operations (`inventory.md`),
container rules (`item-containers.md`), door state (`doors.md` §5.3), signal outputs of
controllers (`signal-components.md` §25.4), turret aiming (`turrets.md` §4), weapons
(`handheld-weapons.md`), the UI of each machine (§14), HUD drawing, the wire format of
input messages (networking spec), AI behaviour (AI spec).

Written in our own words; no code copied. "Derived" = follows from reading the reference
source; nothing here has been traced in the running game yet (§19 says what to check).

Related: `key-bindings.md` (input types, defaults, hit/held), `game-loop.md` (tick order),
`animation.md`, `ragdoll.md`, `physics.md` (units, coordinate spaces), `inventory.md`,
`item-containers.md`, `doors.md`, `signals.md`, `signal-components.md`, `turrets.md`,
`status-effects.md`, `character-params.md` (`caninteract`, `canclimb`, `caneat`).

Path abbreviations: `S/` = `Barotrauma/BarotraumaShared/SharedSource/`,
`C/` = `Barotrauma/BarotraumaClient/ClientSource/`,
`V/` = `Barotrauma/BarotraumaServer/ServerSource/`.

## Sources

- `S/Characters/Character.cs` (constants, selection state, input queries, `Control`,
  can-interact tests, inventory access, interaction update, forced deselection,
  attached-to-controller rules, `StopClimbing`)
- `C/Characters/Character.cs` (local input sampling, camera offset, focus finding:
  interactables in range, closest item, character at cursor, closing HUDs)
- `C/Characters/CharacterHUD.cs` (focused-item overlay and hover texts; hooks only)
- `C/Characters/CharacterNetworking.cs`, `V/Characters/CharacterNetworking.cs`,
  `S/Characters/CharacterNetworking.cs` (input flags, interact target id; hooks only)
- `S/Items/Item.cs` (interactable test, triggers, `TryInteract`, `Use`, `SecondaryUse`,
  secondary items, camera offset multipliers, removal), `C/Items/Item.cs` (active HUDs)
- `S/Items/ItemPrefab.cs` (interaction attributes, triggers, `GrabWhenSelected` default)
- `S/Items/Components/ItemComponent.cs`, `C/Items/Components/ItemComponent.cs` (pick and
  select keys and flags, required items and skills, use defaults, GUI frame loading)
- `S/Items/Components/Ladder.cs`, `C/Items/Components/Ladder.cs`
- `S/Items/Components/Machines/Controller.cs`, `C/Items/Components/Machines/Controller.cs`
- `S/Items/Components/Holdable/Pickable.cs` (timed pick loop, progress bar hook),
  `S/Items/Components/Holdable/Holdable.cs` (use/secondary use summary)
- `S/Items/Components/Signal/ConnectionPanel.cs`, `S/Items/Components/Machines/Fabricator.cs`,
  `C/Items/Components/Machines/Deconstructor.cs`, `S/Items/Components/RemoteController.cs`,
  `S/Items/Components/Signal/CircuitBox.cs`, `C/Items/Components/Signal/Terminal.cs`,
  `C/Items/Components/Machines/OutpostTerminal.cs`, `S/Items/Components/Door.cs`,
  `S/Items/Components/ItemContainer.cs`, `S/Items/Components/Repairable.cs`
  (their `Select`/`Pick`/`Use` overrides, summarised in §6.3, §10.3)
- `S/Characters/Animation/AnimController.cs`, `HumanoidAnimController.cs` (ladder
  release, stacked ladders, grab-when-selected trigger, timed-pick reach)
- `S/Characters/Limb.cs` (lower-body and arm limb groups)
- `S/Map/Submarine.cs` (visibility ray, strict rectangle test), `S/Map/MapEntity.cs`
  (highlight clearing, hidden flag)
- `S/Screens/GameScreen.cs`, `C/Screens/GameScreen.cs` (where highlight clearing, item
  HUD update and the camera run)
- `C/PlayerInput.cs`, `S/PlayerInput.cs` (`Key` hit/held state)
- `C/GUI/HUDLayoutSettings.cs` (closing a HUD by clicking outside)
- `S/Utils/ToolBox.cs` (legacy input names)
- `S/Settings/GameSettings.cs` (aim assist default)
- Install: `Content/Items/Ladder/ladder.xml`, `Content/Items/Command/command.xml`,
  `Content/Items/Weapons/railgun.xml` (periscope), `coilgun.xml`,
  `Content/Items/Misc/misc.xml` (bunk), `Content/Items/Fabricators/fabricators.xml`
  (deconstructor controller), `Content/Items/Button/button.xml`,
  `Content/Items/Containers/containers.xml`, `Content/Items/Tools/tools.xml` (crowbar),
  `Content/Submarines/Humpback.sub`, `config_player.xml`; survey of all item XML (§1.2,
  §14.1).

---

## 1. Terms and data

### 1.1 Interaction state of a character

| Field | Meaning |
|---|---|
| **selected item** | The primary item the character operates (a machine, a container, a periscope). At most one. |
| **selected secondary item** | An item held *together with* a primary one: ladders and controllers flagged `issecondaryitem` (bunks, chairs). At most one. |
| **selected character** | A character being dragged, treated or searched (§12). |
| **focused item / focused character** | What the cursor points at this tick (§4). On the server, taken from the client's input message (§2.4). |
| **picking component** | The `Pickable` whose timed pick runs for this character (`inventory.md` §7.2). |
| **view target** | An entity the camera follows instead of the character (set by controllers, §9.5); cleared at the start of each `Control` call. |
| **disable-interact flag** | When set, the next interaction update is skipped once and the flag cleared. |

*Secondary item* is a property of the item, fixed after load: it has a `Ladder`
component, or its first `Controller` has `issecondaryitem="true"`.

*Has selected any item* = primary or secondary set. *Is any selected item (x)* = x is the
primary or the secondary.

### 1.2 Item prefab attributes read here

All on the `<Item>` element, case-insensitive, not saved (prefab only) unless noted.

| Attribute | Default | Use |
|---|---|---|
| `interactdistance` | 120 (px) | Reach (§3.4). 0 = cannot be interacted with unless it has triggers. |
| `interactpriority` | 0 | Parsed and exposed, **never read** by focus or interaction code in 1.15.40.0 (no vanilla item sets it). Abyssal must parse and ignore it. |
| `interactthroughwalls` | false | Skip the line-of-sight test (§3.5). Vanilla: 29 items (turrets, hardpoints, …). |
| `requirebodyinsidetrigger` | true | With triggers: the body must be inside a trigger (§3.4). Vanilla false: 15 (doors with buttons, loose panels/vents, docking ports). |
| `requirecursorinsidetrigger` | false | With triggers: focus only when the cursor is inside a trigger (§4.3) and the trigger-based LOS fallback (§3.4 step 12). Vanilla true: 5. |
| `requirecampaigninteract` | false | Focus only while a campaign event assigned an interaction type to the item (§4.2). |
| `<trigger x y width height>` children | none | Interaction rectangles, px, relative to the item rect top-left, y up; width/height 0 → the item rect's size (§3.3). |
| `grabwhenselected` | true iff the item XML has a direct `<ItemContainer>` child and no direct `<Body>` child | The selecting character puts a hand on the item (§7.3). |
| `disableitemusagewhenselected` | false | While selected (primary or secondary), held and worn items are not used (§10.1). |
| `focusonselected` | false | The camera may follow this item when a controller focuses it (§9.5). |
| `offsetonselected` | 0 | Camera offset amount for a focused item (§9.8). |
| `isshootable` | false | Use is triggered by the Shoot input instead of Use (§10.1). Forced true by these components when they are constructed: `RangedWeapon`, `MeleeWeapon`, `RepairTool`, `Sprayer`, `Wire`, `Turret`. |
| `requireaimtouse` | false | Use needs the Aim input held. Overridden at component construction: `RangedWeapon`, `MeleeWeapon`, `RepairTool` re-read the item attribute with default **true**; `Sprayer` forces true; `Turret` forces false. |
| `requireaimtosecondaryuse` | true | Secondary use needs Aim held. |
| `pickdistance` | – | Present on 38 vanilla items; **not read anywhere** (legacy, ignored). |

Instance properties (saved with the item): `noninteractable`, `nonplayerteaminteractable`
(both false), `offsetonselectedmultiplier` (1.0). Hidden = hidden in game, disabled
entity, or hidden by a linked entity.

### 1.3 Component attributes read here

On any item component element:

| Attribute | Default | Notes |
|---|---|---|
| `canbepicked` | false | Forced true for every `Pickable`-derived component (holdables, weapons, wearables, …) after reading and again on reset/load, whatever the XML says. `Planter` changes both flags at runtime. |
| `canbeselected` | false | `Repairable` forces it true. |
| `pickkey`, `selectkey` | `Select` | Input type name, case-insensitive. Legacy names: `Action`/`ActionHit` → `Use`, `Secondary`/`SecondaryHit` → `Aim`. An unknown name logs an error and leaves `Select`. Vanilla: `selectkey="Action"` on 176 connection panels and 60 repairables; `pickkey="Use"` on 69 holdables (detachable wall items), `pickkey="Action"` on 26 doors (crowbar). |
| `pickingtime`, `pickingmsg` | 0, "" | Timed pick (`inventory.md` §7.2) and its progress bar text (§11.2). |
| `msg` | "" | Hover hint text tag (UI hook). |
| `characterusable` | false | Base use succeeds only if true (§10.2). |
| `autoactivateonuse` | true (saved) | Item use calls this component (§10.2). |
| `deleteonuse` | false | Remove the item after a successful use. |
| `drawhudwhenequipped` | false | Show this component's interface while the item is equipped (§14.2). |
| `<RequiredItem>`/`<RequiredItems>` children | none | Relation `Equipped`, `Picked`, `Contained`, `Container` (§3.8). |
| `<RequiredSkill identifier level>` | none | §3.8. `inheritrequiredskillsfrom="<component name>"` shares another component's list. |

### 1.4 Constants

| Name | Value | Where |
|---|---|---|
| Max character interaction distance | 200 px | §3.6 |
| Max highlight (focus) distance for characters | 150 px | §4.4 |
| Max drag distance | 200 px | §12 |
| Default item interact distance | 120 px | §1.2 |
| Body probe points | collider + 20 px "up", collider − 60 px | §3.4 |
| Secondary-item reach | 0.75 × arm length (humanoids) | §3.4 |
| Cursor-follow margin | 40 px | §3.4 step 10, `animation.md` §3.7 |
| Focus refresh interval | 0.05 s; 0.2 s after a HUD closed | §4.1 |
| Aim assist default | 0.05 (`config_player.xml` `aimassistamount`), × 1.5 in water | §4.3 |
| "Directly on the item" threshold | normalised distance 2 | §4.3 |
| Stacked-ladder threshold | 16 px | §8.4 |
| Controller re-check interval | 1.0 s | §9.4 |
| Controller toggle use spacing | 0.1 s | §9.5 |
| Attached-user teleport speed | 8 per s (≈ 0.125 s) | §9.4 |
| Flip lock after leaving a controller | 0.5 s | §9.6 |

---

## 2. Inputs

### 2.1 Input types used here

Defaults are `key-bindings.md` §2 (QWERTY, layout-converted). *Hit* fires once
(keyboard on press, mouse buttons on **release**); *held* while down
(`key-bindings.md` §3.2).

| Input | Default | Role in interaction |
|---|---|---|
| `Select` | primary mouse | Pick/select key of most components (§6); deselect by re-selecting (§6.2). |
| `Use` | E | Pick/select key of tool-gated components (wiring, repair, detaching); held → use held items (§10). |
| `Aim` | secondary mouse | Held → secondary use, aiming; blocks every non-ladder interaction (§6.1). |
| `Shoot` | primary mouse | Held → use of shootable items (§10). |
| `Deselect` | secondary mouse | Hit → drop the selected item / non-ladder secondary item (§5.3). |
| `Grab` | G | Hit → drag a focused character / stop dragging (§12). |
| `Health` | H | Hit → treat a focused character, or close the selected item (§5.3, §12). |
| `Ragdoll` | Space | Held → ragdoll (`ragdoll.md` §9.3); deselects (§7.2). |
| `Up`/`Down` | W/S | Climb; auto-grab ladders (§8.2). |
| `Left`/`Right` | A/D | Let go of a ladder (§8.5). |
| `Crouch` | Left Ctrl | (`animation.md` §4.3) |
| `DropItem` | unbound | Hit → drop one held item (§10.4). |
| `ShowInteractionLabels` | Left Alt | Held → label mode replaces cursor focus (§4.6). |
| `ToggleRun` | unbound | Hit → toggle "run" (Run then reads as held). |
| `ScrollUp`/`ScrollDown` | wheel | Sprite depth editing of attachable holdables (§10.3). |

With the defaults `Select` = `Shoot` (primary mouse) and `Aim` = `Deselect` (secondary
mouse); §2.2 and §5.3 contain the rules that keep these from colliding.

### 2.2 Sampling for the locally controlled character (client, single player)

Runs at the start of the controlled character's own per-tick work (§15 step 1):

1. If controls are disabled for this tick, an input-blocking menu is open, or a
   conversation dialog is open: every input is reset (hit and held false); with a menu
   or dialog the cursor is put at the character position plus the mouse movement clamped
   to 10 px (keeps AFK detection quiet). Skip to the close-HUD check (step 9).
2. Remember "was firing" if Aim and Shoot were both held last tick.
3. Sample every input (hit/held per `key-bindings.md` §3.2). `Attack` and `Shoot` read as
   not hit/not held while the cursor is over a UI element.
4. If the cursor is over the character's inventory, Aim is not held, and the inventory is
   drawn: reset `Use`, `Shoot` and `Select` if they are bound to the primary mouse button.
5. Label mode = `ShowInteractionLabels` held and no held holdable is being placed (free
   placement of attachables uses the same key). In label mode the focused item is the
   label under the cursor (§4.6).
6. If "was firing" and Shoot is no longer held: reset `Select` if bound like `Shoot`,
   reset `Use` if bound like `Shoot`; clear "was firing". (Releasing the fire button must
   not also select an item.)
7. Camera offset and cursor (§9.8, §14.3); `ToggleRun` hit flips run.
8. **Interaction update** (§5) with the cursor in sim units.
9. Unless an input-blocking menu is open: if the selected item has an active interface
   frame that closes by clicking outside and the close test passes (§14.3), or the view
   target is a `focusonselected` item and Escape was hit: a multiplayer client emulates a
   `Deselect` hit (so the server deselects too); focus is cleared, the focus timer set to
   0.2 s, and the selected item cleared.

### 2.3 Remote players on the server

The server does not sample keys; it reads the latest dequeued input flags of the
client's character (16-bit set: Left, Right, Up, Down, FacingLeft, Run, Crouch, Select,
Use, Aim, Attack, Ragdoll, Health, Grab, Deselect, Shoot). Derived answers:

- held: the flag is set (Select and Deselect are **never** held on the server);
- hit for Left/Right/Up/Down/Crouch/Use/Shoot/Ragdoll: set now and not set in the
  previous dequeued input;
- hit for Select/Deselect/Health/Grab: the flag is set (the client sets these flags from
  *hits*);
- hit for Run: set now **and** set before (inverted edge; quirk, nothing in interaction
  reads it);
- other inputs: never hit or held.

At the end of `Control` (§10) every remotely controlled character's key hits are
cleared.

### 2.4 Network hooks (format: networking spec)

The client's input message carries the flags above and an **interact target id**, chosen
in this order: the focused character if it has a campaign interaction and Use is held;
the focused character if it is a pet and Use is held; the focused item if not dragging an
item to the world and neither Grab nor Health is set; else the focused character. When a
message with Use, Select, Deselect, Health or Grab arrives, the server sets the
character's focus from that id (item → focused item, character → focused character,
none → both cleared). The server's interaction update then runs with that focus (§15).

### 2.5 Inverted controls

While the character has an affliction of type `invertcontrols`, the *held* state of
Left/Right and Up/Down is read swapped (hits are not swapped). Applies to local and AI
characters; not to the server's remote-player flags.

---

## 3. Predicates

### 3.1 Character-level gates

- **Allow input**: not removed, not incapacitated, stun ≤ 0.
- **Can interact**: allow input, the species param `caninteract`, and not both hands
  disabled.
- **Can eat**: non-humanoid, `caneat`, allow input, has a head limb.
- **Can climb**: `canclimb` (or a status-effect override) and can interact.

### 3.2 Item interactable by a character

`inventory.md` §6.13 (editors: always; hidden: never unless asked; a held item's
component may bypass; player team: neither non-interactable flag; others: not
`noninteractable`). The bypass hook returns false for every component in 1.15.40.0 (no
override exists in the reference); it is kept as an extension point for the mod API.

### 3.3 Triggers

Transformed trigger of an item (world or sub-local, same rule): x = item rect left +
trigger x × item scale; y = item rect top + trigger y × item scale; width = trigger width
× scale, or the item rect width if 0; height likewise with the rect height (all truncated
to integers). Mirrored items: flipped x → the rectangle is mirrored inside the rect
horizontally (x = rect left + (rect right − transformed right)); flipped y → mirrored
vertically about the rect (y = rect top + (rect bottom − transformed bottom), bottoms =
top − height).

*Inside a trigger* (point p, world space): some transformed trigger contains p
**strictly** (left < x < right, bottom < y < top). An item without triggers is never
"inside".

### 3.4 Can interact with an item (`canInteractWith(item)`)

Returns yes/no and a **distance** used by ladders (§8.2). Order matters:

1. Hidden: treated as not hidden in the sub editor.
2. The item has a controller whose user is this character with "force user to stay
   attached", and the item is this character's primary or secondary selection → **yes**.
3. Hidden (and hidden items not allowed) → no.
4. Not *can interact* (§3.1) or not interactable (§3.2) → no.
5. The item is in an inventory → the answer is *can access that inventory*
   (`inventory.md` §6.13).
6. A wire without its own connection panel: locked → no; hidden-in-game wires in the game
   screen → no; if one end is connected to the selected item → yes iff the other end is
   free; if the selected item's connection panel lists it as disconnected → yes iff both
   ends are free. (Wiring spec owns the rest.)
7. Linked display: if checking links and the item is marked *display side by side when
   linked*, for each linked item not contained in this item: if it passes this test
   (without link checking) → **yes** with its distance.
8. Interact distance 0 and no triggers → no.
9. A `Pickable` of the item held by another living character → no.
10. The selected item's or a held item's remote controller targets this item → **yes**
    (checks the right hand, then the left hand).
11. Body probe: "up" = the collider's up axis (for ragdolls whose sprite sheet is
    horizontal, the collider's −x axis), rotated by the collider angle. Upper point =
    character position + 20·up, lower point = character position − 60·up (px, plus the
    character's submarine position when inside one → world). *Inside trigger* = either
    point inside a trigger (§3.3). Items with triggers and `requirebodyinsidetrigger`
    → no unless inside.
12. Distance: interaction rect = the item's world rect taken as an ordinary rectangle
    (left, bottom = top − height, width, height). Probe point = the rect's integer centre
    clamped **per axis** between the lower and upper points (a box clamp, exact for an
    upright character). If the rect contains the probe point (half-open: left ≤ x <
    right, bottom ≤ y < top) the distance is 0; otherwise the Euclidean distance from the
    probe point to its nearest point on the rect.
13. Reach: r = the item's interact distance; for humanoids that hold a secondary item, or
    when the item itself is a secondary item, r = min(r, 0.75 × arm length in px)
    (`animation.md` §7.3; vanilla human ≈ 42.9 px). Distance > r and the item's interact
    distance > 0 → no. (An item with distance 0 but triggers passes on its triggers
    alone.)
14. With a secondary item held and this item not secondary: a controller with a fixed
    direction that differs from the character's facing → no; if the held secondary
    item's controller controls the pose (§9.1), an item behind the character's back by
    more than the cursor-follow margin (40 px, compared in sim units against the item
    position converted into the character's space) → no.
15. Line of sight, unless the item `interactthroughwalls`, in the sub editor, inside a
    trigger, or the distance ≤ 0.1 px: cast the visibility ray (§3.5) from the character
    to the item position (converted between submarine spaces as in `physics.md`).
    The hit is *acceptable* if nothing was hit, the hit body belongs to this item (its
    body, a component body, or the last hit fixture's owner), the hit item has an open
    door, or the hit item has a selective collider that lets this character through.
    - Acceptable → yes.
    - Not acceptable and the item has `requirecursorinsidetrigger`: for each trigger, cast
      a ray to the point of the trigger (as a sim-space rectangle in the character's
      space) nearest to the character; any acceptable → yes; else no.
    - Otherwise → no.
16. → yes.

### 3.5 Visibility ray

A ray cast through the physics world from start to end (sim units). Start and end closer
than 0.1 m (squared distance < 0.01) → no hit. Fixtures considered: only those in the
level, wall or repairable-wall collision categories, and not: sensors, level geometry
(ignored for interaction), hull fixtures, ruin-room bodies, vine branches, platforms and
stairs, and wall sections whose body is disabled (gaps in damaged walls). The closest
hit by ray fraction wins; the hit position, fraction, fixture and normal are remembered
for callers (camera §9.8).

### 3.6 Can interact with a character

No if it is this character, this character is removed, the other is disabled, cannot be
selected (removed), or is invisible (timer > 0); no if the other has no health window,
is not draggable and has no custom interaction ("draggable" here is "not removed, or the
ragdoll is draggable", so for a live character this rule never refuses — quirk). Distance: limit = max(given distance
(default 200 px) in sim units, the other's collider max extent); no if both its collider
and its main limb are farther than the limit. Then, if visibility is checked, the
character must see it (sight spec; cached per target).

### 3.7 Inventory access

`inventory.md` §6.13 ("can access an inventory" uses §3.4 and §3.6 for the distance
part).

### 3.8 Required items, skills and access

**Has required items** (component, character, add message): considers only `Equipped`
and `Picked` rules (`Contained` is checked at use time, §10.2; `Container` is ignored
here). No such rules → yes. No character inventory → no. Otherwise a running result r =
false, then:
- each `Equipped` rule against the held items (both hand slots), then — only if no
  `Equipped` rule stopped the scan — each `Picked` rule against every item in the
  inventory;
- an item matches a rule if it exists, has condition > 0, matches the rule's
  identifiers/tags, and, if it is an ID card, passes the ID-card access rule (sub-specific
  cards, team, PvP; `doors.md` §5.3 uses the same);
- per rule: `ignoreineditor` in the sub editor → r = yes; `optional` → r = r or any match;
  otherwise r = (any match ? not `requireempty` : `matchonempty` or `requireempty`), and a
  false r stops the scan;
- the message is that of the first rule, optional ones included, that has one and after
  which r is false; it is shown, pure red, only when r ends up false and only for a component
  whose key the user pressed and that can be used with it (§6.1 step 4). A door has a message
  of its own (`doors.md` §5.3), a controller for people the ones of §9.2.
Result r. Quirk: with only optional rules and no match the result is no; with a
non-optional rule after a matched optional one, the later rule decides.

**Required skills** (`HasRequiredSkills`): every listed skill ≥ level × the component's
skill multiplier (1 unless a component overrides it). They **do not block** interaction:
`TryInteract` only shows a UI message (§6.1). Components use **degree of success** =
((mean of (skill − required) + 100) / 2) / 100, 1.0 with no requirements.

**Has access** (ID-card check used by doors and AI): `doors.md` §5.3 and the AI spec.

---

## 4. Focus finding (client, controlled character)

### 4.1 When the focus is refreshed

Inside the interaction update (§5 step 2), only for the local player:

- If the cursor is over UI (a UI element, or the inventory while not dragging an item
  to the world), or the view target is set to something other than the character, or
  focusing is disabled for this tick: focused item and character are cleared.
- Else, when the focus timer ≤ 0 (or always in the sub editor):
  - if the primary mouse is **not** held (or an item is being dragged to the world): full
    refresh (§4.2–§4.5); timer = 0.05 s;
  - else (primary held): keep the current focus but drop the item/character if it fails
    §3.4/§3.6. The timer is not reset, so this re-check runs every tick while held.
- The timer decreases by dt every tick; the "disable focusing" flag is cleared.

### 4.2 Interactables in range

Candidates: the client's list of visible entities (render culling) if present, else every
item, in that list's order. An item qualifies if it has no body or its body is enabled,
is not in an inventory, is not campaign-gated (`requirecampaigninteract` without an
assigned interaction type), in the sub editor's wiring mode has a connection panel, and
passes §3.4. A change of the list (sequence comparison) refreshes the interaction labels
(hook).

### 4.3 Closest item under the cursor

Only when not in label mode and the character can interact; otherwise no focused item.

Inputs: cursor position in world px (the cursor plus the character's submarine position);
aim assist a = setting × (1.5 in water), or 0 while any held item has an active wire
(rewiring). Base distance = 100·a without a selected item, else 1 (selection makes
switching to another item hard unless the cursor is on it). Best = none, best distance =
max(base, 2).

For each candidate in order:

1. Dragging an item to the world: skip items without an own inventory, whose container
   disallows drag and drop, cannot take the first dragged item, or are inaccessible.
2. Distance d:
   - cursor inside a trigger (§3.3; the first containing trigger T): d = |T centre x − x| /
     T width + |(T top − T height / 2) − y| / T height, times lerp(0.05, 2, (T width + T
     height) / 250) (not clamped; smaller items win);
   - else, unless `requirecursorinsidetrigger`: with the interaction rect R (§3.4 step
     12): cursor inside R (half-open) → the same formula with R's integer centre; else, if
     the best distance < 2 skip the item, otherwise d = 2 + distance from the cursor to R;
   - else d = ∞.
3. Body preference: if best distance < 1 and d < 1 and exactly one of {this, best} has a
   physics body: the body-less one loses (a body-less candidate is skipped; a candidate
   with a body replaces the best **without** the distance comparison). Otherwise skip if
   d > best distance (ties go to the later item).
4. Skip if §3.4 fails (again). Else best = this, best distance = d.

Effect with the default aim assist (0.05): the cursor must be on the item's rect/trigger
or within 3 px of its rect (5 − 2); with a selected item only items under the cursor are
found. Items lying on the floor (with bodies) win over installations under the cursor.

### 4.4 Focused character

Unless the health window is open (then none): only if the character can interact or can
eat. For every character passing §3.6 *without* the visibility check and not in simple
physics: d = distance from the cursor (sim) to the closest non-severed limb minus that
limb body's max extent (0 if inside). Keep the smallest d below 150 px (in sim units);
a character with a campaign interaction replaces a best without one when 0.9·d < best.
Then drop the result if this character cannot see it.

### 4.5 Item versus character

After both: if there is a focused item and (it has a campaign interaction, or the focused
character is a pet or has a campaign interaction and the item is closer to the cursor
than that character), the focused character is cleared.

### 4.6 Label mode (hook)

While `ShowInteractionLabels` is held, labels of the interactables in range are drawn
and the focused item is the label under the cursor (`character-hud.md` §10.3).

### 4.7 Highlighting (hooks)

Highlight flags of all entities are cleared once per tick before the game session update
(`game-loop.md` §2 step 4). During the controlled character's interaction update the
focused item is highlighted (§5 step 5) and so is the ladder found by the auto-grab scan
(§8.2). The highlight itself is item rendering; the focus circle (appears after the item
is focused for 1 s) and the hover texts (`msg` texts with input names) are
`character-hud.md` §10.1–§10.2.

---

## 5. Interaction update (`DoInteractionUpdate`)

Runs for the local player during its own work (§15 step 1) and for remote players on the
server after `Control` (§15 step 5); never for AI-controlled characters. Steps:

1. Disable-interact flag set → clear it, stop.
2. Not *can interact*: unless attached to a controller (§9.4) clear the selected item;
   clear the secondary item and the focused item; if not *allow input* also clear the
   focused character, stop dragging, and stop.
3. **[client, local player]** Focus finding (§4).
4. **Ladder auto-grab** (§8.2).
5. Decision chain — the **first** matching rule runs, the rest are skipped. "Same
   binding" = `Select` and `Deselect` have the same binding (client setting; false on the
   server):
   1. A character is selected and Grab or Health was hit → stop dragging/treating.
   2. Focused character, Grab hit, it can be dragged by this character (§12), and (can
      interact, or it is dead and this character can eat) → select it.
   3. Focused character not incapacitated, Use hit, it is a pet, can interact → pet play
      (AI spec).
   4. Focused character, Health hit, it can be healed by this character (§12) → if it is
      already selected: deselect it (client: close the health window); else select it
      (client: start the healing cooldown and open its health window; server: set that
      client's healing cooldown).
   5. Focused character, Use hit, it has a custom interaction that is allowed → invoke it.
   6. Deselect hit, a selected item, and (no focused item, or the focused item is the
      selected one, or not same binding) → clear the selected item (client: close the
      health window).
   7. Deselect hit, a secondary item that is **not a ladder**, same focus condition →
      release it (client: close the health window).
   8. Health hit and a selected item → clear the selected item.
   9. A focused item → **[client]** if dragging an item to the world, stop here; with
      same binding, reset the Deselect hit. Then `TryInteract` (§6). **[client]** For the
      controlled character the item is highlighted, and on success the health window
      closes.

`TryInteract` therefore runs every tick an item is focused; it only acts when one of its
components' keys was hit.

---

## 6. Interacting with an item (`TryInteract`)

Inputs: user, ignore required items (no), force select key (no), force use key (no). The
forced variants are used by network correction and AI (they pretend `Select` or `Use` was
hit).

### 6.1 Algorithm

1. Campaign interaction types that block interaction (per client on the server) → fail
   (`npc-interactions.md` §2.1).
2. Not interactable by the user (§3.2) → fail.
3. For each component, in item component order:
   1. Key hits: if the component is not a ladder and the user holds Aim → neither key
      counts. Else, forced select → pick hit iff pick key is `Select`, select hit iff
      select key is `Select`; forced use → likewise with `Use`; otherwise the user's hit
      state of the pick key and the select key. **[client]** For the controlled character
      with the cursor over a UI element, a key bound to the primary mouse does not count.
      **[client, sub editor wiring mode]** both keys = the `Use` hit if `Use` is bound to a
      keyboard key, else the `Select` hit.
   2. Neither hit → next component.
   3. **[client]** Skill check: if the user lacks this component's required skills,
      remember "lacks skills" and the multiplier (for the message).
   4. Unless ignoring required items: no required items (§3.8; the UI message is shown only
      for the controlled character outside the editor, and only for the component whose
      hit key matches what it can do) → next component.
   5. Try **pick** if it can be picked and the pick key was hit, **else** try **select** if
      it can be selected and the select key was hit (the second is not tried when the
      first succeeded). On success: *interacted* = yes; apply the component's `OnPicked`
      effects (dt 1.0, the user; `inventory.md` §7.1 explains the double application for
      `Pickable`); **[client]** release the GUI mouse focus; remember the required skill;
      if the component can be selected and is not a `Door` → *selected* = yes (also when
      the pick branch succeeded).
4. If the item is a container inside the user's own inventory → *selected* = no.
5. Not interacted → fail.
6. Invoke the item's on-interact hook (mods/events).
7. Selection update:
   - the item is the user's selected item → if `Select` is hit (the literal `Select`
     input, not the component key) or forced select → clear the selected item;
   - else if it is the secondary item → same rule, release it;
   - else if *selected* → it becomes the secondary item if it is a secondary item, else
     the selected item (replacing any previous selection, §7.1).
8. **[client]** Lacking skills, controlled character, not in the editor, and a required
   skill was remembered → message "insufficient skills" with the skill name and
   ⌊level × multiplier⌋ (text from the install). The interaction already happened.
9. If the item is contained in another item, that container removes it from its
   inventory (relevant for auto-interaction, `item-containers.md` §11.2).
10. Success.

### 6.2 Pick versus select

- **Pick** (`canbepicked`, pick key): an action on the item, usually moving it into the
  inventory (`Pickable`/`Holdable`), pressing a button (`Controller`), forcing a door
  (`Door`), detaching (`Holdable`), opening a container window in the world without
  selecting (`ItemContainer` with `canbepicked`).
- **Select** (`canbeselected`, select key): makes the item the character's selection so
  its interface opens and its selection-driven behaviour runs (§7). A successful pick on
  a component that can also be selected still selects the item.
- Toggling: clicking (`Select`) an item that is already selected deselects it; the
  `Use`-key components (wiring, repair) never deselect by themselves.

### 6.3 Components that react

| Component | Pick | Select |
|---|---|---|
| base `ItemComponent` | no (false) | succeeds iff `canbeselected` |
| `Pickable`/`Holdable` (+ weapons, wearables) | `inventory.md` §7.2–§7.4 | base |
| `ItemContainer` | `item-containers.md` §11.2 | `item-containers.md` §11.2 |
| `Door` | crowbar forcing, `doors.md` §5.3 | toggle with access, `doors.md` §5.3 (returns success when broken; never sets the selection, §6.1) |
| `Ladder` | – | §8.2 |
| `Controller` | §9.3 (buttons, switches, levers, valves) | §9.2 |
| `ConnectionPanel` | – | refused when rewiring is impossible (the item has a dynamic body and is not inside a circuit box); else the user becomes the panel's user (server: event), the panel becomes active, success |
| `Fabricator` | succeeds when there is a picker | **[client]** refreshes the recipe list for the controlled character; then base |
| `Deconstructor` | – | **[client]** places the frame side by side with one linked container (UI); then base |
| `Terminal` | – | **[client]** focuses the input box; then base |
| `OutpostTerminal` | – | **[client]** only in a campaign at a friendly outpost (submarine switch UI); then base |
| `RemoteController` | – | base, then finds its target |
| `CircuitBox` | – | refused while its holdable is detached; else base |
| `PowerTransfer`, `PowerContainer`, `MiniMap` | succeed when there is a picker | base |
| `Planter` | planting/uprooting (`growables.md` §4) | base; flags switch with placement (`growables.md` §4.1) |
| `Repairable` | – | base (always selectable), gated by required tools (§13) |

---

## 7. The selection over time

### 7.1 Setting the selected item

Each assignment (including clearing):
- a new non-empty item → talent hook "on item selected";
- **[client]** hint hooks; for the local player: a fabricator refreshes its selected
  recipe, the crew list auto-hides (or restores when cleared), a circuit box refreshes
  its view;
- statistics: time spent per prefab (analytics; Abyssal may skip);
- when the item changed and the previous one has an on-deselect callback, it is invoked
  with this character.

The secondary item has no side effects on assignment.

### 7.2 Forced deselection

| Cause | Primary | Secondary | Where |
|---|---|---|---|
| Incapacitated (stun forced ≥ 5 s, pull joints reset) | cleared | cleared | character update |
| Ragdolled or cannot move | cleared unless attached to a controller, but the Ragdoll input clears it even then (authority only) | cleared | character update (also clears the selected character) |
| Stun set > 0 | cleared unless attached | cleared | stun setter (also stops dragging) |
| Cannot interact (§5 step 2) | cleared unless attached | cleared | interaction update |
| **Must deselect** (after `Control`): fails §3.4, or no component that can be selected **and** has its required items | cleared | released | character update; skipped for AI characters that cannot interact but are attached |
| Item removed | cleared for every character | cleared | item removal |
| Controller stops using (§9.6) | cleared if it is this item | released if it is this item | controller |
| Death | cleared | cleared | death |
| Ladder let go (§8.5) | – | released | animation / character |
| Character switch in campaign (client) | both cleared on the previous character | | game mode |

"Attached to a controller" = the selected item's controller has this character as its
user with `forceusertostayattached` (§9.1).

### 7.3 Grabbing the selected item

Every animation tick, a humanoid that is not doing a timed pick, whose selected item has
`grabwhenselected`, is not in an inventory, has no enabled body and is not being repaired
by this character, and who is not trying to move (Left/Right held, or Up/Down held in
water or while climbing): the use-item animation with movement not allowed and the hand
at the grab position (`animation.md` §12.1). Vanilla: every container without a body
and the command devices with explicit `grabwhenselected="true"`.

### 7.4 Using the selected item

See §10.1: the selected item is used every tick with the same input rules as a held
item; its components decide whether that means anything (controllers do, §9.5).

### 7.5 Interface frames

Which component interfaces open, and closing by clicking outside or Escape: §14.

---

## 8. Ladders (`Ladder` component)

### 8.1 Data

`<Ladder canbeselected="true" msg="ItemMsgClimbSelect">` with a `<BackgroundSprite>`
(drawing: `map-entity-prefabs.md`). Vanilla `ladder`: `resizevertical`, scale 0.5, rect
width 11 px, one `<trigger x="-40" y="20" width="90"/>` (height 0 → rect height), default
interact distance 120, `requirebodyinsidetrigger` true. Every ladder registers in a global
list in creation order (item load order) and leaves it on removal. A ladder item is a
secondary item (§1.1).

Transformed trigger of a vanilla ladder at rect (x, y, 11, h), scale 0.5: (x − 20, y + 10,
45, h): it starts 20 px left of the rails, ends 14 px right of them, reaches 10 px above
the top and stops 10 px above the bottom.

### 8.2 Grabbing

**Select** (`Ladder.Select`): refused for no character, both hands disabled, removed, or
not *can climb*; else start the climbing animation (`animation.md` §10; using an item at
the same time gives "using item while climbing") and succeed. Through `TryInteract`
(§6.1) the ladder becomes the secondary item. Clicking a ladder works while aiming (the
Aim block skips ladders).

**Auto-grab** (interaction update step 4), when the secondary item is none or a ladder,
the head (or the character, without a head limb) is not in water, and not in the sub
editor:
1. climb input = Up or Down held. Only if this is the controlled character or there is
   climb input:
2. Scan the ladder list in order: skip the current ladder; with a current ladder, skip
   ladders unless "its centre is above the current ladder's centre" equals "Up held"
   (holding Up looks only upwards; Down or no input looks only at ladders not above).
3. The **first** ladder that passes §3.4 (without link checking) is the candidate (the
   scan stops; it is not the nearest — the distance comparison starts from infinity and
   the loop breaks on the first hit). The controlled character highlights it.
4. With a candidate and climb input: if its `Select` succeeds it becomes the secondary
   item (switching ladders directly when one was held).

Consequences: standing in a ladder's trigger and pressing W or S grabs it; the controlled
character's ladder glows whenever it stands in a trigger; underwater (head submerged)
only clicking grabs; AI characters grab ladders by holding Up/Down (AI spec).

### 8.3 Reach on ladders

While any secondary item is held, every other item's reach is limited to 0.75 × arm
length (§3.4 step 13), and items behind the character are excluded only for
pose-controlling controllers (§3.4 step 14; ladders are not controllers). A climbing
human therefore reaches about 43 px around its body segment.

### 8.4 Climbing (feeds `animation.md` §10)

The animation reads the secondary item's ladder each tick. Geometry handed to it:
- anchor x = rect left + width / 2, top y = rect top (sub-local px → sim, converted
  between the character's and the ladder's submarine spaces as `animation.md` §10.4);
- size = rect size; **stacked ladders**: the first ladder in list order (not the lowest)
  that is interactable by the character, is not the current one, has its centre x within
  16 px of the current centre x, has its centre **not above** the current centre, and
  whose top is at most 16 px below the current ladder's bottom (an overlap counts) extends
  the height to "current top − that ladder's bottom". Only one level is joined per tick
  (the joined ladder's own neighbour is not followed).
- `animation.md` §10.4 says "the lowest such ladder"; this is a correction (§21).

While climbing the character ignores platforms; climbing takes precedence over swimming
in the animation. The climb force cannot push upwards once the character's position is
above the ladder top (`animation.md` §10 step 9), so the top of the rails is the highest
point.

### 8.5 Letting go

- **Left or Right without Up/Down** (authority or the owning client; on a multiplayer
  client a remote character waits for the server): stop climbing **and** release the
  secondary item, stop ignoring platforms (`animation.md` §10 step 11).
- **A ladder without triggers**: released at once by the animation.
- **Leaving the trigger**: must-deselect (§7.2) releases it after `Control`.
- **Clicking the ladder again** (`Select` hit while it is the secondary item, §6.1 step 7).
- `Deselect` does **not** release ladders (§5 step 5.7).
- Stun, ragdoll, incapacitation, cannot-interact, death (§7.2).
- The secondary item becoming none makes the next animation tick stop the climbing
  animation (the animation's own stop).

### 8.6 Hatches, gaps and water

- Ladders do not open hatches. A closed hatch's door body is a wall fixture and blocks
  the climbing collider (`doors.md` §8); an open hatch lets it through. Vanilla
  `hatchwbuttons` has a trigger with `requirebodyinsidetrigger="false"` beside the
  opening, so a climber can still click its buttons when within the reduced reach (§8.3)
  and line of sight (an open door does not block the ray, §3.4 step 15).
- Passing through a gap moves the character into the next hull by the ragdoll's hull
  tracking (`ragdoll.md`); the ladder stays held because the trigger spans both hulls.
- Platforms are ignored while climbing; after letting go at the top the character lands
  on the hatch/floor normally.
- Water: an already held ladder stays held and climbable; auto-grab is off while the head
  is submerged (§8.2).
- Docking hatches and docking ports (`requirecursorinsidetrigger`) behave like other
  items; no ladder logic.

---

## 9. Controllers (`Controller` component)

### 9.1 Data

| Attribute | Default | Saved | Meaning |
|---|---|---|---|
| `UserPos` | (0, 0) | prefab | Where the user walks to, px relative to the item position. |
| `direction` | None | prefab | Forced facing (`Left`/`Right`); flips with the item. |
| `<limbposition limb position allowusinglimb>` | none | sub editor only | Limb targets, px from the item rect's top-left (× item scale at use). Any → **controls the pose**. An arm limb (hand/forearm/upper arm) without `allowusinglimb` → **aiming not allowed** while selected (`CanAim`, `animation.md` §12.2). |
| `IsToggle`, `Output` ("1"), `FalseOutput` ("0"), `State` | | | `signal-components.md` §25.4. |
| `HideHUD` | true | prefab | Lock the HUD (inventory, health bar) while using, unless the same item's connection panel is also in use by this character (UI hook). |
| `HideAllItemComponentHUDs` | false | prefab | While this character uses it, no component interface of the item is drawn (§14.2). |
| `UsableIn` | Both | prefab | `Air`, `Water`, `Both` (character in water or not). |
| `DrawUserBehind` | false | prefab | Draw order (`character-rendering.md`). |
| `AllowSelectingWhenSelectedByOther` | true | prefab | |
| `AllowSelectingWhenSelectedByBot` | true | prefab | |
| `AllowPuttingInOtherCharacters` | false | prefab | Put a dragged character inside. |
| `CanBeSelectedByCharacters` | true | prefab | |
| `SelectingKicksCharacterOut` | false | prefab | |
| `KickOutCharacterMsg`, `PutOtherCharacterMsg` | "" | prefab | Hover texts (UI hook). |
| `SpawnItemOnSelected` | "" | prefab | Item spawned into the item's first container on entry; unknown id → error at load; no container → error. |
| `RequirePower` | false | prefab | Out of power = no powered component or its voltage < min voltage (`signal-components.md` §25.4). |
| `IsSecondaryItem` | false | prefab | §1.1. |
| `ForceUserToStayAttached` | false | prefab | The user sticks to the item (boarding pods, deconstructor, clown crate). |
| `NonInteractableWhenFlippedX/Y` | false | prefab | On item load: flipped that way → the item becomes non-interactable. Vanilla bunk: Y. |
| `PermanentSaveId` | random int at creation | yes | Identifies the controller across saves (attached characters, `controllerid` on the character). |

Runtime: user, focus target, target rotation (radians), "user in correct position",
last use time, spawned item, teleport progress and start, force-select-next-update flag,
re-check timer. Active from creation.

Vanilla controllers (install): `periscope` (UserPos (−35, −50), direction Right, four
limb positions incl. both hands without `allowusinglimb`, `AllowSelectingWhenSelectedByOther`
false, item `isshootable`, `requireaimtouse=false`, `requireaimtosecondaryuse=false`,
`disableitemusagewhenselected`), `bunk` (secondary, user behind, HUD not hidden, seven
limb positions), `deconstructor` (select key `Use`, put-in/kick-out, attached user, spawns
`unidentifiedbiologicalmaterial`, hides component HUDs), `surveillancecenter` (requires
power, no limb positions), `button`/`switch`/`lever`/`valve` (`canbepicked`, no
selection), plus alien/wreck/assembly variants and the clown crate.

### 9.2 Select

1. No activator or removed → refuse. Condition ≤ 0 and the component does not update
   while inactive → refuse. Wrong environment (`UsableIn`) → refuse.
2. **Someone uses it** (user set, not removed):
   - multiplayer client → refuse (the server decides);
   - put-in allowed and the activator's dragged character can be put inside (below) →
     refuse (do not kick out while carrying someone);
   - the activator is the user, or `SelectingKicksCharacterOut` → **leave**: deactivate,
     stop using (§9.6), clear the user, refuse (server log when kicking someone else);
   - the user is a bot, the activator is not, and `AllowSelectingWhenSelectedByBot` →
     stop the bot's use, the activator becomes the user, activate, **succeed**;
   - else → succeed iff `AllowSelectingWhenSelectedByOther` (without becoming the user;
     the item still becomes the selection; vanilla periscopes refuse).
3. **Put a character in**: allowed and the dragged character can be put inside →
   multiplayer client refuses; stun the dragged character to at least 4 s (pets) or 1 s
   (others) (network-synced); server log; it becomes the user and its selected item is
   this item; activate; with an attached user and the item inside a container, select
   again next update; refuse (the activator does not select it).
4. **Use it yourself**: if `CanBeSelectedByCharacters`: stop dragging; the activator
   becomes the user; activate; with an attached user and the item inside a container →
   select again next update and refuse. If it cannot be selected by characters, nothing
   happens here and steps 5–6 still run (in practice `TryInteract` never gets here: the
   required-items override below refuses first).
5. Out of power → refuse (the selection logic above has run).
6. `Output` non-empty → send it on `signal_out` with the user as sender. Succeed.

*Can be put inside* (a dragged character c): c's ragdoll may enter submarines, c is
containable (else a UI message), and c is knocked down or ragdolled, has both hands
disabled, or is a pet.

*Has required items* (override, used by `TryInteract` and must-deselect): can put =
put-in allowed and the dragged character can be put inside (message on failure); can
kick = `SelectingKicksCharacterOut` and a live user; can use = `CanBeSelectedByCharacters`.
Can put and can kick → no ("already has a character", UI). None of the three → no. Not
kicking and the spawn container is full → no ("not enough space", UI). Else the generic
check (§3.8).

### 9.3 Pick (buttons and switches)

Out of power → refuse; in the sub editor → refuse. Toggle → flip the state (server or
single player; server event). Else a non-empty `Output` on `signal_out` with the presser
as sender. **[client]** `OnUse` sound. `OnUse` effects (dt 1, the presser). Succeed.
Pressing a vanilla button is a pick, so the button never becomes the selection.

### 9.4 Update (each item tick while active)

1. Without an attached user, clear "user in correct position".
2. Toggle with connections, non-empty current-state text, not out of power → send it on
   `signal_out` and `trigger_out` (`signal-components.md` §25.4).
3. Force-select flag and a user → the user's selected item := this item; clear the flag.
4. Re-check timer −= dt.
5. **Stop using** (§9.6), clear the user, and deactivate unless it is a toggle that keeps
   signalling, when any of:
   - no user, or removed;
   - (the user is free — stun ≤ 0, not knocked down or ragdolled, hands not locked — **or**
     the controller does not hold its user attached) **and** (the user has selected this
     item neither as primary nor as secondary, **or** the periodic check fails: every 1 s
     §3.4 is evaluated for the user; between checks it counts as passing). So a stunned
     attached user (deconstructor, boarding pod) stays inside;
   - the item is in an inventory and the user is not attached;
   - wrong environment;
   - the spawn check fails: (authority only) the spawned item exists but has left the
     container, or nothing is spawned yet and the container is full; otherwise when
     nothing is spawned yet the item is queued for spawning into the container (its
     linked-character component, if any, is linked to the user).
   Then stop.
6. **Attached user**: teleport progress += 8·dt (max 1); at 1, whoever drags the user
   lets go. While the user is the local player, progress < 1, or the user is more than
   √0.1 px from the item: teleport the user to lerp(start, item position, progress) and
   reset the velocities of its collider and live limbs.
7. Start the using-item animation state.
8. **Walk to the user position** (when `UserPos` ≠ 0): diff = item position + `UserPos` −
   user position.
   - In water: |diff| > 30 px → target movement = clamp(diff × 0.01, −1, 1) per axis,
     face diff.x; else stop and "in correct position".
   - On land, only when the user holds no *other* secondary item: ignore y; a multiplayer
     client simulating someone else's character: |dx| > 20 → stop here (wait), |dx| > 0.1 →
     collider x velocity = dx × 0.1 (y kept); otherwise |dx| > 10 → target movement =
     normalise(diff) (±1, 0), face dx, **stop here**; then target movement = 0. "In correct
     position" = true (also when another secondary item positions the user).
   This overrides the movement written by `Control` earlier in the tick (§15), so the user
   cannot walk away while in position; leaving is done by deselecting.
9. `OnActive` effects with the user (dt).
10. **Pose** (only with limb positions): start the using-item state; if the user has a
    selected item, reset the pull joints of lower-body limbs only (legs, feet, thighs,
    waist, tail), else all; a fixed `direction` sets the target facing. For each limb
    position: skip a missing or body-disabled limb; skip lower-body limbs if the user holds
    another secondary item; skip arm limbs if this item is the user's secondary item and a
    primary item is selected; with `allowusinglimb`, skip right-arm limbs if the right hand
    holds an item (left likewise). Otherwise disable the limb (animation hands off),
    enable its pull joint, and set the pull target so the limb moves by (target −
    limb position), target = (item world rect left, top) + position × item scale.

### 9.5 Use and secondary use

**Use** (called every tick the user holds the use input for the selected item, §10.1):
refuse unless the caller is the user; if the user is gone, no longer selects the item, or
fails §3.4 → clear the user, refuse; out of power → refuse. Apply `OnUse` effects (dt 1).
Toggle and (no activator or more than 0.1 s since the last use) → flip the state
(authority; server event). **Otherwise** (not a toggle, or a toggle used again within
0.1 s) a non-empty `Output` on `trigger_out` with the user as sender. Remember the use
time; succeed. Quirk: because use runs every tick while the input is held and the time
is refreshed each call, a selected toggle controller flips once and then sends `Output`
on `trigger_out` every following tick until the input is released for more than 0.1 s. (So a held Shoot on a periscope sends "1" on
`trigger_out` every tick; the turret's reload limits firing.)

**Secondary use** (every tick for items without `requireaimtosecondaryuse`, e.g.
periscopes; with Aim otherwise): refuse unless the caller is the user; gone/deselected/§3.4
fails → clear the user, refuse; out of power → refuse.
1. Focus target: if the item has a `position_out` connection and power: send the
   **stored** target rotation in degrees (invariant culture, general format) on it with
   the user as sender — the value computed by the *previous* call, a one-call lag; then
   the first recipient of that send (all the signal has reached by now, through circuits and
   wifi too: the recipient trail of `signals.md` §8.2), searched from the last recipient backwards, whose
   item has condition > 0, is not a power connection and is `focusonselected`; else the
   first such item among connection panels reached recursively from `position_out`
   (forward only); else none.
2. No focus target: target rotation = angle from the controller item's rect centre to the
   user's cursor (world), y negated, wrapped to [0, 2π); refuse.
3. View target := the focus target. **[client, controlled user]** light/LOS view target =
   focus target; camera target position = its position; camera offset amount lerps toward
   its `offsetonselected` × its instance multiplier × the product of its components'
   multipliers (a turret's = its loaded projectile's item multiplier) with factor dt × 10;
   crew list and chat box auto-hide.
4. Unless the user is a remote player whose view target differs: target rotation = angle
   from the focus target's barrel pivot (turret: world rect left + transformed barrel x,
   top − transformed barrel y; else rect centre) to the cursor, y negated, wrapped.
5. Succeed.

Turret reception and the "nobody aims any more" signal: `turrets.md` §4.1.

### 9.6 Stop using

1. Authority: remove the spawned item (queued) and forget it.
2. No character or removed → stop.
3. Wake its body; enable every limb named in the limb positions and disable their pull
   joints; humanoids lock flipping for 0.5 s.
4. Clear its selected item / secondary item if it is this item; stop the using-item
   state; **[client]** restore the hidden HUDs for the controlled character.
5. Not out of power and a `position_out` connection → send the stored rotation once with
   **no sender**.
6. Server: controller event (state, user id).

### 9.7 Network hook

Server event: state (bool) and user id (u16, 0 = none). Client on receipt: sets the
state; user 0 → deactivate, stop using, clear; else a changed user stops the old one's use,
sets the new user, forces the selection on that character when attached, activates.
Format: networking spec.

### 9.8 Camera (client, controlled character)

Before the interaction update (§2.2 step 7), with `moveCam`:
- pressure zoom (outside protection in lethal pressure for > 1 s) and base offset amount
  (250 px for humanoids; else the mass clamped to [250, 1500]) — camera spec hooks;
- the target offset, first match: pause menu open → 0; the light view target is a
  `focusonselected` item (set by the controller in the previous tick) → its offset as in
  §9.5 step 3 (immediately, no lerp); a held aimable holdable with a camera aim offset > 0
  while Aim is held → the largest such offset; a selected item with an interface frame
  that should draw, no view target, not incapacitated → 0 and the cursor pinned to the
  character (± clamped mouse movement); mouse-look disabled → 0; the view target is this
  character: incapacitated/paused → 0; cursor over UI → keep; cursor farther than 1 m from
  the first limb → max(250, 500 × fraction of the visibility ray from the first limb to
  the cursor (1 if it hit a structure that casts no shadow));
- offset amount = lerp(current, target, 0.05).
After the control step of the controlled character the light view target is reset to the
character; the controller's secondary use (later in the same tick) sets it to the focus
target again, and the camera stage (`game-loop.md` §2 step 11) follows it (turrets: the
barrel world position).

### 9.9 Flips and saving

Flip X: a fixed direction flips; `UserPos.x` negated; limb positions mirrored about the
rect centre (x' = (centre x − (left + x·scale − centre x) − left) / scale, centre x =
integer centre). Flip Y: `UserPos.y` negated; limb y mirrored about the rect centre (not
scaled; quirk kept). Limb positions are written only from the sub editor (unflipped);
`PermanentSaveId` always. On load, limb positions are re-read from the save only in the
test game mode.

---

## 10. Using held and selected items

### 10.1 Each tick (`Control`, after movement and facing)

Only while the character allows input. With an inventory:
1. **[client]** `DropItem` hit, not in an editor, inventory drawn: the first held item
   that passes §3.4 is put into the selected item's unlocked container if that can take
   it, else dropped (`inventory.md` §8.1). One item per hit.
2. Unless the selected item or the secondary item has `disableitemusagewhenselected`:
   *try use* each held item (the right-hand item, then the left-hand item if it is a
   different item, so a two-handed item is used once), then each worn item whose `Wearable` has `allowusewhenworn` and is equipped.
3. *Try use* the selected item (always, even when usage is disabled for held items).

*Try use* (item):
- Aim held, or the item does not require aim for secondary use → **secondary use**.
- Use held and the item is not shootable → **use** if it does not require aim or Aim is
  held.
- Shoot held and the item is shootable → **use** under the same aim rule; **[client]**
  otherwise (aim required, not aiming) a hint hook.

Use and secondary use therefore run **every tick** the input is held; components keep
their own reload/cooldown timers.

### 10.2 Item use routines

**Use** (item, user): requires aim and the user does not hold Aim → nothing. Condition
≤ 0 and not `allowusewhenbroken` → nothing. For each component with `autoactivateonuse`:
if its contained-item requirements pass (`Contained` rules; UI message for the controlled
user) and its own use succeeds: mark it used, **[client]** `OnUse` sound, apply `OnUse`
effects (dt, user, target limb, use target), invoke its on-used event; `deleteonuse` →
the item is queued for removal after the loop.

**Secondary use**: condition ≤ 0 → nothing. For each component (no auto-activate check):
contained requirements, then its secondary use; on success mark it, **[client]**
`OnSecondaryUse` sound, `OnSecondaryUse` effects (user, use target = the user);
`deleteonuse` → queued removal.

Base component: use succeeds iff `characterusable` (or there is no user); secondary use
fails.

### 10.3 Components with use behaviour

| Component | Use | Secondary use | Spec |
|---|---|---|---|
| `RangedWeapon` | fire | aim (crosshair) | `handheld-weapons.md` §3 |
| `MeleeWeapon` | swing | hold pose | `handheld-weapons.md` §4 |
| `Throwable` | throw | aim/hold | `handheld-weapons.md` §5 |
| `Holdable` | attachable with a body: attach to the wall at the cursor while aiming (single player directly; MP: client request event); else succeeds with Aim held and `characterusable` (or no user); refused while a ranged weapon blocks usage | sprite depth editing with the scroll inputs (attachables with in-game depth editing), in-game flip | `holdable.md` §7, §8 |
| `RepairTool` | weld/cut/extinguish | – | `repair-tool.md` (§4 use cycle, §8 effects, §11 sounds) |
| `Sprayer` | spray | – | later |
| `Propulsion` | push toward the cursor while aiming | – | later |
| `Wire` | add a wire node (local player only, nothing selected) | node dragging | wiring spec (later) |
| `ConnectionPanel` | succeeds for its user | – | wiring spec |
| `Controller` | §9.5 | §9.5 | here |
| `Sonar` (handheld) | succeeds when a ping is set and usable | – | `sonar.md` |
| `LightComponent` | always succeeds (effects toggle lights) | – | |
| `ElectricalDischarger` | start a discharge (authority) | – | later |
| `Turret`, `Projectile` | signal/launch driven, not by characters | – | `turrets.md`, `projectiles.md` |

### 10.4 Drop key

§10.1 step 1. Inventory dragging, quick actions and the drop gesture of the UI:
`inventory.md` §12.

---

## 11. Picking up and dropping

### 11.1 Through interaction

A focused loose item (crowbar on the floor, wrench on a shelf with a body) is picked by
the `Select` hit through `TryInteract` → `Pickable`/`Holdable` pick → `inventory.md` §7
(slot choice with the auto-equip rule §6.7, links removed, wires dropped). A wall-mounted
holdable with `pickkey="Use"` is detached with E after its picking time.

### 11.2 Timed picks

The timer and its cancellation are `inventory.md` §7.2 (cancelled by holding Aim, by
selecting the item, by losing reach, or by the item entering an inventory). While it runs:
- the picker reaches for the item every animation tick (`animation.md` §12.1, bobbing
  hand; grab position for `grabwhenselected` items; movement allowed unless climbing and,
  for grabbed items, only while the player tries to move);
- **[client, controlled picker]** a progress bar hook linked to the component at the
  item's world position: progress = min(elapsed / required, 1), colours from red to green,
  text tag = `pickingmsg` if set, else for doors `progressbar.opening` (closed) or
  `progressbar.closing`, else `progressbar.deattaching`; each update keeps the bar visible
  for at least 1 more second (fade timer).

### 11.3 From containers

Opening a container is a selection (`item-containers.md` §11.2); moving items between its
inventory and the character's is UI (`inventory.md` §12: drag, double-click quick action
"take from container" → §6.7). Access requires §3.4 on the container every time
(`inventory.md` §6.13), so walking out of reach closes it through must-deselect (§7.2).

### 11.4 Dropping

Dropping is UI or the drop key (§10.4); `inventory.md` §8.

---

## 12. Characters (summary)

- **Drag** (Grab): the target can be dragged if draggable and the dragger has hands: a
  friendly pet (unless aggressive), or a target that is knocked down/ragdolled, has locked
  hands, or is a bot on the dragger's team (or opted in). Dragging stops when the target
  cannot be selected, or is farther than 200 px (both by position and by closest limb),
  checked in `Control`. Animation: `animation.md` §14.2.
- **Treat** (Health): the healer is not climbing, can interact, has hands; the target has
  a usable health window, is friendly (or draggable) and within 160 px (no visibility
  check). Opens the health window (`character-hud.md` §7.1).
- **Pets** (Use) and **custom interactions** (Use): AI/event hooks.
- Deselecting a character that cannot act resets its pull joints.

---

## 13. Repair and broken items (hooks)

- `Repairable` is always selectable with the `Use` key and its required tools (vanilla:
  screwdriver or wrench equipped); its interface (repair/sabotage/tinker buttons,
  progress) and repair rules belong to the repair spec. Selecting it makes the item the
  selected item (§6.1).
- A door with required items can be forced with a crowbar (pick, `doors.md` §5.3); when
  the door is below its repair threshold and the character can repair, the pick is
  diverted (repair spec).
- `Controller.Select` refuses a broken item (condition ≤ 0) unless it updates while
  inactive; item use refuses broken items unless `allowusewhenbroken` (§10.2); secondary
  use always refuses them.
- Broken-item indicators on the HUD: UI hook.

---

## 14. Machine interfaces (boundary)

### 14.1 Which components have an interface

The interface of a component is a GUI frame. Its **outer frame** comes from a
`<GuiFrame>` child of the component element (a `RectTransform` description: `relativesize`,
`minsize`, `maxsize`, `anchor`, `pivot`, `relativeoffset`, `style`, `color`, plus
`draggable` (true), `hidedragicons` (false)); a `rect` attribute is an error (old format).
An optional `<AlternativeLayout>` is used when several interfaces are open at once. The
**contents** are built in code by each component (resolution changes rebuild them):

| Component | Vanilla `<GuiFrame>` count | Contents |
|---|---|---|
| `ConnectionPanel` | 197 | code (wiring panel) |
| `ItemContainer` | 74 | code (slots; `item-containers.md`) |
| `Repairable` | 60 | code |
| `CustomInterface` | 8 | code; its widgets are the component's `button`/`textbox`/`numberinput`/`tickbox` children (`signal-components.md` §25.3) |
| `Sonar` | 7 | code |
| `Terminal` | 7 | code |
| `MiniMap` | 5 | code |
| `Engine`, `Pump` | 5, 5 | code |
| `Powered` (oxygen tank shelves, diving suit locker, charging dock) | 4 | none; the component is not selectable, so the frame is never active |
| `Fabricator`, `Deconstructor` | 4, 3 | code |
| `ButtonTerminal` | 3 | code |
| `Steering` | 3 | code (nav terminal, linked to sonar) |
| `PowerTransfer`, `PowerContainer` | 3, 3 | code |
| `Planter` | 2 | code |
| `PowerDistributor`, `CircuitBox`, `Reactor` | 1 each | code (circuit box: its own editor view) |
| `RelayComponent` (`relaycomponent`, selectable) | 1 | code inherited from `PowerTransfer` (power/load displays and voltage lights; the load shown is the relay's own) |

Selectable components without a frame (doors, controllers, ladders, most signal
components) open nothing; signal components show the in-game property editor of the item
instead (items with in-game editable properties, when selected or editable while
equipped) — UI hook.

### 14.2 Which interfaces are active (client, controlled character)

Each tick before the characters update (`game-loop.md` §2 step 8), for the selected item
(if §3.4 still passes) and every equipped item:
- candidate components: the item's own, plus those of linked items marked *display side by
  side when linked* (allowed links only), unless the item's controller is used by this
  character with `HideAllItemComponentHUDs`;
- a component *draws* if its should-draw hook passes (false for every component of an
  item whose controller is used by the controlled character with
  `HideAllItemComponentHUDs`; components may add rules), and: equipped item →
  `drawhudwhenequipped`; otherwise `canbeselected` and has required items (§3.8);
- if any drawing component has `hudpriority` > 0, only those with the highest priority
  are active; else all drawing components; sorted by `hudlayer` descending;
- a change of the active set re-lays them out (layout, linked UI via `linkuitocomponent`,
  overlap avoidance unless `allowuioverlap`) — interface spec;
- an "item in use by <name>" warning when another character (not attached to a
  controller) has the item selected — UI.

Vanilla consequence: with a screwdriver equipped, any selection of a command device shows
only its connection panel and repair interface (priority 10).

"Equipped item" here means an item in a non-`Any` slot of the controlled character; for it
the active list drives only the HUD update. Its frames are put on screen by the character
HUD for every `drawhudwhenequipped` component, with their own gates and input rules
(`character-hud.md` §13.8: handheld sonar, handheld monitors, terminals and books,
beacons, jammers, detonators). None of §14.3 applies to them.

### 14.3 Cursor, camera and closing

- While the selected item has an active frame, the camera offset is 0 and the cursor
  (character aim point) is pinned to the character (§9.8).
- Closing: Escape always; else, unless the mouse is over UI or the inventory, a primary
  button **press** or a secondary button **click** outside the frame of any active
  component with `closebyclickingoutsideguiframe` (default true) → deselect as in §2.2
  step 9. Focus is suppressed for 0.2 s so the same click does not reselect.
- `lockguiframeposition` and `guiframeoffset` (saved, status-effect editable) belong to
  the interface spec.

### 14.4 Recommendation

Write the interfaces in a separate spec, `docs/specs/machine-interfaces.md` (or one per
family: power/engine/pump, reactor, navigation (steering + sonar), fabricator/deconstructor,
connection panel, terminals/custom interface, repair), covering: frame loading from
`<GuiFrame>`/`<AlternativeLayout>`, the code-built contents of each component, active-HUD
layout and overlap rules, dragging and saved frame offsets, network events sent by
widgets. This spec stops at "the component is selected and its interface is active".

---

## 15. Order within the tick

Inside `Character.UpdateAll` (`game-loop.md` §2 step 9, §4.2), for each character in list
order:

1. **Controlled character's own work** (local player only): input sampling and camera
   (§2.2) → **interaction update** (§5: focus, ladder auto-grab, decision chain,
   `TryInteract`) → close-HUD check; then the light view target := the character; HUD and
   progress bar updates (hooks).
2. Oxygen, health.
3. Incapacitated → deselect both (§7.2), stop.
4. Ragdoll decision; ragdolled or cannot move → deselection (§7.2), stop.
5. **`Control`**: view target cleared; return if input is not allowed; movement target
   (`animation.md` §4), crouch, facing, attacks; **drop key**, **held/worn item use**,
   **selected item use** (§10.1; controllers' secondary use sets the view target, §9.5);
   dragging distance check; remote key hits cleared.
6. **Remote player on the server**: interaction update (§5) now — after `Control`, the
   opposite of the local player.
7. **Must deselect** for the primary and the secondary item (§7.2).

Later in the same tick: item updates (`game-loop.md` §2 step 13: controllers position and
pose their users, §9.4; containers, doors, …), the animation pass (climbing,
grab-when-selected, timed-pick reach, using items; §7.3, §8.4, §11.2), physics, and the
post-physics hold pass. Timed picks advance in the coroutine stage (`inventory.md` §7.2).
Before the characters, **[client]** the active interfaces are updated (§14.2) and
highlights cleared (§4.7).

Consequences: an item selected by the local player's click is used by `Control` in the
same tick; a remote player's click is applied after its use step, so the server uses the
newly selected item one tick later than a single-player game would. A controller's walk
target overrides player movement in the same tick (§9.4 step 8).

In Abyssal terms all of steps 1–7 belong to `TickSet::Characters`; controller updates to
`TickSet::Items`; the animation hooks to `TickSet::Animation` (`game-loop.md` §11).

---

## 16. Worked examples

Positions are Humpback sub-local px (`Content/Submarines/Humpback.sub`), y up. The
character is a vanilla human (arm length ≈ 57.2 px, `animation.md` §7.3; secondary reach
0.75 × 57.2 ≈ 42.9 px).

### 16.1 Grabbing the Humpback's central ladder

Ladder id 401: rect (624, 525, 11, 597) → rails x 624…635, y 525 (top) … −72 (bottom, the
floor of the main deck hull 564). It passes the gap 416 (y 189…130), closed at load by the
hatch with buttons id 395 (rect 560, 184, 128, 49), and the hatch id 394 (gap 459,
y 486…437). Trigger (§8.1): x 604…649, y 535…−62 (strict). No other ladder
is within 16 px horizontally, so no stacking (§8.4).

1. The character walks on the main deck floor to x = 612. Its upper probe point (collider
   + 20 px) is inside the trigger: x 604 < 612 < 649 and −62 < y < 535 (a standing
   human's collider centre is far more than 10 px above the floor at −72, so the point is
   above −62).
2. Each tick (controlled, no input), the auto-grab scan (§8.2) tests ladders in list
   order: ids 398, 399, 400 fail (their triggers are elsewhere), 401 passes: distance from
   the body segment to the rails rect = 624 − 612 = 12 px ≤ min(120, 42.9); inside the
   trigger → no LOS test. The ladder is highlighted; the scan stops.
3. The player presses W: climb input → `Ladder.Select`: can climb (human `canclimb`, hands
   free) → climbing animation starts → secondary item := ladder 401.
4. Animation (`animation.md` §10): anchor x = 624 + 5.5 = 629.5 px (6.295 m), top
   5.25 m, height 5.97 m. While climbing, reach for other items is ≤ 42.9 px.
5. Climbing up: the closed hatch 395 stops the collider (centre y ≈ 107 for a vanilla
   human, measured by the install test). Its buttons are within the reduced reach
   (§8.3, §8.6): clicking it with an ID card opens it and the climb goes on. Likewise,
   if hatch 394 (a plain `hatch`, opened through wired buttons or signals) is closed its
   body stops the collider below y ≈ 437; open, the character passes into hull 560 and
   on; above y = 525 the climb force cannot push further up.
6. Pressing D without W/S at the top: climbing stops and the ladder is released; the
   character steps off. Pressing RMB (Deselect) would not have released it (§8.5).

### 16.2 Selecting the navigation terminal

Nav terminal id 254: rect (1685, 134, 192, 152) → x 1685…1877, y 134…−18; prefab
components in order: `Steering`, `Sonar`, `CustomInterface`, `ConnectionPanel` (select
key `Use`, screwdriver, electrical 40), `Repairable` (select key `Use`, screwdriver);
`grabwhenselected="true"`; no triggers; interact distance 120; no `Controller`.

1. The character stands at x = 1760 in front of it. Body segment overlaps the rect
   horizontally and vertically → distance 0 → no LOS test → interactable. (The Humpback
   terminal is `DisplaySideBySideWhenLinked` and linked to the sonar monitor 255, so §3.4
   step 7 answers first, with the monitor's distance: 114 px for a vanilla human there;
   it is interactable either way.)
2. Focus: cursor at the screen position of the terminal's centre (1781, 58): inside the
   rect → d = 0 × lerp(0.05, 2, 344 / 250) = 0 → focused (it has no body, but nothing
   with a body is under the cursor).
3. LMB released (Select hit). Decision chain → step 9 → `TryInteract`: not aiming.
   `Steering`: pick and select keys `Select` both hit; no required items; cannot be
   picked; select → base → success, selected. `Sonar`, `CustomInterface`: same.
   `ConnectionPanel`: select key `Use` not hit, pick key `Select` hit → (client) skill
   check may note "lacks skills" (no message: no successful component remembered a skill)
   → required screwdriver missing → skipped. `Repairable`: same → skipped.
4. Not a secondary item → selected item := nav terminal. Talent hook; crew list hides.
5. Active interfaces (§14.2): connection panel and repair lack their tool, so the active
   set is `CustomInterface` (layer 0), `Steering` (−1), `Sonar` (−2). Camera offset 0,
   cursor pinned.
6. Each animation tick (§7.3): hand at (1781, 58 − 28.6 = 29.4) (above the bottom −18),
   no movement unless the player presses A/D.
7. Each `Control`: the terminal is used per §10.1: no Aim → no secondary use; E held →
   `Steering`/`Sonar` use fail (not `characterusable`). Nothing happens.
8. Leaving: RMB click → decision step 6 clears the selection; or LMB press outside the
   frames → close-HUD path (§14.3); or walking out of reach → must-deselect.

With a screwdriver in hand, pressing E instead selects `ConnectionPanel` and `Repairable`
(both select keys hit, tool present), the terminal becomes the selection, and priority 10
leaves only those two interfaces active.

### 16.3 Operating a periscope

Periscope id 534: rect (1333, 137, 67, 101), not flipped, scale 0.5; `position_out` →
coilgun 584 `position_in`, `trigger_out` → coilgun `trigger_in`. Coilgun:
`focusonselected`, `offsetonselected="750"`.

1. LMB on the periscope → `Controller.Select`: no user → the character becomes the user,
   active; no power requirement → "1" on `signal_out` (unconnected) → success → selected
   item := periscope.
2. Item stage: user position target x = 1366.5 − 35 = 1331.5; while |dx| > 10 the
   controller walks the user (target movement ±1) and returns. In position: pose — lower
   body joints reset, facing Right, head → (1333 − 5, 137 − 67.5) = (1328, 69.5), torso →
   (1328, 37), both hands → (1366.5, 52). Hands lack `allowusinglimb` → aiming disabled.
3. Next `Control`: periscope selected; `disableitemusagewhenselected` stops held items;
   the periscope's secondary use runs every tick (no aim needed): sends the previous
   rotation on `position_out`, finds the coilgun as focus target, view target := coilgun,
   camera follows its barrel with offset → 750 × ammo multiplier, new rotation from the
   barrel pivot to the cursor.
4. LMB held (Shoot; `isshootable`, no aim required) → `Controller.Use` every tick → "1"
   on `trigger_out` → coilgun fires when charged (`turrets.md` §7).
5. RMB click → deselect → next item update the controller finds the user no longer
   selecting it → stop using: limbs released, flip lock 0.5 s, last rotation sent once
   without a sender.

### 16.4 Taking a crowbar from an engineering cabinet

Medium steel cabinet id 442 (tags include `engcab`, where autofill puts crowbars):
rect (−827, 112, 87, 187); `ItemContainer canbeselected`, no body → grabs when
selected; frame from `<GuiFrame>`.

1. Click the cabinet → `ItemContainer.Select` (`item-containers.md` §11.2: accessible, no
   auto-interaction) → selected item := cabinet; its slot interface is active; the hand
   rests on it.
2. Double-click the crowbar in the cabinet window → quick action "take from container"
   (`inventory.md` §12.3) → `inventory.md` §6.7 with the crowbar's slots
   (`RightHand+LeftHand`, `Any`): the auto-equip rule decides hands vs. a free `Any` slot.
   Access is checked against the cabinet (§3.4 still passes).
3. The cabinet stays selected until RMB, a click outside, or leaving reach.
4. Using the crowbar afterwards: `MeleeWeapon` makes the item shootable and keeps
   `requireaimtouse="True"` (§1.2), so the swing is **RMB held (Aim) + LMB (Shoot)**; E
   (Use) does nothing for a shootable item, and LMB without RMB only triggers the
   "shoot without aiming" hint (§10.1). While RMB is held, clicking other items does not
   select them (§6.1).

---

## 17. Edge cases and quirks (must be reproduced)

- `interactpriority` and `pickdistance` are ignored (§1.2).
- Ladder auto-grab takes the first passing ladder in list order, not the nearest (§8.2);
  stacked-ladder joining takes the first match and only one level (§8.4).
- `Deselect` never releases a ladder (§5).
- Aim held blocks every non-ladder pick/select (§6.1).
- A successful pick on a selectable component also selects the item (§6.1).
- Deselecting by toggling needs the literal `Select` input; `Use`-key components never
  toggle off (§6.1 step 7).
- Required skills never block interaction (§3.8).
- The periscope sends last tick's rotation (§9.5).
- A selected toggle controller with the use input held flips once, then sends `Output`
  on `trigger_out` every tick (§9.5).
- Components force `isshootable`/`requireaimtouse` regardless of the XML (§1.2): melee
  weapons swing with Aim + Shoot, not with Use.
- The local player interacts before `Control`, a remote player after (§15).
- Server `Run` hit is inverted (§2.3) — harmless here.
- Flip Y of controller limb positions ignores scale (§9.9).
- Trigger tests are strict, rect tests half-open (§3.3, §3.4).
- Errors: unknown `pickkey`/`selectkey` → logged, `Select`; unknown limb type in
  `<limbposition>` → logged, skipped; unknown `SpawnItemOnSelected` → logged, no spawn;
  `<GuiFrame rect=…>` → logged, no frame. None stops loading (consistent with
  `content-packages.md` §6 element-level reporting).

---

## 18. Test plan

Unit tests (hand-written item XML and minimal characters, no game files):

- §1.3: pick/select key parsing incl. legacy names and an invalid name; `canbepicked`
  forced on pickables; `grabwhenselected` default rule (container without body → true,
  with body → false, explicit attribute wins).
- §3.3: trigger transform with scale, zero size, flipped X/Y; strict containment.
- §3.4: each step in order with targeted fixtures — attached controller shortcut, hidden,
  inventory delegation, wire rules, linked display, distance 0 without triggers, picked by
  another, remote controller target, body inside trigger, distance computation (box clamp,
  half-open rect), secondary reach (0.75 × arm length), facing/behind rules, LOS with
  open door / own body / selective collider / requirecursorinsidetrigger fallback.
- §3.5: ray filter (platforms, stairs, disabled wall sections, hulls ignored).
- §3.8: required items truth table (optional, requireempty, matchonempty, editor,
  Equipped-stops-Picked).
- §4.3: closest item: trigger vs rect formula, size factor, aim assist window, selected
  item restriction, body preference, ties to the later item, requirecursorinsidetrigger.
- §4.4/§4.5: character focus distance, campaign preference, item-over-pet rule.
- §5: decision chain priority (one rule per tick), same-binding conditions.
- §6.1: Aim block except ladders; pick-then-select short circuit; selected flag on pick;
  container in own inventory; toggle off with Select only; OnPicked application count.
- §7.2: must-deselect when the tool is unequipped (no selectable component with required
  items) and when out of reach.
- §8: auto-grab (first in list, direction filter, head underwater), let-go rules,
  Deselect ignored, stacked ladders (first match, one level, overlap).
- §9: select branches (self leave, kick out, bot takeover, put-in with stun, attached
  next-frame select, out of power), update release conditions incl. 1 s re-check,
  walk-to-position (land/water/MP client), pose skip rules, use toggle 0.1 s spacing,
  secondary use lag and focus search order, stop-using signal without sender, flips.
- §10: try-use matrix (Aim/Use/Shoot × requireaim flags × shootable), disable-usage flag,
  every-tick use, Contained requirement gate, deleteonuse.
- §14.2: active HUD selection (equipped vs selected, priority, layer sort, hide-all).
- §15: same-tick ordering for local vs remote player (selected item used in the same tick
  vs. next tick).

Parity (ignored, with the install): load Humpback and reproduce §16.1–§16.4 numerically
(trigger rectangles, reach, focus distances, limb targets); parse every vanilla item and
compare §1.2/§1.3/§14.1 survey counts.

## 19. UNVERIFIED (running game only)

1. Ladder grab feel: in Humpback, stand 20 px left of ladder 401's rails and press W —
   expected to grab; 21 px left — expected not (trigger edge strict at x 604). Check with
   the debug console position readout.
2. Release by Deselect: while climbing, right-click — expected: still climbing.
3. Periscope one-tick lag (§9.5): attach a signal monitor (terminal) to `position_out`
   and move the cursor in one frame; the first value equals the previous aim angle.
4. Toggle controller held use (§9.5): a toggle controller that is *selected* (not
   pressed) — none in vanilla; test with a modded copy of `switch` with
   `canbeselected="true"` wired to a signal counter on `trigger_out`; hold E for one
   second: expected one state flip and ~59 `trigger_out` signals.
5. Local vs remote interaction order (§15): on a dedicated server, a client selecting a
   periscope and holding fire in the same frame — the first `trigger_out` arrives one tick
   later than in single player (measure with a signal counter).

## 20. Decisions for the user

None. (The per-prefab selection-time statistics of §7.1 feed only analytics, which
Abyssal does not send, ADR 0006; they need not be kept.)

## 21. Ledger notes (to apply)

- `Barotrauma/BarotraumaShared/SharedSource/Characters/Character.cs`: "Interaction constants (200/150/200 px), selection state,
  input queries for remote players (hit/held derivation, inverted Run hit), inverted
  controls, Control item-use step (try-use matrix, drop key, disable-usage), can-interact
  gates, canInteractWith(item) (attached shortcut, triggers, body probe, box-clamp
  distance, secondary reach 0.75 arm length, facing rules, LOS acceptance),
  canInteractWith(character), inventory access, DoInteractionUpdate (decision chain,
  ladder auto-grab first-in-list), forced deselection, StopClimbing releases the ladder.
  (spec: docs/specs/interaction.md §2–§8, §10, §12, §15)"
- `Barotrauma/BarotraumaClient/ClientSource/Characters/Character.cs`: "Local input sampling (resets, was-firing, inventory
  hover), camera offset rules, focus refresh timer, interactables in range, closest item
  (aim assist, size factor, body preference), character at cursor, close HUD by clicking
  outside. (spec: docs/specs/interaction.md §2.2, §4, §9.8, §14.3)"
- `Barotrauma/BarotraumaClient/ClientSource/Characters/CharacterHUD.cs`: "Hook only: focus overlay after 1 s, hover texts.
  (spec: docs/specs/interaction.md §4.7)"
- `Barotrauma/BarotraumaShared/SharedSource/Characters/CharacterNetworking.cs`, `Barotrauma/BarotraumaClient/ClientSource/Characters/CharacterNetworking.cs`,
  `Barotrauma/BarotraumaServer/ServerSource/Characters/CharacterNetworking.cs`: "Hook: input flags and interact target id selection;
  server sets focus from it. (spec: docs/specs/interaction.md §2.3–§2.4)"
- `Barotrauma/BarotraumaShared/SharedSource/Items/Item.cs`: "IsInteractable, triggers (transform, strict test), secondary item
  flag, TryInteract (Aim block except ladders, pick-else-select, selected flag, toggle
  with literal Select, container removal), Use/SecondaryUse/UseItemComponent, camera
  offset multipliers, removal clears selections. (spec: docs/specs/interaction.md §3.2–
  §3.3, §6, §9.5, §10.2)"
- `Barotrauma/BarotraumaClient/ClientSource/Items/Item.cs`: "Active HUD selection (priority, layer, equipped vs selected, linked
  side-by-side, hide-all). (spec: docs/specs/interaction.md §14.2)"
- `Barotrauma/BarotraumaShared/SharedSource/Items/ItemPrefab.cs`: "Interaction attributes (interactdistance 120, interactpriority
  unused, interactthroughwalls, require*trigger, requirecampaigninteract, focus/offset on
  selected, grabwhenselected default, disableitemusagewhenselected), trigger parsing.
  (spec: docs/specs/interaction.md §1.2)"
- `Barotrauma/BarotraumaShared/SharedSource/Items/Components/ItemComponent.cs`: "Pick/select keys (legacy names), canbepicked
  forced for Pickable, base Pick/Select/Use/SecondaryUse, required items algorithm,
  required skills and degree of success. (spec: docs/specs/interaction.md §1.3, §3.8,
  §6.3, §10.2)"
- `Barotrauma/BarotraumaClient/ClientSource/Items/Components/ItemComponent.cs`: "GuiFrame/AlternativeLayout loading boundary,
  ShouldDrawHUD hide-all rule; contents to the machine-interfaces spec. (spec:
  docs/specs/interaction.md §14)"
- `Barotrauma/BarotraumaShared/SharedSource/Items/Components/Ladder.cs`: "Select (hands, can climb), global list order. (spec:
  docs/specs/interaction.md §8)" — status `studying` → ready for implementation.
- `Barotrauma/BarotraumaShared/SharedSource/Items/Components/Machines/Controller.cs`: append "Full controller: attributes, select
  branches, pick, update (release conditions, attached teleport, walk to user position,
  pose), use/secondary use (focus target, view target, one-call lag), stop using, flips,
  save. (spec: docs/specs/interaction.md §9)"
- `Barotrauma/BarotraumaClient/ClientSource/Items/Components/Machines/Controller.cs`: "Message selection (kick out / put in),
  focus-target HUD drawing and 'no signal' text (UI hooks), client event read, HUD
  hiding. (spec: docs/specs/interaction.md §9.5–§9.7)"
- `Barotrauma/BarotraumaShared/SharedSource/Characters/Animation/AnimController.cs`: append "Stacked ladders: first match in list
  order, one level, overlap allowed (corrects animation.md §10.4 'lowest'); timed-pick
  reach and grab-when-selected trigger. (spec: docs/specs/interaction.md §7.3, §8.4,
  §11.2)" — and fix `animation.md` §10 step 4 wording accordingly.
- `Barotrauma/BarotraumaShared/SharedSource/Items/Components/Holdable/Pickable.cs`: append "Progress bar hook texts. (spec:
  docs/specs/interaction.md §11.2)"
- `Barotrauma/BarotraumaShared/SharedSource/Map/Submarine.cs`: "Visibility ray fixture filter. (spec: docs/specs/interaction.md
  §3.5)"
- `Barotrauma/BarotraumaShared/SharedSource/PlayerInput.cs`, `Barotrauma/BarotraumaClient/ClientSource/PlayerInput.cs`: "Key hit/held state, Attack/Shoot suppressed
  over UI. (spec: docs/specs/interaction.md §2.2)"
- `Barotrauma/BarotraumaClient/ClientSource/GUI/HUDLayoutSettings.cs`: "Close HUD test (Escape; press/click outside, not over
  UI or inventory). (spec: docs/specs/interaction.md §14.3)"
- `docs/specs/signal-components.md` §25.4 (not a ledger entry; cross-reference to add):
  the toggle "at most once per 0.1 s" rule has an else branch that sends `Output` on
  `trigger_out` (interaction.md §9.5).

## Implementation status (Abyssal)

Implemented from this spec (2026-12-20):

- Content: `abyssal-content/src/prefabs/interaction.rs` (`ItemPrefab::interaction`):
  §1.2 item attributes (incl. the component overrides of `isshootable`/
  `requireaimtouse`, the `grabwhenselected` default, triggers), §1.3 component attributes
  (keys with legacy names and the unknown-name error, forced `canbepicked`/
  `canbeselected`, `<RequiredItem>` rules, `<RequiredSkill>`), §9.1 controller data
  (limb positions, flags). Instance overrides from the `.sub` component element
  (`canbepicked`, `canbeselected`, `pickingtime`, `togglewhenclicked`,
  `autoactivateonuse`, `requireditem` children replace the prefab's); item record fields
  `NonInteractable`, `NonPlayerTeamInteractable`, `DisplaySideBySideWhenLinked`.
- Simulation: `abyssal-sim/src/sim/interaction/` — `geometry.rs` (§3.3, §3.4 step 12,
  §4.3 formulas), `reach.rs` (§3.1, §3.2, §3.4 steps 2–16, §3.5 ray, §3.6, inventory
  access, §3.8 with the controller and container overrides), `focus.rs` (§4.1–§4.4),
  `act.rs` (§2.2 steps 2/6, §5 decision chain, §6.1 `TryInteract`, §6.3 components:
  base, pickables, containers incl. auto-interaction, doors (select with access, crowbar
  forcing as a timed pick, `ToggleState` with cooldown and `activate_out`), ladders,
  controllers, connection panels, pick-with-picker components; §7.1, §7.2 forced and
  must-deselect), `picking.rs` (§11, `inventory.md` §7.2–§7.4 timed picks and
  cancellation), `ladders.rs` (§8.2 select and auto-grab, §8.4 grip with one stacked
  level, §8.5 letting go), `controller.rs` (§9.2–§9.6: select branches without put-in,
  pick, item update with release conditions and the 1 s re-check, walking to the user
  position, pose via pull joints and disabled limbs, use with the 0.1 s toggle rule,
  secondary use with the one-call rotation lag, focus target search, view target and
  camera hook, stop using), `usage.rs` (§10.1 drop key and try-use matrix, §10.2).
- Tick order (§15): `before_characters` (timed picks, then the interaction update of
  controlled characters) and `after_characters` (forced deselection, `Control` item use,
  must-deselect, ladder grip) run around the body update in `TickSet::Characters`;
  controllers update their user in the item loop after their signal part.
- Status effects: `OnPicked` (component, §6.1 and crowbar forcing), `OnUse`/
  `OnSecondaryUse` (§9.3, §9.5, §10.2) and the door's `OnOpen`/`OnClose` are applied
  through `sim::effects`; every trigger point is also an `InteractionEvent`.
- API (`Simulation`): `set_interaction_input` (per-tick `InteractionInput`: hit/held of
  Select, Use, Aim, Shoot, Deselect, Grab, Health, DropItem, binding facts), with the
  existing `set_character_input`/`set_character_cursor`; `interaction(id)` →
  `InteractionView` (focused item and rect, selection, ladder candidate, timed-pick
  progress, view target, camera target and offset); `try_interact` (forced keys for AI),
  `select_item`, `can_interact_with`, `ladder_grip`, `item_interaction_rects`,
  `take_interaction_events`, `spawn_item_in_inventory` (items created directly in a
  character's inventory: no body, no component state). Repair hook (§13):
  `InteractionEvent::RepairStarted` and `interaction::selected_repairable`.
- Viewer (`crates/abyssal/src/view/interaction.rs`, `viewer.rs`): the player's
  bindings drive the controlled character (keyboard hits on press, mouse hits on
  release, mouse buttons as `PrimaryMouse`/`SecondaryMouse`/`MiddleMouse`); a spawned
  human gets its inventory and an ID card; the focused item is outlined; the camera
  follows a controller's focus target; selection changes are logged. The debug door key
  E and the water keys F/G work only with the free camera.
- `animation.md` §10 step 4 corrected (stacked ladders: first match, one level).

Tests: unit tests (`geometry.rs` triggers incl. the §8.1 ladder and flips, half-open vs
strict tests, box clamp, focus distance; `focus.rs` closest-item rules: body preference,
3 px window, selection restriction, ties to the later item, trigger formula,
`requirecursorinsidetrigger`; `reach.rs` §3.8 truth table, frame conversion;
`controller.rs` aim angle; content parsing tests). Integration (`tests/interaction.rs`):
button wired to a door (with/without ID card, OnUse hook), door with integrated buttons,
plain door needing an equipped crowbar, ladder grab/climb/Deselect ignored/let go,
stacked ladders, periscope select/walk/pose/view target/deselect, bracket
auto-interaction, cabinet select/deselect, picking from the floor, timed pick, Aim block,
must-deselect when walking away, OnUse effects applied. Install
(`tests/interaction_install.rs`, ignored): §16.1 (trigger rect, 12 px reach, grip,
climbing, opening hatch 395 from the ladder and climbing through, Deselect ignored, D
lets go), §16.2 (focus at the centre, select, E without a screwdriver, deselect), §16.3
(walks to x ≈ 1331.5, coilgun 584 view target with offset 750, faces right, deselect),
§16.4 (cabinet selection, access to its contents), a human opening door 263 with buttons
(not without an ID card).

Not implemented (hooks): item interaction types other than `Examine`, pets and custom interactions,
dragging/treating beyond the selected-character bookkeeping (§12), label mode (§4.6), wires and rewiring
(§3.4 step 6: wires are never interactable), remote controllers (step 10), selective
colliders, `Contained` requirements at use time, `allowusewhenbroken`, `deleteonuse` removal (reported in
the event), §5 step 13 "no stand while a pose-controlling secondary
controller holds the user", machine interfaces (§14), the controller network event
(§9.7), the door repair diversion, jamming, client sounds, messages and the progress
bar.

Worn items with `allowusewhenworn` are used like held ones, and the aim assist follows the setting and is 0 while a
wire is laid (2026-12-22, `info/skills.rs` `usable_when_worn`, `focus.rs` `AimAssist`).

Messages (§3.8, §6.1 steps 3–4 and 8, §9.2; 2026-12-22): `InteractionEvent::Refused` with a `Notice`
(text and tone) and `InsufficientSkills`, shown by `view/hud.rs`; hover texts of machines for people
(`kickoutcharactermsg`, `putothercharactermsg`): `interaction_prompts`. Test `tests/occupants.rs`.

Attached users (§9.4 steps 3 and 6, 2026-12-22): `controller::stick`; a removed item lets its user go; items
created during the round have working controllers too. Test `an_enemy_boards_in_a_pod`.

Putting a dragged character in (§9.2 step 3) and `SpawnItemOnSelected` (§9.4 step 5): 2026-12-22, test
`the_helpless_are_put_into_machines`. The spawned item is made at once, not at the end of the tick. Not done:
the hover texts `KickOutCharacterMsg` and `PutOtherCharacterMsg`, and the linked character of the spawned item.

Assumptions:
1. Humanoid characters count as the player team for `NonPlayerTeamInteractable` (§3.2).
2. "Both hands disabled" = hands locked (`cpr-and-dragging.md` §2.6) or both hand limbs
   missing or severed.
3. The ID-card access rule passes every card (no sub-specific cards or teams yet).
4. `Door.Select` returns success only when broken, so a door toggle by click does not
   apply `OnPicked` and is not "interacted" (§6.3 "returns success when broken").
5. Controllers wired to a door are found recursively through non-power connections
   (`doors.md` §5.3 "connected recursively").
6. The secondary-item reach limit applies to humanoids only (non-humanoids have no arm
   length).
7. The `Control` use of the selected item runs for characters without an inventory too
   (steps 1–2 need one).
8. Controller `OnActive` is left to the item loop's generic component pass (applied with
   the item's root character, not the user); `ControllerActive` is reported.
9. Stale focus (an item that just entered an inventory) is kept until the next 0.05 s
   refresh, as written.

Spec questions: whether §3.4 step 7 really answers with the linked item's distance when
the item itself is closer (Humpback nav terminal, 114 px instead of 0); whether the
controller's `OnActive` with the user replaces the generic `OnActive` of the item loop;
whether `Controller.Use`'s own `OnUse` (dt 1) and item use's `OnUse` (dt) both apply
(both are applied now, as §9.5 and §10.2 read).
