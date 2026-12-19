//! PdfCraft JA patch: large stencil masks, kept decoded between renders at one bit a sample.
//!
//! A copier's "compact PDF" draws a page as one picture under a handful of one-bit stencil masks of
//! tens of millions of samples each. Decoded, such a mask is a byte a sample: about as large as the
//! whole budget of the decoded-image cache of an interpreter cache (`MAX_DECODED_IMAGE_BYTES`), so
//! keeping one there empties that cache of everything else, the page's picture included, and every
//! render decoded the page again, all of it.
//!
//! Here a stencil mask of [`MIN_SAMPLES`] samples or more is kept packed, a bit a sample (an
//! eighth of the size), and is not put in that cache. The store is one for the process, so the
//! renders of every thread share a mask, and holds at most [`MAX_BYTES`]: the masks used longest
//! ago leave first. A mask is kept under the bytes of its stream and everything else a decode reads
//! ([`SharedKey`]), so two documents share a mask only when they would decode the same samples.
//! It leaves when the last interpreter cache that drew it is dropped ([`User`]): closing a
//! document frees its masks.
//!
//! A mask whose samples are not all 0 or 255 is not kept (it is decoded again, as before), and
//! neither is a decode that fails: that goes through the decoded-image cache as it always did.

use crate::cache::DecodedImageKey;
use crate::types::LumaData;
use crate::util::hash128;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex};

/// A stencil mask of fewer samples stays with the decoded-image cache of its interpreter cache.
const MIN_SAMPLES: u64 = 4_000_000;

/// The bytes of packed masks the store holds at most.
const MAX_BYTES: usize = 256 << 20;

/// The lowest bit of each byte of a word.
const LOW_BITS: u64 = 0x0101_0101_0101_0101;

/// Times a word whose bytes are 0 or 1, this leaves byte `i` of the word as bit `i` of the top byte.
const GATHER: u64 = 0x0102_0408_1020_4080;

/// For a packed byte, the eight samples it stands for, sample `i` in byte `i` of the word.
const SPREAD: [u64; 256] = {
    let mut table = [0_u64; 256];
    let mut packed = 0;
    while packed < 256 {
        let mut bit = 0;
        while bit < 8 {
            if (packed >> bit) & 1 == 1 {
                table[packed] |= 0xFF_u64 << (8 * bit);
            }
            bit += 1;
        }
        packed += 1;
    }
    table
};

/// Whether a stencil mask of this size is kept here.
pub(crate) fn is_large(width: u32, height: u32) -> bool {
    u64::from(width) * u64::from(height) >= MIN_SAMPLES
}

/// What a mask is kept under: the bytes of its stream (their hash and length) and what its decode
/// reads besides. Where the dictionary lies in memory is left out: it tells streams of one
/// document apart, which the bytes do here, and differs between the copies of a document that
/// two threads read.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct SharedKey {
    data_hash: u128,
    data_len: usize,
    key: DecodedImageKey,
}

impl SharedKey {
    /// The key of the mask whose stream holds `raw` and whose decode is `key`.
    pub(crate) fn new(raw: &[u8], key: DecodedImageKey) -> Self {
        Self {
            data_hash: hash128(raw),
            data_len: raw.len(),
            key: DecodedImageKey { dict_at: 0, ..key },
        }
    }
}

/// One interpreter cache, as the store knows it. Dropped with the cache, it takes along the
/// masks no other cache drew.
pub(crate) struct User(u64);

impl Default for User {
    fn default() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Self(NEXT.fetch_add(1, Ordering::Relaxed))
    }
}

impl User {
    /// The number the store knows this cache by.
    pub(crate) fn id(&self) -> u64 {
        self.0
    }
}

impl Drop for User {
    fn drop(&mut self) {
        if let Ok(mut store) = STORE.lock() {
            store.forget(self.0);
        }
    }
}

/// A mask at one bit a sample.
struct Packed {
    /// Sample `8 * n + i` is bit `i` of byte `n`: set for 255, clear for 0.
    bits: Vec<u8>,
    /// How many samples there are.
    samples: usize,
    /// The mask without its samples.
    shape: LumaData,
}

