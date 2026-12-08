//! Application state and the main UI loop.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError};

use eframe::egui;

use crate::config::{Config, DividerState};
use crate::dialogs::{self, Dialog};
use crate::errors::ErrorLog;
use crate::i18n::{self, t, tf};
use crate::chrome::{self, StatusLine, StatusSliders};
use crate::layout;
use crate::loader::{self, file_name, LoadOutcome, Loaded};
use crate::screenshot::{self, ScreenshotJob};
use crate::splash;
use crate::startup_log;
use crate::transport::Transport;
use crate::view::{self, ViewState};
use crate::widgets;
use crate::arrangement;

enum State {
    Empty,
    Loading {
        path: PathBuf,
        rx: Receiver<LoadOutcome>,
    },
    Ready(Box<Ready>),
    Failed {
        path: PathBuf,
        message: String,
    },
}

/// A composition that is open: what was loaded plus how it is being viewed.
struct Ready {
    loaded: Loaded,
    view: ViewState,
    transport: Transport,
    /// The audio stream's failure has been put in the error log.
    stream_error_logged: bool,
}

/// An action that would discard whatever is open (New, Open, Open recent, a
/// dropped file, Close, Quit) — run right away when there is nothing to
/// lose, or deferred behind [`Dialog::ConfirmDiscard`] when
/// `ViewState::dirty` says there is. See [`PlayerApp::guard`].
enum PendingAction {
    New,
    /// File > Open: the native file dialog is shown only once the guard
    /// clears (no point asking where to open something the user might not
    /// even proceed to open).
    PickAndOpen,
    /// File > Open recent, or a file dropped onto the window: the path is
    /// already known.
    OpenPath(PathBuf),
    Close,
    Quit,
}

/// Frames after which the window is revealed even if it never got ready.
const MAX_STARTUP_FRAMES: u64 = 40;

/// What is left to do before the window is shown.
struct Startup {
    /// Whether it has to be maximized.
    maximize: bool,
    /// The first frame in which it had its final shape.
    ready_at: Option<u64>,
}

pub struct PlayerApp {
    state: State,
    last_title: String,
    /// The modal dialog currently open, if any.
    dialog: Option<Dialog>,
    /// An action waiting on [`Dialog::ConfirmDiscard`]'s answer.
    pending_action: Option<PendingAction>,
    /// The user confirmed quitting, so the next close request goes through.
    quit_confirmed: bool,
    /// The text of the open [`Dialog::Notice`].
    notice: String,
    /// What went wrong, newest first.
    errors: ErrorLog,
    /// The copy of the configuration being edited in Tools > Settings.
    settings_draft: Option<Config>,
    /// Settings and history (`bm-gui.json`).
    config: Config,
    /// Where the configuration is stored; `None` means memory only.
    config_path: Option<PathBuf>,
    /// The configuration changed (window state) and is waiting to be saved.
    config_dirty_since: Option<std::time::Instant>,
    /// `Some` until the window is on screen, see `advance_startup`.
    startup: Option<Startup>,
    /// Developer aid, only set through `BM_GUI_SCREENSHOT`.
    screenshot: Option<ScreenshotJob>,
}

const APP_TITLE: &str = dialogs::PRODUCT;

impl PlayerApp {
    /// `initial` is a composition to open at startup (e.g. from the command line).
    /// `config_path` is where `bm-gui.json` lives (created if missing);
    /// `None` keeps the configuration in memory only.
    pub fn new(ctx: &egui::Context, initial: Option<PathBuf>, config_path: Option<PathBuf>) -> Self {
        chrome::install_icon_font(ctx);
        let mut errors = ErrorLog::default();
        let config = match &config_path {
            Some(path) => {
                let (config, warning) = Config::load_or_create(path);
                if let Some(warning) = warning {
                    eprintln!("{warning}");
                    errors.push(warning);
                }
                config
            }
            None => Config::default().with_defaults(),
        };
        i18n::set_language(config.language());
        let mut app = Self {
            state: State::Empty,
            last_title: String::new(),
            dialog: screenshot::initial_dialog(),
            pending_action: None,
            // The developer screenshot mode closes the window by itself when it
            // is done, without asking.
            quit_confirmed: screenshot::ScreenshotJob::from_env().is_some(),
            notice: String::new(),
            errors,
            settings_draft: None,
            config,
            config_path,
            config_dirty_since: None,
            startup: None,
            screenshot: ScreenshotJob::from_env(),
        };
        if app.dialog == Some(Dialog::Settings) {
            app.settings_draft = Some(app.config.clone());
        }
        if let Some(path) = initial {
            app.open(ctx, path);
        }
        app
    }

    /// Called before the first frame: waits for the file given at startup, if
    /// any, so the window appears with everything in place (the splash covers
    /// the wait).
    pub fn finish_startup(&mut self, maximize: bool) {
        while matches!(self.state, State::Loading { .. }) {
            std::thread::sleep(std::time::Duration::from_millis(10));
            self.poll_loading();
        }
        self.startup = Some(Startup { maximize, ready_at: None });
    }

