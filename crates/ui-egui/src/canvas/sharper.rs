//! PdfCraft JA: サブピクセル表示 and 輪郭を強調 (docs/my-fork/sharper-display.md), beside 文字と線をくっきり表示
//! (`crisp`).
//!
//! - Stripes: the page view's pictures are drawn for a striped LCD panel (`pdfcraft_render::LCD_TAG`), so glyph and
//!   line edges fall on thirds of a pixel. Only while a picture is drawn at most [`STRIPES_UP_TO`] device pixels per
//!   point: past it glyphs are large enough to gain little, and the pictures large enough to cost most. Never for
//!   thumbnails, which are shown scaled, nor print previews.
//! - Edges: an unsharp mask on the pictures' lightness, which steepens the step from an edge to the paper. The
//!   lightness alone changes, so colours, and the stripes' fringes, are not strengthened.
//!
//! Only what is shown on screen changes, as with `crisp`.

use craft::ui::contract::Entry;
use craft::ui::patterns::preferences::{RowKind, RowSpec};
use egui::{Color32, ColorImage};

use super::crisp::Crisp;

/// The Preferences row keys (Appearance).
pub(crate) const STRIPES_ROW: &str = "appearance.stripes";
pub(crate) const EDGES_ROW: &str = "appearance.edges";
pub(crate) const SNAP_ROW: &str = "appearance.snap_lines";
pub(crate) const BOLD_ROW: &str = "appearance.bold_text";
pub(crate) const HINT_ROW: &str = "appearance.hint_text";
pub(crate) const BITMAP_ROW: &str = "appearance.bitmap_text";
pub(crate) const CONTRAST_ROW: &str = "appearance.text_contrast";
pub(crate) const LINE_CONTRAST_ROW: &str = "appearance.line_contrast";

/// The most device pixels per point a picture is drawn for the stripes at (216 dpi): a 10 pt glyph is then 30 pixels
/// tall, its stems several pixels wide.
pub(crate) const STRIPES_UP_TO: f32 = 3.0;

fn text(ja: &'static str, en: &'static str) -> &'static str {
    if crate::i18n::current().code() == "ja" { ja } else { en }
}

/// The order of the panel's colour stripes, left to right; or none.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Stripes {
    Off,
    /// Most panels, and what a fresh install starts with.
    #[default]
    Rgb,
    Bgr,
}

impl Stripes {
    pub(crate) const ALL: [Self; 3] = [Self::Off, Self::Rgb, Self::Bgr];

    pub(crate) fn id(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Rgb => "rgb",
            Self::Bgr => "bgr",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Off => text("オフ", "Off"),
            Self::Rgb => text("オン（RGB の液晶・一般的）", "On (RGB panel, most screens)"),
            Self::Bgr => text("オン（BGR の液晶）", "On (BGR panel)"),
        }
    }

    /// The render tag bits for a picture `scale` device pixels per point, shown turned `rotation` degrees clockwise;
    /// none when off or when the picture is drawn too finely to gain.
    pub(crate) fn tag(self, rotation: u16, scale: f32) -> u64 {
        let fine = scale > 0.0 && scale <= STRIPES_UP_TO;
        if self == Self::Off || !fine {
            return 0;
        }
        // The renderer draws the page unturned and the picture is turned after, so the stripes, which lie across the
        // screen's width, lie across the unturned page's height when it is shown a quarter turn round; and a turn
        // that runs the screen's x against the page's coordinates reverses their order.
        let (vertical, against) = match rotation % 360 {
            90 => (true, true),
            180 => (false, true),
            270 => (true, false),
            _ => (false, false),
        };
        let reversed = against != (self == Self::Bgr);
        let mut tag = pdfcraft_render::LCD_TAG;
        if vertical {
            tag |= pdfcraft_render::LCD_VERTICAL_TAG;
        }
        if reversed {
            tag |= pdfcraft_render::LCD_REVERSED_TAG;
        }
        tag
    }
}

