//! Narration over real graphify 0.9.128 output for `fixtures/repos/rust-notes`:
//! the four prompt builders, and a whole narration through the Claude Code
//! adapter driven by a fake `claude`. No agent, no account, no network.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use cairn_core::{Node, NodeId, SlotKind};
use cairn_graph::load::{Graph, SourceRoots, load_graph};
use cairn_narrate::narration::{
    Content, Context, MemoryCache, Narrator, ReaderLevel, RepoFiles, SlotInput,
};
use cairn_paths::areas::Areas;
use cairn_paths::generators::Curriculum;
use cairn_paths::hierarchy::Hierarchy;

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/repos/rust-notes")
}

/// The graph with Cairn's additions and the enriched nodes, as the server
/// builds them.
fn load() -> (Graph, HashMap<NodeId, Node>) {
    let dir =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/graphs/rust-notes/0.9.128");
    let mut graph = load_graph(&dir).unwrap();
    graph.resolve_crate_imports(&SourceRoots::single(repo()));
    let mut nodes: Vec<Node> = graph.nodes().cloned().collect();
    cairn_enrich::enrich(&SourceRoots::single(repo()), &mut nodes);
    graph.add_inferred_edges(cairn_enrich::calls::infer(
        &SourceRoots::single(repo()),
        &nodes,
        graph.edges(),
    ));
    let nodes = nodes.into_iter().map(|n| (n.id.clone(), n)).collect();
    (graph, nodes)
}

fn has_fact(input: &SlotInput, prefix: &str) -> bool {
    input.facts.iter().any(|f| f.starts_with(prefix))
}

#[test]
fn node_input_has_facts_neighbours_and_the_enriched_span() {
    let (graph, nodes) = load();
    let files = RepoFiles::new(SourceRoots::single(repo()));
    let cx = Context {
        graph: &graph,
        nodes: &nodes,
        areas: &[],
        source: &files,
    };
    let id = NodeId::new("src_handler_create_note");
    let input = SlotInput::node(&cx, &id).unwrap();
    assert_eq!(input.slot.kind, SlotKind::Node);
    assert_eq!(input.slot.id, "src_handler_create_note");
    assert!(has_fact(&input, "kind: function"));
    assert!(has_fact(&input, "signature: pub fn create_note"));
    assert!(
        input
            .facts
            .iter()
            .any(|f| f.starts_with("called by:") && f.contains("dispatch")),
        "{:?}",
        input.facts
    );
    assert!(
        input
            .facts
            .iter()
            .any(|f| f.starts_with("calls:") && f.contains("create")),
        "{:?}",
        input.facts
    );
    let src = &input.sources[0];
    assert_eq!(src.file, "src/handler.rs");
    assert_eq!(src.span.start, 6);
    assert!(src.span.end > src.span.start, "the enriched span is used");
    assert!(src.text.starts_with("pub fn create_note<S: Store>("));
    assert_eq!(
        input.fallback.signature.as_deref(),
        nodes[&id].signature.as_deref()
    );
    assert!(SlotInput::node(&cx, &NodeId::new("no such node")).is_none());

    // Without enrichment the node has only its first line; it is shown from
    // there rather than as one line.
    let plain = Context {
        graph: &graph,
        nodes: &graph,
        areas: &[],
        source: &files,
    };
    let bare = SlotInput::node(&plain, &id).unwrap();
    assert_eq!(bare.sources[0].span.start, 6);
    assert!(bare.sources[0].span.end > 6, "{:?}", bare.sources[0].span);
}