    /// The window stays out of sight until it has its final shape: it is
    /// maximized after its first frame, drawn at that size, and only then
    /// revealed, as the splash goes away.
    fn advance_startup(&mut self, ctx: &egui::Context) {
        let Some(startup) = &mut self.startup else { return };
        let frame = ctx.cumulative_frame_nr();
        let maximized = ctx.input(|i| i.viewport().maximized);
        startup_log::note(format_args!("frame {frame}, maximized: {maximized:?}"));
        if frame == 1 && startup.maximize {
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(true));
        }
        if frame >= 1 && (!startup.maximize || maximized == Some(true)) {
            startup.ready_at.get_or_insert(frame);
        }
        // Two more frames, so it is painted at its final size. The limit is
        // in case the maximized state is never reported.
        let painted = startup.ready_at.is_some_and(|ready| frame >= ready + 2);
        if painted || frame >= MAX_STARTUP_FRAMES {
            splash::close();
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            self.startup = None;
            startup_log::note("startup finished");
        }
        ctx.request_repaint();
    }

    /// Starts loading `path` in the background, replacing whatever is open.
    fn open(&mut self, ctx: &egui::Context, path: PathBuf) {
        let rx = loader::spawn_load(path.clone(), ctx.clone());
        self.state = State::Loading { path, rx };
    }

    /// Moves a finished background load into the state. If the loading
    /// thread died without answering (e.g. it panicked), the app reports a
    /// failure instead of showing "Loading…" forever.
    fn poll_loading(&mut self) {
        let State::Loading { path, rx } = &self.state else {
            return;
        };
        let mut opened = None;
        let next = match rx.try_recv() {
            Ok(LoadOutcome::Loaded(loaded)) => {
                opened = Some(path.clone());
                let mut view = ViewState::new(&loaded);
                let dividers = self.config.dividers();
                // The stored positions are already within the schema's limits
                // (`with_defaults`), but clamp anyway.
                let limits = view.divider_limits;
                view.tracks_width_percent = (dividers.tracks_width_percent as f32)
                    .clamp(limits.tracks_width.min, limits.tracks_width.max);
                view.tabs_height_percent = (dividers.tabs_height_percent as f32)
                    .clamp(limits.tabs_height.min, limits.tabs_height.max);
                if let Some(volume) = screenshot::initial_volume() {
                    view.volume = volume;
                }
                if let Some((selection, tab)) = screenshot::initial_selection() {
                    view.select(screenshot::by_uuid(selection, &loaded.project.composition));
                    view.tab = tab;
                }
                startup_log::note("composition read; preparing the audio");
                let transport = Transport::new(&loaded);
                startup_log::note("audio ready");
                if let Some(issue) = transport.error() {
                    self.errors.push(tf("transport.no_audio", &[("reason", &issue.text())]));
                }
                let preview = screenshot::initial_preview()
                    .map(|s| screenshot::by_uuid(s, &loaded.project.composition));
                match preview {
                    Some(view::Selection::Sample(id)) => transport.preview_sample(&id),
                    Some(view::Selection::Pattern(id)) => transport.preview_pattern(&id),
                    _ => {}
                }
                if let Some(seconds) = screenshot::initial_play_at() {
                    transport.seek(seconds);
                    transport.play();
                }
                State::Ready(Box::new(Ready {
                    loaded: *loaded,
                    view,
                    transport,
                    stream_error_logged: false,
                }))
            }
            Ok(LoadOutcome::Failed { path, message }) => {
                self.errors.push(tf(
                    "status.could_not_open",
                    &[("file", &file_name(&path)), ("message", &message)],
                ));
                State::Failed { path, message }
            }
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => {
                let message = t("error.loader_stopped").to_string();
                self.errors.push(tf(
                    "status.could_not_open",
                    &[("file", &file_name(path)), ("message", &message)],
                ));
                State::Failed { path: path.clone(), message }
            }
        };
        self.state = next;
        if let Some(path) = opened {
            self.remember(&path);
        }
    }

    /// File > New: asks where to create a blank composition (metadata
    /// only, no samples/patterns/tracks yet — validation allows that, see
    /// `bm_format::validate`), writes it, then opens it the same way
    /// File > Open would.
    fn new_file(&mut self, ctx: &egui::Context) {
        let mut dialog = rfd::FileDialog::new()
            .set_title(t("file.new_title"))
            .add_filter(t("file.open_filter"), &["bm1"])
            .set_file_name(t("file.new_default_name"));
        if let Some(dir) = dialog_dir(&self.config) {
            dialog = dialog.set_directory(dir);
        }
        let Some(path) = dialog.save_file() else { return };
        let project = bm_project::Project {
            path: path.clone(),
            composition: blank_composition(),
            declared_files: std::collections::HashMap::new(),
            source: bm_project::SampleSource::Disk,
        };
        match bm_project::save(&project) {
            Ok(()) => self.open(ctx, path),
            Err(err) => {
                self.errors.push(tf("file.new_failed", &[("error", &err.to_string())]));
            }
        }
    }

    /// File > Save: writes the open composition back to its own path.
    /// Silent on success (nothing to say — this is meant to be routine);
    /// a failure goes to the error log. A no-op unless `can_save` (see the
    /// menu bar) would have enabled it — in particular, a composition
    /// opened from a `.bmz` cannot be saved this way (its samples live only
    /// inside the archive, not as loose files); use Export > Package for
    /// that instead. Returns whether the composition was written.
    fn save(&mut self) -> bool {
        let State::Ready(ready) = &mut self.state else { return false };
        if !matches!(ready.loaded.project.source, bm_project::SampleSource::Disk) {
            return false;
        }
        match bm_project::save(&ready.loaded.project) {
            Ok(()) => {
                ready.view.dirty = false;
                true
            }
            Err(err) => {
                self.errors.push(tf("file.save_failed", &[("error", &err.to_string())]));
                false
            }
        }
    }

    /// File > Save As: asks for a new location, writes the open
    /// composition there, and re-targets it as the current file (so a
    /// later Save writes there too). Same restriction as `save` regarding
    /// where the composition came from.
    fn save_as(&mut self) {
        let State::Ready(ready) = &self.state else { return };
        if !matches!(ready.loaded.project.source, bm_project::SampleSource::Disk) {
            return;
        }
        let mut dialog = rfd::FileDialog::new()
            .set_title(t("file.save_as_title"))
            .add_filter(t("file.open_filter"), &["bm1"])
            .set_file_name(file_name(&ready.loaded.project.path));
        if let Some(dir) = dialog_dir(&self.config) {
            dialog = dialog.set_directory(dir);
        }
        let Some(path) = dialog.save_file() else { return };

        let State::Ready(ready) = &mut self.state else { return };
        match bm_project::save_as(&mut ready.loaded.project, path.clone()) {
            Ok(()) => {
                ready.view.dirty = false;
                self.remember(&path);
            }
            Err(err) => {
                self.errors.push(tf("file.save_failed", &[("error", &err.to_string())]));
            }
        }
    }

    /// Tools > Export > WAV: asks where to save and writes the composition's
    /// full mix, then reports the result in a dialog.
    fn export_wav(&mut self) {
        let State::Ready(ready) = &self.state else { return };
        let Some(session) = &ready.loaded.session else { return };
        let mut dialog = rfd::FileDialog::new()
            .set_title(t("export.title"))
            .add_filter(t("export.filter"), &["wav"])
            .set_file_name(export_file_name(&ready.loaded.project.path));
        if let Some(dir) = dialog_dir(&self.config) {
            dialog = dialog.set_directory(dir);
        }
        let Some(path) = dialog.save_file() else { return };
        match write_export(session, &path) {
            // A success is reported in a dialog; a failure goes to the log.
            Ok(()) => {
                self.notice = tf("export.done", &[("path", &path.display().to_string())]);
                self.dialog = Some(Dialog::Notice);
            }
            Err(err) => {
                self.errors.push(tf("export.failed", &[("error", &err.to_string())]));
            }
        }
    }

    /// Tools > Export > Package: asks where to save and writes the open
    /// composition and every sample it can read into a `.bmz`, then reports
    /// the result (including any sample that had to be skipped) in a
    /// dialog. Unlike `export_wav`, this works even without a valid audio
    /// session: packaging only copies files, it does not decode audio.
    fn export_package(&mut self) {
        let State::Ready(ready) = &self.state else { return };
        let mut dialog = rfd::FileDialog::new()
            .set_title(t("package.title"))
            .add_filter(t("package.filter"), &["bmz"])
            .set_file_name(package_file_name(&ready.loaded.project.path));
        if let Some(dir) = dialog_dir(&self.config) {
            dialog = dialog.set_directory(dir);
        }
        let Some(path) = dialog.save_file() else { return };
        match bm_project::write_package(&ready.loaded.project, &path) {
            Ok(report) if report.skipped.is_empty() => {
                self.notice = tf("package.done", &[("path", &path.display().to_string())]);
                self.dialog = Some(Dialog::Notice);
            }
            Ok(report) => {
                self.notice = tf(
                    "package.done_skipped",
                    &[
                        ("path", &path.display().to_string()),
                        ("count", &report.skipped.len().to_string()),
                    ],
                );
                self.dialog = Some(Dialog::Notice);
            }
            Err(err) => {
                self.errors.push(tf("package.failed", &[("error", &err.to_string())]));
            }
        }
    }

    /// Adds a successfully opened composition to the history and saves it.
    fn remember(&mut self, path: &std::path::Path) {
        let absolute = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
        self.config.record_opened(&absolute.to_string_lossy());
        self.save_config();
    }

    fn save_config(&mut self) {
        self.config_dirty_since = None;
        if let Some(config_path) = &self.config_path {
            if let Err(e) = self.config.save(config_path) {
                eprintln!("could not save {}: {e}", config_path.display());
                self.errors.push(tf(
                    "error.config_save",
                    &[("path", &config_path.display().to_string()), ("error", &e.to_string())],
                ));
            }
        }
    }

    /// Keeps the divider positions of the open composition in the
    /// configuration (saved by `track_window`'s delayed write).
    fn track_dividers(&mut self) {
        let State::Ready(r) = &self.state else { return };
        let now = DividerState {
            tracks_width_percent: r.view.tracks_width_percent.round() as i32,
            tabs_height_percent: r.view.tabs_height_percent.round() as i32,
        };
        if now != self.config.dividers() {
            self.config.set_dividers(&now);
            self.config_dirty_since = Some(std::time::Instant::now());
        }
    }

    /// Keeps the window state in the configuration and saves it shortly
    /// after the last change (so dragging or resizing does not write on
    /// every frame).
    fn track_window(&mut self, ctx: &egui::Context) {
        const SAVE_DELAY: std::time::Duration = std::time::Duration::from_millis(600);

        let (maximized, minimized, outer, inner) = ctx.input(|i| {
            let v = i.viewport();
            (v.maximized, v.minimized, v.outer_rect, v.inner_rect)
        });
        // Nothing to learn while minimized (positions are meaningless then),
        // before the system has reported the window, or while starting, when
        // it is not maximized yet.
        if minimized == Some(true) || self.startup.is_some() {
            return;
        }
        if let Some(maximized) = maximized {
            let mut state = self.config.window();
            state.maximized = maximized;
            // Only a restored window's geometry is worth remembering.
            if !maximized {
                if let Some(inner) = inner {
                    state.width = (inner.width().round() as i32).max(200);
                    state.height = (inner.height().round() as i32).max(150);
                }
                if let Some(outer) = outer {
                    state.position = Some((outer.min.x.round() as i32, outer.min.y.round() as i32));
                }
            }
            if state != self.config.window() {
                self.config.set_window(&state);
                self.config_dirty_since = Some(std::time::Instant::now());
            }
        }
        if let Some(since) = self.config_dirty_since {
            if since.elapsed() >= SAVE_DELAY {
                self.save_config();
            } else {
                ctx.request_repaint_after(SAVE_DELAY);
            }
        }
    }

    fn window_title(&self) -> String {
        match &self.state {
            State::Ready(r) => {
                let mark = if r.view.dirty { "*" } else { "" };
                format!("{}{mark} - {APP_TITLE}", r.loaded.project.composition.metadata.title)
            }
            _ => APP_TITLE.to_string(),
        }
    }

    /// Any composition open at all, regardless of where it came from —
    /// enough for Close, and for packaging (which only copies files, it
    /// needs no decoded audio, so it works even with missing samples).
    fn has_composition(&self) -> bool {
        matches!(&self.state, State::Ready(_))
    }

    /// Save/Save As write a plain `.bm1`; a composition opened from a
    /// `.bmz` has its samples only inside that archive, not as loose files
    /// a `.bm1` could point back to, so they stay disabled for it
    /// (Export > Package is the equivalent for that case).
    fn can_save(&self) -> bool {
        matches!(
            &self.state,
            State::Ready(r) if matches!(r.loaded.project.source, bm_project::SampleSource::Disk)
        )
    }

    /// The open composition has edits not yet written to disk.
    fn is_dirty(&self) -> bool {
        matches!(&self.state, State::Ready(r) if r.view.dirty)
    }

    /// Runs `action` right away if there is nothing to lose (`!is_dirty()`),
    /// otherwise defers it behind [`Dialog::ConfirmDiscard`] — see
    /// [`PendingAction`].
    fn guard(&mut self, ctx: &egui::Context, action: PendingAction) {
        if self.is_dirty() {
            self.pending_action = Some(action);
            self.dialog = Some(Dialog::ConfirmDiscard);
        } else {
            self.run_action(ctx, action);
        }
    }

    /// File > Quit, or the window's close button: the same dirty-aware
    /// guard as New/Open/Close, except the "nothing to lose" case still
    /// asks a plain "are you sure you want to quit?"
    /// ([`Dialog::ConfirmQuit`]) rather than proceeding silently, unlike
    /// the others — quitting always gets a confirmation of some kind.
    fn request_quit(&mut self) {
        if self.is_dirty() {
            self.pending_action = Some(PendingAction::Quit);
            self.dialog = Some(Dialog::ConfirmDiscard);
        } else {
            self.dialog = Some(Dialog::ConfirmQuit);
        }
    }

    /// What the answer to [`Dialog::ConfirmDiscard`] does. Save writes the
    /// composition *before* the deferred action, which only runs if that
    /// worked: otherwise the composition stays open, still unsaved, and the
    /// reason is in the error log. Discard just runs the action.
    fn resolve_discard(&mut self, ctx: &egui::Context, choice: dialogs::DiscardChoice) {
        let Some(action) = self.pending_action.take() else { return };
        if choice == dialogs::DiscardChoice::Save && !self.save() {
            return;
        }
        self.run_action(ctx, action);
    }

    fn run_action(&mut self, ctx: &egui::Context, action: PendingAction) {
        match action {
            PendingAction::New => self.new_file(ctx),
            PendingAction::PickAndOpen => {
                if let Some(path) = pick_file(&self.config) {
                    self.open(ctx, path);
                }
            }
            PendingAction::OpenPath(path) => self.open(ctx, path),
            PendingAction::Close => self.state = State::Empty,
            PendingAction::Quit => {
                self.quit_confirmed = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }
}

/// What the status bar shows for a state.
fn status_of(state: &State) -> StatusLine<'_> {
    match state {
        State::Empty => StatusLine::Empty,
        State::Loading { path, .. } => StatusLine::Loading(borrowed_file_name(path)),
        State::Failed { path, .. } => StatusLine::Failed(borrowed_file_name(path)),
        State::Ready(r) => StatusLine::Ready(&r.loaded),
    }
}

