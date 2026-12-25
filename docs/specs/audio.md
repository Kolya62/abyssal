# Audio (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79. Describes the original
client's audio as far as the **menus** need it now: the sound content files, sound
categories and volume settings, UI sounds, menu music, output devices and the playback
engine facts that decide how things sound. In-game parts (positional sounds, muffling,
damage sounds, ambience, in-game music selection) are specified in `world-audio.md`;
voice chat in `net-voice.md`.
Written in our own words; no code copied.

Related specs: `settings.md` §4 (audio setting names, defaults, storage), `settings.md`
§10 (apply), `settings-menu.md` §5 and §11 (Audio tab, live preview, close/apply),
`gui-layout.md` §12 (which components trigger which UI sound), `main-menu.md` §10,
`content-packages.md` §4–§6 (paths, overrides, errors), `xml-reading.md` §4 (attribute
parsing).

"Derived" = follows from reading the code, not yet heard or measured in the running
game. Path abbreviations: `C/` = `Barotrauma/BarotraumaClient/ClientSource/`,
`S/` = `Barotrauma/BarotraumaShared/SharedSource/`, `L/` = `Libraries/`.

## Sources

- `C/Sounds/SoundManager.cs` (device open/retry/loss, source pools, categories, gain
  multipliers, dynamic range compression, VoIP attenuation, stream thread)
- `C/Sounds/SoundChannel.cs` (one playing instance: gain, looping, muffle swap,
  streaming buffers, amplitude, fade-out-and-dispose)
- `C/Sounds/Sound.cs`, `C/Sounds/OggSound.cs`, `C/Sounds/SoundBuffer.cs` (decoding,
  buffered vs streamed, instance limit, amplitude tables, buffer pool)
- `C/Sounds/SoundPrefab.cs` (sound content element kinds, identifiers, music and UI
  sound attributes)
- `C/Sounds/SoundPlayer.cs` (music selection and fades, UI sound playing, ambience,
  damage sounds, muffle decision)
- `C/Sounds/SoundFilters.cs` (muffle low-pass; later; Ms-PL licensed third-party code,
  reference only)
- `C/Sounds/VideoSound.cs`, `C/Media/Video.cs` (video audio category)
- `C/Sounds/VoipSound.cs`, `C/Networking/Voip/VoipCapture.cs`,
  `S/Networking/Voip/VoipConfig.cs` (voice, `net-voice.md`)