impl Packed {
    /// `luma` packed, or `None` when a sample of it is neither 0 nor 255.
    fn of(luma: &LumaData) -> Option<Self> {
        let mut bits = Vec::with_capacity(luma.data.len().div_ceil(8));
        let mut words = luma.data.chunks_exact(8);
        for word in &mut words {
            let word = u64::from_le_bytes(word.try_into().ok()?);
            let ones = word & LOW_BITS;
            if ones.wrapping_mul(0xFF) != word {
                return None;
            }
            bits.push((ones.wrapping_mul(GATHER) >> 56) as u8);
        }
        let rest = words.remainder();
        if !rest.is_empty() {
            let mut last = 0_u8;
            for (bit, sample) in rest.iter().enumerate() {
                match sample {
                    0 => {}
                    255 => last |= 1 << bit,
                    _ => return None,
                }
            }
            bits.push(last);
        }
        Some(Self {
            bits,
            samples: luma.data.len(),
            shape: LumaData {
                data: Vec::new(),
                width: luma.width,
                height: luma.height,
                interpolate: luma.interpolate,
                scale_factors: luma.scale_factors,
            },
        })
    }

    /// The mask as it was decoded.
    fn unpacked(&self) -> LumaData {
        let mut data = Vec::with_capacity(self.bits.len().saturating_mul(8));
        for packed in &self.bits {
            data.extend_from_slice(&SPREAD[usize::from(*packed)].to_le_bytes());
        }
        data.truncate(self.samples);
        LumaData {
            data,
            width: self.shape.width,
            height: self.shape.height,
            interpolate: self.shape.interpolate,
            scale_factors: self.shape.scale_factors,
        }
    }
}

/// A mask the store holds.
struct Kept {
    mask: Arc<Packed>,
    /// The interpreter caches that drew it.
    users: Vec<u64>,
    /// When it was last drawn, by the store's clock.
    used: u64,
}

impl Kept {
    fn note(&mut self, user: u64, now: u64) {
        self.used = now;
        if !self.users.contains(&user) {
            self.users.push(user);
        }
    }
}

#[derive(Default)]
struct Store {
    map: HashMap<SharedKey, Kept>,
    bytes: usize,
    clock: u64,
}

static STORE: LazyLock<Mutex<Store>> = LazyLock::new(Mutex::default);

impl Store {
    fn tick(&mut self) -> u64 {
        self.clock = self.clock.saturating_add(1);
        self.clock
    }

    fn get(&mut self, key: &SharedKey, user: u64) -> Option<Arc<Packed>> {
        let now = self.tick();
        let kept = self.map.get_mut(key)?;
        kept.note(user, now);
        Some(kept.mask.clone())
    }

    fn keep(&mut self, key: SharedKey, user: u64, mask: Packed) {
        let now = self.tick();
        // Another thread decoded it meanwhile: its copy stays.
        if let Some(kept) = self.map.get_mut(&key) {
            kept.note(user, now);
            return;
        }
        let size = mask.bits.len();
        if size > MAX_BYTES {
            return;
        }
        while self.bytes.saturating_add(size) > MAX_BYTES {
            let Some(oldest) = self.map.iter().min_by_key(|(_, kept)| kept.used).map(|(key, _)| *key) else {
                break;
            };
            self.remove(&oldest);
        }
        self.bytes = self.bytes.saturating_add(size);
        self.map.insert(
            key,
            Kept {
                mask: Arc::new(mask),
                users: vec![user],
                used: now,
            },
        );
    }

    fn remove(&mut self, key: &SharedKey) {
        if let Some(kept) = self.map.remove(key) {
            self.bytes = self.bytes.saturating_sub(kept.mask.bits.len());
        }
    }

    /// `user` is gone: the masks only it drew go with it.
    fn forget(&mut self, user: u64) {
        let mut freed = 0_usize;
        self.map.retain(|_, kept| {
            kept.users.retain(|other| *other != user);
            if kept.users.is_empty() {
                freed = freed.saturating_add(kept.mask.bits.len());
            }
            !kept.users.is_empty()
        });
        self.bytes = self.bytes.saturating_sub(freed);
    }
}

/// The mask kept under `key`, or else what `decode` returns, kept for the next render when it can
/// be. `user` is the interpreter cache that draws it. With the store's lock poisoned every mask is
/// decoded.
pub(crate) fn through(key: SharedKey, user: u64, decode: impl FnOnce() -> Option<LumaData>) -> Option<LumaData> {
    let kept = STORE.lock().ok().and_then(|mut store| store.get(&key, user));
    if let Some(mask) = kept {
        // Unpacked outside the lock: other threads draw meanwhile.
        return Some(mask.unpacked());
    }
    let luma = decode()?;
    if let Some(packed) = Packed::of(&luma) {
        if let Ok(mut store) = STORE.lock() {
            store.keep(key, user, packed);
        }
    }
    Some(luma)
}
