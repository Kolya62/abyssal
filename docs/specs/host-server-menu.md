# Host Server panel (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79. Describes the main menu's
**Host Server** panel in full: how it is built, where its initial values come from,
how every field reacts to input, what the Start button checks and which arguments it
would pass to the dedicated server, and the GUI components the panel needs that
`gui-layout.md` does not cover yet (text box editing, the max-players stepper, the
arrow toggle buttons, the sloped name tag). Written in our own words; no code copied.
"Derived" = follows from reading the code and the data, not yet seen on screen.

This spec deepens `main-menu.md` §5.8 (overview) and relies on `main-menu.md` §5.2
(opening steps), §5.3 (panel frame), §7 (resolution change) and §9 (Escape). Generic
rules (rect transforms, layout groups, stretching, states, colours, drawing, tooltips,
message boxes, sounds) are in `gui-layout.md`; styles, fonts, GUI scale and named
colours in `ui-style.md`; text lookup in `texts.md` (server languages: §5.1);
attribute parsing in `xml-reading.md`; content files in `content-packages.md`.

Path abbreviations: `C/` = `Barotrauma/BarotraumaClient/ClientSource/`,
`S/` = `Barotrauma/BarotraumaShared/SharedSource/`,
`D/` = `Barotrauma/BarotraumaServer/ServerSource/`.

## Sources

- `C/Screens/MainMenuScreen/MainMenuScreen.cs` (panel frame, field creation, play-style
  switching, executable list refresh on opening, max-players buttons, start checks,
  hash wait, process launch, resolution-change rebuild)
- `C/GUI/GUITextBox.cs` (text box: focus, caret, selection, editing keys, clipboard,
  undo, max length, masking, flash)
- `C/GUI/GUITextBlock.cs` (censoring, overflow clip, caret positions, height from text)
- `C/GUI/GUIDropDown.cs`, `C/GUI/GUIListBox.cs` (item add/select/remove, list size)
- `C/GUI/GUIButton.cs`, `C/GUI/GUITickBox.cs`, `C/GUI/GUIImage.cs`, `C/GUI/GUIFrame.cs`,
  `C/GUI/GUIComponent.cs` (flash), `C/GUI/GUIMessageBox.cs`, `C/GUI/ComponentStyle.cs`,
  `C/GUI/GUIStyle.cs` (style lookup, first sprite of a state)
- `C/EventInput/KeyboardDispatcher.cs`, `C/EventInput/EventInput.cs` (keyboard focus,
  text/command/special key routing)
- `C/GameMain.cs` (Escape handling)
- `C/Utils/ToolBox.cs` (single-line truncation with `...`)
- `C/Networking/ChildServerRelay.cs` (extra arguments added when the process starts)
- `S/Memento.cs` (undo/redo history)
- `S/Networking/NetConfig.cs` (player limit, server name limit, default port)
- `S/Networking/ServerSettings.cs` (play-style enum and order, settings file name,
  property defaults)
- `S/Settings/ServerLanguageOptions.cs` (server language list, mapping)
- `S/ForbiddenWordFilter.cs` (forbidden server names)
- `S/ContentManagement/ContentFile/ServerExecutableFile.cs`,
  `S/ContentManagement/ContentPackageManager.cs` (enabled package order)
- `S/Text/LocalizedString/AddedPunctuationLString.cs` (`label: value` joining)
- `S/Serialization/XMLExtensions.cs` (document loading, int/bool/enum getters)
- `D/GameMain.cs`, `D/Networking/ServerSettings.cs` (only to document what the server
  does with the arguments and where it writes `serversettings.xml`)
- Install: `Content/UI/Server/PlayStyles.xml`, `Content/UI/style.xml`,
  `Content/ContentPackages/Vanilla.xml` (registers `PlayStyles.xml` as a `UIStyle`),
  `Data/languageoptions.xml`, `Data/forbiddenwordlist.txt`, `Content/Texts/<Language>/*.xml`

Out of scope (networking specs, later): the dedicated server itself, the pipe relay
protocol, the client connection and lobby, submarine hash calculation, the in-lobby
server settings. `GUINumberInput` is **not** used by this panel (max players is a
text box between two buttons, §3.8) and is not specced here.

## 1. Lifecycle

- The panel frame (`main-menu.md` §5.3: relative size 0.42 × 0.78 of the root, min
  420×480, max 1400×1800, style `GUIFrame`, hidden at start) is created with the main
  menu. Its content is built right after the frame (before the Tutorials frame) and
  **rebuilt from scratch** on every resolution change (`main-menu.md` §7): all children
  of the frame are removed and the build (§3) runs again, re-reading the settings file
  (§2). Unsaved edits (name, password, play style, tick boxes…) are lost.
- Nothing else rebuilds it: language changes and content-package changes do not (§7.2).
- Opening the panel (Host Server button, `main-menu.md` §5.2): if the
  `tutorialskipwarning` flag is on, the tutorial warning is shown instead. Otherwise the
  server-executable list is refreshed (§5.5) and the frame is shown. Opening does **not**
  rebuild or re-read anything else, so values edited earlier in the session stay.
- The Host Server navigation button is enabled only while Steam is initialised
  (`main-menu.md` §4.5); Abyssal's policy is open (`main-menu.md` §11 item 7).
- Leaving the panel (selecting another one, leaving the screen) only hides the frame.

## 2. Initial values: `serversettings.xml`

### 2.1 Location and loading

- File name `serversettings.xml`, opened by a **relative path**, i.e. in the process's
  working directory. The game is normally started with the install folder as working
  directory, so this is `<install>/serversettings.xml`. (The shipped install has no such
  file until a server has been hosted once.)
- Loaded with the usual XML reader (`xml-reading.md` §1) but **silently**: a missing,
  unreadable or malformed file, or one without a root element, gives no message; the
  panel then uses an empty `serversettings` element, i.e. all defaults. The root
  element's name is not checked.
- Only attributes of the root element are read; attribute names are matched
  case-insensitively (`xml-reading.md` §2).

### 2.2 Attributes read

| Attribute | Getter (`xml-reading.md`) | Default when absent | Used for |
|---|---|---|---|
| `ServerName` | string | empty | name box (§5.1). The server's legacy `name` attribute is **not** consulted here. |
| `password` | string | empty | password box (§5.3) |
| `IsPublic` | bool | **true** | public tick box |
| `banafterwrongpassword` | bool | **false** | ban tick box |
| `maxplayers` | int | 8 | max players box (§5.2) |
| `karmaenabled` | bool | false | karma tick box |
| `playstyle` | enum `PlayStyle` | `Casual` | selected play style (§4) |
| `language` | identifier | the default server language (§5.4) | language drop-down |

Value rules that matter here (derived from the getters; some differ from
`xml-reading.md`, see the notes):

- **bool**: lower-cased and trimmed; `true`/`false` only. Anything else logs an error
  and gives **false** (not the default). So `IsPublic="yes"` unticks the public box.
