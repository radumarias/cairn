//! The share bundle: narrations and area names exported to `<repo>/.cairn/bundle/`
//! as versioned JSON by `cairn bake`, and read back into the cache on `serve`,
//! so a teammate with no agent reads the same lessons.
//!
//! Entries keep the full cache key, content hash included, so a lesson is
//! shown for unchanged code and stale for changed code (the importer also
//! restores the "latest hash" marker the narration cache uses to tell stale
//! from missing). Nothing machine-specific is exported: an entry that holds
//! an absolute path or an email address is skipped.

use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use rusqlite::params;
use serde::{Deserialize, Serialize};

use crate::{Store, StoreError, now_secs};

/// The format version of the bundle files.
pub const FORMAT: u32 = 1;
/// The narrations file, inside the bundle directory.
pub const NARRATIONS_FILE: &str = "narrations.json";
/// The area names file, inside the bundle directory.
pub const AREAS_FILE: &str = "areas.json";

/// The content hash of the rows that hold the latest hash of a key (see the
/// narration cache in `cairn-narrate`, which owns the same constant). They
/// are bookkeeping, not narrations, and are never exported.
const LATEST_MARKER: &str = "@latest";
/// Largest bundle file read, so a hostile bundle cannot exhaust memory.
const MAX_FILE_BYTES: u64 = 64 * 1024 * 1024;
/// Narrations kept per key: the latest and the most recent others.
const MAX_PER_KEY: usize = 3;
const SLOT_KINDS: [&str; 4] = ["node", "step", "area", "path_intro"];

/// A bundle could not be written or read.
#[derive(Debug, thiserror::Error)]
pub enum BundleError {
    /// The store failed.
    #[error(transparent)]
    Store(#[from] StoreError),
    /// A file could not be read or written.
    #[error("bundle io error: {0}")]
    Io(#[from] std::io::Error),
    /// A bundle file is not valid JSON of the expected shape.
    #[error("bundle file {file} is not readable: {message}")]
    Malformed {
        /// The file name.
        file: String,
        /// What is wrong.
        message: String,
    },
    /// The bundle was written by a newer Cairn.
    #[error("bundle file {file} has format {found}; this build reads format {FORMAT}")]
    UnsupportedFormat {
        /// The file name.
        file: String,
        /// The format it declares.
        found: u32,
    },
}

impl From<rusqlite::Error> for BundleError {
    fn from(e: rusqlite::Error) -> Self {
        Self::Store(e.into())
    }
}

/// One narration, with the whole cache key.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    /// `node`, `step`, `area` or `path_intro`.
    pub slot_kind: String,
    /// The id of the slot.
    pub slot_id: String,
    /// Hash of the source the narration is about.
    pub content_hash: String,
    /// Version of the prompt.
    pub prompt_version: String,
    /// Provider id.
    pub provider: String,
    /// Model name.
    pub model: String,
    /// Reader level.
    pub level: String,
    /// Language tag.
    pub language: String,
    /// The stored narration (JSON text), opaque to the bundle.
    pub text: String,
    /// Whether this is the newest narration of its key, for the stale lookup.
    #[serde(default)]
    pub latest: bool,
}

/// The narrations file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Narrations {
    /// [`FORMAT`].
    pub format: u32,
    /// The entries, in a stable order.
    pub narrations: Vec<Entry>,
}

/// One area's name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AreaName {
    /// The area id.
    pub id: String,
    /// Its readable name.
    pub name: String,
}

/// The area names file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AreaNames {
    /// [`FORMAT`].
    pub format: u32,
    /// The areas, sorted by id.
    pub areas: Vec<AreaName>,
}

/// What [`export`] did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Exported {
    /// Narrations written.
    pub narrations: usize,
    /// Narrations left out because they held an absolute path or an email.
    pub skipped: usize,
}

