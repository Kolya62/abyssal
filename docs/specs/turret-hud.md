# Turret HUD (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79. Describes what the controlled
character C sees while it operates a turret through a periscope (or any controller that
focuses a turret): which parts of the normal HUD are hidden, moved or kept — for every
selectable item (controllers, machines, chairs), §2 — the screen tint
of the turret, the battery charge bar, the ammunition slots, the low-power, no-ammo and
broken-loader flashes with their sound, and when the turret crosshair is dimmed.

Not covered: the turret's simulation (`turrets.md`), its world drawing and the crosshair
geometry (`turrets.md` §13), the camera while focused (`camera.md` §8), the generic HUD
(`character-hud.md`), the slot drawing itself (`inventory-hud.md` §5), the turret's world
sounds (`world-audio.md` §6.7, turret row).

Written in our own words; no code copied. "Derived" = follows from reading the reference
source and the install's data; nothing here has been compared with the running game yet
except the reference screenshot of §13.1 (UNVERIFIED list at the end).

Related (abbreviations): `turrets.md` (TU), `character-hud.md` (CH), `inventory-hud.md`
(IH), `interaction.md` (INT: §9 controllers, §14.2 active interfaces), `gui-layout.md` (GL:
rect transforms §2, nine-slice §9.4, progress bar §10.11, tooltips §7), `ui-style.md` (US:
§3 scales, §5.1 named colours), `power.md` (PW: §5.4 directly wired batteries, §6
effective capacity), `crew-and-orders.md` (CO §4.5), `chat.md` (CB §7.2),
`status-monitor.md` (SM §9.7 report buttons), `objectives-hud.md`, `audio.md` (UI sounds),
`texts.md`.

Path abbreviations: `S/` = `Barotrauma/BarotraumaShared/SharedSource/`,
`C/` = `Barotrauma/BarotraumaClient/ClientSource/`, `X/` = `Libraries/XNATypes/`.

## Sources