- `C/Sounds/OpenAL/Alc.cs`, `C/Sounds/OpenAL/Al.cs` (device list parsing, which
  specifiers are used per platform; the binding itself is MIT, the behaviour is
  OpenAL's)
- `C/GUI/GUI.cs` (`GUISoundType`, HUD message sound), `C/GUI/GUIButton.cs`,
  `C/GUI/GUITickBox.cs`, `C/GUI/GUIScrollBar.cs`, `C/GUI/GUIListBox.cs`,
  `C/GUI/GUITextBox.cs`, `C/GUI/GUINumberInput.cs`, `C/GUI/GUIDropDown.cs`,
  `C/GUI/GUIContextMenu.cs`, `C/GUI/ChatBox.cs` (UI sound triggers)
- `C/Screens/MainMenuScreen/MainMenuScreen.cs`,
  `C/Screens/ServerListScreen/ServerListScreen.cs`,
  `C/Steam/WorkshopMenu/Mutable/InstalledTab.cs`, `C/DebugConsole.cs` (menu-specific
  UI sounds)
- `C/Settings/SettingsMenu.cs` (Audio tab: device lists, name trimming, live volume
  preview, refresh)
- `S/Settings/GameSettings.cs` (apply: device reopen, volume re-application)
- `C/GameMain.cs` (sound system creation order, listener gain per frame, where music
  and the sound manager are updated), `S/Timing.cs` (fixed 60 Hz step)
- `S/ContentManagement/ContentFile/SoundsFile.cs`,
  `S/ContentManagement/ContentFile/GenericPrefabFile.cs`, `S/Prefabs/Prefab.cs`,
  `S/Prefabs/PrefabCollection.cs`, `S/Prefabs/PrefabSelector.cs` (file structure,
  overrides)
- `L/OpenAL-Soft/oal_soft.diff` (patches applied to the bundled OpenAL Soft)
- Bundled OpenAL Soft binaries (`soft_oal_x64.dll` in the install,
  `Barotrauma/BarotraumaClient/libopenal.so.1` in the reference repo): both report
  version **1.20.1**
- Install: `Content/ContentPackages/Vanilla.xml` (one `Sounds` file),
  `Content/Sounds/sounds.xml`, `DLC/Home & Harbor/Content/Sounds.xml`,
  `config_player.xml` (`<audio>`), `Content/**/*.ogg` (formats probed with ffprobe)

## 1. Terms

- **Sound**: one decoded (or streamable) audio file, created for each sound content
  element (§2). Several elements may point at the same file; each gets its own sound
  object.
- **Channel**: one playing instance of a sound. It owns an output **source** from a
  fixed pool (§7.1) while it plays. It has a base gain, an optional position, a
  frequency multiplier, near/far distances, a looping flag, a muffle flag and a
  **category**.
- **Category**: an identifier on the channel (`default`, `ui`, `music`,
  `waterambience`, `voip`, `video`) that selects the volume multipliers of §3.
- **Pool**: the set of output sources a sound may use: `Default` (32) or `Voice` (16).

## 2. Sound content files

### 2.1 Content type and structure

- Content type `Sounds` (`<Sounds file="…"/>` in the package file). Required in a core
  package (`content-packages.md` §2.2). Its hash contribution is blank: sound files do
  not affect the multiplayer content hash.
- The file is a generic prefab file: the root is either the plural container `sounds`
  (case-insensitive), `override`, `clear`, or a single sound element. Inside a
  container, children are loaded recursively; elements inside `override` (any depth)
  load as overrides (`content-packages.md` §5.2).
- **Every element name other than `sounds` is a sound element** (there is no list of
  allowed names). The element name decides the kind (§2.2). Unknown names are not an
  error; they are generic sounds that game code may look up by name.
- Each element creates its sound immediately when the file loads (decoding of buffered
  sounds runs in the background, §7.2).

### 2.2 Element kinds

| Element name (case-insensitive) | Kind | Streamed | Used by |
|---|---|---|---|
| `music` | background music clip (§2.5) | yes | music player (§5) |
| `guisound` | UI sound (§2.6) | no | UI sounds (§4) |
| `damagesound` | damage sound (§2.7) | no | later |
| `waterambiencein`, `waterambienceout`, `waterambiencemoving` | single active prefab per name (override wins) | no | later (water ambience) |
| `startupsound` | single active prefab | no | not played anywhere in 1.15.40.0 (vanilla entry is commented out) |
| `flow`, `splash` | ordered lists: by package order, then document order; the index means strength | no | later |
| anything else (`fire`, `firemedium`, `firelarge`, `ambient`, `hull`, `zap`, `implode`, `radiostatic`, footsteps, …) | generic: game code asks for a name and gets a random prefab with that element name | no | later |

### 2.3 Common attributes (all kinds)

| Attribute | Type | Default | Meaning |
|---|---|---|---|
| `file` | content path | none | The OGG file (§2.9). Missing attribute → empty path → "file not found" (§2.9). |
| `identifier` | identifier | derived, §2.4 | Prefab identifier for overrides. |
| `volume` | float | `1.0` | Base gain of the sound (used when a caller gives no gain), and for music the fade target (§5.8). Not clamped here. |
| `range` | float | `1000` | Far distance = range, near distance = 0.4 × range (positional sounds; later). |
| `sourcepool` | enum `Default` / `Voice` | `Default` | Which source pool (§7.1). Vanilla uses `Voice` only for `radiostatic`. |

Values are parsed with the helper-getter rules of `xml-reading.md` §4 (an unparseable
float or enum prints an error, which fails the package, §2.9).

### 2.4 Identifiers (derived)

- If `identifier` is present and not empty, it is used.
- Otherwise: take the file name without extension from a `path` attribute, or, if that
  is empty, from `file`. If that is empty too, the identifier stays empty. Otherwise the
  identifier is `<elementname>_<stem>`, then `_<damagesoundtype>` is appended if that
  attribute is non-empty, then `_<type>` if a `type` attribute is non-empty. The
  element name is used as written in the XML; identifiers compare case-insensitively.
- Examples (vanilla): `guisound_UI_labelSelect`, `guisound_UIswitch2`,
  `music_Layer 0 - Basic_intensity`, `damagesound_GlassImpact1_GlassImpact`. The
  main-menu clip has an explicit identifier: `mainmenumusic`.
- Consequence for mods: a mod replaces a vanilla UI sound only by overriding the **same
  identifier** (explicit `identifier`, or a file with the same stem); a `guisound` with a
  new identifier is an **additional variant** of its type (§4.1). A second base
  definition with an existing identifier is an error (`content-packages.md` §5.2).

### 2.5 `music` attributes

| Attribute | Type | Default | Meaning |
|---|---|---|---|
| `type` | identifier | empty | Music type the clip is chosen for (§5.2): e.g. `menu`, `editor`, `default`, `intensity`, biome identifiers, `<type>ambience`. |
| `intensityrange` | Vector2 `min,max` | `0,100` | Clip is suitable when the current intensity (0–100) is within the range, both ends inclusive. In menus intensity is 0 (§5.2). |
| `duckvolume` | bool | false | Target gain × sqrt(1 / number of active music slots). |
| `muteintensitytracks` | bool | false | While this clip is the main track, no intensity layers play (later). |
| `forceintensitytrack` | float | absent | If present, intensity layers are chosen with this intensity instead of the real one (later). |
| `startfromrandomtime` | bool | false | Start at a uniformly random position (§5.7). |
| `continuefromprevioustime` | bool | false | Resume where the clip was when it was last stopped (§5.7). |
| `minimumplayduration` | float (s) | `0` | Added to the re-evaluation delay after this clip becomes the main target (§5.3). |
| `volume` | float | `1.0` | Fade target gain (§5.8). |

Vanilla 1.15.40.0 has 51 live `music` elements (53 counting two inside XML
comments); exactly one has type `menu`
(`mainmenumusic`, `Content/Sounds/Music/Main Menu Music.ogg`,
`continuefromprevioustime="true"`) and one has type `editor`
(`continuefromprevioustime="true"`). Fifteen have type `default` (five each with
intensity ranges 0–25, 10–30, 30–65/70). Other types: `start`, `endround`, `crewdead`,
`intensity` (5 layers), `monster`, `monsterambience`, location types, biome noise loops,
`pvp`, `ending`, etc. (later).

The Home & Harbor DLC's sounds file **overrides `mainmenumusic`** with its own track
(inside `<override>`), so with that package enabled the main menu plays the DLC track.

### 2.6 `guisound` attributes

| Attribute | Type | Default | Meaning |
|---|---|---|---|
| `guisoundtype` | enum `GUISoundType` (§4) | `UIMessage` | Which UI sound type this entry belongs to. Name parsed ignoring case; unknown name → error, package fails (§2.9). |

`volume` from §2.3 is the gain the sound plays with (§4.1). `range` has no audible
effect for UI sounds (they are not positional).

### 2.7 Other kinds (summary; full rules in `world-audio.md` §2)

- `damagesound`: `damagerange` (Vector2, default `0,0` = any damage), `damagesoundtype`
  (identifier, default `None`), `requiredtag` (identifier), `ignoremuffling` (bool).
  Selection: sounds of the type whose tag requirement is met; nothing if the damage is
  below every range minimum; damage randomised by ±10 and clamped 0–100, then a random
  matching entry.
- Water ambience, flow, fire, hull creaks, random ambience: game-screen only; stopped
  with a fade-out whenever there is no main submarine or the game screen is not active
  (`world-audio.md` §10–§12).

### 2.8 Several packages

- Prefab rules of `content-packages.md` §5.2 apply per identifier: the override from
  the highest-priority package is active; a new identifier adds an entry. `clear`
  marks the file as an override file for sound prefabs (all kinds). Whether the
  single-prefab kinds (water ambience, `startupsound`) honour `clear` the same way is
  UNVERIFIED (test with a mod containing only `<clear/>` and check the water ambience).
- The single-prefab kinds of §2.2 pick by element name, not identifier: an override
  element with that name wins over the base.
- When packages change, removed music clips that are playing are stopped at once (no
  fade) and dropped from the music slots (§5.11).

### 2.9 Files and errors

- `file` is a content path: `%ModDir%` and the case-insensitive lookup of
  `content-packages.md` §4. Abyssal resolves it through the platform resolver.
- File not found → an exception while loading the sounds file → the whole package fails
  to load (`content-packages.md` §6.3). The same for an unparseable attribute value
  (console error).
- Only Ogg Vorbis is supported (every sound is decoded as Vorbis regardless of the
  extension). A file that is not valid Vorbis fails the same way (derived; UNVERIFIED:
  rename a WAV to `.ogg` in a test mod).
- If the sound system is disabled (§6.3), no sounds are created; prefabs exist without
  sound and every play request does nothing.

### 2.10 Entries the menus use

| Purpose | Element | Vanilla file |
|---|---|---|
| Main menu, server list, settings, campaign setup music | `music` type `menu` (`mainmenumusic`) | `Content/Sounds/Music/Main Menu Music.ogg` (stereo, 44.1 kHz, ≈224 s) |
| Server lobby and editors music | `music` type `editor` | `Content/Sounds/Music/Subaquatic Symphony for Hammer And Metal.ogg` |
| After the first round, menu screens | `music` type `default` with 0 in range | five clips (§5.2) |
| UI sounds | `guisound` | §4.3 |

## 3. Categories and volumes

### 3.1 Categories

| Category | Who uses it | Setting (`settings.md` §4) |
|---|---|---|
| `default` | all game sounds; the biome noise-loop music slot (later) | `soundvolume` |
| `waterambience` | water ambience loops (later) | `soundvolume` |
| `ui` | UI sounds (§4) | `uivolume` |
| `music` | music slots except the noise loop | `musicvolume` |
| `voip` | other players' voices (later) | `voicechatvolume`, capped at 1 on apply |
| `video` | in-game video audio | none (multiplier 1) |

A category with no stored multiplier counts as 1.

### 3.2 Gain chain

For each playing channel the gain handed to the output is:

1. **Channel gain**: set by the caller; values that are NaN or infinite are ignored
   (the previous value stays); negatives become 0. Not capped above.
2. × **category multiplier**: the product of the category's slots. Slot 0 = the volume
   setting (§3.3). Slot 1 = VoIP attenuation factor (§3.5; always 1 outside
   multiplayer).
3. Clamp to **[0, 1]** (every source has minimum gain 0 and maximum gain 1; this is the
   OpenAL source gain clamp).
4. Distance attenuation for positional sounds (later, §7.7). UI sounds and music are
   listener-relative at distance 0: no attenuation.
5. × **listener gain** (§3.4), applied to the whole mix.

All gains are linear amplitude factors. There is no dB curve: a slider at 50 % halves
the amplitude (−6 dB).

Consequence: clips with `volume` > 1 are cut back by step 3 once multiplied by the
category volume, e.g. `volume="5.0"` at `musicvolume` 0.3 gives 1.5 → 1.0.

Whenever a multiplier changes, every playing channel's output gain is recomputed
immediately.

### 3.3 Setting → category, and when it applies

| Event | What happens |
|---|---|
| Sound system created (startup, after the language picker, before splash videos) | Slot 0 set from the current config: `soundvolume` → `default` and `waterambience`; `uivolume` → `ui`; `musicvolume` → `music`; min(`voicechatvolume`, 1) → `voip`. |
| Audio tab slider moved (live preview, `settings-menu.md` §5.2) | Sound slider → `default` and `waterambience`; Music → `music`; UI → `ui`; Voice → `voip` with the **raw** slider value (up to 2). Immediate. |
| Apply (`settings.md` §10) | All slots re-applied from the new config as at startup (voice capped at 1). Always, even if no volume changed. |
| Close/Cancel button | Re-applies the current (unchanged) config, undoing the preview. |
| Leaving the menu another way | Nothing; a previewed value stays until the next apply (`settings-menu.md` §11.3, UNVERIFIED there). |

Values are used unclamped (`settings.md` §11). A negative setting gives a negative
multiplier; the channel gain itself is non-negative, so the product is negative and
the OpenAL call fails with a logged error, leaving the previous source gain (derived;
UNVERIFIED: set `musicvolume="-1"` in the config and listen).

If the sound system is disabled, multipliers are not stored at all.

### 3.4 Listener gain

Computed once per rendered frame, before the fixed-step updates:

- `muteonfocuslost` on and the window not active → 0.
- Otherwise → the **dynamic range compression gain** (below). Changes smaller than
  0.001 are not sent.

Dynamic range compression (updated every fixed 60 Hz step, in the sound manager update):

- Off (`dynamicrangecompressionenabled` false) → gain 1.
- On: estimate the total playback amplitude A = sum over all playing channels (both
  pools) of (current amplitude × **channel gain** × distance factor). Note: the
  channel gain before the category multiplier, so the estimate ignores the volume
  sliders. Distance factor: 1 within the near distance, then linear down to 0 at the far
  distance; non-positional sounds count as distance 0 (factor 1).
- Current amplitude of a buffered sound: the peak absolute sample value (all channels)
  of the 4410-frame window containing the playback position (≈100 ms at 44.1 kHz),
  from a table built when the sound was decoded. Of a streamed sound: the peak of the
  stream buffer at the head of its queue (≈0.4 s blocks for 44.1 kHz stereo music;
  derived), 0 once the stream has ended.
- Target = 1 − 0.5 × (1 − min(1, 1/A)); A = 0 gives 1. So the target is 1 while A ≤ 1
  and falls towards 0.5 as A grows (A = 2 → 0.75).
- If the target is below the current gain, the current gain drops to it at once;
  otherwise current = 0.95 × current + 0.05 × target per step (time constant ≈ 20
  steps ≈ 0.33 s). Initial value 1.
- Audible consequence in menus (derived, UNVERIFIED): music at channel gain 1 with
  peaks near full scale plus a UI click pushes A above 1, so the **whole mix, music
  included, dips briefly on each click** even at low music volume. Verify by recording
  the original's output while clicking in the main menu.

### 3.5 VoIP attenuation (summary; `net-voice.md` §6.3)

Every fixed step: in a multiplayer session with `voipattenuationenabled`, slot 1 of
`default`, `ui`, `waterambience` and `music` gets the attenuation factor; it is set
lower while someone speaks and, 0.2 s after the last voice, recovers by
factor ← 0.9 × factor + 0.1 per step. Outside multiplayer, or with the setting off,
the factor is 1.

## 4. UI sounds

### 4.1 Playing a type

`GUISoundType` members, in order: `UIMessage`, `ChatMessage`, `RadioMessage`,
`DeadMessage`, `Select`, `PickItem`, `PickItemFail`, `DropItem`, `PopupMenu`,
`Decrease`, `Increase`, `UISwitch`, `TickBox`, `ConfirmTransaction`, `Cart`. The names
are data-format values of `guisoundtype`.

Playing a type:

1. Take all **active** `guisound` prefabs (after overrides) with that type.
2. None → nothing happens.
3. Pick one uniformly at random (unsynced RNG; not compatibility-critical).
4. Play its sound with gain = its `volume` (default 1), category `ui`, no position
   (listener-relative, centred), frequency multiplier 1, not looping, not muffled.
5. The play is refused silently when the limits of §4.2 are hit, or while that sound is
   still being decoded after content load (§7.2).

There is no per-frame or per-type deduplication: two triggers in the same frame play
two instances. The only dedup is upstream: a HUD message whose text is already on
screen is not added and plays no sound.

### 4.2 Overlap limits

- At most **5 playing instances per audio file** (counted by full file path across the
  whole pool, so two prefabs pointing at one file share the limit). A sixth request is
  dropped; nothing is cut off.
- Shares the 32-source `Default` pool with music and all game sounds; with no free
  source the request is dropped (§7.5).

### 4.3 Type mapping (vanilla) and Abyssal names

| `GUISoundType` | Vanilla entry → file (`Content/Sounds/…`) | Used by menus now | Abyssal `UiSound` |
|---|---|---|---|
| `Select` | `UI/UI_labelSelect.ogg` | buttons (default click sound), list/dropdown selection, text box focus, scroll bar/slider drag start, context menu option, tutorial list, Mods list drag start, debug console open/close | `Select` (exists) |
| `TickBox` | `UI/UI_labelCheckBox.ogg` | tick boxes, radio buttons | `TickBox` (exists) |
| `Increase` | `UI/UI_labelCountPlus.ogg` | number-input plus buttons, Host Server max-players "+", Mods tab drop into enabled list | `Increase` (exists) |
| `Decrease` | `UI/UI_labelCountMinus.ogg` | number-input minus buttons, Host Server max-players "−", Mods tab drop into disabled list | `Decrease` (exists) |
| `PickItemFail` | `PickItemFail.ogg` | Server list: join/host attempted with an empty player name (name box flashes and gets focus) | add `PickItemFail` with the server list |
| `PopupMenu` | `UI/PopupMenu.ogg` | lobby chat popups, crew/ready-check popups; in game: crew list key, command interface opened by key, radio channel buttons (`crew-and-orders.md` §11, `chat.md` §12) | later |
| `ChatMessage`, `RadioMessage`, `DeadMessage` | `UI/ChatMsg.ogg`, `UI/RadioMsg.ogg`, `UI/DeadMsg.ogg` | lobby/in-game chat: one per message added to the chat box by type (`chat.md` §12) | later |
| `UIMessage` | `UI/UImsg.ogg` | HUD messages (editors, in-game); not used by the main menu screens | later |
| `UISwitch` | `UI/UIswitch1.ogg`, `UI/UIswitch2.ogg`, `UI/UIswitch3.ogg` (random) | in-game machine buttons | later |
| `PickItem`, `DropItem` | `PickItem.ogg`, `DropItem.ogg` | inventory | later |
| `ConfirmTransaction`, `Cart` | `UI/UI_labelMarkka.ogg`, `UI/UI_labelCart.ogg` | stores, crew hiring, submarine purchase | later |

All vanilla UI files are mono, 44.1 kHz, 0.13–0.73 s (`UImsg.ogg` 2.2 s).
`UI/QuantityIncrease.ogg` and `UI/QuantityDecrease.ogg` exist in the folder but are not
referenced by `sounds.xml`.

Recommendation: Abyssal's `UiSound` should mirror all 15 members one to one (names as
above) and resolve them through the content (§4.1) rather than fixed files, so mods
that override or add `guisound` entries work.

