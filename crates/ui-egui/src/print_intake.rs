//! PdfCraft JA: the "PdfCraftに出力" printer's intake (docs/my-fork/print-to-pdfcraft.md).
//!
//! The printer is Windows' Microsoft Print To PDF driver with a port that is a file,
//! `<folder>\incoming.pdf` (`tools/my-fork/install-pdfcraft-printer.ps1`). While the desktop app
//! runs, a worker thread looks at that file once a second, by its metadata only. Once the print
//! has finished — the file has kept the same length and times for two looks, no other program has
//! it open, and it ends like a whole PDF (`%%EOF`) — it is taken. By default it is opened in a new
//! tab as an unsaved document named `YYMMDD_HHMMSS.pdf`, kept nowhere until the user saves it: it
//! is moved into `<folder>\受け取り中` under that name, read, and removed once its tab is open.
//! With "keep in the output folder" set it is renamed `印刷_YYYYMMDD_HHMMSS.pdf`, moved into
//! `<folder>\出力`, and opened from there as a saved file. A print made while the app was closed is
//! found by the first looks after it starts; `install-pdfcraft-printer.ps1` also registers a task
//! that starts the app when a print finishes and the app isn't running.
//!
//! The framework's `FileWatch` reports changes to files the app already knows, not a file that
//! appears, so the intake keeps its own small look; it still tells versions apart with the
//! framework's `FileStamp`.
//!
//! The settings (on or off, and the folder) are kept in `print-intake.json` in the settings
//! folder, beside PdfCraft's own settings rather than in them, so upstream changes to the
//! settings schema don't meet this fork's. Only the Windows desktop app watches; elsewhere, and in
//! tests that don't ask for it, the intake is off and Preferences doesn't show its rows.

use std::fs::{self, File, OpenOptions};
use std::io::{Read as _, Seek as _, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use craft::platform::watch::FileStamp;
use craft::ui::patterns::preferences::{RowKind, RowSpec};

use crate::PdfCraftApp;

/// The folder watched unless Preferences names another.
pub(crate) const DEFAULT_FOLDER: &str = r"C:\PdfCraftPrint";
/// The file the printer's port writes each print to, in the watched folder.
pub(crate) const INCOMING: &str = "incoming.pdf";
/// The folder, inside the watched one, that printed PDFs are moved to and opened from.
pub(crate) const OUTPUT_DIR: &str = "出力";
/// The folder, inside the watched one, a print waits in between being taken and its tab opening.
pub(crate) const RECEIVING_DIR: &str = "受け取り中";
/// The settings file, in the settings folder.
const SETTINGS_FILE: &str = "print-intake.json";
/// How often the worker looks at the incoming file.
const LOOK_EVERY: Duration = Duration::from_secs(1);
/// How much of the end of the file is read to see whether it ends like a whole PDF.
const TAIL: u64 = 1024;
/// The Preferences row keys.
pub(crate) const ROW_ENABLED: &str = "general.print_intake";
pub(crate) const ROW_FOLDER: &str = "general.print_intake_folder";
pub(crate) const ROW_KEEP: &str = "general.print_intake_keep";

/// Japanese in a Japanese interface, English otherwise (the catalog has no entries for this fork's
/// texts), as the tab menu's "Open in new window" does.
fn text(ja: &'static str, en: &'static str) -> &'static str {
    if crate::i18n::current().code() == "ja" { ja } else { en }
}

/// The intake's settings: Preferences ▸ General & Interface, Windows only.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(crate) struct IntakePrefs {
    /// Open printed PDFs automatically.
    pub enabled: bool,
    /// The folder the printer's port writes `incoming.pdf` to.
    pub folder: String,
    /// Save each print in the output folder and open it from there; off: open it unsaved.
    pub keep_in_folder: bool,
}

impl Default for IntakePrefs {
    fn default() -> Self {
        Self { enabled: true, folder: DEFAULT_FOLDER.to_owned(), keep_in_folder: false }
    }
}

impl IntakePrefs {
    /// The folder to watch: the one set, or the default when the field was left empty.
    pub(crate) fn folder_path(&self) -> PathBuf {
        let folder = self.folder.trim();
        PathBuf::from(if folder.is_empty() { DEFAULT_FOLDER } else { folder })
    }
}

/// What a look found: a print moved into the output folder, one moved aside to be opened unsaved,
/// or one that couldn't be moved.
#[derive(Debug)]
pub(crate) enum Found {
    Moved(PathBuf),
    Received(PathBuf),
    Failed { from: PathBuf, error: String },
}

/// Where a taken print goes and what it is called.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Keep {
    /// `出力\印刷_YYYYMMDD_HHMMSS.pdf`, opened as a saved file.
    InOutputFolder,
    /// `受け取り中\YYMMDD_HHMMSS.pdf`, opened unsaved under that name and then removed.
    Nowhere,
}

