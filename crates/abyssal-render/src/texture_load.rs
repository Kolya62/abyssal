// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Loading texture files: decode, BC7 compression through an on-disk cache,
//! upload.
//!
//! Design: `docs/adr/0023-texture-pipeline.md`. With compression on (the
//! `compresstextures` setting) and a GPU that samples BC formats, a texture
//! whose sides are multiples of 4 is uploaded as BC7 when Abyssal's cache
//! holds its encoded blocks. A cache miss uploads RGBA8 this time and queues
//! the file for the background encoder, so the next load finds it; encoding
//! never delays a frame. Everything else (compression off, no BC support,
//! other sizes, unreadable cache entries) is the RGBA8 path, texel for texel
//! what the file decodes to. Both paths keep straight alpha: the shaders
//! premultiply after sampling.

use abyssal_core::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock, mpsc};

use md5::{Digest, Md5};

use crate::{GpuContext, Texture, TextureKind};

/// Identifies the encoder, its version and settings. Part of every cache
/// key: changing any of them must change this text, so old entries are
/// never read again. The encoder dependency is pinned (`=0.2.4`) to keep
/// it true.
pub const BC7_ENCODER: &str = "texture-compressor 0.2.4; BC7; Balanced; straight alpha; file v1";

/// First bytes of a cache file.
const MAGIC: &[u8; 8] = b"ABYBC7\0\x01";

/// Bytes of one BC7 block (4×4 texels).
const BLOCK_BYTES: usize = 16;

/// The cache's size cap: past it the least recently used entries go
/// (about the whole vanilla content encoded, with room for mods).
pub const CACHE_CAP_BYTES: u64 = 1 << 30;

/// Errors while loading a texture file.
#[derive(Debug, thiserror::Error)]
pub enum TextureLoadError {
    /// The file could not be read.
    #[error("{0}")]
    Io(#[from] std::io::Error),
    /// The file is not a supported image.
    #[error("{0}")]
    Decode(#[from] image::ImageError),
}

/// Texels ready for upload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Texels {
    /// Row-major RGBA8, straight alpha.
    Rgba8 {
        /// Width in pixels.
        width: u32,
        /// Height in pixels.
        height: u32,
        /// `width × height × 4` bytes, then the smaller levels.
        data: Vec<u8>,
        /// Levels in `data` (1: the full size only).
        levels: u32,
    },
    /// Row-major BC7 blocks, straight alpha; both sides are multiples of 4.
    Bc7 {
        /// Width in pixels.
        width: u32,
        /// Height in pixels.
        height: u32,
        /// `width × height` bytes (16 per 4×4 block), then the smaller
        /// levels, each in whole blocks.
        blocks: Vec<u8>,
        /// Levels in `blocks` (1: the full size only).
        levels: u32,
    },
}

impl Texels {
    /// Width and height in pixels.
    pub fn size(&self) -> (u32, u32) {
        match self {
            Self::Rgba8 { width, height, .. } | Self::Bc7 { width, height, .. } => {
                (*width, *height)
            }
        }
    }

    /// The texel bytes.
    pub fn bytes(&self) -> &[u8] {
        match self {
            Self::Rgba8 { data, .. } => data,
            Self::Bc7 { blocks, .. } => blocks,
        }
    }

    /// How many levels there are; more than one with mipmaps.
    pub fn levels(&self) -> u32 {
        match self {
            Self::Rgba8 { levels, .. } | Self::Bc7 { levels, .. } => *levels,
        }
    }

    /// True for BC7 blocks.
    pub fn is_bc7(&self) -> bool {
        matches!(self, Self::Bc7 { .. })
    }
}

/// How texture files become textures. Cheap to clone; clones share the
/// cache and its encoder thread.
#[derive(Debug, Clone, Default)]
pub struct TextureLoader {
    /// Compression wanted (setting) and possible (GPU).
    compress: bool,
    /// Smaller levels are made too (`docs/adr/0026-anti-aliasing-and-mipmaps.md`).
    mipmaps: bool,
    cache: Option<Arc<Bc7Cache>>,
}

impl TextureLoader {
    /// The same loader with mipmaps on or off.
    #[must_use]
    pub fn with_mipmaps(mut self, mipmaps: bool) -> Self {
        self.mipmaps = mipmaps;
        self
    }