- **int** (`maxplayers`): the permissive integer parse, then a float parse truncated
  toward zero. When both fail, the original returns **0**, not the default (the failed
  integer parse has already overwritten the result before the float parse throws), and
  logs an error. 0 is then clamped to 1. Note: `xml-reading.md` §4.2 says "default" for
  this case; the getter actually yields 0 (UNVERIFIED in a running game: put
  `maxplayers="abc"` into the file and open the panel; expect `1`).
- `maxplayers` is clamped to 1…16 (§5.2). A value above 16 also writes a console
  warning naming the requested value and the limit 16; a value below 1 is clamped
  silently.
- **enum** (`playstyle`): name ignoring case; otherwise **any integer** is accepted as
  the raw enum value, even outside 0–4; otherwise error and `Casual`. In the original
  an out-of-range integer (e.g. `playstyle="7"`) makes the build look up the style
  `PlayStyleBanner.7`, which does not exist, and crashes. Abyssal: treat values outside
  the enum as `Casual` and log a content warning.
- **identifier** (`language`): empty → default; a value not in the server language
  list → default (§5.4).

### 2.3 Who writes the file

- The client **never writes** `serversettings.xml`. The dedicated server writes it
  (pretty-printed, one attribute per line) into **its** working directory, which the
  client sets to its own working directory when it starts the server (§6.5) — so in
  practice the server writes `<install>/serversettings.xml`. The server saves at
  start-up and whenever its settings change.