/// What [`import`] or [`import_member`] did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Imported {
    /// Narrations added to the cache.
    pub added: usize,
    /// Entries already cached, left alone.
    pub skipped: usize,
    /// Entries refused: an unknown slot kind, no content hash, text that is
    /// not a narration, or (from a member) a citation that is not a plain
    /// path inside the repository.
    pub invalid: usize,
    /// Entries of a member's bundle with no place in the system: not a node
    /// slot, or a node the member does not have. Always 0 for [`import`].
    pub unmapped: usize,
}

/// A member of a system whose bundle [`import_member`] reads.
pub struct Member<'a> {
    /// The member's name: the first segment of its files in the system.
    pub name: &'a str,
    /// The system's id of the member's node with this id of its own
    /// (graphify's `local_id`); `None` when the member has no such node.
    pub node: &'a dyn Fn(&str) -> Option<String>,
}

impl std::fmt::Debug for Member<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Member")
            .field("name", &self.name)
            .finish_non_exhaustive()
    }
}

/// True when `s` holds something that ties it to one machine or person: an
/// absolute path (Unix home or system directories, a Windows drive, a UNC
/// path), `root` (the repository's absolute path), or an email address. A
/// directory name only counts at the start of a path: `src/pages/home/` is fine.
pub fn looks_private(s: &str, root: Option<&str>) -> bool {
    // The text as given, where a root can hold `\n` itself (`C:\new`).
    if root.is_some_and(|r| names_root(s, r)) {
        return true;
    }
    // JSON escapes for whitespace would otherwise glue onto the next word.
    let s = s
        .replace("\\n", " ")
        .replace("\\t", " ")
        .replace("\\r", " ");
    if root.is_some_and(|r| names_root(&s, r)) {
        return true;
    }
    const PREFIXES: [&str; 13] = [
        "/home/",
        "/Users/",
        "/root/",
        "/var/",
        "/tmp/",
        "/private/",
        "/mnt/",
        "/etc/",
        "/opt/",
        "/Volumes/",
        "/srv/",
        "/usr/",
        "/workspace/",
    ];
    let starts_path = |i: usize| {
        s[..i]
            .chars()
            .next_back()
            .is_none_or(|c| !(c.is_alphanumeric() || matches!(c, '.' | '_' | '-' | '/' | '~')))
    };
    if PREFIXES
        .iter()
        .any(|p| s.match_indices(p).any(|(i, _)| starts_path(i)))
    {
        return true;
    }
    let b = s.as_bytes();
    // `C:\` or `C:/` (not the `p:/` inside `http://`: a drive letter stands alone).
    let drive = (0..b.len().saturating_sub(3)).any(|i| {
        b[i].is_ascii_alphabetic()
            && b[i + 1] == b':'
            && (b[i + 2] == b'\\' || b[i + 2] == b'/' && b[i + 3] != b'/')
            && (b[i + 3].is_ascii_alphanumeric() || b[i + 3] == b'\\')
            && (i == 0 || !b[i - 1].is_ascii_alphanumeric())
    });
    // `\\host\share` (a UNC path), as written or as JSON escapes it.
    let unc = s
        .match_indices("\\\\")
        .any(|(i, _)| b.get(i + 2).is_some_and(|c| c.is_ascii_alphanumeric()));
    drive || unc || has_email(&s)
}

/// Whether `s` names `root`. A root of two or more segments (`/data/app`)
/// counts anywhere in `s`, as plain text. A root of one segment, such as a
/// container's `/app`, is not counted inside a relative path
/// (`src/app/main.rs`, `my-app/x`, `src/(auth)/app`): right after a name character it counts
/// only when the word it ends is a URL (`vscode://file/app`) or a JSON escape
/// (`\n`, `\u00a0`). Whatever follows the root counts (`/app2` is a sibling
/// directory, as private as the root).
fn names_root(s: &str, root: &str) -> bool {
    let root = root.trim_end_matches(['/', '\\']);
    let segments = root.split(['/', '\\']).filter(|p| !p.is_empty()).count();
    // `/` or `C:\` names nothing of its own.
    if !root.contains(['/', '\\']) || segments == 0 {
        return false;
    }
    if segments >= 2 {
        return s.contains(root);
    }
    s.match_indices(root).any(|(i, _)| {
        let before = &s[..i];
        let word = before
            .rsplit(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '(' | '<' | '`'))
            .next()
            .unwrap_or_default();
        let mut back = before.chars().rev();
        let in_name = match back.next() {
            None => false,
            // `lib.app`, not `.../app`.
            Some('.') => back.next().is_some_and(char::is_alphanumeric),
            Some(c) => c.is_alphanumeric() || matches!(c, '_' | '-' | ')' | ']' | '}'),
        };
        !in_name || after_escape(before) || word.contains("://")
    })
}

