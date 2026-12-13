//! Builds one graph from several repositories learned together: each
//! repository keeps its own graph, Cairn stages a copy of each under the name
//! the developer declared, and `graphify merge-graphs` merges the copies.
//!
//! Everything this module writes lives in `<home>/.cairn/system/`, where
//! `<home>` is the directory whose `.cairn/config.toml` declares the
//! repositories:
//!
//! ```text
//! .gitignore                              `*`: the directory is derived
//! graphs/<name>/graphify-out/graph.json   a copy of the repository's graph
//! merged-graph.json                       what `graphify merge-graphs` wrote
//! inputs.json                             what merged-graph.json was made from
//! ```
//!
//! graphify tags each input with the name of the directory that holds its
//! `graphify-out/`, and that tag starts every node id (`core::src_lib`). The
//! copies sit under the declared names, so an id depends on the name and on
//! the repository's own graph, never on where the checkout is.
//!
//! The merged graph is reused when `inputs.json` matches: the same names, the
//! same hash of each staged copy and the same graphify doing the merge.
//! Anything else merges again. The directory can be deleted at any time.
//!
//! Two calls must not run at once on the same home directory; the caller
//! serialises them.

use std::ffi::OsStr;
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use cairn_core::{Error, Result};
use serde_json::{Value, json};

use super::proc::{RunError, run_capture};
use super::run::{GraphOutcome, extract, out_dir, update};
use super::{Engine, OUT_ENV, scrubbed_command, without_verbatim};
use crate::load::SUPPORTED_SCHEMA_VERSION;

/// Where the derived files live, relative to the home directory.
pub const DERIVED_DIR: &str = ".cairn/system";
/// The merged graph, inside [`DERIVED_DIR`].
pub const MERGED_GRAPH: &str = "merged-graph.json";
/// The record of what the merged graph was made from, inside [`DERIVED_DIR`].
pub const INPUTS: &str = "inputs.json";
/// The longest repository name.
pub const MAX_NAME_LEN: usize = 64;

/// graphify writes here first; renamed over [`MERGED_GRAPH`] on success.
const NEXT_MERGED: &str = "merged-graph.next.json";
const GRAPHS: &str = "graphs";
/// The directory name graphify reads a repository's tag above.
const STAGED_OUT: &str = "graphify-out";
const GRAPH_FILE: &str = "graph.json";
const GITIGNORE: &str = "*\n";
/// Changes when the shape of `inputs.json` changes, so an old record never matches.
const INPUTS_FORMAT: u64 = 1;
/// How many graphify runs go at once.
pub const PARALLEL_RUNS: usize = 4;

/// One repository: the name it is declared under and its directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Member {
    /// The declared name: the tag of its node ids and the first segment of its files.
    pub name: String,
    /// Its directory.
    pub root: PathBuf,
}

/// Repositories learned together, and the directory that holds their `.cairn/`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct System {
    /// The directory whose `.cairn/config.toml` declares the repositories.
    pub home: PathBuf,
    /// The repositories, in any order.
    pub members: Vec<Member>,
}

impl System {
    /// `<home>/.cairn/system`.
    pub fn derived_dir(&self) -> PathBuf {
        self.home.join(DERIVED_DIR)
    }

    /// `<home>/.cairn/system/merged-graph.json`.
    pub fn merged_graph(&self) -> PathBuf {
        self.derived_dir().join(MERGED_GRAPH)
    }
}

/// One repository after a merge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemberGraph {
    /// The declared name.
    pub name: String,
    /// Its directory, canonical.
    pub root: PathBuf,
    /// graphify's output directory in it, canonical: `graph.json` and
    /// `manifest.json` are here.
    pub out_dir: PathBuf,
    /// What graphify did for it in this call; `None` when it was not run.
    pub ran: Option<GraphOutcome>,
}

/// What [`merge_system`], [`refresh_member`] and [`merge_current`] leave behind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Merged {
    /// The merged graph.
    pub graph: PathBuf,
    /// Every repository, sorted by name.
    pub members: Vec<MemberGraph>,
    /// Whether `graphify merge-graphs` ran; `false` when the previous merged
    /// graph was still current.
    pub merged: bool,
}

/// Makes sure every repository's graph exists (`graphify update` when it
/// does, `graphify extract` when it does not, as [`super::ensure_graph`]),
/// stages the graphs and merges them when they changed.
///
/// Fails, before graphify runs, on fewer than two repositories, a name that
/// breaks [`is_member_name`], a repeated name, and a `GRAPHIFY_OUT` that is
/// absolute or has a `..` segment (it would make the repositories share one
/// output). When graphify cannot merge, the previous merged graph and its
/// record stay as they were. If putting a new merged graph in place fails
/// after graphify succeeded, the record is gone and the next call merges.
pub fn merge_system(engine: &Engine, system: &System, timeout: Duration) -> Result<Merged> {
    build(
        engine,
        system,
        None,
        std::env::var_os(OUT_ENV).as_deref(),
        timeout,
    )
}

/// Refreshes one repository: graphify runs for it alone, then its graph is
/// restaged and the graphs are merged when anything changed. The other
/// repositories' graphs are read as they are (restaged only if they differ
/// from their copies).
pub fn refresh_member(
    engine: &Engine,
    system: &System,
    name: &str,
    timeout: Duration,
) -> Result<Merged> {
    build(
        engine,
        system,
        Some(name),
        std::env::var_os(OUT_ENV).as_deref(),
        timeout,
    )
}

/// Stages every repository's graph as it is and merges the graphs when
/// anything changed; graphify runs for none of them. For the watcher, once
/// it has brought the changed repositories up to date itself (several at
/// once). Fails, before anything is written, when a repository has no graph
/// yet.
pub fn merge_current(engine: &Engine, system: &System, timeout: Duration) -> Result<Merged> {
    build(
        engine,
        system,
        Run::Nothing,
        std::env::var_os(OUT_ENV).as_deref(),
        timeout,
    )
}

/// Which repositories graphify runs for before the merge.
#[derive(Debug, Clone, Copy)]
enum Run<'a> {
    /// Every one.
    All,
    /// The one of this name; the others' graphs are read as they are.
    One(&'a str),
    /// No repository; every graph is read as it is.
    Nothing,
}

/// `None` runs every repository, `Some(name)` the one.
impl<'a> From<Option<&'a str>> for Run<'a> {
    fn from(only: Option<&'a str>) -> Self {
        only.map_or(Run::All, Run::One)
    }
}

impl Run<'_> {
    fn runs(self, name: &str) -> bool {
        match self {
            Run::All => true,
            Run::One(only) => only == name,
            Run::Nothing => false,
        }
    }
}

/// Whether `name` may name a repository: 1 to [`MAX_NAME_LEN`] characters of
/// `a-z`, `0-9`, `-`, `_` and `.`, starting with a letter or a digit, not
/// ending with `.`, and with no device name Windows reserves (`con`, `prn`,
/// `aux`, `nul`, `com1` to `com9`, `lpt1` to `lpt9`) as the whole name or as
/// the part before its first `.`.
///
/// The name is part of every id, the first segment of every file path and a
/// directory name on disk; lower case only, so two names never differ by case
/// alone.
pub fn is_member_name(name: &str) -> bool {
    let bytes = name.as_bytes();
    let allowed = |b: &u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b"-_.".contains(b);
    let starts_well = bytes
        .first()
        .is_some_and(|b| b.is_ascii_lowercase() || b.is_ascii_digit());
    starts_well
        && bytes.len() <= MAX_NAME_LEN
        && bytes.last() != Some(&b'.')
        && bytes.iter().all(allowed)
        && !is_reserved_device(name.split('.').next().unwrap_or(name))
}

fn is_reserved_device(stem: &str) -> bool {
    match stem {
        "con" | "prn" | "aux" | "nul" => true,
        _ => ["com", "lpt"].iter().any(|prefix| {
            stem.strip_prefix(prefix)
                .is_some_and(|n| n.len() == 1 && (b'1'..=b'9').contains(&n.as_bytes()[0]))
        }),
    }
}