/// The file name of `path` as a borrowed `&str` (lossy fallback to the whole
/// path), without allocating on every frame.
fn borrowed_file_name(path: &std::path::Path) -> &str {
    path.file_name()
        .and_then(|n| n.to_str())
        .or_else(|| path.to_str())
        .unwrap_or("?")
}

fn dropped_path(ctx: &egui::Context) -> Option<PathBuf> {
    ctx.input(|i| i.raw.dropped_files.first().map(|f| f.path().to_path_buf()))
}

/// Space asks for play/pause, unless a text field has the focus: there it is
/// just a character being typed.
fn play_pause_requested(ctx: &egui::Context) -> bool {
    !ctx.text_edit_focused() && ctx.input(|i| i.key_pressed(egui::Key::Space))
}

/// The folder file dialogs start in: the `path` setting, when it names a
/// folder that exists.
fn dialog_dir(config: &Config) -> Option<PathBuf> {
    config.files_path().map(PathBuf::from).filter(|p| p.is_dir())
}

fn pick_file(config: &Config) -> Option<PathBuf> {
    let mut dialog = rfd::FileDialog::new()
        .set_title(t("file.open_title"))
        .add_filter(t("file.open_filter"), &["bm1", "bmz"]);
    if let Some(dir) = dialog_dir(config) {
        dialog = dialog.set_directory(dir);
    }
    dialog.pick_file()
}

