# Networking — entity-event bodies

Phase 6 (ADR 0032). This note specifies the **bodies** carried inside the `EntityEvent` /
`EntityEventInitial` batch framing (`net-replication.md`): the per-entity, per-component payload that
the batch frames as opaque `bodyLength` bytes. It covers the body **dispatch** (how a reader picks
the grammar for a body) and the first concrete body, the **entity spawner**, which bootstraps the
`entity id → kind` map every other body needs. Individual component/status/inventory sub-payloads are
added incrementally after this (each its own ledger entry and parity test).

## Sources

- `.../Networking/NetEntityEvent/NetEntityEventManager.cs` (shared per-event record write),
  `BarotraumaServer/.../NetEntityEvent/ServerEntityEventManager.cs`,
  `BarotraumaClient/.../NetEntityEvent/ClientEntityEventManager.cs`,
  `BarotraumaClient/.../NetEntityEvent/NetEntityEvent.cs` (client write prefix).
- `.../Networking/EntitySpawner.cs` and its `BarotraumaServer` / `BarotraumaClient` parts
  (`WriteSpawnData` / `ReadSpawnData`, the spawn/remove dispatch).
- `.../Items/Item.cs` (`WriteSpawnData` / `ReadSpawnData`; the item event-type dispatch),
  `.../Items/ItemEventData.cs` (`Item.EventType`), `.../Items/Components/Quality.cs` (`MaxQuality`).
- `.../Characters/CharacterNetworking.cs` (`WriteSpawnData` / `ReadSpawnData`; the character event
  dispatch), `.../Characters/CharacterEventData.cs` (`Character.EventType`).
- `.../Items/Components/**/*.cs`, `.../Items/Inventory.cs`, `.../Characters/CharacterInfo.cs`,
  `.../Characters/Health/CharacterHealth.cs`, `.../Map/{Hull,Structure,Submarine}.cs`,
  `.../Map/Levels/{Level,LevelObjects/*}.cs`, `.../Networking/RespawnManager.cs`,
  `.../Map/Creatures/BallastFloraBehavior.cs` (§7–§12).
- `BarotraumaShared/SharedSource/CircuitBox/*.cs`, `.../Items/Components/Signal/CircuitBox.cs`,
  `.../Networking/INetSerializableStruct.cs` (§9.4), `.../Items/Components/Wearable.cs` (§4.1),
  `BarotraumaServer/ServerSource/Items/Components/Signal/Terminal.cs`.
- `.../Map/Entity.cs` (the reserved entity ids), `.../Networking/Primitives/Message/Message.cs` (the
  bit-stream primitives, see `net-bitstream.md`), `.../Networking/NetworkMember.cs`
  (`EntityPositionHeader`, the segment enum).

## 1. A body is a bit-packed stream

The batch framing hands each event a slice of exactly `bodyLength` bytes that starts on a byte
boundary. **Inside** that slice the fields are a Lidgren bit stream read from bit 0, not byte-aligned
fields: a bool is one bit, a ranged value is a sub-byte field, and everything after a sub-byte field
is bit-shifted. Read a body with a fresh `BitReader` over its isolated slice. Primitives are as in
`net-bitstream.md`: bool = 1 bit; byte/u16/u32/i32/f32 = little-endian; `VariableUInt32` = LEB128;
string/identifier = a `VariableUInt32` byte-length then UTF-8 (an identifier is written exactly like a
string); `RangedInteger(min,max)` writes `value − min` in `BitsToHoldUInt(max − min)` bits (at least
one bit: range 0–1 → 1 bit, 0–3 → 2 bits, 0–15 → 4 bits, 0–18 → 5 bits); `RangedSingle(min,max,bits)`
quantizes to `bits` bits; a colour is 3 (RGB) or 4 (RGBA) bytes. The body ends with pad bits up to the
next byte, counted inside `bodyLength`; a reader seeks past them.

## 2. Dispatch is by the target entity's kind, not the type hash

The per-event record is `u16 EntityId`, `u32 typeHash`, `VariableUInt32 bodyLength`, then the body
(`net-replication.md`). `typeHash` is the **content-package hash** of the event's source: `0` for
vanilla (the capture shows `0` for all 4814 events), non-zero only for a plugin event. It selects a
vanilla vs a plugin decoder and nothing more; for vanilla the body grammar is chosen by the **runtime
kind of the entity that `EntityId` resolves to** (the entity spawner, an item, a character, …). There
is no further generic header between the framing and the entity's own body.

**Direction asymmetry.** Server→client, the body is the entity's write output directly. Client→server,
the body is a `u16` character-state id **first**, then the entity's write output (so a client event
body is always at least two bytes). A real captured round and every entity-spawner event are
server→client, so this note's bodies are the server→client form; the client prefix is noted where a
body is read from a client.

The reserved entity ids (`Entity.cs`): `NullEntityID = 0`, `EntitySpawnerID = 65535`,
`RespawnManagerID = 65534`, `DummyID = 65533`, `ReservedIDStart = 65532`, `MaxEntityCount = 65531`.
Ordinary entities take ids `1 … 65531`, so `0xFFFF` is unambiguously the spawner. An event record with
`EntityId == 0` is a skip placeholder with an empty body (the server failed to serialize an event).