### 4.4 Triggers

Component triggers are specified in `gui-layout.md` §12. Additions found for menus:

- No hover sounds anywhere; buttons sound on click (release) only.
- Opening a message box plays nothing; Enter in a message box runs the button action
  without a click sound (derived). Exception: the server list's password prompt plays
  its OK button's click sound on Enter.
- Per-button types are set by the screen (`ClickSound`); a button can be silent
  (`PlaySoundOnSelect` off).

## 5. Music

### 5.1 Slots

The music player has 6 slots, each with a *target* clip, a *current* clip and a
channel:

| Slot | Content | Category |
|---|---|---|
| 0 | main track (chosen by music type) | `music` |
| 1 | biome noise loop (game screen only; later) | **`default`** |
| 2 | type ambience: clips of type `<current type>ambience` | `music` |
| 3–5 | intensity layers (game screen only; later) | `music` |

In menus only slots 0 and 2 can be active; vanilla has no `menuambience`,
`editorambience` or `defaultambience` clips, so normally only slot 0 plays.

### 5.2 Music type selection (menu-relevant part)

Evaluated in this order:

1. An override type set by game events (round summary, death prompt, campaign end; later)
   wins when not empty.
2. No screen selected yet (startup / initial loading screen) → `menu`.
3. An editor screen, a test game mode, or the **server lobby** screen → `editor`.
4. Any other screen that is not the game screen → `menu` until the game screen has
   been seen by this rule set once in this run, afterwards `default`. (The "seen" flag
   is set only when the game screen reaches step 5, so testing a sub in the editor does
   not set it.)
