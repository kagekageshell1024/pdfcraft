//! Edit ▸ Take a snapshot (transparent background): the snapshot with its white made transparent,
//! copied as a bitmap and as PNG so the programs that keep transparency (Word, Excel, PowerPoint,
//! PdfCraft's own paste) get it.
//!
//! White becomes transparent by "colour to alpha" against white: each pixel's opacity is how far
//! its furthest channel is from white, and its colour is what, laid over white at that opacity,
//! gives the pixel back. White goes fully transparent, black and saturated colours stay as they
//! are, and the grey of an anti-aliased edge becomes partly transparent black, so the copy shows
//! no white fringe on a coloured background.

use crate::PdfCraftApp;

/// Whether the interface is in Japanese: the shared catalog has no words for this fork's command yet.
fn japanese() -> bool {
    crate::i18n::current().code() == "ja"
}

/// The menu label of `edit.snapshot_transparent` in the current language.
pub(crate) fn menu_label() -> &'static str {
    if japanese() { "スナップショットを撮る（背景を透明）" } else { "Take a snapshot (transparent background)" }
}

/// The notice when the tool is chosen.
pub(crate) fn start_message() -> &'static str {
    if japanese() {
        "コピーする範囲を四角く囲んでください（白い背景は透明になります）"
    } else {
        "Drag a rectangle around the area to copy (white becomes transparent)"
    }
}

/// The notice after a copy of `w` × `h` pixels.
pub(crate) fn copied_message(w: u32, h: u32) -> String {
    if japanese() {
        format!("背景を透明にしてコピーしました（{w} × {h} ピクセル）")
    } else {
        format!("The selected area has been copied with a transparent background ({w} × {h} pixels)")
    }
}

/// Unpremultiplied `rgba` (premultiplied, as the renderer draws it) with white made transparent,
/// in place: straight RGBA8, as the clipboard takes it.
pub(crate) fn white_to_alpha(rgba: &mut [u8]) {
    for p in rgba.as_chunks_mut::<4>().0 {
        // The page under the area is opaque; a pixel that isn't is first composited over white,
        // which is what the snapshot shows.
        let a = u32::from(p[3]);
        let over_white = |c: u8| (u32::from(c) + (255 - a)).min(255);
        let (r, g, b) = (over_white(p[0]), over_white(p[1]), over_white(p[2]));
        let distance = 255 - r.min(g).min(b);
        if distance == 0 {
            p.copy_from_slice(&[0, 0, 0, 0]);
            continue;
        }
        // c = 255 - (255 - c_seen) * 255 / alpha, rounded.
        let back = |c: u32| (255 - ((255 - c) * 255 + distance / 2) / distance) as u8;
        p.copy_from_slice(&[back(r), back(g), back(b), distance as u8]);
    }
}

impl PdfCraftApp {
    /// Render `view_rect` (page view points) of `page` as the snapshot does, make its white
    /// transparent and copy it as a bitmap and PNG: (width, height).
    pub(crate) fn snapshot_transparent(&mut self, ctx: &egui::Context, index: usize, page: usize, view_rect: [f32; 4]) -> Result<(u32, u32), String> {
        use craft::platform::clipboard::{ClipboardImage, Flavor, PNG};
        let (w, h, pixels) = self.render_area(ctx, index, page, view_rect)?;
        let mut rgba = pixels.to_vec();
        white_to_alpha(&mut rgba);
        let png = crate::create_ui::png_from_rgba(w as usize, h as usize, &rgba)?;
        let image = ClipboardImage { width: w, height: h, rgba };
        // The bitmap first, with its PNG beside it: Windows gets both the bitmap and the
        // registered "PNG" format, which keeps the transparency.
        self.clipboard.write(&[Flavor::rgba8(&image), Flavor::new(PNG, png)]).map(|_| ()).map_err(|e| e.to_string())?;
        self.last_snapshot_of = Some((self.views[index].id, page, view_rect));
        Ok((w, h))
    }
}

#[cfg(test)]
mod tests {
    use super::white_to_alpha;

    fn one(p: [u8; 4]) -> [u8; 4] {
        let mut px = p.to_vec();
        white_to_alpha(&mut px);
        px.try_into().unwrap()
    }

    #[test]
    fn white_goes_transparent() {
        assert_eq!(one([255, 255, 255, 255])[3], 0);
    }

    #[test]
    fn black_stays_black_and_opaque() {
        assert_eq!(one([0, 0, 0, 255]), [0, 0, 0, 255]);
    }

    #[test]
    fn grey_becomes_half_transparent_black() {
        let [r, g, b, a] = one([128, 128, 128, 255]);
        assert_eq!((r, g, b), (0, 0, 0));
        assert!((126..=128).contains(&a), "{a}");
    }

    #[test]
    fn red_stays_red_and_opaque() {
        assert_eq!(one([255, 0, 0, 255]), [255, 0, 0, 255]);
    }

    #[test]
    fn a_pale_colour_is_its_colour_partly_transparent() {
        // Pale blue over white: pure blue at about a fifth opacity.
        let [r, g, b, a] = one([200, 200, 255, 255]);
        assert_eq!((r, g, b), (0, 0, 255));
        assert!((54..=56).contains(&a), "{a}");
    }

    #[test]
    fn laid_back_over_white_it_looks_the_same() {
        for p in [[30u8, 120, 200, 255], [250, 240, 10, 255], [90, 90, 90, 255], [255, 128, 0, 255]] {
            let [r, g, b, a] = one(p);
            let over = |c: u8| (u32::from(c) * u32::from(a) + 255 * (255 - u32::from(a)) + 127) / 255;
            for (seen, back) in [(p[0], over(r)), (p[1], over(g)), (p[2], over(b))] {
                assert!(u32::from(seen).abs_diff(back) <= 1, "{p:?} → {:?}", [r, g, b, a]);
            }
        }
    }
}
