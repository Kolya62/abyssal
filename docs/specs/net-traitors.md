# Traitors

In a multiplayer round one player (sometimes with helpers) may secretly get a task against the crew. The tasks are
scripted events of their own kind; a manager on the server chooses the event and the player. The crew can accuse
somebody.

Sources (relative to the reference repo's `Barotrauma/`; `S/` = `BarotraumaShared/SharedSource/`, `V/` =
`BarotraumaServer/ServerSource/`, `C/` = `BarotraumaClient/ClientSource/`):

- `V/Traitors/TraitorManager.cs`, `S/Traitors/TraitorManager.cs`, `C/Traitors/TraitorManager.cs`
- `S/Traitors/TraitorEvent.cs`, `S/Traitors/TraitorEventPrefab.cs`
- `S/Events/EventActions/CheckTraitorEventStateAction.cs`, `CheckTraitorVoteAction.cs`, `SetEventStateAction.cs`,
  `TagAction.cs`, `EventLogAction.cs`
- `V/Networking/GameServer.cs` (start and end of rounds), `V/Networking/Voting.cs`, `C/Networking/Voting.cs`,
  `V/Networking/RespawnManager.cs`, `V/Characters/Character.cs`, `V/Events/Missions/Mission.cs`,
  `S/Characters/Jobs/Job.cs`, `S/GameSession/GameSession.cs`,
  `V/GameSession/GameModes/MultiPlayerCampaign.cs`
- `C/GameSession/CrewManager.cs`, `C/GameSession/RoundSummary.cs`, `C/Events/EventLog.cs`,
  `C/GameSession/HintManager.cs`
- Data: `Content/Events/TraitorEvents.xml` (35 events), texts `traitor.*`, `KilledByTraitorNotification`,
  `TraitorRespawnMessage`

Settings (`net-lobby.md` §3): `TraitorProbability` (0–1), `TraitorDangerLevel` (1–3), `TraitorsMinPlayerCount`,
`MinPercentageOfPlayersForTraitorAccusation`. *Traitors are on* means: a multiplayer round and a probability above 0.

## 1. The event's data

`TraitorEvent` is a scripted event (`events.md` §9) with these attributes besides the usual ones:

| Attribute | Kind | Default | Meaning |
|---|---|---|---|
| `dangerlevel` | int | 1 | 1–3 |
| `requiredpreviousdangerlevel` | int | danger − 1 | 0–2; an event at least this dangerous must have been chosen before (campaign) |
| `requirepreviousdangerlevelcompleted` | bool | false | only as a follow-up |
| `minplayercount` | int | 0 | players with a character |
| `secondarytraitoramount` | int | 0 | helpers, at least |
| `secondarytraitorpercentage` | float | 0 | helpers, in percent of the possible ones |
| `allowaccusingsecondarytraitor` | bool | true | accusing a helper is right too |
| `moneypenaltyforunfoundedtraitoraccusation` | int | 100 | |
| `requiredcompletedtags` | list | – | follow-up of an event with one of these tags or identifiers |
| `stealpercentageofexperience` | float | 0 | §6 |
| `ischainable` | bool | true | whoever completes it gets a more dangerous one next time |

Children that are data, no actions: `Icon`, `ReputationRequirement`, `MissionRequirement`, `LevelRequirement`.

- **Reputation** (`faction`, `reputation="<operator> <number or faction>"`): only asked in a campaign. An
  unknown faction fails. Matches original behaviour: a comparison with another faction compares the first with
  itself. Vanilla uses none.
- **Mission** (`missionidentifier`, else `missiontag`, else `missiontype`): one of the round's missions matches. All
  requirements must be met.
- **Level** (`leveltype` = `LocationConnection`, `Outpost`, `Any`; `locationtype` list; `mindifficulty` = 0;
  `mindifficultyincampaign` = max(`mindifficulty`, 5); children `ItemConditional`): kind of level, difficulty (the
  second one in a campaign), type of the start location (no start location: only without a list), and one item of
  the round meets all conditionals together. All must be met. An event without any is for levels between locations.

