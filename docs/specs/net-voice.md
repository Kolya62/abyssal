# Networking — voice chat

Phase 6 (ADR 0032, 0033). How players talk to each other: the packets, what the client
records and when it sends, whom the server passes it on to, how it sounds, and what the
screens show. Target: 1.15.40.0. Written in our own words; no code copied.

Related: `settings.md` §4, §6.2 (the settings), `settings-menu.md` §5 (their page, the level
meter), `audio.md` §3, §7 (categories, pools), `world-audio.md` §4.3, §4.5 (attenuation,
muffling), `chat.md` §1, §3 (radios, garbling), `net-session-segments.md` (the `Muted` flag),
`net-lobby-screen.md` §9, `crew-and-orders.md` §4.11, `ai-core.md` §4.7.1.

## Sources

`C/` = `Barotrauma/BarotraumaClient/ClientSource/`, `V/` =
`Barotrauma/BarotraumaServer/ServerSource/`, `S/` = `Barotrauma/BarotraumaShared/SharedSource/`.

- `S/Networking/Voip/VoipConfig.cs`, `S/Networking/Voip/VoipQueue.cs`
- `C/Networking/Voip/VoipCapture.cs`, `VoipClient.cs`, `VoipConfig.cs`
- `V/Networking/Voip/VoipServer.cs`, `VoipServerDecoder.cs`
- `C/Sounds/VoipSound.cs`, `SoundChannel.cs` (network streams), `SoundManager.cs` (voice pool,
  attenuation, stream thread), `SoundFilters.cs` (Ms-PL, reference only: the filters are the
  textbook second-order sections named below)
- `C/Networking/Client.cs` (gain, position and noise of a voice), `C/Networking/GameClient.cs`
  (when voice is sent and read, own indicator, player buttons), `V/Networking/GameServer.cs`
  (reading and relaying), `V/DebugConsole.cs` (`mute`, `unmute`)
- `S/Networking/ChatMessage.cs` (garble amount, usable radio), `S/Networking/Client.cs`,
  `S/Items/Components/Signal/WifiComponent.cs`, `S/Characters/Character.cs` (sound range)
- `C/Screens/NetLobbyScreen.cs`, `C/GameSession/CrewManager.cs`, `C/Characters/Character.cs`
  (indicators, mute controls, bubbles)

## 1. Sound format

