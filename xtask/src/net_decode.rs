// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! `cargo xtask net-decode`: read a capture log from `cargo xtask net-relay` and run abyssal-net's
//! parsers over every datagram, verifying **byte parity** where we have a full codec
//! (decode → re-encode → compare). This is the parity check against real original traffic
//! (ADR 0032, `docs/specs/net-*.md` test plans).
//!
//! Layers verified:
//! - Lidgren framing: `read_packet` then `write_packet` must reproduce the datagram byte for byte.
//! - Peer headers (`PeerPacketHeaders`): decoded and re-encoded, compared to the leading bytes.
//! - Handshake bodies (by direction and step): the matching struct is decoded and re-encoded.
//! - Game messages: classified (app header, lobby/in-game update segment ids); segment bodies that
//!   are not yet implemented are listed, not byte-checked.

use std::collections::BTreeMap;

use abyssal_net::bitstream::{BitReader, BitWriter};
use abyssal_net::compress::read_incoming;
use abyssal_net::event_messages::EventMessage;
use abyssal_net::fragments::Joiner;
use abyssal_net::headers::{
    ClientNetSegment, ClientPacketHeader, ConnectionInitialization, ServerNetSegment,
    ServerPacketHeader,
};
use abyssal_net::lidgren::{MessageType, read_packet, write_packet};
use abyssal_net::lobby::{ClientLobbySyncIds, ServerLobbySyncIds};
use abyssal_net::netstruct::{from_reader, to_bytes};
use abyssal_net::peer::PeerPacketHeaders;
use abyssal_net::read_segment_table;
use abyssal_net::structs::{
    ClientAuthTicketAndVersion, ClientPeerPassword, ServerPeerContentPackageOrder,
    ServerPeerPassword, read_peer_message,
};
use abyssal_net::update::{ClientUpdate, ServerUpdate, read_client_update, read_server_update};
use abyssal_net::{
    CharacterInfoUpdate, EndGame, QueryStartGame, RoundFinalize, StartGame, StartGameResponse,
};
use abyssal_net::{
    CharacterInputSegment, CharacterPositionBody, ClientIngameSyncIds, ClientVote,
    PhysicsBodyState, ServerIngameSyncIds, SpectatingPos, VoteStatus,
};
use abyssal_net::{
    ClientListSegment, EntityEvent, EntityEventBatch, EntityEventInitialSegment,
    EntityPositionUpdate, ServerChatMessage,
};
use abyssal_net::{SPAWNER_ENTITY_ID, SpawnerEvent};
use anyhow::{Context, Result, bail};

use crate::net_decode_campaign::CampaignChecks;

#[derive(Default)]
struct Stats {
    /// The round whose events are collected (from 1; 0 = the first), and how many have begun.
    wanted_round: usize,
    rounds: usize,
    datagrams: u64,
    lidgren_ok: u64,
    lidgren_mismatch: u64,
    lidgren_err: u64,
    messages: u64,
    by_type: BTreeMap<u8, u64>,
    peer_hdr_ok: u64,
    peer_hdr_err: u64,
    body_ok: u64,
    body_mismatch: u64,
    body_err: u64,
    handshake_steps: BTreeMap<String, u64>,
    app_headers: BTreeMap<String, u64>,
    segments: BTreeMap<String, u64>,
    /// Per segment name: (decoded ok, decode error) for the bodies we have a codec for.
    seg_body: BTreeMap<String, (u64, u64)>,
    /// Total entity events seen (across `EntityEvent` + `EntityEventInitial` batches).
    event_total: u64,
    /// Entity-event count per target entity id (which entities draw the most events).
    event_by_entity: BTreeMap<u16, u64>,
    /// Entity-event count per body length in bytes (short bodies are the easiest first wins).
    event_body_len: BTreeMap<usize, u64>,
    /// Entity-event count per type hash (content package: vanilla vs a plugin).
    event_type_hash: BTreeMap<u32, u64>,
    /// Spawner (id 0xFFFF) events seen.
    spawner_total: u64,
    /// Spawner removals decoded.
    spawner_removes: u64,
    /// Spawner item spawns decoded.
    spawner_item_spawns: u64,
    /// Spawner character spawns decoded (head only).
    spawner_char_spawns: u64,
    /// Removals + item spawns that decoded AND consumed their whole body (byte-parity signal).
    spawner_full_consume: u64,
    /// Item spawns that decoded but did not consume the whole body (layout still off).
    spawner_item_short: u64,
    /// Spawner events that failed to decode.
    spawner_err: u64,
    /// The `id -> kind` map from the spawner stream (spawns insert, removals retire).
    id_kind: BTreeMap<u16, String>,
    /// Item prefab identifiers seen in spawns (a check that they are real content ids).
    spawner_item_prefabs: BTreeMap<String, u64>,
    /// `id -> (is_item, prefab_uint)` learned from `EntityPosition` headers (a second id→kind
    /// source, for statically-loaded entities the spawner never announces).
    pos_kind: BTreeMap<u16, (bool, u32)>,
    /// The `--focus` entity id whose event bodies are collected for a leading-`EventType` breakdown.
    focus_id: Option<u16>,
    /// The focused entity's raw event bodies, analysed after the whole capture is read.
    focus_bodies: Vec<Vec<u8>>,
    /// The newest event sent so far, and every change of what the client has acknowledged:
    /// (newest event sent, acknowledged).
    newest_event: u16,
    acks: Vec<(u16, u16)>,
    /// Every received entity event with its event id (resent ones repeat).
    events: Vec<(u16, EntityEvent)>,
    /// The first round start of the capture.
    start: Option<StartGame>,
    /// The first finalize message of the capture.
    finalize: Option<RoundFinalize>,
    /// Where characters of the round appeared (px, in the level) and where the server first said
    /// they are (m, in the space of their submarine).
    people: BTreeMap<u16, [Option<[f32; 2]>; 2]>,
    /// The pieces of long messages, per direction.
    joiners: [Joiner; 2],
    /// The bodies of the `Mission` messages: what they hold depends on the round's missions.
    missions: Vec<Vec<u8>>,
    /// The decoded round start/end messages, in capture order.
    round_messages: Vec<String>,
    /// The messages of the campaign.
    campaign: CampaignChecks,
    notes: Vec<String>,
}