## 3. The entity spawner (`EntityId == 0xFFFF`)

The spawner is the singleton that announces entities created and removed at runtime. Its body:

```text
bool isRemove
if isRemove:
    u16  entityId            (the entity to remove; the whole remove body)
else:
    u8   spawnableType       (SpawnableType: Item = 0, Character = 1)
    <item spawn record | character spawn record>
```

Decoding these events in id order reconstructs the `entity id → kind (+ prefab)` map used to dispatch
every other entity's bodies; removals retire ids.

### 3.1 Item spawn record (`spawnableType == Item`)

Fields in order (server→client):

```text
string prefabOriginalName           (the prefab's original/English name)
string prefabIdentifier             (prefab id; with the name, identifies the prefab)
bool   descriptionChanged ; if set: string description
u16    entityId                     (the new item's id)
u16    inventoryId                  (owner inventory, or 0 for "in the world")
if inventoryId == 0:
    f32          posX
    f32          posY
    RangedSingle rotation (0 .. 2π, 8 bits)
    u16          submarineId
else:
    u8           itemContainerIndex  (which ItemContainer component on the owner)
    u8           slotIndex           (255 = none)
bool   onInsertedEffectsAppliedOnPreviousRound
u8     bodyType                      (physics body type; 0 = no body)
bool   spawnedInNonPlayerOutpostOrSubmarine
bool   allowStealing
bool   allowSellingWhenSpawnedInCurrentOutpost
RangedInteger quality (0 .. 3, 2 bits)
u8     teamId
bool   hasIdCard ; if set: <id-card block>
bool   tagsChanged ; if set: string addedTags, string removedTags   (comma-joined)
bool   hasNameTag ; if set: string writtenName
```

The id-card block (only when `hasIdCard`):

```text
i32    submarineSpecificId
bool   restrictToSpecificSubmarine
string ownerName
string ownerTags
u8     beardIndex + 1
u8     hairIndex + 1
u8     moustacheIndex + 1
u8     faceAttachmentIndex + 1
colorRGB hairColor
colorRGB facialHairColor
colorRGB skinColor
string ownerJobId                   (identifier)
u8     sheetIndexX
u8     sheetIndexY
```

The record is fully self-describing: a reader that knows this layout consumes the whole body (up to the
trailing pad). `entityId` + `prefabIdentifier` give id → item + prefab.

### 3.2 Character spawn record (`spawnableType == Character`)

Fields in order (server→client):

```text
bool   noInfo                       (true: a creature with no CharacterInfo)
u16    entityId                     (the new character's id)
string speciesName                  (identifier; the character prefab, e.g. "human", "crawler")
string seed
f32    posX
f32    posY
bool   enabled
bool   disabledByEvent
bool   isLoadedFromSave
if noInfo:
    bool containsStatusData ; if set: <status block>        (end of body)
else:
    bool hasOwner ; if set: u8 ownerSessionId
    f32  humanPrefabHealthMultiplier
    i32  walletBalance
    RangedInteger rewardDistribution (0 .. 100, 7 bits)
    u8   teamId
    bool isAICharacter
    string infoSpeciesName          (identifier)
    <CharacterInfo block>           (CharacterInfo.ServerWrite / ClientRead)
    bool isOutpostNPC
    u8   campaignInteractionType ; if == Store: string merchantIdentifier (identifier)
    string faction                  (identifier)
    u8   orderCount
    repeat orderCount:
        u32  orderPrefabUintId
        u16  targetEntityId
        bool hasOrderGiver ; if set: u16 orderGiverId
        u8   orderOptionIndex
        u8   manualPriority
        bool hasTargetPosition ; if set: f32 posX, f32 posY, u16 hullId
    bool containsStatusData ; if set: <status block>
```

`entityId` + `speciesName` give id → character + species, which is all the id→kind bootstrap needs, and
they come first. The `CharacterInfo` block is §12, the status block §11.

## 4. Item event dispatch header

When `EntityId` resolves to an item, the body begins with `RangedInteger Item.EventType (0 .. 15,
4 bits)`:

```text
ComponentState = 0, InventoryState = 1, Treatment = 2, ChangeProperty = 3, Combine = 4,
Status = 5, AssignCampaignInteraction = 6, ApplyStatusEffect = 7, Upgrade = 8, ItemStat = 9,
DroppedStack = 10, SetHighlight = 11, SwapItem = 12, FlipItem = 13, SayMessage = 14, SetTags = 15
```

For `ComponentState` and `InventoryState` a `RangedInteger` component/container index follows, in
`BitsToHoldUInt(componentCount − 1)` bits — a width that depends on how many components the item's
prefab has, so decoding these needs the prefab's component list (in load order). **Lights in a worn
sprite are counted more than once** (§4.1). For
`InventoryState` server→client, the inventory sub-payload itself begins with a `u16` ordering id. All
other event types have no index: the type-specific payload follows the 4-bit type immediately. The
per-type payloads are their own incremental work.

