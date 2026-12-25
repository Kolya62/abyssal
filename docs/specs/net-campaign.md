# Networking — the multiplayer campaign

Phase 6 (ADR 0032, 0033, 0034). What a server and its clients say to each other about a campaign that
several players share, who may do what, and how rounds, saves, characters and money hang together.

What a campaign *is* (map, stores, upgrades, missions, reputation) is specified for one player:
`campaign-map.md`, `store.md`, `upgrades.md`, `missions.md`, `reputation.md`, `round-flow.md`,
`save-format.md`, `campaign-ui/`. This document says only what is different with several players.

Encodings: `net-bitstream.md` (packed messages), `net-serialize.md` (serialized structs, marked
**struct** below: flags, enums, ranged numbers and list lengths go into the bit field in front).
Layouts begin behind the packet header byte. "Identifier" is a string.

## Sources

- `BarotraumaShared/SharedSource/GameSession/GameModes/MultiPlayerCampaign.cs`, `CampaignMode.cs`,
  `CampaignSettings.cs`, `CharacterCampaignData.cs`
- `BarotraumaServer/ServerSource/GameSession/GameModes/MultiPlayerCampaign.cs`, `CampaignMode.cs`,
  `CharacterCampaignData.cs`
- `BarotraumaClient/ClientSource/GameSession/GameModes/MultiPlayerCampaign.cs`, `CampaignMode.cs`
- `GameSession/CargoManager.cs`, `CrewManager.cs`, `HireManager.cs`, `UpgradeManager.cs`,
  `MedicalClinic.cs`, `ReadyCheck.cs`, `Data/Wallet.cs`, `GameSession.cs` (shared, server, client)
- `BarotraumaServer/ServerSource/Networking/GameServer.cs`, `RespawnManager.cs`, `Client.cs`,
  `Voting.cs`, `FileTransfer/FileSender.cs`
- `BarotraumaClient/ClientSource/Networking/GameClient.cs`, `Voting.cs`,
  `FileTransfer/FileReceiver.cs`
- `BarotraumaClient/ClientSource/GUI/HRManagerUI.cs`, `TabMenu.cs`,
  `Screens/CampaignSetupUI/MultiPlayerCampaignSetupUI.cs`
- `BarotraumaShared/SharedSource/Networking/ClientPermissions.cs`, `NetworkMember.cs`
- `BarotraumaShared/SharedSource/Utils/SaveUtil.cs`, `SerializableDateTime.cs`,
  `NetStructs/NetCollection.cs`
- `BarotraumaServer/ServerSource/Events/Missions/Mission.cs`,
  `Events/EventActions/{MissionAction,UnlockPathAction,ModifyLocationAction,SetDataAction}.cs`

## 1. Overview

The server owns the campaign: the map, the stores, the money, the crew and the save file. A client
holds a copy that comes from two places:

1. the **save file**, sent whole whenever the server has saved (§13.4): map, stores, submarines,
   upgrades, metadata;
2. **numbered parts** of the state (§2, §3) for what has changed since that save.

A client changes nothing on its own authority. It does what the player clicks in its copy at once and
sends the *whole* wish (§4); the server takes from it what is allowed and answers with numbered parts.

| Message | Direction | § |
|---|---|---|
| campaign block in `UpdateLobby`, `UpdateIngame` | server → client | 3 |
| `ServerCommand` *manage campaign* | client → server | 4 |
| `Stores`, `StoreChangesRejected` | server → client | 5 |
| `Money`; `TransferMoney`, `RewardDistribution`, `ResetRewardDistribution` | both | 6 |
| `Crew`; `ToggleReserveBench`, `Takeoverbot`, `ReadyToSpawn` | both | 7 |
| `Medical` | both | 8 |
| `ReadyCheck` | both | 9 |
| `Eventaction` kinds 3, 4, 7, 10; `Unlockrecipe` | server → client | 10 |
| `CampaignSetupInfo`, `RequestBackupIndices`, `SendBackupIndices` | both | 11 |
| `Vote` segments | both | 12 |
| `QueryStartgame`, `Startgame`, `Endgame` | both | `net-round-start.md` |
| `FileTransfer`, `FileRequest` (kind 1) | both | `net-files.md`, 13.4 |

Everything except the update messages, clinic requests for afflictions and their answers is sent
reliably.

## 2. Numbered parts

Ten parts have a 16-bit running number each. On the wire a set of parts is a `u16` of these bits; a
list of numbers has them in ascending order of the bits.

| Bit | Part | The number grows when |
|---|---|---|
| 0x1 | paid repairs (*misc*) | a repair is paid or carried out; a campaign is begun or loaded; a client has caught up with a round |
| 0x2 | map and missions | a location or a mission is selected, missions appear, expire or fail, the map is forced open |
| 0x4 | upgrades | upgrades or swaps change, and whenever a client *tried* to buy some |
| 0x8 | owned submarines | a submarine is bought |
| 0x10 | crates for buying | they change |
| 0x20 | crates for selling from the submarine | only together with all others |
| 0x80 | purchases | they change |
| 0x100 | sales | they change |
| 0x200 | reputation | any faction's reputation changes |
| 0x800 | the receiver's own character | characters are given out, saved, discarded or taken over |

0x40 and 0x400 are not used. All numbers grow by one at the start of a round and at the start of a
level transition.

The server starts every number at 1, a client at 0, so the first state is always sent. Numbers are
compared with wrap-around (`net-replication.md`, "Event ids and acks").

Matches original behaviour: the crates for selling from the submarine are not told to the others when
they change; everybody sees their own until the next round.

### 2.1 Acknowledging

A client sends what it has with every lobby and round update, in the `SyncIds` segment
(`net-ingame-framing.md`): `u16` save number; if it is not 0: `u8` campaign number, ten `u16` part
numbers, `bool` "I have discarded my character" (§14.4). 0 means: no save yet.

If the campaign number is not the server's, the server counts everything of this client as one behind.

### 2.2 When a client takes a part

It takes a part if

- the round number in the block is its own; if not, it **keeps the part's number but not its content**
  (the server stops sending it), except that the character part is always taken in the lobby;
- the number is newer than its own;
- it has the server's newest save. Not needed for repairs and owned submarines.

Because a part of another round is acknowledged without being used, a client that takes over the
server's round number (after building the round) goes one back on **all** parts if the number was a
different one. It also goes one back on all parts when it has loaded a save: there may have been
changes after the save was made.

Abyssal's client does not acknowledge a part before it has the campaign's first save, since it has
nothing yet to apply it to; the server repeats it until then.

## 3. The campaign block

In `UpdateLobby` and `UpdateIngame`, at the place described in `net-lobby.md` and
`net-ingame-framing.md`: `bool` present, pad to a byte, then the block. It is present while a
campaign exists and its mode is the selected one. In the lobby it is left out when the message is
longer than 670 bytes (packet size less 500) by then. It has no padding inside.

```text
u16    parts                 the parts whose number is newer than what the client has
bool   firstRound
u8     campaignNumber
u8     roundNumber
u16    saveNumber
string mapSeed
```

then the parts that are named, **in this order** (owned submarines before upgrades). Each begins with
its `u16` number.

```text
0x1    bool hull, bool items, bool shuttles

0x2    bool forceMap, bool debugTeleport
       u16 currentLocation, u16 selectedLocation        (65535: none)
       u8 n ; n x (identifier mission, u8 connection)   (index among the current location's
                                                         connections; 255: takes place here)
       u8 m ; m x u8                                    selected missions, as numbers in that list
       <balances>

0x8    u16 n ; n x u16                                  numbers in the server's list of submarines

0x4    u16 n ; n x (identifier upgrade, identifier category, u8 level)
       u16 m ; m x (u16 item, identifier replacement)   (empty: called off)

0x10   <purchase lines> <balances>
0x20   <purchase lines> <balances>
0x80   <purchase lines> <balances>
0x100  <sold lines> <balances>

0x200  u8 n ; n x (identifier faction, f32 reputation)

0x800  bool has ; if set: character info (`net-entity-events.md` §12)
```

### 3.1 Goods

```text
purchase lines:  u8 stores ; stores x (identifier store, u16 n,
                              n x (identifier item, bool deliverNow, ranged quantity 0..100))
sold lines:      u8 stores ; stores x (identifier store, u16 n,
                              n x (identifier item, u16 entity, bool removed, u8 seller, u8 origin))
balances:        bool any ; if set: u8 n, n x (identifier store, u16 balance)
```

`seller` is a session number. `origin`: 0 from somebody's inventory, 1 from the submarine. `entity` 0
with origin 1 leaves the choice of the item to the server.

The balance is cut to 16 bits; a store never has that much.

### 3.2 What the client does with them

- **Another campaign number** than its own: it drops its campaign and starts an empty one with this
  number and seed; the save fills it.
- **A newer save number**: remembered as *pending*; nothing that depends on the save is used until the
  file has come.
- **Map**: sets the current and the selected location, then makes the list of missions equal to the
  server's, order included (missions are chosen by their number): missions it has are kept, missing
  ones created, others dropped.
