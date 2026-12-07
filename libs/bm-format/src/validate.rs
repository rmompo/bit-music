//! Semantic validation of the deserialized model (business rules `serde`
//! cannot enforce on its own) and resolution of the default
//! `sample.rootNote`/`rootOctave` values from `metadata.others`.

use std::collections::HashSet;

use thiserror::Error;

use crate::model::{Composition, Metadata};
use crate::note::{self, NoteParseError};

const DEFAULT_ROOT_NOTE_KEY: &str = "sampleDefaultNote";
const DEFAULT_ROOT_OCTAVE_KEY: &str = "sampleDefaultOctave";
const FALLBACK_ROOT_NOTE: &str = "C";
const FALLBACK_ROOT_OCTAVE: u8 = 4;

/// `.bm1` **format** versions this build of `bm` understands —
/// distinct from `bm`'s own tool version (`env!("CARGO_PKG_VERSION")`,
/// printed by `bm version`). `metadata.version` in a loaded composition
/// must be one of these, or it is rejected: this is what makes `version` a
/// real compatibility guard instead of decorative metadata. `1.0` is
/// always transparently upgraded to `1.1` by `crate::parse_composition`
/// before validation ever sees it (see `crate::migrate`), so by the time
/// `validate` runs, `"1.0"` only ever appears here as "still an accepted
/// version to read", never as what a composition stays at.
pub const SUPPORTED_FORMAT_VERSIONS: [&str; 2] = ["1.0", "1.1"];

#[derive(Debug, Error)]
pub enum ValidationError {
    #[error("pattern '{id}': steps length must be a multiple of 4 (got {len})")]
    StepsNotMultipleOfFour { id: String, len: usize },

    #[error("pattern '{id}': invalid note '{note}' at steps[{index}]: {source}")]
    InvalidNote {
        id: String,
        index: usize,
        note: String,
        #[source]
        source: NoteParseError,
    },

    #[error("track '{track_id}': reference to unknown pattern uuid '{pattern_uuid}'")]
    UnknownPatternReference { track_id: String, pattern_uuid: String },

    #[error("pattern '{pattern_id}': reference to unknown sample uuid '{sample_uuid}'")]
    UnknownSampleReference {
        pattern_id: String,
        sample_uuid: String,
    },

    #[error("sample '{id}': invalid rootNote '{note}'")]
    InvalidRootNote { id: String, note: String },

    #[error("sample '{id}': rootOctave out of range (0-8), got {octave}")]
    RootOctaveOutOfRange { id: String, octave: u8 },

    #[error("sample '{id}': invalid color '{color}' (must be '#RRGGBB')")]
    InvalidColor { id: String, color: String },

    #[error("metadata.others['{DEFAULT_ROOT_NOTE_KEY}'] is invalid: '{0}'")]
    InvalidDefaultRootNote(String),

    #[error("metadata.others['{DEFAULT_ROOT_OCTAVE_KEY}'] is invalid: '{0}' (must be an integer 0-8)")]
    InvalidDefaultRootOctave(String),

    #[error(
        "unsupported metadata.version '{found}' (this build of bm supports: {})",
        SUPPORTED_FORMAT_VERSIONS.join(", ")
    )]
    UnsupportedFormatVersion { found: String },

    #[error("metadata.bpm must be greater than 0")]
    InvalidBpm,

    #[error("metadata.stepsPerBeat must be greater than 0")]
    InvalidStepsPerBeat,

    #[error("two samples share the same id '{id}'")]
    DuplicateSampleId { id: String },

    #[error("two patterns share the same id '{id}'")]
    DuplicatePatternId { id: String },

    #[error("two tracks share the same id '{id}'")]
    DuplicateTrackId { id: String },

    #[error("two samples share the same uuid '{uuid}'")]
    DuplicateSampleUuid { uuid: String },

    #[error("two patterns share the same uuid '{uuid}'")]
    DuplicatePatternUuid { uuid: String },
}

