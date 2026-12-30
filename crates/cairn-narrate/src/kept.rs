//! Files that Cairn keeps for itself, such as those in `.cairn/cache/`.

use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// Writes the file at `path` through another one beside it, so that nobody reads
/// half of it.
pub(crate) fn write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let (beside, mut file) = new_beside(path)?;
    let written = file.write_all(bytes);
    // Windows renames no file that is open.
    drop(file);
    written
        .and_then(|()| fs::rename(&beside, path))
        .inspect_err(|_| {
            let _ = fs::remove_file(&beside);
        })
}

/// A new file beside `path`. It never opens a file or a link that is there
/// already: a repository can bring links along that lead out of it.
fn new_beside(path: &Path) -> io::Result<(PathBuf, fs::File)> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let mut taken = io::Error::from(io::ErrorKind::AlreadyExists);
    for _ in 0..16 {
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let beside = path.with_extension(format!("json.{}.{n}.tmp", std::process::id()));
        let mut options = fs::OpenOptions::new();
        match options.write(true).create_new(true).open(&beside) {
            Ok(file) => return Ok((beside, file)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => taken = e,
            Err(e) => return Err(e),
        }
    }
    Err(taken)
}

/// Keeps the folder `dir` out of git with a `.gitignore` in it. Best effort, and
/// it never overwrites one that is there.
pub(crate) fn ignore(dir: &Path) {
    let file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(dir.join(".gitignore"));
    if let Ok(mut file) = file {
        let _ = file.write_all(b"*\n");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_written_whole_and_leaves_nothing_beside_it() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("notes.json");
        write(&path, b"one").unwrap();
        write(&path, b"two").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"two");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn a_link_that_waits_beside_it_is_not_followed() {
        let dir = tempfile::tempdir().unwrap();
        let (path, outside) = (dir.path().join("notes.json"), dir.path().join("outside"));
        fs::write(&outside, "mine").unwrap();
        // The other tests here take numbers too.
        for n in 0..1000 {
            let link = path.with_extension(format!("json.{}.{n}.tmp", std::process::id()));
            std::os::unix::fs::symlink(&outside, link).unwrap();
        }
        assert!(write(&path, b"theirs").is_err());
        assert_eq!(fs::read(&outside).unwrap(), b"mine");
        assert!(!path.exists());
    }
}
