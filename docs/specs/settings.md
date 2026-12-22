# Player settings (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79. Describes the player settings
file `config_player.xml`: what it contains, how it is read, defaulted, shown in the
settings menu, applied and written. Covers graphics, audio/voice and the root
(general) attributes. Key bindings, content package list, server filters, player
appearance and campaign settings that are stored in the same file are listed only as
far as the file layout needs them. Written in our own words; no code copied.

Path abbreviations: `S/` = `Barotrauma/BarotraumaShared/SharedSource/`,
`C/` = `Barotrauma/BarotraumaClient/ClientSource/`,
`M/` = `Libraries/MonoGame.Framework/Src/MonoGame.Framework/`,
`L/` = `Libraries/BarotraumaLibs/BarotraumaCore/`.

## Sources

- `S/Settings/GameSettings.cs` (enums, defaults, load, apply-on-change, save)
- `S/Serialization/StructSerialization.cs` (attribute naming and value parsing for the settings structs)
- `S/Serialization/XMLExtensions.cs` (attribute lookup, empty values, colour hex output)
- `S/Utils/SafeIO.cs` (first write of the file)
- `C/Settings/SettingsMenu.cs` (tabs, controls, ranges, labels, resolution list, apply/close)
- `C/GUI/GUIScrollBar.cs`, `L/Utils/MathUtils.cs` (slider snapping and rounding)
- `C/GUI/GUIDropDown.cs`, `C/GUI/GUIListBox.cs` (dropdown with a value not in the list)
- `S/Utils/ToolBox.cs` (percentage label)
- `C/GameMain.cs` (graphics mode application, first-run resolution, frame limiter, focus pause/mute, language prompt)
- `M/SDL/SDLGameWindow.cs` (target display), `M/Display.cs` (display count and names)
- `M/Graphics/GraphicsAdapter.Legacy.cs` (Linux/macOS display modes), `M/Graphics/GraphicsAdapter.DirectX.cs` (Windows display modes)
- `M/MonoGame.Framework.*.NetStandard.csproj`, `Barotrauma/BarotraumaClient/{Windows,Linux}Client.csproj` (which adapter code each platform uses)
- `S/Timing.cs` (frame limit meaning)
- `C/GUI/GUI.cs`, `C/GUI/GUIPrefab.cs`, `C/Items/Inventory.cs` (HUD, inventory and text scale)
- `C/Map/Lights/LightManager.cs` (light map scale, visible light limit, LOS mode)
- `C/Screens/GameScreen.cs` (chromatic aberration, radial distortion)
- `C/Particles/ParticleManager.cs` (particle limit)
- `C/Utils/TextureLoader.cs` (texture compression)
- `C/Sounds/SoundManager.cs`, `C/Sounds/SoundChannel.cs`, `C/Sounds/VoipSound.cs` (volumes, output device, compression, attenuation)
- `C/Networking/Voip/VoipCapture.cs`, `C/Networking/Voip/VoipClient.cs`, `C/Networking/Client.cs`, `S/Networking/Voip/VoipConfig.cs` (voice settings)
- `C/DebugConsole.cs` (`togglevoicechatfilters`)
- `S/Text/TextPack.cs`, `S/Text/TextManager.cs` (`None` and default language)
- Install: `config_player.xml` (file shape), `Content/Texts/English/*.xml` (label formats)

Related specs: `xml-reading.md` (attribute lookup, number/colour forms),
`texts.md` §5 (language selection and fallback).

## 1. File and structure

- File name `config_player.xml`, in the game's working directory (the install folder).
- Root element `<config>`. Children (in written order, §8): `graphicssettings`, `audio`,
  `contentpackages`, `serverfilters`, `player`, `ignoredhints`, `debugconsolemapping`,
  `tutorials`, `submarinesettings`, `keymapping`, `inventorykeymapping`, `editorimages`,
  `campaignsettings`.
- Settings of a group are attributes of one element. Attribute names are the
  lowercase names listed below (one exception: root `DismissedNotifications`, written
  in mixed case). Reading matches attribute names ignoring case; the first matching
  attribute in document order wins (`xml-reading.md` §2).
