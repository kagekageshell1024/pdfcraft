//! PdfCraft JA: the page's own vector artwork in Edit a PDF: the lines, boxes and filled areas its content streams
//! draw themselves, which upstream leaves out of its inventory (only pictures, grouped Form artwork and text are in it).
//!
//! One painted path is one shape, numbered in drawing order, so a CAD drawing lists each of its lines. A path that
//! shows nothing (off the page, clipped away) keeps its number and is not listed, so moving a shape off the page
//! renumbers none of the others. Added content is left out, as from the other inventories.
//!
//! A move rewrites the path's own coordinates, so the operators keep their number and their order. A path that also
//! clips what follows keeps its clip where it was.

use std::collections::{BTreeMap, BTreeSet};

use pdfcraft_content::{Matrix, Op};
use pdfcraft_cos::{Document, ObjRef, Object};

use super::{EditableObject, ObjectKind, ObjectTarget, checked_streams};
use crate::EditError;

/// Shapes listed on one page: past this the later ones are left out, as a page that draws more is no drawing to edit
/// line by line.
const MAX_PAGE_SHAPES: usize = 400_000;
/// The straight pieces one Bézier curve is measured with.
const CURVE_STEPS: u32 = 12;
/// The least half width of a shape's box in points, so a hairline has a box too.
const LEAST_REACH: f64 = 0.05;
/// A filled shape covering this share of the page each way is its background: its inside is no place to pick it.
const BACKGROUND_SHARE: f64 = 0.9;

/// A path the page paints, in the page's user space.
#[derive(Clone, Debug, PartialEq)]
pub struct PageShape {
    /// Its place among the page's shapes: the index of its [`ObjectTarget`].
    pub index: usize,
    /// Its visible box, half the line's width included.
    pub rect: [f64; 4],
    /// Its subpaths, curves as short straight pieces. A closed one ends where it starts.
    pub outline: Vec<Vec<[f64; 2]>>,
    /// Its inside is painted too: with the even-odd rule, or else the nonzero one.
    fill: Option<bool>,
    /// Half the width of its line; `None` when only its inside is painted.
    half_width: Option<f64>,
    /// The matrix its coordinates go through, and its operators: from the first that builds it to the one that paints.
    matrix: Matrix,
    first: usize,
    paint: usize,
    /// It also clips what follows (`W`).
    clips: bool,
}

/// How a point meets a shape.
enum Hit {
    /// This far from its line.
    Line(f64),
    /// Inside its painted area.
    Inside,
}

impl PageShape {
    /// Whether a press inside it picks it: it is painted there and is no background of `page` (its crop box).
    pub fn takes_inside(&self, page: [f64; 4]) -> bool {
        self.fill.is_some() && !self.is_background(page)
    }

    /// The shape as Edit a PDF lists objects.
    pub fn object(&self) -> EditableObject {
        EditableObject {
            target: ObjectTarget { kind: ObjectKind::Shape, index: self.index },
            rect: self.rect,
            content_type: "shape",
            text: None,
        }
    }

    fn hit(&self, [x, y]: [f64; 2], reach: f64) -> Option<Hit> {
        let r = self.rect;
        if x < r[0] - reach || x > r[2] + reach || y < r[1] - reach || y > r[3] + reach {
            return None;
        }
        let pieces = || self.outline.iter().flat_map(|line| line.windows(2)).filter_map(|w| Some((*w.first()?, *w.get(1)?)));
        let away = pieces().map(|(a, b)| distance(a, b, [x, y])).fold(f64::INFINITY, f64::min);
        let away = (away - self.half_width.unwrap_or(0.0)).max(0.0);
        if away <= reach {
            return Some(Hit::Line(away));
        }
        let even_odd = self.fill?;
        let winding: i64 = self.outline.iter().map(|line| winding(line, [x, y])).sum();
        (if even_odd { winding % 2 != 0 } else { winding != 0 }).then_some(Hit::Inside)
    }

