//! PdfCraft JA patch: small glyphs drawn from their font's own pixel glyphs (docs/my-fork/drawing-display.md in
//! PdfCraft).
//!
//! Some fonts carry, beside their outlines, glyphs drawn pixel by pixel for small sizes (embedded bitmaps, the EBDT
//! table): the Japanese fonts that come with Windows have them from 7 to 22 pixels to the em, and that is how
//! Windows shows small Japanese text, every stroke one solid pixel wide. While a screen render asks for it
//! ([`ScreenTuning::bitmap_text`](crate::ScreenTuning::bitmap_text)), a glyph whose font has a pixel glyph for the
//! size it shows on screen, rounded to a whole pixel, is drawn from that pixel glyph: each of its pixels on a screen
//! pixel, its start on the nearest whole pixel. Where the size is not a whole pixel the glyph shows that much larger
//! or smaller (half a pixel to the em at most); the spacing between glyphs stays as it is.
//!
//! Drawn as before: text slanted or turned other than by quarter turns, stretched wider or narrower than its height,
//! glyphs whose outline the reader changed from the font's own, fonts without pixel glyphs for the size, and pixel
//! glyphs in colour or with more than black and white. With none asked for, nothing here changes a pixel.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use hayro_interpret::CacheKey;
use hayro_interpret::font::OutlineGlyph;
use kurbo::{Affine, BezPath, Rect, Shape};
use skrifa::FontRef;
use skrifa::bitmap::{BitmapData, BitmapStrikes, Origin};

use crate::hint::{SQUARE, UNITS, fonts_own_outline, quarter_turned};
use crate::screen::{current, to_screen};

/// The smallest and largest sizes, in screen pixels to the em, drawn from pixel glyphs.
const FROM: f64 = 6.5;
const UP_TO: f64 = 32.5;
/// How many glyphs a thread keeps before it starts again.
const KEEP_GLYPHS: usize = 20_000;

thread_local! {
    /// Each glyph at each size, as the pixels to fill (in pixels, the baseline at 0, up the page); `None`: drawn as
    /// before.
    static PIXELS: RefCell<HashMap<(u128, u32), Option<Rc<BezPath>>>> = RefCell::new(HashMap::new());
}

/// While tuning with pixel glyphs on: the pixels to fill for `glyph` (whose outline, in font units, is `outline`)
/// drawn through `transform`, and the transform to fill them through; `None` to draw the glyph otherwise.
pub(crate) fn pixel_glyph(glyph: &OutlineGlyph, outline: &BezPath, transform: Affine) -> Option<(Rc<BezPath>, Affine)> {
    let tuning = current().filter(|t| t.bitmap_text)?;
    let screen = to_screen(transform, tuning.grid);
    let (height, width, _) = quarter_turned(screen)?;
    let pixels = height * UNITS;
    if !(pixels.is_finite() && (FROM..=UP_TO).contains(&pixels) && (width - height).abs() <= SQUARE * height) {
        return None;
    }
    let ppem = pixels.round() as u32;
    let key = (glyph.identifier().cache_key(), ppem);
    let path = PIXELS.with(|kept| {
        let mut kept = kept.borrow_mut();
        if let Some(found) = kept.get(&key) {
            return found.clone();
        }
        if kept.len() >= KEEP_GLYPHS {
            kept.clear();
        }
        let path = font_pixels(glyph, outline, ppem).map(Rc::new);
        kept.insert(key, path.clone());
        path
    })?;
    // One of the glyph's pixels is one screen pixel, turned and flipped as the glyph is; its start on a whole pixel.
    let [a, b, c, d, e, f] = (screen * Affine::scale(UNITS / pixels)).as_coeffs();
    Some((path, Affine::scale_non_uniform(tuning.grid[0], tuning.grid[1]) * Affine::new([a, b, c, d, e.round(), f.round()])))
}

/// The pixels of `glyph`'s pixel glyph at exactly `ppem` pixels to the em, as squares one unit wide, the baseline at 0
/// and up the page; `None` when its font has none, or it is in colour or in shades of grey, or the reader changed
/// the glyph's outline from the font's own.
fn font_pixels(glyph: &OutlineGlyph, outline: &BezPath, ppem: u32) -> Option<BezPath> {
    let data = glyph.font_data()?;
    let font = FontRef::from_index(data.data.as_ref().as_ref(), data.index).ok()?;
    let strike = BitmapStrikes::new(&font).iter().find(|s| s.ppem() == ppem as f32)?;
    let bitmap = strike.get(glyph.glyph_id())?;
    let BitmapData::Mask(mask) = &bitmap.data else { return None };
    if mask.bpp != 1 || bitmap.placement_origin != Origin::TopLeft || bitmap.ppem_x != bitmap.ppem_y {
        return None;
    }
    if !fonts_own_outline(&font, glyph, outline) {
        return None;
    }
    let (width, height) = (bitmap.width as usize, bitmap.height as usize);
    let ink = mask.decode(bitmap.width, bitmap.height).ok()?;
    let (left, top) = (f64::from(bitmap.inner_bearing_x), f64::from(bitmap.inner_bearing_y));
    let mut path = BezPath::new();
    for row in 0..height {
        let y = top - row as f64;
        let mut col = 0;
        while col < width {
            if ink.get(row * width + col).copied().unwrap_or(0) < 128 {
                col += 1;
                continue;
            }
            // A run of inked pixels along the row is one rectangle.
            let start = col;
            while col < width && ink.get(row * width + col).copied().unwrap_or(0) >= 128 {
                col += 1;
            }
            path.extend(Rect::new(left + start as f64, y - 1.0, left + col as f64, y).path_elements(0.1));
        }
    }
    (!path.elements().is_empty()).then_some(path)
}
