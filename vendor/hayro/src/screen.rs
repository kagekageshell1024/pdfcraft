//! PdfCraft JA patch: screen tuning for drawings (docs/my-fork/drawing-display.md in PdfCraft).
//!
//! Set for one render on its thread by [`with_screen_tuning`]; with none set, nothing here changes a pixel, so
//! print, export and every other render draw as before.
//!
//! - Thin strokes are kept at least one *screen* pixel wide. A picture drawn more finely along one axis for an LCD
//!   panel's stripes counts its device pixels per screen pixel in [`ScreenTuning::grid`]; without this, the minimum
//!   width of one device pixel came out a third of a screen pixel, and hairlines faded. A stroke made wider so has
//!   flat ends ([`widened_cap`]): round or square ends grown with it shortened the gaps of dotted lines drawn as
//!   short strokes, until they ran together.
//! - Thin strokes that run across or down the screen are snapped to whole screen pixels (the idea of the PDF's
//!   automatic stroke adjustment, ISO 32000-2 §10.7.5): their width rounded to whole pixels, their position to
//!   pixel centres (odd widths) or pixel edges (even widths), so a hairline is one solid pixel rather than two grey
//!   ones. Slanted and curved parts keep their shape. The ends of straight parts at least [`SNAP_FROM`] screen
//!   pixels long snap one by one. A stroke with none along an axis moves along it as a whole instead, by as much as
//!   its longest straight part along it needs: drawings often draw their text as short strokes, and snapped one by
//!   one, their letters fill in.
//! - A thin rectangle filled as a rule (the lines of a table made by a web browser are such fills, not strokes) is
//!   moved onto the screen's pixels likewise ([`snapped_rule`]): one thinner than a pixel into the one row or column
//!   of pixels its middle is in, keeping its thickness, so it stays as light as it was but is one row rather than two
//!   fainter ones; a thicker one to a whole number of pixels between pixel edges.
//! - Small outline glyphs are drawn a little bolder, by stroking their outline after filling it.
//! - Outline glyphs are fitted to the screen's pixels (`hint`), or small ones drawn from their font's own pixel glyphs
//!   (`pixel_glyphs`).
//! - The grey edge pixels of small outline glyphs and of thin strokes are drawn darker (vello_cpu's coverage curve),
//!   so thin letter strokes and thin lines get a dark core without growing; the faint fringe of a thin stroke is drawn
//!   fainter still, so its edges look sharper. Text, and strokes small enough to be letters drawn as lines, follow
//!   the text contrast; longer lines, and single straight strokes (the dashes of a dotted line), follow a contrast of
//!   their own, so a drawing can keep thin lines light.

use std::cell::Cell;

use kurbo::{Affine, BezPath, PathEl, Point, Rect, Shape, Vec2};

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
    /// With `hint_text`: fit their widths too, so the strokes down a letter land on whole pixels as well (`hint`).
    pub hint_both_axes: bool,
    /// Draw small glyphs from their font's own pixel glyphs where it has them for the size (`pixel_glyphs`).
    pub bitmap_text: bool,
    /// How much darker the edge pixels of small outline glyphs are drawn: a pixel covered `a` (0 to 1) is painted as
    /// covered `a·(1 + k)/(1 + k·a)` ([`contrast_curve`]); thin strokes small enough to be letters ([`letter_like`])
    /// get half of it through [`line_curve`]; 0 draws them as they are.
    pub text_contrast: f64,
    /// How much darker the edge pixels of other thin strokes are drawn, through [`line_curve`]: their core darker,
    /// their faint fringe fainter; 0 draws them as they are.
    pub line_contrast: f64,
}

impl Default for ScreenTuning {
    fn default() -> Self {
        Self {
            grid: [1.0, 1.0],
            snap_strokes: false,
            text_bold: 0.0,
            hint_text: false,
            hint_both_axes: false,
            bitmap_text: false,
            text_contrast: 0.0,
            line_contrast: 0.0,
        }
    }
}

/// Widest stroke snapped, in screen pixels: wider ones gain nothing visible and keep their exact geometry.
const SNAP_UP_TO: f64 = 3.0;
/// Shortest straight part snapped, in screen pixels: shorter ones are mostly the strokes of letters drawn as lines.
const SNAP_FROM: f64 = 8.0;
/// Tallest glyph made bolder or darker, in screen pixels: larger text is already solid.
const BOLD_UP_TO: f64 = 24.0;
/// The coverage below which a thin stroke's pixel is its fringe, drawn fainter rather than darker ([`line_curve`]).
const FRINGE: f64 = 0.25;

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

