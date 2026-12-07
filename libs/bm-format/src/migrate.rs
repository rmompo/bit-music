//! Format migration: upgrading an in-memory composition parsed from an
//! older `.bm1` version so the rest of the tools only ever have to deal
//! with the current one.
//!
//! Today this is a single step, `1.0` -> `1.1` (see
//! `crate::model`'s doc comment for what changed): a `1.0` file has no
//! `uuid` on its samples/patterns (deserializing one already generated a
//! fresh uuid per sample/pattern — see `model::new_uuid`, used as serde's
//! `#[serde(default)]`), and `Pattern.sample`/`Track.sequence[]` still hold
//! the *old* id strings. This module's job is only the second half:
//! rewriting those references from id to the matching (newly generated)
//! uuid, so every version from `1.1` onwards agrees on what a reference
//! actually is.

use std::collections::HashMap;

use crate::model::Composition;

/// Rewrites `pattern.sample` and every `track.sequence` entry from the old
/// id string to the matching sample/pattern uuid. Call only on a
/// composition whose `metadata.version` was `"1.0"` when it was
/// deserialized (so every sample/pattern just got a freshly generated
/// uuid to migrate onto); a reference that doesn't match any known id is
/// left untouched — `validate::validate` reports it as an unknown
/// reference, exactly as it would have before this existed.
pub fn migrate_v1_0_references(composition: &mut Composition) {
    let sample_uuid_by_id: HashMap<String, String> = composition
        .samples
        .iter()
        .map(|s| (s.id.clone(), s.uuid.clone()))
        .collect();
    let pattern_uuid_by_id: HashMap<String, String> = composition
        .patterns
        .iter()
        .map(|p| (p.id.clone(), p.uuid.clone()))
        .collect();

    for pattern in &mut composition.patterns {
        if let Some(uuid) = sample_uuid_by_id.get(&pattern.sample) {
            pattern.sample = uuid.clone();
        }
    }
    for track in &mut composition.arrangement.tracks {
        for slot in &mut track.sequence {
            if let Some(id) = slot
                && let Some(uuid) = pattern_uuid_by_id.get(id)
            {
                *slot = Some(uuid.clone());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Arrangement, Metadata, Pattern, Sample, Track};

    fn composition_before_migration() -> Composition {
        // As if freshly deserialized from a 1.0 file: ids as the real
        // references, uuid already filled in by serde's default (distinct
        // per sample/pattern, as `new_uuid` would produce).
        Composition {
            metadata: Metadata {
                version: "1.0".to_string(),
                title: "t".to_string(),
                bpm: 120,
                steps_per_beat: 4,
                others: vec![],
            },
            samples: vec![Sample {
                id: "kick".to_string(),
                uuid: "uuid-kick".to_string(),
                file: "kick.wav".to_string(),
                root_note: None,
                root_octave: None,
                color: None,
            }],
            patterns: vec![Pattern {
                id: "kickA".to_string(),
                uuid: "uuid-kickA".to_string(),
                sample: "kick".to_string(), // old-style: an id, not a uuid yet
                steps: vec![Some("C4".to_string()), None, None, None],
            }],
            arrangement: Arrangement {
                tracks: vec![Track {
                    id: "t".to_string(),
                    sequence: vec![Some("kickA".to_string()), None],
                }],
            },
        }
    }

    #[test]
    fn rewrites_pattern_sample_and_track_sequence_from_id_to_uuid() {
        let mut c = composition_before_migration();
        migrate_v1_0_references(&mut c);
        assert_eq!(c.patterns[0].sample, "uuid-kick");
        assert_eq!(c.arrangement.tracks[0].sequence[0].as_deref(), Some("uuid-kickA"));
        assert_eq!(c.arrangement.tracks[0].sequence[1], None);
    }

    #[test]
    fn a_dangling_reference_is_left_untouched() {
        let mut c = composition_before_migration();
        c.patterns[0].sample = "nope".to_string();
        migrate_v1_0_references(&mut c);
        // Unknown id: nothing to rewrite it to, left as-is for validation
        // to report as an unknown reference.
        assert_eq!(c.patterns[0].sample, "nope");
    }
}