    /// A loader that never compresses.
    pub fn uncompressed() -> Self {
        Self::default()
    }

    /// A loader for `gpu`: `compress` is the setting, `cache_dir` Abyssal's
    /// texture cache folder (`None`: no cache, so no compression). Without
    /// BC support in the GPU the loader falls back to RGBA8.
    pub fn new(gpu: &GpuContext, compress: bool, cache_dir: Option<PathBuf>) -> Self {
        Self::with_support(compress, gpu.supports_bc(), cache_dir)
    }

    /// As [`Self::new`] with the GPU's BC support given.
    pub fn with_support(compress: bool, bc_supported: bool, cache_dir: Option<PathBuf>) -> Self {
        if compress && !bc_supported {
            tracing::info!("the GPU has no BC texture formats: textures stay uncompressed");
        }
        let compress = compress && bc_supported && cache_dir.is_some();
        let cache = cache_dir
            .filter(|_| compress)
            .map(|dir| Arc::new(Bc7Cache::new(dir)));
        if let Some(cache) = &cache {
            cache.start_sweep(CACHE_CAP_BYTES);
        }
        Self {
            compress,
            mipmaps: false,
            cache,
        }
    }

    /// The same loader with compression switched (textures loaded later
    /// follow it; loaded ones stay as they are, like the original).
    pub fn set_compress(&mut self, compress: bool, gpu: &GpuContext, cache_dir: Option<PathBuf>) {
        if compress != self.compress {
            *self = Self::new(gpu, compress, cache_dir).with_mipmaps(self.mipmaps);
        }
    }

    /// True when textures may be loaded as BC7.
    pub fn compresses(&self) -> bool {
        self.compress
    }

    /// Reads and decodes `path` (any thread).
    pub fn read(&self, path: &Path) -> Result<Texels, TextureLoadError> {
        let bytes = std::fs::read(path)?;
        let key = self
            .cache
            .as_ref()
            .map(|_| Bc7Cache::key_of(&bytes, self.mipmaps));
        if let (Some(cache), Some(key)) = (&self.cache, &key)
            && let Some(texels) = cache.get(key)
        {
            return Ok(texels);
        }
        // Compressed without mipmaps until the encoder has made them: the
        // uncompressed levels take five times the graphics memory.
        if self.mipmaps
            && let (Some(cache), Some(key)) = (&self.cache, &key)
            && let Some(texels) = cache.get(&Bc7Cache::key(&bytes))
        {
            cache.request(key.clone(), path.to_path_buf(), true);
            return Ok(texels);
        }
        let image = image::load_from_memory(&bytes)?.into_rgba8();
        let (width, height) = image.dimensions();
        if let (Some(cache), Some(key)) = (&self.cache, key)
            && bc7_size_ok(width, height)
        {
            cache.request(key, path.to_path_buf(), self.mipmaps);
        }
        let mut data = image.into_raw();
        let mut levels = 1;
        if self.mipmaps {
            for level in crate::mips::smaller(width, height, &data) {
                data.extend_from_slice(&level);
                levels += 1;
            }
        }
        Ok(Texels::Rgba8 {
            width,
            height,
            data,
            levels,
        })
    }

    /// The texture of `path`, when it is on the card already as this loader
    /// would load it.
    pub fn find(&self, gpu: &GpuContext, path: &Path) -> Option<Texture> {
        let kind = TextureKind {
            bc7: self.compress,
            mipmaps: self.mipmaps,
        };
        gpu.textures.find(path, kind)
    }

    /// Uploads what [`Self::read`] read from `path`, for others to find.
    pub fn upload(gpu: &GpuContext, path: &Path, texels: &Texels) -> Texture {
        let texture = Texture::from_texels(gpu, texels, &path.display().to_string());
        gpu.textures.share(path, texture)
    }

    /// Reads, decodes and uploads `path`.
    pub fn load(&self, gpu: &GpuContext, path: &Path) -> Result<Texture, TextureLoadError> {
        if let Some(texture) = self.find(gpu, path) {
            return Ok(texture);
        }
        let _hitch = tracing::trace_span!(target: "abyssal::hitch", "texture_load").entered();
        let texels = self.read(path)?;
        Ok(Self::upload(gpu, path, &texels))
    }

