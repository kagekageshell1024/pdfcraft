//! Japanese text in generated appearances (text boxes and callouts): which characters the
//! craft-fonts Japanese face draws beside the standard font, and line breaking for text with no
//! spaces between words.
//!
//! Japanese is drawn like Thai ([`crate::shaped_text`]): each distinct character becomes one glyph
//! of a Type 3 font built from the face's outlines, with a `/ToUnicode` map so copy and search
//! work. Without craft-fonts nothing here draws and the text stays undrawable as before.

use crate::ShapedScript;

/// The craft-fonts Japanese face a run is drawn in: Gothic (BIZ UDPGothic) unless the box's
/// standard face is a serif one, then Mincho.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum JapaneseStyle {
    #[default]
    Gothic,
    GothicBold,
    Mincho,
}

impl JapaneseStyle {
    /// The style that goes with a box drawn in the standard face named `base_font`
    /// (`Helvetica-Bold`, `Times-Roman`, …): Mincho beside Times, bold Gothic beside a bold face.
    pub fn for_base_font(base_font: &str) -> Self {
        if base_font.starts_with("Times") {
            Self::Mincho
        } else if base_font.contains("Bold") {
            Self::GothicBold
        } else {
            Self::Gothic
        }
    }

    pub(crate) fn script(self) -> ShapedScript {
        match self {
            Self::Gothic => ShapedScript::Japanese,
            Self::GothicBold => ShapedScript::JapaneseBold,
            Self::Mincho => ShapedScript::JapaneseMincho,
        }
    }
}

/// Kana, CJK ideographs, CJK punctuation and full-width forms: the characters the Japanese face
/// is for (the same ranges the text editor's Japanese fallback uses).
pub fn is_japanese(c: char) -> bool {
    matches!(
        u32::from(c),
        0x3000..=0x30FF | 0x31F0..=0x31FF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF | 0xFF00..=0xFFEF
    )
}

/// Whether a generated appearance draws `c` from the Japanese face in `style`: a character the
/// standard fonts can't draw (kana, kanji, `※`, `①`, `→`) that the face has.
pub fn japanese_fallback(c: char, style: JapaneseStyle) -> bool {
    if matches!(c, '\n' | '\r') || crate::shaped_text::is_thai(c) || crate::win_ansi_encodable(c) {
        return false;
    }
    crate::shaping::script_has(style.script(), c)
}

/// Characters a line never starts with (closing brackets, punctuation, small kana, the long vowel
/// mark): JIS X 4051 line-start prohibition, the common set.
pub fn no_line_start(c: char) -> bool {
    matches!(
        c,
        '、' | '。'
            | '，'
            | '．'
            | '・'
            | '：'
            | '；'
            | '？'
            | '！'
            | '‼'
            | '⁇'
            | '゛'
            | '゜'
            | 'ヽ'
            | 'ヾ'
            | 'ゝ'
            | 'ゞ'
            | '々'
            | '〻'
            | 'ー'
            | '）'
            | '］'
            | '｝'
            | '〕'
            | '〉'
            | '》'
            | '」'
            | '』'
            | '】'
            | '〙'
            | '〗'
            | '｠'
            | '»'
            | '〟'
            | '’'
            | '”'
            | 'ぁ'
            | 'ぃ'
            | 'ぅ'
            | 'ぇ'
            | 'ぉ'
            | 'っ'
            | 'ゃ'
            | 'ゅ'
            | 'ょ'
            | 'ゎ'
            | 'ゕ'
            | 'ゖ'
            | 'ァ'
            | 'ィ'
            | 'ゥ'
            | 'ェ'
            | 'ォ'
            | 'ッ'
            | 'ャ'
            | 'ュ'
            | 'ョ'
            | 'ヮ'
            | 'ヵ'
            | 'ヶ'
            | 'ㇰ'..='ㇿ' | ')' | ']' | '}' | ',' | '.' | ':' | ';' | '!' | '?' | '%' | '‰' | '℃' | '°'
    )
}

/// Characters a line never ends with (opening brackets).
pub fn no_line_end(c: char) -> bool {
    matches!(c, '（' | '［' | '｛' | '〔' | '〈' | '《' | '「' | '『' | '【' | '〘' | '〖' | '｟' | '«' | '〝' | '‘' | '“' | '(' | '[' | '{')
}

/// Whether a line may break between `a` and `b` with no space between them: beside a Japanese
/// character, unless line-start or line-end prohibition forbids it.
fn breakable(a: char, b: char) -> bool {
    (is_japanese(a) || is_japanese(b)) && !no_line_start(b) && !no_line_end(a)
}

