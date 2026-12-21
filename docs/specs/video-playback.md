# Video playback (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79. Describes when the original
plays videos (the startup intro sequence, the Home & Harbor ending, the obsolete tutorial
video panel), how a video is opened, timed, decoded, coloured, scaled and heard, the skip
and close controls, and what happens when a file is missing or broken. Written in our own
words; no code copied. "Derived" = follows from reading the code and the data, not yet
seen on screen.

Libraries, threads, GPU pass, memory and packaging: `docs/adr/0022-video-playback.md`.

Related specs: `loading-screen.md` §10 (the intro sequence lives on the startup loading
screen), `audio.md` §3 (categories, gain chain, listener gain), §5.10 (music after the
intros), `settings.md` (`enablesplashscreen`, `soundvolume`), `tutorial-runtime.md` §4.6 and
§9 (the obsolete info-box video panel), `objectives-hud.md` §6, `pause-menu.md` §2 case 5
(Escape while tutorial content runs), `round-flow.md` (campaign end screen), `events.md` and
`event-actions.md` §12 (Home & Harbor ending trigger and music), `gui-layout.md` (GUI
sampler, custom components).

Path abbreviations: `C/` = `Barotrauma/BarotraumaClient/ClientSource/`,
`S/` = `Barotrauma/BarotraumaShared/SharedSource/`, `HH/` = `DLC/Home & Harbor/`,
`L/` = `Libraries/webm_mem_playback/`.

## Sources

