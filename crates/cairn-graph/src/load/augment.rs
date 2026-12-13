//! What Cairn adds to a loaded graph: calls graphify missed, and imports
//! through a crate's name resolved to the symbol they name, in the importer's
//! own repository or, in a system, in another member.
//!
//! A loaded [`Graph`] is graphify's graph as written. These two steps change
//! it, so they are explicit: the server runs them before it builds a snapshot
//! (`cairn_server::Snapshot::build`); a test of the loader does not.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs;

use cairn_core::{Confidence, Edge, Node, NodeId, NodeKind, Relation};
use petgraph::Direction::{Incoming, Outgoing};
use petgraph::graph::{DiGraph, EdgeIndex, NodeIndex};
use petgraph::visit::EdgeRef;
use serde_json::{Map, Value};

use super::{Graph, SourceRoots};

/// The value of `_origin` in the extras of an edge Cairn added
/// ([`Graph::add_inferred_edges`]); graphify writes `ast` there.
pub const CAIRN_ORIGIN: &str = "cairn";

/// The extras key, on an import edge that [`Graph::resolve_crate_imports`]
/// moved, that names the external stub it pointed at before.
pub const RESOLVED_FROM: &str = "cairn_resolved_from";

/// The relation graphify 0.9.128 gives a Python `import a.b` (a
/// `from a import b` is [`Relation::IMPORTS_FROM`]).
const IMPORTS: &str = "imports";

/// The edge extras key in which graphify 0.9.128 records a Rust `use` path.
const USE_PATH: &str = "_rust_use_module_path";

/// The score of an edge between two repositories that rests on a declared
/// dependency: an import moved into another member whose package the
/// importer's manifest declares, and the `crate_depends_on` edge itself.
const SCORE_DECLARED: f64 = 0.8;

/// The score of an import moved into another member on its path alone: the
/// importer's manifest declares no dependency on that member's package.
const SCORE_PATH_ONLY: f64 = 0.5;

/// A manifest (`Cargo.toml`, `pyproject.toml`, `package.json`), or a script
/// read for its import specifiers, larger than this is not read.
const MAX_MANIFEST_BYTES: u64 = 1024 * 1024;

/// The tables of a manifest that declare dependencies, at the top level and
/// under each `[target.'..']`, and whether the package's own code (not only
/// its tests, examples or build script) may use them.
const DEPENDENCY_TABLES: &[(&str, bool)] = &[
    ("dependencies", true),
    ("dev-dependencies", false),
    ("build-dependencies", false),
    ("dev_dependencies", false),
    ("build_dependencies", false),
];

/// What [`Graph::resolve_crate_imports`] did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ImportResolution {
    /// Import edges moved from an external stub to the node it names, in the
    /// importer's repository or in another member of a system, plus the
    /// import edges added from a TypeScript or JavaScript file to another
    /// member's entry file (those move nothing).
    pub edges: usize,
    /// External stubs removed because no edge was left on them.
    pub stubs_removed: usize,
}

impl Graph {
    /// Adds edges Cairn inferred, such as the calls from
    /// `cairn_enrich::calls::infer`, and returns how many were added.
    ///
    /// An edge is skipped when an endpoint is not a node of the graph, or when
    /// the graph already has an edge with the same source, target and relation.
    /// An added edge is never stated stronger than [`Confidence::Inferred`],
    /// and its extras hold `_origin: "cairn"` (see [`Graph::is_cairn_edge`]).
    pub fn add_inferred_edges(&mut self, edges: impl IntoIterator<Item = Edge>) -> usize {
        let mut added = 0;
        for mut edge in edges {
            let (Some(s), Some(t)) = (self.index_of(&edge.source), self.index_of(&edge.target))
            else {
                continue;
            };
            if self
                .graph
                .edges_connecting(s, t)
                .any(|e| e.weight().relation == edge.relation)
            {
                continue;
            }
            edge.confidence = edge.confidence.min(Confidence::Inferred);
            let i = self.graph.add_edge(s, t, edge);
            let mut extra = Map::new();
            extra.insert("_origin".into(), Value::String(CAIRN_ORIGIN.into()));
            self.edge_extra.insert(i, extra);
            added += 1;
        }
        added
    }

    /// Whether Cairn added this edge ([`Graph::add_inferred_edges`]) rather
    /// than graphify writing it.
    pub fn is_cairn_edge(&self, edge: EdgeIndex) -> bool {
        self.edge_extra(edge)
            .and_then(|x| x.get("_origin"))
            .and_then(Value::as_str)
            == Some(CAIRN_ORIGIN)
    }

    /// Points imports through a crate's name at the node they name.
    ///
    /// graphify 0.9.128 resolves `use crate::app::handle_request` but not
    /// `use notes_fixture::app::handle_request`: the second points at an
    /// `external`, file-less stub named `handle_request`. An `imports_from`
    /// edge to an external node is resolved when the root of its recorded `use`
    /// path is the name of a Cargo package node in the graph (graphify's
    /// `type: "package"` node of a `Cargo.toml`, labelled with the package
    /// name; `-` reads as `_`).
    /// The rest of the path names a module file under the package's `src/`
    /// (`app` is `src/app.rs` or `src/app/mod.rs`, nothing is `src/lib.rs`)
    /// and the last segment a symbol in it, or itself a module file. When
    /// exactly one node fits, the edge is moved to it, keeps its confidence,
    /// and records the stub's id under [`RESOLVED_FROM`]. A stub with no edge
    /// left is removed. Resolution is per edge: a stub that several imports
    /// share loses only the edges that were moved.
    ///
    /// In a system each edge is resolved in the importer's own repository
    /// first, as above, when the root names one of its packages (or, when
    /// the importer's manifest renames the root, `utils = { package = ".." }`,
    /// when that package is one of its own). Otherwise the edge may cross
    /// into another member:
    ///
    /// - The importer's package manifest is read from disk through `roots`
    ///   (the graph's package node lists no dependencies). A dependency it
    ///   declares under the root's name names a package, `package = ".."`
    ///   included; a root it does not declare is taken as a package name.
    /// - Exactly one other member must have a package of that name, and the
    ///   importer's own repository none, or the stub stays.
    /// - The rest of the path resolves as above, and then through that
    ///   crate's own re-exports (graphify's `imports_from` edge from the
    ///   module file to the symbol, as for `pub use store::Store;`), to
    ///   exactly one node.
    /// - The moved edge is [`Confidence::Inferred`], scored 0.8 with a
    ///   declared dependency and 0.5 without, with a `context` that starts
    ///   with `cairn:` and names the repository it was resolved in, and
    ///   `_origin: "cairn"` in its extras besides [`RESOLVED_FROM`].
    ///
    /// Each package of a member whose manifest declares a dependency in
    /// `[dependencies]` (not only for its tests or build script) on a package
    /// that exactly one other member has, and its own repository none, gains
    /// a `crate_depends_on` edge to that package's node,
    /// [`Confidence::Inferred`] 0.8 (see [`Graph::add_inferred_edges`]).
    ///
    /// For one repository nothing is read from disk, and a second run changes
    /// nothing.
    ///
    /// In a system two more rules follow, for the imports graphify leaves on
    /// a stub or a reference node, and their edges count in the result:
    ///
    /// - Python: an import of a module of another member (stub id
    ///   `inventory_stock` for `inventory/stock.py`) is moved to that module's
    ///   file node, [`Confidence::Inferred`] 0.8 when the importer's
    ///   `pyproject.toml` declares that member's package and 0.5 when not.
    /// - TypeScript and JavaScript: an import of a package that one other
    ///   member's `package.json` names, and the importer's declares, gains an
    ///   `imports_from` edge to that member's entry file,
    ///   [`Confidence::Inferred`] 0.8; graphify's edge stays.
    pub fn resolve_crate_imports(&mut self, roots: &SourceRoots) -> ImportResolution {
        let mut result = self.resolve_rust_imports(roots);
        if self.is_system {
            let python = self.resolve_python_imports(roots);
            result.edges += python.edges;
            result.stubs_removed += python.stubs_removed;
            result.edges += self.resolve_typescript_imports(roots);
        }
        result
    }