/// Resolves the default `rootNote`/`rootOctave` for samples that don't
/// specify one: first looks in `metadata.others` (`sampleDefaultNote` /
/// `sampleDefaultOctave`), and falls back to "C"/4 if those aren't there.
pub fn resolve_sample_defaults(metadata: &Metadata) -> Result<(String, u8), ValidationError> {
    let default_note = match find_other(metadata, DEFAULT_ROOT_NOTE_KEY) {
        Some(value) => {
            if !note::is_valid_note_name(value) {
                return Err(ValidationError::InvalidDefaultRootNote(value.to_string()));
            }
            value.to_string()
        }
        None => FALLBACK_ROOT_NOTE.to_string(),
    };

    let default_octave = match find_other(metadata, DEFAULT_ROOT_OCTAVE_KEY) {
        Some(value) => value
            .parse::<u8>()
            .ok()
            .filter(|o| *o <= 8)
            .ok_or_else(|| ValidationError::InvalidDefaultRootOctave(value.to_string()))?,
        None => FALLBACK_ROOT_OCTAVE,
    };

    Ok((default_note, default_octave))
}

/// Fills `root_note`/`root_octave` on every sample that omits them, using
/// the defaults from `resolve_sample_defaults`. After this call every
/// sample has both fields set.
pub fn apply_sample_defaults(composition: &mut Composition) -> Result<(), ValidationError> {
    let (default_note, default_octave) = resolve_sample_defaults(&composition.metadata)?;
    for sample in &mut composition.samples {
        if sample.root_note.is_none() {
            sample.root_note = Some(default_note.clone());
        }
        if sample.root_octave.is_none() {
            sample.root_octave = Some(default_octave);
        }
    }
    Ok(())
}

fn find_other<'a>(metadata: &'a Metadata, key: &str) -> Option<&'a str> {
    metadata
        .others
        .iter()
        .find(|kv| kv.key == key)
        .map(|kv| kv.value.as_str())
}

/// Whether `s` is `"#RRGGBB"`: a `#` followed by exactly 6 hex digits.
/// This crate has no notion of a color type of its own (no UI dependency
/// here) — it only needs to confirm the stored string is well-formed; the
/// UI is what actually interprets it as a color.
fn is_valid_hex_color(s: &str) -> bool {
    s.len() == 7
        && s.starts_with('#')
        && s[1..].chars().all(|c| c.is_ascii_hexdigit())
}

