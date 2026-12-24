//! What the `Cargo.toml` files say: which crate a file is in, and which crates
//! that crate can use.
//!
//! graphify matches a name in one file to a symbol of the same name in
//! another, so a crate's `use crate::router` can end up at the `router.rs` of
//! a sample project. A crate cannot use a crate that its manifest does not
//! list, and the compiler holds everyone to it, so such a link is wrong
//! whatever its confidence.

use std::collections::{BTreeMap, BTreeSet};

use cairn_graph::load::SourceRoots;
use toml::{Table, Value};

use super::read::read_text;

/// One crate, as its manifest describes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Crate {
    /// Its name.
    pub name: String,
    /// The first line of its manifest's description, when it has one.
    pub description: Option<String>,
    /// The crates its code uses, by name: its `[dependencies]`.
    pub uses: BTreeSet<String>,
    /// The crates that only its tests, examples and build script use.
    pub uses_beside: BTreeSet<String>,
}

/// The crates of a codebase by their directories, which are named as the graph
/// names files: `""` for the root of a single repository.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Crates {
    by_dir: BTreeMap<String, Crate>,
}

impl Crates {
    /// Reads the manifest of every directory above one of the Rust `files`.
    pub fn read<'a>(files: impl IntoIterator<Item = &'a str>, roots: &SourceRoots) -> Self {
        let mut dirs = BTreeSet::new();
        for file in files.into_iter().filter(|f| f.ends_with(".rs")) {
            let mut dir = file;
            loop {
                dir = dir.rsplit_once('/').map_or("", |(d, _)| d);
                if !dirs.insert(dir) || dir.is_empty() {
                    break;
                }
            }
        }
        let manifests: BTreeMap<&str, Table> = dirs
            .into_iter()
            .filter_map(|dir| {
                let manifest = match dir {
                    "" => "Cargo.toml".to_owned(),
                    dir => format!("{dir}/Cargo.toml"),
                };
                Some((dir, read_text(roots, &manifest)?.parse().ok()?))
            })
            .collect();
        let by_dir = manifests
            .iter()
            .filter_map(|(dir, manifest)| {
                let shared = shared_dependencies(&manifests, dir);
                Some(((*dir).to_owned(), of_manifest(manifest, shared)?))
            })
            .collect();
        Self { by_dir }
    }

    /// The crate a file is in: the nearest one above it.
    pub fn of(&self, file: &str) -> Option<&Crate> {
        let mut dir = file;
        loop {
            dir = dir.rsplit_once('/').map_or("", |(d, _)| d);
            if let Some(found) = self.by_dir.get(dir) {
                return Some(found);
            }
            if dir.is_empty() {
                return None;
            }
        }
    }

    /// Every crate with its directory, sorted by directory.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &Crate)> {
        self.by_dir.iter().map(|(dir, c)| (dir.as_str(), c))
    }

    /// Whether code in `from` can name something in `to`. Files that are not
    /// Rust, and files in no crate, are not judged.
    pub fn allow(&self, from: &str, to: &str) -> bool {
        if !from.ends_with(".rs") || !to.ends_with(".rs") {
            return true;
        }
        match (self.of(from), self.of(to)) {
            (Some(a), Some(b)) => {
                a.name == b.name || a.uses.contains(&b.name) || a.uses_beside.contains(&b.name)
            }
            _ => true,
        }
    }
}

/// The `[workspace.dependencies]` that a crate in `dir` takes from: those of the
/// nearest workspace at or above it.
fn shared_dependencies<'a>(
    manifests: &'a BTreeMap<&str, Table>,
    mut dir: &str,
) -> Option<&'a Table> {
    loop {
        if let Some(workspace) = manifests.get(dir).and_then(|m| m.get("workspace")) {
            return workspace.get("dependencies")?.as_table();
        }
        if dir.is_empty() {
            return None;
        }
        dir = dir.rsplit_once('/').map_or("", |(d, _)| d);
    }
}

fn of_manifest(manifest: &Table, shared: Option<&Table>) -> Option<Crate> {
    let package = manifest.get("package")?.as_table()?;
    let mut found = Crate {
        name: package.get("name")?.as_str()?.to_owned(),
        description: package
            .get("description")
            .and_then(Value::as_str)
            .and_then(super::text::sentence),
        uses: BTreeSet::new(),
        uses_beside: BTreeSet::new(),
    };
    let targets = manifest.get("target").and_then(Value::as_table);
    let tables = targets
        .into_iter()
        .flat_map(|t| t.values().filter_map(Value::as_table));
    for table in std::iter::once(manifest).chain(tables) {
        found.uses.extend(names(table, "dependencies", shared));
        for beside in ["dev-dependencies", "build-dependencies"] {
            found.uses_beside.extend(names(table, beside, shared));
        }
    }
    Some(found)
}

