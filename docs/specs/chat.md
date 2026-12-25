# Chat box, speech and speech bubbles — single player (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79. Describes the single-player chat
of the original: message types and colours, who hears what (radio and distance garbling),
every source of chat lines in single player (the player typing, character speech, orders,
items, radios), the chat box (layout at 1920×1080, adding messages, fading pop-ups when the
box is hidden, opening and closing, the input field and its keys, the radio channel panel),
speech bubbles over characters and items, and the sounds and texts of all of it.

Companion of `crew-and-orders.md` (CO): the chat box is created by the crew manager, the
report buttons and the chat toggle button sit beside it, and orders are spoken through the
chat. Implement both together.

Not covered: multiplayer chat (server relay, private messages, `d;`/name commands,
moderation, spam filter, team chat, voice chat, connection messages, the lobby chat), the
death prompt, NPC conversation content (`NPCConversations`; only the speaking hook), events
that make items speak (only the item speech path), the wifi component's signal side
(`signals.md` §11).

Written in our own words; no code copied. "Derived" = follows from reading the reference
source and the install's data; nothing here has been compared with the running game yet
(§13 lists the checks).

Related: CO, `ai-human.md` (AH: bot speech, orders), `character-hud.md` (CHUD: §2 chat box
area, §4 update/draw order, §12 name tags), `signals.md` (SG §11 wifi and radio chat),
`gui-layout.md` (GL), `ui-style.md` (US), `audio.md` (AU), `key-bindings.md` (KB),
`settings.md`, `texts.md`, `random.md`, `world-rendering.md` (WR), `game-loop.md` (GLP).

Path abbreviations: `S/` = `Barotrauma/BarotraumaShared/SharedSource/`,
`C/` = `Barotrauma/BarotraumaClient/ClientSource/`.

## Sources

- `C/GUI/ChatBox.cs` (layout, messages, pop-ups, open state, keys, channel panel, input
  colours)
- `C/ChatManager.cs` (input history)
- `C/GUI/SpeechBubble.cs` (speech bubbles and their manager)
- `S/Networking/ChatMessage.cs` (types, colours, ranges, command prefix, garbling, radio
  choice), `C/Networking/ChatMessage.cs` (client parts; multiplayer only here)
- `C/GameSession/CrewManager.cs` (single-player chat entry, sending, speaking indicator)
- `S/Characters/Character.cs` (`Speak`, message queue, `CanHearCharacter`, text chat
  volume, sound range), `C/Characters/Character.cs` (`SendSinglePlayerMessage`,
  `ShowSpeechBubble`, textless bubbles)
- `S/Characters/AIChatMessage.cs`
- `S/Items/Item.cs` (`ForceSay`), `S/Items/Components/Signal/WifiComponent.cs` (single-player
  radio chat line, `CanReceive`, `CanTransmit`)
- `C/Screens/GameScreen.cs` (bubble update and draw), `C/GameMain.cs` (Escape with a focused
  text box, active chat mode default)
- `C/GUI/GUITextBox.cs` (only: Enter, deselect), `C/GUI/GUIButton.cs` (click sound)
- Install: `Content/UI/style.xml`, `Content/Texts/*` (§11), `Content/Sounds/sounds.xml`
  (via AU), `Content/Items/Jobgear/misc.xml` (headset radio), `Barotrauma.runtimeconfig.json`
  (invariant globalization → timestamp format).

---

## 1. Terms

- **C**: the controlled character. **g**: GUI scale. **dt**: frame/tick step.
- **Chat message**: sender name (may be empty), text, type (§2), sender entity (character,
  item or none), optional custom colour.
- **Radio of a character**: among the items in its inventory that are **equipped** (in a
  slot other than "any") and have a wifi component linked to chat that can transmit (jam
  timer 0 unless jamming is ignored, required contained items present — a battery in the
  headset), the one with the largest range (first found on ties). "Can use radio" = it has
  one. Vanilla: the headset (`range` 35000, chat-linked). SG §11.1, §11.5.
- **Speak range** 2200 world units (text chat).
- **Chat mode** (global): `Local` or `Radio`, default **Radio**.

---

## 2. Message types and colours

