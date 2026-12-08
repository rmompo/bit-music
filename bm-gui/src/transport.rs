//! The transport ribbon (play, pause, stop, loop, position) and the thin
//! wrapper over the playback engine that drives it.
//!
//! [`Transport`] owns the `bm-playback` engine when there is audio to play
//! and an output device to play it on; otherwise it stays unavailable (with
//! the reason) and the controls are disabled instead of the app failing.

use bm_playback::Engine;
use bm_render::render_pattern_multi;
use bm_dsp::AudioBuffer;
use eframe::egui::{self, Color32, RichText};
use egui_phosphor::regular;

use crate::fmt;
use crate::widgets::IconButton;
use crate::i18n::t;
use crate::loader::{Loaded, SessionIssue};
use crate::view::ViewState;

/// `uuid` is a sample's **uuid**, not its display id — preview keys must
/// stay stable across an id rename, since nothing about renaming a label
/// should ever need to rebuild the audio engine.
fn sample_key(uuid: &str) -> String {
    format!("sample:{uuid}")
}

/// The same as [`sample_key`], for a pattern uuid.
fn pattern_key(uuid: &str) -> String {
    format!("pattern:{uuid}")
}

pub struct Transport {
    engine: Option<Engine>,
    /// Keys (`sample:<id>` / `pattern:<id>`), in the order of the engine's previews.
    preview_ids: Vec<String>,
    /// Each track's own channel count, before it was upmixed to sit
    /// alongside every other track in the mix (parallel to the engine's
    /// tracks) — see [`bm_render::TrackBuffer::native_channels`]. A scope
    /// truncates to this so a mono track shows one trace, not several
    /// identical copies of it just because something else plays alongside
    /// it in stereo.
    track_channels: Vec<u16>,
    error: Option<SessionIssue>,
}

impl Transport {
    /// Opens the output device for the composition's rendered tracks.
    pub fn new(l: &Loaded) -> Self {
        let Some(session) = &l.session else {
            return Self::unavailable(l.session_error.clone().unwrap_or(SessionIssue::NoAudio));
        };
        // Previews: every sample as it is, and every pattern rendered on
        // its own (with the composition's tempo), each at its own sample's
        // channel count — not forced mono, and not the whole session's
        // shared width, so e.g. a mono pattern's preview stays genuinely
        // mono even in a composition that also has a stereo one.
        let c = &l.project.composition;
        let mut preview_ids: Vec<String> = Vec::new();
        let mut previews: Vec<AudioBuffer> = Vec::new();
        for s in &c.samples {
            if let Some(audio) = session.samples.get(&s.uuid) {
                preview_ids.push(sample_key(&s.uuid));
                previews.push(audio.clone());
            }
        }
        for p in &c.patterns {
            let channels = session.samples.get(&p.sample).map_or(1, AudioBuffer::channels);
            if let Some(audio) =
                render_pattern_multi(p, &c.samples, &session.samples, l.seconds_per_step, channels)
            {
                preview_ids.push(pattern_key(&p.uuid));
                previews.push(audio);
            }
        }
        let track_channels: Vec<u16> = session.tracks.iter().map(|t| t.native_channels).collect();
        match Engine::with_previews(session.tracks.iter().map(|t| &t.audio), &previews) {
            Ok(engine) => Self {
                engine: Some(engine),
                preview_ids,
                track_channels,
                error: None,
            },
            Err(err) => Self::unavailable(SessionIssue::Other(err.to_string())),
        }
    }

    fn unavailable(reason: SessionIssue) -> Self {
        Self {
            engine: None,
            preview_ids: Vec::new(),
            track_channels: Vec::new(),
            error: Some(reason),
        }
    }

    pub fn available(&self) -> bool {
        self.engine.is_some()
    }

    /// `true` if the audio stream reported an error (e.g. the device was
    /// unplugged).
    pub fn has_stream_error(&self) -> bool {
        self.engine.as_ref().is_some_and(Engine::has_stream_error)
    }

    /// Why playback is unavailable, if it is.
    pub fn error(&self) -> Option<&SessionIssue> {
        self.error.as_ref()
    }

    pub fn is_playing(&self) -> bool {
        self.engine.as_ref().is_some_and(Engine::is_playing)
    }

    pub fn position_seconds(&self) -> f64 {
        self.engine.as_ref().map_or(0.0, Engine::position_seconds)
    }

    pub fn duration_seconds(&self) -> f64 {
        self.engine.as_ref().map_or(0.0, Engine::duration_seconds)
    }

    /// The playback position for drawing the cursor; `None` when there is
    /// no engine.
    pub fn playhead(&self) -> Option<f64> {
        self.engine.as_ref().map(Engine::position_seconds)
    }

    pub fn play(&self) {
        if let Some(e) = &self.engine {
            e.play();
        }
    }

    pub fn pause(&self) {
        if let Some(e) = &self.engine {
            e.pause();
        }
    }