    fn resolve_rust_imports(&mut self, roots: &SourceRoots) -> ImportResolution {
        let packages = self.package_nodes();
        if packages.is_empty() {
            return ImportResolution::default();
        }
        // The package of each name in each repository; the last of one name
        // in a repository wins.
        let mut own: HashMap<(Option<&str>, &str), &str> = HashMap::new();
        for p in &packages {
            own.insert((p.repo.as_deref(), p.name.as_str()), p.dir.as_str());
        }
        let mut by_file: HashMap<&str, Vec<NodeIndex>> = HashMap::new();
        for i in self.graph.node_indices() {
            let n = &self.graph[i];
            if !self.is_external(i)
                && let Some(f) = n.file.as_deref()
            {
                by_file.entry(f).or_default().push(i);
            }
        }
        let mut manifests = Manifests::new(roots);
        let mut moves: HashMap<EdgeIndex, Move> = HashMap::new();
        for e in self.graph.edge_references() {
            if e.weight().relation.as_str() != Relation::IMPORTS_FROM
                || !self.is_external(e.target())
            {
                continue;
            }
            let Some(path) = self.edge_extra(e.id()).and_then(|x| x.get(USE_PATH)) else {
                continue;
            };
            let segments: Vec<&str> = path
                .get("segments")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(Value::as_str).collect())
                .unwrap_or_default();
            let Some((&root, rest)) = segments.split_first() else {
                continue;
            };
            if path.get("root").and_then(Value::as_str) != Some(root) || rest.is_empty() {
                continue;
            }
            let repo = self.repo_of(&self.graph[e.source()].id);
            let importer = repo.and_then(|r| {
                self.graph[e.source()]
                    .file
                    .as_deref()
                    .and_then(|f| package_of(&packages, r, f))
            });
            // In a system a dependency the importer renames
            // (`utils = { package = "notes-core" }`) names that package, not
            // a package of the root's name in its own repository.
            let renamed = importer
                .and_then(|p| manifests.dependencies(self, p))
                .and_then(|d| d.get(root))
                .map(|d| d.package.clone())
                .filter(|p| p != root);
            if let Some(dir) = own.get(&(repo, renamed.as_deref().unwrap_or(root))) {
                if let Some(target) = self.resolve_path(dir, rest, &by_file, false) {
                    moves.insert(e.id(), Move::inside(target));
                }
                continue;
            }
            let Some(repo) = repo else {
                continue;
            };
            if let Some(m) = self.resolve_across(
                repo,
                importer,
                root,
                rest,
                &packages,
                &by_file,
                &mut manifests,
            ) {
                moves.insert(e.id(), m);
            }
        }
        let depends = if self.is_system {
            self.package_dependencies(&packages, &mut manifests)
        } else {
            Vec::new()
        };
        let result = self.apply_moves(&moves);
        self.add_inferred_edges(depends);
        result
    }

    /// Applies `moves`, removes the stubs left with no edge and counts both.
    fn apply_moves(&mut self, moves: &HashMap<EdgeIndex, Move>) -> ImportResolution {
        if moves.is_empty() {
            return ImportResolution::default();
        }
        let stubs: HashSet<NodeIndex> = moves
            .keys()
            .filter_map(|&e| self.graph.edge_endpoints(e).map(|(_, t)| t))
            .collect();
        let removed: HashSet<NodeIndex> = stubs
            .into_iter()
            .filter(|&s| {
                self.graph
                    .edges_directed(s, Incoming)
                    .chain(self.graph.edges_directed(s, Outgoing))
                    .all(|e| moves.contains_key(&e.id()))
            })
            .collect();
        let result = ImportResolution {
            edges: moves.len(),
            stubs_removed: removed.len(),
        };
        self.rebuild(moves, &removed);
        result
    }

    /// An import from `repo` whose root names no package of `repo`, resolved
    /// in another member (see [`Graph::resolve_crate_imports`]). `importer` is
    /// the package that holds the importing file.
    #[allow(clippy::too_many_arguments)]
    fn resolve_across(
        &self,
        repo: &str,
        importer: Option<&Package>,
        root: &str,
        rest: &[&str],
        packages: &[Package],
        by_file: &HashMap<&str, Vec<NodeIndex>>,
        manifests: &mut Manifests<'_>,
    ) -> Option<Move> {
        let declared = importer.and_then(|p| {
            manifests
                .dependencies(self, p)
                .and_then(|d| d.get(root))
                .map(|d| d.package.clone())
        });
        let wanted = declared.as_deref().unwrap_or(root);
        let target = only_other(packages, repo, wanted)?;
        let node = self.resolve_path(&target.dir, rest, by_file, true)?;
        let there = target.repo.as_deref()?;
        let (score, how) = if declared.is_some() {
            (SCORE_DECLARED, "through a declared dependency")
        } else {
            (
                SCORE_PATH_ONLY,
                "on its path alone, with no declared dependency",
            )
        };
        Some(Move {
            target: node,
            across: Some(Across {
                score,
                context: format!("cairn: import resolved in {there} {how}"),
            }),
        })
    }

    /// The `crate_depends_on` edges of a system: from each package of a
    /// member to the package of another member that its manifest declares a
    /// dependency on (see [`Graph::resolve_crate_imports`]).
    fn package_dependencies(
        &self,
        packages: &[Package],
        manifests: &mut Manifests<'_>,
    ) -> Vec<Edge> {
        let mut out = Vec::new();
        for p in packages {
            let Some(repo) = p.repo.as_deref() else {
                continue;
            };
            let Some(deps) = manifests.dependencies(self, p) else {
                continue;
            };
            // A dependency of the tests or the build script alone does not
            // make the package depend on another.
            let wanted: BTreeSet<&str> = deps
                .values()
                .filter(|d| d.normal)
                .map(|d| d.package.as_str())
                .collect();
            for name in wanted {
                let Some(target) = only_other(packages, repo, name) else {
                    continue;
                };
                let Some(there) = target.repo.as_deref() else {
                    continue;
                };
                let source = &self.graph[p.node];
                let file = source.file.clone();
                out.push(Edge {
                    source: source.id.clone(),
                    target: self.graph[target.node].id.clone(),
                    relation: Relation::new(Relation::CRATE_DEPENDS_ON),
                    confidence: Confidence::Inferred,
                    score: Some(SCORE_DECLARED),
                    context: Some(format!(
                        "cairn: dependency declared in {}, resolved in {there}",
                        file.as_deref().unwrap_or("Cargo.toml")
                    )),
                    file,
                    line: None,
                });
            }
        }
        out
    }

    /// Points a Python import of another member's module at that module.
    ///
    /// graphify leaves `from inventory.stock import Stock` (`imports_from`) and
    /// `import inventory.stock` (`imports`), when `inventory/stock.py` is in
    /// another repository, on an external stub whose id (`inventory_stock`) is
    /// the `local_id` of that module's file node. A module is also known by
    /// that id without a leading `src_` (`src/inventory/stock.py`) and, for a
    /// package's `__init__.py`, without the trailing `_init` (`from inventory
    /// import Stock` names `inventory/__init__.py`).
    ///
    /// Such an edge from a `.py` file is moved to the file node when exactly
    /// one `.py` file node of the system is known by the stub's id, it is in
    /// another member, the importer's own repository has none, and the
    /// importer's `pyproject.toml` declares no other distribution named like
    /// the import (`requests` for `import requests`, `inventory` for
    /// `inventory_stock`): that distribution could hold the module. It is
    /// [`Confidence::Inferred`], scored 0.8 when the `pyproject.toml` nearest
    /// the importing file declares a dependency on the package (`[project]
    /// name`, or Poetry's) of the member's `pyproject.toml`, and 0.5 when it
    /// does not. Marked and recorded as for Rust. Only in a system.
    fn resolve_python_imports(&mut self, roots: &SourceRoots) -> ImportResolution {
        if !self.is_system {
            return ImportResolution::default();
        }
        let mut by_module: HashMap<&str, Vec<NodeIndex>> = HashMap::new();
        for i in self.graph.node_indices() {
            let n = &self.graph[i];
            if self.is_external(i) || !is_file_node(n) || !n.file.as_deref().is_some_and(is_python)
            {
                continue;
            }
            let (Some(local), Some(file)) = (
                self.node_extra(&n.id)
                    .and_then(|x| x.get("local_id"))
                    .and_then(Value::as_str),
                self.file_in_repo(&n.id),
            ) else {
                continue;
            };
            for key in python_module_ids(local, file) {
                by_module.entry(key).or_default().push(i);
            }
        }
        let mut moves: HashMap<EdgeIndex, Move> = HashMap::new();
        let mut manifests: HashMap<String, Option<PythonManifest>> = HashMap::new();
        for e in self.graph.edge_references() {
            let stub = &self.graph[e.target()];
            let source = &self.graph[e.source()];
            if !matches!(
                e.weight().relation.as_str(),
                Relation::IMPORTS_FROM | IMPORTS
            ) || !self.is_external(e.target())
                || !source.file.as_deref().is_some_and(is_python)
            {
                continue;
            }
            let Some(repo) = self.repo_of(&source.id) else {
                continue;
            };
            let Some(fits) = by_module.get(stub.id.as_str()) else {
                continue;
            };
            // One module in the whole system, and not in the importer's own
            // repository (graphify links those itself).
            let [there] = fits[..] else { continue };
            let target = &self.graph[there];
            let Some(there_repo) = self.repo_of(&target.id) else {
                continue;
            };
            if there_repo == repo {
                continue;
            }
            let wanted = nearest_python(roots, &mut manifests, target.file.as_deref(), there_repo)
                .and_then(|m| m.name.clone());
            let importer = nearest_python(roots, &mut manifests, source.file.as_deref(), repo);
            // A distribution the importer declares under the import's name (or
            // the name of a package it lies in), other than the member's own,
            // could hold the module. With the member's name unknown nothing
            // tells them apart, and the move stays at 0.5.
            let shadowed = importer.zip(wanted.as_ref()).is_some_and(|(m, w)| {
                distribution_prefixes(stub.id.as_str())
                    .any(|d| m.dependencies.contains(&d) && d != *w)
            });
            if shadowed {
                continue;
            }
            let declared = wanted
                .as_ref()
                .is_some_and(|w| importer.is_some_and(|m| m.dependencies.contains(w)));
            // Python finds a top-level module of the standard library
            // (`email`) before any installed package, so such an import never
            // names another member's module. One that may be a submodule of
            // it (`os_path`, or a module `os_path.py`) moves only through a
            // declared dependency.
            match stdlib_import(stub.id.as_str()) {
                Some(Stdlib::Module) => continue,
                Some(Stdlib::Under) if !declared => continue,
                _ => {}
            }
            let (score, how) = if declared {
                (SCORE_DECLARED, "through a declared dependency")
            } else {
                (
                    SCORE_PATH_ONLY,
                    "on its path alone, with no declared dependency",
                )
            };
            moves.insert(
                e.id(),
                Move {
                    target: there,
                    across: Some(Across {
                        score,
                        context: format!("cairn: import resolved in {there_repo} {how}"),
                    }),
                },
            );
        }
        self.apply_moves(&moves)
    }

    /// Links a TypeScript or JavaScript import of another member's package to
    /// that package's entry file, and returns how many edges it added.
    ///
    /// graphify keeps `import { Circle } from "shapes-lib"` on a reference
    /// node of the importing repository, labelled with the specifier, and
    /// the edge stays. The importer gains one more `imports_from` edge, to the
    /// entry file of the other member, when the `package.json` nearest the
    /// importing file lists the specifier as a dependency, exactly one other
    /// member has a `package.json` whose `name` is the specifier, the
    /// importer's own repository has none, and the entry file is one file
    /// node. The entry file is what `main` names (as written, with `.ts`,
    /// `.tsx` or `.js` added, or a directory's `index` file; see
    /// [`entry_files`]), else, with no `main` or one the graph holds no file
    /// of (built output such as `dist/index.js`), `src/index.ts`. A `main`
    /// that climbs out of the package names nothing. The edge is
    /// [`Confidence::Inferred`] 0.8, marked as Cairn's. A specifier with a
    /// subpath is not followed: graphify gives `"shapes-lib/circle"` the same
    /// reference node, so the importing file is read and must name the
    /// package itself, in quotes. Only in a system.
    fn resolve_typescript_imports(&mut self, roots: &SourceRoots) -> usize {
        if !self.is_system {
            return 0;
        }
        let mut by_file: HashMap<&str, Vec<NodeIndex>> = HashMap::new();
        let mut found: Vec<(NodeIndex, JsManifest)> = Vec::new();
        for i in self.graph.node_indices() {
            let n = &self.graph[i];
            let Some(file) = n.file.as_deref() else {
                continue;
            };
            if self.is_external(i) || !is_file_node(n) {
                continue;
            }
            by_file.entry(file).or_default().push(i);
            if file.rsplit('/').next() == Some("package.json")
                && let Some(m) = read_manifest(roots, file).and_then(|t| JsManifest::parse(&t))
            {
                found.push((i, m));
            }
        }
        let mut by_dir: HashMap<(&str, String), &JsManifest> = HashMap::new();
        for (i, m) in &found {
            let (Some(repo), Some(file)) = (
                self.repo_of(&self.graph[*i].id),
                self.graph[*i].file.as_deref(),
            ) else {
                continue;
            };
            by_dir.insert((repo, dir_of(file).to_owned()), m);
        }
        let mut add = Vec::new();
        let mut sources: HashMap<&str, Option<String>> = HashMap::new();
        for e in self.graph.edge_references() {
            let source = &self.graph[e.source()];
            let stub = &self.graph[e.target()];
            if e.weight().relation.as_str() != Relation::IMPORTS_FROM
                || self.is_external(e.target())
                || !source.file.as_deref().is_some_and(is_script)
                || !stub
                    .file
                    .as_deref()
                    .is_some_and(|f| f.rsplit('/').next() == Some("package.json"))
                || is_file_node(stub)
            {
                continue;
            }
            let (Some(repo), Some(file)) = (self.repo_of(&source.id), source.file.as_deref())
            else {
                continue;
            };
            let name = stub.label.as_str();
            let Some(importer) =
                nearest_dir(file, repo, |d| by_dir.get(&(repo, d.to_owned())).copied())
            else {
                continue;
            };
            if !importer.dependencies.contains(name) {
                continue;
            }
            let mut owners = found
                .iter()
                .filter(|(i, m)| m.name.as_deref() == Some(name) && self.graph[*i].file.is_some());
            let (Some((owner, m)), None) = (owners.next(), owners.next()) else {
                continue;
            };
            let Some(there) = self.repo_of(&self.graph[*owner].id) else {
                continue;
            };
            if there == repo {
                continue;
            }
            let base = dir_of(self.graph[*owner].file.as_deref().unwrap_or_default());
            // The file nodes of the first name that has any.
            let fits = |names: Vec<String>| -> Vec<NodeIndex> {
                names
                    .iter()
                    .find_map(|f| by_file.get(format!("{base}{f}").as_str()))
                    .cloned()
                    .unwrap_or_default()
            };
            let mut entry = match m.main.as_deref().map(clean_relative) {
                // A `main` that climbs out of the package names nothing of it.
                Some(InPackage::Outside) => continue,
                Some(InPackage::Path(main)) => fits(entry_files(&main)),
                // No `main`, or `.`: the package's own directory.
                Some(InPackage::Root) | None => fits(entry_files("")),
            };
            if entry.is_empty() {
                // `main` is built output (`dist/index.js`) the graph does not
                // hold: the source entry by convention.
                entry = fits(vec!["src/index.ts".to_owned(), "src/index.tsx".to_owned()]);
            }
            let [entry] = entry[..] else { continue };
            // graphify points `"shapes-lib/circle"` at the same reference node
            // as `"shapes-lib"`: only a file that names the package itself
            // imports its entry file.
            let text = sources
                .entry(file)
                .or_insert_with(|| read_manifest(roots, file));
            if !text.as_deref().is_some_and(|t| names_package(t, name)) {
                continue;
            }
            add.push(Edge {
                source: source.id.clone(),
                target: self.graph[entry].id.clone(),
                relation: Relation::new(Relation::IMPORTS_FROM),
                confidence: Confidence::Inferred,
                score: Some(SCORE_DECLARED),
                context: Some(format!(
                    "cairn: import resolved in {there} through a declared dependency"
                )),
                file: e.weight().file.clone(),
                line: e.weight().line,
            });
        }
        self.add_inferred_edges(add)
    }

    fn is_external(&self, i: NodeIndex) -> bool {
        self.graph[i].kind == NodeKind::External
    }

    /// The nodes graphify writes for a Cargo package (`type: "package"`, file
    /// `Cargo.toml`, labelled with the name), in node order.
    fn package_nodes(&self) -> Vec<Package> {
        let mut out = Vec::new();
        for i in self.graph.node_indices() {
            let n = &self.graph[i];
            let Some(file) = n.file.as_deref() else {
                continue;
            };
            let (dir, base) = file.rsplit_once('/').map_or(("", file), |(d, b)| (d, b));
            let is_package = self
                .node_extra(&n.id)
                .and_then(|x| x.get("type"))
                .and_then(Value::as_str)
                == Some("package");
            if base != "Cargo.toml" || !is_package || n.label.is_empty() {
                continue;
            }
            let dir = if dir.is_empty() {
                String::new()
            } else {
                format!("{dir}/")
            };
            out.push(Package {
                node: i,
                name: n.label.replace('-', "_"),
                dir,
                repo: self.repo_of(&n.id).map(str::to_owned),
            });
        }
        out
    }

    /// The one node a crate-relative path names, if exactly one does. With
    /// `reexports`, a symbol the module file imports (a `pub use`) counts
    /// when the module defines none of the name.
    fn resolve_path(
        &self,
        dir: &str,
        rest: &[&str],
        by_file: &HashMap<&str, Vec<NodeIndex>>,
        reexports: bool,
    ) -> Option<NodeIndex> {
        let (name, module) = rest.split_last()?;
        let module_files = |m: &[&str]| -> Vec<String> {
            if m.is_empty() {
                vec![format!("{dir}src/lib.rs")]
            } else {
                let p = m.join("/");
                vec![format!("{dir}src/{p}.rs"), format!("{dir}src/{p}/mod.rs")]
            }
        };
        let in_module: Vec<NodeIndex> = module_files(module)
            .iter()
            .flat_map(|f| by_file.get(f.as_str()).into_iter().flatten().copied())
            .collect();
        let is_symbol = |i: NodeIndex| {
            let n = &self.graph[i];
            !is_file_node(n) && symbol_name(&n.label) == *name
        };
        let mut symbols: Vec<NodeIndex> = in_module
            .iter()
            .copied()
            .filter(|&i| is_symbol(i))
            .collect();
        if symbols.is_empty() && reexports {
            symbols = in_module
                .iter()
                .flat_map(|&i| self.graph.edges_directed(i, Outgoing))
                .filter(|e| e.weight().relation.as_str() == Relation::IMPORTS_FROM)
                .map(|e| e.target())
                .filter(|&t| {
                    !self.is_external(t)
                        && self.graph[t]
                            .file
                            .as_deref()
                            .is_some_and(|f| f.starts_with(dir))
                        && is_symbol(t)
                })
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect();
        }
        if let [one] = symbols[..] {
            return Some(one);
        }
        if !symbols.is_empty() {
            // A generic type has two nodes, the type `NoteService` and its
            // impl block `NoteService<S>`; a free function may share its name
            // with a method. The node labelled exactly so wins.
            let exact: Vec<NodeIndex> = symbols
                .into_iter()
                .filter(|&i| {
                    let l = self.graph[i].label.as_str();
                    l == *name || l.strip_suffix("()") == Some(name)
                })
                .collect();
            return match exact[..] {
                [one] => Some(one),
                _ => None,
            };
        }
        // `use krate::app` names the module itself: its file node.
        let files: Vec<NodeIndex> = module_files(rest)
            .iter()
            .flat_map(|f| by_file.get(f.as_str()).into_iter().flatten().copied())
            .filter(|&i| is_file_node(&self.graph[i]))
            .collect();
        match files[..] {
            [one] => Some(one),
            _ => None,
        }
    }

    /// Rebuilds the petgraph with `moves` applied (edge to its new target) and
    /// `removed` nodes left out, keeping node and edge order and extras.
    fn rebuild(&mut self, moves: &HashMap<EdgeIndex, Move>, removed: &HashSet<NodeIndex>) {
        let old = std::mem::take(&mut self.graph);
        let mut old_extra = std::mem::take(&mut self.edge_extra);
        let mut graph = DiGraph::with_capacity(old.node_count() - removed.len(), old.edge_count());
        let mut map: HashMap<NodeIndex, NodeIndex> = HashMap::with_capacity(old.node_count());
        let mut index = HashMap::with_capacity(old.node_count());
        for i in old.node_indices() {
            let n = &old[i];
            if removed.contains(&i) {
                self.node_extra.remove(&n.id);
                continue;
            }
            let j = graph.add_node(n.clone());
            map.insert(i, j);
            index.insert(n.id.clone(), j);
        }
        for e in old.edge_references() {
            let moved = moves.get(&e.id());
            let target = moved.map_or(e.target(), |m| m.target);
            let (Some(&s), Some(&t)) = (map.get(&e.source()), map.get(&target)) else {
                continue;
            };
            let mut edge = e.weight().clone();
            let mut extra = old_extra.remove(&e.id()).unwrap_or_default();
            if let Some(m) = moved {
                extra.insert(
                    RESOLVED_FROM.into(),
                    Value::String(edge.target.as_str().to_owned()),
                );
                edge.target = old[target].id.clone();
                if let Some(a) = &m.across {
                    edge.confidence = edge.confidence.min(Confidence::Inferred);
                    edge.score = Some(edge.score.map_or(a.score, |s| s.min(a.score)));
                    edge.context = Some(a.context.clone());
                    extra.insert("_origin".into(), Value::String(CAIRN_ORIGIN.into()));
                }
            }
            let k = graph.add_edge(s, t, edge);
            if !extra.is_empty() {
                self.edge_extra.insert(k, extra);
            }
        }
        self.graph = graph;
        self.index = index;
    }
}

