//! Where a reader of this crate finds a file: the canonical root of the file's
//! own repository, and the file's path inside it.

use std::io;
use std::path::PathBuf;

use cairn_graph::engine::is_member_name;
use cairn_graph::load::SourceRoots;

/// The roots of one run, each canonicalised once.
///
/// For one repository a file is a path under its root. For a system a file
/// is `<name>/<path>`: the first segment names the member, and only a member
/// whose name passes [`is_member_name`] is ever found, so a name with a `/`,
/// a `..` or a drive in it never leads anywhere.
#[derive(Debug)]
pub(crate) struct Roots {
    system: bool,
    /// The member names and their canonical roots; one entry named `""` for
    /// one repository.
    members: Vec<(String, io::Result<PathBuf>)>,
}

impl Roots {
    pub(crate) fn new(roots: &SourceRoots) -> Self {
        let members = roots
            .roots()
            .into_iter()
            .filter(|(name, _)| name.is_none_or(is_member_name))
            .map(|(name, root)| (name.unwrap_or("").to_owned(), root.canonicalize()))
            .collect();
        Roots {
            system: roots.is_system(),
            members,
        }
    }

    /// The canonical root of `file`'s repository and the path inside it.
    /// `None` when the first segment of a system's file names no member.
    /// The path inside is not checked here; [`crate::read_inside`] checks it.
    pub(crate) fn locate<'f>(&self, file: &'f str) -> Option<(&io::Result<PathBuf>, &'f str)> {
        if !self.system {
            return self.members.first().map(|(_, root)| (root, file));
        }
        let (name, rest) = file.split_once('/')?;
        self.members
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, root)| (root, rest))
    }

    /// `file` as a path inside its repository, for the rules that read a path
    /// (the category, whether a label names the file): `src/lib.rs` for
    /// `tests/src/lib.rs` in a system with a member `tests`. A file of one
    /// repository, or one whose first segment names no member, is returned
    /// as it is.
    pub(crate) fn in_repo<'f>(&self, file: &'f str) -> &'f str {
        if self.system {
            self.locate(file).map_or(file, |(_, rest)| rest)
        } else {
            file
        }
    }
}