## 2. When

At the start of a round: enabled with the chance `TraitorProbability`; timer := 60 to 200 s; nothing has begun yet, no
results. While it is enabled and nothing has begun, every tick:

1. Between locations, once the submarine is beyond the middle of the level (x > width ÷ 2): timer := min(timer, 10 s).
2. timer −= dt; go on when it is below 0.
3. Choose (§3). If that fails, the timer starts anew: somebody may still join.

## 3. What, and who

A client is *possible* if it has a character that is neither gone nor incapacitated, and no event of its own running.

1. Fewer possible clients than `TraitorsMinPlayerCount`: fail.
2. The suitable events: the level fits as for any event (`events.md`; whose place it is does not matter, though it
   does for other events), §1's requirements, danger ≤
   `TraitorDangerLevel`, clients with a character ≥ `minplayercount`. None: fail.
3. **Follow-up**: over the earlier events (§7), newest first, only the newest of each player: if it was completed, is
   chainable, and its player is possible now: a random suitable event with a required tag that is the identifier or
   a tag of the earlier one; else a random suitable one without required tags, of higher danger and the same
   faction. Found: that player gets it, done.
4. Otherwise by weight among the suitable ones. In a campaign only those without required tags, and of danger 1 or
   (no `requirepreviousdangerlevelcompleted`, and `requiredpreviousdangerlevel` is 0 or an event at least that
   dangerous is among the earlier ones); if that leaves none, among all suitable ones after all, with a line in the log.
   Weight = `commonness` × f², with f = 1 if the event is not among the earlier ones, else clamp(n ÷ 10, 0, 1), n = 1
   for the newest.
5. The traitor: by weight among the possible clients, weight f² of the client in the same way (1 when new).
   Nobody: an error, fail.

**Beginning**: helpers are drawn (possible clients without the traitor; amount = max(⌈count × percentage ÷ 100⌉,
`secondarytraitoramount`), at most as many as there are, with an error if that is less). The characters are marked as
traitors. The event's targets: `traitor` (the one), `secondarytraitor` and `secondarytraitor<i>` from 0,
`anytraitor` (all of them), and found anew each time: `nontraitor` (players and bots of the traitor's team, neither
traitors nor incapacitated), `nontraitorplayer` (players of a player team, likewise). The event becomes active, beside
all other events. The log gets the names and the event.

Texts of the event may contain `[traitor]` (the player's name), `[target]` (the shown name of the first target
`target`, else `none`) and `[codeword]` (the text `traitor.codeword`, drawn once per event: it has many variants).

## 4. What clients are told

Header `TRAITOR_MESSAGE`, reliable, to the traitor (not to the helpers), at the start and whenever the event's state
changes:

```text
u8      state: 0 incomplete, 1 completed, 2 failed
string  the event's identifier
```

The client marks its own character as a traitor and ignores the content. Without a character: an error, no more.
Everything else goes the way of all events: entries, objectives, conversations, state (`event-actions.md`,
`events.md` §12). An entry of the event log of a traitor event also goes to the server's log.

What being a traitor changes: sabotage in the repair window, on the server as well (`repair.md`); recipes with
`hidefornontraitors`; the hint `assignedastraitor`; karma (`net-karma.md`); items tagged `traitormissionitem` are not
found by the status monitor's search.

## 5. Accusing

With traitors on, the crew list shows a tick box (style `TraitorVoteButton`) at the right of each player's row, not
at one's own, and only while one's own character lives; tool tip `traitor.blamebutton` (bright) and, on the next line,
`traitor.blamebutton.tooltip`. Ticking it clears the others and votes; clearing it takes the vote back.

Vote type `Traitor`: `i32` the client's session id, 0 for nobody. The server takes it from players in the game with
a character. If the accused has a character, the accuser says so on the radio: `traitor.blamebutton.dialog` with
`[name]`, through the spam filter like any message (the vote counts either way).

