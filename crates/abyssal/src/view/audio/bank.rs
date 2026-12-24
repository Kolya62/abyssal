// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Decoded sounds shared per file (decoded in the background; a sound still
//! decoding plays nothing) and the sounds-file world entries: tag lookup,
//! damage sound selection, the flow and splash lists.
//! Rules: `docs/specs/world-audio.md` §2.1–§2.4, §4.7 (still decoding),
//! §5.2 (one decode per file), §13 (splash).

use abyssal_core::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use abyssal_audio::SoundData;
use abyssal_content::sounds::WorldSound;
use crossbeam_channel::{Receiver, Sender};

/// A sounds-file world entry and its file.
#[derive(Debug, Clone)]
pub struct WorldEntry {
    /// The entry.
    pub sound: WorldSound,
    /// The resolved file.
    pub path: PathBuf,
}

type Decoded = (PathBuf, Result<SoundData, String>);

/// Decoded sounds that outlive a round: the next one needs nearly the same
/// ones, and decoding all of them keeps every core busy for a while.
#[derive(Debug, Clone, Default)]
pub struct KeptSounds(Arc<Mutex<HashMap<PathBuf, Arc<SoundData>>>>);

impl KeptSounds {
    /// Only the client thread asks, between rounds and when a sound is
    /// asked for the first time, so nobody ever waits here.
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<PathBuf, Arc<SoundData>>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Decoded sounds by file.
#[derive(Debug)]
pub struct Decoder {
    kept: KeptSounds,
    ready: HashMap<PathBuf, Arc<SoundData>>,
    pending: HashSet<PathBuf>,
    failed: HashSet<PathBuf>,
    tx: Sender<Decoded>,
    rx: Receiver<Decoded>,
}

impl Default for Decoder {
    fn default() -> Self {
        Self::with(KeptSounds::default())
    }
}

impl Decoder {
    /// A decoder that takes what earlier rounds decoded from `kept`.
    pub fn with(kept: KeptSounds) -> Self {
        let (tx, rx) = crossbeam_channel::unbounded();
        Self {
            kept,
            ready: HashMap::default(),
            pending: HashSet::default(),
            failed: HashSet::default(),
            tx,
            rx,
        }
    }

    /// The decoded sound, or `None` while it decodes (decoding starts on
    /// the first request) or when it cannot be decoded.
    pub fn get(&mut self, path: &Path) -> Option<Arc<SoundData>> {
        if let Some(s) = self.ready.get(path) {
            return Some(Arc::clone(s));
        }
        self.request(path);
        None
    }

    /// Starts decoding a file in the background unless known.
    pub fn request(&mut self, path: &Path) {
        if self.ready.contains_key(path)
            || self.pending.contains(path)
            || self.failed.contains(path)
        {
            return;
        }
        if let Some(data) = self.kept.lock().get(path) {
            self.ready.insert(path.to_path_buf(), Arc::clone(data));
            return;
        }
        self.pending.insert(path.to_path_buf());
        let tx = self.tx.clone();
        let path = path.to_path_buf();
        rayon::spawn(move || {
            // The path was resolved through the case-insensitive resolver.
            let result = std::fs::read(&path)
                .map_err(|e| e.to_string())
                .and_then(|bytes| abyssal_audio::decode_ogg(&bytes).map_err(|e| e.to_string()));
            let _ = tx.send((path, result));
        });
    }

    /// Takes finished decodes.
    pub fn poll(&mut self) {
        let waiting = !self.pending.is_empty();
        while let Ok((path, result)) = self.rx.try_recv() {
            self.pending.remove(&path);
            match result {
                Ok(data) => {
                    let data = Arc::new(data);
                    self.kept.lock().insert(path.clone(), Arc::clone(&data));
                    self.ready.insert(path, data);
                }
                Err(e) => {
                    tracing::error!("sound {}: {e}", path.display());
                    self.failed.insert(path);
                }
            }
        }
        if waiting && self.pending.is_empty() {
            let bytes: usize = self.ready.values().map(|s| size_of_val(&*s.samples)).sum();
            tracing::debug!(
                "{} sounds decoded, {:.0} MiB",
                self.ready.len(),
                bytes as f64 / (1024.0 * 1024.0)
            );
            // The files and what the decoder needed for them.
            crate::memory::workers_hand_back();
        }
    }

