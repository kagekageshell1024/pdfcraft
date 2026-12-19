//! PdfCraft JA: a large stencil mask is decoded once for all the interpreter caches that draw it (vendored
//! hayro-interpret `packed_mask`). A copier's "compact PDF" draws a page as a picture under one-bit masks of tens
//! of millions of samples; each was decoded again at every render, and by every render thread for itself.

use super::image_cache_pdf;
use hayro::hayro_interpret::font::Glyph;
use hayro::hayro_interpret::hayro_syntax::Pdf;
use hayro::hayro_interpret::{
    BlendMode, ClipPath, Context, Device, GlyphDrawMode, Image, InterpreterCache, InterpreterSettings, Paint, PathDrawMode, SoftMask, TransformExt,
    interpret_page,
};
use kurbo::{Affine, BezPath, Rect};
use std::sync::Arc;

/// Collects the samples of every stencil mask drawn, as the renderer asks for them.
#[derive(Default)]
struct Stencils(Vec<Vec<u8>>);

impl<'a> Device<'a> for Stencils {
    fn set_soft_mask(&mut self, _: Option<SoftMask<'a>>) {}
    fn set_blend_mode(&mut self, _: BlendMode) {}
    fn draw_path(&mut self, _: &BezPath, _: Affine, _: &Paint<'a>, _: &PathDrawMode) {}
    fn push_clip_path(&mut self, _: &ClipPath) {}
    fn push_transparency_group(&mut self, _: f32, _: Option<SoftMask<'a>>, _: BlendMode) {}
    fn draw_glyph(&mut self, _: &Glyph<'a>, _: Affine, _: Affine, _: &Paint<'a>, _: &GlyphDrawMode) {}
    fn draw_image(&mut self, image: Image<'a, '_>, _: Affine) {
        if let Image::Stencil(stencil) = image {
            stencil.with_stencil(|luma, _| self.0.push(luma.data), None);
        }
    }
    fn pop_clip_path(&mut self) {}
    fn pop_transparency_group(&mut self) {}
}

/// 2001 × 2003 samples: over four million, and not a whole number of bytes of eight samples.
const SIZE: (usize, usize) = (2001, 2003);

/// A page that draws one uncompressed stencil mask of [`SIZE`] whose bits follow `seed`. The dictionary and the
/// object number of the mask are the same for every seed.
fn mask_pdf(seed: usize) -> Vec<u8> {
    let row = SIZE.0.div_ceil(8);
    let bits: Vec<u8> = (0..row * SIZE.1).map(|i| ((i % row) * 7 + (i / row) * 13 + seed * 29) as u8).collect();
    let dict = format!(
        "<< /Type /XObject /Subtype /Image /ImageMask true /Width {} /Height {} /BitsPerComponent 1 /Length {} >>",
        SIZE.0,
        SIZE.1,
        bits.len()
    );
    image_cache_pdf("0 g q 100 0 0 60 10 5 cm /M Do Q", "<< /XObject << /M 5 0 R >> >>", &[(&dict, &bits)])
}

/// The stencil masks the first page of `pdf` draws, through `cache`.
fn drawn<'a>(pdf: &'a Pdf, cache: &InterpreterCache<'a>) -> Vec<Vec<u8>> {
    let page = &pdf.pages()[0];
    let initial = page.initial_transform(true).to_kurbo();
    let mut ctx = Context::new(initial, Rect::new(0.0, 0.0, 130.0, 70.0), cache, page.xref(), InterpreterSettings::default());
    let mut device = Stencils::default();
    interpret_page(page, &mut ctx, &mut device);
    device.0
}

#[test]
fn a_large_stencil_mask_is_decoded_once_for_the_caches_that_draw_it() {
    let pdf = Pdf::new(Arc::new(mask_pdf(1))).expect("parses");
    let first = InterpreterCache::new();
    let decoded = drawn(&pdf, &first);
    assert_eq!(decoded.len(), 1, "the page draws one stencil mask");
    assert_eq!(decoded[0].len(), SIZE.0 * SIZE.1);
    assert!(decoded[0].contains(&0) && decoded[0].contains(&255), "the mask has paint and gaps");
    assert_eq!(first.decoded_mask_decodes(), 1);

    // Drawn again through the same cache, and through the cache of another copy of the document, as another render
    // thread reads it: the samples are the same, and nothing is decoded.
    let again = drawn(&pdf, &first);
    let copy = Pdf::new(Arc::new(mask_pdf(1))).expect("parses");
    let other = InterpreterCache::new();
    let shared = drawn(&copy, &other);
    assert!(again == decoded, "the mask kept is the mask decoded");
    assert!(shared == decoded, "another cache draws the same mask");
    assert_eq!(first.decoded_mask_decodes(), 1, "the same cache decodes it once");
    assert_eq!(other.decoded_mask_decodes(), 0, "another cache does not decode it again");

    // With the caches that drew it gone (their documents closed), the mask is gone too.
    drop(first);
    drop(other);
    let later = InterpreterCache::new();
    assert!(drawn(&pdf, &later) == decoded);
    assert_eq!(later.decoded_mask_decodes(), 1, "the mask was freed with the caches that drew it");
}

#[test]
fn large_stencil_masks_of_two_documents_keep_their_own_samples() {
    // Two documents whose masks have the same dictionary and object number, and other bits.
    let (one, two) = (Pdf::new(Arc::new(mask_pdf(2))).expect("parses"), Pdf::new(Arc::new(mask_pdf(3))).expect("parses"));
    let (cache_one, cache_two) = (InterpreterCache::new(), InterpreterCache::new());
    let (mask_one, mask_two) = (drawn(&one, &cache_one), drawn(&two, &cache_two));
    assert_eq!((mask_one.len(), mask_two.len()), (1, 1));
    assert!(mask_one != mask_two, "each document draws its own mask");
    assert!(drawn(&two, &cache_two) == mask_two, "and draws it again as it was");
    assert_eq!(cache_two.decoded_mask_decodes(), 1);
}
