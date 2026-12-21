// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The original's random number generators and seed hashes, reproduced
//! bit for bit: its Mersenne Twister, the seeded legacy .NET generator, the
//! string-to-seed hash and the `Rand` helpers' formulas.
//!
//! Rules: `docs/specs/random.md`. There is no global state: streams are
//! owned by whoever runs the simulation (`AGENTS.md` §3).

/// A generator the game's helpers can draw from.
pub trait GameRng {
    /// A double in [0, 1).
    fn next_double(&mut self) -> f64;
    /// `Next(max)`: an int below `max` (see each generator for edge cases).
    fn next_below(&mut self, max: i32) -> i32;
}

/// Why a seed cannot be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum SeedError {
    /// `int.MinValue` has no absolute value; the original throws here.
    #[error("seed {0} overflows (the original throws an overflow exception)")]
    Overflow(i32),
}

const N: usize = 624;
const M: usize = 397;
const MATRIX: u32 = 0x9908_B0DF;
const UPPER: u32 = 0x8000_0000;
const LOWER: u32 = 0x7FFF_FFFF;

/// The game's Mersenne Twister (§2): standard MT19937 state, refill and
/// tempering, seeded with `|seed|`, with its own output mapping (low 31
/// bits).
#[derive(Clone)]
pub struct MtRandom {
    state: [u32; N],
    index: usize,
}

impl std::fmt::Debug for MtRandom {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MtRandom")
            .field("index", &self.index)
            .finish_non_exhaustive()
    }
}

impl MtRandom {
    /// Seeds like the original: `|seed|`, `int.MinValue` is an error (§2.1).
    pub fn new(seed: i32) -> Result<Self, SeedError> {
        let abs = seed.checked_abs().ok_or(SeedError::Overflow(seed))?;
        Ok(Self::from_u32(abs as u32))
    }

    /// Standard `init_genrand` with a 32-bit seed.
    pub fn from_u32(seed: u32) -> Self {
        let mut state = [0u32; N];
        state[0] = seed;
        for i in 1..N {
            let prev = state[i - 1];
            state[i] = 1_812_433_253u32
                .wrapping_mul(prev ^ (prev >> 30))
                .wrapping_add(i as u32);
        }
        // The first draw refills the whole block.
        Self { state, index: N }
    }

    fn refill(&mut self) {
        for k in 0..N {
            let y = (self.state[k] & UPPER) | (self.state[(k + 1) % N] & LOWER);
            let mag = if y & 1 == 1 { MATRIX } else { 0 };
            self.state[k] = self.state[(k + M) % N] ^ (y >> 1) ^ mag;
        }
        self.index = 0;
    }

    /// One raw tempered 32-bit draw (`genrand_int32`, §2.3).
    pub fn raw(&mut self) -> u32 {
        if self.index >= N {
            self.refill();
        }
        let mut y = self.state[self.index];
        self.index += 1;
        y ^= y >> 11;
        y ^= (y << 7) & 0x9D2C_5680;
        y ^= (y << 15) & 0xEFC6_0000;
        y ^= y >> 18;
        y
    }

    fn masked(&mut self) -> i32 {
        (self.raw() & LOWER) as i32
    }

    /// `Next()`: the low 31 bits; a draw of 2^31 − 1 is replaced by one
    /// more masked draw without checking it again (§2.4).
    pub fn next_int(&mut self) -> i32 {
        let v = self.masked();
        if v == i32::MAX { self.masked() } else { v }
    }

    /// `Next(min, max)`: `min + Next(max − min)` with wrapping, never fails.
    pub fn next_range(&mut self, min: i32, max: i32) -> i32 {
        min.wrapping_add(self.next_below(max.wrapping_sub(min)))
    }
}

impl GameRng for MtRandom {
    /// Masked draw × 2^-31 (31-bit resolution, one draw).
    fn next_double(&mut self) -> f64 {
        f64::from(self.masked()) * (1.0 / 2_147_483_648.0)
    }

    /// `(int)(NextDouble() × max)`: truncation toward zero, also for 0 and
    /// negative `max` (a draw is always consumed).
    fn next_below(&mut self, max: i32) -> i32 {
        (self.next_double() * f64::from(max)) as i32
    }
}

const NET_MAX: i32 = i32::MAX;
const NET_SEED: i32 = 161_803_398;

/// The seeded .NET `System.Random` of .NET 8 (the legacy subtractive
/// generator, §5).
#[derive(Debug, Clone)]
pub struct NetRandom {
    a: [i32; 56],
    inext: usize,
    inextp: usize,
}

