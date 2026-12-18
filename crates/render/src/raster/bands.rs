//! PdfCraft JA: a page that stacks many pictures down the screen is drawn as bands, each on a thread of its own.
//!
//! A scanner often saves a page as a pile of strips, each a JPEG of its own. One render decodes them one after
//! another on one thread, and that is nearly all of its time. A band decodes only the strips that reach into it,
//! so with the bands drawn at once the page takes about as long as its slowest band. Any other page is drawn in
//! one piece, as before: one with much content of its own (every band reads the content again), one whose
//! pictures lie side by side or over each other (every band would decode them all), a small one, and a plate.

use std::sync::Arc;

use craft_pdf::interpret::font::Glyph;
use craft_pdf::interpret::{
    BlendMode, ClipPath, Context, Device, GlyphDrawMode, Image, InterpreterCache, InterpreterSettings, Paint, PathDrawMode, SoftMask, TransformExt,
    interpret_page,
};
use craft_pdf::raster::{self as shared_raster, Options as RasterOptions, RenderCache};
use craft_pdf::syntax::Pdf;
use kurbo::{Affine, BezPath, Rect};

/// The most content, in bytes, a page drawn as bands has: every band reads all of it.
const MAX_CONTENT: usize = 64 * 1024;
/// The fewest pictures on a page drawn as bands.
const MIN_PICTURES: usize = 4;
/// The fewest samples the pictures of a page drawn as bands have together: below it decoding is quick.
const MIN_SAMPLES: u64 = 4_000_000;
/// The fewest pixels of a raster drawn as bands.
const MIN_PIXELS: u64 = 250_000;
/// The fewest rows of a band.
const MIN_ROWS: u32 = 64;
/// The most bands, and so threads, of one render.
const MAX_BANDS: usize = 8;

/// Where the raster pictures of a page land on the canvas: the rows each covers, and their samples together.
struct Survey {
    canvas: Rect,
    pictures: Vec<(f64, f64)>,
    samples: u64,
}

