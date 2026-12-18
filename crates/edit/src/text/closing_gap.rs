//! PdfCraft JA: where a run's box ends when its `TJ` array closes with an adjustment.
//!
//! Some writers close every `TJ` array with a number that takes the pen back by the last glyph's advance. Nothing is drawn
//! after it, and the next run is placed on its own. Boxed to the pen, such a run lost its last glyph: its paragraph was a
//! character narrower than its text, and the editor fitted each run's glyphs into the shorter box while a draft was typed.

/// The end of a run's box along its baseline, in text space from its start at 0: `glyphs`, where the pen is after the last
/// glyph, when what closes the array takes the pen back towards the start, else `pen`, where the array leaves it.
pub(super) fn box_end(glyphs: f64, pen: f64) -> f64 {
    if (pen - glyphs) * glyphs < 0.0 { glyphs } else { pen }
}