    /// Whether the shape covers nearly all of `page`.
    fn is_background(&self, page: [f64; 4]) -> bool {
        let share = |low: usize, high: usize| {
            let side = |r: [f64; 4]| r.get(high).copied().unwrap_or(0.0) - r.get(low).copied().unwrap_or(0.0);
            side(self.rect) >= side(page) * BACKGROUND_SHARE
        };
        share(0, 2) && share(1, 3)
    }
}

/// How far `p` is from the straight piece `a`–`b`.
fn distance(a: [f64; 2], b: [f64; 2], p: [f64; 2]) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let length = dx * dx + dy * dy;
    let t = if length > 0.0 { (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / length).clamp(0.0, 1.0) } else { 0.0 };
    (p[0] - a[0] - t * dx).hypot(p[1] - a[1] - t * dy)
}

/// How often `line`, closed, winds round `p`.
fn winding(line: &[[f64; 2]], p: [f64; 2]) -> i64 {
    let closing = line.last().copied().zip(line.first().copied());
    let pieces = line.windows(2).filter_map(|w| Some((*w.first()?, *w.get(1)?)));
    pieces
        .chain(closing)
        .map(|(a, b)| {
            let left = (b[0] - a[0]) * (p[1] - a[1]) - (p[0] - a[0]) * (b[1] - a[1]);
            if a[1] <= p[1] && b[1] > p[1] && left > 0.0 {
                1
            } else if a[1] > p[1] && b[1] <= p[1] && left < 0.0 {
                -1
            } else {
                0
            }
        })
        .sum()
}

/// The shape at `at` (user space) among `shapes`, the page's own in drawing order: the line nearest within `reach`
/// points, the later drawn of two as near, else the topmost painted area the point is in. The inside of a background
/// as large as `page` is none.
pub fn shape_at(shapes: &[PageShape], at: [f64; 2], reach: f64, page: [f64; 4]) -> Option<usize> {
    let mut near: Option<(f64, usize)> = None;
    let mut inside = None;
    for shape in shapes {
        match shape.hit(at, reach) {
            Some(Hit::Line(away)) if near.is_none_or(|(best, _)| away <= best) => near = Some((away, shape.index)),
            Some(Hit::Inside) if !shape.is_background(page) => inside = Some(shape.index),
            _ => {}
        }
    }
    near.map(|(_, index)| index).or(inside)
}

/// Whether `op` builds a path.
fn builds(op: &Op) -> bool {
    matches!(op.op.as_slice(), b"m" | b"l" | b"c" | b"v" | b"y" | b"re" | b"h")
}

/// Whether `op` only draws lines and areas, or sets how they look: what a drawing is made of by the hundred thousand.
/// `checked_streams` counts these apart from what the other inventories work through.
pub(super) fn draws_only_shapes(op: &Op) -> bool {
    builds(op)
        || paints(op).is_some()
        || matches!(op.op.as_slice(), b"w" | b"d" | b"J" | b"j" | b"M" | b"i" | b"RG" | b"rg" | b"G" | b"g" | b"K" | b"k" | b"q" | b"Q" | b"cm")
}

/// What a painting operator paints: its inside (with the even-odd rule or not) and its line.
fn paints(op: &Op) -> Option<(Option<bool>, bool)> {
    Some(match op.op.as_slice() {
        b"S" | b"s" => (None, true),
        b"f" | b"F" => (Some(false), false),
        b"f*" => (Some(true), false),
        b"B" | b"b" => (Some(false), true),
        b"B*" | b"b*" => (Some(true), true),
        _ => return None,
    })
}

/// The path being built, in user space.
#[derive(Default)]
struct Path {
    lines: Vec<Vec<[f64; 2]>>,
    first: Option<usize>,
    clips: bool,
    /// The graphics state changed while it was built, which the format doesn't allow: it is not listed.
    odd: bool,
}

impl Path {
    fn last(&self) -> Option<[f64; 2]> {
        self.lines.last().and_then(|line| line.last()).copied()
    }

    /// A straight piece to `p`; none before the path has a point, as the renderer draws none.
    fn line_to(&mut self, p: [f64; 2]) {
        if let Some(line) = self.lines.last_mut() {
            line.push(p);
        }
    }

