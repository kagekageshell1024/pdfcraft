//! PdfCraft JA: where a press on the selected comment resizes it rather than moves it.
//!
//! The framework's tool resizes only within the press slop (3 points) of one of the eight handles, less than a handle
//! is drawn large, and moves the comment from everywhere else on it; and the page's part showed the resize arrow
//! within 8 points, so a press under the arrow often moved the comment. Here the whole frame resizes: a side along
//! its length and a corner round its handle, from a band that reaches outside the frame and a little inside it. The
//! cursor and the press both ask [`handle_at`], so the arrow shows exactly where a press resizes.
//!
//! The tool itself is unchanged: a press in the band is handed to it as a press on the handle, and the rest of the
//! gesture is shifted by the same distance ([`Grab::offset`]), so the frame doesn't jump to the pointer.

use craft::behavior::kurbo::{Point, Rect};
use craft::behavior::{Cursor, CursorIcon};
use craft::review::annotate::{AnnotationHandle, AnnotationHit, box_handle_point, handles, hit};
use craft::review::ui::AnnotateTool;
use craft::review::{Annotation as Marked, AnnotationTool};

/// How far outside the frame, and round the end of a line, a press resizes, in screen points.
const OUTSIDE: f64 = 8.0;
/// How far inside the frame a press resizes; the middle half of a small comment always moves it.
const INSIDE: f64 = 6.0;
/// How far along a side its corners reach.
const CORNER: f64 = 12.0;
/// The framework's press slop (`size.hit.slop`), within which its own rules pick handles and bodies.
pub(super) const SLOP: f32 = 3.0;

/// A resize under way that began in the band.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Grab {
    /// From where the pointer pressed to the handle it took, on screen.
    pub(super) offset: egui::Vec2,
    /// The cursor kept until the release, wherever the pointer goes.
    pub(crate) icon: CursorIcon,
}

/// The side of the span `low..high` that `at` is near: -1 the low one, 1 the high one, 0 neither. The band reaches
/// `outside` the span and `inside` it, but never past a quarter of it.
fn near(at: f64, (low, high): (f64, f64), outside: f64, inside: f64) -> i8 {
    let inside = inside.min((high - low) / 4.0);
    let (to_low, to_high) = ((at - low).abs(), (at - high).abs());
    if to_low <= to_high {
        if at >= low - outside && at <= low + inside { -1 } else { 0 }
    } else if at <= high + outside && at >= high - inside {
        1
    } else {
        0
    }
}

/// The box handle a press at `at` takes on the frame `rect`, with `px` document units to a screen point.
fn box_handle(rect: Rect, at: Point, px: f64) -> Option<(i8, i8)> {
    let (outside, inside, corner) = (OUTSIDE * px, INSIDE * px, CORNER * px);
    let (across, down) = ((rect.x0, rect.x1), (rect.y0, rect.y1));
    if !rect.inflate(outside, outside).contains(at) {
        return None;
    }
    match (near(at.x, across, outside, inside), near(at.y, down, outside, inside)) {
        (0, 0) => None,
        // On a side: near its end it is the corner's.
        (0, hy) => Some((near(at.x, across, outside, corner), hy)),
        (hx, 0) => Some((hx, near(at.y, down, outside, corner))),
        both => Some(both),
    }
}

/// The nearest of the point handles (a line's ends, a callout's tip and knee) within reach of `at`. Close points share
/// the distance between them, so a short line can still be moved by its middle.
fn point_handle(points: &[(AnnotationHandle, Point)], at: Point, px: f64) -> Option<(AnnotationHandle, Point)> {
    let away = |p: Point| (p - at).hypot();
    let &(handle, point) = points.iter().min_by(|a, b| away(a.1).total_cmp(&away(b.1)))?;
    let next = points.iter().filter(|(h, _)| *h != handle).map(|(_, p)| (*p - point).hypot()).fold(f64::INFINITY, f64::min);
    (away(point) <= (OUTSIDE * px).min(next / 3.0)).then_some((handle, point))
}

/// Whether another comment lies at `at`, just outside the frame of `selected`: a press there is that comment's, unless
/// it is one that `selected` lies wholly on (a text box on a rectangle).
fn on_another(all: &[Marked], selected: &Marked, at: Point, icon_side: f64) -> bool {
    let frame = selected.rect.abs();
    let under = |other: &Marked| other.rect.abs().union(frame) == other.rect.abs();
    let there = |other: &Marked| hit(std::slice::from_ref(other), &[], at, 0.0, icon_side).is_some();
    !frame.contains(at) && all.iter().any(|other| other.id != selected.id && !under(other) && there(other))
}

