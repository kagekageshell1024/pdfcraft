//! PdfCraft JA patch: glyphs fitted to the screen's pixels (docs/my-fork/drawing-display.md in PdfCraft).
//!
//! While a screen render asks for it ([`ScreenTuning::hint_text`](crate::ScreenTuning::hint_text)), an outline glyph
//! of a TrueType or OpenType font is drawn from its font's outline hinted at the size it shows on screen, with light
//! hinting: the heights in it (its horizontal stems, baseline, x-height and cap height) land on whole pixels, while
//! its widths and the spacing between glyphs stay as they are. Its baseline moves to the nearest whole pixel, at most
//! half a pixel. Asked to fit both ways ([`ScreenTuning::hint_both_axes`](crate::ScreenTuning::hint_both_axes)), it
//! is hinted fully instead (the hinting meant for black-and-white pixels), always by the automatic hinter, since a
//! font's own instructions mostly fit heights only: the strokes down a letter land on whole pixels too, so a small
//! letter's strokes come out one solid pixel wide, and the glyph's start moves to the nearest whole pixel both ways;
//! the spacing between glyphs stays as it is. With none asked for, nothing here changes a
//! pixel, so print, export and every other render draw as before.
//!
//! Drawn as before: Type 1 and bare CFF fonts (they have no font tables to hint with), Type 3 glyphs, fonts whose
//! glyphs are built by their own instructions (some CJK fonts, which hayro already hints), text slanted or turned
//! other than by quarter turns, sizes outside [`HINT_FROM`]..=[`HINT_UP_TO`] pixels, and glyphs whose outline the
//! reader changed from the font's own (a substitute font stretched to the PDF's widths, a simulated bold). Text
//! stretched wider or narrower than its height is fitted by its heights only, even when both ways are asked for.

use std::cell::RefCell;
use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::rc::Rc;

use hayro_interpret::CacheKey;
use hayro_interpret::font::OutlineGlyph;
use kurbo::{Affine, BezPath, Rect, Shape};
use skrifa::instance::{LocationRef, Size};
use skrifa::outline::{DrawSettings, Engine, GlyphStyles, HintingInstance, HintingOptions, OutlinePen, SmoothMode, Target};
use skrifa::{FontRef, MetadataProvider};

use crate::screen::{current, to_screen};

/// The units to an em that hayro's glyph outlines are drawn in.
pub(crate) const UNITS: f64 = 1000.0;
/// The smallest size hinted, in screen pixels to the em: smaller letters are not read.
const HINT_FROM: f64 = 4.0;
/// The largest size hinted, in screen pixels to the em: larger letters gain little.
const HINT_UP_TO: f64 = 72.0;
/// Sizes are hinted in steps of this many to a pixel, so the glyphs of one size share their font's hinting.
const STEPS: f64 = 64.0;
/// How many glyphs, and how many font sizes, a thread keeps hinted before it starts again.
const KEEP_GLYPHS: usize = 20_000;
const KEEP_SIZES: usize = 256;
/// How far, in font units, the reader's outline may lie from the font's own and still be taken for it.
const SAME_OUTLINE: f64 = 2.0;
/// How far, in pixels, hinting may move a glyph's box; further is taken for a fault in the font's instructions.
const MOVES_UP_TO: f64 = 2.5;
/// Marks a size step hinted both ways, so the two hintings of one size are kept apart (a step is below 2^13).
const BOTH_AXES: u32 = 1 << 20;
/// How far apart, as a share, a glyph's width and height on screen may be and still be hinted both ways.
pub(crate) const SQUARE: f64 = 0.01;

/// What is kept of a font.
#[derive(Default)]
struct Face {
    /// The automatic hinter's reading of the font, made once.
    styles: Option<GlyphStyles>,
    /// The font's hinting at each size step; `None` where the font can't be hinted.
    sizes: HashMap<u32, Option<HintingInstance>>,
}