- Reading graphics: every child named `graphicsmode` or `graphicssettings` (names
  ignoring case; `graphicsmode` is a legacy name) is applied in document order, each
  one overriding the values set by the previous. Same for every `audio` child.
- Unknown attributes are ignored. Attributes are never required.

## 2. Value parsing (all groups)

Each setting starts at its built-in default (§3–§5 tables), then the attribute, if
present, overrides it:

- **Missing attribute, or empty value (`x=""`)**: the default stays. No warning.
- **bool**: .NET boolean parsing: `true`/`false` in any letter case, surrounding
  whitespace allowed. Anything else (`1`, `yes`) → default stays, silently.
- **int**: invariant culture, very permissive number form (whitespace, sign, group
  separators `,`, a decimal point whose fraction is all zeros, exponent, parentheses
  for negative, currency sign). `"1920.0"` is accepted; `"1.7"` fails. Failure or a
  value outside 32-bit range → default stays, silently. There is no float fallback
  here (unlike the content helper in `xml-reading.md` §4.2).
- **float**: invariant culture, `.` decimal separator, sign and exponent allowed, no
  group separators. `NaN`/`Infinity` are accepted by .NET parsing (UNVERIFIED that the
  game survives them). Failure → default stays.
- **enum**: .NET enum parsing **case-sensitive** (UNVERIFIED by test; the overload used
  has no ignore-case flag): the exact member name, or any integer (even one that is not
  a defined member, e.g. `losmode="7"`), or comma-joined names (combined as flags, e.g.
  `"Windowed, Fullscreen"` → value 1|2 = 3). Surrounding whitespace allowed. Failure →
  default stays. Undefined numeric values are kept and written back as the number.
- **language**: case-insensitive identifier.
- **colour**: `xml-reading.md` §4.5.
- **audio device names**: stored XML-name-encoded (.NET `XmlConvert.EncodeName`: e.g. a
  space becomes `_x0020_`), decoded on read with the matching decode. A plain name
  without escapes reads back unchanged.
- **No setting is range-checked or clamped on load.** Out-of-range values are kept in
  memory, used as-is where the code uses them (§9), and written back unchanged on the
  next save. A setting is only brought into range when the player moves its slider.

## 3. Graphics: `<graphicssettings>`

Enums: `WindowMode` = `Windowed` (0), `Fullscreen` (1), `BorderlessWindowed` (2).
`LosMode` = `None` (0), `Transparent` (1), `Opaque` (2).

Slider notation: `min–max, N positions` means the control snaps to N evenly spaced
positions (step = (max−min)/(N−1)), see §6.

