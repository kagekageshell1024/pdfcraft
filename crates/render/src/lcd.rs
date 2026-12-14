//! PdfCraft JA: サブピクセル表示 (docs/my-fork/sharper-display.md).
//!
//! A screen picture for a striped LCD panel, whose pixels are a red, a green and a blue stripe side by side. The
//! page is drawn three times as finely across the stripes, and each pixel takes its red, green and blue from the
//! sample under that colour's stripe, so glyph edges fall on thirds of a pixel. The samples are first evened out
//! along the stripes' direction by a five-tap low-pass filter, which keeps colour fringes faint.
//!
//! It is asked for with tag bits, so no request changes shape, and only the rasterizing step does more work: the
//! document is read and its fonts and images decoded once, as for any picture. A picture that would pass the
//! renderer's limits when drawn more finely is drawn as usual.

use craft_pdf::raster::Options as RasterOptions;

use crate::pixels::Pixels;
use crate::raster::{MAX_PIXELS, MAX_SIDE};

/// The tag bit asking for a picture for a striped LCD panel.
pub const LCD_TAG: u64 = 1 << 56;
/// With [`LCD_TAG`]: the stripes lie across the picture's height (one above another), not across its width.
pub const LCD_VERTICAL_TAG: u64 = 1 << 55;
/// With [`LCD_TAG`]: the stripes are blue, green, red in the direction the picture's coordinates grow, not red,
/// green, blue.
pub const LCD_REVERSED_TAG: u64 = 1 << 54;

/// The tag bit asking for thin strokes across or down the screen to be snapped to whole screen pixels (hayro's
/// `screen` patch; docs/my-fork/drawing-display.md).
pub const SNAP_STROKES_TAG: u64 = 1 << 53;
/// The tag bit asking for small outline glyphs to be drawn a little bolder.
pub const BOLD_TEXT_TAG: u64 = 1 << 52;
/// The tag bit asking for outline glyphs to be fitted to the screen's pixels (hayro's `hint` patch).
pub const HINT_TEXT_TAG: u64 = 1 << 51;
/// With [`HINT_TEXT_TAG`]: the tag bit asking for glyphs to be fitted both ways, their widths as well as their
/// heights, so the strokes down small letters come out one solid pixel wide (hayro's `hint` patch).
pub const HINT_BOTH_AXES_TAG: u64 = 1 << 46;
/// The tag bit asking for small glyphs to be drawn from their font's own pixel glyphs where it has them for the size
/// (hayro's `pixel_glyphs` patch).
pub const BITMAP_TEXT_TAG: u64 = 1 << 45;
/// Two tag bits asking for the edges of small outline glyphs to be drawn darker: 0 not at all, then light, medium
/// and strong ([`TEXT_CONTRAST_SHIFT`] gives their place).
pub const TEXT_CONTRAST_TAG: u64 = 0b11 << TEXT_CONTRAST_SHIFT;
/// Where the [`TEXT_CONTRAST_TAG`] bits sit: the level is `(tag >> TEXT_CONTRAST_SHIFT) & 0b11`.
pub const TEXT_CONTRAST_SHIFT: u32 = 49;
/// Two tag bits asking for the edges of thin lines (other than text and letters drawn as lines) to be drawn darker,
/// with the levels of [`TEXT_CONTRAST_TAG`] ([`LINE_CONTRAST_SHIFT`] gives their place).
pub const LINE_CONTRAST_TAG: u64 = 0b11 << LINE_CONTRAST_SHIFT;
/// Where the [`LINE_CONTRAST_TAG`] bits sit: the level is `(tag >> LINE_CONTRAST_SHIFT) & 0b11`.
pub const LINE_CONTRAST_SHIFT: u32 = 47;

/// How much bolder small glyphs are drawn, in screen pixels of outline stroke (half on each side).
const BOLD_PIXELS: f64 = 0.35;
/// The contrast (hayro's `ScreenTuning::text_contrast` and `line_contrast`) of each level of [`TEXT_CONTRAST_TAG`] and
/// [`LINE_CONTRAST_TAG`].
const TEXT_CONTRAST: [f64; 4] = [0.0, 1.0, 2.0, 4.0];

/// How many samples a pixel is drawn from across the stripes: one per stripe.
const TIMES: usize = 3;
/// The low-pass filter over five neighbouring samples, in 256ths; it sums to 256.
const FILTER: [u32; 5] = [8, 77, 86, 77, 8];

/// How a picture's stripes lie.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Lcd {
    vertical: bool,
    reversed: bool,
}

impl Lcd {
    /// The stripes `tag` asks for; `None` without [`LCD_TAG`].
    pub(crate) fn of(tag: u64) -> Option<Self> {
        (tag & LCD_TAG != 0).then_some(Self { vertical: tag & LCD_VERTICAL_TAG != 0, reversed: tag & LCD_REVERSED_TAG != 0 })
    }

    /// The axis the samples are taken along: 0 across the width, 1 across the height.
    fn axis(self) -> usize {
        usize::from(self.vertical)
    }
}

