// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The synced random stream as level generation uses it: the `Rand`
//! helpers on the server-and-client generator, the `Reset` reseed with the
//! level seed's hash, the equality check values, and an optional draw trace
//! for draw-order tests.
//!
//! Rules: `docs/specs/level-generation.md` §1 (notation), §3.2 (check
//! values); `docs/specs/random.md` §3.3–§3.5, §6.1.

use abyssal_core::random::{GameRng, SeedError, SyncedStreams, string_to_int};

/// The 19 equality check values (§3.2), in pipeline order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum CheckStage {
    /// The parameter set's numeric id as a signed int (set directly).
    LevelGenParams,
    /// `W XOR (H << 16)` (set directly).
    Size,
    /// After the start reset.
    GenStart,
    /// Right after the positions, before the main path nodes.
    TunnelGen1,
    /// After the sea floor positions.
    TunnelGen2,
    /// After the abyss area.
    AbyssGen,
    /// After the caves.
    CaveGen,
    /// After the Voronoi sites.
    VoronoiGen,
    /// After carving, waypoints and islands.
    VoronoiGen2,
    /// After cave connections and destructible cave walls.
    VoronoiGen3,
    /// After the ruins.
    Ruins,
    /// After the floating ice chunks.
    FloatingIce,
    /// After the wall bodies.
    LevelBodies,
    /// After the ice spires.
    IceSpires,
    /// After outposts and obstruction.
    Outposts,
    /// After wrecks and the beacon station.
    TopAndBottom,
    /// After the level objects.
    PlaceLevelObjects,
    /// After the level resources.
    GenerateItems,
    /// At the end.
    Finish,
}

impl CheckStage {
    /// All stages in pipeline order.
    pub const ALL: [CheckStage; 19] = [
        Self::LevelGenParams,
        Self::Size,
        Self::GenStart,
        Self::TunnelGen1,
        Self::TunnelGen2,
        Self::AbyssGen,
        Self::CaveGen,
        Self::VoronoiGen,
        Self::VoronoiGen2,
        Self::VoronoiGen3,
        Self::Ruins,
        Self::FloatingIce,
        Self::LevelBodies,
        Self::IceSpires,
        Self::Outposts,
        Self::TopAndBottom,
        Self::PlaceLevelObjects,
        Self::GenerateItems,
        Self::Finish,
    ];
}

/// The check values; all zero until set.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CheckValues {
    values: [i32; 19],
}

impl CheckValues {
    /// The value of a stage.
    pub fn get(&self, stage: CheckStage) -> i32 {
        self.values[stage as usize]
    }

    /// Sets the value of a stage.
    pub fn set(&mut self, stage: CheckStage, value: i32) {
        self.values[stage as usize] = value;
    }
}

/// The trace entry that marks a reseed (not a draw).
pub const RESEED_MARK: &str = "<reseed>";

/// One traced draw: the generation stage and what it was for (or
/// [`RESEED_MARK`] for a reseed).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Draw {
    /// The tag the caller gave (`"stage.purpose"`).
    pub tag: &'static str,
}

/// The server-and-client stream with the level seed (§1 `Reset`).
///
/// Every draw takes a tag so that tests can check draw counts and order
/// per stage (the trace is off unless enabled).
pub struct LevelRng<'a> {
    streams: &'a mut SyncedStreams,
    client: bool,
    seed_hash: i32,
    /// Raw draws since construction.
    pub draws: u64,
    trace: Option<Vec<Draw>>,
}

impl std::fmt::Debug for LevelRng<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LevelRng")
            .field("seed_hash", &self.seed_hash)
            .field("draws", &self.draws)
            .finish_non_exhaustive()
    }
}

impl<'a> LevelRng<'a> {
    /// Wraps the session's streams for a level whose seed text is `seed`.
    /// `client` says whether the client-only stream exists (it is reseeded
    /// too, `random.md` §3.1).
    pub fn new(streams: &'a mut SyncedStreams, seed: &str, client: bool) -> Self {
        Self {
            streams,
            client,
            seed_hash: string_to_int(seed),
            draws: 0,
            trace: None,
        }
    }

    /// Starts recording every draw.
    pub fn enable_trace(&mut self) {
        self.trace = Some(Vec::new());
    }

    /// The recorded draws (empty unless enabled).
    pub fn trace(&self) -> &[Draw] {
        self.trace.as_deref().unwrap_or(&[])
    }

    /// Takes the recorded draws.
    pub fn take_trace(&mut self) -> Vec<Draw> {
        self.trace.take().unwrap_or_default()
    }

    /// Uses another seed text for later resets (the hash is cached per
    /// seed text in the original; computing it again gives the same value).
    pub fn set_seed(&mut self, seed: &str) {
        self.seed_hash = string_to_int(seed);
    }

    /// `SH(level seed)`.
    pub fn seed_hash(&self) -> i32 {
        self.seed_hash
    }

