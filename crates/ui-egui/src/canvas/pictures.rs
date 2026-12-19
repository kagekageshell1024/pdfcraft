//! The document's pages as pictures: what the page view, the Pages panel, Organize and the print preview ask the
//! framework's texture contract for. Revisions say when a picture is out of date; render jobs own what they read.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use craft::behavior::kurbo::Size;
use craft::pages::ui::{PageRevision, PageSource, PlacedPage};
use craft::ui::primitives::textures::{LoadFailure, LoadedPicture, Revision, ThumbRender, ThumbRequest, ThumbSource};
use egui::{Color32, ColorImage, Rect};
use pdfcraft_engine::{DocId, Session};
use pdfcraft_render::DocInfo;
use pdfcraft_render::{PRINT_TAG, PageRenderer, RenderConfig, RenderRequest, RenderWarning, RequestKind, Tile};

use super::cache::{grayscale, texture_image};
use super::crisp::sharpen;
use super::sharper::{Look, sharpen_edges};

/// A print preview picture: the page, in colour or as the monochrome print will be.
#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub struct PrintPage {
    /// The page, 0-based.
    pub page: usize,
    /// Converted to luminance, as Print ▸ Print in grayscale prints it.
    pub grayscale: bool,
}

/// Which generation of each page's picture is current: a base for the whole document and a bump per page. A picture's
/// revision includes both, so a change makes the page's picture a new one and leaves the stale one as the stand-in.
#[derive(Clone, Debug, Default)]
pub struct PageRevisions {
    base: u64,
    bumps: HashMap<usize, u64>,
}

impl PageRevisions {
    /// Every page's picture is out of date.
    pub fn bump_all(&mut self) {
        self.base = self.base.wrapping_add(1);
    }

    /// Only `page`'s picture is out of date.
    pub fn bump(&mut self, page: usize) {
        let n = self.bumps.entry(page).or_insert(0);
        *n = n.wrapping_add(1);
    }

    /// The generation of `page`'s picture: the document's and the page's own.
    pub fn of(&self, page: usize) -> (u64, u64) {
        (self.base, self.bumps.get(&page).copied().unwrap_or(0))
    }
}

#[derive(Default)]
struct Reports {
    errors: HashMap<usize, String>,
    cut: BTreeSet<usize>,
    /// Pages with a render warning other than content truncation (#4340), by kind: the picture
    /// may be missing a colour or an image, or a Type 3 font's spacing may be approximate.
    warned: BTreeMap<usize, Vec<RenderWarning>>,
}

/// What render jobs found out about pages: why a page could not be drawn, and which pages were cut at the
/// renderer's limits. Shared with the jobs, which run on other threads.
#[derive(Clone, Default)]
pub struct RenderReports(Arc<Mutex<Reports>>);

impl RenderReports {
    fn lock(&self) -> MutexGuard<'_, Reports> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Records that `page` could not be rendered.
    pub fn error(&self, page: usize, message: String) {
        self.lock().errors.insert(page, message);
    }

    /// Records that `page`'s content was cut at the renderer's limits.
    pub fn cut(&self, page: usize) {
        self.lock().cut.insert(page);
    }

    /// Records a render warning other than content truncation for `page` (#4340), once per kind.
    pub fn warn(&self, page: usize, warning: RenderWarning) {
        let mut reports = self.lock();
        let listed = reports.warned.entry(page).or_default();
        if !listed.contains(&warning) {
            listed.push(warning);
        }
    }

    /// Forgets everything known about `page`: its content changed.
    pub fn forget(&self, page: usize) {
        let mut reports = self.lock();
        reports.errors.remove(&page);
        reports.cut.remove(&page);
        reports.warned.remove(&page);
    }

    /// Forgets every page's reports.
    pub fn clear(&self) {
        let mut reports = self.lock();
        reports.errors.clear();
        reports.cut.clear();
        reports.warned.clear();
    }

    /// The pages that could not be rendered with the reason, in page order.
    pub fn errors(&self) -> Vec<(usize, String)> {
        let mut all: Vec<(usize, String)> = self.lock().errors.iter().map(|(p, e)| (*p, e.clone())).collect();
        all.sort_unstable_by_key(|(p, _)| *p);
        all
    }