impl Stats {
    /// Whether the present round is the wanted one. A capture may begin in the middle of one.
    fn wanted(&self) -> bool {
        self.rounds.max(1) == self.wanted_round.max(1)
    }

    fn note(&mut self, s: String) {
        if self.notes.len() < 20 {
            self.notes.push(s);
        }
    }
}

/// `cargo xtask net-decode --log <file> [--focus <entity id>] [--campaign yes]`: the last shows every
/// message of the campaign.
pub fn run(args: &[&str]) -> Result<()> {
    let mut campaign = false;
    let mut log_path: Option<std::path::PathBuf> = None;
    let mut focus_id: Option<u16> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i] {
            "--log" => {
                log_path = Some(
                    args.get(i + 1)
                        .copied()
                        .context("--log needs a value")?
                        .into(),
                );
            }
            "--focus" => {
                focus_id = Some(
                    args.get(i + 1)
                        .copied()
                        .context("--focus needs an entity id")?
                        .parse()
                        .context("--focus value must be a u16 entity id")?,
                );
            }
            "--campaign" => campaign = args.get(i + 1) == Some(&"yes"),
            other => bail!("unknown argument {other}"),
        }
        i += 2;
    }
    let log_path = log_path.context("--log is required (a capture from net-relay)")?;
    let stats = decode_log(&log_path, focus_id, 0)?;
    report_summary(&stats, &log_path);
    report_campaign(&stats, campaign);
    Ok(())
}

/// Runs every datagram of a capture through the parsers.
fn decode_log(
    log_path: &std::path::Path,
    focus_id: Option<u16>,
    wanted_round: usize,
) -> Result<Stats> {
    let text = std::fs::read_to_string(log_path)
        .with_context(|| format!("reading {}", log_path.display()))?;

    let mut stats = Stats {
        focus_id,
        wanted_round,
        ..Default::default()
    };
    for line in text.lines() {
        if line.starts_with('#') || line.trim().is_empty() {
            continue;
        }
        let mut parts = line.split_whitespace();
        let dir = parts.next().unwrap_or("");
        let _t = parts.next();
        let hex = parts.next().unwrap_or("");
        let from_client = match dir {
            "C2S" => true,
            "S2C" => false,
            _ => continue,
        };
        let Some(bytes) = hex_decode(hex) else {
            stats.note(format!("bad hex on a {dir} line"));
            continue;
        };
        stats.datagrams += 1;
        decode_datagram(&bytes, from_client, &mut stats);
    }
    Ok(stats)
}

fn decode_datagram(bytes: &[u8], from_client: bool, stats: &mut Stats) {
    let msgs = match read_packet(bytes) {
        Ok(m) => m,
        Err(e) => {
            stats.lidgren_err += 1;
            stats.note(format!("lidgren decode error: {e}"));
            return;
        }
    };
    // Byte-parity of the Lidgren framing: re-encoding must reproduce the datagram exactly.
    if write_packet(&msgs) == bytes {
        stats.lidgren_ok += 1;
    } else {
        stats.lidgren_mismatch += 1;
        stats.note(format!(
            "lidgren re-encode mismatch ({} bytes, {} msg(s))",
            bytes.len(),
            msgs.len()
        ));
    }

    for m in &msgs {
        stats.messages += 1;
        *stats.by_type.entry(m.message_type.0).or_default() += 1;
        if !m.message_type.is_user() {
            continue;
        }
        let Some(header) = &m.fragment else {
            decode_user_message(&m.payload, from_client, stats);
            continue;
        };
        // A long message comes in pieces, some of them twice.
        let whole = stats.joiners[usize::from(from_client)].take(header, &m.payload);
        if let Some((_, payload)) = whole {
            decode_user_message(&payload, from_client, stats);
        }
    }
}

fn decode_user_message(payload: &[u8], from_client: bool, stats: &mut Stats) {
    let mut r = BitReader::new(payload);
    let headers = match from_reader::<PeerPacketHeaders>(&mut r) {
        Ok(h) => h,
        Err(e) => {
            stats.peer_hdr_err += 1;
            stats.note(format!("peer header decode error: {e}"));
            return;
        }
    };
    // Byte-parity of the peer headers: re-encode and compare to the leading bytes consumed.
    let hdr_len = r.bit_position() / 8;
    let reenc = to_bytes(&headers);
    if reenc.as_slice() == &payload[..hdr_len.min(payload.len())] {
        stats.peer_hdr_ok += 1;
    } else {
        stats.peer_hdr_err += 1;
        stats.note("peer header re-encode mismatch".to_owned());
    }

    if headers.packet_header.is_connection_initialization_step() {
        let Some(step) = headers.initialization else {
            stats.note("init step flag set but no step".to_owned());
            return;
        };
        let body = &payload[hdr_len..];
        decode_handshake_body(step, from_client, body, stats);
    } else {
        decode_game_message(&headers, &payload[hdr_len..], from_client, stats);
    }
}

fn decode_handshake_body(
    step: ConnectionInitialization,
    from_client: bool,
    body: &[u8],
    stats: &mut Stats,
) {
    let label = format!("{}:{step:?}", if from_client { "C2S" } else { "S2C" });
    *stats.handshake_steps.entry(label).or_default() += 1;

    // Verify a full-codec struct by direction and step: decode then re-encode and compare.
    let verify = |ok: Result<bool, String>, stats: &mut Stats| match ok {
        Ok(true) => stats.body_ok += 1,
        Ok(false) => {
            stats.body_mismatch += 1;
            stats.note(format!("{step:?} body re-encode mismatch"));
        }
        Err(e) => {
            stats.body_err += 1;
            stats.note(format!("{step:?} body decode error: {e}"));
        }
    };

    match (from_client, step) {
        (true, ConnectionInitialization::AuthInfoAndVersion) => {
            verify(roundtrip::<ClientAuthTicketAndVersion>(body), stats);
        }
        (true, ConnectionInitialization::Password) => {
            verify(roundtrip::<ClientPeerPassword>(body), stats);
        }
        (false, ConnectionInitialization::ContentPackageOrder) => {
            verify(roundtrip::<ServerPeerContentPackageOrder>(body), stats);
        }
        (false, ConnectionInitialization::Password) => {
            verify(roundtrip::<ServerPeerPassword>(body), stats);
        }
        // Steps with an empty body (the step echo) or ones we do not model as a struct here.
        _ => {}
    }
}

