//! Everything that touches the file system for a composition: loading a
//! `.bm1`, resolving its sample paths relative to it, checking that the
//! referenced samples exist, and bundling a composition with its samples
//! into a portable `.bmz` package (see [`package`]).
//!
//! This crate never prints; it returns values and structured errors so each
//! application decides how to present them.

pub mod package;

use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use bm_format::{Composition, FormatError};
use bm_wav::WavError;
use thiserror::Error;

pub use package::{PackageError, PackageReport, load_bmz, write_package};

#[derive(Debug, Error)]
pub enum ProjectError {
    #[error("could not read file '{path}': {source}")]
    Io {
        path: String,
        #[source]
        source: std::io::Error,
    },

    #[error(transparent)]
    Format(#[from] FormatError),

    #[error("could not read package '{path}': {source}")]
    Zip {
        path: String,
        #[source]
        source: zip::result::ZipError,
    },

    #[error("'{path}' is not a bit-music package (it has no .bm1 file inside)")]
    NoComposition { path: String },

    #[error("could not serialize composition for '{path}': {source}")]
    Serialize {
        path: String,
        #[source]
        source: serde_json::Error,
    },
}

/// Where a project's bytes live: the real file system, or an in-memory
/// `.bmz` archive, already fully decompressed at load time and keyed by the
/// zip entry name each `sample.file` was resolved to (see [`load_bmz`]).
#[derive(Debug, Clone)]
pub enum SampleSource {
    Disk,
    Archive(Arc<HashMap<String, Vec<u8>>>),
}

impl SampleSource {
    /// Reads the bytes of `file` (a `Project.composition.samples[].file`
    /// value, already resolved by [`load`] or [`load_bmz`]).
    pub fn read(&self, file: &str) -> std::io::Result<Vec<u8>> {
        match self {
            SampleSource::Disk => std::fs::read(file),
            SampleSource::Archive(entries) => entries.get(file).cloned().ok_or_else(|| {
                std::io::Error::new(
                    std::io::ErrorKind::NotFound,
                    format!("'{file}' not found in the package"),
                )
            }),
        }
    }
}

/// A loaded, validated composition together with where it came from.
#[derive(Debug, Clone)]
pub struct Project {
    /// Path of the file this project was opened from: a `.bm1` or a
    /// `.bmz`.
    pub path: PathBuf,
    /// The composition. Every `sample.file` is already resolved to a key
    /// usable with `source`: an absolute path (as written, or relative to
    /// the `.bm1`'s directory) for [`SampleSource::Disk`], or a zip entry
    /// name for [`SampleSource::Archive`].
    pub composition: Composition,
    /// Each sample's `file` exactly as written in the `.bm1`, by sample
    /// **uuid** (not its display id, so this stays correct even if `id` is
    /// later renamed) — for showing what is stored, as opposed to the
    /// resolved path, and for planning a `.bmz`'s folder structure.
    pub declared_files: HashMap<String, String>,
    /// Where to read a sample's bytes from.
    pub source: SampleSource,
}

/// Result of checking one sample file.
#[derive(Debug)]
pub struct SampleReport {
    /// Display label, for printing (`bm check-samples`, the GUI's
    /// properties panel).
    pub sample_id: String,
    /// The stable reference, for matching a report back to its sample
    /// without depending on `id` staying the same.
    pub sample_uuid: String,
    /// The (already resolved) path or archive entry that was checked.
    pub file: String,
    /// `Ok` if the file exists and is a well-formed `.wav`.
    pub outcome: Result<(), WavError>,
}

/// Loads a project from `path`: a `.bm1` through [`load`], or a `.bmz`
/// package through [`load_bmz`], dispatched by extension (case-insensitive).
pub fn load_path(path: &Path) -> Result<Project, ProjectError> {
    if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("bmz")) {
        let bytes = std::fs::read(path).map_err(|source| ProjectError::Io {
            path: path.display().to_string(),
            source,
        })?;
        package::load_bmz(&bytes, path.to_path_buf())
    } else {
        load(path)
    }
}