Opus, 48 000 Hz, mono, one **frame** = 960 samples = 20 ms. Encoder: application VoIP, signal
type voice, 16 000 bit/s, bandwidth automatic, constrained variable rate, complexity 9 (both the
encoder library's defaults). A packet has at most **40 bytes**: that is the room the encoder is
given, so louder or richer frames are coded coarser instead of getting longer.

A receiver takes any packet of up to 255 bytes; every standard Opus packet decodes.

## 2. The window of packets

Both directions carry a **window**: the last 8 packets with the number of the newest one (u16).
An empty packet (length 0) is 20 ms without voice. Every message repeats the 7 packets before the
newest, so up to 7 lost messages in a row cost nothing.

Adding a packet: it replaces the oldest. The number of the newest rises by one (wrapping) if the
window, *before* the oldest was replaced, held any voice, or if the new packet has any. So the
number stands still during silence, and it is 8 greater than that of the last packet with voice
when the window is empty again. The numbering of a player starts at 0.

Reading a received window: accepted if it is the first of this speaker or its number is more
recent than the one held (`net-session-segments.md`, u16 with wraparound); then it replaces all
8. Otherwise it is read over.

### 2.1 On the wire

The window:

```text
u16     number of the newest packet
bool    local only (§4.3)
pad to the next byte
8 × :   byte length, then that many bytes      (oldest first)
```

Client → server, unreliable, not compressed: `byte` header `VOICE` (6), `byte` own session id, the
window.

Server → client, unreliable: `byte` header `VOICE` (10), `byte` session id of the speaker, ranged
single 0…1 in 8 bits (the **distance factor**, §5; the value × 255 rounded down), `bool` over the
radio, the window. The number therefore starts at bit 25; the pad ends at byte 6.

`VOICE_AMPLITUDE_DEBUG` (11) exists in debug builds only and is ignored.

## 3. Recording

A thread of its own takes 960 samples at a time from the microphone (16-bit mono at 48 kHz;
Abyssal converts from what the device offers). For each frame:

1. Multiply by `microphonevolume` and clamp to ±32 767.
2. Peak amplitude a = max |s| ÷ 32 767; level = min(20 · log10 a, 0) dB (−∞ for digital
   silence). The settings page shows this level.
3. Decide whether the frame is **wanted** (§3.1).
4. If it is wanted, or the **hold time** is still above 0:
   - if the frame before was not sent, that one is encoded and added first, so the first sound is
     not cut off;
   - this frame is encoded and added;
   - hold time −= 20 ms; if the frame was wanted, hold time := `voicechatcutoffprevention` (ms).
5. Else hold time := 0 and an empty packet is added.

With the default 200 ms, 10 more frames go out after the key is released.

The original never refreshes its copy of the frame before, so what it adds first is always 20 ms
of silence. Abyssal adds the real frame, as is plainly meant; the packets have the same shape.

### 3.1 When a frame is wanted

Never while the window is in the background or the settings menu is open. "Held" below means the
key is down and no text box has the keyboard.

| `voicesetting` | Wanted | Local only |
|---|---|---|
| `PushToTalk` | `Voice`, `LocalVoice` or `RadioVoice` is held | `LocalVoice` is held, or `Voice` is held and the chat mode is *local* |
| `Activity` | level > `noisegatethreshold` (strictly) | a key of `LocalVoice` / `RadioVoice` held: whether `LocalVoice` is; else whether the chat mode is *local* |
| `Disabled` | the microphone is not opened at all | – |

*Local only* keeps its last value while nothing is wanted (`PushToTalk`). The chat mode is the one
of the chat box (`chat.md` §5), at first *radio*. Default keys: `Voice` V, the other two unbound.

### 3.2 The device

Opened when the client is on a server whose settings allow voice chat (`VoiceChatEnabled`) and
`voicesetting` is not `Disabled`; closed again when the setting becomes `Disabled` or the client
leaves. The numbering of packets goes on where it stopped when the device is opened again. The
named device is tried first, then the default one. If none opens, `voicesetting` becomes
`Disabled` and the player reads `VoipCaptureDeviceNotFound` under the header `Error`. A device that
is lost is replaced by the default one.

## 4. Sending

### 4.1 Client

Once per frame, in the lobby and in the round, if `VoiceChatEnabled` holds and there is a
microphone: nothing while the window has no voice at all; else the window (§2.1) if at least 20 ms
have passed since the last one was sent.

### 4.2 What the server reads

Ignored if voice chat is off, if the client is muted, or if the session id is not the client's.
Else the window is read (§2).

### 4.3 What the server sends

Per speaker, if a new window has come and at least 20 ms have passed since the last relay of this
speaker: to every other client that can hear them (§5). The window goes on unchanged, with its
*local only* flag. The server does not decode it for this.

## 5. Who hears whom

**In the lobby** (no round is running on the server): everybody hears everybody; distance factor 0,
not over the radio.

**During a round**, first match wins. A client without a character or with a dead one
**spectates**; so does somebody who is still in the lobby. Their place is what they last reported
with `SpectatingPos`, (0, 0) before that. Distances are in px between character positions (world).

1. The speaker is muted by the server → nobody.
2. The speaker spectates → heard by those who spectate (factor 0, no radio), by nobody else.
3. The speaker's speech impediment ≥ 100 → nobody.
4. **Radio**: not *local only*, and the speaker has a usable radio R (an equipped chat-linked
   radio that is not jammed and has what it needs; the one with the largest range).
   - The listener spectates: factor = distance ÷ range of R, clamped to 0…1; over the radio;
     heard if the factor < 1. (No second chance by rule 5.)
   - The listener has a usable radio that can receive from R (`chat.md` §1: same channel, same
     team or cross-team, not jammed, radio items within the range of R): same factor; over the
     radio; heard.
5. **Voice**: the listener spectates: factor = distance ÷ 1000, heard if < 1. Else factor = the
   garble amount (`chat.md` §3.1) for range **1000** and obstruction factor **2**, heard if < 1.

So walls count only for voices without a radio: with a wall between two rooms that are not
connected by open gaps within two steps, a distance d counts as (d + 100) · 2.

### 5.1 Monsters hear it too

The server keeps the **loudness** of every speaker: the greatest sample (0…1) in the packets that
the last accepted window added, 0 if they were all empty. It enters the sound range of the
speaker's character: loudness × 1.5 × 2200 × (1 − impediment ÷ 100) (`ai-core.md` §4.7.1). This is
the only reason the server decodes. Abyssal takes the loudness as 0 when no window has come for 1 s
(the original keeps the last value if the end of the speech was lost).

## 6. Playing

### 6.1 Reading a speaker's packets

The client drops windows of speakers that are not in its client list, and reads over those of
speakers who are muted (by the server or by the player).

Each speaker has a **cursor**, the number of the packet to play next. It starts at the newest
number of the first window heard. A step:

- the packet at the cursor is in the window and has voice → decode it, cursor + 1;
- else, if the cursor has fallen out of the window (older than newest − 7) → cursor := newest − 7;
  nothing is played in this step.

An empty packet is not skipped: the cursor waits until it falls out of the window. So after a
pause, speech starts when its first packet has become the oldest of the window, 140 ms later: that
is the jitter buffer. A packet that cannot be decoded is skipped.

Up to 4 frames are kept decoded ahead in the output (80 ms). The stream is fed every 10 ms and
whenever a window comes. After 120 steps without a packet (1.2 s) it ends; the next window starts
a new one, with its cursor at the newest packet. The decoder is kept as long as the stream.

### 6.2 Loudness and place

For the character c of the speaker, when it is alive and its impediment i ≤ 100, at every window:

- k = (1 − i ÷ 100) × (2 if the player controls nobody, else 1);
- over the radio: range r = the range of the speaker's usable radio (35 000 if none is found),
  else r = 1000; far = r · k, near = 0.4 · r · k;
- **radio noise** n: over the radio, factor > 0.4 and the player controls somebody:
  ((factor − 0.4) ÷ 0.6)², else 0;
- radio filter: over the radio and not `disablevoicechatfilters`;
- muffle filter: not over the radio, the player controls somebody, not `disablevoicechatfilters`,
  and the sound would be muffled at c for range 1000 (`world-audio.md` §4.5).

Every frame, g = 1; for a living character:

- `usedirectionalvoicechat`: the stream is placed at c with near and far (linear attenuation,
  panning). Else it has no place and g = 1 − (d − near) ÷ (far − near) clamped to 0…1, d = distance
  to the listener (3-D, `world-audio.md` §3.1);
- not over the radio: g ×= 1 − garble amount (as in §5 rule 5, from the controlled character; 0
  without one). Together with the attenuation the voice fades away before its range ends;
- n > 0: the noise plays with gain g · n, the voice with g · (1 − n).

Without a living character (lobby, spectators) the stream has no place and g = 1.

**Noise**: a random `radiostatic` sound, looped, category voice chat, with the near, far and place
of the voice. Gain 0 while n = 0; it ends with the voice's stream.

**Volume** v = g × `voicechatvolume` × the player's own volume for this speaker (0…2, at first 1).
The channel's gain is v, the category's min(`voicechatvolume`, 1); the product is clamped to 1
(`audio.md` §3.2). If v > 1, the samples themselves are multiplied by v and clamped to ±1.

**Filters**, on the decoded samples, in this order: volume above 1; muffle: second-order low-pass
at 800 Hz, Q = 1/√2; radio: second-order band-pass (0 dB at the centre) at 2000 Hz, Q = 1/√2, then
× 1.2 and clamp to ±1.

Voices and radio noise have 16 sources of their own beside the 32 of the other sounds.

### 6.3 Other sounds make room

With `voipattenuationenabled`, on a server: when a window is accepted and the speaker's current
amplitude (§7.1) × g × min(`voicechatvolume`, 1) > 0.1, and the speaker has no living character or
it is nearer to the listener than 1.125 × near, the **attenuation** becomes 0.5. When that was more
than 0.2 s ago, each step of 1/60 s it becomes 0.9 × itself + 0.1. The categories default, UI, water
ambience and music are multiplied by it. Without the setting it is 1.

## 7. What the player sees

### 7.1 Amplitude

Of a stream: the peak (0…1, before filters and volume) of the oldest of the last four frames
decoded, 0 while there have been fewer. It stays as it is while there is nothing to play and becomes
0 when the stream ends (§6.1). (The original also halves it in every step without a packet, but
overwrites that in the same step.) Of the player: the peak a of the last frame (§3) if voice was
added within the last 100 ms, else 0.

### 7.2 Lobby

Each row of the players has a level L. Every frame L := max(amplitude, L − dt). An accepted window,
or the player's own voice within the last 100 ms: L := max(L, 0.18). The icon `GUISoundIcon` shows
only while L > 0, with cell min(⌊4 L⌋, 3) of its style's `sheetindices`. A muted player has
`GUISoundIconDisabled` instead, tool tip `MutedLocally` if the player did it, else `MutedGlobally`.

The microphone beside the chat input: `GUIMicrophoneDisabled` if `voicesetting` is `Disabled`,
`…Unavailable` if there is no recording device, else `…Enabled`; checked every second.

### 7.3 Round

- **Crew list**: rows of players' characters have the same icon (`crew-and-orders.md` §4.11). An
  accepted window, or the player's own voice within 100 ms, sets the level to 1; it falls by 1 per
  second. Muted: as in the lobby.
- **Bubble**: the speaker's character gets a textless bubble (`chat.md` §10.4) for 1.25 s in the
  colour of radio or default messages. The player's own one appears while they talk (radio colour if
  not *local only* and they have a usable radio), not with an impediment ≥ 100.