impl Keep {
    fn of(prefs: &IntakePrefs) -> Self {
        if prefs.keep_in_folder { Self::InOutputFolder } else { Self::Nowhere }
    }

    fn dir(self) -> &'static str {
        match self {
            Self::InOutputFolder => OUTPUT_DIR,
            Self::Nowhere => RECEIVING_DIR,
        }
    }

    /// The file name, without `.pdf`, of a print taken at `now`: 2026-12-22 10:22:30 is
    /// `印刷_20261222_102230` kept, `261222_102230` opened unsaved.
    fn stem(self, now: chrono::NaiveDateTime) -> String {
        match self {
            Self::InOutputFolder => now.format("印刷_%Y%m%d_%H%M%S").to_string(),
            Self::Nowhere => now.format("%y%m%d_%H%M%S").to_string(),
        }
    }

    fn found(self, path: PathBuf) -> Found {
        match self {
            Self::InOutputFolder => Found::Moved(path),
            Self::Nowhere => Found::Received(path),
        }
    }
}

/// One folder's incoming file, looked at again and again: a version is taken once it has been seen
/// unchanged twice and is complete.
#[derive(Default)]
pub(crate) struct Intake {
    /// The version seen at the last look, waiting to be seen unchanged.
    pending: Option<FileStamp>,
    /// The version a move already failed for: reported once, then tried again quietly.
    failed: Option<FileStamp>,
}

impl Intake {
    /// One look at `folder`'s incoming file, keeping a finished print in the output folder. `now`
    /// names a moved file (local time).
    #[cfg(test)]
    pub(crate) fn look(&mut self, folder: &Path, now: chrono::NaiveDateTime) -> Option<Found> {
        self.look_keeping(folder, now, Keep::InOutputFolder)
    }

    /// One look at `folder`'s incoming file; a finished print goes where `keep` says.
    pub(crate) fn look_keeping(&mut self, folder: &Path, now: chrono::NaiveDateTime, keep: Keep) -> Option<Found> {
        let incoming = folder.join(INCOMING);
        let Some(stamp) = FileStamp::at(&incoming).filter(|s| !s.is_empty()) else {
            self.pending = None;
            return None;
        };
        if self.pending != Some(stamp) {
            // Changed since the last look, or seen for the first time: the printer may still be writing.
            self.pending = Some(stamp);
            return None;
        }
        // Unchanged for a whole look. The printer may still hold it open, or have paused mid-file.
        if !finished(&incoming) {
            return None;
        }
        let output = folder.join(keep.dir());
        let moved = fs::create_dir_all(&output).and_then(|()| {
            let target = free_name(&output, &keep.stem(now));
            fs::rename(&incoming, &target).map(|()| target)
        });
        match moved {
            Ok(target) => {
                self.pending = None;
                self.failed = None;
                Some(keep.found(target))
            }
            Err(error) if self.failed != Some(stamp) => {
                self.failed = Some(stamp);
                Some(Found::Failed { from: incoming, error: error.to_string() })
            }
            Err(_) => None,
        }
    }
}

/// Whether the file at `path` is a finished print: no other program has it open, and its last
/// bytes end a whole PDF.
fn finished(path: &Path) -> bool {
    let Ok(mut file) = open_alone(path) else { return false };
    let Ok(len) = file.metadata().map(|m| m.len()) else { return false };
    let mut tail = Vec::new();
    if file.seek(SeekFrom::Start(len.saturating_sub(TAIL))).is_err() || file.read_to_end(&mut tail).is_err() {
        return false;
    }
    tail.windows(5).any(|w| w == b"%%EOF")
}

/// Opens `path` for reading, refused while another program has it open (Windows: no sharing).
#[cfg(windows)]
fn open_alone(path: &Path) -> std::io::Result<File> {
    use std::os::windows::fs::OpenOptionsExt as _;
    OpenOptions::new().read(true).share_mode(0).open(path)
}

#[cfg(not(windows))]
fn open_alone(path: &Path) -> std::io::Result<File> {
    OpenOptions::new().read(true).open(path)
}

/// `<stem>.pdf` in `folder`, or `<stem>_2.pdf` and so on when a print of the same second is there
/// already, so no print replaces another.
fn free_name(folder: &Path, stem: &str) -> PathBuf {
    let mut path = folder.join(format!("{stem}.pdf"));
    let mut n = 2;
    while path.exists() {
        path = folder.join(format!("{stem}_{n}.pdf"));
        n += 1;
    }
    path
}

