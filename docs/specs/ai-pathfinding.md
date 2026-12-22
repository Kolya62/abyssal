# AI navigation: waypoints, path finder and steering (behaviour spec)

Target game version: 1.15.40.0 (reference commit 0ff1b79).

Scope: how AI characters get from A to B. The **waypoint graph** (waypoints and spawn
points from `.sub` files, their run-time state: hull, stairs, ladder, gap and door,
traversability, obstructed connections, docking links; level and outpost waypoints as
far as the path finder needs them), the **path finder** (graph per character, start and
end node choice, costs and penalties per character, the search, failure), the
**steering path** (progress and skipping), the **outdoor steering manager** (seek,
wander, obstacle avoidance by ray casts, the steering accumulator), the **indoor
steering manager** (when paths are planned and replaced, following a path on foot, on
ladders, on stairs, swimming, dropping, door handling with buttons and ID cards,
wandering inside a room), steering outside a submarine (monsters, bots), the navigation
contract that the go-to objective relies on, and how path failure is reported. The
go-to objective itself (`AIObjectiveGoTo`: when it completes, diving gear, scooters,
following) belongs to `ai-human.md`; monster decisions to `ai-enemy.md`; controller-level
choices (which steering manager is current, gap steering, escape) to `ai-core.md`.
Editor waypoint generation is a hook; level generation of outdoor waypoints is a hook.

Written in our own words; no code copied. "Derived" = follows from reading the reference
source; nothing here has been traced in the running game yet (UNVERIFIED section).

Related specs: `submarine-format.md` (§2.1 coordinates, §3.6 `WayPoint`, §6.1 links,
§6.5 layers), `physics.md` (§6.5 world vs hidden coordinates, collision categories),
`ragdoll.md` (§6 floor and stairs, collider bottom, `ColliderHeightFromFloor`),
`animation.md` (§10 climbing, walking and swimming speeds, movement limits),
`interaction.md` (§3 predicates and reach, §6 `TryInteract`, §8 ladders, §9 controllers),
`doors.md` (§3 gap, §4 opening, §5 access, §14 AI hooks), `hull-water.md` (water
surface, flow target hull), `fire.md` (fire source size), `engine-steering.md` (§9.6
submarine autopilot path), `ai-core.md` (§3.5 path queries, §3.6 steering manager choice,
§3.7 gap steering, §3.8 escape, §5 intervals), `ai-enemy.md`, `ai-human.md`,
`ai-objectives.md`, `random.md`.

Path abbreviations: `S/` = `Barotrauma/BarotraumaShared/SharedSource/`,
`C/` = `Barotrauma/BarotraumaClient/ClientSource/`,
`V/` = `Barotrauma/BarotraumaServer/ServerSource/`.

## Sources

Reference source (paths relative to the reference repo root):

- `S/Map/WayPoint.cs` (data, load/save, hull/stairs/links, traversability, gap state
  callback, editor generation, spawn point selection, disabling)
- `C/Map/WayPoint.cs` (editor drawing and editing only — nothing behavioural)
- `S/Characters/AI/PathFinder.cs` (path nodes, graph, start/end choice, search)
- `S/Characters/AI/SteeringPath.cs` (path object)
- `S/Characters/AI/SteeringManager.cs` (outdoor steering: seek, wander, avoid, update)
- `S/Characters/AI/IndoorsSteeringManager.cs` (path planning and following, doors,
  penalties, indoor wander)
- `S/Characters/AI/AIController.cs` (path queries, gap steering — see `ai-core.md`)
- `S/Characters/AI/HumanAIController.cs` (outdoor obstacle checks, level waypoints,
  platforms, crouching, movement post-processing)
- `S/Characters/AI/EnemyAIController.cs` (ladders/platforms handling, steering calls,
  level-return steering — hooks)
- `S/Characters/AI/Objectives/AIObjectiveGoTo.cs` (navigation calls and node filters)
- `S/Map/Gap.cs` (open setter informing waypoints, `CanFitThrough`, room-to-room)
- `S/Map/Submarine.cs` (`PickBody`, `CheckVisibility`, `GetRelativeSimPosition`, outdoor
  nodes, obstructed waypoints)
- `S/Items/Components/DockingPort.cs` (waypoint links on docking/undocking, obstruction)
- `S/Items/Components/Door.cs` (`CanBeTraversed`, `IsFullyOpen`, `HasIntegratedButtons`,
  `HasAccess`, `BotsShouldKeepOpen`) — rules in `doors.md`
- `S/Items/Components/ItemComponent.cs` (`HasAccess` with ID cards)
- `S/Items/Components/SelectiveColliderComponent.cs` (blocking items on waypoints — hook)
- `S/Map/Levels/Level.cs`, `S/Map/Outposts/OutpostGenerator.cs`,
  `S/GameSession/GameSession.cs` (outdoor, tunnel, cave, ruin and outpost waypoints;
  obstruction at round start — hooks)
- `S/Physics/PhysicsBody.cs` (`GetSize`, `GetMaxExtent`, `GetLocalFront`)
- `Libraries/BarotraumaLibs/BarotraumaCore/Extensions/VectorExtensions.cs` (`Combine` =
  x + y)

Install data (read only): `Content/Submarines/Humpback.sub` (worked example, §12),
`Content/Items/Door/doors.xml`, `Content/Items/Ladder/ladder.xml`,
`Content/Characters/*/*.xml` (`pathfinderpriority`, `usepathfinding`, `canclimb`),
`Content/Characters/Human/Animations/HumanWalk.xml` (walk speed 1.7448974).

---

## 1. Units and frames

- **Display units** (px) for waypoint, hull, gap and item rectangles; **sim units** (m) =
  px ÷ 100 for physics, steering vectors and all path costs.
- Positions inside a submarine are **hidden-space** positions (`physics.md` §6.5); the
  sub's `Position` is the offset hidden → world, its **sim position** that offset in m.
  An entity's world position = its position + its sub's position.
- **Relative position** of a target for a character (`GetRelativeSimPosition`): the
  target's sim position expressed in the character's frame: character outside and target
  in sub S → + S.simpos; character in S and target outside → − S.simpos; both in
  different subs A (character) and B (target) → − (A.simpos − B.simpos); same frame →
  unchanged. All path-finder inputs use this "host frame" (the character's sub, or world
  when outside).

## 2. Waypoints

### 2.1 Data

Loading, ids, links and the spawn-type parse are `submarine-format.md` §3.6. Summary of
what navigation uses:
- **Kind**: spawn type `Path` = a **path node**; any other type (`Human`, `Enemy`,
  `Cargo`, `Corpse`, `Submarine`, `ExitPoint`; `Disabled` is a flag) = a **spawn point**.
  Only path nodes enter path finders (§3.1).
- **Position** = centre of the rectangle; loaded rectangles are 16 × 16 px from (`x`,
  `y`), so the position is (x + 8, y − 8). Waypoints created at run time are 6 × 6 px
  around their position; saving writes the rectangle corner, so a waypoint created by the
  editor at p reloads at p + (5, −5) px (derived).
- **Links** `linkedtoN` (other waypoints; both ends normally store the link), optional
  `ladders` (a ladder item), `gap` (a gap), `idcardtags`/`idcarddesc`/`job`/`tags`/
  `exitpointsize` (spawn points), `IsDisabled`, `Layer`.

### 2.2 Run-time state

| State | Rule |
|---|---|
| Current hull | The hull containing the waypoint's world position (hull lookup with the previous hull as a hint; hull spec). Found at construction (so a waypoint created before its hulls has none until refreshed), again in its map-loaded step (subs only), when the map-loaded pass refreshes all hulls, during outpost generation, and for docking: the two door waypoints and the sub's outdoor nodes (§2.8). Moving subs do not change it (sub-local). |
| Stairs | At map load (subs only): a ray from the waypoint 1.2 m straight down against the stairs category; the hit structure is the waypoint's stairs if it has a stair direction. |
| Ladder | The `Ladder` component of the item given by `ladders`. |
| Connected gap | The gap given by `gap`; **connected door** = that gap's door (if any). |
| In water | Outside any hull, or the hull's water surface is above the waypoint's y. |
| Open gaps | Set of fully open floor gaps under it (below). |
| Traversable | (no open gaps registered, or in water) and not disabled. |
| Obstructed connections | Set of linked waypoints whose connection is blocked (§2.8). |
| Blocking items | Items with a selective collider that block it (hook: monsters attack them, `ai-enemy.md`). |
| Disabled | Disabling (layer hidden by default, `IsDisabled`, events) adds the `Disabled` flag to the spawn type and removes the waypoint from the global list; enabling reverses both. |

**Resolving the ladder and gap links**: every waypoint that belongs to a submarine
resolves them in its map-loaded step, whether or not it has `linkedtoN` entries; the
link-initialisation pass also resolves them for waypoints with links. So inside subs the
links always resolve. Waypoints without a submarine (level-generated, outpost
modules before they are attached) skip the map-loaded step and resolve them only through
the link pass, i.e. only when they also have links (this is the quirk that
`submarine-format.md` §3.6 records; it does not apply to sub waypoints — finding).

**Floor gaps** (`Gap` open setter): when the open amount of a gap that has **no door**,
is a floor/ceiling gap (not horizontal) and links at least one hull **changes** across
full openness — rises to ≥ 1 from below, or falls below while it was ≥ 1 — every path
waypoint in the global list that is in one of the gap's hulls, whose x lies within the
gap's x range and whose y is at or above the gap's top is told the new state (added to
or removed from its open gaps). Gaps are created fully open by direct field write, so a
floor opening that is open from the start never informs anyone (quirk).

### 2.3 Links

`ConnectTo` adds the link in both directions (each side notifies its path finders,
§3.2); `RemoveConnectionTo` removes both directions. Loaded links are one-directional as
stored; the path graph symmetrises them (§3.1). Humpback: all 241 waypoints' links are
stored on both ends.