- `C/Media/Video.cs` (video object: load, texture, frame and audio callbacks, play, dispose)
- `C/Media/Video.Internal.cs` (native entry points of the playback library)
- `C/Sounds/VideoSound.cs` (the video's audio stream: queue, category, end of stream)
- `C/Sounds/SoundChannel.cs` (`UpdateStream`: stream buffers, end of stream, restart)
- `C/GUI/LoadingScreen.cs` (`PendingSplashScreen`, `PlayingSplashScreen`, `Draw`,
  `DrawSplashScreen`, `DisableSplashScreen`)
- `C/GameMain.cs` (`Load`: queuing the intros; `Update`: loading branch while intros play;
  `Draw`; `UnloadContent`: closing videos; tutorial video update while paused)
- `C/GUI/VideoPlayer.cs` (the tutorial video panel)
- `C/GameSession/ObjectiveManager.cs` (`LoadVideo`, `CloseActiveContentGUI`, `ResetUI`),
  `C/GameSession/GameSession.cs` (per-tick `VideoPlayer.Update`)
- `S/Events/EventActions/EventObjectiveAction.cs`, `C/Events/EventActions/EventObjectiveAction.cs`
  (obsolete `Trigger` segment with `VideoFile`)
- `C/Screens/CampaignEndScreen.cs` (campaign ending: slideshow and credits, no video)
- `HH/ClientSource/ClientSource/Campaign/DlcEndingScreen.cs` (DLC ending video screen),
  `HH/ClientSource/ClientSource/Campaign/ClientDlcEndingManager.cs`,
  `HH/SharedSource/Campaign/DlcEndingManager.cs` (when the DLC ending screen is selected)
- `S/Settings/GameSettings.cs` (`EnableSplashScreen`, default true)
- `L/webm_mem_playback/Video.cpp`, `Video.h`, `AudioDecoder.cpp`, `Exports.cpp` (the native
  playback library, BSD-3-Clause, FakeFish: container parsing with libwebm, VP8/VP9 with
  libvpx, Opus with libopus, frame timing, colour conversion); `L/README.md`,
  `L/configure_linux` (bundled library versions and build flags)
- Install (read only): the five `.webm` files of §2, measured with `ffprobe` and `ffmpeg
  -bsf:v trace_headers` (local tools, not dependencies).
- Install binary, string check only (no decompilation; reason: confirm that the shipped
  build matches the public source on which videos it opens): the UTF-16 user strings of the
  shipped `Barotrauma.dll` contain the three `Content/SplashScreens/Splash_*.webm` paths and
  `.webm` only three times, and no `Ending.webm`; `HomeAndHarborClient.dll` contains
  `DLC_end_video`.

## 0. Short answers

- **Where videos play**: (1) the startup intro sequence (three logo videos) on the first
  loading screen; (2) the Home & Harbor campaign ending, before its slideshow and credits;
  (3) the obsolete tutorial info-box video panel, which no vanilla content uses.
- **Not played**: `Content/SplashScreens/Ending.webm` (no code opens it; the campaign ending
  is a slideshow and credits) and the `.mp4` copies in `Content/SplashScreens/Original/`.
- **Skip**: only the intros can be skipped: Escape, Space, Enter or the primary mouse button
  (held counts), not in the first 0.5 s of a video, only with the window focused. The DLC
  ending video cannot be skipped. The tutorial panel has an OK/Back button.
- **Look**: intros and the DLC ending are letterboxed full screen over black, no text, no
  fades, no cursor; the tutorial panel is a framed 16:9 box with text (`tutorial-runtime.md`
  §4.6).
- **Sound**: the video's own Opus track in the `video` category (multiplier 1), with a
  per-video gain for the intros (from `soundvolume`).
- **Failures**: an intro that cannot be opened switches intros off for the session; the DLC
  ending goes straight to its slideshow; the tutorial panel reports "No video found at: …".

## 1. Terms

- **Video**: one opened file with a picture track and possibly an audio track, playing from
  its start.
- **Block time** `T_k`: the timestamp of the `k`-th picture block in file order, in seconds
  from the segment start (Matroska cluster timecode + block offset, scaled by the segment's
  timestamp scale).
- **Playing**: from the moment the video is opened until its picture schedule (§4.2) has
  delivered the last frame, or until it is stopped or dropped.
- **Intro sequence**: the queued startup videos of §7 (the original calls them splash screens).

## 2. The install's videos

| File | Picture | Audio | Used by |
|---|---|---|---|
| `Content/SplashScreens/Splash_UTG.webm` | VP8, 1280×720, 60 fps, 697 frames | Opus, 48 kHz, stereo | intro 1 (§7) |
| `Content/SplashScreens/Splash_FF.webm` | VP9 profile 0, 1920×1080, 29.97 fps, 152 frames | Opus, 48 kHz, stereo | intro 2 |
| `Content/SplashScreens/Splash_Daedalic.webm` | VP9 profile 0, 1920×1080, 30 fps, 453 frames | Opus, 48 kHz, stereo | intro 3 |
| `Content/SplashScreens/Ending.webm` | VP9 profile 0, 1920×1080, 30 fps, 440 frames | Opus, 48 kHz, stereo | **nothing** |
| `DLC/Home & Harbor/Content/Video/DLC_end_video.webm` | VP9 profile 0, 1920×1080, 60 fps, 609 frames, plus an alpha side stream (`BlockAdditional`, `ALPHA_MODE=1`) | none | Home & Harbor ending (§8) |

- All pictures are 8-bit 4:2:0, studio ("TV") range, square pixels, display size = coded
  size. The VP9 colour space field is "unknown" (decoders treat it as BT.601).
- The first video block of three files starts at 7 ms; the first Opus packet starts at
  −7 ms with a 312-sample pre-skip. The original ignores all of these offsets (§4.2, §6.1).
- `Content/SplashScreens/Original/*.mp4` are larger source copies of the three intros; the
  original never opens them (no `.mp4` path in the code or the shipped strings). Abyssal
  ignores them.
- `Ending.webm` is shipped but unused: the public source never names it, the shipped
  assembly has no such string, and no content file refers to it. The campaign ending is the
  `campaignending` slideshow and the credits (`round-flow.md`). Abyssal does not play it.

## 3. Opening a video

Opening reads the whole container structure, picks the tracks and starts playback at
once (there is no separate "play" step for the intros and the DLC ending).

1. The file is opened (Abyssal: through the case-insensitive resolver). Failure → open
   error.
2. The EBML header and the Matroska/WebM segment are parsed, including every cluster.
   Failure → open error. A segment without segment information → open error.
3. Tracks: the **first** video track and the **first** audio track in track order are
   used; others are ignored. No video track → open error.
4. Picture size = the video track's display width and height (which falls back to the
   pixel size when the display size is absent).
5. Video codec: `V_VP8` or `V_VP9`. Anything else: the original indexes its decoder table
   with −1 (undefined behaviour, derived). **Abyssal**: open error "unsupported video
   codec".
6. Audio track: used only when its codec is `A_OPUS`; another codec plays the video
   without sound (the original records "Unsupported Codec <id>" internally, nothing is
   shown). The Opus decoder is created for the track's sample rate and channel count.
   **Abyssal**: also without sound when the channel count is not 1 or 2 or the rate is not
   one Opus accepts (8, 12, 16, 24 or 48 kHz); the original would fail to create its
   decoder and crash on the first packet (derived).
