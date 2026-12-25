// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! `Eventaction` messages: what the scripted events of the server show the players, and the answers
//! of the players (`EventmanagerResponse`).
//!
//! Rules: `docs/specs/net-missions.md` §7.

use abyssal_content::events::actions::{EventState, MessageBoxDef};
use abyssal_sim::EntityId;
use abyssal_sim::sim::events::news::{Answer, EventNews, ObjectiveNews, Talk};

use crate::bitstream::{BitReader, BitWriter};
use crate::error::{NetError, NetResult};
use crate::netstruct::{NetRead, NetSerialize, NetWrite, from_reader, to_bytes};
use abyssal_content::events::actions::DataOp;
use abyssal_world::campaign::map_news::MapNews;

/// The kinds of messages in the order of their numbers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
enum Kind {
    Conversation = 0,
    SelectedOption = 1,
    StatusEffect = 2,
    Mission = 3,
    UnlockPath = 4,
    EventLog = 5,
    EventObjective = 6,
    ModifyLocation = 7,
    EventLogState = 8,
    MessageBox = 9,
    SetMetadata = 10,
    EventLogRemove = 11,
}

impl Kind {
    fn from_u8(n: u8) -> NetResult<Self> {
        use Kind as K;
        [
            K::Conversation,
            K::SelectedOption,
            K::StatusEffect,
            K::Mission,
            K::UnlockPath,
            K::EventLog,
            K::EventObjective,
            K::ModifyLocation,
            K::EventLogState,
            K::MessageBox,
            K::SetMetadata,
            K::EventLogRemove,
        ]
        .into_iter()
        .find(|k| *k as u8 == n)
        .ok_or_else(|| NetError::Malformed(format!("no event message {n}")))
    }
}

/// The byte of "the close button" among the endings, and of "not now" among the answers.
const NONE: u8 = u8::MAX;

/// A message of the server's event manager.
#[derive(Debug, Clone, PartialEq)]
pub enum EventMessage {
    /// Something players see.
    News(EventNews),
    /// Something of the campaign's map or its memory has changed (`net-campaign.md` §10).
    Map(MapNews),
}

fn operation_of(n: u8) -> NetResult<DataOp> {
    match n {
        0 => Ok(DataOp::Set),
        1 => Ok(DataOp::Multiply),
        2 => Ok(DataOp::Add),
        n => Err(NetError::Malformed(format!("no operation {n} on a value"))),
    }
}

fn operation_number(op: DataOp) -> u8 {
    match op {
        DataOp::Set => 0,
        DataOp::Multiply => 1,
        DataOp::Add => 2,
    }
}

/// A line of the log on the wire.
struct LogEntry {
    event: String,
    entry: String,
    text: String,
    send_message: bool,
    persistent: bool,
}

impl NetSerialize for LogEntry {
    fn net_write(&self, w: &mut NetWrite) {
        w.write_string(&self.event);
        w.write_string(&self.entry);
        w.write_string(&self.text);
        w.write_bool(self.send_message);
        w.write_bool(self.persistent);
    }

    fn net_read(r: &mut NetRead) -> NetResult<Self> {
        Ok(Self {
            event: r.read_string()?,
            entry: r.read_string()?,
            text: r.read_string()?,
            send_message: r.read_bool()?,
            persistent: r.read_bool()?,
        })
    }
}

/// How an event stands.
struct LogState(String, EventState);

const STATES: [EventState; 3] = [
    EventState::Incomplete,
    EventState::Completed,
    EventState::Failed,
];

impl NetSerialize for LogState {
    fn net_write(&self, w: &mut NetWrite) {
        w.write_string(&self.0);
        let n = STATES.iter().position(|s| *s == self.1).unwrap_or(0);
        w.write_ranged_i32(n as i32, 0, 2);
    }