### 2.4 Conventions in vanilla subs (editor generation — hook)

Vanilla subs carry waypoints made by the editor's generator (`GenerateSubWaypoints`,
editor only, never at load), sometimes edited by hand. What the generated data looks
like (used to sanity-check fixtures):
- floor nodes 110 px above each hull's floor (half the hull height for low hulls), every
  100 px from 50 px inside each side, chained left to right; hulls lower than 100 px get
  none; platform nodes likewise;
- door/hatch nodes carrying the gap: horizontal gaps get one at the gap centre,
  110 px above the gap bottom, linked to the closest floor node on each side; hatches on
  ladders get one at the door's position on the ladder chain;
- ladder chains every 75 px from the bottom (or 110 px above the floor under the ladder)
  to 1 px under the top, each node carrying the ladder, linked to floor nodes within
  150 × 100 px on each side (hatches: to outside nodes within 500 × 1000 px); stacked
  ladders linked top-to-bottom within 25 × 50 px;
- stairs: two end nodes and a middle node, each finding its stairs;
- an **outside ring** around the hull area (100 px spacing, pulled toward the hull walls,
  further from the tail at the engine side), linked as a loop, plus exit links from
  outer doors and hatches.

This list is a summary. The full generator (every pass and constant) is
`sub-editor/04-hulls-gaps-waypoints.md` §8; details the summary leaves out:
- a hull gets floor nodes only when one of five downward floor rays (centre and ±0.2,
  ±0.4 of the width) hits a wall or platform; hulls narrower than 150 px get a single
  centred node;
- floor nodes standing over stairs are removed (they would become stair points); stair
  end nodes sit at top + 32 / bottom + 100 depending on the stair direction;
- the ladder start height is 110 px above the **centre** of the ground body found under
  the ladder, not above the ray hit point;
- horizontal gap nodes link within a (150, 70) window for room-to-room gaps of non-ruins
  and (1000, 1000) otherwise; vertical gap nodes exist only for outer openings at least
  50 px wide;
- ruins and outpost modules get **no** outside ring; ring nodes are pulled 1–3 m off the
  walls (subs tagged `Shuttle`: always 1 m).
(Applied 2026-12-21 from the sub editor findings.)

Humpback (241 waypoints): 227 path nodes (99 outside the hulls — the ring), 13 `Human`
spawn points with jobs and ID card tags, 1 `Cargo`; 16 ladder nodes on 5 ladders; 13 gap
nodes (8 doors, 5 hatches; the 5 hatch nodes also carry their ladder); degrees: 192 nodes
with 2 links, 26 with 3, 8 with 1, 1 with 4.

### 2.5 Spawn points (summary; spawning belongs to the game-session spec)

- **Random** of a type (`GetRandom`): among enabled waypoints of exactly that spawn type,
  in the given sub (unless ignored), with the tag and job when asked; unsynced stream by
  default, synced when asked (`ai-core.md` §6).
- **Crew in a sub**: the sub's waypoints (or a forced outpost module's) are **shuffled
  with the unsynced stream**; each crew member first takes an unassigned `Human` point
  with its job; the rest take any `Human` point with their job (shared), else a random
  job-less `Human` point (**synced** stream), else a random `Human` point of the sub
  (synced); none at all → the first waypoint in the list (warning).
- **Crew in an outpost**: `Human` points of the start outpost in hulls with ≤ 50 %
  water — airlock-tagged module or point first, then the first module's points, then
  untagged points; PvP uses `deathmatch<team>` tags. Per crew member: a job point, else a
  job-less point, else any (unsynced).

### 2.6 Saving

Waypoints round-trip through the sub file (`submarine-format.md`): `ID`, rectangle
corner, `spawn`, `IsDisabled`, `Layer`, `exitpointsize` (exit points only), the ID card
fields, `tags`, `job`, `gap`, `ladders`, and `linkedtoN` for linked entities that are
saved, not removed and in a sub of the same type.

### 2.7 Level, cave, ruin and outpost waypoints (hook to level generation)

Level generation creates waypoints **without a submarine**: the tunnel chains (main path
and side paths, each node knowing its tunnel), extra nodes on shared cell edges, nodes
between parent and child tunnels, cave and ruin path nodes (knowing their cave / ruin),
outpost/ruin entrance nodes linked to the entrance gap nodes, and `Enemy` spawn points at
positions of interest. Outpost generation adds and relinks nodes between modules (hook).
What the path finder needs from them: position (world), links, tunnel (main path vs
side), cave/ruin membership, obstructed connections (tunnel links blocked by a sub or
outpost are marked at generation), and the cave blocking rule (§3.3). Their spawn type is
`Path` unless stated.

### 2.8 Docking and obstruction

- **Docking**: when two docking ports dock and both have doors, the waypoint whose gap is
  each door's gap is found (first in the global list), their hulls are refreshed, and the
  two are linked (both ways). Undocking removes that link (both ways, notifying path
  finders).
- **Outdoor nodes of a sub**: the sub's path nodes that are outside its hulls (lazily
  collected; their hulls refreshed when docking or undocking).
- **Temporary obstruction by another sub**: once a docking finishes (docking state ≥
  0.99), the port's sub checks every connection of its outdoor nodes against each sub
  connected to it: skipped if already obstructed or the connected node is a ladder node;
  obstructed if the node now lies inside a hull of another sub, or a ray between the two
  nodes (in the other sub's frame, starting inside fixtures allowed) hits a non-platform
  wall or a wall-category item (doors). Both directions are marked and remembered per
  other sub. Undocking clears **all** obstructed connections of the remembered nodes
  (including ones set by the level check below — quirk).
- **Permanent obstruction by the level**: at round start every outpost, beacon station
  and wreck checks its outdoor nodes' connections against level geometry (ray against
  the level category) and marks hits.
- Obstructed connections are never traversed (§4.6) and a node whose every link is
  obstructed cannot be a start or end node (§4.5).

## 3. The path graph

### 3.1 Construction

A path finder is created with a list of waypoints and a "for a character" flag:
- **Character path finders**: one per indoor steering manager, i.e. per AI character,
  built when the controller is constructed from **all path nodes in the global list at
  that moment** (spawn points and disabled waypoints excluded) — sub, outpost, ruin, cave
  and level nodes alike.
- **Submarine path finder** (autopilot, `engine-steering.md` §9.6): only nodes without a
  sub, or outside nodes of subs whose body is static (outposts).

Nodes are created in list order, one per waypoint id (a duplicate id is skipped). For
each node, in node order, each linked waypoint that has a node is connected both ways
(no duplicates); connection order is therefore "node order, then link order" and
matters only for ties (§4.6). Nodes without any connection (orphans) are dropped. The
path finder subscribes to link changes of every waypoint it was given.

### 3.2 Link changes at run time

When a waypoint's links change (docking, outpost generation; ignored while a sub is
unloading): its node drops connections to waypoints it no longer links, and for each new
linked waypoint adds a connection — creating a node for a waypoint the path finder did
not have yet (with a connection back, and subscribing to it). Nodes of removed waypoints
are not removed (they keep their last links).

### 3.3 Blocked cave nodes

A node is **blocked** when its waypoint has no sub, belongs to a cave tunnel, and either
lies inside a hull of some sub, or lies inside a destructible level wall that is not
destroyed. The result is cached and the cache cleared at the start of every search.
Blocked nodes are invalid (§4.8).

## 4. Finding a path

### 4.1 Inputs

Start and end positions (sim units, host frame §1), host sub (the character's sub, none
outside), minimum gap size (px), optional start-node, end-node and node filters, a
"check visibility" flag (end nodes; default on), an extra outside-node penalty, the
character's current stairs, the current path, the start hull. Two path-finder flags set
by the caller (§7.1): **inside submarine** and **penalise outside nodes**.

### 4.2 Temporary positions

Every node gets a temporary position in the host frame: its sim position, − host sub
sim position for a node without sub when the host is a sub, − (host − node sub) for a
node in another sub, + node sub sim position for a sub node when there is no host. When
the request comes from a character outside (no host), sub nodes **outside** their hulls
count as outdoor nodes for the "inside" tests below.

Definitions used below: a node is **inside a submarine** if it belongs to a sub (and,
for a character outside, is in a hull); it is **in another sub** if its sub differs from
the host sub (and, for a character outside, it is in a hull).

### 4.3 Start node

