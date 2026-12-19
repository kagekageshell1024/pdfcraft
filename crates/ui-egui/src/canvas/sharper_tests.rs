//! PdfCraft JA: サブピクセル表示 and 輪郭を強調 (docs/my-fork/sharper-display.md).

use craft::host::queue::Cancel;
use craft::pages::ui::PlacedPage;
use craft::ui::primitives::textures::{LoadFailure, LoadedPicture, ThumbRender, ThumbRequest, ThumbSource as _};
use egui::{Color32, ColorImage};
use pdfcraft_render::{LCD_REVERSED_TAG, LCD_TAG, LCD_VERTICAL_TAG};

use super::{Contrast, Edges, Look, STRIPES_UP_TO, Stripes, sharpen_edges};
use crate::canvas::crisp::Crisp;
use crate::canvas::pictures::{DocPages, PrintPage};

/// A row of grey: `light` on the left half, `dark` on the right.
fn step(light: u8, dark: u8) -> ColorImage {
    let (w, h) = (8, 3);
    let pixels = (0..w * h).map(|i| if i % w < w / 2 { Color32::from_gray(light) } else { Color32::from_gray(dark) }).collect();
    ColorImage::new([w, h], pixels)
}

fn grey_at(image: &ColorImage, x: usize) -> u8 {
    image.pixels[image.size[0] + x].r()
}

/// The two sides of an edge move apart, more the stronger the setting; the paper away from it stays.
#[test]
fn edges_move_apart_the_more_the_stronger() {
    let plain = step(200, 50);
    let mut last = (grey_at(&plain, 3), grey_at(&plain, 4));
    for edges in [Edges::Light, Edges::Medium, Edges::Strong] {
        let mut image = step(200, 50);
        sharpen_edges(&mut image, edges);
        let (light, dark) = (grey_at(&image, 3), grey_at(&image, 4));
        assert!(light > last.0 && dark < last.1, "{edges:?}: {light} {dark} after {last:?}");
        assert_eq!(grey_at(&image, 0), 200, "{edges:?}: the paper away from the edge");
        assert_eq!(grey_at(&image, 7), 50);
        last = (light, dark);
    }
    let mut off = step(200, 50);
    sharpen_edges(&mut off, Edges::Off);
    assert_eq!(off.pixels, plain.pixels);
}

/// Only lightness moves: red, green and blue move together, so a colour is not strengthened, and a translucent pixel
/// keeps its alpha with no channel above it.
#[test]
fn edges_keep_colours_and_alpha() {
    let (w, h) = (6, 3);
    let left = Color32::from_rgb(200, 150, 100);
    let right = Color32::from_rgba_premultiplied(20, 30, 40, 60);
    let pixels = (0..w * h).map(|i| if i % w < w / 2 { left } else { right }).collect();
    let mut image = ColorImage::new([w, h], pixels);
    sharpen_edges(&mut image, Edges::Strong);
    let near = image.pixels[w + 2];
    let gap = |c: Color32| (i32::from(c.r()) - i32::from(c.g()), i32::from(c.g()) - i32::from(c.b()));
    assert_ne!(near, left, "the edge moved");
    assert_eq!(gap(near), gap(left), "the channels moved together");
    for px in &image.pixels {
        let [r, g, b, a] = px.to_array();
        assert!(r <= a && g <= a && b <= a, "{px:?}");
    }
    assert!(image.pixels.iter().skip(w / 2).step_by(w).all(|px| px.a() == 60), "the alpha never changes");
}