/// While tuning with snapping on: `path` (stroked `line_width` user units wide through `transform`) moved onto the
/// screen's pixel grid, and the line width that is a whole number of screen pixels; `None` to stroke it as it is, as
/// one with no straight part across or down the screen is. Along each axis, the ends of the straight parts at least
/// [`SNAP_FROM`] screen pixels long snap one by one; with none, the whole path moves by as much as its longest
/// straight part along that axis needs.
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
    let parts = straight_parts(&elements, &ends);
    let (across, down) = snap_marks(&parts, elements.len());
    let snap = |v: f64| if pixels % 2.0 == 1.0 { v.floor() + 0.5 } else { v.round() };
    // Along an axis with no long part, the path moves as a whole, by where its longest straight part along that axis
    // snaps to: its shape is kept, so short strokes (letters drawn as lines, ticks, small symbols) land on the pixels
    // without their strokes running into one another.
    let (snap_y, snap_x) = (across.contains(&true), down.contains(&true));
    let dy = if snap_y { None } else { longest(&parts, true).map(|y| snap(y) - y) };
    let dx = if snap_x { None } else { longest(&parts, false).map(|x| snap(x) - x) };
    if !snap_y && !snap_x && dx.is_none() && dy.is_none() {
        return None;
    }
    let shift = Vec2::new(dx.unwrap_or(0.0), dy.unwrap_or(0.0));
    let shifted = |p: Point| back * (screen * p + shift);
    let mut out = BezPath::new();
    for (i, el) in elements.iter().enumerate() {
        let moved = |p: Point| {
            let mut s = screen * p + shift;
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
            PathEl::QuadTo(c, p) => PathEl::QuadTo(shifted(c), moved(p)),
            PathEl::CurveTo(c1, c2, p) => PathEl::CurveTo(shifted(c1), shifted(c2), moved(p)),
            PathEl::ClosePath => PathEl::ClosePath,
        });
    }
    Some((out, (pixels / scale) as f32))
}

/// While tuning with snapping on: `path`, when it is one rectangle filled across or down the screen no more than
/// [`SNAP_UP_TO`] screen pixels thick and at least [`SNAP_FROM`] long (a rule drawn as a fill), moved onto the
/// screen's pixel grid; `None` to fill it as it is. Only its thin side moves, by less than a pixel. Thinner than a
/// pixel, it goes into the row or column of pixels its middle is in, as thick as it was: the same ink in one row.
/// Thicker, it becomes a whole number of pixels thick, between pixel edges.
pub(crate) fn snapped_rule(path: &BezPath, transform: Affine) -> Option<BezPath> {
    let tuning = current().filter(|t| t.snap_strokes)?;
    let screen = to_screen(transform, tuning.grid);
    let [a, b, c, d, _, _] = screen.as_coeffs();
    let (across, down) = (a.hypot(b), c.hypot(d));
    let tolerance = 1e-4 * across.max(down);
    let aligned = (a.abs() <= tolerance && d.abs() <= tolerance) || (b.abs() <= tolerance && c.abs() <= tolerance);
    if !(aligned && across.is_finite() && down.is_finite() && across > 0.0 && down > 0.0) {
        return None;
    }
    let rule = rectangle(path, screen)?;
    let (thin, long) = (rule.width().min(rule.height()), rule.width().max(rule.height()));
    if !(thin > 0.0 && thin <= SNAP_UP_TO && long >= SNAP_FROM) {
        return None;
    }
    let fit = |from: f64, to: f64| {
        let (thick, middle) = (to - from, (from + to) / 2.0);
        if thick < 1.0 {
            let start = middle.floor() + (1.0 - thick) / 2.0;
            (start, start + thick)
        } else {
            let pixels = thick.round();
            let start = (middle - pixels / 2.0).round();
            (start, start + pixels)
        }
    };
    let fitted = if rule.height() <= rule.width() {
        let (y0, y1) = fit(rule.y0, rule.y1);
        Rect::new(rule.x0, y0, rule.x1, y1)
    } else {
        let (x0, x1) = fit(rule.x0, rule.x1);
        Rect::new(x0, rule.y0, x1, rule.y1)
    };
    Some(screen.inverse() * fitted.to_path(0.1))
}