/// The local time that names a moved print.
fn local_now() -> chrono::NaiveDateTime {
    #[cfg(windows)]
    {
        chrono::Local::now().naive_local()
    }
    #[cfg(not(windows))]
    {
        // Only tests take prints here; UTC names them as well.
        let ms = craft::platform::clock::unix_ms() as i64;
        chrono::DateTime::from_timestamp_millis(ms).map(|t| t.naive_utc()).unwrap_or_default()
    }
}

/// Where the intake's settings are kept: beside PdfCraft's own, in the settings folder.
#[cfg(not(target_arch = "wasm32"))]
fn settings_file() -> Option<PathBuf> {
    crate::settings::resolution().dir.clone().map(|dir| dir.join(SETTINGS_FILE))
}

#[cfg(target_arch = "wasm32")]
fn settings_file() -> Option<PathBuf> {
    // The web keeps no files.
    let _ = SETTINGS_FILE;
    None
}

/// The settings saved at `path`; the defaults when there are none or they can't be read.
fn read_prefs(path: &Path) -> IntakePrefs {
    let Ok(bytes) = fs::read(path) else { return IntakePrefs::default() };
    serde_json::from_slice(&bytes).unwrap_or_default()
}

/// What the worker thread shares with the app.
#[derive(Default)]
struct Shared {
    prefs: Mutex<IntakePrefs>,
    found: Mutex<Vec<Found>>,
}

/// How the intake runs.
#[derive(Default)]
enum Run {
    /// Not at all: the web, other systems, and tests that don't ask for it.
    #[default]
    Off,
    /// A worker thread looks every [`LOOK_EVERY`]; it starts on the first frame, with the context to wake.
    Worker(Option<Arc<Shared>>),
    /// Tests: each frame looks once, on the UI thread.
    #[cfg(test)]
    Inline(Intake),
}

/// The app's side of the intake.
#[derive(Default)]
pub(crate) struct PrintIntake {
    prefs: IntakePrefs,
    /// Where the settings are saved; `None`: not saved (tests).
    settings: Option<PathBuf>,
    run: Run,
}

impl PrintIntake {
    /// The Windows desktop app's intake, with the settings saved in the settings folder; off elsewhere.
    fn desktop() -> Self {
        if !cfg!(windows) {
            return Self::default();
        }
        let settings = settings_file();
        let prefs = settings.as_deref().map(read_prefs).unwrap_or_default();
        Self { prefs, settings, run: Run::Worker(None) }
    }

    /// Tests: an intake that looks once each frame, with `prefs` and no settings file.
    #[cfg(test)]
    pub(crate) fn inline(prefs: IntakePrefs) -> Self {
        Self { prefs, settings: None, run: Run::Inline(Intake::default()) }
    }

    /// Whether this app watches at all (Preferences shows the rows only then).
    pub(crate) fn available(&self) -> bool {
        !matches!(self.run, Run::Off)
    }

    pub(crate) fn prefs(&self) -> &IntakePrefs {
        &self.prefs
    }

    /// Takes `prefs` from Preferences: the worker follows them at its next look, and they are saved.
    fn set_prefs(&mut self, prefs: IntakePrefs) {
        if prefs == self.prefs {
            return;
        }
        self.prefs = prefs;
        if let Run::Worker(Some(shared)) = &self.run
            && let Ok(mut now) = shared.prefs.lock()
        {
            *now = self.prefs.clone();
        }
        if let Some(path) = &self.settings {
            let saved = path.parent().map_or(Ok(()), fs::create_dir_all).and_then(|()| {
                let json = serde_json::to_vec_pretty(&self.prefs).map_err(std::io::Error::other)?;
                fs::write(path, json)
            });
            if let Err(error) = saved {
                log::warn!("could not save the print intake settings: {error}");
            }
        }
    }

    /// What was found since the last frame. Starts the worker on the first call.
    fn take(&mut self, ctx: &egui::Context) -> Vec<Found> {
        match &mut self.run {
            Run::Off => Vec::new(),
            Run::Worker(shared) => {
                let shared = shared.get_or_insert_with(|| start_worker(&self.prefs, ctx));
                shared.found.lock().map(|mut found| std::mem::take(&mut *found)).unwrap_or_default()
            }
            #[cfg(test)]
            Run::Inline(intake) => {
                if !self.prefs.enabled {
                    *intake = Intake::default();
                    return Vec::new();
                }
                intake.look_keeping(&self.prefs.folder_path(), local_now(), Keep::of(&self.prefs)).into_iter().collect()
            }
        }
    }
}

