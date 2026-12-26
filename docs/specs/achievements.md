# Achievements and statistics

What the game tells Steam about the player's deeds: achievements that are given once, and numbers that
add up. Who decides, when, and who gets it. How Abyssal reaches Steam is in `net-steam.md` §11.

## Sources

Reference source:

- `Barotrauma/BarotraumaShared/SharedSource/AchievementManager.cs`, `CachedDistance.cs`,
  `Steam/SteamManager.cs`, `Characters/CauseOfDeath.cs`
- `Libraries/BarotraumaLibs/BarotraumaCore/Achievements/AchievementStats.cs`
- the places that call it: `Characters/Character.cs`, `Characters/Health/CharacterHealth.cs`,
  `Characters/Animation/HumanoidAnimController.cs`, `Items/Components/Repairable.cs`,
  `Items/Components/Signal/ButtonTerminal.cs`, `GameSession/GameSession.cs`,
  `GameSession/Data/CampaignMetadata.cs`, `GameSession/GameModes/CampaignMode.cs` (all shared);
  `GameMain.cs`, `Screens/CampaignEndScreen.cs`, `Screens/SubEditorScreen.cs`, `DebugConsole.cs`,
  `Networking/GameClient.cs` (client); `Networking/GameServer.cs`, `Traitors/TraitorManager.cs` (server)
- `Libraries/Facepunch.Steamworks/SteamUserStats.cs`, `Structs/Achievement.cs`,
  `Generated/Interfaces/ISteamUserStats.cs`: only facts about Steam's interface
- the install: `achievementidentifier` of missions, `achievementonreceived` / `achievementonremoved` of
  afflictions, `UnlockKillAchievementForWholeCrew` of species

## 1. Who decides

- **Alone**: the player's own game. Only the character the player controls at that moment earns
  something, unless a rule below says "everybody".
- **On a server**: the server, for every client. It tells the client, and the client tells Steam. A client
  decides nothing about the round, except the kilometres (§6.2) and the end of the campaign (§6.4). A
  player who hosts is a client of their own server.
- The server tells one client the same achievement only once, as long as the client is connected.

Achievements have fixed identifiers. The game asks for many more than there are: `kill<species>` for
everything that dies, `<job>round` for every job. Only the known ones (§2) go to Steam; the others are
nothing. Identifiers compare without case.

**Nothing is given** (neither achievements nor numbers)

- once cheats have been on, until the program is restarted (`debug-console.md` §8): switched on in the
  console, by the server a client is on (§5.3), or by loading a campaign that has been cheated in;
- in the test mode of the submarine editor, and while an editor is on the screen.

Mods do not switch achievements off.

## 2. The known achievements

`abandonedoutpostassassinate` `abandonedoutpostdestroyhumans` `abandonedoutpostdestroymonsters`
`abandonedoutpostrescue` `abyssbeckons` `ancientnovelty` `artifactmission` `ascension`
`assistantround` `beaconmission` `campaigncompleted` `campaignmetadata_clownspecialhire1_hired_true`
`campaignmetadata_coalitionspecialhire1_hired_true` `campaignmetadata_coalitionspecialhire2_hired_true`
`campaignmetadata_huskcultspecialhire1_hired_true` `campaignmetadata_pathofthebikehorn_7`
`campaignmetadata_separatistspecialhire1_hired_true` `campaignmetadata_separatistspecialhire2_hired_true`
`captainround` `cargomission` `clearruin` `clowncostume` `combatmission1` `combatmission2`
`combatmissioncoalitionvsseparatists` `combatmissionseparatistsvscoalition` `crewaway`
`discovercoldcaverns` `discovereuropanridge` `discoverhydrothermalwastes` `discovertheaphoticplateau`
`discoverthegreatsea` `engineerround` `escortmission` `europasfinest` `genocide` `getoutalive` `healcrit`
`healhusk` `healopiateaddiction` `killcharybdis` `killclown` `killcrawlerbroodmother` `killendworm`
`killhammerhead` `killlatcher` `killmantis` `killmoloch` `killnuke` `killpoison` `killspineling_giant`
`killtool` `killtraitor` `kingofthehull` `lastmanstanding` `lonesailor` `maxintensity` `mechanicround`
`medicaldoctorround` `miningmission` `nestmission` `nodamagerun` `repairdevice` `salvagewreckmission`
`scanruin` `securityofficerround` `subdeep` `subeditor24h` `subhighvelocity` `survivecrushdepth`
`survivereactormeltdown` `traitorwin` `travel10` `travel100` `whatsmirksbelow` `xenocide`