/// The rectangle `path` is on the screen, when it is one closed run of four straight sides across and down it.
fn rectangle(path: &BezPath, screen: Affine) -> Option<Rect> {
    let mut corners = Vec::with_capacity(5);
    for (i, el) in path.elements().iter().enumerate() {
        match *el {
            PathEl::MoveTo(p) if i == 0 => corners.push(screen * p),
            PathEl::LineTo(p) if corners.len() < 5 => corners.push(screen * p),
            PathEl::ClosePath if i + 1 == path.elements().len() => {}
            _ => return None,
        }
    }
    let same = |a: f64, b: f64| (a - b).abs() <= LEVEL;
    // The pen may come back to its start before the path closes.
    if corners.len() == 5 && same(corners[4].x, corners[0].x) && same(corners[4].y, corners[0].y) {
        corners.pop();
    }
    let &[p0, p1, p2, p3] = corners.as_slice() else { return None };
    // Its sides run across and down by turns, either way round.
    let across_first = same(p0.y, p1.y) && same(p1.x, p2.x) && same(p2.y, p3.y) && same(p3.x, p0.x);
    let down_first = same(p0.x, p1.x) && same(p1.y, p2.y) && same(p2.x, p3.x) && same(p3.y, p0.y);
    (across_first || down_first).then(|| Rect::from_points(p0, p2))
}

/// How far a part may lean, in screen pixels, and still run straight across or down the screen.
const LEVEL: f64 = 1e-3;

/// A straight part of a path: the elements at its two ends, and those ends on the screen.
type Part = (usize, usize, Point, Point);