    /// Inserts a decoded sound (tests).
    #[cfg(test)]
    pub fn insert(&mut self, path: &Path, data: SoundData) {
        self.ready.insert(path.to_path_buf(), Arc::new(data));
    }
}

/// Sounds only an earlier round used are let go with the round after it.
impl Drop for Decoder {
    fn drop(&mut self) {
        self.kept
            .lock()
            .retain(|path, _| self.ready.contains_key(path));
    }
}

/// The sounds-file world entries by kind.
#[derive(Debug, Clone, Default)]
pub struct WorldSounds {
    entries: Vec<WorldEntry>,
    by_kind: HashMap<String, Vec<usize>>,
    flow: Vec<usize>,
    splash: Vec<usize>,
}

impl WorldSounds {
    /// Indexes the entries (given in package-then-document order).
    pub fn new(entries: Vec<WorldEntry>) -> Self {
        let mut by_kind: HashMap<String, Vec<usize>> = HashMap::default();
        for (i, e) in entries.iter().enumerate() {
            by_kind.entry(e.sound.kind.clone()).or_default().push(i);
        }
        let flow = by_kind.get("flow").cloned().unwrap_or_default();
        let splash = by_kind.get("splash").cloned().unwrap_or_default();
        Self {
            entries,
            by_kind,
            flow,
            splash,
        }
    }

    /// Every entry.
    pub fn entries(&self) -> &[WorldEntry] {
        &self.entries
    }

    /// A random entry of an element name (§2.1); `None` when there is none.
    pub fn tag(&self, tag: &str, rng: &mut fastrand::Rng) -> Option<&WorldEntry> {
        let list = self.by_kind.get(&tag.to_ascii_lowercase())?;
        if list.is_empty() {
            return None;
        }
        self.entries.get(list[rng.usize(..list.len())])
    }

    /// The first entry of an element name (single-prefab kinds such as the
    /// water ambience, §2.2; the active override is the only one kept).
    pub fn single(&self, kind: &str) -> Option<&WorldEntry> {
        self.by_kind
            .get(kind)
            .and_then(|l| l.first())
            .and_then(|&i| self.entries.get(i))
    }

    /// The flow entries by strength (§2.4).
    pub fn flow(&self) -> Vec<&WorldEntry> {
        self.flow
            .iter()
            .filter_map(|&i| self.entries.get(i))
            .collect()
    }

    /// Damage sound selection (§2.3). `tags` = the hit entity's tags (lower
    /// case); `None` = no tag set given.
    pub fn damage(
        &self,
        kind: &str,
        damage: f32,
        tags: Option<&[String]>,
        rng: &mut fastrand::Rng,
    ) -> Option<&WorldEntry> {
        let kind = kind.to_ascii_lowercase();
        let candidates: Vec<&WorldEntry> = self
            .by_kind
            .get("damagesound")
            .into_iter()
            .flatten()
            .filter_map(|&i| self.entries.get(i))
            .filter(|e| e.sound.damage_type == kind)
            .filter(|e| {
                e.sound.required_tag.is_empty()
                    || tags.is_some_and(|t| t.contains(&e.sound.required_tag))
            })
            .collect();
        if candidates.iter().all(|e| damage < e.sound.damage_range[0]) {
            return None;
        }
        // Matches original behaviour: ±10 jitter, clamped to 0…100.
        let jittered = (damage + rng.f32() * 20.0 - 10.0).clamp(0.0, 100.0);
        let fitting: Vec<&WorldEntry> = candidates
            .into_iter()
            .filter(|e| {
                let [lo, hi] = e.sound.damage_range;
                (lo == 0.0 && hi == 0.0) || (jittered >= lo && jittered <= hi)
            })
            .collect();
        if fitting.is_empty() {
            return None;
        }
        Some(fitting[rng.usize(..fitting.len())])
    }

