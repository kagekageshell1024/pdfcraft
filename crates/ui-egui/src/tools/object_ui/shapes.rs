//! PdfCraft JA: the lines, boxes and filled areas a page draws itself, selected in Edit a PDF with a click, with Shift or
//! ⌘ and a click, or with an area drawn round them, then moved, copied and deleted as the other objects are.
//!
//! What lies over them takes a press first: text, pictures and added content. A drag moves a shape once it is selected;
//! begun on one that isn't, it draws a selection area, so a dense drawing is not pulled apart by accident.

use super::*;
use pdfcraft_engine::{PageShape, shape_at};
use std::sync::Arc;

/// How far from a line the pointer still picks it, in screen points.
const REACH: f32 = 4.0;
/// Corners an outline on screen has at most: a larger one shows, and takes a press, as its box.
const MAX_CORNERS: usize = 4_000;
/// Pages whose shapes are kept at hand.
const MAX_PAGES: usize = 4;

impl ObjectSelection {
    /// The shapes of `page` in drawing order; none when its content can't be read.
    fn page_shapes(&mut self, doc: &Document, page: usize) -> Arc<Vec<PageShape>> {
        if self.shapes.len() >= MAX_PAGES && !self.shapes.contains_key(&page) {
            self.shapes.clear();
        }
        Arc::clone(self.shapes.entry(page).or_insert_with(|| Arc::new(doc.page_shapes(page).unwrap_or_default())))
    }

    /// The shape `target` names on `page`, when that page's shapes are at hand.
    fn shape(&self, page: usize, target: ObjectTarget) -> Option<&PageShape> {
        let shapes = self.shapes.get(&page).filter(|_| target.kind == ObjectKind::Shape)?;
        shapes.binary_search_by_key(&target.index, |shape| shape.index).ok().and_then(|at| shapes.get(at))
    }

    /// The shape `target` names on `page` as an object, after an edit: a move keeps its number.
    pub(super) fn shape_object(&mut self, doc: &Document, page: usize, target: ObjectTarget) -> Option<EditableObject> {
        self.page_shapes(doc, page);
        self.shape(page, target).map(PageShape::object)
    }

    /// The shapes of `page` as objects, unless there are more than `most`.
    pub(super) fn shape_objects(&mut self, doc: &Document, page: usize, most: usize) -> Vec<EditableObject> {
        let shapes = self.page_shapes(doc, page);
        if shapes.len() > most { Vec::new() } else { shapes.iter().map(PageShape::object).collect() }
    }

    /// The shapes of `page` that lie wholly in `area` (screen): a page's frame is not taken with what is inside it.
    pub(super) fn shapes_in(&mut self, doc: &Document, info: &DocInfo, page: usize, xf: &PageXform, area: Rect) -> Vec<EditableObject> {
        let shapes = self.page_shapes(doc, page);
        shapes.iter().filter(|shape| area.contains_rect(xf.user_rect_f64(info, page, shape.rect))).map(PageShape::object).collect()
    }
}

/// The shape under `p` (screen) on `page`.
pub(super) fn under(session: &mut PageSession, doc: &Document, info: &DocInfo, page: usize, xf: &PageXform, p: Pos2) -> Option<EditableObject> {
    let sheet = info.pages.get(page)?;
    let user = |p: Pos2| {
        let (x, y) = xf.screen_to_view(p);
        sheet.view_to_user_f64(f64::from(x), f64::from(y))
    };
    let (at, beside) = (user(p), user(p + Vec2::new(REACH, 0.0)));
    let reach = (beside[0] - at[0]).hypot(beside[1] - at[1]);
    let shapes = session.objects.page_shapes(doc, page);
    let index = shape_at(&shapes, at, reach, sheet.crop.map(f64::from))?;
    session.objects.shape(page, ObjectTarget { kind: ObjectKind::Shape, index }).map(PageShape::object)
}

