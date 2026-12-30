use std::collections::HashMap;
use std::fs;
use std::path::Path;

use cairn_core::{Node, NodeCategory, NodeId, NodeKind};
use cairn_graph::load::{Graph, SourceRoots};

use super::*;
use crate::generators::system_tests::{NOTES, SystemFixture};
use crate::hierarchy::testing::GraphJson;
use crate::order::testing::{TREES, graph, repo};

/// Everything an atlas is built from, owned.
pub(crate) struct Made {
    pub(crate) graph: Graph,
    pub(crate) nodes: HashMap<NodeId, Node>,
    pub(crate) tree: Hierarchy,
    pub(crate) areas: Areas,
    pub(crate) roots: SourceRoots,
    git: Git,
    pub(crate) plan: Plan,
    entry_points: Vec<NodeId>,
}

impl Made {
    /// The graph with what the server adds to it: resolved imports, enriched
    /// nodes and the calls graphify missed.
    pub(crate) fn new(mut graph: Graph, root: &Path) -> Self {
        let roots = SourceRoots::single(root);
        graph.resolve_crate_imports(&roots);
        let enricher = cairn_enrich::Enricher::new();
        let mut nodes: Vec<Node> = graph.nodes().cloned().collect();
        enricher.enrich(&roots, &mut nodes);
        let calls = enricher.infer_calls(&roots, &nodes, graph.edges());
        graph.add_inferred_edges(calls);
        let tree = Hierarchy::build(&graph, Some(root));
        let areas = Areas::build(&graph, &tree);
        Self {
            nodes: nodes.into_iter().map(|n| (n.id.clone(), n)).collect(),
            tree,
            areas,
            roots,
            graph,
            git: Git::default(),
            plan: Plan::default(),
            entry_points: Vec::new(),
        }
    }

    pub(crate) fn system(s: SystemFixture) -> Self {
        Self {
            graph: s.graph,
            nodes: s.enriched,
            tree: s.tree,
            areas: s.areas,
            roots: s.roots,
            git: Git::default(),
            plan: Plan::default(),
            entry_points: Vec::new(),
        }
    }

    pub(crate) fn atlas(&self) -> Atlas {
        self.atlas_by(&self.plan)
    }

    pub(crate) fn atlas_by(&self, plan: &Plan) -> Atlas {
        let lookup = |id: &NodeId| self.nodes.get(id);
        build(&Input {
            nodes: Context::new(&self.graph).with_nodes(&lookup),
            hierarchy: &self.tree,
            areas: &self.areas,
            roots: &self.roots,
            entry_points: &self.entry_points,
            git: &self.git,
            plan,
        })
    }
}

/// What the contract promises of every atlas.
fn assert_whole(atlas: &Atlas, name: &str) {
    let symbols: usize = atlas.files.iter().map(|f| f.symbols.len()).sum();
    assert!(!atlas.files.is_empty(), "{name}: no files");
    assert!(atlas.files.is_sorted_by(|a, b| a.path < b.path), "{name}");
    for file in &atlas.files {
        let group = &atlas.groups[file.group as usize];
        assert_eq!(group.layer, file.layer, "{name}: {}", file.path);
        assert!((group.layer as usize) < atlas.layers.len());
        assert!(file.path.starts_with(&group.path), "{name}: {}", file.path);
        for symbol in &file.symbols {
            assert!(symbol.span.end <= file.lines, "{name}: {}", symbol.id);
        }
    }
    for (i, _) in atlas.layers.iter().enumerate() {
        assert!(atlas.files.iter().any(|f| f.layer as usize == i), "{name}");
    }
    let l = &atlas.links;
    let n = l.source.len();
    let columns = [&l.relation, &l.confidence, &l.score, &l.line];
    assert!(l.target.len() == n && columns.iter().all(|c| c.len() == n));
    for end in l.source.iter().chain(&l.target) {
        match usize::try_from(*end) {
            Ok(symbol) => assert!(symbol < symbols, "{name}"),
            Err(_) => assert!((-1 - end) as usize <= atlas.files.len(), "{name}"),
        }
    }
    assert!(!l.relations.iter().any(cairn_core::Relation::is_containment));
}

