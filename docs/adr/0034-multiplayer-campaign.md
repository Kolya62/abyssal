# 0034 — The multiplayer campaign

## Status

Accepted (2026-12-25), including that Abyssal's server checks hiring and starting a round for
permission, which the original leaves to its clients (§8). Design for the server and client logic, written with the wire formats
(`abyssal-net/src/campaign/`) and before anything uses them. What the original does is in
`docs/specs/net-campaign.md`; this document says how Abyssal does it. Extends ADR 0021 (round flow) and
ADR 0033 (multiplayer session).

## Context

- The single-player campaign works: `GameSession` (map, stores, trade, services, save archive),
  `start_campaign_round`, `campaign::round_end`, `services::*`, and the screens, which act on a
  `RoundView` and read it back.
- A lobby round works for several players: `ServerSession`/`ServerRound`/`Host` on the server's thread,
  `ClientSession`/`ClientRound`/`Link` in the game. The server compares its simulation with what the
  clients know instead of announcing every change (ADR 0033 "As built").
- The original's clients keep a full copy of the campaign, change it at once and send the whole wish.

Two campaigns, one for a player and one for many, would drift apart. So the question for every part is
how the existing code serves several people.

## Decision

### 1. One campaign code, three roles

`GameSession` stays the only model of a campaign. `CampaignRound` (`campaign/round_state.rs`) gets

- `role: CampaignRole` — `Alone` (default), `Server`, `Client`;
- `players: Vec<EntityId>` — the living characters of players. `Alone`: the controlled one;
- `wallets: Wallets` — money and salary per player character; empty when `Alone`;
- `actor: Option<Actor>` — on whose behalf something is done now: the character, whether they may use
  the bank, whether goods may be handed over at once;
- `asks: Vec<CampaignAsk>` — what a client's player wants that only the server can do.

The functions of `services`, `store` and `campaign` keep their signatures. Those that ask "who pays, who
gets it, whose pockets" ask the actor instead of `sim.controlled()`. The server wraps each request in
`services::on_behalf_of(view, actor, |view| …)`, like `Simulation::as_told` does for news. Without an
actor everything is as in single player, so the existing tests keep their meaning.

A **client** does what the original's client does: map, stores, upgrades and repairs change its own copy
at once; hiring, the clinic and money transfers wait for the server. The functions of the latter push
a `CampaignAsk` when the role is `Client` and return without a change. The screens need not know.

### 2. What is sent, when, by which comparison

`abyssal-net/src/bridge/campaign.rs` turns the session into the wire's parts and back: one pair of
functions per part (`map_state`/`apply_map`, `refit_state`/`apply_refit`, `goods_of`/`apply_goods`, …).

**Server.** `CampaignWatch` keeps the last value of every shared part and the `UpdateIds`. Ten times a
second, and right after a request, it builds the parts anew and compares; what differs gets a new number.
`Trade::revision` and the map's selection are looked at first, so that a quiet campaign costs nothing.
Exceptions, as in the original: the crates for selling from the submarine never get a number of their own;
a try to buy upgrades and catching up with a round give one without a change. The character part is
compared per client. Wallets are compared every tick against what was told last; the difference is
`balance_change`. The stores (`Stores`) go out when `LocationStores` changes otherwise than through
balances.

A client's update carries the parts that are newer than what it has acknowledged. There is nothing to
resend by hand: it is repeated until acknowledged.

**Client.** `ClientCampaign` (in `ClientSession`) holds the campaign, round and save numbers, its
`UpdateIds`, news waiting for a save, and between rounds the `GameSession`. After every frame of the
campaign screens it compares trade, map selection, repairs and refit with what it last heard or sent; a
difference is one `CampaignRequest` with the whole state (as `client_requests.rs` does for items). For a
second after that the server's older word for the same part waits.

### 3. The server

`abyssal-net/src/server_campaign/` (new): `ServerCampaign` with