    fn net_read(r: &mut NetRead) -> NetResult<Self> {
        let event = r.read_string()?;
        let n = r.read_ranged_i32(0, 2)?;
        let state = usize::try_from(n).ok().and_then(|n| STATES.get(n));
        let state = state.ok_or_else(|| NetError::Malformed(format!("no event state {n}")))?;
        Ok(Self(event, *state))
    }
}

/// One identifier.
struct Name(String);

impl NetSerialize for Name {
    fn net_write(&self, w: &mut NetWrite) {
        w.write_string(&self.0);
    }

    fn net_read(r: &mut NetRead) -> NetResult<Self> {
        r.read_string().map(Self)
    }
}

/// The last number of `SegmentActionType`.
const LAST_OBJECTIVE_OP: i32 = 7;

struct Objective(ObjectiveNews);

impl NetSerialize for Objective {
    fn net_write(&self, w: &mut NetWrite) {
        let o = &self.0;
        w.write_ranged_i32(i32::from(o.op), 0, LAST_OBJECTIVE_OP);
        w.write_string(&o.identifier);
        w.write_string(&o.objective_tag);
        w.write_string(&o.text_tag);
        w.write_string(&o.parent);
        w.write_bool(o.can_be_completed);
    }

    fn net_read(r: &mut NetRead) -> NetResult<Self> {
        Ok(Self(ObjectiveNews {
            op: r.read_ranged_i32(0, LAST_OBJECTIVE_OP)? as u8,
            identifier: r.read_string()?,
            objective_tag: r.read_string()?,
            text_tag: r.read_string()?,
            parent: r.read_string()?,
            can_be_completed: r.read_bool()?,
        }))
    }
}

struct MessageBox(MessageBoxDef);

impl NetSerialize for MessageBox {
    fn net_write(&self, w: &mut NetWrite) {
        let m = &self.0;
        w.write_ranged_i32(i32::from(m.op), 0, 3);
        for s in [&m.identifier, &m.tag, &m.header, &m.text, &m.icon_style] {
            w.write_string(s);
        }
        w.write_ranged_i32(i32::from(m.style), 0, 1);
        w.write_bool(m.hide_close_button);
        for s in [
            &m.target_tag,
            &m.close_on_input,
            &m.close_on_select_tag,
            &m.close_on_pick_up_tag,
            &m.close_on_equip_tag,
            &m.close_on_exit_room,
            &m.close_on_in_room,
            &m.objective_tag,
        ] {
            w.write_string(s);
        }
        w.write_bool(m.objective_can_be_completed);
        w.write_string(&m.parent_objective_id);
    }

    fn net_read(r: &mut NetRead) -> NetResult<Self> {
        Ok(Self(MessageBoxDef {
            op: r.read_ranged_i32(0, 3)? as u8,
            identifier: r.read_string()?,
            tag: r.read_string()?,
            header: r.read_string()?,
            text: r.read_string()?,
            icon_style: r.read_string()?,
            style: r.read_ranged_i32(0, 1)? as u8,
            hide_close_button: r.read_bool()?,
            target_tag: r.read_string()?,
            close_on_input: r.read_string()?,
            close_on_select_tag: r.read_string()?,
            close_on_pick_up_tag: r.read_string()?,
            close_on_equip_tag: r.read_string()?,
            close_on_exit_room: r.read_string()?,
            close_on_in_room: r.read_string()?,
            objective_tag: r.read_string()?,
            objective_can_be_completed: r.read_bool()?,
            parent_objective_id: r.read_string()?,
        }))
    }
}

struct Metadata(u8, String, String);

impl NetSerialize for Metadata {
    fn net_write(&self, w: &mut NetWrite) {
        w.write_ranged_i32(i32::from(self.0), 0, 2);
        w.write_string(&self.1);
        w.write_string(&self.2);
    }

    fn net_read(r: &mut NetRead) -> NetResult<Self> {
        Ok(Self(
            r.read_ranged_i32(0, 2)? as u8,
            r.read_string()?,
            r.read_string()?,
        ))
    }
}