1. Candidate order: all nodes in graph order; if a current path is given that is
   reachable and has a valid current index, the nodes of that path are moved to the
   front in **reverse path order** (the path's last node first), so a start on the
   existing path is preferred.
2. For each candidate, the **start cost** = |Δx| + |Δy| between the start position and
   the node, where, when the search is inside a submarine and the node's sub is not a
   ruin: if |Δy| > 1.65 m (1.5 × 110 px) and the node has neither ladder nor stairs,
   10 m is added to Δy; then if |Δy| > 1.65 m it is multiplied by 10. The cost is × 10
   for a node in another sub and × 10 for an outdoor node when outdoor nodes are
   penalised.
3. A candidate with start cost > 100 m (inside) or > 800 m (outside) is skipped.
4. **Shortcut**: the first candidate with start cost < 2 m (2 × the 100 px default reach)
   that is a valid start node (§4.5), is inside a submarine exactly when the search is,
   and is in the start hull (when one is given — linked hulls do not count) becomes the
   provisional start; its value = start cost + **end bias** (|Δx| + |Δy| to the end
   position) ÷ 100. Every node within two connections of it (its neighbours and their
   neighbours, the candidate itself included) that is a valid start node is evaluated
   the same way (start cost + end bias, without the skip of step 3 and without the
   inside/hull tests); the lowest value wins (strictly lower replaces). The search for
   the start ends here.
5. Otherwise the candidate's value (start cost + end bias) is inserted into a sorted
   list (before the first entry with an equal or larger value, so later equal entries
   come first).
6. Without a shortcut, the first valid start node of the sorted list is the start.
7. None → the result is an **unreachable** path.

### 4.4 End node

1. For each node in graph order: value = squared distance (m²) from the end position;
   when the search is inside a submarine: × 10 for outdoor nodes when outdoor nodes are
   penalised and × 10 for nodes with a door ("don't stop in a doorway"); × 10 for nodes
   in another sub.
2. Skip values > 100² (inside) or > 800² (outside).
3. **Shortcut**: the first node with value < 1 m² that is a valid end node and is inside
   a submarine exactly when the search is ends the search.
4. Otherwise the values are sorted (same insertion rule) and the first valid end node
   wins; none → unreachable path.

### 4.5 Valid start and end nodes

A node is valid when: its waypoint is not disabled; it passes the node filter and the
start or end filter; the single-node penalty (§4.8) is not "impassable"; at least one of
its linked waypoints is not in its obstructed set; its gap (if any) is wider than the
minimum gap size (`CanFitThrough`: gap size > width, size = height of a wall gap or width
of a floor gap); and, when a visibility check applies, a ray from the start (or end)
position to the node's temporary position hits nothing that blocks: the ray uses the
wall, level and stairs categories (platforms are ignored by the ray); a hit on a sub's
outer body, a non-platform structure, a level cell or an item whose fixture is a wall
(a closed door) makes the node invalid; a hit on **stairs** makes it invalid when the
character currently stands on stairs and valid otherwise (other checks after the ray are
then skipped — it is the last check anyway).

The visibility check applies to start nodes for character path finders, and to end nodes
for character path finders when the caller asks for it. The end-node check ignores the
current stairs.

### 4.6 The search

A best-first search with the usual open/closed bookkeeping over all nodes (every node
reset: no parent, G = H = F = 0, unvisited):
1. Start = end → a path with that single node.
2. Mark the start open. Repeat:
   1. Among open nodes that pass the node filter and whose gap fits the minimum gap
      size, take the one with the lowest F; on equal F the **later** node in graph order
      wins (the comparison only skips nodes with a strictly larger F). Open nodes that
      fail the filter stay open but are never expanded.
   2. None, or the end node → stop.
   3. Close it. For each connection in connection order, compute the step cost
      **G(current) + |temp(current) − temp(next)| + penalty**, where the penalty is
      impassable (∞) if the connection is obstructed, the character penalty of §4.8 (∞
      when it says impassable), plus the extra **outside penalty** when the current node
      is outside any hull. Then:
      - unvisited next node: H := |temp(next) − temp(end)| (computed once); a finite cost
        opens it with G := cost, F := G + H, parent := current; an infinite cost marks it
        "rejected" with G := ∞ (it can still be opened later by a cheaper connection,
        e.g. reachable from above but not from below);
      - open or rejected node: replaced (G, F, parent, state open) when the cost is
        strictly lower than its G;
      - closed node: ignored.
3. If the end was never discovered or has no parent → **unreachable** path. (An end node
   that was opened but never expanded — e.g. it fails the node filter — still yields a
   path.)
4. Otherwise the path is the parent chain from the end back to the start, reversed. The
   path's **cost** = the sum of F over its nodes except the start (used only to compare
   paths, §7.1). A chain longer than the node count → unreachable (safety).

The outside penalty passed by a character's manager = the caller's extra penalty + 100
when outdoor nodes are penalised (§7.1). The submarine path finder uses its own penalty
function (`engine-steering.md` §9.6) and no visibility checks.

### 4.7 Result

A **steering path**: the node list (none for an unreachable path), the unreachable flag,
the cost, "has outdoor nodes" (any node outside hulls). See §5.

### 4.8 Character penalties

**Single node** (used for start/end validity and for the node being stepped into):
- Not traversable (§2.2) → impassable. Blocked cave node (§3.3) → impassable.
- A node whose gap is less than 0.9 open:
  - no door on the gap → penalty 100;
  - with a door → impassable unless the character **can access the door** (§7.3) where
    only buttons count that are within (button interact distance + the character's
    longest collider side) px of the door, are visible from the door, and are on the
    character's current side of the door (by the sign of the horizontal offset for a
    wall door, vertical for a hatch) — a button on the other side counts only when a
    motion sensor wired directly to the door would trigger for this character. Doors
    with integrated buttons do not use buttons (§7.3). Accessible → penalty 0.
- Otherwise 0.

**Step** from node a to node b (both must be in the graph):
1. Start with the single-node penalty of b (impassable → impassable).
2. b's position is taken in a's frame when they are in different subs.
3. **Climb test**: the rise = y(b) − y(a). Climbing is needed when the rise is more than
   0.6 m (0.8 × the 75 px ladder spacing) and more than the horizontal distance, neither
   node is on stairs, b's hull exists with its water surface below b, and a is not in
   water. Then the ladder of b (else of a) must exist, the character must be able to
   climb (`canclimb` and can interact, `character-params.md`), and the ladder item must
   be interactable by the character; otherwise impassable. (Going down never needs a
   ladder; swimming up never does.)
4. **Hull of a** (if a is in a hull):
   - + 10 × the horizontal size of every fire source in it (`fire.md`);
   - if the character needs air: + 500 when the water depth (volume ÷ hull width) >
     100 px and the character has no diving suit (`ai-human.md`) and its low-oxygen
     resistance < 1; + 1000 when its pressure protection < 10 and the hull is over-full
     (volume of water > hull volume);
   - + 10 × |Δy| (m) when b is above the water surface and neither node has a ladder or
     stairs (vertical moves without a ladder are expensive).
5. The penalty is in metres of path cost.

## 5. Steering path

A path holds its node list and a **current index** (starts at 0):
- **current node** = node at the index (none outside the list), **next node** = index +
  1, **previous node** = index − 1.
- **at end node**: index ≥ count − 1. **Finished**: index ≥ count. An empty path is
  finished at once.
- **Skip to next** increments the index; **skip to node i** sets it.
- **Progress helper** (used by the submarine autopilot): if the current node is within a
  given distance (default 0.1) of a position, advance once; returns the current node.
- **Total length** = sum of world distances between consecutive nodes (cached on first
  use; ∞ for unreachable). **Length from i to j** = sum of the segment lengths from i to
  j.
- Adding a node outside any hull sets "has outdoor nodes". Unreachable paths report
  infinite length.

## 6. Outdoor steering manager

### 6.1 The accumulator

A steering manager keeps a **steering vector** (sim units/s) that persists **between
ticks**. Behaviours add to it:
- **Seek(target, weight)**: + weight × the unit vector from the host's sim position to
  the target; nothing when closer than √0.00001 m. Remembers that unit vector as the
  **last seek direction**. (The indoor manager replaces this with path following, §7.)
- **Wander(weight, avoid leaving the level)** (§6.3).
- **Avoid(dt, look-ahead, weight)** (§6.4).
- **Manual(velocity)**: + the vector if finite.
- **Reset** sets it to zero; reset-x / reset-y zero one component.

### 6.2 Update (once per AI decision, with the current speed)

1. A zero or non-finite steering → the host's steering (target movement) := 0, the
   accumulator := 0, stop.
2. If its length exceeds the speed: it is rescaled **in place** to length |speed|.
3. If the character has an affliction of type `invertcontrols`, the accumulator is
   negated in place (so it flips sign every update while the affliction lasts — quirk).
4. Host steering := the accumulator.

Speed: human — the current walk or run speed (`animation.md`; human walk 1.7449 m/s);
enemy — max(current speed, 1). This clamp is the **first** of two: the controller then
passes the host steering through the character's movement limits (§7.5 step 4,
`animation.md` §4.2), which **multiply** it by the current speed and clamp the length
again (worked numbers in `animation.md` §4.1). Implementing only this clamp makes weak
steering too slow (L instead of L × speed) and caps a steering between 1 and the speed
at L instead of the full speed. The accumulator thus behaves like a saturating
integrator: a weight-1 seek reverses a full walking steering in two to three ticks,
weight-10 seeks dominate at once.

### 6.3 Wander

1. Circle centre = the host's current steering (target movement), or straight up when it
   is zero, normalised and × 2.5.
2. Displacement = (cos a, sin a) × 0.3 for the wander angle a (initial U(0, 2π) at
   construction; unsynced).
3. a += U(0, 1) × 1.5 − 0.75 (unsynced).
4. New = centre + displacement. When avoiding the level edges and a level is loaded:
   left of x = −5000 px → + ((−5000 − x) × weight ÷ 5000) to x; right of (level width −
   5000) → − ((x − (width − 5000)) × weight ÷ 5000).
5. If |new + host steering| > weight, new := unit(new) × weight. Return new.

### 6.4 Obstacle avoidance

1. Nothing when the accumulator or the host's steering is zero.
2. Ray casts at most every 0.5 s of game time (the last cast time is stored as a 32-bit
   float): reset the "hit" flag; if a last seek direction exists, cast in that direction
   for the full look-ahead and in the host's current heading for half of it (result × 2)
   and sum the two avoidance directions; otherwise cast only in the heading for the full
   look-ahead.
3. **One cast** (direction d, length L): a visibility ray (`CheckVisibility`: level,
   wall and repairable-wall fixtures; sensors, sub bodies' hull fixtures, platforms,
   stairs, disabled wall sections, vines and ruin room sensors ignored) from the host to
   host + d × L. If nothing is hit and the character is in water, two more rays offset
   ±0.5 m sideways (perpendicular to the heading) — the second only if the first is
   clear. On a hit at point P with normal n: remember P; left = (n.y, −n.x), right =
   (−n.y, n.x); choose left when d · left > (current avoid direction) · right, else
   right (asymmetric comparison — reproduce); direction = chosen + 0.5 n, rotated by
   U(−0.2, 0.2) rad (unsynced). No hit → zero.