fn decode_game_message(
    headers: &PeerPacketHeaders,
    body: &[u8],
    from_client: bool,
    stats: &mut Stats,
) {
    // The game body is a PeerPacketMessage (length-prefixed buffer), possibly compressed.
    let mut r = BitReader::new(body);
    let buffer = match read_peer_message(&mut r) {
        Ok(b) => b,
        Err(e) => {
            stats.note(format!("game message body decode error: {e}"));
            return;
        }
    };
    let app = match read_incoming(&buffer, headers.packet_header.is_compressed()) {
        Ok(a) => a,
        Err(e) => {
            stats.note(format!("decompress error: {e}"));
            return;
        }
    };
    if app.is_empty() {
        return;
    }

    let mut ar = BitReader::new(&app);
    if from_client {
        match ClientPacketHeader::from_u8(app[0]) {
            Ok(h) => {
                *stats.app_headers.entry(format!("C2S:{h:?}")).or_default() += 1;
                stats.campaign.client(h, &app[1..]);
                match h {
                    ClientPacketHeader::ResponseStartgame => verify_message(
                        "ResponseStartgame",
                        &app[1..],
                        StartGameResponse::read,
                        StartGameResponse::write,
                        stats,
                    ),
                    ClientPacketHeader::UpdateCharacterinfo => verify_message(
                        "UpdateCharacterinfo",
                        &app[1..],
                        CharacterInfoUpdate::read,
                        CharacterInfoUpdate::write,
                        stats,
                    ),
                    _ => {}
                }
                if matches!(
                    h,
                    ClientPacketHeader::UpdateLobby | ClientPacketHeader::UpdateIngame
                ) && let Ok(kind) = read_client_update(&mut ar)
                    && let Ok(entries) = read_segment_table::<ClientNetSegment>(&mut ar)
                {
                    let ingame = matches!(kind, ClientUpdate::Ingame { .. });
                    for e in entries {
                        *stats.segments.entry(format!("C:{:?}", e.id)).or_default() += 1;
                        match e.id {
                            ClientNetSegment::CharacterInput => verify_seg(
                                &mut ar,
                                e.start_bit,
                                e.len_bits,
                                "CharacterInput",
                                |r| CharacterInputSegment::read(r).is_ok(),
                                stats,
                            ),
                            ClientNetSegment::SpectatingPos => verify_seg(
                                &mut ar,
                                e.start_bit,
                                e.len_bits,
                                "SpectatingPos",
                                |r| SpectatingPos::read(r).is_ok(),
                                stats,
                            ),
                            ClientNetSegment::SyncIds if ingame => {
                                verify_seg(
                                    &mut ar,
                                    e.start_bit,
                                    e.len_bits,
                                    "SyncIds (C2S in-game)",
                                    |r| ClientIngameSyncIds::read(r).is_ok(),
                                    stats,
                                );
                                stats.campaign.part(
                                    "C2S ids in the round",
                                    &mut ar,
                                    [e.start_bit, e.len_bits],
                                    ClientIngameSyncIds::read,
                                    ClientIngameSyncIds::write,
                                    |ids| Some(format!("{:?}", ids.campaign)),
                                );
                                ar.set_bit_position(e.start_bit);
                                if let Ok(ids) = ClientIngameSyncIds::read(&mut ar) {
                                    let id = ids.entity_event_last_received_id;
                                    if stats.acks.last().is_none_or(|a| a.1 != id) {
                                        stats.acks.push((stats.newest_event, id));
                                    }
                                }
                            }
                            ClientNetSegment::SyncIds => {
                                stats.campaign.part(
                                    "C2S ids in the lobby",
                                    &mut ar,
                                    [e.start_bit, e.len_bits],
                                    ClientLobbySyncIds::read,
                                    ClientLobbySyncIds::write,
                                    |ids| Some(format!("{:?}", ids.campaign)),
                                );
                                verify_seg(
                                    &mut ar,
                                    e.start_bit,
                                    e.len_bits,
                                    "SyncIds (C2S lobby)",
                                    |r| ClientLobbySyncIds::read(r).is_ok(),
                                    stats,
                                );
                            }
                            ClientNetSegment::Vote => {
                                stats.campaign.part(
                                    "C2S vote",
                                    &mut ar,
                                    [e.start_bit, e.len_bits],
                                    ClientVote::read,
                                    ClientVote::write,
                                    |vote| Some(format!("{vote:?}")),
                                );
                                verify_seg(
                                    &mut ar,
                                    e.start_bit,
                                    e.len_bits,
                                    "Vote (C2S)",
                                    |r| ClientVote::read(r).is_ok(),
                                    stats,
                                );
                            }
                            _ => {}
                        }
                    }
                }
            }
            Err(_) => {
                *stats
                    .app_headers
                    .entry(format!("C2S:byte{}", app[0]))
                    .or_default() += 1;
            }
        }
    } else {
        match ServerPacketHeader::from_u8(app[0]) {
            Ok(h) => {
                *stats.app_headers.entry(format!("S2C:{h:?}")).or_default() += 1;
                stats.campaign.server(h, &app[1..]);
                let body = &app[1..];
                match h {
                    ServerPacketHeader::QueryStartgame => verify_message(
                        "QueryStartgame",
                        body,
                        QueryStartGame::read,
                        QueryStartGame::write,
                        stats,
                    ),
                    ServerPacketHeader::Startgame => {
                        stats.rounds += 1;
                        if stats.rounds == stats.wanted_round.max(1) {
                            stats.start = StartGame::read(&mut BitReader::new(body)).ok();
                            stats.finalize = None;
                            stats.events.clear();
                        }
                        verify_message("Startgame", body, StartGame::read, StartGame::write, stats);
                    }
                    ServerPacketHeader::Startgamefinalize => {
                        if stats.finalize.is_none() && stats.wanted() {
                            stats.finalize = RoundFinalize::read(&mut BitReader::new(body)).ok();
                        }
                        verify_message(
                            "Startgamefinalize",
                            body,
                            RoundFinalize::read,
                            RoundFinalize::write,
                            stats,
                        );
                    }
                    ServerPacketHeader::Mission => {
                        if stats.wanted() {
                            stats.missions.push(body.to_vec());
                        }
                    }
                    ServerPacketHeader::Eventaction => verify_message(
                        "Eventaction",
                        body,
                        EventMessage::read,
                        EventMessage::write,
                        stats,
                    ),
                    ServerPacketHeader::Endgame => {
                        verify_message("Endgame", body, EndGame::read, EndGame::write, stats);
                    }
                    _ => {}
                }
                if matches!(
                    h,
                    ServerPacketHeader::UpdateLobby | ServerPacketHeader::UpdateIngame
                ) && let Ok(skind) = read_server_update(&mut ar)
                    && let Ok(entries) = read_segment_table::<ServerNetSegment>(&mut ar)
                {
                    let ingame = matches!(skind, ServerUpdate::Ingame { .. });
                    for e in entries {
                        *stats.segments.entry(format!("S:{:?}", e.id)).or_default() += 1;
                        // Decode the bodies we have a full codec for, from the segment's bit range.
                        match e.id {
                            ServerNetSegment::SyncIds if ingame => {
                                stats.campaign.part(
                                    "S2C ids in the round",
                                    &mut ar,
                                    [e.start_bit, e.len_bits],
                                    ServerIngameSyncIds::read,
                                    ServerIngameSyncIds::write,
                                    |ids| Some(format!("{:?}", ids.campaign)),
                                );
                                verify_seg(
                                    &mut ar,
                                    e.start_bit,
                                    e.len_bits,
                                    "SyncIds (S2C in-game)",
                                    |r| ServerIngameSyncIds::read(r).is_ok(),
                                    stats,
                                );
                            }
                            ServerNetSegment::SyncIds => {
                                stats.campaign.part(
                                    "S2C ids in the lobby",
                                    &mut ar,
                                    [e.start_bit, e.len_bits],
                                    ServerLobbySyncIds::read,
                                    ServerLobbySyncIds::write,
                                    |ids| Some(format!("{:?}", ids.campaign)),
                                );
                                ar.set_bit_position(e.start_bit);
                                let end = e.start_bit + e.len_bits;
                                let decoded = ServerLobbySyncIds::read(&mut ar);
                                let initial = matches!(
                                    &decoded,
                                    Ok(ServerLobbySyncIds { state: Some(s), .. }) if s.initial.is_some()
                                );
                                let name = if initial {
                                    "SyncIds (S2C lobby, initial)"
                                } else {
                                    "SyncIds (S2C lobby)"
                                };
                                let ok = decoded.is_ok() && ar.bit_position() == end;
                                if let Ok(ServerLobbySyncIds {
                                    state: Some(state), ..
                                }) = &decoded
                                {
                                    record_settings(&state.settings, stats);
                                }
                                let entry = stats.seg_body.entry(name.to_owned()).or_default();
                                if ok {
                                    entry.0 += 1;
                                } else {
                                    entry.1 += 1;
                                }
                            }
                            ServerNetSegment::Vote => {
                                stats.campaign.part(
                                    "S2C votes",
                                    &mut ar,
                                    [e.start_bit, e.len_bits],
                                    VoteStatus::read,
                                    VoteStatus::write,
                                    |votes| Some(format!("{:?}", votes.running)),
                                );
                                verify_seg(
                                    &mut ar,
                                    e.start_bit,
                                    e.len_bits,
                                    "Vote (S2C)",
                                    |r| VoteStatus::read(r).is_ok(),
                                    stats,
                                );
                            }
                            ServerNetSegment::ClientList => {
                                ar.set_bit_position(e.start_bit);
                                record_body("ClientList", ClientListSegment::read(&mut ar), stats);
                            }
                            ServerNetSegment::ChatMessage => {
                                ar.set_bit_position(e.start_bit);
                                record_body("ChatMessage", ServerChatMessage::read(&mut ar), stats);
                            }
                            ServerNetSegment::EntityPosition => {
                                ar.set_bit_position(e.start_bit);
                                match EntityPositionUpdate::read(&mut ar) {
                                    Ok(update) => {
                                        stats
                                            .seg_body
                                            .entry("EntityPosition".to_owned())
                                            .or_default()
                                            .0 += 1;
                                        // Second id->kind source: the position header names the
                                        // entity (item or not, and its prefab uint).
                                        stats.pos_kind.entry(update.header.entity_id).or_insert((
                                            update.header.is_item,
                                            update.header.prefab_uint_id,
                                        ));
                                        // Identify and byte-verify the body: physics body
                                        // (submarine/item) or character.
                                        classify_position_body(&update.body, stats);
                                        let mut body = BitReader::new(&update.body);
                                        if stats.wanted()
                                            && let Some(told) =
                                                stats.people.get_mut(&update.header.entity_id)
                                            && let Ok(b) = CharacterPositionBody::read(&mut body)
                                        {
                                            told[1].get_or_insert(b.sim_position);
                                        }
                                    }
                                    Err(err) => {
                                        stats
                                            .seg_body
                                            .entry("EntityPosition".to_owned())
                                            .or_default()
                                            .1 += 1;
                                        stats.note(format!(
                                            "EntityPosition body decode error: {err}"
                                        ));
                                    }
                                }
                            }
                            ServerNetSegment::EntityEvent => {
                                ar.set_bit_position(e.start_bit);
                                match EntityEventBatch::read(&mut ar) {
                                    Ok(batch) => {
                                        stats
                                            .seg_body
                                            .entry("EntityEvent".to_owned())
                                            .or_default()
                                            .0 += 1;
                                        collect_events(&batch, stats);
                                        tally_events(&batch.events, stats);
                                    }
                                    Err(err) => {
                                        stats
                                            .seg_body
                                            .entry("EntityEvent".to_owned())
                                            .or_default()
                                            .1 += 1;
                                        stats.note(format!("EntityEvent body decode error: {err}"));
                                    }
                                }
                            }
                            ServerNetSegment::EntityEventInitial => {
                                ar.set_bit_position(e.start_bit);
                                match EntityEventInitialSegment::read(&mut ar) {
                                    Ok(seg) => {
                                        stats
                                            .seg_body
                                            .entry("EntityEventInitial".to_owned())
                                            .or_default()
                                            .0 += 1;
                                        collect_events(&seg.batch, stats);
                                        tally_events(&seg.batch.events, stats);
                                    }
                                    Err(err) => {
                                        stats
                                            .seg_body
                                            .entry("EntityEventInitial".to_owned())
                                            .or_default()
                                            .1 += 1;
                                        stats.note(format!(
                                            "EntityEventInitial body decode error: {err}"
                                        ));
                                    }
                                }
                            }
                        }
                    }
                }
            }
            Err(_) => {
                *stats
                    .app_headers
                    .entry(format!("S2C:byte{}", app[0]))
                    .or_default() += 1;
            }
        }
    }
}

