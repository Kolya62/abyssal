# Networking — Lidgren UDP transport

Phase 6 note (ADR 0032). The original's direct-IP / dedicated-server transport is
Lidgren.Network 2012 over UDP. Abyssal reproduces its wire format so it interoperates.
Lidgren is MIT (`THIRD_PARTY_NOTICES.md`), so the wire helpers may be ported closely.

This note covers the **message framing** (what is in a UDP packet) and the **live connection**
(channels, acks/resends, the connect handshake, ping/RTT and heartbeats).

## Sources

- `Libraries/Lidgren.Network/NetOutgoingMessage.cs` (`Encode`, `GetEncodedSize`).
- `Libraries/Lidgren.Network/NetFragmentationHelper.cs` (`WriteHeader`, `ReadHeader`,
  `GetFragmentationHeaderSize`, `GetBestChunkSize`).
- `Libraries/Lidgren.Network/NetMessageType.cs`, `NetConstants.cs`,
  `NetUtility.cs` (`BytesToHoldBits`, `RelativeSequenceNumber`, `GetWindowSize`).
- `Libraries/Lidgren.Network/NetConnection.cs`, `NetConnection.Handshake.cs`,
  `NetConnection.Latency.cs` (heartbeat, handshake, ping/RTT).
- `Libraries/Lidgren.Network/NetReliableSenderChannel.cs`, `NetUnreliableSenderChannel.cs`,
  `NetReliableOrderedReceiver.cs`, `NetUnreliableUnorderedReceiver.cs`, `NetBitVector.cs`,
  `NetStoredReliableMessage.cs` (channels).
- `Libraries/Lidgren.Network/NetPeerConfiguration.cs` (default MTU 1408, ping interval 4 s,
  connection timeout 25 s, resend-handshake interval 3 s, max handshake attempts 5).

## A UDP packet

A packet is a sequence of messages laid end to end. Each message is a 5-byte header, an
optional fragmentation header, then the payload bytes. Reading stops at the end of the packet.

### Message header (5 bytes, `HeaderByteSize = 5`)

| Bytes | Field |
|---|---|
| 0 | `NetMessageType` (one byte, see below). |
| 1 | `(sequence_number << 1) | (fragment ? 1 : 0)` — bit 0 is the fragment flag, bits 1..7 the low 7 bits of the sequence number. |
| 2 | `sequence_number >> 7` — the high 8 bits. (Sequence number is 15 bits; the protocol uses 1024 values per channel.) |
| 3 | stored bit length, low byte. |
| 4 | stored bit length, high byte. |

After the header: `BytesToHoldBits(stored_bit_length)` payload bytes (`BytesToHoldBits(n) =
(n + 7) / 8`). The next message starts right after them.

### Fragmentation

When the fragment flag is set, the payload span begins with a fragmentation header of four
base-128 var-ints (7 bits per byte, low group first, high bit = "more"): **group**,
**total_bits** (of the whole message), **chunk_byte_size**, **chunk_number**. The **stored bit
length then counts the fragmentation-header bytes as well**: `stored = data_bits +
frag_header_len * 8`. So `BytesToHoldBits(stored) = frag_header_len + ceil(data_bits / 8)`, and
the data chunk is the bytes after the fragmentation header.

A reliable message larger than the packet size is cut into chunks of equal size (the last one may be
shorter); each chunk travels as a message of its own with its own sequence number. Groups are numbered
1–65534 and then start over. The receiver puts a group together when the last chunk is there,
whatever the order; Abyssal refuses groups above 10 MiB and more than 64 unfinished ones.

For an unfragmented message the stored bit length is just the data's bit length, and the whole
payload span is the data (its last byte may have unused high bits, which are zero).

## `NetMessageType` (one byte)

`Unconnected = 0`; `UserUnreliable = 1`; `UserSequenced1..32 = 2..33`;
`UserReliableUnordered = 34`; `UserReliableSequenced1..32 = 35..66`;
`UserReliableOrdered1..32 = 67..98`; then library control types:
`LibraryError = 128`, `Ping = 129`, `Pong = 130`, `Connect = 131`, `ConnectResponse = 132`,
`ConnectionEstablished = 133`, `Acknowledge = 134`, `Disconnect = 135`, `Discovery = 136`,
`DiscoveryResponse = 137`, `NatPunchMessage = 138`, `NatIntroduction = 139`,
`ExpandMTURequest = 140`, `ExpandMTUSuccess = 141`. A delivery method + channel maps to a user
type: e.g. reliable-ordered channel `c` → `UserReliableOrdered1 + c`.

