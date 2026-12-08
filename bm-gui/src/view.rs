//! Per-composition view state: what is selected, which tab is open, which
//! tracks are muted, the zoom, the master volume, and caches derived from the composition.

use std::collections::HashMap;

use eframe::egui::Color32;
use egui_phosphor::regular;

use crate::config::DividerLimits;
use crate::grid::{PatternGrid, CELL_HEIGHT};
use crate::loader::Loaded;
use crate::palette;

/// Something that can be selected in one of the lists. The `String` is the
/// sample/pattern's **uuid** (the stable reference), not its display id —
/// see `bm_format::model`'s identity doc comment.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Selection {
    #[default]
    None,
    Sample(String),
    Pattern(String),
}

/// The tabs of the list container (B).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ListTab {
    #[default]
    Metadata,
    Samples,
    Patterns,
}

/// A metadata text field that can be edited inline (double-click). `Author`
/// is not a field of its own in the format — it is a UI shortcut for the
/// `others["author"]` entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MetadataField {
    Title,
    Author,
}

/// An inline text edit in progress on the Metadata tab: which field, its
/// draft text (not yet committed to the composition), and whether it still
/// needs to claim keyboard focus (only true the first frame it exists).
pub struct MetadataEdit {
    pub field: MetadataField,
    pub draft: String,
    pub focus_pending: bool,
}

impl MetadataEdit {
    pub fn start(field: MetadataField, current: &str) -> Self {
        Self { field, draft: current.to_string(), focus_pending: true }
    }
}

/// Which sample/pattern `id` label is being edited inline, by **uuid**
/// (the stable reference — see `bm_format::model`'s identity doc comment)
/// rather than a fixed enum variant like `MetadataField`, since there can
/// be any number of samples/patterns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LabelTarget {
    Sample(String),
    Pattern(String),
}

/// An inline edit in progress on a sample/pattern's `id` label — the same
/// mechanism as `MetadataEdit`, kept separate because its "field" is a
/// uuid rather than a fixed enum.
pub struct LabelEdit {
    pub target: LabelTarget,
    pub draft: String,
    pub focus_pending: bool,
}

impl LabelEdit {
    pub fn start(target: LabelTarget, current: &str) -> Self {
        Self { target, draft: current.to_string(), focus_pending: true }
    }
}

/// How tall a track's pattern blocks are drawn, chosen per track.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TrackViewMode {
    /// Small blocks: fewer points per note mark.
    Compact,
    /// The normal size.
    #[default]
    Standard,
    /// Tall blocks, marks as tall as the piano roll in the properties panel.
    Full,
}

impl TrackViewMode {
    pub const ALL: [TrackViewMode; 3] = [TrackViewMode::Compact, TrackViewMode::Standard, TrackViewMode::Full];

    /// Height, in points, of one semitone's note mark in this mode. The
    /// track's row is then sized to fit its widest pitch range at this
    /// height (see `arrangement::track_metrics`).
    pub fn mark_height(self) -> f32 {
        match self {
            TrackViewMode::Compact => 2.0,
            TrackViewMode::Standard => 4.0,
            // Same mark height as a row of the properties panel's piano
            // roll, so "full" reads like a small version of it.
            TrackViewMode::Full => CELL_HEIGHT,
        }
    }

    /// The icon of this mode's button in the track header.
    pub fn icon(self) -> &'static str {
        match self {
            TrackViewMode::Compact => regular::ARROWS_IN_LINE_VERTICAL,
            TrackViewMode::Standard => regular::ARROWS_VERTICAL,
            TrackViewMode::Full => regular::ARROWS_OUT_LINE_VERTICAL,
        }
    }
}

pub const DEFAULT_STEP_WIDTH: f32 = 16.0;
/// Zoom range of the arrangement, in pixels per step.
pub const STEP_WIDTH_RANGE: std::ops::RangeInclusive<f32> = 6.0..=48.0;

pub struct ViewState {
    /// Uuid of the sample selected in the Samples tab (not its display id
    /// — see `bm_format::model`'s identity doc comment).
    pub selected_sample: Option<String>,
    /// Uuid of the pattern selected in the Patterns tab.
    pub selected_pattern: Option<String>,
    pub tab: ListTab,
    /// One flag per track, in arrangement order.
    pub muted: Vec<bool>,
    /// One view mode per track, in arrangement order: how tall its pattern
    /// blocks are drawn.
    pub track_view_modes: Vec<TrackViewMode>,
    /// Horizontal zoom of the arrangement, in pixels per step.
    pub step_width: f32,
    /// Loop playback when it reaches the end.
    pub looping: bool,
    /// Master volume, 0.0..=1.0. Muted means 0.
    pub volume: f32,
    /// The last volume that was not 0: what un-muting goes back to.
    pub last_volume: f32,
    /// Vertical divider: percentage of the window's width taken by C (the
    /// tracks); A + B, the left column, get the rest.
    pub tracks_width_percent: f32,
    /// Horizontal divider: percentage of the left column's height taken by A
    /// (the tabs); B (the properties) gets the rest.
    pub tabs_height_percent: f32,
    /// How far each divider can be dragged (from the schema).
    pub divider_limits: DividerLimits,
    /// One-shot request to scroll the arrangement horizontally to this
    /// offset (used to keep the playback cursor in view).
    pub scroll_to: Option<f32>,
    /// Piano-roll model of each pattern, by pattern **uuid** (not its
    /// display id, so a rename never orphans the cache).
    pub grids: HashMap<String, PatternGrid>,
    /// Color of each sample, by sample **uuid**.
    pub sample_colors: HashMap<String, Color32>,
    /// The composition has edits not yet written to disk (see
    /// `PlayerApp::save`, which clears it).
    pub dirty: bool,
    /// An inline metadata text edit in progress (Title/Author), if any.
    pub editing_metadata: Option<MetadataEdit>,
    /// An inline sample/pattern `id` edit in progress, if any.
    pub editing_label: Option<LabelEdit>,
}