/// Whether `s` ends with a JSON escape: `\b`, `\f`, `\n`, `\r`, `\t` or
/// `\u` and four hex digits.
fn after_escape(s: &str) -> bool {
    let b = s.as_bytes();
    let n = b.len();
    let short = n >= 2 && b[n - 2] == b'\\' && matches!(b[n - 1], b'b' | b'f' | b'n' | b'r' | b't');
    let unicode = n >= 6
        && b[n - 6] == b'\\'
        && b[n - 5] == b'u'
        && b[n - 4..].iter().all(u8::is_ascii_hexdigit);
    short || unicode
}

fn has_email(s: &str) -> bool {
    s.match_indices('@').any(|(i, _)| {
        let before = s[..i]
            .chars()
            .next_back()
            .is_some_and(char::is_alphanumeric);
        let dom: String = s[i + 1..]
            .chars()
            .take_while(|c| c.is_alphanumeric() || matches!(c, '.' | '-'))
            .collect();
        let dom = dom.trim_matches(|c| c == '.' || c == '-');
        // A real domain ends in a label of letters (`lodash@4.17.21` is a version).
        before
            && dom.rsplit_once('.').is_some_and(|(h, tld)| {
                !h.is_empty() && tld.len() >= 2 && tld.chars().all(char::is_alphabetic)
            })
    })
}

type GroupKey = (String, String, String, String, String, String, String);

/// Exports the narrations of `store` into `dir` as [`NARRATIONS_FILE`]: per
/// key, the narration written last (the others are stale history). `roots` are
/// the absolute paths of every directory analysed (the checkout, or each
/// repository of a system), refused wherever they appear. Narrations that name
/// one are left out before the newest few per key are chosen, so the newest
/// valid one is kept.
pub fn export(store: &Store, dir: &Path, roots: &[&Path]) -> Result<Exported, BundleError> {
    let rows: Vec<(Entry, i64)> = {
        let conn = store.conn();
        let mut stmt = conn.prepare(
            "SELECT slot_kind, slot_id, content_hash, prompt_version, provider, model, \
             level, language, text, touched_at FROM narration",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                Entry {
                    slot_kind: r.get(0)?,
                    slot_id: r.get(1)?,
                    content_hash: r.get(2)?,
                    prompt_version: r.get(3)?,
                    provider: r.get(4)?,
                    model: r.get(5)?,
                    level: r.get(6)?,
                    language: r.get(7)?,
                    text: r.get(8)?,
                    latest: false,
                },
                r.get(9)?,
            ))
        })?;
        rows.collect::<Result<_, _>>().map_err(StoreError::from)?
    };
    let group = |e: &Entry| -> GroupKey {
        (
            e.slot_kind.clone(),
            e.slot_id.clone(),
            e.prompt_version.clone(),
            e.provider.clone(),
            e.model.clone(),
            e.level.clone(),
            e.language.clone(),
        )
    };
    let latest: HashMap<GroupKey, String> = rows
        .iter()
        .filter(|(e, _)| e.content_hash == LATEST_MARKER)
        .map(|(e, _)| (group(e), e.text.clone()))
        .collect();
    let roots: Vec<String> = roots
        .iter()
        .map(|p| p.to_string_lossy().into_owned())
        .collect();
    let mut out = Exported::default();
    let mut by_key: HashMap<GroupKey, Vec<(Entry, i64)>> = HashMap::new();
    for (mut e, touched) in rows {
        if e.content_hash == LATEST_MARKER {
            continue;
        }
        let whole = format!(
            "{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}",
            e.slot_id,
            e.content_hash,
            e.prompt_version,
            e.provider,
            e.model,
            e.level,
            e.language,
            e.text
        );
        let private = if roots.is_empty() {
            looks_private(&whole, None)
        } else {
            roots.iter().any(|r| looks_private(&whole, Some(r)))
        };
        if private {
            out.skipped += 1;
            continue;
        }
        let g = group(&e);
        e.latest = latest.get(&g).is_some_and(|h| *h == e.content_hash);
        by_key.entry(g).or_default().push((e, touched));
    }
    // Per key: the latest narration, then the most recently used others, so a
    // lesson a teammate wrote for newer code is not dropped by an older cache.
    let mut entries = Vec::new();
    for (_, mut list) in by_key {
        list.sort_by(|(a, ta), (b, tb)| {
            (!a.latest, std::cmp::Reverse(*ta), &a.content_hash).cmp(&(
                !b.latest,
                std::cmp::Reverse(*tb),
                &b.content_hash,
            ))
        });
        entries.extend(list.into_iter().take(MAX_PER_KEY).map(|(e, _)| e));
    }
    entries.sort_by(|a, b| {
        (
            &a.slot_kind,
            &a.slot_id,
            &a.level,
            &a.language,
            &a.provider,
            &a.model,
            &a.prompt_version,
            &a.content_hash,
        )
            .cmp(&(
                &b.slot_kind,
                &b.slot_id,
                &b.level,
                &b.language,
                &b.provider,
                &b.model,
                &b.prompt_version,
                &b.content_hash,
            ))
    });
    out.narrations = entries.len();
    write_json(
        &dir.join(NARRATIONS_FILE),
        &Narrations {
            format: FORMAT,
            narrations: entries,
        },
    )?;
    Ok(out)
}

