//! Test graphs in graphify's `graph.json` shape, read through the real adapter.

use cairn_graph::load::{Graph, parse_graph};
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
