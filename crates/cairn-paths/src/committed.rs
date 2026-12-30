//! Reading the files a repository carries for Cairn: `.cairn/plans/*.toml` and
//! `.cairn/trail/*.json`.
//!
//! They arrive with a clone, so they are a stranger's until someone has read
//! them. `.cairn`, the folder in it and each file must be real: no symbolic
//! link is followed at any of the three levels. The folder is listed up to a
//! number of entries and no further, only the first so many files by name are
//! looked at, and a file is opened only when it is a regular file within the
//! size limit, and never read past that. On Unix the file opened must be the
//! one that was checked (same device and inode), so a file swapped for a link
//! between the check and the open is refused; elsewhere that check is not
//! made. The window that remains is a folder swapped for a link during the
//! read, or a file swapped for a FIFO between the check and the open, which
//! blocks the open; both need someone who can already write to the repository
//! at that moment.

use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

/// One folder of such files.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Folder {
    /// Its name inside `.cairn`.
    pub name: &'static str,
    /// How its files end, with the dot and in lower case.
    pub extension: &'static str,
    /// The most files that are read.
    pub max_files: usize,
    /// The most entries of any kind the folder may have.
    pub max_entries: usize,
}

/// Why a folder or a file is not read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Refused {
    /// The folder is a symbolic link, or is reached through one.
    LinkedDir,
    /// There is something else in its place.
    NotADir,
    /// It cannot be read.
    DirUnreadable,
    /// It has more entries than allowed.
    DirTooLarge,
    /// The file is a symbolic link, or not a regular file.
    NotAFile,
    /// It is larger than allowed.
    TooLarge,
    /// It cannot be read.
    FileUnreadable,
}

/// The files of a folder, by name.
#[derive(Debug, Default)]
pub(crate) struct Listing {
    /// Where they are.
    pub dir: PathBuf,
    /// Their names, sorted by bytes.
    pub names: Vec<OsString>,
    /// How many more there are.
    pub unread: usize,
}

/// The files in `folder` of the repository at `root`. Empty when there is no
/// such folder. An error comes with the folder it is about: `.cairn` or the
/// folder inside it.
pub(crate) fn list(root: &Path, folder: &Folder) -> Result<Listing, (String, Refused)> {
    let cairn = root.join(".cairn");
    let dir = cairn.join(folder.name);
    let shown = format!(".cairn/{}", folder.name);
    for (path, shown) in [(&cairn, ".cairn"), (&dir, shown.as_str())] {
        let refused = match fs::symlink_metadata(path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Listing::default()),
            Err(_) => Refused::DirUnreadable,
            Ok(m) if m.file_type().is_symlink() => Refused::LinkedDir,
            Ok(m) if !m.is_dir() => Refused::NotADir,
            Ok(_) => continue,
        };
        return Err((shown.to_owned(), refused));
    }
    // The folder, links resolved, is where it was checked to be.
    match (root.canonicalize(), dir.canonicalize()) {
        (Ok(root), Ok(real)) if real == root.join(".cairn").join(folder.name) => {}
        (Ok(_), Ok(_)) => return Err((shown, Refused::LinkedDir)),
        _ => return Err((shown, Refused::DirUnreadable)),
    }
    let mut names = names(&dir, folder).map_err(|refused| (shown, refused))?;
    names.sort_by(|a, b| a.as_encoded_bytes().cmp(b.as_encoded_bytes()));
    let unread = names.len().saturating_sub(folder.max_files);
    names.truncate(folder.max_files);
    Ok(Listing { dir, names, unread })
}

/// The names that end as the folder's files do, in any case, so that a file
/// named `.TOML` is reported and not passed over.
fn names(dir: &Path, folder: &Folder) -> Result<Vec<OsString>, Refused> {
    let entries = fs::read_dir(dir).map_err(|_| Refused::DirUnreadable)?;
    let mut names = Vec::new();
    for (i, entry) in entries.enumerate() {
        if i == folder.max_entries {
            return Err(Refused::DirTooLarge);
        }
        let name = entry.map_err(|_| Refused::DirUnreadable)?.file_name();
        let bytes = name.as_encoded_bytes();
        let end = bytes.len().saturating_sub(folder.extension.len());
        if bytes[end..].eq_ignore_ascii_case(folder.extension.as_bytes()) {
            names.push(name);
        }
    }
    Ok(names)
}

/// The bytes of the file at `path`, at most `max` of them.
pub(crate) fn read(path: &Path, max: u64) -> Result<Vec<u8>, Refused> {
    let seen = fs::symlink_metadata(path).map_err(|_| Refused::FileUnreadable)?;
    if !seen.file_type().is_file() {
        return Err(Refused::NotAFile);
    }
    if seen.len() > max {
        return Err(Refused::TooLarge);
    }
    let file = File::open(path).map_err(|_| Refused::FileUnreadable)?;
    let opened = file.metadata().map_err(|_| Refused::FileUnreadable)?;
    if !opened.is_file() || !same_file(&seen, &opened) {
        return Err(Refused::NotAFile);
    }
    let mut bytes = Vec::new();
    file.take(max + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| Refused::FileUnreadable)?;
    if bytes.len() as u64 > max {
        return Err(Refused::TooLarge);
    }
    Ok(bytes)
}

#[cfg(unix)]
fn same_file(a: &fs::Metadata, b: &fs::Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;
    a.dev() == b.dev() && a.ino() == b.ino()
}

#[cfg(not(unix))]
fn same_file(_: &fs::Metadata, _: &fs::Metadata) -> bool {
    true
}
