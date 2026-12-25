// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The server's filter against floods of chat.
//!
//! Rules: `docs/specs/net-ingame-framing.md`, "Spam filter".

use std::collections::VecDeque;

/// The messages that are compared.
const REMEMBERED: usize = 10;
/// How much is too much.
const LIMIT: f32 = 5.0;
/// What every message adds, whatever it says.
const PER_MESSAGE: f32 = 0.5;
/// Seconds of silence.
const SILENCE: f32 = 10.0;
/// How often somebody is silenced before they are thrown out.
const PATIENCE: u32 = 3;
/// How much orders and reports weigh: they come faster than talk.
pub const ORDERS: f32 = 0.25;

/// What becomes of a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// It is passed on.
    Pass,
    /// It is dropped, its sender silenced.
    Silence,
    /// The same, and the sender has just now crossed the line.
    Flood,
    /// Its sender has crossed the line too often.
    Out,
}

/// What a client has written lately.
#[derive(Debug, Clone, Default)]
pub struct ChatFilter {
    last: VecDeque<Vec<u16>>,
    speed: f32,
    silence: f32,
    floods: u32,
}

impl ChatFilter {
    /// Time goes by.
    pub fn pass(&mut self, dt: f32) {
        self.speed = (self.speed - dt).max(0.0);
        self.silence = (self.silence - dt).max(0.0);
    }

    /// Judges a message. `weight` is 1 for talk and [`ORDERS`] for orders; `exempt` senders may
    /// write what they like.
    pub fn judge(&mut self, text: &str, weight: f32, exempt: bool) -> Verdict {
        let text: Vec<u16> = text.encode_utf16().collect();
        self.last.push_back(text.clone());
        if self.last.len() > REMEMBERED {
            self.last.pop_front();
        }
        let count = self.last.len();
        // Matches original behaviour: the message is compared with itself as well, so that every
        // message weighs at least 1.
        let alike = |(i, other): (usize, &Vec<u16>)| {
            let near = 1.0 / (count - i) as f32;
            if text.is_empty() {
                return near;
            }
            let same = text.len() as f32 - distance(&text, other) as f32;
            (same / text.len() as f32 * near).max(0.0)
        };
        let similarity = self.last.iter().enumerate().map(alike).sum::<f32>() * weight;
        if similarity + self.speed > LIMIT && !exempt {
            self.floods += 1;
            if self.floods > PATIENCE {
                return Verdict::Out;
            }
            self.silence = SILENCE;
            return Verdict::Flood;
        }
        self.speed += similarity + PER_MESSAGE;
        if self.silence > 0.0 && !exempt {
            self.silence = SILENCE;
            return Verdict::Silence;
        }
        Verdict::Pass
    }
}

/// How many letters must be changed, added or removed to make `b` of `a`; 0 if one is empty.
fn distance(a: &[u16], b: &[u16]) -> usize {
    if a.is_empty() || b.is_empty() {
        return 0;
    }
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.iter().enumerate() {
        let mut corner = row[0];
        row[0] = i + 1;
        for (j, y) in b.iter().enumerate() {
            let replaced = corner + usize::from(x != y);
            corner = row[j + 1];
            row[j + 1] = replaced.min(corner + 1).min(row[j] + 1);
        }
    }
    row[b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn units(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    #[test]
    fn distances_between_words() {
        for (a, b, d) in [
            ("reactor", "reactor", 0),
            ("reactor", "tractor", 2),
            ("kitten", "sitting", 3),
            ("abc", "", 0),
        ] {
            assert_eq!(distance(&units(a), &units(b)), d, "{a} {b}");
            assert_eq!(distance(&units(b), &units(a)), d, "{b} {a}");
        }
    }

    #[test]
    fn talk_passes_and_floods_do_not() {
        let mut f = ChatFilter::default();
        for text in ["Where is the captain?", "In the gunnery", "ok"] {
            assert_eq!(f.judge(text, 1.0, false), Verdict::Pass, "{text}");
            f.pass(3.0);
        }
        let mut f = ChatFilter::default();
        // 1; 1 + 1/2; 1 + 1/2 + 1/3: with what each adds, the third is above 5.
        assert_eq!(f.judge("aaaa", 1.0, false), Verdict::Pass);
        assert_eq!(f.judge("aaaa", 1.0, false), Verdict::Pass);
        assert_eq!(f.judge("aaaa", 1.0, false), Verdict::Flood);
        // Whatever comes during the silence prolongs it.
        f.pass(6.0);
        assert_eq!(f.judge("sorry!", 1.0, false), Verdict::Silence);
        f.pass(6.0);
        assert_eq!(f.judge("I am back", 1.0, false), Verdict::Silence);
        f.pass(10.5);
        assert_eq!(f.judge("hello", 1.0, false), Verdict::Pass);
    }

    #[test]
    fn patience_ends_and_some_are_exempt() {
        let mut f = ChatFilter::default();
        let mut floods = 0;
        let out = (0..60).find(|_| match f.judge("x", 1.0, false) {
            Verdict::Flood => {
                floods += 1;
                false
            }
            v => v == Verdict::Out,
        });
        assert!(out.is_some());
        assert_eq!(floods, 3);
        let mut f = ChatFilter::default();
        assert!((0..60).all(|_| f.judge("x", 1.0, true) == Verdict::Pass));
        // Orders may come four times as fast.
        let mut f = ChatFilter::default();
        let passed = (0..20).take_while(|_| f.judge("", ORDERS, false) == Verdict::Pass);
        assert_eq!(passed.count(), 5);
    }
}
