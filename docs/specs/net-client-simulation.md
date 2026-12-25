# Networking — what a client does with the server's word

Phase 6 (ADR 0033). The bodies of the messages are in `net-entity-events.md`; this document says when
a server sends them and what a client does with them. Section "Item components" covers the state of
item components, "Properties" what is changed by name, "The map" ballast flora, the level and the layers of submarines, "Characters" what
characters do and own, "Circuit boxes" the insides of those.

## Sources

- `Barotrauma/BarotraumaServer/ServerSource/Items/Components/**/*.cs`,
  `Barotrauma/BarotraumaClient/ClientSource/Items/Components/**/*.cs`,
  `Barotrauma/BarotraumaClient/ClientSource/Items/DockingPort.cs`,
  `Barotrauma/BarotraumaShared/SharedSource/Items/Components/**/*.cs` (every component with
  `ServerEventWrite` / `ClientEventRead` or `ClientEventWrite` / `ServerEventRead`, and the places
  that call `CreateServerEvent`).
- `Barotrauma/BarotraumaShared/SharedSource/Items/Item.cs` (`CanClientAccess`).
- `DLC/Home & Harbor`: `SharedSource/ItemComponents`, `SharedSource/Items`,
  `ServerSource/ServerSource/{ItemComponents,Items}`, `ClientSource/ClientSource/{ItemComponents,Items}`.
- `Barotrauma/BarotraumaShared/SharedSource/Map/Creatures/BallastFloraBehavior.cs`,
  `.../Map/Levels/{Level,LevelWall}.cs`, `.../Map/Levels/LevelObjects/*.cs`, `.../Map/{Hull,Submarine}.cs`
  and their `BarotraumaServer` and `BarotraumaClient` parts ("The map").
- `.../Characters/CharacterNetworking.cs` (server and client), `.../Characters/AI/LatchOntoAI.cs`,
  `.../Characters/AI/Objectives/AIObjectiveManager.cs`, `.../GameSession/CrewManager.cs` ("Characters").
- `Barotrauma/BarotraumaShared/SharedSource/CircuitBox/*.cs`,
  `Barotrauma/BarotraumaServer/ServerSource/Items/Components/Signal/{CircuitBox,Terminal}.cs`,
  `Barotrauma/BarotraumaClient/ClientSource/{CircuitBox/*.cs,Items/Components/Signal/CircuitBox.cs}`
  ("Circuit boxes").

## Item components

### 1. Two ways to notice a change

The original creates an event wherever its code changes something. In Abyssal the simulation does not
know the network. The network layer reads the state of every component about ten times a second and
compares it with what it told last (`bridge/components`). A change of a state is found that way.
What happens in one moment and leaves no state (a shot, a press, a typed line) the simulation notes
in a queue (`sim/net/actions.rs`), which is only filled on a server or a client.

Order for a server: take the actions first and send their states, then compare. A door that was forced
open is then told with its crowbar sound, and the comparison finds nothing left to say.

An id is given away again as soon as it is free, often in the same moment: a circuit is used up and the
component made from it gets its id. So the comparison looks at the entity behind the id, not only at the id.
If that is another one, the old one is told to be gone and the new one to have come.

Somebody who joins later is told every different event of the round once, in the order in which each came
up first (`net-replication.md`). "The condition of item 6" from the days of another item 6 would then come
before the new one is there; an original client reports an event about an entity it does not know as an
error and is thrown out. And the condition of the new one would not come again. So every event about an item
or a character says which of the entities with this id it means (`Key::Life`): what is about one that is gone
has no body, and what is about the new one is an event of its own, after its appearance.

A state can have several **parts**, each told by itself: a wire's nodes in groups of 30, a plant's
vines in groups of 32, name and ratio of every group of a power distributor. If one part of a wire is
told, all later parts follow, because a reader cuts the wire off after the part it reads.

### 2. When the server tells a state

*At once*: with the next round of comparing. *Soon*: at once, but not within the given time of the last
event. *Settled*: when the value has stayed the same for the given time (a blinking light is never
told). *Again*: also without a change, after this time.

