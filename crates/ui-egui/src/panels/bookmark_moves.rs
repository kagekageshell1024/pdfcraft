//! PdfCraft JA: moving or deleting one or several bookmarks, with what is under them, as one undo step.
//!
//! The steps are played on a copy of the outline's shape in which every bookmark remembers the path it started at. Each
//! step becomes an edit of the outline as the steps before it left it, and the copy then tells where the bookmarks are
//! and which groups are open: both are kept by path, and a step changes the paths around it.

use super::bookmarks::MAX_DEPTH;
use craft::ui::list::OpenSet;
use pdfcraft_engine::Edit;
use pdfcraft_render::OutlineItem;

type Path = Vec<usize>;

/// How the chosen bookmarks move. They keep their order, and one that cannot move that way stays.
#[derive(Clone, Debug, PartialEq)]
pub enum BookmarkMove {
    /// Above the bookmark before it.
    Up,
    /// Below the bookmark after it.
    Down,
    /// Into the bookmark above it, as its last child.
    Indent,
    /// Out of its parent, to follow it.
    Outdent,
    /// Next to each other into `parent`, after `index` of the children that are not chosen. The path is the parent's
    /// before the move.
    To { parent: Vec<usize>, index: usize },
}

/// A move or a deletion worked out: the edit, and what the panel keeps by path as it is after it.
pub(crate) struct Moved {
    pub(crate) edit: Edit,
    /// The bookmarks chosen after it: where each moved one is, in the order they were given, or the one that takes the
    /// place of the deleted ones.
    pub(crate) paths: Vec<Path>,
    /// The open states that change: the groups keep theirs, and a bookmark others moved into opens, so they show.
    pub(crate) open: Vec<(Path, bool)>,
}

/// The move `by` of the bookmarks at `chosen`; `None` when it moves nothing.
pub(crate) fn moved(outline: &[OutlineItem], open: &OpenSet<Path>, chosen: &[Path], by: &BookmarkMove) -> Option<Moved> {
    let mut tree = played(outline, chosen, by)?;
    let edit = one_step("Move bookmark", std::mem::take(&mut tree.edits))?;
    let paths = chosen.iter().filter_map(|was| tree.place(was)).collect();
    Some(Moved { edit, paths, open: tree.opened(open) })
}

/// Whether [`moved`] would move anything.
pub(crate) fn can_move(outline: &[OutlineItem], chosen: &[Path], by: &BookmarkMove) -> bool {
    played(outline, chosen, by).is_some_and(|tree| !tree.edits.is_empty())
}

/// The deletion of the bookmarks at `chosen` with what is under them; `None` for none.
pub(crate) fn deleted(outline: &[OutlineItem], open: &OpenSet<Path>, chosen: &[Path]) -> Option<Moved> {
    let tops = tops(chosen);
    let mut tree = Tree::of(outline);
    // From the last one up, so each path still holds when its turn comes.
    tops.iter().rev().try_for_each(|path| tree.remove(path))?;
    let edit = one_step("Delete bookmark", std::mem::take(&mut tree.edits))?;
    // The one after the first deleted one, else the one before it, else the one they were in.
    let (&at, parent) = tops.first()?.split_last()?;
    let next: Path = match tree.root.at(parent)?.children.len().checked_sub(1) {
        Some(last) => parent.iter().copied().chain([at.min(last)]).collect(),
        None => parent.to_vec(),
    };
    Some(Moved { edit, paths: Some(next).filter(|path| !path.is_empty()).into_iter().collect(), open: tree.opened(open) })
}

/// `edits` as one undo step, named `label` when they are several.
fn one_step(label: &str, mut edits: Vec<Edit>) -> Option<Edit> {
    if edits.len() > 1 { Some(Edit::Batch { label: label.into(), edits }) } else { edits.pop() }
}

/// The chosen bookmarks in the outline's order, without those under another chosen one: they go along with it.
fn tops(chosen: &[Path]) -> Vec<Path> {
    let mut tops: Vec<Path> = chosen.iter().filter(|path| !path.is_empty()).cloned().collect();
    tops.sort();
    tops.dedup_by(|next, kept| next.starts_with(kept));
    tops
}

fn played(outline: &[OutlineItem], chosen: &[Path], by: &BookmarkMove) -> Option<Tree> {
    let tops = tops(chosen);
    let mut tree = Tree::of(outline);
    match by {
        BookmarkMove::Up => tops.iter().try_for_each(|was| tree.up(was, &tops))?,
        BookmarkMove::Indent => tops.iter().try_for_each(|was| tree.indent(was, &tops))?,
        // From the last one, so bookmarks next to each other keep their order.
        BookmarkMove::Down => tops.iter().rev().try_for_each(|was| tree.down(was, &tops))?,
        BookmarkMove::Outdent => tops.iter().rev().try_for_each(|was| tree.outdent(was))?,
        BookmarkMove::To { parent, index } => tree.gather(&tops, parent, *index)?,
    }
    Some(tree)
}