4. If the last cast hit nothing: when the current avoid direction is shorter than 0.01,
   zero it and add nothing; else shorten it by 0.25 × dt along itself.
   If it hit: when the summed desired direction is shorter than 0.01 add nothing;
   else the avoid direction := lerp(avoid, desired, 2.5 × dt).
5. Strength = clamp(1 − |P − host| ÷ (1.25 × look-ahead), 0, 1), with P the **last**
   hit point (stale between casts).
6. Clear the last seek direction (the next seek sets it again). Add avoid direction ×
   weight × strength.

## 7. Indoor steering manager (path following)

The indoor manager is a steering manager with a path finder (§3.1), a **can open doors**
flag (humans: yes; monsters: `<ai canopendoors>`), a **can break doors** flag (monsters
that may attack doors), the current path, the **target position** the path was planned
for, a **path dirty** flag, and timers: path timer (initial U(0, 1)), door check timer,
wander ray timer, button press timer. Its update first does the outdoor update (§6.2)
and then decrements the door check, wander ray and path timers by a fixed 1/60 s; the
button timer is zeroed when there is no remembered door, it should be closed, or it is
fully open, otherwise decremented by 1/60.

Indoor **seek** (`SteeringSeek`, also what a plain seek on this manager does) = plan if
needed (§7.1), then add weight × unit(GetDiffAndAdvance()) (§7.2; nothing when zero).
**Simple seek** bypasses the path (outdoor seek). **Set path** installs a path for a
target position (path timer := min(timer, 1), not dirty); **reset path** drops the path
(dirty).

### 7.1 Planning and re-planning

Each seek call:
1. **Needs a new path** when there is no path, it is unreachable, finished, at its end
   node, or has no current node. Also, when none of those holds, the character is in a
   sub and its `pathfinderpriority` > 0.5: when the target moved more than 1 m from the
   planned target position.