fn read_talk(r: &mut BitReader) -> NetResult<Talk> {
    let id = r.read_u16()?;
    let sprite = r.read_string()?;
    let dialog_type = r.read_byte()?;
    let continues = r.read_bool()?;
    let speaker = r.read_u16()?;
    let text = r.read_string()?;
    let fade_to_black = r.read_bool()?;
    let hide_close_button = r.read_bool()?;
    let options = (0..r.read_byte()?)
        .map(|_| r.read_string())
        .collect::<NetResult<_>>()?;
    let endings = (0..r.read_byte()?)
        .map(|_| {
            let n = r.read_byte()?;
            Ok(if n == NONE { -1 } else { i32::from(n) })
        })
        .collect::<NetResult<_>>()?;
    Ok(Talk {
        id,
        sprite,
        dialog_type,
        continues,
        speaker: (speaker != 0).then_some(EntityId(speaker)),
        text,
        fade_to_black,
        hide_close_button,
        options,
        endings,
    })
}

fn write_talk(t: &Talk, w: &mut BitWriter) {
    w.write_u16(t.id);
    w.write_string(&t.sprite);
    w.write_byte(t.dialog_type);
    w.write_bool(t.continues);
    w.write_u16(t.speaker.map_or(0, |s| s.0));
    w.write_string(&t.text);
    w.write_bool(t.fade_to_black);
    w.write_bool(t.hide_close_button);
    let most = usize::from(u8::MAX);
    w.write_byte(t.options.len().min(most) as u8);
    for option in t.options.iter().take(most) {
        w.write_string(option);
    }
    w.write_byte(t.endings.len().min(most) as u8);
    for &end in t.endings.iter().take(most) {
        w.write_byte(u8::try_from(end).unwrap_or(NONE));
    }
}

impl EventMessage {
    /// Reads the body.
    pub fn read(r: &mut BitReader) -> NetResult<Self> {
        let news = match Kind::from_u8(r.read_byte()?)? {
            Kind::Conversation => EventNews::Talk(read_talk(r)?),
            Kind::SelectedOption => EventNews::Chosen {
                id: r.read_u16()?,
                option: i32::from(r.read_byte()?) - 1,
                closes: r.read_bool()?,
            },
            Kind::StatusEffect => {
                let event = r.read_string()?;
                let action = u32::from(r.read_u16()?);
                let targets = (0..r.read_u16()?)
                    .map(|_| r.read_u16().map(EntityId))
                    .collect::<NetResult<_>>()?;
                EventNews::Effects {
                    event,
                    action,
                    targets,
                }
            }
            Kind::Mission => {
                return Ok(Self::Map(MapNews::Mission {
                    mission: r.read_string()?,
                    ends: [r.read_i32()?, r.read_i32()?],
                    index: r.read_i32()?,
                    notify: r.read_bool()?,
                    name: r.read_string()?,
                    discovered: r.read_bool()?,
                }));
            }
            Kind::UnlockPath => return Ok(Self::Map(MapNews::Path(r.read_u16()?))),
            Kind::EventLog => {
                let e: LogEntry = from_reader(r)?;
                EventNews::LogEntry {
                    event: e.event,
                    entry: e.entry,
                    text: e.text,
                    send_message: e.send_message,
                    persistent: e.persistent,
                }
            }
            Kind::EventObjective => EventNews::Objective(from_reader::<Objective>(r)?.0),
            Kind::ModifyLocation => {
                return Ok(Self::Map(MapNews::Place {
                    location: r.read_u16()?,
                    kind: r.read_string()?,
                    factions: [r.read_string()?, r.read_string()?],
                }));
            }
            Kind::EventLogState => {
                let LogState(event, state) = from_reader(r)?;
                EventNews::LogState { event, state }
            }
            Kind::MessageBox => EventNews::MessageBox(Box::new(from_reader::<MessageBox>(r)?.0)),
            Kind::SetMetadata => {
                let Metadata(operation, value, key) = from_reader(r)?;
                return Ok(Self::Map(MapNews::Memory {
                    operation: operation_of(operation)?,
                    key,
                    value,
                }));
            }
            Kind::EventLogRemove => EventNews::LogRemove {
                event: from_reader::<Name>(r)?.0,
            },
        };
        Ok(Self::News(news))
    }

