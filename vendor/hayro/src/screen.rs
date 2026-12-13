//! PdfCraft JA patch: screen tuning for drawings (docs/my-fork/drawing-display.md in PdfCraft).
//!
//! Set for one render on its thread by [`with_screen_tuning`]; with none set, nothing here changes a pixel, so
//! print, export and every other render draw as before.
//!
//! - Thin strokes are kept at least one *screen* pixel wide. A picture drawn more finely along one axis for an LCD
//!   panel's stripes counts its device pixels per screen pixel in [`ScreenTuning::grid`]; without this, the minimum
//!   width of one device pixel came out a third of a screen pixel, and hairlines faded.
//! - Thin strokes that run across or down the screen are snapped to whole screen pixels (the idea of the PDF's
//!   automatic stroke adjustment, ISO 32000-2 §10.7.5): their width rounded to whole pixels, their position to
//!   pixel centres (odd widths) or pixel edges (even widths), so a hairline is one solid pixel rather than two grey
//!   ones. Slanted and curved parts keep their shape. Only a stroke with a straight part at least
//!   [`SNAP_FROM`] screen pixels long is touched: drawings often draw their text as short strokes, and snapped,
//!   their letters fill in.
//! - Small outline glyphs are drawn a little bolder, by stroking their outline after filling it.
//! - Outline glyphs are fitted to the screen's pixels (`hint`).

use std::cell::Cell;

use kurbo::{Affine, BezPath, PathEl, Point};

/// What a screen render tunes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScreenTuning {
    /// Device pixels per screen pixel across (x) and down (y): 1, or 3 along the axis a picture for LCD stripes is
    /// drawn finely on.
    pub grid: [f64; 2],
    /// Snap thin strokes across or down the screen to whole screen pixels.
    pub snap_strokes: bool,
    /// How much bolder small outline glyphs are drawn, in screen pixels of outline stroke (half on each side); 0
    /// draws them as they are.
    pub text_bold: f64,
    /// Fit outline glyphs to the screen's pixels (`hint`).
    pub hint_text: bool,
}

impl Default for ScreenTuning {
    fn default() -> Self {
        Self { grid: [1.0, 1.0], snap_strokes: false, text_bold: 0.0, hint_text: false }
    }
}

/// Widest stroke snapped, in screen pixels: wider ones gain nothing visible and keep their exact geometry.
const SNAP_UP_TO: f64 = 3.0;
/// Shortest straight part snapped, in screen pixels: shorter ones are mostly the strokes of letters drawn as lines.
const SNAP_FROM: f64 = 8.0;
/// Tallest glyph made bolder, in screen pixels: larger text is already solid.
const BOLD_UP_TO: f64 = 24.0;

thread_local! {
    static TUNING: Cell<Option<ScreenTuning>> = const { Cell::new(None) };
}

/// Runs `render` with `tuning` set on this thread (none: no tuning), then sets back what was set before, also if
/// `render` panics.
pub fn with_screen_tuning<R>(tuning: Option<ScreenTuning>, render: impl FnOnce() -> R) -> R {
    struct Restore(Option<ScreenTuning>);
    impl Drop for Restore {
        fn drop(&mut self) {
            TUNING.with(|t| t.set(self.0));
        }
    }
    let _restore = Restore(TUNING.with(|t| t.replace(tuning)));
    render()
}

pub(crate) fn current() -> Option<ScreenTuning> {
    TUNING.with(Cell::get)
}

/// `transform` (to device pixels) followed by the step from device pixels to screen pixels.
pub(crate) fn to_screen(transform: Affine, grid: [f64; 2]) -> Affine {
    Affine::scale_non_uniform(1.0 / grid[0], 1.0 / grid[1]) * transform
}

/// The larger of the lengths `transform` gives a unit step across and down (hayro's `max_factor`).
fn factor(transform: Affine) -> f64 {
    let [a, b, c, d, _, _] = transform.as_coeffs();
    a.hypot(b).max(c.hypot(d))
}

/// While tuning: how many screen pixels one user unit of `transform` is at most, for the minimum stroke width.
pub(crate) fn screen_factor(transform: &Affine) -> Option<f32> {
    // A screen pixel that is one device pixel leaves hayro's own measure as it is.
    let tuning = current().filter(|t| t.grid != [1.0, 1.0])?;
    let f = factor(to_screen(*transform, tuning.grid));
    (f.is_finite() && f > 0.0).then_some(f as f32)
}

