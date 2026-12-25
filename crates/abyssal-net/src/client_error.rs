// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What a client reports when it can no longer follow the round.
//!
//! Rules: `docs/specs/net-replication.md` ("When a client gives up").

use std::fmt;

use crate::bitstream::{BitReader, BitWriter};
use crate::error::{NetError, NetResult};

/// The most submarine names in a report.
const MAX_SUBS: usize = 5;

/// The report (`Error`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClientError {
    /// An event is missing.
    MissingEvent {
        /// The one that was due.
        expected: u16,
        /// The one that came.
        received: u16,
    },
    /// An event is about an entity the client does not have.
    MissingEntity {
        /// The event.
        event: u16,
        /// The entity.
        entity: u16,
        /// How many submarines the client has loaded.
        sub_count: u8,
        /// The names of the first of them.
        subs: Vec<String>,
    },
}

impl ClientError {
    /// Writes the report.
    pub fn write(&self, w: &mut BitWriter) {
        match self {
            Self::MissingEvent { expected, received } => {
                w.write_byte(0);
                w.write_u16(*expected);
                w.write_u16(*received);
            }
            Self::MissingEntity {
                event,
                entity,
                sub_count,
                subs,
            } => {
                w.write_byte(1);
                w.write_u16(*event);
                w.write_u16(*entity);
                w.write_byte(*sub_count);
                for sub in subs.iter().take(MAX_SUBS) {
                    w.write_string(sub);
                }
            }
        }
    }

    /// Reads a report.
    pub fn read(r: &mut BitReader) -> NetResult<Self> {
        match r.read_byte()? {
            0 => Ok(Self::MissingEvent {
                expected: r.read_u16()?,
                received: r.read_u16()?,
            }),
            1 => {
                let (event, entity) = (r.read_u16()?, r.read_u16()?);
                let sub_count = r.read_byte()?;
                let subs = (0..usize::from(sub_count).min(MAX_SUBS))
                    .map(|_| r.read_string())
                    .collect::<NetResult<_>>()?;
                Ok(Self::MissingEntity {
                    event,
                    entity,
                    sub_count,
                    subs,
                })
            }
            n => Err(NetError::Malformed(format!("no client error {n}"))),
        }
    }
}

impl fmt::Display for ClientError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingEvent { expected, received } => {
                write!(f, "event {expected} was due, but {received} came")
            }
            Self::MissingEntity {
                event,
                entity,
                sub_count,
                subs,
            } => write!(
                f,
                "event {event} is about the entity {entity}, which does not exist there \
                 ({sub_count} submarines: {})",
                subs.join(", ")
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_come_through() {
        let reports = [
            ClientError::MissingEvent {
                expected: 5,
                received: 7,
            },
            ClientError::MissingEntity {
                event: 9,
                entity: 1000,
                sub_count: 7,
                subs: ["a", "b", "c", "d", "e"].map(str::to_owned).to_vec(),
            },
        ];
        for report in reports {
            let mut w = BitWriter::new();
            report.write(&mut w);
            let bytes = w.finish();
            assert_eq!(ClientError::read(&mut BitReader::new(&bytes)), Ok(report));
        }
        assert!(ClientError::read(&mut BitReader::new(&[7])).is_err());
    }
}
