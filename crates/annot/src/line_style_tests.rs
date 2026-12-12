//! PdfCraft JA: line styles (docs/my-fork/line-styles.md).

use std::sync::Arc;

use pdfcraft_cos::{Document, Object, SaveOptions, write_incremental};

use super::*;
use crate::lookup::{annots, page_ref};
use crate::{LineEnding, NewAnnotation, Shape, Style, StyleChange, add_annotation, set_style};

/// One empty page.
fn blank() -> Document {
    let objs: Vec<&[u8]> = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>",
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 /MediaBox [0 0 612 792] >>",
        b"<< /Type /Page /Parent 2 0 R >>",
    ];
    let mut out = b"%PDF-1.7\n".to_vec();
    let mut offsets = Vec::new();
    for (i, o) in objs.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n", i + 1).as_bytes());
        out.extend_from_slice(o);
        out.extend_from_slice(b"\nendobj\n");
    }
    let xref = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1).as_bytes());
    for o in offsets {
        out.extend_from_slice(format!("{o:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", objs.len() + 1).as_bytes());
    Document::open(Arc::new(out)).expect("opens")
}

fn meta() -> Meta {
    Meta { date: Some("D:20261213120000Z".into()), id: "ls".into() }
}

/// Saved and opened again, as a reader sees it.
fn reopen(doc: &Document) -> Document {
    Document::open(Arc::new(write_incremental(doc, &SaveOptions::default()).expect("writes"))).expect("reopens")
}

fn comment(doc: &Document, index: usize) -> Dict {
    let p = page_ref(doc, 0).expect("page");
    annots(doc, p).get(index).and_then(|o| doc.resolve(o).as_dict().cloned()).expect("comment")
}

/// The comment's normal appearance's content.
fn drawn(doc: &Document, index: usize) -> String {
    let d = comment(doc, index);
    let n = d.get(b"AP").map(|a| doc.resolve(a)).and_then(|a| a.as_dict().and_then(|a| a.reference(b"N"))).expect("has /AP /N");
    let obj = doc.get(n);
    let Object::Stream(s) = &*obj else { panic!("the appearance is not a stream") };
    String::from_utf8_lossy(&s.decoded().expect("decodes")).into_owned()
}

/// Adds a comment of `shape` drawn `width` wide with `style`; its index.
fn add(doc: &mut Document, shape: Shape, width: f64, style: LineStyle) -> usize {
    let look = Style { width, line_style: style, ..Style::default_for(&shape) };
    add_annotation(doc, &NewAnnotation { page: 0, shape, style: look, contents: String::new(), author: "Ada".into() }, &meta()).expect("adds")
}

fn shapes() -> Vec<Shape> {
    let square = [100.0, 100.0, 300.0, 200.0];
    let points = vec![[100.0, 100.0], [300.0, 120.0], [200.0, 260.0]];
    vec![
        Shape::Rectangle { rect: square },
        Shape::Oval { rect: square },
        Shape::Line { from: [100.0, 100.0], to: [300.0, 200.0], start: LineEnding::None, end: LineEnding::OpenArrow },
        Shape::Polygon { vertices: points.clone(), cloud: false },
        Shape::PolyLine { vertices: points.clone(), start: LineEnding::None, end: LineEnding::None },
        Shape::Ink { strokes: vec![points] },
        Shape::TextBox { rect: square, font_size: 12.0 },
    ]
}

/// Whether the appearance `content` sets a dash pattern (`[] 0 d`, which ends one, isn't).
fn dashed(content: &str) -> bool {
    content.lines().any(|l| l.ends_with(" 0 d") && !l.starts_with("[]"))
}

fn dash_of(d: &Dict) -> Option<Vec<f64>> {
    let bs = d.get(b"BS")?.as_dict()?;
    if bs.name(b"S") != Some(b"D") {
        return None;
    }
    Some(bs.get(b"D")?.as_array()?.iter().filter_map(Object::as_f64).collect())
}

fn rect(d: &Dict) -> [f64; 4] {
    let v: Vec<f64> = d.get(b"Rect").and_then(Object::as_array).expect("a rect").iter().filter_map(Object::as_f64).collect();
    [v[0], v[1], v[2], v[3]]
}

