//! Test graphs in graphify's `graph.json` shape, read through the real adapter.

use std::path::{Path, PathBuf};

use cairn_graph::load::{Graph, SystemMember, load_system_graph, parse_graph};
use serde_json::{Value, json};

/// A `graph.json` being written by a test.
#[derive(Debug, Default, Clone)]
pub(crate) struct GraphJson {
    nodes: Vec<Value>,
    links: Vec<Value>,
}

impl GraphJson {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// A file node as graphify writes one: labelled with the file name, line 1.
    pub(crate) fn file(&mut self, path: &str, community: Option<u32>) -> String {
        let name = path.rsplit('/').next().unwrap_or(path);
        self.file_labelled(path, name, community)
    }

    /// A file node with the label graphify gives a nested file: a path
    /// suffix of it (`load/mod.rs` for `crates/cairn-graph/src/load/mod.rs`).
    pub(crate) fn file_labelled(
        &mut self,
        path: &str,
        label: &str,
        community: Option<u32>,
    ) -> String {
        let id = path.replace(['/', '.'], "_");
        self.nodes.push(json!({
            "id": id, "label": label, "file_type": "code",
            "source_file": path, "source_location": "L1", "community": community,
        }));
        id
    }

    /// A symbol node.
    pub(crate) fn sym(
        &mut self,
        id: &str,
        label: &str,
        file: &str,
        line: u32,
        community: Option<u32>,
    ) -> String {
        self.nodes.push(json!({
            "id": id, "label": label, "file_type": "code",
            "source_file": file, "source_location": format!("L{line}"), "community": community,
        }));
        id.to_owned()
    }

    /// An external name.
    pub(crate) fn external(&mut self, id: &str, label: &str) -> String {
        self.nodes.push(json!({
            "id": id, "label": label, "file_type": "code", "source_file": "", "external": true,
        }));
        id.to_owned()
    }

    pub(crate) fn edge(&mut self, source: &str, target: &str, relation: &str, confidence: &str) {
        self.links.push(json!({
            "source": source, "target": target, "relation": relation,
            "confidence": confidence, "confidence_score": 1.0, "weight": 1.0,
        }));
    }

    pub(crate) fn to_json(&self) -> Value {
        json!({
            "directed": false, "multigraph": false,
            "graph": {"schema_version": 1, "graphify_version": "0.9.128"},
            "nodes": self.nodes, "links": self.links, "hyperedges": [],
        })
    }

    pub(crate) fn graph(&self) -> Graph {
        parse_graph(self.to_json().to_string().as_bytes()).expect("a valid test graph")
    }

    /// The same graph with its nodes and edges in another order.
    pub(crate) fn shuffled(&self, seed: u64) -> Graph {
        let mut rng = Rng(seed | 1);
        let mut copy = self.clone();
        rng.shuffle(&mut copy.nodes);
        rng.shuffle(&mut copy.links);
        copy.graph()
    }
}

/// A small deterministic xorshift generator, so test graphs need no crate.
#[derive(Debug)]
pub(crate) struct Rng(pub(crate) u64);

impl Rng {
    pub(crate) fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    /// A number in `0..n`.
    pub(crate) fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }

    pub(crate) fn shuffle<T>(&mut self, v: &mut [T]) {
        for i in (1..v.len()).rev() {
            v.swap(i, self.below(i + 1));
        }
    }
}

