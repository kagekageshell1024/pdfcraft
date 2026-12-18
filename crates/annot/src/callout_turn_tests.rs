//! PdfCraft JA: a callout added to a turned page has its text laid out as the page is shown.

use super::*;

fn callout(doc: &mut Document, rect: [f64; 4]) -> Dict {
    let knee = [rect[0] - 12.0, (rect[1] + rect[3]) / 2.0];
    let mut c = new(0, Shape::Callout { rect, knee, point: [200.0, 460.0], font_size: 10.0, ending: LineEnding::OpenArrow });
    c.contents = "one two three four five six".into();
    let i = add_annotation(doc, &c, &meta("c")).unwrap();
    list(doc, 0)[i].clone()
}

/// The text between `BT` and `ET` of an appearance: what it shows and where each line starts.
fn lines(content: &str) -> usize {
    content.split("BT").nth(1).and_then(|t| t.split("ET").next()).map_or(0, |t| t.matches("Tj").count() + t.matches("TJ").count())
}

/// On a page turned a quarter the lines are drawn in the box turned back (a `cm` inside the
/// appearance) and wrap at the box's displayed width, which is its user-space height. (They were
/// drawn along the user-space axes: sideways on the page as shown.)
#[test]
fn a_callout_on_a_turned_page_has_its_text_upright_as_shown() {
    // Tall and narrow in user space: wide and low as a quarter-turned page shows it.
    let tall = [300.0, 500.0, 330.0, 700.0];
    let mut upright = fixture();
    let straight = callout(&mut upright, tall);
    let straight_content = ap_content(&upright, &straight);
    assert!(straight.get(b"PCTextRotate").is_none());
    assert!(!straight_content.contains(" cm\n"), "{straight_content}");
    for turn in [90, 270] {
        let mut doc = fixture();
        let page = page_refs(&doc).unwrap()[0];
        doc.update_dict(page, |d| d.set(b"Rotate".to_vec(), Object::Int(turn))).unwrap();
        let turned = callout(&mut doc, tall);
        assert_eq!(turned.get(b"PCTextRotate").and_then(Object::as_int), Some(turn));
        let content = ap_content(&doc, &turned);
        assert!(content.contains(" cm\n") && content.trim_end().ends_with('Q'), "{turn}°: {content}");
        assert!(lines(&content) < lines(&straight_content), "{turn}°: {content}\nupright: {straight_content}");
    }
}
