# ADR 0039: the character editor

Status: accepted, 2026-12-26. Behaviour: `docs/specs/character-editor/`. Related: ADR 0038 (the submarine editor).

## Context

The original's character editor changes a species' character, ragdoll and animation files while a living character of that species
walks or swims in a test room. The spec proposes commands between a client thread with the files and a simulation thread with the
character. The submarine editor (ADR 0038) already runs without a simulation thread.

## Decision

1. **The files are documents.** `abyssal_editor::character::Files` holds the lossless XML of the character, the ragdoll and every
   animation. A table of fields (`character/table.rs`, generated from `fields.md`) says what the panel shows and how a value is
   written. What the table does not know stays in the file as it is. Undo keeps copies of all documents.
2. **The content follows the documents.** After every change the documents are read by the same readers as the game's files, into the
   editor's own copy of the species (`characters/editing.rs`). So the editor cannot show something that the game would read otherwise.
3. **One thread.** The room and its simulation (`round/studio.rs`) are owned by the screen and ticked by it, 60 times a second. The
   room is the install's `AnimEditor.sub`, repeated nine times to either side; a character that has walked the length of one floor is
   moved back by it, bodies, speeds and drawing together (`Ragdoll::shift`). The original moves three copies of the room instead.
   Swimmers are 6 000 px above the floor rather than on a floor that does not collide.
4. **Animations change at once, bodies after a moment.** A changed animation is exchanged in the running character. A changed ragdoll or
   character is built again once nothing has been changed for 0.35 s, or when the mouse lets a handle go; the original waits for F5.
   While a handle is dragged the picture stands still.
5. **Only the player's own files are written.** Saving works for species in Abyssal's own folder of packages, as in ADR 0038. "Copy
   Character" makes a package there, enables it, reads the content again and returns to the copy. Textures stay in the package they
   are from (`%ModDir:<name>%`), so a copy never contains a file of somebody else.
6. **Both editors share** the loop with the pause menu (`editor/stage.rs`), the panel of properties and its forms.

## Consequences

- No wire format, id or random stream is touched.
- What the original has and this has not, yet: the wizard for a character from nothing, drawing limbs and creating joints with the mouse,
  handles for animations on the character (their values are in the panel), scale sliders, the test pose, loading and
  saving ragdolls and animations under other names, jobs and worn items of people, the background colour, the unlock list of creatures
  (every species is shown). `docs/specs/character-editor/README.md`, "Status", keeps the list.