    /// The pages cut at the renderer's limits, in page order.
    pub fn cut_pages(&self) -> Vec<usize> {
        self.lock().cut.iter().copied().collect()
    }

    /// The pages with a render warning other than content truncation (#4340), each with its
    /// kinds, in page order.
    pub fn warned_pages(&self) -> Vec<(usize, Vec<RenderWarning>)> {
        self.lock().warned.iter().map(|(page, kinds)| (*page, kinds.clone())).collect()
    }
}

/// One document's pages as a [`PageSource`] and the source of print previews. It owns what a render job reads, so
/// jobs outlive the pass that made them.
pub struct DocPages<'a> {
    id: DocId,
    generation: u64,
    info: Option<&'a DocInfo>,
    bytes: Arc<Vec<u8>>,
    config: RenderConfig,
    rotation: u16,
    revisions: Option<&'a PageRevisions>,
    reports: Option<RenderReports>,
    /// PdfCraft JA: how the screen pictures look (`crisp`, `sharper`); print previews are always plain.
    look: Look,
    /// PdfCraft JA: each page as it was placed on screen in the last pass, and the device pixels per page point of
    /// the pages placed (`on_screen`).
    on_screen: HashMap<usize, Shown>,
    pixels_per_page_point: Option<f64>,
    /// PdfCraft JA: asked for another pass when a picture is asked for unfitted (`waking`).
    wake: Option<egui::Context>,
}

/// PdfCraft JA: a page as the view shows it (`DocPages::on_screen`).
#[derive(Clone, Copy, Debug)]
struct Shown {
    /// Its longest side in device pixels, as the view asks for its picture.
    long: f32,
    /// The whole device pixels the picture store paints its picture over, across and down the screen.
    size: [u32; 2],
    /// Device pixels per page point.
    scale: f64,
}

/// PdfCraft JA: the picture of a page drawn for its place on screen (`DocPages::exact`).
#[derive(Clone, Copy, Debug)]
struct Exact {
    /// The picture's size in device pixels, before the view's rotation turns it.
    size: [u32; 2],
    /// Device pixels per page point.
    scale: f32,
}

impl Exact {
    /// The most pixels a side the renderer draws at a given size can have (its tiles).
    const TILE_SIDE: u32 = 4096;

    fn long_side(self) -> u32 {
        self.size[0].max(self.size[1])
    }

    /// Drawn at exactly `size`; a larger picture only has its longest side exact.
    fn whole(self) -> bool {
        self.long_side() <= Self::TILE_SIDE
    }
}

impl<'a> DocPages<'a> {
    /// The pages of document `doc`; with no such document there are no pages.
    pub fn new(session: &'a Session, doc: DocId) -> Self {
        let document = session.get(doc);
        Self {
            id: doc,
            generation: document.map_or(0, |doc| doc.edit_generation()),
            info: document.map(|d| &d.info),
            bytes: document.map(|d| d.display.clone()).unwrap_or_default(),
            config: session.render_config(doc).unwrap_or_default(),
            rotation: 0,
            revisions: None,
            reports: None,
            look: Look::PLAIN,
            on_screen: HashMap::new(),
            pixels_per_page_point: None,
            wake: None,
        }
    }

    /// PdfCraft JA: shows the screen pictures with `look` (文字と線をくっきり表示, サブピクセル表示, 輪郭を強調).
    #[must_use]
    pub(crate) fn look(mut self, look: Look) -> Self {
        self.look = look;
        self
    }