- `flow.rs` — begin, load, start a round, transitions, end, game over;
- `requests.rs` — `CampaignRequest` step by step in the order of the spec §4, permissions (`may`);
- `players.rs` — records of the players' characters; `money.rs`; `crew.rs`; `clinic.rs`; `votes.rs`;
  `ready_check.rs`.

While no round runs `ServerCampaign` owns the `GameSession`; while one runs it is in
`BuiltRound::session`, and the host lends the whole `RoundView`, not only the simulation. So
`ServerSession::update` takes `Option<&mut MultiplayerRound>` in place of `Option<&mut Simulation>`.

`RoundFlow` is **not** used: its states are those of one player's screens. The host's loop
(`host.rs`) stays the flow of a server: building on a thread, handing over by move. It uses the same
pieces: `RoundBuilderImpl`'s functions and `flow::SaveWriter`.

New `HostEvent`s: `BuildCampaignRound(Box<GameSession>, Box<StartGame>)`, `LoadCampaign { load, save }`,
`Save(SaveRequest)`. The save number grows when the writer reports success; the bytes sent to the clients
are the ones that were written, kept in memory (`Arc<[u8]>`), so nobody reads a half-written file.

### 4. The client's game

`Link` keeps the client's `ClientCampaign` across rounds. During a round the session sits in the round, so
the map, the stores, the services, the tab menu and the summary are the single-player screens, reading the
same `RoundView`. What is added to them:

| Where | What |
|---|---|
| `view/campaign.rs` | the button sends *start round* instead of `ViewAction::EndRound`; no pause; the forced map; who may choose |
| `view/store.rs`, `view/services/*` | three columns bank / own / total; greyed without permission; bench buttons |
| `view/tab_campaign.rs` | wallets, salaries, transfers |
| `play/summary.rs` | the summary stays until the next round is there, whoever started it |
| `play/online/lobby.rs` | setting up a campaign: new, saved, backups; continue; leave; discard the character |
| new | vote prompt, ready check, question after death (respawn, take over a bot) |

A client that does not have the server's save yet shows the lobby or the loading screen, never an old map.

### 5. Files

- The server's saves: the original's multiplayer folder for saves (`Multiplayer` below the configured or
  default save folder), its names, backups and `_CharacterData.xml`, so that both games can go on with
  each other's campaigns (AGENTS §5.1). Back up before overwriting, write through `SaveWriter`.
- A client's copy: Abyssal's own data folder, `downloads/campaigns/`, one file per server and campaign,
  deleted when the session ends. Never listed as a save. Unpacked to 200 MiB at most; anything in it
  except `gamesession.xml` and `.sub` files refuses the whole file.
- Paths from clients are compared with the list of saves the server has sent; a path that is not in it is
  refused. That is stricter than the original (any `.save` directly in a save folder) and equal for its
  clients.

### 6. Building a campaign round on both sides

`round/mod.rs::start_campaign_round` does everything in one go for one player. It is split where
`build_multiplayer_round` already is:

1. **shared**: upgrades and swaps in the document, the submarine, submarines of missions, the level with
   both outposts, the simulation, outposts powered and secured. Both sides, same order, same ids;
2. `shared(&sim)` — the server's watch learns what clients have;
3. **server**: cargo, repairs, crew, creatures, missions, events, outpost people, beacon, corpses,
   supplies.

The parts become `campaign_round::{shared, serve}`; `start_campaign_round` calls both. Differences are
parameters: the synced stream starts from the seed in `Startgame`, not from the session; the mode name
is `multiplayercampaign`; the crew comes from the caller.

The crew: bots through the existing `spawn_crew` (records of the crew list), players through
`ServerRound::spawn_players` with a record each. `server_crew::spawn_crew` gets
`&[Option<PlayerRecord>]`; restoring health, inventory, orders and talents is what `round/crew.rs` and
`campaign/orders.rs` do for a crew member already.

### 7. Ending a round