impl ViewState {
    pub fn new(l: &Loaded) -> Self {
        let c = &l.project.composition;
        Self {
            selected_sample: None,
            selected_pattern: None,
            tab: ListTab::default(),
            muted: vec![false; l.timeline.tracks.len()],
            track_view_modes: vec![TrackViewMode::default(); l.timeline.tracks.len()],
            step_width: DEFAULT_STEP_WIDTH,
            looping: false,
            volume: 1.0,
            last_volume: 1.0,
            tracks_width_percent: 75.0,
            tabs_height_percent: 25.0,
            divider_limits: DividerLimits::default(),
            scroll_to: None,
            grids: c
                .patterns
                .iter()
                .map(|p| (p.uuid.clone(), PatternGrid::from_steps(&p.steps)))
                .collect(),
            // A sample's own stored `color` wins when present (it was
            // explicitly picked — see `panels::sample_properties`); a
            // sample that has never had one assigned falls back to the
            // palette, by position, exactly as every sample did before
            // this field existed.
            sample_colors: c
                .samples
                .iter()
                .enumerate()
                .map(|(i, s)| {
                    let color = s
                        .color
                        .as_deref()
                        .and_then(palette::from_hex)
                        .unwrap_or_else(|| palette::sample_color(i));
                    (s.uuid.clone(), color)
                })
                .collect(),
            dirty: false,
            editing_metadata: None,
            editing_label: None,
        }
    }

    /// Selects `selection` in its own tab and opens that tab (`None` clears
    /// both). Each tab keeps its own selection.
    pub fn select(&mut self, selection: Selection) {
        match selection {
            Selection::None => {
                self.selected_sample = None;
                self.selected_pattern = None;
            }
            Selection::Sample(id) => {
                self.selected_sample = Some(id);
                self.tab = ListTab::Samples;
            }
            Selection::Pattern(id) => {
                self.selected_pattern = Some(id);
                self.tab = ListTab::Patterns;
            }
        }
    }

    /// The color of the sample a pattern plays (grey if unknown).
    /// `pattern_uuid` is the pattern's uuid, not its display id.
    pub fn pattern_color(&self, l: &Loaded, pattern_uuid: &str) -> Color32 {
        l.project
            .composition
            .patterns
            .iter()
            .find(|p| p.uuid == pattern_uuid)
            .and_then(|p| self.sample_colors.get(&p.sample))
            .copied()
            .unwrap_or(Color32::GRAY)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::loader::{load_blocking, LoadOutcome};
    use std::path::Path;

    #[test]
    fn track_view_modes_grow_taller_from_compact_to_full() {
        assert!(TrackViewMode::Compact.mark_height() < TrackViewMode::Standard.mark_height());
        assert!(TrackViewMode::Standard.mark_height() < TrackViewMode::Full.mark_height());
        // Every mode has a distinct icon.
        let icons: Vec<&str> = TrackViewMode::ALL.iter().map(|m| m.icon()).collect();
        assert_eq!(icons.len(), 3);
        assert_ne!(icons[0], icons[1]);
        assert_ne!(icons[1], icons[2]);
    }

    #[test]
    fn every_track_starts_unmuted_in_standard_view() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../demos/songs/song1.bm1");
        let LoadOutcome::Loaded(l) = load_blocking(&path) else {
            panic!("demo should load");
        };
        let view = ViewState::new(&l);
        assert_eq!(view.track_view_modes.len(), l.timeline.tracks.len());
        assert!(view.track_view_modes.iter().all(|m| *m == TrackViewMode::Standard));
    }

    #[test]
    fn a_stored_sample_color_wins_over_the_palette_default() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../demos/songs/song1.bm1");
        let LoadOutcome::Loaded(mut l) = load_blocking(&path) else {
            panic!("demo should load");
        };
        // Set a color on the first sample in memory, as
        // `panels::sample_properties` would after a color-picker edit, and
        // clear the second's: the demo file may store colors of its own.
        l.project.composition.samples[0].color = Some("#112233".to_string());
        l.project.composition.samples[1].color = None;
        let view = ViewState::new(&l);

        let colored_uuid = l.project.composition.samples[0].uuid.clone();
        assert_eq!(view.sample_colors[&colored_uuid], Color32::from_rgb(0x11, 0x22, 0x33));

        // A sample with no stored color still falls back to the palette,
        // by its position among the samples.
        let plain_uuid = l.project.composition.samples[1].uuid.clone();
        assert_eq!(view.sample_colors[&plain_uuid], palette::sample_color(1));
    }
}