    fn curve_to(&mut self, b: [f64; 2], c: [f64; 2], d: [f64; 2]) {
        let Some(a) = self.last() else { return };
        for step in 1..=CURVE_STEPS {
            let t = f64::from(step) / f64::from(CURVE_STEPS);
            let u = 1.0 - t;
            let at = |a: f64, b: f64, c: f64, d: f64| u * u * u * a + 3.0 * u * u * t * b + 3.0 * u * t * t * c + t * t * t * d;
            self.line_to([at(a[0], b[0], c[0], d[0]), at(a[1], b[1], c[1], d[1])]);
        }
    }

    fn close(&mut self) {
        let Some(start) = self.lines.last().and_then(|line| line.first()).copied() else { return };
        self.line_to(start);
        // What follows without a move starts where the closed one did.
        self.lines.push(vec![start]);
    }

    fn add(&mut self, at: usize, op: &Op, matrix: &Matrix) {
        self.first.get_or_insert(at);
        let p = |x: f64, y: f64| {
            let (x, y) = matrix.apply(x, y);
            [x, y]
        };
        match op.op.as_slice() {
            b"m" => {
                if let Some([x, y]) = op.nums::<2>() {
                    self.lines.push(vec![p(x, y)]);
                }
            }
            b"l" => {
                if let Some([x, y]) = op.nums::<2>() {
                    self.line_to(p(x, y));
                }
            }
            b"c" => {
                if let Some([x1, y1, x2, y2, x3, y3]) = op.nums::<6>() {
                    self.curve_to(p(x1, y1), p(x2, y2), p(x3, y3));
                }
            }
            b"v" => {
                if let (Some([x1, y1, x2, y2]), Some(from)) = (op.nums::<4>(), self.last()) {
                    self.curve_to(from, p(x1, y1), p(x2, y2));
                }
            }
            b"y" => {
                if let Some([x1, y1, x2, y2]) = op.nums::<4>() {
                    self.curve_to(p(x1, y1), p(x2, y2), p(x2, y2));
                }
            }
            b"re" => {
                if let Some([x, y, w, h]) = op.nums::<4>() {
                    self.lines.push(vec![p(x, y), p(x + w, y), p(x + w, y + h), p(x, y + h)]);
                    self.close();
                }
            }
            b"h" => self.close(),
            _ => {}
        }
    }

    /// The box of its points, if it has a drawable piece and no point out of range.
    fn bounds(&self) -> Option<[f64; 4]> {
        let mut out: Option<[f64; 4]> = None;
        for &[x, y] in self.lines.iter().filter(|line| line.len() > 1).flatten() {
            if !x.is_finite() || !y.is_finite() || x.abs() > super::MAX_COORDINATE || y.abs() > super::MAX_COORDINATE {
                return None;
            }
            out = Some(out.map_or([x, y, x, y], |r| [r[0].min(x), r[1].min(y), r[2].max(x), r[3].max(y)]));
        }
        out
    }
}

fn overlap(a: [f64; 4], b: [f64; 4]) -> Option<[f64; 4]> {
    let r = [a[0].max(b[0]), a[1].max(b[1]), a[2].min(b[2]), a[3].min(b[3])];
    (r[2] > r[0] && r[3] > r[1]).then_some(r)
}

#[derive(Clone, Copy)]
struct State {
    matrix: Matrix,
    width: f64,
    /// The box of the clip; `None` when nothing shows.
    clip: Option<[f64; 4]>,
}

