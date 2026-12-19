# Key bindings (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79. Describes the player's key
bindings: the list of bindable game inputs, the default binding of each input and of
the ten inventory slots (including the conversion of the defaults to the active
keyboard layout), the `<keymapping>` and `<inventorykeymapping>` children of
`config_player.xml` (reading, migrations, warnings, writing), binding display names,
and the key code table. Written in our own words; no code copied.

Not covered here: the rest of `config_player.xml` (`settings.md`), the Controls tab
and its rebinding state machine (`settings-menu.md` §6), and how each input is used by
gameplay (future input/character specs).

"Derived" = follows from reading the code, not yet observed in the game. Statements
about .NET or SDL behaviour come from their documented behaviour, not from tests, and
are marked UNVERIFIED where a test in the original is still needed.

Path abbreviations: `S/` = `Barotrauma/BarotraumaShared/SharedSource/`,
`C/` = `Barotrauma/BarotraumaClient/ClientSource/`,
`M/` = `Libraries/MonoGame.Framework/Src/MonoGame.Framework/`.

## Sources

- `S/InputType.cs` (list and order of bindable inputs)
- `S/Settings/GameSettings.cs` (default bindings, layout conversion call, reading
  `keymapping`/`inventorykeymapping`, migrations, duplicate-binding warning, writing,
  key-binding change detection on apply)
- `S/Serialization/XMLExtensions.cs` (parsing a key-or-mouse attribute value, attribute
  lookup, empty values, child element lookup)
- `C/PlayerInput.cs` (binding value type: key or mouse button, mouse button list,
  equality, written form, display names, swapped mouse buttons, held/hit meaning)
- `C/Settings/SettingsMenu.cs` (legacy input set, Reset)
- `C/Settings/DebugConsoleMapping.cs` (other user of the same value format)
- `C/GameMain.cs` (settings are read after the window exists; when deferred warnings
  are shown), `C/Program.cs` (unhandled exceptions at startup)
- `M/Input/Keys.cs` (key names and codes), `M/Input/Keyboard.SDL.cs` (QWERTY position
  → current layout), `M/Input/KeyboardUtil.SDL.cs` (SDL key code / scan code → key),
  `M/SDL/SDLGamePlatform.cs` (key events, SDL initialisation), `M/SDL/SDL2.cs`
- `M/MonoGame.Framework.Windows.NetStandard.csproj`,
  `M/MonoGame.Framework.Linux.NetStandard.csproj`,
  `M/MonoGame.Framework.MacOS.NetStandard.csproj` (all three use the SDL keyboard code)
- Install: `config_player.xml` (observed format, written by the Windows build),
  `x64/SDL2.dll` (file version 2.24.2.0), `Content/Texts/*/` (text keys
  `Input.*`, `InputType.*`, `duplicatebindwarning`, `warning`; present in all 13
  languages)
- External behaviour (documentation, not reference code): SDL 2 keyboard mapping
  (`SDL_GetKeyFromScancode`, key codes vs scan codes); .NET `Enum.TryParse`,
  `int.TryParse`, `System.Version`.

Related specs: `settings.md` (file, value parsing of other groups, writing),
`settings-menu.md` §6 (Controls tab, rebinding, Reset, names), `xml-reading.md`
(attribute lookup), `texts.md` (text lookup and fallback).

## 1. Terms

- **Input type**: one of the 39 named game actions of §2.
- **Binding**: the value bound to an input type or an inventory slot. It is exactly
  one of: a keyboard key (§8), a mouse button (§3.1), or nothing ("unbound").
- **QWERTY default**: the default binding as defined by position on a US QWERTY
  keyboard; the **effective default** is the QWERTY default after layout conversion
  (§4.3).
- **Key code**: the numeric value of a key in §8 (Windows virtual-key numbering).

## 2. Input types and their defaults

Order is fixed; the index is the value used for the write order (§5.7). Names are
written in the file exactly as below (case matters when reading, §5.2). Label text key
in the menu: `InputType.<name>`.

"Conv." = the QWERTY default is a letter key and goes through layout conversion (§4.3).
"Legacy" = shown dimmed in the Controls tab (`settings-menu.md` §6.2) and subject to
the clearing rules of §5.5; legacy inputs still work when bound.

