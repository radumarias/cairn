//! Serving a system: `fixtures/repos/system-notes` checked out under directory
//! names that are not the member names, its merged graph loaded as `cairn
//! build` loads it, and the routes asked over it.

mod common;

use std::fs;
use std::path::{Path, PathBuf};

use axum::http::StatusCode;
use cairn_graph::load::{SourceRoots, SystemMember, load_system_graph};
use cairn_server::{AppState, Snapshot, app};
use common::*;
use serde_json::Value;
use tempfile::TempDir;

const FIXTURE_GRAPHS: &str = "../../fixtures/graphs/system-notes/0.9.128";
const FIXTURE_REPOS: &str = "../../fixtures/repos/system-notes";

fn manifest_dir() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

struct System {
    _dir: TempDir,
    home: PathBuf,
    /// Member name and its checkout.
    members: Vec<(String, PathBuf)>,
    router: axum::Router,
    state: AppState,
}

/// Renames the member `from` of a merged graph to `to`: its node ids, its
/// `repo` tag and the ends of its edges.
fn rename_member(graph: &mut Value, from: &str, to: &str) {
    let old = format!("{from}::");
    let new = format!("{to}::");
    let rename = |v: &mut Value| {
        if let Some(s) = v.as_str()
            && let Some(rest) = s.strip_prefix(&old)
        {
            *v = Value::String(format!("{new}{rest}"));
        }
    };
    for n in graph["nodes"].as_array_mut().unwrap() {
        rename(&mut n["id"]);
        if n["repo"] == from {
            n["repo"] = to.into();
        }
    }
    for l in graph["links"].as_array_mut().unwrap() {
        rename(&mut l["source"]);
        rename(&mut l["target"]);
    }
}

/// The fixture system: `core` checked out as `checkouts/lib-dir`, `cli` (or
/// `cli_name`) as `checkouts/app-dir`, the system directory `home`. `edit`
/// changes the merged graph before it is loaded.
fn system_named(cli_name: &str, edit: impl FnOnce(&mut Value)) -> System {
    let dir = TempDir::new().unwrap();
    let home = dir.path().join("home");
    fs::create_dir_all(home.join(".cairn")).unwrap();
    fs::write(
        home.join("README.md"),
        "# Notes\n\nThe notes library and its command line.\n",
    )
    .unwrap();
    let checkouts = dir.path().join("checkouts");
    let graphs = manifest_dir().join(FIXTURE_GRAPHS);
    let repos = manifest_dir().join(FIXTURE_REPOS);
    let mut members = Vec::new();
    for (graph_name, name, repo, checkout) in [
        ("core", "core", "notes-core", "lib-dir"),
        ("cli", cli_name, "notes-cli", "app-dir"),
    ] {
        let root = checkouts.join(checkout);
        copy_dir(&repos.join(repo), &root);
        let out = root.join("graphify-out");
        fs::create_dir_all(&out).unwrap();
        for f in ["graph.json", "manifest.json"] {
            fs::copy(graphs.join(graph_name).join(f), out.join(f)).unwrap();
        }
        members.push((name.to_owned(), root.canonicalize().unwrap()));
    }
    fs::write(
        members[0].1.join("README.md"),
        "# notes-core\n\nNotes, a store and a validator.\n",
    )
    .unwrap();

    let mut merged: Value =
        serde_json::from_slice(&fs::read(graphs.join("merged-graph.json")).unwrap()).unwrap();
    if cli_name != "cli" {
        rename_member(&mut merged, "cli", cli_name);
    }
    edit(&mut merged);
    let derived = home.join(".cairn/system");
    fs::create_dir_all(&derived).unwrap();
    let merged_path = derived.join("merged-graph.json");
    fs::write(&merged_path, merged.to_string()).unwrap();

    let loaded: Vec<SystemMember> = members
        .iter()
        .map(|(name, root)| SystemMember {
            name: name.clone(),
            out_dir: root.join("graphify-out"),
        })
        .collect();
    let graph = load_system_graph(&merged_path, &loaded).unwrap();
    let roots = SourceRoots::system(members.iter().cloned());
    let snapshot = Snapshot::build_system(&home, "notes", roots, graph).unwrap();
    let state = AppState::new(home.clone(), snapshot);
    let router = app(state.clone(), TOKEN, PORT, None).unwrap();
    System {
        _dir: dir,
        home,
        members,
        router,
        state,
    }
}

fn system() -> System {
    system_named("cli", |_| {})
}

async fn ok(router: &axum::Router, path: &str, schema: &str) -> Value {
    let (s, v) = get(router, path).await;
    assert_eq!(s, StatusCode::OK, "{path}: {v}");
    validate(schema, &v);
    v
}

fn ids(v: &Value) -> Vec<&str> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_str().unwrap())
        .collect()
}

