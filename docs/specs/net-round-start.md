# Networking — starting and ending a round

Phase 6 (ADR 0032, ADR 0033 "The flow" step 3). The messages that take connected clients from the
lobby into a round and back. They are plain game messages (`net-connection.md`), not update segments:
one packet-header byte, then the fields below in order. Primitives: `net-bitstream.md`.

## Sources

- `BarotraumaServer/ServerSource/Networking/GameServer.cs` — `InitiateStartGame`, `StartGame`,
  `SendStartMessage`, `WriteRoundStartFinalize`, `EndGame`, the handling of the client answers.
- `BarotraumaClient/ClientSource/Networking/GameClient.cs` — `StartGame`, `ReadStartGameFinalize`,
  the `QUERY_STARTGAME` / `ENDGAME` cases.
- `BarotraumaShared/SharedSource/Networking/ServerSettings.cs` — `WriteMonsterEnabled`.
- `BarotraumaShared/SharedSource/Map/Levels/Level.cs` — `LevelGenStage`, the equality check values.
- `BarotraumaShared/SharedSource/GameSession/GameModes/MultiPlayerCampaign.cs` — `NetFlags`.
- `BarotraumaServer/ServerSource/Events/Missions/*.cs` — `ServerWriteInitial`.
- `BarotraumaShared/SharedSource/Characters/CharacterInfo.cs` — `NetCharacterInfo`, `NetJobVariant`.

## 1. Order of a round start

1. The server sends **QueryStartgame** to everyone and waits at most 5 s for every client that is not
   away to answer; running file transfers may extend that by up to 20 s. A client that has not
   answered does not stop the start.
2. A client checks that it has the named submarine and shuttle (same name **and** hash) — in a
   campaign, that its campaign id, save id and every update id match — and answers
   **ResponseStartgame** (§6). A server whose round already runs answers that with **Startgame** at
   once: this is how a client joins a running round.
3. The server sends **Startgame** *before* it builds the round itself. Client and server then build
   the same level and submarine from the same seed.
4. A client that has finished building sends **RequestStartgamefinalize** (header only, unreliable)
   and repeats it every 2 s. The server answers with **Startgamefinalize** once its own round runs.
5. The client compares the check values (§4). Any difference is an error: it leaves the round and
   returns to the lobby. If they match it is in the round and starts in-game updates.

A client that joins while a round runs gets **Startgame** with `includes_finalize` set and the
finalize body directly behind it (no header in between).

## 2. QueryStartgame (server → client, reliable)

```text
string subName, string subHash
bool   hasEnemySub ; if set: string enemySubName, string enemySubHash
bool   usingShuttle
string shuttleName, string shuttleHash
u8     campaignId            (0 = no campaign)
u16    campaignSaveId
10 x u16                     (last update id per campaign flag, §2.1; all 0 outside a campaign)
```

### 2.1 Campaign flags

In ascending value order: Misc 0x1, MapAndMissions 0x2, UpgradeManager 0x4, SubList 0x8,
ItemsInBuyCrate 0x10, ItemsInSellFromSubCrate 0x20, PurchasedItems 0x80, SoldItems 0x100,
Reputation 0x200, CharacterInfo 0x800. (0x40 and 0x400 are unused.)

## 3. Startgame (server → client, reliable)

```text
i32    seed                  (seeds the synced random stream before the round is built)
string modeIdentifier
bool   respawnAllowed
bool   allowDisguises, allowRewiring, allowImmediateItemDelivery, allowFriendlyFire,
       allowDragAndDropGive, lockAllDefaultWires, allowLinkingWifiToChat
i32    maximumMoneyTransferRequest
u8     respawnMode
bool   usingShuttle
u8     losMode
u8     showEnemyHealthBars
bool   includesFinalize ; pad to byte
var    monsterCount ; monsterCount x bool ; pad to byte
```

The monster flags are one bit per monster species, sorted by name. A reader whose own count differs
skips that many bits.

Then, outside a campaign:

```text
string levelSeed
f32    difficulty
string biomeId               (empty = random)
string subName, string subHash
string shuttleName, string shuttleHash
bool   hasEnemySub ; if set: string enemySubName, string enemySubHash
u8     missionCount ; missionCount x u32 mission prefab uint identifier
```

or in a multiplayer campaign:

```text
u8     campaignId
u8     roundId
u16    saveId
i32    nextLocationIndex     (-1: the level is a connection)
i32    nextConnectionIndex
i32    selectedLocationIndex
bool   mirrorLevel
```

and, if `includesFinalize`, the finalize body (§4). Which of the two blocks follows is decided by the
mode identifier (`multiplayercampaign`), not by a flag.

## 4. Startgamefinalize (server → client, reliable)

```text
u16    preloadCount ; preloadCount x string content file path
u8     roundId               (0 outside a campaign)
i32    subCheckValue         (the submarine file's `checkval` attribute; 0 without one)
u8     missionCount ; missionCount x string mission identifier (fixes the mission order)
19 x i32 level check values  (§4.1)
per mission, in that order: the mission's initial data (§4.2)
bool   hasCrewManager ; if set: u16 orderCount, orders (`net-ingame-framing.md`, order block,
                                each followed by bool hasGiver [u16 giverId])
bool   applyDisembarkPerks
```

### 4.1 Level check values