/// What a thread keeps hinted.
#[derive(Default)]
struct Hinted {
    faces: HashMap<u128, Face>,
    /// Each glyph at each size step; `None`: drawn as before.
    glyphs: HashMap<(u128, u32), Option<Rc<BezPath>>>,
    sizes: usize,
}

thread_local! {
    static HINTED: RefCell<Hinted> = RefCell::new(Hinted::default());
}

/// While tuning with hinting on: the outline to fill for `glyph` (whose outline, in font units, is `outline`) drawn
/// through `transform`, fitted to the screen's pixels, and the transform to fill it through; `None` to draw it as it
/// is.
pub(crate) fn hinted_glyph(glyph: &OutlineGlyph, outline: &BezPath, transform: Affine) -> Option<(Rc<BezPath>, Affine)> {
    let tuning = current().filter(|t| t.hint_text)?;
    let screen = to_screen(transform, tuning.grid);
    let (height, width, upright) = quarter_turned(screen)?;
    // Hinting both ways puts the font's pixels on the screen's only where they are as wide as they are tall.
    let both = tuning.hint_both_axes && (width - height).abs() <= SQUARE * height;
    let pixels = height * UNITS;
    if !(pixels.is_finite() && (HINT_FROM..=HINT_UP_TO).contains(&pixels)) {
        return None;
    }
    let step = (pixels * STEPS).round();
    let ppem = step / STEPS;
    let key = (glyph.identifier().cache_key(), step as u32 | if both { BOTH_AXES } else { 0 });
    let path = HINTED.with(|h| h.borrow_mut().glyph(key, glyph, outline, ppem))?;
    // The hinted outline is in pixels: scaled back to font units it is drawn where the glyph was, its baseline (and,
    // hinted both ways, its start) on a whole screen pixel, so what hinting put on whole pixels lands on the screen's.
    let [a, b, c, d, e, f] = (screen * Affine::scale(UNITS / ppem)).as_coeffs();
    let (e, f) = if both {
        (e.round(), f.round())
    } else if upright {
        (e, f.round())
    } else {
        (e.round(), f)
    };
    Some((path, Affine::scale_non_uniform(tuning.grid[0], tuning.grid[1]) * Affine::new([a, b, c, d, e, f])))
}

/// How tall and how wide a font unit drawn through `screen` is in screen pixels, and whether the text stands upright;
/// `None` for text slanted or turned other than by quarter turns. The font's heights run down the screen (upright
/// text) or across it (text turned a quarter round).
pub(crate) fn quarter_turned(screen: Affine) -> Option<(f64, f64, bool)> {
    let [a, b, c, d, _, _] = screen.as_coeffs();
    let tolerance = 1e-4 * a.hypot(b).max(c.hypot(d));
    if b.abs() <= tolerance && c.abs() <= tolerance {
        Some((d.abs(), a.abs(), true))
    } else if a.abs() <= tolerance && d.abs() <= tolerance {
        Some((c.abs(), b.abs(), false))
    } else {
        None
    }
}

/// Whether `outline`, hayro's outline of `glyph` in font units, is the font's own (`font`'s), not one the reader
/// changed (a substitute font stretched to the PDF's widths, a simulated bold).
pub(crate) fn fonts_own_outline(font: &FontRef, glyph: &OutlineGlyph, outline: &BezPath) -> bool {
    let Some(source) = font.outline_glyphs().get(glyph.glyph_id()) else { return false };
    let mut plain = Pen::default();
    if source.draw(DrawSettings::unhinted(Size::new(UNITS as f32), LocationRef::default()), &mut plain).is_err() {
        return false;
    }
    let plain = plain.0;
    !plain.elements().is_empty() && !outline.elements().is_empty() && near(plain.bounding_box(), outline.bounding_box(), SAME_OUTLINE)
}