`round_end::end_round` and `RoundBuilderImpl::capture_save` stay. `capture_round` asks a new
`CrewKeeper` for whom a character is saved: into the crew list (`Alone`, bots) or a player's record. Then
all players' items are out of the world before the submarine is written, as the original does.
`round_state::update` leaves the timer for a dead crew to `ServerRound::crew_down` unless `Alone`, and
`exit_input` takes `players`.

### 8. Trust

Everything a client sends is a wish: checked for permission (`may`), place (`at_desk`), money and stock
by the same functions that check a single player's clicks. Counts are bounded while reading. Messages
that no honest client sends disconnect it; the rest is ignored and answered with the true state.

Where the original's server leaves out a check that its own client makes (hiring without the permission,
starting a round), Abyssal's server makes it. An honest client cannot tell the difference.

## Functions to add or change

`abyssal-formats`
- `save/session/campaign.rs`: `Campaign::parse`/`write` for `MultiPlayerCampaign` (`bots` with
  `hasbots`, `traitormanager` kept as raw XML, `savedexperiencepoints`); `save/session/mod.rs`:
  `Session::campaign_id`.
- `save/session/players.rs` (new): `CharacterData`, `PlayerRecord` — read, write, unknown parts kept.
- `save/mod.rs`: `backup_files`, `delete_save` with the companion file.

`abyssal-world`
- `session/mod.rs`: `GameSession::load` without the refusal of multiplayer saves (a parameter `Kind`);
  `new_campaign` (price always taken, no crew, no tutorial); `from_bytes` for a client's download;
  `update_from` (a newer save for a known campaign: map memory tells what has changed).
- `campaign/round_state.rs`: the fields of §1; `exit_input`, `update`.
- `campaign/round_end.rs`: `capture_round`, `build_summary` (whom the crew list shows).
- `campaign/leave.rs`: `depart` without a question; `campaign/transition.rs`: `select_random`.
- `missions/result.rs`: the reward divided by salaries. `campaign/event_requests.rs`,
  `campaign/talents.rs`: money for a player.
- `services/mod.rs`: `Actor`, `on_behalf_of`, `balance`, `pay`; `services/hiring.rs`: `prepare` (never on
  a client), `validate`, `fire`, `rename`, bench; `services/clinic.rs`: `add` looked up again by the
  server; `services/refit/mod.rs`: `materials`, `buy`; `services/shipyard.rs`: `buy`, `switch`.
- `store/trade.rs`: `purchase` for given lines (not the crate) and `buy_back`; `set_crates`,
  `set_purchased`, `set_sold` for the client.
- `round/mod.rs` → `round/campaign_round.rs`: §6. `round/multiplayer.rs`: `MultiplayerSetup` with a
  campaign as its source.
- `missions/{mod,place,salvage,nest,encounter}.rs`: "the controlled character" → `players` (done by the
  work on missions where a lobby round needs it).

`abyssal-sim`
- `sim/trade.rs`: sellable items of any player's character, not only the controlled one.
- `sim/info/crew.rs`: which characters are bots of the crew list.
- `sim/net/`: `NetAction` for grabbing a body with money.

`abyssal-net`
- `round_build.rs`: `RoundSource::Campaign`. `server_session.rs`, `client_session.rs`: the messages,
  the campaign block, the save as a file, `QueryStartgame` answered by numbers. `server_round.rs`:
  players with records. `Cargo.toml`: `abyssal-config` for the campaign settings.

## Order of work

Each step builds, is tested without a window, and leaves the lobby rounds as they are.