/// Writes the area names (id, name) into `dir` as [`AREAS_FILE`], sorted by id.
pub fn write_areas(dir: &Path, areas: &[(String, String)]) -> Result<usize, BundleError> {
    let mut list: Vec<AreaName> = areas
        .iter()
        .filter(|(_, n)| !looks_private(n, None))
        .map(|(id, name)| AreaName {
            id: id.clone(),
            name: name.clone(),
        })
        .collect();
    list.sort_by(|a, b| a.id.cmp(&b.id));
    let n = list.len();
    write_json(
        &dir.join(AREAS_FILE),
        &AreaNames {
            format: FORMAT,
            areas: list,
        },
    )?;
    Ok(n)
}

/// The area names of the bundle in `dir`; empty when there is none.
pub fn read_areas(dir: &Path) -> Result<Vec<AreaName>, BundleError> {
    Ok(read_json::<AreaNames>(&dir.join(AREAS_FILE), |a| a.format)?
        .map(|a| a.areas)
        .unwrap_or_default())
}

/// Fills the cache of `store` from the bundle in `dir`: each entry is added
/// unless the cache already holds that exact key, and the key's latest-hash
/// marker is set unless the cache already has one, so changed code shows the
/// lesson as stale. A missing bundle imports nothing.
pub fn import(store: &Store, dir: &Path) -> Result<Imported, BundleError> {
    let Some(file) = read_json::<Narrations>(&dir.join(NARRATIONS_FILE), |n| n.format)? else {
        return Ok(Imported::default());
    };
    insert(store, file.narrations, Imported::default())
}

