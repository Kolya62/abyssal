# Networking — PvP

Phase 6 (ADR 0032, ADR 0033). The game mode `pvp`: two teams of players, each with a submarine of its own or both
in one outpost, and the combat missions that decide who wins. What a lobby round is in general: `net-round-start.md`,
`net-missions.md`; coming back: `net-respawn.md`; the lobby's screen: `net-lobby-screen.md` §8.5.

## Sources

- `BarotraumaShared/SharedSource/Events/Missions/CombatMission.cs`, `BarotraumaServer/…/CombatMission.cs`,
  `BarotraumaClient/…/CombatMission.cs`
- `BarotraumaShared/SharedSource/GameSession/GameModes/PvPMode.cs`, `MissionMode.cs`,
  `BarotraumaClient/ClientSource/GameSession/PvPMode.cs`
- `BarotraumaShared/SharedSource/GameSession/GameSession.cs` — `PerkCollection`, `StartRound`,
  `PlaceSubAtInitialPosition`, `GetPerks`, `ValidatedDisembarkPoints`
- `BarotraumaServer/ServerSource/Networking/GameServer.cs` — `TryStartGame`, `StartGame`, `AssignJobs`,
  `RefreshPvpTeamAssignments`, `AssignClientToPvpTeamMidgame`, `Update`, chat; `Voting.cs`, `RespawnManager.cs`
- `BarotraumaShared/SharedSource/Networking/RespawnManager.cs`
- `BarotraumaShared/SharedSource/Map/` — `Submarine.cs` (`FlipX`), `WayPoint.cs` (`SelectOutpostSpawnPoints`),
  `Levels/Level.cs`, `Levels/LevelObjects/LevelObjectManager.cs`, `Outposts/OutpostGenerator.cs` (`ChooseOutpost`)
- `BarotraumaShared/SharedSource/Characters/Character.cs` (stun, bodies), `Characters/Jobs/*.cs`,
  `Items/Components/Holdable/IdCard.cs`, `Items/Components/EntitySpawnerComponent.cs`, `Events/MonsterEvent.cs`,
  `Events/EventActions/AddScoreAction.cs`
- `BarotraumaShared/SharedSource/DisembarkPerks/**`
- `BarotraumaClient/ClientSource/` — `Networking/GameClient.cs`, `GameSession/RoundSummary.cs`,
  `GameSession/CrewManager.cs`, `GUI/TabMenu.cs`, `Items/Components/Machines/Sonar.cs`, `Characters/Character.cs`
- Install: `Content/MissionsPvP.xml`, `Content/disembarkperks.xml`, `Content/Map/Outposts/OutpostGenerationParameters.xml`

## 1. Teams

Team 1 is the coalition, team 2 the separatists; 0 is none. In every other mode everybody in the round is in team 1.

| Setting | Meaning |
|---|---|
| `PvpTeamSelectionMode` | `PlayerPreference`: players say what they would like, the teams are made when the round starts; `PlayerChoice`: the teams are made at once |
| `PvpAutoBalanceThreshold` | how many more players one team may have; 0: any |

A client says its preferred team with its name and first job (`net-lobby.md` §1). The server takes the three only when
the number of the name (`name_id`) has grown; so a client raises it whenever one of them changes, and starts at 1. When
the server's list shows another preferred team for the client than the list before, the client takes that over: it has
been moved. The server makes the teams anew when somebody
changes the preference, leaves the lobby, or the settings change, and once more when a round starts:

1. Everybody who plays and has a preference gets that team.
2. Only at the start: the others are drawn one after the other, each into the smaller team (team 2 if they are equal).
   The chat says `PvP.WithoutTeamWillBeRandomlyAssigned` if there are any.
3. If the teams differ by more than the threshold: at the start players drawn from the larger one change sides until
   they do not; the chat says `AutoBalance.Activating` once and `AutoBalance.PlayerMoved` for each. Their preference
   changes too. In the lobby, with `PlayerChoice`, a countdown of 10 s begins (`AutoBalance.CountdownStarted` with
   `[teamname]`, `[numberplayers]`, `[numberseconds]`), at 5 s `AutoBalance.CountdownRemaining`; then the same happens.
   It stops with `AutoBalance.CountdownCancelled` when it is no longer needed.

