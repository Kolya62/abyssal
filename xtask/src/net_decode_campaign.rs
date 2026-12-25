// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The campaign's messages in a capture: each is read to its end, written again and compared bit for
//! bit (`docs/specs/net-campaign.md`, test plan). Part of `cargo xtask net-decode`.

use std::collections::BTreeMap;
use std::fmt::Debug;

use abyssal_net::NetResult;
use abyssal_net::bitstream::{BitReader, BitWriter};
use abyssal_net::campaign::clinic::{ClinicNews, ClinicRequest};
use abyssal_net::campaign::crew::{
    BotTakeover, CrewRequest, CrewState, RecipeUnlocked, ReserveToggle, SpawnChoice,
};
use abyssal_net::campaign::fields::{read_fields, write_fields};
use abyssal_net::campaign::money::{MoneyTransfer, SalaryChange, WalletNews};
use abyssal_net::campaign::ready_check::{ReadyCheckNews, ReadyCheckRequest};
use abyssal_net::campaign::setup::{BackupList, BackupRequest, CampaignSetup, SaveList};
use abyssal_net::campaign::trade::{StoreRejection, StoresMessage};
use abyssal_net::client_session::ServerCommand;
use abyssal_net::codec::{read_wire, write_wire};
use abyssal_net::headers::{ClientPacketHeader, ServerPacketHeader};

/// How much of a message is shown.
const SHOWN: usize = 1200;

/// What has come of the checks.
#[derive(Debug, Default)]
pub struct CampaignChecks {
    /// Per kind: the same again, something else, unreadable.
    counts: BTreeMap<String, [u64; 3]>,
    problems: Vec<String>,
    /// The messages, one line each, those that repeat only once.
    lines: Vec<String>,
    last: BTreeMap<String, String>,
}

/// `len` bits from `start` on, as bytes; the last one is filled up with zeros.
fn bits(r: &mut BitReader, start: usize, len: usize) -> NetResult<Vec<u8>> {
    let mut w = BitWriter::new();
    r.set_bit_position(start);
    let mut left = len;
    while left > 0 {
        let n = left.min(32) as u32;
        w.write_bits(r.read_bits(n)?, n);
        left -= n as usize;
    }
    Ok(w.finish())
}

impl CampaignChecks {
    /// Checks a part of a message: `len` bits from `start` on.
    pub fn part<T: Debug>(
        &mut self,
        name: &str,
        r: &mut BitReader,
        [start, len]: [usize; 2],
        read: impl FnOnce(&mut BitReader) -> NetResult<T>,
        write: impl FnOnce(&T, &mut BitWriter),
        show: impl FnOnce(&T) -> Option<String>,
    ) {
        let count = self.counts.entry(name.to_owned()).or_default();
        r.set_bit_position(start);
        let value = match read(r) {
            Ok(value) => value,
            Err(e) => {
                count[2] += 1;
                self.problems.push(format!("{name}: {e}"));
                return;
            }
        };
        let end = r.bit_position();
        // What pads to whole bytes does so in the message, not in the part.
        let mut w = BitWriter::new();
        w.write_bits(0, (start % 8) as u32);
        write(&value, &mut w);
        let written = w.len_bits() - start % 8;
        let again = bits(&mut BitReader::new(&w.finish()), start % 8, written);
        let sent = bits(r, start, len);
        // The last byte of a message is filled up.
        let rest = (start + len).saturating_sub(end);
        let to_the_end = end <= start + len && rest < 8 && len.abs_diff(written) < 8;
        let same = matches!((&sent, &again), (Ok(a), Ok(b)) if a == b);
        if same && to_the_end {
            count[0] += 1;
        } else {
            count[1] += 1;
            let at = match (&sent, &again) {
                (Ok(a), Ok(b)) => a.iter().zip(b).position(|(a, b)| a != b),
                _ => None,
            };
            self.problems.push(format!(
                "{name}: {len} bits, read {}, written {written}, other from byte {at:?}: {}",
                end - start,
                cut(&format!("{value:?}"))
            ));
        }
        if let Some(line) = show(&value) {
            let line = cut(&line);
            if self.last.get(name) != Some(&line) {
                self.lines.push(format!("{name}: {line}"));
                self.last.insert(name.to_owned(), line);
            }
        }
    }

    fn whole<T: Debug>(
        &mut self,
        name: &str,
        body: &[u8],
        read: impl FnOnce(&mut BitReader) -> NetResult<T>,
        write: impl FnOnce(&T, &mut BitWriter),
    ) {
        let all = [0, body.len() * 8];
        let mut r = BitReader::new(body);
        self.part(name, &mut r, all, read, write, |v| Some(format!("{v:?}")));
    }

