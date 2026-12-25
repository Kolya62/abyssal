// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Chat messages, hearing, radio and garbling, and the speech queue.
//! Rules: docs/specs/chat.md §1–§4.
//!
//! Message texts are composed by the client (game texts live there); the
//! simulation decides who hears what and when a queued line is sent.

use abyssal_core::collections::HashMap;

use bevy_ecs::prelude::{Component, Entity, World};

use crate::EntityId;

/// The text chat speak range (world px, `chat.md` §1).
// Matches original behaviour: speak range of text chat.
pub const SPEAK_RANGE: f32 = 2200.0;

/// A chat message type (§2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ChatKind {
    /// Spoken lines without radio, item speech.
    Default,
    /// Errors.
    Error,
    /// The dead.
    Dead,
    /// Server messages.
    Server,
    /// Radio lines.
    Radio,
    /// Private messages.
    Private,
    /// Console output.
    Console,
    /// Message boxes.
    MessageBox,
    /// Crew-wide orders and reports.
    Order,
    /// Server log.
    ServerLog,
    /// Server message box.
    ServerMessageBox,
    /// In-game server message box.
    ServerMessageBoxInGame,
    /// Team chat.
    Team,
    /// Blocked by the spam filter.
    BlockedBySpamFilter,
}

/// The UI sound a message plays when it is added (§12).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChatSound {
    /// `ChatMessage`.
    Chat,
    /// `RadioMessage`.
    Radio,
    /// `DeadMessage`.
    Dead,
}

impl ChatKind {
    /// The message colour of the type (§2 table).
    pub fn color(self) -> [u8; 4] {
        match self {
            Self::Default => [190, 198, 205, 255],
            Self::Error => [204, 74, 78, 255],
            Self::Dead => [136, 177, 255, 255],
            Self::Server => [157, 225, 160, 255],
            Self::Radio => [238, 208, 0, 255],
            Self::Private => [64, 240, 89, 255],
            Self::Console | Self::MessageBox => [255, 255, 255, 255],
            Self::Order => [255, 128, 0, 255],
            Self::ServerLog | Self::ServerMessageBox | Self::ServerMessageBoxInGame => [0, 0, 0, 0],
            Self::Team => [86, 91, 205, 255],
            Self::BlockedBySpamFilter => [255, 0, 0, 255],
        }
    }

    /// The UI sound of an added message (§12).
    pub fn sound(self) -> ChatSound {
        match self {
            Self::Radio => ChatSound::Radio,
            Self::Dead => ChatSound::Dead,
            _ => ChatSound::Chat,
        }
    }
}

/// Who sent a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChatSender {
    /// A character.
    Character(EntityId),
    /// An item (item speech, wifi lines).
    Item(EntityId),
}

/// A chat message (§1).
#[derive(Debug, Clone, PartialEq)]
pub struct ChatMessage {
    /// Sender name (may be empty).
    pub sender_name: String,
    /// Text.
    pub text: String,
    /// Type.
    pub kind: ChatKind,
    /// Sender entity.
    pub sender: Option<ChatSender>,
    /// Custom colour.
    pub custom_color: Option<[u8; 4]>,
}

impl ChatMessage {
    /// The message colour: custom, else the type's (§2).
    pub fn color(&self) -> [u8; 4] {
        self.custom_color.unwrap_or_else(|| self.kind.color())
    }
}

/// Something the chat did that the client shows.
#[derive(Debug, Clone, PartialEq)]
pub enum ChatEvent {
    /// Add a message to the single-player chat (§4 "add single-player
    /// message"; the speaking icon of a non-bot sender, §4).
    Message(ChatMessage),
    /// Show a speech bubble over a character or item (§10.1).
    Bubble {
        /// The speaking entity.
        entity: EntityId,
        /// The entity is an item (always a text bubble).
        item: bool,
        /// The original text.
        text: String,
        /// Colour of the line's type.
        color: [u8; 4],
    },
    /// A radio transmits a chat line as a signal (SG §11.5; hook).
    Transmit {
        /// The radio item.
        radio: EntityId,
        /// The (garbled) text.
        text: String,
    },
}

/// A listener or speaker for garbling: world position and hull.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ear {
    /// World position (px).
    pub pos: [f32; 2],
    /// Hull at the position.
    pub hull: Option<Entity>,
    /// The submarine whose space the body is in: its walls stand there and nowhere else.
    pub sub: Option<usize>,
}

