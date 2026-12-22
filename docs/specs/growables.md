# Growables and planters (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79. Describes gardening: seed items
with a `Growable` component, `Planter` items that hold them, planting, uprooting and
emptying, the growth tick, plant health, water, fertilizer, salinity and plant light, the
vine grid and how it grows, fruit and seed production, decay, oxygen, signals, the
planter panel and the botanist goggles' plant info panel, drawing of vines, saving and the
network messages. Written in our own words; no code copied.

Path abbreviations: `C/` = `Barotrauma/BarotraumaClient/ClientSource/`,
`S/` = `Barotrauma/BarotraumaShared/SharedSource/`, `V/` =
`Barotrauma/BarotraumaServer/ServerSource/`, `L/` = `Libraries/BarotraumaLibs/BarotraumaCore/`.

## Sources

- `S/Items/Components/Growable.cs` (component, produced items, vine tiles, sides, foliage
  configs, growth, health, products, saving, loading)
- `C/Items/Components/Growable.cs` (vine sprites, drawing, visual growth, client event
  read, debug vine editor), `V/Items/Components/Growable.cs` (variant counting, server event
  write, health event timer)
- `S/Items/Components/Planter.cs` (planter state, slots, planting/uprooting/emptying,
  growth tick, water/fertilizer/salinity, plant light, signals)
- `C/Items/Components/Planter.cs` (planter panel, meters, seed slot, drawing, draw size,
  client events, planter editor), `V/Items/Components/Planter.cs` (server events and reads)
- `S/Items/Components/Holdable/Pickable.cs` (timed pick base, picker id prefix)
- `S/Items/Components/Signal/LightComponent.cs` (`plantlight`, the plant light source set,
  light world position, emitting test)
- `C/Items/Components/StatusHUD.cs` (plant info panel of the botanist goggles)
- `S/Items/Components/Holdable/RepairTool.cs` (watering and fertilizing entry, bot gardening
  quirk), `S/Items/Components/ItemContainer.cs` (combine refusal, analytics hook),
  `S/Items/Components/Holdable/Holdable.cs` (no detaching with seeds),
  `S/GameSession/AutoItemPlacer.cs` (planters skipped), `S/Items/Item.cs` (planter list,
  in-water test), `C/Items/Inventory.cs` (drag-and-drop planting, tooltips),
  `C/Screens/SubEditorScreen.cs` (planter editor entry), `S/DebugConsole.cs`
  (`growthdelay`, `growfaster`, `setplanthealthvisible`, debug value sync),
  `S/Serialization/SerializableProperty/SerializableProperty.cs` (fast read of
  `PlantLightAmount`), `S/Enums.cs` (`OnProduceSpawned`), `L/Utils/MathUtils.cs`
  (`NearlyEqual`), `S/Networking/Primitives/Message/Message.cs` (ranged values)
- Install: `Content/Items/Gardening/growableplants.xml`, `gardeningtools.xml`,
  `plantproducts.xml`, `Content/Items/Materials/medmaterials.xml` (five growable
  materials), `Content/Items/Electricity/lights.xml` and other light items (`plantlight`),
  `DLC/Home & Harbor/Content/Items/GardeningItems.xml` (hydroponic planter, five plants),
  `DLC/Home & Harbor/Content/Items/Extensions/ItemExtensions.xml` (DLC resource generator
  extension on seeds), `Content/Texts/English/EnglishVanilla.xml` (text keys below)

Related specs: `interaction.md` (pick/select, required items), `inventory.md` §7 (timed
picks, `Pickable` network prefix §13.7), `inventory-hud.md` §8.5 (drag-and-drop onto
planters and the panel's seed slot), `item-containers.md` (the planter's container),
`holdable.md` and `inventory.md` §7.4 (placing/detaching planters), `repair-tool.md` §6.6
(watering cans and fertilizer), `status-effects.md` (action types, property effects),
`conditionals.md` §5.1 (`NearlyEqual`), `signals.md`, `power.md` §5.2 (has power),
`fire.md` §9.5 (fire damage rule), `hull-water.md` (hull oxygen), `game-loop.md` §3.3 (item
update order) and §3.7 (spawn queue), `machine-interfaces.md` §2 (item interface frames),
`character-hud.md` §10.4 (progress bars) and §13.6 (status HUD), `item-sprites.md`
(planter sprites and light sprites), `map-entity-prefabs.md` §4.8 (drawable components),
`world-rendering.md` §1.3 (sprite depth), `submarine-format.md` §3.3 and §8.3 (component
elements, upgrades), `save-format.md` §4.3 (value text), `sub-editor/03-properties.md` §7.6
(planter editor dialog), `sub-editor/06-saving.md` §5.7.1, `random.md` (streams),
`ai-human.md` §6.7 (plant uprooted reaction), `debug-console.md` (debug commands).

---

## 1. Terms

- **Seed**: an item with a `Growable` component (vanilla tag `seed`). Planted, it is kept
  inside the planter's container and *is* the plant; its component holds the plant's state.
- **Planter**: an item with a `Planter` component, an `ItemContainer` (one slot per plant
  slot) and, in vanilla, an attachable `Holdable`, a `Powered` component, a
  `LightComponent` (the lamp sprite) and a `ConnectionPanel`.
- **Placed**: the planter's holdable is attachable and attached (to the floor). Only placed
  planters can be planted into and grow plants.
- **Plant slot** *i*: an offset (pixels, from the planter's centre, Y up) and a size
  (integer; 1 = small planter). Slot *i* corresponds to container slot *i*.
- **Vine tile**: one cell of a plant's grid: a position relative to the plant slot (Y up,
  pixels, multiples of the tile size), a set of **connected sides** and a set of **blocked
  sides** (Top, Left, Bottom, Right; bit values 1, 2, 4, 8), a tile type (§7.5), a failed
  growth attempt counter, a flower and a leaf configuration (§7.6), and a visual growth
  step (§14.3). The plant's vine list keeps tiles in creation order; tile 0 is the
  **stem**.
- **Growth tick**: the planter's fixed-period update of its plants (§5).

## 2. Content

### 2.1 `<Growable>` attributes

Every property below is saved with the seed (column S = "saved"), so a saved seed keeps
the values it had when it was saved; prefab changes reach saved seeds only through
`<Upgrade>` elements (`submarine-format.md` §8.3; vanilla: snakeplant `OxygenPerVine` 500
at 1.15.19.0) or the "use prefab values" rule (`submarine-format.md` §3.3 step 9). Colours
use the colour syntax of `xml-reading.md` §4.5 (the defaults are written as 0–1 floats).

| Attribute | Default | S | Meaning |
|---|---|---|---|
| `growthinterval` | 10 | yes | seconds of optimal growth between vine growth steps (§7.1) |
| `productinterval` | 10 | yes | seconds between product/seed rolls (§8) |
| `health` | 100 | yes | current health, clamped to [0, max health] (§6.1) |
| `basehealth` | 100 | yes | max health with no vines |
| `healthpervine` | 12 | yes | max health added per vine |
| `optimalhealthrecovery` | 0.25 | yes | health per second regained while conditions are optimal |
| `salinityeffect` | −0.35 | yes | health per second at seawater salinity (scaled linearly) |
| `saltabsorption` | 0.005 | yes | salinity points removed per second while salinity > 0 |
| `toodrythreshold` / `drynessdamage` | 0.2 / 0.05 | yes | water fraction below which the plant loses health per second |
| `overwaterthreshold` / `overwaterdamage` | 1.0 / 0.05 | yes | water fraction above which … |
| `waterusedpervine` | 0.0015 | yes | water used per second per vine (at least one vine counted) |
| `underfertilizedthreshold` / `underfertilizeddamage` | 0.1 / 0.05 | yes | fertilizer fraction below which … |
| `overfertilizedthreshold` / `overfertilizeddamage` | 1.0 / 0.05 | yes | fertilizer fraction above which … |
| `fertilizerusedpervine` | 0.0008 | yes | fertilizer used per second per vine |
| `notenoughlightthreshold` / `notenoughlightdamage` | 0 / 0 | yes | plant light (0–100) below which … |
| `toomuchlightthreshold` / `toomuchlightdamage` | 100 / 0 | yes | plant light above which … |
| `oxygenpervine` | 15 | yes | hull oxygen per second per vine while alive (§11) |
| `firevulnerability` | 0 | yes | health lost per nearby fire every 10 s (§11) |
| `minimumplantersize` | 1 | yes | smallest slot size it can be planted in |
| `seedspawnchance` | 0.01 | yes | chance per product roll of dropping a copy of the seed |
| `productspawnchance` | 0.01 | yes | chance per product roll of dropping a product |
| `requiredvinepercentageforproducts` | 0.3 | yes | vine fraction needed before any product/seed roll |
| `linearproductandseedmultiplierbeforefullygrown` | 0,1 | yes | (x, y): chance multiplier lerped by vine fraction until fully grown |
| `mutationprobability` | 0.5 | yes | read and saved, never used |
| `maximumvines` | 32 | yes | vine count at which the plant is fully grown |
| `vinetilesize` | 32 | yes | grid spacing in pixels |
| `growthweights` | 1,1,1,1 | yes | relative weights of growing Top, Left, Bottom, Right (§7.3) |
| `flowerquantity` | 3 | yes | number of vine indices that get a flower |
| `leafprobability` | 0.33 | yes | chance of a leaf on a new vine |
| `vinescale` | 0.25 | yes | vine sprite scale |
| `baseflowerscale`, `baseleafscale` | 0.25, 0.5 | yes | flower/leaf base scales |
| `minflowerscale`, `maxflowerscale` | 0.5, 1.0 | yes | random flower scale range |
| `minleafscale`, `maxleafscale` | 0.5, 1.0 | yes | random leaf scale range |
| `minflowerrotation`, `maxflowerrotation` | 0, 360 | yes | random flower rotation range (degrees) |
| `minleafrotation`, `maxleafrotation` | 0, 360 | yes | random leaf rotation range (degrees) |
| `flowertint`, `leaftint`, `vinetint` | white | yes | colours |
| `deadtint` | 0.26,0.27,0.29,1 | yes | vine and leaf colour when decayed |
| `toodrycolor`, `overwateredcolor`, `underfertilizedcolor`, `overfertilizedcolor` | 1,1,0.88,1 / 1,0.65,0,1 / 0.56,0.93,0.56,1 / 0.55,0.27,0.07,1 | yes | status tints of the decay overlay (§14.2) |
| `drawoffset` | 0,0 | **no** | offset of the whole plant drawing |
| `grownplantname` | — | — | text tag of the grown plant's name; empty → the seed prefab's name |