/// Fills the cache of a system's `store` from the bundle a member baked
/// while it was served alone, in `dir` (the member's `.cairn/bundle/`), as
/// [`import`] does, with each entry moved into the system first: a node
/// slot's id becomes the system's id of that node (`member.node`), and each
/// citation's file gains `<member.name>/`. The content hash is kept: a node
/// of a member hashes the same in a system as alone. An entry of another
/// slot kind, or of a node the member does not have, is counted in
/// [`Imported::unmapped`]. Call it after [`import`] of the system's own
/// bundle, so that one wins for a key both hold. A missing bundle imports
/// nothing; one too large or of a newer format is an error, as for [`import`].
pub fn import_member(
    store: &Store,
    dir: &Path,
    member: &Member<'_>,
) -> Result<Imported, BundleError> {
    let Some(file) = read_json::<Narrations>(&dir.join(NARRATIONS_FILE), |n| n.format)? else {
        return Ok(Imported::default());
    };
    let mut out = Imported::default();
    let mut entries = Vec::with_capacity(file.narrations.len());
    for e in file.narrations {
        match into_system(e, member) {
            Ok(e) => entries.push(e),
            Err(Left::Unmapped) => out.unmapped += 1,
            Err(Left::Invalid) => out.invalid += 1,
        }
    }
    insert(store, entries, out)
}

/// Why a member's entry is left out.
enum Left {
    /// Not a node slot, or not a node of the member.
    Unmapped,
    /// Not a narration, or it cites a path that is not plain.
    Invalid,
}

/// `e` with the system's slot id and citations that name the member.
fn into_system(mut e: Entry, member: &Member<'_>) -> Result<Entry, Left> {
    if !SLOT_KINDS.contains(&e.slot_kind.as_str()) {
        return Err(Left::Invalid);
    }
    if e.slot_kind != "node" {
        return Err(Left::Unmapped);
    }
    let Some(id) = (member.node)(&e.slot_id) else {
        return Err(Left::Unmapped);
    };
    // Read as a narration, then edited as JSON, so fields this build does
    // not know are kept.
    if serde_json::from_str::<cairn_core::Narration>(&e.text).is_err() {
        return Err(Left::Invalid);
    }
    let Ok(mut value) = serde_json::from_str::<serde_json::Value>(&e.text) else {
        return Err(Left::Invalid);
    };
    // The narration may be written in serde's array form too: only the
    // object form is moved, and nothing here indexes into an array by name.
    let Some(sentences) = value
        .get_mut("sentences")
        .and_then(serde_json::Value::as_array_mut)
    else {
        return Err(Left::Invalid);
    };
    for s in sentences {
        let Some(citations) = s
            .get_mut("citations")
            .and_then(serde_json::Value::as_array_mut)
        else {
            return Err(Left::Invalid);
        };
        for c in citations {
            let Some(c) = c.as_object_mut() else {
                return Err(Left::Invalid);
            };
            let file = match c.get("file").and_then(serde_json::Value::as_str) {
                Some(file) if plain_relative(file) => format!("{}/{file}", member.name),
                _ => return Err(Left::Invalid),
            };
            c.insert("file".into(), file.into());
        }
    }
    let Ok(text) = serde_json::to_string(&value) else {
        return Err(Left::Invalid);
    };
    e.slot_id = id;
    e.text = text;
    Ok(e)
}

/// A path inside a repository with `/` between segments: no root, drive,
/// backslash, empty, `.` or `..` segment.
fn plain_relative(file: &str) -> bool {
    let b = file.as_bytes();
    let drive = b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':';
    !file.is_empty()
        && !drive
        && !file.contains(['\\', '\0'])
        && file.split('/').all(|seg| !matches!(seg, "" | "." | ".."))
}