/// The garble amount between a listener and a sender (§3.1). `connected`
/// lists the hulls within two open-gap steps of the sender's hull (its own
/// excluded); `blocked` is the visibility ray between them.
pub fn garble_amount(
    listener: Option<&Ear>,
    sender: Option<&Ear>,
    range: f32,
    obstruction: f32,
    connected: &dyn Fn(Entity) -> Vec<Entity>,
    blocked: &dyn Fn() -> bool,
) -> f32 {
    let (Some(l), Some(s)) = (listener, sender) else {
        return 0.0;
    };
    if l.pos == s.pos {
        return 0.0;
    }
    let mut d = (l.pos[0] - s.pos[0]).hypot(l.pos[1] - s.pos[1]);
    if d > range {
        return 1.0;
    }
    if l.hull != s.hull && obstruction >= 1.0 {
        let far = match (s.hull, l.hull) {
            (None, _) => true,
            (Some(sh), lh) => lh.is_none_or(|lh| !connected(sh).contains(&lh)),
        };
        if far && blocked() {
            d = (d + 100.0) * obstruction;
        }
    }
    if d > range { 1.0 } else { d / range }
}

/// Removes rich-text tags (`‖…‖` segments).
pub fn strip_rich(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut inside = false;
    for c in text.chars() {
        if c == '‖' {
            inside = !inside;
        } else if !inside {
            out.push(c);
        }
    }
    out
}

/// Garbles a text by an amount (§3.2): `draw` gives one unsynced value in
/// [0, 1) per character after the start index.
pub fn garble_text(text: &str, amount: f32, draw: &mut dyn FnMut() -> f32) -> String {
    if amount < 0.3 {
        return text.to_owned();
    }
    if amount >= 1.0 {
        return String::new();
    }
    let p = (amount - 0.3) / 0.7;
    let plain = strip_rich(text);
    let chars: Vec<char> = plain.chars().collect();
    let colon = chars.iter().position(|&c| c == ':').map_or(0, |i| i + 1);
    let k = colon.max(1);
    chars
        .iter()
        .enumerate()
        .map(|(i, &c)| if i > k && draw() < p { '-' } else { c })
        .collect()
}

/// A chat-linked radio for the hearing rules (§1, §3.3).
#[derive(Debug, Clone, PartialEq)]
pub struct Radio {
    /// The radio item.
    pub item: EntityId,
    /// World position of the item.
    pub pos: [f32; 2],
    /// Range as a sender.
    pub range: f32,
    /// Channel.
    pub channel: i32,
    /// `TeamID` as written.
    pub team: String,
    /// `AllowCrossTeamCommunication`.
    pub allow_cross_team: bool,
    /// Jammed (jam timer > 0).
    pub jammed: bool,
    /// Channel presets (`channelmemory`, 10 entries).
    pub memory: [i32; 10],
}

impl Radio {
    /// Can this receiver hear `sender` (SG §11.3 rules 1–3, 5, 6)?
    pub fn can_receive(&self, sender: &Radio) -> bool {
        let d = (self.pos[0] - sender.pos[0]).hypot(self.pos[1] - sender.pos[1]);
        self.channel == sender.channel
            && (self.team.eq_ignore_ascii_case(&sender.team) || self.allow_cross_team)
            && !self.jammed
            && d <= sender.range
    }
}

/// One side of a character-to-character hearing check.
#[derive(Debug, Clone, PartialEq)]
pub struct Speaker {
    /// Position and hull.
    pub ear: Ear,
    /// Alive.
    pub alive: bool,
    /// Has an inventory.
    pub has_inventory: bool,
    /// Speech impediment 0–100.
    pub impediment: f32,
    /// Equipped chat-linked radios, inventory order.
    pub radios: Vec<Radio>,
}

/// The text a listener hears of a character's line (§3.3).
pub fn heard_text(
    text: &str,
    kind: ChatKind,
    speaker: Option<&Speaker>,
    listener: Option<&Speaker>,
    connected: &dyn Fn(Entity) -> Vec<Entity>,
    blocked: &dyn Fn() -> bool,
    draw: &mut dyn FnMut() -> f32,
) -> String {
    let Some(s) = speaker else {
        return String::new();
    };
    let spoken = |draw: &mut dyn FnMut() -> f32| {
        let mut range = SPEAK_RANGE;
        if kind == ChatKind::Default && s.impediment > 0.0 {
            range *= 1.0 - s.impediment / 100.0;
        }
        let amount = garble_amount(
            listener.map(|l| &l.ear),
            Some(&s.ear),
            range,
            3.0,
            connected,
            blocked,
        );
        garble_text(text, amount, draw)
    };
    match kind {
        ChatKind::Default => match listener {
            Some(l) if l.alive => spoken(draw),
            _ => text.to_owned(),
        },
        ChatKind::Radio | ChatKind::Order => {
            let Some(l) = listener.filter(|l| l.has_inventory && l.alive) else {
                return text.to_owned();
            };
            for lr in &l.radios {
                for sr in &s.radios {
                    if !lr.can_receive(sr) {
                        continue;
                    }
                    let d = (lr.pos[0] - sr.pos[0]).hypot(lr.pos[1] - sr.pos[1]);
                    let amount = if lr.pos == sr.pos {
                        0.0
                    } else if d > sr.range {
                        1.0
                    } else {
                        d / sr.range
                    };
                    let mut out = garble_text(text, amount, draw);
                    if s.impediment > 0.0 {
                        out = garble_text(&out, s.impediment / 100.0, draw);
                    }
                    return out;
                }
            }
            spoken(draw)
        }
        _ => text.to_owned(),
    }
}

