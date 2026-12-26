# Debug console: window, input, message log, cheats and commands (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79. Describes the original's
in-game debug console: the window (F3), how typed text is edited, completed, parsed and
dispatched, the message/error log that every system writes into (colours, auto-open on
errors, the error catcher used by content loading, the log file on disk), cheat gating,
the key-to-command bindings, and the full command list of the shipped build grouped by
area, with what each command does and which Abyssal spec/system it touches. Multiplayer
routing and permissions are described only as hooks (phase 6).

Written in our own words; no code copied. "Derived" = follows from reading the reference
source; nothing here has been compared with the running game yet (§17 lists the checks).
Command help strings and command output are observable text of the original; this spec
paraphrases help texts and quotes only short status/error messages where parity matters
(see §18 decision 3).

Related: `gui-layout.md` (§2 rect transforms, §3 layout groups, §4.2 styles, §5 update
list, §10.1 frame, §10.3 text block, §10.4 button, §10.7 list box, §10.9 text box, §10.10
message box, §10.12 context menu, §12 UI sounds), `ui-style.md` (§2 fonts, §3 UI scale,
§5 colours), `game-loop.md` (§1.3 client tick, §1.4 pausing, §3.7 spawn queue),
`key-bindings.md` (§5.3 binding value parser), `settings.md` (`verboselogging`,
`savedebugconsolelogs`, `<debugconsolemapping>`), `content-packages.md` (§6 a console
error refuses the package), `texts.md` (text lookup), `audio.md` (§4 UI sounds),
`camera.md` (§9.3 `freecam`, §13 camera commands), `character-info.md` (§10.5 `spawn`),
and the subsystem specs named in §10.

Path abbreviations: `S/` = `Barotrauma/BarotraumaShared/SharedSource/`,
`C/` = `Barotrauma/BarotraumaClient/ClientSource/`,
`V/` = `Barotrauma/BarotraumaServer/ServerSource/`,
`L/` = `Libraries/BarotraumaLibs/BarotraumaCore/`.

## Sources

- `S/DebugConsole.cs` (message record, command record, cheat gate, error catcher, message
  queue and 300 cap, shared command list, autocomplete, command execution and client
  routing, character/item helpers used by commands, `NewMessage`/`Log`/`AddWarning`/
  `LogError`/`ThrowError`/`ThrowErrorOnce`/`AddSafeError`, package/assembly prefixes, log
  file writer, `DeactivateCheats`)
- `C/DebugConsole.cs` (window, toggle key, Escape, Tab/Enter/Ctrl handling, message rows,
  help rows, copy context menu, client-side command bodies and relay flags, allowed
  commands without permission, client-only commands)
- `C/DebugConsole.ShowSoldItems.cs` (`showsolditems`)
- `V/DebugConsole.cs` (server command bodies, client command requests, rate limit,
  dedicated-server command line, server help output)
