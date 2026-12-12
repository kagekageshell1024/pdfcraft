//! PdfCraft JA: Japanese in a header, footer or text watermark is drawn from the craft-fonts
//! Japanese face, as text boxes and Add text draw it: Type 3 glyphs with a ToUnicode map, beside
//! the mark's standard face. A build without the face refuses it as before.
use pdfcraft_cos::{Document, Object};

use super::{cx, fixture, reopen, streams, without_craft_fonts};
use crate::place::stream_bytes;
use crate::*;

/// The page's fonts whose resource names start with `prefix`.
fn fonts_named(doc: &Document, page: usize, prefix: &[u8]) -> Vec<(Vec<u8>, Object)> {
    let p = &pdfcraft_model::pages(doc)[page];
    let res = doc.resolve(p.dict.get(b"Resources").unwrap());
    let fonts = doc.resolve(res.as_dict().unwrap().get(b"Font").unwrap()).as_dict().unwrap().clone();
    fonts.iter().filter(|(k, _)| k.starts_with(prefix)).map(|(k, v)| (k.clone(), v.clone())).collect()
}

/// What the fonts' ToUnicode maps say they draw.
fn mapped(doc: &Document, fonts: &[(Vec<u8>, Object)]) -> String {
    let mut out = String::new();
    for (_, f) in fonts {
        let f = doc.resolve(f).as_dict().unwrap().clone();
        assert_eq!(f.name(b"Subtype"), Some(&b"Type3"[..]));
        out += &String::from_utf8_lossy(&stream_bytes(doc, f.get(b"ToUnicode").unwrap()).unwrap());
    }
    out
}

#[test]
fn japanese_headers_footers_and_watermarks_are_drawn_from_the_japanese_face() {
    let blank = String::new;
    let footer = HeaderFooter {
        text: ["社外秘".into(), "<<1>> ページ".into(), blank(), blank(), blank(), "設計部 Rev.2".into()],
        ..HeaderFooter::default()
    };
    let wm = Watermark { text: "社外秘\nDRAFT".into(), ..Watermark::default() };
    if without_craft_fonts("japanese_headers_footers_and_watermarks_are_drawn_from_the_japanese_face") {
        // Without the face, Japanese stays refused, never written as `?`.
        assert_eq!((footer.first_undrawable(), wm.first_undrawable()), (Some('社'), Some('社')));
        let mut doc = fixture();
        assert!(add_header_footer(&mut doc, &[0], &footer, false, &cx()).is_err());
        assert!(add_watermark(&mut doc, &[0], &wm, false).is_err());
        return;
    }
    assert_eq!((footer.first_undrawable(), wm.first_undrawable()), (None, None), "the dialog offers OK");
    let mut doc = fixture();
    add_header_footer(&mut doc, &[0, 1], &footer, false, &cx()).unwrap();
    add_watermark(&mut doc, &[0, 1], &wm, false).unwrap();
    let doc = reopen(&doc);
    let mut shared = Vec::new();
    for page in 0..2 {
        let drawn = streams(&doc, page).concat();
        assert!(drawn.contains("/PCJa") && drawn.contains("(DRAFT) Tj") && drawn.contains("Rev.2") && !drawn.contains("(?"), "{drawn}");
        let japanese = fonts_named(&doc, page, b"PCJa");
        assert_eq!(japanese.len(), 2, "the header's fonts and the watermark's");
        let map = mapped(&doc, &japanese);
        // 社 (U+793E), ペ (U+30DA) and 設 (U+8A2D) copy as typed.
        for text in ["793E", "30DA", "8A2D"] {
            assert!(map.contains(text), "{text} in {map}");
        }
        shared.push(japanese);
    }
    assert_eq!(shared[0], shared[1], "every page draws with the same fonts");
    // Update finds it again, with its Japanese.
    let listed = header_footers(&doc);
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].settings.text, footer.text);
}

/// Centred and right-aligned Japanese is placed by its drawn width: a longer line starts farther
/// left.
#[test]
fn japanese_is_aligned_by_its_width() {
    if without_craft_fonts("japanese_is_aligned_by_its_width") {
        return;
    }
    let right = |t: &str| HeaderFooter {
        text: [String::new(), String::new(), t.into(), String::new(), String::new(), String::new()],
        ..HeaderFooter::default()
    };
    let x_of = |t: &str| {
        let mut doc = fixture();
        add_header_footer(&mut doc, &[0], &right(t), false, &cx()).unwrap();
        let header = streams(&doc, 0).into_iter().find(|s| s.contains("/PCHelv")).expect("the header's stream");
        // The first text position the header sets: `1 0 0 1 x y Tm`.
        let words: Vec<&str> = header.split_whitespace().collect();
        let at = words.iter().position(|w| *w == "Tm").unwrap_or_else(|| panic!("no Tm in {header}"));
        words[at - 2].parse::<f64>().unwrap()
    };
    let short = x_of("社外秘");
    let long = x_of("社外秘社外秘社外秘");
    assert!(long < short - 20.0, "six more characters start well to the left: {long} {short}");
}