/// The corners of `shape` on screen, subpath by subpath; `None` when there are too many to draw one by one.
fn corners(xf: &PageXform, info: &DocInfo, page: usize, shape: &PageShape) -> Option<Vec<Vec<Pos2>>> {
    if shape.outline.iter().map(Vec::len).sum::<usize>() > MAX_CORNERS {
        return None;
    }
    let sheet = info.pages.get(page)?;
    let screen = |[x, y]: &[f64; 2]| {
        let [x, y] = sheet.user_to_view_f64(*x, *y);
        xf.norm_to_screen(x as f32 / xf.pw, y as f32 / xf.ph)
    };
    Some(shape.outline.iter().map(|line| line.iter().map(screen).collect()).collect())
}

/// The outline of the selected `object` in document units, moved by `offset` (screen): a shape's own path, else `None`.
pub(super) fn outline(
    body: &PageBody<'_>,
    objects: &ObjectSelection,
    xf: &PageXform,
    info: &DocInfo,
    page: usize,
    object: &EditableObject,
    offset: Vec2,
) -> Option<BezPath> {
    path(body, &corners(xf, info, page, objects.shape(page, object.target)?)?, offset)
}

fn path(body: &PageBody<'_>, lines: &[Vec<Pos2>], offset: Vec2) -> Option<BezPath> {
    let mut path = BezPath::new();
    for line in lines {
        let mut points = line.iter().map(|p| body.view.to_doc(*p + offset));
        if let Some(first) = points.next() {
            path.move_to(first);
            points.for_each(|p| path.line_to(p));
        }
    }
    (!path.elements().is_empty()).then_some(path)
}

/// The outlines of the selected shapes over the pages: dashed and of medium width in the accent colour. A thin line of
/// the outline's own lies hidden on a hairline of a drawing.
pub(super) fn selected_outlines(ui: &mut Ui, body: &PageBody<'_>, paths: &[BezPath]) {
    if paths.is_empty() {
        return;
    }
    let label = if crate::i18n::current().code() == "ja" { "選択中の図形" } else { "Selected shapes" };
    SelectionOutline::dashed(label, paths).color(accent_ink(ui, 1.0)).show_at(ui, body.rect);
}

/// Where a press takes hold of the selected `object` when it is a shape: its line, and its inside when that is painted. Its
/// box would hold every press on what a frame or a slanting line goes round.
pub(super) fn hit_shape(objects: &ObjectSelection, xf: &PageXform, info: &DocInfo, page: usize, object: &EditableObject) -> Option<HitShape> {
    let shape = objects.shape(page, object.target)?;
    let points: Vec<Pos2> = corners(xf, info, page, shape)?.into_iter().flatten().collect();
    let crop = info.pages.get(page)?.crop.map(f64::from);
    Some(if shape.takes_inside(crop) && points.len() > 2 { HitShape::Polygon(points) } else { HitShape::polyline_within(points, false, REACH) })
}

/// The outline of the shape under the pointer, where no other part of the page is: what a click would select.
pub(crate) fn hover_outline(ui: &mut Ui, body: &PageBody<'_>, session: &mut PageSession, doc: &Document, info: &DocInfo, geo: PageGeometry<'_>) {
    if session.objects.input_blocked() || session.line_editor.is_some() || session.content.draft.is_some() || !ui.rect_contains_pointer(body.rect) {
        return;
    }
    let Some(p) = ui.input(|i| i.pointer.hover_pos().filter(|_| !i.pointer.any_down())) else { return };
    let Some(placed) = body.pages.iter().find(|placed| placed.rect.contains(p)) else { return };
    let (page, xf) = (placed.page, geo.xform_of(placed));
    let Some(object) = under(session, doc, info, page, &xf, p) else { return };
    if session.objects.page == Some(page) && session.objects.selected.iter().any(|o| o.target == object.target) {
        return;
    }
    if let Some(path) = outline(body, &session.objects, &xf, info, page, &object, Vec2::ZERO) {
        let label = if crate::i18n::current().code() == "ja" { "図形" } else { "Shape" };
        SelectionOutline::faint(label, &[path]).color(accent_ink(ui, 0.9)).show_at(ui, body.rect);
    }
}