5. Game screen → in-game rules (later).

Intensity on non-game screens: the round's music intensity × 100 if a game session with
an event manager exists, else 0. Normally 0 in menus, so only clips whose
`intensityrange` contains 0 are suitable.

Note: `main-menu.md` §10 says "not the game screen → menu"; rules 2–3 above refine it
(server lobby and editors use `editor`).

### 5.3 Re-evaluation timer

- The choice of target clips is re-evaluated only when a countdown reaches 0. It starts
  at 0 (first update evaluates at once) and is reset to **5 s** plus the
  `minimumplayduration` of the new main target after each evaluation.
- So a screen change is noticed up to 5 s late (derived). Fades (§5.5) run every
  update regardless of the timer.
- A track ending without looping forces an evaluation on the next update (§5.6).
- Updates run in the fixed 60 Hz step (deltaTime 1/60 s), also during loading screens
  once splash videos are over, and also while the game is paused. If frames are slow,
  the fixed-step accumulator is capped at 0.25 s and steps are lost, slowing fades.

### 5.4 Choosing the main track

On evaluation, with S = suitable clips (type matches, intensity in range):

- S empty → slot 0 target cleared (the playing track fades out).
- Otherwise a new target is chosen only if there is no target, no current clip, the
  current clip is not playing, or the current clip is not in S:
  - type `default`: the remembered "previous default" clip if any, else a random clip
    from S that becomes the remembered one. On non-game screens the remembered clip is
    forgotten at every evaluation, so menus pick at random each time a change is
    needed.
  - other types: a random clip from S **other than the current one**; if there is no
    other, any clip from S.