/// The straight parts of a path whose elements are `elements` and whose end points on the screen are `ends`. A
/// closing part joins a subpath's last point to its start.
fn straight_parts(elements: &[PathEl], ends: &[Option<Point>]) -> Vec<Part> {
    let mut parts = Vec::new();
    let (mut start, mut last) = (None::<usize>, None::<usize>);
    for (i, el) in elements.iter().enumerate() {
        match el {
            PathEl::MoveTo(_) => start = Some(i),
            PathEl::LineTo(_) => {
                if let (Some(prev), Some(Some(a)), Some(Some(b))) = (last, last.and_then(|p| ends.get(p)), ends.get(i)) {
                    parts.push((prev, i, *a, *b));
                }
            }
            PathEl::ClosePath => {
                if let (Some(s), Some(prev)) = (start, last)
                    && let (Some(Some(a)), Some(Some(b))) = (ends.get(prev), ends.get(s))
                {
                    parts.push((prev, s, *a, *b));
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
    parts
}

/// Which of `count` elements' end points sit on one of `parts` at least [`SNAP_FROM`] long running across the screen
/// (their y snaps) and which on one running down it (their x snaps).
fn snap_marks(parts: &[Part], count: usize) -> (Vec<bool>, Vec<bool>) {
    let mut across = vec![false; count];
    let mut down = vec![false; count];
    for &(from, to, a, b) in parts {
        for (marks, delta, length) in [(&mut across, (b.y - a.y).abs(), (b.x - a.x).abs()), (&mut down, (b.x - a.x).abs(), (b.y - a.y).abs())] {
            if delta <= LEVEL && length >= SNAP_FROM {
                for i in [from, to] {
                    if let Some(m) = marks.get_mut(i) {
                        *m = true;
                    }
                }
            }
        }
    }
    (across, down)
}

/// Where the longest of `parts` running across the screen lies down it (`across`), or where the longest running down
/// it lies across it; `None` when none runs that way.
fn longest(parts: &[Part], across: bool) -> Option<f64> {
    parts
        .iter()
        .filter_map(|&(_, _, a, b)| {
            let (delta, length, at) =
                if across { ((b.y - a.y).abs(), (b.x - a.x).abs(), (a.y + b.y) / 2.0) } else { ((b.x - a.x).abs(), (b.y - a.y).abs(), (a.x + b.x) / 2.0) };
            (delta <= LEVEL && length > LEVEL).then_some((length, at))
        })
        .max_by(|p, q| p.0.total_cmp(&q.0))
        .map(|(_, at)| at)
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

/// While tuning with text contrast: the coverage curve to fill an outline glyph's `outline`, drawn through
/// `transform`, with (`vello_cpu::with_coverage_curve`); `None` for a glyph too large to need it.
pub(crate) fn glyph_coverage_curve(outline: &BezPath, transform: Affine) -> Option<[u8; 256]> {
    let tuning = current().filter(|t| t.text_contrast > 0.0 && t.text_contrast.is_finite())?;
    let screen = to_screen(transform, tuning.grid);
    let height = screen.transform_rect_bbox(kurbo::Shape::bounding_box(outline)).height();
    if !(height.is_finite() && height > 0.0 && height <= BOLD_UP_TO) {
        return None;
    }
    Some(contrast_curve(tuning.text_contrast))
}

/// While tuning with contrast: the coverage curve to stroke `path` `line_width` wide, drawn through `transform`, with:
/// for a stroke of text (`is_text`) [`contrast_curve`] at the text contrast, as glyphs get; for one small enough to be
/// letters drawn as lines ([`letter_like`]) [`line_curve`] at half the text contrast; for any other [`line_curve`] at
/// the line contrast. `None` for a stroke wider than [`SNAP_UP_TO`] screen pixels, whose core is solid already, or
/// when its contrast is 0.
pub(crate) fn thin_stroke_curve(path: &BezPath, transform: Affine, line_width: f32, is_text: bool) -> Option<[u8; 256]> {
    let tuning = current().filter(|t| t.text_contrast > 0.0 || t.line_contrast > 0.0)?;
    let screen = to_screen(transform, tuning.grid);
    let width = f64::from(line_width.max(0.0)) * factor(screen);
    if !(width.is_finite() && width <= SNAP_UP_TO) {
        return None;
    }
    let usable = |k: f64| (k > 0.0 && k.is_finite()).then_some(k);
    if is_text {
        usable(tuning.text_contrast).map(contrast_curve)
    } else if letter_like(path, screen) {
        usable(tuning.text_contrast / 2.0).map(line_curve)
    } else {
        usable(tuning.line_contrast).map(line_curve)
    }
}

/// Whether `path`, drawn through `screen`, is small enough to be letters drawn as lines or a small symbol: its box is
/// at most [`BOLD_UP_TO`] screen pixels tall or wide (a line of text is long but low), none of its straight parts is
/// longer than that, and it is more than one straight part. A long line, even a thin one, is not; nor is a single
/// short straight stroke, which is as often the dash of a dotted line as a stroke of a letter.
fn letter_like(path: &BezPath, screen: Affine) -> bool {
    let bbox = screen.transform_rect_bbox(kurbo::Shape::bounding_box(path));
    if bbox.width().min(bbox.height()) > BOLD_UP_TO {
        return false;
    }
    let elements: Vec<PathEl> = path.elements().to_vec();
    let ends: Vec<Option<Point>> = elements.iter().map(|el| el.end_point().map(|p| screen * p)).collect();
    let parts = straight_parts(&elements, &ends);
    let curves = elements.iter().filter(|el| matches!(el, PathEl::QuadTo(..) | PathEl::CurveTo(..))).count();
    parts.len() + curves > 1 && parts.iter().all(|&(_, _, a, b)| (b - a).hypot() <= BOLD_UP_TO)
}

/// While tuning: the ends to stroke `path` with, its ends being `cap` and its width `line_width` (in user units)
/// after a thin stroke was made `widened` to the minimum width. A widened stroke has flat ends, so its round or square
/// ends don't grow with its width: the dashes of a dotted line drawn as short strokes keep their length and their
/// gaps. A stroke no longer than its width (a dot) keeps its ends, which are all there is of it.
pub(crate) fn widened_cap(path: &BezPath, cap: kurbo::Cap, widened: bool, line_width: f32) -> kurbo::Cap {
    if !widened || cap == kurbo::Cap::Butt || current().is_none() {
        return cap;
    }
    let bbox = kurbo::Shape::bounding_box(path);
    if bbox.width().max(bbox.height()) > f64::from(line_width) { kurbo::Cap::Butt } else { cap }
}

/// A thin stroke's curve: [`contrast_curve`] over the coverage above [`FRINGE`], so its core comes out darker; below
/// it `FRINGE·(a/FRINGE)²`, so the faint pixels along its sides come out fainter and its edges sharper. Both parts
/// meet at `FRINGE`; a pixel the stroke touches is never left out entirely (at least 1/255), so it covers the same
/// pixels as before.
fn line_curve(k: f64) -> [u8; 256] {
    let mut curve = [0u8; 256];
    for (i, value) in curve.iter_mut().enumerate() {
        let a = i as f64 / 255.0;
        let mapped = if a < FRINGE {
            FRINGE * (a / FRINGE).powi(2)
        } else {
            let x = (a - FRINGE) / (1.0 - FRINGE);
            FRINGE + (1.0 - FRINGE) * x * (1.0 + k) / (1.0 + k * x)
        };
        let level = (mapped * 255.0).round().clamp(0.0, 255.0) as u8;
        *value = if i == 0 { 0 } else { level.max(1) };
    }
    curve
}

/// Coverage `a` (in 255ths) to `a·(1 + k)/(1 + k·a)`: empty stays empty and full stays full; partly covered pixels
/// come out darker, faint ones least.
fn contrast_curve(k: f64) -> [u8; 256] {
    let mut curve = [0u8; 256];
    for (i, value) in curve.iter_mut().enumerate() {
        let a = i as f64 / 255.0;
        *value = (a * (1.0 + k) / (1.0 + k * a) * 255.0).round().clamp(0.0, 255.0) as u8;
    }
    curve
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_contrast_curve_darkens_partly_covered_pixels_only() {
        let curve = contrast_curve(2.0);
        assert_eq!((curve[0], curve[255]), (0, 255));
        assert!(curve[128] > 128 && curve[40] > 40);
        assert!(curve.windows(2).all(|w| w[0] <= w[1]));
    }

    #[test]
    fn letters_drawn_as_lines_are_told_from_long_lines() {
        let mut letter = line((0.0, 0.0), (4.0, 8.0));
        letter.line_to((8.0, 0.0));
        assert!(letter_like(&letter, Affine::IDENTITY));
        assert!(!letter_like(&line((0.0, 0.0), (200.0, 0.0)), Affine::IDENTITY), "a long line");
        assert!(!letter_like(&line((0.0, 0.0), (0.0, 8.0)), Affine::IDENTITY), "a dash");
        assert!(!letter_like(&letter, Affine::scale(10.0)), "the same stroke drawn large");
    }

    #[test]
    fn the_line_curve_fades_the_fringe_and_darkens_the_core() {
        let curve = line_curve(2.0);
        assert_eq!((curve[0], curve[255]), (0, 255));
        assert!(curve[1] >= 1, "a touched pixel stays touched");
        assert!(curve[30] < 30 && curve[128] > 128);
        assert!(curve.windows(2).all(|w| w[0] <= w[1]));
    }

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

    /// A letter drawn as lines moves onto the pixels as a whole: every point by the same step, so its strokes keep
    /// their places to one another (snapped one by one, short strokes fill a small letter in).
    #[test]
    fn short_strokes_move_as_a_whole() {
        let tuning = ScreenTuning { snap_strokes: true, ..ScreenTuning::default() };
        let mut letter = line((1.3, 1.3), (1.3, 7.3));
        letter.line_to((4.3, 7.3));
        letter.curve_to((5.0, 6.0), (5.0, 4.0), (4.3, 3.2));
        let (moved, _) = with_screen_tuning(Some(tuning), || snapped_stroke(&letter, Affine::IDENTITY, 0.3)).expect("moved");
        let points = |p: &BezPath| -> Vec<Point> {
            p.elements().iter().flat_map(|el| match *el {
                PathEl::MoveTo(a) | PathEl::LineTo(a) => vec![a],
                PathEl::QuadTo(a, b) => vec![a, b],
                PathEl::CurveTo(a, b, c) => vec![a, b, c],
                PathEl::ClosePath => vec![],
            }).collect()
        };
        let steps: Vec<_> = points(&letter).iter().zip(points(&moved)).map(|(a, b)| b - *a).collect();
        assert!(steps.iter().all(|s| (*s - kurbo::Vec2::new(0.2, 0.2)).hypot() < 1e-9), "{steps:?}");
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