impl NetRandom {
    /// `new Random(seed)` (§5.2).
    pub fn new(seed: i32) -> Self {
        let sub = if seed == i32::MIN {
            NET_MAX
        } else {
            seed.wrapping_abs()
        };
        let mut a = [0i32; 56];
        let mut mj = NET_SEED.wrapping_sub(sub);
        a[55] = mj;
        let mut mk: i32 = 1;
        let mut ii = 0usize;
        for _ in 1..55 {
            ii += 21;
            if ii >= 55 {
                ii -= 55;
            }
            a[ii] = mk;
            mk = mj.wrapping_sub(mk);
            if mk < 0 {
                mk = mk.wrapping_add(NET_MAX);
            }
            mj = a[ii];
        }
        for _ in 1..5 {
            for i in 1..56 {
                let mut n = i + 30;
                if n >= 55 {
                    n -= 55;
                }
                a[i] = a[i].wrapping_sub(a[1 + n]);
                if a[i] < 0 {
                    a[i] = a[i].wrapping_add(NET_MAX);
                }
            }
        }
        Self {
            a,
            inext: 0,
            inextp: 21,
        }
    }

    /// One internal sample in [0, 2^31 − 2] (§5.3).
    pub fn next_int(&mut self) -> i32 {
        self.inext += 1;
        if self.inext >= 56 {
            self.inext = 1;
        }
        self.inextp += 1;
        if self.inextp >= 56 {
            self.inextp = 1;
        }
        let mut r = self.a[self.inext].wrapping_sub(self.a[self.inextp]);
        if r == NET_MAX {
            r -= 1;
        }
        if r < 0 {
            r = r.wrapping_add(NET_MAX);
        }
        self.a[self.inext] = r;
        r
    }

    fn sample(&mut self) -> f64 {
        f64::from(self.next_int()) * (1.0 / f64::from(NET_MAX))
    }

    /// `Next(min, max)` incl. the large-range path; `None` when the
    /// original throws (`min > max`).
    pub fn next_range(&mut self, min: i32, max: i32) -> Option<i32> {
        if min > max {
            return None;
        }
        let range = i64::from(max) - i64::from(min);
        if range <= i64::from(NET_MAX) {
            return Some((self.sample() * range as f64) as i32 + min);
        }
        let mut x = self.next_int();
        if self.next_int() % 2 == 0 {
            x = -x;
        }
        let d = (f64::from(x) + f64::from(NET_MAX - 1)) / (2.0 * f64::from(NET_MAX) - 1.0);
        Some(((d * range as f64) as i64 + i64::from(min)) as i32)
    }

    /// `NextSingle()`: rounded sample, rejecting 1.0f.
    pub fn next_single(&mut self) -> f32 {
        loop {
            let f = self.sample() as f32;
            if f < 1.0 {
                return f;
            }
        }
    }
}

impl GameRng for NetRandom {
    fn next_double(&mut self) -> f64 {
        self.sample()
    }

    /// `Next(max)`; the original throws for negative `max`, Abyssal returns 0
    /// without drawing (callers on .NET streams never pass negatives).
    fn next_below(&mut self, max: i32) -> i32 {
        if max < 0 {
            return 0;
        }
        (self.sample() * f64::from(max)) as i32
    }
}

/// `StringToInt` (§4.1): the seed hash of a string, over UTF-16 units.
pub fn string_to_int(s: &str) -> i32 {
    let units: Vec<u16> = s.encode_utf16().collect();
    let start = (5381i32 << 16).wrapping_add(5381);
    let (mut h1, mut h2) = (start, start);
    let mut i = 0;
    while i < units.len() {
        h1 = h1.wrapping_mul(33) ^ i32::from(units[i]);
        if i + 1 >= units.len() {
            break;
        }
        h2 = h2.wrapping_mul(33) ^ i32::from(units[i + 1]);
        i += 2;
    }
    h1.wrapping_add(h2.wrapping_mul(1_566_083_941))
}

/// `IdentifierToInt` (§4.2): `string_to_int` of the lowercased identifier.
pub fn identifier_to_int(id: &str) -> i32 {
    string_to_int(&id.to_lowercase())
}

/// `Rand.Range(float a, float b)`: computed in double, rounded once (§3.3).
pub fn range_f32(rng: &mut impl GameRng, a: f32, b: f32) -> f32 {
    (rng.next_double() * (f64::from(b) - f64::from(a)) + f64::from(a)) as f32
}

/// `Rand.Range(int a, int b)`: `Next(b − a) + a` with wrapping.
pub fn range_i32(rng: &mut impl GameRng, a: i32, b: i32) -> i32 {
    rng.next_below(b.wrapping_sub(a)).wrapping_add(a)
}

/// `Rand.Value()`.
pub fn value(rng: &mut impl GameRng) -> f32 {
    range_f32(rng, 0.0, 1.0)
}

