# Character HUD (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79. Describes the in-game HUD of the
controlled character apart from the inventory grid: the HUD layout areas, the portrait box,
the health bar and status icons, the health window (own and other characters), screen
effects driven by health, the interaction prompts and labels near the cursor, timed-action
progress bars, the top-centre message line, world indicators (orders, broken items, …),
name tags and health bars of other characters, the HUD parts of held and equipped items
(crosshairs, health scanner, attach prompts), the cursor, boss and mission progress bars,
and the order in which all of this is updated and drawn relative to the world and the
inventory HUD.

Not covered (boundaries, §17): the inventory grid, container windows and drag and drop
(`inventory-hud.md`), machine interfaces (`interaction.md` §14, future
`machine-interfaces.md`), the repair interface (`repair.md`), turret HUD parts
(`turrets.md` §13, `turret-hud.md`), the chat box, crew list, command interface, tab menu, objective list,
voting, death prompt (later specs, §17), the simulation of health (`character-health.md`,
`afflictions.md`), the GUI component model (`gui-layout.md`) and styles (`ui-style.md`).

Written in our own words; no code copied. "Derived" = follows from reading the reference
source and the install's data; nothing here has been compared with the running game yet
(the UNVERIFIED list says what to check).

Related: `gui-layout.md` (GL: rect transforms, layout groups, progress bar, mouse-on rule,
cursor, tooltips), `ui-style.md` (US: style files, fonts, UI scale, named colours),
`inventory-hud.md` (IH), `interaction.md` (INT: focus finding, picking, selection,
characters), `character-health.md` (CH), `afflictions.md` (AF), `handheld-weapons.md`
(HW), `turrets.md`, `repair.md`, `world-rendering.md` (WR: frame composition,
post-processing), `character-rendering.md` (CR §11 front overlays), `key-bindings.md`
(KB), `texts.md` (lookup, placeholders), `settings.md` (`hudscale`,
`showenemyhealthbars`), `game-loop.md` (GLP: tick order), `audio.md` (UI sounds).

Path abbreviations: `S/` = `Barotrauma/BarotraumaShared/SharedSource/`,
`C/` = `Barotrauma/BarotraumaClient/ClientSource/`,
`SH/` = `Barotrauma/BarotraumaClient/Shaders/`.

## Sources

- `C/GUI/HUDLayoutSettings.cs` (areas, padding, debug draw, `HUD.CloseHUD`)
- `C/Characters/CharacterHUD.cs`, `S/Characters/CharacterHUD.cs` (HUD update and draw,
  focus overlay and texts, character hover texts, indicators, boss/mission bars, portrait
  draw, inventory gate summary, text cache, "recreate texts" hooks)
- `C/Characters/Health/CharacterHealth.cs` (health bar, status icons, health window,
  limb figure, affliction list and tooltip, treatments, CPR button, give-in button,
  damage overlay, screen effects, alignment, open/close rules)
- `S/Characters/Health/CharacterHealth.cs` (limb health UI data, total damage, vitality
  multipliers, merged affliction list, severity sort, suitable treatments, oxygen
  thresholds), `S/Characters/Health/Afflictions/Affliction.cs` (icon threshold, strength
  text)
- `C/Characters/Character.cs` (HUD progress bars, floating messages, name tags and enemy
  health bars in `DrawFront`, name colour, `ShouldLockHud`, local update order, camera
  offset with open frames), `S/Characters/Character.cs` (Health/Grab key handling in the
  interaction update, `CanBeHealedBy`, `CanBeDraggedBy`, boss bar trigger, `InPressure`,
  update order)
- `C/Characters/CharacterInfo.cs` (portrait background, head icon, job icon, wallet bar)
- `C/Characters/HUDProgressBar.cs`, `C/Characters/InteractionLabelManager.cs`
- `C/Items/Item.cs` (`GetHUDTexts`, interaction visibility, active HUD update/draw),
  `C/Items/Components/ItemComponent.cs` (`DrawHUD` base, HUD overlay, `ShouldDrawHUD`)
- `C/Items/Components/Holdable/RangedWeapon.cs`, `.../Holdable/Sprayer.cs`,
  `.../Holdable/Holdable.cs`, `C/Items/Components/StatusHUD.cs`,
  `C/Items/Components/Machines/Controller.cs`, `C/Items/Components/RemoteController.cs`,
  `C/Items/Components/RepairTool.cs`, `C/Items/Components/Scanner.cs`,
  `S/Items/Components/Holdable/RepairTool.cs`, `.../Holdable/MeleeWeapon.cs`,
  `.../Holdable/Pickable.cs`, `S/Items/Components/Projectile.cs`,
  `S/Items/Components/Planter.cs`, `C/Map/Creatures/BallastFloraBehavior.cs` (progress
  bar callers), `S/Items/Components/Holdable/RangedWeapon.cs` (spread)
- `C/GUI/GUI.cs` (draw sequence, cursor choice and drawing, messages, indicators,
  `DrawString` with background, progress bar primitive, scale helpers),
  `C/GUI/GUIMessage.cs`, `C/GUI/GUIProgressBar.cs`, `C/GUI/RectTransform.cs`
  (`SetPosition`, screen-space offset, local scale), `C/GUI/UISprite.cs` (non-slice size)
- `C/Screens/GameScreen.cs` (HUD draw position), `S/Screens/GameScreen.cs` (HUD update
  position), `C/GameSession/GameSession.cs` (update-list order, top-left buttons),
  `C/GameSession/CrewManager.cs`, `C/GUI/ChatBox.cs`, `C/GUI/DeathPrompt.cs`,
  `C/GameSession/ObjectiveManager.cs` (boundaries only)
- `C/Sprite/SpriteSheet.cs` (frame clamping, animated index)
- `S/Settings/GameSettings.cs` (`EnemyHealthBarMode`, HUD scale change handling)
- `SH/gradientshader.fx` (limb figure tint, described in words)
- Install data: `Content/UI/style.xml` (sprites and colours listed in §19),
  `Content/Characters/Human/Human.xml` (`<health>`: limb figure sprites, silhouette,
  extra animation), `Content/Afflictions.xml` (`<DamageOverlay>`, icons, overlays,
  thresholds), item files (crosshairs, `StatusHUD`, `HUDOverlayAnimated`, `msg` keys),
  `Content/Texts/<language>/*.xml` (§18)

---

## 1. Terms, scales, conventions

- W × H: back-buffer size. **g** = GUI scale (US §3: mean of UI width/1920 and H/1080,
  times `hudscale`). **a** = aspect adjustment = 1 − (1.4 − W/H) when W/H < 1.4, else 1.
  `int(x)` truncates toward zero.
- "Screen px" are back-buffer pixels, origin top-left, y down. "World" positions use the
  world's y-up axis (`physics.md`); `toScreen(p)` is the camera's world-to-screen
  transform (WR §2.1).
- **Controlled character** C: the character the local player controls. Its *selected
  character* S (INT §12) is the character it drags or treats.
- **HUD texts** use the fonts of US §2: *Font* (default), *SmallFont*, *SubHeadingFont*,
  *LargeFont*. "Text with background" = a filled rectangle of the text's measured size
  inflated by the padding on every side, drawn under the text (nothing at all is drawn
  when the text colour's alpha is 0).
- Named colours (`gui.Red`, `gui.Green`, …) are US §5.1; XNA colours (`LightBlue`,
  `SkyBlue`, `Orange`, …) are US §5.2.
- **Locked HUD** (C only): the campaign interface is shown, or C's selected item has a
  `Controller` used by C with `hidehud` set and the same item does not have a connection
  panel used by C. Used to hide the portrait and shift the health bar (§5, §6.6).
- **Campaign interface open**: the campaign is showing its own UI (map, store, …) or
  forces the map UI.
- **HUD disabled** (`DisableHUD`, debug command) hides everything in this spec except the
  number-key hotkeys (IH §2.12). A **hide-HUD** flag that expires 0.1 s after it was last
  set also exists; no vanilla code sets it (same finding as IH §2.12), so Abyssal may
  implement it as never set.

---

## 2. HUD layout areas

### 2.1 When the areas are computed

The areas are global (one set per client). They are recomputed:
- at start-up and on every resolution change (also when the display mode changes);
- when `hudscale` changes in the settings (the campaign's end-round button is rebuilt at
  the same time; boundary);
- when the **inventory top** value changes (set by the character inventory layout,
  IH §2.11; initial value H − 30 until the first Default layout is computed).

A change of `textscale` or `inventoryscale` alone does not recompute them.

### 2.2 Formulas

p = int(11 g) (padding). All rectangles are (x, y, width, height) in screen px.

| Area | Rule |
|---|---|
| Top button area | (p, p, W − 2p, int(50 g)) |
| Bottom-right info area (portrait box) | iw = int(142 g), ih = int(98 g): (W − 2p − iw, H − 2p − ih, iw, ih) |
| Portrait area | s = int(ih × 0.95): (W − s, info bottom − s + int(p / 2), s, s) |
| Health bar area | width hw = iw + int(n × min(g, 1)), n = the non-slice width of the `CharacterHealthBar` style's frame sprite (sprite width − slice width; vanilla 107 − 61 = 46; 0 when the style or sprite is missing); height hh = int(50 g): (info right − hw + ⌊1/g⌋, info y − hh + int(10 g), hw, hh) |
| Health bar affliction area | (health bar x, health bar y − p − int(50 g), health bar width, int(50 g)) |
| Message area (top) | mw = W div 3: ((W − mw) div 2, top-button bottom + top-button height, mw, top-button height) |
| Chat box area | cw = int(475 × g × a), ch = int(max(0.25 H, 150)): (p, H − p − ch, cw, ch) |
| Objective anchor | (p, chat y − int(150 g), int(250 g), 0) |
| Crew area | y0 = top-button bottom + p: (p, y0, int(clamp(400 g, 220, 0.4 H)), objective y − p − y0) |
| Lower inventory area | (chat right + 7p, inventory top, W − 9p − chat width, H − inventory top) |
| "Health window area" | w = int(0.5 W), h = int(0.5 W × 0.65): (W div 2 − w div 2, H div 2 − h div 2, w, h) — **not used by the health window** (§7.2); only feeds the tutorial list area |
| Tutorial objective list area | x0 = that area's right + p, y0 = top-button bottom + p: (x0, y0, W − p − x0, affliction-area y − p − y0) |
| Voting area | vw = int(400 g): (W − p − vw, p + top-button height, vw, 0) (height from content) |
| Item HUD area | (0, top-button bottom, W, H − top-button bottom − lower-inventory height) |

Derived: ⌊1/g⌋ is 1 for 0.5 < g ≤ 1 and 0 for g > 1, so the health bar's left edge moves
by one pixel at g = 1. The clamp of the crew width uses the full height, not the UI width.

### 2.3 Values (derived)

Inventory top = H − 30 (before the inventory computes its own; with the Default layout
the inventory sets it, IH §2.11, which changes only the lower inventory and item HUD
areas). Health window rectangles (§7.2) are included for convenience.

| Area | 1920×1080 h1 | 1920×1080 h0.75 | 1920×1080 h1.25 | 1280×720 | 2560×1440 | 2560×1080 (ultrawide) | 1280×1024 |
|---|---|---|---|---|---|---|---|
| g / p | 1.0 / 11 | 0.75 / 8 | 1.25 / 13 | 0.667 / 7 | 1.333 / 14 | 1.0 / 11 | 0.807 / 8 |
| top buttons | 11,11,1898,50 | 8,8,1904,37 | 13,13,1894,62 | 7,7,1266,33 | 14,14,2532,66 | 11,11,2538,50 | 8,8,1264,40 |
| info area | 1756,960,142,98 | 1798,991,106,73 | 1717,932,177,122 | 1172,641,94,65 | 2343,1282,189,130 | 2396,960,142,98 | 1150,929,114,79 |
| portrait | 1827,970,93,93 | 1851,999,69,69 | 1805,945,115,115 | 1219,648,61,61 | 2437,1296,123,123 | 2467,970,93,93 | 1205,937,75,75 |
| health bar | 1711,920,188,50 | 1765,961,140,37 | 1671,882,223,62 | 1143,614,124,33 | 2297,1229,235,66 | 2351,920,188,50 | 1114,897,151,40 |
| affliction row | 1711,859,188,50 | 1765,916,140,37 | 1671,807,223,62 | 1143,574,124,33 | 2297,1149,235,66 | 2351,859,188,50 | 1114,849,151,40 |
| messages | 640,111,640,50 | 640,82,640,37 | 640,137,640,62 | 427,73,426,33 | 853,146,853,66 | 853,111,853,50 | 427,88,426,40 |
| chat box | 11,799,475,270 | 8,802,356,270 | 13,797,593,270 | 7,533,316,180 | 14,1066,633,360 | 11,799,475,270 | 8,760,325,256 |
| objective anchor | 11,649,250,0 | 8,690,187,0 | 13,610,312,0 | 7,433,166,0 | 14,866,333,0 | 11,649,250,0 | 8,639,201,0 |
| crew area | 11,72,400,566 | 8,53,300,629 | 13,88,432,509 | 7,47,266,379 | 14,94,533,758 | 11,72,400,566 | 8,56,322,575 |
| lower inventory (top H−30) | 563,1050,1346,30 | 420,1050,1492,30 | 697,1050,1210,30 | 372,690,901,30 | 745,1410,1801,30 | 563,1050,1986,30 | 389,994,883,30 |
| tutorial list | 1451,72,458,776 | 1448,53,464,855 | 1453,88,454,706 | 967,47,306,520 | 1934,94,612,1041 | 1931,72,618,776 | 968,56,304,785 |
| voting | 1509,61,400,0 | 1612,45,300,0 | 1407,75,500,0 | 1007,40,266,0 | 2013,80,533,0 | 2149,61,400,0 | 950,48,322,0 |
| item HUD (top H−30) | 0,61,1920,989 | 0,45,1920,1005 | 0,75,1920,975 | 0,40,1280,650 | 0,80,2560,1330 | 0,61,2560,989 | 0,48,1280,946 |
| health window, own (§7.2) | 1531,140,378,648 | 1534,146,378,648 | 1529,136,378,648 | 1022,94,251,432 | 2043,188,503,864 | 2171,140,378,648 | 914,138,358,614 |
| health window, other | 563,140,378,648 | 420,146,378,648 | 697,136,378,648 | 372,94,251,432 | 745,188,503,864 | 563,140,378,648 | 389,138,358,614 |

### 2.4 Turning an area into a GUI transform

Several components are built from an area by a helper that sets the relative size to
(area width / W, area height / H) and the relative offset to (x / W, y / H) under the
canvas. Because canvas children take relative sizes from the **UI width** but offsets from
the full-screen canvas rectangle (GL §2.1), on ultrawide screens such a component keeps its
position but its width shrinks by UI width / W (2560×1080: the affliction row becomes
int(188 × 1920 / 2560) = 141 px wide, anchored at x 2351; the chat box 356 px). Derived;
reproduce (UNVERIFIED U1). Elsewhere UI width = W and the helper is exact up to the
truncation of relative sizes (GL §2.2).

### 2.5 Users of the areas

| Area | Used by |
|---|---|
| top buttons | crew list / command / info tab toggle buttons and the respawn info frame (§17) |
| info area, portrait | portrait box (§5) |
| health bar, affliction row | §6 |
| messages | top-centre message line (§10.5) |
| chat box | chat box, single-player report buttons (§17); health window y (§7.2); item interface overlap avoidance (IH §4.3) |
| objective anchor | only the crew area height (§2.2); nothing is placed there |
| tutorial list | the top-right objective list (`objectives-hud.md`); PvP score display |
| crew area | crew list (§17) |
| lower inventory | inventory (IH); health window x for another character (§7.2) |
| voting | vote interface (§17) |
| item HUD | clamp area for item interface frames (IH §4.3) |

### 2.6 Debug draw

A debug toggle outlines every area (except voting, objective anchor and portrait) with
its name in SmallFont at +3 px: top buttons white × 0.5, tutorial list `gui.Blue` × 0.5,
messages `gui.Orange` × 0.5, crew `Blue` × 0.5, chat `Cyan` × 0.5, health bar and
affliction row and health window area `Red` × 0.5, lower inventory `Yellow` × 0.5, info
area `Green` × 0.5, item HUD `Magenta` × 0.3. Drawn after the plugin/pinned-event layer
in the GUI draw (§4.3 step 6c). Optional for Abyssal (debug only).

---

## 3. Visibility gates

| Gate | Effect |
|---|---|
| HUD disabled | nothing of this spec is updated or drawn; number-key hotkeys still work (IH §2.12) |
| C is incapacitated or stunned (stun > 0) | no focus overlay, hover texts, labels, progress bars, interaction icons (§10, §11.5); no equipped-item interface frames in the update list; no health window for S; no inventory update (IH) |
| C stunned more than 0.1 s, or dead | no portrait box, no own inventory (IH §2.12) |
| campaign interface open | no focus overlay etc. (as above); no equipped-item `drawhudwhenequipped` pass, no portrait, no inventory; the health HUD's own bar and icons are not added; the health HUD draw (§6, §8 overlays) is skipped |
| C aims (`Aim` held) while holding a `Sprayer` | focus overlay, hover texts, labels, progress bars and interaction icons are not drawn |
| locked HUD | portrait not drawn, health bar and icons pushed down (§6.6), inventory locked (IH) |
| C has a health window open, or a selected character, or the sub editor is in wiring mode | no portrait box |
| C dead | the HUD update (§4.1 step 3) stops: focus timers, broken-item list, boss bars and the portrait click freeze (derived from the character update returning early for dead characters) |

---

## 4. Update and draw order

### 4.1 Per tick (client; positions in GLP §2)

1. **Item interface update** (GLP §2 step 8): the selected item's active interfaces (if C
   can still interact with it) and every equipped item's active interfaces update
   (INT §14.2); this runs each component's HUD update hook, e.g. the crosshair position
   (§13.3) and the sprayer's target (§13.4).