| Attribute | Type | Default | Allowed / menu control | Load/use clamping | Affects |
|---|---|---|---|---|---|
| `display` | int | `0` | Dropdown "TargetDisplay": one entry per monitor, indices `0`…`count−1` in index order (§7.2) | Index outside `0…count−1` → window goes to display 0; value kept in file | Monitor the window is placed on |
| `width` | int | `0` (not set) | Resolution dropdown (§7.1), writes width and height together | ≤0 → desktop size of current display; Windowed: min(width, desktop width); Borderless: always desktop width (§7.3) | Back buffer width |
| `height` | int | `0` (not set) | as `width` | as `width` | Back buffer height |
| `displaymode` | `WindowMode` | `BorderlessWindowed` (debug builds: `Windowed`) | Dropdown "DisplayMode": `Windowed`, `Fullscreen`, `BorderlessWindowed` (enum order); label = text key equal to the member name | none; undefined numbers behave like a windowed mode without the desktop-size clamp (UNVERIFIED) | Window mode (§7.3) |
| `vsync` | bool | `true` | Tickbox "EnableVSync" | – | Vertical sync; also disables the frame limiter |
| `compresstextures` | bool | `true` | Tickbox "EnableTextureCompression" | – | Textures loaded after this point are DXT5-compressed in memory if both sides are multiples of 4 (others: error for Vanilla/DLC files, warning for mods, loaded uncompressed). Already loaded textures are not reloaded |
| `framelimit` | int | `300` | **not in menu** (file only) | ≤0 = unlimited | Max frames per second; only enforced when `vsync` is false (the draw call sleeps in 1 ms steps until 1/limit s have passed) |
| `particlelimit` | int | `1500` | Slider "ParticleLimit": 100–1500, 15 positions (step 100); label: integer | values < 4 are ignored by the particle system (previous limit kept; at startup the limit stays 0 = no particles, UNVERIFIED) | Max live particles; read every particle update |
| `specularity` | bool | `true` | **not in menu** | – | Nothing: read and written but unused in this version |
| `chromaticaberration` | bool | `true` | Tickbox "ChromaticAberration" | – | Constant base chromatic aberration in the game screen post-process (level and affliction aberration still apply when off) |
| `losmode` | `LosMode` | `Transparent` | Dropdown "LOSEffect": `None`, `Transparent`, `Opaque`; labels from keys `LosModeNone`, `LosModeTransparent`, `LosModeOpaque` (English shows *Translucent* for `Transparent`) | none | Line-of-sight rendering: none / dimmed outside LOS / hidden outside LOS. Used in single player and editors; in multiplayer the server's value is used |
| `hudscale` | float | `1` | Gameplay tab, slider "HUDScale": 0.75–1.25, 51 positions (step 0.01); label percent | none | Multiplies the GUI scale: ((UI width/1920 + height/1080)/2) × hudscale; UI width = height×16/9 on aspect > 2.3. Change rebuilds HUD layout |
| `inventoryscale` | float | `1` | Gameplay tab, slider "InventoryScale": 0.75–1.25, 51 positions; label percent | none | Inventory slot scale: ((width/1920 + height/1080)/2.5) × inventoryscale |
| `lightmapscale` | float | `1` | Slider "LightMapScale": 0.5–1.0, 11 positions (step 0.05); label percent | none (0 would request zero-size render targets, UNVERIFIED crash) | Light map, limb light map, highlight map and LOS texture are (window size × scale), truncated; recreated when the value changes by > 0.01 |
| `visiblelightlimit` | int | `100` | Slider "VisibleLightLimit": 10–510, 21 positions (step 25: 10, 35, …, 485, 510); label integer, or text `unlimited` when > 500; choosing 510 stores `2147483647` (int max) | none (negative would index out of range, UNVERIFIED crash) | Max shadow-casting lights drawn per frame outside editors; extra ones are dropped |
| `textscale` | float | `1` | Gameplay tab, slider "TextScale": 0.75–1.25, 51 positions; label percent | none | Font pixel sizes = round(size × textscale); fonts rebuilt when the change exceeds 2⁻⁷ |
| `radialdistortion` | bool | `true` | Tickbox "RadialDistortion" | – | Whether affliction-driven radial distortion is added to the post-process |

Abyssal deviation (`docs/adr/0023-texture-pipeline.md` §4, user decision 2026-12-20):
`compresstextures` selects **BC7** (visually lossless, encoded once into Abyssal's
cache folder) instead of DXT5, under the same rules (sides multiples of 4, applies to
textures loaded afterwards); GUI textures stay uncompressed.

Note on the default grid: `visiblelightlimit` 100 is not one of the slider positions;
the slider shows the nearest position (110) while the label still says 100 until the
slider is moved (§6).

## 4. Audio and voice: `<audio>`

Enum `VoiceMode` = `Disabled` (0), `PushToTalk` (1), `Activity` (2).