| Step | Content | Rough size (lines with tests) |
|---|---|---|
| 1 | Save format: both element names, characters' file, load and save of a multiplayer session; a save of the original round-trips | 900 |
| 2 | Numbers, block and save transfer: `ServerCampaign` without rounds, `ClientCampaign`, setup, load, backups; a client gets the save and is in step | 1400 |
| 3 | Round building on both sides from a campaign; check values equal; a round starts, bots of the crew | 1000 |
| 4 | Players' characters: records, spawning, saving, discarding, reconnecting | 1000 |
| 5 | Transitions, round end, game over, leaving, continuing; the lobby's campaign panel; button and summary in the game | 1500 |
| 6 | Wallets, actor, `CampaignRequest`: map, stores, upgrades, repairs; refusals; three columns in the windows | 1800 |
| 7 | Hiring, bench, renaming; clinic; submarine votes; ready check; transfers, salaries | 2000 |
| 8 | Death: the question, penalty, permanent death, taking over a bot, ironman | 800 |
| 9 | Parity: recordings with an original server and client both ways, `net-decode` for all messages | 400 |

After step 5 a group can play a whole campaign with one shared, read-only shop; step 6 makes it
useful. Step 9 should begin early: a recording of an original campaign settles the UNVERIFIED points of
the spec and is needed by step 3 for the entity ids.

### As built: steps 1 and 2 (2026-12-25)

- *Save.* `Campaign::kind` decides element name, child order and `crew`/`bots`; the readers and writers of the
  parts are shared. `GameSession::{new_multiplayer, load_multiplayer, from_server, pack, write_packed}`
  are in `session/multiplayer.rs`; the players' characters (`CharacterData`) travel in
  `GameSession::players`, only on a server.
- *Server.* `ServerCampaign` (`server_campaign/mod.rs`) holds the session between rounds, the numbers and the
  packed save. What clients ask for and are sent is a child module of the session
  (`server_session/campaign.rs`), because it needs the session's private parts; the client has the
  same split (`client_session/campaign.rs`).
- *Events.* `HostEvent::PrepareCampaign(Preparation)` covers new and loaded campaigns; the host runs it on
  a thread and hands the result to `ServerSession::campaign_ready`. While it runs no round starts.
  `ServerSession::update` still takes the simulation; that changes with step 3.
- *Loading writes nothing.* The clients get bytes packed in memory with the new number (net-campaign.md
  §13.2). A save from the install's own folder goes on under a free name in the player's.
- *Watch.* The parts are built anew ten times a second and compared; between rounds that is a few short
  lists, so there is no shortcut by `Trade::revision`.
- *Client.* The session tells its owner that a save has come (`SessionEvent::CampaignSave`) and gets the
  loaded `GameSession` back, as with rounds. Parts that arrive before that are not acknowledged, so
  the server repeats them.
- *Not yet.* The character part always says "none" (step 4). Exchanged items are left out of the upgrade
  part (they name items of a round, step 6). Asking to start a round of the campaign is answered with
  "not supported" (step 3). The rule of §4.1 about permissions is there for the lobby only.
- *Lobby.* `net_lobby/campaign.rs` (net-lobby-screen.md §5.1). The list of saves with its boxes is shared with
  the main menu (`save_table.rs`), and so are the settings (`SettingsList`).

### As built: steps 3 to 5 (2026-12-25)

- *Building.* `round/campaign_plan.rs` decides what the round is (level, missions) before anything is
  loaded; `round/campaign_round.rs` builds it, and `round/campaign_life.rs` fills it with life. One list of phases serves three callers: `lay_out` (everything
  both sides load), then what one player gets at once, what a server makes afterwards, or nothing. The
  synced stream, the mode's name, the shuttle and where exchanged items keep their contents are the only
  differences in `lay_out`.
- *The session travels.* A server lends it (`ServerCampaign::lend`) to the round's job and takes it back after
  a transition. A round that is given up is thrown away with it, and the last save is read again at once:
  what clients see is always a state that was saved. A client builds from a clone; news during a round goes
  to the round's copy, and afterwards the lobby's copy hears everything again (the numbers step back).
- *Who drives.* `ServerSession::update` and `after_tick` take the whole `BuiltRound`: transitions need it.
  A client's `after_tick` is on the session now, because it also carries the campaign's news and sends what
  the player has chosen on the map.
- *Players.* `campaign/players.rs`: a `Seat` per character of a player; `arrive` gives a character what its
  record says or makes a record; `write_all`, called by `capture_round`, writes them back by fate (alive,
  dead, abandoned). The `CrewKeeper` of §7 was not needed: the crew list and the seats are two lists.
