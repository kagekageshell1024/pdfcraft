//! The active tool's controls under a toolbar docked along the top lie side by side, so the
//! toolbar doesn't grow a row for each of them.

use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use pdfcraft_ui_egui::comments::CommentTool;
use pdfcraft_ui_egui::{PdfCraftApp, QuickTool};

const FIXTURE: &[u8] = b"%PDF-1.7
1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj
2 0 obj << /Type /Pages /Kids [3 0 R] /Count 1 >> endobj
3 0 obj << /Type /Page /Parent 2 0 R /MediaBox [0 0 300 400] >> endobj
trailer << /Root 1 0 R >>
%%EOF";

fn harness(steps: Option<u16>) -> Harness<'static, PdfCraftApp> {
    use craft::behavior::dock::{Floating, Layout, Node, Workspace};
    use pdfcraft_ui_egui::side_panels::PanelId;
    use std::sync::Arc;
    let mut h = Harness::builder().with_size(egui::vec2(1400.0, 900.0)).build_eframe(move |cc| {
        crate::support::install_runtime(&cc.egui_ctx);
        let mut app = crate::control::new_app();
        app.set_option(&egui::Context::default(), "language", "en").unwrap();
        app.open_bytes(&egui::Context::default(), "toolbar.pdf", None, FIXTURE.to_vec()).expect("the test PDF opens");
        let rect = egui::Rect::from_min_size(egui::pos2(320.0, 110.0), egui::vec2(420.0, 300.0));
        let floating = Floating::single(1, vec![PanelId::Toolbar], 0, rect);
        app.dock = Arc::new(Workspace::new(Layout::new(Some(Node::tabs(vec![PanelId::Document], 0)), vec![floating])));
        app.quick_tool = QuickTool::Comment(CommentTool::TextBox);
        app
    });
    h.run_steps(4);
    if let Some(steps) = steps {
        use craft::behavior::dock::{Action, Permissions};
        std::sync::Arc::make_mut(&mut h.state_mut().dock)
            .apply(Action::set_column_steps(PanelId::Toolbar, steps), false, |_| Permissions::ALL)
            .expect("resize the toolbar");
        h.run_steps(4);
    }
    h
}

fn centre_y(h: &Harness<'static, PdfCraftApp>, label: &str) -> f32 {
    h.query_all_by_label(label).next().unwrap_or_else(|| panic!("{label} is shown")).rect().center().y
}

#[test]
fn a_wide_toolbar_lays_the_tool_controls_side_by_side() {
    let h = harness(None);
    let (pin, colour, opacity) = (centre_y(&h, "Keep tool selected"), centre_y(&h, "Colour"), centre_y(&h, "Opacity"));
    assert!((pin - colour).abs() < 4.0 && (colour - opacity).abs() < 4.0, "one row: {pin} {colour} {opacity}");
    let frame = h.get_by_role_and_label(Role::Group, "Toolbar").rect();
    assert!(frame.bottom() + 0.5 >= h.query_all_by_label("Opacity").next().unwrap().rect().bottom(), "the frame holds the controls");
    if let Ok(dir) = std::env::var("PDFCRAFT_SHOTS") {
        let _gpu = crate::gpu();
        let mut h = h;
        crate::support::settle(&mut h);
        h.render().unwrap().save(format!("{dir}/toolbar-footer-wide.png")).unwrap();
    }
}

#[test]
fn a_one_column_toolbar_keeps_the_tool_controls_in_a_column() {
    let h = harness(Some(1));
    let (colour, opacity) = (centre_y(&h, "Colour"), centre_y(&h, "Opacity"));
    assert!(opacity > colour + 4.0, "one under another: {colour} {opacity}");
}