| Component | At once | Soon / settled | Again |
|---|---|---|---|
| Pickable, IdCard, Wearable | picker, variant | | |
| Holdable and relatives | picker; attached or not | | |
| Door | open, broken, welded shut, jammed, picker; not how far it is welded, nor the last user alone | | |
| Controller | state, user | | |
| Pump | taken over, disabled | on, flow, wanted level: 1 s | 5 s |
| Engine | | force (tenths), user: 1 s | |
| Steering | docking button | autopilot, held position, destination, input, user: 0.1 s. The velocity that follows from the input does not count | |
| Sonar | | anything: 0.1 s | |
| Reactor | | automatic control, power; by hand also a wanted rate that differs by more than 1; a boost that grew: 0.5 s | 10.5 s |
| PowerContainer | recharge speed; charge that differs by more than 5 %, or that a shot took | | |
| PowerDistributor | | name or ratio of a group: 1 s | |
| RelayComponent, DockingPort, Rope, GeneticMaterial, ConnectionPanel, Wire, WifiComponent, LinkedController | anything | | |
| LightComponent, MemoryComponent, ConnectionSelector | | settled for 0.5 s | |
| ItemLabel | | settled for 0.1 s | |
| CustomInterface | | text or tick box: 1 s | |
| Repairable | fixer, action, tinkering strength and power; a timer that ran out or was set anew | | |
| Fabricator | state, recipe, user, amounts, used-up recipes; time left that grew | | |
| Deconstructor | on, user; progress that went back | | |
| Turret | a shot | direction, by more than 0.1 rad: 0.25 s | |
| Projectile | launch from a hand weapon; stuck to something else | | |
| LevelResource, Scanner | time that differs by more than 0.1 s | any other: settled for 0.1 s | |
| TriggerComponent | force fluctuation (it is only drawn anew in its own interval) | | |
| Planter | picker, work finished | water, fertilizer, salinity, wanted level: 1 s | |
| Growable | new or changed vines | health: 1 s | |
| ElectricalDischarger, ButtonTerminal, LinkTool | the action only; there is no state to compare | | |
| Terminal | a typed line. Of a terminal that has just appeared also every line it already has (below) | | |
| ItemCatalog | who takes back what with it | | |
| ResourceGenerator, LaunchButton, ItemCatalogBlueprint | anything | | |
| InfestableVent | infested | progress: 1 s | |
| Singularity | held or not | strength, movement: 1 s | |
| SingularityReactor | singularity | as Reactor, and the curves: 0.5 s | 10.5 s |
| TurretControlPanel | button | knob: 0.1 s | |
| PropelledProjectile | the first timer of its sway | | |

**Lines of a new terminal.** A client that is told of a new item makes a new terminal, which knows
nothing but its own welcome message. The server therefore says every other line of it, oldest first, one
event each. A line longer than 200 characters is cut between two words, a longer word anywhere. The
original does that for the belongings of a character that has just been loaded; Abyssal does it for every
item that appears during a round. The client shows each line as if it had just been typed, as the original
does.

What a circuit drives (engine force, pump flow, a rate) changes alike on both sides, because clients run
the same circuits. The original therefore only tells changes made by hand and by bots. A comparison
cannot see who made a change; the times above keep such values from causing an event in every round of
comparing. That costs a few events more than the original sends, and never fewer.

Values are compared as they go over the wire: a difference smaller than one step of the quantized value
is none.

Every client request (`net-entity-events.md` §13) is answered with the state, even when it was refused:
that puts the asking client right again.

### 3. What a client does with it

A component whose value the player changed in the last second (`CorrectionDelay`, 1 s) keeps its own
value; the newest told state is applied when the second is over. This holds for Engine, Pump, Steering,
Sonar, Reactor, SingularityReactor, PowerContainer, PowerDistributor, Planter (only its water, not the
work), CustomInterface and the knob of the TurretControlPanel. The session keeps that clock.

A door that the client moved itself (it runs the same circuits and buttons) goes back to what the server
said last if no word came within 1 s. The session does that too, by applying the last state again.