fn inside(a: [f64; 4], b: [f64; 4]) -> bool {
    a[0] >= b[0] && a[1] >= b[1] && a[2] <= b[2] && a[3] <= b[3]
}

/// Every dashed style is written as a dash pattern, drawn with `d`, and read back after a save.
#[test]
fn every_kind_takes_every_dash_pattern() {
    for shape in shapes() {
        for style in [LineStyle::Dashed, LineStyle::Dotted, LineStyle::DashDot, LineStyle::DashDotDot] {
            let mut doc = blank();
            let i = add(&mut doc, shape.clone(), 2.0, style);
            let doc = reopen(&doc);
            let d = comment(&doc, i);
            let want = style.pattern().expect("dashed").to_vec();
            assert_eq!(dash_of(&d).map(|v| v.len()), Some(want.len()), "{shape:?} {style:?}: /BS /S /D with the pattern");
            assert!(dashed(&drawn(&doc, i)), "{shape:?} {style:?}: the appearance is dashed");
            assert_eq!(line_style_of(&d), style, "{shape:?}: read back after a save");
        }
        // A solid line has no dash pattern.
        let mut doc = blank();
        let i = add(&mut doc, shape.clone(), 2.0, LineStyle::Solid);
        assert_eq!(line_style_of(&comment(&doc, i)), LineStyle::Solid, "{shape:?}");
        assert!(!dashed(&drawn(&doc, i)), "{shape:?}: a solid line is not dashed");
    }
}

/// The dashes are multiples of the line's width; a thin line is dashed as a 1 pt one.
#[test]
fn dashes_scale_with_the_width() {
    let shape = Shape::Rectangle { rect: [100.0, 100.0, 300.0, 200.0] };
    let mut doc = blank();
    let thin = add(&mut doc, shape.clone(), 0.5, LineStyle::DashDot);
    let normal = add(&mut doc, shape.clone(), 1.0, LineStyle::DashDot);
    let wide = add(&mut doc, shape, 4.0, LineStyle::DashDot);
    let [thin, normal, wide] = [thin, normal, wide].map(|i| dash_of(&comment(&doc, i)).expect("dashed"));
    assert_eq!(thin, normal, "a line under 1 pt is dashed as a 1 pt one");
    assert!(wide.iter().zip(&normal).all(|(w, n)| w > n), "a wider line's dashes are longer: {wide:?} {normal:?}");
    // A change of width keeps the style.
    set_style(&mut doc, 0, 2, StyleChange::new(None, None, Some(8.0), None), &meta()).expect("restyles");
    let d = comment(&doc, 2);
    assert_eq!(line_style_of(&d), LineStyle::DashDot, "the width changed, the style didn't");
    assert!(dash_of(&d).expect("dashed").iter().zip(&wide).all(|(a, b)| a > b), "and the dashes grew with it");
}

/// Dots have round ends, other dashes flat ones.
#[test]
fn dots_are_round() {
    let shape = Shape::Line { from: [100.0, 100.0], to: [300.0, 200.0], start: LineEnding::None, end: LineEnding::None };
    let mut doc = blank();
    let dots = add(&mut doc, shape.clone(), 2.0, LineStyle::Dotted);
    let dashes = add(&mut doc, shape, 2.0, LineStyle::Dashed);
    assert!(drawn(&doc, dots).contains(" 0 d\n1 J"), "{}", drawn(&doc, dots));
    assert!(drawn(&doc, dashes).contains(" 0 d\n0 J"), "{}", drawn(&doc, dashes));
}