- **Owned submarines**: added to its own; those it does not have as files are requested
  (`net-files.md`).
- **Upgrades**: replaces the pending ones, forgets which it had bought itself, applies the swaps and
  drops those the server does not have. Not while the submarine is being loaded.
- **Goods**: replaces the lists.
- **Reputation**: set without the effects a change has.
- **Character**: becomes the player's character in the lobby; without one the player may create one.
- Balances are only used if the part they came with is.

## 4. What a client wants: *manage campaign*

`ServerCommand` with the permission number 0x40, sent when the player selects a location or a mission,
confirms or empties a crate, buys an upgrade, a swap or a repair:

```text
u16 currentLocation, u16 selectedLocation, u16 teleportTo        (65535: none)
u8 n ; n x u8 selected mission
bool hull, bool items, bool shuttles
<purchase lines>  crates for buying
<purchase lines>  crates for selling from the submarine
<purchase lines>  purchases of this round, old and new
<sold lines>      sales of this round, old and new
u16 n ; n x (identifier upgrade, identifier category, u8 level)  only the new ones
u16 m ; m x (u16 item, identifier replacement)                   all of them
```

**Refused as malformed** (the client is disconnected): more than 32 stores in a list, more than 5000
purchase lines or 10 000 sales in all stores together, a store twice, the same item with the same
kind of delivery twice in a store, a sold item whose prefab does not exist. Unknown items in purchase
lines are dropped silently; unknown upgrades and items that do not exist likewise.

The command needs no permission as such; each part has its own rule. The server goes through it in
this order:

1. If upgrades were sent or the swaps differ from its own, the number of that part grows, whatever
   comes of it: the client may have been wrong.
2. The sender's wallet and the bank are told to everybody again (§6.1), for the same reason.
3. **Repairs** that are not paid yet, in the order hull, items, shuttles: paid from the sender's money
   (§6.3) if it is enough. Neither a permission nor a place is needed. Lost shuttles are refused with
   the message `ReplaceShuttleDockingPortOccupied` when their docking port is taken.
4. **Debug teleport** (only while switched on by a console command): another current location takes the
   crew there after one world step.
5. **Map**, with *manage map*: the place to teleport to; the selected location — with none a random
   one next to the current one, undiscovered ones first; the missions, if a connection is selected;
   missions beyond the limit per destination are deselected.
6. **Stores**, if the sender is at a merchant (§4.2):
   a. the crates for buying are emptied and filled with the sent ones, each quantity cut to what the
      store has left after purchases;
   b. purchases: the quantity beyond what was bought before, at most the stock, is paid by the sender
      and goes on the list; *deliver now* is taken away from those who may not have it (§4.1); such
      goods appear in the sender's hands (without a character: in the submarine);
   c. with *sell submarine items*: the crates for selling from the submarine are replaced;
   d. sales: the old list is bought back and the sent one sold. Items that are gone already
      (`removed`) are skipped both ways. With only one of the two permissions only items of that
      origin are touched. The money goes to the sender's **own** wallet. The server removes the items
      from the world.
      (The original's server keeps no list of its own: the part about sales is always empty, and what
      players sell never gets into the stock. Recorded.)
   Goods for a store that is not at the location, and any goods from somebody who is not at a
   merchant, are answered with `StoreChangesRejected` (§5).
7. **Upgrades and swaps**, if the sender is at the upgrade desk and has *manage campaign*: each new
   upgrade one level at a time, paid with money and materials from the sender's inventory; the sent
   swaps; swaps missing from the list are called off.

### 4.1 Permissions

| Permission | Bit | Allows |
|---|---|---|
| manage round | 0x1 | begin, load, end, save and leave a campaign; ask for backups |
| manage campaign | 0x40 | everything below; upgrades |
| manage money | 0x1000 | use the bank, move other people's money, set salaries |
| sell inventory items | 0x2000 | sell what somebody carries |
| sell submarine items | 0x4000 | sell what lies in the submarine |
| manage map | 0x8000 | destination and missions; start the next level |
| manage hires | 0x10000 | hire, rename, fire, reserve bench |
| manage bot talents | 0x20000 | talents of bots (`talents/07-multiplayer.md`) |

A client **may** do something if it has that permission, has *manage campaign*, is the owner, or if
nobody else can:

- it is the only client; or
- in the lobby: no client is the owner or has the permission; or
- in a round: no client is the owner or has the permission; or there is one, the round has lasted a
  minute, and none of them is in the round with a living, conscious character.

Both sides use the same rule; the client for what it shows.

*Deliver now* is for the owner, those with *manage campaign*, or everybody with the server setting
`AllowImmediateItemDelivery`.

### 4.2 At a merchant or a desk

The sender's character is alive, conscious and within 1.25 × the reach of a character (250 px) of
somebody who offers that kind of interaction, and could interact with them. The server setting
`AllowRemoteCampaignInteractions` lifts the condition. The client closes the store at 0.9 of that
distance.

### 4.3 What the client does before the answer

The client carries out map choices, crates, purchases, sales, upgrades, exchanges and repairs in its own
copy at once, pays for them in its copy of the wallets, and then sends the whole command. What the server
says next (parts, money, items) is what counts.

- **Crates** are shared: each change is sent. Only the crate for selling from one's pockets is the
  player's own and is never sent.
- **Purchases** go on the list with their way of delivery. The client creates no items: goods to be
  handed over at once arrive as new entities.
- **Sales** from the pockets name the items; sales from the submarine have the item number 0, and the
  server picks the items. The client leaves the items where they are and pays nothing into its own
  wallet, but takes the price from the money of the store. An item on the list of sales is no longer
  offered for sale; for lines without a number the offered quantity is that much smaller.
- When the list of sales arrives it replaces the client's. Whatever is not on it can be sold again.
- **Upgrades** are sent as one line per bought level, and only until they have been sent. The client
  checks the materials but leaves them where they are. While it waits for the server's list the
  buttons for buying are off.
- **Exchanges**: the whole list of what is ordered, an empty mount included. The client takes over the
  server's list as a whole; it never pays for what the server tells.

Abyssal's client does not take over the server's word for a part it has just changed for one second after
sending, because news sent before the server knew would undo the player's last clicks; after that it asks
for these parts again. The original takes every part at once.

## 5. Stores

`Stores` (server → client): the stores of the current location as the save would write them.

```text
u8 campaignNumber, u16 saveNumber, u16 location, string xml
```

`xml` is an element `stores` with the content of `store.md` §11, without line breaks. It is sent to
everybody in the round in the tick after the stores of the current location have changed in a way the
numbered parts do not tell (new stores or stock, new specials, goods added or removed, a store from an
event), and to a client that enters the round if that has happened since the last save.

The client ignores it for another campaign; keeps it for later if `saveNumber` is newer than its save
(loading the save would overwrite it), and uses it right after loading that save; ignores it if older.
It does not create stores the message does not have.

`StoreChangesRejected` (server → client): `u16` parts. The client goes one back on these parts, so
the server sends them again. Without it the refused changes would stay in the client's lists and be
sent again with the next wish.

## 6. Money

Every player character has a wallet; the **bank** belongs to all. Balances are 0…1 073 741 823. A
wallet has a *salary* (0…100): the share of a mission's reward that goes to its owner. The bank's is
what new characters get.

### 6.1 `Money` (server → client), struct

```text
array(max 256) of:
    Option<u16> character                     (none: the bank)
    Option<i32> salaryChange, Option<i32> balanceChange
    i32 salary, i32 balance
```

The server looks every tick at the bank and the wallets of the living player characters; which these
are it determines every 10 s. All changes of a wallet since the last look are added up. A wallet whose
sum is nothing is left out unless it was asked to be told again. Everybody gets every wallet.

The client sets the values. `balanceChange` makes the floating message above the character. If it does
not know a character it ignores that entry **and all after it**.

### 6.2 Requests (client → server)

`TransferMoney`, struct: `Option<u16> from`, `Option<u16> to`, `i32 amount`; none is the bank.

- amount ≤ 0: ignored.
- From a character: allowed for one's own, else with *manage money*.
- From the bank with *manage money*: done. Without it, only to oneself and at most
  `MaximumMoneyTransferRequest`: starts a vote (§12).
- Not enough money or an unknown character: nothing happens. (Matches original behaviour: with an
  unknown *receiver* the money is gone from the sender.)

`RewardDistribution`, struct: `Option<u16> character`, ranged `0..100` salary. With *manage money*.
None sets the bank's.

`ResetRewardDistribution`, no content. With *manage money*: all living player characters get the
bank's salary.

### 6.3 Paying

- With *manage money*: from the own wallet; what is missing from the bank.
- Without: only from the own wallet.
- A price of 0 always succeeds; somebody who has left cannot pay.

### 6.4 Earning

A mission's reward is divided among the living player characters: with *s* the sum of their salaries,
each gets `trunc(reward × salary / max(100, s))`, at most what is left; the rest goes to the bank.
With *s* = 0 all goes to the bank. Bots get nothing.