/// The shapes `ops` paint where `page` (its crop box) shows them, leaving out those `skipped`.
fn read(ops: &[Op], page: [f64; 4], skipped: impl Fn(&Op) -> bool) -> Vec<PageShape> {
    let mut state = State { matrix: Matrix::IDENTITY, width: 1.0, clip: Some(page) };
    let mut stack = Vec::new();
    let mut path = Path::default();
    let mut out = Vec::new();
    let mut painted = 0usize;
    for (at, op) in ops.iter().enumerate() {
        if matches!(op.op.as_slice(), b"q" | b"Q" | b"cm") && path.first.is_some() {
            path.odd = true;
        }
        match op.op.as_slice() {
            b"q" => stack.push(state),
            b"Q" => state = stack.pop().unwrap_or(state),
            b"cm" => {
                if let Some(m) = op.nums::<6>() {
                    state.matrix = Matrix(m).then(&state.matrix);
                }
            }
            b"w" => {
                if let Some([width]) = op.nums::<1>() {
                    state.width = width.abs();
                }
            }
            b"W" | b"W*" => path.clips = true,
            _ if builds(op) => path.add(at, op, &state.matrix),
            _ if op.is("n") || paints(op).is_some() => {
                let built = std::mem::take(&mut path);
                let bounds = built.bounds();
                let clip = state.clip;
                if built.clips {
                    state.clip = clip.zip(bounds).and_then(|(a, b)| overlap(a, b));
                }
                let Some((fill, line)) = paints(op).filter(|_| !skipped(op)) else { continue };
                let index = painted;
                painted = painted.saturating_add(1);
                let (Some(first), Some(b)) = (built.first, bounds) else { continue };
                if built.odd || out.len() >= MAX_PAGE_SHAPES {
                    continue;
                }
                let [a1, b1, c1, d1, _, _] = state.matrix.0;
                let half_width = line.then(|| state.width * (a1 * d1 - b1 * c1).abs().sqrt() / 2.0).filter(|w| w.is_finite());
                let reach = half_width.unwrap_or(0.0).max(LEAST_REACH);
                let Some(rect) = clip.and_then(|c| overlap(c, [b[0] - reach, b[1] - reach, b[2] + reach, b[3] + reach])) else { continue };
                out.push(PageShape {
                    index,
                    rect,
                    outline: built.lines.into_iter().filter(|line| line.len() > 1).collect(),
                    fill,
                    half_width,
                    matrix: state.matrix,
                    first,
                    paint: at,
                    clips: built.clips,
                });
            }
            _ => {}
        }
    }
    out
}

/// The shapes page `page` (0-based) paints, in drawing order.
pub fn page_shapes(doc: &Document, page: usize) -> Result<Vec<PageShape>, EditError> {
    let p = pdfcraft_model::pages(doc).into_iter().nth(page).ok_or(EditError::NoSuchPage(page))?;
    let streams = checked_streams(doc, page)?;
    let added: BTreeSet<ObjRef> = crate::list_added(doc).into_iter().filter(|a| a.page == page).map(|a| a.obj).collect();
    let pieces = crate::text::joined(&streams);
    let ops = pieces.parse().ops;
    Ok(read(&ops, p.crop(doc), |op| {
        !added.is_empty() && streams.get(pieces.piece_of(op.span.start)).and_then(|s| s.entry.as_ref()).is_some_and(|r| added.contains(&r))
    }))
}

/// The shapes `indexes` name, or why they can't be changed.
fn chosen(doc: &Document, page: usize, indexes: &[usize]) -> Result<Vec<PageShape>, EditError> {
    let mut shapes: BTreeMap<usize, PageShape> = page_shapes(doc, page)?.into_iter().map(|s| (s.index, s)).collect();
    indexes
        .iter()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .map(|i| shapes.remove(i).ok_or_else(|| EditError::Invalid("a selected shape no longer exists; select the objects again".into())))
        .collect()
}

/// The operators that paint the shapes `indexes`: what Copy takes of them.
pub(super) fn shape_ops(doc: &Document, page: usize, indexes: &[usize]) -> Result<Vec<usize>, EditError> {
    if indexes.is_empty() {
        return Ok(Vec::new());
    }
    Ok(chosen(doc, page, indexes)?.into_iter().map(|s| s.paint).collect())
}