/// The handle of the selected comment that a press at the document point `at` takes, and where it sits. `px` is a
/// screen point in document units and `icon_side` a marker's side. `None` leaves the press to the framework's rules, as
/// with several comments selected, which a drag moves together.
pub(super) fn handle_at(annotate: &AnnotateTool, at: Point, px: f64, icon_side: f64) -> Option<(AnnotationHandle, Point)> {
    let [id] = annotate.selected.as_slice() else { return None };
    if annotate.tool != AnnotationTool::Select {
        return while_drawing(annotate, at, px, icon_side);
    }
    let selected = annotate.annotations.iter().find(|a| a.id == *id)?;
    let (boxes, points): (Vec<_>, Vec<_>) = handles(selected).into_iter().partition(|(handle, _)| matches!(handle, AnnotationHandle::Box(..)));
    let found = point_handle(&points, at, px).or_else(|| {
        let side = (!boxes.is_empty()).then(|| box_handle(selected.rect.abs(), at, px)).flatten()?;
        Some((AnnotationHandle::Box(side.0, side.1), box_handle_point(selected.rect, side)))
    })?;
    // The handle itself is the selected comment's even there: the framework takes it within the slop.
    let on_handle = matches!(hit(&annotate.annotations, &[*id], at, f64::from(SLOP) * px, icon_side), Some(AnnotationHit::Handle(..)));
    (on_handle || !on_another(&annotate.annotations, selected, at, icon_side)).then_some(found)
}

/// With a drawing tool, only round the eight handles: elsewhere along the frame a press draws. The framework's own rule
/// for when they answer at all shows in the cursor it gives.
fn while_drawing(annotate: &AnnotateTool, at: Point, px: f64, icon_side: f64) -> Option<(AnnotationHandle, Point)> {
    let reach = OUTSIDE * px;
    let Some(AnnotationHit::Handle(id, handle @ AnnotationHandle::Box(hx, hy))) =
        hit(&annotate.annotations, &annotate.selected, at, reach, icon_side)
    else {
        return None;
    };
    if !matches!(annotate.cursor_at(at, reach, icon_side), Cursor::System(shown) if shown == icon(handle)) {
        return None;
    }
    let selected = annotate.annotations.iter().find(|a| a.id == id)?;
    Some((handle, box_handle_point(selected.rect, (hx, hy))))
}

/// The cursor over `handle`, as the framework's tool shows it.
pub(super) fn icon(handle: AnnotationHandle) -> CursorIcon {
    match handle {
        AnnotationHandle::Box(0, _) => CursorIcon::ResizeVertical,
        AnnotationHandle::Box(_, 0) => CursorIcon::ResizeHorizontal,
        AnnotationHandle::Box(-1, -1) | AnnotationHandle::Box(1, 1) => CursorIcon::ResizeNwSe,
        AnnotationHandle::Box(..) => CursorIcon::ResizeNeSw,
        AnnotationHandle::Point(_) => CursorIcon::Crosshair,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: Rect = Rect::new(100.0, 100.0, 300.0, 200.0);

    /// Each side resizes along its whole length, from just outside the frame and just inside it, and each corner round
    /// its handle; the middle moves the comment, and far outside is not its.
    #[test]
    fn the_whole_frame_resizes_and_the_middle_moves() {
        let at = |x: f64, y: f64| box_handle(FRAME, Point::new(x, y), 1.0);
        for out in [-6.0, 0.0, 4.0] {
            assert_eq!(at(100.0 + out, 130.0), Some((-1, 0)), "the left side, off its handle, {out}");
            assert_eq!(at(300.0 - out, 130.0), Some((1, 0)), "the right side, {out}");
            assert_eq!(at(150.0, 100.0 + out), Some((0, -1)), "the top, {out}");
            assert_eq!(at(150.0, 200.0 - out), Some((0, 1)), "the bottom, {out}");
            assert_eq!(at(100.0 + out, 100.0 + out), Some((-1, -1)), "a corner, {out}");
            assert_eq!(at(300.0 - out, 100.0 + out), Some((1, -1)), "another corner, {out}");
        }
        assert_eq!(at(150.0, 150.0), None, "inside, it moves");
        assert_eq!(at(80.0, 150.0), None, "far outside");
        // The band is as wide on screen at any zoom: at 4 document units to a point it reaches further in the document.
        assert_eq!(box_handle(FRAME, Point::new(80.0, 150.0), 4.0), Some((-1, 0)));
    }

    /// A comment one line high, or smaller on screen than the band, still moves by its middle.
    #[test]
    fn a_small_comment_still_moves_by_its_middle() {
        for side in [4.0, 10.0, 14.0] {
            let small = Rect::new(0.0, 0.0, side * 3.0, side);
            assert_eq!(box_handle(small, small.center(), 1.0), None, "{side}");
            assert_eq!(box_handle(small, Point::new(side * 1.5, -2.0), 1.0), Some((0, -1)), "{side}");
        }
        let ends = [(AnnotationHandle::Point(0), Point::new(0.0, 0.0)), (AnnotationHandle::Point(1), Point::new(12.0, 0.0))];
        assert_eq!(point_handle(&ends, Point::new(6.0, 0.0), 1.0), None, "a short line moves by its middle");
        assert_eq!(point_handle(&ends, Point::new(-3.0, 0.0), 1.0), Some(ends[0]));
    }
}
