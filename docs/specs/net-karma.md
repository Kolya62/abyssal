# Karma

The server's judgement of how a player treats the submarine and the crew: 0 (worst) to 100. Low karma brings an
affliction, keeps the player from some jobs, and in the end throws them out. Only the server computes it.

Sources (relative to the reference repo's `Barotrauma/`; `S/` = `BarotraumaShared/SharedSource/`, `V/` =
`BarotraumaServer/ServerSource/`, `C/` = `BarotraumaClient/ClientSource/`):

- `S/Networking/KarmaManager.cs`, `V/Networking/KarmaManager.cs`, `C/Networking/KarmaManager.cs`
- `V/Networking/Client.cs` (range, immunity, when others are told), `V/Networking/GameServer.cs` (returning
  players, kicks, end of a round, the client list, jobs), `S/Networking/NetworkMember.cs` (colour of names in the log)
- The places of §3: `V/Characters/Character.cs`, `S/Characters/Character.cs`,
  `S/Characters/Health/CharacterHealth.cs`, `S/StatusEffects/StatusEffect.cs`, `V/Map/Structure.cs`,
  `S/Map/Structure.cs`, `S/Items/Components/Repairable.cs`, `S/Items/Components/Machines/Reactor.cs`,
  `S/Items/Components/Signal/Wire.cs`, `V/Items/Components/Signal/ConnectionPanel.cs`,
  `S/Items/Components/Holdable/RepairTool.cs`, `S/Items/Inventory.cs`, `V/Items/Inventory.cs`,
  `S/Items/ItemInventory.cs`, `S/Map/Creatures/BallastFloraBehavior.cs`, `V/Networking/ChatMessage.cs`
- `V/DebugConsole.cs` (commands), `V/Networking/ServerSettings.cs`, `S/Networking/ServerSettings.cs`
- Data: `Data/karmasettings.xml`, `Content/Afflictions.xml`, texts `karma*`

## 1. The value

- Starts at 100. A player who comes back (`net-connection.md`, known players) has what they left with, and
  their number of karma kicks.
- It exists only while the setting `KarmaEnabled` is on and the round is no PvP. Otherwise it reads 100
  and nothing changes it. With the permission `KarmaImmunity` it reads 100 too, but goes on changing.
- Kept within 0–100. The client list is sent anew when the value has moved by 10 or more since the
  last time it was sent for this reason. In that list a player sees everybody's true karma with the
  permission `ServerLog`, else 100 for all.
- Being kicked for karma, or banned for anything, lifts it to at least 50, so that whoever is let in
  again does not fly out at once.

## 2. Settings and presets

The 32 karma rules are server settings like the others on the wire (`net-lobby.md` §3, §4), but are not in the
settings file: `Data/karmasettings.xml` holds presets, each an element with `name` and one attribute per rule.
A rule a preset does not name has the default of the table in `server_settings.rs`, not the value it had before.

- The setting `KarmaPreset` names the preset, in any case. Changing it on the server loads all rules of that
  preset. An unknown name means the preset `custom`; without that nothing changes.
- With the preset `custom`, changed rules are written back to it when the settings are saved.
- Abyssal reads the install's file and writes `custom` into its own `karmasettings.xml` beside its server
  settings, which then goes first.

The number of allowed wire disconnections is never below 0.

## 3. What changes it

Every change is told for the character who did it, and counts only if a player controls that character. All of
them are halved while that character wears both a clown mask and a clown costume (`clownmask`, `clowncostume`).
`dt` is the time of the tick. Rule names as in the settings.

### 3.1 Hurting and healing somebody

Told with the target, the one who did it, the damage (negative: healed) and the stun, when

- a limb is damaged by an attack by somebody else (`character-health.md`, after the damage is applied): the
  damage of the result, the stun of the attack, and the afflictions applied;
- a status effect with a user reduces afflictions, the target lives and the effect may teach medicine: the
  change of vitality, negated. For reductions that go on over time (`<ReduceAffliction>` with a duration) the
  teaching does not matter;