A player who grabs the body of a dead player takes the money in its wallet: into their own wallet or
into the bank, as the server setting `LootedMoneyDestination` says. The record of the dead one is
emptied at once, so that the money does not exist twice.

Other money in a multiplayer campaign:

- an event's gift or fee (`MoneyAction`) goes to the bank; with `targettag` to the first player's
  character among the targets instead, and to nobody if there is none;
- what a talent gives a character goes to its player's wallet, to the bank for a bot; the insurance
  talent always pays the bank;
- the money of a corpse from a wreck is that of a dead player's body: as above.

A new campaign's bank has the initial money less the submarine's price, at least 0 — the price is
taken even if it is not covered (in single player only if it is). Its salary is the server setting
`NewCampaignDefaultSalary`.

### 6.5 In the windows

- Store, upgrades, shipyard, hiring and clinic show up to three amounts instead of one, from the
  right: *total* (`campaignstore.total`: own wallet and bank), *bank* (`crewwallet.bank`), *wallet*
  (`crewwallet.wallet`), all in the smallest letters one of them needs. The first two only for those who may use the bank. What somebody can afford is
  the total for these, else the wallet.
- Store: everybody may buy. *Sell* needs *sell inventory items*, *sell from submarine* *sell submarine
  items*; without it the rows and buttons of the tab are off. The question whether to deliver at once
  comes only for those who may have it.
- Upgrades, exchanges and repairs need *manage campaign*; without it everything is shown and off.
  (The server asks for it only for upgrades and exchanges.)
- Shipyard: the same boxes as alone; their last button starts a vote (§12).
- Money that comes or goes shows above the owner's character, with a sound for one's own. Changes of the
  bank are not shown.

### 6.6 Wallets in the tab menu

- The crew list has a column with every player's money. From a million on it shows
  `crewwallet.balance.toomuchtoshow`.
- Below a selected player's page is their wallet: money, salary with a slider in steps of 1 %
  (only *manage money* may move it) and its share of a reward (`crewwallet.salary.tooltip`; if all salaries
  together are more than 100 %: `crewwallet.salary.over100toolitp` with the sum and the real share).
- Below that a drawer opens for moving money between that wallet and another: the bank, but on somebody
  else's page without *manage money* one's own wallet. A button in the middle turns the direction (off when one
  can only give), a number field takes the amount, at most what the giver has; the amounts of both
  sides show what they would be. Taking from the bank without *manage money* is a request
  (`crewwallet.requestmoney`), at most `MaximumMoneyTransferRequest`; with 0 the field is off
  (`wallettransferrequestdisabled`).
- The campaign page has the bank's money and for *manage money* the salary of new characters
  (`defaultsalary`) with a button that gives it to everybody (`ResetSalaries`).

## 7. The crew

The crew list of a multiplayer campaign has **only bots**; players' characters are kept apart (§14).
At most 16 are in active service; any number on the **reserve bench**: they are not in the round.

Bot status: 0 to be hired into active service, 1 to be hired onto the bench, 2 active, 3 on the bench.
A person is named by the 16-bit number of their character info.

### 7.1 `Crew` (client → server)

```text
bool updatePending ; if set: u16 n, n x (u16 info, bool toBench)
bool hire
bool rename ; if set: u16 info, string name, bool inCrew
bool fire ; if set: u16 info
```

In this order the server does: fire, rename, hire, update the pending list. All except renaming
oneself need *manage hires* and to be at the crew desk (§4.2).

- **Fire**: only bots, of the crew or on the bench. A fired bot stays where it is until the round ends and is
  not saved. The server has no lower limit; the client's window keeps the last one in active service.
- **Rename**: bots of the crew or candidates; the name must be valid (`net-lobby.md`). A player may
  rename their own character without permission or desk, once, if it is marked so (after taking over a
  bot).
- **Hire**: everybody on the pending list, each for their salary, paid by the sender, if the
  reputation suffices. The status decides where they go. They come aboard in the next round.
- **Pending list**: replaced; unknown people are left out, and those for active service beyond 16.
- Candidates who are not on the pending list get their original names back.

Because the list is replaced last, a message with a new list *and* the wish to hire hires who was on the
old one: hiring somebody takes two messages. (Recorded.) The original's client sends the list with the wish
to hire, already without those it believes hired. Somebody who cannot be hired (money, reputation) does not stop
the others behind them.

Matches original behaviour: hiring and changing the list ask only for the desk, not for the
permission; the client's window is what asks for it.

The server then always answers everybody with:

### 7.2 `Crew` (server → client)

```text
bool notify
u16 n ; n x (character info, i32 salary)     candidates at the current location
u16 n ; n x (u16 info, bool toBench)         pending hires
u16 n ; n x character info                   active bots
u16 n ; n x character info                   bots on the bench
bool renamed ; if set: u16 info, string name
bool fired ; if set: u16 info
```

Also sent when a client enters a round, when a round begins at an outpost, after a bench toggle, a
takeover, and when an event replaces the candidates. `notify` is false when a candidate was taken over
and for the event.

After hiring, the list of pending hires still names those just hired, all with `toBench` false: their status is not
"to be hired" any more. They are no candidates any more. (Recorded.)

The client replaces its lists. Candidates and pending hires wait until it has the newest save. Who is
no longer among the active bots leaves the client's crew list (the row at the screen's edge) at once; whoever has
come back from the bench gets a row only with the next round. `renamed` changes the name of the character
and takes away the leave to rename it (§7.4).

Every person carries their bot status (0 to 3, see above) in their character info. Whoever nobody wants has 2, the
value every new character begins with; so have players and bots in the round.

### 7.3 `ToggleReserveBench` (client → server)

`u16 info, bool pending`. With *manage hires*, from anywhere. Active ↔ bench, or for a pending hire where they will
go. Into active service only below 16. `pending` for somebody who is not on that list is read as if it were not set.

- A bot that is in the round when it goes to the bench stays until the round ends and does what it was told. It
  is saved as it is then, and is not in the next round. Matches original behaviour: it is saved even if it
  has died meanwhile.
- A bench member called into active service comes with the next round (or with respawns, §14.3).
- Whoever is on the bench is saved with every save, and not in the summary of the round.

### 7.3.1 In the window

Besides `campaign-ui/02-crew-hiring.md`, with a server:

- Without *manage hires* everything is shown and nothing can be clicked. (A player whose character is dead for good
  sees another window, §7.4.)
- A candidate has two buttons: into active service (`CrewManagementAddButton`, tooltip `hirebutton.crew`, off with
  `canthiremorecharacters` when active service is full) and onto the bench (`CrewManagementAddAsReserveButton`,
  `hirebutton.reservebench`, never full). Full counts the pending hires for active service, the active bots and,
  on a client only, the players.
- A pending hire and a crew member have a switch before the last button: `CrewManagementReserveBenchButtonActive` or
  `…Reserve` as things are. Tooltips `ReserveBenchTogglePendingHire.Active`/`.Reserve` and
  `ReserveBenchToggle.Active`/`.Reserve`. Off if they are on the bench and active service is full.
- The crew list shows only bots; those on the bench come last, in both lists. The number beside its heading counts
  the players too, but not the bench.
- Somebody on the bench can always be fired; an active one only if there is another (players count).
- After hiring the box says `crewhiredmessage` if somebody joined active service, and
  `crewhiredmessage.reservebench` (with permanent death `crewhiredmessage.reservebench.permadeath`, not in ironman mode) if somebody went to
  the bench; an empty line between them. Only the player who has hired sees it.

### 7.4 `Takeoverbot` (client → server)

`u16 info`. A player whose character is dead for good (§14.3) goes on as somebody else. Never in ironman mode (no answer).

1. **A candidate** of the place: with *manage money* or *manage hires*, or if `ReplaceCostPercentage` is 0 or less. Hired for
   round(price × `ReplaceCostPercentage` / 100), out of the wallet, then the bank; the reputation some candidates ask for counts. Then
   as 2, and everybody is told of the crew without congratulations (§7.2). They leave the place's list.
2. **Somebody of the crew without a body** who was just hired or is on the bench:
   - the server uses respawn shuttles (setting): a bench member is called into active service, becomes the player's character at once
     (step 4, with `waitingforshuttle`) and comes with the next shuttle, or like the others where this round has none
     (`net-respawn.md` §2.1). Matches original behaviour: they come as if they had died, with the first things of their job and the losses of
     §14.3; and for somebody just hired nothing happens;
   - else they appear now: from the bench in the submarine, others at the crew's points in the outpost; each the other way if there is no
     such place. Bench members are in active service then. They have what a hired bot has when it appears (`round-flow.md` §5.3).
3. **A bot in the round**: only with `AllowBotTakeoverOnPermadeath`, and only if nobody plays it.
4. **The change.** Needed: respawn mode *permanent death*, the player's character is dead for good, the other is a bot. Then the old
   record is discarded (§14.4), the bot is the player's character with a record made from it, used in this round; its salary is what
   the player had, for 3 what new characters get; it may be renamed once (§7.1); the player does not only watch any more. With the next save the bot leaves
   the crew list (§14.2).

