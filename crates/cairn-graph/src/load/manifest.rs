//! `manifest.json`: per-file hashes.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use cairn_core::{Error, Result};
use serde_json::Value;

use super::paths::{normalize, roots_for};

/// The per-file hashes graphify recorded, keyed by file path as graphify wrote it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Manifest {
    /// File path to hash.
    pub files: BTreeMap<String, String>,
}

impl Manifest {
    /// The hash recorded for `file`, if any.
    pub fn hash(&self, file: &str) -> Option<&str> {
        self.files.get(file).map(String::as_str)
    }
}

/// The fields of a manifest entry that hold a content hash, preferred first.
/// graphify 0.9 writes `ast_hash` (the file's content hash, kept current by
/// `update`) and `semantic_hash`; the others are accepted from other writers.
const HASH_KEYS: [&str; 5] = ["ast_hash", "hash", "sha256", "md5", "semantic_hash"];

/// Reads a `manifest.json`.
///
/// graphify 0.9 writes `{path: {"mtime", "seen", "ast_hash", "semantic_hash", ...}}`.
/// Also accepted: a `{"files": {path: entry}}` wrapper (only when every value
/// inside `files` is an entry object, so a file named `files` is not mistaken
/// for one), and an entry that is a bare hash string. Keys are normalised like
/// `source_file` (see [`Graph`](super::Graph)); the repo root is the parent of
/// the manifest's directory. An entry's hash is the first non-empty field of
/// `ast_hash`, `hash`, `sha256`, `md5` and `semantic_hash`; graphify blanks a
/// hash it has to recompute, so an empty one is no hash. Entries without a
/// hash are skipped.
pub fn load_manifest(path: &Path) -> Result<Manifest> {
    let bytes = fs::read(path)
        .map_err(|e| Error::InvalidGraph(format!("cannot read {}: {e}", path.display())))?;
    parse_manifest(&bytes, &path.parent().map(roots_for).unwrap_or_default())
}

pub(super) fn parse_manifest(bytes: &[u8], roots: &[String]) -> Result<Manifest> {
    let v: Value = serde_json::from_slice(bytes)
        .map_err(|e| Error::InvalidGraph(format!("manifest.json: {e}")))?;
    let Value::Object(top) = v else {
        return Err(Error::InvalidGraph("manifest.json: not an object".into()));
    };
    let map = match top.get("files") {
        Some(Value::Object(f)) if f.values().all(Value::is_object) => f,
        _ => &top,
    };
    let files = map
        .iter()
        .filter_map(|(k, v)| entry_hash(v).map(|h| (normalize(k, roots), h)))
        .collect();
    Ok(Manifest { files })
}

fn entry_hash(v: &Value) -> Option<String> {
    let non_empty = |s: &str| (!s.is_empty()).then(|| s.to_owned());
    match v {
        Value::String(s) => non_empty(s),
        Value::Object(o) => HASH_KEYS
            .iter()
            .find_map(|k| o.get(*k).and_then(Value::as_str).and_then(non_empty)),
        _ => None,
    }
}
