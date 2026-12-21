//! The "PdfCraftに出力" intake: a finished print is renamed into the output folder and opened, or
//! opened unsaved and kept nowhere; one still being written is left alone; with the setting off
//! nothing happens.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::*;

const PDF: &[u8] = include_bytes!("../tests/data/form.pdf");

/// A folder of its own under the system's temporary folder, removed when dropped.
struct Folder(PathBuf);

impl Folder {
    /// `name` is the test's own, so tests running at once never share a folder.
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("pdfcraft-print-intake-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Folder(path)
    }

    fn incoming(&self) -> PathBuf {
        self.0.join(INCOMING)
    }

    fn output(&self) -> Vec<PathBuf> {
        let mut files: Vec<PathBuf> = fs::read_dir(self.0.join(OUTPUT_DIR)).map(|d| d.flatten().map(|e| e.path()).collect()).unwrap_or_default();
        files.sort();
        files
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn at(h: u32, m: u32, s: u32) -> chrono::NaiveDateTime {
    chrono::NaiveDate::from_ymd_opt(2026, 12, 12).unwrap().and_hms_opt(h, m, s).unwrap()
}

/// Looks `times` times at `folder`, returning the last thing found.
fn look(intake: &mut Intake, folder: &Path, times: usize, now: chrono::NaiveDateTime) -> Option<Found> {
    let mut last = None;
    for _ in 0..times {
        if let Some(found) = intake.look(folder, now) {
            last = Some(found);
        }
    }
    last
}

#[test]
fn a_finished_print_is_renamed_into_the_output_folder() {
    let folder = Folder::new("finished");
    let mut intake = Intake::default();
    fs::write(folder.incoming(), PDF).unwrap();
    // The first look only sees the file: the printer may still be writing it.
    assert!(intake.look(&folder.0, at(9, 30, 0)).is_none());
    let Some(Found::Moved(moved)) = intake.look(&folder.0, at(9, 30, 0)) else { panic!("the print was not moved") };
    assert_eq!(moved, folder.0.join(OUTPUT_DIR).join("印刷_20261212_093000.pdf"));
    assert_eq!(fs::read(&moved).unwrap(), PDF, "the print moved whole");
    assert!(!folder.incoming().exists(), "the incoming file is free for the next print");

    // A second print in the same second gets a name of its own: the first is not replaced.
    fs::write(folder.incoming(), PDF).unwrap();
    let Some(Found::Moved(second)) = look(&mut intake, &folder.0, 2, at(9, 30, 0)) else { panic!("the second print was not moved") };
    assert_ne!(second, moved);
    assert_eq!(folder.output().len(), 2);
}

#[test]
fn a_print_still_being_written_is_left_alone() {
    let folder = Folder::new("partial");
    let mut intake = Intake::default();
    // The printer has written part of the file: no end of PDF yet.
    let half = &PDF[..PDF.len() / 2];
    fs::write(folder.incoming(), half).unwrap();
    assert!(look(&mut intake, &folder.0, 3, at(10, 0, 0)).is_none());
    // Growing between looks: never seen unchanged.
    for end in [PDF.len() * 2 / 3, PDF.len() * 5 / 6] {
        fs::write(folder.incoming(), &PDF[..end]).unwrap();
        assert!(intake.look(&folder.0, at(10, 0, 1)).is_none());
    }
    assert!(folder.output().is_empty() && folder.incoming().exists(), "nothing moved while the print was unfinished");
    // Finished: taken once it has been seen unchanged.
    fs::write(folder.incoming(), PDF).unwrap();
    assert!(matches!(look(&mut intake, &folder.0, 2, at(10, 0, 2)), Some(Found::Moved(_))));
}

/// Windows: a whole file the printer still holds open is not taken until it lets go.
#[cfg(windows)]
#[test]
fn a_print_the_printer_still_holds_is_left_alone() {
    use std::io::Write as _;
    let folder = Folder::new("held");
    let mut intake = Intake::default();
    let mut writer = File::create(folder.incoming()).unwrap();
    writer.write_all(PDF).unwrap();
    writer.flush().unwrap();
    assert!(look(&mut intake, &folder.0, 3, at(11, 0, 0)).is_none(), "held open by its writer");
    drop(writer);
    assert!(matches!(look(&mut intake, &folder.0, 2, at(11, 0, 0)), Some(Found::Moved(_))));
}

fn app(prefs: IntakePrefs) -> PdfCraftApp {
    let info = craft::host::AppInfo { id: "pdfcraft", name: "PdfCraft", version: "0" };
    let host = craft::host::Host::builder(info).jobs(Arc::new(craft::host::ManualJobs::new())).build();
    let wake = craft::host::Wake::none();
    let (intake, _) = craft::platform::open::FileIntake::new(wake.clone());
    let clipboard = craft::platform::clipboard::Clipboard::new(craft::platform::clipboard::EventClipboard::new(|| 0, |_| Ok(0)));
    let watch = craft::platform::watch::FileWatch::new(wake.clone());
    let services = crate::AppServices::new(wake, clipboard, None, None, intake, watch);
    let mut app = PdfCraftApp::with_host(Arc::new(host), services);
    app.set_option(&egui::Context::default(), "language", "en").unwrap();
    app.print_intake = PrintIntake::inline(prefs);
    app
}

/// Whether `app` has `path` open in a tab or on its way to one, as a file on disk.
#[cfg(not(target_arch = "wasm32"))]
fn opening(app: &PdfCraftApp, path: &Path) -> bool {
    let path = path.to_string_lossy();
    app.views.iter().any(|v| app.session.get(v.id).and_then(|d| d.path.as_deref()) == Some(&*path))
        || app.pending_opens.iter().any(|p| p.path.as_deref() == Some(&*path))
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn the_app_opens_a_finished_print_from_the_output_folder() {
    let folder = Folder::new("app");
    let ctx = egui::Context::default();
    let mut app = app(IntakePrefs { enabled: true, folder: folder.0.to_string_lossy().into_owned(), keep_in_folder: true });
    fs::write(folder.incoming(), PDF).unwrap();
    for _ in 0..3 {
        app.print_intake_pass(&ctx);
    }
    let moved = folder.output();
    assert_eq!(moved.len(), 1, "the print was moved into the output folder");
    assert!(opening(&app, &moved[0]), "the moved file is opened as a saved file");
}

#[test]
fn with_the_setting_off_nothing_happens() {
    let folder = Folder::new("off");
    let ctx = egui::Context::default();
    let mut app = app(IntakePrefs { enabled: false, folder: folder.0.to_string_lossy().into_owned(), keep_in_folder: false });
    fs::write(folder.incoming(), PDF).unwrap();
    for _ in 0..3 {
        app.print_intake_pass(&ctx);
    }
    assert!(folder.incoming().exists() && folder.output().is_empty(), "the print stays where the printer left it");
    assert!(app.views.is_empty() && app.pending_opens.is_empty(), "nothing opened");
}

/// Opened unsaved, a print is moved aside under the date and time it was taken (2026-12-12 09:30:00
/// is 261212_093000.pdf), and a second in the same second gets a name of its own.
#[test]
fn a_print_to_open_unsaved_is_named_by_its_date_and_time() {
    let folder = Folder::new("named");
    let mut intake = Intake::default();
    fs::write(folder.incoming(), PDF).unwrap();
    let Some(Found::Received(first)) = look_keeping(&mut intake, &folder.0, at(9, 30, 0)) else { panic!("the print was not taken") };
    assert_eq!(first, folder.0.join(RECEIVING_DIR).join("261212_093000.pdf"));
    assert_eq!(fs::read(&first).unwrap(), PDF, "the print moved whole");
    fs::write(folder.incoming(), PDF).unwrap();
    let Some(Found::Received(second)) = look_keeping(&mut intake, &folder.0, at(9, 30, 0)) else { panic!("the second print was not taken") };
    assert_ne!(second, first);
    assert!(folder.output().is_empty(), "nothing is kept in the output folder");
}

/// Two looks keeping a print nowhere, returning the last thing found.
fn look_keeping(intake: &mut Intake, folder: &Path, now: chrono::NaiveDateTime) -> Option<Found> {
    let first = intake.look_keeping(folder, now, Keep::Nowhere);
    intake.look_keeping(folder, now, Keep::Nowhere).or(first)
}

/// With the output folder off, a finished print opens as an unsaved tab named after the time it was
/// taken, and no copy of it is left in the folder: it is kept nowhere until it is saved.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn the_app_opens_a_finished_print_unsaved_and_keeps_no_copy() {
    let folder = Folder::new("unsaved");
    let ctx = egui::Context::default();
    let mut app = app(IntakePrefs { enabled: true, folder: folder.0.to_string_lossy().into_owned(), keep_in_folder: false });
    fs::write(folder.incoming(), PDF).unwrap();
    for _ in 0..3 {
        app.print_intake_pass(&ctx);
    }
    let docs: Vec<_> = app.views.iter().filter_map(|v| app.session.get(v.id)).collect();
    assert_eq!(docs.len(), 1, "the print opened in a tab");
    assert!(docs[0].path.is_none() && docs[0].dirty, "unsaved, with no file behind it");
    let (stem, ext) = docs[0].name.split_once('.').expect("a name with an extension");
    assert!(ext == "pdf" && stem.len() == 13 && stem.as_bytes()[6] == b'_', "named YYMMDD_HHMMSS: {}", docs[0].name);
    let left: Vec<_> = fs::read_dir(folder.0.join(RECEIVING_DIR)).map(|d| d.flatten().collect()).unwrap_or_default();
    assert!(left.is_empty() && !folder.incoming().exists() && folder.output().is_empty(), "no copy is left in the folder");
}