2. **Characters** (GLP §2 step 9), for C, in its character update:
   a. own client part: displayed vitality and damage-overlay timers (§6.2, §8.3),
      **health HUD update of C's own health** (§6, §7), name-tag visibility timers of all
      characters (§12), floating-message timers (§10.7);
   b. (returns here when C is dead, §3)
   c. local control: input sampling, camera offset, **interaction update** (INT §5,
      includes the Health/Grab keys, §7.1), closing interface frames;
   d. **HUD update** (`CharacterHUD.Update`): boss/mission bars (§15), label manager
      (§10.3), portrait click (§5), inventory update (IH), **S's health HUD update** (§7)
      and S's inventory, dragging; focus-overlay timer (§10.1); broken-item scan (§11.4);
      health-window-closed timer;
   e. HUD progress bar fade-out and removal (§10.4);
   f. health simulation (CH §7).
3. GUI update (GLP §1.3 step 5.6): the GUI update list (§4.2) is updated (GL §5), which
   lays out and animates the health bar, icons, health window, boss bars, chat, etc.

### 4.2 GUI update list order (game screen)

Each frame the game screen adds, in this order (later = drawn on top, gets the mouse
first):
1. the selected item's (and the selected secondary item's) active interface frames, if C
   can interact with them; then each equipped item's (INT §14, IH §4) — for the
   controlled character this adds frames only for an equipped item that is also selected
   or is the target of a remote controller C holds or selected; the `drawhudwhenequipped`
   frames come in step 3 (§13.8);
2. the game session: game mode UI (crew manager: command frame with order key 1, then the
   crew area/chat frame; campaign UI), tab menu, objective lists, the top-left button group,
   network lobby pop-ups, the death prompt (§17);
3. C's HUD: frames of `drawhudwhenequipped` components of items in non-`Any` slots (only
   when C is not incapacitated, not stunned and the campaign interface is closed); S's
   health window (§7) under the same condition when C can interact; then the **HUD frame**
   (full-canvas, not focusable; parent of the boss-bar containers, §15);
4. C's health HUD: the health window when C's own window is open (and its affliction
   tooltip), else — unless the campaign interface is open — the health bar holder and the
   affliction row (and the hidden-icon row when shown); the "give in" button when visible;
   the CPR button when visible.

Network-client and debug-console components, message boxes, menus and pop-ups follow
(GL §5). Duplicates keep their first position.

### 4.3 Draw order (WR §3.2 step 19)

One sprite batch (deferred, GUI sampler state). In order:

1. **C's HUD** (`CharacterHUD.Draw`, only if there is a controlled character), §4.4.
2. **C's health HUD draw** (unless the campaign interface is open): screen overlays of C's
   afflictions, thermal overlays from afflictions, the damage overlay (§8.3); health bar
   and icon offsets (§6.6). These are drawn **after** the inventory of step 1 (derived;
   UNVERIFIED U2).
3. Game-mode draw hook (mode-specific drawing and plugin hooks; nothing for this spec).
4. Position indicators of submarines — only when there is no controlled character.
5. Floating messages of every character (§10.7).
6. **GUI draw** (GL §5 step 6): every component of the update list in order — interface
   frames, game-session UI (crew list, chat, top buttons), equipped-item frames, the HUD
   frame (boss bars), the health bar / icons or health window, give-in and CPR buttons —
   then text-input previews, the screen overlay colour; then:
   a. pinned event (boundary); b. HUD area debug draw (§2.6);
   c. the network client's own overlay (boundary);
   d. the **inventory front layer** (IH §7 step 3) when C has an inventory, stun < 0.1 and
      is alive;
   e. **top-centre messages** and world-space messages (§10.5, §10.6);
   f. the mouse-on component's tooltip (GL §7);
   g. the saving indicator (boundary), then the **cursor** (§14).

### 4.4 Inside C's HUD draw (step 1)

1. Set C's health window alignment to Right (§7.2).
2. **Order indicators** (§11.1), **mission target icons** (§11.2), **objective indicators**
   (§11.3), **broken-item icons** (§11.4), **deconstruct markers** (§11.5).
3. If C is not incapacitated, not stunned, the campaign interface is closed, and C is not
   aiming with a sprayer (§3):
   a. unless label mode is on: character hover texts (§10.2) when C focuses a character;
      the focused-item overlay and texts (§10.1);
   b. label mode (`ShowInteractionLabels` held, no view target): interaction labels
      (§10.3);
   c. HUD progress bars (§10.4);
   d. campaign interaction icons of characters, tutorial icons, item icon styles (§11.6).
4. Unless hide-HUD: **item HUDs** of the selected item (if C can interact with it, or in
   the sub editor) and of every equipped item (§13.1, pass A).
5. Stop here if the campaign interface is open.
6. Unless hide-HUD: the `drawhudwhenequipped` pass over C's non-`Any` slots (§13.1,
   pass B).
7. If C's stun ≤ 0.1 and C is alive: the **portrait box** (§5) when no health window is
   open, no character is selected and not in wiring mode; then the **own inventory**
   (IH §6) if it should be drawn, with its layout chosen as in IH §2.3.
8. If C is not incapacitated and stun ≤ 0: S's inventory in the Left layout (IH §2.6) when
   accessible; if S's health window is open its alignment becomes Left (§7.2).
9. The portrait tooltip (§5) when the mouse is on the portrait.

---

## 5. Portrait box

Drawn per §4.4 step 7, only when C has character info and the HUD is not locked:
1. background: style `InfoAreaPortraitBG` default sprite, top-left at the info area,
   scaled to the info area per axis (vanilla 142 × 97 source → 142 × 98 at g = 1);
2. job icon: the job prefab's icon tinted with the job's UI colour, centred in
   (info x + int(0.05 × info w), info y + int(0.1 × info h), int(info w / 2),
   int(0.7 × info h)), scaled to fit (min of the two ratios). With disguise evaluation on
   (only when C is disguised as another character) a hidden-identity disguise draws no
   icon and a disguise as another uses the disguise's icon and colour (traitor hook);
3. head icon: C's head sprite with hair/beard/attachments (CR head attachments), drawn
   flipped horizontally at (portrait centre x − 12 g, portrait centre y), scaled to fit
   the portrait area (min of the ratios), skin colour tint, through the head tint-mask
   effect (CR §13);
4. wallet bar (multiplayer campaign only): bar = (info x + int(0.2 × info w) / 2.5,
   info bottom − int(18 g) − int(6 g), info w − int(0.2 × info w), int(18 g)), style
   `WalletPortraitBG` (nine-slice) stretched to it; icon `CrewWalletIconSmall` int(28 g)
   square at (bar right − int(28 g) div 2, bar top − int(28 g) div 4); text = the
   balance as currency (`texts.md` currency format), or `crewwallet.balance.toomuchtoshow`
   when ≥ 1 000 000, Font scaled to fit the bar minus 0.01 (≥ 0.1), right-aligned at
   bar right − half icon − int(4 g) − text width, vertically centred, `gui.TextColorNormal`.

Mouse on the portrait = no health window open, no selected character, and the mouse
inside the **info area** (not the portrait area). Then (unless the HUD is locked): a
`UIGlow` nine-slice over the info area in `gui.Green` × 0.5 is drawn after the portrait,
the cursor becomes `Hand` (§14), and at the end of the HUD draw a tooltip shows
"name" or "name (job name)" anchored at the portrait area's bottom-left with the
tooltip's bottom-right pivot (GL §7).

**Click**: during the HUD update, if C has info, the HUD is not locked, no character is
selected, not in the sub editor, the mouse is on the portrait and on no GUI component,
no health window is open and the last one closed at least 0.2 s ago, the primary button
was clicked and nothing is dragged → open C's health window (§7.1). Dropping an item on
the portrait applies it to C (IH §8.5).

---

## 6. Health bar and status icons (own character)

### 6.1 Components

Created once per character (rebuilt positions on resolution or scale change, §6.6):
- **holder**: an unstyled frame whose absolute offset and size equal the health bar area
  (hover cursor `Hand`); children anchored bottom-right, full size:
  - **shadow bar**: progress bar, style `CharacterHealthBar`, no frame, initially hidden;
  - **health bar**: progress bar, style `CharacterHealthBar` (frame `CharacterHealthBarBG`
    and fill `CharacterHealthBarSlider`, both nine-slice), tooltip `hudbutton.healthinterface`
    with `[key]` = the `Health` binding's display text (KB §6), hover cursor `Hand`.
  Both are horizontal (wider than tall). Progress bar drawing: GL §10.11.
- **affliction row**: a horizontal layout group from the affliction area (§2.4), child
  anchor CenterRight, spacing int(5 g); its first child is the **"+N" button** (style
  `GUIButtonCircular`, square of the row height, not focusable, hidden unless needed).
- **hidden-icon row**: same area and settings, shown on hover (§6.5).

### 6.2 Displayed vitality, size and colour

- Displayed vitality V' = vitality every tick in single player; in multiplayer it follows
  the vitality only after a delay timer (set to 0.5 s on each attack, §6.4) has run out.
- Bar size = V'/M when V' > 0 (0 when M ≤ 0); otherwise 1 − V'/minVitality (0 when
  minVitality is 0) — so a negative vitality shows the bar filling again from the left as
  vitality drops toward the death threshold (CH §4.2).
- Colour = three-stop gradient of V'/M through `HealthBarColorLow` (0), `Medium` (0.5),
  `High` (1); hover colour = that colour × 2. Dead: colour black, size 1. The same size
  and colour go to the health window's bar (§7.3).
- State: the bar is in the `Hover` state when C allows input, uses a health window
  (CH §2.1 `usehealthwindow`, not disabled), the bar is enabled and focusable (not locked
  HUD), the mouse is on the bar or on any status icon, and no inventory slot is selected;
  then a primary click toggles C's own health window. Otherwise `None`.

### 6.3 Shadow bar

`shadow` follows the bar size: while a delay timer (1 s after an attack, §6.4) runs it
stays; afterwards it moves toward the current bar size by 1.0 per second (both
directions). While the own window is closed and vitality > 0 the shadow bar is visible
with that size and colour lerp(`gui.Red`, black, 0.5); with vitality ≤ 0 it is hidden.
In the open health window the window's shadow bar uses `gui.Red` instead.

### 6.4 Reaction to attacks

When C (or any character; only C's is visible) is attacked by an attack result with
|damage| ≥ 0.01 and the attacker is not the character itself (attacks only; affliction
ticks and status effects do not count):
- if the damage overlay is allowed (not suppressed by a husk transformation): damage
  overlay timer = clamp(damage / M, current timer, 1); damage intensity += lerp(0, 1,
  inverseLerp(0, 0.1, damage / M)), clamped to [0, 1] (§8.3);
- shadow delay = 1 s if it was not running;
- pulsation: if the pulse timer was not running, phase = 0; pulse timer = 1 s;
- displayed-vitality delay = 0.5 s.

Pulsation (each health HUD update while alive): amount = (sin(phase) + 1) / 2; the bar's
and the shadow's local scale = (1, 1 + amount × timer × 0.5); phase += 5 dt; timer −= dt.
When the timer is over the bar's scale returns to 1 (the shadow keeps its last scale —
derived; it is the same size and drawn under the bar). With the bottom-right anchor the
bar grows upward (derived; UNVERIFIED U3).

### 6.5 Status icons (affliction row)

Rebuilt in the own health HUD update while C has no selected character and no health
window is open (otherwise both rows are hidden):

1. **Displayed afflictions** (refreshed every 0.5 s): all afflictions of C merged by
   prefab (strengths and damage-per-second summed, CH §6.3), keeping those with an icon
   whose merged strength passes the *show icon* threshold (AF §2.1: `showiconthreshold`
   for the afflicted player). Sorted ascending by sign(dps difference), then by
   strength / max × (1 for buffs, 10 otherwise) — i.e. the most damaging ends up last.
2. **Status list** = [pressure, if C is "in pressure" (no hull, or the hull's lethal
   pressure > 0)] + [low oxygen, if C is in a hull, the oxygen available there is < 50 and
   the `oxygenlow` strength is still below its show threshold] + the displayed afflictions.
3. Icons whose prefab is no longer in the list are removed (from either row).
4. For each entry, per prefab: visible time += dt; colour = icon colour (§6.7). A new icon
   is a button (square of the row height, unstyled, not selectable) holding the prefab
   icon scaled to fit, anchored bottom-centre; tooltip `‖color:c‖name‖color:end‖` (rich
   text; c = the icon colour as hex).
   - `hideiconafterdelay` and visible time > 5 s → the icon moves into the hidden row;
   - else the tooltip is refreshed: name, plus a newline and the description for the
     current strength (AF §2.5, target "self") when `showdescriptionintooltip`; for the
     pressure entry `PressureHUDWarning`, for the low-oxygen entry `OxygenHUDWarning`
     (only these two raw entries; merged ones use their name);
   - image colour = icon colour, hover colour = lerp(colour, white, 0.5);
   - dps > 1 and the icon is not flashing → circular flash for 1.5 s with the rectangle
     inflated by 15 g, and the image pulsates between scale 1 and 1.2 over 1 s (GL §2.7).
5. Every 1 s the row's children are re-sorted by their index in the status list (the "+N"
   button first) and the row is re-laid out. A CenterRight child anchor stacks children
   from the right edge leftward (GL §3), so the "+N" button (when visible) is rightmost,
   the **first** status entry (pressure, low oxygen) is next to it, and the most damaging
   displayed affliction (sorted last) is the leftmost icon. Icons created since the last
   sort sit at the left end until the next sort.