/// How strongly edges are steepened.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Edges {
    Off,
    /// What a fresh install starts with.
    #[default]
    Light,
    Medium,
    Strong,
}

impl Edges {
    pub(crate) const ALL: [Self; 4] = [Self::Off, Self::Light, Self::Medium, Self::Strong];

    pub(crate) fn id(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Light => "light",
            Self::Medium => "medium",
            Self::Strong => "strong",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Off => text("オフ", "Off"),
            Self::Light => text("弱", "Light"),
            Self::Medium => text("中", "Medium"),
            Self::Strong => text("強", "Strong"),
        }
    }

    /// How much of the difference from the blurred lightness is added, in 256ths.
    fn amount(self) -> i32 {
        match self {
            Self::Off => 0,
            Self::Light => 100,
            Self::Medium => 200,
            Self::Strong => 350,
        }
    }
}

/// How much darker the grey edges of small text (文字を濃く) or of thin lines (細い線を濃く) are drawn: their shape
/// stays as it is, thin strokes get a dark core.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Contrast {
    Off,
    Light,
    /// What a fresh install starts with.
    #[default]
    Medium,
    Strong,
}

impl Contrast {
    pub(crate) const ALL: [Self; 4] = [Self::Off, Self::Light, Self::Medium, Self::Strong];

    pub(crate) fn id(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Light => "light",
            Self::Medium => "medium",
            Self::Strong => "strong",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Off => text("オフ", "Off"),
            Self::Light => text("弱", "Light"),
            Self::Medium => text("中", "Medium"),
            Self::Strong => text("強", "Strong"),
        }
    }

    /// The render tag bits asking for this level, at `shift` (`TEXT_CONTRAST_SHIFT` or `LINE_CONTRAST_SHIFT`).
    fn tag(self, shift: u32) -> u64 {
        let level: u64 = match self {
            Self::Off => 0,
            Self::Light => 1,
            Self::Medium => 2,
            Self::Strong => 3,
        };
        level << shift
    }
}

/// Everything that changes how the screen pictures look.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Look {
    pub crisp: Crisp,
    pub stripes: Stripes,
    pub edges: Edges,
    /// Thin strokes across or down the screen snapped to whole pixels (docs/my-fork/drawing-display.md).
    pub snap: bool,
    /// Small text drawn a little bolder.
    pub bold: bool,
    /// Text fitted to the screen's pixels (docs/my-fork/drawing-display.md).
    pub hint: bool,
    /// With `hint`: fitted both ways, the strokes down small letters on whole pixels too.
    pub hint_both: bool,
    /// Small text drawn from its font's own pixel glyphs where it has them (docs/my-fork/drawing-display.md).
    pub bitmaps: bool,
    /// The edges of small text, and of letters drawn as lines, drawn darker (docs/my-fork/drawing-display.md).
    pub contrast: Contrast,
    /// The edges of other thin lines drawn darker; off on a fresh install, so a drawing's thin lines stay lighter
    /// than its thick ones.
    pub lines: Contrast,
}

/// A fresh install's look.
impl Default for Look {
    fn default() -> Self {
        Self {
            crisp: Crisp::default(),
            stripes: Stripes::default(),
            edges: Edges::default(),
            snap: true,
            // Darker edges (`contrast`) keep small text solid without filling in the strokes of dense kanji.
            bold: false,
            hint: true,
            hint_both: false,
            bitmaps: true,
            contrast: Contrast::default(),
            lines: Contrast::Off,
        }
    }
}

impl Look {
    /// The pictures as the renderer draws them.
    pub(crate) const PLAIN: Self = Self {
        crisp: Crisp::Off,
        stripes: Stripes::Off,
        edges: Edges::Off,
        snap: false,
        bold: false,
        hint: false,
        hint_both: false,
        bitmaps: false,
        contrast: Contrast::Off,
        lines: Contrast::Off,
    };