    pub fn stop(&self) {
        if let Some(e) = &self.engine {
            e.stop();
        }
    }

    pub fn toggle_play(&self) {
        if self.is_playing() {
            self.pause();
        } else {
            self.play();
        }
    }

    pub fn seek(&self, seconds: f64) {
        if let Some(e) = &self.engine {
            e.seek_seconds(seconds);
        }
    }

    /// Whether sample `uuid` can be played on its own.
    pub fn can_preview_sample(&self, uuid: &str) -> bool {
        self.can_preview(&sample_key(uuid))
    }

    /// Whether pattern `uuid` can be played on its own.
    pub fn can_preview_pattern(&self, uuid: &str) -> bool {
        self.can_preview(&pattern_key(uuid))
    }

    /// Plays sample `uuid` once, at its original pitch, on top of the
    /// transport (which is not touched).
    pub fn preview_sample(&self, uuid: &str) {
        self.preview(&sample_key(uuid));
    }

    /// Plays pattern `uuid` once from its start, on top of the transport.
    pub fn preview_pattern(&self, uuid: &str) {
        self.preview(&pattern_key(uuid));
    }

    /// Whether sample `uuid` is sounding as a preview right now.
    pub fn is_previewing_sample(&self, uuid: &str) -> bool {
        self.is_previewing(&sample_key(uuid))
    }

    /// Whether pattern `uuid` is sounding as a preview right now.
    pub fn is_previewing_pattern(&self, uuid: &str) -> bool {
        self.is_previewing(&pattern_key(uuid))
    }

    /// Whether any preview is sounding (the UI keeps repainting so its
    /// play buttons come back when it ends).
    pub fn any_preview_playing(&self) -> bool {
        self.engine.as_ref().is_some_and(Engine::any_preview_playing)
    }

    fn is_previewing(&self, key: &str) -> bool {
        match (&self.engine, self.preview_ids.iter().position(|p| p == key)) {
            (Some(e), Some(i)) => e.is_preview_playing(i),
            _ => false,
        }
    }

    /// Oscilloscope values (`points` of them) for sample `uuid` while its
    /// preview sounds, one trace per channel (a mono sample still comes
    /// back with exactly one); empty otherwise.
    pub fn preview_scope_sample_multi(&self, uuid: &str, points: usize) -> Vec<Vec<f32>> {
        self.preview_scope_multi(&sample_key(uuid), points)
    }

    /// The same for a pattern uuid.
    pub fn preview_scope_pattern_multi(&self, uuid: &str, points: usize) -> Vec<Vec<f32>> {
        self.preview_scope_multi(&pattern_key(uuid), points)
    }

    /// One oscilloscope trace per channel, per track, while the transport
    /// plays (empty for a track that is muted, or when nothing plays; a
    /// mono track still comes back with exactly one trace).
    pub fn track_scopes_multi(&self, points: usize) -> Vec<Vec<Vec<f32>>> {
        match &self.engine {
            Some(e) => (0..e.track_count())
                .map(|i| {
                    let mut scope = e.track_scope_multi(i, points);
                    // The engine reports up to the *mix's* shared channel
                    // count (every track was upmixed to it internally); cut
                    // back to this track's own, so a mono track still shows
                    // one trace even when it plays alongside a stereo one.
                    let native = self.track_channels.get(i).copied().unwrap_or(scope.len() as u16);
                    scope.truncate(native.max(1) as usize);
                    scope
                })
                .collect(),
            None => Vec::new(),
        }
    }

    fn preview_scope_multi(&self, key: &str, points: usize) -> Vec<Vec<f32>> {
        match (&self.engine, self.preview_ids.iter().position(|p| p == key)) {
            (Some(e), Some(i)) => e.preview_scope_multi(i, points),
            _ => Vec::new(),
        }
    }

    fn can_preview(&self, key: &str) -> bool {
        self.engine.is_some() && self.preview_ids.iter().any(|p| p == key)
    }

    fn preview(&self, key: &str) {
        if let (Some(e), Some(i)) = (&self.engine, self.preview_ids.iter().position(|p| p == key)) {
            e.play_preview(i);
        }
    }

    /// Pushes the view's mute flags, loop setting and volume to the engine.
    pub fn sync(&self, view: &ViewState) {
        if let Some(e) = &self.engine {
            for (i, muted) in view.muted.iter().enumerate() {
                e.set_muted(i, *muted);
            }
            e.set_looping(view.looping);
            e.set_volume(view.volume);
        }
    }
}

