//! PdfCraft JA: the page's own lines and boxes in Edit a PDF, and Escape leaving it, through the real shell.
use egui::{Key, Modifiers, Pos2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use pdfcraft_ui_egui::{LeftPanel, Mode, PdfCraftApp, QuickTool};

use crate::support::{AppHarness as _, outside_menus, settle};

/// A 400 × 500 page with a blue line, a red box and a paragraph.
fn fixture() -> Vec<u8> {
    let content = "q 3 w 0 0 1 RG 50 400 m 250 400 l S Q q 1 0 0 rg 100 100 100 80 re f Q BT /F1 18 Tf 40 300 Td (Some words) Tj ET";
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 400 500] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>".to_string(),
        format!("<< /Length {} >>\nstream\n{content}\nendstream", content.len()),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_string(),
    ];
    let mut out = b"%PDF-1.7\n".to_vec();
    let mut offsets = Vec::new();
    for (i, object) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n{object}\nendobj\n", i + 1).as_bytes());
    }
    let xref = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes());
    for offset in offsets {
        out.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", objects.len() + 1).as_bytes());
    out
}

fn harness() -> Harness<'static, PdfCraftApp> {
    let mut h = Harness::builder().with_size(egui::vec2(1400.0, 900.0)).build_eframe(move |cc| {
        crate::support::install_runtime(&cc.egui_ctx);
        {
            let mut app = crate::control::new_app();
            app.set_option(&egui::Context::default(), "language", "en").unwrap();
            app.open_bytes(&egui::Context::default(), "shapes.pdf", None, fixture()).unwrap();
            app.set_option(&egui::Context::default(), "zoom", "100").unwrap();
            app
        }
    });
    settle(&mut h);
    h
}

/// `(x, y)` of the page's user space on screen.
fn at(h: &Harness<'static, PdfCraftApp>, x: f32, y: f32) -> Pos2 {
    let r = h.state().views[0].page_screen_rect(0).unwrap();
    r.min + egui::vec2(x, 500.0 - y) * (r.width() / 400.0)
}

fn press(h: &mut Harness<'static, PdfCraftApp>, key: Key) {
    h.key_press(key);
    h.run_steps(4);
}

fn click(h: &mut Harness<'static, PdfCraftApp>, p: Pos2, modifiers: Modifiers) {
    h.hover_at(p);
    h.run_steps(2);
    for pressed in [true, false] {
        h.event_modifiers(egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed, modifiers }, modifiers);
    }
    h.run_steps(4);
}

fn drag(h: &mut Harness<'static, PdfCraftApp>, a: Pos2, b: Pos2) {
    h.hover_at(a);
    h.run_steps(2);
    h.drag_at(a);
    h.run_steps(2);
    h.hover_at(b);
    h.run_steps(2);
    h.drop_at(b);
    h.run_steps(4);
}

fn shapes(h: &Harness<'static, PdfCraftApp>) -> Vec<[f64; 4]> {
    let app = h.state();
    app.session.get(app.views[0].id).unwrap().page_shapes(0).unwrap().iter().map(|s| s.rect).collect()
}

fn selected(h: &Harness<'static, PdfCraftApp>) -> bool {
    h.query_all_by_label_contains("object selected").next().is_some() || h.query_all_by_label_contains("objects selected").next().is_some()
}

/// The page's lines and boxes couldn't be picked at all.
#[test]
fn a_shape_is_selected_moved_and_deleted() {
    let mut h = harness();
    assert!(h.execute("edit.edit_text"));
    h.run_steps(4);
    let before = shapes(&h);
    assert_eq!(before.len(), 2);
    let inside = at(&h, 150.0, 140.0);
    click(&mut h, inside, Modifiers::NONE);
    h.get_by_label("1 object selected");
    let to = at(&h, 190.0, 110.0);
    drag(&mut h, inside, to);
    let after = shapes(&h);
    assert_eq!(after[0], before[0], "the line stays");
    for (i, by) in [40.0, -30.0, 40.0, -30.0].into_iter().enumerate() {
        assert!((after[1][i] - before[1][i] - by).abs() < 1.0, "{before:?} became {after:?}");
    }
    // The line, a little beside it, is added with Shift; Delete takes both in one step.
    let beside = at(&h, 80.0, 402.0);
    click(&mut h, beside, Modifiers::SHIFT);
    h.get_by_label("2 objects selected");
    press(&mut h, Key::Delete);
    assert!(shapes(&h).is_empty());
    h.undo();
    h.run_steps(4);
    assert_eq!(shapes(&h), after);
}

#[test]
fn an_area_takes_the_shapes_in_it_with_the_text() {
    let mut h = harness();
    assert!(h.execute("edit.edit_text"));
    h.run_steps(4);
    let (a, b) = (at(&h, 20.0, 450.0), at(&h, 350.0, 50.0));
    drag(&mut h, a, b);
    h.get_by_label("3 objects selected");
}

/// One thing per press: the selection first, then Edit a PDF itself.
#[test]
fn escape_lets_go_of_the_selection_and_then_leaves_edit() {
    for tab in [true, false] {
        let mut h = harness();
        if tab {
            outside_menus(&h, "Edit").click();
        } else {
            h.set_option("tool", "edit").unwrap();
        }
        h.run_steps(4);
        assert_eq!((h.state().left, h.state().quick_tool), (LeftPanel::Tool("edit"), QuickTool::EditText));
        let inside = at(&h, 150.0, 140.0);
        click(&mut h, inside, Modifiers::NONE);
        assert!(selected(&h));
        press(&mut h, Key::Escape);
        assert!(!selected(&h), "the selection goes first");
        assert_eq!(h.state().quick_tool, QuickTool::EditText, "Edit stays for now");
        press(&mut h, Key::Escape);
        let app = h.state();
        assert_eq!((app.mode, app.left, app.quick_tool), (Mode::AllTools, LeftPanel::AllTools, QuickTool::Select), "the Edit tab: {tab}");
        assert!(!app.session.get(app.views[0].id).unwrap().dirty);
        press(&mut h, Key::Escape);
        assert_eq!(h.state().quick_tool, QuickTool::Select);
    }
}

/// Escape from a paragraph open for typing discards the typing, selects its box, lets go of it, and leaves Edit.
#[test]
fn escape_from_a_paragraph_takes_three_presses_to_leave_edit() {
    let mut h = harness();
    outside_menus(&h, "Edit").click();
    h.run_steps(4);
    let words = at(&h, 80.0, 306.0);
    click(&mut h, words, Modifiers::NONE);
    assert!(h.state().views[0].session.line_editor.is_some(), "the paragraph is open");
    press(&mut h, Key::Escape);
    assert!(h.state().views[0].session.line_editor.is_none() && selected(&h));
    press(&mut h, Key::Escape);
    assert!(!selected(&h));
    assert_eq!(h.state().mode, Mode::Edit);
    press(&mut h, Key::Escape);
    assert_eq!((h.state().mode, h.state().quick_tool), (Mode::AllTools, QuickTool::Select));
}

/// Add text inside Edit goes back to Edit text first.
#[test]
fn escape_from_add_text_goes_back_to_edit() {
    let mut h = harness();
    outside_menus(&h, "Edit").click();
    h.run_steps(4);
    h.state_mut().quick_tool = QuickTool::AddText;
    h.run_steps(2);
    press(&mut h, Key::Escape);
    assert_eq!((h.state().mode, h.state().quick_tool), (Mode::Edit, QuickTool::EditText));
    press(&mut h, Key::Escape);
    assert_eq!((h.state().mode, h.state().quick_tool), (Mode::AllTools, QuickTool::Select));
}