| # | Input type | QWERTY default | Conv. | Legacy |
|---|---|---|---|---|
| 0 | `Select` | mouse `PrimaryMouse` | | |
| 1 | `Use` | `E` | yes | |
| 2 | `Aim` | mouse `SecondaryMouse` | | |
| 3 | `Up` | `W` | yes | |
| 4 | `Down` | `S` | yes | |
| 5 | `Left` | `A` | yes | |
| 6 | `Right` | `D` | yes | |
| 7 | `Attack` | `R` | yes | |
| 8 | `Run` | `LeftShift` | | |
| 9 | `ToggleRun` | unbound | | |
| 10 | `Crouch` | `LeftControl` | | |
| 11 | `InfoTab` | `Tab` | | |
| 12 | `Chat` | unbound | | yes |
| 13 | `RadioChat` | unbound | | yes |
| 14 | `CrewOrders` | `C` | yes | |
| 15 | `Ragdoll` | `Space` | | |
| 16 | `Health` | `H` | yes | |
| 17 | `Grab` | `G` | yes | |
| 18 | `DropItem` | unbound | | |
| 19 | `SelectNextCharacter` | `Z` | yes | |
| 20 | `SelectPreviousCharacter` | `X` | yes | |
| 21 | `Voice` | `V` | yes | |
| 22 | `RadioVoice` | unbound | | yes |
| 23 | `LocalVoice` | unbound | | yes |
| 24 | `Deselect` | mouse `SecondaryMouse` | | |
| 25 | `Shoot` | mouse `PrimaryMouse` | | |
| 26 | `Command` | mouse `MiddleMouse` | | |
| 27 | `ContextualCommand` | `LeftShift` | | |
| 28 | `ToggleInventory` | `Q` | yes | |
| 29 | `TakeOneFromInventorySlot` | `LeftControl` | | |
| 30 | `TakeHalfFromInventorySlot` | `LeftShift` | | |
| 31 | `NextFireMode` | `M` | yes | |
| 32 | `PreviousFireMode` | `N` | yes | |
| 33 | `ActiveChat` | `T` | yes | |
| 34 | `ToggleChatMode` | `R` | yes | |
| 35 | `ChatBox` | `B` | yes | |
| 36 | `ShowInteractionLabels` | `LeftAlt` | | |
| 37 | `ScrollUp` | mouse `MouseWheelUp` | | |
| 38 | `ScrollDown` | mouse `MouseWheelDown` | | |

Notes:

- Shared defaults are intentional: `Select`/`Shoot` (primary mouse), `Aim`/`Deselect`
  (secondary mouse), `Run`/`ContextualCommand`/`TakeHalfFromInventorySlot` (left
  Shift), `Crouch`/`TakeOneFromInventorySlot` (left Ctrl), `Attack`/`ToggleChatMode`
  (R). Bindings are never checked for conflicts except the load-time warning of §5.6.
- "Unbound" is written `None` (§5.7).
- Legacy inputs: `Chat`/`RadioChat` were replaced by `ActiveChat` + `ToggleChatMode`;
  `LocalVoice`/`RadioVoice` are push-to-talk keys that force local or radio voice
  mode (derived), next to the general `Voice`. All four default to unbound.
- No platform has different defaults: there is no macOS-, Linux- or Windows-specific
  default table (macOS differs only in hard-coded Ctrl shortcuts, which use the
  Command key there; not bindings, out of scope). The only per-machine difference is
  the layout conversion (§4.3) and the swapped-mouse handling on Windows (§3.1, §6).

### 2.1 Inventory slots

Ten slot bindings, slot index 0…9 (menu label `inventoryslotkeybind` with
`[slotnumber]` = index + 1). Defaults: `D1`, `D2`, `D3`, `D4`, `D5`, `D6`, `D7`, `D8`,
`D9`, `D0` (the number-row keys 1…9, 0). These are **not** layout-converted (§4.5
explains why that still works on AZERTY).

## 3. Binding values

A binding holds a key and a mouse button; at most one of them is set:

- key binding: key = a §8 key code, mouse button = none;
- mouse binding: key = `None` (0), mouse button = one of §3.1;
- unbound: key `None` and mouse button none.

Two bindings are **equal** when both the key and the mouse button are equal. A key
code that is not a named member of §8 (e.g. 300) is a valid, distinct key binding that
can never be pressed.

### 3.1 Mouse buttons

| Name (as written) | Number | Physical button | Menu text key |
|---|---|---|---|
| `None` | −1 | (no mouse button) | – |
| `PrimaryMouse` | 0 | left (logical primary) | `Input.LeftMouse` (see §6) |
| `SecondaryMouse` | 1 | right (logical secondary) | `Input.RightMouse` (see §6) |
| `MiddleMouse` | 2 | middle | `Input.MiddleMouse` |
| `MouseButton4` | 3 | extra button 1 ("back") | `Input.MouseButton4` |
| `MouseButton5` | 4 | extra button 2 ("forward") | `Input.MouseButton5` |
| `MouseWheelUp` | 5 | wheel scrolled up | `Input.MouseWheelUp` |
| `MouseWheelDown` | 6 | wheel scrolled down | `Input.MouseWheelDown` |