/// Whether the node stands for its file: graphify labels a file node with the
/// file's path or a suffix of it (see [`cairn_core::labels_file`]).
fn is_file_node(n: &Node) -> bool {
    n.file
        .as_deref()
        .is_some_and(|f| cairn_core::labels_file(&n.label, f))
}

/// A graphify label as a bare name: `.save()` and `save()` are `save`,
/// `NoteService<S>` is `NoteService`.
fn symbol_name(label: &str) -> &str {
    let l = label.trim();
    let l = l.strip_prefix('.').unwrap_or(l);
    let l = l.strip_suffix("()").unwrap_or(l);
    l.split('<').next().unwrap_or(l).trim()
}

/// Where [`Graph::resolve_crate_imports`] moves an import edge.
struct Move {
    target: NodeIndex,
    /// Set when the target is in another member of a system.
    across: Option<Across>,
}

impl Move {
    fn inside(target: NodeIndex) -> Self {
        Self {
            target,
            across: None,
        }
    }
}

/// What an import edge moved into another member becomes.
struct Across {
    score: f64,
    context: String,
}

/// A Cargo package of the graph.
struct Package {
    /// graphify's `type: "package"` node.
    node: NodeIndex,
    /// The package name as code writes it: `_` for `-`.
    name: String,
    /// The directory of its `Cargo.toml`, `""` or ending in `/`.
    dir: String,
    /// Its repository, in a system.
    repo: Option<String>,
}