| Component | Effect | Seen and heard |
|---|---|---|
| Pickable and relatives | the picker starts a timed pick, or all picks of the component stop | progress bar |
| Holdable | attached: leaves its inventory, moves to the place, hangs there. Not attached: comes off with its wires falling, and gets a body. A loose item's place comes from its position updates | `OnUse` effects and sound with the attacher as user |
| Wearable | variant, then as Pickable | |
| Door | the flag is set even if it is welded; it opens or closes with the usual speed. A new last user starts the toggle cooldown. Welded shut: closed at once. Broken: the way is open | `OnOpen`/`OnClose` effects and the door's sound, `OnPicked` sound if forced; a broken door is silent |
| Controller | state; nobody: the user is let go; somebody else: the old one is let go. Somebody who has to stay attached also selects the item | as when a user sits down |
| Pump, Engine, PowerContainer, Sonar, WifiComponent, MemoryComponent, ItemLabel, PowerDistributor, ConnectionSelector | the values are set | the usual looping sounds follow from them |
| Steering | a pressed docking button sends its signal first (ports wait for their own event); by hand: input, velocity, adjust speed; autopilot: position to hold, or an end of the level and a new path | |
| Reactor, SingularityReactor | the values are set; the player who works the field keeps their own match error | |
| LightComponent, RelayComponent | switched | |
| Repairable | timers, tinkering, fixer, action; a fixer raises the greatest condition by their talents; one who stops lets go of the tool | repair sound while there is a fixer |
| Fabricator | used-up recipes; the amount unless the player may be setting it; stopped: cancelled; another recipe: started without moving ingredients, with the told time | |
| Deconstructor | switched, progress | |
| DockingPort | docks, locks (the submarine is moved, the hulls between are made), or undocks | docking effects and sound |
| Turret | wanted direction, unless the player is at it; a shot is fired as here: reload, projectile, muzzle effects | shot sound, particles |
| Projectile | shot from the told place with the told spread counter; stuck to the told body, or loose | launch effects |
| Rope | runs between the ends, or torn | snap sound at both ends |
| LevelResource | time; at the end it comes off its wall | |
| Scanner, TriggerComponent | the value | |
| GeneticMaterial | tainted, affliction (it counts from the next time it is worn) | |
| Planter | work: the picker starts it. Nobody: all work stops; if the player's own work was finished, its effects run here, the change itself comes from the server. Then the water | `OnPicked` effects |
| Growable | health; vines are replaced and keep their growth, new ones grow in, or are there in full if the server says so | |
| ConnectionPanel | user; wires that are gone come off, new ones are put on without a node; hanging wires; a wire that nothing holds any more falls | rewiring sound, unless the player rewires this panel |
| Wire | the nodes of the part; the wire ends there | |
| CustomInterface | texts (also written to the property they stand for), tick boxes; a pressed button acts with its user | as when pressed here |
| ButtonTerminal | sends the button's signal, whether or not it is active here | |
| Terminal | shows the line and sends it | |
| ElectricalDischarger | charges and discharges when it has the power | arcs, sound |
| LinkedController | the character the item stands for | |
| ItemCatalog | who takes back what: the time runs and the bar is shown; at its end nothing happens here, the item goes and the blueprint comes by the spawner's events | progress bar |
| ItemCatalogBlueprint | what it is for, with the rules of its catalog; without a catalog the told rules. A player's own mirroring and depth stay | |
| ResourceGenerator, InfestableVent, LaunchButton, LinkTool, Singularity, TurretControlPanel | the values are set; a nest that is gone falls apart; the launch starts the ending | nest particles; launch |

A wire can be told on its new panel before it is told that it left the old one. Then it waits and is put
on as soon as it has a free end.

Unknown items and components are ignored (a debug line in the log).

### 4. What a client leaves to the server

So that nothing happens twice, a client does not: fire turrets, start dischargers, lock or toggle docking
ports, move ingredients, finish or give up a fabrication, take items apart, tear a wire that is too long.
A server does not place wire nodes by itself: clients place them and tell it.

Other things that the original's clients leave to the server and that no told state doubles (wear,
growth, scanning, cutting, relay signals) belong to the client's simulation as a whole.

### Left out

- SwappableProsthetic: the simulation has no such component. It needs: the list of the contained items as
  parts, the mode (which part is in the hand, 0 = none), the forced mode, moving a part between the
  prosthetic and the hand slot of its side, keeping the hand from being used otherwise, and the pending mode
  of a save. Codec only.
- ItemCatalog, buying: a purchase is paid by the round's campaign code (`abyssal-world`,
  `home_harbor/catalogs.rs`), which knows only the own player and the crew's money. The simulation has
  neither prices nor wallets, so a client's wish to buy is not carried out.
- LineDrawer: the simulation computes the reach of the line itself and keeps no range that a player sets.
  Codec only.
- Outpost docking questions: the simulation has no such state (`DockingPort` request, §13).
- Clothing variants: a told variant is kept and passed on, but nothing is drawn from it, and a server
  tells variant 0 for clothes it made itself.

