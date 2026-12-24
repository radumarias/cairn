//! Trail files: chapters that a person or the developer's own agent wrote,
//! committed as `.cairn/trail/*.json`.
//!
//! Every file is one object with any of these keys. Files are read in the
//! order of their names, and what the lists hold is put together in that
//! order.
//!
//! | Key | Holds |
//! | --- | --- |
//! | `blurb` | one sentence that says what the codebase is |
//! | `layers`, `leave_out` | the layers of the map, and files that are not on it |
//! | `picture`, `stack` | the big picture; the parts, whose links Cairn takes from the code |
//! | `chapters`, `flows`, `purposes`, `routes`, `starters` | as in [`cairn_core::trail`] |
//!
//! The keys inside are those of [`cairn_core::trail`], and what may be missing
//! is empty. Three things are written in another way:
//!
//! - **A place** names what is there and not where it stands, so it survives
//!   edits: `{"f": file, "s": symbol, "m": text, "n": note}`. `s` is a name or
//!   `Owner::name`, `m` a piece of the one line that is meant, inside `s` when
//!   both are given. Places stand wherever the trail has an
//!   [`Anchor`](cairn_core::trail::Anchor), and anywhere in the data of a
//!   drawing.
//! - **A question** of the kind `line` gives the text of the right line as
//!   `line`, and one of the kind `part` can say `using` (any part that uses
//!   this one) or `unused` in place of `parts`.
//! - **A stop that tells a step** of its chapter's flow can leave out what the
//!   step says already: its title, body, places and what lies beneath.
//!
//! [`read`] is the only function here that touches `.cairn/trail`; see
//! `crate::committed` for what it refuses. The files are untrusted, and so is
//! every text in them: show it as text, and escape it on a terminal.
//!
//! What cannot be used is left out and listed as a [`TrailProblem`]: a place
//! that is gone or has become ambiguous, a question that rests on one, a name
//! that leads nowhere. A lesson that has gone out of date so never points at a
//! wrong line.

mod compose;
mod parse;
mod pins;
mod resolve;

#[cfg(test)]
mod tests;

use std::collections::HashSet;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::Path;

use cairn_core::trail::TrailProblem;

use crate::atlas::{LayerPlan, Plan};
use crate::committed::{self, Folder, Refused};

pub(super) use compose::compose;
use parse::File;

/// Where trail files live, relative to the repository root.
pub const TRAIL_DIR: &str = ".cairn/trail";

/// The most trail files that are read.
pub const MAX_TRAIL_FILES: usize = 64;

/// The most bytes of one trail file.
pub const MAX_TRAIL_BYTES: u64 = 1024 * 1024;

/// The most entries of any kind the folder may have.
pub const MAX_TRAIL_ENTRIES: usize = 1024;

/// The most problems that are listed one by one.
pub const MAX_PROBLEMS: usize = 200;

/// The layer of the files that no layer names.
const REST: &str = "rest";

/// The most characters of an id.
const MAX_ID: usize = 80;

const FOLDER: Folder = Folder {
    name: "trail",
    extension: ".json",
    max_files: MAX_TRAIL_FILES,
    max_entries: MAX_TRAIL_ENTRIES,
};

/// The bytes of the trail files of a repository, before they are looked into.
#[derive(Debug, Default)]
pub struct RawTrail {
    files: Vec<(String, Result<Vec<u8>, Refused>)>,
}

/// The trail files of a repository.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TrailFiles {
    /// The files that could be read, with their names.
    files: Vec<(String, File)>,
    /// What is wrong with the others.
    problems: Vec<TrailProblem>,
}

/// Reads the trail files of the repository at `root`. Nothing when there are
/// none.
pub fn read(root: &Path) -> RawTrail {
    let found = match committed::list(root, &FOLDER) {
        Ok(found) => found,
        Err((about, refused)) => {
            return RawTrail {
                files: vec![(about, Err(refused))],
            };
        }
    };
    let mut files: Vec<(String, Result<Vec<u8>, Refused>)> = found
        .names
        .iter()
        .map(|name| {
            let bytes = committed::read(&found.dir.join(name), MAX_TRAIL_BYTES);
            (name.to_string_lossy().into_owned(), bytes)
        })
        .collect();
    if found.unread > 0 {
        files.push((TRAIL_DIR.to_owned(), Err(Refused::DirTooLarge)));
    }
    RawTrail { files }
}

impl RawTrail {
    /// A number that changes when a file does.
    pub fn fingerprint(&self) -> u64 {
        let mut hasher = DefaultHasher::new();
        for (name, bytes) in &self.files {
            name.hash(&mut hasher);
            match bytes {
                Ok(bytes) => bytes.hash(&mut hasher),
                Err(refused) => (*refused as u8).hash(&mut hasher),
            }
        }
        hasher.finish()
    }

    /// Looks into the files.
    pub fn parse(self) -> TrailFiles {
        let mut out = TrailFiles::default();
        for (name, bytes) in self.files {
            let parsed = bytes
                .map_err(|refused| said(refused).to_owned())
                .and_then(|bytes| serde_json::from_slice(&bytes).map_err(|e| e.to_string()));
            match parsed {
                Ok(file) => out.files.push((name, file)),
                Err(message) => out.problems.push(TrailProblem {
                    file: name,
                    place: String::new(),
                    message,
                }),
            }
        }
        out
    }
}

/// Whether `id` can stand in an address and cannot meet one that Cairn makes.
fn is_id(id: &str) -> bool {
    let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.');
    !id.is_empty() && id.len() <= MAX_ID && id.chars().all(plain) && !id.starts_with("g-")
}

fn said(refused: Refused) -> &'static str {
    match refused {
        Refused::LinkedDir => "this folder is a symbolic link, which is not followed",
        Refused::NotADir => "this is not a folder",
        Refused::DirUnreadable => "this folder cannot be read",
        Refused::DirTooLarge => "this folder holds more files than are read",
        Refused::NotAFile => "this is not a regular file",
        Refused::TooLarge => "this file is larger than 1 MiB",
        Refused::FileUnreadable => "this file cannot be read",
    }
}

impl TrailFiles {
    /// The files with these names and texts.
    #[cfg(test)]
    pub(crate) fn of(files: &[(&str, &str)]) -> Self {
        let bytes = |t: &str| Ok(t.as_bytes().to_vec());
        let files = files.iter().map(|(n, t)| ((*n).to_owned(), bytes(t)));
        RawTrail {
            files: files.collect(),
        }
        .parse()
    }

    /// Whether there is nothing in them and nothing wrong with them.
    pub fn is_empty(&self) -> bool {
        self.files.is_empty() && self.problems.is_empty()
    }

    /// Whether there are chapters in them.
    pub fn has_chapters(&self) -> bool {
        self.files.iter().any(|(_, f)| !f.chapters.is_empty())
    }

    /// What they say about the map. The layers come from the first file that
    /// names any.
    pub fn plan(&self) -> Plan {
        let files = || self.files.iter().map(|(_, f)| f);
        let layers = files().map(|f| &f.layers).find(|l| !l.is_empty());
        let mut seen = HashSet::from([REST]);
        Plan {
            layers: layers
                .into_iter()
                .flatten()
                .filter(|l| is_id(&l.id) && seen.insert(&l.id))
                .map(|l| LayerPlan {
                    id: l.id.clone(),
                    title: l.title.clone(),
                    summary: l.summary.clone(),
                    row: l.row,
                    paths: l.paths.clone(),
                })
                .collect(),
            leave_out: files().flat_map(|f| f.leave_out.clone()).collect(),
        }
    }
}