/// `text` wrapped `width` wide as `measure` measures it, for text with Japanese in it: a line
/// breaks at a space as [`crate::wrap_with`] does, and also between Japanese characters, keeping
/// closing punctuation off the start of a line and opening brackets off its end. Text without
/// Japanese is wrapped by [`crate::wrap_with`] unchanged.
pub fn wrap_japanese_with(text: &str, size: f64, width: f64, measure: impl Fn(&str, f64) -> f64) -> Vec<String> {
    if !text.chars().any(is_japanese) {
        return crate::wrap_with(text, size, width, measure);
    }
    let mut lines = Vec::new();
    for para in text.replace("\r\n", "\n").split(['\n', '\r']) {
        // Units that stay together: a run of characters with no break opportunity inside it, then
        // whether a space follows it (the space is dropped at a line break).
        let mut units: Vec<String> = Vec::new();
        let mut current = String::new();
        let mut prev: Option<char> = None;
        for c in para.chars() {
            if c == ' ' {
                current.push(' ');
                units.push(std::mem::take(&mut current));
                prev = None;
                continue;
            }
            if let Some(p) = prev
                && !current.is_empty()
                && breakable(p, c)
            {
                units.push(std::mem::take(&mut current));
            }
            current.push(c);
            prev = Some(c);
        }
        if !current.is_empty() {
            units.push(current);
        }
        let mut line = String::new();
        for unit in units {
            let candidate = format!("{line}{unit}");
            if line.is_empty() || measure(candidate.trim_end_matches(' '), size) <= width {
                line = candidate;
                continue;
            }
            lines.push(line.trim_end_matches(' ').to_string());
            line = String::new();
            // A unit wider than the box (a long English word) is broken between characters.
            if measure(unit.trim_end_matches(' '), size) > width {
                for c in unit.chars() {
                    let candidate = format!("{line}{c}");
                    if !line.is_empty() && measure(candidate.trim_end_matches(' '), size) > width {
                        lines.push(line.trim_end_matches(' ').to_string());
                        line = c.to_string();
                    } else {
                        line = candidate;
                    }
                }
            } else {
                line = unit;
            }
        }
        lines.push(line.trim_end_matches(' ').to_string());
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every character one unit wide, a space half.
    fn mono(s: &str, size: f64) -> f64 {
        s.chars().map(|c| if c == ' ' { 0.5 } else { 1.0 }).sum::<f64>() * size
    }

    #[test]
    fn japanese_breaks_between_characters() {
        let lines = wrap_japanese_with("日本語のテキストボックス", 1.0, 5.0, mono);
        assert_eq!(lines, ["日本語のテ", "キストボッ", "クス"]);
    }

    #[test]
    fn punctuation_stays_off_the_line_start() {
        // "。" would start the second line: it goes with the character before it.
        let lines = wrap_japanese_with("あいうえ。かきく", 1.0, 4.0, mono);
        assert!(lines.iter().all(|l| !l.starts_with('。')), "{lines:?}");
        assert_eq!(lines.concat(), "あいうえ。かきく");
    }

    #[test]
    fn opening_bracket_stays_off_the_line_end() {
        let lines = wrap_japanese_with("あいう「えお」", 1.0, 4.0, mono);
        assert!(lines.iter().all(|l| !l.ends_with('「')), "{lines:?}");
        assert_eq!(lines.concat(), "あいう「えお」");
    }

    #[test]
    fn english_words_are_not_broken() {
        let lines = wrap_japanese_with("梁 B×D=400×700 です", 1.0, 13.0, mono);
        assert!(lines.iter().any(|l| l.contains("B×D=400×700")), "{lines:?}");
    }

    #[test]
    fn text_without_japanese_wraps_as_before() {
        let text = "the quick brown fox";
        assert_eq!(wrap_japanese_with(text, 1.0, 10.0, mono), crate::wrap_with(text, 1.0, 10.0, mono));
    }

    #[test]
    fn line_breaks_are_kept() {
        assert_eq!(wrap_japanese_with("一行目\n二行目", 1.0, 10.0, mono), ["一行目", "二行目"]);
    }

    #[test]
    fn style_follows_the_standard_face() {
        assert_eq!(JapaneseStyle::for_base_font("Helvetica"), JapaneseStyle::Gothic);
        assert_eq!(JapaneseStyle::for_base_font("Helvetica-Bold"), JapaneseStyle::GothicBold);
        assert_eq!(JapaneseStyle::for_base_font("Times-Bold"), JapaneseStyle::Mincho);
        assert_eq!(JapaneseStyle::for_base_font("Courier"), JapaneseStyle::Gothic);
    }
}
