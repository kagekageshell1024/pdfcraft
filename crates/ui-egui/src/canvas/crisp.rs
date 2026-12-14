//! PdfCraft JA: 文字と線をくっきり表示 (docs/my-fork/crisp-display.md).
//!
//! The edges of glyphs and thin lines are drawn as light greys by the renderer's anti-aliasing, which reads as
//! blurred next to other viewers. The pictures the page view and the page thumbnails show are darkened with a gamma
//! curve on R, G and B (`out = 255 × (in / 255)^γ`): white and black stay, the greys between them get darker, so edges
//! tighten. Only what is shown on screen changes: the document, printing, print previews, snapshots and exported
//! images never pass through here.
//!
//! The strength is kept in `crisp-display.json` in the settings folder, beside PdfCraft's own settings rather than in
//! them, so upstream changes to the settings schema don't meet this fork's. The desktop app starts with the saved
//! strength (Medium when none is saved); tests and the web start with it off.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use craft::ui::contract::Entry;
use craft::ui::patterns::preferences::{RowKind, RowSpec};
use egui::{Color32, ColorImage};

use super::sharper::{Contrast, Edges, Look, Stripes};
use crate::PdfCraftApp;

/// The settings file, in the settings folder.
const SETTINGS_FILE: &str = "crisp-display.json";
/// The Preferences row key (Appearance).
pub(crate) const ROW: &str = "appearance.crisp";

/// Japanese in a Japanese interface, English otherwise (the catalog has no entries for this fork's
/// texts), as the tab menu's "Open in new window" does.
fn text(ja: &'static str, en: &'static str) -> &'static str {
    if crate::i18n::current().code() == "ja" { ja } else { en }
}

/// How strongly the screen pictures are darkened.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Crisp {
    /// The pictures as the renderer drew them.
    Off,
    Light,
    /// What a fresh install starts with.
    #[default]
    Medium,
    Strong,
}

impl Crisp {
    /// Every strength, in the order Preferences lists them.
    pub(crate) const ALL: [Self; 4] = [Self::Off, Self::Light, Self::Medium, Self::Strong];

    /// The curve's exponent.
    fn gamma(self) -> f64 {
        match self {
            Self::Off => 1.0,
            Self::Light => 1.3,
            Self::Medium => 1.6,
            Self::Strong => 2.0,
        }
    }

    /// The id Preferences and the settings file know it by.
    pub(crate) fn id(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Light => "light",
            Self::Medium => "medium",
            Self::Strong => "strong",
        }
    }

    pub(crate) fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|level| level.id() == id)
    }

    fn label(self) -> &'static str {
        match self {
            Self::Off => text("オフ", "Off"),
            Self::Light => text("弱", "Light"),
            Self::Medium => text("中", "Medium"),
            Self::Strong => text("強", "Strong"),
        }
    }

    /// The 256-step table for this strength, made once, the first time the strength is used; `None` when off.
    fn table(self) -> Option<&'static [u8; 256]> {
        static LIGHT: OnceLock<[u8; 256]> = OnceLock::new();
        static MEDIUM: OnceLock<[u8; 256]> = OnceLock::new();
        static STRONG: OnceLock<[u8; 256]> = OnceLock::new();
        let slot = match self {
            Self::Off => return None,
            Self::Light => &LIGHT,
            Self::Medium => &MEDIUM,
            Self::Strong => &STRONG,
        };
        Some(slot.get_or_init(|| curve(self.gamma())))
    }
}

/// `255 × (v / 255)^gamma` for every byte `v`.
fn curve(gamma: f64) -> [u8; 256] {
    let mut table = [0u8; 256];
    for (v, out) in (0u16..).zip(table.iter_mut()) {
        *out = (255.0 * (f64::from(v) / 255.0).powf(gamma)).round().clamp(0.0, 255.0) as u8;
    }
    table
}