/// The entity events of a capture in id order, each once.
pub fn events(log_path: &std::path::Path, round: usize) -> Result<Vec<(u16, EntityEvent)>> {
    let mut stats = decode_log(log_path, None, round)?;
    stats.events.sort_by_key(|(id, _)| *id);
    stats.events.dedup_by_key(|(id, _)| *id);
    Ok(stats.events)
}

/// Where the characters of a round appeared (px, in the level), and where the server first said
/// they are (m, in the space of their submarine).
pub fn people(log_path: &std::path::Path, round: usize) -> Result<Vec<(u16, [[f32; 2]; 2])>> {
    let people = decode_log(log_path, None, round)?.people;
    let both = people
        .into_iter()
        .filter_map(|(id, [a, b])| Some((id, [a?, b?])));
    Ok(both.collect())
}

/// The bodies of the `Mission` messages of a round of a capture.
pub fn mission_bodies(log_path: &std::path::Path, round: usize) -> Result<Vec<Vec<u8>>> {
    Ok(decode_log(log_path, None, round)?.missions)
}

/// The `Startgame` and `Startgamefinalize` of a round of a capture (from 1; 0 = the first).
pub fn round_start(log_path: &std::path::Path, round: usize) -> Result<(StartGame, RoundFinalize)> {
    let stats = decode_log(log_path, None, round)?;
    let start = stats.start.context("no Startgame in the capture")?;
    let finalize = stats
        .finalize
        .or_else(|| start.finalize.clone())
        .context("no Startgamefinalize in the capture")?;
    Ok((start, finalize))
}