/// File > New's starting point: valid (see `bm_format::validate`) but
/// empty — no samples, patterns or tracks yet.
fn blank_composition() -> bm_format::Composition {
    bm_format::Composition {
        metadata: bm_format::Metadata {
            version: bm_format::CURRENT_FORMAT_VERSION.to_string(),
            title: t("file.default_title").to_string(),
            bpm: 120,
            steps_per_beat: 4,
            others: Vec::new(),
        },
        samples: Vec::new(),
        patterns: Vec::new(),
        arrangement: bm_format::Arrangement { tracks: Vec::new() },
    }
}

/// The file name a composition's export starts with: its own name with a
/// `.wav` extension.
fn export_file_name(composition: &Path) -> String {
    let stem = composition
        .file_stem()
        .map_or_else(|| "export".to_string(), |s| s.to_string_lossy().into_owned());
    format!("{stem}.wav")
}

/// The file name a composition's package starts with: its own name with a
/// `.bmz` extension.
fn package_file_name(composition: &Path) -> String {
    let stem = composition
        .file_stem()
        .map_or_else(|| "package".to_string(), |s| s.to_string_lossy().into_owned());
    format!("{stem}.bmz")
}

/// Renders nothing new: writes the composition's full mix (the same audio
/// `bm export --wav` writes) to `path`.
fn write_export(session: &bm_session::Session, path: &Path) -> Result<(), bm_wav::WavError> {
    bm_wav::write_wav_multi(path, &session.master, bm_render::OUTPUT_SAMPLE_RATE, session.channels)
}