- `C/Items/Components/Turret.cs` (HUD draw: tint, battery status, charge bar, ammo slots,
  flashes, crosshair readiness; flash timer; the bar's creation)
- `S/Items/Components/Turret.cs` (flash triggers inside the launch attempt, `HudTint`,
  failed-attempt counter, projectile limit)
- `C/Items/Components/Machines/Controller.cs`, `S/Items/Components/Machines/Controller.cs`
  (focus target HUD forwarding, "no signal" text, HUD hiding of crew list and chat,
  `HideHUD`, `HideAllItemComponentHUDs`)
- `C/Characters/CharacterHUD.cs` (inventory hidden while a controller hides the HUD, item
  HUD pass), `C/Characters/Character.cs` (locked HUD), `C/Characters/Health/CharacterHealth.cs`
  (health bar and icons pushed down while locked)
- `S/Characters/Character.cs` (selected-item setter: crew list auto-hide / restore;
  selected-character chat auto-hide), `C/Items/CharacterInventory.cs` (number-key input
  inside the inventory update)
- `C/GameSession/CrewManager.cs` (crew list auto-hide, report buttons hidden while locked),
  `C/GUI/ChatBox.cs` (chat auto-hide), `C/Networking/GameClient.cs` (client button row
  hidden)
- `C/Items/Item.cs` (item HUD update/draw lists), `C/Items/Components/ItemComponent.cs`
  (`ShouldDrawHUD`)
- `C/Items/Inventory.cs` (slot drawing with no inventory, slot sprite, inventory scale),
  `C/GUI/GUIProgressBar.cs` (fill rectangle), `C/GUI/GUIComponent.cs` (tooltip at a point
  rectangle), `C/GUI/GUI.cs` (integer scale helper), `C/GUI/RectTransform.cs` (local
  scale), `C/GUI/GUIStyle.cs` (broken icon)
- `S/Items/Components/Power/PowerContainer.cs` (effective capacity)
- `X/Rectangle.cs` (inflate with float amounts — MIT)
- Install data: `Content/UI/style.xml` (`DeviceProgressBar`, `BrokenIcon`, named colours),
  `Content/Sounds/sounds.xml` (`PickItemFail`), `Content/Items/Weapons/*.xml`,
  `Content/Items/Alien/alienitems.xml`, `Content/Map/Thalamus/thalamusitems.xml`,
  `Content/Items/SearchLight/searchlight.xml`, every item with a `<Controller>` (§2.3),
  vanilla `.sub` files (saved `<Turret>`
  attributes), `Content/Texts/*/` (keys of §15), `Barotrauma.runtimeconfig.json`
  (.NET 8, for the float → int conversions of §16)

---

## 1. Terms and when the turret HUD is drawn

- **C** = the controlled character; **P** = the item C has selected (the periscope) with a
  `Controller` component; **T** = P's **focus target**: the turret item found from P's
  `position_out` recipients (TU §4.1, INT §9.5: first recipient whose prefab has
  `focusonselected`, condition > 0, not a power connection, then recursively through
  connection panels). **Turret** = T's `Turret` component.
- g = GUI scale, u = inventory scale (US §3; IH §1.3). `int(x)` truncates toward zero.
  All rectangles are (x, y, w, h) in screen pixels, origin top-left.
- **Locked HUD**: CH §1 (P's controller is used by C, has `hidehud` (default **true**),
  and P's connection panel is not in use by C).

The turret HUD is drawn as part of CH §4.4 step 4 (item HUD pass A, CH §13.1) when all
hold:
1. C can interact with P (or the sub editor is open) and the hide-HUD flag (CH §1; never
   set in vanilla) is off;
2. P's `Controller` is one of P's active HUD components (INT §14.2). While C uses P's
   connection panel (screwdriver), that panel's HUD priority 10 makes it the only active
   HUD, so the turret HUD disappears (and the HUD is no longer locked, CH §1);
3. T exists and C's view target is T (the controller sets the view target every time it
   finds T);
4. the component's `ShouldDrawHUD` passes. For the turret this is the default rule:
   false only when **T itself** has a `Controller` used by C with
   `hideallitemcomponenthuds` (no vanilla turret has a controller).

Then P's controller draws the HUD of **every** component of T whose `ShouldDrawHUD`
passes (T's `canbeselected` is not checked; vanilla turrets have it false). Of the vanilla
components of a turret item only `Turret` draws anything: `Repairable` and
`ConnectionPanel` draw only for their own selected user, lights draw nothing, and the base
HUD overlay (CH §13.1) is absent on vanilla turrets. After T's components, the controller
draws the "no signal" text when the turret's user is not C or the turret is not actively
used (TU §4.2): `sonarnosignal`, LargeFont, `gui.Red`, background black × 0.66 with padding
int(10 g), centred at (W/2, 0.3 H) (CH §13.7).

A turret item that C selects directly (a mod with `canbeselected="true"`) draws the same
HUD through the normal pass A; no vanilla turret allows it.

Without a focus target (no wired turret, turret broken, periscope without power) there is
no turret HUD at all, but the HUD stays locked (rules of §2 that depend on the locked HUD or
on `hidehud` still apply).

## 2. HUD hiding by selected items (all controllers and machines)

This section covers every item C can select, not only periscopes, so one implementation
serves all of them. "Selected" = C's **selected item** (primary slot); "secondary" = C's
**selected secondary item** (items whose `Controller` has `issecondaryitem`, e.g. bunks and
outpost chairs). Everything here is client-side and applies only to C (the local player).

### 2.1 Conditions

Three independent conditions drive the hiding:

- **H** ("controller hides HUD"): the selected item has a `Controller` whose **user is C**
  and whose `hidehud` is true (**default true**; "Should the HUD be hidden" in the editor).
  The user is C only after the controller accepted C's selection (`interaction.md` §9: its
  own select rules, `canbeselectedbycharacters`, kick-out, putting another character
  inside — then *that* character is the user). Pressing a controller's button with
  `canbepicked` (buttons, switches, levers, valves) never makes C a user.
- **L** ("locked HUD", CH §1): H, and C is not using the same item's connection panel;
  also while the campaign interface is open.
- **F** ("focus"): the selected item's controller found a focus target in its secondary use
  this tick (INT §9.5 step 3: periscope with a wired turret, surveillance centre with a
  camera; needs `position_out`, power and an intact `focusonselected` target). F does not
  depend on `hidehud`.

### 2.2 What each HUD part does

| HUD part | Hidden / changed when | Rule |
|---|---|---|
| own inventory — hotbar slots 1–0, equipment slots, bag/hand slots, their condition and contained-state bars, hand icons, equip buttons, open sub-inventories, locked overlay | **not drawn while H** (no connection-panel exception for drawing); also while knocked down, campaign interface, fade to black | IH §2.12 |
| own inventory input — number-key hotkeys (1–0), clicks, drag and drop, double clicks, quick actions | **off while L** (the inventory update does not run; slot highlights are cleared); also without input, both hands disabled, campaign interface | IH §2.12, §8.8 |
| portrait box (info area) | not drawn while L; no hover glow, tooltip, click | CH §5 |
| health bar, affliction icon row, hidden-icon row | while L: moved down by the portrait area height (1080p bar (1711, 1013, 188, 50)); the bar is not focusable (no hover, no click) | CH §6.6 |
| crew list | auto-hides when C's selected item is **set to any item**; returns to the preference when it is set to none; also auto-hides at the start of F (event, below) | CO §4.5 |
| chat box | auto-hides only at the start of F (and, with a scaled HUD on a non-ultrawide screen, when C selects a character); returns to the preference when the controller stops being used by C | CB §7.2 |
| report buttons beside the chat | not shown while L (checked every update while C can issue orders) | SM §9.7 |
| multiplayer client button row (top right) | hidden while the selected **or secondary** item has a `Controller` with `hidehud` true (user not checked) | network client HUD |
| objectives, indicators, interaction icons, focus overlay, progress bars, messages, boss bars, held/equipped item HUDs | unchanged (a held ranged weapon draws no crosshair while any item is selected, CH §13.3) | CH §4.4 |

Auto-hide of the crew list and chat is an **event**, not a state: it closes them once
without touching the player's preference; the player can reopen either with its toggle
while still operating, and they stay open. The F event fires on the first secondary use
that finds a focus target after C started using the controller (one per use; a later loss
and regain of the target does not fire again until the controller was released).

### 2.3 Vanilla items

| Item (identifier) | Component | Select kind | H / L | F | Effect while used |
|---|---|---|---|---|---|
| `periscope` (and legacy railgun controllers) | `Controller` | primary | yes | yes with a working turret | inventory hidden and locked, portrait hidden, bar moved, crew list + chat hidden, report buttons hidden, turret HUD (§3) |
| `surveillancecenter` | `Controller` (`requirepower`) | primary | yes | yes with a powered camera | as periscope, without turret HUD |
| `defendableposition` | `Controller` | primary | yes | no | inventory hidden and locked, portrait hidden, bar moved, crew list hidden, report buttons hidden; chat stays |
| `boardingpod`, `clowncrate` (go inside), `deconstructor` (only when put inside by another character) | `Controller` | primary | yes (for the character inside) | no | as `defendableposition` |
| `button`, `switch`, `lever`, `valve`, `alienbutton`, `opdeco_medcurtain*` | `Controller` (`canbepicked`, not selectable) | picked only | no | no | nothing |
| `bunk`, `bunkwrecked`, `op_cafeteriachair`, `opdeco_chair1/2`, `opdeco_officechair`, `opdeco_wheelchair2`, `opdeco_bunkbeds`, `opdeco_bunks1`, `opdeco_hospitalbed`, `opdeco_prisonbed` | `Controller` (`hidehud="false"`, `issecondaryitem`) | secondary | no | no | nothing (secondary selection does not set the selected item, so even the crew list stays) |
| nav terminal (`Steering`), sonar monitor, reactor, engine/pump/battery/junction panels, fabricators, medical fabricator, deconstructor (normal use), cabinets and other containers, status monitor, … | no `Controller` | primary | no | no | crew list auto-hides; everything else stays (inventory visible and usable, portrait, health bar, chat); the machine's own interface frames are drawn (`machine-interfaces.md`) |

No vanilla sub chair has a `Controller` (the selectable chairs are outpost decorations);
mods can add any combination — the conditions of §2.1 decide, not the item kind.

### 2.4 When parts come back

- **Inventory, portrait, health bar position, report buttons, button row**: re-evaluated
  every frame/update from the current state, so they return on the **first frame** after H
  / L ends. No fade, no slide, no delay (the hide-HUD flag of CH §1 with its 0.1 s expiry is
  never set in vanilla).
- H / L end when C's selected item changes or is cleared (deselect key, selecting the
  controller again, anything that clears C's selection, INT §9.6, §10), or when the
  controller stops using C: every controller update clears its user (and C's selection,
  INT §9.6 "stop using") when C is removed, no longer selects the item, fails the
  can-interact check (run once per 1 s interval), is in the wrong environment
  (`usablein`), or the item sits in an inventory without C attached — except that a
  controller with `forceusertostayattached` keeps a stunned, knocked-down or handcuffed
  user. The parts of §2.4 then return on the next frame.
- **Crew list**: returns to the preference when C's selected item is set to none (also on
  entering the game screen or switching characters, CO §4.5, §5.3), sliding back in over
  0.5 s (SmoothStep, CO §4.5).