### 4.1 The numbers of an item's components

The number of a component is the first place where it stands in the item's list. The original adds the
lights of a `<Wearable>`'s `<sprite>` in a way that counts them again: with each light it adds *all* the
lights this sprite has so far. A sprite with the lights A and B puts A, A, B into the list, with a third
one A, A, B, A, B, C. A then has the number 0, B 2, and everything after them comes later than one would
think; the list can also need one bit more for the number.

In the game's content that is one item: `respawndivingsuit`, what a player wears who comes back into the
round. Its list is light, light (again), light, Wearable, Holdable: five entries, three bits. Its lights
report as the single bytes `80` (number 0, on) and `A0` (number 2, on).

Abyssal keeps each component once (`ItemPrefab::components`); `ItemLayout` has the numbers of the wire.
They count for component states and inventories both ways, and for the component of `ApplyStatusEffect`.

*Found from* the warning "tried to read 8 bits at bit 6, buffer is 1 bytes" that came up each time a
player came back: with four components and two bits, `A0` was read as the state of the Wearable.

## 5. Character event dispatch header

When `EntityId` resolves to a character, the body begins with `RangedInteger Character.EventType
(0 .. 18, 5 bits)` and the type-specific payload follows immediately — there is **no** component
index:

```text
InventoryState = 0, Control = 1, Status = 2, Treatment = 3, SetAttackTarget = 4, ExecuteAttack = 5,
AssignCampaignInteraction = 6, ObjectiveManagerState = 7, TeamChange = 8, AddToCrew = 9,
UpdateExperience = 10, UpdateTalents = 11, UpdateSkills = 12, UpdateMoney = 13,
UpdatePermanentStats = 14, RemoveFromCrew = 15, LatchOntoTarget = 16,
UpdateTalentRefundPoints = 17, ConfirmTalentRefund = 18
```

### 5.1 Bodies of character events (server → client)

| Event | Fields |
|---|---|
| Control | `bool` it is yours; `u8` session id of who controls it; the character they had before; `bool` may be renamed |
| Status | §11; `bool` god mode |
| SetAttackTarget, ExecuteAttack | `u8` limb that attacks (255 = none); target entity; `u8` limb of the target (255 = none); 2 × `f32` place of the **attacker** (sim units) |
| AssignCampaignInteraction | `u8` interaction; `bool` only while conscious; for a store the merchant's name |
| ObjectiveManagerState | kind 0..2 (0 nothing known, then nothing more or a `bool` that is false; 1 an order, 2 an objective); `bool` there is one. Order: `u32` prefab; if it has options the place of the option −1..count. Objective: string, string option, target item |
| TeamChange | `u8` |
| AddToCrew, RemoveFromCrew | [NetworkSerialize] struct: team, list of items that change their team with it |
| UpdateExperience | 2 × `i32`: points, extra talent points |
| UpdateTalents | `u16` count; each `bool` unlocked in this round, `u32` |
| UpdateSkills | string skill (empty: no job); `bool` show it in any case; `f32` |
| UpdateMoney | `i32` |
| UpdatePermanentStats | `u8` count; `u8` stat; each string, `f32`, `bool` lost on death |
| LatchOntoTarget | `bool` holds on; then 2 × `f32` place of the character, 2 × `f32` normal of the surface, 2 × `f32` place it holds on to, `i32` cell of the level wall (−1 = none), target entity |
| UpdateTalentRefundPoints | `i32` |
| ConfirmTalentRefund | – |

When each is told and what a client does with it: `net-client-simulation.md`, "Characters".

`UpdateExperience` carries the experience **and** the extra talent points (two `i32`). The original
sends it when the experience changes; extra points that come without experience (a talent, a perk, a
console command) reach a client there only with the next one, or because the client runs the same talent
itself. Abyssal's server also sends it when only the points change, so that a client can spend them at
once; an original client reads it like any other.

## 6. The `entity id → kind` map

Dispatching bodies (§4, §5) needs to know each id's kind. Two independent sources:
- **The spawner stream (§3)**: every runtime-spawned item/character is announced by id and prefab;
  removals retire ids. This is authoritative for dynamic entities and is the first body implemented.
- **The `EntityPosition` header** (`net-replication.md`): each position update names its entity
  (`bool IsItem`, `u32 PrefabUintIdentifier`, `u16 EntityId`), so an id seen there is known to be an
  item or not. Useful for statically-loaded entities (from the sub/level) that the spawner never
  announces, and as a cross-check.

