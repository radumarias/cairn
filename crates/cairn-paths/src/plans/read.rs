//! Listing and reading `.cairn/plans`: the one place the module touches the
//! file system.
//!
//! `.cairn`, `.cairn/plans` and each plan file must be a real directory and
//! real files: no symbolic link is followed at any of the three levels. The
//! directory is listed up to [`MAX_DIR_ENTRIES`] entries and no further;
//! only the first [`MAX_PLAN_FILES`] `*.toml` names by bytes are looked at; a
//! file is opened only when it is a regular file of at most
//! [`MAX_PLAN_BYTES`], and never read past that. On Unix the file opened must
//! be the one that was checked (same device and inode), so a file swapped for
//! a link between the check and the open is refused; elsewhere that check is
//! not made. The window that remains
//! is a directory swapped for a link during the read, or a file swapped for a
//! FIFO between the check and the open, which blocks the open; both need
//! someone who can already write to the repository at that moment.

use std::fs::{self, File};
use std::io::{self, Read};
use std::path::Path;

use super::parse::{PlanError, PlanFile, Reason, parse};
use super::{MAX_DIR_ENTRIES, MAX_PLAN_BYTES, MAX_PLAN_FILES, is_valid_name};

/// Where plans live, relative to the repository root.
pub const PLANS_DIR: &str = ".cairn/plans";

/// What [`read_plans`] found for one plan file, or for the directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanInput {
    /// The file, relative to the repository root with `/`
    /// (`.cairn/plans/<file name>`), or the directory the input is about
    /// (`.cairn` or `.cairn/plans`). It comes from the file system: escape it
    /// before printing it on a terminal, and never put it in a path.
    pub file: String,
    /// The plan's name, when the file name follows the rule. `None` for a
    /// plan that only has a placeholder id.
    pub name: Option<String>,
    /// The plan, or why it could not be read.
    pub plan: Result<PlanFile, PlanError>,
}

impl PlanInput {
    fn placeholder(file: &str, reason: Reason) -> Self {
        Self {
            file: file.to_owned(),
            name: None,
            plan: Err(PlanError::whole(reason)),
        }
    }
}

/// The plans of the repository at `repo_root`, in the order of their file
/// names; an input about the directory as a whole comes alone, and one about
/// the files left unread comes last. Empty when there is no `.cairn/plans`.
pub fn read_plans(repo_root: &Path) -> Vec<PlanInput> {
    let cairn = repo_root.join(".cairn");
    match fs::symlink_metadata(&cairn) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Vec::new(),
        Err(_) => return vec![PlanInput::placeholder(".cairn", Reason::DirUnreadable)],
        Ok(m) if m.file_type().is_symlink() => {
            return vec![PlanInput::placeholder(".cairn", Reason::LinkedDir)];
        }
        Ok(m) if !m.is_dir() => return vec![PlanInput::placeholder(".cairn", Reason::NotADir)],
        Ok(_) => {}
    }
    let dir = cairn.join("plans");
    match fs::symlink_metadata(&dir) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Vec::new(),
        Err(_) => return vec![PlanInput::placeholder(PLANS_DIR, Reason::DirUnreadable)],
        Ok(m) if m.file_type().is_symlink() => {
            return vec![PlanInput::placeholder(PLANS_DIR, Reason::LinkedDir)];
        }
        Ok(m) if !m.is_dir() => return vec![PlanInput::placeholder(PLANS_DIR, Reason::NotADir)],
        Ok(_) => {}
    }
    // The directory, links resolved, is where it was checked to be.
    let inside = match (repo_root.canonicalize(), dir.canonicalize()) {
        (Ok(root), Ok(real)) => Some(real == root.join(".cairn").join("plans")),
        _ => None,
    };
    match inside {
        Some(true) => {}
        Some(false) => return vec![PlanInput::placeholder(PLANS_DIR, Reason::LinkedDir)],
        None => return vec![PlanInput::placeholder(PLANS_DIR, Reason::DirUnreadable)],
    }
    let mut names = match list(&dir) {
        Ok(names) => names,
        Err(reason) => return vec![PlanInput::placeholder(PLANS_DIR, reason)],
    };
    names.sort_by(|a, b| a.as_encoded_bytes().cmp(b.as_encoded_bytes()));
    let unread = names.len().saturating_sub(MAX_PLAN_FILES);
    names.truncate(MAX_PLAN_FILES);
    let mut out: Vec<PlanInput> = names
        .into_iter()
        .map(|file_name| {
            let file = format!("{PLANS_DIR}/{}", file_name.to_string_lossy());
            let stem = file_name
                .to_str()
                .and_then(|n| n.strip_suffix(".toml"))
                .filter(|n| is_valid_name(n));
            match stem {
                None => PlanInput::placeholder(&file, Reason::BadName),
                Some(name) => PlanInput {
                    file,
                    name: Some(name.to_owned()),
                    plan: read_file(&dir.join(&file_name))
                        .map_err(PlanError::whole)
                        .and_then(|text| text.and_then(|t| parse(&t))),
                },
            }
        })
        .collect();
    if unread > 0 {
        out.push(PlanInput::placeholder(
            PLANS_DIR,
            Reason::TooManyFiles(unread),
        ));
    }
    out
}

/// The names in `dir` that end in `.toml`, in any case. Refused when the directory holds
/// more than [`MAX_DIR_ENTRIES`] entries of any kind.
fn list(dir: &Path) -> Result<Vec<std::ffi::OsString>, Reason> {
    let entries = fs::read_dir(dir).map_err(|_| Reason::DirUnreadable)?;
    let mut names = Vec::new();
    for (i, entry) in entries.enumerate() {
        if i == MAX_DIR_ENTRIES {
            return Err(Reason::DirTooLarge);
        }
        let name = entry.map_err(|_| Reason::DirUnreadable)?.file_name();
        // `.TOML` too, so that it is reported as a bad name, not ignored.
        let bytes = name.as_encoded_bytes();
        if bytes.len() >= 5 && bytes[bytes.len() - 5..].eq_ignore_ascii_case(b".toml") {
            names.push(name);
        }
    }
    Ok(names)
}

/// The text of the plan file at `path`, or why it is not read. The outer
/// error is about the file; the inner one is a text that is not UTF-8, at a
/// line.
fn read_file(path: &Path) -> Result<Result<String, PlanError>, Reason> {
    let seen = fs::symlink_metadata(path).map_err(|_| Reason::FileUnreadable)?;
    if !seen.file_type().is_file() {
        return Err(Reason::NotAFile);
    }
    if seen.len() > MAX_PLAN_BYTES {
        return Err(Reason::TooLarge);
    }
    let file = File::open(path).map_err(|_| Reason::FileUnreadable)?;
    let opened = file.metadata().map_err(|_| Reason::FileUnreadable)?;
    if !opened.is_file() || !same_file(&seen, &opened) {
        return Err(Reason::NotAFile);
    }
    let mut bytes = Vec::new();
    file.take(MAX_PLAN_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| Reason::FileUnreadable)?;
    if bytes.len() as u64 > MAX_PLAN_BYTES {
        return Err(Reason::TooLarge);
    }
    Ok(String::from_utf8(bytes).map_err(|e| {
        let good = &e.as_bytes()[..e.utf8_error().valid_up_to()];
        let line = good.iter().filter(|&&b| b == b'\n').count() + 1;
        PlanError {
            line: Some(u32::try_from(line).unwrap_or(u32::MAX)),
            reason: Reason::NotUtf8,
        }
    }))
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
