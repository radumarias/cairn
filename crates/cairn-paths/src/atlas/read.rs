//! Reading a file of the codebase, and which files are not to be read.

use std::fs::{self, File};
use std::io::Read;

use cairn_graph::load::SourceRoots;

/// The largest file that is read, in bytes.
pub const MAX_FILE_BYTES: u64 = 8 * 1024 * 1024;

/// The text of `file`, named as the graph names it. `None` for a file outside
/// its repository once symbolic links are resolved, one that is not a regular
/// file, is larger than [`MAX_FILE_BYTES`] or is not text (a NUL byte near the
/// start, as git decides it). Bytes that are not UTF-8 are replaced.
pub fn read_text(roots: &SourceRoots, file: &str) -> Option<String> {
    let (root, inner) = roots.locate(file)?;
    let root = fs::canonicalize(root).ok()?;
    let path = fs::canonicalize(root.join(inner)).ok()?;
    if !path.starts_with(&root) || !fs::metadata(&path).ok()?.is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    File::open(path)
        .ok()?
        .take(MAX_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 > MAX_FILE_BYTES || bytes[..bytes.len().min(8000)].contains(&0) {
        return None;
    }
    Some(match String::from_utf8(bytes) {
        Ok(text) => text,
        Err(e) => String::from_utf8_lossy(e.as_bytes()).into_owned(),
    })
}

/// Whether `file` is a regular file of its repository with no symbolic link
/// anywhere below the root. A tracked link could lead to a file that git does
/// not track, so a file that only git names must pass this.
pub fn is_plain_file(roots: &SourceRoots, file: &str) -> bool {
    let Some((root, inner)) = roots.locate(file) else {
        return false;
    };
    let mut path = root.to_path_buf();
    let mut last = None;
    for segment in inner.split('/').filter(|s| !s.is_empty() && *s != ".") {
        path.push(segment);
        match fs::symlink_metadata(&path) {
            Ok(meta) if !meta.file_type().is_symlink() => last = Some(meta.is_file()),
            _ => return false,
        }
    }
    last == Some(true)
}

/// Whether the name of a file says that it holds a password, a key or a token.
/// Such a file is never listed, tracked or not. A template of one
/// (`.env.example`) is listed, and so is source code about secrets
/// (`secrets.rs`).
///
/// The names are matched without their leading dot and by kind, not one by
/// one: the guard of R3 (`crates/cairn-agent/tests/no_api_key.rs`) allows no
/// source file to spell out the name of a credential file, this one included.
pub fn holds_a_secret(file: &str) -> bool {
    let name = file.rsplit('/').next().unwrap_or(file).to_ascii_lowercase();
    let (stem, ext) = name.rsplit_once('.').unwrap_or((&name, ""));
    match ext {
        "example" | "sample" | "template" | "dist" => return false,
        // A copy is as secret as the original.
        "bak" | "backup" | "old" | "orig" => return holds_a_secret(stem),
        // Terraform reads and writes `main.tfvars.json` as well.
        "json" if stem.ends_with(".tfvars") || stem.ends_with(".tfstate") => return true,
        _ => {}
    }
    let hidden = name.strip_prefix('.');
    let settings = matches!(
        ext,
        "json"
            | "yaml"
            | "yml"
            | "toml"
            | "ini"
            | "txt"
            | "xml"
            | "properties"
            | "conf"
            | "cfg"
            | "csv"
    );
    // `client_secret_12.apps.json` as much as `secrets.json`
    let mut words = stem.split(['-', '_', '.', ' ']);
    let says_so = words.any(|w| matches!(w, "secret" | "secrets" | "credential" | "credentials"));
    // `.env`, `.env.local`, `.envrc`, `prod.env`
    hidden.is_some_and(|n| n == "env" || n == "envrc" || n.starts_with("env."))
        || ext == "env"
        // What package managers, database clients and git keep logins in.
        || matches!(
            hidden,
            Some("npmrc" | "netrc" | "pypirc" | "pgpass" | "htpasswd" | "git-credentials" | "dockercfg")
        )
        || name == "credentials"
        // Keys and stores of keys, and the state of Terraform, which holds
        // every password it set.
        || matches!(
            ext,
            "pem" | "key" | "p8" | "p12" | "pfx" | "ppk" | "jks" | "keystore" | "kdbx" | "tfstate" | "tfvars"
        )
        // What `ssh-keygen` writes: `id_` and the kind of key. The public
        // half ends in `.pub`.
        || (ext.is_empty() && name.starts_with("id_"))
        || (settings
            && (says_so
                || ["service-account", "service_account"]
                    .iter()
                    .any(|w| stem.starts_with(w))))
}