/// Darkens `image` (premultiplied RGBA, as rendered) by `level`. Opaque pixels go through the table as they are;
/// a translucent pixel's colour is unmultiplied first and multiplied by its alpha again after, so it darkens like the
/// opaque colour it stands for; transparent pixels and the alpha itself never change.
pub(crate) fn sharpen(image: &mut ColorImage, level: Crisp) {
    let Some(table) = level.table() else { return };
    let at = |v: u8| table.get(usize::from(v)).copied().unwrap_or(v);
    for px in &mut image.pixels {
        let [r, g, b, a] = px.to_array();
        *px = match a {
            0 => continue,
            255 => Color32::from_rgba_premultiplied(at(r), at(g), at(b), 255),
            _ => {
                let alpha = u16::from(a);
                // A premultiplied channel is never above its alpha; one that is (a malformed picture) counts as full.
                let unmultiplied = |v: u8| u8::try_from((u16::from(v).min(alpha) * 255 + alpha / 2) / alpha).unwrap_or(u8::MAX);
                let multiplied = |v: u8| u8::try_from((u16::from(v) * alpha + 127) / 255).unwrap_or(a);
                let darken = |v: u8| multiplied(at(unmultiplied(v)));
                Color32::from_rgba_premultiplied(darken(r), darken(g), darken(b), a)
            }
        };
    }
}

impl CrispDisplay {
    /// How the page pictures look.
    pub(crate) fn look(&self) -> Look {
        Look {
            crisp: self.level,
            stripes: self.stripes,
            edges: self.edges,
            snap: self.snap,
            bold: self.bold,
            hint: self.hint,
            hint_both: self.hint_both,
            bitmaps: self.bitmaps,
            contrast: self.contrast,
            lines: self.lines,
        }
    }
}

/// The app's side: the strength, and where it is saved.
pub(crate) struct CrispDisplay {
    /// Off until the desktop app reads the saved strength, so tests and the web see the pictures as rendered.
    pub level: Crisp,
    /// サブピクセル表示 and 輪郭を強調 (`sharper`); off until the desktop app reads the saved choices, as `level`.
    pub stripes: Stripes,
    pub edges: Edges,
    /// 細い線を画素にそろえる and 小さい文字を少し太く; off until the desktop app reads the saved choices, as `level`.
    pub snap: bool,
    pub bold: bool,
    /// 文字を画素に合わせる (and whether both ways); off until the desktop app reads the saved choice, as `level`.
    pub hint: bool,
    pub hint_both: bool,
    /// 小さい文字をフォントのドット文字で表示; off until the desktop app reads the saved choice, as `level`.
    pub bitmaps: bool,
    /// 文字を濃く and 細い線を濃く; off until the desktop app reads the saved choices, as `level`.
    pub contrast: Contrast,
    pub lines: Contrast,
    /// Where the strength is saved; `None`: not saved (tests, the web).
    settings: Option<PathBuf>,
}

impl Default for CrispDisplay {
    fn default() -> Self {
        Self {
            level: Crisp::Off,
            stripes: Stripes::Off,
            edges: Edges::Off,
            snap: false,
            bold: false,
            hint: false,
            hint_both: false,
            bitmaps: false,
            contrast: Contrast::Off,
            lines: Contrast::Off,
            settings: None,
        }
    }
}

/// What the settings file holds.
#[derive(serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct Saved {
    level: Crisp,
    stripes: Stripes,
    edges: Edges,
    snap: bool,
    bold: bool,
    hint: bool,
    hint_both: bool,
    bitmaps: bool,
    contrast: Contrast,
    lines: Contrast,
}

/// A fresh install's choices; also what a file saved before a choice was added gives it.
impl Default for Saved {
    fn default() -> Self {
        let look = Look::default();
        Self {
            level: look.crisp,
            stripes: look.stripes,
            edges: look.edges,
            snap: look.snap,
            bold: look.bold,
            hint: look.hint,
            hint_both: look.hint_both,
            bitmaps: look.bitmaps,
            contrast: look.contrast,
            lines: look.lines,
        }
    }
}

