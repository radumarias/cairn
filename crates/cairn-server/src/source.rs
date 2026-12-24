//! Reads lines of one source file, and only a file the graph names.
//!
//! This is the one place the server opens a file of the repository, or of a
//! repository of a system. The rules:
//!
//! 1. The path must be relative, with no `..` segment, no `\` and no NUL.
//! 2. Once normalised (`.` and empty segments dropped) it must be a file the
//!    graph or the manifest names, or one the atlas lists: a text file that
//!    git tracks, reached through no symbolic link, whose name does not say
//!    that it holds a secret (`crate::routes::atlas::lists`).
//! 3. With symbolic links resolved it must lie inside the canonical root of
//!    the file's repository, and be a regular file. In a system a file is
//!    `<name>/<path>`: the first segment must name a member, and the rest is
//!    resolved under that member's root alone ([`SourceRoots::locate`]), so a
//!    link from one member into another is refused like any link that leaves
//!    its repository.
//! 4. Reading stops at [`MAX_FILE_BYTES`], and a slice at [`MAX_SLICE_BYTES`].
//!
//! Every refusal is `NotFound`, and its message names only the file as it was
//! asked for, so a probe learns nothing about the file system and no
//! directory of the machine reaches the browser. The window between resolving the path and opening the file is the
//! one a local attacker who can already write to the repository could use to
//! swap in a link; the server only ever reads, and never follows a path it
//! built from anything but a name in the graph.

use std::collections::HashSet;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

use cairn_core::api::SourceSlice;
use cairn_core::{Error, Result, Span};
use cairn_graph::load::SourceRoots;

/// The largest file the server reads, in bytes.
pub const MAX_FILE_BYTES: u64 = 8 * 1024 * 1024;

/// The most bytes of text one slice carries.
pub const MAX_SLICE_BYTES: usize = 256 * 1024;

/// Normalises a repository-relative path: `/` between segments, no `.` or
/// empty segment. `None` for anything that is not such a path (absolute,
/// `..`, `\`, NUL, a drive letter, or nothing at all).
pub fn normalise(file: &str) -> Option<String> {
    if file.contains(['\\', '\0']) || file.starts_with('/') {
        return None;
    }
    let mut parts = Vec::new();
    for part in file.split('/') {
        match part {
            "" | "." => {}
            ".." => return None,
            p => parts.push(p),
        }
    }
    // A drive letter (`C:`) is refused only as the whole first segment, so
    // `docs/a:b.md` stays a valid name on Unix.
    if let Some(first) = parts.first()
        && first.len() == 2
        && first.as_bytes()[1] == b':'
        && first.as_bytes()[0].is_ascii_alphabetic()
    {
        return None;
    }
    (!parts.is_empty()).then(|| parts.join("/"))
}

fn not_found(file: &str) -> Error {
    Error::NotFound(format!("file {file}"))
}

/// The canonical path of `file` under `root`, if it is a regular file inside
/// it. `file` must already be normalised.
pub fn resolve(root: &Path, file: &str) -> Option<PathBuf> {
    let root = fs::canonicalize(root).ok()?;
    let canonical = fs::canonicalize(root.join(file)).ok()?;
    if !canonical.starts_with(&root) || !fs::metadata(&canonical).ok()?.is_file() {
        return None;
    }
    Some(canonical)
}

/// The root a normalised `file` is read under and its path there: the one
/// root of a repository and `file` itself, or in a system the member its
/// first segment names and the rest, which must itself be a normalised path
/// (so no drive letter can start it). `None` for a name that is not a member.
///
/// Not `SourceRoots::locate`: that refuses any path that starts with a letter
/// and a colon, a file name rule 1 lets through (`a:b.md` on Unix).
fn locate<'a>(roots: &'a SourceRoots, file: &'a str) -> Option<(&'a Path, &'a str)> {
    if !roots.is_system() {
        return roots.roots().first().map(|(_, root)| (*root, file));
    }
    let (name, rest) = file.split_once('/')?;
    (normalise(rest).as_deref() == Some(rest)).then_some(())?;
    Some((roots.root_of(name)?, rest))
}

/// Reads the whole file (up to the cap) as text, after the checks above.
/// `None` when it is not allowed, missing, not a regular file or too large,
/// and in a system when its first segment names no member.
pub fn read_text(roots: &SourceRoots, allowed: &HashSet<String>, file: &str) -> Option<String> {
    let file = normalise(file)?;
    if !allowed.contains(&file) {
        return None;
    }
    let (root, inner) = locate(roots, &file)?;
    let path = resolve(root, inner)?;
    let handle = File::open(path).ok()?;
    let meta = handle.metadata().ok()?;
    if !meta.is_file() || meta.len() > MAX_FILE_BYTES {
        return None;
    }
    let mut bytes = Vec::new();
    handle
        .take(MAX_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return None;
    }
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// Lines `start..=end` of `file`, as `getSource` answers.
pub fn read_slice(
    roots: &SourceRoots,
    allowed: &HashSet<String>,
    file: &str,
    start: Option<u32>,
    end: Option<u32>,
) -> Result<SourceSlice> {
    let text = read_text(roots, allowed, file).ok_or_else(|| not_found(file))?;
    let name = normalise(file).ok_or_else(|| not_found(file))?;
    let mut lines: Vec<&str> = text.split('\n').collect();
    if lines.len() > 1 && lines.last() == Some(&"") {
        lines.pop();
    }
    let total = u32::try_from(lines.len()).unwrap_or(u32::MAX);
    if start == Some(0) || end == Some(0) {
        return Err(Error::InvalidRequest("lines start at 1".into()));
    }
    let first = start.unwrap_or(1);
    if first > total {
        return Err(Error::InvalidRequest(format!(
            "start {first} is after the last line, {total}"
        )));
    }
    let last = end.unwrap_or(total).min(total);
    if last < first {
        return Err(Error::InvalidRequest(format!(
            "end {last} is before start {first}"
        )));
    }
    let mut out = String::new();
    let mut taken = 0u32;
    for line in &lines[(first - 1) as usize..last as usize] {
        let line = line.strip_suffix('\r').unwrap_or(line);
        let extra = line.len() + usize::from(taken > 0);
        if taken > 0 && out.len() + extra > MAX_SLICE_BYTES {
            break;
        }
        if taken > 0 {
            out.push('\n');
        }
        // A single line longer than the cap is clipped at a character
        // boundary. The contract has no field for it: `span` still counts the
        // line as returned, and `text` ends early. Callers see it by comparing
        // the text with the file.
        if line.len() > MAX_SLICE_BYTES {
            let mut cut = MAX_SLICE_BYTES;
            while !line.is_char_boundary(cut) {
                cut -= 1;
            }
            out.push_str(&line[..cut]);
        } else {
            out.push_str(line);
        }
        taken += 1;
    }
    Ok(SourceSlice {
        file: name,
        span: Span {
            start: first,
            end: first + taken - 1,
        },
        total_lines: total,
        text: out,
    })
}
