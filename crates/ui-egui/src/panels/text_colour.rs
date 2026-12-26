//! PdfCraft JA: the colour of the texts selected together in Edit a PDF, above the Edit panel's other sections. Format
//! text covers a paragraph open for typing and one added text; this one covers what is selected by its frame, and
//! several texts at once.

use craft::ui::contract::ShowContainer as _;
use craft::ui::sections::Section;

use super::PdfCraftApp;
use crate::comments::{colours::to_rgb, palette};

/// The palette for the texts selected on the active document's page, and its pick applied. Shows nothing with no text
/// among the selected objects. Whether it showed.
pub(super) fn section(app: &mut PdfCraftApp, ui: &mut egui::Ui) -> bool {
    let Some((view, id)) = app.active_ids() else { return false };
    let shown = app.session.get(id).zip(app.views.get(view)).and_then(|(doc, v)| v.session.objects.text_colours(&v.session, doc));
    let Some(colours) = shown else { return false };
    let current = colours.first().copied().filter(|first| colours.iter().all(|c| c == first));
    let title = if crate::i18n::current().code() == "ja" { "文字の色" } else { "Text colour" };
    let pick =
        Section::fixed(title.to_string()).show(ui, |ui, _| palette(ui, title, current, "edit.selected-text-colour", &app.recent_colours)).inner;
    let Some(pick) = pick else { return true };
    if let Some(request) = pick.request {
        // The document that asked: another may be in front when the picker answers.
        app.open_colour_picker(crate::colour_picker::PickerHost::App, request, move |app, ctx, color| {
            if app.active_ids() == Some((view, id)) {
                recolour(app, ctx, view, to_rgb(color));
            }
        });
    }
    if let Some(color) = pick.picked {
        recolour(app, ui.ctx(), view, color);
    }
    true
}

fn recolour(app: &mut PdfCraftApp, ctx: &egui::Context, view: usize, color: [f64; 3]) {
    if let Some(edit) = app.views.get_mut(view).and_then(|v| v.session.objects.recolour(color)) {
        app.apply_edit(ctx, edit);
    }
}