/// A graph shaped like graphify's output for `fixtures/repos/rust-notes`:
/// file nodes with `contains` edges, a struct with `method` edges, calls and
/// imports across files, an external name, and a call cycle.
pub(crate) fn rust_notes() -> GraphJson {
    let mut g = GraphJson::new();
    let main = g.file("src/main.rs", Some(0));
    let app = g.file("src/app.rs", Some(0));
    let router = g.file("src/router.rs", Some(0));
    let handler = g.file("src/handler.rs", Some(1));
    let service = g.file("src/service.rs", Some(1));
    let store = g.file("src/store.rs", Some(2));
    let validate = g.file("src/validate.rs", Some(1));
    let lib = g.file("src/lib.rs", Some(0));
    let flow = g.file("tests/flow.rs", Some(3));

    let f_main = g.sym("main_main", "main()", "src/main.rs", 3, Some(0));
    let f_handle = g.sym(
        "app_handle_request",
        "handle_request()",
        "src/app.rs",
        5,
        Some(0),
    );
    let f_dispatch = g.sym("router_dispatch", "dispatch()", "src/router.rs", 7, Some(0));
    let f_create = g.sym(
        "handler_create_note",
        "create_note()",
        "src/handler.rs",
        4,
        Some(1),
    );
    let f_show = g.sym(
        "handler_show_note",
        "show_note()",
        "src/handler.rs",
        20,
        Some(1),
    );
    let s_service = g.sym(
        "service_noteservice",
        "NoteService",
        "src/service.rs",
        6,
        Some(1),
    );
    let m_create = g.sym(
        "service_noteservice_create",
        ".create()",
        "src/service.rs",
        12,
        Some(1),
    );
    let m_fetch = g.sym(
        "service_noteservice_fetch",
        ".fetch()",
        "src/service.rs",
        25,
        Some(1),
    );
    let t_store = g.sym("store_store", "Store", "src/store.rs", 3, Some(2));
    let s_mem = g.sym(
        "store_memorystore",
        "MemoryStore",
        "src/store.rs",
        10,
        Some(2),
    );
    let m_save = g.sym(
        "store_memorystore_save",
        ".save()",
        "src/store.rs",
        15,
        Some(2),
    );
    let m_load = g.sym(
        "store_memorystore_load",
        ".load()",
        "src/store.rs",
        22,
        Some(2),
    );
    let f_check = g.sym(
        "validate_check_title",
        "check_title()",
        "src/validate.rs",
        2,
        Some(1),
    );
    let t_rej = g.sym(
        "validate_rejects_empty",
        "rejects_empty_title()",
        "src/validate.rs",
        12,
        Some(1),
    );
    let t_flow = g.sym(
        "flow_creates_note",
        "creates_note()",
        "tests/flow.rs",
        4,
        Some(3),
    );
    let ext = g.external("std_string", "String");

    for (f, s) in [
        (&main, &f_main),
        (&app, &f_handle),
        (&router, &f_dispatch),
        (&handler, &f_create),
        (&handler, &f_show),
        (&service, &s_service),
        (&store, &t_store),
        (&store, &s_mem),
        (&validate, &f_check),
        (&validate, &t_rej),
        (&flow, &t_flow),
    ] {
        g.edge(f, s, "contains", "EXTRACTED");
    }
    for (t, m) in [
        (&s_service, &m_create),
        (&s_service, &m_fetch),
        (&s_mem, &m_save),
        (&s_mem, &m_load),
    ] {
        g.edge(t, m, "method", "EXTRACTED");
    }
    for (a, b, c) in [
        (&f_main, &f_handle, "EXTRACTED"),
        (&f_handle, &f_dispatch, "EXTRACTED"),
        (&f_dispatch, &f_create, "EXTRACTED"),
        (&f_dispatch, &f_show, "INFERRED"),
        (&f_create, &m_create, "EXTRACTED"),
        (&f_show, &m_fetch, "AMBIGUOUS"),
        (&m_create, &m_save, "INFERRED"),
        (&m_create, &f_check, "EXTRACTED"),
        (&m_fetch, &m_load, "INFERRED"),
        (&t_rej, &f_check, "EXTRACTED"),
        (&t_flow, &f_handle, "EXTRACTED"),
        // A cycle, to check nothing loops.
        (&m_save, &m_create, "AMBIGUOUS"),
    ] {
        g.edge(a, b, "calls", c);
    }
    g.edge(&s_mem, &t_store, "implements", "EXTRACTED");
    g.edge(&main, &app, "imports_from", "EXTRACTED");
    g.edge(&lib, &router, "imports_from", "EXTRACTED");
    g.edge(&m_create, &ext, "references", "INFERRED");
    g
}

/// A workspace of eight crates, about ninety files and a hundred communities,
/// most of them small, as graphify's Leiden pass gives on a real repository.
pub(crate) fn synthetic_workspace(seed: u64) -> GraphJson {
    let mut rng = Rng(seed | 1);
    let mut g = GraphJson::new();
    let crates = [
        "core", "http", "routing", "extract", "macros", "cli", "store", "testing",
    ];
    let modules = ["body", "handler", "service", "error", "util"];
    // (package index, symbol ids)
    let mut syms: Vec<(usize, String)> = Vec::new();
    let mut files: Vec<(usize, String)> = Vec::new();
    let mut community = 0u32;
    for (p, krate) in crates.iter().enumerate() {
        let mut paths = vec![format!("crates/{krate}/src/lib.rs")];
        let n_mods = 2 + rng.below(3);
        for m in &modules[..n_mods] {
            for f in 0..3 + rng.below(3) {
                paths.push(format!("crates/{krate}/src/{m}/part{f}.rs"));
            }
        }
        for path in paths {
            let file = g.file(&path, Some(community));
            files.push((p, file.clone()));
            let n = 4 + rng.below(6);
            for s in 0..n {
                // A big file is split over two communities, as Leiden does.
                let c = if s >= 8 { community + 1 } else { community };
                let id = format!("{file}_s{s}");
                let label = format!("item{s}()");
                g.sym(&id, &label, &path, 3 + 10 * s as u32, Some(c));
                g.edge(&file, &id, "contains", "EXTRACTED");
                syms.push((p, id));
            }
            community += if n > 8 { 2 } else { 1 };
        }
    }
    let confidences = ["EXTRACTED", "INFERRED", "AMBIGUOUS"];
    for i in 0..syms.len() {
        for _ in 0..1 + rng.below(3) {
            let r = rng.below(10);
            let j = if r < 6 {
                // Nearby: the same file or the next one.
                (i + 1 + rng.below(6)).min(syms.len() - 1)
            } else if r < 9 {
                // The same crate.
                let same: Vec<usize> = (0..syms.len())
                    .filter(|&k| syms[k].0 == syms[i].0)
                    .collect();
                same[rng.below(same.len())]
            } else {
                rng.below(syms.len())
            };
            if i != j {
                let c = confidences[rng.below(3)];
                g.edge(&syms[i].1, &syms[j].1, "calls", c);
            }
        }
    }
    for i in 0..files.len() {
        let j = rng.below(files.len());
        if i != j {
            g.edge(&files[i].1, &files[j].1, "imports_from", "EXTRACTED");
        }
    }
    g.external("std_vec", "Vec");
    g.edge(&syms[0].1, "std_vec", "references", "INFERRED");
    g
}

