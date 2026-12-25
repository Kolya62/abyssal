# Network lobby, server list and join dialogs (behaviour spec)

Target: game version 1.15.40.0. Describes three client screens of multiplayer: the network
lobby (part A), the server list with direct join (part B) and the small boxes shown while
joining (part C). Written in our own words from the reference source and the install's data.
"Derived" = follows from reading; nothing here has been compared with the running game
(§15 lists the checks).

The screens are plain user interface: they show a data model and report what the player
does. They know nothing of the network. What a control sends is described in the `net-*`
specs; here only *when* it reports a change.

The server settings window, the server log's tab, ranks and permission lists: `net-admin.md`.
Not covered: the submarine visibility window, the multiplayer campaign's
character panel, voice chat (only the icons), the report and hide prompts
of the server list, the friends button.

Related: `gui-layout.md` (GL), `ui-style.md` (US), `audio.md` (AU), `chat.md`,
`campaign-setup.md` (CS: submarine preview, appearance menu, portrait), `host-server-menu.md`
(HS: play styles, language list), `net-connection.md`, `net-session-segments.md`,
`campaign-ui/06-disembark-perks.md`.

Path abbreviations: `S/` = `Barotrauma/BarotraumaShared/SharedSource/`,
`C/` = `Barotrauma/BarotraumaClient/ClientSource/`,
`V/` = `Barotrauma/BarotraumaServer/ServerSource/`.

## Sources

- `C/Screens/NetLobbyScreen.cs`, `S/Screens/NetLobbyScreen.cs`, `V/Screens/NetLobbyScreen.cs`
- `C/Screens/ServerListScreen/ServerListScreen.cs`, `C/Screens/ServerListScreen/PanelAnimator.cs`
- `C/Networking/ServerList/ServerInfo.cs` (info panel, tags)
- `S/Networking/ServerSettings.cs`, `C/Networking/ServerSettings.cs` (which values, when a
  control is overwritten)
- `C/Networking/Voting.cs` (vote counts), `C/Networking/GameClient.cs` (connecting box,
  disconnect box, kick and ban prompt, chat input, ready box)
- `C/Networking/Primitives/Peers/ClientPeer.cs`,
  `V/Networking/Primitives/Peers/Server/ServerPeer.cs` (password prompt)
- `S/Networking/Primitives/Endpoint/*.cs` (address syntax), `S/Networking/NetConfig.cs`,
  `S/Networking/NetworkMember.cs` (version compatibility), `S/Networking/Client.cs` (names)
- `C/GUI/GUISelectionCarousel.cs`, `C/GUI/GUIMessageBox.cs`
- `C/Characters/CharacterInfo.cs` (appearance menu with icon),
  `C/Characters/Jobs/JobPrefab.cs` (job window, outfit pictures)
- `S/GameSession/GameModes/GameModePreset.cs`, `S/Events/EventManagerSettings.cs`,
  `S/Traitors/TraitorEventPrefab.cs`, `S/Utils/ToolBox.cs` (time and percent texts)
- Install: `Content/UI/style.xml`, `Content/Texts/*`

Terms: **g** = GUI scale; "(w, h)" = size relative to the parent; "stretch" = the group
scales its children to fill it (GL §3); P = 0.005 (panel spacing); B = 20 g (panel border).

---

# Part A — the lobby

## 1. Frame

The background is the portrait of a location type chosen by the level seed, covering the
screen; it changes with the seed. (The caller supplies the picture.)

Content (0.95, 0.95) centred, a stretched column with spacing P:

1. a stretched row (1, 1), spacing P: the **main panel** (0.7, 1) and the **side panel**
   (0.3, 1), both default frames;
2. the **bottom bar** (1, 0.05), at least as high as a button and as the ready box ÷ 0.75.

Main panel: a stretched column of the panel's width and its height − B, at the top, spacing
4 P, children centred:

1. server banner (1, 0.15);
2. top row: panel width − 2 B, half the panel's height; stretched, spacing P: game modes,
   submarine list, submarine info, each (1, 1);
3. bottom row, same size: mission types, game mode settings, general settings, each (1, 1).

Side panel: a stretched column of its size − 2 B, centred, spacing 4 P: my character
(1, 0.55), social area (1, 0.45).

A **sub header** is a text (1, 0.055), at least 28 g high, font `SubHeadingFont`, bottom left,
colour `TextColorBright`.

## 2. Server banner

- Picture: the first `None` sprite of style `PlayStyleBanner.<style>`, covering the area
  (larger side fitted, the rest clipped).
