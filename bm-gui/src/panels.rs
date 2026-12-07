//! The top row of the window: B (tabs Metadata / Samples / Patterns) and C
//! (properties of whatever is selected in B or in the arrangement).

use eframe::egui::{self, Color32, RichText, Sense, Stroke, StrokeKind, Vec2};
use egui_phosphor::regular;

use crate::fmt;
use crate::i18n::{t, tf};
use crate::grid;
use crate::loader::Loaded;
use crate::palette;
use crate::transport::Transport;
use crate::widgets::{icon_label, icon_weak_label, paint_scope_multi, scope_points, IconButton, ICON_BUTTON_SIZE};
use crate::view::{LabelEdit, LabelTarget, ListTab, MetadataEdit, MetadataField, ViewState};

/// The `metadata.others` key the Author row is a UI shortcut for — not a
/// format field of its own (see `bm_format::model::Metadata`).
const AUTHOR_KEY: &str = "author";

pub const OK_COLOR: Color32 = Color32::from_rgb(90, 190, 110);
pub const ERR_COLOR: Color32 = Color32::from_rgb(230, 90, 90);

/// Minimum width of the key column in property tables, so tables stacked
/// in one panel line their values up.
pub const MIN_KEY_WIDTH: f32 = 130.0;

fn scroll(ui: &mut egui::Ui, id: &str, add: impl FnOnce(&mut egui::Ui)) {
    egui::ScrollArea::vertical()
        .id_salt(id)
        .auto_shrink([false, false])
        .show(ui, add);
}

/// A property row: an icon (full strength) and its key (weakened) in the
/// first column, the value in the second — see `widgets::icon_weak_label`
/// for why the icon isn't simply prepended to the key text (that would
/// weaken it along with the key). Every property row in the app has an
/// icon now, so this is the only row helper left (no plain, icon-less
/// `row` anymore).
fn icon_row(ui: &mut egui::Ui, icon: &str, key: &str, value: impl Into<String>) {
    icon_weak_label(ui, icon, key);
    ui.label(value.into());
    ui.end_row();
}

fn chip(ui: &mut egui::Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
    ui.painter().rect_filled(rect, 2.0, color);
}

/// The `others` entry an Author row reads, if any — `set_author`'s
/// counterpart. Production code reads it straight off `others` instead
/// (see `others_properties`, which already has the entry in hand while
/// iterating); this exists for tests that just want the current value.
#[cfg(test)]
fn author_of(others: &[bm_format::KeyValue]) -> String {
    others.iter().find(|kv| kv.key == AUTHOR_KEY).map(|kv| kv.value.clone()).unwrap_or_default()
}

/// Replaces the `others["author"]` entry with `value`, or removes it if
/// `value` is blank (an empty author is "unspecified", not a stored empty
/// string).
fn set_author(others: &mut Vec<bm_format::KeyValue>, value: &str) {
    others.retain(|kv| kv.key != AUTHOR_KEY);
    if !value.trim().is_empty() {
        others.push(bm_format::KeyValue { key: AUTHOR_KEY.to_string(), value: value.to_string() });
    }
}

/// A label/value row where double-clicking the value turns it into an
/// inline text editor: Enter or clicking away commits, Escape cancels.
/// Returns the newly committed text, on the frame it was committed.
fn editable_text_row(
    ui: &mut egui::Ui,
    icon: &str,
    key: &str,
    value: &str,
    field: MetadataField,
    editing: &mut Option<MetadataEdit>,
) -> Option<String> {
    icon_weak_label(ui, icon, key);
    let mut committed = None;
    match editing {
        Some(edit) if edit.field == field => {
            let response = ui.text_edit_singleline(&mut edit.draft);
            if edit.focus_pending {
                response.request_focus();
                edit.focus_pending = false;
            }
            if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                *editing = None; // cancel: discard the draft
            } else if response.lost_focus() {
                committed = Some(edit.draft.clone()); // Enter, Tab, or a click elsewhere
                *editing = None;
            }
        }
        _ => {
            // Looks like a text input (so it reads as editable at a
            // glance), but locked: `interactive(false)` gives it the
            // disabled/noninteractive styling and makes it insensitive to
            // clicks on its own, so a separate `Sense::click()` region
            // over the same rect is what actually catches the
            // double-click that unlocks it.
            let mut shown = value.to_string();
            let locked = ui.add(egui::TextEdit::singleline(&mut shown).interactive(false));
            let unlock = ui.interact(locked.rect, locked.id.with("locked"), Sense::click());
            if unlock.double_clicked() {
                *editing = Some(MetadataEdit::start(field, value));
            }
        }
    }
    ui.end_row();
    committed
}

/// The same double-click-to-edit mechanism as `editable_text_row`, for a
/// sample/pattern's `id` label. Separate from it because an id edit must
/// be validated before it can commit — blank, or already used by another
/// sample/pattern — since `id` must stay unique within its own list (a
/// duplicate would make the file fail to reopen: `bm_format::validate`
/// rejects it). `is_taken` checks a candidate id against every *other*
/// sample/pattern (never this one, so keeping the current value, or
/// editing and reverting, is always valid). An invalid draft is shown in
/// `ERR_COLOR` and does not commit: `lost_focus` (Tab, Enter, a click
/// elsewhere) leaves the editor open instead of closing it, so the user
/// can fix it or back out with Escape; it simply stops holding focus
/// until they click back into it.
fn editable_id_row(
    ui: &mut egui::Ui,
    icon: &str,
    key: &str,
    value: &str,
    target: LabelTarget,
    editing: &mut Option<LabelEdit>,
    is_taken: impl Fn(&str) -> bool,
) -> Option<String> {
    icon_weak_label(ui, icon, key);
    let mut committed = None;
    match editing {
        Some(edit) if edit.target == target => {
            let candidate = edit.draft.trim().to_string();
            let invalid = candidate.is_empty() || is_taken(&candidate);
            let mut text_edit = egui::TextEdit::singleline(&mut edit.draft);
            if invalid {
                text_edit = text_edit.text_color(ERR_COLOR);
            }
            let response = ui.add(text_edit);
            if edit.focus_pending {
                response.request_focus();
                edit.focus_pending = false;
            }
            if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                *editing = None; // cancel: discard the draft
            } else if response.lost_focus() {
                if invalid {
                    // Stay in edit mode (just without focus) so the user
                    // can fix it or press Escape; nothing commits.
                } else {
                    committed = Some(candidate);
                    *editing = None;
                }
            }
        }
        _ => {
            // Same locked-looking-but-editable pattern as `editable_text_row`.
            let mut shown = value.to_string();
            let locked = ui.add(egui::TextEdit::singleline(&mut shown).interactive(false));
            let unlock = ui.interact(locked.rect, locked.id.with("locked"), Sense::click());
            if unlock.double_clicked() {
                *editing = Some(LabelEdit::start(target, value));
            }
        }
    }
    ui.end_row();
    committed
}

