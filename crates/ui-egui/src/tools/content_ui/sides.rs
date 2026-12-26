//! PdfCraft JA: the left and right sides of the selected added text's frame. A drag of one, from a few pixels outside or
//! inside it, changes the text's width. The frame itself (`item_controls`) has handles at its corners only: one in the
//! middle of the top or bottom would cover the middle of a single line, which moves it.

use craft::behavior::CursorIcon;
use craft::behavior::hit::HitShape;
use craft::behavior::press::PressPhase;
use craft::pages::ui::PlacedPage;
use egui::Rect;
use pdfcraft_engine::{Added, AddedContent, Document, Edit};

use super::{ContentView, PageFrame, Preview, added_press, on_page};
use crate::canvas::PageSession;
use crate::canvas::page_parts::{Owner, PageLayer, PagePart, PagePress};
use crate::edit_text_ui::RESIZE_REACH;

/// The narrowest a side makes the text, in page points.
const LEAST: f64 = 4.0;

/// The left (0) and right (1) side of text shown at `r` (screen): as far out as in, and inside at most a quarter across.
fn bands(r: Rect) -> [Rect; 2] {
    let inside = RESIZE_REACH.min(r.width() / 4.0);
    let mut left = r.expand2(egui::vec2(RESIZE_REACH, 2.0));
    let mut right = left;
    left.max.x = r.min.x + inside;
    right.min.x = r.max.x - inside;
    [left, right]
}

/// `r` (display space) with its left (0) or right (1) side moved by `dx`, never past the other one.
fn stretched(mut r: [f64; 4], side: usize, dx: f64) -> [f64; 4] {
    if side == 0 {
        r[0] = (r[0] + dx).min(r[2] - LEAST);
    } else {
        r[2] = (r[2] + dx).max(r[0] + LEAST);
    }
    r
}

/// The parts of the sides of the text selected among `items`, the added content of `frame`'s page.
pub(super) fn parts(cv: &ContentView, items: &[(usize, &Added)], frame: &PageFrame, placed: &PlacedPage) -> Vec<PagePart> {
    let typing = |index: usize| cv.draft.as_ref().is_some_and(|d| d.page == frame.page && d.index == Some(index));
    let Some((_, index)) = cv.selected.filter(|(page, index)| *page == frame.page && !typing(*index)) else { return Vec::new() };
    let Some((_, item)) = items.iter().find(|(i, a)| *i == index && matches!(a.content, AddedContent::Text(_))) else { return Vec::new() };
    let bands = bands(frame.screen_rect(item.content.rect()));
    let part = |(side, band): (usize, Rect)| {
        let band = band.intersect(placed.rect);
        let part = PagePart::new(Owner::AddedSide { index, side }, frame.page, HitShape::Rect(band), PageLayer::Handle);
        band.is_positive().then(|| part.cursor(CursorIcon::ResizeHorizontal))
    };
    bands.into_iter().enumerate().filter_map(part).collect()
}

/// A press on side `side` of added text `index`: a drag shows the text's new width and its release applies it. A click
/// on the text is the text's own.
pub(crate) fn press(
    session: &mut PageSession,
    doc: &Document,
    pages: &[PlacedPage],
    press: &PagePress,
    (index, side): (usize, usize),
    edit_on_click: bool,
) -> Option<Edit> {
    let page = press.page;
    let (_, item) = on_page(doc.added(), page).into_iter().find(|(i, _)| *i == index)?;
    let frame = PageFrame::of_page(pages, &doc.info, page)?;
    let applied = item.content.rect();
    let to = |from, pos| stretched(applied, side, frame.display(pos)[0] - frame.display(from)[0]);
    match press.phase {
        PressPhase::DragStart { start, pos, .. } | PressPhase::Drag { start, pos, .. } => {
            session.content.preview = Some(Preview { page, index, rect: to(start.origin, pos), resizing: true });
            None
        }
        PressPhase::Release { start, pos, click: false, .. } => {
            session.content.preview = None;
            let moved = (pos.x - start.origin.x).abs() >= 1.0;
            moved.then(|| Edit::UpdateContent { page, index, content: item.content.with_rect(to(start.origin, pos)) })
        }
        PressPhase::Release { start, click: true, .. } if !frame.screen_rect(applied).expand(2.0).contains(start.origin) => {
            session.content.preview = None;
            None
        }
        PressPhase::Release { click: true, .. } | PressPhase::Cancel { .. } => {
            added_press(session, doc, pages, &PagePress { owner: Owner::Added { index }, ..*press }, edit_on_click)
        }
        _ => None,
    }
}
