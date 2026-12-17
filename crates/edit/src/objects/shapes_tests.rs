use std::sync::Arc;

use pdfcraft_cos::{SaveOptions, write_incremental};

use super::*;
use crate::objects::{copy_objects, editable_objects, move_objects, paste_objects};

/// Two 300 × 300 pages without resources: the first draws `content`, the second nothing.
fn pages(content: &str) -> Document {
    let stream = |content: &str| format!("<< /Length {} >>\nstream\n{content}\nendstream", content.len());
    let objs = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        "<< /Type /Pages /Kids [3 0 R 4 0 R] /Count 2 /MediaBox [0 0 300 300] >>".to_string(),
        "<< /Type /Page /Parent 2 0 R /Resources << >> /Contents 5 0 R >>".to_string(),
        "<< /Type /Page /Parent 2 0 R /Resources << >> /Contents 6 0 R >>".to_string(),
        stream(content),
        stream(""),
    ];
    let mut out = b"%PDF-1.7\n".to_vec();
    let mut offs = Vec::new();
    for (i, o) in objs.iter().enumerate() {
        offs.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n{o}\nendobj\n", i + 1).as_bytes());
    }
    let x = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1).as_bytes());
    for o in offs {
        out.extend_from_slice(format!("{o:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{x}\n%%EOF\n", objs.len() + 1).as_bytes());
    Document::open(Arc::new(out)).unwrap()
}

/// A blue line, a red box drawn at twice its size, a box off the page, a path that only ends, and a filled triangle
/// with a line round it.
const SHAPES: &str = "q 2 w 0 0 1 RG 20 40 m 120 40 l S Q \
    q 2 0 0 2 0 0 cm 1 0 0 rg 30 40 30 20 re f Q \
    400 400 10 10 re f \
    0 0 300 300 re n \
    200 200 m 250 200 l 250 250 l h B";

const PAGE: [f64; 4] = [0.0, 0.0, 300.0, 300.0];

fn shape(index: usize) -> ObjectTarget {
    ObjectTarget { kind: ObjectKind::Shape, index }
}

fn near(a: [f64; 4], b: [f64; 4]) -> bool {
    a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.11)
}

/// The colour of page 0 at each of `points` (user space).
fn colours<const N: usize>(doc: &Document, points: [(u32, u32); N]) -> [[u8; 3]; N] {
    let bytes = write_incremental(doc, &SaveOptions::default()).unwrap();
    let mut renderer = pdfcraft_render::PageRenderer::new(Arc::new(bytes), pdfcraft_render::RenderConfig::default());
    let page = renderer.render(pdfcraft_render::RenderRequest {
        page: 0,
        kind: pdfcraft_render::RequestKind::Pixels,
        scale: 1.0,
        ..Default::default()
    });
    points.map(|(x, y)| {
        let at = (((300 - y) * page.width + x) * 4) as usize;
        [page.rgba[at], page.rgba[at + 1], page.rgba[at + 2]]
    })
}

#[test]
fn each_painted_path_is_a_shape_with_its_visible_box() {
    let doc = pages(SHAPES);
    let shapes = page_shapes(&doc, 0).unwrap();
    assert_eq!(shapes.iter().map(|s| s.index).collect::<Vec<_>>(), [0, 1, 3], "the box off the page keeps its number and isn't listed");
    for (shape, want) in shapes.iter().zip([[19.0, 39.0, 121.0, 41.0], [60.0, 80.0, 120.0, 120.0], [199.5, 199.5, 250.5, 250.5]]) {
        assert!(near(shape.rect, want), "{:?}", shape.rect);
    }
    assert!(editable_objects(&doc, 0).unwrap().is_empty(), "the other inventory stays as it was");
}

#[test]
fn a_point_picks_the_line_near_it_or_the_area_it_is_in() {
    let shapes = page_shapes(&pages(SHAPES), 0).unwrap();
    let at = |x: f64, y: f64| shape_at(&shapes, [x, y], 3.0, PAGE);
    assert_eq!(at(70.0, 43.0), Some(0), "beside the line");
    assert_eq!(at(90.0, 100.0), Some(1), "in the box");
    assert_eq!(at(240.0, 215.0), Some(3), "in the triangle");
    assert_eq!(at(205.0, 245.0), None, "in the triangle's box only");
    assert_eq!(at(10.0, 200.0), None);
    // The inside of a background picks nothing, so an area can be drawn on it.
    let shapes = page_shapes(&pages("1 1 0 rg 0 0 300 300 re f 50 50 m 100 50 l S"), 0).unwrap();
    assert_eq!(shape_at(&shapes, [200.0, 200.0], 3.0, PAGE), None);
    assert_eq!(shape_at(&shapes, [75.0, 51.0], 3.0, PAGE), Some(1));
}

