//! PdfCraft JA: the colour and size of whole texts selected together in Edit a PDF ([`Edit::RestyleText`]), as one step.

use pdfcraft_edit::EditError as Refused;

use crate::{AddedContent, BlockKey, BlockStyle, Edit, EditError, ObjectKind, ObjectTarget};

/// Gives the texts among `objects`, numbered by one inventory of `page`, the RGB colour and the size in points of
/// `look`, each by its own edit (`run`). A rewrite can regroup the paragraphs beside it, so each is found again by its
/// text and box. One no longer there on its own has joined a neighbour, which only a paragraph of the same look does:
/// it has the look already.
pub(crate) fn restyle(
    doc: &mut pdfcraft_cos::Document,
    page: usize,
    objects: &[ObjectTarget],
    look: (Option<[f64; 3]>, Option<f64>),
    mut run: impl FnMut(&mut pdfcraft_cos::Document, &Edit) -> Result<(), EditError>,
) -> Result<(), EditError> {
    let (color, size) = look;
    let gone = || EditError::Edit(Refused::Invalid("a selected text no longer exists; select the objects again".into()));
    let of = |kind: ObjectKind| objects.iter().filter(move |t| t.kind == kind).map(|t| t.index);
    let paragraphs = pdfcraft_edit::text_blocks(doc, page)?;
    for index in of(ObjectKind::Text) {
        let key = paragraphs.get(index).map(BlockKey::of).ok_or_else(gone)?;
        let now = pdfcraft_edit::text_blocks(doc, page)?;
        let Some((block, paragraph)) = key.find(&now, index).and_then(|i| now.get(i).map(|b| (i, b))) else { continue };
        let style = BlockStyle { color, size, ..BlockStyle::default() };
        run(doc, &Edit::EditTextBlock { page, block, text: paragraph.editor_text.clone(), style })?;
    }
    let added: Vec<_> = pdfcraft_edit::list_added(doc).into_iter().filter(|a| a.page == page).collect();
    for index in of(ObjectKind::Added) {
        // An added picture has no text to restyle.
        let AddedContent::Text(text) = &added.get(index).ok_or_else(gone)?.content else { continue };
        let mut text = text.clone();
        if let Some(color) = color {
            text.set_color(color);
        }
        text.size = size.unwrap_or(text.size);
        run(doc, &Edit::UpdateContent { page, index, content: AddedContent::Text(text) })?;
    }
    Ok(())
}
