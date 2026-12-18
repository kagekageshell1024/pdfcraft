//! PdfCraft JA: Japanese font names that are not written in letters.
//!
//! Windows names its Mincho faces in Japanese (ＭＳ 明朝, ＭＳ Ｐ明朝, 游明朝), and a PDF printed from them carries the
//! name in Shift-JIS. Read as UTF-8 it has no `mincho` in it, so what was typed into such a paragraph was given a Gothic
//! face, and its digits Helvetica, beside the Mincho glyphs already there.

/// What a byte that is not UTF-8 reads as.
const LOST: char = char::REPLACEMENT_CHARACTER;

/// Whether `base_font`, read as UTF-8 with [`LOST`] for each byte that isn't, has 明朝 (Mincho) in Shift-JIS in it.
///
/// 明朝 is the bytes 96 BE 92 A9: four lost in a row. A kanji beside it adds a letter after a lost one, or two more
/// lost ones, so exactly four are asked for: 丸ｺﾞｼｯｸ (seven) and 正楷書体 (eight) are no Mincho, and ゴシック has no
/// two together.
pub(super) fn names_mincho(base_font: &str) -> bool {
    let mut run = 0_usize;
    for c in base_font.chars().chain(std::iter::once(' ')) {
        if c == LOST {
            run = run.saturating_add(1);
            continue;
        }
        if run == 4 {
            return true;
        }
        run = 0;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::names_mincho;
    use crate::added::Family;
    use crate::text::source_family;

    /// ＭＳ Ｐ明朝 as a PDF printed on Windows names it, with a subset tag.
    const MS_P_MINCHO: &[u8] = b"ABCDEF+\x82\x6c\x82\x72\x82\x6f\x96\xbe\x92\xa9-WinCharSetFFFF-H";
    /// ＭＳ 明朝 and 游明朝.
    const MS_MINCHO: &[u8] = b"\x82\x6c\x82\x72 \x96\xbe\x92\xa9";
    const YU_MINCHO: &[u8] = b"\x97\x56\x96\xbe\x92\xa9";
    /// ＭＳ Ｐゴシック and HG丸ｺﾞｼｯｸM-PRO.
    const MS_P_GOTHIC: &[u8] = b"\x82\x6c\x82\x72\x82\x6f\x83\x53\x83\x56\x83\x62\x83\x4e";
    const MARU_GOTHIC: &[u8] = b"HG\x8a\xdb\xba\xde\xbc\xaf\xb8M-PRO";

    fn read(name: &[u8]) -> String {
        String::from_utf8_lossy(name).into_owned()
    }

    #[test]
    fn mincho_named_in_shift_jis_is_a_serif_face_and_gothic_is_not() {
        for name in [MS_P_MINCHO, MS_MINCHO, YU_MINCHO] {
            assert!(names_mincho(&read(name)), "{name:?}");
            assert!(source_family(&read(name)) == Family::Times, "{name:?}");
        }
        for name in [MS_P_GOTHIC, MARU_GOTHIC] {
            assert!(!names_mincho(&read(name)), "{name:?}");
            assert!(source_family(&read(name)) == Family::Helvetica, "{name:?}");
        }
    }
}
