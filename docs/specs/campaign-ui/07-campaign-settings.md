# Campaign interface, part 7: campaign settings at new game (pointer and effects)

Part 7 of the campaign interface spec; index: `docs/specs/campaign-ui/README.md`. The New Game
campaign settings are **fully specified** in `campaign-setup.md`: the settings value, its
fields, defaults, ranges and text keys (§2.2), storage in the player config (§2.2.1), presets
and definitions from `Data/campaignsettings.xml` with vanilla values (§2.2.2), the settings
window layout and controls (§5), the number input (§5.4), and the starting balance shown on
page 0 (§4.7). Nothing there is repeated. This part only adds **where each setting takes
effect** during the campaign, so that every system's spec can be checked against it.

Target: game version 1.15.40.0, reference commit 0ff1b79.

## Sources

- `S/GameSession/GameModes/CampaignSettings.cs` (fields, derived values; already the source
  of `campaign-setup.md` §2.2)
- `S/GameSession/GameModes/CampaignMode.cs` (initial money, total max mission count, too-many
  missions check), `S/Map/Map/Map.cs` (radiation enable, difficulty multiplier, tutorial and
  hostility rules at generation), `S/Events/EventManager.cs` (extra difficulty),
  `S/Characters/Health/CharacterHealth.cs` (vitality multipliers), `S/Items/Item.cs` (oxygen
  and fuel condition multipliers), `S/Events/Missions/Mission.cs`,
  `S/Events/Missions/CargoMission.cs` (reward and experience multipliers),
  `S/Map/Map/Location.cs` (shop prices), `S/Upgrades/UpgradePrefab.cs`, `S/Items/ItemPrefab.cs`,
  `S/Map/SubmarineInfo.cs` (shipyard prices), `S/Items/Components/Repairable.cs` (repair
  failure), `S/Characters/Health/Afflictions/AfflictionHusk.cs` (husk warning),
  `S/Characters/AI/Objectives/AIObjectiveFindThieves.cs` (pat-down probability),
  `S/StatusEffects/PropertyConditional.cs` (hostility conditional),
  `C/Screens/CampaignEndScreen.cs` (radiation achievement), `S/GameSession/GameSession.cs`
  (start item set)

## 1. Where each setting takes effect

The settings are stored in the campaign save (`save-format.md` §5.3) and read from there for a
loaded campaign; changing the New Game window later does not affect a running campaign.

| Setting | Effect | Owning spec |
|---|---|---|
| `TutorialEnabled` | single player: map generation makes the start outpost the tutorial outpost type when it exists; set to false at the campaign end | `campaign-map.md` §6.1, `round-flow.md` §15 |
| `RadiationEnabled` | the map's Jovian radiation is enabled (unless a plugin disables it); also picks the campaign-completed achievement variant | `campaign-map.md` §12, `round-flow.md` §15, `01-campaign-map.md` §5.3 |
| `MaxMissionCount` | total max mission count = this (1…10) + max crew `ExtraMissionCount` stat; limits ticked missions per destination; a multiplayer sender exceeding it gets extras deselected | `missions.md` §5.1, `01-campaign-map.md` §7.4 |
| `WorldHostility` | derived `LevelDifficultyMultiplier` (location and connection difficulty at map generation), derived `ExtraEventManagerDifficulty` (added to the level difficulty, clamped 0…100, when choosing event manager settings), the start-neighbour difficulty rule for Low/Medium at generation, and conditionals comparing world hostility | `campaign-map.md` §3.3, §6.1; `events.md`; `conditionals.md` |
| `StartItemSet` | the start item set spawned in the sub at the first round (initial supplies) | `initial-supplies.md` |
| `StartingBalanceAmount` | initial money via the `StartingBalanceAmount` definition (the sub price is deducted at start when affordable) | `campaign-setup.md` §2.2.2, `round-flow.md` §2 |
| `CrewVitalityMultiplier` | max vitality × this for characters on the player team | `character-health.md` §4.1 |
| `NonCrewVitalityMultiplier` | max vitality × this for all other characters | `character-health.md`, `level-creatures.md` |
| `OxygenMultiplier` | condition (and max condition) multiplier of items tagged as oxygen sources, applied when the item is created in a campaign | `repair.md` §1.1 (campaign condition multiplier) |
| `FuelMultiplier` | the same for items tagged as reactor fuel | as above |
| `MissionRewardMultiplier` | every mission reward × this, rounded; cargo reward per crate × this, rounded | `missions.md` §3.3, §7.3 |
| `ExperienceRewardMultiplier` | mission experience × this | `missions.md` §6.6, `character-info.md` §14 |
| `ShopPriceMultiplier` | store buy prices × this | `store.md` |
| `ShipyardPriceMultiplier` | upgrade prices, item swap prices and submarine prices × this | `03-upgrades-shipyard.md` §3.4, §4.6, §8.3 |
| `RepairFailMultiplier` | strength of the affliction from a failed repair × this | `repair.md` §2.5 |
| `ShowHuskWarning` | whether husk infection shows its warning messages | `afflictions.md` (husk messages) |
| `PatdownProbability` | derived min/max pat-down probabilities; the probability at a location = lerp(max, min, the location's normalised reputation) (0.2 outside a campaign or without reputation) | `ai-human.md` (thief search) |

Not used by single player: the medical clinic, hiring and repairs have **no** settings
multiplier (their prices use only location data, `02`–`04`).

## 2. Findings for other specs (applied 2026-12-21)

Checked 2026-12-21: most of these were already specified — `CrewVitalityMultiplier` in
`character-health.md` §4.1, `ShowHuskWarning` in `afflictions.md` (husk messages),
`OxygenMultiplier`/`FuelMultiplier` in `repair.md` §1.1 (campaign condition multiplier),
`RepairFailMultiplier` in `repair.md` §2.5 (only Abyssal's implementation status lists it as not
modelled); the table above now names those sections. The pat-down probability was added to
`ai-human.md` §6.7 (pat-downs).


- No spec yet mentions `OxygenMultiplier`/`FuelMultiplier` (item condition at creation),
  `CrewVitalityMultiplier` in `character-health.md`, `ShowHuskWarning` in `afflictions.md`, or
  the pat-down probability in `ai-human.md`; `repair.md` lists `RepairFailMultiplier` as not
  modelled. Each owning spec should add its line when its campaign part is written.

## Ledger notes (applied 2026-12-21)

- `ledger/gamesession.toml`: `…/SharedSource/GameSession/GameModes/CampaignSettings.cs`: notes
  += "Effects table. (spec: docs/specs/campaign-ui/07-campaign-settings.md)"
