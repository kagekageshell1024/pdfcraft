//! PdfCraft JA: the colour and size of selected text, in the left panel. Format text covers a paragraph open for typing
//! and one added text; these cover the texts selected by their frames in Edit a PDF, several at once, and the comment
//! text boxes (callouts and typewriter text too), whatever tool the panel shows.

use craft::behavior::Mixed;
use craft::ui::contract::{Bind, Show as _, ShowContainer as _};
use craft::ui::display::{Shade, Text};
use craft::ui::form::Field;
use craft::ui::runtime::env::UnitKind;
use craft::ui::sections::Section;
use craft::ui::text::NumberField;
use pdfcraft_engine::{Edit, Rgb};

use super::PdfCraftApp;
use crate::QuickTool;
use crate::colour_picker::PickerHost;
use crate::comments::colours::{PalettePick, RecentColours, same_colour, to_rgb};
use crate::comments::palette;

/// The sizes a text in the page takes, in points; a comment's stop at the 400 Comment Properties allows.
const PAGE_SIZES: std::ops::RangeInclusive<f64> = 1.0..=500.0;
const COMMENT_SIZES: std::ops::RangeInclusive<f64> = 1.0..=400.0;

fn label(ja: &'static str, en: &'static str) -> &'static str {
    if crate::i18n::current().code() == "ja" { ja } else { en }
}

/// What the rows reported this pass.
#[derive(Default)]
struct Picked {
    colour: PalettePick,
    /// A size typed or stepped to, once it is final: one step to undo.
    size: Option<f64>,
}

/// The value every text has, if they agree.
fn shared<T: Copy + PartialEq>(values: impl Iterator<Item = T> + Clone) -> Option<T> {
    values.clone().next().filter(|first| values.clone().all(|v| v == *first))
}

/// The colour and size rows for texts of these `looks`; the palette's other colours are asked for as `key`.
fn rows(ui: &mut egui::Ui, key: &str, looks: &[(Rgb, f64)], sizes: std::ops::RangeInclusive<f64>, recent: &RecentColours) -> Picked {
    let shown = Section::fixed(label("プロパティ", "Properties").to_string()).show(ui, |ui, _| {
        let title = label("文字の色", "Text colour");
        Text::new(title.to_string()).shade(Shade::Muted).show(ui);
        let now = shared(looks.iter().map(|l| l.0));
        let mut colour = palette(ui, title, now, key, recent);
        // A click picks its swatch twice, on the press and on the release: the second is the colour the texts have by then,
        // and would be a second step to undo.
        colour.picked = colour.picked.filter(|c| now.is_none_or(|now| !same_colour(&now, c)));
        let title = label("文字サイズ", "Font size");
        let now = shared(looks.iter().map(|l| l.1));
        let field = Field::new(title.to_string()).show(ui, |ui, _| {
            // The page's value in, the final one out: a value written each pass would undo the typing.
            let value = now.map_or(Mixed::Mixed, |size| Mixed::Same(Some(size)));
            NumberField::new(title.to_string(), Bind::given(value)).unit_kind(UnitKind::Points).range(sizes.clone()).show(ui).edit
        });
        let typed = field.inner.as_ref().and_then(|edit| edit.events.committed()).copied().flatten();
        let size = typed.map(|v| v.clamp(*sizes.start(), *sizes.end())).filter(|v| now.is_none_or(|now| (now - v).abs() > 0.005));
        Picked { colour, size }
    });
    shown.inner.unwrap_or_default()
}