| Attribute | Type | Default | Allowed / menu control | Load/use clamping | Affects |
|---|---|---|---|---|---|
| `musicvolume` | float | `0.3` | Slider "MusicVolume": 0–1, 101 positions (step 0.01); label percent | none; effective source gain is capped at 1 by OpenAL (sources have max gain 1) | Gain multiplier of the music category |
| `soundvolume` | float | `0.5` | Slider "SoundVolume": 0–1, 101 positions; label percent | as above | Gain of the default and water-ambience categories; splash video volume = clamp(2 × soundvolume, 0, 1) |
| `uivolume` | float | `0.3` | Slider "UiSoundVolume": 0–1, 101 positions; label percent | as above | Gain of the UI sound category |
| `voicechatvolume` | float | `0.5` | Slider "VoiceChatVolume": 0–2, 201 positions (step 0.01); label percent (0–200 %) | voice category multiplier uses min(value, 1); the per-voice gain uses the full value, and above 1 the decoded samples are amplified and clipped to [−1, 1] | Loudness of other players' voices |
| `voicechatcutoffprevention` | int | `200` | Slider "CutoffPrevention": 0–500, 26 positions (step 20); label `<n> ms` | none | Milliseconds of audio still sent after push-to-talk is released / level drops below the gate (consumed in 20 ms capture buffers) |
| `microphonevolume` | float | `5` | Slider "MicrophoneVolume": 0–10, 101 positions (step 0.1); label percent of the raw value (default shows 500 %, max 1000 %) | captured samples × value, clamped to the 16-bit range | Microphone gain |
| `muteonfocuslost` | bool | `false` | Tickbox "MuteOnFocusLost" | – | Listener gain 0 while the window is not active |
| `dynamicrangecompressionenabled` | bool | `true` | Tickbox "DynamicRangeCompression" | – | Automatic master gain reduction when total playback amplitude exceeds 1 (immediate drop, slow recovery); off → gain 1 |
| `usedirectionalvoicechat` | bool | `true` | Tickbox "DirectionalVoiceChat" | – | On: voices are positioned at the speaker in 3D. Off: no position, gain falls off linearly with distance between near and far range |
| `voipattenuationenabled` | bool | `true` | Tickbox "VoipAttenuation" | – | In multiplayer, other sound categories are ducked while someone speaks, recovering 0.2 s after the last voice |
| `voicesetting` | `VoiceMode` | `PushToTalk` | Dropdown "VCInputMode": `Disabled`, `PushToTalk`, `Activity`; labels `VoiceMode.<member>`, tooltips `VoiceMode.<member>Tooltip` | forced to `Disabled` (in memory) when no capture device can be opened | Voice capture mode |
| `audiooutputdevice` | string (name-encoded) | `""` | Dropdown "AudioOutputDevice": OpenAL output device list, in the order OpenAL returns; label = device name with a leading `OpenAL Soft on ` (ignoring case) removed; plus a "RefreshAudioDevices" button. macOS: read-only label with the current device | empty → OpenAL default device; a name not in the device list (ignoring case) → first device; the chosen name replaces the setting in memory | Playback device |
| `voicecapturedevice` | string (name-encoded) | `""` | Dropdown "AudioInputDevice": OpenAL capture device list, same labelling and refresh button; macOS: label | open tries: the named device with a large buffer, then with a smaller buffer, then the default device; all fail → error box, `voicesetting` → `Disabled` | Microphone |
| `noisegatethreshold` | float (dB) | `0` | Shown only when `voicesetting` = `Activity`: a level meter with an overlaid slider, no numeric label (§6.2) | none | Voice is sent in Activity mode when the buffer's peak level in dB is strictly greater than this. The measured level is capped at 0 dB, so the default 0 never triggers until lowered |
| `disablevoicechatfilters` | bool | `false` | **not in menu**; console command `togglevoicechatfilters [true/false]` (no argument toggles) | – | Turns off radio and muffle filters on received voices |

## 5. Root (general) attributes of `<config>`

Enums: `EnemyHealthBarMode` = `ShowAll`, `BossHealthBarsOnly`, `HideAll`.
`InteractionLabelDisplayMode` = `Everything`, `InteractionAvailable`, `LooseItems`.

