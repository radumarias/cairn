//! Systems for the watch and diff tests: the `system-notes` fixture checked
//! out under directory names that are not the member names, or a system made
//! of hand-written files and a hand-written merged graph.
#![allow(dead_code)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use cairn_graph::load::{SourceRoots, SystemMember, load_system_graph};
use cairn_server::{AppState, Snapshot, app};
use serde_json::Value;
use tempfile::TempDir;

use crate::common::{PORT, TOKEN, copy_dir};

const FIXTURE_GRAPHS: &str = "../../fixtures/graphs/system-notes/0.9.128";
const FIXTURE_REPOS: &str = "../../fixtures/repos/system-notes";

pub struct System {
    pub dir: TempDir,
    /// The directory that holds `.cairn/`.
    pub home: PathBuf,
    /// Each member's name and canonical directory, sorted by name.
    pub members: Vec<(String, PathBuf)>,
    pub router: axum::Router,
    pub state: AppState,
}

impl System {
    pub fn root(&self, name: &str) -> &Path {
        &self.members.iter().find(|(n, _)| n == name).unwrap().1
    }
}

fn manifest_dir() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

/// The merged graph of `system-notes` as graphify wrote it.
pub fn notes_merged_graph() -> Value {
    let path = manifest_dir()
        .join(FIXTURE_GRAPHS)
        .join("merged-graph.json");
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

/// `system-notes`: `core` checked out as `checkouts/lib-dir`, `cli` as
/// `checkouts/app-dir`, each with its own `graphify-out/`, and the merged
/// graph in `home/.cairn/system/`.
pub fn notes() -> System {
    let dir = TempDir::new().unwrap();
    let checkouts = dir.path().join("checkouts");
    let graphs = manifest_dir().join(FIXTURE_GRAPHS);
    let repos = manifest_dir().join(FIXTURE_REPOS);
    let mut members = Vec::new();
    for (name, repo, checkout) in [
        ("cli", "notes-cli", "app-dir"),
        ("core", "notes-core", "lib-dir"),
    ] {
        let root = checkouts.join(checkout);
        copy_dir(&repos.join(repo), &root);
        let out = root.join("graphify-out");
        fs::create_dir_all(&out).unwrap();
        for f in ["graph.json", "manifest.json"] {
            fs::copy(graphs.join(name).join(f), out.join(f)).unwrap();
        }
        members.push((name.to_owned(), root));
    }
    serve(dir, members, &notes_merged_graph(), "notes")
}

/// A system of hand-written members: each is a name and its files (path,
/// text). `merged` is the merged graph to serve.
pub fn custom(members: &[(&str, &[(&str, &str)])], merged: &Value) -> System {
    let dir = TempDir::new().unwrap();
    let mut roots = Vec::new();
    for (name, files) in members {
        let root = dir.path().join("checkouts").join(format!("{name}-dir"));
        for (path, text) in *files {
            let p = root.join(path);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, text).unwrap();
        }
        fs::create_dir_all(root.join("graphify-out")).unwrap();
        roots.push(((*name).to_owned(), root));
    }
    serve(dir, roots, merged, "custom")
}

fn serve(dir: TempDir, members: Vec<(String, PathBuf)>, merged: &Value, label: &str) -> System {
    let home = dir.path().join("home");
    let derived = home.join(".cairn/system");
    fs::create_dir_all(&derived).unwrap();
    let merged_path = derived.join("merged-graph.json");
    fs::write(&merged_path, merged.to_string()).unwrap();
    let mut members: Vec<(String, PathBuf)> = members
        .into_iter()
        .map(|(n, r)| (n, r.canonicalize().unwrap()))
        .collect();
    members.sort();
    let loaded: Vec<SystemMember> = members
        .iter()
        .map(|(name, root)| SystemMember {
            name: name.clone(),
            out_dir: root.join("graphify-out"),
        })
        .collect();
    let graph = load_system_graph(&merged_path, &loaded).unwrap();
    let roots = SourceRoots::system(members.iter().cloned());
    let snapshot = Snapshot::build_system(&home, label, roots, graph).unwrap();
    let state = AppState::new(home.clone(), snapshot);
    let router = app(state.clone(), TOKEN, PORT, None).unwrap();
    System {
        dir,
        home,
        members,
        router,
        state,
    }
}