A refusal is told in red on the console, to that player only.

**In the window for hiring** (`campaign-ui/02-crew-hiring.md`), while the player's character is dead for good and the mode is not ironman:

- the right half (pending hires and crew) is not shown; the heading, the candidates and the balance are;
- a candidate has one button, `CrewManagementTakeControlButton` (sound `ConfirmTransaction`): tooltip `hireandtakecontrol`, or off with `hireandtakecontroldisabled` without
  permission (as step 1), reputation or money. Only in a friendly outpost;
- the price shown is the one above;
- after the click the window closes. The original's client pays on its own side at once; Abyssal's waits for the server's word.

The window opens from the question after death and from the top left (§14.5) as well as at the desk, and then distance does not close it.

### 7.5 `ReadyToSpawn` (client → server)

`bool spectate, bool wait`. The answer to the question a player gets after dying (§14.5): come back in this
round at a price, or wait for the next. *spectate* is the lobby's tick box; it counts only if the server allows it or the client is the owner. The
server remembers *wait* only in a campaign; before an answer, after coming back, after the round and after leaving there is none. It can be
changed as often as the player likes.

## 8. Medical clinic

The list of treatments is one for all. Header `u8` what, then:

| No. | client → server | server → client (behind `u8` reply: 0 to you, 1 news) |
|---|---|---|
| 0 | afflictions of somebody: patient | the patient |
| 1 | — | they have changed: patient |
| 2 | no more news | — |
| 3 | the list | list of patients |
| 4 | add: patient | added: list of patients |
| 5 | remove: patient, affliction | the same |
| 6 | clear | cleared |
| 7 | heal | ranged 0..3 result |
| 8 | add everything of everybody | (answered as 4 with the whole list) |

All but the empty ones are one **struct**: patient = `i32 info` (0: nobody), array of afflictions;
affliction = `identifier, u16 strength, i32 vitality, u16 price`. An empty one has no struct, not
even a bit field. Result: 0 unknown, 1 done, 2 not enough money, 3 refused (the outpost fights the
crew).

- 0 and 1 are unreliable. Asking for somebody subscribes to news of them for a minute, instead of
  anybody before; changes are collected for 1 s. Whoever is unknown is answered with patient 0.
- Added treatments are looked up again by the server: strengths and prices of the client do not count.
  An entry replaces the patient's old one; so a client that adds one treatment sends those already listed too.
- 4, 5, 6 and 7 go to everybody; the one who asked gets reply 0. 0, 1 and 3 have reply 1. Clearing an empty list is not
  answered, nor is adding what the patient does not have.
- Healing is paid as in §6.3. On success the client heals its own copy too.
- At most 20 requests in 5 s; more are ignored and noted once in the server's log. The owner and whoever has *spam
  immunity* are exempt; to unsubscribe is not counted. The client itself sends
  one every 0.25 s, keeps up to ten waiting, and gives up on an answer after 5 s plus its ping.
- Who has died or left is taken off the list by the server and by each client for itself, once a second.

There is no check of distance or permission here.

In the window (`campaign-ui/04-medical-clinic.md`): it asks for the list when it opens. The crew's list shows what the
client itself knows of everybody; the box of one patient shows what the server says (0), because a client does not know
everything others suffer from. Nothing changes before the server has answered. What came of healing is told only
to the one who has paid.

## 9. Ready check

`u8` step: 0 start, 1 answer, 2 end. Answers: 0 none, 1 yes, 2 no.

Client → server: `0`, or `1, u8 answer`.

Server → client:

```text
0: i64 since, i64 until (Unix seconds), string author, bool hasAuthor [u8 session],
   u16 n, n x u8 session
1: u8 answer, u8 session
2: u16 n, n x (u8 session, u8 answer)
```

One at a time. It lasts 30 s and asks everybody who does not only watch. It ends when all have
answered (the last answer comes only with the end) or the time is up. The author has answered yes. A
client that cannot show it answers no. Afterwards the chat says how many were ready. The client offers
the button once a minute, only in a campaign.

"Does not only watch" means: has a character, or is still in the lobby. The messages go only to those in the round who
have a character. Whoever leaves the server stays unanswered, and so does whoever is in the lobby.

Matches original behaviour: `n` in step 0 counts the players **in the round**, but the numbers that
follow are of everybody asked. If somebody is still in the lobby, numbers are left over behind the
last one; a reader ignores them. Abyssal writes the true count.

### 9.1 On the screen

- *Button* (`RepairBuyButton`, tooltip `ReadyCheck.Tooltip`): 50 × 40 (scaled), 16 to the right of the button that ends
  the round and as far down. It is there when that button could be, from the 10th second of the round on, also
  for those who are dead or may not end the round. After use it is red and turns white again within a minute; a click before that
  shows a box, `readycheck.pleasewait` with the seconds.
- *Question*: a box 64 (scaled) from the top right corner, 0.2 × 0.15 of the screen, at least 300 × 200; header
  `ReadyCheck.Title`, `readycheck.body` with the author's name (`readycheck.serverbody` without), an orange bar that fills
  as the time passes, *Yes*, *No*. Sound `PopupMenu` with every full second while it is open, not in the first. Who
  asks does not see it.
- *List*: after answering, in the same corner, 0.2 × 0.3, at least 300 × 400: a row for everybody who is asked with the icon and
  colour of their job, the name, and `MissionCompletedIcon` or `MissionFailedIcon` once they have answered. It stays
  until it is closed.
- At the end the chat says `readycheck.readycount`.

Both boxes can be moved in the original; not in Abyssal. The question's box grows in Abyssal if its texts need it.

## 10. News of the map during a round

Events that change the campaign tell so with the `Eventaction` kinds 3 (mission unlocked), 4 (path
open), 7 (location changed) and 10 (metadata). Their layouts are in `net-missions.md` §7.1 with the other
kinds.

- 3: the client marks both places as discovered if the message says so, creates the mission at its
  location, along the connection between the two places or at the place itself, and shows
  `missionunlocked` with the name the server sent. Its number in the location's list must be the
  server's; if not, choosing missions goes wrong (an error in the log).
- 4: the connection is unlocked, with the message `pathunlockedgeneric`.
- 7: type and factions are set; an unknown type is an error in the log.
- 10: the operation is carried out on the client's metadata.

A client in the lobby ignores 3. While its round loads a client keeps all of them. A client that
enters a round is told every mission and path unlocked in it (3 and 4).

- 7 goes out after every action that changes a location, whatever it has changed. The new candidates (§7.2, without
  a notice) follow if it is the current location and its type or factions are others.
- 10 carries the operation of the event (0 set, 1 multiply, 2 add) and its operand as text. The client reads the text as the event
  does: a truth value, else a number, else text. Abyssal's server sends *set* with the result.
- Reputation comes with its part of the campaign block (§3, flag *reputation*), not as an event. A client shows a change of a whole
  number or more above its character, like the player alone (`reputation.md` §5).

`Unlockrecipe` (server → client): `u8 team, identifier item`, to everybody, in every mode. The client shows it.

## 11. Setting up

### 11.1 The saves (server → client, `CampaignSetupInfo`)

Sent to a client that has just selected the campaign mode and may *manage round*; with a lobby
update of the settings to everybody, if the campaign mode is selected and nobody has *manage round*
or *manage campaign*.

```text
u8 n ; n x struct:
    string path, Option<date> saved, string submarine, ranged 0..3 respawnMode,
    array of string contentPackages, Option<colorRGB> color
```

At most 255 multiplayer saves with a version, in the order of `save-list.md` §1.2. Abyssal sends the list
to everybody who may begin a campaign, once when the mode is chosen or the client comes later; in the
original somebody with the permission who comes later has to choose the mode again.
date = `i64` ticks (100 ns since the year 1, local time of the zone), `i16` minutes ahead
of UTC; outside of the years 1…9999 or −720…840 it is an error.

### 11.2 The choice (client → server, `CampaignSetupInfo`)

```text
bool new ; pad
new:   string saveName, string mapSeed, string submarine, string submarineHash, struct settings
load:  string path, bool backup ; pad [u32 index]
```

settings (`campaign-ui/07-campaign-settings.md`): bool radiation, ranged 1..10 missions, ranged 0..3
hostility, identifier start items, ranged 0..2 starting money, nine f32 (vitality of the crew, of
others, oxygen, fuel, mission rewards, experience, shop prices, shipyard prices, repair failures),
bool husk warning, ranged 0..3 patdowns. **The preset's name and the tutorial are not sent**: the
server's campaign has an empty preset name and no tutorial.

Both need *manage round* and no running round (`CampaignStartFailedRoundRunning`). With submarine
votes the winner is taken instead of the named submarine; an unknown one is answered with
`CampaignStartFailedSubNotFound`. The save is created in the server's multiplayer save folder under a
free name (`save-format.md` §2.3); Abyssal also takes dots away from the front of the name, because such a
save would never be listed. A path to load must be a `.save` file directly in one of the save
folders; anything else is ignored. The settings are remembered in the server's settings file
(`campaignsettings`). Abyssal brings numbers outside the range of the settings window into it.

