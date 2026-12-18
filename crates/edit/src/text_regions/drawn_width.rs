//! PdfCraft JA: how wide a source line is drawn, for fitting the glyphs of its rewritten row to it.
//!
//! A line's box runs from where its first glyph starts to where the pen is left, and a `TJ` array may end in an
//! adjustment that moves the pen though nothing is drawn after it: Ghostscript ends a heading of four characters with one
//! that takes the pen a whole character back. Measured to the pen, such a line is narrower than its glyphs, and the
//! rewrite squeezed every glyph of the edited row to match: a four-character heading to three quarters of its width.
//! The glyphs end where the line's last word does, so that is what is measured when the pen is left somewhere else.

use super::TextLine;

/// The width `line` is drawn at in user space: to the end of its last glyph when the pen is left elsewhere, else its box's.
pub(super) fn drawn_width(line: &TextLine) -> f64 {
    let boxed = line.rect[2] - line.rect[0];
    let end = line.ink.iter().map(|word| word[2]).fold(f64::NEG_INFINITY, f64::max);
    // Turned or mirrored text keeps its box, and so does a line that ends in spaces: its last word's end is not its own.
    if !line.upright() || line.origin.state.scale <= 0.0 || !end.is_finite() || line.text.ends_with(char::is_whitespace) {
        return boxed;
    }
    let inked = end - line.rect[0];
    // The spacing after the last glyph is the pen's too, and it is in the width the box is compared with. `Tz` scales it.
    let state = &line.origin.state;
    let slack = (state.char_spacing * state.scale).abs() * super::grouping::across(line) + line.size * 0.01;
    if inked > 0.0 && (inked - boxed).abs() > slack { inked } else { boxed }
}