- **Chat box**: returns to the preference when the controller stops being used by C, if it
  had auto-hidden it (F happened), sliding in over 0.2 s (CB §7.1).
- While still operating, losing the focus target (turret broken, periscope unpowered) does
  not bring anything back: H / L hold as long as C uses the controller.

### 2.5 Animations

- Inventory, portrait, health bar move, report buttons, button row: **instant** (no fade,
  no slide).
- Crew list: slides left off-screen / back over 0.5 s with SmoothStep (CO §4.5).
- Chat box: slides left / back over 0.2 s with SmoothStep (CB §7.1).
- Screenshot check (§13.1): crew buttons, chat button, objectives, outpost interaction
  icons and the moved health bar are visible; inventory and portrait are not.

### 2.6 Quirk: connection panel at a `hidehud` controller

If C is somehow both the controller's user and using the same item's connection panel,
the inventory is still **not drawn** (draw rule ignores the panel) but is **not locked**
(L is false), so number keys and clicks act on an invisible inventory. In vanilla this
needs C to be the periscope's user while rewiring it, which the separate select keys
normally prevent; reproduce the two rules as written.

## 3. Turret HUD draw order

Every frame, in this order (all drawn immediately, none of them is a GUI component in the
update list):

1. base component HUD overlay (CH §13.1; none on vanilla turrets);
2. **screen tint** (§5);
3. gather the ammunition list and the battery status (§4) — always, even when no
   indicator is shown, because the crosshair needs them;
4. **charge bar** (§6) if `ShowChargeIndicator` and total power consumption > 0;
5. **ammunition slots** (§7) and their flash outline if `ShowProjectileIndicator`;
6. the **crosshair** and pointer with the cursor hidden (§9, TU §13).

Then P's controller draws "no signal" if needed (§1).

## 4. Data gathered every frame

### 4.1 Ammunition list

An ordered list of entries, each an item or **empty**:
1. T's own `ItemContainer` (first one; vanilla turrets have none), then
2. the first `ItemContainer` of **every** item T is linked to, in link order. Unlike the
   launch search (TU §9), links are **not** filtered by the prefab's allowed links and
   broken items are not skipped; linked items without a container (the periscope, other
   turrets) add nothing.

For each container: all its items in slot order (every item of a stack separately), then
max(capacity − item count, 0) empty entries. Empty entries therefore come after the items of
their container, not at their slot positions (a 6-slot loader with shells in slots 2 and 5
shows shell, shell, then 4 empty slots).

### 4.2 Battery status

Over the batteries **directly wired** to T's power input, counted as in TU §10.1 (power
outputs of items with a `PowerContainer`, item condition > 0, output not disabled):
- **charge** = Σ charge; **capacity** = Σ effective capacity (PW §6: capacity × talent
  multiplier);
- **total power consumption** E = Σ over **all** powered components of T (turret and child
  lights alike) of their `PowerConsumption` (instance value, saved in the sub), the
  turret's own one multiplied by the active ammunition's power multiplier (TU §9.2);
