//! PdfCraft JA: a comment's line style (docs/my-fork/line-styles.md).
//!
//! Solid, dashed, dotted, dash-dot and dash-dot-dot lines are a border style dictionary's dash
//! pattern (`/BS << /S /D /D [...] >>`, ISO 32000-2 Tables 166 and 168), whose lengths are
//! multiples of the line's width (a line under 1 pt counts as 1 pt). A cloudy border is a border
//! effect (`/BE << /S /C /I i >>`, Table 169) on a rectangle, an oval or a polygon, its bumps
//! fine, normal or coarse (intensity 0.5, 1 or 2). Both are the standard entries, so other viewers
//! draw the same line; the appearance is drawn by the existing builder (`appearance::dash`,
//! `appearance::cloud_path`).
//!
//! A cloud is drawn around the shape inside `/Rect`, so a rectangle or an oval that becomes cloudy
//! has `/Rect` grown by the bumps' reach and `/RD` saying where the shape is (Table 180); one that
//! stops being cloudy gets the shape's box back. A change of width keeps the dash pattern's
//! proportions and the cloudy shape's size.

use super::create::{grow, num_array, polygon_rect};
use super::draw::redraw_or_restore;
use super::lookup::{annot_dict, annot_ref};
use super::modify::{refuse_foreign_text, touch, unlocked};
use super::types::Meta;
use super::{AnnotError, Dict, Document, Object, appearance};

/// How big a cloudy border's bumps are: the border effect's intensity.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum CloudSize {
    Fine,
    #[default]
    Normal,
    Coarse,
}

impl CloudSize {
    pub const ALL: [CloudSize; 3] = [CloudSize::Fine, CloudSize::Normal, CloudSize::Coarse];

    /// `/BE /I`: the bumps' radius scales with it (`appearance::cloud_bump`).
    pub fn intensity(self) -> f64 {
        match self {
            CloudSize::Fine => 0.5,
            CloudSize::Normal => 1.0,
            CloudSize::Coarse => 2.0,
        }
    }

    /// The size nearest to intensity `i`.
    fn of(i: f64) -> Self {
        if i < 0.75 {
            CloudSize::Fine
        } else if i < 1.5 {
            CloudSize::Normal
        } else {
            CloudSize::Coarse
        }
    }
}

/// A comment's line style.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum LineStyle {
    #[default]
    Solid,
    Dashed,
    Dotted,
    DashDot,
    DashDotDot,
    /// Rectangles, ovals and polygons only.
    Cloudy(CloudSize),
}

impl LineStyle {
    /// Every style, in the order they are offered.
    pub const ALL: [LineStyle; 8] = [
        LineStyle::Solid,
        LineStyle::Dashed,
        LineStyle::Dotted,
        LineStyle::DashDot,
        LineStyle::DashDotDot,
        LineStyle::Cloudy(CloudSize::Fine),
        LineStyle::Cloudy(CloudSize::Normal),
        LineStyle::Cloudy(CloudSize::Coarse),
    ];

    /// The styles that are a dash pattern (or none).
    const LINES: [LineStyle; 5] = [LineStyle::Solid, LineStyle::Dashed, LineStyle::Dotted, LineStyle::DashDot, LineStyle::DashDotDot];

    /// The name the settings and automation know it by.
    pub fn id(self) -> &'static str {
        match self {
            LineStyle::Solid => "solid",
            LineStyle::Dashed => "dashed",
            LineStyle::Dotted => "dotted",
            LineStyle::DashDot => "dash-dot",
            LineStyle::DashDotDot => "dash-dot-dot",
            LineStyle::Cloudy(CloudSize::Fine) => "cloudy-fine",
            LineStyle::Cloudy(CloudSize::Normal) => "cloudy",
            LineStyle::Cloudy(CloudSize::Coarse) => "cloudy-coarse",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.id() == id)
    }

    /// The dash pattern, in multiples of the line's width; `None` for a solid or cloudy line.
    pub fn pattern(self) -> Option<&'static [f64]> {
        match self {
            LineStyle::Dashed => Some(&[6.0, 3.0]),
            LineStyle::Dotted => Some(&[1.0, 2.0]),
            LineStyle::DashDot => Some(&[12.0, 3.0, 1.0, 3.0]),
            LineStyle::DashDotDot => Some(&[12.0, 3.0, 1.0, 3.0, 1.0, 3.0]),
            LineStyle::Solid | LineStyle::Cloudy(_) => None,
        }
    }

    pub fn is_cloudy(self) -> bool {
        matches!(self, LineStyle::Cloudy(_))
    }

    /// Whether a comment of `subtype` can take this style: a dash pattern for anything drawn with
    /// a line (shapes, lines, connected lines, drawings, text boxes and callouts), a cloud for the
    /// closed shapes.
    pub fn fits(self, subtype: &str) -> bool {
        match self {
            LineStyle::Cloudy(_) => cloudable(subtype),
            _ => has_line_style(subtype),
        }
    }
}