/// The package of `repo` that holds `file`: the one with the longest
/// directory `file` is under.
fn package_of<'p>(packages: &'p [Package], repo: &str, file: &str) -> Option<&'p Package> {
    packages
        .iter()
        .filter(|p| p.repo.as_deref() == Some(repo) && file.starts_with(p.dir.as_str()))
        .max_by_key(|p| p.dir.len())
}

/// The one package called `name` in a member other than `repo`, when `repo`
/// has none of the name and no two other packages have it.
fn only_other<'p>(packages: &'p [Package], repo: &str, name: &str) -> Option<&'p Package> {
    let mut found = None;
    for p in packages.iter().filter(|p| p.name == name) {
        match p.repo.as_deref() {
            Some(r) if r != repo => {
                if found.replace(p).is_some() {
                    return None;
                }
            }
            _ => return None,
        }
    }
    found
}

/// A Python source file.
fn is_python(file: &str) -> bool {
    file.ends_with(".py")
}

/// The ids graphify may give a stub for an import of the Python module whose
/// file node has `local_id` and lies at `file` in its repository: the
/// `local_id`, that id without a leading `src_` for a file under `src/`, and
/// for a package's `__init__.py` each of those without the trailing `_init`.
fn python_module_ids<'a>(local: &'a str, file: &str) -> Vec<&'a str> {
    let mut ids = vec![local];
    if file.starts_with("src/")
        && let Some(rest) = local.strip_prefix("src_")
    {
        ids.push(rest);
    }
    if file == "__init__.py" || file.ends_with("/__init__.py") {
        let packages: Vec<&str> = ids
            .iter()
            .filter_map(|i| i.strip_suffix("_init"))
            .filter(|p| !p.is_empty())
            .collect();
        ids.extend(packages);
    }
    ids.retain(|i| !i.is_empty());
    ids.dedup();
    ids
}