/// Git in `root` only. Run from a git hook, the environment names the outer
/// repository (`GIT_DIR`, `GIT_INDEX_FILE`, ...): clear it so a commit here
/// never lands there.
pub fn git(root: &Path, args: &[&str]) -> String {
    let mut cmd = Command::new("git");
    for (k, _) in std::env::vars_os() {
        if k.to_string_lossy().starts_with("GIT_") {
            cmd.env_remove(k);
        }
    }
    let out = cmd
        .arg("-C")
        .arg(root)
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

/// `git init` and one commit of everything in `root`.
pub fn commit_all(root: &Path) {
    git(root, &["init", "-q", "-b", "main"]);
    git(root, &["add", "-A"]);
    git(root, &["commit", "-q", "-m", "base"]);
}

/// Writes `script` as an executable named `name` in `dir` and returns its
/// path: a `/bin/sh` script, written under a temporary name, made executable,
/// then renamed.
#[cfg(unix)]
pub fn write_script(dir: &Path, name: &str, script: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let tmp = dir.join(format!("{name}.tmp"));
    fs::write(&tmp, script).unwrap();
    fs::set_permissions(&tmp, fs::Permissions::from_mode(0o755)).unwrap();
    let bin = dir.join(name);
    fs::rename(&tmp, &bin).unwrap();
    bin
}

/// Windows: the same script as `<name>.sh`, run by Git for Windows' `sh`
/// from a `<name>.cmd` that `PATHEXT` lookup finds. `CAIRN_TEST_SH` names
/// another `sh.exe`.
#[cfg(windows)]
pub fn write_script(dir: &Path, name: &str, script: &str) -> PathBuf {
    let sh = std::env::var_os("CAIRN_TEST_SH")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Program Files\Git\bin\sh.exe"));
    assert!(sh.is_file(), "no sh at {}; set CAIRN_TEST_SH", sh.display());
    fs::write(dir.join(format!("{name}.sh")), script).unwrap();
    let tmp = dir.join(format!("{name}.tmp"));
    let cmd = format!(
        "@\"{}\" \"%~dp0{name}.sh\" %*\r\n@exit /b %ERRORLEVEL%\r\n",
        sh.display()
    );
    fs::write(&tmp, cmd).unwrap();
    let bin = dir.join(format!("{name}.cmd"));
    fs::rename(&tmp, &bin).unwrap();
    bin
}

/// Fails unless two snapshots serve the same: the graph with Cairn's
/// additions, every enriched node, the hierarchy (items, sizes, links, the
/// item of each node), the areas (and the area of each node), the summary,
/// the files `getSource` may serve and the roots.
pub fn assert_same(a: &Snapshot, b: &Snapshot) {
    let (ga, gb) = (a.graph(), b.graph());
    assert!(ga.nodes().eq(gb.nodes()), "graph nodes differ");
    assert!(ga.edges().eq(gb.edges()), "graph edges differ");
    for n in ga.nodes() {
        assert_eq!(a.node(&n.id), b.node(&n.id), "node {}", n.id);
        assert_eq!(
            a.hierarchy().item_of_node(&n.id),
            b.hierarchy().item_of_node(&n.id),
            "item of {}",
            n.id
        );
        assert_eq!(
            a.areas().area_of(&n.id),
            b.areas().area_of(&n.id),
            "area of {}",
            n.id
        );
    }
    assert!(
        a.hierarchy().items().eq(b.hierarchy().items()),
        "hierarchy items differ"
    );
    for item in a.hierarchy().items() {
        assert_eq!(
            a.hierarchy().size(&item.id),
            b.hierarchy().size(&item.id),
            "size of {}",
            item.id
        );
        assert_eq!(
            a.hierarchy().links_at(&item.id),
            b.hierarchy().links_at(&item.id),
            "links at {}",
            item.id
        );
    }
    assert_eq!(a.areas().areas, b.areas().areas, "areas differ");
    assert_eq!(a.areas().links, b.areas().links, "area links differ");
    assert_eq!(a.summary(), b.summary(), "summaries differ");
    assert_eq!(a.files(), b.files(), "files differ");
    assert_eq!(a.roots(), b.roots(), "roots differ");
}

/// The merged graph in `home`'s `.cairn/system/`, loaded as the server
/// loads it.
pub fn load_merged(sys: &System) -> cairn_graph::load::Graph {
    let loaded: Vec<SystemMember> = sys
        .members
        .iter()
        .map(|(name, root)| SystemMember {
            name: name.clone(),
            out_dir: root.join("graphify-out"),
        })
        .collect();
    load_system_graph(&sys.home.join(".cairn/system/merged-graph.json"), &loaded).unwrap()
}

/// A full build of the system's merged graph as it is on disk now, over
/// `roots` (the served snapshot's: the watcher spells them as the engine
/// does, without Windows' `\\?\` prefix).
pub fn fresh_build(sys: &System, label: &str, roots: SourceRoots) -> Snapshot {
    Snapshot::build_system(&sys.home, label, roots, load_merged(sys)).unwrap()
}