/// The subtypes that have a line style.
pub fn has_line_style(subtype: &str) -> bool {
    matches!(subtype, "Square" | "Circle" | "Line" | "Polygon" | "PolyLine" | "Ink" | "FreeText")
}

/// The subtypes a cloud can go around.
pub fn cloudable(subtype: &str) -> bool {
    matches!(subtype, "Square" | "Circle" | "Polygon")
}

/// The dash array for `pattern` on a line `width` wide: a line under 1 pt counts as 1 pt.
pub fn dash_lengths(pattern: &[f64], width: f64) -> Vec<f64> {
    let unit = if width.is_finite() { width.max(1.0) } else { 1.0 };
    pattern.iter().map(|x| x * unit).collect()
}

/// The line style comment `d` is drawn with (its entries direct, as `draw::with_direct_values`
/// gives them): a dash pattern other than the five is a dashed line.
pub fn line_style_of(d: &Dict) -> LineStyle {
    style_at(d, appearance::border_width(d))
}

/// [`line_style_of`] with the pattern measured against a line `width` wide.
fn style_at(d: &Dict, width: f64) -> LineStyle {
    if let Some(i) = appearance::cloud_intensity(d) {
        return LineStyle::Cloudy(CloudSize::of(i));
    }
    let Some(bs) = d.get(b"BS").and_then(Object::as_dict) else {
        // No border style: `/Border`'s optional dash array (Table 166).
        let dashed = d.get(b"Border").and_then(Object::as_array).is_some_and(|b| b.len() > 3);
        return if dashed { LineStyle::Dashed } else { LineStyle::Solid };
    };
    if bs.name(b"S") != Some(b"D") {
        return LineStyle::Solid;
    }
    if bs.get(b"D").and_then(Object::as_array).is_none() {
        return LineStyle::Dashed;
    }
    let dashes = numbers(bs, b"D");
    LineStyle::LINES.into_iter().find(|s| drawn_as(*s, &dashes, width)).unwrap_or(LineStyle::Dashed)
}

/// Whether `dashes` is `style`'s pattern on a line `width` wide.
fn drawn_as(style: LineStyle, dashes: &[f64], width: f64) -> bool {
    let Some(pattern) = style.pattern() else { return false };
    let want = dash_lengths(pattern, width);
    want.len() == dashes.len() && want.iter().zip(dashes).all(|(a, b)| (a - b).abs() <= 0.01 * a.max(1.0))
}

/// The numbers in `d`'s array `key` (none when it isn't one).
fn numbers(d: &Dict, key: &[u8]) -> Vec<f64> {
    d.get(key).and_then(Object::as_array).map(|a| a.iter().filter_map(Object::as_f64).collect()).unwrap_or_default()
}

/// `d`'s `/Rect`, lower-left and upper-right corners.
fn rect_of(d: &Dict) -> Option<[f64; 4]> {
    let v: Vec<f64> = d.get(b"Rect")?.as_array()?.iter().map(Object::as_f64).collect::<Option<_>>()?;
    let [x0, y0, x1, y1] = <[f64; 4]>::try_from(v).ok()?;
    let r = [x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1)];
    r.iter().all(|x| x.is_finite()).then_some(r)
}