/// Loads a composition from a `.bm1` (JSON) file.
///
/// - `sample.file` can be an absolute or relative path. If relative
///   (including just a bare file name, no directory), it is resolved taking
///   the directory the `.bm1` itself lives in as the starting point — so a
///   composition can bring its samples along in the same folder (or a
///   relative one) without depending on the working directory the caller
///   runs from.
pub fn load(path: &Path) -> Result<Project, ProjectError> {
    let raw = std::fs::read_to_string(path).map_err(|source| ProjectError::Io {
        path: path.display().to_string(),
        source,
    })?;

    let mut composition = bm_format::parse_composition(&raw)?;

    let declared_files = composition
        .samples
        .iter()
        .map(|s| (s.uuid.clone(), s.file.clone()))
        .collect();

    let base_dir = path.parent().unwrap_or_else(|| Path::new("."));
    for sample in &mut composition.samples {
        sample.file = resolve_sample_path(base_dir, &sample.file);
    }

    Ok(Project {
        path: path.to_path_buf(),
        composition,
        declared_files,
        source: SampleSource::Disk,
    })
}

/// Writes `project` back to its own `path` as a `.bm1` (pretty-printed
/// JSON), overwriting whatever is there — the counterpart to [`load`]. To
/// "Save As" a new location, set `project.path` first (`save` always
/// writes there, never prompts).
///
/// Each sample's `file` is written back exactly as declared
/// (`project.declared_files`), not the resolved path `load` leaves in
/// `composition.samples[].file` — so a relative reference (or one meant
/// relative to wherever the `.bm1` will actually live) survives a round
/// trip unchanged instead of being baked into an absolute path from this
/// one session.
pub fn save(project: &Project) -> Result<(), ProjectError> {
    let mut composition = project.composition.clone();
    for sample in &mut composition.samples {
        if let Some(declared) = project.declared_files.get(&sample.uuid) {
            sample.file = declared.clone();
        }
    }
    let json = bm_format::to_json(&composition).map_err(|source| ProjectError::Serialize {
        path: project.path.display().to_string(),
        source,
    })?;
    std::fs::write(&project.path, json).map_err(|source| ProjectError::Io {
        path: project.path.display().to_string(),
        source,
    })
}

/// Writes `project` to `new_path` and makes that its path ("Save As"). A
/// relative sample reference is rewritten so that it still names the same
/// file from the new folder (nothing is copied); an absolute one is left as
/// it is. If writing fails, `project` is not changed.
pub fn save_as(project: &mut Project, new_path: PathBuf) -> Result<(), ProjectError> {
    let mut moved = project.clone();
    for declared in moved.declared_files.values_mut() {
        *declared = rebase(declared, folder_of(&project.path), folder_of(&new_path));
    }
    moved.path = new_path;
    save(&moved)?;
    *project = moved;
    Ok(())
}

/// The folder `file` is in (`.` for a bare file name).
fn folder_of(file: &Path) -> &Path {
    file.parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
}

/// `declared`, a sample reference of a composition in `from`, as it has to be
/// written in a composition in `to`. Stays absolute when there is no relative
/// way between the two (another drive on Windows).
fn rebase(declared: &str, from: &Path, to: &Path) -> String {
    let (from, to) = (normalize(from), normalize(to));
    if Path::new(declared).is_absolute() || from == to {
        return declared.to_string();
    }
    let target = normalize(&from.join(declared));
    relative_to(&target, &to).unwrap_or_else(|| target.to_string_lossy().into_owned())
}

/// `path` made absolute, with its `.` and `..` resolved textually.
fn normalize(path: &Path) -> PathBuf {
    let absolute = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let mut normalized = PathBuf::new();
    for component in absolute.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                normalized.pop();
            }
            other => normalized.push(other),
        }
    }
    normalized
}

/// The `/`-separated path that leads from `base` to `target`, both normalized.
/// `None` if they have nothing in common.
fn relative_to(target: &Path, base: &Path) -> Option<String> {
    let target: Vec<_> = target.components().collect();
    let base: Vec<_> = base.components().collect();
    let common = target.iter().zip(&base).take_while(|(a, b)| a == b).count();
    if common == 0 {
        return None;
    }
    let mut parts = vec!["..".to_string(); base.len() - common];
    parts.extend(target[common..].iter().map(|c| c.as_os_str().to_string_lossy().into_owned()));
    Some(parts.join("/"))
}