- What the server writes, as far as this panel is concerned: `ServerName`, `IsPublic`,
  `MaxPlayers`, `BanAfterWrongPassword`, `KarmaEnabled`, `PlayStyle`, `Language`
  (property names; the panel's case-insensitive lookup finds them) and `password`
  (**in plain text**). So the panel shows the values of the last hosted server, which in
  turn came from the arguments this panel passed.
- Defaults differ between the panel and the server: the server's own defaults are
  `BanAfterWrongPassword` = true and `IsPublic` = true (property defaults), while its
  start-up code reads `IsPublic` with default false and `MaxPlayers` with default 10.
  Only the panel's defaults (table above) matter for this spec.
- Abyssal never writes into the install (`AGENTS.md` §5). Reading
  `<install>/serversettings.xml` through the case-insensitive resolver is allowed.
  Where an Abyssal-hosted server would store its settings is an **open question**
  (§9); until decided, the panel reads the install's file (read-only) and falls back to
  defaults.

## 3. Layout

Sizes below are relative to the parent unless given in px. "Fixed" means the
fixed-size flag is set after creation (`gui-layout.md` §2.2), so the stretching layout
group does not change it. GUI scale = `ui-style.md` §3.

### 3.1 Content group

- Vertical layout group, relative size 0.7 × 0.95 of the panel frame, anchor `Center`,
  child anchor `TopCenter`, relative spacing 0.01, **stretch on**.
- Its children, in order (this is also draw and update order):

| # | Child | Relative size | Fixed | Notes |
|---|---|---|---|---|
| 1 | Header text block | 1.0 × 0.05 | yes | §3.2 |
| 2 | Play-style container | 1.35 × 0.1, then resized | yes | §3.3; wider than the group, centred by the child anchor |
| 3 | Spacer (frame, no style) | 1.0 × 0.025 | no | stretched |
| 4 | Server name row (label) | 1.0 × 0.05 | yes | §3.5–3.6 |
| 5 | Max players row (label) | 1.0 × 0.05 | yes | §3.7 |
| 6 | Password row (label) | 1.0 × 0.05 | yes | §3.8 |
| 7 | Language row (label) | 1.0 × 0.05 | **no** | §3.9; the only field row left stretchable (derived; probably an oversight) |
| 8 | Server executable row (label) | 1.0 × 0.05 | yes | §3.10; hidden and ignored by the layout unless a mod provides an executable |
| 9 | Upper tick-box row | 1.0 × 0.04 | yes | §3.11 |
| 10 | Lower tick-box row | 1.0 × 0.04 | yes | §3.11 |
| 11 | Spacer (frame, no style) | 1.0 × 0.05 | no | stretched |
| 12 | Start button | 0.4 × 0.07 | no | §3.12; height pinned by its style `Size` |

Spacers are unstyled, transparent, focusable frames (they draw nothing).

### 3.2 Header

Text block, text key `HostServerButton`, font `LargeFont`, alignment `Center`,
**forced upper case**, default text-block style (`GUITextBlock`: text colour
228,217,167, padding 10,0,10,0), no wrap.

### 3.3 Play-style container and banner

Built in this order (children of the container unless stated):

1. **Container**: frame without style, colour black (opaque). As an unstyled frame with
   a colour it fills its rectangle (`gui-layout.md` §4.5).
2. **Banner**: image showing a given sprite (`gui-layout.md` §10.2) with scaling
   `ScaleToFitSmallestExtent`, unstyled (all state colours white), relative size
   1.0 × 0.1, anchor top-left. It is created with the sprite of style
   `PlayStyleBanner.Serious` (first `None`-state sprite). Its size is then set to
   (container width, trunc(container width / a)) where a = source width / source height
   of **that Serious sprite** (vanilla 1920/768 = 2.5), and it is made fixed. The
   banner's height therefore always follows the Serious banner's aspect, whatever the
   other banners' shapes are.
3. **Inner glow** (child of the banner): frame with style `InnerGlow`, colour overridden
   to opaque black, absolute size (banner width + 1, banner height + 1), anchor
   `Center` (the extra pixel ends up on the left/top because of integer halving,
   `gui-layout.md` §2.3). Vanilla `InnerGlow` is a sliced 512×384 sprite, so this darkens
   the banner's edges.
4. **Name tag** (child of the banner): text block with style `GUISlopedHeader`, font
   `SmallFont`, alignment `Center`, text colour overridden to white (all states),
   relative size 0.15 × 0.05 of the banner, relative offset (0.01, 0.03) from the
   banner's top-left. Its text, colour and size are set by the play-style switch (§4.2);
   the creation text is a placeholder that is never shown. See §8.4.
5. **Previous arrow**: button with style `UIToggleButton`, relative size 0.05 × 1.0 of
   the container, anchor `CenterLeft`, relative offset (0.02, 0), max size
   (unlimited, trunc(150 × GUI scale)). Its two internal children (frame and label) are
   drawn **mirrored horizontally**. See §8.3.
6. **Next arrow**: same, anchor `CenterRight` (the offset is mirrored, so it sits 2 %
   of the container width inside the right edge), not mirrored.
7. **Description**: text block, no style, wrapping on, relative size 1.0 × 0.05 of the
   container, anchor `BottomCenter`, background colour black with alpha 204 (the
   "× 0.8" alpha-only rule, `gui-layout.md` §1), text colour = the `textcolor` of the
   `GUITextBlock` style (vanilla 228,217,167), font `Font`. Then:
   - its text is set to the **longest** of the five `servertagdescription.<style>`
     texts in the current language, longest by character count (UTF-16 units), not by
     rendered size;
   - padding = 10 × GUI scale on all four sides (floats, not truncated);
   - height = measured height of the wrapped text (wrap width = block width − 2 × 10 ×
     GUI scale) + trunc(15 × GUI scale); then the block is made fixed with that size.
8. The container's size is set to (its width, banner height + description height) and
   made fixed. Because the description is anchored to the bottom, it sits directly
   under the banner. The arrows are not fixed, so they are re-derived from the new
   container height: height = min(container height, trunc(150 × GUI scale)),
   vertically centred on the **whole container** (banner + description), not on the
   banner.
9. The play style read from the file (§2.2) is applied (§4.2).

The description height is computed once, for the longest text; switching play styles
never changes it. A description that wraps to more lines than the longest-by-characters
one (possible in some languages) overflows the block equally above and below (vertical
centring), over the banner's bottom edge (derived).

### 3.4 Row template (rows 4–8)

- **Label**: text block, default style `GUITextBlock` (font `Font`, text colour
  228,217,167, padding 10,0,10,0), alignment `CenterLeft`, no wrap, spanning the full
  row width. The field is a **child of the label**, so labels longer than half the row
  run underneath the field (no clipping, no wrapping).
- **Field**: relative size 0.5 × 1.0 of the label, anchor `CenterRight` (right half of
  the row, vertically centred). Text boxes and drop-downs have their height pinned by
  their style `Size` (vanilla 30 px at 1920×1080, 25 px at 1280×720, `ui-style.md` §1.4),
  so they are usually not as tall as the row.

### 3.5 Server name row

- Label key `ServerName`.
- Field: text box (§8.1), initial text from §2.2, alignment `CenterLeft`, **max length
  60** (UTF-16 units; the protocol's server-name limit), overflow clip on. Default style
  `GUITextBox` (with its pen icon, §8.1).

### 3.6 (reserved — kept so the numbering follows the build order)

### 3.7 Max players row

- Label key `MaxPlayers`.
- Field: a horizontal layout group (0.5 × 1.0 of the label, anchor `CenterRight`, child
  anchor `CenterLeft`, stretch on, relative spacing 0.1) containing, left to right:
  1. minus button: relative size 1 × 1 with scale basis "both from height" (a square as
     tall as the row), style `GUIMinusButton`, no label, click sound `Decrease`;
  2. number box: text box (§8.1), relative size 0.6 × 1.0, alignment `Center`, overflow
     clip on, no max length, no character filter, initial text = the clamped value
     (§2.2) in invariant decimal form;
  3. plus button: like the minus button, style `GUIPlusButton`, click sound `Increase`.
- The stretch shrinks only the number box (square buttons keep their width,
  `gui-layout.md` §3). Behaviour: §8.2.

### 3.8 Password row

- Label key `Password`.
- Field: text box, initial text from §2.2, alignment `CenterLeft`, overflow clip on,
  **masked** (every character drawn as U+2022), no max length.

### 3.9 Language row

- Label key `Language`. **Not fixed** (§3.1), so the stretching layout may make this row
  shorter than the others; the drop-down keeps its style height and then overflows the
  row above and below (derived, §3.13).
- Field: drop-down (`gui-layout.md` §10.8), default style `GUIDropDown`, 4 visible
  elements, opening below. One item per server language option, in the list's order
  (§5.4): item text = the option's `label` (endonym from the data file, not a text
  key), item data = the option's identifier. The initial selection: §5.4.

### 3.10 Server executable row

- Label key `ServerExecutable`. Fixed.
- Field: drop-down, default style, created with the button text **`Vanilla`** (a
  hard-coded English literal, not localised); its list is then widened to **1.5 ×** its
  relative width (still centred under the drop-down, so it sticks out 25 % on each
  side). First item: text `Vanilla` (same literal), no data.
- Visibility is decided when the panel is opened (§5.5). Right after a build the row is
  visible (with only `Vanilla`), but the frame is hidden, so this is never seen in
  practice.

### 3.11 Tick-box rows

- Each row: a horizontal layout group (1.0 × 0.04 of the content, no stretch, child
  anchor top-left), made fixed.
- Upper row: two tick boxes (`gui-layout.md` §10.5), each relative size 0.5 × 1.0:
  1. **public**: label key `PublicServer`, tooltip key `PublicServerToolTip`, initial
     state from `IsPublic`;
  2. **ban after wrong password**: label key `ServerSettingsBanAfterWrongPassword`, no
     tooltip, initial state from `banafterwrongpassword`.
- Lower row: one tick box, 0.5 × 1.0:
  3. **karma**: label key `HostServerKarmaSetting`, tooltip key
     `hostserverkarmasettingtooltip`, initial state from `karmaenabled`.
- The `GUITickBox` style pins the tick box height (30 px at 1080p, 25 px at 720p). At
  720p the row is 21 px tall, so the tick boxes overflow it downward by 4 px (derived).

### 3.12 Start button

Button, relative size 0.4 × 0.07 of the content, style `GUIButtonLarge` (label font
`LargeFont`, text colour 16,34,33, padding 10,0,10,0; height pinned by `Size`: 50 px at
1920×1080, 48 px at 1280×720, `ui-style.md` §1.4), label key `StartServerButton`,
centred horizontally by the child anchor. Click: §6.

### 3.13 Stretch consequences and derived geometry

The stretch factor follows `gui-layout.md` §3. Only rows 3, 7, 11 and 12 can change
along the axis (12 is pinned by min = max). Consequences (derived):

- The fixed parts usually take most of the height, so the factor is **below 1**: the
  two spacers, the language row and the relative spacing all **shrink**.
- If the fixed parts alone exceed the group height, the factor becomes 1 and the
  content overflows the group (and possibly the frame) at the bottom.
- When the executable row is shown or hidden, the layout runs again starting from the
  already stretched sizes (stretching is cumulative).

Exact values (1920×1080, HUD scale 1, English):

| Item | Value |
|---|---|
| Panel frame | x 1018, y 119, 806×842 (`main-menu.md` §5.3) |
| Content group | x 1139, y 141, 564×799 |
| Header, field rows (fixed) | 564×39 |
| Tick-box rows (fixed) | 564×31 |
| Play-style container | 761×(304 + D), centred, 1018 + 22 = x 1040 |
| Banner | 761×304; the sprite is drawn at scale min(761/1920, 304/768) |
| Arrows | 38×150, 15 px inside the container's left/right edges |
| Fields | 282 wide; text boxes and drop-downs 30 px tall, vertically centred in the row |
| Start button | 225×50 |

D = description height = (line count × line height of `Font`) + 15. With the English
texts the longest description is `servertagdescription.rampage`; at 14 px Exo 2 it
wraps to 2 or 3 lines (its second line ends within a few pixels of the 741 px wrap
width, so the exact count needs the real rasteriser), giving D ≈ 51 or 69. The
remaining positions (spacers, language row, gaps) follow from the stretch rule and must
be computed by the layout code, not hard-coded; check them with the screenshot test
(§11).

Values at 1280×720 (GUI scale 0.667): frame **537×561** (trunc of 1280 × 0.42 and
720 × 0.78; `main-menu.md` §5.3 lists 538×562, which looks like a rounding slip —
verify there), content 375×532, header/rows 26, tick-box rows 21, container 506 wide,
banner 506×202, arrows 25 wide and at most trunc(150 × GUI scale) tall (99 or 100
depending on float rounding; UNVERIFIED), start button 150×48. With these sizes the
stretch factor is small (≈ 0.4–0.7, depending on D and the executable row), so the
language row may be only 11–17 px tall while its drop-down is 25 px: the drop-down then
overlaps the neighbouring rows by a few pixels. **UNVERIFIED**: compare a 1280×720
screenshot of the original.

## 4. Play styles

### 4.1 Data

- The play-style enum, in this order (the order is used for cycling and is part of the
  server-list protocol): `Serious` = 0, `Casual` = 1, `Roleplay` = 2, `Rampage` = 3,
  `SomethingDifferent` = 4.
- Each has a component style `PlayStyleBanner.<name>` (looked up case-insensitively,
  `ui-style.md` §1.3). Vanilla defines them in `Content/UI/Server/PlayStyles.xml`,
  registered as a `UIStyle` file of the Vanilla package, so mods can override them like
  any style. The banner sprite is the style's **first sprite for state `None`** (a
  sprite without `state` counts for every state). Vanilla: one sprite each, a separate
  1920×768 texture per style (`Content/UI/Server/Playstyle<Name>.png`, source rect
  0,0,1920,768).