/// Starts the worker thread for `prefs`; it wakes `ctx` when it finds a print and ends once the app is gone.
fn start_worker(prefs: &IntakePrefs, ctx: &egui::Context) -> Arc<Shared> {
    let shared = Arc::new(Shared { prefs: Mutex::new(prefs.clone()), found: Mutex::default() });
    let weak = Arc::downgrade(&shared);
    let ctx = ctx.clone();
    let spawned = std::thread::Builder::new().name("print-intake".into()).spawn(move || {
        let mut intake = Intake::default();
        loop {
            std::thread::sleep(LOOK_EVERY);
            let Some(shared) = weak.upgrade() else { return };
            let prefs = shared.prefs.lock().map(|p| p.clone()).unwrap_or_default();
            if !prefs.enabled {
                intake = Intake::default();
                continue;
            }
            if let Some(found) = intake.look_keeping(&prefs.folder_path(), local_now(), Keep::of(&prefs)) {
                if let Ok(mut queue) = shared.found.lock() {
                    queue.push(found);
                }
                ctx.request_repaint();
            }
        }
    });
    if let Err(error) = spawned {
        log::warn!("could not start watching for printed PDFs: {error}");
    }
    shared
}

/// The Preferences rows for `prefs`, hidden where the app doesn't watch.
pub(crate) fn pref_rows(prefs: &IntakePrefs, available: bool) -> Vec<RowSpec<'_>> {
    vec![
        RowSpec::new(ROW_ENABLED, text("印刷出力を自動で開く", "Open printed PDFs automatically"), RowKind::Bool(prefs.enabled))
            .help(text(
                "「PdfCraftに出力」プリンターで印刷したPDFを、新しいタブで開きます。",
                "Opens what is printed to the \"PdfCraftに出力\" printer in a new tab.",
            ))
            .visible(available),
        RowSpec::new(ROW_KEEP, text("出力フォルダに保存してから開く", "Keep prints in the output folder"), RowKind::Bool(prefs.keep_in_folder))
            .help(text(
                "オン: 出力フォルダに保存してから開きます。オフ: 保存せずに開き、保存時に場所を選びます（名前は 261222_102230 の形）。",
                "On: kept in the output folder, then opened. Off: opened unsaved, named like 261222_102230.",
            ))
            .visible(available),
        RowSpec::new(ROW_FOLDER, text("印刷出力を受け取るフォルダ", "Folder printed PDFs arrive in"), RowKind::Text(prefs.folder.as_str()))
            .help(text(
                "プリンターの出力先（incoming.pdf）があるフォルダです。出力フォルダに保存するときは、この中の「出力」フォルダに移ります。",
                "The folder of the printer's output file (incoming.pdf). Kept PDFs are moved to its 出力 folder.",
            ))
            .visible(available),
    ]
}

impl PdfCraftApp {
    /// The Windows desktop app: watch for printed PDFs (off on other systems).
    pub fn start_print_intake(&mut self) {
        self.print_intake = PrintIntake::desktop();
    }

    /// Preferences: the intake takes these settings and saves them.
    pub(crate) fn set_print_intake_prefs(&mut self, prefs: IntakePrefs) {
        self.print_intake.set_prefs(prefs);
    }

    /// Each pass: open the prints the intake moved, and say so when one couldn't be moved.
    pub(crate) fn print_intake_pass(&mut self, ctx: &egui::Context) {
        for found in self.print_intake.take(ctx) {
            match found {
                #[cfg(not(target_arch = "wasm32"))]
                Found::Moved(path) => {
                    let _ = self.open_path(&path.to_string_lossy());
                }
                #[cfg(not(target_arch = "wasm32"))]
                Found::Received(path) => self.open_received(&path),
                #[cfg(target_arch = "wasm32")]
                Found::Moved(_) | Found::Received(_) => {}
                Found::Failed { from, error } => {
                    let what = text("印刷したPDFを出力フォルダに移せませんでした", "Couldn't move the printed PDF to the output folder");
                    self.notify_error(format!("{what} ({}): {error}", from.display()));
                }
            }
        }
    }
}

impl PdfCraftApp {
    /// Opens the print moved aside to `path` as an unsaved tab named after the file, then removes the
    /// file: the print is kept nowhere until it is saved. A print that can't be read or opened stays.
    #[cfg(not(target_arch = "wasm32"))]
    fn open_received(&mut self, path: &Path) {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let opened = fs::read(path).map_err(|e| e.to_string()).and_then(|bytes| self.open_new_document(&name, Arc::new(bytes)));
        match opened {
            Ok(()) => {
                if let Err(error) = fs::remove_file(path) {
                    log::warn!("could not remove the received print {}: {error}", path.display());
                }
            }
            Err(error) => {
                let what = text("印刷したPDFを開けませんでした", "Couldn't open the printed PDF");
                self.notify_error(format!("{what} ({}): {error}", path.display()));
            }
        }
    }
}

#[cfg(test)]
#[path = "print_intake_tests.rs"]
mod tests;