- *Saving.* `GameSession::save_later` copies what a save needs; `HostEvent::SaveCampaign` packs and writes it on a
  thread; the packed bytes are what clients get. The next round waits for it.
- *Role.* `CampaignRound::role` came with step 3 (`Alone`, `Server`, `Client`). `wallets`, `actor` and `asks` come
  with step 6; `players` is `Simulation::players`, and `Simulation::session_crew` is everybody whose
  talents count.
- *Map requests.* Choosing the way and the missions (§4, part 5 of the spec) was needed to travel and is done
  (`server_session/campaign_requests.rs`); the other parts of `CampaignRequest` are ignored until step 6.
- *Without a window.* `abyssal server` with `GameModeIdentifier="multiplayercampaign"` in its `serversettings.xml`,
  and `cargo xtask net-play --server … --campaign Trip --travel 12`: begins a campaign, leaves the outpost after
  12 s and goes on in the next level. A client that is not the owner cannot choose the mode.
- *Left out.* Dead players and bots do not come back during a round of the campaign (step 8); only those who have
  not played in it yet do. Experience kept for a new character (step 8). Preloading for clients.

### As built: step 6 (2026-12-25)

- *Purses instead of `wallets`.* A character's money and salary are a component of the simulation
  (`sim/purse.rs`), not a list in `CampaignRound`: corpses had one already, it goes with the body, and the
  message that a character appears reads it like everything else. Records are written from it four times
  a second and when the round is saved.
- *Who pays.* `campaign/money.rs`: `Actor`, `on_behalf_of`, `balance`, `spend`, `earn`, `give`, `share_reward`,
  `transfer`. `services::{balance, pay}` go through it, so stores, upgrades, repairs and submarines did not
  change their signatures. On a client the actor is always its player, set after every tick together with
  `Rights`, what the windows may offer.
- *Trade.* What the store's window did with the session and the simulation is in `store/desk.rs` now: buying,
  selling, what can be sold. One player alone, the server for a client, and a client's copy use the same
  functions; they differ in who creates and removes the items.
- *Asking.* `CampaignRound::asks` holds submarines (votes), transfers and salaries.
- *A client's changes* are found by comparison after every tick (`client_session/campaign_trade.rs`), as planned; for
  a second after one the server's word for these parts waits (spec §4.3).
- *Server.* `server_session/campaign_requests.rs` goes through a command, `campaign_money.rs` tells wallets and stores,
  `campaign_votes.rs` holds the votes. A part that is not as the client believed is told again:
  `StoreChangesRejected` for goods, a new number for repairs and upgrades.
- *Exchanges* name items of the round. Both sides read the marks of the submarine when they build it
  (`swaps::prepare` in `build_round`).
- *Windows.* `service_window::Funds` gives every window with a balance its three columns. The tab menu has wallets
  (`tab_menu/wallets.rs`); the votes are a frame of their own (`hud/vote.rs`).
- *Left out.* The debug teleport of §4 step 4. Lost shuttles are never left behind in Abyssal, so nobody can pay
  for getting one back. Vending machines still sell nothing, alone or not.

### As built: step 7 (2026-12-25)

- *Numbers.* On the wire a person is the id of their character info. Everything in `services::hiring` works by it now
  instead of by the place in the crew list. Somebody of the list who is not in the round keeps theirs in the
  record (`saved::CharacterInfo::info_id`, never written). The campaign and the round count on from each other
  (`campaign_round::share_numbers`), or a new player would have the number of a candidate.
- *One set of functions, three roles.* `CampaignRole` decides inside `hiring` and `clinic`: alone and on a server they act, on a
  client they leave a wish in `CampaignRound::asks` (`CrewAsk`, `ClinicAsk`). A client's list of pending hires changes at once, as in the
  original; everything else waits for the server's word. That word is taken over by `hiring::told` and
  `clinic::told`; the windows did not learn of the network.