/// The top-level modules of the Python standard library, lower case as
/// graphify writes a stub id (`sys.stdlib_module_names` of Python 3.13
/// without the private ones, and the modules 3.11 to 3.13 removed).
const PYTHON_STDLIB: &[&str] = &[
    "abc",
    "aifc",
    "antigravity",
    "argparse",
    "array",
    "ast",
    "asynchat",
    "asyncio",
    "asyncore",
    "atexit",
    "audioop",
    "base64",
    "bdb",
    "binascii",
    "binhex",
    "bisect",
    "builtins",
    "bz2",
    "calendar",
    "cgi",
    "cgitb",
    "chunk",
    "cmath",
    "cmd",
    "code",
    "codecs",
    "codeop",
    "collections",
    "colorsys",
    "compileall",
    "concurrent",
    "configparser",
    "contextlib",
    "contextvars",
    "copy",
    "copyreg",
    "cprofile",
    "crypt",
    "csv",
    "ctypes",
    "curses",
    "dataclasses",
    "datetime",
    "dbm",
    "decimal",
    "difflib",
    "dis",
    "distutils",
    "doctest",
    "email",
    "encodings",
    "ensurepip",
    "enum",
    "errno",
    "faulthandler",
    "fcntl",
    "filecmp",
    "fileinput",
    "fnmatch",
    "fractions",
    "ftplib",
    "functools",
    "gc",
    "genericpath",
    "getopt",
    "getpass",
    "gettext",
    "glob",
    "graphlib",
    "grp",
    "gzip",
    "hashlib",
    "heapq",
    "hmac",
    "html",
    "http",
    "idlelib",
    "imaplib",
    "imghdr",
    "imp",
    "importlib",
    "inspect",
    "io",
    "ipaddress",
    "itertools",
    "json",
    "keyword",
    "lib2to3",
    "linecache",
    "locale",
    "logging",
    "lzma",
    "mailbox",
    "mailcap",
    "marshal",
    "math",
    "mimetypes",
    "mmap",
    "modulefinder",
    "msilib",
    "msvcrt",
    "multiprocessing",
    "netrc",
    "nis",
    "nntplib",
    "nt",
    "ntpath",
    "nturl2path",
    "numbers",
    "opcode",
    "operator",
    "optparse",
    "os",
    "ossaudiodev",
    "pathlib",
    "pdb",
    "pickle",
    "pickletools",
    "pipes",
    "pkgutil",
    "platform",
    "plistlib",
    "poplib",
    "posix",
    "posixpath",
    "pprint",
    "profile",
    "pstats",
    "pty",
    "pwd",
    "py_compile",
    "pyclbr",
    "pydoc",
    "pydoc_data",
    "pyexpat",
    "queue",
    "quopri",
    "random",
    "re",
    "readline",
    "reprlib",
    "resource",
    "rlcompleter",
    "runpy",
    "sched",
    "secrets",
    "select",
    "selectors",
    "shelve",
    "shlex",
    "shutil",
    "signal",
    "site",
    "smtpd",
    "smtplib",
    "sndhdr",
    "socket",
    "socketserver",
    "spwd",
    "sqlite3",
    "sre_compile",
    "sre_constants",
    "sre_parse",
    "ssl",
    "stat",
    "statistics",
    "string",
    "stringprep",
    "struct",
    "subprocess",
    "sunau",
    "symtable",
    "sys",
    "sysconfig",
    "syslog",
    "tabnanny",
    "tarfile",
    "telnetlib",
    "tempfile",
    "termios",
    "textwrap",
    "this",
    "threading",
    "time",
    "timeit",
    "tkinter",
    "token",
    "tokenize",
    "tomllib",
    "trace",
    "traceback",
    "tracemalloc",
    "tty",
    "turtle",
    "turtledemo",
    "types",
    "typing",
    "unicodedata",
    "unittest",
    "urllib",
    "uu",
    "uuid",
    "venv",
    "warnings",
    "wave",
    "weakref",
    "webbrowser",
    "winreg",
    "winsound",
    "wsgiref",
    "xdrlib",
    "xml",
    "xmlrpc",
    "zipapp",
    "zipfile",
    "zipimport",
    "zlib",
    "zoneinfo",
];