/// One crate with every file flat under `src/` and 99 communities, the shape
/// graphify gave for axum 0.8.4 (61 files, `Community 0` to `Community 98`).
pub(crate) fn synthetic_flat(seed: u64) -> GraphJson {
    let mut rng = Rng(seed | 1);
    let mut g = GraphJson::new();
    let counts: Vec<usize> = (0..61).map(|_| 3 + rng.below(20)).collect();
    let total: usize = counts.iter().sum();
    // Communities are consecutive runs of symbols, so all 99 are used and
    // most files share theirs with a neighbour.
    let community = |k: usize| Some((k * 99 / total) as u32);
    let mut syms: Vec<String> = Vec::new();
    for (f, &n) in counts.iter().enumerate() {
        let path = format!("src/file{f:02}.rs");
        let file = g.file(&path, community(syms.len()));
        for s in 0..n {
            let id = format!("{file}_s{s}");
            g.sym(
                &id,
                &format!("f{s}()"),
                &path,
                2 + 5 * s as u32,
                community(syms.len()),
            );
            g.edge(&file, &id, "contains", "EXTRACTED");
            syms.push(id);
        }
    }
    for i in 0..syms.len() {
        for _ in 0..2 {
            let j = if rng.below(4) == 0 {
                rng.below(syms.len())
            } else {
                (i + rng.below(30)).min(syms.len() - 1)
            };
            if i != j {
                g.edge(&syms[i], &syms[j], "calls", "EXTRACTED");
            }
        }
    }
    g
}

/// The merged graph of a system in the shape `graphify merge-graphs` writes:
/// each repository's nodes with ids `<repo>::<id>`, a `repo` and a
/// `local_id`, files relative to their own repository; external names keep
/// their bare id. Loaded through the real system loader.
#[derive(Debug, Clone)]
pub(crate) struct SystemJson {
    /// Each member's name and graph, in the order they are listed.
    pub(crate) repos: Vec<(String, GraphJson)>,
    /// Edges between nodes of different repositories, by merged id.
    pub(crate) links: Vec<Value>,
    /// External names, shared by every member.
    pub(crate) externals: Vec<Value>,
}

impl SystemJson {
    pub(crate) fn new(repos: Vec<(&str, GraphJson)>) -> Self {
        Self {
            repos: repos.into_iter().map(|(n, g)| (n.to_owned(), g)).collect(),
            links: Vec::new(),
            externals: Vec::new(),
        }
    }

    /// An edge between two merged ids, such as one between repositories.
    pub(crate) fn edge(&mut self, source: &str, target: &str, relation: &str, confidence: &str) {
        self.links.push(json!({
            "source": source, "target": target, "relation": relation,
            "confidence": confidence, "confidence_score": 0.85, "weight": 1.0,
        }));
    }

    /// An external name every member may point at.
    pub(crate) fn external(&mut self, id: &str, label: &str) {
        self.externals.push(json!({
            "id": id, "label": label, "file_type": "code", "source_file": "", "external": true,
        }));
    }