/// Side of one swatch in the basic palette, and of the locked chip shown
/// in the row itself — big enough to pick out comfortably with a mouse,
/// without turning the row into something taller than the others.
const COLOR_SWATCH_SIZE: f32 = 18.0;

/// Size of the manual hue strip (the picker's only "free choice" control).
const HUE_STRIP_SIZE: Vec2 = Vec2::new(8.0 * (COLOR_SWATCH_SIZE + 4.0) - 4.0, 20.0);
/// How many solid-color slices the hue strip is drawn as — a cheap
/// approximation of a smooth gradient, plenty for picking "roughly this
/// hue" rather than an exact value.
const HUE_STRIP_STEPS: usize = 48;
/// Saturation/value the hue strip picks at, fixed: this is "which hue",
/// not a full HSV picker — there is deliberately no brightness control.
const HUE_STRIP_SATURATION: f32 = 0.65;
const HUE_STRIP_VALUE: f32 = 0.9;

/// The basic picker's palette: one row of `palette::SAMPLE_COLORS`
/// swatches — the app's own small, fixed set, not egui's full HSV/hex
/// picker. Clicking one returns it. Split out on its own so it's
/// independently testable: whatever `Ui` it's given, the first swatch is
/// always the first thing drawn in it.
fn basic_color_picker(ui: &mut egui::Ui, color: Color32) -> Option<Color32> {
    let mut picked = None;
    ui.horizontal(|ui| {
        for basic in palette::SAMPLE_COLORS {
            let (rect, response) = ui.allocate_exact_size(Vec2::splat(COLOR_SWATCH_SIZE), Sense::click());
            ui.painter().rect_filled(rect, 3.0, basic);
            if basic == color {
                ui.painter().rect_stroke(rect, 3.0, Stroke::new(2.0, Color32::WHITE), StrokeKind::Inside);
            }
            if response.clicked() {
                picked = Some(basic);
            }
        }
    });
    picked
}

/// The picker's manual area: a single hue strip (click or drag to pick
/// any hue, at a fixed saturation/value) — the "something beyond the
/// fixed palette" without a full HSV square, RGB/hex input or alpha.
/// Also independently testable: the strip is the first (and only) thing
/// drawn in whatever `Ui` it's given.
fn hue_strip(ui: &mut egui::Ui) -> Option<Color32> {
    let (rect, response) = ui.allocate_exact_size(HUE_STRIP_SIZE, Sense::click_and_drag());
    let step_w = rect.width() / HUE_STRIP_STEPS as f32;
    for i in 0..HUE_STRIP_STEPS {
        let h = i as f32 / HUE_STRIP_STEPS as f32;
        let x0 = rect.left() + i as f32 * step_w;
        let slice = egui::Rect::from_min_max(
            egui::pos2(x0, rect.top()),
            egui::pos2(x0 + step_w, rect.bottom()),
        );
        ui.painter().rect_filled(slice, 0.0, palette::hsv_to_rgb(h, HUE_STRIP_SATURATION, HUE_STRIP_VALUE));
    }
    ui.painter().rect_stroke(rect, 2.0, ui.visuals().widgets.noninteractive.bg_stroke, StrokeKind::Inside);

    if !response.clicked() && !response.dragged() {
        return None;
    }
    response.interact_pointer_pos().map(|pos| {
        let t = ((pos.x - rect.left()) / rect.width()).clamp(0.0, 1.0);
        palette::hsv_to_rgb(t, HUE_STRIP_SATURATION, HUE_STRIP_VALUE)
    })
}

/// The picker popup's content: the basic palette, then a separator, then
/// the manual hue strip. Deliberately nothing else — no alpha, no
/// RGB/hex input, no separate brightness slider.
fn color_picker_popup(ui: &mut egui::Ui, color: Color32) -> Option<Color32> {
    let mut picked = basic_color_picker(ui, color);
    ui.separator();
    if let Some(c) = hue_strip(ui) {
        picked = Some(c);
    }
    picked
}

/// A color row: a swatch that opens [`color_picker_popup`] in a small
/// popup on double-click — the same mechanism egui's own
/// `color_edit_button_srgba` uses (anchored under the swatch, closes on
/// Escape or a click outside it), just triggered by a double-click
/// instead of a single one, and with a deliberately smaller picker.
/// Picking a color (palette swatch or hue strip) applies it and closes
/// the popup immediately. Returns the newly picked color, on the frame
/// it was picked.
fn editable_color_row(ui: &mut egui::Ui, icon: &str, key: &str, color: Color32) -> Option<Color32> {
    icon_weak_label(ui, icon, key);
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(COLOR_SWATCH_SIZE), Sense::click());
    ui.painter().rect_filled(rect, 3.0, color);
    ui.painter().rect_stroke(rect, 3.0, ui.visuals().widgets.noninteractive.bg_stroke, StrokeKind::Inside);

    let popup_id = egui::Popup::default_response_id(&response);
    let picked = egui::Popup::from_response(&response)
        .open_memory(response.double_clicked().then_some(egui::SetOpenCommand::Toggle))
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| color_picker_popup(ui, color))
        .and_then(|r| r.inner);
    if picked.is_some() {
        // A pick inside the popup isn't "elsewhere", so it wouldn't
        // otherwise close it (see `PopupCloseBehavior::CloseOnClickOutside`).
        egui::Popup::close_id(ui.ctx(), popup_id);
    }

    ui.end_row();
    picked
}

