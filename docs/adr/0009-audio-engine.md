# ADR 0009: Audio engine

Status: accepted (2026-12-20)

## Context

The original plays sound through OpenAL Soft 1.20.1 (LGPL, reference only for
us): 32 + 16 sources, gain clamping, a listener gain for focus mute and dynamic
range compression, streamed music and buffered effects
(`docs/specs/audio.md`). `docs/ARCHITECTURE.md` §11 chose `cpal` and an own
mixer.

## Decision

- Crate `abyssal-audio`: `cpal` 0.18 output (Apache-2.0), `lewton` OGG Vorbis
  decoder (MIT/Apache-2.0). No `unsafe` in our code.
- The output stream lives on its own thread ("audio"); its callback drains a
  command channel and runs the mixer. No locks on the callback path.
- Mixer rules from the spec: categories with linear multipliers, per-voice gain ×
  category clamped to [0, 1], a 32-voice pool and 5 instances per buffered sound
  with **no voice stealing**, listener gain = focus mute or dynamic range
  compression. The compression estimate uses each callback block's peaks
  instead of OpenAL's 100 ms amplitude tables (same formula and time constants).
- Buffered sounds (UI) are decoded at content load in parallel; music is
  streamed by one decoder thread per playing track (blocks of ≈0.1 s, 4 queued),
  which also reports the decode position for `continuefromprevioustime`.
- Resampling: linear interpolation to the device rate. OpenAL Soft's resampler,
  pan law and limiter cannot be matched (spec §8.2).
- Host: on Linux the `cpal` PulseAudio host (feature `pulseaudio`: a pure-Rust
  protocol client, MIT, no `libpulse` linking; PipeWire serves it through
  pipewire-pulse), else the platform default. The ALSA host lists plugins
  ("Discard all samples", rate converters) instead of real devices and its
  `default` capture device returned garbage on PipeWire.
- Microphone capture (`Capture`) runs on its own thread and only measures the peak
  level for the settings menu; voice chat comes later.
- Device names are `cpal`'s; an empty or unknown name opens the system default
  device, whose name then replaces the setting in memory (spec §6.2; the
  default comes first in Abyssal's list).
- Output period (added 2026-12-20): the stream asks for a fixed period of
  sample rate ÷ 50 frames (≈ 20 ms) whenever the device reports a buffer-size
  range, and falls back to the default buffer if that is refused. With
  `BufferSize::Default` the PulseAudio host leaves the buffer to the server,
  whose default target length is up to 2 s: every sound started that late.
  Commands are applied once per period, so this bounds the start latency.
- Positional voices (added 2026-12-20, `world-audio.md` §24): the mixer holds the
  listener and per-voice position, near/far, pitch and a muffle flag; the muffle
  low-pass is a live biquad instead of a second decoded copy; ended and refused
  voices are reported back through a bounded channel.

## Consequences

- UI sounds and menu music work now; the voice pool, muffling, spatialization,
  water ambience and in-game music types come with the game screen.
- Device names imported from the original's config are matched without the
  `OpenAL Soft on ` prefix, ignoring case; no match → the default device.
- A mixer thread with ring buffers (ARCHITECTURE §11) can replace the callback
  mixing later without changing the API if the callback gets too heavy.