7. Every block of the picture track and (when used) of the audio track is listed in file
   order with its time; blocks with no frames are skipped; `BlockAdditional` data is never
   read (so the DLC video's alpha stream is ignored, §5.3). Reading stops at an end-of-stream
   marker of a cluster or block entry.
8. The picture texture is created at the picture size and filled with **opaque black**.
9. Playback starts immediately (§4). The audio starts with the first draw (§6.2).

Open errors are handled by the caller (§7.4, §8, §9).

## 4. Picture timing

### 4.1 Decoding

- Picture frames are decoded strictly in order, one decoder instance per video, from the
  first block. The original configures libvpx with **one** thread and no post-processing.
- A block may hold several frames (lacing); they are decoded one after another and share
  the block's time span equally (§4.2). Vanilla files have one frame per picture block.
- A frame whose decode fails, or that produces no picture (VP9 hidden frames, superframes'
  invisible parts), shows nothing new; playback continues with the next frame. The
  original ignores decoder errors entirely (derived). **Abyssal**: same; after an error the
  decoder skips to the next keyframe (corrupt references would otherwise produce
  garbage).

### 4.2 Schedule

The original's library sleeps between frames by wall time. Its frame durations are taken
from the **previous** interval (a derived quirk of how it lists block times): the duration
attached to picture block `k` is `T_k − T_{k−1}` (with `T_{−1} = 0`), divided by the
block's frame count, and the last block's duration is 0. After delivering a frame it waits
until that duration has passed since the frame's decode started.

Resulting schedule, from the moment playback starts (time 0):

- frame 0 is shown at time 0 and replaced almost at once: frame 1 is shown at `T_0`
  (`T_0` is 0 or 7 ms in vanilla);
- frame `k` (`k ≥ 1`) is shown at `T_{k−1}`, i.e. **one frame interval earlier than its own
  time** (relative to the audio, which starts at 0, the picture leads by one frame);
- the last frame `N−1` is shown at `T_{N−2}` and playback ends right after it: the video
  is "playing" for `T_{N−2}` seconds, one frame shorter than the file (e.g. `Splash_FF`
  ≈ 5.01 s of 5.08 s).

**Abyssal** reproduces this schedule against the playback clock of ADR 0022: frame 0 at 0,
frame `k ≥ 1` at `T_{k−1}`, finished at `T_{N−2}` (a single-frame video ends at 0). With
lacing, the frames of block `k` are spread evenly over `[T_{k−1}, T_k)`.

### 4.3 Falling behind

- Original: when a frame took longer than its duration, the overshoot ×2 is added to a
  "make-up" budget; while the budget is positive, following frames are decoded but **not**
  converted or shown, and the wait is skipped, each such frame paying off its own duration.
  So a slow machine drops frames and the picture stays roughly on wall time.
- Abyssal: frames whose show time has passed when they become available are dropped (not
  uploaded); the newest due frame is shown. Same visible intent (keep time, drop frames);
  the exact frames dropped differ.

### 4.4 Restart and stop

- "Play" on an existing video stops it and restarts at block 0 with the same decoder (no
  reset; derived, vanilla never restarts a VP9 video except the tutorial loop, §9).
  **Abyssal**: a restart reopens decoding from the first keyframe with a fresh decoder.
- Stopping or dropping a video ends decoding at once; its texture and sound are released.
- Closing the game closes every open video.

## 5. Picture conversion and drawing

### 5.1 Colour conversion

Each shown frame is converted to RGBA with the BT.601 studio-range integer formula,
reading chroma at **nearest** position (no interpolation):

For pixel (x, y): `c = Y(x, y) − 16`, `d = U(⌊x/2⌋, ⌊y/2⌋) − 128`, `e = V(⌊x/2⌋, ⌊y/2⌋) − 128`;
`R = (298c + 409e + 128) >> 8`, `G = (298c − 100d − 208e + 128) >> 8`,
`B = (298c + 516d + 128) >> 8`, each clamped to [0, 255] (`>>` is an arithmetic shift,
i.e. floor division by 256); `A = 255`.

Abyssal does this on the GPU (ADR 0022) with integer maths, so the bytes equal the
original's.

### 5.2 Texture

- The texture has the picture size, starts opaque black (§3 step 8) and is replaced by the
  newest converted frame when it is drawn (at most once per draw; frames converted in
  between are lost).
- The original converts into a buffer of the **display** size using the decoded picture's
  own size; if they differ it writes out of bounds (derived; vanilla never differs).
  **Abyssal**: the texture has the decoded picture's size and the aspect ratio of §7.3 uses
  the display size.

### 5.3 Alpha

The alpha is always 255. The DLC video's alpha side stream is never decoded; the video
is drawn fully opaque (derived from §3 step 7 and §5.1).

## 6. Audio

### 6.1 Decoding

- Each Opus packet of the audio track is decoded to 16-bit samples at the track's rate and
  channel count. There is no pre-skip removal, no end trimming and no packet-loss
  handling: the first 312 samples (6.5 ms of encoder priming) are played. **Abyssal**: same
  (decoded to `f32`); a packet that fails to decode adds nothing.
- The original decodes audio as fast as it can, independently of the picture, and queues
  the PCM for the sound stream (no sleeping; derived: the whole track is decoded within a
  fraction of a second).

### 6.2 Playback

- Stream channel, not positional, category **`video`** (no volume setting, multiplier 1,
  `audio.md` §3.1), channel gain = the video's audio gain (default **1.0**; the intros set
  their own, §7.2). The gain chain of `audio.md` §3.2 applies (clamp to [0, 1], × listener
  gain: focus mute and dynamic range compression, `audio.md` §3.4).