/// The renderer's screen tuning for a request tagged `tag` whose picture is drawn for the stripes `lcd` (as
/// [`stretched`] left them); `None` when the request asks for none of it, so it draws exactly as before. A picture
/// for the stripes always has one, so its thin strokes stay a screen pixel wide rather than a device pixel.
pub(crate) fn tuning(tag: u64, lcd: Option<Lcd>) -> Option<hayro::ScreenTuning> {
    let snap_strokes = tag & SNAP_STROKES_TAG != 0;
    let bold = tag & BOLD_TEXT_TAG != 0;
    let hint_text = tag & HINT_TEXT_TAG != 0;
    let hint_both_axes = hint_text && tag & HINT_BOTH_AXES_TAG != 0;
    let bitmap_text = tag & BITMAP_TEXT_TAG != 0;
    let contrast = ((tag >> TEXT_CONTRAST_SHIFT) & 0b11) as usize;
    let lines = ((tag >> LINE_CONTRAST_SHIFT) & 0b11) as usize;
    if lcd.is_none() && !snap_strokes && !bold && !hint_text && !bitmap_text && contrast == 0 && lines == 0 {
        return None;
    }
    let (text_contrast, line_contrast) = (TEXT_CONTRAST[contrast], TEXT_CONTRAST[lines]);
    let mut grid = [1.0, 1.0];
    if let Some(lcd) = lcd {
        grid[lcd.axis()] = TIMES as f64;
    }
    Some(hayro::ScreenTuning {
        grid,
        snap_strokes,
        text_bold: if bold { BOLD_PIXELS } else { 0.0 },
        hint_text,
        hint_both_axes,
        bitmap_text,
        text_contrast,
        line_contrast,
    })
}

/// `options` drawing three times as finely across `lcd`'s stripes; `options` as they are, with no stripes, when there
/// are none or the finer picture would pass the renderer's limits.
pub(crate) fn stretched(options: RasterOptions, lcd: Option<Lcd>) -> (RasterOptions, Option<Lcd>) {
    let (Some(lcd), Some(size)) = (lcd, options.size) else { return (options, None) };
    let axis = lcd.axis();
    let (mut finer, mut scale, mut offset) = (size, options.scale, options.offset);
    finer[axis] = finer[axis].saturating_mul(TIMES as u32);
    scale[axis] *= TIMES as f32;
    offset[axis] *= TIMES as f32;
    let [w, h] = finer.map(|side| side as f32);
    if w > MAX_SIDE || h > MAX_SIDE || w * h > MAX_PIXELS {
        return (options, None);
    }
    (RasterOptions { scale, size: Some(finer), offset, ..options }, Some(lcd))
}

/// The picture asked for, from the finer one `width` × `height` that [`stretched`] options drew: each pixel's red,
/// green and blue are the filtered samples under those stripes, its alpha the filtered middle one. With no stripes
/// (or a picture too small to take apart) the picture is returned as it is.
pub(crate) fn filtered(lcd: Option<Lcd>, width: u32, height: u32, finer: Pixels) -> (u32, u32, Pixels) {
    let Some(lcd) = lcd else { return (width, height, finer) };
    let (w, h) = (width as usize, height as usize);
    let (out_w, out_h) = if lcd.vertical { (w, h / TIMES) } else { (w / TIMES, h) };
    if out_w == 0 || out_h == 0 {
        return (width, height, finer);
    }
    let Some(mut out) = Pixels::zeroed(out_w, out_h) else { return (width, height, finer) };
    // The samples along one line across the stripes: a row (horizontal stripes) or a column (vertical).
    let (lines, along, step, next_line) = if lcd.vertical { (w, h, w, 1) } else { (h, w, 1, w) };
    let out_along = along / TIMES;
    let src: &[u8] = &finer;
    let dst = out.bytes_mut();
    let mut line = vec![[0u8; 4]; along];
    for l in 0..lines {
        for (k, sample) in line.iter_mut().enumerate() {
            let at = (l * next_line + k * step) * 4;
            if let Some(px) = src.get(at..at + 4).and_then(|p| <[u8; 4]>::try_from(p).ok()) {
                *sample = px;
            }
        }
        for i in 0..out_along {
            let px = pixel_of(&line, i, lcd.reversed);
            let (x, y) = if lcd.vertical { (l, i) } else { (i, l) };
            let at = (y * out_w + x) * 4;
            if let Some(slot) = dst.get_mut(at..at + 4) {
                slot.copy_from_slice(&px);
            }
        }
    }
    (out_w as u32, out_h as u32, out)
}

/// Pixel `i` of a line of finer samples (premultiplied RGBA): red, green and blue each filtered around the sample
/// under its stripe, alpha around the middle one, no channel above the alpha.
fn pixel_of(line: &[[u8; 4]], i: usize, reversed: bool) -> [u8; 4] {
    let last = line.len().saturating_sub(1);
    let filtered = |centre: usize, channel: usize| -> u8 {
        let mut sum = 0u32;
        for (t, weight) in FILTER.iter().enumerate() {
            let k = (centre + t).saturating_sub(2).min(last);
            sum += weight * line.get(k).and_then(|s| s.get(channel)).map_or(0, |v| u32::from(*v));
        }
        u8::try_from((sum + 128) / 256).unwrap_or(u8::MAX)
    };
    let first = i * TIMES;
    let alpha = filtered(first + 1, 3);
    let stripe = |channel: usize| if reversed { first + (TIMES - 1 - channel) } else { first + channel };
    [filtered(stripe(0), 0).min(alpha), filtered(stripe(1), 1).min(alpha), filtered(stripe(2), 2).min(alpha), alpha]
}

#[cfg(test)]
#[path = "lcd_tests.rs"]
mod tests;