The numbers matter only for the numeric parsing quirk in §5.3 (they cannot be written
as plain integers).

### 3.2 Meaning at runtime (derived)

Each binding answers two questions per frame, both false while game input is
disabled:

- **held**: key → the key is down; mouse button → the button is pressed; wheel up/down
  → the wheel moved in that direction since the previous frame (by any amount);
  unbound → never.
- **hit** (one-shot): key → the key went **down** this frame (was up the previous
  frame); mouse buttons → a **click**, i.e. the button was pressed the previous frame
  and is released this frame (so mouse-bound actions fire on release, key-bound ones
  on press); wheel → same as held; unbound → never.

A key is "down" if the platform reported it pressed, after the key-event mapping of
§4.4: the binding names the key by the character it produces on the active layout,
with a fall-back to the physical position for keys whose character has no §8 key.

## 4. Defaults and keyboard layout conversion

### 4.1 Where defaults are used

The effective defaults (§2 table after conversion, plus §2.1) are computed afresh,
from the layout that is active at that moment, each time they are needed:

1. at startup, as the base onto which the file's bindings are read (§5.2); every input
   type missing from the file therefore gets the effective default of the startup
   layout, and the first-run file is written with those values;
2. when the player presses **Reset** in the Controls tab (`settings-menu.md` §6.4);
3. by the fire-mode migration (§5.5), which compares against converted old defaults.

Bindings read from the file are never converted: the conversion applies only to
defaults. Switching the system layout later does not change stored bindings.

The settings are read after the game window (and therefore SDL video and its keyboard
map) is initialised, so the startup conversion sees the real layout (derived).

### 4.2 Which keys are converted

Only the 26 letter keys `A`…`Z`. Every other key (`LeftShift`, `Space`, `Tab`,
`LeftControl`, `LeftAlt`, digits, …), unbound, and every mouse binding is used as is.

### 4.3 Conversion rule

For a letter key, take the physical key that carries that letter on a US QWERTY
keyboard (its USB HID / SDL scan code: `A` = 4, `B` = 5, … `Z` = 29, in alphabetical
order), and ask SDL which key code the **active layout** assigns to that physical key.
Map that key code to a §8 key with the character table of §4.4. If the table has no
entry for it (e.g. a Cyrillic or accented letter), use the letter of that physical
position on QWERTY instead (scan code 4…29 → `A`…`Z`). The result is therefore never
unbound, but may be a non-letter key (e.g. `OemComma`).

### 4.4 SDL key code → key table

Used by the conversion and by every key press/release event. SDL key codes of
printable keys are the Unicode code point of the unshifted character; letters arrive
lower case.

| Character (code point) | Key |
|---|---|
| Backspace (8), Tab (9), Return (13), Escape (27), Space (32), Delete (127) | `Back`, `Tab`, `Enter`, `Escape`, `Space`, `Delete` |
| `a`…`z` (97–122) | `A`…`Z` |
| `0`…`9` (48–57) | `D0`…`D9` |
| `'` (39) | `OemQuotes` |
| `+` (43) | `Add` |
| `,` (44) | `OemComma` |
| `-` (45) | `OemMinus` |
| `.` (46) | `OemPeriod` |
| `/` (47) | `OemQuestion` |
| `;` (59) | `OemSemicolon` |
| `<` (60) | `OemBackslash` |
| `=` (61) | `OemPlus` |
| `[` (91) | `OemOpenBrackets` |
| `\` (92) | `OemPipe` |
| `]` (93) | `OemCloseBrackets` |
| `` ` `` (96) | `OemTilde` |
| AZERTY extras: `²` (178), `)` (41), `$` (36), `ù` (249), `*` (42), `:` (58), `!` (33) | `OemTilde`, `OemMinus`, `Add`, `OemQuotes`, `OemPipe`, `OemPeriod`, `OemQuestion` |

Non-printable keys have SDL key code = 2^30 + SDL scan code. By scan code:

| SDL scan code | Key |
|---|---|
| 57 | `CapsLock` |
| 58–69 | `F1`–`F12` |
| 70, 71, 72 | `PrintScreen`, `Scroll`, `Pause` |
| 73, 74, 75 | `Insert`, `Home`, `PageUp` |
| 77, 78 | `End`, `PageDown` |
| 79, 80, 81, 82 | `Right`, `Left`, `Down`, `Up` |
| 83 | `NumLock` |
| 84, 85, 86, 87, 88 | `Divide`, `Multiply`, `Subtract`, `Add`, `Enter` (keypad) |
| 89–97, 98 | `NumPad1`–`NumPad9`, `NumPad0` |
| 99 | `Decimal` |
| 101 | `Apps` |
| 104–115 | `F13`–`F24` |
| 127, 128, 129 | `VolumeMute`, `VolumeUp`, `VolumeDown` |
| 216 | `OemClear` |
| 220 | `Decimal` |
| 224–227 | `LeftControl`, `LeftShift`, `LeftAlt`, `LeftWindows` |
| 228–231 | `RightControl`, `RightShift`, `RightAlt`, `RightWindows` |
| 258–261 | `MediaNextTrack`, `MediaPreviousTrack`, `MediaStop`, `MediaPlayPause` |
| 262, 263 | `VolumeMute`, `SelectMedia` |
| 265 | `LaunchMail` |
| 268–274 | `BrowserSearch`, `BrowserHome`, `BrowserBack`, `BrowserForward`, `BrowserStop`, `BrowserRefresh`, `BrowserFavorites` |
| 282 | `Sleep` |

Anything else maps to no key. For key **events** (not for the conversion), an
unmapped key code falls back to the physical scan code with this smaller table:
4–29 → `A`–`Z`, 30–38 → `D1`–`D9`, 39 → `D0`, 40 `Enter`, 41 `Escape`, 42 `Back`,
43 `Tab`, 44 `Space`, 79–82 → `Right`, `Left`, `Down`, `Up`, 224–231 → the modifier
keys as above. A key still unmapped after that is ignored (cannot be bound or used).

Consequences: keys of §8 that are not produced by either table (e.g. `Select`,
`Print`, `Help`, `Separator`, `Oem8`, `Kana`, `LaunchApplication1`) cannot be bound in
the menu; they can be written in the file, are kept, and never fire.

### 4.5 Platform notes

- **All desktop platforms use the same SDL-based code** (Windows, Linux, macOS builds
  of the bundled MonoGame all compile the SDL keyboard files). The difference between
  platforms is only what SDL reports as the layout's key code for a physical key.
- The Windows install ships SDL 2.24.2. The SDL version shipped with the Linux and
  macOS builds is **UNVERIFIED** (check `libSDL2*.so` / the macOS bundle of a Linux/Mac
  install).
- **Number row**: SDL 2 always reports the number-row keys as the digits `0`…`9`
  regardless of layout (so on AZERTY the unshifted `&`, `é`, `"`, `'`, … keys still
  give `D1`, `D2`, …). This is why inventory defaults need no conversion.
  **UNVERIFIED** for SDL 2.24: verify by switching Windows/Linux to French AZERTY,
  rebinding an input in the Controls tab, and pressing the key labelled `4`/`'`;
  expected name "4", not `OemQuotes`.
- **Windows** (derived from SDL 2 behaviour, UNVERIFIED in game): SDL builds its key
  map from the layout's virtual-key assignment of each scan code; letter keys yield
  the Latin letter of the layout (AZERTY, QWERTZ, Dvorak swap letters as expected). On
  non-Latin layouts (Russian, Greek, …) the letter keys still report Latin letters, so
  the result equals QWERTY.
- **Linux X11/Wayland** (derived, UNVERIFIED): SDL takes the character of the
  layout's keysym. On non-Latin layouts that is a non-Latin letter, which §4.4 does not
  know, so the QWERTY fall-back applies and the result again equals QWERTY. Latin
  layouts behave as on Windows.
- **Layout used**: the layout active for the game at the moment of computation (§4.1).
  With several layouts installed, the startup result depends on which one is active
  when the game starts. Whether SDL refreshes its key map when the layout is switched
  while the game runs (which would affect Reset) is **UNVERIFIED**; verify by switching
  QWERTY → AZERTY with the game open, pressing Reset, and checking `Up`.

### 4.6 Worked examples (derived, UNVERIFIED in game)

Only inputs whose effective default differs from QWERTY are listed.

| Layout | Changed effective defaults |
|---|---|
| US/UK QWERTY, Russian ЙЦУКЕН, other non-Latin | none |
| German QWERTZ | `SelectNextCharacter` = `Y` |
| French AZERTY | `Up` = `Z`, `Left` = `Q`, `ToggleInventory` = `A`, `SelectNextCharacter` = `W`, `NextFireMode` = `OemComma` |
| US Dvorak | `Use` = `OemPeriod`, `Up` = `OemComma`, `Down` = `O`, `Right` = `E`, `Attack` = `P`, `ToggleChatMode` = `P`, `CrewOrders` = `J`, `Health` = `D`, `Grab` = `I`, `SelectNextCharacter` = `OemSemicolon`, `SelectPreviousCharacter` = `Q`, `Voice` = `K`, `ToggleInventory` = `OemQuotes`, `PreviousFireMode` = `B`, `ActiveChat` = `Y`, `ChatBox` = `X` |