/// `op`, which builds a path, with its points moved by `d` in its own coordinates.
fn moved(op: &Op, d: [f64; 2]) -> Op {
    let points = match op.op.as_slice() {
        b"m" | b"l" | b"re" if op.operands.len() >= 2 => 2,
        b"c" => 6,
        b"v" | b"y" => 4,
        _ => 0,
    };
    let shift = |(i, o): (usize, &Object)| match o.as_f64() {
        Some(v) if i < points => Object::Real(v + if i % 2 == 0 { d[0] } else { d[1] }),
        _ => o.clone(),
    };
    let mut out = op.clone();
    out.operands = op.operands.iter().enumerate().map(shift).collect();
    out
}

/// Apply `edits` (what goes in place of an operator, by its index) to the page's content.
fn rewrite(doc: &mut Document, page: usize, edit: impl Fn(&[Op]) -> Result<BTreeMap<usize, Vec<Op>>, EditError>) -> Result<(), EditError> {
    let p = pdfcraft_model::pages(doc).into_iter().nth(page).ok_or(EditError::NoSuchPage(page))?;
    let streams = checked_streams(doc, page)?;
    let pieces = crate::text::joined(&streams);
    let ops = pieces.parse().ops;
    let mut edits = edit(&ops)?;
    let data = crate::text::splice(&pieces, &ops, |i| edits.remove(&i).map_or((Vec::new(), true), |ops| (ops, false)));
    let contents = crate::text::rewritten_contents(doc, &streams, data)?;
    doc.update_dict(p.obj, |d| d.set(b"Contents".to_vec(), contents))?;
    Ok(())
}

/// Move the shapes `indexes` by `offset` (user space).
pub(super) fn translate_shapes(doc: &mut Document, page: usize, indexes: &[usize], offset: [f64; 2]) -> Result<(), EditError> {
    if indexes.is_empty() {
        return Ok(());
    }
    let shapes = chosen(doc, page, indexes)?;
    rewrite(doc, page, |ops| {
        let mut edits = BTreeMap::new();
        for shape in &shapes {
            let inverse = shape.matrix.invert().ok_or_else(|| EditError::Invalid("a selected shape has no area".into()))?;
            let [a, b, c, d, _, _] = inverse.0;
            let delta = [a * offset[0] + c * offset[1], b * offset[0] + d * offset[1]];
            let r = shape.rect;
            let to = [r[0] + offset[0], r[1] + offset[1], r[2] + offset[0], r[3] + offset[1]];
            if !super::valid_rect(to) || !delta.iter().all(|v| v.is_finite() && v.abs() <= 1e12) {
                return Err(EditError::Invalid("the shape move is too large".into()));
            }
            // The path as it was, to clip with again once the moved one is painted.
            let mut clip = Vec::new();
            for (at, op) in ops.iter().enumerate().take(shape.paint.saturating_add(1)).skip(shape.first) {
                if builds(op) {
                    edits.insert(at, vec![moved(op, delta)]);
                    clip.push(op.clone());
                } else if op.is("W") || op.is("W*") {
                    edits.insert(at, Vec::new());
                    clip.push(op.clone());
                } else if at == shape.paint && shape.clips {
                    let mut out = vec![op.clone()];
                    out.append(&mut clip);
                    out.push(Op::new("n", Vec::new()));
                    edits.insert(at, out);
                }
            }
        }
        Ok(edits)
    })
}

/// Delete the shapes `indexes`. One that also clips what follows still clips it.
pub fn delete_shapes(doc: &mut Document, page: usize, indexes: &[usize]) -> Result<(), EditError> {
    if indexes.is_empty() {
        return Ok(());
    }
    let shapes = chosen(doc, page, indexes)?;
    rewrite(doc, page, |ops| {
        let mut edits = BTreeMap::new();
        for shape in &shapes {
            if shape.clips {
                edits.insert(shape.paint, vec![Op::new("n", Vec::new())]);
                continue;
            }
            for (at, op) in ops.iter().enumerate().take(shape.paint.saturating_add(1)).skip(shape.first) {
                if builds(op) || at == shape.paint {
                    edits.insert(at, Vec::new());
                }
            }
        }
        Ok(edits)
    })
}

#[cfg(test)]
#[path = "shapes_tests.rs"]
mod tests;