A save that cannot be loaded: the reason goes to the client who asked (chat type *error*).
Whoever gives the command *start round* with *continue*, or any start after the campaign was lost, loads
the file the campaign was loaded from or saved to last (§13.5).

### 11.3 Backups

`RequestBackupIndices` (client): `string path`; same conditions. `SendBackupIndices` (server):

```text
string path ; struct: array of
    u32 index, identifier locationName, i32 nameFormat, identifier locationType,
    ranged 1..2 level (1 on the way, 2 at a location), date saved
```

At most 3 backups are kept, the oldest is replaced; the file of the characters goes with them
(`save-format.md` §2.2).

## 12. Votes

Topics: 6 buy a submarine and change to it, 7 buy, 8 change, 9 move money. One vote runs at a time,
others wait. The segments are part of `net-ingame-framing.md` "Vote".

Client → server: `u8 topic, bool start`, then

```text
start, 6..8:  string submarine, bool moveItems
start, 9:     i32 amount, u8 from, u8 to          (session numbers, 0 the bank)
answer:       i32 answer                          (0 none, 1 no, 2 yes)
```

and pad. The original's server reads only the lowest byte of the answer; the segment table takes care
of the rest. An original client never starts a vote about money this way (§6.2).

Server → client, in the status of all votes, behind `bool allowKickVotes`:

```text
u8 stage (0 none, 1 started, 2 running, 3 passed, 4 failed)
stage != 0:  u8 topic ; u8 n, n x u8 (for it) ; u8 n, n x u8 (against it) ; u8 voters
stage 1:     u8 starter, u8 seconds ; 6..8: string submarine, bool moveItems
                                      9: u8 from, u8 to, i32 amount
stage 3, 4:  bool passed ; 6..8: string submarine, bool moveItems
u8 n, n x u8                                       clients ready to start the round
pad
```

- Who may start one about a submarine: anybody who could pay for it if it is one of the campaign's
  submarines, or anybody if the crew owns it.
- Voters are the clients in the round except the one who started it. Alone in the round it passes at
  once. It is decided early when `VoteRequiredRatio` of the voters is for it, or so many against it
  that this cannot be reached; else after `VoteTimeout` s by those who have answered. Without any
  answer it fails.
- Passed: the starter pays (§6.3); the reputation must allow it; a bought submarine joins the owned
  ones; a change happens at the next round start, with or without the things on board. If the payment
  fails the vote has failed. Money is moved from wallet to wallet.
- Whoever started a vote that failed cannot start one on the same topic for a minute
  (`voterejectedpleasewait`).
- The client carries out a passed vote about submarines in its own copy.
- The check whether it is decided comes with every ballot and every second; votes that wait begin
  when the one before is over, with a new time. A vote whose starter has left goes on, but nobody can pay.