- **fill** = 1 if E ≤ 0, else charge / capacity if capacity > 0, else 0;
- **charged** = charge × 3600 > E;
- **has power to shoot** = TU §10.1 (instantaneous battery power ≥ energy per shot; the
  energy per shot includes the ammo multiplier and the user's turret power cost stat).

## 5. Screen tint (`HudTint`)

`HudTint` (turret attribute, colour "R,G,B,A", default 0,0,0,0, saved in subs, editable,
kept when the turret is swapped): if A > 0, a filled rectangle over the whole screen
(0, 0, W, H) in colour (R, G, B, 255) × (A / 255) — every channel including alpha scaled
by A/255 with per-channel truncation — blended like every filled GUI rectangle (GL §9.5).
No vanilla turret or vanilla sub sets a non-zero tint (all 340 saved turrets in the vanilla
subs store 0,0,0,0); it exists for mods.

## 6. Charge bar (`ShowChargeIndicator`)

Shown only when `ShowChargeIndicator` is true **and** E > 0. It shows the stored charge of
the turret's batteries. There is **no separate indicator** for the turret's own wind-up
charge (chaingun, pulse laser): "charge" in the attribute name means battery charge.

### 6.1 Geometry

One bar per turret component, created when the item is loaded: a progress bar, child of
the canvas (GL §2.1), relative size (0.18, 0.03) of the UI rectangle, min size (100, 20),
anchor and pivot `BottomCenter`, relative offset (0, 0.01) (mirrored: upwards), style
`DeviceProgressBar`, not focusable. It is a canvas child, so a resolution change resizes it
(GL §2.6). Neither `hudscale` nor `inventoryscale` affects it.

- size = (max(int(UIwidth × 0.18), 100), max(int(H × 0.03), 20)) × local scale (§6.4);
- top-left = (W div 2 − w div 2, H − h − int(H × 0.01)) (canvas: centred on the **whole**
  screen also on ultrawide, width from the 16:9 UI width);
- `DeviceProgressBar` (install): padding 0; frame sprite `UIAtlasDevices.png` (120, 404,
  134, 67) sliced at (150, 436, 224, 439); fill sprite (256, 404, 134, 67) sliced at (286,
  436, 360, 439); both not tiled. Corner sizes: 30 × 32 px.
- **fill rectangle** (GL §10.11): border scale s = min(1, w / 64, h / 60, sliced-sprite
  scale) clamped to [0.1, 10] (GL §9.4, crossed axes); left border b = 30 × s;
  fill x = x + int(b), width = round((w − 2b) × value) (at least 1), full height. At 1080p:
  s = 0.5333, fill area (804, 1038, 313, 32).

### 6.2 Fill and colour

- value = fill (§4.2); colour = `gui.Green` (154, 213, 163) if charged and has power to
  shoot; `gui.Orange` (243, 162, 50) if charged but not enough instantaneous power;
  `gui.Red` (245, 105, 105) if not charged (US §5.1).
- The frame is drawn in white (style colour); the fill sprite is drawn in the colour and
  clipped to the fill rectangle (GL §10.11).

### 6.3 Required-charge marker

After the bar: a filled rectangle (fx + int(Praw / (capacity × 3600) × fw), y, 2, h) in
white × 0.5, where (fx, fw) = the fill rectangle at value 1 and **Praw** = the turret's own
`PowerConsumption` (no ammo multiplier, no stat, lights not included). It is not clipped:
with Praw > capacity × 3600 it lies right of the bar. With capacity 0 the division gives
+∞, whose conversion lands far off-screen (§16): no marker. Example (screenshot §13.1):
coilgun, Praw 1000, two supercapacitors (capacity 40): int(1000 / 144 000 × 313) = 2 →
x = 806.

### 6.4 Low-power flash on the bar

While the low-power flash runs (§8), with t = the flash timer (s):
- value := 1 (full bar);
- colour := colour of §6.2 × sin(12 t): per-channel truncation, alpha included; negative
  factors give 0 (transparent), so the fill blinks: visible for t in (0, 0.262), hidden
  (0.262, 0.524), visible (0.524, 0.785), hidden (0.785, 1.0);
- the bar's **local scale** := (k, k), k = 1 + 0.02 × sin(15 t) (from 0.98 to 1.02), so
  width and height pulse by a few pixels around the fixed bottom centre.

**Quirk (reproduce):** the local scale is never reset. After a flash the bar keeps the scale
of the last frame drawn during the flash (at 60 fps with t ≈ 0.983: k ≈ 1.016, bar
350 × 32 instead of 345 × 32 at 1080p) until the next low-power flash changes it again or
the item is reloaded. The slots of §7 follow the scaled bar's top edge.

## 7. Ammunition slots (`ShowProjectileIndicator`)

### 7.1 Layout

With the list of §4.1 (n entries) and the bar's current rectangle (bx, by, bw, bh) — used
even when the bar itself is not drawn:
- slot size (sw, sh) = (int(68.425 × u), int(69.0 × u)) (the inventory slot sprite of
  IH §2.1 × u; no aspect adjustment); spacing (dx, dy) = (int(5 g), int(20 g));
- per row q = min(n, 6); rows = ⌈n / q⌉; row width tw = q × sw + (q − 1) × dx;
- origin (ox, oy) = (W div 2 − tw div 2, by − (sh + dy) × rows);
- entry i: rect (ox + (i mod q) × (sw + dx), oy + (i div q) × (sh + dy), sw, sh). Rows
  fill left to right, top to bottom; the last row is left-aligned (not centred), and the
  bottom row's bottom edge is dy above the bar.
- n = 0 (no containers): nothing is drawn (the arithmetic overflows, §16).

1080p, n = 1 (coilgun): slot (933, 963, 54, 55); its contained-state strip (937, 1023,
46, 12). Other values: §13.

### 7.2 Slot drawing

Each entry is drawn as one inventory slot (IH §5.1) with a fresh visual slot (rect as
above, no draw offset, no highlight, sub-inventory direction −1) and **no inventory**:
- slot sprite white (no parent item, never greyed or locked);
- no drop-target glow, no hotkey, **no stack count** (all need an inventory);
- the item (if any) is drawn with D = true: condition bar or contained-state indicator
  (IH §5.3, strip **below** the slot), quality glow, item icon with shadow (IH §5.2; never
  halved, since that rule needs an inventory; the health-window dimming still applies),
  side icons (IH §5.6; all three read only the item here: ignore mark, deconstruction
  mark, stolen);
- empty entries: the bare slot sprite (no slot icon: there is no item inventory).

Vanilla consequence: a coilgun, chaingun, flak or pulse loader shows its ammo box with the
box's `bullet` contained-state bar = the box's condition fraction (the boxes set
`showconditionincontainedstateindicator`); a railgun loader shows each shell with its
condition bar when damaged; an empty loader shows an empty slot.

### 7.3 No-ammo and broken-loader flash

Drawn after the slots, while the corresponding flash runs (§8), t = flash timer:
- rect = (ox, oy, tw, sh) — the **top row only**, even with two rows — inflated by
  e = lerp(3, 8, |sin(5 t)|) (truncated, XNA inflate: x −= int(e), w += 2 int(e));
- colour = `gui.Red` × max(0.5, sin(12 t)) (per-channel truncation, alpha included);
- **no ammo**: rectangle outline, thickness 3 (inside the rect, GL §1);
- **loader broken** (instead): the same outline; then the style sprite `BrokenIcon`
  (`MainIconsAtlas.png` (898, 386, 123, 123), origin centre) at the rect's integer centre,
  same colour, scale = rect height / 123; then a tooltip with text `turretloaderbroken` at
  the point (ox + tw + int(10 g), oy + sh div 2 − int(9 g)) — a zero-size target rectangle,
  so the box's top-left is that point unless GL §7's overflow rules move it.
- Only one of the two is drawn (no-ammo wins if both flags were set, which §8 prevents).

## 8. Flashes

Three per-turret flags (low power, no ammo, loader broken) and one shared timer.

### 8.1 Triggers (inside the launch attempt, TU §7)

Only where the launch attempt runs locally: in **single player**. A multiplayer client
returns from the launch attempt before these checks, and the server has no controlled
character, so **multiplayer clients never see these flashes or hear their sound**.

- **Low power**: the power check of TU §7.1 fails (not ignoring power), the low-power flag
  is off, and the character passed to the attempt is C (a periscope trigger from C, TU §11;
  sender-less triggers pass none) → low-power flag on, play UI sound `PickItemFail`.
  The reload is raised as in TU §7.1 regardless.
- **Ammo failure**: in a launch iteration with no projectile (and launching without one is
  not allowed) or with every linked loader missing its required items (and that is not
  allowed) (TU §7.2): the turret's failed-attempt counter += 1 — for **every** failing
  attempt, whoever triggered it. Then, if neither ammo flag is on, the character is C and
  the counter > 20: the counter := 0; the loader-broken flag goes on if a linked loader
  (allowed link) with condition ≤ 0 was met during this iteration's loader search, else
  the no-ammo flag; play `PickItemFail`.
- A successful ammo check in a launch iteration sets the counter to 0.

The counter exists because a fresh ammo box spawns its round one tick later (TU §9.3): a
few failed attempts are normal. Holding the trigger with an empty loader: first flash
after 21 failed attempts (21 ticks with the trigger held every tick, once nothing else
blocks — reload, charge and the projectile limit come first in TU §7.1); while a flash runs
the counter keeps growing, so a new flash starts on the first failure after the previous
one ends: one flash (and one sound) per second while held.

### 8.2 Timer

In the turret's update (every tick in which the turret updates; the client part runs
before the barrel rotation of TU §5): if any flag is on, timer += dt; when timer ≥ 1 s: timer := 0 and **all three** flags off. A flag raised
while another flash runs shares the running timer (it ends early).

