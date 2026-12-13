// PdfCraft JA patch: a curve for the edge coverage of the paths drawn while it is set (docs/my-fork/drawing-display.md).

//! A coverage curve: while [`with_coverage_curve`] runs, each fill and stroke the single-threaded dispatcher draws has
//! the coverage of its edge pixels mapped through the curve. Fully covered spans have no coverage values and stay
//! solid; uncovered pixels stay empty when the curve keeps 0 at 0. The renderer sets one around glyph outlines and thin
//! strokes so the grey edges of small text and thin lines come out darker, without making them any larger.

use core::cell::Cell;

std::thread_local! {
    static CURVE: Cell<Option<[u8; 256]>> = const { Cell::new(None) };
}

/// Runs `f` with fills and strokes drawn on this thread mapping their edge coverage through `curve` (`curve[coverage]`); `None`
/// draws them as usual. The curve that was set before is set again afterwards, also when `f` panics.
pub fn with_coverage_curve<R>(curve: Option<[u8; 256]>, f: impl FnOnce() -> R) -> R {
    struct Restore(Option<[u8; 256]>);
    impl Drop for Restore {
        fn drop(&mut self) {
            CURVE.with(|c| c.set(self.0));
        }
    }
    let _restore = Restore(CURVE.with(|c| c.replace(curve)));
    f()
}

/// Maps `alphas`, the coverage values one fill or stroke just added, through the curve set on this thread, if any.
pub(crate) fn apply(alphas: &mut [u8]) {
    if alphas.is_empty() {
        return;
    }
    if let Some(curve) = CURVE.with(Cell::get) {
        for alpha in alphas {
            *alpha = curve[usize::from(*alpha)];
        }
    }
}
