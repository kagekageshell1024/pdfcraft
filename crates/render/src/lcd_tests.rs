//! PdfCraft JA: pictures for striped LCD panels (サブピクセル表示).

use std::sync::Arc;

use super::{LCD_REVERSED_TAG, LCD_TAG, LCD_VERTICAL_TAG};
use crate::{PageRenderer, RenderConfig, RenderRequest, RenderedPage, RequestKind, Tile};

/// A 40 × 40 pt page whose content is `content`.
fn page(content: &str) -> Arc<Vec<u8>> {
    let mut pdf = b"%PDF-1.7\n1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj\n2 0 obj << /Type /Pages /Kids [3 0 R] /Count 1 >> endobj\n3 0 obj << /Type /Page /Parent 2 0 R /MediaBox [0 0 40 40] /Contents 4 0 R >> endobj\n".to_vec();
    pdf.extend_from_slice(format!("4 0 obj << /Length {} >> stream\n{content}\nendstream endobj\ntrailer << /Root 1 0 R >>\n%%EOF\n", content.len()).as_bytes());
    Arc::new(pdf)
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