- The channel is started on the first **draw** of the video's picture (not on open), and
  again on any later draw while the video plays and its channel is not playing (e.g. if the
  voice pool was full).
- Streaming uses 4 buffers of up to 8820 samples (interleaved), filled only with whole
  decoded packets.
- The stream ends when the picture stops playing (§4.2): whatever is already queued still
  plays, nothing more is added. Disposing the video (skip, drop, screen change) stops the
  sound at once. In the intro sequence the video is dropped on the first draw after its
  end, so the last ~0.1–0.3 s of audio queued past the final frame are cut (derived).
- Abyssal: the audio track is the playback clock (ADR 0022); audio and picture start
  together when the video has been opened (the first draw of a playing video follows in
  the same update); the stream ends and the voice stops when the video is finished or
  dropped. The voice is started **once**: if the mixer refuses it (voice pool full) or no
  output device is open, the video plays silently on the wall clock (the original would
  start the channel again on a later draw; with the audio as the clock a later start
  would put the sound out of step).

### 6.3 Synchronisation

The original has none: picture time is wall time from opening, audio time is OpenAL's
playback position from the first draw; they agree only because both start at about the
same moment. Abyssal locks the picture to the audio clock (ADR 0022); visible behaviour is
the same on a machine that keeps up.

## 7. Startup intro sequence

### 7.1 When

At game start, on the startup loading thread, after the first-launch language picker has
closed and the sound system has been created, and before content loading starts: if the
`enablesplashscreen` config value is true **and** the command line does not contain
`-skipintro`, three videos are queued in this order (paths relative to the game folder):

| # | File | Audio gain |
|---|---|---|
| 1 | `Content/SplashScreens/Splash_UTG.webm` | 0.5 × B |
| 2 | `Content/SplashScreens/Splash_FF.webm` | 1.0 × B |
| 3 | `Content/SplashScreens/Splash_Daedalic.webm` | 0.1 × B |

where `B = clamp(soundvolume × 2, 0, 1)` from the config at that moment (later volume
changes do not affect queued intros).

The intros are never played again in the session (only at startup). There is no settings
menu control; `enablesplashscreen` exists only in the config file (default true).

### 7.2 While intros are queued or playing

"Intros active" = a video is open or the queue is not empty. While intros are active and
`enablesplashscreen` is true, the startup loading screen draws **only** the intro (§7.3):
no background, tip, percentage, decorations, message boxes or GUI cursor. Also, while
intros are active (independently of the flag):

- the music/sound player is not updated (menu music cannot start, `audio.md` §5.10);
- loading-screen message boxes are not updated;
- the loading screen cannot close (`loading-screen.md` close rule).

Content loading continues in the background throughout.

### 7.3 Each draw

1. If no intro is open: take the next one from the queue (none → nothing to do, the
   loading screen is drawn normally from this draw on). Open it (§3), set its audio gain,
   record the start time (now, wall clock). If opening fails → §7.4.
2. If the open intro is playing: clear the screen to black; draw its texture letterboxed:
   with video aspect `a = width / height` (float) and screen size `W × H`:
   - if `H × a > W`: `w = W`, `h = trunc(W / a)`;
   - else: `w = trunc(H × a)`, `h = H`;
   - destination `x = W div 2 − w div 2`, `y = H div 2 − h div 2` (integer division), size
     `w × h`; source = whole texture; tint white; linear filtering, clamp addressing,
     alpha blending (the texture is opaque).
   Then, if **more than 0.5 s** have passed since the start time, the window is focused, and
   Escape, Space or Enter was pressed this update **or** the primary mouse button is held
   down: the intro is dropped (picture and sound stop) — the next draw opens the next one.
   Holding the mouse button therefore cuts every following intro after 0.5 s.
3. If the open intro is not playing (finished): if **more than 1.5 s** have passed since its
   start it is dropped; otherwise nothing is drawn this frame (only reachable for videos
   shorter than 1.5 s; derived). Since every vanilla intro is longer, an intro is dropped
   on the first draw after it ends, and the next intro opens on the following draw: there
   is no pause or fade between intros.