| Attribute | Type | Default | Menu control | Affects (one line) |
|---|---|---|---|---|
| `version` | string | `0.0.0` when missing | – | Game version that wrote the file; only used for key-binding migrations. Always rewritten as the running version |
| `language` | language id | `None` (client), `English` (dedicated server) | Gameplay tab dropdown "Language": all available languages, sorted by their translated name, ignoring case (ordinal under the invariant globalization of shipped builds) | UI language; `None` triggers the first-run language picker (`texts.md` §5) |
| `verboselogging` | bool | `false` | – | Extra logging; also saves console logs |
| `savedebugconsolelogs` | bool | `false` | – | Save debug console logs to disk |
| `savepath` | string | empty | – | Custom save folder; empty = platform default |
| `subeditorundobuffer` | int | `32` | – | Sub editor undo depth, clamped to 1…10240 on use |
| `maxautosaves` | int | `8` | – | Sub editor autosaves kept |
| `autosaveintervalseconds` | int | `300` | – | Sub editor autosave interval |
| `subeditorbackground` | colour | `#0D2545` (13, 37, 69, 255) | (sub editor) | Editor background colour; written as `#RRGGBB`, plus `AA` only if alpha < 255 |
| `enablesplashscreen` | bool | `true` | – (Abyssal: launcher Play tab switch "Play intro videos at startup", `video-playback.md` D3) | Intro videos (also skipped by `-skipintro`) |
| `pauseonfocuslost` | bool | `true` | Gameplay tickbox "PauseOnFocusLost" | Open pause menu when the window loses focus; single player only, not in menus, lobby or editors, release builds only |
| `aimassistamount` | float | `0.05` | Controls tab slider "AimAssist": 0–1, 101 positions; label percent. The key-binding "reset to defaults" button moves this slider and its label to 5 % but does not call the slider's change handler, so the pending value appears not to change (UNVERIFIED in game) | Aim assist strength (×1.5 in water) |
| `enablemouselook` | bool | `true` | Controls tickbox "EnableMouseLook" | Camera follows cursor (default zoom 1.3 vs 1.0) |
| `showenemyhealthbars` | `EnemyHealthBarMode` | `ShowAll` | Gameplay dropdown, enum order, labels `ShowEnemyHealthBars.<member>` | Enemy health bars; server value overrides in multiplayer |
| `chatspeechbubbles` | bool | `true` | Gameplay tickbox | Speech bubbles over speaking characters |
| `interactionlabeldisplaymode` | `InteractionLabelDisplayMode` | `Everything` | Gameplay dropdown, enum order, labels `InteractionLabels.<member>` | Which interaction labels are shown |
| `chatopen` | bool | `true` | – (remembered UI state) | Chat box open |
| `crewmenuopen` | bool | `true` | – (remembered UI state) | Crew list open |
| `showoffensiveserverprompt` | bool | `true` | – (prompt checkbox) | Warn before joining servers flagged offensive |
| `tutorialskipwarning` | bool | `true` | – (prompt checkbox) | Warn about skipping tutorials |
| `corpsedespawndelay` | int | `600` | – | Seconds before corpses despawn |
| `corpsedespawndelaypvp` | int | `60` | – | Same, PvP mode |
| `corpsespersubdespawnthreshold` | int | `5` | – | Corpse count per sub that speeds up despawning |
| `usedualmodesockets` | bool | `true` (`false` on macOS) | – | IPv4/IPv6 dual-stack sockets |
| `disableingamehints` | bool | `false` | Gameplay tickbox "DisableInGameHints" (+ "ResetInGameHints" button that clears `<ignoredhints>` after confirmation) | In-game hints off |
| `autoordermodlist` | bool | `true` | Mods tab tickbox | Automatic mod load ordering |
| `enablesubmarineautosave` | bool | `true` | – | Sub editor autosave |
| `quickstartsub` | identifier | empty (debug builds: `Humpback`) | – | Debug quick-start submarine |
| `remotemainmenucontenturl` | string | `https://www.barotraumagame.com/gamedata/` | – | Main menu remote content; an attribute present but empty means "disabled" (special case, unlike §2) |
| `remotecontenttimeoutseconds` | float | `15` | – | HTTP timeout for remote content |
| `savedcampaignsettings` | – | – | – | Write artefact: written as the text of an internal value (observed `""`), never read back. Write it as `""` |
| `disableglobalspamlist` | bool | `false` | – | Ignore the global server spam list (client only) |
| `DismissedNotifications` | identifier list | empty | – | Comma-separated main-menu notifications already dismissed (client only) |

Other Gameplay tab items not stored here: "clear server list filters" button, game
analytics consent tickbox (stored elsewhere, not on macOS).

## 6. Menu controls

### 6.1 Sliders

- A slider has a value range [min, max] and N positions. Internally it holds a
  normalised position in [0, 1]; displayed/stored value = min + position × (max − min).