/// Verifies a round start/end message (`net-round-start.md`): decoded, consumed to the padding, and
/// re-encoded byte for byte. The decoded value is printed: it is what `net-round` rebuilds.
fn verify_message<T: std::fmt::Debug>(
    name: &str,
    body: &[u8],
    read: impl Fn(&mut BitReader) -> abyssal_net::NetResult<T>,
    write: impl Fn(&T, &mut BitWriter),
    stats: &mut Stats,
) {
    let mut r = BitReader::new(body);
    let ok = match read(&mut r) {
        Ok(value) => {
            let mut w = BitWriter::new();
            write(&value, &mut w);
            let same = w.finish() == body && r.bits_remaining() < 8;
            stats.round_messages.push(format!("{name}: {value:?}"));
            same
        }
        Err(e) => {
            stats.note(format!("{name} decode error: {e}"));
            false
        }
    };
    let entry = stats.seg_body.entry(name.to_owned()).or_default();
    if ok {
        entry.0 += 1;
    } else {
        entry.1 += 1;
    }
}

/// Identifies an `EntityPosition` body as a physics body (submarine/item) or a character by whether
/// our codec reads it and **fully consumes** the body (only the frame's byte-padding left). This is
/// drift-immune: ranged floats re-encode with an occasional ±1 LSB (a float artifact the protocol
/// never does), so re-encode-equality would under-count; full consumption proves the layout.
fn classify_position_body(body: &[u8], stats: &mut Stats) {
    // Physics body (submarine/item).
    let mut r = BitReader::new(body);
    if PhysicsBodyState::read(&mut r).is_ok() && consumed_to_padding(&mut r, body) {
        stats
            .seg_body
            .entry("  physics-body (sub/item)".to_owned())
            .or_default()
            .0 += 1;
        return;
    }
    // Character.
    let mut r = BitReader::new(body);
    if let Ok(cb) = CharacterPositionBody::read(&mut r) {
        if cb.has_status {
            // The status (health) block follows; it is a separate body, not modelled yet.
            stats
                .seg_body
                .entry("  character (+status tail deferred)".to_owned())
                .or_default()
                .0 += 1;
            return;
        }
        if consumed_to_padding(&mut r, body) {
            stats
                .seg_body
                .entry("  character (no-status)".to_owned())
                .or_default()
                .0 += 1;
            return;
        }
    }
    stats
        .seg_body
        .entry("  position body (unmatched)".to_owned())
        .or_default()
        .1 += 1;
}

/// True if the reader has consumed the body down to its final byte-padding (fewer than 8 bits left,
/// and those bits are zero — the frame pads each body to a byte).
fn consumed_to_padding(r: &mut BitReader, body: &[u8]) -> bool {
    let rem = body.len() * 8 - r.bit_position();
    rem < 8 && r.read_bits(rem as u32).map(|v| v == 0).unwrap_or(false)
}

