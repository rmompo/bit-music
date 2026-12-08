# bm-gui — editing

Status: **in progress.** Steps 0 (file lifecycle) and 1 (metadata) are
implemented. The uuid/identity migration is implemented, and with it the
`id` field of steps 2/3 (Sample/Pattern id, editable) plus a sample's
`color`; the rest of steps 2-4 (file/root note/octave for samples;
sample/steps for patterns; the arrangement itself for tracks) is not —
this document tracks the roadmap
and the decisions as they are made, on `feature/gui-editor`. No design
("how") is settled for a step beyond what its own entry below says; treat
any detail not explicitly marked decided as still open.

## What this is

[`layout.md`](layout.md) already anticipated this: `bm-gui` was meant to
evolve into a full editor once its MVP (open, view, play) was done, and its
MVP scope explicitly left "editing compositions" out. This is that
work — editing capability added directly to the `bm-gui` executable, the
same application, not a separate binary or crate. (An earlier plan
imagined that evolution as a distinct `gui-editor` app, and named this very
feature branch after it; that plan is superseded — see the root
[`README.md`](../../README.md) — but the branch name stuck.)

## Roadmap

Editing is being added one area at a time, in this order:

0. **File: New, Save, Save As, Close** — the file lifecycle every later
   step needs. **Implemented.**