/// A cloud goes around a rectangle, an oval or a polygon, its box grown by its bumps; its size is
/// the border effect's intensity.
#[test]
fn clouds_grow_the_box() {
    let square = [100.0, 100.0, 300.0, 200.0];
    for shape in [Shape::Rectangle { rect: square }, Shape::Oval { rect: square }] {
        let mut doc = blank();
        let plain = add(&mut doc, shape.clone(), 2.0, LineStyle::Solid);
        let fine = add(&mut doc, shape.clone(), 2.0, LineStyle::Cloudy(CloudSize::Fine));
        let coarse = add(&mut doc, shape.clone(), 2.0, LineStyle::Cloudy(CloudSize::Coarse));
        let doc = reopen(&doc);
        let [plain_d, fine_d, coarse_d] = [plain, fine, coarse].map(|i| comment(&doc, i));
        assert!(inside(rect(&plain_d), rect(&fine_d)) && rect(&plain_d) != rect(&fine_d), "{shape:?}: a cloud's box is larger");
        assert!(inside(rect(&fine_d), rect(&coarse_d)) && rect(&fine_d) != rect(&coarse_d), "{shape:?}: bigger bumps reach farther");
        assert_eq!(line_style_of(&fine_d), LineStyle::Cloudy(CloudSize::Fine), "{shape:?}: read back after a save");
        assert_eq!(line_style_of(&coarse_d), LineStyle::Cloudy(CloudSize::Coarse));
        assert!(drawn(&doc, fine).contains(" c\n"), "{shape:?}: the cloud's bumps are curves");
        assert!(fine_d.get(b"RD").is_some(), "{shape:?}: /RD says where the shape is");
    }
    let points = vec![[100.0, 100.0], [300.0, 120.0], [200.0, 260.0]];
    let mut doc = blank();
    let plain = add(&mut doc, Shape::Polygon { vertices: points.clone(), cloud: false }, 2.0, LineStyle::Solid);
    let cloud = add(&mut doc, Shape::Polygon { vertices: points, cloud: false }, 2.0, LineStyle::Cloudy(CloudSize::Normal));
    let [plain_d, cloud_d] = [plain, cloud].map(|i| comment(&doc, i));
    assert!(inside(rect(&plain_d), rect(&cloud_d)) && rect(&plain_d) != rect(&cloud_d), "a cloudy polygon's box is larger");
    assert_eq!(cloud_d.name(b"IT"), Some(&b"PolygonCloud"[..]));
}

/// A line, connected lines, a drawing and a text box take no cloud.
#[test]
fn clouds_are_for_closed_shapes() {
    for shape in shapes().into_iter().filter(|s| !matches!(s, Shape::Rectangle { .. } | Shape::Oval { .. } | Shape::Polygon { .. })) {
        let mut doc = blank();
        let i = add(&mut doc, shape.clone(), 2.0, LineStyle::Solid);
        assert!(set_line_style(&mut doc, 0, i, LineStyle::Cloudy(CloudSize::Normal), &meta()).is_err(), "{shape:?}");
        assert_eq!(line_style_of(&comment(&doc, i)), LineStyle::Solid, "{shape:?} left as it was");
    }
}

/// Changing a rectangle's style keeps the shape where it is: a cloud goes around it and comes off
/// again, and a wider line keeps the cloud around the same shape.
#[test]
fn a_shape_keeps_its_place() {
    let square = [100.0, 100.0, 300.0, 200.0];
    let mut doc = blank();
    let i = add(&mut doc, Shape::Rectangle { rect: square }, 2.0, LineStyle::Dashed);
    let first = rect(&comment(&doc, i));
    set_line_style(&mut doc, 0, i, LineStyle::Cloudy(CloudSize::Normal), &meta()).expect("cloudy");
    let cloudy = comment(&doc, i);
    assert!(inside(first, rect(&cloudy)) && first != rect(&cloudy), "the cloud's box is around the shape");
    assert!(drawn(&doc, i).contains(" c\n"), "drawn as a cloud");
    set_style(&mut doc, 0, i, StyleChange::new(None, None, Some(6.0), None), &meta()).expect("restyles");
    let wide = comment(&doc, i);
    assert!(inside(rect(&cloudy), rect(&wide)), "a wider cloud reaches farther, around the same shape");
    set_line_style(&mut doc, 0, i, LineStyle::Solid, &meta()).expect("solid");
    let plain = comment(&doc, i);
    assert!(rect(&plain).iter().zip(first).all(|(a, b)| (a - b).abs() < 0.01), "the shape's own box again: {:?} {first:?}", rect(&plain));
    assert!(plain.get(b"BE").is_none() && plain.get(b"RD").is_none());
    assert!(!dashed(&drawn(&doc, i)), "solid");
}

/// Ids name every style once and read back.
#[test]
fn ids_round_trip() {
    for style in LineStyle::ALL {
        assert_eq!(LineStyle::from_id(style.id()), Some(style));
    }
    assert_eq!(LineStyle::from_id("wavy"), None);
}