impl Hinted {
    fn glyph(&mut self, key: (u128, u32), glyph: &OutlineGlyph, outline: &BezPath, ppem: f64) -> Option<Rc<BezPath>> {
        if let Some(found) = self.glyphs.get(&key) {
            return found.clone();
        }
        if self.glyphs.len() >= KEEP_GLYPHS || self.sizes >= KEEP_SIZES {
            *self = Self::default();
        }
        let path = self.hint(glyph, outline, key.1, ppem).map(Rc::new);
        self.glyphs.insert(key, path.clone());
        path
    }

    /// `glyph` hinted at `ppem` pixels to the em (size step `step`, marked [`BOTH_AXES`] to hint it both ways), in
    /// pixels; `None` when it can't be.
    fn hint(&mut self, glyph: &OutlineGlyph, outline: &BezPath, step: u32, ppem: f64) -> Option<BezPath> {
        let data = glyph.font_data()?;
        let font = FontRef::from_index(data.data.as_ref().as_ref(), data.index).ok()?;
        let outlines = font.outline_glyphs();
        if outlines.require_interpreter() {
            return None;
        }
        let source = outlines.get(glyph.glyph_id())?;
        if !fonts_own_outline(&font, glyph, outline) {
            return None;
        }
        let mut plain = Pen::default();
        source.draw(DrawSettings::unhinted(Size::new(UNITS as f32), LocationRef::default()), &mut plain).ok()?;
        let plain = plain.0;
        let face = self.faces.entry(data.cache_key).or_default();
        let instance = match face.sizes.entry(step) {
            Entry::Occupied(found) => found.into_mut(),
            Entry::Vacant(slot) => {
                self.sizes += 1;
                // Hinted both ways: the automatic hinter, which snaps the strokes down a letter as well; a font's own
                // instructions (often made by an automatic hinter that fits heights only) may leave them where they are.
                let engine = if step & BOTH_AXES == 0 && outlines.prefer_interpreter() {
                    Engine::Interpreter
                } else {
                    Engine::Auto(Some(face.styles.get_or_insert_with(|| GlyphStyles::new(&outlines)).clone()))
                };
                let target = if step & BOTH_AXES != 0 {
                    Target::Mono
                } else {
                    Target::Smooth { mode: SmoothMode::Light, symmetric_rendering: true, preserve_linear_metrics: true }
                };
                slot.insert(HintingInstance::new(&outlines, Size::new(ppem as f32), LocationRef::default(), HintingOptions { engine, target }).ok())
            }
        };
        let instance = instance.as_ref()?;
        let mut hinted = Pen::default();
        source.draw(DrawSettings::hinted(instance, false), &mut hinted).ok()?;
        let hinted = hinted.0;
        let at_size = plain.bounding_box().scale_from_origin(ppem / UNITS);
        (!hinted.elements().is_empty() && near(hinted.bounding_box(), at_size, MOVES_UP_TO)).then_some(hinted)
    }
}

/// Whether every side of `a` lies within `by` of `b`'s.
fn near(a: Rect, b: Rect, by: f64) -> bool {
    [a.x0 - b.x0, a.y0 - b.y0, a.x1 - b.x1, a.y1 - b.y1].iter().all(|d| d.is_finite() && d.abs() <= by)
}

/// A pen drawing into a path, as hayro's own does (a part before the first move is left out).
#[derive(Default)]
struct Pen(BezPath);

impl OutlinePen for Pen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.move_to((f64::from(x), f64::from(y)));
    }

    fn line_to(&mut self, x: f32, y: f32) {
        if !self.0.elements().is_empty() {
            self.0.line_to((f64::from(x), f64::from(y)));
        }
    }

    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        if !self.0.elements().is_empty() {
            self.0.quad_to((f64::from(cx), f64::from(cy)), (f64::from(x), f64::from(y)));
        }
    }

    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        if !self.0.elements().is_empty() {
            self.0.curve_to((f64::from(cx0), f64::from(cy0)), (f64::from(cx1), f64::from(cy1)), (f64::from(x), f64::from(y)));
        }
    }

    fn close(&mut self) {
        if !self.0.elements().is_empty() {
            self.0.close_path();
        }
    }
}