/// Verifies a segment body by reading it from its bit range and checking it consumes exactly the
/// range (`[start_bit, start_bit + len_bits)`), recording ok/error under `name`.
fn verify_seg(
    ar: &mut BitReader,
    start_bit: usize,
    len_bits: usize,
    name: &str,
    read: impl FnOnce(&mut BitReader) -> bool,
    stats: &mut Stats,
) {
    ar.set_bit_position(start_bit);
    let ok = read(ar) && ar.bit_position() == start_bit + len_bits;
    let entry = stats.seg_body.entry(name.to_owned()).or_default();
    if ok {
        entry.0 += 1;
    } else {
        entry.1 += 1;
    }
}

fn collect_events(batch: &EntityEventBatch, stats: &mut Stats) {
    let last = (batch.first_event_id).wrapping_add(batch.events.len().saturating_sub(1) as u16);
    if last.wrapping_sub(stats.newest_event) < 0x8000 {
        stats.newest_event = last;
    }
    if !stats.wanted() {
        return;
    }
    for (i, event) in batch.events.iter().enumerate() {
        let id = batch.first_event_id.wrapping_add(i as u16);
        stats.events.push((id, event.clone()));
    }
}

/// Tallies a decoded event batch into the per-entity / per-length / per-hash histograms. The bodies
/// stay opaque (framing only); this measures which entities and body sizes dominate, to prioritize
/// the per-component body decoders (each a ledger entry with a parity test, `net-replication.md`).
fn tally_events(events: &[EntityEvent], stats: &mut Stats) {
    for ev in events {
        stats.event_total += 1;
        *stats.event_by_entity.entry(ev.entity_id).or_default() += 1;
        *stats.event_body_len.entry(ev.body.len()).or_default() += 1;
        *stats.event_type_hash.entry(ev.type_hash).or_default() += 1;
        if ev.entity_id == SPAWNER_ENTITY_ID {
            tally_spawner_event(ev, stats);
        }
        if stats.focus_id == Some(ev.entity_id) {
            stats.focus_bodies.push(ev.body.clone());
        }
    }
}

/// Decodes a spawner (id `0xFFFF`) event body (`net-entity-events.md` §3): classifies the
/// spawn/remove, updates the `id -> kind` map, and records whether the fully-modelled bodies
/// (remove, item) consume their whole slice — the real-capture byte-parity signal.
fn tally_spawner_event(ev: &EntityEvent, stats: &mut Stats) {
    stats.spawner_total += 1;
    let mut r = BitReader::new(&ev.body);
    // The width of the limb index needs the content; `net-round` has it, a human's fits here.
    match SpawnerEvent::read(&|_, _| 6, &mut r) {
        Ok(SpawnerEvent::Remove { entity_id }) => {
            stats.spawner_removes += 1;
            stats.id_kind.remove(&entity_id);
            if consumed_to_padding(&mut r, &ev.body) {
                stats.spawner_full_consume += 1;
            }
        }
        Ok(SpawnerEvent::SpawnItem(item)) => {
            stats.spawner_item_spawns += 1;
            stats
                .id_kind
                .insert(item.entity_id, format!("item:{}", item.prefab_identifier));
            *stats
                .spawner_item_prefabs
                .entry(item.prefab_identifier.clone())
                .or_default() += 1;
            if consumed_to_padding(&mut r, &ev.body) {
                stats.spawner_full_consume += 1;
            } else {
                stats.spawner_item_short += 1;
            }
        }
        Ok(SpawnerEvent::SpawnCharacter(h)) => {
            stats.spawner_char_spawns += 1;
            stats.round_messages.push(format!("character: {h:?}"));
            if stats.wanted() {
                stats.people.insert(h.entity_id, [Some(h.position), None]);
            }
            stats
                .id_kind
                .insert(h.entity_id, format!("character:{}", h.species_name));
        }
        Err(e) => {
            stats.spawner_err += 1;
            stats.note(format!("spawner event decode error: {e}"));
        }
    }
}

/// The `n` keys of a count map with the highest counts, ties broken by key order.
fn top_n<K: Copy + Ord>(m: &BTreeMap<K, u64>, n: usize) -> Vec<(K, u64)> {
    let mut v: Vec<(K, u64)> = m.iter().map(|(k, c)| (*k, *c)).collect();
    v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    v.truncate(n);
    v
}

/// Maps an EventType integer to its name (one of [`item_event_type_name`] / [`char_event_type_name`]).
type EventTypeNamer = fn(i32) -> &'static str;

/// An EventType breakdown: name -> (count, min body bytes, max body bytes).
type EventTypeHist = BTreeMap<String, (u64, usize, usize)>;

/// A short label of an entity's kind, from the spawner map then the position header.
fn entity_kind_label(s: &Stats, id: u16) -> String {
    if id == SPAWNER_ENTITY_ID {
        return "entity spawner".to_owned();
    }
    if let Some(k) = s.id_kind.get(&id) {
        return k.clone();
    }
    match s.pos_kind.get(&id) {
        Some((true, uid)) => format!("item (prefab uint {uid})"),
        Some((false, uid)) => format!("non-item (prefab uint {uid})"),
        None => "unidentified (no spawn or position record)".to_owned(),
    }
}

/// The name of an item event type (`Item.EventType`, `net-entity-events.md` §4).
fn item_event_type_name(t: i32) -> &'static str {
    match t {
        0 => "ComponentState",
        1 => "InventoryState",
        2 => "Treatment",
        3 => "ChangeProperty",
        4 => "Combine",
        5 => "Status",
        6 => "AssignCampaignInteraction",
        7 => "ApplyStatusEffect",
        8 => "Upgrade",
        9 => "ItemStat",
        10 => "DroppedStack",
        11 => "SetHighlight",
        12 => "SwapItem",
        13 => "FlipItem",
        14 => "SayMessage",
        15 => "SetTags",
        _ => "<unknown item EventType>",
    }
}

