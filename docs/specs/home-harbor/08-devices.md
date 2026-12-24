<!-- Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md) -->
<!-- SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception -->

# Home & Harbor: devices

Short notes; the rest is as in the public source, read directly (user decision 2026-12-22).

**Sources**: `DLC/Home & Harbor/` → `SharedSource/ItemComponents/{LineDrawer,PropelledProjectile,LaunchButton,
InfestableVentComponent}.cs`, `SharedSource/Items/TurretControlPanel.cs`, `SharedSource/Outposts/OutpostBuilder.cs` (vents), their
`ClientSource` parts; base game: `TurretAmmo.cs`, `RepairTool.cs`, `ElectricalDischarger.cs`, `StatusEffect.cs` (`Use`).

## 1. The line of a turret (`LineDrawer`)

- It begins at the muzzle and goes along the barrel (plus its own rotation), up to `Range`. While a gunner works the turret it is as
  long as the way to their cursor (`StopAtCursor`), and ends at the first thing that stops it (walls, level, doors; characters with
  `BlockedByCharacters`). Without a gunner it keeps its length.
- It shows while it is on (`IsOn`, which effects switch) and, as a part of a turret, while somebody is at the turret or it works by
  itself; `HideWhenNotUsed`: only while it is used. A light inside it goes on and off with it.
- Drawn as `LineSprite` stretched over it (at least 5 px wide on the screen), `HitSprite` at its end; also into the light map.
  Ammunition may give another colour, width factor and the picture of a particle (`<Line>` in `TurretAmmo`).
- Sound: `NotTargetedSound` loops at the turret while a torpedo follows the line and the player is the gunner. `TargetedSound` never
  plays: the original never notes that a line found a target.

## 2. Torpedoes (`PropelledProjectile`)

A projectile with an engine, until its time is over or it sticks somewhere, never as a hitscan:
it turns towards the end of its launcher's line (`TrackingSpeed`, the last known end once nobody is at the turret), sways
(`OscillationAmount`, `OscillationFrequency`, each from its own moment), and its speed goes to `MaxSpeed` by `Acceleration`, in the
direction it looks.

## 3. Tools as weapons (cutting laser)

- A turret without a projectile fires its effects; `<Use itemcomponent="…" dependeditemcomponent="…"/>` uses only the named component,
  if the other one is in use (the effect is that component's own).
- A repair tool on a turret starts at the muzzle along the barrel. The gunner counts as the user of its hit effects only.
- `TurretAmmo` of the ammunition in use: `StructureFixAmountMultiplier`, `<HitStatusEffect>` (applied to what the tool hits, after the
  tool's own), colours of emitters and lights by their id.

## 4. Arcs of a turret (Thales cannon)

The main arc begins at the muzzle and goes where the turret aims. The ammunition of the last shot changes range, length, duration,
range along walls, variance, colours, spark colour and size.

## 5. Control panel of turrets (`TurretControlPanel`)

Every tick it sends where its knob points (whole degrees, 0 to the right, clockwise; "0" while nobody has touched it) and, for 0.1 s
after each press, `1` to `trigger_out`. The turrets that hear it get its user as gunner; those that no longer do lose them at once.
Its window: knob (follows the mouse while the button is down; drawn half of the way nearer in each 60th of a second; a sound every
0.1 rad), button (text or "Fire", disabled without power), mean charge of the turrets (green when one can fire).
Ours: the name above stays on one line and gets smaller; the original wraps it, which pushes the battery out at 1280×720.

## 6. Launch button (`LaunchButton`)

The first click opens the lid (glowing arrow until then), the second presses the button: sounds at once, and half a second later the
component becomes active (events wait for that) and the user lets go of the device. The lid stays open for the round.

## 7. Nests in vents (`InfestableVentComponent`)

- Coming to the player's outpost after n > 0 world steps: at most 0 nests with up to 3 modules, 1 with up to 10, else 2. For each vent
  that can hold one (not in a wet room, reachable, without the tag `disallowinfesting`) in a room dirty enough (0.2; 0.5 with
  furniture or a workstation; dirt of the walls 0–1 plus 0.05 per stain): chance n/5 × dirt, half of that in used rooms. Nests in wet
  rooms are removed.
- A nest grows from 0 to 1 in `InfestationDelay` s. Effects of the component run while it is there (they hold back the vent's air).
  Idle bots keep out of the room. Above 0.95 a creature tagged `outpostpest` comes every `PestSpawnDelay` s, up to `MaxPests` alive of
  its own and `MaxPestsGlobal` of all; they are not saved.
- Tools take `FireDamage` × time × `InfestationDamageMultiplier` from it, fire too; below 0 it is gone. The user sees a bar.
- Drawn at (progress + 0.3) × 0.4 of its size, trembling while it is hurt.

## 8. The shop at a workstation (`WorkstationStoreInfo`)

- A workstation with `StoreIdentifier` makes whoever works there a merchant; all its identifiers together are the key of the shop. The
  first time somebody takes the place the shop is made (`CustomStoreType="workstation"`), or the one with this key becomes such a shop:
  it keeps its goods and money and gets the goods it did not have.
- Price of a thing: that of the first identifier if there is one; else the lowest among the others that sell it and whose conditions
  the place meets, of equal ones that with the larger mean supply; else the usual rule.
- Reputation: always the best discount and the best prices for what is sold. Name: `dwellerjob.storekeeper`.
- When a location's shops are made anew it stays as long as the outpost is the player's.

## 9. Link tool (`LinkToolComponent`)

- `ValidLink`: things of `First` go with things of `Second` (identifiers or tags), up to `MaxLinks` each (3); with
  `DisplaySideBySide` their windows then open together. In both directions.
- In hand it shows, once a second anew, what can be linked in the holder's submarine (only one of their own team, unless
  `AllowLinkingDifferentTeam`): green lines between linked things with red squares at the ends; under the mouse a thing is blue, or red
  when it does not go with the chosen one.
- Aiming and pressing the button (at most every 0.2 s): the first thing is chosen, the second is linked with it or, when it is already,
  unlinked. Beside things: the choice is dropped. Refusals in this order: foreign team, does not fit, farther than
  `LinkMaximumDistance` (1000), too many links (not checked when unlinking). Leaving the submarine or the tool drops the choice.
- Links (3 px) and squares (10 reference px) are drawn in the world, in front of everything: they grow with the zoom and are lit like
  the room. The thing under the mouse is its own picture once more in blue or red at 70 %. The link being made (3 px) and what to do or
  what is being linked stand over the world, beside the mouse. Ours: at the right edge the text moves to the other side of the mouse.
- Saved as `linked` and `DisplaySideBySideWhenLinked` of both items.

**Not done**: the hint about the first nest in one's own outpost.

**Tests**: `weapons.rs` (torpedo), `weapons_install.rs` (laser, cannon), `repair_tools_install.rs` (nest), `view/device_tests.rs`
(panel, rocket), `hud/machines/tests.rs`.