- Opening the menu: the position is set from the current value, normalised and
  **clamped to [0, 1]**, then snapped to the nearest step (round half to even). The
  label beside it is computed from the **raw current value**, so an out-of-range or
  off-grid value shows its own label (e.g. `hudscale="2"` → bar at 125 %, label
  "200%") until the slider is moved.
- Moving the slider: the new snapped value is written to the pending config and the
  label is updated. Stored values are therefore min + k × step as a float, and may
  carry float noise when written (e.g. `1.0500001`).
- Percent label: `percentageformat` text with `[value]` = round(v × 100) to an
  integer (round half to even); English format `[value]%`.
- Integer settings (`particlelimit`, `visiblelightlimit`, `voicechatcutoffprevention`)
  store round(v).

### 6.2 Noise gate control

- Shown (label and slider) only while the pending `voicesetting` is `Activity`; the
  level meter is always shown.
- Meter: fill = ((dB + 100) / 100)², where dB is the last captured peak level (0 when
  silent / no capture). Colour: Activity → green above the threshold, orange below;
  PushToTalk → green; Disabled → light grey.
- Slider over the meter: position p in [0, 1] with step 0.01; threshold =
  −100 + 100 × √p dB (so −100 … 0 dB). Initial p = ((threshold + 100)/100)².

### 6.3 Dropdowns

- Entries in the stated order; the entry equal to the current value is selected.
  If the current value is not in the list (e.g. `display` out of range, undefined enum
  number), nothing is selected (blank, UNVERIFIED appearance) and the value is kept.

### 6.4 Tabs, apply and cancel

- Tabs in order: Graphics, Audio & voice chat, Controls, Gameplay, Mods, Mod settings,
  DLC. The menu edits a copy of the current settings.
- Graphics tab: left column Resolution, Display mode, Target display, VSync, Texture
  compression; right column LOS effect, Light map scale, Visible light limit, Radial
  distortion, Chromatic aberration, Particle limit.
- Audio tab: left column output device (+ refresh), Sound, Music, UI volumes, Mute on
  focus lost, Dynamic range compression, Voice chat volume, Directional voice chat,
  VoIP attenuation; right column input device (+ refresh), input mode, noise gate,
  microphone volume, cutoff prevention.
- Opening the audio tab outside a multiplayer session (re)starts voice capture on the
  pending capture device for the meter; if that fails the pending `voicesetting`
  becomes `Disabled`.
- Volume sliders (sound, music, UI, voice) preview live. "Close"/"Cancel" restores
  the saved volumes and discards pending changes. The button reads "Cancel" while
  there are pending changes.
- "Apply" (enabled only with pending changes) makes the pending copy current (§10)
  and saves the file (§8).

## 7. Display handling

### 7.1 Resolution list

1. Take the display modes reported for the adapter:
   - Linux/macOS (SDL backend): all modes of the monitor the window is currently on,
     one entry per distinct width×height (refresh rates merged), then sorted
     smallest-first by a "both sides ≤" comparison. Order between modes where neither
     is smaller in both dimensions (e.g. 1280×1024 vs 1366×768) is not well defined:
     UNVERIFIED, check on a real multi-mode monitor; ascending by width then height is
     the expected result.
   - Windows (DXGI backend): the modes of the first output of the first GPU, as DXGI
     lists them (ascending, UNVERIFIED), duplicates removed. Does not follow the
     target display.
2. Keep only 32-bit colour modes, and only those with width ≥ **1024** and height ≥
   **540**.
3. If the current `width`×`height` is not in the list, append it at the end.
4. Labels: `<width>x<height>` (lowercase `x`, no spaces).
5. Choosing an entry sets both `width` and `height` in the pending config.

There is no other minimum: a smaller resolution in the file is used as is.

### 7.2 Monitor selection (`display`)

- Dropdown entries: indices 0 … (SDL display count − 1). Label for index 0: text
  `PrimaryDisplayFormat`, others `SecondaryDisplayFormat`, with `[num]` = the index
  (0-based) and `[name]` = the SDL display name (English: `[num]: [name] (Primary)` /
  `[num]: [name]`).