pub fn validate(composition: &Composition) -> Result<(), ValidationError> {
    if !SUPPORTED_FORMAT_VERSIONS.contains(&composition.metadata.version.as_str()) {
        return Err(ValidationError::UnsupportedFormatVersion {
            found: composition.metadata.version.clone(),
        });
    }
    if composition.metadata.bpm == 0 {
        return Err(ValidationError::InvalidBpm);
    }
    if composition.metadata.steps_per_beat == 0 {
        return Err(ValidationError::InvalidStepsPerBeat);
    }
    // An empty composition (no samples/patterns/tracks yet) is a valid,
    // structurally sound starting point — e.g. a freshly created one, not
    // yet filled in — so this is intentionally not an error.

    let mut sample_ids: HashSet<&str> = HashSet::new();
    let mut sample_uuids: HashSet<&str> = HashSet::new();
    for sample in &composition.samples {
        if !sample_ids.insert(sample.id.as_str()) {
            return Err(ValidationError::DuplicateSampleId {
                id: sample.id.clone(),
            });
        }
        if !sample_uuids.insert(sample.uuid.as_str()) {
            return Err(ValidationError::DuplicateSampleUuid {
                uuid: sample.uuid.clone(),
            });
        }

        if let Some(root_note) = &sample.root_note {
            if !note::is_valid_note_name(root_note) {
                return Err(ValidationError::InvalidRootNote {
                    id: sample.id.clone(),
                    note: root_note.clone(),
                });
            }
        }

        if let Some(root_octave) = sample.root_octave {
            if root_octave > 8 {
                return Err(ValidationError::RootOctaveOutOfRange {
                    id: sample.id.clone(),
                    octave: root_octave,
                });
            }
        }

        if let Some(color) = &sample.color {
            if !is_valid_hex_color(color) {
                return Err(ValidationError::InvalidColor {
                    id: sample.id.clone(),
                    color: color.clone(),
                });
            }
        }
    }

    let mut pattern_ids: HashSet<&str> = HashSet::new();
    let mut pattern_uuids: HashSet<&str> = HashSet::new();
    for pattern in &composition.patterns {
        if !pattern_ids.insert(pattern.id.as_str()) {
            return Err(ValidationError::DuplicatePatternId {
                id: pattern.id.clone(),
            });
        }
        if !pattern_uuids.insert(pattern.uuid.as_str()) {
            return Err(ValidationError::DuplicatePatternUuid {
                uuid: pattern.uuid.clone(),
            });
        }

        if !sample_uuids.contains(pattern.sample.as_str()) {
            return Err(ValidationError::UnknownSampleReference {
                pattern_id: pattern.id.clone(),
                sample_uuid: pattern.sample.clone(),
            });
        }

        if pattern.steps.len() % 4 != 0 {
            return Err(ValidationError::StepsNotMultipleOfFour {
                id: pattern.id.clone(),
                len: pattern.steps.len(),
            });
        }

        for (index, step) in pattern.steps.iter().enumerate() {
            if let Some(raw_note) = step {
                if let Err(source) = note::parse_note(raw_note) {
                    return Err(ValidationError::InvalidNote {
                        id: pattern.id.clone(),
                        index,
                        note: raw_note.clone(),
                        source,
                    });
                }
            }
        }
    }

    let mut track_ids: HashSet<&str> = HashSet::new();
    for track in &composition.arrangement.tracks {
        if !track_ids.insert(track.id.as_str()) {
            return Err(ValidationError::DuplicateTrackId {
                id: track.id.clone(),
            });
        }

        for slot in track.sequence.iter().flatten() {
            if !pattern_uuids.contains(slot.as_str()) {
                return Err(ValidationError::UnknownPatternReference {
                    track_id: track.id.clone(),
                    pattern_uuid: slot.clone(),
                });
            }
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Arrangement, KeyValue, Pattern, Sample, Track};

    fn valid_composition(version: &str) -> Composition {
        Composition {
            metadata: Metadata {
                version: version.to_string(),
                title: "test".to_string(),
                bpm: 120,
                steps_per_beat: 4,
                others: Vec::<KeyValue>::new(),
            },
            samples: vec![Sample {
                id: "s".to_string(),
                uuid: "su".to_string(),
                file: "s.wav".to_string(),
                root_note: Some("C".to_string()),
                root_octave: Some(4),
                color: None,
            }],
            patterns: vec![Pattern {
                id: "p".to_string(),
                uuid: "pu".to_string(),
                sample: "su".to_string(),
                steps: vec![Some("C4".to_string()), None, None, None],
            }],
            arrangement: Arrangement {
                tracks: vec![Track {
                    id: "t".to_string(),
                    sequence: vec![Some("pu".to_string())],
                }],
            },
        }
    }

    #[test]
    fn accepts_a_supported_format_version() {
        assert!(validate(&valid_composition("1.0")).is_ok());
    }

    #[test]
    fn rejects_an_unsupported_format_version() {
        let err = validate(&valid_composition("2.0")).unwrap_err();
        assert!(matches!(
            err,
            ValidationError::UnsupportedFormatVersion { found } if found == "2.0"
        ));
    }

    #[test]
    fn an_empty_composition_is_a_valid_starting_point() {
        // No samples, no patterns, no tracks: e.g. a freshly created
        // composition, not yet filled in. Structurally sound metadata is
        // still required (version, bpm, stepsPerBeat).
        let mut empty = valid_composition("1.0");
        empty.samples.clear();
        empty.patterns.clear();
        empty.arrangement.tracks.clear();
        assert!(validate(&empty).is_ok());
    }

    #[test]
    fn accepts_a_well_formed_sample_color() {
        let mut c = valid_composition("1.0");
        c.samples[0].color = Some("#1A2B3C".to_string());
        assert!(validate(&c).is_ok());
    }

    #[test]
    fn rejects_a_malformed_sample_color() {
        for bad in ["1A2B3C", "#1A2B3", "#GGGGGG", "#1a2b3c4"] {
            let mut c = valid_composition("1.0");
            c.samples[0].color = Some(bad.to_string());
            let err = validate(&c).unwrap_err();
            assert!(matches!(err, ValidationError::InvalidColor { .. }), "{bad:?} should be rejected");
        }
    }
}