- Inside (0.98, 0.9), centred:
  - top left, side by side with 5 g between: two tags of style `GUISlopedHeader`, `SmallFont`,
    white: the play style (`ServerTag.<style>`, tinted with the sprite's `BannerColor`, tool
    tip `ServerTagDescription.<style>`) and `PublicLobbyTag` / `PrivateLobbyTag`. Each is as
    large as its text plus (25, 10) g;
  - middle left: the server name, `LargeFont`, `TextColorBright`, over a black copy shifted by
    3 g. Abyssal gives it 72 % of the width and smaller letters when it is longer (the original
    lets it run on under the icons);
  - bottom left (0.2, 0.15), `GUIButtonSmall`: `workshopitemdescription`; opens a box with the
    server's name as header and the welcome message in a scrolling list (650 × 650 g). Does
    nothing when the message is empty;
  - top right (0.5, 0.5), from the right edge leftwards, 5 g apart: the server settings button
    (0.4, 1), text `ServerSettingsButton`, and a square favourite tick box of style
    `GUIServerListFavoriteTickBox` (tool tip `addtofavorites` / `removefromfavorites`);
  - bottom right (0.5, 0.4), aligned right, 5 g apart: square icons `PlayStyleIcon.<tag>` for
    the tags `Karma.*`, `Traitors.*`, `VoIP.*`, `FriendlyFire.*`, `Modded.*` with `*` =
    `True`/`False` (traitors: probability > 0), tool tips `servertagdescription.<tag>`. Tags
    without a style are left out.

## 3. Game modes

Header `GameMode`; at its right the word `Votes` while modes are voted for. A list with the
multiplayer modes in the order sandbox, mission, pvp, multiplayercampaign (the index is what
the network uses). A row (1, 0.25), at least as high as its texts:

- left: icon of style `GameModeIcon.<identifier>` (0.2, 0.8), offset 0.02;
- right (0.76, 0.9): name (`GameMode.<id>`, `SubHeadingFont`) and description
  (`GameModeDescription.<id>`, `SmallFont`, wrapped, 30 g free at the right for the votes).
  Both are half as bright unless the row is hovered or selected.

The list works while no round is running and the player may select the mode or modes are voted
for. A click:

- voting off, no permission: nothing;
- voting off, permission: asks the server for the mode; the highlight stays on the mode the
  server has set until the server answers. When leaving the campaign, first asks
  `endcampaignverification` (yes / no);
- voting on: reports the vote and highlights the row. (All four modes may be voted for.)

## 4. Submarines

Header `Submarine`; `Votes` at its right while submarines are voted for. Below it a filter row
(1, 0.05): a text box with a clearing cross and the word `serverlog.filter`, shown while the
box has no focus (Abyssal: and no text, over which the original draws it). A row is hidden when its display name does not contain the filter
(case ignored). Then the list (1, 0.93).

Order: by internal name (ordinal); in the campaign by price, submarines unsuitable for the
campaign last (price + 100000), then name.

A row (1, 0.1), at least 2.3 lines of `SmallFont`, style `ListBoxElement`:

- the display name at the left, in the accent colour of its package, clipped to 75 % of the
  row. In PvP only 70 % of that is the name; the rest holds two faction icons
  (`CoalitionIcon`, `SeparatistIcon`): coloured when the submarine is that team's choice or
  has votes of that team, grey otherwise; the votes stand on the icon;
- 10 g from the right edge, `SmallFont`, 80 % bright: the class (`Shuttle` for shuttles, else
  `submarineclass.<class>`), red in the campaign when unsuitable. In the campaign the lower
  half; the price (`currencyformat`) is the upper half, red when above the starting money;
- votes: a 30 g wide column at the right edge, empty for 0. Abyssal moves class and price to
  its left while submarines are voted for (the original draws the number over them);
- tool tip: description, package, then in red `ContentPackageMismatch` (required packages not
  enabled), `SubNotFound` (not in the local folders) or `SubDoesntMatch` (another version is).
  Any of the three also darkens the name to 80 %.

The list works while no campaign is running and the player may select the submarine or
submarines are voted for. A click:

- PvP without a team: nothing is chosen; both team buttons flash red (§8.5);
- voting on: shows the preview, reports the vote;
- voting off, required packages missing: asks `ContentPackageMismatchWarning`
  (`[requiredcontentpackages]`; without a list `…WarningGeneric`), header
  `ContentPackageMismatch`; yes asks the server, no changes nothing;
- voting off, permission: asks the server and highlights the row at once. In PvP for the
  player's team;
- in the campaign, too dear or unsuitable: a box `warning` with `campaignsubtooexpensive` /
  `campaignsubincompatible`, in addition;
- otherwise nothing.

**Submarine info**: the preview of the selected submarine as in CS §4.6 (picture, name, class,
specifications). It follows the server's selection; while voting also the clicked row. A
submarine without a local file shows its name and class and `SubNotFound` only (Abyssal; the
original shows the header data it received).

## 5. Mission types

