//! Where a trail is written: the unfinished work in `.cairn/cache/`, which is
//! never committed, and the finished file in `.cairn/trail/`.

use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::{Draft, TRAIL_FILE};

/// The notes about the work, in `.cairn/cache`.
const NOTES_FILE: &str = "trail.json";

/// The most bytes read of the notes. A trail file can have 1 MiB, and the notes
/// hold what is in it once.
const MAX_BYTES: u64 = 4 * 1024 * 1024;

/// Why the work cannot be kept.
#[derive(Debug, thiserror::Error)]
pub enum DeskError {
    /// One of the folders, or the file, is a symbolic link or something else.
    #[error("`{0}` is not a plain folder or file, so nothing is written there")]
    NotPlain(String),
    /// Somebody changed the trail file, and nobody said that it can go.
    #[error("`.cairn/trail/{TRAIL_FILE}` was changed by somebody else")]
    Changed,
    /// Reading or writing failed.
    #[error("cannot write `{0}`: {1}")]
    Io(String, #[source] io::Error),
}

/// How the trail file stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Standing {
    /// There is none.
    Missing,
    /// It is as Cairn wrote it.
    Ours,
    /// Somebody changed it, or it came with the repository.
    Changed,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Notes {
    /// The hash of the trail file as it was last written.
    written: Option<String>,
    /// The work that is not finished.
    draft: Option<Draft>,
    /// Whether that work is shown while it grows: there was no trail file when
    /// it began.
    grows: bool,
}

/// The places a trail is written to.
#[derive(Debug)]
pub struct Desk {
    repo: PathBuf,
    notes: Notes,
    replace: bool,
}

impl Desk {
    /// Opens the desk of the repository at `repo`. With `replace` a trail file
    /// that somebody changed can go.
    pub fn open(repo: &Path, replace: bool) -> Result<Self, DeskError> {
        let desk = Self {
            repo: repo.to_owned(),
            notes: Notes::default(),
            replace,
        };
        desk.check()?;
        let notes = desk.repo.join(".cairn/cache").join(NOTES_FILE);
        let read = fs::metadata(&notes)
            .ok()
            .filter(|m| m.is_file() && m.len() <= MAX_BYTES)
            .and_then(|_| fs::read(&notes).ok());
        // Notes that cannot be read are as good as none: the file then counts as
        // changed.
        let notes = read.and_then(|bytes| serde_json::from_slice(&bytes).ok());
        Ok(Self {
            notes: notes.unwrap_or_default(),
            ..desk
        })
    }

    /// The folders and the file are real ones, or are not there. Nothing is
    /// written through a link that came with the repository.
    fn check(&self) -> Result<(), DeskError> {
        for (path, file) in [
            (".cairn".to_owned(), false),
            (".cairn/trail".to_owned(), false),
            (".cairn/cache".to_owned(), false),
            (format!(".cairn/trail/{TRAIL_FILE}"), true),
            (format!(".cairn/cache/{NOTES_FILE}"), true),
        ] {
            match fs::symlink_metadata(self.repo.join(&path)) {
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(e) => return Err(DeskError::Io(path, e)),
                Ok(m) if m.is_file() == file && m.is_dir() != file => {}
                Ok(_) => return Err(DeskError::NotPlain(path)),
            }
        }
        Ok(())
    }

    fn trail(&self) -> PathBuf {
        self.repo.join(".cairn/trail").join(TRAIL_FILE)
    }

    /// How the trail file stands now.
    pub fn standing(&self) -> Standing {
        match fs::read(self.trail()) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Standing::Missing,
            Ok(bytes) if self.notes.written.as_ref() == Some(&hash(&bytes)) => Standing::Ours,
            _ => Standing::Changed,
        }
    }

    /// The work that was not finished.
    pub fn draft(&self) -> Option<&Draft> {
        self.notes.draft.as_ref()
    }

    /// Keeps `draft`. When there was no trail file at the beginning, `file` is
    /// saved too as soon as there is a chapter in it, so that it can be read
    /// while the rest is written. Says whether it was.
    pub fn keep(&mut self, draft: &Draft, file: &str) -> Result<bool, DeskError> {
        if self.notes.draft.is_none() {
            self.notes.grows = self.standing() == Standing::Missing;
        }
        // Somebody works on it, so it is left to them.
        if self.standing() == Standing::Changed && !self.replace {
            self.notes.grows = false;
        }
        self.notes.draft = Some(draft.clone());
        self.save_notes()?;
        let shown = self.notes.grows && draft.has_chapters();
        if shown {
            self.save(file)?;
        }
        Ok(shown)
    }

    /// Saves the finished trail `file`, and forgets the work on it.
    pub fn finish(&mut self, file: &str) -> Result<(), DeskError> {
        self.save(file)?;
        self.notes.draft = None;
        self.save_notes()
    }

    fn save(&mut self, file: &str) -> Result<(), DeskError> {
        self.check()?;
        if self.standing() == Standing::Changed && !self.replace {
            return Err(DeskError::Changed);
        }
        write(&self.repo, ".cairn/trail", TRAIL_FILE, file.as_bytes())?;
        // From here on the file is the one that Cairn wrote.
        self.replace = false;
        self.notes.written = Some(hash(file.as_bytes()));
        self.save_notes()
    }

    fn save_notes(&self) -> Result<(), DeskError> {
        self.check()?;
        let bytes = serde_json::to_vec(&self.notes)
            .map_err(|e| DeskError::Io(NOTES_FILE.to_owned(), e.into()))?;
        write(&self.repo, ".cairn/cache", NOTES_FILE, &bytes)?;
        // Best effort, and never overwrites an existing file.
        let ignore = self.repo.join(".cairn/cache/.gitignore");
        if let Ok(mut f) = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(ignore)
        {
            let _ = f.write_all(b"*\n");
        }
        Ok(())
    }
}

/// Writes a file through another one beside it, so that nobody reads half of it.
fn write(repo: &Path, folder: &str, name: &str, bytes: &[u8]) -> Result<(), DeskError> {
    let dir = repo.join(folder);
    let failed = |e: io::Error| DeskError::Io(format!("{folder}/{name}"), e);
    fs::create_dir_all(&dir).map_err(failed)?;
    let beside = dir.join(format!("{name}.{}.tmp", std::process::id()));
    fs::write(&beside, bytes)
        .and_then(|()| fs::rename(&beside, dir.join(name)))
        .map_err(|e| {
            let _ = fs::remove_file(&beside);
            failed(e)
        })
}

fn hash(bytes: &[u8]) -> String {
    blake3::hash(bytes).to_hex().to_string()
}
