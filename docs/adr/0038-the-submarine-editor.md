# ADR 0038: The submarine editor works on a document

Status: accepted (2026-12-26); settles `docs/specs/sub-editor/README.md` §3, which asked for this decision under the number 0022

## Context

The spec of the submarine editor (`docs/specs/sub-editor/`) describes what the original does. There the edited submarine is a set of live game objects: placing makes an
object, undo clones and removes objects, saving asks every object to write itself. The README of the spec first proposed the same for Abyssal: the submarine in the
`World` of the simulation, edited by commands to the simulation thread.

What Abyssal has today:

- `abyssal-sim/src/submarine.rs` reads a `.sub` root element into records (`abyssal_sim::World`, `Submarine`, `MapEntity`) without a simulation. `SceneBuilder`
  (`abyssal/src/view/scene.rs`) draws a submarine from these records; the preview of a submarine works that way.
- The simulation is built once from the records. It can make and remove items while it runs, but not walls, hulls, gaps or waypoints.
- `abyssal-xml/src/lossless.rs` keeps an element as it was written, with order and unknown data. Saves are written by changing such elements (`abyssal-world/src/campaign/capture.rs`).
- Unknown data must survive (AGENTS.md §5.1; decision D2 of the spec).

## Decision

1. **The edited submarine is a document**, not a simulation: the header and one lossless element for each entity, exactly what the file holds, in a crate of its own,
   `abyssal-editor`. It knows content (`abyssal-content`), files (`abyssal-formats`), XML and the records of `abyssal-sim`; it knows neither the interface nor drawing.
2. **One entity is a handle and an element.** The handle stays the same for as long as the entity is known, also through undo; the id in the file is a value of it. What the
   original does with chains of replacement objects (`02-entity-editing.md` §1.4) is the handle here.
3. **What is shown comes from the loader the game uses.** After a change the document gives its root element to `World::load_submarine`, and the scene is built from the records. So
   the editor shows what a round will show, and what the editor writes is what the loader reads. Rebuilding happens on a worker; while something is dragged only the
   dragged entities are drawn anew. If whole rebuilds turn out too slow for big submarines, the loader learns to read single entities; the document does not change.
4. **Everything that changes the document is a command** (add, delete, transform, property, …) that is a plain function on it. Undo keeps the elements before and after
   with their handles and places in the list. Entities come back with the ids they had: undoing goes strictly backwards, so the ids are free again, and links, contents and wires need no
   repair. This replaces decision D6 of the spec (new ids, as in the original), where the difference shows only in which free number an entity gets.
5. **One catalogue of properties** (`03-properties.md`, Appendix A): kind, name, type, mark, range, default, whether it is saved. The property panel, the writer and undo use
   the same table, so they cannot disagree.
6. **Writing**: an entity that was not touched is written as it was read, brought up to the running version. A new one gets all attributes in the
   original's order (`06-saving.md`, Appendix A). A changed property is written by the rule of `06-saving.md` §5.5. The header is made anew; unknown attributes stay.
   Files of older versions are brought up to date when they are opened, by the changes that `abyssal-sim/src/legacy.rs` has for saves.
7. **Threads**: nothing is simulated while editing, so the client thread owns the document. Rebuilding, packing, reading and writing files happen on workers, and
   their results come through channels. Test starts a round from the document in memory (ADR 0021 §8) and comes back to the same document.
8. **Editor state is not document state**: selection, layers' visibility, camera, grid, the list of what was used before, pictures behind the submarine. It lives in a
   session object that outlives a visit to the editor.
9. **Files** (decision D1, by the user): submarines go to `LocalMods` in Abyssal's own data folder, autosaves beside it; an explicit action exports into the game's
   `LocalMods`.

The character editor gets a decision of its own when it is begun; it edits parameter files, which are documents in the same way.

## Consequences

- The editor can be tested without a simulation, a window or the game: elements in, commands, elements out.
- Things that the original computes with live objects have to be computed from elements and prefabs: the default size, wires that follow an item, the gap of a door, the hull under a point.
  Most of it exists in the loader.
- Items are opened (containers, circuit boxes, the wiring panel) on the document, with the windows the game has, not on running machines. What a machine's window
  shows while it runs (a reactor's gauges) stands still.
- Loading and drawing the records again costs time for every change; `cargo xtask bench` gets a measurement with the biggest vanilla submarine.