/// The stripes lie across the screen's width however the view is turned: the unturned page is drawn finely across
/// its height when shown a quarter turn round, and a turn that runs the screen's x against the page reverses the
/// order. Past [`STRIPES_UP_TO`], and when off, there are none.
#[test]
fn stripes_follow_the_view_turn() {
    let (v, r) = (LCD_VERTICAL_TAG, LCD_REVERSED_TAG);
    for (rotation, rgb, bgr) in [(0, 0, r), (90, v | r, v), (180, r, 0), (270, v, v | r)] {
        assert_eq!(Stripes::Rgb.tag(rotation, 2.0), LCD_TAG | rgb, "RGB at {rotation}");
        assert_eq!(Stripes::Bgr.tag(rotation, 2.0), LCD_TAG | bgr, "BGR at {rotation}");
    }
    assert_eq!(Stripes::Rgb.tag(0, STRIPES_UP_TO * 1.5), 0, "drawn finely enough already");
    assert_eq!(Stripes::Off.tag(0, 1.0), 0);
}

/// Changing the stripes or the edges makes the screen pictures new revisions, so they are drawn again; a print preview
/// is the same picture whatever the look, and so is a thumbnail whatever the stripes.
#[test]
fn the_look_redraws_screen_pictures_but_not_print_previews() {
    let mut session = pdfcraft_engine::Session::new();
    let blank = session.create_blank(200.0, 300.0, 1).expect("a blank page");
    let id = session.open_new("blank.pdf", blank).expect("a document");
    let request = ThumbRequest::for_cell(96.0, 1.0);
    let striped = Look { stripes: Stripes::Rgb, ..Look::PLAIN };
    let edged = Look { edges: Edges::Medium, ..Look::PLAIN };
    let screen = |look: Look| DocPages::new(&session, id).look(look).revision(&0usize, &request);
    assert_ne!(screen(Look::PLAIN), screen(striped));
    assert_ne!(screen(Look::PLAIN), screen(edged));
    assert_eq!(screen(Look::PLAIN), screen(striped.without_stripes()));
    let print = PrintPage { page: 0, grayscale: false };
    let preview = |look: Look| DocPages::new(&session, id).look(look).revision(&print, &request);
    let everything = Look {
        crisp: Crisp::Strong,
        stripes: Stripes::Bgr,
        edges: Edges::Strong,
        snap: true,
        bold: true,
        hint: true,
        hint_both: true,
        bitmaps: true,
        contrast: Contrast::Strong,
        lines: Contrast::Strong,
    };
    assert_eq!(preview(Look::PLAIN), preview(everything));
    assert_ne!(screen(Look::PLAIN), screen(Look { snap: true, ..Look::PLAIN }));
    assert_ne!(screen(Look::PLAIN), screen(Look { bold: true, ..Look::PLAIN }));
    assert_ne!(screen(Look::PLAIN), screen(Look { hint: true, ..Look::PLAIN }));
    assert_ne!(screen(Look { hint: true, ..Look::PLAIN }), screen(Look { hint: true, hint_both: true, ..Look::PLAIN }));
    assert_ne!(screen(Look::PLAIN), screen(Look { bitmaps: true, ..Look::PLAIN }));
    assert_ne!(screen(Look::PLAIN), screen(Look { contrast: Contrast::Light, ..Look::PLAIN }));
    assert_ne!(screen(Look { contrast: Contrast::Light, ..Look::PLAIN }), screen(Look { contrast: Contrast::Strong, ..Look::PLAIN }));
    assert_ne!(screen(Look::PLAIN), screen(Look { lines: Contrast::Light, ..Look::PLAIN }));
    assert_ne!(Look { lines: Contrast::Medium, ..Look::PLAIN }.tag(0, 1.0), Look { contrast: Contrast::Medium, ..Look::PLAIN }.tag(0, 1.0));
}