Because key events also identify keys by the produced character (§4.4), these
converted defaults keep the physical WASD-style positions of the QWERTY defaults.

## 5. File format: `<keymapping>` and `<inventorykeymapping>`

### 5.1 Shape

Both are children of the root `<config>` of `config_player.xml` (`settings.md` §1),
written after `submarinesettings` and before `editorimages`. Every binding is an
attribute; there are no child elements. Example (hand-written, abbreviated):

```xml
<keymapping
  Select="PrimaryMouse"
  Use="E"
  ToggleRun="None"
  ScrollDown="MouseWheelDown" />
<inventorykeymapping
  slot0="D1"
  slot9="D0" />
```

The root attribute `version` (the game version that wrote the file) is read only for
the migration in §5.5.

### 5.2 Reading `<keymapping>`

1. Start from the effective defaults (§4.1) for all 39 input types.
2. Find every child of `<config>` whose name equals `keymapping` ignoring case, in
   document order. Process each element's attributes in document order.
3. An attribute counts only if its local name is **exactly** (case-sensitive) one of
   the §2 names. Other attributes (wrong case such as `select`, unknown names) are
   ignored without a message.
4. For a counted attribute, the value is looked up again **by name ignoring case**,
   first match in document order (`xml-reading.md` §2). Normally that is the attribute
   itself; if the element also has a differently-cased duplicate earlier (e.g.
   `select="E" Select="R"`), the earlier one's value is used for `Select` (derived
   quirk).
5. The value is parsed by §5.3 with the current binding of that input as fall-back,
   and becomes the binding. The input is recorded as **saved by the player**.
6. The same input type appearing in two `<keymapping>` elements makes loading throw an
   exception, which is unhandled at startup: the game crashes with a crash report
   (derived; UNVERIFIED in game).
7. Then the adjustments of §5.5 and the warning of §5.6 run.

Missing `<keymapping>` element, or an empty one: all inputs keep effective defaults,
then §5.5 still applies (it is a no-op for defaults except the fire-mode rule, which
also leaves defaults unchanged).

### 5.3 Parsing a binding value

The same parser is used for `<keymapping>`, `<inventorykeymapping>` and the `key`
attribute of `<debugconsolemapping>` entries. Given a value string and a fall-back
binding, try in order and stop at the first success:

1. **Empty value** (`""`): replaced by the written form (§5.7) of the fall-back, which
   then parses back to the fall-back. So empty = keep the fall-back.
2. **Key**, .NET enum parsing of §8, **ignoring case**: a key name in any letter case
   (`leftshift`, `d1`); surrounding whitespace allowed; **any integer** within 32-bit
   range (`"65"` → `A`, `"0"` → unbound key `None`, `"300"` → undefined key code 300,
   `"-1"` → key code −1); comma-joined names are combined bitwise
   (`"A, B"` → 65|66 = 67 = `C`). `None` therefore means unbound.
3. **Mouse button by name**, .NET enum parsing **case-sensitive**: exactly
   `PrimaryMouse`, `SecondaryMouse`, `MiddleMouse`, `MouseButton4`, `MouseButton5`,
   `MouseWheelUp`, `MouseWheelDown` (whitespace and comma-joined names allowed as
   above; a combination may produce an undefined button number, which then never
   fires). `primarymouse` fails here.
4. **Mouse button by number**: the value parses as an integer with the permissive
   invariant-culture rules of `settings.md` §2 (int) and is one of −1…6. Plain
   integers never get here (step 2 takes them as key codes); only forms such as
   `"1.0"`, `"(1)"` or `"1e0"` do (derived).
5. **Legacy names**, case-insensitive, exact (no trimming): `LeftMouse` → primary
   (secondary if the system swaps mouse buttons, Windows only); `RightMouse` →
   secondary (primary if swapped).
6. Otherwise: the fall-back binding, silently (no log, no error).

.NET details in steps 2–4 (whitespace, numeric forms, comma lists) follow the
documented .NET behaviour and are **UNVERIFIED** in game; verify each with a
hand-edited `config_player.xml` and the Controls tab.

### 5.4 Reading `<inventorykeymapping>`

1. Start from the defaults of §2.1.
2. For every child named `inventorykeymapping` (ignoring case), in document order: for
   each slot index 0…9, look up attribute `slot<index>` **ignoring case** (first match)
   and parse it by §5.3 with the slot's current binding as fall-back. A missing
   attribute keeps the current binding. A later element overrides an earlier one
   slot by slot; duplicates do not crash.
