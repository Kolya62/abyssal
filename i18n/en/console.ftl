# Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
# SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

# Abyssal's own debug console lines (en): docs/specs/debug-console.md §11.1.
# The original prints hard-coded English here; these are Abyssal's own words.

console-no-tokens = Nothing to run in "{ $line }".
console-unknown-command = Unknown command "{ $name }". Type help for the list.
console-help-unknown = No command called "{ $name }".
console-cheat-required = "{ $command }" is a cheat command. Turn cheats on first with enablecheats.
console-cheat-achievements = Turning cheats on disables achievements until the game is restarted.
console-cheats-enabled = Cheat commands are on.
console-achievements-off = Achievements are off for the rest of this session.
console-not-permitted = You don't have permission to use "{ $name }".
console-sent-to-server = Sent to the server: { $line }
console-warning = Warning: { $text }
console-inner-exception = Caused by: { $text }
console-no-matching-character = No character matches.
console-several-characters = Several characters match. Add an index from 0 to { $max } to pick one.
console-character-index-range = Index out of range. Use 0 to { $max }.
console-character-you = { $name } (you)
console-no-controlled-character = You aren't controlling a character.
console-give-no-item = Name the item to give.
console-item-not-found = There is no item "{ $item }".
console-item-did-you-mean = Maybe "{ $name }"?
console-item-quote-hint = Put names with spaces in quotes: spawnitem "{ $name }"
console-item-spawn-failed = Spawning an item failed (arguments: { $args }).
console-spawn-bad-team = "{ $value }" is not a team.
console-spawn-bad-crew-flag = Could not read "{ $value }" as add-to-crew; using { $default }.
console-teleport-not-in-round = Teleporting works only during a round.
console-teleport-unknown-location = Unknown teleport location "{ $location }".
console-teleport-no-character = Nothing to teleport; check the arguments.
console-godmode-on = God mode on for { $name }
console-godmode-off = God mode off for { $name }
console-affliction-no-strength = Give a strength for the affliction.
console-affliction-unknown = Unknown affliction "{ $name }".
console-affliction-bad-strength = "{ $value }" is not a valid strength.
console-healed = { $name }: damage and common afflictions removed
console-healed-all = { $name }: every affliction removed
console-killed = { $name }: killed
console-freecam-on = Free camera on
console-freecam-off = Free camera off
console-freecam-lost-character = Can't return to the previous character: it is dead or gone.
console-pause-state = { $paused ->
    [true] Game paused
   *[false] Game resumed
}
console-pause-multiplayer = The game can't be paused in multiplayer.
console-toggle = { $feature }: { $on ->
    [true] on
   *[false] off
}
console-bind-missing = Give a key and a command.
console-bind-bad-key = "{ $key }" is not a key or mouse button.
console-bind-done = { $key } now runs "{ $command }".
console-bind-duplicate = { $key } already runs "{ $existing }"; pressing it will run both.
console-unbind-missing = Give the key to unbind.
console-unbind-done = Key binding removed.
console-savebinds-question = Saving key bindings can make the game hard to control. Save { $count } binding(s)? Y/N
console-savebinds-aborted = Key bindings not saved.
console-prefab-entry = - { $name } ({ $tags }), links: { $links }
console-savebinds-done = Key bindings saved.
console-savebinds-failed = Could not save the key bindings: { $error }
console-dump-failed = Could not write { $path }: { $error }
console-log-folder-failed = Could not create the console log folder { $path }: { $error }
console-log-write-failed = Could not write the console log { $path }: { $error }
console-not-available = "{ $command }" is not available in Abyssal yet.
console-needs-round = "{ $command }" works only during a round.
console-no-tasks = No background tasks are running.
console-no-debug-overlay = Abyssal does not draw this debug view yet.
console-objective-usage = Use: objective add|complete|fail|remove <id> [parent id]
console-no-main-menu = The submarine view has no main menu to return to.
console-kit-missing = Name a kit: k, m, y, u, f9, f10 or f11.
console-spawn-failed = Could not spawn "{ $name }": { $error }
console-spawn-at-cursor = No spawn points yet: spawned at the cursor.
console-clipboard-failed = Could not use the clipboard: { $error }
console-overlay-fps = FPS: { $fps }
console-overlay-physics = Physics: { $rate }
console-debug-wall-damage = Damage: { $percent }%
console-overlay-frame = Frame: { $avg } ms (max { $max } ms)
console-feature-los = Line of sight
console-feature-lighting = Lighting
console-feature-debugdraw = Debug drawing
console-feature-debugdrawlos = Line-of-sight debug drawing
console-feature-debugwiring = Wiring debug mode
console-feature-devmode = Developer mode
console-feature-debugdrawlocalization = Text key debug drawing
console-feature-fpscounter = FPS counter
console-feature-showperf = Performance statistics
console-feature-hudlayoutdebugdraw = HUD layout debug drawing
console-feature-interactdebugdraw = Interaction debug drawing
console-feature-hud = HUD
console-feature-editwater = Water editing
console-feature-editfire = Fire placing
console-feature-verboselogging = Verbose logging
console-feature-godmode-mainsub = Main submarine god mode
console-crewai-enabled = Crew AI enabled
console-crewai-disabled = Crew AI disabled
console-enemyai-enabled = Enemy AI enabled
console-enemyai-disabled = Enemy AI disabled
console-monster-restrictions = Monster targeting restrictions: { $set }
console-monster-restrictions-bad = "{ $value }" is not a targeting restriction (use None, PlayerCharacters, PlayerSubmarines, comma separated).