6. Hidden row: shown while the mouse is on the "+N" button, or (once shown) on the union of
   the button and the hidden icons; its screen-space offset is −(row height) − int(10 g)
   vertically (it sits above the visible row). "+N" button: visible when the hidden row has
   children, text `+n`; it takes part in the layout only while visible.
   Its text has the colour of the `GUITextBlock` inside the style (light; the button's own is unset, i.e. black).
   The union is one rectangle, so the gap between the rows keeps the hidden row open.

### 6.6 Locked HUD and relayout

- While the HUD is locked (e.g. operating a turret periscope with `hidehud`), the portrait
  is not drawn, and the holder, the affliction row and the hidden row get an extra
  vertical screen-space offset of + portrait height (pushed down into the gap).
- In the health HUD draw: if the resolution, `inventoryscale` (by > 0.01) or g (by > 0.01)
  changed since the last layout, the holder is moved/resized to the new health bar area,
  status icons are removed (to be recreated at the new size), the "+N" button is resized,
  the health window is repositioned (§7.2) and the inventory slot positions refreshed.

### 6.7 Icon colour

t = sqrt(strength / max strength). If the prefab has `iconcolors`: gradient through those
colours at t (evenly spaced stops). Else buffs use `BuffColorLow/Medium/High`, others
`DebuffColorLow/Medium/High` (three-stop gradient). Used by status icons, the limb icons
and the affliction list (§7).

### 6.8 Worked example (1920×1080, g = 1)

Holder (1711, 920, 188, 50). Full health, single player: bar fill `HealthBarColorHigh`
(78, 114, 88) across the inner area of the nine-slice frame; shadow hidden under it.
Bleeding 20 (max 100, no `showiconthreshold` in vanilla → 0.05, no `iconcolors`, not a
buff): t = sqrt(0.2) = 0.447 →
gradient between DebuffLow (243,162,50) and DebuffMedium (155,55,55) at 0.894 of that
segment ≈ (164, 66, 55). One icon 50 × 50 at (1849, 859) (right edge 1899).

---

## 7. Health window

### 7.1 Opening and closing

Exactly one health window can be open on the client (`open window` = a character's
health). Setting it:
- to a character whose health does not use a window, or whose window is disabled: ignored;
- the previous window's highlighted limb is cleared; the prosthesis tick box of the new
  one is cleared; a "toggled this frame" flag is set;
- with a controlled character: closing a window that belonged to C's selected character
  deselects that character; C's inventory highlights are cleared; C's **next interaction
  update is skipped** (INT §5; when the window changes in the own health HUD update, §4.1
  step 2a, that is the same tick's interaction update); on open, the name text is set
  (§7.3) and C's selected item is cleared (closing any machine interface); hint hook.

Ways to open/close (C only):
- **Health key** on a focused character: handled by the interaction update (INT §12):
  if C has a selected character, `Grab` or `Health` deselects it first (that also closes
  its window); else if the focused character can be healed by C (INT §12 "Treat"): if it
  is already selected → deselect and close; else select it, start the healing cooldown
  (CH §15.5) and open its window.
- **Health key** otherwise, in the health HUD update of each updated health (own, and S's)
  when no text box has keyboard focus, C allows input and the window was not toggled
  this tick: if any window is open → close it; else if this is C's own health and C's
  focused character has no usable health window → open the own window. (Quirk: a focused
  character that has a window but cannot be healed by C — too far, climbing — blocks the
  key entirely; UNVERIFIED U4.)
- Per tick the key is seen first by the own health HUD update (§4.1 step 2a), then by the
  interaction update (2c, skipped when 2a changed the window), then by S's health HUD
  update (2d). The "toggled this frame" flag set by the window setter is cleared at the end
  of each health HUD key check, so a window opened in 2c is not closed again in 2d.
  Results: no window, F healable → F's window; no window, nothing healable focused → own
  window (this also clears a selected item); any window open → closed (closing S's window
  also deselects S).
- Click on the health bar or a status icon (§6.2) toggles the own window; click on the
  portrait opens it (§5); the inventory quick action "open prosthetic interface" opens the
  window of S (or C) with the prosthesis panel on (IH).
- **Closing by click**: in the update of the open window: Escape always closes; else, if
  the mouse is on no GUI component and not on the inventory, a primary **press** or a
  secondary **click** outside the window rectangle closes it. In multiplayer a `Health`
  input is emulated so the server also deselects.
- Automatic closing: the open window is not C's own and not S's → closed; C does not allow
  input → closed (own window); a change of controlled character closes it; an item
  interaction that succeeds closes it (INT §5); deselecting an item or secondary item with
  the `Deselect` key closes it.
- While any window is open, focusing characters is disabled (INT §4.4) and C's inventory
  uses the Right layout (IH §2.5).

### 7.2 Frame and position

- Window frame: style `GUIFrameListBox`, relative size (0.35, 0.6) of the canvas with the
  `Smallest` scale basis (both relative to min(UI width, H)) → 378 × 648 at 1080p.
- **Alignment Right** (C's own window; C's HUD sets Right every frame): anchor and pivot
  bottom-right, absolute offset (p, H − chat y + p) (mirrored: p from the right edge,
  H − chat y + p from the bottom). 1080p: (1531, 140, 378, 648).
- **Alignment Left** (S's window while open; set by C's HUD draw each frame): anchor and
  pivot bottom-left, offset (lower inventory x, H − chat y + p). 1080p: (563, 140, 378,
  648). Changing the alignment immediately repositions the window (and resets its
  screen-space offset).
- The window's bottom thus sits p above the chat box top; other resolutions: §2.3.
- Correction for IH §12: the health window does **not** use the centred "health window
  area"; see the ledger notes.

### 7.3 Contents (vertical layout, stretched)

Inside the window: a vertical layout group of relative size (0.9, 0.95), centred,
stretch on (GL §3). Children in order (relative heights before stretching; the sum 1.57 is
stretched to fit):

1. **Name row** (0.2, min height 20): horizontal, stretched:
   - head icon area (0.2 wide): the character's head icon drawn centred, fitted (§5 step 3
     but not flipped);
   - name text (0.6), SubHeadingFont, centre-left, auto-scaled horizontally: the real
     name if the character has no info, is C itself, or C has an item `healthscanner`
     equipped; otherwise the display name (disguise aware; a disguise check runs);
   - job icon area (0.2): job icon fitted to the area; disguise evaluation when the
     character is not C (§5 step 2).
2. **Health bar row** (0.07): an icon (style `GUIHealthBarIcon`, 0.095 wide, left) and two
   horizontal progress bars (style `GUIHealthBar`, 0.91 wide, anchored centre-right): the
   window shadow bar then the window bar (§6.2, §6.3).
3. Spacer (0.05).
4. **Character area** (0.95): horizontal, stretched:
   - left column (0.2): holds the **CPR button** (§7.10), a square of the column's smaller
     side anchored bottom-left. Its min width is raised to the slot width whenever the
     prosthesis panel draws (below);
   - **limb figure** (0.5): custom component, §7.4/§7.5; it contains the **"Deceased"**
     label (§7.11);
   - **prosthesis panel** (full size, ignored by the layout, hidden unless the tick box is
     on; not focusable): draws C-character inventory slots of the health-interface types
     (IH §2.8) with the normal slot drawing (IH §5.1); for the `HealthInterface` slot it
     overlays the `<MedUIExtra>` sheet animation (16 frames at 10 frames/s, grey, fitted
     to the slot; frame advances only while not paused); limb slot icons at 0.6 fit and
     white × 0.5; prosthetic slots whose limb is still intact are covered by black × 0.65.
     Showing the panel clears the displayed afflictions and the limb highlight/selection;
   - **affliction list** (0.25): an unstyled list box (§7.6); its min width is raised to
     the slot width like the left column.
5. **"Suitable treatments"** heading (0.1): `SuitableTreatments`, SubHeadingFont,
   bottom-centre.
6. **Treatment row** (0.15): horizontal list (spacing int(4 g), no scroll bar shown
   unless treatments exist, auto-hidden) — §7.8.
7. **Prosthesis tick box** (0.05): `augmentsandprostheses`, SmallFont; visible only when C
   may access this character's inventory (INV §6.13); hidden → unticked. Toggling it shows
   or hides the panel (above); opening it from code can flash it `gui.Green` after 0.5 s.

Derived approximate heights at 1080p (inner 340 × 615): name ≈ 78, bar ≈ 27, spacer ≈ 19,
character area ≈ 368, heading ≈ 38, treatments ≈ 58; the tick box is as high as its style says,
30 at 1080p and 25 at 720p (the others from
GL §3; UNVERIFIED in the screenshot test only for rounding).

### 7.4 Limb figure drawing

Inputs: the component rectangle R; per limb health with an indicator sprite
(`<Limb><Sprite highlightarea=…>`; CH §2.2) in limb health order.

1. **Base figures**, drawn in a separate immediate batch (non-premultiplied, scissor on)
   through a vertical **gradient tint**: for each limb health with an indicator sprite:
   - damage D = Σ vitality decrease of the afflictions on this limb health (AF §3.4);
   - negative = Σ strength × vitality multiplier (CH §6.2) of its non-buff afflictions that
     pass the icon threshold for the viewer (§6.5 step 1 uses "self"; here: the afflicted
     character's threshold if it is C, else `showicontoothersthreshold`); positive = Σ
     0.2 × strength of its buffs passing the threshold. A value in (0, 5) becomes 10;
   - positive colour = lerp(Orange, Lime, min(positive / 25, 1)); negative colour =
     lerp(Orange, Red, min(negative / 25, 1));
   - c1 = c2 = Orange when both are 0; else if negative ≥ positive: c1 =
     lerp(positive colour, negative colour, (negative − positive) / negative), c2 =
     negative colour; else c1 = positive colour, c2 = lerp(negative colour, positive
     colour, (positive − negative) / positive);
   - a limb of this limb health severed or replaced by a prosthesis → both lerped 0.9 toward
     black; else the character dead → 0.75 toward black;
   - the tint: for each texel, a = saturate((v − m) / f + 0.5) where v is the texel's
     vertical texture coordinate (0 top, 1 bottom of the **whole texture**), m = (centre y
     of the highlight area in texture px) / texture height, f = 0.6 × highlight height /
     texture height; output = texture × (c1 × a + c2 × (1 − a)) (the vertex colour is
     ignored). So the top part of the limb takes c2 and the bottom c1, blended over 60 %
     of the highlight height;
   - drawn at R's centre around the sprite origin with scale s = min(R.w / sprite w,
     R.h / sprite h) (vanilla human: 126 × 374 sprites, all limbs share one frame, so they
     overlap into one body).
   (D is used only for the auto-selection, §7.5; it does not change colours.)
2. **Silhouette overlay** (`<MedUISilhouette>` sheet, human: 1008 × 748 in 8 × 2 frames of
   126 × 374), multiplicative blend, grey, centred, scaled to fit R. Animation state +=
   8 × dt while not paused; 17 frames ping-pong: state ∈ [0, 17) → frame ⌊state⌋, state ∈
   [17, 34) → 17 − ⌊state − 16⌋; reset to 0 at 34. Frame indices past the sheet's 16
   frames are clamped to the last frame (sprite sheets clamp, `C/Sprite/SpriteSheet.cs`),
   so frame 16 shows frame 15 (derived).
3. **Highlights** (same multiplicative batch): for each limb health with a highlight
   sprite, drawn once if it is the hovered limb and once more if it is the selected limb
   (so a hovered selected limb is drawn twice), centred, scale min(R.w / w, R.h / h).
4. **Limb icons** (normal batch): for each limb health with displayed afflictions (those
   passing the viewer's threshold on this limb health; non-limb-specific afflictions are
   shown on the limb health of their `indicatorlimb`): the most severe one (severity order
   CH §6.3, buffs included) is drawn with its icon at the highlight-area centre,
   iconScale = 0.25 × s, top-left at centre − icon size × iconScale / 2, colour = icon
   colour (§6.7) × alpha, alpha = lerp(0.3, 1, (strength − threshold) / min(max −
   threshold, 10)) (unclamped lerp); then, if more than one affliction is shown there, the
   text "+n" (n = count − 1) in SubHeadingFont at centre + (10, 20) × iconScale + offsets:
   shadow black × 0.75 at (+1.1 × text width, −0.45 × text height), text white at
   (+1.0 × width, −0.5 × height).
5. **Selection line**: when a limb is selected and the affliction list has entries, a line
   of width 4, `LightGray` × 0.5, from the list's top-left corner to the selected limb's
   highlight-area centre.

Highlight area of a limb health in screen px: (int(R.cx − (sprite w / 2 − area x) × s),
int(R.cy − (sprite h / 2 − area y) × s), int(area w × s), int(area h × s)) with the
`highlightarea` attribute in sprite-local px (default: the whole sprite).

### 7.5 Hover, selection and auto-selection

- Each update of the limb figure (only while the prosthesis panel is hidden): hovered
  limb = the **last** limb health (in order) whose highlight area contains the mouse
  (counted among limb healths with an indicator sprite); a primary click while hovering
  selects it. While items are dragged, a hovered limb becomes selected.
- **Auto-selection** while the window is open and neither a hovered nor a selected limb
  exists and the panel is hidden:
  1. the most severe affliction (buffs excluded) that has an `indicatorlimb`: if its dps > 0
     or strength > 0, select its limb health (the one it is on, or its indicator limb's),
     unless every limb of that limb health is severed;
  2. otherwise the non-severed limb health with the highest total damage D > 0;
  3. otherwise the main limb's limb health if not severed.
- Displayed limb = the selected limb, else the hovered one. When it changes, or every
  0.5 s (displayed-afflictions refresh), the affliction list is rebuilt if needed (§7.6).
- Limb names (`HealthLimbName.*`) are loaded but not shown anywhere in this window
  (derived).

### 7.6 Affliction list

Rebuilt when the displayed limb changed, or when the set of afflictions to show on it
changed (a new one passes the threshold on that limb, or a shown one disappeared/dropped
below its threshold); otherwise the treatment row alone is rebuilt when any shown
affliction's strength moved by more than 1 since the list was built. No displayed limb →
list emptied.

Per shown affliction, in the afflictions' map order: a button (style `ListBoxElement`,
relative height 0.25 of the list content) holding a frame (style `GUIFrameListBox`) and a
vertical stretched group (0.9 × 0.85, centred, child anchor top-centre) of:
- a **prediction bar** (0.18 high, style `GUIAfflictionBar`, colour `gui.Green`) holding
  a **strength bar** (full size, no frame, same style);
- spacer 0.15; the affliction **icon** (0.8 × 0.8 of the group, fitted, icon colour §6.7;
  hover lerp 0.6 to white, selected lerp 0.5, pressed = colour);
- the **name** (relative width 1.1, height from text), SmallFont, bottom-centre, truncated
  with an ellipsis to the width (re-truncated on resize).
Clicking a button toggles its selection (only one selected). After building, the most
severe affliction (buffs included) is "clicked" (selected), and the list is sorted
descending by dps, then by strength (at treatment-row rebuild time, §7.8).

Every update while open (for the shown afflictions):
- effect colour = `gui.Red` if its vitality decrease (with multipliers) > 0, `gui.Green` if
  < 0, else white;
- strength bar size = strength / max (multiplayer: smoothed toward it with a critically
  damped spring of smooth time 0.25 s, snapping when within 0.0005; starts at the target
  for a new entry); colour = effect colour; prediction bar size 0;
- **prediction**: the potential treatment = the first dragged item, else (mouse on a
  treatment button) the matching item from C's inventory, else the selected inventory
  slot's item. Predicted strength = strength − Σ over its components' `OnUse` effects of
  each matching `<ReduceAffliction>` amount × (effect duration if > 0, else 1) + Σ each
  matching `<Affliction>` strength × the same factor (matching = identifier or type).
  If it differs from the strength: pulse t = max(0.5, (sin(5 × total time) + 1) / 2);
  lower → prediction bar shows the current size in `gui.Blue` × t and the strength bar the
  predicted size; higher → prediction bar shows the predicted size in `Red` × t (XNA red).
- `showbarinhealthmenu` = false → strength bar size 1;
- treatment feedback: an affliction marked as a failed treatment within the last second
  flashes `gui.Red`, a successful one `gui.Green` (when not already flashing).

### 7.7 Affliction tooltip

While the mouse is on a list button (its data is an affliction): a non-focusable list box
(relative (0.4, 0.2), `Smallest` basis → 432 × 216 at 1080p, scroll bar hidden) is built
once per affliction and added to the update list after the window:
- label row (height int(1.5 × LargeFont size)): name in LargeFont (auto-scaled, width =
  row width − 0.99 × strength text width) and the **strength text** (AF §5.3: `Light`,
  `Medium`, `High` by ⌊s / max × 3⌋ clamped) in SubHeadingFont, right-aligned, colour
  lerp(`gui.Orange`, `gui.Red`, s / max); below it, right-aligned, "`Vitality` −n" with
  n = int(vitality decrease with multipliers), hidden when n = 0, colour `gui.Green` if
  n ≤ 0 else lerp(Orange, Red, s / max);
- description (AF §2.5) for the current strength, target "self" when the window is C's,
  else "other character", rich text, wrapped; SmallFont if it does not fit; height = text
  height + 10;
- total height = Σ children heights + 10.
Position: alignment Right → its top-right corner at the hovered button's top-left;
Left → its top-left at the button's top-right. Strength, vitality and description are
refreshed every update.

### 7.8 Suitable treatments row

Rebuilt with the list (§7.6), keeping the hovered treatment highlighted:
1. Suitability per item identifier from CH §15.3 for this character, user C, hidden
   afflictions ignored, limb = the selected limb health's first limb (none when no limb is
   selected), suggestion threshold checked, treatment threshold not checked.
2. × 10 for items C carries (anywhere in its inventory, recursively).
3. No positive value → a centred `none` text, scroll bar hidden.
4. Otherwise sorted descending; up to 5 entries with value ≥ 0 (the count includes entries
   whose identifier is not an item prefab, which are then skipped): a frame of 1/6 of the
   row width with a square button (style `SubtreeHeader`, disabled colour white × 0.1, no
   select sound) containing a glow image (style `TalentBackgroundGlow`, `gui.Green`, hover
   white, pressed DarkGray, selected/disabled transparent) and the item icon (inventory
   icon, else sprite; 0.8 fitted; colour × 0.9, hover/selected full, disabled × 0.8).
5. A leading spacer of (row width − Σ (entry width + spacing)) / 2 centres the entries.

Each update: a button is enabled when C has a matching medical item (searched first
directly in C's inventory, then inside containers in descending capacity order) and the
treated character has at least the item's `useinhealthinterfaceminhandsrequired`
functional hands (sic: the treated character's hands, derived). Hovering an enabled button
flashes the inventory slot of the item's root container green (0.5 s, alpha 0.5). Tooltip:
"name" (white) newline description; when enabled, prefixed by
`‖color:gui.green‖[primary mouse label] quickuseaction.usetreatment‖color:end‖` and a newline.
Click → apply the item as treatment to the selected limb (§7.9) and play the `Select` UI
sound.

### 7.9 Applying treatments

An item dropped on the window (or applied by double click/number key, IH §8.6):
- dropped outside the window rectangle → not handled here;
- an item not from C's inventory → the AI is told it was taken (hook);
- the character is dead, or the item is not usable in the health interface → consumed
  (nothing happens, the drop counts as handled);
- a hovered limb becomes the selected limb;
- C has fewer functional hands than the item requires → message (§10.5)
  `Warning.RequiresUserIntactHand` (1 hand) or `Warning.RequiresUserIntactHands` with
  `[count]`, `gui.Red`;
- item requires an amputable limb (`requireamputablelimb`): target = a limb of the
  selected limb health that is amputable, not severed and not a prosthesis; none →
  `Warning.NothingToAmputate` if that limb health has an amputable limb, else
  `Warning.RequiresLimbSelection`;
- otherwise target = the first limb of the selected limb health, else the main limb;
  the item's treatment routine runs with user C (network/simulation hook, INV §12.3).

### 7.10 CPR button

Style `CPRButton` (state sprites from the style), tooltip `tutorial.roles.medic.objective.cpr`.
Visible when the window is S's, S is alive and knocked down (CH §6.4). Selected when C's
animation is CPR. Click (only if S is unconscious or stunned): toggles C's CPR animation
(CH §11.3, `animation.md`), resets S's pull joints, and in multiplayer sends a treatment
event.

### 7.11 "Deceased" label

`Deceased` in LargeFont, centred in the limb figure (0.9 × 0.1 of it), style `GUIToolTip`,
not focusable; wraps when the text contains a space, else auto-scales horizontally.
Visible when the character is dead.

---

## 8. Screen effects driven by health (own character)

### 8.1 Post-process strengths (health HUD update)

Computed every own health HUD update and handed to the post-processing (WR §7, grain
WR §3.2 step 16):
- unconscious: blur = 1, distort speed = 1 (no grain from oxygen);
- else if oxygen < 100: o = min(1 − (oxygen − 50) / 50, 1) (≥ 0 when oxygen ≤ 100);
  blur = lerp(0.5, 1, 1 − V/M) × o; distort = blur × o; distort speed = (blur + 1)⁴;
  grain = lerp(0.5, 10, o), grain colour (0.1, 0.1, 0.1, 1);
- every affliction raises distort, blur, radial distortion and chromatic aberration to at
  least its own value (AF §6.2); an affliction with grain > 0 raises grain to at least its
  value and lerps the grain colour toward its effect's grain colour (white if none) by
  (1 − o)²;
- with blur > 0: timer = (timer + dt × speed) mod 2π; final blur = (sin(timer) + 1.5) ×
  0.25 × blur; final distort = (sin(timer) + 1) × 0.05 × distort. Otherwise both 0 and
  the timer resets.

### 8.2 Affliction overlays

In the health HUD draw, for every affliction of C with an `<AfflictionOverlay>`: the sprite
(or the animated sheet at its `animspeed` frames per unpaused second) stretched over the
whole screen from the top-left, white × the overlay multiplier (AF §5.3). An active effect
with a thermal overlay range > 0 draws the thermal overlay around C (§13.6) with the
effect's colour (dead characters not shown).

### 8.3 Damage overlay

The `<DamageOverlay>` texture of the active afflictions file (vanilla `damageOverlay.png`)
stretched over the screen, white × alpha:
- vitality < 0.1 × M → alpha = max(1 − V / unmodified M × 10, overlay timer);
- else alpha = pulse amount (§6.4) × pulse timer × damage intensity.
Overlay timer and intensity decay by dt and 0.1 × dt per tick (§4.1 step 2a). Drawn only
when alpha > 0. (Derived: the timer only matters below 10 % vitality.)

### 8.4 Sounds (hooks)

Heartbeat and drowning sounds are CH §9.3 / `world-audio.md` (already specified there).

### 8.5 Implementation status (Abyssal)

`crates/abyssal/src/view/screen_effects.rs` (values, per tick after the simulation tick;
tests in `screen_effects/tests.rs`), drawn by `abyssal-render` (`world/screen_fx.rs`,
`shaders/post.wgsl`, WR §3.2 steps 16–17):

- §8.1 strengths: unconscious / oxygen branch, affliction maxima with the AF §5.3 getters
  (activation threshold, reversed ranges, fluctuation timer, grain burst), grain colour
  lerp by (1 − o)², the timer and final blur/distort. The distort speed is 0 unless one of
  the two branches sets it (a blur from afflictions alone does not animate).
- §8.2 affliction overlays: `<AfflictionOverlay>` and `<AfflictionOverlayAnimated>`
  (`columns`, `rows`, `emptyframes`, `animspeed`, `sourcerect`), textures from the install
  through the case-insensitive resolver (paths relative to the install root; `%ModDir%`
  not resolved yet). Thermal overlays from afflictions: §13.6.
- §8.3 damage overlay and the §6.4 attack reaction (overlay timer, damage intensity,
  pulsation): attack results come from the health container
  (`Simulation::take_character_attacks`, every `DamageLimb` result, at most 16 kept); the
  client skips results under 0.01 and those whose attacker is the character itself. Status
  effects that deliver afflictions through `DamageLimb` with another user also count
  (UNVERIFIED against "attacks only"). The husk-transformation suppression is not
  modelled. "Unmodified M" is the current max vitality.
- Grain bursts: the client sees no setter calls; a new instance (after the first tick of
  control) or a strength increase larger than one tick of the effect's own positive
  `strengthchange` starts the burst.
- Drawing order deviation: the overlays are drawn by the world renderer right after the
  post-process, so they are under the inventory and the rest of the GUI (the original
  draws them after C's HUD, §4.3 step 2, U2).
- Effects are computed only while the controlled character is alive; a change of
  controlled character starts from a fresh state.
- §8.4 sounds (`crates/abyssal/src/view/audio/health.rs`, CH §9.3): the drowning sound
  when the oxygen crosses from > 0 to ≤ 0 and the heartbeat below oxygen 50 while
  conscious, systole then diastole with gaps lerp(0.18, 0.3) and lerp(0.3, 0.5) by
  clamp(oxygen / 30, 0, 1), played at the character (the listener). Gaps between which
  beats, the gender's drowning set (always `drownmale`, the client has no gender yet) and
  the volume (sound defaults) are readings of CH §9.3, UNVERIFIED. `tinnitus` is not
  played (no spec rule yet).
- Debug keys in `play --sub` while controlling a character: F5 oxygen 20, F6 the next of
  concussion / drunk / bloodloss / radiationsickness / nausea / blind_hard, F7 an attack of
  15 blunt trauma, F8 revive and full oxygen (scripted: `--step key:f5`).

---

## 9. "Give in" button

A button (style `GUIButtonLarge`, text `GiveInButton`, auto-scaled text) of relative size
(0.1, 0.02) of the canvas, min 150 × 20, anchored top-centre with relative offset (0,
0.01) (1080p: about (864, 10, 192, 21), subject to style size restrictions, US §1.4).
Tooltip `GiveInHelpSingleplayer` or, in multiplayer, `GiveInHelpMultiplayer`. Visible when
the character is C, alive and incapacitated. Click: clears the mouse focus; multiplayer →
status event to the server; single player → C is killed with the cause of death of its
health (CH §11.1) and the controlled character becomes none. While it is visible, the
campaign's end-round and ready-check buttons are shifted down by its height (boundary),
and the top boss bar is pushed down by 1.5 × its height (§15).

---

## 10. Interaction prompts near the cursor

### 10.1 Focused item overlay

State: the **overlay item** (sticks after the focus is lost, for fading) and the overlay
timer T (0 … 2).
- HUD update: if an overlay item exists: while C has a focused item, T = min(T + dt, 2);
  else T = max(T − dt, 0) and at 0 the overlay item is cleared and the texts marked for
  rebuild.
- HUD draw (§4.4 step 3a, not in label mode): if C's focused item differs from the overlay
  item, T = min(T, 1) and the texts are marked for rebuild; the overlay item becomes the
  focused item. With an overlay item and T > 1:
  - **focus circle**: style sheet `FocusIndicator` (448 × 224 in 4 × 2 frames of 112 ×
    112); size = clamp(1.5 × max(item rect w, h), 45, 100) × min((T − 1) × 5, 1); drawn
    when > 0 at toScreen(item draw position), centred, scale size / 112, colour `LightBlue`
    × 0.3, rotation = total time in radians (1 rad/s), frame = int((T − 1) × 8 × 3)
    clamped to 0..7 (plays once in 1/3 s, then holds the last frame);
  - **texts** (unless item highlights are disabled or an item is being dragged to the
    world, IH §8.11): rebuilt when marked or when the `ContextualCommand` key state
    changed. Lines (`GetHUDTexts`):
    1. name (rich text stripped of markup; the prefab's name text, whose random variant
       is picked once per session, `texts.md` §3.2); identity cards and items tagged
       `despawncontainer` append " (name)" from their `name:<value>` tag; a dropped stack
       appends " x<count>" (INV dropped stacks); colour `gui.TextColorNormal`;
    2. if the item's campaign interaction blocks other interactions:
       `CampaignInteraction.<type>` with `[key]` = the `Use` binding, `Cyan`; otherwise,
       per component (item's own, then those of C's held items that allow equipped
       interaction with this item), skipping duplicates by text: the component's `msg`
       text (§10.1.1) when it is interaction-visible — `Cyan` if visible, `Gray` if a
       requirement is missing;
    3. last: while `ContextualCommand` is held `itemmsgcontextualorders` (input names
       resolved, `Cyan`), else `itemmsg.morreoptionsavailable` in `LightGray` × 0.7.
  - **layout**: dir = sign(item world x − C world x) (0 when equal); h = Font height of
    line 1; Hs = SubHeadingFont size of line 1; start = toScreen(item draw position) −
    (0, (n + 1) × h) with n = line count; if the item has a sprite: start += (int(0.4 ×
    circle size × dir), −int(0.4 × circle size)); line 1 at start (x − Hs.width when
    dir = −1), SubHeadingFont, no forced upper case; then start.x and the pen x move by
    dir × 10 g and the pen y by Hs.height; each further line in SmallFont at the pen (for
    dir = −1 right-aligned: x = int(start.x − width)), pen y += h. Colours × alpha, alpha =
    clamp((T − 1) × 2, 0, 1); every line has a background black × 0.7 × alpha with padding
    2 (§1).

#### 10.1.1 Component interaction visibility and messages

- *None* (no line): the component can be neither picked nor selected nor used through an
  equipped item; or it is a holdable that cannot be detached now; or a connection panel
  that cannot be rewired now.
- Otherwise *missing requirement*, upgraded to *visible* when C has the required items
  (INT §3.8, without messages) and — for `Repairable` — the item is below its repair
  threshold (`repair.md`).
- The message: the component's `msg` attribute looked up as a text key and its input
  placeholders resolved (`[select]`, `[use]`, … → binding display texts, `texts.md` §4);
  if the key is missing, the raw attribute value. Vanilla keys: `ItemMsgPickUpSelect`,
  `ItemMsgRewireScrewdriver`, `ItemMsgInteractSelect`, `ItemMsgDetachWrench`,
  `ItemMsgRepairWrench`, `ItemMsgForceOpenCrowbar`, `ItemMsgUsePlasmaCutter`,
  `ItemMsgUnauthorizedAccess`, `ItemMsgAmmoRequired`, … (data driven).
- Texts are cached per item; they are rebuilt when marked: on focus change, on the
  contextual key change, and by hooks when C's inventory changes, an item changes
  container, or C's controlled state changes.

### 10.2 Focused character hover texts

When C focuses a character F (INT §4.4) and is not in label mode — unless one of C's
items has an active `StatusHUD` with texts on that sees F (then §13.6 draws them):
- start = C's draw position + unit(F − C) × min(|F − C|, 200) (the drag distance limit),
  to screen; pen = start − (Font width of "T" / 2, Font height of "T");
- name (info display name, else display name) in SubHeadingFont **without forced upper
  case** (the font's `forceuppercase` is overridden here; same for the title), name colour
  (§12.2), background black × 0.7 padding 2; pen y += its height;
- F's title (if any, and F is not on team 1) the same way;
- pen x += 10 g; then green (`gui.Green`) SmallFont lines with an **opaque** black
  background (not × 0.7) padding 2, each formatted with `[key]` = the binding's display text (cached per language):
  - `PlayHint` (`Use`) if F is a pet that can play with C and is not incapacitated; pen y
    += SubHeadingFont height of "T";
  - `EatHint` (if C can eat) or `GrabHint` (`Grab`) if F can be dragged by C (INT §12);
    pen y += SubHeadingFont "T" height;
  - `HealHint` (`Health`) if F can be healed by C; pen y += Font "T" height;
  - F's custom interaction text (events) if set; pen y += Font "T" height.

### 10.3 Interaction labels (label mode)

While `ShowInteractionLabels` is held (KB) and C has no view target (INT §4.6):
- **Candidates**: the interactables in range (INT §4.2), whenever that list changes;
  items tagged as hidden item containers skipped; filtered by the setting
  `interactionlabeldisplaymode` (`settings.md`): *interaction available* → only items with
  a visible interaction (§10.1.1) for C; *loose items* → only items with an enabled body
  and a `Pickable`; otherwise all.
- **Label rectangle** (computed in screen space, stored in world space): text = prefab
  name (rich text sanitised); size = SubHeadingFont (the per-string font, US §2.4) measure
  × (1 / g); placed with its top-left at toScreen(item position) shifted left by half its
  width and **down** by half its height, inflated by 4 / g on every side, then its
  top-left converted back to world coordinates (position sub-relative).
- **Overlap removal** (when new labels appear): labels sorted by distance of their centre
  from C's position; repeat until no intersection or max(n², 100) iterations: for the
  first label not yet settled that intersects another (labels of the same prefab within
  1 world unit of each other may overlap), move it 10 units away from C (direction from C
  to its centre) and restart; finally all labels are marked settled (they never move
  again unless rebuilt).
- Rebuilt entirely when the settings mode or the resolution changes or a labelled item was
  removed; a label whose item moved more than 150 units from its original position
  recomputes its rectangle.
- **Drawing** (§4.4 step 3b): screen rect = toScreen(stored top-left + sub draw position)
  with the stored size × camera zoom. Hovered label = the first whose screen rect contains
  the mouse; it becomes the label-mode focus (INT §4.6). Order: lines of all other labels,
  then their boxes, then the hovered label's line and box. Line: from the point of the
  box (deflated by max(1 × g × zoom, 1)) closest to the item's screen position to that
  position, width 2, colour × 0.5 — skipped when the item is inside the box. Box: style
  sprite `InteractionLabelBackground` (nine-slice) over the rect in colour × 0.7; text in
  SubHeadingFont at the rect's top-left inset by 4 × zoom / g, scale zoom / g, no forced
  upper case. Colours `gui.InteractionLabelColor` (normal) and
  `gui.InteractionLabelHoverColor` (hovered).

### 10.4 HUD progress bars (timed actions)

A dictionary keyed by the linked object (only for C; requests for other characters are
ignored). A request (object, world position, progress, empty colour, full colour, text key)
creates or updates a bar: colours and key updated (the text is looked up only when the key
changes; at creation a missing key falls back to the raw value — the update path has no
fallback, `texts.md` §3.1 decides what shows), world position set, fade timer =
max(timer, 1), progress clamped to [0, 1]. Size 100 × 20 at creation; a caller may change
it after the request returns (the repair tool sets 60 × 20 on every request). Each tick
(§4.1 step 2e) bars with fade timer ≤ 0 are removed, the others' timers decrease by dt. So
a bar stays fully opaque while it is requested at least once a second, and fades out
linearly over 1 s (alpha = timer) after the last request; there is no fade-in.

**Position frame.** A bar remembers a *parent submarine*: C's current submarine when the
bar is **created** (none when C is outside every sub), fixed for the bar's life. Every
request stores the given world position minus the parent sub's current draw position; the
draw adds the parent sub's draw position at that frame back. So between requests and during
the fade the bar moves with C's submarine (with no parent it stays at its world point).
Callers pass world positions in the **drawn** frame (they add the sub's draw position, e.g.
`repair-tool.md` §9.1).

Drawing (§4.4 step 3c): alpha = min(timer, 1); the anchor is the world point
(x − w/2, y + h/2), with the bar size (w, h) **at draw time** (60 × 20 → (x − 30, y + 10);
100 × 20 → (x − 50, y + 10)), plus the parent sub's draw position, converted to screen
(world y up, screen y down: the anchor is the bar's top-left corner). Outline rectangle
(1 px, not filled, float coordinates) at the anchor with the bar size (screen px, not
zoomed) in white × alpha × 0.8; filled rectangle at (int(ax) + 2, int(ay + 2)) with
width int((w − 4) × progress) and height int(h) − 4 (integers truncated toward zero),
colour lerp(empty, full, progress) × alpha; text (if any) in SmallFont at
(ax + (w − text width) / 2, ay − 1.2 × text height): black × alpha at (−1, −1), then
white × alpha. At zoom 1 the bar is centred on the requested point; at other zooms only its
top-left corner follows the zoom, so it drifts off centre (quirk 8).

Callers (hooks; their logic is in the named specs):

| Caller | Object | Progress | Colours | Text key | Size |
|---|---|---|---|---|---|
| timed pick (INT §11.2) | pickable | elapsed / required | `gui.Red` → `gui.Green` | `pickingmsg`, else door `progressbar.opening`/`closing`, else `progressbar.deattaching` | 100 × 20 |
| repair tool on a wall section (`repair-tool.md` §9.1) | structure id × 1000 + section | inverse-lerp(min health, health, health − section damage), with the section damage **before** this call's repair | Red → Green | — | 60 × 20 |
| repair tool on an item (`repair-tool.md` §9.2) | item | condition percentage / 100; requested only from the **second** consecutive hit on the same item and only when the value changed (not nearly equal) | Red → Green | `progressbar.cutting` when the value fell, else empty | 60 × 20 |
| welding/cutting a door (`repair-tool.md` §9.4) | door | stuck / 100; requested only while the weld amount is > 0 **after** the effect | DarkGray × 0.5 → White | `progressbar.cutting` (negative `stuck` effect) / `progressbar.welding` | 60 × 20 |
| detaching a level resource (`repair-tool.md` §9.3) | repair tool | detach timer / duration; only for `showhealthbar` prefabs; requested on the **controlled** character when it is the user or can see the tool (spectators too) | Red → Green | `progressbar.deattaching` | 100 × 20 |
| melee/projectile hit on an item with `showhealthbar` | item | condition / max | `HealthBarColorLow` → `High` | item name if `shownameinhealthbar` | 100 × 20 |
| attached scanner | scanner | scan timer / duration | Red → Green | `progressbar.scanning` | 100 × 20 |
| watering / fertilizing a planter (`growables.md` §9.1, §17) | planter | water / max water, or fertilizer / capacity; position = planter draw position + (10 × GUI scale, 0) + slot offset | `Blue` → `Blue` / `SaddleBrown` → `SaddleBrown` | `progressbar.watering` / `progressbar.fertilizing` | 100 × 20 |
| ballast flora root under attack or regenerating (same hull; `ballast-flora.md` §15) | behaviour | health / max | `HealthBarColorLow` → `High` | the flora's display name | 100 × 20 |

**Walls (structures).** The repair-tool row above is the **only** source of a wall bar.
A wall section shows a bar exactly while C's own repair tool (welder, plasma cutter, any
`RepairTool` that may fix the wall, `repair-tool.md` §9.1) hits that section, one bar per
**section** (key structure × 1000 + section; sweeping along a wall leaves a row of fading
bars), centred on the section, 60 × 20, red → green, no text, fading 1 s after the last hit.
No bar appears when a wall is damaged by anything else (explosions, monster or character
attacks, projectiles, collisions and impacts, depth pressure, console commands), when it is
repaired by other means (`fixwalls`, status effects), when the cursor merely hovers a
damaged wall, or for another character's tool (requests for anyone but C are dropped).
Those cases show only the wall's own damage look (`wall-damage.md` §7.5, §12). Only the
debug draw (`debugdraw`, zoom > 0.5) prints a yellow `Damage: N%` text per damaged section
(debug only; optional for Abyssal).

### 10.5 Top-centre messages

A global list of messages. Adding a screen message (text, colour, lifetime, sound, font):
lifetime default clamp(length / 5, 3, 10) s; font default LargeFont; ignored if a message
with the same text exists; plays the `UIMessage` UI sound (unless disabled). Only the
**first** message in the list is updated and drawn; the rest wait:
- update: timer −= dt; position p (relative to the message area's right edge, vertical
  centre): if the text is wider than the area it scrolls linearly from 0 to −(area width +
  text width) over its lifetime; else it eases to −(area width / 2 + text width / 2)
  (centred) with factor min(10 dt, 1) while timer > 1, then eases out to −(area width +
  text width) with factor 10 dt;
- draw: clipped to the message area (scissor); at (area right, area centre y) + p, origin
  (0, text height / 2); black shadow at +1, then the colour; removed when the timer ≤ 0.

Messages produced near the cursor's interactions (callers are hooks): missing required
items (the rule's message, INT §3.8), insufficient skills (`InsufficientSkills`
with `[requiredskill]` = `SkillName.<id>` and `[requiredlevel]`, `gui.Red`, INT §6.1),
treatment warnings (`medical-treatment.md` §2.2, `gui.Red`), item-in-use notices, and many others.

Two reds are in use. **Pure red** (255,0,0): missing required items and contained items, a
door's own text, limits when attaching items, machines that take or refuse people.
**The style's red** (`gui.Red`): `AccessDenied` of a door whose required items are there,
insufficient skills, treatments, husk stages. `ItemMsgAlreadyHasCharacterFail` and
`ItemMsgNotEnoughSpaceCharacterFail` come without the message sound but with `PickItemFail`.
Limits per submarine, hull, module and team when attaching (`itemmsgtotalnumberlimited…`,
`toomanyattachedinhull`, `toomanyattachedinmodule`, `itemmsgcannotattachotherteam`) are used by no
vanilla item; Abyssal has only `itemmsgrequiretraining` and `itemmsgtotalnumberlimited`.

### 10.6 World-space messages (hook)

A message at a world position with a velocity (default lifetime 3 s, Font, centred
origin, optional submarine): on creation, while it overlaps an existing message (box test
on sizes), it moves up by 10 units (max 20 tries). Update: timer −= dt, position +=
velocity × dt. Draw: alpha = timer if timer < 1 (else 1), at toScreen(position), shadow at
+1 then colour. All world messages are drawn and updated (not only the first).

### 10.7 Floating character messages

Per character (C and others with info; not while disabled or invisible): messages such as
skill and money gains (callers: character info hooks). Adding: delay = (min timer of the
existing messages) − 0.5, used only if negative (as a positive wait); when more than 5
messages exist, every still-waiting message's timer × 0.9; a message with the same
identifier whose timer < half its lifetime and a numeric value is merged (value added,
`[value]` re-substituted); otherwise a new message is inserted **first** with timer =
−delay; the UI sound plays now, or when its timer reaches 0 if delayed. Timers increase by
dt; removed at the lifetime (default 3 s). Draw (§4.3 step 5): base = toScreen(draw
position + (0, HUD info height)) − (0, int(60 g)) (HUD info height §12.1); for each message
with timer ≥ 0: x = base.x + int(60 g) − text width, both truncated; Font, colour × alpha,
alpha = smoothstep(1, 0, timer / lifetime); base.y −= 1.2 × text height.

---

## 11. World indicators

### 11.1 Indicator primitive

Draw(world position, camera, visible range [start, end], sprite, colour, offset mode,
scale multiplier, optional alpha override, optional label):
- d = |world position − camera view centre|; symbol scale = min(64 / sprite width, 1) ×
  multiplier × g;
- drawn only with an alpha override, or when start ≤ d ≤ end; alpha = override, else
  min((d − start) / 100, 1 − (d − end + 100) / 100, 1);
- **no offset mode**: sprite at toScreen(position), centred (sprite origin), colour ×
  alpha;
- **offset mode** (default): screen distance sd = |toScreen(view centre) − toScreen(pos)|;
  angle of the world difference; de-overlap against the angles already used this frame:
  up to 10 passes, if the shortest difference to a used angle is below 0.05 rad (0 counts
  as 0.01), shift away to exactly 0.05; record the angle; icon offset =
  (cos a × min(0.4 W, sd + 10), −sin a × min(0.4 H, sd + 10)); the angle is blended back
  toward the original by clamp(((sd + 10) − |offset|) / 10, 0, 1); recompute the offset with
  sd instead of sd + 10; icon at screen view centre + offset; label (if any and the mouse
  is within sprite width × symbol scale of the icon): Font, placed beside the icon at
  0.7 × size on the side away from the screen edge, black shadow +1 then colour; when the
  icon is clamped (sd − 10 > |offset|) an `Arrow` style sprite at scale 0.5 (not × g)
  points from the icon toward the target, placed 0.7 × symbol size from the icon.
- The used-angle list is cleared at the start of each GUI draw.

### 11.2 Distance alpha

For HUD indicators: alpha = min((max − d) / max × 2, 1) with d = distance from C to the
target (world), max default 1000; ≤ 0 → not drawn.

### 11.3 Orders and objectives (hooks; command spec)

- For each active order of the crew manager that should show an icon (target not an item,
  or the order shows its icon when contained, or the item is its own root inventory
  owner): with a fade-out time → indicator alpha clamp(fade / 10, 0.2, 1) with offset;
  else distance alpha (max 450) → indicator at half scale, no offset, alpha override.
- C's own current top-priority order: full indicator.
- An order indicator: skipped for reports not given by C unless C has an appropriate job;
  target = the order's connected controller's item, else its target; skipped when the
  target is in another submarine and more than 1000 units away; several indicators on the
  same target are spaced by 1.5 × sprite width along x; colour = order colour × alpha;
  hide distance 100.
- Mission HUD icons (`DisplayTargetHudIcons`): per target in C's submarine, distance alpha
  (mission's max distance), indicator with the mission's icon and colour × alpha, hide 100.
- C's objective entities (tutorial/events): indicator at the entity's world position.

### 11.4 Broken items

Every 1 s (HUD update; the timer and the list are shared, not per character): the list
is cleared and rebuilt from every item that is on a submarine whose team is C's team,
not a wreck, has any repairable below its **repair icon threshold** (`repair.md` §2.4),
is in the client's visible-entity set (render culling) when that set exists, and has a
clear line from C (visibility ray from C's sim position to C's sim position + the world
difference converted to sim units, INT §3.5; no hit → kept). Between rebuilds the list is
not rechecked, so an icon can stay up to 1 s after its item was repaired or went out of
sight.

Drawn each frame, for each listed item:
1. skipped unless the item is **interactable by C** (INT §3.2: the hidden / player-team /
   non-interactable flags). This is the whole rule; there is no interaction-distance or
   "can reach" check.
2. distance alpha (§11.2: distance from C's world position to the item's, max 1000, so
   full up to 500, fading to 0 at 1000); alpha ≤ 0 → skipped.
3. indicator (§11.1) at the item's draw position, visible range [100, ∞) measured from
   the **camera view centre** (not from C), `BrokenIcon` style sprite, colour
   lerp(`gui.Red`, `gui.Orange` × 0.5, condition ÷ max condition) × alpha, offset mode,
   scale 1, no alpha override, no label.

### 11.5 Deconstruct markers

If the order prefab `deconstructthis` exists: every item marked for deconstruction that is
loose (no parent inventory), not ignored by order, in C's submarine and interactable:
distance alpha (max 450) × 0.7, the order's symbol, `gui.Red`, half scale, alpha override.

### 11.6 Interaction icons (§4.4 step 3d)

- Characters with a campaign interaction type: style `CampaignInteractionIcon.<type>`;
  skipped when dead or incapacitated; no "interaction allowed" check (that check applies to
  the bubble of §12.3 only); drawn in offset mode at the character's **draw position**
  (main limb, not the head; `npc-interactions.md` §6.3); visible range starts at 500 in C's hull, else 100;
  for `Examine`: only within 500 units with a clear line (level ignored), range [−100, 500];
  label = the character's title; alpha = lerp(0.3, 1, 1 − inverseLerp(1000, 3000, d)) ×
  the style colour.
- Tutorial icons: same routine with the tutorial's styles.
- Items with an icon style (`iconstyle`, events), in C's submarine, within 500 units and
  with a clear line: indicator at draw position + (0, 0.65 × rect height), range
  [−100, 500], style colour, no offset.

---

## 12. Other characters: name tags and health bars

Specified here per CR §11 (drawn in WR §3.2 step 14, world space, after lighting).

### 12.1 Visibility timer and HUD info height

- Each tick, for a character with info, or vitality < 98 % M, or a pet: timer −= dt; at ≤ 0:
  visible = true without a controlled character; false when its world position is outside
  the camera view; else whether C can see it (INT/AI visibility); timer = a fresh unsynced
  random value in [0.5, 1) s.
- HUD info height (default 78): if the character's draw position + 78 is above its hull's
  top − 30 → lerp toward 78 − overshoot by 0.1 per draw, min 20; else lerp toward 78 by 0.1.

### 12.2 Name colour

Team = the character's team, adjusted by disguise: disguised team-2 characters wearing a
non-team-2 ID card count as team 1 and vice versa. My team = C's team, else the client's,
else team 1. Colour `gui.TextColorNormal`, then: the character is a friendly NPC → its
unique name colour or `SkyBlue`; else if my team is friendly NPC → `gui.Red` for team
none, `SkyBlue` otherwise; else a different team than mine → `gui.Red`.

### 12.3 Drawing (per character, not C)

Skipped when disabled, invisible, in simple physics, HUD disabled; with LOS on, not in PvP,
and in C's submarine: skipped when its floor is below C's floor − 1.5 (stairs: bottom of
the stairs). Position = draw position + (0, HUD info height).
- Alpha: with no campaign interaction: clamp(1 − (cursor distance − 100) / 200, 0.2, 1)
  (cursor distance in world units); else 1. Name alpha = 1 in PvP.
- **Name tag** (when names are not disabled, visible, the character is not C's focused
  character unless it is a pet, and camera zoom > 0.4): name = display name (+ " " +
  `Disguised` when there is no controlled character and the display name differs), or
  with a title and not team 1: newline + title. Font measured; position = (pos.x, pos.y −
  5 − 5 / zoom) − size / 2 / zoom, snapped to whole screen pixels; campaign interaction
  bubble (style `CampaignInteractionBubble.<type>`, if interactable) at head + (−35, −25)
  in the y-down draw space, i.e. 35 world units left and 25 **up** (`npc-interactions.md`
  §6.2),
  scale 30 / width / zoom × g, style colour × alpha (name colour = style colour); pet status
  icon (`PetIcon.<state>`) likewise (no × g); text drawn at scale 1 / zoom: black at
  +(1 / zoom, 1 / zoom), then name colour × name alpha.
- **Health bar** (alive only): when the enemy-bar setting (server value in multiplayer) is
  not `ShowAll`: without C only player-team characters; with C only characters friendly to
  C and not in combat with a friend of C. Shown when the params' `showhealthbar`,
  displayed vitality < 0.98 M, visible, not playing dead or hiding: alpha = max(alpha,
  min(damage overlay timer, 1)); a 100 × 15 world-unit rectangle whose top edge is at the
  HUD position's height and left edge at pos.x − 50, extending downward (the name tag sits
  above that height): outline (0.5, 0.57, 0.6) × alpha, filled inner rectangle inset 2
  with width int(96 × V'/M), height 11, colour lerp(`gui.Red`, `gui.Green`, V'/M) × 0.8 ×
  alpha.
- Textless speech bubble (`SpeechBubbleIcon`, `chat.md` §10.4).

---

## 13. Held and equipped item HUD

### 13.1 Passes

- **Active HUD list** per item: INT §14.2 (components that should draw; priorities;
  layers).
- **Pass A** (§4.4 step 4): for the selected item (if C can interact or in the editor) and
  each **equipped** item of C (held or worn, INV): every active component that can be
  selected (`canbeselected`) draws its HUD.
- **Pass B** (§4.4 step 6): for each non-`Any` slot of C holding an item (each item once
  even when it occupies several slots): every component with `drawhudwhenequipped`
  (attachable holdables and name tags force it on) draws its HUD — regardless of the
  active list. The interface **frames** of the same components are shown through the GUI
  update list (§4.2 step 3), not by this pass: §13.8.
- Base HUD drawing of every component: its HUD overlay (`<HUDOverlay>` sprite or
  `<HUDOverlayAnimated>` sheet at `animspeed` frames per unpaused second; vanilla: the
  camera overlay of the periscope-like camera item) centred on the screen and stretched to
  W × H, white.
- Consequence: a weapon with `drawhudwhenequipped` held in a hand draws its crosshair in
  pass B; its `canbeselected` is false, so pass A skips it.

### 13.2 Cursor hiding

Each frame the "hide cursor" flag is cleared after drawing the cursor; a component sets it
during its HUD draw to hide the cursor for that frame (§14).

### 13.3 Ranged weapon crosshair (HW §3.6)

Data: `<Crosshair>`, `<CrosshairPointer>` sprites (vanilla: `Crosshairs.png` 256 × 256
cells), `crosshairscale` (default 1; vanilla 0.2, flare/other launchers 0.5).
- HUD update (pass of §4.1 step 1, every tick while equipped): crosshair scale = pointer
  scale = camera zoom (1 without a camera). If there is a crosshair sprite: barrel screen
  position B = toScreen(item draw position + barrel position in world units); direction
  (cos r, −sin r) with r = the body's transformed rotation; distance m = |B − mouse|;
  crosshair position = clamp(B + direction × m, (0, 0), (W, H)); spread = HW §3.4 spread
  (radians, without the random factor) + the round's `spread` (degrees → radians, from
  the round found as in HW §3.5, if any); spread at range = sin(spread) × |B − crosshair|;
  pointer scale = clamp(spread at range / min(crosshair width, height), 0.1, 10) (this
  replaces the zoom, so the pointer is **not** zoom-scaled). Then crosshair scale ×=
  `crosshairscale`; pointer position = mouse.
- After a flip of the item the crosshair (not the pointer) is suppressed for 0.02 s.
- Draw (pass B): only while C holds `Aim` and can aim (not knocked down or ragdolled, no
  selected item unless its controller allows aiming), the camera is not focused on a
  `focusonselected` item (periscope view), and the item is in one of C's hands. Base HUD
  first. Hide cursor = (has crosshair or pointer) and the mouse is on no GUI component
  and not on the inventory and the game is not paused. If hidden and C is not holding a
  rope: crosshair (unless suppressed) at its position, white, or white × 0.2 while
  reloading (reload timer > 0); pointer at the mouse with its scale; both around the
  sprite origin (centre by default). Debug: barrel cross.
- Consequence (derived from the maths above and `holdable.md` §6.2): the two parts are
  concentric only when the barrel line passes through the cursor. A settled aim points
  the item along the line from the aim source (shoulder height) to the cursor, while the
  barrel sits off that line by the item's `aimpos`/`barrelpos` offsets and the holding
  shoulder, so the crosshair stays off the pointer by the cursor's distance from the
  barrel line (× zoom), perpendicular to the aim; while the cursor or the view moves it
  also trails by the rotation smoothing. Both parts must come from the same frame (the
  barrel pose and camera of the frame drawn, the cursor of that frame). **UNVERIFIED**
  size of the settled offset in the original: aim a rifle, shotgun, stun gun and machine
  pistol at a point ~300 px right of the character at shoulder height and measure the
  cross–ring offset (Abyssal at zoom 1.3: ≈ 5, 8, 9 and 6 px, crosshair above the cursor).
- **No other HUD**: handheld weapons have no ammo counter, condition bar or charge bar
  outside the inventory slot (ammo/condition: IH §5.3); charging shows only particles
  and the charge sound (HW, `world-audio.md`).

Worked example (1080p, zoom 1, harpoon gun, `spread` 1°, `unskilledspread` 10°,
`crosshairscale` 0.2, spear round spread 0, mouse 400 px from the barrel): crosshair 256 ×
0.2 = 51.2 px; skilled (degree of success 1): sin(1°) × 400 = 6.98 → 6.98 / 256 = 0.027 →
clamped 0.1 → pointer 25.6 px; unskilled (degree 0): sin(10°) × 400 = 69.5 → 0.271 →
pointer 69.5 px.

### 13.4 Sprayer (paint/cleaning)

- HUD update while `Aim` is held: `PreviousFireMode`/`NextFireMode` cycle the spray size
  setting 0 … 2 (1 × 1, 2 × 2, 3 × 3 sections; default 2) and clear the targets; the
  target hull sections are found by a ray (`decals.md` §8.3).
- Draw: only while aiming; hides the cursor whenever target sections exist. The section
  markers are drawn in the **world** pass of the item (not the HUD): without crosshair
  sprites a white outline per target section; with them, at the mean centre of the
  sections, the crosshair at scale 3 × section width / sprite width and the pointer at
  (setting + 1) × section width / sprite width. Targets: `decals.md` §8.3.

### 13.5 Attachable holdable prompt

For an attachable holdable held by C while C holds `Aim` and the component is active:
text lines joined by newlines: `Holdable.SpriteDepth` with `[SpriteDepth]` = depth rounded
to 2 decimals (if in-game depth editing is allowed), `Holdable.Flip` (if it can be
flipped in game), `Holdable.FreePlacement` (if reattachable and `ShowInteractionLabels` is
not held) — each with input names resolved — drawn as rich text in SmallFont,
`gui.TextColorNormal`, background black × 0.7 padding 2, at toScreen(attach position −
(2, 30 × y scale)) (the attach preview itself is world drawing, HW/INT).

### 13.6 Status HUD (health scanner, thermal goggles, plant and wiring goggles)

Data (`<StatusHUD>`): `range` 500, `fadeoutrange` 50, `thermalgoggles` false, `debugwiring`
false, `showplantinfo` false, `showdeadcharacters` true, `showtexts` true, `overlaycolor`
(72, 119, 72, 120). Vanilla: health scanner (medic gear, talent item): defaults; thermal
goggles: range 3000, red overlay (176, 0, 0, 120), no texts, dead hidden; botanist goggles
(plant info, overlay (0,20,0,50)); wiring goggles (debug wiring, same overlay).

- Equippable (has `Pickable`): active while equipped; the reference is the wearer.
  Otherwise always active, reference = the item.
- Every 0.5 s: visible characters = every other enabled character (dead ones only if
  shown; not undetectable) within `range` of the reference with a clear line.
- Debug wiring: while worn by C, wire debug view is enabled for the next 0.5 s (wiring
  spec).
- Draw (pass B): base HUD; overlay = `UIGlow` nine-slice over the whole screen in the
  overlay colour (when its alpha > 0); texts (if `showtexts`): the visible character closest
  to the mouse (world) gets a health info block with alpha 1 − max((d − (range − fade)) /
  fade, 0) (d = mouse-to-character distance):
  - at toScreen(draw position) + (50, 0): name (info display name, else display name) in
    SubHeadingFont, colour `gui.TextColorNormal`, or for another team `SkyBlue` (friendly
    NPC) / `gui.Red`; then x += 5 g, y += its height, both truncated; each further line in
    SmallFont, y += SubHeadingFont height of that line; all with background black × 0.7 ×
    alpha, padding 2;
  - dead: `Deceased` (`gui.Red`), then the cause: the affliction's cause-of-death text
    (AF §2.1) or "`CauseOfDeath`: `CauseOfDeath.<type>`" (`gui.Red`);
  - alive: custom interaction text (green); if it is the wearer's focused character:
    `PlayHint`, `HealHint` (no team check), `GrabHint` as in §10.2 (green); `Unconscious`
    (orange) if unconscious; `Stunned` (orange) if stun > 0.01; if it needs oxygen:
    `OxygenNormal`/`OxygenReduced`/`OxygenLow`/`NotBreathing` by index clamp(⌊(1 − oxygen /
    100) × 4⌋, 0, 3), colour lerp(`gui.Red`, `gui.Green`, oxygen / 100); if bleeding > 0:
    `MinorBleeding`/`Bleeding`/`HeavyBleeding`/`CatastrophicBleeding` by clamp(⌊bleeding /
    100 × 4⌋, 0, 3), lerp(Orange, Red, bleeding / 100); then per affliction prefab the sum over
    its instances (limbs) with strength > 0 — each **instance** below
    `showinhealthscannerthreshold` is left out of the sum (checked before summing; corrected
    2026-12-21 from the reference), except that poison and paralysis types are never left
    out on non-human characters that are not on the player team (team 1 or 2): "name: n %" (n = max(int(sum), 1), punctuation per language),
    lerp(Orange, Red, sum / max).
  When such a block exists for C's focused character, §10.2 is skipped for it.
- Thermal goggles: thermal overlay around the reference (range, overlay colour, unpaused
  time as effect state, dead shown per setting): in a separate additive batch with the
  camera transform and a blurred solid-colour effect (colour = overlay × (0.5 + 0.05 ×
  sin(state)), blur distance 0.01 + 0.005 sin(state)): for each other enabled character in
  range (not `hidethermal` params): for each limb with mass ≥ 0.5 (or the main limb):
  `UIThermalGlow` sprite at the limb's draw position + ((n1 − 0.5) × 100, (n2 − 0.5) ×
  100) (Perlin noises of state, limb id and character id), scale = max of (limb body size
  in px / sprite size × (0.5 n1 + 2)). Visual noise only; exact noise reproduction is not
  required (§22).
- Plant info panel (`showplantinfo`): a GUI panel for the focused or selected powered
  planter (`growables.md` §16).

### 13.7 Controllers, remote controllers, turrets (hooks)

- Controller (periscope etc.): when its focus target is C's view target, the target's
  components that should draw draw their HUDs (turret crosshair: `turrets.md` §13; turret
  HUD: `turret-hud.md`); if the target is a turret not actively used by C,
  `sonarnosignal` in LargeFont, `gui.Red`, background black × 0.66, centred at
  (W / 2, 0.3 H).
- Remote controller: forwards HUD update and draw to its current target item.

### 13.8 Equipped-item interfaces (`drawhudwhenequipped`)

Which item interfaces show while an item is only held or worn (not selected). Derived from
`C/Characters/CharacterHUD.cs`, `C/Items/Item.cs`, `S/Screens/GameScreen.cs`.

**Equipped** = the item is in one of C's slots whose type is not `Any` (hands, head,
headset, clothes, bag, card, health interface; `inventory.md` §6.9 "has equipped").
A component takes part when its `drawhudwhenequipped` is true (prefab attribute, not
saved; forced on for attachable holdables and name tags).

Three independent parts, each with its own gates:

1. **HUD update** (each tick, §4.1 step 1; GLP §2 step 8): for every equipped item of C
   the item builds its active list (INT §14.2) with the **equipped** branch — candidate
   components are those with `drawhudwhenequipped` whose should-draw hook passes —, keeps
   only the highest `hudpriority` > 0 if any, sorts by `hudlayer`, re-lays out the frames
   when the list changed (MI §2.4), then runs each active component's HUD update (sonar
   blips and pings, mini map refresh, terminal input, crosshair position, …). Gates: only
   that C exists; no incapacitation or HUD gate (an update while stunned still happens).
2. **Frames in the GUI update list** (each frame, §4.2 step 3): for every slot of C that
   is not `Any` and holds an item, every component of that item with
   `drawhudwhenequipped` adds its interface frame (if it has one). Not filtered by the
   active list or the should-draw hook. Gates: GUI not disabled, C not incapacitated, C's
   stun ≤ 0, campaign interface closed, hide-HUD off. An item in two slots (two-handed)
   adds its frames twice; the list keeps the first position.
3. **Draw pass B** (§4.4 step 6): for every non-`Any` slot holding an item (each item
   once), every component with `drawhudwhenequipped` runs its HUD draw (base overlay of
   §13.1, then component draws: crosshair §13.3, sprayer §13.4, attach prompt §13.5, status
   HUD §13.6). Gates: hide-HUD off, campaign interface closed, C's HUD drawn (§3).

The item's own GUI hook adds nothing for an equipped item that C has not selected (except
the target of a remote controller C holds or selected, §13.7), so pass A (§13.1) only
draws selectable components of **selected** items; equipped items reach the screen
through parts 2 and 3.