/// The name of a character event type (`Character.EventType`, `net-entity-events.md` §5).
fn char_event_type_name(t: i32) -> &'static str {
    match t {
        0 => "InventoryState",
        1 => "Control",
        2 => "Status",
        3 => "Treatment",
        4 => "SetAttackTarget",
        5 => "ExecuteAttack",
        6 => "AssignCampaignInteraction",
        7 => "ObjectiveManagerState",
        8 => "TeamChange",
        9 => "AddToCrew",
        10 => "UpdateExperience",
        11 => "UpdateTalents",
        12 => "UpdateSkills",
        13 => "UpdateMoney",
        14 => "UpdatePermanentStats",
        15 => "RemoveFromCrew",
        16 => "LatchOntoTarget",
        17 => "UpdateTalentRefundPoints",
        18 => "ConfirmTalentRefund",
        _ => "<unknown character EventType>",
    }
}

/// [`top_n`] for string-keyed maps (keys are not `Copy`).
fn top_n_str(m: &BTreeMap<String, u64>, n: usize) -> Vec<(String, u64)> {
    let mut v: Vec<(String, u64)> = m.iter().map(|(k, c)| (k.clone(), *c)).collect();
    v.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    v.truncate(n);
    v
}

/// Checks a settings block: it must read to the end, name only known settings and re-encode to the
/// same bytes.
#[allow(clippy::print_stdout)] // xtask reports to the terminal.
fn record_settings(bytes: &[u8], stats: &mut Stats) {
    use abyssal_net::server_settings::{ServerSettings, SettingsUpdate};
    let mut r = BitReader::new(bytes);
    let update = SettingsUpdate::read(&mut r);
    if let Err(e) = &update {
        println!("server settings of {} bytes: {e}", bytes.len());
    }
    let good = update.is_ok_and(|update| {
        if let Some(full) = &update.full {
            let mut settings = ServerSettings::default();
            settings.apply(&full.properties);
            println!(
                "server settings: {} properties, {} monsters",
                full.properties.len(),
                full.monsters.len()
            );
            for (key, value) in &full.properties {
                if !ServerSettings::knows(*key) {
                    println!("  unknown setting {key:#010x} = {:?}", value.0);
                }
            }
        }
        let mut w = BitWriter::new();
        update.write(&mut w);
        let again = w.finish();
        // Two bits of the first byte only say what has changed; nobody reads them.
        let same = again.len() == bytes.len()
            && again.first().map(|b| b & 0x24) == bytes.first().map(|b| b & 0x24)
            && again.get(1..) == bytes.get(1..);
        if !same {
            let at = again.iter().zip(bytes).position(|(a, b)| a != b);
            println!(
                "server settings: {} bytes, written again {}, other from byte {at:?}",
                bytes.len(),
                again.len()
            );
        }
        same
    });
    let entry = stats
        .seg_body
        .entry("ServerSettings (byte-exact)".to_owned())
        .or_default();
    if good { entry.0 += 1 } else { entry.1 += 1 }
}

fn record_body<T>(name: &str, r: abyssal_net::NetResult<T>, stats: &mut Stats) {
    match r {
        Ok(_) => {
            stats.seg_body.entry(name.to_owned()).or_default().0 += 1;
        }
        Err(e) => {
            stats.seg_body.entry(name.to_owned()).or_default().1 += 1;
            stats.note(format!("{name} body decode error: {e}"));
        }
    }
}

/// Decodes a `[NetworkSerialize]` struct from `bytes` and returns whether re-encoding reproduces
/// the input exactly (byte parity).
fn roundtrip<T: abyssal_net::NetSerialize>(bytes: &[u8]) -> Result<bool, String> {
    let mut r = BitReader::new(bytes);
    let value: T = from_reader(&mut r).map_err(|e| e.to_string())?;
    let consumed = r.bit_position().div_ceil(8);
    let reenc = to_bytes(&value);
    Ok(reenc.as_slice() == &bytes[..consumed.min(bytes.len())])
}

fn hex_decode(s: &str) -> Option<Vec<u8>> {
    if !s.len().is_multiple_of(2) {
        return None;
    }
    let mut out = Vec::with_capacity(s.len() / 2);
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        let hi = (b[i] as char).to_digit(16)?;
        let lo = (b[i + 1] as char).to_digit(16)?;
        out.push((hi * 16 + lo) as u8);
        i += 2;
    }
    Some(out)
}

fn name_of(t: u8) -> &'static str {
    match MessageType(t) {
        MessageType::UNCONNECTED => "Unconnected",
        MessageType::USER_UNRELIABLE => "UserUnreliable",
        MessageType::PING => "Ping",
        MessageType::PONG => "Pong",
        MessageType::CONNECT => "Connect",
        MessageType::CONNECT_RESPONSE => "ConnectResponse",
        MessageType::CONNECTION_ESTABLISHED => "ConnectionEstablished",
        MessageType::ACKNOWLEDGE => "Acknowledge",
        MessageType::DISCONNECT => "Disconnect",
        MessageType::EXPAND_MTU_REQUEST => "ExpandMTURequest",
        MessageType::EXPAND_MTU_SUCCESS => "ExpandMTUSuccess",
        t if (67..=98).contains(&t.0) => "UserReliableOrdered",
        _ => "other",
    }
}

/// How the client kept up with the events: the first and the last changes of what it has.
#[allow(clippy::print_stdout)] // xtask reports to the terminal.
fn report_acks(s: &Stats) {
    const SHOWN: usize = 12;
    let (first, rest) = s.acks.split_at(s.acks.len().min(SHOWN));
    let last = &rest[rest.len().saturating_sub(SHOWN)..];
    let line: Vec<String> = { first.iter().chain(last) }
        .map(|(sent, ack)| format!("{ack}/{sent}"))
        .collect();
    if !line.is_empty() {
        println!(
            "Events acknowledged/sent, first and last changes: {}",
            line.join(" ")
        );
    }
}

/// What the check of the campaign's messages has found.
#[allow(clippy::print_stdout)] // xtask reports to the terminal.
fn report_campaign(s: &Stats, all: bool) {
    print!("{}", s.campaign.report(all));
}