## Decisions

- Framing round-trips byte for byte: a `RawMessage` keeps the data's exact bit length (not just
  its bytes), so a payload whose last byte is partly unused re-encodes identically.
- A packet that ends in the middle of a header or payload is `NetError::Malformed`, never a
  panic (untrusted input).

## Test plan

Own unit tests: encode/decode a known header (type, sequence across the 7/8-bit split, empty
payload); a packet of several unfragmented messages round-trips; a fragmented message with a
multi-byte group/number round-trips and `BytesToHoldBits(stored)` accounts for the frag header;
a truncated packet is malformed; the `MessageType` channel↔type mapping. Byte parity against
real Lidgren packets comes with recorded traffic (ADR 0032).

## The live connection

A connection is a small state machine driven by the caller's update loop (no Lidgren thread). The
peer owns a datagram socket (behind a `Datagram` trait so tests use an in-memory loopback); it
routes each received message to the connection for that address, runs the connection's heartbeat,
and puts the packets the connection wants to send on the wire (coalesced up to the MTU).

### Handshake (library messages)

- **Client**: sends `Connect` (`appId` string, `uniqueId` i64, `now` f32); on `ConnectResponse`
  (same fields) it validates the app identifier and sends `ConnectionEstablished` (`now` f32),
  then is Connected.
- **Server**: on `Connect` it (optionally) waits for the application's approval, then sends
  `ConnectResponse`; on `ConnectionEstablished` it is Connected. Approval lets the server layer run
  its ban / full / version checks first.
- Handshakes resend on a timer (`resend_handshake_interval`) up to `max_handshake_attempts`, then
  fail with Lidgren's `NoResponseMessage`. The app identifier must be `"barotrauma"`.

### Channels and reliability

Barotrauma uses two channels on sequence channel 0: **unreliable** (`NetMessageType` 1) and
**reliable-ordered** (type 67). Each has a sender and a receiver:

- Reliable-ordered sender: selective-repeat ARQ over a 64-message window and 1024 sequence
  numbers; stores sent messages, resends on a delay derived from the RTT
  (`0.025 + avg_rtt * 2.1`), and fast-resends gaps when an early ack arrives.
- Reliable-ordered receiver: releases payloads strictly in order, withholds early arrivals, acks
  everything (duplicates included), drops duplicates and too-early messages.
- Unreliable sender/receiver: a flow-controlled window (128), no resends; every message is acked.
- Acks travel in an `Acknowledge` (type 134) message: three bytes per ack
  (`messageType`, `seq low`, `seq high`), coalesced up to the MTU. Incoming acks are routed to the
  sender channel by message type.

### Ping, RTT and timeout

A connected link sends a `Ping` (one byte) every `ping_interval`; the peer replies `Pong`
(ping number + `now` f32). The RTT estimate is smoothed (`avg = avg*0.7 + rtt*0.3`) and feeds the
reliable resend delay. A connection times out after `connection_timeout` without a pong. `Ping` /
`Pong` and `ExpandMTURequest` (answered with `ExpandMTUSuccess`) are handled; Abyssal does not
itself expand the MTU (Barotrauma fragments large messages at its own peer layer).

## Implementation status (Abyssal)

Implemented 2026-12-24:
- `crates/abyssal-net/src/lidgren.rs` — framing (`MessageType`, `FragmentHeader`, `RawMessage`,
  `read_packet`, `write_packet`, `bytes_to_hold_bits`).
- `channels.rs` — reliable/unreliable sender and receiver channels, `relative_sequence_number`.
- `connection.rs` — the connection state machine (handshake, heartbeat, ping/RTT, dispatch).
- `net_peer.rs` — the peer (socket owner, dispatch loop, events, approve/deny, connect, send).
- `transport.rs` — the `Datagram` trait, a real `UdpTransport`, and an in-memory `Loopback`.

Tested: a client and a server complete the full Lidgren handshake over the loopback and exchange
reliable messages (`net_peer` tests, `tests/handshake.rs`). MTU expansion, discovery, NAT punch and
latency simulation are intentionally not ported (not needed for direct-IP / LAN play). Byte parity
against recorded original traffic is still to come (ADR 0032).