#[test]
fn step_area_and_path_intro_inputs_cite_real_code() {
    let (graph, nodes) = load();
    let files = RepoFiles::new(SourceRoots::single(repo()));
    let cx = Context {
        graph: &graph,
        nodes: &nodes,
        areas: &[],
        source: &files,
    };
    let tree = Hierarchy::build(&graph, Some(&repo()));
    let mut areas = Areas::build(&graph, &tree);
    areas.describe(&nodes);
    let cx = Context {
        areas: &areas.areas,
        ..cx
    };
    let lookup = |id: &NodeId| nodes.get(id);
    let curriculum = Curriculum::new(&graph, &tree, &areas)
        .with_nodes(&lookup)
        .with_repo(&SourceRoots::single(repo()));
    let path = curriculum.orientation().path;
    assert!(!path.steps.is_empty());

    let intro = SlotInput::path_intro(&cx, &path);
    assert_eq!(intro.slot.kind, SlotKind::PathIntro);
    assert!(has_fact(&intro, &format!("path title: {}", path.title)));
    assert!(has_fact(&intro, "step 1: "));
    assert!(!intro.sources.is_empty());

    assert!(has_fact(&intro, "path kind: orientation"));

    // An orientation step's slot is its area: the step shares the area's
    // input, so both read and write one cache entry.
    let first = &path.steps[0];
    assert_eq!(first.slot.kind, SlotKind::Area);
    let step = SlotInput::step(&cx, first);
    let area = areas
        .areas
        .iter()
        .find(|a| a.id.as_str() == first.slot.id)
        .unwrap();
    let a = SlotInput::area(&cx, area);
    assert_eq!(step, a);
    assert_eq!(step.content_hash(), a.content_hash());
    assert!(has_fact(&a, &format!("area name: {}", area.name)));
    assert!(!a.sources.is_empty());

    // A core-abstractions step's slot is its node.
    let core = curriculum.core_abstractions().path;
    let hub = &core.steps[0];
    assert_eq!(hub.slot.kind, SlotKind::Node);
    let node = SlotInput::node(&cx, &NodeId::new(hub.slot.id.clone())).unwrap();
    assert_eq!(SlotInput::step(&cx, hub), node);

    // A step with a slot of its own is narrated as a step.
    let mut own = first.clone();
    own.slot = cairn_core::NarrationSlot {
        kind: SlotKind::Step,
        id: own.id.as_str().to_owned(),
    };
    let own_input = SlotInput::step(&cx, &own);
    assert_eq!(own_input.slot, own.slot);
    assert!(has_fact(&own_input, "subject: one step of a learning path"));
    assert!(has_fact(&own_input, "step title: "));
    assert!(!own_input.sources.is_empty());

    for input in [&intro, &a, &node, &own_input] {
        for s in &input.sources {
            let on_disk = std::fs::read_to_string(repo().join(&s.file)).unwrap();
            let lines: Vec<&str> = on_disk.lines().collect();
            let start = s.span.start as usize - 1;
            let end = s.span.end as usize;
            assert_eq!(s.text, lines[start..end].join("\n"), "{}", s.file);
        }
    }
}

/// A stand-in for `claude` that discards the prompt, keeps a copy of it, and
/// prints a recorded Claude Code envelope whose `structured_output` is
/// `answer`: a shell script (run by Git for Windows' `sh` on Windows).
#[cfg(any(unix, windows))]
fn fake_claude(dir: &Path, answer: &serde_json::Value) -> PathBuf {
    let envelope = serde_json::json!({
        "type": "result",
        "subtype": "success",
        "is_error": false,
        "result": "",
        "session_id": "00000000-0000-4000-8000-000000000001",
        "total_cost_usd": 0.01,
        "modelUsage": {"claude-sonnet-5-5": {"inputTokens": 1, "outputTokens": 1, "costUSD": 0.01}},
        "structured_output": answer,
    });
    std::fs::write(dir.join("envelope.json"), envelope.to_string()).unwrap();
    let script = format!(
        "#!/bin/sh\n\
         if [ \"$1\" = \"-p\" ]; then /bin/cat > '{d}/stdin.txt'; /bin/cat '{d}/envelope.json'; exit 0; fi\n\
         echo unexpected >&2; exit 2\n",
        d = dir.display()
    );
    write_script(dir, "claude", &script)
}

