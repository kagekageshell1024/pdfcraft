use super::*;

fn glyph(bytes: &[u8], ch: char) -> Option<u32> {
    skrifa::FontRef::from_index(bytes, 0).unwrap().charmap().map(ch).map(|g| g.to_u32())
}

/// Inter with every outline but those of `keep` taken out, as a subset that keeps the whole character map.
fn hollow(keep: &str) -> Vec<u8> {
    let mut bytes = crate::INTER_REGULAR.to_vec();
    let face = skrifa::FontRef::new(crate::INTER_REGULAR).unwrap();
    let glyphs = u32::from(face.maxp().unwrap().num_glyphs());
    let long = face.head().unwrap().index_to_loc_format() != 0;
    let loca = face.loca(None).unwrap();
    let kept: Vec<u32> = keep.chars().filter_map(|c| glyph(crate::INTER_REGULAR, c)).collect();
    // Each glyph's data moved to the front of the table in turn, so one taken out has no length.
    let glyf = face.table_data(skrifa::Tag::new(b"glyf")).unwrap().as_bytes().to_vec();
    let (mut table, mut data) = (Vec::new(), Vec::new());
    for gid in 0..=glyphs {
        let at = u32::try_from(data.len()).unwrap();
        if long {
            table.extend(at.to_be_bytes())
        } else {
            table.extend(u16::try_from(at / 2).unwrap().to_be_bytes())
        }
        if kept.contains(&gid) {
            let (a, b) = (loca.get_raw(gid as usize).unwrap() as usize, loca.get_raw(gid as usize + 1).unwrap() as usize);
            data.extend_from_slice(&glyf[a..b]);
            data.resize(data.len().next_multiple_of(4), 0);
        }
    }
    let records = usize::from(u16::from_be_bytes([bytes[4], bytes[5]]));
    for i in 0..records {
        let at = 12 + i * 16;
        let offset = u32::from_be_bytes(bytes[at + 8..at + 12].try_into().unwrap()) as usize;
        let new = match &bytes[at..at + 4] {
            b"loca" => &table,
            b"glyf" => &data,
            _ => continue,
        };
        bytes[offset..offset + new.len()].copy_from_slice(new);
    }
    bytes
}

/// Typed text took the empty glyph of a character the subset only lists, and showed nothing.
#[test]
fn characters_with_an_empty_glyph_leave_the_map() {
    let subset = hollow("ab");
    assert!(glyph(&subset, 'z').is_some(), "the subset lists a character it can't draw");
    let adapted = without_blank_characters(subset.clone());
    assert_eq!(glyph(&adapted, 'z'), None);
    for ch in ['a', 'b', ' '] {
        assert_eq!(glyph(&adapted, ch), glyph(&subset, ch), "{ch:?} keeps its glyph");
    }
}

#[test]
fn a_font_with_nothing_blank_stays_as_it_is() {
    let full = crate::INTER_REGULAR.to_vec();
    let adapted = without_blank_characters(full.clone());
    for ch in ['a', 'Z', 'é', 'Ж', ' '] {
        assert_eq!(glyph(&adapted, ch), glyph(&full, ch), "{ch:?}");
    }
    assert_eq!(without_blank_characters(b"no font".to_vec()), b"no font");
}