Statically-loaded entities (hulls, structures, the sub's built-in items) keep the ids assigned at load
and are not in the spawner stream; their kinds come from the load step or the position header.

## 7. Hull event body

A hull (a submarine room) streams water, fire, decals and wall-background state. Its body begins with
`RangedInteger Hull.EventType (0 .. 3, 2 bits)`: `Status = 0`, `Decal = 1`, `BackgroundSections = 2`,
`BallastFlora = 3`. Server→client (the read side we mirror):

- **Status (0)** — the frequent one; self-delimiting:
  `RangedSingle oxygenPercentage (0 .. 100, 8 bits)`, `f32 waterVolume` (a raw 32-bit float, not
  ranged), `RangedInteger fireCount (0 .. 16, 5 bits)`, then `fireCount` fire sources, each three
  `RangedSingle (0 .. 1, 8 bits)` (normalized x, y, size). Minimum body (no fires) = 2+8+32+5 = 47 bits
  (6 bytes).
- **Decal (1)** — self-delimiting: `RangedInteger decalCount (0 .. 10, 4 bits)`, then per decal
  `u32 prefabUintId`, `u8 spriteIndex`, `RangedSingle x (0..1, 8)`, `RangedSingle y (0..1, 8)`,
  `RangedSingle scale (0..2, 12)`, `RangedSingle alpha (0..1, 8)` (76 bits/decal).
- **BackgroundSections (2)** — **not** self-delimiting: `RangedInteger sector (0 .. count−1,
  BitsToHoldUInt(count−1) bits)`, then one entry per section index `i` in
  `[sector*16 ..= min((sector+1)*16, count−1)]` (an *inclusive* bound, so an interior sector carries 17
  sections, not 16), each `RangedSingle colorStrength (0..1, 8)` + `u32 packedColor` (wire byte order
  R, G, B, A). Decoding needs the hull's section `count = (rectWidth/16) * (rectHeight/16)`, which comes
  from the sub geometry, not the wire — so this body needs the id→entity map (§6).
- **BallastFlora (3)** — `u8 header` (a raw byte, not ranged): `Spawn=0, Kill=1, BranchCreate=2,
  BranchRemove=3, BranchDamage=4, Infect=5, Remove=6`, then a per-type payload, then **always** a
  trailing `f32 powerConsumptionTimer`. Payloads: Spawn = identifier string + two `f32` offsets; Kill /
  Remove = none; BranchCreate = two `i32` ids, `bool isRootGrowth`, two `RangedInteger (0..15, 4 bits)`
  (type, sides), two 21-bit foliage configs (each: `RangedInteger variant (−1..15, 5 bits)`,
  `RangedSingle rotation (0..360, 8)`, `RangedSingle scale (0..2, 8)`), `u16 maxHealth`, two `i32`
  tile coords, `i32 parentIndex`; BranchRemove = `i32 id`; BranchDamage = `i32 id` + `f32 health`;
  Infect = `u16 itemId` + `bool` (+ `i32 infectorId` when set). What they mean: `ballast-flora.md` §19.

Client→server differs: Status has no oxygen (console commands only, not implemented); Decal is `u8`
place in the room's list and `RangedSingle alpha (0..1, 8 bits)`; BackgroundSections is the same; no
BallastFlora.

### 7.1 Decals and paint

**Decals** are the server's alone. It tells all of a room's decals when they have changed (looked at every
0.5 s): kind, sprite, place, scale, opacity without fading. A client makes its list the same; a decal it
has already keeps its age, a new one starts to fade in.

**Paint** is the exception to "the server decides": the server knows only the direction in which a player
points, not the exact place, so it does not paint. The player's machine paints and cleans, and every
0.5 s sends the sectors its sprayer touched, and the opacity of each decal it cleaned. The server takes a
section only if the player holds a sprayer with something in it, the section is within 1.1 times its
reach, and

- a cleaning liquid makes the paint weaker (the colour stays), or
- the colour comes nearer to the liquid's in each part.

A decal can only be made fainter. What was changed goes to everybody, also to the painter: what was
refused is put right there.

## 8. Structure event body

A structure (a wall) streams its section damage. The body has **no** leading event-type enum: `u8
sectionCount`, then `sectionCount` × `RangedSingle damageFraction (0 .. 1, 8 bits)` — every section's
damage, resent whole. Body = `1 + sectionCount` bytes exactly, byte-aligned; a given wall's bodies are
all the same length (its section count is fixed). Client→server adds nothing new here.

## 9. Component states (server → client)

After the header of §4 (`ComponentState`, component index) the component's own fields follow, without
any tag that says what component it is: the reader needs the item's component list, in the order of
the prefab's component elements (nested ones before their parent; `ItemExtensions` of the DLC after
the item's own). Ids of characters and items are `u16`, 0 = none.

| Component | Fields |
|---|---|
| Pickable, IdCard | picker |
| Holdable, MeleeWeapon, Throwable | picker; `bool` can be attached [`bool` attached, `f32` x, y, submarine, attacher] |
| Wearable | `u8` variant; picker |
| Door | picker; `bool` open, broken, forced, stuck, jammed; weld 0–100 in 8 bits; last user |
| Planter | picker; `bool` last picking completed; water, fertilizer, salinity as fractions, target level 0–100, 16 bits each |
| DockingPort | `bool` docked [target item, `bool` locked] |
| GeneticMaterial | `bool` tainted; `u32` affliction |
| Growable | health fraction 8 bits; offset −1..`maximumvines` (−1 ends here); count 0..32; `bool` grow at once; per vine: tile type 0..15, flower, leaf (each variant −1..15, rotation fraction 8 bits, scale 0–2 in 8 bits), `u8` x, y |
| LevelResource, Scanner | `f32` timer |
| ItemLabel, MemoryComponent, Terminal | string |
| LightComponent, RelayComponent | `bool` on |
| Controller | `bool` state; user |
| Deconstructor | user; `bool` active; `f32` progress |
| Engine | force −10..10; user |
| Fabricator | `u8` state; amount, remaining 0..99; `f32` time left; `u32` recipe hash; user; `u16` count, that many `u32` used-up recipes |
| Pump | flow −10..10; `bool` active, hijacked, disabled; `bool` has target [`f32` level] |
| Reactor | `bool` auto, on; temperature, fission, turbine 0–100, success 0–1, boost −25–25, 8 bits each |
| Steering | `bool` autopilot; `bool` docking pressed; user; by hand: 5 × `f32` (input, target velocity, adjust speed); autopilot: `bool` hold [2 × `f32`] else `bool` to the start |
| Sonar | `bool` active [zoom 1–4 in 8 bits; `bool` directional [direction fraction 8 bits]; `bool` mineral scanner] |
| PowerContainer | recharge 0..10; charge fraction 8 bits |
| PowerDistributor | kind 0..1; group 0..groups − 1; name string, or ratio 0..20 |
| Projectile | `bool` has data; `bool` launched [user, `f32` x, y, rotation, `u8` spread counter, submarine]; `bool` stuck [submarine, hull, 4 × `f32`, `u8` target kind, target] |
| Repairable | 4 × `f32` (deterioration, forced deterioration, tinkering duration, strength); `bool` powers devices; fixer; action 0..2 (tinkering is 3, which the two bits hold) |
| Rope | `bool` snapped, else target, source, `u8` limb |
| ButtonTerminal | button 0..buttons − 1 (the `TerminalButton` children that have a `style`) |
| ConnectionPanel | user; `u8` connections, each a variable count of wire items; `u16` count of loose wires |
| ConnectionSelectorComponent | 0..255 |
| CustomInterface | per element: number or text: string; tick box: `bool`; button: user, `bool` pressed |
| WifiComponent | channel and 10 stored channels, 0..10000 each |
| Wire | part 0..9; count 0..30; that many `f32` pairs |
| SwappableProsthetic | `u8` count of parts, items; mode 0..count; `u32` slot |
| TriggerComponent | force fluctuation 8 bits |
| ElectricalDischarger, LinkedControllerCharacterComponent | user / character |
| Turret | projectile (65535 = shot without one); rotation as a fraction of the turning range, 16 bits |

### 9.1 Fractions

Where the range belongs to the item (a turret's limits, a planter's capacity, a plant's or an
affliction's maximum) Abyssal reads and writes the fraction of it; quantizing `(v − a) / (b − a)`
over 0–1 gives the bits of quantizing `v` over a–b.

### 9.2 Quantized values lose a step

The original truncates when it quantizes, so a value that was read and is written again can come out
one step lower. A forwarded event is therefore not always byte-identical; a freshly written one is.

### 9.3 Changed properties

`ChangeProperty`: the property's name (string), then its value in the form of its type:

| Type | Value |
|---|---|
| text, identifier | string |
| number, whole number | `f32`, `i32` |
| yes or no | `bool` |
| colour | 4 × `u8` RGBA |
| vector, point | 2 × `f32`, 2 × `i32` |
| list of texts | `i32` count, strings |
| enum | `i32`; flags are added up |

The type is not on the wire: a reader has to know the property. Which ones there are, with their types and
marks, is `sub-editor/03-properties.md` Appendix A (code: `abyssal-content`, `prefabs/editable`). Home &
Harbor adds, all of the mark E:

- `LineDrawer` (powered): `BlockedByCharacters`, `BlockedByWalls`, `IsOn` bool; `Color` colour.
- `PositionalDistortionComponent`: `DistortAmount`, `Radius` float.
- `SingularityComponent`: `Strength`, `MinScale`, `MaxScale`, `MinWanderSpeed`, `MaxWanderSpeed`,
  `MinChangeDirectionSpeed`, `MaxChangeDirectionSpeed`, `WallAvoidanceDistance`, `MinWallAvoidanceStrength`,
  `MaxWallAvoidanceStrength` float.
- `SingularityReactor` (reactor base): `EscapeContainmentDelay`, `SingularityEscapeMinInstability`,
  `SingularityStrengthDamageThreshold`, `MinStabilizerDamage`, `MaxStabilizerDamage` float;
  `ExplosionDamagesOtherSubs` bool; `SingularityOffset` point.
- `TurretControlPanel`: `ButtonText`, `UILabel` string; `ShowBatteryState`,
  `DisableFiringButtonIfOutOfPower` bool.

**Which one is meant.** The item's own properties come first, then those of its components in order. The
name (case does not matter) means the first property of that name:

- *Server to client*: among all with any mark (E, IG, C).
- *Client to server*: first among those with a condition (C), whether or not it holds, then among those that
  can be edited during a round (IG). A name with the mark E only means nothing there.

So of two components with the same property only the first can be meant. The original sends the name all the
same: when somebody moves the window of an item's second component, the others see that of the first one move
(every component has `GuiFrameOffset`); the colour of a second light goes to the first. Abyssal does not send
a name that would mean something else; the change then stays where it was made.

A writer leaves the name out if the item has just one property in the list, and a reader expects it all the
same. That never happens: every item has several of both kinds by itself.

### 9.4 Circuit boxes

`u8` operation, then the operation's [NetworkSerialize] struct (`net-replication.md`: a bit field in
front, then the values; a list has its length in 16 bits, a colour goes as RGB without alpha). A **pin or
connector** is a string and an optional `u16` component (none: a pin of the box).

| Operation | Client asks | Server tells |
|---|---|---|
| 2 add component | `u32` prefab, place | item, `u32` prefab used up for it, `u16` id, place |
| 3 move | list of components, list of nodes (0 input, 1 output), list of labels, 2 × `f32` amount | the same |
| 4 add wire | colour, start, end, `u32` wire prefab | the same, `u16` id, optional wire item |
| 5 remove wires | list of ids | the same |
| 6 select nodes | components, nodes, labels, `bool` instead of the old ones, character | – |
| 7 select wires | wires, `bool` instead of the old ones, character | – |
| 8 selection | – | four lists (components, wires, nodes, labels), each entry with an optional character |
| 9 remove components | list of ids | the same |
| 10 write on a label | `u16` id, colour, header, text | the same |
| 11 add label | place, colour, header, text | id, place, size, colour, header, text |
| 12 remove labels | list of ids | the same |
| 13 resize label | `u16` id, place, size | the same |
| 14 rename pins | node, list of pairs (pin, name) | the same |
| 15 everything | – | components, wires, labels, pin names of both nodes, places of the input and the output node |

Prefabs go by the number of their identifier (`identifier_hash`). 0 (an error text) and 1 (cursors) are
messages with their own packet header (`circuit-box.md` §11), no entity events; they are not
implemented. The colour of a wire is written white and not read: the wire's prefab has it.

### 9.5 Home & Harbor

Source: `DLC/Home & Harbor` of the reference repository (`SharedSource`, `ServerSource`, `ClientSource`:
`ItemComponents/*.cs`, `Items/**/*.cs`).

| Component | Fields |
|---|---|
| Growable-, Conditional-, CreatureResourceGeneratorComponent, WorkstationComponent | `i32` unique id; `bool` active; two lists (enabled, disabled conversions), each a variable count of `u32` hashes |
| InfestableVentComponent | `bool` infested; `f32` progress |
| LaunchButton | `bool` lid open, launched |
| LineDrawer | `f32` range |
| LinkToolComponent | first, second item; `bool` unlink |
| PropelledProjectile | the fields of Projectile; kind 0..1; turret item, or `f32` timer |
| SingularityComponent | `bool` contained; strength 0–100 in 8 bits; if escaped 3 × `f32` |
| SingularityReactor | `bool` auto, on; singularity item; feeding, containment 0–100 in 8 bits; amplitude, offset, target amplitude, target offset in 16 bits (amplitude 0–1, offset −1–1); success, match error 0–1 in 8 bits |
| TurretControlPanel | `f32` rotation; `bool` firing |
| ItemCatalog | `u8` event, then §9.6; read as raw bytes |
| ItemCatalogBlueprint | item string; 4 × `i32` limits; 4 × `bool`; string of tags |

### 9.6 Catalogs

`ItemCatalog` (Home & Harbor): 0 bought (entry 0..entries − 1, blueprint item), 1 somebody takes something
back (target, user; both 0: they stopped), 2 it has been taken back (nothing more).

## 10. Other entities

### 10.1 Submarine

A layer is switched: string layer, `bool` enabled, `f32` shake, 2 × `f32` push. The simulation cannot shake
or push a layer: Abyssal writes 0 and ignores what it reads there.

### 10.2 Level

`u8` kind. 0: one destructible wall: `u16` extra wall index (65535 = unknown), `u8` damage in 255ths.
1: all extra walls that are not static, in order: 2 × `f32` position (sim units), phase of the
movement over 0–2π in 16 bits.

### 10.3 Level object manager

Object index over 0..**count** (not count − 1), then, if the object has triggers at all: its health as
a fraction in 8 bits if it takes damage like a wall; per trigger with `networksyncing`: its force
fluctuation (8 bits) if `forcefluctuationstrength` > 0, its timer as a fraction of
`staytriggereddelay` (16 bits) if that is > 0.

### 10.4 Respawn manager (id 65534)

`u8` the receiver's team; per respawning team (one, two in PvP): `u8` team, state 0..3 (0 waiting,
1 transporting, 2 returning); waiting: `u16` pending, `u16` required, `bool` decision pending, `bool`
chose a bot, `bool` countdown, `f32` seconds; transporting: `bool` countdown, `f32` longest time,
`f32` seconds left.

