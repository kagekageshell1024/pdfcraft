//! PdfCraft JA: 文字と線をくっきり表示 (docs/my-fork/crisp-display.md).

use std::sync::Arc;

use craft::ui::primitives::textures::{ThumbRequest, ThumbSource as _};
use egui::{Color32, ColorImage};

use super::{Crisp, sharpen};
use crate::PdfCraftApp;
use crate::canvas::pictures::{DocPages, PrintPage};
use crate::canvas::sharper::Look;

/// `pixels` darkened by `level`.
fn sharpened(level: Crisp, pixels: &[Color32]) -> Vec<Color32> {
    let mut image = ColorImage::new([pixels.len(), 1], pixels.to_vec());
    sharpen(&mut image, level);
    image.pixels
}

const ON: [Crisp; 3] = [Crisp::Light, Crisp::Medium, Crisp::Strong];

#[test]
fn white_black_and_transparent_stay_as_they_are() {
    let fixed = [Color32::WHITE, Color32::BLACK, Color32::TRANSPARENT, Color32::from_rgba_premultiplied(0, 0, 0, 128)];
    for level in ON {
        assert_eq!(sharpened(level, &fixed), fixed, "{level:?}");
    }
}

#[test]
fn a_mid_grey_gets_darker_the_stronger_the_setting() {
    let grey = Color32::from_gray(160);
    let mut last = grey.r();
    for level in ON {
        let out = sharpened(level, &[grey])[0];
        assert!(out.r() < last, "{level:?} is darker than the step before");
        assert_eq!((out.r(), out.a()), (out.g(), 255), "stays a grey, opaque");
        last = out.r();
    }
    // The strongest still keeps a light grey apart from black.
    assert!(sharpened(Crisp::Strong, &[Color32::from_gray(200)])[0].r() > 0);
}

#[test]
fn off_changes_nothing() {
    let pixels = [Color32::from_gray(160), Color32::from_rgb(200, 120, 40), Color32::from_rgba_premultiplied(60, 30, 10, 100)];
    assert_eq!(sharpened(Crisp::Off, &pixels), pixels);
}

/// A translucent pixel darkens like the opaque colour it stands for, at its own alpha.
#[test]
fn a_translucent_pixel_darkens_like_its_opaque_colour() {
    let opaque = sharpened(Crisp::Medium, &[Color32::from_gray(160)])[0];
    // 160 at half alpha, premultiplied.
    let half = sharpened(Crisp::Medium, &[Color32::from_rgba_premultiplied(80, 80, 80, 128)])[0];
    assert_eq!(half.a(), 128, "the alpha stays");
    assert!(half.r() < 80, "darker than it was");
    let expected = i32::from(opaque.r()) * 128 / 255;
    assert!((i32::from(half.r()) - expected).abs() <= 1, "{} against {expected}", half.r());
    assert!(half.r() <= half.a(), "still a premultiplied colour");
}

/// Changing the strength makes every screen picture a new revision, so the pages on screen are drawn again; a print
/// preview is the same picture whatever the strength.
#[test]
fn the_strength_redraws_screen_pictures_but_not_print_previews() {
    let mut session = pdfcraft_engine::Session::new();
    let blank = session.create_blank(200.0, 300.0, 1).expect("a blank page");
    let id = session.open_new("blank.pdf", blank).expect("a document");
    let request = ThumbRequest::for_cell(96.0, 1.0);
    let screen = |level| DocPages::new(&session, id).look(Look { crisp: level, ..Look::PLAIN }).revision(&0usize, &request);
    assert_ne!(screen(Crisp::Off), screen(Crisp::Medium));
    assert_ne!(screen(Crisp::Medium), screen(Crisp::Strong));
    let print = PrintPage { page: 0, grayscale: false };
    let preview = |level| DocPages::new(&session, id).look(Look { crisp: level, ..Look::PLAIN }).revision(&print, &request);
    assert_eq!(preview(Crisp::Off), preview(Crisp::Strong));
}

/// A page like a drawing: thin lines at angles and small text, with a correct cross-reference table.
fn drawing() -> Vec<u8> {
    let content = "0 G 0.25 w 10 20 m 290 380 l S 0.5 w 10 380 m 290 20 l S 0.35 w 20 100 m 280 140 l S \
                   BT /F1 6 Tf 20 60 Td (SCALE 1:100 DWG No. S-201) Tj ET";
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 /MediaBox [0 0 300 400] >>".to_owned(),
        "<< /Type /Page /Parent 2 0 R /Resources << /Font << /F1 5 0 R >> >> /Contents 4 0 R >>".to_owned(),
        format!("<< /Length {} >>\nstream\n{content}\nendstream", content.len()),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_owned(),
    ];
    let mut pdf = b"%PDF-1.7\n".to_vec();
    let mut offsets = Vec::new();
    for (n, body) in objects.iter().enumerate() {
        offsets.push(pdf.len());
        pdf.extend_from_slice(format!("{} 0 obj\n{body}\nendobj\n", n + 1).as_bytes());
    }
    let xref = pdf.len();
    pdf.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes());
    for offset in offsets {
        pdf.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
    }
    pdf.extend_from_slice(format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", objects.len() + 1).as_bytes());
    pdf
}

fn app() -> PdfCraftApp {
    let info = craft::host::AppInfo { id: "pdfcraft", name: "PdfCraft", version: "0" };
    let host = craft::host::Host::builder(info).jobs(Arc::new(craft::host::ManualJobs::new())).build();
    let wake = craft::host::Wake::none();
    let (intake, _) = craft::platform::open::FileIntake::new(wake.clone());
    let clipboard = craft::platform::clipboard::Clipboard::new(craft::platform::clipboard::EventClipboard::new(|| 0, |_| Ok(0)));
    let watch = craft::platform::watch::FileWatch::new(wake.clone());
    let services = crate::AppServices::new(wake, clipboard, None, None, intake, watch);
    PdfCraftApp::with_host(Arc::new(host), services)
}

/// A snapshot copies the page as rendered, whatever the screen shows.
#[test]
fn snapshots_are_the_same_at_every_strength() {
    let ctx = egui::Context::default();
    let mut app = app();
    app.open_bytes(&ctx, "drawing.pdf", None, drawing()).expect("opens");
    let area = [0.0, 0.0, 300.0, 400.0];
    let (w, h, plain) = app.render_area(&ctx, 0, 0, area).expect("renders");
    for level in ON {
        app.set_screen_look(Look { crisp: level, ..Look::PLAIN });
        let (_, _, again) = app.render_area(&ctx, 0, 0, area).expect("renders");
        assert!(again.to_vec() == plain.to_vec(), "{level:?} changed the snapshot");
    }
    // The page has the grey edges the screen darkens, so the comparison means something.
    let mut screen = crate::canvas::texture_image([w as usize, h as usize], plain);
    let before = screen.pixels.clone();
    sharpen(&mut screen, Crisp::Medium);
    assert_ne!(before, screen.pixels, "the drawing has edges to darken");
}