| Type | Colour (RGB) | Used in single player by |
|---|---|---|
| Default | 190, 198, 205 | spoken lines without radio, item speech |
| Error | 204, 74, 78 | — |
| Dead | 136, 177, 255 | only as the input colour while C is dead/mute (§8.2) |
| Server | 157, 225, 160 | — |
| Radio | 238, 208, 0 | radio lines (player, bots, items, wifi) |
| Private | 64, 240, 89 | — |
| Console | 255, 255, 255 | — |
| MessageBox | 255, 255, 255 | — |
| Order | 255, 128, 0 | crew-wide orders and reports (CO §9.1) |
| ServerLog, ServerMessageBox, ServerMessageBoxInGame | (0, 0, 0, 0) | — |
| Team | 86, 91, 205 | — |
| BlockedBySpamFilter | 255, 0, 0 | — |

A message's colour = its custom colour, else the table entry (white for unknown types).
**Displayed text**: radio messages whose sender is an item are first looked up as a text
key (fallback: the text itself); server/error/server-log texts are server-message
translated (multiplayer); everything else as is.

---

## 3. Hearing, radio and garbling

### 3.1 Garble amount (listener L, sender S, range R, obstruction factor f)

- L or S missing, or exactly the same world position → 0.
- d = distance between their world positions; d > R → 1.
- If L and S are in different hulls (hull at each world position) and f ≥ 1: when S's hull
  is none or L's hull is **not** among the hulls connected to S's hull within 2 steps through
  open gaps (closed gaps not followed; S's own hull excluded), **and** the straight line
  between them hits something (the physics visibility ray between their sim positions, the
  same check the AI uses for sight; `physics.md`) → d := (d + 100) × f.
- d > R → 1; else d ÷ R.

### 3.2 Garbling a text by amount a

- a < 0.3 → unchanged; a ≥ 1 → empty text.
- else p = (a − 0.3) ÷ 0.7; take the text with rich-text colour tags removed; let k =
  max(index of the first `:` + 1, 1); every character at index i > k is replaced by `-`
  with probability p (one draw from the **unsynced** stream per character after k,
  `random.md`); the result is plain (tags gone). So the first k + 1 characters survive.

### 3.3 Character speech heard by a character (`type`, speaker S, receiver L)

- No S → empty.
- R = 2200; for type Default and S's speech impediment > 0: R × (1 − impediment ÷ 100).
- Spoken version = garble(L, S, R, f = **3**).
- Default: L exists and is alive → spoken version; else the original text.
- Radio or Order: L has an inventory and is alive → for each chat-linked wifi item **L has
  equipped** (inventory order), for each chat-linked wifi item **S has equipped**: if L's
  radio can receive from S's (SG §11.3 rules 1–3, 5, 6: same channel, same team or L allows
  cross-team, L not jammed, distance ≤ S's radio range, L's required items; the chat-linked
  receiver need not have an output connection) → text garbled by distance between the two
  radio items with R = S's radio range and **no obstruction** (f = 0); if S has a speech
  impediment, garbled again by amount impediment ÷ 100; return it (first matching pair
  wins). No matching pair → the spoken version (distance speech). L missing or dead → the
  original text.
- Any other type → the original text.

### 3.4 Can L hear S (`CanHearCharacter`)

False if S is missing or S's speech impediment > 100; true if L = S; else type = Radio when
**both** can use a radio, else Default; L hears S iff §3.3 for the text "message" is not
empty. Users: order delivery (AH §12.6 step 1), command-interface node blocking and quick
assignment (CO §7, §9.3).

---

## 4. Sources of chat lines (single player)

All single-player chat goes through **add single-player message**: empty text → nothing;
if the sender is a character, it is marked speaking (CO §4.11; only non-bots) and, if it is
not a bot, its **text chat volume** := 1 (it then decays by 0.2/s in the character update;
while > 0 the target of the character's AI sound range is raised to at least volume × 0.5 ×
2200 × (1 − impediment ÷ 100) before the usual multiplier, clamp and smoothing — so typing
makes nearby monsters hear you; `ai-core.md` AI targets); then the chat box adds the message
(§6).

### 4.1 The player types (Enter in the input field)

1. No C or C has no info → the input is deselected and cleared; nothing is sent.
2. The input's text colour is reset to Default.
3. Non-blank text:
   - command prefix: the text before the first `;`, trimmed (none without `;`); the message
     = the text after the `;` with leading spaces removed (any prefix is stripped, also
     unknown ones);
   - the full typed text is stored in the history (§8.4);
   - type = **Radio** if ((chat mode is Radio and there is no prefix) or the prefix is `r` or
     `radio`) **and** C can use a radio; else **Default**. Other prefixes are ignored (the
     message goes out as Default without the prefix);
   - add single-player message: sender name = C's info name, the message, type, sender C.
     It is **not** garbled and does not pass the speech queue, so it also works while C is
     unconscious, dead or mute;
   - C shows a speech bubble (§10) in the type's colour with the **full typed text**
     (including any prefix);
   - type Radio → C's radio transmits the message as a chat signal (SG §11.5).