- an affliction reaches its flat karma threshold (`character-health.md` §7.4): the flat change, negated.

In this order:

1. Nothing when either is missing, both are the same, or the target is dead or gone.
2. *Enemies* are: a target with the AI of a monster; different teams; a traitor on either side; one of
   the two infected by the husk or turned, and the other not.
3. For each applied affliction with a karma change of its own: damage −= change × strength.
4. If damage > 0 and the target is a player: the target remembers *now* as the last attack by this character.
5. If the one who did it is a player who remembers an attack by the target within `AllowedRetaliationTime`
   seconds: damage := min(damage, 0), stun := 0.
6. The target wears the clown's mask and costume: damage and stun are halved.
7. damage > 0, the target is aiming and holds a melee or ranged weapon: both are halved.
8. damage > 0 and the target is a player: damage × clamp(target's karma / 50, 0, 1).
9. Enemies: damage > 0 brings damage × `DamageEnemyKarmaIncrease`, twice as much for a `securityofficer`.
   Healing an enemy changes nothing.
10. Not enemies:
    - stun > 0, done by a player: time and amount go into a list of the past minute. With two entries or
      more: the sum of amount ÷ seconds since the entry before (for the first entry: until the second). If that
      is above `StunFriendlyKarmaDecreaseThreshold`, or the factor is above 1 already:
      −`StunFriendlyKarmaDecrease` × factor, and the factor doubles. It is 1 again once the list is empty
      (§5). Entries of the same moment divide by zero, which counts as far above the threshold.
    - damage > 0: −damage × `DamageFriendlyKarmaDecrease`; else +(−damage) × `HealFriendlyKarmaIncrease`,
      twice as much for a `medicaldoctor`.

### 3.2 Walls

Told with the change of a wall section's damage (negative: repaired) and who caused it, after clamping. Only
walls of a submarine of the same team as the character count.

- Damage: not for traitors, not when `StructureDamageKarmaDecrease` is 0. A player's damage is cut so that the
  karma lost for it in one second stays within `MaxStructureDamageKarmaDecreasePerSecond`: *used* is the larger of
  the damage counted in the running second and that of the second before. If used + damage ≥ limit ÷ decrease,
  what is above it is dropped. Then −damage × `StructureDamageKarmaDecrease`.
- Repair: +amount × `StructureRepairKarmaIncrease`, twice as much for a `mechanic`.

### 3.3 Machines

- **Repairing** an item, per tick: added condition × `ItemRepairKarmaIncrease`, twice as much with the
  skills the repair requires. Not for repairs that take no time.
- **Reactor too hot** (temperature above the optimum, its fire timer above min(5 s, half the fire delay)):
  −`ReactorOverheatKarmaDecrease` × dt for whoever is to blame. **Meltdown**: −`ReactorMeltdownKarmaDecrease`.
  Both only if the reactor is in a submarine of the character's team or of friendly people.
  Who is to blame: `reactor.md` §10.2. It is a player, not a character: whoever they control now.
- **Wires**: a wire loses its last connection to a panel through a player's rewiring, or is taken off
  altogether by them. The wire is remembered with the time, once per wire. See §4.
- **Fire**: +`ExtinguishFireKarmaIncrease` × dt for each real fire within the extinguisher's reach.
- **Ballast flora**: applied damage to a branch × `BallastFloraKarmaIncrease` (regrown: negative).
- **Steering**: §4.

### 3.4 Items

**Taking from a body**: an item goes from the inventory of a character (or something in it) to another
character's, or is dropped from there by somebody else. It counts when both are on the same team, neither is a
traitor, the owner lives and is stunned, unconscious or handcuffed, and the owner is a player, or, with
`DangerousItemStealBots`, has an AI. The item itself is looked at first, then what it contains, directly:
the first one that is an identity card or a weapon (combat priority above 10, or the tag `weapon`). A card with the
taker's own name in its `name:` tag costs nothing. Else with d = `DangerousItemStealKarmaDecrease` (nothing if 0):

- range from d − 10 to d + 10, moved up so that it does not begin below 0;
- position: clamp((owner's karma − taker's karma) ÷ 50, −1, 1), from −1 (start) to 1 (end); a bot counts as 50;
- half for a `securityofficer` who takes a weapon.

**Oxygen in a welder**: a player, not a traitor, puts something with the tag `oxygensource` into an item with the
identifier `weldingfuel`. −min(d × n, `MaxDangerousItemContainKarmaDecrease`), where d =
`DangerousItemContainKarmaDecrease` and n = how often this player has done so before this round, or 1 when
`IsDangerousItemContainKarmaDecreaseIncremental` is off. The first time is therefore free. The game has no
such item (`weldingfuel` is the *tag* of its fuel tanks, and the welding tool has neither), so this only ever
concerns mods.

### 3.5 Chat

The spam filter (`chat.md`) stops a message: −`SpamFilterKarmaDecrease`, at once and without the clown's half.

## 4. Every tick, for a player with a living character

1. Karma above `KarmaDecayThreshold`: −`KarmaDecay` × dt. Else below `KarmaIncreaseThreshold`:
   +`KarmaIncrease` × dt.
2. **Space herpes** in steps, so that nobody can read the exact value off it, with h = `HerpesThreshold`: below
   h ÷ 2: 100; below 0.75 h: 60; below h: 30; else 0. Not there yet and above 0: the affliction `spaceherpes` is
   applied, the log says so, the client list is sent. There already: its strength is set; at 0 the
   inverted controls it brings (type `invertcontrols`) are reduced by 100 as well.
3. More wires remembered than `AllowedWireDisconnectionsPerMinute`: the oldest ones above that number are
   forgotten; if all that remain are younger than 60 s: −`WireDisconnectionKarmaDecrease`, half for an `engineer`.
   This goes on every time another wire comes in.
4. A `captain` with something selected that steers: +`SteerSubKarmaIncrease` × dt.

Whatever the character: karma below `KickBanThreshold` and not the server's owner → out, §6. Nothing of this
paragraph happens without a round.

## 5. Every second

- Structure damage of the running second becomes that of the last second.
- Stuns older than 60 s are forgotten. No stuns left: the factor is 1.
- Attacks remembered longer than `AllowedRetaliationTime` are forgotten.
- **Warning**: if the karma told last was at least `KickBanThreshold` + `KarmaNotificationInterval`, it is below
  that now, and the last warning is 5 s old: the server's message `KarmaBanWarning` to that player, and a line in
  the log. The karma then is the one told last. The first value told is that of the moment the memory begins.

Losing more than 25 within a minute, without space herpes, goes to the log once.

## 6. Out

Each time adds one to the player's number of karma kicks. Up to `KicksBeforeBan`: kicked with the reason
`KarmaKicked~[banthreshold]=<n>`, n being the whole number of `KickBanThreshold`. After that: banned with
`KarmaBanned~[banthreshold]=<n>` for `AutoBanTime` seconds.

## 7. The round

At the end of a round, with `ResetKarmaBetweenRounds`: all memories are emptied, and karma is lifted to at least
50. A player who leaves loses the memory, not the karma.

## 8. Elsewhere

- A job with `minkarma` above a player's karma is not given to them (`net-round-start.md`). With the setting on,
  the respawn does the same.
- Names of players below 40 are orange in the server log.
- Console, for the server and for players with the permission: `togglekarma`, `resetkarma <name>`,
  `setkarma <name> <0–100>`, `showkarma`, `togglekarmatestmode` (`karmatestmode`): every change above 1 is told
  to the player with its reason, and nobody is thrown out: karma becomes 50 instead.
- The settings window: `net-lobby-screen.md` and the spec of the server's administration.

## Sounds

None.

## Verification

- Unit tests of the rules with hand-written rounds of events, one for each paragraph of §3 to §6.
- A round with the game: a player hits another; the list tells the change; the kick comes.
- **UNVERIFIED** in the running game: the original client shows `KarmaKicked` with the threshold in the text.