Shown in the modes mission and pvp. In the campaign the place holds §5.1. In the sandbox it is
empty.

Header `MissionType`; list: a row with two buttons `selectall` / `deselectall`, then one tick box
per type usable in the mode, sorted by text `MissionType.<type>`, tool tip
`MissionTypeDescription.<type>`; types that come only from other packages have those packages'
accent colour.

At least one type is always selected:

- select all: adds every visible type;
- deselect all: adds the first visible type, then removes the others, in order;
- unticking the last ticked visible type: adds the first visible type; if that is the one just
  unticked nothing more happens, else the unticked one is removed.

### 5.1 The campaign

Who may *manage round* (`net-campaign.md` §4.1) sees one of the first two, everybody else and whoever
has not got the list of saves yet the third:

**No campaign yet**: two tab buttons (style `GUITabButton`, height 0.07, half the width each):
`NewCampaign` (first) and `LoadCampaign`; below them a frame `GUIFrameListBox` with the page (0.95, 0.95).

*New*: a stretched column, spacing 0.025:

- `SaveName` and `MapSeed`: label and at its right half a text box; a line is at least 24 g high. The
  name is empty and loses the characters file names must not have; the seed is random (8 characters);
- the settings of `campaign-setup.md` §5 as a list with the presets above it, without the tutorial and
  beginning with the preset *custom* and default values. Abyssal: rows at least 26 g and as high
  as their text and controls, so that the small panel scrolls instead of squeezing its letters;
- `campaignstartingmoney` with `[money]` = the money of the settings less the price of the chosen submarine, at
  least 0, thousands separated by commas; `SmallFont`, green, right. The same money without the price decides which prices in
  the list of submarines are red (§4).

The start button of the bottom bar begins it. An empty name flashes red instead. No submarine chosen: nothing.
A chosen shuttle asks `ShuttleSelected` / `ShuttleWarning`; missing packages of the submarine ask
`ContentPackageMismatch` / `ContentPackageMismatchWarning` with their names (`Yes` / `No` both).
Not reproduced: the messages about submarines without class or hash, which Abyssal's list does not offer.

*Load*: the list of `save-list.md` §3.3–§3.5 (filter, sorting, rows) with the server's saves, nothing chosen.
Abyssal: the panel is a third as wide as the main menu's, so the sort order stands below the filter and the date below the
name, beside the submarine (each half of the width); names that are too long end in "…".
Below it at the right `LoadButton` (0.45, 0.12), at the left, once a save is chosen, `rollbackbutton` (tool
tip `backuptooltip`). The original lets the owner of the server delete saves there as well;
Abyssal leaves that to the main menu's list until the server offers it.

- `LoadButton`: if the save's respawn mode is not `None` and not the server's, asks `Warning` /
  `RespawnModeMismatch` with `[currentrespawnmode]`, `[savedrespawnmode]` (`respawnmode.<mode>`), buttons
  `RespawnModeMismatch.GoBack`, `RespawnModeMismatch.LoadAnyway`. Then the check of `save-list.md` §3.11.
- `rollbackbutton`: asks the server for the backups and shows them as in `save-list.md` §3.10; then the
  same check. The paths are the server's: nothing is read from this machine.

After beginning or loading a box waits: `CampaignStartingPleaseWait` with one to three dots,
`CampaignStarting`, button `Cancel`, which only closes it; 20 s at most, or until there is a campaign or the
server refuses.

**A campaign is set up**: (0.9, 0.5), centred: `gamemode.multiplayercampaign` (`SubHeadingFont`,
centred, 0.3) and the button `quitbutton` (0.3): ends a running round, else leaves the campaign. The start button goes on with the campaign.

**Otherwise**: `campaignstarting` (`SubHeadingFont`, centred, wrapped).

## 6. Game mode settings

Header `GameModeSettings`; a list of rows. A **labelled slider** is a header line and below it
a slider (0.5) and its value (0.5, `SmallFont`). A **carousel** is a label (0.7) and a control
(0.5) of `<` (0.15), value (0.7, style `GUITextBox`, centred), `>` (0.15); it wraps around at
both ends. Sliders report when released, carousels on each click, the seed when its box loses
focus.