/// Adds `entries` to the cache of `store` (see [`import`]), counting into `out`.
fn insert(store: &Store, entries: Vec<Entry>, mut out: Imported) -> Result<Imported, BundleError> {
    let mut conn = store.conn();
    let tx = conn.transaction().map_err(StoreError::from)?;
    for e in entries {
        let valid = SLOT_KINDS.contains(&e.slot_kind.as_str())
            && e.content_hash != LATEST_MARKER
            && !e.content_hash.is_empty()
            && serde_json::from_str::<cairn_core::Narration>(&e.text)
                .is_ok_and(|n| !n.sentences.is_empty());
        if !valid {
            out.invalid += 1;
            continue;
        }
        let now = now_secs();
        let added = tx
            .execute(
                "INSERT OR IGNORE INTO narration (slot_kind, slot_id, content_hash, \
                 prompt_version, provider, model, level, language, text, touched_at) \
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
                params![
                    e.slot_kind,
                    e.slot_id,
                    e.content_hash,
                    e.prompt_version,
                    e.provider,
                    e.model,
                    e.level,
                    e.language,
                    e.text,
                    now
                ],
            )
            .map_err(StoreError::from)?;
        // The newest narration of a key sets its marker (kept when one exists),
        // and a marker whose narration was pruned moves to it.
        if e.latest {
            tx.execute(
                "INSERT OR IGNORE INTO narration (slot_kind, slot_id, content_hash, \
             prompt_version, provider, model, level, language, text, touched_at) \
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
                params![
                    e.slot_kind,
                    e.slot_id,
                    LATEST_MARKER,
                    e.prompt_version,
                    e.provider,
                    e.model,
                    e.level,
                    e.language,
                    e.content_hash,
                    now
                ],
            )
            .map_err(StoreError::from)?;
            tx.execute(
            "UPDATE narration SET text=?9 WHERE slot_kind=?1 AND slot_id=?2 AND content_hash=?3 \
             AND prompt_version=?4 AND provider=?5 AND model=?6 AND level=?7 AND language=?8 \
             AND text != ?9 AND NOT EXISTS (SELECT 1 FROM narration o WHERE o.slot_kind=?1 \
             AND o.slot_id=?2 AND o.content_hash=narration.text AND o.prompt_version=?4 \
             AND o.provider=?5 AND o.model=?6 AND o.level=?7 AND o.language=?8)",
            params![
                e.slot_kind,
                e.slot_id,
                LATEST_MARKER,
                e.prompt_version,
                e.provider,
                e.model,
                e.level,
                e.language,
                e.content_hash
            ],
        )
        .map_err(StoreError::from)?;
        }
        if added > 0 {
            out.added += 1;
        } else {
            out.skipped += 1;
        }
    }
    tx.commit().map_err(StoreError::from)?;
    Ok(out)
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned())
}

/// Reads a bundle file; `None` when it does not exist.
fn read_json<T: serde::de::DeserializeOwned>(
    path: &Path,
    format: impl Fn(&T) -> u32,
) -> Result<Option<T>, BundleError> {
    let meta = match std::fs::metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    let malformed = |message: String| BundleError::Malformed {
        file: file_name(path),
        message,
    };
    if !meta.is_file() || meta.len() > MAX_FILE_BYTES {
        return Err(malformed("not a regular file, or too large".into()));
    }
    let bytes = std::fs::read(path)?;
    // Read the format first so a newer file is reported as such, not as malformed.
    #[derive(Deserialize)]
    struct Head {
        format: u32,
    }
    let head: Head = serde_json::from_slice(&bytes).map_err(|e| malformed(e.to_string()))?;
    if head.format != FORMAT {
        return Err(BundleError::UnsupportedFormat {
            file: file_name(path),
            found: head.format,
        });
    }
    let v: T = serde_json::from_slice(&bytes).map_err(|e| malformed(e.to_string()))?;
    debug_assert_eq!(format(&v), FORMAT);
    Ok(Some(v))
}

/// Writes `value` as pretty JSON through a temporary file and a rename.
fn write_json<T: Serialize>(path: &Path, value: &T) -> Result<(), BundleError> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let dir: PathBuf = path.parent().map(Path::to_path_buf).unwrap_or_default();
    std::fs::create_dir_all(&dir)?;
    let mut json = serde_json::to_vec_pretty(value).map_err(|e| BundleError::Malformed {
        file: file_name(path),
        message: e.to_string(),
    })?;
    json.push(b'\n');
    let tmp = path.with_extension(format!(
        "json.{}.{}.tmp",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let written = std::fs::File::create(&tmp)
        .and_then(|mut f| f.write_all(&json))
        .and_then(|()| std::fs::rename(&tmp, path));
    if let Err(e) = written {
        let _ = std::fs::remove_file(&tmp);
        return Err(e.into());
    }
    Ok(())
}

#[cfg(test)]
mod tests;