- Each banner sprite element carries an extra attribute **`bannercolor`** (read from
  the sprite's own XML element as a colour, `xml-reading.md` §4.5; missing → white).
  Vanilla values: Serious `#20686c`, Casual `#1f661c`, Roleplay `#8b1b45`, Rampage
  `#8a3622`, SomethingDifferent `#6d2460` (opaque).
- The same file defines `PlayStyleIcon.*` styles used by the server browser; not used
  here.
- Text keys: name `servertag.<name>`, description `servertagdescription.<name>`
  (the enum name, matched case-insensitively), label `serverplaystyle`.
- In the original a missing `PlayStyleBanner.<name>` style, or one without a `None`
  sprite, crashes the build. Abyssal: report a content error and show the container's
  black background without a banner (name tag and description still work).

### 4.2 Applying a play style

Done at the end of the build and on every arrow click:

1. Banner sprite := the style's first `None` sprite; the image's source rect and scale
   are recomputed for it (the banner rectangle stays as sized in §3.3).
2. Remember the play style (it is what Start sends, §6.5).
3. Name tag text := `serverplaystyle` and `servertag.<name>` joined with `: ` (colon,
   space). In French (active UI language identifier `French`) the joiner is a no-break
   space U+00A0, colon, space. The text is a lazily evaluated string, so it follows
   later language changes, but its size does not (§7.2).
4. Name tag background colour (normal state) := the sprite's `bannercolor`. The other
   state colours keep the `GUISlopedHeader` values; the tag never leaves the normal
   state (nothing pushes a state to it), so only the banner colour is seen (derived).
5. Name tag size := (measured width, measured height) of its text in `SmallFont` plus
   (25, 10) × GUI scale, truncated to whole pixels (absolute size; position unchanged,
   top-left at the relative offset of §3.3).
6. Description text := `servertagdescription.<name>`; alignment := `Center` if the
   wrapped text is a single line, otherwise `CenterLeft`.

### 4.3 Cycling

- Previous arrow: index − 1, from 0 wrapping to 4. Next arrow: index + 1, from 4
  wrapping to 0. Both apply §4.2. Clicking plays the button's default `Select` sound.
- No keyboard or mouse-wheel control; clicking the banner does nothing.

## 5. Fields

### 5.1 Server name

- Text box (§8.1) with max length 60. Text longer than 60 in the file is cut to the
  first 60 UTF-16 units when it is put into the box.
- No character filter: any typed or pasted text is accepted, including leading or
  trailing spaces and line breaks from the clipboard (a pasted `\n` makes the box show
  two lines; derived).
- No Enter action (Enter does nothing; focus stays).

### 5.2 Max players

- Upper limit **16** (the protocol's player limit; a fixed value in 1.15.40.0), lower
  limit 1.
- **Typing**: any characters may be typed (no filter, no max length). The text is
  validated only when the box loses focus (click outside, Enter, Escape, another text
  box taking focus): parse as a plain integer (optional surrounding whitespace and
  sign, invariant culture; overflow or any other failure → 0), clamp to 1…16, and
  write it back as a plain decimal. So `abc` → `1`, `99` → `16`, `-3` → `1`, `07` → `7`.
- **Enter** while focused: releases focus (which triggers the validation above).
- **Minus / plus buttons**: on click (release over the button), parse the current text
  the same way (failure → 0), add −1 / +1, clamp to 1…16, write it back, and play the
  `Decrease` / `Increase` UI sound. There is no hold-to-repeat, no wheel support and no
  disabled state at the limits (the button stays clickable; clicking plus at 16 keeps
  16). Setting the text from a button puts the caret at the end and does not create an
  undo step.
- The value sent on Start is the box text (§6.5). Because the box is updated before
  the Start button in the same frame (`gui-layout.md` §5), a click on Start while the
  box is focused first validates the box, so Start always sees a clamped number
  (derived).
- Not saved anywhere by the client (§2.3).

### 5.3 Password

- Text box, masked: drawn as U+2022 per UTF-16 unit; caret and selection positions are
  computed on the masked text. No max length.
- Copy (Ctrl+C) and cut (Ctrl+X) on a masked box put the **real** selected text on the
  clipboard (the original does not block it). Abyssal: keep for parity; noted as a
  quirk (§9).
- Whitespace-only counts as "no password" on Start (§6.5).

### 5.4 Language

- The list is the server language list of `texts.md` §5.1, loaded once per process
  from `Data/languageoptions.xml` (relative path, working directory = install): options
  with a duplicate identifier dropped (first kept), options with a blank label or no
  identifier dropped, the rest **sorted by label with ordinal comparison** (UTF-16 code
  units; the shipped build runs with invariant globalization, `xml-reading.md` §3).
  Vanilla order: Dansk, Deutsch, English, Español, Français, Italiano, Nederlands,
  Norska, Polski, Português brasileiro, Português europeu, Suomi, Svenska, Türkçe,
  Čeština, Русский, Українська (as written in the file), 中文, 日本語, 한국어.
- Default server language = the option whose identifier equals the UI language
  (`config_player.xml` `language`) or whose `mapsFrom` list contains it; none →
  `English`.
- Initial selection: the file's `language` if it is an option's identifier
  (case-insensitive), else the default. The drop-down button shows the option's label.
- If the list is empty (file missing or empty), nothing is selected; Start then fails
  when it reads the selection (the original logs "Failed to start server" via an
  exception). Abyssal: report the missing data file instead and keep Start disabled
  (§9).
- Changing the selection has no other effect until Start.

### 5.5 Server executable (refresh on opening)

Each time the panel is opened (after the tutorial-warning check):

1. Remove from the drop-down's list every item whose data is a server-executable file
   whose package is **no longer enabled**.
2. Collect the `ServerExecutable` files (`content-packages.md` §4.4) of all enabled
   packages, in enabled order (core package first, then the regular packages in list
   order; within a package, in file-list order), skipping files that already have an
   item. For each, append an item with text `<package name> - <file name without
   extension>` and the file as data. If the package's `gameversion` is **lower** than
   the vanilla core package's game version, the item gets the tooltip
   `versionmismatchwarning` (`[gameversion]` = the package's game version,
   `[contentversion]` = the vanilla version) and its normal text colour becomes the
   named colour `Red` (`ui-style.md` §5.1; hover still shows the list element's white
   hover text colour, derived).
3. Every item is set to relative width 1.0 of the list content and re-laid out.
4. "Pickable" = the list has more than one item. If pickability changed since the last
   time (the row starts visible after each build): show/hide the row and include/exclude
   it from the content layout, re-run the layout, and if nothing is selected, select
   item 0 (`Vanilla`).

Selecting an item (click in the list, or item 0 from code):

- The drop-down button text becomes the item's text (`gui-layout.md` §10.8).
- If the item carries a file (not `Vanilla`): a message box (`gui-layout.md` §10.10)
  with header key `Warning`, body key `ModServerExesAtYourOwnRisk` with `[exename]` =
  the drop-down's (new) button text, buttons `Yes` and `No`. `Yes` closes the box (the
  choice stays). `No` selects item 0 (`Vanilla`, no new warning) and closes the box.
- In all cases the button text is then shortened to fit 80 % of the drop-down's width
  (trunc(width × 8 / 10)) with the `...` rule of `ui-style.md` §4.4 (empty or
  whitespace-only text becomes empty).

Quirks (derived):

- If mod executables exist the first time the panel is opened, pickability does not
  change (the row was visible already), so **nothing is selected**; the button shows
  the creation text `Vanilla` and Start uses the vanilla server. Same result as
  selecting `Vanilla`, so it is invisible.
- If the selected mod executable's package is disabled while other mod executables
  remain, its item is removed (and unselected) but the button keeps showing its name;
  Start then uses the vanilla server. Abyssal: reset the button text to `Vanilla` in
  that case (cosmetic deviation, §9).

### 5.6 Tick boxes

Plain tick boxes (`gui-layout.md` §10.5): clicking toggles and plays the `TickBox`
sound. No dependencies between them (e.g. the ban box stays enabled without a
password). Their state is only read on Start.

## 6. Start button

### 6.1 Order of checks

On click (release over the button; the button plays `Select`):

1. **Name**: if the name box text is **empty** (zero length; a whitespace-only name
   passes), the name box flashes (§8.1, flash) and nothing else happens.
2. **Forbidden words** (only if the public box is ticked): if the name contains a
   forbidden word (§6.2), show a message box with an empty header, body key
   `forbiddenservernameverification` with `[forbiddenword]` = the matched entry
   (trimmed) and `[servername]` = the name, buttons `yes` and `no`. `yes` continues
   with step 3 and closes the box; `no` closes the box.
3. **Outdated executable**: if the drop-down's **selected data** is a mod executable
   whose package `gameversion` is lower than the vanilla game version, show a message
   box with an empty header, body = text of `versionmismatchwarning` (`[gameversion]` =
   package version, `[contentversion]` = vanilla version) + a blank line + text of
   `versionmismatch.verifylaunch` (`[exename]` = the **package name**), buttons `yes`
   and `no`. `yes` continues with step 4 and closes; `no` closes.
4. **Submarine hashes**: if any saved submarine is still calculating its content hash,
   show a message box with header key `pleasewait`, body key
   `waitforsubmarinehashcalculations`, one button `cancel`. Each frame the body is set to
   the original body text + ` (<done>/<total>)` (done = submarines not calculating,
   total = saved submarines). When all are done, the box closes and step 5 runs.
   `cancel` stops the waiting, but in the original it does **not** close the box (the
   button has no close action; derived), leaving an inert box on screen; Escape does
   not close it either (not a verification prompt). Abyssal: `cancel` stops waiting
   **and** closes the box (deviation, §9). UNVERIFIED in the original: start hosting
   right after launch while hashes are still being computed and press Cancel.
   Otherwise step 5 runs at once.
5. **Start** (§6.5).

Message boxes here are the `Default` type (`gui-layout.md` §10.10); with an empty
header the header block has zero height.

### 6.2 Forbidden-word filter

- List: `Data/forbiddenwordlist.txt` (relative path, working directory = install), one
  entry per line, each lower-cased (invariant). Read once per process; if it cannot be
  read, an error is logged and nothing is ever forbidden. Entries are kept as a set
  (duplicates collapse); the order of checks is the file order of first occurrences
  (derived from the set's insertion order; UNVERIFIED but only affects which word is
  reported).
- Check of a name:
  - Build a set of "words": for each delimiter in `space - . _ : ; '`, split the whole
    name on **that delimiter alone** and add every piece, lower-cased. (So
    `ab-cd ef` gives `ab-cd`, `ef`, `ab`, `cd ef`, and the whole name for each
    delimiter that does not occur.)
  - For each entry: if it contains a space anywhere, it matches when its trimmed form
    equals one of the words (whole-word entries are stored with surrounding spaces in
    the file; multi-word entries can only match a piece that contains spaces); otherwise
    it matches when the lower-cased name contains it as a substring.
  - The first matching entry is reported (trimmed).
- An empty line in the file would forbid every name (empty substring); the vanilla
  file has none. Abyssal: ignore empty entries (harmless deviation).

### 6.3 Launch (out of scope; recorded for the networking work)

In the original, step 5 does the following; Abyssal does not implement it yet.

- Reset the network lobby screen.
- **Executable**: if the drop-down's selected item carries a mod executable file whose
  package is not the vanilla package: that file's directory + its file name without
  extension (+ `.exe` on Windows). Otherwise `DedicatedServer.exe` on Windows,
  `./DedicatedServer` elsewhere. Both are relative to the working directory.
- **Arguments**, in this order, each a separate argument (no shell quoting):
  1. `-name`, the name box text (unchanged, not trimmed);
  2. `-public`, `True` or `False` (capitalised .NET boolean text);
  3. `-playstyle`, the enum name (`Serious`, `Casual`, `Roleplay`, `Rampage`,
     `SomethingDifferent`);
  4. `-banafterwrongpassword`, `True`/`False`;
  5. `-karmaenabled`, `True`/`False`;
  6. `-maxplayers`, the max-players box text;
  7. `-language`, the selected language identifier (e.g. `English`);
  8. `-password`, the password text — or, if the password is empty or whitespace-only,
     the single argument `-nopassword`;
  9. `-endpoint`, the host's Steam P2P endpoint string — only when a Steam ID is
     available (format: networking spec);
  10. `-ownerkey`, a random positive 32-bit integer (cryptographic RNG, at least 1);
  11. `-lenienthandshake` — only if that debug option is on (debug builds; also a client
      command-line switch);
  12. added by the process relay: `-pipes`, then two anonymous-pipe handles (write,
      read) as strings.
- Process options: working directory = the client's current directory; in release
  builds no window, not shell-executed, hidden.
- Then the **main thread sleeps 1 s** (blocking) and a client is created that connects
  to: the Steam P2P endpoint if available, else `127.0.0.1:27015` (default port); with
  the player name = multiplayer preference name, else the Steam user name, else the
  server name; the server name; and the owner key.
- Any exception (missing executable, null language…) is caught and logged as "Failed to
  start server"; the user sees only the console.
- Server-side notes (for the networking spec): the server parses `-public`,
  `-banafterwrongpassword`, `-karmaenabled` with .NET boolean parsing (case-insensitive);
  `-banafterwrongpassword` does not skip its value, which is harmless because `True` /
  `False` match no switch; `-language` is accepted only if it is a known server
  language.

## 7. Rebuild, language change, input

### 7.1 Resolution change

The whole panel content is rebuilt (§1), after the panel frames are repositioned and
before the settings menu is recreated (`main-menu.md` §7). Values come from the file
again; the server executable row is visible again with only `Vanilla` until the panel
is next opened.

### 7.2 Language change

No rebuild (`main-menu.md` §8). Lazily evaluated texts (labels, header, tick boxes,
start button, name tag text, current description) switch language on next use. Not
updated (derived): the name tag **size** (measured for the old text; updated on the
next arrow click), the description **height** (from the old language's longest text)
and its single-/multi-line **alignment**, the `Vanilla` literal, and the language list
labels (data endonyms, language-independent anyway). Abyssal rule (as in
`main-menu.md` §8): after a language change the panel must look like a fresh build in
the new language, unless a check of the original shows a visible difference that
matters for parity.

### 7.3 Keyboard and mouse

- Escape (global handler, `main-menu.md` §9): if a text box has keyboard focus, it loses
  focus (running its deselect handling — the max-players validation); if an open
  drop-down holds keyboard focus, focus is released (the list itself stays open until
  a click elsewhere; derived, UNVERIFIED). Escape never closes the panel or the message
  boxes of §5.5/§6.1.
- Enter: only the max-players box reacts (§5.2). Enter in a message box triggers its
  enter action if it has one (these boxes have none).
- Tab: no focus traversal (the text box's Tab handling only works inside entity
  editors).
- No gamepad navigation.

## 8. Components used by this panel (additions to `gui-layout.md`)

### 8.1 Text box (full behaviour)

Extends `gui-layout.md` §10.9 (structure, caret drawing, selection colour).

**Structure and styling**

- The text box itself gets its style (default `GUITextBox`), whose `Size` pins its
  height; its own background colour is then forced to white. A frame child (relative
  1 × 1, anchor `Center`) gets the same style. A text block child of the frame (relative
  1 × 1, anchor `CenterLeft`) gets the style's child `GUITextBlock` (vanilla: text colour
  169,212,187, disabled 125,125,125,125, padding 10,0,10,0; no font → `Font`).
- A caret/selection layer (custom component, frame size) draws after the text.
- **Pen icon**: if the box's style has a child style `TextBoxIcon` (vanilla does), an
  image is added: relative 0.6 × 0.6 of the frame with "both from height" basis (a
  square 60 % of the height), anchor `CenterRight`, 5 px from the right edge, scaled to
  fit, styled with `TextBoxIcon` (vanilla colours 169,212,187 / hover white). The text
  block's **max width** becomes frame width − icon height − 2 × 5 px, recomputed when
  the box is resized. All three boxes of this panel have the icon. (An optional clear
  button exists but is not used here.)
- Hover cursor `IBeam`; plays `Select` when it gains focus by a click.

**Focus**

- Keyboard focus is a single global "subscriber" slot. Giving focus to a text box
  releases the previous subscriber (a previous text box is deselected, running its
  deselect handlers), starts OS text input (IME) with the box's rectangle as the input
  rectangle, and marks the box selected.
- Pressing the primary button while the mouse is on the box (the box's rectangle
  contains the mouse and either nothing is mouse-on, or the mouse-on component is not a
  button and is the box or inside it) focuses it and places the caret at the character
  boundary nearest the mouse (nearest line first, then nearest x); any selection is
  cleared. A double-click selects all.
- The box skips its next update after being focused (so the Enter that focused a chat
  box does not immediately act).
- A primary or secondary **click** (release) outside the box while focused unfocuses
  it, unless the press started inside the box (dragging a selection out of the box and
  releasing does not unfocus).
- If the box is focused but no longer the subscriber (another component took focus),
  it unfocuses itself on its next update.
- Disabling a focused box unfocuses it.
- Unfocusing clears the undo history, empties the subscriber slot if it was this box,
  runs the deselect handlers and resets any IME composition.

**State and colours**

- `Hover` while the mouse is on it or a mouse selection is in progress, `Selected`
  while it is the subscriber, else `None`. The text block copies the state each update
  (text colours per state, `gui-layout.md` §10.3). The frame stays `None`
  (`gui-layout.md` §10.9, UNVERIFIED double background).

**Caret**

- Caret index in UTF-16 units, 0…length. Caret positions come from laying out the
  **drawn** text (masked text for masked boxes) with the block's wrap width (infinite
  when not wrapping), shifted by the block's alignment (right: by the full text width,
  centre: by half) and by the text position/origin.
