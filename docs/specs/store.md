# Location stores (traders) — behaviour spec

Target: game version 1.15.40.0, reference commit 0ff1b79, .NET 8 runtime in
globalization-invariant mode. Describes the campaign's location stores: which stores a
location has and which NPC traders run them, item price data, stock generation and its
change over time, daily specials and requested goods, buy and sell prices (reputation,
random modifier, settings, talents), the store's balance, buying (shopping crate, immediate
delivery, cargo crates at the next round start), selling (from the inventory and from the
submarine), the store screen, sounds, the money the player pays with, and what of this is
saved. Written in our own words; no code copied. Constants and formulas are reproduced
because behaviour depends on them.

"Derived" = follows from reading the reference source; nothing in this spec was observed in
the running game yet (see §17).

**Owned elsewhere (linked, not repeated):** locations, location types, factions, reputation
values, world steps and the location save element: `campaign-map.md` (§2.2, §2.4, §9.1, §9.2
summary, §10.4, §13.2, §13.5). How a trader NPC is approached and how talking to it opens
the store: `npc-interactions.md` (being written in parallel). Round start and end order:
`round-flow.md` (§5.4 step 3a/3h, §9.1 step 2, §18.1). Save containers and the `cargo` and
`Wallet` elements: `save-format.md` §5.12, §5.14. Outpost parameter sets and NPC sets:
`outpost-generation.md` §2.1, §2.4. Cargo crate creation: `initial-supplies.md` §5.3.
Prefab tooltips: `inventory-hud.md` §9.3–§9.4. Generic GUI (layout groups, list boxes
§10.7, dropdown §10.8, text box §10.9, message box §10.10, tooltips §7, UI sounds):
`gui-layout.md`; number input: `campaign-setup.md` §5.4; styles, fonts, named colours:
`ui-style.md`; text lookup and `currencyformat`: `texts.md`, `campaign-setup.md`; UI sound
files: `audio.md` §4; random streams and weighted picks: `random.md` §3.4–§3.5; console
commands `money`, `showmoney`, `storeinfo`, `showsolditems`, `adjustprice`:
`debug-console.md`; character stat values (talents): `character-info.md` §4.7; ID cards:
`character-info.md` §9.2.

Path abbreviations: `S/` = `Barotrauma/BarotraumaShared/SharedSource/`,
`C/` = `Barotrauma/BarotraumaClient/ClientSource/`,
`V/` = `Barotrauma/BarotraumaServer/ServerSource/`.

## Sources

- `S/Map/PriceInfo.cs` (price data of one item for one store)
- `S/Items/ItemPrefab.cs` (`<Price>` parsing, store price lookup, can be bought/sold,
  `AllowSellingWhenBroken`, `CargoContainerIdentifier`)
- `C/Items/ItemPrefab.cs` (`CanCharacterBuy`, prefab tooltip)
- `S/Map/Map/Location.cs` (store record, stock, specials, prices, reputation modifier,
  store identifiers, create/update/clear stores, lifetime stock, store save/load)
- `S/Map/Map/LocationType.cs` (`<Store>` element, forced store identifiers)
- `S/Map/Outposts/OutpostGenerationParams.cs` (store identifiers of an outpost parameter set,
  NPC collections)
- `S/Characters/HumanPrefab.cs` (`campaigninteractiontype`, `storeidentifier` pools,
  `faction`)
- `S/Characters/Character.cs` (`Faction`, `HasStoreAccessForItem`)
- `S/GameSession/CargoManager.cs` (purchased/sold item records, crates, purchase, sellable
  items, delivery to the sub and to a character, cargo save/load, limits)
- `C/GameSession/CargoManager.cs` (sellable items of the character, selling, sold-entity
  confirmation)
- `V/GameSession/CargoManager.cs` (server side, multiplayer pointer only)
- `C/GUI/Store.cs` (the store screen)
- `C/Screens/CampaignUI.cs` (campaign tab container, store tab, balance element,
  `SelectTab`)
- `C/GameSession/GameModes/CampaignMode.cs` (`ShowCampaignUI`, immediate delivery rule,
  NPC menu interaction, money change notification)
- `C/GameSession/GameModes/SinglePlayerCampaign.cs` (campaign UI container, closing by
  Escape/right click, round start delivery)
- `S/GameSession/GameModes/CampaignMode.cs` (`TryPurchase`, wallet, `UpdateStoreStock`,
  crate clearing at round end, save-and-quit)
- `S/GameSession/Data/Wallet.cs` (balance, clamps)
- `S/GameSession/Data/Reputation.cs`, `S/GameSession/Data/Factions.cs` (reputation range,
  affiliation)
- `S/GameSession/GameSession.cs` (`GetSessionCrewCharacters`, store recreation at round end)
- `S/Map/Map/Map.cs` (`ProgressWorld`: store updates and specials per world step)
- `S/Events/EventActions/SetPriceMultiplierAction.cs` (location price multiplier; not a store
  price input, §4.5)
- `S/Text/TextManager.cs` (`FormatCurrency`)
- `Libraries/XNATypes/MathHelper.cs` (`Lerp`, MIT)
- `S/Plugins/Services/HookDelegates.cs` (store-related plugin hooks, §13)
- Install data: `Content/Items/**` (`<Price>` elements), `Content/Map/locationTypes.xml`
  (`<Store>`), `Content/Map/Outposts/OutpostGenerationParameters.xml`,
  `Content/NPCPrefabs/OutpostNpcs.xml`, `Content/NPCPrefabs/SpecialNpcs.xml`,
  `Content/Map/factions.xml`, `Content/UI/style.xml` (store styles), `Content/Talents/**`
  (store stat types), English texts (only to see which `storename.*` keys exist);
  `DLC/Home & Harbor/Content/**` for §13.

## 1. Overview and vocabulary

- **Store** (store record): the trading state of one merchant at one location: identifier,
  stock, balance, price modifier, daily specials, requested goods. Lives in the location
  (`campaign-map.md` §9.2) and is saved with it.
- **Store identifier** (store key): a text such as `merchantoutpost`, or several **pool**
  identifiers joined with `;` (`merchantuusiturcu;merchantcity`). One store record per key
  per location. All NPCs with the same key share one store.
- **Pool**: one part of a store key. Item price data names pools, not store keys. A store
  looks its items up in its pools left to right (§3.2).