4. The input is deselected and cleared; if the box was opened by a chat key just for this
   message (§7), it closes again (this also sets the open preference to closed).

### 4.2 A character speaks (`Speak`: orders, bot lines, conversations)

- Ignored in a multiplayer client, for empty text, and when the speaker's speech impediment
  ≥ 100.
- Optional "identifier" and "minimum interval between similar lines": a line with an
  identifier is dropped if one with the same identifier is queued or was sent less than the
  interval ago (an identifier older than the interval is forgotten first). Used by the AI.
- The line joins the speaker's **queue** with its type (may be unset) and delay.
- **Queue processing**: in the speaker's character update, only while it is alive and **not
  incapacitated** (lines wait otherwise): each queued line's delay decreases by dt; due
  lines: radio = the speaker's radio (§1); unset type := Radio if it has one, else Default;
  then **send** (below); sent lines record their send time (by identifier); the remembered
  identifiers are pruned (> 60 s old) when more than 100.
- **Send (single player)**: text for the chat = §3.3 with the line's type, the speaker and
  **C** as listener; non-empty → add single-player message (sender name = the speaker's
  name, that text, type, sender); if the speaker has a radio — whatever the line's type,
  so also Default and Order lines — it transmits the **garbled** text as a chat signal
  (SG §11.5; also when it is empty); finally the speaker shows a
  speech bubble in the type's colour with the **original** text — always, even when C could
  not hear it.

Consequences: the player's own order lines (CO §9.1) are spoken by C and therefore arrive in
the chat on C's next character update, as Radio (C wears a headset) or Default; crew-wide
orders and reports are explicitly Order (orange). Bot replies and bot chatter come out
garbled by distance from C.

### 4.3 Items (`ForceSay`, events)

After an optional delay: the item shows a speech bubble (duration as §10.1, colour of Radio
or Default as requested) with the text; the text garbled for C (§3.1–§3.2, R = 2200, f = 2)
is added to the chat with sender name = the item's name, unless empty. (Event content;
hook.)

### 4.4 Wifi radio lines

A chat-linked wifi component in an inventory **owned by C** that receives a wired signal
(not from chat) produces a line (SG §11.4 step 6): the line is skipped if the garbled and
truncated value is empty, but the value added to the chat is the **raw signal value** (not
garbled, not truncated — derived quirk, reproduce), type Radio, sender name = the signal
source item's name (empty without source), sender = the receiving item. Its displayed text
is first tried as a text key (§2).

### 4.5 NPC conversations

The crew manager starts random conversations among non-dead human-AI characters (first
after 5–10 s, then every 100–180 s) and plays their lines through `Speak`, one line at a
time with a pause of clamp(length × 0.1, 1, 5) s, stopping when a speaker is mute. **Not in
the editor test mode** (and therefore not in `play --sub`), not in tutorials that disable it.
Hook for a later spec.

---

## 5. Chat box layout (single player)

Created by the crew manager (CO §4.1) inside its root frame. All values at 1920×1080, g = 1,
open state (derived; UNVERIFIED C1).

- **Chat frame**: built from the chat box area (CHUD §2.2: 11, 799, 475, 270). On the
  first update (and whenever the resolution or g changes) it is re-laid out: relative
  offset = (area x ÷ W, area y ÷ H), non-scaled size = area size − (int(30 g), 0), absolute
  offset (int(30 g), 0) — the absolute offset is overwritten in the same update by the
  slide (§7.1), so effectively the frame is **(11, 799, 445, 270)**. The pop-up offset
  (§6.3) is computed here: report frame width + frame width + int(35 g) = 42 + 445 + 35 =
  522. No style.
