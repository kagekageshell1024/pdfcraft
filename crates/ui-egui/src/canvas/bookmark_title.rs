//! PdfCraft JA: the name a bookmark made with text selected starts with.

use super::DocView;

/// The most characters taken from a selection: a name, not a paragraph.
const LONGEST: usize = 100;

impl DocView {
    /// The selected text as a bookmark's name. `None` with nothing selected, and after Select All of the document,
    /// which names nothing.
    pub(crate) fn bookmark_title(&self) -> Option<String> {
        if self.session.all_text {
            return None;
        }
        title_of(&self.selected_text()?)
    }
}

/// `text` on one line: each line's runs of spaces become one, and the lines are joined with a space, or with none
/// between two Japanese characters, where a wrapped line has no space. Cut short with an ellipsis past [`LONGEST`].
fn title_of(text: &str) -> Option<String> {
    let mut title = String::new();
    for line in text.lines() {
        let line = line.split([' ', '\t', '\u{a0}']).filter(|word| !word.is_empty()).collect::<Vec<_>>().join(" ");
        let line = line.trim();
        let (Some(before), Some(after)) = (title.chars().next_back(), line.chars().next()) else {
            title.push_str(line);
            continue;
        };
        if !(pdfcraft_fonts::japanese::is_japanese(before) && pdfcraft_fonts::japanese::is_japanese(after)) {
            title.push(' ');
        }
        title.push_str(line);
    }
    title.retain(|c| !c.is_control());
    if let Some((cut, _)) = title.char_indices().nth(LONGEST) {
        title.truncate(cut);
        title.push('…');
    }
    (!title.is_empty()).then_some(title)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_selection_becomes_one_line() {
        assert_eq!(title_of("  2.1\tLoad  cases \r\nand factors\n").as_deref(), Some("2.1 Load cases and factors"));
        assert_eq!(title_of("第2章　荷重の\n組合せ").as_deref(), Some("第2章　荷重の組合せ"), "a wrapped Japanese line has no space");
        assert_eq!(title_of(" \n\t\n"), None);
    }

    #[test]
    fn a_long_selection_is_cut_short() {
        let title = title_of(&"章".repeat(LONGEST * 2)).unwrap();
        assert!(title.ends_with('…'));
        assert!(title.chars().count() <= LONGEST + 1);
        let whole = "章".repeat(LONGEST);
        assert_eq!(title_of(&whole), Some(whole));
    }
}
