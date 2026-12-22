//! Where song files live under `data_path` (ADR 0026): originals in
//! `songs/uploaded`, loudness-normalized copies in `songs/normalized`. The
//! database stores bare file names; the folder follows from the kind.

use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

use tracing::{info, warn};
use uuid::Uuid;

pub const UPLOADED: &str = "songs/uploaded";
pub const NORMALIZED: &str = "songs/normalized";

/// Folder of the original uploads.
pub fn uploaded_dir(data_path: &Path) -> PathBuf {
    data_path.join(UPLOADED)
}

/// Folder of the normalized copies.
pub fn normalized_dir(data_path: &Path) -> PathBuf {
    data_path.join(NORMALIZED)
}

/// A hyphenated UUID, the form the file names use.
fn is_uuid(part: &str) -> bool {
    part.len() == 36 && Uuid::parse_str(part).is_ok()
}

/// Whether `name` is a normalized copy: `<act-uuid>.<uuid>.normalized.mp3`.
pub fn is_normalized_name(name: &str) -> bool {
    matches!(name.split('.').collect::<Vec<_>>().as_slice(),
        [act, version, "normalized", "mp3"] if is_uuid(act) && is_uuid(version))
}

/// Whether `name` is a song file name: `<act-uuid>.mp3` (an upload),
/// `<act-uuid>.wav` (the demo's tone) or a normalized copy.
pub fn is_song_file_name(name: &str) -> bool {
    is_normalized_name(name)
        || matches!(name.split('.').collect::<Vec<_>>().as_slice(),
            [act, "mp3" | "wav"] if is_uuid(act))
}

/// The folder a song file name belongs in.
pub fn dir_for(data_path: &Path, name: &str) -> PathBuf {
    if is_normalized_name(name) {
        normalized_dir(data_path)
    } else {
        uploaded_dir(data_path)
    }
}

/// Deletes what nothing needs anymore: partial uploads, and normalized copies
/// that no act references (`normalized`, the bare names of
/// `acts.song_file_normalized`). Replaced copies stay while the server runs, as
/// players may still hold them; only call this before it serves.
// shortcut: assumes no other instance writes into the data folder right now;
// needs a lock or an age limit once several instances share it.
pub fn remove_leftovers(data_path: &Path, normalized: &HashSet<String>) -> std::io::Result<()> {
    for entry in std::fs::read_dir(uploaded_dir(data_path))? {
        let path = entry?.path();
        if path.extension().is_some_and(|e| e == "part") {
            std::fs::remove_file(path)?;
        }
    }
    for entry in std::fs::read_dir(normalized_dir(data_path))? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if is_normalized_name(&name) && !normalized.contains(&name) {
            std::fs::remove_file(entry.path())?;
        }
    }
    Ok(())
}

/// Moves the song files that still sit directly in `data_path` into their
/// folders. Idempotent. Moves only files the database references (`uploaded`
/// and `normalized` are the bare names of `acts.song_file` and
/// `acts.song_file_normalized`) or that match the song naming patterns;
/// anything else, and files whose target already exists, stay and are
/// reported. Returns how many files it moved.
pub fn migrate_flat_songs(
    data_path: &Path,
    uploaded: &HashSet<String>,
    normalized: &HashSet<String>,
) -> std::io::Result<usize> {
    std::fs::create_dir_all(uploaded_dir(data_path))?;
    std::fs::create_dir_all(normalized_dir(data_path))?;
    let mut moved = 0;
    for entry in std::fs::read_dir(data_path)? {
        let entry = entry?;
        if !entry.file_type()?.is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        let dir = if normalized.contains(&name) {
            normalized_dir(data_path)
        } else if uploaded.contains(&name) {
            uploaded_dir(data_path)
        } else if is_song_file_name(&name) {
            dir_for(data_path, &name)
        } else {
            warn!("Left {name} in the data folder: it isn't a song file the database knows");
            continue;
        };
        let target = dir.join(&name);
        if target.exists() {
            warn!(
                "Left {name} in the data folder: {} already exists",
                target.display()
            );
            continue;
        }
        match std::fs::rename(entry.path(), &target) {
            Ok(()) => {
                info!("Moved {name} to {}", dir.display());
                moved += 1;
            }
            Err(e) => warn!("Couldn't move {name} to {}: {e}", dir.display()),
        }
    }
    Ok(moved)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ACT: &str = "01a20a43-bdf4-7319-8cbc-59970d8653c6";
    const VERSION: &str = "01a20a43-bdf5-7000-8000-000000000001";

    fn temp() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("song-files-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn moves_songs_by_kind_and_reports_the_rest() {
        let dir = temp();
        let normalized = format!("{ACT}.{VERSION}.normalized.mp3");
        let odd = "Max Müller.mp3".to_string();
        for name in [&format!("{ACT}.mp3"), &normalized, &odd, "notes.txt"] {
            std::fs::write(dir.join(name), "x").unwrap();
        }
        let known = HashSet::from([odd.clone()]);
        assert_eq!(
            migrate_flat_songs(&dir, &known, &HashSet::new()).unwrap(),
            3
        );
        assert!(uploaded_dir(&dir).join(format!("{ACT}.mp3")).is_file());
        assert!(uploaded_dir(&dir).join(&odd).is_file());
        assert!(normalized_dir(&dir).join(&normalized).is_file());
        assert!(dir.join("notes.txt").is_file());
        // Idempotent.
        assert_eq!(
            migrate_flat_songs(&dir, &known, &HashSet::new()).unwrap(),
            0
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn removes_only_partial_uploads_and_unreferenced_copies() {
        let dir = temp();
        std::fs::create_dir_all(uploaded_dir(&dir)).unwrap();
        std::fs::create_dir_all(normalized_dir(&dir)).unwrap();
        let used = format!("{ACT}.{VERSION}.normalized.mp3");
        let song = uploaded_dir(&dir).join(format!("{ACT}.mp3"));
        let partial = uploaded_dir(&dir).join(format!("{ACT}.mp3.{VERSION}.part"));
        let kept = normalized_dir(&dir).join(&used);
        let odd = normalized_dir(&dir).join("old.normalized.mp3");
        let unused = normalized_dir(&dir).join(format!("{VERSION}.{ACT}.normalized.mp3"));
        for path in [&song, &partial, &kept, &odd, &unused] {
            std::fs::write(path, "x").unwrap();
        }
        remove_leftovers(&dir, &HashSet::from([used])).unwrap();
        assert!(song.is_file() && kept.is_file() && odd.is_file());
        assert!(!partial.exists() && !unused.exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn never_overwrites_an_existing_target() {
        let dir = temp();
        let name = format!("{ACT}.mp3");
        std::fs::create_dir_all(uploaded_dir(&dir)).unwrap();
        std::fs::write(uploaded_dir(&dir).join(&name), "new").unwrap();
        std::fs::write(dir.join(&name), "old").unwrap();
        assert_eq!(
            migrate_flat_songs(&dir, &HashSet::new(), &HashSet::new()).unwrap(),
            0
        );
        assert_eq!(
            std::fs::read(uploaded_dir(&dir).join(&name)).unwrap(),
            b"new"
        );
        assert!(dir.join(&name).is_file());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