One `i32` per generation stage, in this order: LevelGenParams, Size, GenStart, TunnelGen1, TunnelGen2,
AbyssGen, CaveGen, VoronoiGen, VoronoiGen2, VoronoiGen3, Ruins, Outposts, FloatingIce, LevelBodies,
IceSpires, TopAndBottom, PlaceLevelObjects, GenerateItems, Finish.

- **LevelGenParams** is the uint identifier of the generation parameters, reinterpreted as signed.
- **Size** is `width XOR (height << 16)` of the level borders.
- Every other value is one full-range draw from the synced random stream, taken **at the end of the
  stage** (GenStart: before anything is generated). The draw advances the stream, so it is part of
  the generation whether or not anybody compares the value.

The values prove that both sides generated the same level, and where they started to differ. The order
in which stages *run* is not the order of the list: Outposts runs after IceSpires.

### 4.2 Initial mission data

Every mission starts with `u16 state`. What follows depends on the mission class; the common pieces
are the item and character spawn records of `net-entity-events.md` §3. A client never creates mission
entities on its own; it creates the ones in this block, with the server's ids. The data of every class
is in `net-missions.md` §4.

## 5. Endgame (server → client, reliable)

```text
u8     transitionType
bool   saved
i32    worldSteps            (-1 = let the client count)
f32    roundDuration         (seconds)
string endMessage            (server-message format, translated by the client)
u8     missionCount ; per mission: bool completed, bool failed, u8 outpostDestroyedReason
u8     winningTeam           (0 = none)
bool   hasTraitorResults ; if set: the traitor result struct
```

Client and server then clear all entity events and acknowledgement ids (the next round counts from 0
again) and return to the lobby.

## 6. ResponseStartgame and the character info block (client → server, reliable)

```text
bool   ready
bool   awayFromKeyboard
<character info block>
```

The character info block, also the whole body of **UpdateCharacterinfo**:

```text
bool   spectateOnly
bool   campaignCharacterDiscarded
bool   hasInfo ; pad to byte
if hasInfo: a [NetworkSerialize] struct (`net-serialize.md`):
    string newName              (empty: keep the client's name)
    string[] headTags           (array bound 255)
    u8 hairIndex, u8 beardIndex, u8 moustacheIndex, u8 faceAttachmentIndex
    colorRGB skinColor, colorRGB hairColor, colorRGB facialHairColor
    { string jobIdentifier, u8 variant }[] jobPreferences   (array bound 255)
```

The server ignores the info of a spectator, replaces a colour the species does not offer with the
species' first one, drops unknown or hidden jobs, and in a campaign keeps the character the client
already has.

## 7. Building the shared round

Both sides, in this order, so that every entity gets the same id (`level-generation.md` §26):

1. the submarine; 2. the level from the level seed, difficulty and biome (`level-generation.md` §2.1
item 3), with two **dummy locations** as its ends: seeded with the level seed's hash, per location two
ignored doubles (map position), a type (`Next` modulo the count over the types with an outpost that are
allowed in random levels, sorted by uint identifier) and a name; after both, per location a primary and
a secondary faction. A connection level has an end outpost but, outside campaigns, no start outpost;
3. if players can respawn and a shuttle is used: the shuttle, above the level. What missions bring
takes its ids before the shuttle does (`net-missions.md` §3).

Only the server goes on: outpost NPCs, corpses, the beacon station's state, the item placer (without the
single-player rules), the crew. All of that reaches the clients through the spawner. A client places
nothing itself.

**Extra cargo**: once the crew has its things, and before the disembark perks, the items of the setting `ExtraCargo`
(`net-admin.md`) are delivered to the cargo room of every team's submarine like bought goods (`store.md` §5.6), without
anybody having bought them. In a campaign only in the round in which the submarine gets its first supplies
(**not done in Abyssal**: only lobby rounds bring them). Rounds without submarines bring none.

## 8. Who plays what

When the round is built the server gives a character to every client that is not away and does not
only watch.

**Jobs of the players**, in random order of the players:

1. a player whose first wish is a job that is always allowed gets it;
2. for every job the crew must have (minimum number), as long as one is missing: the player who wants
   it most (first, second, third wish), else any player; karma below the job's minimum excludes;
3. first wishes, then second, then third, as far as the job's maximum allows;
4. what is left: a random job that is not full, or a wish if one of those is not full.

Jobs of living crew members count as given away. The variant is the wished one, or a random one.

**Bots.** `BotCount` of them, or in the spawn mode *fill* as many as players are missing to that
number. Each gets a job the crew lacks (minimum), else one below its usual number, else one below its
maximum, weighted by one over the number there already.

**The person.** Name, head, attachments and colours come from the client; colours the species does not
offer are replaced by its first one. Skills are rolled by the server.

They appear at the spawn points of the submarine for their jobs with their belongings; clients get to
know them through the spawner, with the number of the client that controls them.

## Sounds

None of their own. The round start and end sounds belong to the round flow (`round-flow.md`).

## Decisions for the user

None.

## Test plan

- Round trip of every message from hand-written values: both `Startgame` variants, with and without
  the finalize body, `Startgamefinalize` without missions, `Endgame` with missions.
- Truncated messages give an error, never a panic.
- `cargo xtask net-decode`: the captured QueryStartgame, Startgame and Startgamefinalize must be
  consumed to the end and re-encode byte for byte.
- `cargo xtask net-round`: a level built from the captured Startgame has the captured check values.

## UNVERIFIED

- The traitor result struct in `Endgame` and the campaign variant of `Startgame`: not in a capture
  yet. Check: record a campaign round and its end.