/// Checks that every sample `project.composition` references is present and
/// a well-formed `.wav`, reading from `project.source` (paths must already
/// be resolved, as after [`load`] or [`load_bmz`]).
pub fn check_samples(project: &Project) -> Vec<SampleReport> {
    project
        .composition
        .samples
        .iter()
        .map(|sample| {
            let outcome = match &project.source {
                SampleSource::Disk => bm_wav::check_wav(Path::new(&sample.file)),
                SampleSource::Archive(entries) => match entries.get(&sample.file) {
                    Some(bytes) => bm_wav::check_wav_bytes(bytes, &sample.file),
                    None => Err(bm_wav::missing(&sample.file)),
                },
            };
            SampleReport {
                sample_id: sample.id.clone(),
                sample_uuid: sample.uuid.clone(),
                file: sample.file.clone(),
                outcome,
            }
        })
        .collect()
}

/// Resolves a sample's path: absolute as-is, relative against `base_dir`
/// (the `.bm1`'s directory).
fn resolve_sample_path(base_dir: &Path, file: &str) -> String {
    let file_path = Path::new(file);
    if file_path.is_absolute() {
        file.to_string()
    } else {
        base_dir.join(file_path).to_string_lossy().into_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_relative_path_against_base_dir() {
        let base = Path::new("/songs/demo");
        assert_eq!(
            resolve_sample_path(base, "kick.wav"),
            Path::new("/songs/demo/kick.wav").to_string_lossy()
        );
        assert_eq!(
            resolve_sample_path(base, "../samples/kick.wav"),
            Path::new("/songs/demo/../samples/kick.wav").to_string_lossy()
        );
    }

    #[test]
    fn keeps_absolute_path_untouched() {
        let base = Path::new("/songs/demo");
        #[cfg(unix)]
        assert_eq!(
            resolve_sample_path(base, "/etc/samples/kick.wav"),
            "/etc/samples/kick.wav"
        );
    }

    #[test]
    fn load_keeps_the_declared_file_next_to_the_resolved_one() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../demos/songs/song1.bm1");
        let project = load(&path).unwrap();
        let kick = project.composition.samples.iter().find(|s| s.id == "kick").unwrap();
        let declared = &project.declared_files[&kick.uuid];
        assert!(!Path::new(declared).is_absolute());
        assert_ne!(&kick.file, declared);
        assert!(kick.file.ends_with(declared.trim_start_matches("./")));
    }

    #[test]
    fn load_reports_missing_file_as_io_error() {
        let err = load(Path::new("/definitely/not/here.bm1")).unwrap_err();
        assert!(matches!(err, ProjectError::Io { .. }));
    }

    #[test]
    fn check_samples_reports_each_sample_with_its_own_outcome() {
        let dir = std::env::temp_dir().join(format!("bm-project-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        bm_wav::write_wav(&dir.join("good.wav"), &[0.0, 0.5], 44100).unwrap();

        let song = r#"{
            "metadata": { "version": "1.0", "title": "t", "bpm": 120 },
            "samples": [ { "id": "good", "file": "good.wav" },
                         { "id": "gone", "file": "gone.wav" } ],
            "patterns": [ { "id": "p", "sample": "good", "steps": ["C4", null, null, null] } ],
            "arrangement": { "tracks": [ { "id": "t", "sequence": ["p"] } ] }
        }"#;
        std::fs::write(dir.join("song.bm1"), song).unwrap();

        let project = load(&dir.join("song.bm1")).unwrap();
        let reports = check_samples(&project);
        std::fs::remove_dir_all(&dir).ok();

        assert_eq!(reports.len(), 2);
        assert!(reports[0].outcome.is_ok());
        assert!(reports[1].outcome.is_err());
    }

    #[test]
    fn load_reads_from_disk() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../demos/songs/song1.bm1");
        let project = load(&path).unwrap();
        assert!(matches!(project.source, SampleSource::Disk));
    }

    #[test]
    fn load_path_dispatches_by_extension() {
        let bm1 = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../demos/songs/song1.bm1");
        let via_load_path = load_path(&bm1).unwrap();
        assert!(matches!(via_load_path.source, SampleSource::Disk));
        assert_eq!(via_load_path.composition.metadata.title, "Demo");
    }

    #[test]
    fn save_writes_declared_paths_not_the_resolved_ones() {
        let bm1 = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../demos/songs/song1.bm1");
        let mut project = load(&bm1).unwrap();
        // The in-memory sample.file is already resolved (absolute-ish);
        // saving must write the original declared (relative) one back.
        let kick_uuid = project.composition.samples.iter().find(|s| s.id == "kick").unwrap().uuid.clone();
        let declared_kick = project.declared_files[&kick_uuid].clone();

        let dir = std::env::temp_dir().join(format!("bm-project-save-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        project.path = dir.join("copy.bm1");

        save(&project).unwrap();
        let written = std::fs::read_to_string(&project.path).unwrap();
        std::fs::remove_dir_all(&dir).ok();

        assert!(
            written.contains(&declared_kick),
            "expected the declared path {declared_kick:?} in:\n{written}"
        );
        let kick_resolved = project.composition.samples.iter().find(|s| s.id == "kick").unwrap();
        assert_ne!(&kick_resolved.file, &declared_kick, "sanity: load did resolve it in memory");
        assert!(!written.contains(&kick_resolved.file), "must not write the resolved path");
    }

    #[test]
    fn save_then_load_round_trips_a_composition() {
        let bm1 = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../demos/songs/song1.bm1");
        let mut project = load(&bm1).unwrap();

        let dir = std::env::temp_dir().join(format!("bm-project-roundtrip-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        project.path = dir.join("song.bm1");
        save(&project).unwrap();

        let reloaded = load(&project.path).unwrap();
        std::fs::remove_dir_all(&dir).ok();

        assert_eq!(reloaded.composition.metadata.title, "Demo");
        assert_eq!(reloaded.composition.samples.len(), project.composition.samples.len());
    }

    #[test]
    fn save_writes_a_brand_new_empty_composition() {
        use bm_format::{Arrangement, Metadata};

        let dir = std::env::temp_dir().join(format!("bm-project-new-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let project = Project {
            path: dir.join("untitled.bm1"),
            composition: bm_format::Composition {
                metadata: Metadata {
                    version: "1.0".to_string(),
                    title: "Untitled".to_string(),
                    bpm: 120,
                    steps_per_beat: 4,
                    others: Vec::new(),
                },
                samples: Vec::new(),
                patterns: Vec::new(),
                arrangement: Arrangement { tracks: Vec::new() },
            },
            declared_files: std::collections::HashMap::new(),
            source: SampleSource::Disk,
        };

        save(&project).unwrap();
        let reloaded = load(&project.path);
        std::fs::remove_dir_all(&dir).ok();

        let reloaded = reloaded.unwrap();
        assert_eq!(reloaded.composition.metadata.title, "Untitled");
        assert!(reloaded.composition.samples.is_empty());
    }

    #[test]
    fn rebase_points_at_the_same_file_from_the_new_folder() {
        let from = Path::new("/music/songs");
        let rebased = |declared: &str, to: &str| rebase(declared, from, Path::new(to));

        assert_eq!(rebased("kick.wav", "/music/songs"), "kick.wav");
        assert_eq!(rebased("../samples/kick.wav", "/music/songs"), "../samples/kick.wav");
        assert_eq!(rebased("kick.wav", "/music"), "songs/kick.wav");
        assert_eq!(rebased("../samples/kick.wav", "/music"), "samples/kick.wav");
        assert_eq!(rebased("../samples/kick.wav", "/music/other/v2"), "../../samples/kick.wav");
        #[cfg(unix)]
        assert_eq!(rebased("/abs/kick.wav", "/elsewhere"), "/abs/kick.wav");
    }

    #[test]
    fn save_as_into_another_folder_still_finds_every_sample() {
        let bm1 = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../demos/songs/song1.bm1");
        let mut project = load(&bm1).unwrap();

        let dir = std::env::temp_dir().join(format!("bm-project-save-as-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let new_path = dir.join("copy.bm1");

        save_as(&mut project, new_path.clone()).unwrap();
        let reloaded = load(&new_path).unwrap();
        let reports = check_samples(&reloaded);
        std::fs::remove_dir_all(&dir).ok();

        assert_eq!(project.path, new_path);
        assert_eq!(project.declared_files, reloaded.declared_files);
        assert_eq!(reports.len(), 5);
        assert!(reports.iter().all(|r| r.outcome.is_ok()), "{reports:?}");
    }

    #[test]
    fn a_failed_save_as_leaves_the_project_as_it_was() {
        let bm1 = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../demos/songs/song1.bm1");
        let mut project = load(&bm1).unwrap();
        let declared = project.declared_files.clone();

        let unwritable = std::env::temp_dir().join("bm-project-no-such-folder/copy.bm1");
        assert!(save_as(&mut project, unwritable).is_err());

        assert_eq!(project.path, bm1);
        assert_eq!(project.declared_files, declared);
    }
}
