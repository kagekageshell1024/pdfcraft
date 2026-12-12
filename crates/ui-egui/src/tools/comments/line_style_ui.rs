//! PdfCraft JA: the line style controls (docs/my-fork/line-styles.md): in the comment tool's line
//! thickness popover, for new comments, and in Comment Properties, for the selected one. A cloud
//! is one of the line styles, offered for rectangles, ovals and polygons, with its size beside it.

use craft::ui::contract::{Bind, Entry, Show as _};
use craft::ui::pickers::Select;
use pdfcraft_engine::{CloudSize, CommentProps, LineStyle};

use super::{CommentPrefs, CommentTool};

/// Japanese in a Japanese interface, English otherwise (the catalog has no entries for this fork's
/// texts), as the tab menu's "Open in new window" does.
fn text(ja: &'static str, en: &'static str) -> &'static str {
    if crate::i18n::current().code() == "ja" { ja } else { en }
}

/// The line style row's label.
fn style_label() -> &'static str {
    text("線種", "Line style")
}

/// The cloud size row's label.
fn size_label() -> &'static str {
    text("雲の細かさ", "Cloud size")
}

/// A line style's name, a cloud whatever its size.
fn label(style: LineStyle) -> &'static str {
    match style {
        LineStyle::Solid => text("実線", "Solid"),
        LineStyle::Dashed => text("破線", "Dashed"),
        LineStyle::Dotted => text("点線", "Dotted"),
        LineStyle::DashDot => text("一点鎖線", "Dash-dot"),
        LineStyle::DashDotDot => text("二点鎖線", "Dash-dot-dot"),
        LineStyle::Cloudy(_) => text("雲形", "Cloudy"),
    }
}

fn size_name(size: CloudSize) -> &'static str {
    match size {
        CloudSize::Fine => text("細かい", "Fine"),
        CloudSize::Normal => text("標準", "Normal"),
        CloudSize::Coarse => text("粗い", "Coarse"),
    }
}

/// The id the cloud size row keeps a size under.
fn size_id(size: CloudSize) -> &'static str {
    match size {
        CloudSize::Fine => "fine",
        CloudSize::Normal => "normal",
        CloudSize::Coarse => "coarse",
    }
}

/// The line styles offered, a cloud once (its size is chosen apart) and only with `clouds`.
fn kinds(clouds: bool) -> Vec<LineStyle> {
    LineStyle::ALL.into_iter().filter(|s| !s.is_cloudy() || (clouds && *s == LineStyle::Cloudy(CloudSize::Normal))).collect()
}

/// `a` and `b` are the same choice in the line style row: equal, or both clouds.
fn same_kind(a: LineStyle, b: LineStyle) -> bool {
    a == b || (a.is_cloudy() && b.is_cloudy())
}

/// Whether `tool` offers line styles: the lines, shapes, drawings, text boxes and callouts.
pub(crate) fn tool_offers(tool: CommentTool) -> bool {
    use CommentTool as T;
    matches!(tool, T::Ink | T::Line | T::Arrow | T::Rectangle | T::Oval | T::Polygon | T::PolyLine | T::TextBox | T::Callout)
}

/// Whether `tool` offers a cloud: the closed shapes.
fn tool_clouds(tool: CommentTool) -> bool {
    matches!(tool, CommentTool::Rectangle | CommentTool::Oval | CommentTool::Polygon)
}

/// Whether new comments of `tool` can take `style`.
pub(crate) fn tool_fits(tool: CommentTool, style: LineStyle) -> bool {
    style == LineStyle::Solid || (tool_offers(tool) && (!style.is_cloudy() || tool_clouds(tool)))
}