/// `Rand.Vector(float length)`: single-precision cosine and sine of a float
/// angle (§3.3).
pub fn vector(rng: &mut impl GameRng, length: f32) -> [f32; 2] {
    let angle = range_f32(rng, 0.0, std::f32::consts::TAU);
    [angle.cos() * length, angle.sin() * length]
}

/// The game's Fisher–Yates shuffle, from the end (§3.4).
pub fn shuffle<T>(rng: &mut impl GameRng, list: &mut [T]) {
    for n in (1..list.len()).rev() {
        let k = rng.next_below(n as i32 + 1) as usize;
        list.swap(k.min(n), n);
    }
}

/// `Randomize` (§3.4): one `Value()` per element in source order, all drawn
/// before sorting; returns the source indices stably sorted by key.
pub fn randomize(rng: &mut impl GameRng, len: usize) -> Vec<usize> {
    let keys: Vec<f32> = (0..len).map(|_| value(rng)).collect();
    let mut order: Vec<usize> = (0..len).collect();
    // A stable sort; the keys are never NaN.
    order.sort_by(|a, b| keys[*a].total_cmp(&keys[*b]));
    order
}

/// `GetRandom` on an indexable list (§3.4): `None` without a draw for an
/// empty list, else `Range(0, len)` (one draw).
pub fn random_index(rng: &mut impl GameRng, len: usize) -> Option<usize> {
    if len == 0 {
        return None;
    }
    let n = i32::try_from(len).unwrap_or(i32::MAX);
    usize::try_from(range_i32(rng, 0, n)).ok()
}

