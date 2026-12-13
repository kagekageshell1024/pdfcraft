//! PdfCraft JA: pictures for striped LCD panels (サブピクセル表示).

use std::sync::Arc;

use super::{BOLD_TEXT_TAG, LCD_REVERSED_TAG, LCD_TAG, LCD_VERTICAL_TAG, SNAP_STROKES_TAG};
use crate::{PageRenderer, RenderConfig, RenderRequest, RenderedPage, RequestKind, Tile};

/// A 40 × 40 pt page whose content is `content`, with Helvetica as /F1.
fn page(content: &str) -> Arc<Vec<u8>> {
    let mut pdf = b"%PDF-1.7\n1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj\n2 0 obj << /Type /Pages /Kids [3 0 R] /Count 1 >> endobj\n".to_vec();
    pdf.extend_from_slice(b"3 0 obj << /Type /Page /Parent 2 0 R /MediaBox [0 0 40 40] /Contents 4 0 R\n");
    pdf.extend_from_slice(b"/Resources << /Font << /F1 5 0 R >> >> >> endobj\n");
    pdf.extend_from_slice(format!("4 0 obj << /Length {} >> stream\n{content}\nendstream endobj\n", content.len()).as_bytes());
    pdf.extend_from_slice(b"5 0 obj << /Type /Font /Subtype /Type1 /BaseFont /Helvetica >> endobj\ntrailer << /Root 1 0 R >>\n%%EOF\n");
    Arc::new(pdf)
}

/// How much ink the picture holds: the sum of how far each pixel's green is below white.
fn ink(p: &RenderedPage) -> u64 {
    pixels(p).iter().map(|px| u64::from(255 - px[1])).sum()
}

/// A thin black line up the page, its edges between pixels.
const UPRIGHT: &str = "0 0 0 RG 0.4 w 10.3 0 m 10.3 40 l S";
/// The same line across the page.
const ACROSS: &str = "0 0 0 RG 0.4 w 0 10.3 m 40 10.3 l S";

fn render(pdf: &Arc<Vec<u8>>, tag: u64, tile: Option<Tile>) -> RenderedPage {
    let mut r = PageRenderer::new(pdf.clone(), RenderConfig::default());
    let out = r.render(RenderRequest { page: 0, kind: RequestKind::Pixels, tile, scale: 2.0, tag, ..Default::default() });
    assert!(out.error.is_none(), "{:?}", out.error);
    out
}

/// The RGBA of every pixel.
fn pixels(p: &RenderedPage) -> Vec<[u8; 4]> {
    p.rgba.as_chunks::<4>().0.to_vec()
}

fn coloured(p: &RenderedPage) -> bool {
    pixels(p).iter().any(|[r, g, b, _]| r != g || g != b)
}

/// A picture for the stripes is the size of the plain one, and the line's grey edges become coloured: each colour
/// is drawn from where its stripe lies.
#[test]
fn stripes_keep_the_size_and_colour_the_edges() {
    let pdf = page(UPRIGHT);
    let plain = render(&pdf, 0, None);
    let striped = render(&pdf, LCD_TAG, None);
    assert_eq!((striped.width, striped.height), (plain.width, plain.height));
    assert!(!coloured(&plain), "a black line on white is drawn in greys");
    assert!(coloured(&striped), "the stripes tell the edges apart by colour");
    // Away from the line the page is the same white.
    assert_eq!(pixels(&striped).first(), pixels(&plain).first());
}

/// Blue, green, red stripes take red and blue from the other ends: the colours swap.
#[test]
fn reversed_stripes_swap_red_and_blue() {
    let pdf = page(UPRIGHT);
    let rgb = pixels(&render(&pdf, LCD_TAG, None));
    let bgr = pixels(&render(&pdf, LCD_TAG | LCD_REVERSED_TAG, None));
    assert_eq!(rgb.len(), bgr.len());
    for (a, b) in rgb.iter().zip(&bgr) {
        assert_eq!([a[2], a[1], a[0], a[3]], *b);
    }
}