/// The rows for the texts selected by their frames on the active document's page, applied to all of them. Shows nothing
/// with no text among the selected objects. Whether it showed.
pub(super) fn section(app: &mut PdfCraftApp, ui: &mut egui::Ui) -> bool {
    let Some((view, id)) = app.active_ids() else { return false };
    let shown = app.session.get(id).zip(app.views.get(view)).and_then(|(doc, v)| v.session.objects.text_looks(&v.session, doc));
    let Some(looks) = shown else { return false };
    let picked = rows(ui, "edit.selected-text-colour", &looks, PAGE_SIZES, &app.recent_colours);
    if let Some(request) = picked.colour.request {
        // The document that asked: another may be in front when the picker answers.
        app.open_colour_picker(PickerHost::App, request, move |app, ctx, color| {
            if app.active_ids() == Some((view, id)) {
                restyle(app, ctx, view, Some(to_rgb(color)), None);
            }
        });
    }
    if picked.colour.picked.is_some() || picked.size.is_some() {
        restyle(app, ui.ctx(), view, picked.colour.picked, picked.size);
    }
    true
}

fn restyle(app: &mut PdfCraftApp, ctx: &egui::Context, view: usize, color: Option<Rgb>, size: Option<f64>) {
    if let Some(edit) = app.views.get_mut(view).and_then(|v| v.session.objects.restyle(color, size)) {
        app.apply_edit(ctx, edit);
    }
}

/// The selected comments with text of their own that can change, by page and place, with their colour and size.
fn text_boxes(app: &PdfCraftApp) -> Vec<((usize, usize), (Rgb, f64))> {
    // Edit a PDF selects no comments, and Fill & Sign's bar has these controls for its own text.
    if matches!(app.quick_tool, QuickTool::EditText | QuickTool::AddText | QuickTool::Fill(_)) {
        return Vec::new();
    }
    let Some((view, id)) = app.active_ids() else { return Vec::new() };
    let Some((doc, view)) = app.session.get(id).zip(app.views.get(view)) else { return Vec::new() };
    if !doc.allows_annotation() {
        return Vec::new();
    }
    let look = |key: (usize, usize)| {
        let p = doc.comment_props(key.0, key.1).filter(|p| p.restylable && !p.locked)?;
        Some((key, (p.color.unwrap_or_default(), p.font_size?)))
    };
    view.session.comments.selection().into_iter().filter_map(look).collect()
}

/// The rows for the selected comment text boxes, applied to all of them as one step.
pub(super) fn comment_section(app: &mut PdfCraftApp, ui: &mut egui::Ui) {
    let boxes = text_boxes(app);
    if boxes.is_empty() {
        return;
    }
    let looks: Vec<_> = boxes.iter().map(|b| b.1).collect();
    let picked = rows(ui, "comment.selected-text-colour", &looks, COMMENT_SIZES, &app.recent_colours);
    if let Some(request) = picked.colour.request {
        let asked = app.active_ids();
        app.open_colour_picker(PickerHost::App, request, move |app, ctx, color| {
            if app.active_ids() == asked {
                restyle_boxes(app, ctx, Some(to_rgb(color)), None);
            }
        });
    }
    if picked.colour.picked.is_some() || picked.size.is_some() {
        restyle_boxes(app, ui.ctx(), picked.colour.picked, picked.size);
    }
}

fn restyle_boxes(app: &mut PdfCraftApp, ctx: &egui::Context, color: Option<Rgb>, size: Option<f64>) {
    let mut edits = Vec::new();
    for ((page, index), _) in text_boxes(app) {
        if color.is_some() {
            edits.push(Edit::StyleAnnotation { page, index, color, opacity: None, width: None, endings: None });
        }
        if let Some(size) = size {
            edits.push(Edit::FontSizeAnnotation { page, index, size });
        }
    }
    match edits.len() {
        0 => {}
        1 => {
            app.apply_edit(ctx, edits.remove(0));
        }
        _ => {
            // A batch drops the selection, since it can renumber comments; these edits don't, and the next one is for the
            // same boxes.
            let view = app.active;
            let keys = view.and_then(|i| app.views.get(i)).map(|v| v.session.comments.selection()).unwrap_or_default();
            if app.apply_edit(ctx, Edit::Batch { label: "Change comment properties".into(), edits })
                && let Some(view) = view.and_then(|i| app.views.get_mut(i))
            {
                view.session.comments.select_keys(&keys);
            }
        }
    }
}