/// `SelectWeightedRandom` (§3.5): index of the chosen entry, `None` for an
/// empty list (no draw).
pub fn weighted_index(rng: &mut impl GameRng, weights: &[f32]) -> Option<usize> {
    if weights.is_empty() {
        return None;
    }
    let total = weights.iter().map(|w| f64::from(*w)).sum::<f64>() as f32;
    let mut r = (rng.next_double() * f64::from(total)) as f32;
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

/// The synchronised streams (§3.1): server-and-client and, on clients, the
/// client-only stream. Reseeding replaces both generators.
#[derive(Debug, Clone)]
pub struct SyncedStreams {
    /// Server-and-client stream.
    pub synced: MtRandom,
    /// Client-only stream (clients only).
    pub client_only: Option<MtRandom>,
}

impl SyncedStreams {
    /// `SetSyncedSeed(seed)`.
    pub fn reseed(&mut self, seed: i32, client: bool) -> Result<(), SeedError> {
        self.synced = MtRandom::new(seed)?;
        self.client_only = if client {
            Some(MtRandom::new(seed)?)
        } else {
            None
        };
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn standard_mt19937_vectors() {
        let mut mt = MtRandom::from_u32(5489);
        let first: Vec<u32> = (0..5).map(|_| mt.raw()).collect();
        assert_eq!(
            first,
            vec![
                3_499_211_612,
                581_869_302,
                3_890_346_734,
                3_586_334_585,
                545_404_204
            ]
        );
        let mut mt = MtRandom::from_u32(5489);
        let mut last = 0;
        for _ in 0..10_000 {
            last = mt.raw();
        }
        assert_eq!(last, 4_123_659_995);
        assert_eq!(MtRandom::from_u32(1).raw(), 1_791_095_845);
        assert_eq!(MtRandom::from_u32(0).raw(), 2_357_136_044);
    }

    #[test]
    fn game_mapping_vectors() {
        let mut mt = MtRandom::new(0).unwrap();
        let next: Vec<i32> = (0..5).map(|_| mt.next_int()).collect();
        assert_eq!(
            next,
            vec![
                209_652_396,
                398_764_591,
                924_231_285,
                1_478_610_112,
                441_365_315
            ]
        );
        let mut mt = MtRandom::new(0).unwrap();
        assert_eq!(mt.next_double(), 0.097_627_004_608_511_92);
        let mut mt = MtRandom::new(1).unwrap();
        let v: Vec<i32> = (0..10).map(|_| mt.next_below(100)).collect();
        assert_eq!(v, vec![83, 99, 44, 86, 0, 25, 60, 99, 29, 47]);
        let mut mt = MtRandom::new(-1).unwrap();
        let v: Vec<i32> = (0..5).map(|_| mt.next_below(-100)).collect();
        assert_eq!(v, vec![-83, -99, -44, -86, 0]);
        let mut mt = MtRandom::new(1).unwrap();
        let v: Vec<i32> = (0..5).map(|_| mt.next_range(5, 2)).collect();
        assert_eq!(v, vec![3, 3, 4, 3, 5]);
        let mut mt = MtRandom::new(42).unwrap();
        let v: Vec<i32> = (0..10).map(|_| mt.next_range(10, 20)).collect();
        assert_eq!(v, vec![17, 15, 19, 13, 14, 15, 11, 11, 13, 18]);
        let mut mt = MtRandom::new(123).unwrap();
        let v: Vec<f32> = (0..5).map(|_| value(&mut mt)).collect();
        assert_eq!(
            v,
            vec![
                0.392_938_37,
                0.425_910_65,
                0.572_278_7,
                0.856_941_9,
                0.453_702_9
            ]
        );
        assert_eq!(
            MtRandom::new(i32::MIN).unwrap_err(),
            SeedError::Overflow(i32::MIN)
        );
    }

    #[test]
    fn net_legacy_vectors() {
        let take = |seed: i32| {
            let mut r = NetRandom::new(seed);
            (0..5).map(|_| r.next_int()).collect::<Vec<_>>()
        };
        assert_eq!(
            take(0),
            vec![
                1_559_595_546,
                1_755_192_844,
                1_649_316_166,
                1_198_642_031,
                442_452_829
            ]
        );
        assert_eq!(
            take(1),
            vec![
                534_011_718,
                237_820_880,
                1_002_897_798,
                1_657_007_234,
                1_412_011_072
            ]
        );
        assert_eq!(take(-1), take(1));
        assert_eq!(
            take(42),
            vec![
                1_434_747_710,
                302_596_119,
                269_548_474,
                1_122_627_734,
                361_709_742
            ]
        );
        assert_eq!(
            take(i32::MIN),
            vec![
                1_559_595_546,
                1_755_192_844,
                1_649_316_172,
                1_198_642_031,
                442_452_829
            ]
        );
        assert_eq!(take(i32::MIN), take(i32::MAX));
        assert_eq!(
            take(12_345),
            vec![
                143_337_951,
                150_666_398,
                1_663_795_458,
                1_097_663_221,
                1_712_597_933
            ]
        );
        assert_eq!(
            take(200_000_000),
            vec![
                1_211_330_785,
                720_131_416,
                1_854_436_260,
                1_450_088_889,
                341_714_073
            ]
        );
        let mut r = NetRandom::new(0);
        assert_eq!(r.next_double(), 0.726_243_269_967_959_8);
        let mut r = NetRandom::new(1);
        let v: Vec<i32> = (0..10).map(|_| r.next_below(100)).collect();
        assert_eq!(v, vec![24, 11, 46, 77, 65, 43, 35, 94, 10, 64]);
        let mut r = NetRandom::new(1);
        let v: Vec<i32> = (0..10).map(|_| r.next_range(10, 20).unwrap()).collect();
        assert_eq!(v, vec![12, 11, 14, 17, 16, 14, 13, 19, 11, 16]);
        let mut r = NetRandom::new(1);
        let v: Vec<i32> = (0..5)
            .map(|_| r.next_range(i32::MIN, i32::MAX).unwrap())
            .collect();
        assert_eq!(
            v,
            vec![
                -534_011_720,
                -1_002_897_800,
                1_412_011_071,
                760_389_091,
                217_468_052
            ]
        );
        let mut r = NetRandom::new(1);
        let v: Vec<f32> = (0..3).map(|_| r.next_single()).collect();
        assert_eq!(v, vec![0.248_668_58, 0.110_743_98, 0.467_010_68]);
    }

    #[test]
    fn string_hash_vectors() {
        for (s, h) in [
            ("", 757_602_046),
            ("a", -842_352_707),
            ("0", -842_352_754),
            ("ab", 938_310_215),
            ("abc", -320_589_142),
            ("Hello", 60_463_434),
            ("12345", -7_409_503),
            ("AbCd1234", -876_969_026),
            ("testseed", -391_484_675),
            ("1537834231", -1_190_856_661),
            ("Ölmeyen", -1_131_632_650),
        ] {
            assert_eq!(string_to_int(s), h, "{s:?}");
        }
        assert_eq!(identifier_to_int("ABC"), string_to_int("abc"));
    }

    #[test]
    fn helpers() {
        let mut mt = MtRandom::new(7).unwrap();
        let mut list = [1, 2, 3, 4, 5];
        shuffle(&mut mt, &mut list);
        let mut sorted = list;
        sorted.sort_unstable();
        assert_eq!(sorted, [1, 2, 3, 4, 5]);
        let mut mt = MtRandom::new(7).unwrap();
        assert_eq!(weighted_index(&mut mt, &[]), None);
        assert_eq!(weighted_index(&mut mt, &[0.0, 1.0, 0.0]), Some(1));
        let mut streams = SyncedStreams {
            synced: MtRandom::from_u32(0),
            client_only: None,
        };
        streams.reseed(5, true).unwrap();
        let a = streams.synced.next_int();
        let b = streams.client_only.as_mut().map(MtRandom::next_int);
        assert_eq!(Some(a), b);
    }
}