**Input rules** (derived):
- The frames are ordinary GUI components: they take the mouse when it is over them
  (GL §5, update-list order). While the cursor is over any GUI component, `Attack` and
  `Shoot` read as not held (INT §2.2 step 3) and the camera offset is frozen; elsewhere
  the held items are used, aimed and thrown as usual. The camera zooms with the wheel only
  when no GUI component is under the mouse, so the wheel over a sonar view zooms the
  sonar instead (MI §7.2).
- None of the selected-item rules apply: the camera offset is not reset, the cursor is
  not pinned, Escape and clicking outside do not close the frame (INT §14.3). The frame
  stays while the item stays equipped and disappears with the gates above (stun, hide-HUD,
  campaign UI, item moved to an `Any` slot or dropped).
- Frames of different equipped items are laid out independently (overlap avoidance is per
  item, MI §2.4); a selected item's frames and an equipped item's frames can overlap.
- Dragging and the saved frame offset (`lockguiframeposition`, `guiframeoffset`) work as
  for selected items (MI §2.2–§2.3).

**Vanilla equipped interfaces** (survey of `drawhudwhenequipped`, vanilla + H&H):

| Component | Items | Frame | What shows while equipped |
|---|---|---|---|
| `Sonar` | `handheldsonar`, `ruinscanner` | 0.4 × 0.4, CenterLeft, offset (0.006, −0.01), no style | sonar display and controls (`sonar.md` §13) |
| `MiniMap` | `handheldstatusmonitor`, `handhelditemfinder` (CenterLeft), `handheldelectricalmonitor` (CenterRight) | 0.4 × 0.4, `ItemUI` | status monitor views (`status-monitor.md`) |
| `Terminal` | `handheldterminal` (0.35², Center, `ItemUI`), books and notes (`bookofchalices*`, `honkmotherianscriptures*`, `researcherscribble*`, `safeandsoundsecurity101`; H&H letters, guide, scribble) | per item (`Parchment`, `Paper`, `Scribble1`, …) | terminal (MI §13); they are also `canbeselected` |
| `CustomInterface` | `sonarbeacon`, `radiojammer` (CenterLeft), `timeddetonator` (CenterLeft, also selectable), `clownexosuit` (BottomCenter) | `ItemUI` | buttons/tick boxes/fields (MI §12) |
| `ItemCatalog` (H&H) | `decorationcatalog`, `devicecatalog` | 0.3 × 0.7, TopRight | DLC (no spec) |
| `RangedWeapon` | firearms, launchers | none | crosshair (§13.3), only in a hand |
| `StatusHUD` | `healthscanner`, goggles, `advancedsyringegun`, `thermaleyes` | none | §13.6 |
| `Sprayer` | `sprayer` | none | §13.4 |
| `RemoteController` | `reactorpda` | none | forwards to its target (§13.7) |
| `LinkToolComponent` (H&H) | `linktool` | none | DLC (no spec) |
| attachable `Holdable` (forced) | wall-attachable items | none | attach prompt §13.5 |