fn enc(s: &str) -> String {
    s.replace(':', "%3A").replace('/', "%2F")
}

#[tokio::test]
async fn get_repo_lists_both_repositories() {
    let s = system();
    let repo = ok(&s.router, "/api/repo", "RepoSummary").await;
    assert_eq!(repo["name"], "notes");
    assert_eq!(repo["root"], "system");
    assert!(
        repo["readme"]
            .as_str()
            .is_some_and(|r| r.contains("its command line")),
        "{}",
        repo["readme"]
    );
    let repos = repo["repos"].as_array().unwrap();
    assert_eq!(repos.len(), 2, "{repo}");
    let names: Vec<&str> = repos.iter().map(|r| r["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["cli", "core"]);
    let all_areas: Vec<&str> = repo["areas"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["id"].as_str().unwrap())
        .collect();
    let all_entries = ids(&repo["entry_points"]);
    for r in repos {
        let name = r["name"].as_str().unwrap();
        assert_eq!(r["item"], format!("repo:{name}"));
        let areas = ids(&r["areas"]);
        assert!(!areas.is_empty(), "{name} has no areas: {r}");
        assert!(areas.iter().all(|a| all_areas.contains(a)), "{r}");
        for e in ids(&r["entry_points"]) {
            assert!(all_entries.contains(&e), "{e}");
            assert!(e.starts_with(&format!("{name}::")), "{e} is not in {name}");
        }
    }
    // Each repository's README opening, `None` where there is none.
    assert!(
        repos[1]["readme"]
            .as_str()
            .is_some_and(|r| r.contains("a store and a validator")),
        "{}",
        repos[1]
    );
    assert_eq!(repos[0]["readme"], Value::Null);
    // `cli` starts at its `main`; `core` is a library with none.
    assert_eq!(ids(&repos[0]["entry_points"]), ["cli::src_main_main"]);
    assert!(ids(&repos[1]["entry_points"]).is_empty());
    // Every area belongs to exactly one repository.
    let listed: usize = repos
        .iter()
        .map(|r| r["areas"].as_array().unwrap().len())
        .sum();
    assert_eq!(listed, all_areas.len());
}

#[tokio::test]
async fn get_hierarchy_opens_on_the_system_and_its_repositories() {
    let s = system();
    let h = ok(&s.router, "/api/hierarchy", "HierarchyView").await;
    assert_eq!(h["item"]["id"], "system");
    assert_eq!(h["item"]["level"], "system");
    assert_eq!(h["item"]["label"], "notes");
    let children: Vec<(&str, &str)> = h["children"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| (c["id"].as_str().unwrap(), c["level"].as_str().unwrap()))
        .collect();
    assert_eq!(children, [("repo:cli", "repo"), ("repo:core", "repo")]);
    // The links between the repositories, none of them EXTRACTED.
    let links = h["links"].as_array().unwrap();
    assert!(!links.is_empty(), "{h}");
    assert!(links.iter().all(|l| l["confidence"] != "EXTRACTED"), "{h}");

    let core = ok(
        &s.router,
        &format!("/api/hierarchy?id={}", enc("repo:core")),
        "HierarchyView",
    )
    .await;
    assert_eq!(core["item"]["parent"], "system");
}

#[tokio::test]
async fn get_source_reads_each_file_from_its_own_repository() {
    let s = system();
    let core = ok(
        &s.router,
        "/api/source?file=core/src/validate.rs",
        "SourceSlice",
    )
    .await;
    let cli = ok(
        &s.router,
        "/api/source?file=cli/src/validate.rs",
        "SourceSlice",
    )
    .await;
    assert_eq!(core["file"], "core/src/validate.rs");
    assert!(core["text"].as_str().unwrap().contains("check_title"));
    assert!(cli["text"].as_str().unwrap().contains("check_args"));
    assert_ne!(core["text"], cli["text"]);
}

#[tokio::test]
async fn get_source_refuses_what_leaves_a_repository() {
    // A file of `cli` that is a link into `core`, named by the graph so that
    // only the root check stands in the way.
    let s = system_named("cli", |g| {
        let node = serde_json::json!({
            "id": "cli::src_link", "label": "link.rs", "source_file": "src/link.rs",
            "source_location": "L1", "repo": "cli", "local_id": "src_link",
            "file_type": "code", "community": 0
        });
        g["nodes"].as_array_mut().unwrap().push(node);
    });
    let (core_root, cli_root) = (&s.members[0].1, &s.members[1].1);
    #[cfg(unix)]
    std::os::unix::fs::symlink(core_root.join("src/lib.rs"), cli_root.join("src/link.rs")).unwrap();
    // Without the privilege for links the file is missing, which is refused too.
    #[cfg(windows)]
    let _ = std::os::windows::fs::symlink_file(
        core_root.join("src/lib.rs"),
        cli_root.join("src/link.rs"),
    );
    assert!(s.state.snapshot().files().contains("cli/src/link.rs"));
    for file in [
        // A file of `core` under the name of `cli`, and the other way round.
        "cli/src/store.rs",
        "cli/src/lib.rs",
        "core/src/main.rs",
        // Out of one member into the other.
        "cli/../core/src/lib.rs",
        // Not a member, the bare member names, and the system's own files.
        "notes/src/lib.rs",
        "lib-dir/src/lib.rs",
        "core",
        "cli/",
        "README.md",
        ".cairn/system/merged-graph.json",
        // A link from one member into another.
        "cli/src/link.rs",
    ] {
        let (status, v) = get(&s.router, &format!("/api/source?file={}", enc(file))).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{file}: {v}");
        validate("ErrorBody", &v);
    }
}

#[tokio::test]
async fn the_graph_routes_answer_over_the_merged_graph() {
    let s = system();
    let r = &s.router;
    let n = ok(
        r,
        &format!("/api/node?id={}", enc("core::src_validate_check_title")),
        "NodeDetail",
    )
    .await;
    assert_eq!(n["node"]["file"], "core/src/validate.rs");
    let ancestors: Vec<&str> = n["ancestors"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["id"].as_str().unwrap())
        .collect();
    assert_eq!(&ancestors[..2], ["system", "repo:core"]);

    let found = ok(r, "/api/search?q=check", "SearchResults").await;
    let found: Vec<&str> = found["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n["id"].as_str().unwrap())
        .collect();
    assert!(
        found.contains(&"core::src_validate_check_title"),
        "{found:?}"
    );
    assert!(found.contains(&"cli::src_validate_check_args"), "{found:?}");

    let nb = ok(
        r,
        &format!("/api/neighbours?id={}", enc("cli::src_main_run_app")),
        "Subgraph",
    )
    .await;
    assert!(
        nb["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|n| n["id"] == "core::src_lib_create_note"),
        "{nb}"
    );

    let t = ok(
        r,
        &format!(
            "/api/trace?from={}&to={}",
            enc("cli::src_main_main"),
            enc("core::src_validate_check_title")
        ),
        "Trace",
    )
    .await;
    let path: Vec<&str> = t["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n["id"].as_str().unwrap())
        .collect();
    assert_eq!(path.first(), Some(&"cli::src_main_main"), "{t}");
    assert_eq!(path.last(), Some(&"core::src_validate_check_title"), "{t}");
}

#[tokio::test]
async fn no_edge_between_the_repositories_is_extracted() {
    let s = system();
    let snap = s.state.snapshot();
    let g = snap.graph();
    let mut between = 0;
    for e in g.edges() {
        let (a, b) = (g.repo_of(&e.source), g.repo_of(&e.target));
        if a.is_some() && b.is_some() && a != b {
            between += 1;
            assert_ne!(
                e.confidence,
                cairn_core::Confidence::Extracted,
                "{e:?} crosses repositories"
            );
        }
    }
    assert!(between > 0);
}

#[tokio::test]
async fn a_member_named_fixtures_keeps_its_main() {
    // An example's `main` beside the program's: the rules see `examples/` and
    // `src/` inside the repository, not the member's name.
    let s = system_named("fixtures", |g| {
        let node = serde_json::json!({
            "id": "fixtures::examples_demo_main", "label": "main()",
            "source_file": "examples/demo.rs", "source_location": "L1",
            "repo": "fixtures", "local_id": "examples_demo_main",
            "file_type": "code", "community": 0
        });
        g["nodes"].as_array_mut().unwrap().push(node);
    });
    let repo = ok(&s.router, "/api/repo", "RepoSummary").await;
    let fixtures = repo["repos"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["name"] == "fixtures")
        .unwrap();
    assert_eq!(
        ids(&fixtures["entry_points"]),
        ["fixtures::src_main_main"],
        "{repo}"
    );
    assert!(ids(&repo["entry_points"]).contains(&"fixtures::src_main_main"));
    let src = ok(
        &s.router,
        "/api/source?file=fixtures/src/main.rs",
        "SourceSlice",
    )
    .await;
    assert!(src["text"].as_str().unwrap().contains("fn main"));
}

#[tokio::test]
async fn no_response_holds_a_directory_of_the_machine() {
    let s = system();
    let r = &s.router;
    let mut paths = vec![
        "/api/repo".to_owned(),
        "/api/hierarchy".to_owned(),
        format!("/api/hierarchy?id={}", enc("repo:cli")),
        format!("/api/hierarchy?id={}", enc("repo:core")),
        format!("/api/node?id={}", enc("cli::src_main_main")),
        "/api/search?q=note".to_owned(),
        format!("/api/neighbours?id={}", enc("core::src_lib_create_note")),
        format!(
            "/api/trace?from={}&to={}&directed=false",
            enc("cli::src_main_main"),
            enc("core::src_validate_check_title")
        ),
        "/api/source?file=core/src/lib.rs".to_owned(),
        "/api/source?file=cli/src/main.rs".to_owned(),
        "/api/paths".to_owned(),
        "/api/progress".to_owned(),
        "/api/domains".to_owned(),
        "/api/diff".to_owned(),
        // Refusals: their messages name only what was asked for.
        "/api/source?file=nope/src/lib.rs".to_owned(),
        "/api/source?file=core/src/nope.rs".to_owned(),
        "/api/source?file=core/src/lib.rs&start=9999".to_owned(),
        format!("/api/node?id={}", enc("core::nope")),
        format!("/api/hierarchy?id={}", enc("repo:nope")),
    ];
    // Every item of the tree.
    let snap = s.state.snapshot();
    paths.extend(
        snap.hierarchy()
            .items()
            .map(|i| format!("/api/hierarchy?id={}", enc(i.id.as_str()))),
    );
    let secrets: Vec<String> = s
        .members
        .iter()
        .map(|(_, root)| root.display().to_string())
        .chain([s.home.display().to_string()])
        .chain(
            s.members
                .iter()
                .map(|(_, root)| root.file_name().unwrap().to_string_lossy().into_owned()),
        )
        .collect();
    for path in &paths {
        let (status, _, body) = send(
            r,
            &format!("/{TOKEN}{path}"),
            Some(&format!("127.0.0.1:{PORT}")),
        )
        .await;
        assert_ne!(status, StatusCode::INTERNAL_SERVER_ERROR, "{path}");
        let text = String::from_utf8_lossy(&body);
        for secret in &secrets {
            assert!(
                !text.contains(secret.as_str()),
                "{path} shows {secret}: {text}"
            );
        }
    }
}

#[tokio::test]
async fn paths_read_files_through_the_members() {
    let s = system();
    let paths = ok(&s.router, "/api/paths", "PathList").await;
    assert!(!paths["paths"].as_array().unwrap().is_empty(), "{paths}");
}

#[test]
fn the_agent_stays_out_of_every_member_and_the_system_directory() {
    let s = system();
    let mut dirs = s.state.analysed_dirs();
    dirs.sort();
    let mut want: Vec<PathBuf> = s.members.iter().map(|(_, r)| r.clone()).collect();
    want.push(s.home.clone());
    want.sort();
    assert_eq!(dirs, want);
}

#[test]
fn a_system_needs_its_members_directories() {
    let s = system();
    let graph = s.state.snapshot();
    // A missing member directory is an error that names the member only.
    let gone = s.home.join("gone");
    let graph_path = s.home.join(".cairn/system/merged-graph.json");
    let loaded: Vec<SystemMember> = s
        .members
        .iter()
        .map(|(n, r)| SystemMember {
            name: n.clone(),
            out_dir: r.join("graphify-out"),
        })
        .collect();
    let g = load_system_graph(&graph_path, &loaded).unwrap();
    let roots = SourceRoots::system([("core", gone.clone()), ("cli", s.members[1].1.clone())]);
    let err = Snapshot::build_system(&s.home, "notes", roots, g).unwrap_err();
    assert!(err.to_string().contains("`core`"), "{err}");
    assert!(
        !err.to_string().contains(&gone.display().to_string()),
        "{err}"
    );
    // One root is not a system.
    let g = load_system_graph(&graph_path, &loaded).unwrap();
    assert!(Snapshot::build_system(&s.home, "notes", SourceRoots::single(&s.home), g).is_err());
    drop(graph);
}

/// A file name with a colon is readable at the top of a repository and of a
/// member; a member path that starts with a drive letter is not.
#[cfg(unix)]
#[test]
fn a_colon_in_a_top_level_name_is_read_in_both() {
    use std::collections::HashSet;
    let dir = TempDir::new().unwrap();
    let root = dir.path().join("repo");
    fs::create_dir_all(root.join("c:")).unwrap();
    fs::write(root.join("a:b.md"), "colon\n").unwrap();
    fs::write(root.join("c:/x"), "drive\n").unwrap();
    let read = |roots: &SourceRoots, file: &str| {
        let allowed = HashSet::from([file.to_owned()]);
        cairn_server::source::read_text(roots, &allowed, file)
    };
    let single = SourceRoots::single(&root);
    assert_eq!(read(&single, "a:b.md").as_deref(), Some("colon\n"));
    let other = dir.path().join("other");
    fs::create_dir_all(&other).unwrap();
    let system = SourceRoots::system([("core", root.clone()), ("cli", other)]);
    assert_eq!(read(&system, "core/a:b.md").as_deref(), Some("colon\n"));
    assert_eq!(read(&system, "core/c:/x"), None);
    assert_eq!(read(&system, "cli/a:b.md"), None);
}