| Row | Control | Values | Shown value |
|---|---|---|---|
| `ServerSettingsWinScorePvP` (pvp) | slider | 10–1000, step 10 | `ServerSettingsWinScoreValuePvP` `[value]` |
| – (pvp) | slider | 0–1, step 0.1 | `gamemodesettings.stunresistance` `[percentage]` |
| `ServerSettingsTrackOpponentInPvP` (pvp) | tick | | |
| `gamemodesettings.spawnmonsters` (pvp) | tick | | |
| `gamemodesettings.spawnwrecks` (pvp) | tick | | |
| `gamemodesettings.outpost` | dropdown | `Random` + outposts; hidden without choices and outside mission/pvp | |
| `biome` (not in the campaign) | dropdown | `Random` + biomes except the last, by difficulty | |
| `LevelSeed` | text box | | |
| `LevelDifficulty` | slider | 0–100, step 1 % | name of the difficulty + ` (percent)` |
| header `BotSettings` | | | |
| `BotCount` | carousel | 0–16 | |
| `BotSpawnMode` | carousel | `Normal`, `Fill` (these words, not translated); tool tips `botspawnmode.<mode>.tooltip` | |
| header `TraitorSettings` | | | |
| `traitor.probability` | slider | 0–1, step 0.01 | percent |
| `traitor.dangerlevelsetting` | `<` 3 marks `>` | 1–3 | |
| `ServerSettingsTraitorsMinPlayerCount` | carousel | 1–16 | |

- Difficulty name: of the N difficulty prefabs sorted by difficulty, number
  ⌊N × slider position⌋ (at most the last). Its colour runs green → orange → red.
- Traitor percent colour: green at 0, else yellow → orange → red.
- Danger marks: style `DifficultyIndicator`; the first *level* ones in the mission difficulty
  colours 1–3 (green → orange → red over 1–4), the others grey × 0.5. Tool tip: name (white)
  and description `traitor.dangerlevel.<i>[.description]`. The buttons report −1 / +1; the
  server clamps.
- Percent texts: `percentageformat` with `[value]`, rounded to the nearest whole number (ties
  to even).
- Abyssal: labels wrap and make their row higher; values that would need letters below 75 %
  stand on two lines. The lists of the dropdowns are twice as wide as the box and hang from
  its left edge; the shuttles' list is 1.5 times as wide and hangs from the right edge.

## 7. General settings

A tab row (1, 0.066): `respawnsettings` (selected) and `disembarkpointsettings` (§7.2).

| Row | Control | Values | Shown value |
|---|---|---|---|
| `RespawnMode` | carousel (label 0.4, control 0.6) | `respawnmode.MidRound`, `.BetweenRounds`, `.Permadeath` (campaign only) | tool tips `respawnmode.<mode>.tooltip` |
| `RespawnShuttle` | tick + dropdown of shuttles | | |
| `ServerSettingsRespawnInterval` | slider | 10–600 s, step 10 | time |
| `ServerSettingsMinRespawn` | slider | 0–1, step 0.1 | percent |
| `ServerSettingsRespawnDuration` | slider | 60–660 s, step 10 % of the bar; the right end = 0 = no limit | time, `Unlimited` |
| `ServerSettingsSkillLossPercentageOnDeath` | slider | 0–100, step 1 | percent |
| `ServerSettingsSkillLossPercentageOnImmediateRespawn` | slider | 0–100, step 1 | percent |
| `ServerSettings.ReplaceCostPercentage` | slider | 0–200, step 10 | percent, `….Free` below 1 |
| `AllowBotTakeover` | tick | | |
| `IronmanMode` (upper case) | tick | | |

Time text: seconds below a minute; else hours, minutes and seconds that are not 0, joined by
spaces (`timeformathours`, `timeformatminutes`, `timeformatseconds`).

### 7.1 What is enabled

M = the player may manage settings, R = a round is running.

- everything of §5–§7 needs M; a disabled control keeps 80 % of its brightness (still
  readable), except the danger marks;
- danger row and minimum players: also traitor probability > 0;
- respawn mode: also not R;
- shuttle tick, minimum players, duration, skill loss on immediate respawn, interval: also
  respawn mode ≠ between rounds; the tick box also not R; the shuttle dropdown also the
  permission to select submarines and the tick box enabled;
- both skill losses: also mode ≠ permadeath;
- replacement cost, bot takeover, ironman: also mode = permadeath and not R; the first two also
  ironman off;
- seed and difficulty: not in the campaign; bots: not while a campaign runs.

### 7.2 Disembark perks

What perks are and who may choose them: `campaign-ui/06-disembark-perks.md` §2, `net-pvp.md` §5.