    /// `Reset`: reseed both synced streams with `SH(level seed)`.
    pub fn reset(&mut self) -> Result<(), SeedError> {
        self.reseed(self.seed_hash)
    }

    /// Reseeds both synced streams with an explicit seed (ruins use
    /// `SH(seed) + i`).
    pub fn reseed(&mut self, seed: i32) -> Result<(), SeedError> {
        if let Some(t) = &mut self.trace {
            t.push(Draw { tag: RESEED_MARK });
        }
        self.streams.reseed(seed, self.client)
    }

    fn double(&mut self, tag: &'static str) -> f64 {
        self.draws += 1;
        if let Some(t) = &mut self.trace {
            t.push(Draw { tag });
        }
        self.streams.synced.next_double()
    }

    /// `Int(n)`: trunc(u·n); a draw even for n = 0 or 1.
    pub fn int(&mut self, n: i32, tag: &'static str) -> i32 {
        (self.double(tag) * f64::from(n)) as i32
    }

    /// `Range(int a, int b)`: b excluded for a < b.
    pub fn range_i(&mut self, a: i32, b: i32, tag: &'static str) -> i32 {
        self.int(b.wrapping_sub(a), tag).wrapping_add(a)
    }

    /// `Range(float a, float b)`: double arithmetic, one float rounding.
    pub fn range_f(&mut self, a: f32, b: f32, tag: &'static str) -> f32 {
        (self.double(tag) * (f64::from(b) - f64::from(a)) + f64::from(a)) as f32
    }

    /// `GetRandom` on a list: `None` without a draw when empty.
    pub fn pick(&mut self, len: usize, tag: &'static str) -> Option<usize> {
        if len == 0 {
            return None;
        }
        let n = i32::try_from(len).unwrap_or(i32::MAX);
        usize::try_from(self.range_i(0, n, tag)).ok()
    }

    /// Weighted selection (`random.md` §3.5) over weights already in their
    /// final order: `None` without a draw for an empty list.
    pub fn weighted(&mut self, weights: &[f32], tag: &'static str) -> Option<usize> {
        if weights.is_empty() {
            return None;
        }
        let total = weights.iter().map(|w| f64::from(*w)).sum::<f64>() as f32;
        let mut r = (self.double(tag) * f64::from(total)) as f32;
        let mut last_positive = None;
        for (i, w) in weights.iter().enumerate() {
            if *w > 0.0 {
                last_positive = Some(i);
            }
            if r <= *w {
                return Some(i);
            }
            r -= *w;
        }
        last_positive
    }

    /// `Check(stage)`: one `Int(int.MaxValue)` draw.
    pub fn check(&mut self, checks: &mut CheckValues, stage: CheckStage) {
        let v = self.int(i32::MAX, "check");
        checks.set(stage, v);
    }
}

/// A plain generator view of the stream for code that takes [`GameRng`].
impl GameRng for LevelRng<'_> {
    fn next_double(&mut self) -> f64 {
        self.double("raw")
    }

    fn next_below(&mut self, max: i32) -> i32 {
        self.int(max, "raw")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use abyssal_core::random::MtRandom;

    fn streams() -> SyncedStreams {
        SyncedStreams {
            synced: MtRandom::from_u32(0),
            client_only: None,
        }
    }

    #[test]
    fn helpers_match_the_core_formulas() {
        let mut s = streams();
        let mut rng = LevelRng::new(&mut s, "a", false);
        rng.reset().unwrap();
        let a: Vec<i32> = (0..5).map(|_| rng.range_i(10, 20, "t")).collect();
        let mut mt = MtRandom::new(string_to_int("a")).unwrap();
        let b: Vec<i32> = (0..5)
            .map(|_| abyssal_core::random::range_i32(&mut mt, 10, 20))
            .collect();
        assert_eq!(a, b);
        assert_eq!(rng.draws, 5);
    }

    #[test]
    fn check_draws_int_max() {
        let mut s = streams();
        let mut rng = LevelRng::new(&mut s, "testseed", false);
        rng.reset().unwrap();
        let mut checks = CheckValues::default();
        rng.check(&mut checks, CheckStage::GenStart);
        let mut mt = MtRandom::new(string_to_int("testseed")).unwrap();
        let expected = (mt.next_double() * f64::from(i32::MAX)) as i32;
        assert_eq!(checks.get(CheckStage::GenStart), expected);
        assert_eq!(checks.get(CheckStage::Finish), 0);
    }

    #[test]
    fn weighted_and_pick_skip_draws_when_empty() {
        let mut s = streams();
        let mut rng = LevelRng::new(&mut s, "x", false);
        assert_eq!(rng.pick(0, "t"), None);
        assert_eq!(rng.weighted(&[], "t"), None);
        assert_eq!(rng.draws, 0);
        // All-zero weights: r = 0 ≤ 0 picks the first.
        assert_eq!(rng.weighted(&[0.0, 0.0], "t"), Some(0));
        assert_eq!(rng.draws, 1);
    }
}