    /// PdfCraft JA: draws a page's picture exactly as many pixels as the page takes on screen, `placed` in the last
    /// pass. The framework asks for the side rounded up to 16 pixels and shrinks the picture onto the screen, which
    /// blends every edge with its neighbours; drawn at the size it shows, each picture pixel is one screen pixel
    /// (the page view places its pages on whole pixels), and the stripes and snapped lines land where they were
    /// drawn for. Both sides are the whole pixels the picture is painted over: a picture one pixel wider than that
    /// (a side of the page times the zoom, rounded up) is shrunk by that pixel and blurred all over as well. A page
    /// drawn ahead of showing is measured at the placed pages' zoom, so it is not drawn again as it scrolls in. Only
    /// with a look other than plain, and only for a request of the size the page shows at.
    #[must_use]
    pub(crate) fn on_screen(mut self, placed: &[PlacedPage], pixels_per_point: f32) -> Self {
        // The picture store paints a picture over its rectangle with each edge on the nearest device pixel.
        let edge = |v: f32| (v * pixels_per_point).round();
        let shown = |p: &PlacedPage| Shown {
            long: p.rect.width().max(p.rect.height()) * pixels_per_point,
            size: [(edge(p.rect.max.x) - edge(p.rect.min.x)) as u32, (edge(p.rect.max.y) - edge(p.rect.min.y)) as u32],
            scale: p.scale * f64::from(pixels_per_point),
        };
        let usable = |s: &Shown| s.long.is_finite() && s.long >= 1.0 && s.size[0] >= 1 && s.size[1] >= 1 && s.scale.is_finite() && s.scale > 0.0;
        self.on_screen = placed.iter().map(|p| (p.page, shown(p))).filter(|(_, shown)| usable(shown)).collect();
        self.pixels_per_page_point = placed.first().map(|p| p.scale * f64::from(pixels_per_point)).filter(|s| s.is_finite() && *s > 0.0);
        self
    }

    /// PdfCraft JA: asks `ctx` for another pass when a screen picture is asked for before the page was placed at
    /// the size asked for, so the fitted request that replaces it (`picture_wait`) comes at once.
    #[must_use]
    pub(crate) fn waking(mut self, ctx: &egui::Context) -> Self {
        self.wake = Some(ctx.clone());
        self
    }

    /// PdfCraft JA: for a screen picture of a whole page asked for unfitted, the key and stamp its job waits on
    /// (`picture_wait`); a fitted one leaves its stamp. `None` for pictures that are never fitted.
    fn waits_for_fitted(&self, page: usize, request: &ThumbRequest, print: Option<bool>, fitted: bool) -> Option<(u64, Option<u64>)> {
        if print.is_some() || request.region.is_some() || self.look == Look::PLAIN {
            return None;
        }
        let key = super::picture_wait::key(&(self.id, page, request.side, self.rotation, self.look));
        if fitted {
            super::picture_wait::note_fitted(key);
            return None;
        }
        if let Some(ctx) = &self.wake {
            ctx.request_repaint();
        }
        Some((key, super::picture_wait::seen(key)))
    }

    /// The size and scale `page`'s picture at `request` is drawn exactly at (`on_screen`); `None`: drawn at the
    /// request's side.
    fn exact(&self, page: usize, request: &ThumbRequest, print: Option<bool>) -> Option<Exact> {
        if print.is_some() || request.region.is_some() || self.look == Look::PLAIN {
            return None;
        }
        let turned = self.rotation % 180 == 90;
        let shown = match self.on_screen.get(&page) {
            Some(shown) => *shown,
            None => {
                let info = self.info.and_then(|i| i.pages.get(page))?;
                let scale = self.pixels_per_page_point?;
                let (w, h) = (f64::from(info.width) * scale, f64::from(info.height) * scale);
                let (across, down) = if turned { (h, w) } else { (w, h) };
                Shown { long: w.max(h) as f32, size: [across.round().max(1.0) as u32, down.round().max(1.0) as u32], scale }
            }
        };
        let ppp = request.pixels_per_point;
        let asked = ppp > 0.0 && ThumbRequest::for_cell(shown.long / ppp, ppp).side == request.side;
        let [across, down] = shown.size;
        asked.then_some(Exact { size: if turned { [down, across] } else { [across, down] }, scale: shown.scale as f32 })
    }

    /// The look a picture gets: plain for a print preview, which must match the printout.
    fn look_for(&self, print: Option<bool>) -> Look {
        if print.is_some() { Look::PLAIN } else { self.look }
    }

    /// Shows the pages turned by the view's rotation (degrees clockwise).
    #[must_use]
    pub fn rotated(mut self, degrees: u16) -> Self {
        self.rotation = degrees % 360;
        self
    }

    /// Versions the pictures by `revisions`.
    #[must_use]
    pub fn revisions(mut self, revisions: &'a PageRevisions) -> Self {
        self.revisions = Some(revisions);
        self
    }

    /// Has render jobs report failures and cut pages to `reports`.
    #[must_use]
    pub fn reports(mut self, reports: &RenderReports) -> Self {
        self.reports = Some(reports.clone());
        self
    }