- Applying: if the window is not already on that display and is currently not in
  `Windowed` mode, it first leaves fullscreen. An index outside the valid range is
  treated as 0. If the window is on another display it is moved to the centre of the
  target display. Then the window mode is applied (§7.3).
- The desktop size used for the Windowed clamp and Borderless size is read *before*
  the move, from the display the window is on at that moment (UNVERIFIED whether a
  second pass corrects it when monitors differ in size).

### 7.3 Applying width, height and mode

Order on every graphics apply (startup and after settings change):

1. Take `width`/`height`. If either is ≤ 0, use the current desktop size of the
   window's display and write it into the settings (memory).
2. `BorderlessWindowed`: always use the desktop size (overwrites width/height in
   memory). `Windowed`: width = min(width, desktop width), height = min(height,
   desktop height), written back. `Fullscreen`: exact width/height (hardware mode
   switch), no clamp.
3. 32-bit back buffer, no multisampling, vsync from `vsync`; monitor and mode
   (§7.2): Fullscreen = exclusive fullscreen; Borderless = borderless window covering
   the desktop (after applying, the actual back buffer size is re-read and used);
   Windowed = bordered window of the given size, not user-resizable.
4. Fonts and size limits are recalculated when the apply came from the settings
   menu.

## 8. Writing the file

- Written on: first run (immediately, with defaults), after the first-run language
  choice, on settings Apply, and by many other features that change stored state.
- Root `<config>` attributes, in this order: `version` (running game version), then
  the §5 attributes in the order of the table from `language` to
  `disableglobalspamlist`, then `DismissedNotifications` last.
- Child order: `graphicssettings` (attributes in this order: `display`, `width`,
  `height`, `vsync`, `compresstextures`, `framelimit`, `displaymode`, `particlelimit`,
  `specularity`, `chromaticaberration`, `losmode`, `hudscale`, `inventoryscale`,
  `lightmapscale`, `visiblelightlimit`, `textscale`, `radialdistortion`), `audio`
  (attributes in this order, same as the §4 table: `musicvolume`, `soundvolume`, `uivolume`,
  `voicechatvolume`, `voicechatcutoffprevention`, `microphonevolume`,
  `muteonfocuslost`, `dynamicrangecompressionenabled`, `usedirectionalvoicechat`,
  `voipattenuationenabled`, `voicesetting`, `audiooutputdevice`,
  `voicecapturedevice`, `noisegatethreshold`, `disablevoicechatfilters`),
  `contentpackages` (a comment with the core package name, `corepackage path=…`,
  `regularpackages` containing a name comment + `package path=…` per enabled mod),
  `serverfilters`, `player`, `ignoredhints`, `debugconsolemapping`, `tutorials`,
  `submarinesettings` (`SubmarineWithRemoteStorage path=…` children), `keymapping`,
  `inventorykeymapping` (`slot0`…`slot9`), `editorimages`, `campaignsettings`.
- Every attribute is always written, defaults included.
- Value forms: bool `true`/`false` (lowercase); int and float invariant culture,
  shortest round-trip form (`1`, `0.3`, `2147483647`); enums by member name (number
  if undefined); colour `#RRGGBB[AA]`; device names name-encoded; language as its
  identifier text.
- Format: UTF-8 **with BOM**, no XML declaration, two-space indentation, each
  attribute on its own line indented two spaces deeper than its element, `/>` after
  the last attribute, no newline after the closing root tag. Line ends are the
  platform newline (the observed file, written by the Windows build, uses CRLF; Linux
  build LF: UNVERIFIED).
- The file is written twice in a row (a safe-write with up to 4 retries on I/O errors
  250 ms apart, then the formatted write); a failure of the second write logs an error
  and leaves the first version.

## 9. Startup and first run

1. If `config_player.xml` exists and parses, settings = defaults overridden by the
   file (§2). If it is missing **or fails to parse** (malformed XML), settings =
   defaults and the file is **written immediately**, replacing a malformed file.
2. First-run defaults are exactly the Default columns of §3–§5: `language` `None`,
   `width`/`height` 0, `displaymode` `BorderlessWindowed`, `display` 0, and so on. The
   file written at this moment contains `language="None"`, `width="0"`,
   `height="0"`.
