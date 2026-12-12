//! Where a file named in a graph lives on disk.

use std::path::{Path, PathBuf};

/// The directories a graph's files are read from: one root (a repository) or a
/// list of name and root (a system, where a file is `<name>/<path>`).
///
/// It holds paths and opens nothing; a caller that reads a file still checks
/// that the canonical path lies inside the canonical root it was given.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceRoots {
    kind: Kind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Kind {
    Single(PathBuf),
    System(Vec<(String, PathBuf)>),
}

impl SourceRoots {
    /// One repository: a file is a path under `root`.
    pub fn single(root: impl Into<PathBuf>) -> Self {
        Self {
            kind: Kind::Single(root.into()),
        }
    }

    /// A system: a file is `<name>/<path>` and `name` has the given root.
    pub fn system<N: Into<String>, P: Into<PathBuf>>(
        members: impl IntoIterator<Item = (N, P)>,
    ) -> Self {
        Self {
            kind: Kind::System(
                members
                    .into_iter()
                    .map(|(n, p)| (n.into(), p.into()))
                    .collect(),
            ),
        }
    }

    /// Whether this is a system.
    pub fn is_system(&self) -> bool {
        matches!(self.kind, Kind::System(_))
    }

    /// Every root with its member name; the name is `None` for one repository.
    pub fn roots(&self) -> Vec<(Option<&str>, &Path)> {
        match &self.kind {
            Kind::Single(r) => vec![(None, r.as_path())],
            Kind::System(m) => m
                .iter()
                .map(|(n, p)| (Some(n.as_str()), p.as_path()))
                .collect(),
        }
    }

    /// The root of the member `name`; `None` for one repository or a name that
    /// is not a member.
    pub fn root_of(&self, name: &str) -> Option<&Path> {
        match &self.kind {
            Kind::Single(_) => None,
            Kind::System(m) => m.iter().find(|(n, _)| n == name).map(|(_, p)| p.as_path()),
        }
    }

    /// The root a file belongs to and the file's path inside it:
    /// `locate("core/src/lib.rs")` is the root of `core` and `src/lib.rs`.
    /// `None` for a name that is not a member, an absolute path, a path with
    /// a `..` segment and an empty path.
    pub fn locate<'a>(&'a self, file: &'a str) -> Option<(&'a Path, &'a str)> {
        match &self.kind {
            Kind::Single(root) => relative(file).then_some((root.as_path(), file)),
            Kind::System(members) => {
                let (name, rest) = file.split_once('/')?;
                let root = members.iter().find(|(n, _)| n == name).map(|(_, p)| p)?;
                relative(rest).then_some((root.as_path(), rest))
            }
        }
    }
}

/// A non-empty path that stays below where it starts: no root, drive, `..` or
/// backslash (a separator on Windows). The check is the same on every platform, so
/// a Unix file name with a backslash or a letter and a colon is not located.
fn relative(p: &str) -> bool {
    let drive = p.as_bytes().get(1) == Some(&b':') && p.as_bytes()[0].is_ascii_alphabetic();
    !p.is_empty()
        && !drive
        && !p.contains('\\')
        && !p.starts_with('/')
        && p.split('/').all(|s| s != "..")
        && Path::new(p).is_relative()
}
