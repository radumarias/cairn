//! The same commit checked out with LF and with CRLF endings (`core.autocrlf`)
//! gives every node the same `content_hash`, and the same span, kind,
//! signature, doc, summary, complexity and category (#187). The hash is
//! compared across machines: a lead's pin in a plan, an exported progress
//! record, a baked narration.
//!
//! Each fixture repository is copied twice into a temporary directory, once
//! with every line ending written as LF and once as CRLF. The copies are made
//! here, so git's own conversion of the fixtures cannot change what is tested.

use std::fs;
use std::path::{Path, PathBuf};

use cairn_core::{Edge, Node};
use cairn_enrich::SourceRoots;
use cairn_enrich::complexity::grade_nodes;
use cairn_enrich::enrich;
use cairn_enrich::summary::summarise_nodes;
use tempfile::TempDir;

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures")
}

fn graph(name: &str) -> (Vec<Node>, Vec<Edge>) {
    let dir = fixtures().join("graphs").join(name).join("0.9.128");
    let graph =
        cairn_graph::load::load_graph(&dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display()));
    (
        graph.nodes().cloned().collect(),
        graph.edges().cloned().collect(),
    )
}

/// Enrichment as `cairn build` runs it: matching, then summaries and grades.
fn enrich_all(repo: &Path, nodes: &mut [Node], edges: &[Edge]) {
    enrich(&SourceRoots::single(repo), nodes);
    summarise_nodes(nodes, edges);
    grade_nodes(&SourceRoots::single(repo), nodes, edges);
}

/// `text` with every line ending written as `eol`.
fn with_eol(text: &str, eol: &str) -> String {
    text.replace("\r\n", "\n").replace('\n', eol)
}

/// A copy of `src` with every UTF-8 file's line endings written as `eol`.
fn copy_with_eol(src: &Path, dst: &Path, eol: &str) {
    for entry in fs::read_dir(src).unwrap() {
        let entry = entry.unwrap();
        let (from, to) = (entry.path(), dst.join(entry.file_name()));
        if entry.file_type().unwrap().is_dir() {
            fs::create_dir_all(&to).unwrap();
            copy_with_eol(&from, &to, eol);
        } else {
            let bytes = fs::read(&from).unwrap();
            match String::from_utf8(bytes) {
                Ok(text) => fs::write(&to, with_eol(&text, eol)).unwrap(),
                Err(e) => fs::write(&to, e.into_bytes()).unwrap(),
            }
        }
    }
}

fn enriched(name: &str, eol: &str) -> (TempDir, Vec<Node>) {
    let dir = tempfile::tempdir().unwrap();
    copy_with_eol(&fixtures().join("repos").join(name), dir.path(), eol);
    let (mut nodes, edges) = graph(name);
    enrich_all(dir.path(), &mut nodes, &edges);
    (dir, nodes)
}

fn assert_same_hashes(name: &str) {
    let (lf_dir, lf) = enriched(name, "\n");
    let (crlf_dir, crlf) = enriched(name, "\r\n");
    // The copies really differ in their bytes.
    let differ = |n: &Node| {
        let file = n.file.as_deref()?;
        let a = fs::read(lf_dir.path().join(file)).ok()?;
        let b = fs::read(crlf_dir.path().join(file)).ok()?;
        Some(a != b)
    };
    assert!(
        crlf.iter().any(|n| differ(n) == Some(true)),
        "{name}: the CRLF copy has CRLF endings"
    );
    let hashed = lf.iter().filter(|n| n.content_hash.is_some()).count();
    assert!(hashed > 5, "{name}: only {hashed} nodes have a hash");
    assert_eq!(lf.len(), crlf.len());
    for (a, b) in lf.iter().zip(&crlf) {
        assert_eq!(a.id, b.id);
        assert_eq!(
            (
                a.kind,
                a.span,
                &a.content_hash,
                &a.signature,
                &a.doc,
                &a.summary,
                a.complexity,
                a.category,
            ),
            (
                b.kind,
                b.span,
                &b.content_hash,
                &b.signature,
                &b.doc,
                &b.summary,
                b.complexity,
                b.category,
            ),
            "{name}: node {} differs between LF and CRLF",
            a.id.as_str()
        );
    }
}