3. Attributes other than `slot0`…`slot9` (e.g. `slot10`) are ignored.

There are no migrations and no warnings for inventory bindings.

### 5.5 Adjustments after reading `<keymapping>`

Applied in this order, after all attributes are read. "Present" = an attribute with
that exact name was counted in §5.2, whatever its value.

1. **Old chat bindings**: if `ActiveChat` is not present, `Chat` and `RadioChat` are
   set to unbound (even if the file bound them).
2. **Old voice bindings**: if `RadioVoice` is not present, `LocalVoice` and
   `RadioVoice` are set to unbound.
3. **Fire-mode migration**: if the root `version` is lower than `1.15.12`:
   - `PreviousFireMode` is reset to its effective default if it currently equals
     `MouseWheelDown` or the layout-converted `F`;
   - `NextFireMode` is reset to its effective default if it currently equals
     `MouseWheelUp` or the layout-converted `G`.
   A reset input becomes "game-bound" for §5.6.

Version rules (.NET `System.Version`, derived): missing or empty `version` → `0.0.0`
(migration runs). Components are compared left to right; a missing third/fourth
component counts as lower than 0, so `1.15.12` and `1.15.12.0` do **not** migrate,
`1.15.11.9` does. A value that is not 2–4 dot-separated non-negative integers (e.g.
`1`, `abc`) throws at startup → crash (UNVERIFIED in game; also unverified whether
surrounding whitespace is accepted).

### 5.6 Duplicate-binding warning

Purpose: tell the player when a newly introduced or migrated default collides with a
binding they chose.

- **Game-bound** inputs: those not present in the file, plus those reset by the
  fire-mode migration.
- **Player-bound** inputs: those present in the file and not game-bound.
- For each game-bound input whose final binding is not unbound: compare it with the
  final binding of each player-bound input (equality of §3). Skip the pair when the
  game-bound input is `ContextualCommand` and the player-bound one is `Run` or
  `TakeHalfFromInventorySlot` (long-standing shared Shift default). On the first equal
  pair, queue one warning for that game-bound input and stop checking it.
- Queued warnings are shown when loading finishes (after the main menu is selected and
  after Steam initialisation error boxes): a message box titled with text `warning`,
  body `duplicatebindwarning` with `[defaultbind]` = the game-bound input's label
  (`inputtype.<name>`), `[savedbind]` = the player-bound input's label, `[key]` = the
  binding's display name (§6); each replacement is wrapped in ASCII double quotes.
  One box per colliding game-bound input. Order: game-bound inputs in §2 order, then
  migrated ones; player-bound candidates in file attribute order (derived from .NET
  collection ordering; UNVERIFIED).
- Bindings are **not** changed by the warning. Example: a file without
  `ToggleChatMode` but with `Attack="R"` warns that `ToggleChatMode` (R) overlaps
  `Attack`.

### 5.7 Writing

On every save of `config_player.xml` (`settings.md` §8):

- `<keymapping>`: one attribute per input type, all 39, in §2 index order, name as in
  §2. `<inventorykeymapping>`: `slot0`…`slot9` in order.
- Value: a key binding → the §8 key name (`LeftShift`, `D1`, `OemTilde`), or the
  decimal number for an undefined key code; unbound → `None`; a mouse binding → the
  §3.1 name (`PrimaryMouse`; an undefined button number is written as its number).
  Legacy `LeftMouse`/`RightMouse` are never written; they become
  `PrimaryMouse`/`SecondaryMouse` (or swapped, §5.3).
- Unknown attributes and extra `keymapping`/`inventorykeymapping` elements are not
  preserved: each is written once, from scratch.
- Observed: the 1.15.40.0 Windows build writes exactly the §2 order with
  `Select="PrimaryMouse"` first and `ScrollDown="MouseWheelDown"` last.
- Both elements are client-only: the dedicated server does not read them, and a save
  made by the dedicated server omits them (derived). If a server shares the
  directory, the next client start falls back to defaults, with §5.5 rules 1–2 being
  no-ops and no warnings (UNVERIFIED).

### 5.8 Error and edge cases (summary)