    fn revision_of(&self, page: usize, request: &ThumbRequest, print: Option<bool>) -> Revision {
        let generation = self.revisions.map_or((self.generation, 0), |r| r.of(page));
        let region = request.region.map(|r| [r.min.x.to_bits(), r.min.y.to_bits(), r.max.x.to_bits(), r.max.y.to_bits()]);
        let exact = self.exact(page, request, print).map(|exact| exact.size);
        Revision::of(&(self.id, generation, request.side, region, self.rotation, print, self.look_for(print), exact))
    }

    /// The job making `page` at `request`; `print` is `Some(grayscale)` for a print preview.
    fn render_page(&self, page: usize, request: &ThumbRequest, print: Option<bool>) -> ThumbRender {
        let reports = self.reports.clone();
        let Some(info) = self.info.and_then(|i| i.pages.get(page)) else {
            return ThumbRender::Later(Box::new(|_| Err(LoadFailure::Missing)));
        };
        // The region is in the turned frame the view shows; the renderer draws the page unturned.
        let region = request.region.map(|r| unturned(r, self.rotation));
        let (pw, ph) = (f64::from(info.width), f64::from(info.height));
        let part = region.map_or((pw, ph), |r| (f64::from(r.width()) * pw, f64::from(r.height()) * ph));
        // PdfCraft JA: the page drawn at its size on screen, at the zoom it shows at and as a tile of the pixels it is
        // painted over (`exact`); a picture too large for a tile only has its longest side exact (the renderer rounds
        // the scaled page up, past float noise, so that side comes out as asked).
        let exact = self.exact(page, request, print);
        // PdfCraft JA: asked for before the page was placed at this size, the job waits for the fitted request.
        let waits = self.waits_for_fitted(page, request, print, exact.is_some());
        let side = exact.map_or(f64::from(request.side), |exact| f64::from(exact.long_side()));
        let scale = match exact {
            Some(exact) if exact.whole() => exact.scale,
            _ => (side / part.0.max(part.1).max(1e-3)) as f32,
        };
        if !scale.is_finite() || scale <= 0.0 {
            return ThumbRender::Later(Box::new(|_| Err(LoadFailure::Unreadable)));
        }
        let whole_page = region.is_none();
        let tile = region
            .map(|r| Tile {
                x: (f64::from(r.min.x) * pw * f64::from(scale)).floor().max(0.0) as u32,
                y: (f64::from(r.min.y) * ph * f64::from(scale)).floor().max(0.0) as u32,
                w: (part.0 * f64::from(scale)).ceil().max(1.0) as u32,
                h: (part.1 * f64::from(scale)).ceil().max(1.0) as u32,
            })
            .or_else(|| exact.filter(|exact| exact.whole()).map(|exact| Tile { x: 0, y: 0, w: exact.size[0], h: exact.size[1] }));
        let (bytes, rotation) = (self.bytes.clone(), self.rotation);
        // Installed faces draw on screen only: a print preview must match the printout.
        let config = if print.is_some() { self.config.clone() } else { self.config.clone().on_screen() };
        let look = self.look_for(print);
        let tag = if print.is_some() { PRINT_TAG } else { look.tag(rotation, scale) };
        ThumbRender::Later(Box::new(move |cancel| {
            if cancel.is_cancelled() {
                return Err(LoadFailure::Missing);
            }
            if waits.is_some_and(|(key, seen)| super::picture_wait::replaced(key, seen, cancel)) {
                return Err(LoadFailure::Missing);
            }
            let mut renderer = PageRenderer::new(bytes, config);
            let out = renderer.render(RenderRequest { page, kind: RequestKind::Pixels, tile, scale, tag, preview: false });
            if cancel.is_cancelled() {
                return Err(LoadFailure::Missing);
            }
            if let Some(reports) = &reports {
                if out.warnings.contains(&RenderWarning::ContentTruncated) {
                    reports.cut(page);
                }
                // Every other warning is named too (#4340): a colour painted in a fallback colour,
                // a malformed indexed image, or a Type 3 font whose spacing came from its procedures.
                // The whole-page raster speaks for the page; a tile's warnings are not the page's.
                if whole_page {
                    for warning in out.warnings.iter().copied().filter(|w| *w != RenderWarning::ContentTruncated) {
                        reports.warn(page, warning);
                    }
                }
            }
            if let Some(error) = out.error {
                log::warn!("page {}: {error}", page + 1);
                if let Some(reports) = &reports {
                    reports.error(page, error.clone());
                }
                return Err(LoadFailure::Message(error));
            }
            let size = [out.width as usize, out.height as usize];
            if size[0] == 0 || size[1] == 0 {
                return Err(LoadFailure::Unreadable);
            }
            let mut image = turned(texture_image(size, out.rgba), rotation);
            sharpen_edges(&mut image, look.edges);
            sharpen(&mut image, look.crisp);
            Ok(LoadedPicture::Image(if print == Some(true) { grayscale(image) } else { image }))
        }))
    }
}