/// The page view's picture is drawn exactly as many pixels as the page takes on screen, not at the request's side
/// rounded up to 16 pixels, which the screen shrinks and blurs; a plain look, and a request for another size, keep
/// the request's side. Both sides are the pixels the page is painted over: the page here shows 135.33 pixels wide,
/// painted over 135, and a picture of 136 (the width rounded up) would be shrunk by a pixel, blurring all of it.
#[test]
fn a_screen_picture_is_drawn_at_the_size_the_page_shows() {
    let mut session = pdfcraft_engine::Session::new();
    let blank = session.create_blank(200.0, 300.0, 2).expect("blank pages");
    let id = session.open_new("blank.pdf", blank).expect("a document");
    // Page 0 shows 203 pixels tall at one pixel a point; the view asks for a side rounded up past it.
    let scale = 203.0 / 300.0;
    let rect = egui::Rect::from_min_size(egui::pos2(10.0, 10.0), egui::vec2((200.0 * scale) as f32, 203.0));
    let placed = [PlacedPage::new(0, rect, scale, (0.0, 203.0))];
    let request = ThumbRequest::for_cell(203.0, 1.0);
    assert!(request.side > 203, "the framework rounds the side up");
    let size = |look: Look, page: usize, request: &ThumbRequest, turned: u16| {
        let pages = DocPages::new(&session, id).look(look).rotated(turned).on_screen(&placed, 1.0);
        let ThumbRender::Later(job) = pages.render(&page, request) else { panic!("a render job") };
        let Ok(LoadedPicture::Image(image)) = job(&Cancel::new()) else { panic!("a picture") };
        image.size
    };
    let long_side = |look: Look, page: usize, request: &ThumbRequest| {
        let [w, h] = size(look, page, request, 0);
        w.max(h)
    };
    let look = Look { crisp: Crisp::Medium, ..Look::PLAIN };
    let painted = [rect.width().round() as usize, 203];
    assert_eq!(size(look, 0, &request, 0), painted, "drawn at the size on screen, both ways");
    assert_eq!(size(look, 1, &request, 0), painted, "a page drawn ahead of showing, at the placed pages' zoom");
    assert_eq!(size(look, 1, &request, 90), [203, painted[0]], "a page shown turned, drawn ahead of showing");
    assert!(long_side(Look::PLAIN, 0, &request) > 203, "a plain look keeps the framework's size");
    assert!(long_side(look, 0, &ThumbRequest::for_cell(400.0, 1.0)) > 300, "another size is drawn as asked");
}

/// A zoom asks for the page's picture a pass before the source sees the page placed at its new size. That first
/// request is not fitted to the screen and the fitted one replaces it a pass later; drawn all the same, a page that
/// takes a second to draw took two for every zoom. Once the fitted request is made the first job gives up, and the
/// fitted one draws the page at the size it shows.
#[test]
fn a_picture_asked_for_before_the_page_was_placed_anew_is_not_drawn_once_the_fitted_one_is_asked_for() {
    let mut session = pdfcraft_engine::Session::new();
    let blank = session.create_blank(200.0, 300.0, 1).expect("a blank page");
    let id = session.open_new("blank.pdf", blank).expect("a document");
    let placed_tall = |tall: f32| {
        let scale = f64::from(tall) / 300.0;
        let rect = egui::Rect::from_min_size(egui::pos2(10.0, 10.0), egui::vec2((200.0 * scale) as f32, tall));
        [PlacedPage::new(0, rect, scale, (0.0, tall))]
    };
    // The page shows 203 pixels tall when a zoom asks for it 521 tall.
    let (before, after) = (placed_tall(203.0), placed_tall(521.0));
    let request = ThumbRequest::for_cell(521.0, 1.0);
    let look = Look { crisp: Crisp::Strong, ..Look::PLAIN };
    let job = |placed: &[PlacedPage]| {
        let pages = DocPages::new(&session, id).look(look).on_screen(placed, 1.0);
        let ThumbRender::Later(job) = pages.render(&0, &request) else { panic!("a render job") };
        job
    };
    let (first, fitted) = (job(&before), job(&after));
    assert!(matches!(first(&Cancel::new()), Err(LoadFailure::Missing)), "replaced by the fitted request before it drew");
    let Ok(LoadedPicture::Image(image)) = fitted(&Cancel::new()) else { panic!("a picture") };
    assert_eq!(image.size[1], 521, "the fitted picture is drawn at the size on screen");
}