#[test]
fn a_moved_shape_keeps_its_number_and_leaves_the_others() {
    let mut doc = pages(SHAPES);
    let before = page_shapes(&doc, 0).unwrap();
    move_objects(&mut doc, 0, &[shape(1)], [30.0, -20.0]).unwrap();
    let after = page_shapes(&doc, 0).unwrap();
    assert_eq!(after.iter().map(|s| s.index).collect::<Vec<_>>(), [0, 1, 3]);
    assert!(near(after[1].rect, [90.0, 60.0, 150.0, 100.0]), "{:?}", after[1].rect);
    assert_eq!((after[0].rect, after[2].rect), (before[0].rect, before[2].rect));
    assert_eq!(colours(&doc, [(140, 70), (70, 110)]), [[255, 0, 0], [255, 255, 255]]);
    // Moved off the page, it is listed no more, and the others keep their numbers.
    move_objects(&mut doc, 0, &[shape(1)], [1000.0, 0.0]).unwrap();
    assert_eq!(page_shapes(&doc, 0).unwrap().iter().map(|s| s.index).collect::<Vec<_>>(), [0, 3]);
    assert!(move_objects(&mut doc, 0, &[shape(1)], [1.0, 0.0]).is_err(), "a shape that isn't listed can't be moved");
}

/// A black box that clips the blue that follows it: only the box goes; the blue stays where it was clipped.
#[test]
fn a_shape_that_clips_leaves_its_clip_behind() {
    let source = "50 50 100 100 re W f 0 0 1 rg 0 0 300 300 re f";
    let mut doc = pages(source);
    move_objects(&mut doc, 0, &[shape(0)], [100.0, 0.0]).unwrap();
    assert_eq!(colours(&doc, [(100, 100), (200, 100), (20, 20)]), [[0, 0, 255], [0, 0, 0], [255, 255, 255]]);
    let mut doc = pages(source);
    delete_shapes(&mut doc, 0, &[0]).unwrap();
    let left = page_shapes(&doc, 0).unwrap();
    assert_eq!(left.len(), 1);
    assert!(near(left[0].rect, [50.0, 50.0, 150.0, 150.0]), "{:?}", left[0].rect);
    assert_eq!(colours(&doc, [(100, 100), (20, 20)]), [[0, 0, 255], [255, 255, 255]]);
}

#[test]
fn deleted_shapes_are_gone_and_the_rest_draw_as_before() {
    let mut doc = pages(SHAPES);
    delete_shapes(&mut doc, 0, &[3, 1]).unwrap();
    assert_eq!(page_shapes(&doc, 0).unwrap().iter().map(|s| s.index).collect::<Vec<_>>(), [0]);
    assert_eq!(colours(&doc, [(70, 40), (90, 100), (240, 215)]), [[0, 0, 255], [255, 255, 255], [255, 255, 255]]);
    assert!(delete_shapes(&mut doc, 0, &[7]).is_err());
}

#[test]
fn a_copied_shape_pastes_as_it_looks() {
    let mut doc = pages(SHAPES);
    let copied = copy_objects(&doc, 0, &[shape(1)]).unwrap();
    let content = String::from_utf8_lossy(&copied.content).into_owned();
    assert!(content.contains("re") && !content.contains("RG") && !content.contains('S'), "only the box and its own state: {content}");
    paste_objects(&mut doc, 1, &copied, [0.0, 0.0]).unwrap();
    let pasted = page_shapes(&doc, 1).unwrap();
    assert_eq!(pasted.len(), 1);
    assert!(near(pasted[0].rect, [60.0, 80.0, 120.0, 120.0]), "{:?}", pasted[0].rect);
}

/// A CAD drawing: far more lines than the operators the other inventories work through. Its objects used to be refused.
#[test]
fn a_drawing_of_many_lines_lists_them_and_stays_editable() {
    let mut doc = pages(&"10 10 m 60 60 l S ".repeat(60_000));
    assert_eq!(page_shapes(&doc, 0).unwrap().len(), 60_000);
    assert!(editable_objects(&doc, 0).is_ok());
    move_objects(&mut doc, 0, &[shape(59_999)], [100.0, 0.0]).unwrap();
    assert!(near(page_shapes(&doc, 0).unwrap()[59_999].rect, [109.5, 9.5, 160.5, 60.5]));
}