- Blink: a timer accumulates update time; the caret is visible during the first 500 ms
  of each second. Arrow keys reset the timer to 0 (caret shown immediately).
- Drawn only while focused (`gui-layout.md` §10.9 for the line).

**Overflow (single-line boxes with overflow clip)**

- When the text is wider than the inner width, the text block clips to its inner area
  and, every update, its text position is shifted so the caret stays between the inner
  left edge (rect x + left padding) and inner right edge (right − right padding).
- When typing while clipped (before and after), the previous text position is kept
  instead of the re-laid-out one, so the view does not jump (then the caret rule above
  applies).

**Text input** (from the subscriber slot)

- *Characters* (OS text input events, one or more characters): ignored if read-only.
  A selection is deleted first. The text is inserted at the caret; the caret moves
  after it (clamped to the length). Then the length limit applies (below). Changed text
  fires the text-changed callback.
- *Length limit*: with a max length, any text longer than it is cut to its **first**
  max-length units, wherever the insertion happened — so inserting in the middle of a
  full box drops characters at the **end**. Without a max length and without wrapping,
  "clamp text" mode (off in this panel) removes trailing characters until the text fits
  the inner width.
- *Special keys* (ignored while an IME composition is active):
  - Left/Right: caret −1/+1 (clamped). Up/Down: caret to the position half a line above
    / one and a half lines below; on the first/last line, to the start/end of the text.
    If a mouse selection is in progress, these extend it; otherwise they clear the
    selection. **Shift does not select** (there is no keyboard selection).
  - Delete (not read-only): delete the selection, or the character after the caret.
  - Tab: §7.3.
