# Phase 6: multiplayer

What was in `HANDOFF.md` when the phase was finished (2026-12-26). The networking foundation and the first
recordings are in [`phase-6-foundation.md`](phase-6-foundation.md). Open points stay in the live file.

## What works, and how it was seen (2026-12-25)

- **Abyssal client on an original server** (sandbox): 21 of 21 live rounds confirmed by all level checks, no shifted ids, at
  most one unreadable event in a few rounds, own character corrected by ≤ 0.08 m.
- **A campaign on an original server** (2026-12-25): our headless player began it, played in the outpost, left and went on; both
  rounds confirmed, no unreadable event (`net-play --campaign N --travel S`).
- **Abyssal server**: lobby, settings, votes, permissions, chat, bans (`net-lobby.md`), rounds with late joiners
  (`net-round-start.md`, `net-replication.md`), respawn with and without the shuttle (`net-respawn.md`), orders and bot speech
  (`net-orders.md`), talents, submarines and mods sent to clients that lack them (`net-files.md`, `net-mods.md`), decals and paint.
- **The game**: server list with favourites and recent ones, direct join, password, lobby, loading, round, pause menu, back to
  the lobby; hosting starts the server on a thread of the game. A client without the server's mods is asked, gets them, and plays
  with the server's packages (test `mods_round_install`, and `online/mods/tests.rs` over UDP). Code of downloaded mods is never
  written to the disk; **phase 7 must refuse to run any from `PackageOrigin::Downloaded`**.

**Done and tested** (nothing of phase 6 was committed then): missions and round events (`net-missions.md`), ballast
flora, level objects, circuit boxes, property changes and the other entity events (`net-entity-events.md`,
`net-client-simulation.md`), voice chat (`net-voice.md`; not with a microphone, by ear or with the original), the
whole campaign (ADR 0034, `net-campaign.md`: setting up and going on with one in the lobby, saves both ways, rounds and
transitions, wallets, stores, upgrades, submarines, votes, hiring, the bench, the clinic, ready checks, death, permadeath and
ironman, going on as a bot, giving up a character, the end; tests `campaign_{round,trade,people,death}_install`; our headless
player did nearly all of it on an original server, every message the same bit for bit), karma and the chat's spam filter
(`net-karma.md`, `karma_round_install`), server
administration (`net-admin.md`: rights, bans, settings window, log, console; the settings that do nothing yet are in
`WITHOUT_EFFECT` of `server_settings.rs`), traitors (`net-traitors.md`, `traitor_round_install`) and PvP
(`net-pvp.md`, `duel_round_install`: teams, the four kinds of fights, score, perks, respawn by team; all four were played by our
headless player on an original server with the same levels).

**Our own game as a client of an Abyssal server** (2026-12-25, on a private display with software drawing, without sound): asks for
the missing mod, downloads and enables it; lobby, box of new rights, server settings with a change, the log in the lobby and in a
round; a sandbox and a mission round with a second player and bots: chat, console, pause menu, mission tab, accusing somebody, being
a traitor (talk, objective, event in the tab), the vote for ending the round, the summary with the accusation; a campaign (above). Not looked at yet: PvP, the circuit box window with two players, the voice icons.

**An original client on an Abyssal server** (2026-12-25, `net-lobby.md` "Verified with the original"): it joins, walks, chats, plays
sandbox and mission rounds one after another beside bots and a second player, uses the navigation terminal, sonar, autopilot and
periscope, shows who speaks, sees the mission and the right summary, without a network error in its console. It also downloads a
mod it lacks, enables it and joins the running round, and plays a campaign: joins late, gets its character, travels on, sees the
summary and the wallets. With the rank of an administrator (`giverank` typed at our server) it reads the server's log, runs server
commands in its console, ends rounds and changes settings; our server notes each change. Not tried with it yet: dying and coming
back, buying, being a traitor or accusing one, bans; nobody has listened to the voice.