    /// The render tag bits for a picture `scale` device pixels per point, shown turned `rotation` degrees clockwise.
    pub(crate) fn tag(self, rotation: u16, scale: f32) -> u64 {
        let mut tag = self.stripes.tag(rotation, scale);
        if self.snap {
            tag |= pdfcraft_render::SNAP_STROKES_TAG;
        }
        if self.bold {
            tag |= pdfcraft_render::BOLD_TEXT_TAG;
        }
        if self.hint {
            tag |= pdfcraft_render::HINT_TEXT_TAG;
            if self.hint_both {
                tag |= pdfcraft_render::HINT_BOTH_AXES_TAG;
            }
        }
        if self.bitmaps {
            tag |= pdfcraft_render::BITMAP_TEXT_TAG;
        }
        tag | self.contrast.tag(pdfcraft_render::TEXT_CONTRAST_SHIFT) | self.lines.tag(pdfcraft_render::LINE_CONTRAST_SHIFT)
    }

    /// This look without the stripes, for pictures shown scaled (thumbnails, the page grid).
    #[must_use]
    pub(crate) fn without_stripes(self) -> Self {
        Self { stripes: Stripes::Off, ..self }
    }
}

/// The choices of 文字を画素に合わせる: their ids and their labels in Japanese and English.
const HINTS: [(&str, &str, &str); 3] = [("off", "オフ", "Off"), ("heights", "高さだけ", "Heights only"), ("both", "縦横とも", "Both ways")];

/// Which of [`HINTS`] `look` has.
fn hint_id(look: Look) -> &'static str {
    match (look.hint, look.hint_both) {
        (false, _) => "off",
        (true, false) => "heights",
        (true, true) => "both",
    }
}