### 7.4 Muting and volume

- Right click on a player in the lobby or in the crew list: the moderation menu with `Mute` or
  `Unmute` (not for oneself). The window about a player has the tick box `Mute` and the slider
  `VoiceChatVolume` (0–200 %). Both are kept by the client for this connection of that player and
  are not told to the server.
- The server mutes with the console commands `mute <name>` and `unmute <name>`; the player reads
  `MutedByServer` / `UnmutedByServer` in a message box, the client list carries the flag. A client
  with the permission `ConsoleCommands` sends such a line as `SERVER_COMMAND`: `u16` permission
  (0x80), string line, two f32 (the mouse in the world). The commands it may use are in its
  permissions block.
- `togglevoicechatfilters` sets `disablevoicechatfilters`.

## 8. Abyssal

- `abyssal-net::voice`: window, messages, cursor, sending pace, relay and loudness. Knows no device.
- `abyssal-sim::sim::crew::voice`: §5 rules 3–5 for characters.
- `abyssal-audio::voice`: microphone thread (convert, gain, gate, encode), playing thread (decode,
  filter, amplitude). The mixer gets finished blocks through a channel, like a video's sound
  (ADR 0022). The thread of the simulation only passes packets on.
- A microphone that cannot be opened leaves `voicesetting` as it is (§3.2 would lose the player's
  choice): the lobby shows `GUIMicrophoneUnavailable`, and the next attempt is made when the mode or
  the device is changed or another server is joined. The icon tells how opening went; devices are
  not listed every second.