/// `/RD` when it is four finite, non-negative numbers.
fn rd_of(d: &Dict) -> Option<[f64; 4]> {
    let v: Vec<f64> = d.get(b"RD")?.as_array()?.iter().map(Object::as_f64).collect::<Option<_>>()?;
    let rd = <[f64; 4]>::try_from(v).ok()?;
    rd.iter().all(|x| x.is_finite() && *x >= 0.0).then_some(rd)
}

/// `rect` less `rd` (left, top, right and bottom differences).
fn less(rect: [f64; 4], rd: [f64; 4]) -> [f64; 4] {
    [rect[0] + rd[0], rect[1] + rd[3], rect[2] - rd[2], rect[3] - rd[1]]
}

fn perimeter(r: [f64; 4]) -> f64 {
    2.0 * ((r[2] - r[0]) + (r[3] - r[1]))
}

/// How far a cloud with bumps of radius `bump` and a line `width` wide reaches past its shape, as
/// the appearance measures it around `outer`.
fn cloud_margin(outer: [f64; 4], bump: f64, width: f64) -> f64 {
    appearance::cloud_reach(perimeter(outer), bump) + width.max(0.0) / 2.0
}

/// The box a rectangle's or an oval's outline lies on, as drawn with a line `width` wide: inside
/// a cloud's margin for a cloudy one, `/Rect` less a usable `/RD` for a plain one.
fn shape_box(d: &Dict, width: f64) -> Option<[f64; 4]> {
    let rect = rect_of(d)?;
    let inner = match appearance::cloud_intensity(d) {
        Some(i) => {
            let m = cloud_margin(rect, appearance::cloud_bump(width, i), width);
            let safe = [rect[0] + m, rect[1] + m, rect[2] - m, rect[3] - m];
            match rd_of(d) {
                Some(rd) => {
                    let r = less(rect, rd);
                    [r[0].max(safe[0]), r[1].max(safe[1]), r[2].min(safe[2]), r[3].min(safe[3])]
                }
                None => safe,
            }
        }
        None => rd_of(d).map(|rd| less(rect, rd)).filter(|r| r[2] - r[0] >= 1.0 && r[3] - r[1] >= 1.0).unwrap_or(rect),
    };
    (inner[2] - inner[0] >= 1.0 && inner[3] - inner[1] >= 1.0).then_some(inner)
}

/// Gives `d` the box its line style needs, its line `width` wide: a rectangle or an oval around
/// `shape` (its outline's box), with room for a cloud's bumps; a polygon room for its vertices'
/// cloud or line.
fn fit_box(d: &mut Dict, shape: Option<[f64; 4]>, width: f64) {
    let cloud = appearance::cloud_intensity(d);
    match d.name(b"Subtype") {
        Some(b"Square" | b"Circle") => {
            let Some(shape) = shape else { return };
            match cloud {
                Some(i) => {
                    let bump = appearance::cloud_bump(width, i);
                    // The appearance measures the reach around `/Rect`, which the margin grows.
                    let first = cloud_margin(shape, bump, width);
                    let m = first.max(cloud_margin(grow(shape, first), bump, width));
                    d.set(b"Rect".to_vec(), num_array(&grow(shape, m)));
                    d.set(b"RD".to_vec(), num_array(&[m; 4]));
                }
                None => {
                    d.set(b"Rect".to_vec(), num_array(&shape));
                    d.remove(b"RD");
                }
            }
        }
        Some(b"Polygon") => {
            let vertices = numbers(d, b"Vertices");
            let points: Vec<[f64; 2]> = vertices.as_chunks::<2>().0.to_vec();
            if let Ok(rect) = polygon_rect(&points, width, cloud) {
                d.set(b"Rect".to_vec(), num_array(&rect));
            }
        }
        _ => {}
    }
}