fn build<'a>(
    engine: &Engine,
    system: &System,
    run: impl Into<Run<'a>>,
    out_env: Option<&OsStr>,
    timeout: Duration,
) -> Result<Merged> {
    let run = run.into();
    let members = checked_members(system)?;
    if let Run::One(name) = run
        && !members.iter().any(|m| m.name == name)
    {
        // Not shown: the caller's text may be anything.
        return Err(Error::NotFound(
            "the repository to refresh is not declared".into(),
        ));
    }
    let (home, roots) = checked_dirs(system, &members, out_env)?;
    // A refresh reads the others' graphs as they are: they must exist
    // before graphify runs for the one.
    if !matches!(run, Run::All) {
        for (m, root) in members.iter().zip(&roots) {
            if !run.runs(&m.name) && !out_dir(root, out_env).join(GRAPH_FILE).is_file() {
                return Err(Error::Internal(format!(
                    "repository `{}`: it has no graph yet; build every repository first",
                    m.name
                )));
            }
        }
    }
    let ran = run_graphify(engine, &members, &roots, run, out_env, timeout)?;
    let out_dirs: Vec<PathBuf> = checked_out_dirs(&members, &roots, out_env, true)?
        .into_iter()
        .flatten()
        .collect();

    // Checked as canonical above; the paths Cairn writes under, shows and
    // hands graphify as a working directory drop the `\\?\` prefix Windows
    // adds (extract and update strip the member roots themselves).
    let home = without_verbatim(home);
    let derived = home.join(DERIVED_DIR);
    std::fs::create_dir_all(&derived).map_err(|e| write_error(DERIVED_DIR, &e))?;
    write_if_changed(&derived.join(".gitignore"), GITIGNORE.as_bytes())?;
    // One graph in memory at a time: read, check, stage, hash.
    let mut repos = Vec::with_capacity(members.len());
    for (m, out) in members.iter().zip(&out_dirs) {
        let bytes = std::fs::read(out.join(GRAPH_FILE)).map_err(|e| {
            Error::Internal(format!(
                "repository `{}`: cannot read its graph.json: {e}",
                m.name
            ))
        })?;
        let (version, empty) = graph_header(&bytes).map_err(|e| in_repo(&m.name, e))?;
        if empty && holds_source(&m.root) {
            return Err(Error::InvalidGraph(format!(
                "repository `{}`: its graph has no nodes, but the repository holds source \
                 files. graphify can leave an empty graph, for example after an update run \
                 by hand. Delete the repository's graphify output directory and run again, \
                 or take the repository out of the system",
                m.name
            )));
        }
        let dir = derived.join(GRAPHS).join(&m.name).join(STAGED_OUT);
        std::fs::create_dir_all(&dir).map_err(|e| write_error(&staged_rel(&m.name), &e))?;
        write_if_changed(&dir.join(GRAPH_FILE), &bytes)?;
        repos.push(json!({
            "name": m.name,
            "hash": content_hash(&bytes),
            "graphify_version": version,
        }));
    }
    remove_stale(&derived.join(GRAPHS), &members);

    let expected = inputs_record(&engine.version.to_string(), repos);
    let merged_path = derived.join(MERGED_GRAPH);
    let current =
        merged_path.is_file() && read_json(&derived.join(INPUTS)).as_ref() == Some(&expected);
    if !current {
        run_merge(engine, &derived, &members, timeout)?;
        commit(&derived, &expected)?;
    }

    Ok(Merged {
        graph: merged_path,
        members: members
            .into_iter()
            .zip(roots)
            .zip(out_dirs)
            .zip(ran)
            .map(|(((m, root), out_dir), ran)| MemberGraph {
                name: m.name,
                root: without_verbatim(root),
                out_dir: without_verbatim(out_dir),
                ran,
            })
            .collect(),
        merged: !current,
    })
}

/// The canonical home and member roots (in the order of `members`), after
/// every check made before graphify may write: a `GRAPHIFY_OUT` that leads
/// out of the members, members that share, nest or hold the home's
/// `.cairn/`, and an output directory that leads out of its member.
fn checked_dirs(
    system: &System,
    members: &[Member],
    out_env: Option<&OsStr>,
) -> Result<(PathBuf, Vec<PathBuf>)> {
    check_out_env(out_env)?;
    let home = system.home.canonicalize().map_err(|e| {
        Error::Internal(format!(
            "cannot resolve the directory that holds .cairn/: {e}"
        ))
    })?;
    let roots = members
        .iter()
        .map(|m| {
            m.root.canonicalize().map_err(|e| {
                Error::Internal(format!(
                    "repository `{}`: cannot resolve its directory: {e}",
                    m.name
                ))
            })
        })
        .collect::<Result<Vec<_>>>()?;

    check_roots(members, &roots, &home)?;
    // Before graphify writes through a link, and again for what it created.
    checked_out_dirs(members, &roots, out_env, false)?;
    Ok((home, roots))
}

/// Makes the checks [`merge_system`] and [`refresh_member`] make before
/// graphify writes in any repository (names, directories, output
/// directories), and runs nothing. For a caller that runs graphify itself
/// before [`merge_current`].
pub fn check_system(system: &System) -> Result<()> {
    let members = checked_members(system)?;
    checked_dirs(system, &members, std::env::var_os(OUT_ENV).as_deref()).map(|_| ())
}

/// What `inputs.json` holds for the merge of `repos` by graphify `version`.
fn inputs_record(version: &str, repos: Vec<Value>) -> Value {
    json!({
        "format": INPUTS_FORMAT,
        "graphify_version": version,
        "repos": repos,
    })
}

/// Where the merged graph of a system stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MergeState {
    /// There is no merged graph.
    Missing,
    /// It exists but its record differs from what a merge would write now:
    /// other repositories, another record format, a changed graph, or another
    /// graphify. [`merge_system`] merges again.
    Outdated,
    /// [`merge_system`] would reuse it.
    Current,
    /// The record matches in everything but the graphify that merged, and no
    /// graphify version was given to compare with.
    Unknown,
}

/// Whether the merged graph of `system` is current, judged as
/// [`merge_system`] judges it. `graphify_version` is the version of the
/// graphify that would merge; `None` when none is usable.
///
/// Reads only: nothing is written and graphify is not run. Each member's graph
/// is read from its output directory (`GRAPHIFY_OUT` as in [`merge_system`]);
/// a graph that is missing or has an unsupported schema makes the merge
/// [`MergeState::Outdated`], since merging would fail or change it.
pub fn merge_state(system: &System, graphify_version: Option<&str>) -> MergeState {
    let derived = system.derived_dir();
    if !derived.join(MERGED_GRAPH).is_file() {
        return MergeState::Missing;
    }
    let Some(record) = read_json(&derived.join(INPUTS)) else {
        return MergeState::Outdated;
    };
    let out_env = std::env::var_os(OUT_ENV);
    // What the merge refuses before it looks at the record is never current.
    let Ok(members) = checked_members(system) else {
        return MergeState::Outdated;
    };
    if check_out_env(out_env.as_deref()).is_err() {
        return MergeState::Outdated;
    }
    let mut repos = Vec::with_capacity(members.len());
    for m in &members {
        let graph = out_dir(&m.root, out_env.as_deref()).join(GRAPH_FILE);
        let Ok(bytes) = std::fs::read(graph) else {
            return MergeState::Outdated;
        };
        let Ok((version, _)) = graph_header(&bytes) else {
            return MergeState::Outdated;
        };
        repos.push(json!({
            "name": m.name,
            "hash": content_hash(&bytes),
            "graphify_version": version,
        }));
    }
    // Without a graphify version, compare as if the record's own were meant.
    let recorded = record["graphify_version"].as_str();
    match graphify_version.or(recorded) {
        Some(v) if record == inputs_record(v, repos) => {
            if graphify_version.is_some() {
                MergeState::Current
            } else {
                MergeState::Unknown
            }
        }
        _ => MergeState::Outdated,
    }
}