    /// The shared cache, if compression is on.
    pub fn cache(&self) -> Option<&Arc<Bc7Cache>> {
        self.cache.as_ref()
    }
}

/// BC7 needs whole 4×4 blocks; other sizes stay RGBA8 (as the original
/// leaves textures uncompressed whose sides are not multiples of 4).
pub fn bc7_size_ok(width: u32, height: u32) -> bool {
    width > 0 && height > 0 && width.is_multiple_of(4) && height.is_multiple_of(4)
}

/// Part of the cache key of entries with mipmaps: changes when the way they
/// are made does.
const MIPMAPS: &[u8] = b"; mipmaps v1";

/// Bytes of the BC7 blocks of a level.
pub(crate) fn level_blocks((width, height): (u32, u32)) -> usize {
    width.div_ceil(4) as usize * height.div_ceil(4) as usize * BLOCK_BYTES
}

/// Encodes straight-alpha RGBA8 texels as BC7 blocks. `None` for sizes
/// that are not whole blocks.
pub fn encode_bc7(width: u32, height: u32, rgba: &[u8]) -> Option<Vec<u8>> {
    encode_bc7_in(None, width, height, rgba)
}

/// As [`encode_bc7`], spreading block rows over `pool` when given (the
/// bytes are the same either way).
fn encode_bc7_in(
    pool: Option<&rayon::ThreadPool>,
    width: u32,
    height: u32,
    rgba: &[u8],
) -> Option<Vec<u8>> {
    use texture_compressor::{Effort, Format, ImageView, Settings, encode, encode_parallel};
    if !bc7_size_ok(width, height) {
        return None;
    }
    let view = ImageView::rgba8(rgba, width, height, width as usize * 4).ok()?;
    let settings = Settings::new(Format::Bc7, Effort::Balanced);
    match pool {
        Some(pool) => pool.install(|| encode_parallel(view, &settings)).ok(),
        None => encode(view, &settings).ok(),
    }
}

/// Threads of the encoder's own pool: encoding is one-off work in the
/// background and must leave the cores to the game.
const ENCODER_THREADS: usize = 2;

/// A background encode request.
struct EncodeJob {
    key: String,
    path: PathBuf,
    mipmaps: bool,
}

/// Abyssal's BC7 cache: one file per texture content, named by the hash
/// of the file's bytes and [`BC7_ENCODER`], under `dir`. Never inside the
/// game install.
#[derive(Debug)]
pub struct Bc7Cache {
    dir: PathBuf,
    /// The encoder thread's queue, started on the first miss.
    queue: OnceLock<Option<mpsc::Sender<EncodeJob>>>,
    /// The encoder thread's own pool (`None`: encode on the calling thread).
    pool: Option<rayon::ThreadPool>,
}

impl std::fmt::Debug for EncodeJob {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EncodeJob").field("key", &self.key).finish()
    }
}

impl Bc7Cache {
    /// A cache in `dir` (created when the first entry is written).
    pub fn new(dir: PathBuf) -> Self {
        Self {
            dir,
            queue: OnceLock::new(),
            pool: None,
        }
    }

    /// The cache key of a file with these bytes, without mipmaps.
    pub fn key(file: &[u8]) -> String {
        Self::key_of(file, false)
    }

    /// The cache key of a file with these bytes.
    pub fn key_of(file: &[u8], mipmaps: bool) -> String {
        let mut hash = Md5::new();
        hash.update(BC7_ENCODER.as_bytes());
        if mipmaps {
            hash.update(MIPMAPS);
        }
        hash.update([0]);
        hash.update(file);
        hash.finalize()
            .iter()
            .fold(String::with_capacity(32), |mut s, b| {
                use std::fmt::Write as _;
                let _ = write!(s, "{b:02x}");
                s
            })
    }

    fn path(&self, key: &str) -> PathBuf {
        self.dir
            .join(&key[..2.min(key.len())])
            .join(format!("{key}.bc7"))
    }

