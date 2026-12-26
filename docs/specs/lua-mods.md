# Lua mods (LuaCs)

Target: scripts written for LuaCsForBarotrauma 1.0.125 (game 1.15.40.0 and later). Describes what a script sees and may do, and
how the game calls it. How Abyssal runs scripts is ADR 0035.

**Sources**
- the public documentation of LuaCs (<https://evilfactory.github.io/LuaCsForBarotrauma/lua-docs/>): hooks, patches, timers, files,
  networking, user data, the list of members;
- the scripts of LuaCs' own Workshop package (which globals exist) and its `ModConfig.xml`;
- what mods rely on: Real Sonar 2.1.1, Neurotrauma 1.0.2 (Lua), Enhanced Immersion 1.0.29;
- MoonSharp's documentation (<https://www.moonsharp.org/moonluadifferences.html>): the dialect.
- The members themselves belong to the original and are specified in the specs of their subsystems.

## 1. Which scripts run

- A package has scripts when its folder has a subfolder `Lua` (any case). Every `*.lua` in `Lua/Autorun` runs once when the mod
  starts, in the order of the names, package after package in load order. A `ModConfig.xml` next to `filelist.xml` can name them
  instead: `<Lua File="…" IsAutorun="true"/>`.
- The script gets the package's folder as its first argument (`...`).
- Only packages that are enabled **and** whose code the player has switched on (`docs/ARCHITECTURE.md` §7.5). Code of a package that
  came from a server (`PackageOrigin::Downloaded`) never runs.
- Scripts of all mods share one set of global variables, as in LuaCs.
- `SERVER` and `CLIENT` are `true` or `nil`-like `false`: in single player `CLIENT` only; a game that hosts runs its server's scripts and
  its client's separately, each with its own globals.
- `Lua` and `Autorun`, like all paths, are found whatever the case of their letters.
- An error while a script starts is reported with the mod's name, the script and the line; the other scripts go on.

## 2. The machine

One interpreter for a side (client or server). In LuaCs it lives from the start of the game to its end or until the console commands
`cl_reloadlua` and `reloadlua` begin a new one: event `stop`, then all scripts again, then `loaded`.

**Abyssal starts it anew for every round** (a decision of ours, 2026-12-26): the things a script has kept from the last round do not
exist any more, and numbers of things are used again. A mod keeps what must last in its files. When this proves too little for a mod
that is worth it, tables without things of the game can be carried over.

Scripts run on the thread of the simulation, between the steps of a tick or inside one, never at the same time as anything
that changes the world.

## 3. The language

Lua 5.2, as MoonSharp understands it:

- **Order**: `pairs` and `next` give the keys of a table in the order in which they were set for the first time. Mods build menus and
  apply effects in this order.
- **Loops over collections**: `for x in t do` with a table goes over its values; with a collection of the game over its elements.
- `pairs`/`ipairs` of a collection of the game give numbers from 1 and the elements.
- A member of a thing of the game is called with `.` or with `:`, it makes no difference.
- `|x, y| x + y` is a function; `!=` is `~=`; `\u{1F600}` in strings.
- Texts are counted in characters, not bytes. Numbers are written like `1E+15`, `Infinity`, `0.1`.
- Added functions: `json.parse`, `json.serialize`, `string.startsWith`, `string.endsWith`, `string.contains`, `math.clamp`, `math.lerp`,
  `math.round`, `math.sign`, `math.remap`.
- Missing on purpose: `io`, `os` but for the time, `debug` but for `traceback`, `package`.
- `print` writes to the console, its values separated by a tab. `printerror` in red.
- `dofile(path)`, `loadfile(path)`, `require(name)`: files of enabled packages only (§6).

A script that makes 200 million loops and calls in one go is stopped with an error (the original would hang).

## 4. Hooks

`Hook.Add(event, name, function)`: calls the function at an event. The event's name ignores case. The same event and name again: replaces
the function. `Hook.Add(event, function)` without a name is one with a name of its own. `Hook.Remove(event, name)`.
`Hook.Call(event, …)` calls the functions of an event, in the order they were added, and gives back the last value that is not `nil`.
An event with an error is reported (once for every place, not every tick), and the next function is called.

**Events of the game** (arguments → what a value means):

| Event | When | Arguments | Value |
|---|---|---|---|
| `think` | every tick, also in the menu and when paused | | |
| `loaded` | all scripts have started | | |
| `stop` | the machine ends | | |
| `roundStart` | a round has begun, everything is there | | |
| `roundEnd` | a round ends | | |
| `character.created` / `characterCreated` | a character appears | character | |
| `character.death` / `characterDeath` | dies | character, cause | |
| `character.giveJobItems` | has got its job's items | character, waypoint | |
| `character.applyDamage` | before damage is added to its health | health, attack result, limb, allow stacking | `true`: not added |
| `character.damageLimb` | before an attack on a limb | character, position, limb, afflictions, stun, sound, impulse, attacker, multiplier, … | attack result: instead |
| `character.CPRSuccess`, `character.CPRFailed` | a try of resuscitation | anim controller | |
| `changeFallDamage` | before damage of a fall | impact, character, impact position, velocity | number: instead |
| `item.created` / `item.removed` | appears, goes | item | |
| `item.use`, `item.secondaryUse` | before | item, user, target limb, target | `true`: not used |
| `item.equip`, `item.unequip` | before | item, character | `true`: not done |
| `item.drop`, `item.interact`, `item.combine` | before | see LuaCs' `DefaultHook.lua` | `true`: not done |
| `item.applyTreatment` | before | item, user, target, limb | `true`: not done |
| `meleeWeapon.handleImpact` | before a blow counts | weapon component, target body | `true`: it does not |
| `signalReceived`, `signalReceived.<item identifier>` | an item gets a signal | signal, connection | |
| `chatMessage` | a message is sent | text, client (server) | `true`: not sent |
| `inventoryPutItem`, `inventoryItemSwap` | before | inventory, item, user, slot, … | `true`: not done |
| names in `<LuaHook name="…"/>` | a status effect applies (§4.1) | effect, delta time, item, targets, position, element | `true`: the effect ends there |

### 4.1 Hooks in status effects

`<LuaHook name="…" …/>` (also `<Hook>`) inside a `<StatusEffect>` calls the event of that name when the effect applies, with the effect, the
delta time, the thing that has the effect, the list of its targets, its position and the XML element, whose further attributes the
script reads (`element.GetAttributeString("custom", "")`). Without anybody who listens nothing happens.

## 5. Patches

`Hook.Patch([identifier,] type, method, [parameter types,] function, when)`: `when` is `Hook.HookMethodType.Before` (default) or `After`. The function gets the
thing the method belongs to and a table of the arguments by name. Before: `ptable.PreventExecution = true` leaves the method out; the
function's value is then the method's. An argument that is changed in the table goes to the method. After: a value of the function
replaces the method's; `ptable.ReturnValue` is the method's value and can be set. `Hook.HookMethod` is an older form of the same, with the value of
the function as in the first sentence. `Hook.RemovePatch(identifier, type, method, …)`.

Abyssal has no methods to patch: every method that can be patched is a place in the simulation or the interface that calls the
registry, listed in `patches` of `abyssal-modding`. A patch on any other method is reported with the mod's name, the type and the
method, and does nothing.

## 6. Files

Reading: everything inside the folders of enabled packages, and the mod's own data. Writing goes to
`<our data folder>/mods/<package>/…`, whatever path inside its package a script names; reading looks there first, so a script finds what
it wrote. Paths outside are refused with an error. (LuaCs writes into the package's folder; Steam's folder is not ours to write.)

`File.Read`, `Write`, `Exists`, `DirectoryExists`, `CreateDirectory`, `Delete`, `DirSearch` (all files below), `GetFiles`, `GetDirectories`.

## 7. Timers

`Timer.Wait(function, ms)`: once, at the first tick at which so much time has gone by; the time goes on while the game is paused.
`Timer.NextFrame(function)`: at the next tick. `Timer.GetTime()`, `Timer.Time`: seconds.

## 8. Things of the game

A thing is given to scripts as a reference by its number. A thing that is gone has `Removed` = `true`; what else is asked of it is `nil`.

- **Names of members** are looked up as written, then with a capital first letter (`item.worldPosition` is `WorldPosition`).
- A member that does not exist is an error in LuaCs. Abyssal reports it once with the mod's name, and gives `nil`.
- A name (`Identifier`) equals a text with the same letters in any case. `.Value` is the text.
- `tostring` of a thing: characters, items and prefabs by name; a component or an objective by its type (`Barotrauma.AIObjectiveFindDivingGear`);
  an enumeration by the name of its value.
- Lists are tables that count from 1. They are copies: changing one changes nothing in the game.
- Enumerations are numbers with a name: equal to the number, and to the same value of the enumeration.
- `Single(x)`, `Int32(x)`, `Byte(x)` … give the number.
- `Identifier("x")`, `Vector2(x, y)`, `Color(r, g, b, a)`, `Rectangle(x, y, w, h)`, `Point(x, y)` make values. Vectors add, subtract and multiply.

`LuaUserData`: `RegisterType`, `MakeFieldAccessible`, `MakeMethodAccessible`, `MakePropertyAccessible`, `RegisterExtensionType` do nothing (everything we have is
accessible); `CreateStatic(type)` gives what belongs to the type, `CreateEnumTable(type)` a table of an enumeration's values,
`IsTargetType(thing, type)` whether it is one, also for the types it is made from; `TypeOf(thing)` the name of its type.
`Descriptors[type]` is something to give to these functions.

## 9. The network

`Networking.Start(name)` gives a message to write into, `Networking.Send(message[, connection])` sends it, `Networking.Receive(name, function)` hears it: on the server
the function gets the message and the client it is from, on a client the message. Only machines that run scripts take part; the original's own
messages do not change, and a peer without LuaCs is not disturbed by a server that sends nothing to it.

**On the wire** (read in LuaCs' public source, `NetworkingService.cs`; the format, not the code):

- A message of the game's reliable channel whose first byte is the number after the last of the original's headers, for each direction its own
  (`net-lobby.md`: client and server packet headers). The second byte says what follows.
- **From a client**: 0 a message by number (u16 number, then what the script has written); 1 a message by name (string, then the same); 2 "give this name a
  number" (string); 3 "tell me all numbers" (nothing), sent once when the client has joined.
- **From the server**: 0 and 1 the same; 2 the numbers: u16 how many, then for each u16 number and string name.
- **Numbers** are given by the server alone, from 1 up, when one of its own scripts listens to a name or a client asks for one; every new number goes
  to all clients at once. Both sides write the number when they know it, else the name.
- A client that gets a message with a number it does not know yet keeps it until the number comes.
- A client may have at most 1 000 names registered. LuaCs does not check names otherwise; Abyssal's server refuses to register names of more than 1 024
  bytes, and its client keeps at most 1 000 messages without a known number, so that a peer cannot fill the memory.
- The original's own client and server ignore a header they do not know (`GameClient.cs`, `GameServer.cs`), so scripts do not disturb players without them.

What a script writes and reads: the original's bit stream (`net-bitstream.md`), with `WriteBoolean`, `WriteByte`, `WriteInt16` … `WriteString`, `WriteRangedInteger` and the
matching `Read…`.

## 10. The player's switch

`docs/ARCHITECTURE.md` §7.5.

## 11. Windows

`GUI` (also `GUI.GUI`, the class itself) lets scripts build windows from the game's own controls. In LuaCs these are the original's
objects; mods make them in one way:

- A **place**: `GUI.RectTransform(size, parent, anchor, pivot, least size, largest size)`: the size as a part of the parent (a `Vector2`; a `Point`
  means pixels), the parent another control's `RectTransform`, `GUI.Anchor.*`, `GUI.Pivot.*`.
- A **control** with this place first: `Frame(place, style)`, `LayoutGroup(place, horizontal)`, `TextBlock(place, text, text colour, font, alignment, wrap, style)`,
  `Button(place, text, alignment, style, colour)`, `TickBox(place, text, font, style)`, `ScrollBar(place, bar size, colour, style)`,
  `ListBox(place, horizontal, colour, style)` with its `Content`, `TextBox(place, text, text colour, font, alignment, wrap, style)`.
- **Properties**: `Text`, `ToolTip`, `Enabled`, `Visible`, `Selected`, `State`, `Range`, `BarScroll` (0 to 1), `BarScrollValue` (within the range), `Rect`, `Children`,
  `Parent`, `RelativeSpacing`, `AbsoluteSpacing`, `Stretch`, `Font`, `TextAlignment`, `Wrap`, `TextColor`, `Color`; of a place `RelativeSize`, `NonScaledSize`,
  `RelativeOffset`, `AbsoluteOffset`, `MinSize`, `MaxSize`.
- **What the player does**: `OnClicked`, `OnSelected` (ticked), `OnMoved`, `OnTextChanged`, `OnTextChangedDelegate`, each called with the control.

**The pause menu** is where settings of mods live. A patch after `GUI.TogglePauseMenu` runs when it opens (`GUI.GUI.PauseMenuOpen` is true, `GUI.GUI.PauseMenu` the whole
menu) and when it closes. The column of buttons is the first child of the menu's second child; scripts add a button there, and windows to the
menu itself. All of it is gone when the menu closes. `GUI.GUI.TogglePauseMenu()` closes it.

- **More controls**: `NumberInput(place, NumberType)` with `FloatValue`/`IntValue`, `MinValue…`, `MaxValue…`, `ValueStep`, `DecimalsToDisplay`, `OnValueChanged`;
  `DropDown(place, …)` with `AddItem`, `Select`, `SelectedIndex`, `OnSelected`; `Image(place, style)`; a `TextBox` with `wrap` has several lines.
- **A number box** goes in steps of `ValueStep`, else of a hundredth of its range, rounded to between 3 and 0 digits as the range grows from 10 to 1 000, and at
  least 0.1 and at most 1 000 (`GUINumberInput.cs`). A typed number counts when the box loses the keyboard.
- **Several lines**: Enter begins a new line by itself, so `OnEnterPressed` is only called for boxes of one line. `add_OnSelected` hears that somebody begins to type.
  `Font.MeasureString` knows the size of the control's own text exactly, of any other text only roughly.
- The buttons of a number box and the list of a drop-down are the interface's own: what scripts set of their looks is ignored.

Abyssal keeps a description of the controls (`abyssal-modding/src/windows.rs`), which the game's pause menu shows (`abyssal/src/view/mod_windows.rs`): scripts
do not hold anything of the interface. Windows outside the pause menu are not shown yet.

## Tests

- The language: `crates/abyssal-lua/tests/language.rs`, scripts written by us.
- Each function of §4 to §8 with a small script of ours.
- With the game (`ABYSSAL_TEST_MODS_DIR`): each of the three mods starts without a report of something missing, or with the ones listed
  in its test; Real Sonar: a ping hurts a diver near the submarine, and nobody inside.

## Status in Abyssal (2026-12-26)

Built: the interpreter (`abyssal-lua`), files, hooks, patches, timers, the switch, and the scripts of single-player rounds
(`abyssal-modding`, `abyssal/src/view/scripts.rs`).

- **Events that are called**: `loaded`, `stop`, `think` (in a round), `roundStart`, `roundEnd`, `item.use`, `item.applyTreatment`,
  `item.equip`, `item.unequip` and `item.drop` (after it has happened: their value changes nothing), hooks in status effects.
- **Methods that can be patched**: `METHODS` in `abyssal-sim/src/sim/scripting.rs`. `AfflictionBleeding.Update` is asked before the characters' tick for every bleeding
  wound, `HandleProjectileCollision` without the direction of the surface; `set_SelectedCharacter` only when it changes something.
  `ChatBox.AddMessage` for each line that comes into the player's chat: a patch may change its text or keep it away.
  `Controller.Update` only while the controller is updated at all (`interaction.md` §9.4): active, and not broken. A chair nobody sits on rests.
- **Members**: `abyssal-modding/src/lua/members.rs`, and every property a status effect can name (`status-effects.md` §6).
- Also built: items that scripts spawn and remove, console commands (`Game.AddCommand`), windows in the pause menu (§11).
- **Hits wait for mods** (`ask_hit` in `abyssal-sim/src/sim/scripting.rs`): a hit is rolled first (chances, armour); then come the patches before
  `Character.DamageLimb` and the event `character.damageLimb`, the patches before `CharacterHealth.ApplyDamage` and the event `character.applyDamage`; then it does harm, and the patches after
  both are called. Other afflictions, another multiplier, penetration or limb: it is rolled anew. Where the simulation deals many hits in one go
  (effects, falls, collisions), they are asked for right after, so what follows a hit there does not know yet what the mods have made of it.
  Differences: `stun` is 0 (it counts before), `playSound`, `attackImpulse` and `shouldImplode` say nothing and changing them does nothing.
- Also built: `Networking`, `Game.Client`, `Game.Server`, `Client.ClientList`, chat of scripts, `client.SetClientCharacter` (§9). A server (`abyssal server` and one hosted from the
  menu) runs the scripts that the one who runs it has switched on; a client those that its player has switched on, never those of downloaded mods.
- Not built: windows elsewhere, message boxes, missions. Scripts of a client run only in rounds, so what a server's scripts send to the lobby is not heard.
- `Networking.CreateEntityEvent` does nothing: Abyssal's server notices what has changed by itself.