#[cfg(any(unix, windows))]
#[tokio::test]
async fn a_fabricated_citation_from_the_agent_is_dropped() {
    use cairn_agent::{ClaudeCode, Provider};
    use serde_json::json;

    let (graph, nodes) = load();
    let files = RepoFiles::new(SourceRoots::single(repo()));
    let cx = Context {
        graph: &graph,
        nodes: &nodes,
        areas: &[],
        source: &files,
    };
    let input = SlotInput::node(&cx, &NodeId::new("src_handler_create_note")).unwrap();
    let answer = json!({"sentences": [
        {"text": "create_note turns a request into a stored note.",
         "citations": [{"file": "src/handler.rs", "line": 6}]},
        {"text": "It also writes an audit log.",
         "citations": [{"file": "src/audit.rs", "line": 12}]},
        {"text": "It answers with status 201 and the new id.",
         "citations": [{"file": "src/handler.rs", "line": 11}, {"file": "src/handler.rs", "line": 12}]}
    ]});
    let bin_dir = tempfile::tempdir().unwrap();
    let scratch = tempfile::tempdir().unwrap();
    let bin = fake_claude(bin_dir.path(), &answer);
    let provider: Arc<dyn Provider> =
        Arc::new(ClaudeCode::with_binary(bin).scratch_root(scratch.path()));
    let narrator = Narrator::new(Some(provider), Arc::new(MemoryCache::new()));

    let content = narrator.narrate(&input, ReaderLevel::Beginner).await;
    let Content::Narration { narration, .. } = &content else {
        panic!("expected a narration, got {content:?}");
    };
    let texts: Vec<_> = narration
        .sentences
        .iter()
        .map(|s| s.text.as_str())
        .collect();
    assert_eq!(
        texts,
        [
            "create_note turns a request into a stored note.",
            "It answers with status 201 and the new id."
        ]
    );
    let prompt = std::fs::read_to_string(bin_dir.path().join("stdin.txt")).unwrap();
    assert!(prompt.contains("BEGIN SOURCE src/handler.rs lines 6-"));
    assert!(prompt.contains("    6 | pub fn create_note<S: Store>("));

    // The same inputs again: served from the cache, the fake is not run.
    std::fs::remove_file(bin_dir.path().join("stdin.txt")).unwrap();
    let again = narrator.narrate(&input, ReaderLevel::Beginner).await;
    assert_eq!(again.narration(), Some(narration));
    assert!(!bin_dir.path().join("stdin.txt").exists());
}

/// Writes `script` as an executable named `name` in `dir` and returns its
/// path: a `/bin/sh` script, written under a temporary name, made executable,
/// then renamed.
#[cfg(unix)]
fn write_script(dir: &Path, name: &str, script: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let tmp = dir.join(format!("{name}.tmp"));
    std::fs::write(&tmp, script).unwrap();
    std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755)).unwrap();
    let bin = dir.join(name);
    std::fs::rename(&tmp, &bin).unwrap();
    bin
}

/// Windows: the same script as `<name>.sh`, run by Git for Windows' `sh`
/// from a `<name>.cmd` that `PATHEXT` lookup finds. `CAIRN_TEST_SH` names
/// another `sh.exe`.
#[cfg(windows)]
fn write_script(dir: &Path, name: &str, script: &str) -> PathBuf {
    let sh = std::env::var_os("CAIRN_TEST_SH")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Program Files\Git\bin\sh.exe"));
    assert!(sh.is_file(), "no sh at {}; set CAIRN_TEST_SH", sh.display());
    std::fs::write(dir.join(format!("{name}.sh")), script).unwrap();
    let tmp = dir.join(format!("{name}.tmp"));
    let cmd = format!(
        "@\"{}\" \"%~dp0{name}.sh\" %*\r\n@exit /b %ERRORLEVEL%\r\n",
        sh.display()
    );
    std::fs::write(&tmp, cmd).unwrap();
    let bin = dir.join(format!("{name}.cmd"));
    std::fs::rename(&tmp, &bin).unwrap();
    bin
}
