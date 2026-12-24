//! Files that Cairn keeps for itself, such as those in `.cairn/cache/`.

use std::fs;
use std::io::{self, Write as _};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

/// Writes the file at `path` through another one beside it, so that nobody reads
/// half of it.
pub(crate) fn write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let beside = path.with_extension(format!("json.{}.{n}.tmp", std::process::id()));
    fs::write(&beside, bytes)
        .and_then(|()| fs::rename(&beside, path))
        .inspect_err(|_| {
            let _ = fs::remove_file(&beside);
        })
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