/// The Preferences rows for the stripes, the edges, snapping, bold text, fitted text, pixel text, darker text and
/// darker lines (Appearance); not shown on the web.
pub(crate) fn pref_rows(look: Look) -> [RowSpec<'static>; 8] {
    let stripes: Vec<Entry<&'static str>> = Stripes::ALL.into_iter().map(|s| Entry::new(s.id(), s.label().to_string())).collect();
    let edges: Vec<Entry<&'static str>> = Edges::ALL.into_iter().map(|e| Entry::new(e.id(), e.label().to_string())).collect();
    let contrast: Vec<Entry<&'static str>> = Contrast::ALL.into_iter().map(|c| Entry::new(c.id(), c.label().to_string())).collect();
    let lines: Vec<Entry<&'static str>> = Contrast::ALL.into_iter().map(|c| Entry::new(c.id(), c.label().to_string())).collect();
    let fits: Vec<Entry<&'static str>> = HINTS.into_iter().map(|(id, ja, en)| Entry::new(id, text(ja, en).to_string())).collect();
    [
        RowSpec::new(STRIPES_ROW, text("サブピクセル表示（液晶向け）", "Subpixel display (LCD)"), RowKind::choice(look.stripes.id(), stripes))
            .help(text(
                "液晶の赤・緑・青の並びを使って、文字や線の縁を画素の3分の1の細かさで表示します。文字の縁にわずかな色が付くことがあります。縦置きの画面などで見にくいときはオフにしてください。拡大率が高いときは使いません。",
                "Uses the red, green and blue stripes of an LCD to place text and line edges a third of a pixel apart. Edges may show faint colour. Turn it off if it looks wrong, for example on a rotated screen. Not used at high zoom.",
            ))
            .visible(cfg!(not(target_arch = "wasm32"))),
        RowSpec::new(EDGES_ROW, text("輪郭を強調", "Sharpen edges"), RowKind::choice(look.edges.id(), edges))
            .help(text(
                "文字や線の輪郭の明暗の差を強めます。強くすると縁に白いふちが出ることがあります。",
                "Strengthens the contrast at text and line edges. Strong settings can show a light rim along edges.",
            ))
            .visible(cfg!(not(target_arch = "wasm32"))),
        RowSpec::new(SNAP_ROW, text("細い線を画素にそろえる（図面向け）", "Snap thin lines to pixels (drawings)"), RowKind::Bool(look.snap))
            .help(text(
                "横・縦の細い線を画素の位置にそろえ、2画素にまたがった薄い線ではなく、1画素のはっきりした線で表示します。斜めの線や曲線の形は変わりません。",
                "Places thin horizontal and vertical lines on whole pixels, so they show as one solid pixel instead of two faint ones. Slanted and curved lines keep their shape.",
            ))
            .visible(cfg!(not(target_arch = "wasm32"))),
        RowSpec::new(BOLD_ROW, text("小さい文字を少し太く", "Slightly bolder small text"), RowKind::Bool(look.bold))
            .help(text(
                "小さい文字の輪郭をわずかに太らせて、かすれを減らします。大きい文字は変わりません。",
                "Thickens the outline of small text slightly so it looks less faint. Large text doesn't change.",
            ))
            .visible(cfg!(not(target_arch = "wasm32"))),
        RowSpec::new(HINT_ROW, text("文字を画素に合わせる（ヒンティング）", "Fit text to pixels (hinting)"), RowKind::choice(hint_id(look), fits))
            .help(text(
                "「高さだけ」は、文字の横線や上下の端を画素の位置に合わせます。字の形はほとんど変わりません。「縦横とも」は、縦の線も画素に合わせるので、小さい字の線が1画素の黒にまとまり、細くくっきり見えます。字の形は少し変わります。どちらも字の並びは変わりません。PDFに埋め込まれた TrueType・OpenType の文字だけが対象です。",
                "Heights only places the horizontal strokes and the top and bottom of letters on whole pixels; letter shapes barely change. Both ways also places the vertical strokes on pixels, so small letters come out thin and solid, with slightly changed shapes. Spacing doesn't change. Applies to TrueType and OpenType text.",
            ))
            .visible(cfg!(not(target_arch = "wasm32"))),
        RowSpec::new(
            BITMAP_ROW,
            text("小さい文字をフォントのドット文字で表示", "Show small text with the font's pixel glyphs"),
            RowKind::Bool(look.bitmaps),
        )
        .help(text(
            "ＭＳ ゴシックなど、小さい大きさ用に1画素ずつ作った文字（埋め込みビットマップ）を持つフォントでは、その文字で表示します。Windows と同じように、小さい漢字が黒い1画素の線でくっきり見えます。画面での大きさがドット文字の大きさと少し違うときは、字がわずかに大きく、または小さく見えます。",
            "For fonts with glyphs drawn pixel by pixel for small sizes (embedded bitmaps), such as the Japanese fonts of Windows, shows small text with them: small characters come out in solid one-pixel strokes, as on Windows. Text may look slightly larger or smaller when its size on screen differs a little from the pixel glyphs'.",
        ))
        .visible(cfg!(not(target_arch = "wasm32"))),
        RowSpec::new(CONTRAST_ROW, text("文字を濃く（コントラスト）", "Darker text (contrast)"), RowKind::choice(look.contrast.id(), contrast))
            .help(text(
                "小さい文字の縁の灰色を濃くして、芯が黒く見えるようにします。形は太らないので、画数の多い漢字もつぶれません。図面の、線で描いた文字や小さな記号には半分の強さで効きます。",
                "Darkens the grey edges of small text so thin strokes get a dark core. Letters don't grow, so dense characters don't fill in. Letters and small symbols drawn as lines in drawings get half of it.",
            ))
            .visible(cfg!(not(target_arch = "wasm32"))),
        RowSpec::new(LINE_CONTRAST_ROW, text("細い線を濃く", "Darker thin lines"), RowKind::choice(look.lines.id(), lines))
            .help(text(
                "細い線の芯を濃くし、両側のにじみを薄くします。斜めの線や円がくっきりしますが、図面の細い線と太い線の差は小さくなります。",
                "Darkens the core of thin lines and fades the faint edge beside them. Slanted lines and circles look crisper, but a drawing's thin and thick lines look more alike.",
            ))
            .visible(cfg!(not(target_arch = "wasm32"))),
    ]
}