Abyssal: the skip input is evaluated on the client thread's update (the original reads
its 60 Hz input state from the draw); a draw where nothing is drawn clears to black
(the original leaves the back buffer as it is; UNVERIFIED 3). Opening runs on a worker
(ADR 0022), so step 1 may take a few updates; meanwhile the screen is black, and the
start time used by steps 2 and 3 is the update on which the opened intro is first seen
playing.

### 7.4 Errors

- Opening an intro fails (missing file, broken container): the original then sets the
  audio gain on the missing video, which throws; the error is caught: `enablesplashscreen`
  is set to false **in the current config only** (it is written to `config_player.xml` the
  next time the settings are saved), the console shows the error
  `Playing the splash screen "<path>" failed.`, the queue is emptied, and the loading screen
  is drawn normally from the same draw on.
- Any other exception while drawing an intro: the console shows
  `Playing splash screen video failed` and `enablesplashscreen` is set to false, but the open
  video and the queue are **kept** (derived quirk): intros stop being drawn, the intro's
  sound keeps playing to its end, and because "intros active" stays true the startup
  loading screen never closes (soft lock). **Abyssal** (deviation): every playback error
  also drops the open intro and empties the queue, so the loading screen closes normally.
- Abyssal reports errors with its own Fluent messages (§11.2).

### 7.5 Abyssal specifics

- Command line: `abyssal play` accepts `--skip-intro` and the original's spelling
  `-skipintro`; either suppresses the queue.
- Intros are queued only when the client starts towards the main menu: not for unattended
  runs (`--screenshot`, `--step`; output must not depend on intro timing) and not for the
  Abyssal-only quick starts (`--sub`, `--save` and other options that skip the main menu),
  which do not exist in the original.
- `enablesplashscreen` lives in `[diagnostics]` of Abyssal's config and is imported from and
  written back to `config_player.xml` unchanged (`settings.md`); the session-only "off" of
  §7.4 is kept in memory and saved only when the settings are saved, as in the original.
- This section replaces the earlier "no intro videos" rule of `loading-screen.md` §10 (user
  decision 2026-12-21 to build the video player).

## 8. Home & Harbor ending video

The DLC ending (`events.md`, `event-actions.md` §12) counts down 14 s after it is
triggered, saves, ends the round (single player: ends and unloads it locally; multiplayer:
the server does), and selects the **DLC ending screen**, which runs:

1. **On selection**: the HUD is re-enabled, the ending slideshow (identifier given by the
   trigger) is prepared, the credits reset and hidden, "video started" = false, wait timer
   = 0.
2. **Waiting**: each update adds the frame time to the wait timer. The video starts when
   the game is not a multiplayer client with a round still running, or after **15 s** of
   waiting. In single player that is the first update. Until then the screen is black.
3. **Starting**: the video `Content/Video/DLC_end_video.webm` is opened from the DLC
   package's own folder (§3; it starts playing at once). Failure → console error
   `Failed to load the DLC ending video "<path>".` and the screen continues as if the video
   had finished.
4. **While the video plays**: clear to black, draw the video letterboxed exactly as §7.3
   step 2; no GUI (no cursor, no credits, no slideshow). There is **no skip input**. No
   sound of its own (the file has no audio); the ending music `dlcending` keeps playing
   (refreshed by the ending manager, `events.md`).
5. **After the video** (finished, or failed): the slideshow is updated and drawn; when it
   has finished, the credits are shown (cursor visible); when the credits finish, the
   finish action runs (single player: main menu; multiplayer client: lobby, with the
   quit-campaign button disabled) and the music override is cleared.
6. **Deselection**: the music override and its duration are cleared and the video is
   disposed (sound and texture released).

Abyssal: the screen belongs to the Home & Harbor support (later phase); the video part
follows this section.

## 9. Tutorial video panel (obsolete)

Layout, buttons, text, the `VideoFile` path quirk and Escape handling are specified in
`tutorial-runtime.md` §4.6; vanilla 1.15.40.0 never opens it (`tutorial-runtime.md` §9).
Playback rules of the panel:

- Loading checks that the file exists (`No video found at: <path>` on the console and the
  panel stops at once, running its stop callback), drops any previous video, opens the new
  one (§3; it plays at once) and shows the panel when asked to start.
- **Looping**: every game tick (also while the game is paused by tutorial content) the
  panel restarts its video from the beginning when it has stopped playing (§4.4), so the
  video loops until the panel is closed. Its sound restarts with it (§6.2).
- The video is drawn stretched to the panel's video area (55 % of the screen width, 16:9),
  without keeping its own aspect ratio, tint white, with the GUI sampler (`gui-layout.md`).
