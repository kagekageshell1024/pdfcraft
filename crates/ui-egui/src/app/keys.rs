use super::{LeftPanel, Mode, PdfCraftApp, QuickTool, RightPanel, object_ui, prepare};

impl PdfCraftApp {
    /// The keys the app reads itself, after the runtime has fired the catalog's commands (V and H
    /// are the chords of `view.select_tool` and `view.hand_tool`; the held Space is the tool host's
    /// momentary Hand) and the tool host has taken its tools' keys.
    pub(super) fn shortcuts(&mut self, ctx: &egui::Context) {
        // Dialogs and prompts are modal: nothing runs underneath them (⌘W closed the file behind
        // Preferences, #870).
        if self.modal_open() || self.prompts.full_screen.is_some() {
            return;
        }
        // The window's Escape: the one no component took this pass (a dialog, a menu, a field, the
        // canvas's tool and sessions all take theirs first). Escape moves nothing, so the
        // direction does not matter.
        let cancel = craft::ui::runtime::keys::with_window_intents(ctx, false, |window| window.take_exact(&craft::behavior::Intent::Cancel));
        if cancel {
            self.escape(ctx);
        }
    }

    /// The app's one Escape arm, run once after the tool host has taken Escape: it closes Find,
    /// or else leaves full screen. Esc closes one thing at a time (#5302): the camera, a field, a
    /// selection and an open menu took theirs before this arm, so full screen stays while any of
    /// them is open. With Preferences ▸ Esc leaves full screen off, only ⌘L / Ctrl+L leaves it. A
    /// Combine file shown large keeps Escape for itself.
    fn escape(&mut self, ctx: &egui::Context) {
        if let Some(view) = self.active.and_then(|i| self.views.get_mut(i))
            && view.escape_closes_find()
        {
            view.find = None;
        } else if self.escape_puts_the_tool_down(ctx) || self.escape_stops_a_job() {
            // PdfCraft JA: one thing per press here too, before full screen.
            ctx.request_repaint();
        } else if self.full_screen() && self.full_screen_escape_exits && self.combine_tab.preview.is_none() {
            self.set_full_screen(false);
        }
    }

    /// PdfCraft JA: the Escape nothing took puts the tool in use down, as choosing Select does; a comment still being
    /// drawn goes first. A tool takes its own Escape only while the page has the keyboard, so one pressed right after
    /// the tool's button was clicked came here and did nothing. Select and Hand stay. Add text goes back to Edit text
    /// inside Edit a PDF, and Edit text leaves Edit a PDF ([`Self::escape_leaves_edit`]). Not while a button is held:
    /// that Escape ended the drag, and the tool stays for the next.
    fn escape_puts_the_tool_down(&mut self, ctx: &egui::Context) -> bool {
        if ctx.input(|i| i.pointer.any_down()) {
            return false;
        }
        let edit_panel = self.left == LeftPanel::Tool("edit");
        match self.quick_tool {
            QuickTool::EditText => return self.escape_leaves_edit(ctx),
            QuickTool::Select if edit_panel => return self.escape_leaves_edit(ctx),
            QuickTool::Select | QuickTool::Hand => return false,
            _ => {}
        }
        let Some(view) = self.active.and_then(|i| self.views.get_mut(i)) else { return false };
        let comments = &mut view.session.comments.tool;
        if !comments.drawing().is_empty() {
            comments.cancel_drawing();
            return true;
        }
        view.session.measure.cancel();
        let back_to_edit = self.quick_tool == QuickTool::AddText && (edit_panel || self.mode == Mode::Edit);
        self.quick_tool = if back_to_edit { QuickTool::EditText } else { QuickTool::Select };
        true
    }

    /// PdfCraft JA: the Escape nothing took leaves Edit a PDF, the Edit tab and All tools ▸ Edit a PDF alike. A crop or
    /// a selection goes first, one per press, when the page didn't have the keyboard to let go of it itself; a
    /// paragraph still open is applied, as leaving for another tool does. Organize Pages keeps Escape for its pages.
    fn escape_leaves_edit(&mut self, ctx: &egui::Context) -> bool {
        let Some(view) = self.active.and_then(|i| self.views.get_mut(i)).filter(|view| !view.organize) else { return false };
        let session = &mut view.session;
        if session.image_selection.as_mut().is_some_and(|image| image.crop.take().is_some()) {
            return true;
        }
        if session.line_editor.is_none() {
            let objects = session.objects.count() > 0;
            session.objects.clear();
            let picture = session.image_selection.take().is_some();
            if crate::content_ui::deselect(session) || objects || picture {
                return true;
            }
        }
        if self.mode == Mode::Edit {
            self.enter_mode(ctx, Mode::AllTools);
        } else {
            self.put_down_edit_text(ctx);
        }
        if self.left == LeftPanel::Tool("edit") {
            self.left = LeftPanel::AllTools;
        }
        true
    }

    /// PdfCraft JA: the Escape nothing took stops a running job whose progress card offers Cancel, as that Cancel
    /// does: text recognition, scan clean-up, optimizing. One already asked to stop, and a recognition Edit started by
    /// itself (it shows no card), leave Escape to full screen. Whether a job was asked to stop.
    fn escape_stops_a_job(&mut self) -> bool {
        if self.ocr_batch.as_ref().is_some_and(|count| !count.cancelled()) {
            self.cancel_ocr_batch();
        } else if self.ocr_run.as_ref().is_some_and(|run| run.automatic.is_none() && !run.count.cancelled()) {
            self.cancel_ocr();
        } else if self.scan_clean_run.as_ref().is_some_and(|run| !run.progress.cancelled()) {
            self.cancel_scan_clean();
        } else if self.optimize_run.as_ref().is_some_and(|run| !run.progress.cancelled()) {
            self.cancel_optimize();
        } else {
            return false;
        }
        true
    }
}

impl PdfCraftApp {
    /// Select all (`edit.select_all`): the page grid's pages while the Pages panel has the
    /// keyboard, else the document's objects, fields or text for the tool in use. The runtime fires
    /// the command only when no modal or text field has the key.
    pub(crate) fn select_all(&mut self, i: usize, ctx: &egui::Context) {
        if self.views.get(i).is_none() {
            return;
        }
        let pages_owns_keyboard =
            self.right() == Some(RightPanel::Pages) && self.views[i].pages_focus_id.is_some_and(|id| ctx.memory(|m| m.has_focus(id)));
        let view = &self.views[i];
        // A paragraph or text box open for typing keeps ⌘A for its own text.
        let edit_objects = self.quick_tool == QuickTool::EditText && view.session.line_editor.is_none() && view.session.content.draft.is_none();
        if pages_owns_keyboard {
            self.views[i].select_all_pages();
        } else if let Some(doc) = self.session.get(view.id).filter(|d| edit_objects && d.allows_modification()) {
            object_ui::select_all(&mut self.views[i], doc);
        } else if self.is_preparing() {
            if let Some(doc) = self.session.get(self.views[i].id) {
                prepare::select_all(&mut self.views[i], &doc.form);
            }
        } else {
            self.views[i].select_all();
        }
    }
}