    /// The cached blocks for `key`; `None` when missing or unreadable. A
    /// hit marks the entry as used now (the size cap drops the least
    /// recently used entries first).
    pub fn get(&self, key: &str) -> Option<Texels> {
        let path = self.path(key);
        let bytes = std::fs::read(&path).ok()?;
        let _ = std::fs::File::options()
            .write(true)
            .open(&path)
            .and_then(|f| f.set_modified(std::time::SystemTime::now()));
        let (header, blocks) = bytes.split_at_checked(16)?;
        if &header[..8] != MAGIC {
            return None;
        }
        let width = u32::from_le_bytes(header[8..12].try_into().ok()?);
        let height = u32::from_le_bytes(header[12..16].try_into().ok()?);
        if !bc7_size_ok(width, height) {
            return None;
        }
        let sizes = crate::mips::sizes(width, height);
        let one = level_blocks(sizes[0]);
        let all: usize = sizes.iter().map(|&s| level_blocks(s)).sum();
        let levels = match blocks.len() {
            n if n == one => 1,
            n if n == all => sizes.len() as u32,
            _ => return None,
        };
        Some(Texels::Bc7 {
            width,
            height,
            blocks: blocks.to_vec(),
            levels,
        })
    }

    /// Stores blocks for `key` (written to a temporary file, then renamed,
    /// so a reader never sees half an entry).
    pub fn put(&self, key: &str, width: u32, height: u32, blocks: &[u8]) -> std::io::Result<()> {
        let path = self.path(key);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut bytes = Vec::with_capacity(16 + blocks.len());
        bytes.extend_from_slice(MAGIC);
        bytes.extend_from_slice(&width.to_le_bytes());
        bytes.extend_from_slice(&height.to_le_bytes());
        bytes.extend_from_slice(blocks);
        // Two threads can make the same entry at the same time.
        let thread = format!("{:?}", std::thread::current().id());
        let thread: String = thread.chars().filter(char::is_ascii_digit).collect();
        let temp = path.with_extension(format!("tmp{}-{thread}", std::process::id()));
        std::fs::write(&temp, &bytes)?;
        std::fs::rename(&temp, &path)
    }

    /// Encodes `path` into the cache now unless an entry exists. The key is
    /// recomputed from the file as it is now, so a file that changed since
    /// it was queued is stored under its new content.
    pub fn encode_file(&self, path: &Path) -> Result<(), TextureLoadError> {
        self.encode_file_with(path, false)
    }

    /// As [`Self::encode_file`], with the smaller levels when `mipmaps`.
    pub fn encode_file_with(&self, path: &Path, mipmaps: bool) -> Result<(), TextureLoadError> {
        let bytes = std::fs::read(path)?;
        let key = Self::key_of(&bytes, mipmaps);
        if self.path(&key).is_file() {
            return Ok(());
        }
        let image = image::load_from_memory(&bytes)?.into_rgba8();
        let (width, height) = image.dimensions();
        let pool = self.pool.as_ref();
        let Some(mut blocks) = encode_bc7_in(pool, width, height, image.as_raw()) else {
            return Ok(());
        };
        if mipmaps {
            let sizes = crate::mips::sizes(width, height);
            let levels = crate::mips::smaller(width, height, image.as_raw());
            for (&(w, h), level) in sizes[1..].iter().zip(&levels) {
                let (w, h, grown) = crate::mips::whole_blocks(w, h, level);
                blocks.extend(encode_bc7_in(pool, w, h, &grown).unwrap_or_default());
            }
        }
        self.put(&key, width, height, &blocks)?;
        Ok(())
    }

    /// Removes leftovers of interrupted writes and, past `cap` bytes, the
    /// least recently used entries until 90 % of `cap` remain. Returns the
    /// bytes kept.
    pub fn sweep(&self, cap: u64) -> u64 {
        let mut entries = Vec::new();
        let now = std::time::SystemTime::now();
        for dir in std::fs::read_dir(&self.dir).into_iter().flatten().flatten() {
            for file in std::fs::read_dir(dir.path())
                .into_iter()
                .flatten()
                .flatten()
            {
                let path = file.path();
                let Ok(meta) = file.metadata() else { continue };
                let modified = meta.modified().unwrap_or(now);
                let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
                if ext.starts_with("tmp") {
                    // Another process may be writing it right now.
                    if now.duration_since(modified).unwrap_or_default().as_secs() > 3600 {
                        let _ = std::fs::remove_file(&path);
                    }
                } else if ext == "bc7" {
                    entries.push((modified, meta.len(), path));
                }
            }
        }
        let mut total: u64 = entries.iter().map(|e| e.1).sum();
        if total > cap {
            entries.sort();
            for (_, size, path) in entries {
                if total <= cap / 10 * 9 {
                    break;
                }
                if std::fs::remove_file(&path).is_ok() {
                    total -= size;
                }
            }
        }
        total
    }