Who joins a running round without a team gets the preferred one if the threshold allows it, else the smaller one;
without a preference the smaller one, a drawn one if they are equal.

The client list carries how many play in each team, and per client the preferred and the real team
(`net-session-segments.md`). The original sends these texts in the server's language; Abyssal sends their keys
(`net-lobby.md` §6), so that everybody reads them in their own.

**Chat**: *team* messages reach only the sender's team. Everything else as always: radios of other teams do not hear
each other, somebody close by does. **Voice** has no rule of its own: radios and ears.

**Votes for submarines** are counted per team by preference (`vote status`: a second list for team 2). The most wanted
submarine of each team is its own; a team without votes takes the other's, or the chosen one.

## 2. The start of a round

The mission is drawn as in `net-missions.md` §2 among the types with combat missions. Without one the round does not
start. A mission's `ForceRespawnMode` changes the setting for good (Abyssal: "Decisions"). `Startgame` allows
respawning only if the mode does and every mission does (`allowrespawning`; people come back during the round only with
`MidRound`). It names the second submarine; without a choice of its own that is the first.

### 2.1 With submarines

1. Both sides load the first submarine, then the second, then the level (`LevelData` with `pvponly`: only level
   parameters made for PvP, if there are any). The second submarine has no influence on the level.
2. The first is placed at the start (`outpost-generation.md` §16.2), the second at the end of the level, by the same
   rules, and then mirrored if the mission's `FlipSecondSub` (true) says so (`submarine-format.md` §7.2), with what is
   docked to it.
3. The first and all connected to it belong to team 1, the second to team 2, their radios too.
4. Both get the initial supplies (`initial-supplies.md`: containers with `notpvp` are left out) and the extra cargo.

### 2.2 In an outpost

With `loadsubmarines="false"` there is neither submarine nor shuttle. The level is that of the mission's location type.
Its outpost is one of those with the tag of `allowoutpostselectionfromtag`: the one the setting `SelectedOutpostName`
names, else (`Random`, or it does not fit) one drawn from the synced stream among them, sorted by the number of their
file. Without `allowoutpostnpcs` nobody lives there. Both crews begin and come back at its spawn points tagged
`deathmatchteam1` and `deathmatchteam2`: one for the own job, else one for no job, else any, each drawn on its own.

### 2.3 A submarine against an outpost

`pvpoutpostdefensemission1` of the Home & Harbor DLC (`SubVsOutpostCombat`, last man standing): an outpost level with both
submarines. The first is docked to the outpost, which belongs to its team (`forceoutpostteaminmissionmode`), and the crew
begins inside (`missions.md` §6.8: outpost parameters that let a docked crew begin inside; any of the outpost's spawn
points for people that are not marked for the other team). The second waits at the end of the level, not mirrored, with its
crew aboard (`forceteam2spawninsidesub`).

### 2.4 The level

- `PvPSpawnWrecks` off: no wrecks. `PvPSpawnMonsters` off: no monster events, no Thalamus in the wrecks, and spawner
  components with `AffectedByPvPSpawnMonstersSetting` make no creatures.
- Level objects that may not stand near the start may not stand near the end either, and the other way round.
- Monster events choose one of the two submarines as the one they appear near.

### 2.5 The crews

Jobs, bots (`BotCount` per team) and spawn points are given out for each team by itself (`net-round-start.md` §8). Job
items: those for PvP instead of those for everything else, team 2 its own variant (`character-info.md` §8). Skills are
rolled from `pvplevel`. ID cards get the tag `id_team1` or `id_team2` and open nothing of the other team's submarine that
wants more than any card.

### 2.6 In the round

- Stun of humans is shortened by `PvPStunResist` (0–1).
- A round is not over because a submarine is at the end of the level.
- With respawning bodies vanish 60 s after death and leave no bag; without it as always.
- Karma is off.

## 3. Combat missions