#[allow(clippy::print_stderr)] // xtask reports to the terminal.
fn report_summary(s: &Stats, log_path: &std::path::Path) {
    let mut out = String::new();
    out.push_str(&format!("net-decode: {}\n", log_path.display()));
    out.push_str(&format!(
        "datagrams: {} | lidgren byte-parity: {} ok, {} mismatch, {} undecodable\n",
        s.datagrams, s.lidgren_ok, s.lidgren_mismatch, s.lidgren_err
    ));
    out.push_str(&format!(
        "messages: {} | peer headers: {} ok, {} error | handshake bodies: {} byte-ok, {} mismatch, {} error\n",
        s.messages, s.peer_hdr_ok, s.peer_hdr_err, s.body_ok, s.body_mismatch, s.body_err
    ));
    out.push_str("Lidgren message types:\n");
    for (t, n) in &s.by_type {
        out.push_str(&format!("  {:>3} {:<22} {}\n", t, name_of(*t), n));
    }
    if !s.handshake_steps.is_empty() {
        out.push_str("Handshake steps:\n");
        for (k, n) in &s.handshake_steps {
            out.push_str(&format!("  {k:<32} {n}\n"));
        }
    }
    if !s.app_headers.is_empty() {
        out.push_str("Game message headers:\n");
        for (k, n) in &s.app_headers {
            out.push_str(&format!("  {k:<28} {n}\n"));
        }
    }
    if !s.segments.is_empty() {
        out.push_str("Update segments seen:\n");
        for (k, n) in &s.segments {
            out.push_str(&format!("  {k:<24} {n}\n"));
        }
    }
    if !s.seg_body.is_empty() {
        out.push_str("Segment bodies decoded (real data):\n");
        for (k, (ok, err)) in &s.seg_body {
            out.push_str(&format!("  {k:<16} {ok} ok, {err} error\n"));
        }
    }
    if s.event_total > 0 {
        out.push_str(&format!(
            "EntityEvent bodies: {} events across {} entity ids, {} distinct body lengths, {} type hashes (bodies still opaque)\n",
            s.event_total,
            s.event_by_entity.len(),
            s.event_body_len.len(),
            s.event_type_hash.len(),
        ));
        out.push_str("  top entity ids by event count (kind):\n");
        for (id, n) in top_n(&s.event_by_entity, 15) {
            out.push_str(&format!(
                "    id {id:<6} {n:>5}   {}\n",
                entity_kind_label(s, id)
            ));
        }
        out.push_str("  body-length histogram (bytes -> events), most frequent:\n");
        for (len, n) in top_n(&s.event_body_len, 15) {
            out.push_str(&format!("    {len:>4} B  {n}\n"));
        }
        out.push_str("  type hashes (count):\n");
        for (h, n) in top_n(&s.event_type_hash, 8) {
            out.push_str(&format!("    0x{h:08x}  {n}\n"));
        }
    }
    if s.spawner_total > 0 {
        out.push_str(&format!(
            "EntitySpawner (id 0xFFFF): {} events = {} remove, {} item, {} character; {} decoded + fully consumed (remove/item parity), {} item short, {} errors; id->kind map holds {} live entities\n",
            s.spawner_total,
            s.spawner_removes,
            s.spawner_item_spawns,
            s.spawner_char_spawns,
            s.spawner_full_consume,
            s.spawner_item_short,
            s.spawner_err,
            s.id_kind.len(),
        ));
        out.push_str("  top item prefabs spawned:\n");
        for (p, n) in top_n_str(&s.spawner_item_prefabs, 12) {
            out.push_str(&format!("    {p:<26} {n}\n"));
        }
    }
    report_acks(s);
    if let Some(fid) = s.focus_id {
        let pos = s.pos_kind.get(&fid);
        let kind =
            match pos {
                Some((true, uid)) => format!("item (position header, prefab uint {uid})"),
                Some((false, uid)) => format!("non-item (position header, prefab uint {uid})"),
                None => s.id_kind.get(&fid).cloned().unwrap_or_else(|| {
                    "unknown (not in the position or spawner streams)".to_owned()
                }),
            };
        out.push_str(&format!(
            "Focus entity {fid}: {} events; kind = {kind}\n",
            s.focus_bodies.len(),
        ));
        // Show both grammars: the right one concentrates on a few EventTypes, the wrong one scatters
        // across all of them, so an unidentified entity can be told apart.
        let grammars: [(&str, i32, EventTypeNamer); 2] = [
            ("as Item (4-bit EventType)", 15, item_event_type_name),
            ("as Character (5-bit EventType)", 18, char_event_type_name),
        ];
        for (label, max, namer) in grammars {
            let mut hist: EventTypeHist = BTreeMap::new();
            for body in &s.focus_bodies {
                let mut r = BitReader::new(body);
                let name = r
                    .read_ranged_i32(0, max)
                    .ok()
                    .map(namer)
                    .unwrap_or("<decode error>");
                let e = hist.entry(name.to_owned()).or_insert((0, usize::MAX, 0));
                e.0 += 1;
                e.1 = e.1.min(body.len());
                e.2 = e.2.max(body.len());
            }
            out.push_str(&format!(
                "  leading EventType {label} (count, body bytes min..max):\n"
            ));
            for (name, (n, lo, hi)) in &hist {
                out.push_str(&format!("    {name:<28} {n:>5}   {lo}..{hi} B\n"));
            }
        }
        // Raw body byte-strings, to eyeball the real layout.
        let mut seen: BTreeMap<String, u64> = BTreeMap::new();
        for body in &s.focus_bodies {
            let hex: String = body.iter().map(|b| format!("{b:02x}")).collect();
            *seen.entry(hex).or_default() += 1;
        }
        out.push_str(&format!(
            "  {} distinct body byte-strings; most common:\n",
            seen.len()
        ));
        for (hex, n) in top_n_str(&seen, 12) {
            out.push_str(&format!("    {hex:<28} {n}\n"));
        }
    }
    if !s.round_messages.is_empty() {
        out.push_str("Round start/end messages:\n");
        for m in &s.round_messages {
            out.push_str(&format!("  {m}\n"));
        }
    }
    if !s.notes.is_empty() {
        out.push_str("Notes (first 20):\n");
        for note in &s.notes {
            out.push_str(&format!("  - {note}\n"));
        }
    }
    eprint!("{out}");
}