/// The members sorted by name, after the checks on names and count.
fn checked_members(system: &System) -> Result<Vec<Member>> {
    if system.members.len() < 2 {
        return Err(Error::Internal(format!(
            "{} repositories declared; merging needs at least two",
            system.members.len()
        )));
    }
    let mut members = system.members.clone();
    members.sort_by(|a, b| a.name.cmp(&b.name));
    for (i, m) in members.iter().enumerate() {
        // The name is not shown: a name that breaks the rule may be any text.
        if !is_member_name(&m.name) {
            return Err(Error::Internal(
                "a repository name breaks the naming rule".into(),
            ));
        }
        if i > 0 && members[i - 1].name == m.name {
            return Err(Error::Internal(format!(
                "repository name `{}` is declared twice",
                m.name
            )));
        }
    }
    Ok(members)
}

/// Refuses a `GRAPHIFY_OUT` that would lead every repository to one output.
fn check_out_env(out_env: Option<&OsStr>) -> Result<()> {
    let Some(out) = out_env.filter(|o| !o.is_empty()) else {
        return Ok(());
    };
    let out = Path::new(out);
    let escapes = out.has_root()
        || out
            .components()
            .any(|c| matches!(c, Component::ParentDir | Component::Prefix(_)));
    if escapes {
        return Err(Error::Internal(format!(
            "{OUT_ENV} must be a relative path with no `..` when several repositories are \
             merged, so that each repository keeps its own graph"
        )));
    }
    Ok(())
}

/// Runs graphify for the members `run` names, a few at a time. The
/// result is in member order; `None` where graphify was not run. The first
/// failure in member order is returned.
fn run_graphify(
    engine: &Engine,
    members: &[Member],
    roots: &[PathBuf],
    run: Run<'_>,
    out_env: Option<&OsStr>,
    timeout: Duration,
) -> Result<Vec<Option<GraphOutcome>>> {
    let todo: Vec<usize> = (0..members.len())
        .filter(|&i| run.runs(&members[i].name))
        .collect();
    let results: Mutex<Vec<Option<Result<GraphOutcome>>>> =
        Mutex::new((0..members.len()).map(|_| None).collect());
    let next = AtomicUsize::new(0);
    // After a failure no new run starts; the error is known.
    let failed = AtomicBool::new(false);
    std::thread::scope(|scope| {
        let workers: Vec<_> = (0..PARALLEL_RUNS.min(todo.len()))
            .map(|_| {
                scope.spawn(|| {
                    while !failed.load(Ordering::Relaxed) {
                        let Some(&i) = todo.get(next.fetch_add(1, Ordering::Relaxed)) else {
                            break;
                        };
                        let result = ensure_member(engine, &roots[i], out_env, timeout)
                            .map_err(|e| in_repo(&members[i].name, e));
                        if result.is_err() {
                            failed.store(true, Ordering::Relaxed);
                        }
                        results.lock().unwrap_or_else(|p| p.into_inner())[i] = Some(result);
                    }
                })
            })
            .collect();
        // Joined here, so a panic is not re-raised: its member's slot stays
        // empty and is reported below.
        for worker in workers {
            let _ = worker.join();
        }
    });
    let results = results.into_inner().unwrap_or_else(|p| p.into_inner());
    // Indices are handed out in order, so a member skipped after a failure
    // comes after the failed one and the error is returned first.
    let mut outcomes = Vec::with_capacity(results.len());
    for (i, result) in results.into_iter().enumerate() {
        outcomes.push(match result {
            Some(r) => Some(r?),
            None if todo.contains(&i) => {
                return Err(Error::Internal(format!(
                    "repository `{}`: the graphify run stopped unexpectedly",
                    members[i].name
                )));
            }
            None => None,
        });
    }
    Ok(outcomes)
}

/// The rule of [`super::ensure_graph`], with the output directory passed in.
fn ensure_member(
    engine: &Engine,
    root: &Path,
    out_env: Option<&OsStr>,
    timeout: Duration,
) -> Result<GraphOutcome> {
    let graph = out_dir(root, out_env).join(GRAPH_FILE);
    let outcome = if graph.is_file() {
        update(engine, root, timeout)?;
        GraphOutcome::Updated
    } else {
        extract(engine, root, timeout)?;
        GraphOutcome::Extracted
    };
    if !graph.is_file() {
        return Err(Error::Internal(
            "graphify finished but wrote no graph.json".into(),
        ));
    }
    Ok(outcome)
}

/// Refuses two members whose directories are the same or nested (graphify
/// would run twice on one tree, and a file would belong to two
/// repositories), and a member that holds `home` or lies in its `.cairn/`.
fn check_roots(members: &[Member], roots: &[PathBuf], home: &Path) -> Result<()> {
    // Canonical too, in case `.cairn` is a link.
    let cairn = home.join(".cairn");
    let cairn = cairn.canonicalize().unwrap_or(cairn);
    for (i, root) in roots.iter().enumerate() {
        // `.cairn/` is Cairn's: stale copies are deleted there.
        if home.starts_with(root) || root.starts_with(&cairn) || cairn.starts_with(root) {
            return Err(Error::Internal(format!(
                "repository `{}`: its directory holds the .cairn/ that declares it, \
                 or lies inside that .cairn/",
                members[i].name
            )));
        }
        for (j, other) in roots[..i].iter().enumerate() {
            if root.starts_with(other) || other.starts_with(root) {
                return Err(Error::Internal(format!(
                    "repositories `{}` and `{}` share a directory or one lies inside the other",
                    members[j].name, members[i].name
                )));
            }
        }
    }
    Ok(())
}

/// Each member's output directory, canonical, checked to lie inside the
/// member and to be its own (a link could lead it elsewhere). With
/// `must_exist` false, a directory not created yet is skipped (`None`), so
/// the check can run before graphify writes anything.
fn checked_out_dirs(
    members: &[Member],
    roots: &[PathBuf],
    out_env: Option<&OsStr>,
    must_exist: bool,
) -> Result<Vec<Option<PathBuf>>> {
    let mut seen: Vec<(PathBuf, &str)> = Vec::new();
    let mut dirs = Vec::with_capacity(members.len());
    for (m, root) in members.iter().zip(roots) {
        let wanted = out_dir(root, out_env);
        let out = match wanted.canonicalize() {
            Ok(out) => out,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound && !must_exist => {
                // graphify would create it under its deepest existing
                // ancestor, which must not lead out through a link.
                let base = wanted
                    .ancestors()
                    .skip(1)
                    .find_map(|a| a.canonicalize().ok());
                if !base.is_some_and(|b| b.starts_with(root)) {
                    return Err(leads_outside(&m.name));
                }
                dirs.push(None);
                continue;
            }
            Err(e) => {
                return Err(Error::Internal(format!(
                    "repository `{}`: cannot open its graphify output directory ({e}); \
                     build it first",
                    m.name
                )));
            }
        };
        if !out.starts_with(root) {
            return Err(leads_outside(&m.name));
        }
        if let Some((_, other)) = seen.iter().find(|(o, _)| *o == out) {
            return Err(Error::Internal(format!(
                "repositories `{other}` and `{}` share one graphify output directory",
                m.name
            )));
        }
        seen.push((out.clone(), &m.name));
        dirs.push(Some(out));
    }
    Ok(dirs)
}

fn leads_outside(name: &str) -> Error {
    Error::Internal(format!(
        "repository `{name}`: its graphify output directory leads outside it"
    ))
}