- Slot 2 (type ambience): same rule with type `<type>ambience`, random choice, no
  preference.
- If a target clip has been removed from the content meanwhile, it is replaced by a
  random clip of the same type at intensity 0.

### 5.5 Fades

Per update and slot:

- **No target** but a channel playing → gain moves towards 0 by
  gain ← gain + (0 − gain) × 1/60 per step; when below 0.01 the channel is stopped.
- **Target differs from current** (or nothing current):
  1. if a channel is playing it fades out as above (a sequential switch, not a
     crossfade);
  2. as soon as no channel is playing (immediately if there was none), the slot's old
     channel is released (remembering its position, §5.7), the target becomes current
     and starts at **gain 0**.
- **Target equals current**: gain moves towards the target gain (§5.8) by the same
  per-step factor 1/60.
- Resulting curves at 60 Hz (derived): fade-in reaches 63 % of target after 1 s, 95 %
  after ≈3 s; fade-out from 1 to below 0.01 takes 274 steps ≈ 4.6 s, then the next
  track starts from silence.
- A "switch immediately" mode exists (old channel fades in the background by 0.1 per
  ≈10 ms, new one starts at once) but no menu uses it.

### 5.6 Looping and track end

- Set when a clip starts. Slots 1–5 always loop. Slot 0 loops if the clip's type is
  `default`, or if there is at most one clip (in the whole loaded set, regardless of
  intensity) with that type. Vanilla `menu` and `editor` have one clip each → they loop.
- Looping a stream: when decoding reaches the end, decoding restarts at position 0 with
  no gap or crossfade beyond the buffering.
- A non-looping main track that ends forces an evaluation; it is then "not playing", so
  a different clip of the type is preferred (§5.4). With two or more `menu` clips
  (mods), menus therefore alternate between them randomly.
- A slot whose current clip is still the target but whose channel stopped playing for
  another reason (e.g. device reopened, §6.4) and is looping: a new channel is started
  at gain 0 **from the beginning** of the clip (not from the remembered position) and
  fades in (derived).

### 5.7 Start position

- `continuefromprevioustime`: when the slot's channel is released (§5.5), the clip
  remembers its stream position; when it starts again it continues there. The
  remembered value is the **decode position**, which runs ahead of what was heard by
  up to the queued buffers (≈1.6 s for 44.1 kHz stereo) plus the faded-out tail
  (derived). Initial value 0. Kept for the whole run, not saved.
- `startfromrandomtime` (only when not continuing): a uniformly random position in the
  clip.
- Otherwise from the start.

So in vanilla: main menu → server lobby fades the menu track out (≈4.6 s, after up to
5 s detection delay), the editor track starts from its remembered point; back in the
main menu the menu track resumes roughly where it was left.

### 5.8 Target gain

Target gain of a slot = the clip's `volume` (default 1); 0 while any playing sound in
the `Default` pool has the "mute background music" flag (in-game sounds; later); ×
sqrt(1 / number of slots with a target) if the clip has `duckvolume`. The category
multiplier (`musicvolume`) is applied on top (§3.2), so the slider changes loudness
immediately without touching the fade.

### 5.9 Screen changes (vanilla content)

| From → to | Type before → after | Audible result (derived) |
|---|---|---|
| startup loading screen → main menu | `menu` → `menu` | menu track continues |
| main menu ↔ settings panel, Mods, server list, Host Server / New Game / Load Game panels, credits, tutorials list | `menu` | no change |
| main menu → server lobby or any editor | `menu` → `editor` | ≤5 s delay, menu track fades out ≈4.6 s, editor track fades in (continuing) |
| lobby/editor → main menu | `editor` → `menu` | same, menu track resumes |
| first round played → back to menu screens | `default` | random `default` clip (intensity 0: five candidates), looping |

### 5.10 Startup

- The sound system is created after the language picker and before splash videos;
  volumes are applied then (§3.3).