/// The scale of `screen` when it maps user space to the screen upright, mirrored or a quarter turn round, the same
/// on both axes; `None` for a slant, a rotation between quarter turns or unequal axes.
fn upright_scale(screen: Affine) -> Option<f64> {
    let [a, b, c, d, _, _] = screen.as_coeffs();
    let (across, down) = (a.hypot(b), c.hypot(d));
    let tolerance = 1e-4 * across.max(down);
    let aligned = (a.abs() <= tolerance && d.abs() <= tolerance) || (b.abs() <= tolerance && c.abs() <= tolerance);
    let even = (across - down).abs() <= tolerance;
    (aligned && even && across.is_finite() && across > 0.0).then_some(across)
}

/// While tuning with snapping on: `path` (stroked `line_width` user units wide through `transform`) with the ends of
/// its straight parts that run across or down the screen moved onto the screen's pixel grid, and the line width
/// that is a whole number of screen pixels; `None` to stroke it as it is, as one with no such part at least
/// [`SNAP_FROM`] screen pixels long is.
pub(crate) fn snapped_stroke(path: &BezPath, transform: Affine, line_width: f32) -> Option<(BezPath, f32)> {
    let tuning = current().filter(|t| t.snap_strokes)?;
    let screen = to_screen(transform, tuning.grid);
    let scale = upright_scale(screen)?;
    let width = f64::from(line_width.max(0.0)) * scale;
    if !width.is_finite() || width > SNAP_UP_TO {
        return None;
    }
    let pixels = width.round().max(1.0);
    let back = screen.inverse();
    let elements: Vec<PathEl> = path.elements().to_vec();
    let ends: Vec<Option<Point>> = elements.iter().map(|el| el.end_point().map(|p| screen * p)).collect();
    let (across, down) = snap_marks(&elements, &ends);
    if !across.iter().chain(&down).any(|marked| *marked) {
        return None;
    }
    let snap = |v: f64| if pixels % 2.0 == 1.0 { v.floor() + 0.5 } else { v.round() };
    let mut out = BezPath::new();
    for (i, el) in elements.iter().enumerate() {
        let moved = |p: Point| {
            let mut s = screen * p;
            if across.get(i).copied().unwrap_or(false) {
                s.y = snap(s.y);
            }
            if down.get(i).copied().unwrap_or(false) {
                s.x = snap(s.x);
            }
            back * s
        };
        out.push(match *el {
            PathEl::MoveTo(p) => PathEl::MoveTo(moved(p)),
            PathEl::LineTo(p) => PathEl::LineTo(moved(p)),
            PathEl::QuadTo(c, p) => PathEl::QuadTo(c, moved(p)),
            PathEl::CurveTo(c1, c2, p) => PathEl::CurveTo(c1, c2, moved(p)),
            PathEl::ClosePath => PathEl::ClosePath,
        });
    }
    Some((out, (pixels / scale) as f32))
}

/// Which elements' end points sit on a straight part at least [`SNAP_FROM`] long running across the screen (their y
/// snaps) and which on one running down it (their x snaps); `ends` are the end points on the screen. A closing part
/// joins a subpath's last point to its start.
fn snap_marks(elements: &[PathEl], ends: &[Option<Point>]) -> (Vec<bool>, Vec<bool>) {
    const LEVEL: f64 = 1e-3;
    let mut across = vec![false; elements.len()];
    let mut down = vec![false; elements.len()];
    let mut mark = |from: usize, to: usize, a: Point, b: Point| {
        for (marks, delta, length) in [(&mut across, (b.y - a.y).abs(), (b.x - a.x).abs()), (&mut down, (b.x - a.x).abs(), (b.y - a.y).abs())] {
            if delta <= LEVEL && length >= SNAP_FROM {
                for i in [from, to] {
                    if let Some(m) = marks.get_mut(i) {
                        *m = true;
                    }
                }
            }
        }
    };
    let (mut start, mut last) = (None::<usize>, None::<usize>);
    for (i, el) in elements.iter().enumerate() {
        match el {
            PathEl::MoveTo(_) => start = Some(i),
            PathEl::LineTo(_) => {
                if let (Some(prev), Some(Some(a)), Some(Some(b))) = (last, last.and_then(|p| ends.get(p)), ends.get(i)) {
                    mark(prev, i, *a, *b);
                }
            }
            PathEl::ClosePath => {
                if let (Some(s), Some(prev)) = (start, last)
                    && let (Some(Some(a)), Some(Some(b))) = (ends.get(prev), ends.get(s))
                {
                    mark(prev, s, *a, *b);
                }
            }
            PathEl::QuadTo(..) | PathEl::CurveTo(..) => {}
        }
        if !matches!(el, PathEl::ClosePath) {
            last = Some(i);
        } else {
            last = start;
        }
    }
    (across, down)
}