## 11. Health status block

In the character event `Status` (followed by `bool` god mode), in position updates and in spawn
records. `bool` dead. Dead: cause 0..6; the affliction's `u32` if the cause is 4; killer; `bool` with
afflictions [afflictions]. Alive: afflictions. Then `bool` severed limbs [`bool` without effects, `u8`
count and `u8` joints, `u8` count and `u8` limbs].

Afflictions: `u8` count of body afflictions, then `u8` count of limb afflictions, each of those
preceded by the limb health index over 0..limb healths − 1 of the species. An affliction: `u32`
prefab, strength as a fraction of the maximum in 8 bits, `u8` count of periodic effects and per effect
its timer as a fraction in 8 bits.

## 12. Character info block

`u16` id; string name; `bool` renamed [string original name]; `bool` may be renamed; `u8` bot status;
`i32` salary; `u8` count of head tags, strings; `u8` hair, beard, moustache, face attachment; RGB skin,
hair, facial hair; string NPC set, NPC; string faction, and `f32` reputation if the faction is not
empty; `u32` job, `u8` variant, and if there is a job `u8` count of skills (sorted), each string and
`f32`; `i32` experience; extra talent points 0..100; `bool` permanently dead; refund points, resets
0..100. Without a job the `u32` 0 is followed by one zero byte only.