/// The Metadata tab: composition metadata. Title, BPM and Steps per beat
/// are editable; format version, seconds per step and length stay
/// read-only (a compatibility guard, and two values computed from the
/// others). Author — not a field of its own, see `others_properties` — is
/// edited from the Properties panel instead, alongside the rest of
/// `others`. Returns whether bpm/steps-per-beat were just committed (mouse
/// released or focus lost after a change) — the signal the caller uses to
/// re-derive the timeline/session/transport, since those depend on tempo.
pub fn metadata(ui: &mut egui::Ui, l: &mut Loaded, view: &mut ViewState) -> bool {
    let seconds_per_step = l.seconds_per_step;
    let total_steps = l.timeline.total_steps;
    let duration = l.duration_seconds();
    let mut text_committed = false;
    let mut tempo_committed = false;
    let m = &mut l.project.composition.metadata;

    egui::Grid::new("metadata_grid")
        .num_columns(2)
        .min_col_width(MIN_KEY_WIDTH)
        .spacing([12.0, 4.0])
        .show(ui, |ui| {
            if let Some(new_title) = editable_text_row(
                ui,
                regular::MUSIC_NOTE,
                t("meta.title"),
                &m.title,
                MetadataField::Title,
                &mut view.editing_metadata,
            ) {
                m.title = new_title;
                text_committed = true;
            }

            icon_row(ui, regular::SEAL, t("meta.format_version"), m.version.clone());

            icon_weak_label(ui, regular::METRONOME, t("meta.bpm"));
            let bpm = ui.add(egui::Slider::new(&mut m.bpm, 20..=300));
            tempo_committed |= bpm.drag_stopped() || bpm.lost_focus();
            ui.end_row();

            icon_weak_label(ui, regular::STAIRS, t("meta.steps_per_beat"));
            let spb = ui.add(egui::Slider::new(&mut m.steps_per_beat, 4..=32).step_by(4.0));
            tempo_committed |= spb.drag_stopped() || spb.lost_focus();
            ui.end_row();

            icon_row(ui, regular::CLOCK_COUNTDOWN, t("meta.seconds_per_step"), format!("{seconds_per_step:.3}"));
            icon_row(
                ui,
                regular::APPROXIMATE_EQUALS,
                t("meta.length"),
                tf(
                    "meta.length_value",
                    &[("steps", &total_steps.to_string()), ("duration", &fmt::duration_mmss(duration))],
                ),
            );
        });

    view.dirty |= text_committed || tempo_committed;
    tempo_committed
}

/// Properties while the Metadata tab is open: the `others` key/value pairs.
/// `author` is the one entry editable here (the same double-click text
/// edit as Title/BPM/... on the Metadata tab — it used to also have its
/// own row there, which just showed the same value twice; now it lives
/// only here, alongside the rest of `others`).
/// `others`, alphabetical by key — display order only, does not touch the
/// stored order (and so does not touch the `.bm1` file either).
fn sorted_others(others: &[bm_format::KeyValue]) -> Vec<&bm_format::KeyValue> {
    let mut sorted: Vec<&bm_format::KeyValue> = others.iter().collect();
    sorted.sort_by(|a, b| a.key.cmp(&b.key));
    sorted
}

fn others_properties(ui: &mut egui::Ui, l: &mut Loaded, view: &mut ViewState) {
    let others = &l.project.composition.metadata.others;
    if others.is_empty() {
        ui.label(RichText::new(t("meta.no_others")).weak());
        return;
    }
    let sorted = sorted_others(others);

    ui.label(RichText::new(t("meta.others")).strong());
    let mut new_author = None;
    egui::Grid::new("others_grid")
        .num_columns(2)
        .min_col_width(MIN_KEY_WIDTH)
        .spacing([12.0, 4.0])
        .show(ui, |ui| {
            for kv in sorted {
                if kv.key == AUTHOR_KEY {
                    if let Some(v) = editable_text_row(
                        ui,
                        regular::HEADPHONES,
                        &kv.key,
                        &kv.value,
                        MetadataField::Author,
                        &mut view.editing_metadata,
                    ) {
                        new_author = Some(v);
                    }
                } else {
                    icon_row(ui, regular::TAG, &kv.key, kv.value.clone());
                }
            }
        });
    if let Some(v) = new_author {
        set_author(&mut l.project.composition.metadata.others, &v);
        view.dirty = true;
    }
}

/// Area B: tabs (Metadata / Samples / Patterns). Clicking a name in a list
/// selects it, and area C shows its properties. Returns whether the tempo
/// (bpm/steps per beat) was just committed on the Metadata tab — see
/// `metadata`.
pub fn lists(ui: &mut egui::Ui, l: &mut Loaded, view: &mut ViewState, transport: &Transport) -> bool {
    let c = &l.project.composition;
    ui.horizontal(|ui| {
        ui.selectable_value(&mut view.tab, ListTab::Metadata, icon_label(regular::VINYL_RECORD, t("tab.metadata")));
        ui.selectable_value(
            &mut view.tab,
            ListTab::Samples,
            icon_label(regular::WAVE_SINE, &tf("tab.samples", &[("count", &c.samples.len().to_string())])),
        );
        ui.selectable_value(
            &mut view.tab,
            ListTab::Patterns,
            icon_label(regular::PIANO_KEYS, &tf("tab.patterns", &[("count", &c.patterns.len().to_string())])),
        );
    });
    ui.separator();

    let mut tempo_committed = false;
    scroll(ui, "list_scroll", |ui| match view.tab {
        ListTab::Metadata => tempo_committed = metadata(ui, l, view),
        ListTab::Samples => sample_list(ui, l, view, transport),
        ListTab::Patterns => pattern_list(ui, l, view, transport),
    });
    tempo_committed
}

/// Height of a list row: the play button plus a little padding.
const LIST_ROW_HEIGHT: f32 = ICON_BUTTON_SIZE + 4.0;

/// What happened to a list row this frame.
#[derive(Default)]
struct RowOutcome {
    /// The row itself (anywhere but the play button) was clicked.
    selected: bool,
    /// The play button was clicked.
    play: bool,
}

/// One row of a list, a single control: `[play] [color] name`. It takes the
/// whole width, highlights as a whole when selected or hovered, and a click
/// anywhere on it selects it, except on the play button, which only plays.
fn list_row(
    ui: &mut egui::Ui,
    is_selected: bool,
    play_enabled: bool,
    play_tip: &str,
    color: Color32,
    name: RichText,
    scope: &[Vec<f32>],
) -> RowOutcome {
    let (rect, row) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), LIST_ROW_HEIGHT),
        Sense::click(),
    );
    let visuals = ui.visuals();
    let fill = if is_selected {
        visuals.selection.bg_fill
    } else if row.hovered() {
        visuals.widgets.hovered.weak_bg_fill
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(rect, 3.0, fill);
    // While the element sounds: its live oscilloscope trace(s), across the
    // whole row, behind the contents. One band per channel.
    paint_scope_multi(ui.painter(), rect, scope, color.gamma_multiply(0.55));

    // The contents are laid out inside the row, on top of it, so the play
    // button gets its own clicks.
    let mut content = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect.shrink2(Vec2::new(4.0, 2.0)))
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    let play = content
        .add_enabled(play_enabled, IconButton::new(regular::PLAY))
        .on_hover_text(play_tip);
    chip(&mut content, color);
    content.add(egui::Label::new(name).selectable(false));

    RowOutcome {
        selected: row.clicked() && !play.clicked(),
        play: play.clicked(),
    }
}

