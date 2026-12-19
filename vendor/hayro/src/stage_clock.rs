//! PdfCraft JA patch: how long the stages of a render took, written to the log on request.
//!
//! Off unless the log takes debug lines for [`TARGET`] (`RUST_LOG=info,hayro::stage_clock=debug`);
//! then each stage of the page and of each large image is one line, in the order they ran. It is
//! there to find the slow stage of a page that draws slowly, on a build without a profiler.

/// The log target of the stage lines.
const TARGET: &str = "hayro::stage_clock";
/// The fewest samples of an image whose stages are written: smaller ones would flood the log.
const MIN_SAMPLES: u64 = 1_000_000;

#[cfg(not(target_arch = "wasm32"))]
type Moment = std::time::Instant;
/// The browser has no clock here, so there the stages are not timed.
#[cfg(target_arch = "wasm32")]
type Moment = ();

#[cfg(not(target_arch = "wasm32"))]
fn now() -> Option<Moment> {
    log::log_enabled!(target: TARGET, log::Level::Debug).then(Moment::now)
}

#[cfg(target_arch = "wasm32")]
fn now() -> Option<Moment> {
    None
}

#[cfg(not(target_arch = "wasm32"))]
fn millis(since: &Moment) -> f64 {
    since.elapsed().as_secs_f64() * 1000.0
}

#[cfg(target_arch = "wasm32")]
fn millis(_: &Moment) -> f64 {
    0.0
}

/// The time since the last stage ended, when stages are being written.
pub(crate) struct StageClock(Option<Moment>);

impl StageClock {
    /// A clock for the stages of a page.
    pub(crate) fn page() -> Self {
        Self(now())
    }

    /// A clock for the stages of an image of `width` × `height` samples; off for a small one.
    pub(crate) fn image(width: u32, height: u32) -> Self {
        if u64::from(width) * u64::from(height) < MIN_SAMPLES { Self(None) } else { Self(now()) }
    }

    /// Writes that `stage`, which left `width` × `height` samples or pixels, has ended, and
    /// starts timing the next.
    pub(crate) fn lap(&mut self, stage: &str, width: u32, height: u32) {
        if let Some(since) = &self.0 {
            log::debug!(target: TARGET, "{stage} {width}x{height}: {:.1} ms", millis(since));
            self.0 = now();
        }
    }
}
