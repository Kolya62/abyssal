# Home & Harbor 7: event actions about people, the map and the end

Short notes to the code. Read: `abyssal-content/src/home_harbor/events.rs`; in the simulation
`abyssal-sim/src/sim/events/residents.rs`; in the campaign `abyssal-world/src/home_harbor/{events,people,spreading,expedition}.rs`,
`campaign/event_requests.rs`; the end `crates/abyssal/src/{view/cinematics.rs,play/ending.rs}`.
Actions on resources, technologies, ownership: `02-resources.md` §11, `03-ownership.md` §4.

## Sources

Below `DLC/Home & Harbor/`: `SharedSource/Events/*.cs`, `SharedSource/Outposts/*Action*.cs`,
`SharedSource/Outposts/OutpostDwellerManager.cs`, `SharedSource/LocationShortcutManager.cs`,
`SharedSource/Campaign/{CampaignSaveLoadHooks,CampaignEndHooks,DlcEndingManager}.cs`,
`ClientSource/ClientSource/Campaign/ClientDlcEndingManager.cs`; vanilla `Characters/AI/HumanAIController.cs` (ceasefire).

## 1. People

- `ConvertNPCToDwellerAction`, `RemoveNPCDwellerAction`, `SetDwellerUnavailableAction` (`targettag`): wait until the player is at an
  outpost of theirs and somebody alive, not the player, has the tag; then act on everybody with it.
  - In: a crew member leaves the crew for it. No job of their own (a hidden one): the common job. Nobody moves in twice.
  - Out: they leave their workstation, stay for the round, and are not saved.
  - Off work: for `workshifts` steps (below 0: until told otherwise, 0: works again); they lose their workstation; `reason` is a text.
- `DwellerTagAction`: a `TagAction` that waits for the player's outpost and means only its inhabitants (team FriendlyNPC, whatever is
  set); `disallowdwellerswithcampaigninteraction`: nobody who offers a service or talks for an event; `requireworkstation`: only who
  works at one of these items.
- `CheckWorkstationAction`: the first with `npctag` works at one of `workstationidentifier`; no anywhere but in the player's outpost.
- `OutpostCeasefireAction`: every living outpost NPC of team FriendlyNPC; beginning it, they drop what they are at. Meanwhile the player's team is
  no enemy (`ai-human.md` §6.8).

## 2. Services in a talk

`CollectOutpostMoneyAction`, `CleanupSubmarineItemsAction`, `OutpostStatusConversationAction`: only in the player's outpost, else an error and
the event goes on. The deed is done and a box with the words and "OK" opens; the event goes on when it is closed.

- Money: the outpost's wallet goes to the crew; empty: another text.
- Cleanup: things in the player's submarines by identifier or tag, not what somebody carries; `requireempty`, `removebelowcondition` (percent).
- Status: how many live there, then the resources that are not hidden, by name, with their amounts in words.

## 3. Windows and modules

- `OpenOutpostManagementUIAction`: the management window with the modules. `OpenCampaignInteractionAction`: the window of `interactiontype` in the name
  of `speakertag`, when `targettag` has the player.
- `CheckModuleConstructionAction`: a module by `identifier` and `category` (one may be missing), `state` `InProgress`, `Done`, or either.
- `MissionActionExtended`: a `MissionAction` whose place must be the player's (`requireplayerowned`), have a shortcut (`requireshortcut`), or gets
  one (`createshortcut`).

## 4. Shortcuts and the Descendants

- `EnableShortcutNetworkAction`: shortcuts count from now on. Saved as `ShortcutsUnlocked`.
- `EnableDescendantsSpreadingAction`: how many outposts they want in each zone lies between two lists; drawn from the map's seed + 0x4321, less those
  that are there. Saved: enabled, steps, distance, numbers left. A save without them spreads when the shortcuts are open.
- Every n-th world step one place becomes a `DescendantOutpost`: nearest to a shortcut first (0 to `maxdistance` connections), in a ring the zones in
  order, in a zone at random; an empty place, only when there is none one with an outpost. Not: the last biome, gates, the
  current and the selected location, places whose type is fixed, theirs, the player's. Visits there start again from 0; news on the map.
- End of the campaign: shortcuts closed, spreading over; places they took lose the faction before they go back to what they were.

## 5. Expeditions

`UnlockMissionToUnvisitedLocationAction`: `mindistance` to `maxdistance` connections from here, or, when shortcuts are open and there is one here, from
any visited place with one. Not through locked connections or to the end of the map. The destination: not visited, no mission of the kind yet, further
right than one of the starts. First what nobody has discovered, then the furthest right. The mission keeps its whole way, counts as sent from
here, and its first stop becomes known. The answer is no when there is none.

## 6. The end

`DlcEndingAction` (`slideshowprefab`): music `dlcending`; the camera goes to the item tagged `endingfocus` in 6 s while the line of sight goes away; in
10 s it gets dark, the world goes on. After 14 s the game is saved as with "save and quit", then the video (`video-playback.md` §8),
the slideshow, the credits, the main menu.

## Tests

`abyssal-sim` events: `services_of_the_outpost_talk`, `people_of_the_outpost_are_waited_for`. With the install: `the_descendants_spread_over_the_map`
(`home_harbor_map_install`), `events_change_the_life_in_the_outpost` (`home_harbor_round_install`).

**UNVERIFIED** (needs the running game): the look of the ending, and whether the order of random draws of the spreading equals the original's.
