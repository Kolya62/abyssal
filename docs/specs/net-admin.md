# Networking — running a server

Phase 6 (ADR 0032, ADR 0033). Who may do what on a server, how players are thrown out and kept out, and
the windows and console commands for it. The settings themselves and the messages of the lobby:
`net-lobby.md`; the lobby's screen: `net-lobby-screen.md`.

## Sources

- `BarotraumaShared/SharedSource/Networking/ClientPermissions.cs` — the rights, the presets
- `BarotraumaShared/SharedSource/Networking/Client.cs` — the permissions block
- `BarotraumaShared/SharedSource/Networking/ServerSettings.cs`, `BanList.cs`
- `BarotraumaServer/ServerSource/Networking/ServerSettings.cs` — the file of rights
- `BarotraumaServer/ServerSource/Networking/BanList.cs`, `Client.cs`
- `BarotraumaServer/ServerSource/Networking/GameServer.cs` — `OnInitializationComplete`,
  `ClientReadServerCommand`, `KickClient`, `BanClient`, `BanPreviousPlayer`, `UnbanPlayer`,
  `DisconnectClient`, `UpdateVoteStatus`, `UpdateClientPermissions`
- `BarotraumaServer/ServerSource/Networking/Primitives/Peers/Server/ServerPeer.cs`, `LidgrenServerPeer.cs`
- `BarotraumaServer/ServerSource/DebugConsole.cs`, `BarotraumaShared/SharedSource/DebugConsole.cs`
- `BarotraumaClient/ClientSource/Networking/GameClient.cs` — `SetMyPermissions`, the requests,
  `CreateKickReasonPrompt`
- `BarotraumaClient/ClientSource/Networking/BanList.cs`, `ServerSettingsUI.cs`, `ServerSettings.cs`,
  `KarmaManager.cs`, `ServerLog.cs`
- `BarotraumaShared/SharedSource/Networking/KarmaManager.cs`, `ServerLog.cs`
- `BarotraumaClient/ClientSource/Screens/NetLobbyScreen.cs` — `CreateModerationContextMenu`, `SelectPlayer`
- `Libraries/BarotraumaLibs/BarotraumaCore/Networking/Primitives/AccountId/`, `Address/`
- Install: `Data/permissionpresets.xml`, `permissionpresets_player.xml`, `clientpermissions.xml`,
  `bannedplayers.xml`, `karmasettings.xml`, `languageoptions.xml`

## 1. Rights

A set of flags, and the names of the console commands somebody may use. The names count only with the
flag `ConsoleCommands`.

| Bit | Name | Bit | Name |
|---|---|---|---|
| 0x1 | ManageRound | 0x400 | ManagePermissions |
| 0x2 | Kick | 0x800 | KarmaImmunity |
| 0x4 | Ban | 0x1000 | ManageMoney |
| 0x8 | Unban | 0x2000 | SellInventoryItems |
| 0x10 | SelectSub | 0x4000 | SellSubItems |
| 0x20 | SelectMode | 0x8000 | ManageMap |
| 0x40 | ManageCampaign | 0x10000 | ManageHires |
| 0x80 | ConsoleCommands | 0x20000 | ManageBotTalents |
| 0x100 | ServerLog | 0x40000 | SpamImmunity |
| 0x200 | ManageSettings | 0x7FFFF | All |

In files flags are written by name, joined with `, `; also `None` and `All`. Letter case does not matter
to Abyssal.

### 1.1 Presets ("ranks")

`<PermissionPresets>` with children `name`, `description`, `permissions` and `<Command name="…"/>`; the
commands count only with the flag. The game's file comes first, then the player's own file; a preset of the
same name replaces the earlier one and goes to the end. A preset with a wrong permission name has none.
Shown as `permissionpresetname.<name>` and `permissionpresetdescription.<name>`, else as in the file.

Somebody has a preset if flags and commands are the same. The commands keep the names from the file even
if this server cannot carry them out: an original client finds the preset by comparing the lists.