    /// Runs [`Self::sweep`] on a short-lived background thread.
    fn start_sweep(&self, cap: u64) {
        let cache = Bc7Cache::new(self.dir.clone());
        let _ = std::thread::Builder::new()
            .name("texture cache sweep".into())
            .spawn(move || {
                let kept = cache.sweep(cap);
                tracing::debug!(
                    "BC7 cache: {:.1} MiB in {}",
                    kept as f64 / (1024.0 * 1024.0),
                    cache.dir.display()
                );
            });
    }

    /// Queues `path` (whose content has `key`) for the encoder thread.
    pub fn request(&self, key: String, path: PathBuf, mipmaps: bool) {
        let queue = self.queue.get_or_init(|| self.start_encoder());
        if let Some(queue) = queue {
            let _ = queue.send(EncodeJob { key, path, mipmaps });
        }
    }

    /// Starts the encoder thread: one texture at a time, in request order,
    /// off the worker pool (a long encode must not hold up the pool's
    /// per-frame work). It ends when every [`Bc7Cache`] handle is gone.
    fn start_encoder(&self) -> Option<mpsc::Sender<EncodeJob>> {
        let (send, receive) = mpsc::channel::<EncodeJob>();
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(ENCODER_THREADS)
            .thread_name(|i| format!("texture encoder {i}"))
            .build()
            .map_err(|e| tracing::warn!("texture encoder pool: {e}"))
            .ok();
        let worker = Bc7Cache {
            pool,
            ..Bc7Cache::new(self.dir.clone())
        };
        let started = std::thread::Builder::new()
            .name("texture encoder".into())
            .spawn(move || {
                let mut seen = HashSet::default();
                let mut encoded = 0_usize;
                let mut busy = std::time::Duration::ZERO;
                while let Ok(job) = receive.recv() {
                    if !seen.insert(job.key) {
                        continue;
                    }
                    let started = std::time::Instant::now();
                    match worker.encode_file_with(&job.path, job.mipmaps) {
                        Ok(()) => {
                            encoded += 1;
                            busy += started.elapsed();
                            tracing::debug!(
                                "BC7: {} encoded in {:.0} ms ({encoded} this session, \
                                 {:.1} s)",
                                job.path.display(),
                                started.elapsed().as_secs_f64() * 1000.0,
                                busy.as_secs_f64()
                            );
                        }
                        Err(e) => tracing::warn!("BC7: {}: {e}", job.path.display()),
                    }
                }
            });
        match started {
            Ok(_) => Some(send),
            Err(e) => {
                tracing::warn!("texture encoder thread: {e}");
                None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "abyssal-texture-test-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        dir
    }

    /// A hand-made test image: colour ramps, an alpha ramp and a fully
    /// transparent corner with colour in it.
    fn pattern(width: u32, height: u32) -> Vec<u8> {
        let mut rgba = Vec::with_capacity((width * height * 4) as usize);
        for y in 0..height {
            for x in 0..width {
                let r = (x * 255 / width.max(1)) as u8;
                let g = (y * 255 / height.max(1)) as u8;
                let b = ((x + y) * 7 % 256) as u8;
                let a = if x < width / 4 && y < height / 4 {
                    0
                } else {
                    ((x + 2 * y) * 255 / (width + 2 * height)) as u8
                };
                rgba.extend_from_slice(&[r, g, b, a]);
            }
        }
        rgba
    }

    fn write_png(dir: &Path, name: &str, width: u32, height: u32) -> PathBuf {
        let path = dir.join(name);
        image::save_buffer(
            &path,
            &pattern(width, height),
            width,
            height,
            image::ExtendedColorType::Rgba8,
        )
        .expect("write png");
        path
    }

    #[test]
    fn cache_stores_and_finds_entries() {
        let dir = temp_dir("hit");
        let cache = Bc7Cache::new(dir.clone());
        let key = Bc7Cache::key(b"file");
        assert_eq!(cache.get(&key), None, "empty cache misses");
        let blocks = vec![7u8; 2 * 3 * BLOCK_BYTES];
        cache.put(&key, 8, 12, &blocks).expect("put");
        assert_eq!(
            cache.get(&key),
            Some(Texels::Bc7 {
                width: 8,
                height: 12,
                blocks,
                levels: 1
            })
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn many_can_store_the_same_entry_at_once() {
        let dir = temp_dir("together");
        let cache = Bc7Cache::new(dir.clone());
        let blocks = vec![7u8; 64 * 64 * BLOCK_BYTES];
        for round in 0..20u8 {
            let key = Bc7Cache::key(&[round]);
            std::thread::scope(|s| {
                for _ in 0..6 {
                    s.spawn(|| cache.put(&key, 256, 256, &blocks).expect("put"));
                }
            });
            assert!(cache.get(&key).is_some_and(|t| *t.bytes() == blocks[..]));
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn sweep_drops_least_recently_used_entries_past_the_cap() {
        let dir = temp_dir("sweep");
        let cache = Bc7Cache::new(dir.clone());
        let keys: Vec<String> = (0..4).map(|i| Bc7Cache::key(&[i])).collect();
        let old = std::time::SystemTime::now() - std::time::Duration::from_secs(1000);
        for (i, key) in keys.iter().enumerate() {
            cache.put(key, 8, 8, &[0; 4 * BLOCK_BYTES]).expect("put");
            let when = old + std::time::Duration::from_secs(i as u64 * 10);
            std::fs::File::options()
                .write(true)
                .open(cache.path(key))
                .and_then(|f| f.set_modified(when))
                .expect("set time");
        }
        // A hit makes the oldest entry the most recent one.
        assert!(cache.get(&keys[0]).is_some());
        let entry = 16 + 4 * BLOCK_BYTES as u64;
        // Stale temporary file of an interrupted write.
        let temp = cache.path(&keys[1]).with_extension("tmp1");
        std::fs::write(&temp, b"x").expect("temp");
        std::fs::File::options()
            .write(true)
            .open(&temp)
            .and_then(|f| f.set_modified(old - std::time::Duration::from_secs(7200)))
            .expect("set time");
        assert_eq!(cache.sweep(entry * 4), entry * 4, "under the cap: kept");
        assert!(!temp.exists(), "stale temporary file removed");
        assert_eq!(cache.sweep(entry * 3), entry * 2, "down to 90 % of the cap");
        assert!(cache.get(&keys[0]).is_some(), "recently used: kept");
        assert!(cache.get(&keys[1]).is_none() && cache.get(&keys[2]).is_none());
        assert!(cache.get(&keys[3]).is_some());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn keys_change_with_content_and_differ_from_plain_hashes() {
        let a = Bc7Cache::key(b"one");
        assert_eq!(a, Bc7Cache::key(b"one"));
        assert_ne!(a, Bc7Cache::key(b"two"));
        assert_eq!(a.len(), 32);
        // The encoder text is hashed in, so an encoder change misses.
        let plain = Md5::digest(b"one")
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>();
        assert_ne!(a, plain);
    }

    #[test]
    fn broken_or_mismatched_entries_are_misses() {
        let dir = temp_dir("broken");
        let cache = Bc7Cache::new(dir.clone());
        let key = Bc7Cache::key(b"x");
        cache.put(&key, 8, 8, &[0; 4 * BLOCK_BYTES]).expect("put");
        // Truncated.
        let path = cache.path(&key);
        let bytes = std::fs::read(&path).expect("read");
        std::fs::write(&path, &bytes[..bytes.len() - 1]).expect("write");
        assert_eq!(cache.get(&key), None);
        // Wrong magic.
        let mut bad = bytes.clone();
        bad[0] = b'X';
        std::fs::write(&path, &bad).expect("write");
        assert_eq!(cache.get(&key), None);
        // Size not in whole blocks.
        let mut odd = bytes;
        odd[8..12].copy_from_slice(&6u32.to_le_bytes());
        std::fs::write(&path, &odd).expect("write");
        assert_eq!(cache.get(&key), None);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn changed_file_misses_and_is_encoded_under_its_new_key() {
        let dir = temp_dir("invalidate");
        let png = write_png(&dir, "a.png", 16, 8);
        let cache = Bc7Cache::new(dir.join("cache"));
        let loader = TextureLoader {
            mipmaps: false,
            compress: true,
            cache: Some(Arc::new(Bc7Cache::new(dir.join("cache")))),
        };
        cache.encode_file(&png).expect("encode");
        assert!(loader.read(&png).expect("read").is_bc7(), "hit");
        // Different content under the same path: a miss, RGBA8 this time.
        image::save_buffer(
            &png,
            &pattern(8, 8).iter().map(|v| 255 - v).collect::<Vec<u8>>(),
            8,
            8,
            image::ExtendedColorType::Rgba8,
        )
        .expect("rewrite");
        let texels = loader.read(&png).expect("read");
        assert!(!texels.is_bc7());
        assert_eq!(texels.size(), (8, 8));
        cache.encode_file(&png).expect("encode");
        assert!(loader.read(&png).expect("read").is_bc7());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn misses_are_encoded_in_the_background() {
        let dir = temp_dir("background");
        let png = write_png(&dir, "b.png", 8, 8);
        let loader = TextureLoader::with_support(true, true, Some(dir.join("cache")));
        let first = loader.read(&png).expect("read");
        assert_eq!(
            first,
            Texels::Rgba8 {
                width: 8,
                height: 8,
                data: pattern(8, 8),
                levels: 1,
            },
            "a miss uploads exactly the decoded file"
        );
        let started = std::time::Instant::now();
        loop {
            if loader.read(&png).expect("read").is_bc7() {
                break;
            }
            assert!(started.elapsed().as_secs() < 30, "encoder never wrote");
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn falls_back_to_rgba8_without_bc_support_setting_or_whole_blocks() {
        let dir = temp_dir("fallback");
        let even = write_png(&dir, "even.png", 8, 8);
        let odd = write_png(&dir, "odd.png", 6, 8);
        let cache_dir = dir.join("cache");
        Bc7Cache::new(cache_dir.clone())
            .encode_file(&even)
            .expect("encode");
        let no_gpu = TextureLoader::with_support(true, false, Some(cache_dir.clone()));
        assert!(!no_gpu.compresses());
        assert!(!no_gpu.read(&even).expect("read").is_bc7());
        let off = TextureLoader::with_support(false, true, Some(cache_dir.clone()));
        assert!(!off.read(&even).expect("read").is_bc7());
        let no_cache = TextureLoader::with_support(true, true, None);
        assert!(!no_cache.read(&even).expect("read").is_bc7());
        let on = TextureLoader::with_support(true, true, Some(cache_dir.clone()));
        assert!(on.read(&even).expect("read").is_bc7());
        assert!(!on.read(&odd).expect("read").is_bc7());
        // Odd sizes are never encoded.
        Bc7Cache::new(cache_dir.clone())
            .encode_file(&odd)
            .expect("encode");
        assert!(!on.read(&odd).expect("read").is_bc7());
        let _ = std::fs::remove_dir_all(dir);
    }

    /// PSNR of decoded BC7 against the source, over all four channels and
    /// over premultiplied colour (what blending shows).
    #[test]
    fn bc7_is_visually_lossless_on_the_test_pattern() {
        let (w, h) = (64, 64);
        let rgba = pattern(w, h);
        let blocks = encode_bc7(w, h, &rgba).expect("encode");
        assert_eq!(blocks.len(), (w * h) as usize);
        let decoded = decode_bc7(w, h, &blocks);
        let (all, premultiplied) = psnr(&rgba, &decoded);
        assert!(all >= 40.0, "PSNR {all:.1} dB");
        assert!(
            premultiplied >= 40.0,
            "premultiplied PSNR {premultiplied:.1} dB"
        );
        assert_eq!(encode_bc7(6, 8, &pattern(6, 8)), None);
    }

    /// PSNR of BC7 on install textures (`docs/adr/0023-texture-pipeline.md`
    /// §4): every texture at least 35 dB over RGBA, the mean at least 45 dB.
    #[test]
    #[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
    fn bc7_psnr_on_install_textures() {
        let Some(root) = std::env::var_os("ABYSSAL_GAME_DIR").map(PathBuf::from) else {
            return;
        };
        let mut files: Vec<PathBuf> = ["Content/Map", "Content/Items/Weapons", "Content/Lights"]
            .iter()
            .flat_map(|d| {
                std::fs::read_dir(root.join(d))
                    .into_iter()
                    .flatten()
                    .flatten()
            })
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("png")))
            .collect();
        files.sort();
        files.truncate(24);
        let mut sum = 0.0;
        let mut count = 0;
        for path in &files {
            let image = image::open(path).expect("png").into_rgba8();
            let (w, h) = image.dimensions();
            let Some(blocks) = encode_bc7(w, h, image.as_raw()) else {
                continue;
            };
            let (all, premultiplied) = psnr(image.as_raw(), &decode_bc7(w, h, &blocks));
            println!(
                "{all:.1} dB (premultiplied {premultiplied:.1}) {}",
                path.display()
            );
            assert!(all >= 35.0, "{}: {all:.1} dB", path.display());
            sum += all.min(100.0);
            count += 1;
        }
        assert!(count > 0, "no textures found");
        assert!(
            sum / f64::from(count) >= 45.0,
            "mean {:.1} dB",
            sum / f64::from(count)
        );
    }

    /// Decodes BC7 blocks with an independent decoder (test only).
    pub(crate) fn decode_bc7(width: u32, height: u32, blocks: &[u8]) -> Vec<u8> {
        let (w, h) = (width as usize, height as usize);
        let mut out = vec![0u8; w * h * 4];
        for (i, block) in blocks.as_chunks::<BLOCK_BYTES>().0.iter().enumerate() {
            let (bx, by) = (i % (w / 4), i / (w / 4));
            let offset = (by * 4 * w + bx * 4) * 4;
            bcdec_rs::bc7(block, &mut out[offset..], w * 4);
        }
        out
    }

    /// (PSNR over RGBA, PSNR over premultiplied RGB) in dB.
    pub(crate) fn psnr(a: &[u8], b: &[u8]) -> (f64, f64) {
        let mut all = 0.0;
        let mut premultiplied = 0.0;
        for (p, q) in a.as_chunks::<4>().0.iter().zip(b.as_chunks::<4>().0) {
            for c in 0..4 {
                all += (f64::from(p[c]) - f64::from(q[c])).powi(2);
            }
            let (pa, qa) = (f64::from(p[3]) / 255.0, f64::from(q[3]) / 255.0);
            for c in 0..3 {
                premultiplied += (f64::from(p[c]) * pa - f64::from(q[c]) * qa).powi(2);
            }
        }
        let texels = (a.len() / 4) as f64;
        let db = |sum: f64, n: f64| 10.0 * (255.0 * 255.0 / (sum / n).max(1e-12)).log10();
        (db(all, texels * 4.0), db(premultiplied, texels * 3.0))
    }

    /// Mipmaps have entries of their own, and the levels come back in both
    /// formats.
    #[test]
    fn mipmaps_are_cached_apart() {
        let dir = temp_dir("mipmaps");
        let png = dir.join("a.png");
        image::RgbaImage::from_raw(24, 16, pattern(24, 16))
            .expect("image")
            .save(&png)
            .expect("png");
        let cache = Bc7Cache::new(dir.join("cache"));
        cache.encode_file(&png).expect("plain");
        // Until those with mipmaps are made, the plain ones serve.
        let wanting = TextureLoader {
            compress: true,
            mipmaps: true,
            cache: Some(Arc::new(Bc7Cache::new(dir.join("cache")))),
        };
        let now = wanting.read(&png).expect("read");
        assert!(now.is_bc7() && now.levels() == 1);
        cache.encode_file_with(&png, true).expect("mipmaps");
        assert_eq!(wanting.read(&png).expect("read").levels(), 3);
        let bytes = std::fs::read(&png).expect("read");
        let plain = cache.get(&Bc7Cache::key_of(&bytes, false)).expect("hit");
        let mips = cache.get(&Bc7Cache::key_of(&bytes, true)).expect("hit");
        // 24 × 16, 12 × 8 and 6 × 4 (two blocks wide).
        assert_eq!((plain.levels(), plain.bytes().len()), (1, 6 * 4 * 16));
        assert_eq!((mips.levels(), mips.bytes().len()), (3, (24 + 6 + 2) * 16));
        assert_eq!(mips.bytes()[..plain.bytes().len()], *plain.bytes());
        let loader = TextureLoader::uncompressed().with_mipmaps(true);
        let texels = loader.read(&png).expect("read");
        assert_eq!(texels.levels(), 3);
        assert_eq!(texels.bytes().len(), (24 * 16 + 12 * 8 + 6 * 4) * 4);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
