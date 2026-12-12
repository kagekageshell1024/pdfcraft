//! Japanese in text boxes: drawn from the craft-fonts Japanese face as Type 3 glyphs beside the
//! standard font, instead of `?`. These need a build with craft-fonts (`CRAFT_FONTS_DIR`); without
//! a Japanese face they check nothing.

use super::*;

fn has_japanese_face() -> bool {
    pdfcraft_fonts::document_japanese_font().is_some()
}

/// The `/Font` resources of `d`'s normal appearance: (resource name, font dictionary).
fn ap_fonts(doc: &Document, d: &Dict) -> Vec<(String, Dict)> {
    let n = d.get(b"AP").map(|a| doc.resolve(a)).and_then(|a| a.as_dict().and_then(|a| a.reference(b"N"))).expect("has /AP /N");
    let obj = doc.get(n);
    let Object::Stream(s) = &*obj else { panic!("AP is not a stream") };
    let res = s.dict.get(b"Resources").map(|r| doc.resolve(r)).and_then(|r| r.as_dict().cloned()).expect("resources");
    let fonts = res.get(b"Font").map(|f| doc.resolve(f)).and_then(|f| f.as_dict().cloned()).expect("fonts");
    fonts.iter().map(|(k, v)| (String::from_utf8_lossy(k).into_owned(), doc.resolve(v).as_dict().cloned().expect("a font dictionary"))).collect()
}

/// The `/ToUnicode` text of every Type 3 font in `fonts`.
fn to_unicode(doc: &Document, fonts: &[(String, Dict)]) -> String {
    fonts
        .iter()
        .filter_map(|(_, f)| f.get(b"ToUnicode"))
        .map(|t| {
            let obj = doc.resolve(t);
            let Object::Stream(s) = &*obj else { panic!("ToUnicode is not a stream") };
            String::from_utf8_lossy(&s.decoded().unwrap()).into_owned()
        })
        .collect()
}

fn utf16_hex(s: &str) -> String {
    s.encode_utf16().map(|u| format!("{u:04X}")).collect()
}

#[test]
fn japanese_text_box_is_drawn_without_question_marks() {
    if !has_japanese_face() {
        return;
    }
    let mut doc = fixture();
    let mut boxed = new(0, Shape::TextBox { rect: [100.0, 600.0, 400.0, 650.0], font_size: 12.0 });
    boxed.contents = "RC梁 B×D=400×700、Fc24 です。".into();
    let t = add_annotation(&mut doc, &boxed, &meta("ja")).unwrap();
    let doc = reopen(&doc);
    let d = &list(&doc, 0)[t];
    assert_eq!(text(d, b"Contents"), "RC梁 B×D=400×700、Fc24 です。");
    assert_eq!(pdfcraft_fonts::undrawn_mark(d), None, "nothing is drawn as ?");
    assert_eq!(appearance::undrawable_text(d), None);
    let ap = ap_content(&doc, d);
    assert!(!ap.contains('?'), "{ap}");
    // The Latin text stays in the standard font, the Japanese in Type 3 fonts named PCJa….
    assert!(ap.contains("(RC)") || ap.contains("(RC"), "{ap}");
    let fonts = ap_fonts(&doc, d);
    let japanese: Vec<_> = fonts.iter().filter(|(name, _)| name.starts_with("PCJa")).collect();
    assert!(!japanese.is_empty(), "{:?}", fonts.iter().map(|(n, _)| n).collect::<Vec<_>>());
    assert!(japanese.iter().all(|(_, f)| f.name(b"Subtype") == Some(&b"Type3"[..])));
    // Copy and search get the characters back.
    let cmap = to_unicode(&doc, &fonts);
    for c in ["梁", "、", "で", "す", "。"] {
        assert!(cmap.contains(&utf16_hex(c)), "{c} is in the ToUnicode map");
    }
}

#[test]
fn many_kanji_take_more_than_one_type3_font() {
    if !has_japanese_face() {
        return;
    }
    // 300 distinct ideographs: more than one Type 3 font holds (240).
    let text: String = (0x4E00u32..0x4E00 + 600)
        .filter_map(char::from_u32)
        .filter(|c| pdfcraft_fonts::japanese::japanese_fallback(*c, Default::default()))
        .take(300)
        .collect();
    assert_eq!(text.chars().count(), 300);
    let mut doc = fixture();
    let mut boxed = new(0, Shape::TextBox { rect: [20.0, 20.0, 590.0, 770.0], font_size: 10.0 });
    boxed.contents = text;
    let t = add_annotation(&mut doc, &boxed, &meta("kanji")).unwrap();
    let doc = reopen(&doc);
    let d = &list(&doc, 0)[t];
    assert_eq!(pdfcraft_fonts::undrawn_mark(d), None);
    let japanese = ap_fonts(&doc, d).into_iter().filter(|(name, _)| name.starts_with("PCJa")).count();
    assert!(japanese >= 2, "{japanese} Type 3 fonts");
}