Abyssal reads both files of the install, and a `permissionpresets_player.xml` of its own beside the
server settings after them.

### 1.2 Who has which

- The owner has everything, always; nobody can change that.
- Anybody else gets what is saved for them, else the preset `None`, else nothing.
- Every change is saved at once in `clientpermissions.xml`: `<ClientPermissions>` with one
  `<Client name accountid|address preset|permissions>` each, and `<command name="…"/>` children with the
  flag `ConsoleCommands`. Who has the preset `None` is left out. With `preset` the commands of the file come
  on top of the preset's.
- A client is found by the account it has proven, else by its address.

Abyssal keeps the file beside its own server settings. Without one the install's is read, never written.
`preset` holds the preset's name (the original writes the translated one; both are understood in English).
An entry whose preset or permission is unknown is skipped with a warning (the original stops reading there).

**Accounts.** Abyssal cannot check a ticket yet (ADR 0032), so nobody has a proven account, and entries by
account wait for that day unchanged. On a server without authentication the original takes the *name* for an
account (`UNAUTHENTICATED_<name>`) and gives saved rights to whoever comes with that name. Abyssal does not:
such entries are kept but give nothing; rights are saved by address.

### 1.3 Telling the clients

The permissions block (`net-lobby.md`) goes to everybody when somebody joins or their rights change, and the
one who joins gets everybody's. An original client forgets what it hears of a player it does not know, so
the server waits until the recipient has confirmed the newest client list, 10 s at most.

Who gets *manage settings* or *ban* needs the settings block again; so does who loses them.

## 2. Requests

`ServerCommand` packets beyond the table of `net-lobby.md` §5:

| Bit | Request | Content |
|---|---|---|
| 0x8 | lift a ban | bool by name, pad, string: the name or an address |
| 0x400 | change rights | a permissions block with the session number of the player meant |

The server checks the right named by the bit for every request and logs a refused one. Requests about a
player who is not there, about oneself or about the owner do nothing; for a kick or ban the one who asked
reads `ServerMessage.PlayerNotFound~[player]=…` in the console, in the server's language.

## 3. Kick and ban

- **Kick**: names match without regard to case. An empty reason becomes
  `ServerMessage.KickedBy~[initiator]=<name>`, for a ban `ServerMessage.BannedBy~…`.
- **Ban** works on those who have left since the server started too, by their last name. 0 seconds: for
  good.
- Everybody reads `ServerMessage.KickedFromServer` / `BannedFromServer` with `[client]`, and the reason:
  `/ /ServerMessage.Reason/: /<reason>`. The one concerned gets the reason with the disconnection.
- **Vote**: whoever is there may vote once against each of the others, if `AllowVoteKick`. Needed are
  `KickVoteRequiredRatio` of the clients who are there for more than `DisallowKickVoteTime` seconds, at least
  2. Then a ban for `AutoBanTime` with the reason `ServerMessage.KickedByVoteAutoBan`. The owner and those who
  may kick, ban or lift bans cannot be voted out. Votes against somebody who leaves count again when they
  come back, as long as the voter is there; after a ban by vote they are forgotten. A voter who leaves takes
  their votes along.

### 3.1 Whom a ban meets

The account, if it is proven, and the other accounts it is known by; else the address. An address of this
machine cannot be banned. Everybody who joins is compared by address before the handshake and by account in
it. On a server without authentication the original bans the *name* (`UNAUTHENTICATED_<name>`), which a new
name gets around. Abyssal bans the address, and the name only where the address cannot be banned: behind a
relay everybody has an address of this machine. Bans by name are honoured.

A ban of the same address or account replaces the old one. Ended bans are dropped.

### 3.2 The file

