# Talents, part 7: multiplayer (boundary)

Pointers for the networking phase. Message layouts belong to the networking spec
(`docs/ARCHITECTURE.md` §12); nothing here is implemented in single player except the
rules marked "also single player".

## Sources

- `S/Characters/CharacterEventData.cs` (event type values),
  `V/Characters/CharacterNetworking.cs`, `C/Characters/CharacterNetworking.cs`
- `V/Characters/CharacterInfo.cs`, `C/Characters/CharacterInfo.cs` (info write/read:
  experience, additional points, refund points, reset count)
- `V/Characters/Character.cs`, `V/GameSession/GameModes/MultiPlayerCampaign.cs`,
  `V/Networking/RespawnManager.cs`, `V/Networking/GameServer.cs` (experience retention,
  remove-on-death, `LoadTalents` on spawn)
- `S/Items/ItemStatManager.cs`, `S/Items/Item.cs` (item stat event)
- `C/GUI/TalentMenu.cs` (`CanManageTalents`), `S/Networking/ClientPermissions.cs`
- `S/DisembarkPerks/PerkBehaviors/GiveTalentPointPerk.cs`

## 1. Authority

The server owns experience, talents, refund points, saved stats and item stats. Clients
run talents only where an ability or condition allows client simulation
(`03-abilities.md` §3.1, §4.3; `04-catalogue.md` "Sim"); skill gains never run on clients
(`character-info.md` §4.6).

## 2. Character entity events (type values)

| Value | Event | Direction | Content (summary) |
|---|---|---|---|
| 10 | update experience | server → clients | experience (int32), additional talent points (int32) |
| 11 | update talents | both | server → clients: count (uint16), per instance "added this round" (bool) + talent prefab numeric identifier (uint32); client → server: the talent list the client applied, the server re-checks each with viability against its own growing list and gives the viable ones (mismatch → warning) |
| 14 | update permanent stats | server → clients | count (byte), stat type (byte, `05` §3 numbering), per entry identifier, value (float), remove-on-death (bool); the client clears that type and sets each entry |
| 17 | update talent refund points | server → clients | refund points (int32); a higher value sets the client's "show reset popup" flag |
| 18 | confirm talent refund | both | client → server: request a reset (checked by the management rule §4); server → clients: run the reset |

The talent prefab numeric identifier is the prefab's hash-derived uint identifier
(prefab-with-uint-identifier rules; same on both sides for the same content). The info
record sent with a character also carries experience, additional points (ranged 0…100),
refund points (ranged 0…100) and reset count (ranged 0…100).

Item talent stats: a server-side change sends the item's whole stat map (item event
"set item stat"); the client sets entries directly.

## 3. Respawn and experience retention

- Before a respawn the server zeroes remove-on-death saved stats (`05` §2.6) and reloads
  talents on the new body (`02` §9.2).
- Flag `RetainExperienceForNewCharacter`: when a player who has it creates a new character
  (permanent death), the campaign keeps the old experience for them; at spawn the new
  character's experience becomes max(own, saved). Details: multiplayer campaign spec.
- Skill loss on death / respawn uses the ability resistances `skilllossdeath` /
  `skilllossrespawn` stored on the info at death (`05` §4.2).

## 4. Who may manage talents

Own character always; never while spectating; otherwise only bots of the same team with
the `ManageBotTalents` permission. The server applies the same rule to "update talents"
and "confirm refund" from clients (else a log line and ignore). Single player: always
allowed (also single player).

## 5. Saved stats "with bots"

`MaxAttachableCount` uses the maximum over the session's bots in multiplayer
(`05` §2.2); single player uses the character's own value.

## 6. Disembark perks

`GiveTalentPointPerk amount` (vanilla `talentpoints` 3, `talentpointsadvanced` 2,
`talentpointselite` 3): at round start every character of the team gets `amount`
additional talent points (`01` §2.3). Disembark perks are a multiplayer (PvP/campaign
lobby) feature; specified with the perks later (`ledger/disembarkperks.toml`).