- **Hideable part** (1 × 1, no style): everything below except the pop-ups.
  - **Chat holder**: relative (1, 0.875) → (11, 799, 445, 236), style `ChatBox`
    (`UIAtlasGeneral.png` 785, 694, 239, 308, not sliced, stretched).
    - **Message list**: relative (1, 0.95), anchor `CenterRight` → (11, 805, 445, 224); list
      box without style (no background, padding 0), vertical scroll bar on the right,
      auto-hide on.
    - **Channel panel** (§9): relative (1, 0.2) of the holder (min height 25), anchor
      `TopCenter`, pivot `BottomCenter` — it sits **above** the holder: (11, 752, 445, 47),
      style `GUIFrameBottom`.
  - **Bottom row**: horizontal layout group, relative (1, 0.125), anchor `BottomLeft`, stretch
    → (11, 1036, 445, 33):
    - **Chat mode dropdown**: relative width 0.1, max width 0.45 × row width (200), min
      width = widest option text + the dropdown's padding + its icon width + 2 × the icon's
      offset; drops **above**; items `chatmode.Local`, `chatmode.Radio` (user data the
      modes); selected item = the current chat mode; selecting sets the chat mode and, when
      switching to Local, removes a leading `r; ` from the input text. Style height 30
      (`Size`).
    - **Input field**: relative width 0.9, style `ChatTextBox` (height 30 via `Size`),
      SmallFont, overflow clip, max 200 characters; history keys registered (§8.4).
      Its text block's max width = input width − 1.25 × send button width − text padding
      left − send button offset.
    - **Send button** inside the input: relative (1, 0.7) with scale basis `BothHeight`
      (21 × 21), anchor `CenterRight`, offset int(0.15 × input height) (4 px from the right
      edge), style `GUIButtonToggleRight`; click = Enter (§4.1).
- **"Show new messages" button**: relative (1, 0.075) → height 20, anchor `BottomCenter`,
  relative offset (0, 0.125) upward → (11, 1016, 445, 20), default button style, text
  `chat.shownewmessages`, hidden; click: scroll to the bottom and hide.
- **Toggle button** (created by the crew manager, CO §8.1): each update at (frame right,
  frame top + area height − its height) → (456, 1030, 72, 39) open; selected = box open.
- **Report frame** (CO §8): (466, 799, 42, 231) when shown.

When the box is hidden the whole frame slides left by its width (x = 11 − 445 = −434); the
toggle button and report buttons follow it (x 11 and 21).

---

## 6. Adding a message (`AddMessage`)

### 6.1 Entry

1. While the list holds more than 60 entries, the oldest is removed (so at most 61 after
   adding).
2. Sender text = sender name (with `[PM] ` before it for private messages); sender colour =
   lerp(sender character's job UI colour, white, 0.25), white without a job.
3. **Entry frame**: relative width 0.95 of the list content, anchor `TopCenter`, no style;
   colour transparent if the list had an even number of entries before, else black × 0.1
   (alternating stripes).
4. **Timestamp line**: text block 0.98 wide at x int(5 g), text `[HH:mm] ` (local time,
   24-hour: the shipped build uses invariant globalization), `LightGray`, SmallFont, top-left
   aligned; focusable.
5. **Sender**: if there is a sender text, a style-less transparent button placed right after
   the timestamp text (x = timestamp text width), size = its text size, SmallFont, no
   padding, no upper-casing, text colour forced to the sender colour (hover white only for
   multiplayer clients); clicks only do something in multiplayer; no click sound.
6. **Text**: text block, full width at (int(10 g), timestamp height), rich text, colour =
   message colour, SmallFont, wrapped, same stripe background, not focusable; its height
   from the wrapped text. Rich-text ranges are clickable only in multiplayer.
7. **Flash**: yellow × 0.6 (default flash duration 1.5 s, GL §4.5); multiplayer order
   messages aimed at C flash orange-red × 0.6 for 5 s (never in single player).
8. **Size**: each time the entry is resized: text and timestamp max widths = entry width −
   their x offsets; heights recomputed from the text; entry height = sum of its children's
   heights + int(10 g); the list re-lays out.
9. **Wobble**: for 0.5 s the entry's screen-space x offset = sin(2π t ÷ 0.5) × (1 − t ÷
   0.5) × 50 (truncated), then 0.
10. If the scroll bar is visible and not at the bottom → "show new messages" becomes
    visible. If the list was at the bottom before (or everything fit and now does not),
    it scrolls to the bottom.
11. If the box is **closed** → a pop-up (§6.3).
12. Sound (§12).

### 6.2 New-messages button

Hidden again by the update as soon as the list is scrolled to the bottom.

### 6.3 Pop-ups while the box is closed