| Case | Result |
|---|---|
| No `<keymapping>` / `<inventorykeymapping>` | effective defaults |
| Attribute with unknown or wrong-case input name | ignored |
| Same input in two `<keymapping>` elements | crash at startup (derived) |
| Value empty, unparseable, or wrong-case mouse name | previous value kept (default) |
| Plain integer value | key with that code (never a mouse button) |
| `LeftMouse` / `RightMouse` | primary / secondary mouse (swapped on Windows if the system swaps) |
| Undefined key code | kept, never fires, written back as the number |
| `ActiveChat` absent | `Chat`, `RadioChat` unbound |
| `RadioVoice` absent | `LocalVoice`, `RadioVoice` unbound |
| `version` < 1.15.12 | fire-mode migration |
| Malformed `version` | crash at startup (derived) |
| New default collides with a saved binding | warning box after loading, bindings unchanged |

## 6. Display names

Complements `settings-menu.md` §6.5, which lists the rules; additions here:

- `D0`…`D9` → the digit only; other keys → the §8 name exactly; an undefined key code
  → its decimal number; unbound → `None`. Not localized.
- Mouse: primary → text `Input.LeftMouse`, secondary → `Input.RightMouse`; on Windows,
  if the system swaps the mouse buttons (checked once at startup), primary uses
  `Input.RightMouse` and secondary `Input.LeftMouse`. Other buttons → `Input.<name>`
  of §3.1. An undefined button number → text key `Input.<number>`, which does not
  exist (fallback per `texts.md`).
- The same names are inserted wherever game texts contain a `[key]`-style placeholder
  for a binding (item messages, HUD tooltips, hints). Changing a game-input binding
  through Apply re-builds item messages that show key names (`settings.md` §10);
  changing only inventory bindings does not.

## 7. Changing bindings

Rebinding, Reset and Apply are specified in `settings-menu.md` §6.3, §6.4 and
`settings.md` §10. Data rules:

- Setting one binding replaces only that input's (or slot's) value.
- Reset replaces all 39 input bindings with the effective defaults of the layout
  active at that moment and the 10 slots with §2.1.
- Nothing is saved to the file until the settings are applied and saved.

## 8. Key table

Names and codes of every key (MonoGame `Keys`, i.e. Windows virtual-key codes). Used
for parsing (§5.3), writing (§5.7), display (§6) and for "lowest key code wins" while
rebinding (`settings-menu.md` §6.3). Names are case-insensitive on read and written
exactly as below. Codes are decimal.

| Code | Name | Code | Name | Code | Name |
|---|---|---|---|---|---|
| 0 | `None` | 8 | `Back` | 9 | `Tab` |
| 13 | `Enter` | 19 | `Pause` | 20 | `CapsLock` |
| 21 | `Kana` | 25 | `Kanji` | 27 | `Escape` |
| 28 | `ImeConvert` | 29 | `ImeNoConvert` | 32 | `Space` |
| 33 | `PageUp` | 34 | `PageDown` | 35 | `End` |
| 36 | `Home` | 37 | `Left` | 38 | `Up` |
| 39 | `Right` | 40 | `Down` | 41 | `Select` |
| 42 | `Print` | 43 | `Execute` | 44 | `PrintScreen` |
| 45 | `Insert` | 46 | `Delete` | 47 | `Help` |
| 48–57 | `D0`–`D9` | 65–90 | `A`–`Z` | 91 | `LeftWindows` |
| 92 | `RightWindows` | 93 | `Apps` | 95 | `Sleep` |
| 96–105 | `NumPad0`–`NumPad9` | 106 | `Multiply` | 107 | `Add` |
| 108 | `Separator` | 109 | `Subtract` | 110 | `Decimal` |
| 111 | `Divide` | 112–135 | `F1`–`F24` | 144 | `NumLock` |
| 145 | `Scroll` | 160 | `LeftShift` | 161 | `RightShift` |
| 162 | `LeftControl` | 163 | `RightControl` | 164 | `LeftAlt` |
| 165 | `RightAlt` | 166 | `BrowserBack` | 167 | `BrowserForward` |
| 168 | `BrowserRefresh` | 169 | `BrowserStop` | 170 | `BrowserSearch` |
| 171 | `BrowserFavorites` | 172 | `BrowserHome` | 173 | `VolumeMute` |
| 174 | `VolumeDown` | 175 | `VolumeUp` | 176 | `MediaNextTrack` |
| 177 | `MediaPreviousTrack` | 178 | `MediaStop` | 179 | `MediaPlayPause` |
| 180 | `LaunchMail` | 181 | `SelectMedia` | 182 | `LaunchApplication1` |
| 183 | `LaunchApplication2` | 186 | `OemSemicolon` | 187 | `OemPlus` |
| 188 | `OemComma` | 189 | `OemMinus` | 190 | `OemPeriod` |
| 191 | `OemQuestion` | 192 | `OemTilde` | 202 | `ChatPadGreen` |
| 203 | `ChatPadOrange` | 219 | `OemOpenBrackets` | 220 | `OemPipe` |
| 221 | `OemCloseBrackets` | 222 | `OemQuotes` | 223 | `Oem8` |
| 226 | `OemBackslash` | 229 | `ProcessKey` | 242 | `OemCopy` |
| 243 | `OemAuto` | 244 | `OemEnlW` | 246 | `Attn` |
| 247 | `Crsel` | 248 | `Exsel` | 249 | `EraseEof` |
| 250 | `Play` | 251 | `Zoom` | 253 | `Pa1` |
| 254 | `OemClear` | | | | |