The game never asks for `travel10`, `travel100`, `xenocide`, `genocide` and `subeditor24h`: Steam gives them
itself when the number they belong to (§6) is high enough.

## 3. What happens in a round

"Conscious": alive and not unconscious. "Everybody": every client; alone, the player. "Everybody with a
character": the same, but somebody who controls or controlled no character gets nothing; a dead one counts.

### 3.1 At once

| When | Achievement | Who |
|---|---|---|
| a machine that had been broken (`repair.md` §7.5) is repaired to the full | `repairdevice` | the fixer |
| a button terminal sends its signal for somebody, and the item is `alienterminal` or `alienterminal_new` with a condition of 0 | `ancientnovelty` | who pressed |
| a character gets an affliction it did not have (not one that only grows, not one with no strength left after resistances, not one read from a save) | the affliction's `achievementonreceived` | that character |
| an affliction's strength has reached 0: by a treatment that takes all that is left, or in the regular pass over the afflictions (`character-health.md`) | the affliction's `achievementonremoved` | that character |
| resuscitation brings somebody back from the critical state, at the same point as the skill for it, at most every 10 s (`cpr-and-dragging.md`) | `healcrit` | who does it |
| a value of the campaign's memory is written (`event-actions.md`), whatever it was before; not when a save is read | `campaignmetadata_<name>_<value>`; true and false are written as words | everybody |

### 3.2 Somebody dies

After the talents have answered the death. The **killer** is that of the cause of death. The **source** is the last
thing that harmed the victim: an item, a character, a submarine or nothing.

1. The number `monsterskilled` or `humanskilled` grows by one for the killer, if it is not the victim itself. Human is the
   species `human`.