/// A bookmark of the copy: the path it had at the start, which names it throughout. The outline itself is the root.
struct Node {
    was: Path,
    children: Vec<Node>,
}

impl Node {
    fn of(items: &[OutlineItem], was: Path) -> Node {
        let items = if was.len() < MAX_DEPTH { items } else { &[] };
        let child = |(i, item): (usize, &OutlineItem)| Node::of(&item.children, was.iter().copied().chain([i]).collect());
        Node { children: items.iter().enumerate().map(child).collect(), was }
    }

    fn at(&self, path: &[usize]) -> Option<&Node> {
        path.iter().try_fold(self, |node, &i| node.children.get(i))
    }

    fn at_mut(&mut self, path: &[usize]) -> Option<&mut Node> {
        path.iter().try_fold(self, |node, &i| node.children.get_mut(i))
    }

    /// Puts the path of the bookmark that was at `was` in `path`; false when it is not here.
    fn find(&self, was: &[usize], path: &mut Path) -> bool {
        if self.was == was {
            return true;
        }
        for (i, child) in self.children.iter().enumerate() {
            path.push(i);
            if child.find(was, path) {
                return true;
            }
            path.pop();
        }
        false
    }

    /// Calls `see` with each bookmark under this one and its path.
    fn each(&self, path: &mut Path, see: &mut dyn FnMut(&Node, &Path)) {
        for (i, child) in self.children.iter().enumerate() {
            path.push(i);
            see(child, path);
            child.each(path, see);
            path.pop();
        }
    }
}

struct Tree {
    root: Node,
    edits: Vec<Edit>,
    /// The bookmarks others moved into, by the path they started at.
    entered: Vec<Path>,
}

impl Tree {
    fn of(outline: &[OutlineItem]) -> Tree {
        Tree { root: Node::of(outline, Vec::new()), edits: Vec::new(), entered: Vec::new() }
    }

    /// The open states that differ from `open`, which is by the paths at the start.
    fn opened(&self, open: &OpenSet<Path>) -> Vec<(Path, bool)> {
        let mut changed = Vec::new();
        self.root.each(&mut Vec::new(), &mut |node, path| {
            let shows = !node.children.is_empty() && (open.is_open(&node.was) || self.entered.contains(&node.was));
            if shows != open.is_open(path) {
                changed.push((path.clone(), shows));
            }
        });
        changed
    }

    /// Takes out the bookmark at `path` with what is under it.
    fn remove(&mut self, path: &[usize]) -> Option<()> {
        let (&at, parent) = path.split_last()?;
        let siblings = &mut self.root.at_mut(parent)?.children;
        if at >= siblings.len() {
            return None;
        }
        siblings.remove(at);
        self.edits.push(Edit::DeleteBookmark { path: path.to_vec() });
        Some(())
    }

    /// Where the bookmark that was at `was` is now.
    fn place(&self, was: &[usize]) -> Option<Path> {
        let mut path = Vec::new();
        self.root.find(was, &mut path).then_some(path)
    }

    /// Whether child `at` of `parent` is there and is none of the chosen ones, which move or stay together.
    fn passes(&self, parent: &[usize], at: Option<usize>, tops: &[Path]) -> bool {
        at.and_then(|at| self.root.at(parent)?.children.get(at)).is_some_and(|node| !tops.contains(&node.was))
    }

    fn up(&mut self, was: &[usize], tops: &[Path]) -> Option<()> {
        let from = self.place(was)?;
        let (&at, parent) = from.split_last()?;
        if self.passes(parent, at.checked_sub(1), tops) { self.shift(&from, parent, at - 1) } else { Some(()) }
    }

    fn down(&mut self, was: &[usize], tops: &[Path]) -> Option<()> {
        let from = self.place(was)?;
        let (&at, parent) = from.split_last()?;
        if self.passes(parent, Some(at + 1), tops) { self.shift(&from, parent, at + 1) } else { Some(()) }
    }

    fn indent(&mut self, was: &[usize], tops: &[Path]) -> Option<()> {
        let from = self.place(was)?;
        let (&at, parent) = from.split_last()?;
        if !self.passes(parent, at.checked_sub(1), tops) {
            return Some(());
        }
        let into: Path = parent.iter().copied().chain([at - 1]).collect();
        let last = self.root.at(&into)?.children.len();
        self.shift(&from, &into, last)
    }