- *Commands* (control characters produced by key presses; ignored while an IME
  composition is active or while Alt is held, so AltGr combinations type normally):
  - Backspace (not read-only): with Ctrl held, clear the whole text (caret 0, no undo
    step); else delete the selection; else delete the character before the caret.
  - Ctrl+C: copy the selected text (real text even in masked boxes) to the clipboard.
  - Ctrl+X: copy, then (not read-only) delete the selection.
  - Ctrl+V (not read-only): delete the selection, insert the clipboard text at the
    caret, length limit applies, caret after the inserted text.
  - Ctrl+A (with Ctrl actually held): select all, caret at the end.
  - Ctrl+Z / Ctrl+R (not read-only, not in the submarine editor): undo / redo (below);
    on a change the selection is cleared and the caret goes to the end.
- OS key repeat applies to all of these (held keys repeat at the OS rate).

**Selection**

- Mouse: while the primary button stays held after focusing, every update where the
  mouse moved horizontally moves the caret to the mouse and extends the selection from
  the anchor (the caret position where the selection started).
- The selection is the range between the anchor and the caret (either direction);
  typing, pasting, Delete and Backspace replace or remove it; it is drawn as one
  rectangle per line (`gui-layout.md` §10.9; minimum width trunc(5 × GUI scale); with
  overflow clip the rectangle's left edge is clamped to the box's left edge).