| Attribute | Default |
|---|---|
| `allowrespawning` | false |
| `wincondition` | `KillCount` with respawning, else `LastManStanding`; also `ControlSubmarine` |
| `pointsperkill` | 0 |
| `targetsubmarinetype` | any: none; the submarine that has to be held |
| `targetsubmarinesonarlabel` | the text key of its mark, else its name |
| `flipsecondsub` | true |
| `teamname1`, `teamname2` | text keys, used if there is no `MissionTeam1/2.<text id>`; else `missionteam1/2.pvpmission` |
| `description1`, `description2`, `descriptionneutral` | used if there is no `MissionDescription1/2/Neutral.<text id>` |

Vanilla: `pvpmission` (`SubVsSubCombat`, last man standing), `outpostdeathmatch` (`OutpostCombat`, 10 points a kill, no
submarines), `kingofthehull_beaconstation` (`KingOfTheHull`, holds the beacon station in the middle of the level). The
DLC's `pvpoutpostdefensemission1` is in §2.3.

**The winning score** is the setting `WinScorePvP`. There is a score unless the condition is `LastManStanding` and a kill
is worth nothing.

### 3.1 On the server, every tick

1. **Kills**: everybody who belonged to a team in the last tick, was alive then and is dead now, counts once, with who
   killed them. With `KillCount` the other team gets `pointsperkill`.
2. The living of both teams are listed anew. A bot among them without an order to fight intruders in other submarines
   gets the order to assault the enemy, with the highest priority.
3. As long as nobody has won (state 0):
   - `LastManStanding`: both teams empty: both have lost. Else a team has lost if none of its people can act. If only
     one has lost, the other wins. If both have in the same tick: state 1 without a winner.
   - `ControlSubmarine`: once a second the team that has somebody in the target while the other has nobody gets a point.
   - A team with the winning score wins, team 1 first.
4. The winning team is written down; the state becomes its number (1 or 2). 5 s later the round ends. If in between the
   last of the winners cannot act any more nothing changes; if both teams were lost, there is no winner.

The mission is completed if there is a winner. It has no rewards outside a campaign.

`AddScoreAction` of an event: `targettag` (the team of the first character with it) or `team`, `amount` (1, may be
negative). It waits until there is a team, then adds to the score, between 0 and the winning score, if there is one.

### 3.2 Messages

Initial data: only the state. The mission message (`net-missions.md` §5.1) goes to everybody when the score, the state or
the kills change:

```text
u8 place in the list, u16 state
u16 score of team 1, u16 score of team 2
var n × (u8 session number, var deaths, var kills)   every client that has died or killed
var n × (u16 character info id, var deaths, var kills)   the same for bots
```

`EndGame` carries the winning team as `u8` (0: none).

### 3.3 Texts

The description before the round is the neutral one, later the one of the own team. `[location1]`, `[location2]`,
`[winscore]`. The success message has `[winner]` and `[loser]` with the teams' names, and is shown only if it is
translated. Lists show the mission neither as completed nor as failed while the round runs.

## 4. Coming back

As `net-respawn.md`, for each team by itself: who waits, how many are needed, the countdown, the shuttle. The settings
are the same for both. There are two shuttles if there are submarines: that of team 2 is mirrored when it is loaded and
waits above the end of the level. Both sides load that of team 1 first. The event has a part per team; `CanRespawnAgain`
of either keeps the round going without a crew. In an outpost everybody comes back at the points of §2.2, without the
equipment of a shuttle. Cabinets tagged `respawncontainer` get a second tag with the mission's type
(`respawncontainer_kingofthehull`), so supplies can be meant for one mission.

## 5. Disembark perks

Data: `campaign-ui/06-disembark-perks.md` §2. They hold in sandbox, mission and PvP, in the first two only those of team
1. The setting `DisembarkPointAllowance` is how many points a team may spend; the choice of both teams is part of the
settings block (`net-lobby.md` §4) and of the server's settings file (`SelectedCoalitionPerks`,
`SelectedSeparatistsPerks`, identifiers). What costs nothing is chosen whenever a server reads its settings.

- **Lobby**: `net-lobby-screen.md` §7.2.
- **Choosing**: the client sends both lists (`ServerSettingsPerks` packet: twice var n × u32 perk; more than there are
  perks is an error). Allowed to everybody with *manage settings*; if none of the others has that right: outside PvP to
  everybody, in PvP to everybody who wants a team in which nobody else has it.