    /// A message of a client, without its header.
    pub fn client(&mut self, header: ClientPacketHeader, body: &[u8]) {
        use ClientPacketHeader as H;
        let name = &format!("C2S {header:?}");
        match header {
            H::CampaignSetupInfo => {
                self.whole(name, body, CampaignSetup::read, CampaignSetup::write);
            }
            H::RequestBackupIndices => {
                self.whole(name, body, read_wire::<BackupRequest>, write_wire);
            }
            H::ServerCommand => self.whole(name, body, ServerCommand::read, ServerCommand::write),
            H::Crew => self.whole(name, body, read_wire::<CrewRequest>, write_wire),
            H::Medical => self.whole(name, body, ClinicRequest::read, ClinicRequest::write),
            H::TransferMoney => {
                self.whole(name, body, read_fields::<MoneyTransfer>, write_fields);
            }
            H::RewardDistribution => {
                self.whole(name, body, read_fields::<SalaryChange>, write_fields);
            }
            H::ReadyCheck => self.whole(name, body, read_wire::<ReadyCheckRequest>, write_wire),
            H::ReadyToSpawn => self.whole(name, body, read_wire::<SpawnChoice>, write_wire),
            H::Takeoverbot => self.whole(name, body, read_wire::<BotTakeover>, write_wire),
            H::ToggleReserveBench => {
                self.whole(name, body, read_wire::<ReserveToggle>, write_wire);
            }
            _ => {}
        }
    }

    /// A message of the server, without its header.
    pub fn server(&mut self, header: ServerPacketHeader, body: &[u8]) {
        use ServerPacketHeader as H;
        let name = &format!("S2C {header:?}");
        match header {
            H::CampaignSetupInfo => self.whole(name, body, SaveList::read, SaveList::write),
            H::SendBackupIndices => self.whole(name, body, BackupList::read, BackupList::write),
            H::Money => self.whole(name, body, read_fields::<WalletNews>, write_fields),
            H::Stores => self.whole(name, body, read_wire::<StoresMessage>, write_wire),
            H::StoreChangesRejected => {
                self.whole(name, body, read_wire::<StoreRejection>, write_wire);
            }
            H::Crew => self.whole(name, body, read_wire::<CrewState>, write_wire),
            H::Medical => {
                let write = |(news, reply): &(ClinicNews, _), w: &mut BitWriter| {
                    news.write(*reply, w);
                };
                self.whole(name, body, ClinicNews::read, write);
            }
            H::ReadyCheck => self.whole(name, body, read_wire::<ReadyCheckNews>, write_wire),
            H::Unlockrecipe => self.whole(name, body, read_wire::<RecipeUnlocked>, write_wire),
            _ => {}
        }
    }

    /// The report.
    pub fn report(&self, all: bool) -> String {
        let mut out = String::new();
        if self.counts.is_empty() {
            return out;
        }
        out.push_str("Campaign messages, written again: the same, other, unreadable\n");
        for (name, [same, other, broken]) in &self.counts {
            out.push_str(&format!("  {name:<28} {same}, {other}, {broken}\n"));
        }
        for problem in self.problems.iter().take(20) {
            out.push_str(&format!("  ! {problem}\n"));
        }
        if all {
            for line in &self.lines {
                out.push_str(&format!("  {line}\n"));
            }
        }
        out
    }
}

fn cut(text: &str) -> String {
    let mut out: String = text.chars().take(SHOWN).collect();
    if out.len() < text.len() {
        out.push('…');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_part_in_the_middle_is_compared_bit_for_bit() {
        let mut w = BitWriter::new();
        w.write_bits(0b101, 3);
        w.write_bits(0x5A5, 11);
        w.write_bits(1, 1);
        let bytes = w.finish();
        let mut checks = CampaignChecks::default();
        let read = |r: &mut BitReader| r.read_bits(11);
        let write = |v: &u64, w: &mut BitWriter| w.write_bits(*v, 11);
        let mut r = BitReader::new(&bytes);
        checks.part("good", &mut r, [3, 11], read, write, |_| None);
        let other = |v: &u64, w: &mut BitWriter| w.write_bits(*v ^ 1, 11);
        checks.part("bad", &mut r, [3, 11], read, other, |_| None);
        assert_eq!(checks.counts["good"], [1, 0, 0]);
        assert_eq!(checks.counts["bad"], [0, 1, 0]);
    }
}