**Undo history**

- A list of past texts with a current entry. Typed or deleted text (character input,
  Backspace, Delete, paste) records the new text as current, pushing the previous
  current onto the undo stack and clearing the redo stack. Setting the text from code,
  Ctrl+Backspace, undo and redo do not record.
- Focusing records the current text if the history is empty; unfocusing clears it.
- Undo: if the undo stack is not empty, move current to the redo stack and pop the undo
  stack into current; the text becomes current. Redo is the mirror.

**Setting text from code**: the text block text is replaced (length limit applies),
selection cleared, caret to the end, text-changed callback fired.

**Flash**: flashing a text box flashes its **frame** (`gui-layout.md` §4.5: default
colour named `Red`, 1.5 s, glow sprite over the frame). Used by the Start check (§6.1).

**IME**: composition text is shown as a preview at the caret (drawn after all
components, `gui-layout.md` §5) and is not part of the text until committed.

### 8.2 Max-players stepper (composite)

Not a separate component type in the original: a horizontal layout group with a square
minus button, a text box and a square plus button (§3.7), wired as in §5.2. Abyssal may
implement it as a reusable "integer stepper" widget with: min, max, step 1, parse rule
"plain integer, failure → 0, then clamp", validation on focus loss and Enter, button
sounds `Decrease`/`Increase`, no repeat, no wheel. The button styles `GUIMinusButton` /
`GUIPlusButton` have a single sprite (46×46, `maintainaspectratio`) for all states,
colours 200,200,200 / hover 255 / pressed 150 / disabled 125,125,125,125.

### 8.3 Arrow toggle buttons (`UIToggleButton`)

- A normal button (`gui-layout.md` §10.4) with style `UIToggleButton` and no label.
  The style has two sprites without `state` (so drawn in every state), both drawn over
  the button's frame child: `UIToggleButton.Frame` (sliced 31×99) and
  `UIToggleButton.Arrow` (32×25, `maintainaspectratio`: scaled uniformly to fit the
  rectangle and centred). Colours: normal 204,204,204, hover white, pressed
  150,150,150, selected 255,255,255,230 (the one frame after a click), disabled
  125,125,125,125.
- **Mirroring**: the previous-arrow button sets "flip horizontally" on its frame and
  label children. Non-sliced sprites honour the flip, sliced sprites ignore it
  (`gui-layout.md` §9.3–9.4), so the arrow points left and the frame is unchanged
  (derived: the atlas arrow therefore points right).

### 8.4 Sloped name tag (`GUISlopedHeader` on a text block)

- A text block styled `GUISlopedHeader`: one non-sliced sprite (404×101, not tiled)
  stretched over the whole rectangle in the block's background colour; padding
  10,0,10,0 (px, not scaled); style colours normal 73,157,148,240, hover
  145,204,198,240, pressed 50,109,103,240, disabled 125,125,125,125; style text colour
  14,35,33 (overridden to white here). The style's child `GUITextBlock` is not used by
  a plain text block.
- Sizing to its text (§4.2 step 5) leaves (25 × GUI scale − 20) px of slack inside the
  padding at GUI scale 1, split evenly by the centred alignment.

### 8.5 Drop-down details used here

In addition to `gui-layout.md` §10.8:

- The list is created at (trunc(drop-down width × list scale), drop-down height ×
  clamp(elements, 2, 10)) with list scale 1 and 4 elements, i.e. 4 rows tall; its
  relative size can be changed afterwards (the executable list: × 1.5 width).
- Items are text blocks (style `ListBoxElement`, alignment `Left`) of size
  (list content width, drop-down button height) at creation.
- Selecting from code by index does nothing when the index is out of range; it plays
  no sound; it updates the button text and calls the selection callbacks like a click.
- Removing an item also removes it from the selection (the button text is not reset).

## 9. Abyssal notes, deviations and open questions

Deviations (cosmetic or robustness; parity of what the user normally sees is kept):

1. Out-of-range `playstyle` integers → `Casual` with a warning (original crashes, §2.2).
2. Missing play-style banner style → content error, no crash (§4.1).
3. Hash-wait `cancel` also closes the box (§6.1 step 4).
4. Removed mod executable → button text reset to `Vanilla` (§5.5).
5. Empty server language list → Start disabled with an error instead of a failed
   launch (§5.4).
6. Empty lines in the forbidden-word list are ignored (§6.2).

Kept for parity (quirks the implementer must not "fix" silently): whitespace-only
names pass; the language row is stretchable; description height from the
longest-by-characters text; name tag and description not resized on language change;
max length cuts the end; copy from the masked box copies the real password; no Shift
selection; `Vanilla` literal not localised; bool attributes with bad values read as
false; bad `maxplayers` reads as 0 → 1.

Open questions for the user:

- Where should Abyssal read (and, once it can host, write) the server settings? The
  original reads and its dedicated server writes `<install>/serversettings.xml`;
  Abyssal must not write into the install. Proposal: read the install's file
  (read-only) unless Abyssal's own user-data copy exists, which an Abyssal-hosted
  server would write. Needs an ADR together with the networking work.