    /// The splash entry for a strength (§13): index = clamp(trunc(strength
    /// + uniform(−2, 2)), 0, count − 1).
    pub fn splash(&self, strength: f32, rng: &mut fastrand::Rng) -> Option<&WorldEntry> {
        if self.splash.is_empty() {
            return None;
        }
        let raw = (strength + rng.f32() * 4.0 - 2.0).trunc();
        let index = if raw.is_finite() {
            (raw.max(0.0) as usize).min(self.splash.len() - 1)
        } else {
            0
        };
        self.entries.get(self.splash[index])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(kind: &str, file: &str) -> WorldEntry {
        WorldEntry {
            sound: WorldSound {
                identifier: file.to_owned(),
                kind: kind.to_owned(),
                file: file.to_owned(),
                volume: 1.0,
                range: 1000.0,
                voice_pool: false,
                damage_type: "none".to_owned(),
                damage_range: [0.0, 0.0],
                required_tag: String::new(),
                ignore_muffling: false,
            },
            path: PathBuf::from(file),
        }
    }

    fn damage(file: &str, range: [f32; 2], tag: &str) -> WorldEntry {
        let mut e = entry("damagesound", file);
        e.sound.damage_type = "structureblunt".to_owned();
        e.sound.damage_range = range;
        e.sound.required_tag = tag.to_owned();
        e
    }

    /// The vanilla `StructureBlunt` entries (world-audio.md §2.6.2).
    fn blunt() -> WorldSounds {
        let mut list = Vec::new();
        for (i, r) in [
            [3.0, 30.0],
            [10.0, 50.0],
            [25.0, 70.0],
            [25.0, 70.0],
            [40.0, 80.0],
            [40.0, 100.0],
            [60.0, 1000.0],
        ]
        .iter()
        .enumerate()
        {
            list.push(damage(&format!("plain{i}"), *r, ""));
        }
        for (i, r) in [[0.0, 10.0], [5.0, 15.0], [10.0, 50.0], [10.0, 100.0]]
            .iter()
            .enumerate()
        {
            list.push(damage(&format!("glass{i}"), *r, "glass"));
        }
        WorldSounds::new(list)
    }

    #[test]
    fn worked_example_3_damage_selection() {
        let set = blunt();
        let mut rng = fastrand::Rng::with_seed(7);
        for _ in 0..200 {
            let e = set.damage("StructureBlunt", 45.0, None, &mut rng).unwrap();
            assert!(e.sound.file.starts_with("plain"));
            let [lo, hi] = e.sound.damage_range;
            assert!(lo <= 55.0 && hi >= 35.0, "{lo}–{hi}");
        }
        // Below every plain minimum (3): silence.
        assert!(set.damage("structureblunt", 2.0, None, &mut rng).is_none());
        // A glass wall: the glass impacts qualify.
        let glass = ["glass".to_owned()];
        let mut seen = HashSet::default();
        for _ in 0..500 {
            if let Some(e) = set.damage("StructureBlunt", 2.0, Some(&glass), &mut rng) {
                seen.insert(e.sound.file.clone());
            }
        }
        assert!(seen.contains("glass0"));
        // Plain entries whose range D' ∈ [0, 12] reaches qualify as well.
        assert!(
            seen.iter()
                .all(|f| f.starts_with("glass") || f == "plain0" || f == "plain1")
        );
        // Unknown types: nothing.
        assert!(set.damage("Gore", 50.0, None, &mut rng).is_none());
        // Far above 100: only ranges reaching 100.
        for _ in 0..100 {
            let e = set
                .damage("StructureBlunt", 1000.0, None, &mut rng)
                .unwrap();
            assert!(e.sound.damage_range[1] >= 100.0);
        }
    }

    #[test]
    fn entries_without_range_take_any_damage() {
        let mut e = damage("metal", [0.0, 0.0], "");
        e.sound.damage_type = "metalimpact".to_owned();
        let set = WorldSounds::new(vec![e]);
        let mut rng = fastrand::Rng::with_seed(1);
        assert!(set.damage("MetalImpact", 0.0, None, &mut rng).is_some());
    }

    #[test]
    fn splash_index_and_tags() {
        let list: Vec<WorldEntry> = (0..10).map(|i| entry("splash", &format!("s{i}"))).collect();
        let mut set_list = list;
        set_list.push(entry("ambient", "a0"));
        set_list.push(entry("ambient", "a1"));
        let set = WorldSounds::new(set_list);
        let mut rng = fastrand::Rng::with_seed(3);
        for _ in 0..100 {
            let e = set.splash(-8.0, &mut rng).unwrap();
            assert_eq!(e.sound.file, "s0");
            let e = set.splash(100.0, &mut rng).unwrap();
            assert_eq!(e.sound.file, "s9");
            let i: usize = set.splash(5.0, &mut rng).unwrap().sound.file[1..]
                .parse()
                .unwrap();
            assert!((3..=6).contains(&i));
        }
        assert!(set.tag("AMBIENT", &mut rng).is_some());
        assert!(set.tag("hull", &mut rng).is_none());
    }
}

#[cfg(test)]
mod kept_tests {
    use super::*;

    #[test]
    fn a_round_takes_over_what_the_last_one_decoded() {
        let data = || SoundData {
            channels: 1,
            rate: 8000,
            samples: vec![0; 4],
        };
        let (shared, old) = (Path::new("shared.ogg"), Path::new("old.ogg"));
        let kept = KeptSounds::default();
        let mut first = Decoder::with(kept.clone());
        for path in [shared, old] {
            first
                .tx
                .send((path.to_path_buf(), Ok(data())))
                .expect("open");
        }
        first.poll();
        drop(first);
        let mut second = Decoder::with(kept.clone());
        second.request(shared);
        assert!(second.pending.is_empty(), "nothing to decode");
        assert!(second.get(shared).is_some());
        drop(second);
        let mut third = Decoder::with(kept);
        third.request(old);
        assert!(third.get(old).is_none(), "the second round did not need it");
    }
}