/// How a Python import's stub id relates to the standard library.
enum Stdlib {
    /// It is a top-level module of it: `email`.
    Module,
    /// It starts with one and `_`, so it may be a submodule: `os_path`.
    Under,
}

fn stdlib_import(stub: &str) -> Option<Stdlib> {
    if PYTHON_STDLIB.contains(&stub) {
        return Some(Stdlib::Module);
    }
    PYTHON_STDLIB
        .iter()
        .any(|m| {
            stub.strip_prefix(m)
                .is_some_and(|rest| rest.starts_with('_'))
        })
        .then_some(Stdlib::Under)
}

/// The distribution names a Python import's stub id could stand for, cut at
/// each `_`: `inventory` and `inventory-stock` for `inventory_stock`,
/// normalised.
fn distribution_prefixes(stub: &str) -> impl Iterator<Item = String> + '_ {
    stub.match_indices('_')
        .map(|(at, _)| &stub[..at])
        .chain(std::iter::once(stub))
        .filter(|p| !p.is_empty())
        .map(normalise_distribution)
}

/// A TypeScript or JavaScript source file.
fn is_script(file: &str) -> bool {
    file.rsplit_once('.').is_some_and(|(_, ext)| {
        matches!(
            ext,
            "ts" | "tsx" | "mts" | "cts" | "js" | "jsx" | "mjs" | "cjs"
        )
    })
}

/// The directory of a graph file, `""` or ending in `/`.
fn dir_of(file: &str) -> &str {
    file.rsplit_once('/').map_or("", |(d, _)| &file[..=d.len()])
}

