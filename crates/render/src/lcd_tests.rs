//! PdfCraft JA: pictures for striped LCD panels (サブピクセル表示).

use std::sync::Arc;

use super::{
    BITMAP_TEXT_TAG, BOLD_TEXT_TAG, HINT_BOTH_AXES_TAG, HINT_TEXT_TAG, LCD_REVERSED_TAG, LCD_TAG, LCD_VERTICAL_TAG, LINE_CONTRAST_SHIFT,
    SNAP_STROKES_TAG, TEXT_CONTRAST_SHIFT,
};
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
    // A slanted line keeps its place and its ink: it is drawn as it is.
    let slanted = page("0 0 0 RG 0 w 0 0 m 40 13 l S");
    let (a, b) = (ink(&render(&slanted, 0, None)), ink(&render(&slanted, SNAP_STROKES_TAG, None)));
    assert!(b * 20 > a * 19 && a * 20 > b * 19, "{a} {b}");
}

/// Text drawn as short strokes, as drawings often draw it, moves onto the pixels a stroke at a time as a whole: its
/// strokes come out crisper (fewer partly covered pixels) without the letter filling in (about the same ink). The
/// long line beside it still snaps.
#[test]
fn letters_drawn_as_lines_move_onto_the_pixels_whole() {
    // An "E" 3 points (6 pixels) tall, its strokes off the pixel grid.
    let letter = "0 0 0 RG 0.2 w 5.3 10.3 m 5.3 13.3 l 7.3 13.3 l S 5.3 11.8 m 6.8 11.8 l S 5.3 10.3 m 7.3 10.3 l S";
    let (plain, snapped) = (render(&page(letter), 0, None), render(&page(letter), SNAP_STROKES_TAG, None));
    // The strokes lie a tenth of a pixel off the grid, so even faint greys count.
    let partly = |p: &RenderedPage| pixels(p).iter().filter(|px| (1..=254).contains(&px[1])).count();
    assert!(partly(&snapped) < partly(&plain), "{} against {}", partly(&snapped), partly(&plain));
    let (a, b) = (ink(&plain), ink(&snapped));
    assert!(b * 10 < a * 11 && a * 10 < b * 11, "about the same ink: {a} {b}");
    let with_line = page(&format!("{letter} 0 w 0 30.3 m 40 30.3 l S"));
    assert_ne!(pixels(&render(&with_line, 0, None)), pixels(&render(&with_line, SNAP_STROKES_TAG, None)), "the long line snaps");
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

/// A 40 × 40 pt page whose content is `content`, with Inter embedded as the TrueType font /F1.
fn page_with_inter(content: &str) -> Arc<Vec<u8>> {
    let font = include_bytes!("../../../assets/fonts/Inter-Regular.ttf");
    let mut pdf = b"%PDF-1.7\n1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj\n2 0 obj << /Type /Pages /Kids [3 0 R] /Count 1 >> endobj\n".to_vec();
    pdf.extend_from_slice(b"3 0 obj << /Type /Page /Parent 2 0 R /MediaBox [0 0 40 40] /Contents 4 0 R\n");
    pdf.extend_from_slice(b"/Resources << /Font << /F1 5 0 R >> >> >> endobj\n");
    pdf.extend_from_slice(format!("4 0 obj << /Length {} >> stream\n{content}\nendstream endobj\n", content.len()).as_bytes());
    pdf.extend_from_slice(b"5 0 obj << /Type /Font /Subtype /TrueType /BaseFont /Inter /Encoding /WinAnsiEncoding /FontDescriptor 6 0 R >> endobj\n");
    pdf.extend_from_slice(b"6 0 obj << /Type /FontDescriptor /FontName /Inter /Flags 32 /FontBBox [-800 -300 2400 1000] /ItalicAngle 0\n");
    pdf.extend_from_slice(b"/Ascent 969 /Descent -242 /CapHeight 727 /StemV 80 /FontFile2 7 0 R >> endobj\n");
    pdf.extend_from_slice(format!("7 0 obj << /Length {0} /Length1 {0} >> stream\n", font.len()).as_bytes());
    pdf.extend_from_slice(font);
    pdf.extend_from_slice(b"\nendstream endobj\ntrailer << /Root 1 0 R >>\n%%EOF\n");
    Arc::new(pdf)
}

/// How many pixels are partly covered: neither the paper nor full ink.
fn greys(p: &RenderedPage) -> usize {
    pixels(p).iter().filter(|px| (32..=223).contains(&px[1])).count()
}

/// Text in an embedded TrueType font fitted to the pixels leaves fewer partly covered pixels: the tops, bottoms and
/// crossbars of its letters fill whole pixel rows. Text in a font with no tables to hint (the standard Helvetica)
/// and lines are drawn as before.
#[test]
fn hinted_text_fills_whole_pixels() {
    let text = "BT /F1 7 Tf 2 20.37 Td (EEEE) Tj ET";
    let pdf = page_with_inter(text);
    let (plain, hinted) = (render(&pdf, 0, None), render(&pdf, HINT_TEXT_TAG, None));
    assert!(ink(&plain) > 0, "the text is drawn");
    assert!(greys(&hinted) < greys(&plain), "{} against {}", greys(&hinted), greys(&plain));
    let standard = page(text);
    assert_eq!(pixels(&render(&standard, 0, None)), pixels(&render(&standard, HINT_TEXT_TAG, None)), "Helvetica is not hinted");
    let lines = page(UPRIGHT);
    assert_eq!(pixels(&render(&lines, 0, None)), pixels(&render(&lines, HINT_TEXT_TAG, None)), "lines are not text");
}

/// Fitted both ways, the strokes down the letters fill whole pixel columns too, so even fewer pixels are partly
/// covered than fitted by heights only; upright and turned a quarter round alike. Asked for without fitting, it
/// changes nothing.
#[test]
fn text_hinted_both_ways_fills_whole_pixels_across_too() {
    let both = HINT_TEXT_TAG | HINT_BOTH_AXES_TAG;
    for text in ["BT /F1 7 Tf 2.37 20.37 Td (HHHH) Tj ET", "BT /F1 7 Tf 0 1 -1 0 20.37 2.37 Tm (HHHH) Tj ET"] {
        let pdf = page_with_inter(text);
        let (heights, fitted) = (render(&pdf, HINT_TEXT_TAG, None), render(&pdf, both, None));
        assert!(ink(&fitted) > 0, "the text is drawn: {text}");
        let plain = render(&pdf, 0, None);
        assert!(
            greys(&fitted) < greys(&heights),
            "{text}: {} against {} (unfitted {}; same as unfitted: {}, as heights only: {})",
            greys(&fitted),
            greys(&heights),
            greys(&plain),
            pixels(&fitted) == pixels(&plain),
            pixels(&fitted) == pixels(&heights),
        );
        assert_eq!(pixels(&render(&pdf, HINT_BOTH_AXES_TAG, None)), pixels(&render(&pdf, 0, None)), "{text}: not without fitting");
    }
}

/// Darker edges: small text and a thin slanted line cover exactly the pixels they covered before, so nothing grows
/// and dense letters don't fill in. The text's partly covered pixels come out darker; the line's core comes out
/// darker and its faint fringe fainter, so its edges look sharper. Text contrast leaves a long thin line as it is
/// (a drawing keeps its thin lines light) but darkens a short stroke the size of a letter drawn as lines; line
/// contrast darkens the long line. A filled shape is drawn as before.
#[test]
fn contrast_darkens_text_and_thin_lines_without_growing_them() {
    let strong = 3 << TEXT_CONTRAST_SHIFT;
    let strong_lines = 3 << LINE_CONTRAST_SHIFT;
    // How much each pixel is covered, from 0 (paper) to 255 (black).
    let cover = |pdf: &Arc<Vec<u8>>, tag: u64| pixels(&render(pdf, tag, None)).iter().map(|px| 255 - px[1]).collect::<Vec<u8>>();
    let touched = |c: &[u8]| c.iter().map(|v| *v > 0).collect::<Vec<bool>>();
    let total = |c: &[u8]| c.iter().map(|v| u64::from(*v)).sum::<u64>();

    let text = page("BT /F1 6 Tf 2 20 Td (Hello) Tj ET");
    let (plain, dark) = (cover(&text, 0), cover(&text, strong));
    assert!(total(&plain) > 0, "the text is drawn");
    assert_eq!(touched(&dark), touched(&plain), "the text covers the same pixels");
    assert!(plain.iter().zip(&dark).all(|(a, b)| b >= a), "no pixel of the text is fainter");
    assert!(total(&dark) > total(&plain) + total(&plain) / 10, "{} against {}", total(&dark), total(&plain));

    let line = page("0 0 0 RG 0.3 w 0 0 m 40 13 l S");
    assert_eq!(cover(&line, strong), cover(&line, 0), "text contrast leaves a long line as it is");
    let dash = page("0 0 0 RG 0.3 w 2 2 m 7 6 l S");
    assert_eq!(cover(&dash, strong), cover(&dash, 0), "text contrast leaves a single short stroke, a dash, as it is");
    let letter = page("0 0 0 RG 0.3 w 2 2 m 5 6 l 8 2 l S");
    let (plain, dark) = (cover(&letter, 0), cover(&letter, strong));
    assert_eq!(touched(&dark), touched(&plain), "the letter-sized stroke covers the same pixels");
    assert!(plain.iter().zip(&dark).any(|(a, b)| *a >= 80 && b > a), "text contrast darkens a letter-sized stroke");
    let (plain, dark) = (cover(&line, 0), cover(&line, strong_lines));
    assert_eq!(touched(&dark), touched(&plain), "the line covers the same pixels");
    let pairs = || plain.iter().zip(&dark).map(|(a, b)| (*a, *b));
    assert!(pairs().filter(|(a, _)| *a >= 128).all(|(a, b)| b >= a), "the core is no fainter");
    assert!(pairs().any(|(a, b)| a >= 80 && b > a), "the core is darker");
    assert!(pairs().filter(|(a, _)| (1..=40).contains(a)).all(|(a, b)| b <= a), "the fringe is no darker");
    assert!(pairs().any(|(a, b)| (2..=40).contains(&a) && b < a), "the fringe is fainter");

    let fill = page("0 0 0 rg 5.3 5.3 20.4 7.7 re f");
    assert_eq!(pixels(&render(&fill, 0, None)), pixels(&render(&fill, strong | strong_lines, None)), "fills are drawn as before");
}

/// A thin dash with round ends, made wider to the minimum width while tuning, keeps flat ends, so its ends don't grow
/// with its width and close the gaps of a dotted line: it touches fewer pixels than drawn untuned, where the ends
/// grow. A dot, a stroke no longer than its width, keeps its round ends and is still drawn.
#[test]
fn a_widened_thin_dash_keeps_its_length() {
    let tuned = 1 << TEXT_CONTRAST_SHIFT;
    let touched = |p: &RenderedPage| pixels(p).iter().filter(|px| px[1] < 250).count();
    let dash = page("0 0 0 RG 1 J 0.1 w 10 20.3 m 14 20.3 l S");
    assert!(touched(&render(&dash, tuned, None)) < touched(&render(&dash, 0, None)));
    let dot = page("0 0 0 RG 1 J 0.1 w 20.3 20.3 m 20.3 20.3 l S");
    assert!(ink(&render(&dot, tuned, None)) > 0, "the dot is drawn");
}

/// A 40 × 40 pt page whose content is `content`, with a test font as the CID font /F1 (Identity-H): glyph 1 is an
/// outline square, and the font carries a pixel glyph for it at 8 pixels to the em only.
fn page_with_pixel_font(content: &str) -> Arc<Vec<u8>> {
    let font = pixel_font();
    let mut pdf = b"%PDF-1.7\n1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj\n2 0 obj << /Type /Pages /Kids [3 0 R] /Count 1 >> endobj\n".to_vec();
    pdf.extend_from_slice(b"3 0 obj << /Type /Page /Parent 2 0 R /MediaBox [0 0 40 40] /Contents 4 0 R\n");
    pdf.extend_from_slice(b"/Resources << /Font << /F1 5 0 R >> >> >> endobj\n");
    pdf.extend_from_slice(format!("4 0 obj << /Length {} >> stream\n{content}\nendstream endobj\n", content.len()).as_bytes());
    pdf.extend_from_slice(b"5 0 obj << /Type /Font /Subtype /Type0 /BaseFont /Pixels /Encoding /Identity-H /DescendantFonts [6 0 R] >> endobj\n");
    pdf.extend_from_slice(b"6 0 obj << /Type /Font /Subtype /CIDFontType2 /BaseFont /Pixels /CIDToGIDMap /Identity\n");
    pdf.extend_from_slice(b"/CIDSystemInfo << /Registry (Adobe) /Ordering (Identity) /Supplement 0 >> /DW 1000 /FontDescriptor 7 0 R >> endobj\n");
    pdf.extend_from_slice(b"7 0 obj << /Type /FontDescriptor /FontName /Pixels /Flags 4 /FontBBox [0 -200 1000 800] /ItalicAngle 0\n");
    pdf.extend_from_slice(b"/Ascent 800 /Descent -200 /CapHeight 700 /StemV 80 /FontFile2 8 0 R >> endobj\n");
    pdf.extend_from_slice(format!("8 0 obj << /Length {0} /Length1 {0} >> stream\n", font.len()).as_bytes());
    pdf.extend_from_slice(&font);
    pdf.extend_from_slice(b"\nendstream endobj\ntrailer << /Root 1 0 R >>\n%%EOF\n");
    Arc::new(pdf)
}

/// A TrueType font of two glyphs, 1000 units to the em: glyph 0 empty, glyph 1 a square from (100, 0) to (800, 700),
/// with an 8-pixel black-and-white pixel glyph for glyph 1 (EBLC and EBDT), a 6 × 6 block on the baseline.
fn pixel_font() -> Vec<u8> {
    fn be(out: &mut Vec<u8>, values: &[(i64, usize)]) {
        for &(value, bytes) in values {
            out.extend_from_slice(&value.to_be_bytes()[8 - bytes..]);
        }
    }
    let mut head = Vec::new();
    be(&mut head, &[(0x0001_0000, 4), (0x0001_0000, 4), (0, 4), (0x5F0F_3CF5, 4), (0x000B, 2), (1000, 2), (0, 8), (0, 8)]);
    be(&mut head, &[(0, 2), (0, 2), (800, 2), (700, 2), (0, 2), (6, 2), (2, 2), (0, 2), (0, 2)]);
    let mut hhea = Vec::new();
    be(&mut hhea, &[(0x0001_0000, 4), (800, 2), (-200, 2), (0, 2), (1000, 2), (0, 2), (0, 2), (800, 2), (1, 2), (0, 2), (0, 2)]);
    be(&mut hhea, &[(0, 2), (0, 2), (0, 2), (0, 2), (0, 2), (2, 2)]);
    let mut maxp = Vec::new();
    be(&mut maxp, &[(0x0001_0000, 4), (2, 2), (4, 2), (1, 2), (0, 2), (0, 2), (2, 2)]);
    be(&mut maxp, &[(0, 2), (0, 2), (0, 2), (0, 2), (0, 2), (0, 2), (0, 2), (0, 2)]);
    let mut hmtx = Vec::new();
    be(&mut hmtx, &[(1000, 2), (0, 2), (1000, 2), (100, 2)]);
    // One contour of four on-curve points, (100, 0) (100, 700) (800, 700) (800, 0), as 16-bit deltas.
    let mut glyf = Vec::new();
    be(&mut glyf, &[(1, 2), (100, 2), (0, 2), (800, 2), (700, 2), (3, 2), (0, 2)]);
    glyf.extend_from_slice(&[1, 1, 1, 1]);
    be(&mut glyf, &[(100, 2), (0, 2), (700, 2), (0, 2), (0, 2), (700, 2), (0, 2), (-700, 2)]);
    glyf.extend_from_slice(&[0, 0]);
    let mut loca = Vec::new();
    be(&mut loca, &[(0, 2), (0, 2), ((glyf.len() / 2) as i64, 2)]);
    // The pixel glyph: small metrics (height 6, width 6, bearing x 1, bearing y 6, advance 8), rows byte-aligned.
    let mut ebdt = Vec::new();
    be(&mut ebdt, &[(2, 2), (0, 2)]);
    ebdt.extend_from_slice(&[6, 6, 1, 6, 8]);
    ebdt.extend_from_slice(&[0b1111_1100; 6]);
    let glyph_len = (ebdt.len() - 4) as i64;
    let mut eblc = Vec::new();
    be(&mut eblc, &[(2, 2), (0, 2), (1, 4)]);
    // One size: its index subtables at offset 56, 24 bytes of them, one of them; line metrics across and down.
    be(&mut eblc, &[(56, 4), (24, 4), (1, 4), (0, 4)]);
    let line_metrics = [7u8, 0xFF, 8, 1, 0, 0, 0, 0, 7, 0xFF, 0, 0];
    eblc.extend_from_slice(&line_metrics);
    eblc.extend_from_slice(&line_metrics);
    be(&mut eblc, &[(1, 2), (1, 2), (8, 1), (8, 1), (1, 1), (1, 1)]);
    // The index subtable array (glyphs 1 to 1, its subtable 8 bytes on), then the subtable: format 1, image format 1,
    // the images from offset 4 of EBDT, glyph 1's image from 0 to its length.
    be(&mut eblc, &[(1, 2), (1, 2), (8, 4)]);
    be(&mut eblc, &[(1, 2), (1, 2), (4, 4), (0, 4), (glyph_len, 4)]);
    let tables: [(&[u8; 4], Vec<u8>); 8] =
        [(b"EBDT", ebdt), (b"EBLC", eblc), (b"glyf", glyf), (b"head", head), (b"hhea", hhea), (b"hmtx", hmtx), (b"loca", loca), (b"maxp", maxp)];
    let mut font = Vec::new();
    be(&mut font, &[(0x0001_0000, 4), (tables.len() as i64, 2), (128, 2), (3, 2), (0, 2)]);
    let mut offset = 12 + 16 * tables.len();
    let mut body = Vec::new();
    for (tag, data) in &tables {
        font.extend_from_slice(*tag);
        be(&mut font, &[(0, 4), (offset as i64, 4), (data.len() as i64, 4)]);
        body.extend_from_slice(data);
        while body.len() % 4 != 0 {
            body.push(0);
        }
        offset = 12 + 16 * tables.len() + body.len();
    }
    font.extend_from_slice(&body);
    font
}

/// Text at 8 pixels to the em, where its font has pixel glyphs, is drawn from them: every pixel of it is paper or
/// ink, the edges of the outline square at a fractional place drawn as before are grey; turned a quarter round
/// alike, and at 7.4 pixels, near enough below. At 9 pixels to the em, a whole pixel larger, and at 7 pixels, a
/// whole pixel smaller, it is drawn as before; so is everything with none asked.
#[test]
fn small_text_is_drawn_from_its_fonts_pixel_glyphs() {
    let near = ["BT /F1 4 Tf 5.3 20.37 Td <0001> Tj ET", "BT /F1 4 Tf 0 1 -1 0 20.37 5.3 Tm <0001> Tj ET", "BT /F1 3.7 Tf 5.3 20.37 Td <0001> Tj ET"];
    for text in near {
        let pdf = page_with_pixel_font(text);
        let (plain, pixel) = (render(&pdf, 0, None), render(&pdf, BITMAP_TEXT_TAG, None));
        assert!(greys(&plain) > 0, "{text}: the outline is drawn with grey edges");
        assert!(ink(&pixel) > 0, "{text}: the pixel glyph is drawn");
        assert_eq!(greys(&pixel), 0, "{text}: drawn from whole pixels");
    }
    for (size, far) in [(4.5, "9 pixels"), (3.5, "7 pixels")] {
        let far_off = page_with_pixel_font(&format!("BT /F1 {size} Tf 5.3 20.37 Td <0001> Tj ET"));
        assert_eq!(pixels(&render(&far_off, BITMAP_TEXT_TAG, None)), pixels(&render(&far_off, 0, None)), "no pixel glyph at {far}");
    }
}

/// A table's rule drawn as a thin filled rectangle (a web browser's tables are made of them) snaps as a thin stroke
/// does: thinner than a pixel, it is drawn in one row of pixels with the ink it had, not in two fainter rows; thicker,
/// in whole black rows. A wider rectangle is drawn as before.
#[test]
fn a_thin_filled_rule_snaps_to_whole_pixels() {
    let rows = |p: &RenderedPage| pixels(p).chunks(p.width as usize).filter(|row| row.iter().any(|px| px[1] < 250)).count();
    // 0.6 pixels thick, across two rows of pixels.
    let hairline = page("0 0 0 rg 5 10.3 30 0.3 re f");
    let (plain, snapped) = (render(&hairline, 0, None), render(&hairline, SNAP_STROKES_TAG, None));
    assert_eq!((rows(&plain), rows(&snapped)), (2, 1));
    assert!(ink(&snapped).abs_diff(ink(&plain)) * 20 < ink(&plain), "the rule keeps its ink");
    // 1.3 pixels thick.
    let rule = page("0 0 0 rg 5 10.3 30 0.65 re f");
    assert!(greys(&render(&rule, 0, None)) > 0);
    assert_eq!(greys(&render(&rule, SNAP_STROKES_TAG, None)), 0, "whole black rows");
    let block = page("0 0 0 rg 5.3 10.3 20 6 re f");
    assert_eq!(pixels(&render(&block, SNAP_STROKES_TAG, None)), pixels(&render(&block, 0, None)));
}
