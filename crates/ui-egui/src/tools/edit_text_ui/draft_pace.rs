//! PdfCraft JA: when the draft being typed is measured.
//!
//! Measuring a draft writes it into a copy of the document and reads the page's text again. On a page with megabytes of
//! content that takes longer than the gap between two keys, and at every change of the text it held each typed character
//! back. A page that measures slowly is measured once the typing pauses; until then the frame keeps the editor's own
//! layout and the extent measured last.

use std::time::Duration;

/// A measurement that took longer than this, in seconds, puts the next ones off until the typing pauses.
const SLOW: f64 = 0.1;
/// How long the text has stood unchanged, in seconds, before a page that measures slowly measures it.
const PAUSE: f64 = 1.0;

/// When the open paragraph's draft is next measured.
#[derive(Default)]
pub(super) struct DraftPace {
    /// How long the last measurement took, in seconds.
    cost: f64,
    /// The text last asked about, and when it was first asked about, on the input clock.
    seen: Option<(String, f64)>,
}

impl DraftPace {
    /// How long to put off measuring `text` at `now` (the input clock, in seconds): `None` to measure in this pass.
    pub(super) fn wait(&mut self, text: &str, now: f64) -> Option<Duration> {
        let since = match &self.seen {
            Some((seen, at)) if seen == text => *at,
            _ => {
                self.seen = Some((text.to_owned(), now));
                now
            }
        };
        let left = PAUSE - (now - since);
        (self.cost > SLOW && left > 0.0).then(|| Duration::from_secs_f64(left.min(PAUSE)))
    }

    /// The measurement just made took `cost` seconds.
    pub(super) fn measured(&mut self, cost: f64) {
        self.cost = cost;
    }
}

#[cfg(test)]
mod tests {
    use super::{DraftPace, PAUSE, SLOW};

    /// A page that measures quickly is measured at every change, and one that measures slowly once its text has stood a
    /// while, counted from the last change.
    #[test]
    fn a_slow_page_is_measured_once_the_typing_pauses() {
        let mut pace = DraftPace::default();
        assert!(pace.wait("a", 0.0).is_none(), "nothing measured yet");
        pace.measured(SLOW * 5.0);
        assert!(pace.wait("ab", 1.0).is_some(), "just changed");
        assert!(pace.wait("abc", 1.5).is_some(), "changed again");
        assert!(pace.wait("abc", 1.0 + PAUSE + 0.1).is_some(), "the pause counts from the last change");
        assert!(pace.wait("abc", 1.5 + PAUSE + 0.1).is_none(), "stood long enough");
        pace.measured(SLOW / 5.0);
        assert!(pace.wait("abcd", 9.0).is_none(), "a quick page is measured at once");
    }
}