Ranges expand in order (`D0` = 48 … `D9` = 57; `A` = 65 … `Z` = 90; `NumPad0` = 96 …
`NumPad9` = 105; `F1` = 112 … `F24` = 135). No two names share a code; codes not in
the table are "undefined" (§3).

## 9. Notes for abyssal

- Key identity must follow §4.4 (character first, physical fall-back), otherwise
  stored bindings from the original mean different physical keys in abyssal. The
  layout query needs the windowing layer to expose "key code for scan code on the
  active layout"; record the chosen API in the platform crate's docs.
- The two crash cases (§5.2 step 6, malformed `version`) must not crash abyssal
  (AGENTS.md §3). Suggested handling, to be confirmed by the user: log an error,
  treat a repeated input as "later wins", treat a malformed version as `0.0.0`; the
  file stays readable by the original only if it is rewritten in the §5.7 form.
- The original drops unknown attributes here on save (§5.7). Matching that keeps the
  file identical to what the original writes; preserving them would be harmless to
  the original but differ in bytes. Decision belongs to the settings-writer ADR.
- The parser must keep undefined key codes and write them back as numbers so that a
  round trip does not change the file.

## 10. Test plan

Hand-written fixtures only (our own minimal `config_player.xml` snippets).

Unit tests (no install):

1. Input type list: 39 names in §2 order; legacy set = `Chat`, `RadioChat`,
   `RadioVoice`, `LocalVoice`.
2. Defaults with an identity layout (QWERTY stub): every row of §2 and §2.1.
3. Layout conversion with stub layouts: AZERTY, QWERTZ, Dvorak, a Cyrillic layout
   (unknown characters → QWERTY fall-back) → the §4.6 table; non-letter and mouse
   defaults unchanged.
4. Value parser (§5.3), one case each: `E`, `leftshift`, `d1`, `None`, `""` (keeps
   fall-back), `65`, `0`, `300`, `A, B`, `PrimaryMouse`, `primarymouse` (fall-back),
   `MouseWheelDown`, `1.0` (secondary mouse), `LeftMouse`, `rightmouse`, with and
   without swapped buttons, `garbage` (fall-back).
5. `<keymapping>` reading: wrong-case attribute name ignored; differently-cased
   duplicate attribute value quirk (§5.2 step 4); missing inputs → effective defaults;
   two elements with distinct inputs merge; same input twice → reported error (not a
   panic).
6. Adjustments (§5.5): file without `ActiveChat` but `Chat="T"` → `Chat` unbound; file
   without `RadioVoice` but `LocalVoice="F"` → unbound; version `1.15.11.0` with
   `NextFireMode="MouseWheelUp"`/`PreviousFireMode="F"` → `M`/`N`; version
   `1.15.12` and `1.15.12.0` → unchanged; missing version → migrates; player choice
   `NextFireMode="K"` with old version → unchanged.
7. Warning (§5.6): no `ToggleChatMode`, `Attack="R"` → one warning with the right
   placeholders; no `ContextualCommand`, `Run="LeftShift"` → no warning; migrated
   `NextFireMode` = `M` colliding with a player `Use="M"` → warning.
8. `<inventorykeymapping>`: `SLOT3="F"` accepted (case-insensitive); `slot10` ignored;
   two elements override slot by slot.
9. Writing: attribute order and values match §5.7 byte for byte against a
   hand-written expected snippet, including `None`, a mouse binding and an undefined
   key code; read → write → read is stable.
10. Display names (§6): digits, `OemTilde`, undefined code, each mouse button text
    key, swapped labels.

Parity tests (`#[ignore]`, `ABYSSAL_GAME_DIR`):

- Read the install's `config_player.xml` and write it back; the `keymapping` and
  `inventorykeymapping` elements must be byte-identical.
- Manual checks in the original to clear UNVERIFIED points: §4.5 number row on AZERTY,
  layout switch + Reset, Linux non-Latin layout defaults; §5.2 step 6 and malformed
  `version` crash; §5.3 exotic numeric forms; §5.6 message box order.
