//! "Open in new window" moves only a saved tab without unsaved changes; the others stay put.

use super::*;
use crate::PdfCraftApp;
use std::sync::Arc;

const PDF: &[u8] = include_bytes!("../../tests/data/form.pdf");

fn app() -> PdfCraftApp {
    let info = craft::host::AppInfo { id: "pdfcraft", name: "PdfCraft", version: "0" };
    let host = craft::host::Host::builder(info).jobs(Arc::new(craft::host::ManualJobs::new())).build();
    let wake = craft::host::Wake::none();
    let (intake, _) = craft::platform::open::FileIntake::new(wake.clone());
    let clipboard = craft::platform::clipboard::Clipboard::new(craft::platform::clipboard::EventClipboard::new(|| 0, |_| Ok(0)));
    let watch = craft::platform::watch::FileWatch::new(wake.clone());
    let services = crate::AppServices::new(wake, clipboard, None, None, intake, watch);
    let mut app = PdfCraftApp::with_host(Arc::new(host), services);
    app.set_option(&egui::Context::default(), "language", "en").unwrap();
    app
}

#[test]
fn a_document_never_saved_stays_in_its_tab() {
    let ctx = &egui::Context::default();
    let mut app = app();
    app.open_bytes(ctx, "new.pdf", None, PDF.to_vec()).unwrap();
    let tab = app.views[0].view_key();
    app.tab_action(ctx, Action::OpenInNewWindow(tab));
    assert_eq!(app.views.len(), 1, "no file on disk to open in another window");
}

#[test]
fn a_document_with_unsaved_changes_stays_in_its_tab() {
    let ctx = &egui::Context::default();
    let mut app = app();
    app.open_bytes(ctx, "first.pdf", Some("/tmp/first.pdf".into()), PDF.to_vec()).unwrap();
    let (id, tab) = (app.views[0].id, app.views[0].view_key());
    app.session.apply(id, pdfcraft_engine::Edit::InsertBlankPage { at: 0, width: 300.0, height: 400.0 }).unwrap();
    app.tab_action(ctx, Action::OpenInNewWindow(tab));
    assert_eq!(app.views.len(), 1, "the changes would be lost in the new window");
}