3. Graphics are applied (§7.3) when the window is created: width/height 0 resolves
   to the **desktop resolution of the display the window starts on**, and Borderless
   would force that size anyway. So the first-run resolution is the current desktop
   resolution of that monitor (on Windows: the first output of the first GPU).
4. With `language` `None` the client shows the language picker; after the choice the
   settings are saved, which also stores the resolved width/height.
5. Audio: the output device resolves as in §4 and the resolved name is kept in memory
   (saved with the next save).

## 10. Applying changed settings (Apply in the menu)

When a new settings set replaces the current one:

- width, height, vsync, displaymode or display changed → full graphics apply (§7.3)
  with font recalculation; otherwise a textscale change > 2⁻⁷ → fonts recalculated.
- Output device changed → output device reopened. Capture device changed → capture
  restarted on it (if capture is running).
- hudscale changed (not nearly equal) → HUD areas rebuilt.
- Any key binding changed → item texts that show key names are re-parsed.
- Volumes are always re-applied: sound → default + water ambience categories, UI,
  music, voice = min(voicechatvolume, 1).
- Language changed → language change handling (`texts.md` §5).
- Everything else is read live where used (no apply step).

## 11. Out-of-range values summary

No clamping on load or save (§2). Behaviour of notable cases:

- `width`/`height` ≤ 0 → desktop size. Larger than the desktop → clamped only in
  Windowed. Below 1024×540 → used as is.
- `display` out of range → display 0 used; file keeps the value.
- `framelimit` ≤ 0 → unlimited.
- **Abyssal deviation** (user decision 2026-12-22): without vsync there is no limit by default (0
  instead of 300), and a 300 read from the original's settings counts as "not chosen". Without a
  limit the game view and the renderer both run as fast as they can; the renderer draws a frame
  only once, so every counted frame shows something new. Menus and loading screens keep to the
  display's refresh rate.
- `particlelimit` < 4 → ignored by the particle system.
- `visiblelightlimit`: any non-negative value works; > 500 shows "Unlimited" in the
  menu.
- `hudscale`, `inventoryscale`, `textscale`, `lightmapscale`: used unclamped; zero or
  negative values give a broken or crashing UI/renderer (UNVERIFIED).
- Volumes: used unclamped; OpenAL caps source gain at 1; negative gains are an
  OpenAL error that is logged (UNVERIFIED).
- `voicechatvolume` > 1 amplifies voices with clipping; `microphonevolume` any
  non-negative value, samples clipped.
- `noisegatethreshold` ≥ 0 → Activity mode never transmits; below −100 → always
  transmits (any captured level beats it).
- Enums: unknown names → default; unknown numbers kept.
- Sliders bring a value into range only when moved (§6.1).

For Abyssal: reproduce the read/keep/write-back behaviour exactly (so a file round-trips
unchanged); clamping for safety may be done at the point of use without changing the
stored value.

## 12. Test plan

- Fixtures (hand-written): empty `<config/>`; full file matching the install's shape;
  file with mixed-case attribute names; file with duplicates (`Width` and `width`);
  out-of-range values (`hudscale="2"`, `display="9"`, `framelimit="-1"`,
  `losmode="7"`, `displaymode="borderlesswindowed"`, `vsync="1"`, `width="1920.0"`,
  `width="1.7"`); `RemoteMainMenuContentUrl=""`; legacy `<graphicsmode>` before and
  after `<graphicssettings>`; malformed XML.
- Checks: defaults for every missing attribute; empty-value handling; enum and number
  parsing per §2; round trip load → save reproduces attribute order, value forms and
  formatting byte-for-byte (BOM, indentation, attribute-per-line) against the install
  file; device name encode/decode of a name with spaces.
- Menu checks: slider position/label for on-grid, off-grid and out-of-range values;
  `visiblelightlimit` 510 ↔ `2147483647`; resolution list filtering (< 1024×540
  dropped, current appended).
- Parity (manual, real game): first-run resolution on a non-1080p monitor; resolution
  list order on a monitor with non-nested modes; behaviour with `display` set to a
  missing monitor; case-sensitivity of enum values.