### Test plan (item components)

Two hand-written simulations, "server" and "client": door, pump, engine, steering, sonar, reactor,
battery, relay, light, repair, interface, panel and wires, fabricator, deconstructor, label, memory, wifi,
controller. Change something here, read it, apply it there, compare. Requests the other way, once from a
character in reach and once from one that is not. Rules of §2 on pairs of states. With the install: every
component of every item of a real round is read, coded, applied to a second identical round, and read
there again.

## Properties

Wire: `net-entity-events.md` §9.3. A property goes by its name instead of with the state of its component.

**What a client's player changes**, at once on their own machine and then as a request:

| Where | Property |
|---|---|
| the channel field of the chat box | `Channel` of the radio. The ten buttons go with all that the radio is set to (`WifiComponent`, `net-entity-events.md` §13): what a player carries is compared like what they work with |
| a window of an item that was moved, when the button is let go; "reset" | `GuiFrameOffset` of its component |
| "fix"/"free" in the menu of a window | `LockGuiFramePosition`; Abyssal also sends the offset, which the original only keeps to itself |

The original has two more places: the window with the properties of signal items and the one of components in
a circuit box. Abyssal has neither window yet. The way is ready: `Simulation::edit_property`.

**What a server tells**:

- every request, with the value as it is then (a refused client is put right by that);
- `Tags` of an identity card when a spawn point gives it more;
- `SpriteDepth` of an item that was put up, if its rules let the player choose that, and in an event of its
  own (`FlipItem`) whether it is mirrored. If a plan was put up, they are told of the new item;
- of an item that appears: what can be edited during a round and is not as in every new one (the value of a
  memory, a colour, an output). The original does that for the belongings of a character that has been
  loaded; Abyssal for every item. The other properties of a saved item that differ (the colour of its sprite)
  are not told: the simulation keeps the prefab's for items that come during a round.

The event of a property is written when it is sent: somebody who joins later hears the last value.

**What a client does with it**: sets it. The simulation keeps every value, also of properties it does nothing
with; a debug line says so. They are saved with the item. A name that neither the game nor Home & Harbor has
belongs to a mod: without its type the value cannot be read, the event is ignored with a debug line.

## The map

The network layer compares about ten times a second what the clients were told with what is there
(`map_watch.rs`). Two kinds of news: an event about a *state* gets its body when it is sent, so it is always
up to date; an event about a *step* gets its body when it is found, because the next step may already have
changed what it speaks of.

### 1. Ballast flora

Wire and rules: `ballast-flora.md` §19.

- **Steps**, in this order for each room: a flora that is gone (Remove), a new one (Spawn; its root comes
  with it), branches that are gone, new branches in their order of growing, released and claimed items,
  death (Kill). A new branch is told with its parent's id **and** the parent's place in the list as the
  clients have it at that moment. The network layer keeps that list.
- **State**: once a second the health of every branch that differs by more than 1 from what was told, at
  most 11 per look; the rest waits for the next one.
- Every event ends with the timer of the power use.
- A room can get another flora in the place of a dead one; each has a number of its own, so the old one is
  told to be gone first.
- **A client** decides nothing: it plays growth, pulse, damage particles and the drain of power, and takes
  branches, claims and deaths from the server. Its own shots and flames show particles and hurt nothing. It
  does not start a flora from spores.

Differences from the original: a root that goes is told like any branch (the original forgets it, its
clients then show a root without a flora). Our client looks a parent up by its id and not by its place,
which cannot go wrong if a removed branch was missed. A new branch has its greatest health; the original
leaves it at 100, which shows a branch with a maximum of 50 as unhurt for longer.

### 2. The level

- **Destructible walls**: as before (event 0). A client's own hits make splinters and sound only.
- **Moving walls** (event 1): every 5 s all walls that are not static, with place and phase. A client moves
  them by itself with the same rules; it takes the phase, and the place only if it is further off than
  √0.5 m, so that nothing jumps.
- **Level objects**: an object is told when it was hurt or when a trigger with `networksyncing` has changed
  its fluctuation or was entered or left; not more often than every 0.5 s. A client does not run the timers and
  the fluctuation of such triggers. Everything else of a trigger (its force, status effects, camera shake)
  runs on both sides. A client's hits on an object do nothing until the server says so.

### 3. Layers of submarines

When something switches a layer on a server (an event action, a status effect), the simulation notes it
and all clients are told the layer and its new state. A client switches it the same way.