- `C/ChatManager.cs` (input history used by the console text box)
- `C/Settings/DebugConsoleMapping.cs` (key → command bindings and their config element)
- `S/Utils/ToolBox.cs` (`SplitCommand`: argument splitting, quotes, backslash)
- `S/Characters/AI/EnemyAIController.cs` (the targeting restriction flags and where the
  enemy AI reads them); .NET 8.0.0 runtime source `System.Private.CoreLib/src/System/Enum.cs`
  (MIT; flags-enum parsing and formatting rules used by `monstertargetingrestrictions`; the
  install's runtimeconfig names .NET 8.0.0)
- `S/Utils/SafeIO.cs` (characters removed from the log file name)
- `S/Utils/AssemblyInfo.cs` (stack trace clean-up)
- `L/Debugging/DebugConsoleCore.cs` (forwarders used by the core library)
- `S/Plugins/Services/Interface/IDebugConsole.cs`, `.../Implementation/ImplDebugConsole.cs`
  (plugin-facing console API; hook for `compat/`)
- `C/GameMain.cs` (init, per-frame order, pause decision, Escape chain, logs saved on
  exit), `V/GameMain.cs` (server loop, command line), `C/Program.cs`, `V/Program.cs`
  (crash report includes recent messages), `C/GUI/GUI.cs` (input-blocking menus)
- `C/Networking/GameClient.cs` (sending a command, permission check, cheat flag from
  the server), `S/GameSession/GameModes/CampaignMode.cs`,
  `C/GameSession/GameModes/SinglePlayerCampaign.cs` (`cheatsenabled` save attribute),
  `S/AchievementManager.cs` (achievements off with cheats), `S/Screens/GameScreen.cs`,
  `C/Screens/SubEditorScreen.cs` (cheats reset on leaving test mode / editor)
- `S/Map/MapEntityPrefab.cs` (`FindByName`, used by item commands)
- Install: `Content/Texts/*/…Vanilla.xml` (`DebugConsoleHelpText`,
  `editor.copytoclipboard`, `Error`, `CheatsEnabledTitle`, `CheatsEnabledDescription`),
  `Content/UI/style.xml` (`GUIFrame`, `GUIListBox`, `GUITextBox`, `InnerFrame`,
  `GUIScrollBar` styles), `Barotrauma.runtimeconfig.json` (invariant globalization),
  `config_player.xml` (`savedebugconsolelogs`, `verboselogging`, `<debugconsolemapping>`)

## 1. Terms

- **Message**: one log record: text, colour, a *command* flag (the line is an echoed
  input), an *error* flag, and a timestamp (local time when the message was created,
  formatted with the invariant culture as `MM/dd/yyyy HH:mm:ss`; the shipped build runs
  with invariant globalization, so this holds on every system — derived from
  `Barotrauma.runtimeconfig.json`).
- **Command**: a record with one or more names (aliases; the first is the primary
  name), a help text (may be empty), an execute action (may be absent), an optional
  *valid-arguments provider* (a list of candidate lists, one per argument position,
  computed when asked), and a **cheat** flag. On a client a command additionally has an
  optional client-side action and a **relay** flag (default on: in multiplayer the line is
  sent to the server); on a server an optional "requested by client" action.
- **Command list**: all commands, sorted by primary name (case-insensitive) once at
  start-up. `help` and autocompletion see this order.
- **Cheats enabled**: a process-wide flag, off at start (on in debug builds).

## 2. The window

### 2.1 Structure and layout

Built once at start-up (after the GUI exists), never rebuilt. A child of the canvas.

| Element | Construction | 1920×1080 (HUD scale 1) |
|---|---|---|
| **Frame** | relative size (0.5, 0.45) of the canvas, min size 400×300, anchor `TopLeft`, absolute offset (10, 10); default style `GUIFrame` (sliced `UIAtlasFrames.png`), colour forced to (102, 102, 102, 204) | (10, 10, 960, 486) |
| Padded group | vertical layout group, relative size (0.95, 0.9) of the frame, anchor `Center`, relative spacing 0.01, child anchor `TopLeft` | (34, 35, 912, 437) |
| **Title line** | text block, relative size (1, 0.05), unstyled, `SmallFont`, colour GreenYellow (173, 255, 47), alignment `CenterLeft`; text = `DebugConsoleHelpText` from the install | (34, 35, 912, 21) |
| **Close button** | button labelled `X`, child of the title line, relative size (0.025, 1), anchor `TopRight`, style none; colour DarkRed (139, 0, 0), hover Red, outline Red, label white | (924, 35, 22, 21) |
| **Message list** | list box, absolute size (group width, group height − 60), default style `GUIListBox`, scroll bar requested visible | (34, 60, 912, 377) |
| **Input box** | text box, absolute size (group width, 30), default style `GUITextBox`, max length 1000 characters (100 000 in debug builds) | (34, 442, 912, 30) |

- Pixel values above follow `gui-layout.md` §2–§3 (derived): the group places the title
  at its top, then the list 21 px + round(0.01 × 437) = 4 px lower, then the input box
  377 px + 9 px (cumulative relative spacing round(0.02 × 437)) further; the input box's
  bottom edge meets the group's bottom edge (472). The list and input box were created
  with absolute sizes, so they are *not* fixed-size: on a resolution change they keep
  their proportion of the group (`gui-layout.md` §2.2, §2.6).
- **No user resizing or moving.** The frame only follows the canvas (resolution or UI
  width changes). It does not adapt to `hudscale` (relative sizes ignore it); fonts follow
  the text scale.
- The list box was given colour black × 0.9, but the list box keeps that colour only on
  itself, which it never draws; its visible background is the styled content background
  (`GUIListBox` child `GUIFrame`: sliced `UIAtlasGeneral.png`, colour (169, 212, 187, 255)).
  So the console list looks like any vanilla list box (derived; UNVERIFIED §17.1).
- The close button's label is unstyled by the button itself; the label then gets the
  type-name style `GUIButton`'s child `GUITextBlock` (`gui-layout.md` §4.2), with its text
  colour overridden to white.
- Scroll bar: standard vertical bar (`gui-layout.md` §10.7): 25 px at GUI scale 1, at the
  right edge inside the 5 px padding; auto-hide applies (the "visible" request is
  overwritten by the enabled state each update), so the bar appears only when the rows do
  not fit.

### 2.2 Message rows

Each message added to the window becomes one row in the list:

- An unstyled, transparent container frame, relative width 1 of the list content,
  **focusable** (so it can receive the right click, §2.5). Height = text height + 5.
- Inside it a text block at offset (2, 2), width = content width − 5 at creation,
  `SmallFont`, word wrap, rich text enabled (colour tags `‖color:…‖…‖color:end‖`, used by
  package and assembly prefixes, §6.3), alignment `TopLeft`, text colour = the message
  colour; not focusable.
- After adding a row the list is scrolled to the bottom (scroll value 1), **every time**,
  even if the user had scrolled up.
- Messages that arrive before the window exists (very early start-up) are kept in the
  message list (§6.5) but never get rows.

### 2.3 Help rows

`help` (§4.6) adds rows of a different kind, which are **not** messages (not in the
message list, not in the log file):

- Container frame with style `InnerFrame` (sliced `UIAtlasFrames.png`), colour
  white × 0.6 = (153, 153, 153, 153), not focusable. Height = help text height + 5.
- A text block with the command's **primary name**, 150 px wide at the row's top left,
  default font and default `GUITextBlock` style, alignment `TopLeft`.
- A text block with the help text, width = content width − 170, anchored `TopRight` with
  absolute offset 20 (mirrored: 20 px left of the right edge), `SmallFont`, white, word
  wrap.

### 2.4 Row limit

Before a message row or help row is added, if the list content holds **more than 300**
children, the oldest child is removed. The window therefore shows at most 301 rows
(derived). The question prompt row (§4.7) counts as a child too.

### 2.5 Copy

- Right click (secondary click) on a message row opens a context menu
  (`gui-layout.md` §10.12) with a single option labelled by text key
  `editor.copytoclipboard`; choosing it copies the message's **raw** text to the system
  clipboard (rich-text colour tags included).
- Help rows and the prompt row cannot be copied. The input box supports the usual text
  box clipboard keys (`gui-layout.md` §10.9).
- There is no "select several lines" or "copy all"; `dumptofile` (§10.1) writes the whole
  message list to a file instead.

### 2.6 Draw and update order

When open, the frame is added to the GUI update list with order key 1 each frame
(`gui-layout.md` §5), i.e. above the screen's own UI. While open the frame is updated
manually once per frame by the console itself.

## 3. Opening, closing, pausing, integration

### 3.1 Per-frame console update (client)

Called every frame after the GUI update list is built, on every screen (main menu,
editors, game), but not while the loading screen is up (`game-loop.md` §1.3 step 5.3):

1. Move all queued messages (§6.5) into the window (§2.2); while the log-file setting is
   on, also into the unsaved buffer, writing a file when it reaches 800 (§7).
2. If the console is **closed** and no text input has keyboard focus: for every key
   binding of §9 whose key was hit this frame, execute its command (§5).
3. Keep the question prompt row (§4.7), if any, as the last row.
4. **Toggle**: if F3 was hit this frame and neither Ctrl key is held → toggle (§3.2).
   Otherwise, if open and Escape was hit → close (§3.3) and play UI sound `Select`.
5. If open: update the frame; disable character controls for this frame; handle Tab
   (§4.3), Ctrl + C/D/Z (§4.7) and Enter (§4.1).

The key is fixed: F3 is not part of the key bindings (`key-bindings.md`) and cannot be
changed. It works while any text box is focused (step 4 has no focus check), so F3 typed
into the chat box still toggles the console (derived).

### 3.2 Toggle

Open: the console becomes open, the input box gets keyboard focus without its focus
sound, and the frame is added to the update list at once. Close: the forced mouse-on
element is cleared and the input box loses focus. Both play UI sound `Select`.

### 3.3 Other ways to close

- **Escape** (step 4 above) — note that the global Escape chain (`game-loop.md` §1.3
  step 5.1) runs earlier in the same frame and, because the input box has focus, only
  releases the focus there; the console then closes in its own update. One Escape press
  therefore closes the console without opening the pause menu (derived).
- **Close button**: closes like the toggle (no explicit sound; the button plays its
  default click sound `Select`, `gui-layout.md` §12).
- **Error catcher end** (§6.6) restores the state the console had before.

### 3.4 Automatic opening

Any **error** reported through the "throw error" path (§6.2) sets the console open —
without giving the input box focus and without a sound — unless that error asked for a
message box instead. Warnings and plain messages never open it. Because an open console
pauses single player (§3.5), an error during a single-player round pauses the round until
the console is closed (derived). There is no separate error indicator or counter.

### 3.5 Effects of an open console

- **Pause**: the world is paused while the console is open (or the `pause` command's
  flag is set), but only when no multiplayer round is running (`game-loop.md` §1.4).
  While paused, the camera may move and zoom only when the `pause` command flag is set
  (whether or not the console is also open); paused by the console alone, or by a menu,
  it may not.
- Character controls are disabled each frame while open.
- The console counts as an input-blocking menu (other systems ignore gameplay keys:
  e.g. crew/chat hotkeys, health window keys).
- Leaving the game screen or editor does not close the console.

### 3.6 Pause command (client)

`pause` toggles the debug pause flag in single player and prints the new state
(`console-pause-state`, §11.1); in multiplayer it only prints that it cannot pause
(`console-pause-multiplayer`). The flag is cleared
automatically when the selected screen has no camera. (Debug builds also toggle it with P.)

## 4. Input

### 4.1 Submitting

Enter, while the console is open (the input box need not have focus — the check is a
plain key hit): the input text is stored in the history (§4.2), executed (§5), and the
input box is cleared. Empty or whitespace-only input is ignored by both steps.

### 4.2 History (up/down)

The console's input box has its own history list: slot 0 is reserved for the text being
typed, slots 1… hold submitted lines, newest first, at most 64 slots in total (63 lines).
Navigation wraps around.

- **Storing** (on Enter): navigation is reset (current slot 0, all local edits dropped).
  The line is not stored if the part after the first `;` (or the whole line when it has
  no `;`) is empty/whitespace — a quirk of reusing the chat-box history — or if it
  equals the newest stored line. Otherwise the full line is inserted at slot 1 and the
  oldest line beyond 64 slots is dropped.
- **Up/Down** (only while the input box has focus; a key hit in it): the current text
  is remembered as the local edit of the current slot. Up moves to the next older slot,
  Down to the next newer one; past the oldest Up wraps to slot 1, before slot 1 Down wraps
  to the oldest. A slot whose text equals the current text is skipped once a navigation
  is in progress (not when starting from slot 0). The input text becomes the slot's local
  edit if it has one, else the stored line. Because of the wrap, slot 0 (the unsent
  draft) is never shown again once left (derived).
- With no stored line: Up does nothing; Down leaves the text unchanged.
- **Reset**: also whenever any message row or help row is added (so a stream of
  incoming messages keeps resetting the navigation position, derived).

### 4.3 Autocompletion (Tab)

While open, Tab (ignored while an IME composition is active) replaces the input text with
a completion. Shift + Tab cycles backwards — only the **left** Shift counts. State: a
*seed* text (empty = no cycle running) and a cycle index.

- The step is 0 for the first Tab of a cycle (seed empty), otherwise +1 (−1 with left
  Shift). Index = (index + step) mod (candidate count), always non-negative.
- **Command names** (the text has no argument and does not end in a space): seed (if
  empty) = the whole text. Candidates = every alias of every command that starts with the
  seed, ignoring case. Sorted by length, then alphabetically ignoring case. The text
  becomes the chosen name.
- **Arguments** (the text has an argument, or ends in a space): the first token names
  the command (ignoring case). No such command or no valid-arguments provider → no change.
  The position completed is the last argument when the text does not end in a space,
  else the next new position. The provider is asked now (live lists: characters, clients,
  prefabs). Fewer lists than the position needs → no change. Seed (if empty) = the last
  argument, or a single space for a new position. Candidates = entries that start with
  the trimmed seed (ignoring case), sorted by length then alphabetically, followed by
  entries that contain it anywhere (ignoring case) that are not already listed, sorted
  the same way. A space seed therefore lists all entries. No candidates → no change.
  The text becomes: the earlier tokens re-joined with single spaces (each token that
  contains a space wrapped in quotes) + a space + the candidate (quoted if it contains a
  space). Escapes typed earlier are lost in the re-join (derived).
- **Reset** (seed cleared, index 0): any key hit in the input box other than Tab and left
  Shift (only while the box has focus), and on the command line variant (§5.6) any
  typed character or Backspace.

### 4.4 Splitting a line into tokens

1. Surrounding whitespace is trimmed.
2. Characters are read left to right with a one-character *escape* state:
   - `\` starts an escape for the next character; `\` while escaping adds a literal `\`;
   - `"` toggles quoted mode, or adds a literal `"` while escaping;
   - a space outside quotes ends the current token (even when escaped);
   - any other character is added, **except** when escaping: then it is dropped (`\a`
     yields nothing, derived).
3. Tokens that are empty or whitespace only are dropped (so `" "` disappears). An
   unclosed quote runs to the end of the line. Quotes may appear inside a token:
   `ab"c d"e` → `abc de`.

The first token is the command name; the rest are its arguments.

### 4.5 Case rules

- Command names (all aliases) are matched **ignoring case**; `help <name>` too.
- Arguments are interpreted by each command. Common rules (derived): prefab, affliction,
  species, job, talent and skill identifiers and display names ignore case; character
  names are matched against the display name ignoring case (§4.8); `true`/`false`
  ignore case; keywords compared case-sensitively are noted in §10 (e.g. `spawnitem`'s
  `cursor`/`inventory`/`cargo`, `/me`, `/crew`, `ambientlight`'s `add`).
- Numbers are parsed with the invariant culture in some commands and the process
  culture in others; with invariant globalization both accept `.` as the decimal point.

### 4.6 `help`

- No argument: one help row (§2.3) for every command in list order whose help text is
  not empty (commands with an empty help text are hidden, including `help` itself).
- With an argument: the first command having an alias equal to it (ignoring case) gets
  a help row (even with an empty help text); none → red message `console-help-unknown`
  (§11.1).
- Server (dedicated): the primary name in cyan, then the help text in gray, as messages.

### 4.7 Question prompts

Some commands ask a follow-up question (ban duration/reason, `autohull`, `savebinds`):

- If the answer was already given as an argument at the expected position, the callback
  runs immediately without asking.
- Otherwise a prompt row is added: cyan text, three spaces + `>>` + the question,
  `SmallFont`, word wrap; it stays the last row (§3.1 step 3). It is not a message.
- The next executed line (Enter or a bound key) is echoed as a command, the pending
  question is cleared (the row stays as an ordinary row), and the callback receives the
  raw line. Any further lines of the same input are discarded.
- **Cancel**: while the console is open and a question is pending, holding Ctrl with C, D
  or Z clears the question. The `^C`/`^D`/`^Z` echo is printed only in debug builds
  (derived: it goes through the debug-only message path).

### 4.8 Targeting characters in arguments (shared helper)

Commands that take a character name use one rule:

1. Arguments are scanned in order. `/me` → the controlled character (on a server: the
   requesting client's character) immediately.
2. Until a match is found, each argument is tried as a complete character name
   (ignoring case) against all characters (some commands exclude other players' remote
   characters, some allow bots only). After a match, the first later argument that is an
   integer is taken as an index.
3. No match: red message `console-no-matching-character` (§11.1; not an error); nothing
   happens.
4. Matches are ordered living first, then humans first.
5. No index and several matches: a light-gray hint to add an index `0…n−1`; the first
   match is used. Index out of range: error (opens the console), nothing happens.
6. Some commands also accept `/crew` as the first argument: every crew character of the
   session (players and bots); no argument or `/me` → the controlled character.

Names with spaces must be quoted (§4.4).

## 5. Executing a line

### 5.1 Lines

Input may hold several lines separated by `\n` (pasted text, bindings); they run in
order. Processing stops at the first line that is empty, whitespace or a lone `\`
(derived). A whole input that is empty, `\` or `\n` is ignored.

### 5.2 Single player and editors

For each line:

1. A pending question (§4.7) takes the line.
2. Split (§4.4). No tokens (e.g. only quotes) → error `console-no-tokens` (§11.1).
3. Echo the line as a **command message** (white), unless the first token is `admin`.
4. Find the command by name (ignoring case). Not found → error
   `console-unknown-command` (§11.1; opens the console).
5. **Cheat gate**: if the command is a cheat, cheats are not enabled, and the context
   does not allow cheats → two red messages, `console-cheat-required` (with the primary
   name) and `console-cheat-achievements` (§11.1). Nothing else happens.
   *Allowed context* (client): no network session **and** (sub editor test mode game, or
   an editor screen is selected). So in test mode and editors every cheat works without
   `enablecheats`.
6. Run the command with the remaining tokens. Commands report their own problems
   (usually red messages or errors).

Commands do not catch exceptions themselves in general; an exception inside a command is
unhandled by the console (the item-spawning helper catches its own and reports an error
with the arguments). (Derived; how an unhandled exception surfaces is the game loop's
crash handling, out of scope.)

### 5.3 Multiplayer client [phase 6 hook]

After the echo (step 3), when connected to a server:

- Command unknown locally → the line is sent to the server as-is (it may be a server-only
  or modded command) and the cyan message `console-sent-to-server` (§11.1) is printed.
- The client holds console permission for it (the console-commands permission plus the
  command, or any of its aliases, in its permitted list) → if the command's relay flag is
  on, send to the server (+ the cyan message); otherwise run the client-side action
  (falling back to the shared action), with the cheat gate using the server-synced flag
  (the test-mode exception never applies online).
- No permission: commands on a fixed always-allowed list (`netstats`, `help`, `dumpids`,
  `admin`, `entitylist`, `togglehud`, `toggleupperhud`, `togglecharacternames`,
  `fpscounter`, `showperf`, `dumptofile`, `findentityids`, `setfreecamspeed`,
  `togglevoicechatfilters`, `bindkey`, `savebinds`, `unbindkey`, `wikiimage_character`,
  `wikiimage_sub`; `kick` / `ban`, `banip`, `banaddress` / `unban`, `unbanip` with the
  kick / ban / unban permission) fall through to §5.2 steps 4–6 locally. Anything else →
  error `console-not-permitted` (§11.1).
- A sent command carries the line and the cursor's world position.

### 5.4 Server side of a client request [phase 6 hook]

Rate limit per client: 50 requests per 5 s (at the limit the server announces it; at
twice the limit the client is kicked); excess requests are dropped. The server then
refuses (red console message to that client, plus a `ConsoleUsage` server-log line) when
the client lacks the console-commands permission, or lacks the specific command (the
owner/host connection bypasses both), or the command is unknown, or the cursor position
is not a valid number. Otherwise it runs the command's client-request action (or the
shared action) behind its own cheat gate (two red lines to the client and the server
console when cheats are off), logs `ConsoleUsage`, and reports an exception as an error.
Server output meant for the client goes back as console messages.

### 5.5 Relay flags (client)

Default on. Commands that run locally even online (relay off) include: everything
client-only (`los`, `lights`, `ambientlight`, `debugdraw`, `debugdrawlos`,
`debugwiring`, `debugdrawlocalization`, `devmode`, `togglevoicechatfilters`, HUD
toggles, `followsub`, `aitargets`, `debugai`, `showmonsters`, `hidemonsters`,
`loslightingfreecam`, `freecam` (which itself sends `freecam` to the server online),
`editwater`, `editfire`, `editsubs`, `help`, `verboselogging`, `dumpids`, `dumptofile`,
`findentityids`, `campaigninfo`, `kick`/`kickid`/`ban`/`banid` (the client asks the
server through its own permission messages), key-binding commands, `gameversion`,
`togglegrid`, `quickstart`, `spreadsheetexport`, `steamnetdebug`, `listicons`,
`resetgameanalyticsconsent`, `multiclienttestmode`). Placeholders that exist on the
client only to be relayed: `clientlist`, `say`, `msg`, `setmaxplayers`, `setpassword`,
`traitorlist`, `debugjobassignment`; also relayed: `money`, `showmoney`, `setskill`,
`setsalary`, `readycheck`, `givetalent`, `unlocktalents`, `giveexperience`, `control`,
`enablecheats`.

### 5.6 Dedicated server command line [phase 6 hook]

The server prints messages to standard output in a console colour close to the message
colour, keeps a typed-input line redrawn under the output, and reads keys: Enter queues
the line (executed at the start of the next server update), Backspace, Left/Right cycle
completions (−1/+1), Tab completes with step 0, Up/Down walk a history of every echoed
command (unbounded, wrapping). A "simple I/O" mode (and redirected output) disables
colours, completion and key handling and reads whole lines instead. Messages are printed
with a time budget per update.

## 6. The message log

### 6.1 Message kinds

| Source | Text | Colour | Error flag | Opens console |
|---|---|---|---|---|
| Echoed input (§5.2 step 3) | the line | White | no (command flag) | no |
| Plain message | as given | as given (default White) | no | no |
| Debug-only message | as given | as given | no | — (dropped in release builds) |
| Verbose log | as given; only while `verboselogging` is on | Gray (128, 128, 128) | no | no |
| Warning | `console-warning` around the text (§11.1), then assembly and package prefixes (§6.3) | Yellow (255, 255, 0) | no | no |
| Logged error | package prefix + text | Red (or given) | **yes** | no |
| Thrown error (§6.2) | assembly and package prefixes + text + exception details | Red | **yes** | **yes**, unless a message box is requested |
| "Safe" error | text | Red | **no** in release (a thrown error in debug builds) | no |
| Error once | thrown error, but only the first time per identifier in the session | Red | yes | yes |
| Relay notice (§5.3) | `console-sent-to-server` (§11.1) | Cyan (0, 255, 255) | no | no |
| Audio driver error callback | driver text | Orange (255, 165, 0) | no | no |

Commands use other colours for their own output (Yellow for toggles, Green/Red for on/off,
LimeGreen, Cyan for lists, LightGray hints, Purple for non-vanilla prefabs in lists);
named colours per `ui-style.md` §5.2. Empty texts are never logged.

### 6.2 Thrown errors

1. Prefixes are added (§6.3).
2. With an exception: ` {` + exception message + `}` and a newline, then its stack trace
   (with the build machine's source path replaced by `<DEV>`); with an inner exception,
   a blank line, `console-inner-exception` (§11.1) with the innermost exception's message,
   and its trace.
   Without an exception but with "append stack trace" requested: a newline and the
   current stack trace.
3. Client: if a message box was requested, a message box titled with text key `Error`,
   the full text as body, min size 700×500 scaled, is shown (next coroutine step);
   otherwise the console opens (§3.4).
4. The text is logged as a red error message.

(Steam timeline reporting of errors exists in the original; not reproduced, §18.)

### 6.3 Prefixes

- **Content package**: `[<package name>] ` before the text. On the client the name is
  wrapped in a colour tag with the package's accent colour (rich text, §2.2); the
  server prints it plain.
- **Plugin assembly**: `[<assembly name>] ` before the text; on the client wrapped in a
  magenta colour tag.

### 6.4 Listeners

Every new message is announced synchronously, on the thread that created it, to
registered listeners (the error catcher of §6.6, plugins). The window and file receive it
later (§6.5).

### 6.5 Queue and the message list

Messages may be created on any thread; they are put in a thread-safe queue and moved by
the main thread (§3.1 step 1; on the server by the command-line update; at a crash by the
crash handler). The **message list** keeps the last **300** messages (oldest dropped);
it feeds `dumptofile`, the crash report ("last debug messages", newest first) and the
error lines attached to network error reports [hooks]. Help rows and prompt rows are not
in it.

### 6.6 Error catcher (content loading)

While a content package or content file loads (and in a few editor operations), an
*error catcher* is active: it collects every message with the error flag (logged and
thrown errors, §6.1) created meanwhile, on any thread. Ending the catcher restores the
console's open state to what it was when the catcher started — so errors during loading
do not leave the console open — while the messages stay in the log. Whether the package
is then refused, and what the menus show, is `content-packages.md` §6. Note that a
"safe" error in release builds and a warning are **not** caught (no error flag), so they
never refuse a package (derived).

### 6.7 What gets printed (overview)

The console is the original's only log: content-loading errors and warnings (XML,
missing files, unknown identifiers, with the package prefix), runtime errors and caught
exceptions (with stack traces), warnings, verbose diagnostics (`verboselogging`),
network events, mod/plugin messages, command echoes and command output. Each subsystem
spec names its own console messages; this spec only defines the channel.

## 7. Log file on disk

- Written only while setting `savedebugconsolelogs` **or** `verboselogging` is on
  (`settings.md`); the check is made per message when it is moved out of the queue, so
  messages from before the setting was turned on are not saved.
- Buffer: up to 800 unsaved messages. Reaching 800 during the per-frame update writes a
  file and clears the buffer. On normal exit and when a crash report is written, the
  remaining buffer is written (nothing is written for an empty buffer).
- Folder `ConsoleLogs`, **relative to the working directory**, i.e. inside the game
  install. Created when missing; failing that → error, nothing written (buffer kept).
- File name: `DebugConsoleLog_Client_` (server: `DebugConsoleLog_Server_`) + short date
  + `_` + short time, with the characters `" < > | : * ? \ /` and control characters
  removed; with invariant globalization that is `MMddyyyy_HHmm`, e.g.
  `DebugConsoleLog_Client_12202026_1530.txt` (derived). If that file exists: ` (2)`,
  ` (3)`, … before `.txt`.
- Content: one line per message: `[` + timestamp (§1) + `] ` + text; multi-line texts
  (stack traces) are written as they are; rich-text colour tags are kept; no colours,
  no flags. Help rows are absent.
- Write failure → the buffer is cleared and an error is thrown (which itself lands in the
  next buffer).
- No rotation by size or age and no cleanup of old files.

## 8. Cheats

- `enablecheats` (client, relayed online): sets the cheats flag; disables achievements
  for the rest of the process; in a campaign marks the campaign as cheated; prints two
  red lines, `console-cheats-enabled` and `console-achievements-off` (§11.1).
- A campaign save stores `cheatsenabled="true"` on its campaign element once cheated;
  loading such a save turns cheats on (and achievements off, with a message box /
  server message). `crates/abyssal/src/view/cheating.rs`.
- Online, the server sends the flag to clients (together with a plant-growth debug
  multiplier); a client seeing it turn on shows a message box with text keys
  `CheatsEnabledTitle` / `CheatsEnabledDescription` (Abyssal: a line in the chat). What achievements
  have to do with it: `achievements.md` §1.
- **Reset on leaving** (release builds): when the game screen is left during a sub editor
  test-mode game, and when the sub editor is left, these debug states are reset: debug
  draw off, lighting on, interaction debug draw off, water and fire editing off, enemy
  and crew AI enabled. LOS, HUD toggles and the cheats flag are **not** reset (derived).
- Which commands are cheats: column "Cheat" in §10.

## 9. Key → command bindings

- Config element `<debugconsolemapping>` in `config_player.xml` holds children
  `<Keybind key="…" command="…"/>` (any element name is accepted when reading). `key` is
  parsed with `key-bindings.md` §5.3 with "no mouse button" as the fall-back; entries
  whose key ends up as "no mouse button", or with an empty command, are skipped. A later
  entry for the same key replaces an earlier one. Saved back in the same form with the
  key's written name.
- While the console is closed and no text input has focus, each binding whose key was
  hit this frame runs its command line (§5; it is echoed like typed input). Bindings fire
  on every screen, together with any game action bound to the same key.
- `bindkey <key> <command>`: key = keyboard key name (ignoring case) else mouse button
  name (ignoring case); neither → error. The command is **one** argument (quote it).
  Prints a green confirmation; warns when a game action already uses that keyboard key
  (both will fire). `unbindkey <key>` removes it. `savebinds` asks for confirmation
  (`y`, §4.7) and then saves the whole config; without it bindings last for the
  session only.

## 10. Command reference (1.15.40.0 release build)

Columns: **Cheat** ✓ = gated by §5.2 step 5. **Scope** = when Abyssal needs it:
**P4** = now (sub view / test mode), **P5** = levels, campaign, events, AI, saves,
**P6** = multiplayer/server, **P7** = code mods, **P8** = editors and extras,
**—** = not planned (Steam/analytics/dev tooling; see §18 decision 6). Commands that exist
only in debug builds of the original are listed separately in §10.11 and are **not** in
the shipped game. "Toggle" = flips a state and prints its new state (Yellow unless noted);
commands marked "[on/off]" accept an optional `true`/`false` instead of flipping. Optional
arguments in `[]`.

### 10.1 Console, settings and meta

| Command (aliases) | Arguments | Cheat | What it does | Touches | Scope |
|---|---|---|---|---|---|
| `help` | [command] | | §4.6 | this spec | P4 |
| `enablecheats` | | | §8 | this spec | P4 |
| `verboselogging` | | | toggles the `verboselogging` setting in memory (not saved); prints the new state (`console-toggle`, white, §11.1) | `settings.md`, §6.1, §7 | P4 |
| `dumptofile` | [file name…] | | writes the text of every message in the message list (§6.5) to the file (default `consoleOutput.txt`), relative to the working directory | §6.5 | P4 (own folder, §18) |
| `bindkey` / `unbindkey` / `savebinds` | key, command / key / — | | §9 | `key-bindings.md`, `settings.md` | P4 |
| `pause` | | | §3.6 | `game-loop.md` §1.4 | P4 |
| `gameversion` (`version`) | | | prints the full version text | — | P4 |
| `messagebox` (`guimessagebox`) | [header] [text] [`default`/`ingame`] | | shows a message box of that type | `gui-layout.md` §10.10 | P4 |
| `listicons` | | | lists the icon-font glyphs | `ui-style.md` §2.6 | P4 |
| `fpscounter` | | | toggles the FPS counter (its message wrongly reports the debug-draw state) | renderer | P4 |
| `showperf` | | | toggles performance statistics | renderer | P4 |
| `listtasks`, `listcoroutines` | | | lists running async tasks / coroutines | core | P4 (own equivalents) |
| `copyitemnames` | | | copies every item prefab name to the clipboard, one per line | prefabs | P4 |
| `mainmenu` (`menu`) | | | ends the session, removes all characters, goes to the main menu | screens | P4 |
| `game` | | | switches to the game screen (warns when coming from the sub editor) | screens | P8 |
| `quickstart` | | | starts a single-player sandbox round | game session | P5 |
| `resetgameanalyticsconsent` | | | resets the analytics consent | — | — |

### 10.2 Spawning and prefabs

| Command (aliases) | Arguments | Cheat | What it does | Touches | Scope |
|---|---|---|---|---|---|
| `spawnitem` | item, [place], [amount], [condition %], [quality] | ✓ | §10.12.1 | `inventory.md`, `game-loop.md` §3.7, `map-entity-prefabs.md` | P4 |
| `give` (`giveitem`) | item, [amount], [condition %], [quality] | ✓ | needs a controlled character (else error `console-no-controlled-character`); same as `spawnitem <item> inventory …`; no item → error `console-give-no-item` (§11.1) | as above | P4 |
| `spawn` (`spawncharacter`) | species or job, [`near`/`inside`/`outside`/`cursor`], [team], [add to crew], [name] | ✓ | spawns a creature or a human (with job items) through the spawn queue; rules in `character-info.md` §10.5 | `character-info.md`, `spec-character-bodies` | P4 |
| `spawnnpc` | NPC set or `any`, NPC id, [place], [team], [add to crew] | ✓ | spawns a preconfigured outpost NPC with its items | NPC sets | P5 |
| `items` (`itemlist`) | | | lists item prefabs (`console-prefab-entry`, §11.1), cyan for vanilla, purple for mods, between `***` lines | prefabs | P4 |
| `itemassemblies` | | | the same for item assemblies | prefabs | P5 |
| `spawnsub` | sub name, [is thalamus] | ✓ | spawns a saved submarine at the cursor | `submarine-format.md` | P5 |
| `startitems` (`startitemset`) | set id | | changes the default start item set for non-campaign rounds | `initial-supplies.md` | P5 |
| `autoitemplacerdebug` (`outfitdebug`) | | | toggles the item placer's per-round log (white) | `initial-supplies.md` | P5 |
| `showitemxml` | item | | prints the item's (variant-resolved) XML and copies it | `map-entity-prefabs.md` | P4 |
| `showsolditems` | [filter], [stores], [sold only], [limit], [hide overrides] | | lists items and their shop settings | store data | P5 |

### 10.3 Characters and health

| Command (aliases) | Arguments | Cheat | What it does | Touches | Scope |
|---|---|---|---|---|---|
| `heal` | [character/`/me`/`/crew`] [`all`] | ✓ | §10.12.3 | `character-health.md` | P4 |
| `healme` | [`all`] | ✓ | `heal` on the controlled character | `character-health.md` | P4 |
| `revive` | [character] | ✓ | brings the character back to life (default: controlled); online gives control back to its client | `character-health.md` | P4 |
| `kill` | [character] | ✓ | kills it (cause unknown); default controlled | `character-health.md` | P4 |
| `killall` | | ✓ | kills every character, printing `console-killed` (§11.1) per character | `character-health.md` | P4 |
| `killmonsters` | | ✓ | every enemy-AI character that is not a pet gets its damage set to 200 (bleeding and burns 0); ballast flora and wreck AI are killed | `character-health.md`, `ai-enemy.md` | P4 (characters), P5 (flora, wrecks) |
| `godmode` | [character/`/me`/`/crew`] [remove afflictions] | ✓ | toggles god mode (no health changes, `character-health.md`); with `/crew` all follow the first character's new state; `true` second arg removes all afflictions first; prints `console-godmode-on` (LimeGreen) / `console-godmode-off` (Gray) per character (§11.1) | `character-health.md` | P4 |
| `giveaffliction` | affliction, strength, [character], [limb type], [relative] | ✓ | §10.12.4 | `afflictions.md`, `character-health.md` | P4 |
| `severlimb` | character, limb type, limb type | ✓ | severs the unsevered joint between the two limbs, with hints (errors for every missing piece) | `ragdoll.md` §9.5, `prosthetics.md` | P4 |
| `makenugget` | character | ✓ | runs `severlimb` for both elbows and both knees | `prosthetics.md` | P4 |
| `listsuitabletreatments` | [character] | ✓ | lists treatment items by suitability, coloured red→white→green | `medical-treatment.md` | P4 |
| `ragdoll` | [character] | ✓ | toggles forced ragdoll | `ragdoll.md` | P4 |
| `freeze` | | ✓ | toggles the frozen flag of the controlled character's ragdoll | `ragdoll.md` | P4 |
| `teleport` (`teleportcharacter`) | [character/`/me`/`/crew`] [location] | ✓ | §10.12.5 | `ragdoll.md` (teleport) | P4 |
| `control` | character | ✓ | single player: take control of the character (remote players excluded); online relayed | `camera.md` §9, `interaction.md` | P4 |
| `despawnnow` | [character] | ✓ | despawns a dead character now; no argument: all dead characters | character removal | P4 |
| `setskill` | `all` or skill, `max` or level, [character] | ✓ | sets skill levels of a character with a job (`max` = 100); green confirmation; red on bad input | `character-info.md` | P4 |
| `givetalent` | talent, [character] | ✓ | gives a talent | talents | P5 |
| `unlocktalents` | [`all`/job], [character] | ✓ | gives all talents of a job tree | talents | P5 |
| `giveexperience` | amount, [character] | ✓ | adds experience | `character-info.md` | P5 |
| `setsalary` | 0–100, character or `default` | ✓ (client) | sets a salary percentage (relayed) | campaign | P5 |
| `head` | head id, [hair], [beard], [moustache], [face attachment] | ✓ | reloads the controlled character's head and attachments | `character-rendering.md` | P4 |
| `reloadwearables` / `loadwearable` | [character] / variant | ✓ | reloads limb and clothing sprites / forces a wearable variant | `character-rendering.md` | P8 |
| `limbscale`, `jointscale`, `ragdollscale`, `recreateragdoll`, `resetragdoll`, `loadanimation` | value / [character] / animation | ✓ | ragdoll/animation tuning on the live character (not saved) | `ragdoll.md`, `animation.md` | P8 |
| `setclientcharacter` | client, character | | server: gives a client control of a character | networking | P6 |

### 10.4 Submarine, hulls and items

| Command (aliases) | Arguments | Cheat | What it does | Touches | Scope |
|---|---|---|---|---|---|
| `fixitems` | | ✓ | every item except genetic material: condition = max condition | `repair.md` | P4 |
| `fixhulls` (`fixwalls`) | | ✓ | every section of every wall repaired (`wall-damage.md` §4.5) | `wall-damage.md` | P4 |
| `cleanhulls` | | ✓ | removes dirt and paint from every hull section | `decals.md` | P4 |
| `power` | | ✓ | the first item with a reactor powers up immediately | `reactor.md` | P4 |
| `oxygen` (`air`) | | ✓ | every hull's oxygen = 100 % | `pumps-vents-oxygen.md`, `hull-water.md` | P4 |
| `water` (`editwater`) | | ✓ | toggles water editing: hold primary to add, secondary to remove water in the hull under the cursor (`Water editing on/off`, white) | `hull-water.md` | P4 |
| `fire` (`editfire`) | | ✓ | toggles fire editing: primary click starts fires (`fire.md` §3.2 table) (`Fire spawning on/off`, white) | `fire.md` | P4 |
| `explosion` | [range 500] [force 10] [damage 50] [structure 20] [item 100] [EMP 0] [ballast flora 50] | ✓ | explosion at the cursor, built in code (`attacks-and-explosions.md` §7, legacy constructor): `damage` becomes one **`internaldamage`** affliction of that strength (none when ≤ 0), applied to every limb in range × its distance factor and **not divided by the limb count** (a code-built affliction does not divide); no bleeding, burn or stun; sever probability 1; no attacker and no damage source; an argument that does not parse becomes **0** (derived) | `attacks-and-explosions.md` | P4 |
| `lock` | | ✓ | toggles horizontal lock and sets vertical lock to the same value | `physics.md` (debug locks) | P4 |
| `lockx` / `locky` | | ✓ | toggle horizontal / vertical lock of the main sub | `physics.md` | P4 |
| `godmode_mainsub` | | ✓ | toggles main-sub god mode (no wall damage) | `wall-damage.md` | P4 |
| `teleportsub` | [`start`/`end`/`endoutpost`/`cursor`] [sub name_team] | ✓ | moves the main (or named dynamic) sub to the cursor or level start/end; `endoutpost` docks | `physics.md`, `docking-port.md` | P4 (`cursor`), P5 |
| `maxupgrades` | [category] [prefab] | ✓ | maxes all or one upgrade | `upgrades.md` | P5 |
| `flipx` | | ✓ | mirrors the main sub horizontally | `submarine-format.md` | P5 |
| Sub editor tools: `color` (`colour`, ✓), `alpha` (✓), `resetall`, `resetentitiesbyidentifier`, `resetselected`, `setentityproperties`, `multiplylights`, `autohull`, `togglegrid`, `clearentities` (✓), `converttowreck`, `editsubs` (`subeditor`, ✓) | various | see names | editor operations; `setentityproperties` in game edits the item the controlled character has selected; `editsubs` opens the editor (optionally with a file or the in-game sub; a file argument is loaded with the plain submarine loader **before** the editor is entered, not through the editor's load procedure); `converttowreck` (editor only; errors without a main sub or before the sub has been saved) loads the converted sub through the editor's load procedure (`sub-editor/05-sub-info-and-load.md` §14); `autohull` (editor only, else ignored) asks two literal prompts (§4.7): with existing hulls or gaps first a delete warning whose answer is **ignored** (any answer leads on), then the curved-walls warning, which runs only on the exact answer `y` (lower-cased) (`sub-editor/04-hulls-gaps-waypoints.md` §6.1) | — | P8 |
| `settainted` | true/false | ✓ | marks hovered genetic material tainted | genetics | P5 |
| `ballastflora` | `infect [id]` / `growthwarp <n>` | ✓ | infects a random ballast pump of the main sub (several per sub allowed) / makes every flora grow on consecutive ticks for n branches | `ballast-flora.md` §3.4 | P5 |
| `growthdelay`, `growfaster`, `setplanthealthvisible` | value | ✓ | planter growth debugging (multiplier capped at 1000, synced online) | planters | P5 |
| `listlocations` (`locations`) | | | lists the teleport targets: loaded subs, caves, `mainsub`, `cursor` (cyan, between `***` lines) | §10.12.5 | P4 |
| `findentityids` | name | | prints `id: name` of matching map entities and characters, **as errors** (opens the console) | entity ids | P4 |
| `dumpids` | [count] [file] | | dumps the last entity ids | entity ids | P4 |
| `tags` (`taglist`, dedicated server only) | | | lists all tags in use | prefabs | P6 |

### 10.5 Camera, rendering and debug drawing

| Command (aliases) | Arguments | Cheat | What it does | Touches | Scope |
|---|---|---|---|---|---|
| `freecam` (`freecamera`) | | ✓ | `camera.md` §9.3 (no effect in the sub editor) | `camera.md` | P4 |
| `setfreecamspeed` | speed | | free-camera speed factor | `camera.md` §13 | P4 |
| `followsub` | | | toggles following the nearest sub | `camera.md` §13 | P4 |
| `shake` | | | camera shake 10 | `camera.md` §13 | P4 |
| `togglescreenshake` | | | toggles all screen shake | `camera.md` §13 | P4 |
| `los` | [on/off] | ✓ | line of sight on/off | `world-rendering.md` | P4 |
| `lighting` (`lights`) | [on/off] | ✓ | lighting on/off | `world-rendering.md` | P4 |
| `loslightingfreecam` | | ✓ | runs `los`, `lighting`, `freecam` | — | P4 |
| `ambientlight` | colour… [`add`] or `restore` | ✓ | sets (or adds to) the level ambient light (no level: the light manager's) and every hull's ambient light, remembering the originals; `restore` restores hulls. Its two confirmation texts are swapped (adding prints "Set…") | `world-rendering.md` | P4 |
| `debugdraw` | [on/off] | ✓ | global debug drawing (bodies, hulls, AI, waypoints, …) | many | P4 |
| `debugdrawlos` | [on/off] | ✓ | LOS debug drawing | `world-rendering.md` | P4 |
| `debugwiring` | [on/off] | ✓ | wiring debug mode | `wiring.md` | P4 |
| `interactdebugdraw` (`debugdrawinteract`) | | ✓ | draws interaction ranges | `interaction.md` | P4 |
| `hudlayoutdebugdraw` (`debugdrawhudlayout`) | | | draws HUD layout areas | `character-hud.md` | P4 |
| `debugdrawlocalization` | [on/off] | | draws texts not fetched from text files in magenta | `texts.md` | P4 |
| `devmode` | [on/off] | ✓ | dev mode; on: lighting and LOS off; off: both on, LOS alpha 1 | `world-rendering.md` | P4 |
| `togglehud` (`hud`) | | | hides/shows the HUD **and** flips mouse cursor visibility | `character-hud.md`, `inventory-hud.md` | P4 |
| `toggleupperhud` | | | hides chat box and crew list | crew HUD | P5 |
| `toggleitemhighlights` | | | item highlight effect on/off | `interaction.md` | P4 |
| `togglecharacternames` | | | names above characters on/off | `character-hud.md` | P4 |
| `aitargets` (`toggleaitargets`) | | ✓ | draws AI targets | `ai-core.md` | P5 |
| `debugai` | | ✓ | AI debug view; also sets dev mode, debug draw, lighting/LOS like `devmode` | `ai-core.md` | P5 |
| `netstats` | | | network statistics overlay | networking | P6 |
| `wikiimage_character`, `wikiimage_sub` | | | saves a transparent image of the character / main sub | renderer | — |

### 10.6 AI

| Command | Arguments | Cheat | What it does | Touches | Scope |
|---|---|---|---|---|---|
| `disablecrewai` / `enablecrewai` | | ✓ | crew AI off/on (`Crew AI disabled` red / `enabled` green) | `ai-human.md` | P5 |
| `disableenemyai` / `enableenemyai` | | ✓ | monster AI off/on | `ai-enemy.md` | P5 |
| `monstersignoreplayer`, `monstersignoresub`, `monstersrestoretargets`, `monstertargetingrestrictions` | none / none / none / [restriction names, comma separated, no spaces] | ✓ | toggle monster targeting restrictions; prints the new set (yellow) — exact rules in §10.12.6 | `ai-enemy.md` §6.2 | P5 |
| `botcount`, `botspawnmode` | count / `fill`/`normal` | | multiplayer bot settings | server | P6 |

### 10.7 Levels, events and campaign

| Command (aliases) | Arguments | Cheat | What it does | Scope |
|---|---|---|---|---|
| `showseed` (`showlevelseed`) | | | prints map seed (server), level seed, generation params, adjacent location types, mirrored, size, min path width, outpost params | P5 |
| `eventmanager` | | ✓ | toggles random events | P5 |
| `triggerevent` / `debugevent` | event id | ✓ | starts an event / prints its debug state | P5 |
| `skipeventcooldown` | | ✓ | skips the event cooldown, spawns pending monsters | P5 |
| `unlockmission` | id or tag | ✓ | unlocks a mission in an adjacent level | P5 |
| `setcampaignmetadata` / `getcampaignmetadata` | key [value] | ✓ / | campaign metadata | P5 |
| `campaigninfo` (`campaignstatus`), `campaigndestination` (`setcampaigndestination`) | [index] | | campaign state / destination | P5 |
| `money`, `showmoney` | amount [character] | ✓ | wallet changes / listing | P5 |
| `showreputation`, `setlocationreputation`, `setreputation` | [faction] value | ✓ (setters) | reputation | P5 |
| `togglecampaignteleport` | | ✓ | map double-click teleport | P5 |
| `setdifficulty` (`forcedifficulty`) | [0–100] | ✓ | forces level difficulty (empty = off) | P5 |
| `fastforward` | seconds | | runs the world faster for that long | P5 |
| `fastforwardmap` | steps | | advances the campaign map | P5 |
| `forcewreck`, `forcebeaconstation` (`forcebeacon`) | name [thalamus mode] | ✓ | forces a wreck / beacon in generated levels | P5 |
| `triggertraitorevent`, `traitorlist` | [event] | | traitor events (server) | P6 |
| `difficulty` (`leveldifficulty`) | 0–100 | | lobby level difficulty (server) | P6 |
| `respawnnow` | | | forces a respawn (server) | P6 |
| `readycheck` | | | starts a ready check | P6 |
| `editparticles`, `editlevels`, `editsprites`, `editevents`, `editcharacters` (+ `…editor` aliases) | | | open the editors | P8 |
| `showmonsters` / `hidemonsters` | | ✓ | character-editor monster unlock state (saved) | P8 |
| `eventstats` | | | prints event statistics | P5 |

### 10.8 Multiplayer and server administration [phase 6]

Client-visible: `kick`, `kickid`, `ban`, `banid`, `banaddress` (`banip`), `unban`,
`unbanaddress` (`unbanip`), `mute`, `unmute`, `clientlist`, `say`, `msg`,
`setmaxplayers` (`maxplayers`), `setpassword` (`password`), `giveperm`, `revokeperm`,
`giverank`, `givecommandperm`, `revokecommandperm`, `showperm`, `showkarma`,
`togglekarma`, `resetkarma`, `setkarma`, `togglekarmatestmode`, `killdisconnectedtimer`,
`autorestart`, `autorestartinterval`, `autorestarttimer`, `startwhenclientsready`,
`debugjobassignment`, `togglespoofeventmanagerid`, `steamnetdebug`, `startdedicatedserver`
and `editserversettings` (Windows builds only). Ban durations accept units `d`, `h`, `m`,
`s` combined (`1d12h`), decimal `.` or `,`, or a plain `0` for permanent; a bare number
without a unit is invalid.

Dedicated server only: `restart` (`reset`), `exit` (`quit`, `close`), `servername`,
`servermsg`, `seed` (`levelseed`), `randomizeseed`, `gamemode`, `mission`, `sub`
(`submarine`), `shuttle`, `start` (`startgame`, `startround`), `end` (`endgame`,
`endround`), `entitydata`, `sendchatmessage`, `tags` (`taglist`).

### 10.9 Content, localization and tooling

`reloadcontentfile` (✓), `reloadpackage`, `reloadcorepackage`, `ingamemodswap`,
`calculatehashes` (P4: `content-hash.md`), `checkcrafting`, `analyzeitem`,
`checkcraftingexploits`, `adjustprice`, `deconstructvalue` (P5: `fabricators.md`),
`checkmissingloca`, `checkduplicateloca`, `comparelocafiles`, `dumptexts`, `loadtexts`,
`updatetextfile`, `dumpentitytexts`, `dumpeventtexts`, `itemcomponentdocumentation`,
`spreadsheetexport` (—: translation and data tooling that writes into the install),
`simulatedlatency`, `simulatedloss`, `simulatedduplicateschance`,
`startlocalmptestsession` (P6 testing), `showunloadingplugins` (P7).

### 10.10 Steam and platform

`listcloudfiles`, `removefromcloud`, `steamtimelinetest`, `setsteamtimelinegamemode`
(✓) — scope —.

### 10.11 Debug-build-only commands (not in the shipped game)

Shared: `crash`, `listeditableproperties`, `removecharacter`, `replaceitem`,
`waterphysicsparams`, `testmaps`, `testmap`, `testlevels`, `testlevel`, `startgchelper`,
`gcprint`, `gccollect`, `debugvoip`, `simulatedlongloadingtime`,
`resetcharacternetstate`, `storeinfo`. Client: `togglesimplecharacterphysics`,
`gchelper`, `listachievements`, `unlockachievement`, `resetachievement`, `deathprompt`,
`listspamfilters`, `setplanthealth`, `showballastflorasprite`, `printreceivertransfers`,
`spamchatmessages`, `getprefabinfo`, `copycharacterinfotoclipboard`, `spawnallitems`,
`camerasettings` (so the `camera.md` §13 row is debug-only), `waterparams`,
`generatelevels`, `listcontainertags`, `refreshrect`, `flip`, `mirror`, `forcetimeout`,
`bumpitem`, `playovervc`, `checkduplicates`, `writetocsv` (`xmltocsv`), `csvtoxml`,
`printproperties`, `getproperties`, `multiclienttestmode`, `setcurrentlocationtype`,
`sendrawpacket`. Server: `printsendertransfers`, `forcelocationtypechange`, `eventdata`,
`spamchatmessages`, `multiclienttestmode`, `spamevents`, `stallfiletransfers`.
(Derived from the reference's build conditions; a running-game check is §17.4.)

Also, the client registers command names without help text whose only purpose is to be
granted as permissions (`control`, `los`, `lighting`, `ambientlight`, `debugdraw`, …,
`loslightingfreecam`); they are the same entries as in §10.5 with client bodies.

### 10.12 Details of P4 commands

#### 10.12.1 `spawnitem`

1. No argument → nothing. The item = a prefab whose display name, original name or alias
   equals the first argument ignoring case (several: prefer not hidden in menus, then a
   non-variant), else the prefab with that identifier. If the name matches a non-item
   map entity first, the result is "not found" (derived). Not found → error
   `console-item-not-found`, plus
   `console-item-did-you-mean` when some item name starts with the argument (and
   `console-item-quote-hint` if that name contains a space) (§11.1).
2. **Place**: the first argument (any position, including the first) that is exactly
   one of `cursor`, `inventory`, `cargo`, or a name of a character that has an
   inventory (server: also a client name). Keywords are case-sensitive. `random` is not
   such a keyword: it is ignored and the numeric arguments after it are not read
   (derived).
3. When a place was found, the next three arguments after it are: amount (integer,
   capped at 100; unparsable → 1; ≤ 0 → nothing spawns), condition percent (unparsable
   → 100; clamped to 0–100 when applied), quality name `normal`/`good`/`excellent`/
   `masterwork` (ignoring case; else normal).
4. Target: `cursor` → the cursor's world position; `inventory` → the controlled
   character's inventory; `cargo` → a random cargo spawn point of the main sub (none →
   world origin); a character name → that character's inventory (looked up from the
   **second** argument with §4.8). With no place, a missing inventory or a zero position
   → a random human spawn point of the main sub (none → world origin).
5. For each of the amount: position spawns go through the spawn queue (`game-loop.md`
   §3.7) with the condition and quality, in the sub of the hull under the point (position
   made relative to that sub); inventory spawns are queued into the inventory, put in the
   first allowed slots, then get condition and quality, and any wifi component takes the
   holder's team. Without a spawner (menus) items are created directly.
6. Success prints nothing.

#### 10.12.2 `spawn`

As `character-info.md` §10.5. Placement keywords (ignoring case): `inside` (human spawn
point of the main sub for the job, else any), `outside` (enemy spawn point), `near`/
`close` (the outside waypoint nearest to the camera centre that is not in a hull),
`cursor`; anything else or missing → random human (humans) or enemy (creatures) spawn
point. Team: 0–3 or a team name (ignoring case), else error. Add-to-crew: `true`/`false`
(default: humans yes), else error and default. Name: humans only, names longer than 32
characters are cut to 32. Unknown species: nothing.

#### 10.12.3 `heal`

Sets all damage, bleeding and burns to 0, oxygen to 100, blood loss to 0, removes stun;
with `all` also removes every affliction. Prints yellow `console-healed` or
`console-healed-all` (§11.1), the name marked with `console-character-you` when it is the
controlled character.

#### 10.12.4 `giveaffliction`

Fewer than 2 arguments → error (only when exactly 1: "must give a strength"). Affliction
by identifier, else by display name ignoring case; strength must parse. Character: the
controlled one with 2 arguments, else §4.8 on arguments 3…. Limb: argument 4 matched to a
limb type name ignoring case (else the main limb). Argument 5 `true`: strength ×= max
vitality / the affliction's max strength. Applied to that limb.

#### 10.12.5 `teleport`

Game screen only (else a yellow message). Default target = controlled character,
default position = cursor. With one argument that is a location name (ignoring case) it
is the location; otherwise the character is looked up from the arguments (§4.8, `/me`,
`/crew` for all crew) and, with two or more arguments, the last argument is the location
unless it is the character's name or an integer. Locations: `cursor`, `mainsub`, a
loaded sub's name, a cave `<name>_<n>` (`listlocations`); unknown → error. The character
is teleported and its body woken up; no character → yellow "Invalid arguments".

#### 10.12.6 Monster targeting restrictions

One global restriction set for all monsters, a set of flags with three names (the data
names the original's `getValidArgs` offers for completion): `None` (empty set),
`PlayerCharacters` (bit 1: monsters skip player-controlled characters and items whose root
inventory owner is one, `ai-enemy.md` §6.2) and `PlayerSubmarines` (bit 2: they skip
anything in a player submarine). It starts empty, is not saved, is **not** reset between
rounds or by turning cheats off; every enemy AI notices a change in its next decision update
and re-targets at once (`ai-enemy.md` §3 step 9).

All four commands go through one **toggle** with an argument set A:

- A empty (`None`) → the set becomes empty;
- otherwise, if the current set already contains **every** flag of A → those flags are
  removed; else → they are added (so a partly set A is completed, not inverted).

Then, always, one Yellow message with the new set (`console-monster-restrictions`, §11.1).
The set is written the way the original formats it: `None`, `PlayerCharacters`,
`PlayerSubmarines` or `PlayerCharacters, PlayerSubmarines` (comma and space, this order);
a set with unknown bits is written as its plain number (see below).

- `monstersignoreplayer` → toggle `PlayerCharacters`; `monstersignoresub` → toggle
  `PlayerSubmarines`; `monstersrestoretargets` → toggle `None` (clears). Arguments are
  ignored.
- `monstertargetingrestrictions` without arguments → toggles the **current** set, which
  clears it whenever it is not empty (despite the help text, it does not just print it).
- `monstertargetingrestrictions <arg>`: only the first token is read (extra tokens are
  ignored). It is parsed as a .NET flags-enum string (.NET 8 rules):
  - a token starting with a digit, `+` or `-` is a number: its bits are used as they are
    (`3` = both; unknown bits are accepted and kept in the set, which is then written as
    a plain number, e.g. `4` → `4`, then `monstersignoreplayer` → `5`; unknown bits have no
    effect on targeting);
  - otherwise a comma-separated list of names, each trimmed and matched ignoring case
    (`playercharacters,PLAYERSUBMARINES` is valid, `None` adds nothing); an unknown name,
    an empty piece or a trailing comma fails;
  - because tokens split at spaces (§4.4), `PlayerCharacters, PlayerSubmarines` reads only
    `PlayerCharacters,` and fails (quote it to use spaces);
  - failure → a Red message naming the token (`console-monster-restrictions-bad`, §11.1),
    nothing changes and no set line follows.
- Example: empty set; `monstersignoreplayer` → `PlayerCharacters`;
  `monstertargetingrestrictions playersubmarines,playercharacters` (not every flag set)
  → `PlayerCharacters, PlayerSubmarines`; the same again → `None`;
  `monstersignoresub` → `PlayerSubmarines`; `monstertargetingrestrictions` (no argument)
  → `None`.

## 11. Localization

- From the install (text keys): `DebugConsoleHelpText` (title line), `editor.copytoclipboard`
  (copy option), `Error` (error message box title), `CheatsEnabledTitle`,
  `CheatsEnabledDescription` (multiplayer). All languages ship the first one (the
  Russian text also names F3 and `help`).
- Everything else is hard-coded English in the original: command names, help texts,
  echo, all command output, all error and warning texts (including content-loading
  errors of every subsystem), the cheat messages, `Server command:`, prompts. Changing
  the game language does not change them.
- Fonts: rows use `SmallFont` and the default font of the active language (`ui-style.md`
  §2.2), so non-Latin text in messages renders with the language's font; the fall-back
  rules of `ui-style.md` §2.4 apply per string.

### 11.1 Output lines: text key or literal

Checked against the reference for every command in P4 scope and the console core: **no
short status or error line is a text key.** The only text keys are the five above (plus
`close`, used by `listicons`' test message box). Every line below is a hard-coded English
literal in the original's code, so Abyssal **does not copy it** (AGENTS.md §2.2): it uses
its own wording, as a Fluent message in `i18n/<lang>/console.ftl`, in every supported
language (AGENTS.md §6; machine drafts marked `# review`). What must match the original is
the **meaning, the arguments, the kind and the colour** given here, not the words. The
English wording in the table is Abyssal's own proposal; implementers may refine it.

Rules for every line:

- Format arguments (names, identifiers, the typed line) are inserted unchanged, without
  Fluent's bidi isolation marks (the console shows raw text).
- Lines sent to a remote client (phase 6) are formatted in the sending side's language;
  the wire carries plain text (§5.4), as in the original.
- Punctuation-only lines (the `***************` separators of `items`/`listlocations`),
  the `[<name>] ` prefixes (§6.3), stack traces, `>>` before a question (§4.7) and the
  debug-only `^C`/`^D`/`^Z` echo are formats, not texts; they stay as described.
- Commands registered for later phases follow the same rule: each output line of the
  original is a literal (checked for the whole file: no command output goes through text
  keys) and gets an Abyssal key when the command is implemented.
- A toggle line is one message `console-toggle` with the feature's name (its own key
  `console-feature-*`) and the new state, so each feature name is translated once.

| Key (Abyssal) | Where (§) | When | Arguments | Kind / colour | Original | Abyssal wording (en) |
|---|---|---|---|---|---|---|
| `console-no-tokens` | §5.2 step 2 | the line splits into no tokens | `$line` | thrown error | literal | `Nothing to run in "{ $line }".` |
| `console-unknown-command` | §5.2 step 4 | no command by that name | `$name` (first token as typed) | thrown error | literal | `Unknown command "{ $name }". Type help for the list.` |
| `console-help-unknown` | §4.6 | `help <name>` names no command | `$name` | message, Red | literal | `No command called "{ $name }".` |
| `console-cheat-required` | §5.2 step 5 | cheat command with cheats off | `$command` (primary name) | message, Red | literal | `"{ $command }" is a cheat command. Turn cheats on first with enablecheats.` |
| `console-cheat-achievements` | §5.2 step 5 (second line) | same | — | message, Red | literal | `Turning cheats on disables achievements until the game is restarted.` |
| `console-cheats-enabled` | §8 | `enablecheats` | — | message, Red | literal | `Cheat commands are on.` |
| `console-achievements-off` | §8 (second line) | `enablecheats` | — | message, Red | literal | `Achievements are off for the rest of this session.` |
| `console-not-permitted` | §5.3 [P6] | client lacks permission | `$name` | thrown error | literal | `You don't have permission to use "{ $name }".` |
| `console-sent-to-server` | §5.3, §6.1 [P6] | line relayed to the server | `$line` | message, Cyan | literal | `Sent to the server: { $line }` |
| `console-warning` | §6.1 | every warning | `$text` | warning, Yellow | literal (`WARNING: ` prefix) | `Warning: { $text }` |
| `console-inner-exception` | §6.2 step 2 | error with a cause chain | `$text` (innermost cause) | part of a thrown error | literal | `Caused by: { $text }` |
| `console-no-matching-character` | §4.8 step 3 | no character matches | — | message, Red | literal | `No character matches.` |
| `console-several-characters` | §4.8 step 5 | several matches, no index | `$max` (count − 1) | message, LightGray | literal | `Several characters match. Add an index from 0 to { $max } to pick one.` |
| `console-character-index-range` | §4.8 step 5 | index out of range | `$max` | thrown error | literal | `Index out of range. Use 0 to { $max }.` |
| `console-character-you` | §10.12.3 | name of the controlled character in `heal` output | `$name` | — | literal (` (you)`) | `{ $name } (you)` |
| `console-no-controlled-character` | §10.2 `give` | nobody is controlled | — | thrown error | literal | `You aren't controlling a character.` |
| `console-give-no-item` | §10.2 `give` | no item argument | — | thrown error | literal | `Name the item to give.` |
| `console-item-not-found` | §10.12.1 step 1 | unknown item | `$item` | thrown error (with the two suffixes below) | literal | `There is no item "{ $item }".` |
| `console-item-did-you-mean` | §10.12.1 step 1 | suffix: an item name starts with the argument | `$name` | appended after a space | literal | `Maybe "{ $name }"?` |
| `console-item-quote-hint` | §10.12.1 step 1 | suffix: that name has a space | `$name` | appended after a space | literal | `Put names with spaces in quotes: spawnitem "{ $name }"` |
| `console-item-spawn-failed` | §5.2 | the item helper failed unexpectedly | `$args` (arguments joined by spaces) | thrown error with the cause | literal | `Spawning an item failed (arguments: { $args }).` |
| `console-spawn-bad-team` | §10.12.2 | team argument not a team | `$value` | thrown error | literal | `"{ $value }" is not a team.` |
| `console-spawn-bad-crew-flag` | §10.12.2 | add-to-crew not `true`/`false` | `$value`, `$default` | thrown error | literal | `Could not read "{ $value }" as add-to-crew; using { $default }.` |
| `console-teleport-not-in-round` | §10.12.5 | not on the game screen | — | message, Yellow | literal | `Teleporting works only during a round.` |
| `console-teleport-unknown-location` | §10.12.5 | unknown location | `$location` | thrown error | literal | `Unknown teleport location "{ $location }".` |
| `console-teleport-no-character` | §10.12.5 | no character to move | — | message, Yellow | literal | `Nothing to teleport; check the arguments.` |
| `console-godmode-on` / `console-godmode-off` | §10.3 `godmode` | per affected character | `$name` | message, LimeGreen / Gray | literal | `God mode on for { $name }` / `God mode off for { $name }` |
| `console-affliction-no-strength` | §10.12.4 | exactly one argument | — | thrown error | literal | `Give a strength for the affliction.` |
| `console-affliction-unknown` | §10.12.4 | no such affliction | `$name` | thrown error | literal | `Unknown affliction "{ $name }".` |
| `console-affliction-bad-strength` | §10.12.4 | strength does not parse | `$value` | thrown error | literal | `"{ $value }" is not a valid strength.` |
| `console-healed` / `console-healed-all` | §10.12.3 | after healing | `$name` (with `console-character-you` when controlled) | message, Yellow | literal | `{ $name }: damage and common afflictions removed` / `{ $name }: every affliction removed` |
| `console-killed` | §10.3 `killall` | per character | `$name` (display name) | message, White | literal | `{ $name }: killed` |
| `console-freecam-on` / `console-freecam-off` | §10.5 `freecam` | entering / leaving | — | message, Yellow | literal | `Free camera on` / `Free camera off` |
| `console-freecam-lost-character` | §10.5 `freecam` | previous character dead or removed | — | message, Red | literal | `Can't return to the previous character: it is dead or gone.` |
| `console-pause-state` | §3.6 | `pause` in single player | `$paused` (`true`/`false`) | message, White | literal | `{ $paused -> [true] Game paused *[false] Game resumed }` |
| `console-pause-multiplayer` | §3.6 | `pause` online | — | message, White | literal | `The game can't be paused in multiplayer.` |
| `console-toggle` | toggles below | after the flip | `$feature`, `$on` (`true`/`false`) | see each toggle | literal (per-command sentences) | `{ $feature }: { $on -> [true] on *[false] off }` |
| `console-bind-missing` | §9 `bindkey` | key or command missing | — | thrown error | literal | `Give a key and a command.` |
| `console-bind-bad-key` | §9 `bindkey`/`unbindkey` | key name not recognised | `$key` | thrown error | literal | `"{ $key }" is not a key or mouse button.` |
| `console-bind-done` | §9 `bindkey` | bound | `$key`, `$command` | message, Green | literal | `{ $key } now runs "{ $command }".` |
| `console-bind-duplicate` | §9 `bindkey` | key already bound | `$key`, `$existing` | warning | literal | `{ $key } already runs "{ $existing }"; pressing it will run both.` |
| `console-unbind-missing` | §9 `unbindkey` | no key | — | thrown error | literal | `Give the key to unbind.` |
| `console-unbind-done` | §9 `unbindkey` | removed (also when the key had no binding) | — | message, Green | literal | `Key binding removed.` |
| `console-savebinds-question` | §9 `savebinds` | prompt (§4.7) | `$count` | question row, Cyan | literal | `Saving key bindings can make the game hard to control. Save { $count } binding(s)? Y/N` |
| `console-savebinds-aborted` | §9 `savebinds` | answer is not `y` | — | message, Red | literal | `Key bindings not saved.` |
| `console-monster-restrictions` | §10.12.6 | after every restriction command that did not fail | `$set` (formatted as in §10.12.6, not translated) | message, Yellow | literal | `Monster targeting restrictions: { $set }` |
| `console-monster-restrictions-bad` | §10.12.6 | the argument does not parse | `$value` (the first token) | message, Red | literal | `"{ $value }" is not a targeting restriction (use None, PlayerCharacters, PlayerSubmarines, comma separated).` |
| `console-prefab-entry` | §10.2 `items` | one line per prefab | `$name`, `$tags`, `$links` | message, Cyan / Purple | literal (`Links:` label) | `- { $name } ({ $tags }), links: { $links }` |

Toggles (`console-toggle`; feature key → English name; colour):

| Command | Feature key | Name (en) | Colour | State printed |
|---|---|---|---|---|
| `los` | `console-feature-los` | Line of sight | Yellow | new LOS state |
| `lighting` (`lights`) | `console-feature-lighting` | Lighting | Yellow | new lighting state |
| `debugdraw` | `console-feature-debugdraw` | Debug drawing | Yellow | new state |
| `debugdrawlos` | `console-feature-debugdrawlos` | Line-of-sight debug drawing | Yellow | new state |
| `debugwiring` | `console-feature-debugwiring` | Wiring debug mode | Yellow | new state |
| `devmode` | `console-feature-devmode` | Developer mode | Yellow | new state |
| `debugdrawlocalization` | `console-feature-debugdrawlocalization` | Text key debug drawing | Yellow | new state |
| `fpscounter` | `console-feature-fpscounter` | FPS counter | Yellow | the FPS counter's own state (the original reports `debugdraw`'s, §14; not reproduced, decision 3) |
| `showperf` | `console-feature-showperf` | Performance statistics | Yellow | new state |
| `hudlayoutdebugdraw` | `console-feature-hudlayoutdebugdraw` | HUD layout debug drawing | Yellow | new state |
| `interactdebugdraw` | `console-feature-interactdebugdraw` | Interaction debug drawing | Yellow | new state |
| `togglehud` (`hud`) | `console-feature-hud` | HUD | Yellow | HUD shown = on |
| `water` (`editwater`) | `console-feature-editwater` | Water editing | White | new state |
| `fire` (`editfire`) | `console-feature-editfire` | Fire placing | White | new state |
| `verboselogging` | `console-feature-verboselogging` | Verbose logging | White | new state |
| `godmode_mainsub` | `console-feature-godmode-mainsub` | Main submarine god mode | White | new state |

Commands in P4 scope that print nothing on success (checked): `spawnitem`, `give`,
`spawn`, `heal` aside from the line above, `revive`, `kill`, `killmonsters`, `ragdoll`,
`freeze`, `control`, `teleport` on success, `fixitems`, `fixhulls`, `power`, `oxygen`,
`explosion`, `dumptofile`, `copyitemnames`, `loslightingfreecam`. `gameversion` prints the
program's own version text (Abyssal: its `menu-version` message).

## 12. Sounds

Only UI sounds (`audio.md` §4, type → file via `<guisound>`):

| When | Sound |
|---|---|
| F3 opens or closes the console | `Select` |
| Escape closes it | `Select` |
| Close button clicked | `Select` (button default) |
| Input box focused by a click (not on F3 open) | `Select` (`gui-layout.md` §12) |
| Scroll bar drag starts; copy option chosen | `Select` |

An automatic opening on an error (§3.4) plays nothing. Commands make the sounds of the
systems they drive (an explosion, spawned items, …).

## 13. Abyssal mapping (non-normative)

- **Threading**: the window, input, history and completion are UI (main thread);
  command execution that touches the world must run on the simulation thread as a
  queued request (AGENTS.md §4), with output returned through a channel; completion
  lists (characters, prefabs) come from the latest snapshot or the registries. This needs
  an ADR when implemented.
- **Message source**: Abyssal reports content and runtime problems through `tracing`.
  The console needs a message sink fed by a `tracing` layer (and directly by the console
  API), mapping levels to §6.1 kinds; which levels open the console is §18 decision 4.
- **Files**: the original writes `ConsoleLogs/` and `dumptofile` output into the game
  install; Abyssal must not write there (AGENTS.md §5) and uses its own data folder
  (`docs/ARCHITECTURE.md` §6), same file name and line format.
- **Viewer debug keys** (`crates/abyssal/src/view/viewer.rs`, `HANDOFF.md`) and their
  console equivalents: L → `lights`; F/G (hold) → `editwater` (the original uses the
  primary/secondary mouse buttons while the mode is on); N → `fixwalls`; R → `editfire`
  (click); H → `spawn human cursor` + `control`; J → `spawn crawler cursor`; Q (dev) →
  `control <name>` / `freecam`; X → `explosion`; K/M/Y/U kits → `give <item> [amount]`;
  F6/F7 → `giveaffliction …`; F8 → `revive`; F5 (oxygen 20) → no exact equivalent
  (`giveaffliction` of the oxygen-low affliction is closest). No equivalent: C (chromatic
  aberration), V (LOS eye), E (door), O (all doors), B (wall damage at cursor). See §18
  decision 1.
- **Test mode**: Abyssal's submarine view corresponds to the original's sub editor test
  mode, so cheats are allowed there without `enablecheats` (§5.2 step 5).
- **Code mods** [P7]: the plugin/Lua console API (new message, throw error, add warning,
  register/deregister commands with flags, client-request callbacks) must forward into
  this console; modded commands appear in `help` and completion.

## 14. Edge cases

- A line consisting only of `""` splits into no tokens → error (§5.2 step 2).
- `admin …` is not echoed (legacy; there is no `admin` command, so it then fails with
  "not found").
- An empty line in the middle of multi-line input stops the remaining lines (§5.1).
- Up/Down history and Tab completion act on the input box even if a command line is
  queued; Enter executes the input text even when the box has no focus (§4.1).
- An error that opens the console does not focus the input box: typing goes nowhere until
  the box is clicked (F3 twice also works) (derived).
- `findentityids` prints its results as errors, so it opens the console and its lines
  would be caught by an error catcher.
- `fpscounter`'s message reports the debug-draw state, not the FPS counter's (bug kept
  for output parity only if §18 decision 3 says so).
- `ambientlight`: the "set"/"increased" confirmation texts are swapped.
- `spawnitem <item> random 5` spawns **one** item at a random spawn point (§10.12.1).
- Character names equal to a `spawnitem` keyword (a character named `cursor`) are
  shadowed by the keyword.
- The 300-message list and the 301-row window are independent: help rows push messages
  out of the window but not out of the list.
- Log file name collisions within one minute get ` (2)`, … suffixes; the timestamp in the
  name is the time of writing, not of the first message.
- `verboselogging` turned on mid-session starts saving logs from then on, even with
  `savedebugconsolelogs` off.

## 15. Worked examples

### 15.1 Typing `spawnitem revolver inventory` (sub view, controlling a human)

1. F3: console opens (Select sound), input focused, world paused.
2. (Optional completion.) Typing `spawni`, Tab → the only command name starting with
   `spawni` is `spawnitem`. Typing ` rev`, Tab → argument 1 of `spawnitem`, seed `rev`:
   the provider lists item display names first, then identifiers; prefix matches sorted
   by length (ties keep provider order) give `Revolver`, `revolver`, then longer ones
   (`revolverround`, quoted multi-word names…), then names merely containing `rev`. The
   first Tab shows `spawnitem Revolver`, a second Tab `spawnitem revolver`. Here the user
   types the line in full: `spawnitem revolver inventory`.
3. Enter: the line goes to the history; echoed in white; split into `spawnitem`,
   `revolver`, `inventory`.
4. Cheat gate: no network session and test mode → allowed.
5. `revolver` matches the item named Revolver (case-insensitive); place `inventory` at
   index 1; no more arguments → amount 1, condition 100 %, quality normal.
6. A spawn request for the controlled character's inventory is queued; the queue runs in
   the world update, which is paused while the console is open, so the revolver appears
   in the first allowed free slot right after the console is closed (derived). No message
   is printed.
7. Without a controlled character: the inventory is missing, so the revolver appears at a
   random human spawn point of the sub.

### 15.2 A misspelt item

`spawnitem revolvr` → error `console-item-not-found` with `revolvr` (red, error flag). No
item name starts with `revolvr`, so no suggestion. With `spawnitem harpoon` (vanilla has no
item named or identified `harpoon`; English names start with "Harpoon …"):
`console-item-not-found` with `harpoon`, then `console-item-did-you-mean` with the first
item whose name starts with `harpoon`, then `console-item-quote-hint` because that name
contains a space (which item comes first depends on prefab order; derived).

### 15.3 An XML error appears

- **During content loading** (a mod item whose `<Sprite>` has no texture): the item
  loader reports an error with the package prefix: `[MyMod] Item "…" has no sprite…`-style
  text, red, the package name coloured with its accent colour. The error catcher of the
  package collects it; the console would open but is restored to closed when the package
  finishes; the package is refused (`content-packages.md` §6). The message is in the log
  (and the file, if enabled).
- **During a round** (an item component with a bad attribute value, reported as a thrown
  error): the console pops open over the game, the single-player round pauses, the red
  text is the last row, the input box is not focused. Pressing F3 or Escape closes it and
  the round continues.

### 15.4 History and completion reset

After `heal`, `godmode`, `fixwalls` were entered, Up shows `fixwalls`, Up `godmode`, Up
`heal`, Up `fixwalls` again (wrap). If a message arrives in between (e.g. a warning), the
navigation restarts from the newest line.

### 15.5 What stays from round to round

The original's console lives as long as the program. From screen to screen and round to round stay: the messages, the input history,
the key bindings, the cheats flag, verbose logging, the FPS and performance readouts, lighting, debug drawing and the other debug
switches, water and fire editing, crew and enemy AI. Not: the line of sight (the camera move at the end of a round switches it on
again, except in dev mode) and the hidden HUD (shown again after that move). What was done to a character or a submarine (`godmode`,
`freeze`, `godmode_mainsub`) goes with it: the next round makes new ones. The window is closed when a screen starts.

## 16. Test plan

Unit (hand-written fixtures, no install):

1. Token splitting (§4.4): quotes, unclosed quote, `\"`, `\\`, `\a`, escaped space,
   whitespace-only quoted token, `ab"c d"e`.
2. Completion (§4.3): command-name order (length, then alphabetical), cycling with step
   0 / +1 / −1 and wrap, argument mode with prefix-then-contains order, quoting of
   candidates with spaces, re-quoting earlier tokens, unknown command / no provider /
   position beyond the lists → unchanged, reset rules.
3. History (§4.2): store rules (`;` quirk, consecutive duplicate, 63-line cap), Up/Down
   wrap, skip of equal entries, local edits, reset on new message.
4. Dispatch (§5.2): echo, `admin` not echoed, not found, cheat gate with and without the
   test-mode context, multi-line input with an empty line, pending question takes the
   line.
5. Message kinds (§6.1–§6.3): prefixes, colours, error flag, auto-open, "safe" error not
   flagged, error-once, debug-only dropped, exception formatting with inner exception.
6. Error catcher (§6.6): collects only error-flagged messages from any thread; restores
   the open state.
7. Message list cap 300 and window cap 301 rows; help rows not in the list.
8. Log file (§7): name format and character removal for a fixed time, ` (n)` suffix,
   line format, 800-message flush, setting checked per message, write on exit.
9. `spawnitem` argument rules (§10.12.1) against a fixture registry: place detection,
   case-sensitive keywords, `random` quirk, amount cap, quality names, character place
   from argument 2; `teleport` argument resolution (§10.12.5); character targeting
   (§4.8) ordering and index.
10. Key bindings (§9): config parsing incl. skipped entries, `bindkey` key/mouse parsing,
    firing only when closed and unfocused.
10a. Output lines (§11.1): each case in the table prints its key with the listed
    arguments, kind and colour (tests compare keys and arguments, not English text);
    `cargo xtask i18n-check` finds every `console-*` key in every language.
10b. `explosion` (§10.4): a fixture character in range receives only `internaldamage`,
    strength = damage × distance factor on every limb in range (not divided by the limb
    count).
10c. Monster targeting restrictions (§10.12.6): the worked example sequence; partial set
    completed, full set removed; no argument clears; `3`, `4` (written as a number);
    `PLAYERCHARACTERS` accepted; `PlayerCharacters,` and `players` rejected (red line,
    set unchanged); the enemy AI re-targets on its next update after a change.

Install-based (`#[ignore]`, `ABYSSAL_GAME_DIR`):

11. The title text for every language from the install; `editor.copytoclipboard`.
12. Every P4 command against the real registries (e.g. `spawnitem revolver inventory`,
    `give "Harpoon Gun" 2`, `heal /crew all`, `giveaffliction burn 50`, `fixwalls`,
    `oxygen`, `explosion 300`), checking the world state through the simulation API.

Screenshot parity at 1920×1080 (`abyssal-parity`, against the original under Wine/Proton
with the same config, HUD/text scale 1, English):

13. Main menu, console opened with F3, empty: frame, title, close button, empty list,
    focused input box (caret blinking — capture in the visible half).
14. After `help`: help rows (InnerFrame tint, name column, wrapped help text), scroll
    bar visible, scrolled to the bottom. (Help texts are Abyssal's own wording if §18
    decision 3 is "own"; then compare only geometry and styling.)
15. After `items`: long cyan list, scroll bar, last row at the bottom.
16. A red error with a package prefix (a fixture mod with a broken sprite) auto-opened
    in the sub view: colours, rich-text package name, input box not focused.
17. Close button hover state; context menu after a right click on a row.
18. Same screens at 1280×720 and 2560×1080 (ultrawide: the frame uses the 16:9 UI width).

## 17. UNVERIFIED (running-game checks)

1. **List background colour** (§2.1): the derivation says the black × 0.9 colour is not
   drawn and the list shows the standard `GUIListBox` background. Check: screenshot the
   open console in the original at 1920×1080 and sample the list background.
2. **Exact pixel layout** (§2.1 table), in particular the 4 px and 9 px gaps from the
   relative spacing and the close button size. Check: the same screenshot.
3. **Log file name** (§7) under the shipped invariant-globalization runtime. Check: turn
   on `savedebugconsolelogs`, quit, read the file name in `ConsoleLogs/`.
4. **Debug-only commands** (§10.11) are absent from the shipped build. Check: `help` in
   the original lists none of them; typing `camerasettings` gives "not found".
5. **History wrap and the lost draft** (§4.2). Check: type `abc`, press Up, then Down
   repeatedly.
6. **Ctrl+C on a question prompt** prints nothing in release (§4.7). Check: `savebinds`,
   then Ctrl+C.
7. **One Escape closes the console without opening the pause menu** (§3.3). Check in a
   round.
8. **F3 while the chat box is focused** toggles the console (§3.1). Check in a round.

## 18. Decisions for the user

1. **Viewer debug keys next to the console.** Options: (a) keep all debug keys as they
   are; (b) keep them only behind `--dev`, with the console as the normal way (every key
   that has an equivalent runs the console command, so both paths share code); (c) remove
   the keys that have console equivalents and keep only Abyssal-only ones (C, V, E, O, B,
   F5) behind `--dev`. Recommendation: (b) — the original has no such keys, scripted
   screenshot runs (`--step key:…`) keep working, and parity runs can type commands
   instead.
2. **Abyssal-only commands.** Should Abyssal add its own commands for its debug features
   (e.g. `abyssal.aberration`, `abyssal.loseye`, `abyssal.doors`)? Recommendation: yes,
   with an `abyssal.` prefix so they never clash with original or modded names, hidden
   from multiplayer permission lists.
3. **Text of help and output.** The original's help texts and outputs are hard-coded
   English in its binary. Options: (a) reproduce them verbatim (exact parity, but copies
   ~300 original strings into the repository); (b) own English wording for help texts,
   verbatim only for short status/error lines that users and mods compare (not found,
   cheat gate, permission, `Server command:`) — **superseded, see below**; (c) own
   wording everywhere, translated via `i18n/` (AGENTS.md §6 treats our own user-visible errors as i18n strings). Also: keep
   the two cosmetic bugs (§14 `fpscounter`, `ambientlight`)? Recommendation: (b), English
   only (the console is a developer tool and mods print English into it), bugs not
   reproduced.
4. **Which `tracing` levels reach the console and which open it.** Recommendation: ERROR
   → thrown error (opens the console, pauses single player like the original), WARN →
   warning (yellow), INFO from content loading/commands → white; DEBUG/TRACE → gray only
   while `verboselogging` is on.
5. **Debug-build-only commands** (§10.11): offer some in Abyssal (e.g. `camerasettings`,
   `removecharacter`, `togglesimplecharacterphysics`) behind `--dev`? Recommendation:
   only behind `--dev`, never in release builds.
6. **Out-of-scope groups**: Steam cloud/timeline, GameAnalytics consent, translation
   tooling that writes into the install, achievements. Recommendation: not implemented;
   the names stay unknown ("not found") until a phase needs them.
7. **Log file default.** The original saves logs only when a setting is on. Abyssal
   already writes `tracing` logs to its own folder; should console logs (§7 format) be
   always on there? Recommendation: follow the original's settings for the §7 file, keep
   Abyssal's own `tracing` log independent.

**Decided (user, 2026-12-20):** all seven recommendations — 1 (b) debug keys only behind
`--dev`, running the console commands; 2 Abyssal-only commands with the `abyssal.` prefix;
3 (b) own English help wording, verbatim short status/error lines, the two cosmetic bugs
not reproduced; 4 the proposed `tracing` level mapping; 5 debug-build-only commands only
behind `--dev`; 6 the out-of-scope groups are not implemented; 7 the §7 log file follows
the original's settings, Abyssal's `tracing` log stays independent.

**Update to decision 3 (2026-12-21, requested by the implementing session):** the
"verbatim short lines" part cannot apply. Every such line is a hard-coded literal in the
original's code, none is a text key (§11.1), and AGENTS.md §2.2 forbids copying original
code in any amount. So the short lines use Abyssal's own wording as Fluent messages in
every supported language (§11.1, AGENTS.md §6); meaning, arguments, kind and colour match
the original. Help texts stay as decided: Abyssal's own English wording. The two cosmetic
bugs stay unreproduced.

## 19. Ledger notes (to apply)

One line per original file (`notes = "…"`, source = "reference"):

- `Barotrauma/BarotraumaShared/SharedSource/DebugConsole.cs` (root.toml; keep the
  existing `fixwalls` note) — "Message record (invariant timestamp, command/error flags),
  command record (aliases, help, cheat flag, arg providers), cheat gate with test-mode/
  editor exemption, message queue + 300 cap + listeners, error catcher (restores console
  state), autocomplete (length-then-alpha, prefix then contains, quoting), line
  execution and client routing, character targeting helper, spawnitem/spawn/teleport/
  heal helpers, message kinds and prefixes, exception formatting, log file
  (ConsoleLogs, 800 per file, name format), DeactivateCheats; shared command list.
  (spec: docs/specs/debug-console.md §1, §4–§8, §10)"
- `Barotrauma/BarotraumaClient/ClientSource/DebugConsole.cs` (root.toml) — "Console
  window (layout, styles, rows, 301-row cap, copy menu, help rows), F3/Escape/close,
  Tab/Enter/Ctrl handling, auto-open on thrown errors, always-allowed command list,
  relay flags, client command bodies (los, lighting, ambientlight, debug draws, HUD
  toggles, explosion, control, bindkey…). (spec: docs/specs/debug-console.md §2–§5, §9,
  §10)"
- `Barotrauma/BarotraumaServer/ServerSource/DebugConsole.cs` (root.toml) — "Client
  command requests (permission checks, rate limit 50/5 s, ConsoleUsage log), dedicated
  server command line, server-only commands; phase 6. (spec: docs/specs/debug-console.md
  §5.4, §5.6, §10.8)"
- `Barotrauma/BarotraumaClient/ClientSource/DebugConsole.ShowSoldItems.cs` (root.toml) —
  "showsolditems listing; phase 5. (spec: docs/specs/debug-console.md §10.2)"
- `Barotrauma/BarotraumaClient/ClientSource/ChatManager.cs` (root.toml) — "Input history:
  64 slots incl. draft slot, wrap, ';' store quirk, duplicate skip, local edits, reset.
  (spec: docs/specs/debug-console.md §4.2)"
- `Barotrauma/BarotraumaClient/ClientSource/Settings/DebugConsoleMapping.cs`
  (settings.toml) — "<debugconsolemapping> Keybind key/command entries, skip rules,
  fired when console closed and no text focus. (spec: docs/specs/debug-console.md §9)"
- `Barotrauma/BarotraumaShared/SharedSource/Utils/ToolBox.cs` (utils.toml) — "SplitCommand:
  quotes, backslash escape (escaped ordinary char dropped), whitespace tokens dropped.
  (spec: docs/specs/debug-console.md §4.4)"
- `Barotrauma/BarotraumaShared/SharedSource/Utils/SafeIO.cs` (utils.toml) — "Cross-platform
  invalid file name characters (used for console log names). (spec:
  docs/specs/debug-console.md §7)"
- `Libraries/BarotraumaLibs/BarotraumaCore/Debugging/DebugConsoleCore.cs` — "Forwarders
  from the core library to the console (message, log, error). (spec:
  docs/specs/debug-console.md §6)"
- `Barotrauma/BarotraumaShared/SharedSource/Plugins/Services/Interface/IDebugConsole.cs`,
  `.../Implementation/ImplDebugConsole.cs` (plugins.toml) — "Plugin console API (messages,
  errors, warnings, command registration); phase 7 compat hook. (spec:
  docs/specs/debug-console.md §13)"

## 20. Implementation status

Implemented (2026-12-20, from this spec only):

- **Core** (`crates/abyssal-ui/src/console/`): token splitting (§4.4, `tokens.rs`), input
  history (§4.2, `history.rs`), Tab completion with seed/cycle/quoting (§4.3,
  `complete.rs`), message kinds, colours, prefixes, exception text, timestamps (§1, §6.1–§6.3,
  `message.rs`), 300-message list, row queue, error catcher, `error_once`, dispatch with echo,
  `admin`, not-found error, cheat gate with the test-mode context, multi-line input, question
  prompts and Ctrl+C/D/Z cancel (§5.1–§5.2, §4.7, `mod.rs`), command list with Abyssal's own
  English help texts (§10, decision 3; `commands.rs`), key bindings (§9, `bindings.rs`), the
  log file (§7, `logfile.rs`: `<data dir>/abyssal/ConsoleLogs`, never the install; same name
  and line format, 800-message buffer, written on exit).
- **Window** (`console/window.rs`): §2.1 layout (frame, title from `DebugConsoleHelpText`,
  close button, list box, text box with 1000 characters), message rows, help rows, prompt row
  kept last, 301-row cap, scroll to bottom, copy context menu (`editor.copytoclipboard`), F3
  toggle (not with Ctrl), Escape, close button, auto-open on errors without focus, Tab with left
  Shift, Up/Down, Enter without focus, UI sounds of §12.
- **`tracing` feed** (§13, decision 4): `abyssal-core::logging::init_with_console` adds a layer
  with its own filter (INFO+ always, DEBUG/TRACE of `abyssal*` targets while verbose) into a
  bounded channel the client thread drains; ERROR = thrown error, WARN = warning, INFO white,
  DEBUG/TRACE verbose gray. Messages from content loading go in inside an error catcher.
- **Integration**: the main menu (`crates/abyssal/src/play/client.rs`, `play/console.rs`) and
  the submarine view (`view/viewer.rs`, `view/console.rs`). Open console or `pause` pauses the
  view (no ticks); the open console takes the keyboard and the mouse over its frame. The view
  is the test mode: cheats work without `enablecheats`.
- **Commands with systems** (view): `help`, `enablecheats`, `verboselogging`, `dumptofile`,
  `bindkey`/`unbindkey`/`savebinds`, `pause`, `gameversion`, `fpscounter`, `showperf` (own
  overlay at the bottom left), `items`, `copyitemnames` (menu), `spawnitem`, `give`, `spawn`
  (`human`, a job → human with a random job, a species), `heal`/`healme`, `revive`, `kill`,
  `killall`, `killmonsters`, `godmode`, `giveaffliction`, `ragdoll`, `freeze`, `teleport`
  (`cursor`, `mainsub`), `control`, `freecam`, `loslightingfreecam`, `fixitems`, `fixhulls`,
  `power`, `oxygen`, `water`/`editwater` (mouse buttons), `fire`/`editfire` (click),
  `explosion`, `godmode_mainsub`, `listlocations`, `lighting`, `los`, `devmode`, `togglehud`,
  `objective add|complete|fail|remove <id> [parent]` (user decision; the
  `ABYSSAL_OBJECTIVES` hook is kept too). Toggles without a drawing yet (`debugdrawlos`,
  `debugwiring`, `interactdebugdraw`, `hudlayoutdebugdraw`, `debugdrawlocalization`) flip
  and print their state.
- **`debugdraw` draws** (2026-12-21; `crates/abyssal/src/view/debug_draw.rs`,
  `abyssal-sim/src/sim/debug_view.rs`, the renderer's debug line pass): physics body outlines
  (every solver body; black disabled, blue asleep, grey static, white awake; bodies of the
  submarine interiors moved from the hidden position to the world), hull outlines with the
  water surface, gap outlines (red open, grey closed), the waypoint graph (links once, a
  cross per node: green, yellow at doors, orange on ladders, cyan outdoors), the current
  paths of human and enemy AI (magenta, a red cross when unreachable), AI target ranges with
  the colours of `ai-core.md` §4.7.5 (sectors when narrower than a full circle; sight not for
  contained items, hulls, walls and gaps) and the yellow "Damage: N%" texts of damaged wall
  sections (`wall-damage.md` §12, zoom > 0.5). Deviation: the AI targets are part of
  `debugdraw` because `aitargets` (P5) is not registered yet; the look is Abyssal's own
  (debug only). The "Abyssal does not draw this debug view yet" line is no longer printed
  for `debugdraw`.
- **Free-camera debug keys** (2026-12-21): with `--dev` and no controlled character a key
  that has a debug command is taken by it only and does not reach the game bindings
  (`view::console::dev_key_consumed`), so X is the debug explosion instead of
  `SelectPreviousCharacter` (which would take control of crew row 0, `crew-and-orders.md`
  §5.2). While controlling, and without `--dev`, the bindings work as in the original.
  Console explosions now go off where the cursor was when the command ran (all pending ones
  in the next tick); before, only one ran per tick at the cursor of that tick, so scripted
  runs that moved the cursor put the rest elsewhere. Other registered P4 commands print
  "not available in Abyssal yet"; in the menu, world commands say they need a round.
- **Abyssal-only commands** (decision 2): `abyssal.aberration`, `abyssal.loseye`,
  `abyssal.door`, `abyssal.doors`, `abyssal.breakwalls`, `abyssal.fire`, `abyssal.explosion`,
  `abyssal.kit <k|m|y|u|f9|f10|f11>`, `abyssal.lowoxygen`, `abyssal.nextaffliction`,
  `abyssal.cycle`. The view's debug keys work only with `play --dev` and run these lines
  (decision 1 (b)); F/G water editing stays a `--dev` hold key.
- Settings: `verboselogging`, `savedebugconsolelogs`, `<debugconsolemapping>` (and
  `enablesplashscreen`) live in `[diagnostics]` and are imported from `config_player.xml`.

Deviations and gaps:

- **Done (2026-12-21):** every status and error line goes through the §11.1 Fluent messages
  (`i18n/<lang>/console.ftl`, 13 languages; en and ru reviewed, the rest `# review` drafts);
  the core's `ConsoleCore::set_translator` takes the client's Fluent lookup and tests use
  `key_text` (`key(arg=value, …)`) to compare keys and arguments (§16 10a:
  `abyssal-ui` `console::tests::output_lines_use_console_keys`,
  `console_keys_exist_in_english`; `abyssal-l10n`
  `every_source_parses_and_console_messages_format`). Abyssal-only lines (not in the
  original) have their own `console-*` keys too: `console-savebinds-done`/`-failed`,
  `console-dump-failed`, `console-log-folder-failed`/`-write-failed`, `console-not-available`,
  `console-needs-round`, `console-no-tasks`, `console-no-debug-overlay`,
  `console-objective-usage`, `console-no-main-menu`, `console-kit-missing`,
  `console-spawn-failed`, `console-spawn-at-cursor`, `console-clipboard-failed`,
  `console-overlay-fps`, `console-overlay-frame`. `freecam` now toggles back to the character
  it left (`console-freecam-off` / `-lost-character`). `items` prints `links:` empty (Abyssal
  does not keep item links in its prefab list yet).
- **Done (2026-12-21):** `explosion` builds the code-built explosion of
  `attacks-and-explosions.md` §7 (`abyssal_content::prefabs::weapons::code_built_explosion`):
  one `internaldamage` affliction (none for damage ≤ 0), probability 1, not divided by the
  limb count. Test 10b: `crates/abyssal-sim/tests/console_explosion.rs`.
- `spawn`/`spawnitem` without `cursor` use the cursor (characters) or the main sub's centre
  (items) until spawn points exist; quality is ignored (no quality system yet); `spawn` ignores
  team, crew and name arguments.
- `heal` without `all` reduces afflictions of type damage, bleeding, burn, bloodloss and stun;
  `heal all` uses the revive path (removes all afflictions).
- `giveaffliction` ignores the limb and "relative" arguments; `teleport` knows `cursor` and
  `mainsub` only (no caves without levels).
- While paused by `pause`, the camera does not move (§3.5 allows it with the flag).
- Package-coloured prefixes (§6.3) exist as helpers; Abyssal's log lines carry no package yet.
- **Required code change (spec review 2026-12-21):** the monster targeting restriction
  commands (§10.12.6) must take the flag names `None`, `PlayerCharacters`,
  `PlayerSubmarines` (ignoring case, comma separated without spaces, or a number), not
  `players`/`sub`/`none`; every command is a **toggle** (adding a flag set that is only
  partly present completes it; `monstertargetingrestrictions` without an argument clears a
  non-empty set); the output is the two keys `console-monster-restrictions` and
  `console-monster-restrictions-bad` of §11.1, added to every `console.ftl`. Done
  2026-12-21: `abyssal-sim/src/sim/ai/enemy/restrictions.rs` (parse, toggle, format; test
  10c), wired in `abyssal/src/view/console.rs`; `disablecrewai`/`enablecrewai` and
  `disableenemyai`/`enableenemyai` are wired too (keys `console-crewai-*`,
  `console-enemyai-*`).
- `togglecampaignteleport` (2026-12-22): `campaign-ui/01-campaign-map.md` §3.5; keys
  `console-campaign-teleport-on`, `-off`, `console-no-campaign`.
- Not yet: screenshot parity tests (§16 items 13–18), install-based command tests (items
  11–12), the multiplayer routing of §5.3–§5.6 (phase 6), the plugin API (phase 7).