`bannedplayers.xml` beside Abyssal's server settings: `<bannedplayers>` with `<ban name reason
address|accountid until>`; `until` in seconds since 1970, left out for good. Without the file the install's is
read, whose `expirationtime` is a .NET date in binary form (100 ns since the year 1; the two highest bits say
what it is relative to).

### 3.3 The list

Those with the right to *ban* get it in the settings block (`net-lobby.md` §4), the owner with address or
account. The window is a tab of the server settings (§6).

## 4. The player's window and menu

Beyond `net-lobby-screen.md` §9.

**Can be kicked**: everybody but the owner and those who may kick, ban or lift bans.

**Menu** (right click), in this order: `ModerationMenu.ManagePlayer`; `Rank` with a menu of the presets
beside it, enabled for those who may *manage permissions* and not for oneself; `Mute`/`Unmute`; `Kick` or
`VoteToKick`; `Ban`. Choosing a preset asks `giverankprompt` (`[user]`, `[rank]`), for one without flags
`clearrankprompt`; `Yes` / `Cancel`. The presets have their descriptions as tips.

**Window**: with the right to *manage permissions*, and if the player is not the owner, it is (0.28, 0.5), at
least 550 wide. Between name and buttons:

- `Rank` (sub-heading) and a drop-down (1, 0.1) with the presets and `CustomRank`; choosing a preset gives it
  at once; `CustomRank` changes nothing;
- two columns with a gap of 0.05: headers `Permissions` and `PermittedConsoleCommands`, a tick box
  `clientpermission.all` that sets the whole column, and a list of tick boxes in `SmallFont`:
  `ClientPermission.<flag>` with `ClientPermission.<flag>.description` as tip, and the names of the console
  commands with their help. Every change goes to the server at once and the drop-down shows the preset that
  fits, else `CustomRank`.

For oneself everything is shown and nothing can be changed.

The list of commands is what this machine knows: Abyssal's own list of what a server carries out (§7), the
commands of all presets, and those the player has.

## 5. One's own rights change

Unless one is the owner, a box replaces an earlier one of the kind: `PermissionsChanged` (`LargeFont`), then
two columns. Left `CurrentPermissions` and `- ClientPermission.<flag>` for each; without any
`PermissionsRemoved` over both. Right, with the flag, `PermittedConsoleCommands` and a list of them in
`SmallFont`. `ok`. The settings window closes. Rights that are the same open no box.

## 6. The settings window

`ServerSettingsButton` in the lobby opens it for everybody. A blocker, a frame (0.5, 0.85), at least 400 × 430,
in it from the top: `serversettingsbutton` (`LargeFont`), a row of four `GUITabButton`s
`ServerSettings<name>Tab` (ServerIdentity, General, Antigriefing, Banlist), the page in an `InnerFrame`, and
`Close` at the lower right (0.25). A click beside the frame closes too. *Banlist* is enabled for those who may
*ban* or *lift bans*.

- Without the right to *manage settings* everything can be read (0.8 of the opacity) and nothing changed; the
  lists scroll, the side panels open.
- What the player changes is sent when the window closes, name and message also when their box loses the focus:
  only settings whose control says something else than when it was filled.
- News from the server fill the controls the player has not touched.
- The window closes when one's own rights change (§5).

Labels are in the left half, the control in the right; a slider has its value at its right. Values that a slider
cannot show exactly count as unchanged.

### 6.1 Server

`ServerName` (60 characters; an empty one flashes and the old one returns); `ServerMOTD` with a counter `n / 2000`
at the right end, below it a list 0.2 high with a text box of several lines (Enter begins a new one; empty:
`ClickToWriteServerMessage`); `ServerSettingsPlayStyle`: a carousel of `servertag.<style>`; `Password` with the
button `ServerSettingsSetPassword`, which asks in a box (masked, `OK`/`Cancel`) and sends the command
`setpassword "<text>"` (§7); `BanAfterWrongPassword`; `ServerSettingsPasswordRetriesBeforeBan` 0–10; `MaxPlayers`;
`Language`, a drop-down with the options of `languageoptions.xml`. `publicserver` is not there on servers that are
joined by address: these cannot change it while they run.

### 6.2 General

| Header | Settings |
|---|---|
| `serversettingscategory.roundmanagement` | AllowEndVoting; EndVoteRequiredRatio 0.5–1 by 0.1; SubSelectionMode and ModeSelectionMode (`Manual`, `Random`, `Vote`); AutoRestart; AutoRestartInterval 10–300 by 10; StartWhenClientsReady; its ratio 0.5–1 by 0.1; RandomizeSeed |
| `gamemode.pvp` | PvpTeamSelectionMode; PvpAutoBalanceThreshold (`.Off`, 1, 2, 3) |
| `serversettingsroundstab` | VoiceChatEnabled; AllowSpectating; AllowAFK; LosMode; ShowEnemyHealthBars; DisableBotConversations |
| `serversettingscategory.misc` | AllowFileTransfers; SaveServerLogs; NewCampaignDefaultSalary 0–100 %; DisembarkPointAllowance 0–100; the buttons of §6.3 |

### 6.3 Monsters and cargo

`ServerSettingsMonsterSpawns` and `ServerSettingsAdditionalCargo` open and close a panel to the left and to the
right of the frame, half as wide and 0.7 as high as the page. Not while a round runs.

- Monsters: a tick box for every species, `Character.<species>`, sorted by name. On the wire they are in the order
  of the numbers of their identifiers.
- Cargo: a search box and a list of the items with `allowasextracargo`, or without that attribute those that can be
  bought: picture, name, a number 0–10. At most 20 kinds.

Every message with settings has the whole cargo in it, so a client that changes something else repeats it.

### 6.4 Against griefing

A box with nine tick boxes in two columns: AllowFriendlyFire, AllowDragAndDropGive, KillableNPCs,
DestructibleOutposts, LockAllDefaultWires, AllowRewiring, AllowLinkingWifiToChat, AllowDisguises,
AllowImmediateItemDelivery. Then AllowVoteKick; KickVoteRequiredRatio 0.5–1 by 0.1; AutoBanTime 0 to a day by a
quarter of an hour; MaximumMoneyTransferRequest; LootedMoneyDestination (drop-down); EnableDoSProtection;
MaxPacketAmount 1200–10000 (1200: `ServerSettingsNoLimit`, green; below 3500 red with `PacketLimitWarning`).

**Karma**: `ServerSettingsUseKarma`; only with it a drop-down of the sets of rules (`KarmaPreset.<name>`) and a list
of the rules: `Karma.<setting>` in `SmallFont` at the left, the control in the last 0.3. Rules without a text are
left out. They can be changed only in the set `custom`.

`karmasettings.xml`: children with `name` and the rules in lower case. A server takes the rules of the chosen set at
its start and when another is chosen; without such a set those of `custom`. Changed rules of `custom` are kept.
Abyssal reads the install's file, then its own beside the server settings, and writes `custom` into that.

### 6.5 Bans

A list; per ban a frame of style `InnerFrame` (1, 0.2), at least 70 high, with a `HorizontalLine` under it:

- name and, for the owner, ` (address or account)`; at the right end a small button `BanListRemove` (0.25),
  enabled for those who may *lift bans* and *manage settings*;
- `BanExpires` with `[time]` in local time, or `BanPermanent`, in `SmallFont`;
- `BanReason` and the reason in the reader's words, or `None`, in `SmallFont`, wrapped.

The button takes the row away at once and tells the server the ban's number (`net-lobby.md` §5).

### 6.6 On the server

A change needs *manage settings*, for lifting bans also *lift bans*. Name and message are cut to their lengths; an
empty name changes nothing. The log says who has changed what. Everything is saved in Abyssal's own
`serversettings.xml` at once and read at the next start (the original does the same with its file); cargo is not
kept.

Settings with no effect on Abyssal's servers yet are shown, sent and kept. On one's own server their labels end with
` *`, and a line above says what that means. The list is `WITHOUT_EFFECT` in `abyssal-net/src/server_settings.rs`.

## 7. Console commands

**The client's console** (F3; also over the list of servers and the lobby): while connected every line goes to the
server and is repeated as `Server command: <line>` in cyan, except what only concerns the console and the screen (help,
key bindings, log file, version, readouts). `kick`, `kickid`, `ban`, `banid` and `unban` become the requests of §2, with
the rights for those. The original runs commands it may use but need not relay by itself, and refuses the others without
asking the server; the answer is the same. `abyssal server` reads commands from its terminal.

A client's line goes to the server with the place of the mouse. Answers go to the one who asked, as console
messages:

| Case | Answer |
|---|---|
| without the flag `ConsoleCommands` | `You are not permitted to use console commands!`, red |
| a command that is not in the client's list | `You are not permitted to use the command "<name>"!`, red |
| an unknown command | `Command "<name>" not found.`, red |

The owner may use all. Refusals and uses are logged. Arguments are separated by spaces; quotes hold words
together. A player is meant by name, session number, address or account, in this order.

| Command | What it does |
|---|---|
| `clientlist` | number, name, address, ping of everybody |
| `giveperm`, `revokeperm <player> <flag>` | adds or takes one flag (or `All`) |
| `giverank <player> <preset>` | gives a preset |
| `givecommandperm`, `revokecommandperm <player> <commands…>` | adds or takes commands, `all`: every one; the first gives the flag, the second takes it with the last command |
| `showperm <player>` | what they may do |
| `setpassword [password]`, `setmaxplayers <n>`, `servername <name>`, `servermsg <text>` | changes the setting; everybody reads `PasswordChangedByClient` / `PasswordRemovedByClient` with `[clientname]`; the password is not logged |
| `say <text>`, `msg <text>` | a message of the server in the chat, or in a box |
| `kick <name> [reason]`, `kickid <number> [reason]` | |
| `ban <name> [duration] [reason]`, `banid`, `banaddress <address> …` | the duration in seconds from a client; also `1d 2h 30m` where a person types; not a duration: part of the reason |
| `unban <name>`, `unbanaddress <address>` | |
| `mute`, `unmute <name>` | `net-voice.md` §7.4 |
| `togglekarma`, `showkarma`, `setkarma <player> <0–100>`, `resetkarma <player>`, `togglekarmatestmode` (`karmatestmode`) | `net-karma.md` §8 |
| `traitorlist`, `triggertraitorevent [event]` (`starttraitoreventimmediately`) | `net-traitors.md` §8 |

Rights of the owner cannot be taken: `Cannot revoke permissions from the server owner!` and the like. The
original sends "not found" for some of these only to the server's own console; Abyssal always answers.

## 8. The server's log

Kinds, in this order (the names travel): Chat, ItemInteraction, Inventory, Attack, Spawning, Wiring, ServerMessage,
ConsoleUsage, Money, DoSProtection, Karma, Talent, Traitors, Error.

**On the server**: with `SaveServerLogs` every line goes to those with the right to read the *server log*, as a chat
message of the kind "server log" whose sender is the name of the line's kind, and into a file. Names of players carry
the mark of `net-lobby.md` §6. Files: folder `ServerLogs`, `<server name>_<date>_<time>.txt`, with ` (2)` and so on if
it is there; a new one after `LinesPerLogFile` lines (at least 10). The original writes them when that many lines have
gathered and at the end; Abyssal writes every line at once, beside its settings.

**For now** Abyssal logs chat, the server's own messages (coming, going, kicks, bans, rights, settings, rounds), uses of
the console and errors that clients report. What happens in a round (items, wiring, attacks, money, talents) is not
logged yet.

**In the lobby**: with the right two tabs stand over the chat, `Chat` and `ServerLog` (each 0.5, together 0.05 high).
Without it, also when it is taken, there is only the chat. The log's page:

- left (0.6): a button `UIToggleButtonVertical` (0.05) that turns the order round and is drawn upside down then; the
  list, `SmallFont`, wrapped, in the colour of the kind, always with a scroll bar; the last 500 lines. It stays at its
  end if it is there, else where it is read;
- right (0.4): a list of tick boxes `ServerLog.<text>` in the colours of the kinds, all on (texts: ChatMessage,
  ItemInteraction, InventoryUsage, AttackDeath, Spawning, Wiring, ServerMessage, ConsoleUsage, Money, DoSProtection,
  Karma, Talent, Traitors, Error);
- below (0.07): a box for words the lines must have, whatever their case.

### 8.1 The top right corner during a round

A row at the right end of the area for the top buttons (11 units from the edges, 50 high; units of the interface's
scale), from right to left, 5 pixels between them, each 0.1 of the area wide and at least 150 pixels:

- a tick box `EndRound` (0.4 high; words that are too long get smaller letters, where the original breaks the line): this player's vote for ending the round. It is there while the setting
  *AllowEndVoting* is on and the player has had a character in this round; its room stays free otherwise. While anybody
  votes for it the count stands behind the words (` 1/3`: votes and those who may vote). A player who sees no tick box
  sees `EndRoundVotes` (`[votes]`, `[max]`) in its place, `SmallFont`, white. Every round begins without the tick;
- a button `ServerLog` (0.6 high) for those with the right to read the log, not while the campaign's windows are open. It opens
  the window below and closes it. When the right is taken the window closes;
- a tick box `CamFollowSubmarine` (0.4) while the player has no character: whether the free camera goes with the submarine
  that is closest to it (`camera.md` §3.1, §9.3). It is on when the game starts.

The row is hidden while something the character uses hides the interface (a periscope).

**The window**: over a darkened screen, 0.5 × 0.5 and at least 700 × 500, in it 0.95 × 0.9. Left 0.25: the tick boxes of
the kinds, 30 pixels high, one size of letters. Right 0.75, from above, 0.02 between: `ServerLog.Filter` (0.2, heading)
and the box for words (0.8), which has the keyboard at once; the button that turns the order; the lines, scrolled to the end; `Close` (0.25,
at the right). A click beside the window closes it too.

## Sounds

The interface's own: clicks, lists, drop-downs, the box's.

## Decisions (Abyssal)

- Rights and bans go by address while accounts cannot be checked (§1.2, §3.1): names prove nothing.
- What a server answers in the console and writes into its log is English, as in the original: it does not know the
  reader's language. Kicks, bans and joining are keys that every client puts into its own.
- Whoever may *manage permissions* can give rights they do not have themselves, as in the original.
- Escape closes the log's window (§8.1). In the original it first takes the keyboard from the box and then opens the pause
  menu over the window.

## Test plan

- Unit tests with hand-written files: names of flags, presets and their order, both files in both directions,
  the original's dates, whom a ban meets.
- `abyssal-net/tests/admin_lobby.rs`: over the loopback, without the install: rights come and go and survive a
  restart; refused requests; kick, ban, unban by name, by number and by vote; the console commands of §7; settings,
  cargo and monsters; who gets the log. `tests/admin_host.rs`: the server's own console and all its files over a
  restart; with the install: the game's presets, karma rules, rights and bans are read.
- `abyssal-ui`: the settings window, the rights and the log with hand-written data (what is sent when);
  `tests/net_admin_install.rs`: pictures and bounds of all of them and of the corner of §8.1 in three languages and two
  sizes; the corner's clicks.
- An original client on an Abyssal server (2026-12-25): after `giverank Tester Admin` at the server's console it has the
  button of the server's log in the round and reads it in the right colours, gets the answer of `clientlist` in its own
  console, returns to the lobby alone, ends the round, and changes settings (the tick box of the automatic restart, karma in
  the settings window); the server notes each change by name, and the karma rules it shows are the server's.
- **UNVERIFIED**: an original client that gives a rank to somebody, kicks, bans and lifts a ban.