- Audio gain 1.0, category `video`.
- OK/Back stops and drops the video and runs the stop callback; Escape stops it without
  the callback (`tutorial-runtime.md` §4.6).
- A file that exists but cannot be opened: the original keeps the panel open with no video
  object and throws on every draw of the video area (derived). **Abyssal**: the panel stays
  open with an empty (black) video area; the error is reported once.

## 10. Campaign ending (vanilla)

The vanilla campaign ending plays **no video**: black background, the `campaignending`
slideshow, then the credits (`round-flow.md`). `Content/SplashScreens/Ending.webm` is not
used (§2).

## 11. Errors

### 11.1 Summary

| Case | Original | Abyssal |
|---|---|---|
| File missing / unreadable container / no video track | open fails; caller rule (§7.4, §8 step 3, §9) | same |
| Unsupported video codec | undefined behaviour | open fails (caller rule) |
| Audio codec not Opus | silent video | same |
| Opus with > 2 channels or an unusual rate | crash (derived) | silent video |
| Corrupt picture frame | ignored, nothing new shown | same, then wait for the next keyframe |
| Corrupt audio packet | (libopus error, nothing queued) | nothing queued |
| Decoder panic (codec crate) | – | video ends as a decode error |
| File larger than 256 MiB or picture larger than 4096 × 4096 | – | open fails (Abyssal limit, ADR 0022) |
| Exception while drawing an intro | flag off, intro kept → soft lock | flag off, intro dropped, queue cleared |

### 11.2 Messages (Abyssal)

The original's console lines are English literals. Abyssal reports errors through
`tracing` and the debug console with its own Fluent messages (`i18n/<lang>/*.ftl`, every
supported language):

- `video-open-failed` — "Could not play the video { $path }: { $reason }"
- `video-intro-failed` — "Playing the intro video { $path } failed; intro videos are off
  for this session."
- `video-dlc-ending-failed` — "Could not load the Home & Harbor ending video { $path }."
- `video-not-found` — "No video found at: { $path }" (tutorial panel)
- `video-decode-error` — "Video { $path }: frame { $frame } could not be decoded; waiting
  for the next keyframe." (once per video)

`$reason` is one of: file not found, not a WebM/Matroska file, no video track, unsupported
video codec { $codec }, file too large, picture too large.

## 12. Sounds