## 9. Crosshair readiness (correction to TU §13)

The crosshair is drawn white when **ready**, else white × 0.2, where ready = reload ≤ 0
**and** charged (§4.2, battery charge × 3600 > E) **and** the projectile limit is not
reached (`MaxActiveProjectiles` ≥ 0 and active projectiles ≥ it) **and** the ammunition
list of §4.1 has at least one item. The turret's wind-up charge (TU §6) is **not** part of
it. Consequences: an unpowered or battery-less turret is always dimmed, even one with
E = 0 such as `depthchargetube` (0 × 3600 > 0 is false) unless a battery with some charge is
wired directly to it; a turret whose loader holds an empty ammo box (condition 0) still
counts as having ammunition.

Cursor: hidden (CH §13.2) while the turret has a crosshair or pointer sprite, the mouse is
on no GUI component and the game is not paused; only then are the crosshair (scale
√camera zoom) and pointer drawn (TU §13).

## 10. Interaction

None. The bar and the slots are drawn manually, are not in the GUI update list and are
never hit-tested: no hover, tooltip, highlight, click, drag or drop, and they do not count
as "mouse on GUI", so clicking over them fires the turret and the cursor stays hidden. The
only tooltip is the broken-loader one (§7.3), drawn unconditionally during its flash.
Ammunition is loaded at the loaders themselves (container windows, IH §4).

## 11. Sounds

- `PickItemFail` UI sound (`Content/Sounds/PickItemFail.ogg`, `audio.md`) at each
  low-power flash start and each ammo/loader flash start (§8.1). No other HUD sound: the
  bar and slots are silent; the "no signal" text has none.
- The turret's world sounds while operated (launch `OnUse`, start/move/end move sounds,
  charge sound) are `world-audio.md` §6.7.

## 12. Vanilla values

| Turret (identifier) | `showchargeindicator` | `showprojectileindicator` | `PowerConsumption` (prefab) | Ammo sources |
|---|---|---|---|---|
| `coilgun`, `doublecoilgun` | true | true | 1000 | `coilgunloader` (1 slot) |
| `chaingun` | true | true | 400 | `chaingunloader` (1) |
| `flakcannon` | true | true | 10000 | `flakcannonloader` (1) |
| `pulselaser` | true | true | 7500 | `pulselaserloader` (1) |
| `railgun` | true | true | 20000 | `railgunloadersmall` (6) |
| legacy railgun | true | true | 20000 | `railgunloader` (5), single loaders (1) |
| `alienturret`, `alienturret_new` | true | true | 10000 / 100 | linked containers |
| `fleshgun1` | true | true | 1000 | `fleshgunloader1` (1) |
| `fleshspike1` | true | true | 0 → no bar | linked containers |
| `depthchargetube` | — (false) | — (false) | 0 | `depthchargeloader` (no indicators) |
| `searchlight`, legacy searchlight | false | false | 10000 | — |
| `turrethardpoint`, `largeturrethardpoint`, wrecked turrets | — (false) | — (false) | — | — |