- *A client's crew list* is what the server told, not the records of its save: they stay as they came.
- *Server.* `campaign_people.rs` (crew), `clinic.rs`, `ready_check.rs`, `campaign_news.rs` in `server_session/`. They look once a second at who can
  be hired, so nothing has to say that an event has changed the place: other candidates are told to everybody.
- *News of the map* (`campaign/map_news.rs`): what answers a scripted event notes on a server what it has changed;
  `MapNews` is also the content of the four messages. A client applies the same type.
- *Ready check.* In every mode; the button only in a campaign. It is a frame of its own (`hud/ready.rs`) like the votes.
- *Reputation* needed nothing on the wire: its part of the block came with step 2. New is that a client tells its player of a
  change.
- *Left out.* The console command `readycheck`. Moving the boxes of the ready check with the mouse. A client's own queue for
  requests to the clinic.

### As built: step 8 (2026-12-25)

- *The dead are written at once.* A body can be gone before anybody asks for it, so `campaign/death.rs` (`watch`, after every tick)
  writes the person into the record at the moment of death and keeps what else is needed with the `Seat` (`Fallen`: the resistances, the
  salary, why). Losses are taken from the record when the player comes back (`pay`) or when the round is saved, never from the body. The wallet is the exception: like the original's it is not carried over, so the record keeps the one of the last save.
- *Who may come back* is one question with six answers (`death::entrance`); the session adds the settings and the player's own answer
  (`server_session/campaign_death.rs`). The respawn schedule itself did not change: it runs in every mode but *between rounds* and counts
  whom it is given.
- *Two groups.* `ServerRound::dispatch` puts those who are new in the round aboard and the others into the shuttle. `Side::later` says where the
  latter appear without one.
- *Going on as a bot* (`campaign/takeover.rs`) makes a record from the member of the crew list. The member stays in the list until the save, as the
  original's clients expect; both are the same person by the info id. For that the ids of players' characters are kept in their records too
  (`CharacterInfo::info_id`, never written), so somebody has one number as long as the session lives.
- *Ironman* writes one record into the file beside the save at the moment of death, after a save that is being written.
- *Whoever comes back to the server* gets their living character again (`ServerRound::put_in_control`, also used for bots). Only in campaigns:
  outside there is no record that says whose it is.
- *On the client* the dead control nobody any more: `ClientRound::own` is empty, the camera is free. `client_session/afterlife.rs` has the
  answers; `view/death.rs` decides when the question appears.
- *Windows.* The question is a frame of its own (`hud/death/`). It borrows two others: the lobby's panel of a character
  (`net_lobby/new_character.rs`) and the rows' data of the hiring window. `Ui::set_fade` is new: parts appear one after another.
- *The ending* is the screen of the single player's game with a server behind it instead of the round flow (`play/ending.rs`, `Behind`).
- *Bodies leave a bag.* Who comes back during a round leaves the things of the old body in the round, in every mode but PvP. Before
  this step they disappeared.
- *Left out.* The tab menu's button for a new character. The console command that revives and restores a record.

## Risks

- **Entity ids.** An exchanged item keeps its id, but what a new loader comes with is spawned by the
  server in multiplayer: `refit::document::swap_items` leaves it out there (net-campaign.md §13.3); the
  recording described there confirms it.
- **Level from the map.** Both sides take the level data from the save; a rounding difference between what
  Abyssal writes and what the original computes would show only in the check values. Step 3 tests it with
  an original save.
- **Order of missions.** They are chosen by number; a client must keep the server's order even for
  missions it does not know.

## Consequences

- The campaign code learns who acts and stops asking for the one controlled character. Single player is
  the case without an actor.
- Two owners of the session (round and between rounds) exist already in ADR 0021; the server and the
  client follow the same rule, so the `World` still has one owner.
- Original clients can join Abyssal's campaigns and the reverse, and saves go both ways; nothing on the
  wire is Abyssal's own.