- **Start**: a team above the allowance: the round does not start (the original says nothing, Abyssal
  `DisembarkPointsNotValid`). In a round without submarines perks neither cost nor do anything (all of them need one). A
  perk that swaps an item the submarine does not have delays the start (§5.2).
- **Applying**, after the crews have got their things, per team, perk by perk, its parts in their order: talent points for
  everybody in the crew; items into suitable containers of the place the crew begins in, first those tagged
  `prioritycontainertag`, else into crates, `max(minamount, ceil(perplayer × crew))`; the first item `targetitem` of the
  submarine becomes `replacementitem` with its usual contents; modules on every wall, or every item that takes them,
  added to the level that is there. Clients apply only the modules by themselves, and only if the end of the finalize
  message says that perks hold (always, outside campaigns).

### 5.1 Exchanged items

Vanilla has six such perks: a coilgun, chaingun or pulse laser for `turrethardpoint`, a flak cannon, double coilgun or
railgun for `largeturrethardpoint`.

- **Which**: the first item of the team's submarine, in the order of its file, whose identifier is `targetitem`. With it
  goes what is connected to it (the loader) as in the shipyard (`campaign-ui/03-upgrades-shipyard.md` §4.4). If the
  submarine has none, the original looks in what is docked to it (its shuttle, the outpost) although it has warned that
  the perk does nothing (§5.2); **not done in Abyssal**.
- **Numbers**: the server makes a new item with the first free number, then exchanges what is connected to it, tells of
  itself, and only then disappears, so that its number is free again: a later exchange may get it.
- **Message**: the item event 12 on the number of the *old* item: u16 number of the new one, u32 its kind. What belongs
  to a turret comes before the turret. A client exchanges nothing by itself, not even the loader.
- **Contents**: what the new item comes with (`spawnwithid`: shells) is made by the server a moment later and told like
  everything that appears.

Abyssal changes the submarine's document before it is loaded, on both sides, with the shipyard's rules: the new item takes
the place of the old one in the list, so everything loaded after it keeps its number, and gets its own number before the
simulation is made.

- **Server**: decides while it builds the round. New items get the numbers from 65 000 down: nothing loaded in a round
  looks for one there, and clients take any number. The old numbers stay unused for the round. The events are the first
  the server tells.
- **Client**: knows from the lobby which perks hold, so it knows which items will be exchanged, but not the new numbers.
  After its first building it enters the round and only listens: it confirms the events it hears and keeps every message.
  Once it has heard of all the exchanges it builds the round again with them, enters it, and what it has kept is carried
  out in order. Events for an old number are ignored until the event 12 for it has come. After 15 s without the server's
  word it goes on with what it knows. Nothing else is sent meanwhile, and the loading screen stays.

### 5.2 The warning before the start

- **When**: a perk of a team that is about to play has an exchange whose `targetitem` is in none of the `<Item>` elements
  of that team's submarine file (elements directly below the root). Only in rounds with submarines.