/// Checks `graph.schema_version` and returns `graph.graphify_version`
/// (`null` when the file does not say) and whether `nodes` is an empty list.
fn graph_header(bytes: &[u8]) -> Result<(Value, bool)> {
    let doc: Value = serde_json::from_slice(bytes)
        .map_err(|e| Error::InvalidGraph(format!("graph.json is not valid JSON: {e}")))?;
    let header = doc.get("graph");
    let found = header.and_then(|g| g.get("schema_version"));
    if found.and_then(Value::as_u64) != Some(SUPPORTED_SCHEMA_VERSION) {
        return Err(Error::GraphSchemaUnsupported {
            found: found.map_or_else(|| "missing".into(), Value::to_string),
            supported: SUPPORTED_SCHEMA_VERSION.to_string(),
        });
    }
    let empty = doc
        .get("nodes")
        .and_then(Value::as_array)
        .is_some_and(Vec::is_empty);
    Ok((
        header
            .and_then(|g| g.get("graphify_version"))
            .cloned()
            .unwrap_or(Value::Null),
        empty,
    ))
}

/// Extensions of the files graphify builds nodes from without a model.
const SOURCE_EXTENSIONS: &[&str] = &[
    "rs", "py", "ts", "tsx", "js", "jsx", "mjs", "go", "java", "kt", "c", "h", "cc", "cpp", "hpp",
    "cs", "rb", "php", "swift", "scala", "lua", "ex", "exs", "dart", "zig",
];

/// Whether the repository holds a file graphify reads, so that a graph with no
/// nodes is a fault and not a repository of prose. Hidden directories are not
/// searched. Stops at the first one.
fn holds_source(root: &Path) -> bool {
    const SKIP: &[&str] = &[
        ".git",
        ".cairn",
        "node_modules",
        "target",
        "graphify-out",
        ".venv",
        "venv",
        "vendor",
        "dist",
        "build",
        "__pycache__",
    ];
    let mut dirs = vec![root.to_path_buf()];
    while let Some(dir) = dirs.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for e in entries.flatten() {
            let path = e.path();
            let Ok(kind) = e.file_type() else { continue };
            if kind.is_dir() {
                let name = e.file_name();
                let hidden = name.as_encoded_bytes().first() == Some(&b'.');
                if !hidden && !SKIP.iter().any(|s| name == *s) {
                    dirs.push(path);
                }
            } else if path
                .extension()
                .and_then(|x| x.to_str())
                .is_some_and(|x| SOURCE_EXTENSIONS.contains(&x.to_ascii_lowercase().as_str()))
            {
                return true;
            }
        }
    }
    false
}

/// Names the repository in an error, keeping the error's kind.
fn in_repo(name: &str, e: Error) -> Error {
    match e {
        Error::Internal(m) => Error::Internal(format!("repository `{name}`: {m}")),
        Error::InvalidGraph(m) => Error::InvalidGraph(format!("repository `{name}`: {m}")),
        Error::GraphSchemaUnsupported { found, supported } => Error::GraphSchemaUnsupported {
            found: format!("{found} (repository `{name}`)"),
            supported,
        },
        other => other,
    }
}

/// Runs `graphify merge-graphs` on the staged copies, sorted by name, in the
/// derived directory, writing [`NEXT_MERGED`]. Only relative paths are
/// passed, so no directory path reaches graphify's messages.
fn run_merge(engine: &Engine, derived: &Path, members: &[Member], timeout: Duration) -> Result<()> {
    let next = derived.join(NEXT_MERGED);
    remove_if_present(&next)?;
    let mut cmd = scrubbed_command(&engine.bin);
    cmd.arg("merge-graphs");
    for m in members {
        cmd.arg(
            Path::new(GRAPHS)
                .join(&m.name)
                .join(STAGED_OUT)
                .join(GRAPH_FILE),
        );
    }
    // `--out` is given, so graphify's own output directory plays no part.
    cmd.arg("--out")
        .arg(NEXT_MERGED)
        .current_dir(derived)
        .env_remove(OUT_ENV);
    let out = run_capture(cmd, timeout).map_err(|e| {
        // A killed run may have left half a file.
        let _ = std::fs::remove_file(&next);
        match e {
            RunError::NotFound => Error::EngineMissing,
            RunError::PermissionDenied => Error::Internal(format!(
                "permission denied running {}",
                engine.bin.display()
            )),
            RunError::TimedOut => Error::Internal(format!(
                "graphify merge-graphs timed out after {}s",
                timeout.as_secs()
            )),
            RunError::Io(e) => Error::Internal(format!("could not run graphify merge-graphs: {e}")),
        }
    })?;
    if !out.status.success() {
        let _ = std::fs::remove_file(&next);
        let said = if out.stderr.trim().is_empty() {
            out.stdout.trim()
        } else {
            out.stderr.trim()
        };
        return Err(Error::Internal(format!(
            "graphify merge-graphs failed with {}: {said}",
            out.status
        )));
    }
    if !next.is_file() {
        return Err(Error::Internal(
            "graphify merge-graphs finished but wrote no merged graph".into(),
        ));
    }
    Ok(())
}

/// Puts the new merged graph in place, then its record. The old record goes
/// first: if this stops half way, no record can vouch for a graph it does not
/// describe, and the next call merges again.
fn commit(derived: &Path, inputs: &Value) -> Result<()> {
    remove_if_present(&derived.join(INPUTS))?;
    std::fs::rename(derived.join(NEXT_MERGED), derived.join(MERGED_GRAPH))
        .map_err(|e| write_error(&format!("{DERIVED_DIR}/{MERGED_GRAPH}"), &e))?;
    let text = serde_json::to_vec_pretty(inputs)
        .map_err(|e| Error::Internal(format!("cannot write {INPUTS}: {e}")))?;
    write_atomic(&derived.join(INPUTS), &text)
}

/// Removes staged directories of names no longer declared. Best effort: a
/// leftover copy is never read.
fn remove_stale(graphs: &Path, members: &[Member]) {
    let Ok(entries) = std::fs::read_dir(graphs) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        if members.iter().any(|m| OsStr::new(&m.name) == name) {
            continue;
        }
        let path = entry.path();
        let _ = match entry.file_type() {
            Ok(t) if t.is_dir() => std::fs::remove_dir_all(&path),
            _ => std::fs::remove_file(&path),
        };
    }
}

fn read_json(path: &Path) -> Option<Value> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

fn write_if_changed(path: &Path, bytes: &[u8]) -> Result<()> {
    if std::fs::read(path).is_ok_and(|old| old == bytes) {
        return Ok(());
    }
    write_atomic(path, bytes)
}

/// Writes through a temporary file in the same directory and a rename, so a
/// reader never sees half a file.
fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    let shown = shown(path);
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    std::fs::write(&tmp, bytes)
        .and_then(|()| std::fs::rename(&tmp, path))
        .map_err(|e| {
            let _ = std::fs::remove_file(&tmp);
            write_error(&shown, &e)
        })
}

fn remove_if_present(path: &Path) -> Result<()> {
    match std::fs::remove_file(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(write_error(&shown(path), &e)),
        _ => Ok(()),
    }
}

/// A file under the derived directory as the user sees it, with no machine path.
fn shown(path: &Path) -> String {
    let parts: Vec<_> = path
        .components()
        .rev()
        .take_while(|c| c.as_os_str() != OsStr::new(".cairn"))
        .collect();
    let rel: PathBuf = parts.into_iter().rev().collect();
    format!(".cairn/{}", rel.display())
}

fn staged_rel(name: &str) -> String {
    format!("{DERIVED_DIR}/{GRAPHS}/{name}/{STAGED_OUT}")
}

fn write_error(what: &str, e: &std::io::Error) -> Error {
    Error::Internal(format!("cannot write {what}: {e}"))
}

/// The hash recorded for a staged graph. 128-bit FNV-1a: it tells a changed
/// graph from an unchanged one; it is not a defence against someone who can
/// write the graph. The prefix names the algorithm, so changing it later
/// only causes one more merge.
fn content_hash(bytes: &[u8]) -> String {
    const OFFSET: u128 = 0x6c62_272e_07bb_0142_62b8_2175_6295_c58d;
    const PRIME: u128 = 0x0000_0000_0100_0000_0000_0000_0000_013b;
    let hash = bytes
        .iter()
        .fold(OFFSET, |h, &b| (h ^ u128::from(b)).wrapping_mul(PRIME));
    format!("fnv1a128:{hash:032x}")
}