fn sample_list(ui: &mut egui::Ui, l: &Loaded, view: &mut ViewState, transport: &Transport) {
    ui.spacing_mut().item_spacing.y = 2.0;
    for (sample, report) in l.project.composition.samples.iter().zip(&l.sample_reports) {
        let selected = view.selected_sample.as_deref() == Some(sample.uuid.as_str());
        let color = view.sample_colors.get(&sample.uuid).copied().unwrap_or(Color32::GRAY);
        let mut name = RichText::new(&sample.id);
        if report.outcome.is_err() {
            name = name.color(ERR_COLOR);
        }
        let can_play = transport.can_preview_sample(&sample.uuid) && !transport.is_previewing_sample(&sample.uuid);
        let scope = transport.preview_scope_sample_multi(&sample.uuid, scope_points(ui.available_width()));
        let row = list_row(ui, selected, can_play, t("list.play_sample"), color, name, &scope);
        if row.play {
            transport.preview_sample(&sample.uuid);
        }
        if row.selected {
            view.selected_sample = Some(sample.uuid.clone());
        }
    }
}

fn pattern_list(ui: &mut egui::Ui, l: &Loaded, view: &mut ViewState, transport: &Transport) {
    ui.spacing_mut().item_spacing.y = 2.0;
    for pattern in &l.project.composition.patterns {
        let selected = view.selected_pattern.as_deref() == Some(pattern.uuid.as_str());
        let color = view.pattern_color(l, &pattern.uuid);
        let can_play = transport.can_preview_pattern(&pattern.uuid) && !transport.is_previewing_pattern(&pattern.uuid);
        let scope = transport.preview_scope_pattern_multi(&pattern.uuid, scope_points(ui.available_width()));
        let row = list_row(ui, selected, can_play, t("list.play_pattern"), color, RichText::new(&pattern.id), &scope);
        if row.play {
            transport.preview_pattern(&pattern.uuid);
        }
        if row.selected {
            view.selected_pattern = Some(pattern.uuid.clone());
        }
    }
}

/// Area B: Properties. With the Metadata tab open it shows the metadata's
/// `others`; otherwise the detail of the selected sample or pattern, in a
/// single column.
pub fn properties(ui: &mut egui::Ui, l: &mut Loaded, view: &mut ViewState) {
    ui.heading(t("props.heading"));
    // Each tab shows the properties of its own selection, in one column with
    // its own vertical scroll: first the properties of the element (what is
    // stored in the `.bm1`, then what is calculated), then where it is used
    // and, for a pattern, its steps.
    match view.tab {
        ListTab::Metadata => scroll(ui, "metadata_properties", |ui| others_properties(ui, l, view)),
        // Cloned out of `view` before the closure, instead of borrowed
        // from it (`.as_deref()`): `sample_properties`/`pattern_properties`
        // below need `view` mutably (to hold the inline id edit), which
        // can't coexist with a borrow still tied to `view.selected_*`.
        ListTab::Samples => match view.selected_sample.clone() {
            None => no_selection(ui),
            Some(uuid) => scroll(ui, "sample_properties_scroll", |ui| {
                sample_properties(ui, l, view, &uuid);
                ui.add_space(12.0);
                sample_used(ui, l, &uuid);
            }),
        },
        ListTab::Patterns => match view.selected_pattern.clone() {
            None => no_selection(ui),
            Some(uuid) => scroll(ui, "pattern_properties_scroll", |ui| {
                pattern_properties(ui, l, view, &uuid);
                ui.add_space(12.0);
                pattern_used_and_steps(ui, l, view, &uuid);
            }),
        },
    }
}

fn no_selection(ui: &mut egui::Ui) {
    ui.label(RichText::new(t("props.no_selection")).weak());
}

fn find_sample<'a>(
    l: &'a Loaded,
    uuid: &str,
) -> Option<(&'a bm_format::model::Sample, &'a bm_project::SampleReport)> {
    l.project
        .composition
        .samples
        .iter()
        .zip(&l.sample_reports)
        .find(|(s, _)| s.uuid == uuid)
}

/// A sample's properties (left column): first what is stored in the
/// composition (its `id` editable, double-click), then what is read from
/// its audio.
fn sample_properties(ui: &mut egui::Ui, l: &mut Loaded, view: &mut ViewState, uuid: &str) {
    let Some(current_id) = l.project.composition.samples.iter().find(|s| s.uuid == uuid).map(|s| s.id.clone())
    else {
        return;
    };
    // Owned, not borrowed from `l`: `is_taken` only needs to outlive the
    // Grid below, but `l` itself is also read inside that same closure
    // (for root note/octave) and written to right after it, so keeping
    // this check fully independent of `l`'s borrow avoids fighting the
    // borrow checker over something this small.
    let other_ids: Vec<String> = l
        .project
        .composition
        .samples
        .iter()
        .filter(|s| s.uuid != uuid)
        .map(|s| s.id.clone())
        .collect();
    let is_taken = |candidate: &str| other_ids.iter().any(|id| id == candidate);

    let mut new_id = None;
    let mut new_color = None;
    egui::Grid::new("sample_stored")
        .num_columns(2)
        .min_col_width(MIN_KEY_WIDTH)
        .spacing([12.0, 4.0])
        .show(ui, |ui| {
            new_id = editable_id_row(
                ui,
                regular::HASH,
                t("prop.sample"),
                &current_id,
                LabelTarget::Sample(uuid.to_string()),
                &mut view.editing_label,
                is_taken,
            );

            let color = view.sample_colors.get(uuid).copied().unwrap_or(Color32::GRAY);
            new_color = editable_color_row(ui, regular::PALETTE, t("prop.color"), color);

            if let Some((sample, _)) = find_sample(l, uuid) {
                icon_row(
                    ui,
                    regular::FLAG_PENNANT,
                    t("prop.root_note"),
                    fmt::root_label(sample.root_note.as_deref(), sample.root_octave),
                );
            }
        });
    if let Some(new_id) = new_id {
        if let Some(sample) = l.project.composition.samples.iter_mut().find(|s| s.uuid == uuid) {
            sample.id = new_id;
        }
        view.dirty = true;
    }
    if let Some(new_color) = new_color {
        view.sample_colors.insert(uuid.to_string(), new_color);
        if let Some(sample) = l.project.composition.samples.iter_mut().find(|s| s.uuid == uuid) {
            sample.color = Some(palette::to_hex(new_color));
        }
        view.dirty = true;
    }

    let Some((sample, report)) = find_sample(l, uuid) else { return };
    // The path can be long, so it goes outside the tables and wraps. It is
    // what is stored in the composition, not the resolved path.
    ui.add_space(6.0);
    icon_weak_label(ui, regular::FOLDER, t("prop.file"));
    let stored = l.project.declared_files.get(&sample.uuid).unwrap_or(&sample.file);
    ui.add(egui::Label::new(stored.as_str()).wrap());

    ui.add_space(8.0);
    egui::Grid::new("sample_calculated")
        .num_columns(2)
        .min_col_width(MIN_KEY_WIDTH)
        .spacing([12.0, 4.0])
        .show(ui, |ui| {
            icon_weak_label(ui, regular::HEARTBEAT, t("prop.status"));
            match &report.outcome {
                Ok(()) => ui.label(RichText::new(t("prop.ok")).color(OK_COLOR)),
                Err(err) => ui.label(RichText::new(err.to_string()).color(ERR_COLOR)),
            };
            ui.end_row();
            if let Some(audio) = l.session.as_ref().and_then(|s| s.samples.get(&sample.uuid)) {
                icon_row(
                    ui,
                    regular::APPROXIMATE_EQUALS,
                    t("prop.length"),
                    format!("{:.2} s", audio.duration_seconds()),
                );
                icon_row(ui, regular::WAVE_SQUARE, t("prop.frames"), audio.data.len().to_string());
                icon_row(ui, regular::WAVE_TRIANGLE, t("prop.sample_rate"), format!("{} Hz", audio.sample_rate));
                let channels = if audio.channels() > 1 { t("prop.stereo") } else { t("prop.mono") };
                icon_row(ui, regular::INTERSECT, t("prop.channels"), channels);
            }
        });
}