## 13. Client requests (client → server)

What a client asks of an item component. The body of the event starts with the `u16` of §2, then the
header of §4 (`ComponentState`, component index), then:

| Component | Fields |
|---|---|
| Holdable | `f32` x, y (sim units, in the submarine of the character), `f32` sprite depth, `bool` mirrored |
| Planter | `u8` 0 uproot or plant what is in hand, 1 plant [seed], 2 settings [wanted level 0–100, 16 bits], 3 empty |
| DockingPort | `u8` answer to "dock to outposts by itself?" (0 not asked, 1 yes, 2 no) |
| Deconstructor | `bool` on |
| Engine | force −10..10 |
| Fabricator | `u32` recipe hash (0 = stop); amount 1..99 |
| Pump | flow −10..10; `bool` on |
| Reactor | `bool` auto, on; fission, turbine 0–100, boost −25–25, 8 bits each |
| Steering | `bool` autopilot, docking pressed; by hand: 2 × `f32` input; autopilot: `bool` hold [2 × `f32`] else `bool` to the start |
| Sonar, PowerDistributor, WifiComponent | as §9 |
| PowerContainer | recharge 0..10 |
| Repairable | action 0..2 (tinkering, 3, fits the two bits); `bool` quick-time press succeeded (counts if the action is 0) |
| ButtonTerminal | button 0..buttons − 1 |
| CircuitBox | §9.4 |
| ConnectionPanel | as §9 without the user |
| CustomInterface | per element: number or text: string; tick box: `bool`; button: `bool` pressed |
| Terminal | string |
| Wire | `u8` count of nodes; if not 0: last node 2 × `f32` |
| SwappableProsthetic | mode 0..count of its parts |
| ResourceGenerator | two lists as §9.5, without id and activity |
| LaunchButton | `bool` launch (else: open the lid) |
| LineDrawer | `f32` range |
| LinkTool | first, second item; `bool` unlink |
| SingularityReactor | `bool` auto, on; feeding, containment 0–100 in 8 bits; amplitude 0–1, offset −1–1, match error 0–1 in 16 bits |
| TurretControlPanel | `f32` rotation; `bool` pressed; `bool` the knob was turned |
| ItemCatalog | entry 0..entries − 1; raw (see `net-client-simulation.md`, "Left out") |