#[test]
fn every_fixture_gives_a_whole_atlas_that_does_not_change() {
    for name in TREES {
        let made = Made::new(graph(name), &repo(name));
        let atlas = made.atlas();
        assert_whole(&atlas, name);
        assert_eq!(atlas, made.atlas(), "{name}");
        assert!(!atlas.links.source.is_empty(), "{name}: no links");
        assert!(atlas.files.iter().any(|f| !f.symbols.is_empty()), "{name}");
    }
}

#[test]
fn layers_come_from_the_areas_and_users_stand_above_what_they_use() {
    let made = Made::new(graph("rust-notes"), &repo("rust-notes"));
    let atlas = made.atlas();
    let mut rows: Vec<(u32, &str)> = atlas
        .layers
        .iter()
        .map(|l| (l.row, l.title.as_str()))
        .collect();
    rows.sort_unstable();
    assert_eq!(
        rows,
        [
            (0, "Tests"),
            (1, "Service"),
            (2, "Store"),
            (3, "Validate"),
            (4, "Error")
        ]
    );
    let service = &atlas.layers[0];
    assert_eq!(service.id, "service");
    assert_eq!(service.area.as_ref(), Some(&made.areas.areas[0].id));

    let router = atlas
        .files
        .iter()
        .find(|f| f.path == "src/router.rs")
        .expect("the router");
    assert!(router.in_graph && router.node.is_some());
    assert_eq!(router.lines, 19);
    let dispatch = &router.symbols[0];
    assert_eq!(
        (dispatch.name.as_str(), dispatch.kind),
        ("dispatch", NodeKind::Function)
    );
    assert!(
        dispatch
            .signature
            .as_deref()
            .is_some_and(|s| s.contains("fn dispatch<S: Store>("))
    );
}

#[test]
fn a_system_says_which_repository_a_layer_is_of() {
    for (name, made) in [
        ("system-notes", Made::system(SystemFixture::notes(&NOTES))),
        ("system-shapes", Made::system(SystemFixture::shapes())),
    ] {
        let atlas = made.atlas();
        assert_whole(&atlas, name);
        assert_eq!(atlas.commit, None);
        assert!(
            atlas.layers.iter().all(|l| l.title.contains(" in ")),
            "{name}"
        );
        let mut ids: Vec<&str> = atlas.layers.iter().map(|l| l.id.as_str()).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), atlas.layers.len(), "{name}: ids are unique");
    }
}

/// Two crates and a sample project, with the links graphify would make by name.
fn two_crates(dir: &Path) -> Made {
    let write = |path: &str, text: &str| {
        let path = dir.join(path);
        fs::create_dir_all(path.parent().expect("a parent")).expect("created");
        fs::write(path, text).expect("written");
    };
    write(
        "crates/app/Cargo.toml",
        "[package]\nname = \"app\"\n[dependencies]\nbase = \"1\"\n",
    );
    write("crates/base/Cargo.toml", "[package]\nname = \"base\"\n");
    write("fixtures/tiny/Cargo.toml", "[package]\nname = \"tiny\"\n");
    write(
        "crates/app/src/main.rs",
        "//! The program itself, in full.\nfn main() {}\n",
    );
    write("crates/app/src/deep/x.rs", "fn deep() {}\n");
    write("crates/base/src/lib.rs", "pub fn base() {}\n");
    write("fixtures/tiny/src/router.rs", "pub fn route() {}\n");
    write("fixtures/api/repo.json", "{}\n");
    write(
        "fixtures/README.md",
        "# Samples\n\nTiny projects to test on.\n",
    );
    write("README.md", "# App\n\nThe app that does it all.\n");
    write("crates/base/NOTES.md", "Why the base is as it is.\n");
    write("assets/logo.svg", "<svg/>\n");
    write(".env", "PASSWORD=1\n");
    write("deploy/prod.env", "PASSWORD=1\n");
    fs::write(dir.join("assets/logo.bin"), b"\x7fELF\0\0").expect("written");

    let mut g = GraphJson::new();
    let main = g.file("crates/app/src/main.rs", Some(0));
    let deep = g.file("crates/app/src/deep/x.rs", Some(0));
    let base = g.file("crates/base/src/lib.rs", Some(1));
    let tiny = g.file("fixtures/tiny/src/router.rs", Some(2));
    let f_main = g.sym("main", "main()", "crates/app/src/main.rs", 2, Some(0));
    let f_base = g.sym("base", "base()", "crates/base/src/lib.rs", 1, Some(1));
    let f_route = g.sym(
        "route",
        "route()",
        "fixtures/tiny/src/router.rs",
        1,
        Some(2),
    );
    let f_deep = g.sym("deep", "deep()", "crates/app/src/deep/x.rs", 1, Some(0));
    for (file, symbol) in [
        (&main, &f_main),
        (&base, &f_base),
        (&tiny, &f_route),
        (&deep, &f_deep),
    ] {
        g.edge(file, symbol, "contains", "EXTRACTED");
    }
    g.edge(&f_main, &f_base, "calls", "INFERRED");
    g.edge(&f_main, &f_deep, "calls", "EXTRACTED");
    g.edge(&main, &tiny, "imports_from", "EXTRACTED");
    g.edge(&base, &main, "imports_from", "EXTRACTED");
    g.edge(&f_main, &f_main, "calls", "EXTRACTED");
    // An imported package, which graphify names like a file.
    let package = g.file("svelte", Some(0));
    g.edge(&main, &package, "imports_from", "EXTRACTED");
    let mut made = Made::new(g.graph(), dir);
    made.git = Git {
        commit: Some("abc1234".to_owned()),
        tracked: [
            ".env",
            "README.md",
            "assets/logo.bin",
            "assets/logo.svg",
            "crates/app/Cargo.toml",
            "crates/app/src/main.rs",
            "crates/base/NOTES.md",
            "deploy/prod.env",
            "fixtures/README.md",
            "fixtures/api/repo.json",
            "gone.md",
        ]
        .map(str::to_owned)
        .to_vec(),
        changed_days: HashMap::from([("README.md".to_owned(), 4)]),
    };
    made.entry_points = vec![NodeId::new("main")];
    made
}