- Decided 2026-12-20 (`main-menu.md` §11 item 7): Host Server is enabled before
  networking exists. Start runs the checks of §6.1 steps 1–3, logs the arguments of
  §6.3 and stops with a "not implemented yet" notice (own i18n string).

Implementation status (Abyssal, 2026-12-20; `crates/abyssal-ui/src/screens/host_server.rs`,
`crates/abyssal-ui/src/ui/text_box.rs`): everything above except the following, which
are still todo:

- the executable list is not widened to 1.5 × (§3.10) and is rebuilt instead of
  edited in place (§5.5);
- step 4 of §6.1 (waiting for submarine hashes) needs the submarine list;
- text box: IME composition preview, the clear button, unfocusing by a right click,
  the `IBeam` cursor; double-click time is a fixed 0.5 s;
- UI sounds are queued but not played (no audio engine yet).
- `xml-reading.md` §4.2 should be corrected: a failed int parse gives 0, not the
  default (§2.2).

## 10. Data references

Style names: `GUIFrame` (panel), `GUITextBlock` (header, labels; its `textcolor` also
for the description), `PlayStyleBanner.Serious`, `PlayStyleBanner.Casual`,
`PlayStyleBanner.Roleplay`, `PlayStyleBanner.Rampage`,
`PlayStyleBanner.SomethingDifferent` (sprite attribute `bannercolor`), `InnerGlow`,
`GUISlopedHeader`, `UIToggleButton` (sprites `UIToggleButton.Frame`,
`UIToggleButton.Arrow`), `GUIMinusButton`, `GUIPlusButton`, `GUITextBox` (children
`GUITextBlock`, `TextBoxIcon`), `GUIDropDown` (children `GUITextBlock`, `GUIListBox`,
`DropDownIcon`), `GUIListBox`, `ListBoxElement`, `GUITickBox`, `GUIButtonLarge`,
`GUIMessageBox` (message boxes), `GUIButton` (message box buttons), `GUIToolTip`
(tooltips), sprite `UIGlow` (flash). Fonts: `Font`, `SmallFont`, `LargeFont`,
`SubHeadingFont` (message box header). Named colour: `Red`.

Text keys: `HostServerButton`, `serverplaystyle`, `servertag.<style>`,
`servertagdescription.<style>` (styles `Serious`, `Casual`, `Roleplay`, `Rampage`,
`SomethingDifferent`), `ServerName`, `MaxPlayers`, `Password`, `Language`,
`ServerExecutable`, `PublicServer`, `PublicServerToolTip`,
`ServerSettingsBanAfterWrongPassword`, `HostServerKarmaSetting`,
`hostserverkarmasettingtooltip`, `StartServerButton`, `Warning`,
`ModServerExesAtYourOwnRisk` (`[exename]`), `Yes`/`yes`, `No`/`no`,
`forbiddenservernameverification` (`[forbiddenword]`, `[servername]`),
`versionmismatchwarning` (`[gameversion]`, `[contentversion]`),
`versionmismatch.verifylaunch` (`[exename]`), `pleasewait`,
`waitforsubmarinehashcalculations`, `cancel`. All exist in every shipped language
(checked against the install). Literals: `Vanilla` (drop-down), the `: ` joiner.

Files: `serversettings.xml` (working directory), `Data/languageoptions.xml`,
`Data/forbiddenwordlist.txt`, `Content/UI/Server/PlayStyles.xml` (via the `UIStyle`
content type).

Constants: player limit 16, server name max length 60, default max players 8, default
port 27015 (connect fallback), arrow max height 150 × GUI scale, description padding
10 × GUI scale and extra height 15 × GUI scale, name tag extra size (25, 10) × GUI
scale, executable list width × 1.5, executable label limit 80 % of the drop-down width,
server start delay 1 s.

## 11. Test plan

Fixtures are hand-written; tests needing the install are `#[ignore]` and read
`ABYSSAL_GAME_DIR`.

1. **Settings file parsing** (fixture `serversettings.xml` variants): missing file,
   malformed XML, wrong root name, every attribute absent/present, mixed-case names,
   `IsPublic="yes"` → false, `maxplayers` = `20` (warning, 16), `0`, `-5`, `7.9` (7),
   `abc` (→ 0 → 1), `playstyle` = `rampage`, `3`, `7` (→ Casual + warning), `language`
   unknown/empty/mapped.
2. **Play-style cycling**: previous from `Serious` → `SomethingDifferent`, next from
   `SomethingDifferent` → `Serious`; name tag text in English and French (U+00A0
   joiner); `bannercolor` parsing and white fallback; banner height from the Serious
   sprite even when another style's sprite has a different aspect (fixture styles).
3. **Max players**: validation on focus loss for `abc`, `99`, `-3`, `07`, ` 5 `, `+4`,
   overflow `99999999999`; plus/minus at the limits; Enter releases focus; a Start
   click while focused sees the clamped value.
4. **Text box state machine** (scripted input): typing, max length 60 with insertion in
   the middle (end dropped), Backspace, Ctrl+Backspace, Delete, arrows with and without a
   mouse selection, Shift+arrows (no selection), double-click select all, Ctrl+A/C/X/V
   (fake clipboard), copy from a masked box (real text), undo/redo sequences, focus
   loss by outside click vs drag-out, flash on empty name.
5. **Forbidden-word filter** with a hand-written list: substring entries, whole-word
   entries with surrounding spaces, multi-word entries, each delimiter, case, empty
   lines ignored (Abyssal), public off skips the check.
6. **Server language list**: dedupe, blank label/identifier removal, ordinal sort of a
   fixture list containing Latin, accented, Cyrillic and CJK labels; default mapping via
   `mapsFrom`.
7. **Executable list refresh** with fixture packages: none → row hidden, `Vanilla`
   selected; two packages with executables (order, item texts, outdated tooltip and red
   colour); disabling one; warning box Yes/No flows; 80 % truncation.
8. **Argument builder** (pure function, no process): full argument list for several
   panel states (password empty/whitespace/set, Steam ID present/absent, lenient
   handshake), exact order and `True`/`False` spelling; executable path per platform
   and for a mod executable.
9. **Layout unit tests** (fixture styles with simple rectangles, fixture font with known
   metrics): every rectangle of §3 at 1920×1080, 1280×720, 2560×1440 and an ultrawide
   2560×1080, with and without the executable row; description height; arrow height cap.
10. **Screenshot parity** (ignored, install + reference screenshots captured by hand):
    the panel open at 1920×1080 and 1280×720, English and Russian (and French for the
    joiner), each play style once, hover on an arrow, the language drop-down open, a
    focused name box with caret, the name-box flash, the three message boxes; resolve
    the UNVERIFIED items (stretch result and drop-down overlap at 720p, 1280×720 frame
    size, arrow cap rounding, hash-wait cancel, Escape with an open drop-down).
11. **Install check** (ignored): the five `PlayStyleBanner.*` styles exist with a `None`
    sprite and a `bannercolor`; all text keys of §10 exist in every shipped language.