impl PageSource for DocPages<'_> {
    fn page_revision(&self, page: usize) -> Option<PageRevision> {
        let (document, page) = self.revisions?.of(page);
        Some(PageRevision { document, page })
    }

    fn page_count(&self) -> usize {
        self.info.map_or(0, |i| i.pages.len())
    }

    fn page_size(&self, page: usize) -> Size {
        let Some(p) = self.info.and_then(|i| i.pages.get(page)) else { return Size::ZERO };
        let (w, h) = (f64::from(p.width), f64::from(p.height));
        if self.rotation % 180 == 90 { Size::new(h, w) } else { Size::new(w, h) }
    }

    fn page_label(&self, page: usize) -> String {
        self.info.and_then(|i| i.pages.get(page)).map_or_else(|| (page + 1).to_string(), |p| p.label.clone())
    }
}

impl ThumbSource<usize> for DocPages<'_> {
    fn revision(&self, key: &usize, request: &ThumbRequest) -> Revision {
        self.revision_of(*key, request, None)
    }

    fn render(&self, key: &usize, request: &ThumbRequest) -> ThumbRender {
        self.render_page(*key, request, None)
    }
}

impl ThumbSource<PrintPage> for DocPages<'_> {
    fn revision(&self, key: &PrintPage, request: &ThumbRequest) -> Revision {
        self.revision_of(key.page, request, Some(key.grayscale))
    }

    fn render(&self, key: &PrintPage, request: &ThumbRequest) -> ThumbRender {
        self.render_page(key.page, request, Some(key.grayscale))
    }
}

/// The part of the unturned page that shows as `region` (fractions) once the page is turned `rotation` degrees
/// clockwise.
fn unturned(region: Rect, rotation: u16) -> Rect {
    let (u0, u1, v0, v1) = (region.min.x, region.max.x, region.min.y, region.max.y);
    match rotation % 360 {
        90 => Rect::from_min_max(egui::pos2(v0, 1.0 - u1), egui::pos2(v1, 1.0 - u0)),
        180 => Rect::from_min_max(egui::pos2(1.0 - u1, 1.0 - v1), egui::pos2(1.0 - u0, 1.0 - v0)),
        270 => Rect::from_min_max(egui::pos2(1.0 - v1, u0), egui::pos2(1.0 - v0, u1)),
        _ => region,
    }
}