Only the video's own audio track (§6). Intros: per-video gains of §7.1. DLC ending: none
(the `dlcending` music is the ending manager's). Tutorial panel: gain 1.0; its buttons use
the normal `Select` UI sound (`tutorial-runtime.md` §8).

## 13. Deviations (Abyssal)

1. Picture locked to the audio clock instead of free-running wall time (§6.3); frame
   dropping by clock instead of the make-up budget (§4.3).
2. Unsupported video codec, odd Opus layouts, oversize files: clean open failure or silent
   video instead of undefined behaviour or a crash (§3, §11).
3. Intro drawing errors drop the intro and clear the queue (no soft lock, §7.4).
4. A corrupt frame makes the decoder wait for the next keyframe (§4.1).
5. Restart uses a fresh decoder (§4.4).
6. Empty draws clear to black (§7.3).
7. Intros are not queued for unattended runs or Abyssal-only quick starts (§7.5).
8. A broken tutorial video leaves a black area instead of throwing every draw (§9).
9. The video's voice is started once; a refused voice leaves the video silent (§6.2).
10. Opening is asynchronous: black until the file is open; the skip delay counts from the
    first update that sees the intro playing (§7.3).

## 14. Test plan

Unit (`abyssal-video`, hand-made fixtures of ADR 0022):

1. Open: VP8+Opus, VP9+Opus, VP9 without audio, VP9 with `BlockAdditional` (alpha ignored,
   frames decode), first-track choice with two video tracks, unknown video codec → error,
   Vorbis audio → silent, Opus 6 channels → silent, truncated file / bad EBML → error, no
   panic.
2. Schedule (§4.2), without decoding: block times `[0, 33, 66, 100]` ms → show times
   `[0, 0, 33, 66]`, end 66; `T_0 = 7` → frame 1 at 7; one-frame video ends at 0; laced block
   of 3 frames spread evenly; frame dropping when the clock jumps.
3. Clock: audio master while the voice plays; fallback to wall time when refused, before
   start and after the audio ends; never backwards.
4. Colour conversion CPU reference (§5.1): corner values (Y 16/235, U/V 16/128/240),
   clamping, nearest chroma at odd x/y; GPU pass equals it byte for byte (readback test).
5. Letterbox (§7.3): 16:9 on 1920×1080 (full), 1280×1024 (bars top/bottom, h = 720,
   y = 152), 2560×1080 (bars left/right, w = 1920, x = 320), odd sizes (integer division).
6. Intro sequence state machine with a mocked clock and input: order and gains for
   `soundvolume` 0.3 (B = 0.6 → 0.3, 0.6, 0.06) and 0.8 (B = 1); skip before/after 0.5 s;
   unfocused window ignores input; held mouse skips each intro at 0.5 s; finished intro
   dropped on the next update; open failure → flag off in memory, queue cleared, loading
   screen drawn; `--skip-intro`, `-skipintro`, flag false, unattended run and `--sub` →
   nothing queued; close rule blocked while intros are active.
7. DLC ending screen: single player starts the video on the first update; multiplayer
   client with a running round waits until it ends or 15 s; failed open → slideshow at
   once; no skip input during the video.
8. Tutorial panel: video restarts when it stops (loop); OK runs the callback, Escape does
   not; missing file message.

Install (`#[ignore]`, `ABYSSAL_GAME_DIR`):

9. Every vanilla video opens with the sizes, frame counts and audio formats of §2.
10. Decoded I420 frames equal `ffmpeg -f framemd5` (when `ffmpeg` is on `PATH`).
11. Benchmark gate of ADR 0022.
12. Screenshot parity against the original: an intro frame at 1920×1080 and at 1280×1024
    (letterbox bars), compared after masking time (pick the frame by index from a paused
    capture; UNVERIFIED 1).

## 15. UNVERIFIED (needs the running game)

1. The intro picture leads its sound by about one frame (§4.2): record the Daedalic intro
   with sound in the original and compare a visible cut with its audio cue.
2. The last ~0.1–0.3 s of an intro's sound are cut when the picture ends (§6.2): record
   the end of `Splash_FF` in the original.
3. What the screen shows on draws where the original draws nothing (§7.3 step 3, between
   an intro's end and its drop): capture frames around an intro boundary; expected black or
   the last frame.
4. No cursor is visible during the intros and the DLC ending video (§7.2, §8 step 4): move
   the mouse during an intro.
5. Mute-on-focus-lost silences intro audio (§6.2): unfocus the window during an intro with
   the setting on.
6. The DLC ending video is drawn opaque (no see-through areas from its alpha stream, §5.3):
   finish the Home & Harbor campaign or trigger its ending with the debug console.

## 16. Decisions for the user

- **D1** (only if needed, ADR 0022): libvpx through FFI if the pure-Rust VP9 decoder fails
  the benchmark gate.
- **D2 — intros on by default**: this spec plays the three intros at startup as the
  original does (default `enablesplashscreen` true), replacing the earlier "no intro
  videos" rule of `loading-screen.md` §10, following the decision to build the video
  player. Confirm, or keep them off by default.
- **D3 — a launcher switch** (Abyssal's own UI): add "Play intro videos" to the launcher's
  settings, bound to `enablesplashscreen`? The original has no menu control for it.


**Decided 2026-12-21 (coordinator, design questions delegated by the user).** D2: intros on by
default, as in the original. D3: yes, the launcher gets a "play intro videos" switch bound to
`enablesplashscreen` (an Abyssal convenience; the original has no menu control). D1 only if the
benchmark gate fails; then it goes back to the user.
## Ledger notes (applied 2026-12-21)

- `C/Media/Video.cs`, `C/Media/Video.Internal.cs`: studying → spec §3–§6; the native
  library is replaced by `abyssal-video` (ADR 0022); source = reference.
- `C/Sounds/VideoSound.cs`: studying → §6.
- `C/GUI/VideoPlayer.cs`: studying → §9 and `tutorial-runtime.md` §4.6.
- `C/GUI/LoadingScreen.cs`: implemented except the intro sequence (§7, todo).
- `C/Screens/CampaignEndScreen.cs`: no video (§10).
- `L/webm_mem_playback/*` (BSD-3-Clause, FakeFish): behaviour reference for §3–§6 (timing,
  conversion constants); not ported.
- Home & Harbor (`HH/…/DlcEndingScreen.cs`): §8, for the DLC support entries when they are
  added.

## Implementation status (2026-12-21)

- **Decoding** (`crates/abyssal-video`): §3 open (first tracks, codec checks, Opus
  layouts, size and file limits, case-insensitive lookup), §4.1 decoding with the wait for
  the next keyframe on a fresh decoder, §4.2 schedule (lacing included), §4.3 dropping
  (render side picks the newest due frame; the decoder skips copying frames that are
  already late), §4.4 restart (`OpenedVideo::start` again), §6.1 Opus to `f32` blocks,
  §11 errors (codec panics caught per frame). VP9 by `rusty_vp9` (benchmark gate of ADR
  0022, numbers there), VP8 by `vp8-decoder`, Opus by `opus-pure`.
- **Clock** (`clock.rs`): the mixer's played-frames counter
  (`abyssal_audio::StreamSource::played`) with wall-time interpolation and fallback.
- **Conversion** (§5.1): `abyssal-render/src/video.rs` + `shaders/video_yuv.wgsl`
  (`video-yuv` pass before the GUI pass), bit-exact with the CPU reference
  (`abyssal_video::convert`) on all 2²⁴ inputs; picture starts opaque black (§3 step 8).
- **Intro sequence** (§7): `abyssal-ui/src/screens/intro.rs` (queue and gains, skip, hold,
  failure, letterbox) and `crates/abyssal/src/play/loading.rs` (queued after a possible
  language picker; sound system started early; music not updated, close rule blocked and
  only the intro drawn while active; `enablesplashscreen` off in memory after a failure);
  `--skip-intro` / `-skipintro`; not queued for unattended runs, `--sub`, `--save`.
  Launcher switch (D3) on the Play tab.
- **Home & Harbor ending** (§8): the video part as an API,
  `abyssal-ui/src/screens/dlc_ending.rs` (`DlcEndingVideo`: wait rule, no skip, no
  cursor, failure → slideshow). The binary's `play::video::Videos::open` opens the video;
  the caller joins `DLC_ENDING_VIDEO` to the package folder. **Where the campaign must call
  it**: the campaign-end state of `round-flow.md` §15 (not implemented yet), in its Home &
  Harbor branch (the note there lists the calls). Developer run of the whole video part in
  the real client: `abyssal play --dlc-ending-test` (the DLC's own video; logs the end and
  that the slideshow and credits would follow, then quits) or `--dlc-ending-test <FILE>`
  (another video; a missing file shows the failure path: `video-open-failed`,
  `video-dlc-ending-failed`, straight to the slideshow phase).
- **Tutorial panel** (§9, `tutorial-runtime.md` §4.6):
  `abyssal-ui/src/hud/events/video_panel.rs` (`VideoPanel`: backdrop 0.8, `InnerFrame` with
  the video at 55 % width 16:9 and a 20 × GUI-scale border, stretched draw; autoplay layout
  with the text frame (title, body at half the video width, `Tutorial.NewObjective`, green
  objective text) and OK at its bottom right, else Back at the frame's top left; OK/Back →
  stop with callback, Escape → stop without; looping every tick via `ScreenVideo::restart`
  (fresh decoder, same picture id, sound restarted); an unopenable file leaves a black area,
  reported once; `segment_video_path` reproduces the folder + file name quirk). The binary
  opens it with `Videos::open_panel_video` (missing file → `video-not-found`, no panel, the
  caller runs the stop callback; gain 1.0, category video). Events: `VideoFile`,
  `AutoPlayVideo`, `Width`, `Height` are parsed and the simulation sends
  `EventUi::InfoBox`; the info box UI that leads to the panel is **not built yet**
  (`tutorial-runtime.md` §9). Developer view: `abyssal play --video-panel <FILE>
  [--video-panel-text]` (any install video, e.g. `Content/SplashScreens/Splash_FF.webm`;
  Back/OK or Escape closes it and quits, logging whether the stop callback runs). Its
  looping "also while paused" holds by construction: the panel is ticked by the client
  loop, not the simulation.
- **Frames for screenshot parity** (§14 item 12): `abyssal video-frame --frame N --out DIR
  [FILE…]` saves frame N of each intro (or the given videos) as PNG at the picture size,
  decoded and converted exactly as the game does; in-game, `ABYSSAL_INTRO_SCREENSHOT=1
  abyssal play --screenshot out.png --screenshot-frame N` captures the letterboxed intro
  screen (frame N counts rendered frames, so the video frame depends on timing).
- **Messages** (§11.2): `i18n/<lang>/console.ftl` (`video-*`), reported through
  `tracing` (log and debug console).
- **Tests**: `crates/abyssal-video/tests/fixtures.rs` (our fixtures from
  `tests/fixtures/generate.sh`: open, first-track choice, silent cases, unknown codec,
  truncated and bit-flipped files, keyframe wait, frame hashes equal FFmpeg's, playback to
  the end, audio stream, stop), unit tests for schedule, clock, picker, conversion,
  keyframe bits; `abyssal-ui` intro and DLC ending state machines with fakes;
  `abyssal-audio` played counter; ignored install tests (§14 items 9–11) and the GPU
  readback test; `VideoPanel` (loop, OK vs Escape callback, black area, layout, path
  quirk), the simulation's `InfoBox` message, the CLI flags and `video-frame`. Not done:
  §14 item 12 itself (needs captures of the original), the info box UI.