// These run on Windows too, with the fake graphify of `testutil`; the two
// that plant a directory link need the privilege to create one there.
#[cfg(all(test, any(unix, windows)))]
mod tests {
    use super::super::{DEFAULT_TIMEOUT, Version, detect_at, testutil::fake_graphify};
    use super::*;
    use std::collections::HashSet;

    /// A fake graphify that logs every command but `--version` to `log`.
    /// `extract` writes a small graph; `update` changes nothing; `merge-graphs`
    /// fails when `FAIL_MERGE` exists in its working directory.
    fn script(log: &Path) -> String {
        format!(
            r#"log='{}'
d=$(printf '%s' "$2" | tr '\\' /)
case "$1" in
  --version) echo "graphify 0.9.128" ;;
  extract) echo "extract $d $3" >> "$log"; mkdir -p "$d/graphify-out"
    printf '{{"graph":{{"schema_version":1,"graphify_version":"0.9.128"}},"nodes":[{{"id":"%s"}}],"links":[]}}' "$(basename "$d")" > "$d/graphify-out/graph.json" ;;
  update) echo "update $d" >> "$log" ;;
  merge-graphs) shift; echo "merge-graphs $*" >> "$log"
    if [ -e FAIL_MERGE ]; then echo "merge broke" >&2; exit 2; fi
    out=""; prev=""; for a in "$@"; do [ "$prev" = --out ] && out="$a"; prev="$a"; done
    printf '{{"graph":{{"schema_version":1}},"inputs":"%s"}}' "$*" > "$out" ;;
  *) echo "unexpected $*" >> "$log"; exit 9 ;;