2. `kill<species>`. If the species ends in `boss` or `_m`, also the name without it (every occurrence is taken out). All
   these go to **everybody with a character** instead of the killer alone if the killer belongs to the crew
   (`round-flow.md`: the crew's list, on a server also the living characters of the clients) and either the player is
   alone in a campaign or the species says `UnlockKillAchievementForWholeCrew`.
   (With a room around the victim the game also asks for `…indoors`; none of those is known.)
3. On a server, campaign, respawn mode *Permadeath*: the species `Jove` gives `europasfinest` to every client whose
   character lives.
4. The victim wears `clownmask` and `clowncostume` and has not killed itself: `killclown` to the killer; if the victim
   also has the affliction `psychosis`, `whatsmirksbelow`.
5. The victim has the affliction `psychoclown` and is in a room of a beacon station: `whatsmirksbelow` to the killer.
6. The victim has the affliction `morbusinepoisoning`: `killpoison` to the killer.
7. The source is an item: with the tag `tool`, `killtool`; otherwise, if it is `morbusine`, `killpoison`; otherwise, if
   its prefab has the tag `nuclearexplosive`, `killnuke`. To the killer.
8. On a server with respawn mode *Permadeath*, unless the character died because its player left: `abyssbeckons` to
   the victim.
9. On a server, the victim is the traitor of a task that runs (helpers do not count): `killtraitor` to the killer.

"Wears" is: has it in a slot that is not a plain one, found by identifier or tag. "Has an affliction": there is one with
that identifier, whatever its strength.

### 3.3 Once a second

While a level is loaded and its round is on the screen:

1. The intensity of the event manager is above 0.99: `maxintensity` to everybody whose character is conscious.
2. After the first 30 s of the round, for every living character: if its submarine is at damage depth, or it is deeper than
   the level's crush depth itself, it has **been too deep**. Otherwise, if it has been too deep and is now more than 500 m
   above the level's crush depth: `survivecrushdepth`.
3. For every submarine: a reactor that stood in a submarine of the players at the start of the round with some condition,
   and now has none, makes every living character inside a **witness of the meltdown** (those who come later as well).
4. For every submarine: faster than 50 km/h sideways gives `subhighvelocity`, deeper than 5000 m after the first 30 s gives
   `subdeep`, to everybody whose character is conscious and inside. One metre is 100 pixels.
5. For the character of every player: `clownmask` and `clowngear` worn (identifier or tag): `clowncostume`.
6. For the character of every player that is a human outside any submarine: more than 500 m from the crew's submarine gives
   `crewaway`. The distance is the longer one of the straight line and the way along the waypoints outside, if there is a
   way. The way is looked up again at the earliest 1–5 s after the last time, and only if one of its ends has moved by
   more than 500 pixels.

Points 1–4 need the round's data, which exists from its start to its end. Points 5 and 6 also run without a level.

"The submarine was damaged" is asked here as well, but in the original it only looks at walls **without** a body, which
cannot leak. So it is never damaged in practice, and `nodamagerun` (§4) asks for no more than that nobody has died.
Abyssal does the same.

## 4. The end of a round

Nothing if the player leaves (main menu, loading an older save, retry), or if cheats are on. Otherwise, after the
missions have ended:

1. Kilometres (§6.2); then the numbers are stored.
2. Not on a client, for every mission (`missions.md`):
   - a fight between teams that somebody has won: `<achievement><number of the team>` and `<achievement>` to everybody whose
     character is conscious and on that team;
   - any other that is completed: `<achievement>`, alone to the player, on a server to everybody with a character.
3. The crew's submarine is at the exit at the level's end (`round-flow.md` §7):
   - nobody has died in the round (whoever left does not count): `nodamagerun`, alone to the player, on a server to
     everybody whose character lives;
   - a reactor has melted down with somebody inside: alone `survivereactormeltdown` to the player; on a server to every
     living witness;
   - **those who made it** are the living characters of the players' teams that no monster's mind moves, inside the crew's
     submarine, one docked to it, or the outpost at the end. If it is a single one: `lastmanstanding` if somebody has
     died; otherwise `lonesailor` if there was nobody else to begin with (alone: the crew's list has one character; on a
     server: no other character, dead or alive, is of the same team without being a monster);
   - each of them that has been too deep gets `survivecrushdepth`, and each with a job `<job>round`.

## 5. Elsewhere

### 5.1 The start of a round

In a campaign: `discover<biome>` to everybody, the biome's identifier without spaces. On a server with respawn mode
*Permadeath*, the biome `europanridge` also gives `getoutalive` to each client whose account has not lost a character for good
in this campaign.

### 5.2 Traitors

On a server, when the round's results are made: a task that is completed, and whose traitor was not found out, gives
`traitorwin` to the traitor and each helper (`net-traitors.md` §6).

### 5.3 The messages

| Message | Body | Meaning |
|---|---|---|
| `Achievement` (5) | the identifier as a string | the client passes it on to Steam if it is known |
| `AchievementStat` (6) | struct: the number as an enum with 7 values in the order `GameLaunchCount`, `MonstersKilled`, `HumansKilled`, `KMsTraveled`, `HoursInEditor`, `MetersTraveled`, `MinutesInEditor`; a float | the client adds it to the number |
| `DebugValues` (7) | one bit: cheats are on; a float: the growth multiplier of plants | cheats that come on switch the achievements off, with a message box |

All reliable. `DebugValues` is sent to every new client, and to all when it changes.

## 6. Numbers

| Name at Steam | Kind | Grows |
|---|---|---|
| `gamelaunchcount` | whole | by 1 each time the game starts with Steam; stored at once |
| `monsterskilled`, `humanskilled` | whole | §3.2 |
| `kmstraveled` | fraction | §6.2 |
| `hoursineditor` | fraction | by the hours the submarine editor was open, when it is left (also for a test round) |

### 6.1 Adding and storing

Steam knows no "add": the value is read, added to and written. The kind the game assumes and the kind Steam has need not
agree: if a number cannot be written as a fraction it is written as a whole one. What is written stays on the
machine until it is stored. That happens at the end of a round (§4), with every achievement, and when the library shuts
down.

### 6.2 Kilometres

When a round ends with the crew's submarine at the exit at the level's end: the level's width in kilometres. Alone that is
enough. A client needs a living character in the crew's submarine or in the outpost at the end; the client works this out
itself.

### 6.3 Giving an achievement

Whoever has it already gets nothing. Setting it and storing makes Steam show its notice. An identifier Steam does not
have is a line in the log. The game asks Steam for the same achievement only once in a run if Steam has taken it.

### 6.4 The end of the campaign

The screen that shows the end of the campaign gives `campaigncompleted` to the player in front of it, alone or on a server.

## 7. Abyssal's design

- `abyssal-sim`, `sim/feats.rs`: collects what §3 describes as **feats** (what, and who gets it) while somebody wants to know;
  without that it costs nothing. It knows the list of §2 and drops everything else.
- `abyssal-world`, `campaign/feats.rs`: the start and the end of a round (§4, §5.1), the campaign's memory.
- `abyssal-net`: the server gives each client its share, the client session passes on what comes.
- `abyssal-steam`: reads and writes achievements and numbers.
- `abyssal`, `play/honours.rs`: the one place that talks to Steam about them. It knows whether cheats are on and whether
  the player wants achievements at all. `view/cheating.rs` keeps the console, the campaign's mark and it in step.

**Choices**

- The setting "Steam achievements" (`online.achievements`, on). Off: nothing is written, not even `gamelaunchcount`.
- `--dev` counts as cheating: its keys move the player around. Runs that make a picture or follow a script do not start
  Steam at all.
- Cheats in the console need `enablecheats` in a campaign, as in the original; only the test mode and `--dev` go without.
  A campaign in which they were switched on is marked in its save, and brings them back when it is loaded.
- When a server switches cheats on, a line in the chat says so instead of a message box.
- The way of §3.3 point 6 is looked up again after 3 s instead of a random time.
- The console commands `listachievements`, `unlockachievement` and `resetachievement` are not there: the first shows what
  Steam shows better, the second does nothing in the original either because cheats are on, the third is for testers.
- Numbers of the editor and kills of an interrupted round are stored when the library shuts down, and at the latest with
  the next round's end.
- Steam's timeline (`SteamTimelineManager.cs`) is not reproduced.

## 8. What was checked, and what is UNVERIFIED

With the real Steam, only reading (`cargo xtask steam-check <install> --start --achievements`, 2026-12-26): the game has
76 achievements there, the ones of §2 and no others. The launches and kills are whole numbers, the kilometres and
hours fractions; the metres and minutes of §5.3 are unknown to Steam.

With the user's word one was earned on their account on 2026-12-26: the first round of a new campaign gave `discovercoldcaverns`, and
`steam-check` read it back from Steam after the game had ended.

| UNVERIFIED | How to check |
|---|---|
| That Steam's notice shows over the game's window | look when one is earned; the try below ran on an invisible screen |
| The kills, kilometres and hours arrive as numbers | compare them on the account before and after; writes to it, so only with the user's word |
| That an original server's messages are read right | join one and earn something; `xtask net-play` reports them |

## 9. Test plan

- Hand-made rounds: each row of §3.1 and each number of §3.2 alone and on a server, §3.3 with a level, §4 with and without
  casualties, one and two survivors.
- The bytes of the three messages of §5.3; a client that gets an unknown identifier; cheats that come on.
- The stand-in for Steam: a second request for the same achievement, whole and fractional numbers, storing.
- Nothing is written with the setting off, with cheats, in the test mode.