/// Right column of a sample: only where it is used — one pattern per line,
/// each with its own icon (rather than one line, comma-separated).
fn sample_used(ui: &mut egui::Ui, l: &Loaded, uuid: &str) {
    let users: Vec<&str> = l
        .project
        .composition
        .patterns
        .iter()
        .filter(|p| p.sample == uuid)
        .map(|p| p.id.as_str())
        .collect();
    ui.label(RichText::new(icon_label(regular::LINK, t("prop.used_by_patterns"))).strong());
    if users.is_empty() {
        ui.label(RichText::new(t("prop.none")).weak());
    } else {
        for user in users {
            ui.label(icon_label(regular::PIANO_KEYS, user));
        }
    }
}

/// A pattern's properties (left column): first what is stored in the
/// composition (its `id` editable, double-click; its steps aside), then
/// what is worked out from them.
fn pattern_properties(ui: &mut egui::Ui, l: &mut Loaded, view: &mut ViewState, uuid: &str) {
    let Some(current_id) = l.project.composition.patterns.iter().find(|p| p.uuid == uuid).map(|p| p.id.clone())
    else {
        return;
    };
    // See `sample_properties` for why this stays independent of `l`'s
    // own borrow.
    let other_ids: Vec<String> = l
        .project
        .composition
        .patterns
        .iter()
        .filter(|p| p.uuid != uuid)
        .map(|p| p.id.clone())
        .collect();
    let is_taken = |candidate: &str| other_ids.iter().any(|id| id == candidate);
    let color = view.pattern_color(l, uuid);

    let mut new_id = None;
    egui::Grid::new("pattern_stored")
        .num_columns(2)
        .min_col_width(MIN_KEY_WIDTH)
        .spacing([12.0, 4.0])
        .show(ui, |ui| {
            new_id = editable_id_row(
                ui,
                regular::HASH,
                t("prop.pattern"),
                &current_id,
                LabelTarget::Pattern(uuid.to_string()),
                &mut view.editing_label,
                is_taken,
            );
            if let Some(pattern) = l.project.composition.patterns.iter().find(|p| p.uuid == uuid) {
                icon_weak_label(ui, regular::WAVE_SINE, t("prop.sample"));
                ui.horizontal(|ui| {
                    chip(ui, color);
                    ui.label(l.sample_label(&pattern.sample));
                });
                ui.end_row();
            }
        });
    if let Some(new_id) = new_id {
        if let Some(pattern) = l.project.composition.patterns.iter_mut().find(|p| p.uuid == uuid) {
            pattern.id = new_id;
        }
        view.dirty = true;
    }

    let c = &l.project.composition;
    let Some(pattern) = c.patterns.iter().find(|p| p.uuid == uuid) else {
        return;
    };
    let spb = (c.metadata.steps_per_beat as usize).max(1);

    ui.add_space(8.0);
    egui::Grid::new("pattern_calculated")
        .num_columns(2)
        .min_col_width(MIN_KEY_WIDTH)
        .spacing([12.0, 4.0])
        .show(ui, |ui| {
            icon_row(ui, regular::STEPS, t("prop.steps"), pattern.steps.len().to_string());
            icon_row(
                ui,
                regular::DOTS_THREE_OUTLINE,
                t("prop.beats"),
                format!("{:.2}", pattern.steps.len() as f32 / spb as f32),
            );
            if let Some(g) = view.grids.get(uuid) {
                icon_row(ui, regular::WAVE_SQUARE, t("prop.sounding_steps"), g.notes.len().to_string());
                icon_row(ui, regular::FADERS_HORIZONTAL, t("prop.distinct_pitches"), g.rows.len().to_string());
            }
        });
}