Of an item a client also sends: 1 the contents of a container; 2 a treatment; 3 a changed property (§9.3).
(15, the tags of a container that is assigned to a kind of thing, is not sent: the interface has no such
window. A server ignores it.)

Of a character (header of §5) a client sends: 0 its inventory; 2 "I give in"; 3 `bool` first aid;
11 talents: `u16` count, per talent the `u32` identifier hash, *all* the character shall have; 18 take
the talents back.

### 13.1 Checks of the server

- Talents: only for the client's own character (bots: with the permission, not implemented). They are
  taken in the order given, each if the talent tree allows it beside the ones accepted before it: so a
  client cannot have more than it has points for. All talents are told to everyone afterwards.

A request of a client without a character is ignored. *Access*: the character can interact with the item
as if it stood before it (reach, sight, what it has selected, what it carries). Without access nothing
changes, but the state is sent back all the same.

- Engine, Pump, PowerContainer, PowerDistributor, Sonar, WifiComponent, Deconstructor: access. A pump
  whose speed was not set by a circuit just now also forgets its wanted level.
- Reactor, SingularityReactor: access. The character becomes the operator; its skill gives the degree of
  success.
- Steering: access. The docking button sends its signal with the character as sender. By hand: the adjust
  speed is 0.2 to 1 by the helm skill. The character becomes the user.