/// Can `listener` hear `speaker` (§3.4)?
pub fn can_hear(
    listener: &Speaker,
    speaker: Option<&Speaker>,
    same: bool,
    connected: &dyn Fn(Entity) -> Vec<Entity>,
    blocked: &dyn Fn() -> bool,
    draw: &mut dyn FnMut() -> f32,
) -> bool {
    let Some(s) = speaker else {
        return false;
    };
    if s.impediment > 100.0 {
        return false;
    }
    if same {
        return true;
    }
    let kind = if !listener.radios.is_empty() && !s.radios.is_empty() {
        ChatKind::Radio
    } else {
        ChatKind::Default
    };
    !heard_text(
        "message",
        kind,
        Some(s),
        Some(listener),
        connected,
        blocked,
        draw,
    )
    .is_empty()
}

/// A line waiting in a speaker's queue (§4.2).
#[derive(Debug, Clone, PartialEq)]
pub struct QueuedLine {
    /// Text.
    pub text: String,
    /// Type; `None` = radio if the speaker has one, else default.
    pub kind: Option<ChatKind>,
    /// Seconds until it is sent.
    pub delay: f32,
    /// Identifier for the similar-line rule.
    pub identifier: Option<String>,
}

/// A character's speech state (§4, §4.2).
#[derive(Component, Debug, Clone, Default, PartialEq)]
pub struct Speech {
    /// Queued lines.
    pub queue: Vec<QueuedLine>,
    /// Send time (s) of recent lines by identifier.
    pub sent: HashMap<String, f64>,
    /// Text chat volume (decays 0.2/s; raises the AI sound range).
    pub text_chat_volume: f32,
    /// How loud its player talks through voice chat, 0–1 (`net-voice.md` §5.1).
    pub voice_loudness: f32,
}

impl Speech {
    /// Queues a line (§4.2). Returns false when it was dropped by the
    /// similar-line rule.
    pub fn push(&mut self, line: QueuedLine, min_interval: f64, now: f64) -> bool {
        if let Some(id) = &line.identifier {
            if let Some(&t) = self.sent.get(id) {
                if now - t < min_interval {
                    return false;
                }
                self.sent.remove(id);
            }
            if self.queue.iter().any(|q| q.identifier.as_ref() == Some(id)) {
                return false;
            }
        }
        self.queue.push(line);
        true
    }

    /// Counts the delays down and takes the due lines (§4.2).
    pub fn due(&mut self, dt: f32) -> Vec<QueuedLine> {
        for q in &mut self.queue {
            q.delay -= dt;
        }
        let (due, wait): (Vec<_>, Vec<_>) = std::mem::take(&mut self.queue)
            .into_iter()
            .partition(|q| q.delay <= 0.0);
        self.queue = wait;
        due
    }

    /// Records sent lines and prunes old identifiers (> 60 s when more
    /// than 100 are remembered).
    pub fn record(&mut self, identifier: Option<&str>, now: f64) {
        if let Some(id) = identifier {
            self.sent.insert(id.to_owned(), now);
        }
        if self.sent.len() > 100 {
            self.sent.retain(|_, t| now - *t <= 60.0);
        }
    }
}

/// Hulls reachable from `hull` within two steps through open gaps (the
/// hull itself excluded; §3.1).
pub fn connected_hulls(world: &World, hull: Entity) -> Vec<Entity> {
    let Some(order) = world.get_resource::<crate::sim::EntityOrder>() else {
        return Vec::new();
    };
    let links: Vec<(Entity, Entity)> = order
        .gaps
        .iter()
        .filter_map(|&g| world.get::<crate::sim::water::GapState>(g))
        .filter(|g| g.open > 0.0 && !g.disabled && g.links.len() == 2)
        .map(|g| (g.links[0], g.links[1]))
        .collect();
    let mut found: Vec<Entity> = Vec::new();
    let mut frontier = vec![hull];
    for _ in 0..2 {
        let mut next = Vec::new();
        for &h in &frontier {
            for &(a, b) in &links {
                let other = if a == h {
                    b
                } else if b == h {
                    a
                } else {
                    continue;
                };
                if other != hull && !found.contains(&other) {
                    found.push(other);
                    next.push(other);
                }
            }
        }
        frontier = next;
    }
    found
}