2. Plan when a new path is needed **or** the path timer < −1 s:
   1. Mark the path dirty.
   2. If not needed yet but there is a current node: in a sub, when the current node has
      neither ladder nor door and the sum x + y of the character's target movement is
      zero (the "not moving" test uses the component sum — quirk), a new path is needed;
      outside a sub, when the current node is in a hull and the character is more than
      200 px from it, a new path is needed.
   3. Only when the path timer < 0 (otherwise the old path is still followed, dirty):
      1. **Skip ahead when swimming outside** (character in water, no sub; path
         reachable, unfinished, current index before the last node): unless the path's
         last node is in a sub and the character is within (half the larger side of that
         sub's borders + 500) px of its centre: path distance := distance to the current
         node + remaining path length; for i from the last node down to current + 2: if
         the direct distance to node i is larger than the path distance, or the node is
         not visible to the character (`interaction.md` §3), or either shoulder ray
         (±0.5 m beside the straight line, in the character's frame) is blocked, subtract
         the segment (i − 1, i) from the path distance and continue; else skip to node i
         and stop.
      2. Target position := target. Inside-submarine flag := in a sub that is not a
         ruin; penalise-outdoor flag := in a sub and not protected from pressure.
      3. Find a path (§4) from the host position to the target with the caller's filters,
         the minimum gap size, the visibility flag, the outside penalty, the current
         stairs, the **current path** and the current hull.
      4. **Accept** the new path when a new path was needed. Otherwise, with an old path
         that has a current node and a new non-empty reachable path:
         - identical (same length and same nodes except possibly the last) → keep old;
         - else, when not climbing: accept if new cost < old cost × lerp(0.95, 0, t) with
           t = current index ÷ (count − 1) (the further along, the less willing to
           switch); if not, and the character is in a sub: accept when the old current
           node is more than 3 × as far as the new first node (e.g. after a fall);
         - finally, if still keeping the old path but the character cannot see its
           current node: accept.
      5. On accepting while an old path exists: run the door check (§7.3) on the **old**
         path first (closes doors behind), then replace it.
      6. Path timer := lerp(3, 1, `pathfinderpriority`) × U(1, 1.2) (unsynced); not
         dirty.

Consequences: with priority 1 a valid path is re-planned about every 2.0–2.2 s (timer
expiry plus the extra second); a path that becomes invalid is replaced as soon as the
timer is below 0; a needed path waits for the timer (up to 1.2 s after the previous
plan). A newly accepted unreachable path replaces a valid one only when a new path was
needed.

### 7.2 Following the path (GetDiffAndAdvance)

Returns the vector (sim) toward the current node after possibly advancing; the seek
normalises it.

1. No path or unreachable → zero.
2. **Finished**: return target position − host position (with the host position shifted
   by − (sub sim position of the path's last node) when the character is outside and
   that node is in a sub — this mixes frames when the target was given in world space;
   reproduce as is).
3. Door check timer := min(timer, door check time: with a non-zero accumulator 0.1 s
   when the character moves fast (`animation.md`) else 0.3 s; with a zero accumulator
   ∞). If both hands are usable and the timer ≤ 0:
   run the door check (§7.3) and remember that it ran.
4. **Waiting for a door**: while the button timer > 0 and the remembered door should be
   open and is not fully open: reset the accumulator and return zero (stand still).
5. Let diff = current node world position − character world position; horizontal and
   vertical distances = |diff.x|, |diff.y|; diving = in water with the head in water;
   current ladder / next ladder = the ladder of the current / next node if its item is
   interactable by the character; ladders = current else next; collider size (px; for
   monsters using a fish grounded animation the stand angle rotates it to get the
   height).
6. **Use ladders** = can climb and ladders exist, then cleared when: climbing and
   (|diff.x| − collider width) > |diff.y| (the node is more sideways than up/down); or
   not climbing, a next node exists without a ladder and it is more sideways than
   vertical from the character; or diving and the accumulator's y < 1 (underwater,
   ladders are only used to go up).
7. Climbing but not using ladders: keep climbing when at the end node and a ladder
   exists (do not let go at the end of a path); otherwise stop climbing.
8. Using ladders and the ladder is not the selected secondary item: if the character can
   interact with it, interact (forced select — grabs it, `interaction.md` §8.2); else, if
   the previous node has a different ladder that is not selected, is interactable, and
   is within 5 px horizontally, interact with that one (stay on stacked ladders).
9. **Climbing and using ladders**:
   - on the node before the ladder (no current ladder) while already holding the next
     node's ladder → advance;
   - else: margin = collider width; when both current and next nodes are ladder nodes,
     diff.x := 0 (climb straight); when the vertical distance < 1.25 × half the collider
     height:
     - a next node on a **different** ladder that can be grabbed → grab it and advance
       on success (changing ladders, e.g. between docked subs);
     - "above the floor": going down → the collider centre is above the floor height;
       going up → the height from floor > −0.1 m; if above the floor: vertical distance
       < margin → advance; else when not at the end node and the next node is not on a
       ladder or its ladder is more than the margin away horizontally → stop climbing;
   - else (farther than that) with a current ladder and a next node: if the current
     node and the next node are on opposite vertical sides of the character → advance
     (go directly to the one in the travel direction); or if both are on the same ladder,
     the current node is below and the next one is above the current node → advance.
10. **Swimming** (in water, not climbing): if the current node has no door or the door
    can be traversed: target distance = max(half the larger collider side × lerp(1, 5,
    clamp(speed ÷ 10, 0, 1)), 0.5) — mixed units in the original (collider size in px,
    0.5 floor, compared with px distances), so effectively ≥ half the collider side;
    distance = horizontal + vertical (vertical doubled when the node is in another hull)
    → advance when below the target distance.
11. **Walking** (not climbing, not in water):
    - collider bottom (converted into the node's sub frame if different); character
      height = max(collider height + `ColliderHeightFromFloor`, 1.6125 m); node **too
      high** = node y > bottom + height; **too low** = node y < bottom;
      speed factor = lerp(1, 10, clamp(|v.x| ÷ 5, 0, 1));
    - node not on stairs: "below enough" = the next node (else current) is lower than the
      character's centre − half the collider height. When below enough and the character
      **cannot climb**: drop through an open hatch under the character (a horizontal door
      at the current or next node that can be traversed and lies below) → advance; or,
      with a current ladder, a node not too low and no door → advance (fall). Otherwise,
      when the vertical distance < half the collider height, ignore the vertical part
      (diff.y := 0);
    - node on stairs whose next node is on other (or no) stairs: speed factor := 1; too
      low also when node y < bottom + 0.25 × `ColliderHeightFromFloor`; when standing on
      stairs and the next node is on stairs, diff := a unit x step that walks off the
      current stairs (right-rising stairs: +x if the next stairs are higher, else −x;
      left-rising: the opposite);
    - target distance = max(half the collider width × speed factor, 16.125 px (half of
      0.3225 m)); advance when the node is neither too high nor too low, horizontally
      closer than the target distance, its door (if any) can be traversed, and the
      current and next nodes are not both ladder nodes (ladder chains advance only in
      step 9).
12. Advancing runs the door check first (unless it already ran this call), increments the
    index and returns the **previous** diff (toward the node just passed; zero if the
    path just finished) — the direction toward the new node is used from the next tick
    (quirk). Not advancing returns diff.

### 7.3 Doors

**Access to a door** (`CanAccessDoor`, optional button filter):
1. A traversable door (open or broken, not impassable) is accessible when no filter is
   given or the door is broken.
2. A closed door: not interactable by the character → no. If the door is not one the
   character should break (can break doors, not indestructible or invulnerable, and not
   in a sub of the character's team): stuck or jammed (welded) → no; can't open doors or
   both hands disabled → no.
3. Integrated buttons (`hasintegratedbuttons`): yes when open, when the character has
   access (`doors.md` §5: required `Picked` items, i.e. an ID card with the right tags;
   bots ignore items flagged to be ignored by AI), or when it should break it.
4. Otherwise: look at controllers wired to the door recursively (all connections; the
   intended "toggle/set_state only" filter is ignored by the recursive search), then, if
   none passed, controllers of items **linked** to the door. A button passes when the
   character has access to it and the filter accepts it. Open door or door to break →
   yes; buttons found → yes iff one passed; no buttons → the door's own access.

**Door check** (`CheckDoorsInPath`, runs per §7.2, on advancing, and on path
replacement):
1. Door check timer := door check time. Nothing more for characters that cannot open
   doors.
2. Up to 5 iterations i = 0…4 (looking at the current transition and back along the
   path):
   - **Single-node path, or a door at the next node** (checked first each iteration):
     the door is that node's door, it should be **open**; on i > 0 stop.
   - Otherwise: i = 0 → (current, next); i > 0 → (node at current − i, current); stop
     when the index is negative; continue when the first node has no door.
     - No second node (heading to the last node, which is at a door): open it when the
       node is outside a sub, or in a non-player sub, or the gap leads outside, or the
       gap is room-to-room and the node's hull is not a wet room.
     - Else (passing or passed a door): with dir = sign of the second node's offset from
       the door (horizontal for a wall door, vertical for a hatch), the door should stay
       open while (door − character) × dir > − size, size = the longest collider side
       (vertical; also horizontal when swimming) or the collider width (walking through
       a wall door) — i.e. until the character is a body length past it.
   - No door → stop the whole check.
   - `BotsShouldKeepOpen` → should be open.
   - If its state (open or broken) already matches → next iteration.
   - Closing: for a **human-AI** character only if it is a bot and the door's sub is on
     a friendly team, or its `<ai keepdoorsclosed>` is set; and outside airlocks
     (neither the door's hull nor the character's is a wet room) not while a friendly,
     conscious character is in one of the bot's visible hulls (don't slam doors in
     faces). Characters with an **enemy AI** that can open doors skip these tests and
     always close doors behind them; `keepdoorsclosed` is read only for human-AI
     characters (quirk).
   - Find the closest usable button with the access check's filter: a button on the
     far side relative to the second node is refused; distance² to the character × 0.1
     for buttons linked to the door; it must be within (interact distance + collider
     length) px and visible to the character.
   - Accessible: press when the button timer ≤ 0 or this is a different door or
     direction than the remembered one: doors with integrated buttons are interacted
     with directly (if the character can interact with the door), others through the
     closest button; success → remember (door, should be open), button timer := 1 s when
     opening, 0 when closing; failure → timer 0. Stop after a press attempt.
   - Not accessible but should be open → the **path becomes unreachable**; stop.

Waiting: after pressing to open, the bot stands still while the door is not fully open,
for at most 1 s (§7.2 step 4).

### 7.4 Other indoor helpers

- **Start node on the character's side**: a start filter used by go-to: while passing
  through a gap (in a sub but no current hull) any node; otherwise nodes inside hulls
  when the character is inside, outside when outside.
- **Ladder queries**: current/next node ladder (interactable only), "next ladder same as
  current".
- **Path has stairs**: any node on stairs.

### 7.5 Movement post-processing by the controllers

**Human AI** (after the objective acted):
1. The steering update runs only when nobody is dragging the bot or the bot wants to run
   (so a dragged walking bot is not steered).
2. Ignore platforms when the target movement points mostly downward (y < −0.5 and |y| >
   |x|); with the indoor manager and a current node below the collider bottom: ignore
   platforms iff the vertical distance from the character's centre to the node (m) < half
   the character's impact tolerance (no long drops).
3. Climbing with the next node on the same ladder: target movement := (0, sign(y)).
4. Not in water: target y clamped to [−1, 1]. Then the character's movement limits
   (`animation.md` §4.2: normalise in water, **× current speed**, clamp to the temporary
   limit, × speed multiplier) — a multiply followed by a clamp, not a clamp alone.
5. **Crouching**: every 1 s, a ray upward from the collider position shifted by
   clamp(target x, −1, 1) m, length = half the standing collider height + radius + 0.1 m
   (0.2 m while already crouching), against walls but not sub bodies: crouch while
   something is hit.

**Enemy AI** (at the start of its decision, from the previous tick's target movement):
the same platform rule (with the collider bottom converted into the node's sub frame);
additionally, a monster that cannot climb, heading down to a ladder node that is within
its collider's max extent horizontally, ragdolls for up to 1 s to drop through (at most
once per 5 s). Climbing on the same ladder → vertical movement only. At the end of its
decision: target movement := movement limits of the steering (length used as speed when
idle in water); inside a hull in water, the target movement is clamped to length 5.

### 7.6 Wander inside a room

Used by idle objectives (`ai-human.md`, `ai-enemy.md`). Parameters: wall avoid distance
(default 150 px), stay still in tight spaces (default yes). The hull is the one the legs
are in (right leg, else left leg, else the character's).
- Not in water and in a hull:
  - width < max(3 × avoid distance, 400) with "stay still" → reset (stand still);
  - otherwise, in a very small room (< 400 px) without "stay still": walk toward the
    closest fully open gap (by horizontal distance) whose vertical span contains the
    character (feet within 25 px below the gap bottom, centre not above its top) and
    that leads to another hull of the same sub at least 400 px wide (wander angle := 0);
    no such gap → reset and return;
  - otherwise distances to the hull's left and right edges, each replaced by the
    horizontal distance to the **position (origin) of a remembered body**: every 1 s
    10 m rays left and right remember the first wall or item-blocking body each hits
    (or none); the distances to the remembered bodies (or to the hull edges where none)
    are measured again on every update, so a step away from a wall ends as soon as the
    bot is clear (measuring once per second would keep it pushing for up to a second);
    both < avoid distance: if they differ by more than half the avoid distance step
    toward the wider side, else stand still (with "stay still"); one side close → step
    away with speed clamp((avoid − dist) ÷ avoid, 0.25, 1) (wander angle 0 going right,
    π going left); else wander.
- In water or outside: wander, plus avoidance (look-ahead = avoid distance, weight 5)
  in water.
- Not in water: zero the vertical steering (do not drop off platforms).

## 8. Steering outside a submarine

### 8.1 Monsters

Monsters normally use only the outdoor manager outside (`ai-core.md` §3.6): seek with
weights (typically 5–10), wander, avoidance with their look-ahead (`ai-core.md` §2.2)
and weights 1–30, chosen per state in `ai-enemy.md`. No waypoints are used outside,
except for monsters with `usepathfindingtogetinside` + `canopendoors` near their target's
sub (indoor manager with the sub's outside ring and doors). A monster outside the level's
allowed zone steers back with manual steering (10 × direction) plus avoidance (weight
15) for 5 × U(0.75, 1.25) s (`ai-enemy.md`).

### 8.2 Bots outside

Every decision while outside (`ai-human.md` for the decisions, `ai-core.md` §3.6 for
the manager choice):
- **Obstacle check** (timer 5 s; first check at once): take the target = the selected
  AI target's entity, else the last active go-to objective's target. If there is one and
  it is outside, or the bot is more than 2000 px from it: cast a ray from the bot to the
  target (into the target's sub frame, ignoring that sub's body) against level and wall
  categories: **blocked** when hit; **use level waypoints** when blocked by something
  that is not a sub, or by a ruin. If the current valid path uses the wrong kind of nodes
  (sub or ruin nodes while level waypoints should be used, or level nodes otherwise) the
  path is reset. If there is no such target but the bot has a valid path: timer := 1 s,
  and for each sub docked to the main sub (except the main sub) a ray from the bot toward
  the path's current node (in that sub's frame, length at most 5 × the collider's front
  extent) that hits anything (subs ignored) makes the path **unreachable** (the path
  finder does not know about other subs).
- Inside again: blocked and level-waypoint flags cleared.
- The go-to objective passes a node filter: inside and not allowed outside → nodes in
  hulls only; outside and not allowed outside → level nodes only when using level
  waypoints, else sub or ruin nodes.

### 8.3 Entering through holes (go-to contract)

While swimming outside (or following a character that crosses the hull boundary within
500 px), every 1 × U(0.1, 1.1) s the go-to looks for a **target gap**: fully open, in a
sub, wider than the bot's minimum gap size; when not following, it must have a flow
target hull and be in the target's sub; it must be ahead (non-negative dot product with
the direction to the target) and within 500 px; the closest wins; a visibility ray to it
(subs ignored) must be clear. With a target gap, the bot steers through it
(`ai-core.md` §3.7, no re-orientation, toward the flow hull's centre or the followed
target) plus avoidance (weight 1) instead of following the path. The search runs only
when the bot or the target is inside, and only while the bot has no valid path: the
intended "ruins only" exception tests whether a sub exists at all, so it is always true
when the search can run (quirk).

## 9. Navigation contract of the go-to objective

What `AIObjectiveGoTo` (owned by `ai-human.md`) expects from this spec:
- Target position := the target's position relative to the bot (§1).
- With the indoor manager current: indoor seek (weight 1) with the start filter of §7.4,
  the objective's end filter, the node filter of §8.2 combined with an extra filter, and
  visibility checks only when the target is an item or a character; outside without
  "use pathing outside": simple seek (weight 10) + avoidance (look-ahead 5 m, weight 15)
  in water. Inside the target hull with a finished path → reset (arrived).
- Outside with no usable path (none, dirty or unreachable): manual steering toward the
  target (+ avoidance weight 2 in water) or the scooter.
- With the outdoor manager current: seek (weight 10) + avoidance (weight 15) in water.
- **Waiting for a path**: while the indoor manager is current and the path is null or
  unreachable, the steering is reset and a 3 s timer runs; at expiry a one-shot go-to is
  abandoned (a repeating one keeps trying and the bot says it cannot reach); a valid path
  (finished allowed) restarts the timer. Unsafe or unreachable hulls on the path mark it
  unreachable (`ai-human.md`).
- A path that has outdoor nodes while the bot is inside and going outside is not allowed
  → abandon.

## 10. Reporting path failure

- The path finder returns an **unreachable** path (no nodes) when no start node, no end
  node, or no route exists (also the reconstruction safety). Debug builds log it.
- During following, a door that should be open but cannot be accessed marks the current
  path unreachable (§7.3); bots outside mark it unreachable when a docked sub blocks the
  way (§8.2); go-to marks it for unsafe hulls; escape marks the gap unreachable
  (`ai-core.md` §3.8).
- Readers: the path queries (`ai-core.md` §3.5); re-planning (§7.1, an unreachable path
  always needs a new one); go-to waiting and abandoning (§9); the human AI's unreachable
  hull list (cleared every 30 s, `ai-human.md`); monsters' door breaking and target
  switching (`ai-enemy.md`).

## 11. Constants

| Constant | Value | Where |
|---|---|---|
| Waypoint height above floor (generator) | 110 px | `WayPoint` |
| Ladder waypoint spacing | 75 px | `WayPoint` |
| Loaded waypoint rect | 16 × 16 px; run-time 6 × 6 | `WayPoint` |
| Stairs probe | 1.2 m down | `WayPoint` |
| Vertical start-cost threshold | 1.65 m; +10 m without ladder/stairs; × 10 | `PathFinder` |
| Start/end skip distance | 100 m inside / 800 m outside (end: squared) | `PathFinder` |
| Start shortcut | < 2 m; two-step neighbourhood; end bias ÷ 100 | `PathFinder` |
| End shortcut | < 1 m² | `PathFinder` |
| Other-sub / outdoor / door multipliers | × 10 each | `PathFinder` |
| Outdoor node penalty when penalised | + 100 m per step from an outdoor node | `IndoorsSteeringManager` |
| Gap without door, < 0.9 open | + 100 | `IndoorsSteeringManager` |
| Fire | + 10 × fire width (px) per fire in the hull | `IndoorsSteeringManager` |
| Deep water without suit | + 500 (depth > 100 px) | `IndoorsSteeringManager` |
| Over-full hull, pressure protection < 10 | + 1000 | `IndoorsSteeringManager` |
| Vertical move without ladder/stairs | + 10 × Δy (m) | `IndoorsSteeringManager` |
| Climb needed | rise > 0.6 m and > horizontal | `IndoorsSteeringManager` |
| Path timer | lerp(3, 1, priority) × U(1, 1.2) s; re-plan below −1 s | `IndoorsSteeringManager` |
| Target moved | > 1 m (priority > 0.5, in a sub) | `IndoorsSteeringManager` |
| Path switch | new cost < old × lerp(0.95, 0, progress); 3 × distance rule | `IndoorsSteeringManager` |
| Door check | 0.1 s fast / 0.3 s moving; button cooldown 1 s; 5 look-back steps | `IndoorsSteeringManager` |
| Walking reach | max(collider width ÷ 2 × lerp(1, 10, \|vx\| ÷ 5), 16.125 px) | `IndoorsSteeringManager` |
| Minimum character size | height 1.6125 m, width 0.3225 m | `IndoorsSteeringManager` |
| Swimming reach | half the larger collider side × lerp(1, 5, speed ÷ 10) | `IndoorsSteeringManager` |
| Ladder reach | 1.25 × half collider height; advance within collider width | `IndoorsSteeringManager` |
| Stacked ladder x tolerance | 5 px | `IndoorsSteeringManager` |
| Skip-ahead outside | sub half size + 500 px exclusion; shoulder ±0.5 m | `IndoorsSteeringManager` |
| Wander indoors | avoid 150 px, small room 400 px, rays 10 m every 1 s | `IndoorsSteeringManager` |
| Wander | circle 2.5 at 0.3, angle step ±0.75 rad, level margin 5000 px | `SteeringManager` |
| Avoidance | casts every 0.5 s, heading ray half length × 2, shoulders ±0.5 m, normal 0.5, jitter ±0.2 rad, decay 0.25/s, blend 2.5/s, strength range 1.25 × look-ahead | `SteeringManager` |
| Human outside | obstacle check 5 s / 1 s, 2000 px, 5 × front extent | `HumanAIController` |
| Crouch probe | every 1 s, +0.1 m (0.2 crouching) | `HumanAIController` |
| Monster drop | ragdoll ≤ 1 s, every 5 s | `EnemyAIController` |
| In-hull swim clamp (monsters) | 5 | `EnemyAIController` |
| Go-to | path wait 3 s, gap search 500 px every 1 × U(0.1, 1.1) s, avoidance 5 m | `AIObjectiveGoTo` |

## 12. Worked examples

### 12.1 Humpback: from the nav terminal down to the port ballast pump

Data from `Content/Submarines/Humpback.sub` (coordinates in sub px, y up; all positions
translate together, so the hidden offset is omitted). Hulls: command room 564
(x 464…1984, y −72…184), ballast tank 566 (x 1360…2096, y −328…−72, wet room). The nav
terminal 254 is centred at (1781, 58); the captain's spawn point 619 is at (1784, 32).
The ballast pump 404 is centred at (1705, −280) in hull 566. Between the two hulls:
hatch `hatchwbuttons` 392 (x 1376…1504, y −121…−72, closed, opening speed 3/s,
integrated buttons, optional ID card) on gap 397, and ladder 398 (x 1440…1451,
y −328…56).

Relevant path nodes (position, links):

| Node | Position | Hull | Ladder / gap | Links (graph order) |
|---|---|---|---|---|
| 792 | (1403, 33) | 564 | — | 791, 793, 913 |
| 793 | (1503, 33) | 564 | — | 792, 794, 913 |
| 794 | (1619, 33) | 564 | — | 793, 795 |
| 795 | (1719, 33) | 564 | — | 794, 796 |
| 796 | (1819, 33) | 564 | — | 795, 797 |
| 797 | (1919, 33) | 564 | — | 796, 798 |
| 913 | (1450, 33) | 564 | ladder 398 | 792, 793, 908 |
| 908 | (1450, −99) | 566 | ladder 398, gap 397 (hatch 392) | 904, 913 |
| 904 | (1450, −223) | 566 | ladder 398 | 799, 908 |
| 799 | (1515, −223) | 566 | — | 800, 904 |
| 800 | (1615, −223) | 566 | — | 799, 801 |
| 801 | (1715, −223) | 566 | — | 800, 802 |

**Situation.** A captain bot (human; collider centre 1.125 m above the floor) stands at
the nav terminal at (1784, 40.5) (spawn x, floor −72 + 112.5). An objective sends it to
the pump (go-to with an item target: visibility checks on, nodes in hulls only). The sub
is dry, no fires; the bot carries its ID card; no diving suit, so outdoor nodes are
penalised. Path finder priority 1. Start (17.84, 0.405) m, target (17.05, −2.80) m.

**Start node** (§4.3). Graph order puts 794 (file index 37) before 795 (38) and 796
(39). The first candidate below 2 m is 794: |17.84 − 16.19| + |0.405 − 0.33| = 1.725 m
(no vertical weighting: Δy 0.075 m). It is valid and in hull 564 → shortcut. Two-step
neighbourhood values (start cost + end bias ÷ 100):

| Node | Start cost | End bias ÷ 100 | Value |
|---|---|---|---|
| 793 | 2.885 | 0.0515 | 2.9365 |
| 792 | 3.885 | 0.0615 | 3.9465 |
| 794 | 1.725 | 0.0399 | 1.7649 |
| 913 | 3.415 | 0.0568 | 3.4718 |
| 795 | 0.725 | 0.0327 | 0.7577 |
| 796 | 0.425 | 0.0427 | **0.4677** |

Start = **796**, 35 px to the right of the bot — behind it relative to the hatch.

**End node** (§4.4). 801: (17.05 − 17.15)² + (−2.80 + 2.23)² = 0.3349 m² < 1, valid (the
ray from the pump centre to 801 hits nothing) → end = **801** at once.

**Search** (§4.6; all step penalties 0: no fire, dry hulls; the only door node 908 has a
closed hatch with integrated buttons and the bot has access; the climb test passes
904→908 and 908→913 (rises 1.24 m and 1.32 m) because both nodes carry ladder 398; no
vertical penalty because every vertical step involves ladder nodes):

| Step | Expand | G | F | Opened / improved (G, H, F) |
|---|---|---|---|---|
| 1 | 796 | 0 | 0 | 795 (1.00, 2.5603, 3.5603); 797 (1.00, 3.2734, 4.2734) |
| 2 | 795 | 1.00 | 3.5603 | 794 (2.00, 2.7341, 4.7341) |
| 3 | 797 | 1.00 | 4.2734 | 798 (1.93, 3.9210, 5.8510) |
| 4 | 794 | 2.00 | 4.7341 | 793 (3.16, 3.3239, 6.4839) |
| 5 | 798 | 1.93 | 5.8510 | — |
| 6 | 793 | 3.16 | 6.4839 | 792 (4.16, 4.0358, 8.1958); 913 (3.69, 3.6846, 7.3746) |
| 7 | 913 | 3.69 | 7.3746 | 908 (5.01, 2.9258, 7.9358) |
| 8 | 908 | 5.01 | 7.9358 | 904 (6.25, 2.6500, 8.9000) |
| 9 | 792 | 4.16 | 8.1958 | 791 (5.00, 4.7154, 9.7154) |
| 10 | 904 | 6.25 | 8.9000 | 799 (6.90, 2.0000, 8.9000) |
| 11 | 799 | 6.90 | 8.9000 | 800 (7.90, 1.0000, 8.9000) |
| 12 | 800 | 7.90 | 8.9000 | 801 (8.90, 0, 8.9000) |
| 13 | 801 selected → stop | | | |

**Path**: 796 → 795 → 794 → 793 → 913 → 908 → 904 → 799 → 800 → 801; length 890 px
(8.90 m = G of the end); path cost (sum of F except the start) = 65.69. Path timer
after planning: 1–1.2 s.

**Following** (§7.2, §7.3; walking speed 1.7449 m/s):
1. Current 796, 35 px away; at rest the reach is 16.125 px → the bot first steps right;
   the accumulator goes (1, 0) → clamp 1.7449. Within reach it advances to 795 and turns:
   from (1.7449, 0) a weight-1 seek left gives 0.7449, −0.2551, −1.2551, then −1.7449 in
   the fourth tick. While walking, the reach grows to 15 × lerp(1, 10, 1.7449 ÷ 5) ≈
   62 px, so 795, 794 and 793 are passed about 62 px early.
2. Heading to 793 with the next node 913 on the ladder: "use ladders" holds, so as soon
   as the ladder is within interaction reach (`interaction.md` §8) the bot grabs it.
   Holding the next node's ladder while the current node has none → advance to 913.
   (If not yet in reach, walking toward 913 does not advance it: both 913 and 908 are
   ladder nodes, so only the climbing branch advances.)
3. Climbing at 913: same ladder for 913 and 908 → no horizontal movement; vertical
   distance ≈ 7.5 px < 53 px (1.25 × 42.5) and above the floor → < 30 px → advance. The
   advance runs the door check first: the next node 908 has hatch 392 → should be open;
   the bot has access (integrated buttons + ID card) and can interact → toggles it open;
   button timer 1 s.
4. At 908: the hatch is opening (open amount + 3/s) → the bot holds still until fully
   open, 20 ticks later (< 1 s). It climbs down; within 30 px of 908 it advances to 904.
5. Door checks while descending (every 0.3 s and on advancing): (908, 904) → dir = −1;
   the hatch should stay open while the bot's centre is above −96.5 − 85 = −181.5 px.
   Below that the bot is a friendly bot in a friendly sub and the hatch's hull 566 is a
   wet room (no "don't slam" check) → it closes the hatch (if it can still interact with
   it from the ladder; the reach on ladders is reduced, `interaction.md` §8.3).
6. At 904 (ladder bottom, next 799 without ladder): within reach and above the floor →
   advance; with no current or next ladder the bot stops climbing and walks 799 → 800 →
   801. Passing 801 finishes the path; the seek then points straight at the pump target
   position, and the go-to completes when within its close-enough distance
   (`ai-human.md`).
7. Re-planning: about every 2–2.2 s a new path is computed from the current position
   with the current path's nodes as preferred start candidates; an identical path is
   ignored; while climbing a different path is only taken if the old current node is not
   visible.

### 12.2 Outdoor: a monster approaching through open water

Crawler (look-ahead 3 m, `ai-core.md` §2.2) outside, swimming fast at speed 8, approaching
an attack target 20 m to its right in open water (enemy attack approach, `ai-enemy.md`):
seek weight 10 and, because the target is farther than the look-ahead, avoidance with
look-ahead min(20, 3) = 3 m and weight 30. Previous accumulator (8, 0).

- **Clear water**: avoidance casts find nothing; accumulator (8, 0) + (10, 0) = (18, 0) →
  clamped to (8, 0). Target movement (8, 0).
- **Ice spire ahead**: at a cast tick the forward ray (3 m) hits a level wall 2 m ahead
  with normal n = (−0.6, 0.8); the heading ray (1.5 m) hits nothing (the crawler is not
  touching it, shoulder rays are clear). left = (0.8, 0.6), right = (−0.8, −0.6); d ·
  left = 0.8 > (avoid = 0) · right = 0 → left; desired = (0.8, 0.6) + 0.5 n = (0.5, 1.0),
  jitter 0 for the example. Avoid direction := lerp((0, 0), (0.5, 1.0), 2.5/60) =
  (0.02083, 0.04167); strength = 1 − 2 ÷ 3.75 = 0.46667; contribution × 30 = (0.29167,
  0.58333). Accumulator (8, 0) + (10, 0) + (0.29167, 0.58333) = (18.29167, 0.58333) →
  clamped to length 8: (7.99593, 0.25499). Each later tick the avoid direction moves
  4.17 % closer to (0.5, 1.0) and the strength grows as the crawler nears the stale hit
  point, so the crawler bends upward over the spire; after 0.5 s a new cast refreshes
  the hit point (or lets the avoid direction decay at 0.25/s once clear).
- No waypoints are involved; if the crawler enters the sub (through a breach, steered by
  the gap helper), the indoor manager with paths takes over (`ai-core.md` §3.6).

## 13. Edge cases and quirks (reproduce)

1. The steering accumulator persists between ticks and is only rescaled to the speed;
   behaviours add to it every tick.
2. `invertcontrols` negates the stored accumulator every update.
3. The start node may lie behind the character (the two-step neighbourhood picks the
   lowest value; §12.1 starts by stepping back 35 px).
4. A* ties go to the later node in graph order; open nodes failing the filter are never
   expanded but an opened end node still produces a path.
5. Path cost is the sum of F, not G.
6. Advancing returns the direction toward the node just passed.
7. The "not moving" test sums the target movement's components.
8. Swimming reach mixes px and m (the 0.5 floor is effectively unused).
9. Finished-path seek outside subtracts the last node's sub position from the host
   position.
10. Floor gaps open from the start never mark waypoints non-traversable; only changes
    across full openness do.
11. Undocking clears all obstructed connections of the remembered nodes, including
    level obstructions.
12. Ladder/gap links of sub waypoints always resolve (the quirk of
    `submarine-format.md` §3.6 only affects waypoints without a sub).
13. Indoor timers count 1/60 per update call, not dt.
14. A path that is needed but the timer is ≥ 0 stays dirty while the old path is still
    followed.
15. Recursive button search ignores the intended connection filter.
16. Character path finders contain only the waypoints that existed when the AI was
    created, plus those reached through later link changes.
17. Avoidance compares d · left with avoid · right (asymmetric).
18. Wander in a tight room stands still; in a small room without "stay still" it
    resets if no neighbouring big room is reachable.
19. A dragged bot that does not run is not steered at all (the steering update is
    skipped).
20. Enemy-AI characters that can open doors always close doors behind them;
    `keepdoorsclosed` only matters for human-AI characters.
21. The go-to's hole search is never used while a valid path exists (always-true ruin
    test).

## 14. Test plan

Hand-written fixtures only (minimal `.sub`-like XML with hulls, gaps, a ladder item, a
door item, waypoints; character params with collider sizes).

1. **Waypoint load**: position (x + 8, y − 8); spawn type kinds; links resolved both
   ways in the graph; ladder/gap resolution for sub waypoints without `linkedtoN`, and
   not for sub-less waypoints without links.
2. **Run-time state**: hull lookup, stairs probe (1.19 vs 1.21 m), in-water rule,
   floor-gap informing (rising to 1 marks, falling below 1 unmarks, initial open does
   nothing), disabled removal.
3. **Graph**: orphans dropped, duplicate ids skipped, link-change node creation,
   docking link add/remove.
4. **Start node**: vertical weighting (1.64/1.66 m, with/without ladder), skip at 100 m,
   shortcut with start hull, two-step neighbourhood, reverse current-path priority,
   insertion order of equal values.
5. **End node**: squared distance, ×10 multipliers (door, outdoor, other sub), shortcut
   < 1 m², visibility ray rules (platform ignored, stairs with/without current stairs,
   closed door item, sub body).
6. **Search**: the §12.1 table exactly (expansion order, G/H/F to 4 decimals, path,
   cost 65.69); ties to the later node; rejected node reopened from another side; end
   failing the filter but opened.
7. **Penalties**: single-node (not traversable, blocked cave node, gap 0.89/0.9 with and
   without door, door access matrix incl. button side and motion sensor exception),
   climb test (0.59/0.61 m rise, slope, water cases, no ladder, can't climb), fire,
   water depth 100/101 px, over-full hull, vertical penalty.
8. **Steering path**: indices, finished/at end, lengths, progress helper.
9. **Outdoor steering**: accumulator clamp and persistence, invert controls flip, seek
   epsilon, wander formula with a seeded test stream, avoidance cast cadence (0.5 s),
   left/right choice incl. asymmetry, decay and blend, strength, §12.2 numbers.
10. **Planning**: needs-new-path matrix, target moved > 1 m, not-moving sum quirk, 200 px
    outside rule, timer cadence (U fixed in tests), acceptance rules (identical,
    cost factor at t = 0, 0.5, 1, 3× distance, invisible current node), old path door
    check on replacement, swimming skip-ahead with shoulders.
11. **Following**: walking reach vs speed (16.125 px at rest, ≈ 62 px at 1.7449 m/s),
    too high/too low, drop through open hatch, stairs exit direction, swimming reach,
    ladder branches (grab next ladder, straight climb, advance within collider width,
    release rules, stacked ladder within 5 px, opposite-side skip), returned stale
    direction on advance.
12. **Doors**: open on approach, wait until fully open (max 1 s), close behind after a
    body length (wall door and hatch), keep-open flag, no slamming with a friend in
    view, airlock exception, inaccessible door → unreachable, button choice (side,
    linked ×0.1, reach, visibility), integrated buttons.
13. **Wander indoors**: tight room, small room exit, wall distances and ray refresh,
    vertical zeroing.
14. **Outside bots**: obstacle check cadence, level-waypoint switch and path reset,
    docked-sub ray marking unreachable.
15. **Parity (install, `#[ignore]`)**: Humpback graph has 227 path nodes (all
    connected), 99 outside hulls, 16 ladder nodes, 13 gap nodes; the §12.1 path from
    (1784, 40.5) to the pump is the listed node sequence with cost 65.69; a bot
    simulation walks it, opens and closes hatch 392 and reaches the pump.

## UNVERIFIED (needs the running game)

1. **Step back at the start (§12.1)**: spawn a captain bot in single player on Humpback,
   order it to operate the port ballast pump (or use a debug go-to), and watch with
   `debugai` path drawing: the first node should be 796 (to the right of the terminal)
   and the bot should step right briefly before walking left.
2. **Hatch timing**: same scenario; the bot should stop under the closed hatch for about
   1/3 s while it opens and close it behind itself once about a body length below it.
3. **Invert controls flip**: give a bot the `invertcontrols` affliction (console) and
   observe whether its movement jitters every tick (accumulator negated each update).
4. **Mixed-frame finished seek**: a bot outside following a path that ends inside a sub
   (e.g. returning through an airlock) — check whether it turns away when the path
   finishes before it is inside (§13 item 9).

## Decisions for the user

None.

## Findings for other specs

- `submarine-format.md` §3.6: the "ladder/gap links only resolved with `linkedtoN`"
  quirk applies only to waypoints without a submarine; sub waypoints resolve them in
  their map-loaded step (§2.2 here).
- `interaction.md` §8.2: AI characters do not use the Up/Down auto-grab; the indoor
  steering manager grabs ladders with a forced-select `TryInteract` (§7.2 step 8), and
  switches ladders the same way.
- `doors.md` §14: bots wait at most 1 s for a door to open fully; closing behind uses a
  body-length rule; the button search ignores the connection filter (§7.3 here).
- `engine-steering.md` §9.6: the submarine path finder uses only sub-less waypoints and
  outside nodes of static subs, without visibility checks (§3.1, §4.6 here).
- `ai-human.md`: go-to contract (§9) and outside rules (§8.2); the path wait is 3 s.
- `ai-enemy.md`: monsters with `usepathfindingtogetinside` use the indoor manager near
  the target sub; drop-through ragdolling; door breaking reads the path's current/next
  node door and blocking items; enemy-AI door openers always close doors behind them and
  ignore `keepdoorsclosed` (§7.3).
- `ai-objectives.md`: the walking reach grows with speed (≈ 62 px at walking speed),
  which affects where repair/operate objectives stop.

## Ledger notes (to apply)

- `Barotrauma/BarotraumaShared/SharedSource/Map/WayPoint.cs` (studying): "Path nodes vs
  spawn points, run-time hull/stairs/ladder/gap/door state, floor-gap traversability,
  links, disabling, spawn point selection with unsynced shuffle and synced picks,
  saving; editor generation as hook. (spec: docs/specs/ai-pathfinding.md §2)"
- `Barotrauma/BarotraumaClient/ClientSource/Map/WayPoint.cs` (studying): "Editor only;
  nothing behavioural. (spec: docs/specs/ai-pathfinding.md §2)"
- `Barotrauma/BarotraumaShared/SharedSource/Characters/AI/PathFinder.cs` (studying):
  "Graph per path finder, link changes, cave blocking, temp positions, start/end choice
  with shortcuts and multipliers, validity incl. visibility rays, best-first search with
  tie and rejection rules, path cost. (spec: docs/specs/ai-pathfinding.md §3–§4)"
- `Barotrauma/BarotraumaShared/SharedSource/Characters/AI/SteeringPath.cs` (studying):
  "Indices, finished/end, lengths, progress helper. (spec: docs/specs/ai-pathfinding.md
  §5)"
- `Barotrauma/BarotraumaShared/SharedSource/Characters/AI/SteeringManager.cs`
  (studying): "Persistent accumulator, clamp, invert controls, seek, wander, avoidance
  ray casts. (spec: docs/specs/ai-pathfinding.md §6)"
- `Barotrauma/BarotraumaShared/SharedSource/Characters/AI/IndoorsSteeringManager.cs`
  (studying): "Planning and acceptance, skip-ahead, following on foot/ladders/stairs/
  swimming, door access and checks, character penalties, indoor wander. (spec:
  docs/specs/ai-pathfinding.md §4.8, §7)"
- `Barotrauma/BarotraumaShared/SharedSource/Items/Components/DockingPort.cs` (append):
  "Docking links door waypoints; temporary obstruction of outdoor nodes; undock clears.
  (spec: docs/specs/ai-pathfinding.md §2.8)"
- `Barotrauma/BarotraumaShared/SharedSource/Map/Submarine.cs` (append): "Relative sim
  positions, outdoor nodes, obstructed waypoints (level and other subs), visibility and
  pick rays used by navigation. (spec: docs/specs/ai-pathfinding.md §1, §2.8, §4.5,
  §6.4)"

## Implementation status (2026-12-21)

**Submarine path finder (2026-12-22)**: §3.1's second kind of graph (nodes without a sub, nodes
outside the hulls of static subs) is `sim/machines/autopilot.rs` `submarine_graph`, derived from
the shared graph on first use; the autopilot and the sonar's marker distances search it.

**Door access (2026-12-22, user report: bots walked into ID-card doors at outposts and kept
pressing them):** §7.3 is now as written: the door check asks for access **with the button
filter first** and only then presses (before, Abyssal pressed and asked for access only when the
press failed, so a press that "succeeded" without opening repeated every second); not
accessible while it should be open → the path is unreachable. Access uses `HasAccess` (only
`Picked` rules, an ID card passing the card check, `reach::has_access`) for doors with
integrated buttons and for buttons, as the original, not the full required-items test (an
optional crowbar no longer counts). Tests `bots_do_not_walk_into_doors_they_cannot_open`
(also with a door that closes after the path was planned) and
`bots_open_doors_they_have_access_to` (`abyssal-sim/tests/outpost_npcs.rs`).

**Level waypoints (2026-12-21)**: the character path finder's graph (`sim/ai/graph.rs`) now
takes every path waypoint of the generated level after the loaded subs' waypoints (Abyssal
order; it only breaks ties, §3.1): sub-less nodes at their world position, outpost ring nodes
in the outpost's frame, links to ruin/outpost entrance waypoints, and the obstructed
connections of `level-generation.md` §21.5 (§2.8). `Graph::build` indexes ids with a map.
So bots that are outside already path along tunnels and into outposts through these nodes;
inside, the go-to's node filter keeps them on hull nodes unless they may go outside.

**Parity audit S2 (2026-12-22**, `docs/audits/2026-12-22-parity-submarine.md` D1 and §10**)**:
`sim/ai/docking.rs` (§2.8 door link and obstruction by a docked submarine, also copied into the
submarine path finder), `sim/ai/rays.rs` (§6.4 avoidance and the visibility rays),
`sim/ai/outside.rs` (§8.2 obstacle check, choice of the steering outside, level-node filter),
`sim/ai/objectives/swim.rs` (§8.3 entering through a hole, scooters), `sim/ai/graph.rs` (§2.2
open floor gaps and stairs, §3.3 cave nodes), `sim/ai/nav.rs` (§4.8 button side, visibility and
motion sensors, breakable doors, air rules; §7.1 skip-ahead and hidden old path; §7.2 stairs;
§7.3 closing rules; §7.6 next room). Tests: `docking_links_the_waypoints_of_the_hatches`
(`tests/docking.rs`), `a_bot_outside_comes_back_in`, `a_door_is_not_closed_on_a_friend`,
`an_open_floor_gap_closes_its_waypoint`, `a_button_on_the_far_side_opens_no_way`,
`bots_are_not_caught_in_their_doors` (with the push of closing doors, `doors.md` §9;
`tests/outpost_npcs.rs`), `a_monster_swims_round_a_rock`
(`tests/enemy_ai.rs`), `stairs_are_left_at_the_right_end` (`sim/ai/tests.rs`).
Approximations: a cave node counts as inside a wall when its point lies in a solid level body
(the original asks the cells); the hulls of outdoor nodes are refreshed when submarines dock or
undock, because docking makes and removes hulls. Quirks kept: the two rays of §6.4 compare their
sides with different directions, and its last seek direction is cleared only at the end of the
step; the "ruins only" exception of the hole search is always true, so holes are looked for only
without a valid path.

Code: `sim/ai/graph.rs` (graph from the `.sub`: path nodes, hulls, stairs probe,
`ladders`/`gap` links remapped by the loader, door of the gap), `sim/ai/pathfinder.rs`
(§3.1 graph, §4.3–§4.6 start/end node choice and search, §5 steering path; pure,
tested with the §12.1 table: expansion order, G/F, path, cost 65.69),
`sim/ai/steering.rs` (§6.1–§6.3 accumulator, seek, wander, update, invert
controls; indoor timers at 1/60 per call), `sim/ai/nav.rs` (§4.5 validity rays,
§4.8 penalties, §7.1 planning and acceptance, §7.2 following on foot, ladders,
stairs, swimming, §7.3 door check with integrated buttons and wired/linked buttons,
§7.6 indoor wander). Install test `tests/ai_install.rs`: Humpback has 227 nodes,
99 outdoor, 16 ladder, 13 gap/door nodes, all connected, and the §12.1 path.

**Done 2026-12-21** (`controller::ai_movement`, test `ai_movement_multiplies_then_clamps`): the steering → target movement step
must be the full movement limits of `animation.md` §4.2 (normalise in water, multiply by
the current speed, clamp to the temporary limit, × speed multiplier) after the §6.2
accumulator clamp; a length clamp to the speed alone is wrong for steering shorter than 1
or between 1 and the speed (§6.2, §7.5 step 4).

The indoor wander's wall rays are done (2026-12-21: bodies remembered
every 1 s, distances measured every update).