#[test]
fn files_git_tracks_stand_beside_those_of_the_graph() {
    let dir = tempfile::tempdir().expect("a directory");
    let atlas = two_crates(dir.path()).atlas();
    assert_whole(&atlas, "two crates");
    let paths: Vec<&str> = atlas.files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(
        paths,
        [
            "README.md",
            "crates/app/Cargo.toml",
            "crates/app/src/deep/x.rs",
            "crates/app/src/main.rs",
            "crates/base/NOTES.md",
            "crates/base/src/lib.rs",
            "fixtures/README.md",
            "fixtures/tiny/src/router.rs",
        ],
        "no picture, no binary file, no sample data, no secret and nothing that is gone"
    );
    let file = |path: &str| atlas.files.iter().find(|f| f.path == path).expect("listed");
    let readme = file("README.md");
    assert_eq!(
        (readme.category, readme.in_graph, readme.changed_days),
        (NodeCategory::Docs, false, Some(4))
    );
    assert_eq!(readme.summary.as_deref(), Some("The app that does it all."));
    assert_eq!(
        file("crates/app/src/main.rs").summary.as_deref(),
        Some("The program itself, in full.")
    );
    assert_eq!(file("crates/app/src/main.rs").changed_days, None);
    let layer = |path: &str| &atlas.layers[file(path).layer as usize];
    assert_eq!(layer("README.md").id, "rest", "nothing is near the top");
    assert_eq!(
        layer("crates/base/NOTES.md").id,
        layer("crates/base/src/lib.rs").id,
        "a page stands with the code around it"
    );
    assert_eq!(atlas.commit.as_deref(), Some("abc1234"));
    let first = atlas
        .files
        .iter()
        .flat_map(|f| &f.symbols)
        .position(|s| s.id.as_str() == "main");
    assert_eq!(atlas.entry_points, [first.expect("main") as u32]);
}

#[test]
fn a_link_that_no_manifest_allows_is_left_out() {
    let dir = tempfile::tempdir().expect("a directory");
    let atlas = two_crates(dir.path()).atlas();
    let symbols: Vec<&str> = atlas
        .files
        .iter()
        .flat_map(|f| &f.symbols)
        .map(|s| s.name.as_str())
        .collect();
    let l = &atlas.links;
    let mut named: Vec<(&str, &str)> = l
        .source
        .iter()
        .zip(&l.target)
        .map(|(a, b)| (symbols[*a as usize], symbols[*b as usize]))
        .collect();
    named.sort_unstable();
    assert_eq!(named, [("main", "base"), ("main", "deep")]);
}