What the player sees: a frame at the top right below the crew list with the question
(`submarinepurchaseandswitchvote`, `submarinepurchaseandswitchwithitemsvote`, `submarinepurchasevote`,
`submarineswitchnofeevote`, `submarineswitchwithitemsnofeevote`, `crewwallet.requestbanktoselfvote`; the name
in the colour of the job, the submarine in orange), how many of the voters have answered `(n/m)`, a
bar that fills with the time, and *yes*/*no*, replaced by `yesvoted`/`novoted` after the answer. Whoever
started it has voted yes. At the end the result goes into the chat as a line of the server (the same keys with
`passed`/`failed` at the end, `crewwallet.banktoplayer.votepassed`/`votefailed`), and the frame closes. It
also closes when 10 s after its time nothing has been heard.

## 13. The life of a campaign

### 13.1 Numbers

- *Campaign number*: one more with every campaign a server creates or loads while it runs. It is
  written into the save (`campaignid`), so a client knows which campaign a save belongs to.
- *Round number*: one more with every round start.
- *Save number*: grows with every save and every load; never 0 on a server. Only "newer" matters.

### 13.2 Beginning

**New**: the session of `round-flow.md` §2 with the differences of §6.4 and §11.2, without a crew;
saved; then the round starts by itself. **Loaded**: the save is read, the campaign gets its number and
one more save number, and the round starts by itself. The original also writes the session back at once,
so that the file it sends to the clients contains the new number: over the *save* path, without a
backup, and the characters over the *load* path. So loading a backup there replaces the newest save
before anybody has played.

Abyssal differs on purpose: loading writes nothing to disk. What the clients get is built in memory with
the new number; the files change with the first normal save, which makes a backup first (AGENTS §5.1).

Rounds start as in `net-round-start.md`. A client is ready when campaign number, save number and all
part numbers match. If it is not, the round starts nevertheless after the usual wait, and the client
builds it when the save has come (it waits 100 s at most, then `campaignsavetransfer.timeout`).

### 13.3 Building a round

Both sides build the level from **their copy of the map**: the level data of the location or
connection named in `Startgame`, the selected location, the mirror flag; the submarine is the one in
the save. The start outpost exists also on the way. No dummy locations. Both apply the pending
upgrades and swaps (not at an outpost), the client those of its save.

**Exchanged items and entity ids.** Every document is loaded with packed ids: the ids it contains, in
rising order and without gaps, start right after the highest id in use. An item that waits for its
exchange (`pendingswap`, only when the level is not an outpost) is created as the new item *under the
old one's id*, so an exchange moves no id. What a bought gun's loader comes with (`spawnwithid`: a box
of ammunition, five shells for the railgun) is, in single player, created while loading. In multiplayer
it is not: there is no spawner yet, so the loader waits, and in its first update the **server** spawns the
items through the spawner like anything else that appears during a round. Clients learn of them by the spawn
event and must not create them.

For Abyssal: `refit::document::swap_items` puts these items into the document with new ids at the end.
That is right for single player only. In a multiplayer round it would move the ids of everything loaded
after the submarine (outposts, wrecks, level items) by their number. There the exchange must leave them
out, and the server spawns them after the shared part of the round.

**Which level.** After a transition it is the one the transition led to, with the mirror flag worked out
before the crew moved on. After beginning or loading a campaign it is that of the selected connection, or
of the current location if nothing is selected, and it is **never mirrored** (in single player it is, if
the crew travels against the direction of the connection). `Startgame` names the level by its place in the
map: the number of the location or of the connection it belongs to, −1 for the other one. A
client selects the location the message names (−1: none), takes the level from its own map and
starts at its current location; the end is the selected one.

**Random numbers.** The synced stream starts from the seed in `Startgame` on both sides. The stream the
save's map was loaded with has no part in it.

**Missions.** Both sides work out the missions of the round from their own map, reputations and count of
passed levels (`missions.md` §5.2): `Startgame` does not name them. The finalize message
does, and a client whose list differs (in number or by identifiers, order aside) leaves the round with an
error. It takes over the server's order. A server that is behind with the map part therefore cannot
start a round with other missions than its clients: readiness by numbers (§11) guards that.

**What is made in which order**, for the ids (§13.3 above, `net-missions.md` §3.2):

1. both: the submarine with what is linked to it, submarines of encounter missions, the level with its
   outposts and wrecks;
2. both: paid repairs are carried out on the loaded submarine (nothing is made);
3. the server: what the missions bring;
4. both: the respawn shuttle — never when the level is an outpost, whatever the settings and the message say;
5. the server alone: events, cargo, outpost people, corpses, beacon station, supplies, players, bots,
   creatures, contents of exchanged items.

A paid repair is done by both sides from the save, so nothing is sent about it. The money for lost
shuttles acts while the submarine is loaded, on both sides alike.

**Bots.** The crew list of the save (without the bench and those only just hired) appears as in single
player, at the outpost if the crew begins there. A campaign that has had no bots yet (`hasbots` not set)
gets as many as the lobby's settings say (`net-round-start.md` §8), once: they join the crew
list with what they carry, `hasbots` is set (also if the number is 0), and the campaign is saved
again with a new number. Clients that are still loading go on with the save they have; the new one comes to
them during the round.

Extra cargo of the server settings comes only with a submarine that has never been filled with supplies.

**What a client waits for.** `Startgame` of a campaign comes with the number of the save it belongs to. A
client that does not have that save yet waits for it, at most 100 s, then goes back to the lobby with
`campaignsavetransfer.timeout`. A client of another campaign (number) or without a map goes back
at once. It takes the round's number from the message; if that differs from its own, everything it had
of the numbered parts counts as heard one number ago, so the server tells it all again.

Abyssal's client also waits for the finalize message before it builds the round, as with missions in the
lobby (`net-missions.md` §3.2): only then are the order of the missions and the ids of the shuttle known.

**Who comes later** gets `Startgame` with the finalize body. Its campaign block tells how things are *now*:
the newest save, the location selected now; the level is still that of the round.

**A save during a round** (§13.4) brings a client's map up to date but does not touch the round it is
in: the submarine and the level stay as they were loaded.

### 13.4 The save reaches the clients

Whenever a client's save number is older than the server's, the server sends the save file (kind 1),
unless something else is being sent to that client, or this save was sent or was still on its way less
than 5 s ago. The client asks for it again if a transfer fails.

A new save, another campaign or leaving the campaign makes a save that is still on its way worthless:
Abyssal's server stops such a transfer with a cancel message.

The client unpacks it only if it contains nothing but `gamesession.xml` and `.sub` files, without
folders. It keeps it in its own folder for downloads, never among its saves. Loading it for a campaign
that is known updates the map instead of building it anew and tells the player about places that have
changed; the numbers follow §2.2. The file of the characters is never sent.

### 13.5 From round to round

The rules for when a level can be left are those of `round-flow.md` §7.4 with *the players' living
characters* in place of the controlled one; with submarines at both ends the one with more players
counts. The server checks every tick, as in single player, but only while somebody lives and is in the
round (or nobody is connected).

A client that clicks the button of the end of the round or of the map sends the command *start round*:

- the campaign is over (game over) or it says *continue*: with *manage campaign* or *manage map* the
  last save is loaded;
- no round runs: the round starts (matches original behaviour: for anybody who asks, once there is a
  campaign);
- a round runs: with *manage campaign* or *manage map* the available transition is carried out. On the
  way back to, or arriving at, a place without an outpost the location is set first.

**A transition** (server):

1. All part numbers grow. Did anybody survive (a client in the round with a living character)? Then
   experience of those with the talent for it is kept (§14.3) and the events are registered.
2. The round ends (`round-flow.md` §9), the map changes, the world steps.
3. With survivors: the players' characters are saved (§14.2), the campaign is saved. Without: `Endgame`
   without a transition, and the last save is loaded, which starts a round again.
4. `Endgame` with the transition and *saved* set. Clients stay in the game, show the summary and build
   the next round behind it as soon as they have the save.
5. After 2.5 s the next round starts — except at the end of the campaign, see below.

**The end of the campaign** (transition *end*). The server resets its map as in single player
(`round-flow.md` §15) and saves; no round follows by itself: the next one, the first of the next run, starts like
any from the lobby. A client that gets this `Endgame`

- closes what is open (questions of events, the ready check, the map) and shows no summary. Matches original behaviour: the summary of
  the round is taken away before it can be read;
- shows the ending (slides, then credits) with its music as in single player;
- is in the lobby afterwards, or as soon as the player leaves the ending. Its button for going on with the
  campaign works again only when the campaign is chosen anew; the save the server tells of comes in the lobby as usual.

The server does not wait for anybody: whoever still watches the ending when a round starts is asked and goes into it.

**Ending without a transition** (*end round*, votes, crew dead): nothing is saved, everybody returns to
the lobby; the campaign goes on from the last save. With *save* set in a friendly outpost it is saved
first as in single player (*save and quit*), else not. *End round* without a running round leaves the
campaign: the lobby goes back to the sandbox mode.

**The crew is down** when no client in the round has a conscious living character. The round ends
after 2 s (5 s with `AutoRestart`), or 120 s if somebody is only unconscious; always after 120 s if
nobody can respawn any more (announced with `CrewDeadNoRespawns`) or with permanent death. The campaign is then *over* until the save is
loaded.

## 14. Players' characters

The server keeps one record per player: name, address, account, character info, inventory, health,
orders, wallet. It belongs to a client with the same account, or without accounts to one with the same
address. The records are in `<save>_CharacterData.xml` beside the save, written with it:

```text
CharacterData
  CharacterCampaignData  name, address, accountid, waitingforshuttle
    Character  (as in the crew list), inventory, health, orders, Wallet
```

### 14.1 At the round start

A player with a record plays that character: job, skills and appearance from the record, whatever the
lobby says; health, belongings, orders, wallet and talents are restored. A player without one gets a
new character as in any round, and a record. Experience is the greater of the character's and what was
kept for the player. The salary is the character's last one.

What tells whether somebody gets the first things of their job is whether the record has belongings:
none means they are given. `startitemsgiven` stays *false* in a player's record (only bots get it); the original
cannot start a round with a record that says *true* and has no belongings.

Players appear in the outpost if the crew does (`round-flow.md` §5.3), else in the submarine. Bots
come from the crew list.

### 14.2 At the round end with a save

For every client in the server whose record was used this round:

- alive: the record is made anew from the character. Things stolen from the outpost are left out;
- dead: skills and talents' bonuses shrink (§14.3), the record is made anew: belongings, health and wallet are gone. The salary is kept beside the
  person (`lastrewarddistribution`, set at death and whenever a salary changes) and overrides that of the wallet when they appear again;
- dead only because they had disconnected: the record stays as it is, with the belongings and the money of the last save.

For players who have left: alive or disconnected in the same way from their character; dead ones lose
the same.

A record that waits for a shuttle (§7.4) without its body having appeared is written as it is, with `waitingforshuttle`.

The money of discarded characters goes to the bank. Everybody who has a record is taken off the list
of bots, so that nobody is saved twice: that is how a bot somebody goes on as leaves it.

### 14.3 Death

**What it costs.** A skill at or above the upper end of what a beginner in the job can have moves towards that end by p %; lower
ones stay. p is `SkillLossPercentageOnDeath` times the resistance `skilllossdeath` the character had when it died, and for coming back
during the round after that once more `SkillLossPercentageOnImmediateRespawn` times the resistance `skilllossrespawn`. (Resistances
come from talents and are factors: 0 = nothing is lost.) Bonuses marked to end with death become 0. The body may be gone when it is
worked out, so the server remembers the resistances and the salary from the moment of death. The losses are paid once per death: coming back
during the round pays them, else the save at the round's end.

**Who comes back in a round of the campaign** (in addition to `net-respawn.md` §2; numbers, countdown and shuttle as there):

| The player's record | |
|---|---|
| none | as in any round |
| not used in this round (somebody who joins late) | aboard the main submarine, with their things and without a penalty, also when the others come by shuttle |
| used, the character lives | they do not wait: they get control of it again |
| used and dead, mode *mid-round* | only with the answer *now* (§7.5) |
| used and dead, mode *between rounds* | nobody comes back |
| dead for good | never, unless they have chosen a bot that comes by shuttle (§7.4) |

With *permanent death* the respawns run too, for the first two and the last. Bots of the campaign never come back during a round.

Whoever comes back after dying: the losses above, the first things of the job, a new record that counts as used; the salary is the one of the dead character. The
wallet is what the record says, and that is the one of the last save (or empty, if somebody has taken the money of the body, §6.4): what was earned since
stays with the body, what was spent since is there again. Nobody carries it over at death. If the crew begins in the outpost (`round-flow.md` §5.3) they appear there, not aboard. The shuttle
brings suits, but no scooters.

**Permanent death** (`RespawnMode` *Permadeath*). At the moment of death, unless it is by disconnecting: the record loses belongings,
health and wallet and is marked `permanentlydead`; the player only watches from now on; the session counts it for the account
(`permadeaths`, §15.1). No round start gives them a character until they go on as a bot (§7.4). A new character cannot be made: giving
up the old one is not offered in this mode.

In **ironman mode** (`IronmanMode` with permanent death) nothing brings the player back, and this one record is written into the
file of the characters at once, in place of the older one with the same account and address: loading the save again does not help. The other
records in the file stay as they are.

**Experience for the next character.** A character that dies with the ability `RetainExperienceForNewCharacter` leaves its experience to the player; so does every
living one with it at a transition. The next character of the player that appears (at a round start or during a round) has at least that
much, and what was kept is gone. Matches original behaviour: it is lost when the server ends; the original collects it for the save but
never writes it.

### 14.4 Discarding

A player may give up the character: the flag in `SyncIds` (§2.1) and in the character
block (`net-round-start.md` §6). The record goes, the player creates a new one. Without that flag a
player with a record cannot change the character; what they send is ignored. While the character lives in a round it stays theirs
until the round is over.

**In the lobby** the character area (`net-lobby-screen.md` §8) of a player with a record shows that character and cannot be changed:
name (not editable), portrait (1, 0.16), then

- alive: the job (`SubHeadingFont`, centred), `Skills`, and each skill as "  - name: level" in the small font, the brighter the higher (white × (0.5 + level / 200)); without the skills only outposts know;
- dead for good: `deceased` (large, centred) and `lobby.ironmaninfo`, or `lobby.permadeathinfo` and `lobby.permadeathoptionsexplanation`; the tick box for watching is off.

At the bottom (0.8, 0.1) the button `CreateNew`, not with permanent death. It asks `NewCampaignCharacterHeader`, `NewCampaignCharacterText` with `Yes`, `No`. After *yes* the
area is the one for a new character, and the client's messages carry the flag until the server has no record of the old one any more (Abyssal: the original
drops it when the round begins or the character is applied).

### 14.5 The question after death

Only in a campaign. It appears 1 s after the player's own character has died, and 1 s after the server says that a decision is pending
(`net-respawn.md` §6) unless a bot was chosen; never twice at a time. It goes away with its answer, with the round, or when the player
has a character again.

- Behind it `DeathScreenBackground` over the whole screen, above that `DeathScreenForeground` at the lower edge (as wide as the screen, 20 px lower), both fading
  in within 5 s; the second shrinks to 0.8 and back in 25 s. Music `crewdead` for 25 s.
- `endinground` (large, at 0.2 of the height) while the round is about to end.
- A frame (0.3, 0.3) in the middle; content 0.8 of it, a stretched column with 0.05 between. Its parts fade in one after
  another, each within 1 s, at the second given:

| from | what |
|---|---|
| 0 | `deathprompt.header`, large, centred |
| 2 | how they died: the affliction's own text, else `Self_CauseOfDeathDescription.<kind>` (or `.Damage`); not if unknown |
| 3 | permanent death: `deathprompt.permadeathnotification`, then `deathprompt.takeoverbotexplanation`, in ironman mode `deathprompt.ironmanexplanation`. Else, if anything is lost: `respawnskillpenalty` with the percentage of the setting in red |
| 4 | a row (1, 0.15) with two buttons, see below; in ironman mode only `spectatebutton` (half as wide, in the middle) = wait |
| 5 | small buttons (0.6 wide, right), see below |

- Left button `respawnquestionpromptwait` = wait. Right button: `deathprompt.respawnnow` = now, on only in the mode *mid-round* (in *between rounds* with the tooltip
  `respawnnotavailable.respawnmode.betweenrounds`); with permanent death `deathprompt.takeoverbot`, only with `AllowBotTakeoverOnPermadeath`, on only while there is a bot to go on as.
- Small buttons with permanent death: in a friendly outpost `npctitle.hrmanager` opens the window for hiring (§7.4) and closes the question. Else
  `deathprompt.showskills` and `deathprompt.newcharacter`.

Each of the last three buttons opens a panel right of the frame and closes it again:

- *Skills* (as large as the frame): three columns, 0.4, 0.3, 0.3: `Skills`, `deathprompt.SkillsLostHeader`, `deathprompt.respawnnow`; the skills, highest first. In the second and third what is left after
  dying, and after coming back now, and in brackets in red what is lost against the highest value of the round. Without resistances. `Close`.
- *New character* (1.5 times as high): the lobby's character area for a new character, `Cancel`, `ApplySettingsYes`. The latter asks like the button of the lobby
  (§14.4) and sends the character with the flag; the question stays open.
- *Bots* (as large as the frame): a list of those one can go on as, in the rows of the hiring window without their price: bench members, living bots, those hired but not here
  yet. `Cancel`, `inputtype.select` (off without a choice) sends `Takeoverbot` and closes the question. The list follows the news of the crew.

**At the top left**, right of the line about respawns (`net-respawn.md` §7), as long as the player has no character:

- not permanent death: a tick box `respawnquestionpromptrespawn` (tooltip `respawnquestionprompt` with the percentage of the immediate respawn) for *now*;
  shown once the player has had a character in this round, or has none in the campaign;
- permanent death: `takeoverbotquestionprompttakeoverbot` (only with the setting) opens the list of bots in the middle of the screen, and `npctitle.hrmanager` in a
  friendly outpost the window for hiring;
- nothing in ironman mode, and nothing while the shuttle is about to leave.

**The new name.** Whoever goes on as a bot finds in the tab menu, talents, a button `button.RenameCharacter` (tooltip and text `permadeath.rename.description`),
on until it was used: a box with a field, `Confirm`, `Cancel`. It sends the crew message of §7.1.

## 15. The save

Container, session document and all records are those of `save-format.md`. The differences:

### 15.1 The session document

Root: `ismultiplayer="true"`; `respawnmode` with the server's setting; `campaignid` (int, §13.1), the
last attribute; `permadeaths` with one `account id permadeathcount` for every account that has died for
good.

Element `MultiPlayerCampaign` with the attributes of `SinglePlayerCampaign` (`save-format.md` §5.2) and
these children in this order:

| # | Element | Remarks |
|---|---|---|
| 1 | `campaignsettings` | empty `PresetName`, `TutorialEnabled="False"` in a campaign begun on a server |
| 2 | `stats` | |
| 3 | `TraitorManager` | `version`, one child per earlier traitor event |
| 4 | `Wallet` | the bank |
| 5 | `eventmanager`, `eventlog` | |
| 6 | `unlockedrecipe` | 0…n |
| 7 | `Metadata`, `map`, `cargo`, `upgrademanager` | |
| 8 | `creatures` | only if a round has ended with a save before |
| 9 | `bots` | `hasbots`; in place of `crew` |

Reading as in single player, with the element's kind decided by its name alone (any case). Further:

- `bots` is read by a server only. `hasbots` (default false) says that the bots of the lobby's settings
  have joined already, so that they come once. Its `Character` children are those of the crew list with
  belongings, health and orders; those on the bench have `IsOnReserveBench`. An `activeorders` child is
  read (older saves), never written.
- Who is written to `bots`: with a level loaded, everybody on the bench, new hires who have not arrived,
  and those whose body exists and lives. Not the dead, not the players (§14.2).
- `savedexperiencepoints` is understood by the original's loader, but no version of the source writes
  it. Abyssal keeps it like any unknown element.
- A client reads the same document and ignores `bots`.
- `crewlistindex` and `lastcontrolled` of a character (`save-format.md` §5.9.1) are written by a client only,
  so they are missing here and in the characters' file.

### 15.2 The players' characters

`CharacterData.xml` beside the save (§15.3), without a version:

```text
CharacterData
  CharacterCampaignData  name, address, accountid, waitingforshuttle
    Character   as in the crew list, without belongings, health and orders
    inventory   (none after a reset)
    health      (none after a reset)
    orders
    Wallet      (none after a reset)
```

Reading: every child of the root is a record, whatever its name. `name` missing → `Unnamed`; `address`
falls back to `endpoint`, then `ip`; `accountid` to `steamid`; the character is also accepted as
`characterinfo`. A record without `Character` is possible (a client that never had one) and useless.

*Comparing accounts and addresses.* An account is a Steam id in either notation
(`STEAM_<universe>:<y>:<rest>`, `STEAM64_<number>` or the bare number; equal numbers are equal) or
`UNAUTHENTICATED_<name>`, which a server without authentication gives everybody: there **the name is the
account**. Anything else is no account. An address is an IP address (IPv4 inside IPv6 is the IPv4
address, all loopback addresses are equal, also `localhost`) or a Steam id. Anything else is equal to
nothing: `Hidden`, and `PIPE`, which is written for the owner of a server started from the game's menu. A record belongs to a client if both have an account and these are equal; if one of
them has none, if the addresses are equal. Two records are duplicates if account **and** address are equal.

*Reset*: belongings, health and wallet are dropped. *Permanent death*: reset, `permanentlydead` in the
character, and one more in `permadeaths`.

Abyssal keeps what it cannot read (a character without a species, unknown elements and attributes)
where it was and writes it back; the original refuses the campaign because of such a record.

### 15.3 Files

- Folder: `Multiplayer` in the save folder (`save-format.md` §2.2).
- `<name>.save` and `<name>_CharacterData.xml`; backups `.<name>.save.bk<N>` and
  `.<name>_CharacterData.xml.bk<N>` with the same *N* (`save-format.md` §8.4).
- A missing file of characters is an error message; the campaign loads without records.
- Loading a backup reads the characters of that backup.
- Deleting a save deletes its backups and the file of the characters. The original leaves the backups of
  the characters behind; Abyssal deletes them too.

Abyssal writes both files completely under temporary names and then renames them one right after the
other. The two can still get out of step if the machine dies between the renames; in the original that
gap is as long as packing the save.

## Sounds

The game's own, with the screens that exist: money (`store.md`, floating message with sound for one's
own character), the ready check's tick each second (`PopupMenu`), the end-of-round music, the music after one's own death (`crewdead`, 25 s) and
that of the ending, `ConfirmTransaction` for taking control of a candidate. Messages themselves have none.

## Decisions for the user

None.

## Test plan

- `abyssal-net/src/campaign/`: every message forth and back, at least one with its bytes worked out by
  hand, cut short, with impossible counts and values.
- The campaign block inside lobby and round updates; what follows it must still be found.
- A server and its clients over the loop, with the install: `abyssal-net/tests/campaign_round_install.rs`
  (travel, save, load, join late), `campaign_trade_install.rs` (buy, sell, upgrades, exchanges, wallets, votes; both
  sides and the written save compared) and `campaign_people_install.rs` (hire, bench, rename, fire, heal, ready
  check, news of the map; the same) and `campaign_death_install.rs` (dying, waiting, coming back in the outpost and by shuttle,
  permanent death, ironman mode, going on as a bot, a candidate or a bench member, giving up a character, leaving and coming back;
  the same).
- What death takes, records and going on as somebody else, with hand-written content: `abyssal-world/tests/net_campaign_death.rs`.
- Who pays and whose goods they are, with hand-written content: `abyssal-world/tests/net_campaign_trade.rs`.
- Hiring, bench and clinic by role, with hand-written content: `abyssal-world/tests/net_campaign_people.rs`; news of the map:
  `event_requests.rs` there.
- The windows with the largest amounts and long names in three languages and two sizes: `view/services/tests/crew_money.rs` and
  `crew_people.rs` in `abyssal`; the question after death with its panels, the controls at the top left, hiring in the place of the
  dead, the character in the lobby and the new name: `after_death.rs` there.
- Setting up without rounds: `abyssal-net/tests/campaign_lobby.rs` (a server and up to three clients on an
  in-memory network, a small hand-written map).
- Saves: hand-written `session_multiplayer.xml` and `character_data.xml` in
  `abyssal-formats/tests/fixtures/`; with real saves of the original
  `abyssal-world/tests/multiplayer_saves_install.rs` and `abyssal-formats/tests/real_save.rs`
  (folder in `ABYSSAL_MP_SAVE_DIR`, `ABYSSAL_SAVE_DIR`).

## Implementation status (Abyssal, 2026-12-25)

ADR 0034, steps 1 to 8: §2–§15. Not yet: the debug teleport (§4 step 4), giving up a character in the tab menu during a round (the
original has the lobby's button there too; the question after death and the lobby have it), the camera's last look at the submarine at a
round's end on a client.

Differences from the original that a client can notice:

- A round that ends without being saved takes the campaign back to its last save at once, with a new
  campaign number. The original keeps the state in memory until somebody continues, so money spent
  and reputation lost in the round that was given up stay; Abyssal's players find what the save says.
- The money of a discarded character goes to the bank when it is discarded, not with the next save.
- Whoever wants goods at once and may not have them gets only the *new* ones with the submarine. The
  original also takes the mark off what others have bought, and so sells that a second time.
- The part about sales lists what was sold in the round, as gone (`removed`), and the goods go into the
  stock at the round's end as in single player. The original's list is always empty (§4 step 6d).
- Purchases of a round are never more than the stock had at its start; the original looks at each command
  alone.
- Items can only be sold by whoever carries them, or from the submarine, by the rules the client's window
  has; the original's server believes the client.
- At a merchant or desk only the distance counts, not whether they see each other.
- A transfer to somebody who does not exist does not happen.
- Lost shuttles: not paid for, because Abyssal leaves none behind.
- A submarine that the crew has bought by the time a vote to buy it passes is not paid a second time.
- After hiring, the list of pending hires names only those who could not be hired (§7.2). The original's client complains in its
  console about the others, because they are no candidates any more.
- Somebody for whom there is no place in active service is not hired and not paid. The original takes the money, and the person
  is gone.
- A bot that dies on the bench (§7.3) is saved as it was before the round.
- Nobody can give up a character that lives in the round, or one that is dead for good. The original's server believes the client.
- Whoever comes back to the server after their abandoned body has disappeared waits for the next round and has everything then. The
  original asks them as if they had died, and coming back at once costs skills and belongings.
- A transfer of control needs a living bot. The original asks only whether nobody plays it.
- The tick box for coming back at once is not shown when nobody comes back during a round; in the original it is there and does nothing.
- In the lobby the character area drops the lines of skills that have no room any more.

## Verified with the original

An original client on an Abyssal server (2026-12-25, recorded): it joins while the first round runs, gets the
save, builds the outpost's round from it, watches, gets its character when the respawn time is over, travels with
the others, sees the campaign's summary (who, where from, reputations), builds the second round between the
locations, and shows the wallets, the bank and the salaries as they are. No error in its console; both level checks
agree. The campaign was begun and led by Abyssal's headless player.

Abyssal's headless player on an original server (2026-12-25, recorded): it begins a campaign, both rounds (the
outpost, the way to the next location) are confirmed by the server, no event is unreadable. The server offers its
saves only when somebody in charge selects the campaign mode, even if it is selected already. (Abyssal's client selects
it again, once, when it is offered nothing for two seconds.)

**Messages.** `xtask net-decode` reads each to its end, writes it again and compares the bits. In the recordings above
and in eight more of Abyssal's headless player on an original server (`xtask net-play --deed …`), every one came
out the same: the campaign block with the ids around it in both directions, the list of saves, the
backups, the setup of a new campaign, wallets, the crew, the clinic, votes.

**What the original's server made of Abyssal's wishes** (2026-12-25, recorded):

- *Setting up*: a campaign with eleven unusual settings; the server's save has each where it belongs, so the
  order of the settings struct (§11.2) is right.
- *Trade*: goods bought at once and for the journey, sales from the pockets and from the submarine. The prices are to the
  mark those of Abyssal's client; the `buyer` in the save is the number Abyssal gives the character
  (`character-info.md` §5.9). After every command the wallet and the bank are told, changed or not (§4 step 2).
  Without a selected location the server picks one with the first command (§4 step 5). Far from any merchant nothing
  is bought: `StoreChangesRejected` names the four parts about goods, and the client has them as before again.
- *Upgrades and exchanges*: paid from the wallet first, then from the bank; the save has the upgrade.
- *Crew*: hiring takes two messages (§7.1); the bench, renaming and firing. *Clinic*: everything of everybody (§8, number 8), then healing; price and
  strength as the server worked them out.
- *Ready check* of a player alone on the server: the start with the author among those asked, their own *yes*, and at once the end
  with it; no step 1.
- *What Abyssal's client makes of the answers*: after each of them its windows have the server's crew, bench, pending hires and
  candidates (`net-play --deed …:people`), also after a bot in active service has gone to the bench.
- *What Abyssal's server says* was compared with these answers for the crew and the clinic: the status of candidates before, on
  and off the list, who is where after hiring, moving, renaming and firing, whose reply it is, an empty list for "everything" of a
  healthy crew. The differences are listed above.
- *Positions in the outpost.* Up to 42 updates for bodies the client does not have come in the first seconds, while characters
  appear: positions are not kept in order with the events that create them, and overtake them. Corrections of about 826 m were the
  distance between the outpost's own space and the open sea: where two rooms meet, server and client change the space
  some ticks apart. Abyssal's client takes that for the same place (`client_round.rs`, `same_space`); with it the largest
  correction in 40 s with such a change was 2.2 m, in the first moments of the character.
- *Heights in the outpost.* A place aboard is told in the hidden space of its submarine, which begins above those loaded before it:
  their heights count with the outer walls (`physics.md` §3.11), not only the rooms. With the rooms alone the outpost was 2.21 m
  too high here: the first answer pushed the own character through the floor, it stood on what is below, and about 15
  answers a second corrected it by 0.065 m. With the walls the same outpost gave 79 corrections in 69 s, 0.18 m at most, nearly
  all of them sideways while walking.
- *Money*: a transfer from the bank by somebody with *manage money*, salaries, all salaries reset.
- *Votes*: a new submarine for the journey, alone on the server: `started`, then `passed`, then none. The next round is
  with that submarine.
- *Entity ids after an exchange* (§13.3): a railgun ordered for the large mount of the Berilia. In the next round the
  server put five `railgunshell` with ids following each other into the item that is the new loader in Abyssal's copy;
  they came after everything that is loaded and after the player's character. No event of that round
  was unreadable or named something unknown, so nothing that was loaded has moved.

- *Death* (2026-12-25, five recordings): with respawns during the round, the server asks once and again until it has the answer, and
  brings the player back with the next respawn after "now". With permanent death a bot of the crew was taken over at once, one of the bench
  too (without a shuttle), and a candidate was hired and taken over; its new name
  was taken once and refused the second time. The record in the file beside the save is the one of the bot then (with its first name as
  `originalname`), and the bot is gone from the crew list of the save. After its death too the record says so (`permanentlydead`).
  Skills, all at 90 before, at 50 % and 20 %: after coming back at once 66, 57, 51, 51 and 42 for an engineer (upper ends 50, 35, 25, 25, 10),
  after waiting for the next round 70, 62.5, 57.5, 57.5 and 50; Abyssal has the same. 300 given to the wallet in the round were gone in both
  cases: after coming back it had what the save said (0), after waiting the record had no wallet and no belongings. A candidate with the
  salary 1504 cost 752 at 50 %. Two deaths for good are counted for the account (`permadeathcount`).
  When nobody lives and nobody can come back for certain, the server says that the round ends in 120 s, also where respawns without a
  shuttle are on.

## UNVERIFIED

- These messages against real traffic: `Stores`, the events of §10, a ready check or a vote that
  others have to answer.
  Record them with `xtask net-play --deed …` through `net-relay`, read them with `net-decode --campaign yes`.
- An exchange for a gun that was owned before: its loader should come with nothing (§13.3).
- A campaign saved by Abyssal's server, loaded by the original's.
- How an original client reacts to a true count in the ready check while somebody is in the lobby
  (§9): start one and look at its list.
