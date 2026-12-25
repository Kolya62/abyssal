# Networking — orders and speech

Phase 6 (ADR 0032, ADR 0033). How orders, reports and the lines of bots travel in a round. The
orders themselves: `crew-and-orders.md`, `ai-human.md` §12; hearing and garbling: `chat.md` §3; the
message around them: `net-ingame-framing.md`.

## Sources

- `BarotraumaShared/SharedSource/Networking/OrderChatMessage.cs`, with its client and server parts
- `BarotraumaServer/ServerSource/Networking/ChatMessage.cs`, `BarotraumaClient/…/ChatMessage.cs`
- `BarotraumaServer/ServerSource/Networking/GameServer.cs` — `SendOrderChatMessage`,
  `SendChatMessage`
- `BarotraumaServer/ServerSource/GameSession/CrewManager.cs` — `ServerWriteActiveOrders`
- `BarotraumaShared/SharedSource/Characters/Character.cs` — `Speak`, `SetOrder`

## 1. An order on the wire

```text
string order identifier
u16    recipient character      (0: the whole crew)
u16    target entity            (0: none; the wall for a wall section)
option any order but a dismissal: u8 place in the prefab's visible options, 255 for none
       a dismissal: bool has a target; if so u8 parts, string dismissed order,
                    [2 parts: u8 place of its option]
u8     manual priority
u8     target type              (0 entity, 1 position, 2 wall section)
bool   a position follows: f32 x, f32 y (px), u16 room (0: none)
       otherwise, for a wall section: u8 section
bool   is new                   (given, not only moved in the list)
```

A dismissal without a target takes back every order. The option of a dismissal in the simulation is
the dismissed order's identifier, a dot and its option.

## 2. The messages

Both are chat messages of the type 8, repeated until confirmed like any other.

- Client → server: id, type, chat mode (none), then the order. No text.
- Server → client: id, type, text, sender name, sender client, sender entity, no colour, padding,
  then the order. There is no "change type" byte as in other messages.

## 3. The server

An order from a client counts when its character is alive and can speak (speech impediment below
100), the order is known and is not a hidden one (that is only logged: such orders could turn bots
hostile). The giver is always the client's own character, whatever the message says.

- For the whole crew: reports become active orders of a room and are told to the bots; "ignore" and
  "deconstruct" marks change the marks.
- Who joins a running round hears of the crew-wide orders that still hold and do not fade by themselves
  (the "ignore" marks) at the end of the finalize message: `bool` there is a crew, `u16 n`, n × (the order
  as in a chat message without a recipient and marked as new, `bool`, and if set `u16` who gave it). Abyssal's client gives
  each when it has caught up with the events and what the order is about exists, so that a mark on an item that appeared
  during the round is not lost; the original looks for the item at once.
- For a character: the character's order is set if it can hear the giver.

Then the message goes, with the words of the order in the *server's* language, to every client whose
living character can hear the giver, and to all without a living character.

## 4. A client

Gives no order itself: the wish goes to the server and nothing changes until the answer comes. On the
answer it does the same as the server with its own copy, except that no bot reacts: what bots do and
say comes from the server.

## 5. What bots say

Nobody speaks on a client by itself. The server passes every line of a bot on as an ordinary chat
message (type default or radio, with the character as sender), garbled for each listener by the rules
for players.

## Sounds

Those of the chat (`chat.md` §12).

## Left out

- The spam filter.
- Chat-linked radios of machines do not transmit orders and lines of players on a server yet.

## Test plan

- `abyssal-net/src/orders.rs`: round trips of every kind, one message byte by byte, refusals.
- `abyssal-net/src/chat.rs`: order messages both ways.
- `abyssal-net/tests/session_round_install.rs`: one player orders another; server and both clients
  hold the same order, and the other one hears it.
