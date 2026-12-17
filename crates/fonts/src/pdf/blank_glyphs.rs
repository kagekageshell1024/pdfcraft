//! PdfCraft JA: an embedded font subset that still lists characters whose outlines were taken out.
//!
//! Word and Acrobat may embed a few glyphs of a Japanese font and keep its whole character map. The editor then finds
//! the character typed in that font and draws its empty glyph: nothing. Taking those characters off the editor's copy
//! of the map lets the next font in line draw them.

use std::collections::BTreeMap;

use skrifa::{MetadataProvider as _, raw::TableProvider as _};

/// Whether `ch` is meant to show nothing, or stands for something only its own font knows.
fn shows_nothing(ch: u32) -> bool {
    char::from_u32(ch).is_none_or(|c| c.is_whitespace() || c.is_control())
        || matches!(ch, 0xAD | 0x34F | 0x61C | 0x115F | 0x1160 | 0x17B4 | 0x17B5 | 0x180B..=0x180F | 0x200B..=0x200F | 0x2028..=0x202E)
        || matches!(ch, 0x2060..=0x206F | 0x2800 | 0x3164 | 0xE000..=0xF8FF | 0xFE00..=0xFE0F | 0xFEFF | 0xFFA0 | 0xE0000..=0xE0FFF)
}

/// The characters of the TrueType program `bytes` with the glyphs that draw them, without those whose glyph is empty.
/// `None` when the map can stay as it is.
fn drawn(bytes: &[u8]) -> Option<BTreeMap<u32, u32>> {
    let face = skrifa::FontRef::from_index(bytes, 0).ok()?;
    let loca = face.loca(None).ok()?;
    let charmap = face.charmap();
    if charmap.is_symbol() {
        return None;
    }
    let outlined = |gid: u32| {
        let gid = usize::try_from(gid).ok()?;
        Some(loca.get_raw(gid.checked_add(1)?)? > loca.get_raw(gid)?)
    };
    let mut kept = BTreeMap::new();
    let mut blank = false;
    for (ch, gid) in charmap.mappings() {
        if shows_nothing(ch) || outlined(gid.to_u32()) == Some(true) {
            kept.insert(ch, gid.to_u32());
        } else {
            blank = true;
        }
    }
    (blank && !kept.is_empty()).then_some(kept)
}

/// The sfnt program `bytes` for showing text being typed: characters whose glyph draws nothing are off its character
/// map. Returned as it is when there are none, or when it is no TrueType program.
pub fn without_blank_characters(bytes: Vec<u8>) -> Vec<u8> {
    let Some(kept) = drawn(&bytes) else { return bytes };
    let mut adapted = bytes.clone();
    if super::append_editor_cmap(&mut adapted, &kept).is_some() { adapted } else { bytes }
}

#[cfg(test)]
#[path = "blank_glyphs_tests.rs"]
mod tests;
