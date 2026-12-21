#!/bin/sh
# Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
# SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception
#
# Regenerates the test videos of abyssal-video from FFmpeg's own synthetic
# generators (testsrc2 pictures, sine tones). Nothing here comes from the game
# install. Run from this folder; needs ffmpeg with libvpx, libopus and
# libvorbis. The files are committed, so tests do not need ffmpeg.
set -eu
common="-hide_banner -loglevel error -y -fflags +bitexact -flags +bitexact"
pic="testsrc2=size=64x36:rate=30"
tone="sine=frequency=440:sample_rate=48000"
vp9="-c:v libvpx-vp9 -g 3 -b:v 200k -deadline good -cpu-used 4 -row-mt 0 -threads 1"
vp8="-c:v libvpx -g 3 -b:v 200k -deadline good -cpu-used 4 -threads 1"

# VP8 + Opus stereo: 6 frames at 30 fps, keyframe every 3 frames.
ffmpeg $common -f lavfi -i "$pic" -f lavfi -i "$tone" -frames:v 6 -t 0.2 \
  $vp8 -c:a libopus -ac 2 -b:a 32k -shortest vp8_opus.webm
# VP9 + Opus stereo.
ffmpeg $common -f lavfi -i "$pic" -f lavfi -i "$tone" -frames:v 6 -t 0.2 \
  $vp9 -c:a libopus -ac 2 -b:a 32k -shortest vp9_opus.webm
# VP9 without audio, 60 fps.
ffmpeg $common -f lavfi -i "testsrc2=size=64x36:rate=60" -frames:v 6 \
  $vp9 vp9_silent.webm
# VP9 with an alpha side stream (BlockAdditional, ALPHA_MODE=1).
ffmpeg $common -f lavfi -i "$pic,format=yuva420p" -frames:v 6 \
  $vp9 -pix_fmt yuva420p vp9_alpha.webm
# VP9 + Vorbis (an audio codec the player does not use: silent video).
ffmpeg $common -f lavfi -i "$pic" -f lavfi -i "$tone" -frames:v 6 -t 0.2 \
  $vp9 -c:a libvorbis -ac 2 -shortest vp9_vorbis.webm
# VP9 + Opus with 6 channels (5.1: silent video).
ffmpeg $common -f lavfi -i "$pic" -f lavfi -i "$tone" -frames:v 6 -t 0.2 \
  $vp9 -c:a libopus -ac 6 -b:a 64k -shortest vp9_opus6.webm
# Two video tracks: the first (64x36) must be used, not the second (32x18).
ffmpeg $common -f lavfi -i "$pic" -f lavfi -i "testsrc2=size=32x18:rate=30" \
  -map 0:v -map 1:v -frames:v 6 $vp9 two_tracks.webm