/// Right column of a pattern: where it is used, then its step grid (which
/// scrolls horizontally on its own).
fn pattern_used_and_steps(ui: &mut egui::Ui, l: &Loaded, view: &ViewState, uuid: &str) {
    let c = &l.project.composition;
    let spb = (c.metadata.steps_per_beat as usize).max(1);
    let color = view.pattern_color(l, uuid);

    ui.label(RichText::new(icon_label(regular::LINK, t("prop.used_in_tracks"))).strong());
    let mut used = false;
    for track in &l.timeline.tracks {
        let total = track.clips.iter().filter(|c| c.pattern_uuid == uuid).count();
        if total == 0 {
            continue;
        }
        used = true;
        let repeats = track
            .clips
            .iter()
            .filter(|c| c.pattern_uuid == uuid && c.is_repeat)
            .count();
        let extra = if repeats > 0 {
            tf("prop.from_looping", &[("count", &repeats.to_string())])
        } else {
            String::new()
        };
        ui.label(icon_label(
            regular::STAIRS,
            &tf("prop.times", &[("track", &track.id), ("count", &total.to_string()), ("extra", &extra)]),
        ));
    }
    if !used {
        ui.label(RichText::new(t("prop.not_used")).weak());
    }

    ui.add_space(8.0);
    ui.label(RichText::new(icon_label(regular::PIANO_KEYS, t("prop.steps_grid"))).strong());
    if let Some(g) = view.grids.get(uuid) {
        if g.rows.is_empty() {
            ui.label(RichText::new(t("prop.silent_pattern")).weak());
        } else {
            egui::ScrollArea::horizontal()
                .id_salt("pattern_grid_scroll")
                .show(ui, |ui| grid::draw_pattern_grid(ui, g, spb, color));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::loader::{load_blocking, LoadOutcome};
    use crate::view::Selection;
    use std::path::Path;

    fn demo() -> Box<Loaded> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../demos/songs/song1.bm1");
        match load_blocking(&path) {
            LoadOutcome::Loaded(l) => l,
            LoadOutcome::Failed { message, .. } => panic!("demo failed to load: {message}"),
        }
    }

    /// Runs two frames in a small window: one to lay out, one with a click
    /// at `pos`. Returns what the row reported on the clicked frame.
    fn click_row_at(pos: egui::Pos2) -> RowOutcome {
        let ctx = egui::Context::default();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(400.0, 300.0));
        let frame = |events: Vec<egui::Event>| {
            let mut out = RowOutcome::default();
            let raw = egui::RawInput {
                screen_rect: Some(screen),
                events,
                ..Default::default()
            };
            let mut output = ctx.run_ui(raw, |ui| {
                out = list_row(ui, false, true, "Play", Color32::RED, RichText::new("kick"), &[]);
            });
            // egui insists that texture updates are handled or cleared.
            output.textures_delta.clear();
            out
        };
        frame(vec![]);
        let button = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        frame(vec![egui::Event::PointerMoved(pos)]);
        frame(vec![button(true)]);
        frame(vec![button(false)])
    }

    #[test]
    fn clicking_a_row_selects_it_but_the_play_button_only_plays() {
        // Blank space at the right of the name: selects the row.
        let row = click_row_at(egui::pos2(300.0, 16.0));
        assert!(row.selected && !row.play);
        // The play button (first thing in the row): plays, does not select.
        let play = click_row_at(egui::pos2(18.0, 16.0));
        assert!(play.play && !play.selected);
    }

    /// A selection is keyed by uuid, not by the display id written in the
    /// demo `.bm1` — this looks the real (migration-generated) uuid up by
    /// id, so tests stay readable with the ids they already know.
    fn sample_uuid(l: &Loaded, id: &str) -> String {
        l.project.composition.samples.iter().find(|s| s.id == id).unwrap().uuid.clone()
    }

    fn pattern_uuid(l: &Loaded, id: &str) -> String {
        l.project.composition.patterns.iter().find(|p| p.id == id).unwrap().uuid.clone()
    }

    #[test]
    fn each_tab_has_its_own_selection() {
        let l = demo();
        let mut view = ViewState::new(&l);
        let kick = sample_uuid(&l, "kick");
        let sax_a = pattern_uuid(&l, "saxA");
        assert!(view.selected_sample.is_none() && view.selected_pattern.is_none());
        view.select(Selection::Sample(kick.clone()));
        assert_eq!(view.tab, ListTab::Samples);
        view.select(Selection::Pattern(sax_a.clone()));
        assert_eq!(view.tab, ListTab::Patterns);
        // Both are remembered.
        assert_eq!(view.selected_sample.as_deref(), Some(kick.as_str()));
        assert_eq!(view.selected_pattern.as_deref(), Some(sax_a.as_str()));
        view.select(Selection::None);
        assert!(view.selected_sample.is_none() && view.selected_pattern.is_none());
    }

    #[test]
    fn the_tabs_and_the_properties_draw_for_every_kind_of_selection() {
        let mut l = demo();
        let mut view = ViewState::new(&l);
        let t = Transport::new(&l);
        for selection in [
            Selection::None,
            Selection::Sample(sample_uuid(&l, "sax")),
            Selection::Sample(sample_uuid(&l, "kick")),
            Selection::Pattern(pattern_uuid(&l, "saxA")),
            Selection::Pattern(pattern_uuid(&l, "kickA")),
        ] {
            view.select(selection);
            egui::__run_test_ui(|ui| {
                lists(ui, &mut l, &mut view, &t);
                properties(ui, &mut l, &mut view);
            });
        }
        for tab in [ListTab::Metadata, ListTab::Samples, ListTab::Patterns] {
            view.tab = tab;
            egui::__run_test_ui(|ui| {
                lists(ui, &mut l, &mut view, &t);
                properties(ui, &mut l, &mut view);
            });
        }
    }

    #[test]
    fn author_of_reads_and_set_author_writes_the_others_entry() {
        let mut others = vec![bm_format::KeyValue { key: "sampleDefaultNote".into(), value: "C".into() }];
        assert_eq!(author_of(&others), "");

        set_author(&mut others, "Ada");
        assert_eq!(author_of(&others), "Ada");
        assert_eq!(others.len(), 2);

        set_author(&mut others, "Grace");
        assert_eq!(author_of(&others), "Grace");
        assert_eq!(others.len(), 2, "must replace, not duplicate, the entry");

        set_author(&mut others, "  ");
        assert_eq!(author_of(&others), "", "a blank author removes the entry instead of storing it empty");
        assert_eq!(others.len(), 1);
    }

    #[test]
    fn sorted_others_is_alphabetical_by_key_regardless_of_stored_order() {
        let others = vec![
            bm_format::KeyValue { key: "sampleDefaultOctave".into(), value: "4".into() },
            bm_format::KeyValue { key: "author".into(), value: "rmompo".into() },
            bm_format::KeyValue { key: "sampleDefaultNote".into(), value: "C".into() },
        ];
        let keys: Vec<&str> = sorted_others(&others).into_iter().map(|kv| kv.key.as_str()).collect();
        assert_eq!(keys, ["author", "sampleDefaultNote", "sampleDefaultOctave"]);
        // The stored order itself is untouched.
        assert_eq!(others[0].key, "sampleDefaultOctave");
    }

    /// Runs `metadata()` for one frame against `ctx` (the *same* context
    /// across a test's frames, so widget focus and IDs persist between
    /// calls, the way they would across real frames), with `events` at
    /// `time` (an explicit clock, not wall time, so timing-sensitive egui
    /// behavior stays deterministic).
    fn metadata_frame(ctx: &egui::Context, l: &mut Loaded, view: &mut ViewState, time: f64, events: Vec<egui::Event>) -> bool {
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(400.0, 300.0))),
            time: Some(time),
            events,
            ..Default::default()
        };
        let mut committed = false;
        let mut output = ctx.run_ui(raw, |ui| {
            committed = metadata(ui, l, view);
        });
        output.textures_delta.clear();
        committed
    }

    /// The same as `metadata_frame`, but for `others_properties` (where
    /// Author actually lives — see below).
    fn others_properties_frame(ctx: &egui::Context, l: &mut Loaded, view: &mut ViewState, time: f64, events: Vec<egui::Event>) {
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(400.0, 300.0))),
            time: Some(time),
            events,
            ..Default::default()
        };
        let mut output = ctx.run_ui(raw, |ui| {
            others_properties(ui, l, view);
        });
        output.textures_delta.clear();
    }

    fn key_event(key: egui::Key) -> egui::Event {
        egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() }
    }

    #[test]
    fn enter_commits_the_edited_title_and_marks_the_view_dirty() {
        let ctx = egui::Context::default();
        let mut l = demo();
        let mut view = ViewState::new(&l);
        assert_eq!(l.project.composition.metadata.title, "Demo");

        // Start editing (as if the title had just been double-clicked) and
        // claim focus — one frame, no key event yet.
        view.editing_metadata = Some(MetadataEdit::start(MetadataField::Title, "Demo"));
        metadata_frame(&ctx, &mut l, &mut view, 0.0, vec![]);
        assert!(!view.dirty);

        // The user types a new title (simulated directly on the draft,
        // rather than via keystroke-by-keystroke text events).
        view.editing_metadata.as_mut().unwrap().draft = "New Title".to_string();

        // Enter: the text edit surrenders focus, which commits.
        metadata_frame(&ctx, &mut l, &mut view, 0.1, vec![key_event(egui::Key::Enter)]);

        assert_eq!(l.project.composition.metadata.title, "New Title");
        assert!(view.editing_metadata.is_none());
        assert!(view.dirty);
    }

    #[test]
    fn escape_cancels_the_edit_without_changing_anything() {
        let ctx = egui::Context::default();
        let mut l = demo();
        let mut view = ViewState::new(&l);

        view.editing_metadata = Some(MetadataEdit::start(MetadataField::Title, "Demo"));
        metadata_frame(&ctx, &mut l, &mut view, 0.0, vec![]);
        view.editing_metadata.as_mut().unwrap().draft = "Discarded".to_string();

        metadata_frame(&ctx, &mut l, &mut view, 0.1, vec![key_event(egui::Key::Escape)]);

        assert_eq!(l.project.composition.metadata.title, "Demo");
        assert!(view.editing_metadata.is_none());
        assert!(!view.dirty);
    }

    #[test]
    fn editing_the_author_writes_the_others_entry_not_a_format_field() {
        let ctx = egui::Context::default();
        let mut l = demo();
        let mut view = ViewState::new(&l);
        // The demo already has an author in `others` (see demos/songs/song1.bm1).
        assert_eq!(author_of(&l.project.composition.metadata.others), "rmompo");

        view.editing_metadata = Some(MetadataEdit::start(MetadataField::Author, "rmompo"));
        others_properties_frame(&ctx, &mut l, &mut view, 0.0, vec![]);
        view.editing_metadata.as_mut().unwrap().draft = "Ada Lovelace".to_string();
        others_properties_frame(&ctx, &mut l, &mut view, 0.1, vec![key_event(egui::Key::Enter)]);

        assert_eq!(author_of(&l.project.composition.metadata.others), "Ada Lovelace");
        assert!(view.dirty);
    }

    #[test]
    fn the_metadata_tab_draws_without_panicking_editing_or_not() {
        let mut l = demo();
        let mut view = ViewState::new(&l);
        egui::__run_test_ui(|ui| {
            metadata(ui, &mut l, &mut view);
        });
        view.editing_metadata = Some(MetadataEdit::start(MetadataField::Title, "Demo"));
        egui::__run_test_ui(|ui| {
            metadata(ui, &mut l, &mut view);
        });
    }

    /// The same as `metadata_frame`, for `properties` (where the editable
    /// sample/pattern `id` rows live).
    fn properties_frame(ctx: &egui::Context, l: &mut Loaded, view: &mut ViewState, time: f64, events: Vec<egui::Event>) {
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(400.0, 300.0))),
            time: Some(time),
            events,
            ..Default::default()
        };
        let mut output = ctx.run_ui(raw, |ui| {
            properties(ui, l, view);
        });
        output.textures_delta.clear();
    }

    #[test]
    fn enter_commits_a_renamed_sample_id_and_marks_the_view_dirty() {
        let ctx = egui::Context::default();
        let mut l = demo();
        let mut view = ViewState::new(&l);
        let kick = sample_uuid(&l, "kick");
        view.select(Selection::Sample(kick.clone()));

        view.editing_label = Some(LabelEdit::start(LabelTarget::Sample(kick.clone()), "kick"));
        properties_frame(&ctx, &mut l, &mut view, 0.0, vec![]);
        assert!(!view.dirty);

        view.editing_label.as_mut().unwrap().draft = "drum-kick".to_string();
        properties_frame(&ctx, &mut l, &mut view, 0.1, vec![key_event(egui::Key::Enter)]);

        let renamed = l.project.composition.samples.iter().find(|s| s.uuid == kick).unwrap();
        assert_eq!(renamed.id, "drum-kick");
        assert!(view.editing_label.is_none());
        assert!(view.dirty);
    }

    #[test]
    fn renaming_a_sample_id_to_one_already_taken_does_not_commit() {
        let ctx = egui::Context::default();
        let mut l = demo();
        let mut view = ViewState::new(&l);
        let kick = sample_uuid(&l, "kick");
        view.select(Selection::Sample(kick.clone()));

        view.editing_label = Some(LabelEdit::start(LabelTarget::Sample(kick.clone()), "kick"));
        properties_frame(&ctx, &mut l, &mut view, 0.0, vec![]);
        // "snare" already names another sample.
        view.editing_label.as_mut().unwrap().draft = "snare".to_string();
        properties_frame(&ctx, &mut l, &mut view, 0.1, vec![key_event(egui::Key::Enter)]);

        let kick_sample = l.project.composition.samples.iter().find(|s| s.uuid == kick).unwrap();
        assert_eq!(kick_sample.id, "kick", "a duplicate id must not be committed");
        assert!(!view.dirty);
        // The editor stays open (just unfocused) so the user can fix it.
        assert!(view.editing_label.is_some());
    }

    #[test]
    fn renaming_a_sample_id_to_blank_does_not_commit() {
        let ctx = egui::Context::default();
        let mut l = demo();
        let mut view = ViewState::new(&l);
        let kick = sample_uuid(&l, "kick");
        view.select(Selection::Sample(kick.clone()));

        view.editing_label = Some(LabelEdit::start(LabelTarget::Sample(kick.clone()), "kick"));
        properties_frame(&ctx, &mut l, &mut view, 0.0, vec![]);
        view.editing_label.as_mut().unwrap().draft = "   ".to_string();
        properties_frame(&ctx, &mut l, &mut view, 0.1, vec![key_event(egui::Key::Enter)]);

        let kick_sample = l.project.composition.samples.iter().find(|s| s.uuid == kick).unwrap();
        assert_eq!(kick_sample.id, "kick");
        assert!(!view.dirty);
    }

    #[test]
    fn escape_cancels_a_sample_id_edit_without_changing_anything() {
        let ctx = egui::Context::default();
        let mut l = demo();
        let mut view = ViewState::new(&l);
        let kick = sample_uuid(&l, "kick");
        view.select(Selection::Sample(kick.clone()));

        view.editing_label = Some(LabelEdit::start(LabelTarget::Sample(kick.clone()), "kick"));
        properties_frame(&ctx, &mut l, &mut view, 0.0, vec![]);
        view.editing_label.as_mut().unwrap().draft = "discarded".to_string();
        properties_frame(&ctx, &mut l, &mut view, 0.1, vec![key_event(egui::Key::Escape)]);

        let kick_sample = l.project.composition.samples.iter().find(|s| s.uuid == kick).unwrap();
        assert_eq!(kick_sample.id, "kick");
        assert!(view.editing_label.is_none());
        assert!(!view.dirty);
    }

    #[test]
    fn enter_commits_a_renamed_pattern_id_and_marks_the_view_dirty() {
        let ctx = egui::Context::default();
        let mut l = demo();
        let mut view = ViewState::new(&l);
        let kick_a = pattern_uuid(&l, "kickA");
        view.select(Selection::Pattern(kick_a.clone()));

        view.editing_label = Some(LabelEdit::start(LabelTarget::Pattern(kick_a.clone()), "kickA"));
        properties_frame(&ctx, &mut l, &mut view, 0.0, vec![]);
        view.editing_label.as_mut().unwrap().draft = "kick-main".to_string();
        properties_frame(&ctx, &mut l, &mut view, 0.1, vec![key_event(egui::Key::Enter)]);

        let renamed = l.project.composition.patterns.iter().find(|p| p.uuid == kick_a).unwrap();
        assert_eq!(renamed.id, "kick-main");
        assert!(view.editing_label.is_none());
        assert!(view.dirty);
        // References are by uuid, so renaming never breaks the arrangement.
        assert_eq!(l.timeline.tracks.iter().flat_map(|t| &t.clips).filter(|c| c.pattern_uuid == kick_a).count(), 2);
    }

    #[test]
    fn renaming_a_pattern_id_to_one_already_taken_does_not_commit() {
        let ctx = egui::Context::default();
        let mut l = demo();
        let mut view = ViewState::new(&l);
        let kick_a = pattern_uuid(&l, "kickA");
        view.select(Selection::Pattern(kick_a.clone()));

        view.editing_label = Some(LabelEdit::start(LabelTarget::Pattern(kick_a.clone()), "kickA"));
        properties_frame(&ctx, &mut l, &mut view, 0.0, vec![]);
        view.editing_label.as_mut().unwrap().draft = "saxA".to_string();
        properties_frame(&ctx, &mut l, &mut view, 0.1, vec![key_event(egui::Key::Enter)]);

        let kick_a_pattern = l.project.composition.patterns.iter().find(|p| p.uuid == kick_a).unwrap();
        assert_eq!(kick_a_pattern.id, "kickA");
        assert!(!view.dirty);
    }

    /// Same multi-frame "layout, then click" shape as `click_row_at`:
    /// `basic_color_picker` draws its first swatch as the very first
    /// thing in whatever `Ui` it gets, so a click near the content
    /// origin reliably lands on it.
    fn click_first_basic_swatch() -> Option<Color32> {
        let ctx = egui::Context::default();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(400.0, 300.0));
        let pos = egui::pos2(9.0, 9.0);
        let mut picked = None;
        let frame = |events: Vec<egui::Event>, picked: &mut Option<Color32>| {
            let raw = egui::RawInput { screen_rect: Some(screen), events, ..Default::default() };
            let mut output = ctx.run_ui(raw, |ui| {
                if let Some(c) = basic_color_picker(ui, Color32::GRAY) {
                    *picked = Some(c);
                }
            });
            output.textures_delta.clear();
        };
        let button = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        frame(vec![], &mut picked);
        frame(vec![egui::Event::PointerMoved(pos)], &mut picked);
        frame(vec![button(true)], &mut picked);
        frame(vec![button(false)], &mut picked);
        picked
    }

    #[test]
    fn clicking_a_basic_swatch_picks_it() {
        let picked = click_first_basic_swatch();
        assert_eq!(picked, Some(palette::SAMPLE_COLORS[0]));
    }

    /// Runs `editable_color_row` across the given click frames, in a
    /// fresh window each time (its own `Context`, like `click_row_at`).
    fn click_color_swatch(clicks: &[bool]) -> bool {
        let ctx = egui::Context::default();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(400.0, 300.0));
        // The swatch is the value of the row, so it sits in the second
        // column, past the key column — not at the window's corner, where
        // the "Color" label is.
        const GAP: f32 = 12.0;
        let half = COLOR_SWATCH_SIZE / 2.0;
        let pos = egui::pos2(MIN_KEY_WIDTH + GAP + half, half);
        // Explicit, closely-spaced timestamps: egui's double-click
        // detection compares the time between two releases against
        // `max_double_click_delay` (0.3s default), so each frame needs a
        // real, controlled `time` rather than leaving it to `None`.
        let mut time = 0.0;
        let mut frame = |events: Vec<egui::Event>| {
            let raw = egui::RawInput { screen_rect: Some(screen), time: Some(time), events, ..Default::default() };
            let mut output = ctx.run_ui(raw, |ui| {
                // The same grid the sample's properties draw it in.
                egui::Grid::new("color_row")
                    .num_columns(2)
                    .min_col_width(MIN_KEY_WIDTH)
                    .spacing([GAP, 4.0])
                    .show(ui, |ui| editable_color_row(ui, regular::PALETTE, "Color", Color32::GRAY));
            });
            output.textures_delta.clear();
            time += 0.05;
        };
        let button = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        frame(vec![]);
        frame(vec![egui::Event::PointerMoved(pos)]);
        for &pressed in clicks {
            frame(vec![button(pressed)]);
        }
        egui::Popup::is_any_open(&ctx)
    }

    #[test]
    fn a_single_click_on_the_color_swatch_does_not_open_the_picker_popup() {
        assert!(!click_color_swatch(&[true, false]), "a single click must not open the popup");
    }

    #[test]
    fn double_clicking_the_color_swatch_opens_the_picker_popup() {
        // Two press/release cycles close together register as a double-click.
        assert!(click_color_swatch(&[true, false, true, false]));
    }

    #[test]
    fn the_properties_panel_draws_without_panicking_through_a_double_click_on_the_color_swatch() {
        let mut l = demo();
        let mut view = ViewState::new(&l);
        let kick = sample_uuid(&l, "kick");
        view.select(Selection::Sample(kick));
        let t = Transport::new(&l);
        let ctx = egui::Context::default();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(400.0, 300.0));
        let frame = |l: &mut Loaded, view: &mut ViewState, events: Vec<egui::Event>| {
            let raw = egui::RawInput { screen_rect: Some(screen), events, ..Default::default() };
            let mut output = ctx.run_ui(raw, |ui| {
                lists(ui, l, view, &t);
                properties(ui, l, view);
            });
            output.textures_delta.clear();
        };
        frame(&mut l, &mut view, vec![]);
        for pressed in [true, false, true, false] {
            frame(
                &mut l,
                &mut view,
                vec![egui::Event::PointerButton {
                    pos: egui::pos2(9.0, 9.0),
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                }],
            );
        }
    }
}