- **Price info**: the price data of one item for one pool (or the item's default), §2.1.
- **Merchant / trader**: an outpost NPC whose human prefab has
  `campaigninteractiontype="Store"`; its store key is its prefab's `storeidentifier`, or its
  own identifier when that is empty (§2.3).
- **Shopping crate**: the list of items the player has put in the cart on one tab of one
  store but not confirmed yet. Three crates per store: buy, sell (inventory), sell (sub).
- **Purchased items**: confirmed purchases of the current round, per store, waiting for
  delivery to the sub (or already delivered to the buyer). Saved as `cargo`.
- **Sold items**: confirmed sales of the current round, per store. Returned to the store's
  stock at round end. Not saved.
- **Bank / wallet**: the campaign's money (single player: one bank, §8).
- "mk" in examples = the currency shown through `currencyformat`.

## 2. Content inputs

### 2.1 Item price data (`<Price>` elements of item prefabs)

Item prefab children named `price` (any case) are read in document order (after variant
merging, `content-packages.md` §5.3). Only a `price` child **with a `baseprice` attribute**
is read in the current form; a `price` child without `baseprice` but with `buyprice` and a
non-empty `locationtype` is the legacy form (below); anything else is ignored.

**Current form.** Attributes of the outer `<Price>` (names case-insensitive, values by
`xml-reading.md`; defaults in brackets):

| Attribute | Meaning |
|---|---|
| `baseprice` [0] | base price (int) |
| `minamount`, else `minavailable` [1] | default minimum stock |
| `maxamount`, else `maxavailable` [5] | default maximum stock |
| `minleveldifficulty` [0] | default minimum level difficulty (int) |
| `canbespecial` [true] | the item may be a daily special or a requested good; **outer element only** (a child's `canbespecial` is ignored) |
| `buyingpricemultiplier`, else `buyingpricemodifier` [1.0] | default extra factor on buy prices |
| `displaynonempty` [false] | the store's "owned" counter separates nearly empty items (§9.4) |
| `sold`, else `soldbydefault` [true] | default "sold" for child elements |
| `requiresunlock` [false] | buyable only with a talent unlock (§5.1); outer element only |
| `RequiredFaction` [none] | default required faction |
| `lifetimeavailable` [−1 = unlimited] | default lifetime limit (§3.7.7) |
| `soldelsewhere`, else legacy `soldeverywhere` [false] | the **default price info** is buyable (only if the default "sold" is true) |

Each child `<Price>` (any case) makes one **store price info**:

- pool = `storeidentifier`; if absent and `locationtype` is present, pool =
  `merchant` + the location type text (legacy); if both are absent the child is dropped
  (empty pool);
- price = `int(multiplier × baseprice)` with `multiplier` [1.0], computed in 32-bit float and
  truncated toward zero (e.g. 1.25 × 170 = 212);
- sold = `sold` [the outer default];
- min = `minamount`/`minavailable` [outer min], max = `maxamount`/`maxavailable` [outer max],
  **both 0 when not sold**; stored min = min(min, 100); stored max =
  max(min(max, 100), **unclamped** min). So `minavailable="10"` without a max gives 10…10,
  not 10…5 (the original's own comment about "20 % more" is not what it does);
- `minleveldifficulty` [outer value], `buyingpricemultiplier`/`buyingpricemodifier` [outer
  value], `RequiredFaction` [outer value], `lifetimeavailable` [outer value];
- `canbespecial`, `displaynonempty`, `requiresunlock`: copied from the outer element;
- reputation requirements: each grandchild `<Reputation faction=… min=…>` (any case) with a
  non-empty faction and `min` > 0 (float) adds faction → min. A second entry for the same
  faction makes the original throw while loading the item; Abyssal reports it as a content
  error (`content-packages.md` §6: the package is refused by default; the lenient mode keeps
  the first entry). Vanilla has none.

Unknown attributes are ignored. Vanilla uses `mindifficulty` on 5 elements: it is **not**
read (no effect) — reproduce.

**Default price info** (one per item, from the outer element): price = `baseprice`, sold =
`soldelsewhere` rule above, min/max = outer min/max when that is true else 0/0, the outer
level difficulty, buying multiplier, `displaynonempty`, `requiresunlock`, required faction,
lifetime limit; reputation requirements from the outer element's own `<Reputation>`
children. Its pool is empty.

Several current-form `<Price>` elements on one item: every one adds its children to the same
pool table (a pool defined twice → warning, the later one replaces it) and the **last** one
supplies the default price info.

**Legacy form** (`<Price locationtype="X" buyprice="P" …>` without `baseprice`): one entry
keyed by the location type identifier `X` (not `merchant`+X): price `buyprice` [0], sold
true, min = min(`minamount`/`minavailable` [1], 100), max = clamp(`maxamount`/`maxavailable`
[5], min, 100), `minleveldifficulty` [0], `buyingpricemultiplier` [1], `requiresunlock`,
`RequiredFaction`; `canbespecial` false, `displaynonempty` false, no lifetime limit, no
reputation requirements. Duplicate type → warning, replaced. If the item has entries but no
default price info, the default is: price = the smallest price over its entries (and the
default's own, none here), **not** buyable, min/max 0, can be special **true**. Note that a
legacy key such as `outpost` never equals a store pool such as `merchantoutpost`, so legacy
entries only matter for mods whose merchants use the location type identifier as store key.
Vanilla 1.15.40.0 has no legacy price elements.

**Derived prefab properties:**

- **can be sold** = the item has a default price info (any `<Price>` with `baseprice`, or a
  legacy entry). Items without one can never be sold, bought or requested.
- **can be bought (anywhere)** = default price info is buyable, or any pool entry is sold.
  Used only for the store's category buttons (§9.6).
- `allowsellingwhenbroken` (item prefab attribute, default false): §6.1.
- `cargocontaineridentifier` (default `metalcrate`): the crate a purchase is delivered in
  (§5.6, `initial-supplies.md` §5.3).

Vanilla summary (1.15.40.0, without Home & Harbor): 574 item prefabs have a price; 516 of
them can be special. Pools used by item data: `merchantoutpost`, `merchantcity`,
`merchantresearch`, `merchantmilitary`, `merchantmine`, `merchantengineering`,
`merchantarmory`, `merchantmedical`, `merchanthusk`, `merchantclown`, `merchantnightclub`,
`merchantarmoryadvanced` (used only by Home & Harbor), `merchanttutorial`. No vanilla item uses
`soldelsewhere`, `lifetimeavailable` or the legacy form; one uses `requiresunlock`
(`geneticmaterial_unresearched`); 29 elements set `RequiredFaction`; 32 set
`displaynonempty`; skill books use `buyingpricemultiplier="2.5"`.

### 2.2 Store settings of a location type (`<Store>` child of a location type)

At most one effective `<Store>` element per location type (a later one overwrites the values
it sets). Attributes (defaults = values when the type has no `<Store>` at all):

| Attribute | Default | Meaning |
|---|---|---|
| `maxreputationmodifier` | 0.1 | price effect at maximum reputation (§4.3) |
| `buypricemodifier` | 1.0 | factor on every buy price |
| `minreputationmodifier` | **see below** | price effect at minimum reputation (§4.3) |
| `sellpricemodifier` | 0.3 | factor on every sell price |
| `dailyspecialpricemodifier` | 0.5 | buy price factor of daily specials |
| `requestgoodpricemodifier` | 2.0 | sell price factor of requested goods |
| `requestgoodbuypricemodifier` | 5.0 | buy price factor of requested goods |
| `initialbalance` | 5000 | the store's starting and recovering balance (int) |
| `pricemodifierrange` | 5 | random price modifier range in percent (int) |
| `dailyspecialscount` | 1 | number of daily specials |
| `requestedgoodscount` | 1 | number of requested goods |
| `ShipyardPriceMultiplier` | 1.0 | submarine prices, not stores (shipyard spec) |

`minreputationmodifier` defaults to 1.0 when the type has no `<Store>` element; **inside a
`<Store>` element that omits it, it defaults to the max reputation modifier just read** (the
element's own `maxreputationmodifier`, else 0.1) — reproduce. Example: vanilla
`TutorialOutpost`'s `<Store>` sets neither, so both are 0.1.

The location type's `forcedstoreidentifiers` (comma-separated identifier list; `;` is not a
separator here, so `a;b` stays one pooled store key) adds store keys (§2.3).

Vanilla values: `City` initial balance **6000**, 3 daily specials, 3 requested goods;
`Outpost`, `Military`, `Research`, `Mine`, `uusi-turcu`, `newiapetus`: balance 5000, 1 and 1;
all of these set max 0.1, min 1.0, sell 0.3, specials 0.5, request sell 2, range 5 (buy 1 and
request buy 5 by default). `TutorialOutpost`: sell 0.3, range 5, 0 specials, 0 requested,
max = min = 0.1, balance 5000. `None`, `Abandoned`, `EndLocation`: no `<Store>` (defaults;
they have no merchants anyway).

### 2.3 Merchants and the store keys of a location

**Human prefab fields** (`outpost-generation.md` §2.4): `campaigninteractiontype` (`Store`
makes a merchant), `storeidentifier` (split at `;`, each part trimmed, empty parts dropped,
re-joined with `;`), `faction` (the NPC's own faction, may be empty).
**Store key of a merchant prefab** = the joined `storeidentifier` if it has at least one
part, else the prefab's identifier. The first pool decides the display name (§3.1).

**Store keys of an outpost parameter set**: the set of store keys of every merchant prefab in
every one of its NPC collections (`outpost-generation.md` §2.1 `npcs`; referenced entries
resolve to the NPC set's prefab; unresolvable entries are skipped). **No faction filtering**:
a clown merchant entry (`faction="clowns"`) contributes its key even at locations without the
clown faction, where the NPC never spawns (§15).

**Store keys of a location** (recomputed whenever stores are created, rebuilt or loaded):
the keys of every outpost parameter set whose `allowedlocationtypes` **contains** the
location's type identifier (an empty list matches nothing here, unlike outpost selection),
plus the type's forced store keys. In the original this is a hash set filled in collection
order (process-random, `campaign-map.md` §2.7); only the order in which store records are
created and saved depends on it. **Abyssal**: outpost parameter sets in content load order,
keys in NPC collection file order, then forced keys; duplicates dropped.

### 2.4 Vanilla merchants and stores (1.15.40.0, without Home & Harbor)

Merchant prefabs (set `outpostnpcs1` unless noted; all `behavior="StayInHull"` except clown
and husk merchants, which are `Passive`):

| NPC identifier | job | spawn point tag | faction | store key |
|---|---|---|---|---|
| `merchantoutpost` | watchman | shop | — | `merchantoutpost` |
| `merchantcity` | watchman | shop | — | `merchantcity` |
| `merchantuusiturcu` | watchman | shop | — | `merchantuusiturcu;merchantcity` |
| `merchantnewiapetus` | watchman | shop | — | `merchantnewiapetus;merchantcity` |
| `merchantmine` | watchman | shop | — | `merchantmine` |
| `merchantresearch` | watchman | shop | — | `merchantresearch` |
| `merchantmilitary` | watchman | shop | — | `merchantmilitary` |
| `merchantarmory` | watchman | armory | — | `merchantarmory` |
| `merchantmedical` | watchman | medical | — | `merchantmedical` |
| `merchantengineering` | watchman | engineeringstore (module flag EngineeringModule) | — | `merchantengineering` |
| `merchantnightclub` | (any) | nightclubcounter, required | — | `merchantnightclub` |
| `merchantclown` | assistant | clown (commonness 0, clownmodule) | clowns | `merchantclown` |
| `merchanthusk` | assistant | husk (commonness 0, huskmodule) | huskcult | `merchanthusk` |
| `armsdealer` | watchman | shop | — | `armsdealer` (in no outpost set; no item sells there) |
| `merchanttutorial` (set `tutorialnpcs`, `SpecialNpcs.xml`) | watchman | shop | — | `merchanttutorial` |

No item names the pools `merchantuusiturcu` or `merchantnewiapetus`, so those two stores sell
exactly the `merchantcity` assortment (the first pool is still the display-name candidate).

Store keys per location type (from the outpost parameter sets):

| Location type | Outpost set | Store keys |
|---|---|---|
| `Outpost` | `outpost` | merchantoutpost, merchantengineering, merchantmedical, merchantnightclub, merchantclown, merchanthusk |
| `Mine` | `miningoutpost` | merchantmine, merchantengineering, merchantmedical, merchantnightclub, merchantclown, merchanthusk |
| `Research` | `researchoutpost` | merchantresearch, merchantengineering, merchantmedical, merchantnightclub, merchantclown, merchanthusk |
| `Military` | `militaryoutpost` | merchantmilitary, merchantarmory, merchantnightclub, merchantengineering, merchantmedical, merchantclown, merchanthusk |
| `City` | `city` | merchantcity, merchantengineering, merchantarmory, merchantmedical, merchantnightclub, merchantclown, merchanthusk |
| `uusi-turcu` | `uusiturcu` | merchantuusiturcu;merchantcity, merchantengineering, merchantmedical |
| `newiapetus` | `newiapetus` | merchantnewiapetus;merchantcity, merchantengineering, merchantarmory, merchantmedical, merchantclown, merchanthusk |
| `TutorialOutpost` | `tutorialoutpost` | merchanttutorial |
| `None`, `Abandoned`, `EndLocation` | — | none |

Display names: text keys `storename.merchantarmory`, `storename.merchantclown`,
`storename.merchantengineering`, `storename.merchanthusk`, `storename.merchantmedical` exist;
every other vanilla store shows the generic `store` text.

### 2.5 Other inputs

- **Location level difficulty**: the location's level data difficulty (`campaign-map.md`
  §5.1); a location without level data counts as 0.
- **Location factions**: primary and secondary faction (`campaign-map.md` §4.21), and the
  campaign's faction records with reputation value, min and max (vanilla: −100…100 for every
  faction; initial coalition 5, separatists 0, huskcult −5, clowns −5).
- **Campaign settings**: `ShopPriceMultiplier` (0.1…3.0, default 1, `campaign-setup.md`);
  starting money.
- **Crew stat values** (talents; `character-info.md` §4.7): per crew character, the current
  value of a stat type (talent abilities, "non-saved") and saved (permanent) stat values keyed
  by (stat type, identifier). Stat types used here: `StoreBuyMultiplierAffiliated`,
  `StoreBuyMultiplier`, `StoreSellMultiplier`, `ExtraSpecialSalesCount`; talents' unlocked
  store item tags (`HasStoreAccessForItem`: some talent of the character lists a tag the item
  has). Crew characters = the crew manager's current characters, players and bots (single
  player; multiplayer: connected clients' living characters and the bots). Vanilla examples: captain talents give 0.1
  `StoreBuyMultiplierAffiliated` per faction and 3 `ExtraSpecialSalesCount`; doctor talents
  give `StoreBuyMultiplier` 0.3 on `chem` and 0.1 on `medical` items and 0.5
  `StoreSellMultiplier` on genetic material.

## 3. Store records

### 3.1 Fields

| Field | Notes |
|---|---|
| key | store key (§1); pools = key split at `;` (a key without `;` is its own single pool) |
| merchant faction | faction identifier, may be empty (§3.8) |
| balance | int, how much the store can pay for items the player sells |
| stock | ordered list of (item prefab, quantity ≥ 0) |
| daily specials | ordered list of item prefabs |
| requested goods | ordered list of item prefabs |
| price modifier | int percent, −range…+range |
| steps since specials updated | int |
| custom store type | plugin stores only (§13); empty for normal stores |

**Display name**: the first pool, left to right, for which `storename.<pool>` exists; else
the text `store`.

### 3.2 Price info of an item for a store

1. (Plugin stores may override the price info, §13.)
2. If the store key is empty → the item's default price info.
3. Otherwise each pool left to right: the first pool with a store price info for the item
   wins (even if that entry is not sold).
4. No pool matches → the default price info (none if the item has no price at all).

So in a pooled store `merchantuusiturcu;merchantcity`, an item with an entry for
`merchantuusiturcu` uses it even when `merchantcity` would sell it; with no entry for either
the default applies.

### 3.3 Can an item be bought from a store

Both must hold:

1. The price info (§3.2) exists and is "sold".
2. **Purchase requirements** (location data, not reputation values):
   - the location's level difficulty ≥ the price info's minimum level difficulty;
   - required faction empty, or equal to the location's primary or secondary faction;
   - reputation requirements empty, or **some** of their factions is the location's primary
     or secondary faction. The reputation **value** is not checked here: such items are in
     stock and listed, but the store screen disables them until the reputation is reached
     (§9.4). Buying them anyway is not blocked by the transaction itself (§5.3).

### 3.4 Creating a new store record

For a store key at a location (unsynced random stream for every draw, `random.md`):

1. Balance := the type's initial balance.
2. Stock := for every item prefab (collection order; Abyssal: content load order) that can
   be bought from the store (§3.3), one entry with its **initial quantity** (§3.5).
3. Generate daily specials and requested goods (§3.6).
4. Price modifier := uniform int in −range…+range (both inclusive).
5. Steps since specials updated := 0 (set by step 3). Merchant faction empty.

### 3.5 Initial quantity of one stock entry

- **Lifetime-limited item** (§3.7.7): quantity = min(max, what is left of its lifetime
  supply at this store). No random draw.
- **Otherwise**: q = uniform int in min…max (inclusive), then q = min(q + the location's
  world steps since visited, max) — a store that was not visited for a while starts fuller.
- Plugin hooks may change the result (§13).

Entries with quantity 0 are possible (min 0, or an exhausted lifetime supply).

### 3.6 Daily specials and requested goods

**Daily specials** (count = the type's `dailyspecialscount` + the largest
`ExtraSpecialSalesCount` stat of any crew character, truncated to int; 0 extra without crew):

1. Candidates: stock entries with quantity ≥ 1 whose price info (§3.2) exists, can be
   special and is not marked up by a plugin (§13); weight = 1 + (quantity − min) / max(1, min)
   (float, min = the price info's minimum); entries with weight < 0 skipped (cannot happen
   with quantity ≥ 1). A stock entry without a price info is a candidate with weight 1.
2. Clear the specials; repeat *count* times: stop if no candidates are left; pick one by
   weight (`random.md` §3.5, unsynced), append it, remove it from the candidates.

**Requested goods** (count = the type's `requestedgoodscount`):

1. Clear the list; repeat *count* times: pick one item prefab at random (unsynced; prefab
   collection sorted by numeric id, `random.md` §3.4) among prefabs that can be sold, are not
   a daily special, are not already requested, and whose price info **for this store**
   exists and can be special. Stop when there is none. The candidates are **all** priced
   items, not just the store's stock: a store can request things it never sells.
2. Steps since specials updated := 0.

### 3.7 Location-level operations

#### 3.7.1 Create stores

`campaign-map.md` §9.2 summarises; full rules (never on multiplayer clients):

1. Not forced and the location already has store records → nothing.
2. Recompute the location's store keys (§2.3).
3. If store records exist (forced rebuild):
   1. remove every store whose key is no longer one of the location's store keys (plugin
      stores decide for themselves, §13);
   2. every remaining store that was **not** added after a mid-round type change (§3.7.5):
      balance := max(balance, initial balance); build a fresh stock (§3.4 step 2); for every
      old stock entry whose item is also in the fresh stock, the fresh quantity := max(old,
      fresh) (old entries for items no longer buyable are dropped); replace the stock;
      regenerate specials and requested goods (§3.6); new price modifier (§3.4 step 4);
   3. add a new store (§3.4) for every store key without a record.
4. Else add a new store for every store key. A location with no store keys keeps **no**
   store collection at all (nothing is saved for it).

Callers: start of a campaign and arrival at a location (`campaign-map.md` §6.1, §10.3),
location type changes (§3.7.5), round end (§3.7.5).

#### 3.7.2 Update stores (one world step)

Run by `campaign-map.md` §10.4 for discovered locations (without creating missing stores)
and for the current location (creating them if the location has none). Never on clients.

1. No store records: create them (§3.7.1) if allowed, then stop; else stop.
2. Every store:
   1. balance < initial → balance := min(balance + int(initial / 10), initial). A balance
      above the initial value (from purchases) stays.
   2. For every item prefab (collection order): if it can be bought from the store (§3.3):
      missing from stock → append an initial entry (§3.5); present → quantity := min(quantity
      + 1, cap) with cap = max, or for lifetime-limited items min(max, lifetime supply
      left). **A quantity above the cap is cut to the cap** (§15). If it cannot be bought and
      is in stock → remove the entry.
   3. New price modifier; steps since specials updated + 1.
3. Add a new store for every store key of the location without a record (the keys are not
   recomputed here).

#### 3.7.3 Update specials

After a round's world steps, `max(1, steps)` times for every discovered location
(`campaign-map.md` §10.4); never on clients; nothing for a location without store records.
For each store: keep the specials if steps since specials updated < 3 **and** the number of
specials equals the expected count (§3.6, with the current crew's extra count) **and** none
of them is marked up (§13); otherwise regenerate specials and requested goods (§3.6). A store
with too few candidates for the expected count therefore regenerates at every world step.

#### 3.7.4 Clear stores

Drop the whole store collection (`campaign-map.md` §10.4: visited locations after more than 10
world steps without a visit; locations never visited at every step; end of campaign). The
"rebuild after round" flag and the "added after type change" set are reset. Lifetime supply
data is **not** cleared.

#### 3.7.5 Type changes during a round

When a location's type changes with stores (`campaign-map.md` §3.6): if a round is running,
set the location's "rebuild stores after round" flag and empty its "added after type change"
set (merchants in the loaded level keep using the old stores); otherwise rebuild now
(§3.7.1 forced). A type change without stores clears them (§3.7.4). Any store record added
while the flag is set is remembered in the set and is not re-rolled by the later rebuild. At
every round end and at single-player save-and-quit: each location with the flag clears it,
rebuilds (forced) and empties the set.

#### 3.7.6 Adding and replacing

Adding a store for a key that already has a record does nothing. Replacing (plugins) puts the
record in place of any record with the same key.

#### 3.7.7 Lifetime supply

Per location, per store key, per item: how many of the item the store can still put on its
shelf in total. Kept beside the store records so it survives rebuilds and clears, saved as
`lifetimestock` (`campaign-map.md` §13.2).

- **Left** = the stored number, or the price info's `lifetimeavailable` when nothing is
  stored.
- Removing stock (§7.1) reduces *left* by the amount actually removed (not below 0).
- Selling an item back (§7.1) increases *left* by 1.
- An item is lifetime-limited when its price info's `lifetimeavailable` ≥ 0.

### 3.8 Merchant faction

Each time the store screen is opened from a merchant, the store's merchant faction := that
NPC's faction (its prefab's `faction`, possibly empty; events can give NPCs another faction).
The **pricing faction** of a store = its merchant faction if not empty, else the location's
primary faction (none → no reputation effect). Saved with the store. Vanilla: clown and husk
merchants price by the clowns'/husk cult's reputation, every other merchant by the location
owner's.

## 4. Prices

All arithmetic in this section is 32-bit float in exactly this order (each step rounds to
float32); the final conversion truncates toward zero. On the target runtime a NaN or
out-of-range value converts to the smallest int, so the result is then 1.
`lerp(a, b, t)` = a + (b − a) × t, unclamped.

### 4.1 Buy price (per unit)

For item *p* at store *s*, with price info *i* (§3.2; none → price 0) and type settings of
the store's location:

1. x := buy price modifier × *i*.price
2. x := ((100 + *s*.price modifier) / 100) × x
3. x := x × *i*.buying price multiplier
4. if daily specials count (the default) and *p* is a daily special: x := daily special
   modifier × x
5. if *p* is a requested good: x := request-good **buy** modifier × x (always; this keeps a
   store from selling its requested goods cheaper than it pays for them)
6. x := x × reputation modifier (buying, §4.3)
7. x := x × the product of plugin buy multipliers (1 without plugins, §13)
8. x := x × campaign `ShopPriceMultiplier`
9. if the crew has characters (§2.5):
   - if the store's pricing faction (§3.8) is not empty and the player's affiliation with it
     is **positive** (its reputation is strictly higher than every other faction's; ties
     are not positive): x := x × (1 − max over crew of the current
     `StoreBuyMultiplierAffiliated`); x := x × (1 − max over crew of the saved
     `StoreBuyMultiplierAffiliated` for `all`); x := x × (1 − max over crew of [sum over the
     item's tags of the saved `StoreBuyMultiplierAffiliated` for that tag, plus, if *i*'s
     required faction equals the pricing faction and the item lacks that tag, the saved
     value for the faction]);
   - x := x × (1 − max over crew of the current `StoreBuyMultiplier`); x := x × (1 − max over
     crew of the sum over the item's tags of the saved `StoreBuyMultiplier` for that tag).
10. price := max(trunc(x), 1).

The "undiscounted" price shown struck through for a daily special (§9.4) is the same with
step 4 skipped.

### 4.2 Sell price (per unit)

1. x := sell price modifier × *i*.price (no price info → 0)
2. x := ((100 − *s*.price modifier) / 100) × x
3. if requested goods count (the default) and *p* is requested: x := request-good modifier
   × x
4. x := x × reputation modifier (selling, §4.3)
5. x := x × the product of plugin sell multipliers
6. if the crew has characters: x := x × (1 + max over crew of the current
   `StoreSellMultiplier`); x := x × (1 + max over crew of [sum over the item's tags of the
   saved `StoreSellMultiplier` for the tag + the saved value for `all`])
7. price := max(trunc(x), 1).

Not used for selling: buy price modifier, buying price multiplier, daily specials,
`ShopPriceMultiplier`. The price info's pool decides the base even when that pool does not
sell the item (e.g. selling a harpoon gun at a city uses the city entry, 212).

### 4.3 Reputation modifier

Faction = the store's pricing faction (§3.8); no faction or no faction record for it → 1.
v = its reputation value; Max, Min = its max and min reputation (ints); maxMod, minMod = the
location type's max/min reputation modifiers (§2.2).

| | v > 0 | v ≤ 0 |
|---|---|---|
| buying | lerp(1, 1 − maxMod, v / Max) | lerp(1, 1 + minMod, v / Min) |
| selling | lerp(1, 1 + maxMod, v / Max) | lerp(1, 1 − minMod, v / Min) |

Vanilla (0.1 / 1.0, range ±100): buy factor 0.9 at +100, 1 at 0, 2 at −100; sell factor 1.1
at +100, 0.5 at −50, 0 at −100 (sell prices then floor at 1 mk).

### 4.4 Line and crate totals

Line value = quantity × per-unit price (int). Crate total = sum of line values, each per-unit
price evaluated with the store's current state.

### 4.5 What does not change store prices

- Item condition and quality: never (they only decide **whether** an item can be sold, §6.1).
- The location's `PriceMultiplier` (set by the `SetPriceMultiplier` event action with target
  `Store`, saved on the location) is **not** used by store prices; it only scales healing
  costs (`GetAdjustedHealCost`). Reproduce: keep and save the value, ignore it here.
- Mechanical price multiplier: upgrades/repairs only.

## 5. Buying

### 5.1 The buy crate

Per store, an ordered list of (item, quantity, buyer). Changing the quantity of an item by Δ
(from the screen, §9):

- Δ > 0: refused if the crate already holds ≥ 100 of the item (`MaxQuantity`), or if crate
  quantity + Δ > the item's **buy availability** (below).
- An existing entry changes by Δ and is removed when it drops below 1; a new entry is
  appended only for Δ > 0.

**Buy availability** of an item = its stock quantity − the quantity already purchased from
this store this round (all purchases, immediate or not), not below 0; 0 if not in stock. The
"in stock" number shown in the list additionally subtracts the crate quantity.

An item appears on the buy list only if it can be bought from the store (§3.3) **and** the
controlled character may buy it: its default price info does not require an unlock, or the
controlled character has the talent unlock for it (`HasStoreAccessForItem`).

### 5.2 Confirming (Purchase button)

1. Copy the buy crate. Drop (without touching the crate) entries whose item can no longer be
   bought from the store, and entries whose item requires an unlock that no crew character has.
2. Total = sum of line values (§4.4). Nothing left, or bank balance < total → nothing happens.
3. If immediate delivery is allowed (single player: always; multiplayer: pointer §12) a
   message box asks how to deliver: header `newsupplies`, text
   `suppliespurchased.deliverymethod`, buttons `suppliespurchased.deliverymethod.deliverimmediately`
   and `suppliespurchased.deliverymethod.delivertosub`. Closing the store screen closes this
   box without buying.
4. On the choice (or directly with "to the sub" when immediate delivery is not allowed): mark
   every line immediate or not, run the transaction (§5.3), and for "to the sub" show a
   message box `newsupplies` / `suppliespurchasedmessage` with `[location]` = the current
   location's display name.

Reputation requirements are not re-checked here (the screen only disables those rows).

### 5.3 The purchase transaction

For store key *k* at the current location (missing store → nothing):

1. Per-unit buy prices of all lines are computed once, before any money moves.
2. For each line in order (quantity ≤ 0 skipped): value = quantity × price; try to pay it
   (§8; a value of 0 always succeeds); if the payment fails the line is dropped and the rest
   continue. Otherwise add it to the store's purchased list: merge into an existing entry of
   the same item **and** the same immediate flag (quantities add), else append a new entry
   (buyer = the controlled character's info id, `character-info.md` §5.7, or 0); the entry's
   delivered flag := its immediate flag; the store's balance += value.
3. Server or single player: deliver the immediate lines to the controlled character (§5.5);
   without a controlled character, to the main sub as cargo (§5.6) with an error logged.
4. Remove the bought quantities from the buy crate (entries reaching < 1 removed).
5. "Purchased items changed" → the screen refreshes.

Stock is **not** reduced now: the store subtracts purchases at round end (§7.1); during the
round the screen subtracts them from availability (§5.1).

### 5.4 Money effects

The bank decreases by each line's value; every line raises a money-change event ("money
lost", `round-flow.md` §18.1: lines of one purchase merge into one HUD message because they
share the `money` identifier; the first plays `UIMessage`). Plugin "money spent at location"
hooks run per successful payment.

### 5.5 Immediate delivery to a character

For each line, *quantity* times: create the item at the character's position in the
character's sub (an item that starts attached, e.g. an attachable holdable, is dropped
first); try to put it into the character's inventory in its allowed slots **minus** the
health-interface slots (so a bought prosthetic never replaces a limb); if that fails, into
the first item in the character's inventory whose own container draws its inventory, is
accessible and accepts the item; if that fails too, the item stays on the floor where it was
created. Each created item then gets the "spawned" treatment (§5.7). Lines are marked
delivered.

### 5.6 Delivery to the submarine (cargo)

At the **start of the next round** (`round-flow.md` §5.4 step 3a): all purchased lines that
are not immediate, from every store, in store then line order, are delivered to the main
sub; then the purchased list is cleared. Delivery of a list to a sub:

1. Empty list → nothing.
2. Waypoint = a random waypoint of spawn type `Cargo` of that sub (unsynced; `random.md`
   §3.4 predicate pick); none → warning and a random `Human` spawn waypoint; none → error,
   nothing delivered.
3. Cargo room = the hull at the waypoint; none → error, nothing delivered.
4. If the sub is the main sub, some line is not yet delivered with quantity > 0, and
   notifications are on: an in-game message box (no header, icon style
   `StoreShoppingCrateIcon`) with text `CargoSpawnNotification`, `[roomname]` = the cargo
   room's display name.
5. Reusable crates: every item tagged `crate` that is interactable for the player team, not
   hidden, not removed, not tagged `cargomission`, in the sub or a connected sub of
   the same type, and inside one of their cargo rooms (hulls of their `Cargo` waypoints, plus
   the chosen cargo room).
6. For each line: mark delivered; position = the cargo position of the cargo room for the
   item (`initial-supplies.md` §5.3 step 3, unsynced X); then *quantity* times: create the
   item at that position in the waypoint's sub; find or create its crate
   (`initial-supplies.md` §5.3 — reuse a listed crate that probably fits and matches the
   crate id or tag, else create one at the room's cargo position, drop it if it cannot hold
   the item, and try to put the new crate into a `cargocontainer` shelf of that room); put the
   item in (automatic put, no user); "spawned" treatment (§5.7); give the **crate** (or the
   item if it has no crate) the `Cargo` campaign interaction icon (`npc-interactions.md`).

Wearable items created here draw their variant from the synced stream (`game-loop.md` §8.2),
like any created item.

### 5.7 Spawned purchased items

- Wi-Fi components get the team of the character holding the item, else of the item's (or
  its root container's) sub, else team 1.
- ID cards: if the line has a buyer id ≠ 0: immediate lines initialise the card now; cargo
  lines are remembered and initialised after the crew has spawned (`round-flow.md` §5.4
  step 3h). Initialising = find the crew character whose info id equals the buyer id, pick
  their main-sub crew spawn point (`character-info.md` §7.1) and initialise the card for that
  owner (`character-info.md` §9.2). No such character → nothing.

## 6. Selling

### 6.1 Sellable item rule

An item can be sold if all hold:

1. Not removed; its prefab can be sold (§2.1); the item instance is not flagged "disallow
   selling" (swapped-out prosthetics are).
2. Not "spawned in a non-player outpost or submarine" — unless the item is flagged "allow
   selling although spawned in the current outpost", or the loaded level is the player's own
   outpost (Home & Harbor). In short: an outpost's own items (taken or stolen) cannot be sold
   back.
3. Condition ≥ 90 % unless the prefab has `allowsellingwhenbroken` (vanilla: artifacts and
   genetic material).
4. Not already sold (confirmed sold entities, §6.4) and not one of the not-yet-identified sold
   items of its prefab (multiplayer).
5. Every container it is in (up the chain) shows its inventory and is accessible (no hidden
   inventories, e.g. circuit boxes; no locked containers).
6. If the item is a container with contents: sellable when it is empty; or when its contents
   are all unsellable (rule 1) and the container removes its contents on deconstruction; or
   when every content item has already been sold. Otherwise not (sell the contents first).

### 6.2 Items for the Sell tab (character inventory)

Items of the **controlled** character's inventory, recursively, that pass §6.1 and:

- an item worn in an equipment slot (head, inner clothes, outer clothes, headset, ID card,
  health interface, any prosthetic slot — **not** the bag slot) is excluded unless every slot
  it may go into is such an equipment slot;
- an item inside a container that sits in an equipment slot is excluded.

Grouped per prefab with a count, in enumeration order; only prefabs with a price info for the
store (§3.2, i.e. any priced item) are listed. Sell crate entries larger than what is now in
the inventory are reduced to match.

### 6.3 Items for the Sell-from-sub tab

Items of the main sub and of connected subs of the **same type** (not the docked outpost)
that: are not inside a character's inventory; are not attached attachables; are not wires
with any connection; are interactable for the player team together with every container
above them; have no container above them tagged `dontsellitems` or with a component that
forbids selling its contents (circuit boxes); and pass §6.1. Grouped per prefab as in §6.2.
Recomputed every 1.5 s while the store screen is open (§9.7).

### 6.4 Sell crates and confirming (Sell button)

Each sell tab has its own crate per store; adding Δ is refused when crate quantity + Δ > the
number of matching sellable items (§6.2/§6.3). In multiplayer the total number of entries is
also limited (§12).

The Sell button first opens a confirmation box: header `FireWarningHeader`, text
`CampaignStore.SellWarningText`, buttons `Yes` / `No`. On Yes:

1. Copy the tab's crate; drop entries without a price info. Total = sum of line values.
   Nothing left, or total > the store's balance → nothing.
2. Per-unit sell prices of all lines are computed once.
3. For each line: value = quantity × price; **if the store's balance < value the line is
   skipped**; matching items = the current sellable items of that prefab (§6.2/§6.3) in
   enumeration order; count = min(quantity, matches); the first *count* items are recorded as
   sold (item, its id, seller, origin) and, in single player, queued for removal (contained
   items go with their container); store balance −= value; bank += value (single player;
   money-gained notification, `round-flow.md` §18.1); the line is removed from the crate.
   (Value uses the requested quantity even if fewer items matched; through the screen this
   cannot differ.)
4. "Sold items changed" → the screen refreshes.

The money is paid now; the store's **stock** grows at round end (§7.1).

## 7. Round boundaries

### 7.1 Stock update

At the end of a round **with a transition** (`round-flow.md` §9.1 step 2), and at
single-player save-and-quit while in a friendly outpost, for the **current** location:

1. Sold items: for each store key with sold items and an existing store, for each sold item:
   if the store has a stock entry for the prefab: lifetime-limited → *left* + 1 and quantity
   := min(quantity + 1, min(max, left)); otherwise quantity + 1 (**no cap**). Items the store
   does not stock are lost.
2. Clear the sold lists (and the client's sold-entity bookkeeping).
3. Purchases: for each store key with purchases and an existing store, for each purchased
   line: if in stock, quantity := max(quantity − line quantity, 0) and for lifetime-limited
   items *left* −= the amount actually removed.

The purchased list itself is kept until delivery (§5.6); save-and-quit therefore saves it as
`cargo`, and the next loaded round delivers it.

### 7.2 Crates

At every round end (single player): the buy crate and both sell crates of every store are
emptied. Crates survive closing and reopening the store screen within a round. They are not
saved.

### 7.3 World steps

After the round's world steps (`campaign-map.md` §10.4): stores update (§3.7.2) and specials
update (§3.7.3). Stores of locations not visited for more than 10 steps are cleared (§3.7.4)
and recreated on the next visit, with quantities raised by the steps since the visit (§3.5).

## 8. Money

- **Single player**: one campaign bank wallet (`save-format.md` §5.14): balance int,
  clamped to 0…1 073 741 823 on every change. New campaigns start with the settings' initial
  money (`campaign-setup.md`).
- **Paying** (`TryPurchase`): a price of 0 always succeeds; otherwise succeeds only if
  balance ≥ price, then the balance drops by the price, a money-changed event fires (HUD
  message, `round-flow.md` §18.1) and plugin "money spent" hooks run.
- **Receiving** (selling): balance += amount, money-changed event.
- The store's own balance is a plain int on the store record, unclamped; buying raises it
  without limit, selling lowers it (never below 0 through the screen because totals are
  checked).
- **Multiplayer** (pointer only, networking/campaign MP spec): personal wallets plus the bank;
  purchases are paid from the buyer's wallet; the balance element shows total, bank and
  wallet (§9.3); permissions `ManageMoney`, `SellInventoryItems`, `SellSubItems`,
  `ManageCampaign`.

## 9. The store screen

### 9.1 Opening and closing

- Opened by interacting with a merchant (`npc-interactions.md`): the campaign interface is
  shown with the Store tab selected for that NPC; the store with the NPC's store key at the
  current location becomes the active store, the header shows its display name, its merchant
  faction is set (§3.8), the sellable item lists are rebuilt and the screen refreshes. If the
  key is empty or the location has no such store: no active store, an error is logged (the
  lists are empty and the confirm button is hidden). If the NPC belongs to a hostile faction it
  also speaks `dialoglowrepcampaigninteraction` (at most once per 60 s); the store still opens.
- While shown (single player): the game keeps running (the store does **not** pause it);
  character controls are disabled; the chat box is closed and its previous state restored on
  close; the crew HUD and other HUD parts hide (`turret-hud.md` §2 conditions, HUD lock).
- Closed by Escape or the right mouse button (single player), and (multiplayer) when no
  merchant is within 90 % of the interaction distance; closing also closes an open delivery
  prompt (§5.2). If the active store disappears while the screen is open, the screen closes.
- Changing the current location resets the category, the search text and the tab (Buy),
  if any store item can be bought there.
- The active tab, category, search text and per-tab sorting persist between openings within
  a session; the whole screen is rebuilt when the resolution changes.

### 9.2 Containers

The campaign interface is a full-screen frame (style `InnerGlow`, black). The Store tab is a
full-size frame (black, alpha 0.9) holding, at its centre, a 125 % frame with style
`OuterGlow` (black, alpha 0.7, not focusable) and a 95 % frame (no style) that is the **tab
container** for the two panels below.

### 9.3 Layout

Two panels inside the tab container, each 45 % of its width and full height, the store panel
anchored bottom-left and the crate panel bottom-right; each has a maximum width of
650 × xScale when the screen's horizontal aspect ratio is < 1.4, else 560 × xScale, and a
maximum height of the container height minus the bottom of the HUD's top button area. Both are
vertical, stretching layout groups with 1 % spacing; row heights below are fractions of the
panel height in fourteenths.

**Store panel (left):**

1. Header (0.95/14), horizontal, 0.5 % spacing: a square image `StoreTradingIcon`, then the
   store name (`store` until a store is selected), `LargeFont`, upper case.
2. Balance row (0.75/14), two halves, 0.5 % spacing:
   - left: label `campaignstore.storebalance` (Font, bottom-left, upper case, vertical
     auto-scale) over the store's balance (`currencyformat`, `SubHeadingFont`, scale 1.1,
     white);
   - right (focusable, tooltip `campaignstore.reputationtooltip`): label
     `reputationmodifier` over the **reputation effect**: r = round-half-to-even((reputation
     modifier for the active tab − 1) × 100); text "+r%" for r > 0, "r%" otherwise; colour
     `ColorReputationNeutral` at 0, else for buying `ColorReputationLow` when r > 0 and
     `ColorReputationHigh` when r < 0, for selling the reverse.
3. Tab row (0.4/14): three buttons (style `GUITabButton`), each a quarter of the width:
   `campaignstoretab.Buy`, `campaignstoretab.Sell`, `submarine` (sell from sub). The selected
   tab's button is selected.
4. List area (11.9/14): a framed box (default frame style) containing a horizontal stretching
   group 90 % × 95 % centred, spacing 1.5 %:
   - category column (8 % width, 2 % spacing): square buttons, first `CategoryButton.All`
     (tooltip `MapEntityCategory.All`), then one per item category (enum order, `None`
     excluded) for which **some** item prefab can be bought anywhere (§2.1), style
     `CategoryButton.<Category>`, tooltip `MapEntityCategory.<Category>`; each button's height
     then follows its sprite's aspect ratio. Vanilla: All, Medical, Weapon, Diving,
     Equipment, Fuel, Electrical, Material, Alien, Misc;
   - right column (92 %, stretching, 1.5 % spacing): a sort/filter row (8 % height,
     horizontal, 1.5 %): sort group (40 %: label `campaignstore.sortby` over a dropdown with
     `sortingmethod.AlphabeticalAsc`, `sortingmethod.PriceAsc`, `sortingmethod.PriceDesc`)
     and filter group (60 %: label `serverlog.filter` over a text box with a clear button,
     clipped overflow); then the item list (92 %), one list box per tab (scroll bar always
     shown), only the active tab's visible.

**Crate panel (right):**

1. Header (0.75/14), right-anchored: square `StoreShoppingCrateIcon`, text
   `campaignstore.shoppingcrate` (`LargeFont`, right-aligned, upper case).
2. Player balance (0.75/14): single player: one right-anchored column (max width 120 × GUI
   scale, text-scale adjusted): label `campaignstore.balance` (Font, bottom-right, upper case)
   over the bank balance (`SubHeadingFont`, scale 1.1, white, auto-scaled to fit).
   Multiplayer: three columns total / bank / wallet (§12).
3. Divider (0.6/14): image `HorizontalLine` at the bottom.
4. Crate area (11.9/14): frame with a vertical stretching group 90 % × 95 % centred, spacing
   1.5 %:
   - crate list (80 %), one list box per tab, space kept for the scroll bar;
   - relevant balance row (5 %): label `campaignstore.balance` (Buy) or
     `campaignstore.storebalance` (sell tabs), and right-aligned the bank balance or the
     store's balance (`SubHeadingFont`, scale 1.1);
   - total row (5 %): label `campaignstore.total`, right-aligned crate total
     (`SubHeadingFont`, scale 1.1), **red** when the bank cannot pay it (Buy) or it exceeds
     the store's balance (sell tabs), else white;
   - button row (10 %, right-anchored): confirm button (35 % width, upper case;
     `CampaignStore.Purchase` on Buy, `CampaignStoreTab.Sell` on the sell tabs) and
     `campaignstore.clearall` (35 %, upper case).

### 9.4 Item rows

Every row (store list or crate list) is a frame of height int(80 × yScale) (style
`ListBoxElement`) with a horizontal stretching group 95 % wide, 1 % spacing, centred left:

1. Icon (if the prefab has an inventory icon or sprite): width = 0.9 × row height, 90 %
   high, scaled to fit, colour = the icon's colour (inventory icon colour or sprite colour),
   × 0.5 when the row is created disabled for lack of permission.
2. Name and quantity (width 0.635 of the row minus the icon's share), a vertical group:
   - name: the prefab name, `SubHeadingFont`, scale 0.85, bottom-left, 40 % high, shortened
     with an ellipsis to the width, shadowed when the row is a deal;
   - store lists: quantity label (Font, scale 0.85, 30 %): `campaignstore.instock` (Buy),
     `campaignstore.ownedinventory` (Sell) or `campaignstore.ownedsub` (Sell from sub), with
     `[amount]`; then the owned label (30 %, top-left);
   - crate lists: a row (60 % high, indented by the name's padding): a number input (40 %
     width, int, minimum 0, maximum = availability §5.1/§6.4, value = crate quantity) and the
     owned label (60 %, centre-left); the row's hover and selected colours are transparent;
   - deal rows (daily special on Buy, requested good on the sell tabs): a `StoreDealIcon`
     at the centre-right of this area, half of a 0.9-height square.
3. Price area (width 0.365 minus the button's share): price text (`SubHeadingFont`,
   right-aligned, centred, half high) = the current per-unit buy price (Buy) or sell price
   (sell tabs), coloured with the deal colour (`StoreDealIcon` style colour, vanilla
   40,108,46) for deals, else white; for deals a struck-through smaller price below it
   (`SmallFont`, centred) = the price without the deal (§4.1 last paragraph, or §4.2 without
   step 3).
4. Button (square, 0.9 of the row height): store lists `StoreAddToCrateButton` (adds 1;
   disabled when the shown quantity is 0), crate lists `StoreRemoveFromCrateButton` (removes
   the whole entry).

**Owned label**: the number of the prefab owned by the crew: items in the main sub and its
connected same-type subs (not attached, not connected wires, interactable with all their
containers, not inside a character), plus items in inventories of crew characters, plus
not-immediate purchases of this store this round. `campaignstore.owned` with `[amount]`;
for `displaynonempty` items where some owned ones are at ≤ 5 % condition:
`campaignstore.ownedspecific` with `[nonempty]` and `[total]`. Empty when none are owned.

**Enabled state**: Buy rows: permission and shown quantity > 0 and reputation requirement met
(below); sell rows: permission and quantity > 0; crate rows: permission. A disabled row dims
icon, name, quantity, owned and price texts to alpha 0.7 (deal price: deal colour × 0.7),
disables the button or number input and dims the deal icon.

**Reputation requirement** of a row: the faction checked is the store's pricing faction if
the price info has a requirement for it; else the first requirement faction that is the
location's primary or secondary faction; else the pricing faction. Met when there is no
requirement, or round-half-to-even(the campaign's reputation with that faction) ≥ the
required value (a requirement for a faction without a record is never met).

**Row tooltip**: the prefab tooltip (name in `TextColorBright`, package line for non-vanilla
items, description, wearable lines, skill requirement hints; `inventory-hud.md` §9.3–§9.4
prefab parts); then, if owned: two blank-line-separated lines — the owned text, or
`campaignstore.ownednonempty` and `campaignstore.ownedtotal` (`[amount]`); then if the row has
a reputation requirement > 0: `campaignstore.reputationrequired` with `[amount]` = int value
and `[faction]` = `faction.<id>`, orange when not met, green when met. The tooltip carries no
price (prices are only in the row's price area).

**Purchased but not delivered**: the screen has no separate list of them. They show only as
a lower "in stock" number on the Buy rows (§5.1) and as part of the owned count (cargo-bound
purchases only); the reactor-fuel check at round end also looks at them (`round-flow.md`, low
fuel warning). They are delivered at the next round start (§5.6) with the cargo message.

### 9.5 Deal groups

Each store list starts (when the store has deals) with a group: Buy → daily specials, Sell and
Sell-from-sub → requested goods. Height = (number of deals + 1) × int(80 × yScale) + 3, full
list width. Contents:
a header row 95 % wide (icon `StoreDealIcon`, 90 % high; text `campaignstore.dailyspecials`
or `campaignstore.requestedgoods`, `LargeFont`, deal colour; an info button `GUIButtonInfo`
at the text's right with the tooltip `campaignstore.dailyspecials.info`, `[worldsteps]` =
max(3 − steps since specials updated, 0), on both kinds), the deal rows, and a 3-pixel
`HorizontalLine` at the end.

- Buy group: the daily specials that can be bought (§3.3, §5.1), each as a row; a special
  not in stock is shown with quantity 0. The group is rebuilt when its count changes; with no
  such specials there is no group.
- Sell groups: every requested good, with the owned quantity (0 if none, shown disabled).
- The category and text filters do **not** hide deal rows (they apply only to direct list
  rows) — reproduce.

### 9.6 Tabs, categories, search, sorting

- **Tab change**: select the tab's button, set its sorting in the dropdown, switch labels
  (§9.3), update category buttons, totals, confirm/clear buttons, re-filter, show the tab's
  lists.
- **Category buttons**: a category button is enabled only if some entry of the active tab's
  source (Buy: the store's stock; sell tabs: the sellable item groups) has that category.
  Clicking a button that is not selected selects its category and clears the search text;
  clicking the selected one (or All) clears the category. Changing the category scrolls the
  list to the top.
- **Search**: typing filters by "name contains the text" (case-insensitive ordinal) across
  all categories and **clears the selected category**.
- **Row visibility**: (Buy tab or quantity > 0) and category matches (flag test) and name
  matches. Sell rows with quantity 0 are hidden (requested goods excepted, §9.5).
- **Sorting** (per tab, default alphabetical; the crate lists always sort by category):
  - primary key always: unmet reputation requirement value ascending (met = 0), so locked
    rows go to the end;
  - alphabetical: prefab display name (ordinal string compare under invariant globalization),
    ties by identifier (invariant case-insensitive);
  - price ascending/descending: first sort alphabetically, then sort by the current buy
    (Buy list) or sell (other lists) per-unit price;
  - category: alphabetical first, then by the numeric category flags value;
  - deal groups are sorted the same way inside; the group itself stays first.
  Each sort uses the runtime's `List.Sort` algorithm (not stable for > 16 rows; Abyssal
  uses the .NET-compatible sort, `crates/abyssal-content/src/jobs/sort.rs`, applied to the
  same input order — the alphabetical pass gives a total order, so ties only arise in the
  price and category passes).

### 9.7 Refresh

The screen rebuilds rows in place (keeping scroll positions) when: the store is selected;
reputation of the location changes; the buy crate, the sell crates, the purchased list or the
sold list change; the permissions change; the bank balance changes while on Buy; every 1.5 s
the owned counts and the sub's sellable items are recounted and a change triggers a refresh.
Crate rows whose quantity changed flash green.

### 9.8 Interaction

- Add button: +1 to the tab's crate (§5.1/§6.4). Number input: the difference between the new
  value and the crate quantity is applied (while the text box is being edited, changes wait
  until it loses focus). Remove button: the whole quantity.
- Clear all: removes every entry of the active tab's crate (enabled with permission and a
  non-empty crate).
- Confirm button: enabled when a store is active, permission, non-empty crate and affordable
  (Buy: bank ≥ total; sell: total ≤ store balance); visible when a store is active. Buy →
  §5.2; sell tabs → §6.4.
- Money changes show HUD messages (`round-flow.md` §18.1).

### 9.9 Text keys used

`store`, `storename.<pool>`, `campaignstore.storebalance`, `reputationmodifier`,
`campaignstore.reputationtooltip`, `campaignstoretab.Buy`, `campaignstoretab.Sell`,
`submarine`, `MapEntityCategory.All`, `MapEntityCategory.<Category>`, `campaignstore.sortby`,
`sortingmethod.AlphabeticalAsc`, `sortingmethod.PriceAsc`, `sortingmethod.PriceDesc`,
`serverlog.filter`, `campaignstore.dailyspecials`, `campaignstore.requestedgoods`,
`campaignstore.dailyspecials.info`, `campaignstore.shoppingcrate`, `campaignstore.balance`,
`campaignstore.total`, `campaignstore.clearall`, `CampaignStore.Purchase`,
`CampaignStoreTab.Sell`, `campaignstore.instock`, `campaignstore.ownedinventory`,
`campaignstore.ownedsub`, `campaignstore.owned`, `campaignstore.ownedspecific`,
`campaignstore.ownednonempty`, `campaignstore.ownedtotal`, `campaignstore.reputationrequired`,
`faction.<id>`, `FireWarningHeader`, `CampaignStore.SellWarningText`, `Yes`, `No`,
`newsupplies`, `suppliespurchased.deliverymethod`,
`suppliespurchased.deliverymethod.deliverimmediately`,
`suppliespurchased.deliverymethod.delivertosub`, `suppliespurchasedmessage`,
`CargoSpawnNotification`, `currencyformat`, `moneygainformat`, `moneyloseformat`,
`dialoglowrepcampaigninteraction`. All from the install (`abyssal-l10n`); none are ours.

## 10. Sounds

| When | Sound type (`audio.md` §4) |
|---|---|
| add to crate, remove from crate, Clear all | `Cart` |
| Purchase button; Yes in the sell confirmation | `ConfirmTransaction` |
| Sell button (opens the confirmation), tab, category, info and message-box buttons | `Select` (button default) |
| number input + / − | `Increase` / `Decrease` |
| bank change message (purchase line, sale line) | `UIMessage` (`round-flow.md` §18.1) |

No world sounds: buying and selling have none in the original; delivered items and crates
are created silently.

## 11. Saving

- Store records and lifetime supply: inside each `location` (`campaign-map.md` §13.2 writes,
  §13.5 reads). Details owned here:
  - write: `store` with `Identifier` (key), `MerchantFaction` (written even when empty),
    `Balance`, `PriceModifier`, `StepsSinceSpecialsUpdated`, `CustomStoreType` only for plugin
    stores; children `stock` (`id`, `qty`) in stock order (entries with quantity 0 are
    written), then `dailyspecials` and `requestedgoods` (each only if non-empty) with `item`
    (`id`) children;
  - read (names case-insensitive): `identifier` (empty → the element is discarded),
    `MerchantFaction` [empty], `balance` [the type's initial balance], `pricemodifier` [0],
    `StepsSinceSpecialsUpdated` [0]; `stock` entries with an empty or unknown id or
    `qty` < 1 are skipped (so 0-quantity entries are dropped on load and come back with a
    fresh random quantity at the next store update); special and requested `item` entries
    with an empty or unknown id are skipped; a loaded key is **added to the location's store
    keys** (so a store of a former type survives until the next forced rebuild); plugin hooks
    may load custom stores first (§13). After all, if any `store` element existed, records are
    created for store keys without one.
  - Abyssal keeps the record order as loaded and writes new records in creation order.
- Purchased items: `cargo` (`save-format.md` §5.12), grouped by store in store order; read:
  store key default `merchant`, immediate lines count as delivered.
- Bank: `Wallet` (`save-format.md` §5.14).
- Not saved: crates, sold items, the "rebuild after round" flag and set, the active tab and
  filters.
- Single-player save-and-quit in a friendly outpost runs §7.1 before saving and §3.7.5's
  rebuild.

## 12. Multiplayer (pointers only)

For the networking/MP campaign specs; nothing here is needed for single player:

- Stores are created and updated only by the server; clients receive them; the client keeps
  its active store by its merchant across store replacements.
- Crates, purchases and sold items are campaign state sent between client and server; client
  limits: at most 32 stores per list, 5000 purchased entries, 10 000 sold items. Selling from
  the sub: the client sends counts; the server picks the items. Sold entities stay "local"
  until the server confirms.
- Permissions: Buy always; Sell needs `SellInventoryItems`, Sell-from-sub needs `SellSubItems`
  (or `ManageCampaign`, owner, or nobody having the permission); immediate delivery needs the
  server setting, `ManageCampaign` or ownership.
- The server rejects purchases when no merchant is within the interaction distance; the
  client closes the screen at 90 % of it.
- Wallets: personal wallets and the bank; the balance element shows total, bank and wallet
  columns (total and bank only for `ManageMoney`).

## 13. Plugins and Home & Harbor (boundary, phase 8)

Hook points to keep as no-ops until plugins exist (`plugins` ledger): custom store records
(own price-info override, own keep-on-rebuild rule, own save data and `CustomStoreType`, a
load hook that may claim a saved `store` element), item availability (may change initial
quantities, also above lifetime limits), buy price multiplier (a factor > 1 marks the item
"marked up": not a special candidate, and forces a specials regeneration), sell price
multiplier, money spent at a location, leaving the outpost.

Home & Harbor data (data only, behaviour needs its plugin): its own location types
(`BuddingOutpost`, `PlayerOutpost`, `DescendantOutpost`, …) with `<Store>` elements, forced
pooled store `merchantoutpostdescendants;merchantarmorydescendants;merchantmedicaldescendants;merchantresearchdescendants;merchantengineeringdescendants`
on `PlayerOutpost` (matching the `merchanteverythingdescendants` NPC), descendant merchants
whose keys fall back to vanilla pools (`merchantoutpostdescendants;merchantoutpost`, …,
`merchantarmorydescendants;merchantarmoryadvanced`), a store front workstation item with a
store key, and the "player's own outpost" selling rule (§6.1 rule 2).

## 14. Worked examples (vanilla data, no Home & Harbor, no talents, `ShopPriceMultiplier` 1)

### 14.1 Stores of a coalition outpost

A location of type `Outpost`, primary faction `coalition`, no secondary faction, level
difficulty 12, created at the campaign start (world steps since visited 0).

Store records created (§3.7.1), with buyable item counts (§3.3):

| Store | Items in stock list |
|---|---|
| merchantoutpost | 131 (sum of min 374, sum of max 738; 26 items with min = max) |
| merchantengineering | 34 |
| merchantmedical | 24 |
| merchantnightclub | 9 (beer ×2, energy drink, ethanol, hyperzine, meth, opium, rum, tonic) |
| merchantclown | 4 (ethanol, fertilizer, bike-horn arm prosthetic, watering can) |
| merchanthusk | 4 (antibiotics, antibloodloss2, diving knife, steroids) |

The clown and husk stores exist with stock although their merchants never spawn here. In
`merchantoutpost`, `rifleblueprint` (coalition ≥ 40) and `hmgblueprint` (coalition ≥ 80) are
listed but disabled at the initial reputation 5. Separatist uniforms (`RequiredFaction
separatists`) are absent. With difficulty 30 the outpost list grows to 180 items, at 60 to
190 (items gated by `minleveldifficulty` 15, 30, 40…).

Selected `merchantoutpost` entries (price, min…max): fuel rod 150, 2…5; oxygen tank 75,
10…10; welding fuel tank 120, 6…6; bandage (`antibleeding1`) 30, 25…25; revolver round 18,
12…12; diving mask 90, 5…5; diving suit 162, 2…5; screwdriver 10, 10…10; toolbelt 65, 4…5;
harpoon gun 255, 1…5. Not sold here but priced here for selling: SMG 585 (bought only from
military and armory stores, from difficulty 15), uranium 65 (bought only at mines),
fulgurium 260.

Initial fuel rods: uniform 2…5; a store recreated after 2 unvisited world steps: min(q + 2,
5), i.e. 4 or 5.

Daily special weights (one special at an Outpost): fuel rod with quantity 4 → 1 + (4 − 2)/2
= 2.0; bandage with 25 → 1 + 0/25 = 1.0; screwdriver 10 → 1.0; diving suit with 5 → 1 +
3/2 = 2.5. Items with `canbespecial="false"` (clown mask, clown costume, bike horn, toy hammer)
are never picked.

### 14.2 Prices at `merchantoutpost`

Per-unit buy / sell prices (§4.1, §4.2; float32, truncated), price modifier 0 unless noted:

| Item (price) | rep 0 | rep 25 | rep 50 | rep 100 | rep −50 | rep −100 |
|---|---|---|---|---|---|---|
| fuel rod (150) | 150 / 45 | 146 / 46 | 142 / 47 | 135 / 49 | 225 / 22 | 300 / 1 |
| oxygen tank (75) | 75 / 22 | 73 / 23 | 71 / 23 | 67 / 24 | 112 / 11 | 150 / 1 |
| screwdriver (10) | 10 / 3 | 9 / 3 | 9 / 3 | 9 / 3 | 15 / 1 | 20 / 1 |
| revolver round (18) | 18 / 5 | 17 / 5 | 17 / 5 | 16 / 5 | 27 / 2 | 36 / 1 |

Price modifier +5 at rep 0: fuel rod 157 / 42 (150 × 1.05 = 157.5; 45 × 0.95 = 42.75);
modifier −5: 142 / 47. Fuel rod as daily special (modifier 0, rep 0): 75, struck-through 150.
Fuel rod as requested good (modifier 0, rep 0): buy 750 (×5), sell 90 (×2).

Reputation effect text on the screen: rep 50 → Buy "-5%" (`ColorReputationHigh`), Sell "+5%"
(`ColorReputationHigh`); rep −30 → Buy "+30%" (`ColorReputationLow`), Sell "-30%"
(`ColorReputationLow`).

### 14.3 A purchase and a sale

Bank 8000, store balance 5000, rep 0, modifier 0. Crate: 3 fuel rods + 10 revolver rounds =
450 + 180 = 630. Purchase "to the sub": bank 7370 (two money events, −450 and −180, shown as
one merged message), store balance 5630, purchased list (fuel rod 3, revolver round 10),
shown "in stock" fuel rods: q − 3. Round ends with a transition: stock fuel rods q − 3,
revolver rounds 2. Next round start: both prefabs use the default crate id `metalcrate`, so
the 13 items go into one new metal crate (if its slots hold them; more crates otherwise, or
into an existing reusable metal crate in a cargo room) at the main sub's cargo room, and the
cargo message box appears.

Selling 2 welding tools (each 45) from the inventory: confirmation, store balance 5630 − 90 =
5540, bank +90; the tools vanish now. At round end the store's welding tool stock + 2 (even
above its max 5; cut to 5 at the next world step, §3.7.2).

### 14.4 Pooled store

`merchantuusiturcu;merchantcity` at Uusi-Turcu: no item has a `merchantuusiturcu` entry, so
every lookup falls through to `merchantcity`: oxygen tank 67 (0.9 × 75), 15…15; harpoon gun
not sold (city entry `sold="false"`), sells for 63 (0.3 × 212 = 63.6). Display name: `store`.

## 15. Edge cases and quirks (reproduce)

- Clown/husk stores exist at every Outpost/Mine/Research/Military/City location (§2.3).
- `minreputationmodifier` default inside `<Store>` = the max modifier (§2.2).
- `mindifficulty` is ignored; child `canbespecial` is ignored (§2.1).
- Max stock = max(min(max, 100), unclamped min) (§2.1).
- Requested goods can be items the store never sells; requested goods are 5× more expensive
  to buy (§3.6, §4.1).
- Reputation requirements are only checked by the screen (§3.3, §5.2).
- Sold items raise stock without a cap; the next world step cuts to max (§7.1, §3.7.2).
- Stock entries with quantity 0 are saved but dropped on load (§11).
- The location `PriceMultiplier` does not affect store prices (§4.5).
- Specials regenerate every world step when the store has too few candidates (§3.7.3).
- The text search clears the category; deal rows ignore both filters (§9.5, §9.6).
- A sell line is skipped when the store cannot pay that single line even if the total check
  passed earlier (it re-checks per line, after earlier lines lowered the balance).
- Sell price at minimum reputation is 1 mk for every item (§4.3).
- Stores of non-merchant locations: no store collection at all (§3.7.1).
- A faction with min or max reputation 0 makes the reputation factor NaN → price 1 (§4).

## 16. Test plan

### 16.1 Unit tests (hand-written fixtures)

- Price parsing: an item with outer `baseprice`, `minavailable` only (max = min), children
  with `multiplier`, `sold="false"` (min/max 0), `locationtype` legacy pool name, a
  `<Reputation>` grandchild with `min="0"` (dropped), `canbespecial` on a child (ignored),
  `mindifficulty` (ignored), two outer `<Price>` elements (last default wins, duplicate pool
  warning), a legacy-only item (default not buyable, min price). (§2.1)
- `<Store>` parsing: no element (min 1.0), element without `minreputationmodifier` (= max),
  element with both. (§2.2)
- Store keys: fixture NPC set with merchants, a `storeidentifier="a; b;;"` (→ `a;b`), a
  faction-filtered entry still contributing, an outpost set with an empty
  `allowedlocationtypes` contributing nothing, forced keys with `;` kept as one key. (§2.3)
- Price lookup in a pooled store: first pool wins even if not sold; fallback to default.
  (§3.2)
- Purchase requirements: difficulty below/at, required faction primary/secondary/other,
  reputation requirement faction present/absent. (§3.3)
- Stock creation bounds with a seeded test RNG; world-steps boost capped at max; lifetime
  item uses min(max, left) without a draw. (§3.5)
- Specials: weights, count with an extra count, fewer candidates than count, requested goods
  excluding specials and drawing from all priced items. (§3.6)
- Update stores: balance recovery (+10 % up to initial, above-initial kept), +1 up to cap,
  over-cap cut, removal of no-longer-buyable entries, new missing entries. (§3.7.2)
- Forced rebuild keeps larger old quantities, removes stores of dropped keys, skips stores
  added after a mid-round type change. (§3.7.1, §3.7.5)
- Add/remove stock at round end incl. lifetime bookkeeping and the uncapped add. (§7.1)
- Price vectors: the tables of §14.2 reproduced with a fixture item of the same base prices
  and a fixture faction −100…100 (exact ints), plus modifier ±5, special, requested, a
  buying multiplier 2.5, `ShopPriceMultiplier` 0.5, talent stat inputs (fixture values), and
  the NaN case. (§4)
- Transaction: line skipped when unaffordable, merge rule by item + immediate flag, store
  balance increase, crate reduction; sell per-line balance check. (§5.3, §6.4)
- Sellable rules: condition 89/90 %, broken-allowed prefab, outpost-spawned item, hidden
  container, container with contents (three variants), equipment-slot rules. (§6.1–§6.3)
- Save round trip of `store`/`lifetimestock` elements, including quantity-0 drop on load and
  unknown ids skipped; loaded keys added to the location's keys. (§11)

### 16.2 Install tests (`#[ignore]`, `ABYSSAL_GAME_DIR`)

- Store keys per vanilla location type equal the §2.4 table.
- Item counts per store at a coalition outpost, difficulty 12, equal §14.1; prices and
  min/max of the §14.1 sample equal.
- Category buttons for vanilla = the §9.3 list.
- Every `storename.*` key that §2.4 says exists is found in each shipped language.

### 16.3 Parity (needs the running game; see §17)

- Screenshot parity of the store screen at 1920×1080 in a vanilla outpost (Buy, Sell, Sell
  from sub; a daily special row; a disabled reputation-locked row; a tooltip).
- Save parity: buy items, save-and-quit in the original, load in Abyssal (cargo delivered,
  stock reduced once) and the reverse.

## 17. UNVERIFIED

1. **Price arithmetic** (§4): derived. Check: in the original, run `storeinfo` in an outpost
   to read the store's price modifier, note the coalition reputation (Tab menu) and compare the
   shown fuel rod, oxygen tank and screwdriver prices with §4.1/§4.2.
2. **Sort tie order** (§9.6): the .NET-compatible sort is used for > 16 rows. Check: sort a
   city store by price ascending and compare the order of the many 150 mk clothing items with
   Abyssal's.
3. **Right-click closes the store** in single player (§9.1): derived from the campaign update
   (secondary mouse click anywhere closes the interface). Check: right-click on an empty area
   of the store screen.
4. **No double stock reduction after save-and-quit** (§7.1, §11): derived. Check: buy 3 fuel
   rods, save-and-quit in the outpost, reload, leave the outpost; return later and compare the
   stock with the expected single reduction.
5. **Layout** (§9.3–§9.5): proportions derived; check with the screenshot parity test (§16.3).
6. **Reputation effect colours** (§9.3): check at positive and negative reputation on both
   tabs.
7. **§14.1 outpost count** (found by the implementation, 2026-12-21): with vanilla data (no
   Home & Harbor) Abyssal's §3.3 rule gives 129 `merchantoutpost` items (sum of min 366, of
   max 728, 26 with min = max) and 178 / 188 at difficulty 30 / 60, two fewer than the 131
   (374 / 738) and 180 / 190 above, at every difficulty; the other five stores match. Every
   sold `merchantoutpost` entry that is not listed fails a §3.3 requirement (separatist
   items, `minleveldifficulty` 15+). Check: recount from the reference (which two items with
   min ≠ max, no difficulty gate, does it list — a variant-merge difference, e.g.
   `numberdisplay`'s `<Price sold="false"/>` over `textdisplay`, is a candidate); or open the
   original's coalition outpost store at difficulty ≤ 12 and compare the list with
   `store_install` output.
8. (Category buttons **settled** 2026-12-22: the original reads `category` as a whole, so the
   unknown name in "Weapons,Machine" of `defensebotammobox`, the only item for sale with
   `Machine`, makes it `Misc`; `map-entity-prefabs.md` §1.6. The row height is open.)
   **Category buttons and row height** (found comparing with the user's screenshot of the
   original, English, 1920×1080): the original shows 10 category buttons (no `Machine`
   button below `All`) where §9.3 lists 11 for vanilla, and rows ≈ 76 px apart where
   int(80 × yScale) gives 80. Check: which categories the original lists (some `Machine`
   item may only be "bought anywhere" through data Abyssal reads differently) and the
   original's `yScale` at 1080p.

## 18. Decisions for the user

None. (Process-random orders of the original — store creation order, stock order — use
content load order, as `campaign-map.md` §2.7 already established; Home & Harbor and plugin
behaviour stays phase 8.)

## 19. Implementation status (Abyssal, 2026-12-21)

Implemented from this spec only:

- **Price data** (§2.1): `crates/abyssal-content/src/prefabs/price.rs` (`ItemPrices` on every
  item prefab: default and pool price infos, legacy form, clamps, reputation requirements,
  duplicate errors, `allowsellingwhenbroken`).
- **Store model** (§2.2–§3.7, §4, §5.1–§5.3, §6.1–§6.4, §7, §8, §11):
  `crates/abyssal-world/src/store/` — `content.rs` (`<Store>` settings on `LocationTypeDef`,
  store keys per location type, merchant keys), `model.rs` (records, lifetime supply, the
  location's store state on `Location::stores`), `stock.rs` (can-buy rule, new stores, initial
  quantities, specials and requested goods, create/rebuild, world-step update, specials
  update, clear, mid-round type change, round-end rebuild, after-load checks, round-end stock
  update), `price.rs` (§4 in float32, reputation modifier and effect, talent stat inputs),
  `trade.rs` (crates, buy availability, purchase, sale, round-end update, cargo list, the
  `cargo` element), `sellable.rs` (§6.1–§6.3 over item facts), `save.rs` (`store` and
  `lifetimestock` elements, unknown attributes and children kept), `campaign.rs` (session glue:
  load, campaign start, save-and-quit, round-start delivery). The map loader/writer
  (`map/save.rs`) reads and writes the store elements through this module.
- **Simulation side**: `crates/abyssal-sim/src/sim/supplies/cargo.rs` (§5.6 cargo delivery
  with reusable crates and cargo shelves), `crates/abyssal-sim/src/sim/trade.rs` (item scan
  for §6.1–§6.3 and the owned counts, §5.5 immediate delivery).
- **Store screen** (§9, §10): `crates/abyssal-ui/src/screens/store/` (layout, tabs,
  categories, filter, sorting with the .NET sort, rows, deal groups, crate rows with number
  inputs, totals, delivery and sell boxes, notice box, sounds); the client model is
  `crates/abyssal/src/view/store.rs`.
- **Session and round flow**: `GameSession::trade` (from and to `cargo`), stores checked on
  load and created at the campaign start (`session/mod.rs`); round start §5.4 step 3a calls
  `store::campaign::deliver_round_cargo` (`round/mod.rs`); save-and-quit calls
  `store::campaign::save_and_quit` before the save.

Tests: `store/tests.rs` (§14.2 price table, modifier/special/requested/multipliers/talent
inputs/NaN, §14.4 pooled store, settings defaults, purchase requirements, creation bounds,
unvisited fill, specials counts, world-step update, forced rebuild and the mid-round type
change, round-end stock and lifetime, §14.3 purchase and sale, balance checks, crate limits,
sellable rules, equipment slots, save and cargo round trips), `prefabs/price.rs` tests
(§16.1 price parsing), `screens/store/tests.rs` (layout, filters, sorting, buttons, sounds,
purchase and sell flows, Escape and right click), install test
`crates/abyssal-world/tests/store_install.rs` (§2.4 keys, §14.1 counts and samples, §9.3
categories, store names, the user's save: current location stores, prices, round trip).

**Not yet / gaps:**

1. Opening from a merchant (§9.1): outpost NPCs are not spawned yet; the temporary console
   command `abyssal.store [key]` opens a store of the current location (merchant faction not
   set, no hostile-faction line). Replace with the NPC interaction.
2. World steps, transitions and round ends do not exist yet (`campaign-map.md` §10): the
   update functions (`update_stores`, `update_specials`, `clear_stores`,
   `Trade::end_round`) are ready for their callers; only save-and-quit runs §7.1 now.
3. Talents: no stat values or unlocks (crew stats are empty, `requiresunlock` items are not
   listed); plugin hooks (§13) are no-ops.
4. Money HUD messages (round-flow §18.1): only the `UIMessage` sound plays; the message text
   needs the HUD message list.
5. Row tooltips lack the wearable lines, skill hints and the package line of the prefab
   tooltip (`inventory-hud.md` §9.3–§9.4); the HUD is not hidden behind the screen (it is
   covered by the full-screen frame); chat state is not saved/restored.
6. Delivery: the `Cargo` interaction icon is a hook. Done 2026-12-22: §5.5 (no health
   interface slot, then what the buyer carries, `sim/trade.rs`), buyer ID cards (§5.7,
   `initialize_bought_card`), crates on shelves and of docked submarines of the same type.
7. Abyssal choices where the spec is silent: the sell rows' "owned" number subtracts the
   crate quantity like the Buy rows; unknown item ids in a loaded store are dropped (as the
   original) and so are not written back; a loaded save whose current location has no store
   records (Abyssal saves made before the stores existed) gets them at load.
8. The install test finds two `merchantoutpost` items fewer than §14.1 (§17 item 7).
9. Layout choices (screenshot comparison with the original, 1920×1080, 2026-12-21): a
   price wider than its §9.4 column widens the column and the name column gives the room
   (the original draws the price whole; Russian `КРЕД.` prices do not fit 0.365 of the row);
   the crate rows' plus/minus buttons are stacked in a button area at the right end of the
   number input (`campaign-setup.md` §5.4); names, quantities and owned labels are cut with
   an ellipsis after layout. Rows are 80 px at 1080p (`int(80 × yScale)`); the original
   screenshot measures ≈ 76 px (§17 item 8).

## Ledger notes (applied 2026-12-21)

- `Barotrauma/BarotraumaShared/SharedSource/Map/PriceInfo.cs`: `todo` → `studying`: "Price
  data per store pool and default, min/max clamps, legacy form, reputation requirements,
  lifetime limit. (spec: docs/specs/store.md §2.1)"
- `Barotrauma/BarotraumaShared/SharedSource/Items/ItemPrefab.cs`: add to notes: "Price
  parsing, store price lookup by pools, can be bought/sold, AllowSellingWhenBroken,
  CargoContainerIdentifier. (spec: store.md §2.1, §3.2)"
- `Barotrauma/BarotraumaClient/ClientSource/Items/ItemPrefab.cs`: add to notes:
  "CanCharacterBuy (unlock talents), prefab tooltip used by the store. (spec: store.md §5.1,
  §9.4)"
- `Barotrauma/BarotraumaShared/SharedSource/Map/Map/Location.cs`: add to notes: "Store
  records, stock, specials, prices, reputation modifier, store keys, create/update/clear,
  lifetime supply, store save/load. (spec: store.md §3, §4, §11)"
- `Barotrauma/BarotraumaShared/SharedSource/Map/Map/LocationType.cs`: add to notes: "`<Store>`
  element and forced store identifiers. (spec: store.md §2.2)"
- `Barotrauma/BarotraumaShared/SharedSource/Map/Outposts/OutpostGenerationParams.cs`: add to
  notes: "Store identifiers of a parameter set (no faction filter). (spec: store.md §2.3)"
- `Barotrauma/BarotraumaShared/SharedSource/Characters/HumanPrefab.cs`: add to notes:
  "Merchant store key pools. (spec: store.md §2.3)"
- `Barotrauma/BarotraumaShared/SharedSource/GameSession/CargoManager.cs`: add to notes:
  "Crates, purchase transaction, sellable items, delivery to sub/character, ID cards, cargo
  save/load. (spec: store.md §5–§7, §11)"
- `Barotrauma/BarotraumaClient/ClientSource/GameSession/CargoManager.cs`: `todo` →
  `studying`: "Sellable items of the character, selling, sold-entity confirmation. (spec:
  store.md §6)"
- `Barotrauma/BarotraumaServer/ServerSource/GameSession/CargoManager.cs`: add to notes:
  "Multiplayer pointer only. (spec: store.md §12)"
- `Barotrauma/BarotraumaClient/ClientSource/GUI/Store.cs`: `todo` → `studying`: "Store
  screen. (spec: store.md §9, §10)"
- `Barotrauma/BarotraumaClient/ClientSource/Screens/CampaignUI.cs`: `todo` → `studying`:
  "Campaign interface container, Store tab, balance element. (spec: store.md §9.2–§9.3; other
  tabs in their specs)"
- `Barotrauma/BarotraumaShared/SharedSource/GameSession/Data/Wallet.cs`: add to notes:
  "Runtime paying/receiving. (spec: store.md §8)"
- `Barotrauma/BarotraumaShared/SharedSource/GameSession/GameModes/CampaignMode.cs`: add to
  notes: "TryPurchase, UpdateStoreStock, crate clearing, save-and-quit store steps. (spec:
  store.md §7, §8)"
- `Barotrauma/BarotraumaClient/ClientSource/GameSession/GameModes/CampaignMode.cs`: add to
  notes: "ShowCampaignUI side effects, immediate delivery rule, NPC store opening. (spec:
  store.md §5.2, §9.1)"
- `Barotrauma/BarotraumaShared/SharedSource/Events/EventActions/SetPriceMultiplierAction.cs`:
  add to notes: "Store target does not affect store prices (healing only). (spec: store.md
  §4.5)"