/// Writes `style` into comment `d` (its `/BS` direct): the dash pattern, the cloud, and the box a
/// cloud that comes or goes needs.
fn write(d: &mut Dict, style: LineStyle) {
    let width = appearance::border_width(d);
    let was_cloudy = appearance::cloud_intensity(d);
    let shape = shape_box(d, width);
    let mut bs = d.get(b"BS").and_then(Object::as_dict).cloned().unwrap_or_else(|| {
        let mut bs = Dict::new();
        bs.set(b"W".to_vec(), Object::Real(width));
        bs
    });
    match style.pattern() {
        Some(pattern) => {
            bs.set(b"S".to_vec(), Object::name("D"));
            bs.set(b"D".to_vec(), num_array(&dash_lengths(pattern, width)));
        }
        None => {
            bs.set(b"S".to_vec(), Object::name("S"));
            bs.remove(b"D");
        }
    }
    d.set(b"BS".to_vec(), Object::Dict(bs));
    // `/BS` makes `/Border` ignored (Table 166); its dash array would only mislead.
    d.remove(b"Border");
    match style {
        LineStyle::Cloudy(size) => {
            let mut be = Dict::new();
            be.set(b"S".to_vec(), Object::name("C"));
            be.set(b"I".to_vec(), Object::Real(size.intensity()));
            d.set(b"BE".to_vec(), Object::Dict(be));
            if d.name(b"Subtype") == Some(b"Polygon") {
                d.set(b"IT".to_vec(), Object::name("PolygonCloud"));
            }
        }
        _ => {
            d.remove(b"BE");
            if d.name(b"IT") == Some(b"PolygonCloud") {
                d.remove(b"IT");
            }
        }
    }
    if was_cloudy.is_some() || style.is_cloudy() {
        fit_box(d, shape, width);
    }
}

/// A new comment drawn with `style`: written into its dictionary `d` before its appearance is
/// drawn. A style its kind can't take, and a solid line, leave it as it is (a cloud tool's polygon
/// stays a cloud).
pub(crate) fn apply_new(d: &mut Dict, style: LineStyle) {
    let subtype = String::from_utf8_lossy(d.name(b"Subtype").unwrap_or_default()).into_owned();
    if style != LineStyle::Solid && style.fits(&subtype) {
        write(d, style);
    }
}

/// The line width of comment `d` changed from `old` to `new` (its `/BS /W` already set): a dash
/// pattern of the five keeps its proportions, and a cloudy shape its size.
pub(crate) fn follow_width(d: &mut Dict, old: f64, new: f64) {
    let style = style_at(d, old);
    // Only a pattern of the five is rescaled: another program's own dashes are kept as they are.
    let dashes = d.get(b"BS").and_then(Object::as_dict).map(|bs| numbers(bs, b"D")).unwrap_or_default();
    if drawn_as(style, &dashes, old)
        && let Some(pattern) = style.pattern()
        && let Some(mut bs) = d.get(b"BS").and_then(Object::as_dict).cloned()
    {
        bs.set(b"D".to_vec(), num_array(&dash_lengths(pattern, new)));
        d.set(b"BS".to_vec(), Object::Dict(bs));
    }
    if style.is_cloudy() {
        let shape = shape_box(d, old);
        fit_box(d, shape, new);
    }
}

/// Give the comment at `(page, index)` the line `style`, and redraw it. Refused for a style its
/// kind can't take (a cloud on a line), a locked comment and one whose appearance can't be redrawn.
pub fn set_line_style(doc: &mut Document, page: usize, index: usize, style: LineStyle, meta: &Meta) -> Result<(), AnnotError> {
    let (_, r) = annot_ref(doc, page, index)?;
    unlocked(doc, r)?;
    let d = annot_dict(doc, r);
    let subtype = String::from_utf8_lossy(d.name(b"Subtype").unwrap_or_default()).into_owned();
    if !style.fits(&subtype) {
        return Err(AnnotError::Invalid(format!("{subtype} comments can't have this line style")));
    }
    if !crate::draw::can_draw(doc, &d) {
        return Err(AnnotError::Unsupported(subtype));
    }
    refuse_foreign_text(doc, &d)?;
    // A border style given by reference (`/BS 5 0 R`) is read and written back direct.
    let bs = crate::draw::with_direct_values(doc, &d).get(b"BS").cloned();
    let before = d;
    doc.update_dict(r, |d| {
        if let Some(bs) = &bs {
            d.set(b"BS".to_vec(), bs.clone());
        }
        write(d, style);
        touch(d, meta);
    })?;
    redraw_or_restore(doc, r, before)
}

#[cfg(test)]
#[path = "line_style_tests.rs"]
mod tests;
