<!-- Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md) -->
<!-- SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception -->

# Plugins of the game (behaviour spec)

Target: game version 1.15.41.0, reference tag `v1.15.41.0`. The game's own way to run C# code of mods: the content type `PluginInfo` and the
services plugins are given. It has nothing to do with LuaCs (`csharp-mods.md`, `lua-mods.md`), and the same mod may use both. How Abyssal runs
them is decided in ADR 0040. In our own words; no code copied.

This is a spec of the system, not of one mod: whatever a plugin registers has to work for any submarine and any item.

## Sources

Paths from the reference's root; `S/` = `Barotrauma/BarotraumaShared/SharedSource/`.

- `S/Plugins/` (all of it: loader, load context, services, hooks, data of a plugin, extra fields)
- `S/ContentManagement/ContentFile/PluginInfoFile.cs`, `S/ContentManagement/ContentPackageManager.cs` (approval by the player)
- `S/Items/Item.cs` (making and calling components), `S/Items/Components/ItemComponent.cs` (what a component is, loading, saving)
- `S/Items/Components/Signal/Connection.cs` (how a component hears a signal)

## 1. The file

`<PluginInfo>` with children (names in any case):

- `MainAssemblyInfo`: the assembly with the plugin. `AssemblyPath` (a content path), `Platforms` (flags `Windows`, `Linux`, `Mac`, `Any`; missing =
  any), `Targets` (flags `Client`, `Server`, `Any`; missing = any), children `Conditional` (all have to match: which packages are there).
- `ExtraAssemblyInfo`: the same attributes; assemblies that are loaded with it.
- `NotSyncedInMultiplayer`; missing: true when the assemblies are for one side only.

At most one such file a package. A package with one cannot be downloaded from a server.

An assembly is taken when target, platform and conditionals match. No main assembly: nothing happens, that is no error. More than one: the
package fails to load.

## 2. Loading

1. The player is asked before code runs for the first time, and again when it has moved or changed.
2. The assembly has to lie in the package. It is loaded into a context of its own.
3. It has to name itself: a name, a version, an author (`AssemblyCompany`) and a `GameVersion` in its metadata; else it is refused.
4. Extra assemblies are loaded.
5. Of every type that is an `IBarotraumaPlugin` one object is made with its constructor without parameters.
6. `Init` of each. Here plugins register things. An exception ends the plugin.
7. When all content is loaded: `OnContentLoaded` of each. An exception is reported.
8. When the package is switched off: `Dispose`, all it has registered is taken back, and the context is unloaded.

## 3. Services

`PluginServiceProvider.GetService<T>()` gives the caller's plugin its own object of a service; asked again it is the same one. The caller is the
assembly that calls. An unknown service is an `ArgumentException`.

| Service | What it does |
|---|---|
| `IItemComponentRegistrar` | new kinds of item components (§4), components added to items by identifier or tag |
| `IDebugConsole` | lines in the console, commands |
| `ISimpleHookService` | functions called at certain moments (§6) |
| `IHarmonyProvider` | the plugin's `Harmony`, and patching all its classes with attributes |
| `IGameScreen` | a call when the window has another size |
| `ISettingsService` | settings of the plugin: kept in a file, shown in the menu, sent to clients |
| `IContentPackageRetrievalService` | the plugin's package; whether another one is there |
| `IGameNetwork` | messages of its own, entity events of its own |
| `IStatusEffectService` | new child elements of status effects |
| `IEventActionRegistrar` | new event actions |
| `IContentFileRegistrar` | new content types |
| `IAIObjectiveRegistrar` | objectives for orders |

## 4. Item components of plugins

### 4.1 Which class

The name of a component's element is the name of its class: first the game's own classes, then those registered. The comparison ignores case.
Unknown: an error with the item's name, and the item is made without it.

### 4.2 Making

For each item, in the order of the prefab's child elements, the constructor (item, element). Components added by identifier or tag come after
the prefab's own. The base constructor:

1. remembers item and element; the name is the element's;
2. gives each serialized property (`Serialize` attribute: default value, whether it is saved, description) its default value, then what an
   attribute of the element of the same name (any case) says;
3. reads the select and pick key, required items and skills, status effects, active conditionals, and the window (`GuiFrame`).

Then, when the item comes from a submarine or a save: every attribute of the saved component element that names a serialized property is set
(components are matched with saved elements by name, the n-th of a name with the n-th).

Then `OnItemLoaded` for all components of the item in order, once the item is whole. When the whole map is there: `OnMapLoaded`.

### 4.3 Time

A component is updated in the item's turn, among its other components in their order:

- `IsActive` (or `UpdateWhenInactive`): `Update(dt, camera)`, or `UpdateBroken` when the item's condition is 0 or less and `UpdateWhenBroken` is not set.
  The base `Update` applies the effects of type `OnActive`.
- A new component is not active until it says so. An item none of whose components is active, and which has nothing else to do, rests.
- `IsActive` may be set at any time by the component, by signals (§4.4) and by active conditionals.

A component that takes power (`Powered`) is asked in every tick how much it wants at its power input (`GetCurrentPowerConsumption`; the base gives its
`PowerConsumption` while it is active) before the net shares the power out (`power.md`), and told when that is done (`GridResolved`). Abyssal asks after
the component's turn, so a change counts one tick later.

### 4.4 Signals