/// Applies choice `id` made on row `key` (one of this module's rows) to `look`.
pub(crate) fn choose(look: &mut Look, key: &str, id: &str) {
    match key {
        HINT_ROW => match id {
            "off" => (look.hint, look.hint_both) = (false, false),
            "heights" => (look.hint, look.hint_both) = (true, false),
            "both" => (look.hint, look.hint_both) = (true, true),
            _ => {}
        },
        STRIPES_ROW => look.stripes = Stripes::ALL.into_iter().find(|s| s.id() == id).unwrap_or(look.stripes),
        EDGES_ROW => look.edges = Edges::ALL.into_iter().find(|e| e.id() == id).unwrap_or(look.edges),
        CONTRAST_ROW => look.contrast = Contrast::ALL.into_iter().find(|c| c.id() == id).unwrap_or(look.contrast),
        LINE_CONTRAST_ROW => look.lines = Contrast::ALL.into_iter().find(|c| c.id() == id).unwrap_or(look.lines),
        _ => {}
    }
}

/// Steepens the edges in `image` (premultiplied RGBA) by `edges`: each pixel's lightness moves away from its
/// neighbourhood's (a 3 × 3 blur) by the strength's amount, the same for red, green and blue, so colours are not
/// strengthened. Transparent pixels and the alpha never change; no channel goes past the alpha.
pub(crate) fn sharpen_edges(image: &mut ColorImage, edges: Edges) {
    let amount = edges.amount();
    let [w, h] = image.size;
    if amount == 0 || w < 3 || h < 3 {
        return;
    }
    let light: Vec<i32> = image.pixels.iter().map(|c| lightness(*c)).collect();
    let blurred = blur(&light, w, h);
    for ((px, l), b) in image.pixels.iter_mut().zip(&light).zip(&blurred) {
        let [r, g, bl, a] = px.to_array();
        if a == 0 {
            continue;
        }
        let shift = (l - b) * amount / 256;
        if shift == 0 {
            continue;
        }
        let moved = |v: u8| u8::try_from((i32::from(v) + shift).clamp(0, i32::from(a))).unwrap_or(a);
        *px = Color32::from_rgba_premultiplied(moved(r), moved(g), moved(bl), a);
    }
}

/// A pixel's lightness, 0 to 255 (the display-gamma weights the print preview's grey uses).
fn lightness(c: Color32) -> i32 {
    (i32::from(c.r()) * 77 + i32::from(c.g()) * 150 + i32::from(c.b()) * 29 + 128) >> 8
}

/// `values` (`w` × `h`) blurred by 1-2-1 across and down; the edge pixels repeat outward.
fn blur(values: &[i32], w: usize, h: usize) -> Vec<i32> {
    let at = |v: &[i32], x: usize, y: usize| v.get(y * w + x).copied().unwrap_or(0);
    let mut across = vec![0; values.len()];
    for y in 0..h {
        for x in 0..w {
            let (left, right) = (x.saturating_sub(1), (x + 1).min(w - 1));
            if let Some(slot) = across.get_mut(y * w + x) {
                *slot = at(values, left, y) + 2 * at(values, x, y) + at(values, right, y);
            }
        }
    }
    let mut out = vec![0; values.len()];
    for y in 0..h {
        let (up, down) = (y.saturating_sub(1), (y + 1).min(h - 1));
        for x in 0..w {
            if let Some(slot) = out.get_mut(y * w + x) {
                *slot = (at(&across, x, up) + 2 * at(&across, x, y) + at(&across, x, down) + 8) / 16;
            }
        }
    }
    out
}

#[cfg(test)]
#[path = "sharper_tests.rs"]
mod tests;