/// Where the strength is kept: beside PdfCraft's own settings, in the settings folder.
#[cfg(not(target_arch = "wasm32"))]
fn settings_file() -> Option<PathBuf> {
    crate::settings::resolution().dir.clone().map(|dir| dir.join(SETTINGS_FILE))
}

#[cfg(target_arch = "wasm32")]
fn settings_file() -> Option<PathBuf> {
    // The web keeps no files, and its pictures stay as rendered.
    let _ = SETTINGS_FILE;
    None
}

/// What is saved at `path`; a fresh install's choices when nothing is saved or it can't be read. A file saved before
/// the stripes and edges were added gives them a fresh install's choices.
fn read_saved(path: &Path) -> Saved {
    fs::read(path).ok().and_then(|bytes| serde_json::from_slice::<Saved>(&bytes).ok()).unwrap_or_default()
}

/// The Preferences row for `level` (Appearance); not shown on the web.
pub(crate) fn pref_row(level: Crisp) -> RowSpec<'static> {
    let entries: Vec<Entry<&'static str>> = Crisp::ALL.into_iter().map(|l| Entry::new(l.id(), l.label().to_string())).collect();
    RowSpec::new(ROW, text("文字と線をくっきり表示", "Crisp text and lines"), RowKind::choice(level.id(), entries))
        .help(text(
            "画面に表示するページの文字や細い線の縁を濃くして、くっきり見せます。PDFの中身・印刷・スナップショットは変わりません。",
            "Darkens the light grey edges of text and thin lines on screen. The document, printing and snapshots don't change.",
        ))
        .visible(cfg!(not(target_arch = "wasm32")))
}

impl PdfCraftApp {
    /// The desktop app: show pages with the saved strength (Medium when none is saved) and save changes to it.
    pub fn load_crisp_display(&mut self) {
        let Some(path) = settings_file() else { return };
        let Saved { level, stripes, edges, snap, bold, hint, hint_both, bitmaps, contrast, lines } = read_saved(&path);
        self.crisp = CrispDisplay { level, stripes, edges, snap, bold, hint, hint_both, bitmaps, contrast, lines, settings: Some(path) };
    }

    /// Preferences: show pages with `look` and save it. Every page picture names its look in its revision, so the
    /// pages on screen are drawn again, the old pictures staying until the new ones arrive.
    pub(crate) fn set_screen_look(&mut self, look: Look) {
        if look == self.crisp.look() {
            return;
        }
        let display = &mut self.crisp;
        (display.level, display.stripes, display.edges, display.snap, display.bold) = (look.crisp, look.stripes, look.edges, look.snap, look.bold);
        (display.hint, display.hint_both, display.bitmaps) = (look.hint, look.hint_both, look.bitmaps);
        (display.contrast, display.lines) = (look.contrast, look.lines);
        self.save_look();
    }

    /// Saves the strength, the stripes and the edges, when the app has a settings file.
    fn save_look(&self) {
        let Some(path) = &self.crisp.settings else { return };
        let d = &self.crisp;
        let look = Saved {
            level: d.level,
            stripes: d.stripes,
            edges: d.edges,
            snap: d.snap,
            bold: d.bold,
            hint: d.hint,
            hint_both: d.hint_both,
            bitmaps: d.bitmaps,
            contrast: d.contrast,
            lines: d.lines,
        };
        let saved = path.parent().map_or(Ok(()), fs::create_dir_all).and_then(|()| {
            let json = serde_json::to_vec_pretty(&look).map_err(std::io::Error::other)?;
            fs::write(path, json)
        });
        if let Err(error) = saved {
            log::warn!("could not save the crisp display setting: {error}");
        }
    }
}

#[cfg(test)]
#[path = "crisp_tests.rs"]
mod tests;
