//! PdfCraft JA: a page picture asked for before the view knew the page's new size waits a moment for the request
//! that replaces it, and is not drawn when that one comes.
//!
//! `DocPages::on_screen` knows the pages as the last pass placed them. In the pass a zoom changes their size the
//! view asks for the new side, the source still sees the old placing, and the picture is asked for at the
//! framework's rounded side; a pass later the source sees the new placing and the picture is asked for again, fitted
//! to the screen. The queue runs a key's jobs one after another and can't stop one that draws, so the first was
//! drawn in full and thrown away: on a page that takes a second to draw, every zoom took two. A fitted request
//! leaves a stamp under the picture's key; a job of an unfitted one looks for a newer stamp for a few frames before
//! it draws, and gives up when it finds one.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};

use craft::host::queue::Cancel;

/// The most keys remembered; past it all are forgotten, and a waiting job then finds nothing newer and draws.
const MOST_KEYS: usize = 1024;
/// How often a waiting job looks for a newer stamp before it draws.
const LOOKS: u32 = 25;

/// The stamp of the last fitted request under each key.
static FITTED: LazyLock<Mutex<HashMap<u64, u64>>> = LazyLock::new(Mutex::default);
/// The next stamp: each is given out once, so a forgotten key never comes back with a stamp a job has seen.
static NEXT: AtomicU64 = AtomicU64::new(1);

fn fitted() -> MutexGuard<'static, HashMap<u64, u64>> {
    FITTED.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The key of the pictures told apart by `of`: the document, the page, the side asked for and how it is shown.
pub(super) fn key(of: &impl Hash) -> u64 {
    let mut hasher = DefaultHasher::new();
    of.hash(&mut hasher);
    hasher.finish()
}

/// Notes that the picture under `key` was asked for fitted to the screen.
pub(super) fn note_fitted(key: u64) {
    let mut fitted = fitted();
    if fitted.len() >= MOST_KEYS && !fitted.contains_key(&key) {
        fitted.clear();
    }
    fitted.insert(key, NEXT.fetch_add(1, Ordering::Relaxed));
}

/// The stamp of the last fitted request under `key`, for [`replaced`] to compare with.
pub(super) fn seen(key: u64) -> Option<u64> {
    fitted().get(&key).copied()
}

/// Waits a few frames for a fitted request under `key` newer than `seen`; whether one came. A cancelled job stops
/// waiting.
pub(super) fn replaced(key: u64, seen: Option<u64>, cancel: &Cancel) -> bool {
    let newer = || self::seen(key).is_some_and(|stamp| Some(stamp) != seen);
    for _ in 0..LOOKS {
        if newer() || cancel.is_cancelled() {
            break;
        }
        pause();
    }
    newer()
}

/// A fraction of a frame, on a render lane.
#[cfg(not(target_arch = "wasm32"))]
fn pause() {
    std::thread::sleep(std::time::Duration::from_millis(2));
}

/// The browser runs jobs on the one thread there is, which must not sleep: a job there looks once and draws.
#[cfg(target_arch = "wasm32")]
fn pause() {}

#[cfg(test)]
mod tests {
    use super::*;

    /// A job that saw no fitted request, or an older one, gives up once a fitted request comes; one that saw the
    /// newest draws, and so does one whose key was never asked for fitted.
    #[test]
    fn an_unfitted_job_gives_up_only_for_a_newer_fitted_request() {
        let (page, other) = (key(&("picture_wait test", 1_u32)), key(&("picture_wait test", 2_u32)));
        let before = seen(page);
        assert!(!replaced(page, before, &Cancel::new()), "nothing newer: the job draws");
        note_fitted(page);
        assert!(replaced(page, before, &Cancel::new()), "a fitted request came after the job was made");
        assert!(!replaced(page, seen(page), &Cancel::new()), "the job was made after the last fitted request");
        assert!(!replaced(other, seen(other), &Cancel::new()), "another picture's fitted request is not this one's");
    }
}
