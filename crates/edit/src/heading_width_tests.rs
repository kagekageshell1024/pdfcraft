//! PdfCraft JA: a row whose `TJ` ends in an adjustment keeps the width of its glyphs when it is edited.

use pdfcraft_cos::Document;

use crate::paragraph_spacing_tests::{page, reopen};
use crate::text;

/// From the first glyph of the page's first line to the end of its last.
fn glyphs_width(doc: &Document) -> f64 {
    let lines = text::text_lines(&reopen(doc), 0).unwrap();
    let ink = &lines[0].ink;
    ink.iter().map(|word| word[2]).fold(f64::MIN, f64::max) - ink.iter().map(|word| word[0]).fold(f64::MAX, f64::min)
}

/// A run is boxed to the end of its last glyph when the number closing its `TJ` takes the pen back, and to the pen when
/// that number moves it on: the box is what the paragraph's width and the editor's fit of the run are taken from.
#[test]
fn a_run_closing_with_a_backward_adjustment_is_boxed_to_its_last_glyph() {
    let width = |content: &str| {
        let lines = text::text_lines(&reopen(&page(content)), 0).unwrap();
        (lines[0].rect[2] - lines[0].rect[0], lines[0].ink.iter().map(|word| word[2]).fold(f64::MIN, f64::max) - lines[0].rect[0])
    };
    let (plain, glyphs) = width("BT /F1 10 Tf 72 700 Td (Head) Tj ET");
    let (back, back_glyphs) = width("BT /F1 10 Tf 72 700 Td [(Head) 1000] TJ ET");
    let (on, _) = width("BT /F1 10 Tf 72 700 Td [(Head) -1000] TJ ET");
    assert!((plain - glyphs).abs() < 0.01 && (back_glyphs - glyphs).abs() < 0.01, "{plain}, {glyphs}, {back_glyphs}");
    assert!((back - plain).abs() < 0.01, "taken back, the box is still {plain} wide: {back}");
    assert!(on > plain + 9.0, "moved on, the box follows the pen: {plain} became {on}");
}

/// Ghostscript ends a heading's `TJ` with an adjustment that takes the pen a whole character back. The row's box then
/// ended a character short of its glyphs, and an edit squeezed every glyph to that: `Head` with two letters added came
/// out narrower than `Head` had been.
#[test]
fn letters_added_to_a_row_ending_in_an_adjustment_make_it_wider() {
    let mut doc = page("BT /F1 10 Tf 72 700 Td [(Head) 1000] TJ ET");
    let before = glyphs_width(&doc);
    // A range style takes the styled path, as a paragraph of several fonts does.
    let range =
        text::RangeStyle { range: 0..3, family: None, resource: None, size: None, color: None, underline: None, char_spacing: None, scale: None };
    let style = text::BlockStyle { ranges: vec![range], ..Default::default() };
    text::rewrite_block(&mut doc, 0, 0, Some("Header"), &style).unwrap();
    let after = glyphs_width(&doc);
    assert!(after > before * 1.2, "{before} became {after}");
}
