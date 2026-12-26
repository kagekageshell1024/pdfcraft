//! PdfCraft JA: the colour of whole texts selected together in Edit a PDF ([`Edit::RecolourText`]), as one step.

use pdfcraft_edit::EditError as Refused;

use crate::{AddedContent, BlockKey, BlockStyle, Edit, EditError, ObjectKind, ObjectTarget};

/// Paints the texts among `objects`, numbered by one inventory of `page`, in RGB `color`, each by its own edit (`run`).
/// A rewrite can regroup the paragraphs beside it, so each is found again by its text and box. One no longer there on
/// its own has joined a neighbour, which only a paragraph of the same colour does: it has the colour already.
pub(crate) fn recolour(
    doc: &mut pdfcraft_cos::Document,
    page: usize,
    objects: &[ObjectTarget],
    color: [f64; 3],
    mut run: impl FnMut(&mut pdfcraft_cos::Document, &Edit) -> Result<(), EditError>,
) -> Result<(), EditError> {
    let gone = || EditError::Edit(Refused::Invalid("a selected text no longer exists; select the objects again".into()));
    let of = |kind: ObjectKind| objects.iter().filter(move |t| t.kind == kind).map(|t| t.index);
    let paragraphs = pdfcraft_edit::text_blocks(doc, page)?;
    for index in of(ObjectKind::Text) {
        let key = paragraphs.get(index).map(BlockKey::of).ok_or_else(gone)?;
        let now = pdfcraft_edit::text_blocks(doc, page)?;
        let Some((block, paragraph)) = key.find(&now, index).and_then(|i| now.get(i).map(|b| (i, b))) else { continue };
        let style = BlockStyle { color: Some(color), ..BlockStyle::default() };
        run(doc, &Edit::EditTextBlock { page, block, text: paragraph.editor_text.clone(), style })?;
    }
    let added: Vec<_> = pdfcraft_edit::list_added(doc).into_iter().filter(|a| a.page == page).collect();
    for index in of(ObjectKind::Added) {
        // An added picture has no text to paint.
        let AddedContent::Text(text) = &added.get(index).ok_or_else(gone)?.content else { continue };
        let mut text = text.clone();
        text.set_color(color);
        run(doc, &Edit::UpdateContent { page, index, content: AddedContent::Text(text) })?;
    }
    Ok(())
}