/// While tuning with bold text: the user width to stroke an outline glyph's `outline` with, drawn through
/// `transform`, so it comes out that much bolder; `None` for a glyph too large to need it.
pub(crate) fn bold_outline_width(outline: &BezPath, transform: Affine) -> Option<f32> {
    let tuning = current().filter(|t| t.text_bold > 0.0)?;
    let screen = to_screen(transform, tuning.grid);
    let height = screen.transform_rect_bbox(kurbo::Shape::bounding_box(outline)).height();
    let scale = factor(screen);
    if !(height.is_finite() && height > 0.0 && height <= BOLD_UP_TO && scale.is_finite() && scale > 0.0) {
        return None;
    }
    Some((tuning.text_bold / scale) as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(a: (f64, f64), b: (f64, f64)) -> BezPath {
        let mut p = BezPath::new();
        p.move_to(a);
        p.line_to(b);
        p
    }

    #[test]
    fn nothing_changes_without_tuning() {
        assert!(snapped_stroke(&line((0.0, 0.3), (10.0, 0.3)), Affine::IDENTITY, 0.0).is_none());
        assert!(screen_factor(&Affine::IDENTITY).is_none());
    }

    #[test]
    fn a_hairline_across_lands_on_a_pixel_centre() {
        let tuning = ScreenTuning { snap_strokes: true, ..ScreenTuning::default() };
        let (path, width) =
            with_screen_tuning(Some(tuning), || snapped_stroke(&line((0.0, 10.3), (40.0, 10.3)), Affine::scale(2.0), 0.0)).expect("snapped");
        assert_eq!(width, 0.5, "one screen pixel at two pixels a unit");
        let ys: Vec<f64> = path.elements().iter().filter_map(|e| e.end_point()).map(|p| p.y * 2.0).collect();
        assert!(ys.iter().all(|y| (*y - 20.5).abs() < 1e-9), "{ys:?}");
    }

    #[test]
    fn a_slanted_line_is_stroked_as_it_is() {
        let tuning = ScreenTuning { snap_strokes: true, ..ScreenTuning::default() };
        let slanted = line((0.0, 0.3), (10.0, 5.7));
        assert!(with_screen_tuning(Some(tuning), || snapped_stroke(&slanted, Affine::IDENTITY, 0.5)).is_none());
    }

    /// A letter drawn as lines keeps its strokes where they are: snapped, short strokes fill a small letter in.
    #[test]
    fn short_strokes_are_stroked_as_they_are() {
        let tuning = ScreenTuning { snap_strokes: true, ..ScreenTuning::default() };
        let mut letter = line((1.3, 1.3), (1.3, 7.3));
        letter.line_to((4.3, 7.3));
        assert!(with_screen_tuning(Some(tuning), || snapped_stroke(&letter, Affine::IDENTITY, 0.3)).is_none());
        let long = line((1.3, 1.3), (1.3, 1.3 + SNAP_FROM));
        assert!(with_screen_tuning(Some(tuning), || snapped_stroke(&long, Affine::IDENTITY, 0.3)).is_some(), "a long one snaps");
    }

    #[test]
    fn stripes_count_three_device_pixels_a_screen_pixel() {
        let tuning = ScreenTuning { grid: [3.0, 1.0], snap_strokes: true, ..ScreenTuning::default() };
        let stretched = Affine::scale_non_uniform(6.0, 2.0);
        let (path, width) = with_screen_tuning(Some(tuning), || snapped_stroke(&line((10.3, 0.0), (10.3, 40.0)), stretched, 0.0)).expect("snapped");
        assert_eq!(width, 0.5, "one screen pixel");
        let xs: Vec<f64> = path.elements().iter().filter_map(|e| e.end_point()).map(|p| p.x * 2.0).collect();
        assert!(xs.iter().all(|x| (*x - 20.5).abs() < 1e-9), "screen x on a pixel centre: {xs:?}");
        assert_eq!(with_screen_tuning(Some(tuning), || screen_factor(&stretched)), Some(2.0));
    }

    #[test]
    fn the_tuning_is_restored_after_a_render() {
        let tuning = ScreenTuning { snap_strokes: true, ..ScreenTuning::default() };
        with_screen_tuning(Some(tuning), || assert_eq!(current(), Some(tuning)));
        assert_eq!(current(), None);
    }
}
