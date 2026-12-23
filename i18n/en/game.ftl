# Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
# SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

# Abyssal's own strings shown inside the game window (en).

menu-version = Abyssal { $version } (game { $game })
menu-disclaimer = Abyssal is an unofficial reimplementation of the game engine. It needs your own copy of the original game.
menu-not-implemented = Not implemented yet
settings-remote-content = Load news from the game's website
settings-remote-content-tooltip = Shows the news column in the main menu and uses the server spam list from the game's website. Off by default: Abyssal contacts no server unless you allow it.
settings-recommended = { $name } (recommended)
settings-texture-compression-tooltip = Textures then take about a quarter of the graphics memory; no difference can be seen. The compressed copies are made in the background, so the saving shows from the next start.

support-title = Support the author (USDT)
support-copy = Click to copy the address
support-warning = Send only USDT, and only on the network shown next to the address. Other coins or networks will be lost.

mods-folder-readonly = Abyssal does not change the game folder. Do this in the original game or in your file manager.
mods-code-not-supported = This mod contains code (C# or Lua). Abyssal does not run mod code yet: only its content files are loaded.

view-biome-unknown = Unknown biome "{ $biome }". Valid level generation identifiers: { $valid }

# The label of the circuit box component menu's search box (the original
# shows the English word in every language; circuit-box.md §17).
circuitbox-filter = Filter

pause-menu-quit-game = Quit Game
pause-menu-quit-game-verification = Quit the game? Unsaved progress will be lost.
round-start-failed =
    The round could not be started:
    { $error }

    Your saves were not changed.

# Notice of an outpost NPC whose window does not exist yet (mods only)
# (npc-interactions.md §4.2).
npc-service-map = The campaign map is not implemented in Abyssal yet.

# Read-outs on the campaign map. The original shows these English words in every language: do not translate.
map-flux = JOVIAN FLUX
map-latitude = LAT
map-longitude = LON

gfx-anti-aliasing = Anti-aliasing
gfx-anti-aliasing-tooltip = Smooths the jagged edges of walls, turned objects and shadows. Text and the interface stay sharp. Not part of the original game.
gfx-anti-aliasing-off = Off
gfx-anti-aliasing-fxaa = FXAA (fast)
gfx-anti-aliasing-smaa = SMAA (better)
gfx-world-resolution = World resolution
gfx-world-resolution-tooltip = Draws the world larger than the window and scales it down: the cleanest picture, but up to four times the work for the graphics card. Not part of the original game.
gfx-world-resolution-window = As the window
gfx-mipmaps = Mipmaps
gfx-mipmaps-tooltip = Calms flickering of small details when the camera is far away. Takes a third more graphics memory. Not part of the original game.