- **Server**: everybody gets `WarnStartgame`, a network struct: f32 seconds (15), name of submarine 1, list of u32 (its
  team's perks that do nothing), name of submarine 2 (the first one if there is no other), list of u32. The round begins
  after 15 s with what was chosen at the time of the warning.
- **Stopping**: any client may send `ResponseCancelStartgame` (no body). The server sends everybody `CancelStartgame` (no
  body), takes back the votes for the start, and with `AutoRestart` waits `max(AutoRestartInterval, 5 s)` from then on.
- **Client**: a message box, header `warning`, text `startgamewarning`, 0.3 × 0.4 of the screen (at least 400 × 300). In it
  a list with a line `startgamewarningformat` (`[category]`: `perkcategory.<category>`, `[perk]`, `[submarine]`) for each
  perk; an orange bar that runs out, with `startggamewarningprogress` (`[seconds]`, whole seconds); a button `Cancel`,
  which stops the round. `CancelStartgame` closes the box, and the client is not ready any more.

## 6. What the player sees

- **Score**: at the right edge under each other two lines (80 high) `score/winning score`, right-aligned in
  `SubHeadingFont` with a dark copy 2 px lower, and the sign of the team (`CoalitionIcon`, `SeparatistIcon`) at the right.
  A change flashes green, the sign pulses and `UIMessage` sounds; above 90 % of the winning score or one point below it
  the line flashes orange. Only for missions with a score.
- **Colours**: team 1 that of the style `CoalitionIcon`, team 2 that of `SeparatistIcon`.
- **Names** over the characters are always there when the character can be seen.
- **Crew list**: only the own team, under its name. **Tab menu**: both teams with name and sign; kills and deaths of
  everybody instead of their state in rounds with respawning.
- **Sonar**: with `TrackOpponentInPvP` the enemy's submarine has a mark (`enemysubmarine`, icon `submarine`). It is not
  where the submarine is, but 10 m to 100 m beside it in any direction, up to 400 m the farther away the submarine is
  (150 m to 1600 m), and finds another place every 10 to 30 s. The target of `ControlSubmarine` has a mark. Rooms and
  people aboard the other team's submarine are not on the status monitor.
- **Summary**: header `RoundSummaryRoundHasEnded`, two crews under the names of the teams, `pvpmode.victory` (green) or
  `pvpmode.defeat` (red) at the right of each; with respawning kills and deaths instead of states, sorted by kills. The
  mission's sign is a tick for those of the winning team.
- **The end** looks at the first submarine, or at the second if team 1 has won.

## Decisions (Abyssal)

- The place of a round without submarines is its outpost wherever the engine needs a main submarine.
- Modules of perks are in the submarine's document before it is loaded, on both sides: the result is the same.
- Exchanged items are in it too (§5.1). The original's server fills cabinets and loaders *before* the exchange, and what
  the old loader held is lost with it; Abyssal's fills the new loader with what it comes with first and then the
  submarine, so a new loader is never emptier than the original's.
- `ForceRespawnMode` holds for the round and does not change the server's setting: a server whose administrator wants no
  respawning would otherwise have it for good after one deathmatch.

## Checked against the original's dedicated server (2026-12-25)

A client without a window (`cargo xtask net-play --team 1`) in rounds of each mission on the original's server, with one bot
a team: the level checks were the same, every event could be read, scores, kills, both ways of coming back, the winner and
the end of the round arrived. `cargo xtask net-round --log <capture>` builds such a round anew and says where people are:
0.0 px off in the submarines' own spaces.

- A captured round of `pvpoutpostdefensemission1` whose docking-port extension had other ids than Abyssal's had 19 more
  waypoints around the outpost: one pixel at its entrance (`outpost-generation.md` §16.6 "Single precision counts here").
  Since that rule every one of its 2 456 events can be read, and the ids agree up to the first character.
- Perks: a round with a coilgun for both teams and a railgun the submarine has no mount for. The warning came with the
  railgun in both lists, the round 15 s later; the client heard of the exchanges, built the round again with the server's
  numbers, and all 2 140 events of the following 100 s could be read. **UNVERIFIED**: an original client on Abyssal's
  server (how it takes numbers around 65 000), and a server that never tells of an exchange (15 s of patience).

## Sounds

`UIMessage` with a new score; the music type `pvp` that the mission asks for in a state. Everything else belongs to what
makes it.

## Test plan

- Without the game: `abyssal-net/tests/duel_lobby.rs` (teams, balance and countdown, team chat, perks and who may choose
  them), `missions/combat_tests.rs` (scores, kills, winners), `mission_messages.rs` (the bytes of the message),
  `perks.rs` in `abyssal-content` and `abyssal-world`, the score board and the summary's panels in `abyssal-ui`.
- Install-gated: `abyssal-net/tests/duel_round_install.rs`: a round of each of the three missions with four players, equal
  level checks and item lists on all sides, a win; somebody comes back in the outpost.
- Exchanged items: `round/exchange.rs` in `abyssal-world` (which item, its loader, the numbers on both sides, a number that
  is used again) and `renumber.rs` in `abyssal-sim`; install-gated in `duel_round_install.rs`: turrets on both submarines
  with the same numbers everywhere, their shells, somebody who comes back into the round, the warning stopped and waited out.
  The warning's window: `net_warning_install.rs` in `abyssal-ui`.
- The original's dedicated server with our headless player: both build the same round.