impl<'a> Device<'a> for Survey {
    fn set_soft_mask(&mut self, _: Option<SoftMask<'a>>) {}
    fn set_blend_mode(&mut self, _: BlendMode) {}
    fn draw_path(&mut self, _: &BezPath, _: Affine, _: &Paint<'a>, _: &PathDrawMode) {}
    fn push_clip_path(&mut self, _: &ClipPath) {}
    fn push_transparency_group(&mut self, _: f32, _: Option<SoftMask<'a>>, _: BlendMode) {}
    fn draw_glyph(&mut self, _: &Glyph<'a>, _: Affine, _: Affine, _: &Paint<'a>, _: &GlyphDrawMode) {}
    fn draw_image(&mut self, image: Image<'a, '_>, transform: Affine) {
        if !matches!(image, Image::Raster(_)) {
            return;
        }
        let (width, height) = (image.width(), image.height());
        let seen = transform.transform_rect_bbox(Rect::new(0.0, 0.0, f64::from(width), f64::from(height))).intersect(self.canvas);
        if seen.area() > 0.0 {
            self.pictures.push((seen.y0, seen.y1));
            self.samples = self.samples.saturating_add(u64::from(width) * u64::from(height));
        }
    }
    fn pop_clip_path(&mut self) {}
    fn pop_transparency_group(&mut self) {}
}

/// The bands (first row, row after the last) to draw `rows` rows in, for pictures covering the rows `pictures`
/// with `samples` samples together, on up to `threads` threads. None when bands would not help: few or small
/// pictures, few rows, or a band that would decode more than half of the pictures.
fn bands(pictures: &[(f64, f64)], samples: u64, rows: u32, threads: usize) -> Vec<(u32, u32)> {
    if pictures.len() < MIN_PICTURES || samples < MIN_SAMPLES {
        return Vec::new();
    }
    let count = threads.min(MAX_BANDS).min(pictures.len()).min((rows / MIN_ROWS) as usize) as u64;
    if count < 2 {
        return Vec::new();
    }
    let cut = |band: u64| (u64::from(rows) * band / count) as u32;
    let bands: Vec<(u32, u32)> = (0..count).map(|band| (cut(band), cut(band + 1))).collect();
    let reaching = |&(top, bottom): &(u32, u32)| pictures.iter().filter(|&&(y0, y1)| y0 < f64::from(bottom) && y1 > f64::from(top)).count();
    let most = bands.iter().map(reaching).max().unwrap_or(0);
    if most * 2 > pictures.len() { Vec::new() } else { bands }
}

/// Draws page `index` of `pdf` into `pixels` (`width` × `height` premultiplied RGBA8) as bands, as
/// `shared_raster::render_into` with `options` and under `tuning` draws it in one piece. `None`, with `pixels`
/// to be drawn anew, when the page is not one to draw as bands.
pub(super) fn draw(
    pdf: &Pdf,
    index: usize,
    settings: &InterpreterSettings,
    options: &RasterOptions,
    size: [u32; 2],
    tuning: Option<hayro::ScreenTuning>,
    pixels: &mut [u8],
) -> Option<Result<(), shared_raster::Error>> {
    if cfg!(target_arch = "wasm32") {
        return None;
    }
    let threads = std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get);
    draw_on(threads, (pdf, index), settings, options, size, tuning, pixels)
}

/// [`draw`] on up to `threads` threads, of page `index` of `pdf`.
fn draw_on(
    threads: usize,
    (pdf, index): (&Pdf, usize),
    settings: &InterpreterSettings,
    options: &RasterOptions,
    [width, height]: [u32; 2],
    tuning: Option<hayro::ScreenTuning>,
    pixels: &mut [u8],
) -> Option<Result<(), shared_raster::Error>> {
    if settings.plate.is_some() || u64::from(width) * u64::from(height) < MIN_PIXELS {
        return None;
    }
    let page = pdf.pages().get(index)?;
    if page.page_stream().is_none_or(|content| content.len() > MAX_CONTENT) {
        return None;
    }
    let canvas = Rect::new(0.0, 0.0, f64::from(width), f64::from(height));
    let mut survey = Survey { canvas, pictures: Vec::new(), samples: 0 };
    {
        let initial = Affine::translate((-f64::from(options.offset[0]), -f64::from(options.offset[1])))
            * Affine::scale_non_uniform(f64::from(options.scale[0]), f64::from(options.scale[1]))
            * page.initial_transform(true).to_kurbo();
        let cache = InterpreterCache::new();
        let mut context = Context::new(initial, canvas, &cache, page.xref(), settings.clone());
        interpret_page(page, &mut context, &mut survey);
    }
    let bands = bands(&survey.pictures, survey.samples, height, threads);
    if bands.is_empty() {
        return None;
    }
    // Each band's settings are put together on its own thread from the parts that may cross threads. The
    // plate, the one part not known to, is `None` here (checked above).
    let (fonts, cmaps) = (settings.font_resolver.clone(), settings.cmap_resolver.clone());
    let (warnings, extended) = (settings.warning_sink.clone(), settings.extended_warning_sink.clone());
    let (layers, annotations, appearances) =
        (settings.ocg_overrides.clone(), settings.annotation_overrides.clone(), settings.appearance_overrides.clone());
    let (cancelled, inks) = (settings.cancelled.clone(), settings.ink_sink.clone());
    let (render_annotations, hide_comments, view_auto_state) = (settings.render_annotations, settings.hide_comments, settings.view_auto_state);
    let (preview, jbig2_work) = (settings.preview, settings.jbig2_work);
    let band_settings = move || InterpreterSettings {
        font_resolver: fonts.clone(),
        cmap_resolver: cmaps.clone(),
        warning_sink: warnings.clone(),
        extended_warning_sink: extended.clone(),
        render_annotations,
        hide_comments,
        ocg_overrides: Arc::clone(&layers),
        view_auto_state,
        annotation_overrides: Arc::clone(&annotations),
        appearance_overrides: Arc::clone(&appearances),
        cancelled: cancelled.clone(),
        preview,
        plate: None,
        ink_sink: inks.clone(),
        jbig2_work,
    };
    let band_settings = &band_settings;
    let whole = *options;
    let row = (width as usize).checked_mul(4)?;
    let drawn = std::thread::scope(|scope| {
        let mut rest = pixels;
        let mut running = Vec::new();
        for &(top, bottom) in &bands {
            let len = ((bottom - top) as usize).checked_mul(row)?;
            let (band, below) = std::mem::take(&mut rest).split_at_mut_checked(len)?;
            rest = below;
            let draw = move || {
                let Some(page) = pdf.pages().get(index) else {
                    return Err(shared_raster::Error::InvalidPage);
                };
                let cache = RenderCache::new();
                let options = RasterOptions { size: Some([width, bottom - top]), offset: [whole.offset[0], whole.offset[1] + top as f32], ..whole };
                hayro::with_screen_tuning(tuning, || shared_raster::render_into(page, &cache, &band_settings(), &options, band)).map(|_| ())
            };
            // A thread that does not start leaves the page to be drawn in one piece.
            running.push(std::thread::Builder::new().name("pdfcraft-render-band".into()).spawn_scoped(scope, draw).ok()?);
        }
        Some(running.into_iter().map(|band| band.join().unwrap_or(Err(shared_raster::Error::BackendPanic))).collect::<Vec<_>>())
    })?;
    Some(drawn.into_iter().collect::<Result<Vec<()>, _>>().map(|_| ()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    /// Sixteen strips of `samples` samples together, stacked down 1600 rows.
    fn stacked(samples: u64) -> (Vec<(f64, f64)>, u64) {
        ((0..16).map(|strip| (f64::from(strip) * 100.5, f64::from(strip + 1) * 100.5)).collect(), samples)
    }

    #[test]
    fn stacked_strips_are_split_so_that_no_band_decodes_most_of_them() {
        let (pictures, samples) = stacked(64_000_000);
        let bands = bands(&pictures, samples, 1608, 8);
        assert!(bands.len() > 1, "a pile of strips is drawn as bands");
        assert_eq!(bands.first().map(|band| band.0), Some(0));
        assert_eq!(bands.last().map(|band| band.1), Some(1608));
        assert!(bands.windows(2).all(|pair| pair[0].1 == pair[1].0), "the bands follow each other without a gap: {bands:?}");
    }

    #[test]
    fn pages_that_bands_would_not_help_are_drawn_in_one_piece() {
        let (pictures, samples) = stacked(64_000_000);
        assert!(bands(&pictures, samples, 1608, 1).is_empty(), "one thread");
        assert!(bands(&pictures, 1_000, 1608, 8).is_empty(), "small pictures");
        assert!(bands(&pictures[..1], samples, 1608, 8).is_empty(), "one picture");
        let side_by_side: Vec<(f64, f64)> = (0..16).map(|_| (0.0, 1608.0)).collect();
        assert!(bands(&side_by_side, samples, 1608, 8).is_empty(), "every band would decode every picture");
    }

    /// A 200 × 200 pt page of four 1024 × 1024 grey pictures, each a different ramp, stacked as strips.
    fn strips_pdf() -> Vec<u8> {
        let mut pdf = Vec::new();
        let content = (0..4).map(|strip| format!("q 200 0 0 50 0 {} cm /S{strip} Do Q\n", 150 - strip * 50)).collect::<String>();
        let resources = (0..4).map(|strip| format!("/S{strip} {} 0 R ", strip + 5)).collect::<String>();
        pdf.extend(
            format!(
                "%PDF-1.4\n1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj\n2 0 obj << /Type /Pages /Kids [3 0 R] /Count 1 >> endobj\n\
                 3 0 obj << /Type /Page /Parent 2 0 R /MediaBox [0 0 200 200] /Contents 4 0 R /Resources << /XObject << {resources}>> >> >> endobj\n\
                 4 0 obj << /Length {} >> stream\n{content}\nendstream endobj\n",
                content.len()
            )
            .bytes(),
        );
        for strip in 0..4_usize {
            let samples: Vec<u8> = (0..1024 * 1024).map(|i| ((i % 1024) / 4 * (strip + 1) % 256 + i / 1024 / 8) as u8).collect();
            let mut packed = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
            packed.write_all(&samples).unwrap();
            let packed = packed.finish().unwrap();
            pdf.extend(
                format!(
                    "{} 0 obj << /Type /XObject /Subtype /Image /Width 1024 /Height 1024 /ColorSpace /DeviceGray /BitsPerComponent 8 \
                     /Filter /FlateDecode /Length {} >> stream\n",
                    strip + 5,
                    packed.len()
                )
                .bytes(),
            );
            pdf.extend_from_slice(&packed);
            pdf.extend_from_slice(b"\nendstream endobj\n");
        }
        pdf.extend_from_slice(b"trailer << /Root 1 0 R >>\n%%EOF");
        pdf
    }

    /// A page drawn as bands shows what the page drawn in one piece shows, across the cuts too.
    #[test]
    fn a_page_drawn_as_bands_matches_the_page_drawn_in_one_piece() {
        let pdf = Pdf::new(Arc::new(strips_pdf())).expect("parses");
        let settings = InterpreterSettings::default();
        let options = RasterOptions { scale: [3.0, 3.0], size: Some([600, 600]), background: [255; 4], ..Default::default() };
        let mut whole = vec![0_u8; 600 * 600 * 4];
        shared_raster::render_into(&pdf.pages()[0], &RenderCache::new(), &settings, &options, &mut whole).expect("draws in one piece");
        let mut banded = vec![0_u8; 600 * 600 * 4];
        let drawn = draw_on(4, (&pdf, 0), &settings, &options, [600, 600], None, &mut banded);
        assert_eq!(drawn, Some(Ok(())), "four stacked pictures are drawn as bands");
        let apart = whole.iter().zip(&banded).map(|(a, b)| a.abs_diff(*b)).max();
        assert!(apart.is_some_and(|apart| apart <= 2), "the bands differ from the whole page by {apart:?}");
        assert!(whole.chunks(4).any(|pixel| pixel[0] < 128), "the pictures are drawn");
    }
}