/// Text a fixture does not have: a signature or doc that spans lines.
#[test]
fn multi_line_docs_and_signatures_read_the_same_with_lf_and_crlf() {
    let files = [
        (
            "a.rs",
            "#[doc = \"First line.\nSecond line.\"]\npub fn a() {}\n\n/// One.\n/// Two.\npub fn b(\n    x: u32,\n) -> u32 {\n    x\n}\n\n#[doc = \"First \\\n    second.\"]\npub fn c() {}\n\n#[doc = \"x\\r\\ny\"]\npub fn d() {}\n",
        ),
        (
            "b.ts",
            "/** One.\n * Two. */\nexport enum E {\n  A = `x\ny`,\n}\nexport function f(\n  x: number,\n): number {\n  return x;\n}\n",
        ),
        (
            "c.py",
            "def f(\n    x,\n):\n    \"\"\"One.\n\n    Two.\n    \"\"\"\n    return x\n",
        ),
    ];
    let node = |id: &str, label: &str, file: &str, line: u32| {
        let mut n = graph("rust-notes").0.remove(0);
        n.id = cairn_core::NodeId::new(id);
        n.label = label.to_owned();
        n.kind = cairn_core::NodeKind::Unknown;
        n.file = Some(file.to_owned());
        n.span = Some(cairn_core::Span {
            start: line,
            end: line,
        });
        (n.signature, n.doc, n.content_hash, n.summary, n.complexity) =
            (None, None, None, None, None);
        n
    };
    let run = |eol: &str| {
        let dir = tempfile::tempdir().unwrap();
        for (file, text) in files {
            fs::write(dir.path().join(file), with_eol(text, eol)).unwrap();
        }
        let mut nodes = vec![
            node("a", "a()", "a.rs", 2),
            node("b", "b()", "a.rs", 6),
            node("c", "c()", "a.rs", 15),
            node("d", "d()", "a.rs", 18),
            node("e", "E", "b.ts", 3),
            node("ea", "A", "b.ts", 4),
            node("f", "f()", "b.ts", 6),
            node("p", "f()", "c.py", 1),
        ];
        enrich_all(dir.path(), &mut nodes, &[]);
        nodes
    };
    let (lf, crlf) = (run("\n"), run("\r\n"));
    assert!(lf.iter().all(|n| n.content_hash.is_some()), "{lf:#?}");
    let multi_line = |n: &Node| {
        [&n.signature, &n.doc]
            .into_iter()
            .flatten()
            .any(|t| t.contains('\n'))
    };
    assert!(lf.iter().filter(|n| multi_line(n)).count() >= 3, "{lf:#?}");
    // A string continuation is read as one in both, and a CRLF written as an
    // escape is text: it stays in the doc, as it did before #187.
    let doc = |id: &str| {
        lf.iter()
            .find(|n| n.id.as_str() == id)
            .unwrap()
            .doc
            .as_deref()
    };
    assert!(doc("c").is_some_and(|d| d.starts_with("First ") && !d.contains(['\\', '\n'])));
    assert_eq!(doc("d"), Some("x\r\ny"));
    for (a, b) in lf.iter().zip(&crlf) {
        assert_eq!(
            (
                a.span,
                &a.content_hash,
                &a.signature,
                &a.doc,
                &a.summary,
                a.complexity,
            ),
            (
                b.span,
                &b.content_hash,
                &b.signature,
                &b.doc,
                &b.summary,
                b.complexity,
            ),
            "node {}",
            a.id.as_str()
        );
    }
}

#[test]
fn rust_notes_hashes_the_same_with_lf_and_crlf() {
    assert_same_hashes("rust-notes");
}

#[test]
fn py_inventory_hashes_the_same_with_lf_and_crlf() {
    assert_same_hashes("py-inventory");
}

#[test]
fn ts_shapes_hashes_the_same_with_lf_and_crlf() {
    assert_same_hashes("ts-shapes");
}

/// An LF checkout keeps the hashes enrichment gave before CRLF was read as LF,
/// so pins, progress and baked narrations stored from one stay current.
#[test]
fn lf_hashes_match_the_golden_file() {
    let (_dir, lf) = enriched("rust-notes", "\n");
    let golden: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/rust-notes.expected.json"),
        )
        .unwrap(),
    )
    .unwrap();
    let golden = golden["nodes"].as_array().unwrap();
    assert_eq!(golden.len(), lf.len());
    for (g, n) in golden.iter().zip(&lf) {
        assert_eq!(g["id"].as_str(), Some(n.id.as_str()));
        assert_eq!(g["content_hash"].as_str(), n.content_hash.as_deref());
    }
}