## Characters

Bodies: `net-entity-events.md` §5.1. Found by `people_watch.rs`; an attack is noted by the simulation.

| Event | When | A client |
|---|---|---|
| SetAttackTarget | a creature begins an attack: at once if limb, target or the target's limb are new, else every 0.5 s | lunges at the target with that limb until the attack's time is over |
| ExecuteAttack | the attack hits: every 0.5 s for each limb | strikes without hurting: sound, particles; health comes with the target's Status |
| LatchOntoTarget | it takes hold of something else, or lets go | hangs on at the told place, on the told body, or on the level wall it finds behind it |
| ObjectiveManagerState | the bot's objective, its option or its item changes | shows it (crew list, order icons) and decides nothing with it |
| AddToCrew, RemoveFromCrew | somebody living joins or leaves | the crew list; the listed items change their owner (and with it whether taking them is stealing) |
| UpdatePermanentStats | the values of a stat change: all values of that stat | they replace the old ones of that stat |

- An attack that is older than 2 s when it would be sent (somebody who joins) is not told.
- The wire has the attacker's own place; Abyssal writes it and does not use it: the target's place is known.
- Which cell of the level a creature hangs on to has a number of the original's that is not known here: it is
  told as −1. An original client then does not hold it to the wall and shows it where the position updates
  put it (UNVERIFIED).
- Clients take a **living human of team 1** into the crew by themselves when it appears. The server only
  tells what differs from that. Belongings: everything it carries, also what is inside of that.

Not told and not used, because the simulation has no place for it: **money** (there are no wallets of
players) and the **campaign interaction** of a character (campaign code).

## Circuit boxes

Wire: `net-entity-events.md` §9.4; rules of the box: `circuit-box.md`.

- **A client** that edits a box checks what it can see for itself (locked, a free place, the wire fits),
  asks, and changes nothing. The box changes when the server's word comes.
- **A server** checks access and tools, carries the wish out with the rules of a single player's box, and
  finds the difference itself: components, wires, labels, nodes and names against what it told last
  (`box_watch.rs`). Order: wires gone, components gone, new components, moved nodes (all that moved by the
  same amount together), new wires, labels gone, new labels, label sizes and texts, names of pins.
- **Steps are only for those who heard the ones before**: a node is moved *by* an amount. Somebody who
  joins is therefore not told the old steps. As soon as somebody has caught up with the events of the
  round, all boxes that are not as the round began are told whole (operation 15), with the selection. A box
  that comes into the world with something in it is told whole as well.
- **Selection.** What a player selects is asked for as two messages (nodes, wires), each "instead of the old
  ones". What somebody else has selected already stays theirs. The server tells the whole selection when it
  changes. Whoever leaves the box, dies or goes away loses their selection. The interface shows what others
  have selected in their colour (`circuit-box.md` §8.9), and it cannot be selected or grabbed. In single
  player nobody is told.
- A client applies "everything" by clearing the box first. A component or wire whose item is not known is
  kept without it and connected as soon as it can be.

Left out: the cursors of others and the error texts of the server; they have a packet header of their own
and are no entity events.

## Test plan (scenes)

`tests/map_bridge.rs`, `tests/people_bridge.rs`, `tests/circuit_box_bridge.rs`, `tests/items_bridge.rs`,
`tests/properties_bridge.rs` with a server and a client
simulation side by side, joined by the real event queue (`tests/stage`): growth, damage, claims and death
of a flora and somebody who joins later; the place of a parent after a branch was lost; a level object's
health and timer; a crystal that breaks; a layer; a bite, a latch, an objective, crew and belongings, stats;
a circuit box built by a client through the server, refused wishes, selections, somebody who joins later; the
lines of a new terminal, an item in the place of another, catalogs and plans; the channel of a radio from one
client to the other, properties of items out of reach or that nobody may change, windows, tags.

## UNVERIFIED

- How an original client shows a creature that hangs on a level wall with cell −1: host with Abyssal, let a
  leech or a husk hang on a wall, watch with an original client.
- How often an original server tells engine force and pump flow in a long round with circuits: record one
  with `xtask net-relay` and count with `net-round`.
- The level cell a projectile sticks to: its number in the original's list is not known here; it is told as
  "unknown" (a reader then leaves the projectile where it is). Check: shoot a harpoon at the level wall
  with an original client watching.