**Legacy attributes**, read from the **prefab** element only (constructor), never from a
saved seed:
- `hardiness` > 0: dryness, overwater, underfertilized and overfertilized damage all :=
  hardiness; warning.
- `growthspeed` > 0: growth interval := 1 / growthspeed (all vanilla plants use this).
- `waterusedpersecond` > 0: warning; water used per vine := value × maximum vines.
- `productrate`, `seedrate`: if present, override product / seed spawn chance.

Load-time warnings (console warnings, the seed still loads): too-dry threshold > overwater
threshold; underfertilized threshold > overfertilized threshold; base health + health per
vine ≤ 0.

### 2.2 `<Growable>` children

- **`<ProducedItem>`** (any number, order kept): `identifier` (item prefab; unknown → no
  item is spawned when it is chosen), `probabilityatmincondition` (0), `probabilityatmaxcondition`
  (1), `fertilizerconsumedperfruiting` (0), deprecated `probability` (0: if > 0 while the
  two new values are still at their defaults 0 and 1, both become it; two H&H plants use
  it). Children:
  `<StatusEffect>` of type `OnProduceSpawned` only; other types → console error, effect
  skipped.
- **`<VineSprites>`** (one): `vineatlas`, `decayatlas` (texture paths, `%ModDir%` allowed,
  each optional) and children:
  - `<VineSprite type=… sourcerect=… origin=…>` (origin default 0.5,0.5, relative): the
    region of the vine atlas for a tile type (names of §7.5, parsed ignoring case; the
    legacy aliases `VerticalLane` = HorizontalLine and `HorizontalLane` = VerticalLine).
    Every tile type must have one (console error per missing type) unless maximum vines
    ≤ 1, where only `Stem` is needed. Two entries for the same type → load error (the
    original throws; Abyssal reports it and keeps the first).
  - `<FlowerSprite>` / `<LeafSprite>`: ordinary sprite elements (their count is the
    number of flower / leaf variants; extra attributes such as `scale` are ignored).
  Without a `<VineSprites>` element nothing is drawn for the plant (the original would
  fail when drawing; Abyssal draws nothing and warns once).
- `<Upgrade>`: generic component upgrade (`submarine-format.md` §8.3).

### 2.3 `<Planter>` attributes and children