- Numbers wrap correctly in §6.1; the original's cursor does not and starts a new stream then.
- A speaker's window is also accepted, whatever its number, when the last one came more than 5 s
  ago: somebody who has left and come back under the same session id begins at 0 again. The same
  number is never taken twice, and a client does not send a window again to which nothing was added:
  otherwise a microphone closed in mid-word would be heard for ever.
- Our server knows only the two commands above. Its message about muting has the type
  `ServerMessageBox` with the text's key, so that everybody reads it in their own language; our
  client shows it as a line of the chat. `abyssal server` has no console to type them into yet.
- Voice that arrives while a round is being built is played at once, as in the lobby. (The original
  keeps it until the round is there and then plays the last 160 ms.)
- The relay does not depend on the server's frame: the original drops a window that waited longer
  than 20 ms, Abyssal sends it with the next turn.

## 9. Tests

- Window: numbers during speech, silence and wraparound; round trip; bytes of both messages against
  hand-written ones; truncated and overlong input is an error.
- Cursor: speech after a pause starts 7 packets late; lost messages up to 7 cost nothing; a jump
  goes to the oldest.
- Talking: hold time, the frame before, gate, keys and modes; level.
- Audio, with computed sounds: resampling keeps pitch and level; speech keeps its level through
  encode and decode, no packet above 40 bytes, not even of noise; the filters' corners; the end after
  1.2 s; amplification clamps; the voice pool.
- Relay: §5 on a round built from the install (`abyssal-net/tests/voice_install.rs`): lobby, near,
  far, radio, *local only*, another channel, muted, spectator, loudness, voice chat off. Walls and
  muffling along a submarine: `abyssal/src/view/voices_tests.rs`.
- **UNVERIFIED** (needs a running original server): that it accepts our packets and relays them.
  Check: `cargo xtask net-play --server <addr> --name A --voice talk` and a second one with
  `--name B --voice listen`; B reports a tone of 300 Hz with a peak near 0.5.
- **UNVERIFIED** (needs the original client): that it plays our packets, and how loud it sounds
  beside ours. Check: join the same server with the original and Abyssal and talk both ways.

## Decisions for the user

None.