    /// Writes the body.
    pub fn write(&self, w: &mut BitWriter) {
        match self {
            Self::News(news) => write_news(news, w),
            Self::Map(news) => write_map_news(news, w),
        }
    }
}

fn write_map_news(news: &MapNews, w: &mut BitWriter) {
    match news {
        MapNews::Mission {
            mission,
            ends,
            index,
            notify,
            name,
            discovered,
        } => {
            w.write_byte(Kind::Mission as u8);
            w.write_string(mission);
            w.write_i32(ends[0]);
            w.write_i32(ends[1]);
            w.write_i32(*index);
            w.write_bool(*notify);
            w.write_string(name);
            w.write_bool(*discovered);
        }
        MapNews::Path(connection) => {
            w.write_byte(Kind::UnlockPath as u8);
            w.write_u16(*connection);
        }
        MapNews::Place {
            location,
            kind,
            factions,
        } => {
            w.write_byte(Kind::ModifyLocation as u8);
            w.write_u16(*location);
            w.write_string(kind);
            w.write_string(&factions[0]);
            w.write_string(&factions[1]);
        }
        MapNews::Memory {
            operation,
            key,
            value,
        } => {
            w.write_byte(Kind::SetMetadata as u8);
            let data = Metadata(operation_number(*operation), value.clone(), key.clone());
            w.write_bytes(&to_bytes(&data));
        }
    }
}

fn write_news(news: &EventNews, w: &mut BitWriter) {
    match news {
        EventNews::Talk(talk) => {
            w.write_byte(Kind::Conversation as u8);
            write_talk(talk, w);
        }
        EventNews::Chosen { id, option, closes } => {
            w.write_byte(Kind::SelectedOption as u8);
            w.write_u16(*id);
            w.write_byte(u8::try_from(option + 1).unwrap_or(0));
            w.write_bool(*closes);
        }
        EventNews::Effects {
            event,
            action,
            targets,
        } => {
            w.write_byte(Kind::StatusEffect as u8);
            w.write_string(event);
            w.write_u16(u16::try_from(*action).unwrap_or(u16::MAX));
            let most = usize::from(u16::MAX);
            w.write_u16(targets.len().min(most) as u16);
            for target in targets.iter().take(most) {
                w.write_u16(target.0);
            }
        }
        EventNews::Objective(o) => {
            w.write_byte(Kind::EventObjective as u8);
            w.write_bytes(&to_bytes(&Objective(o.clone())));
        }
        EventNews::MessageBox(m) => {
            w.write_byte(Kind::MessageBox as u8);
            w.write_bytes(&to_bytes(&MessageBox((**m).clone())));
        }
        EventNews::LogEntry {
            event,
            entry,
            text,
            send_message,
            persistent,
        } => {
            w.write_byte(Kind::EventLog as u8);
            w.write_bytes(&to_bytes(&LogEntry {
                event: event.clone(),
                entry: entry.clone(),
                text: text.clone(),
                send_message: *send_message,
                persistent: *persistent,
            }));
        }
        EventNews::LogState { event, state } => {
            w.write_byte(Kind::EventLogState as u8);
            w.write_bytes(&to_bytes(&LogState(event.clone(), *state)));
        }
        EventNews::LogRemove { event } => {
            w.write_byte(Kind::EventLogRemove as u8);
            w.write_bytes(&to_bytes(&Name(event.clone())));
        }
    }
}