- Created per message while the box is closed: a frame (style `GUIChatMessage`, a sliced
  `UIAtlasFrames.png` frame, colour white) inside the chat frame (so its base position is
  the hidden frame's top-left), not focusable; inside a vertical group 0.95 × 0.9: the
  sender text (sender colour, SmallFont) if any, and the message text (message colour,
  SmallFont, wrapped, bottom-left aligned, rich). The frame is resized to (text width ÷
  0.95, (sender text height + message height) ÷ 0.9) with text width = max(message width
  + text paddings, sender width) + 10; fixed size.
- **Animation** (each chat box update while closed), walking the pop-ups in order with a
  running y (starting 0): target y = lerp(current screen y offset, running y, 10 dt)
  (truncated);
  - the **first** pop-up's timer advances by dt × max(count ÷ 2, 1) (integer division);
    after 5 s it slides back: x = SmoothStep(522, 10, (timer − 5) × 5), and is removed after
    5.2 s;
  - every pop-up still under 5 s: the non-first ones' timers advance by dt but are capped
    at 1 (they wait); x = SmoothStep(0, 522, timer × 5) (slides in over 0.2 s); y = target;
  - running y += pop-up height + int(10 g).
  Removed pop-ups are dropped from the list. Screen result at 1080p: pop-ups appear at x
  −434 + 522 = 88, stacked downward from y 799.
- Opening the box deletes all pop-ups.

---

## 7. Open state

### 7.1 Slide

Each chat box update: open → frame focusable, open amount += 5 dt; closed → not focusable,
amount −= 5 dt; amount clamped to [0, 1]; frame absolute x offset = SmoothStep(−frame
width, 0, amount) (0.2 s); the hideable part is visible while the amount > 0.

### 7.2 Toggling and preference

- *Toggle open* has a remembered **preference** (settings key `chatopen`, default true,
  written when the game screen is left).
- **Toggle** (toggle button, `ChatBox` key B with no focused text box on the game screen):
  open := not open, preference := the new value, "close after sending" := false.
- **Auto-hide** (C selects an item … see CO §4.5; switching to a character operating a
  controller, CO §5.3; HUDs hidden by a controller) closes without touching the preference;
  **reset** (deselecting, entering the game screen, switching to a free character) returns
  to the preference.
- **Chat keys** (§8.1) open a closed box and set "close after sending"; opening this way
  also sets the preference to open; sending (§4.1 step 4) closes it and sets the preference
  to closed.
- **Deselecting the input** (Escape, click away, sending): the history browsing resets; if
  the mouse is on the chat frame, "close after sending" is cleared and the box stays open;
  else, if the input holds no message (after stripping a prefix) and "close after sending"
  is set, the box closes **without** touching the preference and the flag is cleared
  (quirk: after T + Escape the preference stays "open"; derived). Sending deselects while
  the text is still present, so this rule does not fire then.

---

## 8. Input field

### 8.1 Keys (crew manager update, single player)

The input is visible only while there is a C. When the debug console is closed, the input is
visible, no text box has the keyboard focus and the input is not selected:
- `Chat` (legacy, unbound) or `ActiveChat` (T) while the mode is Local → the dropdown
  selects Local, the input is added to the update list, the chat frame flashes dark green
  for 0.5 s, a closed box opens (§7.2), the input gets the focus with the caret at the end;
- `RadioChat` (legacy; only when C's speech impediment < 100) or `ActiveChat` while the mode
  is Radio → the same with Radio and a yellow-green flash.
In the chat box update (game screen, no focused text box): `ToggleChatMode` (R) switches the
mode Local ↔ Radio through the dropdown (no sound); else `ChatBox` (B) toggles the box.

While the input has the focus: Enter sends (§4.1); Escape deselects it (the game's Escape
handling deselects a focused text box first and does nothing else); clicking outside
deselects it; character controls are disabled (GL §10.9). Deselecting follows §7.2's
last rule.

### 8.2 Text colour while typing

On every text change: prefix as §4.1 (single player keeps only `r`/`radio`; others count as
no prefix); colour = Radio for `r`/`radio`; else Dead if C is dead or has speech impediment
≥ 100; else Radio when the mode is Radio; else Default. Applied to the text and its selected
colour. (The colour does not check whether C has a radio.)

### 8.3 Sending checks

Covered in §4.1 (no length check besides the 200-character input limit).

### 8.4 History (Up/Down)

A list whose first entry is the empty "current" slot, then up to 9 stored messages, newest
first. **Store** (on send): reset the browsing state; ignore if the message without prefix
is blank or equals the newest stored message; insert as newest; drop the oldest beyond 10
entries. **Up/Down** while the input has the focus: the current text is remembered as an
edit of the current entry; Up moves to an older entry, Down to a newer one; Up beyond the
oldest → nothing; Down from the newest stored entry returns to the current slot (showing
its remembered edit, i.e. what was typed before browsing); Down on the current slot shows
that edit again (nothing if there is none); an entry equal to the current text is skipped
(except when starting from the current slot); edited entries are shown with their edits.
No wrap-around. Tab does nothing. Leaving the input resets the browsing state and edits.

---

## 9. Radio channel panel

Shown while C can use a radio **ignoring jamming**; hidden otherwise (memory mode cancelled,
preset 0 re-enabled, memory button enabled).

- Content: horizontal group 0.9 × 0.9 centred, stretch, relative spacing 0.01: left arrow
  button (0.1 × 0.8, style `DeviceButton`, arrow icon `GUIButtonHorizontalArrow` 0.4 flipped,
  colour (51, 59, 46)), channel field (0.25 × 0.8, style `DigitalFrameLight`, DigitalFont,
  centred, digits only, max 4, text scale = min(height ÷ "0000" height × 0.9, 1), tooltip
  `currentradiochannel`), right arrow button, preset strip (0.4 × 0.6, style `InnerFrame`,
  ten text buttons `0`…`9` with style `GUITextBlock`, colour (51, 59, 46), selected
  `gui.Green`, tooltip `radiochannelpreset` with `[index]` and `[channel]`), memory button
  (0.2 × 0.9, `DeviceButton`, `saveradiochannelbutton`, tooltip
  `saveradiochannelbuttontooltip`). A `radiojammedwarning` text (orange on black, style
  `OuterGlow`, centred, tooltip `hint.radiojammed`) covers the panel while the radio's jam
  timer > 0.
- When C's radio changes: preset tooltips refreshed, channel field := the radio's channel.
- **Set channel** (only with a usable, non-jammed radio): radio channel := value (wifi
  clamps 0…10000, SG §11.1); field text := channel padded to 4 digits; unless storing,
  each preset button is selected iff its stored channel = the channel.
- Arrows: channel ∓ 1 and the `PopupMenu` sound (buttons have no click sound). Field
  deselect (Enter or click away): parse (unparsable → 0), set, `PopupMenu`.
- Preset click: in memory mode store the field's channel into that preset (tooltip
  refreshed, memory mode off, preset 0 and memory button re-enabled, strip and field flash
  green); then set the channel to the preset's value; `PopupMenu`.
- Memory button: memory mode on, preset 0 unclickable (it cannot be overwritten), all presets
  deselected, memory button disabled; while on, the strip flashes green (inflated 5 g)
  whenever its flash ended; a primary click outside the strip cancels (and restores the
  channel display).

---

## 10. Speech bubbles

### 10.1 Showing

- **Character**: if the setting `chatspeechbubbles` (default true) is off → a textless bubble
  (§10.4) for 1 s in that colour. Otherwise a new bubble with duration lerp(1, 8, min(length
  ÷ 100, 1)) s, the given colour and text; the character's textless bubble is dropped.
- **Item** (`ForceSay`): always a text bubble (no setting check), same duration rule.
- Characters show bubbles for every line they send (§4.1, §4.2), whether or not C hears it.

### 10.2 Bubble data

Text: rich text with tags removed, wrapped to int(300 g) px with SmallFont (font fallback
per string, US §2.4); text size measured. Entity, its submarine at creation, lifetime,
colour. Position (local to the entity's submarine if any): items (map entities) → their
position + (0, their height); characters → position + (0, 100). Previous position = position.

### 10.3 Update (end of the tick, GLP §2 step 19) and draw

Update, walking the list from newest to oldest:
1. lifetime −= dt; ≤ 0 or entity removed → dropped;
2. previous := position; desired = §10.2 position now; if the distance to it < 1 → not
   moving; if it is > 100 or the bubble is moving → move toward it by direction ×
   clamp(5 × distance, 0, 1000) × dt with the vertical part × 0.1; moving := true;
3. "float up" amount += 5 dt;
4. for every **newer** bubble overlapping it (|Δx| < (w1 + w2) ÷ 2 and |Δy| < (h1 + h2) ÷
   2 + 10, using positions and text sizes) the older bubble moves up by 50 dt.

Draw (after post-processing, WR step 18; one batch with the camera transform, non-
premultiplied blend, linear wrap sampler — so bubbles are in **world space** and scale with
the zoom): position = interpolate(previous, position) + (0, float-up) + the submarine's draw
position; alpha = 1, × max(d ÷ t, 0.5) when the mouse's screen distance d to the bubble's
screen position is less than t = the length of the text size vector; y flipped; background =
`SpeechBubbleIconSliced` (nine-slice, `MainIconsAtlas.png` 339, 460, 42, 24) of size text
size + int(15 g) per axis, centred, colour × min(lifetime, 1) × alpha; text centred, SmallFont,
rich colours, same colour factor. All bubbles are cleared when the game session is torn
down (leaving the round).

### 10.4 Textless bubble

Per character, at most one; not created while the character has a text bubble. Showing
again recolours it and extends its lifetime to max(remaining, duration). Its lifetime
decreases in the character's client update. Drawn with the character's front overlays (CHUD
§12.3, also for C): sprite `SpeechBubbleIcon` (`MainIconsAtlas.png` 385, 449, 66, 60, origin
centre) at the name-tag position raised by 5, colour × min(lifetime, 1), scale min(lifetime,
1). Abyssal places it at the default height of the name tag (78, CHUD §12.1), also under a low
ceiling.

---

## 11. Texts (`abyssal-l10n` keys, from the install)

| Key (placeholders) | Use |
|---|---|
| `chatmode.Local`, `chatmode.Radio` | mode dropdown |
| `chat.shownewmessages` | new-messages button |
| `hudbutton.chatbox` (`[key]`) | toggle button tooltip (CO §8.1) |
| `radiojammedwarning`, `hint.radiojammed` | jam warning |
| `currentradiochannel`, `radiochannelpreset` (`[index]`, `[channel]`), `saveradiochannelbutton`, `saveradiochannelbuttontooltip` | channel panel |
| `OrderDialog*`, `rearrangedorders` | order lines (CO §12) |
| any text key sent by an item over the radio | §2 displayed text |

No Abyssal-own strings.

## 12. Sounds

UI sounds (AU), all played through the UI sound path:

| Event | Sound |
|---|---|
| a message is added to the chat box | Radio type → `RadioMessage`; Dead → `DeadMessage`; every other type (Default, Order, …) → `ChatMessage` |
| channel arrows, preset buttons, channel field deselect | `PopupMenu` |
| send button, toggle button, new-messages button, memory button | `Select` (button click) |
| dropdown item chosen | `Select` (GL §10.8) |
| input focused by clicking | `Select` (GL §10.9); focusing by key: none |
| mode toggle key, Enter, pop-ups, bubbles | none |

The message sound plays for **every** added message, including the player's own and lines
garbled for C. No world sounds; a radio line may make wired devices react through the
receiving wifi component (SG §11), which have their own sounds.

---

## 13. UNVERIFIED (running game, 1920×1080)

- C1 Chat box rectangles of §5 (frame 11, 799, 445, 270; channel panel above it at y 752;
  bottom row y 1036; toggle button 456, 1030; reports x 466): screenshot with a headset on.
- C2 Pop-up placement and timing (§6.3): close the box, have a bot speak (or send radio
  lines from a wifi component) three times quickly; check x ≈ 88, stacking, 5-s life of the
  first, the others waiting.
- C3 Garbling: two characters in rooms separated by a closed door, Default speech at
  ~1000 units: characters replaced by `-` after the first `:`-based index; radio with
  headsets: no garbling within 35000 units.
- C4 Speech bubbles scale with the camera zoom (world space) and fade near the cursor.
- C5 The preference quirk of §7.2: open the box with T, click away with an empty input;
  leave to the main menu and back: is the box open?

## 14. Test plan

Unit tests (hand-written fixtures):
- colour table and type → sound mapping (§2, §12);
- garble amount: same position, beyond range, obstruction rule with a mocked ray and hull
  connectivity, (d + 100) × f (§3.1);
- garble text with a seeded generator: threshold 0.3, ≥ 1 empty, first-colon start index,
  tag removal (§3.2);
- heard text for Default (impediment shortens range), Radio with matching/non-matching
  channels and jammed receivers, impediment extra garbling, dead listener (§3.3); can-hear
  (§3.4);
- player send: prefixes (`r;`, `radio;`, unknown prefix stripped), mode Radio without
  headset → Default, bubble shows the raw text, history store rules (§4.1, §8.4);
- speech queue: delay, incapacitated speaker waits, impediment ≥ 100 drops, identifier
  interval, unset type → radio/default, empty heard text → no chat entry but bubble shown
  (§4.2);
- wifi line uses the raw value (§4.4);
- chat list cap 60/61, stripe colours, entry height, auto-scroll and new-messages button
  logic (§6.1–§6.2);
- pop-up timers (first advances by count ÷ 2, others capped at 1) and positions (§6.3);
- open/close slide and preference rules incl. close-after-send (§7);
- channel panel: set/clamp/pad, presets, memory mode cancel (§9);
- bubble motion: threshold 100, speed clamp, vertical × 0.1, float-up, overlap push of the
  older bubble (§10.3); textless bubble lifetime extension (§10.4).

Parity: screenshot parity of the open chat box with three messages of different types and
of a speech bubble at zoom 1 (C1, C4).

---

## Decisions for the user

None. (The timestamp format is fixed `[HH:mm] ` because the shipped build runs with
invariant globalization.)

## Ledger notes (to apply)

`ledger/gui.toml`:
- `Barotrauma/BarotraumaClient/ClientSource/GUI/ChatBox.cs`: `todo` → `studying`, source
  `reference`, notes "Single-player chat box, pop-ups, keys, channel panel. (spec:
  docs/specs/chat.md §5–§9)".
- `Barotrauma/BarotraumaClient/ClientSource/GUI/SpeechBubble.cs`: `todo` → `studying`,
  "(spec: docs/specs/chat.md §10)".

`ledger/root.toml`:
- `Barotrauma/BarotraumaClient/ClientSource/ChatManager.cs`: `todo` → `studying`, "Input
  history (spec: docs/specs/chat.md §8.4)".

`ledger/networking.toml`:
- `Barotrauma/BarotraumaShared/SharedSource/Networking/ChatMessage.cs`: add to notes "Types,
  colours, garbling, radio choice, hearing (spec: docs/specs/chat.md §2–§3)".

`ledger/characters.toml`:
- `Barotrauma/BarotraumaShared/SharedSource/Characters/AIChatMessage.cs`: `todo` →
  `studying`, "(spec: docs/specs/chat.md §4.2)".
- `Barotrauma/BarotraumaShared/SharedSource/Characters/Character.cs`: add to notes "Speak
  queue, single-player send, can hear, text chat volume (spec: docs/specs/chat.md §3.4, §4)".

## 15. Implementation status (Abyssal)

Code: `crates/abyssal-sim/src/sim/crew/chat.rs` and `crew/mod.rs` (types, colours, garbling,
hearing, radios, speech queue, single-player send), `crates/abyssal-ui/src/hud/crew/chat.rs`
(chat box) and `bubbles.rs` (speech bubbles), client glue `crates/abyssal/src/view/crew.rs`.
Tests: `sim/crew/tests.rs` (colours, sounds, garble amount and text, heard text, can hear,
speech queue), `crates/abyssal-sim/tests/crew.rs`, `abyssal-ui` `hud/crew/tests.rs`
(layout, prefixes, colours, history, pop-ups, open state).

Done: §2 colours and sounds; §3 garbling, radios (equipped chat-linked wifi items; runtime
spawned items use their prefab's wifi values), hearing; §4.1 player lines (prefixes, radio
choice, bubble with the typed text), §4.2 speech queue and send; §5 layout (rect tests);
§6.1 entries (cap, stripes, timestamp, sender colour, wrap, wobble, flash, auto-scroll and
the new-messages button), §6.3 pop-ups; §7 slide, toggle, preference, auto-hide, close
after send; §8.1 keys (T, R, B), §8.2 input colour, §8.4 history; §10.1–§10.3 bubbles in
world space (textless bubbles are tracked but not drawn); §12 message sounds.

§9 radio channel panel (`abyssal-ui` `hud/crew/channel.rs`: arrows, DigitalFont field,
presets, memory mode, jam warning, sounds; channels and presets are stored on the radio
item, also for items spawned at runtime); the §5 mode dropdown is the framework dropdown
dropping above the input. `chatopen` is stored in the settings.

Not done / deviations: §4.3 item speech and §4.4 wifi radio lines (no event
or wifi chat path yet; transmissions are logged); §4.5 conversations (not in test mode);
required contained items of radios (the headset battery) are not checked; the entry height
is timestamp + text + 10 g (the sender button is not counted twice).