Saved instances override `PowerConsumption` (vanilla subs store 0, 10, 100, 400, 1000, 1400,
5000, 6125, 10000, 16000, 20000), which changes E and the marker. No vanilla turret sets
`hudtint` other than 0,0,0,0. Loader capacities from the install (each ammo box is one
entry: boxes are items in the loader's single slot).

## 13. Rectangles at other resolutions

### 13.1 1920 × 1080 (hudscale 1, inventoryscale 1), coilgun with one loader

| Part | Rectangle |
|---|---|
| charge bar | (788, 1038, 345, 32) |
| fill area (value 1) | (804, 1038, 313, 32) |
| ammo slot | (933, 963, 54, 55) |
| contained-state strip | (937, 1023, 46, 12) |
| moved health bar (CH §6.6) | (1711, 1013, 188, 50) |
| "no signal" text centre | (960, 324) |

Checked against the user's reference screenshot (original, 1920 × 1080, coilgun): bar
frame ≈ 788–1132 × 1038–1070, green fill from x 804 to 1116, marker at x 806, slot ≈ 934–985 ×
964–1016, bullet bar ≈ 938–982 × 1024–1033, health bar bottom right. Pixel-exact parity is
the §19 scene.

### 13.2 Other settings (n = 1)

| W × H, hud/inv scale | g | u | bar | fill area | slot | strip |
|---|---|---|---|---|---|---|
| 1920×1080, 1.25 / 1 | 1.25 | 0.8 | 788,1038,345,32 | 804,1038,313,32 | 933,958,54,55 | 937,1019,46,12 |
| 1920×1080, 1 / 1.25 | 1 | 1.0 | 788,1038,345,32 | 804,1038,313,32 | 926,949,68,69 | 930,1023,60,15 |
| 1280×720 | 0.667 | 0.533 | 525,692,230,21 | 535,692,209,21 | 622,643,36,36 | 626,682,28,8 |
| 1366×768 | 0.711 | 0.569 | 561,738,245,23 | 572,738,222,23 | 664,685,38,39 | 668,727,30,8 |
| 2560×1440 | 1.333 | 1.067 | 1050,1383,460,43 | 1071,1383,417,43 | 1244,1284,72,73 | 1248,1364,64,16 |
| 3840×2160 | 2 | 1.6 | 1575,2075,691,64 | 1605,2075,631,64 | 1866,1925,109,110 | 1870,2046,101,24 |
| 2560×1080 (ultrawide, UI width 1920) | 1 | 0.933 | 1108,1038,345,32 | 1124,1038,313,32 | 1249,954,63,64 | 1253,1023,55,13 |
| 1280×1024 | 0.807 | 0.646 | 525,984,230,30 | 540,984,200,30 | 618,924,44,44 | 622,972,36,9 |
| 800×600 | 0.486 | 0.389 | 328,574,144,20 (min height) | 338,574,124,20 | 387,539,26,26 | 391,567,18,5 |

Strip = IH §5.3 outside strip: (x + 4, slot bottom + int(11 g) div 2, sw − 8, int(15 u)).

### 13.3 1080p with more entries

| n | rows | first slot | row width |
|---|---|---|---|
| 2 | 1 | (904, 963) | 113 |
| 6 | 1 | (786, 963) | 349 |
| 7 | 2 | (786, 888) — second row starts at (786, 963) with one slot | 349 |
| 12 | 2 | (786, 888) | 349 |

## 14. Network

Everything in §4 is read from replicated state on clients (container contents, battery
charge, links, reload, active projectiles). Nothing in this spec is sent. Flashes are
single-player only (§8.1).

## 15. Localization keys

| Key | Where |
|---|---|
| `turretloaderbroken` | broken-loader tooltip (§7.3) |
| `sonarnosignal` | controller "no signal" text (§1, CH §13.7) |

Both exist in every language folder of the install that has game texts; the text comes
from the install (never copied into the repository).

## 16. Quirks (reproduce)

1. The bar keeps the local scale of the last low-power flash frame (§6.4).
2. The flash outline covers only the top row of slots (§7.3).
3. Empty slots are listed after their container's items (§4.1); links are not filtered
   (§4.1), unlike the launch search.
4. The crosshair ignores the wind-up charge and dims for any battery-less turret,
   `PowerConsumption` 0 included (§9).
5. No containers at all: the row count is ⌈0 / 0⌉ = NaN, which .NET 8 on x64 converts to
   int minimum; the origin then lies about 2³¹ px off-screen and the flash outline too —
   nothing is visible. Abyssal: draw nothing when n = 0.
6. Capacity 0 with E > 0: marker position +∞ → int minimum → off-screen; the bar is empty
   and red.
7. The ammo flash counter counts failures of every trigger source, but only C's triggers
   can start a flash (§8.1).
8. Flags raised during a running flash end with it (§8.2).

## 17. Exact vs may change

Exact: which elements are hidden or moved (§2), the conditions, rectangles and colours of
§5–§7, the ammo list order (§4.1), the flash triggers, counter and timing (§8), the
readiness rule (§9), the quirks. May change: how the slot and bar sprites are batched, as
long as the pixels match; the internal representation of flags and timers (Abyssal keeps
them on the client, §18).

## 18. Abyssal mapping

Current state (2026-12-20): `crates/abyssal/src/view/turrets.rs` finds the operated turret
(`TurretViews::aim_of`) and its crosshair dimming (`dimmed`: reload, **wind-up charge**,
projectile limit) — the wind-up term must be replaced by §9 (battery charged + ammunition
present). `crates/abyssal/src/view/hud.rs` fills `CharHudModel` (crosshair, `hud_locked`)
and `abyssal-ui/src/hud/character/` already moves the health bar and icons for the locked
HUD (CH §6.6); `hud_locked` there is set for any selected item with a `hidehud` controller —
it should also require that C is the controller's user and that P's connection panel is
not in use by C (CH §1). Crew list and chat auto-hide on item selection exist
(`view/crew.rs`, `hud/crew`).

HUD hiding (§2), one rule set for every item, driven by three flags the client computes
per frame from the simulation (selected item, its controller's user and `hidehud`, the
connection panel's user, the controller's focus target):
- **H** → the inventory HUD (`hud/inventory`) draws nothing of C's own inventory (hotbar,
  equipment slots, bars, sub-inventories). Today it stays visible — the reported bug.