- A list in which several entries can be chosen by clicks, ordered by category, `sortkey` and cost. Before a
  category its name (`perkcategory.<category>`, `SubHeadingFont`, centred, 0.15 of the list's height); a perk is 0.1
  high: its name at the left (0.8), the cost at the right (0.2), the description as tool tip.
- Below it a line (1, 0.055, at least 28·g; black × 0.8, `SubHeadingFont`, right-aligned): `disembarkpointleft`, the
  allowance without the cost of what is chosen; red below 0.
- Shown are the perks of one's own team; outside PvP those of the coalition. Without a team in PvP the list is covered:
  `disembarkpointselectteam` (`LargeFont`, red) and the buttons of both teams (`CoalitionButton`, `SeparatistButton`),
  which choose the team.
- A perk cannot be chosen (its texts keep 10 % of their brightness) without its prerequisite, beside a perk that
  excludes it, and, as every vanilla perk needs a submarine, when no mission of the chosen types loads one or the mode
  has no missions (sandbox, campaign). If nothing at all can be chosen, `noperksavailable` covers the list.
- A click reports both lists at once; what needs a perk that is no longer chosen goes with it.
- Abyssal: long names wrap and get smaller instead of being cut.

## 8. My character

A stretched column: a row with the tick boxes `spectatebutton` (0.6) and `afkbutton` (0.4, tool
tip `afkbutton.tooltip`), then the character area (1, 0.9).

- Spectate is shown when the server allows spectating or the player owns the server; when it
  goes away while ticked it is unticked. AFK likewise; its tick is reset whenever it appears or
  disappears.
- Ticking spectate empties the character area and shows `PlayingAsSpectator` in its middle;
  the change is reported at once. Unticking builds the area again.

A player who has a character in the campaign sees that one instead, and cannot change it: `net-campaign.md` §14.4.

Character area, a stretched column: name box (1, 0.065, centred, at most 32 characters); gap
0.006; two tab buttons (1, 0.07) `JobPreferences` / `CharacterAppearance` with one common text
scale; the page (1, 1), style `GUIFrameListBox`; in PvP the team row (§8.5).

- Name: on Enter or loss of focus the text is trimmed, line breaks become spaces, control
  characters `?`, at most 32 characters. Unchanged → nothing. Blank → the old name returns.
  Else it is reported and the ready box is unticked.
- While a round is running a changed name, job or head is shown as pending: `Orange` text
  `tabmenu.characterchangespending` on a black glow over the lower edge of the area.

### 8.1 Job page

The portrait (1, 0.4) at the top (offset 0.025; CS §6.3.1), below it (1, 0.6) three slots side
by side (each a third, style `ListBoxElementSquare`).

- Filled slot: outfit picture of the chosen variant (0.7 of 0.85 of the slot's height,
  centred); a black glow over the lowest 35 %; the job's name in its colour, bottom centre,
  (0.55, 0.3), wrapped (Abyssal: a word that would need letters below 80 % stands above the two
  buttons with the slot's whole width); number buttons (style `JobVariantButton`, 0.18 of the height) at the
  top, one per variant, centred, 1.3 sizes apart, the chosen one selected; bottom left an info
  button (0.15 of the width, `GUIButtonInfo`), bottom right a remove button
  (`GUICancelButton`), both with a margin of 0.075.
- The first empty slot: its number (`LargeFont`, white × 0.5) and `clicktoselectjob`
  (`SmallFont`). Further empty slots: only the number, × 0.15, not clickable.

Clicks:

- slot (not one of its buttons): selects the slot and opens the job choice;
- number button: changes the variant;
- info: a window (500 × 400, scaled with the screen) with the job's name, description and
  skills (`   - <skill>: <from> - <to>`, one number when equal; PvP levels in PvP) and `Close`;
  a click beside it closes it too;
- remove: empties the slot; later slots move up; the job choice closes.

**Job choice**: a list left of the character area, as wide as it, its top at the slots' top:
all jobs that are not hidden and may be taken by anybody, those not chosen yet first; three
150 g squares per row, at most four rows visible, the rest scrolls. A square looks like a
filled slot (name (0.95, 0.3)) without info and remove buttons; its number buttons change only
its own variant. Too little room at the left: narrower.

- A click on a job puts it into the selected slot. If another slot has that job, the two slots
  swap. Then the first empty clickable slot is selected; when there is none the choice closes.
- A press outside the choice closes it.

Every change is reported as the ordered list of (job, variant).

**Item preview**: while the mouse is on a number button a tool tip (400 × 180 g, at least its
content) stands over the slot, right edges aligned (left edges when it would leave the screen):
`startingequipmentname` with `[number]` = variant + 1, and the variant's items that have
`showpreview`, five per row, in small slots with their icons and `x<count>` from 2 up. It goes
away when the mouse is more than 60 g outside it.

### 8.2 Appearance page

The appearance menu of CS §6.6 at 75 % of the width, the portrait at the right (0.25), the
randomise button (0.12) in the bottom right corner. A head switch also updates the job page's
portrait. The look is reported when it changes; a head or colour that is only hovered is not
(Abyssal reports each committed change; the original stores the look when the lobby is left).

### 8.5 Team row (PvP)

(1, 0.04), at least 30 g: `teampreference.team1` (0.3; 0, 110, 150), middle (0.4; grey 100),
`teampreference.team2` (0.3; 150, 110, 0). Background: colour → black by 0.7, × 0.7; hovered
× 0.95; selected × 0.8; disabled × 0.25 with grey text.

- Middle text: `PvP.PickRandom` when players choose their team, else
  `teampreference.nopreference`. The former picks one of the two teams at random; the chosen
  button flashes for a second.
- Players choose and the balance threshold T > 0: a team is open when joining it would not
  make it larger than the other by more than T; the own team is always open; closed ones have
  the tool tip `PvP.TeamDisabledBecauseBalance`; the middle needs both open.
- Spectating or a switch to or from PvP resets the choice to none.

## 9. Social area

While the player may read the server log the original shows two tabs here (`Chat`,
`ServerLog`, `net-admin.md` §8); without the permission there are no tabs.

A stretched column: gap 0.02; row (1, 0.9): chat (0.6) and players (0.4), both lists; gap 0.02;
chat row (1, 0.07).

- **Chat line**: `[time] `, then `PrivateMessageTag ` or `PvP.ChatMode.Team.ChatPrefixTag ` for
  such messages, then `sender: text` (text alone without a sender); wrapped, `SmallFont`, in the
  message's colour; every second line on black × 0.1. More than 60 lines: the oldest go. A new
  line scrolls the list to its end if it was at the end before; else the position stays.
- **Input**: text box (0.75) and the microphone icon (0.05: `GUIMicrophoneEnabled`,
  `…Disabled` when voice is off, `…Unavailable` without a device). It has the focus when the
  lobby opens. Enter reports the text unless it is blank, stores it in the history and empties
  the box, which keeps the focus. Up and Down recall sent messages (`chat.md`).
- **Team chat**: in PvP with player choice and a chosen team, a dropdown (0.25) left of the
  input: `PvP.ChatMode.Team` / `PvP.ChatMode.All`.

**Player row**: (1, 0.1), at least 30 g, the name in `SmallFont`. Colour c = the preferred
job's colour (white without one), in PvP the preferred team's. Background c × 0.4, hovered
× 0.6, selected × 0.8; text c. Tool tip `jobpreference` `[job]` or `teampreference` `[team]`
(`none` without). From the right edge: speaker icon (`GUISoundIcon`, only while the player is
heard, `net-voice.md` §7.2; `GUISoundIconDisabled` when muted, tool tip `MutedLocally` /
`MutedGlobally`), ready mark `GUIReadyToStart` (tool tip
`ReadyToStartTickBox`), a turning `GenericThrobber` (24 pictures/s, tool tip
`PlayerIsDownloadingFiles`) while the player downloads. Abyssal shortens long names with `…`
(the original lets them run under the icons) and adds to the tool tip: `PlayingAsSpectator`;
`tabmenu.inlobby` for those who are not in the running round; ping and karma when they are
known.

- **Click**: the player window: (0.28, 0.15), at least 550 wide: name (`LargeFont`,
  shortened), for others the slider `VoiceChatVolume` (0–200 %, the number above it), beside it the
  tick box `Mute`, and the buttons `Ban` (permission), `VoteToKick`
  (allowed by the server; can be pressed once), `Kick` (permission), always `Close`. Kick, vote
  and ban are missing for players that cannot be kicked (the owner). A click beside the window
  closes it.
- **Right click**: a context menu with the player's name: `ModerationMenu.ManagePlayer` (the
  window), `Rank` (`net-admin.md` §4), `Mute` / `Unmute`, `Kick` with the permission, else `VoteToKick`, `Ban`. Disabled for
  oneself and for players that cannot be kicked; ban also without its permission.
- **Kick / ban**: a box `KickReasonPrompt` / `BanReasonPrompt` with a text box (at most 100
  characters), `OK`, `Cancel`. Ban: header `BanDuration`, tick box `BanPermanent` (on); off
  shows numbers for `Days` (0–1000) and `Hours` (0–24).

## 10. Bottom bar

Stretched row, spacing P, three parts (0.3, 0.4, 0.3):

- left: `disconnect` (0.5; asks `PauseMenuQuitVerification`, `Yes` / `Cancel`) and, during a
  file transfer, a `TextFrame` with its title, a dark green progress bar with a text and a
  `cancel` button;
- middle: `RestartingIn` + time in a `TextFrame` while the countdown runs (> 0 and automatic
  restart on), and the tick box `AutoRestart` in a `TextFrame`; the latter is hidden in the
  campaign;
- right, sharing the width among the visible ones: ready box `ReadyToStartTickBox` in a
  `TextFrame` (no round running); `ServerListJoin` (round running; with AFK ticked a click
  unticks it, which flashes green); `endround` (red; round running and the permission to manage
  rounds; asks `EndRoundSubNotAtLevelEnd`, `Yes` / `No`); `StartGameButton` (no round running,
  the same permission, not in a campaign that is not set up).

The start button unticks AFK, reports the start, is disabled and shows a box without buttons:
`RoundStartingPleaseWait` with one to three dots changing each second, body `RoundStarting`.
After 10 s, when the round starts or when the server refuses, the box closes and the button
works again. The join button is disabled after a click until the caller says otherwise.

## 11. Changes while the screen is open

- A value from the server is put into its control unless the player is changing that control:
  the seed and name boxes while focused, a slider while dragged. (The original compares the
  control with the value it last received and leaves it alone when they differ; a change made
  locally and not answered yet therefore stays.) Abyssal compares the new data with the data
  shown before and touches only controls whose value changed.
- Lists are changed row by row: scroll position, filter, focus and half-typed text stay. A
  submarine that the server has chosen anew scrolls into view.
- Permissions, mode and round state enable, show and hide controls as described above.

---

# Part B — the server list

## 12. Layout

Over the main menu's background, a frame (0.95, 0.85), centred, at least as wide as the screen
is high; inside (0.98, 0.98) a stretched column, spacing 0.02:

1. top (1, 0.15): title `JoinServer` (`LargeFont`, upper case); then `YourName` with the name box
   (0.2 wide, at most 32 characters) and the tab buttons `ServerListTab.All`, `.Favorites`,
   `.Recent` (a third of the remaining width each, style `GUITabButton`);
2. bottom (1, 0.85): filters (0.2), list, info panel (0.2, only with a selected server), with
   narrow `UIToggleButton`s (0.01, at least 20 px, at most 150 g high) between them that fold
   the side panels away; gap 0.02; button row (1, 0.075): `Back`, `ServerListRefresh`,
   `serverlistdirectjoin`, `ServerListJoin` (needs a selected server).

The original slides the side panels (half of the remaining way per frame); Abyssal folds them
at once.

**Filters**: `FilterServers`, a search box (word `Search...` as in §4),
a list of tick boxes: `FilterSameVersion` (on), `FilterPassword`, `FilterFullServers`,
`FilterEmptyServers`; header `ServerSettingsPlayStyle` and one box per play style, header
`gamemode` and one per mode (all on). Not reproduced: offensive names, languages, tag filters.
A server is hidden when its version is newer than ours, its name lacks the search text (case
ignored), or a box excludes it (same version unticked shows older ones; password; players ≥
maximum; no players; play style; known game mode). Abyssal judges a server that has not answered
by its name only, or a favourite added by hand would never be seen.

**List**: a row of column buttons (`GUIButtonSmall`, upper case, shortened, tool tip = full
text) with the relative widths 0.1 `ServerListCompatible`, 0.1 `ServerListHasPassword`, 0.7
`ServerListName`, 0.12 `ServerListRoundStarted`, 0.08 `ServerListPlayers`, 0.08
`ServerListPing`; below it the list, rows (1, 0.06), at least 35 px:

- compatible: ticked when major, minor and build equal ours;
- password: style `GUIServerListPasswordTickBox`, tool tip `ServerListHasPassword` /
  `FilterPassword`;
- name, shortened; modded servers in `ModdedServerColor`, DLC servers in `DlcServerColor`;
- round started, tool tip `ServerListRoundStarted` / `ServerListRoundNotStarted`;
- `<players>/<maximum>`; ping in ms, green → orange → red up to 200, or `?` in dark red.
- The tool tip begins with name and address (Abyssal: the name may be shortened).
- No answer from the server yet: tool tip `ServerOffline`, 80 % bright, not compatible. Incompatible: tool tip
  `ServerListIncompatibleVersion` `[version]`, half as bright.

A click on a column button sorts by it; again: the other direction. Servers without a ping are
always last. Ascending means: compatible first; without password first; names A–Z; not started
first; most players first; and the slowest ping first (as the original has it). An arrow in the
button shows the direction.

The tab "all" holds what the caller knows: favourites, recent servers and those Steam finds
(`net-steam.md` §9.2), which come in once a second while the list is open.

**Without Steam** (Abyssal's own) a notice of up to two lines stands below the list and says why there
are no public servers: switched off in the settings, no library for this system, it has not started,
or the player is not logged on. There is none while Steam is still starting.

Empty list: `NoServers`; all hidden: `NoMatchingServers`; while refreshing: `RefreshingServerList`.

A server is not listed at all when: name blank, longer than 60 or with line breaks; message
longer than 2000; players < 0 or more than maximum + 1; maximum ≤ 0 or > 1000.

Right click on a row: `addtofavorites` / `removefromfavorites`. (Hide and report are not
reproduced.) `ServerListRefresh` works again 3 s after its last use.

**Info panel**, a scrolling column: name (`LargeFont`, shortened); `ServerListVersion: <version>`
(`Unknown` for 0.0.0.0); the play style's banner at full width with the tag `serverplaystyle:
<style>` and in its lower right corner the favourite tick box; the server type
(`DedicatedServer` / `PlayerHostedServer`); the tag icons of §2; the message in a list; lines
label – value: `Language`, `GameMode`, `Submarine` (when known), `serverplaystyle`,
`ServerListSubSelection`, `ServerListModeSelection` (`Manual`, `Random`, `Vote`); tick boxes
`ServerListAllowSpectating`, `ServerSettingsAllowRespawning` (display only); header
`ServerListContentPackages` and the packages with a tick for those installed (green), else
yellow, or `Unknown`.

**Joining**: Join, a double click on the selected row (Abyssal) and Direct Join need a name; a blank name box flashes,
takes the focus and plays `PickItemFail`.

## 13. Direct join

A box `ServerListDirectJoin` (0.25, 0.2; at least 400 × 150) with the label `ServerIP`
(`ServerEndpoint` when Steam is running), a text box that has the focus, and `ServerListJoin`,
`AddToFavorites`, `Cancel`. The first two need text. Enter = join.

Address syntax: exactly one `:` separates host and port; a port that is not a number is ignored
(default 27015); more than one `:` = an IPv6 address, in brackets when a port follows. The host
is an IP address, `localhost` or a host name (looked up by the caller). Abyssal refuses at once
what cannot be a host name (characters outside letters, digits, `-`, `.`, `_`; empty) and ports
outside 1–65535. A bad address: box `error` with `invalidipaddress` (`[serverip]:[port]` = the
text); the text box flashes and, unlike the original, the prompt stays open.

A Steam id (`STEAM_1:0:7`, `STEAM64_…` or the bare number of at least 16 digits) is the server of that
player. Without Steam joining it brings a box `error` with
`CannotJoinSteamServer.SteamNotInitialized`.

`AddToFavorites` stores the address as a favourite named `Server` and opens the favourites tab.

---

# Part C — boxes while joining

## 14. Boxes

- **Connecting**: header `Connecting` with one to three dots changing each second, body
  `ConnectingTo` `[serverip]` = server name, else address, else `Unknown`; `Cancel`. Closes when
  the server asks for a password.
- **Password**: header `PasswordRequired` (0.25, 0.1; at least 400 × 170 g), a masked box that
  has the focus, `OK`, `Cancel`. Enter = OK. After a wrong password the box opens again with
  `incorrectpassword` in red. The number the server sends with the request is called "retries
  left" but counts the wrong attempts so far; the original shows no number, only this line when
  it is above 0. Cancel leaves.
- **Connection lost**: header `ConnectionLost` after a connection, else
  `CouldNotConnectToServer`; body = the reason text from the caller; `OK`.

## Sounds

| When | Sound (`guisoundtype`) |
|---|---|
| button, tab, column header, context menu entry | `Select` |
| tick box | `TickBox` |
| row of the mode, submarine, player and server lists; dropdown entry; team button; job slot | `Select` |
| taking hold of a slider | `Select` |
| focusing a text box by click | `Select` (GL §10.9) |
| `+` / `−` of the ban duration | `Increase` / `Decrease` |
| new chat line | by type: `ChatMessage`, `RadioMessage`, `DeadMessage` (`chat.md` §12); given with the line |
| joining without a name | `PickItemFail` |

Lines that are already there when the lobby opens make no sound.

## 15. UNVERIFIED (needs the running game)

- the exact look of the banner's tags and icons at 1280×720 (compare a screenshot);
- whether a click on a mode row flickers to the new mode before the server answers;
- the width of the job choice when the side panel is narrow (4:3 screens);
- how a long server name overlaps the tag icons.

## Implementation status (Abyssal, 2026-12-24)

`crates/abyssal-ui/src/screens/net_lobby/` (part A), `…/server_list/` (parts B and C),
`…/new_game/appearance.rs` (the appearance menu outside the New Game panel); §5.1 in
`…/net_lobby/campaign.rs` (2026-12-25). Not implemented:
what the introduction lists as not covered, the marks for DLC mission types, item names in the
item preview, and the speaker icon's loudness.

## Decisions for the user

None. Abyssal's own changes are marked "Abyssal" above.

## Test plan

- Hand-written data; no install needed: every action of §3–§10, §12–§14; job list changes
  (choose, swap, move up); mission type rule; slider values and texts; team balance; address
  syntax; server filters, sorting and rejected servers; data changes keep half-typed chat,
  focus, filter and scroll position; new chat lines scroll only from the end.
- With the install (`ABYSSAL_GAME_DIR`): both screens, all boxes, in English, Russian and German
  at 1920×1080 and 1280×720 with long names: no text leaves its component, is cut off or runs
  into a neighbour (`Ui::text_problems`); pictures with `ABYSSAL_SHOTS`.