- Music cannot start before the sounds file is loaded and the splash videos are over;
  then the first update picks `menu` (no screen selected yet) and fades it in during the
  loading screen (derived; UNVERIFIED on screen: start the original and note when the
  music begins relative to the loading bar).
- `startupsound` is never played.

### 5.11 Content changes

When a package with music is disabled, every slot whose current clip is no longer in
the content is stopped immediately (no fade) and its target cleared; the next
evaluation picks again. (The original also stalls the main thread 60 ms here; not to be
copied.)

### 5.12 In-game music (summary; full rules in `world-audio.md` §14)

Mission override types; `ruins`, `wreck`, location-type music in outposts, `endlevel`,
monster music (by nearby enemies' music type, weighted by commonness), `deep`,
`flooded` (> 25 % of hull volume flooded), `levelend`, `start` (first 120 s of a
connection level), else `default` (kept for the whole round); biome noise loops in slot
1; intensity layers 3–5 picked by intensity unless the main track mutes them.

## 6. Output devices

### 6.1 Device list and names

- The list is OpenAL's enumeration of all output devices (the "all devices" list; on
  macOS only the basic device list), in the order OpenAL returns it. The default device
  is OpenAL's default device name.
- Names are UTF-8 strings as OpenAL reports them. With OpenAL Soft on Windows they look
  like `OpenAL Soft on <OS device name>`. The Audio tab shows them with a leading
  `OpenAL Soft on ` (ignoring case) removed; the stored value is always the full name.
- Stored in `config_player.xml` as `audiooutputdevice`, XML-name-encoded
  (`settings.md` §2/§4). Empty means "default device".
- The naming scheme of the bundled Linux library (PulseAudio/ALSA backends of OpenAL
  Soft 1.20.1) is UNVERIFIED (verify: run the original on Linux, open the Audio tab and
  compare with the saved config value).

### 6.2 Startup resolution

1. Name = `audiooutputdevice`; empty → OpenAL's default device name.
2. Not macOS: if the device list is not empty and contains no entry equal to the name
   (ignoring case), the name becomes the **first entry of the list** (not the default
   device).
3. If the resolved name differs from the setting, the setting is replaced in memory
   (written with the next settings save).
4. The device is opened with that name (§6.3).

### 6.3 Opening a device

- Opening first releases everything: all playing channels are stopped, decoded audio is
  kept but re-uploaded lazily.
- Up to 3 attempts. If an attempt fails to open and the name was not empty, the
  remaining attempts use the default device. An opened device reporting an error is
  closed and the attempt counts as failed.
- All attempts fail, or creating/activating the context fails → console error and the
  sound system is **disabled**: no sound at all, play requests do nothing, the music
  player does nothing, volume changes are not stored. A later successful device change
  re-enables it.
- After opening: distance model set (later, §7.7), source pools created (§7.1).
- Whether the device supports disconnect detection is noted (OpenAL Soft does).

### 6.4 Changing the device in the Audio tab

- The dropdown lists §6.1 names (trimmed labels). Its shown selection: the pending
  value; empty → default device name; not in the list (ignoring case) → the first entry
  is shown, but the pending value is not changed until the user picks (derived).
- "RefreshAudioDevices" rebuilds the page with a fresh list; nothing is stored.
- Selecting the tab rebuilds the page when the saved output or capture name is empty or
  differs (ignoring case) from OpenAL's *default* device name (`settings-menu.md`
  §2.3). It never switches the device by itself.
- Apply: if the stored name changed (exact string comparison), the device is reopened
  with the new name (§6.3: retries fall back to the default device; the stored name is
  not corrected in that case). All playing sounds are cut; music restarts per §5.6.
  Volumes are re-applied in any case.
- macOS: no dropdown, a read-only box with the current device name.

### 6.5 Device lost

Checked every fixed step when disconnect detection is available, but not before the
game has finished its initial load:

1. Console error with a hardcoded English message (no text key).
2. The current setting is set to the literal `<disconnected>`; this itself triggers a
   reopen with that name, which fails and falls back to the default device (§6.3).
3. Refresh: the output device list is read. If it is empty, nothing more happens; the
   sound manager then stays in its "disconnected" state (no further checks, no
   compression/attenuation updates) until the next device change, and `<disconnected>`
   would be saved with the next settings save. Otherwise the new device is: an entry
   equal to the stored name (never matches, since it is `<disconnected>` now), else the
   default device name, else the first entry. It is stored in the current settings and
   opened (second reopen).
4. If the settings menu is open, its Audio page is rebuilt.

Net effect (derived): after a loss the game moves to the system default device and
stores that name; it does not move back when the old device returns. UNVERIFIED in
practice (unplug a USB headset while the main menu plays music).

### 6.6 Capture devices and voice chat (later, summary)

Capture device list = OpenAL capture devices, same trimming and storage
(`voicecapturedevice`); opened at 48 kHz mono 16-bit with a 5×, then 2× 20 ms buffer,
then the default device; failure → error box and `voicesetting` Disabled
(`settings.md` §4). Voice is Opus-coded 20 ms frames; received voices play in the
16-source `Voice` pool in category `voip`, with radio/muffle filters. The Audio tab may
start capture for its level meter (`settings-menu.md` §5.1).

## 7. Playback engine

### 7.1 Pools and channels

- Two pools: `Default` with **32** sources (UI, music, all game sounds) and `Voice` with
  **16** (voices, `radiostatic`).
- Starting a channel: if the file already has 5 playing instances (§4.2) → no source.
  Otherwise the pool is scanned from slot 0 for a slot that is empty or whose channel
  has stopped; that slot is taken (releasing the stopped channel). None free → no
  source.
- A channel without a source is silent and counts as not playing. **Nothing is ever
  stolen**: when the pool is full, new sounds are simply dropped.

### 7.2 Buffered vs streamed

- `music` prefabs (and video and voice audio) are **streamed**; everything else from
  sounds files is **buffered**.
- Buffered: at content load the whole file is decoded in a background task to 16-bit
  PCM, plus a low-passed copy (for muffling, later) and the amplitude table (§3.4).
  Until decoding finishes, playing it does nothing.
