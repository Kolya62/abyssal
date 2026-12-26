# Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
# SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

# Abyssal's own strings shown inside the game window (en).

menu-version = Abyssal { $version } (game { $game })
menu-disclaimer = Abyssal is an unofficial reimplementation of the game engine. It needs your own copy of the original game.
menu-not-implemented = Not implemented yet
settings-remote-content = Load news from the game's website
settings-remote-content-tooltip = Shows the news column in the main menu and uses the server spam list from the game's website. Off by default: Abyssal contacts no server unless you allow it.
settings-use-steam = Use Steam
settings-use-steam-tooltip = Needed for achievements, for the public servers, for friends and to join servers of other players. While Steam is running it shows that you are playing and counts the time. If this is off, Abyssal does not load Steam at all, and you join servers by address.
settings-achievements = Steam achievements
settings-achievements-tooltip = Abyssal tells Steam about your achievements and about numbers such as the kilometres you have travelled. For that, Steam starts together with the game. If this is off, Steam hears nothing of it and starts only when you open the multiplayer screens. After you have used cheats there are no achievements until you restart the game.
steam-off-by-setting = Steam is turned off in the settings: no public servers or friends. You can join by address.
steam-off-no-library = This copy of the game has no Steam library for this system: no public servers or friends. You can join by address.
steam-off-failed = Steam could not be started: no public servers or friends. You can join by address.
steam-off-logged-off = You are not logged on to Steam: no public servers or friends. You can join by address.
settings-recommended = { $name } (recommended)
settings-texture-compression-tooltip = Textures then take about a quarter of the graphics memory; no difference can be seen. The compressed copies are made in the background, so the saving shows from the next start.

support-title = Support the author (USDT)
support-copy = Click to copy the address
support-warning = Send only USDT, and only on the network shown next to the address. Other coins or networks will be lost.

mods-folder-readonly = Abyssal does not change the game folder. Do this in the original game or in your file manager.
mods-code-not-supported = This mod contains C# code. Abyssal does not run it yet: only its content files are loaded.
mods-code-off = This mod contains Lua scripts that do not run. They can be switched on in the launcher, under Mods.
mods-code-on = This mod's Lua scripts run.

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

server-start-failed = The server could not be started: { $error }

net-mods-code-note = Code in mods (C#, Lua, WebAssembly) is not installed and does not run.
net-mods-code-found = These mods contain code that will not run, so your game may differ from the server's: { $mods }
net-mods-other-game = The server's game files are not the same as yours. Both need the same version of the game.
net-mods-failed = The mod "{ $mod }" could not be downloaded. { $reason }
net-mods-error-disk = Its files could not be read or written.
net-mods-error-large = It is too large.
net-mods-error-broken = What the server has sent is damaged or not allowed.
net-mods-error-manifest = It cannot be loaded.
net-mods-error-plugin = It contains a plugin, which a server must not send.
net-mods-error-hash = What the server has sent is not the mod it plays with.
net-mods-content-failed = The game could not be loaded with the server's mods: { $reason }

server-settings-without-effect = * Has no effect on Abyssal's servers yet.

# The Workshop in the Mods tab.
workshop-needs-steam = The list of popular mods comes from Steam. Start Steam and log on to see it.
workshop-nothing-found = No mods suit these words.