/// The packages one table of dependencies names. A renamed one (`package =`)
/// goes by its own name, also when the workspace renames it.
fn names(manifest: &Table, table: &str, shared: Option<&Table>) -> Vec<String> {
    let entries = manifest.get(table).and_then(Value::as_table);
    entries
        .into_iter()
        .flatten()
        .map(|(key, value)| {
            let inherits = value.get("workspace").and_then(Value::as_bool) == Some(true);
            let value = if inherits {
                shared.and_then(|s| s.get(key)).unwrap_or(value)
            } else {
                value
            };
            let package = value.get("package").and_then(Value::as_str);
            package.unwrap_or(key).to_owned()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_crate_uses_only_what_its_manifest_lists() {
        let dir = tempfile::tempdir().expect("a directory");
        let write = |path: &str, text: &str| {
            let path = dir.path().join(path);
            std::fs::create_dir_all(path.parent().expect("a parent")).expect("created");
            std::fs::write(path, text).expect("written");
        };
        write("Cargo.toml", "[workspace]\nmembers = [\"a\", \"b\"]\n");
        write(
            "a/Cargo.toml",
            "[package]\nname = \"a\"\ndescription = \"The first one.\"\n\
             [dependencies]\nb.workspace = true\n\
             [target.'cfg(unix)'.dependencies]\nshort = { package = \"long-name\", version = \"1\" }\n\
             [dev-dependencies]\nhelper = \"1\"\n",
        );
        write("b/Cargo.toml", "[package]\nname = \"b\"\n");
        write("a/samples/x/Cargo.toml", "[package]\nname = \"x\"\n");
        let files = ["a/src/lib.rs", "a/samples/x/src/main.rs", "b/src/lib.rs"];
        let crates = Crates::read(files, &SourceRoots::single(dir.path()));

        let a = crates.of("a/tests/deep/one.rs").expect("in a crate");
        assert_eq!(
            (a.name.as_str(), a.description.as_deref()),
            ("a", Some("The first one."))
        );
        assert_eq!(a.uses.iter().collect::<Vec<_>>(), ["b", "long-name"]);
        assert_eq!(a.uses_beside.iter().collect::<Vec<_>>(), ["helper"]);
        assert!(
            crates.of("README.md").is_none(),
            "a workspace is not a crate"
        );

        assert!(crates.allow("a/src/lib.rs", "b/src/lib.rs"));
        assert!(!crates.allow("b/src/lib.rs", "a/src/lib.rs"));
        assert!(!crates.allow("a/src/lib.rs", "a/samples/x/src/main.rs"));
        assert!(crates.allow("a/src/lib.rs", "a/src/other.rs"));
        assert!(crates.allow("b/src/lib.rs", "web/a.ts"), "not judged");
        assert_eq!(crates.iter().count(), 3);
    }

    #[test]
    fn a_crate_that_the_workspace_renames_goes_by_its_own_name() {
        let dir = tempfile::tempdir().expect("a directory");
        let write = |path: &str, text: &str| {
            let path = dir.path().join(path);
            std::fs::create_dir_all(path.parent().expect("a parent")).expect("created");
            std::fs::write(path, text).expect("written");
        };
        write(
            "Cargo.toml",
            "[workspace]\nmembers = [\"crates/*\"]\n\
             [workspace.dependencies]\nstore = { package = \"notes-store\", path = \"crates/store\" }\n",
        );
        write(
            "crates/app/Cargo.toml",
            "[package]\nname = \"notes-app\"\n[dependencies]\nstore.workspace = true\nother = \"1\"\n",
        );
        write(
            "crates/store/Cargo.toml",
            "[package]\nname = \"notes-store\"\n",
        );
        let files = ["crates/app/src/main.rs", "crates/store/src/lib.rs"];
        let crates = Crates::read(files, &SourceRoots::single(dir.path()));
        let app = crates.of(files[0]).expect("in a crate");
        assert_eq!(
            app.uses.iter().collect::<Vec<_>>(),
            ["notes-store", "other"]
        );
        assert!(crates.allow(files[0], files[1]));
    }
}