**Worked example** (handheld sonar in the right hand, 1920×1080, GUI scale 1): parts 1–3
run each tick/frame; the sonar frame (11, 313, 768, 432) — CenterLeft, x = 0.006 × 1920,
centre y = 540 − 0.01 × 1080 — holds the standalone sonar layout (MI §8.2); the view is
the 302-px square (0.7 × 432) at the frame's bottom right shifted left by 0.13 × 768 ≈ 100
px: ≈ (377, 443, 302, 302), display radius R ≈ 120.8 (derived; screenshot check S-HS1 in
`sonar.md` §13.7). Clicking the mode switch with the mouse over it does not fire a held
weapon in the other hand.

---

## 14. Cursor

- Sprites: style `Cursor` (US §1.2) per state: `Default` (pointer 37 × 50, origin
  (0.17, 0.1)), `Hand` (33 × 42, origin (0.4, 0.05)), `Move`, `IBeam`, `Dragging`,
  `Waiting` (+ background); missing state → `Default`. Drawn last (§4.3 step 6g) when the
  window is active, the hide flag is not set and cursor sprites exist: at the latest mouse
  position, around the sprite origin, white, scale g / 1.5 (1080p: 0.667 → pointer ≈
  24.7 × 33.3 px), in its own batch with clamped sampling. A dragged order symbol (command
  UI) is drawn under it at scale 32 / max(size) × g.