The component is a `Pickable` (`inventory.md` §7.2): `pickingtime` (vanilla 5) is the time
of planting, uprooting and emptying. Its default allowed inventory slot is **none** (so the
planter item's slots come from its holdable only). Whatever the XML says for
`canbeselected` and `canbepicked`, both are switched at run time (§4.1).

| Attribute | Default | S | Meaning |
|---|---|---|---|
| `currentwater` | 0 | yes | water, clamped to [0, `maxwater`]; editable in the sub editor |
| `maxwater` | 100 | no | water capacity |
| `wateringwhenflooded` | 33 | no | water per second while the planter is in water |
| `fertilizer` | 0 | yes | clamped to [0, `fertilizercapacity`]; editable |
| `fertilizercapacity` | 100 | no | |
| `salinity` | 0 | yes | percent, clamped to [0, 3.5] (seawater = 3.5); a value falling from ≥ 0.05 to below 0.05 becomes exactly 0 |
| `saltabsorptionrate` | 0.025 | no | salinity per second while in water |
| `targetwaterlevel` | 50 | yes | percent, clamped to [0, 100]; only stored and synced, acted on by XML |
| `showtargetwaterlevel` | false | no | the panel shows the target slider (§15.2) |
| `waterabovetarget` | (computed) | no | read-only: water > target % × max water |
| `haslivingplant` | (computed) | no | read-only: some slot holds a growable that is not decayed and has health > 0 |

Children: `<PlantSlot slot=… offset=… size=…>` (slot index int 0, offset vector 0,0, size
int 1); `<SuitableSeed>` (related-item syntax: `items`/`identifiers`/tags; the seed must
match one); `<GuiFrame>` (the panel, `machine-interfaces.md` §2.1); `<StatusEffect>`
(item component effects). `<SuitableFertilizer>` in vanilla files is **not read**.

Load checks: the item must have an `ItemContainer`; its capacity must equal the number of
plant slots (console error otherwise; the planter keeps a seed array of the container's
capacity). Slot indices must be exactly 0…n−1 (the original fails on a gap when it looks
for a free slot; Abyssal reports a content error at load and ignores slots outside the
range).

### 2.4 Plant light on lights

`LightComponent` attribute `plantlight` (float, default 0, saved, negative → 0): amount of
plant light emitted (§10). Vanilla: grow light 100 (range 500), most lamps 10 (range 800),
plus one search light, one tool and four H&H decorative lights.

### 2.5 Vanilla content

Planters: `smallplanter` (slot 0 at (0, 32), size 1), `largeplanter` (size 2), H&H
`hydroponicplanter` (size 2, target slider, always-on water status effects §9.4); all with
`pickingtime` 5, a container of capacity 1 for `seed`-tagged items with max stack 1, a
10-unit power draw (H&H 50), connection panel outputs `water_%`, `fertilizer_%`,
`salinity`, `light`, `health_%` (H&H also input `set_target_water`), and a lamp light
sprite active while `HasLivingPlant` and voltage ≥ 0.5.

Plants (interval = 1 / `growthspeed`, seconds; light = not-enough / too-much thresholds;
F/L = flower quantity, flower sprites, leaf sprites):

| Seed | Vines | Tile | Interval | Min size | HP/vine | Product chance | O₂/vine | Salinity effect | Light | F / fs / ls | Products |
|---|---|---|---|---|---|---|---|---|---|---|---|
| creepingorangevineseed | 24 | 32 | 149.3 | 1 | 21 | 0.022 | 15 | −0.35 | 3 / – | 10/3/2 | creepingorange, badcreepingorange |
| tobaccovineseed | 48 | 32 | 149.3 | 1 | 10 | 0.0056 | 15 | −0.35 | 15 / – | 16/3/2 | tobaccobud |
| saltvineseed | 18 | 32 | 200 | 1 | 21 | 0.0056 | 15 | +0.1 | – | 8/3/2 | saltbulb |
| raptorbaneseed | 36 | 32 | 100 | 1 | 9 | 0.022 | 15 | 0 | – | 10/3/2 | raptorbane, badraptorbane |
| banana | 6 | 32 | 598.8 | 2 | 62 | 0.0056 | 15 | −0.35 | 15 / – | 4/3/2 | banana |
| fiberplant, elastinplant | 2 | 1 | 909.1 | 1 | 90 | 0.002 | 15 | 0 | – (elastin: – / 15) | 0/0/0 | itself |
| aquaticpoppy, yeastshroom, slimebacteria | 3 | 1 | 598.8 | 1 | 60 | 0.002 | 15 | 0 | – (yeast, slime: – / 5) | 0/0/0 | itself |
| H&H snakeplantseed | 12 | 2 | 200 | 1 | 50 | 0.0056 | 500 | −0.2 | 50 / – | 0/0/3 | snakeplantseed |
| H&H bladderkelp | 12 | 32 | 133.3 | 1 | 62 | 0.0056 | 1000 | 0 | 50 / – | 2/3/2 | bladderkelp |
| H&H molochbolete | 15 | 20 | 476.2 | 2 | 21 | 0.022 | 15 | 0 | – / 6 | 3/3/2 | molochbolete |
| H&H halophytegrainseed | 15 | 16 | 598.8 | 1 | 30 | 0.022 | 15 | 0 | 15 / – | 0/0/2 | halophytegrain |
| H&H greengraspseed | 15 | 16 | 13.2 | 1 | 30 | 0.022 | 15 | 0 | – | 0/0/2 | greengrasp |

All vanilla seed spawn chances are 0. `floodtolerance` on the salt vine is not a property
(ignored). The H&H DLC adds a `GrowableResourceGeneratorComponent` to seeds by tag
(`ItemExtensions.xml`); it belongs to the DLC spec (§24).

## 3. Planter state

- **Seed array**: one entry per container slot, each empty or the growable of the item in
  that slot. Refreshed on map load and in **every planter update** (§5 step 4): an item
  with a growable in slot *i* is recorded and its growable component is made **active**
  (so the seed item updates, `game-loop.md` §3.3); a slot that held a growable and is now
  empty marks that old growable **decayed** and inactive (a plant removed by any means
  dies). **[client]** Any change requests a refresh of the character HUD texts.
- **Plant midpoint**: the average of the positions of all vines of all plants (vine
  position + slot offset), a plant without vines counting its slot offset once; zero
  without plants. Recomputed on map load and whenever a plant gains vines. Used for plant
  light (§10).
- **Has power** = the planter item's plain `Powered` component (not a subclass) has
  voltage ≥ its minimum voltage (`power.md` §5.2); true when there is none.
- Planters are registered in a global planter list in creation order (used by watering,
  bots, debug commands). Planter items are skipped as targets of the initial item
  placement (`initial-supplies.md`). A planter's contents never transfer to another
  submarine on a sub switch. A planter holding any seed cannot be detached
  (`inventory.md` §7.4); outside the sub editor.

## 4. Planting, uprooting and emptying

### 4.1 Interaction flags and message

Every time the required-items check runs (`interaction.md` §3.8) and every planter
update: a **placed** planter can be selected (opens the panel, §15) and cannot be picked;
its message is `ItemMsgInspectPlant`; the check passes regardless of required items. A
planter that is not placed cannot be selected, can be picked, has an empty message, and
its check **fails** — so the planter component never acts on a loose planter (the
holdable picks it up). Picking the planter component itself always does nothing while it
can be selected.

Selecting a placed planter does not cancel its timed picks (planting continues with the
panel open).

### 4.2 Which item is planted

Candidate items, in order: an explicitly given item (a dragged seed), else the item
stashed by a drag-and-drop planting in progress, else the character's held items
(`inventory.md` order of the hands). For each candidate:
1. it must have a growable, the container must be able to take it (`item-containers.md`
   put rules) and it must match a `<SuitableSeed>`;
2. find the first slot *i* (ascending, within both the slot count and the seed array) that
   is **empty** and whose size ≥ the seed's minimum planter size → the candidate is
   suitable (planting, progress text `progressbar.planting`);
3. no such slot but some slot was empty → **[client builds, incl. single player]** return
   "unsuitable" with the error text `ItemMsgPlanterTooSmall` immediately (no further
   candidates); **[dedicated server]** continue with the next candidate;
4. no empty slot → next candidate.
No candidate → none.

(The client-only early stop means a client holding a too-large seed in the first hand and
a fitting one in the other sees the uproot action instead of planting; reproduce.)

### 4.3 Starting an action

All actions are timed picks of the planter component (`inventory.md` §7.2), at most one at
a time per item (any `Pickable` of the item running a pick blocks new ones), with a
progress bar text chosen first:

- **Uproot or plant** (uproot button, server event §20.2): the text is
  `progressbar.planting` if §4.2 finds a seed in the character's hands, else
  `progressbar.uprooting`; the pending action is "uproot or plant".
- **Plant a dragged seed** (`inventory-hud.md` §8.5: drop onto a focused placed planter in
  the world, or onto the panel's seed slot): refused unless placed and no pick runs; §4.2
  with the dragged item; unsuitable → **[client]** the error text (if any) as a red
  character message without sound, refused. Otherwise the dragged item is stashed;
  **[multiplayer client]** a `Plant` event naming the seed is sent (§20.2); then the timed
  pick starts as above. Returns success when the pick started or is timed (so the
  inventory plays `PickItem` and keeps the item from dropping).
- **Empty** (empty button, server event): text `progressbar.emptying`; pending action
  "empty".
- On a **multiplayer client** a timed pick never starts locally: the server starts it and
  reports the picker (§20.1).

### 4.4 Completion (on picked)

When the timed pick completes (`inventory.md` §7.2), with the picking character:

- Pending action **empty**: reset the pending action to "uproot or plant", then empty
  (§9.3).
- Otherwise run §4.2 (with the stash), then clear the stash.
  - **Nothing suitable** and a drag-and-drop was in progress: stop (the seed changed
    meanwhile); nothing happens.
  - **Nothing suitable** otherwise: **uproot**: if any plant is decayed or fully grown,
    only those qualify, else every plant does; the first qualifying slot in index order:
    apply the planter's `OnPicked` effects (with the character), and **[authority]**
    remove the seed item from the container and queue it for removal, clear the slot, and
    report "plant uprooted" (`ai-human.md` §6.7, offender = the character). Nothing is
    harvested: uprooting destroys the plant; products only come from §8. No plant → nothing.
  - **A seed**: apply the planter's `OnPicked` effects; **[authority]** put the seed into
    the container (automatic put with the character as user; the first free accepted slot,
    normally the slot §4.2 chose). Clients wait for the server's inventory state.
- **[client]** If the server reports completion of the local character's own pick, the
  client runs this completion locally too for its effects (§20.1); authority-only steps
  are skipped.

## 5. Growth tick (planter update)

Each update of a planter item (`game-loop.md` §3.3; the planter component is always
active), in this order:

1. The component's default update (its `OnActive` effects).
2. Plant light cache timer −= dt if positive (§10).
3. Interaction flags (§4.1).
4. **[server]** Planter network timer += dt.
5. Seed array refresh (§3).
6. Signals, if the item has a connection panel and has power (§12).
7. **Multiplayer clients stop here.**
8. If placed and the planter is **not in any inventory**: growth timer += dt.
9. Tick delay = 1 s (console `growthdelay` changes it; not synced), divided by the debug
   growth multiplier when set (`growfaster`, synced to clients). The growth timer is
   capped at 50 × tick delay.
10. While growth timer > tick delay (strictly): for each slot in index order holding a
    plant, run the plant's growth tick (§6.2) with that slot and tick duration = tick
    delay; growth timer −= tick delay.
11. If the planter is in water and placed: water += watering-when-flooded × dt; salinity +=
    salt absorption rate × dt. "In water" = the item is outside every hull, or its hull has
    water and the item's position is below the hull's water surface.
12. **[server]** Network update when due (§20.1).

The growth tick therefore runs at a fixed 1 s rhythm in game time, independent of the
frame rate; a paused planter (picked up) keeps its timer.

## 6. Plant health

### 6.1 Maximum health

Max health = max(base health + health per vine × vine count, 10). Recomputed whenever the
vine count changes, on load (before the saved health is applied) and on a full-health
reset: if the previous max was > 0, health is scaled by new max / old max (so the health
**fraction** is kept); otherwise health := new max. Health is clamped to [0, max] by every
write. A new seed therefore starts at full health (base health).

### 6.2 Growth tick of one plant

With planter P, slot S and duration t:

1. Decayed → nothing (no growth, no water or fertilizer use).
2. **Salinity**: if P's salinity > 0: health += salinity effect × (salinity / 3.5) × t
   (positive effects heal), then P's salinity −= salt absorption × t.
3. **Water**: fraction w = water / max water. w < too-dry → health −= dryness damage × t;
   else w > overwater → health −= overwater damage × t.
4. **Fertilizer**: fraction f = fertilizer / capacity. f < underfertilized → −=
   underfertilized damage × t; else f > overfertilized → −= overfertilized damage × t.
5. **Light**: L = P's plant light (§10). L < not-enough → −= not-enough damage × t; else
   L > too-much → −= too-much damage × t.
6. **Optimal conditions** (§6.3) → health += optimal recovery × t.
7. If health > 0:
   - products (§8) if the plant can produce (not decayed, not removed, vine fraction ≥
     required percentage);
   - vine growth (§7.1) if not decayed, not removed and conditions are optimal;
   - **[server]** health event timer (§20.1).
8. State check (§6.4). **[client, incl. single player]** decay overlay colour (§14.2).
9. Consumption: water −= water per vine × max(vines, 1) × t; fertilizer −= fertilizer per
   vine × vines × t (both clamped at 0 by the planter's setters). Done last so a plant that
   needs a full planter can still reach its thresholds.

### 6.3 Optimal conditions

All of the following, each check skipped when its damage is ≤ 0: water fraction ≥ too-dry
threshold; water fraction ≤ overwater threshold; fertilizer fraction ≥ underfertilized
threshold; fertilizer fraction ≤ overfertilized threshold; plant light ≥ not-enough
threshold; plant light ≤ too-much threshold. Plus: salinity is 0 or the salinity effect is
≥ 0. False when there is no planter.

### 6.4 State check (decay, fully grown)

Run after every growth tick, every seed item update and every broken-item update of a not
yet decayed seed:
1. Already decayed → stop.
2. Health ≤ 0 → **decayed** (permanent). **[client]** every vine gets a decay delay drawn
   from [0, 30) s (§21). **[server]** a health event. Analytics hook.
3. Vine count ≥ maximum and not yet fully grown → **fully grown** (not saved; recomputed by
   this check after loading). **[server]** a health event.
4. The seed item is inside a character inventory (extracted somehow) → decayed.
   **[server]** a health event.

### 6.5 Seed item update

While its growable is active (in a planter), the seed item's component update: default
update (`OnActive` effects); oxygen (§11); fire check (§11); **[client]** visual growth of
each vine (§14.3); state check (§6.4).

## 7. Vines

### 7.1 Growth step timing

During growth ticks with optimal conditions (§6.2 step 7), and while not fully grown, the
plant's growth seconds += t; when they exceed the growth interval (divided by the debug
growth multiplier when set) they reset to 0 and the plant grows **one step**. Growth
seconds are not saved.

### 7.2 One growth step

Until the step is done, the plant is fully grown, or the vine count reaches the maximum:
- no vines → add the **stem**: position (0, 0), type Stem, Bottom, Left and Right blocked;
- otherwise try to branch (§7.3).
If the vine count changed: (only for the "grow N steps immediately" entry of §24: the new
vines start at growth step 2, §14.3), max health is recomputed (§6.1), the planter's plant midpoint is
recomputed (§3), **[server]** vine events are sent (§20.1), **[client]** the planter's
cached draw size is reset (§14.4).

### 7.3 Branching (one pass)

Over a snapshot of the vine list (vines added during the pass are not visited, but they do
count in the checks below):
1. Stop when the vine count reached the maximum.
2. Skip this vine if its failed attempts > 8 or all four sides are connected or blocked.
3. Draw an integer in [0, n) where n = number of vines (current list, new ones included)
   that still have a free side; skip this vine unless it is 0. (On average one vine
   branches per pass.)
4. **Side**: the free sides (neither connected nor blocked), in the order Top, Left,
   Bottom, Right, are chosen by weight with the growth weights (x = Top, y = Left,
   z = Bottom, w = Right) (`random.md` §3.5, unsynced). If every free side has weight 0,
   the weighted choice returns the first one (see step 5).
5. If the growth weights are not exactly (1,1,1,1) and the chosen side's weight is nearly
   0 (`NearlyEqual`): failed attempts + 1, skip.
6. New position = the vine's position + one tile in that direction (Top = +Y). Its
   rectangle: tile-sized, centred on the position.
7. **Collision** (only when half the tile size ≥ the slot's vertical inset, where inset =
   floor(planter rect height / 2) − slot offset Y; in vanilla always): the new tile
   collides if an existing vine's rectangle contains it entirely (same cell), or its world
   rectangle (planter world position + slot offset + tile rectangle, as integers)
   intersects the planter item's world rectangle, or any of its four edges, cast as rays
   in simulation units, hits a body (`repair-tool.md` §5.1 rules) of category wall,
   character, item or level whose fixture is not a hull and collides with items. Collision
   → the side becomes **blocked** on this vine, failed attempts + 1, skip.
8. **Flower**: if the new vine's index (the current vine count) is one of the plant's
   flower tiles (§7.6) → a random flower configuration; else none.
9. **Leaf**: draw r in [0, 1); if leaf probability ≥ r and there are leaf variants → a
   random leaf configuration; else none.
10. Create the tile (type cross junction for now) and link it with every existing vine
    exactly one tile away horizontally or vertically (not diagonally): let *c* be the side
    of the existing vine facing the new one and *o* its opposite:
    - the existing vine has *c* blocked → the new vine gets *o* blocked;
    - else if the existing vine is not the parent → both block (existing *c*, new *o*);
    - else (the parent) → both connect (parent *c*, new *o*).
11. Append the vine; recompute every vine's type (§7.5).

A failed attempt does not end the pass; the next vines in the snapshot still try.

### 7.4 Coordinates

Vine positions are relative to the slot, in pixels, Y up; neighbours are exactly one tile
size apart. With tiny tiles (vanilla 1 or 2 px) the plant is effectively one point and the
vines overlap.

### 7.5 Tile types

A non-stem vine's type is the bit set of its **connected** sides: the names are
CrossJunction (all four), HorizontalLine (Left + Right), VerticalLine (Top + Bottom),
TurnTopRight, TurnTopLeft, TurnBottomLeft, TurnBottomRight (two adjacent sides),
TSectionTop (Top + Left + Right), TSectionLeft (Top + Left + Bottom), TSectionBottom
(Left + Bottom + Right), TSectionRight (Top + Bottom + Right), StumpTop / StumpLeft /
StumpBottom / StumpRight (only that side connected; a vine that grew upward from its
parent is a StumpBottom). The stem keeps type Stem (value 0) whatever its connections.
Numeric values (saved and sent) are the bit sets (Top 1, Left 2, Bottom 4, Right 8; Stem
0).

### 7.6 Flower tiles and foliage

- **Flower tiles**: a list of `flowerquantity` distinct vine indices drawn without
  replacement from 0 … maximum vines − 2 (each draw: an index into the remaining pool).
  Generated when a seed item is created (not loaded) — and again after loading if the
  saved list is empty or all zeros. Index 0 is the stem (never gets a flower) and the last
  vine index can never be drawn. A flower quantity larger than maximum vines − 1 runs out
  of pool entries: the original fails; Abyssal clamps the quantity to the pool size and
  warns (decision §D2).
- **Foliage configuration**: variant (−1 = none), rotation (degrees), scale. Random
  configuration for *n* variants and ranges: variant = integer in [0, n) (0 when n = 0),
  then scale in [min, max), then rotation in [min, max) (three draws in this order).

## 8. Products and seeds

During growth ticks while health > 0 and the plant can produce (§6.2 step 7):

1. Product seconds += t; while they are ≤ the product interval (divided by the debug
   multiplier) stop; else reset to 0.
2. Multiplier m: 0 if the plant cannot produce at its vine fraction; 1 if fully grown or
   the fraction ≥ 1; else lerp(x, y, fraction) of
   `linearproductandseedmultiplierbeforefullygrown` (default: the fraction). m nearly 0 →
   stop (no draws).
3. Candidate vines = all non-stem vines (list order).
4. Draw a in [0, 1): product roll = a < product chance × m and candidates exist. Draw b in
   [0, 1): seed roll = b < seed chance × m and candidates exist. (Both draws always
   happen.)
5. Neither → stop. Else pick one candidate vine uniformly (one draw); spawn position =
   planter world position + slot offset + vine position.
6. Product roll and at least one produced item: choose among the produced items by
   weight lerp(probability at min condition, probability at max condition, health / max
   health) (`random.md` §3.5, list order, no sorting). Spawn the chosen one (step 8) and
   stop — the seed roll is ignored. (All weights zero → the first one.)
7. Otherwise, seed roll → spawn a copy of the seed's own prefab (no status effects).
8. **Spawning**: an unknown prefab spawns nothing (and consumes nothing). Else P's
   fertilizer −= fertilizer consumed per fruiting (if > 0); analytics hook; the item goes
   into the spawn queue (`game-loop.md` §3.7) at the position, not in any inventory. When
   it spawns it copies the seed item's stealing and outpost-origin flags (allow stealing,
   original location seed, spawned in a non-player outpost/sub, allow selling in the
   current outpost), then each `<ProducedItem>` status effect of type `OnProduceSpawned`
   is applied to it, then its own `OnProduceSpawned` effects (`status-effects.md` §3.2;
   both as network events). Products fall from the vine under physics.

## 9. Water, fertilizer, salinity

### 9.1 Watering and fertilizing tools

Selection of planters hit by a watering can or fertilizer spray: `repair-tool.md` §6.6.
Per hit, per frame (dt):
- **Water**: remaining salt = salinity × water (before); water += amount × dt (clamped).
  If salinity > 0, the planter is not in water and the water actually rose: salinity :=
  remaining salt / new water (fresh water dilutes). **[client]** progress bar (§17).
- **Fertilizer**: fertilizer += amount × dt (clamped). **[client]** progress bar.

### 9.2 Flooding

§5 step 11: in water, water rises by 33/s (vanilla) and salinity by 0.025/s up to 3.5.

### 9.3 Emptying

If water, fertilizer or salinity is > 0 ("something to empty"), the planter's `OnPicked`
effects are applied (with the character). **[multiplayer client]** stop here (the server
resets and syncs). Otherwise water, fertilizer and salinity := 0; if there was something
to empty and any slot holds a plant, report "plant uprooted" (`ai-human.md` §6.7) — dumping
someone's plant's water counts as an offence. **[server]** immediate planter event. Plants
and seeds stay.

### 9.4 XML-driven water (H&H hydroponic planter)

Its planter element carries two item effects of type `Always` (applied every item update,
`status-effects.md` §3.2, additive × dt): `currentwater` +1 per second, and −2 per second
while `waterabovetarget` is true and the planter's `Powered` voltage ≥ 0.5. Net: water
fills at 1/s and, when powered, settles at the target level. The engine itself never acts
on the target level.

## 10. Plant light

Plant light of a planter (0–100), cached:
- Read when: a growth tick evaluates light (the damage check and each optimal-conditions
  check), the signal output runs, a UI shows it, or a conditional reads `PlantLightAmount`
  (a special fast-path property, not a saved one). Only the first read after the cache
  expired recomputes.
- If the cache timer is > 0 and the planter's hull is the same as at the last
  computation, the cached value is returned. Otherwise it is recomputed, the timer is set
  to a random value in [1.5, 2.5) s (unsynced, one draw) and the hull remembered.
- **Computation**: no hull → 0. Otherwise from the planter's world position + plant
  midpoint (§3): for every light in the global set of plant light sources (a light joins
  the set when its `plantlight` becomes > 0 and leaves it when it becomes 0 or the
  component is removed):
  1. skip unless it is emitting (plant light > 0, on, current brightness > 0 — brightness
     as the light update computes it from power and flicker, `world-rendering.md` §4) and
     its item is in the **same submarine** as the planter (both outside counts as same);
  2. d = distance from the midpoint to the light's world position (item world position +
     light offset, mirrored by the item's flips, not rotated); d > light range → skip;
  3. line of sight from the midpoint to the light (a visibility ray in the planter's
     simulation frame, `ai-pathfinding.md` §6.4 step 3 filter): blocked → skip;
  4. total += plant light × (1 − d / range); once total ≥ 100, return 100 (release builds
     stop early).
  Result clamped to [0, 100].
- The original iterates the light set in hash-set order (unspecified); only float
  rounding of the sum can differ. Abyssal iterates in entity creation order.

## 11. Oxygen and fire

- **Oxygen**: each seed item update while health > 0 and oxygen per vine > 0 and the seed
  item has a hull: hull oxygen += oxygen per vine × vine count × dt (`hull-water.md`).
  Decay is not checked, only health. Runs on clients too (hull state is server-corrected).
- **Fire** (`fire.md` §9.5): while not decayed, the item has a hull and fire vulnerability
  > 0: a cooldown counts down by dt; at ≤ 0, for every fire of the hull whose damage range
  contains the seed item's world position, health −= fire vulnerability, and the cooldown
  := 10 s. Vanilla plants have no fire vulnerability.

## 12. Signals

If the planter has a connection panel and has power, every planter update sends on the
outputs (cached strings, rebuilt only when the rounded value changes; rounding is .NET
half-to-even):
- `water_%`: round(water fraction × 100) as an integer;
- `fertilizer_%`: same for fertilizer;
- `salinity`: round(salinity × 100) / 100 formatted with two decimals (`0.00`, invariant);
- `light`: round(plant light) (reads the light, §10);
- `health_%`: round(lowest health / max health among the planter's plants × 100); **100
  when there is no plant** (so wired alarms stay quiet).

Input `set_target_water` (non-power connections; **[authority]** only): the signal value
parsed as an invariant float (any number style); valid (finite) → target water level
(clamped 0–100). Not synced immediately; the periodic update carries it (§20.1).

## 13. Status effects and conditionals

- **`OnPicked`** on the planter: when planting, uprooting and emptying (with something to
  empty) complete (§4.4, §9.3). No vanilla planter has OnPicked effects.
- **`OnProduceSpawned`**: §8 step 8. No vanilla content uses it.
- Planter **`Always`**/other item effects: ordinary item effects (§9.4).
- Readable properties for conditionals and property effects: planter `currentwater`,
  `fertilizer`, `salinity`, `targetwaterlevel`, `waterabovetarget`, `haslivingplant`,
  `plantlightamount` (computed, §10), `maxwater`, `fertilizercapacity`; growable
  properties of §2.1 (writable by effects; `health` clamped). Vanilla uses
  `HasLivingPlant` and `WaterAboveTarget` (`item-sprites.md`: lamp sprites).

## 14. Drawing

### 14.1 Where

The planter is a drawable component (`map-entity-prefabs.md` §4.8, item depth *d*): for
each slot in index order holding a plant, the plant draws with offset = slot offset +
its draw offset, positions relative to the planter's **draw** position. Drawn wherever the
planter item is drawn (also loose or held; the sub editor too).

### 14.2 One vine

Per vine in list order, with a per-vine depth bias b = −0.0001 × (index + 1) (newer vines
in front): draw position = planter draw position + offset + vine position, Y flipped to
screen. Scale s = vine scale × vine step (§14.3). Sprite batch depths (larger = further
back, `world-rendering.md` §1.3):
1. **Vine**: if the vine atlas is loaded: the atlas region of the tile type at draw
   position + the vine's growth offset (§14.3), colour = dead tint if decayed else vine
   tint, origin = region size × origin, rotation 0, scale s, depth d + 0.04 + b.
2. **Decay overlay**: if the decay atlas is loaded: the same region of the decay atlas at
   the draw position (no growth offset), colour = the plant's **health colour**, scale s,
   depth d + 0.02 + b. Health colour (recomputed after each growth tick and each client
   event): status = white; water below too-dry → too-dry colour, above overwater →
   overwatered colour; then fertilizer below / above its thresholds → its colour, mixed
   50/50 with the water colour when one was set; health colour = lerp(white, status,
   1 − health / max health). (Before the first computation the overlay is transparent.)
3. **Flower**: if the flower variant ≥ 0, not decayed and the plant has flower sprites:
   flower sprite of that variant, flower tint, sprite origin, scale base flower scale ×
   config scale × flower step, rotation = config rotation (radians), depth d + 0.01 + b.
4. **Leaf**: if the leaf variant ≥ 0 and the plant has leaf sprites: leaf sprite, colour
   dead tint if decayed else leaf tint, scale base leaf scale × config scale × **flower
   step**, rotation, depth d + 0.03 + b.
A variant beyond the plant's sprite count or a tile type without a sprite is skipped
(the original fails). Debug draw only: failed collision rectangles (red).

### 14.3 Visual growth and decay [client, incl. single player]

Each vine has a growth step g (0 → 2): vine step = min(g², 1); while g > 1, flower step =
min((g − 1)², 1) (otherwise the flower step keeps its last value). Each seed update:
- decayed and g > 1: count down the vine's decay delay; when it is ≤ 0, g −= 0.25 × dt
  (flowers and leaves shrink back; the vine stays);
- stop if g ≥ 2 or decayed;
- g += dt / max(growth interval (debug-modified), 1);
- while g < 1, the **growth offset** pushes the vine towards the side it grows from so
  it appears to extend out of its parent: with r = half the tile rect width and
  e = r × vine step − r (≤ 0): StumpLeft → offset x = e; StumpRight → x = −e; StumpTop →
  y = e; Stem and StumpBottom → y = −e (screen Y down); other types → no offset. From
  g ≥ 1 the offset is zero.
New vines start at g = 0 (loaded ones at their saved step; vines grown "immediately" at 2).
Dedicated servers do no visual growth.

### 14.4 Draw size

The planter's draw size (for visibility, `item-sprites.md` §7) is zero without plants;
otherwise twice the largest distance, per axis, from the planter's draw position to the
union of the vine rectangles moved by slot offset and planter position, where each vine
rectangle extends **upwards** from its centre + half a tile (the original's Y-flip slip:
it covers [y + s/2, y + 3s/2] instead of [y − s/2, y + s/2]; reproduce, culling only). The
item's cached extents are reset whenever a plant gains vines on the client.

## 15. Planter panel

### 15.1 Frame and layout

Only for planters with a `<GuiFrame>` (vanilla: relative size 0.2 × 0.455, min 450 × 341,
anchored centre-left, offset (0.05, −0.05), style `ItemUI`; `machine-interfaces.md` §2).
Opened by selecting a placed planter. Inside (sizes relative):
- a padded frame 0.85 × 0.825, centred, offset (0, 0.01), style-less, holding a vertical
  layout group (stretch, relative spacing 0.04):
  1. **Name row** (1, 0.24), horizontal, centre-left: the **seed slot** (0.25, custom
     drawn, focusable, §15.3) and the **plant name text** (0.75, normal font, wrapped,
     centre-left);
  2. spacer (1, 0.018);
  3. **Meters** (1, 0.35), vertical, stretch, spacing 0.03: three rows (1, 0.3),
     horizontal, centre-left, spacing 0.02: label (0.3, small font, right-aligned:
     `planter.info.water`, `planter.info.fertilizer`, `planter.info.salinity`) and a
     meter (0.5: an image without sprite tinted dark grey holding a progress bar filling
     it, `gui-layout.md` §10.11);
  4. **Target slider row** (only with `showtargetwaterlevel`): (1, 0.12), horizontal,
     centre-left, spacing 0.02: label `hydroponic.waterlevel` (0.3, small, right), slider
     (0.5 × 0.9, bar size 0.1, style `DeviceSliderSeeThrough`), value label (0.16, small,
     left) "N %" (rounded; the slider's value while it is dragged, else the target);
  5. spacer (1, 0.018);
  6. **Light text** (1, 0.15), small font, wrapped, centred;
  7. **Health text** (1, 0.3), same;
  8. **Power hint** (1, 0.25), small, wrapped, centred: `planter.powerhint`;
  9. spacer (1, 0.05);
  10. **Buttons** (1, 0.28), vertical, centred, stretch, spacing 0.12: **Uproot** (0.6 ×
      0.5, `GUIButtonSmall`, `planter.uproot`, tooltip `planter.uproot.tooltip`) and
      **Empty** (same, `planter.makeempty`, tooltip `planter.makeempty.tooltip`); each
      with a hidden "forbidden" icon: the left-hand inventory slot icon, red (hover: red
      halfway to white), size 1.5 × the button height (smallest basis), anchored
      centre-left, x offset −15 × scale, tooltip `planter.uproot.forbidden`.
- The panel is rebuilt on resolution changes and gets a drag handle like other item
  interfaces (`machine-interfaces.md` §2.2).

### 15.2 Behaviour (each HUD update while open)

"The plant" = the first non-empty slot's growable.
- Light and health texts visible only with a plant; power hint visible only without
  power; Uproot visible only with a plant, enabled only when no pick runs; both forbidden
  icons visible when there is a plant and the planter item is illegitimate (stealing
  rules, `ai-human.md` §6.7). Empty is always visible, enabled when there is something to
  empty and no pick runs.
- **Plant name text**: no plant → `planter.emptyseedslot.tooltip` (normal colour).
  Otherwise the phase text with `[plantname]` = the grown plant name: decayed →
  `planter.plant.phase.decayed` (dark colour); fully grown → `…fullygrown`; ≤ 1 vine →
  `…budding`; vine fraction < 0.33 → `…earlygrowing`; < 0.67 → `…midgrowing`; else
  `…almostgrown`.
- **Meters**: fill = water / max water (0 if max ≤ 0), fertilizer / capacity, salinity /
  3.5. Colours without a plant: water light blue, fertilizer light green, salinity dark
  grey below 0.1 else light blue. With a plant: water red below too-dry, orange above
  overwater, else light blue; fertilizer red / orange / light green likewise; salinity
  dark grey below 0.1, else light green if the current salinity effect is positive, light
  blue if exactly 0, red if negative.
- **Light text** (plant not decayed): not-enough damage ≠ 0 and light below its threshold
  → `planter.light.notenough` (orange); too-much likewise → `planter.light.toomuch`
  (orange); else `planter.light.neutral` (normal). Decayed → empty.
- **Health text**: health index from health % h and optimal conditions o: h > 80 →
  excellent, > 60 good, > 40 poor, > 20 critical, else dying; each `.improving` when o,
  `.deteriorating` otherwise (`planter.plant.health.<level>.<trend>`). When the index
  differs from the remembered one, an **evaluation** starts (if none runs): for 5 s the
  text is `planter.plant.evaluating` (bright colour), then the remembered index := the
  index at that moment. The remembered index is −1 initially and whenever the planter has
  no plant (so the first look at a plant shows "evaluating" for 5 s). Decayed (not
  evaluating) → the decayed phase text in red. Otherwise the **current** index's text,
  orange if h < 50 or not optimal, else normal.
- **Uproot** click (controlled character present): start "uproot or plant" locally
  (§4.3; a no-op on multiplayer clients) and send an `Uproot` event. **Empty** click:
  start emptying and send an `Empty` event (client events exist only in multiplayer).
- **Target slider**: dragging changes only the label; on release the target := slider ×
  100, **[client]** the correction timer := 1 s (§20.1), and in multiplayer a `Settings`
  event is sent. The slider follows server updates unless it is being dragged.

### 15.3 Seed slot

Drawn in the largest square of the cell, right-aligned and vertically centred: the small
inventory slot sprite scaled to the square; with a plant, its seed item's icon (override
inventory sprite, else the prefab's inventory icon, else its sprite; sprite colour for
the sprite, inventory icon colour otherwise) centred, scaled to fit the square minus 8 ×
scale; tooltip = the seed item's description. Without a plant: tooltip
`planter.emptyseedslot.tooltip`, and while an item that can be planted here is dragged
over the square, the `UIGlow` style is drawn over it in green. Dropping on it plants
(`inventory-hud.md` §8.5).

## 16. Plant info panel (botanist goggles)

A `StatusHUD` with `showplantinfo` (`character-hud.md` §13.6), each HUD update of the
wearer:
- If a panel exists, the mouse is on it and a planter was focused before → keep it (rebuild
  if needed). Else if the focused item — or else the selected item — has a planter **with
  power** → show its panel. Else no panel. Rebuilt when the planter or its plant count
  changes. Drawn (added to the GUI) only while no item is selected or the selected item is
  a planter.
- Placement: pivot centre-right at (0.95 × screen width, 0.5 × screen height).
- Frame: style `GUIFrameListBox`, width 400 × scale (no plant in **slot 0**) or 700 × scale
  (the panel looks only at slot 0), a horizontal group 0.9 × 0.8 centred (stretch, spacing
  0 or 30 × scale), a left and a right column (0.5 each; right 0 without plant), column
  spacing 15 × scale, rows 20 × scale. The panel's height grows to fit both columns
  (recomputed when rows appear or disappear).
- **Left column meters** (label left, value right, bar with 2-px threshold markers in light
  grey, red when crossed): water (`planter.info.water`, value "x.x%" of the fraction,
  markers at too-dry / overwater), fertilizer (markers at its thresholds), salinity (value
  = salinity itself "x.x%", bar = salinity / 3.5, colour light sea green, no markers),
  light (only when the planter has a hull; value "x.x%", bar / 100, red when outside the
  plant's light thresholds else light yellow, markers at thresholds / 100), and with a
  plant: health (`planter.info.health`, centre text "health / max" rounded to 1 decimal,
  value %, colour gradient dark red → red → orange → yellow → green by fraction) and
  status (`planter.info.status`: `…status.decayed`, `…status.fullygrown`,
  `…status.notgrowing` (not optimal) or `…status.growing`).
- **Right column** (with a plant): the plant name (green, normal font); a total row (label
  `planter.info.gaininghealth` / `planter.info.losinghealth` by the sign of the sum of the
  active effect rows, value `planter.info.healthchange` with `[amount]` = that sum rounded
  to 2 decimals, background green or red × 0.7); then effect rows ("   - " + text, value
  `planter.info.healthchange`, green on green × 0.5 background for gains, red on red × 0.5
  for losses), each visible only while active: salinity bonus / damage (only created when
  the salinity effect was non-zero at build time, and frozen at that value), underfertilized,
  overfertilized, too dry, overwatered, not enough light, too much light (each with its
  damage negated, active under its threshold condition and non-zero damage), optimal
  (+ optimal recovery, active while optimal); then `planter.info.production`,
  `planter.info.oxygengenerated` (vines × oxygen per vine, 2 decimals),
  `planter.info.produceditems` and one "    - <name>" row per produced item, and
  `planter.info.productionrate` with `planter.info.productionrate.value` `[amount]` =
  product chance × multiplier ÷ product interval × 3600 (per hour, 2 decimals; 0 without
  produced items).

## 17. HUD bits owned elsewhere

- Watering/fertilizing progress bars: linked to the planter, at its draw position + (10 ×
  GUI scale, 0) + slot offset (one request per slot per frame; the last slot wins), value =
  water fraction (blue → blue, `progressbar.watering`) or fertilizer fraction (saddle brown,
  `progressbar.fertilizing`), size 100 × 20 (`character-hud.md` §10.4).
- Timed pick progress bars with the planter's texts: `inventory.md` §7.2 /
  `interaction.md` §11.2.
- Drag tooltips (`PlantItemIn` with `[seedname]`, `[plantername]`; red `DropItem` when it
  cannot be planted) and the drop handling: `inventory-hud.md` §8.4–§8.5. The inventory
  treats "only a planter panel open" specially (`inventory-hud.md`).
- Crew command "gardening" on a planter (bots water, fertilize, uproot): AI specs
  (`ai-human.md`, `ai-objectives.md`).

## 18. Sub editor

- Opening a planter in the editor opens the **planter editor** (`sub-editor/03-properties.md`
  §7.6). Its Apply grows each chosen seed to completion with this spec's rules: stem,
  then branching passes (§7.3, unsynced random, no growth interval, no conditions) until
  the maximum vine count or no vine can grow; fully grown unless decayed; every vine at
  growth step 2; full health (§6.1).
- `currentwater` and `fertilizer` are editable properties.
- Saving: §19.

## 19. Saving and loading

### 19.1 Seed (`<Growable>` component element)

After the generic property block (all §2.1 properties marked saved; `sub-editor/06-saving.md`
§5.7.1), attributes `flowertiles` (the indices joined by `,`) and `decayed` (X bool), then
one `<Vine>` child per vine in list order with attributes `sides` (int), `blockedsides`
(int), `pos` (vector "x,y", S floats), `tile` (int type), `failedattempts` (int),
`growthscale` (X float) and children `<FlowerConfig>` and `<LeafConfig>`, each with
`variant` (int), `rotation` (X float, degrees), `scale` (X float). Value text:
`save-format.md` §4.3.

`growthscale` written: single player and clients (anything with a client build) write the
vine's current growth step; a **dedicated server** writes 1 for a decayed plant and 2
otherwise (so after a reload server-saved vines appear fully grown, decayed ones without
flowers or leaves).

Fully grown, growth/product seconds, decay delays, health colour and the fire cooldown are
not saved.

### 19.2 Loading a seed

1. Read the `<Vine>` children (name ignoring case) in order: type (default 0), position
   (0,0), sides, blocked sides, failed attempts (0), growth step (default 0 → vine and
   flower steps follow, §14.3). Foliage: if the vine has the legacy integer attributes
   `flowerconfig` **and** `leafconfig`, each decodes as variant = (low 4 bits) − 1, scale =
   (bits 4–7) / 10, rotation = (bits 8–11) / 10 × 2π radians, converted to degrees;
   otherwise the `<FlowerConfig>` / `<LeafConfig>` children (missing → variant −1,
   rotation 0, scale 1; missing attributes default the same).
2. Recompute max health (§6.1).
3. Apply the saved properties (health now clamps to the right max).
4. `flowertiles` (integer list, default empty), `decayed` (bool, default false).
5. After loading, an empty or all-zero flower tile list is regenerated (§7.6).

### 19.3 Planter

Saved properties: `currentwater`, `fertilizer`, `salinity`, `targetwaterlevel` (plus the
pickable/component generic ones). The seeds are ordinary contained items
(`item-containers.md`). The seed array is rebuilt at map load from the container (§3).

### 19.4 Round trip

Abyssal reads and writes these exactly as above and keeps unknown attributes and children
of `<Growable>`, `<Vine>`, `<FlowerConfig>`, `<LeafConfig>` (AGENTS.md §5.1). An Abyssal
**server** writes growth scales the dedicated server way; a listen server / single player
the client way.

## 20. Network

Bit layout conventions (ranged integers, ranged floats without clamping): `inventory.md`
§13, `decals.md` §10.2. Outer entity-event framing: networking spec.

### 20.1 Server → client

**Growable event** (component event of the seed item):
1. health: ranged float over [0, max health] (the server's current max), 8 bits;
2. offset: ranged integer over [−1, maximum vines]; −1 = health only (end);
3. otherwise: count = min(vines − offset, 32) as a ranged integer over [0, 32]; a bool
   "grow immediately"; then per vine from the offset: type (ranged integer 0–15), flower
   config, leaf config, x and y as **one byte each**.
   - Foliage config: variant (ranged integer −1…15), rotation (clamped to the plant's
     min/max rotation, then a ranged float over that range, 8 bits), scale (ranged float
     over [0, 2], 8 bits; not clamped).
   - Position bytes: the position divided by **32** (the default tile size, not the plant's
     tile size), truncated toward zero to an integer, low 8 bits. The client reads them as
     signed bytes × 32. Plants with other tile sizes (vanilla 1, 2, 16, 20) therefore arrive
     with wrong positions on clients (reproduce; byte parity). A rotation range of zero
     width encodes 0.
When sent: whenever the vine count changes, one event per 32-vine chunk (offsets 0, 32, …;
all vines are re-sent, the vine data is read when the event is written); on a decay, a
fully-grown or in-inventory transition (health only); and during growth ticks with health
> 0 every third tick (a timer advanced by the tick duration after a "> 1 s" test: send and
reset when above, else advance).

**Client reads**: health (with the client's current max health, before this event's vines
— the max-health rescale in step 4 corrects it), then the chunk: for each vine, an index
beyond the client's list → append (at growth step 2 when "grow immediately", else 0); an
existing index → replace the tile but keep its growth step. Then recompute max health
(§6.1, rescaling health), the health colour, and reset the planter's draw size. Decay and
full growth are derived on the client by its own state check from the synced health and
vine count; the decay flag is not sent. A server health below 1/255 of max reads as 0 and
**decays the plant on the client permanently** while the server plant may live on
(reproduce; §25).

**Planter event** (component event of the planter item): the pickable prefix (u16 active
picker id, 0 = none; `inventory.md` §13.7), a bool "last pick completed", water (ranged
float [0, max water], 16 bits), fertilizer ([0, capacity], 16), salinity ([0, 3.5], 16),
target water level ([0, 100], 16).
- Sent: when a pick starts (pickable base) and when it stops (with "completed"), on empty
  and settings changes immediately, and periodically when more than 1 s passed since the
  last periodic/immediate send and water, fertilizer, salinity or target differ from the
  last sent values (`NearlyEqual`, `conditionals.md` §5.1).
- Client: read everything; apply the picker first: picker id 0 → stop any pick of this
  component; if the local character was the one picking and the pick completed, run the
  completion (§4.4) locally; a picker id equal to the character already picking this
  component → nothing; another → stop and start that character's pick. Then, if the
  correction timer is running (the player moved the target slider less than 1 s ago), the
  values part is replayed later (delayed correction, `machine-interfaces.md` §2.8);
  otherwise water, fertilizer, salinity and target are set and the slider follows unless
  dragged.

### 20.2 Client → server

**Planter event**: a byte: `Uproot` 0, `Plant` 1, `Settings` 2, `Empty` 3; `Settings` adds
the target (ranged float [0, 100], 16 bits); `Plant` adds the seed item's id (u16). The
server reads it fully, then ignores it unless the client can access the item; `Uproot` →
start "uproot or plant" for the client's character; `Plant` → the seed must exist, be in an
inventory the character can access, then planting of a dragged seed (§4.3); `Empty` →
start emptying; `Settings` → set the target and send a planter event immediately.

### 20.3 Debug values

The `growfaster` multiplier is part of the server's debug value sync (cheats flag, then
the multiplier as a float; 1 = none).

## 21. Random number use

All gardening draws use the **unsynced** stream (`random.md` §3.1); none touches a synced
stream, so none is compatibility-critical (`random.md` §8). Order and count, per draw site:

| Site | When | Draws, in order |
|---|---|---|
| Flower tiles (§7.6) | seed item created (and after loading an empty/zero list) | `flowerquantity` × integer `Range(0, pool size)` |
| Plant light cache (§10) | each recomputation | 1 × float `Range(1.5, 2.5)` |
| Branching pass (§7.3), per visited vine that passes step 2 | growth step (planter update order: item list, slots ascending, vines in list order) | integer `Range(0, n)`; if 0: weighted side (1 × `NextDouble`); if it reaches step 8: flower config 3 (variant int, scale double, rotation double) when a flower tile; then leaf roll 1 double; leaf config 3 when it passes and leaf variants exist |
| Products (§8) | product roll | 2 × float `Range(0, 1)` (product, seed); if either: 1 × integer vine pick; if product: 1 × weighted product pick |
| Decay delays (§6.4) [client builds] | decay | 1 double per vine, in list order |
| Planter editor (§18) | Apply | as branching passes |
| Debug vine editor [debug builds] | apply | seeded `System.Random` pair (`random.md` §6.3) |

## 22. Sounds

Gardening has **no sounds of its own** in code. What sounds:
- UI: `PickItem` when a drag-and-drop planting starts successfully (`inventory-hud.md` §8.7);
  button clicks (Uproot, Empty: `Select`); slider drag start (`Select`); panel open/close
  as item interfaces (`machine-interfaces.md`).
- Effect sounds in content: the H&H hydroponic planter's `Powered` `OnActive` loop
  (`OTHER_hydroponicsLoop.ogg`, range 250, volume 0.1) while powered and active
  (`world-audio.md`); the planters' connection panel failure shock. Seeds and products use
  their `impactsoundtag` (`impact_soft`) when they hit things (products dropping from
  vines). Watering can and fertilizer sounds belong to the repair tool (`repair-tool.md`).
- No sound on growth, flowering, fruit spawning, decay, planting completion or uprooting
  (unless content adds `OnPicked` / `OnProduceSpawned` effects with sounds).

## 23. Debug commands

`growthdelay`, `growfaster`, `setplanthealthvisible`: `debug-console.md` (`growfaster`
caps at 1000 and is synced, §20.3; `growthdelay` sets the tick delay locally;
`setplanthealthvisible` sets health = max × p / 100 for plants of planters whose position
is in the camera view — on a dedicated server all planters). Debug builds only: Ctrl+D in
the sub editor opens a seeded vine editor (not reproduced).

## 24. DLC

Home & Harbor adds plants and the hydroponic planter (data only, covered above) and a
`GrowableResourceGeneratorComponent` on seeds (by tag) that produces resources while the
player is away from the outpost. That component lives in the DLC assembly; the public
"grow N steps immediately" entry of the growable (§7.2: steps without interval or
conditions, new vines at growth step 2, events flagged "grow immediately") is presumably
what it calls (**UNVERIFIED**; needs the DLC assembly, AGENTS.md §2.1). Specified with the
DLC components (Home & Harbor DLC spec, later; `misc-item-components.md` §7, §12).

## 25. Edge cases and quirks (reproduce unless noted)

1. Uprooting yields nothing and destroys the seed; harvest is only by products dropping.
2. A decayed plant uses no water or fertilizer and produces nothing, but a plant that is
   "decayed" because it left its planter while still having health keeps adding oxygen if
   updated (it is made inactive, so in practice it is not).
3. Products need health > 0 but not optimal conditions; vine growth needs optimal
   conditions.
4. Water consumption counts at least one vine (a seed without vines still drinks); fertilizer
   does not.
5. A plant's health event every third growth tick; a server health below 1/255 of max
   kills the plant on clients only (§20.1).
6. Plants with tile sizes other than 32 are mispositioned on multiplayer clients (§20.1).
7. All-zero growth weights for the free sides pick the first free side (§7.3 step 4), which
   then counts as a failed attempt (step 5).
8. The plant info panel considers only slot 0; the planter panel the first non-empty slot.
9. The salinity rows of the plant info panel are frozen at build time (§16).
10. The planter's growth timer only runs while placed and not in an inventory; it is
    capped at 50 ticks of backlog.
11. Fully grown plants keep producing; growth just stops.
12. `MutationProbability` and `<SuitableFertilizer>` are dead data.
13. Bot gardening compares the planter's **absolute** water and fertilizer (0–100) with
    the plant's **fractional** thresholds (0–1) to decide whether work is needed
    (`RepairTool` operate path) — so bots always consider it done; AI spec, listed here so
    it is not lost.
14. The original's crashes are not reproduced (§2.2, §2.3, §7.6, §14.2): Abyssal
    reports the content error and skips the offending part.

## Abyssal notes

- Simulation (`abyssal-sim`): components `Growable` (plant state, vine list) and `Planter`
  (slots, water, fertilizer, salinity, timers); the growth tick runs in the item stage in
  item list order (`game-loop.md` §3.3). Plant light uses the simulation's visibility ray
  and a light registry ordered by entity creation (§10). The client-only parts (visual
  growth, decay delays, health colour) run in the client's presentation step and must not
  feed back into simulation results (they do not in the original either, except that the
  client build's single player saves the visual growth step, §19.1 — keep that).
- Rendering: the plant draws as part of the planter's item draw list (ADR 0015 style draw
  lists): four sprite layers per vine with the depths of §14.2.
- UI (`abyssal-ui`): the planter panel and plant info panel from §15–§16; all texts from the
  install's text keys (`abyssal-l10n`).
- Network: serializers per §20 with byte-parity tests, including the 32-unit position bytes
  and negative positions.

## Test plan

Unit tests (hand-written fixtures: a minimal planter prefab with one slot (0, 32) size 1, a
container of capacity 1, an attachable holdable; seed prefabs with small `maximumvines`,
explicit `growthweights`, two flower sprites and two leaf sprites; no install files):
- §2.1 legacy conversions: `growthspeed` 0.005 → interval 200; `waterusedpersecond` 0.01
  with 10 vines → 0.1 per vine; `hardiness`; `productrate`/`seedrate`; warnings.
- §6.1 max health and rescale: 0 vines 100; add a vine (12) → health fraction kept;
  floor 10 with base 0 and per vine 0.
- §6.2 one tick per condition: each damage alone; salinity positive and negative effect
  and absorption; optimal recovery; consumption after the checks (a 100 % planter with
  overwater threshold 1.0 does not take damage); decayed plant unchanged.
- §6.3 optimal conditions with zero damages skipping checks.
- §7.3 with a scripted unsynced generator: stem, first branch Top (weights 1,0,0,0),
  connection bits, tile types (StumpBottom, TSection…, CrossJunction), blocking between
  non-parent neighbours, failed attempts and the > 8 rule, collision with the planter
  rectangle (a branch growing down into the pot is blocked), all-zero weights edge case.
- §7.6 flower tiles: distinct, in 0…max − 2, count; foliage draw order.
- §8 product roll: both draws always; vine pick only on success; product beats seed;
  multiplier before full growth; fertilizer consumption; flags copied to the spawned item.
- §9 watering dilution, flooding, emptying (offence report only with a plant and something
  to empty), salinity snap below 0.05.
- §10 plant light: same-sub rule, range falloff, early stop at 100, blocked ray, cache
  timer and hull change.
- §12 signal strings incl. half-to-even (`0.125` water → `12`) and health 100 when empty.
- §19 save/load round trip of a seed with legacy `flowerconfig`/`leafconfig` attributes,
  server vs client growth scale, unknown attributes kept.
- §20 byte-parity vectors: health-only event; a 3-vine chunk with negative x positions
  (tile 32 and tile 16), clamped rotations, scale 2.4 wrap; planter event with picker id;
  client `Plant` and `Settings` events.

Install tests (`#[ignore]`, `ABYSSAL_GAME_DIR`): every vanilla and H&H growable loads with
the attribute values of §2.5 and all vine sprite types present; planters have matching
capacity and slots.

Parity (needs the running game): grow a creeping orange in a small planter with
`growfaster 1000` and compare vine layouts' statistics (tile type counts, failed blocks at
the planter rim) and the panel screenshot (§15) at 1920×1080; the plant info panel
screenshot with the botanist goggles.

## UNVERIFIED

1. **Client-only decay** (§20.1, §25 item 5): on a dedicated server, set a plant's health
   to 0.3 % with `setplanthealthvisible 0.3` while it is still growing, then restore
   water; check whether clients show a dead plant while the server's keeps growing.
2. **Tile size ≠ 32 in multiplayer** (§20.1): plant a halophyte grain (tile 16) on a
   dedicated server and compare the vine layout on a client with a single-player one.
3. **DLC entry point** (§24): which growable call the H&H resource generator uses (needs
   the DLC assembly; record `source = "decompiled"` with the reason).
4. **Fixture filter of the vine collision rays** (§7.3 step 7): whether closed doors and
   other items' bodies (categories) block branches as derived; check by placing a small
   planter under a closed hatch and growing a tobacco vine with `growfaster 1000`.
5. **Float-to-byte conversion on ARM64 servers** (§20.1): the truncate-then-low-8-bits rule
   is the x64 .NET 8 behaviour; check a macOS ARM dedicated server's bytes for negative
   positions if one is available (low priority).

## Decisions for the user

- **D1. Original crashes in content edge cases** (§2.2 duplicate vine sprite type, missing
  `<VineSprites>`, §2.3 slot gaps, §7.6 too many flowers, §14.2 unknown variants): recommended — report a content error and skip the part
  (AGENTS.md §3: broken content never panics). Multiplayer behaviour is unaffected because
  the original would have crashed.
- **D2. Flower quantity above the pool** (§7.6): recommended — clamp to the pool size with
  a warning.


**Decided 2026-12-21 (coordinator; design decisions delegated by the user):** D1 and D2 as
recommended. Broken-content cases that crash the original produce a reported content error and
skip only the broken part (D1); a flower quantity above the pool is clamped with a warning (D2).
Bot gardening (§25 item 13: absolute water/fertilizer compared with fractional thresholds) is the
original's behaviour and is reproduced as is when gardening AI is implemented.

## Implementation status (Abyssal)

Implemented 2026-12-22 for single player:

| part | where |
|---|---|
| Prefab data (§2) | `crates/abyssal-content/src/prefabs/gardening.rs` |
| Planting, uprooting, emptying (§4), planter update (§5), plants (§6–§9, §11), light (§10), signals and properties (§12, §13) | `crates/abyssal-sim/src/sim/gardening/` |
| Watering and fertilizing (§9.1) | `crates/abyssal-sim/src/sim/repair_tool/pass.rs` |
| Bots (`ai-objectives.md` §17.8) | `crates/abyssal-sim/src/sim/ai/objectives/gardening.rs` |
| Uprooting as theft (§4.3) | `crates/abyssal-sim/src/sim/ai/theft.rs`, `crates/abyssal-world/src/campaign/round_state.rs` |
| Saving and loading (§19) | `gardening/save.rs`, `sim/live_save.rs`, `sim/saved_items.rs`, `crates/abyssal-world/src/campaign/live.rs` |
| Vines (§14) | `crates/abyssal/src/view/items/plants.rs` |
| Planter interface (§15) | `crates/abyssal-ui/src/hud/machines/planter.rs`, `crates/abyssal/src/view/machines.rs` |
| Goggles (§16) | `crates/abyssal-ui/src/hud/character/plant_info.rs`, `crates/abyssal/src/view/plant_info.rs` |
| Console (§23) | `crates/abyssal/src/view/console.rs` |

Deviations: fruit and seeds are created at once, not through the spawn queue; the property
`plantlightamount` reads the value of the last growth tick; long texts of the interfaces shrink to
stay in their places; an effect on health of less than 0.005 a second is not listed by the goggles.

Not done: everything of the network (§20), the sub editor (§21), the entry point of the Home &
Harbor resource generator (§24).