    fn outdent(&mut self, was: &[usize]) -> Option<()> {
        let from = self.place(was)?;
        let (_, parent) = from.split_last()?;
        match parent.split_last() {
            Some((&at, outer)) => self.shift(&from, outer, at + 1),
            None => Some(()),
        }
    }

    /// Moves all of `tops` next to each other into the bookmark that was at `parent`, after `index` of the others there.
    fn gather(&mut self, tops: &[Path], parent: &[usize], index: usize) -> Option<()> {
        if tops.iter().any(|was| parent.starts_with(was)) {
            return None;
        }
        let others: Vec<Path> = self.root.at(parent)?.children.iter().map(|node| node.was.clone()).filter(|was| !tops.contains(was)).collect();
        // Each one follows the one before it: first the bookmark the place is after, then the one just moved.
        let mut follows = index.min(others.len()).checked_sub(1).and_then(|last| others.get(last).cloned());
        for was in tops {
            let into = self.place(parent)?;
            let mut siblings = self.root.at(&into)?.children.iter().filter(|node| node.was != *was);
            let at = match &follows {
                Some(before) => siblings.position(|node| node.was == *before)? + 1,
                None => 0,
            };
            let from = self.place(was)?;
            self.shift(&from, &into, at)?;
            follows = Some(was.clone());
        }
        Some(())
    }