- State (GL §6 plus game rules, in this order): `Waiting` stays; a dragged scroll bar
  wins; C's selected item has a connection panel: dragging a connection → `Dragging`,
  hovering a wire → `Hand`; a wire is dragged → `Dragging`; with no mouse-on component
  (or a custom component) in the game screen and the HUD not locked: mouse on the portrait
  (§5) or the health bar hovered (§6.2) → `Hand`; inventory states (IH §8.10); then GL §6.
- There is no aim cursor: aiming keeps the normal cursor unless a crosshair hides it
  (§13.3, §13.4, turrets).
- There is exactly one cursor. In Abyssal, where HUD parts own separate GUI trees, none
  of them draws a cursor of its own while the game HUD is up: the HUD draws the one
  cursor after every layer (also after the end-round button and its destination
  picker, `round-flow.md` §7.6), taking the state the GUI under the mouse asks for.
  The end-round controls count as "a GUI component under the mouse" for §13.3 (user
  report 2026-12-21: their own arrow was drawn over a turret's crosshair), like every
  other GUI part: dialogs, crew list, orders, windows (as of the last frame).
- The cursor position is the pointer's latest one on every screen. It is kept while
  another part takes the mouse and handed to a screen that opens under a resting mouse
  (Abyssal: `play/input_queue.rs`), so no screen starts without a cursor.
- Observed by the user in the original (not found in the derivation; **UNVERIFIED** U10):
  while the controlled character has a focused item in the world and the mouse is on no
  GUI component, the cursor is `Hand`. Abyssal applies it after the HUD and inventory
  states.

---

## 15. Boss and mission progress bars

- Created on demand: an attack on a character whose params use the boss bar
  (`usebosshealthbar`) by an attacker of C's team, if the character is alive and has no bar
  yet (a duplicate request does nothing, not even refresh the fade); a mission whose
  prefab shows a progress bar on every state change (client), if not completed/failed and
  without a bar. Character bars are not added when the enemy-bar setting is `HideAll`.
- Each bar has two containers (not focusable):
  - **top**: under the HUD frame, relative (0.18, 0.03), min 100 × 50, anchored top-centre,
    relative offset (0, 0.01): label (0.4 of the height; the character's display name or
    the mission's progress label; centred; `gui.Red`) and a bar (0.6, min height = health
    bar area height; style `CharacterHealthBarCentered`); 1080p: (788, 10, 345, 50);
  - **side**: in the boss container (relative (0.15, 0.5) of the HUD frame, centre-right,
    relative offset (0.005, 0), vertical, spacing int(10 g) at creation; 1080p: (1623, 270,
    288, 540)), relative (1, 0.05), min 80 × 60: label (0.3, right-aligned) and a bar (0.7,
    style `CharacterHealthBar`);
  - both bars carry two centred number texts (shadow `gui.TextColorDark` offset by 2,
    then `gui.TextColorBright`): empty for characters; "state/max" for missions with
    `showprogressinnumbers`.
- State: character = vitality / M; completed = dead; interrupted = removed or disabled;
  colour = `HealthBarColorPoisoned` if any poison or paralysis type strength > 0, else
  `gui.Red`. Mission = state / max state; completed at max; interrupted = failed or no
  longer active; colour = the prefab's progress bar colour.
- Fade timer: 120 s for characters, ∞ for missions. Adding a sixth bar (count > 5) sets
  the timer of the bar with the smallest size (first one on ties) to ≤ 1 s.
- Update (each HUD update, §4.1 step 2d): the **last** bar shows the top container, all
  others their side containers (when a bar becomes the top one, its side container is
  moved to the end of the boss container and its colours set with alpha 0); both bar
  sizes = state; alpha = min(fade, 1); the top container is pushed down by 1.5 × the
  campaign end-round button height when that button is visible, else by 1.5 × the give-in
  button height when visible, else not; every child gets colour (state colour, alpha) and
  text blocks keep their colour but grey when completed, with that alpha; interrupted →
  fade = min(fade, 1); completed → fade = min(fade, 5); fade −= dt. Bars with fade ≤ 0, or
  character bars while the setting is `HideAll`, are removed (from back to front) and the
  boss container is re-laid out.
- Quirk (reproduce): a character bar disappears 120 s after the first hit even if the
  fight continues; the next hit after that recreates it (UNVERIFIED U5).
- All bars are cleared at round end (hook).

---

## 16. Selected and dragged characters (hooks)

- Selecting a character to drag (`Grab`) or treat (`Health`): INT §12; animation
  `animation.md` §14.2.
- While C has a selected character S: S's inventory (Left layout) when accessible
  (IH §2.6), S's health window (§7) when opened; the portrait box is hidden; C's
  inventory uses the Right layout while S is selected or any health window is open.
- Dragged characters show no extra HUD; CPR (§7.10).
- Focused-character hover texts: §10.2; character focus rules: INT §4.4.

---

## 17. Boundaries (later specs)

| Element | Where | Recommended spec |
|---|---|---|
| Top-left buttons: crew list toggle (`CrewListToggleButton`, tooltip `hudbutton.crewlist`, `CrewOrders` key), command interface (`CommandButton`, `hudbutton.commandinterface`, `Command`), info tab (`TabMenuButton`, `hudbutton.tabmenu`, `InfoTab`) with talent/event-log notification dots; respawn/death choice info frame | horizontal group in the top button area, spacing p, button size from the session (toggle button size) | `crew-and-orders.md` §3; notification dots `tab-menu.md` §2.4; death frame: later |
| Crew list (character entries, order icons, voice indicators) | crew area | `crew-and-orders.md` §4–§6 |
| Command interface (order wheel, contextual orders, dragged order symbol), report buttons | full-screen command frame, order key 1 | `crew-and-orders.md` §7–§8 |
| Chat box (single player: inside the crew manager frame with report buttons; multiplayer: client HUD), radio channel, jam warning | chat box area (§2.4) | `chat.md` §5–§9 |
| Tab menu (crew, mission with the event log, reputation, submarine, character/talents) | session | `tab-menu.md` |
| Objective list (tutorial, campaign-tutorial and event objectives) | tutorial list area | `objectives-hud.md` |
| Vote interface | voting area | `voting.md` |
| Death prompt (respawn/spectate choices) | session | `death-prompt.md` |
| Campaign end-round / ready-check buttons | campaign mode | campaign HUD spec |
| Speech bubbles | world | `chat.md` §10 |
| Machine interfaces, container windows | item HUD area | `machine-interfaces.md`, IH |
| Repair interface and QTE | interface frame | `repair.md` |

---

## 18. Texts from the install (`abyssal-l10n` keys)

Lookup and placeholders: `texts.md`. `[key]` placeholders get the key binding's display
text (KB §6); `[[Input]]` input names are resolved where noted.

| Key | Use |
|---|---|
| `hudbutton.healthinterface` (`[key]`) | health bar tooltip |
| `PressureHUDWarning`, `OxygenHUDWarning` | status icon tooltips |
| `AfflictionName.*`, `AfflictionDescription.*`, `AfflictionCauseOfDeath.*` (AF §2.1) | names, descriptions, causes |
| `AfflictionStrengthLow/Medium/High` | strength text in the tooltip |
| `Vitality` | "Vitality −n" |
| `SuitableTreatments`, `none` | treatment row |
| `quickuseaction.usetreatment` | treatment tooltip |
| `augmentsandprostheses` | prosthesis tick box |
| `tutorial.roles.medic.objective.cpr` | CPR tooltip |
| `Deceased` | health window, status HUD |
| `GiveInButton`, `GiveInHelpSingleplayer`, `GiveInHelpMultiplayer` | give-in button |
| `Warning.RequiresUserIntactHand`, `Warning.RequiresUserIntactHands` (`[count]`), `Warning.NothingToAmputate`, `Warning.RequiresLimbSelection` | treatment messages |
| `PlayHint`, `EatHint`, `GrabHint`, `HealHint` (`[key]`) | hover texts |
| `CampaignInteraction.<type>` (`[key]`) | focus texts |
| `itemmsgcontextualorders`, `itemmsg.morreoptionsavailable` | focus texts |
| `ItemMsg*` (component `msg`) | focus texts |
| `InsufficientSkills` (`[requiredskill]`, `[requiredlevel]`), `SkillName.*` | message |
| `progressbar.opening/closing/deattaching/cutting/welding/scanning`, `pickingmsg` values | progress bars |
| `Holdable.SpriteDepth` (`[SpriteDepth]`), `Holdable.Flip`, `Holdable.FreePlacement` | attach prompt |
| `MinorBleeding`, `Bleeding`, `HeavyBleeding`, `CatastrophicBleeding`, `OxygenNormal`, `OxygenReduced`, `OxygenLow`, `NotBreathing`, `Unconscious`, `Stunned`, `CauseOfDeath`, `CauseOfDeath.<type>` | status HUD |
| `Disguised` | name tags |
| `crewwallet.balance.toomuchtoshow` | wallet bar |
| `sonarnosignal` | controller view |
| `hudbutton.crewlist`, `hudbutton.commandinterface`, `hudbutton.tabmenu` | boundary |
| `HealthLimbName.*` | loaded, not shown (§7.5) |

No Abyssal-own strings are introduced by this spec.

---

## 19. Install data used

- `Content/UI/style.xml`: `CharacterHealthBar` (frame `CharacterHealthBarBG` 107 × 67 slice
  61 × 29, fill `CharacterHealthBarSlider`), `CharacterHealthBarCentered`,
  `InfoAreaPortraitBG` (142 × 97), `WalletPortraitBG`, `CrewWalletIconSmall`,
  `GUIHealthBar`, `GUIHealthBarIcon`, `GUIAfflictionBar`, `CPRButton`, `GUIFrameListBox`,
  `ListBoxElement`, `SubtreeHeader`, `TalentBackgroundGlow`, `GUIButtonCircular`,
  `GUIButtonLarge`, `GUIToolTip`, `UIGlow`, `UIThermalGlow`, `FocusIndicator`,
  `BrokenIcon`, `Arrow`, `InteractionLabelBackground`, `SpeechBubbleIcon`, `Cursor`,
  `CampaignInteractionIcon.*`, `CampaignInteractionBubble.*`, `PetIcon.*`, named colours.
  Fonts: US §2.
- Character `<health>`: `<MedUISilhouette>` (or `<Sprite>` directly under health, same
  meaning), `<MedUIExtra>`, `<Limb><Sprite highlightarea/>`, `<HighlightSprite>`.
- Afflictions file: `<DamageOverlay>`; per affliction `<Icon>`, `<AfflictionOverlay>`,
  `<AfflictionOverlayAnimated>`, thresholds and UI flags (AF §2.1).
- Items: `<Crosshair>`, `<CrosshairPointer>`, `crosshairscale`, `drawhudwhenequipped`,
  `<HUDOverlay>`, `<HUDOverlayAnimated>`, `<StatusHUD>`, `msg`, `pickingmsg`,
  `showhealthbar`, `shownameinhealthbar`, `iconstyle`.
- Character params: `showhealthbar`, `usebosshealthbar`, `hideinthermalgoggles`.
- Settings: `hudscale`, `showenemyhealthbars`, `interactionlabeldisplaymode`,
  `enablemouselook` (camera), `losmode`.

---

## 20. Constants

| Name | Value |
|---|---|
| reference resolution | 1920 × 1080 (US §3) |
| padding | int(11 g) |
| info area / portrait | 142 g × 98 g / 0.95 × height |
| health bar height / affliction row height | 50 g / 50 g; bar raised by 10 g into the info area |
| status icon spacing | int(5 g); hidden row gap int(10 g) |
| displayed afflictions refresh | 0.5 s; icon sort 1 s |
| hide icon delay | 5 s |
| icon flash | dps > 1; 1.5 s, inflate 15 g, pulsate 1 → 1.2 over 1 s |
| displayed vitality delay (multiplayer) | 0.5 s |
| shadow delay / speed | 1 s / 1.0 per s |
| pulsation | timer 1 s, phase 5 rad/s, scale 1 + 0.5 × amount × timer |
| damage overlay | timer decay 1/s, intensity decay 0.1/s, low-vitality threshold 10 % |
| oxygen thresholds | low 50, insufficient 30 (CH §9) |
| health window | (0.35, 0.6) × min(UI w, H); bottom p above the chat box |
| affliction strength smoothing | 0.25 s, settle 0.0005 |
| treatments | ≤ 5, × 10 for carried items, entry width 1/6 |
| limb figure | gradient fade 0.6 × highlight height; silhouette 8 fps ping-pong 17; MedUIExtra 10 fps, 16 |
| limb icon | 0.25 × figure scale; "+n" offsets (10, 20) × icon scale |
| focus overlay | delay 1 s, max 2 s; circle 1.5 × max side clamped 45–100, grow 0.2 s, LightBlue × 0.3, 24 fps, 1 rad/s |
| focus text | text indent 10 g; fade 0.5 s |
| hover texts | drag distance 200 |
| labels | margin 4 / g; move step 10; max iterations max(n², 100); re-place after 150 units |
| HUD progress bar | 100 × 20 (60 × 20 for repair/welding), inset 2, fade 1 s |
| messages | lifetime clamp(len / 5, 3, 10) s; ease factor 10/s |
| floating messages | lifetime 3 s; 60 g offsets; 1.2 line step; delay step 0.5 s |
| indicators | 64 px max symbol; de-overlap 0.05 rad × 10; 0.4 W / 0.4 H; arrow 0.5 |
| distance alpha | max 1000 (orders 450, deconstruct 450 × 0.7) |
| broken-item scan | 1 s |
| name tags | zoom > 0.4; HUD info height 78 (min 20, ceiling padding 30, lerp 0.1); hover 300 / fade 200; min alpha 0.2; visibility timer U[0.5, 1) |
| enemy health bar | 100 × 15 world, < 98 % |
| crosshair pointer | clamp 0.1–10; flip suppression 0.02 s; reload dim 0.2 |
| status HUD | refresh 0.5 s; text offset 50 px; range 500 / fade 50 default |
| boss bars | top (0.18, 0.03) min 100 × 50; side (0.15, 0.5) container, entries min 80 × 60; fade 120 s, completed 5 s, interrupted 1 s; > 5 bars |
| give-in button | (0.1, 0.02), min 150 × 20, offset 0.01 |
| cursor scale | g / 1.5 |

---

## 21. Edge cases and quirks (reproduce)

1. The "health window area" of the layout is computed but unused by the health window
   (§2.2, §7.2).
2. Ultrawide: area-based components shrink horizontally (§2.4).
3. Status icon tooltips for pressure/low oxygen use the warning texts only for the raw
   (unmerged) entries; when the same affliction also passes its own threshold the merged
   entry shares the icon (one icon per prefab) and the last processed entry's tooltip wins
   (derived: the raw entries come first, so the merged description wins).
4. The Health key is swallowed when the focused character has a health window but cannot
   be healed by C (§7.1).
5. Treatment buttons check the **treated** character's functional hands (§7.8), while the
   drop path checks C's (§7.9).
6. A boss bar is not refreshed by new hits (§15).
7. The crosshair pointer ignores the camera zoom while the crosshair follows it (§13.3).
8. HUD progress bars are sized in screen pixels but offset in world units, with the
   offset taken from the size at draw time (§10.4).
9. HUD progress bar text updates have no raw-text fallback (§10.4).
10. Character hover texts with C exactly on F's position: the direction is undefined
    (0/0); the original produces NaN coordinates and draws nothing visible. Abyssal: draw
    at C's position (no visible difference).
11. Focused item exactly above/below C (dir = 0): texts left-aligned at the item with no
    indent.
12. Limb highlight hover picks the last matching limb in order (overlapping areas).
13. The silhouette ping-pong reaches frame index 16 of a 16-frame sheet; the clamp shows
    frame 15 twice (§7.4).
14. HUD update stops while C is dead (§3).

---

## 22. What Abyssal must reproduce exactly vs. may change

- **Exactly** (look and feel; screenshot parity): all rectangles and sizes of §2, §5, §6,
  §7.2, §9, §15; colours, fonts, styles and text keys; visibility rules and draw order
  (§3, §4); focus overlay timing and layout (§10.1); hover texts (§10.2); crosshair maths
  (§13.3); status HUD texts (§13.6); open/close rules of the health window (§7.1); the
  treatment list contents and order (§7.8) since they come from data.
- **May change**: how the GUI is built internally (ECS/immediate mode) as long as layout
  results match; the label overlap solver's performance (same results); thermal goggles
  noise (any smooth noise of similar amplitude); the floating-point details of the
  multiplayer smoothing spring; rendering of the limb gradient (a WGSL shader with the
  same formula); debug draws.
- **Not affected by multiplayer parity**: everything here is client-side presentation;
  only the network events it triggers (treatment, CPR, give in, deselect emulation) must
  match the network spec.

---

## 23. Test plan

### 23.1 Unit tests (hand-written fixtures)

1. Layout areas (§2.2) for every column of the §2.3 table, plus the inventory-top change
   and `hudscale` change triggers; ⌊1/g⌋ edge at g = 1.
2. Health bar size/colour for V' in {M, M/2, 0, −minVitality/2, dead} (§6.2); shadow
   follow (§6.3); pulsation scale over 1 s (§6.4).
3. Status list composition and order with fixtures: pressure (no hull), low oxygen below
   threshold, merged limb afflictions, buff vs debuff ordering, hide-after-delay, "+N".
4. Icon colour gradient (§6.7) with and without `iconcolors`.
5. Health window open/close state machine (§7.1): key with/without focus, selected
   character, click outside, Escape, item interaction, controlled change.
6. Health window position for both alignments at the §2.3 resolutions.
7. Limb figure colours c1/c2 (§7.4) and highlight-area rectangles for the human limb
   data copied as a hand-written fixture (numbers only).
8. Auto-selection (§7.5) cases 1–3 including severed limbs.
9. Affliction list rebuild conditions and prediction bar (§7.6) with a fixture item having
   `OnUse` reduce/add effects with and without duration.
10. Treatment row (§7.8): ordering, × 10 boost, cap 5 incl. skipped ids, none text.
11. Focus overlay timer and texts (§10.1): circle size/frame per T, line list composition
    (campaign interaction, missing requirement grey, duplicates, contextual key), layout
    for dir −1/0/1.
12. Label overlap removal (§10.3) on a fixture set of rectangles (deterministic result).
13. HUD progress bar lifecycle and draw rectangle (§10.4): a 60 × 20 bar requested at
    world (500, 300) with the camera centred there at zoom 1 on 1920 × 1080 has its
    outline at (930, 530, 60, 20) and, at progress 0.5, its fill at (932, 532, 28, 16);
    at zoom 2 the outline starts at (900, 520); one request then no more: alpha 1 for the
    first tick, then timer 1 − n·dt, removed after the tick where it reaches ≤ 0; a bar
    whose parent sub moves by (40, 0) between requests is drawn 40 px further right;
    request filter: a request for another character creates nothing; walls: a welder
    sweep across three sections leaves three bars with distinct keys; an explosion that
    damages a wall creates no bar.
14. Top message queue (§10.5): duplicates ignored, scroll vs centre paths.
15. Indicator placement and de-overlap (§11.1) for several targets.
16. Name colour (§12.2) for all team combinations and disguises.
17. Crosshair maths (§13.3) worked example; draw gates (aim, hands, view target, UI).
18. Status HUD texts (§13.6) for dead/alive, oxygen and bleeding buckets, thresholds and
    the poison exception.
19. Boss bars (§15): creation, duplicate, sixth bar, top/side switching, fades.

### 23.2 Screenshot parity at 1920 × 1080 (`hudscale` = `inventoryscale` = `textscale` = 1)

Scenes are scripted in a test sub and compared with screenshots of the original at the
same camera (masking the world where noted). Each scene lists the regions to compare.

1. **Idle HUD**: single player, human assistant at full health, nothing focused: portrait
   box (1756, 960, 142, 98) with background, job icon, flipped head; health bar holder
   (1711, 920, 188, 50); empty affliction row; cursor at a fixed position (pointer
   24.7 × 33.3). Compare region (1600, 840)–(1920, 1080).
2. **Damaged with icons**: apply bleeding 20, burn 30, oxygen low (empty hull at 40 %
   oxygen) and a buff: bar colour and shadow after the delay, icon order right-to-left,
   colours, low-oxygen icon with its tooltip on hover (tooltip region).
3. **Pressure**: character outside the sub (no hull): pressure icon present.
4. **Hidden icons**: an affliction with `hideiconafterdelay` (fixture mod) after 6 s: "+1"
   button; hover shows the hidden row above.
5. **Own health window**: open with the Health key: window (1531, 140, 378, 648); name row,
   bar row, limb figure with gradient tints (torso damaged, left arm burnt), silhouette
   frame fixed (pause the game to freeze it), selected-limb line, affliction list,
   treatments row with "None" and with three suggestions, tick box; inventory in the Right
   layout (IH).
6. **Affliction tooltip**: hover the first list entry: tooltip at the entry's top-left,
   pivot top-right; label, strength text, vitality, description.
7. **Prediction**: drag a bandage over the window: blue pulsing prediction bar (freeze
   time) on bleeding.
8. **Other character's window**: unconscious crewmate selected with Health: window at
   (563, 140); CPR button visible; S's inventory Left layout; portrait hidden.
9. **Dead character window**: "Deceased" label, dark limb figure, black bar.
10. **Focus overlay**: cursor on a cabinet for 2 s: focus circle (last frame), name line in
    SubHeadingFont, cyan action lines, grey missing-tool line (rewire without screwdriver),
    "[Shift] More…" line; mirror case with the item left of the character.
11. **Character hover texts**: focus an unconscious crewmate: name, `GrabHint`, `HealHint`.
12. **Labels**: hold the label key in a room with 6 loose items: boxes, lines, hovered
    colour (compare after overlap removal settles).
13. **Progress bar**: timed pick of a fixture item at 50 %; welding a door.
14. **Messages**: walk into a door requiring an ID card: "UNAUTHORIZED ACCESS"-style line
    centred in (640, 111, 640, 50) at t = 1.5 s.
15. **Broken items and orders**: an item below the repair icon threshold in view; an order
    icon on a pump (off-screen target clamped with arrow).
16. **Name tags**: a crewmate and a hostile at zoom 1: name colours, enemy health bar at
    50 % (setting `ShowAll`).
17. **Crosshair**: aiming a harpoon gun skilled vs unskilled, mouse 400 px from the barrel:
    crosshair 51 px, pointer 25.6 / 69.5 px; cursor hidden; reloading dim.
18. **Health scanner**: equipped, hovering a bleeding crewmate: text block at +50 px.
19. **Boss bar**: hit a fixture creature with `usebosshealthbar`: top bar (788, 10, 345,
    50); second creature → side bar at the right.
20. **Give in**: incapacitated character: button at the top centre; boss bar pushed down.
21. **Locked HUD**: operate a periscope with `hidehud`: portrait hidden, health bar and
    icons shifted down by 93 px.
22. Repeat scenes 1, 2, 5 at 2560 × 1440 and 2560 × 1080 (ultrawide shrink, U1) and with
    `hudscale` 0.75 / 1.25.
23. **Equipped interfaces** (§13.8): handheld sonar in the right hand (frame (11, 313, 768,
    432), view ≈ (377, 443, 302, 302)); handheld status monitor in the left hand (CenterLeft
    0.4 × 0.4) with the sonar in the right (both frames, overlapping); stunned → both
    frames gone; hotbar → gone. Unit: the three parts and their gates, two-handed items
    added once, mouse over a frame blocks `Shoot`.

---

## 24. Implementation status (Abyssal)

World indicators (2026-12-21): the §11.1 primitive (`hud/character/indicators.rs`:
distance fade, symbol scale, offset mode with the 0.05 rad de-overlap, blend-back, clamp at
0.4 W/H and the `Arrow` sprite at scale 0.5) and §11.4 broken-item icons (`BrokenIcon`,
lerp(`Red`, `Orange` × 0.5, c ÷ M) × the §11.2 distance alpha from C, indicator range
[100, ∞) from the camera centre) from `Simulation::broken_item_markers` (icon threshold and
the visibility ray, every 1 s; every loaded sub counts as C's team's) culled to the view
rectangle at the rebuild (`view/repair_visuals.rs`), filtered each frame by
`Simulation::item_interactable_by` (§3.2 flags only); drawn right after the name tags. Not yet: the other
§11 users (orders, missions, objectives, deconstruct markers).

Code: `crates/abyssal-ui/src/hud/character/` (layout `layout.rs`, model `model.rs`, health
bar and icons `health.rs`, limb figure maths and treatments `limbs.rs`, health window
`window.rs`, prompts and labels `focus.rs`, bars/messages/name tags/crosshair `world.rs`,
draw helpers `paint.rs`, state and draw layers `mod.rs`, tests `tests.rs`); client glue
`crates/abyssal/src/view/hud.rs` (model from the simulation, Health key, events → bars and
messages); simulation side `abyssal-sim/src/sim/hud.rs` (progress requests),
`sim/interaction/api.rs` (`interactables_in_range`, `interaction_prompts`,
`set_selected_character`, `can_drag_character`, `can_heal_character`),
`InteractionInput::{label_mode, label_focus}` (label focus in `focus.rs`),
`Simulation::ranged_aim` (crosshair), `WeaponEvent::Impact::user`.

Done:
- §2 all areas (unit test: every column of §2.3, inventory-top trigger, ⌊1/g⌋ edge,
  ultrawide affliction row §2.4); `hudscale` changes rebuild the layout.
- §3/§4 gates and order in `play --sub`: name tags (§12) → projectiles → prompts, labels,
  progress bars, crosshair (§4.4 steps 3–6) → portrait (step 7) → inventories, machine
  frames, containers → health bar/icons or window (§4.2 item 4) → inventory front layer →
  top message → health/portrait tooltips → cursor (§14).
- §5 portrait: background, job icon (job `uicolor`), head sprite flipped (the head limb's
  cell; no hair/beard attachments, no skin tint mask yet), green `UIGlow`, `Hand` cursor,
  "name (job)" tooltip, click opens the own window (0.2 s after closing).
- §6.1–§6.7 bar (frame/fill styles, slider borders), shadow bar (1 s delay, 1/s), pulsation
  (bottom anchored), colours, hover ×2, tooltip with `[key]`, click toggles; status list
  (pressure = no hull, low oxygen < 50 % hull oxygen below the `oxygenlow` show threshold),
  merged afflictions refreshed every 0.5 s, ascending sort, icon colours, tooltips with
  descriptions and warning texts, 5 s hiding into the hidden row with the `GUIButtonCircular`
  "+N" button and hover row, 1 s re-sort, dps > 1 flash (`UIGlowCircular` in `gui.Red`,
  1 → 1.2 pulse). Locked HUD (controller `hidehud`) hides the portrait and moves the bar down.
- §7.1 window state machine (unit test): Health key before the interaction update (opens the
  own window, closes any window, passes to the interaction when a character is focused; a
  character selected by that key gets its window on the left), click on bar/icons/portrait,
  Escape, primary press / secondary click outside (not over the inventory), deselection
  closes it, own window closes without input; the inventory's Right layout follows.
- §7.2 frames for both alignments (unit test with §2.3 values; at 1280 × 720 and 2560 ×
  1440 the code gets 252 / 504 px wide where the table says 251 / 503: 0.35 × 720 and
  0.35 × 1440 are exact in single precision — U7); §7.3 rows proportional.
- §7.4 limb figure: c1/c2 per limb health (unit test), the gradient evaluated per screen
  row (strips of one pixel where it changes; same formula), the silhouette sheet ping-pong
  (17 states, clamped frame) and the highlights through a new `DrawCmd::Multiply` ("2×
  multiply": darkening exact for grey sources, brightening approximated toward white),
  limb icons with the alpha ramp and "+n", the selection line; §7.5 hover (last match),
  click/drag selection, auto-selection 1–3 (unit test); §7.6 list (ListBoxElement, frame,
  strength bar in the effect colour, icon, ellipsised name, most severe pre-selected,
  descending dps/strength order); §7.7 tooltip (name, strength text, "Vitality −n",
  description); §7.8 suggestions from CH §15.3 (× 10 carried, cap 5 incl. skipped ids;
  unit test), buttons with `SubtreeHeader` / `TalentBackgroundGlow`, tooltips; §7.10 CPR
  button (visible, hover state, tooltip); §7.11 "Deceased".
- §10.1 focus circle (`FocusIndicator` 4 × 2, 1 rad/s, 24 fps once) and texts with input
  names resolved (`[[select]]` → `[Left mouse]`), cyan/grey lines, the contextual line;
  §10.1.1 visibility from required items and the repair threshold (sim API); §10.2 hover
  texts (name colour §12.2, `GrabHint`, `HealHint`); §10.3 labels (rectangles, overlap
  removal with unit tests, lines, `InteractionLabelBackground`, hover colour, the hovered
  label is the simulation's focus through `InteractionInput::label_focus`; the
  `interactionlabeldisplaymode` setting filters); §10.4 bars (lifecycle unit test): timed
  picks (`pickingmsg` / door opening/closing / detaching), item health bars from melee and
  projectile hits of the controlled character (`showhealthbar` default true,
  `shownameinhealthbar`), and `Simulation::request_progress` for repair tools, welding,
  detaching, scanners, planters (the callers are hooks until those components exist);
  **wall bars did not show in game** — code changes 1–3 below are now in the code (checked by the coordinator
  2026-12-21: `view/hud.rs` shifts requests by the drift, `world.rs` anchors at (x − w/2, y + h/2), bars keep
  the controlled character's sub as parent); item 4 (the in-game check) is still open (§10.4, found 2026-12-21):
  1. `abyssal/src/view/hud.rs` (progress block of `tick`, ~line 613): every bar position
     from the simulation (`ProgressRequest::position`, `item_interaction_rects`) is in
     simulation world space, but `HudCamera` is the drawn frame of the viewer; shift each
     position into the drawn frame with the same `drift` the model uses (`draw(p)` in
     `model`, i.e. `p − drift`) before `request_bar`. Without it every bar is off by the
     submarine's drift since load (in the viewer the sub floats, so after a short time
     the bars are off screen or far from the wall).
  2. `abyssal-ui/src/hud/character/world.rs` `ProgressBars::draw`: the anchor is
     `(x − w/2, y + h/2)` with the bar's current size, not the fixed `(x − 50, y + 10)`
     (a 60 × 20 wall bar is drawn 20 px left of the section); fill rectangle with the
     integer truncations of §10.4.
  3. Parent submarine (§10.4 "Position frame"): store the controlled character's sub at
     creation and the position relative to that sub's drawn position, so a fading bar
     moves with the sub; needs the character's current sub in the `CharHudModel`.
  4. Check in game after 1–2: hold the welder on a damaged Humpback wall section — one
     bar per section, centred, rising to the right; plasma cutter on a whole wall — the
     bar falls. If it still does not show, log `take_progress_requests()` per tick: no
     `WallSection` request means the tool never reaches `fix_wall` (ray or fixable
     filter, `repair-tool.md` §5, §7.1), a request that is dropped means the
     controlled-id filter does not match the request's `character`.
  §10.5 messages (queue, duplicates, centre/scroll, `UIMessage` sound) from missing
  required items (`ItemMsgUnauthorizedAccess`, …) and insufficient skills.
- §12 name tags (font, colour, shadow, zoom > 0.4, alpha by cursor distance) and health
  bars of damaged friendly characters (< 98 %).
- §13.3 crosshair maths (worked example as a unit test), `<Crosshair>` and
  `<CrosshairPointer>` sprites, `crosshairscale`, reload dimming, cursor hidden while it
  draws.
- §14 the style's cursor drawn in the submarine view (system cursor hidden, the menus'
  `Cursor` style sprites at g / 1.5): `Hand` over the portrait and the bar, the inventory's
  §8.10 states (`Dragging`, `Move`, `Hand` over hovered slots and equip buttons), `Hand`
  over a focused world item (U10), `Default` otherwise; hidden while a crosshair draws.
  Machine interface frames do not report their hover cursor yet.

Screenshots (scripted, `play --sub Humpback`, 1920 × 1080; F5–F8 health debug keys, H =
the Health binding while controlling — the debug human spawn moved to the free camera —,
Y revolver, `--step hold:LeftAlt` for label mode, `--step rdown:X,Y` to aim) compared by eye
with the user's screenshots of the original: portrait box and bar match in place, size and
look (job icon, flipped head, bar frame with its left tail); labels, focus texts and the
crosshair match the structure of the references.

Deviations and hooks:
- §12 is drawn in the GUI list (screen space, above lighting and LOS), not in the world
  pass; visibility is "inside the view" (no line-of-sight check; the floor rule of §12.3 since 2026-12-22,
  `Simulation::stands_below`; on stairs the original's mixed units let everybody show, reproduced).
- §9 "Give in": `ui/hud/character/give_in.rs` (2026-12-22), drawn with the campaign's buttons.
- Pressure (2026-12-21): "in pressure" = no hull, or the hull's lethal pressure > 0
  (`Simulation::hull_lethal_pressure`); docking hulls are found too (their freed id is not
  in the id index).
- Treatment clicks, drops on the window (§7.9) and CPR clicks are reported to the client
  and logged: the simulation has no treatment or CPR API yet. Prediction bars (§7.6) are
  not drawn. The prosthesis tick box and panel: since 2026-12-22 (`prosthetics.md`, status).
- §8 overlays stay under the HUD (see §8.5). §9 give-in button, §11 world indicators,
  §13.4, §13.5, §13.7 (sprayer, attach prompt, controllers/turret HUD parts),
  §10.7: `floating.rs`; §10.6 world messages are hooks (not drawn). Mission bars and boss bars (§15,
  2026-12-22): `hud/character/mission_bars.rs`, fed by `view/events.rs`.
- Multiplayer smoothing (displayed-vitality delay, strength spring) is not modelled
  (single player).
- Name colours use the info teams. Hidden faces show the worn ID card's owner or `???`
  (`InfoSnapshot::shown_name`).

---

## UNVERIFIED (running-game checks only)

- **U1** Ultrawide area shrink (§2.4): at 2560 × 1080 the affliction row is 141 px wide
  starting at x 2351 and the chat box 356 px wide. Check: screenshot scene 2 at 2560 ×
  1080 and measure the leftmost icon position with several icons.
- **U2** Damage and affliction overlays are drawn over the inventory slots (§4.3 step 2).
  Check: take damage at low vitality and look whether the red overlay tints the
  inventory slots.
- **U3** The health bar pulsation grows upward from the bottom edge (§6.4). Check: record
  frames right after a hit; the bar's bottom edge must stay at y 970.
- **U4** The Health key does nothing while focusing a crewmate out of treatment range
  (§7.1). Check: stand 300 px from a crewmate, cursor on them, press H: no window.
- **U5** Boss bar expiry after 120 s of continuous fighting (§15). Check: keep hitting a
  boss creature for more than two minutes; the bar fades at 120 s and reappears on the
  next hit.
- **U6** Silhouette frame 16 shows the last frame (§7.4). Check: frame-step the health
  window animation.
- **U8** Item `showhealthbar` defaults to true (vanilla sets it only to false, on the alien
  projectile; the user saw the bar over a door hit with a weapon). Check: hit a door with a
  wrench and with a revolver.
- **U9** The limb figure's "multiplicative" batch (§7.4 steps 2–3) is read as 2× multiply
  (destination × source × 2: the grey 0.5 background of the highlight sprites is neutral,
  the grey-tinted silhouette darkens). Check: compare the window figure with a screenshot.
- **U10** `Hand` cursor over a focused world item (§14, user observation). Check: hover a
  cabinet and a wall in the original and compare the cursor sprites.
- **U7** All derived pixel positions of §2.3, §7.3 and §15 (rounding of stretched layouts).
  Check: the screenshot scenes of §23.2.
- **U11** Equipped-interface gates and rectangles (§13.8): frames hidden while stunned but
  the sonar keeps updating; rectangle of the handheld sonar frame. Check: scene 23.

## Decisions for the user

None. Everything above is either settled from the reference and data or is a
running-game check.

## Ledger notes (to apply)

`ledger/gui.toml`:
- `Barotrauma/BarotraumaClient/ClientSource/GUI/HUDLayoutSettings.cs`: status `todo` →
  `studying`, source `reference`, notes "All HUD areas, recompute triggers, debug draw,
  CloseHUD. (spec: docs/specs/character-hud.md §2, §7.1)".
- `Barotrauma/BarotraumaClient/ClientSource/GUI/GUI.cs`: add to notes "Draw sequence
  after the HUD, cursor choice in game, messages, world indicators, DrawString with
  background, DrawProgressBar. (spec: docs/specs/character-hud.md §4.3, §10.5–§10.6, §11.1,
  §14)".
- `Barotrauma/BarotraumaClient/ClientSource/GUI/GUIMessage.cs`: `todo` → `studying`,
  "(spec: docs/specs/character-hud.md §10.5–§10.6)".
- `Barotrauma/BarotraumaClient/ClientSource/GUI/ChatBox.cs`,
  `.../GUI/DeathPrompt.cs`: notes "Boundary only (spec: docs/specs/character-hud.md §17)".

`ledger/characters.toml`:
- `Barotrauma/BarotraumaClient/ClientSource/Characters/CharacterHUD.cs`: `todo` →
  `studying`, source `reference`, notes "HUD update/draw order, gates, focus overlay,
  hover texts, indicators, boss and mission bars, portrait. (spec:
  docs/specs/character-hud.md §3–§5, §10–§11, §15)".
- `Barotrauma/BarotraumaShared/SharedSource/Characters/CharacterHUD.cs`: `todo` →
  `studying`, notes "Recreate-texts hooks (spec: docs/specs/character-hud.md §10.1.1)".
- `Barotrauma/BarotraumaClient/ClientSource/Characters/Health/CharacterHealth.cs`: replace
  "health window UI not covered" with "health bar, status icons, health window, screen
  effects, give-in and CPR buttons (spec: docs/specs/character-hud.md §6–§9)".
- `Barotrauma/BarotraumaClient/ClientSource/Characters/HUDProgressBar.cs`: `todo` →
  `studying`, "(spec: docs/specs/character-hud.md §10.4)".
- `Barotrauma/BarotraumaClient/ClientSource/Characters/InteractionLabelManager.cs`: `todo`
  → `studying`, "(spec: docs/specs/character-hud.md §10.3)".
- `Barotrauma/BarotraumaClient/ClientSource/Characters/Character.cs`: `todo` → `studying`,
  notes "HUD progress bars, floating messages, name tags and enemy health bars, name
  colour, locked HUD, local update order (spec: docs/specs/character-hud.md §1, §4.1,
  §10.4, §10.7, §12)".
- `Barotrauma/BarotraumaClient/ClientSource/Characters/CharacterInfo.cs`: `todo` →
  `studying`, notes "Portrait background, head and job icons, wallet bar (spec:
  docs/specs/character-hud.md §5)".

`ledger/items.toml`:
- `Barotrauma/BarotraumaClient/ClientSource/Items/Components/StatusHUD.cs`: `todo` →
  `studying`, "(spec: docs/specs/character-hud.md §13.6; plant panel is a hook)".
- `Barotrauma/BarotraumaClient/ClientSource/Items/Components/Holdable/RangedWeapon.cs`:
  add to notes "Crosshair (spec: docs/specs/character-hud.md §13.3)".
- `Barotrauma/BarotraumaClient/ClientSource/Items/Components/Holdable/Sprayer.cs`,
  `.../Holdable/Holdable.cs`: `todo` → `studying`, "HUD parts (spec:
  docs/specs/character-hud.md §13.4, §13.5)".