- **L** → C's inventory gets no input (no number-key hotkeys, clicks or drags; highlights
  cleared); portrait, health bar shift and report buttons as today's `hud_locked` (with the
  corrected L).
- **Crew list**: hide on "selected item set" and restore on "cleared" — already so in
  `view/crew.rs`, but `CrewHud::auto_hide` also hides the **chat**, which must instead hide
  only on the F event (first focus target of a controller use) and restore when that
  controller use ends (CB §7.2); split the two.
- Secondary selections (bunks, chairs) change nothing; machines without a `Controller`
  (nav terminal, reactor, …) only hide the crew list.
- No fades: hidden parts disappear and return on the frame the flag changes; only the crew
  list (0.5 s) and chat (0.2 s) slide.

To add:
- **abyssal-ui**: a `TurretHud` part of the character HUD (e.g.
  `hud/character/turret.rs`), drawn in the item-HUD layer before the crosshair: tint,
  `DeviceProgressBar` bar (`ui/progress.rs`, with the slice-border fill rule of §6.1, which
  `progress.rs` does not apply yet), marker, slots through the inventory slot painter
  (`hud/inventory/draw.rs`) made callable for a free-standing slot without an inventory
  (§7.2 differences), flash outline, broken icon, tooltip. The bar's persistent local
  scale (§6.4) is UI state per turret entity.
- **Model** (filled by `view/turrets.rs` per frame, §4): tint; `ShowChargeIndicator`,
  `ShowProjectileIndicator`; charge, effective capacity, E, Praw, charged, has power to
  shoot; the ammunition entries (item icon data as for inventory slots, or empty); the
  flash state.
- **Simulation** (`abyssal-sim` turret launch, TU §7): emit an event for every refused
  launch attempt with the turret, the attempting character (or none) and the kind
  (low power / no ammo with "a linked loader was broken" flag), and the existing `Fired`
  event per successful iteration. The client owns the flash flags, the 1 s timer (advanced
  per simulation tick of an updating turret) and the failed-attempt counter it rebuilds from
  these events (+1 per ammo refusal of anyone, reset on a fired iteration and when a flash
  starts) — exactly §8, without the sim knowing which character is controlled. The sim's
  own `failed_attempts` field is then only needed if something else reads it. A future
  multiplayer client ignores these events (§8.1).
- **Sound**: `PickItemFail` through the UI sound path (`audio.md`) when a flash starts.
- Prefab data: `HudTint`, `ShowChargeIndicator`, `ShowProjectileIndicator` from the turret
  element (instance values win for the saveable `HudTint` and `PowerConsumption`, TU §2.1).

### 18.1 Implementation status (§2)

Done: `Simulation::hud_conditions` (H, L, F per frame; L = H until connection panels have
an interface), the own inventory not drawn under H and without input under L
(`hud/inventory` `own_hidden`, `view/inventory.rs`), the locked HUD of the character HUD
from L, report buttons hidden under L, crew list and chat auto-hide events
(`abyssal-ui` `hud/crew/hiding.rs`, table and rule tests). The multiplayer button row
does not exist.

## 19. Test plan

Unit (hand-written fixtures, no install):
1. Bar geometry for every row of §13.2 (UI width, min size, mirrored relative offset, pivot
   halves) and the fill area (border scale with crossed axes, 30-px corners).
2. Charge model: fill, charged, colour selection; E with a light component and an ammo
   multiplier; marker x (Praw / (capacity × 3600)) incl. the §13.1 example (806); capacity
   0 → no marker.
3. Ammo list: own container first, links in order, unfiltered links, items in slot order,
   empty entries appended per container, stacks expanded; slot rects for n = 1, 2, 6, 7, 12.
4. Flash state machine from an event stream: 20 refusals → no flash, 21st → flash + one
   sound; loader-broken variant; a `Fired` event resets; refusals by another character
   count but do not start a flash; low-power flash independent of the counter; shared 1 s
   timer clears all flags.
5. Low-power bar: value 1, colour × sin(12 t) with negative → transparent; scale
   1 + 0.02 sin(15 t); scale kept after the flash.
6. Flash outline rect (top row only), inflate truncation, red × max(0.5, sin 12 t); broken
   icon scale; tooltip point.
7. Crosshair readiness (§9): wind-up charge ignored; battery-less turret dimmed; empty box
   counts as ammunition; no linked container → dimmed.
8. HUD visibility (§2): locked HUD hides portrait and moves the bar; inventory hidden even
   with the connection-panel exception; the "no signal" text when the turret's user is not C.
9. HUD hiding table (§2.3) as a model test over fixture items: a `hidehud` controller with
   `position_out` and a focus target (inventory hidden, hotkeys ignored, crew list and chat
   auto-hidden, report buttons hidden); the same without a target (chat stays); a
   `hidehud="false"` secondary-select chair (nothing changes); a machine without a
   controller (only the crew list hides); deselect → all back on the next frame, the crew
   list and chat sliding (0.5 s / 0.2 s); reopening the crew list with its toggle while
   operating keeps it open; a 1 s can-interact failure ends H.

Screenshot parity addition: Humpback nav terminal selected (inventory and portrait
visible, crew list hidden, chat open) next to periscope scene A (inventory hidden).

Simulation fixture: a turret with a broken loader and a periscope trigger from a character
emits "no ammo, loader broken" refusals; a power-starved turret emits low-power refusals
with the character; a sender-less trigger emits them with no character.

