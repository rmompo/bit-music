# bit-music composition format

This document is the **shared contract** between every component of the
project: `bm` reads and plays it, `bm-gui` reads it and plays it too, and
is gaining the ability to write it (see
[`bm-gui/specs/editing.md`](../bm-gui/specs/editing.md)). Any change here
affects all of them.

## File and extension

The content is JSON, but the file extension is **`.bm1`** (e.g.
`song1.bm1`), not `.json` — it unambiguously identifies the format.

A composition can also travel together with its samples as a
[`.bmz` package](#packages-bmz).

## Overall structure

```json
{
  "metadata": { "...": "..." },
  "samples": [ { "...": "..." } ],
  "patterns": [ { "...": "..." } ],
  "arrangement": { "tracks": [ { "...": "..." } ] }
}
```

## `metadata`

| Field | Type | Required | Description |
|---|---|---|---|
| `version` | string | yes | format version; only the versions listed under [Supported format versions](#supported-format-versions) are accepted |
| `title` | string | yes | composition title |
| `bpm` | integer > 0 | yes | beats per minute |
| `stepsPerBeat` | integer > 0 | no (default `4`) | how many `pattern.steps` fit in one beat. See [Timing: from step to real time](#timing-from-step-to-real-time) |
| `others` | array of `{key, value}` | no (default `[]`) | generic fields without enough identity to deserve their own dedicated field |

`others` is also used to configure default values recognized by the format
(see [Sample defaults](#sample-defaults-in-metadataothers)).

### Supported format versions

The tools currently accept format versions **`1.0`** and **`1.1`**. A
composition whose `metadata.version` is anything else is rejected instead
of being read with the wrong assumptions. `bm version` prints the tool
version and the supported format versions.

`1.0` is transparently upgraded to `1.1` the moment it is read (see
[Identity: `uuid` vs. `id`](#identity-uuid-vs-id) below) — nothing needs to
touch an old file by hand, and nothing valid in `1.0` stops being valid.
Saving a composition that went through this upgrade writes it back out as
`1.1`; there is no downgrade path.

## Identity: `uuid` vs `id`

Since format version `1.1`, `samples[]` and `patterns[]` each carry two
separate identifiers that used to be the same field:

- **`uuid`**: the real, stable reference — what `patterns[].sample` and
  `arrangement.tracks[].sequence[]` actually point to. Assigned once
  (generated when a sample/pattern is created, or by the `1.0` → `1.1`
  upgrade for an older file) and never meant to change afterwards.
- **`id`**: a purely cosmetic display label. Free to rename at any time —
  since nothing references a sample or pattern by `id` any more, renaming
  one never breaks anything that uses it. Still required to be unique
  within its own list, for the user's own sanity, even though nothing
  internally depends on that uniqueness.

A `1.0` file has no `uuid` field: reading one generates a fresh uuid per
sample/pattern and rewrites `patterns[].sample` /
`arrangement.tracks[].sequence[]` from the old `id` strings to the new
uuids, the same way validation or any other read-time step works —
invisibly, every time such a file is opened. Until the file is saved, the
uuids are therefore different on each read.

In a `1.1` file nothing is rewritten: references must be uuids. A
sample or pattern written without a `uuid` still gets a generated one,
but nothing in the file can be referring to it.

## `samples[]`

An audio sample together with the note/octave it was originally recorded
at (**root note / root key**, standard sampler terminology: the reference
note with no transposition, needed for the engine to compute the
pitch-shift when playing it at any other note).

| Field | Type | Required | Description |
|---|---|---|---|
| `id` | string | yes | cosmetic display label, unique within `samples[]` |
| `uuid` | string | no (`1.1` default: generated) | the real reference, used by `patterns[].sample`. See [Identity](#identity-uuid-vs-id) |
| `file` | string | yes | path to the audio file (`.wav`), absolute or relative (see [Sample path resolution](#sample-path-resolution)) |
| `rootNote` | string | no | note the sample is recorded at. Format: `<letter A-G><optional accidental # or b>`, e.g. `"C"`, `"C#"`, `"Eb"`. If omitted, resolved from the default (see below) |
| `rootOctave` | integer 0-8 | no | octave it's recorded at. If omitted, resolved from the default |
| `color` | string | no | `"#RRGGBB"`, the color this sample (and the patterns/clips that play it) is drawn with in the UI. Purely cosmetic — nothing about audio or resolution depends on it. If omitted, the UI assigns one from its own palette, by the sample's position |

### Sample path resolution

`file` can be:
- **absolute**: used as-is.
- **relative** (including the case of just a bare file name, no directory,
  e.g. `"kick.wav"`): resolved with **the directory the `.bm1` itself
  lives in** as the base, not the working directory the player is run
  from. This lets a composition carry its samples along (in the same
  folder, or a relative one) and move together with them without breaking
  references.

Relative paths are preferred for this reason — it's what makes a
composition portable.

### Sample defaults (in `metadata.others`)

If a sample doesn't specify `rootNote`/`rootOctave`, `metadata.others` is
checked for:

- `sampleDefaultNote` (e.g. `"C"`)
- `sampleDefaultOctave` (e.g. `"4"`)

If those aren't there either, the final default is **`C4`** (bit-music
convention: no transposition = C at the center octave).

## `patterns[]`

A reusable "chunk": a `sample` (referenced by uuid) played following a
sequence of notes or silences.

| Field | Type | Required | Description |
|---|---|---|---|
| `id` | string | yes | cosmetic display label, unique within `patterns[]` |
| `uuid` | string | no (`1.1` default: generated) | the real reference, used by `arrangement.tracks[].sequence`. See [Identity](#identity-uuid-vs-id) |
| `sample` | string | yes | **uuid** of an element in `samples[]` |
| `steps` | array of (string \| `null`) | yes | note sequence. Length **must be a multiple of 4** |

Each element of `steps` is:
- `null` → silence at that step
- a **full note**: `<letter A-G><optional accidental # or b><octave 0-8>`, the
  way DAWs write it, e.g. `"C4"`, `"C#4"`, `"Db3"`

Note letters are case-insensitive (`"c#4"` is accepted). Enharmonic spellings
(`C#4` and `Db4`) are the same pitch. The accidental goes before the octave, as
in `sample.rootNote` (`"C#"`, `"Eb"`); the older spelling with the accidental
after the octave (`"C4#"`, `"D3b"`) is still **accepted when reading**, so
existing compositions keep working, but the tools write and document the
canonical one. (The accidental can appear once, in one place: `"C#4#"` is
rejected.) Accepting both spellings needs no format version of its own:
nothing that was valid stops being valid.

Each `step` lasts a fixed unit of time (the pattern's "grid"). The exact
step↔real-time relationship is derived from `metadata.bpm` and
`metadata.stepsPerBeat` — see [Timing: from step to real time](#timing-from-step-to-real-time).

### Timing: from step to real time

```
secondsPerBeat = 60 / bpm
secondsPerStep = secondsPerBeat / stepsPerBeat
```

With the default `stepsPerBeat = 4`, each `step` is a **sixteenth note**
assuming 4/4 time — i.e. a pattern of length 4 lasts exactly 1 beat, one of
length 16 lasts a full 4/4 bar. This also matches the rule that
`steps.length` be a multiple of 4: by default, every pattern lasts a whole
number of beats.

Example with `bpm=120`, `stepsPerBeat=4` (default): secondsPerBeat = 0.5,
secondsPerStep = 0.125s (125ms).

If `stepsPerBeat` is changed (e.g. to 3 for triplets, or 8 for
thirty-second notes), each step's duration adjusts accordingly — the
multiple-of-4 rule on `steps.length` doesn't change, it stays a fixed rule
of the format independent of the `stepsPerBeat` value.

## `arrangement.tracks[]`

The tracks that play **in parallel** with each other, each chaining
`patterns` by uuid over time. Tracks are not given a `uuid` of their own
(nothing references a track by id), so `id` stays both a track's label and
its key.

| Field | Type | Required | Description |
|---|---|---|---|
| `id` | string | yes | track identifier |
| `sequence` | array of (string \| `null`) | yes | patterns chained over time |

Each element of `sequence` is:
- `null` → gap/silence at that position (column)
- the **uuid** of an element in `patterns[]`

A `sequence` may be empty: that is a silent track, and it does not define any
column of the grid.

### Synchronization between tracks (grid/column model)

`arrangement` is thought of as a **grid**: each position `i` of `sequence`
is a "column" shared by every track.

1. **Duration of column `i`** = the longest `steps.length` among every
   pattern occupying position `i` in any track (`null` doesn't contribute
   duration).
2. If every track has `null` in column `i` at the same time (nobody
   defines its duration), the column lasts the minimum unit: **4 steps**.
3. If a track's `sequence` is shorter than the arrangement's total number
   of columns, it **loops** (repeats its own sequence from the start)
   until it covers them all.
4. A trailing `null` in a `sequence` is valid and meaningful: if that
   sequence is the longest one, it adds trailing silence to the
   composition; if the track loops, it becomes the gap between one
   repetition and the next. There is no special case that forbids or
   reorders `null` at any position.

## Validation rules

A composition is accepted only if all of these hold (the checks are in
`bm-format`, so every tool applies the same ones):

- `metadata.version` is a supported format version, `metadata.bpm > 0` and
  `metadata.stepsPerBeat > 0`.
- `samples`, `patterns` and `arrangement.tracks` may each be empty (e.g. a
  freshly created composition, not yet filled in).
- Ids are unique within their own list (samples, patterns, tracks), and so
  are uuids (within samples, and within patterns).
- Every `patterns[].sample` names an existing sample **uuid**, and every
  non-`null` `sequence` element names an existing pattern **uuid**.
- Every `steps` list has a length that is a multiple of 4, and every
  non-`null` element is a valid full note (octave 0-8).
- `rootNote` (when present) is a valid note name and `rootOctave` (when
  present) is 0-8; the same goes for `sampleDefaultNote` and
  `sampleDefaultOctave` in `metadata.others`.
- `color` (when present) is exactly `"#RRGGBB"` (a `#` followed by 6 hex
  digits).

Malformed JSON (a missing required field, a wrong type) is reported
separately, as a shape error, before these rules are checked. `bm
check-integrity` runs all of this without touching the audio files; `bm
check-samples` additionally checks that every sample file exists and is a
well-formed `.wav`.

## Saving

Writing a composition serializes it as it was read, which means after the
read-time steps above, not byte for byte as it was on disk:

- the version is `1.1`, with a `uuid` on every sample and pattern;
- `rootNote`/`rootOctave` are written on every sample, including the ones
  that had been taken from the defaults;
- `stepsPerBeat` and `others` are always written;
- `sample.file` is written exactly as it was declared, never as the
  resolved absolute path.

## Packages (`.bmz`)

A `.bmz` is a zip (deflate) holding a composition and its samples:

```
bm1/<name>.bm1      the composition
samples/...         the audio files it references
```

- In the packaged `.bm1`, every `sample.file` is rewritten to
  `../samples/...`.
- A sample declared with a relative path that stays inside the
  composition's folder keeps that folder structure under `samples/`. An
  absolute path, or one that uses `..`, is flattened to
  `<folder>/<file>`, adding parent folders (or a numeric suffix) only to
  avoid a collision.
- A sample that cannot be read is left out of the zip; the composition
  still references it, and the tool reports it.
- Reading takes the first `.bm1` under `bm1/`, or else the first `.bm1`
  anywhere in the zip. Samples are resolved inside the archive, and the
  whole package is held in memory.

Today only `bm-gui` opens and writes packages; the `bm` command-line
player reads `.bm1` files only.

## Playback semantics

The format is played like a sampler/tracker. This is the reference behavior,
so that every player and the editor agree:

- Each sounding step **triggers its sample** at the start of that step
  (`stepIndex * secondsPerStep`).
- The sample is **pitch-shifted by resampling**, relative to its root note:
  a note `n` semitones above the root plays at `2^(n/12)` times the speed, so
  higher notes are shorter and lower notes are longer.
- The sample **plays to its end**: a following step does not cut it off, and
  the format has no note length or envelope. Voices that overlap are summed.
- Audio keeps each sample's real channel count: a composition where every
  sample is mono mixes and plays at one channel, exactly as before; one
  with a stereo sample mixes and plays in real stereo (a narrower, mono
  sample sharing it is duplicated to both channels, not downmixed). Every
  track is summed into one signal, per channel. If the sum would exceed
  full scale it is scaled down so it does not clip. See
  [`stereo-audio.md`](stereo-audio.md).
- Samples at other sample rates are converted to the output rate; this does
  not change pitch or duration.

## Full example

See [`demos/songs/song1.bm1`](../demos/songs/song1.bm1).

## Open items

- Valid range for `steps.length` beyond "multiple of 4" (upper bound?).
- Note length / envelope, and explicit stereo placement (panning a note or
  a track independently of its sample's own channels), are not part of the
  format yet; adding them would be a new format version.