/// Stripes across the width tell apart only edges that run up the page, and stripes one above another only edges
/// that run across it: the picture is drawn more finely along the right axis.
#[test]
fn the_stripes_axis_decides_which_edges_are_coloured() {
    let across = page(ACROSS);
    assert!(!coloured(&render(&across, LCD_TAG, None)), "a line across the page has no edge across the stripes");
    assert!(coloured(&render(&across, LCD_TAG | LCD_VERTICAL_TAG, None)));
    let upright = page(UPRIGHT);
    assert!(!coloured(&render(&upright, LCD_TAG | LCD_VERTICAL_TAG, None)));
}

/// A tile shows the same pixels as the whole page in its place (but for its own edge columns, where the filter has
/// no neighbours beyond the tile).
#[test]
fn a_striped_tile_is_its_part_of_the_page() {
    let pdf = page(UPRIGHT);
    let whole = render(&pdf, LCD_TAG, None);
    let tile = render(&pdf, LCD_TAG, Some(Tile { x: 10, y: 0, w: 30, h: 80 }));
    assert_eq!((tile.width, tile.height), (30, 80));
    let (whole_px, tile_px) = (pixels(&whole), pixels(&tile));
    for y in 0..80usize {
        for x in 1..29usize {
            assert_eq!(tile_px[y * 30 + x], whole_px[y * whole.width as usize + x + 10], "({x}, {y})");
        }
    }
    assert!(coloured(&tile), "the line is in the tile");
}

/// A zero-width line is drawn a screen pixel wide. A picture drawn three times as finely across the stripes still
/// draws it a whole screen pixel wide, not a third of one, so it holds about as much ink as the plain picture.
#[test]
fn a_hairline_stays_a_screen_pixel_wide_for_the_stripes() {
    let pdf = page("0 0 0 RG 0 w 10.5 0 m 10.5 40 l S");
    let (plain, striped) = (ink(&render(&pdf, 0, None)), ink(&render(&pdf, LCD_TAG, None)));
    assert!(striped * 4 > plain * 3, "{striped} against {plain}");
}

/// A hairline between two pixel rows is drawn as two grey rows; snapped, it is one solid row with the same ink.
#[test]
fn snapping_draws_a_hairline_as_one_solid_row() {
    let pdf = page("0 0 0 RG 0 w 0 10.5 m 40 10.5 l S");
    let darkest = |p: &RenderedPage| pixels(p).iter().map(|px| px[1]).min().unwrap_or(255);
    let plain = render(&pdf, 0, None);
    let snapped = render(&pdf, SNAP_STROKES_TAG, None);
    assert!(darkest(&plain) > 64, "between rows: two greys");
    assert!(darkest(&snapped) < 16, "on a row: solid");
    let (a, b) = (ink(&plain), ink(&snapped));
    assert!(b * 5 > a * 4 && a * 5 > b * 4, "about the same ink: {a} {b}");
    // A slanted line keeps its place and its ink: only its width rounds, to the pixel it already is.
    let slanted = page("0 0 0 RG 0 w 0 0 m 40 13 l S");
    let (a, b) = (ink(&render(&slanted, 0, None)), ink(&render(&slanted, SNAP_STROKES_TAG, None)));
    assert!(b * 20 > a * 19 && a * 20 > b * 19, "{a} {b}");
}

/// Small text is drawn with more ink when asked to be bolder; nothing else on the page changes.
#[test]
fn bold_text_holds_more_ink() {
    let pdf = page("BT /F1 6 Tf 2 20 Td (Hello) Tj ET");
    let (plain, bold) = (ink(&render(&pdf, 0, None)), ink(&render(&pdf, BOLD_TEXT_TAG, None)));
    assert!(plain > 0, "the text is drawn");
    assert!(bold > plain + plain / 10, "{bold} against {plain}");
    let lines = page(UPRIGHT);
    assert_eq!(pixels(&render(&lines, 0, None)), pixels(&render(&lines, BOLD_TEXT_TAG, None)), "lines are not text");
}