Screenshot parity (install, `#[ignore]`, 1920 × 1080, Humpback coilgun through periscope
534, compare with the original):
- A. idle, full supercapacitors, ammo box partly used (matches §13.1 / the user's
  screenshot);
- B. batteries empty: red empty bar, dimmed crosshair;
- C. a frame during the low-power flash (t ≈ 0.1 s) and one second later (persistent
  scale);
- D. no-ammo flash (empty loader, trigger held 21 ticks);
- E. broken loader: outline, broken icon, tooltip;
- F. railgun with 6-slot loader and two shells (empty entries after the shells);
- G. 1280 × 720 and 2560 × 1080 versions of A;
- H. a fixture turret with `hudtint="255,0,0,128"`.

## UNVERIFIED (running-game checks only)

- U1 Persistent bar scale after a low-power flash (§6.4): in single player, wire a coilgun
  to an almost empty supercapacitor, fire until the low-power flash plays, wait 2 s and
  measure the bar width (expected ≈ 350 px at 1080p instead of 345).
- U2 Depth charge tube crosshair dimmed without a wired battery (§9): operate a
  `depthchargetube` with a loaded charge and compare the crosshair brightness with a
  coilgun's.
- U3 Flash cadence (§8.1): hold the trigger on an empty coilgun loader and count
  `PickItemFail` sounds over 10 s (expected 10, the first after ≈ 0.35 s).

## Decisions for the user

None.

## Ledger notes (to apply)

- `C/Items/Components/Turret.cs` — add to notes: "HUD: screen tint, battery charge bar
  with required-charge marker and low-power flash (persistent scale quirk), ammunition
  slots from own and linked containers, no-ammo / broken-loader flash with tooltip,
  crosshair readiness incl. battery charge. (spec: docs/specs/turret-hud.md)"
- `S/Items/Components/Turret.cs` — add to notes: "Flash triggers in the launch attempt
  (single player only), failed-attempt counter. (spec: docs/specs/turret-hud.md §8)"
- `C/Items/Components/Machines/Controller.cs` — add to notes: "Focus-target HUD forwarding,
  'no signal' text, crew list / chat auto-hide. (spec: docs/specs/turret-hud.md §1–§2)"
- `C/Characters/CharacterHUD.cs` — add to notes: "Inventory drawn unless a hidehud controller
  is used; inventory input (incl. number keys) off while the HUD is locked.
  (spec: docs/specs/turret-hud.md §2)"
- `S/Characters/Character.cs` — add to notes: "Selected-item setter auto-hides / restores
  the crew list (client). (spec: docs/specs/turret-hud.md §2.2)"
- `C/Characters/Character.cs`, `C/Characters/Health/CharacterHealth.cs` — locked HUD
  (already in character-hud.md); add the cross-reference to turret-hud.md §2.

## Implementation status (Abyssal)

Implemented 2026-12-20 from this spec (except §2, the crew HUD agent's):
- §4: `Simulation::turret_hud_power` (`sim/weapons/turret.rs::hud_power`: Σ charge and
  effective capacity of the directly wired batteries, E over every powered component of the
  item with the ammo multiplier on the turret's own, Praw, has power to shoot); the
  ammunition list in `view/turrets.rs::ammo_entries` (own first container, then each linked
  item's in link order, unfiltered; items in slot order, empty entries appended).
- §5–§7 in `abyssal-ui/src/hud/inventory/turret.rs` (`InventoryHud::draw_turret`, drawn
  before the crosshair): tint; `DeviceProgressBar` frame and clipped fill with the §6.1 fill
  rule (border scale with crossed axes, 30-px borders, full height); colours by
  charged/has power; marker; low-power flash (value 1, colour × sin 12t, local scale
  1 + 0.02 sin 15t kept after the flash per turret, §6.4 quirk); slots of §7.1 above the bar
  drawn without an inventory (§7.2: white slot, condition or contained-state bar, quality
  glow, icon with shadow); the flash outline of the top row, the `BrokenIcon` and the
  `turretloaderbroken` tooltip.
- §8: the simulation emits `WeaponEvent::LaunchRefused { item, user, kind }` (low power;
  no ammo with "a broken linked loader was met"); `view/turrets.rs::Flashes` keeps the
  flags, the shared 1 s timer (advanced every tick) and the counter (+1 per ammo refusal of
  anyone, reset on `Fired` and when a flash starts; a flash only for the controlled
  character's attempts); `PickItemFail` plays when a flash starts (§11).
- §9: readiness = reload ≤ 0, battery charged, projectile limit not reached, an
  ammunition item listed (replaces the earlier wind-up-charge rule).
- §10: nothing is hit-tested.

§1 (2026-12-21): `HudConditions::focus_target` exposes T (the game id of the controller's
focus target used by C). `view/turrets.rs` builds the HUD for T (or for a turret C selected
directly), none while C uses the periscope's connection panel (H and not L); the turret's
parts are drawn as before, then `sonarnosignal` (LargeFont, `gui.Red`, black × 0.66
background, padding int(10 g), centred at (W/2, 0.3 H)) when T's user is not C or T is not
actively used (`InventoryHud::draw_turret`, `no_signal_layout`). Before this change the HUD was
found by "user = C and actively used", so a powerless or idle turret showed nothing.

Not yet: base HUD
overlays (none on vanilla turrets), the side icons of §7.2 (ignore/deconstruct/stolen marks),
the health-window dimming of slot icons, talents (turret power cost stat).

Tests: `abyssal-ui` `hud::inventory::turret::tests` (bar and fill rows of §13.1/§13.2, the
kept-scale quirk, marker 806 and capacity 0, slot rects of §13.1–§13.3, flash outline and
scale, `no_signal_is_centred_at_three_tenths`); `abyssal` `view::turrets::tests` (readiness,
flash state machine, ammo list, `no_signal_unless_operated_by_c`);
`abyssal-sim/tests/turret_lights.rs::refused_launches_are_reported` (broken loader, low
power, HUD power without batteries).
