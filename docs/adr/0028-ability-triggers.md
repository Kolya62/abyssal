# ADR 0028: How the game's systems trigger talents

Status: accepted (2026-12-22)

## Context

Talents act when something happens in the game: a hit, a repair, a finished mission
(`docs/specs/talents/03-abilities.md` §5, 45 triggers at about 45 places). Many of them
change a value that the place is about to use: the damage of the hit, the ingredients
taken, the experience paid. The places lie in a dozen modules and in two crates; most of
them run many times per tick. In phase 7, mods will hook into the same places
(`ARCHITECTURE.md` §7.4, §7.5, §18).

## Decision

1. **One function, called in place.** `sim::talents::raise(world, who, trigger, object)`
   runs the abilities of `who` that wait for `trigger`, at once, inside the caller. There
   is no event queue: a queue could not change values in flight and would move the random
   draws. The caller knows a trigger's name (`Trigger`, in `abyssal-content`) and nothing
   about talents.
2. **One object for all triggers.** `AbilityObject` is a plain struct with optional parts
   (value, character, item, item prefab, attack, affliction, ingredients, mission,
   location, …). The caller fills in the parts its trigger has and reads them back
   afterwards. A condition or ability asks for a part; a missing part is the original's
   "wrong object". Entities are ECS entities; missions and locations, which only
   `abyssal-world` knows, are given as the few facts the conditions ask for.
3. **Cheap when nobody listens.** The resource `AbilityHooks` has one bit per trigger that
   any body in the round waits for, and each body has its own set of bits. A call without
   a listener is one resource look-up and one bit test. Places that must build an
   expensive object ask `wanted(world, trigger)` first. Interval groups run in one pass over
   the characters that have such groups; the pass is skipped when there are none.
4. **State.** What talents do is read once per prefab into a `TalentProgram` and shared.
   What an instance remembers (trigger counts, timers, last values) is in the component
   `TalentBody` on the character. Unlocked talents, permanent stats, refund points and
   resets are in the character's info (`TalentRecord`), which the save writes.
   Temporary stats, flags and resistances go to the character's health container, which
   already sums them for every consumer; the permanent stats are mirrored there per type.
5. **Stage of the tick.** Triggers run where the original fires them. Interval groups run in
   `TickSet::Characters`, before the AI and the health update, for each character in list
   order, dead ones too. Every call has `&mut World` on the simulation thread.
6. **Places without `&mut World`.** The damage of a limb is computed by the health container,
   which is taken out of the world meanwhile. The hit is therefore made in two halves: the
   first rolls and scales the afflictions, then the triggers run, then the second half
   admits what is left. With no listener both halves run back to back.
7. **Determinism.** Order: characters in list order, instances in the order they were given,
   groups and abilities in file order. Random draws come from the unsynced stream in that
   order. A trigger raised inside an ability runs at once (depth first); a talent given
   while a trigger runs starts with the next one.
8. **What belongs to the campaign** (money, reputation, metadata, submarine upgrades)
   leaves as a `CampaignEvent::Talent`, answered by `abyssal-world` after the tick or, in the
   middle of a mission result, right after the trigger.

## For mods (phase 7)

`raise` is the hook point: mod listeners will be called there after the talents, with the
same `Trigger` and `AbilityObject`, and will set bits in `AbilityHooks` like talents do.
Nothing is built for them now. The numbers of `Trigger` are the original's.

## Consequences

- A new trigger place is one call; forgetting to read the object back is the typical
  mistake, so each place that changes a value has a test with a talent.
- Abilities can change anything in the world while a system runs. A system must not hold
  data across `raise` that an ability may change; it reads it again.
- The same talent code runs in tests without a campaign: requests nobody answers are
  dropped with the round.