/// Calls `find` with each directory from the one that holds `file` up to the
/// repository's own (`repo/`), nearest first, and returns the first answer.
fn nearest_dir<T>(file: &str, repo: &str, mut find: impl FnMut(&str) -> Option<T>) -> Option<T> {
    let mut dir = dir_of(file);
    loop {
        if let Some(found) = find(dir) {
            return Some(found);
        }
        let parent = dir.strip_suffix('/')?;
        if parent == repo || parent.is_empty() {
            return None;
        }
        dir = dir_of(parent);
    }
}

/// Whether a script names the package `name` itself, in quotes
/// (`from "shapes-lib"`, `require('shapes-lib')`), not only a subpath of it
/// (`"shapes-lib/circle"`).
fn names_package(text: &str, name: &str) -> bool {
    ['"', '\'', '`']
        .iter()
        .any(|q| text.contains(&format!("{q}{name}{q}")))
}

/// What a path written in a manifest (`./src/index.ts`) names, relative to
/// the manifest's directory.
#[derive(Debug, PartialEq, Eq)]
enum InPackage {
    /// The directory itself: `.`, `./`, `""`.
    Root,
    /// A path inside it, `/`-separated, with no `.` or `..` left.
    Path(String),
    /// Somewhere outside it: absolute, or climbing above it.
    Outside,
}

fn clean_relative(path: &str) -> InPackage {
    if path.starts_with('/') || path.contains('\\') {
        return InPackage::Outside;
    }
    let mut parts: Vec<&str> = Vec::new();
    for p in path.split('/') {
        match p {
            "" | "." => {}
            ".." => {
                if parts.pop().is_none() {
                    return InPackage::Outside;
                }
            }
            p => parts.push(p),
        }
    }
    if parts.is_empty() {
        InPackage::Root
    } else {
        InPackage::Path(parts.join("/"))
    }
}

/// The files a `main` of `main` (`""` for none, or the package's directory)
/// may name, in the order they are tried: itself, with `.ts`, `.tsx` or `.js`
/// added, the TypeScript source of a `.js`, `.mjs` or `.cjs` file compiled in
/// place (`index.js` from `index.ts`), then the `index` file of the directory
/// it names; with no `main`, `src/index.ts` and then an `index` file of the
/// package's directory.
fn entry_files(main: &str) -> Vec<String> {
    if main.is_empty() {
        return ["src/index.ts", "index.ts", "index.tsx", "index.js"]
            .map(str::to_owned)
            .to_vec();
    }
    let mut out = vec![main.to_owned()];
    for ext in ["ts", "tsx", "js"] {
        out.push(format!("{main}.{ext}"));
    }
    if let Some((stem, ext)) = main.rsplit_once('.')
        && matches!(ext, "js" | "mjs" | "cjs")
        && !stem.ends_with('/')
    {
        let ts = match ext {
            "mjs" => "mts",
            "cjs" => "cts",
            _ => "ts",
        };
        out.push(format!("{stem}.{ts}"));
        out.push(format!("{stem}.tsx"));
    }
    for ext in ["ts", "tsx", "js"] {
        out.push(format!("{main}/index.{ext}"));
    }
    out
}

/// What the `package.json` of a package says that Cairn uses.
struct JsManifest {
    name: Option<String>,
    main: Option<String>,
    /// Names under `dependencies`, `devDependencies`, `peerDependencies` and
    /// `optionalDependencies`.
    dependencies: HashSet<String>,
}

impl JsManifest {
    fn parse(text: &str) -> Option<Self> {
        let doc: Value = serde_json::from_str(text).ok()?;
        let text = |k: &str| doc.get(k).and_then(Value::as_str).map(str::to_owned);
        let dependencies = [
            "dependencies",
            "devDependencies",
            "peerDependencies",
            "optionalDependencies",
        ]
        .iter()
        .filter_map(|k| doc.get(k).and_then(Value::as_object))
        .flat_map(|t| t.keys().cloned())
        .collect();
        Some(Self {
            name: text("name"),
            main: text("main"),
            dependencies,
        })
    }
}

/// What the `pyproject.toml` of a project says that Cairn uses.
struct PythonManifest {
    /// `[project] name` (or Poetry's), normalised.
    name: Option<String>,
    /// The distribution names it depends on, normalised.
    dependencies: HashSet<String>,
}