- Fabricator: access. The recipe that is running already is not started again.
- Repairable: access and the tools it requires. Sabotage by somebody who is no traitor is a repair. Only
  if nobody else works on it, and not for what the character does already. A quick-time press counts for
  whoever repairs.
- ButtonTerminal: access, and the terminal is active.
- Terminal: access, and it is not read-only. The text is cut to 200 characters.
- CustomInterface: it is enabled, no other character operates the item if it says so, and access, or the
  item is carried by the character and shows its interface when worn.
- ConnectionPanel: rewiring is allowed on the server, the panel is not locked; access; access to every
  wire that is new to the panel; the success roll (a failure gives the shock). Locked and disabled wires
  are not taken off. A wire that the client left out of everything falls to the floor.
- Wire: access to the wire. Nodes past the count go; the last one is replaced, or one is added.
- Holdable: access, it can be attached and is not, the place is a number and within reach of the
  character's hands. It leaves the inventory and is attached there.
- Planter: access; a dragged seed must be in an inventory that the character can open.
- SwappableProsthetic: the character wears it.
- LaunchButton: access.
- LineDrawer: the character is at the turret.
- LinkTool: the character holds the tool, and the two may be linked.
- TurretControlPanel: access. The knob only if it was turned. The button stays pressed for 0.5 s after the
  last word of who pressed it.
- ResourceGenerator: no check in the component. Abyssal asks for access or for a member of the crew in
  the outpost to manage; until permissions are networked, any living character.
- A changed property: access to the item. An item in a circuit box: access to the box instead, which must
  not be locked. The component allows it (`AllowInGameEditing`). A property with a condition: the condition
  holds *and* it is one for everywhere (`sub-editor/03-properties.md` §1.1), so not one for editors. A text
  is cut to its greatest length. What the property is then goes to everybody, whether or not it was changed.
- DockingPort: only while the question is open, and only with the permission to manage the map.
- CircuitBox: access, and the tools the box requires (`circuit-box.md` §3); moving and selecting need no
  tools.
  While the box is locked nothing but moving nodes and selecting. A character can only select for itself.

### 13.2 When a client asks

A slider, a switch or a text field changes the client's own simulation at once; the client asks for the
difference from what the server said last, at most ten times a second (reactors: twice). Everything that the
server alone decides is asked for and changes nothing here: pressed buttons, typed lines, starting and
stopping fabricators and deconstructors, repairs, work at planters, attaching, linking, launching.

**Status (2026-12-24):** every body above is implemented (`item_events.rs`, `character_events.rs`,
`map_events.rs`, dispatch in `event_dispatch.rs`). `cargo xtask net-round` rebuilds the captured round
and reads its events through the resulting id table: **2346 of 2346** events of a real server are read
to the end, 2338 come back byte for byte and 8 with the lost step of §9.2.
Two more rounds of a real server (2026-12-25), with the level's walls (16 events), level objects (135) and
a player who came back in the suit of §4.1: 1244 of 1244 and 765 of 765 events are read to the end.

## Decisions for the user

None. The layout is grounded in the public reference and measured against the capture.

## Sounds

None in the framing or the spawner record itself. A spawn or an event may *cause* a sound (an item
appearing, a door, a weapon firing); that sound belongs to the component the event drives, through
world audio, and is implemented with that component's body — not here.

## Test plan

- Own round-trip tests (no install): a remove body (`isRemove` + id) and an item spawn body round-trip
  — in the world and in an inventory, with and without the id-card block, with changed tags and a name
  tag — read → write → equal bytes, from a hand-written body. A character spawn **head** reads its
  fixed fields and reports the tail as opaque.
- Capture validation (`cargo xtask net-decode`): decode every `EntityId == 0xFFFF` body in a real
  round, classify Remove / Item / Character, confirm the remove and item bodies **fully consume** their
  slice (parity), and that item `prefabIdentifier`s are real content identifiers; build the id→kind map
  and report it. **Done (2026-12-24)** against `round3.log`: 2261 spawner events = 2216 item + 45
  character (0 remove); **all 2216 item bodies decoded and fully consumed, 0 short, 0 errors**; their
  prefab identifiers are real content ids (`oxygentank`, `riflebullet`, `shotgunshell`, `weldingtool`,
  …); the id→kind map held 493 live entities. The item spawn record (§3.1) is confirmed. The 45
  character spawns decode head-only by design (their `CharacterInfo`/status tail is not yet modelled).
- The capture is not committed (AGENTS §2.3), so the capture check lives in the `net-decode` tool, not
  in `abyssal-parity`; the committed tests are the hand-written round-trips above.

## UNVERIFIED

- Bodies that no capture contains yet are checked by their own round trips only: everything of §9 except
  Door, Pump, Reactor, Steering, PowerContainer, Repairable, Turret, LightComponent, RelayComponent,
  ItemLabel, CustomInterface, Holdable and the resource generators; character events other than
  inventory and status; decals, paint and ballast flora of hulls. Check: record a longer round with
  crew work, wiring and combat, and run `net-round` on it.
- The colour byte order of hull paint (R, G, B, A).