esac"#,
            log.display()
        )
    }

    struct Fx {
        _tmp: tempfile::TempDir,
        engine: Engine,
        log: PathBuf,
        system: System,
    }

    impl Fx {
        /// Members `(name, directory)`, under `<tmp>/repos/`; home is `<tmp>/home`.
        fn new(members: &[(&str, &str)]) -> Fx {
            let tmp = tempfile::tempdir().unwrap();
            let bin = tmp.path().join("bin");
            std::fs::create_dir(&bin).unwrap();
            let log = tmp.path().join("log.txt");
            let engine = detect_at(&fake_graphify(&bin, &script(&log))).unwrap();
            let home = tmp.path().join("home");
            std::fs::create_dir(&home).unwrap();
            let members = members
                .iter()
                .map(|(name, dir)| {
                    let root = tmp.path().join("repos").join(dir);
                    std::fs::create_dir_all(&root).unwrap();
                    Member {
                        name: (*name).into(),
                        root,
                    }
                })
                .collect();
            Fx {
                _tmp: tmp,
                engine,
                log,
                system: System { home, members },
            }
        }

        fn run(&self) -> Result<Merged> {
            build(&self.engine, &self.system, None, None, DEFAULT_TIMEOUT)
        }

        fn refresh(&self, name: &str) -> Result<Merged> {
            build(
                &self.engine,
                &self.system,
                Some(name),
                None,
                DEFAULT_TIMEOUT,
            )
        }

        fn merge_current(&self) -> Result<Merged> {
            build(
                &self.engine,
                &self.system,
                Run::Nothing,
                None,
                DEFAULT_TIMEOUT,
            )
        }

        /// The logged commands since the last call, with the temp dir shortened to `$T`.
        fn take_log(&self) -> Vec<String> {
            let text = std::fs::read_to_string(&self.log).unwrap_or_default();
            let _ = std::fs::remove_file(&self.log);
            let tmp = without_verbatim(self._tmp.path().canonicalize().unwrap());
            // Forward slashes on every platform.
            let tmp = tmp.to_str().unwrap().replace('\\', "/");
            text.lines()
                .map(|l| l.replace('\\', "/").replace(&tmp, "$T"))
                .collect()
        }

        fn member(&self, name: &str) -> &Member {
            self.system.members.iter().find(|m| m.name == name).unwrap()
        }

        fn derived(&self, rel: &str) -> PathBuf {
            self.system.derived_dir().join(rel)
        }

        fn staged(&self, name: &str) -> PathBuf {
            self.derived(&format!("graphs/{name}/graphify-out/graph.json"))
        }

        fn set_graph(&self, name: &str, text: &str) {
            let out = self.member(name).root.join("graphify-out");
            std::fs::create_dir_all(&out).unwrap();
            std::fs::write(out.join("graph.json"), text).unwrap();
        }
    }

    fn graph(note: &str) -> String {
        format!(
            r#"{{"graph":{{"schema_version":1,"graphify_version":"0.9.128"}},"nodes":[{{"id":"{note}"}}],"links":[]}}"#
        )
    }

    /// A symbolic link at `link` to the directory `target`.
    fn link_dir(target: &Path, link: &Path) {
        #[cfg(unix)]
        std::os::unix::fs::symlink(target, link).unwrap();
        #[cfg(windows)]
        std::os::windows::fs::symlink_dir(target, link).unwrap();
    }

    fn read(path: &Path) -> Vec<u8> {
        std::fs::read(path).unwrap()
    }

    const MERGE_ARGS: &str = "merge-graphs graphs/alpha/graphify-out/graph.json \
                              graphs/zeta/graphify-out/graph.json --out merged-graph.next.json";

    #[test]
    fn first_call_extracts_stages_and_merges_sorted_by_name() {
        let fx = Fx::new(&[("zeta", "checkout-z"), ("alpha", "checkout-a")]);
        let merged = fx.run().unwrap();
        let log = fx.take_log();
        assert_eq!(log.len(), 3, "{log:?}");
        assert!(log.contains(&"extract $T/repos/checkout-z --code-only".to_string()));
        assert!(log.contains(&"extract $T/repos/checkout-a --code-only".to_string()));
        // Staged under the declared names, sorted; no member path reaches graphify.
        assert_eq!(log[2], MERGE_ARGS);
        assert!(merged.merged);
        // Built from the canonical home (macOS: /var is /private/var).
        assert_eq!(
            merged.graph,
            without_verbatim(fx.system.merged_graph().canonicalize().unwrap())
        );
        for p in merged
            .members
            .iter()
            .flat_map(|m| [&m.root, &m.out_dir])
            .chain([&merged.graph])
        {
            assert!(!p.to_string_lossy().starts_with(r"\\?\"), "{p:?}");
        }
        assert!(merged.graph.is_file());
        assert!(!fx.derived(NEXT_MERGED).exists());
        let names: Vec<_> = merged.members.iter().map(|m| m.name.as_str()).collect();
        assert_eq!(names, ["alpha", "zeta"]);
        for m in &merged.members {
            assert_eq!(m.ran, Some(GraphOutcome::Extracted));
            assert_eq!(m.out_dir, m.root.join("graphify-out"));
            assert_eq!(read(&fx.staged(&m.name)), read(&m.out_dir.join(GRAPH_FILE)));
        }
        let inputs = read_json(&fx.derived(INPUTS)).unwrap();
        assert_eq!(inputs["format"], 1);
        assert_eq!(inputs["graphify_version"], "0.9.128");
        assert_eq!(inputs["repos"][0]["name"], "alpha");
        assert_eq!(inputs["repos"][1]["name"], "zeta");
        assert_eq!(inputs["repos"][1]["graphify_version"], "0.9.128");
        let staged_hash = content_hash(&read(&fx.staged("zeta")));
        assert_eq!(inputs["repos"][1]["hash"], staged_hash.as_str());
        assert_eq!(
            std::fs::read_to_string(fx.derived(".gitignore")).unwrap(),
            "*\n"
        );
    }

    #[test]
    fn second_call_with_nothing_changed_updates_and_does_not_merge() {
        let fx = Fx::new(&[("zeta", "z"), ("alpha", "a")]);
        fx.run().unwrap();
        fx.take_log();
        let before = read(&fx.system.merged_graph());
        let merged = fx.run().unwrap();
        let mut log = fx.take_log();
        log.sort();
        assert_eq!(log, ["update $T/repos/a", "update $T/repos/z"]);
        assert!(!merged.merged);
        assert!(
            merged
                .members
                .iter()
                .all(|m| m.ran == Some(GraphOutcome::Updated))
        );
        assert_eq!(read(&fx.system.merged_graph()), before);
    }

    #[test]
    fn changing_one_graph_restages_that_one_and_merges() {
        let fx = Fx::new(&[("zeta", "z"), ("alpha", "a")]);
        fx.run().unwrap();
        // A second name for each staged file: writing through it reaches the
        // staged path only while that path is still the same file.
        let alpha_link = fx._tmp.path().join("alpha.link");
        let zeta_link = fx._tmp.path().join("zeta.link");
        std::fs::hard_link(fx.staged("alpha"), &alpha_link).unwrap();
        std::fs::hard_link(fx.staged("zeta"), &zeta_link).unwrap();
        fx.set_graph("zeta", &graph("changed"));
        fx.take_log();
        assert!(fx.run().unwrap().merged);
        assert_eq!(fx.take_log().last().unwrap(), MERGE_ARGS);
        assert_eq!(read(&fx.staged("zeta")), graph("changed").as_bytes());
        // A staged copy is replaced by a rename, so an untouched one stays
        // the same file and a changed one does not.
        std::fs::write(&alpha_link, "marker").unwrap();
        std::fs::write(&zeta_link, "marker").unwrap();
        assert_eq!(read(&fx.staged("alpha")), b"marker");
        assert_eq!(read(&fx.staged("zeta")), graph("changed").as_bytes());
    }

    #[test]
    fn removing_a_member_merges_again_and_drops_its_copy() {
        let mut fx = Fx::new(&[("zeta", "z"), ("alpha", "a"), ("mid", "m")]);
        fx.run().unwrap();
        assert!(fx.staged("mid").is_file());
        fx.system.members.retain(|m| m.name != "mid");
        fx.take_log();
        assert!(fx.run().unwrap().merged);
        assert_eq!(fx.take_log().last().unwrap(), MERGE_ARGS);
        assert!(!fx.derived("graphs/mid").exists());
        let inputs = read_json(&fx.derived(INPUTS)).unwrap();
        assert_eq!(inputs["repos"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn refresh_runs_graphify_for_the_named_member_only() {
        let fx = Fx::new(&[("zeta", "z"), ("alpha", "a")]);
        fx.run().unwrap();
        fx.take_log();
        // As if `graphify update` had changed zeta's graph.
        fx.set_graph("zeta", &graph("edited"));
        let merged = fx.refresh("zeta").unwrap();
        assert_eq!(fx.take_log(), ["update $T/repos/z", MERGE_ARGS]);
        assert!(merged.merged);
        assert_eq!(read(&fx.staged("zeta")), graph("edited").as_bytes());
        let ran: Vec<_> = merged.members.iter().map(|m| m.ran).collect();
        assert_eq!(ran, [None, Some(GraphOutcome::Updated)]);
        // Nothing changed since: graphify runs for the member, no merge.
        assert!(!fx.refresh("alpha").unwrap().merged);
        assert_eq!(fx.take_log(), ["update $T/repos/a"]);
    }

    #[test]
    fn merge_current_runs_no_graphify_and_merges_what_changed() {
        let fx = Fx::new(&[("zeta", "z"), ("alpha", "a")]);
        // No graph yet: nothing runs and nothing is written.
        let err = fx.merge_current().unwrap_err();
        assert!(err.to_string().contains("repository `alpha`"), "{err}");
        assert!(fx.take_log().is_empty());
        assert!(!fx.derived(MERGED_GRAPH).exists());

        fx.run().unwrap();
        fx.take_log();
        // As if the watcher had updated both graphs itself.
        fx.set_graph("zeta", &graph("edited z"));
        fx.set_graph("alpha", &graph("edited a"));
        let merged = fx.merge_current().unwrap();
        assert_eq!(fx.take_log(), [MERGE_ARGS]);
        assert!(merged.merged);
        assert!(merged.members.iter().all(|m| m.ran.is_none()));
        assert_eq!(read(&fx.staged("zeta")), graph("edited z").as_bytes());
        assert_eq!(read(&fx.staged("alpha")), graph("edited a").as_bytes());
        // Nothing changed since: no merge.
        assert!(!fx.merge_current().unwrap().merged);
        assert!(fx.take_log().is_empty());
    }

    #[test]
    fn refresh_of_an_undeclared_name_runs_nothing() {
        let fx = Fx::new(&[("zeta", "z"), ("alpha", "a")]);
        let err = fx.refresh("SECRET").unwrap_err();
        assert!(matches!(err, Error::NotFound(_)), "{err}");
        assert!(!err.to_string().contains("SECRET"), "{err}");
        assert!(fx.take_log().is_empty());
    }

    #[test]
    fn refresh_names_a_member_with_no_graph_yet() {
        let fx = Fx::new(&[("zeta", "z"), ("alpha", "a")]);
        let err = fx.refresh("zeta").unwrap_err();
        assert!(err.to_string().contains("repository `alpha`"), "{err}");
        assert!(fx.take_log().is_empty(), "graphify did not run for zeta");
    }

    #[test]
    fn a_failed_graphify_run_names_the_member_and_starts_no_new_run() {
        let names: Vec<String> = (0..12).map(|i| format!("m{i:02}")).collect();
        let pairs: Vec<(&str, &str)> = names.iter().map(|n| (n.as_str(), n.as_str())).collect();
        let fx = Fx::new(&pairs);
        // `extract` of m00 fails: its directory cannot be written.
        let root = fx.member("m00").root.clone();
        std::fs::write(root.join("graphify-out"), "a file, not a directory").unwrap();
        let err = fx.run().unwrap_err();
        assert!(err.to_string().contains("repository `m00`"), "{err}");
        let log = fx.take_log();
        assert!(log.len() < 12, "{log:?}");
        assert!(!log.iter().any(|l| l.starts_with("merge-graphs")));
    }

    #[test]
    fn a_schema_other_than_1_fails_before_the_merge_naming_the_member() {
        let fx = Fx::new(&[("zeta", "z"), ("alpha", "a")]);
        fx.set_graph("alpha", &graph("ok"));
        fx.set_graph(
            "zeta",
            r#"{"graph":{"schema_version":2},"nodes":[],"links":[]}"#,
        );
        let err = fx.run().unwrap_err();
        assert!(
            matches!(err, Error::GraphSchemaUnsupported { .. }),
            "{err:?}"
        );
        assert!(err.to_string().contains("repository `zeta`"), "{err}");
        assert!(!fx.take_log().iter().any(|l| l.starts_with("merge-graphs")));
        assert!(!fx.staged("zeta").exists(), "the bad graph is not staged");
        fx.set_graph("zeta", r#"{"graph":{},"nodes":[]}"#);
        let err = fx.run().unwrap_err();
        assert!(
            err.to_string().contains("missing (repository `zeta`)"),
            "{err}"
        );
        fx.set_graph("zeta", "not json");
        let err = fx.run().unwrap_err();
        assert!(matches!(err, Error::InvalidGraph(_)), "{err:?}");
        assert!(err.to_string().contains("repository `zeta`"), "{err}");
    }

    #[test]
    fn a_member_with_no_nodes_fails_before_the_merge_naming_the_member() {
        let fx = Fx::new(&[("zeta", "z"), ("alpha", "a")]);
        fx.set_graph("alpha", &graph("ok"));
        fx.set_graph(
            "zeta",
            r#"{"graph":{"schema_version":1,"graphify_version":"0.9.128"},"nodes":[],"links":[]}"#,
        );
        // A repository of prose has an empty graph and is fine.
        let empty_ok = fx.run();
        assert!(empty_ok.is_ok(), "{empty_ok:?}");
        let root = fx.member("zeta").root.clone();
        std::fs::create_dir_all(root.join("node_modules/dep")).unwrap();
        std::fs::write(root.join("node_modules/dep/x.js"), "x").unwrap();
        assert!(
            fx.run().is_ok(),
            "a file under node_modules is not the repository's"
        );
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::write(root.join("src/lib.rs"), "pub fn f() {}").unwrap();
        fx.take_log();
        let err = fx.run().unwrap_err();
        assert!(matches!(err, Error::InvalidGraph(_)), "{err:?}");
        assert!(!fx.take_log().iter().any(|l| l.starts_with("merge-graphs")));
        let text = err.to_string();
        assert!(
            text.contains("repository `zeta`: its graph has no nodes"),
            "{text}"
        );
        assert!(
            text.contains("Delete the repository's graphify output"),
            "{text}"
        );
        // Fixed, it merges.
        fx.set_graph("zeta", &graph("z"));
        fx.run().unwrap();
    }

    #[test]
    fn an_escaping_graphify_out_fails_before_graphify_runs() {
        let fx = Fx::new(&[("zeta", "z"), ("alpha", "a")]);
        for out in ["/abs/out", "../shared", "out/../../x", "a/.."] {
            let err = build(
                &fx.engine,
                &fx.system,
                None,
                Some(OsStr::new(out)),
                DEFAULT_TIMEOUT,
            )
            .unwrap_err();
            assert!(err.to_string().contains("GRAPHIFY_OUT"), "{out}: {err}");
            assert!(!err.to_string().contains(out), "{out}: {err}");
            assert!(fx.take_log().is_empty(), "{out}");
        }
    }

    #[test]
    fn a_relative_graphify_out_is_read_inside_each_member() {
        let fx = Fx::new(&[("zeta", "z"), ("alpha", "a")]);
        for (name, note) in [("zeta", "zz"), ("alpha", "aa")] {
            let out = fx.member(name).root.join("build/graph");
            std::fs::create_dir_all(&out).unwrap();
            std::fs::write(out.join("graph.json"), graph(note)).unwrap();
        }
        let out = Some(OsStr::new("build/graph"));
        let merged = build(&fx.engine, &fx.system, None, out, DEFAULT_TIMEOUT).unwrap();
        let mut log = fx.take_log();
        log.sort();
        assert_eq!(log, [MERGE_ARGS, "update $T/repos/a", "update $T/repos/z"]);
        assert_eq!(read(&fx.staged("zeta")), graph("zz").as_bytes());
        assert_eq!(read(&fx.staged("alpha")), graph("aa").as_bytes());
        assert!(merged.members[0].out_dir.ends_with("a/build/graph"));
    }

    #[test]
    fn an_output_directory_that_leads_outside_its_member_is_refused() {
        let fx = Fx::new(&[("zeta", "z"), ("alpha", "a")]);
        fx.set_graph("alpha", &graph("a"));
        let elsewhere = fx._tmp.path().join("elsewhere");
        std::fs::create_dir(&elsewhere).unwrap();
        std::fs::write(elsewhere.join("graph.json"), graph("z")).unwrap();
        link_dir(&elsewhere, &fx.member("zeta").root.join("graphify-out"));
        let err = fx.run().unwrap_err();
        assert!(err.to_string().contains("repository `zeta`"), "{err}");
        assert!(err.to_string().contains("outside"), "{err}");
        // Refused before graphify could write through the link.
        assert!(fx.take_log().is_empty());
    }

    #[test]
    fn nested_or_equal_member_directories_are_refused_before_graphify_runs() {
        let mut fx = Fx::new(&[("zeta", "z"), ("alpha", "a")]);
        let inner = fx.member("alpha").root.join("inner");
        std::fs::create_dir(&inner).unwrap();
        fx.system.members[0].root = inner;
        let err = fx.run().unwrap_err();
        assert!(err.to_string().contains("`alpha` and `zeta`"), "{err}");
        assert!(fx.take_log().is_empty());
        // `check_system` refuses the same, running nothing.
        let err = check_system(&fx.system).unwrap_err();
        assert!(err.to_string().contains("`alpha` and `zeta`"), "{err}");
        assert!(fx.take_log().is_empty());
        fx.system.members[0].root = fx.member("alpha").root.clone();
        let err = fx.run().unwrap_err();
        assert!(err.to_string().contains("share a directory"), "{err}");
        assert!(fx.take_log().is_empty());
        // Inside the home's .cairn/, or holding the home.
        let derived = fx.system.derived_dir().join("graphs/old");
        std::fs::create_dir_all(&derived).unwrap();
        for root in [
            derived,
            fx.system.home.clone(),
            fx._tmp.path().to_path_buf(),
        ] {
            fx.system.members[0].root = root;
            let err = fx.run().unwrap_err();
            assert!(err.to_string().contains("repository `zeta`"), "{err}");
            assert!(err.to_string().contains(".cairn/"), "{err}");
            assert!(fx.take_log().is_empty());
        }
    }

    #[test]
    fn a_link_on_the_way_to_a_missing_output_directory_is_refused_before_graphify_runs() {
        let fx = Fx::new(&[("zeta", "z"), ("alpha", "a")]);
        let elsewhere = fx._tmp.path().join("elsewhere");
        std::fs::create_dir(&elsewhere).unwrap();
        link_dir(&elsewhere, &fx.member("zeta").root.join("build"));
        let out = Some(OsStr::new("build/graph"));
        let err = build(&fx.engine, &fx.system, None, out, DEFAULT_TIMEOUT).unwrap_err();
        assert!(err.to_string().contains("repository `zeta`"), "{err}");
        assert!(err.to_string().contains("outside"), "{err}");
        assert!(fx.take_log().is_empty());
    }

    #[test]
    fn a_failed_merge_keeps_the_previous_pair_and_the_next_call_merges() {
        let fx = Fx::new(&[("zeta", "z"), ("alpha", "a")]);
        fx.run().unwrap();
        let merged_before = read(&fx.system.merged_graph());
        let inputs_before = read(&fx.derived(INPUTS));
        fx.set_graph("zeta", &graph("changed"));
        std::fs::write(fx.derived("FAIL_MERGE"), "").unwrap();
        let err = fx.run().unwrap_err();
        assert!(err.to_string().contains("merge broke"), "{err}");
        assert!(!err.to_string().contains(fx._tmp.path().to_str().unwrap()));
        assert_eq!(read(&fx.system.merged_graph()), merged_before);
        assert_eq!(read(&fx.derived(INPUTS)), inputs_before);
        assert!(!fx.derived(NEXT_MERGED).exists());
        // The copy is already staged, but the record still says otherwise.
        std::fs::remove_file(fx.derived("FAIL_MERGE")).unwrap();
        fx.take_log();
        assert!(fx.run().unwrap().merged);
        assert_eq!(fx.take_log().last().unwrap(), MERGE_ARGS);
        assert_ne!(read(&fx.derived(INPUTS)), inputs_before);
    }

    #[test]
    fn a_missing_or_unreadable_record_or_graph_merges_again() {
        let fx = Fx::new(&[("zeta", "z"), ("alpha", "a")]);
        fx.run().unwrap();
        type Spoil = fn(&Fx);
        let cases: [(&str, Spoil); 3] = [
            ("no merged graph", |fx| {
                std::fs::remove_file(fx.system.merged_graph()).unwrap()
            }),
            ("no record", |fx| {
                std::fs::remove_file(fx.derived(INPUTS)).unwrap()
            }),
            ("broken record", |fx| {
                std::fs::write(fx.derived(INPUTS), "{").unwrap()
            }),
        ];
        for (what, spoil) in cases {
            spoil(&fx);
            fx.take_log();
            assert!(fx.run().unwrap().merged, "{what}");
            assert!(fx.take_log().contains(&MERGE_ARGS.to_string()), "{what}");
            assert!(!fx.run().unwrap().merged, "{what}: then current");
        }
        // An edited copy is put back from the member's graph, which the
        // record already vouches for: no merge needed.
        let member_graph = read(&fx.member("alpha").root.join("graphify-out/graph.json"));
        std::fs::write(fx.staged("alpha"), graph("tampered")).unwrap();
        assert!(!fx.run().unwrap().merged);
        assert_eq!(read(&fx.staged("alpha")), member_graph);
        // The whole directory can go.
        std::fs::remove_dir_all(fx.system.derived_dir()).unwrap();
        assert!(fx.run().unwrap().merged);
    }

    #[test]
    fn merge_state_judges_as_the_merge_does_and_reads_only() {
        let fx = Fx::new(&[("zeta", "z"), ("alpha", "a")]);
        let v = fx.engine.version.to_string();
        assert_eq!(merge_state(&fx.system, Some(&v)), MergeState::Missing);
        fx.run().unwrap();
        fx.take_log();
        assert_eq!(merge_state(&fx.system, Some(&v)), MergeState::Current);
        assert_eq!(merge_state(&fx.system, None), MergeState::Unknown);
        assert_eq!(
            merge_state(&fx.system, Some("0.9.129")),
            MergeState::Outdated
        );
        assert!(fx.take_log().is_empty(), "graphify was not run");
        // A record of another format never matches, whatever else it says.
        let mut inputs = read_json(&fx.derived(INPUTS)).unwrap();
        inputs["format"] = json!(INPUTS_FORMAT + 1);
        std::fs::write(fx.derived(INPUTS), inputs.to_string()).unwrap();
        assert_eq!(merge_state(&fx.system, Some(&v)), MergeState::Outdated);
        assert_eq!(merge_state(&fx.system, None), MergeState::Outdated);
        assert!(fx.run().unwrap().merged);
        assert_eq!(merge_state(&fx.system, Some(&v)), MergeState::Current);
        // A changed member graph, a broken record, another set of members.
        fx.set_graph("alpha", &graph("changed"));
        assert_eq!(merge_state(&fx.system, Some(&v)), MergeState::Outdated);
        fx.run().unwrap();
        std::fs::write(fx.derived(INPUTS), "{").unwrap();
        assert_eq!(merge_state(&fx.system, Some(&v)), MergeState::Outdated);
        fx.run().unwrap();
        let mut renamed = fx.system.clone();
        renamed.members[0].name = "other".into();
        assert_eq!(merge_state(&renamed, Some(&v)), MergeState::Outdated);
        let mut fewer = fx.system.clone();
        fewer.members.pop();
        assert_eq!(merge_state(&fewer, Some(&v)), MergeState::Outdated);
    }

    #[test]
    fn another_merging_graphify_version_merges_again() {
        let fx = Fx::new(&[("zeta", "z"), ("alpha", "a")]);
        fx.run().unwrap();
        let newer = Engine {
            version: Version(0, 9, 129),
            ..fx.engine.clone()
        };
        assert!(
            build(&newer, &fx.system, None, None, DEFAULT_TIMEOUT)
                .unwrap()
                .merged
        );
        let inputs = read_json(&fx.derived(INPUTS)).unwrap();
        assert_eq!(inputs["graphify_version"], "0.9.129");
    }

    #[test]
    fn bad_declarations_fail_before_graphify_runs() {
        let one = Fx::new(&[("alpha", "a")]);
        assert!(one.run().unwrap_err().to_string().contains("at least two"));
        assert!(one.take_log().is_empty());
        let twice = Fx::new(&[("alpha", "a"), ("alpha", "b")]);
        let err = twice.run().unwrap_err();
        assert!(
            err.to_string().contains("`alpha` is declared twice"),
            "{err}"
        );
        assert!(twice.take_log().is_empty());
        let bad = Fx::new(&[("alpha", "a"), ("../up", "b")]);
        let err = bad.run().unwrap_err();
        assert!(err.to_string().contains("naming rule"), "{err}");
        assert!(!err.to_string().contains("../up"), "{err}");
        assert!(bad.take_log().is_empty());
        assert!(!bad.system.derived_dir().exists());
    }

    #[test]
    fn member_names_follow_the_rule() {
        let long = "a".repeat(MAX_NAME_LEN);
        for good in [
            "core",
            "cli",
            "a",
            "0",
            "notes-core",
            "x_y",
            "v1.2",
            "con1",
            "com0",
            "lpt10",
            "console",
            "nul_",
            &long,
        ] {
            assert!(is_member_name(good), "{good}");
        }
        let too_long = "a".repeat(MAX_NAME_LEN + 1);
        for bad in [
            "", "Core", "-x", "_x", ".x", "x.", "a/b", "a\\b", "..", "é", "a b", "con", "nul",
            "aux.txt", "com1", "lpt9.x", "prn", &too_long,
        ] {
            assert!(!is_member_name(bad), "{bad}");
        }
    }

    #[test]
    fn the_hash_is_128_bit_fnv_1a() {
        assert_eq!(
            content_hash(b""),
            "fnv1a128:6c62272e07bb014262b821756295c58d"
        );
        assert_eq!(
            content_hash(b"a"),
            "fnv1a128:d228cb696f1a8caf78912b704e4a8964"
        );
        assert_ne!(content_hash(b"ab"), content_hash(b"ba"));
    }

    #[test]
    fn shown_paths_start_at_cairn() {
        assert_eq!(
            shown(Path::new("/home/u/sys/.cairn/system/inputs.json")).replace('\\', "/"),
            ".cairn/system/inputs.json"
        );
    }

    /// Copies a directory tree of plain files.
    fn copy_tree(from: &Path, to: &Path) {
        std::fs::create_dir_all(to).unwrap();
        for entry in std::fs::read_dir(from).unwrap().flatten() {
            let target = to.join(entry.file_name());
            if entry.file_type().unwrap().is_dir() {
                copy_tree(&entry.path(), &target);
            } else {
                std::fs::copy(entry.path(), target).unwrap();
            }
        }
    }

    #[test]
    #[ignore = "needs graphify"]
    fn real_graphify_tags_ids_with_the_declared_names() {
        let engine = super::super::detect().unwrap();
        let fixture =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/repos/system-notes");
        let tmp = tempfile::tempdir().unwrap();
        // Directory names unrelated to the declared names.
        let core = tmp.path().join("checkouts/first");
        let cli = tmp.path().join("elsewhere/second");
        copy_tree(&fixture.join("notes-core"), &core);
        copy_tree(&fixture.join("notes-cli"), &cli);
        let home = tmp.path().join("home");
        std::fs::create_dir(&home).unwrap();
        let system = System {
            home,
            members: vec![
                Member {
                    name: "core".into(),
                    root: core,
                },
                Member {
                    name: "cli".into(),
                    root: cli,
                },
            ],
        };
        let merged = build(&engine, &system, None, None, DEFAULT_TIMEOUT).unwrap();
        assert!(merged.merged);
        let doc: Value = serde_json::from_slice(&read(&merged.graph)).unwrap();
        assert_eq!(doc["graph"]["schema_version"], 1);
        let mut tags = HashSet::new();
        for node in doc["nodes"].as_array().unwrap() {
            let id = node["id"].as_str().unwrap();
            match node.get("repo").and_then(Value::as_str) {
                Some(repo) => {
                    assert!(id.starts_with(&format!("{repo}::")), "{id}");
                    tags.insert(repo.to_string());
                }
                None => assert!(!id.contains("::"), "external {id}"),
            }
        }
        assert_eq!(tags, HashSet::from(["core".to_string(), "cli".to_string()]));
        // graphify 0.9.128's first `update` after an `extract` adds
        // `community_name` to every node, so the graph changes once; after
        // that an `update` with no source change leaves it byte for byte.
        build(&engine, &system, None, None, DEFAULT_TIMEOUT).unwrap();
        let again = build(&engine, &system, None, None, DEFAULT_TIMEOUT).unwrap();
        assert!(!again.merged);
        // merge-graphs wrote nothing beside what Cairn expects.
        let mut left: Vec<_> = std::fs::read_dir(system.derived_dir())
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        left.sort();
        assert_eq!(
            left,
            [".gitignore", "graphs", "inputs.json", "merged-graph.json"]
        );
    }
}