/// A distribution name as PEP 503 compares it: lower case, runs of `-`, `_`
/// and `.` as one `-`.
fn normalise_distribution(name: &str) -> String {
    let mut out = String::new();
    for c in name.trim().chars().flat_map(char::to_lowercase) {
        if matches!(c, '-' | '_' | '.') {
            if !out.ends_with('-') {
                out.push('-');
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// The distribution a PEP 508 requirement (`inventory-core>=0.1; python_version
/// > "3.9"`) names.
fn requirement_name(req: &str) -> Option<String> {
    let name: String = req
        .trim()
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        .collect();
    (!name.is_empty()).then(|| normalise_distribution(&name))
}

impl PythonManifest {
    fn parse(text: &str) -> Option<Self> {
        let doc: toml::Table = text.parse().ok()?;
        let table = |t: &toml::Table, k: &str| t.get(k).and_then(toml::Value::as_table).cloned();
        let project = table(&doc, "project");
        let poetry = table(&doc, "tool").and_then(|t| table(&t, "poetry"));
        // A file of tool settings only (`[tool.ruff]`) describes no project:
        // the search goes on to the directory above.
        if project.is_none() && poetry.is_none() {
            return None;
        }
        let (project, poetry) = (project.unwrap_or_default(), poetry.unwrap_or_default());
        let name = [&project, &poetry]
            .iter()
            .find_map(|t| t.get("name").and_then(toml::Value::as_str))
            .map(normalise_distribution);
        let mut dependencies = HashSet::new();
        let mut list = |v: Option<&toml::Value>| {
            for r in v.and_then(toml::Value::as_array).into_iter().flatten() {
                dependencies.extend(r.as_str().and_then(requirement_name));
            }
        };
        list(project.get("dependencies"));
        for t in [
            project.get("optional-dependencies"),
            doc.get("dependency-groups"),
        ]
        .into_iter()
        .flatten()
        .filter_map(toml::Value::as_table)
        {
            for v in t.values() {
                list(Some(v));
            }
        }
        // Poetry: the keys of its dependency tables.
        let mut poetry_tables: Vec<toml::Table> = ["dependencies", "dev-dependencies"]
            .iter()
            .filter_map(|k| table(&poetry, k))
            .collect();
        poetry_tables.extend(table(&poetry, "group").into_iter().flat_map(|g| {
            g.values()
                .filter_map(|v| v.as_table().and_then(|g| table(g, "dependencies")))
                .collect::<Vec<_>>()
        }));
        for t in poetry_tables {
            // `python` there is the interpreter's version, no distribution.
            dependencies.extend(
                t.keys()
                    .filter(|k| k.as_str() != "python")
                    .map(|k| normalise_distribution(k)),
            );
        }
        Some(Self { name, dependencies })
    }
}

/// The `pyproject.toml` nearest `file` inside `repo` that describes a
/// project, each read once.
fn nearest_python<'m>(
    roots: &SourceRoots,
    cache: &'m mut HashMap<String, Option<PythonManifest>>,
    file: Option<&str>,
    repo: &str,
) -> Option<&'m PythonManifest> {
    let file = file?;
    let key = nearest_dir(file, repo, |d| {
        let path = format!("{d}pyproject.toml");
        if !cache.contains_key(&path) {
            let m = read_manifest(roots, &path).and_then(|t| PythonManifest::parse(&t));
            cache.insert(path.clone(), m);
        }
        cache[&path].is_some().then_some(path)
    })?;
    cache.get(&key)?.as_ref()
}

/// A package or dependency name as code writes it: `notes_core` for
/// `notes-core`.
fn crate_name(name: &str) -> String {
    name.trim().replace('-', "_")
}

/// The manifests of a system's packages, each read once.
struct Manifests<'r> {
    roots: &'r SourceRoots,
    read: HashMap<NodeId, Option<HashMap<String, Dependency>>>,
}

impl<'r> Manifests<'r> {
    fn new(roots: &'r SourceRoots) -> Self {
        Self {
            roots,
            read: HashMap::new(),
        }
    }

    /// The dependencies the manifest of `p` declares (see
    /// [`declared_dependencies`]); `None` when it cannot be read.
    fn dependencies(&mut self, g: &Graph, p: &Package) -> Option<&HashMap<String, Dependency>> {
        let node = &g.graph[p.node];
        self.read
            .entry(node.id.clone())
            .or_insert_with(|| {
                let text = read_manifest(self.roots, node.file.as_deref()?)?;
                Some(declared_dependencies(&text))
            })
            .as_ref()
    }
}

/// Reads a manifest or a source file of the graph (`cli/Cargo.toml`) under
/// the root of its repository: `None` for a file of no member, one whose
/// canonical path is outside that root, one that is not a regular file, one
/// larger than [`MAX_MANIFEST_BYTES`], and one that cannot be read.
fn read_manifest(roots: &SourceRoots, file: &str) -> Option<String> {
    let (root, rel) = roots.locate(file)?;
    let root = root.canonicalize().ok()?;
    let path = root.join(rel).canonicalize().ok()?;
    if !path.starts_with(&root) {
        return None;
    }
    let meta = fs::metadata(&path).ok()?;
    if !meta.is_file() || meta.len() > MAX_MANIFEST_BYTES {
        return None;
    }
    fs::read_to_string(path).ok()
}

/// A dependency a manifest declares.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Dependency {
    /// The package's name, `_` for `-`: its `package`, else its key.
    package: String,
    /// Declared in `[dependencies]` (or a `[target.'..']` form of it), not
    /// only for tests, examples or the build script.
    normal: bool,
}

/// The dependencies a manifest declares, in `[dependencies]`,
/// `[dev-dependencies]`, `[build-dependencies]` and their
/// `[target.'..']` forms, by the name code writes (the key, `_` for `-`).
/// A key that two tables give different packages is left out, and so is
/// every dependency of a manifest that does not parse.
fn declared_dependencies(manifest: &str) -> HashMap<String, Dependency> {
    let mut out: HashMap<String, Dependency> = HashMap::new();
    let mut clashes = HashSet::new();
    let Ok(doc) = manifest.parse::<toml::Table>() else {
        return out;
    };
    for scope in std::iter::once(&doc).chain(
        doc.get("target")
            .and_then(toml::Value::as_table)
            .into_iter()
            .flat_map(|t| t.values().filter_map(toml::Value::as_table)),
    ) {
        for &(name, normal) in DEPENDENCY_TABLES {
            let Some(t) = scope.get(name).and_then(toml::Value::as_table) else {
                continue;
            };
            for (key, spec) in t {
                let package = crate_name(
                    spec.as_table()
                        .and_then(|s| s.get("package"))
                        .and_then(toml::Value::as_str)
                        .unwrap_or(key),
                );
                let key = crate_name(key);
                match out.get_mut(&key) {
                    Some(d) if d.package != package => {
                        clashes.insert(key);
                    }
                    Some(d) => d.normal |= normal,
                    None => {
                        out.insert(key, Dependency { package, normal });
                    }
                }
            }
        }
    }
    out.retain(|k, _| !clashes.contains(k));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dep(package: &str, normal: bool) -> Dependency {
        Dependency {
            package: package.into(),
            normal,
        }
    }

    #[test]
    fn declared_dependencies_read_every_table_form() {
        let deps = declared_dependencies(
            r#"
[package]
name = "notes-cli"

[dependencies]
notes-core = { path = "../notes-core" }
ncore = { package = "notes-store", version = "1" }
serde.workspace = true

[dependencies.kv]
package = "kv-store"
path = "../kv"

[dev-dependencies]
notes-core = { path = "../notes-core" }
fixture-kit = "0.1"

[build-dependencies]
cc = "1"

[target.'cfg(unix)'.dependencies]
nix = "0.29"
"#,
        );
        assert_eq!(deps["notes_core"], dep("notes_core", true));
        assert_eq!(deps["ncore"], dep("notes_store", true));
        assert_eq!(deps["serde"], dep("serde", true));
        assert_eq!(deps["kv"], dep("kv_store", true));
        assert_eq!(deps["fixture_kit"], dep("fixture_kit", false));
        assert_eq!(deps["cc"], dep("cc", false));
        assert_eq!(deps["nix"], dep("nix", true));
        assert_eq!(deps.len(), 7);
    }

    #[test]
    fn a_name_two_tables_give_different_packages_is_left_out() {
        let deps = declared_dependencies(
            r#"
[dependencies]
notes-core = { path = "../notes-core" }

[target.'cfg(windows)'.dependencies]
notes_core = { package = "notes-core-win", path = "../win" }
"#,
        );
        assert!(deps.is_empty(), "{deps:?}");
    }

    #[test]
    fn a_manifest_that_does_not_parse_declares_nothing() {
        assert!(declared_dependencies("[dependencies\nnotes-core = 1").is_empty());
    }
}