    /// Moves the bookmark at `from` to child `index` of `to`, as `Edit::MoveBookmark` takes them: both paths as they are
    /// now, the place counted without the moved bookmark. Nothing when it is there already.
    fn shift(&mut self, from: &[usize], to: &[usize], index: usize) -> Option<()> {
        let (&at, held) = from.split_last()?;
        if held == to && at == index {
            return Some(());
        }
        let into = self.root.at(to)?.was.clone();
        let siblings = &mut self.root.at_mut(held)?.children;
        if to.starts_with(from) || at >= siblings.len() {
            return None;
        }
        let node = siblings.remove(at);
        let parent = self.place(&into)?;
        let children = &mut self.root.at_mut(&parent)?.children;
        children.insert(index.min(children.len()), node);
        if held != to {
            self.entered.push(into);
        }
        self.edits.push(Edit::MoveBookmark { from: from.to_vec(), to_parent: to.to_vec(), index });
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pdfcraft_render::DestView;

    fn item(title: &str, children: Vec<OutlineItem>) -> OutlineItem {
        OutlineItem {
            title: title.into(),
            page: None,
            view: DestView::Top,
            action: None,
            children,
            open: false,
            color: None,
            italic: false,
            bold: false,
        }
    }

    /// `a`, `G` over `c` and `d`, `e`, `H`.
    fn outline() -> Vec<OutlineItem> {
        vec![item("a", vec![]), item("G", vec![item("c", vec![]), item("d", vec![])]), item("e", vec![]), item("H", vec![])]
    }

    fn at<'a>(items: &'a mut Vec<OutlineItem>, parent: &[usize]) -> &'a mut Vec<OutlineItem> {
        parent.iter().fold(items, |items, &i| &mut items[i].children)
    }

    /// The outline after `edit`, as the engine carries it out: the parent is found before the bookmark is taken out.
    fn after(items: &mut Vec<OutlineItem>, edit: &Edit) {
        match edit {
            Edit::Batch { edits, .. } => edits.iter().for_each(|edit| after(items, edit)),
            Edit::MoveBookmark { from, to_parent, index } => {
                let (&last, held) = from.split_last().unwrap();
                let mut to = to_parent.clone();
                if to.len() > held.len() && to.starts_with(held) && to[held.len()] > last {
                    to[held.len()] -= 1;
                }
                let bookmark = at(items, held).remove(last);
                at(items, &to).insert(*index, bookmark);
            }
            other => panic!("{other:?}"),
        }
    }

    /// The titles in order, each group's children in brackets.
    fn shape(items: &[OutlineItem]) -> String {
        let one = |item: &OutlineItem| match item.children.as_slice() {
            [] => item.title.clone(),
            children => format!("{}[{}]", item.title, shape(children)),
        };
        items.iter().map(one).collect::<Vec<_>>().join(" ")
    }

    /// The outline after the move `by`, and the titles at the paths it says the chosen bookmarks have.
    fn run(chosen: &[&[usize]], by: BookmarkMove) -> (String, Vec<String>) {
        let mut items = outline();
        let chosen: Vec<Path> = chosen.iter().map(|path| path.to_vec()).collect();
        let Some(moved) = moved(&items, &OpenSet::new(), &chosen, &by) else { return (shape(&items), Vec::new()) };
        after(&mut items, &moved.edit);
        let title = |path: &Path| at(&mut items, &path[..path.len() - 1])[path[path.len() - 1]].title.clone();
        let titles = moved.paths.iter().map(title).collect();
        (shape(&items), titles)
    }

    #[test]
    fn several_bookmarks_move_together_and_keep_their_order() {
        let moved = |text: &str, titles: &[&str]| (text.to_owned(), titles.iter().map(|title| (*title).to_owned()).collect::<Vec<_>>());
        assert_eq!(run(&[&[2], &[3]], BookmarkMove::Indent), moved("a G[c d e H]", &["e", "H"]));
        assert_eq!(run(&[&[1, 0], &[1, 1]], BookmarkMove::Outdent), moved("a G c d e H", &["c", "d"]));
        assert_eq!(run(&[&[2], &[3]], BookmarkMove::Up), moved("a e H G[c d]", &["e", "H"]));
        assert_eq!(run(&[&[0], &[1]], BookmarkMove::Down), moved("e a G[c d] H", &["a", "G"]));
        // Bookmarks apart from each other, at two levels, land next to each other.
        let to = |parent: &[usize], index| BookmarkMove::To { parent: parent.to_vec(), index };
        assert_eq!(run(&[&[0], &[1, 1], &[3]], to(&[], 2)), moved("G[c] e a d H", &["a", "d", "H"]));
        assert_eq!(run(&[&[0], &[3]], to(&[1], 1)), moved("G[c a H d] e", &["a", "H"]));
        assert_eq!(run(&[&[2], &[3]], to(&[0], 0)), moved("a[e H] G[c d]", &["e", "H"]));
    }

    #[test]
    fn a_bookmark_under_a_chosen_one_goes_along_with_it() {
        assert_eq!(run(&[&[1], &[1, 1]], BookmarkMove::Up), ("G[c d] a e H".to_owned(), vec!["G".to_owned(), "d".to_owned()]));
        let deleted = deleted(&outline(), &OpenSet::new(), &[vec![1, 0], vec![1]]).unwrap();
        assert_eq!(deleted.edit, Edit::DeleteBookmark { path: vec![1] });
    }

    #[test]
    fn a_deletion_chooses_the_bookmark_next_to_it_and_keeps_groups_open() {
        let mut open = OpenSet::new();
        open.set(&vec![1], true);
        let left = |chosen: &[&[usize]]| {
            let chosen: Vec<Path> = chosen.iter().map(|path| path.to_vec()).collect();
            let deleted = deleted(&outline(), &open, &chosen).unwrap();
            (deleted.paths, deleted.open)
        };
        // `G` takes the place of `a` and stays open there.
        assert_eq!(left(&[&[0]]), (vec![vec![0]], vec![(vec![0], true), (vec![1], false)]));
        // `H`, the last one, leaves the one before it; `c` and `d` leave the group they were in, which closes.
        assert_eq!(left(&[&[3]]), (vec![vec![2]], vec![]));
        assert_eq!(left(&[&[1, 0], &[1, 1]]), (vec![vec![1]], vec![(vec![1], false)]));
        assert_eq!(left(&[&[0], &[1], &[2], &[3]]), (vec![], vec![]), "none is left");
    }

    #[test]
    fn a_move_that_goes_nowhere_is_none() {
        let nowhere = |chosen: &[&[usize]], by| assert!(run(chosen, by).1.is_empty(), "{chosen:?}");
        // The first one has none above it, and the second does not go into the first, which is chosen too.
        nowhere(&[&[0], &[1]], BookmarkMove::Indent);
        nowhere(&[&[0], &[1]], BookmarkMove::Up);
        nowhere(&[&[2], &[3]], BookmarkMove::Down);
        nowhere(&[&[0], &[2]], BookmarkMove::Outdent);
        nowhere(&[&[0], &[1]], BookmarkMove::To { parent: vec![1], index: 0 });
        nowhere(&[&[1], &[2]], BookmarkMove::To { parent: vec![], index: 1 });
    }

    /// The open state is kept by path, so after a move each group's is at its new one.
    #[test]
    fn groups_stay_open_where_they_move_and_a_bookmark_moved_into_opens() {
        let mut open = OpenSet::new();
        open.set(&vec![1], true);
        let states = |chosen: &[usize], by| {
            let moved = moved(&outline(), &open, &[chosen.to_vec()], &by).unwrap();
            let mut states = moved.open;
            states.sort();
            states
        };
        assert_eq!(states(&[1], BookmarkMove::Up), [(vec![0], true), (vec![1], false)]);
        assert_eq!(states(&[3], BookmarkMove::Indent), [(vec![2], true)]);
    }
}