The **accused** is the client with the most votes, counting only voters whose character lives, if these are at least
`MinPercentageOfPlayersForTraitorAccusation` percent of all clients. `CheckTraitorVoteAction` asks whether the accused's
character is among its target.

## 6. The end of the round

After the events' own end actions and the missions, and before the mode ends:

1. Results: session id of the accused (0: nobody), whether they were right (the traitor, or a helper if allowed),
   whether the event is completed, the penalty (an accused who is innocent: §1; else 0), the event.
2. In a campaign the penalty is taken from the crew's account, if it has that much.
3. Not completed counts as failed. Accused rightly counts as failed too: no reward, no follow-up.
4. The event goes to the earlier ones (at most 10, the oldest go).

The results go to all clients in the end message (`net-round-start.md`) as a struct (`net-serialize.md`: the two
bools lie in its bit field; `TraitorResults` in `round_messages.rs`):

```text
u8      session id of the accused
bool    accused rightly
bool    completed
i32     penalty
string  the event's identifier
```

The **summary** shows, if somebody was accused, as the first entry of the crew list a mission-like entry with the icon
`TraitorMissionIcon` in red, ticked or crossed by whether it was right: `traitor.blameresult` `[name]`; then
`traitor.blameresult.correct.objectivesuccessful`, `….correct.objectivefailed` or `traitor.blameresult.failure`; then, with a
penalty, `traitor.blameresult.failure.penalty` `[money]`. The accused's own row has the style `TraitorVoteButton` as a
picture at the right, with the tool tip `traitor.blameresult`, fading in and pulsing once. The entry of the event in the
list of missions and events shows the result instead of its state.

**Experience** of missions: the traitor and helpers of a *completed* event (if their player is still there) steal
`stealpercentageofexperience` percent. The sum is capped at 100 by dividing each by the sum (matches original
behaviour: the shares are then fractions of 1, not of 100, so that hardly anything arrives). A thief gets its own gain
+ gain × (number of the crew who are no thieves) × share ÷ 100; everybody else loses the sum's percentage.

## 7. In the save

The campaign save's `TraitorManager` (`save-format.md`, `net-campaign.md`) has one child `PreviousTraitorEvent` per
earlier event, oldest first: `id`, `state` (`Incomplete`, `Completed`, `Failed`), `accountid` (or `steamid`), `address` (or
`endpoint`). An unknown event is an error and is skipped. Players are recognized by account, else by address.

## 8. Elsewhere

- A security officer gets an item with the tag `traitorguidelinesforsecurity` at the start, with traitors on.
- A player killed by a traitor sees `KilledByTraitorNotification` as a box in the game.
- A traitor who comes back with a new character is told `TraitorRespawnMessage` in a box. The new character is no
  traitor; the event goes on.
- Beacon missions leave the reactor out of the items to be repaired only without traitors.
- The report `reporttraitor` (`traitormodeonly`) exists with traitors on.
- Hints `traitorsonboard`, `traitorsonboard2` at the start of a round with traitors on.
- Console: `triggertraitorevent [event]` (with an event: starts it now for a random possible player; without: skips the
  delay), `traitorlist` (event, state, player, helpers), also for clients with the permission.

## Sounds

Those of the events' actions and of the interface.

## Implementation status (Abyssal)

Not there: the hints `traitorsonboard` at the start of a round; the reactor of a beacon station does not break with
traitors on; achievements. A round without a mission shows the word that there was none as the first line of the list,
without its picture, when there are logged events below it.

## Verification

- Unit tests of §3 with hand-written events and players, of §5 and §6.
- Install-gated (`traitor_round_install.rs`): every one of the 35 events begins and runs a while beside the others in a
  round of three clients, all of their actions exist, no message is unreadable; in another round one of three is the
  traitor, nobody else learns it, the two others accuse them, and the results say so.
- In our own game (2026-12-25): the button and its line in the chat, the talk that makes somebody a traitor, the objective, the
  event in the tab menu, the summary after a wrong accusation with its penalty.
- Not tried: an original client as the traitor, or accusing one.
- **UNVERIFIED** in the running game: the pulsing of the picture in the summary's row.