/// The transport ribbon: play/pause toggle, stop, loop, `elapsed / total`, and
/// a position slider over the whole song.
pub fn show(ui: &mut egui::Ui, transport: &Transport, view: &mut ViewState) {
    let colors = ButtonColors::for_theme(ui.visuals().dark_mode);
    ui.horizontal(|ui| {
        let playing = transport.is_playing();
        let available = transport.available();

        // Play/pause and stop are one group (tight spacing); loop is its
        // own, set apart with the normal spacing plus a bit more.
        let normal_spacing = ui.spacing().item_spacing.x;
        ui.spacing_mut().item_spacing.x = 2.0;

        // One toggle: shows what a click will do. It goes back to "play"
        // by itself when playback stops or reaches the end.
        let (icon, color, tip) = if playing {
            (regular::PAUSE, colors.pause, t("transport.pause"))
        } else {
            (regular::PLAY, colors.play, t("transport.play"))
        };
        let toggle = ui
            .add_enabled(available, IconButton::new(icon).color(color))
            .on_hover_text(tip);
        if toggle.clicked() {
            transport.toggle_play();
        }
        let stop = ui
            .add_enabled(available, IconButton::new(regular::STOP).color(colors.stop))
            .on_hover_text(t("transport.stop"));
        if stop.clicked() {
            transport.stop();
        }

        ui.spacing_mut().item_spacing.x = normal_spacing;
        ui.add_space(4.0);
        ui.add_enabled_ui(available, |ui| {
            let looping = ui
                .add(IconButton::new(regular::REPEAT).selected(view.looping))
                .on_hover_text(t("transport.loop"));
            if looping.clicked() {
                view.looping = !view.looping;
            }
        });

        ui.add_space(8.0);
        let position = transport.position_seconds();
        let duration = transport.duration_seconds();
        ui.label(RichText::new(time_label(position, duration)).monospace());

        // Without audio the slider is there but disabled; the reason is in
        // the error log (see the footer).
        let mut value = position;
        ui.spacing_mut().slider_width = (ui.available_width() - 12.0).max(60.0);
        let response = ui.add_enabled(
            available,
            egui::Slider::new(&mut value, 0.0..=duration.max(0.001)).show_value(false),
        );
        if response.changed() {
            transport.seek(value);
        }
    });
}

/// Icon colors of the playback buttons: green play (also the one of each
/// sample and pattern row), yellow pause, red stop.
pub struct ButtonColors {
    pub play: Color32,
    pause: Color32,
    stop: Color32,
}

impl ButtonColors {
    /// Darker on the light theme, where a bright yellow would hardly show.
    pub fn for_theme(dark: bool) -> Self {
        if dark {
            Self {
                play: Color32::from_rgb(90, 200, 110),
                pause: Color32::from_rgb(240, 200, 60),
                stop: Color32::from_rgb(235, 85, 85),
            }
        } else {
            Self {
                play: Color32::from_rgb(30, 140, 60),
                pause: Color32::from_rgb(180, 130, 0),
                stop: Color32::from_rgb(200, 45, 45),
            }
        }
    }
}

/// `00:03.2 / 00:08.6`.
pub fn time_label(position: f64, duration: f64) -> String {
    format!("{} / {}", fmt::duration_mmss(position), fmt::duration_mmss(duration))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::loader::{load_blocking, LoadOutcome};
    use std::path::Path;

    fn demo() -> Box<Loaded> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../demos/songs/song1.bm1");
        match load_blocking(&path) {
            LoadOutcome::Loaded(l) => l,
            LoadOutcome::Failed { message, .. } => panic!("demo failed to load: {message}"),
        }
    }

    #[test]
    fn time_label_shows_elapsed_over_total() {
        assert_eq!(time_label(3.2, 8.58), "00:03.2 / 00:08.6");
    }

    #[test]
    fn availability_and_error_are_always_consistent() {
        // Whether this machine has an audio device or not, the transport
        // must be either usable or carry the reason it is not.
        let l = demo();
        let t = Transport::new(&l);
        assert_eq!(t.available(), t.error().is_none());
        if t.available() {
            assert!(t.duration_seconds() > 2.0);
            assert_eq!(t.position_seconds(), 0.0);
            assert!(!t.is_playing());
        } else {
            assert_eq!(t.playhead(), None);
        }
    }

    #[test]
    fn a_composition_without_audio_gives_an_unavailable_transport() {
        let mut l = demo();
        l.session = None;
        l.session_error = Some(SessionIssue::SamplesUnusable);
        let t = Transport::new(&l);
        assert!(!t.available());
        assert_eq!(t.error(), Some(&SessionIssue::SamplesUnusable));
        // Controls are safe no-ops.
        t.play();
        t.toggle_play();
        t.seek(1.0);
        assert!(!t.is_playing());
    }

    #[test]
    fn the_ribbon_draws_available_or_not_without_panicking() {
        let l = demo();
        let mut view = ViewState::new(&l);
        let t = Transport::new(&l);
        egui::__run_test_ui(|ui| show(ui, &t, &mut view));

        let mut no_audio = demo();
        no_audio.session = None;
        let t = Transport::new(&no_audio);
        egui::__run_test_ui(|ui| show(ui, &t, &mut view));
    }
}