#[test]
fn long_japanese_text_wraps_inside_the_box() {
    if !has_japanese_face() {
        return;
    }
    let text = "構造計算書の内容を確認し、梁の断面と配筋を修正してください。";
    let lines = appearance::wrap(text, 12.0, 100.0);
    assert!(lines.len() > 1, "{lines:?}");
    assert_eq!(lines.concat(), text, "nothing is lost or added");
    assert!(lines.iter().all(|l| appearance::text_width(l, 12.0) <= 100.0 + 1e-6), "{lines:?}");
    assert!(lines.iter().skip(1).all(|l| !l.starts_with(['、', '。'])), "{lines:?}");
    let mut doc = fixture();
    let mut boxed = new(0, Shape::TextBox { rect: [100.0, 500.0, 210.0, 650.0], font_size: 12.0 });
    boxed.contents = text.into();
    let t = add_annotation(&mut doc, &boxed, &meta("wrap")).unwrap();
    let d = &list(&doc, 0)[t];
    assert_eq!(pdfcraft_fonts::undrawn_mark(d), None);
}

#[test]
fn a_times_text_box_draws_japanese_in_mincho() {
    if !has_japanese_face() {
        return;
    }
    let mut doc = fixture();
    let mut d = Dict::new();
    d.set(b"Type".to_vec(), Object::name("Annot"));
    d.set(b"Subtype".to_vec(), Object::name("FreeText"));
    d.set(b"Rect".to_vec(), Object::Array([100.0, 300.0, 300.0, 330.0].iter().map(|v| Object::Real(*v)).collect()));
    d.set(b"DA".to_vec(), PdfString::literal(b"0 g /TiRo 12 Tf".to_vec()));
    d.set(b"Contents".to_vec(), PdfString::text("明朝体のテスト"));
    let r = doc.add(Object::Dict(d));
    let page = page_ref(&doc, 0).unwrap();
    let mut on_page = annots(&doc, page);
    on_page.push(Object::Ref(r));
    set_annots(&mut doc, page, on_page).unwrap();
    set_appearance(&mut doc, r).unwrap();
    let d = doc.get(r).as_dict().cloned().unwrap();
    assert_eq!(pdfcraft_fonts::undrawn_mark(&d), None);
    let families: Vec<String> = ap_fonts(&doc, &d)
        .iter()
        .filter(|(name, _)| name.starts_with("PCJa"))
        .filter_map(|(_, f)| f.get(b"FontDescriptor").map(|fd| doc.resolve(fd)))
        .filter_map(|fd| fd.as_dict().and_then(|fd| fd.get(b"FontFamily")).and_then(|f| f.as_string()).map(|s| s.to_text()))
        .collect();
    assert!(!families.is_empty() && families.iter().all(|f| f.contains("Mincho")), "{families:?}");
}

#[test]
fn hangul_is_still_undrawable() {
    let d = {
        let mut d = Dict::new();
        d.set(b"Subtype".to_vec(), Object::name("FreeText"));
        d.set(b"Contents".to_vec(), PdfString::text("서명 です"));
        d
    };
    assert_eq!(appearance::undrawable_text(&d).map(|(_, c)| c), Some('서'));
}

#[test]
fn japanese_callout_is_drawn_without_question_marks() {
    if !has_japanese_face() {
        return;
    }
    let mut doc = fixture();
    let shape = Shape::Callout {
        rect: [300.0, 600.0, 500.0, 640.0],
        knee: [260.0, 560.0],
        point: [200.0, 520.0],
        font_size: 12.0,
        ending: LineEnding::OpenArrow,
    };
    let c = add_annotation(&mut doc, &new(0, shape), &meta("callout")).unwrap();
    set_contents(&mut doc, 0, c, "ここを修正（梁せい700）", &meta("")).unwrap();
    let doc = reopen(&doc);
    let d = &list(&doc, 0)[c];
    assert_eq!(d.name(b"IT"), Some(&b"FreeTextCallout"[..]));
    assert_eq!(pdfcraft_fonts::undrawn_mark(d), None);
    let ap = ap_content(&doc, d);
    assert!(!ap.contains('?'), "{ap}");
    assert!(ap_fonts(&doc, d).iter().any(|(name, _)| name.starts_with("PCJa")));
}
