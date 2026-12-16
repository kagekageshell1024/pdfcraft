//! PdfCraft JA: what the Bookmarks panel keeps of its list for a view between passes: the chosen bookmarks, the row to
//! bring into view after a move, and whether the name field is still in use.

use super::bookmarks::item_at;
use craft::behavior::Selection;
use craft::ui::contract::ShownRow;
use craft::ui::runtime::focus;
use pdfcraft_engine::DocId;
use pdfcraft_render::OutlineItem;
use std::collections::VecDeque;

type Path = Vec<usize>;

/// The passes the name field waits without the focus before it closes: a name typed into it is taken in the first ones.
const PASSES_AWAY: u8 = 3;

#[derive(Default)]
pub(crate) struct BookmarkList {
    selection: Selection<Path>,
    /// The titles of the chosen bookmarks. They are chosen by path: once another bookmark is at one of the paths (an
    /// undo, an edit elsewhere), the choice is over.
    titles: Vec<String>,
    /// How many times the list started over to close its name field.
    restarts: u32,
    /// The bookmark whose name field has had the focus, and the passes it has been without it since.
    named: Option<Path>,
    away: u8,
    /// The list had the focus when it started over.
    refocus: bool,
    /// The rows to bring into view, one a pass; the list's current row goes along.
    reveal: VecDeque<Path>,
}

impl BookmarkList {
    /// The id of the bookmark list of `doc`.
    pub(crate) fn id(&self, doc: DocId) -> egui::Id {
        egui::Id::unique(("bookmark-list", doc.0, self.restarts))
    }

    /// The chosen bookmarks among the listed ones. A search takes one at a time: the rows between its matches are hidden.
    pub(super) fn chosen(&self, outline: &[OutlineItem], listed: impl Fn(&Path) -> bool, searching: bool) -> Selection<Path> {
        let same = |(path, title): (&Path, &String)| item_at(outline, path).is_some_and(|item| item.title == *title);
        if (searching && self.selection.items.len() > 1) || !self.selection.items.iter().zip(&self.titles).all(same) {
            return Selection::default();
        }
        let mut chosen = self.selection.clone();
        chosen.items.retain(listed);
        chosen
    }

    /// Takes what a pass made of the choice it began with, `before`: kept as it was when nothing changed, with the rows
    /// not listed now.
    pub(super) fn chose(&mut self, outline: &[OutlineItem], before: &Selection<Path>, now: Selection<Path>) {
        if now != *before {
            self.choose(outline, now);
        }
    }

    fn choose(&mut self, outline: &[OutlineItem], selection: Selection<Path>) {
        let title = |path: &Path| item_at(outline, path).map(|item| item.title.clone()).unwrap_or_default();
        self.titles = selection.items.iter().map(title).collect();
        self.selection = selection;
    }

    /// Chooses the bookmark at `path` alone.
    pub(crate) fn choose_one(&mut self, outline: &[OutlineItem], path: Path) {
        self.choose(outline, Selection::single(path));
    }

    /// After the bookmarks at `from` moved to `paths`, or were deleted and left `paths`: these are the chosen ones, and
    /// the current row goes with them.
    pub(crate) fn follow(&mut self, outline: &[OutlineItem], from: &[Path], paths: Vec<Path>) {
        let lead = from.iter().position(|path| self.selection.lead.as_ref() == Some(path)).unwrap_or(0);
        let lead = paths.get(lead).or(paths.first()).cloned();
        self.reveal = lead.iter().cloned().collect();
        self.choose(outline, Selection::new(paths, lead.clone(), lead));
    }

    /// The bookmark at `path` is called `title` now.
    pub(crate) fn renamed(&mut self, path: &[usize], title: &str) {
        if let Some(at) = self.selection.items.iter().position(|chosen| chosen == path)
            && let Some(held) = self.titles.get_mut(at)
        {
            title.clone_into(held);
        }
    }

    /// The row this pass brings into view, and whether the list takes the focus.
    pub(super) fn arrive(&mut self) -> (Option<Path>, bool) {
        (self.reveal.pop_front(), std::mem::take(&mut self.refocus))
    }

    /// Closes the name field once the focus has left it. The list closes it itself for Enter, Escape and Tab, and when
    /// the focus leaves a name that was typed; a name left as it was kept the field open for good. The list has no call
    /// to end a rename, so it starts over under another id, at the rows it showed and with its focus.
    ///
    /// `named` is the bookmark whose name field shows, `shown` the rows in `view`. `busy` while something hangs from the
    /// list (its menu), which would close with it; a press waits too, as its release still belongs to the list.
    pub(super) fn close_left_name_field(
        &mut self,
        ctx: &egui::Context,
        doc: DocId,
        named: Option<Path>,
        (shown, view): (&[ShownRow<Path>], egui::Rect),
        busy: bool,
    ) {
        let Some(named) = named else {
            self.named = None;
            return;
        };
        let list = self.id(doc);
        let row = shown.iter().find(|row| row.key == named).map(|row| row.rect);
        let field = ctx.memory(|memory| memory.focused()).filter(|focused| *focused != list).and_then(|focused| ctx.read_response(focused));
        if field.zip(row).is_some_and(|(field, row)| row.contains(field.rect.center())) {
            (self.named, self.away) = (Some(named), 0);
            return;
        }
        if self.named.as_ref() != Some(&named) || busy || ctx.input(|input| input.pointer.any_down()) {
            return;
        }
        self.away += 1;
        ctx.request_repaint();
        if self.away < PASSES_AWAY {
            return;
        }
        let whole = |row: &&ShownRow<Path>| row.rect.top() >= view.top() - 0.5 && row.rect.bottom() <= view.bottom() + 0.5;
        // The list starts at its top: its last whole row brings it back to where it was.
        let last = shown.iter().filter(whole).max_by(|a, b| a.rect.top().total_cmp(&b.rect.top())).map(|row| row.key.clone());
        let lead = self.selection.lead.clone().filter(|lead| shown.iter().filter(whole).any(|row| row.key == *lead));
        self.reveal = last.into_iter().chain(lead).collect();
        self.refocus = focus::is_focused(ctx, list);
        self.named = None;
        self.restarts = self.restarts.wrapping_add(1);
    }
}