# Video playback (docs/specs/video-playback.md §11.2).
video-open-failed = Could not play the video { $path }: { $reason }
video-intro-failed = Playing the intro video { $path } failed; intro videos are off for this session.
video-dlc-ending-failed = Could not load the Home & Harbor ending video { $path }.
video-not-found = No video found at: { $path }
video-decode-error = Video { $path }: frame { $frame } could not be decoded; waiting for the next keyframe.
video-reason-not-found = file not found
video-reason-container = not a WebM/Matroska file
video-reason-no-video = no video track
video-reason-codec = unsupported video codec { $codec }
video-reason-file-too-large = file too large
video-reason-picture-too-large = picture too large

# Ballast flora (docs/specs/ballast-flora.md §3.4).
console-ballastflora-infected = Infected pump { $pump } with { $prefab } in hull { $hull }.
console-ballastflora-no-pump = No ballast pump without ballast flora to infect.
console-ballastflora-unknown = There is no ballast flora "{ $name }".
console-ballastflora-growthwarp = Ballast flora growth warp: the next { $amount } branches grow on consecutive ticks.
console-ballastflora-usage = Usage: ballastflora infect [identifier] | ballastflora growthwarp [amount]

# Talents and experience (docs/specs/talents/06-ui.md §7).
console-talent-unknown = Couldn't find the talent "{ $name }".
console-talent-given = { $name } now has the talent "{ $talent }".
console-talent-job-unknown = Couldn't find the job "{ $name }".
console-talent-no-tree = The job "{ $name }" has no talents.
console-experience-missing = Give an amount of experience.
console-experience-no-info = This character can't gain experience.
console-experience-bad = "{ $value }" is not a whole number.
console-experience-given = { $name }: { $amount } experience given
console-garden-number = Give a number.
console-garden-delay = Plants try to grow every { $value } s.
console-garden-speed = Plants grow { $value } times as fast.
console-garden-health = Health of { $count } plants set to { $value } %.
console-tainted-no-gene = There is no genetic material under the cursor.
console-tainted-on = The genetic material is tainted now.
console-tainted-off = The genetic material is clean now.
console-campaign-teleport-on = Teleporting on the campaign map is on. Double-click a location to go there; hold Alt to load it at once.
console-campaign-teleport-off = Teleporting on the campaign map is off.
console-no-campaign = There is no campaign.
console-server-command = Server command: { $line }