- Streamed (from file): decoded on a dedicated audio thread into a queue of 4 buffers
  of 35280 samples each (0.4 s for 44.1 kHz stereo); the thread wakes about every
  10 ms and refills at most one buffer per stream per pass. If the queue runs dry the
  source is restarted when data arrives. (Network/video streams use 8820-sample
  buffers; later.)

### 7.3 Formats and decoding

- Ogg Vorbis only, decoded to float, converted to 16-bit by scaling with 32767,
  truncating toward zero and clamping.
- Mono files play as mono; **any other channel count is treated as stereo** (a file
  with more than 2 channels would play wrongly; vanilla has none).
- Played at the file's own sample rate; OpenAL resamples to the device rate. Install
  survey: 1085 files 44.1 kHz mono, 57 files 44.1 kHz stereo (all music), 2 × 48 kHz
  mono, 4 × 96 kHz mono, 1 × 22.05 kHz mono.
- Device output format: chosen by OpenAL Soft (on Windows the WASAPI mix format;
  the bundled Windows build does not read OpenAL Soft config files). Resampler, panning
  law and output limiter are OpenAL Soft 1.20.1 defaults (§8.2).

### 7.4 Non-positional sounds

UI sounds and music have no position: the source is listener-relative at the origin
(distance 0, no attenuation). A mono source there is panned to the centre; a stereo
source plays its left/right channels to the front left/right. The exact per-channel
gains this produces in OpenAL Soft 1.20.1 for stereo output are UNVERIFIED (§8.2).

### 7.5 Too many sounds