#[test]
fn a_plan_names_the_layers_and_what_is_left_out() {
    let dir = tempfile::tempdir().expect("a directory");
    let mut made = two_crates(dir.path());
    let layer = |id: &str, row: u32, paths: &[&str]| LayerPlan {
        id: id.to_owned(),
        title: id.to_uppercase(),
        summary: "What it is.".to_owned(),
        row,
        paths: paths.iter().map(|p| (*p).to_owned()).collect(),
    };
    made.plan = Plan {
        layers: vec![
            layer("app", 0, &["crates/app/"]),
            layer("none", 1, &["nowhere/"]),
            layer("base", 5, &["crates/base/", "README.md"]),
        ],
        leave_out: vec!["fixtures/tiny/".to_owned()],
    };
    let atlas = made.atlas();
    assert_whole(&atlas, "planned");
    let layers: Vec<(&str, u32)> = atlas
        .layers
        .iter()
        .map(|l| (l.id.as_str(), l.row))
        .collect();
    assert_eq!(layers, [("app", 0), ("base", 1), ("rest", 2)]);
    let of = |path: &str| {
        let file = atlas.files.iter().find(|f| f.path == path).expect("listed");
        (
            atlas.layers[file.layer as usize].id.as_str(),
            atlas.groups[file.group as usize].title.as_str(),
        )
    };
    assert_eq!(of("README.md"), ("base", "Top folder"));
    assert_eq!(of("crates/base/src/lib.rs"), ("base", "crates/base"));
    assert_eq!(of("crates/app/src/deep/x.rs"), ("app", "src/deep"));
    assert_eq!(of("fixtures/README.md"), ("rest", "fixtures"));
    assert!(
        !atlas
            .files
            .iter()
            .any(|f| f.path.starts_with("fixtures/tiny/"))
    );
}

#[test]
fn names_that_say_a_file_holds_a_secret() {
    for file in [
        ".env",
        "web/.env.local",
        "prod.env",
        "keys/id_ecdsa",
        "keys/id_ecdsa.bak",
        ".npmrc",
        "config/secrets.yaml",
        "credentials.json",
        "client_secret.json",
        "client_secret_12-ab.apps.example.com.json",
        "deploy/app-secrets.yaml",
        "service_account.json",
        ".envrc",
        "infra/main.tfvars",
        "infra/prod.auto.tfvars.json",
        "infra/terraform.tfstate.1700000000.backup",
        "infra/terraform.tfstate.backup",
        "app/secrets.properties",
        "credentials.csv",
        "config/secrets",
        ".secrets",
        "deploy/credentials",
        ".env-prod",
        "web/.env_staging",
        ".env copy",
        "web/.env 2",
        "prod.env copy",
        ".npmrc copy 2",
        ".npmrc 2",
        ".pgpass - Copy (2)",
        "web/.npmrc (copy)",
        "credentials 2",
    ] {
        assert!(holds_a_secret(file), "{file}");
    }
    for ext in ["pem", "key", "p12", "jks"] {
        assert!(holds_a_secret(&format!("a/server.{ext}")), "{ext}");
    }
    for file in [
        ".env.example",
        "src/secrets.rs",
        "id_ecdsa.pub",
        "src/id_map.rs",
        "src/key.rs",
        "docs/credentials.md",
        "environment.yml",
        "keyboard.json",
        "gradle.properties",
        "data/users.csv",
        "docs/tfvars.json",
        "secretary.json",
        "src/secret_store.rs",
        ".env-example",
        ".env example",
        ".env.example copy",
        ".env.example 2",
        "chapter 2",
        ".environment",
        "bin/rotate-secrets",
        ".secrets.baseline",
    ] {
        assert!(!holds_a_secret(file), "{file}");
    }
}

#[cfg(unix)]
#[test]
fn a_file_behind_a_link_is_not_plain() {
    use std::os::unix::fs::symlink;
    let dir = tempfile::tempdir().expect("a directory");
    let root = dir.path();
    fs::create_dir(root.join("real")).expect("created");
    fs::write(root.join("real/a.md"), "text\n").expect("written");
    fs::write(root.join(".env"), "PASSWORD=1\n").expect("written");
    symlink(root.join(".env"), root.join("notes.md")).expect("linked");
    symlink(root.join("real"), root.join("other")).expect("linked");
    let roots = SourceRoots::single(root);
    assert!(is_plain_file(&roots, "real/a.md"));
    for file in ["notes.md", "other/a.md", "real", "gone.md", "../x"] {
        assert!(!is_plain_file(&roots, file), "{file}");
    }
}
