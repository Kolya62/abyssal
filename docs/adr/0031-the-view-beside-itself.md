<!-- Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md) -->
<!-- SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception -->

# ADR 0031: The view works beside itself, and only for what is seen

Status: accepted (2026-12-24)

## Context

The user asked to spread the load over all cores (2026-12-23). In heavy scenes one thread, `client`, is full while the others wait. Its time with
a crew of 13 in a level with two outposts and two wrecks: 63 % ticks, about 18 % what the view and the sounds do after each tick, about 19 %
frames. The ticks keep their 60 a second; how many frames there are depends on what they leave.

- **The tick stays on one thread.** More than half of it is the walk over all items, whose order counts for the result (signals arrive at
  once), as in the original; the rest is spread over many small steps. ADR 0013 stands.
- **The simulation on a thread of its own**, beside the frame, needs a copy of everything the frame reads: the interface alone asks the
  simulation in several hundred places. Not done: it is a rewrite of the client's view, and a frame would show the tick before the last.

## Decision

1. After a tick everything that happened is taken out of the simulation first. From then on nobody changes it, and parts that share nothing
   else run at the same time (`view/items/mod.rs` `beside`): the sounds of the tick and, after the last tick before a frame, the state of the
   items on the view's threads (three, with eight cores four), particles and other visuals on the client thread. Sounds that belong to
   visuals (level objects, ballast flora, repairs, the turret's line) follow when both are done, in the order as before.
   In a frame the items are drawn beside the interface, the sight and the labels, which ask for none of what the items change.
2. The view's threads stay its own (as for reading the items), not the worker pool, where a picture being decoded could hold up a frame.
   With fewer than five cores the parts run one after the other.
3. Loose items and labels are drawn only near the view (`view/items/area.rs`): 400 px around it, because several frames are drawn from one
   tick, and 1500 px for what sticks out of an item's rectangle. The frame is drawn anew when the camera leaves that. While the last level
   collapses everything is drawn. Submarines, outposts and wrecks more than 6000 px away are not even read.
4. What is asked for in every frame comes from the kept lists of items by kind (`sim/having.rs`), now with twelve more kinds; weapons that have a line, or a
   turret or charge, are marked (`weapons/guide.rs`). Of the thousands of level objects only those are read that can change.
5. `RUST_LOG=abyssal::pace=debug` tells how long the client thread stood still for the sounds, the items and the renderer
   (`view/pacing.rs`): whoever moves work between the threads has to look at it.

## Consequences

- The result of the simulation does not change: nothing of this writes to it.
- A new step after the tick that changes the simulation has to come before the parts run side by side; the compiler refuses it otherwise.
- `what_is_out_of_sight_is_not_drawn` compares frames with and without the rule on the largest submarine.