- Per file: 5 instances, sixth dropped (§4.2).
- Per pool: 32 / 16 sources, extra requests dropped (§7.1).
- Buffer objects: up to 32000 (831 on macOS); when exhausted, buffers are taken from a
  sound that is not playing (internal; no audible rule to copy beyond "sounds keep
  playing").
- No priorities, no voice stealing, no limiter in the game code (OpenAL Soft's own
  output handling applies, §8.2). Loudness is managed only by the compression of §3.4.

### 7.6 Muffling (summary; decision rules in `world-audio.md` §4.5–§4.6)

A buffered sound has a normal and a low-passed copy (2nd-order Butterworth low-pass,
corner 600 Hz, computed at load). A muffled channel plays the low-passed copy;
switching while playing swaps copies at the same playback position. Streams are never
muffled. The decision is made at play time (listener's head in water or a low-pass
multiplier, or source in another hull / too far by hull path); categories can be
flagged muffled. Derived quirk: the filter runs over interleaved samples without
separating channels, so stereo files get a different, channel-mixing response (verify
when porting). No reverb or other OpenAL effects are used anywhere in the original (the
reverb mentioned in `docs/ARCHITECTURE.md` §11 has no counterpart).

### 7.7 Spatialization (summary; full rules in `world-audio.md` §3–§4)

Distance model: linear, clamped. Reference distance = near (0.4 × range), max distance
= far (range), rolloff 1. Positions are world coordinates with z = 0; listener
orientation forward (0, 0, 1), up (0, −1, 0). A positional sound farther than its range
from the listener is not started at all (range-gated play forms only,
`world-audio.md` §4.2). Frequency multiplier is clamped to 0.25–4
(with an error for out-of-range requests).

## 8. Notes for Abyssal

Abyssal uses `cpal` and its own mixer (`docs/ARCHITECTURE.md` §11).

### 8.1 Must emulate

1. Content loading of §2 (element kinds by name, identifier derivation §2.4, override
   rules, package refusal on missing files/bad values).
2. Gain chain §3.2 per channel: non-negative channel gain × category slot product,
   **clamp to [0, 1]**, then listener gain on the mix. Linear gains; live recompute on
   change.
3. Category ↔ setting mapping and the apply/preview/close timing of §3.3, including the
   raw (uncapped) voice preview.
4. Listener gain: focus mute and the dynamic range compression of §3.4, updated at the
   fixed 60 Hz step, with amplitude tables (100 ms windows for buffered sounds, buffer
   peaks for streams; Abyssal may compute stream peaks over equivalent 0.4 s blocks)
   and the pre-category channel gain in the estimate.
5. Source pools (32 + 16), 5-instance-per-file limit, no stealing (§7.1).
6. UI sound selection §4.1 (random among active variants, `volume` attribute, `ui`
   category).
7. Music state machine §5: 6 slots, type rules, 5 s re-evaluation timer, sequential
   fade-out/fade-in with the per-step factor 1/60 at the fixed 60 Hz step, threshold
   0.01, looping rule, continue/random start positions, `duckvolume`, slot 1 in the
   `default` category.
8. Device resolution and fallbacks §6.2–§6.5 (first-entry fallback at startup,
   3 attempts with fallback to default, disabled state, loss handling ending on the
   default device).
9. Stereo and mono handling: mono centred, stereo L/R; resample to the device rate.

### 8.2 Cannot be matched exactly

- OpenAL Soft's resampler, panning law for centred mono and stereo sources, automatic
  HRTF on headphones (OpenAL Soft may enable it on its own), output limiter and dither
  (all 1.20.1 defaults). OpenAL Soft is LGPL: reference only for us. Abyssal picks its
  own resampler and a documented pan law; match measured loudness where possible
  (UNVERIFIED values; see test plan).
- Device names: `cpal` reports host-specific names (WASAPI friendly names, ALSA/PipeWire
  names) without the `OpenAL Soft on ` prefix, and the list order differs. Names
  stored by the original cannot always be matched.
- Vorbis decoder rounding (NVorbis vs a Rust decoder): inaudible differences.
- The exact stream decode-ahead (affects the resume point of §5.7 by up to ≈1.6 s) and
  the stream amplitude windows; approximate.
- Timing of disconnect detection (OpenAL polling vs `cpal` stream error callback).
- The "silent while decoding" gap after content load; Abyssal need not reproduce it.

### 8.3 Proposals (need a decision; ADR if adopted)

- Device name matching: when importing `audiooutputdevice` from `config_player.xml`,
  strip a leading `OpenAL Soft on ` (ignoring case) and match the rest case-insensitively
  against `cpal` names; no match → empty (default device). Abyssal stores its own names
  in `config.toml`.
- Startup fallback for a missing device: the original uses the first list entry, which
  on OpenAL Soft is usually the default device (UNVERIFIED). Proposal: fall back to the
  system default device and note it as a deviation if the user agrees.
- Keep `docs/ARCHITECTURE.md` §11 in line: the original has no reverb (§7.6).

## 9. UNVERIFIED points

1. `clear` handling for single-prefab kinds (§2.8).
2. Non-Vorbis file with `.ogg` extension fails the package (§2.9).
3. Negative volume settings leave the previous source gain (§3.3).
4. Audible mix dip on UI clicks from dynamic range compression (§3.4).
5. Music start time relative to the loading screen (§5.10); screen-change lag ≤5 s and
   fade lengths (§5.3, §5.5) on the running game.
6. Music restarts from the beginning after a device reopen (§5.6).
7. Linux device naming (§6.1); OpenAL Soft putting the default device first (§8.3).
8. Device-loss behaviour end to end (§6.5).
9. Dropdown showing the first entry for a missing stored device without changing the
   pending value (§6.4).
10. Per-channel gains for centred mono and stereo sources, HRTF and limiter effects in
    OpenAL Soft 1.20.1 (§7.4, §8.2).
11. Stereo muffle filter quirk (§7.6, later).

## 10. Test plan

Fixtures are hand-written: small sounds XML files and, where audio is needed, PCM or
OGG generated by the tests themselves (sine tones, silence, known peaks). No install
files in the repo.

Unit tests:

1. Parsing: element kinds by name (case-insensitive), defaults of every attribute in
   §2.3/§2.5/§2.6, identifier derivation (explicit, from `file`, with `damagesoundtype`
   and `type` suffixes, empty), override replacing an identifier, new identifier adding
   a variant, duplicate base identifier → package error, missing file → package error,
   bad `guisoundtype` → package error, unknown element name accepted.
2. UI sounds: seeded RNG picks among variants; type with no entries plays nothing;
   sixth instance of one file dropped; 33rd simultaneous sound dropped, no stealing.
3. Gain chain: channel gain × slots, clamp at 1 (`volume="5"` × 0.3 → 1), negative
   channel gain → 0, NaN ignored, live recompute on slider change, preview vs apply for
   voice (2.0 vs 1.0), Close restores.
4. Compression: amplitude sequences → expected current gain per step (immediate drop,
   0.95/0.05 recovery, A = 0, A = 2 → 0.75), focus mute → 0.
5. Music state machine with a scripted 60 Hz clock and fake screens: initial `menu`
   pick and fade-in (gain 0.635 × target after 60 steps), stable across menu screens,
   lobby → `editor` after the next timer expiry, fade-out reaching < 0.01 after 274
   steps then new clip at gain 0, continue position restored, single-clip type loops,
   two `menu` clips alternate without looping, after the game screen `default` with
   intensity-0 filter, `<type>ambience` slot, `duckvolume`, removed clip stopped at once,
   `minimumplayduration` added to the timer.
6. Devices with a fake backend: empty setting → default; missing name → first entry;
   case-insensitive match; label trimming; 3 attempts with fallback; all fail →
   disabled (no plays, no stored gains); Apply with changed name reopens; loss flow
   ends on default and stores its name; empty list after loss leaves `<disconnected>`.

Install tests (`#[ignore]`, `ABYSSAL_GAME_DIR`):

- Parse vanilla `sounds.xml`: 51 `music` (comments ignored), 17 `guisound`, 78 `damagesound`; all
  identifiers unique; every file resolves; exactly one `menu` clip (`mainmenumusic`);
  the §4.3 type → file table matches.
- With Home & Harbor enabled, `mainmenumusic` resolves to the DLC file.

Parity (manual recording of the original's output via loopback, compared with Abyssal):

- Main menu at default volumes: music onset after loading, fade-in curve, loudness of a
  button click relative to the music, the dip on clicking (compression on/off).
- Main menu → server lobby → back: switch delay, fade-out length, resume point.
- Mono test tone in a local test mod as a `guisound`: per-channel level (pan law).
- Unplug the output device during menu music: which device plays afterwards, what is
  saved.

## 11. Implementation status (2026-12-20)

Implemented (`crates/abyssal-audio`, `crates/abyssal-content/src/sounds.rs`,
`crates/abyssal/src/play/sound.rs`, ADR 0009):

- `guisound` and `music` loading with identifiers, overrides and `<clear>` (§2);
- categories and the gain chain (§3.2); apply / live preview / close timing (§3.3; the
  voice preview is capped at 1); focus mute and compression (§3.4, block-peak
  estimate);
- all 15 UI sound types with random variants, per-file and pool limits, silent buttons
  (§4, §7.1);
- music slots 0 (main) and 2 (type ambience) with type `menu`, the 5 s timer, 1/60
  fades, sequential switching, the looping rule, `continuefromprevioustime`,
  `startfromrandomtime` (length from the last Ogg page's granule position) and
  `duckvolume` (§5);
- devices: PulseAudio host on Linux (also PipeWire; real device names), ALSA/WASAPI
  otherwise; opening with fallbacks (§6.3); a lost device is replaced by the default
  one and its name stored in memory, with the Audio page rebuilt (§6.5); names
  imported from the original are matched without `OpenAL Soft on ` (§8.3, adopted);
- capture for the Audio tab's level meter (§6.6 partly): started on the pending capture
  device when the settings menu opens, restarted when that device changes, stopped on
  close; no capture → pending `voicesetting` `Disabled`. The meter includes the
  microphone volume (UNVERIFIED in the original).

Not yet: slots 1 and 3–5 and the other music types (no game screen, editors or
lobby), damage and ambience kinds, voice chat (Opus, VAD, radio filter), muffling and
spatialization.