impl eframe::App for PlayerApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        i18n::set_language(screenshot::language_override().unwrap_or_else(|| self.config.language()));
        // Applied every frame (cheap, and idempotent when unchanged) so a
        // change in Tools > Settings takes effect immediately, no restart.
        ctx.set_theme(self.config.theme());
        self.advance_startup(&ctx);

        if screenshot::icon_mode() {
            // Developer aid: just the icon glyph, white on black, filling the window.
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE.fill(egui::Color32::BLACK))
                .show(ui, |ui| {
                    let rect = ui.max_rect();
                    ui.painter().text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        egui_phosphor::regular::FILE_AUDIO,
                        egui::FontId::proportional(rect.height().min(rect.width()) * 0.9),
                        egui::Color32::WHITE,
                    );
                });
            if let Some(job) = &mut self.screenshot {
                job.tick(&ctx);
            }
            return;
        }
        if let Some(path) = dropped_path(&ctx) {
            self.guard(&ctx, PendingAction::OpenPath(path));
        }
        self.poll_loading();
        if let Some(job) = &mut self.screenshot {
            job.tick(&ctx);
        }
        // The window's close button asks for the same confirmation as
        // File > Quit.
        if ctx.input(|i| i.viewport().close_requested()) && !self.quit_confirmed {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.request_quit();
        }
        if self.screenshot.is_some() && screenshot::keep_errors_empty() {
            self.errors.clear();
        }
        self.track_dividers();
        self.track_window(&ctx);

        // Space toggles play/pause; keep the engine in step with the view.
        let mut stream_error = false;
        if let State::Ready(r) = &mut self.state {
            if r.transport.has_stream_error() && !r.stream_error_logged {
                r.stream_error_logged = true;
                stream_error = true;
            }
            if play_pause_requested(&ctx) {
                r.transport.toggle_play();
            }
            r.transport.sync(&r.view);
            if r.transport.is_playing() || r.transport.any_preview_playing() {
                ctx.request_repaint();
            }
        }

        if stream_error {
            self.errors.push(t("error.stream"));
        }

        let mut actions = chrome::MenuActions::default();
        let recent: Vec<&str> = self.config.last_opened.iter().map(|e| e.value.as_str()).collect();
        let can_export = matches!(&self.state, State::Ready(r) if r.loaded.session.is_some());
        let has_composition = self.has_composition();
        let can_save = self.can_save();
        egui::Panel::top("menu_bar").frame(layout::compact(ui)).show(ui, |ui| {
            actions = chrome::menu_bar(ui, &recent, can_export, has_composition, can_save, has_composition);
        });

        // The footer, the full width of the window. (The transport is not
        // here: it sits under the tracks, see `layout`.)
        let errors = &self.errors;
        let mut open_errors = false;
        egui::Panel::bottom("status_bar").frame(layout::compact(ui)).show(ui, |ui| {
            open_errors = match &mut self.state {
                State::Ready(r) => {
                    let Ready { loaded, view, .. } = &mut **r;
                    let sliders = StatusSliders {
                        volume: &mut view.volume,
                        last_volume: &mut view.last_volume,
                        zoom: &mut view.step_width,
                    };
                    chrome::status_bar(ui, &StatusLine::Ready(loaded), Some(sliders), errors)
                }
                other => chrome::status_bar(ui, &status_of(other), None, errors),
            };
        });
        if open_errors {
            self.dialog = Some(Dialog::Errors);
        }

        // No margin around the whole layout: each panel inside has its own.
        let container = egui::Frame::central_panel(ui.style()).inner_margin(egui::Margin::ZERO);
        egui::CentralPanel::default().frame(container).show(ui, |ui| match &mut self.state {
            State::Empty => chrome::empty_state(ui),
            State::Loading { path, .. } => chrome::loading_state(ui, &file_name(path)),
            State::Failed { path, message } => {
                chrome::failed_state(ui, &file_name(path), message)
            }
            State::Ready(ready) => {
                let Ready { loaded, view, transport, .. } = &mut **ready;
                // Left column (tabs over properties), tracks and, under
                // them, the transport, with their dividers.
                let scopes = transport.track_scopes_multi(widgets::scope_points(arrangement::LEFT_WIDTH));
                let tempo_committed = layout::show(ui, loaded, view, transport, &scopes);
                if tempo_committed {
                    // bpm/steps per beat just changed: the timeline, the
                    // rendered audio and the playback engine all depend on
                    // tempo, so re-derive them the same way opening the
                    // file would (see `loader::rebuild`) — the view (tab,
                    // selection, mute flags, zoom) is untouched. Rebuilding
                    // the engine loses its position and playing state (a
                    // fresh one always starts paused at 0), so both are
                    // captured first and restored after — in *steps*, not
                    // seconds, so the cursor stays on the same beat instead
                    // of drifting by however much the tempo just changed.
                    let was_playing = transport.is_playing();
                    let step_position = transport.position_seconds() / loaded.seconds_per_step.max(f64::EPSILON);

                    *loaded = loader::rebuild(loaded.project.clone());
                    *transport = Transport::new(loaded);

                    transport.seek(step_position * loaded.seconds_per_step);
                    if was_playing {
                        transport.play();
                    }
                }
            }
        });

        if actions.dialog.is_some() {
            self.dialog = actions.dialog;
            if self.dialog == Some(Dialog::Settings) {
                self.settings_draft = Some(self.config.clone());
            }
        }

        // Everything that can *set* `self.dialog` (New/Open/.../Quit, via
        // `guard`/`request_quit`) runs before `dialogs::show` below, so a
        // dialog one of them just opened is already the one that gets
        // rendered this same frame — not one frame late, which would only
        // show up on whatever later interaction happened to repaint next
        // (easy to read as "nothing happened" if none did).
        if actions.new {
            self.guard(&ctx, PendingAction::New);
        }
        if let Some(path) = actions.open_path.take() {
            self.guard(&ctx, PendingAction::OpenPath(path));
        }
        if actions.open {
            self.guard(&ctx, PendingAction::PickAndOpen);
        }
        if actions.save {
            self.save();
        }
        if actions.save_as {
            self.save_as();
        }
        if actions.close {
            self.guard(&ctx, PendingAction::Close);
        }
        if actions.export_wav {
            self.export_wav();
        }
        if actions.export_package {
            self.export_package();
        }
        if actions.quit {
            self.request_quit();
        }

        let confirming_discard = self.dialog == Some(Dialog::ConfirmDiscard);
        let can_save = self.can_save();
        let outcome = dialogs::show(
            &ctx,
            &mut self.dialog,
            &mut self.settings_draft,
            &self.notice,
            &mut self.errors,
            can_save,
        );
        if confirming_discard && self.dialog.is_none() && outcome.discard.is_none() {
            // Cancel, Esc or a click outside: forget the deferred action.
            self.pending_action = None;
        }
        if outcome.quit {
            self.quit_confirmed = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if let Some(edited) = outcome.settings {
            self.config.adopt_user_settings(&edited);
            self.save_config();
        }
        if let Some(choice) = outcome.discard {
            self.resolve_discard(&ctx, choice);
        }

        let title = self.window_title();
        if title != self.last_title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.last_title = title;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    use std::time::{Duration, Instant};

    fn demo() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../demos/songs/song1.bm1")
    }

    /// Polls until the background load finishes (or fails the test).
    fn wait_until_loaded(app: &mut PlayerApp) {
        let deadline = Instant::now() + Duration::from_secs(20);
        while matches!(app.state, State::Loading { .. }) {
            assert!(Instant::now() < deadline, "load did not finish in time");
            std::thread::sleep(Duration::from_millis(10));
            app.poll_loading();
        }
    }

    #[test]
    fn starts_empty_and_titled_with_the_app_name() {
        let app = PlayerApp::new(&egui::Context::default(), None, None);
        assert!(matches!(app.state, State::Empty));
        assert_eq!(app.window_title(), "bit-music bm-gui");
    }

    #[test]
    fn opening_the_demo_ends_up_ready_with_the_composition_title() {
        let mut app = PlayerApp::new(&egui::Context::default(), Some(demo()), None);
        assert!(matches!(app.state, State::Loading { .. }));
        wait_until_loaded(&mut app);
        assert!(matches!(app.state, State::Ready(_)));
        assert_eq!(app.window_title(), "Demo - bit-music bm-gui");
        // A successful open goes into the history; a failed one does not.
        assert_eq!(app.config.last_opened.len(), 1);
        assert!(app.config.last_opened[0].key.ends_with("song1.bm1"));
    }

    #[test]
    fn a_loader_thread_that_dies_ends_up_failed_instead_of_loading_forever() {
        let mut app = PlayerApp::new(&egui::Context::default(), None, None);
        let (tx, rx) = std::sync::mpsc::channel::<LoadOutcome>();
        drop(tx); // the thread went away without answering
        app.state = State::Loading {
            path: "song.bm1".into(),
            rx,
        };
        app.poll_loading();
        assert!(matches!(&app.state, State::Failed { message, .. } if message.contains("unexpectedly")));
    }

    #[test]
    fn opening_a_missing_file_ends_up_failed() {
        let mut app = PlayerApp::new(&egui::Context::default(), Some("/no/such/file.bm1".into()), None);
        wait_until_loaded(&mut app);
        assert!(matches!(app.state, State::Failed { .. }));
        assert_eq!(app.window_title(), "bit-music bm-gui");
        assert!(app.config.last_opened.is_empty());
    }

    #[test]
    fn the_export_writes_the_full_mix_that_bm_export_writes() {
        let mut app = PlayerApp::new(&egui::Context::default(), Some(demo()), None);
        wait_until_loaded(&mut app);
        let State::Ready(ready) = &app.state else { panic!("the demo should be open") };
        let session = ready.loaded.session.as_ref().expect("the demo has audio");

        let dir = std::env::temp_dir().join(format!("bm-gui-export-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(export_file_name(&ready.loaded.project.path));
        assert_eq!(path.file_name().unwrap(), "song1.wav");

        write_export(session, &path).unwrap();
        let back = bm_wav::load_wav_multi(&path).unwrap();
        assert_eq!(back.sample_rate, bm_render::OUTPUT_SAMPLE_RATE);
        assert_eq!(back.channels(), session.channels);
        assert_eq!(back.data.len(), session.master.len());
        assert!(back.data.iter().any(|v| *v != 0.0));
    }

    #[test]
    fn a_packaged_composition_reopens_with_the_same_title_and_samples() {
        let mut app = PlayerApp::new(&egui::Context::default(), Some(demo()), None);
        wait_until_loaded(&mut app);
        let State::Ready(ready) = &app.state else { panic!("the demo should be open") };

        let dir = std::env::temp_dir().join(format!("bm-gui-package-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(package_file_name(&ready.loaded.project.path));
        assert_eq!(path.file_name().unwrap(), "song1.bmz");

        let report = bm_project::write_package(&ready.loaded.project, &path).unwrap();
        assert!(report.skipped.is_empty());

        let mut reopened = PlayerApp::new(&egui::Context::default(), Some(path), None);
        wait_until_loaded(&mut reopened);
        let State::Ready(reopened_ready) = &reopened.state else { panic!(".bmz should reopen") };
        assert_eq!(
            reopened_ready.loaded.project.composition.metadata.title,
            ready.loaded.project.composition.metadata.title
        );
        assert_eq!(reopened_ready.loaded.sample_reports.len(), ready.loaded.sample_reports.len());
        assert!(reopened_ready.loaded.session.is_some());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn blank_composition_is_empty_but_structurally_valid() {
        let c = blank_composition();
        assert!(c.samples.is_empty());
        assert!(c.patterns.is_empty());
        assert!(c.arrangement.tracks.is_empty());
        assert_eq!(c.metadata.version, bm_format::CURRENT_FORMAT_VERSION);
        assert!(bm_format::validate::validate(&c).is_ok());
    }

    #[test]
    fn save_writes_the_open_composition_back_to_its_own_path() {
        let dir = std::env::temp_dir().join(format!("bm-gui-save-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("song.bm1");
        std::fs::copy(demo(), &path).unwrap();

        let mut app = PlayerApp::new(&egui::Context::default(), Some(path.clone()), None);
        wait_until_loaded(&mut app);
        assert!(matches!(app.state, State::Ready(_)));

        app.save();

        let reloaded = bm_project::load(&path).unwrap();
        std::fs::remove_dir_all(&dir).ok();
        assert_eq!(reloaded.composition.metadata.title, "Demo");
        // Declared paths must stay relative, not get baked in as resolved.
        let kick = reloaded.composition.samples.iter().find(|s| s.id == "kick").unwrap();
        assert!(!Path::new(&reloaded.declared_files[&kick.uuid]).is_absolute());
    }

    #[test]
    fn save_is_a_no_op_for_a_composition_opened_from_a_bmz() {
        let mut app = PlayerApp::new(&egui::Context::default(), Some(demo()), None);
        wait_until_loaded(&mut app);
        let State::Ready(ready) = &app.state else { panic!("the demo should be open") };

        let dir = std::env::temp_dir().join(format!("bm-gui-save-bmz-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let bmz_path = dir.join("song.bmz");
        bm_project::write_package(&ready.loaded.project, &bmz_path).unwrap();

        let mut app = PlayerApp::new(&egui::Context::default(), Some(bmz_path.clone()), None);
        wait_until_loaded(&mut app);
        assert!(matches!(app.state, State::Ready(_)));

        let before = std::fs::read(&bmz_path).unwrap();
        app.save();
        let after = std::fs::read(&bmz_path).unwrap();
        std::fs::remove_dir_all(&dir).ok();
        assert_eq!(before, after, "save() must not touch a .bmz-sourced project");
    }

    #[test]
    fn guard_runs_the_action_immediately_when_nothing_is_dirty() {
        let mut app = PlayerApp::new(&egui::Context::default(), Some(demo()), None);
        wait_until_loaded(&mut app);
        assert!(!app.is_dirty());

        let ctx = egui::Context::default();
        app.guard(&ctx, PendingAction::Close);

        assert!(matches!(app.state, State::Empty), "nothing to lose: it should just run");
        assert!(app.dialog.is_none());
        assert!(app.pending_action.is_none());
    }

    #[test]
    fn guard_defers_behind_confirm_discard_when_dirty() {
        let mut app = PlayerApp::new(&egui::Context::default(), Some(demo()), None);
        wait_until_loaded(&mut app);
        let State::Ready(ready) = &mut app.state else { panic!("demo should be open") };
        ready.view.dirty = true;

        let ctx = egui::Context::default();
        app.guard(&ctx, PendingAction::Close);

        assert!(matches!(app.state, State::Ready(_)), "the action must not run yet");
        assert_eq!(app.dialog, Some(Dialog::ConfirmDiscard));
        assert!(matches!(app.pending_action, Some(PendingAction::Close)));
    }

    #[test]
    fn request_quit_asks_a_plain_confirmation_when_not_dirty() {
        let mut app = PlayerApp::new(&egui::Context::default(), Some(demo()), None);
        wait_until_loaded(&mut app);
        app.request_quit();
        assert_eq!(app.dialog, Some(Dialog::ConfirmQuit));
        assert!(app.pending_action.is_none());
    }

    #[test]
    fn request_quit_defers_behind_confirm_discard_when_dirty() {
        let mut app = PlayerApp::new(&egui::Context::default(), Some(demo()), None);
        wait_until_loaded(&mut app);
        let State::Ready(ready) = &mut app.state else { panic!("demo should be open") };
        ready.view.dirty = true;

        app.request_quit();

        assert_eq!(app.dialog, Some(Dialog::ConfirmDiscard));
        assert!(matches!(app.pending_action, Some(PendingAction::Quit)));
    }

    #[test]
    fn resolving_discard_runs_the_pending_action_without_saving() {
        let dir = std::env::temp_dir().join(format!("bm-gui-guard-discard-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("song.bm1");
        std::fs::copy(demo(), &path).unwrap();

        let mut app = PlayerApp::new(&egui::Context::default(), Some(path.clone()), None);
        wait_until_loaded(&mut app);
        {
            let State::Ready(ready) = &mut app.state else { panic!("should be open") };
            ready.view.dirty = true;
            ready.loaded.project.composition.metadata.title = "Edited".to_string();
        }
        let ctx = egui::Context::default();
        app.guard(&ctx, PendingAction::Close);
        assert_eq!(app.dialog, Some(Dialog::ConfirmDiscard));

        app.resolve_discard(&ctx, dialogs::DiscardChoice::Discard);

        assert!(matches!(app.state, State::Empty));
        let on_disk = bm_project::load(&path).unwrap();
        std::fs::remove_dir_all(&dir).ok();
        assert_eq!(on_disk.composition.metadata.title, "Demo", "discard must not save the edit");
    }

    #[test]
    fn resolving_save_writes_the_edit_before_running_the_pending_action() {
        let dir = std::env::temp_dir().join(format!("bm-gui-guard-save-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("song.bm1");
        std::fs::copy(demo(), &path).unwrap();

        let mut app = PlayerApp::new(&egui::Context::default(), Some(path.clone()), None);
        wait_until_loaded(&mut app);
        {
            let State::Ready(ready) = &mut app.state else { panic!("should be open") };
            ready.view.dirty = true;
            ready.loaded.project.composition.metadata.title = "Edited".to_string();
        }
        let ctx = egui::Context::default();
        app.guard(&ctx, PendingAction::Close);

        app.resolve_discard(&ctx, dialogs::DiscardChoice::Save);

        assert!(matches!(app.state, State::Empty));
        let on_disk = bm_project::load(&path).unwrap();
        std::fs::remove_dir_all(&dir).ok();
        assert_eq!(on_disk.composition.metadata.title, "Edited", "save must persist the edit first");
    }

    #[test]
    fn a_failed_save_keeps_the_composition_open_and_unsaved() {
        let mut app = PlayerApp::new(&egui::Context::default(), Some(demo()), None);
        wait_until_loaded(&mut app);
        {
            let State::Ready(ready) = &mut app.state else { panic!("should be open") };
            ready.view.dirty = true;
            // A folder that does not exist: writing there fails.
            ready.loaded.project.path = std::env::temp_dir().join("bm-gui-no-such-folder/song.bm1");
        }
        let ctx = egui::Context::default();
        app.guard(&ctx, PendingAction::Close);

        app.resolve_discard(&ctx, dialogs::DiscardChoice::Save);

        assert!(matches!(app.state, State::Ready(_)), "nothing may be discarded");
        assert!(app.is_dirty());
        assert!(app.pending_action.is_none());
        assert!(app.errors.latest().is_some(), "the failure is reported");
    }

    #[test]
    fn space_is_not_play_pause_while_typing() {
        let ctx = egui::Context::default();
        let mut text = String::new();
        let mut frame = |focus: bool| {
            let space = egui::Event::Key {
                key: egui::Key::Space,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Default::default(),
            };
            let raw = egui::RawInput { events: vec![space], ..Default::default() };
            let mut requested = false;
            let mut output = ctx.run_ui(raw, |ui| {
                requested = play_pause_requested(ui.ctx());
                let field = ui.text_edit_singleline(&mut text);
                if focus {
                    field.request_focus();
                }
            });
            output.textures_delta.clear();
            requested
        };

        assert!(frame(false), "no text field has the focus");
        frame(true);
        assert!(!frame(true), "the space is being typed");
    }

    #[test]
    fn the_window_is_maximized_hidden_and_revealed_once_painted_at_that_size() {
        use egui::ViewportCommand::{Focus, Maximized};

        let ctx = egui::Context::default();
        let mut app = PlayerApp::new(&ctx, None, None);
        app.finish_startup(true);
        // Returns the commands sent and whether the startup is still going on.
        let mut frame = |maximized: bool| {
            let mut raw = egui::RawInput::default();
            raw.viewports.entry(egui::ViewportId::ROOT).or_default().maximized = Some(maximized);
            let mut output = ctx.run_ui(raw, |ui| app.advance_startup(ui.ctx()));
            output.textures_delta.clear();
            let commands = output.viewport_output[&egui::ViewportId::ROOT].commands.clone();
            (commands, app.startup.is_some())
        };

        let (first, starting) = frame(false);
        assert!(!first.contains(&Maximized(true)) && starting);
        let (second, starting) = frame(false);
        assert!(second.contains(&Maximized(true)) && starting);
        // The system takes a while to report it: nothing is revealed yet.
        assert!(frame(false).1);
        assert!(frame(true).1);
        assert!(frame(true).1);
        let (revealed, starting) = frame(true);
        assert!(revealed.contains(&Focus) && !starting);
    }

    #[test]
    fn startup_waits_for_the_file_it_was_given() {
        let demo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../demos/songs/song1.bm1");
        let mut app = PlayerApp::new(&egui::Context::default(), Some(demo), None);
        app.finish_startup(false);
        assert!(matches!(app.state, State::Ready(_)));
    }

    #[test]
    fn dialogs_start_in_the_configured_folder_only_if_it_exists() {
        let mut config = Config::default().with_defaults();
        // Unset by default: the system chooses.
        assert_eq!(dialog_dir(&config), None);
        config.set(crate::config::PATH, serde_json::Value::from(std::env::temp_dir().to_string_lossy().to_string()));
        assert_eq!(dialog_dir(&config), Some(std::env::temp_dir()));
        config.set(crate::config::PATH, serde_json::Value::from("  "));
        assert_eq!(dialog_dir(&config), None);
    }

    #[test]
    fn the_language_setting_changes_the_interface_language() {
        let mut app = PlayerApp::new(&egui::Context::default(), None, None);
        assert_eq!(i18n::language(), i18n::Lang::English);
        app.config.set(crate::config::LANG, serde_json::Value::from("SPANISH"));
        i18n::set_language(app.config.language());
        assert_eq!(t("menu.file"), "Archivo");
        i18n::set_language(i18n::Lang::English);
    }
}