- `Barotrauma/BarotraumaClient/ClientSource/Items/Components/ItemComponent.cs`: add "HUD
  overlay, DrawHUD base (spec: docs/specs/character-hud.md §13.1)".
- `Barotrauma/BarotraumaClient/ClientSource/Items/Item.cs`: add "HUD texts and interaction
  visibility (spec: docs/specs/character-hud.md §10.1)".

`ledger/other.toml`: add an entry for `Barotrauma/BarotraumaClient/Shaders/gradientshader.fx`
(`studying`, source `reference`, notes "Limb figure gradient, described in words; our own
WGSL (spec: docs/specs/character-hud.md §7.4)") if the ledger sync tool lists shaders.

Corrections for other specs (apply with this change):
- `inventory-hud.md` §12, second bullet: the health window is not the centred
  "health window area"; it is 0.35 × 0.6 of min(UI width, H), bottom-right (own) or
  bottom-left at the lower inventory x (other character), its bottom p above the chat box
  (character-hud.md §7.2). Also "the health bar, affliction icons and treatment list are
  out of scope" → "… are character-hud.md §6–§7".
- `character-rendering.md` §11 last sentence: "These belong to a HUD spec" →
  "Specified in character-hud.md §12".
- `interaction.md` §4.7 and §12 ("health UI spec", "UI spec"): point to
  `character-hud.md` §10.1–§10.3 and §7.1.
- `character-health.md` §15.5: healing cooldown start on opening another character's
  window is character-hud.md §7.1.

**Applied (2026-12-21, items/lights agent):**
- §13.6 status HUD (`crates/abyssal/src/view/status_hud.rs`, hooked into `view/hud.rs`):
  equipped (non-`Any` slot) items with a `StatusHUD` component are active with the wearer as
  reference; 0.5 s refresh of the characters in range (dead ones per `showdeadcharacters`);
  the line-of-sight test is done each frame against the frame's LOS segments (the original
  ray-casts at the refresh); overlay = `UIGlow` over the screen in `overlaycolor`; health
  block of the visible character closest to the mouse with the alpha fade: name colour per
  team, `Deceased` + cause of death, focused-character hints (`HealHint`, `GrabHint`;
  `PlayHint` and custom interaction texts are not added), `Unconscious`, `Stunned`, oxygen
  and bleeding lines, afflictions summed per prefab with the scanner threshold applied per
  affliction instance (reference: the threshold is checked on each instance before
  summing; poison/paralysis exemption for non-human, non-player-team characters). A
  character covered by a texts-on status HUD gets no §10.2 hover texts. Debug wiring keeps
  `wiring.md` §5.9 on for 0.5 s (electrician's goggles). Thermal overlay
  (2026-12-22): `StatusHud::sense_heat`, additive quads with the glow's own soft edge instead of the
  four-sample blur; afflictions with a thermal range too (§8.2).
  Plant info panel (`showplantinfo`, 2026-12-22): `view/plant_info.rs` and `hud/character/plant_info.rs`
  (`growables.md` §16).
- §13.8 equipped-item interfaces (`view/machines.rs` `equipped_frame`): one machine HUD
  per equipped item, built from the components with `drawhudwhenequipped` and a frame
  (sonar, terminal, custom interface, mini map), gated by alive / not incapacitated / not
  stunned; actions apply like a selected item's; frames block world input (`frames()`); a
  selected item shows through the selected path only. Not done: the forced flags for
  attachable holdables and name tags, `hudpriority`/`hudlayer` selection between
  equipped components, item catalog / link tool (H&H).