A signal that arrives at a connection of the item is handed to every component in order (`signals.md` §7): `ReceiveSignal(signal, connection)`.
The base method knows `activate`, `use`, `trigger_in` (use, when the value is not "0"), `toggle`, `set_active`, `set_state`. A component sends with
`Item.SendSignal(value or signal, connection name or connection)`.

### 4.5 What else calls it

`Use`, `SecondaryUse`, `Select`, `Pick`, `Drop`, `Equip`, `Unequip`, `Move`, `FlipX`, `FlipY`, `OnItemBroken`, `OnInventoryChanged`, `OnScaleChanged`, `Remove…Specific`,
`Save`, `Load`, `Reset`, `Clone`, `CrewAIOperate`; on a client `DrawHUD`, `UpdateHUD…`, `AddToGUIUpdateList`, `CreateGUI`, and `Draw` of an
`IDrawableComponent` with the item (its depth −1: with the item's own; in the light map when it asks for that).

### 4.6 Saving

The component's element is written with the properties that are to be saved (`IsPropertySaveable.Yes`) and differ from nothing (all of them are
written). A mod may add more in its own `Save`. Without the plugin the element is unknown and stays as it was (`submarine-format.md`).

## 5. Extra fields

A plugin can hang values of its own on objects of the game; they go when the object goes.

## 6. Hooks

A hook is a delegate type of the game. `RegisterHook` adds a function of that type once, `DeregisterHook` takes it away. Those that matter without a
campaign: before and after every update of the game (`dt`), a round has started, a round has ended, a character was created, an item was replaced.
The others belong to the campaign, its map, the shops and the interface.

## 7. What plugins see of the world

Plugins use the game's public classes directly, so these have to look the same. Besides items and characters (`csharp-mods.md`):

### 7.1 The level

`Level.Loaded`: seed, difficulty, size, start and end with their exits, the abyss area, all cells of rock (`VoronoiCell` with its sides; a side is solid when
water is behind it), walls that are apart from the cells (floating ice, spires, the sea floor: their cells move with their body), tunnels, caves, places
of interest (a bit for each kind, in the order main path, side path, cave, ruin, wreck, beacon station, abyss, abyss cave, outpost), objects, ruins, wrecks, the
beacon station, both outposts. Positions are display units, Y up. `IsPositionInsideWall`, `GetRealWorldDepth`.

### 7.2 Submarines

A submarine is an entity (a plugin may ask for its place as one). All loaded ones with name, type, team, borders, velocity, convex outline, what is docked to
them. `SetPosition` moves it with all that are docked to it.

### 7.3 Bodies

Positions of bodies are metres; what is inside a submarine is in that submarine's space. A plugin may read and set position, angle and velocity, push
with an impulse or a force. It may also make bodies of its own with convex shapes. A shape has a category and a mask, and two functions: one is called when
something touches it and says whether that is held up; while it says no it is asked again in every step; the other is called when what was held up lets go.

### 7.4 Orders and chat

All kinds of orders, the orders of a character, giving one. Each line that comes into the chat passes `ChatBox.AddMessage`, which plugins patch to hear it.

### 7.5 Windows and drawing

- `GuiFrame` of a component's element makes a frame on the canvas: relative or absolute size, least and greatest size, anchor (centre), offsets, style.
- A window is shown in a picture only when it was added to the update list for this picture. The components of the selected item add theirs
  (`AddToGUIUpdateList`), then get `UpdateHUD…` and `DrawHUD`.
- A plugin may write controls of its own: a class from `GUIComponent` with `Update` and `Draw`. They are updated and drawn at their place in the tree, clipped
  by lists around them.
- `Draw` of an `IDrawableComponent` draws in the world, with Y down.
- Colours are multiplied with their alpha before they are drawn.

## 8. Differences in Abyssal

- **Platforms** (§1): when a package names no assembly for this system but one for another, that one is taken, and the log says so. .NET code runs
  everywhere; authors often build for Windows alone. A server's or the DLC's own rules are not touched by this.
- **The question** (§2 item 1) is the switch in the launcher, as for LuaCs mods. Off by default.
- **Time of loading**: plugins start with a round and end with it (ADR 0037), so `Init` and `OnContentLoaded` run at its start.
- **The DLC's plugin** is never run: what it does is part of Abyssal.
- **What we do not have**: a class of the plugin that needs a type we lack is left out and named in the log; a missing member ends the method that needs it. The
  rest of the plugin goes on.
- **Touches** (§7.3): code of mods never runs inside a physics step. The first touch passes for one step; the plugin is asked after it, and its answer
  counts from the next one.
- **Drawing** (§7.5) is written down and drawn by our renderer. What is drawn into a picture (`RenderTarget2D`) is kept and drawn anew wherever the picture is
  drawn. What is drawn in the world lies above light and shadows. Shaders do nothing; pictures cannot be written to files.
- **Several players**: components' own events do not travel yet.

## 9. Test plan

- `compat` with a small plugin written by us (its source in `compat/tests`): it registers components with properties of every kind, receives and sends
  signals, is active and rests, throws; loading order, services, saving and loading, two items with the same component, two plugins.
- `abyssal-content`: which assemblies are taken (platforms, targets, conditionals, one for another system).
- `abyssal-sim`: bodies of mods: what touches them, what they hold up, that they end with the mods.
- `abyssal-sim`: a component of a mod gets its turn and its signals in the item's order (a host of the test's own, without .NET).
- With mods (ignored): every package found with a plugin loads in a round and runs for ten seconds without an error; what is missing is listed.