/// Reads the body of `EventmanagerResponse`.
pub fn read_answer(r: &mut BitReader) -> NetResult<Answer> {
    let id = r.read_u16()?;
    let option = r.read_byte()?;
    Ok(Answer {
        id,
        option: (option != NONE).then_some(option),
    })
}

/// Writes the body of `EventmanagerResponse`.
pub fn write_answer(answer: &Answer, w: &mut BitWriter) {
    w.write_u16(answer.id);
    w.write_byte(answer.option.unwrap_or(NONE));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(message: &EventMessage) {
        let mut w = BitWriter::new();
        message.write(&mut w);
        let bytes = w.finish();
        let mut r = BitReader::new(&bytes);
        assert_eq!(&EventMessage::read(&mut r).expect("reads"), message);
        assert!(r.bits_remaining() < 8, "{message:?}");
        for len in 0..bytes.len() {
            let _ = EventMessage::read(&mut BitReader::new(&bytes[..len]));
        }
    }

    #[test]
    fn every_message_round_trips() {
        let s = str::to_owned;
        let talk = Talk {
            id: 12,
            sprite: s("pic"),
            dialog_type: 1,
            continues: true,
            speaker: Some(EntityId(300)),
            text: s("Hello"),
            fade_to_black: false,
            hide_close_button: true,
            options: vec![s("yes"), s("no")],
            endings: vec![1, -1],
        };
        let news = [
            EventNews::Talk(talk),
            EventNews::Talk(Talk::default()),
            EventNews::Chosen {
                id: 3,
                option: 0,
                closes: true,
            },
            EventNews::Effects {
                event: s("event"),
                action: 7,
                targets: vec![EntityId(1), EntityId(9)],
            },
            EventNews::Objective(ObjectiveNews {
                op: 7,
                identifier: s("a"),
                objective_tag: s("b"),
                text_tag: s("c"),
                parent: s("d"),
                can_be_completed: true,
            }),
            EventNews::MessageBox(Box::new(MessageBoxDef {
                op: 3,
                identifier: s("id"),
                tag: s("tag"),
                header: s("header"),
                text: s("text"),
                icon_style: s("icon"),
                style: 1,
                hide_close_button: true,
                target_tag: s("target"),
                close_on_input: s("Use"),
                close_on_select_tag: String::new(),
                close_on_pick_up_tag: String::new(),
                close_on_equip_tag: String::new(),
                close_on_exit_room: s("room"),
                close_on_in_room: String::new(),
                objective_tag: s("objective"),
                objective_can_be_completed: false,
                parent_objective_id: s("parent"),
            })),
            EventNews::LogEntry {
                event: s("event"),
                entry: s("entry"),
                text: s("text"),
                send_message: true,
                persistent: false,
            },
            EventNews::LogState {
                event: s("event"),
                state: EventState::Failed,
            },
            EventNews::LogRemove { event: s("event") },
        ];
        for n in news {
            check(&EventMessage::News(n));
        }
        check(&EventMessage::Map(MapNews::Mission {
            mission: s("m"),
            ends: [3, -1],
            index: 2,
            notify: true,
            name: s("Name"),
            discovered: true,
        }));
        check(&EventMessage::Map(MapNews::Path(8)));
        check(&EventMessage::Map(MapNews::Place {
            location: 4,
            kind: s("city"),
            factions: [s("coalition"), String::new()],
        }));
        check(&EventMessage::Map(MapNews::Memory {
            operation: DataOp::Add,
            key: s("x"),
            value: s("1"),
        }));
    }

    #[test]
    fn answers_round_trip() {
        for option in [None, Some(0), Some(3)] {
            let answer = Answer { id: 9, option };
            let mut w = BitWriter::new();
            write_answer(&answer, &mut w);
            assert_eq!(read_answer(&mut BitReader::new(&w.finish())), Ok(answer));
        }
    }

    #[test]
    fn an_unknown_kind_is_an_error() {
        assert!(EventMessage::read(&mut BitReader::new(&[12, 0, 0])).is_err());
    }
}