/// The line style select and, for a cloud, the cloud size select, showing `current`; the style
/// chosen when it changed. A cloud chosen again keeps its size.
fn choose(ui: &mut egui::Ui, current: LineStyle, clouds: bool) -> Option<LineStyle> {
    let kinds = kinds(clouds);
    let entries: Vec<Entry<usize>> = kinds.iter().enumerate().map(|(i, k)| Entry::new(i, label(*k).to_string())).collect();
    let mut at = kinds.iter().position(|k| same_kind(*k, current)).unwrap_or(0);
    Select::new(style_label().to_string(), Bind::bound(&mut at), &entries).show(ui);
    let mut chosen = kinds.get(at).copied().unwrap_or_default();
    if chosen.is_cloudy() {
        let size = if let LineStyle::Cloudy(size) = current { size } else { CloudSize::Normal };
        let sizes: Vec<Entry<usize>> = CloudSize::ALL.iter().enumerate().map(|(i, s)| Entry::new(i, size_name(*s).to_string())).collect();
        let mut s = CloudSize::ALL.iter().position(|c| *c == size).unwrap_or(1);
        Select::new(size_label().to_string(), Bind::bound(&mut s), &sizes).show(ui);
        chosen = LineStyle::Cloudy(CloudSize::ALL.get(s).copied().unwrap_or_default());
    }
    (chosen != current).then_some(chosen)
}

/// The comment tool's line style for new comments, in its line thickness popover.
pub(crate) fn tool_controls(ui: &mut egui::Ui, tool: CommentTool, prefs: &mut CommentPrefs) {
    if !tool_offers(tool) {
        return;
    }
    if let Some(style) = choose(ui, prefs.style(tool).line_style, tool_clouds(tool)) {
        prefs.set_line_style(tool, style);
    }
}

/// Comment Properties' rows for a comment of `subtype`: the line style, and the cloud size while
/// a cloud is chosen.
pub(crate) fn dialog_rows(subtype: &str) -> Vec<craft::ui::patterns::form_dialogs::Param> {
    use craft::ui::patterns::form_dialogs::{Param, ParamKind};
    let clouds = LineStyle::Cloudy(CloudSize::Normal).fits(subtype);
    let styles = kinds(clouds).into_iter().map(|k| (k.id().to_string(), label(k).into())).collect();
    let mut rows = vec![Param::new("line_style", style_label(), ParamKind::choice(styles, None))];
    if clouds {
        let sizes = CloudSize::ALL.into_iter().map(|s| (size_id(s).to_string(), size_name(s).into())).collect();
        let cloudy = LineStyle::Cloudy(CloudSize::Normal).id();
        rows.push(Param::new("cloud_size", size_label(), ParamKind::choice(sizes, None)).visible_when("line_style", cloudy));
    }
    rows
}

/// The dialog's opening values for `style`: the line style row's choice and the cloud size row's.
pub(crate) fn dialog_values(style: LineStyle) -> (&'static str, &'static str) {
    let kind = if style.is_cloudy() { LineStyle::Cloudy(CloudSize::Normal) } else { style };
    let size = if let LineStyle::Cloudy(size) = style { size } else { CloudSize::Normal };
    (kind.id(), size_id(size))
}

/// The line style the dialog's rows say: the `kind` chosen, a cloud of the `size` chosen.
pub(crate) fn from_dialog(kind: Option<&str>, size: Option<&str>) -> Option<LineStyle> {
    let style = LineStyle::from_id(kind?)?;
    if !style.is_cloudy() {
        return Some(style);
    }
    let size = size.and_then(|id| CloudSize::ALL.into_iter().find(|s| size_id(*s) == id)).unwrap_or_default();
    Some(LineStyle::Cloudy(size))
}

/// The line style Comment Properties gives the comment `t` when the draft went from `o` to `e`:
/// one changed in the draft, that `t` can take and doesn't have yet.
pub(crate) fn change(o: &CommentProps, e: &CommentProps, t: &CommentProps) -> Option<LineStyle> {
    let style = e.line_style.filter(|_| e.line_style != o.line_style && t.restylable)?;
    (t.line_style.is_some_and(|own| own != style) && style.fits(&t.subtype)).then_some(style)
}