1. **Metadata tab** — title, bpm, steps per beat, author. **Implemented.**
2. **Samples tab** — edit sample entries (id, file, root note/octave, ...).
   **`id` and `color` implemented** (see
   [Identity](#identity-uuid-as-the-real-reference-id-as-a-cosmetic-label-implemented)
   and [Sample `color`](#sample-color-is-now-editable-implemented));
   file/root note/octave not started.
3. **Patterns tab** — edit patterns (id, sample, steps). **`id`
   implemented**; sample/steps not started.
4. **Tracks** — edit the arrangement (per-track sequence of patterns).
   Not started.

Each step is expected to land as its own reviewable piece of work, in this
order, before moving to the next.

## Step 0 — File: New, Save, Save As, Close (implemented)

- **New** asks where to create the `.bm1` (a native save dialog, like
  Export), writes a *blank* composition there — valid metadata
  (`version` = `bm_format::CURRENT_FORMAT_VERSION`, `title`, `bpm` 120, `stepsPerBeat` 4), but no samples,
  patterns or tracks yet — and opens it through the exact same pipeline as
  File > Open. This only works because empty collections are accepted as
  structurally valid (`bm_format::validate` no longer requires at least
  one sample/pattern/track — that was purely a hand-written-file sanity
  check with no way, before this, to ever produce a legitimately empty
  file). `bm-gui::app::blank_composition` builds it.
- **Save** writes the open composition back to its own path
  (`bm_project::save`, the write counterpart of `load`: it serializes with
  each sample's `file` restored to what was originally *declared*, not the
  resolved path `load` leaves in memory, so a relative reference survives
  a round trip). Silent on success (routine, not worth interrupting for);
  a failure goes to the error log, like every other background issue.
- **Save As** asks for a new location, saves there and re-targets the open
  project to it (`bm_project::save_as`); later Saves go to the new
  location. In another folder, each relative sample reference is rewritten
  so that it still names the same file (an absolute one is left alone);
  no sample is copied — *Export > Package* is the way to take them along.
  If writing fails, the project keeps its previous path.
- **Close** returns to the empty state, after the unsaved-changes guard
  described below.
- **Editing a `.bmz`-sourced composition.** Its fields can be edited, but
  Save/Save As are disabled (its samples live only inside the archive, not
  as loose files a `.bm1` could point back to); *File > Export > Package*
  is the way to persist the changes. Exporting does not clear the
  unsaved-changes mark.

## Step 1 — Metadata tab (implemented)

Four fields are editable; format version, seconds per step and length stay
read-only (a compatibility guard, and two values computed from the others).

- **Title** (grid A, the Metadata tab) and **Author** (grid B, the
  Properties panel, among the rest of `others` — not its own row in A: an
  earlier version put it there too and just showed the same value twice)
  are inline text editing — double-click the value to turn it into a text
  box; Enter or clicking away commits, Escape cancels and discards the
  draft. Not editing, the value still reads as a locked input
  (`TextEdit::interactive(false)`, so it looks editable rather than a
  plain label) — a separate `Sense::click()` region over the same rect is
  what actually catches the double-click, since a noninteractive `TextEdit`
  doesn't sense clicks on its own. Author is not a field of the format on
  its own — it is a UI shortcut for the `others["author"]` entry (same
  convention the demo composition already uses): editing it writes/removes
  that entry, the same as editing any other `others` pair would, just with
  its own editable row instead of the generic read-only one.
  `panels::editable_text_row` is the shared mechanism (used from both
  `metadata` and `others_properties`); `view.editing_metadata`
  (`Option<MetadataEdit>`) holds which field is being edited and its draft.
- **BPM** and **Steps per beat**: sliders (20-300, and 4-32 in steps of 4
  respectively — steps per beat stays a multiple of 4, matching that a
  pattern's own step count must be too, so the grid always lands on clean
  beat boundaries). The value updates live while dragging; the *expensive*
  part only runs once the slider is released (`Response::drag_stopped` /
  `lost_focus`, not `changed`, so a drag in progress doesn't do it on every
  frame).
- **bpm/steps-per-beat commit re-derives everything downstream of tempo,
  live, including the audio.** The timeline, the rendered session and the
  playback engine are all rebuilt on the spot (`loader::rebuild` +
  `Transport::new`, the exact same steps `File > Open` runs, minus
  re-reading the file) — chosen over cheaper alternatives (resync only the
  visible grid; don't resync at all until reopened) because the audio
  should never be heard or seen out of sync with what the metadata says.
  The cost is that rebuilding `Transport` reopens the audio device, which
  can audibly hiccup for an instant — accepted as the right trade-off since
  editing tempo is an occasional action, not a continuous one. Playback
  itself is not interrupted, though: whether it was playing and its
  position are captured before the rebuild and restored after — the
  position converted through *steps*, not seconds, so the cursor lands on
  the same beat rather than drifting by however much the tempo just
  changed.
- **Unsaved-changes tracking starts here**, as planned in step 0:
  `ViewState::dirty`, set whenever a field above is committed, shown as a
  trailing `*` in the window title, cleared by a successful Save/Save As.

## Guarding unsaved changes (implemented)

Every action that would discard the open composition now checks
`dirty` first: New, Open, Open recent, dropping a file onto the window,
Close, and Quit (both the menu item and the window's own close button).

- **Not dirty**: the action runs immediately, exactly as before — except
  Quit/the close button, which still ask the plain "are you sure you want
  to quit?" (`Dialog::ConfirmQuit`) they always have; that one is about
  quitting in general, not about unsaved changes, so it is unaffected by
  this feature either way.
- **Dirty**: the action is deferred (`PlayerApp::pending_action`,
  `PendingAction`) and `Dialog::ConfirmDiscard` opens — "This composition
  has unsaved changes. Save them first?" — with three buttons: **Save**
  (writes the composition, then runs the deferred action — disabled when
  `!can_save`, i.e. a `.bmz`-sourced composition, the same restriction
  Save/Save As already have), **Discard** (runs the deferred action
  as-is), **Cancel** (closes the dialog, forgets the deferred action,
  nothing happens — same as Esc or a click outside).
- Quit specifically: dirty routes to `ConfirmDiscard` instead of
  `ConfirmQuit` (a strict superset — resolving it either way answers "was
  quitting confirmed?" too), so there is never a double prompt.

If Save fails, the deferred action is dropped: the composition stays open,
still unsaved, and the reason is in the error log
(`PlayerApp::resolve_discard`).

`PlayerApp::guard` is the shared entry point (checks `dirty`, defers or
runs via `PendingAction`/`run_action`); `request_quit` is Quit's own
version of it (same idea, different "nothing to lose" behavior, as above).

## Identity: uuid as the real reference, id as a cosmetic label (implemented)

Making `Sample.id`/`Pattern.id` double-click-editable (the first thing
asked for steps 2/3) ran into a real problem: today `id` **is** the
reference key — `Pattern.sample` holds a sample id, `Track.sequence`
holds pattern ids — so renaming one silently breaks every reference to it.
Decision (explicit): introduce a **uuid**, persisted in the `.bm1` file
itself, as the real/stable reference; `id` becomes a purely cosmetic
display label that can be renamed freely once this lands. This is a
format change (new version **`1.1`**), with automatic, transparent
migration of `1.0` files on load — same "additive first, cut over last"
methodology as the stereo-audio migration (`specs/stereo-audio.md`):
atomic steps, each compiling and passing its own crate's tests, a
full-workspace test run and a compiled `.exe` checkpoint before moving on.

### What changes

- `bm_format::model::Sample`/`Pattern` each gain a `uuid: String` field.
  `#[serde(default = "new_uuid")]` makes it optional in the JSON: a `1.0`
  file without one gets a freshly generated uuid per sample/pattern during
  deserialization.
- `Pattern.sample` and `Track.sequence[]` now hold a **uuid**, not an id.
  `id` stays in the model purely as a label; nothing looks it up by it
  internally any more.
- Migration (`bm_format::migrate`, run from `parse_composition` only when
  `metadata.version == "1.0"`): builds an id→uuid map from the
  newly-generated uuids, rewrites `pattern.sample` and every
  `track.sequence` entry from the old id string to the matching uuid, then
  bumps `metadata.version` to `"1.1"` in memory. A file already at `1.1`
  skips this — its references are uuids as written. Saving a migrated
  file writes it back as `1.1` (a one-way upgrade, same as any other
  format bump); there is no downgrade path.
- Validation's duplicate/unknown-reference checks move to uuid; id
  uniqueness is still checked too (it stays meaningful as a label — two
  samples named the same would be confusing in the UI even though nothing
  breaks internally).
- Every internal lookup table that was keyed by id (the resolved
  timeline's `Clip`/`ResolvedStep`, `bm-render`'s/`bm-session`'s decoded-
  audio maps, `bm-project`'s declared-files map, `bm-gui`'s selection/
  color/grid caches) is rekeyed by uuid. `id` is read only at the point
  something is actually displayed to the user (a list row, a block label,
  a tooltip) — a rename will, once this lands, never need to cascade
  anywhere.

### Step breakdown

1. **`bm-format`** — model + migration + validation, format version
   `1.1`. Tested in isolation (`cargo test -p bm-format`): a `1.0` fixture
   migrates correctly (uuids generated, references rewritten, version
   bumped), a `1.1` fixture round-trips unchanged, duplicate/unknown-uuid
   validation works.
2. **`bm-timeline`** — `Clip.pattern_id` → `pattern_uuid`,
   `ResolvedStep.sample_id` → `sample_uuid`; `resolve()`'s internal pattern
   map keyed by uuid. `cargo test -p bm-timeline`.
3. **`bm-render` / `bm-session`** — the decoded-audio `HashMap`s rekeyed
   by sample uuid (`render_tracks_multi`, `render_pattern_multi`,
   `Session::samples`). `cargo test -p bm-render -p bm-session`.
4. **`bm-project`** — `declared_files` rekeyed by sample uuid;
   `SampleReport` gains `sample_uuid` alongside the existing (display-only)
   `sample_id`. `cargo test -p bm-project`.
5. **`bm-gui`** — `ViewState.selected_sample/selected_pattern/grids/
   sample_colors` rekeyed by uuid; `Transport`'s preview keys switch to
   uuid (so renaming an id never requires rebuilding the audio engine);
   `Loaded::sample_label`/`pattern_label` added as the one place a uuid is
   turned back into its displayed id, used by the arrangement's clip
   labels/tooltips and the pattern properties' sample row. `cargo test -p
   bm-gui`, then `cargo test --workspace`.
6. **`bm` CLI** — the two `session.samples.get(...)` call sites follow the
   rekey (display still prints `sample.id`, only the lookup changes).
7. **Docs** — `specs/format.md` (version `1.1`, the uuid field, what
   `sample`/`sequence` reference now, the migration note); this section
   marked **implemented**.

**Checkpoint** — `cargo test --workspace` passed (every crate above, plus
`bm-gui`'s and `bm`'s own test suites); `bm.exe` and `bm-gui.exe` built for
the user to confirm the demo song (still a `1.0` file on disk) loads,
plays and looks exactly as before, and that Save writes it back out as
`1.1` with uuids added (both confirmed directly, via a throwaway
load/save/reload harness, ahead of the user's own live test). The demo
song in the repository has since been saved as `1.1`.

### Sample/Pattern `id` is now editable (implemented)

The original ask, now the small, cascade-free change it was meant to be:
double-click the **Sample** row (Samples > Properties) or the **Pattern**
row (Patterns > Properties) to rename it, exactly the same inline
text-edit mechanism as Title/Author (`panels::editable_id_row`, the
`editable_text_row` sibling for this case) — Enter/Tab/click-away commits,
Escape cancels. The only difference from Title/Author: a candidate id is
rejected (shown in `ERR_COLOR`, left in edit mode instead of closing it)
when it is blank or already used by another sample/pattern, since `id`
staying unique within its own list is still a format rule
(`bm_format::validate`'s `DuplicateSampleId`/`DuplicatePatternId`) — a
collision would make the file fail to reopen, so the GUI never lets one
through, rather than letting a bad Save discover it later.

- `view::LabelTarget`/`LabelEdit` (`ViewState.editing_label`): the same
  shape as `MetadataField`/`MetadataEdit`, kept separate because what is
  being edited is identified by a sample/pattern's **uuid** (there can be
  any number of them), not a fixed enum variant.
- Committing only ever writes `sample.id`/`pattern.id` — nothing else
  needs to change, confirming the uuid migration's whole point: `Clip`,
  `ResolvedStep`, every cache and the audio engine's preview keys are all
  uuid-keyed, so a rename never cascades and never requires rebuilding
  the timeline, session or `Transport`.

### Sample `color` is now editable (implemented)

A **Color** row right below **Sample** (Samples > Properties): a swatch
that opens a small popup on **double-click** (the same gesture as the `id`
rows; a single click must not open anything). The picker is the classic
**honeycomb** of a standard, fixed palette (`honeycomb::picker`):

- a large hexagon of 127 hexagonal cells, **white in the middle**, one hue
  per direction, stronger towards the edge (the two outer rings also darken);
- under it, a row of 13 **grays**, white to black.

One click on a cell applies the color and closes the popup; Escape or a
click outside closes it without picking. The sample's current color is
outlined when it belongs to the palette; any other color (like the default
ones, from `palette::SAMPLE_COLORS`) is kept, with no cell marked. No alpha
and no RGB/hex input.

Persisted in the `.bm1` as `Sample.color: Option<String>` (`"#RRGGBB"`,
validated by `bm_format::validate`'s `InvalidColor`) — an **additive**
format change, no version bump needed (same as `rootNote`/`rootOctave`:
optional, so every `1.0`/`1.1` file written before this still reads fine).

- `palette::to_hex`/`from_hex` convert between `Color32` and the stored
  string. A sample with no stored `color` keeps the previous behavior:
  `ViewState::new` assigns one from `palette::sample_color`, by the
  sample's position among `samples[]`.
- The palette, its geometry and its hit testing live in `honeycomb.rs`,
  apart from `panels::editable_color_row` (the swatch and popup shell), so
  each is testable on its own. The popup's open state is egui's own
  (`egui::Popup`), not part of `ViewState`.
- Picking a color writes `sample.color` (as hex) and
  `view.sample_colors` (the cache every other view — list rows, the
  arrangement's clips and track swatches — already reads from) in the
  same step, so the change shows up everywhere at once.

## Open questions (not yet decided, steps 2-4 and beyond)

- The interaction model for samples/patterns/tracks (inline editing, like
  metadata's text fields, vs. a form/dialog — patterns and tracks in
  particular have more structure than a flat set of fields) is still to be
  decided per step.
- Undo/redo: not started, no decision yet on whether/how.
