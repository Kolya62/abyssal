# Home & Harbor 6: the windows of the player's outposts

Short notes to the code. The window: `abyssal-ui/src/screens/harbor/`; what it shows and does:
`crates/abyssal/src/view/services/harbor*.rs`; rules behind it: `abyssal-world/src/home_harbor/{overview,shop,plan,people}.rs`.

## Sources

Below `DLC/Home & Harbor/`: `ClientSource/ClientSource/Outposts/OutpostManagementUI.cs`, `OutpostOverviewUI.cs`,
`../Technology/TechnologyUI.cs`, `OutpostResourcesUI.cs`, `OutpostResourceLogUI.cs`, `OutpostBuilderUI.cs`, `OutpostItemSwapUI.cs`,
`OutpostDwellerManagementUI.cs`, `OutpostMapTooltip.cs`; `SharedSource/Outposts/OutpostDwellerManager.cs`; vanilla
`GUI/GUIButton.cs`, `Screens/CampaignUI.cs` (balance).

## 1. The window

- A button (`OutpostManagementButton`, 40 units high) right of the others in the top left corner, once an outpost was ever the player's.
  A dot on it: finished modules wait for the outpost to be loaded again, or nothing is researched.
- Top row: name with a pen (a new name has at most 32 characters), at home the balance, people, research points, fuels that are
  made there, food. An orange sign in the balance's box: taxes that nobody has collected.
- Tabs: overview, modules, resources, dwellers, research. Away from the outpost only overview and research are open.
- Bottom row: work shifts of the round, the time to the next, and the button that ends the work: the outpost is loaded again.
- A button lights up only what lies in it directly; texts lie deeper, so their places do not light up on their own.
- Abyssal: the box of the balance grows with the sum up to a quarter of the row; the original squeezes the sum into 120 units.
- Abyssal: the window is not made anew between pressing and releasing a mouse button, nor while a question is open.

## 2. Overview

- Alerts, by text: no administration terminal; fuel and food at zero or falling; no research points; bunks full or too few; no
  oxygen, or only dispensers; nothing researched although something could be; workstations without anybody.
- Figures: food, wealth, produced goods, security; population, bunks, happiness; each with what the last step changed.
- Modules being built with their steps, the active technology, the states of the outpost, and the log, newest first, with how many
  steps ago. Several outposts: a list to choose from.

## 3. Research

- Trees of tiers; a card tells name, points, and what it brings. Colours: finished green, open orange, blocked red.
- Choosing another technology while one is active asks first, giving it up too. Hidden ones are "???" (`is_secret`) until their metadata
  is set; so is everything that builds on them.

## 4. Resources

- Left the summary: resources with `trackinui`, shown as `displayresource`, by `menuorder`; amount in words with the number.
- The chosen one: workstations and other devices that make or use it or its parts, with recipes that can be switched, and its log.
- Right the goods in the cabinets by resource, the rest under "other"; categories fold.

## 5. Modules

- The plan shows modules by the bounds of their rooms: green; ordered ones pulse grey, those to go pulse red; doors a module can be
  joined to are orange, others grey. Wheel: 0.4 to 2.5 times (first 0.8 of what fits), middle button: moves the view.
- Categories by identifier with count and limit; folded in at first when full or without a known technology. A module that lacks
  its technology shows its name, a secret one "???"; a click there opens the research tab.
- A chosen module is held to a free door within 15 units of the mouse, on the matching side; it stays there while the mouse is on
  that side of the door. The hallway reaches to the mouse. A click buys it (§2 of `05-building.md` for where there is room).
- The button in the middle of a chosen module drags it along its hallway.
- Panel about a module: what is in it (devices that count for resources, then exchangeable ones and workstations), time, price,
  technology, materials, description; the button that gives up an order or takes a module down, with the reason it cannot.
- Exchanging a device: what stands there, what can be had, the rest; a tenth of a submarine's price; stored devices are free.
- Abyssal: pictures of modules are made in the background, once each (`harbor_yard.rs` `Gallery`).
- Not yet: the catalog buttons.

## 6. Dwellers

- Left who lives there, right the crew, both by name. Name in the colour of the job (that of the workstation while they have one), job,
  and a skill: the one the workstation's job is known for, else their best.
- A workstation is chosen in a window with a plan of the outpost: stations by `menuorder` and name, red without anybody, green when
  full, yellow between; the one under the mouse swells. A full one asks first; then who has been there longest goes.
- Who cannot work now (`workshiftsunavailable`) gets no workstation and does not join the crew; the reason is a text.
- Into the crew: at most 16. Whoever has the common or a hidden job gets the one whose first skill is their best (whole numbers; one
  of them at random when several are equal; assistant when none fits; any job without skills). They leave their workstation and put on
  their headset. Out of the crew: not the player, not the last one; the headset goes into the pocket.
- Both change the population at once and are written into the log (`PlayerResourceTransfer`).
- The mouse on a row shows name, gender, personality and skills beside the list.

## 7. The campaign map

- The box of a location with an outpost whose resources are not all hidden: a plate when it is the player's, resources with bars (red,
  orange, green), states, and a button that opens the log beside the box.
- Full is the resource's `maxamount`, else `softmaxvalueintooltip` (a number or another resource), else a guess from the steps of its
  texts, else 100.

## Tests

`view/services/tests/harbor.rs` (needs the install with the DLC): every tab in English, Russian and German at 1920x1080 and 1280x720,
texts inside their places, pictures with `ABYSSAL_SHOTS`; buying, giving up, exchanging, assigning, joining the crew; the box on the
map. `home_harbor_round_install`: `people_move_between_crew_and_outpost`. Units: `yard.rs`.

**UNVERIFIED** (needs the running original beside it): exact sizes and places of the parts in each tab.