    pub(crate) fn to_json(&self) -> Value {
        let mut nodes = Vec::new();
        let mut links = Vec::new();
        for (name, g) in &self.repos {
            let ext: Vec<&str> = g
                .nodes
                .iter()
                .filter(|n| n["external"] == true)
                .filter_map(|n| n["id"].as_str())
                .collect();
            let merged = |id: &str| {
                if ext.contains(&id) {
                    id.to_owned()
                } else {
                    format!("{name}::{id}")
                }
            };
            for n in &g.nodes {
                let mut n = n.clone();
                if n["external"] != true {
                    let local = n["id"].as_str().unwrap_or_default().to_owned();
                    n["id"] = json!(merged(&local));
                    n["repo"] = json!(name);
                    n["local_id"] = json!(local);
                }
                nodes.push(n);
            }
            for l in &g.links {
                let mut l = l.clone();
                for end in ["source", "target"] {
                    let id = l[end].as_str().unwrap_or_default().to_owned();
                    l[end] = json!(merged(&id));
                }
                links.push(l);
            }
        }
        nodes.extend(self.externals.iter().cloned());
        links.extend(self.links.iter().cloned());
        json!({
            "directed": false, "multigraph": false,
            "graph": {"schema_version": 1, "graphify_version": "0.9.128"},
            "nodes": nodes, "links": links, "hyperedges": [],
        })
    }

    /// Writes the merged graph under `dir` and loads it, with the members
    /// listed in the order of `repos`.
    pub(crate) fn graph_in(&self, dir: &Path) -> Graph {
        load_merged(
            dir,
            &self.to_json(),
            self.repos.iter().map(|(n, _)| n.as_str()),
        )
    }

    /// The same system with its nodes, edges and members in another order.
    pub(crate) fn shuffled(&self, seed: u64) -> Self {
        let mut rng = Rng(seed | 1);
        let mut copy = self.clone();
        rng.shuffle(&mut copy.repos);
        for (_, g) in &mut copy.repos {
            rng.shuffle(&mut g.nodes);
            rng.shuffle(&mut g.links);
        }
        rng.shuffle(&mut copy.links);
        rng.shuffle(&mut copy.externals);
        copy
    }

    /// The merged graph with every node and every edge in another order,
    /// members interleaved, as one list; loaded with the members in another
    /// order too.
    pub(crate) fn interleaved_graph_in(&self, dir: &Path, seed: u64) -> Graph {
        let mut rng = Rng(seed | 1);
        let mut doc = self.to_json();
        for key in ["nodes", "links"] {
            if let Some(list) = doc[key].as_array_mut() {
                rng.shuffle(list);
            }
        }
        let mut names: Vec<&str> = self.repos.iter().map(|(n, _)| n.as_str()).collect();
        rng.shuffle(&mut names);
        load_merged(dir, &doc, names)
    }
}

/// Writes `doc` to `dir/merged-graph.json` and loads it as a system of the
/// members `names`, whose output directories under `dir` hold no manifest.
pub(crate) fn load_merged<'a>(
    dir: &Path,
    doc: &Value,
    names: impl IntoIterator<Item = &'a str>,
) -> Graph {
    let path = dir.join("merged-graph.json");
    std::fs::write(&path, doc.to_string()).expect("write the merged graph");
    let members: Vec<SystemMember> = names
        .into_iter()
        .map(|n| SystemMember {
            name: n.to_owned(),
            out_dir: dir.join("out").join(n),
        })
        .collect();
    load_system_graph(&path, &members).expect("a valid merged graph")
}

/// The directory of a fixture under `fixtures/`.
pub(crate) fn fixture(path: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures")
        .join(path)
}

/// The merged graph of `fixtures/graphs/system-notes`, members `cli` and
/// `core`, listed in the order given.
pub(crate) fn system_notes(members: &[&str]) -> Graph {
    let dir = fixture("graphs/system-notes/0.9.128");
    let members: Vec<SystemMember> = members
        .iter()
        .map(|m| SystemMember {
            name: (*m).to_owned(),
            out_dir: dir.join(m),
        })
        .collect();
    load_system_graph(&dir.join("merged-graph.json"), &members).expect("the fixture system loads")
}

/// A system of three members, two of them large workspaces, with edges
/// between them and an external name all three use.
pub(crate) fn synthetic_system(seed: u64) -> SystemJson {
    let mut system = SystemJson::new(vec![
        ("web", synthetic_workspace(seed)),
        ("api", synthetic_workspace(seed.wrapping_add(7))),
        ("notes", rust_notes()),
    ]);
    system.external("vec", "Vec");
    for (s, t, rel) in [
        (
            "web::crates_core_src_lib_rs_s0",
            "api::crates_http_src_lib_rs_s1",
            "calls",
        ),
        (
            "web::crates_cli_src_lib_rs",
            "api::crates_core_src_lib_rs",
            "imports_from",
        ),
        (
            "api::crates_store_src_lib_rs_s2",
            "notes::store_store",
            "same_type_as",
        ),
        ("notes::main_main", "web::crates_cli_src_lib_rs_s0", "calls"),
        ("notes::main_main", "vec", "references"),
        ("api::crates_core_src_lib_rs_s0", "vec", "references"),
    ] {
        system.edge(s, t, rel, "INFERRED");
    }
    system
}
