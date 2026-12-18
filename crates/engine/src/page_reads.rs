//! PdfCraft JA: what Edit a PDF asks of a page on every pass of the interface, read once and kept until the document
//! changes: the page's pictures and the fonts its text is typed in.
//!
//! Listing a page's pictures goes through all of its content. On a page that holds a drawing of a few megabytes that
//! took a third of a second, twice a pass, so the pointer and every typed character lagged behind.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use pdfcraft_edit::PageImage;
use pdfcraft_edit::text::TextEditorFont;

use crate::Document;

/// Pages kept at once of each kind; past this the kind starts over.
const MAX_PAGES: usize = 8;

/// What was read, by page, at the document generation `generation`.
#[derive(Default)]
struct Reads {
    generation: u64,
    images: HashMap<usize, Arc<Vec<PageImage>>>,
    fonts: HashMap<usize, Arc<Vec<TextEditorFont>>>,
}

#[derive(Default)]
pub(crate) struct PageReads(Mutex<Reads>);

impl PageReads {
    /// What `read` gives for `page`, from `kind` of the cache when the document is still at `generation`.
    fn kept<T>(&self, generation: u64, page: usize, kind: impl Fn(&mut Reads) -> &mut HashMap<usize, Arc<T>>, read: impl FnOnce() -> T) -> Arc<T> {
        // A poisoned cache is only a cache: read without it.
        if let Ok(mut reads) = self.0.lock() {
            if reads.generation != generation {
                *reads = Reads { generation, ..Reads::default() };
            }
            if let Some(found) = kind(&mut reads).get(&page) {
                return Arc::clone(found);
            }
        }
        // Read with the cache free: a page's content may take long, and another thread may ask meanwhile.
        let value = Arc::new(read());
        if let Ok(mut reads) = self.0.lock()
            && reads.generation == generation
        {
            let pages = kind(&mut reads);
            if pages.len() >= MAX_PAGES {
                pages.clear();
            }
            pages.insert(page, Arc::clone(&value));
        }
        value
    }
}

impl Document {
    /// [`Document::page_images`], shared: the same list until the document changes.
    pub fn page_images_kept(&self, page: usize) -> Arc<Vec<PageImage>> {
        self.page_reads.kept(
            self.generation,
            page,
            |reads| &mut reads.images,
            || self.editor.as_ref().and_then(|e| pdfcraft_edit::page_images(&e.cos, page).ok()).unwrap_or_default(),
        )
    }

    /// [`Document::text_editor_fonts`], shared: the same list, font programs included, until the document changes.
    pub fn text_editor_fonts_kept(&self, page: usize) -> Arc<Vec<TextEditorFont>> {
        self.page_reads.kept(
            self.generation,
            page,
            |reads| &mut reads.fonts,
            || self.editor.as_ref().and_then(|e| pdfcraft_edit::text::text_editor_fonts(&e.cos, page).ok()).unwrap_or_default(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::PageReads;
    use std::sync::Arc;

    /// A page is read once while the document stays as it is, and again after it changes.
    #[test]
    fn a_page_is_read_once_per_document_state() {
        let reads = PageReads::default();
        let mut times = 0;
        let mut ask = |generation: u64, page: usize| {
            reads.kept(
                generation,
                page,
                |r| &mut r.images,
                || {
                    times += 1;
                    Vec::new()
                },
            )
        };
        let first = ask(1, 0);
        assert!(Arc::ptr_eq(&first, &ask(1, 0)), "the same list while nothing changed");
        ask(1, 1);
        assert!(Arc::ptr_eq(&first, &ask(1, 0)), "another page does not put the first out");
        assert!(!Arc::ptr_eq(&first, &ask(2, 0)), "a changed document is read again");
        assert_eq!(times, 3);
    }
}