/// `image` turned `rotation` degrees clockwise (a multiple of 90; anything else leaves it).
fn turned(image: ColorImage, rotation: u16) -> ColorImage {
    let [w, h] = image.size;
    let at = |x: usize, y: usize| image.pixels.get(y.saturating_mul(w).saturating_add(x)).copied().unwrap_or(Color32::TRANSPARENT);
    match rotation % 360 {
        90 => ColorImage::new([h, w], (0..w).flat_map(|y| (0..h).map(move |x| (x, y))).map(|(x, y)| at(y, h - 1 - x)).collect()),
        180 => ColorImage::new([w, h], image.pixels.iter().rev().copied().collect()),
        270 => ColorImage::new([h, w], (0..w).flat_map(|y| (0..h).map(move |x| (x, y))).map(|(x, y)| at(w - 1 - y, x)).collect()),
        _ => image,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// #4340: every warning a page's whole-page render reports is kept once per page, and a
    /// page's reports go together when its content changes.
    #[test]
    fn a_pages_render_warnings_are_kept_once_each() {
        let reports = RenderReports::default();
        reports.warn(0, RenderWarning::ColourFallback);
        reports.warn(0, RenderWarning::ColourFallback);
        reports.warn(0, RenderWarning::MalformedIndexedImage);
        reports.warn(1, RenderWarning::Type3WidthsMissing);
        reports.cut(0);
        assert_eq!(
            reports.warned_pages(),
            vec![(0, vec![RenderWarning::ColourFallback, RenderWarning::MalformedIndexedImage]), (1, vec![RenderWarning::Type3WidthsMissing])]
        );
        assert_eq!(reports.cut_pages(), vec![0], "content truncation keeps its own bar");
        reports.forget(0);
        assert_eq!(reports.warned_pages(), vec![(1, vec![RenderWarning::Type3WidthsMissing])]);
        reports.warn(0, RenderWarning::ColourFallback);
        reports.clear();
        assert!(reports.warned_pages().is_empty());
    }
    use crate::PdfCraftApp;
    use craft::host::{AppInfo, Host, ManualJobs, Wake};
    use egui_kittest::Harness;

    /// Runs frames and the queued jobs until every picture has landed.
    fn settle(h: &mut Harness<'static, PdfCraftApp>, jobs: &ManualJobs) {
        for _ in 0..40 {
            h.run_steps(1);
            if jobs.run_all() == 0 && !h.state().render_pending() {
                return;
            }
        }
        panic!("the pictures never settled");
    }

    #[test]
    fn organize_thumbnails_change_revision_on_rotation_and_document_switch() {
        let mut session = Session::new();
        let blank = session.create_blank(200.0, 300.0, 2).expect("two blank pages");
        let first = session.open_new("first.pdf", blank.clone()).expect("first document");
        let second = session.open_new("second.pdf", blank).expect("second document");
        let request = ThumbRequest::for_cell(96.0, 1.0);
        let revision = |session: &Session, id| DocPages::new(session, id).revision(&0usize, &request);
        let initial = revision(&session, first);
        assert_ne!(initial, revision(&session, second));
        session.apply(first, pdfcraft_engine::Edit::RotatePages { pages: vec![0], degrees: 90 }).expect("rotate first page");
        assert_ne!(initial, revision(&session, first));
    }

    /// A page edit must queue a render for that page only and a document change one for every page: a wrong bump
    /// leaves a stale picture on screen with no error.
    #[test]
    fn a_page_edit_makes_its_picture_a_new_revision_and_leaves_the_others() {
        let jobs = Arc::new(ManualJobs::new());
        let queue = jobs.clone();
        let mut h = Harness::builder().with_size(egui::vec2(1400.0, 900.0)).build_eframe(move |cc| {
            crate::PdfCraftApp::install_runtime(&cc.egui_ctx);
            {
                let host = Host::builder(AppInfo { id: "pdfcraft", name: "PdfCraft", version: "0" }).jobs(queue.clone()).build();
                let services = crate::AppServices::new(
                    Wake::none(),
                    craft::platform::clipboard::Clipboard::new(craft::platform::clipboard::SystemClipboard::new()),
                    None,
                    None,
                    craft::platform::open::FileIntake::new(Wake::none()).0,
                    craft::platform::watch::FileWatch::new(Wake::none()).inline(),
                );
                let mut app = PdfCraftApp::with_host(Arc::new(host), services);
                let blank = app.session.create_blank(200.0, 300.0, 3).expect("a blank document");
                app.open_bytes(&egui::Context::default(), "three.pdf", None, blank.as_ref().clone()).expect("opens");
                app
            }
        });
        settle(&mut h, &jobs);
        // One frame queues what the change outdates; the jobs wait for the test to run them.
        h.state_mut().views[0].page_changed(1);
        h.run_steps(1);
        let edited = jobs.waiting();
        settle(&mut h, &jobs);
        let info = {
            let app = h.state();
            app.session.get(app.views[0].id).expect("the document").info.clone()
        };
        let ctx = h.ctx.clone();
        h.state_mut().views[0].document_changed(&ctx, &info);
        h.run_steps(1);
        let all = jobs.waiting();
        assert!(edited >= 1, "the edited page is rendered again");
        assert!(edited < all, "the other pages keep their pictures: {edited} jobs for one page, {all} for the document");
    }
}
